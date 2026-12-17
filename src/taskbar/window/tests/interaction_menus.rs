use super::*;

#[test]
fn entry_matches_tray_icon_links_running_pids_pinned_apps_and_skips_generic_hosts() {
    let pinned_wechat = PinnedApp {
        id: "wechat".into(),
        name: "WeChat".into(),
        lnk_path: Default::default(),
        target_exe: r"C:\Program Files\Tencent\WeChat\WeChat.exe".into(),
        app_user_model_id: None,
    };
    let pinned_only_entry = TaskbarEntry {
        key: "wechat".into(),
        label: "WeChat".into(),
        icon_source: pinned_wechat.target_exe.clone(),
        icon_hwnd: 0,
        windows: Vec::new(),
        pinned: Some(pinned_wechat),
        any_active: false,
        any_flashing: false,
    };
    let mut tray_wechat = crate::test_support::tray_entry("100:1", "WeChat.exe");
    tray_wechat.stable_id = "wechat".into();
    tray_wechat.owner_pid = 4242;
    tray_wechat.tooltip = "WeChat".into();
    tray_wechat.exe_path = r"D:\Portable\WeChat\WeChat.exe".into();
    assert!(entry_matches_tray_icon(&pinned_only_entry, &tray_wechat));

    let running_entry = TaskbarEntry {
        key: "app".into(),
        label: "Custom".into(),
        icon_source: r"C:\App\worker.exe".into(),
        icon_hwnd: 200,
        windows: vec![LiveWindow {
            hwnd: 200,
            pid: 4242,
            process_image: r"C:\App\worker.exe".into(),
            process_creation_time: 1,
            title: "Worker".into(),
            exe_path: r"C:\App\worker.exe".into(),
            exe_name: "worker.exe".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: false,
            is_flashing: false,
        }],
        pinned: None,
        any_active: false,
        any_flashing: false,
    };
    tray_wechat.exe_name = "different.exe".into();
    tray_wechat.exe_path = r"C:\Other\different.exe".into();
    assert!(entry_matches_tray_icon(&running_entry, &tray_wechat));

    let explorer_entry = TaskbarEntry {
        key: "exp".into(),
        label: "Files".into(),
        icon_source: r"C:\Windows\explorer.exe".into(),
        icon_hwnd: 300,
        windows: vec![LiveWindow {
            hwnd: 300,
            pid: 9999,
            process_image: r"C:\Windows\explorer.exe".into(),
            process_creation_time: 2,
            title: "Files".into(),
            exe_path: r"C:\Windows\explorer.exe".into(),
            exe_name: "explorer.exe".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: false,
            is_flashing: false,
        }],
        pinned: None,
        any_active: false,
        any_flashing: false,
    };
    let mut generic_tray = tray_wechat;
    generic_tray.owner_pid = 8888;
    generic_tray.exe_name = "explorer.exe".into();
    generic_tray.exe_path = r"D:\Copy\explorer.exe".into();
    assert!(!entry_matches_tray_icon(&explorer_entry, &generic_tray));
}

