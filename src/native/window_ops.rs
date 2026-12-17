use super::*;

#[derive(Debug, Clone, Default)]
pub struct MonitorDesc {
    pub handle: isize,
    pub bounds: RECT,
    pub dpi: u32,
    pub is_primary: bool,
    pub device_name: String,
    pub refresh_hz: u32,
}

impl MonitorDesc {
    pub fn scale(&self) -> f32 {
        (self.dpi as f32 / 96.0).max(1.0)
    }

    pub fn width_px(&self) -> i32 {
        self.bounds.right - self.bounds.left
    }

    pub fn height_px(&self) -> i32 {
        self.bounds.bottom - self.bounds.top
    }

    /// Returns Windows desktop work area (`rcWork`) for this monitor, falling back to `bounds`.
    pub fn work_area(&self) -> RECT {
        if self.handle != 0 {
            unsafe {
                let mut mi = MONITORINFOEXW::default();
                mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
                if GetMonitorInfoW(HMONITOR(self.handle as *mut _), &mut mi as *mut _ as *mut _)
                    .as_bool()
                {
                    return mi.monitorInfo.rcWork;
                }
            }
        }
        self.bounds
    }
}

/// Converts a display refresh rate in Hz into an adaptive timer interval in milliseconds.
#[inline]
pub fn frame_interval_ms(hz: u32) -> u32 {
    (1000.0 / hz.clamp(30, 500) as f32).floor().max(2.0) as u32
}

/// Queries the maximum current display refresh rate across all connected monitors.
pub fn max_display_refresh_hz() -> u32 {
    enumerate_monitors()
        .into_iter()
        .map(|m| m.refresh_hz)
        .max()
        .unwrap_or(60)
        .clamp(30, 500)
}

pub(super) unsafe fn query_device_refresh_hz(device_name_utf16: &[u16]) -> u32 {
    let mut dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    if EnumDisplaySettingsW(
        PCWSTR(device_name_utf16.as_ptr()),
        ENUM_CURRENT_SETTINGS,
        &mut dm,
    )
    .as_bool()
        && dm.dmDisplayFrequency > 1
    {
        dm.dmDisplayFrequency.clamp(30, 500)
    } else {
        60
    }
}


pub(super) static SYSTEM_DARK_MODE_CACHE: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(2);

pub(super) fn query_system_dark_mode_registry() -> bool {
    const SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    let sub = to_wide(SUBKEY);
    let val = to_wide("AppsUseLightTheme");
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return true;
        }
        let mut data: u32 = 0;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let mut ty = REG_DWORD;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val.as_ptr()),
            None,
            Some(&mut ty),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            data == 0
        } else {
            true
        }
    }
}

pub fn refresh_system_dark_mode() -> bool {
    let dark = query_system_dark_mode_registry();
    SYSTEM_DARK_MODE_CACHE.store(
        if dark { 1 } else { 0 },
        std::sync::atomic::Ordering::Relaxed,
    );
    dark
}

pub fn detect_system_dark_mode() -> bool {
    let v = SYSTEM_DARK_MODE_CACHE.load(std::sync::atomic::Ordering::Relaxed);
    if v <= 1 {
        v == 1
    } else {
        refresh_system_dark_mode()
    }
}

pub fn enumerate_monitors() -> Vec<MonitorDesc> {
    let mut list: Vec<MonitorDesc> = Vec::new();
    unsafe extern "system" fn cb(hmon: HMONITOR, _hdc: HDC, _rc: *mut RECT, data: LPARAM) -> BOOL {
        let out = &mut *(data.0 as *mut Vec<MonitorDesc>);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut mi as *mut _ as *mut _).as_bool() {
            let mut dx = 96u32;
            let mut dy = 96u32;
            let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let len = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
            let device_name = String::from_utf16_lossy(&mi.szDevice[..len]);
            let refresh_hz = query_device_refresh_hz(&mi.szDevice);
            out.push(MonitorDesc {
                handle: hmon.0 as isize,
                bounds: mi.monitorInfo.rcMonitor,
                dpi: dx.max(96),
                is_primary: (mi.monitorInfo.dwFlags & 1) != 0,
                device_name,
                refresh_hz,
            });
        }
        BOOL(1)
    }

    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(cb),
            LPARAM(&mut list as *mut Vec<MonitorDesc> as isize),
        );
    }
    list.sort_by_key(|m| (!m.is_primary, m.bounds.left, m.bounds.top));
    list
}

/// Extends DWM glass frame across the entire window and applies OS-appropriate material attributes.
pub fn apply_window_material(hwnd: HWND, dark: bool, material: BackdropMaterial, round: bool) {
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let caps = os_capabilities();
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        let host_off = BOOL::from(false);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &host_off as *const _ as *const _,
            std::mem::size_of_val(&host_off) as u32,
        );
        let _ = SetWindowRgn(hwnd, None, true);

        let dark_val: BOOL = BOOL::from(dark);
        if caps.supports_immersive_dark_v20 {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        } else if caps.supports_immersive_dark_v19 {
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(19),
                &dark_val as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        }

        if caps.supports_dwm_system_backdrop {
            let backdrop = match material {
                BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic => DWMSBT_TRANSIENTWINDOW,
                BackdropMaterial::Mica => DWMSBT_MAINWINDOW,
                BackdropMaterial::MicaAlt => DWMSBT_TABBEDWINDOW,
                BackdropMaterial::Solid => DWMSBT_NONE,
            };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                std::mem::size_of_val(&backdrop) as u32,
            );
        } else {
            compat::apply_swca_accent(hwnd, dark, material);
        }

        if caps.supports_dwm_round_corners {
            let corner = if round { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );
        }

        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

pub fn is_window_foreground_or_owned(target_hwnd: HWND) -> bool {
    is_window_foreground_or_owned_with_prev(target_hwnd, None)
}

