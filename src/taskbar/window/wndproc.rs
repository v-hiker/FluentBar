use super::*;

pub(super) unsafe fn clamp_host_overlay_windowpos_changing_atomic(hwnd: HWND, lparam: LPARAM) {
    if lparam.0 == 0
        || HOST_OVERLAY_HWND_ATOMIC.load(std::sync::atomic::Ordering::Relaxed) != hwnd.0 as isize
    {
        return;
    }
    let anchor_raw = HOST_ABOVE_ANCHOR_ATOMIC.load(std::sync::atomic::Ordering::Relaxed);
    if anchor_raw == 0 || anchor_raw == hwnd.0 as isize {
        return;
    }
    let anchor = HWND(anchor_raw as *mut _);
    if !IsWindow(anchor).as_bool()
        || !IsWindowVisible(anchor).as_bool()
        || (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) == 0
    {
        return;
    }
    let wp = &mut *(lparam.0 as *mut WINDOWPOS);
    let insert_after_above_anchor = !wp.hwndInsertAfter.0.is_null()
        && wp.hwndInsertAfter != HWND_TOPMOST
        && wp.hwndInsertAfter != HWND_NOTOPMOST
        && wp.hwndInsertAfter != HWND_BOTTOM
        && wp.hwndInsertAfter != hwnd
        && IsWindow(wp.hwndInsertAfter).as_bool()
        && crate::native::pick_lower_in_z_order(anchor, wp.hwndInsertAfter) == anchor;
    let overlay_is_topmost = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
    if should_clamp_overlay_insert_after(
        wp.hwndInsertAfter.0 as isize,
        wp.flags.0,
        anchor.0 as isize,
        hwnd.0 as isize,
        insert_after_above_anchor,
        overlay_is_topmost,
    ) {
        wp.hwndInsertAfter = anchor;
    }
}