#[test]
fn bar_click_activation_and_tray_hover_suppression_rules() {
    assert!(should_activate_bar_on_click(BarClickActivationRegion::TrayIcon, WM_LBUTTONDOWN));
    assert!(should_activate_bar_on_click(BarClickActivationRegion::AppSlot, WM_LBUTTONDOWN));
    assert!(should_activate_bar_on_click(BarClickActivationRegion::FlyoutButton, WM_LBUTTONDOWN));
    assert!(!should_activate_bar_on_click(BarClickActivationRegion::ImeControl, WM_LBUTTONDOWN));
    assert!(!should_activate_bar_on_click(BarClickActivationRegion::ShowDesktop, WM_LBUTTONDOWN));
    assert!(should_activate_bar_on_click(BarClickActivationRegion::Blank, WM_LBUTTONDOWN));
    // Left-clicking already-foreground AppSlot or TrayIcon returns MA_NOACTIVATE so collapse preserves target focus
    assert!(!should_activate_bar_for_click(BarClickActivationRegion::AppSlot, WM_LBUTTONDOWN, true));
    assert!(!should_activate_bar_for_click(BarClickActivationRegion::TrayIcon, WM_LBUTTONDOWN, true));
    assert!(should_activate_bar_for_click(BarClickActivationRegion::AppSlot, WM_LBUTTONDOWN, false));
    assert!(should_activate_bar_for_click(BarClickActivationRegion::TrayIcon, WM_LBUTTONDOWN, false));
    // Right-clicks acquire foreground lock so tray/app context menus can take focus
    assert!(should_activate_bar_on_click(BarClickActivationRegion::ImeControl, WM_RBUTTONDOWN));
    assert!(should_activate_bar_on_click(BarClickActivationRegion::Blank, WM_RBUTTONDOWN));
    assert!(should_activate_bar_for_click(BarClickActivationRegion::AppSlot, WM_RBUTTONDOWN, true));
    assert!(should_activate_bar_for_click(BarClickActivationRegion::TrayIcon, WM_RBUTTONDOWN, true));
    // Middle-clicking a pinned tray icon preserves foreground focus; app slots and fullscreen-summoned bars still activate
    assert!(!should_activate_bar_on_click(BarClickActivationRegion::TrayIcon, WM_MBUTTONDOWN));
    assert!(should_activate_bar_on_click(BarClickActivationRegion::AppSlot, WM_MBUTTONDOWN));
    assert!(should_activate_bar_for_click_ex(
        BarClickActivationRegion::TrayIcon,
        WM_MBUTTONDOWN,
        false,
        true,
    ));

    // Pressing/dragging suppresses hover; clicking suppresses same-icon hover until pointer leaves
    assert!(should_suppress_tray_hover(None, Some("a:1"), true));
    assert!(should_suppress_tray_hover(Some("a:1"), Some("a:1"), false));
    assert!(!should_suppress_tray_hover(Some("a:1"), Some("b:2"), false));
    assert!(!should_suppress_tray_hover(Some("a:1"), None, false));
    assert!(!should_suppress_tray_hover(None, Some("a:1"), false));
}

#[test]
fn ime_mode_click_hover_and_refresh_schedule() {
    assert_eq!(
        hovered_control_after_ime_mode_click(true, true),
        Some(BarControlKind::ImeMode)
    );
    assert_eq!(hovered_control_after_ime_mode_click(false, true), None);
    assert_eq!(hovered_control_after_ime_mode_click(true, false), None);
    assert_eq!(hovered_control_after_ime_mode_click(false, false), None);
    assert_eq!(next_ime_refresh_delay_ms(0), Some(50));
    assert_eq!(next_ime_refresh_delay_ms(1), Some(140));
    assert_eq!(next_ime_refresh_delay_ms(2), Some(320));
    assert_eq!(next_ime_refresh_delay_ms(3), None);
}

#[test]
fn taskbar_blank_context_menu_puts_task_manager_top_and_removes_win_settings() {
    let s = crate::i18n::strings(Lang::ZhCn);
    let items = TaskbarManager::build_taskbar_blank_menu_items(s);
    assert_eq!(items.len(), 5);
    assert!(matches!(
        &items[0],
        ContextMenuEntry::Item {
            label,
            action: ContextMenuAction::OpenCmd("taskmgr.exe"),
            ..
        } if label == s.ctx_task_manager
    ));
    assert!(matches!(items[1], ContextMenuEntry::Separator));
    assert!(matches!(
        &items[2],
        ContextMenuEntry::Item {
            label,
            action: ContextMenuAction::OpenFluentSettings(SettingsTab::Material),
            ..
        } if label == s.ctx_settings
    ));
    assert!(matches!(
        &items[3],
        ContextMenuEntry::Item {
            label,
            action: ContextMenuAction::RestartApp,
            ..
        } if label == s.ctx_restart_batten
    ));
    assert!(matches!(
        &items[4],
        ContextMenuEntry::Item {
            label,
            danger: true,
            action: ContextMenuAction::RestoreNativeAndExit,
            ..
        } if label == s.ctx_restore_native
    ));
    assert!(!items.iter().any(|it| matches!(
        it,
        ContextMenuEntry::Item {
            action: ContextMenuAction::OpenUri("ms-settings:taskbar") | ContextMenuAction::RescanTrayIcons,
            ..
        }
    )));
}

#[test]
fn tray_overflow_context_menu_exposes_rescan_and_tray_settings() {
    let s = crate::i18n::strings(crate::i18n::Lang::ZhCn);
    let items = TaskbarManager::build_tray_overflow_menu_items(s);
    assert_eq!(items.len(), 2);
    assert!(matches!(
        &items[0],
        ContextMenuEntry::Item {
            label,
            action: ContextMenuAction::RescanTrayIcons,
            ..
        } if label == s.ctx_rescan_tray
    ));
    assert!(matches!(
        &items[1],
        ContextMenuEntry::Item {
            label,
            action: ContextMenuAction::OpenFluentSettings(SettingsTab::Tray),
            ..
        } if label == s.ctx_tray_settings
    ));
}

