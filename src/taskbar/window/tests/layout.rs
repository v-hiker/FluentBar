use super::*;

#[test]
fn resting_app_icon_bounds_align_to_physical_pixels() {
    let rect = app_icon_draw_rect(57.3, 23.6, 28.0, 2.0, true);
    assert_eq!((rect.left * 2.0, rect.top * 2.0), (87.0, 19.0));
    assert_eq!(((rect.right - rect.left) * 2.0, (rect.bottom - rect.top) * 2.0), (56.0, 56.0));

    let moving = app_icon_draw_rect(57.3, 23.6, 28.0, 2.0, false);
    assert!((moving.left * 2.0 - 86.6).abs() < 0.001);
    assert!((moving.top * 2.0 - 19.2).abs() < 0.001);
}

#[test]
fn clock_update_key_matches_displayed_precision() {
    let mut cfg = Config::default();
    cfg.show_clock_seconds = false;
    let mut time = SYSTEMTIME { wYear: 2026, wMonth: 11, wDay: 29, wHour: 9, wMinute: 28, wSecond: 40, ..Default::default() };
    let minute_key = taskbar_clock_key(&cfg, &time);
    time.wSecond += 1;
    assert_eq!(taskbar_clock_key(&cfg, &time), minute_key);
    time.wMinute += 1;
    assert_ne!(taskbar_clock_key(&cfg, &time), minute_key);

    cfg.show_clock_seconds = true;
    let second_key = taskbar_clock_key(&cfg, &time);
    time.wSecond += 1;
    assert_ne!(taskbar_clock_key(&cfg, &time), second_key);
}

#[test]
fn clock_format_tokens_work() {
    let st = SYSTEMTIME {
        wYear: 2026,
        wMonth: 11,
        wDay: 27,
        wDayOfWeek: 5,
        wHour: 16,
        wMinute: 5,
        wSecond: 9,
        ..Default::default()
    };
    assert_eq!(format_clock_string("HH:mm:ss", &st, Lang::ZhCn), "16:05:09");
    assert_eq!(format_clock_string("hh:mm tt", &st, Lang::EnUs), "04:05 PM");
    assert_eq!(format_clock_string("MM/dd ddd", &st, Lang::ZhCn), "11/27 周五");
    assert_eq!(format_clock_string("ddd MM/dd", &st, Lang::EnUs), "Fri 11/27");
    assert_eq!(format_clock_string("M月d日 周E", &st, Lang::EnUs), "Fri, Nov 27");
    assert_eq!(format_clock_string("ddd, MMM d", &st, Lang::ZhCn), "11月27日 周五");
    let st_sat = SYSTEMTIME { wYear: 2026, wMonth: 11, wDayOfWeek: 6, wDay: 28, ..st };
    assert_eq!(format_clock_string("yyyy年M月d日 周E", &st_sat, Lang::ZhCn), "2026年11月28日 周六");
    assert_eq!(format_clock_string("MMM d, ddd", &st_sat, Lang::EnUs), "Nov 28, Sat");
    assert_eq!(format_net_rate(12_500_000_000), "11.64 GB/s");
    assert_eq!(format_net_rate_compact(12_500_000_000), "11.6G");
}

#[test]
fn idle_clock_timer_targets_next_minute() {
    let time = SYSTEMTIME { wSecond: 42, wMilliseconds: 250, ..Default::default() };
    assert_eq!(compute_next_clock_timer_delay_for_mode_ms(&time, false), 17_770);
    assert_eq!(compute_next_clock_timer_delay_for_mode_ms(&time, true), 765);
    assert_eq!(compute_next_clock_timer_delay_for_mode_ms(&SYSTEMTIME::default(), false), 60_020);
    let almost_boundary = SYSTEMTIME { wSecond: 59, wMilliseconds: 999, ..Default::default() };
    assert_eq!(compute_next_clock_timer_delay_for_mode_ms(&almost_boundary, false), 50);
}

