use super::*;

pub(crate) fn tray_click_messages(msg: u32, version: u32) -> Vec<u32> {
    match msg {
        WM_LBUTTONUP => {
            let mut seq = vec![WM_LBUTTONDOWN, WM_LBUTTONUP];
            if version >= 3 {
                seq.push(NIN_SELECT as u32);
            }
            seq
        }
        WM_LBUTTONDBLCLK => {
            let mut seq = vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP];
            if version >= 3 {
                seq.push(NIN_SELECT as u32);
            }
            seq
        }
        WM_MBUTTONUP => vec![WM_MBUTTONDOWN, WM_MBUTTONUP],
        WM_MBUTTONDBLCLK => vec![WM_MBUTTONDBLCLK, WM_MBUTTONUP],
        WM_RBUTTONUP => vec![WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        other => vec![other],
    }
}

pub(crate) fn tray_click_allows_dblclk_escalation(msg: u32) -> bool {
    msg == WM_LBUTTONUP
}

pub fn forward_tray_mouse(entry: &TrayIconEntry, msg: u32, screen_pt: POINT) {
    forward_tray_mouse_inner(entry, msg, screen_pt, true);
}

pub(super) fn forward_tray_mouse_inner(
    entry: &TrayIconEntry,
    msg: u32,
    screen_pt: POINT,
    record_layer: bool,
) {
    if entry.owner_hwnd == 0 || entry.callback_msg == 0 {
        return;
    }
    let target = HWND(entry.owner_hwnd as *mut _);
    if !unsafe { IsWindow(target).as_bool() } {
        return;
    }
    if record_layer
        && matches!(
            msg,
            WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONUP | WM_MBUTTONUP | WM_MBUTTONDBLCLK
        )
    {
        begin_tray_click_layer(entry, screen_pt, msg);
    }
    unsafe {
        if matches!(
            msg,
            WM_LBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK | WM_MBUTTONUP | WM_MBUTTONDBLCLK
        ) {
            let mut owner_pid = 0u32;
            GetWindowThreadProcessId(target, Some(&mut owner_pid));
            if owner_pid != 0 {
                let _ = AllowSetForegroundWindow(owner_pid);
            }
            // The tray callback may be a hidden message window. Its application can
            // activate the actual context menu after opening it.
            if msg != WM_RBUTTONUP {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
            }
        }
        let (wp, lp_base) = if entry.version >= 4 {
            let x = (screen_pt.x as i16) as u16 as usize;
            let y = (screen_pt.y as i16) as u16 as usize;
            let wp = x | (y << 16);
            (WPARAM(wp), ((entry.u_id as usize) << 16))
        } else {
            (WPARAM(entry.u_id as usize), 0usize)
        };

        for m in tray_click_messages(msg, entry.version) {
            let lp = if entry.version >= 4 {
                LPARAM((lp_base | (m as usize & 0xFFFF)) as isize)
            } else {
                LPARAM(m as isize)
            };
            if SendNotifyMessageW(target, entry.callback_msg, wp, lp).is_err() {
                let _ = PostMessageW(target, entry.callback_msg, wp, lp);
            }
        }
    }
}

pub(crate) fn parse_notify_icon_hidden(
    u_flags: u32,
    dw_state: u32,
    dw_state_mask: u32,
) -> Option<bool> {
    if (u_flags & NIF_STATE) != 0 && (dw_state_mask & NIS_HIDDEN) != 0 {
        Some((dw_state & NIS_HIDDEN) != 0)
    } else {
        None
    }
}

pub(crate) fn should_forward_notify_to_explorer(
    dw_message: u32,
    harvest_done: bool,
    owner_alive: bool,
) -> bool {
    if harvest_done {
        true
    } else if dw_message == NIM_DELETE {
        !owner_alive
    } else {
        // Backfill Explorer with NIM_ADD/NIM_MODIFY/NIM_SETVERSION while blocking synthetic live NIM_DELETE
        true
    }
}

pub(crate) fn is_foreign_third_party_tray_winner(winner_pid: u32, our_pid: u32, shell_pid: u32) -> bool {
    winner_pid != 0 && winner_pid != our_pid && (shell_pid == 0 || winner_pid != shell_pid)
}

pub(crate) fn should_skip_explorer_harvest_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Progman"
            | "WorkerW"
            | "CabinetWClass"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "TaskListThumbnailWnd"
            | "Shell_InputSwitchTopLevelWindow"
            | "TaskSwitcherWnd"
            | "ForegroundStaging"
            | "ApplicationManager_DesktopShellWindow"
            | "EdgeUiInputWndClass"
            | "EdgeUiInputTopWndClass"
            | "DummyDWMListenerWindow"
    )
}

pub(crate) fn overflow_click_close_delay_ms(
    is_double_click: bool,
    system_dblclk_ms: u32,
) -> u32 {
    if is_double_click {
        220
    } else {
        system_dblclk_ms.clamp(400, 580)
    }
}

pub(crate) fn should_ignore_overflow_deactivate_bounce(
    visible: bool,
    shown_elapsed: Option<Duration>,
    reclaims_used: u8,
    pending_click_close: bool,
    any_mouse_btn_down: bool,
    nav_key_down: bool,
) -> bool {
    visible
        && !pending_click_close
        && !any_mouse_btn_down
        && !nav_key_down
        && reclaims_used < 2
        && shown_elapsed.is_some_and(|el| el <= Duration::from_millis(280))
}

pub(super) unsafe fn any_mouse_button_down_tray() -> bool {
    ((GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_MBUTTON.0 as i32) as u16) & 0x8000) != 0
}

pub(super) unsafe fn any_nav_switch_key_down_tray() -> bool {
    ((GetAsyncKeyState(VK_MENU.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_TAB.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_LWIN.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_RWIN.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16) & 0x8000) != 0
}

pub struct TrayProxy {
    pub hwnd: HWND,
    pub start_hwnd: HWND,
    pub tray_notify_hwnd: HWND,
    pub rebar_hwnd: HWND,
    pub mstask_sw_hwnd: HWND,
    pub mstask_list_hwnd: HWND,
    pub(super) _dcomp_target: Option<IDCompositionTarget>,
    pub(super) _dcomp_visual: Option<IDCompositionVisual>,
    pub(super) _dcomp_device: Option<windows::Win32::Graphics::DirectComposition::IDCompositionDevice>,
    pub icons: Arc<Mutex<Vec<TrayIconEntry>>>,
    pub native_promoted: NativePromotedMatch,
    pub native_registry: NativeTrayRegistryState,
    pub placement: Arc<Mutex<TrayPlacementState>>,
    pub(super) replace_native_blink: Arc<AtomicBool>,
    pub(super) startup_broadcast_done: Arc<AtomicBool>,
    pub(super) initial_harvest_until: Arc<Mutex<Option<Instant>>>,
    pub(super) harvest_retries: Arc<AtomicU32>,
    pub(super) last_harvest_at: Arc<Mutex<Option<Instant>>>,
    pub(super) plugin_clip: RefCell<Option<Vec<RECT>>>,
    pub(super) registry_watch: Option<TrayRegistryWatch>,
    pub(super) last_registry_poll_at: Option<Instant>,
}

pub(super) const MAX_HARVEST_RETRIES: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HarvestRetryDecision {
    FinishComplete,
    DeferBackoff,
    ConsumeBackoff,
    ProceedBroadcast,
}

pub(crate) fn harvest_retry_delay_secs(retries: u32) -> Option<u64> {
    match retries {
        0 => Some(4),
        1 => Some(5),
        2 => Some(6),
        _ => None,
    }
}

pub(crate) fn decide_harvest_retry_action(
    has_captured: bool,
    missing_is_empty: bool,
    screenshot_blocking: bool,
    has_priority: bool,
) -> HarvestRetryDecision {
    if has_captured && missing_is_empty {
        HarvestRetryDecision::FinishComplete
    } else if screenshot_blocking {
        HarvestRetryDecision::DeferBackoff
    } else if !has_priority {
        HarvestRetryDecision::ConsumeBackoff
    } else {
        HarvestRetryDecision::ProceedBroadcast
    }
}

pub(crate) fn apply_harvest_retry_decision(
    harvest_retries: &AtomicU32,
    last_harvest_at: &Mutex<Option<Instant>>,
    decision: HarvestRetryDecision,
    now: Instant,
) -> bool {
    match decision {
        HarvestRetryDecision::FinishComplete => {
            harvest_retries.store(MAX_HARVEST_RETRIES, Ordering::SeqCst);
            false
        }
        HarvestRetryDecision::DeferBackoff => {
            if let Ok(mut g) = last_harvest_at.lock() {
                *g = Some(now);
            }
            false
        }
        HarvestRetryDecision::ConsumeBackoff => {
            let _ = harvest_retries.try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                (v < MAX_HARVEST_RETRIES).then_some(v + 1)
            });
            if let Ok(mut g) = last_harvest_at.lock() {
                *g = Some(now);
            }
            false
        }
        HarvestRetryDecision::ProceedBroadcast => harvest_retries
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                (v < MAX_HARVEST_RETRIES).then_some(v + 1)
            })
            .is_ok(),
    }
}