#[test]
fn app_context_menu_uses_circle_slash_for_end_task_and_close_cross_for_close() {
    let entry = TaskbarEntry {
        key: "chrome.exe".to_string(),
        label: "Google Chrome".to_string(),
        pinned: None,
        windows: vec![crate::taskbar::LiveWindow {
            hwnd: 1234,
            pid: 42,
            process_image: r"c:\program files\google\chrome\application\chrome.exe".to_string(),
            process_creation_time: 1,
            title: "New Tab".to_string(),
            exe_path: r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
            exe_name: "Google Chrome".to_string(),
            app_user_model_id: Some("Chrome".to_string()),
            monitor_handle: 1,
            is_active: true,
            is_flashing: false,
        }],
        icon_source: r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
        icon_hwnd: 1234,
        any_active: true,
        any_flashing: false,
    };
    let jump_sections = vec![crate::taskbar::jumplist::JumpListSection {
        title: "任务".to_string(),
        items: vec![
            crate::taskbar::jumplist::JumpListItem {
                title: "打开新的窗口(N)".to_string(),
                icon_path: entry.icon_source.clone(),
                icon_index: 0,
                fallback_icon_path: entry.icon_source.clone(),
                launch: crate::taskbar::jumplist::JumpListLaunch {
                    program: entry.icon_source.clone(),
                    args: String::new(),
                    working_dir: String::new(),
                    target: entry.icon_source.clone(),
                    is_folder: false,
                    aumid: None,
                },
            },
            crate::taskbar::jumplist::JumpListItem {
                title: "打开新的无痕式窗口(I)".to_string(),
                icon_path: entry.icon_source.clone(),
                icon_index: 7,
                fallback_icon_path: entry.icon_source.clone(),
                launch: crate::taskbar::jumplist::JumpListLaunch {
                    program: entry.icon_source.clone(),
                    args: "--incognito".to_string(),
                    working_dir: String::new(),
                    target: entry.icon_source.clone(),
                    is_folder: false,
                    aumid: None,
                },
            },
        ],
    }];
    let req = TaskbarManager::build_app_context_menu_from_sections(
        &entry,
        jump_sections,
        POINT { x: 100, y: 100 },
        false,
        Lang::ZhCn,
        false,
    );
    assert!(matches!(&req.items[0], ContextMenuEntry::Header(h) if h == "任务"));
    assert!(matches!(
        &req.items[2],
        ContextMenuEntry::Item {
            label,
            icon: MenuIcon::ResourceIcon { icon_index: 7, .. },
            action: ContextMenuAction::LaunchJumpListItem(launch),
            ..
        } if label == "打开新的无痕式窗口(I)" && launch.args == "--incognito"
    ));
    assert!(matches!(req.items[3], ContextMenuEntry::Separator));
    assert!(req.items.iter().any(|it| matches!(
        it,
        ContextMenuEntry::Item {
            action: ContextMenuAction::RunAsAdmin(_),
            ..
        }
    )));
    assert!(req.items.iter().any(|it| matches!(
        it,
        ContextMenuEntry::Item {
            action: ContextMenuAction::OpenSubmenu(_),
            ..
        }
    )));
    let end_idx = req
        .items
        .iter()
        .position(|it| {
            matches!(
                it,
                ContextMenuEntry::Item {
                    icon: MenuIcon::Glyph("\u{E25B}"),
                    danger: true,
                    action: ContextMenuAction::EndAppTask(_),
                    ..
                }
            )
        })
        .expect("EndAppTask item");
    assert!(matches!(
        &req.items[end_idx + 1],
        ContextMenuEntry::Item {
            icon: MenuIcon::Glyph("\u{F78A}"),
            action: ContextMenuAction::CloseAppWindows(_),
            ..
        }
    ));
}

#[test]
fn magnified_app_menu_y_clears_zoomed_icon_extent() {
    let base_bottom = compute_magnified_app_menu_y(1032, 48, BarEdge::Bottom, 28.0, 1.0, 1.0);
    assert_eq!(base_bottom, 1024);
    let zoomed_bottom = compute_magnified_app_menu_y(1032, 48, BarEdge::Bottom, 28.0, 1.65, 1.0);
    assert!(zoomed_bottom < base_bottom, "bottom-bar menu must move higher to avoid overlapping zoomed icon");

    let base_top = compute_magnified_app_menu_y(0, 48, BarEdge::Top, 28.0, 1.0, 1.0);
    assert_eq!(base_top, 56);
    let zoomed_top = compute_magnified_app_menu_y(0, 48, BarEdge::Top, 28.0, 1.65, 1.0);
    assert!(zoomed_top > base_top, "top-bar menu must move lower to avoid overlapping zoomed icon");
}

