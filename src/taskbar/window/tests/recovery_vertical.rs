use super::*;

#[test]
fn app_icon_caches_stay_isolated_across_alternating_bars() {
    let mut shared = IconCache::default();
    let mut recovered = [None, None, None, None];
    let hwnd = HWND::default();
    let key = "test-app";

    for (bar, generation) in [(0, 0), (1, 1), (2, 1)] {
        let icons = app_icon_cache_for_bar(generation, &mut shared, &mut recovered[bar], hwnd);
        assert_eq!(icons.device_generation(), generation);
        assert!(icons.get_cached(key, "", 0).is_none());
        // An empty source and HWND record a cache miss without starting a worker.
        let _ = icons.get_or_enqueue_for_generation(generation, key, "", 0);
    }
    for (bar, generation) in [(1, 1), (3, 0), (2, 1), (0, 0)] {
        let icons = app_icon_cache_for_bar(generation, &mut shared, &mut recovered[bar], hwnd);
        assert!(matches!(icons.get_cached(key, "", 0), Some(None)));
    }
    assert!(recovered[0].is_none() && recovered[3].is_none());
}

#[test]
fn device_recovery_retry_policy_covers_driver_swap_and_warp_fallback() {
    assert!(!should_schedule_device_recovery_retry(
        true, false, false, false, true, 0
    ));
    assert!(should_schedule_device_recovery_retry(
        false, false, false, false, true, 0
    ));
    assert!(should_schedule_device_recovery_retry(
        true, true, false, false, true, 0
    ));
    assert!(should_schedule_device_recovery_retry(
        true, false, true, false, true, 0
    ));
    assert!(should_schedule_device_recovery_retry(
        true, false, false, true, true, 0
    ));
    assert!(should_schedule_device_recovery_retry(
        true, false, false, false, false, 0
    ));
    assert!(!should_schedule_device_recovery_retry(
        false, true, true, true, false, MAX_DEVICE_RECOVERY_RETRIES
    ));
}

#[test]
fn monitors_layout_differs_detects_count_bounds_dpi_primary_and_device_changes() {
    let m1 = crate::test_support::mon_hz(1, 0, 0, 3840, 2160, 192, true, "\\\\.\\DISPLAY1", 120);
    let m2 = crate::test_support::mon_hz(2, 3840, 0, 2160, 3840, 192, false, "\\\\.\\DISPLAY2", 120);
    assert!(!monitors_layout_differs(&[m1.clone(), m2.clone()], &[m1.clone(), m2.clone()]));
    assert!(monitors_layout_differs(&[m1.clone(), m2.clone()], &[m1.clone()]));

    let mut dpi_changed = m1.clone();
    dpi_changed.dpi = 144;
    assert!(monitors_layout_differs(&[dpi_changed], &[m1.clone()]));

    let mut dev_changed = m1.clone();
    dev_changed.device_name = "\\\\.\\DISPLAY118".into();
    assert!(monitors_layout_differs(&[dev_changed], &[m1.clone()]));

    let mut bounds_changed = m1.clone();
    bounds_changed.bounds.right = 2560;
    assert!(monitors_layout_differs(&[bounds_changed], &[m1]));
}

#[test]
fn device_recovery_retry_delay_ramps_fast_then_caps() {
    assert_eq!(device_recovery_retry_delay_ms(0), 120);
    assert_eq!(device_recovery_retry_delay_ms(1), 240);
    assert_eq!(device_recovery_retry_delay_ms(2), 450);
    assert_eq!(device_recovery_retry_delay_ms(3), DEVICE_RECOVERY_RETRY_MS);
    assert_eq!(device_recovery_retry_delay_ms(20), DEVICE_RECOVERY_RETRY_MS);
}

#[test]
fn deferred_rebuild_coalesce_delay_respects_urgency_and_burst_cap() {
    assert_eq!(plan_deferred_rebuild_delay_ms(0, false, false, 0), 0);
    assert_eq!(plan_deferred_rebuild_delay_ms(70, true, false, 0), 0);
    assert_eq!(plan_deferred_rebuild_delay_ms(70, false, true, 0), 0);
    assert_eq!(plan_deferred_rebuild_delay_ms(70, false, false, 0), 70);
    assert_eq!(
        plan_deferred_rebuild_delay_ms(70, false, false, DEFERRED_REBUILD_MAX_COALESCE_MS - 15),
        15
    );
    assert_eq!(
        plan_deferred_rebuild_delay_ms(70, false, false, DEFERRED_REBUILD_MAX_COALESCE_MS),
        0
    );
}

#[test]
fn deferred_rebuild_path_prefers_in_place_when_healthy_and_handles_match() {
    let m1 = crate::test_support::mon_hz(101, 0, 0, 2560, 1600, 192, true, "\\\\.\\DISPLAY1", 165);
    let m2 = crate::test_support::mon_hz(202, 2560, 0, 2160, 3840, 192, false, "\\\\.\\DISPLAY2", 120);
    let cur = [m1.clone(), m2.clone()];

    assert_eq!(
        decide_deferred_rebuild_path(false, false, false, false, true, &cur, &cur),
        DeferredRebuildPath::LightRefreshInPlace
    );

    let mut resized = m1.clone();
    resized.bounds.right = 1920;
    resized.dpi = 144;
    assert_eq!(
        decide_deferred_rebuild_path(false, false, false, false, true, &[resized, m2.clone()], &cur),
        DeferredRebuildPath::RepositionInPlace
    );

    let mut swapped_handle = m2.clone();
    swapped_handle.handle = 303;
    assert_eq!(
        decide_deferred_rebuild_path(false, false, false, false, true, &[m1.clone(), swapped_handle], &cur),
        DeferredRebuildPath::FullRebuild
    );

    assert_eq!(
        decide_deferred_rebuild_path(false, true, false, false, true, &cur, &cur),
        DeferredRebuildPath::FullRebuild
    );
    assert_eq!(
        decide_deferred_rebuild_path(false, false, true, false, true, &cur, &cur),
        DeferredRebuildPath::FullRebuild
    );
    assert_eq!(
        decide_deferred_rebuild_path(false, false, false, true, true, &cur, &cur),
        DeferredRebuildPath::FullRebuild
    );
    assert_eq!(
        decide_deferred_rebuild_path(false, false, false, false, false, &cur, &cur),
        DeferredRebuildPath::FullRebuild
    );
}

