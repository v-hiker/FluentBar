use super::*;
use crate::config::{Config, ThemeMode};
use crate::flyouts::PopupHost;
use crate::native::MonitorDesc;
use crate::render::RenderEngine;
use std::cell::RefCell;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::GetTextColor;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, GetThreadDesktop, SetThreadDesktop, DESKTOP_CONTROL_FLAGS,
    DESKTOP_CREATEWINDOW, DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, HDESK,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardState, SetActiveWindow, SetKeyboardState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetGUIThreadInfo, GetParent, GetWindow, PeekMessageW, GUITHREADINFO,
    GWL_EXSTYLE, GWL_STYLE, GW_OWNER, MSG, PM_REMOVE, WM_GETFONT, WS_EX_NOREDIRECTIONBITMAP,
};

std::thread_local! {
    static EVENTS: RefCell<Vec<PopupEvent>> = const { RefCell::new(Vec::new()) };
}

unsafe fn collect_event(_: usize, event: PopupEvent) {
    EVENTS.with(|events| events.borrow_mut().push(event));
}

#[test]
fn native_search_keeps_editing_caret_and_keyboard_on_a_private_desktop() {
    on_private_desktop(
        concat!(
            module_path!(),
            "::native_search_keeps_editing_caret_and_keyboard_on_a_private_desktop"
        ),
        exercise_native_search,
    );
}

pub(in crate::flyouts) fn on_private_desktop(test_name: &str, exercise: unsafe fn()) {
    // Isolate the EDIT control's IME and desktop state from the other GUI tests.
    const CHILD: &str = "BATTEN_NATIVE_SEARCH_DESKTOP_TEST";
    if std::env::var_os(CHILD).is_none() {
        let test_name = test_name
            .strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::"))
            .unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test_name, "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "isolated search test failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    let name = HSTRING::from(format!("BattenSearchTest-{}", std::process::id()));
    let desktop = unsafe {
        CreateDesktopW(
            &name,
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            DESKTOP_CREATEWINDOW.0 | DESKTOP_READOBJECTS.0 | DESKTOP_WRITEOBJECTS.0,
            None,
        )
        .unwrap()
    };
    let handle = desktop.0 as isize;
    let test = std::thread::spawn(move || unsafe {
        let original = GetThreadDesktop(GetCurrentThreadId()).unwrap();
        SetThreadDesktop(HDESK(handle as *mut _)).unwrap();
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe { CoUninitialize() };
            }
        }
        {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let _com = Apartment;
            exercise();
        }
        let _ = SetThreadDesktop(original);
    });
    let res = test.join();
    let mut close = unsafe { CloseDesktop(desktop) };
    for _ in 1..40 {
        if !matches!(&close, Err(error) if error.code().0 as u32 == 0x800700aa) {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
        close = unsafe { CloseDesktop(desktop) };
    }
    res.unwrap();
    close.unwrap();
}

unsafe fn dispatch_search_focus_changes(hwnd: HWND) {
    let mut message = MSG::default();
    while PeekMessageW(
        &mut message,
        hwnd,
        WM_APP_SEARCH_FOCUS_CHANGED,
        WM_APP_SEARCH_FOCUS_CHANGED,
        PM_REMOVE,
    )
    .as_bool()
    {
        DispatchMessageW(&message);
    }
}