#[test]
fn clock_timer_delay_and_measure_template_prevent_drift_and_jitter() {
    let mut st = SYSTEMTIME { wMilliseconds: 0, ..Default::default() };
    assert_eq!(compute_next_clock_timer_delay_ms(&st), 1015);
    st.wMilliseconds = 500;
    assert_eq!(compute_next_clock_timer_delay_ms(&st), 515);
    st.wMilliseconds = 985;
    assert_eq!(compute_next_clock_timer_delay_ms(&st), 30);
    st.wMilliseconds = 999;
    assert_eq!(compute_next_clock_timer_delay_ms(&st), 25);

    assert_eq!(normalize_clock_measure_template("14:03:11"), "88:88:88");
    assert_eq!(normalize_clock_measure_template("14:03:58"), "88:88:88");
    assert_eq!(normalize_clock_measure_template("2026/11/29"), "8888/88/88");
}

#[test]
fn alignment_center_and_right_leave_no_phantom_gap() {
    let icon_size = 28.0f32;
    let gap = 10.0f32;
    let count = 4usize;
    let start_w = 38.0f32;
    let lead_w = start_w + 6.0 + 36.0 + 10.0;
    let apps_base_w = count as f32 * icon_size + (count - 1) as f32 * gap;
    let full_group_w = lead_w + apps_base_w;
    let right_reserve_x = 1200.0f32;

    // Right align: rightmost icon right edge sits flush at right_reserve_x
    let group_left_r = (right_reserve_x - full_group_w).max(10.0);
    let anchor_r = group_left_r + lead_w + apps_base_w;
    let slots_r = crate::taskbar::compute_dock_slots(&vec![1.0; count], &vec![0.0; count], icon_size, gap, anchor_r, 0.0, 48.0, 1.0, false);
    let rightmost_edge = slots_r.last().unwrap().center_x + icon_size * 0.5;
    assert!((rightmost_edge - right_reserve_x).abs() < 0.01);

    // Center align on 1920px bar: full group centered cleanly around 960
    let log_w = 1920.0f32;
    let group_left_c = ((log_w - full_group_w) * 0.5).clamp(10.0, (right_reserve_x - full_group_w).max(10.0));
    assert!((group_left_c + full_group_w * 0.5 - log_w * 0.5).abs() < 0.01);
}

#[test]
fn task_view_reserves_space_before_apps_and_preserves_overflow() {
    for show_search in [true, false] {
        let right_edge = 320.0;
        let without = compute_bar_apps_layout(
            20, 540.0, right_edge, show_search, IconAlign::Left, 28.0, 10.0,
            TaskbarOverflowMode::OverflowMenu,
        );
        let with = compute_bar_apps_layout_in(
            20, 540.0, 10.0, right_edge, show_search, true, IconAlign::Left, 28.0, 10.0,
            TaskbarOverflowMode::OverflowMenu,
        );
        assert_eq!(
            with.apps_origin_x - without.apps_origin_x,
            TASK_VIEW_BUTTON_WIDTH + LEADING_BUTTON_GAP,
        );
        assert!(with.has_overflow && with.visible_count < without.visible_count);
        assert!(with.overflow_btn_x + 34.0 <= right_edge);
    }
}

#[test]
fn narrow_secondary_monitor_never_overlaps_and_triggers_overflow() {
    let log_w = 1080.0f32;
    let right_reserve_x = 720.0f32;
    let layout_menu = compute_bar_apps_layout(
        20,
        log_w,
        right_reserve_x,
        false,
        IconAlign::Left,
        28.0,
        10.0,
        TaskbarOverflowMode::OverflowMenu,
    );
    assert!(layout_menu.has_overflow);
    assert!(layout_menu.visible_count < 20 && layout_menu.visible_count >= 15);
    assert!(layout_menu.overflow_btn_x + 34.0 <= right_reserve_x + 0.01);

    let layout_compact = compute_bar_apps_layout(
        20,
        log_w,
        right_reserve_x,
        false,
        IconAlign::Left,
        28.0,
        10.0,
        TaskbarOverflowMode::CompactThenOverflow,
    );
    assert_eq!(layout_compact.visible_count, 20);
    assert!(!layout_compact.has_overflow);
    let right_edge = layout_compact.apps_origin_x
        + layout_compact.visible_count as f32 * layout_compact.eff_icon_size
        + (layout_compact.visible_count.saturating_sub(1) as f32) * layout_compact.eff_icon_gap;
    assert!(right_edge <= right_reserve_x + 0.01);
}

#[test]
fn context_menu_flag_marks_open_flyouts_non_default() {
    let flags = OpenFlyoutFlags {
        ctx: true,
        ..Default::default()
    };
    assert_ne!(flags, OpenFlyoutFlags::default());
}

