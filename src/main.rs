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
    set_win_key_wake_enabled, shell_open, shell_reveal_in_file_manager, stop_global_hotkey_hook,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskbarSession {
    Preview,
    Replacement,
}

impl TaskbarSession {
    fn from_args(args: &[String]) -> Self {
        if args.iter().any(|arg| arg == "--keep-native") {
            Self::Preview
        } else {
            Self::Replacement
        }
    }

    fn restart_flags(self) -> &'static str {
        match self {
            Self::Preview => "--no-elevate-sync --keep-native",
            Self::Replacement => "--no-elevate-sync --replace-native",
        }
    }
}

#[cfg(test)]
mod taskbar_session_tests {
    use super::TaskbarSession;

    #[test]
    fn launches_the_replacement_by_default_and_preserves_preview() {
        assert!(TaskbarSession::from_args(&[]) == TaskbarSession::Replacement);
        assert!(TaskbarSession::from_args(&["--background".into()]) == TaskbarSession::Replacement);
        assert!(TaskbarSession::from_args(&["--replace-native".into()]) == TaskbarSession::Replacement);
        assert!(TaskbarSession::from_args(&["--keep-native".into()]) == TaskbarSession::Preview);
    }
}

fn should_handoff_focus_to_bar(
    fg: HWND,
    matches_popup: bool,
    allow_external: bool,
    is_bar_chrome: impl FnOnce(HWND) -> bool,
) -> bool {
    fg.0.is_null() || matches_popup || (allow_external && !is_bar_chrome(fg))
}

#[cfg(test)]
mod popup_focus_tests {
    use super::{should_handoff_focus_to_bar, HWND};

    #[test]
    fn hands_off_owned_popup_focus_but_preserves_another_flyout() {
        let fg = HWND(std::ptr::dangling_mut());

        for allow_external in [false, true] {
            let can_handoff = |matches_popup| {
                should_handoff_focus_to_bar(fg, matches_popup, allow_external, |_| true)
            };
            assert!(can_handoff(true));
            assert!(!can_handoff(false));
        }
    }
}

struct AppRuntime {
    display_topology: Option<String>,
    cfg: Config,
    persisted_cfg: Config,
    last_applied_cfg: Config,
    session: TaskbarSession,
    engine: Arc<RenderEngine>,
    hub: ServiceHub,
    last_sys: Arc<SystemState>,
    last_icon_trim_check: Instant,
    telemetry_active: bool,
    telemetry_demand: services::telemetry::TelemetryDemand,
    index: Arc<Mutex<IndexStore>>,
    taskbar: Box<TaskbarManager>,
    self_tray: Option<AppTrayIcon>,
    qs: QuickSettingsFlyout,
    calendar: Option<CalendarFlyout>,
    notifications: Option<NotificationFlyout>,
    notif_banner: Option<Box<NotificationBannerHost>>,
    seen_banner_notif_ids: HashSet<i64>,
    banner_seeded: bool,
    start_menu: StartMenuFlyout,
    launcher: Option<LauncherFlyout>,
    task_view: Option<Box<TaskViewFlyout>>,
    context_menu: ModernContextMenu,
    ime_switcher: ImeSwitcherFlyout,
    monitor_panel: Option<MonitorPanelFlyout>,
    active_tsf_menu_btn: Option<TsfLangBarButton>,
    last_qs_open_sent: bool,
    settings_win: Option<SettingsWindow>,
    settings_live_preview: Option<SettingsLivePreview>,
    watchdog_handle: Option<native::watchdog::WatchdogHandle>,
    shutting_down_for_restart: bool,
    expected_user_exit: bool,
}

impl AppRuntime {
    fn ensure_calendar(&mut self) -> Option<&mut CalendarFlyout> {
        if self.calendar.is_none() {
            let mut flyout = CalendarFlyout::new(&self.engine, TAG_CAL, on_popup_event)
                .map_err(|err| eprintln!("[Batten] Could not create CalendarFlyout: {err}"))
                .ok()?;
            flyout.host.set_vsync_driven(true);
            self.calendar = Some(flyout);
        }
        self.calendar.as_mut()
    }

    fn ensure_notifications(&mut self) -> Option<&mut NotificationFlyout> {
        if self.notifications.is_none() {
            let mut flyout = NotificationFlyout::new(&self.engine, TAG_NOTIF, on_popup_event)
                .map_err(|err| eprintln!("[Batten] Could not create NotificationFlyout: {err}"))
                .ok()?;
            flyout.host.set_vsync_driven(true);
            self.notifications = Some(flyout);
        }
        self.notifications.as_mut()
    }

    fn ensure_notif_banner(&mut self) -> Option<&mut Box<NotificationBannerHost>> {
        if self.notif_banner.is_none() {
            let host = NotificationBannerHost::new(&self.engine, &self.cfg)
                .map_err(|err| eprintln!("[Batten] Could not create NotificationBannerHost: {err}"))
                .ok()?;
            self.notif_banner = Some(host);
        }
        self.notif_banner.as_mut()
    }

    fn seed_banner_notifications(&mut self, sys: &SystemState) {
        for item in &sys.notifications {
            if item.id != 0 {
                self.seen_banner_notif_ids.insert(item.id);
            }
        }
        self.banner_seeded = true;
    }

    fn handle_new_notifications_for_banner(&mut self, sys: &SystemState) {
        if !sys.notifications_ready {
            return;
        }
        if !self.banner_seeded {
            self.seed_banner_notifications(sys);
            return;
        }
        if !self.cfg.notif_takeover_enabled || self.cfg.dnd_enabled {
            for item in &sys.notifications {
                if item.id != 0 {
                    self.seen_banner_notif_ids.insert(item.id);
                }
            }
            return;
        }

        let ft = unsafe {
            windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime()
        };
        let now_ft = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);

        let mut fresh_items = Vec::new();
        for item in &sys.notifications {
            if item.id == 0 || self.seen_banner_notif_ids.contains(&item.id) {
                continue;
            }
            self.seen_banner_notif_ids.insert(item.id);
            if item.read {
                continue;
            }
            let recent = if item.arrival_time > 0 {
                now_ft.saturating_sub(item.arrival_time as u64) <= 150_000_000
            } else {
                true
            };
            if recent {
                fresh_items.push(item.clone());
            }
        }

        if self.seen_banner_notif_ids.len() > 2048 {
            let live_ids: HashSet<i64> = sys.notifications.iter().map(|n| n.id).collect();
            self.seen_banner_notif_ids.retain(|id| live_ids.contains(id));
        }

        if fresh_items.is_empty() {
            return;
        }
        services::notif_takeover::sweep_existing_native_toast_windows();

        let cfg = self.cfg.clone();
        let (target_mon, target_fs) = match self
            .taskbar
            .resolve_banner_delivery(cfg.notif_banner_screen, cfg.notif_banner_fullscreen)
        {
            BannerTargetPlan::Show {
                monitor,
                is_fullscreen,
                ..
            } => (monitor, is_fullscreen),
            BannerTargetPlan::Suppress => return,
        };
        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
        let engine = Arc::clone(&self.engine);
        let mut pushed_any = false;

        if let Some(banner) = self.ensure_notif_banner() {
            for item in fresh_items.into_iter().rev() {
                pushed_any |= banner.push_notification(
                    item,
                    None,
                    &cfg,
                    &target_mon,
                    target_fs,
                    &idx,
                    &engine,
                );
            }
        }