#[test]
fn context_menu_zoom_lock_suppresses_hover_bounce() {
    assert!(should_allow_hover_bounce(false, false, false, false));
    assert!(!should_allow_hover_bounce(false, false, true, false));
    assert!(!should_allow_hover_bounce(false, false, false, true));
    assert!(!should_allow_hover_bounce(false, false, true, true));
    assert!(!should_allow_hover_bounce(true, false, false, false));
    assert!(!should_allow_hover_bounce(false, true, false, false));
}

#[test]
fn stabilize_live_window_order_keeps_creation_order_and_seeds_mru_from_zorder() {
    let mut order_seq = HashMap::new();
    let mut next_order = 0u64;
    let mut mru_seq = HashMap::new();
    let mut next_mru = 0u64;

    let mut initial = vec![
        test_live_window(20),
        test_live_window(10),
        test_live_window(30),
    ];
    stabilize_live_window_order(
        &mut initial,
        &mut order_seq,
        &mut next_order,
        &mut mru_seq,
        &mut next_mru,
    );
    let hwnds: Vec<isize> = initial.iter().map(|w| w.hwnd).collect();
    assert_eq!(hwnds, vec![20, 10, 30]);
    assert!(mru_seq[&20] > mru_seq[&10] && mru_seq[&10] > mru_seq[&30]);

    // Focus flips Z-order to [30, 10, 20], plus new window 40 appended; 10 closed next pass.
    let mut reordered = vec![
        test_live_window(30),
        test_live_window(10),
        test_live_window(40),
        test_live_window(20),
    ];
    stabilize_live_window_order(
        &mut reordered,
        &mut order_seq,
        &mut next_order,
        &mut mru_seq,
        &mut next_mru,
    );
    let hwnds2: Vec<isize> = reordered.iter().map(|w| w.hwnd).collect();
    assert_eq!(hwnds2, vec![20, 10, 30, 40]);

    let mut after_close = vec![
        test_live_window(30),
        test_live_window(40),
        test_live_window(20),
    ];
    stabilize_live_window_order(
        &mut after_close,
        &mut order_seq,
        &mut next_order,
        &mut mru_seq,
        &mut next_mru,
    );
    let hwnds3: Vec<isize> = after_close.iter().map(|w| w.hwnd).collect();
    assert_eq!(hwnds3, vec![20, 30, 40]);
    assert!(!order_seq.contains_key(&10));
    assert!(!mru_seq.contains_key(&10));
}

#[test]
fn app_slot_click_single_window_modes() {
    assert_eq!(decide_app_slot_click_target(&[]), AppSlotClickPlan::Launch);
    assert_eq!(
        decide_app_slot_click_target(&[test_probe(10, false, true, true, 1)]),
        AppSlotClickPlan::Minimize(10)
    );
    assert_eq!(
        decide_app_slot_click_target(&[test_probe(10, false, false, false, 1)]),
        AppSlotClickPlan::Activate(10)
    );
    assert_eq!(
        decide_app_slot_click_target(&[test_probe(10, true, false, false, 1)]),
        AppSlotClickPlan::Activate(10)
    );
}

#[test]
fn app_slot_click_smart_toggle_rules() {
    for (probes, allow_thumbs, expected) in [
        // 1) App not foreground with 2 visible windows -> activates MRU window.
        (vec![test_probe(10, false, false, false, 5), test_probe(20, false, false, false, 9)], true, AppSlotClickPlan::Activate(20)),
        // 2) App not foreground with 1 visible + 1 higher-MRU iconic -> prefers visible window.
        (vec![test_probe(10, true, false, false, 9), test_probe(20, false, false, false, 2)], true, AppSlotClickPlan::Activate(20)),
        // 3) All iconic -> activates highest-MRU iconic window.
        (vec![test_probe(10, true, false, false, 3), test_probe(20, true, false, false, 8)], true, AppSlotClickPlan::Activate(20)),
        // 4) Foreground -> opens thumbnails immediately.
        (vec![test_probe(10, false, true, true, 9), test_probe(20, true, false, false, 2)], true, AppSlotClickPlan::ToggleThumbnails),
        // 5) SmartToggle in AppOverflow (allow_thumbnails = false) falls back to cycling.
        (vec![test_probe(10, false, true, true, 9), test_probe(20, true, false, false, 2)], false, AppSlotClickPlan::Activate(20)),
    ] {
        assert_eq!(
            decide_app_slot_click_target_ex(&probes, MultiWindowClickAction::SmartToggle, false, allow_thumbs, None),
            expected
        );
    }
}

