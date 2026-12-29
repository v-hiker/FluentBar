#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accessibility;
mod config;
mod flyouts;
mod i18n;
mod native;
mod profiles;
#[cfg(test)]
mod readme_screenshots;
mod render;
mod services;
mod settings_ui;
mod taskbar;
#[cfg(test)]
pub(crate) mod test_support;
mod app;
use app::*;

use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HANDLE, HWND, LPARAM,
    POINT, WAIT_FAILED, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenMutexW, OpenProcess, SetEvent, TerminateProcess,
    WaitForMultipleObjects, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DispatchMessageW, FindWindowW, GetForegroundWindow,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, MessageBoxW, MsgWaitForMultipleObjectsEx,
    PeekMessageW, PostMessageW, PostQuitMessage, SendMessageTimeoutW, SendMessageW,
    TranslateMessage, MB_ICONERROR, MB_ICONWARNING, MB_OK, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE,
    QS_ALLINPUT, SMTO_ABORTIFHUNG, SMTO_NORMAL, WM_APP, WM_KEYDOWN, WM_NULL, WM_QUIT,
};

use config::{BarEdge, BarStyle, Config, NotifFullscreenBehavior};
use flyouts::calendar::CalendarFlyout;
use flyouts::context_menu::{
    ContextMenuAction, ContextMenuEntry, ContextMenuRequest, ContextMenuSideEffect, FluentPanel,
    MenuIcon, ModernContextMenu,
};
use flyouts::ime_switcher::ImeSwitcherFlyout;
use flyouts::launcher::LauncherFlyout;
use flyouts::monitor_panel::{MonitorPanelFlyout, MonitorPanelSideEffect};
use flyouts::notif_banner::{BannerAction, BannerTargetPlan, NotificationBannerHost};
use flyouts::notifications::{NotifAction, NotificationFlyout};
use flyouts::quick_settings::{QsPage, QsSideEffect, QsTileOp, QuickSettingsFlyout};
use flyouts::start_menu::{StartMenuFlyout, StartSideEffect};
use flyouts::task_view::{TaskViewContextRequest, TaskViewFlyout, WM_APP_TASK_VIEW_SYNC};
use flyouts::PopupEvent;
use i18n::{strings, Lang};
use native::{
    enumerate_monitors, force_activate_window, init_dpi_awareness, install_panic_restore_hook,
    open_default_file_manager, restore_native_taskbar_if_taken_over, restore_native_taskbar_now,
    set_win_key_wake_enabled, shell_reveal_in_file_manager, stop_global_hotkey_hook,
    sync_global_hotkey_hook, to_wide, trigger_show_desktop, try_is_autostart_enabled,
    uninstall_native_taskbar_watcher, AppTrayIcon, MonitorDesc, NativeTaskbarGuard,
    WM_APP_CONFIG_CHANGED, WM_APP_EMERGENCY_RESTORE, WM_APP_HANDOFF_QUIT, WM_APP_IME_SWITCH_CANCEL,
    WM_APP_IME_SWITCH_COMMIT, WM_APP_IME_SWITCH_STEP, WM_APP_INDEX_UPDATED, WM_APP_OPEN_SETTINGS,
    WM_APP_SELF_TRAY_MENU, WM_APP_STATE_UPDATED, WM_APP_TOGGLE_LAUNCHER,
    WM_APP_TOGGLE_NOTIFICATIONS, WM_APP_TOGGLE_QS, WM_APP_TOGGLE_SEARCH, WM_APP_TOGGLE_START,
    WM_APP_TOGGLE_TASK_VIEW, WM_APP_TRAY_UPDATED, WM_APP_UNHOOK_NATIVE, WM_APP_WIN_KEY_WAKE,
};
use render::RenderEngine;
use services::indexer::{scan_start_menu_apps, IndexStore};
use services::{ServiceCmd, ServiceHub, SystemState};
use settings_ui::{SettingsEv, SettingsLivePreview, SettingsSideEffect, SettingsTab, SettingsWindow};
use taskbar::ime::{
    query_ime_status, request_ime_activate_async, request_ime_refresh_async,
    request_ime_toggle_async, restart_ime_profile, restart_windows_text_input_service,
    restore_external_foreground_for_ime_switch, set_ime_profile_enabled, TsfLangBarButton,
    TsfMenuItem, TsfPreparedRightClick, TsfRightClickRequest,
};
use taskbar::tray::{load_native_promoted_exes, NativeTrayWriteResult};
use taskbar::window::{take_pending_handoff_quit, BarCommand, OpenFlyoutFlags, TaskbarManager, WM_APP_DEFERRED_REBUILD};