        if pushed_any {
            if cfg.notif_takeover_play_sound
                && services::notif_takeover::active_suppression_engine()
                    == services::notif_takeover::ActiveSuppressionEngine::FocusAssist
            {
                services::notif_takeover::play_notif_sound(
                    cfg.notif_takeover_sound_preset,
                    &cfg.notif_takeover_custom_sound_path,
                );
            }
            self.wake_main_loop_if_animating();
        }
    }

    fn process_notif_banner_actions(&mut self) {
        let actions = match self.notif_banner.as_mut() {
            Some(b) => b.drain_actions(),
            None => return,
        };
        for act in actions {
            match act {
                BannerAction::CopyToastFeedback => {}
                BannerAction::ActivateNotification(item) => {
                    let tray_icons = self.taskbar.tray_snapshot();
                    let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                    services::notifications::activate_notification_item(&item, tray_icons, idx);
                    if item.id > 0 {
                        self.hub.dismiss_notification_now(item.id);
                    }
                }
                BannerAction::ActivateToastButton(item, btn) => {
                    let tray_icons = self.taskbar.tray_snapshot();
                    let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                    services::notifications::activate_toast_action(&item, &btn, tray_icons, idx);
                    if item.id > 0 {
                        self.hub.dismiss_notification_now(item.id);
                    }
                }
                BannerAction::ActivateImWindow(hw) => {
                    let _ = force_activate_window(HWND(hw as *mut _));
                }
                BannerAction::MuteApp(app_id) => {
                    let _ = self.commit_persisted_field(|c| {
                        if !c
                            .notif_banner_blocked_apps
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(&app_id))
                        {
                            c.notif_banner_blocked_apps.push(app_id.clone());
                        }
                    });
                    if let Some(banner) = &mut self.notif_banner {
                        banner.update_config(&self.cfg);
                    }
                }
                BannerAction::OpenNotificationCenter(pt) => {
                    self.toggle_notif(pt);
                }
            }
        }
    }

    fn ensure_launcher(&mut self) -> Option<&mut LauncherFlyout> {
        if self.launcher.is_none() {
            let mut flyout = LauncherFlyout::new(&self.engine, TAG_LAUNCH, on_popup_event)
                .map_err(|err| eprintln!("[Batten] Could not create LauncherFlyout: {err}"))
                .ok()?;
            flyout.host.set_vsync_driven(true);
            self.launcher = Some(flyout);
        }
        self.launcher.as_mut()
    }

    fn ensure_monitor_panel(&mut self) -> Option<&mut MonitorPanelFlyout> {
        if self.monitor_panel.is_none() {
            let mut flyout = MonitorPanelFlyout::new(&self.engine, TAG_MON_PANEL, on_popup_event)
                .map_err(|err| eprintln!("[Batten] Could not create MonitorPanelFlyout: {err}"))
                .ok()?;
            flyout.host.set_vsync_driven(true);
            self.monitor_panel = Some(flyout);
        }
        self.monitor_panel.as_mut()
    }

    fn ensure_settings_win(&mut self) -> Option<&mut SettingsWindow> {
        if self.settings_win.is_none() {
            let mut settings = SettingsWindow::new(&self.engine, 1, on_settings_event)
                .map_err(|err| eprintln!("[Batten] Could not create settings window: {err}"))
                .ok()?;
            settings.set_session(self.session == TaskbarSession::Replacement);
            settings.set_vsync_driven(true);
            settings.sync_external_saved(&self.persisted_cfg);
            settings.set_live_system_state(Arc::clone(&self.last_sys));
            self.settings_win = Some(settings);
        }
        self.settings_win.as_mut()
    }

    fn ensure_task_view(&mut self) -> Option<&mut Box<TaskViewFlyout>> {
        if self.task_view.is_none() {
            // The window procedure retains the flyout's address while its panes exist.
            let mut flyout = Box::new(TaskViewFlyout::new(Arc::clone(&self.engine), self.taskbar.main_hwnd)?);
            flyout.set_allowed_menu_hwnd(self.context_menu.host.hwnd);
            flyout.set_vsync_driven(true);
            self.task_view = Some(flyout);
        }
        self.task_view.as_mut()
    }

    fn is_any_animating(&self) -> bool {
        self.taskbar.is_animating()
            || self.start_menu.is_animating()
            || self.launcher.as_ref().is_some_and(|p| p.is_animating())
            || self.qs.is_animating_with(&self.cfg, &self.last_sys)
            || self.calendar.as_ref().is_some_and(|p| p.is_animating())
            || self.notifications.as_ref().is_some_and(|p| p.is_animating())
            || self.notif_banner.as_ref().is_some_and(|p| p.is_animating())
            || self.monitor_panel.as_ref().is_some_and(|p| p.is_animating())
            || self.context_menu.is_animating()
            || self.ime_switcher.is_animating()
            || self.task_view.as_ref().is_some_and(|p| p.is_animating())
            || self.settings_win.as_ref().is_some_and(SettingsWindow::is_animating)
    }

    fn tick_all_vsync(&mut self) -> bool {
        let mut any = self.taskbar.tick_vsync_frame();
        any |= self.start_menu.tick_vsync();
        if let Some(p) = &mut self.launcher {
            any |= p.tick_vsync();
        }
        if self.qs.is_animating_with(&self.cfg, &self.last_sys) {
            any |= self.qs.tick_vsync_with(&self.engine, &self.cfg, &self.last_sys);
        }
        if let Some(p) = &mut self.calendar {
            any |= p.tick_vsync();
        }
        if let Some(p) = &mut self.notifications {
            if p.has_internal_anim() {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                any |= p.tick_vsync_with(&self.engine, &self.cfg, &self.last_sys, &idx);
            } else {
                any |= p.tick_vsync();
            }
        }
        let mut relocate_mon: Option<MonitorDesc> = None;
        let mut hide_banner_for_fs = false;
        if let Some(banner) = &mut self.notif_banner {
            if banner.is_visible()
                && !banner.is_pinned_preview()
                && matches!(
                    self.cfg.notif_banner_fullscreen,
                    NotifFullscreenBehavior::Suppress | NotifFullscreenBehavior::RedirectToOtherScreen
                )
                && self.taskbar.is_monitor_fullscreen_cached(banner.canvas_mon_handle())
            {
                if self.cfg.notif_banner_fullscreen == NotifFullscreenBehavior::RedirectToOtherScreen {
                    match self.taskbar.resolve_banner_delivery(
                        self.cfg.notif_banner_screen,
                        self.cfg.notif_banner_fullscreen,
                    ) {
                        BannerTargetPlan::Show { monitor, .. }
                            if monitor.handle != banner.canvas_mon_handle() =>
                        {
                            relocate_mon = Some(monitor);
                        }
                        _ => hide_banner_for_fs = true,
                    }
                } else {
                    hide_banner_for_fs = true;
                }
            }
            if hide_banner_for_fs {
                banner.hide_and_trim();
            } else {
                if let Some(ref next_mon) = relocate_mon {
                    let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                    banner.relocate_to_monitor(next_mon, &self.cfg, &idx, &self.engine);
                }
                if banner.is_animating() {
                    let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                    any |= banner.tick_vsync(&self.engine, &self.cfg, &idx);
                }
            }
        }
        self.process_notif_banner_actions();
        if let Some(p) = &mut self.monitor_panel {
            any |= p.tick_vsync();
        }
        any |= self.context_menu.tick_vsync();
        any |= self.ime_switcher.tick_vsync(&self.engine, &self.cfg);
        if let Some(p) = &mut self.task_view {
            any |= p.tick_vsync();
        }
        let settings_effect = if let Some(settings) = &mut self.settings_win {
            if settings.is_animating() {
                let (moving, effect) = settings.tick_vsync(&self.engine, &self.cfg);
                any |= moving;
                effect
            } else {
                SettingsSideEffect::None
            }
        } else {
            SettingsSideEffect::None
        };
        if !matches!(settings_effect, SettingsSideEffect::None) {
            unsafe {
                apply_settings_side_effect(self, settings_effect);
            }
        }
        any
    }

    fn wake_main_loop_if_animating(&self) {
        if self.is_any_animating() && !self.taskbar.main_hwnd.0.is_null() {
            unsafe { let _ = PostMessageW(self.taskbar.main_hwnd, WM_NULL, WPARAM(0), LPARAM(0)); }
        }
    }

    fn maybe_trim_shared_app_icons(&mut self, force: bool) {
        if force || self.last_icon_trim_check.elapsed() >= Duration::from_secs(30) {
            self.last_icon_trim_check = Instant::now();
            let search_visible = self.start_menu.host.visible
                || self.launcher.as_ref().is_some_and(|p| p.host.visible);
            let _ = flyouts::trim_shared_app_icons_if_idle(Duration::from_secs(60), search_visible);
        }
    }

    fn invalidate_flyout_backdrops(&mut self) {
        self.qs.host.invalidate_backdrop();
        self.start_menu.host.invalidate_backdrop();
        self.context_menu.host.invalidate_backdrop();
        self.context_menu.sub_host.invalidate_backdrop();
        self.ime_switcher.host.invalidate_backdrop();
        if self.calendar.as_ref().is_some_and(|p| !p.host.visible) {
            self.calendar = None;
        } else if let Some(p) = &mut self.calendar {
            p.host.invalidate_backdrop();
        }
        if self.notifications.as_ref().is_some_and(|p| !p.host.visible) {
            self.notifications = None;
        } else if let Some(p) = &mut self.notifications {
            p.host.invalidate_backdrop();
        }
        if self.notif_banner.as_ref().is_some_and(|p| !p.is_visible()) {
            self.notif_banner = None;
        } else if let Some(p) = &mut self.notif_banner {
            p.invalidate_backdrop();
        }
        if self.launcher.as_ref().is_some_and(|p| !p.host.visible) {
            self.launcher = None;
        } else if let Some(p) = &mut self.launcher {
            p.host.invalidate_backdrop();
        }
        if self.monitor_panel.as_ref().is_some_and(|p| !p.host.visible) {
            self.monitor_panel = None;
        } else if let Some(p) = &mut self.monitor_panel {
            p.host.invalidate_backdrop();
        }
        if self.task_view.as_ref().is_some_and(|p| !p.visible) {
            self.task_view = None;
        }
    }

    fn sync_engine_after_taskbar_rebuild(&mut self) {
        let fresh = self.taskbar.engine_arc();
        if Arc::ptr_eq(&self.engine, &fresh) {
            return;
        }
        self.engine = fresh;
        self.invalidate_flyout_backdrops();
        if let Some(settings) = &mut self.settings_win {
            settings.invalidate_wallpaper_cache();
            if settings.visible && !settings.is_minimized() {
                settings.render_and_present(&self.engine, &self.cfg);
            }
        }
    }

    fn settings_tab(&self) -> SettingsTab {
        self.settings_win.as_ref().map_or(SettingsTab::Material, SettingsWindow::active_tab)
    }

    fn open_current_settings_window(&mut self) {
        self.open_settings_window(self.settings_tab());
    }

    fn apply_layout(&mut self, layout: &profiles::Layout) -> bool {
        if profiles::Layout::capture(&self.persisted_cfg) != *layout {
            let mut saved = self.persisted_cfg.clone();
            layout.apply_to(&mut saved);
            if !self.apply_persisted_snapshot(saved) {
                return false;
            }
        }
        layout.apply_to(&mut self.cfg);
        if let Some(settings) = &mut self.settings_win {
            settings.sync_layout_baseline(layout);
        }
        self.finish_persisted_commit();
        unsafe { apply_settings_side_effect(self, SettingsSideEffect::ConfigPreview) };
        if let Some(settings) = &mut self.settings_win {
            settings.sync_theme(&self.cfg);
            if settings.visible && !settings.is_minimized() {
                settings.render_and_present(&self.engine, &self.cfg);
            }
        }
        self.sync_telemetry_sampling();
        true
    }

    fn sync_display_layout(&mut self) {
        self.taskbar.reconcile_monitors_if_changed();
        if let Some(banner) = &mut self.notif_banner {
            banner.sync_display_bounds(&self.cfg);
        }
        let Some(key) = profiles::topology_key(&enumerate_monitors()) else { return };
        if self.display_topology.as_ref() == Some(&key) { return; }
        if let Some(settings) = &mut self.settings_win {
            settings.refresh_profile_displays(&self.engine, &self.cfg);
        }
        match profiles::automatic_layout(&key) {
            Ok(Some(layout)) if !self.apply_layout(&layout) => return,
            Err(err) => {
                if let Some(settings) = &mut self.settings_win {
                    settings.set_save_error_and_redraw(Some(err), &self.engine, &self.cfg);
                }
                return;
            }
            _ => {}
        }
        self.display_topology = Some(key);
    }

    fn effective_hide_native(&self) -> bool {
        self.session == TaskbarSession::Replacement && self.cfg.hide_native_taskbar
    }

    fn effective_hotkeys(&self) -> config::HotkeyConfig {
        if self.session != TaskbarSession::Replacement
            || (self.cfg.game_mode_suspend_hooks && self.taskbar.any_fullscreen_hidden())
        {
            return config::HotkeyConfig::disabled();
        }
        let mut hk = self.cfg.hotkeys.clone();
        hk.intercept_win_key = hk.intercept_win_key && self.cfg.custom_start_menu;
        hk.intercept_win_s = hk.intercept_win_s && self.cfg.custom_search;
        hk.intercept_win_tab = hk.intercept_win_tab && self.cfg.custom_task_view;
        hk
    }

    fn effective_taskbar_cfg(&self) -> Config {
        let mut c = self.cfg.clone();
        c.hide_native_taskbar = self.effective_hide_native();
        c
    }

    fn wants_win_key_wake(&self) -> bool {
        if self.cfg.game_mode_suspend_hooks && self.taskbar.any_fullscreen_hidden() {
            return false;
        }
        self.session == TaskbarSession::Replacement
            && ((self.cfg.is_auto_hide_active() && self.cfg.auto_hide_wake_on_win_key)
                || self.cfg.fullscreen_avoidance)
            && self.taskbar.bars_active()
    }

    fn hotkey_target_monitor(&self) -> MonitorDesc {
        self.taskbar
            .active_fullscreen_monitor()
            .unwrap_or_else(Self::cursor_monitor)
    }

    fn hwnd_matches_popup(&self, popup_hwnd: HWND, fg: HWND) -> bool {
        if popup_hwnd.0.is_null() || fg.0.is_null() {
            return false;
        }
        if fg == popup_hwnd {
            return true;
        }
        if popup_hwnd == self.start_menu.host.hwnd {
            return self.start_menu.host.owns_hwnd(fg);
        }
        if let Some(launcher) = &self.launcher {
            if popup_hwnd == launcher.host.hwnd {
                return launcher.host.owns_hwnd(fg);
            }
        }
        if self.context_menu.owns_hwnd(popup_hwnd) {
            return self.context_menu.owns_hwnd(fg);
        }
        self.task_view
            .as_ref()
            .is_some_and(|tv| tv.owns_hwnd(popup_hwnd) && tv.owns_hwnd(fg))
    }

    fn handoff_focus_to_summoned_bar_if_needed(&mut self, from_hwnd: HWND, prefer_pt: Option<POINT>) {
        if let Some(bar_ov) = self
            .taskbar
            .fullscreen_summoned_overlay_hwnd_for_window(from_hwnd, prefer_pt)
        {
            let fg = unsafe { GetForegroundWindow() };
            if should_handoff_focus_to_bar(
                fg,
                self.hwnd_matches_popup(from_hwnd, fg),
                from_hwnd.0.is_null(),
                |hwnd| self.taskbar.is_bar_chrome_hwnd(hwnd),
            ) {
                let _ = self.taskbar.activate_bar_overlay(bar_ov);
            }
        }
    }

    fn handoff_focus_to_bar_under_cursor(&mut self, from_hwnd: HWND) -> bool {
        let mut pt = POINT::default();
        if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() } {
            if let Some(bar_ov) = self.taskbar.bar_overlay_hwnd_at_screen_point(pt) {
                self.taskbar.extend_fullscreen_transition_grace(Duration::from_millis(350));
                let fg = unsafe { GetForegroundWindow() };
                if fg != bar_ov
                    && should_handoff_focus_to_bar(
                        fg,
                        self.hwnd_matches_popup(from_hwnd, fg),
                        true,
                        |hwnd| self.taskbar.is_bar_chrome_hwnd(hwnd),
                    )
                {
                    let _ = self.taskbar.activate_bar_overlay(bar_ov);
                }
                return true;
            }
        }
        false
    }

    fn sync_win_key_wake(&self) {
        let want = self.wants_win_key_wake();
        let prev = set_win_key_wake_enabled(want);
        if prev != want {
            sync_global_hotkey_hook(self.taskbar.main_hwnd, &self.effective_hotkeys());
            self.taskbar.sync_ime_watcher_flags();
        }
    }

    fn update_taskbar_config(&mut self) {
        let eff = self.effective_taskbar_cfg();
        self.taskbar.update_config(&eff);
        services::notif_takeover::sync_takeover(
            self.cfg.notif_takeover_enabled,
            self.cfg.notif_takeover_mode,
        );
        if let Some(banner) = &mut self.notif_banner {
            banner.update_config(&self.cfg);
        }
        self.sync_watchdog();
        self.sync_win_key_wake();
        self.sync_telemetry_sampling();
    }

    fn sync_watchdog(&mut self) {
        let want = self.effective_hide_native() && self.taskbar.is_native_taken_over();
        if want {
            if self.watchdog_handle.is_none() {
                self.watchdog_handle = native::watchdog::spawn_watchdog();
            }
        } else if let Some(mut wh) = self.watchdog_handle.take() {
            wh.signal_clean_exit();
        }
    }

    fn disarm_watchdog_for_clean_exit(&mut self) {
        if let Some(mut wh) = self.watchdog_handle.take() {
            wh.signal_clean_exit();
        }
    }

    fn sync_telemetry_sampling(&mut self) {
        let settings_mon_open = self.settings_win.as_ref().is_some_and(|settings| {
            settings.visible && settings.active_tab() == SettingsTab::Monitor && !settings.is_minimized()
        });
        let panel_open = self.monitor_panel.as_ref().is_some_and(|panel| panel.host.visible);
        let demand =
            services::telemetry::TelemetryDemand::from_config(&self.cfg, settings_mon_open, panel_open);
        if demand != self.telemetry_demand {
            self.telemetry_demand = demand;
            self.hub.send(ServiceCmd::SetTelemetryDemand(demand));
        }
        let active = (!self.cfg.sys_monitor_metrics.is_empty()
            && self.cfg.show_sys_monitor
            && self.taskbar.bars_active())
            || settings_mon_open
            || panel_open;
        if active != self.telemetry_active {
            self.telemetry_active = active;
            self.hub.send(ServiceCmd::SetTelemetryActive(active));
        }
    }

    fn self_tray_tooltip(&self) -> &'static str {
        let s = strings(Lang::resolve(self.cfg.language));
        if self.taskbar.is_native_taken_over() {
            s.tray_tip_active
        } else {
            s.tray_tip_standby
        }
    }

    fn sync_self_tray(&mut self) {
        let tip = self.self_tray_tooltip();
        if let Some(st) = &mut self.self_tray {
            let _ = st.sync(tip);
        } else {
            self.self_tray = AppTrayIcon::new(self.taskbar.main_hwnd, tip);
        }
    }

    fn re_register_self_tray(&mut self) {
        let tip = self.self_tray_tooltip();
        if let Some(st) = &mut self.self_tray {
            let _ = st.re_register(tip);
        } else {
            self.self_tray = AppTrayIcon::new(self.taskbar.main_hwnd, tip);
        }
    }

    fn refresh_taskbar_drawing_counts(&mut self) -> bool {
        self.settings_win.as_mut().is_some_and(|settings| {
            settings.set_taskbar_drawing_status(self.taskbar.native_drawing_status())
        })
    }

    fn open_settings_window(&mut self, tab: SettingsTab) {
        self.hide_all_flyouts_except(0);
        self.taskbar.hide_tray_overflow();
        self.taskbar.clear_hover_and_tooltips();
        self.ensure_settings_win();
        self.refresh_taskbar_drawing_counts();
        if let Some(settings) = &mut self.settings_win {
            self.last_sys = self.hub.snapshot_arc();
            settings.set_live_system_state(Arc::clone(&self.last_sys));
            settings.set_preview_apps(self.taskbar.preview_icon_sources());
            settings.show_tab(&self.engine, &self.cfg, tab);
            self.taskbar.set_edge_trigger_preview(settings.active_edge_trigger_preview(&self.cfg));
        }
        self.sync_telemetry_sampling();
        self.sync_open_flyouts_to_taskbar();
    }

    fn show_self_tray_menu(&mut self, pt: POINT) {
        self.taskbar.finish_window_transition();
        let attached_overflow =
            self.taskbar.attach_tray_overflow_context_menu(self.context_menu.host.hwnd, pt);
        self.hide_flyouts(TAG_CTX, attached_overflow);
        let mon = Self::monitor_for_point(pt);
        let align_bottom = pt.y >= (mon.bounds.top + mon.bounds.bottom) / 2;
        let s = strings(Lang::resolve(self.cfg.language));
        let panel_items = [
            (s.search_tooltip, "\u{E721}", FluentPanel::Search),
            (s.quick_settings_title, "\u{E713}", FluentPanel::QuickSettings),
            (s.menu_calendar, "\u{E787}", FluentPanel::Calendar),
            (s.tab_start_menu, "\u{E80F}", FluentPanel::Start),
            (s.notifications_title, "\u{EA8F}", FluentPanel::Notifications),
        ];
        let mut items = Vec::new();
        for (label, glyph, panel) in panel_items {
            items.push(ContextMenuEntry::Item {
                label: label.to_string(),
                icon: MenuIcon::Glyph(glyph),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenFluentPanel(panel, pt),
            });
        }
        items.push(ContextMenuEntry::Separator);
        items.push(ContextMenuEntry::Item {
            label: s.ctx_settings.to_string(),
            icon: MenuIcon::Glyph("\u{E713}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenFluentSettings(self.settings_tab()),
        });
        if self.session == TaskbarSession::Replacement {
            items.push(ContextMenuEntry::Item {
                label: s.ctx_toggle_takeover.to_string(),
                icon: MenuIcon::Glyph("\u{E75C}"),
                danger: false,
                checked: self.taskbar.is_native_taken_over(),
                action: ContextMenuAction::ToggleNativeTakeover,
            });
        }
        items.push(ContextMenuEntry::Separator);
        items.push(ContextMenuEntry::Item {
            label: s.ctx_restart_batten.to_string(),
            icon: MenuIcon::Glyph("\u{E777}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::RestartApp,
        });
        items.push(ContextMenuEntry::Item {
            label: s.ctx_exit_batten.to_string(),
            icon: MenuIcon::Glyph("\u{E7E8}"),
            danger: true,
            checked: false,
            action: ContextMenuAction::RestoreNativeAndExit,
        });
        self.show_context_menu_with_animation(
            ContextMenuRequest { anchor: pt, align_bottom, items },
            false,
        );
    }

    fn cursor_monitor() -> MonitorDesc {
        let mut pt = POINT::default();
        let ok = unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() };
        if ok {
            Self::monitor_for_point(pt)
        } else {
            enumerate_monitors()
                .into_iter()
                .next()
                .unwrap_or_else(|| Self::monitor_for_point(POINT { x: 0, y: 0 }))
        }
    }

    fn request_restore_and_exit(&mut self) {
        self.disarm_watchdog_for_clean_exit();
        if !self.taskbar.commit_native_takeover(false) {
            self.sync_watchdog();
            return;
        }
        self.expected_user_exit = true;
        services::stop_all_service_delivery();
        unsafe { PostQuitMessage(0) };
    }

    fn request_restart_app(&mut self) {
        if !self.taskbar.release_hosted_windows() {
            return;
        }
        if !native::restart_same_privilege_for_hwnd_with_flags(
            self.taskbar.main_hwnd,
            self.session.restart_flags(),
        ) {
            return;
        }
        // Keep current bars rendered & alive until the new instance sends WM_APP_HANDOFF_QUIT after warmup.
    }

    fn handle_handoff_quit(&mut self) {
        self.disarm_watchdog_for_clean_exit();
        let _ = self.taskbar.release_hosted_windows();
        self.shutting_down_for_restart = true;
        services::stop_all_service_delivery();
        unsafe { PostQuitMessage(0) };
    }

    fn apply_update_package(
        &mut self,
        source_path: &std::path::Path,
        expected_sha256: Option<&str>,
        version_label: &str,
        is_installer: bool,
    ) {
        let Some(apply_guard) = services::updates::try_begin_apply_update() else {
            return;
        };
        let lang = Lang::resolve(self.cfg.language);
        let Some(settings) = &mut self.settings_win else { return };
        let prev_status = settings.snapshot_update_status();
        settings.set_update_status_and_redraw(
            services::updates::UpdateStatus::Installing {
                version: version_label.to_string(),
            },
            &self.engine,
            &self.cfg,
        );

        let report_failure = |this: &mut AppRuntime, err_msg: String| {
            let next_status = if matches!(prev_status, services::updates::UpdateStatus::Ready { .. }) {
                prev_status
            } else {
                services::updates::UpdateStatus::Error {
                    message: err_msg.clone(),
                    checked_at: services::updates::local_md_hm_now(),
                }
            };
            if let Some(settings) = &mut this.settings_win {
                settings.set_update_status_and_redraw(next_status, &this.engine, &this.cfg);
                settings.set_save_error_and_redraw(Some(err_msg), &this.engine, &this.cfg);
            }
        };

        if is_installer {
            let check = std::fs::read(source_path)
                .map_err(|e| {
                    if lang == Lang::ZhCn {
                        format!("无法读取安装包：{e}")
                    } else {
                        format!("Could not read installer: {e}")
                    }
                })
                .and_then(|bytes| {
                    services::updates::validate_update_payload_bytes(&bytes, true)?;
                    if let Some(exp) = expected_sha256 {
                        if !services::updates::sha256_hex(&bytes).eq_ignore_ascii_case(exp) {
                            return Err(if lang == Lang::ZhCn {
                                "安装包校验和不匹配，请重新下载".to_string()
                            } else {
                                "Installer checksum mismatch; please download again".to_string()
                            });
                        }
                    }
                    Ok(())
                });
            if let Err(err) = check {
                report_failure(self, err);
                return;
            }
            if !self.taskbar.release_hosted_windows() {
                report_failure(
                    self,
                    if lang == Lang::ZhCn {
                        "无法释放当前托管的任务栏窗口，已取消安装".to_string()
                    } else {
                        "Could not release hosted taskbar windows".to_string()
                    },
                );
                return;
            }
            let mode_flag = if self.session == TaskbarSession::Preview {
                "--keep-native"
            } else {
                "--replace-native"
            };
            let priv_flag = if native::is_current_process_elevated() {
                ""
            } else {
                " --standard-user"
            };
            let installer_args = format!(
                "/P /UPDATE /R /ARGS=\"--updated --background {mode_flag}{priv_flag}\""
            );
            if native::launch_installer_same_privilege(source_path, &installer_args) {
                std::mem::forget(apply_guard);
                self.request_restore_and_exit();
            } else {
                report_failure(
                    self,
                    if lang == Lang::ZhCn {
                        "启动更新安装程序失败".to_string()
                    } else {
                        "Failed to launch update installer".to_string()
                    },
                );
            }
            return;
        }

        let target_exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                report_failure(self, format!("current_exe: {e}"));
                return;
            }
        };
        let swapped = match services::updates::prepare_and_swap_executable(
            source_path,
            expected_sha256,
            &target_exe,
            lang,
        ) {
            Ok(s) => s,
            Err(err) => {
                report_failure(self, err);
                return;
            }
        };

        if !self.taskbar.release_hosted_windows() {
            let _ = swapped.rollback();
            report_failure(
                self,
                if lang == Lang::ZhCn {
                    "无法释放任务栏窗口，已回滚到原版本".to_string()
                } else {
                    "Could not release taskbar windows; rolled back".to_string()
                },
            );
            return;
        }

        let flags = format!("{} --updated", self.session.restart_flags());
        if native::launch_exe_same_privilege_for_hwnd_with_flags(
            &swapped.target_exe,
            self.taskbar.main_hwnd,
            &flags,
        ) {
            // Inheriting the current token spawns the replacement seamlessly with zero extra UAC;
            // keep current bars alive until the new instance sends WM_APP_HANDOFF_QUIT after warmup.
            std::mem::forget(apply_guard);
        } else {
            let _ = swapped.rollback();
            report_failure(
                self,
                if lang == Lang::ZhCn {
                    "启动新版本进程失败，已自动回滚到当前版本".to_string()
                } else {
                    "Failed to start new version; rolled back to previous executable".to_string()
                },
            );
        }
    }

    fn apply_persisted_snapshot(&mut self, next: Config) -> bool {
        if let Err(e) = next.save() {
            eprintln!("[Batten] persist config field failed: {e}");
            if let Some(settings) = &mut self.settings_win {
                settings.set_save_error_and_redraw(Some(e.to_string()), &self.engine, &self.cfg);
            }
            return false;
        }
        self.persisted_cfg = next;
        true
    }

    fn finish_persisted_commit(&mut self) {
        if let Some(settings) = &mut self.settings_win {
            settings.sync_external_saved(&self.persisted_cfg);
            settings.set_save_error_and_redraw(None, &self.engine, &self.cfg);
        }
    }

    fn format_takeover_error_msg(&self, detail: Option<&str>) -> String {
        let lang = Lang::resolve(self.cfg.language);
        let reason = detail.filter(|s| !s.is_empty()).unwrap_or("unknown");
        if lang == Lang::ZhCn {
            format!("无法接管并隐藏 Windows 原生任务栏（{reason}），已自动恢复原生状态。")
        } else {
            format!("Failed to take over and hide the Windows taskbar ({reason}); native taskbar restored.")
        }
    }

    fn commit_persisted_field(&mut self, mut mutate: impl FnMut(&mut Config)) -> bool {
        let mut next = self.persisted_cfg.clone();
        mutate(&mut next);
        if !self.apply_persisted_snapshot(next) {
            return false;
        }
        mutate(&mut self.cfg);
        mutate(&mut self.last_applied_cfg);
        self.finish_persisted_commit();
        true
    }

    fn commit_persisted_field_and_sync(
        &mut self,
        mutate_saved: impl FnOnce(&mut Config),
        mut sync_target: impl FnMut(&Config, &mut Config),
    ) -> bool {
        let mut next = self.persisted_cfg.clone();
        mutate_saved(&mut next);
        if !self.apply_persisted_snapshot(next) {
            return false;
        }
        sync_target(&self.persisted_cfg, &mut self.cfg);
        sync_target(&self.persisted_cfg, &mut self.last_applied_cfg);
        self.finish_persisted_commit();
        true
    }

    fn commit_tray_mutation(
        &mut self,
        reg_ids: Vec<String>,
        mutate_saved: impl FnOnce(&mut Config),
        write_native: impl FnOnce(&TaskbarManager) -> NativeTrayWriteResult,
    ) -> bool {
        let prev_saved = self.persisted_cfg.clone();
        let sync_tray = |src: &Config, dst: &mut Config| {
            dst.pinned_tray_apps = src.pinned_tray_apps.clone();
            dst.hidden_tray_apps = src.hidden_tray_apps.clone();
            dst.tray_order = src.tray_order.clone();
        };
        if !self.commit_persisted_field_and_sync(mutate_saved, sync_tray) {
            self.taskbar.sync_tray_config(&self.persisted_cfg);
            return false;
        }
        let reg_backup = self.taskbar.snapshot_native_tray_reg_for_ids(&reg_ids);
        let write_res = if reg_backup.is_complete() {
            write_native(&self.taskbar)
        } else {
            NativeTrayWriteResult::WriteFailed
        };
        if !reg_backup.is_complete() || write_res.is_failure() {
            let reg_restored = reg_backup.is_complete() && self.taskbar.restore_native_tray_reg(&reg_backup);
            sync_tray(&prev_saved, &mut self.persisted_cfg);
            let reason = if !reg_backup.is_complete() {
                "原生托盘注册表快照读取不完整，已撤销本次托盘更改"
            } else if reg_restored {
                "原生托盘注册表写入失败，已回滚注册表并撤销本次托盘更改"
            } else {
                "原生托盘注册表写入失败，且注册表回滚未完全确认"
            };
            let err_msg = match self.persisted_cfg.save() {
                Ok(()) => reason.to_string(),
                Err(e) => format!("{reason}；配置回滚保存失败: {e}"),
            };
            sync_tray(&self.persisted_cfg, &mut self.cfg);
            sync_tray(&self.persisted_cfg, &mut self.last_applied_cfg);
            if let Some(settings) = &mut self.settings_win {
                settings.sync_external_saved(&self.persisted_cfg);
            }
            if let Some(settings) = &mut self.settings_win {
                settings.set_save_error_and_redraw(Some(err_msg), &self.engine, &self.cfg);
            }
            if !reg_restored {
                self.taskbar.resync_native_tray_from_registry();
            } else {
                self.taskbar.sync_tray_config(&self.persisted_cfg);
            }
            return false;
        }
        self.taskbar.sync_tray_config(&self.cfg);
        true
    }
}

const MAX_DEFERRED_EVENTS: usize = 256;

enum PendingModalAction {
    TsfRightClick(TsfRightClickRequest),
    PickLocalUpdate { owner_hwnd: HWND, zh: bool },
    PickCustomNotifSound { owner_hwnd: HWND, zh: bool },
    EndAppTask(taskbar::EndTaskTarget),
    PickStartShortcut { owner_hwnd: HWND },
}

enum DeferredUiEvent {
    Popup(usize, PopupEvent),
    Settings(SettingsEv),
}

thread_local! {
    static RUNTIME: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
    static DEFERRED_EVENTS: RefCell<VecDeque<DeferredUiEvent>> = const { RefCell::new(VecDeque::new()) };
    static PENDING_MODAL_ACTIONS: RefCell<VecDeque<PendingModalAction>> = const { RefCell::new(VecDeque::new()) };
    static MODAL_ACTION_ACTIVE: Cell<bool> = const { Cell::new(false) };
}

#[derive(PartialEq, Eq)]
enum DeferredEventGroup {
    Popup(usize, std::mem::Discriminant<PopupEvent>),
    Settings(std::mem::Discriminant<SettingsEv>),
}

fn deferred_event_group(ev: &DeferredUiEvent) -> Option<DeferredEventGroup> {
    match ev {
        DeferredUiEvent::Popup(tag, p @ (PopupEvent::Move(..)
            | PopupEvent::SearchChanged(..) | PopupEvent::AnimTick | PopupEvent::CaretTick
            | PopupEvent::RefreshTick | PopupEvent::RecoverRedraw)) => {
            Some(DeferredEventGroup::Popup(*tag, std::mem::discriminant(p)))
        }
        DeferredUiEvent::Settings(s @ (SettingsEv::Move(..) | SettingsEv::Moved(..)
            | SettingsEv::Minimized(..) | SettingsEv::Resized(..) | SettingsEv::AnimTick
            | SettingsEv::Paint | SettingsEv::UpdateStatusReady | SettingsEv::WallpaperRetry)) => {
            Some(DeferredEventGroup::Settings(std::mem::discriminant(s)))
        }
        _ => None,
    }
}

fn push_deferred_event(q: &mut VecDeque<DeferredUiEvent>, ev: DeferredUiEvent) {
    if let Some(group) = deferred_event_group(&ev) {
        if let Some(existing) = q.iter_mut().find(|existing| deferred_event_group(existing).as_ref() == Some(&group)) {
            *existing = ev;
            return;
        }
    }
    if q.len() >= MAX_DEFERRED_EVENTS {
        if let Some(oldest) = q.iter().position(|ev| deferred_event_group(ev).is_some()) {
            q.remove(oldest);
        } else {
            q.pop_front();
        }
    }
    q.push_back(ev);
}

fn handle_pending_handoff_quit() -> bool {
    RUNTIME.with(|cell| {
        let Ok(mut runtime) = cell.try_borrow_mut() else { return false };
        let Some(app) = runtime.as_mut() else { return false };
        if take_pending_handoff_quit() && !app.shutting_down_for_restart {
            app.handle_handoff_quit();
        }
        app.shutting_down_for_restart
    })
}