pub(crate) unsafe fn hwnd_matches_target_or_owned(candidate: HWND, target_hwnd: HWND) -> bool {
    if candidate.0.is_null() {
        return false;
    }
    if candidate == target_hwnd
        || GetAncestor(candidate, GA_ROOTOWNER) == target_hwnd
        || GetAncestor(candidate, GA_ROOT) == target_hwnd
        || GetWindow(candidate, GW_OWNER).ok() == Some(target_hwnd)
        || IsChild(target_hwnd, candidate).as_bool()
    {
        return true;
    }
    let desktop = GetDesktopWindow();
    let cand_root_owner = GetAncestor(candidate, GA_ROOTOWNER);
    let target_root_owner = GetAncestor(target_hwnd, GA_ROOTOWNER);
    if !cand_root_owner.0.is_null()
        && cand_root_owner == target_root_owner
        && cand_root_owner != desktop
    {
        return true;
    }

    let mut cur = candidate;
    for _ in 0..6 {
        let parent = GetParent(cur).unwrap_or_default();
        if !parent.0.is_null() {
            if parent == target_hwnd {
                return true;
            }
            cur = parent;
            continue;
        }
        let owner = GetWindow(cur, GW_OWNER).unwrap_or_default();
        if !owner.0.is_null() {
            if owner == target_hwnd {
                return true;
            }
            cur = owner;
            continue;
        }
        break;
    }

    // UWP ApplicationFrameWindow hosts a child Windows.UI.Core.CoreWindow from the real app PID.
    let mut targ_cls = [0u16; 64];
    let tlen = GetClassNameW(target_hwnd, &mut targ_cls);
    if tlen > 0
        && String::from_utf16_lossy(&targ_cls[..tlen as usize]) == "ApplicationFrameWindow"
    {
        let core_cls = to_wide("Windows.UI.Core.CoreWindow");
        let core = FindWindowExW(
            target_hwnd,
            HWND::default(),
            PCWSTR(core_cls.as_ptr()),
            PCWSTR::null(),
        )
        .unwrap_or_default();
        if !core.0.is_null() {
            if core == candidate {
                return true;
            }
            let mut core_pid = 0u32;
            let mut cand_pid = 0u32;
            GetWindowThreadProcessId(core, Some(&mut core_pid));
            GetWindowThreadProcessId(candidate, Some(&mut cand_pid));
            if core_pid != 0 && cand_pid == core_pid {
                let mut cand_cls = [0u16; 64];
                let clen = GetClassNameW(candidate, &mut cand_cls);
                let cname = String::from_utf16_lossy(&cand_cls[..clen as usize]);
                if cname != "ApplicationFrameWindow" {
                    return true;
                }
            }
        }
    }
    false
}

pub(super) unsafe fn is_distinct_taskbar_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if (ex & WS_EX_TOOLWINDOW.0) != 0 {
        return false;
    }
    let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
    if !owner.0.is_null() && (ex & WS_EX_APPWINDOW.0) == 0 {
        return false;
    }
    if (ex & WS_EX_APPWINDOW.0) != 0 {
        return true;
    }
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    (style & WS_CAPTION.0) == WS_CAPTION.0 && GetWindowTextLengthW(hwnd) > 0
}

pub fn is_window_foreground_or_owned_with_prev(
    target_hwnd: HWND,
    prev_fg: Option<HWND>,
) -> bool {
    unsafe {
        if target_hwnd.0.is_null()
            || !IsWindow(target_hwnd).as_bool()
            || IsIconic(target_hwnd).as_bool()
        {
            return false;
        }
        let fg = GetForegroundWindow();
        if hwnd_matches_target_or_owned(fg, target_hwnd) {
            return true;
        }
        if let Some(prev) = prev_fg {
            if !prev.0.is_null()
                && IsWindow(prev).as_bool()
                && hwnd_matches_target_or_owned(prev, target_hwnd)
            {
                return true;
            }
        }
        false
    }
}

/// Checks whether `target_hwnd` (or an owned dialog / unowned same-PID auxiliary popup) is foreground.
pub fn is_window_foreground_or_same_app(
    target_hwnd: HWND,
    prev_fg: Option<HWND>,
    sibling_task_hwnds: &[HWND],
) -> bool {
    if is_window_foreground_or_owned_with_prev(target_hwnd, prev_fg) {
        return true;
    }
    unsafe {
        if target_hwnd.0.is_null()
            || !IsWindow(target_hwnd).as_bool()
            || IsIconic(target_hwnd).as_bool()
        {
            return false;
        }
        let mut target_pid = 0u32;
        GetWindowThreadProcessId(target_hwnd, Some(&mut target_pid));
        if target_pid == 0 {
            return false;
        }
        for cand in [GetForegroundWindow(), prev_fg.unwrap_or_default()] {
            if cand.0.is_null()
                || !IsWindow(cand).as_bool()
                || sibling_task_hwnds.contains(&cand)
            {
                continue;
            }
            let mut cand_pid = 0u32;
            GetWindowThreadProcessId(cand, Some(&mut cand_pid));
            if cand_pid == target_pid && !is_distinct_taskbar_window(cand) {
                return true;
            }
        }
        false
    }
}

pub fn force_minimize_window_async(hwnd: HWND, force: bool) -> bool {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return false;
        }
        if IsIconic(hwnd).as_bool() {
            return true;
        }
        const WS_DISABLED_U32: u32 = 0x0800_0000;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if (style & WS_DISABLED_U32) != 0 {
            let popup = GetLastActivePopup(hwnd);
            if !popup.0.is_null()
                && popup != hwnd
                && IsWindowVisible(popup).as_bool()
                && !IsIconic(popup).as_bool()
            {
                let _ = ShowWindowAsync(popup, SW_MINIMIZE);
            }
        }
        let cmd = if force { SW_FORCEMINIMIZE } else { SW_MINIMIZE };
        ShowWindowAsync(hwnd, cmd).as_bool()
    }
}

pub fn force_minimize_syscommand(hwnd: HWND) -> bool {
    force_minimize_window_async(hwnd, false)
}

pub fn minimize_task_window(hwnd: HWND) -> bool {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return false;
        }
        if IsIconic(hwnd).as_bool() {
            return true;
        }
        const WS_DISABLED_U32: u32 = 0x0800_0000;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if (style & WS_DISABLED_U32) != 0 {
            let popup = GetLastActivePopup(hwnd);
            if !popup.0.is_null()
                && popup != hwnd
                && IsWindowVisible(popup).as_bool()
                && !IsIconic(popup).as_bool()
            {
                let _ = PostMessageW(popup, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
            }
            return ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool();
        }
        let mut cls = [0u16; 64];
        let clen = GetClassNameW(hwnd, &mut cls);
        let is_uwp_frame =
            clen > 0 && String::from_utf16_lossy(&cls[..clen as usize]) == "ApplicationFrameWindow";
        if is_uwp_frame || (style & WS_MINIMIZEBOX.0) != 0 {
            if PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0)).is_ok() {
                return true;
            }
            return ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool();
        }
        if ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool() {
            return true;
        }
        PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0)).is_ok()
    }
}

