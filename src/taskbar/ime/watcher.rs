use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) struct PendingImeToggle {
    pub(super) icon_rect: RECT,
    pub(super) anchor_pt: POINT,
    pub(super) fallback_fg: isize,
    pub(super) extra_tid: u32,
}

pub(super) struct PendingImeActivate {
    pub(super) prof: ImeProfileInfo,
    pub(super) restore_fg: isize,
    pub(super) done: Option<Arc<(Mutex<Option<bool>>, Condvar)>>,
}

pub(super) const IME_WATCHER_STOP_TIMEOUT: Duration = Duration::from_millis(250);

pub(super) struct ImeWatcherRunState {
    pub(super) stop: AtomicBool,
    pub(super) done: Mutex<bool>,
    pub(super) done_cv: Condvar,
}

impl ImeWatcherRunState {
    pub(super) fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
            done: Mutex::new(false),
            done_cv: Condvar::new(),
        }
    }

    pub(super) fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    pub(super) fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub(super) fn mark_done(&self) {
        if let Ok(mut done) = self.done.lock() {
            *done = true;
            self.done_cv.notify_all();
        }
    }

    pub(super) fn wait_done_timeout(&self, timeout: Duration) -> bool {
        let Ok(done) = self.done.lock() else {
            return false;
        };
        let Ok((done, _)) = self.done_cv.wait_timeout_while(done, timeout, |done| !*done) else {
            return false;
        };
        *done
    }
}

pub(super) struct WatcherDoneGuard(pub(super) Arc<ImeWatcherRunState>);

impl Drop for WatcherDoneGuard {
    fn drop(&mut self) {
        self.0.mark_done();
    }
}

pub(super) struct ImeWatcherHandle {
    pub(super) state: Arc<ImeWatcherRunState>,
    pub(super) join: std::thread::JoinHandle<()>,
}

pub(super) static IME_WAKE_EVENT: OnceLock<isize> = OnceLock::new();
pub(super) static IME_SWITCH_KEY_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static IME_WATCHER_NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);
pub(super) static IME_WATCHER_FALLBACK_FG: AtomicIsize = AtomicIsize::new(0);
pub(super) static IME_WATCHER_ENABLED: AtomicBool = AtomicBool::new(false);
pub(super) static IME_WATCHER_HAS_KB_HOOK: AtomicBool = AtomicBool::new(false);
pub(super) static IME_WATCHER_TID: AtomicU32 = AtomicU32::new(0);
pub(super) static IME_PENDING_TOGGLE: Mutex<Option<PendingImeToggle>> = Mutex::new(None);
pub(super) static IME_PENDING_ACTIVATE: Mutex<Option<PendingImeActivate>> = Mutex::new(None);
pub(super) static IME_LATEST_STATUS: Mutex<Option<ImeStatus>> = Mutex::new(None);
pub(super) static IME_WATCHER_HANDLE: Mutex<Option<ImeWatcherHandle>> = Mutex::new(None);