unsafe fn drain_pending_modal_actions() {
    if MODAL_ACTION_ACTIVE.with(Cell::get) {
        return;
    }
    if !RUNTIME.with(|cell| {
        cell.try_borrow_mut().is_ok_and(|runtime| {
            runtime.as_ref().is_some_and(|app| !app.shutting_down_for_restart)
        })
    }) || handle_pending_handoff_quit() {
        return;
    }

    struct ResetModalAction;
    impl Drop for ResetModalAction {
        fn drop(&mut self) {
            MODAL_ACTION_ACTIVE.with(|active| active.set(false));
        }
    }
    MODAL_ACTION_ACTIVE.with(|active| active.set(true));
    let _reset = ResetModalAction;
    while let Some(action) = PENDING_MODAL_ACTIONS.with(|q| q.borrow_mut().pop_front()) {
        match action {
            PendingModalAction::PickLocalUpdate { owner_hwnd, zh } => {
                let path = native::pick_update_exe_file(owner_hwnd, zh);
                if handle_pending_handoff_quit() {
                    break;
                }
                if let Some(path) = path {
                    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("batten.exe");
                    let is_inst = services::updates::is_installer_asset_name(file_name);
                    RUNTIME.with(|cell| {
                        if let Some(app) = cell.borrow_mut().as_mut() {
                            app.apply_update_package(&path, None, file_name, is_inst);
                        }
                    });
                }
            }
            PendingModalAction::PickCustomNotifSound { owner_hwnd, zh } => {
                let path = native::pick_notif_sound_wav_file(owner_hwnd, zh);
                if handle_pending_handoff_quit() {
                    break;
                }
                if let Some(path) = path {
                    let valid = services::notif_takeover::is_valid_wav_file(&path);
                    RUNTIME.with(|cell| {
                        if let Some(app) = cell.borrow_mut().as_mut() {
                            if valid {
                                let path_str = path.to_string_lossy().to_string();
                                if app.commit_persisted_field(|c| {
                                    c.notif_takeover_sound_preset = config::NotifSoundPreset::Custom;
                                    c.notif_takeover_custom_sound_path = path_str.clone();
                                }) {
                                    if let Some(settings) = &mut app.settings_win {
                                        settings.sync_external_saved(&app.persisted_cfg);
                                        settings.set_save_error_and_redraw(None, &app.engine, &app.cfg);
                                    }
                                    services::notif_takeover::play_notif_sound(
                                        config::NotifSoundPreset::Custom,
                                        &path_str,
                                    );
                                }
                            } else {
                                let err = if Lang::resolve(app.cfg.language) == Lang::ZhCn {
                                    "所选文件不是有效的 WAV 音频文件".to_string()
                                } else {
                                    "Selected file is not a valid WAV audio file".to_string()
                                };
                                if let Some(settings) = &mut app.settings_win {
                                    settings.set_save_error_and_redraw(Some(err), &app.engine, &app.cfg);
                                }
                            }
                        }
                    });
                }
            }
            PendingModalAction::TsfRightClick(req) => {
                struct ResetNativeModalControl {
                    active: bool,
                }
                impl Drop for ResetNativeModalControl {
                    fn drop(&mut self) {
                        if !self.active {
                            return;
                        }
                        RUNTIME.with(|cell| {
                            if let Ok(mut runtime) = cell.try_borrow_mut() {
                                if let Some(app) = runtime.as_mut() {
                                    app.taskbar.end_native_modal_control(false);
                                }
                            }
                        });
                    }
                }
                let modal_control = if req.is_brand {
                    taskbar::window::BarControlKind::ImeBrand
                } else {
                    taskbar::window::BarControlKind::ImeMode
                };
                RUNTIME.with(|cell| {
                    if let Ok(mut runtime) = cell.try_borrow_mut() {
                        if let Some(app) = runtime.as_mut() {
                            app.taskbar.begin_native_modal_control(req.hwnd, modal_control);
                        }
                    }
                });
                let mut modal_guard = ResetNativeModalControl { active: true };
                let prepared = taskbar::ime::prepare_native_tsf_right_click(&req);
                if handle_pending_handoff_quit() {
                    break;
                }
                let prepared = match prepared {
                    TsfPreparedRightClick::NativePopup(popup) => {
                        let handled = popup.show_modal();
                        if handle_pending_handoff_quit() {
                            break;
                        }
                        if handled {
                            TsfPreparedRightClick::HandledNative
                        } else {
                            TsfPreparedRightClick::NotHandled
                        }
                    }
                    other => other,
                };
                modal_guard.active = false;
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            match prepared {
                                TsfPreparedRightClick::ModernMenu { items, button } => {
                                    app.taskbar.end_native_modal_control(true);
                                    app.show_tsf_ime_menu(req.anchor_pt, !req.is_top, items, button);
                                }
                                TsfPreparedRightClick::HandledNative => {
                                    app.taskbar.end_native_modal_control(false);
                                    app.taskbar.on_tsf_native_menu_handled();
                                }
                                TsfPreparedRightClick::NotHandled => {
                                    app.taskbar.end_native_modal_control(true);
                                    app.show_ime_fallback(&req);
                                }
                                TsfPreparedRightClick::NativePopup(_) => unreachable!(),
                            }
                        }
                    }
                });
            }
            PendingModalAction::EndAppTask(target) => {
                taskbar::terminate_entry_processes(&target);
                if handle_pending_handoff_quit() {
                    break;
                }
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.taskbar.refresh_entries();
                            app.taskbar.render_all();
                        }
                    }
                });
            }
            PendingModalAction::PickStartShortcut { owner_hwnd } => {
                let picked = StartMenuFlyout::pick_custom_shortcut(owner_hwnd);
                if handle_pending_handoff_quit() {
                    break;
                }
                if let Some(sc_item) = picked {
                    RUNTIME.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(app) = guard.as_mut() {
                                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                                let mut list = app.start_menu.effective_pinned(&app.persisted_cfg, &idx);
                                let key = flyouts::start_menu::pin_path_key(&sc_item.path);
                                if !list.iter().any(|item| flyouts::start_menu::pin_path_key(&item.path) == key) {
                                    list.push(sc_item);
                                    app.persist_and_refresh_start_pinned(list, &idx);
                                }
                            }
                        }
                    });
                }
            }
        }
        if handle_pending_handoff_quit() {
            break;
        }
    }
}

const TAG_QS: usize = 1;
const TAG_CAL: usize = 2;
const TAG_NOTIF: usize = 3;
const TAG_START: usize = 4;
const TAG_LAUNCH: usize = 5;
const TAG_CTX: usize = 6;
const TAG_IME_SWITCHER: usize = 7;
const TAG_MON_PANEL: usize = 8;
const TAG_CTX_SUB: usize = 9;

unsafe fn handle_popup_event_inner(app: &mut AppRuntime, tag: usize, ev: PopupEvent) {
    let is_deact = matches!(ev, PopupEvent::Deactivate);
    let is_escape = matches!(
        ev,
        PopupEvent::KeyDown(vk)
            if vk == windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0
    );
    let popup_hwnd = match tag {
        TAG_QS => app.qs.host.hwnd,
        TAG_CAL => app.calendar.as_ref().map_or(HWND::default(), |p| p.host.hwnd),
        TAG_NOTIF => app.notifications.as_ref().map_or(HWND::default(), |p| p.host.hwnd),
        TAG_START => app.start_menu.host.hwnd,
        TAG_LAUNCH => app.launcher.as_ref().map_or(HWND::default(), |p| p.host.hwnd),
        TAG_CTX => app.context_menu.host.hwnd,
        TAG_CTX_SUB => app.context_menu.sub_host.hwnd,
        TAG_IME_SWITCHER => app.ime_switcher.host.hwnd,
        TAG_MON_PANEL => app.monitor_panel.as_ref().map_or(HWND::default(), |p| p.host.hwnd),
        _ => HWND::default(),
    };
    let start_context_menu = matches!(tag, TAG_CTX | TAG_CTX_SUB) && app.start_menu.host.visible;
    let context_hwnd = app.context_menu.host.hwnd;
    let return_to_tray =
        is_escape && tag == TAG_CTX && app.taskbar.tray_overflow_owns_context_menu(context_hwnd);
    if is_deact {
        let fg = GetForegroundWindow();
        if let Some(preview_kind) = app.settings_live_preview {
            if live_preview_matches_tag(preview_kind, tag) {
                let keep_for_settings = app.settings_win.as_ref().is_some_and(|s| {
                    s.is_visible()
                        && !s.is_minimized()
                        && (fg == s.hwnd
                            || cursor_inside_hwnd(s.hwnd)
                            || (!popup_hwnd.0.is_null()
                                && (fg == popup_hwnd || cursor_inside_hwnd(popup_hwnd))))
                });
                if keep_for_settings {
                    return;
                }
                app.settings_live_preview = None;
                if let Some(settings) = &mut app.settings_win {
                    settings.sync_live_panel_preview(None, &app.engine, &app.cfg);
                }
            }
        }
        if matches!(tag, TAG_START | TAG_CAL | TAG_NOTIF)
            && (app.context_menu.is_visible() || app.context_menu.owns_hwnd(fg))
        {
            return;
        }
        // Hiding a menu can queue a deactivation after its close action has finished.
        if (tag == TAG_CTX && !app.context_menu.host.visible)
            || (tag == TAG_CTX_SUB && !app.context_menu.sub_host.visible)
        {
            return;
        }
        let sub_hwnd = app.context_menu.sub_host.hwnd;
        let switching_ctx_sibling = (tag == TAG_CTX
            && app.context_menu.sub_host.visible
            && (fg == sub_hwnd || cursor_inside_hwnd(sub_hwnd)))
            || (tag == TAG_CTX_SUB
                && app.context_menu.host.visible
                && (fg == context_hwnd || cursor_inside_hwnd(context_hwnd)));
        if !popup_hwnd.0.is_null() && !start_context_menu && !switching_ctx_sibling {
            let _ = app.handoff_focus_to_bar_under_cursor(popup_hwnd);
        }
    } else if is_escape
        && !popup_hwnd.0.is_null()
        && !start_context_menu
        && tag != TAG_CTX_SUB
        && !return_to_tray
    {
        app.handoff_focus_to_summoned_bar_if_needed(popup_hwnd, None);
    }

    match tag {
        TAG_QS => {
            let sys = app.hub.snapshot_arc();
            let eff = app.qs.handle_event(ev, &app.engine, &app.cfg, &sys, &app.hub);
            if is_deact && !app.qs.host.visible {
                app.qs.host.mark_deactivated();
            }
            match eff {
                QsSideEffect::None => {}
                QsSideEffect::OpenFluentSettings => {
                    app.open_current_settings_window();
                }
                QsSideEffect::ToggleDnd => {
                    let target = !app.persisted_cfg.dnd_enabled;
                    if app.commit_persisted_field(|c| c.dnd_enabled = target) {
                        app.taskbar.sync_dnd_enabled(app.cfg.dnd_enabled);
                        app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
                    }
                }
                QsSideEffect::ActivateMediaSource {
                    aumid,
                    app_name,
                    title,
                    artist,
                } => {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                            windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                        );
                    }
                    app.sync_open_flyouts_to_taskbar();
                    let tray_icons = app.taskbar.tray_snapshot();
                    let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                    let _ = std::thread::Builder::new()
                        .name("batten-media-jump".into())
                        .spawn(move || unsafe {
                            use windows::Win32::System::Com::{
                                CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
                            };
                            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                            let hints = [artist];
                            let _ = taskbar::activate_notification_app(
                                &aumid,
                                &app_name,
                                &title,
                                "",
                                &hints,
                                &tray_icons,
                                &idx,
                            );
                            if hr.is_ok() {
                                CoUninitialize();
                            }
                        });
                }
                QsSideEffect::TileOp(op) => {
                    let apply_tile_op = |tiles: &mut Vec<config::QuickTileKind>| match &op {
                        QsTileOp::Add(k) => {
                            if !tiles.contains(k) {
                                tiles.push(*k);
                            }
                        }
                        QsTileOp::Remove(k) => {
                            if tiles.len() > 1 {
                                tiles.retain(|t| t != k);
                            }
                        }
                        QsTileOp::Move(k, dir) => {
                            if let Some(pos) = tiles.iter().position(|t| t == k) {
                                let dst = pos as i32 + dir;
                                if dst >= 0 && (dst as usize) < tiles.len() {
                                    tiles.swap(pos, dst as usize);
                                }
                            }
                        }
                        QsTileOp::Reorder(from, to) => {
                            if *from < tiles.len() && *to < tiles.len() && from != to {
                                let moved = tiles.remove(*from);
                                tiles.insert(*to, moved);
                            }
                        }
                        QsTileOp::Reset => {
                            *tiles = Config::default().quick_tiles;
                        }
                    };
                    let _ = app.commit_persisted_field_and_sync(
                        |c| apply_tile_op(&mut c.quick_tiles),
                        |src, dst| dst.quick_tiles = src.quick_tiles.clone(),
                    );
                    app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
                }
            }
        }
        TAG_CAL => {
            let Some(calendar) = &mut app.calendar else { return };
            let eff = calendar.handle_event(ev, &app.engine, &app.cfg);
            if is_deact && !calendar.host.visible {
                calendar.host.mark_deactivated();
            }
            match eff {
                flyouts::calendar::CalendarSideEffect::None => {}
                flyouts::calendar::CalendarSideEffect::ShowContextMenu(req) => {
                    app.show_context_menu(req);
                }
            }
        }
        TAG_NOTIF => {
            let Some(notifications) = &mut app.notifications else { return };
            let sys = app.hub.snapshot_arc();
            let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
            let eff = notifications.handle_event(ev, &app.engine, &app.cfg, &sys, &idx, &app.hub);
            if is_deact && !notifications.host.visible {
                notifications.host.mark_deactivated();
            }
            match eff {
                NotifAction::None => {}
                NotifAction::ToggleDnd => {
                    let target = !app.persisted_cfg.dnd_enabled;
                    if app.commit_persisted_field(|c| c.dnd_enabled = target) {
                        app.taskbar.sync_dnd_enabled(app.cfg.dnd_enabled);
                        if let Some(notifications) = &mut app.notifications {
                            notifications.redraw_if_visible(&app.engine, &app.cfg, &sys, &idx);
                        }
                        app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
                    }
                }
                NotifAction::ActivateApp { item, from_history } => {
                    let tray_icons = app.taskbar.tray_snapshot();
                    services::notifications::allow_foreground_for_notification_app(&item, &tray_icons);
                    if !from_history {
                        app.hub.dismiss_notification_now(item.id);
                        let updated_sys = app.hub.snapshot_arc();
                        app.taskbar.update_system_state(updated_sys);
                    }
                    if let Some(notifications) = &mut app.notifications {
                        notifications.host.hide();
                    }
                    services::notifications::activate_notification_item(&item, tray_icons, idx);
                }
                NotifAction::ShowContextMenu(req) => app.show_context_menu(req),
            }
            app.wake_main_loop_if_animating();
        }
        TAG_START => {
            let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
            let eff = app.start_menu.handle_event(ev, &app.engine, &app.cfg, &idx, &app.taskbar.pinned);
            if is_deact && !app.start_menu.host.visible {
                app.start_menu.host.mark_deactivated();
            }
            match eff {
                StartSideEffect::None => {}
                StartSideEffect::OpenSettings => {
                    app.open_current_settings_window();
                }
                StartSideEffect::ToggleGridList => {
                    let target = !app.persisted_cfg.start_all_apps_grid;
                    let _ = app.commit_persisted_field(|c| c.start_all_apps_grid = target);
                    app.start_menu.render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned);
                    app.start_menu.present_after_render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned, false, false);
                }
                StartSideEffect::PickCustomShortcut => {
                    let owner_hwnd = app.start_menu.host.hwnd;
                    PENDING_MODAL_ACTIONS.with(|q| {
                        q.borrow_mut().push_back(PendingModalAction::PickStartShortcut { owner_hwnd });
                    });
                }
                StartSideEffect::PinnedItemsChanged(items) => {
                    app.persist_and_refresh_start_pinned(items, &idx);
                }
                StartSideEffect::ShowContextMenu(req) => app.show_context_menu(req),
                StartSideEffect::Power(action) => {
                    native::power::request(action, Lang::resolve(app.cfg.language));
                }
            }
        }
        TAG_LAUNCH => {
            let Some(launcher) = &mut app.launcher else { return };
            let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
            launcher.handle_event(ev, &app.engine, &app.cfg, &idx);
            if is_deact && !launcher.host.visible {
                launcher.host.mark_deactivated();
            }
        }
        TAG_CTX | TAG_CTX_SUB => {
            let menu_had_focus =
                start_context_menu && app.context_menu.owns_hwnd(GetForegroundWindow());
            let eff = if tag == TAG_CTX_SUB {
                app.context_menu.handle_sub_event(ev, &app.engine, &app.cfg)
            } else {
                app.context_menu.handle_event(ev, &app.engine, &app.cfg)
            };
            if is_deact && !app.context_menu.is_visible() {
                app.context_menu.host.mark_deactivated();
            }
            match eff {
                ContextMenuSideEffect::None => {}
                ContextMenuSideEffect::Execute(act) => {
                    app.taskbar.finish_tray_overflow_context_menu(context_hwnd, false);
                    let keep_start_open = matches!(
                        &act,
                        ContextMenuAction::StartPin(..)
                            | ContextMenuAction::StartUnpin(..)
                            | ContextMenuAction::StartMoveToTop(..)
                            | ContextMenuAction::StartPinToTaskbar(..)
                            | ContextMenuAction::StartUnpinFromTaskbar(..)
                    );
                    let fg_after_close =
                        (start_context_menu && keep_start_open).then(|| GetForegroundWindow());
                    app.execute_context_action(act);
                    if let Some(fg_after_close) =
                        fg_after_close.filter(|_| app.start_menu.host.visible)
                    {
                        let fg = GetForegroundWindow();
                        // SW_HIDE can restore foreground before the action runs.
                        if app.can_restore_start_menu_focus(fg)
                            || (menu_had_focus && fg == fg_after_close)
                        {
                            app.restore_start_menu_focus();
                        }
                    }
                }
                ContextMenuSideEffect::Dismissed => {
                    app.taskbar.finish_tray_overflow_context_menu(context_hwnd, return_to_tray);
                    app.active_tsf_menu_btn = None;
                    let fg = GetForegroundWindow();
                    if app.start_menu.host.visible {
                        if is_escape
                            || (!is_deact && menu_had_focus)
                            || app.can_restore_start_menu_focus(fg)
                            || cursor_inside_hwnd(app.start_menu.host.hwnd)
                        {
                            app.restore_start_menu_focus();
                        } else {
                            app.start_menu.hide();
                        }
                    }
                    if let Some(popup) = &mut app.notifications {
                        if popup.host.visible && fg != popup.host.hwnd && !cursor_inside_hwnd(popup.host.hwnd) {
                            popup.host.hide();
                        }
                    }
                    if let Some(popup) = &mut app.calendar {
                        if popup.host.visible && fg != popup.host.hwnd && !cursor_inside_hwnd(popup.host.hwnd) {
                            popup.host.hide();
                        }
                    }
                    if let Some(ref mut tv) = app.task_view {
                        if tv.visible && !tv.owns_hwnd(fg) && !tv.cursor_inside_any_pane() {
                            tv.hide();
                        }
                    }
                }
            }
        }
        TAG_IME_SWITCHER => {
            if let Some(prof) = app.ime_switcher.handle_event(ev, &app.engine, &app.cfg) {
                let prev_fg = app.taskbar.last_external_fg_hwnd();
                restore_external_foreground_for_ime_switch(prev_fg);
                request_ime_activate_async(prof, prev_fg);
            }
        }
        TAG_MON_PANEL => {
            let Some(monitor_panel) = &mut app.monitor_panel else { return };
            let sys = app.hub.snapshot_arc();
            let eff = monitor_panel.handle_event(ev, &app.engine, &app.cfg, &sys);
            if is_deact && !monitor_panel.host.visible {
                monitor_panel.host.mark_deactivated();
            }
            match eff {
                MonitorPanelSideEffect::None => {}
                MonitorPanelSideEffect::SetLayout(layout) => {
                    if app.commit_persisted_field(|c| c.sys_monitor_layout = layout) {
                        app.update_taskbar_config();
                        if let Some(monitor_panel) = &mut app.monitor_panel {
                            monitor_panel.redraw_if_visible(&app.engine, &app.cfg, &sys);
                        }
                        if let Some(settings) = app.settings_win.as_mut().filter(|p| p.visible && !p.is_minimized()) {
                            settings.render_and_present(&app.engine, &app.cfg);
                        }
                    }
                }
                MonitorPanelSideEffect::ToggleMetric(mk) => {
                    if app.commit_persisted_field(|c| {
                        taskbar::monitor::toggle_metric_grouped(&mut c.sys_monitor_metrics, mk);
                    }) {
                        app.update_taskbar_config();
                        if let Some(monitor_panel) = &mut app.monitor_panel {
                            monitor_panel.redraw_if_visible(&app.engine, &app.cfg, &sys);
                        }
                        if let Some(settings) = app.settings_win.as_mut().filter(|p| p.visible && !p.is_minimized()) {
                            settings.render_and_present(&app.engine, &app.cfg);
                        }
                    }
                }
                MonitorPanelSideEffect::OpenSettings => {
                    if let Some(monitor_panel) = &mut app.monitor_panel {
                        monitor_panel.host.hide();
                    }
                    app.open_settings_window(SettingsTab::Monitor);
                }
                MonitorPanelSideEffect::OpenTaskManager => {
                    if let Some(monitor_panel) = &mut app.monitor_panel {
                        monitor_panel.host.hide();
                    }
                    shell_open("taskmgr.exe", None);
                }
                MonitorPanelSideEffect::HideMonitor => {
                    if let Some(monitor_panel) = &mut app.monitor_panel {
                        monitor_panel.host.hide();
                    }
                    if app.commit_persisted_field(|c| c.show_sys_monitor = false) {
                        app.update_taskbar_config();
                        if let Some(settings) = app.settings_win.as_mut().filter(|p| p.visible && !p.is_minimized()) {
                            settings.render_and_present(&app.engine, &app.cfg);
                        }
                    }
                }
            }
            app.sync_telemetry_sampling();
        }
        _ => {}
    }

    app.sync_open_flyouts_to_taskbar();
}

