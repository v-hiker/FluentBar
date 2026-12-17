use super::*;

impl TaskbarManager {
    pub fn set_overflow_drag_highlight(&mut self, active: bool) {
        if self.overflow_drag_promote_active != active {
            self.overflow_drag_promote_active = active;
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
        }
    }

    pub(super) fn clear_thumb_tracking(&mut self) {
        self.thumb_source_bar = None;
        self.thumb_source_key = None;
        self.thumb_aim_anchor = None;
        self.thumb_aim_until = None;
        self.thumb_aim_last_dist = None;
        self.thumb_neighbor_dwell = None;
    }

    pub fn hide_thumbnails_immediately(&mut self) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        self.hover_thumb_since = None;
        self.thumb_grace_until = None;
        self.clear_thumb_tracking();
        if let Some(th) = &mut self.thumbnails {
            th.hide();
        }
    }

    pub(super) fn any_flyout_blocks_thumbnails(&self) -> bool {
        self.open_flyouts.any_open()
            || self.tray_overflow.as_ref().map(|p| p.visible).unwrap_or(false)
            || self.app_overflow.as_ref().map(|p| p.visible).unwrap_or(false)
    }

    pub fn begin_native_modal_control(&mut self, hwnd: HWND, control: BarControlKind) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        self.native_modal_control = Some((hwnd, control));
        let now = Instant::now();
        let mut target_idx = None;
        for (i, b) in self.bars.iter_mut().enumerate() {
            if b.overlay_hwnd == hwnd {
                b.ctx_locked_control = Some(control);
                b.ctx_locked_since = Some(now);
                b.hovered_control = None;
                b.needs_render = true;
                target_idx = Some(i);
            } else if b.ctx_locked_control.take().is_some() {
                b.ctx_locked_since = None;
                b.needs_render = true;
            }
        }
        if let Some(idx) = target_idx {
            self.render_bar(idx);
        }
    }

    pub fn end_native_modal_control(&mut self, keep_for_modern_ctx: bool) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let prev = self.native_modal_control.take();
        let mut changed = false;
        let now = Instant::now();
        for b in &mut self.bars {
            if keep_for_modern_ctx
                && prev.is_some_and(|(hwnd, ctrl)| hwnd == b.overlay_hwnd && b.ctx_locked_control == Some(ctrl))
            {
                b.ctx_locked_since = Some(now);
                continue;
            }
            if keep_for_modern_ctx {
                if let Some((hwnd, ctrl)) = prev {
                    if b.overlay_hwnd == hwnd {
                        b.ctx_locked_control = Some(ctrl);
                        b.ctx_locked_since = Some(now);
                        b.needs_render = true;
                        changed = true;
                        continue;
                    }
                }
            }
            if b.ctx_locked_control.take().is_some() {
                b.ctx_locked_since = None;
                b.needs_render = true;
                changed = true;
            }
        }
        if changed {
            if !self.is_animating {
                self.render_all();
            }
            self.wake_vsync();
        }
    }

    pub fn set_open_flyouts(&mut self, flags: OpenFlyoutFlags) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let only_ctx_open = flags.ctx
            && !flags.start
            && !flags.search
            && !flags.task_view
            && !flags.qs
            && !flags.cal
            && !flags.notif
            && !flags.ime_switcher
            && !flags.monitor_panel;
        let mut released_lock = false;
        if !flags.ctx {
            for b in &mut self.bars {
                let modal_ctrl = next_ctx_locked_control_without_popup(
                    self.native_modal_control,
                    b.overlay_hwnd,
                );
                let mut bar_released = false;
                if release_ctx_slot_lock(&mut b.ctx_locked_cursor_x, &mut b.ctx_locked_slot_key) {
                    b.hovered_slot = None;
                    b.cursor_local = None;
                    bar_released = true;
                }
                if b.ctx_locked_control != modal_ctrl {
                    b.ctx_locked_control = modal_ctrl;
                    bar_released = true;
                }
                if modal_ctrl.is_none() {
                    b.ctx_locked_since = None;
                }
                if bar_released {
                    b.needs_render = true;
                    released_lock = true;
                }
            }
            if released_lock {
                self.wake_vsync();
            }
        }
        if flags.any_open() {
            if only_ctx_open {
                self.clear_hover_and_tooltips_preserving_ctx_lock();
            } else {
                self.clear_hover_and_tooltips();
            }
        }
        let clock_mode_changed = self.open_flyouts.cal != flags.cal
            || self.open_flyouts.clock_second_tick != flags.clock_second_tick;
        let flyouts_changed = OpenFlyoutFlags { clock_second_tick: false, ..self.open_flyouts }
            != OpenFlyoutFlags { clock_second_tick: false, ..flags };
        self.open_flyouts = flags;
        if clock_mode_changed {
            self.schedule_next_clock_timer();
        }
        if flyouts_changed || released_lock {
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
            self.wake_vsync();
        }
        self.ensure_host_overlay_below_anchor();
        self.sync_interact_timer();
    }

    pub fn clear_hover_and_tooltips(&mut self) {
        for b in &mut self.bars {
            clear_bar_transient_hover(b);
            b.mouse_leave_tracked = false;
            b.needs_render = true;
        }
        self.clear_tray_hover_immediately();
        self.hide_thumbnails_immediately();
        if !self.is_animating {
            self.render_all();
        }
        self.wake_vsync();
    }

    pub(super) fn clear_hover_and_tooltips_preserving_ctx_lock(&mut self) {
        for b in &mut self.bars {
            b.hovered_control = None;
            b.pressed_slot = None;
            if b.ctx_locked_cursor_x.is_none() {
                b.hovered_slot = None;
                b.cursor_local = None;
                b.mouse_leave_tracked = false;
                b.thumb_click_suppressed = None;
            }
            b.needs_render = true;
        }
        self.clear_tray_hover_immediately();
        self.hide_thumbnails_immediately();
        if !self.is_animating {
            self.render_all();
        }
        self.wake_vsync();
    }

    pub fn hide_tray_overflow(&mut self) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        self.hide_bar_popups(false);
    }

    pub(crate) fn attach_tray_overflow_context_menu(&mut self, menu: HWND, point: POINT) -> bool {
        self.tray_overflow
            .as_mut()
            .is_some_and(|popup| popup.attach_context_menu(menu, point))
    }

    pub(crate) fn tray_overflow_owns_context_menu(&self, menu: HWND) -> bool {
        self.tray_overflow.as_ref().is_some_and(|popup| popup.owns_context_menu(menu))
    }

    pub fn finish_tray_overflow_context_menu(&mut self, menu_hwnd: HWND, return_focus: bool) {
        if let Some(popup) = &mut self.tray_overflow {
            popup.finish_context_menu(menu_hwnd, return_focus);
        }
    }

    pub fn refresh_popups_theme(&mut self) {
        if let Some(ov) = &mut self.app_overflow {
            ov.refresh_theme_if_visible(&self.cfg);
        }
        if let Some(to) = &mut self.tray_overflow {
            to.refresh_theme_if_visible(&self.cfg);
        }
        if let Some(th) = &mut self.thumbnails {
            th.refresh_theme_if_visible(&self.cfg);
        }
        if self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
            if let (Some(tt), Some(sess)) = (&mut self.tray_tooltip, &self.tray_hover) {
                let pal = ThemePalette::for_flyout(&self.cfg);
                tt.show_or_update(
                    &sess.entry.tooltip,
                    sess.anchor_rc,
                    sess.mon_bounds,
                    sess.scale,
                    sess.prefer_above,
                    &pal,
                    self.cfg.is_dark(),
                );
            }
        }
    }

    pub(super) fn bar_tray_icon_screen_rect(bar: &BarViewState, r: HitRect) -> RECT {
        let sc = bar.scale.max(1.0);
        RECT {
            left: bar.ov_x + (r.x * sc).round() as i32,
            top: bar.ov_y + (r.y * sc).round() as i32,
            right: bar.ov_x + ((r.x + r.w) * sc).round() as i32,
            bottom: bar.ov_y + ((r.y + r.h) * sc).round() as i32,
        }
    }

    pub(super) fn send_tray_popup_close(proxy: Option<&TrayProxy>, session: &TrayHoverSession) {
        if session.popup_open_sent && session.entry.version >= 4 {
            if let Some(p) = proxy {
                let pt = POINT {
                    x: (session.anchor_rc.left + session.anchor_rc.right) / 2,
                    y: (session.anchor_rc.top + session.anchor_rc.bottom) / 2,
                };
                p.forward_mouse(&session.entry, NIN_POPUPCLOSE, pt);
            }
        }
    }

    pub(super) fn clear_tray_hover_immediately(&mut self) {
        self.tray_tooltip_hot_until = None;
        self.tray_neighbor_dwell = None;
        if let Some(tt) = &mut self.tray_tooltip {
            tt.hide();
        }
        if let Some(sess) = self.tray_hover.take() {
            Self::send_tray_popup_close(self.tray_proxy.as_ref(), &sess);
        }
    }

    pub(super) fn refresh_active_tray_hover_tooltip(&mut self) {
        let Some(key) = self.tray_hover.as_ref().map(|s| s.entry.key.clone()) else {
            return;
        };
        let found = self
            .tray_promoted
            .iter()
            .chain(self.tray_overflow_list.iter())
            .find(|e| e.key == key)
            .cloned();
        let Some(fresh) = found else {
            self.clear_tray_hover_immediately();
            return;
        };
        if let Some(sess) = &mut self.tray_hover {
            let text_changed = sess.entry.tooltip != fresh.tooltip;
            sess.entry = fresh;
            if text_changed && self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
                if let Some(tt) = &mut self.tray_tooltip {
                    let pal = ThemePalette::for_flyout(&self.cfg);
                    tt.show_or_update(
                        &sess.entry.tooltip,
                        sess.anchor_rc,
                        sess.mon_bounds,
                        sess.scale,
                        sess.prefer_above,
                        &pal,
                        self.cfg.is_dark(),
                    );
                }
            }
        }
    }

    pub(super) fn update_tray_hover(
        &mut self,
        next: Option<(TrayIconEntry, RECT, RECT, f32, bool, bool)>,
    ) {
        let now = Instant::now();
        match next {
            Some((entry, anchor_rc, mon_bounds, scale, prefer_above, from_overflow)) => {
                let pt = POINT {
                    x: (anchor_rc.left + anchor_rc.right) / 2,
                    y: (anchor_rc.top + anchor_rc.bottom) / 2,
                };
                if let Some(p) = &self.tray_proxy {
                    p.update_icon_rect(&entry, anchor_rc);
                }
                let same_icon = self
                    .tray_hover
                    .as_ref()
                    .is_some_and(|s| s.entry.key == entry.key && s.from_overflow == from_overflow);
                if same_icon {
                    self.tray_neighbor_dwell = None;
                    let tip_changed;
                    let should_forward_move;
                    {
                        let sess = self.tray_hover.as_mut().unwrap();
                        tip_changed = sess.entry.tooltip != entry.tooltip;
                        sess.entry = entry.clone();
                        sess.anchor_rc = anchor_rc;
                        sess.mon_bounds = mon_bounds;
                        sess.scale = scale;
                        sess.prefer_above = prefer_above;
                        sess.left_at = None;
                        if sess.popup_open_sent && sess.popup_rc.is_some() {
                            let mut pt_now = pt;
                            unsafe {
                                let _ = GetCursorPos(&mut pt_now);
                            }
                            sess.aim_anchor = Some(pt_now);
                            sess.aim_until = Some(now + Duration::from_millis(380));
                        }
                        should_forward_move =
                            now.duration_since(sess.last_move_sent_at) >= Duration::from_millis(120);
                        if should_forward_move {
                            sess.last_move_sent_at = now;
                        }
                    }
                    if should_forward_move {
                        if let Some(p) = &self.tray_proxy {
                            p.forward_mouse(&entry, WM_MOUSEMOVE, pt);
                        }
                    }
                    if tip_changed && self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
                        if let Some(tt) = &mut self.tray_tooltip {
                            let pal = ThemePalette::for_flyout(&self.cfg);
                            tt.show_or_update(
                                &entry.tooltip,
                                anchor_rc,
                                mon_bounds,
                                scale,
                                prefer_above,
                                &pal,
                                self.cfg.is_dark(),
                            );
                        }
                    }
                    return;
                }

                if let Some(sess) = &self.tray_hover {
                    if sess.popup_open_sent {
                        if let (Some(prc), Some(anchor), Some(until)) =
                            (sess.popup_rc, sess.aim_anchor, sess.aim_until)
                        {
                            let mut pt_now = pt;
                            unsafe {
                                let _ = GetCursorPos(&mut pt_now);
                            }
                            if now <= until
                                && point_in_thumb_aim_corridor(
                                    if from_overflow && self.cfg.bar_edge.is_vertical() {
                                        if prefer_above { BarEdge::Bottom } else { BarEdge::Top }
                                    } else {
                                        self.cfg.bar_edge
                                    },
                                    pt_now,
                                    anchor,
                                    prc,
                                    14,
                                )
                            {
                                let same_pending = self
                                    .tray_neighbor_dwell
                                    .as_ref()
                                    .is_some_and(|(cand, _)| cand.0.key == entry.key && cand.5 == from_overflow);
                                if !same_pending {
                                    self.tray_neighbor_dwell = Some((
                                        (entry, anchor_rc, mon_bounds, scale, prefer_above, from_overflow),
                                        now,
                                    ));
                                }
                                return;
                            }
                        }
                    }
                }
                self.tray_neighbor_dwell = None;

                let was_tip_vis = self.tray_tooltip.as_ref().is_some_and(|t| t.visible);
                let is_warm = was_tip_vis
                    || self.tray_tooltip_hot_until.is_some_and(|u| now < u);
                if let Some(prev_sess) = self.tray_hover.take() {
                    Self::send_tray_popup_close(self.tray_proxy.as_ref(), &prev_sess);
                }
                let pre_existing_popups = snapshot_tray_owner_popups(entry.owner_hwnd);
                if let Some(p) = &self.tray_proxy {
                    p.forward_mouse(&entry, WM_MOUSEMOVE, pt);
                }
                let show_std = should_show_standard_tooltip(&entry);
                self.tray_hover = Some(TrayHoverSession {
                    entry: entry.clone(),
                    anchor_rc,
                    mon_bounds,
                    scale,
                    prefer_above,
                    from_overflow,
                    entered_at: now,
                    last_move_sent_at: now,
                    popup_open_sent: false,
                    popup_open_sent_at: None,
                    pre_existing_popups,
                    left_at: None,
                    popup_rc: None,
                    aim_anchor: None,
                    aim_until: None,
                });
                if is_warm && show_std && !entry.tooltip.trim().is_empty() {
                    if let Some(tt) = &mut self.tray_tooltip {
                        let pal = ThemePalette::for_flyout(&self.cfg);
                        tt.show_or_update(
                            &entry.tooltip,
                            anchor_rc,
                            mon_bounds,
                            scale,
                            prefer_above,
                            &pal,
                            self.cfg.is_dark(),
                        );
                    }
                } else if let Some(tt) = &mut self.tray_tooltip {
                    tt.hide();
                }
            }
            None => {
                self.tray_neighbor_dwell = None;
                if self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
                    self.tray_tooltip_hot_until = Some(now + Duration::from_millis(500));
                }
                if let Some(tt) = &mut self.tray_tooltip {
                    tt.hide();
                }
                if let Some(sess) = &mut self.tray_hover {
                    if sess.popup_open_sent {
                        if sess.left_at.is_none() {
                            sess.left_at = Some(now);
                        }
                    } else {
                        self.tray_hover = None;
                    }
                }
            }
        }
        self.sync_interact_timer();
    }

    pub fn hide_bar_popups(&mut self, keep_tray_overflow: bool) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        self.clear_tray_hover_immediately();
        self.hide_thumbnails_immediately();
        let mut changed = false;
        if let Some(pop) = self.tray_overflow.as_mut().filter(|_| !keep_tray_overflow) {
            if pop.visible {
                pop.hide();
                changed = true;
            }
        }
        if let Some(apop) = &mut self.app_overflow {
            if apop.visible {
                apop.hide();
                changed = true;
            }
        }
        if changed {
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
            self.wake_vsync();
        }
    }

    pub(super) fn close_all_open_flyouts(&mut self) {
        self.hide_bar_popups(false);
        self.hide_thumbnails_immediately();
        if self.open_flyouts.any_open() {
            self.pending_cmds.push(BarCommand::CloseAllFlyouts);
        }
    }

    pub fn update_system_state(&mut self, sys: Arc<SystemState>) {
        self.route_toast_attention(&sys.notifications);
        let prev = &self.last_sys_state;
        let volume_changed = prev.master_muted != sys.master_muted
            || prev.master_volume != sys.master_volume;
        let quick_settings_changed = volume_changed
            || prev.wifi_enabled != sys.wifi_enabled
            || prev.wifi_ssid != sys.wifi_ssid
            || taskbar_wifi_glyph(prev) != taskbar_wifi_glyph(&sys)
            || prev.bt_enabled != sys.bt_enabled
            || prev.bt_devices.iter().any(|d| d.audio_connected || d.connected)
                != sys.bt_devices.iter().any(|d| d.audio_connected || d.connected)
            || prev.battery.present != sys.battery.present
            || prev.battery.charging != sys.battery.charging
            || prev.battery.percent != sys.battery.percent;
        let notifications_changed = prev.unread_notifications != sys.unread_notifications;
        let telemetry_changed = prev.telemetry.sample_seq != sys.telemetry.sample_seq
            || prev.sys_cpu_pct != sys.sys_cpu_pct
            || prev.sys_gpu_pct != sys.sys_gpu_pct
            || prev.sys_mem_pct != sys.sys_mem_pct
            || prev.sys_net_down_bps != sys.sys_net_down_bps
            || prev.sys_net_up_bps != sys.sys_net_up_bps;
        let volume_osd_changed = volume_changed && self.vol_osd_until.is_some();
        self.last_sys_state = sys;
        for b in &mut self.bars {
            let is_primary = b.mon.is_primary;
            b.needs_render |= (quick_settings_changed && self.cfg.qs_scope.visible_on(is_primary))
                || (notifications_changed && self.cfg.effective_show_notifications(is_primary))
                || (telemetry_changed && b.sys_monitor_rect.w > 0.0)
                || volume_osd_changed;
        }
        if !self.is_animating {
            self.render_dirty_bars();
        }
    }

    pub(super) fn expire_stale_tray_blinks(&mut self) -> bool {
        if !self.app_attention.has_tray_blink() && !self.tray_attention.has_tray_blink() {
            return false;
        }
        let Some(proxy) = &self.tray_proxy else {
            return false;
        };
        let all = proxy.snapshot();
        let tray_synthetic = self.cfg.tray_replaces_native_blink();
        let app_enabled = self.cfg.effective_notification_icon_effect() != NotificationIconEffect::Off;
        let mut active_blink_keys: HashSet<String> = HashSet::new();
        let mut active_blink_app_keys: HashSet<String> = HashSet::new();
        if !self.cfg.dnd_enabled && (tray_synthetic || app_enabled) {
            for icon in &all {
                if !icon.attention.active_blink {
                    continue;
                }
                if tray_synthetic {
                    active_blink_keys.insert(icon.key.clone());
                }
                if app_enabled && icon.attention.blank_blink {
                    for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
                        if !entry.any_active && entry_matches_tray_icon(entry, icon) {
                            active_blink_app_keys.insert(entry.key.clone());
                        }
                    }
                }
            }
        }
        let mut changed = self
            .tray_attention
            .retain_tray_blinks(|k| active_blink_keys.contains(k));
        changed |= self
            .app_attention
            .retain_tray_blinks(|k| active_blink_app_keys.contains(k));
        if changed {
            for bar in &mut self.bars {
                bar.needs_render = true;
            }
            self.wake_vsync();
        }
        changed
    }

    pub(super) fn route_toast_attention(&mut self, current: &[NotificationItem]) {
        let app_enabled = self.cfg.effective_notification_icon_effect() != NotificationIconEffect::Off;
        let tray_synthetic = self.cfg.tray_replaces_native_blink();
        let previous = &self.last_sys_state.notifications;
        if current.len() == previous.len() && current.iter().zip(previous).all(|(a, b)| {
            a.id == b.id && a.arrival_time == b.arrival_time && a.read == b.read
        }) {
            return;
        }
        let tray_icons: Vec<_> = self.tray_promoted.iter().chain(&self.tray_overflow_list).cloned().collect();
        let mut attention_changed = false;
        if !current.iter().all(|n| n.read) && current.len() < previous.len()
            || previous.iter().any(|p| !p.read && !current.iter().any(|c| c.id == p.id && !c.read))
        {
            let mut still_toast_app_keys: HashSet<String> = HashSet::new();
            let mut still_toast_tray_keys: HashSet<String> = HashSet::new();
            for item in current.iter().filter(|n| !n.read) {
                let matcher = ToastAppMatch::new(item);
                for bar in &self.bars {
                    if let Some(entry) = matcher.best_entry(&bar.entries) {
                        still_toast_app_keys.insert(entry.key.clone());
                    }
                }
                if let Some(icon) = matcher.best_tray(&tray_icons) {
                    still_toast_tray_keys.insert(icon.key.clone());
                    for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
                        if entry_matches_tray_icon(entry, icon) {
                            still_toast_app_keys.insert(entry.key.clone());
                        }
                    }
                }
            }
            attention_changed |= self
                .app_attention
                .retain_toasts(|k| still_toast_app_keys.contains(k));
            attention_changed |= self
                .tray_attention
                .retain_toasts(|k| still_toast_tray_keys.contains(k));
        }

        if self.cfg.dnd_enabled || (!app_enabled && !tray_synthetic) {
            if attention_changed {
                self.wake_vsync();
            }
            return;
        }
        let mut toasts = new_toasts(
            previous,
            current,
            self.toast_attention_since,
            toast_clock(),
        ).peekable();
        if toasts.peek().is_none() {
            if attention_changed {
                self.wake_vsync();
            }
            return;
        }
        let fg = self.external_foreground();
        let mut fg_pid = 0u32;
        if !fg.0.is_null() {
            unsafe {
                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            }
        }
        let now = Instant::now();
        for toast in toasts {
            let app = ToastAppMatch::new(toast);
            if app_enabled {
                for bar in &self.bars {
                    if let Some(entry) = app.best_entry(&bar.entries) {
                        if !entry.any_active {
                            attention_changed |= self.app_attention.record_toast(&entry.key, now);
                        }
                    }
                }
            }
            if let Some(icon) = app.best_tray(&tray_icons) {
                let tray_is_fg = fg_pid != 0 && icon.owner_pid == fg_pid;
                if !tray_is_fg {
                    if tray_synthetic {
                        attention_changed |= self.tray_attention.record_toast(&icon.key, now);
                    }
                    if app_enabled {
                        for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
                            if !entry.any_active && entry_matches_tray_icon(entry, icon) {
                                attention_changed |= self.app_attention.record_toast(&entry.key, now);
                            }
                        }
                    }
                }
            }
        }
        if attention_changed {
            self.wake_vsync();
        }
    }

    pub(super) fn clear_tray_attention_for_entry(&mut self, entry: &TaskbarEntry) -> bool {
        if self.tray_attention.is_empty() {
            return false;
        }
        let mut changed = false;
        for icon in self.tray_promoted.iter().chain(&self.tray_overflow_list) {
            if entry_matches_tray_icon(entry, icon) {
                changed |= self.tray_attention.remove(&icon.key);
            }
        }
        changed
    }

    pub(super) fn acknowledge_taskbar_entry(&mut self, entry: &TaskbarEntry) {
        let mut changed = self.app_attention.remove(&entry.key);
        changed |= self.clear_tray_attention_for_entry(entry);
        let mut flash_removed = false;
        for win in &entry.windows {
            flash_removed |= self.flashing.remove(&win.hwnd).is_some();
        }
        if flash_removed {
            self.sync_cached_app_state(None);
        }
        if changed {
            self.wake_vsync();
        }
    }

    pub(super) fn entry_exe_stem(entry: &TaskbarEntry) -> Option<String> {
        entry
            .windows
            .iter()
            .find_map(|win| normalized_exe_stem(&win.exe_path))
            .or_else(|| {
                entry
                    .pinned
                    .as_ref()
                    .and_then(|pin| normalized_exe_stem(&pin.target_exe))
            })
            .or_else(|| normalized_exe_stem(&entry.icon_source))
    }

    pub(super) fn remember_app_context_menu_entry(&mut self, entry: &TaskbarEntry) {
        self.last_app_context_menu_target =
            Some((entry.key.clone(), Self::entry_exe_stem(entry)));
    }

    pub(crate) fn note_user_launched_entry(&mut self, entry: &TaskbarEntry) {
        self.acknowledge_taskbar_entry(entry);
        self.pending_launch_target = Some(PendingLaunchTarget {
            entry_key: Some(entry.key.clone()),
            exe_stem: Self::entry_exe_stem(entry),
            expires_at: Instant::now() + USER_LAUNCH_FLASH_GRACE,
            promoted_hwnd: None,
        });
    }

    pub(crate) fn note_user_launched_jumplist(
        &mut self,
        launch: &crate::taskbar::jumplist::JumpListLaunch,
    ) {
        let mut exe_stem = jumplist_launch_exe_stem(launch);
        let mut entry_key: Option<String> = None;

        if let Some(aumid) = launch.aumid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
                let matched_aumid = entry
                    .windows
                    .iter()
                    .any(|w| w.app_user_model_id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(aumid)))
                    || entry
                        .pinned
                        .as_ref()
                        .and_then(|p| p.app_user_model_id.as_deref())
                        .is_some_and(|id| id.eq_ignore_ascii_case(aumid));
                if matched_aumid {
                    entry_key = Some(entry.key.clone());
                    if exe_stem.is_none() {
                        exe_stem = Self::entry_exe_stem(entry);
                    }
                    break;
                }
            }
        }

        if exe_stem.is_none() && entry_key.is_none() {
            if let Some((last_key, last_stem)) = self.last_app_context_menu_target.clone() {
                entry_key = Some(last_key);
                exe_stem = last_stem;
            }
        } else if entry_key.is_none() {
            if let Some((last_key, last_stem)) = &self.last_app_context_menu_target {
                if last_stem.as_deref() == exe_stem.as_deref() {
                    entry_key = Some(last_key.clone());
                }
            }
        }

        let mut attention_changed = false;
        let mut flash_removed = false;
        let mut matched_entries = Vec::new();
        for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
            let key_hit = entry_key.as_deref().is_some_and(|k| entry.key == k);
            let stem_hit = exe_stem
                .as_deref()
                .is_some_and(|stem| Self::entry_exe_stem(entry).as_deref() == Some(stem));
            if key_hit || stem_hit {
                matched_entries.push(entry.clone());
            }
        }
        for entry in &matched_entries {
            attention_changed |= self.app_attention.remove(&entry.key);
            attention_changed |= self.clear_tray_attention_for_entry(entry);
            for win in &entry.windows {
                flash_removed |= self.flashing.remove(&win.hwnd).is_some();
            }
        }
        if let Some(key) = entry_key.as_deref() {
            attention_changed |= self.app_attention.remove(key);
        }
        if flash_removed {
            self.sync_cached_app_state(None);
        }
        if attention_changed {
            self.wake_vsync();
        }

        if entry_key.is_some() || exe_stem.is_some() {
            self.pending_launch_target = Some(PendingLaunchTarget {
                entry_key,
                exe_stem,
                expires_at: Instant::now() + USER_LAUNCH_FLASH_GRACE,
                promoted_hwnd: None,
            });
        }
    }

    pub(super) fn acknowledge_tray_icon(&mut self, key: &str, owner_pid: u32) {
        let mut changed = self.tray_attention.remove(key);
        let matched_icon = self
            .tray_promoted
            .iter()
            .chain(&self.tray_overflow_list)
            .find(|icon| icon.key == key)
            .cloned();
        for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
            let matches = matched_icon
                .as_ref()
                .is_some_and(|icon| entry_matches_tray_icon(entry, icon))
                || (owner_pid != 0 && entry.windows.iter().any(|win| win.pid == owner_pid));
            if matches {
                changed |= self.app_attention.remove(&entry.key);
            }
        }
        if changed {
            self.wake_vsync();
        }
    }

    pub fn is_animating(&self) -> bool {
        self.is_animating
            || self.win_anim.as_ref().is_some_and(|a| a.is_animating())
            || self.tray_overflow.as_ref().is_some_and(|p| p.is_animating())
            || self.app_overflow.as_ref().is_some_and(|p| p.is_animating())
            || self.thumbnails.as_ref().is_some_and(|p| p.is_animating())
    }

    pub(super) fn wake_vsync(&mut self) {
        if !self.is_animating {
            self.is_animating = true;
            if !self.main_hwnd.0.is_null() {
                unsafe { let _ = PostMessageW(self.main_hwnd, WM_NULL, WPARAM(0), LPARAM(0)); }
            }
            let now = Instant::now();
            for b in &mut self.bars {
                let nominal = Duration::from_secs_f64(1.0 / b.mon.refresh_hz.clamp(30, 500) as f64);
                b.last_frame = now.checked_sub(nominal).unwrap_or(now);
                b.dt_carry_sec = 0.0;
            }
        }
    }

    pub fn preview_icon_sources(&self) -> Vec<(String, String, isize)> {
        let mut out = Vec::new();
        if let Some(first) = self.bars.first() {
            for e in first.entries.iter().take(6) {
                out.push((e.key.clone(), e.icon_source.clone(), e.icon_hwnd));
            }
        }
        if out.is_empty() {
            for p in self.pinned.iter().take(6) {
                let src = if !p.lnk_path.as_os_str().is_empty() {
                    p.lnk_path.to_string_lossy().to_string()
                } else {
                    p.target_exe.clone()
                };
                out.push((p.id.clone(), src, 0));
            }
        }
        out
    }

    pub(super) fn compute_tray_insert_idx_for_screen_point(
        &self,
        owner_bar_idx: Option<usize>,
        screen_x: i32,
        screen_y: i32,
    ) -> (Option<usize>, Option<usize>) {
        let target_i = self
            .bars
            .iter()
            .position(|b| {
                screen_x >= b.mon.bounds.left
                    && screen_x < b.mon.bounds.right
                    && screen_y >= b.mon.bounds.top
                    && screen_y < b.mon.bounds.bottom
            })
            .or(owner_bar_idx)
            .or(if self.bars.is_empty() { None } else { Some(0) });
        let Some(bi) = target_i else {
            return (None, None);
        };
        let Some(bar) = self.bars.get(bi) else {
            return (None, None);
        };
        let lx = (screen_x - bar.ov_x) as f32 / bar.scale;
        let chev = bar.tray_overflow_rect;
        if bar.tray_rects.is_empty() {
            let slot = if lx >= chev.x - 16.0 && lx <= chev.x + 120.0 {
                Some(0)
            } else {
                None
            };
            return (Some(bi), slot);
        }
        let first_x = bar.tray_rects.first().map(|(r, _)| r.x).unwrap_or(chev.x + chev.w);
        let last_r = bar.tray_rects.last().map(|(r, _)| r.x + r.w).unwrap_or(first_x);
        if lx < first_x - 36.0 || lx > last_r + 36.0 {
            return (Some(bi), None);
        }
        let mut idx = 0usize;
        for (i, (r, _)) in bar.tray_rects.iter().enumerate() {
            if lx > r.x + r.w * 0.5 {
                idx = i + 1;
            }
        }
        (Some(bi), Some(idx.min(bar.tray_rects.len())))
    }

    pub(super) fn process_pending_overflow_actions(&mut self) {
        let Some(pop) = &mut self.tray_overflow else {
            return;
        };
        let fallback_owner = pop.owner_bar_idx;
        let (ov_mon_bounds, ov_scale) = pop.owner_monitor_bounds_and_scale();
        let acts: Vec<OverflowAction> = pop.pending_actions.drain(..).collect();
        if acts.is_empty() {
            return;
        }
        let mut need_render = false;
        for act in acts {
            match act {
                OverflowAction::DragPromoteMove {
                    id,
                    key,
                    hicon,
                    screen_x,
                    screen_y,
                    source_bar_idx,
                } => {
                    self.incoming_promote_drag = Some(IncomingPromoteDrag {
                        id,
                        key,
                        hicon,
                        screen_x,
                        screen_y,
                        source_bar_idx: source_bar_idx.or(fallback_owner),
                    });
                    self.overflow_drag_promote_active = true;
                    need_render = true;
                }
                OverflowAction::DragPromoteCancel => {
                    if self.incoming_promote_drag.take().is_some() || self.overflow_drag_promote_active {
                        self.overflow_drag_promote_active = false;
                        need_render = true;
                    }
                }
                OverflowAction::PromoteAt {
                    id,
                    key,
                    screen_x,
                    screen_y,
                    source_bar_idx,
                } => {
                    self.incoming_promote_drag = None;
                    self.overflow_drag_promote_active = false;
                    let (target_bar_i, slot_opt) = self.compute_tray_insert_idx_for_screen_point(
                        source_bar_idx.or(fallback_owner),
                        screen_x,
                        screen_y,
                    );
                    let mut seen_keys: HashSet<String> = HashSet::new();
                    let mut prom_ids: Vec<String> = Vec::new();
                    for e in &self.tray_promoted {
                        if e.key != key && seen_keys.insert(e.key.clone()) {
                            prom_ids.push(e.stable_id.clone());
                        }
                    }
                    let fallback_vis = target_bar_i
                        .and_then(|bi| self.bars.get(bi))
                        .map(|b| b.visible_promoted_count)
                        .unwrap_or(prom_ids.len());
                    let ins = slot_opt.unwrap_or(fallback_vis);
                    let clamped = ins.min(prom_ids.len());
                    prom_ids.insert(clamped, id.clone());
                    seen_keys.insert(key);
                    for e in &self.tray_overflow_list {
                        if seen_keys.insert(e.key.clone()) {
                            prom_ids.push(e.stable_id.clone());
                        }
                    }
                    self.pending_cmds.push(BarCommand::PromoteTrayIconAt {
                        id,
                        tray_order: prom_ids,
                    });
                    need_render = true;
                }
                OverflowAction::RequestPinMenu { id, anchor } => {
                    let s = strings(Lang::resolve(self.cfg.language));
                    let is_top = self.cfg.bar_edge == BarEdge::Top;
                    self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                        anchor,
                        align_bottom: !is_top,
                        items: vec![ContextMenuEntry::Item {
                            label: s.tray_ctx_pin.to_string(),
                            icon: MenuIcon::Glyph("\u{E718}"),
                            danger: false,
                            checked: false,
                            action: ContextMenuAction::PinTrayIcon(id),
                        }],
                    }));
                }
                OverflowAction::OpenIconMenu { entry, point } => {
                    self.open_tray_icon_context_menu(&entry, point);
                }
                OverflowAction::IconClicked { key, owner_pid } => {
                    self.acknowledge_tray_icon(&key, owner_pid);
                }
                OverflowAction::ReorderOverflow(over_items) => {
                    let full_order = assemble_deduped_tray_order(&self.tray_promoted, &over_items, None);
                    self.pending_cmds.push(BarCommand::TrayOrderChanged(full_order));
                }
                OverflowAction::DragOutsideState(b) => {
                    let cleared_inc = if !b {
                        self.incoming_promote_drag.take().is_some()
                    } else {
                        false
                    };
                    if cleared_inc || self.overflow_drag_promote_active != b {
                        self.overflow_drag_promote_active = b;
                        need_render = true;
                    }
                }
                OverflowAction::HoverChanged(next_hover) => {
                    if let Some((ic, anchor_rc)) = next_hover {
                        self.update_tray_hover(Some((
                            ic,
                            anchor_rc,
                            ov_mon_bounds,
                            ov_scale,
                            self.cfg.bar_edge != BarEdge::Top,
                            true,
                        )));
                    } else if self.tray_hover.as_ref().is_some_and(|h| h.from_overflow) {
                        self.update_tray_hover(None);
                    }
                }
                OverflowAction::VisibilityChanged => {
                    need_render = true;
                }
            }
        }
        if need_render {
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
            self.wake_vsync();
        }
    }

    pub fn drain_commands(&mut self) -> Vec<BarCommand> {
        self.process_pending_overflow_actions();
        self.process_pending_app_overflow_actions();
        std::mem::take(&mut self.pending_cmds)
    }
}
