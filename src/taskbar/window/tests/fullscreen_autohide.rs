use super::*;

#[test]
fn fullscreen_summoned_bar_activates_on_clicks_and_uses_time_gated_hide_confirmation() {
    assert!(should_activate_bar_for_click_ex(
        BarClickActivationRegion::Blank,
        WM_LBUTTONDOWN,
        false,
        false,
    ));
    assert!(should_activate_bar_for_click_ex(
        BarClickActivationRegion::Blank,
        WM_LBUTTONDOWN,
        false,
        true,
    ));
    assert!(!should_activate_bar_for_click_ex(
        BarClickActivationRegion::ImeControl,
        WM_LBUTTONDOWN,
        false,
        false,
    ));
    assert!(should_activate_bar_for_click_ex(
        BarClickActivationRegion::ImeControl,
        WM_LBUTTONDOWN,
        false,
        true,
    ));
    assert!(!should_activate_bar_for_click_ex(
        BarClickActivationRegion::ShowDesktop,
        WM_LBUTTONDOWN,
        false,
        true,
    ));

    let delay = Duration::from_millis(120);
    // Reject < 120ms elapsed (immune to immediate WM_APP_FG_CHANGED + HSHELL_WINDOWACTIVATED pairs)
    assert!(!should_confirm_fullscreen_hide(
        false,
        true,
        false,
        false,
        Some(Duration::from_millis(1)),
        delay,
    ));
    assert!(!should_confirm_fullscreen_hide(
        false,
        true,
        true,
        false,
        Some(Duration::from_millis(250)),
        delay,
    ));
    assert!(!should_confirm_fullscreen_hide(
        false,
        true,
        false,
        true,
        Some(Duration::from_millis(250)),
        delay,
    ));
    assert!(should_confirm_fullscreen_hide(
        false,
        true,
        false,
        false,
        Some(Duration::from_millis(120)),
        delay,
    ));
    assert!(should_confirm_fullscreen_hide(
        true,
        true,
        false,
        false,
        None,
        delay,
    ));
    // Already-hidden fullscreen bar stays hidden even when another monitor triggers transition grace
    assert!(should_confirm_fullscreen_hide(
        true,
        true,
        true,
        false,
        None,
        delay,
    ));
    assert!(!should_confirm_fullscreen_hide(
        true,
        false,
        false,
        false,
        None,
        delay,
    ));
    // Shell hotkey on secondary monitor must not wake primary monitor's fullscreen bar
    assert!(!should_wake_bar_for_shell_hotkey(false, true, true, true));
    assert!(should_wake_bar_for_shell_hotkey(true, true, false, false));

    // Immediate fullscreen confirmation (0ms) for explicit foreground transitions,
    // Remote Desktop fullscreen windows, and HSHELL_RUDEAPPACTIVATED.
    assert_eq!(fullscreen_confirm_delay_for_bar(true, true, false, false), Duration::ZERO);
    assert_eq!(fullscreen_confirm_delay_for_bar(false, true, true, false), Duration::ZERO);
    assert_eq!(fullscreen_confirm_delay_for_bar(false, true, false, true), Duration::ZERO);
    // Incidental non-foreground Z-scan matches and ordinary foreground changes keep 120ms settle.
    assert_eq!(
        fullscreen_confirm_delay_for_bar(true, false, true, true),
        Duration::from_millis(120)
    );
    assert_eq!(
        fullscreen_confirm_delay_for_bar(false, true, false, false),
        Duration::from_millis(120)
    );

    // Pre-hide demotion holds only while target is still restoring/RDP, foreground hasn't moved elsewhere, and deadline remains.
    assert!(should_hold_fullscreen_pre_hide(true, true, true));
    assert!(!should_hold_fullscreen_pre_hide(false, true, true));
    assert!(!should_hold_fullscreen_pre_hide(true, false, true));
    assert!(!should_hold_fullscreen_pre_hide(true, true, false));
}