#[test]
fn vertical_left_right_geometry_clip_autohide_and_thumb_corridor_work() {
    let mon = crate::test_support::mon_hz(11, 0, 0, 2560, 1440, 96, true, "DISPLAY1", 144);

    let mut cfg = Config::default();
    cfg.bar_height = 52;
    cfg.bar_style = BarStyle::Windows11;
    cfg.bar_edge = BarEdge::Left;
    let left_w11 = compute_bar_geometry(&mon, &cfg, None, false);
    assert_eq!(left_w11.bar_x, 0);
    assert_eq!(left_w11.bar_y, 0);
    assert_eq!(left_w11.bar_w, 52);
    assert_eq!(left_w11.bar_h, 1440);
    assert_eq!(left_w11.ov_x, 0);
    assert!(left_w11.ov_w >= 52 + 220);

    cfg.bar_edge = BarEdge::Right;
    let right_w11 = compute_bar_geometry(&mon, &cfg, None, false);
    assert_eq!(right_w11.bar_x, 2560 - 52);
    assert_eq!(right_w11.bar_w, 52);
    assert_eq!(right_w11.bar_h, 1440);
    assert_eq!(right_w11.ov_x + right_w11.ov_w, 2560);

    cfg.bar_style = BarStyle::FloatingDock;
    cfg.dock_margin = 12.0;
    cfg.dock_auto_width = true;
    cfg.bar_edge = BarEdge::Left;
    let left_dock = compute_bar_geometry(&mon, &cfg, Some(640.0), false);
    assert_eq!(left_dock.bar_x, 12);
    assert_eq!(left_dock.bar_w, 52);
    assert_eq!(left_dock.bar_h, 640);
    assert_eq!(left_dock.bar_y, (1440 - 640) / 2);

    let left_clip = compute_overlay_clip_rect(
        BarStyle::FloatingDock,
        BarEdge::Left,
        left_dock.bar_x,
        left_dock.bar_y,
        left_dock.bar_w,
        left_dock.bar_h,
        left_dock.ov_x,
        left_dock.ov_y,
        left_dock.ov_w,
        left_dock.ov_h,
        left_dock.scale,
        false,
    )
    .expect("left dock should produce base clip rect");
    assert_eq!(left_clip.left, 0);
    assert!(left_clip.right < left_dock.ov_w);

    assert!(!is_cursor_outside_bar_interactive_area(
        BarEdge::Left,
        left_w11.bar_x,
        left_w11.bar_y,
        left_w11.bar_w,
        left_w11.bar_h,
        left_w11.ov_x,
        left_w11.ov_y,
        left_w11.scale,
        &[],
        POINT { x: 25, y: 400 },
    ));
    assert!(is_cursor_outside_bar_interactive_area(
        BarEdge::Left,
        left_w11.bar_x,
        left_w11.bar_y,
        left_w11.bar_w,
        left_w11.bar_h,
        left_w11.ov_x,
        left_w11.ov_y,
        left_w11.scale,
        &[],
        POINT { x: 200, y: 400 },
    ));

    assert!(cursor_in_auto_hide_trigger_band(
        BarEdge::Left,
        mon.bounds,
        3,
        POINT { x: 1, y: 500 },
    ));
    assert!(!cursor_in_auto_hide_trigger_band(
        BarEdge::Left,
        mon.bounds,
        3,
        POINT { x: 20, y: 500 },
    ));
    assert!(cursor_in_auto_hide_trigger_band(
        BarEdge::Right,
        mon.bounds,
        3,
        POINT { x: 2558, y: 500 },
    ));

    let right_bar_rc = RECT {
        left: right_w11.bar_x,
        top: right_w11.bar_y,
        right: right_w11.bar_x + right_w11.bar_w,
        bottom: right_w11.bar_y + right_w11.bar_h,
    };
    assert!(cursor_in_auto_hide_keep_band_rect(
        BarEdge::Right,
        mon.bounds,
        right_bar_rc,
        16,
        POINT { x: right_w11.bar_x - 10, y: 600 },
    ));
    assert!(!cursor_in_auto_hide_keep_band_rect(
        BarEdge::Right,
        mon.bounds,
        right_bar_rc,
        16,
        POINT { x: right_w11.bar_x - 30, y: 600 },
    ));

    let left_thumb = RECT { left: 60, top: 300, right: 320, bottom: 480 };
    assert!(point_in_thumb_aim_corridor(
        BarEdge::Left,
        POINT { x: 42, y: 390 },
        POINT { x: 26, y: 390 },
        left_thumb,
        14,
    ));
    assert!(!point_in_thumb_aim_corridor(
        BarEdge::Left,
        POINT { x: 42, y: 200 },
        POINT { x: 26, y: 390 },
        left_thumb,
        14,
    ));
}

