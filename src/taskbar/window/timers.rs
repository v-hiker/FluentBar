use super::*;

impl TaskbarManager {
    pub fn tick_vsync_frame(&mut self) -> bool {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let now = Instant::now();
        let mut any_moving = self.poll_active_drags_global();
        if self.window_transition_active() {
            let foreground = self.external_foreground();
            self.observe_window_transition_foreground(foreground);
        }
        if let Some(wa) = &mut self.win_anim {
            if wa.step_frame() {
                any_moving = true;
            }
        }
        for idx in 0..self.bars.len() {
            if self.step_and_render_bar_if_needed(idx, now) {
                any_moving = true;
            }
        }
        let effect = self.cfg.effective_notification_icon_effect();
        let alert_style = self.cfg.taskbar_alert_style;
        let tray_effect = self.cfg.effective_tray_notification_effect();
        let anims_enabled = self.cfg.animations_enabled;
        if let Some(popup) = &mut self.app_overflow {
            any_moving |= popup.tick_vsync();
            any_moving |= popup.tick_attention(&self.app_attention, effect, alert_style, anims_enabled);
        }
        if let Some(popup) = &mut self.tray_overflow {
            any_moving |= popup.tick_vsync();
            any_moving |= popup.tick_attention(&self.tray_attention, tray_effect, anims_enabled);
        }
        self.tick_thumbnail_timers(now, self.last_screenshot_active);
        if let Some(popup) = &mut self.thumbnails {
            any_moving |= popup.tick_vsync();
        }
        self.is_animating = any_moving;
        let wake_delay = if !any_moving {
            self.next_attention_wake_delay_ms(now, anims_enabled, effect, tray_effect)
        } else {
            None
        };
        self.sync_attention_wake_timer(wake_delay);
        any_moving
    }

    pub(super) fn next_attention_wake_delay_ms(
        &self,
        now: Instant,
        anims_enabled: bool,
        effect: NotificationIconEffect,
        tray_effect: TrayNotificationEffect,
    ) -> Option<u32> {
        if !anims_enabled {
            return None;
        }
        let mut best: Option<u32> = None;
        let mut consider = |cand: Option<u32>| {
            if let Some(ms) = cand {
                best = Some(best.map_or(ms, |cur| cur.min(ms)));
            }
        };
        let app_overflow_open = self.app_overflow.as_ref().is_some_and(|p| p.visible);
        let tray_overflow_open = self.tray_overflow.as_ref().is_some_and(|p| p.visible);
        for (idx, bar) in self.bars.iter().enumerate() {
            if bar.hidden_for_fullscreen || bar.auto_hidden || bar.pre_hidden_for_fullscreen_until.is_some() {
                continue;
            }
            if effect != NotificationIconEffect::Off && !self.app_attention.is_empty() {
                let open_here = self.app_overflow.as_ref().is_some_and(|p| p.visible && p.owner_bar_idx == Some(idx));
                let app_count = if open_here { bar.visible_app_count } else { bar.entries.len() };
                for entry in bar.entries.iter().take(app_count) {
                    consider(self.app_attention.next_wake_delay_ms_for_taskbar(&entry.key, effect, anims_enabled, now));
                }
            }
            if !matches!(tray_effect, TrayNotificationEffect::NativeBlink | TrayNotificationEffect::Off)
                && !self.tray_attention.is_empty()
                && self.cfg.tray_scope.visible_on(bar.mon.is_primary)
            {
                let open_here = self.tray_overflow.as_ref().is_some_and(|p| p.visible && p.owner_bar_idx == Some(idx));
                let tray_count = if open_here { bar.visible_promoted_count } else { self.tray_promoted.len() };
                for icon in self.tray_promoted.iter().take(tray_count) {
                    consider(self.tray_attention.next_wake_delay_ms_for_tray(&icon.key, tray_effect, anims_enabled, now));
                }
                if !open_here {
                    for icon in &self.tray_overflow_list {
                        consider(self.tray_attention.next_wake_delay_ms_for_tray(&icon.key, tray_effect, anims_enabled, now));
                    }
                }
            }
        }
        if app_overflow_open && effect != NotificationIconEffect::Off && !self.app_attention.is_empty() {
            if let Some(first_bar) = self.bars.first() {
                for entry in &first_bar.entries {
                    consider(self.app_attention.next_wake_delay_ms_for_taskbar(&entry.key, effect, anims_enabled, now));
                }
            }
        }
        if tray_overflow_open
            && !matches!(tray_effect, TrayNotificationEffect::NativeBlink | TrayNotificationEffect::Off)
            && !self.tray_attention.is_empty()
        {
            for icon in &self.tray_overflow_list {
                consider(self.tray_attention.next_wake_delay_ms_for_tray(&icon.key, tray_effect, anims_enabled, now));
            }
        }
        best
    }

    pub(super) fn sync_attention_wake_timer(&mut self, delay: Option<u32>) {
        if self.main_hwnd.0.is_null() {
            return;
        }
        match delay {
            Some(ms) => {
                unsafe {
                    let _ = SetTimer(self.main_hwnd, ATTENTION_WAKE_TIMER_ID, ms.max(16), None);
                }
                self.attention_wake_armed = true;
            }
            None if self.attention_wake_armed => {
                unsafe {
                    let _ = KillTimer(self.main_hwnd, ATTENTION_WAKE_TIMER_ID);
                }
                self.attention_wake_armed = false;
            }
            None => {}
        }
    }

