use super::*;

pub(super) static WIN_WAKE_ON_KEY: AtomicBool = AtomicBool::new(false);

pub fn set_win_key_wake_enabled(enabled: bool) -> bool {
    WIN_WAKE_ON_KEY.swap(enabled, Ordering::SeqCst)
}


pub(super) static HOOK_CFG: Mutex<HotkeyConfig> = Mutex::new(HotkeyConfig {
    intercept_win_a: false,
    intercept_win_n: false,
    intercept_win_space: false,
    intercept_win_s: false,
    intercept_win_tab: false,
    intercept_win_key: false,
    emergency_restore_hotkey: false,
    launcher_hotkey: None,
    qs_hotkey: None,
});

pub(super) const HOOK_FLAG_WIN_A: u32 = 1 << 0;
pub(super) const HOOK_FLAG_WIN_N: u32 = 1 << 1;
pub(super) const HOOK_FLAG_WIN_SPACE: u32 = 1 << 2;
pub(super) const HOOK_FLAG_WIN_KEY: u32 = 1 << 3;
pub(super) const HOOK_FLAG_WIN_S: u32 = 1 << 4;
pub(super) const HOOK_FLAG_WIN_TAB: u32 = 1 << 5;
pub(super) const HOOK_FLAG_EMERGENCY: u32 = 1 << 6;

pub(super) static HOOK_FLAGS: AtomicU32 = AtomicU32::new(0);
pub(super) static QS_HOTKEY_PACKED: AtomicU64 = AtomicU64::new(0);
pub(super) static LAUNCHER_HOTKEY_PACKED: AtomicU64 = AtomicU64::new(0);
pub(super) static HOOK_THREAD_ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn pack_hotkey_binding(b: Option<HotkeyBinding>) -> u64 {
    let Some(b) = b else {
        return 0;
    };
    1u64 | ((b.ctrl as u64) << 1)
        | ((b.alt as u64) << 2)
        | ((b.shift as u64) << 3)
        | ((b.win as u64) << 4)
        | ((b.vk as u64) << 16)
}

pub(crate) fn unpack_hotkey_binding(v: u64) -> Option<HotkeyBinding> {
    if (v & 1) == 0 {
        return None;
    }
    Some(HotkeyBinding {
        ctrl: (v & (1 << 1)) != 0,
        alt: (v & (1 << 2)) != 0,
        shift: (v & (1 << 3)) != 0,
        win: (v & (1 << 4)) != 0,
        vk: ((v >> 16) & 0xFFFF) as u16,
    })
}

pub(super) fn sync_hook_atomics(cfg: &HotkeyConfig) {
    let flags = (u32::from(cfg.intercept_win_a) * HOOK_FLAG_WIN_A)
        | (u32::from(cfg.intercept_win_n) * HOOK_FLAG_WIN_N)
        | (u32::from(cfg.intercept_win_space) * HOOK_FLAG_WIN_SPACE)
        | (u32::from(cfg.intercept_win_key) * HOOK_FLAG_WIN_KEY)
        | (u32::from(cfg.intercept_win_s) * HOOK_FLAG_WIN_S)
        | (u32::from(cfg.intercept_win_tab) * HOOK_FLAG_WIN_TAB)
        | (u32::from(cfg.emergency_restore_hotkey) * HOOK_FLAG_EMERGENCY);
    HOOK_FLAGS.store(flags, Ordering::Release);
    QS_HOTKEY_PACKED.store(pack_hotkey_binding(cfg.qs_hotkey), Ordering::Release);
    LAUNCHER_HOTKEY_PACKED.store(pack_hotkey_binding(cfg.launcher_hotkey), Ordering::Release);
}

pub fn is_global_hotkey_hook_active() -> bool {
    HOOK_THREAD_ACTIVE.load(Ordering::Acquire)
}