#[test]
fn show_desktop_hit_zone_covers_entire_right_edge() {
    let (line_x, win_hit) = compute_show_desktop_rect(0.0, 1920.0, 0.0, 48.0, false, 6.0);
    assert!((win_hit.x - line_x).abs() < 0.01);
    assert!(((win_hit.x + win_hit.w) - 1920.0).abs() < 0.01);
    assert_eq!(win_hit.y, 0.0);
    assert_eq!(win_hit.h, 48.0);
    assert!(win_hit.contains(1919.5, 4.0));
    assert!(win_hit.contains(1919.5, 46.0));

    let (dock_line_x, dock_hit) = compute_show_desktop_rect(400.0, 1000.0, 0.0, 52.0, true, 14.0);
    assert!((dock_hit.x - dock_line_x).abs() < 0.01);
    assert!(((dock_hit.x + dock_hit.w) - 1400.0).abs() < 0.01);
}

#[test]
fn sys_monitor_width_tracks_enabled_metrics_and_layout() {
    let mut cfg = Config::default();
    cfg.sys_monitor_metrics.clear();
    assert_eq!(compute_sys_monitor_width(&cfg), 0.0);

    cfg.sys_monitor_metrics = vec![
        crate::config::SysMonitorMetric::Cpu,
        crate::config::SysMonitorMetric::Memory,
        crate::config::SysMonitorMetric::Network,
    ];
    cfg.sys_monitor_layout = SysMonitorLayout::Labels;
    let w_labels = compute_sys_monitor_width(&cfg);
    cfg.sys_monitor_layout = SysMonitorLayout::Curves;
    let w_curves = compute_sys_monitor_width(&cfg);
    cfg.sys_monitor_layout = SysMonitorLayout::Capsules;
    let w_capsules = compute_sys_monitor_width(&cfg);
    cfg.sys_monitor_layout = SysMonitorLayout::Figures;
    let w_figures = compute_sys_monitor_width(&cfg);
    assert!(w_curves > w_labels && w_capsules > w_labels && w_figures > 80.0);
}

#[test]
fn compact_overflow_never_panics_with_narrow_icon_gap() {
    for gap in [2.0f32, 3.0, 4.0] {
        for (log_w, right_reserve_x) in [(540.0f32, 320.0f32), (1080.0, 820.0), (1920.0, 1500.0)] {
            let layout = compute_bar_apps_layout(
                20,
                log_w,
                right_reserve_x,
                true,
                IconAlign::Center,
                28.0,
                gap,
                TaskbarOverflowMode::CompactThenOverflow,
            );
            assert!(layout.eff_icon_size.is_finite() && layout.eff_icon_size >= 16.0);
            assert!(layout.eff_icon_gap.is_finite() && layout.eff_icon_gap >= gap.min(4.0) * 0.0 + 2.0);
            assert!(layout.base_pitch.is_finite() && layout.base_pitch > 0.0);
            assert!(layout.visible_count <= 20);
            if layout.visible_count > 0 {
                let vis_w = layout.visible_count as f32 * layout.eff_icon_size
                    + (layout.visible_count - 1) as f32 * layout.eff_icon_gap;
                assert!(layout.apps_origin_x + vis_w <= right_reserve_x + 0.01);
            }
        }
    }
}

#[test]
fn right_budget_folds_monitor_and_spills_13_plus_tray_on_540_dip() {
    let narrow = compute_right_tray_and_monitor_budget(
        140.0,
        true,
        120.0,
        true,
        15,
        26.0,
        6.0,
        24.0,
        0.0,
    );
    assert!(!narrow.show_mon);
    assert!(narrow.visible_promoted > 0 && narrow.visible_promoted < 15);

    let wide = compute_right_tray_and_monitor_budget(
        1200.0,
        true,
        120.0,
        true,
        15,
        26.0,
        6.0,
        24.0,
        0.0,
    );
    assert!(wide.show_mon);
    assert_eq!(wide.visible_promoted, 15);
}