unsafe fn handle_settings_event_inner(app: &mut AppRuntime, ev: SettingsEv) {
    let Some(settings) = &mut app.settings_win else { return };
    let eff = settings.handle_event(ev, &app.engine, &mut app.cfg);
    let settings_visible = settings.is_visible();
    app.taskbar.set_edge_trigger_preview(settings.active_edge_trigger_preview(&app.cfg));
    apply_settings_side_effect(app, eff);
    let want_tab_preview = app
        .settings_win
        .as_ref()
        .filter(|s| s.is_visible() && !s.is_minimized())
        .and_then(SettingsWindow::live_preview_kind_for);
    if app.settings_live_preview.is_some() && app.settings_live_preview != want_tab_preview {
        app.close_live_panel_preview();
        if let Some(s) = &mut app.settings_win {
            s.sync_live_panel_preview(None, &app.engine, &app.cfg);
        }
    }
    if !settings_visible && app.notif_banner.as_ref().is_some_and(|b| b.is_pinned_preview()) {
        let target_mon = app.taskbar.resolve_banner_monitor(app.cfg.notif_banner_screen);
        let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
        let cfg_snap = app.cfg.clone();
        let engine = Arc::clone(&app.engine);
        if let Some(banner) = &mut app.notif_banner {
            banner.set_pinned_preview(false, false, &cfg_snap, &target_mon, &idx, &engine);
        }
    }
    app.sync_open_flyouts_to_taskbar();
    app.sync_telemetry_sampling();
}

pub(crate) fn taskbar_config_changed(
    cur: &Config,
    prev: &Config,
    custom_start_changed: bool,
    hide_native_changed: bool,
) -> bool {
    cur.language != prev.language
        || custom_start_changed
        || cur.ime_order != prev.ime_order
        || cur.ime_hidden_in_win_space != prev.ime_hidden_in_win_space
        || cur.show_clock_seconds != prev.show_clock_seconds
        || cur.bar_style != prev.bar_style
        || cur.bar_edge != prev.bar_edge
        || cur.icon_align != prev.icon_align
        || cur.theme_mode != prev.theme_mode
        || cur.material != prev.material
        || (cur.glass_opacity - prev.glass_opacity).abs() > 0.001
        || (cur.glass_blur - prev.glass_blur).abs() > 0.005
        || cur.flyout_material_independent != prev.flyout_material_independent
        || cur.flyout_material != prev.flyout_material
        || (cur.flyout_glass_opacity - prev.flyout_glass_opacity).abs() > 0.001
        || (cur.flyout_glass_blur - prev.flyout_glass_blur).abs() > 0.005
        || (cur.glass_refraction - prev.glass_refraction).abs() > 0.005
        || cur.glass_tint != prev.glass_tint
        || cur.liquid_specular != prev.liquid_specular
        || (cur.mica_tint_strength - prev.mica_tint_strength).abs() > 0.001
        || cur.solid_color_preset != prev.solid_color_preset
        || cur.bar_height != prev.bar_height
        || (cur.icon_size - prev.icon_size).abs() > 0.01
        || (cur.icon_gap - prev.icon_gap).abs() > 0.01
        || (cur.tray_outer_gap - prev.tray_outer_gap).abs() > 0.01
        || (cur.tray_inner_gap - prev.tray_inner_gap).abs() > 0.01
        || cur.dock_auto_width != prev.dock_auto_width
        || (cur.dock_corner_radius - prev.dock_corner_radius).abs() > 0.01
        || (cur.dock_margin - prev.dock_margin).abs() > 0.01
        || (cur.dock_padding - prev.dock_padding).abs() > 0.01
        || (cur.dock_shadow_strength - prev.dock_shadow_strength).abs() > 0.005
        || (cur.dock_highlight_strength - prev.dock_highlight_strength).abs() > 0.005
        || cur.magnification_enabled != prev.magnification_enabled
        || cur.secondary_magnification_enabled != prev.secondary_magnification_enabled
        || cur.dock_anim_preset != prev.dock_anim_preset
        || (cur.max_zoom_scale - prev.max_zoom_scale).abs() > 0.005
        || (cur.zoom_radius - prev.zoom_radius).abs() > 0.1
        || (cur.spring_response - prev.spring_response).abs() > 0.002
        || (cur.spring_bounce - prev.spring_bounce).abs() > 0.002
        || cur.hover_bounce_enabled != prev.hover_bounce_enabled
        || cur.hover_bounce_delay_ms != prev.hover_bounce_delay_ms
        || (cur.hover_bounce_height - prev.hover_bounce_height).abs() > 0.05
        || cur.window_anim_style != prev.window_anim_style
        || cur.animations_enabled != prev.animations_enabled
        || cur.notification_icon_effect != prev.notification_icon_effect
        || cur.taskbar_alert_style != prev.taskbar_alert_style
        || cur.tray_notification_effect != prev.tray_notification_effect
        || cur.launch_bounce != prev.launch_bounce
        || cur.show_thumbnails != prev.show_thumbnails
        || cur.aero_peek_enabled != prev.aero_peek_enabled
        || cur.thumb_hover_delay_ms != prev.thumb_hover_delay_ms
        || cur.taskbar_middle_click != prev.taskbar_middle_click
        || cur.taskbar_multi_window_click != prev.taskbar_multi_window_click
        || cur.middle_click_thumb_close != prev.middle_click_thumb_close
        || cur.middle_click_qs_mute != prev.middle_click_qs_mute
        || cur.scroll_volume_enabled != prev.scroll_volume_enabled
        || cur.fullscreen_avoidance != prev.fullscreen_avoidance
        || cur.auto_hide != prev.auto_hide
        || cur.auto_hide_mode != prev.auto_hide_mode
        || cur.maximized_bar_style != prev.maximized_bar_style
        || cur.remote_compat_mode != prev.remote_compat_mode
        || cur.game_mode_suspend_hooks != prev.game_mode_suspend_hooks
        || cur.auto_hide_wake_on_win_key != prev.auto_hide_wake_on_win_key
        || cur.auto_hide_trigger_px != prev.auto_hide_trigger_px
        || cur.auto_hide_show_delay_ms != prev.auto_hide_show_delay_ms
        || cur.auto_hide_hide_delay_ms != prev.auto_hide_hide_delay_ms
        || cur.auto_hide_excluded_apps != prev.auto_hide_excluded_apps
        || hide_native_changed
        || cur.clock_time_format != prev.clock_time_format
        || cur.clock_date_format != prev.clock_date_format
        || cur.clock_show_date != prev.clock_show_date
        || cur.clock_single_line != prev.clock_single_line
        || cur.calendar_panel_layout != prev.calendar_panel_layout
        || cur.calendar_show_clock_header != prev.calendar_show_clock_header
        || cur.calendar_show_analog_clock != prev.calendar_show_analog_clock
        || cur.calendar_week_start != prev.calendar_week_start
        || cur.calendar_month_mode != prev.calendar_month_mode
        || cur.calendar_show_week_numbers != prev.calendar_show_week_numbers
        || cur.calendar_highlight_weekends != prev.calendar_highlight_weekends
        || cur.calendar_show_holidays != prev.calendar_show_holidays
        || cur.calendar_show_lunar != prev.calendar_show_lunar
        || cur.notif_badge_style != prev.notif_badge_style
        || cur.notif_panel_width != prev.notif_panel_width
        || cur.notif_group_by_app != prev.notif_group_by_app
        || cur.notif_expand_groups_default != prev.notif_expand_groups_default
        || cur.notif_show_images != prev.notif_show_images
        || cur.notif_takeover_enabled != prev.notif_takeover_enabled
        || cur.notif_takeover_mode != prev.notif_takeover_mode
        || cur.notif_takeover_play_sound != prev.notif_takeover_play_sound
        || cur.notif_takeover_sound_preset != prev.notif_takeover_sound_preset
        || cur.notif_takeover_custom_sound_path != prev.notif_takeover_custom_sound_path
        || cur.notif_takeover_im_flash != prev.notif_takeover_im_flash
        || cur.notif_banner_preset != prev.notif_banner_preset
        || cur.notif_banner_position != prev.notif_banner_position
        || cur.notif_banner_screen != prev.notif_banner_screen
        || cur.notif_banner_margin_x != prev.notif_banner_margin_x
        || cur.notif_banner_margin_y != prev.notif_banner_margin_y
        || cur.notif_banner_width != prev.notif_banner_width
        || (cur.notif_banner_radius - prev.notif_banner_radius).abs() > 0.1
        || cur.notif_banner_squircle != prev.notif_banner_squircle
        || cur.notif_banner_material != prev.notif_banner_material
        || cur.notif_banner_color_mode != prev.notif_banner_color_mode
        || cur.notif_banner_custom_bg_rgb != prev.notif_banner_custom_bg_rgb
        || cur.notif_banner_custom_accent_rgb != prev.notif_banner_custom_accent_rgb
        || cur.notif_banner_custom_text_rgb != prev.notif_banner_custom_text_rgb
        || (cur.notif_banner_opacity - prev.notif_banner_opacity).abs() > 0.005
        || cur.notif_banner_motion != prev.notif_banner_motion
        || cur.notif_banner_duration_ms != prev.notif_banner_duration_ms
        || cur.notif_banner_otp_duration_ms != prev.notif_banner_otp_duration_ms
        || cur.notif_banner_max_visible != prev.notif_banner_max_visible
        || cur.notif_banner_show_actions != prev.notif_banner_show_actions
        || cur.notif_banner_show_images != prev.notif_banner_show_images
        || cur.notif_banner_otp_detect != prev.notif_banner_otp_detect
        || cur.notif_banner_fullscreen != prev.notif_banner_fullscreen
        || cur.notif_banner_blocked_apps != prev.notif_banner_blocked_apps
        || cur.start_all_apps_grid != prev.start_all_apps_grid
        || cur.start_menu_layout != prev.start_menu_layout
        || cur.start_pinned_cols != prev.start_pinned_cols
        || cur.start_pinned_rows != prev.start_pinned_rows
        || cur.start_show_recent != prev.start_show_recent
        || cur.start_show_footer_folders != prev.start_show_footer_folders
        || cur.start_highlight_new_apps != prev.start_highlight_new_apps
        || cur.start_new_app_days != prev.start_new_app_days
        || cur.start_show_recent_files != prev.start_show_recent_files
        || cur.start_default_all_apps != prev.start_default_all_apps
        || cur.start_show_search_bar != prev.start_show_search_bar
        || cur.start_show_account_name != prev.start_show_account_name
        || cur.show_bar_search != prev.show_bar_search
        || cur.show_bar_task_view != prev.show_bar_task_view
        || cur.task_view_scope != prev.task_view_scope
        || cur.tray_overflow_layout != prev.tray_overflow_layout
        || cur.tray_overflow_fixed_count != prev.tray_overflow_fixed_count
        || cur.tray_overflow_scrollable != prev.tray_overflow_scrollable
        || cur.show_bar_wifi != prev.show_bar_wifi
        || cur.show_bar_bluetooth != prev.show_bar_bluetooth
        || cur.show_bar_volume != prev.show_bar_volume
        || cur.show_bar_battery != prev.show_bar_battery
        || cur.show_bar_ime != prev.show_bar_ime
        || cur.show_disabled_imes != prev.show_disabled_imes
        || cur.show_bar_notifications != prev.show_bar_notifications
        || cur.show_sys_monitor != prev.show_sys_monitor
        || cur.sys_monitor_metrics != prev.sys_monitor_metrics
        || cur.sys_monitor_layout != prev.sys_monitor_layout
        || cur.sys_monitor_colored != prev.sys_monitor_colored
        || cur.sys_monitor_high_alert != prev.sys_monitor_high_alert
        || cur.sys_monitor_high_threshold != prev.sys_monitor_high_threshold
        || cur.sys_monitor_net_bits != prev.sys_monitor_net_bits
        || cur.sys_monitor_interval_ms != prev.sys_monitor_interval_ms
        || cur.dnd_enabled != prev.dnd_enabled
        || cur.multi_monitor_mode != prev.multi_monitor_mode
        || cur.window_scope != prev.window_scope
        || cur.overflow_mode != prev.overflow_mode
        || cur.search_scope != prev.search_scope
        || cur.task_view_scope != prev.task_view_scope
        || cur.tray_scope != prev.tray_scope
        || cur.sys_monitor_scope != prev.sys_monitor_scope
        || cur.ime_scope != prev.ime_scope
        || cur.qs_scope != prev.qs_scope
        || cur.clock_scope != prev.clock_scope
        || cur.notif_scope != prev.notif_scope
        || cur.show_desktop_scope != prev.show_desktop_scope
}

#[test]
fn notification_icon_effect_change_updates_taskbar_config() {
    use config::{NotificationIconEffect, TaskbarAlertStyle, TrayNotificationEffect};

    let prev = Config {
        notification_icon_effect: NotificationIconEffect::Off,
        tray_notification_effect: TrayNotificationEffect::NativeBlink,
        ..Config::default()
    };
    let cur = Config { notification_icon_effect: NotificationIconEffect::Bounce, ..prev.clone() };
    let cur_style = Config { taskbar_alert_style: TaskbarAlertStyle::Badge, ..prev.clone() };
    let cur_tray = Config { tray_notification_effect: TrayNotificationEffect::Flash, ..prev.clone() };
    assert!(!taskbar_config_changed(&prev, &prev, false, false));
    assert!(taskbar_config_changed(&cur, &prev, false, false));
    assert!(taskbar_config_changed(&cur_style, &prev, false, false));
    assert!(taskbar_config_changed(&cur_tray, &prev, false, false));
}

#[test]
fn live_preview_trigger_matches_only_active_tab_panel_settings() {
    use config::{CalendarPanelLayout, StartMenuLayout, SysMonitorLayout};

    let base = Config::default();
    assert_eq!(detect_live_preview_trigger(None, &base, &base), None);
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::StartMenu), &base, &base),
        None
    );

    let mut cur_start = base.clone();
    cur_start.start_menu_layout = StartMenuLayout::Compact;
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::StartMenu), &cur_start, &base),
        Some(SettingsLivePreview::StartMenu)
    );
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::Calendar), &cur_start, &base),
        None
    );

    let mut cur_cal = base.clone();
    cur_cal.calendar_panel_layout = CalendarPanelLayout::Expanded;
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::Calendar), &cur_cal, &base),
        Some(SettingsLivePreview::Calendar)
    );

    let mut cur_notif = base.clone();
    cur_notif.notif_panel_width = 432;
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::Notifications), &cur_notif, &base),
        Some(SettingsLivePreview::Notifications)
    );

    let mut cur_qs = base.clone();
    cur_qs.quick_tiles.pop();
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::QuickSettings), &cur_qs, &base),
        Some(SettingsLivePreview::QuickSettings)
    );

    let mut cur_mon = base.clone();
    cur_mon.sys_monitor_layout = SysMonitorLayout::Curves;
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::MonitorPanel), &cur_mon, &base),
        Some(SettingsLivePreview::MonitorPanel)
    );

    assert!(live_preview_matches_tag(SettingsLivePreview::StartMenu, TAG_START));
    assert!(live_preview_matches_tag(SettingsLivePreview::QuickSettings, TAG_QS));
    assert!(live_preview_matches_tag(SettingsLivePreview::Calendar, TAG_CAL));
    assert!(live_preview_matches_tag(SettingsLivePreview::Notifications, TAG_NOTIF));
    assert!(live_preview_matches_tag(SettingsLivePreview::MonitorPanel, TAG_MON_PANEL));
    assert!(!live_preview_matches_tag(SettingsLivePreview::StartMenu, TAG_QS));
}