/// Syncs the global keyboard hook with `HotkeyConfig`.
/// When NO hotkey is enabled (default), NO keyboard hook thread runs at all.
pub fn sync_global_hotkey_hook(main_hwnd: HWND, cfg: &HotkeyConfig) {
    MAIN_HWND_RAW.store(main_hwnd.0 as isize, Ordering::SeqCst);
    sync_hook_atomics(cfg);
    if let Ok(mut g) = HOOK_CFG.lock() {
        *g = cfg.clone();
    }

    if !cfg.any_active() && !WIN_WAKE_ON_KEY.load(Ordering::Acquire) && !NATIVE_HIDDEN.load(Ordering::Acquire) {
        HOTKEY_RESYNC_NEEDED.store(false, Ordering::SeqCst);
        reset_win_tap_state();
        stop_global_hotkey_hook();
        return;
    }

    let Ok(mut state_guard) = HOOK_STATE.lock() else {
        return;
    };
    if let Some(st) = state_guard.as_mut() {
        if st.active.load(Ordering::Acquire) && st.cancel.load(Ordering::Acquire) {
            let mut last_posted = 0u32;
            for _ in 0..20 {
                let tid = st.tid.load(Ordering::Acquire);
                if tid != 0 && tid != last_posted {
                    last_posted = tid;
                    unsafe {
                        let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                    }
                }
                if !st.active.load(Ordering::Acquire) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if !st.active.load(Ordering::Acquire) {
            if let Some(mut old) = state_guard.take() {
                if let Some(h) = old.handle.take() {
                    let _ = h.join();
                }
            }
        } else {
            reset_win_tap_state();
            if st.cancel.load(Ordering::Acquire) {
                HOTKEY_RESYNC_NEEDED.store(true, Ordering::SeqCst);
            }
            return;
        }
    }

    reset_win_tap_state();
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<u32>(1);
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let cancel_t = std::sync::Arc::clone(&cancel);
    let active = std::sync::Arc::new(AtomicBool::new(true));
    let active_t = std::sync::Arc::clone(&active);
    let tid_slot = std::sync::Arc::new(AtomicU32::new(0));
    let tid_t = std::sync::Arc::clone(&tid_slot);
    if let Ok(handle) = std::thread::Builder::new()
        .name("batten-hotkey-hook".into())
        .spawn(move || unsafe {
            struct ActiveReset(std::sync::Arc<AtomicBool>);
            impl Drop for ActiveReset {
                fn drop(&mut self) {
                    HOOK_THREAD_ACTIVE.store(false, Ordering::SeqCst);
                    self.0.store(false, Ordering::SeqCst);
                }
            }
            let _active_guard = ActiveReset(active_t);
            let tid = GetCurrentThreadId();
            let mut msg = MSG::default();
            // Ensure thread message queue is created before publishing tid or signaling readiness
            let _ = PeekMessageW(&mut msg, HWND::default(), WM_USER, WM_USER, PM_NOREMOVE);
            tid_t.store(tid, Ordering::SeqCst);
            if cancel_t.load(Ordering::SeqCst) {
                let _ = ready_tx.send(0);
                return;
            }
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let hmod = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            if let Ok(hhk) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0) {
                if cancel_t.load(Ordering::SeqCst) {
                    let _ = UnhookWindowsHookEx(hhk);
                    let _ = ready_tx.send(0);
                    return;
                }
                HOOK_THREAD_ACTIVE.store(true, Ordering::SeqCst);
                let _ = ready_tx.send(tid);
                while !cancel_t.load(Ordering::Acquire) && GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {}
                HOOK_THREAD_ACTIVE.store(false, Ordering::SeqCst);
                let _ = UnhookWindowsHookEx(hhk);
            } else {
                let _ = ready_tx.send(0);
            }
        })
    {
        if let Ok(tid) = ready_rx.recv_timeout(Duration::from_secs(1)) {
            if tid != 0 {
                *state_guard = Some(HookThreadState {
                    tid: tid_slot,
                    cancel,
                    active,
                    handle: Some(handle),
                });
                HOTKEY_RESYNC_NEEDED.store(false, Ordering::SeqCst);
                return;
            }
            let _ = handle.join();
            HOTKEY_RESYNC_NEEDED.store(true, Ordering::SeqCst);
        } else {
            // Timed out waiting for thread startup; retain ownership and request resync once thread unwinds
            cancel.store(true, Ordering::SeqCst);
            HOTKEY_RESYNC_NEEDED.store(true, Ordering::SeqCst);
            let tid = tid_slot.load(Ordering::Acquire);
            if tid != 0 {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            *state_guard = Some(HookThreadState {
                tid: tid_slot,
                cancel,
                active,
                handle: Some(handle),
            });
        }
    } else {
        HOTKEY_RESYNC_NEEDED.store(true, Ordering::SeqCst);
    }
}

pub fn stop_global_hotkey_hook() {
    HOTKEY_RESYNC_NEEDED.store(false, Ordering::SeqCst);
    reset_win_tap_state();
    let Ok(mut state_guard) = HOOK_STATE.lock() else {
        return;
    };
    let Some(st) = state_guard.as_mut() else {
        return;
    };
    st.cancel.store(true, Ordering::SeqCst);
    let mut last_posted_tid = 0u32;
    for _ in 0..20 {
        let tid = st.tid.load(Ordering::Acquire);
        if tid != 0 && tid != last_posted_tid {
            last_posted_tid = tid;
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if !st.active.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if !st.active.load(Ordering::Acquire) {
        if let Some(mut st) = state_guard.take() {
            if let Some(h) = st.handle.take() {
                let _ = h.join();
            }
        }
    }
}

pub fn poll_hotkey_resync() {
    if !HOTKEY_RESYNC_NEEDED.load(Ordering::Acquire) {
        return;
    }
    let ready_to_reinstall = {
        let Ok(mut guard) = HOOK_STATE.lock() else {
            return;
        };
        if let Some(st) = guard.as_mut() {
            if st.active.load(Ordering::Acquire) {
                let tid = st.tid.load(Ordering::Acquire);
                if tid != 0 {
                    unsafe {
                        let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                    }
                }
                false
            } else {
                if let Some(h) = st.handle.take() {
                    let _ = h.join();
                }
                *guard = None;
                true
            }
        } else {
            true
        }
    };
    if ready_to_reinstall {
        let main_hwnd = HWND(MAIN_HWND_RAW.load(Ordering::Acquire) as *mut _);
        if let Ok(cfg_guard) = HOOK_CFG.lock() {
            let cfg = cfg_guard.clone();
            drop(cfg_guard);
            sync_global_hotkey_hook(main_hwnd, &cfg);
        }
    }
}

pub(super) fn is_vk_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

pub fn is_primary_mouse_button_down() -> bool {
    let swapped = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_SWAPBUTTON,
        ) != 0
    };
    let vk = if swapped {
        windows::Win32::UI::Input::KeyboardAndMouse::VK_RBUTTON
    } else {
        windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON
    };
    is_vk_down(vk)
}

pub(super) fn matches_binding(b: HotkeyBinding, vk: u16, ctrl: bool, alt: bool, shift: bool, win: bool) -> bool {
    b.vk == vk && b.ctrl == ctrl && b.alt == alt && b.shift == shift && b.win == win
}

pub(super) fn route_taskbar_shortcut(
    chord: HotkeyBinding,
    native_hidden: bool,
    custom: [Option<HotkeyBinding>; 2],
    post_focus: impl FnOnce(bool) -> bool,
) -> bool {
    native_hidden
        && chord.vk == VK_T.0
        && chord.win
        && !chord.ctrl
        && !chord.alt
        && !custom.contains(&Some(chord))
        && post_focus(chord.shift)
}

pub(super) static WIN_L_DOWN: AtomicBool = AtomicBool::new(false);
pub(super) static WIN_R_DOWN: AtomicBool = AtomicBool::new(false);
pub(super) static WIN_L_CLEAN: AtomicBool = AtomicBool::new(false);
pub(super) static WIN_R_CLEAN: AtomicBool = AtomicBool::new(false);
pub(super) static WIN_A_DOWN: AtomicBool = AtomicBool::new(false);
pub(super) static WIN_N_DOWN: AtomicBool = AtomicBool::new(false);
pub(super) static WIN_S_DOWN: AtomicBool = AtomicBool::new(false);
pub(super) static WIN_T_DOWN: AtomicBool = AtomicBool::new(false);
pub(super) static WIN_TAB_DOWN: AtomicBool = AtomicBool::new(false);
pub(super) static WIN_SPACE_SESSION: AtomicBool = AtomicBool::new(false);
pub(super) static SHIFT_DOWN_TRACKED: AtomicBool = AtomicBool::new(false);
pub(super) static SHIFT_CLEAN_TAP: AtomicBool = AtomicBool::new(false);
pub(super) static CTRL_DOWN_TRACKED: AtomicBool = AtomicBool::new(false);
pub(super) static CTRL_SHIFT_SWITCH: AtomicBool = AtomicBool::new(false);
pub(super) static ALT_DOWN_TRACKED: AtomicBool = AtomicBool::new(false);
pub(super) static ALT_SHIFT_SWITCH: AtomicBool = AtomicBool::new(false);

pub fn clear_win_space_session() {
    WIN_SPACE_SESSION.store(false, Ordering::SeqCst);
}

pub(super) fn reset_win_tap_state() {
    WIN_L_DOWN.store(false, Ordering::SeqCst);
    WIN_R_DOWN.store(false, Ordering::SeqCst);
    WIN_L_CLEAN.store(false, Ordering::SeqCst);
    WIN_R_CLEAN.store(false, Ordering::SeqCst);
    WIN_A_DOWN.store(false, Ordering::SeqCst);
    WIN_N_DOWN.store(false, Ordering::SeqCst);
    WIN_S_DOWN.store(false, Ordering::SeqCst);
    WIN_T_DOWN.store(false, Ordering::SeqCst);
    WIN_TAB_DOWN.store(false, Ordering::SeqCst);
    WIN_SPACE_SESSION.store(false, Ordering::SeqCst);
    SHIFT_DOWN_TRACKED.store(false, Ordering::SeqCst);
    SHIFT_CLEAN_TAP.store(false, Ordering::SeqCst);
    CTRL_DOWN_TRACKED.store(false, Ordering::SeqCst);
    CTRL_SHIFT_SWITCH.store(false, Ordering::SeqCst);
    ALT_DOWN_TRACKED.store(false, Ordering::SeqCst);
    ALT_SHIFT_SWITCH.store(false, Ordering::SeqCst);
}

pub(super) const BATTEN_INJECT_EXTRA: usize = 0x4642_494E;
pub const BATTEN_INJECT_EXTRA_INFO: usize = BATTEN_INJECT_EXTRA;
pub(super) const DUMMY_MASK_VK: u16 = 0xE8;

pub(crate) fn is_ordinary_typing_vk(vk: u16, custom_qs_vk: u16, custom_launcher_vk: u16) -> bool {
    if vk == custom_qs_vk || vk == custom_launcher_vk {
        return false;
    }
    !matches!(
        vk,
        x if x == VK_LWIN.0
            || x == VK_RWIN.0
            || x == VK_SHIFT.0
            || x == VK_LSHIFT.0
            || x == VK_RSHIFT.0
            || x == VK_CONTROL.0
            || x == VK_LCONTROL.0
            || x == VK_RCONTROL.0
            || x == VK_MENU.0
            || x == VK_LMENU.0
            || x == VK_RMENU.0
            || x == VK_CAPITAL.0
            || x == VK_KANA.0
            || x == VK_KANJI.0
            || x == VK_SPACE.0
            || x == VK_TAB.0
            || x == 0x41
            || x == 0x4E
            || x == 0x52
            || x == 0x53
            || x == DUMMY_MASK_VK
    )
}

pub(super) unsafe fn send_dummy_mask_key() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(DUMMY_MASK_VK),
                    wScan: 0,
                    dwFlags: KEYBD_EVENT_FLAGS(0),
                    time: 0,
                    dwExtraInfo: BATTEN_INJECT_EXTRA,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(DUMMY_MASK_VK),
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: BATTEN_INJECT_EXTRA,
                },
            },
        },
    ];
    SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