unsafe fn exercise_native_search() {
    let engine = RenderEngine::new().unwrap();
    let mut host = PopupHost::new_with_search(
        &engine,
        "BattenNativeSearchTest",
        490,
        180,
        0,
        collect_event,
    )
    .unwrap();
    let mon = MonitorDesc {
        handle: 0,
        bounds: RECT {
            left: 0,
            top: 0,
            right: 1600,
            bottom: 1000,
        },
        dpi: 192,
        is_primary: true,
        device_name: "test".into(),
        refresh_hz: 60,
    };
    let cfg = Config {
        theme_mode: ThemeMode::Light,
        ..Default::default()
    };
    host.set_size_and_place(490, 180, POINT { x: 730, y: 700 }, &mon, true, &cfg);
    host.configure_search(
        Some(HitRect::new(58.0, 12.0, 390.0, 36.0)),
        Lang::ZhCn,
        Rgba::new(22, 25, 30, 1.0),
        Rgba::new(250, 250, 252, 1.0),
        "搜索",
    );
    host.begin_draw();
    assert!(host.try_present_and_show(false, true));
    let hwnd = host.hwnd;
    let search = host.search_edit().unwrap();
    let edit = search.hwnd;
    let search_host = search.host_hwnd();
    for check_hwnd in [hwnd, search_host] {
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(
            check_hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
        .is_ok()
        {
            assert_eq!(cloaked, 0, "popup HWND must not remain cloaked after show");
        }
    }
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    assert_ne!(ex_style & WS_EX_NOREDIRECTIONBITMAP.0, 0);
    assert_eq!(
        GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CLIPCHILDREN.0,
        0
    );
    assert_eq!(GetWindow(search_host, GW_OWNER).unwrap(), hwnd);
    assert_eq!(GetParent(edit).unwrap(), search_host);
    assert!(host.owns_hwnd(hwnd) && host.owns_hwnd(search_host) && host.owns_hwnd(edit));
    assert!(IsWindowVisible(search_host).as_bool());
    let margins = SendMessageW(edit, EM_GETMARGINS, WPARAM(0), LPARAM(0)).0;
    assert_eq!((margins & 0xffff, margins >> 16), (6, 6));

    let _ = SetActiveWindow(host.hwnd);
    host.focus_search();
    assert_eq!(GetFocus(), edit);
    dispatch_search_focus_changes(hwnd);
    assert!(EVENTS.with(|events| events
        .take()
        .iter()
        .all(|event| !matches!(event, PopupEvent::RecoverRedraw))));
    assert_ne!(SendMessageW(edit, WM_GETFONT, WPARAM(0), LPARAM(0)).0, 0);

    let position = || {
        let mut window = RECT::default();
        let mut overlay = RECT::default();
        let mut child = RECT::default();
        GetWindowRect(hwnd, &mut window).unwrap();
        GetWindowRect(search_host, &mut overlay).unwrap();
        GetWindowRect(edit, &mut child).unwrap();
        assert_eq!(overlay, child);
        (
            (overlay.left - window.left, overlay.top - window.top),
            window.top,
        )
    };
    let before = position();
    host.pop_spring.snap(1.0);
    host.tick_anim();
    assert_eq!(position(), (before.0, before.1 - 36));

    let caret = || {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(GetCurrentThreadId(), &mut info).unwrap();
        assert_eq!(info.hwndCaret, edit);
        assert!(info.rcCaret.bottom > info.rcCaret.top);
        assert!(info.rcCaret.right > info.rcCaret.left);
        (info.rcCaret.left, info.rcCaret.right - info.rcCaret.left)
    };
    let (start_caret, start_w) = caret();
    assert!(start_w >= 4, "expected 200%-DPI caret >= 4px, got {start_w}");
    SendMessageW(edit, WM_CHAR, WPARAM('文' as usize), LPARAM(0));
    let (after_caret, after_w) = caret();
    assert!(after_caret > start_caret);
    assert!(after_w >= 4, "expected 200%-DPI caret >= 4px, got {after_w}");
    assert!(EVENTS.with(|events| events
        .take()
        .iter()
        .any(|event| matches!(event, PopupEvent::SearchChanged(query) if query == "文"))));

    SendMessageW(edit, EM_SETSEL, WPARAM(0), LPARAM(1));
    assert_eq!(
        SendMessageW(edit, EM_GETSEL, WPARAM(0), LPARAM(0)).0,
        1 << 16
    );
    SendMessageW(edit, WM_IME_STARTCOMPOSITION, WPARAM(0), LPARAM(0));
    SendMessageW(edit, WM_CHAR, WPARAM('字' as usize), LPARAM(0));
    SendMessageW(edit, WM_KEYDOWN, WPARAM(VK_DOWN.0 as usize), LPARAM(0));
    assert!(EVENTS.with(|events| events
        .take()
        .iter()
        .all(|event| !matches!(event, PopupEvent::SearchChanged(_) | PopupEvent::KeyDown(_)))));
    SendMessageW(edit, WM_IME_ENDCOMPOSITION, WPARAM(0), LPARAM(0));
    SendMessageW(edit, WM_KEYDOWN, WPARAM(VK_DOWN.0 as usize), LPARAM(0));
    assert!(EVENTS.with(|events| events
        .take()
        .iter()
        .any(|event| matches!(event, PopupEvent::KeyDown(key) if *key == VK_DOWN.0 ))));

    let other = TestWindow(
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            PCWSTR::null(),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            20,
            20,
            None,
            None,
            HINSTANCE::default(),
            None,
        )
        .unwrap(),
    );
    let _ = SetActiveWindow(other.0);
    assert_ne!(GetFocus(), edit);
    dispatch_search_focus_changes(hwnd);
    let events = EVENTS.with(RefCell::take);
    assert!(events
        .iter()
        .any(|event| matches!(event, PopupEvent::Deactivate)));
    assert!(events
        .iter()
        .any(|event| matches!(event, PopupEvent::RecoverRedraw)));
    host.search_edit().unwrap().set_rendered_focus(false);
    let _ = SetActiveWindow(hwnd);
    assert_eq!(GetFocus(), edit);
    dispatch_search_focus_changes(hwnd);
    let events = EVENTS.with(RefCell::take);
    assert!(events
        .iter()
        .all(|event| !matches!(event, PopupEvent::Deactivate)));
    assert!(events
        .iter()
        .any(|event| matches!(event, PopupEvent::RecoverRedraw)));

    assert_eq!(
        SendMessageW(
            edit,
            WM_MOUSEWHEEL,
            WPARAM(usize::from(-120_i16 as u16) << 16),
            LPARAM(0),
        ),
        LRESULT(0)
    );
    assert!(matches!(
        EVENTS.with(RefCell::take).as_slice(),
        [PopupEvent::Wheel(-120)]
    ));

    for ch in [b'\t', b'\r'] {
        assert_eq!(
            SendMessageW(edit, WM_CHAR, WPARAM(usize::from(ch)), LPARAM(0)),
            LRESULT(0)
        );
    }

    SetWindowTextW(edit, w!("alpha beta")).unwrap();
    SendMessageW(edit, EM_SETSEL, WPARAM(10), LPARAM(10));
    let mut keys = [0; 256];
    GetKeyboardState(&mut keys).unwrap();
    let mut ctrl = keys;
    ctrl[VK_CONTROL.0 as usize] = 0x80;
    ctrl[VK_MENU.0 as usize] = 0;
    ctrl[VK_SHIFT.0 as usize] = 0;
    SetKeyboardState(&ctrl).unwrap();
    assert_eq!(
        SendMessageW(edit, WM_CHAR, WPARAM(usize::from(b'\n')), LPARAM(0)),
        LRESULT(0)
    );
    SendMessageW(edit, WM_KEYDOWN, WPARAM(b'A' as usize), LPARAM(0));
    SendMessageW(edit, WM_CHAR, WPARAM(1), LPARAM(0));
    let selection = SendMessageW(edit, EM_GETSEL, WPARAM(0), LPARAM(0)).0;
    SendMessageW(edit, EM_SETSEL, WPARAM(10), LPARAM(10));
    SendMessageW(edit, WM_KEYDOWN, WPARAM(VK_BACK.0 as usize), LPARAM(0));
    SendMessageW(edit, WM_CHAR, WPARAM(0x7f), LPARAM(0));
    SetKeyboardState(&keys).unwrap();
    assert_eq!(selection, 10 << 16);
    assert_eq!(
        String::from_utf16_lossy(&host.search_edit().unwrap().text()),
        "alpha "
    );

    SendMessageW(edit, WM_IME_STARTCOMPOSITION, WPARAM(0), LPARAM(0));
    host.clear_search_edit();
    assert!(!host.search_is_composing());
    assert_eq!(GetWindowTextLengthW(edit), 0);
    assert_eq!(GetFocus(), edit);

    let mon = MonitorDesc { dpi: 96, ..mon };
    let cfg = Config {
        theme_mode: ThemeMode::Dark,
        ..cfg
    };
    host.set_size_and_place(490, 180, POINT { x: 730, y: 700 }, &mon, true, &cfg);
    host.configure_search(
        Some(HitRect::new(58.0, 12.0, 390.0, 36.0)),
        Lang::EnUs,
        Rgba::new(250, 250, 252, 1.0),
        Rgba::new(25, 28, 34, 1.0),
        "Search",
    );
    host.begin_draw();
    assert!(host.try_present_and_show(false, false));
    assert_eq!(GetFocus(), edit);
    let (_, w_1x) = caret();
    assert_eq!(w_1x, 2, "expected 100%-DPI caret == 2px, got {w_1x}");
    let margins = SendMessageW(edit, EM_GETMARGINS, WPARAM(0), LPARAM(0)).0;
    assert_eq!((margins & 0xffff, margins >> 16), (3, 3));
    let dc = GetDC(edit);
    assert!(!dc.0.is_null());
    SendMessageW(
        search_host,
        WM_CTLCOLOREDIT,
        WPARAM(dc.0 as usize),
        LPARAM(edit.0 as isize),
    );
    let text_color = GetTextColor(dc);
    ReleaseDC(edit, dc);
    assert_eq!(text_color, colorref(Rgba::new(250, 250, 252, 1.0)));
    host.hide();
    assert!(!IsWindowVisible(hwnd).as_bool());
    assert!(!IsWindowVisible(search_host).as_bool());
    EVENTS.with(|events| events.borrow_mut().clear());
    host.search_edit().unwrap().composing.set(true);
    SendMessageW(edit, WM_KILLFOCUS, WPARAM(0), LPARAM(0));
    assert!(!host.search_is_composing());
    dispatch_search_focus_changes(hwnd);
    assert!(EVENTS.with(RefCell::take).iter().all(|event| !matches!(
        event,
        PopupEvent::SearchChanged(_) | PopupEvent::RecoverRedraw
    )));
}

