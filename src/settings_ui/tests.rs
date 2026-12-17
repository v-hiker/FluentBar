    use super::*;

    #[test]
    fn slider_lookup_by_action_survives_dynamic_hit_list_shifts() {
        let slider_rect = HitRect::new(20.0, 120.0, 220.0, 24.0);
        let toggle_rect = HitRect::new(20.0, 150.0, 220.0, 36.0);

        // Before crossing default: [ResetOpacity, OpacitySlider, ToggleLiquidSpecular]
        let hits_with_reset = vec![
            HitItem {
                semantics: None,
                rect: HitRect::new(160.0, 99.0, 20.0, 20.0),
                act: SettingAct::ResetOpacity,
                is_slider: false,
            },
            HitItem {
                semantics: None,
                rect: slider_rect,
                act: SettingAct::Opacity,
                is_slider: true,
            },
            HitItem {
                semantics: None,
                rect: toggle_rect,
                act: SettingAct::ToggleLiquidSpecular,
                is_slider: false,
            },
        ];
        // When crossing default (ResetOpacity disappears): index 1 becomes ToggleLiquidSpecular!
        let hits_without_reset = vec![
            HitItem {
                semantics: None,
                rect: slider_rect,
                act: SettingAct::Opacity,
                is_slider: true,
            },
            HitItem {
                semantics: None,
                rect: toggle_rect,
                act: SettingAct::ToggleLiquidSpecular,
                is_slider: false,
            },
        ];

        assert_eq!(hits_with_reset[1].act, SettingAct::Opacity);
        assert_eq!(hits_without_reset[1].act, SettingAct::ToggleLiquidSpecular);
        let found = SettingsWindow::find_slider_hit(&hits_without_reset, &SettingAct::Opacity)
            .expect("slider should still be found by action identity");
        assert!(found.is_slider);
        assert_eq!(found.rect.y, slider_rect.y);
    }

    #[test]
    fn topology_rects_do_not_overlap_on_mixed_landscape_portrait_monitors() {
        let monitors = vec![
            MonitorDesc {
                handle: 1,
                bounds: RECT { left: 0, top: 0, right: 3840, bottom: 2160 },
                dpi: 192,
                is_primary: true,
                device_name: "DISPLAY1".into(),
                refresh_hz: 119,
            },
            MonitorDesc {
                handle: 2,
                bounds: RECT { left: 3840, top: -840, right: 6000, bottom: 3000 },
                dpi: 192,
                is_primary: false,
                device_name: "DISPLAY2".into(),
                refresh_hz: 119,
            },
        ];
        let rects = SettingsWindow::compute_topology_monitor_rects(&monitors, 16.0, 50.0, 768.0, 152.0);
        assert_eq!(rects.len(), 2);
        let (x0, _y0, w0, _h0) = rects[0];
        let (x1, _y1, _w1, _h1) = rects[1];
        assert!(
            x0 + w0 < x1,
            "monitor boxes overlapped: first right={} >= second left={}",
            x0 + w0,
            x1
        );
    }

    #[test]
    fn proportional_seg_widths_preserve_sum_and_allocate_more_to_wider_labels() {
        let widths = SettingsWindow::compute_proportional_seg_widths(&[80.0, 160.0, 90.0], 400.0, 2.0);
        assert_eq!(widths.len(), 3);
        let sum: f32 = widths.iter().sum();
        assert!((sum - 396.0).abs() < 0.01);
        assert!(widths[1] > widths[0] * 1.4);
    }

    #[test]
    fn dropdown_popup_rect_opens_below_and_flips_above_near_bottom() {
        let trigger_top = HitRect::new(600.0, 120.0, 220.0, 34.0);
        let pop_below = SettingsWindow::compute_dropdown_popup_rect(trigger_top, 4, 1220.0, 790.0);
        assert!(pop_below.y > trigger_top.y);
        assert!((pop_below.x - 600.0).abs() < 0.01);

        let trigger_bottom = HitRect::new(600.0, 730.0, 220.0, 34.0);
        let pop_above = SettingsWindow::compute_dropdown_popup_rect(trigger_bottom, 5, 1220.0, 790.0);
        assert!(pop_above.y + pop_above.h <= trigger_bottom.y);
        assert!(pop_above.y >= HEADER_H + 4.0);
    }

    #[test]
    fn clock_format_supports_mmm_and_zhou_e_tokens() {
        let st = windows::Win32::Foundation::SYSTEMTIME {
            wYear: 2026,
            wMonth: 11,
            wDayOfWeek: 6,
            wDay: 28,
            wHour: 14,
            wMinute: 5,
            wSecond: 9,
            wMilliseconds: 0,
        };
        let zh = format_clock_string("yyyy年M月d日 周E", &st, Lang::ZhCn);
        assert_eq!(zh, "2026年11月28日 周六");
        let en = format_clock_string("MMM d, ddd", &st, Lang::EnUs);
        assert_eq!(en, "Nov 28, Sat");
    }

    #[test]
    fn dock_preview_slots_never_exceed_tray_clip_at_900_or_1220() {
        for win_w in [569.0f32, 640.0f32, 900.0f32, 1220.0f32] {
            let center_w = (win_w - NAV_W - if win_w >= 1040.0 { INSPECTOR_W } else { 0.0 }).max(200.0);
            let w = (center_w - 56.0).min(720.0).max(300.0);
            let scales = vec![1.1, 1.35, 2.0, 1.35, 1.1, 1.0];
            let bounces = vec![0.0; 6];
            let tray_w = 132.0f32;
            let bar_x = 14.0f32;
            let bar_w = w - 28.0;
            let origin_x = bar_x + 76.0;
            let clip_right = (bar_x + bar_w - tray_w - 8.0).max(origin_x + 40.0).min(w - 4.0);
            let mut slots = compute_dock_slots(&scales, &bounces, 24.0, 8.0, origin_x, 60.0, 44.0, 0.0, true);
            SettingsWindow::constrain_preview_slots(&mut slots, origin_x.max(bar_x + 6.0), clip_right);
            for (i, sl) in slots.iter().enumerate() {
                let hit_w = (sl.hit_rect.right - sl.hit_rect.left).max(1) as f32;
                let hit_right = sl.hit_rect.left as f32 + hit_w;
                assert!(
                    hit_right <= clip_right,
                    "win_w={win_w} slot {i} hit_right {} exceeded clip_right {}",
                    hit_right,
                    clip_right
                );
                assert!(
                    (sl.hit_rect.left as f32) >= origin_x.max(bar_x + 6.0),
                    "win_w={win_w} slot {i} left {} below left_limit",
                    sl.hit_rect.left
                );
            }
        }
    }

    #[test]
    fn topology_tiny_screens_stacked_with_giant_screens_never_overlap() {
        let monitors = vec![
            MonitorDesc {
                handle: 1,
                bounds: RECT { left: 0, top: 0, right: 640, bottom: 480 },
                dpi: 96,
                is_primary: true,
                device_name: "T1".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 2,
                bounds: RECT { left: 0, top: 480, right: 640, bottom: 960 },
                dpi: 96,
                is_primary: false,
                device_name: "T2".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 3,
                bounds: RECT { left: 640, top: -3000, right: 4960, bottom: 4680 },
                dpi: 192,
                is_primary: false,
                device_name: "G1".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 4,
                bounds: RECT { left: 4960, top: -3000, right: 9280, bottom: 4680 },
                dpi: 192,
                is_primary: false,
                device_name: "G2".into(),
                refresh_hz: 60,
            },
        ];
        let area = (16.0f32, 50.0f32, 768.0f32, 152.0f32);
        let rects = SettingsWindow::compute_topology_monitor_rects(&monitors, area.0, area.1, area.2, area.3);
        let mut combined: Vec<(f32, f32, f32, f32)> = rects.clone();
        let ext_in: Vec<(usize, f32, f32, f32, f32, bool)> = rects
            .iter()
            .enumerate()
            .filter(|(_, &(_, _, rw, rh))| rw < 16.0 || rh < 16.0)
            .map(|(mi, &(rx, ry, rw, rh))| (mi, rx, ry, rw, rh, mi == 0))
            .collect();
        let (badges, badge_overflow) = SettingsWindow::compute_topology_external_badges(&ext_in, &rects, area);
        assert_eq!(badge_overflow, 0);
        for (_, bx, by, bw, bh, _) in badges {
            combined.push((bx, by, bw, bh));
        }
        for i in 0..combined.len() {
            for j in (i + 1)..combined.len() {
                let (ax, ay, aw, ah) = combined[i];
                let (bx, by, bw, bh) = combined[j];
                let overlap_x = ax < bx + bw && ax + aw > bx;
                let overlap_y = ay < by + bh && ay + ah > by;
                assert!(
                    !(overlap_x && overlap_y),
                    "combined[{i}]={:?} and combined[{j}]={:?} overlapped",
                    combined[i],
                    combined[j]
                );
            }
        }

        // Sandwiched tiny screens between two 7680x4320 monitors in a 760 DIP card
        let sandwiched = vec![
            MonitorDesc {
                handle: 1,
                bounds: RECT { left: 0, top: 0, right: 7680, bottom: 4320 },
                dpi: 192,
                is_primary: true,
                device_name: "L".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 2,
                bounds: RECT { left: 7680, top: 536, right: 8320, bottom: 1016 },
                dpi: 96,
                is_primary: false,
                device_name: "T1".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 3,
                bounds: RECT { left: 7680, top: 1016, right: 8320, bottom: 1496 },
                dpi: 96,
                is_primary: false,
                device_name: "T2".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 4,
                bounds: RECT { left: 8320, top: 0, right: 16000, bottom: 4320 },
                dpi: 192,
                is_primary: false,
                device_name: "R".into(),
                refresh_hz: 60,
            },
        ];
        let s_area = (16.0f32, 50.0f32, 728.0f32, 152.0f32);
        let s_rects = SettingsWindow::compute_topology_monitor_rects(&sandwiched, s_area.0, s_area.1, s_area.2, s_area.3);
        let s_ext: Vec<(usize, f32, f32, f32, f32, bool)> = s_rects
            .iter()
            .enumerate()
            .filter(|(_, &(_, _, rw, rh))| rw < 16.0 || rh < 16.0)
            .map(|(mi, &(rx, ry, rw, rh))| (mi, rx, ry, rw, rh, mi == 0))
            .collect();
        let (s_badges, s_overflow) = SettingsWindow::compute_topology_external_badges(&s_ext, &s_rects, s_area);
        assert_eq!(s_overflow, 0);
        let mut s_all = s_rects;
        for (_, bx, by, bw, bh, _) in s_badges {
            s_all.push((bx, by, bw, bh));
        }
        for i in 0..s_all.len() {
            for j in (i + 1)..s_all.len() {
                let (ax, ay, aw, ah) = s_all[i];
                let (bx, by, bw, bh) = s_all[j];
                let overlap_x = ax < bx + bw && ax + aw > bx;
                let overlap_y = ay < by + bh && ay + ah > by;
                assert!(
                    !(overlap_x && overlap_y),
                    "sandwiched[{i}]={:?} and sandwiched[{j}]={:?} overlapped",
                    s_all[i],
                    s_all[j]
                );
            }
        }
    }

    #[test]
    fn small_workarea_fit_never_exceeds_bounds() {
        let (fw, fh) = SettingsWindow::fit_size_in_work_px(640, 480, 2.25);
        assert!(fw <= 640 && fw > 0);
        assert!(fh <= 480 && fh > 0);
        let w_log = ((fw as f32) / 2.25).floor().max(1.0) as i32;
        let h_log = ((fh as f32) / 2.25).floor().max(1.0) as i32;
        assert!(w_log as f32 * 2.25 <= 640.0);
        assert!(h_log as f32 * 2.25 <= 480.0);
    }

    #[test]
    fn topology_external_badges_zero_overlap_on_23_monitor_stress() {
        let mut mons = vec![
            MonitorDesc { handle: 1, bounds: RECT { left: 0, top: 0, right: 7680, bottom: 4320 }, dpi: 192, is_primary: true, device_name: "L0".into(), refresh_hz: 60 },
            MonitorDesc { handle: 2, bounds: RECT { left: 0, top: 4320, right: 7680, bottom: 8640 }, dpi: 192, is_primary: false, device_name: "L1".into(), refresh_hz: 60 },
            MonitorDesc { handle: 3, bounds: RECT { left: 8960, top: 0, right: 16640, bottom: 4320 }, dpi: 192, is_primary: false, device_name: "R0".into(), refresh_hz: 60 },
            MonitorDesc { handle: 4, bounds: RECT { left: 8960, top: 4320, right: 16640, bottom: 8640 }, dpi: 192, is_primary: false, device_name: "R1".into(), refresh_hz: 60 },
        ];
        for i in 0..19 {
            let col = i % 2;
            let row = i / 2;
            let x = 7680 + col * 640;
            let y = row * 480;
            mons.push(MonitorDesc {
                handle: (5 + i) as isize,
                bounds: RECT { left: x, top: y, right: x + 640, bottom: y + 480 },
                dpi: 96,
                is_primary: false,
                device_name: format!("S{i}"),
                refresh_hz: 60,
            });
        }
        let area = (16.0f32, 50.0f32, 281.0f32, 152.0f32);
        let rects = SettingsWindow::compute_topology_monitor_rects(&mons, area.0, area.1, area.2, area.3);
        let ext: Vec<(usize, f32, f32, f32, f32, bool)> = rects
            .iter()
            .enumerate()
            .filter(|(_, &(_, _, rw, rh))| rw < 16.0 || rh < 16.0)
            .map(|(mi, &(rx, ry, rw, rh))| (mi, rx, ry, rw, rh, mi == 0))
            .collect();
        let (badges, overflow) = SettingsWindow::compute_topology_external_badges(&ext, &rects, area);
        assert_eq!(overflow, 0);
        assert_eq!(badges.len(), ext.len());
        let mut all = rects;
        for (_, bx, by, bw, bh, _) in badges {
            assert!(bx >= area.0 && bx + bw <= area.0 + area.2);
            assert!(by >= area.1 && by + bh <= area.1 + area.3);
            all.push((bx, by, bw, bh));
        }
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                let (ax, ay, aw, ah) = all[i];
                let (bx, by, bw, bh) = all[j];
                let overlap_x = ax < bx + bw && ax + aw > bx;
                let overlap_y = ay < by + bh && ay + ah > by;
                assert!(!(overlap_x && overlap_y), "stress[{i}]={:?} and stress[{j}]={:?} overlapped", all[i], all[j]);
            }
        }
    }

    #[test]
    fn compact_252x181_layout_keeps_usable_center_and_nav() {
        let nav_w = NavigationLayout::default().width(252.0, 0.0);
        assert!(nav_w <= 48.0 && nav_w >= 40.0);
        let center_w = (252.0 - nav_w).max(120.0);
        assert!(center_w >= 204.0);
        let (stage_x, stage_w) = SettingsWindow::compute_stage_geom(nav_w, center_w, true);
        assert!(stage_x >= nav_w);
        assert!(stage_w <= center_w);
        let r_min_x = 252.0f32 - 46.0 * 3.0;
        let hdr_drag_max_x = (r_min_x - 10.0).max(48.0f32.min(r_min_x));
        assert!(hdr_drag_max_x >= 48.0);
    }

    #[test]
    fn clip_hits_x_prevents_center_hitboxes_leaking_into_nav() {
        let mut hits = vec![
            HitItem {
                semantics: None,
                rect: HitRect::new(10.0, 60.0, 28.0, 26.0),
                act: SettingAct::Tab(SettingsTab::Material),
                is_slider: false,
            },
            HitItem {
                semantics: None,
                rect: HitRect::new(0.0, 60.0, 90.0, 50.0),
                act: SettingAct::Material(BackdropMaterial::Mica),
                is_slider: false,
            },
        ];
        SettingsWindow::clip_hits_x(&mut hits, 1, 48.0, 252.0);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].rect.contains(24.0, 70.0));
        assert!(!hits[1].rect.contains(24.0, 70.0));
        assert!(hits[1].rect.x >= 48.0);
        assert!((hits[1].rect.w - 42.0).abs() < 0.01);
    }

    #[test]
    fn topology_external_badges_56_monitor_zero_overlap_and_readable() {
        let mut mons = vec![
            MonitorDesc { handle: 1, bounds: RECT { left: 0, top: 0, right: 7680, bottom: 4320 }, dpi: 192, is_primary: true, device_name: "L0".into(), refresh_hz: 60 },
            MonitorDesc { handle: 2, bounds: RECT { left: 0, top: 4320, right: 7680, bottom: 8640 }, dpi: 192, is_primary: false, device_name: "L1".into(), refresh_hz: 60 },
            MonitorDesc { handle: 3, bounds: RECT { left: 9600, top: 0, right: 17280, bottom: 4320 }, dpi: 192, is_primary: false, device_name: "R0".into(), refresh_hz: 60 },
            MonitorDesc { handle: 4, bounds: RECT { left: 9600, top: 4320, right: 17280, bottom: 8640 }, dpi: 192, is_primary: false, device_name: "R1".into(), refresh_hz: 60 },
        ];
        for i in 0..52 {
            let col = i % 3;
            let row = i / 3;
            let x = 7680 + col * 640;
            let y = row * 480;
            mons.push(MonitorDesc {
                handle: (5 + i) as isize,
                bounds: RECT { left: x, top: y, right: x + 640, bottom: y + 480 },
                dpi: 96,
                is_primary: false,
                device_name: format!("M{i}"),
                refresh_hz: 60,
            });
        }
        let area = (16.0f32, 50.0f32, 281.0f32, 152.0f32);
        let rects = SettingsWindow::compute_topology_monitor_rects(&mons, area.0, area.1, area.2, area.3);
        let ext: Vec<(usize, f32, f32, f32, f32, bool)> = rects
            .iter()
            .enumerate()
            .filter(|(_, &(_, _, rw, rh))| rw < 16.0 || rh < 16.0)
            .map(|(mi, &(rx, ry, rw, rh))| (mi, rx, ry, rw, rh, mi == 0))
            .collect();
        let (badges, overflow) = SettingsWindow::compute_topology_external_badges(&ext, &rects, area);
        assert_eq!(badges.len() + overflow, ext.len());
        let mut all = rects;
        for (_, bx, by, bw, bh, _) in badges {
            assert!((bw - 16.0).abs() < 0.01 && (bh - 14.0).abs() < 0.01);
            assert!(bx >= area.0 && bx + bw <= area.0 + area.2);
            assert!(by >= area.1 && by + bh <= area.1 + area.3);
            all.push((bx, by, bw, bh));
        }
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                let (ax, ay, aw, ah) = all[i];
                let (bx, by, bw, bh) = all[j];
                let overlap_x = ax < bx + bw && ax + aw > bx;
                let overlap_y = ay < by + bh && ay + ah > by;
                assert!(!(overlap_x && overlap_y), "stress56[{i}]={:?} and stress56[{j}]={:?} overlapped", all[i], all[j]);
            }
        }
    }

    #[test]
    fn compact_252x181_close_confirm_never_overlaps_nav_or_buttons() {
        let assert_layout = |center_x: f32, wf: f32, hf: f32, save_w: f32, discard_w: f32, cancel_w: f32, prompt_h_need: f32| {
            let cl = SettingsWindow::compute_close_confirm_layout(
                center_x, wf, hf, save_w, discard_w, cancel_w, 280.0, prompt_h_need,
            );
            assert!(cl.card.x >= center_x, "card left {} < center_x {center_x}", cl.card.x);
            assert!(
                cl.card.x + cl.card.w <= wf + 0.01,
                "card right {} > wf {wf}",
                cl.card.x + cl.card.w
            );
            assert!(cl.card.y >= HEADER_H, "card top {} < HEADER_H", cl.card.y);
            assert!(
                cl.card.y + cl.card.h <= hf + 0.01,
                "card bottom {} > hf {hf}",
                cl.card.y + cl.card.h
            );
            assert!(
                cl.prompt_rect.h >= prompt_h_need,
                "prompt_rect.h {} < required {}",
                cl.prompt_rect.h,
                prompt_h_need
            );
            assert!(
                cl.prompt_rect.y + cl.prompt_rect.h <= cl.r_save_cls.y + 0.01 || cl.prompt_rect.x + cl.prompt_rect.w <= cl.r_save_cls.x + 0.01,
                "prompt {:?} overlapped button {:?}",
                cl.prompt_rect,
                cl.r_save_cls
            );

            let btns = [cl.r_save_cls, cl.r_discard, cl.r_cancel];
            for (i, b) in btns.iter().enumerate() {
                assert!(b.w > 0.0 && b.h > 0.0);
                assert!(
                    b.x >= cl.card.x && b.x + b.w <= cl.card.x + cl.card.w + 0.01,
                    "btn[{i}] {:?} escaped card {:?}",
                    b,
                    cl.card
                );
                assert!(
                    b.y >= cl.card.y && b.y + b.h <= cl.card.y + cl.card.h + 0.01,
                    "btn[{i}] {:?} vertically escaped card {:?}",
                    b,
                    cl.card
                );
                assert!(
                    b.x >= center_x && !b.contains(24.0, 150.0),
                    "btn[{i}] {:?} overlapped nav rail at (24, 150)",
                    b
                );
            }
            for i in 0..btns.len() {
                for j in (i + 1)..btns.len() {
                    let a = btns[i];
                    let b = btns[j];
                    let ox = a.x < b.x + b.w && a.x + a.w > b.x;
                    let oy = a.y < b.y + b.h && a.y + a.h > b.y;
                    assert!(!(ox && oy), "btn[{i}] {a:?} overlapped btn[{j}] {b:?}");
                }
            }
        };

        // Compact 252x181 DIP (EN + ZH maximum widths & DirectWrite measured wrapped heights)
        assert_layout(48.0, 252.0, 181.0, 136.0, 130.0, 90.0, 45.72);
        assert_layout(48.0, 252.0, 181.0, 96.0, 92.0, 60.0, 30.48);
        // Compact 640x480 & desktop 1220x790
        assert_layout(232.0, 640.0, 480.0, 136.0, 130.0, 90.0, 30.48);
        assert_layout(232.0, 1220.0, 790.0, 136.0, 130.0, 90.0, 16.0);
    }

    #[test]
    fn nav_width_respects_manual_collapse_and_compact_breakpoints() {
        let layout = NavigationLayout::default();
        assert_eq!(layout.width(252.0, 0.0), 48.0);
        assert_eq!(layout.width(499.0, 0.0), 48.0);
        assert_eq!(layout.width(500.0, 0.0), 184.0);
        assert_eq!(layout.width(1220.0 / 2.0, 0.0), 184.0);
        assert_eq!(layout.width(1220.0, 0.0), NAV_W);

        let collapsed = NavigationLayout { collapsed: true, ..layout };
        assert_eq!(collapsed.width(610.0, 0.0), NAV_COLLAPSED_W);
        assert_eq!(collapsed.width(1220.0, 0.0), NAV_COLLAPSED_W);
    }

    #[test]
    fn navigation_viewport_reaches_window_bottom_in_both_modes() {
        assert_eq!(SettingsWindow::navigation_viewport(181.0, true), (88.0, 173.0));
        assert_eq!(SettingsWindow::navigation_viewport(181.0, false), (94.0, 173.0));
        assert_eq!(SettingsWindow::navigation_viewport(900.0, false), (94.0, 892.0));
    }

    #[test]
    fn navigation_drag_can_collapse_and_expand_without_losing_the_last_open_width() {
        let layout = NavigationLayout { preferred_width: Some(265.0), collapsed: false };
        let resize = NavigationResize { original: layout, pointer_x: 268.0, divider_x: 265.0 };
        assert_eq!(resize.layout_at(266.0, 610.0, 0.0), layout);
        let collapsed = resize.layout_at(102.0, 610.0, 0.0);
        assert!(collapsed.collapsed);
        assert_eq!(collapsed.preferred_width, Some(265.0));
        assert_eq!(NavigationLayout { collapsed: false, ..collapsed }.width(610.0, 0.0), 265.0);

        let reopen = NavigationResize { original: collapsed, pointer_x: 52.0, divider_x: 52.0 };
        assert_eq!(reopen.layout_at(94.0, 610.0, 0.0), collapsed);
        let expanded = reopen.layout_at(280.0, 610.0, 0.0);
        assert!(!expanded.collapsed);
        assert_eq!(expanded.width(610.0, 0.0), 280.0);
    }

    #[test]
    fn navigation_width_recovers_after_a_narrow_viewport_or_active_inspector() {
        let layout = NavigationLayout { preferred_width: Some(374.0), collapsed: false };
        assert_eq!(layout.width(610.0, 0.0), 310.0);
        assert_eq!(layout.width(1000.0, 352.0), 348.0);
        assert_eq!(layout.width(252.0, 0.0), 48.0);
        assert_eq!(layout.width(1920.0, 420.0), 374.0);
        let resize = NavigationResize { original: layout, pointer_x: 310.0, divider_x: 310.0 };
        assert_eq!(resize.layout_at(347.0, 610.0, 0.0), layout);
    }

    #[test]
    fn inspector_width_and_hero_stage_height_scale_cleanly() {
        assert_eq!(SettingsWindow::compute_inspector_w(999.0, true), 0.0);
        assert_eq!(SettingsWindow::compute_inspector_w(1000.0, true), 312.0);
        assert_eq!(SettingsWindow::compute_inspector_w(1220.0, true), INSPECTOR_W);
        let insp_1920 = SettingsWindow::compute_inspector_w(1920.0, true);
        assert!((368.0..=420.0).contains(&insp_1920));
        assert_eq!(SettingsWindow::compute_inspector_w(1600.0, false), 0.0);

        let h_compact = SettingsWindow::compute_hero_stage_h(200.0, 181.0);
        let h_mid = SettingsWindow::compute_hero_stage_h(520.0, 720.0);
        let h_4k = SettingsWindow::compute_hero_stage_h(1080.0, 1440.0);
        assert!((168.0..=480.0).contains(&h_compact));
        assert!((184.0..=480.0).contains(&h_mid));
        assert!(h_4k <= 480.0);
        assert!(h_4k > h_mid);
    }

    #[test]
    fn fullscreen_1920x1080_layout_expands_preview_and_cards_cleanly() {
        let nav_w = NavigationLayout::default().width(1920.0, 0.0);
        let insp_w = SettingsWindow::compute_inspector_w(1920.0, true);
        let center_w_preview = 1920.0 - nav_w - insp_w;
        let (_sx_p, sw_p) = SettingsWindow::compute_stage_geom(nav_w, center_w_preview, true);
        assert!(sw_p >= 1000.0 && sw_p <= 1080.0);

        let center_w_full = 1920.0 - nav_w;
        let (_sx_f, sw_f) = SettingsWindow::compute_stage_geom(nav_w, center_w_full, false);
        assert!((sw_f - 940.0).abs() < 0.01);
    }

    #[test]
    fn hotkey_subrow_layout_adapts_cleanly_without_overlap() {
        // Fullscreen / desktop wide card (940 DIP): inline on the right of the divider row
        let (cx_w, cy_w, sh_w, wrapped_w) =
            SettingsWindow::compute_hotkey_subrow_layout(200.0, 300.0, 940.0, 96.0, 260.0);
        assert!(!wrapped_w);
        assert_eq!(sh_w, 46.0);
        assert!((cy_w - 310.0).abs() < 0.01);
        assert!(cx_w >= 200.0 + 48.0 + 96.0 + 16.0);
        assert!((cx_w + 260.0 - (200.0 + 940.0 - 16.0)).abs() < 0.01);

        // Medium card (520 DIP) with wider dual controls: cleanly wraps instead of colliding
        let (cx_m, cy_m, sh_m, wrapped_m) =
            SettingsWindow::compute_hotkey_subrow_layout(100.0, 300.0, 520.0, 120.0, 340.0);
        assert!(wrapped_m);
        assert_eq!(sh_m, 72.0);
        assert!((cx_m - 148.0).abs() < 0.01);
        assert!((cy_m - 334.0).abs() < 0.01);

        // Compact narrow card (340 DIP): wraps cleanly below the sub-row label
        let (cx_n, cy_n, sh_n, wrapped_n) =
            SettingsWindow::compute_hotkey_subrow_layout(50.0, 200.0, 340.0, 84.0, 120.0);
        assert!(wrapped_n);
        assert_eq!(sh_n, 72.0);
        assert!((cx_n - 98.0).abs() < 0.01);
        assert!((cy_n - 234.0).abs() < 0.01);
    }

    #[test]
    fn adaptive_grid_cols_and_seg_rows_prevent_crushing() {
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(700.0, 148.0, 3, 8.0), 3);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(340.0, 148.0, 3, 8.0), 2);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(200.0, 148.0, 3, 8.0), 1);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(700.0, 96.0, 5, 8.0), 5);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(320.0, 96.0, 5, 8.0), 3);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(210.0, 96.0, 5, 8.0), 2);

        assert_eq!(SettingsWindow::compute_responsive_seg_rows(4, 340.0, 400.0), 1);
        assert_eq!(SettingsWindow::compute_responsive_seg_rows(4, 340.0, 260.0), 2);
        assert_eq!(SettingsWindow::compute_responsive_seg_rows(3, 340.0, 300.0), 2);
        assert_eq!(SettingsWindow::compute_responsive_seg_rows(2, 180.0, 160.0), 1);

        // Fitting 3-option bar stays on 1 row
        assert_eq!(SettingsWindow::compute_seg_row_plan(&[60.0, 60.0, 60.0], 320.0), vec![0..3]);
        // Moderately overflowing 3-option bar wraps to 2 rows instead of truncating
        assert_eq!(SettingsWindow::compute_seg_row_plan(&[90.0, 120.0, 90.0], 260.0), vec![0..2, 2..3]);
        // Very long 3-option labels stack onto 3 rows cleanly
        assert_eq!(SettingsWindow::compute_seg_row_plan(&[260.0, 260.0, 260.0], 320.0), vec![0..1, 1..2, 2..3]);
    }

    #[test]
    fn icon_align_segmented_options_follow_left_center_right_order() {
        for lang in [Lang::ZhCn, Lang::EnUs] {
            let s = strings(lang);
            let opts = SettingsWindow::icon_align_options(s, IconAlign::Center);
            assert_eq!(opts[0].0, s.align_left);
            assert!(!opts[0].1);
            assert_eq!(opts[0].2, SettingAct::IconAlign(IconAlign::Left));
            assert_eq!(opts[1].0, s.align_center);
            assert!(opts[1].1);
            assert_eq!(opts[1].2, SettingAct::IconAlign(IconAlign::Center));
            assert_eq!(opts[2].0, s.align_right);
            assert!(!opts[2].1);
            assert_eq!(opts[2].2, SettingAct::IconAlign(IconAlign::Right));
        }
    }

    #[test]
    fn edge_hotzone_ruler_ticks_align_with_vertical_band_for_both_edges() {
        let box_y = 100.0f32;
        let box_h = 60.0f32;

        // Bottom edge: 0 px is at bottom edge (box_y + box_h), growing upward as px increases.
        let y0 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 0.0, false);
        let y4 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 4.0, false);
        let y8 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 8.0, false);
        let y12 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 12.0, false);
        assert!((y0 - (box_y + box_h)).abs() < 1e-4);
        assert!(y0 > y4 && y4 > y8 && y8 > y12);
        assert!((y12 - box_y).abs() < 1e-4);

        for px in 1..=12 {
            let (band_top, band_h, active_y) =
                SettingsWindow::edge_hotzone_band_layout(box_y, box_h, px, false);
            let tick_y = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, px as f32, false);
            assert!((active_y - tick_y).abs() < 1e-4);
            assert!((band_top - active_y).abs() < 1e-4);
            assert!(((band_top + band_h) - (box_y + box_h)).abs() < 1e-4);
            assert!(band_top >= box_y - 1e-4 && band_top + band_h <= box_y + box_h + 1e-4);
        }

        // Top edge: 0 px is at top edge (box_y), growing downward as px increases.
        let ty0 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 0.0, true);
        let ty4 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 4.0, true);
        let ty8 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 8.0, true);
        let ty12 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 12.0, true);
        assert!((ty0 - box_y).abs() < 1e-4);
        assert!(ty0 < ty4 && ty4 < ty8 && ty8 < ty12);
        assert!((ty12 - (box_y + box_h)).abs() < 1e-4);

        for px in 1..=12 {
            let (band_top, band_h, active_y) =
                SettingsWindow::edge_hotzone_band_layout(box_y, box_h, px, true);
            let tick_y = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, px as f32, true);
            assert!((active_y - tick_y).abs() < 1e-4);
            assert!((band_top - box_y).abs() < 1e-4);
            assert!(((band_top + band_h) - active_y).abs() < 1e-4);
            assert!(band_top >= box_y - 1e-4 && band_top + band_h <= box_y + box_h + 1e-4);
        }
    }

    #[test]
    fn settings_search_matches_zh_en_and_pinyin_initials() {
        assert!(SettingsWindow::search_settings_entries("", Lang::ZhCn).is_empty());
        assert!(SettingsWindow::search_settings_entries("   ", Lang::EnUs).is_empty());

        // Chinese query for middle-click
        let res_zj_zh = SettingsWindow::search_settings_entries("中键", Lang::ZhCn);
        assert!(!res_zj_zh.is_empty());
        assert_eq!(SETTINGS_SEARCH_INDEX[res_zj_zh[0]].tab, SettingsTab::Interaction);
        assert!(SETTINGS_SEARCH_INDEX[res_zj_zh[0]].title_zh.contains("中键"));
        assert!(SETTINGS_SEARCH_INDEX[res_zj_zh[0]].scroll_bottom);

        let hover_delay = SettingsWindow::search_settings_entries("悬停延迟", Lang::ZhCn);
        let entry = &SETTINGS_SEARCH_INDEX[hover_delay[0]];
        assert_eq!(entry.tab, SettingsTab::Interaction);
        assert!(entry.title_zh.contains("悬停延迟"));
        assert!(!entry.scroll_bottom);

        // English query
        let res_en = SettingsWindow::search_settings_entries("middle", Lang::EnUs);
        assert!(!res_en.is_empty());
        assert_eq!(SETTINGS_SEARCH_INDEX[res_en[0]].tab, SettingsTab::Interaction);

        let res_mw_zh = SettingsWindow::search_settings_entries("多窗口", Lang::ZhCn);
        assert!(!res_mw_zh.is_empty());
        assert_eq!(SETTINGS_SEARCH_INDEX[res_mw_zh[0]].tab, SettingsTab::Interaction);
        let res_mw_en = SettingsWindow::search_settings_entries("multi window", Lang::EnUs);
        assert!(!res_mw_en.is_empty());
        assert_eq!(SETTINGS_SEARCH_INDEX[res_mw_en[0]].tab, SettingsTab::Interaction);

        // Simplified tab name queries
        let res_dh = SettingsWindow::search_settings_entries("动画", Lang::ZhCn);
        assert!(res_dh.iter().any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::Taskbar));
        let res_cg = SettingsWindow::search_settings_entries("常规", Lang::ZhCn);
        assert!(res_cg.iter().any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::System));

        // Pinyin initials: "zj" / "sbzj" -> Middle-Click, "tmd" -> Opacity, "zdyc" -> AutoHide
        let res_zj_py = SettingsWindow::search_settings_entries("sbzj", Lang::ZhCn);
        assert!(!res_zj_py.is_empty());
        assert!(
            res_zj_py
                .iter()
                .any(|&i| SETTINGS_SEARCH_INDEX[i].title_zh.contains("中键"))
        );

        let res_tmd = SettingsWindow::search_settings_entries("tmd", Lang::ZhCn);
        assert!(!res_tmd.is_empty());
        assert!(
            res_tmd
                .iter()
                .any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::Material
                    && SETTINGS_SEARCH_INDEX[i].title_zh.contains("透明度"))
        );

        let res_zdyc = SettingsWindow::search_settings_entries("zdyc", Lang::ZhCn);
        assert!(!res_zdyc.is_empty());
        assert!(
            res_zdyc
                .iter()
                .any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::AutoHide)
        );
    }

    #[test]
    fn settings_drag_reorder_drop_index_and_slot_shift_work() {
        // Row pitch = 64.0, top = 100.0, count = 4
        assert_eq!(SettingsWindow::compute_reorder_drop_index(50.0, 100.0, 64.0, 4), 0);
        assert_eq!(SettingsWindow::compute_reorder_drop_index(120.0, 100.0, 64.0, 4), 0);
        assert_eq!(SettingsWindow::compute_reorder_drop_index(165.0, 100.0, 64.0, 4), 1);
        assert_eq!(SettingsWindow::compute_reorder_drop_index(290.0, 100.0, 64.0, 4), 2);
        assert_eq!(SettingsWindow::compute_reorder_drop_index(600.0, 100.0, 64.0, 4), 3);

        // Dragging index 0 down to target 2 shifts 1->0, 2->1, keeps 3->3
        assert_eq!(SettingsWindow::reorder_visual_slot(1, 0, 2), 0);
        assert_eq!(SettingsWindow::reorder_visual_slot(2, 0, 2), 1);
        assert_eq!(SettingsWindow::reorder_visual_slot(3, 0, 2), 3);

        // Dragging index 3 up to target 1 shifts 1->2, 2->3, keeps 0->0
        assert_eq!(SettingsWindow::reorder_visual_slot(0, 3, 1), 0);
        assert_eq!(SettingsWindow::reorder_visual_slot(1, 3, 1), 2);
        assert_eq!(SettingsWindow::reorder_visual_slot(2, 3, 1), 3);
    }

    #[test]
    fn flyout_independent_material_search_and_modified_tracking_work() {
        let zh = SettingsWindow::search_settings_entries("浮层", Lang::ZhCn);
        assert!(
            zh.iter().any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::Material
                && SETTINGS_SEARCH_INDEX[i].title_zh.contains("浮层")),
            "search index should expose independent flyout material in Material tab"
        );

        let def = Config::default();
        let mut modified = def.clone();
        assert!(!SettingsWindow::is_tab_modified(SettingsTab::Material, &modified, &def));
        modified.flyout_material_independent = true;
        assert!(SettingsWindow::is_tab_modified(SettingsTab::Material, &modified, &def));

        let mut task_mod = def.clone();
        assert!(!SettingsWindow::is_tab_modified(SettingsTab::Taskbar, &task_mod, &def));
        task_mod.tray_notification_effect = TrayNotificationEffect::Bounce;
        assert!(SettingsWindow::is_tab_modified(SettingsTab::Taskbar, &task_mod, &def));

        let mut alert_style_mod = def.clone();
        alert_style_mod.taskbar_alert_style = crate::config::TaskbarAlertStyle::Badge;
        assert!(SettingsWindow::is_tab_modified(SettingsTab::Taskbar, &alert_style_mod, &def));
        assert!(
            SettingsWindow::search_settings_entries("底光", Lang::ZhCn)
                .iter()
                .any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::Taskbar)
        );
        assert!(
            SettingsWindow::search_settings_entries("badge", Lang::EnUs)
                .iter()
                .any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::Taskbar)
        );

        let mut sec_zoom_mod = def.clone();
        assert!(!SettingsWindow::is_tab_modified(SettingsTab::MultiMonitor, &sec_zoom_mod, &def));
        sec_zoom_mod.secondary_magnification_enabled = false;
        assert!(SettingsWindow::is_tab_modified(SettingsTab::Taskbar, &sec_zoom_mod, &def));
        assert!(SettingsWindow::is_tab_modified(SettingsTab::MultiMonitor, &sec_zoom_mod, &def));
    }

    #[test]
    fn ui_anim_state_settles_first_paint_and_transitions_controls() {
        let mut anim = UiAnimState::default();
        let tog_key = UiAnimState::hash_key(&("card_tog", "demo"));

        // First sight settles immediately without spurious animation
        assert_eq!(anim.toggle_progress(tog_key, false, true), 0.0);
        assert_eq!(anim.combo_open_progress(ComboId::Material, false, true), 0.0);
        assert!(!anim.is_animating());

        // Flipping state targets smoothly interpolates when animations enabled
        let p0 = anim.toggle_progress(tog_key, true, true);
        let c0 = anim.combo_open_progress(ComboId::Material, true, true);
        assert!((p0 - 0.0).abs() < 1e-5);
        assert!((c0 - 0.0).abs() < 1e-5);
        assert!(anim.is_animating());

        assert!(anim.step(0.016, true));
        let p1 = anim.toggle_progress(tog_key, true, true);
        let c1 = anim.combo_open_progress(ComboId::Material, true, true);
        assert!(p1 > 0.0 && p1 < 1.0);
        assert!(c1 > 0.0 && c1 < 1.0);

        for _ in 0..120 {
            anim.step(0.016, true);
        }
        assert!((anim.toggle_progress(tog_key, true, true) - 1.0).abs() < 0.002);
        assert!((anim.combo_open_progress(ComboId::Material, true, true) - 1.0).abs() < 0.002);

        // Closing combo clears closing_combo after fade/collapse settles
        anim.closing_combo = Some(OpenComboMenu {
            id: ComboId::Material,
            trigger_rect: HitRect::new(10.0, 10.0, 120.0, 32.0),
            options: Vec::new(),
        });
        anim.combo_popup_open.snap(1.0);
        anim.combo_popup_open.set_target(0.0);
        for _ in 0..120 {
            anim.step(0.016, true);
        }
        assert!(anim.closing_combo.is_none());

        // Nav width & indicator transitions
        anim.nav_width.snap(NAV_W);
        anim.nav_width_inited = true;
        anim.nav_width.set_target(NAV_COLLAPSED_W);
        anim.nav_indicator_y.snap(120.0);
        anim.nav_indicator_h.snap(16.0);
        anim.nav_indicator_inited = true;
        anim.nav_indicator_y.set_target(240.0);
        assert!(anim.is_animating());
        assert!(anim.step(0.016, true));
        assert!(anim.nav_width.value < NAV_W && anim.nav_width.value > NAV_COLLAPSED_W);
        assert!(anim.nav_indicator_y.value > 120.0 && anim.nav_indicator_y.value < 240.0);

        // Reduced motion snaps immediately and leaves nothing animating after sync
        assert_eq!(anim.toggle_progress(tog_key, false, false), 0.0);
        let _ = anim.step(0.016, false);
        assert!(!anim.is_animating());
        assert!(!anim.step(0.016, false));
    }

    #[test]
    fn ui_anim_state_accordion_hover_and_page_enter_behave_smoothly() {
        let mut anim = UiAnimState::default();
        let acc_key = UiAnimState::hash_key(&("acc", AccordionId::NotifGeometry));
        let row_key = UiAnimState::hash_key(&("grp_row", "demo"));

        assert_eq!(anim.accordion_progress(acc_key, false, true), 0.0);
        assert_eq!(anim.hover_weight(row_key, false, true), 0.0);
        assert_eq!(anim.page_enter_progress(), 1.0);
        assert!(!anim.is_animating());

        anim.trigger_page_enter(true);
        assert_eq!(anim.page_enter_progress(), 0.0);
        assert!(anim.is_animating());

        let _ = anim.accordion_progress(acc_key, true, true);
        let _ = anim.hover_weight(row_key, true, true);
        assert!(anim.step(0.016, true));
        assert!(anim.page_enter_progress() > 0.0);
        assert!(anim.accordion_progress(acc_key, true, true) > 0.0);
        assert!(anim.hover_weight(row_key, true, true) > 0.0);

        for _ in 0..140 {
            anim.step(0.016, true);
        }
        assert!((anim.page_enter_progress() - 1.0).abs() < 0.002);
        assert!((anim.accordion_progress(acc_key, true, true) - 1.0).abs() < 0.002);
        assert!((anim.hover_weight(row_key, true, true) - 1.0).abs() < 0.002);

        anim.trigger_page_enter(false);
        assert_eq!(anim.page_enter_progress(), 1.0);
    }

    #[test]
    fn settings_window_autosave_and_undo_stack_work_without_close_prompt() {
        unsafe fn noop(_: usize, _: SettingsEv) {}
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let engine = RenderEngine::new().unwrap();
        let mut win = SettingsWindow::new(&engine, 0, noop).unwrap();
        let mut cfg = Config::default();
        win.visible = true;
        win.saved_baseline = Some(cfg.clone());
        assert!(!win.persist_on_autosave);

        let before = cfg.clone();
        cfg.notif_takeover_enabled = !before.notif_takeover_enabled;
        win.push_undo_snapshot(&before);
        win.schedule_autosave();
        assert!(win.autosave_pending);
        assert_eq!(win.undo_stack.len(), 1);

        // AutoSaveTick updates saved_baseline cleanly without touching user config file
        let eff = win.handle_event(SettingsEv::AutoSaveTick, &engine, &mut cfg);
        assert!(matches!(eff, SettingsSideEffect::ConfigSaved));
        assert!(!win.autosave_pending);
        assert!(!win.is_dirty(&cfg));

        // Close event never blocks on pending_close_confirm and closes cleanly
        let before2 = cfg.clone();
        cfg.notif_banner_width = 440;
        win.push_undo_snapshot(&before2);
        win.schedule_autosave();
        let close_eff = win.handle_event(SettingsEv::Close, &engine, &mut cfg);
        assert!(matches!(close_eff, SettingsSideEffect::ConfigSaved));
        assert!(!win.pending_close_confirm);
        assert!(!win.visible);
    }

    #[test]
    fn undo_toast_coordinates_with_autosave_expires_and_preserves_ctrl_z() {
        unsafe fn noop(_: usize, _: SettingsEv) {}
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let engine = RenderEngine::new().unwrap();
        let mut win = SettingsWindow::new(&engine, 0, noop).unwrap();
        let mut cfg = Config::default();
        cfg.animations_enabled = true;
        win.visible = true;
        win.saved_baseline = Some(cfg.clone());

        let before = cfg.clone();
        cfg.notif_takeover_enabled = !before.notif_takeover_enabled;
        win.push_undo_snapshot(&before);
        win.schedule_autosave();

        assert!(win.is_undo_toast_visible());
        assert!((win.undo_toast_progress() - 1.0).abs() < 0.001);
        assert!(!win.step_undo_toast_dt(1.0));
        assert!((win.undo_toast_progress() - 1.0).abs() < 0.001);

        win.render(&engine, &cfg);
        assert!(win.undo_pill_rect.is_some());
        assert!(win.hits.iter().any(|h| h.act == SettingAct::Undo));

        let eff = win.handle_event(SettingsEv::AutoSaveTick, &engine, &mut cfg);
        assert!(matches!(eff, SettingsSideEffect::ConfigSaved));
        assert!(!win.autosave_pending);
        assert!(win.anim_timer_active);

        assert!(win.step_undo_toast_dt(3.0));
        assert!((win.undo_toast_progress() - 0.5).abs() < 0.01);
        assert!(win.is_undo_toast_visible());

        assert!(!win.step_undo_toast_dt(3.5));
        assert!(!win.is_undo_toast_visible());
        assert!(win.undo_pill_rect.is_none());

        win.render(&engine, &cfg);
        assert!(!win.hits.iter().any(|h| h.act == SettingAct::Undo));
        assert_eq!(win.undo_stack.len(), 1);

        let undo_eff = win.perform_undo(&engine, &mut cfg);
        assert!(matches!(undo_eff, SettingsSideEffect::ConfigPreview));
        assert!(cfg.approx_eq(&before));
        assert!(win.undo_stack.is_empty());
    }

    #[test]
    fn undo_toast_pauses_on_capsule_hover_and_detaches_cleanly_on_final_undo() {
        unsafe fn noop(_: usize, _: SettingsEv) {}
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let engine = RenderEngine::new().unwrap();
        let mut win = SettingsWindow::new(&engine, 0, noop).unwrap();
        let mut cfg = Config::default();
        cfg.animations_enabled = true;
        win.visible = true;
        win.saved_baseline = Some(cfg.clone());

        let snap1 = cfg.clone();
        cfg.notif_banner_width = 430;
        win.push_undo_snapshot(&snap1);

        let snap2 = cfg.clone();
        cfg.notif_banner_width = 460;
        win.push_undo_snapshot(&snap2);
        win.schedule_autosave();
        let _ = win.handle_event(SettingsEv::AutoSaveTick, &engine, &mut cfg);
        win.render(&engine, &cfg);

        let pill = win.undo_pill_rect.expect("compound pill rect should exist");
        let _ = win.handle_event(SettingsEv::Move(pill.x + 8.0, pill.y + pill.h * 0.5), &engine, &mut cfg);
        assert!(win.cursor_in_window);
        assert!(win.undo_toast_paused);
        assert!(!win.step_undo_toast_dt(5.0));
        assert!((win.undo_toast_progress() - 1.0).abs() < 0.001);

        let _ = win.handle_event(SettingsEv::Move(10.0, 10.0), &engine, &mut cfg);
        assert!(!win.undo_toast_paused);
        assert!(win.step_undo_toast_dt(2.0));
        assert!((win.undo_toast_remaining_sec - 4.0).abs() < 0.01);

        let undo_rect = win
            .hits
            .iter()
            .find(|h| h.act == SettingAct::Undo)
            .expect("undo hit should exist")
            .rect;
        let _ = win.handle_event(
            SettingsEv::Move(undo_rect.x + undo_rect.w * 0.5, undo_rect.y + undo_rect.h * 0.5),
            &engine,
            &mut cfg,
        );
        assert!(win.undo_toast_paused);

        let _ = win.perform_undo(&engine, &mut cfg);
        assert_eq!(win.undo_stack.len(), 1);
        assert!(win.is_undo_toast_visible());
        assert!((win.undo_toast_progress() - 1.0).abs() < 0.001);
        assert!(win.undo_toast_paused);

        let _ = win.handle_event(SettingsEv::Leave, &engine, &mut cfg);
        assert!(!win.cursor_in_window);
        assert!(!win.undo_toast_paused);

        let _ = win.perform_undo(&engine, &mut cfg);
        assert!(win.undo_stack.is_empty());
        assert!(!win.is_undo_toast_visible());
        assert!(win.saved_flash_until.is_some());
    }

    #[test]
    fn undo_toast_reduced_motion_expiry_and_error_compact_fallback() {
        unsafe fn noop(_: usize, _: SettingsEv) {}
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let engine = RenderEngine::new().unwrap();
        let mut win = SettingsWindow::new(&engine, 0, noop).unwrap();
        let mut cfg = Config::default();
        cfg.animations_enabled = false;
        win.visible = true;
        win.saved_baseline = Some(cfg.clone());

        let before = cfg.clone();
        cfg.notif_takeover_enabled = !before.notif_takeover_enabled;
        win.push_undo_snapshot(&before);
        win.schedule_autosave();
        let _ = win.handle_event(SettingsEv::AutoSaveTick, &engine, &mut cfg);

        assert!(!win.anim_timer_active);
        assert!(win.is_undo_toast_visible());

        win.undo_toast_paused = true;
        let _ = win.handle_event(SettingsEv::UndoToastExpired, &engine, &mut cfg);
        assert!(win.is_undo_toast_visible());

        win.undo_toast_paused = false;
        let _ = win.handle_event(SettingsEv::UndoToastExpired, &engine, &mut cfg);
        assert!(!win.is_undo_toast_visible());
        assert_eq!(win.undo_stack.len(), 1);

        win.arm_undo_toast();
        win.save_error_msg = Some("disk error".to_string());
        win.render(&engine, &cfg);
        let compact_pill = win.undo_pill_rect.expect("compact undo pill should render on save error");
        assert!(compact_pill.w <= 120.0);
        assert!(win.hits.iter().any(|h| h.act == SettingAct::Undo));
    }

    #[test]
    fn seg_anim_key_separates_identical_labels_with_distinct_actions_and_stays_stable_on_toggle() {
        let opts_tray_a = [
            ("全部", false, SettingAct::TrayScope(ComponentScope::All)),
            ("仅主屏", true, SettingAct::TrayScope(ComponentScope::PrimaryOnly)),
            ("仅副屏", false, SettingAct::TrayScope(ComponentScope::SecondaryOnly)),
            ("隐藏", false, SettingAct::TrayScope(ComponentScope::Hidden)),
        ];
        let opts_tray_b = [
            ("全部", true, SettingAct::TrayScope(ComponentScope::All)),
            ("仅主屏", false, SettingAct::TrayScope(ComponentScope::PrimaryOnly)),
            ("仅副屏", false, SettingAct::TrayScope(ComponentScope::SecondaryOnly)),
            ("隐藏", false, SettingAct::TrayScope(ComponentScope::Hidden)),
        ];
        let opts_sysmon = [
            ("全部", true, SettingAct::SysMonitorScope(ComponentScope::All)),
            ("仅主屏", false, SettingAct::SysMonitorScope(ComponentScope::PrimaryOnly)),
            ("仅副屏", false, SettingAct::SysMonitorScope(ComponentScope::SecondaryOnly)),
            ("隐藏", false, SettingAct::SysMonitorScope(ComponentScope::Hidden)),
        ];
        let opts_clock = [
            ("全部", true, SettingAct::ClockScope(ComponentScope::All)),
            ("仅主屏", false, SettingAct::ClockScope(ComponentScope::PrimaryOnly)),
            ("仅副屏", false, SettingAct::ClockScope(ComponentScope::SecondaryOnly)),
            ("隐藏", false, SettingAct::ClockScope(ComponentScope::Hidden)),
        ];

        let k_tray_a = SettingsWindow::seg_anim_key(&opts_tray_a);
        let k_tray_b = SettingsWindow::seg_anim_key(&opts_tray_b);
        let k_sysmon = SettingsWindow::seg_anim_key(&opts_sysmon);
        let k_clock = SettingsWindow::seg_anim_key(&opts_clock);

        assert_eq!(k_tray_a, k_tray_b);
        assert_ne!(k_tray_a, k_sysmon);
        assert_ne!(k_tray_a, k_clock);
        assert_ne!(k_sysmon, k_clock);
    }

    #[test]
    fn live_preview_kind_maps_panel_tabs_and_respects_notif_subtab_and_manager() {
        unsafe fn noop(_: usize, _: SettingsEv) {}
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let engine = RenderEngine::new().unwrap();
        let mut win = SettingsWindow::new(&engine, 0, noop).unwrap();

        win.tab = SettingsTab::StartMenu;
        assert_eq!(win.live_preview_kind_for(), Some(SettingsLivePreview::StartMenu));
        win.tab = SettingsTab::QuickSettings;
        assert_eq!(win.live_preview_kind_for(), Some(SettingsLivePreview::QuickSettings));
        win.tab = SettingsTab::Clock;
        assert_eq!(win.live_preview_kind_for(), Some(SettingsLivePreview::Calendar));
        win.tab = SettingsTab::Monitor;
        assert_eq!(win.live_preview_kind_for(), Some(SettingsLivePreview::MonitorPanel));

        win.tab = SettingsTab::Notifications;
        win.notif_sub_tab = NotifSubTab::Banner;
        assert_eq!(win.live_preview_kind_for(), None);
        win.notif_sub_tab = NotifSubTab::Center;
        assert_eq!(win.live_preview_kind_for(), Some(SettingsLivePreview::Notifications));

        win.tab = SettingsTab::MultiMonitor;
        assert_eq!(win.live_preview_kind_for(), None);
        win.tab = SettingsTab::Shape;
        assert_eq!(win.live_preview_kind_for(), None);

        win.tab = SettingsTab::StartMenu;
        win.manager_page = Some(ManagerPage::Profiles);
        assert_eq!(win.live_preview_kind_for(), None);
    }

    #[test]
    fn sound_preset_action_and_notifications_reset_update_and_restore_sound_fields() {
        unsafe fn noop(_: usize, _: SettingsEv) {}
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let engine = RenderEngine::new().unwrap();
        let mut win = SettingsWindow::new(&engine, 0, noop).unwrap();
        win.visible = true;
        win.h_log = 900;
        win.h_px = 900;
        let mut cfg = Config::default();
        win.saved_baseline = Some(cfg.clone());

        assert_eq!(cfg.notif_takeover_sound_preset, NotifSoundPreset::SoftChime);
        assert!(cfg.notif_takeover_custom_sound_path.is_empty());

        // Banner subtab inspector should stay clean (no takeover controls in inspector)
        win.tab = SettingsTab::Notifications;
        win.notif_sub_tab = NotifSubTab::Banner;
        assert!(win.render_and_present_checked(&engine, &cfg));
        assert!(!win.hits.iter().any(|h| h.act == SettingAct::ToggleNotifTakeover));
        assert!(!win.hits.iter().any(|h| h.act == SettingAct::PreviewNotifSound));
        assert!(win.hits.iter().any(|h| h.act == SettingAct::ToggleNotifBannerSquircle));

        // Center subtab hosts takeover, interception mode, fullscreen policy, and sound preview/custom
        win.notif_sub_tab = NotifSubTab::Center;
        assert!(win.render_and_present_checked(&engine, &cfg));
        let prev_idx = win
            .hits
            .iter()
            .position(|h| h.act == SettingAct::PreviewNotifSound)
            .expect("PreviewNotifSound should render on Center subtab");
        assert!(matches!(
            win.handle_event(SettingsEv::ActivateHit(prev_idx), &engine, &mut cfg),
            SettingsSideEffect::PreviewNotifSound
        ));

        cfg.notif_takeover_sound_preset = NotifSoundPreset::Custom;
        assert!(win.render_and_present_checked(&engine, &cfg));
        let pick_idx = win
            .hits
            .iter()
            .position(|h| h.act == SettingAct::PickCustomNotifSound)
            .expect("PickCustomNotifSound should render when preset is Custom");
        assert!(matches!(
            win.handle_event(SettingsEv::ActivateHit(pick_idx), &engine, &mut cfg),
            SettingsSideEffect::PickCustomNotifSound
        ));

        cfg.notif_takeover_custom_sound_path = r"C:\Sounds\bell.wav".to_string();
        assert!(SettingsWindow::is_tab_modified(
            SettingsTab::Notifications,
            &cfg,
            &Config::default(),
        ));

        let reset_idx = win
            .hits
            .iter()
            .position(|h| h.act == SettingAct::ResetPage(SettingsTab::Notifications))
            .expect("ResetPage(Notifications) should be present");
        let _ = win.handle_event(SettingsEv::ActivateHit(reset_idx), &engine, &mut cfg);
        assert_eq!(cfg.notif_takeover_sound_preset, NotifSoundPreset::SoftChime);
        assert!(cfg.notif_takeover_custom_sound_path.is_empty());
    }

    #[test]
    fn preview_demo_triggers_arm_alert_win_anim_notif_motion_and_flyout_loupe() {
        unsafe fn noop(_: usize, _: SettingsEv) {}
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let engine = RenderEngine::new().unwrap();
        let mut cfg = Config::default();
        let mut win = SettingsWindow::new(&engine, 0, noop).unwrap();
        win.visible = true;
        win.w_log = 1280;
        win.w_px = 1280;
        win.h_log = 1600;
        win.h_px = 1600;
        win.saved_baseline = Some(cfg.clone());

        assert_eq!(SettingsWindow::compute_tray_preview_grid(TrayOverflowLayout::FixedColumns, 4, 12), (4, 3));
        assert_eq!(SettingsWindow::compute_tray_preview_grid(TrayOverflowLayout::FixedRows, 3, 12), (4, 3));

        let activate = |win: &mut SettingsWindow, cfg: &mut Config, act: SettingAct| {
            if !win.hits.iter().any(|h| h.act == act) {
                win.inspector_scroll_y = win.inspector_content_h;
                win.center_scroll_y = win.center_content_h;
                assert!(win.render_and_present_checked(&engine, cfg));
            }
            let idx = win
                .hits
                .iter()
                .position(|h| h.act == act)
                .unwrap_or_else(|| panic!("missing hit for {act:?}"));
            let _ = win.handle_event(SettingsEv::ActivateHit(idx), &engine, cfg);
        };

        win.tab = SettingsTab::Taskbar;
        assert!(win.render_and_present_checked(&engine, &cfg));
        activate(&mut win, &mut cfg, SettingAct::ReplayAlertDemo);
        assert!(win.alert_demo_started.is_some());

        win.alert_demo_started = None;
        activate(&mut win, &mut cfg, SettingAct::TaskbarAlertStyle(TaskbarAlertStyle::Badge));
        assert!(win.alert_demo_started.is_some());

        win.alert_demo_started = None;
        activate(&mut win, &mut cfg, SettingAct::TrayNotificationEffect(TrayNotificationEffect::Bounce));
        assert!(win.alert_demo_started.is_some());

        win.alert_demo_started = None;
        activate(&mut win, &mut cfg, SettingAct::TrayNotificationEffect(TrayNotificationEffect::Breathe));
        assert!(win.alert_demo_started.is_some());
        assert_eq!(cfg.tray_notification_effect, TrayNotificationEffect::Breathe);

        activate(&mut win, &mut cfg, SettingAct::ToggleCombo(ComboId::WinAnim));
        activate(&mut win, &mut cfg, SettingAct::WinAnim(WindowAnimStyle::MacGenie));
        assert_eq!(win.win_anim_demo_t, Some(0.0));

        cfg.hover_bounce_enabled = false;
        assert!(win.render_and_present_checked(&engine, &cfg));
        activate(&mut win, &mut cfg, SettingAct::ToggleHoverBounce);
        assert!(cfg.hover_bounce_enabled && win.hover_bounce_demo_sec > 1.0);

        win.tab = SettingsTab::Notifications;
        win.notif_sub_tab = NotifSubTab::Banner;
        assert!(win.render_and_present_checked(&engine, &cfg));
        let acc_beh = SettingAct::ToggleAccordion(AccordionId::NotifBehavior);
        if win.hits.iter().any(|h| h.act == acc_beh) && !win.expanded_accordions.contains(&AccordionId::NotifBehavior) {
            activate(&mut win, &mut cfg, acc_beh);
        }
        if win.hits.iter().any(|h| matches!(h.act, SettingAct::ToggleCombo(ComboId::NotifBannerMotion))) {
            activate(&mut win, &mut cfg, SettingAct::ToggleCombo(ComboId::NotifBannerMotion));
        }
        if win.hits.iter().any(|h| h.act == SettingAct::NotifBannerMotion(NotifBannerMotion::Jelly)) {
            activate(&mut win, &mut cfg, SettingAct::NotifBannerMotion(NotifBannerMotion::Jelly));
            assert_eq!(win.notif_motion_demo_t, Some(0.0));
        }

        win.apply_slider(&SettingAct::FlyoutOpacity, 0.5, &mut cfg);
        assert_eq!(win.detail_zoom, Some(DetailZoomKind::FlyoutClarity));
        win.apply_slider(&SettingAct::FlyoutGlassBlur, 0.5, &mut cfg);
        assert_eq!(win.detail_zoom, Some(DetailZoomKind::FlyoutClarity));

        for tab in [
            SettingsTab::Material,
            SettingsTab::Shape,
            SettingsTab::Taskbar,
            SettingsTab::Tray,
            SettingsTab::AutoHide,
            SettingsTab::MultiMonitor,
        ] {
            win.tab = tab;
            assert!(win.render_and_present_checked(&engine, &cfg), "render failed on {tab:?}");
        }
        win.tab = SettingsTab::Notifications;
        win.notif_sub_tab = NotifSubTab::Center;
        assert!(win.render_and_present_checked(&engine, &cfg));
    }

    #[test]
    fn multimonitor_enlarged_preview_renders_mixed_portrait_landscape_across_modes_and_widths() {
        unsafe fn noop(_: usize, _: SettingsEv) {}
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let engine = RenderEngine::new().expect("render engine");
        let mut cfg = Config::default();
        let mut win = SettingsWindow::new(&engine, 0, noop).expect("settings window");
        win.visible = true;
        win.saved_baseline = Some(cfg.clone());
        win.tab = SettingsTab::MultiMonitor;
        win.monitors_cache = vec![
            MonitorDesc {
                handle: 1,
                bounds: RECT { left: 2160, top: 800, right: 6000, bottom: 2960 },
                dpi: 192,
                is_primary: true,
                device_name: "DISPLAY1".into(),
                refresh_hz: 120,
            },
            MonitorDesc {
                handle: 2,
                bounds: RECT { left: 0, top: 0, right: 2160, bottom: 3840 },
                dpi: 192,
                is_primary: false,
                device_name: "DISPLAY2".into(),
                refresh_hz: 120,
            },
        ];

        for (win_w, win_h) in [(1220, 790), (620, 700)] {
            win.w_log = win_w;
            win.w_px = win_w;
            win.h_log = win_h;
            win.h_px = win_h;
            for mm_mode in [MultiMonitorMode::AllMonitors, MultiMonitorMode::PrimaryOnly] {
                cfg.multi_monitor_mode = mm_mode;
                for scope in [
                    WindowScope::AllBars,
                    WindowScope::MainAllSecondaryOwn,
                    WindowScope::OwnMonitor,
                ] {
                    cfg.window_scope = scope;
                    for ov in [
                        TaskbarOverflowMode::OverflowMenu,
                        TaskbarOverflowMode::CompactThenOverflow,
                    ] {
                        cfg.overflow_mode = ov;
                        assert!(
                            win.render_and_present_checked(&engine, &cfg),
                            "multimonitor preview failed at {win_w}x{win_h} {mm_mode:?} {scope:?} {ov:?}"
                        );
                    }
                }
            }
        }
    }
