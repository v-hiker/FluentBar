use super::*;

pub(super) fn is_remote_desktop_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut class = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut class) }.max(0) as usize;
    let class = String::from_utf16_lossy(&class[..len]);
    matches!(class.as_str(), "TscShellContainerClass" | "TscAxHostClass" | "RAIL_WINDOW")
        || matches!(
            crate::native::window_exe_name(hwnd).as_deref(),
            Some("mstsc.exe" | "msrdc.exe" | "msrdcw.exe" | "rdclient.windows.exe")
        )
}

pub(super) fn uses_native_window_transition<'a>(
    hwnd: HWND,
    monitors: impl Iterator<Item = &'a MonitorDesc>,
) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    is_remote_desktop_window(hwnd)
        || monitors
            .into_iter()
            .any(|mon| crate::native::is_hwnd_still_fullscreen_on_monitor(hwnd, mon))
}

pub(super) fn may_retry_window_toggle(target: HWND, previous: isize, minimize: bool, foreground: HWND) -> bool {
    if foreground.0.is_null() {
        return true;
    }
    unsafe {
        let target_is_foreground = crate::native::hwnd_matches_target_or_owned(foreground, target);
        if minimize {
            target_is_foreground
        } else if target_is_foreground {
            IsIconic(target).as_bool()
        } else {
            previous != 0
                && crate::native::hwnd_matches_target_or_owned(foreground, HWND(previous as *mut _))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AppSlotClickPlan {
    Launch,
    Activate(isize),
    Minimize(isize),
    MinimizeAll(Vec<isize>),
    ToggleThumbnails,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AppSlotWindowProbe {
    pub hwnd: isize,
    pub is_iconic: bool,
    pub is_fg: bool,
    pub is_active: bool,
    pub mru_rank: u64,
}

pub(crate) fn stabilize_live_window_order(
    live_windows: &mut [LiveWindow],
    order_seq: &mut HashMap<isize, u64>,
    next_order_seq: &mut u64,
    mru_seq: &mut HashMap<isize, u64>,
    next_mru_seq: &mut u64,
) {
    let live_set: HashSet<isize> = live_windows.iter().map(|w| w.hwnd).collect();
    order_seq.retain(|h, _| live_set.contains(h));
    mru_seq.retain(|h, _| live_set.contains(h));

    // Input is in EnumWindows top-to-bottom Z-order (index 0 = most recent).
    // Seed missing MRU ranks in reverse so higher Z-order gets a higher initial MRU rank.
    for w in live_windows.iter().rev() {
        if !mru_seq.contains_key(&w.hwnd) {
            *next_mru_seq = next_mru_seq.saturating_add(1);
            mru_seq.insert(w.hwnd, *next_mru_seq);
        }
    }
    // Seed missing display order in forward order so existing tabs stay in place across focus changes.
    for w in live_windows.iter() {
        if !order_seq.contains_key(&w.hwnd) {
            *next_order_seq = next_order_seq.saturating_add(1);
            order_seq.insert(w.hwnd, *next_order_seq);
        }
    }
    live_windows.sort_by_key(|w| order_seq.get(&w.hwnd).copied().unwrap_or(u64::MAX));
}

fn pick_mru_probe_hwnd(windows: &[AppSlotWindowProbe]) -> isize {
    let mut best_visible: Option<(u64, isize)> = None;
    let mut best_any: Option<(u64, isize)> = None;
    for w in windows {
        if best_any.is_none_or(|(r, _)| w.mru_rank > r) {
            best_any = Some((w.mru_rank, w.hwnd));
        }
        if !w.is_iconic && best_visible.is_none_or(|(r, _)| w.mru_rank > r) {
            best_visible = Some((w.mru_rank, w.hwnd));
        }
    }
    best_visible.or(best_any).map(|(_, h)| h).unwrap_or(0)
}

pub(crate) fn decide_app_slot_click_target_ex(
    windows: &[AppSlotWindowProbe],
    mode: MultiWindowClickAction,
    ctrl: bool,
    allow_thumbnails: bool,
    cycle_visited: Option<&[isize]>,
) -> AppSlotClickPlan {
    if windows.is_empty() {
        return AppSlotClickPlan::Launch;
    }
    if windows.len() == 1 {
        let w = windows[0];
        if w.is_fg && !w.is_iconic {
            return AppSlotClickPlan::Minimize(w.hwnd);
        }
        return AppSlotClickPlan::Activate(w.hwnd);
    }

    if ctrl {
        if let Some(ai) = windows.iter().position(|w| w.is_fg) {
            return AppSlotClickPlan::Activate(windows[(ai + 1) % windows.len()].hwnd);
        }
        return AppSlotClickPlan::Activate(pick_mru_probe_hwnd(windows));
    }

    if mode == MultiWindowClickAction::ShowThumbnails && allow_thumbnails {
        return AppSlotClickPlan::ToggleThumbnails;
    }

    let Some(ai) = windows.iter().position(|w| w.is_fg) else {
        return AppSlotClickPlan::Activate(pick_mru_probe_hwnd(windows));
    };

    if mode == MultiWindowClickAction::SmartToggle && allow_thumbnails {
        return AppSlotClickPlan::ToggleThumbnails;
    }

    // CycleWindows (or overflow-panel fallback when allow_thumbnails == false):
    // walk every window in stable order before minimizing the visible set.
    let mut visited: Vec<isize> = cycle_visited
        .unwrap_or(&[])
        .iter()
        .copied()
        .filter(|h| windows.iter().any(|w| w.hwnd == *h))
        .collect();
    let cur_hwnd = windows[ai].hwnd;
    if !visited.contains(&cur_hwnd) {
        visited.push(cur_hwnd);
    }
    for step in 1..windows.len() {
        let cand = windows[(ai + step) % windows.len()].hwnd;
        if !visited.contains(&cand) {
            return AppSlotClickPlan::Activate(cand);
        }
    }
    let visible: Vec<isize> = windows
        .iter()
        .filter(|w| !w.is_iconic)
        .map(|w| w.hwnd)
        .collect();
    if !visible.is_empty() {
        AppSlotClickPlan::MinimizeAll(visible)
    } else {
        AppSlotClickPlan::Activate(windows[(ai + 1) % windows.len()].hwnd)
    }
}

#[cfg(test)]
pub(crate) fn decide_app_slot_click_target(windows: &[AppSlotWindowProbe]) -> AppSlotClickPlan {
    decide_app_slot_click_target_ex(windows, MultiWindowClickAction::SmartToggle, false, true, None)
}

pub(crate) fn should_synthesize_click_after_lost_capture(
    has_pressed_slot: bool,
    start_pt: Option<POINT>,
    cur_pt: Option<POINT>,
    scale: f32,
) -> bool {
    if !has_pressed_slot {
        return false;
    }
    let (Some(start), Some(cur)) = (start_pt, cur_pt) else {
        return false;
    };
    let s = scale.max(1.0);
    let dx = (cur.x - start.x) as f32 / s;
    let dy = (cur.y - start.y) as f32 / s;
    dx.hypot(dy) < 8.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarClickActivationRegion {
    TrayIcon,
    AppSlot,
    FlyoutButton,
    ImeControl,
    ShowDesktop,
    Blank,
}

pub(crate) fn should_activate_bar_for_click(
    kind: BarClickActivationRegion,
    mouse_msg: u32,
    target_already_foreground: bool,
) -> bool {
    if mouse_msg == WM_RBUTTONDOWN {
        return true;
    }
    if mouse_msg == WM_MBUTTONDOWN && kind == BarClickActivationRegion::TrayIcon {
        return false;
    }
    if target_already_foreground
        && matches!(
            kind,
            BarClickActivationRegion::TrayIcon | BarClickActivationRegion::AppSlot
        )
    {
        return false;
    }
    matches!(
        kind,
        BarClickActivationRegion::TrayIcon
            | BarClickActivationRegion::AppSlot
            | BarClickActivationRegion::FlyoutButton
            | BarClickActivationRegion::Blank
    )
}

#[cfg(test)]
pub(crate) fn should_activate_bar_on_click(
    kind: BarClickActivationRegion,
    mouse_msg: u32,
) -> bool {
    should_activate_bar_for_click(kind, mouse_msg, false)
}

pub(crate) fn should_activate_bar_for_click_ex(
    kind: BarClickActivationRegion,
    mouse_msg: u32,
    target_already_foreground: bool,
    fullscreen_summoned: bool,
) -> bool {
    if fullscreen_summoned && kind != BarClickActivationRegion::ShowDesktop {
        return true;
    }
    should_activate_bar_for_click(kind, mouse_msg, target_already_foreground)
}

pub(crate) fn hovered_control_after_ime_mode_click(
    cursor_still_inside: bool,
    has_mode_button: bool,
) -> Option<BarControlKind> {
    if cursor_still_inside && has_mode_button {
        Some(BarControlKind::ImeMode)
    } else {
        None
    }
}

pub(crate) fn next_ime_refresh_delay_ms(stage: u8) -> Option<u32> {
    match stage {
        0 => Some(50),
        1 => Some(140),
        2 => Some(320),
        _ => None,
    }
}

pub(crate) fn compute_interact_timer_ms(
    active_interaction: bool,
    auto_hide: bool,
    pending_workarea_refit: bool,
    pending_fs_confirm: bool,
    enforce_native_hide: bool,
) -> u32 {
    if active_interaction
        || auto_hide
        || pending_workarea_refit
        || pending_fs_confirm
        || enforce_native_hide
    {
        50
    } else {
        0
    }
}

pub(crate) fn should_wake_bar_for_shell_hotkey(
    matches_mon: bool,
    hidden_for_fullscreen: bool,
    has_active_fs: bool,
    has_known_fs_hwnd: bool,
) -> bool {
    matches_mon && (hidden_for_fullscreen || has_active_fs || has_known_fs_hwnd)
}

pub(crate) fn should_confirm_fullscreen_hide(
    already_hidden: bool,
    detected_fs: bool,
    in_transition_grace: bool,
    cursor_pressing_on_bar: bool,
    detected_elapsed: Option<Duration>,
    confirm_delay: Duration,
) -> bool {
    if !detected_fs {
        return false;
    }
    if already_hidden {
        return true;
    }
    if in_transition_grace || cursor_pressing_on_bar {
        return false;
    }
    detected_elapsed.is_some_and(|el| el >= confirm_delay)
}

pub(crate) fn fullscreen_confirm_delay_for_bar(
    rude_activated: bool,
    fg_matches_active_fs: bool,
    is_rdp_fs: bool,
    explicitly_activated_fs: bool,
) -> Duration {
    if fg_matches_active_fs && (rude_activated || is_rdp_fs || explicitly_activated_fs) {
        Duration::ZERO
    } else {
        Duration::from_millis(120)
    }
}

pub(crate) fn should_hold_fullscreen_pre_hide(
    target_matches_or_iconic: bool,
    fg_is_chrome_or_target: bool,
    within_deadline: bool,
) -> bool {
    within_deadline && target_matches_or_iconic && fg_is_chrome_or_target
}

pub(crate) fn fg_summons_bar_on_monitor(
    fg_is_our: bool,
    fg_is_shell_summon: bool,
    fg_mon_handle: Option<isize>,
    bar_mon_handle: isize,
) -> bool {
    (fg_is_our || fg_is_shell_summon) && fg_mon_handle == Some(bar_mon_handle)
}

pub(crate) fn should_allow_fullscreen_bg_z_scan(
    fg_is_our: bool,
    fg_is_shell_summon: bool,
    fg_is_transient_menu: bool,
    bar_already_summoned: bool,
    fg_mon_handle: Option<isize>,
    bar_mon_handle: isize,
) -> bool {
    if fg_summons_bar_on_monitor(fg_is_our, fg_is_shell_summon, fg_mon_handle, bar_mon_handle) {
        return false;
    }
    !(bar_already_summoned && fg_is_transient_menu && fg_mon_handle == Some(bar_mon_handle))
}

pub(crate) fn should_clear_fullscreen_summoned(
    still_alive: bool,
    has_fg: bool,
    fg_summons_this_bar: bool,
    fg_is_transient_menu_here: bool,
) -> bool {
    !still_alive || (has_fg && !fg_summons_this_bar && !fg_is_transient_menu_here)
}

pub(crate) fn cursor_in_auto_hide_trigger_band(
    edge: BarEdge,
    bounds: RECT,
    trig_px: i32,
    pt: POINT,
) -> bool {
    let trig = trig_px.max(1);
    match edge {
        BarEdge::Top => pt.x >= bounds.left && pt.x < bounds.right && pt.y >= bounds.top && pt.y < bounds.top + trig,
        BarEdge::Bottom => pt.x >= bounds.left && pt.x < bounds.right && pt.y < bounds.bottom && pt.y >= bounds.bottom - trig,
        BarEdge::Left => pt.y >= bounds.top && pt.y < bounds.bottom && pt.x >= bounds.left && pt.x < bounds.left + trig,
        BarEdge::Right => pt.y >= bounds.top && pt.y < bounds.bottom && pt.x < bounds.right && pt.x >= bounds.right - trig,
    }
}

pub(crate) fn cursor_in_auto_hide_keep_band(
    edge: BarEdge,
    bounds: RECT,
    bar_y: i32,
    bar_h: i32,
    band_margin: i32,
    pt: POINT,
) -> bool {
    cursor_in_auto_hide_keep_band_rect(
        edge,
        bounds,
        RECT {
            left: bounds.left,
            top: bar_y,
            right: bounds.right,
            bottom: bar_y + bar_h,
        },
        band_margin,
        pt,
    )
}

pub(crate) fn cursor_in_auto_hide_keep_band_rect(
    edge: BarEdge,
    bounds: RECT,
    bar_rc: RECT,
    band_margin: i32,
    pt: POINT,
) -> bool {
    match edge {
        BarEdge::Top => pt.x >= bounds.left && pt.x < bounds.right && pt.y >= bounds.top && pt.y <= bar_rc.bottom + band_margin,
        BarEdge::Bottom => pt.x >= bounds.left && pt.x < bounds.right && pt.y < bounds.bottom && pt.y >= bar_rc.top - band_margin,
        BarEdge::Left => pt.y >= bounds.top && pt.y < bounds.bottom && pt.x >= bounds.left && pt.x <= bar_rc.right + band_margin,
        BarEdge::Right => pt.y >= bounds.top && pt.y < bounds.bottom && pt.x < bounds.right && pt.x >= bar_rc.left - band_margin,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SlowTickBarVisibility {
    pub host_visible: bool,
    pub any_visible: bool,
}

pub(crate) fn compute_slow_tick_bar_visibility(
    bars_visible: impl IntoIterator<Item = bool>,
    host_idx: usize,
) -> SlowTickBarVisibility {
    let mut first: Option<bool> = None;
    let mut host: Option<bool> = None;
    let mut any_visible = false;
    for (idx, vis) in bars_visible.into_iter().enumerate() {
        if idx == 0 {
            first = Some(vis);
        }
        if idx == host_idx {
            host = Some(vis);
        }
        any_visible |= vis;
    }
    SlowTickBarVisibility {
        host_visible: host.or(first).unwrap_or(false),
        any_visible,
    }
}

pub(crate) fn should_rehide_leaked_fullscreen_bar(
    hide_fs: bool,
    already_hidden_for_fs: bool,
    overlay_visible: bool,
    backdrop_visible: bool,
) -> bool {
    hide_fs && already_hidden_for_fs && (overlay_visible || backdrop_visible)
}

pub(crate) fn update_outside_corridor_thumb_dwell(
    current: Option<(usize, usize, Instant, Duration)>,
    bar_idx: usize,
    new_slot: Option<usize>,
    now: Instant,
) -> (Option<(usize, usize, Instant, Duration)>, bool) {
    let dwell_delay = Duration::from_millis(55);
    match new_slot {
        Some(si) => {
            if let Some((b, s, since, prev_delay)) = current {
                if b == bar_idx && s == si {
                    let next = (b, s, since, prev_delay.min(dwell_delay));
                    return (Some(next), prev_delay > dwell_delay);
                }
            }
            (Some((bar_idx, si, now, dwell_delay)), true)
        }
        None => (None, current.is_some()),
    }
}

pub(crate) fn should_ignore_foreground_for_ime(
    visible: bool,
    width: i32,
    height: i32,
    style: u32,
    ex_style: u32,
    class_name: &str,
    recent_tray_rclick_same_pid: bool,
) -> bool {
    matches!(
        class_name,
        "#32768"
            | "SysShadow"
            | "tooltips_class32"
            | "ComboLBox"
            | "DropDown"
            | "NotifyIconOverflowWindow"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Xaml_WindowedPopupClass"
    ) || !visible
        || width <= 4
        || height <= 4
        || ((ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0)
        || (ex_style & WS_EX_NOACTIVATE.0) != 0
        || (recent_tray_rclick_same_pid
            && (style & WS_CAPTION.0) == 0
            && width <= 640
            && height <= 960)
}

pub(crate) fn should_suppress_tray_hover(
    suppressed: Option<&str>,
    hovered_key: Option<&str>,
    drag_or_press_active: bool,
) -> bool {
    if drag_or_press_active {
        return true;
    }
    matches!((suppressed, hovered_key), (Some(s), Some(h)) if s == h)
}

#[inline]
pub(super) fn dist_to_thumb_rect_edge(edge: BarEdge, pt: POINT, target_rc: RECT) -> i32 {
    match edge {
        BarEdge::Bottom => (pt.y - target_rc.bottom).max(0),
        BarEdge::Top => (target_rc.top - pt.y).max(0),
        BarEdge::Left => (target_rc.left - pt.x).max(0),
        BarEdge::Right => (pt.x - target_rc.right).max(0),
    }
}

pub(crate) fn point_in_thumb_aim_corridor(
    edge: BarEdge,
    pt: POINT,
    anchor: POINT,
    target_rc: RECT,
    edge_pad_px: i32,
) -> bool {
    match edge {
        BarEdge::Bottom => point_in_vertical_aim_corridor(pt, anchor, target_rc, true, edge_pad_px),
        BarEdge::Top => point_in_vertical_aim_corridor(pt, anchor, target_rc, false, edge_pad_px),
        BarEdge::Left | BarEdge::Right => {
            let top_y = target_rc.top - edge_pad_px;
            let bot_y = target_rc.bottom + edge_pad_px;
            if top_y >= bot_y {
                return false;
            }
            let toward_right = edge == BarEdge::Left;
            let edge_x = if toward_right {
                target_rc.left as f32
            } else {
                target_rc.right as f32
            };
            let apex_x = anchor.x as f32;
            if toward_right {
                if pt.x <= anchor.x || apex_x >= edge_x - 1.0 || (pt.x as f32) > edge_x + 4.0 {
                    return false;
                }
                if (pt.x as f32) > edge_x {
                    return pt.y >= top_y && pt.y <= bot_y;
                }
            } else {
                if pt.x >= anchor.x || apex_x <= edge_x + 1.0 || (pt.x as f32) < edge_x - 4.0 {
                    return false;
                }
                if (pt.x as f32) < edge_x {
                    return pt.y >= top_y && pt.y <= bot_y;
                }
            }
            let sign = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| -> f32 {
                (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1)
            };
            let p = (pt.x as f32, pt.y as f32);
            let v1 = (apex_x, anchor.y as f32);
            let v2 = (edge_x, top_y as f32);
            let v3 = (edge_x, bot_y as f32);
            let d1 = sign(p, v1, v2);
            let d2 = sign(p, v2, v3);
            let d3 = sign(p, v3, v1);
            !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
        }
    }
}

pub(crate) fn point_in_vertical_aim_corridor(
    pt: POINT,
    anchor: POINT,
    target_rc: RECT,
    toward_up: bool,
    edge_pad_px: i32,
) -> bool {
    let left_x = target_rc.left - edge_pad_px;
    let right_x = target_rc.right + edge_pad_px;
    if left_x >= right_x {
        return false;
    }
    let edge_y = if toward_up {
        target_rc.bottom as f32
    } else {
        target_rc.top as f32
    };
    let apex_y = anchor.y as f32;
    if toward_up {
        if pt.y >= anchor.y || apex_y <= edge_y + 1.0 || (pt.y as f32) < edge_y - 4.0 {
            return false;
        }
        if (pt.y as f32) < edge_y {
            return pt.x >= left_x && pt.x <= right_x;
        }
    } else {
        if pt.y <= anchor.y || apex_y >= edge_y - 1.0 || (pt.y as f32) > edge_y + 4.0 {
            return false;
        }
        if (pt.y as f32) > edge_y {
            return pt.x >= left_x && pt.x <= right_x;
        }
    }

    let sign = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| -> f32 {
        (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1)
    };
    let p = (pt.x as f32, pt.y as f32);
    let v1 = (anchor.x as f32, apex_y);
    let v2 = (left_x as f32, edge_y);
    let v3 = (right_x as f32, edge_y);
    let d1 = sign(p, v1, v2);
    let d2 = sign(p, v2, v3);
    let d3 = sign(p, v3, v1);
    let has_neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
    let has_pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
    !(has_neg && has_pos)
}

pub(super) fn normalized_exe_stem(path_or_name: &str) -> Option<String> {
    let trimmed = path_or_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stem = std::path::Path::new(trimmed)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed)
        .trim()
        .to_ascii_lowercase();
    if stem.is_empty()
        || matches!(
            stem.as_str(),
            "applicationframehost"
                | "explorer"
                | "rundll32"
                | "svchost"
                | "javaw"
                | "java"
                | "pythonw"
                | "python"
                | "msedgewebview2"
                | "cmd"
                | "conhost"
        )
    {
        return None;
    }
    Some(stem)
}

pub(super) fn exe_paths_or_stems_match(a_path: &str, a_name: &str, b_path: &str) -> bool {
    if !a_path.is_empty() && !b_path.is_empty() && a_path.eq_ignore_ascii_case(b_path) {
        return true;
    }
    let Some(b_stem) = normalized_exe_stem(b_path) else {
        return false;
    };
    normalized_exe_stem(a_path).as_deref() == Some(b_stem.as_str())
        || normalized_exe_stem(a_name).as_deref() == Some(b_stem.as_str())
}

pub(crate) fn entry_matches_tray_icon(entry: &TaskbarEntry, icon: &TrayIconEntry) -> bool {
    if icon.owner_pid != 0 && entry.windows.iter().any(|win| win.pid == icon.owner_pid) {
        return true;
    }
    if entry
        .windows
        .iter()
        .any(|win| exe_paths_or_stems_match(&icon.exe_path, &icon.exe_name, &win.exe_path))
    {
        return true;
    }
    if let Some(pin) = &entry.pinned {
        if exe_paths_or_stems_match(&icon.exe_path, &icon.exe_name, &pin.target_exe) {
            return true;
        }
    }
    false
}

pub(super) const USER_LAUNCH_FLASH_GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PendingLaunchTarget {
    pub(super) entry_key: Option<String>,
    pub(super) exe_stem: Option<String>,
    pub(super) expires_at: Instant,
    pub(super) promoted_hwnd: Option<isize>,
}

pub(super) fn pending_launch_matches(
    pending: &PendingLaunchTarget,
    now: Instant,
    entry_key: Option<&str>,
    exe_path_or_name: &str,
) -> bool {
    if now >= pending.expires_at {
        return false;
    }
    if pending
        .entry_key
        .as_deref()
        .is_some_and(|key| entry_key == Some(key))
    {
        return true;
    }
    pending.exe_stem.as_deref().is_some_and(|stem| {
        !exe_path_or_name.is_empty()
            && normalized_exe_stem(exe_path_or_name).as_deref() == Some(stem)
    })
}

pub(super) fn update_pending_launch_on_foreground(
    pending: &mut Option<PendingLaunchTarget>,
    now: Instant,
    matched_entry_key: Option<&str>,
    fg_exe: &str,
) {
    let Some(cur) = pending.as_ref() else {
        return;
    };
    if now >= cur.expires_at || pending_launch_matches(cur, now, matched_entry_key, fg_exe) {
        *pending = None;
    }
}

pub(super) fn jumplist_launch_exe_stem(launch: &crate::taskbar::jumplist::JumpListLaunch) -> Option<String> {
    let program = launch.program.trim();
    if !program.is_empty() {
        let expanded = crate::taskbar::expand_env_vars(program);
        return normalized_exe_stem(&expanded);
    }
    let target = launch.target.trim();
    if !target.is_empty() && target.to_ascii_lowercase().ends_with(".exe") {
        let expanded = crate::taskbar::expand_env_vars(target);
        return normalized_exe_stem(&expanded);
    }
    None
}

impl TaskbarManager {
    pub(super) fn resolve_prev_fg_for_slot_click(&self, entry: &TaskbarEntry) -> Option<HWND> {
        let mut prev_fg_opt = self
            .fg_before_bar_click
            .filter(|(_, at)| at.elapsed() <= Duration::from_millis(1500))
            .map(|(h, _)| HWND(h as *mut _));
        if prev_fg_opt.is_none() {
            let cur_fg = unsafe { GetForegroundWindow() };
            let cur_is_chrome = cur_fg.0.is_null() || self.is_bar_chrome_hwnd(cur_fg);
            if cur_is_chrome {
                if let Some((h, at)) = self.app_overflow_prev_fg {
                    if at.elapsed() <= Duration::from_secs(15) {
                        prev_fg_opt = Some(HWND(h as *mut _));
                    }
                }
            }
            if prev_fg_opt.is_none() && cur_is_chrome {
                if let Some((h, at)) = self.last_external_fg {
                    if at.elapsed() <= Duration::from_millis(2500) {
                        prev_fg_opt = Some(HWND(h as *mut _));
                    }
                }
            }
            if prev_fg_opt.is_none() && cur_is_chrome {
                if let Some(active_w) = entry.windows.iter().find(|w| w.is_active) {
                    prev_fg_opt = Some(HWND(active_w.hwnd as *mut _));
                }
            }
            if !cur_is_chrome {
                prev_fg_opt = Some(cur_fg);
            }
        }
        prev_fg_opt
    }

    pub(super) fn bump_window_mru(&mut self, hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        self.next_window_mru_seq = self.next_window_mru_seq.saturating_add(1);
        self.window_mru_seq.insert(hwnd, self.next_window_mru_seq);
    }

    pub(super) fn pick_mru_entry_window(&self, entry: &TaskbarEntry) -> Option<isize> {
        let mut best_visible: Option<(u64, isize)> = None;
        let mut best_any: Option<(u64, isize)> = None;
        for w in &entry.windows {
            let h = HWND(w.hwnd as *mut _);
            if !unsafe { IsWindow(h).as_bool() } {
                continue;
            }
            let rank = self.window_mru_seq.get(&w.hwnd).copied().unwrap_or(0);
            if best_any.is_none_or(|(r, _)| rank > r) {
                best_any = Some((rank, w.hwnd));
            }
            if !unsafe { IsIconic(h).as_bool() } && best_visible.is_none_or(|(r, _)| rank > r) {
                best_visible = Some((rank, w.hwnd));
            }
        }
        best_visible.or(best_any).map(|(_, h)| h)
    }

    pub(super) fn probe_app_slot_click_plan(
        &self,
        entry: &TaskbarEntry,
        prev_fg_opt: Option<HWND>,
        ctrl: bool,
        allow_thumbnails: bool,
    ) -> (AppSlotClickPlan, Option<isize>) {
        let live_hwnds: Vec<HWND> = entry
            .windows
            .iter()
            .map(|w| HWND(w.hwnd as *mut _))
            .filter(|&w| unsafe { IsWindow(w).as_bool() })
            .collect();
        let probes: Vec<AppSlotWindowProbe> = entry
            .windows
            .iter()
            .filter(|w| unsafe { IsWindow(HWND(w.hwnd as *mut _)).as_bool() })
            .map(|w| {
                let h = HWND(w.hwnd as *mut _);
                let is_iconic = unsafe { IsIconic(h).as_bool() };
                let siblings: Vec<HWND> = live_hwnds
                    .iter()
                    .copied()
                    .filter(|&s| s != h)
                    .collect();
                let is_fg = !is_iconic
                    && crate::native::is_window_foreground_or_same_app(
                        h,
                        prev_fg_opt,
                        &siblings,
                    );
                let mru_rank = self.window_mru_seq.get(&w.hwnd).copied().unwrap_or(0);
                AppSlotWindowProbe {
                    hwnd: w.hwnd,
                    is_iconic,
                    is_fg,
                    is_active: w.is_active,
                    mru_rank,
                }
            })
            .collect();
        let fg_in_group = probes.iter().find(|p| p.is_fg).map(|p| p.hwnd);
        let cycle_visited = self
            .multi_window_cycle_state
            .as_ref()
            .filter(|(k, _)| k == &entry.key)
            .map(|(_, v)| v.as_slice());
        let plan = decide_app_slot_click_target_ex(
            &probes,
            self.cfg.taskbar_multi_window_click,
            ctrl,
            allow_thumbnails,
            cycle_visited,
        );
        (plan, fg_in_group)
    }

    pub(super) fn cancel_window_toggle_retries(&mut self) {
        self.pending_toggle_verify = None;
        self.pending_elev_fallback = None;
        unsafe {
            let _ = KillTimer(self.main_hwnd, WINDOW_TOGGLE_VERIFY_TIMER_ID);
            let _ = KillTimer(self.main_hwnd, ELEV_FALLBACK_TIMER_ID);
        }
    }

    pub(crate) fn finish_window_transition(&mut self) {
        if let Some(animator) = &mut self.win_anim {
            animator.finish_active();
        }
        self.cancel_window_toggle_retries();
    }

    pub(super) fn open_tray_icon_context_menu(&mut self, entry: &TrayIconEntry, point: POINT) {
        self.finish_window_transition();
        self.acknowledge_tray_icon(&entry.key, entry.owner_pid);
        self.last_tray_rclick = Some((entry.owner_pid, Instant::now()));
        forward_tray_mouse(entry, WM_RBUTTONUP, point);
    }

    pub(super) fn reset_window_transition_geometry(&mut self) {
        self.finish_window_transition();
        if let Some(animator) = &mut self.win_anim {
            animator.invalidate_snapshots();
        }
    }

    pub(super) fn external_foreground(&self) -> HWND {
        let foreground = unsafe { GetForegroundWindow() };
        if self.is_bar_chrome_hwnd(foreground) {
            return HWND::default();
        }
        foreground
    }

    pub(super) fn window_transition_active(&self) -> bool {
        self.win_anim.as_ref().is_some_and(|a| a.is_animating())
    }

    pub(super) fn observe_window_transition_foreground(&mut self, foreground: HWND) {
        if let Some(animator) = &mut self.win_anim {
            let bars = &self.bars;
            animator.observe_foreground(foreground, |hwnd| {
                uses_native_window_transition(hwnd, bars.iter().map(|b| &b.mon))
            });
        }
        if self.pending_toggle_verify.as_ref().is_some_and(|p| {
            !may_retry_window_toggle(HWND(p.hwnd as *mut _), p.prev_fg, p.expect_minimize, foreground)
        }) {
            self.pending_toggle_verify = None;
        }
        if self.pending_elev_fallback.as_ref().is_some_and(|p| {
            !may_retry_window_toggle(HWND(p.hwnd as *mut _), p.prev_fg, p.expect_minimize, foreground)
        }) {
            self.pending_elev_fallback = None;
            unsafe {
                let _ = KillTimer(self.main_hwnd, ELEV_FALLBACK_TIMER_ID);
            }
        }
    }

    pub(super) fn bar_indices_for_fullscreen_entry_target(&self, target_hwnd: HWND) -> Vec<usize> {
        if !self.cfg.fullscreen_avoidance || !self.bars_active() || target_hwnd.0.is_null() {
            return Vec::new();
        }
        let live_matches: Vec<usize> = self
            .bars
            .iter()
            .enumerate()
            .filter_map(|(idx, b)| {
                crate::native::is_hwnd_still_fullscreen_on_monitor(target_hwnd, &b.mon)
                    .then_some(idx)
            })
            .collect();
        if !live_matches.is_empty() {
            return live_matches;
        }
        if unsafe { IsIconic(target_hwnd).as_bool() } {
            if let Some(mon_handles) = self.known_fullscreen_monitors.get(&(target_hwnd.0 as isize))
            {
                let mut matched = Vec::new();
                for &mon_h in mon_handles {
                    if let Some(idx) = self.bars.iter().position(|b| b.mon.handle == mon_h) {
                        if !matched.contains(&idx) {
                            matched.push(idx);
                        }
                    }
                }
                if !matched.is_empty() {
                    return matched;
                }
            }
            if is_remote_desktop_window(target_hwnd) {
                let mut cls = [0u16; 64];
                let len = unsafe { GetClassNameW(target_hwnd, &mut cls) }.max(0) as usize;
                let class = String::from_utf16_lossy(&cls[..len]);
                let mut wp = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if unsafe { GetWindowPlacement(target_hwnd, &mut wp).is_ok() } {
                    let mut cover_bars = Vec::new();
                    let mut intersect_bars = Vec::new();
                    for (idx, b) in self.bars.iter().enumerate() {
                        let mon = &b.mon;
                        let wa = mon.work_area();
                        let dx = wa.left - mon.bounds.left;
                        let dy = wa.top - mon.bounds.top;
                        let screen_rc = RECT {
                            left: wp.rcNormalPosition.left + dx,
                            top: wp.rcNormalPosition.top + dy,
                            right: wp.rcNormalPosition.right + dx,
                            bottom: wp.rcNormalPosition.bottom + dy,
                        };
                        if crate::native::rect_covers_monitor_bounds(screen_rc, mon.bounds)
                            || crate::native::rect_covers_monitor_bounds(
                                wp.rcNormalPosition,
                                mon.bounds,
                            )
                        {
                            cover_bars.push(idx);
                        } else if crate::native::rect_intersects_monitor_meaningfully(
                            screen_rc,
                            mon.bounds,
                        ) || crate::native::rect_intersects_monitor_meaningfully(
                            wp.rcNormalPosition,
                            mon.bounds,
                        ) {
                            intersect_bars.push(idx);
                        }
                    }
                    if !cover_bars.is_empty() {
                        return cover_bars;
                    }
                    if (wp.flags.0 & WPF_RESTORETOMAXIMIZED.0) != 0
                        || class == "TscShellContainerClass"
                    {
                        if !intersect_bars.is_empty() {
                            return intersect_bars;
                        }
                        if let Some(fallback_idx) = self
                            .bars
                            .iter()
                            .position(|b| b.mon.is_primary)
                            .or_else(|| (!self.bars.is_empty()).then_some(0))
                        {
                            return vec![fallback_idx];
                        }
                    }
                } else if class == "TscShellContainerClass" {
                    if let Some(fallback_idx) = self
                        .bars
                        .iter()
                        .position(|b| b.mon.is_primary)
                        .or_else(|| (!self.bars.is_empty()).then_some(0))
                    {
                        return vec![fallback_idx];
                    }
                }
            }
        }
        Vec::new()
    }

    pub(super) fn prepare_bar_for_fullscreen_entry(&mut self, target_hwnd: HWND, prev_fg: HWND) -> Vec<usize> {
        let indices = self.bar_indices_for_fullscreen_entry_target(target_hwnd);
        if indices.is_empty() {
            return indices;
        }
        self.hide_thumbnails_immediately();
        self.clear_tray_hover_immediately();
        self.close_all_open_flyouts();
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let deadline = Instant::now() + Duration::from_millis(600);
        unsafe {
            let mut target_pid = 0u32;
            GetWindowThreadProcessId(target_hwnd, Some(&mut target_pid));
            if target_pid != 0 {
                let _ = AllowSetForegroundWindow(target_pid);
            }
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            for &idx in &indices {
                if idx == proxy_host_idx {
                    if let Some(proxy) = &self.tray_proxy {
                        if IsWindowVisible(proxy.hwnd).as_bool() {
                            proxy.set_visible(false);
                        }
                    }
                }
                if IsWindowVisible(self.bars[idx].backdrop_hwnd).as_bool() {
                    let _ = ShowWindow(self.bars[idx].backdrop_hwnd, SW_HIDE);
                }
                if IsWindowVisible(self.bars[idx].overlay_hwnd).as_bool() {
                    let _ = SetWindowPos(
                        self.bars[idx].overlay_hwnd,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
        for &idx in &indices {
            clear_bar_transient_hover(&mut self.bars[idx]);
            self.bars[idx].pre_hidden_for_fullscreen_until =
                Some((target_hwnd.0 as isize, prev_fg.0 as isize, deadline));
            self.bars[idx].fullscreen_summoned_for = None;
            self.bars[idx].fullscreen_detected_since = None;
            self.bars[idx].needs_render = false;
        }
        self.sync_interact_timer();
        indices
    }

    pub(super) fn finalize_bar_after_fullscreen_entry(
        &mut self,
        indices: &[usize],
        target_hwnd: HWND,
        was_iconic: bool,
    ) {
        if was_iconic || indices.is_empty() {
            return;
        }
        let mut changed = false;
        for &idx in indices {
            if idx >= self.bars.len() {
                continue;
            }
            let target_active_or_fs =
                crate::native::is_window_foreground_or_same_app(target_hwnd, None, &[])
                    || crate::native::is_hwnd_still_fullscreen_on_monitor(
                        target_hwnd,
                        &self.bars[idx].mon,
                    );
            if target_active_or_fs {
                self.bars[idx].hidden_for_fullscreen = true;
                self.bars[idx].last_fullscreen_hwnd = Some(target_hwnd.0 as isize);
                self.bars[idx].fullscreen_summoned_for = None;
                self.bars[idx].fullscreen_detected_since = None;
                self.bars[idx].pre_hidden_for_fullscreen_until = None;
                reset_bar_hover_and_anim_to_rest(&mut self.bars[idx]);
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], &self.cfg, false, None);
                }
                changed = true;
            }
        }
        if changed {
            self.clear_tray_hover_immediately();
            self.sync_interact_timer();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn activate_taskbar_entry(
        &mut self,
        entry: &TaskbarEntry,
        icon_screen_rect: RECT,
        shift: bool,
        ctrl: bool,
        run_as_admin: bool,
        previous: Option<(isize, Instant)>,
        bar_slot: Option<(usize, usize)>,
        thumb_was_open: bool,
    ) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        self.acknowledge_taskbar_entry(entry);
        self.last_app_switch_at = Some(Instant::now());
        self.fg_before_bar_click = previous;
        let prev_fg_opt = self.resolve_prev_fg_for_slot_click(entry);
        self.fg_before_bar_click = None;
        self.app_overflow_prev_fg = None;
        if run_as_admin {
            self.finish_window_transition();
            self.last_explicit_activate = None;
            self.multi_window_cycle_state = None;
            self.note_user_launched_entry(entry);
            let admin_target = Self::best_entry_file_path(entry)
                .filter(|p| !p.to_ascii_lowercase().starts_with("appsfolder:"));
            if let Some(target) = admin_target {
                let _ = crate::native::shell_run_as_admin(&target);
            } else if entry.windows.is_empty() {
                launch_pinned_entry(entry);
            } else {
                launch_new_instance(entry);
            }
            self.queue_window_list_refresh();
            return;
        }
        if shift {
            self.finish_window_transition();
            self.last_explicit_activate = None;
            self.multi_window_cycle_state = None;
            self.note_user_launched_entry(entry);
            if entry.windows.is_empty() {
                launch_pinned_entry(entry);
            } else {
                launch_new_instance(entry);
            }
            self.queue_window_list_refresh();
            return;
        }
        let (plan, fg_in_group) =
            self.probe_app_slot_click_plan(entry, prev_fg_opt, ctrl, bar_slot.is_some());
        let (target_hwnd, expect_minimize) = match plan {
            AppSlotClickPlan::ToggleThumbnails => {
                self.multi_window_cycle_state = None;
                if thumb_was_open {
                    return;
                }
                if let Some((b_idx, s_idx)) = bar_slot {
                    let resolved_si = self.bars.get(b_idx).and_then(|bar| {
                        if bar.entries.get(s_idx).is_some_and(|e| e.key == entry.key) {
                            Some(s_idx)
                        } else {
                            bar.entries.iter().position(|e| e.key == entry.key)
                        }
                    });
                    if let Some(si) = resolved_si {
                        self.bars[b_idx].thumb_click_suppressed = None;
                        self.show_thumbnail_for_slot(b_idx, si);
                        self.sync_interact_timer();
                    }
                }
                return;
            }
            AppSlotClickPlan::MinimizeAll(hwnds) => {
                self.multi_window_cycle_state = None;
                self.last_explicit_activate = None;
                if hwnds.len() == 1 {
                    (HWND(hwnds[0] as *mut _), true)
                } else {
                    self.finish_window_transition();
                    for h_raw in hwnds {
                        let th = HWND(h_raw as *mut _);
                        if unsafe { IsWindow(th).as_bool() && !IsIconic(th).as_bool() } {
                            let _ = crate::native::force_minimize_window_async(th, false);
                        }
                    }
                    return;
                }
            }
            AppSlotClickPlan::Minimize(h_raw) => {
                self.multi_window_cycle_state = None;
                self.last_explicit_activate = None;
                (HWND(h_raw as *mut _), true)
            }
            AppSlotClickPlan::Activate(h_raw) => {
                self.fullscreen_transition_grace_until = None;
                for b in &mut self.bars {
                    b.fullscreen_summoned_for = None;
                }
                self.last_explicit_activate = Some((h_raw, Instant::now()));
                self.bump_window_mru(h_raw);
                if !ctrl
                    && entry.windows.len() >= 2
                    && (self.cfg.taskbar_multi_window_click == MultiWindowClickAction::CycleWindows
                        || bar_slot.is_none())
                {
                    let mut visited = self
                        .multi_window_cycle_state
                        .take()
                        .filter(|(k, _)| k == &entry.key)
                        .map(|(_, v)| v)
                        .unwrap_or_default();
                    if let Some(fg_h) = fg_in_group {
                        if !visited.contains(&fg_h) {
                            visited.push(fg_h);
                        }
                    }
                    if !visited.contains(&h_raw) {
                        visited.push(h_raw);
                    }
                    self.multi_window_cycle_state = Some((entry.key.clone(), visited));
                } else {
                    self.multi_window_cycle_state = None;
                }
                (HWND(h_raw as *mut _), false)
            }
            AppSlotClickPlan::Launch => {
                self.finish_window_transition();
                self.last_explicit_activate = None;
                self.multi_window_cycle_state = None;
                self.note_user_launched_entry(entry);
                launch_pinned_entry(entry);
                self.queue_window_list_refresh();
                return;
            }
        };
        let foreground = self.external_foreground();
        self.observe_window_transition_foreground(foreground);
        self.cancel_window_toggle_retries();
        if let Some(animator) = &mut self.win_anim {
            if !expect_minimize && animator.is_pending_restore(target_hwnd) {
                animator.finish_active();
                return;
            }
        }
        let foreground = if foreground.0.is_null() {
            prev_fg_opt
                .or_else(|| self.last_external_fg_hwnd())
                .unwrap_or_default()
        } else {
            foreground
        };
        use crate::config::WindowAnimStyle;
        let configured_style = if self.cfg.animations_enabled {
            self.cfg.window_anim_style
        } else {
            WindowAnimStyle::None
        };
        let can_use_custom = !matches!(configured_style, WindowAnimStyle::Native | WindowAnimStyle::None)
            && (expect_minimize || unsafe { IsIconic(target_hwnd).as_bool() });
        let prefer_native = |hwnd| uses_native_window_transition(hwnd, self.bars.iter().map(|b| &b.mon));
        let style = if can_use_custom && prefer_native(target_hwnd) {
            WindowAnimStyle::Native
        } else if can_use_custom && foreground != target_hwnd && prefer_native(foreground) {
            if expect_minimize { WindowAnimStyle::Native } else { WindowAnimStyle::None }
        } else {
            configured_style
        };
        let was_iconic = unsafe { IsIconic(target_hwnd).as_bool() };
        let pre_fs_indices = if expect_minimize {
            Vec::new()
        } else {
            self.prepare_bar_for_fullscreen_entry(target_hwnd, foreground)
        };
        if let Some(animator) = &mut self.win_anim {
            animator.animate_toggle(target_hwnd, expect_minimize, style, icon_screen_rect, foreground);
        } else if expect_minimize {
            minimize_task_window(target_hwnd);
        } else {
            force_activate_window(target_hwnd);
        }
        if !pre_fs_indices.is_empty() {
            self.finalize_bar_after_fullscreen_entry(&pre_fs_indices, target_hwnd, was_iconic);
        }
        let prev_fg_raw = foreground.0 as isize;

        // If target app runs elevated (e.g. Windhawk) while Batten runs Standard IL, UIPI drops
        // async ShowWindowAsync/SetForegroundWindow; defer checking state before falling back once to tray click.
        if !is_current_process_elevated() && is_window_elevated(target_hwnd) {
            self.pending_elev_fallback = Some(PendingElevFallback {
                hwnd: target_hwnd.0 as isize,
                prev_fg: prev_fg_raw,
                entry_key: entry.key.clone(),
                entry_label: entry.label.clone(),
                expect_minimize,
                attempts: 0,
                click_pt: POINT {
                    x: (icon_screen_rect.left + icon_screen_rect.right) / 2,
                    y: (icon_screen_rect.top + icon_screen_rect.bottom) / 2,
                },
            });
            unsafe {
                SetTimer(self.main_hwnd, ELEV_FALLBACK_TIMER_ID, 150, None);
            }
        }
        self.schedule_window_toggle_verify(PendingToggleVerify {
            hwnd: target_hwnd.0 as isize,
            expect_minimize,
            prev_fg: prev_fg_raw,
            retry_stage: 0,
            native_restore: style == WindowAnimStyle::Native,
        });
    }

    pub(super) fn schedule_window_toggle_verify(&mut self, pending: PendingToggleVerify) {
        let animating = self.window_transition_active();
        let verify_delay = if animating {
            320
        } else if pending.expect_minimize {
            90
        } else {
            280
        };
        self.pending_toggle_verify = Some(pending);
        unsafe {
            SetTimer(self.main_hwnd, WINDOW_TOGGLE_VERIFY_TIMER_ID, verify_delay, None);
        }
        if animating {
            self.wake_vsync();
        }
    }

    pub(super) fn process_pending_app_overflow_actions(&mut self) {
        let Some(pop) = &mut self.app_overflow else {
            return;
        };
        let acts = std::mem::take(&mut pop.pending_actions);
        if acts.is_empty() {
            return;
        }
        let mut need_render = false;
        for act in acts {
            match act {
                AppOverflowAction::ActivateApp {
                    entry,
                    icon_screen_rect,
                    shift,
                    ctrl,
                    run_as_admin,
                } => {
                    self.activate_taskbar_entry(
                        &entry,
                        icon_screen_rect,
                        shift,
                        ctrl,
                        run_as_admin,
                        None,
                        None,
                        false,
                    );
                    need_render = true;
                }
                AppOverflowAction::LaunchNewInstance(entry) => {
                    self.handle_entry_middle_click(&entry);
                }
                AppOverflowAction::RequestContextMenu { entry, anchor } => {
                    let is_top = self.cfg.bar_edge == BarEdge::Top;
                    self.remember_app_context_menu_entry(&entry);
                    let req = self.build_app_context_menu(&entry, anchor, is_top);
                    self.pending_cmds.push(BarCommand::ShowContextMenu(req));
                }
                AppOverflowAction::VisibilityChanged => {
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

    pub fn refresh_entries(&mut self) {
        let flashing = self.flashing.keys().copied().collect();
        self.live_windows = enumerate_live_windows(&flashing);
        stabilize_live_window_order(
            &mut self.live_windows,
            &mut self.window_order_seq,
            &mut self.next_window_order_seq,
            &mut self.window_mru_seq,
            &mut self.next_window_mru_seq,
        );
        let prune_cycle = if let Some((ref cycle_key, ref mut visited)) = self.multi_window_cycle_state {
            visited.retain(|h| self.live_windows.iter().any(|w| w.hwnd == *h));
            let group_count = self
                .bars
                .iter()
                .flat_map(|b| &b.entries)
                .find(|e| e.key == *cycle_key)
                .map(|e| e.windows.len())
                .unwrap_or(0);
            group_count < 2
        } else {
            false
        };
        if prune_cycle {
            self.multi_window_cycle_state = None;
        }
        sync_running_order(&self.pinned, &self.live_windows, &mut self.running_order);
        let scope = self.cfg.window_scope;
        let preset = self.cfg.dock_anim_preset;
        let resp = self.cfg.spring_response;
        let bounce = self.cfg.spring_bounce;
        let mut overflow_sync: Option<(usize, Vec<TaskbarEntry>)> = None;
        let apop_owner = self
            .app_overflow
            .as_ref()
            .filter(|p| p.visible)
            .and_then(|p| p.owner_bar_idx);

        for (bi, bar) in self.bars.iter_mut().enumerate() {
            if bar.drag_from.is_some() {
                continue;
            }
            let mut entries = build_taskbar_entries(
                &self.pinned,
                &self.live_windows,
                bar.mon.handle,
                bar.mon.is_primary,
                scope,
                &self.running_order,
                &self.taskbar_order,
            );
            self.native_app_order.apply_with_moves(&mut entries, &self.cfg.app_order_moves);
            if bar.entries != entries {
                bar.entries = entries;
                bar.anim.sync_len_params(bar.entries.len(), preset, resp, bounce);
                bar.needs_render = true;
            }
            if apop_owner == Some(bi) {
                let vc = bar.visible_app_count.min(bar.entries.len());
                overflow_sync = Some((bi, bar.entries[vc..].to_vec()));
            }
        }
        if let (Some((bi, rem)), Some(apop)) = (overflow_sync, &mut self.app_overflow) {
            apop.update_entries_if_visible(bi, &rem);
        }
        if !self.app_attention.is_empty() && !self.bars.is_empty() {
            let live_entry_keys: HashSet<&str> = self
                .bars
                .iter()
                .flat_map(|bar| bar.entries.iter().map(|entry| entry.key.as_str()))
                .collect();
            self.app_attention.retain_keys(|k| live_entry_keys.contains(k));
        }

        let live_hwnds: HashSet<isize> = self.live_windows.iter().map(|w| w.hwnd).collect();
        let stale_hwnds: Vec<isize> = self
            .window_icon_handles
            .keys()
            .copied()
            .filter(|h| !live_hwnds.contains(h))
            .collect();
        for h in stale_hwnds {
            self.window_icon_handles.remove(&h);
            crate::taskbar::prune_hwnd_icon_state(h);
        }

        let mut probe_pairs: Vec<(String, Option<String>)> = Vec::new();
        for win in &self.live_windows {
            if !self.window_icon_handles.contains_key(&win.hwnd) {
                self.window_icon_handles
                    .insert(win.hwnd, crate::taskbar::query_window_icon_signature(win.hwnd));
            }
            let exe_norm = crate::taskbar::normalize_icon_path_key(&win.exe_path);
            if !exe_norm.is_empty()
                && self.seen_process_starts.get(&exe_norm).copied()
                    != Some((win.pid, win.process_creation_time))
            {
                self.seen_process_starts
                    .insert(exe_norm.clone(), (win.pid, win.process_creation_time));
                let linked_lnk = self
                    .pinned
                    .iter()
                    .find(|p| crate::taskbar::normalize_icon_path_key(&p.target_exe) == exe_norm)
                    .map(|p| p.lnk_path.to_string_lossy().to_string())
                    .filter(|s| !s.is_empty());
                probe_pairs.push((win.exe_path.clone(), linked_lnk.clone()));
                if let Some(lnk) = linked_lnk {
                    probe_pairs.push((lnk, None));
                }
            }
        }
        if self.seen_process_starts.len() > 512 {
            let mut keep: HashSet<String> = self
                .live_windows
                .iter()
                .map(|w| crate::taskbar::normalize_icon_path_key(&w.exe_path))
                .collect();
            for p in &self.pinned {
                keep.insert(crate::taskbar::normalize_icon_path_key(&p.target_exe));
            }
            self.seen_process_starts.retain(|k, _| keep.contains(k));
        }
        if !probe_pairs.is_empty() {
            self.icons.probe_paths(probe_pairs);
        }
    }

    pub(super) fn check_window_icon_change(&mut self, hwnd_raw: isize) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        let tracked = self.live_windows.iter().any(|w| w.hwnd == hwnd_raw);
        if !tracked {
            return false;
        }
        let new_sig = crate::taskbar::query_window_icon_signature(hwnd_raw);
        let prev_sig = self.window_icon_handles.get(&hwnd_raw).copied();
        if prev_sig == Some(new_sig) {
            return false;
        }
        self.window_icon_handles.insert(hwnd_raw, new_sig);
        if new_sig != (0, 0) {
            crate::taskbar::mark_hwnd_dynamic_icon(hwnd_raw);
        }
        crate::taskbar::bump_hwnd_icon_revision(hwnd_raw);
        for entry in self.bars.iter().flat_map(|b| &b.entries) {
            if entry.windows.iter().any(|w| w.hwnd == hwnd_raw) {
                crate::taskbar::bump_key_icon_revision(&entry.key);
                if !entry.icon_source.is_empty() {
                    crate::taskbar::bump_path_icon_revision(&entry.icon_source);
                }
            }
        }
        true
    }

    pub(super) fn sync_cached_app_state(&mut self, foreground: Option<HWND>) {
        let mut changed = false;
        for win in &mut self.live_windows {
            let hwnd = HWND(win.hwnd as *mut _);
            let active = foreground.map_or(win.is_active, |fg| unsafe {
                crate::native::hwnd_matches_target_or_owned(fg, hwnd)
            });
            let flashing = self.flashing.contains_key(&win.hwnd);
            changed |= win.is_active != active || win.is_flashing != flashing;
            win.is_active = active;
            win.is_flashing = flashing;
        }
        if !changed {
            return;
        }
        let states: HashMap<_, _> = self.live_windows
            .iter()
            .map(|win| (win.hwnd, (win.is_active, win.is_flashing)))
            .collect();
        let overflow_owner = self.app_overflow
            .as_ref()
            .filter(|p| p.visible)
            .and_then(|p| p.owner_bar_idx);
        for (index, bar) in self.bars.iter_mut().enumerate() {
            if bar.drag_from.is_some() {
                continue;
            }
            let mut dirty = false;
            for entry in &mut bar.entries {
                for win in &mut entry.windows {
                    let (active, flashing) = states.get(&win.hwnd).copied().unwrap_or_default();
                    dirty |= win.is_active != active || win.is_flashing != flashing;
                    win.is_active = active;
                    win.is_flashing = flashing;
                }
                entry.any_active = entry.windows.iter().any(|win| win.is_active);
                entry.any_flashing = entry.windows.iter().any(|win| win.is_flashing);
            }
            if dirty {
                bar.needs_render = true;
                if overflow_owner == Some(index) {
                    if let Some(popup) = &mut self.app_overflow {
                        let visible = bar.visible_app_count.min(bar.entries.len());
                        popup.update_entries_if_visible(index, &bar.entries[visible..]);
                    }
                }
            }
        }
        if !self.is_animating {
            self.render_dirty_bars();
        }
    }

    pub(super) fn is_transient_tray_or_menu_hwnd(&self, hwnd: HWND) -> bool {
        if hwnd.0.is_null() {
            return false;
        }
        unsafe {
            let visible = IsWindowVisible(hwnd).as_bool();
            let mut rc = RECT::default();
            let (width, height) = if GetWindowRect(hwnd, &mut rc).is_ok() {
                (rc.right - rc.left, rc.bottom - rc.top)
            } else {
                (0, 0)
            };
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let mut cls = [0u16; 96];
            let clen = GetClassNameW(hwnd, &mut cls).max(0) as usize;
            let cname = String::from_utf16_lossy(&cls[..clen]);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let recent_tray_rclick_same_pid = self
                .last_tray_rclick
                .is_some_and(|(p, at)| p != 0 && p == pid && at.elapsed() <= Duration::from_millis(2500));
            should_ignore_foreground_for_ime(
                visible,
                width,
                height,
                style,
                ex_style,
                &cname,
                recent_tray_rclick_same_pid,
            )
        }
    }

    pub(super) fn note_window_foreground(&mut self, foreground: HWND, was_flashing: bool, rude_activated: bool) {
        let is_chrome = self.is_bar_chrome_hwnd(foreground);
        let external = if is_chrome { HWND::default() } else { foreground };
        self.observe_window_transition_foreground(external);
        if !external.0.is_null() {
            let hwnd = foreground.0 as isize;
            let transient_tray_menu = self.is_transient_tray_or_menu_hwnd(foreground);
            let matches_window = |raw| unsafe {
                crate::native::hwnd_matches_target_or_owned(foreground, HWND(raw as *mut _))
            };
            if let Some(animator) = &mut self.win_anim {
                animator.invalidate_snapshot_for(hwnd);
                for win in &self.live_windows {
                    if win.hwnd != hwnd && matches_window(win.hwnd) {
                        animator.invalidate_snapshot_for(win.hwnd);
                    }
                }
            }
            let mut attention_changed = false;
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(foreground, Some(&mut pid));
            }
            let fg_exe = crate::native::window_exe_name(foreground).unwrap_or_default();
            let now = Instant::now();
            let mut matched_entry_key: Option<String> = None;
            let _ = self.flashing.remove(&hwnd);
            for win in &self.live_windows {
                if win.hwnd != hwnd && matches_window(win.hwnd) {
                    let _ = self.flashing.remove(&win.hwnd);
                }
            }
            for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
                let matched = entry.windows.iter().any(|win| {
                    matches_window(win.hwnd) || (pid != 0 && win.pid == pid)
                }) || entry.pinned.as_ref().is_some_and(|pin| {
                    !fg_exe.is_empty() && exe_paths_or_stems_match(&fg_exe, "", &pin.target_exe)
                });
                if matched {
                    if matched_entry_key.is_none() {
                        matched_entry_key = Some(entry.key.clone());
                    }
                    for win in &entry.windows {
                        let _ = self.flashing.remove(&win.hwnd);
                    }
                    if self.app_attention.contains(&entry.key) {
                        attention_changed |= self.app_attention.remove(&entry.key);
                    }
                }
            }
            update_pending_launch_on_foreground(
                &mut self.pending_launch_target,
                now,
                matched_entry_key.as_deref(),
                &fg_exe,
            );
            if !self.tray_attention.is_empty() {
                for icon in self.tray_promoted.iter().chain(&self.tray_overflow_list) {
                    let matched = (pid != 0 && icon.owner_pid == pid)
                        || (!fg_exe.is_empty()
                            && exe_paths_or_stems_match(&icon.exe_path, &icon.exe_name, &fg_exe));
                    if matched {
                        attention_changed |= self.tray_attention.remove(&icon.key);
                    }
                }
            }
            if attention_changed {
                self.wake_vsync();
            }
            if !transient_tray_menu {
                self.bump_window_mru(hwnd);
                let extra_mru: Vec<isize> = self
                    .live_windows
                    .iter()
                    .filter(|win| win.hwnd != hwnd && matches_window(win.hwnd))
                    .map(|win| win.hwnd)
                    .collect();
                for mh in extra_mru {
                    self.bump_window_mru(mh);
                }
                if self
                    .multi_window_cycle_state
                    .as_ref()
                    .is_some_and(|(k, _)| matched_entry_key.as_deref() != Some(k.as_str()))
                {
                    self.multi_window_cycle_state = None;
                }
                let now = Instant::now();
                let changed = self.last_external_fg.is_none_or(|(previous, _)| previous != hwnd);
                self.last_external_fg = Some((hwnd, now));
                if changed {
                    self.last_app_switch_at = Some(now);
                    for bar in &mut self.bars {
                        bar.backdrop_resample_requested = true;
                    }
                    notify_ime_foreground_changed(Some(foreground));
                }
                let any_fs_bar_hidden = self
                    .bars
                    .iter()
                    .any(|b| b.hidden_for_fullscreen || b.pre_hidden_for_fullscreen_until.is_some());
                if changed || rude_activated || is_remote_desktop_window(foreground) || any_fs_bar_hidden {
                    let _ = self.sync_fullscreen_visibility_ex(rude_activated, true);
                }
            }
            self.sync_cached_app_state(Some(foreground));
        } else {
            let _ = self.sync_fullscreen_visibility_ex(false, false);
            if was_flashing {
                self.sync_cached_app_state(None);
            }
        }
    }

    pub(super) fn app_switch_is_settling(&self) -> bool {
        self.window_transition_active()
            || self.last_app_switch_at.is_some_and(|at| at.elapsed() < APP_SWITCH_SETTLE_TIME)
    }

    pub(super) fn queue_window_list_refresh(&mut self) {
        if !self.window_list_refresh_queued {
            self.window_list_refresh_queued =
                unsafe { SetTimer(self.main_hwnd, FOLLOWUP_REFRESH_TIMER_ID, 250, None) } != 0;
        }
    }

    pub(super) fn redraw_changed_window_metadata(&self, hwnd_raw: isize) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;

        let hwnd = HWND(hwnd_raw as *mut _);
        let Some(win) = self.live_windows.iter().find(|win| win.hwnd == hwnd_raw) else {
            return !hwnd.0.is_null();
        };
        unsafe {
            let mut title = [0u16; 256];
            let len = GetWindowTextW(hwnd, &mut title).max(0) as usize;
            win.monitor_handle != MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize
                || !win.title.encode_utf16().eq(title[..len].iter().copied())
        }
    }

    pub fn render_all(&mut self) {
        for idx in 0..self.bars.len() {
            self.render_bar(idx);
        }
        self.validate_active_tray_drags(true);
    }

    pub fn render_dirty_bars(&mut self) {
        let mut rendered = false;
        for idx in 0..self.bars.len() {
            let bar = &self.bars[idx];
            if !bar.hidden_for_fullscreen
                && !bar.auto_hidden
                && bar.pre_hidden_for_fullscreen_until.is_none()
                && (bar.needs_render
                    || !bar.first_frame_presented
                    || bar.surface.needs_recover_redraw
                    || bar.present_gen != bar.surface.device_generation)
            {
                self.render_bar(idx);
                rendered = true;
            }
        }
        if rendered {
            self.validate_active_tray_drags(true);
        }
    }

    pub(super) fn tray_host_bar_idx(&self) -> Option<usize> {
        self.bars
            .iter()
            .position(|b| self.cfg.tray_scope.visible_on(b.mon.is_primary))
    }

    pub(super) fn compute_bar_layout(&self, bar: &BarViewState, right_reserve_x: f32) -> BarAppsLayout {
        let cap_x = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
        let bar_h = bar.bar_h as f32 / bar.scale;
        let min_left = if self.cfg.bar_style == BarStyle::FloatingDock {
            cap_x + compute_dock_side_padding(self.cfg.dock_padding, self.cfg.dock_corner_radius, bar_h)
        } else {
            10.0
        };
        compute_bar_apps_layout_in(
            bar.entries.len(),
            bar.ov_w as f32 / bar.scale,
            min_left,
            right_reserve_x,
            self.cfg.effective_show_search(bar.mon.is_primary),
            self.cfg.effective_show_task_view(bar.mon.is_primary),
            self.cfg.icon_align,
            self.cfg.icon_size,
            self.cfg.icon_gap,
            self.cfg.overflow_mode,
        )
    }
}
