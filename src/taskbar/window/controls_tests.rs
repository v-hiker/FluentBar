use super::*;
use windows::core::{Interface, HSTRING, PCWSTR, VARIANT};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, SetThreadDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_CREATEWINDOW,
    DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, HDESK,
};
use windows::Win32::UI::Accessibility::{
    AccessibleObjectFromWindow, IAccessible, ROLE_SYSTEM_PUSHBUTTON,
};
use windows::Win32::UI::Controls::STATE_SYSTEM_INVISIBLE;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LEFT, VK_RETURN, VK_RIGHT};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, SendMessageW, MSG, OBJID_CLIENT, PM_REMOVE,
    STATE_SYSTEM_FOCUSED, WM_KEYDOWN,
};

/// A private Win32 desktop isolates foreground, shell hooks and focus from the user's
/// interactive desktop. The test never calls SwitchDesktop or injects system input.
#[test]
fn hidden_taskbar_keyboard_and_msaa_activate_batten_start() {
    // TaskbarManager registers single-process shell state. Give it a separate test
    // process so running cargo test with multiple test threads cannot share that state.
    const CHILD: &str = "BATTEN_KEYBOARD_DESKTOP_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                concat!(
                    module_path!(),
                    "::hidden_taskbar_keyboard_and_msaa_activate_batten_start"
                )
                .strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::"))
                .unwrap(),
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "isolated taskbar test failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    let name = HSTRING::from(format!("BattenControlsTest-{}", std::process::id()));
    let desktop = unsafe {
        CreateDesktopW(
            &name,
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            DESKTOP_READOBJECTS.0 | DESKTOP_CREATEWINDOW.0 | DESKTOP_WRITEOBJECTS.0,
            None,
        )
        .expect("create private desktop")
    };
    let handle = desktop.0 as isize;
    let result = std::thread::spawn(move || {
        unsafe { SetThreadDesktop(HDESK(handle as *mut _)).expect("attach UI thread to private desktop"); }
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap(); }
        struct Apartment;
        impl Drop for Apartment { fn drop(&mut self) { unsafe { CoUninitialize() }; } }
        let _com = Apartment;
        let cfg = Config {
            language: crate::config::LanguagePref::EnUs,
            bar_style: BarStyle::Windows11, icon_align: IconAlign::Left,
            multi_monitor_mode: MultiMonitorMode::PrimaryOnly,
            hide_native_taskbar: false, auto_hide: false, host_third_party_plugins: false,
            custom_start_menu: true, custom_search: true, show_bar_search: true,
            search_scope: crate::config::ComponentScope::All, material: BackdropMaterial::Solid,
            animations_enabled: false, show_bar_ime: false,
            ..Config::default()
        };
        let engine = Arc::new(RenderEngine::new().unwrap());
        let mut mgr = TaskbarManager::new(engine, &cfg, SystemState::default(), false).unwrap();
        let hwnd = mgr.bars.first().expect("primary taskbar surface").overlay_hwnd;
        assert!(!unsafe { IsWindowVisible(hwnd).as_bool() });
        mgr.render_bar_for_takeover(0);
        assert!(mgr.bars[0].first_frame_presented, "DirectComposition frame was not presented");
        assert!(!unsafe { IsWindowVisible(hwnd).as_bool() });

        // Use the same MSAA client entry point as assistive technology, including
        // the actual overlay window's WM_GETOBJECT implementation.
        let mut raw = std::ptr::null_mut();
        unsafe { AccessibleObjectFromWindow(hwnd, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut raw).unwrap() };
        let accessible = unsafe { IAccessible::from_raw(raw) };
        let send_key = |vk: u16| unsafe {
            SendMessageW(hwnd, WM_KEYDOWN, WPARAM(vk as usize), LPARAM(0));
            let mut msg = MSG::default();
            assert!(PeekMessageW(&mut msg, hwnd, accessibility::WM_ACCESS_ACTION,
                accessibility::WM_ACCESS_ACTION, PM_REMOVE).as_bool(), "keyboard action was not queued");
            DispatchMessageW(&msg);
        };
        let focused_name = || unsafe {
            let id = accessible.accFocus().unwrap();
            let role = i32::try_from(&accessible.get_accRole(&id).unwrap()).unwrap() as u32;
            assert_eq!(role, ROLE_SYSTEM_PUSHBUTTON);
            let state = i32::try_from(&accessible.get_accState(&id).unwrap()).unwrap() as u32;
            assert_ne!(state & STATE_SYSTEM_FOCUSED, 0);
            assert_ne!(state & STATE_SYSTEM_INVISIBLE.0, 0);
            accessible.get_accName(&id).unwrap().to_string()
        };
        let labels = strings(Lang::EnUs);
        assert!(unsafe { accessible.get_accName(&VARIANT::from(0)).unwrap() }.to_string().contains("Batten taskbar"));
        send_key(VK_RIGHT.0);
        assert_eq!(focused_name(), labels.start_tooltip);
        send_key(VK_RIGHT.0);
        assert_eq!(focused_name(), labels.search_tooltip);
        send_key(VK_LEFT.0);
        assert_eq!(focused_name(), labels.start_tooltip);
        send_key(VK_RETURN.0);
        // Stop at the normal runtime command boundary: invoking this control requests
        // Batten's Start flyout, without opening a foreground window or launching Windows Start.
        let commands = mgr.drain_commands();
        let expected = mgr.control_anchor_on_monitor(&mgr.bars[0].mon, BarControlKind::Start);
        assert!(matches!(&commands[..], [BarCommand::ToggleStart(p)] if (p.x - expected.x).abs() <= 1 && p.y == expected.y));
    }).join();
    unsafe {
        CloseDesktop(desktop).expect("close private desktop");
    }
    result.unwrap();
}

#[test]
fn pointer_target_accepts_release_on_magnified_upper_icon_half() {
    let bottom_slot = HitRect::new(124.0, 9.0, 72.0, 95.0);
    // Magnified upper half extends well above the resting bar top (64.0)
    assert!(app_slot_fallback_contains(126.0, 12.0, bottom_slot, 64.0, 48.0));
    // Slightly above the magnified top edge (within 4 DIP slack)
    assert!(app_slot_fallback_contains(160.0, 6.0, bottom_slot, 64.0, 48.0));
    assert!(!app_slot_fallback_contains(160.0, 2.0, bottom_slot, 64.0, 48.0));

    // Top-edge bar magnified lower half extends below resting bottom
    let top_slot = HitRect::new(124.0, 0.0, 72.0, 95.0);
    assert!(app_slot_fallback_contains(160.0, 90.0, top_slot, 0.0, 48.0));
    assert!(!app_slot_fallback_contains(210.0, 24.0, top_slot, 0.0, 48.0));
}