#[test]
fn app_slot_click_show_thumbnails_and_ctrl_cycle() {
    let all_iconic = [test_probe(10, true, false, false, 9), test_probe(20, true, false, false, 2)];
    assert_eq!(
        decide_app_slot_click_target_ex(&all_iconic, MultiWindowClickAction::ShowThumbnails, false, true, None),
        AppSlotClickPlan::ToggleThumbnails
    );
    assert_eq!(
        decide_app_slot_click_target_ex(&all_iconic, MultiWindowClickAction::ShowThumbnails, false, false, None),
        AppSlotClickPlan::Activate(10)
    );

    // Ctrl+Click in all modes cycles without opening thumbnails or minimizing all.
    for mode in [
        MultiWindowClickAction::SmartToggle,
        MultiWindowClickAction::ShowThumbnails,
        MultiWindowClickAction::CycleWindows,
    ] {
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[test_probe(10, false, false, false, 2), test_probe(20, false, true, true, 9), test_probe(30, false, false, false, 5)],
                mode,
                true,
                true,
                Some(&[10, 20, 30]),
            ),
            AppSlotClickPlan::Activate(30)
        );
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[test_probe(10, false, false, false, 2), test_probe(20, false, false, false, 9)],
                mode,
                true,
                true,
                None,
            ),
            AppSlotClickPlan::Activate(20)
        );
    }
}

#[test]
fn app_slot_click_cycle_windows_sequence() {
    // Does NOT jump when is_fg == false even if stale is_active == true.
    assert_eq!(
        decide_app_slot_click_target_ex(
            &[test_probe(10, false, false, true, 9), test_probe(20, false, false, false, 5), test_probe(30, false, false, false, 2)],
            MultiWindowClickAction::CycleWindows,
            false,
            true,
            None,
        ),
        AppSlotClickPlan::Activate(10)
    );
    assert_eq!(
        decide_app_slot_click_target_ex(
            &[test_probe(10, false, true, true, 9), test_probe(20, false, false, false, 5), test_probe(30, false, false, false, 2)],
            MultiWindowClickAction::CycleWindows,
            false,
            true,
            Some(&[10]),
        ),
        AppSlotClickPlan::Activate(20)
    );
    assert_eq!(
        decide_app_slot_click_target_ex(
            &[test_probe(10, false, false, false, 5), test_probe(20, false, true, true, 9), test_probe(30, false, false, false, 2)],
            MultiWindowClickAction::CycleWindows,
            false,
            true,
            Some(&[10, 20]),
        ),
        AppSlotClickPlan::Activate(30)
    );
    assert_eq!(
        decide_app_slot_click_target_ex(
            &[test_probe(10, false, false, false, 5), test_probe(20, false, false, false, 2), test_probe(30, false, true, true, 9)],
            MultiWindowClickAction::CycleWindows,
            false,
            true,
            Some(&[10, 20, 30]),
        ),
        AppSlotClickPlan::MinimizeAll(vec![10, 20, 30])
    );
    // Mixed visible + iconic: reaches iconic B before MinimizeAll.
    assert_eq!(
        decide_app_slot_click_target_ex(
            &[test_probe(10, false, true, true, 9), test_probe(20, true, false, false, 2)],
            MultiWindowClickAction::CycleWindows,
            false,
            true,
            None,
        ),
        AppSlotClickPlan::Activate(20)
    );
}

#[test]
fn should_synthesize_click_after_lost_capture_only_for_stationary_app_press() {
    let p0 = POINT { x: 200, y: 1050 };
    let p_near = POINT { x: 204, y: 1052 };
    let p_far = POINT { x: 240, y: 1050 };
    assert!(should_synthesize_click_after_lost_capture(true, Some(p0), Some(p_near), 1.0));
    assert!(!should_synthesize_click_after_lost_capture(true, Some(p0), Some(p_far), 1.0));
    assert!(!should_synthesize_click_after_lost_capture(false, Some(p0), Some(p_near), 1.0));
    assert!(!should_synthesize_click_after_lost_capture(true, None, Some(p_near), 1.0));
}

