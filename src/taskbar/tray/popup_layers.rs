use super::*;

pub(super) unsafe fn owner_pid_for_hwnd(owner_hwnd: isize) -> u32 {
    if owner_hwnd == 0 {
        return 0;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(HWND(owner_hwnd as *mut _), Some(&mut pid));
    pid
}

pub fn snapshot_tray_owner_popups(owner_hwnd: isize) -> HashSet<isize> {
    let pid = unsafe { owner_pid_for_hwnd(owner_hwnd) };
    if pid == 0 {
        return HashSet::new();
    }
    unsafe { snapshot_process_popups(HWND::default(), pid) }
}

pub(super) unsafe fn find_matching_owner_hover_popup(
    owner_hwnd: isize,
    pre_existing: &HashSet<isize>,
    cursor_check: Option<POINT>,
    anchor_check: Option<POINT>,
) -> Option<HWND> {
    let pid = owner_pid_for_hwnd(owner_hwnd);
    if pid == 0 {
        return None;
    }
    struct HoverCtx<'a> {
        pid: u32,
        pre_existing: &'a HashSet<isize>,
        cursor_check: Option<POINT>,
        anchor_check: Option<POINT>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut HoverCtx<'_>);
        if w.0.is_null()
            || ctx.pre_existing.contains(&(w.0 as isize))
            || !IsWindowVisible(w).as_bool()
            || IsIconic(w).as_bool()
        {
            return BOOL(1);
        }
        let mut wpid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut wpid));
        if wpid != ctx.pid {
            return BOOL(1);
        }
        let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
        let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
        let mut cls = [0u16; 64];
        let clen = GetClassNameW(w, &mut cls);
        let cname = String::from_utf16_lossy(&cls[..clen as usize]);
        let mut rc = RECT::default();
        if GetWindowRect(w, &mut rc).is_err() {
            return BOOL(1);
        }
        let maximized = IsZoomed(w).as_bool();
        let work_area = monitor_work_area_for_rect(rc);
        if !is_tray_popup_window_style_and_bounds(
            style,
            ex,
            maximized,
            rc,
            work_area,
            &cname,
            false,
        ) {
            return BOOL(1);
        }
        if let Some(pt) = ctx.anchor_check {
            if !point_near_tray_rect(pt, rc, 96) || crate::native::is_window_cloaked_native(w) {
                return BOOL(1);
            }
        }
        if let Some(pt) = ctx.cursor_check {
            if point_near_tray_rect(pt, rc, 8) {
                ctx.found = Some(w);
                return BOOL(0);
            }
            return BOOL(1);
        }
        ctx.found = Some(w);
        BOOL(0)
    }
    let mut ctx = HoverCtx {
        pid,
        pre_existing,
        cursor_check,
        anchor_check,
        found: None,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut HoverCtx<'_> as isize));
    ctx.found
}

pub fn find_new_tray_owner_popup(owner_hwnd: isize, pre_existing: &HashSet<isize>) -> Option<HWND> {
    unsafe { find_matching_owner_hover_popup(owner_hwnd, pre_existing, None, None) }
}

pub fn cursor_inside_tray_owner_popup(
    owner_hwnd: isize,
    pre_existing: &HashSet<isize>,
    pt: POINT,
) -> bool {
    unsafe { find_matching_owner_hover_popup(owner_hwnd, pre_existing, Some(pt), None).is_some() }
}

pub(super) fn point_near_tray_rect(point: POINT, rect: RECT, margin: i32) -> bool {
    point.x >= rect.left.saturating_sub(margin)
        && point.x < rect.right.saturating_add(margin)
        && point.y >= rect.top.saturating_sub(margin)
        && point.y < rect.bottom.saturating_add(margin)
}

pub(super) struct PendingTrayClickLayer {
    entry: TrayIconEntry,
    owner_hwnd: isize,
    pid: u32,
    tid: u32,
    exe_dir_lower: String,
    anchor: POINT,
    pre_existing: HashSet<isize>,
    pre_existing_visible_windows: HashSet<isize>,
    is_right_click: bool,
    was_double_click: bool,
    allow_dblclk_escalation: bool,
    escalated_dblclk: bool,
    foreground_nudged: bool,
    requested_at: Instant,
}