pub(crate) fn compute_missing_harvest_exes(
    native_reg: &NativeTrayRegistryState,
    native_promoted: &NativePromotedMatch,
    running_exes: &HashSet<String>,
    captured_exes: &HashSet<String>,
    self_exe: &str,
) -> HashSet<String> {
    let mut missing = HashSet::new();
    let is_running = |exe: &str| running_exes.is_empty() || running_exes.contains(exe);

    for exe in &native_promoted.exes {
        if !exe.is_empty() && exe != self_exe && is_running(exe) {
            missing.insert(exe.clone());
        }
    }
    if is_running("nvdisplay.container.exe") {
        missing.insert("nvdisplay.container.exe".to_string());
    }
    missing.insert("explorer.exe".to_string());

    if !running_exes.is_empty() {
        for rec in &native_reg.records {
            let exe = rec.exe_name_lower.as_str();
            if exe.is_empty() || exe == self_exe {
                continue;
            }
            if is_hidden_win11_shell_tray_guid(
                rec.guid_norm.as_deref().unwrap_or(""),
                &rec.exe_path_lower,
                "",
            ) {
                continue;
            }
            if running_exes.contains(exe) {
                missing.insert(exe.to_string());
            }
        }
    }

    for cap in captured_exes {
        missing.remove(cap.as_str());
    }
    missing.remove(self_exe);
    missing
}

pub(super) unsafe fn deliver_taskbar_created(hwnd: HWND, tc_msg: u32) -> (bool, bool) {
    if SendNotifyMessageW(hwnd, tc_msg, WPARAM(0), LPARAM(0)).is_ok() {
        return (true, false);
    }
    let first_err = windows::Win32::Foundation::GetLastError();
    if PostMessageW(hwnd, tc_msg, WPARAM(0), LPARAM(0)).is_ok() {
        return (true, false);
    }
    let second_err = windows::Win32::Foundation::GetLastError();
    let denied = first_err == windows::Win32::Foundation::ERROR_ACCESS_DENIED
        || second_err == windows::Win32::Foundation::ERROR_ACCESS_DENIED;
    (false, denied)
}

pub(super) fn broadcast_taskbar_created_windows(
    exp_pid: u32,
    missing_exes: Option<&HashSet<&str>>,
) -> bool {
    unsafe {
        let tc_name = to_wide("TaskbarCreated");
        let tc_msg = RegisterWindowMessageW(PCWSTR(tc_name.as_ptr()));
        if tc_msg == 0 {
            return false;
        }
        let self_pid = windows::Win32::System::Threading::GetCurrentProcessId();
        struct HarvestCtx<'a> {
            tc_msg: u32,
            self_pid: u32,
            exp_pid: u32,
            missing_exes: Option<&'a HashSet<&'a str>>,
            matches: HashMap<u32, bool>,
            sent_any: bool,
        }
        unsafe extern "system" fn enum_top(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut HarvestCtx<'_>);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.self_pid {
                return BOOL(1);
            }
            if ctx.exp_pid != 0 && pid == ctx.exp_pid {
                let mut cls = [0u16; 96];
                let n = GetClassNameW(hwnd, &mut cls);
                if n <= 0 {
                    return BOOL(1);
                }
                let cname = String::from_utf16_lossy(&cls[..n as usize]);
                if should_skip_explorer_harvest_class(&cname) {
                    return BOOL(1);
                }
            }
            if let Some(missing_exes) = ctx.missing_exes {
                let matches = ctx.matches.entry(pid).or_insert_with(|| {
                    crate::native::window_exe_name(hwnd)
                        .is_some_and(|exe| missing_exes.contains(exe.as_str()))
                });
                if !*matches {
                    return BOOL(1);
                }
            }
            if deliver_taskbar_created(hwnd, ctx.tc_msg).0 {
                ctx.sent_any = true;
            }
            BOOL(1)
        }
        let mut ctx = HarvestCtx {
            tc_msg,
            self_pid,
            exp_pid,
            missing_exes,
            matches: HashMap::new(),
            sent_any: false,
        };
        let ctx_raw = LPARAM(&mut ctx as *mut HarvestCtx<'_> as isize);
        let _ = EnumWindows(Some(enum_top), ctx_raw);
        {
            use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, HWND_MESSAGE};
            let mut hwnd = HWND::default();
            while let Ok(next) = FindWindowExW(HWND_MESSAGE, hwnd, PCWSTR::null(), PCWSTR::null()) {
                if next.0.is_null() {
                    break;
                }
                hwnd = next;
                let _ = enum_top(hwnd, ctx_raw);
            }
        }
        ctx.sent_any
    }
}

impl TrayProxy {
    pub fn start(
        notify_target: HWND,
        engine: &RenderEngine,
        init_rect: RECT,
        edge: BarEdge,
        initial_visible: bool,
    ) -> Option<Self> {
        let icons = Arc::new(Mutex::new(Vec::new()));
        let mut init_place = TrayPlacementState::default();
        if init_rect.right > init_rect.left && init_rect.bottom > init_rect.top {
            init_place.bar_rect = init_rect;
        }
        init_place.bar_edge = match edge {
            BarEdge::Top => ABE_TOP,
            BarEdge::Bottom => ABE_BOTTOM,
            BarEdge::Left => ABE_LEFT,
            BarEdge::Right => ABE_RIGHT,
        };
        let placement = Arc::new(Mutex::new(init_place));
        let registry_watch = TrayRegistryWatch::new();
        let native_registry = load_native_tray_registry_state();
        let native_promoted = native_registry.to_promoted_match();
        let replace_native_blink = Arc::new(AtomicBool::new(false));
        let startup_broadcast_done = Arc::new(AtomicBool::new(false));
        let initial_harvest_until = Arc::new(Mutex::new(None));
        let harvest_retries = Arc::new(AtomicU32::new(0));
        let last_harvest_at = Arc::new(Mutex::new(None));
        let state = Box::new(ProxyState {
            icons: Arc::clone(&icons),
            placement: Arc::clone(&placement),
            notify_target: notify_target.0 as isize,
            replace_native_blink: Arc::clone(&replace_native_blink),
            initial_harvest_until: Arc::clone(&initial_harvest_until),
        });
        let init_w = (init_rect.right - init_rect.left).max(320);
        let init_h = (init_rect.bottom - init_rect.top).max(36);

        unsafe {
            let cls = to_wide("Shell_TrayWnd");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proxy_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            // Older restore helpers distinguish the proxy from Explorer using this title.
            let title = to_wide("FluentBarTrayProxy");
            // Keep Windows redirection enabled so layered plugin children can draw on this host.
            let state_ptr = Box::into_raw(state);
            let adopted = std::cell::Cell::new(false);
            let create_params = ProxyCreateParams { state: state_ptr, adopted: &adopted };
            let hwnd_res = CreateWindowExW(
                WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP | WS_CLIPCHILDREN,
                init_rect.left,
                init_rect.top,
                init_w,
                init_h,
                None,
                None,
                hinst,
                Some(&create_params as *const ProxyCreateParams<'_> as *const _),
            );
            if !adopted.get() {
                drop(Box::from_raw(state_ptr));
            }
            let hwnd = hwnd_res.ok()?;
            let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            let excl_peek: BOOL = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_EXCLUDED_FROM_PEEK,
                &excl_peek as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            let dcomp_visual = engine.dcomp_device.CreateVisual().ok();
            let dcomp_target = engine.dcomp_device.CreateTargetForHwnd(hwnd, false).ok();
            if let (Some(tgt), Some(vis)) = (&dcomp_target, &dcomp_visual) {
                let _ = tgt.SetRoot(vis);
                let _ = engine.dcomp_device.Commit();
            }

            configure_proxy_uipi_filters(hwnd);

            unsafe extern "system" fn tray_child_def_wndproc(
                hwnd: HWND,
                msg: u32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> windows::Win32::Foundation::LRESULT {
                if msg == WM_NCHITTEST {
                    return windows::Win32::Foundation::LRESULT(HTTRANSPARENT as isize);
                }
                if msg == WM_ERASEBKGND {
                    return windows::Win32::Foundation::LRESULT(1);
                }
                if msg == WM_PAINT {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    let _ = EndPaint(hwnd, &ps);
                    return windows::Win32::Foundation::LRESULT(0);
                }
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }

            // Create native child hierarchy (Start + ReBarWindow32 -> MSTaskSwWClass -> MSTaskListWClass
            // + TrayNotifyWnd) so third-party taskbar monitors (e.g. ArgusTaskbarMonitor) can locate slots cleanly.
            let cls_start = to_wide("Start");
            let wc_start = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_start.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_start);
            let start_hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                PCWSTR(cls_start.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                48,
                init_h,
                hwnd,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            if !start_hwnd.0.is_null() {
                let _ = SetLayeredWindowAttributes(start_hwnd, COLORREF(0), 0, LWA_ALPHA);
            }

            let cls_rebar = to_wide("ReBarWindow32");
            let wc_empty = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_rebar.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_empty);
            let rebar_hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                PCWSTR(cls_rebar.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                (init_w - 160).max(80),
                init_h,
                hwnd,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            if !rebar_hwnd.0.is_null() {
                let _ = SetLayeredWindowAttributes(rebar_hwnd, COLORREF(0), 0, LWA_ALPHA);
            }

            let cls_tasksw = to_wide("MSTaskSwWClass");
            let wc_tasksw = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_tasksw.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_tasksw);
            let mstask_sw_hwnd = if !rebar_hwnd.0.is_null() {
                let h = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    PCWSTR(cls_tasksw.as_ptr()),
                    PCWSTR::null(),
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    240,
                    48,
                    rebar_hwnd,
                    None,
                    hinst,
                    None,
                )
                .unwrap_or_default();
                if !h.0.is_null() {
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
                }
                h
            } else {
                HWND::default()
            };

            let cls_tasklist = to_wide("MSTaskListWClass");
            let wc_tasklist = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_tasklist.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_tasklist);
            let mstask_list_hwnd = if !mstask_sw_hwnd.0.is_null() {
                let h = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    PCWSTR(cls_tasklist.as_ptr()),
                    PCWSTR::null(),
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    240,
                    48,
                    mstask_sw_hwnd,
                    None,
                    hinst,
                    None,
                )
                .unwrap_or_default();
                if !h.0.is_null() {
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
                }
                h
            } else {
                HWND::default()
            };