#[test]
fn bar_control_tooltip_hides_when_flyout_or_tray_overflow_is_open() {
    assert!(should_draw_bar_control_tooltip(
        false,
        false,
        false,
        false,
        Some(BarControlKind::TrayOverflow)
    ));
    assert!(!should_draw_bar_control_tooltip(
        false,
        false,
        false,
        true,
        Some(BarControlKind::TrayOverflow)
    ));
    assert!(!should_draw_bar_control_tooltip(
        false,
        false,
        true,
        false,
        Some(BarControlKind::TrayOverflow)
    ));
    assert!(!should_draw_bar_control_tooltip(
        false,
        false,
        true,
        false,
        Some(BarControlKind::Clock)
    ));
    assert!(!should_draw_bar_control_tooltip(
        true,
        false,
        false,
        false,
        Some(BarControlKind::Start)
    ));
    assert!(!should_draw_bar_control_tooltip(
        false,
        false,
        false,
        false,
        None
    ));
}

#[test]
fn outside_corridor_thumb_dwell_does_not_reset_on_same_slot_jitter() {
    let t0 = Instant::now();
    let (d1, changed1) = update_outside_corridor_thumb_dwell(None, 0, Some(3), t0);
    assert!(changed1);
    let t1 = t0 + Duration::from_millis(30);
    let (d2, changed2) = update_outside_corridor_thumb_dwell(d1, 0, Some(3), t1);
    assert!(!changed2, "same-slot jitter must not reset dwell");
    assert_eq!(d2.unwrap().2, t0);
    // Switching to a different slot resets `since`
    let (d3, changed3) = update_outside_corridor_thumb_dwell(d2, 0, Some(4), t1);
    assert!(changed3);
    assert_eq!(d3.unwrap().1, 4);
    assert_eq!(d3.unwrap().2, t1);
}

#[test]
fn interact_timer_relaxes_when_idle_and_speeds_up_on_interaction() {
    assert_eq!(compute_interact_timer_ms(false, false, false, false, false), 0);
    assert_eq!(
        compute_interact_timer_ms(true, false, false, false, false),
        50
    );
    assert_eq!(
        compute_interact_timer_ms(false, true, false, false, false),
        50
    );
    assert_eq!(
        compute_interact_timer_ms(false, false, true, false, false),
        50
    );
    assert_eq!(
        compute_interact_timer_ms(false, false, false, true, false),
        50
    );
    assert_eq!(
        compute_interact_timer_ms(false, false, false, false, true),
        50
    );
}

#[test]
fn volume_wheel_respects_scroll_toggle_and_capsule_visibility() {
    let cap = HitRect::new(1600.0, 4.0, 96.0, 40.0);
    let hidden_cap = HitRect::new(0.0, 0.0, 0.0, 0.0);

    assert!(!should_handle_volume_wheel(false, cap, 1620.0));
    assert!(!should_handle_volume_wheel(true, hidden_cap, 1620.0));
    assert!(!should_handle_volume_wheel(true, cap, 1580.0));
    assert!(should_handle_volume_wheel(true, cap, 1584.0));
    assert!(should_handle_volume_wheel(true, cap, 1650.0));
}

#[test]
fn vertical_aim_corridor_protects_diagonal_sweep_to_second_card_and_rejects_horizontal_scrub() {
    // Bottom taskbar: source icon at x=500, y=1040; 2-card thumbnail spans x=380..820, bottom=1008.
    let anchor_bot = POINT { x: 500, y: 1040 };
    let thumb_bot = RECT { left: 380, top: 850, right: 820, bottom: 1008 };
    // Moving diagonally toward the second card (rightward & slightly up across neighbor icon)
    assert!(point_in_vertical_aim_corridor(
        POINT { x: 560, y: 1028 },
        anchor_bot,
        thumb_bot,
        true,
        14,
    ));
    // Just crossing the bottom edge near the right card
    assert!(point_in_vertical_aim_corridor(
        POINT { x: 760, y: 1007 },
        anchor_bot,
        thumb_bot,
        true,
        14,
    ));
    // Pure horizontal move (y == anchor.y) or moving away (y > anchor.y) must NOT trigger corridor debounce
    assert!(!point_in_vertical_aim_corridor(
        POINT { x: 560, y: 1040 },
        anchor_bot,
        thumb_bot,
        true,
        14,
    ));
    assert!(!point_in_vertical_aim_corridor(
        POINT { x: 560, y: 1042 },
        anchor_bot,
        thumb_bot,
        true,
        14,
    ));
    // Scrubbing far horizontally along the bottom edge (outside corridor)
    assert!(!point_in_vertical_aim_corridor(
        POINT { x: 860, y: 1038 },
        anchor_bot,
        thumb_bot,
        true,
        14,
    ));

    // Top taskbar: mirror vertically
    let anchor_top = POINT { x: 500, y: 24 };
    let thumb_top = RECT { left: 380, top: 56, right: 820, bottom: 214 };
    assert!(point_in_vertical_aim_corridor(
        POINT { x: 565, y: 38 },
        anchor_top,
        thumb_top,
        false,
        14,
    ));
    assert!(!point_in_vertical_aim_corridor(
        POINT { x: 565, y: 24 },
        anchor_top,
        thumb_top,
        false,
        14,
    ));
    assert!(!point_in_vertical_aim_corridor(
        POINT { x: 565, y: 22 },
        anchor_top,
        thumb_top,
        false,
        14,
    ));
    assert!(!point_in_vertical_aim_corridor(
        POINT { x: 860, y: 26 },
        anchor_top,
        thumb_top,
        false,
        14,
    ));
}