#[test]
fn multimonitor_fullscreen_zscan_isolation() {
    let mon_a = 101isize;
    let mon_b = 202isize;

    // Clicking Desktop (Progman/WorkerW) even on mon_a must NOT suppress Z-scan and MUST clear summoned state.
    for summoned in [false, true] {
        assert!(should_allow_fullscreen_bg_z_scan(false, false, false, summoned, Some(mon_a), mon_a));
    }
    assert!(!fg_summons_bar_on_monitor(false, false, Some(mon_a), mon_a));
    assert!(should_clear_fullscreen_summoned(true, true, false, false));

    // Focusing chrome or native Start/QS on mon_b disables Z-scan only on mon_b, leaving mon_a scanning.
    for (chrome, shell) in [(true, false), (false, true)] {
        assert!(should_allow_fullscreen_bg_z_scan(chrome, shell, false, true, Some(mon_b), mon_a));
        assert!(!should_allow_fullscreen_bg_z_scan(chrome, shell, false, false, Some(mon_b), mon_b));
        assert!(!should_allow_fullscreen_bg_z_scan(chrome, shell, false, false, Some(mon_a), mon_a));
        assert!(fg_summons_bar_on_monitor(chrome, shell, Some(mon_a), mon_a));
    }
    assert!(!should_clear_fullscreen_summoned(true, true, true, false));

    // Transient menu (#32768) keeps Z-scan enabled until mon_a is explicitly summoned.
    assert!(should_allow_fullscreen_bg_z_scan(false, false, true, false, Some(mon_a), mon_a));
    assert!(!should_allow_fullscreen_bg_z_scan(false, false, true, true, Some(mon_a), mon_a));
    assert!(!should_clear_fullscreen_summoned(true, true, false, true));
}

#[test]
fn open_flyout_flags_monitor_isolation() {
    let (mon_a, mon_b) = (101isize, 202isize);
    let start_on_b = OpenFlyoutFlags { start: true, monitor_handle: Some(mon_b), ..Default::default() };
    assert!(!start_on_b.any_open_on_monitor(mon_a));
    assert!(start_on_b.any_open_on_monitor(mon_b));

    let tv_on_b = OpenFlyoutFlags { task_view: true, monitor_handle: Some(mon_b), ..Default::default() };
    assert!(tv_on_b.any_open_on_monitor(mon_a) && tv_on_b.any_open_on_monitor(mon_b));

    let qs_unknown = OpenFlyoutFlags { qs: true, monitor_handle: None, ..Default::default() };
    assert!(qs_unknown.any_open_on_monitor(mon_a) && qs_unknown.any_open_on_monitor(mon_b));

    let only_clock = OpenFlyoutFlags { clock_second_tick: true, monitor_handle: Some(mon_b), ..Default::default() };
    assert!(!only_clock.any_open_on_monitor(mon_a) && !only_clock.any_open_on_monitor(mon_b));
}

#[test]
fn auto_hide_trigger_and_keep_bands_respect_half_open_bounds() {
    let bounds_a = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    let bounds_b_right = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
    let bounds_b_below = RECT { left: 0, top: 1080, right: 1920, bottom: 2160 };

    for (edge, bounds, pt, expect) in [
        (BarEdge::Bottom, bounds_a, POINT { x: 1919, y: 1077 }, true),
        (BarEdge::Bottom, bounds_a, POINT { x: 1919, y: 1079 }, true),
        (BarEdge::Bottom, bounds_a, POINT { x: 1920, y: 1079 }, false),
        (BarEdge::Bottom, bounds_a, POINT { x: 500, y: 1080 }, false),
        (BarEdge::Bottom, bounds_b_right, POINT { x: 1920, y: 1079 }, true),
        (BarEdge::Top, bounds_b_below, POINT { x: 500, y: 1080 }, true),
        (BarEdge::Top, bounds_b_below, POINT { x: 500, y: 1082 }, true),
        (BarEdge::Top, bounds_b_below, POINT { x: 500, y: 1083 }, false),
    ] {
        assert_eq!(cursor_in_auto_hide_trigger_band(edge, bounds, 3, pt), expect);
    }

    for (pt, expect) in [
        (POINT { x: 1920, y: 1050 }, false),
        (POINT { x: 500, y: 1080 }, false),
        (POINT { x: 1919, y: 1050 }, true),
    ] {
        assert_eq!(cursor_in_auto_hide_keep_band(BarEdge::Bottom, bounds_a, 1032, 48, 14, pt), expect);
    }
}