pub(super) struct ActiveTrayPopupLayer {
    hwnd: HWND,
    pid: u32,
    tid: u32,
    restore_non_topmost: bool,
    allow_tooltips: bool,
}

#[derive(Default)]
pub(super) struct TrayPopupLayers {
    click: Option<PendingTrayClickLayer>,
    active: Vec<ActiveTrayPopupLayer>,
}

thread_local! {
    pub(super) static TRAY_POPUP_LAYERS: std::cell::RefCell<TrayPopupLayers> =
        std::cell::RefCell::new(TrayPopupLayers::default());
}

pub(super) fn app_install_dir_lower(exe_path: &str) -> String {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Some(parent) = std::path::Path::new(trimmed).parent() else {
        return String::new();
    };
    let dir_l = parent.to_string_lossy().to_ascii_lowercase();
    if dir_l.ends_with("\\windows")
        || dir_l.contains("\\windows\\system32")
        || dir_l.contains("\\windows\\syswow64")
    {
        return String::new();
    }
    dir_l
}

pub(super) unsafe fn process_exe_dir_matches(pid: u32, exe_dir_lower: &str) -> bool {
    if pid == 0 || exe_dir_lower.is_empty() {
        return false;
    }
    let Ok(proc_handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return false;
    };
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        proc_handle,
        PROCESS_NAME_WIN32,
        windows::core::PWSTR(buf.as_mut_ptr()),
        &mut len,
    )
    .is_ok();
    let _ = windows::Win32::Foundation::CloseHandle(proc_handle);
    if !ok || len == 0 {
        return false;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    app_install_dir_lower(&full) == exe_dir_lower
}

pub(crate) fn is_activatable_tray_window_geometry(
    ex_style: u32,
    width: i32,
    height: i32,
    class_name: &str,
) -> bool {
    if width < 60 || height < 40 {
        return false;
    }
    if (ex_style & WS_EX_NOACTIVATE.0) != 0 {
        return false;
    }
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
        return false;
    }
    if matches!(
        class_name,
        "#32768"
            | "tooltips_class32"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Progman"
            | "WorkerW"
    ) || class_name.starts_with("Batten") || class_name.starts_with("FluentBar")
    {
        return false;
    }
    true
}

pub(super) unsafe fn is_activatable_tray_app_window(w: HWND) -> bool {
    if w.0.is_null()
        || !IsWindowVisible(w).as_bool()
        || IsIconic(w).as_bool()
        || crate::native::is_window_cloaked_native(w)
    {
        return false;
    }
    let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
    let mut rc = RECT::default();
    if GetWindowRect(w, &mut rc).is_err() {
        return false;
    }
    let mut cls = [0u16; 64];
    let clen = GetClassNameW(w, &mut cls);
    let cname = if clen > 0 {
        String::from_utf16_lossy(&cls[..clen as usize])
    } else {
        String::new()
    };
    is_activatable_tray_window_geometry(ex, rc.right - rc.left, rc.bottom - rc.top, &cname)
}

