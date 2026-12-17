use super::*;

impl AppRuntime {
    pub(crate) fn sync_open_flyouts_to_taskbar(&mut self) {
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

    pub(crate) fn hide_all_flyouts_except(&mut self, keep_tag: usize) {
        self.hide_flyouts(keep_tag, false);
    }

    pub(crate) fn hide_flyouts(&mut self, keep_tag: usize, keep_tray_overflow: bool) {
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

    pub(crate) fn hide_other_flyouts_keep_overflow(&mut self) {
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

    pub(crate) fn show_tsf_ime_menu(&mut self, anchor: POINT, align_bottom: bool, items: Vec<TsfMenuItem>, button: TsfLangBarButton) {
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

    pub(crate) fn show_ime_fallback(&mut self, req: &TsfRightClickRequest) {
        let fallback = self.taskbar.build_ime_fallback_context_menu(req.anchor_pt, req.is_top);
        self.hide_all_flyouts_except(TAG_CTX);
        self.show_context_menu(fallback);
    }

    pub(crate) fn show_context_menu(&mut self, req: ContextMenuRequest) {
        self.show_context_menu_with_animation(req, self.cfg.animations_enabled);
    }

    pub(crate) fn show_context_menu_with_animation(
        &mut self,
        req: ContextMenuRequest,
        animate_open: bool,
    ) {
        self.taskbar.hide_thumbnails_immediately();
        let mon = Self::monitor_for_point(req.anchor);
        self.context_menu.show(&self.engine, &self.cfg, req, &mon, animate_open);
        self.sync_open_flyouts_to_taskbar();
    }

    pub(crate) fn can_restore_start_menu_focus(&self, fg: HWND) -> bool {
        fg.0.is_null()
            || self.hwnd_matches_popup(self.start_menu.host.hwnd, fg)
            || self.context_menu.owns_hwnd(fg)
            || self.taskbar.is_bar_chrome_hwnd(fg)
    }

    pub(crate) fn restore_start_menu_focus(&self) {
        force_activate_window(self.start_menu.host.hwnd);
        self.start_menu.host.focus_search();
    }

    pub(crate) fn monitor_for_point(pt: POINT) -> MonitorDesc {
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

    pub(crate) fn toggle_monitor_panel(&mut self, anchor: POINT) {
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

    pub(crate) fn edge_anchor_probe(edge: BarEdge, anchor: POINT) -> POINT {
        match edge {
            BarEdge::Top => POINT { x: anchor.x - 10, y: anchor.y + 10 },
            BarEdge::Bottom => POINT { x: anchor.x - 10, y: anchor.y - 10 },
            BarEdge::Left => POINT { x: anchor.x + 10, y: anchor.y - 10 },
            BarEdge::Right => POINT { x: anchor.x - 10, y: anchor.y - 10 },
        }
    }

    pub(crate) fn toggle_qs(&mut self, anchor: POINT) {
        self.open_qs_page(anchor, QsPage::Main, true);
    }

    pub(crate) fn open_qs_page(&mut self, anchor: POINT, page: QsPage, toggle_if_open: bool) {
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

    pub(crate) fn open_fluent_panel(&mut self, panel: FluentPanel, anchor: POINT) {
        match panel {
            FluentPanel::Search => self.toggle_launcher(Some(anchor)),
            FluentPanel::QuickSettings => self.toggle_qs(anchor),
            FluentPanel::QuickSettingsAudio => self.open_qs_page(anchor, QsPage::Audio, false),
            FluentPanel::Calendar => self.toggle_cal(anchor),
            FluentPanel::Start => self.toggle_start(anchor),
            FluentPanel::Notifications => self.toggle_notif(anchor),
        }
    }

    pub(crate) fn toggle_cal(&mut self, anchor: POINT) {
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

    pub(crate) fn toggle_notif(&mut self, anchor: POINT) {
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

    pub(crate) fn toggle_start(&mut self, anchor: POINT) {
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

    pub(crate) fn resolve_settings_preview_monitor(&self) -> MonitorDesc {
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

    pub(crate) fn open_or_refresh_live_panel_preview(&mut self, kind: SettingsLivePreview) {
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

    pub(crate) fn close_live_panel_preview(&mut self) {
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

    pub(crate) fn toggle_launcher(&mut self, anchor_point: Option<POINT>) {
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

    pub(crate) fn toggle_task_view(&mut self, mon: MonitorDesc) {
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

    pub(crate) fn redraw_visible_flyouts_and_settings(&mut self) {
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
}
