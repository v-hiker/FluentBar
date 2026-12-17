use super::*;

#[inline]
pub fn encode_tray_tip_128(tip: &str, out: &mut [u16; 128]) {
    out.fill(0);
    for (dst, unit) in out[..127].iter_mut().zip(tip.encode_utf16()) {
        *dst = unit;
    }
}

pub(super) struct SelfTrayState {
    pub(super) notify_hwnd: HWND,
    pub(super) taskbar_created_msg: u32,
    pub(super) nid: NOTIFYICONDATAW,
    pub(super) registered: bool,
    pub(super) version_4: bool,
    pub(super) destroyed: bool,
    pub(super) last_right_button_up: Option<Instant>,
}

impl SelfTrayState {
    pub(super) unsafe fn register_or_update(state: &RefCell<SelfTrayState>) -> bool {
        let (mut nid, mut version_4) = {
            let st = state.borrow();
            if st.destroyed || st.nid.hWnd.0.is_null() {
                return false;
            }
            (st.nid, st.version_4)
        };
        let mut registered = Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool();
        if !registered {
            {
                let mut st = state.borrow_mut();
                if st.destroyed {
                    return false;
                }
                st.version_4 = false;
            }
            version_4 = false;
            registered = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
        if registered && !version_4 {
            if state.borrow().destroyed {
                return false;
            }
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            version_4 = Shell_NotifyIconW(NIM_SETVERSION, &nid).as_bool();
        }
        let mut st = state.borrow_mut();
        if st.destroyed {
            return false;
        }
        st.registered = registered;
        st.version_4 = version_4;
        st.nid.Anonymous.uVersion = nid.Anonymous.uVersion;
        registered
    }

    pub(super) unsafe fn register_force_add(state: &RefCell<SelfTrayState>) -> bool {
        let mut nid = {
            let mut st = state.borrow_mut();
            if st.destroyed || st.nid.hWnd.0.is_null() {
                return false;
            }
            st.version_4 = false;
            st.nid
        };
        let mut registered = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        if !registered {
            if state.borrow().destroyed {
                return false;
            }
            registered = Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool();
        }
        let mut version_4 = false;
        if registered {
            if state.borrow().destroyed {
                return false;
            }
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            version_4 = Shell_NotifyIconW(NIM_SETVERSION, &nid).as_bool();
        }
        let mut st = state.borrow_mut();
        if st.destroyed {
            return false;
        }
        st.registered = registered;
        st.version_4 = version_4;
        st.nid.Anonymous.uVersion = nid.Anonymous.uVersion;
        registered
    }
}

pub(super) fn self_tray_action(event: u32, now: Instant, last_right_button_up: &mut Option<Instant>) -> Option<u32> {
    const NIN_KEYSELECT: u32 = WM_USER + 1;
    match event {
        WM_LBUTTONUP | WM_LBUTTONDBLCLK | NIN_KEYSELECT => Some(WM_APP_OPEN_SETTINGS),
        WM_RBUTTONUP => {
            *last_right_button_up = Some(now);
            Some(WM_APP_SELF_TRAY_MENU)
        }
        WM_CONTEXTMENU => {
            let follows_right_click = last_right_button_up.take()
                .is_some_and(|at| now.saturating_duration_since(at) <= Duration::from_millis(100));
            (!follows_right_click).then_some(WM_APP_SELF_TRAY_MENU)
        }
        _ => None,
    }
}

pub(super) fn self_tray_menu_point_from_wparam(wparam: WPARAM) -> POINT {
    POINT {
        x: wparam.0 as i16 as i32,
        y: (wparam.0 >> 16) as i16 as i32,
    }
}

pub(super) unsafe extern "system" fn self_tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::Foundation::{GetLastError, SetLastError, WIN32_ERROR};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        let ptr = cs.lpCreateParams as *const RefCell<SelfTrayState>;
        if !ptr.is_null() {
            // The window's reference belongs to GWLP_USERDATA until WM_NCDESTROY.
            Rc::increment_strong_count(ptr);
            SetLastError(WIN32_ERROR(0));
            if SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize) == 0 && GetLastError().0 != 0 {
                drop(Rc::from_raw(ptr));
                return LRESULT(0);
            }
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SelfTrayState>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let state = Rc::from_raw(ptr);
        if let Ok(mut st) = state.try_borrow_mut() {
            st.destroyed = true;
            st.registered = false;
        }
        drop(state);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    // A nested WM_NCDESTROY may release the window's reference during a Win32 call.
    Rc::increment_strong_count(ptr);
    let state = Rc::from_raw(ptr);
    let (taskbar_created_msg, notify_hwnd, version_4) = {
        let st = state.borrow();
        (st.taskbar_created_msg, st.notify_hwnd, st.version_4)
    };
    if msg == taskbar_created_msg && taskbar_created_msg != 0 {
        SelfTrayState::register_or_update(&state);
        return LRESULT(0);
    }
    if msg == WM_APP_SELF_TRAY_CB {
        let ev = (lparam.0 & 0xFFFF) as u32;
        let action = {
            let mut st = state.borrow_mut();
            self_tray_action(ev, Instant::now(), &mut st.last_right_button_up)
        };
        if let Some(action) = action.filter(|_| !notify_hwnd.0.is_null()) {
            let mut point = POINT::default();
            if action == WM_APP_SELF_TRAY_MENU {
                if ev == WM_CONTEXTMENU && version_4 {
                    point = self_tray_menu_point_from_wparam(wparam);
                } else {
                    let _ = GetCursorPos(&mut point);
                }
            }
            let _ = PostMessageW(
                notify_hwnd,
                action,
                WPARAM(point.x as isize as usize),
                LPARAM(point.y as isize),
            );
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Hosts Batten's own Windows notification area icon so Settings and takeover controls remain
/// reachable even when Batten is in standby mode (`hide_native_taskbar = false`).
pub struct AppTrayIcon {
    pub(super) hwnd: HWND,
    pub(super) hicon: HICON,
    pub(super) state: Rc<RefCell<SelfTrayState>>,
}

impl AppTrayIcon {
    pub fn new(notify_hwnd: HWND, tooltip: &str) -> Option<Self> {
        unsafe {
            let cls = to_wide("BattenSelfTrayHost");
            let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(PCWSTR::null())
                .unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(self_tray_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hicon = crate::render::create_batten_app_hicon(32);
            let tc_name = to_wide("TaskbarCreated");
            let tc_msg = RegisterWindowMessageW(PCWSTR(tc_name.as_ptr()));
            let mut tip = [0; 128];
            encode_tray_tip_128(tooltip, &mut tip);
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: HWND::default(),
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
                uCallbackMessage: WM_APP_SELF_TRAY_CB,
                hIcon: hicon,
                szTip: tip,
                ..Default::default()
            };
            let state = Rc::new(RefCell::new(SelfTrayState {
                notify_hwnd,
                taskbar_created_msg: tc_msg,
                nid,
                registered: false,
                version_4: false,
                destroyed: false,
                last_right_button_up: None,
            }));

            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                hinst,
                Some(Rc::as_ptr(&state).cast()),
            ) else {
                if !hicon.0.is_null() {
                    let _ = DestroyIcon(hicon);
                }
                return None;
            };

            state.borrow_mut().nid.hWnd = hwnd;
            if tc_msg != 0 {
                let _ = ChangeWindowMessageFilterEx(hwnd, tc_msg, MSGFLT_ALLOW, None);
            }
            let mut inst = Self { hwnd, hicon, state };
            let _ = inst.sync(tooltip);
            Some(inst)
        }
    }

    pub(super) fn has_live_window(&self) -> bool {
        let destroyed = self.state.borrow().destroyed;
        !destroyed && !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() }
    }

    pub fn sync(&mut self, tooltip: &str) -> bool {
        if !self.has_live_window() {
            return false;
        }
        let mut tip = [0; 128];
        encode_tray_tip_128(tooltip, &mut tip);
        self.state.borrow_mut().nid.szTip = tip;
        unsafe { SelfTrayState::register_or_update(&self.state) }
    }

    pub fn re_register(&mut self, tooltip: &str) -> bool {
        if !self.has_live_window() {
            return false;
        }
        let mut tip = [0; 128];
        encode_tray_tip_128(tooltip, &mut tip);
        self.state.borrow_mut().nid.szTip = tip;
        unsafe { SelfTrayState::register_force_add(&self.state) }
    }

    pub fn ensure_registered_if_needed(&mut self, tooltip: &str) {
        let needs_registration = {
            let st = self.state.borrow();
            !st.destroyed && !st.registered
        };
        if needs_registration {
            let _ = self.sync(tooltip);
        }
    }

    pub fn ensure_present(&mut self, tooltip: &str) {
        let _ = self.sync(tooltip);
    }

    pub fn remove(&mut self) {
        if !self.has_live_window() {
            return;
        }
        let nid = {
            let mut st = self.state.borrow_mut();
            if st.destroyed || !st.registered {
                return;
            }
            st.registered = false;
            st.version_4 = false;
            st.nid
        };
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
    }
}

impl Drop for AppTrayIcon {
    fn drop(&mut self) {
        self.remove();
        if self.has_live_window() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        self.hwnd = HWND::default();
        if !self.hicon.0.is_null() {
            unsafe {
                let _ = DestroyIcon(self.hicon);
            }
            self.hicon = HICON::default();
        }
    }
}
