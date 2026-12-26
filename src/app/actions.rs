use super::*;

impl AppRuntime {
    pub(crate) fn process_notif_banner_actions(&mut self) {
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


    pub(crate) fn execute_context_action(&mut self, act: ContextMenuAction) {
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
                taskbar::terminate_entry_processes(&target);
                self.taskbar.refresh_entries();
                self.taskbar.render_all();
            }
            ContextMenuAction::OpenUri(uri) => {
                self.hide_all_flyouts_except(0);
                let _ = native::shell_open_uri_deelevated(uri);
            }
            ContextMenuAction::OpenCmd(cmd) => {
                self.hide_all_flyouts_except(0);
                if cmd.eq_ignore_ascii_case("explorer.exe") {
                    let _ = open_default_file_manager();
                } else {
                    let _ = native::shell_open_deelevated(cmd, None);
                }
            }
            ContextMenuAction::ShowDesktop => {
                self.hide_all_flyouts_except(0);
                trigger_show_desktop();
            }
            ContextMenuAction::OpenSystemTool(flyouts::win_x::SystemTool::Search) => {
                self.hide_all_flyouts_except(0);
                if self.cfg.custom_search {
                    let mon = self.hotkey_target_monitor();
                    let anchor = self.taskbar.control_anchor_on_monitor(
                        &mon,
                        taskbar::window::BarControlKind::Search,
                    );
                    self.toggle_launcher(Some(anchor));
                } else {
                    let _ = flyouts::win_x::launch_system_tool(flyouts::win_x::SystemTool::Search);
                }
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
                        let attempt = if want {
                            self.taskbar.begin_or_defer_native_takeover(false)
                        } else if self.taskbar.commit_native_takeover(false) {
                            taskbar::window::TakeoverAttempt::Committed
                        } else {
                            taskbar::window::TakeoverAttempt::Failed
                        };
                        if attempt == taskbar::window::TakeoverAttempt::Failed {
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
                            if want
                                && attempt == taskbar::window::TakeoverAttempt::Committed
                                && (self.cfg.bar_style == BarStyle::FloatingDock || self.cfg.is_auto_hide_active())
                            {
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

    pub(crate) fn persist_and_refresh_start_pinned(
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

    pub(crate) fn show_task_view_context_menu(&mut self, req: TaskViewContextRequest) {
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

    pub(crate) fn process_bar_commands(&mut self) {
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
                    let _ = native::shell_open_deelevated("taskmgr.exe", None);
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
                BarCommand::DeferredTakeoverCompleted(ok) => {
                    if ok {
                        self.sync_watchdog();
                        if self.cfg.bar_style == BarStyle::FloatingDock || self.cfg.is_auto_hide_active() {
                            self.taskbar.schedule_workarea_release_refit();
                        }
                        self.sync_display_layout();
                        self.sync_self_tray();
                        let _ = set_win_key_wake_enabled(self.wants_win_key_wake());
                        sync_global_hotkey_hook(self.taskbar.main_hwnd, &self.effective_hotkeys());
                        self.taskbar.sync_ime_watcher_flags();
                    } else {
                        self.cfg.hide_native_taskbar = false;
                        self.last_applied_cfg.hide_native_taskbar = false;
                        self.sync_watchdog();
                        self.sync_self_tray();
                    }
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
