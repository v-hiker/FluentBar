use super::*;

mod actions;
mod config_diff;
mod flyout_ops;
mod self_test;
#[cfg(test)]
mod tests;

pub(crate) use config_diff::*;
pub(crate) use self_test::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskbarSession {
    Preview,
    Replacement,
}

impl TaskbarSession {
    pub(super) fn from_args(args: &[String]) -> Self {
        if args.iter().any(|arg| arg == "--keep-native") {
            Self::Preview
        } else {
            Self::Replacement
        }
    }

    pub(super) fn restart_flags(self) -> &'static str {
        match self {
            Self::Preview => "--no-elevate-sync --keep-native",
            Self::Replacement => "--no-elevate-sync --replace-native",
        }
    }
}

pub(super) fn should_handoff_focus_to_bar(
    fg: HWND,
    matches_popup: bool,
    allow_external: bool,
    is_bar_chrome: impl FnOnce(HWND) -> bool,
) -> bool {
    fg.0.is_null() || matches_popup || (allow_external && !is_bar_chrome(fg))
}

pub(super) struct AppRuntime {
    pub(super) display_topology: Option<String>,
    pub(super) cfg: Config,
    pub(super) persisted_cfg: Config,
    pub(super) last_applied_cfg: Config,
    pub(super) session: TaskbarSession,
    pub(super) engine: Arc<RenderEngine>,
    pub(super) hub: ServiceHub,
    pub(super) last_sys: Arc<SystemState>,
    pub(super) last_icon_trim_check: Instant,
    pub(super) telemetry_active: bool,
    pub(super) telemetry_demand: services::telemetry::TelemetryDemand,
    pub(super) index: Arc<Mutex<IndexStore>>,
    pub(super) taskbar: Box<TaskbarManager>,
    pub(super) self_tray: Option<AppTrayIcon>,
    pub(super) qs: QuickSettingsFlyout,
    pub(super) calendar: Option<CalendarFlyout>,
    pub(super) notifications: Option<NotificationFlyout>,
    pub(super) notif_banner: Option<Box<NotificationBannerHost>>,
    pub(super) seen_banner_notif_ids: HashSet<i64>,
    pub(super) banner_seeded: bool,
    pub(super) start_menu: StartMenuFlyout,
    pub(super) launcher: Option<LauncherFlyout>,
    pub(super) task_view: Option<Box<TaskViewFlyout>>,
    pub(super) context_menu: ModernContextMenu,
    pub(super) ime_switcher: ImeSwitcherFlyout,
    pub(super) monitor_panel: Option<MonitorPanelFlyout>,
    pub(super) active_tsf_menu_btn: Option<TsfLangBarButton>,
    pub(super) last_qs_open_sent: bool,
    pub(super) settings_win: Option<SettingsWindow>,
    pub(super) settings_live_preview: Option<SettingsLivePreview>,
    pub(super) watchdog_handle: Option<native::watchdog::WatchdogHandle>,
    pub(super) shutting_down_for_restart: bool,
    pub(super) expected_user_exit: bool,
}

impl AppRuntime {
    pub(super) fn ensure_calendar(&mut self) -> Option<&mut CalendarFlyout> {
        if self.calendar.is_none() {
            let mut flyout = CalendarFlyout::new(&self.engine, TAG_CAL, on_popup_event)
                .map_err(|err| eprintln!("[Batten] Could not create CalendarFlyout: {err}"))
                .ok()?;
            flyout.host.set_vsync_driven(true);
            self.calendar = Some(flyout);
        }
        self.calendar.as_mut()
    }

    pub(super) fn ensure_notifications(&mut self) -> Option<&mut NotificationFlyout> {
        if self.notifications.is_none() {
            let mut flyout = NotificationFlyout::new(&self.engine, TAG_NOTIF, on_popup_event)
                .map_err(|err| eprintln!("[Batten] Could not create NotificationFlyout: {err}"))
                .ok()?;
            flyout.host.set_vsync_driven(true);
            self.notifications = Some(flyout);
        }
        self.notifications.as_mut()
    }

