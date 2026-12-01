use super::*;
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows::core::{Interface, PCWSTR, VARIANT};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;

thread_local! { static EVENTS: RefCell<Vec<Request>> = const { RefCell::new(Vec::new()) }; }

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(r) = window_message(h, m, w, l) {
        return r;
    }
    if m == WM_ACCESS_ACTION {
        if let Some(r) = take_request(h, w, l) {
            EVENTS.with(|events| events.borrow_mut().push(r));
        }
        return LRESULT(0);
    }
    if m == WM_KEYDOWN && key_down(h, w.0 as u16) {
        return LRESULT(0);
    }
    DefWindowProcW(h, m, w, l)
}

#[test]
fn windows_accessibility_client_and_keyboard_share_controls_on_a_private_desktop() {
    unsafe {
        let original = GetThreadDesktop(GetCurrentThreadId()).unwrap();
        let name =
            windows::core::HSTRING::from(format!("Batten-accessibility-{}", std::process::id()));
        let desktop = CreateDesktopW(
            &name,
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            DESKTOP_CREATEWINDOW.0
                | DESKTOP_READOBJECTS.0
                | DESKTOP_WRITEOBJECTS.0
                | DESKTOP_ENUMERATE.0,
            None,
        )
        .unwrap();
        SetThreadDesktop(desktop).unwrap();
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let class = windows::core::w!("BattenAccessibilityTestWindow");
        let instance = GetModuleHandleW(PCWSTR::null()).unwrap();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            lpszClassName: class,
            hInstance: instance.into(),
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            Default::default(),
            class,
            class,
            WS_POPUP,
            10,
            10,
            200,
            100,
            None,
            None,
            instance,
            None,
        )
        .unwrap();
        assert!(!IsWindowVisible(hwnd).as_bool());
        publish(
            hwnd,
            "Batten",
            1.0,
            vec![
                Control {
                    key: "wifi".into(),
                    name: "Wi-Fi".into(),
                    role: Role::Toggle(true),
                    enabled: true,
                    rect: HitRect::new(1., 1., 80., 20.),
                },
                Control {
                    key: "volume".into(),
                    name: "Volume".into(),
                    role: Role::Slider {
                        value: 43.,
                        min: 0.,
                        max: 100.,
                        step: 1.,
                    },
                    enabled: true,
                    rect: HitRect::new(1., 30., 80., 20.),
                },
            ],
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let raw = hwnd.0 as isize;
        let desk = desktop.0 as isize;
        let client = std::thread::spawn(move || {
            SetThreadDesktop(HDESK(desk as *mut _)).unwrap();
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            {
                let hwnd = HWND(raw as *mut _);
                let mut obj = std::ptr::null_mut();
                AccessibleObjectFromWindow(
                    hwnd,
                    OBJID_CLIENT.0 as u32,
                    &IAccessible::IID,
                    &mut obj,
                )
                .unwrap();
                let acc = IAccessible::from_raw(obj);
                assert_eq!(acc.accChildCount().unwrap(), 2);
                let wifi = VARIANT::from(1i32);
                assert_eq!(acc.get_accName(&wifi).unwrap().to_string(), "Wi-Fi");
                assert_ne!(
                    i32::try_from(&acc.get_accState(&wifi).unwrap()).unwrap()
                        & STATE_SYSTEM_CHECKED as i32,
                    0
                );
                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
                let root = uia.ElementFromHandle(hwnd).unwrap();
                let first = uia
                    .RawViewWalker()
                    .unwrap()
                    .GetFirstChildElement(&root)
                    .unwrap();
                assert_eq!(first.CurrentName().unwrap().to_string(), "Wi-Fi");
                let volume = uia.ElementFromIAccessible(&acc, 2).unwrap();
                assert_eq!(volume.CurrentName().unwrap().to_string(), "Volume");
                assert_eq!(
                    volume.CurrentControlType().unwrap(),
                    UIA_SliderControlTypeId
                );
                acc.accDoDefaultAction(&wifi).unwrap();
                SendMessageW(hwnd, WM_KEYDOWN, WPARAM(VK_TAB.0 as usize), LPARAM(0));
                SendMessageW(hwnd, WM_KEYDOWN, WPARAM(VK_TAB.0 as usize), LPARAM(0));
                SendMessageW(hwnd, WM_KEYDOWN, WPARAM(VK_RIGHT.0 as usize), LPARAM(0));
            }
            CoUninitialize();
        });
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            if client.is_finished() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "accessibility client did not return"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        client.join().unwrap();
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
        let actions = EVENTS.with(|e| e.take());
        assert!(actions
            .iter()
            .any(|r| r.key == "wifi" && r.action == Action::Invoke));
        assert!(
            actions
                .iter()
                .any(|r| r.key == "volume" && r.action == Action::SetValue(44.0)),
            "{actions:?}"
        );
        assert_eq!(focused_key(hwnd).as_deref(), Some("volume"));
        DestroyWindow(hwnd).unwrap();
        assert!(focused_key(hwnd).is_none());
        UnregisterClassW(class, instance).unwrap();
        CoUninitialize();
        SetThreadDesktop(original).unwrap();
        CloseDesktop(desktop).unwrap();
    }
}