#[test]
fn fullscreen_bottom_seam_cover_rect_cases() {
    let primary = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };
    let secondary_neg = RECT { left: -2160, top: -1676, right: 0, bottom: 2164 };
    let fs_bg_1px = RECT { bottom: 2159, ..primary };
    let fs_sec_2px = RECT { bottom: 2162, ..secondary_neg };
    let spanning = RECT { left: -1920, top: 0, right: 3840, bottom: 2159 };

    for (win_rc, mon_rc, expected) in [
        (primary, primary, None),
        (fs_bg_1px, primary, Some(RECT { left: 0, top: 2159, right: 3840, bottom: 2160 })),
        (fs_sec_2px, secondary_neg, Some(RECT { left: -2160, top: 2162, right: 0, bottom: 2164 })),
        (RECT { bottom: 2157, ..primary }, primary, None),
        (RECT { bottom: 2112, ..primary }, primary, None),
        (RECT { left: 100, bottom: 2159, ..primary }, primary, None),
        (RECT::default(), primary, None),
        (fs_bg_1px, RECT { left: 0, top: 0, right: 0, bottom: 2160 }, None),
        (spanning, primary, Some(RECT { left: 0, top: 2159, right: 3840, bottom: 2160 })),
    ] {
        assert_eq!(compute_fullscreen_bottom_seam_rect(win_rc, mon_rc), expected);
    }
}

#[test]
fn fullscreen_seam_source_rect_cases() {
    let primary = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };
    let fs_bg_1px = RECT { bottom: 2159, ..primary };
    let spanning = RECT { left: -1920, top: 0, right: 3840, bottom: 2159 };

    for (win_rc, src_w, src_h, gap, expected) in [
        (fs_bg_1px, 3840, 2159, 1, Some(RECT { left: 0, top: 2158, right: 3840, bottom: 2159 })),
        (RECT { bottom: 2158, ..primary }, 3840, 2158, 2, Some(RECT { left: 0, top: 2156, right: 3840, bottom: 2158 })),
        (spanning, 5760, 2159, 1, Some(RECT { left: 1920, top: 2158, right: 5760, bottom: 2159 })),
        (fs_bg_1px, 0, 2159, 1, None),
        (fs_bg_1px, 3840, 0, 1, None),
        (fs_bg_1px, 3840, 2159, 0, None),
        (fs_bg_1px, 3840, 2159, 3, None),
    ] {
        assert_eq!(compute_fullscreen_seam_source_rect(win_rc, primary, src_w, src_h, gap), expected);
    }
}

#[test]
fn slow_tick_separates_host_bar_visibility_from_secondary_bar_visibility() {
    assert_eq!(
        compute_slow_tick_bar_visibility([false, true], 0),
        SlowTickBarVisibility {
            host_visible: false,
            any_visible: true,
        }
    );
    assert_eq!(
        compute_slow_tick_bar_visibility([true, false], 0),
        SlowTickBarVisibility {
            host_visible: true,
            any_visible: true,
        }
    );
    assert_eq!(
        compute_slow_tick_bar_visibility([false, false], 0),
        SlowTickBarVisibility {
            host_visible: false,
            any_visible: false,
        }
    );
    assert_eq!(
        compute_slow_tick_bar_visibility([true, false], 1),
        SlowTickBarVisibility {
            host_visible: false,
            any_visible: true,
        }
    );
    assert_eq!(
        compute_slow_tick_bar_visibility(std::iter::empty::<bool>(), 0),
        SlowTickBarVisibility {
            host_visible: false,
            any_visible: false,
        }
    );

    assert!(should_rehide_leaked_fullscreen_bar(true, true, true, false));
    assert!(should_rehide_leaked_fullscreen_bar(true, true, false, true));
    assert!(!should_rehide_leaked_fullscreen_bar(true, true, false, false));
    assert!(!should_rehide_leaked_fullscreen_bar(true, false, true, true));
    assert!(!should_rehide_leaked_fullscreen_bar(false, true, true, true));
}

#[test]
fn auto_hide_band_margin_expands_for_magnified_hover() {
    let normal = compute_auto_hide_band_margin_px(48, 1.0, true, 1.6, false);
    let zoomed = compute_auto_hide_band_margin_px(48, 1.0, true, 1.6, true);
    let mag_off = compute_auto_hide_band_margin_px(48, 1.0, false, 1.6, true);
    assert_eq!(normal, 14);
    assert_eq!(mag_off, 14);
    assert!(zoomed >= normal + 20);
}

#[test]
fn cursor_outside_bar_rect_checks_four_pixel_margin() {
    assert!(!is_cursor_outside_bar_rect(100, 1000, 1720, 80, POINT { x: 96, y: 996 }));
    assert!(!is_cursor_outside_bar_rect(100, 1000, 1720, 80, POINT { x: 1824, y: 1084 }));
    assert!(is_cursor_outside_bar_rect(100, 1000, 1720, 80, POINT { x: 95, y: 1040 }));
    assert!(is_cursor_outside_bar_rect(100, 1000, 1720, 80, POINT { x: 500, y: 995 }));
    assert!(is_cursor_outside_bar_rect(100, 1000, 1720, 80, POINT { x: 500, y: 1085 }));
}