#[test]
fn tray_menus_and_transient_popups_do_not_switch_ime_foreground() {
    assert!(should_ignore_foreground_for_ime(true, 200, 320, 0, 0, "#32768", false));
    assert!(should_ignore_foreground_for_ime(
        true,
        280,
        420,
        0,
        0,
        "BorderlessTrayPopup",
        true
    ));
    assert!(should_ignore_foreground_for_ime(
        true,
        260,
        180,
        0,
        WS_EX_TOOLWINDOW.0,
        "ToolPopup",
        false
    ));
    assert!(!should_ignore_foreground_for_ime(
        true,
        1280,
        800,
        WS_CAPTION.0,
        WS_EX_APPWINDOW.0,
        "CabinetWClass",
        true
    ));
    assert!(!should_ignore_foreground_for_ime(
        true,
        1280,
        800,
        WS_CAPTION.0,
        WS_EX_APPWINDOW.0,
        "TscShellContainerClass",
        false
    ));
}

#[test]
fn jumplist_launch_exe_stem_extracts_app_and_skips_generic_hosts_and_docs() {
    let chrome_incognito = crate::taskbar::jumplist::JumpListLaunch {
        program: r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
        args: "--incognito".into(),
        working_dir: String::new(),
        target: String::new(),
        is_folder: false,
        aumid: None,
    };
    assert_eq!(jumplist_launch_exe_stem(&chrome_incognito).as_deref(), Some("chrome"));

    let doc_target = crate::taskbar::jumplist::JumpListLaunch {
        program: String::new(),
        args: String::new(),
        working_dir: String::new(),
        target: r"C:\Users\demo\Documents\notes.txt".into(),
        is_folder: false,
        aumid: None,
    };
    assert_eq!(jumplist_launch_exe_stem(&doc_target), None);

    let generic_host = crate::taskbar::jumplist::JumpListLaunch {
        program: r"C:\Windows\explorer.exe".into(),
        args: "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}".into(),
        working_dir: String::new(),
        target: String::new(),
        is_folder: false,
        aumid: None,
    };
    assert_eq!(jumplist_launch_exe_stem(&generic_host), None);
}

#[test]
fn pending_launch_matches_within_grace_and_keeps_unrelated_foreground_intact() {
    let now = Instant::now();
    let mut pending = Some(PendingLaunchTarget {
        entry_key: Some("chrome.exe::profile::default".into()),
        exe_stem: Some("chrome".into()),
        expires_at: now + USER_LAUNCH_FLASH_GRACE,
        promoted_hwnd: None,
    });

    // Unrelated app regaining focus when the context menu hides must NOT clear the guard.
    update_pending_launch_on_foreground(
        &mut pending,
        now + Duration::from_millis(50),
        Some("antigravity.exe"),
        r"C:\Users\demo\AppData\Local\Programs\Antigravity\Antigravity.exe",
    );
    assert!(pending.is_some());

    // Pending flash from another app is NOT suppressed.
    assert!(!pending_launch_matches(
        pending.as_ref().unwrap(),
        now + Duration::from_millis(120),
        Some("wechat.exe"),
        r"C:\Program Files\Tencent\WeChat\WeChat.exe",
    ));

    // Chrome's HSHELL_FLASH within the grace window IS matched (by exe stem or entry key).
    assert!(pending_launch_matches(
        pending.as_ref().unwrap(),
        now + Duration::from_millis(150),
        None,
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ));
    assert!(pending_launch_matches(
        pending.as_ref().unwrap(),
        now + Duration::from_millis(150),
        Some("chrome.exe::profile::default"),
        "",
    ));

    // Expired guard no longer matches.
    assert!(!pending_launch_matches(
        pending.as_ref().unwrap(),
        now + USER_LAUNCH_FLASH_GRACE,
        Some("chrome.exe::profile::default"),
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ));

    // Once Chrome itself reaches foreground, the guard clears.
    update_pending_launch_on_foreground(
        &mut pending,
        now + Duration::from_millis(200),
        None,
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    );
    assert!(pending.is_none());
}