#[test]
fn narrow_bar_demote_and_reorder_deduplicate_folded_promoted_icons() {
    let mk = |key: &str, sid: &str| make_tray_slot(key, sid, sid);
    let promoted = vec![
        mk("1:1", "p0.exe:1"),
        mk("2:1", "p1.exe:1"),
        mk("3:1", "folded.exe:1"),
        mk("4:1", "dragged.exe:1"),
    ];
    // Popup shows folded promoted + existing overflow + dragged inserted at middle slot
    let over_items = vec![
        ("3:1".into(), "folded.exe:1".into()),
        ("4:1".into(), "dragged.exe:1".into()),
        ("5:1".into(), "over.exe:1".into()),
    ];
    let demote_order = assemble_deduped_tray_order(&promoted, &over_items, Some("4:1"));
    assert_eq!(
        demote_order,
        vec!["p0.exe:1", "p1.exe:1", "folded.exe:1", "dragged.exe:1", "over.exe:1"]
    );
    let reorder_order = assemble_deduped_tray_order(&promoted[..3], &over_items[..1], None);
    assert_eq!(reorder_order, vec!["p0.exe:1", "p1.exe:1", "folded.exe:1"]);
}

#[test]
fn narrow_bar_combined_overflow_preserves_cross_group_order() {
    let mk = |key: &str, sid: &str| make_tray_slot(key, sid, sid);
    let folded = vec![mk("3:1", "folded.exe:1")];
    let over = vec![mk("5:1", "over.exe:1")];
    let tray_order: Vec<String> = vec![
        "p0.exe:1".into(),
        "p1.exe:1".into(),
        "over.exe:1".into(),
        "folded.exe:1".into(),
    ];
    let combined = combine_tray_overflow(
        &folded,
        0,
        &over,
        &NativeTrayRegistryState::default(),
        &tray_order,
    );
    assert_eq!(
        combined.iter().map(|e| e.stable_id.as_str()).collect::<Vec<_>>(),
        vec!["over.exe:1", "folded.exe:1"]
    );
}

#[test]
fn narrow_bar_shared_native_subkey_preserves_user_tray_order() {
    use crate::taskbar::tray::NativeTrayRecord;
    let mk = |key: &str, uid: u32, sid: &str, exe: &str| {
        let mut e = make_tray_slot(key, sid, exe);
        e.owner_hwnd = 10;
        e.owner_pid = 0;
        e.u_id = uid;
        e.exe_path = format!("C:\\Apps\\{exe}");
        e
    };
    let a1 = mk("10:1", 1, "app.exe:1", "app.exe");
    let a2 = mk("10:2", 2, "app.exe:2", "app.exe");
    let b = mk("20:1", 1, "b.exe:1", "b.exe");
    let c = mk("30:1", 1, "c.exe:1", "c.exe");
    let all = vec![a1, a2, b, c];
    let native_reg = NativeTrayRegistryState {
        records: vec![
            NativeTrayRecord {
                subkey: "100".into(),
                subkey_u64: Some(100),
                exe_path_lower: "c:\\apps\\app.exe".into(),
                exe_name_lower: "app.exe".into(),
                guid_norm: None,
                uid: None,
                is_promoted: Some(true),
                order_idx: Some(0),
            },
            NativeTrayRecord {
                subkey: "200".into(),
                subkey_u64: Some(200),
                exe_path_lower: "c:\\apps\\b.exe".into(),
                exe_name_lower: "b.exe".into(),
                guid_norm: None,
                uid: None,
                is_promoted: Some(false),
                order_idx: Some(1),
            },
            NativeTrayRecord {
                subkey: "300".into(),
                subkey_u64: Some(300),
                exe_path_lower: "c:\\apps\\c.exe".into(),
                exe_name_lower: "c.exe".into(),
                guid_norm: None,
                uid: None,
                is_promoted: Some(false),
                order_idx: Some(2),
            },
        ],
        ui_order_list: vec![100, 200, 300],
    };
    let pinned = vec!["app.exe:1".to_string(), "app.exe:2".to_string()];
    let tray_order = vec![
        "app.exe:1".to_string(),
        "c.exe:1".to_string(),
        "b.exe:1".to_string(),
        "app.exe:2".to_string(),
    ];
    let (promoted, overflow) =
        partition_tray_icons_with_registry(&all, &native_reg, &pinned, &[], &tray_order);
    assert_eq!(
        promoted.iter().map(|e| e.stable_id.as_str()).collect::<Vec<_>>(),
        vec!["app.exe:1", "app.exe:2"]
    );
    let wide = combine_tray_overflow(&promoted, 2, &overflow, &native_reg, &tray_order);
    assert_eq!(
        wide.iter().map(|e| e.stable_id.as_str()).collect::<Vec<_>>(),
        vec!["b.exe:1", "c.exe:1"]
    );
    let combined = combine_tray_overflow(&promoted, 1, &overflow, &native_reg, &tray_order);
    assert_eq!(
        combined.iter().map(|e| e.stable_id.as_str()).collect::<Vec<_>>(),
        vec!["b.exe:1", "app.exe:2", "c.exe:1"]
    );
}