            let cls_notify = to_wide("TrayNotifyWnd");
            let wc_notify = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_notify.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_notify);
            let tray_notify_hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                PCWSTR(cls_notify.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE,
                1500,
                0,
                420,
                48,
                hwnd,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            if !tray_notify_hwnd.0.is_null() {
                let _ = SetLayeredWindowAttributes(tray_notify_hwnd, COLORREF(0), 0, LWA_ALPHA);
            }

            let proxy = Self {
                hwnd,
                start_hwnd,
                tray_notify_hwnd,
                rebar_hwnd,
                mstask_sw_hwnd,
                mstask_list_hwnd,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                _dcomp_device: Some(engine.dcomp_device.clone()),
                icons,
                native_promoted,
                native_registry,
                placement,
                replace_native_blink,
                startup_broadcast_done,
                initial_harvest_until,
                harvest_retries,
                last_harvest_at,
                plugin_clip: RefCell::new(None),
                registry_watch,
                last_registry_poll_at: None,
            };
            proxy.sync_taskband_prop();
            proxy.sync_plugin_clip();
            if initial_visible {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            let _ = proxy.ensure_findwindow_topmost();
            Some(proxy)
        }
    }

    pub fn rebind_dcomp(&mut self, engine: &RenderEngine) {
        unsafe {
            if let Some(old_tgt) = self._dcomp_target.take() {
                let _ = old_tgt.SetRoot(None);
                drop(old_tgt);
            }
            if let Some(old_vis) = self._dcomp_visual.take() {
                let _ = old_vis.SetContent(None);
                drop(old_vis);
            }
            if let Some(old_dev) = self._dcomp_device.take() {
                let _ = old_dev.Commit();
            }
            if !IsWindow(self.hwnd).as_bool() {
                return;
            }
            let dcomp_visual = engine.dcomp_device.CreateVisual().ok();
            let dcomp_target = engine.dcomp_device.CreateTargetForHwnd(self.hwnd, false).ok();
            if let (Some(tgt), Some(vis)) = (&dcomp_target, &dcomp_visual) {
                let _ = tgt.SetRoot(vis);
                let _ = engine.dcomp_device.Commit();
            }
            self._dcomp_target = dcomp_target;
            self._dcomp_visual = dcomp_visual;
            self._dcomp_device = Some(engine.dcomp_device.clone());
        }
    }

    pub fn sync_plugin_clip(&self) {
        let mut bounds = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut bounds) }.is_err() {
            return;
        }
        let mut boxes: Vec<RECT> = attached_drawings(self.hwnd)
            .into_iter()
            .filter_map(|drawing| {
                let rect = RECT {
                    left: (drawing.rect.left - bounds.left).max(0),
                    top: (drawing.rect.top - bounds.top).max(0),
                    right: (drawing.rect.right - bounds.left).min(bounds.right - bounds.left),
                    bottom: (drawing.rect.bottom - bounds.top).min(bounds.bottom - bounds.top),
                };
                (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
            })
            .collect();
        boxes.sort_unstable_by_key(|rc| (rc.left, rc.top, rc.right, rc.bottom));
        boxes.dedup();
        if self.plugin_clip.borrow().as_ref() == Some(&boxes) {
            return;
        }
        unsafe {
            let region = CreateRectRgn(0, 0, 0, 0);
            if region.0.is_null() {
                return;
            }
            for rect in &boxes {
                let part = CreateRectRgn(rect.left, rect.top, rect.right, rect.bottom);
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
            // The window keeps its full taskbar geometry for shell queries. Only the
            // foreign child windows occupy its visible and hit-test region.
            if SetWindowRgn(self.hwnd, region, true) != 0 {
                *self.plugin_clip.borrow_mut() = Some(boxes);
            } else {
                let _ = DeleteObject(region);
            }
        }
    }

    pub fn is_findwindow_winner(&self) -> bool {
        unsafe {
            let cls = to_wide("Shell_TrayWnd");
            FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
                .is_ok_and(|first| first == self.hwnd)
        }
    }

    pub fn has_foreign_third_party_tray_host(&self) -> bool {
        unsafe {
            let cls = to_wide("Shell_TrayWnd");
            let Ok(first) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) else {
                return false;
            };
            if first.0.is_null() || first == self.hwnd {
                return false;
            }
            let mut winner_pid = 0u32;
            GetWindowThreadProcessId(first, Some(&mut winner_pid));
            let shell_pid = crate::native::explorer_shell_pid();
            is_foreign_third_party_tray_winner(winner_pid, std::process::id(), shell_pid)
        }
    }

    pub fn icon_count(&self) -> usize {
        self.icons.lock().map(|g| g.len()).unwrap_or(0)
    }

    pub fn has_icon_for_pid(&self, pid: u32) -> bool {
        pid != 0
            && self
                .icons
                .lock()
                .is_ok_and(|g| g.iter().any(|e| e.owner_pid == pid && !e.hidden))
    }

    fn demote_hidden_explorer_tray(&self, max_wait_ms: u64) -> bool {
        if self.is_findwindow_winner() {
            return true;
        }
        if self.has_foreign_third_party_tray_host() {
            return false;
        }
        let Some(exp) = crate::native::find_explorer_shell_tray() else {
            return self.is_findwindow_winner();
        };
        if exp == self.hwnd || exp.0.is_null() {
            return self.is_findwindow_winner();
        }
        unsafe {
            if IsWindowVisible(exp).as_bool() {
                return self.is_findwindow_winner();
            }
            let _ = SetWindowPos(
                exp,
                self.hwnd,
                0,
                0,
                0,
                0,
                SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOACTIVATE
                    | SWP_NOOWNERZORDER
                    | SWP_ASYNCWINDOWPOS,
            );
        }
        let wait_until_winner = |limit_ms: u64| -> bool {
            if self.is_findwindow_winner() {
                return true;
            }
            if limit_ms == 0 {
                return false;
            }
            let deadline = Instant::now() + Duration::from_millis(limit_ms);
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
                if self.is_findwindow_winner() {
                    return true;
                }
            }
            self.is_findwindow_winner()
        };
        if wait_until_winner(max_wait_ms) {
            return true;
        }
        unsafe {
            if !IsWindowVisible(exp).as_bool() {
                let _ = SetWindowPos(
                    exp,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOACTIVATE
                        | SWP_NOOWNERZORDER
                        | SWP_ASYNCWINDOWPOS,
                );
            }
        }
        wait_until_winner(max_wait_ms)
    }

    /// Mirrors Explorer's `TaskbandHWND` property onto `FluentBarTrayProxy` (or falls back
    /// to our proxy `MSTaskSwWClass` child) so `ITaskbarList3::HrInit` succeeds instead of `E_NOTIMPL`.
    pub fn sync_taskband_prop(&self) {
        unsafe {
            if self.hwnd.0.is_null() || !IsWindow(self.hwnd).as_bool() {
                return;
            }
            let prop_name = to_wide(TASKBAND_HWND_PROP);
            let prop_ptr = PCWSTR(prop_name.as_ptr());
            let explorer_taskband = crate::native::find_explorer_shell_tray()
                .filter(|&exp| exp != self.hwnd && !exp.0.is_null() && IsWindow(exp).as_bool())
                .and_then(|exp| {
                    let h = GetPropW(exp, prop_ptr);
                    (!h.0.is_null() && IsWindow(HWND(h.0)).as_bool()).then_some(h.0 as isize)
                });
            let fallback = if !self.mstask_sw_hwnd.0.is_null() && IsWindow(self.mstask_sw_hwnd).as_bool() {
                self.mstask_sw_hwnd.0 as isize
            } else {
                0
            };
            let desired = choose_taskband_prop_hwnd(explorer_taskband, fallback);
            let current = GetPropW(self.hwnd, prop_ptr);
            match desired {
                Some(target) => {
                    let target_handle = HANDLE(target as *mut _);
                    if current != target_handle {
                        let _ = SetPropW(self.hwnd, prop_ptr, target_handle);
                    }
                }
                None => {
                    if !current.0.is_null() {
                        let _ = RemovePropW(self.hwnd, prop_ptr);
                    }
                }
            }
        }
    }

    pub fn ensure_findwindow_over_hidden_explorer(&self) -> bool {
        self.sync_taskband_prop();
        if self.is_findwindow_winner() {
            return true;
        }
        if self.has_foreign_third_party_tray_host() {
            return false;
        }
        self.demote_hidden_explorer_tray(0)
    }

    pub fn ensure_findwindow_topmost(&self) -> bool {
        self.sync_taskband_prop();
        if crate::native::is_screenshot_overlay_active() || self.has_foreign_third_party_tray_host() {
            return self.is_findwindow_winner();
        }
        let bar_rect = self
            .placement
            .lock()
            .map(|p| p.bar_rect)
            .unwrap_or(TrayPlacementState::default().bar_rect);
        let mon_scope = monitor_bounds_for_rect(bar_rect);
        unsafe {
            let prot_below = find_lowest_protected_topmost_above(self.hwnd, mon_scope);
            let insert_after = prot_below.unwrap_or(HWND_TOPMOST);
            if !self.is_findwindow_winner() {
                let _ = SetWindowPos(
                    self.hwnd,
                    insert_after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
                if !self.is_findwindow_winner() {
                    return self.demote_hidden_explorer_tray(35);
                }
            }
        }
        self.is_findwindow_winner()
    }

    /// Targeted initial `TaskbarCreated` harvest at most once per proxy session (excluding Explorer
    /// and Batten itself) instead of global `HWND_BROADCAST`, keeping the 4-second harvest window.
    pub fn is_startup_broadcast_done(&self) -> bool {
        self.startup_broadcast_done.load(Ordering::SeqCst)
    }

    pub fn reset_harvest_for_explorer_restart(&self) {
        self.startup_broadcast_done.store(false, Ordering::SeqCst);
        self.harvest_retries.store(0, Ordering::SeqCst);
        self.sync_taskband_prop();
        let _ = self.ensure_findwindow_topmost();
    }

    fn send_taskbar_created_harvest(
        &self,
        exp_pid: u32,
        missing_exes: Option<&HashSet<&str>>,
        initial: bool,
    ) -> bool {
        let now = Instant::now();
        if initial {
            if let Ok(mut g) = self.initial_harvest_until.lock() {
                *g = Some(now + Duration::from_secs(4));
            }
        }
        if let Ok(mut g) = self.last_harvest_at.lock() {
            *g = Some(now);
        }
        broadcast_taskbar_created_windows(exp_pid, missing_exes)
    }

    /// Re-populates Explorer's native notification area after Batten releases `Shell_TrayWnd`.
    pub fn repopulate_native_tray() -> bool {
        let Some(exp) = crate::native::find_explorer_shell_tray() else {
            return false;
        };
        let exp_pid = crate::native::explorer_shell_pid();
        if exp_pid == 0 {
            return false;
        }
        let cls = to_wide("Shell_TrayWnd");
        let explorer_owns_shell_tray = unsafe {
            FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()).is_ok_and(|top| top == exp)
        };
        if !explorer_owns_shell_tray {
            return false;
        }
        broadcast_taskbar_created_windows(exp_pid, None)
    }

    pub fn rebroadcast_taskbar_created_once(&self) -> (bool, Option<Result<(), u32>>) {
        if self.startup_broadcast_done.load(Ordering::SeqCst) {
            return (false, None);
        }
        let exp_pid = crate::native::explorer_shell_pid();
        if exp_pid == 0 || crate::native::find_native_taskbars().iter().any(|&bar| unsafe { IsWindowVisible(bar).as_bool() }) {
            return (false, None);
        }
        if !self.ensure_findwindow_topmost() {
            return (false, None);
        }
        if self.startup_broadcast_done.swap(true, Ordering::SeqCst) {
            return (false, None);
        }
        let sent = self.send_taskbar_created_harvest(exp_pid, None, true);
        (sent, None)
    }

    fn all_captured_exes(&self) -> HashSet<String> {
        let Ok(g) = self.icons.lock() else {
            return HashSet::new();
        };
        g.iter()
            .filter(|e| {
                !e.exe_name.is_empty()
                    && (e.owner_hwnd == 0
                        || unsafe {
                            IsWindow(HWND(e.owner_hwnd as *mut _)).as_bool()
                        })
            })
            .map(|e| e.exe_name.clone())
            .collect()
    }

    pub fn retry_missing_promoted_icons(&self) -> bool {
        let retries = self.harvest_retries.load(Ordering::SeqCst);
        let Some(delay_secs) = harvest_retry_delay_secs(retries) else {
            return false;
        };
        if !self.startup_broadcast_done.load(Ordering::SeqCst) {
            return false;
        }
        let elapsed_ok = self
            .last_harvest_at
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(delay_secs));
        if !elapsed_ok {
            return false;
        }
        let exp_pid = crate::native::explorer_shell_pid();
        if exp_pid == 0
            || crate::native::find_native_taskbars()
                .iter()
                .any(|&bar| unsafe { IsWindowVisible(bar).as_bool() })
        {
            return false;
        }
        if crate::native::is_screenshot_overlay_active() && !self.is_findwindow_winner() {
            let _ = apply_harvest_retry_decision(
                &self.harvest_retries,
                &self.last_harvest_at,
                HarvestRetryDecision::DeferBackoff,
                Instant::now(),
            );
            return false;
        }
        let captured_exes = self.all_captured_exes();
        let fresh_reg = load_native_tray_registry_state();
        let running_exes = crate::native::list_all_running_process_exes();
        let missing = compute_missing_harvest_exes(
            &fresh_reg,
            &self.native_promoted,
            &running_exes,
            &captured_exes,
            "batten.exe",
        );
        let has_captured = !captured_exes.is_empty();
        let has_priority = if has_captured && missing.is_empty() {
            true
        } else {
            self.ensure_findwindow_topmost()
        };
        let decision = decide_harvest_retry_action(
            has_captured,
            missing.is_empty(),
            false,
            has_priority,
        );
        if !apply_harvest_retry_decision(
            &self.harvest_retries,
            &self.last_harvest_at,
            decision,
            Instant::now(),
        ) {
            return false;
        }
        let missing_refs: HashSet<&str> = missing.iter().map(String::as_str).collect();
        self.send_taskbar_created_harvest(
            exp_pid,
            has_captured.then_some(&missing_refs),
            false,
        )
    }

    pub fn rescan_tray_icons(&self) -> bool {
        let exp_pid = crate::native::explorer_shell_pid();
        if exp_pid == 0
            || crate::native::find_native_taskbars()
                .iter()
                .any(|&bar| unsafe { IsWindowVisible(bar).as_bool() })
        {
            return false;
        }
        if !self.ensure_findwindow_topmost() {
            return false;
        }
        self.harvest_retries.store(0, Ordering::SeqCst);
        self.startup_broadcast_done.store(true, Ordering::SeqCst);
        self.send_taskbar_created_harvest(exp_pid, None, true)
    }

    /// Sends `TaskbarCreated` to top-level and message-only windows owned by the selected processes.
    pub fn notify_pids_taskbar_created(pids: &[u32]) -> (usize, usize) {
        if pids.is_empty() {
            return (0, 0);
        }
        unsafe {
            let tc_name = to_wide("TaskbarCreated");
            let tc_msg = RegisterWindowMessageW(PCWSTR(tc_name.as_ptr()));
            if tc_msg == 0 {
                return (0, 0);
            }
            struct Ctx<'a> {
                pids: &'a [u32],
                tc_msg: u32,
                sent: usize,
                denied: usize,
            }
            unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
                let ctx = &mut *(lparam.0 as *mut Ctx<'_>);
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if ctx.pids.contains(&pid) {
                    let (ok, denied) = deliver_taskbar_created(hwnd, ctx.tc_msg);
                    if ok {
                        ctx.sent += 1;
                    } else if denied {
                        ctx.denied += 1;
                    }
                }
                BOOL(1)
            }
            let mut ctx = Ctx {
                pids,
                tc_msg,
                sent: 0,
                denied: 0,
            };
            let ctx_raw = LPARAM(&mut ctx as *mut Ctx<'_> as isize);
            let _ = EnumWindows(Some(cb), ctx_raw);
            {
                use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, HWND_MESSAGE};
                let mut hwnd = HWND::default();
                while let Ok(next) = FindWindowExW(HWND_MESSAGE, hwnd, PCWSTR::null(), PCWSTR::null()) {
                    if next.0.is_null() {
                        break;
                    }
                    hwnd = next;
                    let _ = cb(hwnd, ctx_raw);
                }
            }
            (ctx.sent, ctx.denied)
        }
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let cur = IsWindowVisible(self.hwnd).as_bool();
            if visible && !cur {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            } else if !visible && cur {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_geometry(
        &self,
        _above_overlay_z: bool,
        _below_hwnd: HWND,
        bar_x: i32,
        bar_y: i32,
        bar_w: i32,
        bar_h: i32,
        apps_left_rel: i32,
        apps_right_rel: i32,
        tray_left_rel: i32,
        tray_w: i32,
    ) {
        let apps_x = apps_left_rel.max(0);
        let max_apps_w = (tray_left_rel - apps_x).max(40);
        let apps_w = (apps_right_rel - apps_x).max(40).min(max_apps_w);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                bar_x,
                bar_y,
                bar_w.max(1),
                bar_h.max(1),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            if !self.start_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.start_hwnd,
                    None,
                    0,
                    0,
                    apps_x.clamp(36, 96),
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if !self.rebar_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.rebar_hwnd,
                    None,
                    0,
                    0,
                    tray_left_rel.max(60),
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if !self.mstask_sw_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.mstask_sw_hwnd,
                    None,
                    apps_x,
                    0,
                    apps_w,
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if !self.mstask_list_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.mstask_list_hwnd,
                    None,
                    0,
                    0,
                    apps_w,
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if !self.tray_notify_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.tray_notify_hwnd,
                    None,
                    tray_left_rel.max(0),
                    0,
                    tray_w.max(60),
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        let _ = self.ensure_findwindow_topmost();
    }

    pub fn refresh_native_registry(&mut self) {
        self.native_registry = load_native_tray_registry_state();
        self.native_promoted = self.native_registry.to_promoted_match();
    }

    pub fn refresh_native_registry_if_changed(&mut self) {
        if !os_capabilities().supports_notify_icon_settings {
            return;
        }
        if let Some(watch) = &self.registry_watch {
            if unsafe { WaitForSingleObject(watch.event, 0) } != WAIT_OBJECT_0 {
                return;
            }
            if !watch.arm() {
                self.registry_watch = None;
            }
        } else if self
            .last_registry_poll_at
            .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
        {
            return;
        }
        self.last_registry_poll_at = Some(Instant::now());
        self.refresh_native_registry();
    }

    pub fn set_replace_native_blink(&self, enabled: bool) {
        if self.replace_native_blink.load(Ordering::Relaxed) == enabled {
            return;
        }
        let Ok(mut icons) = self.icons.lock() else {
            return;
        };
        if self.replace_native_blink.swap(enabled, Ordering::Relaxed) && !enabled {
            for icon in icons.iter_mut() {
                icon.attention.steady_art = None;
                if icon.attention.visual == Some(TrayVisual::Blank) {
                    icon.show_native_blank();
                }
            }
        }
    }

    pub fn snapshot(&self) -> Vec<TrayIconEntry> {
        let Ok(mut g) = self.icons.lock() else {
            return Vec::new();
        };
        g.retain(|e| {
            (e.owner_hwnd == 0
                || unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(HWND(e.owner_hwnd as *mut _)).as_bool() })
                && !is_hidden_win11_shell_tray_guid(&e.guid_str, &e.exe_path, &e.tooltip)
        });
        dedup_same_pid_twins(&mut g);
        for icon in g.iter_mut() {
            if icon.attention.last_blink_at.is_some_and(|at| at.elapsed() >= TRAY_BLINK_GAP) {
                icon.attention.steady_art = None;
                icon.attention.active_blink = false;
                icon.attention.blank_blink = false;
                icon.attention.blank_transitions = 0;
            }
        }
        g.iter()
            .filter(|i| {
                !i.hidden
                    && !is_hidden_win11_shell_tray_guid(&i.guid_str, &i.exe_path, &i.tooltip)
                    && (i.attention.native_blank
                        || i.icon_pixels.is_some()
                        || i.hicon != 0
                        || (i.callback_msg != 0 && !i.tooltip.is_empty()))
            })
            .cloned()
            .collect()
    }

    pub fn forward_mouse(&self, entry: &TrayIconEntry, msg: u32, screen_pt: POINT) {
        forward_tray_mouse(entry, msg, screen_pt);
    }

    pub fn placement_arc(&self) -> Arc<Mutex<TrayPlacementState>> {
        Arc::clone(&self.placement)
    }

    pub fn update_bar_placement(
        &self,
        bar_rect: RECT,
        edge: BarEdge,
        chevron_rect: RECT,
        auto_hide: bool,
    ) {
        if let Ok(mut p) = self.placement.lock() {
            p.bar_rect = bar_rect;
            p.bar_edge = match edge {
                BarEdge::Top => ABE_TOP,
                BarEdge::Bottom => ABE_BOTTOM,
                BarEdge::Left => ABE_LEFT,
                BarEdge::Right => ABE_RIGHT,
            };
            p.chevron_rect = chevron_rect;
            p.auto_hide = auto_hide;
        }
    }

    pub fn update_icon_rect(&self, entry: &TrayIconEntry, rect: RECT) {
        self.update_entry_rects_batch([(entry, rect)]);
    }

    pub(super) fn upsert_icon_rect_in_place(map: &mut HashMap<String, RECT>, key: &str, rect: RECT) {
        if key.is_empty() {
            return;
        }
        if let Some(slot) = map.get_mut(key) {
            if *slot != rect {
                *slot = rect;
            }
        } else {
            map.insert(key.to_owned(), rect);
        }
    }

    pub fn update_icon_rects_batch(&self, rects: &[(&str, RECT)]) {
        if rects.is_empty() {
            return;
        }
        if let Ok(mut p) = self.placement.lock() {
            for &(key, rect) in rects {
                Self::upsert_icon_rect_in_place(&mut p.icon_rects, key, rect);
            }
        }
    }

    pub fn update_entry_rects_batch<'a, I>(&self, entries: I)
    where
        I: IntoIterator<Item = (&'a TrayIconEntry, RECT)>,
    {
        if let Ok(mut p) = self.placement.lock() {
            for (entry, rect) in entries {
                Self::upsert_icon_rect_in_place(&mut p.icon_rects, &entry.key, rect);
                Self::upsert_icon_rect_in_place(&mut p.icon_rects, &entry.guid_str, rect);
            }
        }
    }

    pub fn retain_live_icon_rects(&self, entries: &[TrayIconEntry]) {
        let keys: HashSet<&str> = entries
            .iter()
            .flat_map(|entry| [entry.key.as_str(), entry.guid_str.as_str()])
            .collect();
        if let Ok(mut placement) = self.placement.lock() {
            placement.icon_rects.retain(|key, _| keys.contains(key.as_str()));
        }
    }

    pub fn keep_topmost(&self, _above_overlay_z: bool, _below_hwnd: HWND) {
        if crate::native::is_screenshot_overlay_active() {
            return;
        }
        let bar_rect = self
            .placement
            .lock()
            .map(|p| p.bar_rect)
            .unwrap_or(TrayPlacementState::default().bar_rect);
        let mon_scope = monitor_bounds_for_rect(bar_rect);
        unsafe {
            let prot_below = find_lowest_protected_topmost_above(self.hwnd, mon_scope);
            let _ = SetWindowPos(
                self.hwnd,
                prot_below.unwrap_or(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        let _ = self.ensure_findwindow_topmost();
    }
}

impl Drop for TrayProxy {
    fn drop(&mut self) {
        unsafe {
            if let Some(old_tgt) = self._dcomp_target.take() {
                let _ = old_tgt.SetRoot(None);
                drop(old_tgt);
            }
            if let Some(old_vis) = self._dcomp_visual.take() {
                let _ = old_vis.SetContent(None);
                drop(old_vis);
            }
            if let Some(old_dev) = self._dcomp_device.take() {
                let _ = old_dev.Commit();
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub(super) const PROXY_UIPI_ALLOWED_MESSAGES: [u32; 2] = [
    WM_COPYDATA,
    WM_TRAY_QUERY_USER_NOTIFICATION_STATE,
];

/// Allows lower-integrity callers (Medium-IL apps when Batten runs elevated, as well as
/// Low-IL/AppContainer callers) to deliver tray IPC and read-only notification-state queries
/// to the `Shell_TrayWnd` proxy across UIPI.
pub(super) unsafe fn configure_proxy_uipi_filters(hwnd: HWND) {
    for &msg in &PROXY_UIPI_ALLOWED_MESSAGES {
        let _ = ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, None);
    }
}

pub(super) static EXPLORER_FWD_BASE: OnceLock<Instant> = OnceLock::new();
pub(super) static EXPLORER_FWD_BACKOFF_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
pub(super) static EXPLORER_QUNS_BACKOFF_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

pub(super) fn monotonic_ms_now() -> u64 {
    let base = EXPLORER_FWD_BASE.get_or_init(Instant::now);
    base.elapsed().as_millis().min(u64::MAX as u128) as u64
}

pub(super) fn extend_atomic_deadline(slot: &AtomicU64, now_ms: u64, duration_ms: u64) {
    let target = now_ms.saturating_add(duration_ms);
    let mut cur = slot.load(Ordering::Relaxed);
    while cur < target {
        match slot.compare_exchange_weak(cur, target, Ordering::Release, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => cur = actual,
        }
    }
}

pub(super) fn deadline_allows_at(slot: &AtomicU64, now_ms: u64) -> bool {
    now_ms >= slot.load(Ordering::Acquire)
}

pub(super) fn extend_explorer_forward_backoff_at(now_ms: u64, duration_ms: u64) {
    extend_atomic_deadline(&EXPLORER_FWD_BACKOFF_UNTIL_MS, now_ms, duration_ms);
}

pub(super) fn explorer_forward_allowed_at(now_ms: u64) -> bool {
    deadline_allows_at(&EXPLORER_FWD_BACKOFF_UNTIL_MS, now_ms)
}

pub(super) fn quns_forward_allowed_at(now_ms: u64) -> bool {
    deadline_allows_at(&EXPLORER_QUNS_BACKOFF_UNTIL_MS, now_ms)
}

pub(super) fn resolve_user_notification_state_result(forwarded: Option<usize>) -> isize {
    match forwarded {
        Some(state) if state != 0 && state <= u32::MAX as usize => state as isize,
        _ => QUNS_BUSY.0 as isize,
    }
}

pub(super) unsafe fn forward_user_notification_state_to_explorer_with_backoff(
    exp: HWND,
    timeout_ms: u32,
    backoff_ms: u64,
    backoff_until_ms: &AtomicU64,
) -> Option<usize> {
    thread_local! {
        static QUNS_FORWARDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    struct Guard(&'static std::thread::LocalKey<std::cell::Cell<bool>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.with(|flag| flag.set(false));
        }
    }
    if QUNS_FORWARDING.with(|flag| flag.replace(true)) {
        return None;
    }
    let _guard = Guard(&QUNS_FORWARDING);
    let now_ms = monotonic_ms_now();
    if !deadline_allows_at(backoff_until_ms, now_ms) {
        return None;
    }
    let mut res = 0usize;
    let ok = SendMessageTimeoutW(
        exp,
        WM_TRAY_QUERY_USER_NOTIFICATION_STATE,
        WPARAM(0),
        LPARAM(0),
        SMTO_ABORTIFHUNG,
        timeout_ms,
        Some(&mut res),
    )
    .0 != 0;
    if !ok {
        if GetLastError() == ERROR_TIMEOUT {
            extend_atomic_deadline(backoff_until_ms, monotonic_ms_now(), backoff_ms);
        }
        return None;
    }
    Some(res)
}

pub(super) unsafe fn forward_user_notification_state_to_explorer(
    exp: HWND,
    timeout_ms: u32,
    backoff_ms: u64,
) -> Option<usize> {
    forward_user_notification_state_to_explorer_with_backoff(
        exp,
        timeout_ms,
        backoff_ms,
        &EXPLORER_QUNS_BACKOFF_UNTIL_MS,
    )
}

/// Suppresses synchronous `WM_COPYDATA` forwarding to Explorer during display topology or DPI transitions
/// so `proxy_wndproc` never deadlocks against Explorer's own synchronous broadcast.
pub fn notify_display_transition_grace(ms: u64) {
    extend_explorer_forward_backoff_at(monotonic_ms_now(), ms);
}

pub(super) fn explorer_forward_allowed() -> bool {
    explorer_forward_allowed_at(monotonic_ms_now())
}

pub(super) fn record_explorer_forward_timeout(backoff_ms: u64) {
    extend_explorer_forward_backoff_at(monotonic_ms_now(), backoff_ms);
}

pub(super) unsafe fn forward_copydata_to_explorer_bounded(
    exp: HWND,
    wparam: WPARAM,
    lparam: LPARAM,
    timeout_ms: u32,
    backoff_ms: u64,
) -> Option<usize> {
    if !explorer_forward_allowed() {
        return None;
    }
    let mut res = 0usize;
    let ok = SendMessageTimeoutW(
        exp,
        WM_COPYDATA,
        wparam,
        lparam,
        SMTO_ABORTIFHUNG,
        timeout_ms,
        Some(&mut res),
    )
    .0 != 0;
    if !ok && GetLastError() == ERROR_TIMEOUT {
        record_explorer_forward_timeout(backoff_ms);
        return None;
    }
    Some(res)
}

pub(super) struct ProxyState {
    icons: Arc<Mutex<Vec<TrayIconEntry>>>,
    placement: Arc<Mutex<TrayPlacementState>>,
    notify_target: isize,
    replace_native_blink: Arc<AtomicBool>,
    initial_harvest_until: Arc<Mutex<Option<Instant>>>,
}

pub(super) struct ProxyCreateParams<'a> {
    state: *mut ProxyState,
    adopted: &'a std::cell::Cell<bool>,
}

pub(super) fn resolve_shlwapi_shared_fns() -> Option<(
    unsafe extern "system" fn(HANDLE, u32) -> *mut std::ffi::c_void,
    unsafe extern "system" fn(*mut std::ffi::c_void) -> BOOL,
)> {
    static FNS: OnceLock<Option<(usize, usize)>> = OnceLock::new();
    let pair = FNS.get_or_init(|| unsafe {
        let dll = to_wide("shlwapi.dll");
        let hmod = LoadLibraryW(PCWSTR(dll.as_ptr())).ok()?;
        let p_lock = GetProcAddress(hmod, windows::core::s!("SHLockShared"))?;
        let p_unlock = GetProcAddress(hmod, windows::core::s!("SHUnlockShared"))?;
        Some((p_lock as usize, p_unlock as usize))
    });
    pair.map(|(lock_addr, unlock_addr)| unsafe {
        (std::mem::transmute(lock_addr), std::mem::transmute(unlock_addr))
    })
}

pub(super) unsafe fn sh_lock_shared(hdata: HANDLE, pid: u32) -> *mut std::ffi::c_void {
    if let Some((lock_fn, _)) = resolve_shlwapi_shared_fns() {
        return lock_fn(hdata, pid);
    }
    std::ptr::null_mut()
}

pub(super) unsafe fn sh_unlock_shared(pv: *mut std::ffi::c_void) -> bool {
    if let Some((_, unlock_fn)) = resolve_shlwapi_shared_fns() {
        return unlock_fn(pv).as_bool();
    }
    false
}

pub(super) unsafe extern "system" fn proxy_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if msg == WM_PAINT {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        FillRect(dc, &paint.rcPaint, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        let _ = EndPaint(hwnd, &paint);
        return LRESULT(0);
    }
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_NCCREATE {
        let res = DefWindowProcW(hwnd, msg, wparam, lparam);
        if res.0 != 0 {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            if !cs.lpCreateParams.is_null() {
                let params = &*(cs.lpCreateParams as *const ProxyCreateParams<'_>);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, params.state as isize);
                params.adopted.set(true);
            }
        }
        return res;
    }

    if msg == WM_TRAY_QUERY_USER_NOTIFICATION_STATE {
        let forwarded = crate::native::find_explorer_shell_tray()
            .filter(|&exp| exp != hwnd && !exp.0.is_null())
            .and_then(|exp| forward_user_notification_state_to_explorer(exp, 120, 1500));
        return LRESULT(resolve_user_notification_state_result(forwarded));
    }

    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
        as *mut ProxyState;

    if !ptr.is_null() && msg == WM_COPYDATA {
        if lparam.0 == 0 {
            return LRESULT(0);
        }
        let st = &*ptr;
        let cds = &*(lparam.0 as *const COPYDATASTRUCT);
        if cds.lpData.is_null() {
            return LRESULT(0);
        }
        if cds.dwData == 0 && cds.cbData as usize == std::mem::size_of::<AppBarMsgDataV3>() {
            let amd = &*(cds.lpData as *const AppBarMsgDataV3);
            if amd.abd.cb_size == std::mem::size_of::<AppBarDataV2>() as i32 {
                const ABM_GETSTATE: i32 = 4;
                const ABM_GETTASKBARPOS: i32 = 5;
                const ABM_ACTIVATE: i32 = 6;
                const ABM_WINDOWPOSCHANGED: i32 = 9;
                let mut handled = false;
                let mut handled_res = LRESULT(0);
                match amd.dw_message {
                    ABM_GETTASKBARPOS => {
                        if amd.h_shared_memory != 0 {
                            let shared_ptr = sh_lock_shared(
                                HANDLE(amd.h_shared_memory as isize as *mut _),
                                amd.dw_source_process_id as u32,
                            );
                            if !shared_ptr.is_null() {
                                if let Ok(place) = st.placement.lock() {
                                    let abd = &mut *(shared_ptr as *mut AppBarDataV2);
                                    abd.rc = place.bar_rect;
                                    abd.u_edge = place.bar_edge;
                                    handled = true;
                                    handled_res = LRESULT(1);
                                }
                                let _ = sh_unlock_shared(shared_ptr);
                            }
                        }
                    }
                    ABM_GETSTATE => {
                        let auto_hide = st
                            .placement
                            .lock()
                            .map(|place| place.auto_hide)
                            .unwrap_or(false);
                        handled = true;
                        handled_res = LRESULT(if auto_hide { 1 } else { 0 });
                    }
                    ABM_ACTIVATE | ABM_WINDOWPOSCHANGED => {
                        handled = true;
                        handled_res = LRESULT(1);
                    }
                    _ => {}
                }
                if handled {
                    return handled_res;
                }
                if let Some(exp) = crate::native::find_explorer_shell_tray() {
                    if exp != hwnd && !exp.0.is_null() {
                        if let Some(res) = forward_copydata_to_explorer_bounded(
                            exp, wparam, lparam, 120, 1500,
                        ) {
                            return LRESULT(res as isize);
                        }
                        return LRESULT(0);
                    }
                }
            } else if let Some(exp) = crate::native::find_explorer_shell_tray() {
                if exp != hwnd && !exp.0.is_null() {
                    if let Some(res) = forward_copydata_to_explorer_bounded(
                        exp, wparam, lparam, 120, 1500,
                    ) {
                        return LRESULT(res as isize);
                    }
                    return LRESULT(0);
                }
            }
        } else if cds.dwData == 1 && cds.cbData as usize >= std::mem::size_of::<ShellTrayDataHeader>() {
            let hdr = &*(cds.lpData as *const ShellTrayDataHeader);
            let handled_ok = handle_notify_icon(&st.icons, hdr, &st.replace_native_blink);
            if st.notify_target != 0 {
                let _ = PostMessageW(
                    HWND(st.notify_target as *mut _),
                    WM_APP_TRAY_UPDATED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            let harvest_done = st
                .initial_harvest_until
                .lock()
                .ok()
                .and_then(|g| *g)
                .map(|until| Instant::now() >= until)
                .unwrap_or(true);
            let wire_owner = hdr.nid.hwnd as i32 as isize;
            let owner_alive = wire_owner != 0 && IsWindow(HWND(wire_owner as *mut _)).as_bool();
            if should_forward_notify_to_explorer(hdr.dw_message, harvest_done, owner_alive)
                && explorer_forward_allowed()
            {
                if let Some(exp) = crate::native::find_explorer_shell_tray() {
                    if exp != hwnd && !exp.0.is_null() {
                        let timeout_ms = if harvest_done { 35 } else { 25 };
                        if forward_copydata_to_explorer_bounded(
                            exp,
                            wparam,
                            lparam,
                            timeout_ms,
                            1500,
                        )
                        .is_some()
                        {
                            let cls = to_wide("Shell_TrayWnd");
                            if !IsWindowVisible(exp).as_bool()
                                && FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
                                    .is_ok_and(|first| first != hwnd)
                            {
                                let _ = SetWindowPos(
                                    exp,
                                    hwnd,
                                    0,
                                    0,
                                    0,
                                    0,
                                    SWP_NOMOVE
                                        | SWP_NOSIZE
                                        | SWP_NOACTIVATE
                                        | SWP_NOOWNERZORDER
                                        | SWP_ASYNCWINDOWPOS,
                                );
                            }
                        }
                    }
                }
            }
            return LRESULT(if handled_ok { 1 } else { 0 });
        } else if cds.dwData == 3 && cds.cbData as usize >= std::mem::size_of::<WinNotifyIconIdentifier>() {
            let id = &*(cds.lpData as *const WinNotifyIconIdentifier);
            let guid_s = format_guid_bytes(&id.guid_item);
            let key = format!("{}:{}", id.hwnd as i32 as isize, id.u_id);
            if let Ok(place) = st.placement.lock() {
                let rc = if !guid_s.is_empty() {
                    place.icon_rects.get(&guid_s).copied()
                } else {
                    None
                }
                .or_else(|| place.icon_rects.get(&key).copied())
                .unwrap_or_else(|| {
                    if place.chevron_rect.right > place.chevron_rect.left {
                        place.chevron_rect
                    } else {
                        RECT {
                            left: (place.bar_rect.right - 120).max(place.bar_rect.left),
                            top: place.bar_rect.top,
                            right: place.bar_rect.right - 80,
                            bottom: place.bar_rect.bottom,
                        }
                    }
                });
                return match id.dw_message {
                    1 => LRESULT(make_lparam(rc.left, rc.top)),
                    2 => LRESULT(make_lparam(rc.right, rc.bottom)),
                    _ => LRESULT(0),
                };
            }
        }
    }

    if msg == WM_NCDESTROY {
        let prop_name = to_wide(TASKBAND_HWND_PROP);
        let _ = RemovePropW(hwnd, PCWSTR(prop_name.as_ptr()));
        if !ptr.is_null() {
            drop(Box::from_raw(ptr));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub(crate) struct NotifyIconWireInput {
    pub dw_message: u32,
    pub owner_hwnd: isize,
    pub owner_pid: u32,
    pub u_id: u32,
    pub u_flags: u32,
    pub u_callback_message: u32,
    pub raw_guid: String,
    pub tip: String,
    pub hidden_update: Option<bool>,
    pub u_timeout_or_version: u32,
    pub raw_hicon: u32,
    pub copied_icon: isize,
    pub copied_owner: Option<Arc<OwnedHicon>>,
    pub extracted_pixels: Option<(u32, u32, Arc<Vec<u8>>)>,
    pub(super) attention: TrayAttentionUpdate,
}

pub(super) fn matches_notify_icon(entry: &TrayIconEntry, raw_guid: &str, owner: isize, uid: u32) -> bool {
    (!raw_guid.is_empty() && entry.guid_str == raw_guid)
        || (owner != 0 && entry.owner_hwnd == owner && entry.u_id == uid)
}

pub(super) fn tooltips_compatible_for_uid_dedup(
    tip_a: &str,
    tip_b: &str,
    pix_a: &Option<(u32, u32, Arc<Vec<u8>>)>,
    pix_b: &Option<(u32, u32, Arc<Vec<u8>>)>,
) -> bool {
    tip_a.is_empty()
        || tip_b.is_empty()
        || tip_a == tip_b
        || (pix_a.is_some() && pix_a == pix_b)
}

pub(super) fn same_pid_entry_is_duplicate(
    existing: &TrayIconEntry,
    owner_pid: u32,
    uid: u32,
    raw_guid: &str,
    tip: &str,
    pixels: &Option<(u32, u32, Arc<Vec<u8>>)>,
) -> bool {
    if owner_pid == 0
        || existing.owner_pid != owner_pid
        || !raw_guid.is_empty()
        || !existing.guid_str.is_empty()
    {
        return false;
    }
    if existing.u_id == uid {
        return tooltips_compatible_for_uid_dedup(
            &existing.tooltip,
            tip,
            &existing.icon_pixels,
            pixels,
        );
    }
    existing.exe_name != "explorer.exe"
        && !tip.is_empty()
        && existing.tooltip == tip
        && existing.icon_pixels.is_some()
        && existing.icon_pixels == *pixels
}

pub(crate) fn dedup_same_pid_twins(list: &mut Vec<TrayIconEntry>) {
    if list.len() < 2 {
        return;
    }
    let mut i = 0usize;
    while i < list.len() {
        let mut j = i + 1;
        while j < list.len() {
            let is_dup = {
                let a = &list[i];
                let b = &list[j];
                same_pid_entry_is_duplicate(
                    a,
                    b.owner_pid,
                    b.u_id,
                    &b.guid_str,
                    &b.tooltip,
                    &b.icon_pixels,
                )
            };
            if is_dup {
                let dropped = list.remove(j);
                let kept = &mut list[i];
                let dropped_raw_hicon = dropped.attention.raw_hicon;
                let take_dropped_identity = (dropped.callback_msg != 0 && kept.callback_msg == 0)
                    || (dropped.callback_msg != 0
                        && kept.callback_msg != 0
                        && dropped.owner_hwnd != kept.owner_hwnd);
                if take_dropped_identity {
                    kept.owner_hwnd = dropped.owner_hwnd;
                    kept.u_id = dropped.u_id;
                    kept.key = dropped.key;
                    kept.callback_msg = dropped.callback_msg;
                    kept.version = dropped.version;
                    kept.show_standard_tip = dropped.show_standard_tip;
                    let started = kept.attention.started.max(dropped.attention.started);
                    kept.attention = dropped.attention;
                    kept.attention.started = started;
                    if kept.icon_pixels.is_some() && kept.icon_pixels != dropped.icon_pixels {
                        kept.attention.raw_hicon = 0;
                    }
                } else {
                    kept.attention.started = kept.attention.started.max(dropped.attention.started);
                }
                if kept.tooltip.is_empty() && !dropped.tooltip.is_empty() {
                    kept.tooltip = dropped.tooltip;
                }
                if kept.icon_pixels.is_none() && dropped.icon_pixels.is_some() {
                    kept.icon_pixels = dropped.icon_pixels;
                    kept.attention.raw_hicon = dropped_raw_hicon;
                    kept.icon_rev = kept.icon_rev.wrapping_add(1).max(1);
                }
                if kept.hicon == 0 && dropped.hicon != 0 {
                    kept.hicon = dropped.hicon;
                    kept.hicon_owner = dropped.hicon_owner;
                }
                if kept.exe_name.is_empty() && !dropped.exe_name.is_empty() {
                    kept.exe_name = dropped.exe_name;
                }
                if kept.exe_path.is_empty() && !dropped.exe_path.is_empty() {
                    kept.exe_path = dropped.exe_path;
                }
            } else {
                j += 1;
            }
        }
        i += 1;
    }
}

pub(crate) fn apply_notify_icon_state_transition(
    list: &mut Vec<TrayIconEntry>,
    input: NotifyIconWireInput,
    replace_native_blink: bool,
    resolve_exe: impl Fn(isize) -> (String, String),
) -> bool {
    let owner = input.owner_hwnd;
    let uid = input.u_id;
    let explicit_guid = (input.u_flags & NIF_GUID) != 0 && !input.raw_guid.is_empty();

    let find_pos = |list: &[TrayIconEntry]| -> Option<usize> {
        list.iter().position(|e| matches_notify_icon(e, &input.raw_guid, owner, uid))
    };

    match input.dw_message {
        NIM_DELETE => {
            if let Some(pos) = find_pos(list) {
                let _ = list.remove(pos);
                true
            } else {
                false
            }
        }
        NIM_SETVERSION => {
            if input.u_timeout_or_version > 4 {
                return false;
            }
            if let Some(pos) = find_pos(list) {
                list[pos].version = input.u_timeout_or_version;
                return true;
            }
            if owner != 0 {
                let mut matches = list.iter().enumerate().filter(|(_, e)| e.owner_hwnd == owner);
                if let (Some((only_pos, _)), None) = (matches.next(), matches.next()) {
                    list[only_pos].version = input.u_timeout_or_version;
                    return true;
                }
            }
            false
        }
        NIM_ADD | NIM_MODIFY => {
            let exact_pos = find_pos(list);
            let same_pid_dup = if exact_pos.is_none() {
                list.iter().position(|e| {
                    same_pid_entry_is_duplicate(
                        e,
                        input.owner_pid,
                        uid,
                        &input.raw_guid,
                        &input.tip,
                        &input.extracted_pixels,
                    )
                })
            } else {
                None
            };
            if let Some(pos) = exact_pos.or(same_pid_dup) {
                let matched_via_same_pid = exact_pos.is_none();
                let allow_owner_switch = !matched_via_same_pid
                    || input.u_callback_message != 0
                    || list[pos].callback_msg == 0;
                let owner_or_uid_changed = {
                    let entry = &list[pos];
                    owner != 0 && allow_owner_switch && (entry.owner_hwnd != owner || entry.u_id != uid)
                };
                let resolved_owner_exe = if owner_or_uid_changed || (owner != 0 && list[pos].exe_path.is_empty()) {
                    Some(resolve_exe(owner))
                } else {
                    None
                };

                let entry = &mut list[pos];
                if entry.attention.observe(
                    input.attention.visual,
                    input.attention.balloon_hash,
                    input.dw_message == NIM_MODIFY,
                    Instant::now(),
                ) && replace_native_blink
                {
                    entry.attention.steady_art = Some(TrayArtwork {
                        revision: entry.icon_rev,
                        hicon: entry.hicon,
                        _hicon_owner: entry.hicon_owner.clone(),
                        pixels: entry.icon_pixels.clone(),
                    });
                }
                if !replace_native_blink {
                    entry.attention.steady_art = None;
                }
                if input.owner_pid != 0 {
                    entry.owner_pid = input.owner_pid;
                }
                let stable_id_was_key = entry.stable_id == entry.key;
                if owner_or_uid_changed {
                    entry.owner_hwnd = owner;
                    entry.u_id = uid;
                    entry.attention.raw_hicon = 0;
                    entry.key = format!("{owner}:{uid}");
                }
                if explicit_guid || (entry.guid_str.is_empty() && !input.raw_guid.is_empty()) {
                    if entry.stable_id.is_empty() || stable_id_was_key {
                        entry.stable_id = input.raw_guid.clone();
                    }
                    entry.guid_str = input.raw_guid;
                }
                if ((input.u_flags & NIF_MESSAGE) != 0 && input.u_callback_message != 0)
                    || (entry.callback_msg == 0 && input.u_callback_message != 0)
                {
                    entry.callback_msg = input.u_callback_message;
                }
                if (input.u_flags & NIF_TIP) != 0 && !input.tip.is_empty() {
                    entry.tooltip = input.tip;
                }
                if (input.u_flags & NIF_SHOWTIP) != 0 {
                    entry.show_standard_tip = true;
                }
                if let Some((en, ep)) = resolved_owner_exe {
                    if !en.is_empty() && (owner_or_uid_changed || entry.exe_name.is_empty()) {
                        entry.exe_name = en;
                    }
                    if !ep.is_empty() && (owner_or_uid_changed || entry.exe_path.is_empty()) {
                        entry.exe_path = ep;
                    }
                    if entry.guid_str.is_empty() && !entry.exe_name.is_empty() && stable_id_was_key {
                        entry.stable_id = format!("{}:{uid}", entry.exe_name);
                    }
                }
                if input.attention.visual == Some(TrayVisual::Blank) {
                    entry.attention.raw_hicon = 0;
                    if !replace_native_blink {
                        entry.show_native_blank();
                    }
                } else if input.extracted_pixels.is_some() || input.copied_icon != 0 {
                    entry.attention.native_blank = false;
                    entry.attention.raw_hicon = input.raw_hicon;
                    if let Some(new_owner) = input.copied_owner {
                        entry.hicon = new_owner.0;
                        entry.hicon_owner = Some(new_owner);
                    }
                    if input.extracted_pixels.is_none() || entry.icon_pixels != input.extracted_pixels {
                        entry.icon_rev = entry.icon_rev.wrapping_add(1).max(1);
                    }
                    entry.icon_pixels = input.extracted_pixels;
                }
                if let Some(h) = input.hidden_update {
                    entry.hidden = h;
                    if h && input.u_flags & NIF_ICON != 0 && input.raw_hicon != entry.attention.raw_hicon {
                        entry.attention.raw_hicon = 0;
                    }
                }
                let changed = if input.dw_message == NIM_ADD {
                    true
                } else {
                    entry.callback_msg != 0
                };
                dedup_same_pid_twins(list);
                changed
            } else {
                if owner == 0 {
                    return false;
                }
                let (exe_name, exe_path) = resolve_exe(owner);
                if is_hidden_win11_shell_tray_guid(&input.raw_guid, &exe_path, &input.tip) {
                    return false;
                }
                let has_callback =
                    (input.u_flags & NIF_MESSAGE) != 0 && input.u_callback_message != 0;
                if input.dw_message == NIM_MODIFY && !has_callback {
                    return false;
                }
                if input.dw_message == NIM_ADD
                    || input.copied_icon != 0
                    || input.extracted_pixels.is_some()
                    || !input.tip.is_empty()
                    || input.u_callback_message != 0
                {
                    let key = format!("{owner}:{uid}");
                    let guid_str = if explicit_guid {
                        input.raw_guid
                    } else {
                        String::new()
                    };
                    let stable_id = if !guid_str.is_empty() {
                        guid_str.clone()
                    } else if !exe_name.is_empty() {
                        format!("{exe_name}:{uid}")
                    } else {
                        key.clone()
                    };
                    let mut attention = TrayAttention::default();
                    attention.observe(
                        input.attention.visual,
                        input.attention.balloon_hash,
                        false,
                        Instant::now(),
                    );
                    let blank_icon = input.attention.visual == Some(TrayVisual::Blank);
                    attention.native_blank = blank_icon && !replace_native_blink;
                    attention.raw_hicon = if blank_icon { 0 } else { input.raw_hicon };
                    list.push(TrayIconEntry {
                        key,
                        stable_id,
                        owner_hwnd: owner,
                        owner_pid: input.owner_pid,
                        u_id: uid,
                        callback_msg: if (input.u_flags & NIF_MESSAGE) != 0 {
                            input.u_callback_message
                        } else {
                            0
                        },
                        hicon: if blank_icon { 0 } else { input.copied_icon },
                        hicon_owner: input.copied_owner.filter(|_| !blank_icon),
                        icon_pixels: input.extracted_pixels.filter(|_| !blank_icon),
                        icon_rev: 1,
                        tooltip: input.tip,
                        exe_name,
                        exe_path,
                        guid_str,
                        hidden: input.hidden_update.unwrap_or(false),
                        version: 0,
                        show_standard_tip: (input.u_flags & NIF_SHOWTIP) != 0,
                        attention,
                    });
                    dedup_same_pid_twins(list);
                }
                input.dw_message == NIM_ADD
            }
        }
        _ => false,
    }
}

pub(super) unsafe fn handle_notify_icon(
    icons: &Arc<Mutex<Vec<TrayIconEntry>>>,
    hdr: &ShellTrayDataHeader,
    replace_native_blink: &AtomicBool,
) -> bool {
    let nid = &hdr.nid;
    let owner = nid.hwnd as i32 as isize;
    let mut owner_pid = 0u32;
    if owner != 0 {
        GetWindowThreadProcessId(HWND(owner as *mut _), Some(&mut owner_pid));
    }
    let uid = nid.u_id;
    let raw_guid = format_guid_bytes(&nid.guid_item);
    let modifies_icon = hdr.dw_message == NIM_MODIFY;

    let (tip, hidden_update, copied_owner, copied_icon, extracted_pixels, attention) =
        if matches!(hdr.dw_message, NIM_ADD | NIM_MODIFY) {
            let hidden_update =
                parse_notify_icon_hidden(nid.u_flags, nid.dw_state, nid.dw_state_mask);
            let has_icon = nid.u_flags & NIF_ICON != 0;
            let hiding = modifies_icon && hidden_update == Some(true);
            let existing_matched = if modifies_icon {
                let Ok(list) = icons.lock() else {
                    return false;
                };
                list.iter().any(|e| matches_notify_icon(e, &raw_guid, owner, uid))
            } else {
                false
            };
            let tip = if nid.u_flags & NIF_TIP != 0 || !existing_matched {
                let tip_len = nid.sz_tip.iter().position(|&c| c == 0).unwrap_or(nid.sz_tip.len());
                String::from_utf16_lossy(&nid.sz_tip[..tip_len])
            } else {
                String::new()
            };
            let extract = has_icon && nid.h_icon != 0 && !hiding;
            let raw_icon_h = HICON(nid.h_icon as i32 as isize as *mut _);
            let copied_owner = if extract {
                windows::Win32::UI::WindowsAndMessaging::CopyIcon(raw_icon_h)
                    .ok()
                    .filter(|h| !h.0.is_null())
                    .map(|h| Arc::new(OwnedHicon(h.0 as isize)))
            } else {
                None
            };
            let copied_icon = copied_owner.as_ref().map(|o| o.0).unwrap_or(0);
            let extracted_pixels = if extract {
                let try_h = if copied_icon != 0 {
                    HICON(copied_icon as *mut _)
                } else {
                    raw_icon_h
                };
                extract_hicon_premul_bgra(try_h)
                    .or_else(|| {
                        if copied_icon != 0 && try_h != raw_icon_h {
                            extract_hicon_premul_bgra(raw_icon_h)
                        } else {
                            None
                        }
                    })
                    .map(|(w, h, px)| (w, h, Arc::new(px)))
            } else {
                None
            };
            let visual = if !has_icon || hiding {
                None
            } else if nid.h_icon == 0 {
                Some(TrayVisual::Blank)
            } else {
                extracted_pixels.as_ref().map(|pixels| {
                    if pixels.2.chunks_exact(4).all(|pixel| pixel[3] == 0) {
                        TrayVisual::Blank
                    } else {
                        let mut hash = DefaultHasher::new();
                        pixels.hash(&mut hash);
                        TrayVisual::Pixels(hash.finish())
                    }
                })
            };
            let balloon_hash = if nid.u_flags & NIF_INFO != 0 && nid.sz_info[0] != 0 {
                let info_len = nid.sz_info.iter().position(|&c| c == 0).unwrap_or(nid.sz_info.len());
                let title_len = nid
                    .sz_info_title
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(nid.sz_info_title.len());
                let mut hasher = DefaultHasher::new();
                nid.sz_info_title[..title_len].hash(&mut hasher);
                nid.sz_info[..info_len].hash(&mut hasher);
                Some(hasher.finish())
            } else {
                None
            };
            let attention = TrayAttentionUpdate {
                visual,
                balloon_hash,
            };
            (tip, hidden_update, copied_owner, copied_icon, extracted_pixels, attention)
        } else {
            (String::new(), None, None, 0, None, TrayAttentionUpdate::default())
        };
    let Ok(mut list) = icons.lock() else {
        return false;
    };
    apply_notify_icon_state_transition(
        &mut list,
        NotifyIconWireInput {
            dw_message: hdr.dw_message,
            owner_hwnd: owner,
            owner_pid,
            u_id: uid,
            u_flags: nid.u_flags,
            u_callback_message: nid.u_callback_message,
            raw_guid,
            tip,
            hidden_update,
            u_timeout_or_version: nid.u_timeout_or_version,
            raw_hicon: nid.h_icon,
            copied_icon,
            copied_owner,
            extracted_pixels,
            attention,
        },
        replace_native_blink.load(Ordering::Relaxed),
        resolve_exe_info_for_hwnd,
    )
}

