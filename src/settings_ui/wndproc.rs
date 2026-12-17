use super::*;

pub(super) unsafe fn resolve_restore_monitor(
    hwnd: HWND,
    ud: &WndUd,
    proposed: Option<RECT>,
) -> HMONITOR {
    let valid_hmon = |raw: isize| -> Option<HMONITOR> {
        if raw == 0 {
            return None;
        }
        let hm = HMONITOR(raw as *mut _);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hm, &mut mi).as_bool() {
            Some(hm)
        } else {
            None
        }
    };

    if let Some(hm) = valid_hmon(ud.restoring_hmon.get()) {
        return hm;
    }

    let iconic = IsIconic(hwnd).as_bool();
    if iconic {
        ud.was_minimized.set(true);
    }
    let mut wr = RECT::default();
    let wr_ok = GetWindowRect(hwnd, &mut wr).is_ok();
    let offscreen = !wr_ok || (wr.left <= -20000 && wr.top <= -20000);

    if iconic || offscreen || ud.was_minimized.get() {
        if let Some(hm) = valid_hmon(ud.last_hmon.get()) {
            return hm;
        }
        if iconic {
            let hm = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if !hm.0.is_null() {
                ud.last_hmon.set(hm.0 as isize);
                return hm;
            }
        }
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(hwnd, &mut wp).is_ok() {
            let nrc = wp.rcNormalPosition;
            if nrc.right > nrc.left && nrc.bottom > nrc.top {
                let hm = MonitorFromRect(&nrc, MONITOR_DEFAULTTONEAREST);
                if !hm.0.is_null() {
                    ud.last_hmon.set(hm.0 as isize);
                    return hm;
                }
            }
        }
    }

    if let Some(rc) = proposed {
        if rc.right > rc.left && rc.bottom > rc.top && rc.left > -20000 && rc.top > -20000 {
            let hm = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
            if !hm.0.is_null() {
                return hm;
            }
        }
    }

    let hm = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if !hm.0.is_null() {
        return hm;
    }
    valid_hmon(ud.last_hmon.get()).unwrap_or(hm)
}