#[test]
fn tray_reorder_preserves_positional_hit_rects_on_multi_slot_sweep() {
    // The filtered promoted view can skip indices during an incoming drag.
    let rects = [
        (HitRect::new(100.0, 10.0, 28.0, 38.0), 0),
        (HitRect::new(134.0, 10.0, 28.0, 38.0), 2),
        (HitRect::new(168.0, 10.0, 28.0, 38.0), 3),
    ];
    let mut promoted = ["a", "filtered", "b", "c"];
    promoted.swap(rects[0].1, rects[1].1);
    promoted.swap(rects[1].1, rects[2].1);
    assert_eq!(rects.map(|(r, _)| r.x as i32), [100, 134, 168]);
    assert_eq!(rects.map(|(_, ti)| promoted[ti]), ["b", "c", "a"]);
    assert_eq!(promoted[1], "filtered");
}

#[test]
fn clamp_outer_tray_drag_lx_allows_swapping_into_rightmost_slot() {
    let chev = HitRect::new(1500.0, 8.0, 24.0, 32.0);
    let last_rect = HitRect::new(1660.0, 5.0, 28.0, 38.0);
    let last_center = last_rect.x + last_rect.w * 0.5;
    let rects = vec![
        (HitRect::new(1528.0, 5.0, 28.0, 38.0), 0),
        (HitRect::new(1594.0, 5.0, 28.0, 38.0), 1),
        (last_rect, 2),
    ];
    let clamped_past_right = clamp_outer_tray_drag_lx(1720.0, chev, &rects);
    assert!(
        clamped_past_right > last_center,
        "clamped_past_right={clamped_past_right} must exceed rightmost slot center={last_center}"
    );
    let clamped_left = clamp_outer_tray_drag_lx(1400.0, chev, &rects);
    assert_eq!(clamped_left, chev.x + chev.w * 0.5);
}

#[test]
fn bar_geometry_omits_animation_padding_and_keeps_dock_shadow() {
    let mon = crate::test_support::mon(1, 0, 0, 1920, 1080, 144, true, "DISPLAY1");
    let mut cfg = Config {
        bar_style: BarStyle::Windows11,
        magnification_enabled: false,
        hover_bounce_enabled: false,
        launch_bounce: false,
        notification_icon_effect: NotificationIconEffect::Off,
        ..Config::default()
    };
    let geom = compute_bar_geometry(&mon, &cfg, None, false);
    assert_eq!(geom.ov_h - geom.bar_h, (32.0 * mon.scale()).round() as i32);
    for (magnify, hover, launch, attention) in [
        (true, false, false, NotificationIconEffect::Off),
        (false, true, false, NotificationIconEffect::Off),
        (false, false, true, NotificationIconEffect::Off),
        (false, false, false, NotificationIconEffect::Bounce),
    ] {
        cfg.magnification_enabled = magnify;
        cfg.hover_bounce_enabled = hover;
        cfg.launch_bounce = launch;
        cfg.notification_icon_effect = attention;
        let geom = compute_bar_geometry(&mon, &cfg, None, false);
        assert_eq!(geom.ov_h - geom.bar_h, (56.0 * mon.scale()).round() as i32);
    }
    cfg.bar_style = BarStyle::FloatingDock;
    cfg.notification_icon_effect = NotificationIconEffect::Off;
    let shadow = (DOCK_SHADOW_PAD_LOG * mon.scale()).round() as i32;
    for edge in [BarEdge::Top, BarEdge::Bottom] {
        cfg.bar_edge = edge;
        let geom = compute_bar_geometry(&mon, &cfg, Some(640.0), false);
        assert_eq!(geom.bar_y - geom.ov_y, shadow);
        assert_eq!(geom.ov_h - geom.bar_h, 2 * shadow);
    }
}

