use super::*;

impl SettingsWindow {
    pub(super) fn is_tab_modified(tab: SettingsTab, cfg: &Config, def: &Config) -> bool {
        match tab {
            SettingsTab::Material => {
                cfg.theme_mode != def.theme_mode
                    || cfg.material != def.material
                    || (cfg.glass_opacity - def.glass_opacity).abs() > 0.01
                    || (cfg.glass_blur - def.glass_blur).abs() > 0.01
                    || cfg.flyout_material_independent != def.flyout_material_independent
                    || cfg.flyout_material != def.flyout_material
                    || (cfg.flyout_glass_opacity - def.flyout_glass_opacity).abs() > 0.01
                    || (cfg.flyout_glass_blur - def.flyout_glass_blur).abs() > 0.01
                    || (cfg.glass_refraction - def.glass_refraction).abs() > 0.01
                    || cfg.glass_tint != def.glass_tint
                    || cfg.liquid_specular != def.liquid_specular
                    || (cfg.mica_tint_strength - def.mica_tint_strength).abs() > 0.01
                    || cfg.solid_color_preset != def.solid_color_preset
                    || (cfg.dock_shadow_strength - def.dock_shadow_strength).abs() > 0.01
                    || (cfg.dock_highlight_strength - def.dock_highlight_strength).abs() > 0.01
            }
            SettingsTab::Shape => {
                cfg.bar_style != def.bar_style
                    || cfg.bar_edge != def.bar_edge
                    || cfg.icon_align != def.icon_align
                    || cfg.bar_height != def.bar_height
                    || (cfg.icon_size - def.icon_size).abs() > 0.2
                    || (cfg.icon_gap - def.icon_gap).abs() > 0.2
                    || cfg.dock_auto_width != def.dock_auto_width
                    || (cfg.dock_corner_radius - def.dock_corner_radius).abs() > 0.2
                    || (cfg.dock_margin - def.dock_margin).abs() > 0.2
                    || (cfg.dock_padding - def.dock_padding).abs() > 0.2
            }
            SettingsTab::Taskbar => {
                cfg.magnification_enabled != def.magnification_enabled
                    || cfg.secondary_magnification_enabled != def.secondary_magnification_enabled
                    || cfg.dock_anim_preset != def.dock_anim_preset
                    || (cfg.max_zoom_scale - def.max_zoom_scale).abs() > 0.01
                    || (cfg.zoom_radius - def.zoom_radius).abs() > 0.5
                    || (cfg.spring_response - def.spring_response).abs() > 0.002
                    || (cfg.spring_bounce - def.spring_bounce).abs() > 0.002
                    || cfg.hover_bounce_enabled != def.hover_bounce_enabled
                    || cfg.hover_bounce_delay_ms != def.hover_bounce_delay_ms
                    || (cfg.hover_bounce_height - def.hover_bounce_height).abs() > 0.1
                    || cfg.window_anim_style != def.window_anim_style
                    || cfg.animations_enabled != def.animations_enabled
                    || cfg.launch_bounce != def.launch_bounce
                    || cfg.notification_icon_effect != def.notification_icon_effect
                    || cfg.taskbar_alert_style != def.taskbar_alert_style
                    || cfg.tray_notification_effect != def.tray_notification_effect
            }
            SettingsTab::Interaction => {
                cfg.show_thumbnails != def.show_thumbnails
                    || cfg.aero_peek_enabled != def.aero_peek_enabled
                    || cfg.thumb_hover_delay_ms != def.thumb_hover_delay_ms
                    || cfg.taskbar_middle_click != def.taskbar_middle_click
                    || cfg.taskbar_multi_window_click != def.taskbar_multi_window_click
                    || cfg.middle_click_thumb_close != def.middle_click_thumb_close
                    || cfg.middle_click_qs_mute != def.middle_click_qs_mute
                    || cfg.confirm_end_task != def.confirm_end_task
            }
            SettingsTab::StartMenu => {
                cfg.show_bar_search != def.show_bar_search
                    || cfg.show_bar_task_view != def.show_bar_task_view
                    || cfg.start_pinned_cols != def.start_pinned_cols
                    || cfg.start_pinned_rows != def.start_pinned_rows
                    || cfg.start_menu_layout != def.start_menu_layout
                    || cfg.start_default_all_apps != def.start_default_all_apps
                    || cfg.start_all_apps_grid != def.start_all_apps_grid
                    || cfg.start_highlight_new_apps != def.start_highlight_new_apps
                    || cfg.start_new_app_days != def.start_new_app_days
                    || cfg.start_show_recent != def.start_show_recent
                    || cfg.start_show_recent_files != def.start_show_recent_files
                    || cfg.start_show_search_bar != def.start_show_search_bar
                    || cfg.start_show_account_name != def.start_show_account_name
                    || cfg.start_show_footer_folders != def.start_show_footer_folders
            }
            SettingsTab::Tray => {
                (cfg.tray_outer_gap - def.tray_outer_gap).abs() > 0.2
                    || (cfg.tray_inner_gap - def.tray_inner_gap).abs() > 0.2
                    || cfg.tray_overflow_layout != def.tray_overflow_layout
                    || cfg.tray_overflow_fixed_count != def.tray_overflow_fixed_count
                    || cfg.tray_overflow_scrollable != def.tray_overflow_scrollable
            }
            SettingsTab::QuickSettings => {
                cfg.quick_tiles != def.quick_tiles
                    || cfg.show_unsupported_brightness != def.show_unsupported_brightness
                    || cfg.show_bar_wifi != def.show_bar_wifi
                    || cfg.show_bar_bluetooth != def.show_bar_bluetooth
                    || cfg.show_bar_volume != def.show_bar_volume
                    || cfg.scroll_volume_enabled != def.scroll_volume_enabled
                    || cfg.show_bar_battery != def.show_bar_battery
            }
            SettingsTab::Clock => {
                cfg.clock_time_format != def.clock_time_format
                    || cfg.clock_date_format != def.clock_date_format
                    || cfg.clock_show_date != def.clock_show_date
                    || cfg.clock_single_line != def.clock_single_line
                    || cfg.calendar_panel_layout != def.calendar_panel_layout
                    || cfg.calendar_show_clock_header != def.calendar_show_clock_header
                    || cfg.calendar_show_analog_clock != def.calendar_show_analog_clock
                    || cfg.calendar_week_start != def.calendar_week_start
                    || cfg.calendar_month_mode != def.calendar_month_mode
                    || cfg.calendar_show_week_numbers != def.calendar_show_week_numbers
                    || cfg.calendar_highlight_weekends != def.calendar_highlight_weekends
                    || cfg.calendar_show_holidays != def.calendar_show_holidays
                    || cfg.calendar_show_lunar != def.calendar_show_lunar
            }
            SettingsTab::Notifications => {
                cfg.show_bar_notifications != def.show_bar_notifications
                    || cfg.dnd_enabled != def.dnd_enabled
                    || cfg.notif_badge_style != def.notif_badge_style
                    || cfg.notif_panel_width != def.notif_panel_width
                    || cfg.notif_group_by_app != def.notif_group_by_app
                    || cfg.notif_expand_groups_default != def.notif_expand_groups_default
                    || cfg.notif_show_images != def.notif_show_images
                    || cfg.notif_history_limit != def.notif_history_limit
                    || cfg.notif_takeover_enabled != def.notif_takeover_enabled
                    || cfg.notif_takeover_mode != def.notif_takeover_mode
                    || cfg.notif_takeover_play_sound != def.notif_takeover_play_sound
                    || cfg.notif_takeover_sound_preset != def.notif_takeover_sound_preset
                    || cfg.notif_takeover_custom_sound_path != def.notif_takeover_custom_sound_path
                    || cfg.notif_takeover_im_flash != def.notif_takeover_im_flash
                    || cfg.notif_banner_preset != def.notif_banner_preset
                    || cfg.notif_banner_position != def.notif_banner_position
                    || cfg.notif_banner_screen != def.notif_banner_screen
                    || cfg.notif_banner_margin_x != def.notif_banner_margin_x
                    || cfg.notif_banner_margin_y != def.notif_banner_margin_y
                    || cfg.notif_banner_width != def.notif_banner_width
                    || (cfg.notif_banner_radius - def.notif_banner_radius).abs() > 0.01
                    || cfg.notif_banner_squircle != def.notif_banner_squircle
                    || cfg.notif_banner_material != def.notif_banner_material
                    || cfg.notif_banner_color_mode != def.notif_banner_color_mode
                    || cfg.notif_banner_custom_bg_rgb != def.notif_banner_custom_bg_rgb
                    || cfg.notif_banner_custom_accent_rgb != def.notif_banner_custom_accent_rgb
                    || cfg.notif_banner_custom_text_rgb != def.notif_banner_custom_text_rgb
                    || (cfg.notif_banner_opacity - def.notif_banner_opacity).abs() > 0.01
                    || cfg.notif_banner_motion != def.notif_banner_motion
                    || cfg.notif_banner_duration_ms != def.notif_banner_duration_ms
                    || cfg.notif_banner_otp_duration_ms != def.notif_banner_otp_duration_ms
                    || cfg.notif_banner_max_visible != def.notif_banner_max_visible
                    || cfg.notif_banner_show_actions != def.notif_banner_show_actions
                    || cfg.notif_banner_show_images != def.notif_banner_show_images
                    || cfg.notif_banner_otp_detect != def.notif_banner_otp_detect
                    || cfg.notif_banner_fullscreen != def.notif_banner_fullscreen
                    || cfg.notif_banner_blocked_apps != def.notif_banner_blocked_apps
            }
            SettingsTab::Monitor => {
                cfg.show_sys_monitor != def.show_sys_monitor
                    || cfg.sys_monitor_metrics != def.sys_monitor_metrics
                    || cfg.sys_monitor_layout != def.sys_monitor_layout
                    || cfg.sys_monitor_colored != def.sys_monitor_colored
                    || cfg.sys_monitor_high_alert != def.sys_monitor_high_alert
                    || cfg.sys_monitor_high_threshold != def.sys_monitor_high_threshold
                    || cfg.sys_monitor_net_bits != def.sys_monitor_net_bits
                    || cfg.sys_monitor_interval_ms != def.sys_monitor_interval_ms
                    || cfg.sys_monitor_scope != def.sys_monitor_scope
            }
            SettingsTab::Ime => {
                cfg.show_bar_ime != def.show_bar_ime
                    || cfg.ime_order != def.ime_order
                    || cfg.ime_hidden_in_win_space != def.ime_hidden_in_win_space
            }
            SettingsTab::AutoHide => {
                cfg.is_auto_hide_active() != def.is_auto_hide_active()
                    || cfg.effective_auto_hide_mode() != def.effective_auto_hide_mode()
                    || cfg.maximized_bar_style != def.maximized_bar_style
                    || cfg.remote_compat_mode != def.remote_compat_mode
                    || cfg.game_mode_suspend_hooks != def.game_mode_suspend_hooks
                    || cfg.fullscreen_avoidance != def.fullscreen_avoidance
                    || cfg.auto_hide_wake_on_win_key != def.auto_hide_wake_on_win_key
                    || cfg.auto_hide_trigger_px != def.auto_hide_trigger_px
                    || cfg.auto_hide_show_delay_ms != def.auto_hide_show_delay_ms
                    || cfg.auto_hide_hide_delay_ms != def.auto_hide_hide_delay_ms
                    || !cfg.auto_hide_excluded_apps.is_empty()
            }
            SettingsTab::MultiMonitor => {
                cfg.multi_monitor_mode != def.multi_monitor_mode
                    || cfg.secondary_magnification_enabled != def.secondary_magnification_enabled
                    || cfg.window_scope != def.window_scope
                    || cfg.overflow_mode != def.overflow_mode
                    || cfg.tray_scope != def.tray_scope
                    || cfg.sys_monitor_scope != def.sys_monitor_scope
                    || cfg.ime_scope != def.ime_scope
                    || cfg.qs_scope != def.qs_scope
                    || cfg.clock_scope != def.clock_scope
                    || cfg.notif_scope != def.notif_scope
                    || cfg.search_scope != def.search_scope
                    || cfg.task_view_scope != def.task_view_scope
                    || cfg.show_desktop_scope != def.show_desktop_scope
            }
            SettingsTab::Hotkeys => {
                cfg.custom_start_menu != def.custom_start_menu
                    || cfg.custom_search != def.custom_search
                    || cfg.custom_task_view != def.custom_task_view
                    || cfg.hotkeys != def.hotkeys
            }
            SettingsTab::System => {
                cfg.language != def.language || cfg.settings_density != def.settings_density
            }
            SettingsTab::Updates => {
                cfg.update_auto_check != def.update_auto_check
                    || cfg.update_notify_new != def.update_notify_new
                    || cfg.update_show_notes_after != def.update_show_notes_after
                    || cfg.update_channel != def.update_channel
                    || cfg.update_route != def.update_route
                    || cfg.update_proxy != def.update_proxy
            }
            SettingsTab::About => false,
        }
    }

    pub(super) fn open_allowed_github_url(url: &str) {
        if is_allowed_external_url(url) {
            shell_open_uri_deelevated(url.trim());
        }
    }

