use std::cell::RefCell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_VSC, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetClassNameW, GetClientRect, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, GWL_EXSTYLE, HC_ACTION, HHOOK, MSLLHOOKSTRUCT,
    OBJID_WINDOW, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_XBUTTONDOWN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

use crate::flyouts::is_point_outside_rect;
use crate::native::window_exe_name;

thread_local! {
    // WinEvent and low-level mouse callbacks are delivered to the registering UI thread.
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

#[derive(Default)]
pub(super) struct MonitorFlyoutWatch {
    source: Option<(HWND, u32)>,
}

struct Watch {
    monitor: HWND,
    pid: u32,
    events: HWINEVENTHOOK,
    flyout: Option<(HWND, HHOOK)>,
}

impl MonitorFlyoutWatch {
    pub(super) fn track(&mut self, source: Option<(HWND, u32)>) {
        if self.source == source {
            return;
        }
        WATCH.with_borrow_mut(|slot| *slot = None);
        self.source = None;
        if let Some((monitor, pid)) = source {
            if !matches!(
                window_exe_name(monitor).as_deref(),
                Some("argus.exe" | "argus-admin.exe")
            ) {
                return;
            }
            let events = unsafe {
                SetWinEventHook(
                    EVENT_OBJECT_DESTROY,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    None,
                    Some(flyout_event),
                    pid,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if !events.is_invalid() {
                WATCH.with_borrow_mut(|slot| {
                    *slot = Some(Watch {
                        monitor,
                        pid,
                        events,
                        flyout: None,
                    });
                });
                self.source = source;
            }
        }
    }
}

impl Drop for MonitorFlyoutWatch {
    fn drop(&mut self) {
        if self.source.is_some() {
            let _ = WATCH.try_with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    *slot = None;
                }
            });
        }
    }
}

impl Watch {
    fn stop_mouse_watch(&mut self) {
        if let Some((_, hook)) = self.flyout.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop_mouse_watch();
        unsafe {
            let _ = UnhookWinEvent(self.events);
        }
    }
}

unsafe extern "system" fn flyout_event(
    hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_invalid() || object != OBJID_WINDOW.0 || child != 0 {
        return;
    }
    WATCH.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return;
        };
        let Some(watch) = slot.as_mut().filter(|watch| watch.events == hook) else {
            return;
        };
        let tracked = watch.flyout.is_some_and(|(current, _)| current == hwnd);
        match event {
            EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE if tracked => watch.stop_mouse_watch(),
            EVENT_OBJECT_SHOW | EVENT_OBJECT_LOCATIONCHANGE => {
                if flyout_regions(hwnd, watch).is_none() {
                    if tracked {
                        watch.stop_mouse_watch();
                    }
                } else if !tracked {
                    watch.stop_mouse_watch();
                    if let Ok(module) = GetModuleHandleW(None) {
                        if let Ok(mouse) =
                            SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_event), module, 0)
                        {
                            watch.flyout = Some((hwnd, mouse));
                        }
                    }
                }
            }
            _ => {}
        }
    });
}

unsafe fn flyout_regions(hwnd: HWND, watch: &Watch) -> Option<(RECT, RECT)> {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != watch.pid || !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) != 0 {
        return None;
    }
    let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let popup_style = (WS_EX_TOOLWINDOW | WS_EX_TOPMOST).0;
    if style & popup_style != popup_style {
        return None;
    }
    let mut class = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut class);
    if len <= 0
        || !class[..len as usize]
            .iter()
            .copied()
            .eq("Zed::Window".encode_utf16())
    {
        return None;
    }
    let mut panel = RECT::default();
    GetClientRect(hwnd, &mut panel).ok()?;
    let dpi = GetDpiForWindow(hwnd);
    // Argus uses one GPUI window for the hover card, tray panel, and monitor.
    // Only the monitor panel uses a 380-DIP client area.
    if dpi == 0 || (panel.right - (380 * dpi as i32 + 48) / 96).abs() > 2 {
        return None;
    }
    let mut origin = POINT::default();
    if !ClientToScreen(hwnd, &mut origin).as_bool() {
        return None;
    }
    panel.left += origin.x;
    panel.right += origin.x;
    panel.top += origin.y;
    panel.bottom += origin.y;
    let mut monitor = RECT::default();
    if !IsWindowVisible(watch.monitor).as_bool() {
        return None;
    }
    GetWindowRect(watch.monitor, &mut monitor).ok()?;
    if !is_beside_monitor(panel, monitor, dpi as i32) {
        return None;
    }
    Some((panel, monitor))
}