#[test]
fn dock_concentric_plate_radius_and_full_margin_y_match_atrium_geometry() {
    let r_lead = compute_dock_plate_radius(BarStyle::FloatingDock, 26.0, 52.0, 4.0, 44.0, 6.0);
    assert!((r_lead - 22.0).abs() < 0.01);
    let r_tray = compute_dock_plate_radius(BarStyle::FloatingDock, 26.0, 52.0, 5.0, 42.0, 5.0);
    assert!((r_tray - 21.0).abs() < 0.01);
    assert_eq!(compute_dock_plate_radius(BarStyle::Windows11, 26.0, 52.0, 5.0, 42.0, 7.0), 7.0);

    let pad = compute_dock_side_padding(12.0, 32.0, 64.0);
    assert!(pad >= 14.0, "capsule end padding {pad} should clear curved radius");

    let mon = crate::test_support::mon_hz(1, 0, 0, 1920, 1080, 96, true, "DISPLAY1", 120);
    let mut cfg = Config::default();
    cfg.bar_style = BarStyle::FloatingDock;
    cfg.dock_margin = 14.0;
    let geom = compute_bar_geometry(&mon, &cfg, Some(640.0), false);
    assert_eq!(1080 - (geom.bar_y + geom.bar_h), 14);
}

#[test]
fn overflow_pad_expands_for_high_zoom_and_keeps_default() {
    let def_cfg = Config::default();
    let def_pad = overflow_pad_for_config(&def_cfg);
    assert_eq!(def_pad, 58);
    let base_160 = Config {
        max_zoom_scale: 1.60,
        ..def_cfg.clone()
    };
    assert_eq!(overflow_pad_for_config(&base_160), 56);
    let high_cfg = Config {
        icon_size: 28.0,
        hover_bounce_height: 4.5,
        notification_icon_effect: NotificationIconEffect::Bounce,
        ..def_cfg
    };
    assert!(overflow_pad_for_config(&high_cfg) > def_pad);
}

#[test]
fn resting_proxy_apps_px_ignores_magnification_expansion() {
    let base = compute_resting_proxy_apps_px(10.0, 120.0, 300.0, 96.0, false, 0.0, 0.0, 2.0, 1400, 0);
    assert_eq!(base, (20, 840));
    let overflow = compute_resting_proxy_apps_px(10.0, 120.0, 300.0, 96.0, true, 510.0, 0.0, 2.0, 1400, 0);
    assert_eq!(overflow, (20, 1088));
    let clamped = compute_resting_proxy_apps_px(10.0, 120.0, 800.0, 96.0, false, 0.0, 0.0, 2.0, 1000, 80);
    assert_eq!(clamped, (20, 828));
}

#[test]
fn magnified_app_slot_plates_stay_compact_and_non_overlapping() {
    let rest_sz = 28.0;
    let bar_top = 56.0;
    let bar_h = 48.0;
    let active_draw_sz = 28.0 * 1.45;
    let hover_draw_sz = 28.0 * 2.20;
    let gap = 5.0;
    let cx_active = 200.0;
    let cx_hover = cx_active + active_draw_sz * 0.5 + gap + hover_draw_sz * 0.5;

    let (ax, ay, aw, ah, _ar) = compute_app_slot_plate_rect(
        cx_active,
        bar_top + bar_h * 0.5 - 2.0,
        active_draw_sz,
        rest_sz,
        bar_top,
        bar_h,
        false,
        true,
        gap,
    );
    let (hx, hy, _hw, hh, _hr) = compute_app_slot_plate_rect(
        cx_hover,
        bar_top + bar_h * 0.5 - 6.0,
        hover_draw_sz,
        rest_sz,
        bar_top,
        bar_h,
        false,
        false,
        gap,
    );
    assert!(ax + aw <= hx + 0.1, "active plate right {} overlaps hover plate left {}", ax + aw, hx);
    assert!(ay + ah <= bar_top + bar_h - 2.0 + 0.01);
    assert!(hy + hh <= bar_top + bar_h - 2.0 + 0.01);
}

