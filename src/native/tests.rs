use super::*;


    #[test]
    fn invalidating_appbar_clears_explorer_and_position_tracking() {
        APPBAR_HWND.store(123, Ordering::SeqCst);
        APPBAR_EXPLORER_PID.store(456, Ordering::SeqCst);
        *APPBAR_LAST_SPEC.lock().unwrap() = Some((123, BarEdge::Bottom, RECT::default()));

        invalidate_appbar_registration();

        assert_eq!(APPBAR_HWND.load(Ordering::SeqCst), 0);
        assert_eq!(APPBAR_EXPLORER_PID.load(Ordering::SeqCst), 0);
        assert!(APPBAR_LAST_SPEC.lock().unwrap().is_none());
    }

    #[test]
    fn bounded_appbar_work_completes_or_times_out() {
        assert_eq!(run_bounded_appbar_op("batten-appbar-test", 500, || 42), Some(42));

        let (release, blocked) = std::sync::mpsc::channel();
        let result = run_bounded_appbar_op("batten-appbar-timeout-test", 25, move || {
            let _ = blocked.recv();
            42
        });
        assert_eq!(result, None);
        let _ = release.send(());
    }

    #[test]
    fn tray_callback_reentry_can_borrow_and_release_window_state() {
        let owner = Rc::new(RefCell::new(SelfTrayState {
            notify_hwnd: HWND::default(),
            taskbar_created_msg: 0,
            nid: NOTIFYICONDATAW::default(),
            registered: true,
            version_4: false,
            destroyed: false,
            last_right_button_up: None,
        }));
        let ptr = Rc::into_raw(Rc::clone(&owner));
        unsafe { Rc::increment_strong_count(ptr) };
        let callback = unsafe { Rc::from_raw(ptr) };
        drop(owner);

        let nid = { callback.borrow().nid };
        // Simulate WM_NCDESTROY releasing the window's Rc during the shell call.
        let window_state = unsafe { Rc::from_raw(ptr) };
        {
            let mut nested = window_state.try_borrow_mut().unwrap();
            nested.destroyed = true;
            nested.registered = false;
        }
        drop(window_state);

        assert!(callback.borrow().destroyed);
        assert!(!callback.borrow().registered);
        assert_eq!(Rc::strong_count(&callback), 1);
        let icon_id = nid.uID;
        assert_eq!(icon_id, 0);
    }

    #[test]
    fn self_tray_menu_point_sign_extends_each_coordinate() {
        for (x, y) in [(-1920, 144), (256, -1080), (-1920, -1080)] {
            let packed = WPARAM(x as u16 as usize | ((y as u16 as usize) << 16));
            let point = self_tray_menu_point_from_wparam(packed);

            assert_eq!((point.x, point.y), (x, y));
        }
    }

    #[test]
    fn self_tray_menu_opens_once_for_one_forwarded_right_click() {
        let now = Instant::now();
        for version in [0, 3, 4] {
            let mut last_right_button_up = None;
            let actions: Vec<_> = crate::taskbar::tray::tray_click_messages(WM_RBUTTONUP, version)
                .into_iter()
                .filter_map(|event| self_tray_action(event, now, &mut last_right_button_up))
                .collect();
            assert_eq!(actions, [WM_APP_SELF_TRAY_MENU]);
        }
        assert_eq!(self_tray_action(WM_LBUTTONUP, now, &mut None), Some(WM_APP_OPEN_SETTINGS));
    }

    #[test]
    fn self_tray_context_menu_opens_for_keyboard_callback() {
        let now = Instant::now();
        assert_eq!(self_tray_action(WM_CONTEXTMENU, now, &mut None), Some(WM_APP_SELF_TRAY_MENU));
        let mut last_right_button_up = Some(now);
        assert_eq!(
            self_tray_action(WM_CONTEXTMENU, now + Duration::from_millis(101), &mut last_right_button_up),
            Some(WM_APP_SELF_TRAY_MENU),
        );
    }

    const WIN_T: HotkeyBinding = HotkeyBinding {
        vk: VK_T.0, win: true, ctrl: false, alt: false, shift: false,
    };

    #[test]
    fn taskbar_shortcut_only_posts_win_t_during_takeover_and_preserves_direction() {
        let mut directions = Vec::new();
        for shift in [false, true] {
            let chord = HotkeyBinding { shift, ..WIN_T };
            assert!(route_taskbar_shortcut(chord, true, [None; 2], |backward| {
                directions.push(backward);
                true
            }));
            assert!(!route_taskbar_shortcut(chord, false, [None; 2], |_| panic!("preview intercepted Win+T")));
        }
        assert_eq!(directions, [false, true]);
        assert!(is_ordinary_typing_vk(VK_T.0, 0, 0));
        for chord in [
            HotkeyBinding { win: false, ..WIN_T },
            HotkeyBinding { ctrl: true, ..WIN_T },
            HotkeyBinding { alt: true, ..WIN_T },
            HotkeyBinding { ctrl: true, alt: true, ..WIN_T },
            HotkeyBinding { vk: VK_R.0, ..WIN_T },
        ] {
            assert!(!route_taskbar_shortcut(chord, true, [None; 2], |_| panic!("unrelated shortcut intercepted")));
        }
    }

    #[test]
    fn taskbar_shortcut_defers_to_exact_custom_bindings_in_either_slot() {
        for shift in [false, true] {
            let chord = HotkeyBinding { shift, ..WIN_T };
            for bindings in [[Some(chord), None], [None, Some(chord)]] {
                assert!(!route_taskbar_shortcut(chord, true, bindings, |_| panic!("custom action shadowed")));
                let other_direction = HotkeyBinding { shift: !shift, ..chord };
                assert!(route_taskbar_shortcut(other_direction, true, bindings, |back| back == !shift));
            }
        }
    }

    #[test]
    fn taskbar_shortcut_passes_to_windows_when_controller_message_fails() {
        let mut attempts = 0;
        let handled = route_taskbar_shortcut(WIN_T, true, [None; 2], |_| {
            attempts += 1;
            false
        });
        assert_eq!(attempts, 1);
        assert!(!handled);
    }

    #[test]
    fn preview_leaves_room_for_visible_and_auto_hidden_native_taskbars() {
        let bounds = RECT { left: -3840, top: 0, right: 0, bottom: 2160 };
        let work = RECT { bottom: 2064, ..bounds };
        let visible = RECT { top: 2064, ..bounds };
        assert_eq!(reserve_native_taskbar_space(bounds, work, visible), work);

        let auto_hidden = RECT { top: 2158, bottom: 2254, ..bounds };
        assert_eq!(reserve_native_taskbar_space(bounds, bounds, auto_hidden), work);

        let right_edge = RECT { left: -2, right: 94, ..bounds };
        assert_eq!(
            reserve_native_taskbar_space(bounds, bounds, right_edge),
            RECT { right: -96, ..bounds },
        );
    }

    #[test]
    fn encode_tray_tip_128_nul_terminates_long_and_unicode_tips() {
        let mut buf = [0xFFFFu16; 128];
        let long_cn = "Batten — 待机中（点击打开设置）".repeat(12);
        encode_tray_tip_128(&long_cn, &mut buf);
        assert_eq!(buf[127], 0);
        assert!(buf[..127].iter().any(|&c| c != 0));
    }

    #[test]
    fn excluded_fullscreen_windows_skip_screenshot_overlays() {
        assert!(is_excluded_fullscreen_window(Some("pixpin.exe"), "Qt672QWindowToolSaveBits", 0));
        assert!(is_excluded_fullscreen_window(Some("screenclippinghost.exe"), "ScreenClippingWindow", 0));
        assert!(is_excluded_fullscreen_window(None, "CustomOverlayWnd", WS_EX_TOOLWINDOW.0));
        assert!(is_excluded_fullscreen_window(Some("batten.exe"), "BattenOverlay", 0));
        assert!(!is_excluded_fullscreen_window(Some("batten.exe"), "FluentBarSettingsV3", 0));
        assert!(!is_excluded_fullscreen_window(Some("chrome.exe"), "Chrome_WidgetWin_1", 0));
        assert!(!is_excluded_fullscreen_window(None, "UnrealWindow", WS_EX_APPWINDOW.0));
    }

    #[test]
    fn shell_taskbar_summon_foreground_excludes_desktop_toolwindows_and_switchers() {
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "Progman", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "WorkerW", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "Xaml_WindowedPopupClass", 0));
        assert!(!is_shell_taskbar_summon_foreground(None, "#32768", WS_EX_TOOLWINDOW.0));
        assert!(!is_shell_taskbar_summon_foreground(Some("pixpin.exe"), "Qt672QWindowToolSaveBits", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("screenclippinghost.exe"), "ScreenClippingWindow", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("textinputhost.exe"), "Windows.UI.Core.CoreWindow", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "XamlExplorerHostIslandWindow", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "MultitaskingViewFrame", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "TaskSwitcherWnd", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("batten.exe"), "FluentBarSettingsV3", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("chrome.exe"), "Chrome_WidgetWin_1", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("code.exe"), "Chrome_WidgetWin_1", 0));

        assert!(is_shell_taskbar_summon_foreground(Some("explorer.exe"), "Shell_TrayWnd", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("explorer.exe"), "Shell_SecondaryTrayWnd", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("startmenuexperiencehost.exe"), "Windows.UI.Core.CoreWindow", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("searchhost.exe"), "Windows.UI.Core.CoreWindow", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("searchapp.exe"), "Windows.UI.Core.CoreWindow", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("shellexperiencehost.exe"), "Windows.UI.Core.CoreWindow", 0));
    }

    #[test]
    fn fullscreen_avoidance_exempts_maximized_windows_with_a_resize_frame() {
        assert!(is_maximized_framed_window(true, WS_CAPTION.0));
        assert!(is_maximized_framed_window(true, WS_THICKFRAME.0));
        assert!(!is_maximized_framed_window(true, WS_POPUP.0));
        assert!(!is_maximized_framed_window(
            true,
            WS_POPUP.0
                | windows::Win32::UI::WindowsAndMessaging::WS_BORDER.0
                | windows::Win32::UI::WindowsAndMessaging::WS_MAXIMIZEBOX.0
        ));
        assert!(!is_maximized_framed_window(false, WS_THICKFRAME.0));
    }

    #[test]
    fn maximized_framed_fullscreen_covering_reserved_work_area_is_detected() {
        let mon = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };
        let reserved_work = RECT { left: 0, top: 0, right: 3840, bottom: 2064 };
        let unreserved_work = mon;

        assert!(monitor_has_reserved_work_area(mon, reserved_work));
        assert!(!monitor_has_reserved_work_area(mon, unreserved_work));

        assert!(is_maximized_non_fullscreen_window(
            true,
            WS_CAPTION.0 | WS_THICKFRAME.0,
            reserved_work,
            mon,
            reserved_work,
        ));
        assert!(!is_maximized_non_fullscreen_window(
            true,
            WS_CAPTION.0 | WS_THICKFRAME.0,
            mon,
            mon,
            reserved_work,
        ));
        assert!(is_maximized_non_fullscreen_window(
            true,
            WS_CAPTION.0 | WS_THICKFRAME.0,
            mon,
            mon,
            unreserved_work,
        ));
        assert!(!is_maximized_non_fullscreen_window(
            true,
            WS_POPUP.0,
            mon,
            mon,
            unreserved_work,
        ));
        assert!(!is_maximized_non_fullscreen_window(
            false,
            WS_CAPTION.0 | WS_THICKFRAME.0,
            mon,
            mon,
            unreserved_work,
        ));
    }

    #[test]
    fn rect_covers_monitor_bounds_detects_borderless_fullscreen_and_excludes_small_popups() {
        let mon = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };
        let mon2 = RECT { left: -2160, top: -1676, right: 0, bottom: 2164 };
        assert!(rect_covers_monitor_bounds(mon, mon));
        assert!(rect_covers_monitor_bounds(
            RECT { left: 1, top: 1, right: 3838, bottom: 2158 },
            mon
        ));
        assert!(!rect_covers_monitor_bounds(
            RECT { left: 100, top: 100, right: 1200, bottom: 800 },
            mon
        ));
        assert!(!rect_covers_monitor_bounds(
            RECT { left: 3200, top: 1800, right: 3840, bottom: 2160 },
            mon
        ));
        // Multi-monitor spanning RDP fullscreen window covers both primary and portrait secondary
        let spanning_rdp = RECT { left: -2160, top: -1676, right: 3840, bottom: 2164 };
        assert!(rect_covers_monitor_bounds(spanning_rdp, mon));
        assert!(rect_covers_monitor_bounds(spanning_rdp, mon2));
        // 8px adjacent-monitor maximized border leak does not meaningfully intersect mon2
        let primary_max_leak = RECT { left: -8, top: -8, right: 3848, bottom: 2072 };
        assert!(!rect_intersects_monitor_meaningfully(primary_max_leak, mon2));
        assert!(rect_intersects_monitor_meaningfully(
            RECT { left: -1800, top: -800, right: -200, bottom: 1000 },
            mon2
        ));
    }

    #[test]
    fn appbar32_abi_and_screenshot_tool_match_work() {
        assert_eq!(std::mem::size_of::<AppBarData32>(), 40);
        assert_eq!(std::mem::size_of::<AppBarMessage32>(), 64);
        assert!(is_screenshot_tool_window(Some("pixpin.exe"), "Qt672QWindow"));
        assert!(is_screenshot_tool_window(None, "PixPinCaptureOverlay"));
        assert!(!is_screenshot_tool_window(Some("chrome.exe"), "Chrome_WidgetWin_1"));
    }

    #[test]
    fn fullscreen_z_scan_skips_floating_topmost_and_blocks_normal_windows() {
        // Normal or topmost fullscreen window triggers fullscreen avoidance
        assert_eq!(
            classify_fullscreen_z_scan_window(true, false, false, false),
            FullscreenZScanStep::FullscreenMatch
        );
        assert_eq!(
            classify_fullscreen_z_scan_window(true, false, true, false),
            FullscreenZScanStep::FullscreenMatch
        );
        // Unfocused floating topmost overlay (e.g. PiP / OSD) does not unmask fullscreen video behind it
        assert_eq!(
            classify_fullscreen_z_scan_window(false, false, true, false),
            FullscreenZScanStep::SkipFloatingTopmost
        );
        // Active topmost non-fullscreen popup or any normal window on the monitor blocks Z-scan
        assert_eq!(
            classify_fullscreen_z_scan_window(false, false, true, true),
            FullscreenZScanStep::BlockedByNonFullscreen
        );
        assert_eq!(
            classify_fullscreen_z_scan_window(false, false, false, false),
            FullscreenZScanStep::BlockedByNonFullscreen
        );
        assert_eq!(
            classify_fullscreen_z_scan_window(true, true, false, false),
            FullscreenZScanStep::BlockedByNonFullscreen
        );
    }

    #[test]
    fn takeover_error_and_reshow_guard_reset_work() {
        set_last_takeover_error(Some("sample_err".to_string()));
        assert_eq!(last_takeover_error().as_deref(), Some("sample_err"));
        set_last_takeover_error(None);
        assert_eq!(last_takeover_error(), None);

        {
            let mut g = RESHOW_GUARD.lock().unwrap();
            g.backoff_until = Some(Instant::now() + Duration::from_secs(10));
            g.stamps.push_back(Instant::now());
        }
        assert!(!reshow_guard_allow_hide());
        reset_reshow_guard();
        assert!(reshow_guard_allow_hide());
    }

    #[test]
    fn taskbar_guard_disarm_prevents_drop_restore() {
        let mut g = NativeTaskbarGuard::new();
        assert!(g.armed);
        g.disarm();
        assert!(!g.armed);
    }

    #[test]
    fn native_workarea_matches_bar_matrix() {
        assert!(native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            false,
            BarEdge::Bottom,
            48
        ));
        assert!(native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            false,
            BarEdge::Bottom,
            49
        ));
        assert!(!native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            false,
            BarEdge::Top,
            48
        ));
        assert!(!native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            false,
            BarEdge::Bottom,
            56
        ));
        assert!(!native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::FloatingDock,
            false,
            BarEdge::Bottom,
            48
        ));
        assert!(!native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            true,
            BarEdge::Bottom,
            48
        ));
        assert!(!native_workarea_matches_bar(
            None,
            BarStyle::Windows11,
            false,
            BarEdge::Bottom,
            48
        ));
    }

    #[test]
    fn parse_registry_command_line_and_expand_folder_args_handle_arke_and_generic_managers() {
        assert_eq!(
            parse_registry_command_line(r#""C:\Program Files\Arke\arke.exe" --home"#),
            Some((r"C:\Program Files\Arke\arke.exe".into(), Some("--home".into())))
        );
        assert_eq!(
            parse_registry_command_line(r#""C:\Program Files\Arke\arke.exe" "%1""#),
            Some((r"C:\Program Files\Arke\arke.exe".into(), Some("\"%1\"".into())))
        );
        assert_eq!(
            parse_registry_command_line(r"C:\Tools\MyManager.exe /open %V"),
            Some((r"C:\Tools\MyManager.exe".into(), Some("/open %V".into())))
        );
        assert_eq!(
            expand_folder_command_args(Some("\"%1\""), r"D:\Work\Docs"),
            "\"D:\\Work\\Docs\""
        );
        assert_eq!(
            expand_folder_command_args(Some("--open %V"), r"D:\Work\Docs"),
            "--open \"D:\\Work\\Docs\""
        );
        assert_eq!(
            expand_folder_command_args(Some("--tab %L"), r"D:\Work\Docs"),
            "--tab \"D:\\Work\\Docs\""
        );
        assert_eq!(
            expand_folder_command_args(None, r"D:\Work\Docs"),
            "\"D:\\Work\\Docs\""
        );
        assert!(is_file_explorer_shortcut_path(
            r"C:\Users\u\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\File Explorer.lnk"
        ));
        assert!(is_file_explorer_shortcut_path("Microsoft.Windows.Explorer"));
        assert!(!is_file_explorer_shortcut_path(r"C:\Tools\Everything.lnk"));
    }

    #[test]
    fn explorer_shell_dispatch_acquires_when_explorer_running() {
        if explorer_shell_pid() != 0 {
            unsafe {
                let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let _com_guard = ComStaGuard(com_hr.is_ok());
                assert!(
                    acquire_explorer_shell_dispatch_in_com().is_some(),
                    "IShellDispatch2 via Explorer desktop view should succeed when Explorer is running"
                );
            }
        }
    }

    #[test]
    fn hotkey_packing_and_ordinary_typing_vk_fast_path_work() {
        assert!(unpack_hotkey_binding(0).is_none());
        let b = HotkeyBinding {
            ctrl: true,
            alt: false,
            shift: true,
            win: false,
            vk: 0x4B,
        };
        assert_eq!(unpack_hotkey_binding(pack_hotkey_binding(Some(b))), Some(b));

        assert!(is_ordinary_typing_vk(0x42, 0x4B, 0)); // 'B' -> fast path
        assert!(is_ordinary_typing_vk(0x08, 0x4B, 0)); // Backspace -> fast path
        assert!(!is_ordinary_typing_vk(0x4B, 0x4B, 0)); // custom QS vk -> slow path
        assert!(!is_ordinary_typing_vk(VK_SHIFT.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_LSHIFT.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_CONTROL.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_LWIN.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_CAPITAL.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_SPACE.0, 0, 0));
    }

    #[test]
    fn protected_topmost_style_excludes_maximized_and_unfocused_framed_popup_apps() {
        const WS_EX_WINDOWEDGE_U32: u32 = 0x0000_0100;
        const WS_EX_NOACTIVATE_U32: u32 = 0x0800_0000;
        let ayu_max_style = 0x97CF_0000u32;
        let ayu_restored_style = 0x96CF_0000u32;
        let topmost_app_ex = WS_EX_TOPMOST.0 | WS_EX_WINDOWEDGE_U32;

        // Maximized framed Qt/AyuGram window is never protected, even if foreground/owned.
        assert!(!is_protected_topmost_window_style(
            ayu_max_style,
            topmost_app_ex,
            true,
            true,
        ));
        assert!(!is_protected_topmost_window_style(
            ayu_max_style,
            topmost_app_ex,
            true,
            false,
        ));

        // Unfocused non-maximized framed WS_POPUP app without WS_EX_APPWINDOW is not treated as a tray popup.
        assert!(!is_protected_topmost_window_style(
            ayu_restored_style,
            topmost_app_ex,
            false,
            false,
        ));

        // Focused non-maximized always-on-top app stays protected.
        assert!(is_protected_topmost_window_style(
            ayu_restored_style,
            topmost_app_ex,
            false,
            true,
        ));

        // Unframed floating WS_POPUP / toolwindow / noactivate popups remain protected.
        assert!(is_protected_topmost_window_style(
            WS_POPUP.0,
            WS_EX_TOPMOST.0,
            false,
            false,
        ));
        assert!(is_protected_topmost_window_style(
            WS_POPUP.0,
            WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0,
            false,
            false,
        ));
        assert!(is_protected_topmost_window_style(
            WS_POPUP.0,
            WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE_U32,
            false,
            false,
        ));

        // Maximized standard overlapped window is never protected.
        let overlapped_max = WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0 | WS_MAXIMIZE.0;
        assert!(!is_protected_topmost_window_style(
            overlapped_max,
            WS_EX_TOPMOST.0 | WS_EX_APPWINDOW.0,
            true,
            true,
        ));
    }

    #[test]
    fn should_attach_thread_input_skips_hung_or_same_or_zero_thread() {
        assert!(!should_attach_thread_input(100, 0, false));
        assert!(!should_attach_thread_input(100, 100, false));
        assert!(!should_attach_thread_input(100, 200, true));
        assert!(should_attach_thread_input(100, 200, false));
    }

    #[test]
    fn occupancy_classifier_and_remote_exe_detection() {
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let bar = RECT { left: 460, top: 1020, right: 1460, bottom: 1068 };

        let small_far = RECT { left: 100, top: 100, right: 800, bottom: 700 };
        assert_eq!(classify_window_occupancy(small_far, bar, mon, work, false), (false, false));

        let overlapping = RECT { left: 400, top: 200, right: 1200, bottom: 1040 };
        assert_eq!(classify_window_occupancy(overlapping, bar, mon, work, false), (false, true));

        let max_win = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!(classify_window_occupancy(max_win, bar, mon, work, true), (true, true));
        assert_eq!(classify_window_occupancy(max_win, bar, mon, work, false), (true, true));

        assert!(is_remote_control_exe("rustdesk.exe"));
        assert!(is_remote_control_exe("uuremote.exe"));
        assert!(is_remote_control_exe("todesk.exe"));
        assert!(!is_remote_control_exe("notepad.exe"));
    }