pub(crate) fn should_attach_thread_input(cur_tid: u32, other_tid: u32, other_hung: bool) -> bool {
    other_tid != 0 && other_tid != cur_tid && !other_hung
}

pub fn force_activate_window(hwnd: HWND) -> bool {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return false;
        }
        let _diag = crash_diag::enter_diag_op(crash_diag::DiagOp::ForceActivateWindow, 0);
        let popup = GetLastActivePopup(hwnd);
        let popup_enabled = !popup.0.is_null()
            && IsWindowVisible(popup).as_bool()
            && (GetWindowLongPtrW(popup, GWL_STYLE) as u32 & 0x0800_0000) == 0;
        let target = if popup_enabled {
            popup
        } else {
            hwnd
        };
        let target_hung = IsHungAppWindow(target).as_bool()
            || (target != hwnd && IsHungAppWindow(hwnd).as_bool());
        let was_iconic = IsIconic(hwnd).as_bool();
        let mut restore_ok = true;
        if was_iconic {
            restore_ok &= ShowWindowAsync(hwnd, SW_RESTORE).as_bool();
        }
        if target != hwnd && IsIconic(target).as_bool() {
            restore_ok &= ShowWindowAsync(target, SW_RESTORE).as_bool();
        }

        let mut target_pid = 0u32;
        let target_tid = GetWindowThreadProcessId(target, Some(&mut target_pid));
        if target_pid != 0 {
            let _ = AllowSetForegroundWindow(target_pid);
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);

        let is_target_or_same_app_fg = || {
            GetForegroundWindow() == target
                || is_window_foreground_or_owned(hwnd)
                || is_window_foreground_or_same_app(hwnd, None, &[])
        };
        let mut fg_ok = SetForegroundWindow(target).as_bool();

        if !fg_ok && !is_target_or_same_app_fg() {
            let cur_tid = GetCurrentThreadId();
            let fg_hwnd = GetForegroundWindow();
            let fg_tid = if !fg_hwnd.0.is_null() {
                GetWindowThreadProcessId(fg_hwnd, None)
            } else {
                0
            };
            let fg_hung = !fg_hwnd.0.is_null() && IsHungAppWindow(fg_hwnd).as_bool();
            let attach_fg = should_attach_thread_input(cur_tid, fg_tid, fg_hung);
            let attach_target =
                fg_tid != target_tid && should_attach_thread_input(cur_tid, target_tid, target_hung);
            let attached_fg = attach_fg && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
            let attached_target =
                attach_target && AttachThreadInput(cur_tid, target_tid, true).as_bool();

            if !was_iconic && !target_hung {
                let _ = BringWindowToTop(target);
            }
            if !IsWindowVisible(target).as_bool() {
                if !target_hung {
                    let _ = SetWindowPos(
                        target,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
                    );
                } else {
                    let _ = ShowWindowAsync(target, SW_SHOW);
                }
            }
            fg_ok = SetForegroundWindow(target).as_bool() || fg_ok;

            if attached_target {
                let _ = AttachThreadInput(cur_tid, target_tid, false);
            }
            if attached_fg {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
        }

        if !fg_ok && !is_target_or_same_app_fg() {
            send_dummy_mask_key();
            if !was_iconic && !target_hung {
                let _ = BringWindowToTop(target);
            }
            fg_ok = SetForegroundWindow(target).as_bool() || fg_ok;
        }
        if !fg_ok && !is_target_or_same_app_fg() && !target_hung {
            SwitchToThisWindow(target, true);
        }
        restore_ok && (fg_ok || is_target_or_same_app_fg())
    }
}

pub fn set_window_rounded_region(hwnd: HWND, w: i32, h: i32, radius_px: i32) {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return;
        }
        if radius_px <= 1 || w <= 4 || h <= 4 {
            let _ = SetWindowRgn(hwnd, None, true);
            return;
        }
        let d = (radius_px * 2).min(w).min(h);
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
        if !rgn.is_invalid() {
            let _ = SetWindowRgn(hwnd, rgn, true);
        }
    }
}

pub fn refit_maximized_windows() {
    unsafe {
        // Ask top-level windows to re-query SPI_SETWORKAREA gently instead of forcing
        // SWP_FRAMECHANGED on third-party Electron/Chromium/WinUI windows (which corrupts DWM/NCCALCSIZE hit-testing).
        let _ = SendNotifyMessageW(
            HWND_BROADCAST,
            windows::Win32::UI::WindowsAndMessaging::WM_SETTINGCHANGE,
            WPARAM(0x002F),
            LPARAM(0),
        );
    }
}