pub(super) unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WndUd;
    if let Some(ud) = ptr.as_ref() {
        keyboard::owned_window_focus(hwnd, msg, wparam, ud);
    }
    if let Some(r) = crate::accessibility::window_message(hwnd,msg,wparam,lparam) {return r;}
    if msg == WM_NCDESTROY {
        if !ptr.is_null() {
            drop(Box::from_raw(ptr));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ud = &*ptr;
    let sc = ud.scale.get().max(1.0);
    let cb = ud.cb;
    let tag = ud.tag;
    match msg {
        crate::accessibility::WM_ACCESS_ACTION => {
            if let Some(r) = crate::accessibility::take_request(hwnd,wparam,lparam) { cb(tag,SettingsEv::Access(r)); }
            LRESULT(0)
        }
        WM_NCCALCSIZE if wparam.0 != 0 => {
            let ncp = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
            if IsZoomed(hwnd).as_bool() {
                let hmon = resolve_restore_monitor(hwnd, ud, Some(ncp.rgrc[0]));
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if !hmon.0.is_null() && GetMonitorInfoW(hmon, &mut mi).as_bool() {
                    ncp.rgrc[0] = mi.rcWork;
                    ud.last_hmon.set(hmon.0 as isize);
                }
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let has_update = GetUpdateRect(hwnd, None, false).as_bool();
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            let skip_empty_dpi = ud.dpi_paint_skip.replace(false);
            if has_update || !skip_empty_dpi {
                cb(tag, SettingsEv::Paint);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let hmon = resolve_restore_monitor(hwnd, ud, None);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !hmon.0.is_null() && GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let work_w = (mi.rcWork.right - mi.rcWork.left).max(1);
                let work_h = (mi.rcWork.bottom - mi.rcWork.top).max(1);
                let (fit_w, fit_h) = SettingsWindow::fit_size_in_work_px(work_w, work_h, sc);
                mmi.ptMinTrackSize.x = ((520.0 * sc).round() as i32).min(fit_w);
                mmi.ptMinTrackSize.y = ((420.0 * sc).round() as i32).min(fit_h);
                mmi.ptMaxPosition.x = mi.rcWork.left - mi.rcMonitor.left;
                mmi.ptMaxPosition.y = mi.rcWork.top - mi.rcMonitor.top;
                mmi.ptMaxSize.x = work_w;
                mmi.ptMaxSize.y = work_h;
            } else {
                mmi.ptMinTrackSize.x = (520.0 * sc).round() as i32;
                mmi.ptMinTrackSize.y = (420.0 * sc).round() as i32;
            }
            LRESULT(0)
        }
        WM_DPICHANGED_MSG => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            let new_sc = (new_dpi / 96.0).max(1.0);
            let rc = *(lparam.0 as *const RECT);
            let zoomed = IsZoomed(hwnd).as_bool();
            let mut px = rc.left;
            let mut py = rc.top;
            let mut w_px = (rc.right - rc.left).max(1);
            let mut h_px = (rc.bottom - rc.top).max(1);
            let hmon = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !hmon.0.is_null() && GetMonitorInfoW(hmon, &mut mi).as_bool() {
                ud.last_hmon.set(hmon.0 as isize);
                let ww = (mi.rcWork.right - mi.rcWork.left).max(1);
                let wh = (mi.rcWork.bottom - mi.rcWork.top).max(1);
                if zoomed {
                    px = mi.rcWork.left;
                    py = mi.rcWork.top;
                    w_px = ww;
                    h_px = wh;
                } else {
                    w_px = w_px.clamp(1, ww);
                    h_px = h_px.clamp(1, wh);
                    px = px.clamp(mi.rcWork.left, (mi.rcWork.right - w_px).max(mi.rcWork.left));
                    py = py.clamp(mi.rcWork.top, (mi.rcWork.bottom - h_px).max(mi.rcWork.top));
                }
            }
            ud.scale.set(new_sc);
            ud.in_dpi_change.set(true);
            let _ = SetWindowPos(
                hwnd,
                None,
                px,
                py,
                w_px,
                h_px,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            ud.in_dpi_change.set(false);
            let _ = ValidateRect(hwnd, None);
            ud.dpi_paint_skip.set(true);
            let mut cli = RECT::default();
            let (cw, ch) = if GetClientRect(hwnd, &mut cli).is_ok() {
                ((cli.right - cli.left).max(1), (cli.bottom - cli.top).max(1))
            } else {
                (w_px.max(1), h_px.max(1))
            };
            let zoomed_after = IsZoomed(hwnd).as_bool();
            ud.w_log.set(((cw as f32) / new_sc).floor().max(1.0) as i32);
            ud.h_log.set(((ch as f32) / new_sc).floor().max(1.0) as i32);
            ud.maximized.set(zoomed_after);
            cb(tag, SettingsEv::DpiChanged(new_sc, px, py, cw, ch));
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                let lx = (sx - rc.left) as f32 / sc;
                let ly = (sy - rc.top) as f32 / sc;
                if !ud.maximized.get() {
                    let b = 6.0f32;
                    let w_l = ud.w_log.get() as f32;
                    let h_l = ud.h_log.get() as f32;
                    let left = lx < b;
                    let right = lx >= w_l - b;
                    let top = ly < b;
                    let bottom = ly >= h_l - b;
                    if top && left {
                        return LRESULT(HTTOPLEFT as isize);
                    }
                    if top && right {
                        return LRESULT(HTTOPRIGHT as isize);
                    }
                    if bottom && left {
                        return LRESULT(HTBOTTOMLEFT as isize);
                    }
                    if bottom && right {
                        return LRESULT(HTBOTTOMRIGHT as isize);
                    }
                    if left {
                        return LRESULT(HTLEFT as isize);
                    }
                    if right {
                        return LRESULT(HTRIGHT as isize);
                    }
                    if top {
                        return LRESULT(HTTOP as isize);
                    }
                    if bottom {
                        return LRESULT(HTBOTTOM as isize);
                    }
                }
                if ud.max_btn_rect.get().contains(lx, ly) {
                    return LRESULT(HTMAXBUTTON as isize);
                }
                if ly < HEADER_H && lx < ud.hdr_drag_max_x.get() && !ud.nav_tog_rect.get().contains(lx, ly) {
                    return LRESULT(HTCAPTION as isize);
                }
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_NCMOUSEMOVE_MSG => {
            if wparam.0 == HTMAXBUTTON as usize {
                let r = ud.max_btn_rect.get();
                let cx = r.x + r.w * 0.5;
                let cy = r.y + r.h * 0.5;
                cb(tag, SettingsEv::Move(cx, cy));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCMOUSELEAVE_MSG => {
            ud.nc_max_pressed.set(false);
            cb(tag, SettingsEv::Leave);
            LRESULT(0)
        }
        WM_NCLBUTTONDOWN_MSG if wparam.0 == HTMAXBUTTON as usize => {
            ud.nc_max_pressed.set(true);
            LRESULT(0)
        }
        WM_NCLBUTTONUP_MSG if wparam.0 == HTMAXBUTTON as usize => {
            let was = ud.nc_max_pressed.replace(false);
            if was {
                cb(tag, SettingsEv::NcMaxClick);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let idc = match ud.cursor_kind.get() {
                    4 => IDC_SIZEWE,
                    3 => IDC_SIZEALL,
                    2 => IDC_IBEAM,
                    1 => IDC_HAND,
                    _ => IDC_ARROW,
                };
                unsafe {
                    SetCursor(LoadCursorW(None, idc).unwrap_or_default());
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            cb(tag, SettingsEv::Close);
            LRESULT(0)
        }
        WM_MOVE => {
            let mut rc = RECT::default();
            if !IsIconic(hwnd).as_bool()
                && !ud.was_minimized.get()
                && GetWindowRect(hwnd, &mut rc).is_ok()
                && rc.left > -20000
                && rc.top > -20000
            {
                let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                if !hmon.0.is_null() {
                    ud.last_hmon.set(hmon.0 as isize);
                }
                cb(tag, SettingsEv::Moved(rc.left, rc.top));
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if wparam.0 == SIZE_MINIMIZED as usize {
                ud.was_minimized.set(true);
                let _ = KillTimer(hwnd, TIMER_ANIM);
                cb(tag, SettingsEv::Minimized(true));
            } else if !ud.in_dpi_change.get() {
                let w = (lparam.0 & 0xFFFF) as i16 as i32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if w > 0 && h > 0 {
                    if !IsIconic(hwnd).as_bool() {
                        ud.was_minimized.set(false);
                        let mut rc = RECT::default();
                        if GetWindowRect(hwnd, &mut rc).is_ok()
                            && rc.left > -20000
                            && rc.top > -20000
                        {
                            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                            if !hmon.0.is_null() {
                                ud.last_hmon.set(hmon.0 as isize);
                            }
                        }
                    }
                    let zoomed = IsZoomed(hwnd).as_bool();
                    ud.w_log.set(((w as f32) / sc).floor().max(1.0) as i32);
                    ud.h_log.set(((h as f32) / sc).floor().max(1.0) as i32);
                    ud.maximized.set(zoomed);
                    cb(tag, SettingsEv::Resized(w, h, zoomed));
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ANIM {
                cb(tag, SettingsEv::AnimTick);
            } else if wparam.0 == TIMER_FLASH {
                let _ = KillTimer(hwnd, TIMER_FLASH);
                cb(tag, SettingsEv::FlashExpired);
            } else if wparam.0 == TIMER_UNDO_TOAST {
                let _ = KillTimer(hwnd, TIMER_UNDO_TOAST);
                cb(tag, SettingsEv::UndoToastExpired);
            } else if wparam.0 == TIMER_WALLPAPER_RETRY {
                let _ = KillTimer(hwnd, TIMER_WALLPAPER_RETRY);
                cb(tag, SettingsEv::WallpaperRetry);
            } else if wparam.0 == TIMER_AUTOSAVE {
                let _ = KillTimer(hwnd, TIMER_AUTOSAVE);
                cb(tag, SettingsEv::AutoSaveTick);
            } else if wparam.0 == managers::COMPONENT_TIMER {
                cb(tag, SettingsEv::RefreshComponents);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !ud.tracking_mouse.get() {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    ud.tracking_mouse.set(true);
                }
            }
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            cb(tag, SettingsEv::Move(x, y));
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            ud.tracking_mouse.set(false);
            cb(tag, SettingsEv::Leave);
            LRESULT(0)
        }
        WM_CANCELMODE_MSG => {
            if unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() } == hwnd {
                ud.releasing_capture.set(true);
                let _ = ReleaseCapture();
                ud.releasing_capture.set(false);
            }
            ud.tracking_mouse.set(false);
            ud.nc_max_pressed.set(false);
            cb(tag, SettingsEv::Cancel);
            LRESULT(0)
        }
        WM_CAPTURECHANGED_MSG => {
            if ud.releasing_capture.get() || (lparam.0 as isize == hwnd.0 as isize) {
                return LRESULT(0);
            }
            ud.tracking_mouse.set(false);
            ud.nc_max_pressed.set(false);
            cb(tag, SettingsEv::Cancel);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = SetCapture(hwnd);
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            let shift = wparam.0 & windows::Win32::System::SystemServices::MK_SHIFT.0 as usize != 0;
            cb(tag, SettingsEv::Down(x, y, shift));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            ud.releasing_capture.set(true);
            let _ = ReleaseCapture();
            ud.releasing_capture.set(false);
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            cb(tag, SettingsEv::Up(x, y));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            cb(
                tag,
                SettingsEv::Wheel(delta, pt.x as f32 / sc, pt.y as f32 / sc),
            );
            LRESULT(0)
        }
        WM_KEYDOWN => {
            cb(tag, SettingsEv::KeyDown(wparam.0 as u16));
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_KILLFOCUS => {
            ud.text_input.reset();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CHAR_MSG => {
            if let Some(ch) = ud.text_input.push(wparam.0 as u16) {
                cb(tag, SettingsEv::Char(ch));
            }
            LRESULT(0)
        }
        x if x == WM_APP_UPDATE_READY => {
            cb(tag, SettingsEv::UpdateStatusReady);
            LRESULT(0)
        }
        x if x == WM_APP_IME_RESTART_READY => {
            cb(tag, SettingsEv::ImeRestartReady);
            LRESULT(0)
        }
        WM_SYSKEYDOWN => {
            let recording = unsafe {
                let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if raw != 0 {
                    (*(raw as *const WndUd)).is_recording.get()
                } else {
                    false
                }
            };
            if recording {
                cb(tag, SettingsEv::KeyDown(wparam.0 as u16));
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