fn is_beside_monitor(panel: RECT, monitor: RECT, dpi: i32) -> bool {
    let max_gap = dpi; // 96 DIPs accommodate auto-hide and the reserved taskbar area.
    let anchor_x = monitor.left + (monitor.right - monitor.left) / 2;
    let gap_above = monitor.top - panel.bottom;
    let gap_below = panel.top - monitor.bottom;
    panel.left <= anchor_x
        && anchor_x < panel.right
        && ((-2..=max_gap).contains(&gap_above) || (-2..=max_gap).contains(&gap_below))
}

unsafe extern "system" fn mouse_event(code: i32, message: WPARAM, extra: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && extra.0 != 0
        && matches!(
            message.0 as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        )
    {
        let point = (*(extra.0 as *const MSLLHOOKSTRUCT)).pt;
        WATCH.with(|slot| {
            let Ok(mut slot) = slot.try_borrow_mut() else { return };
            let Some(watch) = slot.as_mut() else { return };
            let Some((hwnd, _)) = watch.flyout else {
                return;
            };
            let Some((panel, monitor)) = flyout_regions(hwnd, watch) else {
                watch.stop_mouse_watch();
                return;
            };
            if outside_both(point, panel, monitor) {
                dismiss(hwnd);
            }
        });
    }
    CallNextHookEx(None, code, message, extra)
}

fn outside_both(point: POINT, panel: RECT, monitor: RECT) -> bool {
    is_point_outside_rect(point, panel) && is_point_outside_rect(point, monitor)
}

unsafe fn dismiss(hwnd: HWND) {
    // Use the panel's Escape handler so Argus owns the fade and sampling lifecycle.
    let scan_code = MapVirtualKeyW(VK_ESCAPE.0 as u32, MAPVK_VK_TO_VSC) as usize;
    let key = WPARAM(VK_ESCAPE.0 as usize);
    let down = 1 | (scan_code << 16);
    if PostMessageW(hwnd, WM_KEYDOWN, key, LPARAM(down as isize)).is_ok() {
        let up = down | (3 << 30);
        let _ = PostMessageW(hwnd, WM_KEYUP, key, LPARAM(up as isize));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outside_press_spares_the_monitor_and_panel_on_a_secondary_screen() {
        let panel = RECT {
            left: -750,
            top: 350,
            right: -180,
            bottom: 1045,
        };
        let monitor = RECT {
            left: -570,
            top: 1060,
            right: -360,
            bottom: 1100,
        };
        assert!(is_beside_monitor(panel, monitor, 144));
        assert!(!outside_both(POINT { x: -600, y: 500 }, panel, monitor));
        assert!(!outside_both(POINT { x: -540, y: 1065 }, panel, monitor));
        assert!(outside_both(POINT { x: -180, y: 500 }, panel, monitor));
        assert!(outside_both(POINT { x: 10, y: 50 }, panel, monitor));

        let other_panel = RECT {
            left: -1300,
            right: -800,
            ..panel
        };
        assert!(!is_beside_monitor(other_panel, monitor, 144));
        let below = RECT {
            top: 1115,
            bottom: 1810,
            ..panel
        };
        assert!(is_beside_monitor(below, monitor, 144));
    }
}