    pub(super) fn step_and_render_bar_if_needed(&mut self, idx: usize, now: Instant) -> bool {
        let bar = &mut self.bars[idx];
        if bar.hidden_for_fullscreen || bar.pre_hidden_for_fullscreen_until.is_some() {
            bar.attention_animating = false;
            return false;
        }
        let app_overflow_open = self.app_overflow.as_ref()
            .is_some_and(|popup| popup.visible && popup.owner_bar_idx == Some(idx));
        let tray_overflow_open = self.tray_overflow.as_ref()
            .is_some_and(|popup| popup.visible && popup.owner_bar_idx == Some(idx));
        let ctrl_targets = compute_bar_control_anim_targets(
            tray_overflow_open,
            bar.tray_drag_over_overflow,
            app_overflow_open,
            self.open_flyouts,
            bar.hovered_control,
            bar.pressed_control,
            bar.ctx_locked_control,
        );
        let app_count = if app_overflow_open { bar.visible_app_count } else { bar.entries.len() };
        let tray_count = if tray_overflow_open { bar.visible_promoted_count } else { self.tray_promoted.len() };
        let attention_effect = self.cfg.effective_notification_icon_effect();
        let tray_effect = self.cfg.effective_tray_notification_effect();
        let anims_enabled = self.cfg.animations_enabled;
        let tray_visible_here = self.cfg.tray_scope.visible_on(bar.mon.is_primary);
        let app_attention_active = attention_effect != NotificationIconEffect::Off
            && !bar.hidden_for_fullscreen
            && !bar.auto_hidden
            && !self.app_attention.is_empty()
            && bar.entries.iter().take(app_count).any(|entry| {
                self.app_attention
                    .needs_vsync_for_taskbar(&entry.key, attention_effect, anims_enabled, now)
            });
        let tray_attention_active = !matches!(tray_effect, TrayNotificationEffect::NativeBlink | TrayNotificationEffect::Off)
            && !bar.hidden_for_fullscreen
            && !bar.auto_hidden
            && !self.tray_attention.is_empty()
            && tray_visible_here
            && (self.tray_promoted.iter().take(tray_count).any(|icon| {
                self.tray_attention
                    .needs_vsync_for_tray(&icon.key, tray_effect, anims_enabled, now)
            }) || (!tray_overflow_open
                && self.tray_overflow_list.iter().any(|icon| {
                    self.tray_attention
                        .needs_vsync_for_tray(&icon.key, tray_effect, anims_enabled, now)
                })));
        let attention_active = app_attention_active || tray_attention_active;
        let attention_wave_nonzero = attention_active
            && (bar.entries.iter().take(app_count).any(|entry| {
                self.app_attention
                    .is_animating_for_taskbar(&entry.key, attention_effect, anims_enabled, now)
            }) || (tray_visible_here
                && (self.tray_promoted.iter().take(tray_count).any(|icon| {
                    self.tray_attention
                        .is_animating_for_tray(&icon.key, tray_effect, anims_enabled, now)
                }) || (!tray_overflow_open
                    && self.tray_overflow_list.iter().any(|icon| {
                        self.tray_attention
                            .is_animating_for_tray(&icon.key, tray_effect, anims_enabled, now)
                    })))));
        let attention_dirty = attention_wave_nonzero || bar.attention_animating;
        bar.attention_animating = attention_wave_nonzero;
        let vol_osd_active = self.vol_osd_until.map(|u| Instant::now() < u).unwrap_or(false);
        if !bar.drag_active
            && !bar.tray_drag_active
            && !bar.tray_drag_over_overflow
            && !bar.anim.has_above_bar_motion()
            && !bar.attention_animating
            && bar.hovered_slot.is_none()
            && bar.hovered_control.is_none()
            && !vol_osd_active
        {
            bar.icon_protrusions.clear();
            bar.tooltip_protrusions.clear();
        }
        let clip_dirty = if let Some(bar) = self.bars.get(idx) {
            let hover_active = bar.cursor_local.is_some()
                || bar.drag_active
                || bar.tray_drag_active
                || bar.ctx_locked_cursor_x.is_some();
            plan_overlay_clip_region(
                bar.overlay_rgn_rects.as_ref(),
                bar.overlay_rgn_hover_envelope,
                compute_overlay_base_clip_rect(bar, &self.cfg),
                &bar.icon_protrusions,
                &bar.tooltip_protrusions,
                bar.apps_lane_clip_px,
                self.cfg.bar_edge,
                bar.ov_w,
                bar.ov_h,
                hover_active,
            )
            .is_some()
        } else {
            false
        };
        let (
            eff_icon_size,
            eff_icon_gap,
            anchor_x,
            align_f,
            min_apps_x,
            max_apps_right,
            vis_count,
        ) = {
            let bar = &self.bars[idx];
            let tray_settled = bar
                .tray_x_offsets
                .iter()
                .all(|s| s.value.abs() < 0.05 && s.velocity.abs() < 0.2);
            if !attention_dirty
                && !bar.needs_render
                && !clip_dirty
                && bar.cursor_local.is_none()
                && bar.ctx_locked_cursor_x.is_none()
                && bar.ctx_locked_slot_key.is_none()
                && (bar.ctx_locked_control.is_none()
                    || self.open_flyouts.ctx
                    || self.native_modal_control.is_some())
                && bar.anim.is_settled()
                && bar.control_anim.is_settled_at(&ctrl_targets)
                && tray_settled
                && (bar.auto_hide_slide.value - bar.auto_hide_slide.target).abs() < 0.003
                && !bar.auto_hiding_out
                && bar.auto_hide_slide.velocity.abs() < 0.01
                && !bar.drag_active
                && !bar.tray_drag_active
            {
                self.bars[idx].last_frame = now;
                self.bars[idx].dt_carry_sec = 0.0;
                return attention_active;
            }
            let rx = if bar.right_reserve_x > 80.0 {
                bar.right_reserve_x
            } else {
                (bar.ov_w as f32 / bar.scale - 140.0).max(160.0)
            };
            let layout = self.compute_bar_layout(bar, rx);
            let cap_x = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
            let bar_h = bar.bar_h as f32 / bar.scale;
            let lead_w = leading_buttons_width(
                self.cfg.effective_show_search(bar.mon.is_primary),
                self.cfg.effective_show_task_view(bar.mon.is_primary),
            );
            let min_left_pad = if self.cfg.bar_style == BarStyle::FloatingDock {
                compute_dock_side_padding(self.cfg.dock_padding, self.cfg.dock_corner_radius, bar_h)
            } else {
                6.0
            };
            let min_apps_x = if layout.align_f > 0.0 {
                cap_x + min_left_pad + lead_w
            } else {
                layout.apps_origin_x
            };
            let max_apps_right = if layout.has_overflow {
                (rx - 40.0)
                    .max(layout.overflow_btn_x - 6.0)
                    .max(min_apps_x)
            } else {
                rx.max(min_apps_x)
            };
            (
                layout.eff_icon_size,
                layout.eff_icon_gap,
                layout.anchor_x,
                layout.align_f,
                min_apps_x,
                max_apps_right,
                layout.visible_count,
            )
        };

        let preset = self.cfg.dock_anim_preset;
        let resp = self.cfg.spring_response;
        let bounce = self.cfg.spring_bounce;
        let thumb_vis_here =
            self.thumbnails.as_ref().is_some_and(|t| t.visible) && self.thumb_source_bar == Some(idx);
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let (need_draw, keep_vsync, force_commit_transform) = {
            let bar = &mut self.bars[idx];
            let raw_dt = (now - bar.last_frame).as_secs_f32();
            let dt = crate::render::motion::pace_vsync_dt(raw_dt, bar.mon.refresh_hz, &mut bar.dt_carry_sec);
            bar.last_frame = now;
            let modal_lock_here = self
                .native_modal_control
                .is_some_and(|(h, _)| h == bar.overlay_hwnd);
            if should_expire_ctx_lock(
                self.open_flyouts.ctx,
                modal_lock_here,
                bar.ctx_locked_cursor_x.is_some() || bar.ctx_locked_slot_key.is_some(),
                bar.ctx_locked_control.is_some(),
                bar.ctx_locked_since,
                now,
            ) {
                bar.ctx_locked_control = None;
                bar.ctx_locked_cursor_x = None;
                bar.ctx_locked_slot_key = None;
                bar.ctx_locked_since = None;
                bar.hovered_slot = None;
                bar.cursor_local = None;
                bar.mouse_leave_tracked = false;
                bar.thumb_click_suppressed = None;
                bar.needs_render = true;
            }
            if !bar.drag_active
                && !bar.tray_drag_active
                && bar.ctx_locked_cursor_x.is_none()
                && (bar.cursor_local.is_some()
                    || bar.hovered_slot.is_some()
                    || bar.hovered_control.is_some())
                && !bar.overlay_hwnd.0.is_null()
            {
                let mut cur_pt = POINT::default();
                if unsafe { GetCursorPos(&mut cur_pt).is_ok() }
                    && is_cursor_outside_bar_interactive_area(
                        self.cfg.bar_edge,
                        bar.bar_x,
                        bar.bar_y,
                        bar.bar_w,
                        bar.bar_h,
                        bar.ov_x,
                        bar.ov_y,
                        bar.scale,
                        &bar.slots,
                        cur_pt,
                    )
                {
                    bar.cursor_local = None;
                    bar.mouse_leave_tracked = false;
                    bar.hovered_slot = None;
                    bar.hovered_control = None;
                    bar.thumb_click_suppressed = None;
                    if !vol_osd_active && !bar.tray_drag_over_overflow {
                        bar.tooltip_protrusions.clear();
                    }
                    bar.needs_render = true;
                }
            }
            if bar.ctx_locked_cursor_x.is_some() {
                if let Some(ref key) = bar.ctx_locked_slot_key {
                    if let Some(si) = bar.entries.iter().position(|e| &e.key == key) {
                        bar.hovered_slot = Some(si);
                    }
                }
            }
            let cursor_x = bar.ctx_locked_cursor_x.or_else(|| {
                if bar.drag_active || bar.hovered_control == Some(BarControlKind::AppOverflow) {
                    None
                } else {
                    bar.cursor_local.map(|(cx, _)| cx)
                }
            });
            let mut targets = if self.cfg.bar_edge.is_vertical() {
                vec![1.0f32; bar.entries.len()]
            } else {
                compute_target_scales_for_layout(
                    vis_count.min(bar.entries.len()),
                    eff_icon_size,
                    eff_icon_gap,
                    min_apps_x,
                    max_apps_right,
                    anchor_x,
                    align_f,
                    cursor_x,
                    self.cfg.effective_magnification_enabled(bar.mon.is_primary),
                    self.cfg.max_zoom_scale,
                    self.cfg.zoom_radius,
                    preset,
                )
            };
            targets.resize(bar.entries.len(), 1.0);
            let mut m = bar.anim.step_params(&targets, dt, self.cfg.animations_enabled, preset, resp, bounce);
            let active_hover_slot = if should_allow_hover_bounce(
                bar.drag_active,
                bar.tray_drag_active,
                self.open_flyouts.any_open(),
                bar.ctx_locked_cursor_x.is_some() || bar.ctx_locked_slot_key.is_some() || thumb_vis_here,
            ) {
                bar.hovered_slot
            } else {
                None
            };
            if bar.anim.step_hover_bounce(
                active_hover_slot,
                dt,
                self.cfg.animations_enabled && self.cfg.hover_bounce_enabled,
                self.cfg.hover_bounce_delay_ms,
            ) {
                m = true;
            }
            if bar.drag_active {
                if bar.drag_lift.step(dt) {
                    m = true;
                }
                if bar.drag_visual_x.step(dt) {
                    m = true;
                }
            }
            if bar.tray_drag_active {
                if bar.tray_drag_lift.step(dt) {
                    m = true;
                }
            }
            for sp in &mut bar.tray_x_offsets {
                sp.set_target(0.0);
                if sp.step(dt) {
                    m = true;
                }
                if sp.value.abs() < 0.05 && sp.velocity.abs() < 0.2 {
                    sp.snap(0.0);
                }
            }
            if bar.control_anim.sync_targets(&ctrl_targets, self.cfg.animations_enabled) {
                m = true;
            }
            if self.cfg.animations_enabled && bar.control_anim.step(dt) {
                m = true;
            }
            let mut force_commit_transform = false;
            if !bar.auto_hidden && self.cfg.is_auto_hide_active() && self.cfg.animations_enabled && !self.keep_native_preview {
                let was_sliding = bar.auto_hide_slide.value != bar.auto_hide_slide.target
                    || bar.auto_hide_slide.velocity != 0.0;
                let slide_moving = bar.auto_hide_slide.step(dt);
                if bar.auto_hiding_out && (bar.auto_hide_slide.value >= 0.992 || !slide_moving) {
                    bar.auto_hiding_out = false;
                    bar.auto_hidden = true;
                    bar.auto_hide_slide.snap(1.0);
                    bar.auto_hide_slide.set_target(1.0);
                    reset_bar_hover_and_anim_to_rest(bar);
                    unsafe { enforce_bar_z_order(bar, &self.cfg, false, None); }
                    if idx == proxy_host_idx {
                        if let Some(proxy) = &self.tray_proxy {
                            proxy.set_visible(false);
                        }
                    }
                    move_bar_backdrop_for_slide(bar, 0, 0);
                    return false;
                }
                force_commit_transform = was_sliding || slide_moving || bar.auto_hiding_out;
                if force_commit_transform {
                    sync_bar_auto_hide_transform(bar, &self.cfg, false);
                }
                m |= slide_moving;
            } else if !bar.auto_hidden && (bar.auto_hiding_out || bar.auto_hide_slide.value.abs() > 0.002) {
                reset_bar_auto_hide_transform(bar, false);
                force_commit_transform = true;
            }
            let (need_draw, keep_vsync) =
                bar_vsync_frame_decisions(m, attention_active, attention_dirty, bar.needs_render);
            (need_draw, keep_vsync, force_commit_transform)
        };

        if force_commit_transform && !need_draw {
            let _ = self.bars[idx].surface.commit_transform();
        }
        if need_draw {
            self.render_bar(idx);
        } else {
            sync_overlay_clip_region_for_bar(&mut self.bars[idx], &self.cfg);
        }
        keep_vsync
    }

    pub(super) fn show_thumbnail_for_slot(&mut self, b_idx: usize, s_idx: usize) {
        if self.any_flyout_blocks_thumbnails() {
            return;
        }
        let Some(bar) = self.bars.get(b_idx) else {
            return;
        };
        if bar.hidden_for_fullscreen || bar.auto_hidden {
            return;
        }
        let (Some(entry), Some(slot)) = (bar.entries.get(s_idx), bar.slots.get(s_idx)) else {
            return;
        };
        if entry.windows.is_empty() {
            return;
        }
        let (anchor_cx, anchor_edge_y) = match self.cfg.bar_edge {
            BarEdge::Top => (
                bar.ov_x + (slot.center_x * bar.scale) as i32,
                bar.ov_y + ((slot.center_y + slot.size * 0.5) * bar.scale) as i32,
            ),
            BarEdge::Bottom => (
                bar.ov_x + (slot.center_x * bar.scale) as i32,
                bar.ov_y + ((slot.center_y - slot.size * 0.5) * bar.scale) as i32,
            ),
            BarEdge::Left => (
                bar.ov_x + ((slot.center_x + slot.size * 0.5) * bar.scale) as i32,
                bar.ov_y + (slot.center_y * bar.scale) as i32,
            ),
            BarEdge::Right => (
                bar.ov_x + ((slot.center_x - slot.size * 0.5) * bar.scale) as i32,
                bar.ov_y + (slot.center_y * bar.scale) as i32,
            ),
        };
        let default_anchor = POINT {
            x: anchor_cx,
            y: bar.ov_y + (slot.center_y * bar.scale) as i32,
        };
        let dark = self.cfg.is_dark();
        let op = self.cfg.effective_flyout_glass_opacity();
        let mat = self.cfg.effective_flyout_material();
        let pal = ThemePalette::for_flyout(&self.cfg);
        let peek = self.cfg.aero_peek_enabled;
        let thumb_mid_close = self.cfg.middle_click_thumb_close;
        let edge = self.cfg.bar_edge;
        let bounds = bar.mon.work_area();
        let sc = bar.scale;
        let key = entry.key.clone();
        let windows = entry.windows.clone();
        if self.thumbnails.is_none() && !self.main_hwnd.0.is_null() {
            self.thumbnails = ThumbnailPopup::new(Arc::clone(&self.engine), self.main_hwnd);
        }
        let mut shown_rc = None;
        if let Some(th) = &mut self.thumbnails {
            th.bind_ptr();
            th.set_middle_click_close(thumb_mid_close);
            th.show_for_windows(
                &self.engine,
                &key,
                &windows,
                anchor_cx,
                anchor_edge_y,
                bounds,
                sc,
                edge,
                dark,
                op,
                mat,
                pal,
                peek,
            );
            shown_rc = th.screen_rect();
        }
        let now = Instant::now();
        let mut cur_pt = default_anchor;
        unsafe {
            let _ = GetCursorPos(&mut cur_pt);
        }
        self.thumb_source_bar = Some(b_idx);
        self.thumb_source_key = Some(key);
        self.thumb_aim_anchor = Some(cur_pt);
        self.thumb_aim_until = Some(now + Duration::from_millis(420));
        self.thumb_aim_last_dist = shown_rc.map(|rc| dist_to_thumb_rect_edge(edge, cur_pt, rc));
        self.thumb_neighbor_dwell = None;
        self.wake_vsync();
    }