pub fn ensure_workarea_released_and_refit() {
    let cur_state = send_explorer_appbar_state(ABM_GETSTATE, 0).unwrap_or(0);
    if (cur_state & ABS_AUTOHIDE as usize) == 0 {
        let _ = send_explorer_appbar_state(ABM_SETSTATE, ABS_AUTOHIDE as i64);
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    let has_stuck_strip = |mons: &[MonitorDesc]| -> bool {
        mons.iter().any(|m| {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if unsafe { GetMonitorInfoW(HMONITOR(m.handle as *mut _), &mut mi).as_bool() } {
                let b_gap = mi.rcMonitor.bottom - mi.rcWork.bottom;
                let t_gap = mi.rcWork.top - mi.rcMonitor.top;
                (24..=160).contains(&b_gap) || (24..=160).contains(&t_gap)
            } else {
                false
            }
        })
    };
    let mons = enumerate_monitors();
    if has_stuck_strip(&mons) {
        if (cur_state & ABS_AUTOHIDE as usize) == 0 {
            let _ = send_explorer_appbar_state(ABM_SETSTATE, ABS_ALWAYSONTOP as i64);
            let _ = send_explorer_appbar_state(ABM_SETSTATE, ABS_AUTOHIDE as i64);
        }
        for h in find_native_taskbars() {
            record_and_hide_native_taskbar(h);
        }
    }
    refit_maximized_windows();
}

pub fn window_exe_name(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        static PID_EXE_CACHE: OnceLock<Mutex<HashMap<u32, (Instant, Option<String>)>>> =
            OnceLock::new();
        let cache = PID_EXE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let now = Instant::now();
        if let Ok(guard) = cache.lock() {
            if let Some((ts, name)) = guard.get(&pid) {
                if now.duration_since(*ts) < Duration::from_secs(10) {
                    return name.clone();
                }
            }
        }
        let resolved = (|| {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = windows::Win32::Foundation::CloseHandle(h);
            if !ok || len == 0 {
                return None;
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            Path::new(&full)
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
        })();
        if let Ok(mut guard) = cache.lock() {
            if guard.len() >= 256 {
                guard.retain(|_, (ts, _)| now.duration_since(*ts) < Duration::from_secs(10));
                if guard.len() >= 256 {
                    guard.clear();
                }
            }
            guard.insert(pid, (now, resolved.clone()));
        }
        resolved
    }
}

pub fn foreground_exe_name_on_monitor(mon: &MonitorDesc) -> Option<String> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || is_our_window(fg) || !IsWindowVisible(fg).as_bool() {
            return None;
        }
        let mut cls = [0u16; 64];
        let len = GetClassNameW(fg, &mut cls);
        if len > 0 {
            let cname = String::from_utf16_lossy(&cls[..len as usize]);
            if cname == "Progman" || cname == "WorkerW" || cname == "Shell_TrayWnd" || cname == "Shell_SecondaryTrayWnd" {
                return None;
            }
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if hmon.0 as isize != mon.handle {
            return None;
        }
        window_exe_name(fg)
    }
}

pub fn list_running_app_exes() -> Vec<String> {
    struct Ctx {
        set: std::collections::BTreeSet<String>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() || is_our_window(hwnd) {
            return BOOL(1);
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
            return BOOL(1);
        }
        if GetWindowTextLengthW(hwnd) <= 0 {
            return BOOL(1);
        }
        if let Some(exe) = window_exe_name(hwnd) {
            if !matches!(
                exe.as_str(),
                "batten.exe"
                    | "explorer.exe"
                    | "applicationframehost.exe"
                    | "textinputhost.exe"
                    | "shellexperiencehost.exe"
                    | "startmenuexperiencehost.exe"
                    | "searchhost.exe"
            ) {
                let ctx = &mut *(lparam.0 as *mut Ctx);
                ctx.set.insert(exe);
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        set: std::collections::BTreeSet::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.set.into_iter().collect()
}

/// Returns lowercased `.exe` filenames for all accessible running processes (including
/// tray-only background processes with no visible app window).
pub fn list_all_running_process_exes() -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let self_pid = unsafe { GetCurrentProcessId() };
    let mut cap = 1024usize;
    let mut pids = vec![0u32; cap];
    let mut bytes_returned = 0u32;
    loop {
        let ok = unsafe {
            windows::Win32::System::ProcessStatus::EnumProcesses(
                pids.as_mut_ptr(),
                (pids.len() * std::mem::size_of::<u32>()) as u32,
                &mut bytes_returned,
            )
            .is_ok()
        };
        if !ok {
            return out;
        }
        let filled = bytes_returned as usize / std::mem::size_of::<u32>();
        if filled < pids.len() || cap >= 16_384 {
            pids.truncate(filled);
            break;
        }
        cap = (cap * 2).min(16_384);
        pids.resize(cap, 0);
    }
    let mut buf = [0u16; 520];
    for pid in pids {
        if pid == 0 || pid == self_pid {
            continue;
        }
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                continue;
            };
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(h);
            if ok && len > 0 {
                let full = String::from_utf16_lossy(&buf[..len as usize]);
                if let Some(name) = Path::new(&full)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                {
                    out.insert(name.to_ascii_lowercase());
                }
            }
        }
    }
    out
}

pub fn is_screenshot_tool_window(exe_lower: Option<&str>, class_name: &str) -> bool {
    let cls_lower = class_name.to_ascii_lowercase();
    if cls_lower.contains("screenclipping")
        || cls_lower.contains("pixpin")
        || cls_lower.contains("snipaste")
        || cls_lower.contains("sharex")
        || cls_lower.contains("qwindowtoolsavebits")
    {
        return true;
    }
    if let Some(exe) = exe_lower {
        if matches!(
            exe,
            "pixpin.exe"
                | "snipaste.exe"
                | "screenclippinghost.exe"
                | "snippingtool.exe"
                | "sharex.exe"
                | "flameshot.exe"
                | "greenshot.exe"
                | "fscapture.exe"
                | "picpick.exe"
                | "lightshot.exe"
                | "captura.exe"
        ) {
            return true;
        }
    }
    false
}

pub(crate) unsafe fn is_window_cloaked_native(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut _ as *mut _,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
}

pub(super) unsafe fn win_class_str(hwnd: HWND) -> String {
    let mut cls = [0u16; 96];
    let len = GetClassNameW(hwnd, &mut cls);
    if len > 0 {
        String::from_utf16_lossy(&cls[..len as usize])
    } else {
        String::new()
    }
}

pub(super) unsafe fn is_large_capture_rect(hwnd: HWND, rc: &RECT, cname: &str) -> bool {
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w < 200 || h < 120 {
        return false;
    }
    let cls_lower = cname.to_ascii_lowercase();
    if cls_lower.contains("screenclipping") || cls_lower.contains("capture") {
        return true;
    }
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !hmon.0.is_null() && GetMonitorInfoW(hmon, &mut mi).as_bool() {
        let mon_w = (mi.rcMonitor.right - mi.rcMonitor.left).max(1);
        let mon_h = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(1);
        return w * 4 >= mon_w * 3 && h * 4 >= mon_h * 3;
    }
    false
}

pub(super) unsafe fn is_visible_capture_window(hwnd: HWND) -> bool {
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() || rc.right - rc.left < 200 || rc.bottom - rc.top < 120 {
        return false;
    }
    let class_name = win_class_str(hwnd);
    is_large_capture_rect(hwnd, &rc, &class_name)
        && (is_screenshot_tool_window(None, &class_name)
            || is_screenshot_tool_window(window_exe_name(hwnd).as_deref(), &class_name))
}