#[test]
fn attention_pause_keeps_vsync_alive_without_redundant_bar_redraw() {
    // Active hop redraws and keeps VSync running
    assert_eq!(bar_vsync_frame_decisions(false, true, true, false), (true, true));
    // Pause segment skips GPU bar redraw when springs are settled, yet keeps VSync alive for next hop
    assert_eq!(bar_vsync_frame_decisions(false, true, false, false), (false, true));
    // Idle bar neither draws nor keeps VSync awake
    assert_eq!(bar_vsync_frame_decisions(false, false, false, false), (false, false));

    // Non-resting stretched rect skips integer rounding
    let stretched = app_icon_draw_rect_ex(50.0, 20.0, 30.2, 26.4, 2.0, false);
    assert!((stretched.right - stretched.left - 30.2).abs() < 1e-4);
    assert!((stretched.bottom - stretched.top - 26.4).abs() < 1e-4);
}

#[test]
fn cursor_outside_bar_interactive_area_releases_above_bar_headroom_immediately() {
    let slots = vec![IconSlotLayout {
        center_x: 200.0,
        center_y: 68.0,
        size: 56.0,
        hit_rect: RECT {
            left: 170,
            top: 36,
            right: 230,
            bottom: 112,
        },
    }];
    // Cursor 10px above bar_y (y = 2054 inside 1936..2160 overlay) away from magnified slot is outside
    assert!(is_cursor_outside_bar_interactive_area(
        BarEdge::Bottom,
        0,
        2064,
        3840,
        96,
        0,
        1936,
        2.0,
        &slots,
        POINT { x: 1200, y: 2054 },
    ));
    // Inside resting bar band is inside
    assert!(!is_cursor_outside_bar_interactive_area(
        BarEdge::Bottom,
        0,
        2064,
        3840,
        96,
        0,
        1936,
        2.0,
        &slots,
        POINT { x: 1200, y: 2070 },
    ));
    // Inside protruding magnified slot hit_rect (400px x, 2020px y -> lx=200, ly=42) is inside
    assert!(!is_cursor_outside_bar_interactive_area(
        BarEdge::Bottom,
        0,
        2064,
        3840,
        96,
        0,
        1936,
        2.0,
        &slots,
        POINT { x: 400, y: 2020 },
    ));
    // 2 DIP outside that magnified slot's hit_rect (x = 464px -> lx=232, ly=42) is outside
    assert!(is_cursor_outside_bar_interactive_area(
        BarEdge::Bottom,
        0,
        2064,
        3840,
        96,
        0,
        1936,
        2.0,
        &slots,
        POINT { x: 464, y: 2020 },
    ));
}

#[test]
fn smart_dodge_and_maximized_dynamic_appearance_decisions() {
    assert!(!should_bar_dodge_hide(AutoHideMode::Never, true, true));
    assert!(should_bar_dodge_hide(AutoHideMode::Always, false, false));
    assert!(!should_bar_dodge_hide(AutoHideMode::DodgeWindows, false, false));
    assert!(should_bar_dodge_hide(AutoHideMode::DodgeWindows, true, false));
    assert!(should_bar_dodge_hide(AutoHideMode::DodgeWindows, false, true));
    assert!(!should_bar_dodge_hide(AutoHideMode::DodgeMaximized, true, false));
    assert!(should_bar_dodge_hide(AutoHideMode::DodgeMaximized, false, true));

    let mut cfg = Config::default();
    cfg.bar_style = BarStyle::FloatingDock;
    cfg.theme_mode = crate::config::ThemeMode::Dark;
    cfg.maximized_bar_style = MaximizedBarStyle::Keep;
    assert_eq!(compute_effective_bar_for_maximized(&cfg, true), (BarStyle::FloatingDock, 0.0));

    cfg.maximized_bar_style = MaximizedBarStyle::EnhanceBackdrop;
    assert_eq!(compute_effective_bar_for_maximized(&cfg, false), (BarStyle::FloatingDock, 0.0));
    let (st, alpha) = compute_effective_bar_for_maximized(&cfg, true);
    assert_eq!(st, BarStyle::FloatingDock);
    assert!(alpha >= 0.80);

    cfg.maximized_bar_style = MaximizedBarStyle::SnapToEdge;
    let (st2, alpha2) = compute_effective_bar_for_maximized(&cfg, true);
    assert_eq!(st2, BarStyle::Windows11);
    assert!(alpha2 >= 0.85);
}