unsafe fn apply_settings_side_effect(app: &mut AppRuntime, eff: SettingsSideEffect) {
    match eff {
        SettingsSideEffect::ApplyProfile(layout) => {
            let ok = app.apply_layout(&layout);
            if let Some(settings) = &mut app.settings_win {
                settings.profile_applied(ok, &app.engine, &app.cfg);
            }
        }
        SettingsSideEffect::RefreshComponents => {
            let rows = app.taskbar.component_inventory();
            if let Some(settings) = &mut app.settings_win {
                settings.set_component_inventory(rows, None, &app.engine, &app.cfg);
            }
        }
        SettingsSideEffect::ToggleComponent(key, enabled) => {
            let saved = app.commit_persisted_field(|cfg| {
                cfg.disabled_taskbar_components.retain(|k| k != &key);
                if !enabled { cfg.disabled_taskbar_components.push(key.clone()); }
            });
            let result = if saved {
                app.taskbar.sync_disabled_components(&app.cfg.disabled_taskbar_components);
                Ok(())
            } else {
                Err(if Lang::resolve(app.cfg.language) == Lang::ZhCn {
                    "组件管理设置保存失败".to_owned()
                } else {
                    "Could not save component preferences".to_owned()
                })
            };
            let rows = app.taskbar.component_inventory();
            if let Some(settings) = &mut app.settings_win {
                settings.set_component_inventory(rows, Some(result), &app.engine, &app.cfg);
            }
        }
        SettingsSideEffect::None => {}
        SettingsSideEffect::ConfigPreview
        | SettingsSideEffect::ConfigSaved
        | SettingsSideEffect::PartialSaved(_) => {
            let prev_persisted_hist_limit = app.persisted_cfg.notif_history_limit;
            let saved_commit = match eff {
                SettingsSideEffect::ConfigSaved => {
                    app.persisted_cfg = app.cfg.clone();
                    true
                }
                SettingsSideEffect::PartialSaved(committed) => {
                    app.persisted_cfg = committed;
                    true
                }
                _ => false,
            };
            if saved_commit && app.persisted_cfg.notif_history_limit != prev_persisted_hist_limit {
                services::notifications::set_history_limit(app.persisted_cfg.notif_history_limit);
                app.hub
                    .send(ServiceCmd::SetNotifHistoryLimit(app.persisted_cfg.notif_history_limit));
            }
            let prev = &app.last_applied_cfg;
            let hotkeys_changed = app.cfg.hotkeys != prev.hotkeys
                || app.cfg.game_mode_suspend_hooks != prev.game_mode_suspend_hooks;
            let custom_start_changed = app.cfg.custom_start_menu != prev.custom_start_menu
                || app.cfg.custom_search != prev.custom_search
                || app.cfg.custom_task_view != prev.custom_task_view;
            let hide_native_changed = app.cfg.hide_native_taskbar != prev.hide_native_taskbar;
            let theme_mode_changed = app.cfg.theme_mode != prev.theme_mode;
            let dnd_changed = app.cfg.dnd_enabled != prev.dnd_enabled;
            let components_changed = app.cfg.disabled_taskbar_components != prev.disabled_taskbar_components;
            let lang_changed = app.cfg.language != prev.language;
            let taskbar_changed =
                taskbar_config_changed(&app.cfg, prev, custom_start_changed, hide_native_changed);
            let start_default_all_apps_changed =
                app.cfg.start_default_all_apps != prev.start_default_all_apps;
            let active_tab_preview = app
                .settings_win
                .as_ref()
                .filter(|s| s.is_visible() && !s.is_minimized())
                .and_then(SettingsWindow::live_preview_kind_for);
            let live_preview_trigger =
                detect_live_preview_trigger(active_tab_preview, &app.cfg, prev);

            if theme_mode_changed {
                native::refresh_system_dark_mode();
            }
            if hide_native_changed {
                let want = app.effective_hide_native();
                if want != app.taskbar.is_native_taken_over() {
                    if !app.taskbar.commit_native_takeover(want) {
                        app.cfg.hide_native_taskbar = app.taskbar.is_native_taken_over();
                        let detail = app.taskbar.last_takeover_error().map(str::to_string);
                        let msg = app.format_takeover_error_msg(detail.as_deref());
                        if let Some(settings) = &mut app.settings_win {
                            settings.set_save_error_and_redraw(Some(msg), &app.engine, &app.cfg);
                        }
                    } else {
                        if let Some(settings) = &mut app.settings_win {
                            settings.set_save_error_and_redraw(None, &app.engine, &app.cfg);
                        }
                        if want && (app.cfg.bar_style == BarStyle::FloatingDock || app.cfg.is_auto_hide_active()) {
                            app.taskbar.schedule_workarea_release_refit();
                        }
                    }
                }
            }
            if app.cfg.sys_monitor_interval_ms != prev.sys_monitor_interval_ms {
                app.hub.send(ServiceCmd::SetTelemetryInterval(app.cfg.sys_monitor_interval_ms));
            }
            if components_changed {
                app.taskbar.sync_disabled_components(&app.cfg.disabled_taskbar_components);
            }
            if taskbar_changed {
                app.update_taskbar_config();
                app.taskbar.refresh_popups_theme();
                app.context_menu.refresh_theme_if_visible(&app.engine, &app.cfg);
            }
            if hotkeys_changed || custom_start_changed || hide_native_changed {
                let _ = set_win_key_wake_enabled(app.wants_win_key_wake());
                let effective_hk = app.effective_hotkeys();
                sync_global_hotkey_hook(app.taskbar.main_hwnd, &effective_hk);
                app.taskbar.sync_ime_watcher_flags();
            } else {
                app.sync_win_key_wake();
            }
            if hide_native_changed || lang_changed {
                app.sync_self_tray();
            }
            let sys = app.hub.snapshot_arc();
            if dnd_changed {
                app.taskbar.sync_dnd_enabled(app.cfg.dnd_enabled);
                services::notif_takeover::sync_takeover(
                    app.cfg.notif_takeover_enabled,
                    app.cfg.notif_takeover_mode,
                );
            }
            services::notif_takeover::sync_takeover(
                app.cfg.notif_takeover_enabled,
                app.cfg.notif_takeover_mode,
            );
            if let Some(banner) = &mut app.notif_banner {
                banner.update_config(&app.cfg);
                if banner.is_pinned_preview() {
                    let mut preview_cfg = app.cfg.clone();
                    preview_cfg.notif_takeover_enabled = true;
                    let target_mon = app.taskbar.resolve_banner_monitor(preview_cfg.notif_banner_screen);
                    let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                    banner.refresh_pinned_preview(&preview_cfg, &target_mon, &idx, &app.engine);
                }
            }
            if let Some(settings) = &mut app.settings_win {
                settings.set_live_system_state(Arc::clone(&sys));
            }
            app.taskbar.refresh_popups_theme();
            app.context_menu.refresh_theme_if_visible(&app.engine, &app.cfg);
            if app.qs.host.visible {
                app.qs.host.sync_material(&app.cfg);
            }
            app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
            if let Some(calendar) = &mut app.calendar {
                calendar.tick_clock(&app.engine, &app.cfg);
                if calendar.host.visible {
                    calendar.host.sync_material(&app.cfg);
                    calendar.render(&app.engine, &app.cfg);
                    let _ = calendar.host.try_present_and_show(false, false);
                }
            }
            if let Some(notifications) = app.notifications.as_mut().filter(|p| p.host.visible) {
                notifications.host.sync_material(&app.cfg);
                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                notifications.redraw_if_visible(&app.engine, &app.cfg, &sys, &idx);
            }
            if app.start_menu.host.visible {
                app.start_menu.host.sync_material(&app.cfg);
                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                app.start_menu.render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned);
                app.start_menu.present_after_render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned, false, false);
            }
            if let Some(launcher) = app.launcher.as_mut().filter(|p| p.host.visible) {
                launcher.host.sync_material(&app.cfg);
                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                launcher.render(&app.engine, &app.cfg, &idx);
                launcher.present_after_render(&app.engine, &app.cfg, &idx, false, false);
            }
            if let Some(monitor_panel) = app.monitor_panel.as_mut().filter(|p| p.host.visible) {
                monitor_panel.host.sync_material(&app.cfg);
                monitor_panel.redraw_if_visible(&app.engine, &app.cfg, &sys);
            }
            if start_default_all_apps_changed && app.start_menu.host.visible {
                app.start_menu
                    .sync_preview_default_view(app.cfg.start_default_all_apps);
            }
            if app.ime_switcher.host.visible {
                app.ime_switcher.host.sync_material(&app.cfg);
                app.ime_switcher.render(&app.engine, &app.cfg);
                let _ = app.ime_switcher.host.try_present_and_show(false, false);
            }
            app.last_applied_cfg = app.cfg.clone();
            if let Some(kind) = live_preview_trigger {
                app.open_or_refresh_live_panel_preview(kind);
                if let Some(settings) = &mut app.settings_win {
                    settings.sync_live_panel_preview(Some(kind), &app.engine, &app.cfg);
                }
            }
        }
        SettingsSideEffect::ResyncNativeTray => {
            if app.commit_persisted_field(|c| {
                c.pinned_tray_apps.clear();
                c.hidden_tray_apps.clear();
                c.tray_order.clear();
            }) {
                app.taskbar.sync_tray_config(&app.cfg);
                app.taskbar.resync_native_tray_from_registry();
            } else {
                app.taskbar.sync_tray_config(&app.persisted_cfg);
            }
        }
        SettingsSideEffect::SetRunAsAdmin(want_admin) => {
            if !app.taskbar.release_hosted_windows() {
                return;
            }
            let prev_pref = app.persisted_cfg.run_as_admin;
            if !app.commit_persisted_field(|c| c.run_as_admin = want_admin) {
                return;
            }
            let extra_flags = app.session.restart_flags();
            let ok = if want_admin {
                crate::native::restart_as_admin_for_hwnd_with_flags(app.taskbar.main_hwnd, extra_flags)
            } else {
                crate::native::restart_as_standard_user_for_hwnd_with_flags(
                    app.taskbar.main_hwnd,
                    extra_flags,
                )
            };
            if ok {
                // Keep current bars visible until the new process sends WM_APP_HANDOFF_QUIT after warmup.
            } else {
                let rollback_ok = app.commit_persisted_field(|c| c.run_as_admin = prev_pref);
                let lang = Lang::resolve(app.cfg.language);
                let base_msg = if lang == Lang::ZhCn {
                    if want_admin {
                        "管理员权限重启已取消或提权失败，当前仍以标准权限运行".to_string()
                    } else {
                        "以标准权限重启失败，当前仍以管理员权限运行".to_string()
                    }
                } else if want_admin {
                    "Elevated restart was cancelled or failed; continuing with standard privileges".to_string()
                } else {
                    "Failed to restart as standard user; continuing elevated".to_string()
                };
                let msg = if !rollback_ok {
                    if let Some(save_err) = app.settings_win.as_ref().and_then(SettingsWindow::save_error_msg).filter(|s| !s.is_empty()) {
                        format!("{base_msg} ({save_err})")
                    } else {
                        base_msg
                    }
                } else {
                    base_msg
                };
                if let Some(settings) = &mut app.settings_win {
                    settings.set_save_error_and_redraw(Some(msg), &app.engine, &app.cfg);
                }
            }
        }
        SettingsSideEffect::ImeProfilesChanged => {
            app.taskbar.refresh_ime_status();
        }
        SettingsSideEffect::InstallStagedUpdate => {
            if let Some(services::updates::UpdateStatus::Ready {
                info,
                staged_path,
                sha256,
                ..
            }) = app.settings_win.as_ref().map(SettingsWindow::snapshot_update_status)
            {
                let is_inst = services::updates::is_installer_asset_name(&info.asset_name);
                app.apply_update_package(&staged_path, Some(&sha256), &info.tag_name, is_inst);
            }
        }
        SettingsSideEffect::PickAndInstallLocalUpdate => {
            if let Some(settings) = &app.settings_win {
                let owner_hwnd = settings.hwnd;
                let zh = Lang::resolve(app.cfg.language) == Lang::ZhCn;
                PENDING_MODAL_ACTIONS.with(|q| {
                    q.borrow_mut().push_back(PendingModalAction::PickLocalUpdate { owner_hwnd, zh });
                });
            }
        }
        SettingsSideEffect::RestartApp => {
            app.request_restart_app();
        }
        SettingsSideEffect::RestoreAndExit => {
            app.request_restore_and_exit();
        }
        SettingsSideEffect::TestNotifBanner { otp } => {
            let mut preview_cfg = app.cfg.clone();
            preview_cfg.notif_takeover_enabled = true;
            let target_mon = app.taskbar.resolve_banner_monitor(preview_cfg.notif_banner_screen);
            let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
            let engine = Arc::clone(&app.engine);
            if let Some(banner) = app.ensure_notif_banner() {
                banner.push_test_banner(otp, &preview_cfg, &target_mon, &idx, &engine);
            }
            app.wake_main_loop_if_animating();
        }
        SettingsSideEffect::PreviewNotifSound => {
            services::notif_takeover::play_notif_sound(
                app.cfg.notif_takeover_sound_preset,
                &app.cfg.notif_takeover_custom_sound_path,
            );
        }
        SettingsSideEffect::PickCustomNotifSound => {
            if let Some(settings) = &app.settings_win {
                let owner_hwnd = settings.hwnd;
                let zh = Lang::resolve(app.cfg.language) == Lang::ZhCn;
                PENDING_MODAL_ACTIONS.with(|q| {
                    q.borrow_mut()
                        .push_back(PendingModalAction::PickCustomNotifSound { owner_hwnd, zh });
                });
            }
        }
        SettingsSideEffect::SetPinnedNotifPreview { pinned, otp } => {
            let mut preview_cfg = app.cfg.clone();
            preview_cfg.notif_takeover_enabled = true;
            let target_mon = app.taskbar.resolve_banner_monitor(preview_cfg.notif_banner_screen);
            let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
            let engine = Arc::clone(&app.engine);
            if pinned {
                if let Some(banner) = app.ensure_notif_banner() {
                    banner.set_pinned_preview(true, otp, &preview_cfg, &target_mon, &idx, &engine);
                }
            } else if let Some(banner) = &mut app.notif_banner {
                banner.set_pinned_preview(false, otp, &preview_cfg, &target_mon, &idx, &engine);
            }
            app.wake_main_loop_if_animating();
        }
        SettingsSideEffect::SetLivePanelPreview(opt) => match opt {
            Some(kind) => app.open_or_refresh_live_panel_preview(kind),
            None => app.close_live_panel_preview(),
        },
    }
}

fn live_preview_matches_tag(preview: SettingsLivePreview, tag: usize) -> bool {
    match preview {
        SettingsLivePreview::StartMenu => tag == TAG_START,
        SettingsLivePreview::QuickSettings => tag == TAG_QS,
        SettingsLivePreview::Calendar => tag == TAG_CAL,
        SettingsLivePreview::Notifications => tag == TAG_NOTIF,
        SettingsLivePreview::MonitorPanel => tag == TAG_MON_PANEL,
    }
}

fn detect_live_preview_trigger(
    tab_preview: Option<SettingsLivePreview>,
    cur: &Config,
    prev: &Config,
) -> Option<SettingsLivePreview> {
    let kind = tab_preview?;
    let changed = match kind {
        SettingsLivePreview::StartMenu => {
            cur.start_menu_layout != prev.start_menu_layout
                || cur.start_pinned_cols != prev.start_pinned_cols
                || cur.start_pinned_rows != prev.start_pinned_rows
                || cur.start_default_all_apps != prev.start_default_all_apps
                || cur.start_all_apps_grid != prev.start_all_apps_grid
                || cur.start_show_recent != prev.start_show_recent
                || cur.start_show_recent_files != prev.start_show_recent_files
                || cur.start_show_footer_folders != prev.start_show_footer_folders
                || cur.start_show_search_bar != prev.start_show_search_bar
                || cur.start_show_account_name != prev.start_show_account_name
                || cur.start_highlight_new_apps != prev.start_highlight_new_apps
                || cur.start_new_app_days != prev.start_new_app_days
        }
        SettingsLivePreview::QuickSettings => {
            cur.quick_tiles != prev.quick_tiles
                || cur.show_unsupported_brightness != prev.show_unsupported_brightness
        }
        SettingsLivePreview::Calendar => {
            cur.calendar_panel_layout != prev.calendar_panel_layout
                || cur.calendar_show_clock_header != prev.calendar_show_clock_header
                || cur.calendar_show_analog_clock != prev.calendar_show_analog_clock
                || cur.calendar_week_start != prev.calendar_week_start
                || cur.calendar_month_mode != prev.calendar_month_mode
                || cur.calendar_show_week_numbers != prev.calendar_show_week_numbers
                || cur.calendar_highlight_weekends != prev.calendar_highlight_weekends
                || cur.calendar_show_holidays != prev.calendar_show_holidays
                || cur.calendar_show_lunar != prev.calendar_show_lunar
        }
        SettingsLivePreview::Notifications => {
            cur.notif_panel_width != prev.notif_panel_width
                || cur.notif_group_by_app != prev.notif_group_by_app
                || cur.notif_expand_groups_default != prev.notif_expand_groups_default
                || cur.notif_show_images != prev.notif_show_images
        }
        SettingsLivePreview::MonitorPanel => {
            cur.sys_monitor_metrics != prev.sys_monitor_metrics
                || cur.sys_monitor_layout != prev.sys_monitor_layout
                || cur.sys_monitor_colored != prev.sys_monitor_colored
                || cur.sys_monitor_high_alert != prev.sys_monitor_high_alert
                || cur.sys_monitor_high_threshold != prev.sys_monitor_high_threshold
                || cur.sys_monitor_net_bits != prev.sys_monitor_net_bits
        }
    };
    changed.then_some(kind)
}

unsafe fn drain_deferred_events() {
    loop {
        let mut deferred = DEFERRED_EVENTS.with(|q| q.borrow_mut().pop_front());
        if deferred.is_none() {
            break;
        }
        RUNTIME.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    if let Some(ev) = deferred.take() {
                        match ev {
                            DeferredUiEvent::Popup(tag, pev) => handle_popup_event_inner(app, tag, pev),
                            DeferredUiEvent::Settings(sev) => handle_settings_event_inner(app, sev),
                        }
                    }
                }
            }
        });
        if let Some(ev) = deferred {
            DEFERRED_EVENTS.with(|q| q.borrow_mut().push_front(ev));
            break;
        }
    }
    drain_pending_modal_actions();
}

unsafe fn on_popup_event(tag: usize, ev: PopupEvent) {
    let mut deferred = Some(ev);
    RUNTIME.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(app) = guard.as_mut() {
                if let Some(e) = deferred.take() {
                    handle_popup_event_inner(app, tag, e);
                }
            }
        }
    });
    if let Some(e) = deferred {
        DEFERRED_EVENTS.with(|q| push_deferred_event(&mut q.borrow_mut(), DeferredUiEvent::Popup(tag, e)));
    } else {
        drain_deferred_events();
    }
}

unsafe fn on_settings_event(_tag: usize, ev: SettingsEv) {
    let mut deferred = Some(ev);
    RUNTIME.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(app) = guard.as_mut() {
                if let Some(e) = deferred.take() {
                    handle_settings_event_inner(app, e);
                }
            }
        }
    });
    if let Some(e) = deferred {
        DEFERRED_EVENTS.with(|q| push_deferred_event(&mut q.borrow_mut(), DeferredUiEvent::Settings(e)));
    } else {
        drain_deferred_events();
    }
}

unsafe fn cursor_inside_hwnd(hwnd: windows::Win32::Foundation::HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut pt = POINT::default();
    let mut rc = windows::Win32::Foundation::RECT::default();
    windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok()
        && windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rc).is_ok()
        && pt.x >= rc.left
        && pt.x < rc.right
        && pt.y >= rc.top
        && pt.y < rc.bottom
}

impl AppRuntime {
    fn sync_open_flyouts_to_taskbar(&mut self) {
        let qs_open = self.qs.host.visible;
        if qs_open != self.last_qs_open_sent {
            self.last_qs_open_sent = qs_open;
            self.hub.send(ServiceCmd::SetQuickSettingsOpen(qs_open));
        }
        if let Some(notifications) = &mut self.notifications {
            if !notifications.host.visible {
                notifications.prune_images_on_hide();
            }
        }
        let cal = self.calendar.as_ref().is_some_and(|p| p.host.visible);
        let clock_second_tick = cal || self.settings_win.as_ref().is_some_and(|settings| {
            settings.visible && match settings.active_tab() {
                SettingsTab::Tray => !settings.viewing_components(),
                SettingsTab::Clock => self.cfg.show_clock_seconds || self.cfg.calendar_show_analog_clock,
                _ => false,
            }
        });
        let task_view_open = self.task_view.as_ref().is_some_and(|t| t.visible);
        let flyout_mon_handle = if task_view_open {
            None
        } else {
            let candidates = [
                self.context_menu.is_visible().then_some(self.context_menu.host.hwnd),
                self.ime_switcher.host.visible.then_some(self.ime_switcher.host.hwnd),
                self.start_menu.host.visible.then_some(self.start_menu.host.hwnd),
                self.launcher.as_ref().filter(|p| p.host.visible).map(|p| p.host.hwnd),
                qs_open.then_some(self.qs.host.hwnd),
                cal.then(|| self.calendar.as_ref().map(|p| p.host.hwnd)).flatten(),
                self.notifications.as_ref().filter(|p| p.host.visible).map(|p| p.host.hwnd),
                self.monitor_panel.as_ref().filter(|p| p.host.visible).map(|p| p.host.hwnd),
            ];
            candidates
                .into_iter()
                .flatten()
                .find(|h| !h.0.is_null())
                .map(|h| unsafe {
                    windows::Win32::Graphics::Gdi::MonitorFromWindow(
                        h,
                        windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
                    )
                    .0 as isize
                })
        };
        self.taskbar.set_open_flyouts(OpenFlyoutFlags {
            clock_second_tick,
            start: self.start_menu.host.visible,
            search: self.launcher.as_ref().is_some_and(|p| p.host.visible),
            task_view: task_view_open,
            qs: qs_open,
            cal,
            notif: self.notifications.as_ref().is_some_and(|p| p.host.visible),
            ctx: self.context_menu.is_visible(),
            ime_switcher: self.ime_switcher.host.visible,
            monitor_panel: self.monitor_panel.as_ref().is_some_and(|p| p.host.visible),
            monitor_handle: flyout_mon_handle,
        });
        self.wake_main_loop_if_animating();
        self.maybe_trim_shared_app_icons(false);
    }

    fn hide_all_flyouts_except(&mut self, keep_tag: usize) {
        self.hide_flyouts(keep_tag, false);
    }