pub fn is_screenshot_overlay_active() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && !is_our_window(fg) && IsWindowVisible(fg).as_bool()
            && is_visible_capture_window(fg)
            && !is_window_cloaked_native(fg)
        {
            return true;
        }
        let mut cur = GetTopWindow(None).unwrap_or_default();
        for _ in 0..28 {
            if cur.0.is_null() {
                break;
            }
            if IsWindowVisible(cur).as_bool() {
                let ex = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
                if (ex & WS_EX_TOPMOST.0) == 0 {
                    break;
                }
                if cur != fg && !is_our_window(cur) && is_visible_capture_window(cur)
                    && !is_window_cloaked_native(cur)
                {
                    return true;
                }
            }
            cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
        }
    }
    false
}

pub(crate) fn is_protected_topmost_window_style(
    style: u32,
    ex_style: u32,
    maximized: bool,
    is_fg_or_owned: bool,
) -> bool {
    let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    if (maximized || (style & WS_MAXIMIZE.0) != 0) && !is_tool_window {
        return false;
    }
    let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0;
    let has_min_max_box = (style & (WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0)) != 0;
    let has_resizable_sysmenu =
        (style & WS_THICKFRAME.0) != 0 && (style & WS_SYSMENU.0) != 0;
    let is_app_chrome_window =
        !is_tool_window && (has_caption || has_min_max_box || has_resizable_sysmenu);
    if (ex_style & WS_EX_APPWINDOW.0) == 0
        && (is_tool_window || ((style & WS_POPUP.0) != 0 && !is_app_chrome_window))
    {
        return true;
    }
    const WS_EX_NOACTIVATE_U32: u32 = 0x0800_0000;
    if (ex_style & WS_EX_NOACTIVATE_U32) != 0
        && (ex_style & WS_EX_APPWINDOW.0) == 0
        && !is_app_chrome_window
    {
        return true;
    }
    is_fg_or_owned
}

pub(super) fn is_protected_topmost_candidate(hwnd: HWND) -> bool {
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 };
    if (ex & WS_EX_TOPMOST.0) == 0 {
        return false;
    }
    let cname = unsafe { win_class_str(hwnd) };
    if matches!(
        cname.as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "FluentBarOverlay" | "BattenBackdrop" | "BattenEdgePreview"
    ) {
        return false;
    }
    if is_our_window(hwnd) {
        return false;
    }
    if crate::taskbar::tray::is_tray_popup_layer(hwnd) {
        return true;
    }
    if cname.contains("IME")
        || cname.contains("Cicero")
        || cname.contains("Candidate")
        || cname.contains("Voice")
        || matches!(
            cname.as_str(),
            "#32768"
                | "tooltips_class32"
                | "MSCTFIME UI"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "Xaml_WindowedPopupClass"
                | "InputWindow"
                | "IPTip_Main_Window"
        )
    {
        return true;
    }
    let exe = window_exe_name(hwnd);
    if is_screenshot_tool_window(exe.as_deref(), &cname) {
        return true;
    }
    if matches!(
        exe.as_deref(),
        Some(
            "textinputhost.exe"
                | "inputapp.exe"
                | "ctfmon.exe"
                | "chxime.exe"
                | "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "searchhost.exe"
                | "screenclippinghost.exe"
        )
    ) {
        return true;
    }
    unsafe {
        if is_window_covering_its_monitor(hwnd) {
            return false;
        }
        let fg = GetForegroundWindow();
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let maximized = IsZoomed(hwnd).as_bool();
        is_protected_topmost_window_style(style, ex, maximized, cur_eq_fg_or_owned(hwnd, fg))
    }
}

pub(super) unsafe fn cur_eq_fg_or_owned(hwnd: HWND, fg: HWND) -> bool {
    hwnd == fg || (!fg.0.is_null() && GetWindow(hwnd, GW_OWNER).unwrap_or_default() == fg)
}

pub fn find_lowest_protected_topmost_above(our_hwnd: HWND, scope_rect: RECT) -> Option<HWND> {
    find_lowest_protected_topmost_above_except(our_hwnd, scope_rect, HWND::default())
}

pub(crate) fn find_lowest_protected_topmost_above_except(
    our_hwnd: HWND,
    scope_rect: RECT,
    excluded: HWND,
) -> Option<HWND> {
    unsafe {
        let mut cur = GetTopWindow(None).unwrap_or_default();
        let mut lowest: Option<HWND> = None;
        for _ in 0..72 {
            if cur.0.is_null() {
                break;
            }
            if cur == our_hwnd || cur == excluded {
                cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
                continue;
            }
            if IsWindowVisible(cur).as_bool() && !is_window_cloaked_native(cur) {
                let ex = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
                if (ex & WS_EX_TOPMOST.0) == 0 {
                    break;
                }
                if is_our_window(cur) {
                    let cname = win_class_str(cur);
                    if (cname.starts_with("Batten") || cname.starts_with("FluentBar"))
                        && cname != "FluentBarOverlay"
                        && cname != "BattenBackdrop"
                        && cname != "BattenEdgePreview"
                    {
                        lowest = Some(cur);
                    }
                } else {
                    let mut rc = RECT::default();
                    let mut inter = RECT::default();
                    if GetWindowRect(cur, &mut rc).is_ok()
                        && windows::Win32::Graphics::Gdi::IntersectRect(&mut inter, &rc, &scope_rect)
                            .as_bool()
                        && is_protected_topmost_candidate(cur)
                    {
                        lowest = Some(cur);
                    }
                }
            }
            cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
        }
        lowest
    }
}

pub fn has_protected_topmost_above(our_hwnd: HWND, bar_rect: RECT) -> bool {
    find_lowest_protected_topmost_above(our_hwnd, bar_rect).is_some()
}

pub fn pick_lower_in_z_order(a: HWND, b: HWND) -> HWND {
    if a == b || a.0.is_null() {
        return b;
    }
    if b.0.is_null() {
        return a;
    }
    unsafe {
        let mut cur = GetTopWindow(None).unwrap_or_default();
        for _ in 0..256 {
            if cur.0.is_null() {
                break;
            }
            if cur == a {
                return b;
            }
            if cur == b {
                return a;
            }
            cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
        }
    }
    b
}