    pub(super) fn sync_recording_flag(&self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let raw = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA);
                if raw != 0 {
                    (*(raw as *const WndUd))
                        .is_recording
                        .set(self.recording.is_some());
                }
            }
        }
    }

    pub(super) fn sync_cursor_kind(&self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let raw = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA);
                if raw != 0 {
                    let kind = if self.navigation_resize.is_some() || self.nav_divider_hovered {
                        4
                    } else if self.reorder_drag.is_some() {
                        3
                    } else if self.dragging_slider.is_some() {
                        1
                    } else if let Some(idx) = self.hovered {
                        if let Some(hit) = self.hits.get(idx) {
                            if matches!(hit.act, SettingAct::DragReorder(_, _)) {
                                3
                            } else if matches!(hit.act, SettingAct::FocusSettingsSearch)
                                && self.navigation_width() >= 100.0
                            {
                                2
                            } else {
                                1
                            }
                        } else {
                            1
                        }
                    } else {
                        0
                    };
                    (*(raw as *const WndUd)).cursor_kind.set(kind);
                }
            }
        }
    }

    pub(super) fn finish_reorder_drag(
        &mut self,
        x: f32,
        y: f32,
        engine: &RenderEngine,
        cfg: &mut Config,
    ) -> SettingsSideEffect {
        let Some(drag) = self.reorder_drag.take() else {
            return SettingsSideEffect::None;
        };
        let center_y = y - drag.grab_offset_y + drag.row_h * 0.5;
        let target_idx = Self::compute_reorder_drop_index(
            center_y,
            drag.list_top_y,
            drag.row_pitch,
            drag.count,
        );
        let result = self.reorder_setting(drag.kind,drag.from_idx,target_idx,engine,cfg);
        self.hovered = self.hits.iter().rposition(|h| h.rect.contains(x, y));
        result
    }

    pub(super) fn reorder_setting(&mut self, kind: ReorderListKind, from:usize, target_idx:usize, engine:&RenderEngine,cfg:&mut Config) -> SettingsSideEffect {
        let before = cfg.clone();
        let mut changed = false;
        if target_idx != from {
            match kind {
                ReorderListKind::Ime => {
                    if let Some(next_order) = reorder_ime_profile_in_order(
                        &self.ime_profiles_cache,
                        &cfg.ime_order,
                        from,
                        target_idx,
                    ) {
                        cfg.ime_order = next_order;
                        self.refresh_ime_profiles_cache(cfg);
                        self.ime_feedback = None;
                        changed = true;
                    }
                }
                ReorderListKind::QuickTiles => {
                    if from < cfg.quick_tiles.len() && target_idx < cfg.quick_tiles.len() {
                        let moved = cfg.quick_tiles.remove(from);
                        cfg.quick_tiles.insert(target_idx, moved);
                        changed = true;
                    }
                }
                ReorderListKind::MonitorMetrics => {
                    reorder_ui_group(&mut cfg.sys_monitor_metrics, from, target_idx);
                    changed = true;
                }
            }
        }
        if changed && !before.approx_eq(cfg) {
            self.push_undo_snapshot(&before);
            self.schedule_autosave();
        }
        if self.visible {
            self.render_and_present(engine, cfg);
        }
        if changed {
            SettingsSideEffect::ConfigPreview
        } else {
            SettingsSideEffect::None
        }
    }

    pub(super) fn perform_undo(&mut self, engine: &RenderEngine, cfg: &mut Config) -> SettingsSideEffect {
        let Some(prev) = self.undo_stack.pop() else {
            return SettingsSideEffect::None;
        };
        *cfg = prev;
        self.apply_material_if_needed(cfg.is_dark());
        if self.undo_stack.is_empty() {
            self.dismiss_undo_toast();
            self.saved_flash_until = Some(Instant::now() + std::time::Duration::from_secs(2));
            if !self.hwnd.0.is_null() {
                unsafe {
                    let _ = SetTimer(self.hwnd, TIMER_FLASH, 2100, None);
                }
            }
        } else {
            self.arm_undo_toast();
            let cur = self.cursor_in_window.then_some(self.last_cursor);
            self.refresh_undo_toast_pause(cur, cfg.animations_enabled);
        }
        self.schedule_autosave();
        if self.visible {
            self.render_and_present(engine, cfg);
        }
        SettingsSideEffect::ConfigPreview
    }

    pub fn handle_event(
        &mut self,
        ev: SettingsEv,
        engine: &RenderEngine,
        cfg: &mut Config,
    ) -> SettingsSideEffect {
        let eff = self.handle_event_inner(ev, engine, cfg);
        self.sync_recording_flag();
        self.sync_cursor_kind();
        eff
    }

    pub(super) fn handle_event_inner(
        &mut self,
        ev: SettingsEv,
        engine: &RenderEngine,
        cfg: &mut Config,
    ) -> SettingsSideEffect {
        match ev {
            SettingsEv::Access(r) => self.handle_access(r,engine,cfg),
            SettingsEv::RefreshComponents => {
                if self.viewing_components() && !self.is_minimized() {
                    SettingsSideEffect::RefreshComponents
                } else {
                    SettingsSideEffect::None
                }
            }
            SettingsEv::AutoSaveTick => {
                if self.autosave_pending || self.is_dirty(cfg) {
                    return self.flush_autosave(engine, cfg, false);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Close => {
                self.cancel_navigation_resize();
                if self.autosave_pending || self.is_dirty(cfg) {
                    return self.flush_autosave(engine, cfg, true);
                }
                self.hide();
                SettingsSideEffect::None
            }
            SettingsEv::Moved(x, y) => {
                if self.visible && !self.maximized {
                    self.pos_x = x;
                    self.pos_y = y;
                    self.has_custom_pos = true;
                }
                SettingsSideEffect::None
            }
            SettingsEv::Minimized(minimized) => {
                if minimized {
                    self.ui_anim.cancel_closing_combo();
                    self.stop_anim_timer();
                    if !self.hwnd.0.is_null() {
                        unsafe {
                            let _ = KillTimer(self.hwnd, TIMER_UNDO_TOAST);
                        }
                    }
                    if self.is_undo_toast_visible() {
                        self.undo_toast_last_tick = Some(Instant::now());
                    }
                } else if self.visible && !self.is_minimized() {
                    if self.is_undo_toast_visible() && !self.undo_toast_paused && !self.autosave_pending {
                        if let Some(prev) = self.undo_toast_last_tick {
                            let elapsed = Instant::now().saturating_duration_since(prev).as_secs_f32();
                            let _ = self.step_undo_toast_dt(elapsed);
                        }
                        self.sync_undo_toast_timer(cfg.animations_enabled);
                    }
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Resized(w_px, h_px, is_zoomed) => {
                self.cancel_navigation_resize();
                self.ui_anim.cancel_closing_combo();
                let sc = self.scale.max(1.0);
                self.w_px = w_px.max(1);
                self.h_px = h_px.max(1);
                self.w_log = ((self.w_px as f32) / sc).floor().max(1.0) as i32;
                self.h_log = ((self.h_px as f32) / sc).floor().max(1.0) as i32;
                self.maximized = is_zoomed;
                self.has_custom_size = true;
                let _ = self.surface.resize(self.w_px, self.h_px);
                if self.visible && !self.is_minimized() {
                    if self.render_and_present_checked(engine, cfg) {
                        self.apply_material_if_needed(cfg.is_dark());
                    } else {
                        self.last_mat_sig.set(None);
                    }
                } else {
                    self.last_mat_sig.set(None);
                }
                SettingsSideEffect::None
            }
            SettingsEv::DpiChanged(new_sc, x, y, w_px, h_px) => {
                self.cancel_navigation_resize();
                self.scale = new_sc.max(1.0);
                self.w_px = w_px.max(1);
                self.h_px = h_px.max(1);
                self.w_log = ((self.w_px as f32) / self.scale).floor().max(1.0) as i32;
                self.h_log = ((self.h_px as f32) / self.scale).floor().max(1.0) as i32;
                if !self.maximized {
                    self.pos_x = x;
                    self.pos_y = y;
                }
                let _ = self.surface.resize(self.w_px, self.h_px);
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::FlashExpired => {
                self.saved_flash_until = None;
                self.copied_diag_until = None;
                self.search_jump_banner = None;
                if self.visible && !self.is_minimized() {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::UndoToastExpired => {
                if self.is_undo_toast_visible() && !self.undo_toast_paused && !self.autosave_pending {
                    self.dismiss_undo_toast();
                    if self.visible && !self.is_minimized() {
                        self.render_and_present(engine, cfg);
                    }
                }
                SettingsSideEffect::None
            }
            SettingsEv::Char(ch) => {
                if self.manager_page == Some(ManagerPage::Profiles) && !self.search_focused
                    && !self.pending_close_confirm && self.profile_page.input_char(ch) {
                    self.render_and_present(engine, cfg);
                    return SettingsSideEffect::None;
                }
                if self.search_focused
                    && self.recording.is_none()
                    && self.info_modal.is_none()
                    && !ch.is_control()
                {
                    if self.search_query.chars().count() < 48 {
                        self.search_query.push(ch);
                        self.search_sel_idx = 0;
                        if self.visible {
                            self.render_and_present(engine, cfg);
                        }
                    }
                }
                SettingsSideEffect::None
            }
            SettingsEv::UpdateStatusReady => {
                if self.visible && !self.is_minimized() {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::ImeRestartReady => {
                if let Some(fb) = self.ime_restart_result.lock().ok().and_then(|mut g| g.take()) {
                    self.ime_feedback = Some(fb);
                }
                self.refresh_ime_profiles_cache(cfg);
                if self.visible && !self.is_minimized() {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::ImeProfilesChanged
            }
            SettingsEv::WallpaperRetry => {
                if self.visible && !self.is_minimized() {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Paint => {
                if self.visible && !self.is_minimized() {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::NcMaxClick => {
                unsafe {
                    let zoomed = IsZoomed(self.hwnd).as_bool();
                    let _ = ShowWindow(self.hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
                }
                SettingsSideEffect::None
            }
            SettingsEv::Leave => {
                if self.navigation_resize.is_some() || self.profile_page.dragging_name() {
                    return SettingsSideEffect::None;
                }
                self.cursor_in_window = false;
                self.nav_divider_hovered = false;
                self.hovered = None;
                self.pressed = None;
                self.pressed_act = None;
                self.dragging_slider = None;
                let _ = self.refresh_undo_toast_pause(None, cfg.animations_enabled);
                let had_preview_hover = self.preview_cursor_x.take().is_some();
                unsafe {
                    if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.hwnd {
                        let _ = ReleaseCapture();
                    }
                }
                if self.visible {
                    self.render_and_present(engine, cfg);
                    if had_preview_hover && cfg.animations_enabled {
                        self.ensure_anim_timer();
                    }
                }
                SettingsSideEffect::None
            }
            SettingsEv::Cancel => {
                self.cursor_in_window = false;
                self.profile_page.end_name_selection();
                self.cancel_navigation_resize();
                self.hovered = None;
                self.pressed = None;
                self.pressed_act = None;
                self.dragging_slider = None;
                self.reorder_drag = None;
                self.pending_slider_preview = false;
                self.last_slider_preview_at = Some(Instant::now());
                self.detail_zoom = None;
                self.active_dim_hint = None;
                self.open_combo = None;
                let _ = self.refresh_undo_toast_pause(None, cfg.animations_enabled);
                unsafe {
                    if !self.hwnd.0.is_null()
                        && windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.hwnd
                    {
                        let raw = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA);
                        if raw != 0 {
                            let ud = &*(raw as *const WndUd);
                            ud.releasing_capture.set(true);
                            let _ = ReleaseCapture();
                            ud.releasing_capture.set(false);
                        } else {
                            let _ = ReleaseCapture();
                        }
                    }
                }
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::AnimTick => self.step_anim_frame(engine, cfg).1,
            SettingsEv::KeyDown(vk) => {
                if let Some(target) = self.recording {
                    if vk == VK_ESCAPE.0 {
                        self.recording = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if matches!(vk, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
                        return SettingsSideEffect::None;
                    }
                    let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                    let alt = unsafe { (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                    let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
                    let win = unsafe {
                        ((GetKeyState(VK_LWIN.0 as i32) | GetKeyState(VK_RWIN.0 as i32)) as u16
                            & 0x8000)
                            != 0
                    };
                    if ctrl || alt || shift || win {
                        let b = HotkeyBinding {
                            ctrl,
                            alt,
                            shift,
                            win,
                            vk,
                        };
                        match target {
                            RecordTarget::Launcher => cfg.hotkeys.launcher_hotkey = Some(b),
                            RecordTarget::QuickSettings => cfg.hotkeys.qs_hotkey = Some(b),
                        }
                        self.recording = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::ConfigPreview;
                    }
                    return SettingsSideEffect::None;
                }
                let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                if self.manager_page == Some(ManagerPage::Profiles) && !self.search_focused
                    && !self.pending_close_confirm && self.info_modal.is_none() {
                    if vk == VK_ESCAPE.0 && self.profile_page.has_confirmation() {
                        return self.activate_profile_action(pages::profiles::Act::Cancel, engine, cfg);
                    }
                    let editing = self.profile_page.is_editing();
                    if self.profile_page.input_key(vk, self.hwnd, Lang::resolve(cfg.language)) {
                        self.render_and_present(engine, cfg);
                        if vk == VK_RETURN.0 && editing && !self.profile_page.is_editing() && self.profile_page.has_name() {
                            self.focus_manager_action(SettingAct::Profile(pages::profiles::Act::Add), cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                }
                if !ctrl && self.navigate_keyboard(vk, engine, cfg) {
                    return SettingsSideEffect::None;
                }
                if !ctrl && (!self.search_focused || vk == 0x09) && crate::accessibility::key_down(self.hwnd, vk) {
                    return SettingsSideEffect::None;
                }
                if ctrl && vk == 0x53 {
                    return self.flush_autosave(engine, cfg, false);
                }
                if ctrl && vk == 0x5A && !self.search_focused && self.recording.is_none() && self.info_modal.is_none() && self.manager_page != Some(ManagerPage::Profiles) {
                    return self.perform_undo(engine, cfg);
                }
                if ctrl && vk == 0x46 && self.info_modal.is_none() {
                    self.profile_page.sync_focus(false);
                    self.search_focused = true;
                    if self.w_log as f32 >= NAV_EXPAND_MIN_WINDOW_W {
                        self.navigation_layout.collapsed = false;
                    }
                    self.nav_divider_hovered = false;
                    self.open_combo = None;
                    self.hovered = None;
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                if self.search_focused && self.info_modal.is_none() {
                    if ctrl && vk == 0x56 {
                        if let Some(txt) = read_text_from_clipboard(self.hwnd) {
                            let mut cnt = self.search_query.chars().count();
                            for ch in txt.chars() {
                                if !ch.is_control() && cnt < 48 {
                                    self.search_query.push(ch);
                                    cnt += 1;
                                }
                            }
                            self.search_sel_idx = 0;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                        }
                        return SettingsSideEffect::None;
                    }
                    if vk == 0x08 {
                        if self.search_query.pop().is_some() {
                            self.search_sel_idx = 0;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                        }
                        return SettingsSideEffect::None;
                    }
                    if vk == 0x26 || vk == 0x28 {
                        let lang = Lang::resolve(cfg.language);
                        let matches = Self::search_settings_entries(&self.search_query, lang);
                        if !matches.is_empty() {
                            let len = matches.len();
                            if vk == 0x26 {
                                self.search_sel_idx = if self.search_sel_idx == 0 {
                                    len - 1
                                } else {
                                    self.search_sel_idx - 1
                                };
                            } else {
                                self.search_sel_idx = (self.search_sel_idx + 1) % len;
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                        }
                        return SettingsSideEffect::None;
                    }
                    if vk == 0x0D && !self.search_query.trim().is_empty() {
                        let lang = Lang::resolve(cfg.language);
                        let matches = Self::search_settings_entries(&self.search_query, lang);
                        if !matches.is_empty() {
                            let idx = self.search_sel_idx.min(matches.len() - 1);
                            let entry = &SETTINGS_SEARCH_INDEX[matches[idx]];
                            let title = if lang == Lang::ZhCn {
                                entry.title_zh
                            } else {
                                entry.title_en
                            }
                            .to_string();
                            self.apply_search_jump(entry.tab, title, entry.scroll_bottom, engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                    if vk == VK_ESCAPE.0 {
                        if !self.search_query.is_empty() {
                            self.search_query.clear();
                            self.search_sel_idx = 0;
                        } else {
                            self.search_focused = false;
                        }
                        if self.visible {
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                }
                if vk == VK_ESCAPE.0 {
                    if self.pending_close_confirm {
                        self.pending_close_confirm = false;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.navigation_resize.is_some() {
                        self.cancel_navigation_resize();
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.info_modal.take().is_some() {
                        self.modal_scroll_y = 0.0;
                        self.hovered = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.open_combo.take().is_some() {
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.manager_page.is_some() {
                        self.back_from_manager(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.autosave_pending || self.is_dirty(cfg) {
                        return self.flush_autosave(engine, cfg, true);
                    }
                    self.hide();
                }
                SettingsSideEffect::None
            }
            SettingsEv::Wheel(delta, wx, wy) => {
                self.cursor_in_window = true;
                if self.reorder_drag.is_some() || delta == 0 {
                    return SettingsSideEffect::None;
                }
                self.open_combo = None;
                self.ui_anim.cancel_closing_combo();
                self.last_cursor = (wx, wy);
                let step = -(delta as f32 / 120.0) * 56.0;
                if self.info_modal.is_some() {
                    self.modal_scroll_y = (self.modal_scroll_y + step).clamp(0.0, self.modal_max_scroll);
                    self.render_and_present(engine, cfg);
                    return SettingsSideEffect::None;
                }
                if self.search_popup_rect.map(|r| r.contains(wx, wy)).unwrap_or(false) {
                    return SettingsSideEffect::None;
                }
                let wf = self.w_log as f32;
                let hf = self.h_log as f32;
                let nav_w = self.navigation_width();
                let (nav_top, nav_bottom) = Self::navigation_viewport(hf, nav_w < 100.0);
                let has_preview = self.tab_has_preview(self.tab);
                let insp_w = Self::compute_inspector_w(wf, has_preview);
                let wide_split = insp_w > 0.0;
                let insp_x = wf - insp_w;
                let view_h = (hf
                    - HEADER_H
                    - self.last_err_bar_reserved
                    - if self.pending_close_confirm {
                        self.last_close_bar_reserved
                    } else {
                        0.0
                    })
                .max(1.0);
                let insp_view_h = (hf
                    - HEADER_H
                    - 6.0
                    - if self.pending_close_confirm {
                        self.last_close_bar_reserved
                    } else {
                        0.0
                    })
                .max(1.0);
                if wx < nav_w {
                    let max_s = (self.nav_content_h - (nav_bottom - nav_top)).max(0.0);
                    let next_scroll = (self.nav_scroll_y + step).clamp(0.0, max_s);
                    if next_scroll == self.nav_scroll_y {
                        return SettingsSideEffect::None;
                    }
                    self.nav_scroll_y = next_scroll;
                } else if wide_split && wx >= insp_x {
                    let max_s = (self.inspector_content_h - insp_view_h).max(0.0);
                    self.inspector_scroll_y = (self.inspector_scroll_y + step).clamp(0.0, max_s);
                } else {
                    let max_s = (self.center_content_h - view_h).max(0.0);
                    self.center_scroll_y = (self.center_scroll_y + step).clamp(0.0, max_s);
                }
                self.render_and_present(engine, cfg);
                SettingsSideEffect::None
            }
            SettingsEv::Move(x, y) => {
                self.cursor_in_window = true;
                self.last_cursor = (x, y);
                if self.profile_page.dragging_name() {
                    self.profile_page.move_name_selection(x, engine);
                    if self.visible { self.render_and_present(engine, cfg); }
                    return SettingsSideEffect::None;
                }
                if let Some(resize) = self.navigation_resize {
                    if self.preview_navigation_resize(resize, x) && self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                if self.reorder_drag.is_some() {
                    let lbtn_down = unsafe { (GetKeyState(0x01) as u16 & 0x8000) != 0 };
                    if !lbtn_down {
                        return self.finish_reorder_drag(x, y, engine, cfg);
                    }
                    if let Some(drag) = self.reorder_drag.as_mut() {
                        drag.cursor_y = y;
                        let center_y = y - drag.grab_offset_y + drag.row_h * 0.5;
                        drag.target_idx = Self::compute_reorder_drop_index(
                            center_y,
                            drag.list_top_y,
                            drag.row_pitch,
                            drag.count,
                        );
                    }
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                if let Some(drag_act) = self.dragging_slider.clone() {
                    let lbtn_down = unsafe { (GetKeyState(0x01) as u16 & 0x8000) != 0 };
                    if !lbtn_down {
                        self.dragging_slider = None;
                        self.pending_slider_preview = false;
                        self.last_slider_preview_at = Some(Instant::now());
                        self.detail_zoom = None;
                        self.active_dim_hint = None;
                        if let Some(snap) = self.slider_drag_snapshot.take() {
                            if !snap.approx_eq(cfg) {
                                self.push_undo_snapshot(&snap);
                                self.schedule_autosave();
                            }
                        }
                        self.hovered = self.hits.iter().rposition(|h| h.rect.contains(x, y));
                        if self.visible {
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::ConfigPreview;
                    }
                    if let Some(item) = Self::find_slider_hit(&self.hits, &drag_act).cloned() {
                        let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                        self.apply_slider(&drag_act, frac, cfg);
                        let now = Instant::now();
                        let hit_edge = frac <= 0.001 || frac >= 0.999;
                        let due = hit_edge
                            || self
                                .last_slider_preview_at
                                .map(|t| now.duration_since(t) >= std::time::Duration::from_millis(14))
                                .unwrap_or(true);
                        if due {
                            self.pending_slider_preview = false;
                            self.last_slider_preview_at = Some(now);
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::ConfigPreview;
                        }
                        self.pending_slider_preview = true;
                        self.ensure_anim_timer();
                        return SettingsSideEffect::None;
                    }
                    return SettingsSideEffect::None;
                }
                let in_preview = self.preview_zone.map(|z| z.contains(x, y)).unwrap_or(false);
                if in_preview {
                    self.preview_cursor_x = Some(x);
                    if cfg.magnification_enabled || cfg.hover_bounce_enabled {
                        self.ensure_anim_timer();
                    }
                } else if self.preview_cursor_x.is_some() {
                    self.preview_cursor_x = None;
                    self.ensure_anim_timer();
                }

                let on_divider = self.nav_divider_contains(x, y);
                let divider_changed = self.nav_divider_hovered != on_divider;
                self.nav_divider_hovered = on_divider;
                let nh = if on_divider {
                    None
                } else if self.info_modal.is_some() {
                    let start = self.modal_hit_start.unwrap_or(self.hits.len());
                    self.hits[start..]
                        .iter()
                        .rposition(|h| h.rect.contains(x, y))
                        .map(|rel| start + rel)
                } else if self.search_popup_rect.map(|r| r.contains(x, y)).unwrap_or(false) {
                    let start = self.search_hit_start.unwrap_or(self.hits.len());
                    self.hits[start..]
                        .iter()
                        .rposition(|h| h.rect.contains(x, y))
                        .map(|rel| start + rel)
                } else {
                    self.hits.iter().rposition(|h| h.rect.contains(x, y))
                };
                let undo_pause_changed = self.refresh_undo_toast_pause(Some((x, y)), cfg.animations_enabled);
                if nh != self.hovered || divider_changed || undo_pause_changed {
                    self.hovered = nh;
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Down(x, y, shift) => {
                self.cursor_in_window = true;
                self.last_cursor = (x, y);
                if self.manager_page == Some(ManagerPage::Profiles) && self.profile_page.is_editing()
                    && !self.hits.iter().any(|h| h.act == SettingAct::Profile(pages::profiles::Act::EditName) && h.rect.contains(x,y)) {
                    self.profile_page.sync_focus(false);
                }
                if self.info_modal.is_some() {
                    let in_modal = self
                        .modal_card_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    if !in_modal {
                        self.info_modal = None;
                        self.modal_scroll_y = 0.0;
                        self.pressed = None;
                        self.pressed_act = None;
                        self.hovered = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    let start = self.modal_hit_start.unwrap_or(self.hits.len());
                    if let Some(rel) = self.hits[start..]
                        .iter()
                        .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                    {
                        let idx = start + rel;
                        self.pressed = Some(idx);
                        self.pressed_act = Some(self.hits[idx].act.clone());
                        self.hovered = Some(idx);
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                if self.search_focused {
                    let in_search_popup = self
                        .search_popup_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    let in_search_box = self
                        .search_box_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    if in_search_popup {
                        let start = self.search_hit_start.unwrap_or(self.hits.len());
                        if let Some(rel) = self.hits[start..]
                            .iter()
                            .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                        {
                            let idx = start + rel;
                            self.pressed = Some(idx);
                            self.pressed_act = Some(self.hits[idx].act.clone());
                            self.hovered = Some(idx);
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                    if !in_search_box {
                        let had_popup = self.search_popup_rect.is_some();
                        self.search_focused = false;
                        if had_popup {
                            self.pressed = None;
                            self.pressed_act = None;
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                    }
                }
                if self.open_combo.is_some() {
                    let in_popup = self
                        .open_combo_popup_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    let in_trigger = self
                        .open_combo_trigger_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    if !in_popup && !in_trigger {
                        self.open_combo = None;
                        self.pressed = None;
                        self.pressed_act = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if in_popup {
                        let start = self.popup_hit_start.unwrap_or(self.hits.len());
                        if let Some(rel) = self.hits[start..]
                            .iter()
                            .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                        {
                            let idx = start + rel;
                            self.pressed = Some(idx);
                            self.pressed_act = Some(self.hits[idx].act.clone());
                            self.hovered = Some(idx);
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                }
                if self.nav_divider_contains(x, y) {
                    self.navigation_resize = Some(NavigationResize {
                        original: self.navigation_layout,
                        pointer_x: x,
                        divider_x: self.navigation_width(),
                    });
                    self.nav_divider_hovered = true;
                    self.pressed = None;
                    self.pressed_act = None;
                    self.hovered = None;
                    self.render_and_present(engine, cfg);
                    return SettingsSideEffect::None;
                }
                if let Some(si) = self
                    .hits
                    .iter()
                    .rposition(|h| h.is_slider && h.rect.contains(x, y))
                {
                    let item = self.hits[si].clone();
                    if self.dragging_slider.is_none() {
                        self.slider_drag_snapshot = Some(cfg.clone());
                    }
                    self.dragging_slider = Some(item.act.clone());
                    self.pending_slider_preview = false;
                    self.last_slider_preview_at = Some(Instant::now());
                    self.pressed = None;
                    self.pressed_act = None;
                    self.hovered = None;
                    let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                    self.apply_slider(&item.act, frac, cfg);
                    self.render_and_present(engine, cfg);
                    return SettingsSideEffect::ConfigPreview;
                }
                if let Some(idx) = self.hits.iter().rposition(|h| h.rect.contains(x, y)) {
                    if !self.pending_close_confirm
                        && self.manager_page == Some(ManagerPage::Profiles)
                        && self.hits[idx].act == SettingAct::Profile(pages::profiles::Act::EditName) {
                        self.profile_page.begin_name_selection(x,self.hits[idx].rect,shift,engine);
                        self.pressed = None;
                        self.pressed_act = None;
                        self.hovered = Some(idx);
                        if self.visible { self.render_and_present(engine,cfg); }
                        self.focus_manager_action(SettingAct::Profile(pages::profiles::Act::EditName),cfg);
                        return SettingsSideEffect::None;
                    }
                    if let SettingAct::DragReorder(kind, row_idx) = self.hits[idx].act {
                        if let Some(meta) = self.reorder_list_meta {
                            if meta.kind == kind && meta.count >= 2 && row_idx < meta.count {
                                let row_y = meta.list_top_y + row_idx as f32 * meta.row_pitch;
                                self.reorder_drag = Some(ReorderDragState {
                                    kind,
                                    from_idx: row_idx,
                                    target_idx: row_idx,
                                    count: meta.count,
                                    list_top_y: meta.list_top_y,
                                    row_h: meta.row_h,
                                    row_pitch: meta.row_pitch,
                                    row_x: meta.row_x,
                                    row_w: meta.row_w,
                                    grab_offset_y: (y - row_y).clamp(0.0, meta.row_h),
                                    cursor_y: y,
                                });
                                self.pressed = None;
                                self.pressed_act = None;
                                self.hovered = None;
                                self.render_and_present(engine, cfg);
                                return SettingsSideEffect::None;
                            }
                        }
                    }
                    self.pressed = Some(idx);
                    self.pressed_act = Some(self.hits[idx].act.clone());
                    self.hovered = Some(idx);
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Up(x, y) => {
                self.cursor_in_window = true;
                self.last_cursor = (x, y);
                if self.profile_page.dragging_name() {
                    self.profile_page.move_name_selection(x,engine);
                    self.profile_page.end_name_selection();
                    if self.visible { self.render_and_present(engine,cfg); }
                    return SettingsSideEffect::None;
                }
                if let Some(resize) = self.navigation_resize.take() {
                    self.preview_navigation_resize(resize, x);
                    self.nav_divider_hovered = self.nav_divider_contains(x, y);
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                let prev_pressed = self.pressed.take();
                let prev_pressed_act = self.pressed_act.take();
                if self.reorder_drag.is_some() {
                    return self.finish_reorder_drag(x, y, engine, cfg);
                }
                if self.dragging_slider.take().is_some() {
                    self.pending_slider_preview = false;
                    self.last_slider_preview_at = Some(Instant::now());
                    self.detail_zoom = None;
                    self.active_dim_hint = None;
                    if let Some(snap) = self.slider_drag_snapshot.take() {
                        if !snap.approx_eq(cfg) {
                            self.push_undo_snapshot(&snap);
                            self.schedule_autosave();
                        }
                    }
                    self.hovered = self.hits.iter().rposition(|h| h.rect.contains(x, y));
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::ConfigPreview;
                }
                let popup_hit = if self.info_modal.is_some() {
                    let start = self.modal_hit_start.unwrap_or(self.hits.len());
                    let found = self.hits[start..]
                        .iter()
                        .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                        .map(|rel| start + rel);
                    if found.is_none() {
                        if prev_pressed.is_some() && self.visible {
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                    found
                } else if self.open_combo.is_some() {
                    let in_popup = self
                        .open_combo_popup_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    if in_popup {
                        let start = self.popup_hit_start.unwrap_or(self.hits.len());
                        let found = self.hits[start..]
                            .iter()
                            .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                            .map(|rel| start + rel);
                        if found.is_none() {
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        found
                    } else {
                        self.hits
                            .iter()
                            .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                    }
                } else if self.search_popup_rect.map(|r| r.contains(x, y)).unwrap_or(false) {
                    let start = self.search_hit_start.unwrap_or(self.hits.len());
                    self.hits[start..]
                        .iter()
                        .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                        .map(|rel| start + rel)
                } else {
                    self.hits
                        .iter()
                        .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                };
                if let Some(idx) = popup_hit
                {
                    let act = self.hits[idx].act.clone();
                    if prev_pressed_act.as_ref() != Some(&act) {
                        self.hovered = Some(idx);
                        if self.visible {
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                    return self.handle_event(SettingsEv::ActivateHit(idx), engine, cfg);
                }
                if prev_pressed.is_some() && self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::ActivateHit(idx) => {
                    let Some(act) = self.hits.get(idx).map(|h| h.act.clone()) else {return SettingsSideEffect::None};
                    let before_cfg = cfg.clone();
                    let prev_recording = self.recording.take();
                    if !matches!(act, SettingAct::ToggleCombo(_)) {
                        self.open_combo = None;
                    }
                    let mut preview_notif_sound = false;
                    match act {
                        SettingAct::Close => {
                            self.open_combo = None;
                            if self.autosave_pending || self.is_dirty(cfg) {
                                return self.flush_autosave(engine, cfg, true);
                            }
                            self.hide();
                            return SettingsSideEffect::None;
                        }
                        SettingAct::SaveDraft => {
                            return self.flush_autosave(engine, cfg, false);
                        }
                        SettingAct::Undo => {
                            return self.perform_undo(engine, cfg);
                        }
                        SettingAct::NotifSubTab(sub) => {
                            self.notif_sub_tab = sub;
                            if self.live_panel_preview != self.live_preview_kind_for() {
                                self.live_panel_preview = None;
                            }
                            self.center_scroll_y = 0.0;
                            self.inspector_scroll_y = 0.0;
                            self.open_combo = None;
                            self.ui_anim.trigger_page_enter(cfg.animations_enabled);
                            if cfg.animations_enabled {
                                self.ensure_anim_timer();
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::NotifPreviewSample(sample) => {
                            self.notif_preview_sample = sample;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            if self.notif_preview_pinned {
                                return SettingsSideEffect::SetPinnedNotifPreview {
                                    pinned: true,
                                    otp: sample == NotifPreviewSample::Otp,
                                };
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::TogglePinNotifPreview => {
                            self.notif_preview_pinned = !self.notif_preview_pinned;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::SetPinnedNotifPreview {
                                pinned: self.notif_preview_pinned,
                                otp: self.notif_preview_sample == NotifPreviewSample::Otp,
                            };
                        }
                        SettingAct::ToggleLivePanelPreview => {
                            let next = match self.live_preview_kind_for() {
                                Some(kind) if self.live_panel_preview == Some(kind) => None,
                                Some(kind) => Some(kind),
                                None => None,
                            };
                            self.live_panel_preview = next;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::SetLivePanelPreview(next);
                        }
                        SettingAct::ToggleAccordion(acc_id) => {
                            if !self.expanded_accordions.insert(acc_id) {
                                self.expanded_accordions.remove(&acc_id);
                            }
                            if cfg.animations_enabled {
                                self.ensure_anim_timer();
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::RevertDraft => {
                            self.reorder_drag = None;
                            if let Some(ref base) = self.saved_baseline {
                                *cfg = base.clone();
                                self.apply_material_if_needed(cfg.is_dark());
                            }
                            self.save_error_msg = None;
                            self.pending_close_confirm = false;
                            self.clamp_scrolls_for_current_viewport();
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::ConfigPreview;
                        }
                        SettingAct::SaveAndClose => {
                            return self.apply_commit_outcome(engine, cfg, true);
                        }
                        SettingAct::DiscardAndClose => {
                            self.reorder_drag = None;
                            if let Some(ref base) = self.saved_baseline {
                                *cfg = base.clone();
                                self.last_mat_sig.set(None);
                            }
                            self.save_error_msg = None;
                            self.pending_close_confirm = false;
                            self.hide();
                            return SettingsSideEffect::ConfigPreview;
                        }
                        SettingAct::CancelCloseConfirm => {
                            self.pending_close_confirm = false;
                            let vh_i = (self.h_log as f32 - HEADER_H).max(1.0);
                            let vh_c = (self.h_log as f32 - HEADER_H - self.last_err_bar_reserved).max(1.0);
                            self.center_scroll_y = self
                                .center_scroll_y
                                .clamp(0.0, (self.center_content_h - vh_c).max(0.0));
                            self.inspector_scroll_y = self
                                .inspector_scroll_y
                                .clamp(0.0, (self.inspector_content_h - vh_i).max(0.0));
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::Minimize => {
                            unsafe {
                                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleMaximize => {
                            unsafe {
                                let zoomed = IsZoomed(self.hwnd).as_bool();
                                let _ = ShowWindow(
                                    self.hwnd,
                                    if zoomed { SW_RESTORE } else { SW_MAXIMIZE },
                                );
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::Tab(tb) => {
                            self.leave_manager();
                            self.tab = tb;
                            if self.live_panel_preview != self.live_preview_kind_for() {
                                self.live_panel_preview = None;
                            }
                            self.open_combo = None;
                            self.ui_anim.clear_page_controls();
                            self.info_modal = None;
                            self.reorder_drag = None;
                            self.modal_scroll_y = 0.0;
                            self.center_scroll_y = 0.0;
                            self.inspector_scroll_y = 0.0;
                            self.hovered = None;
                            self.detail_zoom = None;
                            self.preview_cursor_x = None;
                            self.preview_hover_slot = None;
                            if tb == SettingsTab::AutoHide {
                                self.running_exes = crate::native::list_running_app_exes();
                            } else if tb == SettingsTab::MultiMonitor || tb == SettingsTab::Shape || tb == SettingsTab::About {
                                self.monitors_cache = enumerate_monitors();
                            } else if tb == SettingsTab::Ime {
                                self.refresh_ime_profiles_cache(cfg);
                                self.ime_feedback = None;
                            }
                            if tb == SettingsTab::Updates {
                                self.maybe_auto_check_updates(cfg);
                            }
                            self.ui_anim.trigger_page_enter(cfg.animations_enabled);
                            if cfg.animations_enabled {
                                self.ensure_anim_timer();
                            }
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleCombo(id) => {
                            self.open_combo = if self.open_combo == Some(id) {
                                None
                            } else {
                                Some(id)
                            };
                            if cfg.animations_enabled {
                                self.ensure_anim_timer();
                            }
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::PreviewIcon(i) => {
                            if i < self.preview_bounce_phase.len() {
                                self.preview_bounce_phase[i] = 1.0;
                                self.ensure_anim_timer();
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ReplayCurve => {
                            self.curve_play_t = Some(0.0);
                            self.ensure_anim_timer();
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::DemoPopup => {
                            self.popup_demo_active = true;
                            self.popup_demo_hold = 0.0;
                            self.popup_demo_spring.snap(0.0);
                            self.popup_demo_spring.set_target(1.0);
                            self.ensure_anim_timer();
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ReplayAlertDemo => {
                            self.alert_demo_started = Some(Instant::now());
                            self.ensure_anim_timer();
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ManageProfiles => return self.enter_manager(ManagerPage::Profiles, engine, cfg),
                        SettingAct::ManageComponents => return self.enter_manager(ManagerPage::Components, engine, cfg),
                        SettingAct::BackFromManager => {
                            self.back_from_manager(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::Profile(act) if self.manager_page == Some(ManagerPage::Profiles) => {
                            return self.activate_profile_action(act, engine, cfg);
                        }
                        SettingAct::Component(act) if self.manager_page == Some(ManagerPage::Components) => {
                            return self.component_page.activate(act);
                        }
                        SettingAct::Profile(_) | SettingAct::Component(_) => return SettingsSideEffect::None,
                        SettingAct::ToggleRunAsAdmin => {
                            if !crate::native::is_current_process_elevated() {
                                return SettingsSideEffect::SetRunAsAdmin(true);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::BarStyle(bs) => cfg.bar_style = bs,
                        SettingAct::BarEdge(be) => cfg.bar_edge = be,
                        SettingAct::IconAlign(ia) => cfg.icon_align = ia,
                        SettingAct::Theme(tm) => {
                            cfg.theme_mode = tm;
                            self.apply_material_if_needed(cfg.is_dark());
                        }
                        SettingAct::Material(m) => {
                            if cfg.material != m {
                                cfg.apply_material_preset(m);
                            }
                        }
                        SettingAct::ToggleFlyoutMaterialIndependent => {
                            cfg.flyout_material_independent = !cfg.flyout_material_independent;
                        }
                        SettingAct::FlyoutMaterial(m) => {
                            if cfg.flyout_material != m {
                                cfg.apply_flyout_material_preset(m);
                            }
                        }
                        SettingAct::GlassTint(gt) => cfg.glass_tint = gt,
                        SettingAct::SolidPreset(sp) => cfg.solid_color_preset = sp,
                        SettingAct::ToggleLiquidSpecular => {
                            cfg.liquid_specular = !cfg.liquid_specular
                        }
                        SettingAct::ToggleDockAutoWidth => {
                            cfg.dock_auto_width = !cfg.dock_auto_width
                        }
                        SettingAct::ToggleZoom => {
                            cfg.magnification_enabled = !cfg.magnification_enabled
                        }
                        SettingAct::ToggleZoomSecondary => {
                            cfg.secondary_magnification_enabled = !cfg.secondary_magnification_enabled
                        }
                        SettingAct::DockPreset(p) => {
                            cfg.dock_anim_preset = p;
                            let (resp, bounce) = p.default_params();
                            cfg.spring_response = resp;
                            cfg.spring_bounce = bounce;
                            self.curve_play_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::ToggleHoverBounce => {
                            cfg.hover_bounce_enabled = !cfg.hover_bounce_enabled;
                            if cfg.hover_bounce_enabled {
                                self.hover_bounce_demo_sec = 1.8;
                                self.preview_hover_phase_sec = 0.0;
                                self.ensure_anim_timer();
                            } else {
                                self.hover_bounce_demo_sec = 0.0;
                            }
                        }
                        SettingAct::WinAnim(wa) => {
                            cfg.window_anim_style = wa;
                            self.win_anim_demo_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::ToggleAnimations => {
                            cfg.animations_enabled = !cfg.animations_enabled
                        }
                        SettingAct::ToggleBounce => {
                            cfg.launch_bounce = !cfg.launch_bounce;
                            if cfg.launch_bounce && self.preview_bounce_phase.len() > 1 {
                                self.preview_bounce_phase[1] = 1.0;
                                self.ensure_anim_timer();
                            }
                        }
                        SettingAct::NotificationIconEffect(effect) => {
                            cfg.notification_icon_effect = effect;
                            self.alert_demo_started = Some(Instant::now());
                            self.ensure_anim_timer();
                        }
                        SettingAct::TaskbarAlertStyle(style) => {
                            cfg.taskbar_alert_style = style;
                            self.alert_demo_started = Some(Instant::now());
                            self.ensure_anim_timer();
                        }
                        SettingAct::TrayNotificationEffect(effect) => {
                            cfg.tray_notification_effect = effect;
                            self.alert_demo_started = Some(Instant::now());
                            self.ensure_anim_timer();
                        }
                        SettingAct::ToggleThumbs => cfg.show_thumbnails = !cfg.show_thumbnails,
                        SettingAct::ToggleAeroPeek => cfg.aero_peek_enabled = !cfg.aero_peek_enabled,
                        SettingAct::MiddleClickApp(act) => cfg.taskbar_middle_click = act,
                        SettingAct::MultiWindowClickApp(act) => cfg.taskbar_multi_window_click = act,
                        SettingAct::ToggleMiddleClickThumbClose => {
                            cfg.middle_click_thumb_close = !cfg.middle_click_thumb_close
                        }
                        SettingAct::ToggleMiddleClickQsMute => {
                            cfg.middle_click_qs_mute = !cfg.middle_click_qs_mute
                        }
                        SettingAct::ToggleConfirmEndTask => {
                            cfg.confirm_end_task = !cfg.confirm_end_task
                        }
                        SettingAct::ToggleFullscreenAvoid => {
                            cfg.fullscreen_avoidance = !cfg.fullscreen_avoidance
                        }
                        SettingAct::ToggleAutoHide => {
                            let next = if cfg.is_auto_hide_active() {
                                AutoHideMode::Never
                            } else {
                                AutoHideMode::Always
                            };
                            cfg.set_auto_hide_mode(next);
                        }
                        SettingAct::AutoHideMode(mode) => cfg.set_auto_hide_mode(mode),
                        SettingAct::MaximizedBarStyle(style) => cfg.maximized_bar_style = style,
                        SettingAct::RemoteCompatMode(mode) => cfg.remote_compat_mode = mode,
                        SettingAct::ToggleGameModeSuspendHooks => {
                            cfg.game_mode_suspend_hooks = !cfg.game_mode_suspend_hooks
                        }
                        SettingAct::ToggleAutoHideWakeOnWinKey => {
                            cfg.auto_hide_wake_on_win_key = !cfg.auto_hide_wake_on_win_key
                        }
                        SettingAct::AddExcludedApp(exe) => {
                            let low = exe.to_lowercase();
                            if !cfg.auto_hide_excluded_apps.iter().any(|x| x == &low) {
                                cfg.auto_hide_excluded_apps.push(low);
                            }
                        }
                        SettingAct::RemoveExcludedApp(exe) => {
                            cfg.auto_hide_excluded_apps.retain(|x| x != &exe);
                        }
                        SettingAct::RefreshRunningExes => {
                            self.running_exes = crate::native::list_running_app_exes();
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleCustomStart => {
                            cfg.custom_start_menu = !cfg.custom_start_menu;
                            if cfg.custom_start_menu {
                                cfg.hotkeys.intercept_win_key = true;
                            }
                        }
                        SettingAct::StartCols(c) => cfg.start_pinned_cols = c,
                        SettingAct::StartRows(r) => cfg.start_pinned_rows = r,
                        SettingAct::StartMenuLayoutMode(m) => cfg.start_menu_layout = m,
                        SettingAct::StartDefaultAllApps(v) => cfg.start_default_all_apps = v,
                        SettingAct::StartAllAppsGrid(v) => cfg.start_all_apps_grid = v,
                        SettingAct::ToggleStartHighlightNewApps => {
                            cfg.start_highlight_new_apps = !cfg.start_highlight_new_apps
                        }
                        SettingAct::StartNewAppDays(d) => cfg.start_new_app_days = d.clamp(1, 30),
                        SettingAct::ToggleStartShowRecent => {
                            cfg.start_show_recent = !cfg.start_show_recent
                        }
                        SettingAct::ToggleStartShowRecentFiles => {
                            cfg.start_show_recent_files = !cfg.start_show_recent_files
                        }
                        SettingAct::ToggleStartShowSearchBar => {
                            cfg.start_show_search_bar = !cfg.start_show_search_bar
                        }
                        SettingAct::ToggleStartShowAccountName => {
                            cfg.start_show_account_name = !cfg.start_show_account_name
                        }
                        SettingAct::ToggleStartShowFooterFolders => {
                            cfg.start_show_footer_folders = !cfg.start_show_footer_folders
                        }
                        SettingAct::NotifBadgeStyleMode(m) => cfg.notif_badge_style = m,
                        SettingAct::ToggleNotifGroupByApp => {
                            cfg.notif_group_by_app = !cfg.notif_group_by_app
                        }
                        SettingAct::ToggleNotifExpandGroupsDefault => {
                            cfg.notif_expand_groups_default = !cfg.notif_expand_groups_default
                        }
                        SettingAct::ToggleNotifShowImages => {
                            cfg.notif_show_images = !cfg.notif_show_images
                        }
                        SettingAct::NotifHistoryLimit(n) => {
                            cfg.notif_history_limit = if n == 0 {
                                0
                            } else {
                                n.clamp(
                                    crate::config::MIN_NOTIF_HISTORY_LIMIT,
                                    crate::config::MAX_NOTIF_HISTORY_LIMIT,
                                )
                            };
                        }
                        SettingAct::ToggleNotifTakeover => {
                            cfg.notif_takeover_enabled = !cfg.notif_takeover_enabled;
                        }
                        SettingAct::NotifTakeoverMode(m) => {
                            cfg.notif_takeover_mode = m;
                        }
                        SettingAct::ToggleNotifTakeoverSound => {
                            cfg.notif_takeover_play_sound = !cfg.notif_takeover_play_sound;
                        }
                        SettingAct::NotifSoundPreset(p) => {
                            cfg.notif_takeover_sound_preset = p;
                            if p != NotifSoundPreset::Custom
                                || !cfg.notif_takeover_custom_sound_path.trim().is_empty()
                            {
                                preview_notif_sound = true;
                            }
                        }
                        SettingAct::PreviewNotifSound => {
                            return SettingsSideEffect::PreviewNotifSound;
                        }
                        SettingAct::PickCustomNotifSound => {
                            return SettingsSideEffect::PickCustomNotifSound;
                        }
                        SettingAct::ToggleNotifTakeoverImFlash => {
                            cfg.notif_takeover_im_flash = !cfg.notif_takeover_im_flash;
                        }
                        SettingAct::NotifBannerPreset(p) => {
                            cfg.notif_banner_preset = p;
                            if p == NotifBannerPreset::DynamicIsland
                                && cfg.notif_banner_position == NotifBannerPosition::TopRight
                            {
                                cfg.notif_banner_position = NotifBannerPosition::TopCenter;
                            } else if p == NotifBannerPreset::FluentGlass
                                && cfg.notif_banner_position == NotifBannerPosition::TopCenter
                            {
                                cfg.notif_banner_position = NotifBannerPosition::TopRight;
                            }
                            self.notif_motion_demo_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::NotifBannerPosition(p) => {
                            cfg.notif_banner_position = p;
                            self.notif_motion_demo_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::NotifBannerScreen(sc) => {
                            cfg.notif_banner_screen = sc;
                        }
                        SettingAct::NotifBannerMaterial(m) => {
                            cfg.notif_banner_material = m;
                        }
                        SettingAct::NotifBannerColorMode(c) => {
                            cfg.notif_banner_color_mode = c;
                        }
                        SettingAct::NotifBannerMotion(m) => {
                            cfg.notif_banner_motion = m;
                            self.notif_motion_demo_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::NotifBannerFullscreen(f) => {
                            cfg.notif_banner_fullscreen = f;
                        }
                        SettingAct::NotifBannerCustomBgRgb(rgb) => {
                            cfg.notif_banner_custom_bg_rgb = rgb;
                            cfg.notif_banner_color_mode = NotifBannerColorMode::Custom;
                        }
                        SettingAct::NotifBannerCustomAccentRgb(rgb) => {
                            cfg.notif_banner_custom_accent_rgb = rgb;
                            cfg.notif_banner_color_mode = NotifBannerColorMode::Custom;
                        }
                        SettingAct::NotifBannerCustomTextRgb(rgb) => {
                            cfg.notif_banner_custom_text_rgb = rgb;
                            cfg.notif_banner_color_mode = NotifBannerColorMode::Custom;
                        }
                        SettingAct::ToggleNotifBannerSquircle => {
                            cfg.notif_banner_squircle = !cfg.notif_banner_squircle;
                        }
                        SettingAct::ToggleNotifBannerOtpDetect => {
                            cfg.notif_banner_otp_detect = !cfg.notif_banner_otp_detect;
                        }
                        SettingAct::ToggleNotifBannerShowActions => {
                            cfg.notif_banner_show_actions = !cfg.notif_banner_show_actions;
                        }
                        SettingAct::ToggleNotifBannerShowImages => {
                            cfg.notif_banner_show_images = !cfg.notif_banner_show_images;
                        }
                        SettingAct::RemoveNotifBlockedApp(app) => {
                            cfg.notif_banner_blocked_apps
                                .retain(|a| !a.eq_ignore_ascii_case(&app));
                        }
                        SettingAct::TestNotifBanner { otp } => {
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::TestNotifBanner { otp };
                        }
                        SettingAct::ToggleClockShowDate => {
                            cfg.clock_show_date = !cfg.clock_show_date
                        }
                        SettingAct::ToggleClockSingleLine => {
                            cfg.clock_single_line = !cfg.clock_single_line
                        }
                        SettingAct::CalendarPanelLayoutMode(m) => cfg.calendar_panel_layout = m,
                        SettingAct::ToggleCalendarClockHeader => {
                            cfg.calendar_show_clock_header = !cfg.calendar_show_clock_header
                        }
                        SettingAct::ClockTimeFmt(fmt) => {
                            cfg.show_clock_seconds = fmt.contains("ss");
                            cfg.clock_time_format = fmt;
                        }
                        SettingAct::ClockDateFmt(fmt) => cfg.clock_date_format = fmt,
                        SettingAct::ToggleCalendarAnalogClock => {
                            cfg.calendar_show_analog_clock = !cfg.calendar_show_analog_clock
                        }
                        SettingAct::CalendarWeekStart(d) => cfg.calendar_week_start = d % 7,
                        SettingAct::CalendarMonthMode(m) => cfg.calendar_month_mode = m,
                        SettingAct::ToggleCalendarWeekNumbers => {
                            cfg.calendar_show_week_numbers = !cfg.calendar_show_week_numbers
                        }
                        SettingAct::ToggleCalendarHighlightWeekends => {
                            cfg.calendar_highlight_weekends = !cfg.calendar_highlight_weekends
                        }
                        SettingAct::ToggleCalendarHolidays => {
                            cfg.calendar_show_holidays = !cfg.calendar_show_holidays
                        }
                        SettingAct::ToggleCalendarLunar => {
                            cfg.calendar_show_lunar = !cfg.calendar_show_lunar
                        }
                        SettingAct::ToggleBarSearch => cfg.show_bar_search = !cfg.show_bar_search,
                        SettingAct::ToggleCustomSearch => {
                            cfg.custom_search = !cfg.custom_search;
                            if cfg.custom_search {
                                cfg.hotkeys.intercept_win_s = true;
                            }
                        }
                        SettingAct::ToggleBarTaskView => {
                            cfg.show_bar_task_view = !cfg.show_bar_task_view
                        }
                        SettingAct::ToggleCustomTaskView => {
                            cfg.custom_task_view = !cfg.custom_task_view;
                            if cfg.custom_task_view {
                                cfg.hotkeys.intercept_win_tab = true;
                            }
                        }
                        SettingAct::TrayOverflowLayoutMode(m) => cfg.tray_overflow_layout = m,
                        SettingAct::ToggleTrayOverflowScroll => {
                            cfg.tray_overflow_scrollable = !cfg.tray_overflow_scrollable
                        }
                        SettingAct::ToggleBarWifi => cfg.show_bar_wifi = !cfg.show_bar_wifi,
                        SettingAct::ToggleBarBt => cfg.show_bar_bluetooth = !cfg.show_bar_bluetooth,
                        SettingAct::ToggleBarVol => cfg.show_bar_volume = !cfg.show_bar_volume,
                        SettingAct::ToggleScrollVolume => {
                            cfg.scroll_volume_enabled = !cfg.scroll_volume_enabled
                        }
                        SettingAct::ToggleBarBat => cfg.show_bar_battery = !cfg.show_bar_battery,
                        SettingAct::ToggleBarIme => cfg.show_bar_ime = !cfg.show_bar_ime,
                        SettingAct::ToggleBarNotif => {
                            cfg.show_bar_notifications = !cfg.show_bar_notifications
                        }
                        SettingAct::ToggleSysMonitor => cfg.show_sys_monitor = !cfg.show_sys_monitor,
                        SettingAct::ToggleMonitorMetric(mk) => {
                            toggle_metric_grouped(&mut cfg.sys_monitor_metrics, mk);
                        }
                        SettingAct::ToggleMonitorColored => {
                            cfg.sys_monitor_colored = !cfg.sys_monitor_colored
                        }
                        SettingAct::ToggleMonitorHighAlert => {
                            cfg.sys_monitor_high_alert = !cfg.sys_monitor_high_alert
                        }
                        SettingAct::SetMonitorHighThreshold(t) => {
                            cfg.sys_monitor_high_threshold = t.clamp(60, 95)
                        }
                        SettingAct::SetMonitorNetBits(b) => cfg.sys_monitor_net_bits = b,
                        SettingAct::MonitorLayout(l) => cfg.sys_monitor_layout = l,
                        SettingAct::MonitorInterval(ms) => cfg.sys_monitor_interval_ms = ms,
                        SettingAct::ToggleDndSetting => cfg.dnd_enabled = !cfg.dnd_enabled,
                        SettingAct::ToggleUnsupportedBrightness => {
                            cfg.show_unsupported_brightness = !cfg.show_unsupported_brightness
                        }
                        SettingAct::MmMode(m) => cfg.multi_monitor_mode = m,
                        SettingAct::WinScope(ws) => cfg.window_scope = ws,
                        SettingAct::OverflowMode(om) => cfg.overflow_mode = om,
                        SettingAct::SearchScope(sc) => cfg.search_scope = sc,
                        SettingAct::TaskViewScope(sc) => cfg.task_view_scope = sc,
                        SettingAct::TrayScope(sc) => cfg.tray_scope = sc,
                        SettingAct::SysMonitorScope(sc) => cfg.sys_monitor_scope = sc,
                        SettingAct::ImeScope(sc) => cfg.ime_scope = sc,
                        SettingAct::QsScope(sc) => cfg.qs_scope = sc,
                        SettingAct::ClockScope(sc) => cfg.clock_scope = sc,
                        SettingAct::NotifScope(sc) => cfg.notif_scope = sc,
                        SettingAct::ShowDesktopScope(sc) => cfg.show_desktop_scope = sc,
                        SettingAct::ToggleTile(tk) => {
                            if cfg.quick_tiles.contains(&tk) {
                                if cfg.quick_tiles.len() > 1 {
                                    cfg.quick_tiles.retain(|&x| x != tk);
                                }
                            } else {
                                cfg.quick_tiles.push(tk);
                            }
                        }
                        SettingAct::Language(lp) => cfg.language = lp,
                        SettingAct::SettingsDensity(d) => cfg.settings_density = d,
                        SettingAct::ToggleAutostart => {
                            cfg.autostart = !cfg.autostart;
                        }
                        SettingAct::ToggleHideNative => {
                            cfg.hide_native_taskbar = !cfg.hide_native_taskbar
                        }
                        SettingAct::ToggleWinA => {
                            cfg.hotkeys.intercept_win_a = !cfg.hotkeys.intercept_win_a
                        }
                        SettingAct::ToggleWinS => {
                            cfg.hotkeys.intercept_win_s = !cfg.hotkeys.intercept_win_s
                        }
                        SettingAct::ToggleWinTab => {
                            cfg.hotkeys.intercept_win_tab = !cfg.hotkeys.intercept_win_tab
                        }
                        SettingAct::ToggleWinKey => {
                            cfg.hotkeys.intercept_win_key = !cfg.hotkeys.intercept_win_key
                        }
                        SettingAct::ToggleWinN => {
                            cfg.hotkeys.intercept_win_n = !cfg.hotkeys.intercept_win_n
                        }
                        SettingAct::ToggleWinSpace => {
                            cfg.hotkeys.intercept_win_space = !cfg.hotkeys.intercept_win_space
                        }
                        SettingAct::ToggleEmergency => {
                            cfg.hotkeys.emergency_restore_hotkey =
                                !cfg.hotkeys.emergency_restore_hotkey
                        }
                        SettingAct::RefreshImeProfiles => {
                            self.refresh_ime_profiles_cache(cfg);
                            self.ime_feedback = None;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ActivateImeProfile(idx) => {
                            let s = strings(Lang::resolve(cfg.language));
                            if let Some(prof) = self.ime_profiles_cache.get(idx).cloned() {
                                let ok = activate_ime_profile_by_ref(&prof);
                                self.refresh_ime_profiles_cache(cfg);
                                self.ime_feedback = if ok {
                                    None
                                } else {
                                    Some((
                                        format!("{} ({})", s.ime_switch_to, prof.description),
                                        true,
                                    ))
                                };
                                if self.visible {
                                    self.render_and_present(engine, cfg);
                                }
                                return SettingsSideEffect::ImeProfilesChanged;
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleImeProfileEnabled(idx) => {
                            let s = strings(Lang::resolve(cfg.language));
                            if let Some(prof) = self.ime_profiles_cache.get(idx).cloned() {
                                let want = !prof.enabled;
                                if !want && self.ime_profiles_cache.iter().filter(|p| p.enabled).count() <= 1 {
                                    self.ime_feedback = Some((s.ime_last_enabled_guard.to_string(), true));
                                    if self.visible {
                                        self.render_and_present(engine, cfg);
                                    }
                                    return SettingsSideEffect::None;
                                }
                                let ok = set_ime_profile_enabled(&prof, want);
                                self.refresh_ime_profiles_cache(cfg);
                                if ok {
                                    self.ime_feedback = Some((
                                        format!(
                                            "{}: {}",
                                            prof.description,
                                            if want {
                                                if Lang::resolve(cfg.language) == Lang::ZhCn {
                                                    "已启用"
                                                } else {
                                                    "Enabled"
                                                }
                                            } else {
                                                s.ime_status_disabled
                                            }
                                        ),
                                        false,
                                    ));
                                } else {
                                    self.ime_feedback = Some((
                                        format!(
                                            "{}: {}",
                                            prof.description,
                                            if want { "Enable failed" } else { "Disable failed" }
                                        ),
                                        true,
                                    ));
                                }
                                if self.visible {
                                    self.render_and_present(engine, cfg);
                                }
                                return SettingsSideEffect::ImeProfilesChanged;
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleImeProfileWinSpace(idx) => {
                            let lang = Lang::resolve(cfg.language);
                            let zh = lang == Lang::ZhCn;
                            let s = strings(lang);
                            if let Some(prof) = self.ime_profiles_cache.get(idx).cloned() {
                                let hidden_now =
                                    is_ime_hidden_in_win_space(&prof, &cfg.ime_hidden_in_win_space);
                                let want_hidden = !hidden_now;
                                if want_hidden && prof.enabled {
                                    let visible_enabled_cnt = self
                                        .ime_profiles_cache
                                        .iter()
                                        .filter(|p| {
                                            p.enabled
                                                && !is_ime_hidden_in_win_space(
                                                    p,
                                                    &cfg.ime_hidden_in_win_space,
                                                )
                                        })
                                        .count();
                                    if visible_enabled_cnt <= 1 {
                                        self.ime_feedback =
                                            Some((s.ime_win_space_last_guard.to_string(), true));
                                        if self.visible {
                                            self.render_and_present(engine, cfg);
                                        }
                                        return SettingsSideEffect::None;
                                    }
                                }
                                let _ = set_ime_hidden_in_win_space(
                                    &mut cfg.ime_hidden_in_win_space,
                                    &prof,
                                    want_hidden,
                                );
                                let mut msg = if want_hidden {
                                    if zh {
                                        format!(
                                            "{}：已从 Win+Space 隐藏（输入法仍保持启用）",
                                            prof.description
                                        )
                                    } else {
                                        format!(
                                            "{}: Hidden from Win+Space (still enabled in Windows)",
                                            prof.description
                                        )
                                    }
                                } else if zh {
                                    format!("{}：已加入 Win+Space 切换列表", prof.description)
                                } else {
                                    format!("{}: Shown in Win+Space switcher", prof.description)
                                };
                                if want_hidden && !cfg.hotkeys.intercept_win_space {
                                    msg.push_str(if zh {
                                        "；请在「快捷键与接管」中开启接管 Win + Space"
                                    } else {
                                        "; enable Win + Space takeover in Hotkeys for filtering to apply"
                                    });
                                }
                                self.ime_feedback = Some((msg, false));
                            } else {
                                return SettingsSideEffect::None;
                            }
                        }
                        SettingAct::RestartImeProfile(idx) => {
                            let zh = Lang::resolve(cfg.language) == Lang::ZhCn;
                            let Some(prof) = self.ime_profiles_cache.get(idx).cloned() else {
                                return SettingsSideEffect::None;
                            };
                            if self
                                .ime_restarting
                                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                                .is_err()
                            {
                                return SettingsSideEffect::None;
                            }
                            self.ime_feedback = Some((
                                if zh {
                                    format!("正在重启「{}」...", prof.description)
                                } else {
                                    format!("Restarting {}...", prof.description)
                                },
                                false,
                            ));
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            let hwnd_raw = self.hwnd.0 as isize;
                            let flag = Arc::clone(&self.ime_restarting);
                            let slot = Arc::clone(&self.ime_restart_result);
                            let _ = std::thread::Builder::new()
                                .name("batten-ime-restart".into())
                                .spawn(move || {
                                    let outcome = restart_ime_profile(&prof);
                                    let fb = format_ime_restart_feedback(
                                        &prof.description,
                                        &outcome,
                                        zh,
                                    );
                                    if let Ok(mut g) = slot.lock() {
                                        *g = Some(fb);
                                    }
                                    flag.store(false, Ordering::Release);
                                    unsafe {
                                        let _ = PostMessageW(
                                            HWND(hwnd_raw as *mut _),
                                            WM_APP_IME_RESTART_READY,
                                            WPARAM(0),
                                            LPARAM(0),
                                        );
                                    }
                                });
                            return SettingsSideEffect::None;
                        }
                        SettingAct::RestartTextInputService => {
                            let zh = Lang::resolve(cfg.language) == Lang::ZhCn;
                            if self
                                .ime_restarting
                                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                                .is_err()
                            {
                                return SettingsSideEffect::None;
                            }
                            self.ime_feedback = Some((
                                if zh {
                                    "正在重启 Windows 系统输入服务 (ctfmon / TextInputHost)...".to_string()
                                } else {
                                    "Restarting Windows Text Input Service (ctfmon / TextInputHost)...".to_string()
                                },
                                false,
                            ));
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            let hwnd_raw = self.hwnd.0 as isize;
                            let flag = Arc::clone(&self.ime_restarting);
                            let slot = Arc::clone(&self.ime_restart_result);
                            let _ = std::thread::Builder::new()
                                .name("batten-ime-restart".into())
                                .spawn(move || {
                                    let outcome = restart_windows_text_input_service();
                                    let fb = format_text_input_service_restart_feedback(&outcome, zh);
                                    if let Ok(mut g) = slot.lock() {
                                        *g = Some(fb);
                                    }
                                    flag.store(false, Ordering::Release);
                                    unsafe {
                                        let _ = PostMessageW(
                                            HWND(hwnd_raw as *mut _),
                                            WM_APP_IME_RESTART_READY,
                                            WPARAM(0),
                                            LPARAM(0),
                                        );
                                    }
                                });
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleImeProfileDefault(idx) => {
                            if let Some(prof) = self.ime_profiles_cache.get(idx).cloned() {
                                let zh = Lang::resolve(cfg.language) == Lang::ZhCn;
                                let clearing = prof.is_default;
                                let ok = if clearing {
                                    clear_default_ime_override()
                                } else {
                                    set_default_ime_profile(&prof)
                                };
                                self.refresh_ime_profiles_cache(cfg);
                                self.ime_feedback = if ok {
                                    let msg = if clearing {
                                        if zh {
                                            "已取消默认输入法锁定（跟随系统语言列表）".to_string()
                                        } else {
                                            "Cleared default input method override".to_string()
                                        }
                                    } else if zh {
                                        format!("已将「{}」设为系统默认输入法", prof.description)
                                    } else {
                                        format!("Default input method set to {}", prof.description)
                                    };
                                    Some((msg, false))
                                } else {
                                    let msg = if zh {
                                        format!("{}：设置默认输入法失败", prof.description)
                                    } else {
                                        format!("{}: Failed to update default IME", prof.description)
                                    };
                                    Some((msg, true))
                                };
                                if self.visible {
                                    self.render_and_present(engine, cfg);
                                }
                                return SettingsSideEffect::ImeProfilesChanged;
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::DragReorder(_, _) => return SettingsSideEffect::None,
                        SettingAct::OpenSystemUri(uri) => {
                            shell_open_uri_deelevated(uri);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::RecordHotkey(target) => {
                            self.recording = if prev_recording == Some(target) {
                                None
                            } else {
                                Some(target)
                            };
                        }
                        SettingAct::ClearHotkey(target) => match target {
                            RecordTarget::Launcher => cfg.hotkeys.launcher_hotkey = None,
                            RecordTarget::QuickSettings => cfg.hotkeys.qs_hotkey = None,
                        },
                        SettingAct::ApplyRecommendedHotkeys => {
                            cfg.hotkeys = HotkeyConfig::recommended();
                            cfg.custom_start_menu = true;
                            cfg.custom_search = true;
                            cfg.custom_task_view = true;
                        }
                        SettingAct::ClearAllHotkeys => cfg.hotkeys = HotkeyConfig::disabled(),
                        SettingAct::ResetPage(target_tab) => {
                            self.reorder_drag = None;
                            let d = Config::default_for_current_system();
                            match target_tab {
                                SettingsTab::Material => {
                                    cfg.theme_mode = d.theme_mode;
                                    cfg.material = d.material;
                                    cfg.glass_opacity = d.glass_opacity;
                                    cfg.glass_blur = d.glass_blur;
                                    cfg.flyout_material_independent = d.flyout_material_independent;
                                    cfg.flyout_material = d.flyout_material;
                                    cfg.flyout_glass_opacity = d.flyout_glass_opacity;
                                    cfg.flyout_glass_blur = d.flyout_glass_blur;
                                    cfg.glass_refraction = d.glass_refraction;
                                    cfg.glass_tint = d.glass_tint;
                                    cfg.liquid_specular = d.liquid_specular;
                                    cfg.mica_tint_strength = d.mica_tint_strength;
                                    cfg.solid_color_preset = d.solid_color_preset;
                                    cfg.dock_shadow_strength = d.dock_shadow_strength;
                                    cfg.dock_highlight_strength = d.dock_highlight_strength;
                                    self.apply_material_if_needed(cfg.is_dark());
                                }
                                SettingsTab::Shape => {
                                    cfg.bar_style = d.bar_style;
                                    cfg.bar_edge = d.bar_edge;
                                    cfg.icon_align = d.icon_align;
                                    cfg.bar_height = d.bar_height;
                                    cfg.icon_size = d.icon_size;
                                    cfg.icon_gap = d.icon_gap;
                                    cfg.dock_auto_width = d.dock_auto_width;
                                    cfg.dock_corner_radius = d.dock_corner_radius;
                                    cfg.dock_margin = d.dock_margin;
                                    cfg.dock_padding = d.dock_padding;
                                }
                                SettingsTab::Taskbar => {
                                    cfg.magnification_enabled = d.magnification_enabled;
                                    cfg.secondary_magnification_enabled = d.secondary_magnification_enabled;
                                    cfg.dock_anim_preset = d.dock_anim_preset;
                                    cfg.max_zoom_scale = d.max_zoom_scale;
                                    cfg.zoom_radius = d.zoom_radius;
                                    cfg.spring_response = d.spring_response;
                                    cfg.spring_bounce = d.spring_bounce;
                                    cfg.hover_bounce_enabled = d.hover_bounce_enabled;
                                    cfg.hover_bounce_delay_ms = d.hover_bounce_delay_ms;
                                    cfg.hover_bounce_height = d.hover_bounce_height;
                                    cfg.window_anim_style = d.window_anim_style;
                                    cfg.animations_enabled = d.animations_enabled;
                                    cfg.launch_bounce = d.launch_bounce;
                                    cfg.notification_icon_effect = d.notification_icon_effect;
                                    cfg.taskbar_alert_style = d.taskbar_alert_style;
                                    cfg.tray_notification_effect = d.tray_notification_effect;
                                }
                                SettingsTab::Interaction => {
                                    cfg.show_thumbnails = d.show_thumbnails;
                                    cfg.aero_peek_enabled = d.aero_peek_enabled;
                                    cfg.thumb_hover_delay_ms = d.thumb_hover_delay_ms;
                                    cfg.taskbar_middle_click = d.taskbar_middle_click;
                                    cfg.taskbar_multi_window_click = d.taskbar_multi_window_click;
                                    cfg.middle_click_thumb_close = d.middle_click_thumb_close;
                                    cfg.middle_click_qs_mute = d.middle_click_qs_mute;
                                    cfg.confirm_end_task = d.confirm_end_task;
                                }
                                SettingsTab::StartMenu => {
                                    cfg.show_bar_search = d.show_bar_search;
                                    cfg.show_bar_task_view = d.show_bar_task_view;
                                    cfg.start_pinned_cols = d.start_pinned_cols;
                                    cfg.start_pinned_rows = d.start_pinned_rows;
                                    cfg.start_menu_layout = d.start_menu_layout;
                                    cfg.start_default_all_apps = d.start_default_all_apps;
                                    cfg.start_all_apps_grid = d.start_all_apps_grid;
                                    cfg.start_highlight_new_apps = d.start_highlight_new_apps;
                                    cfg.start_new_app_days = d.start_new_app_days;
                                    cfg.start_show_recent = d.start_show_recent;
                                    cfg.start_show_recent_files = d.start_show_recent_files;
                                    cfg.start_show_search_bar = d.start_show_search_bar;
                                    cfg.start_show_account_name = d.start_show_account_name;
                                    cfg.start_show_footer_folders = d.start_show_footer_folders;
                                }
                                SettingsTab::Tray => {
                                    cfg.tray_outer_gap = d.tray_outer_gap;
                                    cfg.tray_inner_gap = d.tray_inner_gap;
                                    cfg.tray_overflow_layout = d.tray_overflow_layout;
                                    cfg.tray_overflow_fixed_count = d.tray_overflow_fixed_count;
                                    cfg.tray_overflow_scrollable = d.tray_overflow_scrollable;
                                }
                                SettingsTab::QuickSettings => {
                                    cfg.quick_tiles = d.quick_tiles;
                                    cfg.show_unsupported_brightness = d.show_unsupported_brightness;
                                    cfg.show_bar_wifi = d.show_bar_wifi;
                                    cfg.show_bar_bluetooth = d.show_bar_bluetooth;
                                    cfg.show_bar_volume = d.show_bar_volume;
                                    cfg.scroll_volume_enabled = d.scroll_volume_enabled;
                                    cfg.show_bar_battery = d.show_bar_battery;
                                }
                                SettingsTab::Clock => {
                                    cfg.clock_time_format = d.clock_time_format;
                                    cfg.clock_date_format = d.clock_date_format;
                                    cfg.show_clock_seconds = d.show_clock_seconds;
                                    cfg.clock_show_date = d.clock_show_date;
                                    cfg.clock_single_line = d.clock_single_line;
                                    cfg.calendar_panel_layout = d.calendar_panel_layout;
                                    cfg.calendar_show_clock_header = d.calendar_show_clock_header;
                                    cfg.calendar_show_analog_clock = d.calendar_show_analog_clock;
                                    cfg.calendar_week_start = d.calendar_week_start;
                                    cfg.calendar_month_mode = d.calendar_month_mode;
                                    cfg.calendar_show_week_numbers = d.calendar_show_week_numbers;
                                    cfg.calendar_highlight_weekends = d.calendar_highlight_weekends;
                                    cfg.calendar_show_holidays = d.calendar_show_holidays;
                                    cfg.calendar_show_lunar = d.calendar_show_lunar;
                                }
                                SettingsTab::Notifications => {
                                    cfg.show_bar_notifications = d.show_bar_notifications;
                                    cfg.dnd_enabled = d.dnd_enabled;
                                    cfg.notif_badge_style = d.notif_badge_style;
                                    cfg.notif_panel_width = d.notif_panel_width;
                                    cfg.notif_group_by_app = d.notif_group_by_app;
                                    cfg.notif_expand_groups_default = d.notif_expand_groups_default;
                                    cfg.notif_show_images = d.notif_show_images;
                                    cfg.notif_history_limit = d.notif_history_limit;
                                    cfg.notif_takeover_enabled = d.notif_takeover_enabled;
                                    cfg.notif_takeover_mode = d.notif_takeover_mode;
                                    cfg.notif_takeover_play_sound = d.notif_takeover_play_sound;
                                    cfg.notif_takeover_sound_preset = d.notif_takeover_sound_preset;
                                    cfg.notif_takeover_custom_sound_path = d.notif_takeover_custom_sound_path;
                                    cfg.notif_takeover_im_flash = d.notif_takeover_im_flash;
                                    cfg.notif_banner_preset = d.notif_banner_preset;
                                    cfg.notif_banner_position = d.notif_banner_position;
                                    cfg.notif_banner_screen = d.notif_banner_screen;
                                    cfg.notif_banner_margin_x = d.notif_banner_margin_x;
                                    cfg.notif_banner_margin_y = d.notif_banner_margin_y;
                                    cfg.notif_banner_width = d.notif_banner_width;
                                    cfg.notif_banner_radius = d.notif_banner_radius;
                                    cfg.notif_banner_squircle = d.notif_banner_squircle;
                                    cfg.notif_banner_material = d.notif_banner_material;
                                    cfg.notif_banner_color_mode = d.notif_banner_color_mode;
                                    cfg.notif_banner_custom_bg_rgb = d.notif_banner_custom_bg_rgb;
                                    cfg.notif_banner_custom_accent_rgb = d.notif_banner_custom_accent_rgb;
                                    cfg.notif_banner_custom_text_rgb = d.notif_banner_custom_text_rgb;
                                    cfg.notif_banner_opacity = d.notif_banner_opacity;
                                    cfg.notif_banner_motion = d.notif_banner_motion;
                                    cfg.notif_banner_duration_ms = d.notif_banner_duration_ms;
                                    cfg.notif_banner_otp_duration_ms = d.notif_banner_otp_duration_ms;
                                    cfg.notif_banner_max_visible = d.notif_banner_max_visible;
                                    cfg.notif_banner_show_actions = d.notif_banner_show_actions;
                                    cfg.notif_banner_show_images = d.notif_banner_show_images;
                                    cfg.notif_banner_otp_detect = d.notif_banner_otp_detect;
                                    cfg.notif_banner_fullscreen = d.notif_banner_fullscreen;
                                    cfg.notif_banner_blocked_apps = d.notif_banner_blocked_apps;
                                }
                                SettingsTab::Monitor => {
                                    cfg.show_sys_monitor = d.show_sys_monitor;
                                    cfg.sys_monitor_metrics = d.sys_monitor_metrics;
                                    cfg.sys_monitor_layout = d.sys_monitor_layout;
                                    cfg.sys_monitor_colored = d.sys_monitor_colored;
                                    cfg.sys_monitor_high_alert = d.sys_monitor_high_alert;
                                    cfg.sys_monitor_high_threshold = d.sys_monitor_high_threshold;
                                    cfg.sys_monitor_net_bits = d.sys_monitor_net_bits;
                                    cfg.sys_monitor_interval_ms = d.sys_monitor_interval_ms;
                                    cfg.sys_monitor_scope = d.sys_monitor_scope;
                                }
                                SettingsTab::Ime => {
                                    cfg.show_bar_ime = d.show_bar_ime;
                                    cfg.show_disabled_imes = d.show_disabled_imes;
                                    cfg.ime_order = d.ime_order;
                                    cfg.ime_hidden_in_win_space = d.ime_hidden_in_win_space;
                                    self.refresh_ime_profiles_cache(cfg);
                                }
                                SettingsTab::AutoHide => {
                                    cfg.set_auto_hide_mode(d.effective_auto_hide_mode());
                                    cfg.maximized_bar_style = d.maximized_bar_style;
                                    cfg.remote_compat_mode = d.remote_compat_mode;
                                    cfg.game_mode_suspend_hooks = d.game_mode_suspend_hooks;
                                    cfg.fullscreen_avoidance = d.fullscreen_avoidance;
                                    cfg.auto_hide_wake_on_win_key = d.auto_hide_wake_on_win_key;
                                    cfg.auto_hide_trigger_px = d.auto_hide_trigger_px;
                                    cfg.auto_hide_show_delay_ms = d.auto_hide_show_delay_ms;
                                    cfg.auto_hide_hide_delay_ms = d.auto_hide_hide_delay_ms;
                                    cfg.auto_hide_excluded_apps = d.auto_hide_excluded_apps;
                                }
                                SettingsTab::MultiMonitor => {
                                    cfg.multi_monitor_mode = d.multi_monitor_mode;
                                    cfg.secondary_magnification_enabled = d.secondary_magnification_enabled;
                                    cfg.window_scope = d.window_scope;
                                    cfg.overflow_mode = d.overflow_mode;
                                    cfg.tray_scope = d.tray_scope;
                                    cfg.sys_monitor_scope = d.sys_monitor_scope;
                                    cfg.ime_scope = d.ime_scope;
                                    cfg.qs_scope = d.qs_scope;
                                    cfg.clock_scope = d.clock_scope;
                                    cfg.notif_scope = d.notif_scope;
                                    cfg.search_scope = d.search_scope;
                                    cfg.task_view_scope = d.task_view_scope;
                                    cfg.show_desktop_scope = d.show_desktop_scope;
                                }
                                SettingsTab::Hotkeys => {
                                    cfg.custom_start_menu = d.custom_start_menu;
                                    cfg.custom_search = d.custom_search;
                                    cfg.custom_task_view = d.custom_task_view;
                                    cfg.hotkeys = d.hotkeys;
                                }
                                SettingsTab::System => {
                                    cfg.language = d.language;
                                    cfg.settings_density = d.settings_density;
                                }
                                SettingsTab::Updates => {
                                    cfg.update_auto_check = d.update_auto_check;
                                    cfg.update_notify_new = d.update_notify_new;
                                    cfg.update_show_notes_after = d.update_show_notes_after;
                                    cfg.update_channel = d.update_channel;
                                    cfg.update_route = d.update_route;
                                    cfg.update_proxy = d.update_proxy.clone();
                                    if let Ok(mut g) = self.update_status.lock() {
                                        *g = UpdateStatus::Idle;
                                    }
                                }
                                SettingsTab::About => {}
                            }
                        }
                        SettingAct::ResetOpacity => {
                            let mut p = Config::default_for_current_system();
                            p.apply_material_preset(cfg.material);
                            cfg.glass_opacity = p.glass_opacity;
                        }
                        SettingAct::ResetGlassBlur => {
                            let mut p = Config::default_for_current_system();
                            p.apply_material_preset(cfg.material);
                            cfg.glass_blur = p.glass_blur;
                        }
                        SettingAct::ResetFlyoutOpacity => {
                            let mut p = Config::default_for_current_system();
                            p.apply_flyout_material_preset(cfg.flyout_material);
                            cfg.flyout_glass_opacity = p.flyout_glass_opacity;
                        }
                        SettingAct::ResetFlyoutGlassBlur => {
                            let mut p = Config::default_for_current_system();
                            p.apply_flyout_material_preset(cfg.flyout_material);
                            cfg.flyout_glass_blur = p.flyout_glass_blur;
                        }
                        SettingAct::ResetMicaTint => {
                            cfg.mica_tint_strength = Config::default_for_current_system().mica_tint_strength
                        }
                        SettingAct::ResetDockShadow => {
                            cfg.dock_shadow_strength = Config::default_for_current_system().dock_shadow_strength
                        }
                        SettingAct::ResetDockHighlight => {
                            let mut p = Config::default_for_current_system();
                            p.apply_material_preset(cfg.material);
                            cfg.dock_highlight_strength = p.dock_highlight_strength;
                        }
                        SettingAct::ResetBarHeight => cfg.bar_height = Config::default_for_current_system().bar_height,
                        SettingAct::ResetIconSize => cfg.icon_size = Config::default_for_current_system().icon_size,
                        SettingAct::ResetIconGap => cfg.icon_gap = Config::default_for_current_system().icon_gap,
                        SettingAct::ResetTrayOuterGap => {
                            cfg.tray_outer_gap = Config::default_for_current_system().tray_outer_gap
                        }
                        SettingAct::ResetTrayInnerGap => {
                            cfg.tray_inner_gap = Config::default_for_current_system().tray_inner_gap
                        }
                        SettingAct::ResetTrayOverflowCount => {
                            cfg.tray_overflow_fixed_count =
                                Config::default_for_current_system().tray_overflow_fixed_count
                        }
                        SettingAct::ResetNotifPanelWidth => {
                            cfg.notif_panel_width =
                                Config::default_for_current_system().notif_panel_width
                        }
                        SettingAct::ResetNotifBannerWidth => {
                            cfg.notif_banner_width =
                                Config::default_for_current_system().notif_banner_width
                        }
                        SettingAct::ResetNotifBannerRadius => {
                            cfg.notif_banner_radius =
                                Config::default_for_current_system().notif_banner_radius
                        }
                        SettingAct::ResetNotifBannerOpacity => {
                            cfg.notif_banner_opacity =
                                Config::default_for_current_system().notif_banner_opacity
                        }
                        SettingAct::ResetNotifBannerDuration => {
                            cfg.notif_banner_duration_ms =
                                Config::default_for_current_system().notif_banner_duration_ms
                        }
                        SettingAct::ResetNotifBannerOtpDuration => {
                            cfg.notif_banner_otp_duration_ms =
                                Config::default_for_current_system().notif_banner_otp_duration_ms
                        }
                        SettingAct::ResetNotifBannerMaxVisible => {
                            cfg.notif_banner_max_visible =
                                Config::default_for_current_system().notif_banner_max_visible
                        }
                        SettingAct::ResetNotifBannerMarginX => {
                            cfg.notif_banner_margin_x =
                                Config::default_for_current_system().notif_banner_margin_x
                        }
                        SettingAct::ResetNotifBannerMarginY => {
                            cfg.notif_banner_margin_y =
                                Config::default_for_current_system().notif_banner_margin_y
                        }
                        SettingAct::ResetDockRadius => {
                            cfg.dock_corner_radius = Config::default_for_current_system().dock_corner_radius
                        }
                        SettingAct::ResetDockMargin => cfg.dock_margin = Config::default_for_current_system().dock_margin,
                        SettingAct::ResetDockPadding => {
                            cfg.dock_padding = Config::default_for_current_system().dock_padding
                        }
                        SettingAct::ResetZoomScale => {
                            cfg.max_zoom_scale = Config::default_for_current_system().max_zoom_scale
                        }
                        SettingAct::ResetZoomRadius => cfg.zoom_radius = Config::default_for_current_system().zoom_radius,
                        SettingAct::ResetSpringResponse => {
                            cfg.spring_response = Config::default_for_current_system().spring_response;
                            self.curve_play_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::ResetSpringBounce => {
                            cfg.spring_bounce = Config::default_for_current_system().spring_bounce;
                            self.curve_play_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::ResetHoverBounceDelay => {
                            cfg.hover_bounce_delay_ms = Config::default_for_current_system().hover_bounce_delay_ms
                        }
                        SettingAct::ResetHoverBounceHeight => {
                            cfg.hover_bounce_height = Config::default_for_current_system().hover_bounce_height
                        }
                        SettingAct::ResetThumbDelay => {
                            cfg.thumb_hover_delay_ms = Config::default_for_current_system().thumb_hover_delay_ms
                        }
                        SettingAct::ResetAutoHideTriggerPx => {
                            cfg.auto_hide_trigger_px = Config::default_for_current_system().auto_hide_trigger_px
                        }
                        SettingAct::ResetAutoHideShowDelay => {
                            cfg.auto_hide_show_delay_ms = Config::default_for_current_system().auto_hide_show_delay_ms
                        }
                        SettingAct::ResetAutoHideHideDelay => {
                            cfg.auto_hide_hide_delay_ms = Config::default_for_current_system().auto_hide_hide_delay_ms
                        }
                        SettingAct::ResetDefaults => {
                            self.reorder_drag = None;
                            let hk = cfg.hotkeys.clone();
                            let auto = cfg.autostart;
                            let lang_p = cfg.language;
                            *cfg = Config::default_for_current_system();
                            cfg.hotkeys = hk;
                            cfg.autostart = auto;
                            cfg.language = lang_p;
                            self.open_combo = None;
                            self.apply_material_if_needed(cfg.is_dark());
                        }
                        SettingAct::RestartApp => {
                            self.hide();
                            return SettingsSideEffect::RestartApp;
                        }
                        SettingAct::RestoreAndExit => {
                            self.hide();
                            return SettingsSideEffect::RestoreAndExit;
                        }
                        SettingAct::ToggleNavCollapse => {
                            self.navigation_layout.collapsed = !self.navigation_layout.collapsed;
                            self.nav_divider_hovered = false;
                            if cfg.animations_enabled {
                                self.ensure_anim_timer();
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::CheckUpdatesNow => {
                            let norm = resolve_update_repo(&cfg.github_repo);
                            start_github_update_check(
                                norm,
                                cfg.update_channel,
                                Lang::resolve(cfg.language),
                                self.hwnd,
                                Arc::clone(&self.update_status),
                            );
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::DownloadUpdate => {
                            let info_opt = self.update_status.lock().ok().and_then(|g| {
                                if let UpdateStatus::Available { info, .. } = &*g {
                                    Some(info.clone())
                                } else {
                                    None
                                }
                            });
                            if let Some(info) = info_opt {
                                start_in_app_update_download(
                                    info,
                                    cfg.update_route,
                                    cfg.update_proxy.clone(),
                                    cfg.update_channel,
                                    Lang::resolve(cfg.language),
                                    self.hwnd,
                                    Arc::clone(&self.update_status),
                                );
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::CancelUpdateDownload => {
                            cancel_update_download();
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::InstallStagedUpdate => {
                            return SettingsSideEffect::InstallStagedUpdate;
                        }
                        SettingAct::InstallLocalUpdate => {
                            return SettingsSideEffect::PickAndInstallLocalUpdate;
                        }
                        SettingAct::OpenUpdateDownload(url)
                        | SettingAct::OpenExternalUrl(url) => {
                            Self::open_allowed_github_url(&url);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleUpdateAutoCheck => {
                            cfg.update_auto_check = !cfg.update_auto_check;
                        }
                        SettingAct::ToggleUpdateNotifyNew => {
                            cfg.update_notify_new = !cfg.update_notify_new;
                        }
                        SettingAct::ToggleUpdateShowNotesAfter => {
                            cfg.update_show_notes_after = !cfg.update_show_notes_after;
                        }
                        SettingAct::UpdateChannel(ch) => {
                            cfg.update_channel = ch;
                            let norm = resolve_update_repo(&cfg.github_repo);
                            start_github_update_check(
                                norm,
                                cfg.update_channel,
                                Lang::resolve(cfg.language),
                                self.hwnd,
                                Arc::clone(&self.update_status),
                            );
                        }
                        SettingAct::UpdateRoute(route) => {
                            cfg.update_route = route;
                        }
                        SettingAct::UpdateProxy(proxy) => {
                            cfg.update_proxy = proxy;
                        }
                        SettingAct::OpenInfoModal(kind) => {
                            self.info_modal = Some(kind);
                            self.modal_scroll_y = 0.0;
                            self.open_combo = None;
                            self.hovered = None;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::CloseInfoModal => {
                            self.info_modal = None;
                            self.modal_scroll_y = 0.0;
                            self.hovered = None;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::CopyDiagnostics => {
                            let summary = Self::format_diagnostics_summary(
                                cfg,
                                Lang::resolve(cfg.language),
                                &self.monitors_cache,
                            );
                            let _ = copy_text_to_clipboard(self.hwnd, &summary);
                            self.copied_diag_until =
                                Some(Instant::now() + std::time::Duration::from_millis(2000));
                            unsafe {
                                let _ = SetTimer(self.hwnd, TIMER_FLASH, 2050, None);
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::OpenConfigFolder => {
                            shell_open_folder(&Config::config_dir());
                            return SettingsSideEffect::None;
                        }
                        SettingAct::JumpToUpdatesAndCheck => {
                            self.leave_manager();
                            self.tab = SettingsTab::Updates;
                            self.open_combo = None;
                            self.info_modal = None;
                            self.reorder_drag = None;
                            self.modal_scroll_y = 0.0;
                            self.center_scroll_y = 0.0;
                            self.inspector_scroll_y = 0.0;
                            self.hovered = None;
                            let norm = resolve_update_repo(&cfg.github_repo);
                            start_github_update_check(
                                norm,
                                cfg.update_channel,
                                Lang::resolve(cfg.language),
                                self.hwnd,
                                Arc::clone(&self.update_status),
                            );
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::FocusSettingsSearch => {
                            self.search_focused = true;
                            self.navigation_layout.collapsed = false;
                            self.nav_divider_hovered = false;
                            self.open_combo = None;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ClearSettingsSearch => {
                            self.search_query.clear();
                            self.search_sel_idx = 0;
                            self.search_focused = true;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::JumpToSearchResult(tb, title, scroll_bottom) => {
                            self.apply_search_jump(tb, title, scroll_bottom, engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::Opacity
                        | SettingAct::GlassBlur
                        | SettingAct::FlyoutOpacity
                        | SettingAct::FlyoutGlassBlur
                        | SettingAct::MicaTint
                        | SettingAct::DockShadow
                        | SettingAct::DockHighlight
                        | SettingAct::BarHeight
                        | SettingAct::IconSize
                        | SettingAct::IconGap
                        | SettingAct::TrayOuterGap
                        | SettingAct::TrayInnerGap
                        | SettingAct::TrayOverflowCount
                        | SettingAct::NotifPanelWidth
                        | SettingAct::NotifBannerWidth
                        | SettingAct::NotifBannerRadius
                        | SettingAct::NotifBannerOpacity
                        | SettingAct::NotifBannerDuration
                        | SettingAct::NotifBannerOtpDuration
                        | SettingAct::NotifBannerMaxVisible
                        | SettingAct::NotifBannerMarginX
                        | SettingAct::NotifBannerMarginY
                        | SettingAct::DockRadius
                        | SettingAct::DockMargin
                        | SettingAct::DockPadding
                        | SettingAct::ZoomScale
                        | SettingAct::ZoomRadius
                        | SettingAct::SpringResponse
                        | SettingAct::SpringBounce
                        | SettingAct::HoverBounceDelay
                        | SettingAct::HoverBounceHeight
                        | SettingAct::ThumbDelay
                        | SettingAct::AutoHideTriggerPx
                        | SettingAct::AutoHideShowDelay
                        | SettingAct::AutoHideHideDelay => {}
                    }
                    if !before_cfg.approx_eq(cfg) {
                        self.push_undo_snapshot(&before_cfg);
                        self.schedule_autosave();
                    }
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    if preview_notif_sound {
                        SettingsSideEffect::ConfigPreviewWithNotifSound
                    } else {
                        SettingsSideEffect::ConfigPreview
                    }
            }
        }
    }

    pub(super) fn apply_slider(&mut self, act: &SettingAct, frac: f32, cfg: &mut Config) {
        let s = strings(Lang::resolve(cfg.language));
        self.detail_zoom = None;
        match act {
            SettingAct::Opacity => {
                cfg.glass_opacity = (1.0 - frac.clamp(0.0, 1.0)).clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_opacity);
                self.detail_zoom = Some(DetailZoomKind::SurfaceClarity);
            }
            SettingAct::GlassBlur => {
                cfg.glass_blur = frac.clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_glass_blur);
                self.detail_zoom = Some(DetailZoomKind::SurfaceClarity);
            }
            SettingAct::FlyoutOpacity => {
                cfg.flyout_glass_opacity = (1.0 - frac.clamp(0.0, 1.0)).clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_flyout_opacity);
                self.detail_zoom = Some(DetailZoomKind::FlyoutClarity);
            }
            SettingAct::FlyoutGlassBlur => {
                cfg.flyout_glass_blur = frac.clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_flyout_blur);
                self.detail_zoom = Some(DetailZoomKind::FlyoutClarity);
            }
            SettingAct::MicaTint => {
                cfg.mica_tint_strength = 0.05 + frac * (0.85 - 0.05);
                self.active_dim_hint = Some(s.sec_mica_tint);
                self.detail_zoom = Some(DetailZoomKind::SurfaceClarity);
            }
            SettingAct::DockShadow => {
                cfg.dock_shadow_strength = frac.clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_dock_shadow);
                self.detail_zoom = Some(DetailZoomKind::OuterShadow);
            }
            SettingAct::DockHighlight => {
                cfg.dock_highlight_strength = frac.clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_dock_highlight);
                self.detail_zoom = Some(DetailZoomKind::EdgeHighlight);
            }
            SettingAct::BarHeight => {
                cfg.bar_height = (40.0 + frac * 32.0).round() as i32;
                self.active_dim_hint = Some(s.sec_bar_height);
            }
            SettingAct::IconSize => {
                cfg.icon_size = (20.0 + frac * 24.0).round();
                self.active_dim_hint = Some(s.sec_icon_size);
            }
            SettingAct::IconGap => {
                cfg.icon_gap = (2.0 + frac * 18.0).round();
                self.active_dim_hint = Some(s.sec_icon_gap);
            }
            SettingAct::TrayOuterGap => {
                cfg.tray_outer_gap = (frac * 16.0).round();
                self.active_dim_hint = Some(s.sec_tray_outer_gap);
            }
            SettingAct::TrayInnerGap => {
                cfg.tray_inner_gap = (2.0 + frac * 14.0).round();
                self.active_dim_hint = Some(s.sec_tray_inner_gap);
            }
            SettingAct::TrayOverflowCount => {
                cfg.tray_overflow_fixed_count =
                    (2.0 + frac.clamp(0.0, 1.0) * 8.0).round().clamp(2.0, 10.0) as u8;
                self.active_dim_hint = Some(s.sec_tray_overflow_count);
            }
            SettingAct::NotifPanelWidth => {
                cfg.notif_panel_width =
                    (340.0 + frac.clamp(0.0, 1.0) * 180.0).round().clamp(340.0, 520.0) as i32;
                self.active_dim_hint = Some(s.sec_notif_panel_width);
            }
            SettingAct::NotifBannerWidth => {
                cfg.notif_banner_width =
                    (280.0 + frac.clamp(0.0, 1.0) * 240.0).round().clamp(280.0, 520.0) as i32;
                self.active_dim_hint = Some(s.sec_notif_banner_width);
            }
            SettingAct::NotifBannerRadius => {
                cfg.notif_banner_radius =
                    (4.0 + frac.clamp(0.0, 1.0) * 28.0).round().clamp(4.0, 32.0);
                self.active_dim_hint = Some(s.sec_notif_banner_radius);
            }
            SettingAct::NotifBannerOpacity => {
                cfg.notif_banner_opacity =
                    ((0.35 + frac.clamp(0.0, 1.0) * 0.65) * 100.0).round() / 100.0;
                cfg.notif_banner_opacity = cfg.notif_banner_opacity.clamp(0.35, 1.0);
                self.active_dim_hint = Some(s.sec_notif_banner_opacity);
            }
            SettingAct::NotifBannerDuration => {
                cfg.notif_banner_duration_ms =
                    (((2000.0 + frac.clamp(0.0, 1.0) * 13000.0) / 500.0).round() as u32 * 500)
                        .clamp(2000, 15000);
                self.active_dim_hint = Some(s.sec_notif_banner_duration);
            }
            SettingAct::NotifBannerOtpDuration => {
                cfg.notif_banner_otp_duration_ms =
                    (((3000.0 + frac.clamp(0.0, 1.0) * 17000.0) / 500.0).round() as u32 * 500)
                        .clamp(3000, 20000);
                self.active_dim_hint = Some(s.sec_notif_banner_otp_duration);
            }
            SettingAct::NotifBannerMaxVisible => {
                cfg.notif_banner_max_visible =
                    (1.0 + frac.clamp(0.0, 1.0) * 4.0).round().clamp(1.0, 5.0) as u8;
                self.active_dim_hint = Some(s.sec_notif_banner_max_visible);
            }
            SettingAct::NotifBannerMarginX => {
                cfg.notif_banner_margin_x =
                    (frac.clamp(0.0, 1.0) * 160.0).round().clamp(0.0, 160.0) as i32;
                self.active_dim_hint = Some(s.sec_notif_banner_margin_x);
            }
            SettingAct::NotifBannerMarginY => {
                cfg.notif_banner_margin_y =
                    (frac.clamp(0.0, 1.0) * 160.0).round().clamp(0.0, 160.0) as i32;
                self.active_dim_hint = Some(s.sec_notif_banner_margin_y);
            }
            SettingAct::DockRadius => {
                cfg.dock_corner_radius = (6.0 + frac * 30.0).round();
                self.active_dim_hint = Some(s.sec_dock_radius);
                self.detail_zoom = Some(DetailZoomKind::CornerRadius);
            }
            SettingAct::DockMargin => {
                cfg.dock_margin = (4.0 + frac * 36.0).round();
                self.active_dim_hint = Some(s.sec_dock_margin);
            }
            SettingAct::DockPadding => {
                cfg.dock_padding = (6.0 + frac * 22.0).round();
                self.active_dim_hint = Some(s.sec_dock_padding);
                self.detail_zoom = Some(DetailZoomKind::EndPadding);
            }
            SettingAct::ZoomScale => {
                cfg.max_zoom_scale = 1.05 + frac * 1.15;
                self.active_dim_hint = Some(s.sec_zoom_scale);
            }
            SettingAct::ZoomRadius => {
                cfg.zoom_radius = 60.0 + frac * 180.0;
                self.active_dim_hint = Some(s.sec_zoom_radius);
            }
            SettingAct::SpringResponse => {
                cfg.spring_response = (0.10 + frac * 0.35).clamp(0.10, 0.45);
                self.active_dim_hint = Some(s.motion_response_label);
                self.curve_play_t = Some(0.0);
                self.ensure_anim_timer();
            }
            SettingAct::SpringBounce => {
                cfg.spring_bounce = (frac * 0.45).clamp(0.0, 0.45);
                self.active_dim_hint = Some(s.motion_bounce_label);
                self.curve_play_t = Some(0.0);
                self.ensure_anim_timer();
            }
            SettingAct::HoverBounceDelay => {
                cfg.hover_bounce_delay_ms = ((100.0 + frac * 1400.0) / 50.0).round() as u32 * 50;
                self.active_dim_hint = Some(s.sec_hover_bounce_delay);
                if cfg.hover_bounce_enabled {
                    self.hover_bounce_demo_sec = 1.6;
                    self.ensure_anim_timer();
                }
            }
            SettingAct::HoverBounceHeight => {
                cfg.hover_bounce_height = ((1.0 + frac * 9.0) * 2.0).round() * 0.5;
                self.active_dim_hint = Some(s.sec_hover_bounce_height);
                if cfg.hover_bounce_enabled {
                    self.hover_bounce_demo_sec = 1.6;
                    self.ensure_anim_timer();
                }
            }
            SettingAct::ThumbDelay => {
                cfg.thumb_hover_delay_ms = ((50.0 + frac * 1450.0) / 50.0).round() as u32 * 50;
                self.active_dim_hint = Some(s.sec_thumb_delay);
            }
            SettingAct::AutoHideTriggerPx => {
                cfg.auto_hide_trigger_px = (1.0 + frac * 11.0).round() as i32;
                self.active_dim_hint = Some(s.sec_autohide_trigger_px);
            }
            SettingAct::AutoHideShowDelay => {
                cfg.auto_hide_show_delay_ms = ((frac * 500.0) / 25.0).round() as u32 * 25;
                self.active_dim_hint = Some(s.sec_autohide_show_delay);
            }
            SettingAct::AutoHideHideDelay => {
                cfg.auto_hide_hide_delay_ms = ((150.0 + frac * 1350.0) / 50.0).round() as u32 * 50;
                self.active_dim_hint = Some(s.sec_autohide_hide_delay);
            }
            _ => {}
        }
    }

    pub(super) fn step_anim_frame(&mut self, engine: &RenderEngine, cfg: &Config) -> (bool, SettingsSideEffect) {
        if !self.visible || self.is_minimized() {
            self.stop_anim_timer();
            return (false, SettingsSideEffect::None);
        }
        let now = Instant::now();
        let raw_dt = (now - self.last_anim_tick).as_secs_f32();
        let dt = crate::render::motion::pace_vsync_dt(raw_dt, self.display_hz, &mut self.dt_carry_sec);
        self.last_anim_tick = now;

        let mut moving = false;
        let count = self.preview_icon_count.min(self.preview_springs.len());
        let targets = compute_target_scales(
            count,
            self.preview_pitch,
            self.preview_origin_x,
            self.preview_cursor_x,
            cfg.magnification_enabled,
            cfg.max_zoom_scale,
            cfg.zoom_radius,
            cfg.dock_anim_preset,
        );
        let resp = cfg.spring_response.max(0.06);
        let bounce = cfg.spring_bounce.clamp(-0.5, 0.8);

        let hovered_idx_in_bar = self.preview_cursor_x.and_then(|cx| {
            if self.preview_pitch > 1.0 {
                let raw = ((cx - self.preview_origin_x) / self.preview_pitch).floor() as isize;
                if raw >= 0 && (raw as usize) < count {
                    Some(raw as usize)
                } else {
                    None
                }
            } else {
                None
            }
        });
        if hovered_idx_in_bar != self.preview_hover_slot {
            self.preview_hover_slot = hovered_idx_in_bar;
            self.preview_hover_dwell_sec = 0.0;
            self.preview_hover_phase_sec = 0.0;
        }
        let delay_s = cfg.hover_bounce_delay_ms as f32 / 1000.0;
        if self.hover_bounce_demo_sec > 0.0 {
            self.hover_bounce_demo_sec = (self.hover_bounce_demo_sec - dt).max(0.0);
        }
        let demo_hb_active =
            cfg.hover_bounce_enabled && hovered_idx_in_bar.is_none() && self.hover_bounce_demo_sec > 0.0;
        if cfg.hover_bounce_enabled && hovered_idx_in_bar.is_some() {
            self.preview_hover_dwell_sec += dt;
            if self.preview_hover_dwell_sec >= delay_s {
                self.preview_hover_phase_sec += dt;
            }
            moving = true;
        } else if demo_hb_active {
            self.preview_hover_phase_sec += dt;
            moving = true;
        }

        let fade_step = (dt / 0.16).clamp(0.0, 1.0);
        for i in 0..count {
            self.preview_springs[i].response = resp;
            self.preview_springs[i].bounce = bounce;
            self.preview_springs[i].set_target(targets[i]);
            if self.preview_springs[i].step(dt) {
                moving = true;
            }
            self.preview_scales[i] = self.preview_springs[i].value.clamp(0.90, 2.40);

            let hb_t = if (cfg.hover_bounce_enabled
                && hovered_idx_in_bar == Some(i)
                && self.preview_hover_dwell_sec >= delay_s)
                || (demo_hb_active && i == 1)
            {
                1.0
            } else {
                0.0
            };
            if (self.preview_hover_intensity[i] - hb_t).abs() <= fade_step {
                self.preview_hover_intensity[i] = hb_t;
            } else if self.preview_hover_intensity[i] < hb_t {
                self.preview_hover_intensity[i] =
                    (self.preview_hover_intensity[i] + fade_step).min(1.0);
            } else {
                self.preview_hover_intensity[i] =
                    (self.preview_hover_intensity[i] - fade_step).max(0.0);
            }
            if self.preview_hover_intensity[i] > 0.002 {
                moving = true;
            }

            if self.preview_bounce_phase[i] > 0.0 {
                self.preview_bounce_phase[i] =
                    (self.preview_bounce_phase[i] - dt * 2.1).max(0.0);
                let t = 1.0 - self.preview_bounce_phase[i];
                let s = (std::f32::consts::PI * t).sin();
                self.preview_bounces[i] = s * s * 10.0;
                moving = true;
            } else {
                self.preview_bounces[i] = 0.0;
            }
        }

        if let Some(t) = self.curve_play_t {
            let next_t = t + dt / 0.85;
            if next_t >= 1.0 {
                self.curve_play_t = None;
            } else {
                self.curve_play_t = Some(next_t);
                moving = true;
            }
        }
        if self.popup_demo_active {
            let sp_moving = self.popup_demo_spring.step(dt);
            if sp_moving {
                moving = true;
            }
            if self.popup_demo_spring.target > 0.5 {
                self.popup_demo_hold += dt;
                moving = true;
                if self.popup_demo_hold >= 1.6 {
                    self.popup_demo_spring.set_target(0.0);
                }
            } else if !sp_moving && self.popup_demo_spring.value <= 0.01 {
                self.popup_demo_active = false;
            }
        }
        if let Some(started) = self.alert_demo_started {
            if now.saturating_duration_since(started).as_secs_f32() < 5.4 {
                moving = true;
            } else {
                self.alert_demo_started = None;
            }
        }
        if let Some(t) = self.win_anim_demo_t {
            let next = t + dt / 0.85;
            if next >= 1.0 {
                self.win_anim_demo_t = None;
            } else {
                self.win_anim_demo_t = Some(next);
                moving = true;
            }
        }
        if let Some(t) = self.notif_motion_demo_t {
            let next = t + dt / 0.55;
            if next >= 1.0 {
                self.notif_motion_demo_t = None;
            } else {
                self.notif_motion_demo_t = Some(next);
                moving = true;
            }
        }

        if self.ui_anim.step(dt, cfg.animations_enabled) {
            moving = true;
        }
        if cfg.animations_enabled && self.step_undo_toast_dt(dt) {
            moving = true;
        }

        if !moving {
            self.stop_anim_timer();
        }
        let effect = if self.pending_slider_preview {
            self.pending_slider_preview = false;
            self.last_slider_preview_at = Some(Instant::now());
            SettingsSideEffect::ConfigPreview
        } else {
            SettingsSideEffect::None
        };
        if self.visible {
            self.render_and_present(engine, cfg);
        }
        (moving, effect)
    }
}
