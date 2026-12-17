#![allow(clippy::all)]
use super::*;
use crate::config::SysMonitorLayout;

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
        let mut tray_wechat = crate::taskbar::tray::TrayIconEntry {
            key: "100:1".into(),
            stable_id: "wechat".into(),
            owner_hwnd: 100,
            owner_pid: 4242,
            u_id: 1,
            callback_msg: 0,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: "WeChat".into(),
            exe_name: "WeChat.exe".into(),
            exe_path: r"D:\Portable\WeChat\WeChat.exe".into(),
            guid_str: String::new(),
            hidden: false,
            version: 0,
            show_standard_tip: false,
            attention: Default::default(),
        };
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
        let mk = |key: &str, sid: &str| TrayIconEntry {
            key: key.into(),
            stable_id: sid.into(),
            owner_hwnd: 1,
            owner_pid: 0,
            u_id: 1,
            callback_msg: 0,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: sid.into(),
            exe_name: sid.into(),
            exe_path: String::new(),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
            attention: Default::default(),
        };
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
        let mk = |key: &str, sid: &str| TrayIconEntry {
            key: key.into(),
            stable_id: sid.into(),
            owner_hwnd: 1,
            owner_pid: 0,
            u_id: 1,
            callback_msg: 0,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: sid.into(),
            exe_name: sid.into(),
            exe_path: String::new(),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
            attention: Default::default(),
        };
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
        let mk = |key: &str, uid: u32, sid: &str, exe: &str| TrayIconEntry {
            key: key.into(),
            stable_id: sid.into(),
            owner_hwnd: 10,
            owner_pid: 0,
            u_id: uid,
            callback_msg: 0,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: sid.into(),
            exe_name: exe.into(),
            exe_path: format!("C:\\Apps\\{exe}"),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
            attention: Default::default(),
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
    fn overlay_clip_region_clips_bar_when_resting_even_with_magnification() {
        // 4K 200% DPI Bottom Windows11 48 DIP bar (96px bar + 112px overflow = 208px overlay)
        let resting = compute_overlay_clip_rect(
            BarStyle::Windows11,
            BarEdge::Bottom,
            0,
            2064,
            3840,
            96,
            0,
            1952,
            3840,
            208,
            2.0,
            false,
        );
        assert_eq!(
            resting,
            Some(RECT {
                left: 0,
                top: 112,
                right: 3840,
                bottom: 208,
            })
        );
        assert_eq!(
            compute_overlay_clip_rect(
                BarStyle::Windows11,
                BarEdge::Bottom,
                0,
                2064,
                3840,
                96,
                0,
                1952,
                3840,
                208,
                2.0,
                true,
            ),
            None
        );
        // FloatingDock retains shadow padding (14*2=28px) while clipping the 112px overflow headroom
        let dock_resting = compute_overlay_clip_rect(
            BarStyle::FloatingDock,
            BarEdge::Bottom,
            100,
            2048,
            1200,
            96,
            72,
            1936,
            1256,
            236,
            2.0,
            false,
        );
        assert_eq!(
            dock_resting,
            Some(RECT {
                left: 0,
                top: 84,
                right: 1256,
                bottom: 236,
            })
        );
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
    fn multimonitor_fullscreen_and_autohide_isolation_rules() {
        let mon_a = 101isize;
        let mon_b = 202isize;

        // Clicking Desktop (Progman/WorkerW) even when mapped by MonitorFromWindow to mon_a
        // must NOT suppress Z-scan on mon_a and MUST clear any summoned state on mon_a.
        assert!(should_allow_fullscreen_bg_z_scan(
            false,
            false,
            false,
            false,
            Some(mon_a),
            mon_a,
        ));
        assert!(should_allow_fullscreen_bg_z_scan(
            false,
            false,
            false,
            true,
            Some(mon_a),
            mon_a,
        ));
        assert!(!fg_summons_bar_on_monitor(false, false, Some(mon_a), mon_a));
        assert!(should_clear_fullscreen_summoned(true, true, false, false));

        // Focusing Batten chrome or native Start/QS on mon_b disables Z-scan only on mon_b,
        // keeps mon_a scanning, and clears any summoned state on mon_a.
        assert!(should_allow_fullscreen_bg_z_scan(
            true,
            false,
            false,
            true,
            Some(mon_b),
            mon_a,
        ));
        assert!(should_allow_fullscreen_bg_z_scan(
            false,
            true,
            false,
            true,
            Some(mon_b),
            mon_a,
        ));
        assert!(!should_allow_fullscreen_bg_z_scan(
            true,
            false,
            false,
            false,
            Some(mon_b),
            mon_b,
        ));
        assert!(!should_allow_fullscreen_bg_z_scan(
            false,
            true,
            false,
            false,
            Some(mon_b),
            mon_b,
        ));

        // Focusing Batten chrome or native Start/QS on mon_a disables Z-scan on mon_a and preserves summoned state.
        assert!(!should_allow_fullscreen_bg_z_scan(
            true,
            false,
            false,
            false,
            Some(mon_a),
            mon_a,
        ));
        assert!(!should_allow_fullscreen_bg_z_scan(
            false,
            true,
            false,
            false,
            Some(mon_a),
            mon_a,
        ));
        assert!(fg_summons_bar_on_monitor(true, false, Some(mon_a), mon_a));
        assert!(fg_summons_bar_on_monitor(false, true, Some(mon_a), mon_a));
        assert!(!should_clear_fullscreen_summoned(true, true, true, false));

        // Transient menu (#32768) on mon_a keeps Z-scan enabled while not summoned (e.g. player context menu),
        // and keeps bar open only when mon_a was already explicitly summoned.
        assert!(should_allow_fullscreen_bg_z_scan(
            false,
            false,
            true,
            false,
            Some(mon_a),
            mon_a,
        ));
        assert!(!should_allow_fullscreen_bg_z_scan(
            false,
            false,
            true,
            true,
            Some(mon_a),
            mon_a,
        ));
        assert!(!should_clear_fullscreen_summoned(true, true, false, true));

        // OpenFlyoutFlags::any_open_on_monitor isolates single-monitor flyouts but wakes all for Task View.
        let start_on_b = OpenFlyoutFlags {
            start: true,
            monitor_handle: Some(mon_b),
            ..Default::default()
        };
        assert!(!start_on_b.any_open_on_monitor(mon_a));
        assert!(start_on_b.any_open_on_monitor(mon_b));

        let tv_on_b = OpenFlyoutFlags {
            task_view: true,
            monitor_handle: Some(mon_b),
            ..Default::default()
        };
        assert!(tv_on_b.any_open_on_monitor(mon_a));
        assert!(tv_on_b.any_open_on_monitor(mon_b));

        let qs_unknown_mon = OpenFlyoutFlags {
            qs: true,
            monitor_handle: None,
            ..Default::default()
        };
        assert!(qs_unknown_mon.any_open_on_monitor(mon_a));
        assert!(qs_unknown_mon.any_open_on_monitor(mon_b));

        let only_clock_tick = OpenFlyoutFlags {
            clock_second_tick: true,
            monitor_handle: Some(mon_b),
            ..Default::default()
        };
        assert!(!only_clock_tick.any_open_on_monitor(mon_a));
        assert!(!only_clock_tick.any_open_on_monitor(mon_b));

        // Half-open monitor bounds prevent shared-edge bleed into adjacent monitors.
        let bounds_a = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let bounds_b_right = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        let bounds_b_below = RECT { left: 0, top: 1080, right: 1920, bottom: 2160 };

        assert!(cursor_in_auto_hide_trigger_band(
            BarEdge::Bottom,
            bounds_a,
            3,
            POINT { x: 1919, y: 1077 },
        ));
        assert!(cursor_in_auto_hide_trigger_band(
            BarEdge::Bottom,
            bounds_a,
            3,
            POINT { x: 1919, y: 1079 },
        ));
        assert!(!cursor_in_auto_hide_trigger_band(
            BarEdge::Bottom,
            bounds_a,
            3,
            POINT { x: 1920, y: 1079 },
        ));
        assert!(!cursor_in_auto_hide_trigger_band(
            BarEdge::Bottom,
            bounds_a,
            3,
            POINT { x: 500, y: 1080 },
        ));
        assert!(cursor_in_auto_hide_trigger_band(
            BarEdge::Bottom,
            bounds_b_right,
            3,
            POINT { x: 1920, y: 1079 },
        ));
        assert!(cursor_in_auto_hide_trigger_band(
            BarEdge::Top,
            bounds_b_below,
            3,
            POINT { x: 500, y: 1080 },
        ));
        assert!(cursor_in_auto_hide_trigger_band(
            BarEdge::Top,
            bounds_b_below,
            3,
            POINT { x: 500, y: 1082 },
        ));
        assert!(!cursor_in_auto_hide_trigger_band(
            BarEdge::Top,
            bounds_b_below,
            3,
            POINT { x: 500, y: 1083 },
        ));

        assert!(!cursor_in_auto_hide_keep_band(
            BarEdge::Bottom,
            bounds_a,
            1032,
            48,
            14,
            POINT { x: 1920, y: 1050 },
        ));
        assert!(!cursor_in_auto_hide_keep_band(
            BarEdge::Bottom,
            bounds_a,
            1032,
            48,
            14,
            POINT { x: 500, y: 1080 },
        ));
        assert!(cursor_in_auto_hide_keep_band(
            BarEdge::Bottom,
            bounds_a,
            1032,
            48,
            14,
            POINT { x: 1919, y: 1050 },
        ));
    }

    #[test]
    fn fullscreen_bottom_seam_cover_geometry_covers_only_1_to_2px_bottom_shrink() {
        let primary = RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2160,
        };
        let secondary_neg = RECT {
            left: -2160,
            top: -1676,
            right: 0,
            bottom: 2164,
        };

        // Focused fullscreen (0px gap): no seam cover needed.
        assert_eq!(compute_fullscreen_bottom_seam_rect(primary, primary), None);

        // Background Chromium hack (-1px bottom): exact 1px bottom cover on primary.
        let fs_bg_1px = RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2159,
        };
        assert_eq!(
            compute_fullscreen_bottom_seam_rect(fs_bg_1px, primary),
            Some(RECT {
                left: 0,
                top: 2159,
                right: 3840,
                bottom: 2160,
            })
        );

        // 2px bottom gap on negative-coordinate secondary monitor.
        let fs_sec_2px = RECT {
            left: -2160,
            top: -1676,
            right: 0,
            bottom: 2162,
        };
        assert_eq!(
            compute_fullscreen_bottom_seam_rect(fs_sec_2px, secondary_neg),
            Some(RECT {
                left: -2160,
                top: 2162,
                right: 0,
                bottom: 2164,
            })
        );

        // 3px, 48px taskbar-sized, or non-covering gaps must be rejected.
        assert_eq!(
            compute_fullscreen_bottom_seam_rect(
                RECT {
                    bottom: 2157,
                    ..primary
                },
                primary
            ),
            None
        );
        assert_eq!(
            compute_fullscreen_bottom_seam_rect(
                RECT {
                    bottom: 2112,
                    ..primary
                },
                primary
            ),
            None
        );
        assert_eq!(
            compute_fullscreen_bottom_seam_rect(
                RECT {
                    left: 100,
                    bottom: 2159,
                    ..primary
                },
                primary
            ),
            None
        );
        assert_eq!(
            compute_fullscreen_bottom_seam_rect(
                RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                primary
            ),
            None
        );
        assert_eq!(
            compute_fullscreen_bottom_seam_rect(
                fs_bg_1px,
                RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 2160,
                }
            ),
            None
        );

        // Spanning multi-monitor fullscreen clips destination seam to target monitor.
        let spanning = RECT {
            left: -1920,
            top: 0,
            right: 3840,
            bottom: 2159,
        };
        assert_eq!(
            compute_fullscreen_bottom_seam_rect(spanning, primary),
            Some(RECT {
                left: 0,
                top: 2159,
                right: 3840,
                bottom: 2160,
            })
        );

        // Source thumbnail cropping: single-monitor 1:1 & 2px gap.
        assert_eq!(
            compute_fullscreen_seam_source_rect(fs_bg_1px, primary, 3840, 2159, 1),
            Some(RECT {
                left: 0,
                top: 2158,
                right: 3840,
                bottom: 2159,
            })
        );
        assert_eq!(
            compute_fullscreen_seam_source_rect(
                RECT {
                    bottom: 2158,
                    ..primary
                },
                primary,
                3840,
                2158,
                2
            ),
            Some(RECT {
                left: 0,
                top: 2156,
                right: 3840,
                bottom: 2158,
            })
        );

        // Multi-monitor spanning source maps horizontally into monitor slice.
        assert_eq!(
            compute_fullscreen_seam_source_rect(spanning, primary, 5760, 2159, 1),
            Some(RECT {
                left: 1920,
                top: 2158,
                right: 5760,
                bottom: 2159,
            })
        );

        // Invalid dimensions or out-of-range gap return None.
        assert_eq!(
            compute_fullscreen_seam_source_rect(fs_bg_1px, primary, 0, 2159, 1),
            None
        );
        assert_eq!(
            compute_fullscreen_seam_source_rect(fs_bg_1px, primary, 3840, 0, 1),
            None
        );
        assert_eq!(
            compute_fullscreen_seam_source_rect(fs_bg_1px, primary, 3840, 2159, 0),
            None
        );
        assert_eq!(
            compute_fullscreen_seam_source_rect(fs_bg_1px, primary, 3840, 2159, 3),
            None
        );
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
    fn overlay_z_order_clamp_keeps_host_below_proxy_anchor() {
        let anchor = 0x2000isize;
        let overlay = 0x1000isize;
        assert!(should_clamp_overlay_insert_after(0, 0, anchor, overlay, false, true));
        assert!(should_clamp_overlay_insert_after(
            HWND_TOP.0 as isize,
            0,
            anchor,
            overlay,
            false,
            true
        ));
        assert!(should_clamp_overlay_insert_after(
            HWND_TOPMOST.0 as isize,
            0,
            anchor,
            overlay,
            false,
            true
        ));
        assert!(should_clamp_overlay_insert_after(
            0x3000,
            0,
            anchor,
            overlay,
            true,
            true
        ));
        assert!(!should_clamp_overlay_insert_after(
            0x3000,
            0,
            anchor,
            overlay,
            false,
            true
        ));
        assert!(!should_clamp_overlay_insert_after(
            HWND_BOTTOM.0 as isize,
            0,
            anchor,
            overlay,
            false,
            true
        ));
        assert!(!should_clamp_overlay_insert_after(
            HWND_NOTOPMOST.0 as isize,
            0,
            anchor,
            overlay,
            false,
            true
        ));
        assert!(!should_clamp_overlay_insert_after(
            HWND_TOPMOST.0 as isize,
            SWP_NOZORDER.0,
            anchor,
            overlay,
            false,
            true
        ));
        assert!(!should_clamp_overlay_insert_after(
            HWND_TOPMOST.0 as isize,
            SWP_HIDEWINDOW.0,
            anchor,
            overlay,
            false,
            true
        ));
        assert!(!should_clamp_overlay_insert_after(
            anchor,
            0,
            anchor,
            overlay,
            true,
            true
        ));
        // When overlay lost WS_EX_TOPMOST, allow HWND_TOPMOST promotion while still clamping others.
        assert!(!should_clamp_overlay_insert_after(
            HWND_TOPMOST.0 as isize,
            0,
            anchor,
            overlay,
            false,
            false
        ));
        assert!(should_clamp_overlay_insert_after(
            0,
            0,
            anchor,
            overlay,
            false,
            false
        ));
        assert!(should_clamp_overlay_insert_after(
            HWND_TOP.0 as isize,
            0,
            anchor,
            overlay,
            false,
            false
        ));
        assert!(should_clamp_overlay_insert_after(
            0x3000,
            0,
            anchor,
            overlay,
            true,
            false
        ));
    }

    fn test_live_window(hwnd: isize) -> LiveWindow {
        LiveWindow {
            hwnd,
            pid: 1000,
            process_image: r"C:\App\test.exe".into(),
            process_creation_time: 1,
            title: "Test".into(),
            exe_path: r"C:\App\test.exe".into(),
            exe_name: "test.exe".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: false,
            is_flashing: false,
        }
    }

    fn test_probe(
        hwnd: isize,
        is_iconic: bool,
        is_fg: bool,
        is_active: bool,
        mru_rank: u64,
    ) -> AppSlotWindowProbe {
        AppSlotWindowProbe {
            hwnd,
            is_iconic,
            is_fg,
            is_active,
            mru_rank,
        }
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
    fn decide_app_slot_click_target_covers_single_and_all_multi_window_modes() {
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

        // Scheme B (SmartToggle, default):
        // 1) App not foreground with 2 visible windows -> activates MRU window.
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, false, false, false, 5),
                    test_probe(20, false, false, false, 9),
                ],
                MultiWindowClickAction::SmartToggle,
                false,
                true,
                None,
            ),
            AppSlotClickPlan::Activate(20)
        );
        // 2) App not foreground with 1 visible + 1 higher-MRU iconic -> prefers visible window.
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, true, false, false, 9),
                    test_probe(20, false, false, false, 2),
                ],
                MultiWindowClickAction::SmartToggle,
                false,
                true,
                None,
            ),
            AppSlotClickPlan::Activate(20)
        );
        // 3) All iconic -> activates highest-MRU iconic window.
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, true, false, false, 3),
                    test_probe(20, true, false, false, 8),
                ],
                MultiWindowClickAction::SmartToggle,
                false,
                true,
                None,
            ),
            AppSlotClickPlan::Activate(20)
        );
        // 4) Foreground (1 visible fg + 1 iconic, or 2 visible) -> opens thumbnails immediately.
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, false, true, true, 9),
                    test_probe(20, true, false, false, 2),
                ],
                MultiWindowClickAction::SmartToggle,
                false,
                true,
                None,
            ),
            AppSlotClickPlan::ToggleThumbnails
        );
        // 5) SmartToggle in AppOverflow (allow_thumbnails = false) falls back to cycling.
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, false, true, true, 9),
                    test_probe(20, true, false, false, 2),
                ],
                MultiWindowClickAction::SmartToggle,
                false,
                false,
                None,
            ),
            AppSlotClickPlan::Activate(20)
        );

        // Scheme A (ShowThumbnails): always toggles thumbnails on taskbar slot, even if not fg.
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, true, false, false, 9),
                    test_probe(20, true, false, false, 2),
                ],
                MultiWindowClickAction::ShowThumbnails,
                false,
                true,
                None,
            ),
            AppSlotClickPlan::ToggleThumbnails
        );
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, true, false, false, 9),
                    test_probe(20, true, false, false, 2),
                ],
                MultiWindowClickAction::ShowThumbnails,
                false,
                false,
                None,
            ),
            AppSlotClickPlan::Activate(10)
        );

        // Scheme C (CycleWindows): A -> B -> C -> MinimizeAll([A, B, C]).
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, false, false, true, 9),
                    test_probe(20, false, false, false, 5),
                    test_probe(30, false, false, false, 2),
                ],
                MultiWindowClickAction::CycleWindows,
                false,
                true,
                None,
            ),
            // Does NOT jump when is_fg == false even if stale is_active == true.
            AppSlotClickPlan::Activate(10)
        );
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, false, true, true, 9),
                    test_probe(20, false, false, false, 5),
                    test_probe(30, false, false, false, 2),
                ],
                MultiWindowClickAction::CycleWindows,
                false,
                true,
                Some(&[10]),
            ),
            AppSlotClickPlan::Activate(20)
        );
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, false, false, false, 5),
                    test_probe(20, false, true, true, 9),
                    test_probe(30, false, false, false, 2),
                ],
                MultiWindowClickAction::CycleWindows,
                false,
                true,
                Some(&[10, 20]),
            ),
            AppSlotClickPlan::Activate(30)
        );
        assert_eq!(
            decide_app_slot_click_target_ex(
                &[
                    test_probe(10, false, false, false, 5),
                    test_probe(20, false, false, false, 2),
                    test_probe(30, false, true, true, 9),
                ],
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
                &[
                    test_probe(10, false, true, true, 9),
                    test_probe(20, true, false, false, 2),
                ],
                MultiWindowClickAction::CycleWindows,
                false,
                true,
                None,
            ),
            AppSlotClickPlan::Activate(20)
        );

        // Ctrl+Click in all modes cycles without opening thumbnails or minimizing all.
        for mode in [
            MultiWindowClickAction::SmartToggle,
            MultiWindowClickAction::ShowThumbnails,
            MultiWindowClickAction::CycleWindows,
        ] {
            assert_eq!(
                decide_app_slot_click_target_ex(
                    &[
                        test_probe(10, false, false, false, 2),
                        test_probe(20, false, true, true, 9),
                        test_probe(30, false, false, false, 5),
                    ],
                    mode,
                    true,
                    true,
                    Some(&[10, 20, 30]),
                ),
                AppSlotClickPlan::Activate(30)
            );
            assert_eq!(
                decide_app_slot_click_target_ex(
                    &[
                        test_probe(10, false, false, false, 2),
                        test_probe(20, false, false, false, 9),
                    ],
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
    fn bar_geometry_omits_animation_padding_and_keeps_dock_shadow() {
        let mon = MonitorDesc {
            handle: 1,
            bounds: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
            dpi: 144,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 60,
        };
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

        let mon = MonitorDesc {
            handle: 1,
            bounds: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 120,
        };
        let mut cfg = Config::default();
        cfg.bar_style = BarStyle::FloatingDock;
        cfg.dock_margin = 14.0;
        let geom = compute_bar_geometry(&mon, &cfg, Some(640.0), false);
        assert_eq!(1080 - (geom.bar_y + geom.bar_h), 14);
    }

    #[test]
    fn pure_visual_config_change_filter_is_exact() {
        let base = Config::default();
        let mut visual = base.clone();
        visual.material = BackdropMaterial::LiquidGlass;
        visual.glass_opacity = 0.0;
        visual.glass_blur = 0.92;
        visual.glass_refraction = 0.15;
        visual.glass_tint = crate::config::GlassTintPreset::CoolBlue;
        visual.liquid_specular = !base.liquid_specular;
        visual.mica_tint_strength = 0.62;
        visual.solid_color_preset = crate::config::SolidColorPreset::Midnight;
        visual.dock_shadow_strength = 0.85;
        visual.dock_highlight_strength = 0.25;
        assert!(super::is_pure_visual_config_change(&base, &visual));

        let mut geo = base.clone();
        geo.bar_height = base.bar_height + 4;
        assert!(!super::is_pure_visual_config_change(&base, &geo));

        let mut style = base.clone();
        style.bar_style = BarStyle::FloatingDock;
        assert!(!super::is_pure_visual_config_change(&base, &style));

        let mut align = base.clone();
        align.icon_align = IconAlign::Left;
        assert!(!super::is_pure_visual_config_change(&base, &align));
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
    fn overlay_wndproc_forwards_ime_updated_and_fg_messages() {
        assert!(should_forward_overlay_wndproc_message(WM_APP_IME_UPDATED, 0, 0));
        assert!(should_forward_overlay_wndproc_message(WM_APP_FG_CHANGED, 0, 0));
        assert!(should_forward_overlay_wndproc_message(WM_APP_FS_STATE_HINT, 0, 0));
        assert!(should_forward_overlay_wndproc_message(WM_APP_DEFERRED_REBUILD, 0, 0));
        assert!(should_forward_overlay_wndproc_message(crate::taskbar::WM_APP_ICON_CACHE_READY, 0, 0));
        assert!(!should_forward_overlay_wndproc_message(WM_APP + 99, 0, 0));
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
    fn control_plate_style_adapts_by_material_theme_and_segment_luminance() {
        let dark_seg = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::LiquidGlass,
            false,
            Some(0.15),
        );
        let light_seg = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::LiquidGlass,
            false,
            Some(0.85),
        );
        // Dark wallpaper segment uses luminous white specular rim; light segment uses frosted card + dark rim.
        assert!(dark_seg.hover_border.r > 0.9 && dark_seg.hover_fill.a < 0.2);
        assert!(light_seg.hover_fill.a > 0.45 && light_seg.hover_border.r < 0.1);

        // Solid material follows light/dark theme cleanly, unaffected by wallpaper segment luma.
        let solid_light = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::Solid,
            false,
            Some(0.10),
        );
        let solid_dark = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::Solid,
            true,
            Some(0.90),
        );
        assert!(solid_light.hover_fill.r < 0.1);
        assert!(solid_dark.hover_fill.r > 0.9);

        // Mica light mode elevates with crisp light card + dark hairline border.
        let mica_light = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::Mica,
            false,
            None,
        );
        assert!(mica_light.hover_fill.r > 0.9 && mica_light.hover_fill.a > 0.6);
        assert!(mica_light.hover_border.r < 0.1 && mica_light.hover_border.a > 0.05);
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
    fn bar_ink_palette_adapts_to_dark_glass_and_respects_hysteresis() {
        // Light theme + LiquidGlass over black or mid-dark gray backdrop -> light ink (dark_backdrop=true)
        let dark_bg_ink = compute_bar_ink_palette(
            BackdropMaterial::LiquidGlass,
            false,
            Some(0.08),
            false,
        );
        assert!(dark_bg_ink.dark_backdrop);
        assert!(dark_bg_ink.text_primary.r > 0.9);
        assert!(dark_bg_ink.border.r > 0.9);

        let gray_bg_ink = compute_bar_ink_palette(
            BackdropMaterial::LiquidGlass,
            false,
            Some(0.45),
            false,
        );
        assert!(gray_bg_ink.dark_backdrop);
        assert!(gray_bg_ink.text_primary.r > 0.9);

        // Light theme + LiquidGlass over bright backdrop -> dark ink (dark_backdrop=false)
        let light_bg_ink = compute_bar_ink_palette(
            BackdropMaterial::LiquidGlass,
            false,
            Some(0.88),
            true,
        );
        assert!(!light_bg_ink.dark_backdrop);
        assert!(light_bg_ink.text_primary.r < 0.2);

        // Deadband hysteresis (0.50..=0.58) preserves previous polarity
        assert!(resolve_bar_dark_backdrop(BackdropMaterial::LiquidGlass, false, Some(0.54), true));
        assert!(!resolve_bar_dark_backdrop(BackdropMaterial::LiquidGlass, false, Some(0.54), false));

        // Solid material strictly follows theme_dark regardless of sampled luminance
        assert!(!resolve_bar_dark_backdrop(BackdropMaterial::Solid, false, Some(0.05), true));
        assert!(resolve_bar_dark_backdrop(BackdropMaterial::Solid, true, Some(0.95), false));
    }

    #[test]
    fn backdrop_strip_redraws_on_visible_drift_or_contrast_threshold_crossings() {
        assert!(!backdrop_strip_changed(&[0.10, 0.90], &[0.10, 0.90], 0.0, 0.0));
        assert!(!backdrop_strip_changed(&[0.52], &[0.54], 0.0, 0.0));
        assert!(backdrop_strip_changed(&[0.52], &[0.57], 0.0, 0.0));
        assert!(backdrop_strip_changed(&[0.51], &[0.49], 0.0, 0.0));
        assert!(backdrop_strip_changed(&[0.57], &[0.59], 0.0, 0.0));
        assert!(!backdrop_strip_changed(&[0.57], &[0.59], 0.0, 0.5));
    }

    #[test]
    fn bar_segment_dark_strip_keeps_mid_dark_glass_coherent_and_preserves_true_splits() {
        const N: usize = crate::render::LIVE_BAR_LUMA_COLS;

        // 1. Screenshot reproduction: Light theme (prev=false) over mid-dark gray glass [0.42..0.48]
        // must keep all right-side controls (monitor, chevron, IME, QS, clock, bell) white.
        let mut gray_strip = [0.43f32; N];
        for (i, v) in gray_strip.iter_mut().enumerate().skip(20) {
            *v = match i {
                25 => 0.46,
                26 => 0.48,
                27 => 0.45,
                30 | 31 => 0.44,
                _ => 0.43,
            };
        }
        let prev_light = [false; N];
        let resolved_gray = resolve_bar_segment_dark_strip(
            BackdropMaterial::LiquidGlass,
            false,
            Some(&gray_strip),
            &prev_light,
        );
        assert!(resolved_gray.iter().all(|&d| d), "expected all columns dark_backdrop=true: {resolved_gray:?}");

        // 2. Boundary propagation: dark-leaning glass (0.48) next to deadband (0.51..0.52)
        // must propagate white ink across adjacent controls instead of splitting white + black.
        let mut boundary_strip = [0.48f32; N];
        for v in boundary_strip.iter_mut().skip(25) {
            *v = 0.52;
        }
        let resolved_boundary = resolve_bar_segment_dark_strip(
            BackdropMaterial::LiquidGlass,
            false,
            Some(&boundary_strip),
            &prev_light,
        );
        assert!(resolved_boundary[20..].iter().all(|&d| d), "expected coherent propagation across deadband: {resolved_boundary:?}");

        // 3. Stale split prev_dark history over a uniform deadband strip (0.53) must unify.
        let uniform_mid = [0.53f32; N];
        let mut stale_split = [false; N];
        stale_split[..20].fill(true);
        let resolved_unified = resolve_bar_segment_dark_strip(
            BackdropMaterial::LiquidGlass,
            false,
            Some(&uniform_mid),
            &stale_split,
        );
        assert!(
            resolved_unified.iter().all(|&d| d == resolved_unified[0]),
            "expected uniform mid-gray strip to unify polarity: {resolved_unified:?}"
        );

        // 4. Genuine split (dark left half 0.08, bright right half 0.90) must stay split.
        let mut split_strip = [0.08f32; N];
        split_strip[16..].fill(0.90);
        let resolved_split = resolve_bar_segment_dark_strip(
            BackdropMaterial::LiquidGlass,
            false,
            Some(&split_strip),
            &prev_light,
        );
        assert!(sample_segment_dark_backdrop(&resolved_split, Some(&split_strip), BackdropMaterial::LiquidGlass, false, 0.05, 0.35));
        assert!(!sample_segment_dark_backdrop(&resolved_split, Some(&split_strip), BackdropMaterial::LiquidGlass, false, 0.65, 0.95));

        // 5. Isolated 1-column spike inside a uniform dark-gray strip must not flip that column.
        let mut spike_strip = [0.45f32; N];
        spike_strip[26] = 0.85;
        let resolved_spike = resolve_bar_segment_dark_strip(
            BackdropMaterial::LiquidGlass,
            false,
            Some(&spike_strip),
            &prev_light,
        );
        assert!(resolved_spike[26], "expected isolated 1-column spike to be smoothed out: {resolved_spike:?}");
    }

    #[test]
    fn live_bar_sample_rect_avoids_borders_controls_and_dock_corners() {
        let win11 = compute_live_bar_sample_rect(0, 2064, 3840, 96, 2.0, BarEdge::Bottom, BarStyle::Windows11, 24.0)
            .expect("valid win11 sample rect");
        assert!(win11.0 >= 4 && win11.2 <= 3832);
        // Strip sits on bottom screen-edge glass margin (2064 + 92..95), below running dots and away from top window blur bleed
        assert!(win11.1 >= 2064 + 92 && win11.1 + win11.3 <= 2064 + 95);

        let dock_top = compute_live_bar_sample_rect(400, 12, 1000, 96, 2.0, BarEdge::Top, BarStyle::FloatingDock, 24.0)
            .expect("valid dock sample rect");
        assert!(dock_top.0 > 420 && dock_top.2 < 960);
        // On top edge, strip sits on top screen-edge glass margin (12 + 1..4), above top running dots and away from bottom blur bleed
        assert!(dock_top.1 >= 12 + 1 && dock_top.1 + dock_top.3 <= 12 + 4);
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
    fn auto_hide_band_margin_expands_for_magnified_hover() {
        let normal = compute_auto_hide_band_margin_px(48, 1.0, true, 1.6, false);
        let zoomed = compute_auto_hide_band_margin_px(48, 1.0, true, 1.6, true);
        let mag_off = compute_auto_hide_band_margin_px(48, 1.0, false, 1.6, true);
        assert_eq!(normal, 14);
        assert_eq!(mag_off, 14);
        assert!(zoomed >= normal + 20);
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
    fn overlay_clip_rects_ignores_in_bar_bounce_and_tightly_bounds_protrusions() {
        let base_rc = compute_overlay_clip_rect(
            BarStyle::Windows11,
            BarEdge::Bottom,
            0,
            2064,
            3840,
            96,
            0,
            1936,
            3840,
            224,
            2.0,
            false,
        )
        .expect("base clip rect");
        assert_eq!(
            base_rc,
            RECT {
                left: 0,
                top: 128,
                right: 3840,
                bottom: 224,
            }
        );

        // A notification icon bounce staying inside the 48 DIP bar (bar_top = 64 DIP) adds zero protrusions
        let in_bar_bounce = D2D_RECT_F {
            left: 300.0,
            top: 66.0,
            right: 328.0,
            bottom: 94.0,
        };
        assert_eq!(
            collect_protruding_rect(base_rc, in_bar_bounce, 2.0, 2.0, 3840, 224),
            None
        );
        let idle_only = compute_overlay_clip_rects(Some(base_rc), &[], &[], 3840, 224).unwrap();
        assert_eq!(idle_only, vec![base_rc]);

        // Magnified icon around x=400 DIP + tooltip around x=1800 DIP yield tight rects, leaving x=1200 y=40 click-through
        let mag_icon = collect_protruding_rect(
            base_rc,
            D2D_RECT_F {
                left: 380.0,
                top: 40.0,
                right: 440.0,
                bottom: 100.0,
            },
            2.0,
            2.0,
            3840,
            224,
        )
        .expect("magnified icon protrudes");
        let tip = collect_protruding_rect(
            base_rc,
            D2D_RECT_F {
                left: 1740.0,
                top: 32.0,
                right: 1860.0,
                bottom: 63.0,
            },
            2.0,
            2.0,
            3840,
            224,
        )
        .expect("tooltip protrudes");
        let region = compute_overlay_clip_rects(Some(base_rc), &[mag_icon], &[tip], 3840, 224)
            .expect("multi-rect clip region");
        assert_eq!(region.len(), 3);
        let point_in_region = |x: i32, y: i32| {
            region
                .iter()
                .any(|rc| x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom)
        };
        assert!(!point_in_region(1200, 40));
        assert!(point_in_region(820, 100));
        assert!(point_in_region(3550, 90));
    }

    #[test]
    fn plan_overlay_clip_region_avoids_churn_during_hover_and_tightens_on_leave() {
        let base_rc = RECT {
            left: 0,
            top: 128,
            right: 3840,
            bottom: 224,
        };
        let lane_px = Some((600, 2600));
        let mag1 = RECT {
            left: 900,
            top: 48,
            right: 1020,
            bottom: 132,
        };
        let mag2 = RECT {
            left: 1120,
            top: 32,
            right: 1260,
            bottom: 132,
        };

        // 1. Entering hover with a protruding icon expands once to the app-lane headroom envelope.
        let (applied, was_env) = plan_overlay_clip_region(
            Some(&Some(vec![base_rc])),
            false,
            Some(base_rc),
            &[mag1],
            &[],
            lane_px,
            BarEdge::Bottom,
            3840,
            224,
            true,
        )
        .expect("hover entry should expand once");
        assert!(was_env);
        let applied_opt = Some(applied);

        // 2. Subsequent hover frames with growing/moving icons inside the app lane require zero SetWindowRgn calls.
        assert!(
            plan_overlay_clip_region(
                applied_opt.as_ref(),
                was_env,
                Some(base_rc),
                &[mag2],
                &[],
                lane_px,
                BarEdge::Bottom,
                3840,
                224,
                true,
            )
            .is_none()
        );

        // 3. Leaving hover while icons are still shrinking back tightens immediately to leave unrelated headroom click-through.
        let (tightened, tight_env) = plan_overlay_clip_region(
            applied_opt.as_ref(),
            was_env,
            Some(base_rc),
            &[mag2],
            &[],
            lane_px,
            BarEdge::Bottom,
            3840,
            224,
            false,
        )
        .expect("mouse leave should tighten immediately");
        assert!(!tight_env);
        let tight_rects = tightened.as_ref().unwrap();
        assert!(!tight_rects.iter().any(|r| 700 >= r.left && 700 < r.right && 40 >= r.top && 40 < r.bottom));

        // 4. Shrinking inside the tightened padded rect requires zero further SetWindowRgn calls.
        let smaller = RECT {
            left: 1130,
            top: 72,
            right: 1250,
            bottom: 132,
        };
        assert!(
            plan_overlay_clip_region(
                Some(&tightened),
                tight_env,
                Some(base_rc),
                &[smaller],
                &[],
                lane_px,
                BarEdge::Bottom,
                3840,
                224,
                false,
            )
            .is_none()
        );

        // 5. Settled idle tightens to [base_rc] once and then stays quiet.
        let (idle, idle_env) = plan_overlay_clip_region(
            Some(&tightened),
            tight_env,
            Some(base_rc),
            &[],
            &[],
            lane_px,
            BarEdge::Bottom,
            3840,
            224,
            false,
        )
        .expect("settle should restore base clip rect");
        assert!(!idle_env);
        assert_eq!(idle.as_deref(), Some(&[base_rc][..]));
        assert!(
            plan_overlay_clip_region(
                Some(&idle),
                idle_env,
                Some(base_rc),
                &[],
                &[],
                lane_px,
                BarEdge::Bottom,
                3840,
                224,
                false,
            )
            .is_none()
        );
    }

    #[test]
    fn overlay_clip_region_expands_before_present_and_tightens_after() {
        let base_rc = RECT {
            left: 0,
            top: 128,
            right: 3840,
            bottom: 224,
        };
        let env_rc = RECT {
            left: 600,
            top: 0,
            right: 2600,
            bottom: 224,
        };
        let icon_inside_env = RECT {
            left: 900,
            top: 40,
            right: 1020,
            bottom: 132,
        };
        let tip_outside_env = RECT {
            left: 3000,
            top: 32,
            right: 3260,
            bottom: 84,
        };

        assert!(overlay_clip_region_needs_expand_before_present(
            None,
            Some(base_rc),
            &[],
            &[],
            3840,
            224,
        ));
        assert!(!overlay_clip_region_needs_expand_before_present(
            Some(&None),
            Some(base_rc),
            &[icon_inside_env],
            &[],
            3840,
            224,
        ));
        assert!(!overlay_clip_region_needs_expand_before_present(
            Some(&Some(vec![base_rc])),
            Some(base_rc),
            &[],
            &[],
            3840,
            224,
        ));
        assert!(overlay_clip_region_needs_expand_before_present(
            Some(&Some(vec![base_rc])),
            Some(base_rc),
            &[icon_inside_env],
            &[],
            3840,
            224,
        ));
        assert!(!overlay_clip_region_needs_expand_before_present(
            Some(&Some(vec![base_rc, env_rc])),
            Some(base_rc),
            &[icon_inside_env],
            &[],
            3840,
            224,
        ));
        assert!(overlay_clip_region_needs_expand_before_present(
            Some(&Some(vec![base_rc, env_rc])),
            Some(base_rc),
            &[icon_inside_env],
            &[tip_outside_env],
            3840,
            224,
        ));
        assert!(!overlay_clip_region_needs_expand_before_present(
            Some(&Some(vec![base_rc, env_rc])),
            Some(base_rc),
            &[],
            &[],
            3840,
            224,
        ));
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

#[cfg(test)]
mod control_plate_tests {
    use super::*;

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

    #[test]
    fn overlay_wndproc_forwards_dwm_composition_changed() {
        assert!(should_forward_overlay_wndproc_message(
            WM_DWMCOMPOSITIONCHANGED_MSG,
            0,
            0,
        ));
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
        let m1 = MonitorDesc {
            handle: 1,
            bounds: RECT { left: 0, top: 0, right: 3840, bottom: 2160 },
            dpi: 192,
            is_primary: true,
            device_name: "\\\\.\\DISPLAY1".into(),
            refresh_hz: 120,
        };
        let m2 = MonitorDesc {
            handle: 2,
            bounds: RECT { left: 3840, top: 0, right: 6000, bottom: 3840 },
            dpi: 192,
            is_primary: false,
            device_name: "\\\\.\\DISPLAY2".into(),
            refresh_hz: 120,
        };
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
        let m1 = MonitorDesc {
            handle: 101,
            bounds: RECT { left: 0, top: 0, right: 2560, bottom: 1600 },
            dpi: 192,
            is_primary: true,
            device_name: "\\\\.\\DISPLAY1".into(),
            refresh_hz: 165,
        };
        let m2 = MonitorDesc {
            handle: 202,
            bounds: RECT { left: 2560, top: 0, right: 4720, bottom: 3840 },
            dpi: 192,
            is_primary: false,
            device_name: "\\\\.\\DISPLAY2".into(),
            refresh_hz: 120,
        };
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

    #[test]
    fn vertical_left_right_geometry_clip_autohide_and_thumb_corridor_work() {
        let mon = MonitorDesc {
            handle: 11,
            bounds: RECT { left: 0, top: 0, right: 2560, bottom: 1440 },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 144,
        };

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
}