struct TestWindow(HWND);

impl Drop for TestWindow {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

#[test]
fn popup_opening_keeps_its_spring_on_redraw_and_settles_on_vsync() {
    on_private_desktop(
        concat!(
            module_path!(),
            "::popup_opening_keeps_its_spring_on_redraw_and_settles_on_vsync"
        ),
        exercise_opening_spring,
    );
}

unsafe fn exercise_opening_spring() {
    let engine = RenderEngine::new().unwrap();
    for (with_search, initial, response) in [(true, 0.90, 0.18), (false, 0.975, 0.20)] {
        let mut host = if with_search {
            PopupHost::new_with_search(&engine, "BattenSearchSpringTest", 240, 120, 0, collect_event)
        } else {
            PopupHost::new(&engine, "BattenPopupSpringTest", 240, 120, 0, collect_event)
        }
        .unwrap();
        assert_eq!(host.pop_spring.bounce, 0.0);
        assert_eq!(host.pop_spring.response, response);
        assert!(!host.is_animating());
        assert!(!host.tick_vsync());

        host.set_vsync_driven(true);
        host.begin_draw();
        assert!(host.try_present_and_show(false, true));
        assert_eq!(host.pop_spring.value, initial);
        assert!(host.is_animating());
        assert!(!host.pop_timer_armed.get());

        host.last_tick = std::time::Instant::now() - Duration::from_millis(16);
        assert!(host.tick_vsync());
        let spring = host.pop_spring;
        host.begin_draw();
        assert!(host.try_present_and_show(false, false));
        assert_eq!(host.pop_spring.value, spring.value);
        assert_eq!(host.pop_spring.velocity, spring.velocity);
        assert_eq!(host.pop_spring.target, spring.target);

        for _ in 0..60 {
            let previous = host.pop_spring.value;
            host.last_tick = std::time::Instant::now() - Duration::from_millis(16);
            let moving = host.tick_vsync();
            assert!(host.pop_spring.value >= previous && host.pop_spring.value <= 1.0);
            if !moving {
                break;
            }
        }
        assert!(!host.is_animating());
        assert!(!host.tick_vsync());
        assert_eq!(host.pop_spring.value, 1.0);
        assert_eq!(host.pop_spring.velocity, 0.0);
        assert_eq!(host.slide_offset(), 0.0);
    }
}