pub(crate) fn compute_ime_watcher_wait_ms(
    enabled: bool,
    followup_stage: u8,
    kb_hook_active: bool,
) -> u32 {
    if !enabled {
        return INFINITE;
    }
    match followup_stage {
        1 => 45,
        2 => 120,
        _ => {
            if kb_hook_active {
                INFINITE
            } else {
                1200
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImeModeChangeSig {
    pub glyph: String,
    pub tooltip: String,
    pub icon_hash: Option<u64>,
}

pub(crate) fn ime_mode_change_signature(mode: &InputSwitchModeSnapshot) -> Option<ImeModeChangeSig> {
    if mode.disabled || mode.hidden {
        return None;
    }
    let icon_hash = mode.icon.as_ref().map(|ic| ic.hash);
    if mode.glyph.is_empty() && mode.tooltip.is_empty() && icon_hash.is_none() {
        return None;
    }
    Some(ImeModeChangeSig {
        glyph: mode.glyph.clone(),
        tooltip: mode.tooltip.clone(),
        icon_hash,
    })
}

pub(crate) fn resolve_ime_click_geometry(
    icon_rect: RECT,
    anchor_pt: POINT,
    fallback_cursor: POINT,
) -> (POINT, RECT) {
    if icon_rect.right > icon_rect.left && icon_rect.bottom > icon_rect.top {
        let pt_inside = anchor_pt.x >= icon_rect.left
            && anchor_pt.x < icon_rect.right
            && anchor_pt.y >= icon_rect.top
            && anchor_pt.y < icon_rect.bottom;
        let click_pt = if pt_inside {
            anchor_pt
        } else {
            POINT {
                x: (icon_rect.left + icon_rect.right) / 2,
                y: (icon_rect.top + icon_rect.bottom) / 2,
            }
        };
        (click_pt, icon_rect)
    } else {
        let click_pt = if anchor_pt.x != 0 || anchor_pt.y != 0 {
            anchor_pt
        } else {
            fallback_cursor
        };
        let click_rc = RECT {
            left: click_pt.x - 12,
            top: click_pt.y - 12,
            right: click_pt.x + 12,
            bottom: click_pt.y + 12,
        };
        (click_pt, click_rc)
    }
}

pub(crate) fn did_ime_mode_change(
    before_is_seq: u64,
    after_is_seq: u64,
    before_mode: Option<&ImeModeChangeSig>,
    after_mode: Option<&ImeModeChangeSig>,
    before_imm_zh: Option<bool>,
    after_imm_zh: Option<bool>,
) -> bool {
    if after_is_seq != before_is_seq {
        return true;
    }
    if before_mode.is_some() && after_mode.is_some() && after_mode != before_mode {
        return true;
    }
    before_imm_zh.is_some() && after_imm_zh.is_some() && after_imm_zh != before_imm_zh
}

pub(crate) fn should_accept_imm_toggle_result(
    imm_ok: bool,
    before_is_seq: u64,
    after_is_seq: u64,
    before_mode: Option<&ImeModeChangeSig>,
    after_mode: Option<&ImeModeChangeSig>,
) -> bool {
    if !imm_ok {
        return false;
    }
    if before_mode.is_none() {
        return true;
    }
    after_is_seq != before_is_seq || (after_mode.is_some() && after_mode != before_mode)
}

pub(super) fn get_or_init_ime_wake_event() -> Option<HANDLE> {
    let raw = *IME_WAKE_EVENT.get_or_init(|| unsafe {
        CreateEventW(None, false, false, PCWSTR::null())
            .map(|event| event.0 as isize)
            .unwrap_or(0)
    });
    (raw != 0).then(|| HANDLE(raw as *mut _))
}

#[inline]
pub(super) fn signal_ime_wake_event() {
    if let Some(&raw) = IME_WAKE_EVENT.get() {
        if raw != 0 {
            unsafe {
                let _ = SetEvent(HANDLE(raw as *mut _));
            }
        }
    }
}

/// Lock-free wake triggered directly from `WH_KEYBOARD_LL` on Shift / Ctrl+Space / CapsLock / Kana.
pub fn notify_ime_switch_key() {
    if !IME_WATCHER_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    IME_SWITCH_KEY_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
}

pub fn notify_ime_foreground_changed(fallback_fg: Option<HWND>) {
    if let Some(h) = fallback_fg {
        if !h.0.is_null() {
            IME_WATCHER_FALLBACK_FG.store(h.0 as isize, Ordering::Release);
        }
    }
    if IME_WATCHER_ENABLED.load(Ordering::Relaxed) {
        signal_ime_wake_event();
    }
}

pub fn request_ime_refresh_async(fallback_fg: Option<HWND>) {
    if let Some(h) = fallback_fg {
        if !h.0.is_null() {
            IME_WATCHER_FALLBACK_FG.store(h.0 as isize, Ordering::Release);
        }
    }
    IME_SWITCH_KEY_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
}

pub fn request_ime_toggle_async(
    icon_rect: RECT,
    anchor_pt: POINT,
    fallback_fg: Option<HWND>,
    extra_tid: u32,
) {
    let fb_raw = fallback_fg.map(|h| h.0 as isize).unwrap_or(0);
    if fb_raw != 0 {
        IME_WATCHER_FALLBACK_FG.store(fb_raw, Ordering::Release);
    }
    if let Ok(mut guard) = IME_PENDING_TOGGLE.lock() {
        *guard = Some(PendingImeToggle {
            icon_rect,
            anchor_pt,
            fallback_fg: fb_raw,
            extra_tid,
        });
    }
    signal_ime_wake_event();
}

pub fn take_latest_ime_status() -> Option<ImeStatus> {
    IME_LATEST_STATUS.lock().ok().and_then(|mut g| g.take())
}

pub fn set_ime_watcher_flags(show_ime: bool, kb_hook_active: bool) {
    let prev_show = IME_WATCHER_ENABLED.swap(show_ime, Ordering::SeqCst);
    let prev_kb = IME_WATCHER_HAS_KB_HOOK.swap(kb_hook_active, Ordering::SeqCst);
    if show_ime && (!prev_show || (prev_kb && !kb_hook_active)) {
        signal_ime_wake_event();
    }
}

pub(crate) fn should_freeze_ime_for_foreground(
    is_self_pid: bool,
    visible: bool,
    width: i32,
    height: i32,
    ex_style: u32,
    class_name: &str,
) -> bool {
    if is_self_pid {
        return !matches!(
            class_name,
            "BattenSearchEditHost"
                | "BattenStartMenu"
                | "BattenLauncher"
                | "FluentBarSettingsV3"
        );
    }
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
}

pub(super) fn foreground_should_freeze_ime_watcher() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let is_self_pid = pid != 0 && pid == GetCurrentProcessId();
        let visible = IsWindowVisible(fg).as_bool();
        let mut rc = RECT::default();
        let (width, height) = if GetWindowRect(fg, &mut rc).is_ok() {
            (rc.right - rc.left, rc.bottom - rc.top)
        } else {
            (0, 0)
        };
        let ex_style = GetWindowLongPtrW(fg, GWL_EXSTYLE) as u32;
        let mut cls = [0u16; 96];
        let clen = GetClassNameW(fg, &mut cls).max(0) as usize;
        let cname = String::from_utf16_lossy(&cls[..clen]);
        should_freeze_ime_for_foreground(is_self_pid, visible, width, height, ex_style, &cname)
    }
}

pub(super) fn publish_ime_status_if_changed(
    state: &ImeWatcherRunState,
    last_published: &mut Option<ImeStatus>,
    status: ImeStatus,
) -> bool {
    if last_published.as_ref() == Some(&status) {
        return false;
    }
    let Ok(mut slot) = IME_LATEST_STATUS.lock() else {
        return false;
    };
    // Hold the slot through the notification so shutdown can drain both together.
    if state.is_stopped() {
        return false;
    }
    *last_published = Some(status.clone());
    *slot = Some(status);
    let notify_raw = IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire);
    if notify_raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(notify_raw as *mut _),
                crate::native::WM_APP_IME_UPDATED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    true
}

pub(super) fn drain_pending_ime_activate_cancelled() {
    if let Ok(mut pending) = IME_PENDING_ACTIVATE.lock() {
        if let Some(act) = pending.take() {
            if let Some(done) = act.done {
                let (mtx, cv) = &*done;
                if let Ok(mut res) = mtx.lock() {
                    *res = Some(false);
                    cv.notify_all();
                }
            }
        }
    }
}

pub(super) fn run_ime_watcher_loop(state: Arc<ImeWatcherRunState>, ev_raw: isize) {
    let _done = WatcherDoneGuard(Arc::clone(&state));
    if state.is_stopped() {
        return;
    }
    IME_WATCHER_TID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let prof_mgr = (!state.is_stopped())
        .then(|| unsafe {
            CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
                &CLSID_TF_InputProcessorProfiles,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .ok()
        })
        .flatten();
    let lbm = (!state.is_stopped())
        .then(|| unsafe {
            CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
                .ok()
        })
        .flatten();
    let input_switch = (!state.is_stopped())
        .then(|| InputSwitchClient::new(true))
        .flatten();
    if !state.is_stopped() {
        drain_sta_messages(&|| state.is_stopped());
    }

    let mut last_published: Option<ImeStatus> = None;
    let mut last_switch_seq = IME_SWITCH_KEY_SEQ.load(Ordering::Acquire);
    let mut last_input_switch_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
    let mut followup_stage: u8 = 0;

    let handles = [HANDLE(ev_raw as *mut _)];
    while !state.is_stopped() {
        drain_sta_messages(&|| state.is_stopped());
        if state.is_stopped() {
            break;
        }
        let enabled = IME_WATCHER_ENABLED.load(Ordering::Acquire);
        let kb_hook = IME_WATCHER_HAS_KB_HOOK.load(Ordering::Acquire);
        let wait_ms = compute_ime_watcher_wait_ms(enabled, followup_stage, kb_hook);
        let wr = unsafe {
            MsgWaitForMultipleObjectsEx(
                Some(&handles),
                wait_ms,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if state.is_stopped() {
            // An exiting waiter can consume the auto-reset event for its successor.
            if wr == WAIT_OBJECT_0 {
                signal_ime_wake_event();
            }
            break;
        }
        if wr == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
            drain_sta_messages(&|| state.is_stopped());
            continue;
        }

        let pending_activate = IME_PENDING_ACTIVATE.lock().ok().and_then(|mut pending| {
            if state.is_stopped() {
                None
            } else {
                pending.take()
            }
        });
        if state.is_stopped() {
            break;
        }
        if let Some(act) = pending_activate {
            if !act.prof.enabled {
                let _ = set_ime_profile_enabled(&act.prof, true);
            }
            if act.restore_fg != 0
                && restore_external_foreground_for_ime_switch(Some(HWND(act.restore_fg as *mut _)))
            {
                pump_sta_messages_for(Duration::from_millis(15), || state.is_stopped());
            }
            if state.is_stopped() {
                if let Some(done) = act.done {
                    let (mtx, cv) = &*done;
                    if let Ok(mut res) = mtx.lock() {
                        *res = Some(false);
                        cv.notify_all();
                    }
                }
                break;
            }
            let ok = activate_ime_profile_with_client(
                input_switch.as_ref(),
                prof_mgr.as_ref(),
                &act.prof,
            );
            pump_sta_messages_for(Duration::from_millis(25), || state.is_stopped());
            if let Some(snap) = input_switch
                .as_ref()
                .and_then(|sw| sw.get_current_profile())
                .filter(InputSwitchSnapshot::is_meaningful)
            {
                store_last_input_switch_snapshot(Some(snap));
            }
            if let Some(done) = act.done {
                let (mtx, cv) = &*done;
                if let Ok(mut res) = mtx.lock() {
                    *res = Some(ok);
                    cv.notify_all();
                }
            }
            if state.is_stopped() {
                break;
            }
            if IME_WATCHER_ENABLED.load(Ordering::Acquire) {
                let fb_raw = IME_WATCHER_FALLBACK_FG.load(Ordering::Acquire);
                let fb_hwnd = (fb_raw != 0).then(|| HWND(fb_raw as *mut _));
                let st = query_ime_status_inner(
                    fb_hwnd,
                    prof_mgr.as_ref(),
                    lbm.as_ref(),
                    input_switch.as_ref(),
                    true,
                    last_published.as_ref(),
                );
                if publish_ime_status_if_changed(&state, &mut last_published, st) {
                    followup_stage = 0;
                } else {
                    followup_stage = 1;
                }
            }
            last_switch_seq = IME_SWITCH_KEY_SEQ.load(Ordering::Acquire);
            last_input_switch_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
            continue;
        }

        if !IME_WATCHER_ENABLED.load(Ordering::Acquire) {
            followup_stage = 0;
            continue;
        }

        let pending_toggle = IME_PENDING_TOGGLE.lock().ok().and_then(|mut pending| {
            if state.is_stopped() { None } else { pending.take() }
        });
        if state.is_stopped() {
            break;
        }
        if let Some(tog) = pending_toggle {
            let fb_hwnd = (tog.fallback_fg != 0).then(|| HWND(tog.fallback_fg as *mut _));
            if restore_external_foreground_for_ime_switch(fb_hwnd) {
                pump_sta_messages_for(Duration::from_millis(15), || state.is_stopped());
            }
            if state.is_stopped() {
                break;
            }
            let fallback_cursor = if !(tog.icon_rect.right > tog.icon_rect.left
                && tog.icon_rect.bottom > tog.icon_rect.top)
                && tog.anchor_pt.x == 0
                && tog.anchor_pt.y == 0
            {
                let mut cur = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut cur);
                }
                cur
            } else {
                POINT::default()
            };
            let (click_pt, click_rc) =
                resolve_ime_click_geometry(tog.icon_rect, tog.anchor_pt, fallback_cursor);

            let before_is_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
            let before_mode = input_switch.as_ref().and_then(|sw| sw.get_current_ime_mode_item());
            let before_mode_sig = before_mode.as_ref().and_then(ime_mode_change_signature);
            let before_imm_zh = query_foreground_imm_chinese_mode(fb_hwnd);
            let mut toggled = false;

            if let Some(sw) = input_switch.as_ref() {
                if !before_mode.as_ref().is_some_and(|m| m.disabled || m.hidden) {
                    let hr = sw.click_ime_mode_item(INPUT_SWITCH_IME_CLICK_LEFT, click_pt, &click_rc);
                    if hr == S_OK {
                        pump_sta_messages_for(Duration::from_millis(120), || {
                            state.is_stopped()
                                || IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire) != before_is_seq
                        });
                        drain_sta_messages(&|| state.is_stopped());
                        if state.is_stopped() {
                            break;
                        }
                        let after_is_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
                        let after_mode_sig = sw
                            .get_current_ime_mode_item()
                            .as_ref()
                            .and_then(ime_mode_change_signature);
                        let after_imm_zh = query_foreground_imm_chinese_mode(fb_hwnd);
                        toggled = did_ime_mode_change(
                            before_is_seq,
                            after_is_seq,
                            before_mode_sig.as_ref(),
                            after_mode_sig.as_ref(),
                            before_imm_zh,
                            after_imm_zh,
                        );
                    }
                }
            }

            if !toggled && !state.is_stopped() {
                let tsf_ok = try_native_tsf_left_click_with_com(
                    click_rc,
                    click_pt,
                    tog.extra_tid,
                    lbm.as_ref(),
                    || state.is_stopped(),
                );
                if state.is_stopped() {
                    break;
                }
                if tsf_ok {
                    pump_sta_messages_for(Duration::from_millis(60), || {
                        state.is_stopped()
                            || IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire) != before_is_seq
                    });
                    drain_sta_messages(&|| state.is_stopped());
                    if state.is_stopped() {
                        break;
                    }
                    if input_switch.is_none() && before_imm_zh.is_none() {
                        toggled = true;
                    } else {
                        let after_is_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
                        let after_mode_sig = input_switch
                            .as_ref()
                            .and_then(|sw| sw.get_current_ime_mode_item())
                            .as_ref()
                            .and_then(ime_mode_change_signature);
                        let after_imm_zh = query_foreground_imm_chinese_mode(fb_hwnd);
                        toggled = did_ime_mode_change(
                            before_is_seq,
                            after_is_seq,
                            before_mode_sig.as_ref(),
                            after_mode_sig.as_ref(),
                            before_imm_zh,
                            after_imm_zh,
                        );
                    }
                }
            }

            if !toggled && !state.is_stopped() {
                let imm_ok = try_toggle_ime_via_imm_control(fb_hwnd, || state.is_stopped());
                if state.is_stopped() {
                    break;
                }
                if imm_ok {
                    if before_mode_sig.is_some() {
                        pump_sta_messages_for(Duration::from_millis(60), || {
                            state.is_stopped()
                                || IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire) != before_is_seq
                        });
                        drain_sta_messages(&|| state.is_stopped());
                        if state.is_stopped() {
                            break;
                        }
                        let after_is_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
                        let after_mode_sig = input_switch
                            .as_ref()
                            .and_then(|sw| sw.get_current_ime_mode_item())
                            .as_ref()
                            .and_then(ime_mode_change_signature);
                        toggled = should_accept_imm_toggle_result(
                            true,
                            before_is_seq,
                            after_is_seq,
                            before_mode_sig.as_ref(),
                            after_mode_sig.as_ref(),
                        );
                    } else {
                        toggled = true;
                    }
                }
            }

            if !toggled && !state.is_stopped() {
                unsafe {
                    send_shift_tap_fallback(|| state.is_stopped());
                }
                pump_sta_messages_for(Duration::from_millis(50), || {
                    state.is_stopped()
                        || IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire) != before_is_seq
                });
                drain_sta_messages(&|| state.is_stopped());
                if state.is_stopped() {
                    break;
                }
            }
            let st = query_ime_status_inner(
                fb_hwnd,
                prof_mgr.as_ref(),
                lbm.as_ref(),
                input_switch.as_ref(),
                true,
                last_published.as_ref(),
            );
            if publish_ime_status_if_changed(&state, &mut last_published, st) {
                followup_stage = 0;
            } else {
                followup_stage = 1;
            }
            last_switch_seq = IME_SWITCH_KEY_SEQ.load(Ordering::Acquire);
            last_input_switch_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
            continue;
        }

        let fb_raw = IME_WATCHER_FALLBACK_FG.load(Ordering::Acquire);
        let fb_hwnd = (fb_raw != 0).then(|| HWND(fb_raw as *mut _));

        if wr == WAIT_OBJECT_0 {
            let cur_seq = IME_SWITCH_KEY_SEQ.load(Ordering::Acquire);
            let is_switch = cur_seq != last_switch_seq;
            last_switch_seq = cur_seq;
            let cur_is_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
            let is_input_switch_event = cur_is_seq != last_input_switch_seq;
            last_input_switch_seq = cur_is_seq;
            if !is_switch
                && !is_input_switch_event
                && last_published.is_some()
                && foreground_should_freeze_ime_watcher()
            {
                continue;
            }
            let delay_ms = if is_input_switch_event && !is_switch {
                0
            } else if is_switch {
                12
            } else {
                20
            };
            if delay_ms > 0 {
                pump_sta_messages_for(Duration::from_millis(delay_ms), || state.is_stopped());
                if state.is_stopped() {
                    break;
                }
            }
            let st = query_ime_status_inner(
                fb_hwnd,
                prof_mgr.as_ref(),
                lbm.as_ref(),
                input_switch.as_ref(),
                true,
                last_published.as_ref(),
            );
            if publish_ime_status_if_changed(&state, &mut last_published, st) {
                followup_stage = 0;
            } else if is_switch {
                followup_stage = 1;
            }
        } else {
            if followup_stage == 0
                && last_published.is_some()
                && foreground_should_freeze_ime_watcher()
            {
                continue;
            }
            let st = query_ime_status_inner(
                fb_hwnd,
                prof_mgr.as_ref(),
                lbm.as_ref(),
                input_switch.as_ref(),
                true,
                last_published.as_ref(),
            );
            if publish_ime_status_if_changed(&state, &mut last_published, st) {
                followup_stage = 0;
            } else {
                followup_stage = match followup_stage {
                    1 => 2,
                    _ => 0,
                };
            }
        }
    }

    IME_WATCHER_TID.store(0, Ordering::Release);
    drain_pending_ime_activate_cancelled();
    store_last_input_switch_snapshot(None);
    drop(input_switch);
    drop(lbm);
    drop(prof_mgr);
    if com_hr.is_ok() {
        unsafe {
            CoUninitialize();
        }
    }
}