#[test]
fn control_plate_resolution_prefers_active_for_locked_right_click_controls() {
    assert_eq!(resolve_control_plate_active(true, false), Some(true));
    assert_eq!(resolve_control_plate_active(true, true), Some(true));
    assert_eq!(resolve_control_plate_active(false, true), Some(false));
    assert_eq!(resolve_control_plate_active(false, false), None);
}

#[test]
fn ime_ctx_lock_persists_during_native_modal_and_expires_after_close() {
    let bar_a = HWND(101 as *mut _);
    let bar_b = HWND(202 as *mut _);
    let modal = Some((bar_a, BarControlKind::ImeMode));

    // While native modal menu is open on bar_a, syncing flyouts (!ctx) preserves bar_a's IME lock
    // and clears any non-modal bar.
    assert_eq!(
        next_ctx_locked_control_without_popup(modal, bar_a),
        Some(BarControlKind::ImeMode)
    );
    assert_eq!(
        next_ctx_locked_control_without_popup(modal, bar_b),
        None
    );

    let start = Instant::now();
    let after_500ms = start + Duration::from_millis(500);
    // Active native modal or open modern ctx never expires even after > 300ms.
    assert!(!should_expire_ctx_lock(false, true, false, true, Some(start), after_500ms));
    assert!(!should_expire_ctx_lock(true, false, false, true, Some(start), after_500ms));
    // Once both close without cleanup, lock expires after 300ms.
    assert!(!should_expire_ctx_lock(false, false, false, true, Some(after_500ms), after_500ms));
    assert!(should_expire_ctx_lock(false, false, false, true, Some(start), after_500ms));
}

#[test]
fn releasing_ctx_slot_lock_clears_both_cursor_and_slot_key_without_short_circuit() {
    let mut cursor_x = Some(120.0);
    let mut slot_key = Some("chrome.exe".to_string());
    assert!(release_ctx_slot_lock(&mut cursor_x, &mut slot_key));
    assert!(cursor_x.is_none());
    assert!(slot_key.is_none());

    let mut cursor_x = None;
    let mut slot_key = Some("chrome.exe".to_string());
    assert!(release_ctx_slot_lock(&mut cursor_x, &mut slot_key));
    assert!(cursor_x.is_none());
    assert!(slot_key.is_none());

    let mut cursor_x = Some(120.0);
    let mut slot_key = None;
    assert!(release_ctx_slot_lock(&mut cursor_x, &mut slot_key));
    assert!(cursor_x.is_none());
    assert!(slot_key.is_none());

    let mut cursor_x = None;
    let mut slot_key = None;
    assert!(!release_ctx_slot_lock(&mut cursor_x, &mut slot_key));
}

#[test]
fn bar_control_anim_state_interpolates_when_enabled_and_snaps_when_disabled() {
    let targets = compute_bar_control_anim_targets(
        true,
        false,
        false,
        OpenFlyoutFlags::default(),
        Some(BarControlKind::TrayOverflow),
        None,
        None,
    );

    let mut anim = BarControlAnimState::default();
    assert!(!anim.is_settled_at(&targets));
    anim.sync_targets(&targets, true);
    assert!(anim.step(0.016));
    assert!(anim.tray_chevron_open.value > 0.0 && anim.tray_chevron_open.value < 1.2);
    for _ in 0..120 {
        anim.step(0.016);
    }
    assert!(anim.is_settled_at(&targets));

    // Disabled animations snap immediately without intermediate stepping
    let mut instant = BarControlAnimState::default();
    assert!(instant.sync_targets(&targets, false));
    assert!(instant.is_settled_at(&targets));
    assert!((instant.tray_chevron_open.value - 1.0).abs() < 1e-5);
}