pub fn is_excluded_fullscreen_window(exe_lower: Option<&str>, class_name: &str, ex_style: u32) -> bool {
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
        return true;
    }
    if matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Xaml_WindowedPopupClass"
            | "ApplicationFrameInputSinkWindow"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
    ) {
        return true;
    }
    if is_screenshot_tool_window(exe_lower, class_name) {
        return true;
    }
    if exe_lower == Some("batten.exe") && class_name != "FluentBarSettingsV3" {
        return true;
    }
    false
}

pub fn is_shell_taskbar_summon_foreground(exe_lower: Option<&str>, class_name: &str, _ex_style: u32) -> bool {
    if matches!(class_name, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return true;
    }
    if matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
            | "XamlExplorerHostIslandWindow"
            | "ApplicationFrameInputSinkWindow"
    ) || is_screenshot_tool_window(exe_lower, class_name)
    {
        return false;
    }
    matches!(
        exe_lower,
        Some(
            "startmenuexperiencehost.exe"
                | "searchhost.exe"
                | "searchapp.exe"
                | "shellexperiencehost.exe"
        )
    )
}

pub(super) fn is_maximized_framed_window(maximized: bool, style: u32) -> bool {
    maximized && ((style & WS_CAPTION.0) == WS_CAPTION.0 || (style & WS_THICKFRAME.0) != 0)
}

pub(crate) fn monitor_has_reserved_work_area(mon_bounds: RECT, work_area: RECT) -> bool {
    work_area.right > work_area.left
        && work_area.bottom > work_area.top
        && ((work_area.left - mon_bounds.left) >= 16
            || (work_area.top - mon_bounds.top) >= 16
            || (mon_bounds.right - work_area.right) >= 16
            || (mon_bounds.bottom - work_area.bottom) >= 16)
}

pub(crate) fn is_maximized_non_fullscreen_window(
    maximized: bool,
    style: u32,
    visible_rc: RECT,
    mon_bounds: RECT,
    work_area: RECT,
) -> bool {
    if !is_maximized_framed_window(maximized, style) {
        return false;
    }
    !(monitor_has_reserved_work_area(mon_bounds, work_area)
        && rect_covers_monitor_bounds(visible_rc, mon_bounds))
}

pub(super) unsafe fn window_visible_bounds(hwnd: HWND, fallback: RECT) -> RECT {
    let mut ext = RECT::default();
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut ext as *mut _ as *mut _,
        std::mem::size_of::<RECT>() as u32,
    )
    .is_ok()
        && ext.right > ext.left
        && ext.bottom > ext.top
    {
        ext
    } else {
        fallback
    }
}

pub(crate) fn rect_covers_monitor_bounds(rc: RECT, mon_bounds: RECT) -> bool {
    rc.left <= mon_bounds.left + 2
        && rc.top <= mon_bounds.top + 2
        && rc.right >= mon_bounds.right - 2
        && rc.bottom >= mon_bounds.bottom - 2
}

pub(crate) fn rect_intersects_monitor_meaningfully(rc: RECT, mon_bounds: RECT) -> bool {
    let iw = (rc.right.min(mon_bounds.right) - rc.left.max(mon_bounds.left)).max(0);
    let ih = (rc.bottom.min(mon_bounds.bottom) - rc.top.max(mon_bounds.top)).max(0);
    iw >= 64 && ih >= 64
}

pub(super) unsafe fn is_window_covering_its_monitor(hwnd: HWND) -> bool {
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        return false;
    }
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if hmon.0.is_null() {
        return false;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
        return false;
    }
    rect_covers_monitor_bounds(rc, mi.rcMonitor)
}

pub(super) unsafe fn is_desktop_shell_host(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || is_window_cloaked_native(hwnd) {
        return false;
    }
    let mut cls = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut cls);
    if len != 7 {
        return false;
    }
    const PROGMAN: [u16; 7] = [0x0050, 0x0072, 0x006F, 0x0067, 0x006D, 0x0061, 0x006E];
    const WORKERW: [u16; 7] = [0x0057, 0x006F, 0x0072, 0x006B, 0x0065, 0x0072, 0x0057];
    if cls[..7] != PROGMAN && cls[..7] != WORKERW {
        return false;
    }
    FindWindowExW(
        hwnd,
        HWND::default(),
        windows::core::w!("SHELLDLL_DefView"),
        PCWSTR::null(),
    )
    .is_ok_and(|child| !child.0.is_null())
}

pub(super) unsafe fn window_class_and_exe_if_fullscreen_candidate(hwnd: HWND) -> Option<(u32, u32, RECT)> {
    if hwnd.0.is_null()
        || is_our_chrome_window(hwnd)
        || !IsWindow(hwnd).as_bool()
        || !IsWindowVisible(hwnd).as_bool()
        || IsIconic(hwnd).as_bool()
        || is_window_cloaked_native(hwnd)
    {
        return None;
    }
    let mut cls = [0u16; 96];
    let len = GetClassNameW(hwnd, &mut cls);
    let cname = if len > 0 {
        String::from_utf16_lossy(&cls[..len as usize])
    } else {
        String::new()
    };
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let exe = window_exe_name(hwnd);
    if is_excluded_fullscreen_window(exe.as_deref(), &cname, ex_style) {
        return None;
    }
    const WS_EX_TRANSPARENT_U32: u32 = 0x0000_0020;
    const WS_EX_NOACTIVATE_U32: u32 = 0x0800_0000;
    if (ex_style & (WS_EX_TRANSPARENT_U32 | WS_EX_NOACTIVATE_U32)) != 0
        && (ex_style & WS_EX_APPWINDOW.0) == 0
    {
        return None;
    }
    if (ex_style & WS_EX_LAYERED.0) != 0
        && (ex_style & WS_EX_TOPMOST.0) != 0
        && (ex_style & WS_EX_APPWINDOW.0) == 0
    {
        return None;
    }
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        return None;
    }
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    Some((style, ex_style, rc))
}

pub(super) unsafe fn hwnd_looks_fullscreen_on_monitor_with_work_area(
    hwnd: HWND,
    mon: &MonitorDesc,
    work_area: RECT,
) -> bool {
    let Some((style, _ex_style, rc)) = window_class_and_exe_if_fullscreen_candidate(hwnd) else {
        return false;
    };
    if !rect_covers_monitor_bounds(rc, mon.bounds) {
        return false;
    }
    let maximized = IsZoomed(hwnd).as_bool();
    if !is_maximized_framed_window(maximized, style) {
        return true;
    }
    let visible_rc = window_visible_bounds(hwnd, rc);
    !is_maximized_non_fullscreen_window(maximized, style, visible_rc, mon.bounds, work_area)
}