pub fn start_ime_watcher(notify_hwnd: HWND) {
    let Ok(mut handle) = IME_WATCHER_HANDLE.lock() else {
        return;
    };
    stop_ime_watcher_run(handle.take());
    if notify_hwnd.0.is_null() {
        return;
    }
    let Some(ev) = get_or_init_ime_wake_event() else {
        return;
    };
    unsafe {
        let _ = ResetEvent(ev);
    }
    IME_WATCHER_NOTIFY_HWND.store(notify_hwnd.0 as isize, Ordering::SeqCst);
    let state = Arc::new(ImeWatcherRunState::new());
    let worker_state = Arc::clone(&state);
    let ev_raw = ev.0 as isize;
    match std::thread::Builder::new()
        .name("batten-ime-watcher".into())
        .spawn(move || run_ime_watcher_loop(worker_state, ev_raw))
    {
        Ok(join) => *handle = Some(ImeWatcherHandle { state, join }),
        Err(_) => IME_WATCHER_NOTIFY_HWND.store(0, Ordering::SeqCst),
    }
}

pub fn stop_ime_watcher() {
    if let Ok(mut handle) = IME_WATCHER_HANDLE.lock() {
        stop_ime_watcher_run(handle.take());
    }
}

pub(super) fn stop_ime_watcher_run(handle: Option<ImeWatcherHandle>) {
    IME_WATCHER_NOTIFY_HWND.store(0, Ordering::SeqCst);
    if let Some(handle) = handle {
        handle.state.request_stop();
        signal_ime_wake_event();
        if handle.state.wait_done_timeout(IME_WATCHER_STOP_TIMEOUT) {
            let _ = handle.join.join();
        } else {
            drop(handle.join);
        }
    }
    drain_pending_ime_activate_cancelled();
    store_last_input_switch_snapshot(None);
    if let Ok(mut p) = IME_PENDING_TOGGLE.lock() {
        *p = None;
    }
    if let Ok(mut s) = IME_LATEST_STATUS.lock() {
        *s = None;
    }
}

pub fn list_ime_profiles_for_menu(include_disabled: bool) -> Vec<ImeProfileInfo> {
    enumerate_ime_profiles_filtered(include_disabled)
}

pub fn list_ime_profiles_for_menu_ordered(
    include_disabled: bool,
    custom_order: &[String],
) -> Vec<ImeProfileInfo> {
    enumerate_ime_profiles_filtered_ordered(include_disabled, custom_order)
}

pub fn activate_ime_profile_by_ref(prof: &ImeProfileInfo) -> bool {
    if !prof.enabled {
        let _ = set_ime_profile_enabled(prof, true);
    }
    activate_ime_profile(prof)
}

#[allow(dead_code)]
pub fn activate_ime_profile_by_index(idx: usize) {
    let profiles = enumerate_ime_profiles();
    if let Some(p) = profiles.get(idx) {
        activate_ime_profile(p);
    } else if profiles.is_empty() {
        cycle_input_method_win_space();
    }
}