    pub(super) fn ensure_notif_banner(&mut self) -> Option<&mut Box<NotificationBannerHost>> {
        if self.notif_banner.is_none() {
            let host = NotificationBannerHost::new(&self.engine, &self.cfg)
                .map_err(|err| eprintln!("[Batten] Could not create NotificationBannerHost: {err}"))
                .ok()?;
            self.notif_banner = Some(host);
        }
        self.notif_banner.as_mut()
    }

    pub(super) fn seed_banner_notifications(&mut self, sys: &SystemState) {
        for item in &sys.notifications {
            if item.id != 0 {
                self.seen_banner_notif_ids.insert(item.id);
            }
        }
        self.banner_seeded = true;
    }

    pub(super) fn handle_new_notifications_for_banner(&mut self, sys: &SystemState) {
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


    pub(super) fn ensure_launcher(&mut self) -> Option<&mut LauncherFlyout> {
        if self.launcher.is_none() {
            let mut flyout = LauncherFlyout::new(&self.engine, TAG_LAUNCH, on_popup_event)
                .map_err(|err| eprintln!("[Batten] Could not create LauncherFlyout: {err}"))
                .ok()?;
            flyout.host.set_vsync_driven(true);
            self.launcher = Some(flyout);
        }
        self.launcher.as_mut()
    }

    pub(super) fn ensure_monitor_panel(&mut self) -> Option<&mut MonitorPanelFlyout> {
        if self.monitor_panel.is_none() {
            let mut flyout = MonitorPanelFlyout::new(&self.engine, TAG_MON_PANEL, on_popup_event)
                .map_err(|err| eprintln!("[Batten] Could not create MonitorPanelFlyout: {err}"))
                .ok()?;
            flyout.host.set_vsync_driven(true);
            self.monitor_panel = Some(flyout);
        }
        self.monitor_panel.as_mut()
    }

    pub(super) fn ensure_settings_win(&mut self) -> Option<&mut SettingsWindow> {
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

    pub(super) fn ensure_task_view(&mut self) -> Option<&mut Box<TaskViewFlyout>> {
        if self.task_view.is_none() {
            // The window procedure retains the flyout's address while its panes exist.
            let mut flyout = Box::new(TaskViewFlyout::new(Arc::clone(&self.engine), self.taskbar.main_hwnd)?);
            flyout.set_allowed_menu_hwnd(self.context_menu.host.hwnd);
            flyout.set_vsync_driven(true);
            self.task_view = Some(flyout);
        }
        self.task_view.as_mut()
    }

    pub(super) fn is_any_animating(&self) -> bool {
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

    pub(super) fn tick_all_vsync(&mut self) -> bool {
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

    pub(super) fn wake_main_loop_if_animating(&self) {
        if self.is_any_animating() && !self.taskbar.main_hwnd.0.is_null() {
            unsafe { let _ = PostMessageW(self.taskbar.main_hwnd, WM_NULL, WPARAM(0), LPARAM(0)); }
        }
    }

    pub(super) fn maybe_trim_shared_app_icons(&mut self, force: bool) {
        if force || self.last_icon_trim_check.elapsed() >= Duration::from_secs(30) {
            self.last_icon_trim_check = Instant::now();
            let search_visible = self.start_menu.host.visible
                || self.launcher.as_ref().is_some_and(|p| p.host.visible);
            let _ = flyouts::trim_shared_app_icons_if_idle(Duration::from_secs(60), search_visible);
        }
    }

    pub(super) fn invalidate_flyout_backdrops(&mut self) {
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

    pub(super) fn sync_engine_after_taskbar_rebuild(&mut self) {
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

    pub(super) fn settings_tab(&self) -> SettingsTab {
        self.settings_win.as_ref().map_or(SettingsTab::Material, SettingsWindow::active_tab)
    }

    pub(super) fn open_current_settings_window(&mut self) {
        self.open_settings_window(self.settings_tab());
    }

    pub(super) fn apply_layout(&mut self, layout: &profiles::Layout) -> bool {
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

    pub(super) fn sync_display_layout(&mut self) {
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

    pub(super) fn effective_hide_native(&self) -> bool {
        self.session == TaskbarSession::Replacement && self.cfg.hide_native_taskbar
    }

    pub(super) fn effective_hotkeys(&self) -> config::HotkeyConfig {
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

    pub(super) fn effective_taskbar_cfg(&self) -> Config {
        let mut c = self.cfg.clone();
        c.hide_native_taskbar =
            self.effective_hide_native() && !self.taskbar.is_native_takeover_pending();
        c
    }

    pub(super) fn wants_win_key_wake(&self) -> bool {
        if self.cfg.game_mode_suspend_hooks && self.taskbar.any_fullscreen_hidden() {
            return false;
        }
        self.session == TaskbarSession::Replacement
            && ((self.cfg.is_auto_hide_active() && self.cfg.auto_hide_wake_on_win_key)
                || self.cfg.fullscreen_avoidance)
            && self.taskbar.bars_active()
    }

    pub(super) fn hotkey_target_monitor(&self) -> MonitorDesc {
        self.taskbar
            .active_fullscreen_monitor()
            .unwrap_or_else(Self::cursor_monitor)
    }

    pub(super) fn hwnd_matches_popup(&self, popup_hwnd: HWND, fg: HWND) -> bool {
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

    pub(super) fn handoff_focus_to_summoned_bar_if_needed(&mut self, from_hwnd: HWND, prefer_pt: Option<POINT>) {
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

    pub(super) fn handoff_focus_to_bar_under_cursor(&mut self, from_hwnd: HWND) -> bool {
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

    pub(super) fn sync_win_key_wake(&self) {
        let want = self.wants_win_key_wake();
        let prev = set_win_key_wake_enabled(want);
        if prev != want {
            sync_global_hotkey_hook(self.taskbar.main_hwnd, &self.effective_hotkeys());
            self.taskbar.sync_ime_watcher_flags();
        }
    }

    pub(super) fn update_taskbar_config(&mut self) {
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

    pub(super) fn sync_watchdog(&mut self) {
        let want = self.effective_hide_native() && self.taskbar.is_native_taken_over();
        if want {
            if self.watchdog_handle.is_none() {
                self.watchdog_handle = native::watchdog::spawn_watchdog();
            }
        } else if let Some(mut wh) = self.watchdog_handle.take() {
            wh.signal_clean_exit();
        }
    }

    pub(super) fn disarm_watchdog_for_clean_exit(&mut self) {
        if let Some(mut wh) = self.watchdog_handle.take() {
            wh.signal_clean_exit();
        }
    }

    pub(super) fn abandon_watchdog_for_recovery(&mut self) {
        if let Some(mut wh) = self.watchdog_handle.take() {
            wh.abandon_for_recovery();
        }
    }

    pub(super) fn sync_telemetry_sampling(&mut self) {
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

    pub(super) fn self_tray_tooltip(&self) -> &'static str {
        let s = strings(Lang::resolve(self.cfg.language));
        if self.taskbar.is_native_taken_over() {
            s.tray_tip_active
        } else {
            s.tray_tip_standby
        }
    }

    pub(super) fn sync_self_tray(&mut self) {
        let tip = self.self_tray_tooltip();
        if let Some(st) = &mut self.self_tray {
            let _ = st.sync(tip);
        } else {
            self.self_tray = AppTrayIcon::new(self.taskbar.main_hwnd, tip);
        }
    }

    pub(super) fn re_register_self_tray(&mut self) {
        let tip = self.self_tray_tooltip();
        if let Some(st) = &mut self.self_tray {
            let _ = st.re_register(tip);
        } else {
            self.self_tray = AppTrayIcon::new(self.taskbar.main_hwnd, tip);
        }
    }

    pub(super) fn refresh_taskbar_drawing_counts(&mut self) -> bool {
        self.settings_win.as_mut().is_some_and(|settings| {
            settings.set_taskbar_drawing_status(self.taskbar.native_drawing_status())
        })
    }

    pub(super) fn open_settings_window(&mut self, tab: SettingsTab) {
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

    pub(super) fn show_self_tray_menu(&mut self, pt: POINT) {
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

    pub(super) fn cursor_monitor() -> MonitorDesc {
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

    pub(super) fn request_restore_and_exit(&mut self) {
        if !self.taskbar.commit_native_takeover(false) {
            self.sync_watchdog();
            return;
        }
        if !crate::native::has_active_native_takeover_state() {
            self.disarm_watchdog_for_clean_exit();
        } else {
            crate::native::crash_diag::log_restore_event(
                "request_restore_and_exit: takeover state still active after commit_native_takeover(false); keeping watchdog armed",
            );
        }
        self.expected_user_exit = true;
        services::stop_all_service_delivery();
        unsafe { PostQuitMessage(0) };
    }

    pub(super) fn request_restart_app(&mut self) {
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

    pub(super) fn handle_handoff_quit(&mut self) {
        self.disarm_watchdog_for_clean_exit();
        let _ = self.taskbar.release_hosted_windows();
        self.shutting_down_for_restart = true;
        services::stop_all_service_delivery();
        unsafe { PostQuitMessage(0) };
    }

    pub(super) fn apply_update_package(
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

    pub(super) fn apply_persisted_snapshot(&mut self, next: Config) -> bool {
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

    pub(super) fn finish_persisted_commit(&mut self) {
        if let Some(settings) = &mut self.settings_win {
            settings.sync_external_saved(&self.persisted_cfg);
            settings.set_save_error_and_redraw(None, &self.engine, &self.cfg);
        }
    }

    pub(super) fn format_takeover_error_msg(&self, detail: Option<&str>) -> String {
        let lang = Lang::resolve(self.cfg.language);
        let reason = detail.filter(|s| !s.is_empty()).unwrap_or("unknown");
        if lang == Lang::ZhCn {
            format!("无法接管并隐藏 Windows 原生任务栏（{reason}），已自动恢复原生状态。")
        } else {
            format!("Failed to take over and hide the Windows taskbar ({reason}); native taskbar restored.")
        }
    }

    pub(super) fn commit_persisted_field(&mut self, mut mutate: impl FnMut(&mut Config)) -> bool {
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

    pub(super) fn commit_persisted_field_and_sync(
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

    pub(super) fn commit_tray_mutation(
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

pub(super) const MAX_DEFERRED_EVENTS: usize = 256;

pub(super) enum PendingModalAction {
    TsfRightClick(TsfRightClickRequest),
    PickLocalUpdate { owner_hwnd: HWND, zh: bool },
    PickCustomNotifSound { owner_hwnd: HWND, zh: bool },
    PickStartShortcut { owner_hwnd: HWND },
}

pub(super) enum DeferredUiEvent {
    Popup(usize, PopupEvent),
    Settings(SettingsEv),
}

thread_local! {
    pub(super) static RUNTIME: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
    pub(super) static DEFERRED_EVENTS: RefCell<VecDeque<DeferredUiEvent>> = const { RefCell::new(VecDeque::new()) };
    pub(super) static PENDING_MODAL_ACTIONS: RefCell<VecDeque<PendingModalAction>> = const { RefCell::new(VecDeque::new()) };
    pub(super) static MODAL_ACTION_ACTIVE: Cell<bool> = const { Cell::new(false) };
}

#[derive(PartialEq, Eq)]
pub(super) enum DeferredEventGroup {
    Popup(usize, std::mem::Discriminant<PopupEvent>),
    Settings(std::mem::Discriminant<SettingsEv>),
}

pub(super) fn deferred_event_group(ev: &DeferredUiEvent) -> Option<DeferredEventGroup> {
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

pub(super) fn push_deferred_event(q: &mut VecDeque<DeferredUiEvent>, ev: DeferredUiEvent) {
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

pub(super) fn handle_pending_handoff_quit() -> bool {
    RUNTIME.with(|cell| {
        let Ok(mut runtime) = cell.try_borrow_mut() else { return false };
        let Some(app) = runtime.as_mut() else { return false };
        if take_pending_handoff_quit() && !app.shutting_down_for_restart {
            app.handle_handoff_quit();
        }
        app.shutting_down_for_restart
    })
}

pub(super) unsafe fn drain_pending_modal_actions() {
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

pub(super) const TAG_QS: usize = 1;
pub(super) const TAG_CAL: usize = 2;
pub(super) const TAG_NOTIF: usize = 3;
pub(super) const TAG_START: usize = 4;
pub(super) const TAG_LAUNCH: usize = 5;
pub(super) const TAG_CTX: usize = 6;
pub(super) const TAG_IME_SWITCHER: usize = 7;
pub(super) const TAG_MON_PANEL: usize = 8;
pub(super) const TAG_CTX_SUB: usize = 9;

pub(super) unsafe fn handle_popup_event_inner(app: &mut AppRuntime, tag: usize, ev: PopupEvent) {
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
                    let _ = crate::native::shell_open_deelevated("taskmgr.exe", None);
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

pub(super) unsafe fn handle_settings_event_inner(app: &mut AppRuntime, ev: SettingsEv) {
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

pub(super) unsafe fn apply_settings_side_effect(app: &mut AppRuntime, eff: SettingsSideEffect) {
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
        | SettingsSideEffect::ConfigPreviewWithNotifSound
        | SettingsSideEffect::ConfigSaved
        | SettingsSideEffect::PartialSaved(_) => {
            let preview_notif_sound =
                matches!(eff, SettingsSideEffect::ConfigPreviewWithNotifSound);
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
                if want != app.taskbar.is_native_taken_over()
                    || (!want && app.taskbar.is_native_takeover_pending())
                {
                    let attempt = if want {
                        app.taskbar.begin_or_defer_native_takeover(false)
                    } else if app.taskbar.commit_native_takeover(false) {
                        taskbar::window::TakeoverAttempt::Committed
                    } else {
                        taskbar::window::TakeoverAttempt::Failed
                    };
                    if attempt == taskbar::window::TakeoverAttempt::Failed {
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
                        if want
                            && attempt == taskbar::window::TakeoverAttempt::Committed
                            && (app.cfg.bar_style == BarStyle::FloatingDock || app.cfg.is_auto_hide_active())
                        {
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
            if preview_notif_sound && app.cfg.notif_takeover_play_sound {
                services::notif_takeover::play_notif_sound(
                    app.cfg.notif_takeover_sound_preset,
                    &app.cfg.notif_takeover_custom_sound_path,
                );
                if let Some(settings) = &mut app.settings_win {
                    if settings.visible {
                        settings.render_and_present(&app.engine, &app.cfg);
                    }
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
            if let Some(settings) = &mut app.settings_win {
                if settings.visible {
                    settings.render_and_present(&app.engine, &app.cfg);
                }
            }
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

pub(super) unsafe fn drain_deferred_events() {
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

pub(super) unsafe fn on_popup_event(tag: usize, ev: PopupEvent) {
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

pub(super) unsafe fn on_settings_event(_tag: usize, ev: SettingsEv) {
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

pub(super) unsafe fn cursor_inside_hwnd(hwnd: windows::Win32::Foundation::HWND) -> bool {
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