    pub(super) fn sync_fullscreen_visibility(&mut self) -> bool {
        self.sync_fullscreen_visibility_ex(false, false)
    }

    pub(super) fn sync_fullscreen_visibility_ex(&mut self, rude_activated: bool, immediate_fg_fs: bool) -> bool {
        if !self.bars_active() {
            for idx in 0..self.bars.len() {
                self.bars[idx].fullscreen_summoned_for = None;
                self.bars[idx].fullscreen_detected_since = None;
                self.bars[idx].pre_hidden_for_fullscreen_until = None;
                self.bars[idx].fullscreen_seam.hide();
                reset_bar_hover_and_anim_to_rest(&mut self.bars[idx]);
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], &self.cfg, false, None);
                }
            }
            if let Some(proxy) = &self.tray_proxy {
                proxy.set_visible(false);
            }
            self.sync_interact_timer();
            return false;
        }
        let now = Instant::now();
        if self.cfg.fullscreen_avoidance {
            self.last_fs_check_at = now;
        }
        if self
            .last_explicit_activate
            .is_some_and(|(_, at)| now.duration_since(at) > Duration::from_millis(1200))
        {
            self.last_explicit_activate = None;
        }
        let in_grace = self
            .fullscreen_transition_grace_until
            .is_some_and(|until| now < until);
        let mut cur_pt = POINT::default();
        let has_cur = unsafe { GetCursorPos(&mut cur_pt).is_ok() };
        let btn_down = crate::native::is_primary_mouse_button_down();
        let cur_fg = unsafe { GetForegroundWindow() };
        let fg_is_our = !cur_fg.0.is_null() && self.is_bar_chrome_hwnd(cur_fg);
        let fg_is_shell_summon = if cur_fg.0.is_null() || fg_is_our {
            false
        } else if unsafe {
            !IsWindowVisible(cur_fg).as_bool()
                || IsIconic(cur_fg).as_bool()
                || crate::native::is_window_cloaked_native(cur_fg)
        } {
            false
        } else {
            let mut cls = [0u16; 96];
            let clen = unsafe { GetClassNameW(cur_fg, &mut cls) };
            let cname = if clen > 0 {
                String::from_utf16_lossy(&cls[..clen as usize])
            } else {
                String::new()
            };
            let ex = unsafe { GetWindowLongPtrW(cur_fg, GWL_EXSTYLE) as u32 };
            let exe = crate::native::window_exe_name(cur_fg);
            crate::native::is_shell_taskbar_summon_foreground(exe.as_deref(), &cname, ex)
        };
        let fg_is_transient_menu = !cur_fg.0.is_null()
            && !fg_is_our
            && !fg_is_shell_summon
            && self.is_transient_tray_or_menu_hwnd(cur_fg);
        let bar_under_cursor = if btn_down && has_cur {
            self.bar_overlay_hwnd_at_screen_point(cur_pt)
        } else {
            None
        };

        let fg_mon_handle = (!cur_fg.0.is_null()).then(|| unsafe {
            MonitorFromWindow(cur_fg, MONITOR_DEFAULTTONEAREST).0 as isize
        });
        let mut need_render = false;
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let mut entered_fs = false;
        let mut tracked_fs_raws = [0isize; MAX_TRACKED_FS_HWNDS];
        let mut tracked_fs_len = 0usize;
        for idx in 0..self.bars.len() {
            let mon_handle = self.bars[idx].mon.handle;
            let fg_summons_this_bar = fg_summons_bar_on_monitor(
                fg_is_our,
                fg_is_shell_summon,
                fg_mon_handle,
                mon_handle,
            );
            let fg_is_transient_menu_here =
                fg_is_transient_menu && fg_mon_handle == Some(mon_handle);
            let allow_bg_z_scan = should_allow_fullscreen_bg_z_scan(
                fg_is_our,
                fg_is_shell_summon,
                fg_is_transient_menu,
                self.bars[idx].fullscreen_summoned_for.is_some(),
                fg_mon_handle,
                mon_handle,
            );
            let active_fs = if self.cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor_ex(
                    &self.bars[idx].mon,
                    allow_bg_z_scan,
                )
            } else {
                None
            };
            if self.cfg.fullscreen_avoidance {
                self.bars[idx].cached_fs_active = active_fs.is_some();
            }
            let was_known_fs = active_fs.is_some_and(|fs_h| {
                self.known_fullscreen_monitors
                    .get(&(fs_h.0 as isize))
                    .is_some_and(|mons| mons.contains(&mon_handle))
            });
            if let Some(fs_h) = active_fs {
                let fs_raw = fs_h.0 as isize;
                if tracked_fs_len < MAX_TRACKED_FS_HWNDS
                    && !tracked_fs_raws[..tracked_fs_len].contains(&fs_raw)
                {
                    tracked_fs_raws[tracked_fs_len] = fs_raw;
                    tracked_fs_len += 1;
                }
                self.bars[idx].last_fullscreen_hwnd = Some(fs_raw);
                let tracked = self
                    .known_fullscreen_monitors
                    .entry(fs_raw)
                    .or_default();
                if !tracked.contains(&mon_handle) {
                    tracked.push(mon_handle);
                }
            } else {
                let mon = &self.bars[idx].mon;
                self.known_fullscreen_monitors.retain(|&raw_h, tracked_mons| {
                    if !tracked_mons.contains(&mon_handle) {
                        return !tracked_mons.is_empty();
                    }
                    let hw = HWND(raw_h as *mut _);
                    let valid_or_iconic =
                        unsafe { IsWindow(hw).as_bool() && IsIconic(hw).as_bool() };
                    let still_fs = unsafe { IsWindow(hw).as_bool() }
                        && crate::native::is_hwnd_still_fullscreen_on_monitor(hw, mon);
                    if !(valid_or_iconic || still_fs) {
                        tracked_mons.retain(|&m| m != mon_handle);
                    }
                    !tracked_mons.is_empty()
                });
                if self.bars[idx].hidden_for_fullscreen {
                    if let Some(prev_fs) = self.bars[idx].last_fullscreen_hwnd {
                        if fg_summons_this_bar
                            && (crate::native::is_hwnd_still_fullscreen_on_monitor(
                                HWND(prev_fs as *mut _),
                                &self.bars[idx].mon,
                            ) || crate::native::is_summoned_fullscreen_hwnd_alive_on_monitor(
                                HWND(prev_fs as *mut _),
                                &self.bars[idx].mon,
                            ))
                        {
                            self.bars[idx].fullscreen_summoned_for = Some(prev_fs);
                        }
                    }
                } else if let Some(summoned_h) = self.bars[idx].fullscreen_summoned_for {
                    let still_alive = if summoned_h != 0 {
                        crate::native::is_summoned_fullscreen_hwnd_alive_on_monitor(
                            HWND(summoned_h as *mut _),
                            &self.bars[idx].mon,
                        )
                    } else {
                        fg_summons_this_bar
                    };
                    if should_clear_fullscreen_summoned(
                        still_alive,
                        !cur_fg.0.is_null(),
                        fg_summons_this_bar,
                        fg_is_transient_menu_here,
                    ) {
                        self.bars[idx].fullscreen_summoned_for = None;
                    }
                } else if let Some(prev_fs) = self.bars[idx].last_fullscreen_hwnd {
                    if !crate::native::is_hwnd_still_fullscreen_on_monitor(
                        HWND(prev_fs as *mut _),
                        &self.bars[idx].mon,
                    ) {
                        self.bars[idx].last_fullscreen_hwnd = None;
                    }
                }
            }

            let mut restore_topmost_after_pre_hide = false;
            if let Some((target_raw, prev_fg_raw, until)) =
                self.bars[idx].pre_hidden_for_fullscreen_until
            {
                if active_fs.is_some() || now >= until {
                    self.bars[idx].pre_hidden_for_fullscreen_until = None;
                    restore_topmost_after_pre_hide = active_fs.is_none();
                } else {
                    let target_h = HWND(target_raw as *mut _);
                    let still_restoring = unsafe {
                        IsWindow(target_h).as_bool()
                            && (IsIconic(target_h).as_bool() || is_remote_desktop_window(target_h))
                    };
                    let fg_ok = cur_fg.0.is_null()
                        || fg_is_our
                        || (prev_fg_raw != 0
                            && unsafe {
                                crate::native::hwnd_matches_target_or_owned(
                                    cur_fg,
                                    HWND(prev_fg_raw as *mut _),
                                )
                            })
                        || unsafe {
                            crate::native::hwnd_matches_target_or_owned(cur_fg, target_h)
                                || crate::native::is_window_foreground_or_same_app(
                                    target_h,
                                    None,
                                    &[],
                                )
                        };
                    if !should_hold_fullscreen_pre_hide(still_restoring, fg_ok, now < until) {
                        self.bars[idx].pre_hidden_for_fullscreen_until = None;
                        restore_topmost_after_pre_hide = true;
                    }
                }
            }

            let cursor_pressing_on_bar = bar_under_cursor == Some(self.bars[idx].overlay_hwnd);
            let detected_elapsed = if active_fs.is_some() && !in_grace && !cursor_pressing_on_bar {
                let since = *self.bars[idx].fullscreen_detected_since.get_or_insert(now);
                Some(now.duration_since(since))
            } else {
                self.bars[idx].fullscreen_detected_since = None;
                None
            };
            let fg_matches_active_fs = active_fs.is_some_and(|fs_h| {
                (!cur_fg.0.is_null()
                    && unsafe { crate::native::hwnd_matches_target_or_owned(cur_fg, fs_h) })
                    || crate::native::is_window_foreground_or_same_app(fs_h, None, &[])
            });
            let is_rdp_fs = active_fs.is_some_and(is_remote_desktop_window);
            let explicitly_activated_fs = active_fs.is_some_and(|fs_h| {
                self.last_explicit_activate.is_some_and(|(act_raw, at)| {
                    now.duration_since(at) <= Duration::from_millis(1200)
                        && unsafe {
                            crate::native::hwnd_matches_target_or_owned(
                                fs_h,
                                HWND(act_raw as *mut _),
                            )
                        }
                })
            });
            let confirm_delay = fullscreen_confirm_delay_for_bar(
                rude_activated,
                fg_matches_active_fs,
                is_rdp_fs,
                explicitly_activated_fs || was_known_fs || immediate_fg_fs,
            );
            let hide_fs = should_confirm_fullscreen_hide(
                self.bars[idx].hidden_for_fullscreen,
                active_fs.is_some(),
                in_grace,
                cursor_pressing_on_bar,
                detected_elapsed,
                confirm_delay,
            );
            if hide_fs {
                self.bars[idx].fullscreen_summoned_for = None;
                self.bars[idx].fullscreen_detected_since = None;
                self.bars[idx].pre_hidden_for_fullscreen_until = None;
            }
            if hide_fs != self.bars[idx].hidden_for_fullscreen || restore_topmost_after_pre_hide {
                let changed_hide = hide_fs != self.bars[idx].hidden_for_fullscreen;
                self.bars[idx].hidden_for_fullscreen = hide_fs;
                if changed_hide && hide_fs {
                    entered_fs = true;
                    reset_bar_hover_and_anim_to_rest(&mut self.bars[idx]);
                }
                let pre_hidden = self.bars[idx].pre_hidden_for_fullscreen_until.is_some();
                let vis = !hide_fs && !self.bars[idx].auto_hidden && !pre_hidden;
                if vis && (changed_hide || restore_topmost_after_pre_hide) {
                    let b = &mut self.bars[idx];
                    if has_cur
                        && !b.drag_active
                        && !b.tray_drag_active
                        && b.ctx_locked_cursor_x.is_none()
                        && is_cursor_outside_bar_interactive_area(
                            self.cfg.bar_edge,
                            b.bar_x,
                            b.bar_y,
                            b.bar_w,
                            b.bar_h,
                            b.ov_x,
                            b.ov_y,
                            b.scale,
                            &b.slots,
                            cur_pt,
                        )
                    {
                        clear_bar_transient_hover(b);
                    }
                    self.render_bar(idx);
                }
                if idx == proxy_host_idx {
                    if let Some(proxy) = &self.tray_proxy {
                        proxy.set_visible(vis);
                        if vis {
                            proxy.keep_topmost(
                                true,
                                bar_bottom_visible_hwnd(&self.bars[idx], &self.cfg),
                            );
                        }
                    }
                }
                let above_anchor = if idx == proxy_host_idx {
                    self.host_overlay_above_anchor()
                } else {
                    None
                };
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], &self.cfg, vis, above_anchor);
                }
                if changed_hide && hide_fs {
                    reset_bar_auto_hide_transform(&mut self.bars[idx], true);
                }
                if (changed_hide || restore_topmost_after_pre_hide) && !hide_fs {
                    need_render = true;
                }
            } else if should_rehide_leaked_fullscreen_bar(
                hide_fs,
                self.bars[idx].hidden_for_fullscreen,
                unsafe { IsWindowVisible(self.bars[idx].overlay_hwnd).as_bool() },
                unsafe { IsWindowVisible(self.bars[idx].backdrop_hwnd).as_bool() },
            ) {
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], &self.cfg, false, None);
                }
            }
            if self.bars[idx].hidden_for_fullscreen {
                if let Some(fs_hwnd) = active_fs {
                    let mut fs_rc = RECT::default();
                    if unsafe { GetWindowRect(fs_hwnd, &mut fs_rc).is_ok() } {
                        let mon_bounds = self.bars[idx].mon.bounds;
                        self.bars[idx]
                            .fullscreen_seam
                            .show_for(fs_hwnd, fs_rc, mon_bounds);
                    } else {
                        self.bars[idx].fullscreen_seam.hide();
                    }
                } else {
                    self.bars[idx].fullscreen_seam.hide();
                }
            } else {
                self.bars[idx].fullscreen_seam.hide();
            }
        }
        for (slot, raw) in TRACKED_FS_HWNDS.iter().zip(tracked_fs_raws.iter()) {
            slot.store(*raw, Ordering::Relaxed);
        }
        if entered_fs {
            self.hide_thumbnails_immediately();
            self.clear_tray_hover_immediately();
            self.close_all_open_flyouts();
        }
        if let (Some(proxy), Some(host_bar)) = (
            &self.tray_proxy,
            self.bars.get(proxy_host_idx).or_else(|| self.bars.first()),
        ) {
            let host_vis = !host_bar.hidden_for_fullscreen
                && !host_bar.auto_hidden
                && host_bar.pre_hidden_for_fullscreen_until.is_none();
            let was_vis = unsafe { IsWindowVisible(proxy.hwnd).as_bool() };
            proxy.set_visible(host_vis);
            if host_vis && !was_vis {
                proxy.keep_topmost(true, bar_bottom_visible_hwnd(host_bar, &self.cfg));
                let host_anchor = self.host_overlay_above_anchor();
                unsafe {
                    enforce_bar_z_order(host_bar, &self.cfg, true, host_anchor);
                }
            }
        }
        self.sync_interact_timer();
        let any_vis_motion = self.bars.iter().any(|b| {
            !b.hidden_for_fullscreen
                && !b.auto_hidden
                && b.pre_hidden_for_fullscreen_until.is_none()
                && (bar_has_unsettled_dock_motion(b)
                    || b.cursor_local.is_some()
                    || b.hovered_slot.is_some())
        });
        if need_render
            && (any_vis_motion
                || !self.app_attention.is_empty() && self.cfg.effective_notification_icon_effect() != NotificationIconEffect::Off
                || !self.tray_attention.is_empty() && self.cfg.tray_replaces_native_blink())
        {
            self.wake_vsync();
        }
        let now_any_fs = self.any_fullscreen_hidden();
        if now_any_fs != self.last_any_fullscreen_hidden {
            self.last_any_fullscreen_hidden = now_any_fs;
            self.pending_cmds.push(BarCommand::FullscreenHookStateChanged(now_any_fs));
        }
        need_render
    }

    pub(super) fn interact_tick(&mut self) {
        let now = Instant::now();
        if let Some(refit_at) = self.pending_workarea_refit_at {
            if now >= refit_at {
                self.pending_workarea_refit_at = None;
                self.pending_cmds.push(BarCommand::RefitMaximizedWorkarea);
            }
        }

        let pending_fs_confirm = self.bars.iter().any(|b| {
            b.fullscreen_detected_since.is_some() || b.pre_hidden_for_fullscreen_until.is_some()
        });
        let fs_period = Duration::from_millis(if pending_fs_confirm { 50 } else { 1000 });
        if self.cfg.fullscreen_avoidance
            && (pending_fs_confirm || !self.is_animating)
            && now.duration_since(self.last_fs_check_at) >= fs_period
        {
            self.last_fs_check_at = now;
            let _ = self.sync_fullscreen_visibility();
        } else if self.cfg.is_auto_hide_active()
            && !self.cfg.fullscreen_avoidance
            && !self.is_animating
            && now.duration_since(self.last_fs_check_at) >= Duration::from_secs(1)
        {
            self.last_fs_check_at = now;
            for bar in &mut self.bars {
                bar.cached_fs_active = is_fullscreen_active_on_monitor(&bar.mon);
            }
        }

        if self.bars_active() && !self.is_animating {
            let vol_osd_active = self.vol_osd_until.map(|u| Instant::now() < u).unwrap_or(false);
            let mut wake_stale_hover = false;
            let mut cur_pt: Option<POINT> = None;
            for bar in &mut self.bars {
                if bar.hidden_for_fullscreen
                    || bar.auto_hidden
                    || bar.pre_hidden_for_fullscreen_until.is_some()
                {
                    continue;
                }
                if !bar.drag_active
                    && !bar.tray_drag_active
                    && bar.ctx_locked_cursor_x.is_none()
                    && (bar.cursor_local.is_some()
                        || bar.hovered_slot.is_some()
                        || bar.hovered_control.is_some())
                    && !bar.overlay_hwnd.0.is_null()
                {
                    let pt = *cur_pt.get_or_insert_with(|| {
                        let mut p = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut p);
                        }
                        p
                    });
                    if is_cursor_outside_bar_interactive_area(
                        self.cfg.bar_edge,
                        bar.bar_x,
                        bar.bar_y,
                        bar.bar_w,
                        bar.bar_h,
                        bar.ov_x,
                        bar.ov_y,
                        bar.scale,
                        &bar.slots,
                        pt,
                    ) {
                        bar.cursor_local = None;
                        bar.mouse_leave_tracked = false;
                        bar.hovered_slot = None;
                        bar.hovered_control = None;
                        bar.pressed_control = None;
                        bar.thumb_click_suppressed = None;
                        if !vol_osd_active && !bar.tray_drag_over_overflow {
                            bar.tooltip_protrusions.clear();
                            sync_overlay_clip_region_for_bar(bar, &self.cfg);
                        }
                        bar.needs_render = true;
                        wake_stale_hover = true;
                    }
                }
                if bar_has_unsettled_dock_motion(bar) {
                    bar.needs_render = true;
                    wake_stale_hover = true;
                }
            }
            if wake_stale_hover {
                self.wake_vsync();
            }
        }

        let any_hovered_ctrl = self.bars.iter().any(|b| b.hovered_control.is_some());
        let ss_period = if self.tray_hover.is_some() {
            Duration::from_millis(100)
        } else if any_hovered_ctrl {
            Duration::from_millis(250)
        } else {
            Duration::from_millis(500)
        };
        if !self.bars_active() {
            self.last_screenshot_active = false;
        } else if now.duration_since(self.last_screenshot_check_at) >= ss_period {
            self.last_screenshot_check_at = now;
            self.last_screenshot_active = crate::native::is_screenshot_overlay_active();
        }
        let screenshot_active = self.last_screenshot_active;

        if self.cfg.hide_native_taskbar {
            if let Some(until) = self.native_hide_enforce_until {
                if now < until {
                    if now.duration_since(self.last_native_enforce_check_at)
                        >= Duration::from_millis(100)
                    {
                        self.last_native_enforce_check_at = now;
                        enforce_native_taskbar_hidden();
                    }
                } else {
                    self.native_hide_enforce_until = None;
                }
            }
        } else {
            self.native_hide_enforce_until = None;
        }

        if screenshot_active || self.open_flyouts.ctx || !self.bars_active() {
            if self.tray_hover.is_some() || self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
                self.clear_tray_hover_immediately();
            }
        } else if let Some(sess) = &self.tray_hover {
            if let Some(left_at) = sess.left_at {
                let mut cur_pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut cur_pt);
                }
                let inside_app_popup = cursor_inside_tray_owner_popup(
                    sess.entry.owner_hwnd,
                    &sess.pre_existing_popups,
                    cur_pt,
                );
                if inside_app_popup {
                    if let Some(s) = &mut self.tray_hover {
                        s.left_at = Some(now);
                    }
                } else if now.duration_since(left_at) >= Duration::from_millis(260) {
                    if let Some(prev) = self.tray_hover.take() {
                        Self::send_tray_popup_close(self.tray_proxy.as_ref(), &prev);
                    }
                }
            } else {
                let entry_snap = sess.entry.clone();
                let anchor_rc = sess.anchor_rc;
                let mon_bounds = sess.mon_bounds;
                let scale = sess.scale;
                let prefer_above = sess.prefer_above;
                let entered_at = sess.entered_at;
                let mut popup_open_sent = sess.popup_open_sent;
                let mut popup_open_sent_at = sess.popup_open_sent_at;
                if entry_snap.version >= 4
                    && !popup_open_sent
                    && now.duration_since(entered_at) >= Duration::from_millis(250)
                {
                    let pt = POINT {
                        x: (anchor_rc.left + anchor_rc.right) / 2,
                        y: (anchor_rc.top + anchor_rc.bottom) / 2,
                    };
                    if let Some(p) = &self.tray_proxy {
                        p.update_icon_rect(&entry_snap, anchor_rc);
                        p.forward_mouse(&entry_snap, NIN_POPUPOPEN, pt);
                    }
                    popup_open_sent = true;
                    popup_open_sent_at = Some(now);
                    if let Some(s) = &mut self.tray_hover {
                        s.popup_open_sent = true;
                        s.popup_open_sent_at = Some(now);
                    }
                }

                let show_std = should_show_standard_tooltip(&entry_snap);
                if show_std {
                    if now.duration_since(entered_at) >= Duration::from_millis(250) {
                        if let Some(tt) = &mut self.tray_tooltip {
                            let pal = ThemePalette::for_flyout(&self.cfg);
                            tt.show_or_update(
                                &entry_snap.tooltip,
                                anchor_rc,
                                mon_bounds,
                                scale,
                                prefer_above,
                                &pal,
                                self.cfg.is_dark(),
                            );
                        }
                    }
                } else if popup_open_sent {
                    if let Some(sent_at) = popup_open_sent_at {
                        if now.duration_since(sent_at) >= Duration::from_millis(90) {
                            let popped_hwnd = self
                                .tray_hover
                                .as_ref()
                                .and_then(|s| {
                                    find_new_tray_owner_popup(
                                        entry_snap.owner_hwnd,
                                        &s.pre_existing_popups,
                                    )
                                });
                            if let Some(pop_h) = popped_hwnd {
                                let mut prc = RECT::default();
                                if unsafe {
                                    windows::Win32::UI::WindowsAndMessaging::GetWindowRect(
                                        pop_h, &mut prc,
                                    )
                                    .is_ok()
                                } {
                                    if let Some(s) = &mut self.tray_hover {
                                        s.popup_rc = Some(prc);
                                        if s.aim_anchor.is_none() {
                                            let mut apt = POINT::default();
                                            unsafe {
                                                let _ = GetCursorPos(&mut apt);
                                            }
                                            s.aim_anchor = Some(apt);
                                            s.aim_until = Some(now + Duration::from_millis(380));
                                        }
                                    }
                                }
                                if let Some(tt) = &mut self.tray_tooltip {
                                    tt.hide();
                                }
                            } else if !entry_snap.tooltip.trim().is_empty() {
                                if let Some(tt) = &mut self.tray_tooltip {
                                    let pal = ThemePalette::for_flyout(&self.cfg);
                                    tt.show_or_update(
                                        &entry_snap.tooltip,
                                        anchor_rc,
                                        mon_bounds,
                                        scale,
                                        prefer_above,
                                        &pal,
                                        self.cfg.is_dark(),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some((_, since)) = self.tray_neighbor_dwell {
            if now.duration_since(since) >= Duration::from_millis(140) {
                if let Some((next_args, _)) = self.tray_neighbor_dwell.take() {
                    let mut pt_now = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt_now);
                    }
                    let inside_tray_popup = self.tray_hover.as_ref().is_some_and(|sess| {
                        cursor_inside_tray_owner_popup(
                            sess.entry.owner_hwnd,
                            &sess.pre_existing_popups,
                            pt_now,
                        )
                    });
                    if !inside_tray_popup {
                        if let Some(s) = &mut self.tray_hover {
                            s.aim_until = None;
                        }
                        self.update_tray_hover(Some(next_args));
                    }
                }
            }
        }

        let tray_hover_popup = self.tray_hover.as_ref().map(|session| {
            let rect = session.anchor_rc;
            (
                session.entry.owner_hwnd,
                POINT {
                    x: (rect.left + rect.right) / 2,
                    y: (rect.top + rect.bottom) / 2,
                },
                &session.pre_existing_popups,
            )
        });
        let prev_external_fg = self.last_external_fg.map(|(h, _)| HWND(h as *mut _));
        let overflow_open_idle = self
            .tray_overflow
            .as_ref()
            .is_some_and(|popup| popup.visible && !popup.pending_click_close);
        if !screenshot_active && !self.open_flyouts.ctx && self.bars_active() {
            if let Some(tt) = &self.tray_tooltip {
                tt.ensure_above_layers(|hwnd| {
                    self.tray_overflow.as_ref().is_some_and(|popup| hwnd == popup.hwnd)
                        || self
                            .bars
                            .iter()
                            .any(|bar| hwnd == bar.overlay_hwnd || hwnd == bar.backdrop_hwnd)
                });
            }
        }
        sync_tray_popup_layers(
            !screenshot_active && self.bars_active(),
            tray_hover_popup,
            prev_external_fg,
            overflow_open_idle,
            |hwnd| {
                self.bars.iter().any(|bar| hwnd == bar.overlay_hwnd || hwnd == bar.backdrop_hwnd)
                    || self.tray_proxy.as_ref().is_some_and(|proxy| hwnd == proxy.hwnd)
                    || self.tray_overflow.as_ref().is_some_and(|popup| hwnd == popup.hwnd)
                    || self.tray_tooltip.as_ref().is_some_and(|popup| hwnd == popup.hwnd)
            },
        );
        if self.cfg.hide_native_taskbar && self.bars_active() {
            let mut docked_moved = false;
            if let Some((right, top, height, _)) = self.last_plugin_slot {
                if self.plugins.sync_docked_position(right, top, height) {
                    docked_moved = true;
                    if let Some(proxy) = &self.tray_proxy {
                        proxy.sync_plugin_clip();
                    }
                }
            }
            if docked_moved
                || now.duration_since(self.last_host_anchor_check_at) >= Duration::from_millis(500)
            {
                self.last_host_anchor_check_at = now;
                self.ensure_host_overlay_below_anchor_with_screenshot(screenshot_active);
            }
        }

        self.tick_thumbnail_timers(now, screenshot_active);

        let auto_hide_mode = self.cfg.effective_auto_hide_mode();
        let needs_occupancy_poll = matches!(
            auto_hide_mode,
            AutoHideMode::DodgeWindows | AutoHideMode::DodgeMaximized
        ) || self.cfg.maximized_bar_style != MaximizedBarStyle::Keep;
        let mut dynamic_style_need_render = false;
        if needs_occupancy_poll
            && self.bars_active()
            && !screenshot_active
            && !self.is_animating
            && now.duration_since(self.last_occupancy_check_at) >= Duration::from_millis(220)
        {
            self.last_occupancy_check_at = now;
            let mut snap_updates: Vec<usize> = Vec::new();
            for idx in 0..self.bars.len() {
                if self.bars[idx].hidden_for_fullscreen
                    || self.bars[idx].pre_hidden_for_fullscreen_until.is_some()
                {
                    continue;
                }
                let bar_rc = RECT {
                    left: self.bars[idx].bar_x,
                    top: self.bars[idx].bar_y,
                    right: self.bars[idx].bar_x + self.bars[idx].bar_w,
                    bottom: self.bars[idx].bar_y + self.bars[idx].bar_h,
                };
                let occ = crate::native::query_monitor_window_occupancy(&self.bars[idx].mon, bar_rc);
                let prev_max = self.bars[idx].has_maximized_window;
                self.bars[idx].window_overlaps_bar = occ.overlaps_bar;
                self.bars[idx].has_maximized_window = occ.has_maximized;
                if self.cfg.maximized_bar_style == MaximizedBarStyle::SnapToEdge
                    && self.cfg.bar_style == BarStyle::FloatingDock
                {
                    let want_snap = occ.has_maximized;
                    if want_snap != self.bars[idx].dynamic_maximized_snapped {
                        self.bars[idx].dynamic_maximized_snapped = want_snap;
                        snap_updates.push(idx);
                    }
                } else if self.cfg.maximized_bar_style == MaximizedBarStyle::EnhanceBackdrop
                    && occ.has_maximized != prev_max
                {
                    self.bars[idx].dock_surface_cache.invalidate();
                    self.bars[idx].needs_render = true;
                    dynamic_style_need_render = true;
                }
            }
            for idx in snap_updates {
                self.apply_single_bar_dynamic_style(idx);
                dynamic_style_need_render = true;
            }
            if dynamic_style_need_render && !self.cfg.is_auto_hide_active() {
                self.render_dirty_bars();
            }
        }

        if self.cfg.is_auto_hide_active() && self.bars_active() && !screenshot_active {
            let animate_reveal = self.cfg.animations_enabled && !self.keep_native_preview;
            let refresh_fg = !self.cfg.auto_hide_excluded_apps.is_empty()
                && now.duration_since(self.last_fg_exe_check_at) >= Duration::from_millis(200);
            if refresh_fg {
                self.last_fg_exe_check_at = now;
            }
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let trig_px = self.cfg.auto_hide_trigger_px.clamp(1, 12);
            let show_delay = Duration::from_millis(self.cfg.auto_hide_show_delay_ms as u64);
            let hide_delay = Duration::from_millis(self.cfg.auto_hide_hide_delay_ms as u64);
            let mut any_revealed = false;
            let mut need_render = dynamic_style_need_render;

            let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
            let above_anchor_host = self
                .tray_proxy
                .as_ref()
                .map(|p| p.hwnd)
                .or_else(|| self.plugins.primary_overlay_anchor());
            let fg_hwnd = unsafe { GetForegroundWindow() };
            let fg_is_chrome = self.is_bar_chrome_hwnd(fg_hwnd);
            let fg_mon_handle = (!fg_hwnd.0.is_null()).then(|| unsafe {
                MonitorFromWindow(fg_hwnd, MONITOR_DEFAULTTONEAREST).0 as isize
            });
            for idx in 0..self.bars.len() {
                let mon_handle = self.bars[idx].mon.handle;
                let thumb_open_here = ((self.thumbnails.as_ref().is_some_and(|t| t.visible)
                    || self.thumb_grace_until.is_some()
                    || self.thumb_aim_until.is_some_and(|u| now < u))
                    && self.thumb_source_bar.is_none_or(|b| b == idx))
                    || self.hover_thumb_since.is_some_and(|(b, _, _)| b == idx);
                let tray_overflow_here = self
                    .tray_overflow
                    .as_ref()
                    .is_some_and(|p| p.visible && p.owner_bar_idx.is_none_or(|b| b == idx));
                let app_overflow_here = self
                    .app_overflow
                    .as_ref()
                    .is_some_and(|p| p.visible && p.owner_bar_idx.is_none_or(|b| b == idx));
                let flyout_open_here = self.open_flyouts.any_open_on_monitor(mon_handle)
                    || tray_overflow_here
                    || app_overflow_here
                    || thumb_open_here;
                if refresh_fg {
                    let mon_copy = self.bars[idx].mon.clone();
                    let fg_exe = crate::native::foreground_exe_name_on_monitor(&mon_copy);
                    self.cached_fg_exe.insert(idx, fg_exe);
                }
                let fg_excluded = self
                    .cached_fg_exe
                    .get(&idx)
                    .and_then(|o| o.as_ref())
                    .map(|exe| {
                        self.cfg
                            .auto_hide_excluded_apps
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(exe))
                    })
                    .unwrap_or(false);
                let fs_active_here = self.bars[idx].hidden_for_fullscreen
                    || self.bars[idx].fullscreen_detected_since.is_some()
                    || self.bars[idx].cached_fs_active;

                let above_anchor = if idx == proxy_host_idx {
                    above_anchor_host
                } else {
                    None
                };
                let bar = &mut self.bars[idx];
                if bar.hidden_for_fullscreen || bar.pre_hidden_for_fullscreen_until.is_some() {
                    bar.auto_hide_hover_since = None;
                    bar.auto_hide_leave_since = None;
                    continue;
                }
                let bounds = bar.layout_bounds;
                let near_trigger =
                    cursor_in_auto_hide_trigger_band(self.cfg.bar_edge, bounds, trig_px, pt);
                let band_margin = compute_auto_hide_band_margin_px(
                    if self.cfg.bar_edge.is_vertical() { bar.bar_w } else { bar.bar_h },
                    bar.scale,
                    self.cfg.effective_magnification_enabled(bar.mon.is_primary),
                    self.cfg.max_zoom_scale,
                    bar.cursor_local.is_some() || bar.hovered_slot.is_some(),
                );
                let near_bar_band = cursor_in_auto_hide_keep_band_rect(
                    self.cfg.bar_edge,
                    bounds,
                    RECT {
                        left: bar.bar_x,
                        top: bar.bar_y,
                        right: bar.bar_x + bar.bar_w,
                        bottom: bar.bar_y + bar.bar_h,
                    },
                    band_margin,
                    pt,
                );
                let drag_active = bar.drag_from.is_some() || bar.tray_drag_id.is_some();
                let summoned_focused = bar.fullscreen_summoned_for.is_some()
                    && fg_is_chrome
                    && fg_mon_handle == Some(mon_handle);
                let keyboard_focused = fg_is_chrome
                    && fg_hwnd == bar.overlay_hwnd
                    && crate::accessibility::focus_rect(bar.overlay_hwnd).is_some();
                let keep_shown = flyout_open_here || drag_active || summoned_focused || keyboard_focused;
                let wants_hide = should_bar_dodge_hide(
                    auto_hide_mode,
                    bar.window_overlaps_bar,
                    bar.has_maximized_window,
                );

                if !wants_hide {
                    bar.auto_hide_hover_since = None;
                    bar.auto_hide_leave_since = None;
                    if bar.auto_hidden {
                        start_bar_auto_hide_reveal(bar, &self.cfg, animate_reveal);
                        if idx == proxy_host_idx {
                            if let Some(proxy) = &self.tray_proxy {
                                proxy.set_visible(true);
                                proxy.keep_topmost(true, bar_bottom_visible_hwnd(bar, &self.cfg));
                            }
                        }
                        unsafe {
                            enforce_bar_z_order(bar, &self.cfg, true, above_anchor);
                        }
                        need_render = true;
                        any_revealed = true;
                    } else if bar.auto_hiding_out {
                        bar.auto_hiding_out = false;
                        bar.auto_hide_slide.set_target(0.0);
                        any_revealed = true;
                    }
                } else if bar.auto_hidden {
                    bar.auto_hide_leave_since = None;
                    if (fg_excluded || fs_active_here) && !keep_shown {
                        bar.auto_hide_hover_since = None;
                        continue;
                    }
                    if keep_shown {
                        bar.auto_hide_hover_since = None;
                        start_bar_auto_hide_reveal(bar, &self.cfg, animate_reveal);
                        if idx == proxy_host_idx {
                            if let Some(proxy) = &self.tray_proxy {
                                proxy.set_visible(true);
                                proxy.keep_topmost(true, bar_bottom_visible_hwnd(bar, &self.cfg));
                            }
                        }
                        unsafe {
                            enforce_bar_z_order(bar, &self.cfg, true, above_anchor);
                        }
                        need_render = true;
                        any_revealed = true;
                    } else if near_trigger {
                        let started = *bar.auto_hide_hover_since.get_or_insert(now);
                        if now.duration_since(started) >= show_delay {
                            bar.auto_hide_hover_since = None;
                            start_bar_auto_hide_reveal(bar, &self.cfg, animate_reveal);
                            if idx == proxy_host_idx {
                                if let Some(proxy) = &self.tray_proxy {
                                    proxy.set_visible(true);
                                    proxy.keep_topmost(true, bar_bottom_visible_hwnd(bar, &self.cfg));
                                }
                            }
                            unsafe {
                                enforce_bar_z_order(bar, &self.cfg, true, above_anchor);
                            }
                            need_render = true;
                            any_revealed = true;
                        }
                    } else {
                        bar.auto_hide_hover_since = None;
                    }
                } else {
                    bar.auto_hide_hover_since = None;
                    if keep_shown || near_bar_band || (bar.auto_hiding_out && near_trigger) {
                        bar.auto_hide_leave_since = None;
                        if bar.auto_hiding_out {
                            bar.auto_hiding_out = false;
                            bar.auto_hide_slide.set_target(0.0);
                            any_revealed = true;
                        }
                    } else if !bar.auto_hiding_out {
                        let left_at = *bar.auto_hide_leave_since.get_or_insert(now);
                        if now.duration_since(left_at) >= hide_delay {
                            bar.auto_hide_leave_since = None;
                            if animate_reveal {
                                bar.auto_hiding_out = true;
                                bar.hovered_slot = None;
                                bar.hovered_control = None;
                                bar.cursor_local = None;
                                bar.mouse_leave_tracked = false;
                                bar.thumb_click_suppressed = None;
                                bar.auto_hide_slide.set_target(1.0);
                                any_revealed = true;
                            } else {
                                bar.auto_hidden = true;
                                bar.auto_hiding_out = false;
                                reset_bar_hover_and_anim_to_rest(bar);
                                unsafe { enforce_bar_z_order(bar, &self.cfg, false, None); }
                                if idx == proxy_host_idx {
                                    if let Some(proxy) = &self.tray_proxy {
                                        proxy.set_visible(false);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if any_revealed {
                if self
                    .bars
                    .get(proxy_host_idx)
                    .or_else(|| self.bars.first())
                    .is_some_and(bar_is_effectively_visible)
                {
                    self.plugins.keep_above_bar();
                }
                self.wake_vsync();
            }
            if need_render && !self.is_animating {
                self.render_all();
            }
        }
        if self.refresh_live_backdrop_luma(screenshot_active) && !self.is_animating {
            self.render_dirty_bars();
        }
        self.sync_interact_timer();
    }

    pub(super) fn drain_live_backdrop_luma(&mut self) -> bool {
        let samples = match self.live_backdrop_luma_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(samples)) => {
                self.live_backdrop_luma_rx = None;
                samples
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) => return false,
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.live_backdrop_luma_rx = None;
                return false;
            }
            None => return false,
        };
        if self.remote_compat_active
            || !matches!(
                self.cfg.material,
                BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
            )
        {
            return false;
        }
        let mut any_changed = false;
        for sample in samples {
            let Some(bar) = self.bars.iter_mut().find(|b| b.mon.handle == sample.mon_handle) else {
                continue;
            };
            if bar.live_backdrop_luma.as_deref().is_none_or(|previous| {
                backdrop_strip_changed(previous, &sample.strip, sample.tint_luma, sample.tint_a)
            }) {
                // Keep the accepted sample as the baseline so gradual wallpaper changes accumulate.
                bar.live_backdrop_luma = Some(sample.strip.into());
                bar.needs_render = true;
                any_changed = true;
            }
        }
        any_changed
    }

    pub(super) fn refresh_live_backdrop_luma(&mut self, screenshot_active: bool) -> bool {
        let any_changed = self.drain_live_backdrop_luma();
        if self.live_backdrop_luma_rx.is_some() {
            return any_changed;
        }
        if self.remote_compat_active
            || screenshot_active
            || self.is_animating
            || self.app_switch_is_settling()
            || !matches!(
                self.cfg.material,
                BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
            )
        {
            return any_changed;
        }
        let any_flyout_open = self.open_flyouts.any_open()
            || self.tray_overflow.as_ref().is_some_and(|p| p.visible)
            || self.app_overflow.as_ref().is_some_and(|p| p.visible)
            || self.thumbnails.as_ref().is_some_and(|t| t.visible);
        if any_flyout_open {
            return any_changed;
        }
        let now = Instant::now();
        let mut due_indices = Vec::new();
        let mut requests = Vec::new();
        for (idx, bar) in self.bars.iter().enumerate() {
            if !bar_is_effectively_visible(bar)
                || !bar.first_frame_presented
                || bar.hovered_slot.is_some()
                || bar.drag_active
                || bar.tray_drag_active
            {
                continue;
            }
            let wait = if bar.backdrop_resample_requested {
                Duration::ZERO
            } else {
                Duration::from_secs(4)
            };
            if bar
                .last_backdrop_sample_at
                .is_some_and(|t| now.duration_since(t) < wait)
            {
                continue;
            }
            let Some((sx, sy, sw, sh)) = compute_live_bar_sample_rect(
                bar.bar_x,
                bar.bar_y,
                bar.bar_w,
                bar.bar_h,
                bar.scale,
                self.cfg.bar_edge,
                self.cfg.bar_style,
                self.cfg.dock_corner_radius,
            ) else {
                continue;
            };
            let (tint_luma, tint_a) = bar.last_drawn_tint;
            due_indices.push(idx);
            requests.push(crate::render::LiveBarLumaRequest {
                mon_handle: bar.mon.handle,
                x_px: sx,
                y_px: sy,
                w_px: sw,
                h_px: sh,
                tint_luma,
                tint_a,
            });
        }
        if !requests.is_empty() {
            if let Some(rx) = crate::render::request_live_bar_strip_luma_batch(
                requests,
                self.main_hwnd,
                WM_APP_BACKDROP_LUMA_READY,
            ) {
                self.live_backdrop_luma_rx = Some(rx);
                for idx in due_indices {
                    if let Some(bar) = self.bars.get_mut(idx) {
                        bar.last_backdrop_sample_at = Some(now);
                        bar.backdrop_resample_requested = false;
                    }
                }
            }
        }
        any_changed
    }

    pub(super) fn refresh_native_app_order(&mut self) {
        if self.bars.iter().any(|bar| bar.drag_from.is_some()) {
            return;
        }
        if let Some(receiver) = &self.native_order_refresh {
            match receiver.try_recv() {
                Ok(order) if !order.is_empty() => self.native_app_order = order,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                _ => {}
            }
            self.native_order_refresh = None;
        }

        // Coalesce shell window changes and catch reorderings that do not generate one.
        let age = self.native_order_requested_at.elapsed();
        let periodic_interval = if self.cfg.hide_native_taskbar {
            Duration::from_secs(60)
        } else {
            Duration::from_secs(12)
        };
        if age >= periodic_interval
            || (self.native_order_dirty && age >= Duration::from_millis(800))
        {
            if let Some(receiver) = native_order::request() {
                self.native_order_refresh = Some(receiver);
                self.native_order_requested_at = Instant::now();
                self.native_order_dirty = false;
            }
        }
    }

    pub(super) fn schedule_next_clock_timer(&self) {
        if self.main_hwnd.0.is_null() {
            return;
        }
        let st = unsafe { GetLocalTime() };
        let displays_seconds = taskbar_time_format(&self.cfg).contains("ss") || self.cfg.clock_date_format.contains("ss");
        let needs_second_tick = displays_seconds || self.open_flyouts.cal || self.open_flyouts.clock_second_tick;
        let mut delay = compute_next_clock_timer_delay_for_mode_ms(&st, needs_second_tick);
        if let Some(until) = self.vol_osd_until {
            delay = until.saturating_duration_since(Instant::now()).as_millis().clamp(25, delay as u128) as u32;
        }
        unsafe {
            let _ = SetTimer(self.main_hwnd, CLOCK_TIMER_ID, delay, None);
        }
    }

    pub(super) fn sync_clock_if_changed(&mut self, force_render_now: bool) -> bool {
        let st = unsafe { GetLocalTime() };
        let key = taskbar_clock_key(&self.cfg, &st);
        let sec_key = (st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
        if sec_key != self.last_clock_second_key {
            self.last_clock_second_key = sec_key;
            self.pending_cmds.push(BarCommand::ClockSecondTick);
        }
        let mut clock_dirty = false;
        for bar in &mut self.bars {
            if self.cfg.clock_scope.visible_on(bar.mon.is_primary) && bar.cached_clock_key != key {
                bar.needs_render = true;
                clock_dirty = true;
            }
        }
        if clock_dirty && (force_render_now || !self.is_animating) {
            self.render_dirty_bars();
        }
        clock_dirty
    }

    pub(super) fn tick_thumbnail_timers(&mut self, now: Instant, screenshot_active: bool) {
        if screenshot_active || self.any_flyout_blocks_thumbnails() {
            if self.hover_thumb_since.is_some()
                || self.thumbnails.as_ref().is_some_and(|t| t.visible)
            {
                self.hide_thumbnails_immediately();
            }
            return;
        }
        let thumb_visible = self.thumbnails.as_ref().is_some_and(|t| t.visible);
        if self.cfg.show_thumbnails {
            if !thumb_visible {
                if let Some((b_idx, s_idx, entry_key)) = self.bars.iter().enumerate().find_map(|(bi, b)| {
                    let si = b.hovered_slot?;
                    if b.cursor_local.is_none() || b.drag_active || b.tray_drag_active {
                        return None;
                    }
                    let entry = b.entries.get(si)?;
                    if entry.windows.is_empty()
                        || b.thumb_click_suppressed.as_deref() == Some(entry.key.as_str())
                    {
                        return None;
                    }
                    Some((bi, si, entry.key.as_str()))
                }) {
                    let _ = entry_key;
                    if self
                        .hover_thumb_since
                        .is_none_or(|(hb, hs, _)| hb != b_idx || hs != s_idx)
                    {
                        self.hover_thumb_since = Some((b_idx, s_idx, now));
                    }
                }
            }
            if let Some((b_idx, s_idx, since)) = self.hover_thumb_since {
                let delay = Duration::from_millis(self.cfg.thumb_hover_delay_ms.clamp(50, 1500).into());
                if now.duration_since(since) >= delay {
                    self.hover_thumb_since = None;
                    if self.bars.get(b_idx).is_some_and(|b| b.hovered_slot == Some(s_idx)) {
                        self.show_thumbnail_for_slot(b_idx, s_idx);
                    }
                }
            }
            if let Some((b_idx, s_idx, since, delay)) = self.thumb_neighbor_dwell {
                if now.duration_since(since) >= delay {
                    let mut pt = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt);
                    }
                    let in_thumb = self
                        .thumbnails
                        .as_ref()
                        .is_some_and(|t| t.contains_or_near_screen_pt(pt, 14));
                    if in_thumb {
                        self.thumb_neighbor_dwell = None;
                    } else if self.bars.get(b_idx).is_some_and(|b| b.hovered_slot == Some(s_idx)) {
                        self.thumb_neighbor_dwell = None;
                        let can_preview = self
                            .bars
                            .get(b_idx)
                            .and_then(|b| b.entries.get(s_idx))
                            .is_some_and(|e| !e.windows.is_empty());
                        if can_preview {
                            self.show_thumbnail_for_slot(b_idx, s_idx);
                        } else {
                            self.hide_thumbnails_immediately();
                        }
                    } else {
                        self.thumb_neighbor_dwell = None;
                    }
                }
            }
        } else {
            self.hover_thumb_since = None;
            self.thumb_neighbor_dwell = None;
        }
        if let Some(grace_until) = self.thumb_grace_until {
            if now >= grace_until {
                self.thumb_grace_until = None;
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                let in_thumb = self
                    .thumbnails
                    .as_ref()
                    .map(|t| t.contains_or_near_screen_pt(pt, 14))
                    .unwrap_or(false);
                let hovering_source_slot = self.bars.iter().enumerate().any(|(bi, b)| {
                    self.thumb_source_bar == Some(bi)
                        && b.hovered_slot.is_some_and(|si| {
                            b.entries.get(si).map(|e| &e.key) == self.thumb_source_key.as_ref()
                        })
                });
                let in_active_corridor = !in_thumb
                    && self
                        .thumbnails
                        .as_ref()
                        .and_then(|t| t.screen_rect())
                        .zip(self.thumb_aim_anchor)
                        .is_some_and(|(rc, anchor)| {
                            self.thumb_aim_until.is_some_and(|u| now <= u)
                                && point_in_thumb_aim_corridor(self.cfg.bar_edge, pt, anchor, rc, 14)
                        });
                if in_active_corridor {
                    self.thumb_grace_until = Some(now + Duration::from_millis(140));
                } else if !in_thumb && !hovering_source_slot {
                    self.clear_thumb_tracking();
                    if let Some(th) = &mut self.thumbnails {
                        th.hide();
                    }
                }
            }
        }
    }

    pub(super) fn slow_tick(&mut self) {
        let slow_tick_start = Instant::now();
        crate::native::poll_hotkey_resync();
        let urgent_device = self.engine.is_device_lost()
            || self.bars.is_empty()
            || self.bars.iter().any(|b| b.surface.is_device_lost());
        if urgent_device {
            self.queue_deferred_rebuild(false);
        } else if !(self.deferred_rebuild_pending || self.deferred_rebuild_timer_armed)
            && (PENDING_TOPOLOGY_RECONCILE.swap(false, Ordering::AcqRel)
                || self.monitors_layout_changed(&self.cfg))
        {
            self.queue_deferred_rebuild(false);
        } else if (self.engine.is_warp || self.bars.iter().any(|b| b.surface.is_warp))
            && !self.device_recovery_timer_armed
            && self.device_recovery_retries < MAX_DEVICE_RECOVERY_RETRIES
        {
            self.arm_device_recovery_retry();
        }
        if self.is_animating {
            return;
        }
        if !self.cfg.hide_native_taskbar
            && !self.is_native_takeover_pending()
            && crate::native::has_active_native_takeover_state()
        {
            let _ = crate::native::restore_native_taskbar_if_taken_over();
        }
        let screenshot_active = if self.bars_active() {
            crate::native::is_screenshot_overlay_active()
        } else {
            false
        };
        self.ensure_host_overlay_below_anchor_with_screenshot(screenshot_active);
        if !self.bars_active() {
            return;
        }
        let t_fs = Instant::now();
        let mut need_render = self.sync_fullscreen_visibility();
        if self.sync_remote_compat_state(false) {
            need_render = true;
        }
        if self.expire_stale_tray_blinks() {
            need_render = true;
        }
        let fs_ms = t_fs.elapsed().as_millis() as u64;
        if self.cfg.hide_native_taskbar && !self.is_native_takeover_pending() {
            enforce_native_taskbar_hidden();
            if !screenshot_active {
                if let Some(proxy) = &self.tray_proxy {
                    if !proxy.is_findwindow_winner() {
                        let _ = proxy.ensure_findwindow_over_hidden_explorer();
                    }
                }
            }
        }
        if self.is_animating {
            return;
        }
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let vis_state = compute_slow_tick_bar_visibility(
            self.bars.iter().map(bar_is_effectively_visible),
            host_idx,
        );

        let t_plugins = Instant::now();
        if self.cfg.hide_native_taskbar {
            let mut need_self_tray_sync = false;
            if !self.proxy_rebroadcast_after_geom {
                if let Some(proxy) = &self.tray_proxy {
                    let _ = proxy.rebroadcast_taskbar_created_once();
                    if proxy.is_startup_broadcast_done() {
                        self.proxy_rebroadcast_after_geom = true;
                        need_self_tray_sync = true;
                    }
                }
            }
            if self.proxy_rebroadcast_after_geom {
                if let Some(proxy) = &self.tray_proxy {
                    let _ = proxy.retry_missing_promoted_icons();
                }
            }
            if self.tray_proxy.as_ref().is_some_and(|proxy| {
                proxy.is_findwindow_winner() && !proxy.has_icon_for_pid(std::process::id())
            }) {
                need_self_tray_sync = true;
            }
            if need_self_tray_sync {
                self.queue_self_tray_sync_if_missing();
            }
            if vis_state.host_visible {
                let pmon = self.bars.get(host_idx).or_else(|| self.bars.first()).map(|b| b.mon.clone());
                let proxy_hwnd = self.tray_proxy.as_ref().map(|p| p.hwnd);
                self.plugins
                    .set_diag_tray_count(self.tray_proxy.as_ref().map(|p| p.icon_count()).unwrap_or(0));
                let pw = self.plugins.scan_and_adopt(
                    self.main_hwnd,
                    proxy_hwnd,
                    pmon.as_ref(),
                    self.cfg.bar_edge,
                );
                if pw != self.plugin_width_px {
                    self.plugin_width_px = pw;
                    self.last_plugin_slot = None;
                    need_render = true;
                }
                if let Some((right, top, height, _)) = self.last_plugin_slot {
                    self.plugins.sync_docked_position(right, top, height);
                }
                if let Some(proxy) = &self.tray_proxy {
                    proxy.sync_plugin_clip();
                }
                if !screenshot_active {
                    self.plugins.keep_above_bar();
                }
            }
        }
        let plugins_ms = t_plugins.elapsed().as_millis() as u64;

        if !vis_state.any_visible {
            if need_render {
                for b in &mut self.bars {
                    b.needs_render = true;
                }
            }
            return;
        }

        let t_entries = Instant::now();
        self.refresh_native_app_order();
        if !self.app_switch_is_settling() {
            self.refresh_entries();
        }
        if self.last_icon_sig_sweep_at.elapsed() >= ICON_SIG_SWEEP_INTERVAL {
            self.last_icon_sig_sweep_at = Instant::now();
            self.queue_icon_signature_sweep();
        }
        let entries_ms = t_entries.elapsed().as_millis() as u64;
        let t_tray = Instant::now();
        self.sync_tray_partition();
        let tray_ms = t_tray.elapsed().as_millis() as u64;
        let t_luma = Instant::now();
        if self.refresh_live_backdrop_luma(screenshot_active) {
            need_render = true;
        }
        let luma_ms = t_luma.elapsed().as_millis() as u64;
        let t_render = Instant::now();
        if need_render {
            self.render_all();
        } else {
            self.render_dirty_bars();
        }
        let render_ms = t_render.elapsed().as_millis() as u64;
        let t_zorder = Instant::now();
        let above_anchor_now = self.host_overlay_above_anchor();
        let any_flyout_open = self.open_flyouts.any_open()
            || self.tray_overflow.as_ref().map(|p| p.visible).unwrap_or(false)
            || self.app_overflow.as_ref().map(|p| p.visible).unwrap_or(false);
        if vis_state.host_visible && !screenshot_active && !any_flyout_open && self.bars_active() {
            let host_bar_ref = self.bars.get(host_idx).or_else(|| self.bars.first());
            let bar_protected = host_bar_ref.is_some_and(|hb| {
                let bar_rc = RECT {
                    left: hb.bar_x,
                    top: hb.bar_y,
                    right: hb.bar_x + hb.bar_w,
                    bottom: hb.bar_y + hb.bar_h,
                };
                crate::native::has_protected_topmost_above(hb.overlay_hwnd, bar_rc)
            });
            if !bar_protected {
                if let (Some(proxy), Some(hb)) = (&self.tray_proxy, host_bar_ref) {
                    let now = Instant::now();
                    let stuck_pids = self.plugins.retryable_stuck_pids(now);
                    if !stuck_pids.is_empty() {
                        if proxy.ensure_findwindow_topmost() {
                            for pid in stuck_pids {
                                let (sent, denied) = TrayProxy::notify_pids_taskbar_created(&[pid]);
                                self.plugins.record_reattach_delivery(&[pid], now, sent, denied);
                            }
                        } else {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(hb, &self.cfg));
                            unsafe {
                                enforce_bar_z_order(hb, &self.cfg, true, above_anchor_now);
                            }
                        }
                    } else {
                        let ov_vis = unsafe { IsWindowVisible(hb.overlay_hwnd).as_bool() };
                        let ov_topmost = unsafe {
                            (GetWindowLongPtrW(hb.overlay_hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
                        };
                        let want_bd = bar_needs_backdrop_host(&self.cfg)
                            && hb.rounded_backdrop.is_some();
                        let bd_mismatch = want_bd
                            && unsafe {
                                !IsWindowVisible(hb.backdrop_hwnd).as_bool()
                                    || (GetWindowLongPtrW(hb.backdrop_hwnd, GWL_EXSTYLE) as u32
                                        & WS_EX_TOPMOST.0)
                                        == 0
                                    || GetWindow(hb.overlay_hwnd, GW_HWNDNEXT).unwrap_or_default()
                                        != hb.backdrop_hwnd
                            };
                        let proxy_lost_fw = !proxy.is_findwindow_winner();
                        let proxy_z_mismatch = unsafe {
                            IsWindowVisible(proxy.hwnd).as_bool()
                                && GetWindow(proxy.hwnd, GW_HWNDNEXT).unwrap_or_default() != hb.overlay_hwnd
                        };
                        if !ov_vis || !ov_topmost || bd_mismatch || proxy_lost_fw || proxy_z_mismatch {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(hb, &self.cfg));
                            unsafe {
                                enforce_bar_z_order(hb, &self.cfg, true, above_anchor_now);
                            }
                        }
                    }
                } else if let (Some(hb), Some(ah)) = (host_bar_ref, above_anchor_now) {
                    unsafe {
                        enforce_bar_z_order(hb, &self.cfg, true, Some(ah));
                    }
                }
            } else if let Some(hb) = host_bar_ref {
                let ov_lost_topmost = unsafe {
                    (GetWindowLongPtrW(hb.overlay_hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) == 0
                };
                let want_bd = bar_needs_backdrop_host(&self.cfg) && hb.rounded_backdrop.is_some();
                let bd_lost_topmost = want_bd
                    && unsafe {
                        IsWindowVisible(hb.backdrop_hwnd).as_bool()
                            && (GetWindowLongPtrW(hb.backdrop_hwnd, GWL_EXSTYLE) as u32
                                & WS_EX_TOPMOST.0)
                                == 0
                    };
                if ov_lost_topmost || bd_lost_topmost {
                    unsafe {
                        enforce_bar_z_order(hb, &self.cfg, true, above_anchor_now);
                    }
                }
            }
        } else if vis_state.host_visible && !screenshot_active && any_flyout_open && self.bars_active() {
            let host_bar_ref = self.bars.get(host_idx).or_else(|| self.bars.first());
            if let (Some(hb), Some(anchor)) = (host_bar_ref, above_anchor_now) {
                if unsafe {
                    IsWindow(anchor).as_bool()
                        && IsWindowVisible(anchor).as_bool()
                        && (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
                } && crate::native::pick_lower_in_z_order(anchor, hb.overlay_hwnd) == anchor
                {
                    unsafe {
                        let _ = SetWindowPos(
                            hb.overlay_hwnd,
                            anchor,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                        );
                        if bar_needs_backdrop_host(&self.cfg)
                            && hb.rounded_backdrop.is_some()
                            && IsWindowVisible(hb.backdrop_hwnd).as_bool()
                        {
                            let _ = SetWindowPos(
                                hb.backdrop_hwnd,
                                hb.overlay_hwnd,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                            );
                        }
                    }
                }
            }
        }
        if !screenshot_active && self.bars_active() {
            let want_bd = bar_needs_backdrop_host(&self.cfg);
            for (idx, bar) in self.bars.iter().enumerate() {
                if idx == host_idx || !bar_is_effectively_visible(bar) {
                    continue;
                }
                let bar_rc = RECT {
                    left: bar.bar_x,
                    top: bar.bar_y,
                    right: bar.bar_x + bar.bar_w,
                    bottom: bar.bar_y + bar.bar_h,
                };
                let ov_vis = unsafe { IsWindowVisible(bar.overlay_hwnd).as_bool() };
                let ov_topmost = unsafe {
                    (GetWindowLongPtrW(bar.overlay_hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
                };
                let bd_lost_topmost = want_bd
                    && bar.rounded_backdrop.is_some()
                    && unsafe {
                        IsWindowVisible(bar.backdrop_hwnd).as_bool()
                            && (GetWindowLongPtrW(bar.backdrop_hwnd, GWL_EXSTYLE) as u32
                                & WS_EX_TOPMOST.0)
                                == 0
                    };
                if crate::native::has_protected_topmost_above(bar.overlay_hwnd, bar_rc) {
                    if !ov_topmost || bd_lost_topmost {
                        unsafe {
                            enforce_bar_z_order(bar, &self.cfg, true, None);
                        }
                    }
                    continue;
                }
                let bd_mismatch = want_bd
                    && bar.rounded_backdrop.is_some()
                    && unsafe {
                        !IsWindowVisible(bar.backdrop_hwnd).as_bool()
                            || (GetWindowLongPtrW(bar.backdrop_hwnd, GWL_EXSTYLE) as u32
                                & WS_EX_TOPMOST.0)
                                == 0
                            || GetWindow(bar.overlay_hwnd, GW_HWNDNEXT).unwrap_or_default()
                                != bar.backdrop_hwnd
                    };
                if !ov_vis || !ov_topmost || bd_mismatch {
                    unsafe {
                        enforce_bar_z_order(bar, &self.cfg, true, None);
                    }
                }
            }
        }
        let zorder_ms = t_zorder.elapsed().as_millis() as u64;
        let total_ms = slow_tick_start.elapsed().as_millis() as u64;
        if total_ms >= crate::native::crash_diag::SLOW_OP_LOG_THRESHOLD_MS {
            let breakdown = format!(
                "fs_ms={fs_ms} plugins_ms={plugins_ms} entries_ms={entries_ms} tray_ms={tray_ms} luma_ms={luma_ms} render_ms={render_ms} zorder_ms={zorder_ms}"
            );
            crate::native::crash_diag::log_slow_op_event("slow_tick", total_ms, &breakdown);
        }
    }
}