pub(super) unsafe fn hwnd_looks_fullscreen_on_monitor(hwnd: HWND, mon: &MonitorDesc) -> bool {
    hwnd_looks_fullscreen_on_monitor_with_work_area(hwnd, mon, mon.work_area())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FullscreenZScanStep {
    FullscreenMatch,
    BlockedByNonFullscreen,
    SkipFloatingTopmost,
}

pub(crate) fn classify_fullscreen_z_scan_window(
    covers_monitor: bool,
    is_maximized_framed: bool,
    is_topmost: bool,
    is_foreground: bool,
) -> FullscreenZScanStep {
    if covers_monitor && !is_maximized_framed {
        FullscreenZScanStep::FullscreenMatch
    } else if !is_topmost || is_foreground {
        FullscreenZScanStep::BlockedByNonFullscreen
    } else {
        FullscreenZScanStep::SkipFloatingTopmost
    }
}

pub fn active_fullscreen_hwnd_on_monitor_ex(
    mon: &MonitorDesc,
    allow_background_z_scan: bool,
) -> Option<HWND> {
    let work_area = mon.work_area();
    unsafe {
        let fg = GetForegroundWindow();
        if hwnd_looks_fullscreen_on_monitor_with_work_area(fg, mon, work_area) {
            return Some(fg);
        }
        if !fg.0.is_null()
            && !is_our_chrome_window(fg)
            && IsWindowVisible(fg).as_bool()
            && !IsIconic(fg).as_bool()
            && !is_window_cloaked_native(fg)
            && MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST).0 as isize == mon.handle
        {
            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            if !is_maximized_framed_window(IsZoomed(fg).as_bool(), style) {
                #[link(name = "shell32")]
                extern "system" {
                    fn SHQueryUserNotificationState(pquns: *mut i32) -> windows::core::HRESULT;
                }
                let mut quns = 0i32;
                // QUNS_BUSY can also describe presentation settings, independently of this window.
                if SHQueryUserNotificationState(&mut quns).is_ok()
                    && quns == windows::Win32::UI::Shell::QUNS_RUNNING_D3D_FULL_SCREEN.0
                {
                    let mut cls = [0u16; 96];
                    let len = GetClassNameW(fg, &mut cls);
                    let cname = if len > 0 {
                        String::from_utf16_lossy(&cls[..len as usize])
                    } else {
                        String::new()
                    };
                    let ex_style = GetWindowLongPtrW(fg, GWL_EXSTYLE) as u32;
                    let exe = window_exe_name(fg);
                    if !is_excluded_fullscreen_window(exe.as_deref(), &cname, ex_style) {
                        return Some(fg);
                    }
                }
            }
        }
        if allow_background_z_scan {
            let mut cur = GetTopWindow(None).unwrap_or_default();
            let mut walked = 0usize;
            let mut inspected_visible = 0usize;
            while !cur.0.is_null() && walked < 4096 && inspected_visible < 128 {
                walked += 1;
                if IsWindowVisible(cur).as_bool() && !IsIconic(cur).as_bool() {
                    let mut rc_pre = RECT::default();
                    if GetWindowRect(cur, &mut rc_pre).is_ok()
                        && rect_intersects_monitor_meaningfully(rc_pre, mon.bounds)
                    {
                        inspected_visible += 1;
                        if is_desktop_shell_host(cur) {
                            // Desktop sits at HWND_BOTTOM behind normal/fullscreen windows unless Win+D raised it.
                            break;
                        }
                        if let Some((style, ex_style, rc)) = window_class_and_exe_if_fullscreen_candidate(cur) {
                            if rect_intersects_monitor_meaningfully(rc, mon.bounds) {
                                let covers_mon = rect_covers_monitor_bounds(rc, mon.bounds);
                                if !covers_mon
                                    && !rect_intersects_monitor_meaningfully(
                                        window_visible_bounds(cur, rc),
                                        mon.bounds,
                                    )
                                {
                                    cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
                                    continue;
                                }
                                let maximized = IsZoomed(cur).as_bool();
                                let is_max_non_fs = if covers_mon && is_maximized_framed_window(maximized, style) {
                                    let visible_rc = window_visible_bounds(cur, rc);
                                    is_maximized_non_fullscreen_window(
                                        maximized,
                                        style,
                                        visible_rc,
                                        mon.bounds,
                                        work_area,
                                    )
                                } else {
                                    is_maximized_framed_window(maximized, style)
                                };
                                let step = classify_fullscreen_z_scan_window(
                                    covers_mon,
                                    is_max_non_fs,
                                    (ex_style & WS_EX_TOPMOST.0) != 0,
                                    cur == fg,
                                );
                                match step {
                                    FullscreenZScanStep::FullscreenMatch => return Some(cur),
                                    FullscreenZScanStep::BlockedByNonFullscreen => break,
                                    FullscreenZScanStep::SkipFloatingTopmost => {}
                                }
                            }
                        }
                    }
                }
                cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
            }
        }
    }
    None
}

pub fn active_fullscreen_hwnd_on_monitor(mon: &MonitorDesc) -> Option<HWND> {
    active_fullscreen_hwnd_on_monitor_ex(mon, true)
}