#[test]
fn rest_app_slot_plates_preserve_gap_and_enclose_indicator_pill() {
    for (bar_h, rest_sz, gap) in [(48.0f32, 28.0f32, 10.0f32), (48.0, 28.0, 8.0), (40.0, 24.0, 8.0)] {
        let bar_top = 0.0;
        let cx_a = 100.0;
        let cx_b = cx_a + rest_sz + gap;
        let (ax, ay, aw, ah, _ar) = compute_app_slot_plate_rect(
            cx_a,
            bar_top + bar_h * 0.5,
            rest_sz,
            rest_sz,
            bar_top,
            bar_h,
            false,
            true,
            gap,
        );
        let (bx, _by, _bw, _bh, _br) = compute_app_slot_plate_rect(
            cx_b,
            bar_top + bar_h * 0.5,
            rest_sz,
            rest_sz,
            bar_top,
            bar_h,
            false,
            true,
            gap,
        );
        assert!(
            ax + aw + 2.5 <= bx + 0.01,
            "adjacent rest plates must preserve gap for bar_h={bar_h}, rest_sz={rest_sz}, gap={gap}: right={} left={}",
            ax + aw,
            bx
        );
        let pill_top = bar_top + bar_h - 7.0;
        let pill_bot = pill_top + 2.5;
        let icon_bot = bar_top + bar_h * 0.5 + rest_sz * 0.5;
        assert!(ay + 1.0 < pill_top, "pill_top={pill_top} too high for plate_top={ay}");
        assert!(pill_bot < ay + ah - 0.5, "pill_bot={pill_bot} collides with plate_bot={}", ay + ah);
        assert!(icon_bot < pill_top + 0.01, "icon_bot={icon_bot} collides with pill_top={pill_top}");
    }
}

#[test]
fn hover_selection_plate_shows_with_and_without_magnification() {
    let style = compute_control_plate_style(
        BarStyle::Windows11,
        BackdropMaterial::LiquidGlass,
        false,
        Some(0.75),
    );
    let hov_mag = resolve_app_slot_plate_style(style, false, false, true, 2.1, true);
    assert!(matches!(hov_mag, Some((_, false))));
    let hov_static = resolve_app_slot_plate_style(style, false, false, true, 1.0, false);
    assert!(matches!(hov_static, Some((_, false))));
    let active_hov = resolve_app_slot_plate_style(style, false, true, true, 1.8, true).unwrap();
    assert!(active_hov.1);
    assert!(active_hov.0.active_fill.a >= style.active_fill.a);

    let dock_style = compute_control_plate_style(
        BarStyle::FloatingDock,
        BackdropMaterial::LiquidGlass,
        false,
        Some(0.75),
    );
    assert!(resolve_app_slot_plate_style(dock_style, true, false, true, 2.0, true).is_some());
    assert!(resolve_app_slot_plate_style(dock_style, true, false, true, 1.0, false).is_some());
}

#[test]
fn secondary_magnification_toggle_controls_secondary_overflow_pad() {
    let mut cfg = Config::default();
    cfg.magnification_enabled = true;
    cfg.secondary_magnification_enabled = false;
    cfg.hover_bounce_enabled = false;
    cfg.launch_bounce = false;
    cfg.notification_icon_effect = NotificationIconEffect::Flash;
    cfg.max_zoom_scale = 2.2;
    assert!(overflow_pad_for_bar(&cfg, true) > 32);
    assert_eq!(overflow_pad_for_bar(&cfg, false), 32);
}

#[test]
fn tray_chevron_angle_transitions_smoothly_for_both_edges() {
    // Bottom edge: closed = 180° (^), midpoint = 90°, open = 0° (v)
    assert!((tray_chevron_angle_deg(false, 0.0) - 180.0).abs() < 1e-5);
    assert!((tray_chevron_angle_deg(false, 0.5) - 90.0).abs() < 1e-5);
    assert!((tray_chevron_angle_deg(false, 1.0) - 0.0).abs() < 1e-5);

    // Top edge: closed = 0° (v), midpoint = 90°, open = 180° (^)
    assert!((tray_chevron_angle_deg(true, 0.0) - 0.0).abs() < 1e-5);
    assert!((tray_chevron_angle_deg(true, 0.5) - 90.0).abs() < 1e-5);
    assert!((tray_chevron_angle_deg(true, 1.0) - 180.0).abs() < 1e-5);
}