pub(super) unsafe fn snapshot_process_visible_top_windows(owner_pid: u32, exe_dir_lower: &str) -> HashSet<isize> {
    let set = HashSet::new();
    if owner_pid == 0 {
        return set;
    }
    struct WinSnapCtx<'a> {
        owner_pid: u32,
        own_pid: u32,
        exe_dir_lower: &'a str,
        pid_cache: HashMap<u32, bool>,
        set: HashSet<isize>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut WinSnapCtx<'_>);
        if w.0.is_null() || !is_activatable_tray_app_window(w) {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == ctx.owner_pid {
            ctx.set.insert(w.0 as isize);
        } else if pid != 0 && pid != ctx.own_pid {
            let matches = *ctx
                .pid_cache
                .entry(pid)
                .or_insert_with(|| process_exe_dir_matches(pid, ctx.exe_dir_lower));
            if matches {
                ctx.set.insert(w.0 as isize);
            }
        }
        BOOL(1)
    }
    let mut ctx = WinSnapCtx {
        owner_pid,
        own_pid: std::process::id(),
        exe_dir_lower,
        pid_cache: HashMap::new(),
        set,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut WinSnapCtx<'_> as isize));
    ctx.set
}

pub(super) unsafe fn find_newly_shown_process_window(
    owner_pid: u32,
    exe_dir_lower: &str,
    pre_existing: &HashSet<isize>,
) -> Option<HWND> {
    if owner_pid == 0 {
        return None;
    }
    struct NewWinCtx<'a> {
        owner_pid: u32,
        own_pid: u32,
        exe_dir_lower: &'a str,
        pre_existing: &'a HashSet<isize>,
        pid_cache: HashMap<u32, bool>,
        exact_found: Option<HWND>,
        sibling_found: Option<HWND>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut NewWinCtx<'_>);
        if w.0.is_null()
            || ctx.pre_existing.contains(&(w.0 as isize))
            || !is_activatable_tray_app_window(w)
        {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == ctx.owner_pid {
            ctx.exact_found = Some(w);
            return BOOL(0);
        }
        if pid != 0 && pid != ctx.own_pid && ctx.sibling_found.is_none() {
            let matches = *ctx
                .pid_cache
                .entry(pid)
                .or_insert_with(|| process_exe_dir_matches(pid, ctx.exe_dir_lower));
            if matches {
                ctx.sibling_found = Some(w);
            }
        }
        BOOL(1)
    }
    let mut ctx = NewWinCtx {
        owner_pid,
        own_pid: std::process::id(),
        exe_dir_lower,
        pre_existing,
        pid_cache: HashMap::new(),
        exact_found: None,
        sibling_found: None,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut NewWinCtx<'_> as isize));
    ctx.exact_found.or(ctx.sibling_found)
}

pub(crate) fn clear_pending_tray_click_layer() {
    TRAY_POPUP_LAYERS.with(|layers| {
        if let Ok(mut layers) = layers.try_borrow_mut() {
            layers.click = None;
        }
    });
}

pub(super) fn begin_tray_click_layer(entry: &TrayIconEntry, anchor: POINT, msg: u32) {
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(HWND(entry.owner_hwnd as *mut _), Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() {
        return;
    }
    let exe_dir_lower = app_install_dir_lower(&entry.exe_path);
    let pre_existing = snapshot_tray_owner_popups(entry.owner_hwnd);
    let pre_existing_visible_windows =
        unsafe { snapshot_process_visible_top_windows(pid, &exe_dir_lower) };
    TRAY_POPUP_LAYERS.with(|layers| {
        let Ok(mut layers) = layers.try_borrow_mut() else {
            return;
        };
        layers.click = Some(PendingTrayClickLayer {
            entry: entry.clone(),
            owner_hwnd: entry.owner_hwnd,
            pid,
            tid,
            exe_dir_lower,
            anchor,
            pre_existing,
            pre_existing_visible_windows,
            is_right_click: msg == WM_RBUTTONUP,
            was_double_click: matches!(msg, WM_LBUTTONDBLCLK | WM_MBUTTONDBLCLK),
            allow_dblclk_escalation: tray_click_allows_dblclk_escalation(msg),
            escalated_dblclk: false,
            foreground_nudged: false,
            requested_at: Instant::now(),
        });
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn should_escalate_tray_single_click_to_dblclk(
    version: u32,
    is_right_click: bool,
    was_double_click: bool,
    already_escalated: bool,
    had_pre_existing_visible_window: bool,
    has_visible_window_now: bool,
    has_popup_now: bool,
    fg_is_target_pid: bool,
    fg_is_null_or_bar_or_prev: bool,
) -> bool {
    version == 0
        && !is_right_click
        && !was_double_click
        && !already_escalated
        && !had_pre_existing_visible_window
        && !has_visible_window_now
        && !has_popup_now
        && !fg_is_target_pid
        && fg_is_null_or_bar_or_prev
}

pub(crate) fn is_tray_popup_layer(hwnd: HWND) -> bool {
    TRAY_POPUP_LAYERS.with(|layers| {
        layers.try_borrow().is_ok_and(|layers| layers.active.iter().any(|p| p.hwnd == hwnd))
    })
}

pub(super) const TRAY_POPUP_Z_FLAGS: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(
    SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0 | SWP_ASYNCWINDOWPOS.0,
);

pub(super) unsafe fn is_topmost(hwnd: HWND) -> bool {
    GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
}

pub(super) unsafe fn tray_popup_is_covered(hwnd: HWND, is_bar_layer: &impl Fn(HWND) -> bool) -> bool {
    let mut popup_rect = RECT::default();
    if GetWindowRect(hwnd, &mut popup_rect).is_err() {
        return false;
    }
    let mut preceding = hwnd;
    for _ in 0..128 {
        preceding = GetWindow(preceding, GW_HWNDPREV).unwrap_or_default();
        if preceding.0.is_null() {
            break;
        }
        if is_bar_layer(preceding) && IsWindowVisible(preceding).as_bool() {
            let mut rect = RECT::default();
            let mut intersection = RECT::default();
            if GetWindowRect(preceding, &mut rect).is_ok()
                && windows::Win32::Graphics::Gdi::IntersectRect(&mut intersection, &popup_rect, &rect)
                    .as_bool()
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn should_nudge_tray_click_foreground(
    is_right_click: bool,
    fg_is_null: bool,
    fg_is_bar_layer: bool,
    fg_matches_prev_external: bool,
) -> bool {
    !is_right_click && (fg_is_null || fg_is_bar_layer || fg_matches_prev_external)
}

pub(super) fn prepare_tray_click_before_overflow_hide(overflow_hwnd: HWND) -> bool {
    let mut escalate: Option<(TrayIconEntry, POINT)> = None;
    TRAY_POPUP_LAYERS.with(|layers| {
        let Ok(mut layers) = layers.try_borrow_mut() else {
            return;
        };
        let layers_ref = &mut *layers;
        let active_layers = &layers_ref.active;
        let Some(click) = layers_ref.click.as_mut() else {
            return;
        };
        if click.is_right_click || click.pid == 0 {
            return;
        }
        unsafe {
            let _ = AllowSetForegroundWindow(click.pid);
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let new_win = find_newly_shown_process_window(
                click.pid,
                &click.exe_dir_lower,
                &click.pre_existing_visible_windows,
            );
            if let Some(target) = new_win {
                if !click.is_right_click && !click.foreground_nudged {
                    let _ = SetForegroundWindow(target);
                    click.foreground_nudged = true;
                }
                return;
            }
            let popup_now = find_external_tray_popup(
                HWND::default(),
                click.pid,
                click.tid,
                click.owner_hwnd,
                &click.pre_existing,
            )
            .or_else(|| {
                find_matching_owner_hover_popup(
                    click.owner_hwnd,
                    &click.pre_existing,
                    None,
                    Some(click.anchor),
                )
            });
            let fg = GetForegroundWindow();
            let mut fg_pid = 0u32;
            if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            }
            let fg_is_target =
                fg_pid == click.pid || process_exe_dir_matches(fg_pid, &click.exe_dir_lower);
            let fg_allows = fg.0.is_null()
                || fg == overflow_hwnd
                || active_layers.iter().any(|p| p.hwnd == fg)
                || fg_pid == std::process::id();
            if click.allow_dblclk_escalation
                && should_escalate_tray_single_click_to_dblclk(
                    click.entry.version,
                    click.is_right_click,
                    click.was_double_click,
                    click.escalated_dblclk,
                    !click.pre_existing_visible_windows.is_empty(),
                    false,
                    popup_now.is_some(),
                    fg_is_target,
                    fg_allows,
                )
            {
                click.escalated_dblclk = true;
                click.requested_at = Instant::now();
                click.foreground_nudged = false;
                escalate = Some((click.entry.clone(), click.anchor));
            }
        }
    });
    if let Some((entry, anchor)) = escalate {
        forward_tray_mouse_inner(&entry, WM_LBUTTONDBLCLK, anchor, false);
        true
    } else {
        false
    }
}

pub(crate) fn sync_tray_popup_layers(
    enabled: bool,
    hover: Option<(isize, POINT, &HashSet<isize>)>,
    prev_external_fg: Option<HWND>,
    overflow_open_idle: bool,
    is_bar_layer: impl Fn(HWND) -> bool,
) {
    TRAY_POPUP_LAYERS.with(|layers| {
        let Ok(mut layers) = layers.try_borrow_mut() else {
            return;
        };
        let mut activate_target: Option<HWND> = None;
        layers.active.retain(|popup| unsafe {
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(popup.hwnd, Some(&mut pid));
            if pid != popup.pid || tid != popup.tid {
                return false;
            }
            let still_popup = is_classic_tray_menu(popup.hwnd)
                || is_candidate_tray_popup_with_tooltips(
                    popup.hwnd,
                    HWND::default(),
                    popup.pid,
                    !popup.allow_tooltips,
                );
            if enabled
                && still_popup
                && IsWindowVisible(popup.hwnd).as_bool()
                && !crate::native::is_window_cloaked_native(popup.hwnd)
            {
                if tray_popup_is_covered(popup.hwnd, &is_bar_layer) {
                    let _ = SetWindowPos(popup.hwnd, HWND_TOPMOST, 0, 0, 0, 0, TRAY_POPUP_Z_FLAGS);
                }
                return true;
            }
            if popup.restore_non_topmost {
                let owner = GetWindow(popup.hwnd, GW_OWNER).unwrap_or_default();
                // A newly topmost owner requires its popup to stay topmost too.
                if owner.0.is_null() || !is_topmost(owner) {
                    let _ = SetWindowPos(popup.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, TRAY_POPUP_Z_FLAGS);
                }
            }
            false
        });

        if !enabled {
            layers.click = None;
            return;
        }
        if layers
            .click
            .as_ref()
            .is_some_and(|click| click.requested_at.elapsed() >= Duration::from_millis(2500))
        {
            layers.click = None;
        }
        let click_hwnd = layers.click.as_ref().and_then(|click| unsafe {
            find_external_tray_popup(
                HWND::default(),
                click.pid,
                click.tid,
                click.owner_hwnd,
                &click.pre_existing,
            )
            .or_else(|| {
                find_matching_owner_hover_popup(
                    click.owner_hwnd,
                    &click.pre_existing,
                    None,
                    Some(click.anchor),
                )
            })
        });
        let hover_hwnd = hover.and_then(|(owner_hwnd, anchor, before)| unsafe {
            find_matching_owner_hover_popup(owner_hwnd, before, None, Some(anchor))
        });

        for (hwnd, allow_tooltips) in [(click_hwnd, false), (hover_hwnd, true)] {
            let Some(hwnd) = hwnd else {
                continue;
            };
            unsafe {
                let mut pid = 0;
                let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == 0
                    || pid == std::process::id()
                    || crate::native::is_window_cloaked_native(hwnd)
                {
                    continue;
                }
                if layers.active.iter().any(|p| p.hwnd == hwnd) {
                    continue;
                }
                let was_topmost = is_topmost(hwnd);
                if tray_popup_is_covered(hwnd, &is_bar_layer) {
                    if SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, TRAY_POPUP_Z_FLAGS).is_ok() {
                        layers.active.push(ActiveTrayPopupLayer {
                            hwnd,
                            pid,
                            tid,
                            restore_non_topmost: !was_topmost,
                            allow_tooltips,
                        });
                    }
                } else if was_topmost {
                    layers.active.push(ActiveTrayPopupLayer {
                        hwnd,
                        pid,
                        tid,
                        restore_non_topmost: false,
                        allow_tooltips,
                    });
                }
            }
        }

        let mut exposed_escalate: Option<(TrayIconEntry, POINT)> = None;
        let has_popup_now = click_hwnd.is_some();
        if !overflow_open_idle {
            if let Some(click) = layers.click.as_mut() {
                if !click.foreground_nudged {
                    unsafe {
                        let fg = GetForegroundWindow();
                        let mut fg_pid = 0u32;
                        if !fg.0.is_null() {
                            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                        }
                        let fg_matches_prev_external =
                            !fg.0.is_null() && prev_external_fg.is_some_and(|p| p == fg);
                        let fg_is_target =
                            fg_pid == click.pid || process_exe_dir_matches(fg_pid, &click.exe_dir_lower);
                        if fg_is_target {
                            click.foreground_nudged = true;
                        } else if let Some(target) = find_newly_shown_process_window(
                            click.pid,
                            &click.exe_dir_lower,
                            &click.pre_existing_visible_windows,
                        ) {
                            if should_nudge_tray_click_foreground(
                                click.is_right_click,
                                fg.0.is_null(),
                                is_bar_layer(fg),
                                fg_matches_prev_external,
                            ) {
                                activate_target = Some(target);
                                click.foreground_nudged = true;
                            }
                        } else if click.requested_at.elapsed() >= Duration::from_millis(450) {
                            let fg_allows = fg.0.is_null() || is_bar_layer(fg) || fg_matches_prev_external;
                            if click.allow_dblclk_escalation
                                && should_escalate_tray_single_click_to_dblclk(
                                    click.entry.version,
                                    click.is_right_click,
                                    click.was_double_click,
                                    click.escalated_dblclk,
                                    !click.pre_existing_visible_windows.is_empty(),
                                    false,
                                    has_popup_now,
                                    false,
                                    fg_allows,
                                )
                            {
                                click.escalated_dblclk = true;
                                click.requested_at = Instant::now();
                                exposed_escalate = Some((click.entry.clone(), click.anchor));
                            }
                        }
                    }
                }
            }
        }
        drop(layers);
        if let Some(target) = activate_target {
            let _ = crate::native::force_activate_window(target);
        }
        if let Some((entry, anchor)) = exposed_escalate {
            forward_tray_mouse_inner(&entry, WM_LBUTTONDBLCLK, anchor, false);
        }
    });
}


pub(super) unsafe fn monitor_work_area_for_rect(rc: RECT) -> Option<RECT> {
    let hmon = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
    if hmon.0.is_null() {
        return None;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(hmon, &mut mi).as_bool().then_some(mi.rcWork)
}

pub(crate) fn is_tray_popup_window_style_and_bounds(
    style: u32,
    ex_style: u32,
    maximized: bool,
    rect: RECT,
    work_area: Option<RECT>,
    class_name: &str,
    exclude_tooltips: bool,
) -> bool {
    if rect.right <= rect.left || rect.bottom <= rect.top {
        return false;
    }
    if (style & WS_POPUP.0) == 0 || (ex_style & WS_EX_APPWINDOW.0) != 0 {
        return false;
    }
    if maximized || (style & WS_MAXIMIZE.0) != 0 {
        return false;
    }
    let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0;
    let has_min_max_box = (style & (WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0)) != 0;
    let has_resizable_sysmenu =
        (style & WS_THICKFRAME.0) != 0 && (style & WS_SYSMENU.0) != 0;
    if !is_tool_window && (has_caption || has_min_max_box || has_resizable_sysmenu) {
        return false;
    }
    if let Some(work) = work_area {
        let work_w = work.right - work.left;
        let work_h = work.bottom - work.top;
        let win_w = rect.right - rect.left;
        let win_h = rect.bottom - rect.top;
        if work_w > 0 && work_h > 0 && win_w * 4 >= work_w * 3 && win_h * 4 >= work_h * 3 {
            return false;
        }
    }
    if (exclude_tooltips && class_name.eq_ignore_ascii_case("tooltips_class32"))
        || class_name.eq_ignore_ascii_case("Shell_TrayWnd")
        || class_name.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
        || class_name.eq_ignore_ascii_case("Progman")
        || class_name.eq_ignore_ascii_case("WorkerW")
        || class_name.eq_ignore_ascii_case("BattenTooltip")
        || class_name.eq_ignore_ascii_case("BattenTrayOverflow")
        || class_name.eq_ignore_ascii_case("FluentBarOverlay")
        || class_name.eq_ignore_ascii_case("BattenBackdrop")
    {
        return false;
    }
    true
}

pub(super) unsafe fn is_candidate_tray_popup_with_tooltips(
    w: HWND,
    pop_hwnd: HWND,
    owner_pid: u32,
    exclude_tooltips: bool,
) -> bool {
    if w.0.is_null()
        || w == pop_hwnd
        || !IsWindowVisible(w).as_bool()
        || IsIconic(w).as_bool()
    {
        return false;
    }
    if owner_pid != 0 {
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid != owner_pid {
            return false;
        }
    }
    let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
    let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
    let mut cls = [0u16; 64];
    let clen = GetClassNameW(w, &mut cls);
    let cname = String::from_utf16_lossy(&cls[..clen as usize]);
    let mut rc = RECT::default();
    if GetWindowRect(w, &mut rc).is_err() {
        return false;
    }
    let maximized = IsZoomed(w).as_bool();
    let work_area = monitor_work_area_for_rect(rc);
    is_tray_popup_window_style_and_bounds(
        style,
        ex,
        maximized,
        rc,
        work_area,
        &cname,
        exclude_tooltips,
    )
}

pub(super) unsafe fn is_candidate_tray_popup(w: HWND, pop_hwnd: HWND, owner_pid: u32) -> bool {
    is_candidate_tray_popup_with_tooltips(w, pop_hwnd, owner_pid, true)
}

pub(super) unsafe fn snapshot_process_popups(pop_hwnd: HWND, owner_pid: u32) -> HashSet<isize> {
    let set = HashSet::new();
    if owner_pid == 0 {
        return set;
    }
    struct SnapCtx {
        pop_hwnd: HWND,
        owner_pid: u32,
        set: HashSet<isize>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut SnapCtx);
        if is_candidate_tray_popup(w, ctx.pop_hwnd, ctx.owner_pid) {
            ctx.set.insert(w.0 as isize);
        } else if !w.0.is_null() && w != ctx.pop_hwnd && IsWindowVisible(w).as_bool() {
            let mut cls = [0u16; 16];
            let clen = GetClassNameW(w, &mut cls);
            if clen > 0 && String::from_utf16_lossy(&cls[..clen as usize]) == "#32768" {
                let mut mpid = 0u32;
                GetWindowThreadProcessId(w, Some(&mut mpid));
                let owner = GetWindow(w, GW_OWNER).unwrap_or_default();
                let mut opid = 0u32;
                if !owner.0.is_null() {
                    GetWindowThreadProcessId(owner, Some(&mut opid));
                }
                if mpid == ctx.owner_pid || opid == ctx.owner_pid {
                    ctx.set.insert(w.0 as isize);
                }
            }
        }
        BOOL(1)
    }
    let mut ctx = SnapCtx {
        pop_hwnd,
        owner_pid,
        set,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut SnapCtx as isize));
    ctx.set
}

pub(super) unsafe fn is_owner_classic_menu(owner_tid: u32, owner_hwnd: isize) -> bool {
    if owner_tid == 0 || owner_hwnd == 0 {
        return false;
    }
    let mut gti = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if GetGUIThreadInfo(owner_tid, &mut gti).is_ok() {
        let in_menu = (gti.flags.0 & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0)) != 0;
        return in_menu && gti.hwndMenuOwner.0 as isize == owner_hwnd;
    }
    false
}

pub(super) unsafe fn is_classic_tray_menu(hwnd: HWND) -> bool {
    let mut class = [0u16; 16];
    let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
    class[..len].iter().copied().eq("#32768".encode_utf16())
}

pub(super) unsafe fn find_external_tray_popup(
    pop_hwnd: HWND,
    owner_pid: u32,
    owner_tid: u32,
    owner_hwnd: isize,
    pre_existing: &HashSet<isize>,
) -> Option<HWND> {
    if owner_pid == 0 {
        return None;
    }
    let has_owner_identity = owner_tid != 0 || owner_hwnd != 0;
    let matches_owner = |w: HWND, tid: u32, allow_classic_menu: bool| -> bool {
        if !has_owner_identity {
            return true;
        }
        let owner = GetWindow(w, GW_OWNER).unwrap_or_default().0 as isize;
        if owner_hwnd != 0 {
            if owner == owner_hwnd {
                return true;
            }
            if owner == 0 && owner_tid != 0 && tid == owner_tid {
                return !allow_classic_menu || is_owner_classic_menu(owner_tid, owner_hwnd);
            }
            return false;
        }
        owner_tid != 0 && tid == owner_tid
    };

    let fg = GetForegroundWindow();
    if !fg.0.is_null() && fg != pop_hwnd && !pre_existing.contains(&(fg.0 as isize)) {
        let fg_is_classic_menu = is_classic_tray_menu(fg);
        if fg_is_classic_menu || is_candidate_tray_popup(fg, pop_hwnd, owner_pid) {
            let mut fg_pid = 0u32;
            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            if fg_pid == owner_pid {
                return Some(fg);
            }
        }
    }

    let mut cur = POINT::default();
    if GetCursorPos(&mut cur).is_ok() {
        let ptw = WindowFromPoint(cur);
        if !ptw.0.is_null() && ptw != pop_hwnd
            && !pre_existing.contains(&(ptw.0 as isize))
            && IsWindowVisible(ptw).as_bool()
        {
            let pt_is_classic = is_classic_tray_menu(ptw);
            let mut pt_pid = 0u32;
            let pt_tid = GetWindowThreadProcessId(ptw, Some(&mut pt_pid));
            if pt_pid == owner_pid
                && (pt_is_classic || is_candidate_tray_popup(ptw, pop_hwnd, owner_pid))
                && matches_owner(ptw, pt_tid, pt_is_classic)
            {
                return Some(ptw);
            }
        }
    }

    struct ProbeCtx<'a> {
        pop_hwnd: HWND,
        owner_pid: u32,
        owner_tid: u32,
        owner_hwnd: isize,
        pre_existing: &'a HashSet<isize>,
        preferred: Option<HWND>,
        menu_fallback: Option<HWND>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut ProbeCtx<'_>);
        if ctx.pre_existing.contains(&(w.0 as isize)) || w.0.is_null() || w == ctx.pop_hwnd || !IsWindowVisible(w).as_bool() {
            return BOOL(1);
        }
        if is_classic_tray_menu(w) {
            let mut mpid = 0u32;
            let mtid = GetWindowThreadProcessId(w, Some(&mut mpid));
            let owner = GetWindow(w, GW_OWNER).unwrap_or_default();
            let mut opid = 0u32;
            if !owner.0.is_null() {
                GetWindowThreadProcessId(owner, Some(&mut opid));
            }
            if mpid == ctx.owner_pid || opid == ctx.owner_pid || (ctx.owner_tid != 0 && mtid == ctx.owner_tid) {
                let owner_raw = owner.0 as isize;
                let exact_owner = if ctx.owner_hwnd != 0 {
                    owner_raw == ctx.owner_hwnd
                        || (owner_raw == 0
                            && ctx.owner_tid != 0
                            && mtid == ctx.owner_tid
                            && is_owner_classic_menu(ctx.owner_tid, ctx.owner_hwnd))
                } else {
                    ctx.owner_tid != 0 && mtid == ctx.owner_tid
                };
                if exact_owner {
                    ctx.preferred = Some(w);
                    return BOOL(0);
                }
                if ctx.menu_fallback.is_none() {
                    ctx.menu_fallback = Some(w);
                }
            }
            return BOOL(1);
        }
        if is_candidate_tray_popup(w, ctx.pop_hwnd, ctx.owner_pid) {
            let tid = GetWindowThreadProcessId(w, None);
            let owner_raw = GetWindow(w, GW_OWNER).unwrap_or_default().0 as isize;
            let exact_owner = if ctx.owner_hwnd != 0 {
                owner_raw == ctx.owner_hwnd
                    || (owner_raw == 0 && ctx.owner_tid != 0 && tid == ctx.owner_tid)
            } else {
                ctx.owner_tid != 0 && tid == ctx.owner_tid
            };
            if exact_owner {
                ctx.preferred = Some(w);
                return BOOL(0);
            }
            if ctx.menu_fallback.is_none() {
                ctx.menu_fallback = Some(w);
            }
        }
        BOOL(1)
    }
    let mut ctx = ProbeCtx {
        pop_hwnd,
        owner_pid,
        owner_tid,
        owner_hwnd,
        pre_existing,
        preferred: None,
        menu_fallback: None,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut ProbeCtx<'_> as isize));
    let _ = matches_owner;
    ctx.preferred.or(ctx.menu_fallback)
}