    fn hide_flyouts(&mut self, keep_tag: usize, keep_tray_overflow: bool) {
        if self
            .settings_live_preview
            .is_some_and(|p| !live_preview_matches_tag(p, keep_tag))
        {
            self.settings_live_preview = None;
            if let Some(settings) = &mut self.settings_win {
                settings.sync_live_panel_preview(None, &self.engine, &self.cfg);
            }
        }
        if self.taskbar.has_fullscreen_summoned_bar() {
            self.taskbar.extend_fullscreen_transition_grace(Duration::from_millis(350));
        }
        if keep_tag == 0 {
            let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            let fg_is_flyout_or_popup = !fg.0.is_null()
                && (self.start_menu.host.owns_hwnd(fg)
                    || self.launcher.as_ref().is_some_and(|p| p.host.owns_hwnd(fg))
                    || fg == self.qs.host.hwnd
                    || self.calendar.as_ref().is_some_and(|p| fg == p.host.hwnd)
                    || self.notifications.as_ref().is_some_and(|p| fg == p.host.hwnd)
                    || self.context_menu.owns_hwnd(fg)
                    || self.monitor_panel.as_ref().is_some_and(|p| fg == p.host.hwnd)
                    || self.task_view.as_ref().is_some_and(|tv| tv.owns_hwnd(fg))
                    || self.taskbar.is_bar_chrome_hwnd(fg));
            let mut pt = POINT::default();
            let bar_under_cursor = unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok()
            }
            .then(|| self.taskbar.bar_overlay_hwnd_at_screen_point(pt))
            .flatten();
            if let Some(target_bar) = bar_under_cursor {
                if fg_is_flyout_or_popup || self.taskbar.has_fullscreen_summoned_bar() {
                    let _ = self.taskbar.activate_bar_overlay(target_bar);
                }
            } else if fg_is_flyout_or_popup && self.taskbar.has_fullscreen_summoned_bar() {
                if let Some(target_bar) = self.taskbar.fullscreen_summoned_overlay_hwnd_for_window(fg, None) {
                    let _ = self.taskbar.activate_bar_overlay(target_bar);
                }
            }
        }
        self.taskbar.hide_bar_popups(keep_tray_overflow);
        if let Some(tv) = &mut self.task_view {
            tv.hide();
        }
        if keep_tag != TAG_QS {
            self.qs.hide();
        }
        if keep_tag != TAG_CAL {
            if let Some(calendar) = &mut self.calendar {
                calendar.host.hide();
            }
        }
        if keep_tag != TAG_NOTIF {
            if let Some(notifications) = &mut self.notifications {
                notifications.host.hide();
            }
        }
        if keep_tag != TAG_START {
            self.start_menu.hide();
        }
        if keep_tag != TAG_LAUNCH {
            if let Some(launcher) = &mut self.launcher {
                launcher.hide();
            }
        }
        if keep_tag != TAG_CTX && keep_tag != TAG_CTX_SUB {
            self.context_menu.hide_all();
            self.active_tsf_menu_btn = None;
        }
        if keep_tag != TAG_IME_SWITCHER {
            self.ime_switcher.cancel_and_hide();
        }
        if keep_tag != TAG_MON_PANEL {
            if let Some(monitor_panel) = &mut self.monitor_panel {
                monitor_panel.host.hide();
            }
        }
        self.taskbar.ensure_host_overlay_below_anchor();
        self.wake_main_loop_if_animating();
    }

    fn hide_other_flyouts_keep_overflow(&mut self) {
        if let Some(tv) = &mut self.task_view {
            tv.hide();
        }
        self.qs.hide();
        if let Some(calendar) = &mut self.calendar {
            calendar.host.hide();
        }
        if let Some(notifications) = &mut self.notifications {
            notifications.host.hide();
        }
        self.start_menu.hide();
        if let Some(launcher) = &mut self.launcher {
            launcher.hide();
        }
        self.ime_switcher.cancel_and_hide();
        if let Some(monitor_panel) = &mut self.monitor_panel {
            monitor_panel.host.hide();
        }
        self.active_tsf_menu_btn = None;
        self.context_menu.hide_all();
        self.sync_open_flyouts_to_taskbar();
    }

    fn show_tsf_ime_menu(&mut self, anchor: POINT, align_bottom: bool, items: Vec<TsfMenuItem>, button: TsfLangBarButton) {
        self.hide_all_flyouts_except(TAG_CTX);
        self.active_tsf_menu_btn = Some(button);
        let entries = items
            .into_iter()
            .map(|it| {
                if it.separator {
                    ContextMenuEntry::Separator
                } else {
                    ContextMenuEntry::Item {
                        label: it.label,
                        icon: MenuIcon::None,
                        danger: false,
                        checked: it.checked,
                        action: if it.grayed {
                            ContextMenuAction::Noop
                        } else {
                            ContextMenuAction::SelectTsfMenuItem(it.uid)
                        },
                    }
                }
            })
            .collect();
        self.show_context_menu(ContextMenuRequest {
            anchor,
            align_bottom,
            items: entries,
        });
    }

    fn show_ime_fallback(&mut self, req: &TsfRightClickRequest) {
        let fallback = self.taskbar.build_ime_fallback_context_menu(req.anchor_pt, req.is_top);
        self.hide_all_flyouts_except(TAG_CTX);
        self.show_context_menu(fallback);
    }

    fn show_context_menu(&mut self, req: ContextMenuRequest) {
        self.show_context_menu_with_animation(req, self.cfg.animations_enabled);
    }

    fn show_context_menu_with_animation(
        &mut self,
        req: ContextMenuRequest,
        animate_open: bool,
    ) {
        self.taskbar.hide_thumbnails_immediately();
        let mon = Self::monitor_for_point(req.anchor);
        self.context_menu.show(&self.engine, &self.cfg, req, &mon, animate_open);
        self.sync_open_flyouts_to_taskbar();
    }

    fn can_restore_start_menu_focus(&self, fg: HWND) -> bool {
        fg.0.is_null()
            || self.hwnd_matches_popup(self.start_menu.host.hwnd, fg)
            || self.context_menu.owns_hwnd(fg)
            || self.taskbar.is_bar_chrome_hwnd(fg)
    }

    fn restore_start_menu_focus(&self) {
        force_activate_window(self.start_menu.host.hwnd);
        self.start_menu.host.focus_search();
    }

    fn execute_context_action(&mut self, act: ContextMenuAction) {
        match act {
            ContextMenuAction::LaunchApp(entry) => {
                self.taskbar.note_user_launched_entry(&entry);
                taskbar::launch_new_instance(&entry);
            }
            ContextMenuAction::LaunchJumpListItem(launch) => {
                self.hide_all_flyouts_except(0);
                self.taskbar.note_user_launched_jumplist(&launch);
                taskbar::jumplist::launch_jumplist_item(&launch);
            }
            ContextMenuAction::PinTaskbarApp(entry) => {
                let raw_exe = entry
                    .windows
                    .first()
                    .map(|w| w.exe_path.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(entry.icon_source.clone());
                let exe = taskbar::resolve_pin_exe_path(&entry.label, &raw_exe);
                if taskbar::pin_app_to_taskbar(&entry.label, &exe) {
                    if !self.cfg.pinned_order.contains(&entry.key) {
                        let key = entry.key.clone();
                        self.commit_persisted_field(|c| {
                            if !c.pinned_order.contains(&key) {
                                c.pinned_order.push(key.clone());
                            }
                        });
                    }
                    self.update_taskbar_config();
                }
            }
            ContextMenuAction::UnpinTaskbarApp(lnk) => {
                if taskbar::unpin_app_from_taskbar(&lnk) {
                    self.taskbar.pinned = taskbar::scan_pinned_apps(&self.cfg.pinned_order);
                    self.taskbar.refresh_entries();
                    self.taskbar.render_all();
                }
            }
            ContextMenuAction::CloseAppWindows(hwnds) => {
                for h in hwnds {
                    taskbar::close_hwnd(h);
                }
                self.taskbar.refresh_entries();
                self.taskbar.render_all();
            }
            ContextMenuAction::EndAppTask(target) => {
                PENDING_MODAL_ACTIONS.with(|q| {
                    q.borrow_mut().push_back(PendingModalAction::EndAppTask(target));
                });
            }
            ContextMenuAction::OpenUri(uri) => {
                self.hide_all_flyouts_except(0);
                shell_open(uri, None);
            }
            ContextMenuAction::OpenCmd(cmd) => {
                self.hide_all_flyouts_except(0);
                if cmd.eq_ignore_ascii_case("explorer.exe") {
                    let _ = open_default_file_manager();
                } else {
                    shell_open(cmd, None);
                }
            }
            ContextMenuAction::ShowDesktop => {
                self.hide_all_flyouts_except(0);
                trigger_show_desktop();
            }
            ContextMenuAction::OpenSystemTool(tool) => {
                self.hide_all_flyouts_except(0);
                let _ = flyouts::win_x::launch_system_tool(tool);
            }
            ContextMenuAction::Power(action) => {
                self.hide_all_flyouts_except(0);
                native::power::request(action, Lang::resolve(self.cfg.language));
            }
            ContextMenuAction::OpenSubmenu(_) | ContextMenuAction::SubmenuBack => {}
            ContextMenuAction::OpenFluentSettings(tab) => {
                self.open_settings_window(tab);
            }
            ContextMenuAction::OpenFluentPanel(panel, anchor) => {
                self.open_fluent_panel(panel, anchor);
            }
            ContextMenuAction::ToggleNativeTakeover => {
                if self.session == TaskbarSession::Replacement {
                    let prev = self.persisted_cfg.hide_native_taskbar;
                    let want = !prev;
                    if self.commit_persisted_field(|c| c.hide_native_taskbar = want) {
                        if !self.taskbar.commit_native_takeover(want) {
                            let detail = self.taskbar.last_takeover_error().map(str::to_string);
                            let _ = self.commit_persisted_field(|c| c.hide_native_taskbar = prev);
                            let msg = self.format_takeover_error_msg(detail.as_deref());
                            if !self.settings_win.as_ref().is_some_and(|settings| settings.visible) {
                                self.open_settings_window(SettingsTab::System);
                            }
                            if let Some(settings) = &mut self.settings_win {
                                settings.set_save_error_and_redraw(Some(msg), &self.engine, &self.cfg);
                            }
                        } else {
                            if let Some(settings) = &mut self.settings_win {
                                settings.set_save_error_and_redraw(None, &self.engine, &self.cfg);
                            }
                            if want && (self.cfg.bar_style == BarStyle::FloatingDock || self.cfg.is_auto_hide_active()) {
                                self.taskbar.schedule_workarea_release_refit();
                            }
                        }
                        self.update_taskbar_config();
                        let effective_hk = self.effective_hotkeys();
                        sync_global_hotkey_hook(self.taskbar.main_hwnd, &effective_hk);
                        self.taskbar.sync_ime_watcher_flags();
                        self.sync_self_tray();
                    }
                }
            }
            ContextMenuAction::ToggleBarStyle => {
                let next_style = if self.persisted_cfg.bar_style == BarStyle::FloatingDock {
                    BarStyle::Windows11
                } else {
                    BarStyle::FloatingDock
                };
                if self.commit_persisted_field(|c| c.bar_style = next_style) {
                    let eff_cfg = self.effective_taskbar_cfg();
                    self.taskbar.update_config(&eff_cfg);
                }
            }
            ContextMenuAction::SetMonitorLayout(layout) => {
                if self.commit_persisted_field(|c| c.sys_monitor_layout = layout) {
                    self.update_taskbar_config();
                    if let Some(settings) = self.settings_win.as_mut().filter(|p| p.visible && !p.is_minimized()) {
                        settings.render_and_present(&self.engine, &self.cfg);
                    }
                }
            }
            ContextMenuAction::RestartApp => {
                self.request_restart_app();
            }
            ContextMenuAction::RescanTrayIcons => {
                let _ = self.taskbar.rescan_tray_icons();
            }
            ContextMenuAction::RestoreNativeAndExit => {
                self.request_restore_and_exit();
            }
            ContextMenuAction::ToggleDnd => {
                let target = !self.persisted_cfg.dnd_enabled;
                if self.commit_persisted_field(|c| c.dnd_enabled = target) {
                    self.taskbar.sync_dnd_enabled(self.cfg.dnd_enabled);
                    let sys = self.hub.snapshot_arc();
                    self.qs.redraw_if_visible(&self.engine, &self.cfg, &sys);
                    if let Some(notifications) = self.notifications.as_mut().filter(|p| p.host.visible) {
                        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                        notifications.redraw_if_visible(&self.engine, &self.cfg, &sys, &idx);
                    }
                }
            }
            ContextMenuAction::ToggleImeZhEn => {
                let prev_fg = self.taskbar.last_external_fg_hwnd();
                let prev_tid = prev_fg
                    .map(|h| unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(h, None)
                    })
                    .unwrap_or(0);
                request_ime_toggle_async(
                    windows::Win32::Foundation::RECT::default(),
                    POINT::default(),
                    prev_fg,
                    prev_tid,
                );
            }
            ContextMenuAction::SelectTsfMenuItem(uid) => {
                if let Some(btn) = self.active_tsf_menu_btn.take() {
                    let _ = btn.on_menu_select(uid);
                }
                self.taskbar.refresh_ime_status();
            }
            ContextMenuAction::Noop => {}
            ContextMenuAction::ActivateImeProfile(prof) => {
                let prev_fg = self.taskbar.last_external_fg_hwnd();
                restore_external_foreground_for_ime_switch(prev_fg);
                request_ime_activate_async(prof, prev_fg);
                self.update_taskbar_config();
            }
            ContextMenuAction::RestartImeProfile(prof) => {
                let prev_fg_raw = self
                    .taskbar
                    .last_external_fg_hwnd()
                    .map(|h| h.0 as isize)
                    .unwrap_or(0);
                let _ = std::thread::Builder::new()
                    .name("batten-ime-restart".into())
                    .spawn(move || {
                        let fg = (prev_fg_raw != 0).then_some(HWND(prev_fg_raw as *mut _));
                        if prof.is_active {
                            restore_external_foreground_for_ime_switch(fg);
                        }
                        let _ = restart_ime_profile(&prof);
                        request_ime_refresh_async(fg);
                    });
            }
            ContextMenuAction::RestartTextInputService => {
                let prev_fg_raw = self
                    .taskbar
                    .last_external_fg_hwnd()
                    .map(|h| h.0 as isize)
                    .unwrap_or(0);
                let _ = std::thread::Builder::new()
                    .name("batten-ime-restart".into())
                    .spawn(move || {
                        let fg = (prev_fg_raw != 0).then_some(HWND(prev_fg_raw as *mut _));
                        let _ = restart_windows_text_input_service();
                        request_ime_refresh_async(fg);
                    });
            }
            ContextMenuAction::ToggleImeProfile {
                profile,
                enable,
                anchor,
                align_bottom,
            } => {
                let _ = set_ime_profile_enabled(&profile, enable);
                self.update_taskbar_config();
                if let Some(req) = self.taskbar.build_ime_menu_request(anchor, align_bottom) {
                    if self.context_menu.is_visible() {
                        self.context_menu.update_items_in_place(&self.engine, &self.cfg, req);
                    } else {
                        self.show_context_menu(req);
                    }
                }
            }
            ContextMenuAction::PinTrayIcon(id) => {
                let id_for_reg = id.clone();
                self.commit_tray_mutation(
                    vec![id.clone()],
                    move |c| {
                        c.hidden_tray_apps.retain(|k| k != &id);
                        if !c.pinned_tray_apps.contains(&id) {
                            c.pinned_tray_apps.push(id.clone());
                        }
                    },
                    move |tb| tb.write_native_tray_promotion_for_id(&id_for_reg, true),
                );
            }
            ContextMenuAction::UnpinTrayIcon(id) => {
                let id_for_reg = id.clone();
                self.commit_tray_mutation(
                    vec![id.clone()],
                    move |c| {
                        c.pinned_tray_apps.retain(|k| k != &id);
                        if !c.hidden_tray_apps.contains(&id) {
                            c.hidden_tray_apps.push(id.clone());
                        }
                    },
                    move |tb| tb.write_native_tray_promotion_for_id(&id_for_reg, false),
                );
            }
            ContextMenuAction::StartLaunch(path) => {
                self.hide_all_flyouts_except(0);
                let _ = native::launch_app_or_shortcut(&path.to_string_lossy());
            }
            ContextMenuAction::StartRevealFolder(path) => {
                self.hide_all_flyouts_except(0);
                shell_reveal_in_file_manager(&path);
            }
            ContextMenuAction::StartPin(name, path) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx);
                let pstr = path.to_string_lossy().to_string();
                let key = flyouts::start_menu::pin_path_key(&pstr);
                if !list.iter().any(|x| flyouts::start_menu::pin_path_key(&x.path) == key) {
                    list.push(config::StartShortcut { name, path: pstr });
                    self.persist_and_refresh_start_pinned(list, &idx);
                }
            }
            ContextMenuAction::StartUnpin(path) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx);
                let key = flyouts::start_menu::pin_path_key(&path);
                if let Some(i) = list.iter().position(|x| flyouts::start_menu::pin_path_key(&x.path) == key) {
                    list.remove(i);
                    self.persist_and_refresh_start_pinned(list, &idx);
                }
            }
            ContextMenuAction::NotifDisableApp(app_id) => {
                self.hub.send(ServiceCmd::DisableAppNotifications(app_id));
            }
            ContextMenuAction::NotifHighPriority(app_id) => {
                self.hub.send(ServiceCmd::SetAppHighPriority(app_id));
            }
            ContextMenuAction::OpenAppNotifSettings(app_id, app_name) => {
                if let Some(notifications) = &mut self.notifications {
                    notifications.host.hide();
                }
                crate::services::notifications::open_app_notification_settings(&app_id, &app_name);
            }
            ContextMenuAction::NotifOpenUrl(url) => {
                if let Some(notifications) = &mut self.notifications {
                    notifications.host.hide();
                }
                if services::notifications::is_safe_protocol_uri(&url) {
                    native::shell_open_uri_deelevated(&url);
                }
            }
            ContextMenuAction::NotifCopyText(txt) => {
                if let Some(popup) = &self.notifications {
                    let _ = native::copy_text_to_clipboard(popup.host.hwnd, &txt);
                }
            }
            ContextMenuAction::NotifTogglePin(id) => {
                self.hub.toggle_pin_notification_now(id);
                let sys = self.hub.snapshot_arc();
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                if let Some(notifications) = &mut self.notifications {
                    notifications.redraw_if_visible(&self.engine, &self.cfg, &sys, &idx);
                }
            }
            ContextMenuAction::NotifDeleteHistory(id) => {
                self.hub.delete_history_notification_now(id);
                let sys = self.hub.snapshot_arc();
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                if let Some(notifications) = &mut self.notifications {
                    notifications.redraw_if_visible(&self.engine, &self.cfg, &sys, &idx);
                }
            }
            ContextMenuAction::TaskViewSnap {
                hwnd,
                mon_handle,
                left_half,
            } => {
                if let Some(tv) = &mut self.task_view {
                    tv.hide();
                }
                self.sync_open_flyouts_to_taskbar();
                let mons = enumerate_monitors();
                if let Some(mon) = mons.iter().find(|m| m.handle == mon_handle).or_else(|| mons.first()) {
                    let _ = native::snap_window_to_monitor_half(
                        windows::Win32::Foundation::HWND(hwnd as *mut _),
                        mon,
                        left_half,
                    );
                }
            }
            ContextMenuAction::TaskViewMoveMonitor { hwnd, mon_handle } => {
                let mons = enumerate_monitors();
                if let Some(dst) = mons.iter().find(|m| m.handle == mon_handle) {
                    let _ = native::move_window_to_monitor(
                        windows::Win32::Foundation::HWND(hwnd as *mut _),
                        dst,
                    );
                }
                if let Some(tv) = &mut self.task_view {
                    tv.refresh_if_visible();
                }
            }
            ContextMenuAction::TaskViewMoveDesktop { hwnd, desktop_guid } => {
                let _ = native::move_window_to_virtual_desktop(
                    windows::Win32::Foundation::HWND(hwnd as *mut _),
                    desktop_guid,
                );
                if let Some(tv) = &mut self.task_view {
                    tv.refresh_if_visible();
                }
            }
            ContextMenuAction::TaskViewClose(hwnd) => {
                taskbar::close_hwnd(hwnd);
                if let Some(tv) = &mut self.task_view {
                    tv.refresh_if_visible();
                }
            }
            ContextMenuAction::CalOpenDayDetail(y, m, d) => {
                if let Some(calendar) = &mut self.calendar {
                    calendar.open_day_detail(y, m, d, &self.engine, &self.cfg);
                }
            }
            ContextMenuAction::CalCopyDate(y, m, d) => {
                let txt = format!("{y:04}-{m:02}-{d:02}");
                if let Some(calendar) = &self.calendar {
                    let _ = native::copy_text_to_clipboard(calendar.host.hwnd, &txt);
                    if calendar.host.visible {
                        native::force_activate_window(calendar.host.hwnd);
                    }
                }
            }
            ContextMenuAction::RunAsAdmin(target) => {
                self.hide_all_flyouts_except(0);
                let _ = native::shell_run_as_admin(&target);
            }
            ContextMenuAction::ShowProperties(path) => {
                self.hide_all_flyouts_except(0);
                let _ = native::shell_show_properties(&path);
            }
            ContextMenuAction::StartMoveToTop(path) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx);
                let key = flyouts::start_menu::pin_path_key(&path);
                if let Some(i) = list.iter().position(|x| flyouts::start_menu::pin_path_key(&x.path) == key) {
                    if flyouts::start_menu::reorder_pinned_items(&mut list, i, 0) {
                        self.persist_and_refresh_start_pinned(list, &idx);
                    }
                }
            }
            ContextMenuAction::StartPinToTaskbar(name, path) => {
                let exe = taskbar::resolve_pin_exe_path(&name, &path.to_string_lossy());
                if taskbar::pin_app_to_taskbar(&name, &exe) {
                    self.taskbar.pinned = taskbar::scan_pinned_apps(&self.cfg.pinned_order);
                    self.taskbar.refresh_entries();
                    self.taskbar.render_all();
                    let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                    if self.start_menu.host.visible {
                        self.start_menu.render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned);
                        self.start_menu.present_after_render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, false, false);
                    }
                }
            }
            ContextMenuAction::StartUnpinFromTaskbar(_name, lnk_path) => {
                if taskbar::unpin_app_from_taskbar(&lnk_path) {
                    self.taskbar.pinned = taskbar::scan_pinned_apps(&self.cfg.pinned_order);
                    self.taskbar.refresh_entries();
                    self.taskbar.render_all();
                    let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                    if self.start_menu.host.visible {
                        self.start_menu.render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned);
                        self.start_menu.present_after_render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, false, false);
                    }
                }
            }
            ContextMenuAction::TaskbarPinToStart(entry) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx);
                let raw_path = entry
                    .pinned
                    .as_ref()
                    .filter(|p| p.lnk_path.exists())
                    .map(|p| p.lnk_path.to_string_lossy().to_string())
                    .or_else(|| {
                        entry
                            .pinned
                            .as_ref()
                            .filter(|p| !p.target_exe.is_empty())
                            .map(|p| p.target_exe.clone())
                    })
                    .or_else(|| {
                        entry
                            .windows
                            .iter()
                            .find(|w| !w.exe_path.is_empty())
                            .map(|w| w.exe_path.clone())
                    })
                    .unwrap_or_else(|| entry.icon_source.clone());
                if !raw_path.is_empty()
                    && flyouts::start_menu::matching_taskbar_pin(&list, &entry).is_none()
                {
                    list.push(config::StartShortcut {
                        name: entry.label,
                        path: raw_path,
                    });
                    self.persist_and_refresh_start_pinned(list, &idx);
                }
            }
            ContextMenuAction::TaskbarUnpinFromStart(entry) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx);
                if let Some(i) = flyouts::start_menu::matching_taskbar_pin(&list, &entry) {
                    list.remove(i);
                    self.persist_and_refresh_start_pinned(list, &idx);
                }
            }
            ContextMenuAction::WindowMinimize(hwnd) => {
                taskbar::minimize_hwnd(hwnd);
            }
            ContextMenuAction::WindowMaximizeOrRestore(hwnd) => {
                taskbar::maximize_or_restore_hwnd(hwnd);
            }
            ContextMenuAction::UninstallApp(target) => {
                self.hide_all_flyouts_except(0);
                let lang = i18n::Lang::resolve(self.cfg.language);
                services::uninstall::launch_app_uninstall(
                    target,
                    lang,
                    Arc::clone(&self.index),
                    self.taskbar.main_hwnd,
                );
            }
        }
    }

    fn persist_and_refresh_start_pinned(
        &mut self,
        list: Vec<config::StartShortcut>,
        idx: &services::indexer::IndexStore,
    ) {
        let edit = self.start_menu.edit_pins(&self.persisted_cfg, list);
        let saved = self.commit_persisted_field_and_sync(
            |cfg| edit.apply(cfg),
            |src, dst| dst.sync_start_pins_from(src),
        );
        if saved {
            self.taskbar.sync_start_pins(&self.persisted_cfg);
        }
        if self.start_menu.host.visible {
            self.start_menu.render(&self.engine, &self.cfg, idx, &self.taskbar.pinned);
            self.start_menu.present_after_render(
                &self.engine,
                &self.cfg,
                idx,
                &self.taskbar.pinned,
                false,
                false,
            );
        }
    }

    fn show_task_view_context_menu(&mut self, req: TaskViewContextRequest) {
        let lang = Lang::resolve(self.cfg.language);
        let is_zh = lang == Lang::ZhCn;
        let mut items = vec![
            ContextMenuEntry::Item {
                label: if is_zh { "贴靠到屏幕左侧" } else { "Snap Left" }.to_string(),
                icon: MenuIcon::Glyph("\u{E76B}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::TaskViewSnap {
                    hwnd: req.hwnd,
                    mon_handle: req.mon.handle,
                    left_half: true,
                },
            },
            ContextMenuEntry::Item {
                label: if is_zh { "贴靠到屏幕右侧" } else { "Snap Right" }.to_string(),
                icon: MenuIcon::Glyph("\u{E76C}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::TaskViewSnap {
                    hwnd: req.hwnd,
                    mon_handle: req.mon.handle,
                    left_half: false,
                },
            },
        ];
        if req.monitors.len() > 1 {
            items.push(ContextMenuEntry::Separator);
            for (idx, m) in req.monitors.iter().enumerate() {
                if m.handle == req.mon.handle {
                    continue;
                }
                items.push(ContextMenuEntry::Item {
                    label: if is_zh {
                        format!("移动到显示器 {} ({})", idx + 1, m.device_name)
                    } else {
                        format!("Move to Display {} ({})", idx + 1, m.device_name)
                    },
                    icon: MenuIcon::Glyph("\u{E7F4}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::TaskViewMoveMonitor {
                        hwnd: req.hwnd,
                        mon_handle: m.handle,
                    },
                });
            }
        }
        let other_desktops: Vec<&native::VirtualDesktopInfo> = req
            .desktops
            .iter()
            .filter(|d| !d.is_current && d.guid != [0u8; 16])
            .collect();
        if !other_desktops.is_empty() {
            items.push(ContextMenuEntry::Separator);
            for d in other_desktops {
                items.push(ContextMenuEntry::Item {
                    label: if is_zh {
                        format!("移动到 {}", d.name)
                    } else {
                        format!("Move to {}", d.name)
                    },
                    icon: MenuIcon::Glyph("\u{E8A7}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::TaskViewMoveDesktop {
                        hwnd: req.hwnd,
                        desktop_guid: d.guid,
                    },
                });
            }
        }
        items.push(ContextMenuEntry::Separator);
        items.push(ContextMenuEntry::Item {
            label: strings(lang).ctx_close_window.to_string(),
            icon: MenuIcon::Glyph("\u{E8BB}"),
            danger: true,
            checked: false,
            action: ContextMenuAction::TaskViewClose(req.hwnd),
        });
        let _ = (req.title, req.exe_path);
        self.show_context_menu(ContextMenuRequest {
            anchor: req.anchor,
            align_bottom: false,
            items,
        });
    }

    fn monitor_for_point(pt: POINT) -> MonitorDesc {
        let mons = enumerate_monitors();
        mons.iter()
            .find(|m| {
                pt.x >= m.bounds.left
                    && pt.x < m.bounds.right
                    && pt.y >= m.bounds.top
                    && pt.y < m.bounds.bottom
            })
            .cloned()
            .or_else(|| mons.into_iter().next())
            .unwrap_or_else(|| MonitorDesc {
                handle: 0,
                bounds: windows::Win32::Foundation::RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                dpi: 96,
                is_primary: true,
                device_name: String::new(),
                refresh_hz: 60,
            })
    }

    fn toggle_monitor_panel(&mut self, anchor: POINT) {
        let debounce = Duration::from_millis(350);
        self.ensure_monitor_panel();
        if let Some(popup) = self.monitor_panel.as_ref().filter(|p| p.host.visible) {
            self.handoff_focus_to_summoned_bar_if_needed(popup.host.hwnd, Some(anchor));
            if let Some(monitor_panel) = &mut self.monitor_panel {
                monitor_panel.host.hide();
            }
            self.sync_open_flyouts_to_taskbar();
            self.sync_telemetry_sampling();
            return;
        }
        if let Some(popup) = self.monitor_panel.as_mut().filter(|p| p.host.was_just_deactivated(debounce)) {
            popup.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_MON_PANEL);
        let mon = Self::monitor_for_point(Self::edge_anchor_probe(self.cfg.bar_edge, anchor));
        let sys = self.hub.snapshot_arc();
        if let Some(monitor_panel) = &mut self.monitor_panel {
            monitor_panel.show(&self.engine, &self.cfg, &sys, anchor, &mon);
        }
        self.sync_open_flyouts_to_taskbar();
        self.sync_telemetry_sampling();
    }

    fn edge_anchor_probe(edge: BarEdge, anchor: POINT) -> POINT {
        match edge {
            BarEdge::Top => POINT { x: anchor.x - 10, y: anchor.y + 10 },
            BarEdge::Bottom => POINT { x: anchor.x - 10, y: anchor.y - 10 },
            BarEdge::Left => POINT { x: anchor.x + 10, y: anchor.y - 10 },
            BarEdge::Right => POINT { x: anchor.x - 10, y: anchor.y - 10 },
        }
    }

    fn toggle_qs(&mut self, anchor: POINT) {
        self.open_qs_page(anchor, QsPage::Main, true);
    }

    fn open_qs_page(&mut self, anchor: POINT, page: QsPage, toggle_if_open: bool) {
        let debounce = Duration::from_millis(350);
        if toggle_if_open && self.qs.host.visible {
            self.handoff_focus_to_summoned_bar_if_needed(self.qs.host.hwnd, Some(anchor));
            self.qs.hide();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if toggle_if_open && self.qs.host.was_just_deactivated(debounce) {
            self.qs.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_QS);
        let mon = Self::monitor_for_point(Self::edge_anchor_probe(self.cfg.bar_edge, anchor));
        let sys = self.hub.snapshot_arc();
        self.qs.show_page(page, &self.engine, &self.cfg, &sys, anchor, &mon);
        self.sync_open_flyouts_to_taskbar();
        self.hub.send(match page {
            QsPage::Audio => ServiceCmd::RefreshAudio,
            _ => ServiceCmd::RefreshAll,
        });
    }

    fn open_fluent_panel(&mut self, panel: FluentPanel, anchor: POINT) {
        match panel {
            FluentPanel::Search => self.toggle_launcher(Some(anchor)),
            FluentPanel::QuickSettings => self.toggle_qs(anchor),
            FluentPanel::QuickSettingsAudio => self.open_qs_page(anchor, QsPage::Audio, false),
            FluentPanel::Calendar => self.toggle_cal(anchor),
            FluentPanel::Start => self.toggle_start(anchor),
            FluentPanel::Notifications => self.toggle_notif(anchor),
        }
    }

    fn toggle_cal(&mut self, anchor: POINT) {
        let debounce = Duration::from_millis(350);
        self.ensure_calendar();
        if let Some(popup) = self.calendar.as_ref().filter(|p| p.host.visible) {
            self.handoff_focus_to_summoned_bar_if_needed(popup.host.hwnd, Some(anchor));
            if let Some(calendar) = &mut self.calendar {
                calendar.host.hide();
            }
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if let Some(popup) = self.calendar.as_mut().filter(|p| p.host.was_just_deactivated(debounce)) {
            popup.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_CAL);
        let mon = Self::monitor_for_point(Self::edge_anchor_probe(self.cfg.bar_edge, anchor));
        if let Some(calendar) = &mut self.calendar {
            calendar.show(&self.engine, &self.cfg, anchor, &mon);
        }
        self.sync_open_flyouts_to_taskbar();
    }

    fn toggle_notif(&mut self, anchor: POINT) {
        let debounce = Duration::from_millis(350);
        self.ensure_notifications();
        if let Some(popup) = self.notifications.as_ref().filter(|p| p.host.visible) {
            self.handoff_focus_to_summoned_bar_if_needed(popup.host.hwnd, Some(anchor));
            if let Some(notifications) = &mut self.notifications {
                notifications.host.hide();
            }
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if let Some(popup) = self.notifications.as_mut().filter(|p| p.host.was_just_deactivated(debounce)) {
            popup.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_NOTIF);
        let mon = Self::monitor_for_point(Self::edge_anchor_probe(self.cfg.bar_edge, anchor));
        self.hub.send(ServiceCmd::RefreshNotifications);
        let sys = self.hub.snapshot_arc();
        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
        if let Some(notifications) = &mut self.notifications {
            notifications.show(&self.engine, &self.cfg, &sys, &idx, anchor, &mon);
        }
        self.sync_open_flyouts_to_taskbar();
    }

    fn toggle_start(&mut self, anchor: POINT) {
        let debounce = Duration::from_millis(350);
        if self.start_menu.host.visible {
            self.handoff_focus_to_summoned_bar_if_needed(self.start_menu.host.hwnd, Some(anchor));
            self.start_menu.hide();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if self.start_menu.host.was_just_deactivated(debounce) {
            self.start_menu.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_START);
        services::indexer::IndexStore::maybe_refresh_if_stale(
            &self.index,
            Some(self.taskbar.main_hwnd),
            5,
        );
        let mon = Self::monitor_for_point(anchor);
        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
        self.start_menu.show(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, anchor, &mon);
        self.sync_open_flyouts_to_taskbar();
    }

    fn resolve_settings_preview_monitor(&self) -> MonitorDesc {
        let mons = enumerate_monitors();
        if let Some(settings) = &self.settings_win {
            if !settings.hwnd.0.is_null() {
                let hmon = unsafe {
                    windows::Win32::Graphics::Gdi::MonitorFromWindow(
                        settings.hwnd,
                        windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
                    )
                    .0 as isize
                };
                if let Some(m) = mons.iter().find(|m| m.handle == hmon) {
                    return m.clone();
                }
            }
        }
        mons.iter()
            .find(|m| m.is_primary)
            .cloned()
            .or_else(|| mons.into_iter().next())
            .unwrap_or_else(|| Self::monitor_for_point(POINT { x: 0, y: 0 }))
    }

    fn open_or_refresh_live_panel_preview(&mut self, kind: SettingsLivePreview) {
        self.settings_live_preview = Some(kind);
        let mon = self.resolve_settings_preview_monitor();
        match kind {
            SettingsLivePreview::StartMenu => {
                self.hide_all_flyouts_except(TAG_START);
                services::indexer::IndexStore::maybe_refresh_if_stale(
                    &self.index,
                    Some(self.taskbar.main_hwnd),
                    5,
                );
                let anchor = self
                    .taskbar
                    .control_anchor_on_monitor(&mon, taskbar::window::BarControlKind::Start);
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                self.start_menu
                    .show_preview(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, anchor, &mon);
            }
            SettingsLivePreview::QuickSettings => {
                self.hide_all_flyouts_except(TAG_QS);
                let anchor = self.taskbar.control_anchor_on_monitor(
                    &mon,
                    taskbar::window::BarControlKind::QuickSettings,
                );
                let sys = self.hub.snapshot_arc();
                self.qs
                    .show_preview(&self.engine, &self.cfg, &sys, anchor, &mon);
                self.hub.send(ServiceCmd::RefreshAll);
            }
            SettingsLivePreview::Calendar => {
                self.hide_all_flyouts_except(TAG_CAL);
                self.ensure_calendar();
                let anchor = self
                    .taskbar
                    .control_anchor_on_monitor(&mon, taskbar::window::BarControlKind::Clock);
                if let Some(calendar) = &mut self.calendar {
                    calendar.show_preview(&self.engine, &self.cfg, anchor, &mon);
                }
            }
            SettingsLivePreview::Notifications => {
                self.hide_all_flyouts_except(TAG_NOTIF);
                self.ensure_notifications();
                let anchor = self.taskbar.control_anchor_on_monitor(
                    &mon,
                    taskbar::window::BarControlKind::Notifications,
                );
                self.hub.send(ServiceCmd::RefreshNotifications);
                let sys = self.hub.snapshot_arc();
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                if let Some(notifications) = &mut self.notifications {
                    notifications.show_preview(&self.engine, &self.cfg, &sys, &idx, anchor, &mon);
                }
            }
            SettingsLivePreview::MonitorPanel => {
                self.hide_all_flyouts_except(TAG_MON_PANEL);
                self.ensure_monitor_panel();
                let anchor = self.taskbar.control_anchor_on_monitor(
                    &mon,
                    taskbar::window::BarControlKind::SysMonitor,
                );
                let sys = self.hub.snapshot_arc();
                if let Some(monitor_panel) = &mut self.monitor_panel {
                    monitor_panel.show_preview(&self.engine, &self.cfg, &sys, anchor, &mon);
                }
            }
        }
        self.sync_open_flyouts_to_taskbar();
        self.sync_telemetry_sampling();
    }

    fn close_live_panel_preview(&mut self) {
        let Some(kind) = self.settings_live_preview.take() else {
            return;
        };
        match kind {
            SettingsLivePreview::StartMenu => self.start_menu.hide(),
            SettingsLivePreview::QuickSettings => self.qs.hide(),
            SettingsLivePreview::Calendar => {
                if let Some(calendar) = &mut self.calendar {
                    calendar.host.hide();
                }
            }
            SettingsLivePreview::Notifications => {
                if let Some(notifications) = &mut self.notifications {
                    notifications.host.hide();
                }
            }
            SettingsLivePreview::MonitorPanel => {
                if let Some(monitor_panel) = &mut self.monitor_panel {
                    monitor_panel.host.hide();
                }
            }
        }
        self.sync_open_flyouts_to_taskbar();
        self.sync_telemetry_sampling();
    }

    fn toggle_launcher(&mut self, anchor_point: Option<POINT>) {
        let debounce = Duration::from_millis(350);
        self.ensure_launcher();
        if let Some(popup) = self.launcher.as_ref().filter(|p| p.host.visible) {
            self.handoff_focus_to_summoned_bar_if_needed(popup.host.hwnd, anchor_point);
            if let Some(launcher) = &mut self.launcher {
                launcher.hide();
            }
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if let Some(popup) = self.launcher.as_mut().filter(|p| p.host.was_just_deactivated(debounce)) {
            popup.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_LAUNCH);
        services::indexer::IndexStore::maybe_refresh_if_stale(
            &self.index,
            Some(self.taskbar.main_hwnd),
            5,
        );
        let mon = anchor_point
            .map(Self::monitor_for_point)
            .unwrap_or_else(Self::cursor_monitor);
        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
        if let Some(launcher) = &mut self.launcher {
            launcher.show(&self.engine, &self.cfg, &idx, anchor_point, &mon);
        }
        self.sync_open_flyouts_to_taskbar();
    }

    fn toggle_task_view(&mut self, mon: MonitorDesc) {
        if !self.cfg.custom_task_view {
            self.hide_all_flyouts_except(0);
            native::trigger_native_task_view();
            return;
        }
        if self.task_view.as_ref().is_some_and(|tv| tv.visible) {
            let fg_tv = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            if self.task_view.as_ref().is_some_and(|tv| tv.owns_hwnd(fg_tv)) {
                self.handoff_focus_to_summoned_bar_if_needed(fg_tv, None);
            }
            if let Some(tv) = &mut self.task_view {
                tv.hide();
            }
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(0);
        self.ensure_task_view();
        if let Some(tv) = &mut self.task_view {
            tv.toggle(&self.cfg, &mon);
        }
        self.sync_open_flyouts_to_taskbar();
    }

    fn redraw_visible_flyouts_and_settings(&mut self) {
        self.context_menu.refresh_theme_if_visible(&self.engine, &self.cfg);
        let sys = self.hub.snapshot_arc();
        if self.qs.host.visible {
            self.qs.host.sync_material(&self.cfg);
        }
        self.qs.redraw_if_visible(&self.engine, &self.cfg, &sys);
        if let Some(calendar) = &mut self.calendar {
            calendar.tick_clock(&self.engine, &self.cfg);
            if calendar.host.visible {
                calendar.host.sync_material(&self.cfg);
                calendar.render(&self.engine, &self.cfg);
                let _ = calendar.host.try_present_and_show(false, false);
            }
        }
        if self.start_menu.host.visible {
            self.start_menu.host.sync_material(&self.cfg);
            let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
            self.start_menu.render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned);
            self.start_menu.present_after_render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, false, false);
        }
        if let Some(launcher) = self.launcher.as_mut().filter(|p| p.host.visible) {
            launcher.host.sync_material(&self.cfg);
            let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
            launcher.render(&self.engine, &self.cfg, &idx);
            launcher.present_after_render(&self.engine, &self.cfg, &idx, false, false);
        }
        if let Some(notifications) = self.notifications.as_mut().filter(|p| p.host.visible) {
            notifications.host.sync_material(&self.cfg);
            let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
            notifications.redraw_if_visible(&self.engine, &self.cfg, &sys, &idx);
        }
        if let Some(monitor_panel) = self.monitor_panel.as_mut().filter(|p| p.host.visible) {
            monitor_panel.host.sync_material(&self.cfg);
            monitor_panel.redraw_if_visible(&self.engine, &self.cfg, &sys);
        }
        if self.ime_switcher.host.visible {
            self.ime_switcher.host.sync_material(&self.cfg);
            self.ime_switcher.render(&self.engine, &self.cfg);
            let _ = self.ime_switcher.host.try_present_and_show(false, false);
        }
        if let Some(settings) = self.settings_win.as_mut().filter(|p| p.visible && !p.is_minimized()) {
            settings.sync_theme(&self.cfg);
            settings.render_and_present(&self.engine, &self.cfg);
        }
    }

    fn process_bar_commands(&mut self) {
        for cmd in self.taskbar.drain_commands() {
            match cmd {
                BarCommand::ToggleStart(pt) => self.toggle_start(pt),
                BarCommand::ToggleSearch(pt) => self.toggle_launcher(Some(pt)),
                BarCommand::OpenTaskView(mon) => self.toggle_task_view(mon),
                BarCommand::ToggleQuickSettings(pt) => self.toggle_qs(pt),
                BarCommand::ToggleMonitorPanel(pt) => self.toggle_monitor_panel(pt),
                BarCommand::ToggleCalendar(pt) => self.toggle_cal(pt),
                BarCommand::ToggleNotifications(pt) => self.toggle_notif(pt),
                BarCommand::OpenSettingsWindow => self.open_current_settings_window(),
                BarCommand::ToggleBarStyle => {
                    let next_style = if self.persisted_cfg.bar_style == BarStyle::FloatingDock {
                        BarStyle::Windows11
                    } else {
                        BarStyle::FloatingDock
                    };
                    if self.commit_persisted_field(|c| c.bar_style = next_style) {
                        let eff_cfg = self.effective_taskbar_cfg();
                        self.taskbar.update_config(&eff_cfg);
                    }
                }
                BarCommand::RestoreNativeAndExit => {
                    self.request_restore_and_exit();
                }
                BarCommand::VolumeDelta(d) => {
                    let cur = self.hub.snapshot_arc().master_volume;
                    self.hub.send(ServiceCmd::SetMasterVolume((cur + d).clamp(0.0, 1.0)));
                }
                BarCommand::ToggleMute => self.hub.send(ServiceCmd::ToggleMute),
                BarCommand::AppOrderChanged(movement) => {
                    if !self.commit_persisted_field(|cfg| cfg.app_order_moves.push(movement.clone())) {
                        self.update_taskbar_config();
                    }
                }
                BarCommand::ToggleTrayPin(key) => {
                    let promote = !self.persisted_cfg.pinned_tray_apps.contains(&key);
                    let key_for_reg = key.clone();
                    self.commit_tray_mutation(
                        vec![key.clone()],
                        move |c| {
                            if promote {
                                c.hidden_tray_apps.retain(|k| k != &key);
                                if !c.pinned_tray_apps.contains(&key) {
                                    c.pinned_tray_apps.push(key.clone());
                                }
                            } else {
                                c.pinned_tray_apps.retain(|k| k != &key);
                                if !c.hidden_tray_apps.contains(&key) {
                                    c.hidden_tray_apps.push(key.clone());
                                }
                            }
                        },
                        move |tb| tb.write_native_tray_promotion_for_id(&key_for_reg, promote),
                    );
                }
                BarCommand::PromoteTrayIconAt { id, tray_order } => {
                    let id_for_reg = id.clone();
                    let order_for_reg = tray_order.clone();
                    let mut reg_ids = tray_order.clone();
                    if !reg_ids.contains(&id) {
                        reg_ids.push(id.clone());
                    }
                    self.commit_tray_mutation(
                        reg_ids,
                        move |c| {
                            c.hidden_tray_apps.retain(|k| k != &id);
                            if !c.pinned_tray_apps.contains(&id) {
                                c.pinned_tray_apps.push(id.clone());
                            }
                            c.tray_order = tray_order;
                        },
                        move |tb| {
                            tb.write_native_tray_promotion_for_id(&id_for_reg, true)
                                .combine(tb.write_native_tray_order_for_ids(&order_for_reg))
                        },
                    );
                }
                BarCommand::DemoteTrayIcon(id) => {
                    let id_for_reg = id.clone();
                    self.commit_tray_mutation(
                        vec![id.clone()],
                        move |c| {
                            c.pinned_tray_apps.retain(|k| k != &id);
                            if !c.hidden_tray_apps.contains(&id) {
                                c.hidden_tray_apps.push(id.clone());
                            }
                        },
                        move |tb| tb.write_native_tray_promotion_for_id(&id_for_reg, false),
                    );
                }
                BarCommand::DemoteTrayIconWithOrder { id, tray_order } => {
                    let id_for_reg = id.clone();
                    let order_for_reg = tray_order.clone();
                    let mut reg_ids = tray_order.clone();
                    if !reg_ids.contains(&id) {
                        reg_ids.push(id.clone());
                    }
                    self.commit_tray_mutation(
                        reg_ids,
                        move |c| {
                            c.pinned_tray_apps.retain(|k| k != &id);
                            if !c.hidden_tray_apps.contains(&id) {
                                c.hidden_tray_apps.push(id.clone());
                            }
                            c.tray_order = tray_order;
                        },
                        move |tb| {
                            tb.write_native_tray_promotion_for_id(&id_for_reg, false)
                                .combine(tb.write_native_tray_order_for_ids(&order_for_reg))
                        },
                    );
                }
                BarCommand::TrayOrderChanged(order) => {
                    let order_for_reg = order.clone();
                    self.commit_tray_mutation(
                        order.clone(),
                        move |c| c.tray_order = order,
                        move |tb| tb.write_native_tray_order_for_ids(&order_for_reg),
                    );
                }
                BarCommand::OverflowDragHighlight(active) => {
                    self.taskbar.set_overflow_drag_highlight(active);
                }
                BarCommand::CloseOtherFlyouts => {
                    self.hide_other_flyouts_keep_overflow();
                }
                BarCommand::CloseAllFlyouts => {
                    self.hide_all_flyouts_except(0);
                    self.sync_open_flyouts_to_taskbar();
                }
                BarCommand::ActivateTaskbarEntry {
                    entry,
                    icon_screen_rect,
                    shift,
                    ctrl,
                    run_as_admin,
                    previous,
                    bar_slot,
                    thumb_was_open,
                } => {
                    self.taskbar.activate_taskbar_entry(
                        &entry,
                        icon_screen_rect,
                        shift,
                        ctrl,
                        run_as_admin,
                        previous,
                        bar_slot,
                        thumb_was_open,
                    );
                }
                BarCommand::RefitMaximizedWorkarea => {
                    if self.effective_hide_native() && self.taskbar.is_native_taken_over() {
                        if self.cfg.bar_style == BarStyle::FloatingDock || self.cfg.is_auto_hide_active() {
                            crate::native::ensure_workarea_released_and_refit();
                        } else {
                            crate::native::refit_maximized_windows();
                        }
                    }
                }
                BarCommand::OpenTaskManager => {
                    shell_open("taskmgr.exe", None);
                }
                BarCommand::ClockSecondTick => {
                    if let Some(calendar) = &mut self.calendar {
                        calendar.tick_clock(&self.engine, &self.cfg);
                    }
                    if let Some(settings) = self.settings_win.as_mut().filter(|settings| settings.visible && !settings.is_minimized()) {
                        let refresh = match settings.active_tab() {
                            SettingsTab::Tray if !settings.viewing_components() => {
                                settings.set_taskbar_drawing_status(self.taskbar.native_drawing_status())
                            }
                            SettingsTab::Clock => self.cfg.show_clock_seconds || self.cfg.calendar_show_analog_clock,
                            _ => false,
                        };
                        if refresh {
                            settings.render_and_present(&self.engine, &self.cfg);
                        }
                    }
                    self.maybe_trim_shared_app_icons(false);
                }
                BarCommand::ShowContextMenu(req) => {
                    self.hide_all_flyouts_except(TAG_CTX);
                    self.show_context_menu(req);
                }
                BarCommand::RunTsfRightClick(req) => {
                    PENDING_MODAL_ACTIONS.with(|q| q.borrow_mut().push_back(PendingModalAction::TsfRightClick(req)));
                }
                BarCommand::ThemeChanged => {
                    native::refresh_system_dark_mode();
                    if let Some(settings) = &mut self.settings_win {
                        settings.invalidate_wallpaper_cache();
                    }
                    self.taskbar.invalidate_wallpaper_cache();
                    self.update_taskbar_config();
                    self.taskbar.refresh_popups_theme();
                    self.redraw_visible_flyouts_and_settings();
                }
                BarCommand::DwmCompositionChanged => {
                    self.sync_engine_after_taskbar_rebuild();
                    self.taskbar.refresh_remote_compat_now();
                    self.invalidate_flyout_backdrops();
                    self.taskbar.refresh_popups_theme();
                    self.redraw_visible_flyouts_and_settings();
                }
                BarCommand::SyncSelfTray => {
                    self.re_register_self_tray();
                }
                BarCommand::ExplorerRestarted => {
                    self.re_register_self_tray();
                    sync_global_hotkey_hook(self.taskbar.main_hwnd, &self.effective_hotkeys());
                    self.taskbar.sync_ime_watcher_flags();
                    self.update_taskbar_config();
                }
                BarCommand::DisplayTopologyChanged => self.sync_display_layout(),
                BarCommand::SystemResumed => {
                    self.sync_display_layout();
                    self.taskbar.refresh_remote_compat_now();
                    let prev_dark = self.cfg.is_dark();
                    native::refresh_system_dark_mode();
                    if let Some(settings) = &mut self.settings_win {
                        settings.invalidate_wallpaper_cache();
                    }
                    if self.cfg.is_dark() != prev_dark {
                        self.update_taskbar_config();
                    }
                    self.taskbar.refresh_popups_theme();
                    self.context_menu.refresh_theme_if_visible(&self.engine, &self.cfg);
                    let sys = self.hub.snapshot_arc();
                    self.qs.redraw_if_visible(&self.engine, &self.cfg, &sys);
                    if let Some(calendar) = &mut self.calendar {
                        calendar.tick_clock(&self.engine, &self.cfg);
                    }
                    if let Some(settings) = self.settings_win.as_mut().filter(|p| p.visible && !p.is_minimized()) {
                        settings.sync_theme(&self.cfg);
                        settings.render_and_present(&self.engine, &self.cfg);
                    }
                }
                BarCommand::FullscreenHookStateChanged(_) => {
                    let _ = set_win_key_wake_enabled(self.wants_win_key_wake());
                    sync_global_hotkey_hook(self.taskbar.main_hwnd, &self.effective_hotkeys());
                    self.taskbar.sync_ime_watcher_flags();
                }
                BarCommand::ImWindowFlashed {
                    hwnd,
                    exe_name,
                    title,
                } => {
                    if self.cfg.notif_takeover_enabled
                        && self.cfg.notif_takeover_im_flash
                        && !self.cfg.dnd_enabled
                    {
                        let lang = Lang::resolve(self.cfg.language);
                        let app_name = match exe_name.as_str() {
                            "wechat.exe" | "weixin.exe" => {
                                if lang == Lang::ZhCn { "微信" } else { "WeChat" }
                            }
                            "wxwork.exe" => {
                                if lang == Lang::ZhCn { "企业微信" } else { "WeCom" }
                            }
                            "feishu.exe" | "lark.exe" => {
                                if lang == Lang::ZhCn { "飞书" } else { "Lark" }
                            }
                            "dingtalk.exe" => {
                                if lang == Lang::ZhCn { "钉钉" } else { "DingTalk" }
                            }
                            "qq.exe" => "QQ",
                            _ => exe_name.as_str(),
                        }
                        .to_string();
                        let card_title = if title.trim().is_empty() {
                            app_name.clone()
                        } else {
                            title
                        };
                        let item = services::NotificationItem {
                            id: 0,
                            raw_app_id: exe_name,
                            app_name,
                            title: card_title,
                            body: if lang == Lang::ZhCn {
                                "收到一条新消息".to_string()
                            } else {
                                "New message received".to_string()
                            },
                            ..Default::default()
                        };
                        let cfg = self.cfg.clone();
                        let pushed = match self.taskbar.resolve_banner_delivery(
                            cfg.notif_banner_screen,
                            cfg.notif_banner_fullscreen,
                        ) {
                            BannerTargetPlan::Show {
                                monitor: target_mon,
                                is_fullscreen: target_fs,
                                ..
                            } => {
                                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                                let engine = Arc::clone(&self.engine);
                                self.ensure_notif_banner().is_some_and(|banner| {
                                    banner.push_notification(
                                        item,
                                        Some(hwnd),
                                        &cfg,
                                        &target_mon,
                                        target_fs,
                                        &idx,
                                        &engine,
                                    )
                                })
                            }
                            BannerTargetPlan::Suppress => false,
                        };
                        if pushed {
                            self.wake_main_loop_if_animating();
                        }
                    }
                }
            }
        }
        self.process_notif_banner_actions();
        self.sync_telemetry_sampling();
    }
}

fn run_self_test() -> i32 {
    println!(
        "=== Batten v{} Self-Test (GPU DirectComposition & Live Hardware Probe) ===",
        env!("CARGO_PKG_VERSION")
    );
    native::refresh_system_dark_mode();
    let cfg = Config::load();
    let lang = Lang::resolve(cfg.language);
    println!(
        "1. Config & Hotkeys: lang={}, style={:?}, edge={:?}, theme={:?}, material={:?}, active_hotkeys={}",
        lang.code(),
        cfg.bar_style,
        cfg.bar_edge,
        cfg.theme_mode,
        cfg.material,
        cfg.hotkeys.any_active()
    );

    let engine = RenderEngine::new();
    println!("2. GPU Direct3D11 + Direct2D + DirectComposition init: ok={}", engine.is_ok());
    let Ok(eng_val) = engine else {
        eprintln!("2. GPU Direct3D11 + Direct2D + DirectComposition init FAILED");
        return 1;
    };
    let eng_arc = std::sync::Arc::new(eng_val);
    let eng: &RenderEngine = &eng_arc;

    let monitors = enumerate_monitors();
    println!("3. Monitors detected: {}", monitors.len());
    let physical_displays = native::displays::monitor_device_paths();
    let identified = monitors.iter().filter(|m| physical_displays.contains_key(&m.device_name.to_lowercase())).count();
    println!("3b. Display sources with physical identifiers for layout presets: {identified}/{}", monitors.len());
    for (i, m) in monitors.iter().enumerate() {
        println!(
            "   - [{}] {} {}x{} @ {}Hz dpi={} primary={}",
            i, m.device_name, m.width_px(), m.height_px(), m.refresh_hz, m.dpi, m.is_primary
        );
    }

    let pinned = taskbar::scan_pinned_apps(&cfg.pinned_order);
    let live = taskbar::enumerate_live_windows(&HashSet::new());
    let promoted = load_native_promoted_exes();
    println!(
        "4. Taskbar & Tray: pinned_apps={}, visible_windows={}, native_promoted_tray_exes={}",
        pinned.len(),
        live.len(),
        promoted.len()
    );
    println!(
        "4b. Windows-hosted taskbar drawings: {}",
        taskbar::plugins::native_attached_drawings().len(),
    );
    if let Some(primary) = monitors.iter().find(|mon| mon.is_primary) {
        let native_order = taskbar::native_order::read();
        let mut ordered = taskbar::build_taskbar_entries(
            &pinned, &live, primary.handle, true, cfg.window_scope, &[], &cfg.taskbar_order,
        );
        let matched = native_order.apply(&mut ordered);
        println!("4c. Windows app order: buttons={}, matched={matched}", native_order.len());
        if cfg!(debug_assertions) {
            let keys: Vec<_> = ordered.iter().map(|entry| entry.key.as_str()).collect();
            println!("   - {keys:?}");
        }
    }
    for p in &promoted {
        println!("   - promoted tray exe: {}", p);
    }

    let ime = query_ime_status();
    println!(
        "5. IME Language Bar: profile='{}', zh_mode={}, icon='{}'",
        ime.profile_name, ime.is_chinese_mode, ime.icon_file
    );

    let apps = scan_start_menu_apps();
    println!("6. Start Menu apps indexed (with Pinyin initials): {}", apps.len());

    services::notifications::set_history_limit(Config::load().notif_history_limit);
    let mut hub = ServiceHub::start(None, true);
    hub.wait_initial_ready(std::time::Duration::from_secs(6));
    let sys = hub.snapshot();
    println!(
        "7. Audio: available={}, master_vol={:.0}%, muted={}, outputs={}, inputs={}, app_sessions={}",
        sys.audio_available,
        sys.master_volume * 100.0,
        sys.master_muted,
        sys.audio_outputs.len(),
        sys.audio_inputs.len(),
        sys.app_sessions.len()
    );
    for ep in sys.audio_outputs.iter().take(6) {
        println!("   - out [default={}]: {}", ep.is_default, ep.name);
    }
    for sess in sys.app_sessions.iter().take(8) {
        println!(
            "   - app session: '{}' | active={} | vol={:.0}% | muted={} | default={} | dev='{}'",
            sess.name,
            sess.is_active,
            sess.volume * 100.0,
            sess.muted,
            sess.is_default_device,
            sess.device_name
        );
    }
    println!("8. Bluetooth: available={}, enabled={}, paired={}", sys.bt_available, sys.bt_enabled, sys.bt_devices.len());
    for d in sys.bt_devices.iter().take(5) {
        println!(
            "   - {} | connected={} | audio={} | audio_connected={} | music={} | voice={} | battery={:?}",
            d.name, d.connected, d.is_audio, d.audio_connected, d.has_music, d.has_voice, d.battery
        );
    }
    println!(
        "9. Wi-Fi: available={}, enabled={}, ssid='{}', nearby={}, saved_profiles={}",
        sys.wifi_available,
        sys.wifi_enabled,
        sys.wifi_ssid,
        sys.wifi_networks.len(),
        sys.wifi_saved_profiles.len()
    );
    for p in sys.wifi_saved_profiles.iter().take(5) {
        println!("   - saved wifi: '{}' | in_range={} | connected={}", p.name, p.in_range, p.connected);
    }
    println!("10. Brightness Displays ({}):", sys.displays.len());
    for d in &sys.displays {
        println!("   - {} | primary={} | supported={} | {}%", d.label, d.is_primary, d.supported, d.current);
    }
    println!("11. Notifications cached={}", sys.notifications.len());

    let mut test_settings = SettingsWindow::new(eng, 99, on_settings_event).expect("Settings UI init");
    let sample_apps = vec![
        ("explorer.exe".to_string(), "C:\\Windows\\explorer.exe".to_string(), 0isize),
    ];
    test_settings.set_preview_apps(sample_apps);
    test_settings.set_taskbar_drawings(1, 0);
    if !test_settings.self_test_render_all_tabs(eng, &cfg) {
        eprintln!("12. Settings UI render FAILED");
        hub.shutdown();
        return 1;
    }
    println!("12. Settings UI render (all 17 Fluent tabs): ok=true");

    let mon0 = monitors
        .first()
        .cloned()
        .unwrap_or_else(|| AppRuntime::monitor_for_point(POINT { x: 0, y: 0 }));
    let mut test_menu =
        ModernContextMenu::new(eng, TAG_CTX, TAG_CTX_SUB, on_popup_event).expect("Context menu init");
    if !test_menu.self_test_exercise(eng, &cfg, &mon0) {
        eprintln!("13. Context menu & re-entrancy safety FAILED");
        hub.shutdown();
        return 1;
    }
    if !test_menu.self_test_stage_hidden(eng, &cfg, &mon0)
        || unsafe { IsWindowVisible(test_menu.host.hwnd).as_bool() }
    {
        test_menu.self_test_finish_hidden();
        eprintln!("13. Context menu hidden stage FAILED");
        hub.shutdown();
        return 1;
    }
    DEFERRED_EVENTS.with(|q| q.borrow_mut().clear());
    RUNTIME.with(|cell| {
        let _guard = cell.borrow_mut();
        unsafe {
            let _ = SendMessageW(
                test_menu.host.hwnd,
                WM_KEYDOWN,
                WPARAM(VK_DOWN.0 as usize),
                LPARAM(0),
            );
        }
    });
    let popped = DEFERRED_EVENTS.with(|q| {
        let mut q = q.borrow_mut();
        let ev = q.pop_front();
        let empty = q.is_empty();
        (ev, empty)
    });
    let reentrant_ok = match popped {
        (Some(DeferredUiEvent::Popup(TAG_CTX, PopupEvent::KeyDown(vk))), true)
            if vk == VK_DOWN.0 =>
        {
            let _ = test_menu.handle_event(PopupEvent::KeyDown(vk), eng, &cfg);
            let still_hidden = !unsafe { IsWindowVisible(test_menu.host.hwnd).as_bool() };
            let eff = test_menu.handle_event(PopupEvent::KeyDown(VK_RETURN.0), eng, &cfg);
            let exec_ok = matches!(
                eff,
                ContextMenuSideEffect::Execute(ContextMenuAction::OpenFluentSettings(
                    SettingsTab::Material
                ))
            );
            still_hidden && exec_ok
        }
        _ => false,
    };
    test_menu.self_test_finish_hidden();
    if !reentrant_ok {
        eprintln!("13. Deferred UI re-entrancy queue FAILED");
        hub.shutdown();
        return 1;
    }
    println!("13. Context menu & re-entrancy safety: ok=true");

    {
        let mut test_notif =
            NotificationFlyout::new(eng, TAG_NOTIF, on_popup_event).expect("Notif self-test init");
        let mut sim_sys = services::SystemState::default();
        sim_sys.notifications.push(services::NotificationItem {
            id: 9001,
            raw_app_id: "Batten.SelfTest".into(),
            app_name: "Batten SelfTest".into(),
            title: "Simulated Alert".into(),
            body: "Verifying notification layout and render path.".into(),
            arrival_time: 1_700_000_000,
            ..Default::default()
        });
        if !test_notif.self_test_render_simulated(eng, &cfg, &sim_sys, &mon0) {
            eprintln!("13b. Notification flyout simulated render FAILED");
            hub.shutdown();
            return 1;
        }
        println!(
            "13b. Notification flyout (simulated snapshot): count={} ok=true",
            sim_sys.notifications.len()
        );
    }

    {
        let mut test_ime_sw = ImeSwitcherFlyout::new(eng, TAG_IME_SWITCHER, on_popup_event)
            .expect("ImeSwitcher self-test init");
        if !test_ime_sw.self_test_render(eng, &cfg, &mon0) {
            eprintln!("13c. ImeSwitcher flyout render FAILED");
            hub.shutdown();
            return 1;
        }
        println!("13c. ImeSwitcher flyout (Win+Space): ok=true");
    }

    {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_POPUP,
        };
        let cls = to_wide("STATIC");
        let ttl = to_wide("BattenSelfTestRoundedBackdrop");
        let hinst = unsafe { GetModuleHandleW(windows::core::PCWSTR::null()).unwrap_or_default() };
        let tmp_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows::core::PCWSTR(cls.as_ptr()),
                windows::core::PCWSTR(ttl.as_ptr()),
                WS_POPUP,
                -32000,
                -32000,
                600,
                56,
                None,
                None,
                hinst,
                None,
            )
        };
        match tmp_hwnd {
            Ok(h) => {
                let rb_res = crate::render::RoundedBackdropHost::new_checked(h, 600.0, 56.0, 20.0, 15.0);
                match rb_res {
                    Ok(mut rb) => {
                        let upd_res = rb
                            .update(640.0, 56.0, 22.0)
                            .map_err(|e| format!("update: {e}"))
                            .and_then(|_| rb.update_effect(640.0, 56.0, 22.0, 0.0, 1.19, 0.08))
                            .and_then(|_| rb.update_effect(640.0, 56.0, 24.0, 14.0, 1.08, 1.0))
                            .and_then(|_| rb.update_effect(640.0, 56.0, 20.0, 5.2, 1.19, 0.55));
                        drop(rb);
                        unsafe {
                            let _ = DestroyWindow(h);
                        }
                        if let Err(err) = upd_res {
                            eprintln!("14. RoundedBackdropHost update FAILED: {err}");
                            hub.shutdown();
                            return 1;
                        }
                        println!("14. RoundedBackdropHost (WinRT Composition blur clip): ok=true");
                    }
                    Err(err) => {
                        unsafe {
                            let _ = DestroyWindow(h);
                        }
                        eprintln!("14. RoundedBackdropHost FAILED: {err}");
                        hub.shutdown();
                        return 1;
                    }
                }
            }
            Err(err) => {
                eprintln!("14. RoundedBackdropHost temp window FAILED: {err}");
                hub.shutdown();
                return 1;
            }
        }
    }

    if !crate::taskbar::win_anim::WindowAnimator::self_test_render_styles(&eng_arc) {
        eprintln!("15. WindowAnimator GPU render FAILED");
        hub.shutdown();
        return 1;
    }
    println!("15. WindowAnimator GPU render (Genie/Suck trapezoid + Scale bicubic): ok=true");

    hub.shutdown();
    println!("=== Self-Test PASSED ===");
    0
}

