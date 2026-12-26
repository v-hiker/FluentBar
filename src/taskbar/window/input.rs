use super::*;

impl TaskbarManager {
    pub(super) fn hit_test_overflow_nchittest(&self, hwnd: HWND, screen_x: i32, screen_y: i32) -> Option<LRESULT> {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return None;
        };
        if idx == self.tray_host_bar_idx().unwrap_or(0) {
            for rc in self.plugins.attached_drawing_rects() {
                if screen_x >= rc.left && screen_x < rc.right && screen_y >= rc.top && screen_y < rc.bottom {
                    return Some(LRESULT(HTTRANSPARENT as isize));
                }
            }
        }
        let bar = &self.bars[idx];
        let lx = (screen_x - bar.ov_x) as f32 / bar.scale;
        let ly = (screen_y - bar.ov_y) as f32 / bar.scale;
        let bar_h = bar.bar_h as f32 / bar.scale;
        let cap_x = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
        let cap_w = bar.bar_w as f32 / bar.scale;
        let bar_top = (bar.bar_y - bar.ov_y) as f32 / bar.scale;

        if lx >= cap_x && lx <= cap_x + cap_w && ly >= bar_top && ly <= bar_top + bar_h {
            return Some(LRESULT(HTCLIENT as isize));
        }
        for slot in &bar.slots {
            if lx >= slot.hit_rect.left as f32
                && lx <= slot.hit_rect.right as f32
                && ly >= slot.hit_rect.top as f32
                && ly <= slot.hit_rect.bottom as f32
            {
                return Some(LRESULT(HTCLIENT as isize));
            }
        }
        Some(LRESULT(HTTRANSPARENT as isize))
    }

    pub(super) fn handle_mouse_move(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        if self.open_flyouts.ctx && self.bars[idx].ctx_locked_cursor_x.is_some() {
            return;
        }
        if (self.bars[idx].drag_active || self.bars[idx].tray_drag_active)
            && !crate::native::is_primary_mouse_button_down()
        {
            self.handle_lbutton_up(hwnd, x_px, y_px);
            self.bars[idx].suppress_lbutton_up_until =
                Some(Instant::now() + Duration::from_millis(120));
            return;
        }
        if self.bars[idx].drag_from.is_some() || self.bars[idx].tray_drag_key.is_some() {
            let cur_scr = POINT {
                x: self.bars[idx].ov_x + x_px,
                y: self.bars[idx].ov_y + y_px,
            };
            self.bars[idx].last_drag_poll_pt = Some(cur_scr);
        }
        let (lx, ly, bar_h_log, is_dragging, drag_start, drag_grab_off, tray_drag_id, tray_drag_key, tray_drag_start, ov_x, ov_y, was_tracked) = {
            let b = &self.bars[idx];
            (
                x_px as f32 / b.scale,
                y_px as f32 / b.scale,
                b.bar_h as f32 / b.scale,
                b.drag_from,
                b.drag_start_pt,
                b.drag_grab_offset_x,
                b.tray_drag_id.clone(),
                b.tray_drag_key.clone(),
                b.tray_drag_start,
                b.ov_x,
                b.ov_y,
                b.mouse_leave_tracked,
            )
        };

        if !was_tracked {
            unsafe {
                let mut tme = windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT>() as u32,
                    dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if windows::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut tme).is_ok() {
                    self.bars[idx].mouse_leave_tracked = true;
                }
            }
        }

        let in_bar_band = {
            let bar = &mut self.bars[idx];
            let in_bar_band = if self.cfg.bar_edge.is_vertical() {
                let bar_left = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
                let bar_w_log = bar.bar_w as f32 / bar.scale;
                lx >= bar_left - 4.0 && lx <= bar_left + bar_w_log + 4.0
            } else {
                let expand_downward = self.cfg.bar_edge == BarEdge::Top;
                let bar_top = (bar.bar_y - bar.ov_y) as f32 / bar.scale;
                if expand_downward {
                    ly >= bar_top - 4.0 && ly <= bar_top + bar_h_log + 2.0
                } else {
                    ly >= bar_top - 2.0 && ly <= bar_top + bar_h_log + 4.0
                }
            };
            bar.cursor_local = if in_bar_band || bar.hovered_slot.is_some() {
                Some((lx, ly))
            } else {
                None
            };
            in_bar_band
        };

        // Smooth promoted tray icon drag reorder & auto-open overflow panel for continuous 2D placement
        if let (Some(drag_id), Some(drag_key), Some(ts)) = (tray_drag_id, tray_drag_key, tray_drag_start) {
            self.validate_active_tray_drags(true);
            if self.bars[idx].tray_drag_key.is_none() {
                return;
            }
            let cur_scr_x = ov_x + x_px;
            let cur_scr_y = ov_y + y_px;
            let sc_eff = self.bars[idx].scale.max(1.0);
            let dx_dip = (cur_scr_x - ts.x) as f32 / sc_eff;
            let dy_dip = (cur_scr_y - ts.y) as f32 / sc_eff;
            if dx_dip.hypot(dy_dip) >= 8.0 || self.bars[idx].tray_drag_active {
                let (chev_rect, bar_anchor_x, bar_anchor_y, bar_mon, bar_scale, bar_top_log, bar_left_log, bar_w_log) = {
                    let bar = &mut self.bars[idx];
                    bar.tray_drag_active = true;
                    bar.tray_drag_lift.set_target(1.0);
                    bar.tray_drag_lx =
                        clamp_outer_tray_drag_lx(lx, bar.tray_overflow_rect, &bar.tray_rects);
                    bar.tray_drag_ly = ly;
                    let log_h = bar.ov_h as f32 / bar.scale;
                    let bar_left_log = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
                    let bar_w_log = bar.bar_w as f32 / bar.scale;
                    let bar_top_log = if self.cfg.bar_edge == BarEdge::Top {
                        0.0
                    } else {
                        log_h - bar_h_log
                    };
                    let ax = match self.cfg.bar_edge {
                        BarEdge::Left => bar.bar_x + bar.bar_w,
                        BarEdge::Right => bar.bar_x,
                        _ => ov_x + ((bar.tray_overflow_rect.x + bar.tray_overflow_rect.w * 0.5) * bar.scale) as i32,
                    };
                    let ay = match self.cfg.bar_edge {
                        BarEdge::Top => bar.bar_y + bar.bar_h,
                        BarEdge::Bottom => bar.bar_y,
                        BarEdge::Left | BarEdge::Right => {
                            ov_y + ((bar.tray_overflow_rect.y + bar.tray_overflow_rect.h * 0.5) * bar.scale) as i32
                        }
                    };
                    (
                        bar.tray_overflow_rect,
                        ax,
                        ay,
                        bar.mon.clone(),
                        bar.scale,
                        bar_top_log,
                        bar_left_log,
                        bar_w_log,
                    )
                };

                let chev_screen_rc = RECT {
                    left: ov_x + (chev_rect.x * bar_scale).round() as i32,
                    top: ov_y + (chev_rect.y * bar_scale).round() as i32,
                    right: ov_x + ((chev_rect.x + chev_rect.w) * bar_scale).round() as i32,
                    bottom: ov_y + ((chev_rect.y + chev_rect.h) * bar_scale).round() as i32,
                };
                let (over_chevron, in_outer_tray_reorder_zone, pulled_off_bar) = if self.cfg.bar_edge.is_vertical() {
                    let over_chev = ly <= chev_rect.y + chev_rect.h + 2.0;
                    let in_band = match self.cfg.bar_edge {
                        BarEdge::Left => lx <= bar_left_log + bar_w_log,
                        BarEdge::Right => lx >= bar_left_log,
                        _ => false,
                    };
                    let pulled = match self.cfg.bar_edge {
                        BarEdge::Left => lx > bar_left_log + bar_w_log + 14.0,
                        BarEdge::Right => lx < bar_left_log - 14.0,
                        _ => false,
                    };
                    (over_chev, in_band && !over_chev, pulled)
                } else {
                    let over_chev = lx <= chev_rect.x + chev_rect.w + 2.0;
                    let in_band = match self.cfg.bar_edge {
                        BarEdge::Bottom => ly >= bar_top_log,
                        BarEdge::Top => ly <= bar_top_log + bar_h_log,
                        _ => false,
                    };
                    let pulled = match self.cfg.bar_edge {
                        BarEdge::Bottom => ly < bar_top_log - 14.0,
                        BarEdge::Top => ly > bar_top_log + bar_h_log + 14.0,
                        _ => false,
                    };
                    (over_chev, in_band && !over_chev, pulled)
                };
                let near_open_pop = !in_outer_tray_reorder_zone
                    && self
                        .tray_overflow
                        .as_ref()
                        .is_some_and(|p| p.visible && p.is_point_in_or_near(cur_scr_x, cur_scr_y, 6.0));
                let want_overflow = !in_outer_tray_reorder_zone && (over_chevron || pulled_off_bar || near_open_pop);
                let mut in_overflow_pop = false;
                let mut keep_overflow_open = want_overflow;
                let over_list = if want_overflow {
                    Some(self.overflow_list_for_bar(idx))
                } else {
                    None
                };
                if let Some(pop) = &mut self.tray_overflow {
                    if in_outer_tray_reorder_zone {
                        if pop.visible && pop.is_active_incoming_drag_for(&drag_key) {
                            pop.finish_incoming_drag(false);
                        }
                        in_overflow_pop = false;
                        keep_overflow_open = false;
                    } else {
                        if want_overflow && !pop.is_active_incoming_drag_for(&drag_key) {
                            if let Some(dragged_entry) = self.tray_promoted.iter().find(|e| e.key == drag_key).cloned() {
                                pop.bind_ptr();
                                let over_slice = over_list.as_deref().unwrap_or(&self.tray_overflow_list);
                                pop.owner_bar_idx = Some(idx);
                                pop.open_for_incoming_drag(
                                    over_slice,
                                    dragged_entry,
                                    bar_anchor_x,
                                    bar_anchor_y,
                                    &bar_mon,
                                    &self.cfg,
                                );
                            }
                        }
                        if pop.visible {
                            match pop.update_incoming_drag(cur_scr_x, cur_scr_y, chev_screen_rc) {
                                crate::taskbar::tray::IncomingDragZone::InsidePanel => {
                                    in_overflow_pop = true;
                                    keep_overflow_open = true;
                                }
                                crate::taskbar::tray::IncomingDragZone::BridgeOrChevron => {
                                    in_overflow_pop = false;
                                    keep_overflow_open = true;
                                }
                                crate::taskbar::tray::IncomingDragZone::Outside => {
                                    in_overflow_pop = false;
                                    if !pulled_off_bar && !over_chevron {
                                        keep_overflow_open = false;
                                        pop.finish_incoming_drag(false);
                                    }
                                }
                            }
                        }
                    }
                }

                let bar = &mut self.bars[idx];
                bar.tray_drag_in_overflow_popup = in_overflow_pop;
                bar.tray_drag_over_overflow = in_overflow_pop || keep_overflow_open;

                if !bar.tray_drag_over_overflow {
                    if let Some(mut cur_vis) = bar.tray_rects.iter().position(|(_, ti)| self.tray_promoted.get(*ti).is_some_and(|ic| ic.key == drag_key)) {
                        let is_vert = self.cfg.bar_edge.is_vertical();
                        let drag_pos = if is_vert { bar.tray_drag_ly } else { bar.tray_drag_lx };
                        let mut swapped_now = false;
                        loop {
                            let mut swap_to: Option<usize> = None;
                            if cur_vis > 0 {
                                if let Some((pr, _)) = bar.tray_rects.get(cur_vis - 1) {
                                    let p_mid = if is_vert { pr.y + pr.h * 0.5 } else { pr.x + pr.w * 0.5 };
                                    if drag_pos < p_mid {
                                        swap_to = Some(cur_vis - 1);
                                    }
                                }
                            }
                            if swap_to.is_none() && cur_vis + 1 < bar.tray_rects.len() {
                                if let Some((nr, _)) = bar.tray_rects.get(cur_vis + 1) {
                                    let n_mid = if is_vert { nr.y + nr.h * 0.5 } else { nr.x + nr.w * 0.5 };
                                    if drag_pos > n_mid {
                                        swap_to = Some(cur_vis + 1);
                                    }
                                }
                            }
                            let Some(ti) = swap_to else {
                                break;
                            };
                            let p_cur = bar.tray_rects[cur_vis].1;
                            let p_ti = bar.tray_rects[ti].1;
                            let from_cx = bar.tray_rects[cur_vis].0.x + bar.tray_rects[cur_vis].0.w * 0.5;
                            let to_cx = bar.tray_rects[ti].0.x + bar.tray_rects[ti].0.w * 0.5;
                            self.tray_promoted.swap(p_cur, p_ti);
                            while bar.tray_x_offsets.len() <= p_cur.max(p_ti) {
                                bar.tray_x_offsets.push(Spring::new(0.0, 0.16, 0.10));
                            }
                            bar.tray_x_offsets.swap(p_cur, p_ti);
                            bar.tray_x_offsets[p_cur].value += to_cx - from_cx;
                            bar.tray_x_offsets[p_cur].target = 0.0;
                            bar.tray_drag_swapped = true;
                            swapped_now = true;
                            cur_vis = ti;
                        }
                        if swapped_now {
                            let new_order: Vec<String> = self
                                .tray_promoted
                                .iter()
                                .chain(self.tray_overflow_list.iter())
                                .map(|e| e.stable_id.clone())
                                .collect();
                            self.pending_cmds.push(BarCommand::TrayOrderChanged(new_order));
                        }
                    } else {
                        bar.tray_drag_id = None;
                        bar.tray_drag_key = None;
                        bar.tray_drag_start = None;
                        bar.tray_drag_active = false;
                        bar.tray_drag_swapped = false;
                        bar.tray_drag_lift.snap(0.0);
                        bar.tray_drag_lift.set_target(0.0);
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                    }
                }
                let _ = drag_id;
                bar.needs_render = true;
            }
        }

        // Smooth FULL-SPAN app icon drag reorder (pinned + running unified across entire bar)
        let mut did_app_drag = false;
        if let (Some(mut cur_i), Some(start_pt)) = (is_dragging, drag_start) {
            let sc_eff = self.bars[idx].scale.max(1.0);
            let dx_dip = ((ov_x + x_px) - start_pt.x) as f32 / sc_eff;
            let dy_dip = ((ov_y + y_px) - start_pt.y) as f32 / sc_eff;
            if dx_dip.abs() >= 8.0 || dx_dip.hypot(dy_dip) >= 12.0 || self.bars[idx].drag_active {
                did_app_drag = true;
                self.hover_thumb_since = None;
                if let Some(th) = &mut self.thumbnails {
                    th.hide();
                }

                {
                    let bar = &mut self.bars[idx];
                    bar.drag_active = true;
                    bar.drag_lift.set_target(1.0);
                    if cur_i < bar.entries.len() && cur_i < bar.slots.len() && !bar.entries.is_empty() {
                        if self.cfg.bar_edge.is_vertical() {
                            let min_y = bar.slots.first().map(|s| s.center_y - 18.0).unwrap_or(ly);
                            let max_y = bar.slots.last().map(|s| s.center_y + 18.0).unwrap_or(ly);
                            let drag_ly = (ly - drag_grab_off).clamp(min_y, max_y);
                            bar.drag_cursor_lx = drag_ly;
                            bar.drag_visual_x.set_target(bar.drag_cursor_lx);

                            let last_idx = bar.slots.len().saturating_sub(1);
                            loop {
                                let mut to_opt: Option<usize> = None;
                                if cur_i > 0 {
                                    if let Some(prev_s) = bar.slots.get(cur_i - 1) {
                                        if drag_ly < prev_s.center_y {
                                            to_opt = Some(cur_i - 1);
                                        }
                                    }
                                }
                                if to_opt.is_none() && cur_i < last_idx {
                                    if let Some(next_s) = bar.slots.get(cur_i + 1) {
                                        if drag_ly > next_s.center_y {
                                            to_opt = Some(cur_i + 1);
                                        }
                                    }
                                }
                                let Some(to_i) = to_opt else {
                                    break;
                                };
                                let from_cy = bar.slots[cur_i].center_y;
                                let to_cy = bar.slots[to_i].center_y;
                                bar.entries.swap(cur_i, to_i);
                                bar.slots.swap(cur_i, to_i);
                                bar.slots[cur_i].center_y = from_cy;
                                bar.slots[to_i].center_y = to_cy;
                                bar.anim.swap_slots(cur_i, to_i);
                                cur_i = to_i;
                                bar.drag_from = Some(cur_i);
                            }
                        } else {
                            let min_x = bar.slots.first().map(|s| s.center_x - 18.0).unwrap_or(lx);
                            let max_x = bar.slots.last().map(|s| s.center_x + 18.0).unwrap_or(lx);
                            let drag_lx = (lx - drag_grab_off).clamp(min_x, max_x);
                            bar.drag_cursor_lx = drag_lx;
                            bar.drag_visual_x.set_target(bar.drag_cursor_lx);

                            let last_idx = bar.slots.len().saturating_sub(1);
                            loop {
                                let mut to_opt: Option<usize> = None;
                                if cur_i > 0 {
                                    if let Some(prev_s) = bar.slots.get(cur_i - 1) {
                                        if drag_lx < prev_s.center_x {
                                            to_opt = Some(cur_i - 1);
                                        }
                                    }
                                }
                                if to_opt.is_none() && cur_i < last_idx {
                                    if let Some(next_s) = bar.slots.get(cur_i + 1) {
                                        if drag_lx > next_s.center_x {
                                            to_opt = Some(cur_i + 1);
                                        }
                                    }
                                }
                                let Some(to_i) = to_opt else {
                                    break;
                                };
                                let from_cx = bar.slots[cur_i].center_x;
                                let to_cx = bar.slots[to_i].center_x;
                                bar.entries.swap(cur_i, to_i);
                                bar.slots.swap(cur_i, to_i);
                                bar.slots[cur_i].center_x = from_cx;
                                bar.slots[to_i].center_x = to_cx;
                                bar.anim.swap_slots(cur_i, to_i);
                                bar.anim.nudge_x(cur_i, to_cx - from_cx);
                                cur_i = to_i;
                                bar.drag_from = Some(cur_i);
                            }
                        }
                    }
                    bar.needs_render = true;
                }
            }
        }

        let any_flyout_open = self.any_flyout_blocks_thumbnails();
        let bar = &mut self.bars[idx];
        let mut new_slot = None;
        if !did_app_drag && !bar.tray_drag_active {
            for (i, slot) in bar.slots.iter().enumerate() {
                if lx >= slot.hit_rect.left as f32
                    && lx <= slot.hit_rect.right as f32
                    && ly >= slot.hit_rect.top as f32
                    && ly <= slot.hit_rect.bottom as f32
                {
                    new_slot = Some(i);
                    break;
                }
            }
        }

        let new_ctrl = if did_app_drag || bar.tray_drag_active || new_slot.is_some() {
            None
        } else {
            bar.control_at(lx, ly)
        };

        let slot_changed = bar.hovered_slot != new_slot;
        if slot_changed {
            bar.thumb_click_suppressed = None;
            if let Some(entry) = new_slot.and_then(|slot| bar.entries.get(slot)) {
                crate::taskbar::jumplist::prewarm_jumplist_async(entry, Lang::resolve(self.cfg.language));
            }
        }
        let ctrl_changed = bar.hovered_control != new_ctrl;
        bar.hovered_slot = new_slot;
        bar.hovered_control = new_ctrl;
        if !in_bar_band && bar.hovered_slot.is_none() && !did_app_drag && !bar.tray_drag_active {
            bar.cursor_local = None;
        }
        let tray_press_or_drag = bar.tray_drag_key.is_some() || bar.tray_drag_active;
        let hovered_tray_key = if let Some(BarControlKind::TrayItem(ti)) = new_ctrl {
            bar.tray_rects.get(ti).and_then(|(_, index)| self.tray_promoted.get(*index)).map(|ic| ic.key.as_str())
        } else {
            None
        };
        let suppress_hover = any_flyout_open
            || should_suppress_tray_hover(
                self.suppressed_tray_hover_key.as_deref(),
                hovered_tray_key,
                tray_press_or_drag,
            );
        let clear_suppressed_hover = !tray_press_or_drag
            && self
                .suppressed_tray_hover_key
                .as_deref()
                .is_some_and(|k| Some(k) != hovered_tray_key);
        let next_tray_hover = if !suppress_hover {
            if let Some(BarControlKind::TrayItem(ti)) = new_ctrl {
                bar.tray_rects.get(ti).and_then(|(r, index)| {
                    let ic = self.tray_promoted.get(*index)?;
                    let rc = Self::bar_tray_icon_screen_rect(bar, *r);
                    Some((
                        ic.clone(),
                        rc,
                        bar.mon.bounds,
                        bar.scale,
                        self.cfg.bar_edge != BarEdge::Top,
                        false,
                    ))
                })
            } else {
                None
            }
        } else {
            None
        };
        if slot_changed
            || ctrl_changed
            || bar.drag_active
            || bar.tray_drag_active
            || (!self.cfg.animations_enabled
                && self.cfg.effective_magnification_enabled(bar.mon.is_primary)
                && bar.cursor_local.is_some())
        {
            bar.needs_render = true;
        }
        if ctrl_changed {
            if bar.pressed_control != new_ctrl {
                bar.pressed_control = None;
            }
            self.wake_vsync();
        }
        if clear_suppressed_hover {
            self.suppressed_tray_hover_key = None;
        }
        if let Some(next_h) = next_tray_hover {
            self.update_tray_hover(Some(next_h));
        } else if self.tray_hover.as_ref().is_some_and(|h| !h.from_overflow) {
            self.update_tray_hover(None);
        }

        if !did_app_drag {
            let now = Instant::now();
            let cur_screen_pt = POINT {
                x: ov_x + x_px,
                y: ov_y + y_px,
            };
            if self.any_flyout_blocks_thumbnails() {
                self.hide_thumbnails_immediately();
            } else if self.thumbnails.as_ref().is_some_and(|t| t.visible) {
                let is_source_slot = new_slot.is_some_and(|si| {
                    self.thumb_source_bar == Some(idx)
                        && self.bars[idx]
                            .entries
                            .get(si)
                            .map(|e| &e.key)
                            == self.thumb_source_key.as_ref()
                });
                let edge = self.cfg.bar_edge;
                if is_source_slot {
                    self.thumb_grace_until = None;
                    self.thumb_neighbor_dwell = None;
                    let update_anchor = self.thumb_aim_anchor.is_none_or(|prev| match edge {
                        BarEdge::Bottom => cur_screen_pt.y >= prev.y,
                        BarEdge::Top => cur_screen_pt.y <= prev.y,
                        BarEdge::Left => cur_screen_pt.x <= prev.x,
                        BarEdge::Right => cur_screen_pt.x >= prev.x,
                    });
                    if update_anchor {
                        self.thumb_aim_anchor = Some(cur_screen_pt);
                        self.thumb_aim_until = Some(now + Duration::from_millis(420));
                        if let Some(rc) = self.thumbnails.as_ref().and_then(|t| t.screen_rect()) {
                            self.thumb_aim_last_dist = Some(dist_to_thumb_rect_edge(edge, cur_screen_pt, rc));
                        }
                    }
                } else {
                    let th_rc = self.thumbnails.as_ref().and_then(|t| t.screen_rect());
                    let in_corridor = th_rc
                        .zip(self.thumb_aim_anchor)
                        .is_some_and(|(rc, anchor)| {
                            self.thumb_aim_until.is_some_and(|u| now <= u)
                                && point_in_thumb_aim_corridor(edge, cur_screen_pt, anchor, rc, 14)
                        });
                    if in_corridor {
                        if let Some(rc) = th_rc {
                            let dist = dist_to_thumb_rect_edge(edge, cur_screen_pt, rc);
                            if self
                                .thumb_aim_last_dist
                                .is_some_and(|prev| dist + 2 <= prev)
                            {
                                self.thumb_aim_until = Some(now + Duration::from_millis(320));
                                self.thumb_aim_last_dist = Some(dist);
                            }
                        }
                        if let Some(si) = new_slot {
                            if self.cfg.show_thumbnails {
                                let same_dwell = self
                                    .thumb_neighbor_dwell
                                    .is_some_and(|(b, s, _, _)| b == idx && s == si);
                                if !same_dwell {
                                    self.thumb_neighbor_dwell =
                                        Some((idx, si, now, Duration::from_millis(140)));
                                }
                            } else {
                                self.thumb_neighbor_dwell = None;
                            }
                        } else {
                            self.thumb_neighbor_dwell = None;
                            self.thumb_grace_until = Some(now + Duration::from_millis(260));
                        }
                    } else {
                        self.thumb_aim_anchor = None;
                        self.thumb_aim_until = None;
                        self.thumb_aim_last_dist = None;
                        if self.cfg.show_thumbnails {
                            let (next_dwell, changed_dwell) = update_outside_corridor_thumb_dwell(
                                self.thumb_neighbor_dwell,
                                idx,
                                new_slot,
                                now,
                            );
                            self.thumb_neighbor_dwell = next_dwell;
                            if slot_changed || changed_dwell {
                                if new_slot.is_some() {
                                    self.thumb_grace_until = None;
                                    self.hover_thumb_since = None;
                                } else {
                                    self.hover_thumb_since = None;
                                    self.thumb_grace_until = Some(now + Duration::from_millis(140));
                                }
                            }
                        } else {
                            self.thumb_neighbor_dwell = None;
                            self.hover_thumb_since = None;
                            if self.thumb_grace_until.is_none() {
                                self.thumb_grace_until = Some(now + Duration::from_millis(140));
                            }
                        }
                    }
                }
            } else if let Some(si) = new_slot {
                self.thumb_grace_until = None;
                let entry_key = self.bars[idx].entries.get(si).map(|e| e.key.as_str());
                let can_preview = self.cfg.show_thumbnails
                    && self.bars[idx]
                        .entries
                        .get(si)
                        .is_some_and(|e| !e.windows.is_empty());
                let click_suppressed = self.bars[idx].thumb_click_suppressed.as_deref() == entry_key
                    && entry_key.is_some();
                if !can_preview {
                    self.hover_thumb_since = None;
                    if slot_changed {
                        self.hide_thumbnails_immediately();
                    }
                } else if !click_suppressed
                    && (slot_changed
                        || self
                            .hover_thumb_since
                            .is_none_or(|(b, s, _)| b != idx || s != si))
                {
                    self.hover_thumb_since = Some((idx, si, now));
                }
            } else if slot_changed {
                self.hover_thumb_since = None;
            }
        }

        if slot_changed
            || ctrl_changed
            || !was_tracked
            || did_app_drag
            || self.bars[idx].tray_drag_active
            || self.interact_timer_ms == 0
            || self.hover_thumb_since.is_some()
            || self.thumb_grace_until.is_some()
            || self.thumb_neighbor_dwell.is_some()
        {
            self.sync_interact_timer();
        }
        self.wake_vsync();
    }

    pub(super) fn handle_mouse_leave(&mut self, hwnd: HWND) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let bar = &mut self.bars[idx];
        bar.mouse_leave_tracked = false;
        bar.thumb_click_suppressed = None;
        bar.thumb_open_on_lbutton_down = None;
        if bar.drag_from.is_some() || bar.tray_drag_id.is_some() {
            return;
        }
        if self.open_flyouts.ctx && bar.ctx_locked_cursor_x.is_some() {
            bar.pressed_slot = None;
            bar.hovered_control = None;
            return;
        }
        bar.cursor_local = None;
        bar.hovered_slot = None;
        bar.pressed_slot = None;
        bar.hovered_control = None;
        bar.pressed_control = None;
        let vol_osd_active = self.vol_osd_until.map(|u| Instant::now() < u).unwrap_or(false);
        if !vol_osd_active && !bar.tray_drag_over_overflow {
            bar.tooltip_protrusions.clear();
            sync_overlay_clip_region_for_bar(bar, &self.cfg);
        }
        bar.needs_render = true;
        self.suppressed_tray_hover_key = None;
        if self.tray_hover.as_ref().is_some_and(|h| !h.from_overflow) {
            self.update_tray_hover(None);
        }
        self.wake_vsync();

        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let in_thumb = self
            .thumbnails
            .as_ref()
            .map(|t| t.contains_or_near_screen_pt(pt, 14))
            .unwrap_or(false);
        self.hover_thumb_since = None;
        self.thumb_neighbor_dwell = None;
        if !in_thumb && self.thumbnails.as_ref().map(|t| t.visible).unwrap_or(false) {
            let now = Instant::now();
            let in_corridor = self
                .thumbnails
                .as_ref()
                .and_then(|t| t.screen_rect())
                .zip(self.thumb_aim_anchor)
                .is_some_and(|(rc, anchor)| {
                    self.thumb_aim_until.is_some_and(|u| now <= u)
                        && point_in_thumb_aim_corridor(self.cfg.bar_edge, pt, anchor, rc, 14)
                });
            let grace_ms = if in_corridor { 300 } else { 100 };
            self.thumb_grace_until = Some(now + Duration::from_millis(grace_ms));
        }
        self.sync_interact_timer();
    }

    pub(super) fn handle_capture_changed(&mut self, hwnd: HWND) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            self.fg_before_bar_click = None;
            return;
        };
        let bar = &mut self.bars[idx];
        let restore_app_order = bar.drag_active;
        if bar.drag_active || bar.tray_drag_active {
            self.fg_before_bar_click = None;
        }
        bar.pressed_slot = None;
        bar.pressed_control = None;
        bar.thumb_open_on_lbutton_down = None;
        if bar.drag_from.is_some() || bar.tray_drag_id.is_some() || bar.drag_active || bar.tray_drag_active {
            bar.drag_from = None;
            bar.drag_start_pt = None;
            bar.drag_active = false;
            bar.drag_lift.snap(0.0);
            bar.tray_drag_id = None;
            bar.tray_drag_key = None;
            bar.tray_drag_start = None;
            bar.tray_drag_active = false;
            bar.tray_drag_swapped = false;
            bar.tray_drag_over_overflow = false;
            bar.tray_drag_in_overflow_popup = false;
            bar.tray_drag_lift.snap(0.0);
            bar.last_drag_poll_pt = None;
            bar.pre_drag_btn_up_since = None;
            bar.needs_render = true;
            if let Some(pop) = &mut self.tray_overflow {
                pop.finish_incoming_drag(false);
            }
            if restore_app_order {
                self.refresh_entries();
            }
            self.wake_vsync();
        }
    }

    pub(super) fn handle_lbutton_dblclk(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let hit_tray = {
            let bar = &self.bars[idx];
            let lx = x_px as f32 / bar.scale;
            let ly = y_px as f32 / bar.scale;
            bar.tray_rects
                .iter()
                .find(|(r, _)| r.contains(lx, ly))
                .and_then(|(r, ti)| self.tray_promoted.get(*ti).map(|ic| (r, ic)))
                .map(|(r, ic)| {
                    let icon_rc = RECT {
                        left: bar.ov_x + (r.x * bar.scale).round() as i32,
                        top: bar.ov_y + (r.y * bar.scale).round() as i32,
                        right: bar.ov_x + ((r.x + r.w) * bar.scale).round() as i32,
                        bottom: bar.ov_y + ((r.y + r.h) * bar.scale).round() as i32,
                    };
                    let forward_pt = POINT {
                        x: (icon_rc.left + icon_rc.right) / 2,
                        y: (icon_rc.top + icon_rc.bottom) / 2,
                    };
                    (ic.clone(), icon_rc, forward_pt)
                })
        };
        if let Some((ic, icon_rc, forward_pt)) = hit_tray {
            self.acknowledge_tray_icon(&ic.key, ic.owner_pid);
            self.suppressed_tray_hover_key = Some(ic.key.clone());
            self.clear_tray_hover_immediately();
            self.last_tray_click = None;
            {
                let bar = &mut self.bars[idx];
                bar.tray_drag_id = None;
                bar.tray_drag_key = None;
                bar.tray_drag_start = None;
                bar.tray_drag_active = false;
                bar.tray_drag_swapped = false;
                bar.tray_drag_over_overflow = false;
                bar.tray_drag_in_overflow_popup = false;
                bar.tray_drag_lift.snap(0.0);
                bar.suppress_lbutton_up_until = Some(Instant::now() + Duration::from_millis(300));
                bar.hovered_control = None;
            }
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(proxy) = &self.tray_proxy {
                proxy.update_icon_rect(&ic, icon_rc);
                proxy.forward_mouse(&ic, WM_LBUTTONDBLCLK, forward_pt);
            }
            self.close_all_open_flyouts();
            self.render_bar(idx);
            return;
        }
        self.handle_lbutton_down(hwnd, x_px, y_px);
    }

    pub(super) fn handle_lbutton_down(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let prev_thumb = if self.thumbnails.as_ref().is_some_and(|t| t.visible) {
            self.thumb_source_bar.zip(self.thumb_source_key.clone())
        } else {
            None
        };
        self.hide_thumbnails_immediately();
        if self.open_flyouts.ctx {
            self.pending_cmds.push(BarCommand::CloseAllFlyouts);
        }
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        self.bars[idx].thumb_open_on_lbutton_down = None;
        let (lx, ly, scr_pt) = {
            let bar = &self.bars[idx];
            let lx = x_px as f32 / bar.scale;
            let ly = y_px as f32 / bar.scale;
            let scr_pt = POINT {
                x: bar.ov_x + x_px,
                y: bar.ov_y + y_px,
            };
            (lx, ly, scr_pt)
        };
        let region = self.classify_click_activation_region(&self.bars[idx], lx, ly);
        let on_tray_overflow_btn = self.bars[idx].tray_overflow_rect.w > 0.0
            && self.bars[idx].tray_overflow_rect.contains(lx, ly);
        if region == BarClickActivationRegion::Blank
            || region == BarClickActivationRegion::FlyoutButton
            || (self.bars[idx].fullscreen_summoned_for.is_some()
                && !matches!(
                    region,
                    BarClickActivationRegion::ShowDesktop
                        | BarClickActivationRegion::AppSlot
                        | BarClickActivationRegion::TrayIcon
                ))
        {
            self.extend_fullscreen_transition_grace(Duration::from_millis(350));
            if !self.is_bar_chrome_hwnd(unsafe { GetForegroundWindow() }) {
                if on_tray_overflow_btn {
                    unsafe {
                        let _ = SetForegroundWindow(hwnd);
                    }
                    self.ensure_host_overlay_below_anchor();
                } else {
                    let _ = self.activate_bar_overlay(hwnd);
                }
            }
        }
        let hit_tray_item = self.bars[idx]
            .tray_rects
            .iter()
            .find(|(r, _)| r.contains(lx, ly))
            .and_then(|(_, ti)| self.tray_promoted.get(*ti))
            .map(|ic| (ic.stable_id.clone(), ic.key.clone()));
        if let Some((sid, key)) = hit_tray_item {
            self.clear_tray_hover_immediately();
            let bar = &mut self.bars[idx];
            bar.tray_drag_id = Some(sid);
            bar.tray_drag_key = Some(key);
            bar.tray_drag_start = Some(scr_pt);
            bar.tray_drag_active = false;
            bar.tray_drag_swapped = false;
            bar.tray_drag_lx = lx;
            bar.tray_drag_ly = ly;
            bar.tray_drag_over_overflow = false;
            bar.tray_drag_in_overflow_popup = false;
            bar.tray_drag_lift.snap(0.0);
            bar.last_drag_poll_pt = Some(scr_pt);
            bar.pre_drag_btn_up_since = None;
            bar.suppress_lbutton_up_until = None;
            unsafe {
                SetCapture(hwnd);
            }
            self.sync_interact_timer();
            self.wake_vsync();
            return;
        }
        if let Some(ctrl) = self.bars[idx].control_at(lx, ly) {
            if !matches!(ctrl, BarControlKind::TrayItem(_)) {
                let bar = &mut self.bars[idx];
                bar.pressed_control = Some(ctrl);
                bar.needs_render = true;
                self.wake_vsync();
                return;
            }
        }
        let bar = &mut self.bars[idx];
        for (i, slot) in bar.slots.iter().enumerate() {
            if lx >= slot.hit_rect.left as f32
                && lx <= slot.hit_rect.right as f32
                && ly >= slot.hit_rect.top as f32
                && ly <= slot.hit_rect.bottom as f32
            {
                bar.pressed_slot = Some(i);
                let entry_key = bar.entries.get(i).map(|e| e.key.clone());
                bar.thumb_click_suppressed = entry_key.clone();
                bar.thumb_open_on_lbutton_down = match (&prev_thumb, &entry_key) {
                    (Some((tb, tk)), Some(ek)) if *tb == idx && tk == ek => Some(ek.clone()),
                    _ => None,
                };
                bar.drag_from = Some(i);
                bar.drag_start_pt = Some(scr_pt);
                bar.drag_active = false;
                let init_pos = if self.cfg.bar_edge.is_vertical() {
                    bar.drag_grab_offset_x = ly - slot.center_y;
                    slot.center_y
                } else {
                    bar.drag_grab_offset_x = lx - slot.center_x;
                    slot.center_x
                };
                bar.drag_cursor_lx = init_pos;
                bar.drag_lift.snap(0.0);
                bar.drag_visual_x.snap(init_pos);
                bar.last_drag_poll_pt = Some(scr_pt);
                bar.pre_drag_btn_up_since = None;
                bar.suppress_lbutton_up_until = None;
                bar.needs_render = true;
                unsafe {
                    SetCapture(hwnd);
                }
                self.sync_interact_timer();
                self.wake_vsync();
                return;
            }
        }
    }

    pub(super) fn handle_lbutton_up(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let click_prev_fg = self.fg_before_bar_click.take();
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let (
            lx,
            ly,
            _screen_pt,
            anchor_y,
            app_drag_from,
            app_drag_start_idx,
            app_drag_active,
            app_drag_vx,
            tray_drag_id,
            tray_drag_key,
            tray_start,
            tray_active,
            tray_swapped,
            tray_over_overflow,
            tray_in_popup,
            tray_drag_lx,
            thumb_open_on_down,
        ) = {
            let b = &mut self.bars[idx];
            let af = b.drag_from.take();
            let app_start = b.pressed_slot.take();
            let thumb_open_on_down = b.thumb_open_on_lbutton_down.take();
            if b.pressed_control.take().is_some() {
                b.needs_render = true;
            }
            let aa = b.drag_active;
            let avx = b.drag_visual_x.value;
            b.drag_start_pt = None;
            b.drag_active = false;
            b.drag_lift.snap(0.0);

            let tid = b.tray_drag_id.take();
            let tkey = b.tray_drag_key.take();
            let ts = b.tray_drag_start.take();
            let ta = b.tray_drag_active;
            let tsw = b.tray_drag_swapped;
            let too = b.tray_drag_over_overflow;
            let tipop = b.tray_drag_in_overflow_popup;
            let tlx = b.tray_drag_lx;
            b.tray_drag_active = false;
            b.tray_drag_swapped = false;
            b.tray_drag_over_overflow = false;
            b.tray_drag_in_overflow_popup = false;
            b.tray_drag_lift.snap(0.0);

            let lx = x_px as f32 / b.scale;
            let ly = y_px as f32 / b.scale;
            let ay = match self.cfg.bar_edge {
                BarEdge::Top => b.bar_y + b.bar_h,
                BarEdge::Bottom => b.bar_y,
                BarEdge::Left | BarEdge::Right => b.ov_y + y_px,
            };
            let pt = POINT {
                x: b.ov_x + x_px,
                y: b.ov_y + y_px,
            };
            (lx, ly, pt, ay, af, app_start, aa, avx, tid, tkey, ts, ta, tsw, too, tipop, tlx, thumb_open_on_down)
        };

        if app_drag_from.is_some() || tray_drag_id.is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }

        let clicked_tray_key = tray_drag_key.clone();

        // Finish tray drag-out demote onto ^ chevron / into overflow popup grid, or spring settle in place
        if let (Some(drag_id), Some(drag_key), Some(ts)) = (tray_drag_id, tray_drag_key, tray_start) {
            let popup_active = self
                .tray_overflow
                .as_ref()
                .is_some_and(|p| p.is_active_incoming_drag_for(&drag_key));
            let still_valid = ((tray_in_popup || tray_over_overflow) && popup_active)
                || self.bars[idx]
                    .tray_rects
                    .iter()
                    .any(|(_, ti)| self.tray_promoted.get(*ti).is_some_and(|ic| ic.key == drag_key));
            if !still_valid {
                if let Some(pop) = &mut self.tray_overflow {
                    pop.finish_incoming_drag(false);
                }
                self.bars[idx].needs_render = true;
                self.wake_vsync();
                return;
            }
            let (_, over_chev_or_up) = {
                let bar = &self.bars[idx];
                let _ = ts;
                let log_h = bar.ov_h as f32 / bar.scale;
                let bar_h_log = bar.bar_h as f32 / bar.scale;
                let bar_top_log = if self.cfg.bar_edge == BarEdge::Top {
                    0.0
                } else {
                    log_h - bar_h_log
                };
                let (pulled_off, over_chev_direct) = if self.cfg.bar_edge.is_vertical() {
                    let bar_left_log = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
                    let bar_w_log = bar.bar_w as f32 / bar.scale;
                    let pulled = match self.cfg.bar_edge {
                        BarEdge::Left => lx > bar_left_log + bar_w_log + 14.0,
                        BarEdge::Right => lx < bar_left_log - 14.0,
                        _ => false,
                    };
                    let over_c = ly <= bar.tray_overflow_rect.y + bar.tray_overflow_rect.h + 2.0;
                    (pulled, over_c)
                } else {
                    let pulled = match self.cfg.bar_edge {
                        BarEdge::Bottom => ly < bar_top_log - 14.0,
                        BarEdge::Top => ly > bar_top_log + bar_h_log + 14.0,
                        _ => false,
                    };
                    let over_c = lx <= bar.tray_overflow_rect.x + bar.tray_overflow_rect.w + 2.0;
                    (pulled, over_c)
                };
                let over_overflow = ((tray_in_popup || tray_over_overflow) && popup_active)
                    || over_chev_direct
                    || pulled_off;
                (0.0f32, over_overflow)
            };
            if tray_active && over_chev_or_up {
                let overflow_order = self
                    .tray_overflow
                    .as_mut()
                    .and_then(|pop| pop.finish_incoming_drag(true));
                if let Some(over_items) = overflow_order {
                    let tray_order = assemble_deduped_tray_order(
                        &self.tray_promoted,
                        &over_items,
                        Some(drag_key.as_str()),
                    );
                    self.pending_cmds.push(BarCommand::DemoteTrayIconWithOrder {
                        id: drag_id,
                        tray_order,
                    });
                } else {
                    self.pending_cmds.push(BarCommand::DemoteTrayIcon(drag_id));
                }
                self.bars[idx].needs_render = true;
                self.wake_vsync();
                return;
            }
            if let Some(pop) = &mut self.tray_overflow {
                pop.finish_incoming_drag(false);
            }
            if tray_active {
                let bar = &mut self.bars[idx];
                if let Some(ti) = bar.tray_rects.iter().position(|(_, ti)| self.tray_promoted.get(*ti).is_some_and(|ic| ic.key == drag_key)) {
                    if let Some(&(tr, p_idx)) = bar.tray_rects.get(ti) {
                        if let Some(sp) = bar.tray_x_offsets.get_mut(p_idx) {
                            let slot_cx = tr.x + tr.w * 0.5;
                            sp.value += tray_drag_lx - slot_cx;
                            sp.target = 0.0;
                        }
                    }
                }
                bar.needs_render = true;
                self.wake_vsync();
                return;
            }
            if tray_swapped {
                self.bars[idx].needs_render = true;
                self.wake_vsync();
                return;
            }
        }

        if app_drag_active {
            if let Some(fi) = app_drag_from {
                let bar = &mut self.bars[idx];
                if !self.cfg.bar_edge.is_vertical() {
                    if let Some(slot) = bar.slots.get(fi) {
                        let delta = app_drag_vx - slot.center_x;
                        bar.anim.nudge_x(fi, delta);
                    }
                }
                bar.needs_render = true;
                if let Some(start) = app_drag_start_idx.filter(|&start| start != fi) {
                    let after_anchor = start < fi;
                    let left = fi.checked_sub(1).and_then(|i| bar.entries.get(i));
                    let right = bar.entries.get(fi + 1);
                    let (anchor, fallback) = if after_anchor { (left, right) } else { (right, left) };
                    if let (Some(entry), Some(anchor)) = (bar.entries.get(fi), anchor) {
                        let movement = crate::config::AppOrderMove {
                            key: entry.key.clone(),
                            anchor: anchor.key.clone(),
                            fallback_anchor: fallback.map(|entry| entry.key.clone()),
                            after_anchor,
                        };
                        self.cfg.app_order_moves.push(movement.clone());
                        self.pending_cmds.push(BarCommand::AppOrderChanged(movement));
                    }
                }
                self.refresh_entries();
                self.wake_vsync();
            }
            return;
        }

        let target = self.bars[idx].pointer_target(
            lx, ly, clicked_tray_key.as_deref(), app_drag_start_idx, &self.tray_promoted,
        );
        self.activate_target(idx, target, anchor_y, click_prev_fg, thumb_open_on_down);
    }

    pub(super) fn activate_target(
        &mut self,
        idx: usize,
        target: Option<controls::Target>,
        anchor_y: i32,
        click_prev_fg: Option<(isize, Instant)>,
        thumb_open_on_down: Option<String>,
    ) {
        let bar = &self.bars[idx];
        let hwnd = bar.overlay_hwnd;
        let control = match target { Some(controls::Target::Control(kind)) => Some(kind), _ => None };
        if control == Some(BarControlKind::Start) {
            if self.cfg.custom_start_menu {
                let pt = if self.cfg.bar_edge.is_vertical() {
                    let vx = if self.cfg.bar_edge == BarEdge::Left {
                        bar.bar_x + bar.bar_w
                    } else {
                        bar.bar_x
                    };
                    POINT {
                        x: vx,
                        y: bar.ov_y + ((bar.start_rect.y + bar.start_rect.h * 0.5) * bar.scale) as i32,
                    }
                } else {
                    POINT {
                        x: bar.ov_x + ((bar.start_rect.x + bar.start_rect.w * 0.5) * bar.scale) as i32,
                        y: anchor_y,
                    }
                };
                self.pending_cmds.push(BarCommand::ToggleStart(pt));
            } else {
                self.close_all_open_flyouts();
                trigger_native_start_menu();
            }
            return;
        }
        if control == Some(BarControlKind::Search) {
            if self.cfg.custom_search {
                let pt = if self.cfg.bar_edge.is_vertical() {
                    let vx = if self.cfg.bar_edge == BarEdge::Left {
                        bar.bar_x + bar.bar_w
                    } else {
                        bar.bar_x
                    };
                    POINT {
                        x: vx,
                        y: bar.ov_y + ((bar.search_rect.y + bar.search_rect.h * 0.5) * bar.scale) as i32,
                    }
                } else {
                    let sx = bar.ov_x + ((bar.search_rect.x + bar.search_rect.w * 0.5) * bar.scale) as i32;
                    POINT { x: sx, y: anchor_y }
                };
                self.pending_cmds.push(BarCommand::ToggleSearch(pt));
            } else {
                self.close_all_open_flyouts();
                crate::native::trigger_native_search();
            }
            return;
        }
        if control == Some(BarControlKind::TaskView) {
            let mon = bar.mon.clone();
            self.close_all_open_flyouts();
            self.pending_cmds.push(BarCommand::OpenTaskView(mon));
            return;
        }
        if control == Some(BarControlKind::SysMonitor) {
            self.close_all_open_flyouts();
            self.pending_cmds.push(BarCommand::OpenTaskManager);
            return;
        }
        if control == Some(BarControlKind::ImeMode) {
            let icon_rc = RECT {
                left: bar.ov_x + (bar.ime_mode_rect.x * bar.scale).round() as i32,
                top: bar.ov_y + (bar.ime_mode_rect.y * bar.scale).round() as i32,
                right: bar.ov_x + ((bar.ime_mode_rect.x + bar.ime_mode_rect.w) * bar.scale).round() as i32,
                bottom: bar.ov_y + ((bar.ime_mode_rect.y + bar.ime_mode_rect.h) * bar.scale).round() as i32,
            };
            let pt = POINT {
                x: (icon_rc.left + icon_rc.right) / 2,
                y: (icon_rc.top + icon_rc.bottom) / 2,
            };
            let prev_external = self.last_external_fg_hwnd();
            let extra_tid = prev_external
                .map(|h| unsafe {
                    let top_tid = GetWindowThreadProcessId(h, None);
                    if top_tid != 0 {
                        let mut gti = windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO {
                            cbSize: std::mem::size_of::<
                                windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO,
                            >() as u32,
                            ..Default::default()
                        };
                        if windows::Win32::UI::WindowsAndMessaging::GetGUIThreadInfo(
                            top_tid,
                            &mut gti,
                        )
                        .is_ok()
                        {
                            let fh = if !gti.hwndFocus.0.is_null() {
                                gti.hwndFocus
                            } else {
                                gti.hwndActive
                            };
                            if !fh.0.is_null() {
                                let ftid = GetWindowThreadProcessId(fh, None);
                                if ftid != 0 {
                                    return ftid;
                                }
                            }
                        }
                    }
                    top_tid
                })
                .unwrap_or(0);
            self.close_all_open_flyouts();
            let cur_fg = unsafe { GetForegroundWindow() };
            if self.is_bar_chrome_hwnd(cur_fg) {
                if let Some(ext) = prev_external {
                    if unsafe { IsWindow(ext).as_bool() && IsWindowVisible(ext).as_bool() } {
                        unsafe {
                            let _ = SetForegroundWindow(ext);
                        }
                    }
                }
            }
            request_ime_toggle_async(icon_rc, pt, prev_external, extra_tid);
            let cursor_still_inside = {
                let mut cur = POINT::default();
                if unsafe { GetCursorPos(&mut cur).is_ok() } {
                    let bar = &self.bars[idx];
                    let clx = (cur.x - bar.ov_x) as f32 / bar.scale.max(1.0);
                    let cly = (cur.y - bar.ov_y) as f32 / bar.scale.max(1.0);
                    bar.ime_mode_rect.w > 0.0 && bar.ime_mode_rect.contains(clx, cly)
                } else {
                    true
                }
            };
            self.bars[idx].hovered_control = hovered_control_after_ime_mode_click(
                cursor_still_inside,
                self.ime_status.has_mode_button,
            );
            self.render_all();
            return;
        }
        if control == Some(BarControlKind::ImeBrand) {
            let is_top = self.cfg.bar_edge == BarEdge::Top;
            let pt = match self.cfg.bar_edge {
                BarEdge::Top => POINT {
                    x: bar.ov_x + (bar.ime_brand_rect.x * bar.scale).round() as i32,
                    y: bar.bar_y + bar.bar_h + 4,
                },
                BarEdge::Bottom => POINT {
                    x: bar.ov_x + (bar.ime_brand_rect.x * bar.scale).round() as i32,
                    y: bar.bar_y - 4,
                },
                BarEdge::Left => POINT {
                    x: bar.bar_x + bar.bar_w + 4,
                    y: bar.ov_y + (bar.ime_brand_rect.y * bar.scale).round() as i32,
                },
                BarEdge::Right => POINT {
                    x: bar.bar_x - 4,
                    y: bar.ov_y + (bar.ime_brand_rect.y * bar.scale).round() as i32,
                },
            };
            self.close_all_open_flyouts();
            let req_opt = self.build_ime_menu_request(pt, !is_top);
            self.bars[idx].hovered_control = None;
            if req_opt.is_some() {
                self.bars[idx].ctx_locked_control = Some(BarControlKind::ImeBrand);
                self.bars[idx].ctx_locked_since = Some(Instant::now());
            } else {
                self.bars[idx].ctx_locked_control = None;
                self.bars[idx].ctx_locked_since = None;
            }
            self.render_bar(idx);
            if let Some(req) = req_opt {
                self.pending_cmds.push(BarCommand::ShowContextMenu(req));
            } else {
                cycle_input_method_win_space();
                request_ime_refresh_async(self.last_external_fg_hwnd());
            }
            return;
        }
        let edge_pt_side = || {
            let x = match self.cfg.bar_edge {
                BarEdge::Left => bar.bar_x + bar.bar_w,
                BarEdge::Right => bar.bar_x,
                BarEdge::Top | BarEdge::Bottom => bar.mon.bounds.right,
            };
            let y = if self.cfg.bar_edge.is_vertical() {
                bar.bar_y + bar.bar_h
            } else {
                anchor_y
            };
            POINT { x, y }
        };
        if control == Some(BarControlKind::QuickSettings) {
            self.pending_cmds.push(BarCommand::ToggleQuickSettings(edge_pt_side()));
            return;
        }
        if control == Some(BarControlKind::Clock) {
            self.pending_cmds.push(BarCommand::ToggleCalendar(edge_pt_side()));
            return;
        }
        if control == Some(BarControlKind::Notifications) {
            self.pending_cmds.push(BarCommand::ToggleNotifications(edge_pt_side()));
            return;
        }
        if control == Some(BarControlKind::ShowDesktop) {
            self.close_all_open_flyouts();
            trigger_show_desktop();
            return;
        }
        if control == Some(BarControlKind::AppOverflow) {
            let (anchor_x, app_anchor_y) = if self.cfg.bar_edge.is_vertical() {
                (
                    if self.cfg.bar_edge == BarEdge::Left { bar.bar_x + bar.bar_w } else { bar.bar_x },
                    bar.ov_y + ((bar.app_overflow_rect.y + bar.app_overflow_rect.h * 0.5) * bar.scale) as i32,
                )
            } else {
                (
                    bar.ov_x + ((bar.app_overflow_rect.x + bar.app_overflow_rect.w * 0.5) * bar.scale) as i32,
                    anchor_y,
                )
            };
            let mon = bar.mon.clone();
            let vc = bar.visible_app_count.min(bar.entries.len());
            let over_entries = bar.entries[vc..].to_vec();
            self.bars[idx].hovered_control = None;
            self.bars[idx].hovered_slot = None;
            self.bars[idx].cursor_local = None;
            self.bars[idx].mouse_leave_tracked = false;
            self.bars[idx].thumb_click_suppressed = None;
            self.clear_tray_hover_immediately();
            if let Some(pop) = &mut self.tray_overflow {
                pop.hide();
            }
            self.app_overflow_prev_fg = click_prev_fg.or(self.last_external_fg);
            let apop_toggle_hide = self
                .app_overflow
                .as_ref()
                .is_some_and(|apop| apop.visible && apop.owner_bar_idx == Some(idx));
            if apop_toggle_hide
                && (self.bars[idx].fullscreen_summoned_for.is_some()
                    || self
                        .app_overflow
                        .as_ref()
                        .is_some_and(|apop| unsafe { GetForegroundWindow() } == apop.hwnd))
            {
                let ov = self.bars[idx].overlay_hwnd;
                let _ = self.activate_bar_overlay(ov);
            }
            if let Some(apop) = &mut self.app_overflow {
                apop.bind_ptr();
                if apop.visible && apop.owner_bar_idx == Some(idx) {
                    apop.hide();
                } else if apop.was_just_deactivated(Duration::from_millis(350)) {
                    apop.clear_deactivated();
                } else {
                    self.pending_cmds.push(BarCommand::CloseOtherFlyouts);
                    apop.escape_focus_hwnd = if self.bars[idx].fullscreen_summoned_for.is_some() {
                        self.bars[idx].overlay_hwnd
                    } else {
                        HWND::default()
                    };
                    apop.render_and_show(idx, &over_entries, anchor_x, app_anchor_y, &mon, &self.cfg);
                }
            }
            self.render_all();
            return;
        }
        if control == Some(BarControlKind::TrayOverflow) {
            let (anchor_x, tray_anchor_y) = if self.cfg.bar_edge.is_vertical() {
                (
                    if self.cfg.bar_edge == BarEdge::Left { bar.bar_x + bar.bar_w } else { bar.bar_x },
                    bar.ov_y + ((bar.tray_overflow_rect.y + bar.tray_overflow_rect.h * 0.5) * bar.scale) as i32,
                )
            } else {
                (
                    bar.ov_x + ((bar.tray_overflow_rect.x + bar.tray_overflow_rect.w * 0.5) * bar.scale) as i32,
                    anchor_y,
                )
            };
            let mon = bar.mon.clone();
            let over = self.overflow_list_for_bar(idx);
            self.bars[idx].hovered_control = None;
            self.bars[idx].hovered_slot = None;
            self.bars[idx].cursor_local = None;
            self.bars[idx].mouse_leave_tracked = false;
            self.bars[idx].thumb_click_suppressed = None;
            self.clear_tray_hover_immediately();
            if let Some(apop) = &mut self.app_overflow {
                apop.hide();
            }
            let pop_toggle_hide = self.tray_overflow.as_ref().is_some_and(|pop| pop.visible);
            if pop_toggle_hide
                && (self.bars[idx].fullscreen_summoned_for.is_some()
                    || self
                        .tray_overflow
                        .as_ref()
                        .is_some_and(|pop| unsafe { GetForegroundWindow() } == pop.hwnd))
            {
                let ov = self.bars[idx].overlay_hwnd;
                let _ = self.activate_bar_overlay(ov);
            }
            if let Some(pop) = &mut self.tray_overflow {
                pop.bind_ptr();
                if pop.visible {
                    pop.hide();
                } else if pop.was_just_deactivated(Duration::from_millis(350)) {
                    pop.clear_deactivated();
                } else {
                    self.pending_cmds.push(BarCommand::CloseOtherFlyouts);
                    pop.owner_bar_idx = Some(idx);
                    pop.escape_focus_hwnd = if self.bars[idx].fullscreen_summoned_for.is_some() {
                        self.bars[idx].overlay_hwnd
                    } else {
                        HWND::default()
                    };
                    pop.render_and_show(&over, anchor_x, tray_anchor_y, &mon, &self.cfg);
                }
            }
            if let Some(bar) = self.bars.get_mut(idx) {
                bar.needs_render = true;
            }
            self.wake_vsync();
            return;
        }

        if let Some(BarControlKind::TrayItem(i)) = control {
            let Some((r, ti)) = bar.tray_rects.get(i) else { return };
            let Some(ic) = self.tray_promoted.get(*ti) else { return };
            let icon_rc = RECT {
                left: bar.ov_x + (r.x * bar.scale).round() as i32,
                top: bar.ov_y + (r.y * bar.scale).round() as i32,
                right: bar.ov_x + ((r.x + r.w) * bar.scale).round() as i32,
                bottom: bar.ov_y + ((r.y + r.h) * bar.scale).round() as i32,
            };
            let forward_pt = POINT {
                x: (icon_rc.left + icon_rc.right) / 2,
                y: (icon_rc.top + icon_rc.bottom) / 2,
            };
            let ic = ic.clone();
            self.acknowledge_tray_icon(&ic.key, ic.owner_pid);
            self.suppressed_tray_hover_key = Some(ic.key.clone());
            self.clear_tray_hover_immediately();
            let now = Instant::now();
            let sys_dbl = unsafe {
                windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime()
            }
            .clamp(250, 1000) as u64;
            let is_dbl = self
                .last_tray_click
                .as_ref()
                .is_some_and(|(k, at)| k == &ic.key && now.duration_since(*at) <= Duration::from_millis(sys_dbl));
            let forward_msg = if is_dbl {
                self.last_tray_click = None;
                windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK
            } else {
                self.last_tray_click = Some((ic.key.clone(), now));
                WM_LBUTTONUP
            };
            if let Some(proxy) = &self.tray_proxy {
                proxy.update_icon_rect(&ic, icon_rc);
                proxy.forward_mouse(&ic, forward_msg, forward_pt);
            }
            self.close_all_open_flyouts();
            self.bars[idx].hovered_control = None;
            self.render_bar(idx);
            return;
        }

        if let Some(controls::Target::App(si)) = target {
            let entry = bar.entries[si].clone();
            let slot = &bar.slots[si];
            let icon_screen_rect = RECT {
                left: bar.ov_x + ((slot.center_x - slot.size * 0.5) * bar.scale) as i32,
                top: bar.ov_y + ((slot.center_y - slot.size * 0.5) * bar.scale) as i32,
                right: bar.ov_x + ((slot.center_x + slot.size * 0.5) * bar.scale) as i32,
                bottom: bar.ov_y + ((slot.center_y + slot.size * 0.5) * bar.scale) as i32,
            };
            let should_bounce = entry.windows.is_empty() && self.cfg.launch_bounce && self.cfg.animations_enabled;
            self.close_all_open_flyouts();
            if let Some(th) = &mut self.thumbnails {
                th.hide();
            }
            if entry.windows.is_empty() && should_bounce {
                self.bars[idx].anim.trigger_bounce(si);
                self.wake_vsync();
            }
            let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
            let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
            let run_as_admin = shift && ctrl;
            let thumb_was_open = thumb_open_on_down.as_deref() == Some(entry.key.as_str());
            if !self.open_flyouts.any_open() {
                self.activate_taskbar_entry(
                    &entry,
                    icon_screen_rect,
                    shift,
                    ctrl,
                    run_as_admin,
                    click_prev_fg,
                    Some((idx, si)),
                    thumb_was_open,
                );
            } else {
                // The controller closes its flyouts before the activation samples foreground.
                self.pending_cmds.push(BarCommand::ActivateTaskbarEntry {
                    entry: Box::new(entry),
                    icon_screen_rect,
                    shift,
                    ctrl,
                    run_as_admin,
                    previous: click_prev_fg,
                    bar_slot: Some((idx, si)),
                    thumb_was_open,
                });
            }
            return;
        }
        let _ = self.activate_bar_overlay(hwnd);
        self.close_all_open_flyouts();
    }

    pub(super) fn handle_entry_middle_click(&mut self, entry: &TaskbarEntry) {
        if self.cfg.taskbar_middle_click != MiddleClickAction::None {
            self.finish_window_transition();
            self.acknowledge_taskbar_entry(entry);
        }
        match self.cfg.taskbar_middle_click {
            MiddleClickAction::LaunchNew => {
                self.note_user_launched_entry(entry);
                launch_new_instance(entry);
            }
            MiddleClickAction::CloseWindow => {
                if let Some(hwnd_raw) = entry
                    .windows
                    .iter()
                    .find(|w| w.is_active)
                    .map(|w| w.hwnd)
                    .or_else(|| self.pick_mru_entry_window(entry))
                {
                    crate::taskbar::close_hwnd(hwnd_raw);
                }
            }
            MiddleClickAction::MinimizeOrRestore => {
                if !entry.windows.is_empty() {
                    let any_visible = entry
                        .windows
                        .iter()
                        .any(|w| !unsafe { IsIconic(HWND(w.hwnd as *mut _)).as_bool() });
                    if any_visible {
                        for w in &entry.windows {
                            let th = HWND(w.hwnd as *mut _);
                            if !unsafe { IsIconic(th).as_bool() } {
                                let _ = crate::native::force_minimize_window_async(th, false);
                            }
                        }
                    } else {
                        let target_hwnd = self
                            .pick_mru_entry_window(entry)
                            .unwrap_or(entry.windows[0].hwnd);
                        self.activate_from_taskbar_without_overlay(
                            HWND(target_hwnd as *mut _),
                        );
                    }
                }
            }
            MiddleClickAction::None => {}
        }
    }

    pub(super) fn activate_from_taskbar_without_overlay(&mut self, target: HWND) {
        self.fullscreen_transition_grace_until = None;
        for b in &mut self.bars {
            b.fullscreen_summoned_for = None;
        }
        self.last_explicit_activate = Some((target.0 as isize, Instant::now()));
        self.bump_window_mru(target.0 as isize);
        self.multi_window_cycle_state = None;
        let foreground = self.external_foreground();
        let native = self.cfg.animations_enabled
            && (self.cfg.window_anim_style == crate::config::WindowAnimStyle::Native
                || uses_native_window_transition(target, self.bars.iter().map(|b| &b.mon)));
        let was_iconic = unsafe { IsIconic(target).as_bool() };
        let pre_fs_indices = self.prepare_bar_for_fullscreen_entry(target, foreground);
        if let Some(animator) = &mut self.win_anim {
            animator.activate_without_overlay(target, native);
        } else {
            force_activate_window(target);
        }
        if !pre_fs_indices.is_empty() {
            self.finalize_bar_after_fullscreen_entry(&pre_fs_indices, target, was_iconic);
        }
        self.schedule_window_toggle_verify(PendingToggleVerify {
            hwnd: target.0 as isize,
            expect_minimize: false,
            prev_fg: foreground.0 as isize,
            retry_stage: 0,
            native_restore: native,
        });
    }

    pub(super) fn hit_test_bar_tray_icon(
        &self,
        bar: &BarViewState,
        x_px: i32,
        y_px: i32,
    ) -> Option<(TrayIconEntry, RECT, POINT)> {
        let sc = bar.scale.max(1.0);
        let lx = x_px as f32 / sc;
        let ly = y_px as f32 / sc;
        bar.tray_rects
            .iter()
            .find(|(r, _)| r.contains(lx, ly))
            .and_then(|(r, ti)| self.tray_promoted.get(*ti).map(|ic| (*r, ic)))
            .map(|(r, ic)| {
                let icon_rc = Self::bar_tray_icon_screen_rect(bar, r);
                let forward_pt = POINT {
                    x: (icon_rc.left + icon_rc.right) / 2,
                    y: (icon_rc.top + icon_rc.bottom) / 2,
                };
                (ic.clone(), icon_rc, forward_pt)
            })
    }

    pub(super) fn handle_mbutton_down(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        self.bars[idx].suppress_mbutton_up_until = None;
        if self.hit_test_bar_tray_icon(&self.bars[idx], x_px, y_px).is_some() {
            self.clear_tray_hover_immediately();
        }
    }

    pub(super) fn handle_mbutton_dblclk(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        if let Some((ic, icon_rc, forward_pt)) =
            self.hit_test_bar_tray_icon(&self.bars[idx], x_px, y_px)
        {
            self.acknowledge_tray_icon(&ic.key, ic.owner_pid);
            self.suppressed_tray_hover_key = Some(ic.key.clone());
            self.clear_tray_hover_immediately();
            self.last_tray_mclick = None;
            self.bars[idx].suppress_mbutton_up_until =
                Some(Instant::now() + Duration::from_millis(300));
            if let Some(proxy) = &self.tray_proxy {
                proxy.update_icon_rect(&ic, icon_rc);
                proxy.forward_mouse(&ic, WM_MBUTTONDBLCLK, forward_pt);
            }
            self.close_all_open_flyouts();
            self.render_bar(idx);
        }
    }

    pub(super) fn handle_mbutton_up(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        if let Some((ic, icon_rc, forward_pt)) =
            self.hit_test_bar_tray_icon(&self.bars[idx], x_px, y_px)
        {
            self.acknowledge_tray_icon(&ic.key, ic.owner_pid);
            self.suppressed_tray_hover_key = Some(ic.key.clone());
            self.clear_tray_hover_immediately();
            let now = Instant::now();
            let sys_dbl = unsafe {
                windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime()
            }
            .clamp(250, 1000) as u64;
            let is_dbl = self
                .last_tray_mclick
                .as_ref()
                .is_some_and(|(k, at)| k == &ic.key && now.duration_since(*at) <= Duration::from_millis(sys_dbl));
            let forward_msg = if is_dbl {
                self.last_tray_mclick = None;
                WM_MBUTTONDBLCLK
            } else {
                self.last_tray_mclick = Some((ic.key.clone(), now));
                WM_MBUTTONUP
            };
            if let Some(proxy) = &self.tray_proxy {
                proxy.update_icon_rect(&ic, icon_rc);
                proxy.forward_mouse(&ic, forward_msg, forward_pt);
            }
            self.close_all_open_flyouts();
            self.render_bar(idx);
            return;
        }
        let (on_qs, entry_opt) = {
            let bar = &self.bars[idx];
            let lx = x_px as f32 / bar.scale;
            let ly = y_px as f32 / bar.scale;
            if bar.qs_capsule_rect.contains(lx, ly) {
                (true, None)
            } else {
                let entry = bar
                    .slots
                    .iter()
                    .position(|slot| {
                        lx >= slot.hit_rect.left as f32
                            && lx <= slot.hit_rect.right as f32
                            && ly >= slot.hit_rect.top as f32
                            && ly <= slot.hit_rect.bottom as f32
                    })
                    .map(|si| bar.entries[si].clone());
                (false, entry)
            }
        };
        if on_qs {
            if self.cfg.middle_click_qs_mute {
                self.pending_cmds.push(BarCommand::ToggleMute);
            }
            return;
        }
        if let Some(entry) = entry_opt {
            self.handle_entry_middle_click(&entry);
        }
    }

    pub(super) fn handle_rbutton_up(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        self.clear_tray_hover_immediately();
        self.hide_thumbnails_immediately();
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let is_top = self.cfg.bar_edge == BarEdge::Top;
        let lang = Lang::resolve(self.cfg.language);
        let s = strings(lang);

        let shift = unsafe {
            (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as u16 & 0x8000) != 0
        };
        let (lx, ly, hit_slot, clicked_ctx_control) = {
            let bar = &self.bars[idx];
            let lx = x_px as f32 / bar.scale;
            let ly = y_px as f32 / bar.scale;
            let hit_slot = bar.slots.iter().position(|slot| {
                lx >= slot.hit_rect.left as f32
                    && lx <= slot.hit_rect.right as f32
                    && ly >= slot.hit_rect.top as f32
                    && ly <= slot.hit_rect.bottom as f32
            });
            let clicked_ctx_control = if bar.sys_monitor_rect.w > 0.0 && bar.sys_monitor_rect.contains(lx, ly) {
                None
            } else if bar.ime_brand_rect.w > 0.0 && bar.ime_brand_rect.contains(lx, ly) {
                Some(BarControlKind::ImeBrand)
            } else if bar.ime_mode_rect.w > 0.0 && bar.ime_mode_rect.contains(lx, ly) {
                Some(BarControlKind::ImeMode)
            } else if let Some(ri) = bar.tray_rects.iter().enumerate().find_map(|(ri, (r, ti))| {
                (r.contains(lx, ly) && self.tray_promoted.get(*ti).is_some()).then_some(ri)
            }) {
                shift.then_some(BarControlKind::TrayItem(ri))
            } else if bar.tray_overflow_rect.w > 0.0 && bar.tray_overflow_rect.contains(lx, ly) {
                Some(BarControlKind::TrayOverflow)
            } else if hit_slot.is_some() {
                None
            } else if bar.start_rect.contains(lx, ly) {
                Some(BarControlKind::Start)
            } else if bar.qs_capsule_rect.w > 0.0 && bar.qs_capsule_rect.contains(lx, ly) {
                Some(BarControlKind::QuickSettings)
            } else if bar.clock_rect.contains(lx, ly) {
                Some(BarControlKind::Clock)
            } else if bar.notif_rect.w > 0.0 && bar.notif_rect.contains(lx, ly) {
                Some(BarControlKind::Notifications)
            } else {
                None
            };
            (lx, ly, hit_slot, clicked_ctx_control)
        };
        let keep_magnified = hit_slot.is_some_and(|si| {
            self.cfg.effective_magnification_enabled(self.bars[idx].mon.is_primary)
                && self.bars[idx]
                    .anim
                    .scales
                    .get(si)
                    .copied()
                    .unwrap_or(1.0)
                    > 1.01
        });
        for (bi, b) in self.bars.iter_mut().enumerate() {
            b.hovered_control = None;
            b.pressed_slot = None;
            b.ctx_locked_control = None;
            if bi == idx && keep_magnified {
                if let Some(si) = hit_slot {
                    let cx = b
                        .cursor_local
                        .map(|(x, _)| x)
                        .or_else(|| b.slots.get(si).map(|sl| sl.center_x))
                        .unwrap_or(lx);
                    b.cursor_local = Some((cx, ly));
                    b.hovered_slot = Some(si);
                    b.ctx_locked_cursor_x = Some(cx);
                    b.ctx_locked_slot_key = b.entries.get(si).map(|e| e.key.clone());
                    b.ctx_locked_since = Some(Instant::now());
                }
            } else if bi == idx && clicked_ctx_control.is_some() {
                b.cursor_local = None;
                b.mouse_leave_tracked = false;
                b.hovered_slot = None;
                b.ctx_locked_cursor_x = None;
                b.ctx_locked_slot_key = None;
                b.ctx_locked_control = clicked_ctx_control;
                b.ctx_locked_since = Some(Instant::now());
            } else {
                b.cursor_local = None;
                b.mouse_leave_tracked = false;
                b.hovered_slot = None;
                b.ctx_locked_cursor_x = None;
                b.ctx_locked_slot_key = None;
                b.ctx_locked_since = None;
            }
        }
        let (pt, menu_y, ime_mode_r, ime_brand_r, mon_rect) = {
            let bar = &mut self.bars[idx];
            bar.anim.sync_len_params(
                bar.entries.len(),
                self.cfg.dock_anim_preset,
                self.cfg.spring_response,
                self.cfg.spring_bounce,
            );
            let menu_y = if self.cfg.bar_edge.is_vertical() {
                bar.ov_y + y_px
            } else if let Some(si) = hit_slot.filter(|_| keep_magnified) {
                let locked_scale = bar
                    .anim
                    .scales
                    .get(si)
                    .copied()
                    .unwrap_or(1.0)
                    .max(self.cfg.max_zoom_scale);
                compute_magnified_app_menu_y(
                    bar.bar_y,
                    bar.bar_h,
                    self.cfg.bar_edge,
                    bar.eff_icon_size.max(self.cfg.icon_size),
                    locked_scale,
                    bar.scale,
                )
            } else if is_top {
                bar.bar_y + bar.bar_h + 8
            } else {
                bar.bar_y - 8
            };
            let pt = POINT {
                x: match self.cfg.bar_edge {
                    BarEdge::Left => bar.bar_x + bar.bar_w + 6,
                    BarEdge::Right => bar.bar_x - 6,
                    _ => bar.ov_x + x_px,
                },
                y: menu_y,
            };
            (
                pt,
                menu_y,
                bar.ime_mode_rect,
                bar.ime_brand_rect,
                bar.sys_monitor_rect,
            )
        };
        let is_vert = self.cfg.bar_edge.is_vertical();
        let bar_snap = &self.bars[idx];
        let vert_edge_x = if self.cfg.bar_edge == BarEdge::Left {
            bar_snap.bar_x + bar_snap.bar_w
        } else {
            bar_snap.bar_x
        };
        let vert_menu_x = if self.cfg.bar_edge == BarEdge::Left {
            bar_snap.bar_x + bar_snap.bar_w + 6
        } else {
            bar_snap.bar_x - 6
        };
        let menu_align_bottom = if is_vert {
            (bar_snap.ov_y + y_px) >= (bar_snap.mon.bounds.top + bar_snap.mon.bounds.bottom) / 2
        } else {
            !is_top
        };
        self.render_bar(idx);
        self.wake_vsync();

        if mon_rect.w > 0.0 && mon_rect.contains(lx, ly) {
            let bar = &self.bars[idx];
            let anchor = if is_vert {
                POINT {
                    x: vert_edge_x,
                    y: bar.ov_y + ((mon_rect.y + mon_rect.h * 0.5) * bar.scale).round() as i32,
                }
            } else {
                let anchor_x = bar.ov_x + ((mon_rect.x + mon_rect.w * 0.5) * bar.scale).round() as i32;
                let anchor_y = if is_top { bar.bar_y + bar.bar_h } else { bar.bar_y };
                POINT { x: anchor_x, y: anchor_y }
            };
            self.pending_cmds
                .push(BarCommand::ToggleMonitorPanel(anchor));
            return;
        }

        if (ime_mode_r.w > 0.0 && ime_mode_r.contains(lx, ly))
            || (ime_brand_r.w > 0.0 && ime_brand_r.contains(lx, ly))
        {
            let is_brand = ime_brand_r.w > 0.0 && ime_brand_r.contains(lx, ly);
            let target_r = if is_brand {
                ime_brand_r
            } else {
                ime_mode_r
            };
            let bar = &self.bars[idx];
            let icon_rc = RECT {
                left: bar.ov_x + (target_r.x * bar.scale).round() as i32,
                top: bar.ov_y + (target_r.y * bar.scale).round() as i32,
                right: bar.ov_x + ((target_r.x + target_r.w) * bar.scale).round() as i32,
                bottom: bar.ov_y + ((target_r.y + target_r.h) * bar.scale).round() as i32,
            };
            let anchor_pt = POINT {
                x: bar.ov_x + x_px,
                y: menu_y,
            };
            let click_pt = POINT {
                x: bar.ov_x + x_px,
                y: bar.ov_y + y_px,
            };
            let ext_fg = self.last_external_fg_hwnd();
            let extra_tid = ext_fg
                .map(|h| unsafe {
                    let top_tid = GetWindowThreadProcessId(h, None);
                    if top_tid != 0 {
                        let mut gti = windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO {
                            cbSize: std::mem::size_of::<
                                windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO,
                            >() as u32,
                            ..Default::default()
                        };
                        if windows::Win32::UI::WindowsAndMessaging::GetGUIThreadInfo(
                            top_tid,
                            &mut gti,
                        )
                        .is_ok()
                        {
                            let fh = if !gti.hwndFocus.0.is_null() {
                                gti.hwndFocus
                            } else {
                                gti.hwndActive
                            };
                            if !fh.0.is_null() {
                                let ftid = GetWindowThreadProcessId(fh, None);
                                if ftid != 0 {
                                    return ftid;
                                }
                            }
                        }
                    }
                    top_tid
                })
                .unwrap_or(0);
            self.pending_cmds.push(BarCommand::RunTsfRightClick(TsfRightClickRequest {
                hwnd,
                icon_rect: icon_rc,
                click_pt,
                anchor_pt,
                is_top,
                is_brand,
                last_external_fg_tid: extra_tid,
                restore_fg_hwnd: ext_fg,
            }));
            return;
        }

        let tray_hit = self.bars[idx].tray_rects.iter().find_map(|(r, ti)| {
            if r.contains(lx, ly) {
                self.tray_promoted.get(*ti).map(|ic| (*r, ic.clone()))
            } else {
                None
            }
        });
        if let Some((r, ic)) = tray_hit {
            let icon_rc = {
                let bar = &self.bars[idx];
                Self::bar_tray_icon_screen_rect(bar, r)
            };
            self.suppressed_tray_hover_key = Some(ic.key.clone());
            self.clear_tray_hover_immediately();
            if shift {
                let anchor = if is_vert {
                    POINT { x: vert_menu_x, y: icon_rc.top }
                } else {
                    POINT { x: icon_rc.left, y: menu_y }
                };
                self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                    anchor,
                    align_bottom: menu_align_bottom,
                    items: vec![ContextMenuEntry::Item {
                        label: s.tray_ctx_unpin.to_string(),
                        icon: MenuIcon::Glyph("\u{E77A}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::UnpinTrayIcon(ic.stable_id.clone()),
                    }],
                }));
            } else if let Some(proxy) = &self.tray_proxy {
                let bar = &self.bars[idx];
                let forward_pt = POINT {
                    x: bar.ov_x + x_px,
                    y: bar.ov_y + y_px,
                };
                proxy.update_icon_rect(&ic, icon_rc);
                self.open_tray_icon_context_menu(&ic, forward_pt);
            }
            return;
        }

        let bar = &self.bars[idx];
        if bar.tray_overflow_rect.w > 0.0 && bar.tray_overflow_rect.contains(lx, ly) {
            let anchor = if is_vert {
                POINT {
                    x: vert_menu_x,
                    y: bar.ov_y + (bar.tray_overflow_rect.y * bar.scale) as i32,
                }
            } else {
                POINT {
                    x: (bar.ov_x + (bar.tray_overflow_rect.x * bar.scale) as i32)
                        .min(bar.mon.bounds.right - 220),
                    y: menu_y,
                }
            };
            self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                anchor,
                align_bottom: menu_align_bottom,
                items: Self::build_tray_overflow_menu_items(s),
            }));
            return;
        }

        // 1. Taskbar App Icon Menu (Focused strictly on App actions matching Modern Win11)
        if let Some(si) = hit_slot {
            let entry = bar.entries[si].clone();
            let slot = &bar.slots[si];
            let anchor = if is_vert {
                POINT {
                    x: vert_menu_x,
                    y: bar.ov_y + ((slot.center_y - slot.size * 0.5) * bar.scale) as i32,
                }
            } else {
                POINT {
                    x: bar.ov_x + ((slot.center_x - slot.size * 0.5) * bar.scale) as i32,
                    y: menu_y,
                }
            };
            self.remember_app_context_menu_entry(&entry);
            let req = self.build_app_context_menu(&entry, anchor, !menu_align_bottom);
            self.pending_cmds.push(BarCommand::ShowContextMenu(req));
            return;
        }

        // 2. Start Button Menu (Win+X System Power User Menu)
        if bar.start_rect.contains(lx, ly) {
            let anchor = if is_vert {
                POINT {
                    x: vert_menu_x,
                    y: bar.ov_y + (bar.start_rect.y * bar.scale) as i32,
                }
            } else {
                POINT {
                    x: bar.ov_x + (bar.start_rect.x * bar.scale) as i32,
                    y: menu_y,
                }
            };
            let menu = crate::flyouts::win_x::build_start_context_menu(
                anchor,
                menu_align_bottom,
                lang,
                self.last_sys_state.battery.present,
            );
            self.pending_cmds.push(BarCommand::ShowContextMenu(menu));
            return;
        }

        // 3. Clock Area Menu
        if bar.clock_rect.contains(lx, ly) {
            let anchor = if is_vert {
                POINT {
                    x: vert_menu_x,
                    y: bar.ov_y + (bar.clock_rect.y * bar.scale) as i32,
                }
            } else {
                POINT {
                    x: bar.ov_x + (bar.clock_rect.x * bar.scale) as i32,
                    y: menu_y,
                }
            };
            self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                anchor,
                align_bottom: menu_align_bottom,
                items: vec![
                    ContextMenuEntry::Item {
                        label: s.ctx_adjust_datetime.to_string(),
                        icon: MenuIcon::Glyph("\u{E823}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::OpenUri("ms-settings:dateandtime"),
                    },
                    ContextMenuEntry::Item {
                        label: s.ctx_clock_bar_settings.to_string(),
                        icon: MenuIcon::Glyph("\u{E713}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::OpenFluentSettings(SettingsTab::Clock),
                    },
                ],
            }));
            return;
        }

        // 4. Notifications Bell Menu
        if bar.notif_rect.w > 0.0 && bar.notif_rect.contains(lx, ly) {
            let anchor = if is_vert {
                POINT {
                    x: vert_menu_x,
                    y: bar.ov_y + (bar.notif_rect.y * bar.scale) as i32,
                }
            } else {
                POINT {
                    x: (bar.ov_x + (bar.notif_rect.x * bar.scale) as i32).min(bar.mon.bounds.right - 220),
                    y: menu_y,
                }
            };
            self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                anchor,
                align_bottom: menu_align_bottom,
                items: vec![
                    ContextMenuEntry::Item {
                        label: s.ctx_toggle_dnd.to_string(),
                        icon: MenuIcon::Glyph("\u{EA8F}"),
                        danger: false,
                        checked: self.cfg.dnd_enabled,
                        action: ContextMenuAction::ToggleDnd,
                    },
                    ContextMenuEntry::Item {
                        label: s.notif_settings.to_string(),
                        icon: MenuIcon::Glyph("\u{E713}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::OpenUri("ms-settings:notifications"),
                    },
                ],
            }));
            return;
        }

        // 4.5 Quick Settings Capsule Menu (Network / Sound / Power)
        let qs_r = self.bars[idx].qs_capsule_rect;
        if qs_r.w > 0.0 && qs_r.contains(lx, ly) {
            let bar = &self.bars[idx];
            let qs_open_pt = if is_vert {
                POINT { x: vert_edge_x, y: bar.bar_y + bar.bar_h }
            } else {
                POINT {
                    x: bar.ov_x + ((qs_r.x + qs_r.w * 0.5) * bar.scale) as i32,
                    y: menu_y,
                }
            };
            let menu_anchor = if is_vert {
                POINT {
                    x: vert_menu_x,
                    y: bar.ov_y + (qs_r.y * bar.scale) as i32,
                }
            } else {
                POINT {
                    x: (bar.ov_x + (qs_r.x * bar.scale) as i32).min(bar.mon.bounds.right - 220),
                    y: menu_y,
                }
            };
            let zh = lang == Lang::ZhCn;
            let mut items = vec![
                ContextMenuEntry::Item {
                    label: if zh { "网络和 Internet 设置" } else { "Network and Internet settings" }.to_string(),
                    icon: MenuIcon::Glyph("\u{E774}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenUri("ms-settings:network-status"),
                },
                ContextMenuEntry::Item {
                    label: if zh { "声音设置" } else { "Sound settings" }.to_string(),
                    icon: MenuIcon::Glyph("\u{E767}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenUri("ms-settings:sound"),
                },
                ContextMenuEntry::Item {
                    label: if zh { "打开音量合成器" } else { "Open volume mixer" }.to_string(),
                    icon: MenuIcon::Glyph("\u{E9E9}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenFluentPanel(
                        FluentPanel::QuickSettingsAudio,
                        qs_open_pt,
                    ),
                },
            ];
            if self.last_sys_state.battery.present {
                items.push(ContextMenuEntry::Item {
                    label: if zh { "电源和电池设置" } else { "Power and battery settings" }.to_string(),
                    icon: MenuIcon::Glyph("\u{E83F}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenUri("ms-settings:powersleep"),
                });
            }
            items.push(ContextMenuEntry::Separator);
            items.push(ContextMenuEntry::Item {
                label: s.quick_settings_title.to_string(),
                icon: MenuIcon::Glyph("\u{E713}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenFluentPanel(
                    FluentPanel::QuickSettings,
                    qs_open_pt,
                ),
            });
            self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                anchor: menu_anchor,
                align_bottom: menu_align_bottom,
                items,
            }));
            return;
        }

        // 5. Taskbar Blank Area Menu
        self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
            anchor: pt,
            align_bottom: menu_align_bottom,
            items: Self::build_taskbar_blank_menu_items(s),
        }));
    }

    pub(super) fn handle_wheel(&mut self, hwnd: HWND, delta: i16, x_px: i32, y_px: i32) {
        if !self.cfg.scroll_volume_enabled {
            return;
        }
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let bar = &self.bars[idx];
        let mut pt = POINT { x: x_px, y: y_px };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
        }
        let lx = pt.x as f32 / bar.scale;
        let ly = pt.y as f32 / bar.scale;
        let on_qs_vol = if self.cfg.bar_edge.is_vertical() {
            bar.qs_capsule_rect.w > 0.0 && bar.qs_capsule_rect.contains(lx, ly)
        } else {
            should_handle_volume_wheel(self.cfg.scroll_volume_enabled, bar.qs_capsule_rect, lx)
        };
        if on_qs_vol {
            let step = if delta > 0 { 0.04 } else { -0.04 };
            self.pending_cmds.push(BarCommand::VolumeDelta(step));
            self.vol_osd_until = Some(Instant::now() + Duration::from_millis(1200));
            self.schedule_next_clock_timer();
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
        }
    }

    pub(super) fn poll_active_drags_global(&mut self) -> bool {
        let has_bar_drag = self
            .bars
            .iter()
            .any(|b| b.drag_from.is_some() || b.tray_drag_key.is_some());
        let has_incoming =
            self.incoming_promote_drag.is_some() || self.overflow_drag_promote_active;
        if !has_bar_drag && !has_incoming {
            self.incoming_promote_btn_up_since = None;
            return false;
        }

        let btn_down = crate::native::is_primary_mouse_button_down();
        let mut cur = POINT::default();
        let has_cur = unsafe { GetCursorPos(&mut cur).is_ok() };
        let now = Instant::now();
        let mut keep_polling = false;

        for idx in 0..self.bars.len() {
            let (ov_hwnd, ov_x, ov_y, bar_y, bar_h, scale, any_drag, active_drag, fallback_lx, last_pt) = {
                let b = &self.bars[idx];
                let any_d = b.drag_from.is_some() || b.tray_drag_key.is_some();
                let act_d = b.drag_active || b.tray_drag_active;
                let flx = if b.tray_drag_key.is_some() {
                    b.tray_drag_lx
                } else {
                    b.drag_cursor_lx
                };
                (
                    b.overlay_hwnd,
                    b.ov_x,
                    b.ov_y,
                    b.bar_y,
                    b.bar_h,
                    b.scale.max(1.0),
                    any_d,
                    act_d,
                    flx,
                    b.last_drag_poll_pt,
                )
            };
            if !any_drag {
                continue;
            }
            keep_polling = true;
            if btn_down {
                self.bars[idx].pre_drag_btn_up_since = None;
                if has_cur && last_pt != Some(cur) {
                    self.bars[idx].last_drag_poll_pt = Some(cur);
                    self.handle_mouse_move(ov_hwnd, cur.x - ov_x, cur.y - ov_y);
                }
            } else if active_drag {
                self.bars[idx].last_drag_poll_pt = None;
                self.bars[idx].pre_drag_btn_up_since = None;
                let (x_px, y_px) = if has_cur {
                    (cur.x - ov_x, cur.y - ov_y)
                } else {
                    (
                        (fallback_lx * scale).round() as i32,
                        bar_y - ov_y + bar_h / 2,
                    )
                };
                self.handle_lbutton_up(ov_hwnd, x_px, y_px);
                self.bars[idx].suppress_lbutton_up_until =
                    Some(now + Duration::from_millis(120));
            } else {
                let since = *self.bars[idx].pre_drag_btn_up_since.get_or_insert(now);
                let has_pressed_slot = self.bars[idx].pressed_slot.is_some();
                let has_pressed_tray = self.bars[idx].tray_drag_key.is_some();
                let has_pressed_target = has_pressed_slot || has_pressed_tray;
                let start_pt = if has_pressed_tray {
                    self.bars[idx].tray_drag_start
                } else {
                    self.bars[idx].drag_start_pt
                };
                if has_pressed_target
                    && has_cur
                    && now.duration_since(since) >= Duration::from_millis(45)
                    && should_synthesize_click_after_lost_capture(
                        has_pressed_target,
                        start_pt,
                        Some(cur),
                        scale,
                    )
                {
                    self.bars[idx].last_drag_poll_pt = None;
                    self.bars[idx].pre_drag_btn_up_since = None;
                    self.handle_lbutton_up(ov_hwnd, cur.x - ov_x, cur.y - ov_y);
                    self.bars[idx].suppress_lbutton_up_until =
                        Some(now + Duration::from_millis(120));
                } else if now.duration_since(since) >= Duration::from_millis(120) {
                    self.bars[idx].last_drag_poll_pt = None;
                    self.bars[idx].pre_drag_btn_up_since = None;
                    self.handle_capture_changed(ov_hwnd);
                }
            }
        }

        if self.incoming_promote_drag.is_some() || self.overflow_drag_promote_active {
            keep_polling = true;
            if btn_down {
                self.incoming_promote_btn_up_since = None;
            } else {
                let since = *self.incoming_promote_btn_up_since.get_or_insert(now);
                if now.duration_since(since) >= Duration::from_millis(80) {
                    self.incoming_promote_btn_up_since = None;
                    self.incoming_promote_drag = None;
                    self.overflow_drag_promote_active = false;
                    if let Some(pop) = &mut self.tray_overflow {
                        pop.cancel_stuck_drag_if_any();
                    }
                    for b in &mut self.bars {
                        b.needs_render = true;
                    }
                }
            }
        } else {
            self.incoming_promote_btn_up_since = None;
        }

        keep_polling
    }
}