pub(super) unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let is_injected = (kb.flags.0 & 0x10) != 0;
        if kb.dwExtraInfo == BATTEN_INJECT_EXTRA || is_injected {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let vk = kb.vkCode as u16;
        if vk == VK_T.0 {
            // Keep repeats and release paired with the original accepted keydown even
            // if the user releases Win first or changes the taskbar mode while holding T.
            if (is_up && WIN_T_DOWN.swap(false, Ordering::Relaxed))
                || (is_down && WIN_T_DOWN.load(Ordering::Relaxed))
            {
                return LRESULT(1);
            }
        }

        let flags = HOOK_FLAGS.load(Ordering::Relaxed);
        let qs_hotkey = unpack_hotkey_binding(QS_HOTKEY_PACKED.load(Ordering::Relaxed));
        let launcher_hotkey = unpack_hotkey_binding(LAUNCHER_HOTKEY_PACKED.load(Ordering::Relaxed));
        let custom_qs_vk = qs_hotkey.map_or(0, |b| b.vk);
        let custom_launcher_vk = launcher_hotkey.map_or(0, |b| b.vk);

        let mut win_tracked =
            WIN_L_DOWN.load(Ordering::Relaxed) || WIN_R_DOWN.load(Ordering::Relaxed);
        if win_tracked && vk != VK_LWIN.0 && vk != VK_RWIN.0 {
            if WIN_L_DOWN.load(Ordering::Relaxed) && !is_vk_down(VK_LWIN) {
                WIN_L_DOWN.store(false, Ordering::Relaxed);
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
            }
            if WIN_R_DOWN.load(Ordering::Relaxed) && !is_vk_down(VK_RWIN) {
                WIN_R_DOWN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
            }
            win_tracked =
                WIN_L_DOWN.load(Ordering::Relaxed) || WIN_R_DOWN.load(Ordering::Relaxed);
        }
        let in_win_space = WIN_SPACE_SESSION.load(Ordering::Acquire);

        if vk == VK_SHIFT.0 || vk == VK_LSHIFT.0 || vk == VK_RSHIFT.0 {
            if is_down {
                if !SHIFT_DOWN_TRACKED.swap(true, Ordering::Relaxed) {
                    SHIFT_CLEAN_TAP.store(true, Ordering::Relaxed);
                    if CTRL_DOWN_TRACKED.load(Ordering::Relaxed) {
                        if is_vk_down(VK_CONTROL) {
                            CTRL_SHIFT_SWITCH.store(true, Ordering::Relaxed);
                        } else {
                            CTRL_DOWN_TRACKED.store(false, Ordering::Relaxed);
                        }
                    }
                    if ALT_DOWN_TRACKED.load(Ordering::Relaxed) {
                        if is_vk_down(VK_MENU) {
                            ALT_SHIFT_SWITCH.store(true, Ordering::Relaxed);
                        } else {
                            ALT_DOWN_TRACKED.store(false, Ordering::Relaxed);
                        }
                    }
                }
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
            } else if is_up {
                SHIFT_DOWN_TRACKED.store(false, Ordering::Relaxed);
                let clean = SHIFT_CLEAN_TAP.swap(false, Ordering::Relaxed);
                let mut ctrl_held = CTRL_DOWN_TRACKED.load(Ordering::Relaxed);
                if ctrl_held && !is_vk_down(VK_CONTROL) {
                    CTRL_DOWN_TRACKED.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ctrl_held = false;
                }
                let mut alt_held = ALT_DOWN_TRACKED.load(Ordering::Relaxed);
                if alt_held && !is_vk_down(VK_MENU) {
                    ALT_DOWN_TRACKED.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    alt_held = false;
                }
                if clean || ctrl_held || alt_held {
                    crate::taskbar::ime::notify_ime_switch_key();
                }
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        if vk == VK_CONTROL.0 || vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 {
            if is_down {
                CTRL_DOWN_TRACKED.store(true, Ordering::Relaxed);
                SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
            } else if is_up {
                CTRL_DOWN_TRACKED.store(false, Ordering::Relaxed);
                if CTRL_SHIFT_SWITCH.swap(false, Ordering::Relaxed) {
                    crate::taskbar::ime::notify_ime_switch_key();
                }
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        if vk == VK_MENU.0 || vk == VK_LMENU.0 || vk == VK_RMENU.0 {
            if is_down {
                ALT_DOWN_TRACKED.store(true, Ordering::Relaxed);
                SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
            } else if is_up {
                ALT_DOWN_TRACKED.store(false, Ordering::Relaxed);
                if ALT_SHIFT_SWITCH.swap(false, Ordering::Relaxed) {
                    crate::taskbar::ime::notify_ime_switch_key();
                }
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        if vk == VK_CAPITAL.0 || vk == VK_KANA.0 || vk == VK_KANJI.0 {
            if is_down {
                SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
                crate::taskbar::ime::notify_ime_switch_key();
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        // Zero-syscall fast path for all ordinary typing keys when Win / Win+Space / custom hotkey are not involved.
        if !win_tracked && !in_win_space {
            if is_ordinary_typing_vk(vk, custom_qs_vk, custom_launcher_vk) {
                if is_down {
                    SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    WIN_L_CLEAN.store(false, Ordering::Relaxed);
                    WIN_R_CLEAN.store(false, Ordering::Relaxed);
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
            if vk == VK_SPACE.0 && vk != custom_qs_vk && vk != custom_launcher_vk {
                if is_down {
                    SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    WIN_L_CLEAN.store(false, Ordering::Relaxed);
                    WIN_R_CLEAN.store(false, Ordering::Relaxed);
                    if CTRL_DOWN_TRACKED.load(Ordering::Relaxed) {
                        if is_vk_down(VK_CONTROL) {
                            crate::taskbar::ime::notify_ime_switch_key();
                        } else {
                            CTRL_DOWN_TRACKED.store(false, Ordering::Relaxed);
                            CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                        }
                    }
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
            if (vk == 0x41 || vk == 0x4E || vk == 0x53 || vk == VK_TAB.0)
                && vk != custom_qs_vk
                && vk != custom_launcher_vk
            {
                if is_up {
                    match vk {
                        0x41 => WIN_A_DOWN.store(false, Ordering::Relaxed),
                        0x4E => WIN_N_DOWN.store(false, Ordering::Relaxed),
                        0x53 => WIN_S_DOWN.store(false, Ordering::Relaxed),
                        _ => WIN_TAB_DOWN.store(false, Ordering::Relaxed),
                    }
                } else if is_down {
                    SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    WIN_L_CLEAN.store(false, Ordering::Relaxed);
                    WIN_R_CLEAN.store(false, Ordering::Relaxed);
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
            if vk == 0x52
                && !CTRL_DOWN_TRACKED.load(Ordering::Relaxed)
                && vk != custom_qs_vk
                && vk != custom_launcher_vk
            {
                if is_down {
                    SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    WIN_L_CLEAN.store(false, Ordering::Relaxed);
                    WIN_R_CLEAN.store(false, Ordering::Relaxed);
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
        }

        if is_down {
            SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
            CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
            ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
        }

        let ctrl_down = CTRL_DOWN_TRACKED.load(Ordering::Relaxed) || is_vk_down(VK_CONTROL);
        let alt_down = is_vk_down(VK_MENU);
        let shift_down = SHIFT_DOWN_TRACKED.load(Ordering::Relaxed) || is_vk_down(VK_SHIFT);
        let win_down = win_tracked || is_vk_down(VK_LWIN) || is_vk_down(VK_RWIN);
        let target = HWND(MAIN_HWND_RAW.load(Ordering::Relaxed) as *mut _);

        let intercept_win_a = (flags & HOOK_FLAG_WIN_A) != 0;
        let intercept_win_n = (flags & HOOK_FLAG_WIN_N) != 0;
        let intercept_win_space = (flags & HOOK_FLAG_WIN_SPACE) != 0;
        let intercept_win_key = (flags & HOOK_FLAG_WIN_KEY) != 0;
        let intercept_win_s = (flags & HOOK_FLAG_WIN_S) != 0;
        let intercept_win_tab = (flags & HOOK_FLAG_WIN_TAB) != 0;
        let emergency_restore_hotkey = (flags & HOOK_FLAG_EMERGENCY) != 0;
        let wake_on_win = WIN_WAKE_ON_KEY.load(Ordering::Relaxed);

        if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
            let is_left = vk == VK_LWIN.0;
            let (this_down, this_clean, other_down, other_clean) = if is_left {
                (&WIN_L_DOWN, &WIN_L_CLEAN, &WIN_R_DOWN, &WIN_R_CLEAN)
            } else {
                (&WIN_R_DOWN, &WIN_R_CLEAN, &WIN_L_DOWN, &WIN_L_CLEAN)
            };
            if is_down {
                let was_down = this_down.swap(true, Ordering::Relaxed);
                if other_down.load(Ordering::Relaxed) {
                    other_clean.store(false, Ordering::Relaxed);
                    this_clean.store(false, Ordering::Relaxed);
                } else if !was_down {
                    let clean = !ctrl_down && !alt_down && !shift_down;
                    this_clean.store(clean, Ordering::Relaxed);
                }
            } else if is_up {
                this_down.store(false, Ordering::Relaxed);
                let any_win_still_down =
                    WIN_L_DOWN.load(Ordering::Relaxed) || WIN_R_DOWN.load(Ordering::Relaxed);
                if !any_win_still_down && WIN_SPACE_SESSION.swap(false, Ordering::SeqCst) {
                    this_clean.store(false, Ordering::Relaxed);
                    other_clean.store(false, Ordering::Relaxed);
                    if !target.0.is_null() {
                        let _ = PostMessageW(target, WM_APP_IME_SWITCH_COMMIT, WPARAM(0), LPARAM(0));
                    }
                    return CallNextHookEx(None, code, wparam, lparam);
                }
                let clean = this_clean.swap(false, Ordering::Relaxed) && !other_down.load(Ordering::Relaxed);
                if clean && !target.0.is_null() {
                    if intercept_win_key {
                        send_dummy_mask_key();
                        if wake_on_win {
                            let _ = PostMessageW(target, WM_APP_WIN_KEY_WAKE, WPARAM(0), LPARAM(0));
                        }
                        let _ = PostMessageW(target, WM_APP_TOGGLE_START, WPARAM(0), LPARAM(0));
                    } else if wake_on_win {
                        let _ = PostMessageW(target, WM_APP_WIN_KEY_WAKE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        if is_down && vk != DUMMY_MASK_VK {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
        }

        if emergency_restore_hotkey && is_down && vk == VK_R.0 && ctrl_down && alt_down && shift_down {
            if win_down {
                send_dummy_mask_key();
            }
            if !target.0.is_null() && PostMessageW(target, WM_APP_EMERGENCY_RESTORE, WPARAM(0), LPARAM(0)).is_ok() {
                return LRESULT(1);
            }
        }

        if vk == 0x41 && is_up {
            WIN_A_DOWN.store(false, Ordering::Relaxed);
        }
        if vk == 0x4E && is_up {
            WIN_N_DOWN.store(false, Ordering::Relaxed);
        }
        if vk == 0x53 && is_up {
            WIN_S_DOWN.store(false, Ordering::Relaxed);
        }
        if vk == VK_TAB.0 && is_up {
            WIN_TAB_DOWN.store(false, Ordering::Relaxed);
        }

        if intercept_win_space && vk == VK_SPACE.0 && win_down && !ctrl_down && !alt_down {
            if is_down {
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
                if !WIN_SPACE_SESSION.swap(true, Ordering::SeqCst) {
                    send_dummy_mask_key();
                }
                if !target.0.is_null() {
                    let backward = usize::from(shift_down);
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_STEP, WPARAM(backward), LPARAM(0));
                }
                return LRESULT(1);
            } else if is_up && WIN_SPACE_SESSION.load(Ordering::Acquire) {
                return LRESULT(1);
            }
        }

        if WIN_SPACE_SESSION.load(Ordering::Acquire) && is_down {
            if vk == VK_ESCAPE.0 {
                WIN_SPACE_SESSION.store(false, Ordering::SeqCst);
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_CANCEL, WPARAM(0), LPARAM(0));
                }
                return LRESULT(1);
            }
            if vk == VK_RETURN.0 {
                WIN_SPACE_SESSION.store(false, Ordering::SeqCst);
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_COMMIT, WPARAM(0), LPARAM(0));
                }
                return LRESULT(1);
            }
            if vk == VK_UP.0 || vk == VK_LEFT.0 {
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_STEP, WPARAM(1), LPARAM(0));
                }
                return LRESULT(1);
            }
            if vk == VK_DOWN.0 || vk == VK_RIGHT.0 {
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_STEP, WPARAM(0), LPARAM(0));
                }
                return LRESULT(1);
            }
        }

        if vk == VK_T.0 && is_down {
            let chord = HotkeyBinding {
                vk, win: win_down, ctrl: ctrl_down, alt: alt_down, shift: shift_down,
            };
            if route_taskbar_shortcut(
                chord,
                NATIVE_HIDDEN.load(Ordering::Acquire),
                [qs_hotkey, launcher_hotkey],
                |backward| {
                    !target.0.is_null()
                        && PostMessageW(target, WM_APP_FOCUS_TASKBAR, WPARAM(usize::from(backward)), LPARAM(0)).is_ok()
                },
            ) {
                WIN_T_DOWN.store(true, Ordering::Relaxed);
                send_dummy_mask_key();
                return LRESULT(1);
            }
        }

        if intercept_win_a && is_down && vk == 0x41 && win_down && !ctrl_down && !alt_down && !shift_down {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
            if !WIN_A_DOWN.swap(true, Ordering::Relaxed) {
                send_dummy_mask_key();
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_TOGGLE_QS, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(1);
        }

        if intercept_win_n && is_down && vk == 0x4E && win_down && !ctrl_down && !alt_down && !shift_down {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
            if !WIN_N_DOWN.swap(true, Ordering::Relaxed) {
                send_dummy_mask_key();
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_TOGGLE_NOTIFICATIONS, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(1);
        }

        if intercept_win_s && is_down && vk == 0x53 && win_down && !ctrl_down && !alt_down && !shift_down {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
            if !WIN_S_DOWN.swap(true, Ordering::Relaxed) {
                send_dummy_mask_key();
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_TOGGLE_SEARCH, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(1);
        }

        if intercept_win_tab && is_down && vk == VK_TAB.0 && win_down && !ctrl_down && !alt_down && !shift_down {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
            if !WIN_TAB_DOWN.swap(true, Ordering::Relaxed) {
                send_dummy_mask_key();
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_TOGGLE_TASK_VIEW, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(1);
        }

        if let Some(b) = qs_hotkey {
            if is_down && matches_binding(b, vk, ctrl_down, alt_down, shift_down, win_down) {
                if win_down {
                    send_dummy_mask_key();
                }
                if !target.0.is_null() && PostMessageW(target, WM_APP_TOGGLE_QS, WPARAM(0), LPARAM(0)).is_ok() {
                    return LRESULT(1);
                }
            }
        }

        if let Some(b) = launcher_hotkey {
            if is_down && matches_binding(b, vk, ctrl_down, alt_down, shift_down, win_down) {
                if win_down {
                    send_dummy_mask_key();
                }
                if !target.0.is_null() && PostMessageW(target, WM_APP_TOGGLE_LAUNCHER, WPARAM(0), LPARAM(0)).is_ok() {
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}