fn should_sleep_after_dwm_flush(
    dwm_ok: bool,
    flush_elapsed: Duration,
    frame_elapsed: Option<Duration>,
    frame_interval: Duration,
    consecutive_fast: &mut u32,
) -> bool {
    if !dwm_ok {
        *consecutive_fast = 0;
        return true;
    }
    if flush_elapsed < Duration::from_micros(500)
        && frame_elapsed.is_some_and(|elapsed| elapsed < frame_interval / 2)
    {
        *consecutive_fast = consecutive_fast.saturating_add(1);
        return *consecutive_fast >= 3;
    }
    *consecutive_fast = 0;
    false
}

fn is_batten_exe_basename(name: &str) -> bool {
    let base = name.trim();
    base.eq_ignore_ascii_case("batten.exe") || base.eq_ignore_ascii_case("fluentbar.exe")
}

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

#[cfg(test)]
mod core_wiring_tests {
    use super::*;

    #[test]
    fn deferred_events_coalesce_per_source_and_evict_coalescible_first() {
        let mut q = VecDeque::new();
        push_deferred_event(&mut q, DeferredUiEvent::Popup(1, PopupEvent::Move(1.0, 1.0)));
        push_deferred_event(&mut q, DeferredUiEvent::Popup(2, PopupEvent::Move(2.0, 2.0)));
        push_deferred_event(&mut q, DeferredUiEvent::Popup(1, PopupEvent::Move(3.0, 3.0)));
        for text in ["before", "after"] {
            push_deferred_event(&mut q, DeferredUiEvent::Popup(1, PopupEvent::SearchChanged(text.into())));
            push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::Paint));
            push_deferred_event(&mut q, DeferredUiEvent::Popup(1, PopupEvent::RefreshTick));
            push_deferred_event(&mut q, DeferredUiEvent::Popup(2, PopupEvent::RefreshTick));
        }
        push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::Moved(10, 20)));
        push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::Moved(20, 30)));
        assert_eq!(q.len(), 7);
        assert!(matches!(q[0], DeferredUiEvent::Popup(1, PopupEvent::Move(3.0, 3.0))));
        assert!(matches!(q[1], DeferredUiEvent::Popup(2, PopupEvent::Move(2.0, 2.0))));
        assert!(matches!(&q[2], DeferredUiEvent::Popup(1, PopupEvent::SearchChanged(text)) if text == "after"));
        assert!(matches!(q[6], DeferredUiEvent::Settings(SettingsEv::Moved(20, 30))));
        for i in 0..MAX_DEFERRED_EVENTS {
            push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::ActivateHit(i)));
        }
        assert_eq!(q.len(), MAX_DEFERRED_EVENTS);
        assert!(matches!(q[0], DeferredUiEvent::Settings(SettingsEv::ActivateHit(0))));
        push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::Close));
        assert_eq!(q.len(), MAX_DEFERRED_EVENTS);
        assert!(matches!(q[0], DeferredUiEvent::Settings(SettingsEv::ActivateHit(1))));
    }

    #[test]
    fn single_fast_dwm_flush_does_not_sleep_at_common_refresh_rates() {
        for hz in [60.0, 240.0, 360.0] {
            let interval = Duration::from_secs_f64(1.0 / hz);
            let mut streak = 0;
            assert!(!should_sleep_after_dwm_flush(true, Duration::from_micros(100), None, interval, &mut streak));
            assert!(!should_sleep_after_dwm_flush(true, Duration::from_micros(100), Some(interval / 4), interval, &mut streak));
            assert_eq!(streak, 1);
            assert!(!should_sleep_after_dwm_flush(true, Duration::from_micros(100), Some(interval), interval, &mut streak));
            assert_eq!(streak, 0);
        }
    }

    #[test]
    fn repeated_broken_dwm_flush_and_dwm_error_use_fallback() {
        let interval = Duration::from_secs_f64(1.0 / 240.0);
        let fast = Duration::from_micros(250);
        let mut streak = 0;
        for attempt in 1..=3 {
            assert_eq!(should_sleep_after_dwm_flush(true, fast, Some(interval / 4), interval, &mut streak), attempt == 3);
        }
        assert!(should_sleep_after_dwm_flush(false, fast, Some(interval), interval, &mut streak));
        assert_eq!(streak, 0);
    }

    #[test]
    fn batten_exe_basename_matches_case_insensitively() {
        assert!(is_batten_exe_basename("Batten.exe"));
        assert!(is_batten_exe_basename("batten.exe"));
        assert!(is_batten_exe_basename("  FluentBar.exe "));
        assert!(!is_batten_exe_basename("explorer.exe"));
        assert!(!is_batten_exe_basename("BattenSetup.exe"));
    }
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
                if !app.taskbar.commit_native_takeover(true) {
                    app.cfg.hide_native_taskbar = false;
                    app.last_applied_cfg.hide_native_taskbar = false;
                } else {
                    app.sync_watchdog();
                    if app.cfg.bar_style == BarStyle::FloatingDock || app.cfg.is_auto_hide_active() {
                        app.taskbar.schedule_workarea_release_refit();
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
            } else if force_settings || (!is_autostart && !app.taskbar.bars_active()) {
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
                    if should_sleep_after_dwm_flush(
                        dwm_ok, flush_started.elapsed(), frame_elapsed, frame_interval, &mut consecutive_fast_dwm_flush,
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
    if emergency_exit {
        restore_native_taskbar_now();
    } else if !clean_handoff_restart {
        restore_native_taskbar_if_taken_over();
    }
    RUNTIME.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(app) = guard.as_mut() {
                app.disarm_watchdog_for_clean_exit();
                app.hub.shutdown();
                if !clean_handoff_restart && app.taskbar.is_native_taken_over() {
                    let _ = app.taskbar.commit_native_takeover(false);
                }
                if let Some(mut st) = app.self_tray.take() {
                    st.remove();
                }
            }
        }
        *cell.borrow_mut() = None;
    });
    if emergency_exit {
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