pub fn is_fullscreen_active_on_monitor(mon: &MonitorDesc) -> bool {
    active_fullscreen_hwnd_on_monitor(mon).is_some()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MonitorWindowOccupancy {
    pub has_maximized: bool,
    pub overlaps_bar: bool,
}

pub(crate) fn classify_window_occupancy(
    win_rc: RECT,
    bar_rc: RECT,
    mon_bounds: RECT,
    mon_work: RECT,
    is_zoomed: bool,
) -> (bool, bool) {
    let inter_w = win_rc.right.min(bar_rc.right) - win_rc.left.max(bar_rc.left);
    let inter_h = win_rc.bottom.min(bar_rc.bottom) - win_rc.top.max(bar_rc.top);
    let overlaps_bar = inter_w >= 2 && inter_h >= 2;
    let win_w = (win_rc.right - win_rc.left).max(0);
    let win_h = (win_rc.bottom - win_rc.top).max(0);
    let work_w = (mon_work.right - mon_work.left).max(1);
    let work_h = (mon_work.bottom - mon_work.top).max(1);
    let fills_work = win_w >= (work_w * 96) / 100
        && win_h >= (work_h * 92) / 100
        && rect_intersects_monitor_meaningfully(win_rc, mon_bounds);
    (is_zoomed || fills_work, overlaps_bar)
}

pub fn query_monitor_window_occupancy(mon: &MonitorDesc, bar_rc: RECT) -> MonitorWindowOccupancy {
    use windows::Win32::UI::WindowsAndMessaging::{GetLayeredWindowAttributes, LWA_ALPHA};
    let mut out = MonitorWindowOccupancy::default();
    let mon_work = mon.work_area();
    unsafe {
        let mut cur = GetTopWindow(None).unwrap_or_default();
        let mut checked = 0usize;
        while !cur.0.is_null() && checked < 128 {
            let next = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
            checked += 1;
            let hwnd = cur;
            cur = next;
            if is_our_chrome_window(hwnd)
                || !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
                || is_window_cloaked_native(hwnd)
            {
                continue;
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
                continue;
            }
            if (ex & WS_EX_LAYERED.0) != 0 {
                let mut alpha = 255u8;
                let mut flags = windows::Win32::UI::WindowsAndMessaging::LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok()
                    && (flags.0 & LWA_ALPHA.0) != 0
                    && alpha == 0
                {
                    continue;
                }
            }
            let cname = win_class_str(hwnd);
            if matches!(
                cname.as_str(),
                "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Progman"
                    | "WorkerW"
                    | "Windows.UI.Core.CoreWindow"
                    | "ApplicationManager_ImmersiveShellWindow"
                    | "ApplicationManager_DesktopShellWindow"
                    | "EdgeUiInputTopWndClass"
                    | "EdgeUiInputWndClass"
                    | "NativeHWNDHost"
                    | "ForegroundStaging"
            ) {
                continue;
            }
            let mut rc = RECT::default();
            let got_dwm = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rc as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok();
            if !got_dwm && GetWindowRect(hwnd, &mut rc).is_err() {
                continue;
            }
            if (rc.right - rc.left) < 80 || (rc.bottom - rc.top) < 60 {
                continue;
            }
            if !rect_intersects_monitor_meaningfully(rc, mon.bounds) {
                continue;
            }
            let same_mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize == mon.handle;
            let zoomed = same_mon && IsZoomed(hwnd).as_bool();
            let (is_max, overlaps) = classify_window_occupancy(rc, bar_rc, mon.bounds, mon_work, zoomed);
            out.has_maximized |= is_max;
            out.overlaps_bar |= overlaps;
            if out.has_maximized && out.overlaps_bar {
                break;
            }
        }
    }
    out
}

pub(crate) fn is_remote_control_exe(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "rustdesk.exe"
            | "uuremote.exe"
            | "todesk.exe"
            | "sunloginclient.exe"
            | "parsec.exe"
            | "parsecd.exe"
            | "teamviewer.exe"
            | "anydesk.exe"
            | "moonlight.exe"
    )
}

pub fn is_remote_control_session_active() -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
    unsafe {
        if GetSystemMetrics(SM_REMOTESESSION) != 0 {
            return true;
        }
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        if snap.is_invalid() {
            return false;
        }
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_ascii_lowercase();
                if is_remote_control_exe(&name) {
                    found = true;
                    break;
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

pub fn is_hwnd_still_fullscreen_on_monitor(hwnd: HWND, mon: &MonitorDesc) -> bool {
    unsafe { hwnd_looks_fullscreen_on_monitor(hwnd, mon) }
}

pub fn is_summoned_fullscreen_hwnd_alive_on_monitor(hwnd: HWND, mon: &MonitorDesc) -> bool {
    unsafe {
        if hwnd.0.is_null()
            || is_our_chrome_window(hwnd)
            || !IsWindow(hwnd).as_bool()
            || !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || is_window_cloaked_native(hwnd)
        {
            return false;
        }
        if MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize == mon.handle {
            return true;
        }
        let mut rc = RECT::default();
        GetWindowRect(hwnd, &mut rc).is_ok()
            && rect_intersects_monitor_meaningfully(rc, mon.bounds)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayTopology {
    Internal,
    Clone,
    Extend,
    External,
}

pub fn query_display_topology() -> Option<DisplayTopology> {
    for _ in 0..3 {
        let mut n_paths = 0u32;
        let mut n_modes = 0u32;
        unsafe {
            if GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut n_paths, &mut n_modes)
                != ERROR_SUCCESS
            {
                return None;
            }
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); (n_paths as usize).max(1)];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); (n_modes as usize).max(1)];
            let mut topo = DISPLAYCONFIG_TOPOLOGY_ID::default();
            let rc = QueryDisplayConfig(
                QDC_DATABASE_CURRENT,
                &mut n_paths,
                paths.as_mut_ptr(),
                &mut n_modes,
                modes.as_mut_ptr(),
                Some(&mut topo),
            );
            if rc == ERROR_SUCCESS {
                return match topo.0 as u32 {
                    1 => Some(DisplayTopology::Internal),
                    2 => Some(DisplayTopology::Clone),
                    4 => Some(DisplayTopology::Extend),
                    8 => Some(DisplayTopology::External),
                    _ => None,
                };
            }
            if rc != ERROR_INSUFFICIENT_BUFFER {
                return None;
            }
        }
    }
    None
}

pub fn set_display_topology(topo: DisplayTopology) -> bool {
    let (flag, arg) = match topo {
        DisplayTopology::Internal => (SDC_TOPOLOGY_INTERNAL, "/internal"),
        DisplayTopology::Clone => (SDC_TOPOLOGY_CLONE, "/clone"),
        DisplayTopology::Extend => (SDC_TOPOLOGY_EXTEND, "/extend"),
        DisplayTopology::External => (SDC_TOPOLOGY_EXTERNAL, "/external"),
    };
    let rc = unsafe { SetDisplayConfig(None, None, flag | SDC_APPLY) };
    if rc == 0 {
        return true;
    }
    try_shell_open("DisplaySwitch.exe", Some(arg))
}