unsafe fn force_terminate_hung_batten_instances() -> bool {
    let snap = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
        Ok(h) => h,
        Err(_) => return false,
    };
    let self_pid = std::process::id();
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut terminated_any = false;
    let mut ok = Process32FirstW(snap, &mut entry).is_ok();
    while ok {
        let pid = entry.th32ProcessID;
        if pid != 0 && pid != self_pid {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if is_batten_exe_basename(&exe) {
                if let Ok(hp) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                    if TerminateProcess(hp, 1).is_ok() {
                        terminated_any = true;
                        let _ = WaitForSingleObject(hp, 1500);
                    }
                    let _ = CloseHandle(hp);
                }
            }
        }
        ok = Process32NextW(snap, &mut entry).is_ok();
    }
    let _ = CloseHandle(snap);
    if terminated_any {
        std::thread::sleep(Duration::from_millis(80));
    }
    terminated_any
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--watchdog") {
        std::process::exit(native::watchdog::run_watchdog_main(&args));
    }
    if let Some(code) = services::notifications::maybe_run_toast_activator_cli(&args) {
        std::process::exit(code);
    }

    init_dpi_awareness();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    if args.iter().any(|a| a == "--restore") {
        let ctrl_cls = to_wide("FluentBarController");
        let ov_cls = to_wide("FluentBarOverlay");
        let ev_name = to_wide("Local\\FluentBar_EmergencyRestore");
        let mtx_name = to_wide("Local\\FluentBar_SingleInstance");
        let mut restore_confirmed = true;
        unsafe {
            let restore_ev_h = CreateEventW(None, true, true, PCWSTR(ev_name.as_ptr())).ok();
            if let Some(ev) = restore_ev_h {
                let _ = SetEvent(ev);
            }
            let mtx_exists = || -> bool {
                match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(mtx_name.as_ptr())) {
                    Ok(h) => {
                        let _ = CloseHandle(h);
                        true
                    }
                    Err(_) => GetLastError() != ERROR_FILE_NOT_FOUND,
                }
            };
            let mut target = FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
            if target.0.is_null() {
                target = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
            }
            let active_at_start = !target.0.is_null() || mtx_exists();
            if active_at_start {
                let mut sent_restore = false;
                let mut old_proc: Option<HANDLE> = None;
                let deadline = Instant::now() + Duration::from_millis(3200);
                let mut confirmed_exit = false;

                while Instant::now() < deadline {
                    if target.0.is_null() {
                        target = FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
                        if target.0.is_null() {
                            target = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
                        }
                    }
                    if !target.0.is_null() && !sent_restore {
                        let mut old_pid = 0u32;
                        GetWindowThreadProcessId(target, Some(&mut old_pid));
                        if old_pid != 0 {
                            old_proc = OpenProcess(PROCESS_SYNCHRONIZE, false, old_pid).ok();
                        }
                        let mut ack = 0usize;
                        let sent_sync = SendMessageTimeoutW(
                            target,
                            WM_APP_EMERGENCY_RESTORE,
                            WPARAM(0),
                            LPARAM(0),
                            SMTO_ABORTIFHUNG | SMTO_NORMAL,
                            1200,
                            Some(&mut ack),
                        )
                        .0 != 0;
                        let ack_ok = sent_sync && ack == 1;
                        let posted_ok = if !ack_ok {
                            PostMessageW(target, WM_APP_EMERGENCY_RESTORE, WPARAM(0), LPARAM(0)).is_ok()
                        } else {
                            true
                        };
                        sent_restore = ack_ok || posted_ok;
                    }
                    let mut exit_pending = false;
                    if let Some(hp) = old_proc {
                        if WaitForSingleObject(hp, 50) == WAIT_OBJECT_0 {
                            let _ = CloseHandle(hp);
                            old_proc = None;
                            target = windows::Win32::Foundation::HWND::default();
                            sent_restore = false;
                        } else {
                            exit_pending = true;
                        }
                    }
                    if !exit_pending {
                        let ctrl_up = FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null())
                            .map(|h| !h.0.is_null())
                            .unwrap_or(false);
                        let ov_up = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null())
                            .map(|h| !h.0.is_null())
                            .unwrap_or(false);
                        if !ctrl_up && !ov_up && !mtx_exists() {
                            confirmed_exit = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(40));
                    }
                }
                if let Some(hp) = old_proc {
                    let _ = CloseHandle(hp);
                }
                if !confirmed_exit && force_terminate_hung_batten_instances() {
                    let force_deadline = Instant::now() + Duration::from_millis(800);
                    while Instant::now() < force_deadline {
                        let ctrl_up = FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null())
                            .map(|h| !h.0.is_null())
                            .unwrap_or(false);
                        let ov_up = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null())
                            .map(|h| !h.0.is_null())
                            .unwrap_or(false);
                        if !ctrl_up && !ov_up && !mtx_exists() {
                            confirmed_exit = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(40));
                    }
                }
                restore_confirmed = confirmed_exit;
            }
            if let Some(ev) = restore_ev_h {
                let _ = CloseHandle(ev);
            }
        }
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        services::notif_takeover::emergency_restore_notif_takeover();
        unsafe { CoUninitialize() };
        if !restore_confirmed {
            let dir = config::Config::config_dir();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(
                dir.join("restore.log"),
                "--restore could not confirm previous Batten instance exit within timeout.\n",
            );
            eprintln!("[Batten] --restore: previous instance did not exit within timeout.");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--self-test") {
        let code = run_self_test();
        unsafe { CoUninitialize() };
        std::process::exit(code);
    }
    if let Some(pos) = args.iter().position(|a| a == "--compare-version") {
        let installed = args.get(pos + 1).map(|s| s.trim()).unwrap_or("");
        let code = if installed.is_empty() {
            3
        } else {
            match services::updates::compare_semver(services::updates::CURRENT_VERSION, installed) {
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
                std::cmp::Ordering::Less => 2,
            }
        };
        unsafe { CoUninitialize() };
        std::process::exit(code);
    }
    if let Some(pos) = args.iter().position(|a| a == "--check-install-dir") {
        let dir = args.get(pos + 1).map(|s| s.trim()).unwrap_or("");
        let code = if dir.is_empty() {
            1
        } else {
            match services::install::inspect_dir_security(std::path::Path::new(dir)) {
                services::install::PathSecurity::Protected => 0,
                services::install::PathSecurity::Unprotected(reason) => {
                    eprintln!("[Batten] Unprotected install directory ({dir}): {reason}");
                    2
                }
            }
        };
        unsafe { CoUninitialize() };
        std::process::exit(code);
    }
    if let Some(pos) = args.iter().position(|a| a == "--prepare-install-dir") {
        let dir = args.get(pos + 1).map(|s| s.trim()).unwrap_or("");
        let code = if dir.is_empty() {
            1
        } else if let Err(err) = services::install::prepare_protected_install_dir(std::path::Path::new(dir)) {
            eprintln!("[Batten] Failed to prepare install directory ({dir}): {err}");
            1
        } else {
            0
        };
        unsafe { CoUninitialize() };
        std::process::exit(code);
    }
    let autostart_result = if args.iter().any(|a| a == "--refresh-autostart") {
        Some(native::refresh_autostart_target_if_enabled().map(|_| ()))
    } else if args.iter().any(|a| a == "--remove-autostart") {
        Some(native::set_autostart_registry(false))
    } else {
        None
    };
    if let Some(result) = autostart_result {
        unsafe { CoUninitialize() };
        if let Err(error) = result {
            eprintln!("[Batten] Could not update autostart: {error}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--launch-installed") {
        let forwarded: Vec<String> = args.iter().skip(pos + 1).cloned().collect();
        let cfg = Config::load();
        let wants_standard = forwarded.iter().any(|a| a == "--standard-user") || !cfg.run_as_admin;
        let ok = if wants_standard {
            let mut flags = forwarded.clone();
            if !flags.iter().any(|a| a == "--no-elevate-sync") {
                flags.push("--no-elevate-sync".to_string());
            }
            if !flags.iter().any(|a| a == "--standard-user") {
                flags.push("--standard-user".to_string());
            }
            native::restart_as_standard_user_with_flags(&flags.join(" "))
        } else if let Ok(exe) = std::env::current_exe() {
            std::process::Command::new(exe).args(&forwarded).spawn().is_ok()
        } else {
            false
        };
        unsafe { CoUninitialize() };
        std::process::exit(if ok { 0 } else { 1 });
    }

    struct SingleInstanceMutex(HANDLE);
    impl Drop for SingleInstanceMutex {
        fn drop(&mut self) {
            if !self.0.0.is_null() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    struct EventGuard(Option<HANDLE>);
    impl Drop for EventGuard {
        fn drop(&mut self) {
            if let Some(h) = self.0.take() {
                native::close_handle_safe(h);
            }
        }
    }
    let restore_ev = EventGuard(native::init_emergency_restore_event());
    if native::is_emergency_restore_signaled(restore_ev.0) {
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        unsafe { CoUninitialize() };
        return;
    }

    let replace_existing = args.iter().any(|a| a == "--replace-existing");
    let downloaded_update_retry = args.get(1).is_some_and(|arg| {
        arg == services::updates::DOWNLOADED_UPDATE_RETRY
    });
    let downloaded_update_pid = args.get(2).and_then(|arg| arg.parse::<u32>().ok());
    let downloaded_update_launch = args.len() == 1
        || (downloaded_update_retry && args.len() == 3 && downloaded_update_pid.is_some());
    let mut handoff_hwnd = args
        .windows(2)
        .find(|w| w[0] == "--handoff-hwnd")
        .and_then(|w| w[1].parse::<isize>().ok())
        .filter(|&v| v != 0)
        .map(|v| windows::Win32::Foundation::HWND(v as *mut _));
    let mut wait_pid = args
        .windows(2)
        .find(|w| w[0] == "--wait-pid")
        .and_then(|w| w[1].parse::<u32>().ok());
    if replace_existing && handoff_hwnd.is_none() {
        let ctrl_cls = to_wide("FluentBarController");
        let existing = unsafe { FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null()).unwrap_or_default() };
        if !existing.0.is_null() {
            handoff_hwnd = Some(existing);
            if wait_pid.is_none() {
                let mut pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(existing, Some(&mut pid));
                }
                if pid != 0 && pid != std::process::id() {
                    wait_pid = Some(pid);
                }
            }
        }
    }
    let downloaded_update_child = replace_existing
        && handoff_hwnd.is_some()
        && wait_pid.is_some()
        && args.iter().any(|arg| arg == services::updates::DOWNLOADED_UPDATE_CHILD);

    let acquire_single_instance_mutex = |wait_pid_opt: Option<u32>, max_attempts: usize| -> Option<SingleInstanceMutex> {
        if let Some(pid) = wait_pid_opt {
            unsafe {
                if let Ok(hp) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                    let wait_deadline = Instant::now() + Duration::from_millis(8_000);
                    while Instant::now() < wait_deadline {
                        if native::is_emergency_restore_signaled(restore_ev.0) {
                            let _ = CloseHandle(hp);
                            return None;
                        }
                        if WaitForSingleObject(hp, 25) == WAIT_OBJECT_0 {
                            break;
                        }
                    }
                    let _ = CloseHandle(hp);
                }
            }
        }
        let mtx_name = to_wide("Local\\FluentBar_SingleInstance");
        let mut attempts = max_attempts.max(1);
        loop {
            if native::is_emergency_restore_signaled(restore_ev.0) {
                return None;
            }
            let h = unsafe { CreateMutexW(None, true, PCWSTR(mtx_name.as_ptr())).unwrap_or_default() };
            let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            if !h.0.is_null() && !already {
                return Some(SingleInstanceMutex(h));
            }
            if !h.0.is_null() {
                unsafe {
                    let _ = CloseHandle(h);
                }
            }
            attempts -= 1;
            if attempts == 0 {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };

    // For normal launches (or fallback when no handoff window exists), enforce single-instance before creating windows.
    let mut _mtx_guard: Option<SingleInstanceMutex> = if replace_existing && handoff_hwnd.is_some() {
        None
    } else if let Some(m) = acquire_single_instance_mutex(if replace_existing { wait_pid } else { None }, if replace_existing { 200 } else { 1 }) {
        Some(m)
    } else {
        if native::is_emergency_restore_signaled(restore_ev.0) {
            restore_native_taskbar_now();
            unsafe { CoUninitialize() };
            return;
        }
        if replace_existing {
            let dir = config::Config::config_dir();
            let _ = std::fs::create_dir_all(&dir);
            let log_path = dir.join("handoff.log");
            let _ = std::fs::write(
                log_path,
                "Elevated replacement timed out waiting for previous instance mutex release.\n",
            );
            let title = to_wide("Batten");
            let msg = to_wide("Batten elevated handoff timed out waiting for the previous instance to exit.\n提权重启交接超时：未能等到旧实例退出。");
            unsafe {
                let _ = MessageBoxW(None, PCWSTR(msg.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONWARNING);
            }
        } else {
            let ctrl_cls = to_wide("FluentBarController");
            let ov_cls = to_wide("FluentBarOverlay");
            let settings_cls = to_wide("FluentBarSettingsV3");
            let controller = unsafe {
                FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null()).unwrap_or_default()
            };
            if downloaded_update_launch && !controller.0.is_null() {
                match services::updates::try_install_downloaded_update(controller, downloaded_update_pid) {
                    Ok(false) => {}
                    Ok(true) => {
                        unsafe { CoUninitialize() };
                        return;
                    }
                    Err(error) => {
                        let dir = Config::config_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::fs::write(dir.join("downloaded-update.log"), error);
                        unsafe { CoUninitialize() };
                        return;
                    }
                }
            }
            if downloaded_update_retry {
                unsafe { CoUninitialize() };
                return;
            }
            unsafe {
                let mut target = controller;
                if target.0.is_null() {
                    target = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
                }
                if !target.0.is_null() {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(target, Some(&mut pid));
                    if pid != 0 {
                        let _ = AllowSetForegroundWindow(pid);
                    }
                    let mut ack = 0usize;
                    let sent = SendMessageTimeoutW(
                        target,
                        WM_APP_OPEN_SETTINGS,
                        WPARAM(1),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG | SMTO_NORMAL,
                        1000,
                        Some(&mut ack),
                    )
                    .0 != 0;
                    if !(sent && ack == 1) {
                        let _ = PostMessageW(target, WM_APP_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
                    }
                } else if let Ok(sh) = FindWindowW(PCWSTR(settings_cls.as_ptr()), PCWSTR::null()) {
                    if !sh.0.is_null() {
                        force_activate_window(sh);
                    }
                }
            }
        }
        unsafe { CoUninitialize() };
        return;
    };
    if downloaded_update_retry {
        unsafe { CoUninitialize() };
        return;
    }

    if native::is_emergency_restore_signaled(restore_ev.0) {
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        unsafe { CoUninitialize() };
        return;
    }

    let fatal_startup_error = |detail: &str| -> ! {
        if downloaded_update_child {
            unsafe { CoUninitialize() };
            std::process::exit(1);
        }
        restore_native_taskbar_now();
        let title_w = to_wide("Batten Startup Error");
        let msg_w = to_wide(&format!(
            "Batten failed to initialize and restored the Windows taskbar.\n\nDetails: {detail}"
        ));
        unsafe {
            let _ = MessageBoxW(
                HWND::default(),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
            CoUninitialize();
        }
        std::process::exit(1);
    };

    let mut _guard = NativeTaskbarGuard::new();
    if downloaded_update_child {
        _guard.disarm();
    } else {
        install_panic_restore_hook();
    }

    native::refresh_system_dark_mode();
    let no_elevate_sync = args.iter().any(|a| a == "--no-elevate-sync");
    let force_standard = args.iter().any(|a| a == "--standard-user");
    let session = TaskbarSession::from_args(&args);
    let mut cfg = Config::load();
    services::notif_takeover::restore_stale_takeover_on_startup(cfg.notif_takeover_enabled);
    if let Ok(actual) = try_is_autostart_enabled() {
        cfg.autostart = actual;
    }
    if native::is_current_process_elevated() && !downloaded_update_child {
        services::install::sync_installed_registry_version_if_needed();
        if cfg.autostart && cfg.run_as_admin {
            native::migrate_autostart_to_scheduled_task_if_needed();
        }
    } else if cfg.run_as_admin && !force_standard && !no_elevate_sync {
        if native::restart_as_admin_for_handoff(handoff_hwnd, wait_pid, session.restart_flags()) {
            drop(_mtx_guard);
            unsafe { CoUninitialize() };
            return;
        }
    }
    let engine = Arc::new(match RenderEngine::new() {
        Ok(e) => e,
        Err(err) => fatal_startup_error(&format!("DirectComposition GPU initialization failed: {err}")),
    });

    if native::is_emergency_restore_signaled(restore_ev.0) {
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        unsafe { CoUninitialize() };
        return;
    }

    let mut startup_cfg = cfg.clone();
    startup_cfg.hide_native_taskbar = false;

    let mut taskbar = match TaskbarManager::new(
        Arc::clone(&engine),
        &startup_cfg,
        services::SystemState::default(),
        session == TaskbarSession::Preview,
    ) {
        Ok(tb) => tb,
        Err(err) => fatal_startup_error(&format!("Failed to create Batten taskbar: {err}")),
    };
    if native::is_emergency_restore_signaled(restore_ev.0) {
        drop(taskbar);
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        unsafe { CoUninitialize() };
        return;
    }
    let main_hwnd = taskbar.main_hwnd;

    services::notifications::set_history_limit(cfg.notif_history_limit);
    let hub = ServiceHub::start(Some(main_hwnd), false);
    let last_sys = hub.snapshot_arc();
    taskbar.update_system_state(Arc::clone(&last_sys));
    hub.send(ServiceCmd::SetTelemetryInterval(cfg.sys_monitor_interval_ms));
    let index = IndexStore::start_background(Some(main_hwnd));

    let mut qs = QuickSettingsFlyout::new(&engine, TAG_QS, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create QuickSettings flyout: {e}")));
    let mut start_menu = StartMenuFlyout::new(&engine, TAG_START, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create Start Menu flyout: {e}")));
    taskbar.start_pin_snapshot = Some(start_menu.native_pin_snapshot());
    let mut context_menu = ModernContextMenu::new(&engine, TAG_CTX, TAG_CTX_SUB, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create Context Menu: {e}")));
    let mut ime_switcher = ImeSwitcherFlyout::new(&engine, TAG_IME_SWITCHER, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create IME Switcher: {e}")));
    qs.host.set_vsync_driven(true);
    start_menu.host.set_vsync_driven(true);
    let mons = native::enumerate_monitors();
    if let Some(mon) = mons.iter().find(|m| m.is_primary).or_else(|| mons.first()) {
        start_menu.warm_backdrop(&cfg, mon);
    }
    context_menu.host.set_vsync_driven(true);
    context_menu.sub_host.set_vsync_driven(true);
    ime_switcher.host.set_vsync_driven(true);
    let self_tray: Option<AppTrayIcon> = None;
    let is_autostart = args.iter().any(|a| a == "--autostart" || a == "--background");
    let force_settings = args.iter().any(|a| a == "--settings");
    let was_updated = args.iter().any(|a| a == "--updated");

    let app = AppRuntime {
        display_topology: None,
        cfg: cfg.clone(),
        persisted_cfg: cfg.clone(),
        last_applied_cfg: cfg.clone(),
        session,
        engine,
        hub,
        last_sys,
        last_icon_trim_check: Instant::now(),
        telemetry_active: false,
        telemetry_demand: services::telemetry::TelemetryDemand::default(),
        index,
        taskbar,
        self_tray,
        qs,
        calendar: None,
        notifications: None,
        notif_banner: None,
        seen_banner_notif_ids: HashSet::new(),
        banner_seeded: false,
        start_menu,
        launcher: None,
        task_view: None,
        context_menu,
        ime_switcher,
        monitor_panel: None,
        active_tsf_menu_btn: None,
        last_qs_open_sent: false,
        settings_win: None,
        settings_live_preview: None,
        watchdog_handle: None,
        shutting_down_for_restart: false,
        expected_user_exit: false,
    };
    RUNTIME.with(|cell| {
        *cell.borrow_mut() = Some(app);
    });
    if cfg.notif_takeover_enabled {
        services::notif_takeover::sync_takeover(true, cfg.notif_takeover_mode);
    }
    RUNTIME.with(|cell| {
        let seed_sys = cell.borrow().as_ref().map(|a| Arc::clone(&a.last_sys));
        if let Some(sys) = seed_sys {
            if let Some(app) = cell.borrow_mut().as_mut() {
                if sys.notifications_ready {
                    app.seed_banner_notifications(&sys);
                }
            }
        }
    });
    // Now that the new engine & replacement bar swapchains are warmed up, cover the taskbar strip FIRST
    // and then signal the old instance to quit seamlessly underneath the cover.
    if _mtx_guard.is_none() {
        if handoff_hwnd.is_some() {
            RUNTIME.with(|cell| {
                let mut guard = cell.borrow_mut();
                if let Some(app) = guard.as_mut() {
                    if app.effective_hide_native() {
                        app.taskbar.prepare_and_reveal_for_handoff(&app.cfg);
                    }
                }
            });
        }
        if let Some(old_hwnd) = handoff_hwnd {
            unsafe {
                let _ = PostMessageW(old_hwnd, WM_APP_HANDOFF_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        _mtx_guard = acquire_single_instance_mutex(wait_pid, 200);
        if _mtx_guard.is_none() {
            RUNTIME.with(|cell| {
                *cell.borrow_mut() = None;
            });
            if !downloaded_update_child {
                restore_native_taskbar_now();
            }
            unsafe { CoUninitialize() };
            return;
        }
    }
    if downloaded_update_child {
        _guard = NativeTaskbarGuard::new();
        install_panic_restore_hook();
    }
    services::updates::publish_taskbar_session(main_hwnd, session == TaskbarSession::Preview);
    services::updates::spawn_post_update_cleanup();
    let init_hk = RUNTIME.with(|cell| {
        let mut guard = cell.borrow_mut();
        if let Some(app) = guard.as_mut() {
            app.taskbar.render_all();
            if app.effective_hide_native() {
                match app.taskbar.begin_or_defer_native_takeover(false) {
                    taskbar::window::TakeoverAttempt::Committed => {
                        app.sync_watchdog();
                        if app.cfg.bar_style == BarStyle::FloatingDock || app.cfg.is_auto_hide_active() {
                            app.taskbar.schedule_workarea_release_refit();
                        }
                    }
                    taskbar::window::TakeoverAttempt::Deferred => {}
                    taskbar::window::TakeoverAttempt::Failed => {
                        app.cfg.hide_native_taskbar = false;
                        app.last_applied_cfg.hide_native_taskbar = false;
                    }
                }
            }
            app.sync_display_layout();
            app.sync_self_tray();
            if was_updated && app.cfg.update_show_notes_after {
                app.ensure_settings_win();
                if let Some(settings) = &mut app.settings_win {
                    settings.open_updates_changelog(&app.engine, &app.cfg);
                }
                app.sync_open_flyouts_to_taskbar();
            } else if force_settings
                || (!is_autostart
                    && !app.taskbar.bars_active()
                    && !app.taskbar.is_native_takeover_pending())
            {
                app.open_settings_window(SettingsTab::Material);
            }
            app.sync_telemetry_sampling();
            let _ = set_win_key_wake_enabled(app.wants_win_key_wake());
            Some(app.effective_hotkeys())
        } else {
            None
        }
    });
    if let Some(hk) = init_hk {
        sync_global_hotkey_hook(main_hwnd, &hk);
        RUNTIME.with(|cell| {
            if let Ok(guard) = cell.try_borrow() {
                if let Some(app) = guard.as_ref() {
                    app.taskbar.sync_ime_watcher_flags();
                }
            }
        });
    }

    let restore_watch_stop = unsafe { CreateEventW(None, true, false, None).ok() };
    let restore_watch_join = if let (Some(rh), Some(sh)) = (restore_ev.0, restore_watch_stop) {
        let rh_raw = rh.0 as isize;
        let sh_raw = sh.0 as isize;
        let hwnd_raw = main_hwnd.0 as isize;
        std::thread::Builder::new()
            .name("batten-restore-watch".into())
            .spawn(move || unsafe {
                let hs = [HANDLE(rh_raw as *mut _), HANDLE(sh_raw as *mut _)];
                let wr = WaitForMultipleObjects(&hs, false, INFINITE);
                if wr == WAIT_OBJECT_0 {
                    services::stop_all_service_delivery();
                    let hwnd = windows::Win32::Foundation::HWND(hwnd_raw as *mut _);
                    let mut delivered = false;
                    for _ in 0..50 {
                        if !IsWindow(hwnd).as_bool() {
                            break;
                        }
                        if PostMessageW(hwnd, WM_APP_EMERGENCY_RESTORE, WPARAM(0), LPARAM(0)).is_ok() {
                            delivered = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    if !delivered {
                        restore_native_taskbar_now();
                    }
                }
            })
            .ok()
    } else {
        None
    };

    let emergency_msg_exit = Cell::new(false);
    let dispatch_win_msg = |msg: &MSG| unsafe {
        match msg.message {
            WM_APP_STATE_UPDATED => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let sys = app.hub.snapshot_arc();
                            app.last_sys = Arc::clone(&sys);
                            app.taskbar.update_system_state(Arc::clone(&sys));
                            if let Some(settings) = &mut app.settings_win {
                                settings.set_live_system_state(Arc::clone(&sys));
                                if settings.visible && settings.active_tab() == SettingsTab::Monitor
                                    && !settings.is_minimized()
                                {
                                    settings.render_and_present(&app.engine, &app.cfg);
                                }
                            }
                            app.maybe_trim_shared_app_icons(false);
                            app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
                            if let Some(monitor_panel) = &mut app.monitor_panel {
                                monitor_panel.redraw_if_visible(&app.engine, &app.cfg, &sys);
                            }
                            if let Some(notifications) = app.notifications.as_mut().filter(|p| p.host.visible) {
                                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                                notifications.redraw_if_visible(&app.engine, &app.cfg, &sys, &idx);
                            }
                            services::notif_takeover::ensure_takeover_healthy(
                                app.cfg.notif_takeover_enabled,
                                app.cfg.notif_takeover_mode,
                            );
                            app.handle_new_notifications_for_banner(&sys);
                            if let Some(calendar) = &mut app.calendar {
                                calendar.tick_clock(&app.engine, &app.cfg);
                            }
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TRAY_UPDATED => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.taskbar.sync_tray_partition();
                            if !app.taskbar.is_animating() {
                                app.taskbar.render_dirty_bars();
                            }
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_INDEX_UPDATED => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                            if app.start_menu.host.visible {
                                app.start_menu.render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned);
                                app.start_menu.present_after_render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned, false, false);
                            } else {
                                app.start_menu.prefetch_pinned_icons(&app.cfg, &idx);
                            }
                            if let Some(launcher) = app.launcher.as_mut().filter(|p| p.host.visible) {
                                launcher.render(&app.engine, &app.cfg, &idx);
                                launcher.present_after_render(&app.engine, &app.cfg, &idx, false, false);
                            }
                        }
                    }
                });
                drain_deferred_events();
            }
            native::WM_APP_FOCUS_TASKBAR if msg.hwnd == main_hwnd => {
                RUNTIME.with(|cell| {
                    if let Ok(mut slot) = cell.try_borrow_mut() {
                        if let Some(app) = slot.as_mut().filter(|app| app.taskbar.is_native_taken_over()) {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.focus_keyboard_on_monitor(&mon, msg.wParam.0 != 0);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_QS => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            let anchor = app.taskbar.control_anchor_on_monitor(
                                &mon,
                                taskbar::window::BarControlKind::QuickSettings,
                            );
                            app.toggle_qs(anchor);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_NOTIFICATIONS => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            let anchor = app.taskbar.control_anchor_on_monitor(
                                &mon,
                                taskbar::window::BarControlKind::Notifications,
                            );
                            app.toggle_notif(anchor);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_IME_SWITCH_STEP => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.hide_all_flyouts_except(TAG_IME_SWITCHER);
                            let mon = app.hotkey_target_monitor();
                            app.ime_switcher.open_or_step(
                                &app.engine,
                                &app.cfg,
                                &mon,
                                msg.wParam.0 != 0,
                            );
                            app.sync_open_flyouts_to_taskbar();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_IME_SWITCH_COMMIT => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            if let Some(prof) = app.ime_switcher.commit_and_hide() {
                                let prev_fg = app.taskbar.last_external_fg_hwnd();
                                restore_external_foreground_for_ime_switch(prev_fg);
                                request_ime_activate_async(prof, prev_fg);
                            }
                            app.sync_open_flyouts_to_taskbar();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_IME_SWITCH_CANCEL => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.ime_switcher.cancel_and_hide();
                            app.sync_open_flyouts_to_taskbar();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_START => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            if !app.cfg.custom_start_menu {
                                app.hide_all_flyouts_except(0);
                                native::trigger_native_start_menu();
                                return;
                            }
                            let anchor = app.taskbar.control_anchor_on_monitor(
                                &mon,
                                taskbar::window::BarControlKind::Start,
                            );
                            app.toggle_start(anchor);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_SEARCH => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            if !app.cfg.custom_search {
                                app.hide_all_flyouts_except(0);
                                native::trigger_native_search();
                                return;
                            }
                            let anchor = app.taskbar.control_anchor_on_monitor(
                                &mon,
                                taskbar::window::BarControlKind::Search,
                            );
                            app.toggle_launcher(Some(anchor));
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_TASK_VIEW => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            app.toggle_task_view(mon);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TASK_VIEW_SYNC => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            if let Some(req) = app.task_view.as_mut().and_then(|tv| tv.take_pending_menu()) {
                                app.show_task_view_context_menu(req);
                            }
                            app.sync_open_flyouts_to_taskbar();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_LAUNCHER => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            app.toggle_launcher(None);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_EMERGENCY_RESTORE => {
                emergency_msg_exit.set(true);
                crate::native::crash_diag::log_exit_event("wm_app_emergency_restore", 0, 0);
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.disarm_watchdog_for_clean_exit();
                        }
                    }
                });
                services::stop_all_service_delivery();
                restore_native_taskbar_now();
                PostQuitMessage(0);
            }
            WM_APP_HANDOFF_QUIT => {
                DispatchMessageW(msg);
                handle_pending_handoff_quit();
            }
            WM_APP_DEFERRED_REBUILD => {
                let mut repost = false;
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.taskbar.run_deferred_rebuild();
                            app.sync_engine_after_taskbar_rebuild();
                            app.process_bar_commands();
                        }
                    } else {
                        repost = true;
                    }
                });
                if repost {
                    let _ = PostMessageW(main_hwnd, WM_APP_DEFERRED_REBUILD, WPARAM(0), LPARAM(0));
                } else {
                    drain_deferred_events();
                }
            }
            WM_APP_UNHOOK_NATIVE => {
                uninstall_native_taskbar_watcher();
            }
            WM_APP_WIN_KEY_WAKE => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_OPEN_SETTINGS => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.open_current_settings_window();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_SELF_TRAY_MENU => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.show_self_tray_menu(POINT {
                                x: msg.wParam.0 as i32,
                                y: msg.lParam.0 as i32,
                            });
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_CONFIG_CHANGED => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.update_taskbar_config();
                        }
                    }
                });
                drain_deferred_events();
            }
            m if m == WM_APP + 99 => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.process_bar_commands();
                        }
                    }
                });
                drain_deferred_events();
            }
            _ => {
                let _ = TranslateMessage(msg);
                DispatchMessageW(msg);
                if handle_pending_handoff_quit() {
                    return;
                }
                drain_deferred_events();
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.process_bar_commands();
                        }
                    }
                });
                drain_deferred_events();
            }
        }
        drain_pending_modal_actions();
        crate::render::drain_retired_winrt_compositors(false);
    };

    let mut exit_code: i32 = 0;
    let mut saw_wm_quit = false;
    let mut wm_quit_code: u32 = 0;
    let mut exit_reason: Option<&'static str> = None;
    unsafe {
        let mut msg = MSG::default();
        let mut consecutive_fast_dwm_flush = 0;
        let mut last_vsync_frame_at: Option<Instant> = None;
        'main_loop: loop {
            if handle_pending_handoff_quit() {
                break 'main_loop;
            }
            if native::is_emergency_restore_signaled(restore_ev.0) {
                exit_reason = Some("emergency_restore_event");
                break 'main_loop;
            }
            let is_anim = RUNTIME.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(AppRuntime::is_any_animating))
                    .unwrap_or(false)
            });
            if is_anim {
                let mut processed = 0u32;
                while processed < 64 && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    processed += 1;
                    if msg.message == WM_QUIT {
                        saw_wm_quit = true;
                        wm_quit_code = msg.wParam.0 as u32;
                        break 'main_loop;
                    }
                    dispatch_win_msg(&msg);
                    if handle_pending_handoff_quit() {
                        break 'main_loop;
                    }
                    if native::is_emergency_restore_signaled(restore_ev.0) {
                        exit_reason = Some("emergency_restore_event");
                        break 'main_loop;
                    }
                }
                let ticked = RUNTIME.with(|cell| {
                    cell.try_borrow_mut()
                        .ok()
                        .and_then(|mut g| {
                            g.as_mut().map(|a| {
                                let t = a.tick_all_vsync();
                                a.process_bar_commands();
                                t
                            })
                        })
                        .unwrap_or(false)
                });
                drain_deferred_events();
                if handle_pending_handoff_quit() {
                    break 'main_loop;
                }
                if ticked {
                    let hz = RUNTIME.with(|cell| {
                        cell.try_borrow()
                            .ok()
                            .and_then(|g| {
                                g.as_ref().map(|a| {
                                    a.taskbar.max_refresh_hz().max(
                                        a.settings_win.as_ref().map_or(60, SettingsWindow::display_hz),
                                    )
                                })
                            })
                            .unwrap_or(60)
                    });
                    let vsync_fallback_ms = crate::native::frame_interval_ms(hz).min(8) as u64;
                    let frame_interval = Duration::from_secs_f64(1.0 / f64::from(hz.max(30)));
                    let flush_started = Instant::now();
                    let frame_elapsed = last_vsync_frame_at.replace(flush_started)
                        .map(|last| flush_started.duration_since(last));
                    let dwm_ok = DwmFlush().is_ok();
                    let flush_elapsed_dur = flush_started.elapsed();
                    let flush_ms = flush_elapsed_dur.as_millis() as u64;
                    if flush_ms >= crate::native::crash_diag::SLOW_OP_LOG_THRESHOLD_MS {
                        crate::native::crash_diag::log_slow_op_event(
                            "dwm_flush",
                            flush_ms,
                            if dwm_ok { "ok=true" } else { "ok=false" },
                        );
                    }
                    if should_sleep_after_dwm_flush(
                        dwm_ok, flush_elapsed_dur, frame_elapsed, frame_interval, &mut consecutive_fast_dwm_flush,
                    ) {
                        std::thread::sleep(Duration::from_millis(vsync_fallback_ms));
                    }
                }
            } else {
                consecutive_fast_dwm_flush = 0;
                last_vsync_frame_at = None;
                let mut wait_handles = [HANDLE::default(); 1];
                let has_restore = restore_ev.0.map(|h| !h.0.is_null()).unwrap_or(false);
                let wait_slice: Option<&[HANDLE]> = if let Some(h) = restore_ev.0.filter(|h| !h.0.is_null()) {
                    wait_handles[0] = h;
                    Some(&wait_handles)
                } else {
                    None
                };
                let wr = MsgWaitForMultipleObjectsEx(
                    wait_slice,
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
                if wr == WAIT_FAILED {
                    let err = GetLastError();
                    eprintln!("[Batten] MsgWaitForMultipleObjectsEx failed: {:?}", err);
                    exit_code = 1;
                    exit_reason = Some("msg_wait_failed");
                    crate::native::crash_diag::log_exit_event("msg_wait_failed", 1, err.0);
                    break 'main_loop;
                }
                if has_restore && wr == WAIT_OBJECT_0 {
                    exit_reason = Some("emergency_restore_event");
                    break 'main_loop;
                }
                let mut processed = 0u32;
                while processed < 64 && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    processed += 1;
                    if msg.message == WM_QUIT {
                        saw_wm_quit = true;
                        wm_quit_code = msg.wParam.0 as u32;
                        break 'main_loop;
                    }
                    dispatch_win_msg(&msg);
                    if handle_pending_handoff_quit() {
                        break 'main_loop;
                    }
                    if native::is_emergency_restore_signaled(restore_ev.0) {
                        exit_reason = Some("emergency_restore_event");
                        break 'main_loop;
                    }
                }
            }
        }
    }

    stop_global_hotkey_hook();
    if let Some(sh) = restore_watch_stop {
        unsafe {
            let _ = SetEvent(sh);
        }
        if let Some(h) = restore_watch_join {
            let _ = h.join();
        }
        unsafe {
            let _ = CloseHandle(sh);
        }
    }
    let emergency_exit = native::is_emergency_restore_signaled(restore_ev.0) || emergency_msg_exit.get();
    let (clean_handoff_restart, expected_user_exit) = RUNTIME.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|a| (a.shutting_down_for_restart, a.expected_user_exit)))
            .unwrap_or((false, false))
    });
    let clean_handoff_restart = !emergency_exit && clean_handoff_restart;
    if exit_reason == Some("emergency_restore_event") {
        crate::native::crash_diag::log_exit_event("emergency_restore_event", exit_code, 0);
    } else if exit_reason.is_none()
        && !clean_handoff_restart
        && !expected_user_exit
        && !emergency_exit
    {
        crate::native::crash_diag::log_exit_event(
            if saw_wm_quit {
                "unexpected_wm_quit"
            } else {
                "unexpected_main_loop_break"
            },
            exit_code,
            wm_quit_code,
        );
    }
    if clean_handoff_restart {
        _guard.disarm();
    }
    services::stop_all_service_delivery();
    DEFERRED_EVENTS.with(|q| q.borrow_mut().clear());
    if emergency_exit
        || (expected_user_exit && crate::native::has_active_native_takeover_state())
    {
        restore_native_taskbar_now();
    } else if !clean_handoff_restart {
        restore_native_taskbar_if_taken_over();
    }
    RUNTIME.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(app) = guard.as_mut() {
                app.hub.shutdown();
                if !clean_handoff_restart && app.taskbar.is_native_taken_over() {
                    let _ = app.taskbar.commit_native_takeover(false);
                }
                if clean_handoff_restart || !crate::native::has_active_native_takeover_state() {
                    app.disarm_watchdog_for_clean_exit();
                } else {
                    app.abandon_watchdog_for_recovery();
                }
                if let Some(mut st) = app.self_tray.take() {
                    st.remove();
                }
            }
        }
        *cell.borrow_mut() = None;
    });
    if emergency_exit
        || (expected_user_exit && crate::native::has_active_native_takeover_state())
    {
        restore_native_taskbar_now();
    } else if !clean_handoff_restart {
        restore_native_taskbar_if_taken_over();
    }
    if !clean_handoff_restart {
        services::notif_takeover::emergency_restore_notif_takeover();
    }
    crate::native::clear_virtual_desktop_manager_cache();
    crate::render::clear_render_thread_caches();
    unsafe { CoUninitialize() };
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}
