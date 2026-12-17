use super::*;

/// Computes Atrium concentric inner plate corner radius (`max(dock_r - inset_v, 6)` clamped to pill half-height).
pub(crate) fn compute_dock_plate_radius(
    bar_style: BarStyle,
    dock_corner_radius: f32,
    bar_h: f32,
    inset_v: f32,
    plate_h: f32,
    win11_radius: f32,
) -> f32 {
    if bar_style == BarStyle::FloatingDock {
        let dock_r = dock_corner_radius.min(bar_h * 0.5);
        (dock_r - inset_v).clamp(6.0, (plate_h * 0.5).max(6.0))
    } else {
        win11_radius
    }
}

/// Computes balanced end padding inside a Floating Dock pill so outer items respect the curved capsule ends.
pub(crate) fn compute_dock_side_padding(
    dock_padding: f32,
    dock_corner_radius: f32,
    bar_h: f32,
) -> f32 {
    let dock_r = dock_corner_radius.min(bar_h * 0.5);
    dock_padding
        .clamp(6.0, 28.0)
        .max((dock_r * 0.44).round().min(22.0))
}

pub(crate) fn compute_auto_hide_band_margin_px(
    bar_h: i32,
    scale: f32,
    mag_enabled: bool,
    max_zoom_scale: f32,
    has_active_hover: bool,
) -> i32 {
    let base = (14.0 * scale).round() as i32;
    if mag_enabled && has_active_hover {
        let extra = ((bar_h as f32 * (max_zoom_scale - 1.0).max(0.0)).round() as i32)
            .clamp(0, (48.0 * scale).round() as i32);
        base + extra
    } else {
        base
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BarAppsLayout {
    pub visible_count: usize,
    pub has_overflow: bool,
    pub overflow_btn_x: f32,
    pub eff_icon_size: f32,
    pub eff_icon_gap: f32,
    pub group_left: f32,
    pub apps_origin_x: f32,
    pub anchor_x: f32,
    pub align_f: f32,
    pub base_pitch: f32,
}

pub(super) fn leading_buttons_width(show_search: bool, show_task_view: bool) -> f32 {
    START_BUTTON_WIDTH
        + LEADING_BUTTON_GAP
        + if show_search { SEARCH_BUTTON_WIDTH + LEADING_BUTTON_GAP } else { 0.0 }
        + if show_task_view { TASK_VIEW_BUTTON_WIDTH + LEADING_BUTTON_GAP } else { 0.0 }
        + 4.0
}

pub(super) fn app_icon_draw_rect_ex(
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    scale: f32,
    at_rest: bool,
) -> D2D_RECT_F {
    let (left, top, width, height) = if at_rest {
        let width_px = (w * scale).round().max(1.0);
        let height_px = (h * scale).round().max(1.0);
        let left_px = (cx * scale - width_px * 0.5).round();
        let top_px = (cy * scale - height_px * 0.5).round();
        (
            left_px / scale,
            top_px / scale,
            width_px / scale,
            height_px / scale,
        )
    } else {
        (cx - w * 0.5, cy - h * 0.5, w, h)
    };
    D2D_RECT_F {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

#[cfg(test)]
pub(super) fn app_icon_draw_rect(cx: f32, cy: f32, size: f32, scale: f32, at_rest: bool) -> D2D_RECT_F {
    app_icon_draw_rect_ex(cx, cy, size, size, scale, at_rest)
}

pub(super) fn bar_vsync_frame_decisions(
    springs_moving: bool,
    attention_active: bool,
    attention_dirty: bool,
    needs_render: bool,
) -> (bool, bool) {
    (
        springs_moving || attention_dirty || needs_render,
        springs_moving || attention_active,
    )
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn compute_bar_apps_layout(
    total_entries: usize,
    log_w: f32,
    right_reserve_x: f32,
    show_search: bool,
    icon_align: IconAlign,
    icon_size: f32,
    icon_gap: f32,
    overflow_mode: TaskbarOverflowMode,
) -> BarAppsLayout {
    compute_bar_apps_layout_in(
        total_entries,
        log_w,
        10.0,
        right_reserve_x,
        show_search,
        false,
        icon_align,
        icon_size,
        icon_gap,
        overflow_mode,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn compute_bar_apps_layout_in(
    total_entries: usize,
    log_w: f32,
    min_left: f32,
    right_reserve_x: f32,
    show_search: bool,
    show_task_view: bool,
    icon_align: IconAlign,
    icon_size: f32,
    icon_gap: f32,
    overflow_mode: TaskbarOverflowMode,
) -> BarAppsLayout {
    let lead_w = leading_buttons_width(show_search, show_task_view);
    let mut eff_icon = if icon_size.is_finite() { icon_size.max(16.0) } else { 28.0 };
    let mut eff_gap = if icon_gap.is_finite() { icon_gap.max(2.0) } else { 10.0 };
    let base_left = if min_left.is_finite() { min_left.max(6.0) } else { 6.0 };
    let safe_right = if right_reserve_x.is_finite() { right_reserve_x } else { log_w.max(0.0) };
    let full_avail = (safe_right - base_left - lead_w).max(0.0);

    let width_for = |n: usize, sz: f32, gp: f32| -> f32 {
        if n == 0 {
            0.0
        } else {
            n as f32 * sz + (n - 1) as f32 * gp
        }
    };

    let mut has_overflow = false;
    let mut visible_count = total_entries;
    let raw_apps_w = width_for(total_entries, eff_icon, eff_gap);

    if total_entries > 0 && raw_apps_w > full_avail + 0.01 {
        let mut fitted_compact = false;
        if overflow_mode == TaskbarOverflowMode::CompactThenOverflow {
            let scale = (full_avail / raw_apps_w.max(1.0)).clamp(0.0, 1.0);
            let scaled_icon = (eff_icon * scale).floor().max(20.0);
            let min_gap = 4.0f32.min(eff_gap);
            let scaled_gap = (eff_gap * scale).clamp(min_gap, eff_gap);
            if scaled_icon >= 22.0 && width_for(total_entries, scaled_icon, scaled_gap) <= full_avail + 0.01 {
                eff_icon = scaled_icon;
                eff_gap = scaled_gap;
                fitted_compact = true;
            } else if eff_icon > 22.0 || eff_gap > min_gap {
                eff_icon = eff_icon.min(22.0f32.max(eff_icon * 0.78));
                eff_gap = eff_gap.min(5.0f32.max(eff_gap * 0.55));
            }
        }
        if !fitted_compact {
            has_overflow = true;
            let ob_reserve = 34.0 + 6.0;
            let avail_with_ob = (full_avail - ob_reserve).max(0.0);
            let mut fit = 0usize;
            for n in 1..total_entries {
                if width_for(n, eff_icon, eff_gap) <= avail_with_ob + 0.01 {
                    fit = n;
                } else {
                    break;
                }
            }
            visible_count = fit;
        }
    }

    let vis_apps_w = width_for(visible_count, eff_icon, eff_gap);
    let ob_tail = if has_overflow { 6.0 + 34.0 } else { 0.0 };
    let full_group_w = lead_w + vis_apps_w + ob_tail;
    let max_left = (right_reserve_x - full_group_w).max(base_left);

    let group_left = if has_overflow {
        match icon_align {
            IconAlign::Right => max_left,
            IconAlign::Center | IconAlign::Left => base_left,
        }
    } else {
        match icon_align {
            IconAlign::Center => ((log_w - full_group_w) * 0.5).clamp(base_left, max_left),
            IconAlign::Left => base_left,
            IconAlign::Right => max_left,
        }
    };

    let apps_origin_x = group_left + lead_w;
    let (anchor_x, align_f) = match icon_align {
        IconAlign::Center if !has_overflow => (apps_origin_x + vis_apps_w * 0.5, 0.5),
        IconAlign::Right => (apps_origin_x + vis_apps_w, 1.0),
        _ => (apps_origin_x, 0.0),
    };
    let overflow_btn_x = if visible_count > 0 {
        (apps_origin_x + vis_apps_w + 6.0).min(right_reserve_x - 34.0)
    } else {
        apps_origin_x.min(right_reserve_x - 34.0)
    };

    BarAppsLayout {
        visible_count,
        has_overflow,
        overflow_btn_x: overflow_btn_x.max(base_left),
        eff_icon_size: eff_icon,
        eff_icon_gap: eff_gap,
        group_left,
        apps_origin_x,
        anchor_x,
        align_f,
        base_pitch: eff_icon + eff_gap,
    }
}

pub(crate) fn should_clamp_overlay_insert_after(
    insert_after: isize,
    flags: u32,
    anchor_raw: isize,
    overlay_raw: isize,
    insert_after_above_anchor: bool,
    overlay_is_topmost: bool,
) -> bool {
    if anchor_raw == 0 || anchor_raw == overlay_raw || insert_after == anchor_raw {
        return false;
    }
    if (flags & (SWP_NOZORDER.0 | SWP_HIDEWINDOW.0)) != 0 {
        return false;
    }
    if insert_after == HWND_BOTTOM.0 as isize || insert_after == HWND_NOTOPMOST.0 as isize {
        return false;
    }
    if !overlay_is_topmost && insert_after == HWND_TOPMOST.0 as isize {
        return false;
    }
    insert_after == 0
        || insert_after == HWND_TOP.0 as isize
        || insert_after == HWND_TOPMOST.0 as isize
        || insert_after_above_anchor
}

pub(crate) fn compute_overlay_clip_rect(
    bar_style: BarStyle,
    bar_edge: BarEdge,
    bar_x: i32,
    bar_y: i32,
    bar_w: i32,
    bar_h: i32,
    ov_x: i32,
    ov_y: i32,
    ov_w: i32,
    ov_h: i32,
    scale: f32,
    needs_headroom: bool,
) -> Option<RECT> {
    if needs_headroom || (ov_w <= bar_w && ov_h <= bar_h) {
        return None;
    }
    if bar_style == BarStyle::FloatingDock {
        let sh_pad = (DOCK_SHADOW_PAD_LOG * scale.max(1.0)).round() as i32;
        if bar_edge.is_vertical() {
            let (left, right) = if bar_edge == BarEdge::Left {
                (0, (bar_x - ov_x + bar_w + sh_pad).min(ov_w))
            } else {
                ((bar_x - ov_x - sh_pad).max(0), ov_w)
            };
            return Some(RECT {
                left,
                top: 0,
                right: right.max(left + 1),
                bottom: ov_h,
            });
        }
        let (top, bottom) = if bar_edge == BarEdge::Top {
            (0, (bar_y - ov_y + bar_h + sh_pad).min(ov_h))
        } else {
            ((bar_y - ov_y - sh_pad).max(0), ov_h)
        };
        Some(RECT {
            left: 0,
            top,
            right: ov_w,
            bottom: bottom.max(top + 1),
        })
    } else {
        let rel_x = bar_x - ov_x;
        let rel_y = bar_y - ov_y;
        Some(RECT {
            left: rel_x.max(0),
            top: rel_y.max(0),
            right: (rel_x + bar_w).min(ov_w),
            bottom: (rel_y + bar_h).min(ov_h),
        })
    }
}

pub(crate) fn should_allow_hover_bounce(
    drag_active: bool,
    tray_drag_active: bool,
    any_flyout_open: bool,
    ctx_locked: bool,
) -> bool {
    !drag_active && !tray_drag_active && !any_flyout_open && !ctx_locked
}

pub(crate) fn compute_magnified_app_menu_y(
    bar_y: i32,
    bar_h: i32,
    bar_edge: BarEdge,
    base_icon_size: f32,
    locked_scale: f32,
    dpi_scale: f32,
) -> i32 {
    let base_offset = 8;
    let extra_px = if locked_scale > 1.01 {
        let sc = dpi_scale.max(1.0);
        let bar_h_log = (bar_h as f32) / sc;
        let zoomed_span = base_icon_size * locked_scale + (locked_scale - 1.0) * base_icon_size * 0.18 + 10.0;
        let stickout_log = (zoomed_span - (bar_h_log - 6.0)).max(0.0);
        (stickout_log * sc).ceil() as i32
    } else {
        0
    };
    let offset = base_offset + extra_px;
    if bar_edge == BarEdge::Top {
        bar_y + bar_h + offset
    } else {
        bar_y - offset
    }
}

pub(super) fn effective_bar_style_for_bar(bar: &BarViewState, cfg: &Config) -> BarStyle {
    if bar.dynamic_maximized_snapped {
        BarStyle::Windows11
    } else {
        cfg.bar_style
    }
}

pub(super) fn compute_overlay_base_clip_rect(bar: &BarViewState, cfg: &Config) -> Option<RECT> {
    compute_overlay_clip_rect(
        effective_bar_style_for_bar(bar, cfg),
        cfg.bar_edge,
        bar.bar_x,
        bar.bar_y,
        bar.bar_w,
        bar.bar_h,
        bar.ov_x,
        bar.ov_y,
        bar.ov_w,
        bar.ov_h,
        bar.scale,
        false,
    )
}

pub(crate) fn collect_protruding_rect(
    base_rc: RECT,
    elem_log: D2D_RECT_F,
    pad_log: f32,
    scale: f32,
    ov_w: i32,
    ov_h: i32,
) -> Option<RECT> {
    if ov_w <= 0 || ov_h <= 0 || elem_log.right <= elem_log.left || elem_log.bottom <= elem_log.top {
        return None;
    }
    let sc = scale.max(1.0);
    let raw_left = (elem_log.left * sc).floor() as i32;
    let raw_top = (elem_log.top * sc).floor() as i32;
    let raw_right = (elem_log.right * sc).ceil() as i32;
    let raw_bottom = (elem_log.bottom * sc).ceil() as i32;
    if raw_left >= base_rc.left
        && raw_top >= base_rc.top
        && raw_right <= base_rc.right
        && raw_bottom <= base_rc.bottom
    {
        return None;
    }
    let left = ((elem_log.left - pad_log) * sc).floor() as i32;
    let top = ((elem_log.top - pad_log) * sc).floor() as i32;
    let right = ((elem_log.right + pad_log) * sc).ceil() as i32;
    let bottom = ((elem_log.bottom + pad_log) * sc).ceil() as i32;
    let clamped = RECT {
        left: left.clamp(0, ov_w),
        top: top.clamp(0, ov_h),
        right: right.clamp(0, ov_w),
        bottom: bottom.clamp(0, ov_h),
    };
    if clamped.right <= clamped.left || clamped.bottom <= clamped.top {
        return None;
    }
    if clamped.left >= base_rc.left
        && clamped.top >= base_rc.top
        && clamped.right <= base_rc.right
        && clamped.bottom <= base_rc.bottom
    {
        return None;
    }
    Some(clamped)
}

pub(crate) fn compute_overlay_clip_rects(
    base_rc: Option<RECT>,
    icon_protrusions: &[RECT],
    tooltip_protrusions: &[RECT],
    ov_w: i32,
    ov_h: i32,
) -> Option<Vec<RECT>> {
    let base = base_rc?;
    if ov_w <= 0 || ov_h <= 0 {
        return None;
    }
    let mut rects = Vec::with_capacity(1 + icon_protrusions.len() + tooltip_protrusions.len());
    rects.push(base);
    for rc in icon_protrusions.iter().chain(tooltip_protrusions.iter()) {
        let clamped = RECT {
            left: rc.left.clamp(0, ov_w),
            top: rc.top.clamp(0, ov_h),
            right: rc.right.clamp(0, ov_w),
            bottom: rc.bottom.clamp(0, ov_h),
        };
        if clamped.right <= clamped.left || clamped.bottom <= clamped.top {
            continue;
        }
        if clamped.left >= base.left
            && clamped.top >= base.top
            && clamped.right <= base.right
            && clamped.bottom <= base.bottom
        {
            continue;
        }
        rects.push(clamped);
    }
    rects[1..].sort_unstable_by_key(|rc| (rc.left, rc.top, rc.right, rc.bottom));
    // Dedup exact duplicates in extra protrusion rects
    let mut write = 1usize;
    for read in 1..rects.len() {
        if rects[read] != rects[write - 1] {
            rects[write] = rects[read];
            write += 1;
        }
    }
    rects.truncate(write);
    Some(rects)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_resting_proxy_apps_px(
    group_left: f32,
    apps_origin_x: f32,
    apps_base_w: f32,
    lead_w: f32,
    has_overflow: bool,
    overflow_btn_x: f32,
    cap_x: f32,
    scale: f32,
    tl_px: i32,
    plugin_width_px: i32,
) -> (i32, i32) {
    let apps_left_px = ((group_left - cap_x) * scale).round().max(0.0) as i32;
    let apps_right_log = if has_overflow {
        overflow_btn_x + 34.0
    } else if apps_base_w > 0.0 {
        apps_origin_x + apps_base_w
    } else {
        group_left + lead_w
    };
    let max_apps_r = (tl_px - (plugin_width_px.max(160) + 12)).max(apps_left_px + 40);
    let apps_right_px = (((apps_right_log - cap_x) * scale).round() as i32)
        .clamp(apps_left_px + 40, max_apps_r);
    (apps_left_px, apps_right_px)
}

#[cfg(test)]
pub(crate) fn is_cursor_outside_bar_rect(
    ov_x: i32,
    ov_y: i32,
    ov_w: i32,
    ov_h: i32,
    pt: POINT,
) -> bool {
    pt.x < ov_x - 4 || pt.x > ov_x + ov_w + 4 || pt.y < ov_y - 4 || pt.y > ov_y + ov_h + 4
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn is_cursor_outside_bar_interactive_area(
    bar_edge: BarEdge,
    bar_x: i32,
    bar_y: i32,
    bar_w: i32,
    bar_h: i32,
    ov_x: i32,
    ov_y: i32,
    scale: f32,
    slots: &[IconSlotLayout],
    pt: POINT,
) -> bool {
    let (in_bar_x, in_bar_y) = match bar_edge {
        BarEdge::Top => (
            pt.x >= bar_x - 2 && pt.x <= bar_x + bar_w + 2,
            pt.y >= bar_y - 4 && pt.y <= bar_y + bar_h,
        ),
        BarEdge::Bottom => (
            pt.x >= bar_x - 2 && pt.x <= bar_x + bar_w + 2,
            pt.y >= bar_y && pt.y <= bar_y + bar_h + 4,
        ),
        BarEdge::Left => (
            pt.x >= bar_x - 4 && pt.x <= bar_x + bar_w,
            pt.y >= bar_y - 2 && pt.y <= bar_y + bar_h + 2,
        ),
        BarEdge::Right => (
            pt.x >= bar_x && pt.x <= bar_x + bar_w + 4,
            pt.y >= bar_y - 2 && pt.y <= bar_y + bar_h + 2,
        ),
    };
    if in_bar_x && in_bar_y {
        return false;
    }
    let sc = scale.max(1.0);
    let lx = (pt.x - ov_x) as f32 / sc;
    let ly = (pt.y - ov_y) as f32 / sc;
    !slots.iter().any(|slot| {
        lx >= slot.hit_rect.left as f32
            && lx <= slot.hit_rect.right as f32
            && ly >= slot.hit_rect.top as f32
            && ly <= slot.hit_rect.bottom as f32
    })
}

pub(crate) fn region_rects_contain_all(applied: &[RECT], required: &[RECT]) -> bool {
    required.iter().all(|req| {
        applied.iter().any(|app| {
            app.left <= req.left
                && app.top <= req.top
                && app.right >= req.right
                && app.bottom >= req.bottom
        })
    })
}

pub(crate) fn compute_hover_headroom_envelope(
    base_rc: RECT,
    lane_px: Option<(i32, i32)>,
    icon_protrusions: &[RECT],
    bar_edge: BarEdge,
    ov_w: i32,
    ov_h: i32,
) -> Option<RECT> {
    if ov_w <= 0 || ov_h <= 0 {
        return None;
    }
    if bar_edge.is_vertical() {
        let (mut top, mut bottom) = lane_px.unwrap_or((base_rc.top, base_rc.bottom));
        for rc in icon_protrusions {
            top = top.min(rc.top);
            bottom = bottom.max(rc.bottom);
        }
        top = top.clamp(0, ov_h);
        bottom = bottom.clamp(0, ov_h);
        let (left, right) = if bar_edge == BarEdge::Left {
            (base_rc.left.clamp(0, ov_w), ov_w)
        } else {
            (0, base_rc.right.clamp(0, ov_w))
        };
        if right <= left || bottom <= top {
            return None;
        }
        return Some(RECT {
            left,
            top,
            right,
            bottom,
        });
    }
    let (mut left, mut right) = lane_px.unwrap_or((base_rc.left, base_rc.right));
    for rc in icon_protrusions {
        left = left.min(rc.left);
        right = right.max(rc.right);
    }
    left = left.clamp(0, ov_w);
    right = right.clamp(0, ov_w);
    // Include base_rc vertically so icon rects that straddle the bar rim are contained by a single rect.
    let (top, bottom) = if bar_edge == BarEdge::Top {
        (base_rc.top.clamp(0, ov_h), ov_h)
    } else {
        (0, base_rc.bottom.clamp(0, ov_h))
    };
    if right <= left || bottom <= top {
        return None;
    }
    Some(RECT {
        left,
        top,
        right,
        bottom,
    })
}

pub(crate) fn merge_protrusions_padded(
    rects: &[RECT],
    pad_px: i32,
    ov_w: i32,
    ov_h: i32,
) -> Option<RECT> {
    if rects.is_empty() || ov_w <= 0 || ov_h <= 0 {
        return None;
    }
    let mut left = i32::MAX;
    let mut top = i32::MAX;
    let mut right = i32::MIN;
    let mut bottom = i32::MIN;
    for rc in rects {
        left = left.min(rc.left);
        top = top.min(rc.top);
        right = right.max(rc.right);
        bottom = bottom.max(rc.bottom);
    }
    let pad = pad_px.max(0);
    let clamped = RECT {
        left: left.saturating_sub(pad).clamp(0, ov_w),
        top: top.saturating_sub(pad).clamp(0, ov_h),
        right: right.saturating_add(pad).clamp(0, ov_w),
        bottom: bottom.saturating_add(pad).clamp(0, ov_h),
    };
    if clamped.right <= clamped.left || clamped.bottom <= clamped.top {
        None
    } else {
        Some(clamped)
    }
}

pub(crate) fn overlay_clip_region_needs_expand_before_present(
    applied: Option<&Option<Vec<RECT>>>,
    base_rc: Option<RECT>,
    icon_protrusions: &[RECT],
    tooltip_protrusions: &[RECT],
    ov_w: i32,
    ov_h: i32,
) -> bool {
    let required = compute_overlay_clip_rects(base_rc, icon_protrusions, tooltip_protrusions, ov_w, ov_h);
    match (applied, required) {
        (Some(None), _) => false,
        (None, _) | (_, None) => true,
        (Some(Some(app)), Some(req)) => !region_rects_contain_all(app, &req),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_overlay_clip_region(
    applied: Option<&Option<Vec<RECT>>>,
    applied_was_hover_env: bool,
    base_rc: Option<RECT>,
    icon_protrusions: &[RECT],
    tooltip_protrusions: &[RECT],
    lane_px: Option<(i32, i32)>,
    bar_edge: BarEdge,
    ov_w: i32,
    ov_h: i32,
    hover_active: bool,
) -> Option<(Option<Vec<RECT>>, bool)> {
    let required = compute_overlay_clip_rects(base_rc, icon_protrusions, tooltip_protrusions, ov_w, ov_h);
    let Some(req_rects) = required else {
        return if applied == Some(&None) {
            None
        } else {
            Some((None, false))
        };
    };
    let brc = base_rc?;
    let has_protrusions = !icon_protrusions.is_empty() || !tooltip_protrusions.is_empty();
    if !has_protrusions {
        return if applied == Some(&Some(req_rects.clone())) && !applied_was_hover_env {
            None
        } else {
            Some((Some(req_rects), false))
        };
    }

    if hover_active {
        if let Some(Some(app)) = applied {
            if applied_was_hover_env && region_rects_contain_all(app, &req_rects) {
                return None;
            }
        }
        let mut extra_icons = Vec::new();
        if let Some(env) =
            compute_hover_headroom_envelope(brc, lane_px, icon_protrusions, bar_edge, ov_w, ov_h)
        {
            extra_icons.push(env);
        }
        let mut extra_tips = Vec::new();
        if let Some(tip_env) = merge_protrusions_padded(tooltip_protrusions, 4, ov_w, ov_h) {
            extra_tips.push(tip_env);
        }
        let next = compute_overlay_clip_rects(Some(brc), &extra_icons, &extra_tips, ov_w, ov_h)
            .unwrap_or(req_rects);
        return Some((Some(next), true));
    }

    if !applied_was_hover_env {
        if let Some(Some(app)) = applied {
            if region_rects_contain_all(app, &req_rects) {
                return None;
            }
        }
    }

    let mut extra_icons = Vec::new();
    if let Some(icon_env) = merge_protrusions_padded(icon_protrusions, 6, ov_w, ov_h) {
        extra_icons.push(icon_env);
    }
    let mut extra_tips = Vec::new();
    if let Some(tip_env) = merge_protrusions_padded(tooltip_protrusions, 4, ov_w, ov_h) {
        extra_tips.push(tip_env);
    }
    let next = compute_overlay_clip_rects(Some(brc), &extra_icons, &extra_tips, ov_w, ov_h)
        .unwrap_or(req_rects);
    Some((Some(next), false))
}

pub(super) fn sync_overlay_clip_region_for_bar(bar: &mut BarViewState, cfg: &Config) {
    if bar.overlay_hwnd.0.is_null() {
        return;
    }
    let hover_active = bar.cursor_local.is_some()
        || bar.drag_active
        || bar.tray_drag_active
        || bar.ctx_locked_cursor_x.is_some();
    let Some((target_rgn, next_hover_env)) = plan_overlay_clip_region(
        bar.overlay_rgn_rects.as_ref(),
        bar.overlay_rgn_hover_envelope,
        compute_overlay_base_clip_rect(bar, cfg),
        &bar.icon_protrusions,
        &bar.tooltip_protrusions,
        bar.apps_lane_clip_px,
        cfg.bar_edge,
        bar.ov_w,
        bar.ov_h,
        hover_active,
    ) else {
        return;
    };
    unsafe {
        match target_rgn {
            Some(ref rects) => {
                let Some(first) = rects.first() else {
                    return;
                };
                let region = CreateRectRgn(first.left, first.top, first.right, first.bottom);
                if region.0.is_null() {
                    return;
                }
                for rc in &rects[1..] {
                    let part = CreateRectRgn(rc.left, rc.top, rc.right, rc.bottom);
                    if part.0.is_null() {
                        let _ = DeleteObject(region);
                        return;
                    }
                    let combined = CombineRgn(region, region, part, RGN_OR);
                    let _ = DeleteObject(part);
                    if combined.0 == 0 {
                        let _ = DeleteObject(region);
                        return;
                    }
                }
                if SetWindowRgn(bar.overlay_hwnd, region, true) == 0 {
                    let _ = DeleteObject(region);
                    return;
                }
            }
            None => {
                if SetWindowRgn(bar.overlay_hwnd, HRGN::default(), true) == 0 {
                    return;
                }
            }
        }
    }
    bar.overlay_rgn_rects = Some(target_rgn);
    bar.overlay_rgn_hover_envelope = next_hover_env;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RightTrayAndMonitorBudget {
    pub show_mon: bool,
    pub visible_promoted: usize,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_right_tray_and_monitor_budget(
    avail_for_tray_and_mon: f32,
    want_sys_mon: bool,
    mon_w: f32,
    show_tray: bool,
    promoted_len: usize,
    tray_icon_w: f32,
    tray_gap: f32,
    chev_w: f32,
    incoming_gap: f32,
) -> RightTrayAndMonitorBudget {
    let mut rem = avail_for_tray_and_mon.max(0.0);
    if show_tray {
        rem = (rem - chev_w - 4.0 - incoming_gap).max(0.0);
    }
    let mon_cost = if want_sys_mon && mon_w > 0.0 {
        mon_w + 8.0
    } else {
        0.0
    };
    let min_one_tray = if show_tray && promoted_len > 0 {
        tray_icon_w + 4.0
    } else {
        0.0
    };
    let show_mon = mon_cost > 0.0 && rem >= mon_cost + min_one_tray;
    if show_mon {
        rem = (rem - mon_cost).max(0.0);
    }
    let mut visible_promoted = 0usize;
    if show_tray && promoted_len > 0 && rem >= tray_icon_w + 4.0 {
        let tray_avail = rem - 4.0;
        let step = (tray_icon_w + tray_gap).max(1.0);
        let fit = 1 + ((tray_avail - tray_icon_w).max(0.0) / step).floor() as usize;
        visible_promoted = fit.min(promoted_len);
    }
    RightTrayAndMonitorBudget {
        show_mon,
        visible_promoted,
    }
}

pub fn format_net_rate(bps: u64) -> String {
    if bps < 1024 {
        format!("{bps} B/s")
    } else if bps < 1024 * 1024 {
        format!("{} KB/s", (bps + 512) / 1024)
    } else if bps < 1024 * 1024 * 1024 {
        format!("{:.1} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else if bps < 1024u64 * 1024 * 1024 * 1024 {
        format!("{:.2} GB/s", bps as f64 / (1024.0 * 1024.0 * 1024.0))
    } else {
        format!("{:.2} TB/s", bps as f64 / (1024.0 * 1024.0 * 1024.0 * 1024.0))
    }
}

pub fn format_net_rate_compact(bps: u64) -> String {
    if bps < 1024 {
        format!("{bps}B")
    } else if bps < 1024 * 1024 {
        format!("{}K", (bps + 512) / 1024)
    } else if bps < 1024 * 1024 * 1024 {
        format!("{:.1}M", bps as f64 / (1024.0 * 1024.0))
    } else if bps < 1024u64 * 1024 * 1024 * 1024 {
        format!("{:.1}G", bps as f64 / (1024.0 * 1024.0 * 1024.0))
    } else {
        format!("{:.1}T", bps as f64 / (1024.0 * 1024.0 * 1024.0 * 1024.0))
    }
}

pub fn compute_show_desktop_rect(
    cap_x: f32,
    cap_w: f32,
    bar_top: f32,
    bar_h: f32,
    is_dock: bool,
    right_pad: f32,
) -> (f32, HitRect) {
    let zone_w = if is_dock { (right_pad + 12.0).max(16.0) } else { 14.0 };
    let line_x = cap_x + cap_w - zone_w;
    let hit = HitRect::new(line_x, bar_top, cap_x + cap_w - line_x, bar_h);
    (line_x, hit)
}

pub fn compute_sys_monitor_width(cfg: &Config) -> f32 {
    crate::taskbar::monitor::compute_monitor_width(
        cfg,
        cfg.bar_height as f32,
        Lang::resolve(cfg.language),
    )
}

pub(super) fn overflow_pad_for_bar(cfg: &Config, is_primary: bool) -> i32 {
    const TOOLTIP_OVERFLOW_PAD: i32 = 32;
    let mag_enabled = cfg.effective_magnification_enabled(is_primary);

    if !mag_enabled
        && !cfg.hover_bounce_enabled
        && !cfg.launch_bounce
        && cfg.notification_icon_effect != NotificationIconEffect::Bounce
    {
        match cfg.bar_style {
            BarStyle::Windows11 => TOOLTIP_OVERFLOW_PAD,
            BarStyle::FloatingDock => 0,
        }
    } else {
        let zoom_extra = if mag_enabled {
            ((cfg.max_zoom_scale.max(1.0) - 1.0) * cfg.icon_size.max(16.0) * 1.18).ceil() as i32
        } else {
            0
        };
        let hover_extra = if cfg.hover_bounce_enabled {
            cfg.hover_bounce_height.max(0.0).ceil() as i32
        } else {
            0
        };
        let bounce_extra = if cfg.launch_bounce
            || cfg.notification_icon_effect == NotificationIconEffect::Bounce
        {
            12
        } else {
            0
        };
        OVERFLOW_PAD.max(zoom_extra + hover_extra.max(bounce_extra) + 12)
    }
}

#[cfg(test)]
pub(super) fn overflow_pad_for_config(cfg: &Config) -> i32 {
    overflow_pad_for_bar(cfg, true)
}

pub(super) fn compute_bar_geometry(
    mon: &MonitorDesc,
    cfg: &Config,
    auto_w_log: Option<f32>,
    keep_native_preview: bool,
) -> BarGeom {
    let layout_bounds = if keep_native_preview { native_taskbar_preview_area(mon) } else { mon.bounds };
    let width = layout_bounds.right - layout_bounds.left;
    let height = layout_bounds.bottom - layout_bounds.top;
    let scale = mon.scale();
    let overflow = (overflow_pad_for_bar(cfg, mon.is_primary) as f32 * scale).round() as i32;

    if cfg.bar_edge.is_vertical() {
        let overflow = overflow.max((220.0 * scale).round() as i32);
        let bar_w = ((cfg.bar_height.max(44) as f32) * scale).round() as i32;
        if cfg.bar_style == BarStyle::FloatingDock {
            let sh_pad = (DOCK_SHADOW_PAD_LOG * scale).round() as i32;
            let min_margin = if keep_native_preview { sh_pad } else { 0 };
            let margin_x = ((cfg.dock_margin * scale).round() as i32).max(min_margin);
            let margin_y = ((cfg.dock_margin * scale).round() as i32).max(min_margin);
            let min_h = (280.0 * scale).round() as i32;
            let max_h = (height - margin_y * 2).max(if keep_native_preview { 1 } else { min_h });
            let min_h = min_h.min(max_h);
            let bar_h = if cfg.dock_auto_width {
                if let Some(ah) = auto_w_log {
                    ((ah * scale).round() as i32).clamp(min_h, max_h)
                } else {
                    max_h
                }
            } else {
                max_h
            };
            let bar_y = layout_bounds.top + (height - bar_h) / 2;
            let bar_x = match cfg.bar_edge {
                BarEdge::Left => layout_bounds.left + margin_x,
                BarEdge::Right => layout_bounds.right - bar_w - margin_x,
                _ => unreachable!(),
            };
            let left_pad = if cfg.bar_edge == BarEdge::Right { overflow.max(sh_pad) } else { sh_pad };
            let right_pad = if cfg.bar_edge == BarEdge::Left { overflow.max(sh_pad) } else { sh_pad };
            let ov_w = bar_w + left_pad + right_pad;
            let ov_x = bar_x - left_pad;
            let ov_y = bar_y - sh_pad;
            let ov_h = bar_h + sh_pad * 2;
            return BarGeom {
                layout_bounds,
                bar_x,
                bar_y,
                bar_w,
                bar_h,
                ov_x,
                ov_y,
                ov_w,
                ov_h,
                scale,
            };
        } else {
            let bar_x = match cfg.bar_edge {
                BarEdge::Left => layout_bounds.left,
                BarEdge::Right => layout_bounds.right - bar_w,
                _ => unreachable!(),
            };
            let ov_w = bar_w + overflow;
            let ov_x = match cfg.bar_edge {
                BarEdge::Left => bar_x,
                BarEdge::Right => bar_x - overflow,
                _ => unreachable!(),
            };
            return BarGeom {
                layout_bounds,
                bar_x,
                bar_y: layout_bounds.top,
                bar_w,
                bar_h: height,
                ov_x,
                ov_y: layout_bounds.top,
                ov_w,
                ov_h: height,
                scale,
            };
        }
    }

    let bar_h = ((cfg.bar_height as f32) * scale).round() as i32;

    if cfg.bar_style == BarStyle::FloatingDock {
        let sh_pad = (DOCK_SHADOW_PAD_LOG * scale).round() as i32;
        let min_margin = if keep_native_preview { sh_pad } else { 0 };
        let margin_x = ((cfg.dock_margin * scale).round() as i32).max(min_margin);
        let margin_y = ((cfg.dock_margin * scale).round() as i32).max(min_margin);
        let min_w = (320.0 * scale).round() as i32;
        let max_w = (width - margin_x * 2).max(if keep_native_preview { 1 } else { min_w });
        let min_w = min_w.min(max_w);
        let bar_w = if cfg.dock_auto_width {
            if let Some(aw) = auto_w_log {
                ((aw * scale).round() as i32).clamp(min_w, max_w)
            } else {
                max_w
            }
        } else {
            max_w
        };
        let bar_x = layout_bounds.left + (width - bar_w) / 2;
        let bar_y = match cfg.bar_edge {
            BarEdge::Top => layout_bounds.top + margin_y,
            BarEdge::Bottom => layout_bounds.bottom - bar_h - margin_y,
            BarEdge::Left | BarEdge::Right => unreachable!(),
        };
        let ov_x = bar_x - sh_pad;
        let ov_w = bar_w + sh_pad * 2;
        let top_pad = if cfg.bar_edge == BarEdge::Bottom { overflow.max(sh_pad) } else { sh_pad };
        let bot_pad = if cfg.bar_edge == BarEdge::Top { overflow.max(sh_pad) } else { sh_pad };
        let ov_h = bar_h + top_pad + bot_pad;
        let ov_y = bar_y - top_pad;
        BarGeom {
            layout_bounds,
            bar_x,
            bar_y,
            bar_w,
            bar_h,
            ov_x,
            ov_y,
            ov_w,
            ov_h,
            scale,
        }
    } else {
        let y = match cfg.bar_edge {
            BarEdge::Top => layout_bounds.top,
            BarEdge::Bottom => layout_bounds.bottom - bar_h,
            BarEdge::Left | BarEdge::Right => unreachable!(),
        };
        let ov_h = bar_h + overflow;
        let ov_y = match cfg.bar_edge {
            BarEdge::Top => y,
            BarEdge::Bottom => y - overflow,
            BarEdge::Left | BarEdge::Right => unreachable!(),
        };
        BarGeom {
            layout_bounds,
            bar_x: layout_bounds.left,
            bar_y: y,
            bar_w: width,
            bar_h,
            ov_x: layout_bounds.left,
            ov_y,
            ov_w: width,
            ov_h,
            scale,
        }
    }
}

pub(super) fn taskbar_wifi_glyph(sys: &SystemState) -> &'static str {
    let signal = sys.wifi_networks.iter().find(|network| network.connected)
        .map_or(100, |network| network.signal);
    crate::render::wifi_signal_glyph(signal, sys.wifi_available && sys.wifi_enabled)
}

pub(super) fn taskbar_time_format(cfg: &Config) -> &str {
    if !cfg.show_clock_seconds && cfg.clock_time_format == "HH:mm:ss" {
        "HH:mm"
    } else {
        &cfg.clock_time_format
    }
}

pub(super) fn clock_format_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

pub(super) fn taskbar_clock_key(cfg: &Config, time: &SYSTEMTIME) -> (u16, u16, u16, u16, u16, u16) {
    let displays_seconds = taskbar_time_format(cfg).contains("ss") || cfg.clock_date_format.contains("ss");
    (time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, if displays_seconds { time.wSecond } else { 0 })
}

pub(super) fn compute_next_clock_timer_delay_ms(time: &SYSTEMTIME) -> u32 {
    let ms = (time.wMilliseconds as u32).min(999);
    (1000 - ms + 15).clamp(25, 1020)
}

pub(super) fn compute_next_clock_timer_delay_for_mode_ms(time: &SYSTEMTIME, per_second: bool) -> u32 {
    if per_second {
        return compute_next_clock_timer_delay_ms(time);
    }
    let secs_left = 60u32.saturating_sub((time.wSecond as u32).min(59));
    let ms = (time.wMilliseconds as u32).min(999);
    ((secs_left * 1000).saturating_sub(ms) + 20).clamp(50, 60_050)
}

pub(super) fn normalize_clock_measure_template(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_digit() { '8' } else { c })
        .collect()
}

pub fn format_clock_string(template: &str, st: &SYSTEMTIME, lang: Lang) -> String {
    let s = strings(lang);
    let h24 = st.wHour;
    let h12 = match h24 % 12 {
        0 => 12,
        n => n,
    };
    let tt = match lang {
        Lang::ZhCn => if h24 < 12 { "上午" } else { "下午" },
        Lang::EnUs => if h24 < 12 { "AM" } else { "PM" },
    };
    let wd_idx = (st.wDayOfWeek as usize).min(6);
    let ddd = match lang {
        Lang::ZhCn => format!("周{}", s.weekdays_short[wd_idx]),
        Lang::EnUs => s.weekdays_short[wd_idx].to_string(),
    };
    let template = match (template, lang) {
        ("M月d日 周E", Lang::EnUs) => "ddd, MMM d",
        ("ddd, MMM d", Lang::ZhCn) => "M月d日 周E",
        _ => template,
    };
    let lunar = if template.contains("农历") {
        let ld = solar_to_lunar(st.wYear as i32, st.wMonth as i32, st.wDay as i32);
        let m_names = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", "腊"];
        let mn = m_names.get((ld.lunar_month - 1) as usize).copied().unwrap_or("");
        let dl = lunar_day_label(&ld, st.wMonth as i32, st.wDay as i32);
        format!("{mn}月{dl}")
    } else {
        String::new()
    };

    let mut out = String::with_capacity(template.len() + 8);
    let mut rest = template;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("yyyy") {
            out.push_str(&format!("{:04}", st.wYear));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("HH") {
            out.push_str(&format!("{h24:02}"));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("hh") {
            out.push_str(&format!("{h12:02}"));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("mm") {
            out.push_str(&format!("{:02}", st.wMinute));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("ss") {
            out.push_str(&format!("{:02}", st.wSecond));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("tt") {
            out.push_str(tt);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("ddd") {
            out.push_str(&ddd);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("周E") {
            out.push_str(&ddd);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("MMM") {
            let mon_str = if lang == Lang::ZhCn {
                format!("{}月", st.wMonth)
            } else {
                const EN_MON: [&str; 12] = [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ];
                EN_MON
                    .get((st.wMonth as usize).saturating_sub(1))
                    .copied()
                    .unwrap_or("")
                    .to_string()
            };
            out.push_str(&mon_str);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("MM") {
            out.push_str(&format!("{:02}", st.wMonth));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("dd") {
            out.push_str(&format!("{:02}", st.wDay));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("农历") {
            out.push_str(&lunar);
            rest = after;
        } else if let Some(after) = rest.strip_prefix('M') {
            out.push_str(&format!("{}", st.wMonth));
            rest = after;
        } else if let Some(after) = rest.strip_prefix('d') {
            out.push_str(&format!("{}", st.wDay));
            rest = after;
        } else if let Some(after) = rest.strip_prefix('H') {
            out.push_str(&format!("{h24}"));
            rest = after;
        } else if let Some(after) = rest.strip_prefix('h') {
            out.push_str(&format!("{h12}"));
            rest = after;
        } else {
            let Some(ch) = rest.chars().next() else {
                break;
            };
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

pub(super) fn should_handle_volume_wheel(
    scroll_volume_enabled: bool,
    qs_capsule_rect: HitRect,
    lx: f32,
) -> bool {
    scroll_volume_enabled
        && qs_capsule_rect.w > 0.0
        && lx >= qs_capsule_rect.x - 16.0
}

pub(super) fn should_draw_bar_control_tooltip(
    drag_active: bool,
    tray_drag_active: bool,
    any_flyout_open: bool,
    tray_overflow_open: bool,
    ctrl: Option<BarControlKind>,
) -> bool {
    if drag_active || tray_drag_active || any_flyout_open {
        return false;
    }
    if tray_overflow_open && ctrl == Some(BarControlKind::TrayOverflow) {
        return false;
    }
    ctrl.is_some()
}

pub(super) fn is_pure_visual_config_change(prev: &Config, next: &Config) -> bool {
    let mut norm = next.clone();
    norm.theme_mode = prev.theme_mode;
    norm.material = prev.material;
    norm.glass_opacity = prev.glass_opacity;
    norm.glass_blur = prev.glass_blur;
    norm.flyout_material_independent = prev.flyout_material_independent;
    norm.flyout_material = prev.flyout_material;
    norm.flyout_glass_opacity = prev.flyout_glass_opacity;
    norm.flyout_glass_blur = prev.flyout_glass_blur;
    norm.glass_refraction = prev.glass_refraction;
    norm.glass_tint = prev.glass_tint;
    norm.liquid_specular = prev.liquid_specular;
    norm.mica_tint_strength = prev.mica_tint_strength;
    norm.solid_color_preset = prev.solid_color_preset;
    norm.dock_shadow_strength = prev.dock_shadow_strength;
    norm.dock_highlight_strength = prev.dock_highlight_strength;
    prev.approx_eq(&norm)
}

pub(super) fn clamp_outer_tray_drag_lx(
    lx: f32,
    chev_rect: HitRect,
    tray_rects: &[(HitRect, usize)],
) -> f32 {
    let min_lx = chev_rect.x + chev_rect.w * 0.5;
    let max_lx = tray_rects
        .last()
        .map(|(r, _)| r.x + r.w + 8.0)
        .unwrap_or(lx);
    lx.clamp(min_lx.min(max_lx), max_lx.max(min_lx))
}

pub(super) fn assemble_deduped_tray_order(
    promoted: &[TrayIconEntry],
    over_items: &[(String, String)],
    exclude_key: Option<&str>,
) -> Vec<String> {
    let over_keys: HashSet<&str> = over_items.iter().map(|(k, _)| k.as_str()).collect();
    let mut seen_keys: HashSet<&str> = HashSet::new();
    let mut out = Vec::with_capacity(promoted.len() + over_items.len());
    for e in promoted {
        let k = e.key.as_str();
        if Some(k) != exclude_key && !over_keys.contains(k) && seen_keys.insert(k) {
            out.push(e.stable_id.clone());
        }
    }
    for (k, sid) in over_items {
        if seen_keys.insert(k.as_str()) {
            out.push(sid.clone());
        }
    }
    out
}

pub(super) fn next_ctx_locked_control_without_popup(
    native_modal: Option<(HWND, BarControlKind)>,
    bar_hwnd: HWND,
) -> Option<BarControlKind> {
    native_modal
        .filter(|(h, _)| *h == bar_hwnd)
        .map(|(_, c)| c)
}

pub(super) fn release_ctx_slot_lock(
    ctx_locked_cursor_x: &mut Option<f32>,
    ctx_locked_slot_key: &mut Option<String>,
) -> bool {
    let had_cursor = ctx_locked_cursor_x.take().is_some();
    let had_slot_key = ctx_locked_slot_key.take().is_some();
    had_cursor || had_slot_key
}

pub(super) fn monitors_layout_differs(expected: &[MonitorDesc], current: &[MonitorDesc]) -> bool {
    if expected.len() != current.len() {
        return true;
    }
    expected.iter().zip(current).any(|(m, c)| {
        m.handle != c.handle
            || m.bounds != c.bounds
            || m.dpi != c.dpi
            || m.is_primary != c.is_primary
            || m.device_name != c.device_name
    })
}

pub(super) fn should_expire_ctx_lock(
    ctx_open: bool,
    modal_lock_here: bool,
    has_locked_slot: bool,
    has_locked_control: bool,
    locked_since: Option<Instant>,
    now: Instant,
) -> bool {
    !ctx_open
        && !modal_lock_here
        && (has_locked_slot || has_locked_control)
        && locked_since.is_none_or(|t| now.saturating_duration_since(t) > Duration::from_millis(300))
}