pub(super) unsafe fn repair_host_overlay_after_windowpos_changed_atomic(hwnd: HWND) {
    thread_local! {
        static HOST_Z_REPAIRING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    struct RepairReset(&'static std::thread::LocalKey<std::cell::Cell<bool>>);
    impl Drop for RepairReset {
        fn drop(&mut self) {
            self.0.with(|c| c.set(false));
        }
    }
    if HOST_Z_REPAIRING.with(|c| c.get())
        || HOST_OVERLAY_HWND_ATOMIC.load(std::sync::atomic::Ordering::Relaxed) != hwnd.0 as isize
    {
        return;
    }
    let anchor_raw = HOST_ABOVE_ANCHOR_ATOMIC.load(std::sync::atomic::Ordering::Relaxed);
    if anchor_raw == 0 || anchor_raw == hwnd.0 as isize {
        return;
    }
    let anchor = HWND(anchor_raw as *mut _);
    if !IsWindow(hwnd).as_bool()
        || !IsWindowVisible(hwnd).as_bool()
        || !IsWindow(anchor).as_bool()
        || !IsWindowVisible(anchor).as_bool()
        || (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) == 0
    {
        return;
    }
    if crate::native::pick_lower_in_z_order(anchor, hwnd) != anchor {
        return;
    }
    HOST_Z_REPAIRING.with(|c| c.set(true));
    let _reset = RepairReset(&HOST_Z_REPAIRING);
    let _ = SetWindowPos(
        hwnd,
        anchor,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
    );
    let bd_raw = HOST_BACKDROP_HWND_ATOMIC.load(std::sync::atomic::Ordering::Relaxed);
    if bd_raw != 0 {
        let bd = HWND(bd_raw as *mut _);
        if IsWindow(bd).as_bool() && IsWindowVisible(bd).as_bool() {
            let _ = SetWindowPos(
                bd,
                hwnd,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

impl TaskbarManager {
    pub fn invalidate_wallpaper_cache(&mut self) {
        for b in &mut self.bars {
            b.dock_surface_cache.invalidate();
            b.mica_wallpaper = None;
            b.wallpaper_luma = None;
            b.live_backdrop_luma = None;
            b.backdrop_resample_requested = true;
            b.needs_render = true;
        }
    }

    pub fn extend_fullscreen_transition_grace(&mut self, duration: Duration) {
        let next = Instant::now() + duration;
        self.fullscreen_transition_grace_until = Some(
            self.fullscreen_transition_grace_until
                .map_or(next, |prev| prev.max(next)),
        );
    }

    pub fn bar_overlay_hwnd_at_screen_point(&self, pt: POINT) -> Option<HWND> {
        self.bars.iter().find_map(|bar| {
            let vis = !bar.hidden_for_fullscreen && !bar.auto_hidden;
            if !vis || !unsafe { IsWindowVisible(bar.overlay_hwnd).as_bool() } {
                return None;
            }
            let in_bar = pt.x >= bar.bar_x
                && pt.x < bar.bar_x + bar.bar_w
                && pt.y >= bar.bar_y
                && pt.y < bar.bar_y + bar.bar_h;
            if in_bar {
                return Some(bar.overlay_hwnd);
            }
            let sc = bar.scale.max(1.0);
            let lx = (pt.x - bar.ov_x) as f32 / sc;
            let ly = (pt.y - bar.ov_y) as f32 / sc;
            let in_slot = bar.slots.iter().any(|slot| {
                lx >= slot.hit_rect.left as f32
                    && lx <= slot.hit_rect.right as f32
                    && ly >= slot.hit_rect.top as f32
                    && ly <= slot.hit_rect.bottom as f32
            });
            if in_slot {
                Some(bar.overlay_hwnd)
            } else {
                None
            }
        })
    }

    pub fn active_fullscreen_monitor(&self) -> Option<MonitorDesc> {
        if !self.cfg.fullscreen_avoidance {
            return None;
        }
        self.bars
            .iter()
            .find(|b| crate::native::active_fullscreen_hwnd_on_monitor_ex(&b.mon, false).is_some())
            .map(|b| b.mon.clone())
    }

    pub fn activate_bar_overlay(&mut self, bar_ov: HWND) -> bool {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        if bar_ov.0.is_null()
            || !unsafe { IsWindow(bar_ov).as_bool() && IsWindowVisible(bar_ov).as_bool() }
        {
            return false;
        }
        self.sync_host_z_anchor_atomics();
        self.extend_fullscreen_transition_grace(Duration::from_millis(350));
        let ok = unsafe {
            if GetForegroundWindow() == bar_ov {
                true
            } else {
                let _ = SetForegroundWindow(bar_ov);
                if GetForegroundWindow() == bar_ov {
                    true
                } else {
                    force_activate_window(bar_ov)
                }
            }
        };
        self.ensure_host_overlay_below_anchor();
        ok
    }

    pub fn has_fullscreen_summoned_bar(&self) -> bool {
        self.bars.iter().any(|b| b.fullscreen_summoned_for.is_some())
    }

    pub fn fullscreen_summoned_overlay_hwnd(&self, prefer_pt: Option<POINT>) -> Option<HWND> {
        if let Some(pt) = prefer_pt {
            return self
                .bars
                .iter()
                .find(|b| {
                    b.fullscreen_summoned_for.is_some()
                        && pt.x >= b.mon.bounds.left
                        && pt.x < b.mon.bounds.right
                        && pt.y >= b.mon.bounds.top
                        && pt.y < b.mon.bounds.bottom
                        && unsafe { IsWindowVisible(b.overlay_hwnd).as_bool() }
                })
                .map(|b| b.overlay_hwnd);
        }
        self.bars
            .iter()
            .find(|b| {
                b.fullscreen_summoned_for.is_some()
                    && unsafe { IsWindowVisible(b.overlay_hwnd).as_bool() }
            })
            .map(|b| b.overlay_hwnd)
    }

    pub fn fullscreen_summoned_overlay_hwnd_for_window(
        &self,
        from_hwnd: HWND,
        prefer_pt: Option<POINT>,
    ) -> Option<HWND> {
        if prefer_pt.is_some() {
            return self.fullscreen_summoned_overlay_hwnd(prefer_pt);
        }
        if !from_hwnd.0.is_null() {
            let from_mon =
                unsafe { MonitorFromWindow(from_hwnd, MONITOR_DEFAULTTONEAREST).0 as isize };
            return self
                .bars
                .iter()
                .find(|b| {
                    b.fullscreen_summoned_for.is_some()
                        && b.mon.handle == from_mon
                        && unsafe { IsWindowVisible(b.overlay_hwnd).as_bool() }
                })
                .map(|b| b.overlay_hwnd);
        }
        self.fullscreen_summoned_overlay_hwnd(None)
    }

    pub fn wake_for_shell_hotkey(&mut self, target_mon: Option<&MonitorDesc>) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        self.reveal_for_hotkey(target_mon, self.cfg.auto_hide_wake_on_win_key);
    }

    pub(super) fn reveal_for_hotkey(&mut self, target_mon: Option<&MonitorDesc>, wake_auto_hidden: bool) {
        if !self.bars_active() {
            return;
        }
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let above_anchor_host = self
            .tray_proxy
            .as_ref()
            .map(|p| p.hwnd)
            .or_else(|| self.plugins.primary_overlay_anchor());
        let now = Instant::now();
        let allow_auto_wake = self.cfg.is_auto_hide_active() && wake_auto_hidden;
        let mut any_revealed = false;
        let mut indices_to_render = Vec::new();
        for idx in 0..self.bars.len() {
            let matches_mon = target_mon.is_none_or(|m| m.handle == self.bars[idx].mon.handle);
            let active_fs = if self.cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor(&self.bars[idx].mon)
            } else {
                None
            };
            let prev_fs_still = self.bars[idx]
                .fullscreen_summoned_for
                .or(self.bars[idx].last_fullscreen_hwnd)
                .filter(|&raw| {
                    raw != 0
                        && crate::native::is_summoned_fullscreen_hwnd_alive_on_monitor(
                            HWND(raw as *mut _),
                            &self.bars[idx].mon,
                        )
                });
            let fs_hwnd = active_fs.map(|h| h.0 as isize).or(prev_fs_still);
            let is_fs_target = should_wake_bar_for_shell_hotkey(
                matches_mon,
                self.bars[idx].hidden_for_fullscreen,
                active_fs.is_some(),
                fs_hwnd.is_some(),
            );

            if is_fs_target {
                let was_hidden = self.bars[idx].hidden_for_fullscreen || self.bars[idx].auto_hidden;
                if was_hidden {
                    reset_bar_hover_and_anim_to_rest(&mut self.bars[idx]);
                }
                self.bars[idx].last_fullscreen_hwnd = fs_hwnd;
                self.bars[idx].fullscreen_summoned_for = fs_hwnd.or(Some(0));
                self.bars[idx].hidden_for_fullscreen = false;
                self.bars[idx].fullscreen_seam.hide();
                self.bars[idx].fullscreen_detected_since = None;
                self.bars[idx].auto_hide_hover_since = None;
                self.bars[idx].auto_hide_leave_since = Some(now);
                let animate = was_hidden && self.cfg.is_auto_hide_active() && self.cfg.animations_enabled
                    && !self.keep_native_preview;
                start_bar_auto_hide_reveal(&mut self.bars[idx], &self.cfg, animate);
                if was_hidden || active_fs.is_some() {
                    indices_to_render.push(idx);
                    any_revealed = true;
                }
            } else if matches_mon && allow_auto_wake && !self.bars[idx].hidden_for_fullscreen {
                let bar = &mut self.bars[idx];
                bar.auto_hide_hover_since = None;
                bar.auto_hide_leave_since = Some(now);
                if bar.auto_hidden {
                    reset_bar_hover_and_anim_to_rest(bar);
                    start_bar_auto_hide_reveal(bar, &self.cfg, self.cfg.animations_enabled);
                    indices_to_render.push(idx);
                    any_revealed = true;
                } else if bar.auto_hiding_out {
                    bar.auto_hiding_out = false;
                    bar.auto_hide_slide.set_target(0.0);
                    any_revealed = true;
                }
            }
        }
        for idx in &indices_to_render {
            let idx = *idx;
            self.render_bar(idx);
            let bar = &self.bars[idx];
            let above_anchor = if idx == proxy_host_idx { above_anchor_host } else { None };
            if idx == proxy_host_idx {
                if let Some(proxy) = &self.tray_proxy {
                    proxy.set_visible(true);
                    proxy.keep_topmost(true, bar_bottom_visible_hwnd(bar, &self.cfg));
                }
            }
            unsafe {
                enforce_bar_z_order(bar, &self.cfg, true, above_anchor);
            }
            self.bars[idx].needs_render = true;
        }
        if any_revealed {
            self.extend_fullscreen_transition_grace(Duration::from_millis(360));
            if self
                .bars
                .get(proxy_host_idx)
                .or_else(|| self.bars.first())
                .is_some_and(bar_is_effectively_visible)
            {
                self.plugins.keep_above_bar();
            }
            self.wake_vsync();
            self.render_all();
        }
    }

    pub fn is_bar_chrome_hwnd(&self, candidate: HWND) -> bool {
        if candidate.0.is_null() {
            return false;
        }
        if candidate == self.main_hwnd
            || self
                .bars
                .iter()
                .any(|b| b.overlay_hwnd == candidate || b.backdrop_hwnd == candidate)
            || self.tray_proxy.as_ref().is_some_and(|p| p.hwnd == candidate)
            || self.tray_overflow.as_ref().is_some_and(|p| p.hwnd == candidate)
            || self.app_overflow.as_ref().is_some_and(|p| p.hwnd == candidate)
            || self.thumbnails.as_ref().is_some_and(|t| t.hwnd == candidate)
            || self.tray_tooltip.as_ref().is_some_and(|t| t.hwnd == candidate)
        {
            return true;
        }
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(candidate, Some(&mut pid));
            if pid != 0 && pid == std::process::id() {
                let mut cls = [0u16; 64];
                let n = GetClassNameW(candidate, &mut cls);
                let cname = String::from_utf16_lossy(&cls[..n as usize]);
                return cname != "FluentBarSettingsV3";
            }
        }
        false
    }

    pub(super) fn classify_click_activation_region(
        &self,
        bar: &BarViewState,
        lx: f32,
        ly: f32,
    ) -> BarClickActivationRegion {
        if bar.tray_rects.iter().any(|(r, _)| r.contains(lx, ly)) {
            return BarClickActivationRegion::TrayIcon;
        }
        if bar.slots.iter().any(|slot| {
            lx >= slot.hit_rect.left as f32
                && lx <= slot.hit_rect.right as f32
                && ly >= slot.hit_rect.top as f32
                && ly <= slot.hit_rect.bottom as f32
        }) {
            return BarClickActivationRegion::AppSlot;
        }
        if (bar.ime_mode_rect.w > 0.0 && bar.ime_mode_rect.contains(lx, ly))
            || (bar.ime_brand_rect.w > 0.0 && bar.ime_brand_rect.contains(lx, ly))
        {
            return BarClickActivationRegion::ImeControl;
        }
        if bar.show_desktop_rect.w > 0.0 && bar.show_desktop_rect.contains(lx, ly) {
            return BarClickActivationRegion::ShowDesktop;
        }
        if bar.start_rect.contains(lx, ly)
            || (bar.search_rect.w > 0.0 && bar.search_rect.contains(lx, ly))
            || (bar.task_view_rect.w > 0.0 && bar.task_view_rect.contains(lx, ly))
            || (bar.app_overflow_rect.w > 0.0 && bar.app_overflow_rect.contains(lx, ly))
            || (bar.tray_overflow_rect.w > 0.0 && bar.tray_overflow_rect.contains(lx, ly))
            || (bar.sys_monitor_rect.w > 0.0 && bar.sys_monitor_rect.contains(lx, ly))
            || (bar.qs_capsule_rect.w > 0.0 && bar.qs_capsule_rect.contains(lx, ly))
            || (bar.clock_rect.w > 0.0 && bar.clock_rect.contains(lx, ly))
            || (bar.notif_rect.w > 0.0 && bar.notif_rect.contains(lx, ly))
        {
            return BarClickActivationRegion::FlyoutButton;
        }
        BarClickActivationRegion::Blank
    }

    pub(super) fn handle_window_pos_changing(&self, hwnd: HWND, lparam: LPARAM) {
        if lparam.0 == 0 {
            return;
        }
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        if !self.bars.get(host_idx).is_some_and(|b| b.overlay_hwnd == hwnd) {
            return;
        }
        let Some(anchor) = self.host_overlay_above_anchor() else {
            return;
        };
        unsafe {
            if !IsWindow(anchor).as_bool()
                || !IsWindowVisible(anchor).as_bool()
                || (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) == 0
            {
                return;
            }
            let wp = &mut *(lparam.0 as *mut WINDOWPOS);
            let insert_after_above_anchor = !wp.hwndInsertAfter.0.is_null()
                && wp.hwndInsertAfter != HWND_TOPMOST
                && wp.hwndInsertAfter != HWND_NOTOPMOST
                && wp.hwndInsertAfter != HWND_BOTTOM
                && wp.hwndInsertAfter != hwnd
                && IsWindow(wp.hwndInsertAfter).as_bool()
                && crate::native::pick_lower_in_z_order(anchor, wp.hwndInsertAfter) == anchor;
            let overlay_is_topmost = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
            if should_clamp_overlay_insert_after(
                wp.hwndInsertAfter.0 as isize,
                wp.flags.0,
                anchor.0 as isize,
                hwnd.0 as isize,
                insert_after_above_anchor,
                overlay_is_topmost,
            ) {
                wp.hwndInsertAfter = anchor;
            }
        }
    }

    pub(super) fn handle_mouse_activate(&mut self, hwnd: HWND, lparam: LPARAM) -> LRESULT {
        let mouse_msg = ((lparam.0 >> 16) & 0xFFFF) as u32;
        let cur_fg = unsafe { GetForegroundWindow() };
        let fg_is_external = !cur_fg.0.is_null() && !self.is_bar_chrome_hwnd(cur_fg);
        let clicked_bar = self.bars.iter().find(|b| b.overlay_hwnd == hwnd);
        let fullscreen_summoned = clicked_bar.is_some_and(|b| b.fullscreen_summoned_for.is_some());
        let any_fs_context = fullscreen_summoned
            || clicked_bar.is_some_and(|b| !b.hidden_for_fullscreen && b.last_fullscreen_hwnd.is_some());
        if fullscreen_summoned {
            self.extend_fullscreen_transition_grace(Duration::from_millis(350));
        }
        let (region, target_already_foreground) =
            if let Some(bar) = self.bars.iter().find(|b| b.overlay_hwnd == hwnd) {
                let mut pt = POINT::default();
                if unsafe { GetCursorPos(&mut pt).is_ok() } {
                    let lx = (pt.x - bar.ov_x) as f32 / bar.scale.max(1.0);
                    let ly = (pt.y - bar.ov_y) as f32 / bar.scale.max(1.0);
                    let region = self.classify_click_activation_region(bar, lx, ly);
                    let already_fg = if !fg_is_external {
                        false
                    } else {
                        match region {
                            BarClickActivationRegion::TrayIcon => bar
                                .tray_rects
                                .iter()
                                .find(|(r, _)| r.contains(lx, ly))
                                .and_then(|(_, ti)| self.tray_promoted.get(*ti))
                                .is_some_and(|ic| unsafe {
                                    if ic.owner_hwnd == 0 {
                                        return false;
                                    }
                                    let mut owner_pid = 0u32;
                                    let mut fg_pid = 0u32;
                                    windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                                        HWND(ic.owner_hwnd as *mut _),
                                        Some(&mut owner_pid),
                                    );
                                    windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                                        cur_fg,
                                        Some(&mut fg_pid),
                                    );
                                    owner_pid != 0 && fg_pid == owner_pid
                                }),
                            BarClickActivationRegion::AppSlot => bar
                                .slots
                                .iter()
                                .position(|slot| {
                                    lx >= slot.hit_rect.left as f32
                                        && lx <= slot.hit_rect.right as f32
                                        && ly >= slot.hit_rect.top as f32
                                        && ly <= slot.hit_rect.bottom as f32
                                })
                                .and_then(|si| bar.entries.get(si))
                                .is_some_and(|entry| {
                                    let ctrl = unsafe {
                                        (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0
                                    };
                                    matches!(
                                        self.probe_app_slot_click_plan(entry, Some(cur_fg), ctrl, true).0,
                                        AppSlotClickPlan::Minimize(_)
                                            | AppSlotClickPlan::MinimizeAll(_)
                                            | AppSlotClickPlan::ToggleThumbnails
                                    )
                                }),
                            _ => false,
                        }
                    };
                    (region, already_fg)
                } else {
                    (BarClickActivationRegion::Blank, false)
                }
            } else {
                (BarClickActivationRegion::Blank, false)
            };
        if fg_is_external
            && matches!(
                region,
                BarClickActivationRegion::AppSlot
                    | BarClickActivationRegion::TrayIcon
                    | BarClickActivationRegion::FlyoutButton
            )
        {
            self.fg_before_bar_click = Some((cur_fg.0 as isize, Instant::now()));
        }
        let will_activate = should_activate_bar_for_click_ex(
            region,
            mouse_msg,
            target_already_foreground,
            fullscreen_summoned,
        );
        if will_activate && any_fs_context {
            self.extend_fullscreen_transition_grace(Duration::from_millis(350));
        }
        if will_activate {
            LRESULT(MA_ACTIVATE as isize)
        } else {
            LRESULT(MA_NOACTIVATE as isize)
        }
    }

    pub(super) fn queue_topology_refresh(&mut self) {
        // Allow Windows to finish publishing display paths and collapse a burst of dock notifications.
        if unsafe { SetTimer(self.main_hwnd, DISPLAY_TOPOLOGY_TIMER_ID, 350, None) } == 0 {
            self.pending_cmds.push(BarCommand::DisplayTopologyChanged);
        }
    }

    pub(super) fn arm_device_recovery_retry(&mut self) {
        if self.main_hwnd.0.is_null() || self.device_recovery_timer_armed {
            return;
        }
        let delay_ms = device_recovery_retry_delay_ms(self.device_recovery_retries);
        unsafe {
            if SetTimer(
                self.main_hwnd,
                DEVICE_RECOVERY_RETRY_TIMER_ID,
                delay_ms,
                None,
            ) != 0
            {
                self.device_recovery_timer_armed = true;
            }
        }
    }

    pub(super) fn disarm_device_recovery_retry(&mut self) {
        if self.device_recovery_timer_armed && !self.main_hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.main_hwnd, DEVICE_RECOVERY_RETRY_TIMER_ID);
            }
        }
        self.device_recovery_timer_armed = false;
    }

    pub(super) fn queue_deferred_rebuild_coalesced(
        &mut self,
        invalidate_wallpaper: bool,
        delay_ms: u32,
    ) {
        self.deferred_rebuild_invalidate_wallpaper |= invalidate_wallpaper;
        let elapsed_ms = self
            .deferred_rebuild_first_queued_at
            .map_or(0, |t| t.elapsed().as_millis() as u64);
        let eff_delay = plan_deferred_rebuild_delay_ms(
            delay_ms,
            self.engine.is_device_lost(),
            self.bars.is_empty(),
            elapsed_ms,
        );
        if eff_delay == 0 || self.main_hwnd.0.is_null() {
            if self.deferred_rebuild_timer_armed && !self.main_hwnd.0.is_null() {
                unsafe {
                    let _ = KillTimer(self.main_hwnd, DEFERRED_REBUILD_COALESCE_TIMER_ID);
                }
            }
            self.deferred_rebuild_timer_armed = false;
            self.deferred_rebuild_first_queued_at = None;
            if !self.deferred_rebuild_pending {
                self.deferred_rebuild_pending = unsafe {
                    PostMessageW(self.main_hwnd, WM_APP_DEFERRED_REBUILD, WPARAM(0), LPARAM(0))
                        .is_ok()
                };
            }
            return;
        }
        if self.deferred_rebuild_first_queued_at.is_none() {
            self.deferred_rebuild_first_queued_at = Some(Instant::now());
        }
        let armed = unsafe {
            SetTimer(
                self.main_hwnd,
                DEFERRED_REBUILD_COALESCE_TIMER_ID,
                eff_delay,
                None,
            ) != 0
        };
        if armed {
            self.deferred_rebuild_timer_armed = true;
        } else {
            self.deferred_rebuild_timer_armed = false;
            self.deferred_rebuild_first_queued_at = None;
            if !self.deferred_rebuild_pending {
                self.deferred_rebuild_pending = unsafe {
                    PostMessageW(self.main_hwnd, WM_APP_DEFERRED_REBUILD, WPARAM(0), LPARAM(0))
                        .is_ok()
                };
            }
        }
    }

    pub(super) fn queue_deferred_rebuild(&mut self, invalidate_wallpaper: bool) {
        self.queue_deferred_rebuild_coalesced(invalidate_wallpaper, 0);
    }

    pub fn run_deferred_rebuild(&mut self) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        if self.deferred_rebuild_timer_armed && !self.main_hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.main_hwnd, DEFERRED_REBUILD_COALESCE_TIMER_ID);
            }
        }
        self.deferred_rebuild_timer_armed = false;
        self.deferred_rebuild_first_queued_at = None;

        let forced_reconcile = PENDING_TOPOLOGY_RECONCILE.swap(false, Ordering::AcqRel);
        let forced_dwm = PENDING_DWM_RECOVER.swap(false, Ordering::AcqRel);
        if !std::mem::take(&mut self.deferred_rebuild_pending) && !forced_reconcile && !forced_dwm {
            return;
        }
        let invalidate_wallpaper =
            std::mem::take(&mut self.deferred_rebuild_invalidate_wallpaper) || forced_dwm;
        if forced_dwm {
            crate::render::reset_shared_winrt_compositor();
            self.invalidate_popup_backdrops();
        }
        if invalidate_wallpaper {
            self.invalidate_wallpaper_cache();
        }
        let cfg = self.cfg.clone();
        let prebuilt = self.pending_prebuilt_engine.take();
        let prev_engine_ptr = Arc::as_ptr(&self.engine);

        let monitors = crate::native::enumerate_monitors();
        let filtered: Vec<MonitorDesc> = match cfg.multi_monitor_mode {
            MultiMonitorMode::PrimaryOnly => monitors.into_iter().filter(|m| m.is_primary).collect(),
            MultiMonitorMode::AllMonitors => monitors,
        };
        let current: Vec<MonitorDesc> = self.bars.iter().map(|b| b.mon.clone()).collect();
        let all_bars_healthy = !self.bars.is_empty()
            && self.bars.iter().all(|b| {
                !b.surface.is_device_lost()
                    && !b.surface.is_warp
                    && b.first_frame_presented
                    && !b.surface.needs_recover_redraw
                    && unsafe {
                        IsWindow(b.overlay_hwnd).as_bool() && IsWindow(b.backdrop_hwnd).as_bool()
                    }
            });

        let rebuild_ok = match decide_deferred_rebuild_path(
            prebuilt.is_some(),
            forced_dwm,
            self.engine.is_device_lost(),
            self.engine.is_warp,
            all_bars_healthy,
            &filtered,
            &current,
        ) {
            DeferredRebuildPath::LightRefreshInPlace => {
                let t0 = Instant::now();
                for (bar, new_mon) in self.bars.iter_mut().zip(filtered.iter()) {
                    bar.mon = new_mon.clone();
                    bar.needs_render = true;
                    bar.backdrop_resample_requested = true;
                }
                let t_render = Instant::now();
                self.render_dirty_bars();
                let render_ms = t_render.elapsed().as_millis() as u64;
                let t_show = Instant::now();
                let bars_active = self.bars_active();
                let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
                for idx in 0..self.bars.len() {
                    let show_bar = bars_active && bar_is_effectively_visible(&self.bars[idx]);
                    if idx == proxy_host_idx {
                        if let Some(proxy) = &self.tray_proxy {
                            proxy.set_visible(show_bar);
                            if show_bar {
                                proxy.keep_topmost(true, bar_bottom_visible_hwnd(&self.bars[idx], &cfg));
                            }
                        }
                    }
                    let anchor = if idx == proxy_host_idx {
                        self.host_overlay_above_anchor()
                    } else {
                        None
                    };
                    unsafe {
                        enforce_bar_z_order(&self.bars[idx], &cfg, show_bar, anchor);
                    }
                }
                if bars_active && cfg.hide_native_taskbar {
                    enforce_native_taskbar_hidden();
                }
                self.sync_host_z_anchor_atomics();
                let show_ms = t_show.elapsed().as_millis() as u64;
                crate::native::crash_diag::log_slow_rebuild_event(
                    "light_in_place",
                    self.bars.len(),
                    t0.elapsed().as_millis() as u64,
                    0,
                    render_ms,
                    show_ms,
                    0,
                    0,
                );
                true
            }
            DeferredRebuildPath::RepositionInPlace => {
                let t0 = Instant::now();
                let primary_changed = self
                    .bars
                    .iter()
                    .zip(filtered.iter())
                    .any(|(b, m)| b.mon.is_primary != m.is_primary);
                for (bar, new_mon) in self.bars.iter_mut().zip(filtered.iter()) {
                    bar.mon = new_mon.clone();
                    bar.backdrop_resample_requested = true;
                }
                if primary_changed {
                    self.refresh_entries();
                }
                let t_render = Instant::now();
                self.reposition_bars_in_place_ex(&cfg, false);
                let render_ms = t_render.elapsed().as_millis() as u64;
                let t_appbar = Instant::now();
                if self.bars_active() && cfg.hide_native_taskbar {
                    self.sync_workarea_for_config(&cfg);
                    enforce_native_taskbar_hidden();
                }
                let appbar_ms = t_appbar.elapsed().as_millis() as u64;
                self.sync_host_z_anchor_atomics();
                crate::native::crash_diag::log_slow_rebuild_event(
                    "reposition_in_place",
                    self.bars.len(),
                    t0.elapsed().as_millis() as u64,
                    0,
                    render_ms,
                    0,
                    appbar_ms,
                    0,
                );
                true
            }
            DeferredRebuildPath::FullRebuild => self
                .rebuild_monitors_with_engine_ex(&cfg, prebuilt, !invalidate_wallpaper)
                .is_ok(),
        };

        if rebuild_ok && (Arc::as_ptr(&self.engine) != prev_engine_ptr || forced_dwm) {
            self.pending_cmds.push(BarCommand::DwmCompositionChanged);
        }
        if PENDING_TOPOLOGY_RECONCILE.load(Ordering::Acquire) || self.monitors_layout_changed(&cfg) {
            self.queue_topology_refresh();
        }
        let all_presented = self.all_bars_presented();
        if should_schedule_device_recovery_retry(
            rebuild_ok,
            self.engine.is_device_lost(),
            self.engine.is_warp,
            self.bars.is_empty(),
            all_presented,
            self.device_recovery_retries,
        ) {
            self.device_recovery_retries = self.device_recovery_retries.saturating_add(1);
            self.arm_device_recovery_retry();
        } else {
            self.device_recovery_retries = 0;
            self.disarm_device_recovery_retry();
        }
    }

    pub fn handle_message(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        if msg == crate::taskbar::WM_APP_ICON_CACHE_READY {
            let shared_ready = self
                .bars
                .iter()
                .find(|bar| bar.surface.device_generation == 0)
                .is_some_and(|bar| self.icons.drain_ready_for_generation(&bar.surface.dc, 0));
            let mut any_dirty = false;
            for bar in &mut self.bars {
                let generation = bar.surface.device_generation;
                let ready_for_bar = if generation == 0 {
                    shared_ready
                } else {
                    bar.recovered_icons.as_mut().is_some_and(|icons| {
                        icons.drain_ready_for_generation(&bar.surface.dc, generation)
                    })
                };
                if ready_for_bar
                    && !bar.hidden_for_fullscreen
                    && !bar.auto_hidden
                    && bar.pre_hidden_for_fullscreen_until.is_none()
                {
                    bar.needs_render = true;
                    any_dirty = true;
                }
            }
            if any_dirty {
                self.wake_vsync();
            }
            if shared_ready {
                if let Some(t) = &mut self.thumbnails {
                    t.redraw_if_visible();
                }
                if let Some(p) = &mut self.app_overflow {
                    p.redraw_if_visible();
                }
            }
            return Some(LRESULT(0));
        }
        if msg == WM_APP_SHELL_NOTIFY {
            self.handle_shell_notify_message(wparam, lparam);
            return Some(LRESULT(0));
        }
        if msg == WM_APP_PINNED_DIR_CHANGED {
            self.handle_pinned_dir_changed();
            return Some(LRESULT(0));
        }
        if msg == WM_APP_BACKDROP_LUMA_READY {
            if self.drain_live_backdrop_luma() && !self.is_animating {
                self.render_dirty_bars();
            }
            return Some(LRESULT(0));
        }
        if msg == WM_APP_DEFERRED_REBUILD {
            self.run_deferred_rebuild();
            return Some(LRESULT(0));
        }
        if let Some(result) = self.keyboard_message(hwnd, msg, wparam, lparam) {
            return Some(result);
        }
        if msg == WM_APP_OVERFLOW_ACTION {
            self.process_pending_overflow_actions();
            return Some(LRESULT(0));
        }
        if msg == WM_APP_APP_OVERFLOW_ACTION {
            self.process_pending_app_overflow_actions();
            return Some(LRESULT(0));
        }
        if msg == WM_APP_THUMB_CLOSED_WIN {
            if !self.app_switch_is_settling() {
                self.refresh_entries();
                if !self.is_animating {
                    self.render_dirty_bars();
                }
            }
            self.queue_window_list_refresh();
            return Some(LRESULT(0));
        }
        if msg == WM_APP_THUMB_ACTIVATE_WIN {
            self.finish_window_transition();
            self.activate_from_taskbar_without_overlay(HWND(lparam.0 as *mut _));
            return Some(LRESULT(0));
        }
        if msg == WM_APP_THUMB_MOUSE_LEAVE {
            if self.thumbnails.as_ref().is_some_and(|t| t.visible) {
                self.thumb_grace_until = Some(Instant::now() + Duration::from_millis(180));
                self.sync_interact_timer();
            }
            return Some(LRESULT(0));
        }
        if msg == WM_APP_THUMB_RCLICK {
            let req = self.thumbnails.as_mut().and_then(|t| t.take_pending_rclick());
            self.hide_thumbnails_immediately();
            if let Some((target_hwnd, anchor)) = req {
                let s = strings(Lang::resolve(self.cfg.language));
                let is_min = crate::taskbar::is_hwnd_minimized(target_hwnd);
                let can_restore = crate::taskbar::is_hwnd_maximized(target_hwnd) || is_min;
                let mut items = Vec::with_capacity(4);
                if !is_min {
                    items.push(ContextMenuEntry::Item {
                        label: s.ctx_minimize_window.to_string(),
                        icon: MenuIcon::Glyph("\u{E921}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::WindowMinimize(target_hwnd),
                    });
                }
                items.push(ContextMenuEntry::Item {
                    label: if can_restore {
                        s.ctx_restore_window.to_string()
                    } else {
                        s.ctx_maximize_window.to_string()
                    },
                    icon: MenuIcon::Glyph(if can_restore { "\u{E923}" } else { "\u{E922}" }),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::WindowMaximizeOrRestore(target_hwnd),
                });
                items.push(ContextMenuEntry::Separator);
                items.push(ContextMenuEntry::Item {
                    label: s.ctx_close_window.to_string(),
                    icon: MenuIcon::Glyph("\u{F78A}"),
                    danger: true,
                    checked: false,
                    action: ContextMenuAction::CloseAppWindows(vec![target_hwnd]),
                });
                self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                    anchor,
                    align_bottom: self.cfg.bar_edge != BarEdge::Top,
                    items,
                }));
            }
            return Some(LRESULT(0));
        }
        if msg == WM_APP_IME_UPDATED {
            if let Some(new_ime) = take_latest_ime_status() {
                if new_ime != self.ime_status {
                    self.ime_status = new_ime;
                    if !self.ime_status.has_mode_button {
                        for bar in &mut self.bars {
                            if bar.hovered_control == Some(BarControlKind::ImeMode) {
                                bar.hovered_control = None;
                            }
                        }
                    }
                    for bar in &mut self.bars {
                        if self.cfg.effective_show_ime(bar.mon.is_primary) {
                            bar.needs_render = true;
                        }
                    }
                    if !self.is_animating {
                        self.render_dirty_bars();
                    }
                }
            }
            return Some(LRESULT(0));
        }
        if msg == WM_APP_FG_CHANGED {
            self.note_window_foreground(unsafe { GetForegroundWindow() }, false, false);
            return Some(LRESULT(0));
        }
        if msg == WM_APP_FS_STATE_HINT && hwnd == self.main_hwnd {
            FS_HINT_PENDING.store(false, Ordering::Release);
            let _ = self.sync_fullscreen_visibility_ex(false, true);
            return Some(LRESULT(0));
        }
        if msg == WM_APP_BAR_CB && hwnd == self.main_hwnd {
            // ABN_FULLSCREENAPP == 2: shell notifies immediate fullscreen enter/exit
            if wparam.0 == 2 {
                let _ = self.sync_fullscreen_visibility_ex(lparam.0 != 0, true);
                return Some(LRESULT(0));
            }
            // ABN_POSCHANGED == 1: re-assert our AppBar band ONLY if another AppBar changed WorkArea
            // and no bar is hidden/pre-hidden for a fullscreen transition.
            if wparam.0 == 1
                && is_appbar_registered()
                && self.is_native_taken_over()
                && !self
                    .bars
                    .iter()
                    .any(|b| b.hidden_for_fullscreen || b.pre_hidden_for_fullscreen_until.is_some())
            {
                if let Some(b0) = self.bars.first() {
                    let rc = RECT {
                        left: b0.bar_x,
                        top: b0.bar_y,
                        right: b0.bar_x + b0.bar_w,
                        bottom: b0.bar_y + b0.bar_h,
                    };
                    if !appbar_workarea_intact(self.cfg.bar_edge, rc) {
                        let _ = register_appbar(self.main_hwnd, self.cfg.bar_edge, rc);
                    }
                }
            }
            return Some(LRESULT(0));
        }
        if msg == self.taskbar_created_msg && self.taskbar_created_msg != 0 && hwnd == self.main_hwnd {
            let recently_recovered = self
                .last_explorer_recovery_at
                .is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
            if !recently_recovered {
                self.last_explorer_recovery_at = Some(Instant::now());
                if !self.main_hwnd.0.is_null() {
                    unsafe {
                        let _ = RegisterShellHookWindow(self.main_hwnd);
                    }
                    self.register_shell_icon_notify();
                    self.queue_global_icon_refresh_coalesced();
                }
                if self.is_native_taken_over() || self.is_native_takeover_pending() {
                    crate::native::invalidate_appbar_registration();
                    crate::native::clear_ready_explorer_pid();
                    let has_visible_native = crate::native::find_native_taskbars()
                        .iter()
                        .any(|&b| unsafe { IsWindowVisible(b).as_bool() });
                    if has_visible_native || self.is_native_takeover_pending() {
                        match self.begin_or_defer_native_takeover(true) {
                            TakeoverAttempt::Committed => self.finish_explorer_restart_recovery(),
                            TakeoverAttempt::Deferred => return Some(LRESULT(0)),
                            TakeoverAttempt::Failed => {
                                self.pending_cmds
                                    .push(BarCommand::DeferredTakeoverCompleted(false));
                                return Some(LRESULT(0));
                            }
                        }
                    } else {
                        self.finish_explorer_restart_recovery();
                    }
                } else {
                    self.pending_cmds.push(BarCommand::ExplorerRestarted);
                }
            }
            return Some(LRESULT(0));
        }
        if msg == self.shell_hook_msg && self.shell_hook_msg != 0 {
            let code = wparam.0;
            if matches!(code, HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED) {
                self.native_order_dirty = true;
            }
            if code == HSHELL_FLASH {
                let now = Instant::now();
                let fg_hwnd = self.external_foreground();
                let is_active_fg = lparam.0 != 0 && lparam.0 == fg_hwnd.0 as isize;
                if is_active_fg {
                    return Some(LRESULT(0));
                }
                if lparam.0 != 0 {
                    let expired = self
                        .pending_launch_target
                        .as_ref()
                        .is_some_and(|pending| now >= pending.expires_at);
                    if expired {
                        self.pending_launch_target = None;
                    }
                    if self.pending_launch_target.is_some() {
                        let flash_exe =
                            crate::native::window_exe_name(HWND(lparam.0 as *mut _)).unwrap_or_default();
                        let find_entry_key = |bars: &[BarViewState]| -> Option<String> {
                            bars.iter()
                                .flat_map(|bar| &bar.entries)
                                .find(|entry| entry.windows.iter().any(|win| win.hwnd == lparam.0))
                                .map(|entry| entry.key.clone())
                        };
                        let mut known_entry_key = find_entry_key(&self.bars);
                        let need_refresh = known_entry_key.is_none()
                            && self
                                .pending_launch_target
                                .as_ref()
                                .is_some_and(|p| p.entry_key.is_some() && p.exe_stem.is_none());
                        if need_refresh {
                            self.refresh_entries();
                            known_entry_key = find_entry_key(&self.bars);
                        }
                        if let Some(pending) = self.pending_launch_target.as_mut() {
                            if pending_launch_matches(
                                pending,
                                now,
                                known_entry_key.as_deref(),
                                &flash_exe,
                            ) {
                                if pending.promoted_hwnd != Some(lparam.0) {
                                    pending.promoted_hwnd = Some(lparam.0);
                                    let _ = crate::native::force_activate_window(HWND(lparam.0 as *mut _));
                                }
                                self.queue_window_list_refresh();
                                return Some(LRESULT(0));
                            }
                        }
                    }
                }
                let mut attention_changed = false;
                if lparam.0 != 0 {
                    self.flashing.insert(lparam.0, now);
                }
                self.refresh_entries();
                let app_enabled = self.cfg.effective_notification_icon_effect() != NotificationIconEffect::Off;
                let tray_synthetic = self.cfg.tray_replaces_native_blink();
                if lparam.0 != 0 && (app_enabled || tray_synthetic) {
                    for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
                        if !entry.any_active && entry.windows.iter().any(|win| win.hwnd == lparam.0) {
                            if app_enabled {
                                attention_changed |= self.app_attention.record_persistent(&entry.key, now);
                            }
                            if tray_synthetic {
                                for icon in self.tray_promoted.iter().chain(&self.tray_overflow_list) {
                                    if entry_matches_tray_icon(entry, icon) {
                                        attention_changed |= self.tray_attention.record_persistent(&icon.key, now);
                                    }
                                }
                            }
                        }
                    }
                    if attention_changed {
                        self.wake_vsync();
                    }
                }
                if lparam.0 != 0 && self.cfg.notif_takeover_enabled && self.cfg.notif_takeover_im_flash {
                    let target_hwnd = HWND(lparam.0 as *mut _);
                    let flash_exe = crate::native::window_exe_name(target_hwnd)
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let is_im = matches!(
                        flash_exe.as_str(),
                        "wechat.exe" | "weixin.exe" | "wxwork.exe" | "feishu.exe" | "lark.exe" | "dingtalk.exe" | "qq.exe"
                    );
                    if is_im {
                        let cooldown_ok = self
                            .last_im_flash_at
                            .get(&lparam.0)
                            .is_none_or(|t| now.saturating_duration_since(*t) >= Duration::from_secs(8));
                        if cooldown_ok {
                            self.last_im_flash_at.insert(lparam.0, now);
                            let mut tbuf = [0u16; 128];
                            let n = unsafe {
                                windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(
                                    target_hwnd,
                                    &mut tbuf,
                                )
                            };
                            let title = if n > 0 {
                                String::from_utf16_lossy(&tbuf[..n as usize])
                            } else {
                                String::new()
                            };
                            self.pending_cmds.push(BarCommand::ImWindowFlashed {
                                hwnd: lparam.0,
                                exe_name: flash_exe,
                                title,
                            });
                        }
                    }
                }
                self.render_all();
            } else if code == HSHELL_REDRAW {
                let icon_changed = self.check_window_icon_change(lparam.0);
                if icon_changed {
                    for bar in &mut self.bars {
                        if bar.entries.iter().any(|e| e.windows.iter().any(|w| w.hwnd == lparam.0)) {
                            bar.needs_render = true;
                        }
                    }
                    if let Some(t) = &mut self.thumbnails {
                        t.redraw_if_visible();
                    }
                    if let Some(p) = &mut self.app_overflow {
                        p.redraw_if_visible();
                    }
                    self.wake_vsync();
                    self.queue_window_list_refresh();
                } else if !self.app_switch_is_settling() || self.redraw_changed_window_metadata(lparam.0) {
                    self.queue_window_list_refresh();
                }
            } else if matches!(
                code,
                HSHELL_WINDOWCREATED
                    | HSHELL_WINDOWDESTROYED
                    | HSHELL_ACTIVATESHELLWINDOW
                    | HSHELL_WINDOWACTIVATED
                    | HSHELL_RUDEAPPACTIVATED
            ) {
                if code == HSHELL_WINDOWACTIVATED || code == HSHELL_RUDEAPPACTIVATED {
                    let was_flashing = self.flashing.remove(&lparam.0).is_some();
                    let mut fg = unsafe { GetForegroundWindow() };
                    if fg.0.is_null() && lparam.0 != 0 {
                        let cand = HWND(lparam.0 as *mut _);
                        if unsafe { IsWindow(cand).as_bool() } {
                            fg = cand;
                        }
                    }
                    self.note_window_foreground(
                        fg,
                        was_flashing,
                        code == HSHELL_RUDEAPPACTIVATED,
                    );
                }
                if code == HSHELL_WINDOWDESTROYED {
                    self.flashing.remove(&lparam.0);
                    self.window_icon_handles.remove(&lparam.0);
                    crate::taskbar::prune_hwnd_icon_state(lparam.0);
                    let was_tracked_fs = self.known_fullscreen_monitors.remove(&lparam.0).is_some()
                        || self
                            .bars
                            .iter()
                            .any(|b| b.hidden_for_fullscreen || b.last_fullscreen_hwnd == Some(lparam.0));
                    if let Some(animator) = &mut self.win_anim {
                        animator.invalidate_snapshot_for(lparam.0);
                    }
                    if was_tracked_fs {
                        let _ = self.sync_fullscreen_visibility_ex(false, false);
                    }
                }
                if code == HSHELL_ACTIVATESHELLWINDOW {
                    self.note_window_foreground(unsafe { GetForegroundWindow() }, false, false);
                }
                if matches!(code, HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED) {
                    self.queue_window_list_refresh();
                }
            }
            return Some(LRESULT(0));
        }

        match msg {
            WM_MOUSEACTIVATE => Some(self.handle_mouse_activate(hwnd, lparam)),
            WM_NCHITTEST => {
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.hit_test_overflow_nchittest(hwnd, sx, sy)
            }
            WM_TIMER => {
                if hwnd == self.main_hwnd && wparam.0 == DISPLAY_TOPOLOGY_TIMER_ID {
                    unsafe { let _ = KillTimer(hwnd, DISPLAY_TOPOLOGY_TIMER_ID); }
                    self.pending_cmds.push(BarCommand::DisplayTopologyChanged);
                } else if hwnd == self.main_hwnd && wparam.0 == ICON_REFRESH_COALESCE_TIMER_ID {
                    unsafe { let _ = KillTimer(hwnd, ICON_REFRESH_COALESCE_TIMER_ID); }
                    self.icon_refresh_coalesce_armed = false;
                    self.trigger_global_icon_refresh();
                } else if wparam.0 == SLOW_TIMER_ID {
                    self.slow_tick();
                } else if wparam.0 == CLOCK_TIMER_ID {
                    let volume_osd_expired = self.vol_osd_until.is_some_and(|until| Instant::now() >= until);
                    if volume_osd_expired {
                        self.vol_osd_until = None;
                    }
                    self.schedule_next_clock_timer();
                    let _ = self.sync_clock_if_changed(false);
                    if volume_osd_expired {
                        for bar in &mut self.bars {
                            bar.needs_render = true;
                        }
                        if !self.is_animating {
                            self.render_dirty_bars();
                        }
                    }
                } else if wparam.0 == INTERACT_TIMER_ID {
                    self.interact_tick();
                } else if wparam.0 == FOLLOWUP_REFRESH_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, FOLLOWUP_REFRESH_TIMER_ID);
                    }
                    self.window_list_refresh_queued = false;
                    if self.app_switch_is_settling() {
                        self.queue_window_list_refresh();
                    } else {
                        self.refresh_entries();
                        if !self.is_animating {
                            self.render_dirty_bars();
                        }
                    }
                } else if wparam.0 == WINDOW_TOGGLE_VERIFY_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, WINDOW_TOGGLE_VERIFY_TIMER_ID);
                    }
                    if let Some(pv) = self.pending_toggle_verify.take() {
                        let th = HWND(pv.hwnd as *mut _);
                        if self.window_transition_active() {
                            self.pending_toggle_verify = Some(pv);
                            unsafe { SetTimer(self.main_hwnd, WINDOW_TOGGLE_VERIFY_TIMER_ID, 80, None); }
                            return Some(LRESULT(0));
                        }
                        if unsafe { IsWindow(th).as_bool() }
                            && may_retry_window_toggle(
                                th, pv.prev_fg, pv.expect_minimize, self.external_foreground(),
                            )
                        {
                            let is_iconic = unsafe { IsIconic(th).as_bool() };
                            let need_retry = if pv.expect_minimize {
                                !is_iconic && unsafe { IsWindowVisible(th).as_bool() }
                            } else {
                                let already_fg = crate::native::is_window_foreground_or_owned(th)
                                    || (is_remote_desktop_window(th)
                                        && crate::native::is_window_foreground_or_same_app(
                                            th,
                                            None,
                                            &[],
                                        ));
                                is_iconic || !already_fg
                            };
                            if need_retry {
                                if pv.expect_minimize && pv.retry_stage < 2 {
                                    let use_force = pv.retry_stage >= 1;
                                    let _ = crate::native::force_minimize_window_async(th, use_force);
                                    let next_stage = pv.retry_stage + 1;
                                    let next_delay = if next_stage == 1 { 140 } else { 160 };
                                    self.pending_toggle_verify = Some(PendingToggleVerify {
                                        hwnd: pv.hwnd,
                                        expect_minimize: true,
                                        prev_fg: pv.prev_fg,
                                        retry_stage: next_stage,
                                        native_restore: pv.native_restore,
                                    });
                                    unsafe {
                                        SetTimer(self.main_hwnd, WINDOW_TOGGLE_VERIFY_TIMER_ID, next_delay, None);
                                    }
                                } else if !pv.expect_minimize && pv.retry_stage == 0 {
                                    if is_iconic {
                                        force_activate_window(th);
                                    } else if let Some(animator) = &mut self.win_anim {
                                        animator.activate_without_overlay(th, pv.native_restore);
                                    } else {
                                        force_activate_window(th);
                                    }
                                    self.pending_toggle_verify = Some(PendingToggleVerify {
                                        hwnd: pv.hwnd,
                                        expect_minimize: false,
                                        prev_fg: pv.prev_fg,
                                        retry_stage: 1,
                                        native_restore: pv.native_restore,
                                    });
                                    unsafe {
                                        SetTimer(self.main_hwnd, WINDOW_TOGGLE_VERIFY_TIMER_ID, 160, None);
                                    }
                                }
                            }
                        }
                    }
                    let foreground = unsafe { GetForegroundWindow() };
                    if !self.is_bar_chrome_hwnd(foreground) {
                        self.sync_cached_app_state(Some(foreground));
                    }
                } else if wparam.0 == ELEV_FALLBACK_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, ELEV_FALLBACK_TIMER_ID);
                    }
                    if let Some(pe) = self.pending_elev_fallback.take() {
                        let th = HWND(pe.hwnd as *mut _);
                        let target_failed = unsafe {
                            if !IsWindow(th).as_bool() {
                                false
                            } else if pe.expect_minimize {
                                !IsIconic(th).as_bool()
                            } else {
                                let fg = GetForegroundWindow();
                                let root_fg = if !fg.0.is_null() {
                                    GetAncestor(fg, GA_ROOTOWNER)
                                } else {
                                    HWND::default()
                                };
                                IsIconic(th).as_bool() || (fg != th && root_fg != th)
                            }
                        };
                        if target_failed && may_retry_window_toggle(
                            th, pe.prev_fg, pe.expect_minimize, self.external_foreground(),
                        ) {
                            if pe.attempts < 1 {
                                self.pending_elev_fallback = Some(PendingElevFallback {
                                    attempts: pe.attempts + 1,
                                    ..pe
                                });
                                unsafe {
                                    SetTimer(self.main_hwnd, ELEV_FALLBACK_TIMER_ID, 250, None);
                                }
                            } else {
                                let snap = self.tray_snapshot();
                                if let Some(ti_idx) =
                                    pick_notification_tray_match(&pe.entry_key, &pe.entry_label, &snap)
                                {
                                    let icon = &snap[ti_idx];
                                    self.acknowledge_tray_icon(&icon.key, icon.owner_pid);
                                    forward_tray_mouse(icon, WM_LBUTTONUP, pe.click_pt);
                                }
                                self.queue_window_list_refresh();
                            }
                        }
                    }
                } else if wparam.0 == IME_REFRESH_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, IME_REFRESH_TIMER_ID);
                    }
                    let new_ime = self.query_current_ime_status();
                    if new_ime != self.ime_status {
                        self.ime_status = new_ime;
                        if !self.ime_status.has_mode_button {
                            for bar in &mut self.bars {
                                if bar.hovered_control == Some(BarControlKind::ImeMode) {
                                    bar.hovered_control = None;
                                }
                            }
                        }
                        self.ime_refresh_stage = 0;
                        self.render_all();
                    } else {
                        self.ime_refresh_stage = self.ime_refresh_stage.saturating_add(1);
                        if let Some(delay) = next_ime_refresh_delay_ms(self.ime_refresh_stage) {
                            unsafe {
                                let _ = SetTimer(self.main_hwnd, IME_REFRESH_TIMER_ID, delay, None);
                            }
                        }
                    }
                } else if wparam.0 == ATTENTION_WAKE_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, ATTENTION_WAKE_TIMER_ID);
                    }
                    self.attention_wake_armed = false;
                    if !self.app_attention.is_empty() || !self.tray_attention.is_empty() {
                        for bar in &mut self.bars {
                            if !bar.hidden_for_fullscreen
                                && !bar.auto_hidden
                                && bar.pre_hidden_for_fullscreen_until.is_none()
                            {
                                bar.needs_render = true;
                            }
                        }
                        self.wake_vsync();
                    }
                } else if wparam.0 == DEFERRED_REBUILD_COALESCE_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, DEFERRED_REBUILD_COALESCE_TIMER_ID);
                    }
                    self.deferred_rebuild_timer_armed = false;
                    self.deferred_rebuild_first_queued_at = None;
                    self.queue_deferred_rebuild(false);
                } else if wparam.0 == DEVICE_RECOVERY_RETRY_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, DEVICE_RECOVERY_RETRY_TIMER_ID);
                    }
                    self.device_recovery_timer_armed = false;
                    if !self.engine.is_device_lost()
                        && self.engine.is_warp
                        && !self.bars.is_empty()
                        && self.all_bars_presented()
                    {
                        match RenderEngine::new_hardware_only() {
                            Ok(hw) => {
                                self.pending_prebuilt_engine = Some(hw);
                                self.queue_deferred_rebuild(true);
                            }
                            Err(_) => {
                                if self.device_recovery_retries < MAX_DEVICE_RECOVERY_RETRIES {
                                    self.device_recovery_retries =
                                        self.device_recovery_retries.saturating_add(1);
                                    self.arm_device_recovery_retry();
                                }
                            }
                        }
                    } else {
                        self.queue_deferred_rebuild(true);
                    }
                } else if wparam.0 == TAKEOVER_READY_TIMER_ID {
                    self.poll_pending_native_takeover();
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_mouse_move(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                self.handle_mouse_leave(hwnd);
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                self.handle_capture_changed(hwnd);
                self.sync_interact_timer();
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_lbutton_down(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_lbutton_dblclk(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                if let Some(bar) = self.bars.iter_mut().find(|b| b.overlay_hwnd == hwnd) {
                    if bar
                        .suppress_lbutton_up_until
                        .take()
                        .is_some_and(|u| Instant::now() < u)
                    {
                        return Some(LRESULT(0));
                    }
                }
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_lbutton_up(hwnd, x, y);
                self.sync_interact_timer();
                Some(LRESULT(0))
            }
            WM_MBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_mbutton_down(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_MBUTTONDBLCLK => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_mbutton_dblclk(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_MBUTTONUP => {
                if let Some(bar) = self.bars.iter_mut().find(|b| b.overlay_hwnd == hwnd) {
                    if bar
                        .suppress_mbutton_up_until
                        .take()
                        .is_some_and(|u| Instant::now() < u)
                    {
                        return Some(LRESULT(0));
                    }
                }
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_mbutton_up(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_rbutton_up(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_wheel(hwnd, delta, x, y);
                Some(LRESULT(0))
            }
            windows::Win32::UI::WindowsAndMessaging::WM_DEVICECHANGE
                if hwnd == self.main_hwnd && wparam.0 == DBT_DEVNODES_CHANGED => {
                // DBT_DEVNODES_CHANGED also arrives when a monitor changes on the same display mode.
                crate::taskbar::tray::notify_display_transition_grace(800);
                self.queue_topology_refresh();
                Some(LRESULT(1))
            }
            WM_DISPLAYCHANGE => {
                let is_bar_overlay = self.bars.iter().any(|b| b.overlay_hwnd == hwnd);
                if hwnd != self.main_hwnd && !is_bar_overlay {
                    return Some(LRESULT(0));
                }
                crate::taskbar::tray::notify_display_transition_grace(1200);
                PENDING_TOPOLOGY_RECONCILE.store(true, Ordering::Release);
                self.reset_window_transition_geometry();
                self.queue_topology_refresh();
                self.device_recovery_retries = 0;
                self.queue_deferred_rebuild_coalesced(false, DEFERRED_REBUILD_COALESCE_MS);
                Some(LRESULT(0))
            }
            WM_DPICHANGED_MSG => {
                let new_dpi = (wparam.0 & 0xFFFF) as u32;
                let dpi_changed = new_dpi >= 96
                    && (hwnd == self.main_hwnd
                        || self
                            .bars
                            .iter()
                            .any(|b| (b.overlay_hwnd == hwnd || b.backdrop_hwnd == hwnd) && b.mon.dpi != new_dpi));
                if dpi_changed {
                    crate::taskbar::tray::notify_display_transition_grace(1200);
                    PENDING_TOPOLOGY_RECONCILE.store(true, Ordering::Release);
                    self.reset_window_transition_geometry();
                    self.queue_topology_refresh();
                    self.queue_deferred_rebuild_coalesced(false, DEFERRED_REBUILD_COALESCE_MS);
                }
                Some(LRESULT(0))
            }
            WM_POWERBROADCAST_MSG => {
                if hwnd == self.main_hwnd
                    && (wparam.0 == PBT_APMRESUMEAUTOMATIC_CODE || wparam.0 == PBT_APMRESUMESUSPEND_CODE)
                {
                    crate::taskbar::tray::notify_display_transition_grace(1000);
                    PENDING_TOPOLOGY_RECONCILE.store(true, Ordering::Release);
                    self.device_recovery_retries = 0;
                    self.queue_deferred_rebuild_coalesced(false, DEFERRED_REBUILD_COALESCE_MS);
                    self.pending_cmds.push(BarCommand::SystemResumed);
                }
                Some(LRESULT(0))
            }
            WM_WTSSESSION_CHANGE_MSG => {
                if hwnd == self.main_hwnd
                    && matches!(
                        wparam.0,
                        WTS_CONSOLE_CONNECT_CODE | WTS_REMOTE_CONNECT_CODE | WTS_SESSION_UNLOCK_CODE
                    )
                {
                    crate::taskbar::tray::notify_display_transition_grace(1000);
                    PENDING_TOPOLOGY_RECONCILE.store(true, Ordering::Release);
                    self.device_recovery_retries = 0;
                    self.queue_deferred_rebuild_coalesced(false, DEFERRED_REBUILD_COALESCE_MS);
                    self.pending_cmds.push(BarCommand::SystemResumed);
                }
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => {
                if hwnd != self.main_hwnd {
                    return Some(LRESULT(0));
                }
                if msg == WM_SETTINGCHANGE {
                    let is_icons_change = wparam.0
                        == windows::Win32::UI::WindowsAndMessaging::SPI_SETICONS.0 as usize
                        || (wparam.0 == 0 && lparam.0 == 0)
                        || (lparam.0 != 0 && unsafe {
                            let ptr = lparam.0 as *const u16;
                            let mut len = 0usize;
                            while len < 64 && *ptr.add(len) != 0 {
                                len += 1;
                            }
                            let name = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                            name.eq_ignore_ascii_case("WindowMetrics")
                                || name.eq_ignore_ascii_case("IconMetrics")
                        });
                    if is_icons_change {
                        self.queue_global_icon_refresh_coalesced();
                    }
                    if self.keep_native_preview {
                        self.queue_deferred_rebuild(false);
                    }
                }
                self.pending_cmds.push(BarCommand::ThemeChanged);
                Some(LRESULT(0))
            }
            WM_DWMCOMPOSITIONCHANGED_MSG => {
                if hwnd != self.main_hwnd {
                    return Some(LRESULT(0));
                }
                PENDING_DWM_RECOVER.store(true, Ordering::Release);
                PENDING_TOPOLOGY_RECONCILE.store(true, Ordering::Release);
                self.queue_deferred_rebuild_coalesced(false, DEFERRED_REBUILD_COALESCE_MS);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    pub(super) fn queue_global_icon_refresh_coalesced(&mut self) {
        if self.main_hwnd.0.is_null() || self.icon_refresh_coalesce_armed {
            return;
        }
        unsafe {
            if SetTimer(
                self.main_hwnd,
                ICON_REFRESH_COALESCE_TIMER_ID,
                ICON_REFRESH_COALESCE_MS,
                None,
            ) != 0
            {
                self.icon_refresh_coalesce_armed = true;
            }
        }
    }

    pub(super) fn trigger_global_icon_refresh(&mut self) {
        crate::taskbar::invalidate_all_icon_caches();
        for bar in &mut self.bars {
            if !bar.hidden_for_fullscreen
                && !bar.auto_hidden
                && bar.pre_hidden_for_fullscreen_until.is_none()
            {
                bar.needs_render = true;
            }
        }
        if let Some(t) = &mut self.thumbnails {
            t.redraw_if_visible();
        }
        if let Some(p) = &mut self.app_overflow {
            p.redraw_if_visible();
        }
        self.wake_vsync();
    }

    pub(super) fn handle_shell_notify_message(&mut self, wparam: WPARAM, lparam: LPARAM) {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::UI::Shell::Common::ITEMIDLIST;
        use windows::Win32::UI::Shell::{
            SHChangeNotification_Lock, SHChangeNotification_Unlock, SHGetPathFromIDListW,
            SHCNE_ASSOCCHANGED, SHCNE_UPDATEIMAGE, SHCNE_UPDATEITEM,
        };

        let mut pidls: *mut *mut ITEMIDLIST = std::ptr::null_mut();
        let mut event_id: i32 = 0;
        let hlock = unsafe {
            SHChangeNotification_Lock(
                HANDLE(wparam.0 as *mut _),
                lparam.0 as u32,
                Some(&mut pidls),
                Some(&mut event_id),
            )
        };
        if hlock.is_invalid() || hlock.0.is_null() {
            return;
        }
        let ev = event_id as u32;
        let mut item_path = String::new();
        unsafe {
            if !pidls.is_null() && !(*pidls).is_null() {
                let mut buf = [0u16; 260];
                if SHGetPathFromIDListW(*pidls, &mut buf).as_bool() {
                    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    item_path = String::from_utf16_lossy(&buf[..len]);
                }
            }
            let _ = SHChangeNotification_Unlock(hlock);
        }

        if (ev & (SHCNE_ASSOCCHANGED.0 | SHCNE_UPDATEIMAGE.0)) != 0 {
            self.queue_global_icon_refresh_coalesced();
            return;
        }
        if (ev & SHCNE_UPDATEITEM.0) != 0 && !item_path.is_empty() {
            let norm = crate::taskbar::normalize_icon_path_key(&item_path);
            if norm.contains("\\user pinned\\taskbar\\") {
                self.handle_pinned_dir_changed();
                return;
            }
            let mut matched = false;
            let mut probes: Vec<(String, Option<String>)> = Vec::new();
            for p in &self.pinned {
                let lnk_str = p.lnk_path.to_string_lossy().to_string();
                let lnk_norm = crate::taskbar::normalize_icon_path_key(&lnk_str);
                let target_norm = crate::taskbar::normalize_icon_path_key(&p.target_exe);
                if (!lnk_norm.is_empty() && lnk_norm == norm)
                    || (!target_norm.is_empty() && target_norm == norm)
                {
                    matched = true;
                    if !lnk_str.is_empty() {
                        crate::taskbar::bump_path_icon_revision(&lnk_str);
                    }
                    if !p.target_exe.is_empty() {
                        crate::taskbar::bump_path_icon_revision(&p.target_exe);
                    }
                    probes.push((
                        item_path.clone(),
                        (!lnk_str.is_empty()).then_some(lnk_str),
                    ));
                }
            }
            if self
                .live_windows
                .iter()
                .any(|w| crate::taskbar::normalize_icon_path_key(&w.exe_path) == norm)
            {
                matched = true;
                crate::taskbar::bump_path_icon_revision(&item_path);
                probes.push((item_path.clone(), None));
            }
            if matched {
                if !probes.is_empty() {
                    self.icons.probe_paths(probes);
                }
                for bar in &mut self.bars {
                    bar.needs_render = true;
                }
                if let Some(t) = &mut self.thumbnails {
                    t.redraw_if_visible();
                }
                if let Some(p) = &mut self.app_overflow {
                    p.redraw_if_visible();
                }
                self.wake_vsync();
            }
        }
    }

    pub(super) fn handle_pinned_dir_changed(&mut self) {
        self.pinned = scan_pinned_apps(&self.cfg.pinned_order);
        let mut pairs: Vec<(String, Option<String>)> = Vec::with_capacity(self.pinned.len() * 2);
        for p in &self.pinned {
            let lnk = p.lnk_path.to_string_lossy().to_string();
            if !lnk.is_empty() {
                pairs.push((lnk.clone(), None));
            }
            if !p.target_exe.is_empty() {
                pairs.push((p.target_exe.clone(), (!lnk.is_empty()).then_some(lnk)));
            }
        }
        if !pairs.is_empty() {
            self.icons.probe_paths(pairs);
        }
        self.refresh_entries();
        if !self.is_animating {
            self.render_dirty_bars();
        }
    }

    pub(super) fn queue_icon_signature_sweep(&mut self) {
        let mut seen: HashSet<String> = HashSet::new();
        let mut pairs: Vec<(String, Option<String>)> = Vec::new();
        for p in &self.pinned {
            let lnk = p.lnk_path.to_string_lossy().to_string();
            if !lnk.is_empty() {
                let norm = crate::taskbar::normalize_icon_path_key(&lnk);
                if seen.insert(norm) {
                    pairs.push((lnk.clone(), None));
                }
            }
            if !p.target_exe.is_empty() {
                let norm = crate::taskbar::normalize_icon_path_key(&p.target_exe);
                if seen.insert(norm) {
                    pairs.push((p.target_exe.clone(), (!lnk.is_empty()).then_some(lnk)));
                }
            }
        }
        for w in &self.live_windows {
            if !w.exe_path.is_empty() {
                let norm = crate::taskbar::normalize_icon_path_key(&w.exe_path);
                if seen.insert(norm) {
                    pairs.push((w.exe_path.clone(), None));
                }
            }
        }
        if !pairs.is_empty() {
            self.icons.probe_paths(pairs);
        }
    }
}

pub(super) unsafe extern "system" fn backdrop_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT {
        let _ = ValidateRect(hwnd, None);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn take_pending_handoff_quit() -> bool {
    PENDING_HANDOFF_QUIT.swap(false, Ordering::SeqCst)
}

pub(crate) fn should_forward_overlay_wndproc_message(
    msg: u32,
    shell_hook_msg: u32,
    taskbar_created_msg: u32,
) -> bool {
    msg < WM_APP
        || msg == crate::accessibility::WM_ACCESS_ACTION
        || msg == WM_APP_OVERFLOW_ACTION
        || msg == WM_APP_APP_OVERFLOW_ACTION
        || msg == WM_APP_THUMB_CLOSED_WIN
        || msg == WM_APP_THUMB_ACTIVATE_WIN
        || msg == WM_APP_THUMB_MOUSE_LEAVE
        || msg == WM_APP_THUMB_RCLICK
        || msg == WM_APP_FG_CHANGED
        || msg == WM_APP_FS_STATE_HINT
        || msg == WM_APP_IME_UPDATED
        || msg == WM_APP_BAR_CB
        || msg == WM_APP_DEFERRED_REBUILD
        || msg == WM_APP_BACKDROP_LUMA_READY
        || msg == WM_APP_SHELL_NOTIFY
        || msg == WM_APP_PINNED_DIR_CHANGED
        || msg == crate::taskbar::WM_APP_ICON_CACHE_READY
        || (msg == shell_hook_msg && shell_hook_msg != 0)
        || (msg == taskbar_created_msg && taskbar_created_msg != 0)
}

pub(super) unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(result) = crate::accessibility::window_message(hwnd, msg, wparam, lparam) {
        return result;
    }
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT {
        let _ = ValidateRect(hwnd, None);
        return LRESULT(0);
    }
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_NCDESTROY {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_QUERYENDSESSION {
        return LRESULT(1);
    }
    if msg == WM_ENDSESSION {
        let main_hwnd = MAIN_OVERLAY_HWND.load(Ordering::Relaxed);
        if wparam.0 != 0 && (main_hwnd == 0 || main_hwnd == hwnd.0 as isize)
            && !SESSION_END_RESTORED.swap(true, Ordering::SeqCst)
        {
            crate::services::stop_all_service_delivery();
            crate::services::notif_takeover::emergency_restore_notif_takeover();
            crate::native::restore_native_taskbar_if_taken_over();
        }
        return LRESULT(0);
    }
    if msg == WM_APP_HANDOFF_QUIT {
        PENDING_HANDOFF_QUIT.store(true, Ordering::SeqCst);
        let _ = EndMenu();
        SendMessageW(hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));
        unsafe extern "system" fn cancel_dialog(h: HWND, _: LPARAM) -> BOOL {
            let mut class = [0u16; 32];
            let len = GetClassNameW(h, &mut class);
            if len > 0 && class[..len as usize].iter().copied().eq("#32770".encode_utf16()) {
                let _ = PostMessageW(h, WM_COMMAND, WPARAM(IDCANCEL.0 as usize), LPARAM(0));
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            BOOL(1)
        }
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(cancel_dialog), LPARAM(0));
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        return LRESULT(1);
    }
    if msg == WM_APP_EMERGENCY_RESTORE {
        crate::services::stop_all_service_delivery();
        unsafe extern "system" fn close_modal_cb(h: HWND, _: LPARAM) -> BOOL {
            let mut cls = [0u16; 32];
            let n = GetClassNameW(h, &mut cls);
            if n > 0 && String::from_utf16_lossy(&cls[..n as usize]) == "#32770" {
                let _ = PostMessageW(h, WM_COMMAND, WPARAM(IDNO.0 as usize), LPARAM(0));
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            BOOL(1)
        }
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(close_modal_cb), LPARAM(0));
        crate::native::restore_native_taskbar_now();
        PostQuitMessage(0);
        return LRESULT(1);
    }
    if msg == WM_APP_UNHOOK_NATIVE {
        crate::native::uninstall_native_taskbar_watcher();
        return LRESULT(1);
    }
    if msg == WM_APP_OPEN_SETTINGS {
        if wparam.0 == 1 {
            let _ = PostMessageW(hwnd, WM_APP_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
            return LRESULT(1);
        }
        return LRESULT(0);
    }

    if msg == WM_WINDOWPOSCHANGING {
        clamp_host_overlay_windowpos_changing_atomic(hwnd, lparam);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_WINDOWPOSCHANGED {
        let res = DefWindowProcW(hwnd, msg, wparam, lparam);
        repair_host_overlay_after_windowpos_changed_atomic(hwnd);
        return res;
    }

    let Some(_guard) = crate::native::compat::try_enter_wndproc_lock(&OVERLAY_LOCK) else {
        if matches!(
            msg,
            WM_DISPLAYCHANGE
                | WM_DPICHANGED_MSG
                | windows::Win32::UI::WindowsAndMessaging::WM_DEVICECHANGE
                | WM_WTSSESSION_CHANGE_MSG
                | WM_POWERBROADCAST_MSG
                | WM_DWMCOMPOSITIONCHANGED_MSG
        ) {
            crate::taskbar::tray::notify_display_transition_grace(1200);
            PENDING_TOPOLOGY_RECONCILE.store(true, Ordering::Release);
            if msg == WM_DWMCOMPOSITIONCHANGED_MSG {
                PENDING_DWM_RECOVER.store(true, Ordering::Release);
            }
            let main_raw = MAIN_OVERLAY_HWND.load(Ordering::Relaxed);
            if main_raw != 0 {
                let _ = PostMessageW(
                    HWND(main_raw as *mut _),
                    WM_APP_DEFERRED_REBUILD,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    let mgr_raw = MANAGER_PTR.load(std::sync::atomic::Ordering::Relaxed);
    if mgr_raw != 0 {
        let mgr = &mut *(mgr_raw as *mut TaskbarManager);
        if should_forward_overlay_wndproc_message(msg, mgr.shell_hook_msg, mgr.taskbar_created_msg)
        {
            if let Some(res) = mgr.handle_message(hwnd, msg, wparam, lparam) {
                if (!mgr.pending_cmds.is_empty()
                    || mgr
                        .tray_overflow
                        .as_ref()
                        .map(|p| !p.pending_actions.is_empty())
                        .unwrap_or(false)
                    || mgr
                        .app_overflow
                        .as_ref()
                        .map(|p| !p.pending_actions.is_empty())
                        .unwrap_or(false))
                    && !mgr.main_hwnd.0.is_null()
                {
                    let _ = PostMessageW(mgr.main_hwnd, WM_APP + 99, WPARAM(0), LPARAM(0));
                }
                return res;
            }
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}
