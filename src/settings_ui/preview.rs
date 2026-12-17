use super::*;

impl SettingsWindow {
    pub(super) fn format_diagnostics_summary(cfg: &Config, lang: Lang, monitors: &[MonitorDesc]) -> String {
        let os_ver = os_capabilities().version;
        let priv_lbl = if is_current_process_elevated() {
            if lang == Lang::ZhCn { "管理员" } else { "Admin" }
        } else if lang == Lang::ZhCn {
            "标准用户"
        } else {
            "Standard"
        };
        let prim_info = monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| monitors.first())
            .map(|m| {
                let mw = (m.bounds.right - m.bounds.left).max(1);
                let mh = (m.bounds.bottom - m.bounds.top).max(1);
                let scale_pct = ((m.dpi as f32 / 96.0) * 100.0).round() as u32;
                format!("{}x{} @ {}Hz ({}% DPI)", mw, mh, m.refresh_hz.max(60), scale_pct)
            })
            .unwrap_or_else(|| "Unknown".to_string());
        let repo_disp = resolve_update_repo(&cfg.github_repo);
        let cfg_dir = Config::config_dir();
        let install_st = current_install_status();
        let install_mode = match install_st.kind {
            InstallKind::Installed => "Installed",
            InstallKind::Portable => "Portable",
        };
        let install_sec = match install_st.security {
            PathSecurity::Protected => "protected",
            PathSecurity::Unprotected(_) => "unprotected",
        };
        format!(
            "Batten v{} ({})\nInstall: {} ({})\nOS: Windows {}.{} Build {}\nPrivilege: {}\nDisplays: {} ({})\nMaterial: {:?} | Theme: {:?}\nGitHub: {}\nConfig: {}",
            CURRENT_VERSION,
            std::env::consts::ARCH,
            install_mode,
            install_sec,
            os_ver.major,
            os_ver.minor,
            os_ver.build,
            priv_lbl,
            monitors.len(),
            prim_info,
            cfg.material,
            cfg.theme_mode,
            repo_disp,
            cfg_dir.display()
        )
    }

    pub(super) fn compute_topology_monitor_rects(
        monitors: &[MonitorDesc],
        area_x: f32,
        area_y: f32,
        area_w: f32,
        area_h: f32,
    ) -> Vec<(f32, f32, f32, f32)> {
        if monitors.is_empty() {
            return Vec::new();
        }
        let min_x = monitors.iter().map(|m| m.bounds.left).min().unwrap_or(0);
        let min_y = monitors.iter().map(|m| m.bounds.top).min().unwrap_or(0);
        let max_x = monitors.iter().map(|m| m.bounds.right).max().unwrap_or(1920);
        let max_y = monitors.iter().map(|m| m.bounds.bottom).max().unwrap_or(1080);
        let span_w = (max_x - min_x).max(1) as f32;
        let span_h = (max_y - min_y).max(1) as f32;
        let scale = ((area_w - 36.0) / span_w).min((area_h - 32.0) / span_h).max(0.001);
        let ox = area_x + (area_w - span_w * scale) * 0.5;
        let oy = area_y + (area_h - span_h * scale) * 0.5;
        monitors
            .iter()
            .map(|m| {
                let raw_x = ox + (m.bounds.left - min_x) as f32 * scale;
                let raw_y = oy + (m.bounds.top - min_y) as f32 * scale;
                let raw_w = m.width_px() as f32 * scale;
                let raw_h = m.height_px() as f32 * scale;
                let pad_x = if raw_w > 4.0 { (raw_w * 0.12).min(3.0) } else { (raw_w * 0.10).min(0.4) };
                let pad_y = if raw_h > 4.0 { (raw_h * 0.12).min(3.0) } else { (raw_h * 0.10).min(0.4) };
                let rx = raw_x + pad_x;
                let ry = raw_y + pad_y;
                let rw = (raw_w - pad_x * 2.0).max(raw_w.min(1.0)).max(0.5);
                let rh = (raw_h - pad_y * 2.0).max(raw_h.min(1.0)).max(0.5);
                (rx, ry, rw, rh)
            })
            .collect()
    }

    pub(super) fn compute_topology_external_badges(
        ext_badges: &[(usize, f32, f32, f32, f32, bool)],
        all_rects: &[(f32, f32, f32, f32)],
        area: (f32, f32, f32, f32),
    ) -> (Vec<(usize, f32, f32, f32, f32, bool)>, usize) {
        let (ax, ay, aw, ah) = area;
        let bw = 16.0f32;
        let bh = 14.0f32;
        let overlaps = |x0: f32, y0: f32, w0: f32, h0: f32, x1: f32, y1: f32, w1: f32, h1: f32| -> bool {
            x0 < x1 + w1 && x0 + w0 > x1 && y0 < y1 + h1 && y0 + h0 > y1
        };
        let is_clear_sized = |cx: f32,
                              cy: f32,
                              cw: f32,
                              ch: f32,
                              placed: &[(usize, f32, f32, f32, f32, bool)]|
         -> bool {
            cx >= ax + 1.0
                && cx + cw <= ax + aw - 1.0
                && cy >= ay + 1.0
                && cy + ch <= ay + ah - 1.0
                && !all_rects
                    .iter()
                    .any(|&(mx, my, mw, mh)| overlaps(cx, cy, cw, ch, mx, my, mw, mh))
                && !placed
                    .iter()
                    .any(|&(_, px, py, pw, ph, _)| overlaps(cx, cy, cw, ch, px, py, pw, ph))
        };
        let push_perimeter_strips = |cw: f32, ch: f32, out: &mut Vec<(f32, f32)>| {
            let top_y = ay + 1.0;
            let bot_y = (ay + ah - ch - 1.0).max(ay + 1.0);
            let mut col_x = ax + 1.0;
            while col_x + cw <= ax + aw - 1.0 {
                out.push((col_x, top_y));
                out.push((col_x, bot_y));
                col_x += cw + 2.0;
            }
            let left_x = ax + 1.0;
            let right_x = (ax + aw - cw - 1.0).max(ax + 1.0);
            let mut row_y = (top_y + ch + 2.0).min(ay + ah - ch - 1.0);
            while row_y + ch <= ay + ah - 1.0 {
                out.push((left_x, row_y));
                out.push((right_x, row_y));
                row_y += ch + 2.0;
            }
        };
        let mut placed: Vec<(usize, f32, f32, f32, f32, bool)> = Vec::new();
        let mut overflow_count = 0usize;
        for &(mi, rx, ry, rw, rh, is_pri) in ext_badges {
            let base_y = (ry + (rh - bh) * 0.5).clamp(ay + 1.0, (ay + ah - bh - 1.0).max(ay + 1.0));
            let base_rx = rx + rw + 4.0;
            let base_lx = rx - bw - 4.0;
            let mut candidates: Vec<(f32, f32)> = Vec::new();
            for step in 0..8 {
                let dx = step as f32 * (bw + 2.0);
                candidates.push((base_rx + dx, base_y));
                if step > 0 {
                    let dy = step as f32 * (bh + 2.0);
                    candidates.push((base_rx, base_y + dy));
                    candidates.push((base_rx, base_y - dy));
                }
            }
            for step in 0..6 {
                let dy = step as f32 * (bh + 2.0);
                candidates.push((base_lx, base_y + dy));
                if step > 0 {
                    candidates.push((base_lx, base_y - dy));
                }
            }
            // Margin strips along all 4 outer padding sides guaranteed by compute_topology_monitor_rects
            push_perimeter_strips(bw, bh, &mut candidates);
            // Full canvas grid sweep as final clean search at full readable 16x14 size
            let mut gx = ax + 2.0;
            while gx + bw <= ax + aw - 2.0 {
                let mut gy = ay + 2.0;
                while gy + bh <= ay + ah - 2.0 {
                    candidates.push((gx, gy));
                    gy += bh + 2.0;
                }
                gx += bw + 4.0;
            }

            if let Some((cx, cy)) = candidates
                .into_iter()
                .find(|&(cx, cy)| is_clear_sized(cx, cy, bw, bh, &placed))
            {
                placed.push((mi, cx, cy, bw, bh, is_pri));
            } else {
                // Only place zero-overlap full-size badges; count overflow instead of drawing overlapping glyphs.
                overflow_count += 1;
            }
        }
        (placed, overflow_count)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_fluent_hero_stage(
        hits: &mut Vec<HitItem>,
        icons: &mut IconCache,
        preview_apps: &[(String, String, isize)],
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        wp: Option<&WallpaperSnapshot>,
        tab: SettingsTab,
        detail_zoom: Option<DetailZoomKind>,
        demos: HeroPreviewDemos,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        dark: bool,
        hovered: Option<usize>,
        display_hz: u32,
        preview_scales: &[f32],
        preview_bounces: &[f32],
        preview_hover_phase: f32,
        preview_hover_int: &[f32],
        active_dim_hint: Option<&'static str>,
        c_clip: (f32, f32),
    ) -> Option<HeroMeta> {
        let fallback = wp
            .map(|w| w.fallback_color)
            .unwrap_or_else(|| if dark { Rgba::new(26, 30, 42, 1.0) } else { Rgba::new(224, 232, 242, 1.0) });

        // Clip cleanly to 12 DIP continuous squircle container using geometry layer
        let stage_rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        let layer_pushed = unsafe {
            if let Some(geo) = crate::render::create_squircle_geometry(&engine.d2d_factory, x, y, w, h, 12.0) {
                let mut params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: stage_rc,
                    geometricMask: ManuallyDrop::new(Some(geo.into())),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                dc.PushLayer(&params, None);
                ManuallyDrop::drop(&mut params.geometricMask);
                true
            } else {
                false
            }
        };

        fill_rect(dc, x, y, w, h, fallback);
        if let Some(ws) = wp {
            if let Some(ref bmp) = ws.bmp {
                draw_wallpaper_cover(dc, bmp, stage_rc, ws.fit);
            }
        }

        let is_dock = cfg.bar_style == BarStyle::FloatingDock;
        let is_top = cfg.bar_edge == BarEdge::Top;
        let is_vertical = cfg.bar_edge.is_vertical();

        // Compact readout badge (placed away from the anchored edge so it never overlaps)
        let readout = match active_dim_hint {
            Some(hint) => format!("{hint} · {}Hz", display_hz),
            None => format!(
                "{} px · {} px",
                cfg.bar_height,
                cfg.icon_size.round() as i32
            ),
        };
        let rw = (engine.measure_text_width(&readout, &engine.fonts.clock_date, 240.0, 22.0) + 18.0)
            .clamp(84.0, 240.0);
        let badge_y = if is_top { y + h - 30.0 } else { y + 8.0 };
        let badge_x = if cfg.bar_edge == BarEdge::Right {
            x + 8.0
        } else {
            x + w - rw - 8.0
        };
        fill_squircle_ctx(
            dc,
            badge_x,
            badge_y,
            rw,
            22.0,
            7.0,
            Rgba::new(14, 18, 28, 0.46),
        );
        stroke_squircle_ctx(
            dc,
            badge_x + 0.5,
            badge_y + 0.5,
            (rw - 1.0).max(1.0),
            21.0,
            6.5,
            1.0,
            Rgba::new(255, 255, 255, 0.22),
        );
        draw_text(
            dc,
            &readout,
            &engine.fonts.clock_date,
            badge_x + 8.0,
            badge_y,
            (rw - 16.0).max(20.0),
            22.0,
            Rgba::new(255, 255, 255, 0.94),
        );
        let bar_h_vis = (cfg.bar_height as f32 * 0.88).clamp(36.0, 62.0);
        let mut icon_sz_vis = (cfg.icon_size * 0.86).clamp(18.0, 38.0);
        let mut icon_gap_vis = (cfg.icon_gap * 0.84).clamp(4.0, 18.0);
        let margin_vis = if is_dock {
            (cfg.dock_margin * 0.72).clamp(8.0, 24.0)
        } else {
            0.0
        };
        let bar_y = if is_top {
            y + margin_vis
        } else {
            y + h - bar_h_vis - margin_vis
        };

        let show_p_search = cfg.effective_show_search(true);
        let show_p_task_view = cfg.effective_show_task_view(true);
        let show_p_ime = cfg.effective_show_ime(true);
        let show_p_notif = cfg.effective_show_notifications(true);
        let icon_count = PREVIEW_ICON_COUNT;
        let control_count = 1 + u32::from(show_p_search) + u32::from(show_p_task_view);
        let mut controls_w = control_count as f32 * (icon_sz_vis + icon_gap_vis);
        let mut icons_w = icon_count as f32 * icon_sz_vis + (icon_count - 1) as f32 * icon_gap_vis;
        let tray_w = 104.0
            + if tab == SettingsTab::Taskbar { 22.0 } else { 0.0 }
            + if show_p_ime { 16.0 } else { 0.0 }
            + if show_p_notif { 14.0 } else { 0.0 };
        let (bar_x, bar_w, bar_r) = if is_dock {
            let auto_bw = controls_w + icons_w + tray_w + cfg.dock_padding * 2.0 + 36.0;
            let max_bw = (w - 24.0).max(120.0);
            let min_bw = 300.0f32.min(max_bw);
            let bw = if cfg.dock_auto_width {
                auto_bw.clamp(min_bw, max_bw)
            } else {
                (w - 36.0).clamp(min_bw, max_bw)
            };
            let max_cluster_avail = (bw - tray_w - 24.0).max(60.0);
            if controls_w + icons_w > max_cluster_avail {
                let ratio = (max_cluster_avail / (controls_w + icons_w)).clamp(0.45, 1.0);
                icon_sz_vis = (icon_sz_vis * ratio).max(14.0);
                icon_gap_vis = (icon_gap_vis * ratio).max(3.0);
                controls_w = control_count as f32 * (icon_sz_vis + icon_gap_vis);
                icons_w = icon_count as f32 * icon_sz_vis + (icon_count - 1) as f32 * icon_gap_vis;
            }
            let bx = match cfg.icon_align {
                IconAlign::Left => x + 14.0,
                IconAlign::Right => x + w - bw - 14.0,
                IconAlign::Center => x + (w - bw) * 0.5,
            };
            let br = (cfg.dock_corner_radius * 0.85).clamp(4.0, bar_h_vis * 0.5);
            (bx, bw, br)
        } else {
            // Non-Dock Windows 11 mode: strictly flush edge-to-edge (0 inset, 0 radius)
            (x, w, 0.0)
        };
        let (bar_x, bar_y, bar_w, bar_h_vis, bar_r) = if is_vertical {
            let bw_vis = (cfg.bar_height as f32 * 0.72).clamp(32.0, 46.0);
            let m_vis = if is_dock {
                (cfg.dock_margin * 0.72).clamp(6.0, 18.0)
            } else {
                0.0
            };
            let bx = if cfg.bar_edge == BarEdge::Left {
                x + m_vis
            } else {
                x + w - bw_vis - m_vis
            };
            let (by, bh, br) = if is_dock {
                let bh = if cfg.dock_auto_width {
                    (h - 32.0).clamp(120.0, h - 16.0)
                } else {
                    (h - 20.0).clamp(120.0, h - 12.0)
                };
                (
                    y + (h - bh) * 0.5,
                    bh,
                    (cfg.dock_corner_radius * 0.85).clamp(4.0, bw_vis * 0.5),
                )
            } else {
                (y, h, 0.0)
            };
            (bx, by, bw_vis, bh, br)
        } else {
            (bar_x, bar_y, bar_w, bar_h_vis, bar_r)
        };

        let hero_mica = matches!(cfg.material, BackdropMaterial::Mica | BackdropMaterial::MicaAlt).then(|| {
            crate::render::MicaWallpaperCache {
                key: String::new(),
                bmp: wp.and_then(|w| w.bmp_blur_heavy.clone().or_else(|| w.bmp.clone())),
                fit: wp.map(|w| w.fit).unwrap_or(crate::render::WallpaperFit::Fill),
                fallback,
            }
        });
        let hero_crop = Some((
            D2D_RECT_F {
                left: bar_x - x,
                top: bar_y - y,
                right: bar_x - x + bar_w,
                bottom: bar_y - y + bar_h_vis,
            },
            w,
            h,
        ));
        if matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
            if let (Some(ws), Some(crop_arg)) = (wp, hero_crop) {
                let dst_bar = D2D_RECT_F {
                    left: bar_x,
                    top: bar_y,
                    right: bar_x + bar_w,
                    bottom: bar_y + bar_h_vis,
                };
                let fit = ws.fit;
                let blur_norm = cfg.glass_blur.clamp(0.0, 1.0);
                let blur_mix = crate::render::compute_glass_backdrop_opacity(cfg.material, cfg.glass_blur);
                if blur_mix > 0.01 {
                    if let Some(ref b_light) = ws.bmp_blur_light {
                        draw_wallpaper_crop_rounded(dc, b_light, fit, dst_bar, bar_r, crop_arg, blur_mix);
                    }
                    let heavy_t = if cfg.material == BackdropMaterial::LiquidGlass {
                        ((blur_norm - 0.25) / 0.75).clamp(0.0, 1.0) * 0.55
                    } else {
                        ((blur_norm - 0.15) / 0.85).clamp(0.0, 1.0)
                    };
                    if heavy_t > 0.01 {
                        if let Some(ref b_heavy) = ws.bmp_blur_heavy {
                            draw_wallpaper_crop_rounded(dc, b_heavy, fit, dst_bar, bar_r, crop_arg, heavy_t);
                        }
                    }
                }
            }
        }
        if is_dock {
            crate::render::draw_atrium_dock_glass_ex(
                dc,
                bar_x,
                bar_y,
                bar_w,
                bar_h_vis,
                bar_r,
                pal.bar_tint,
                pal,
                cfg.material,
                cfg.dock_shadow_strength,
                cfg.dock_highlight_strength,
                hero_mica.as_ref(),
                hero_crop,
                None,
            );
        } else {
            crate::render::draw_bar_material_surface(
                dc,
                bar_x,
                bar_y,
                bar_w,
                bar_h_vis,
                0.0,
                pal.bar_tint,
                pal,
                cfg.material,
                hero_mica.as_ref(),
                hero_crop,
                None,
            );
        }

        let pitch = icon_sz_vis + icon_gap_vis;
        let cluster_w = controls_w + icons_w;
        let cluster_x = if is_dock {
            let side_pad_vis = crate::taskbar::window::compute_dock_side_padding(
                cfg.dock_padding * 0.85,
                cfg.dock_corner_radius * 0.85,
                bar_h_vis,
            );
            bar_x + side_pad_vis
        } else {
            match cfg.icon_align {
                IconAlign::Left => bar_x + 16.0,
                IconAlign::Right => (bar_x + bar_w - tray_w - 18.0 - cluster_w).max(bar_x + 16.0),
                IconAlign::Center => (bar_x + (bar_w - cluster_w) * 0.5)
                    .clamp(bar_x + 16.0, (bar_x + bar_w - tray_w - 16.0 - cluster_w).max(bar_x + 16.0)),
            }
        };
        let origin_x = cluster_x + controls_w;
        let mut demo_target_pos = (origin_x + icon_sz_vis * 1.5, bar_y + bar_h_vis * 0.5);
        if is_vertical {
            let v_cx = bar_x + bar_w * 0.5;
            let v_icon = (cfg.icon_size * 0.72).clamp(14.0, (bar_w - 8.0).max(14.0));
            let v_gap = (cfg.icon_gap * 0.65).clamp(2.5, 10.0);
            let mut top_y = bar_y + if is_dock { 12.0 } else { 10.0 };
            draw_win11_start_emblem(dc, v_cx, top_y + v_icon * 0.42, v_icon * 0.78, dark, false, false);
            top_y += v_icon + 4.0;
            if show_p_search {
                draw_win11_search_icon(dc, v_cx, top_y + v_icon * 0.42, v_icon * 0.68, pal.text_primary);
                top_y += v_icon + 4.0;
            }
            let lane_top = top_y + 4.0;
            let lane_bot = (bar_y + bar_h_vis - 40.0).max(lane_top + v_icon);
            let max_slots = (((lane_bot - lane_top + v_gap) / (v_icon + v_gap)).floor() as usize).clamp(1, 4);
            let used_h = max_slots as f32 * v_icon + (max_slots.saturating_sub(1)) as f32 * v_gap;
            let mut vy = match cfg.icon_align {
                IconAlign::Left => lane_top,
                IconAlign::Center => lane_top + (lane_bot - lane_top - used_h).max(0.0) * 0.5,
                IconAlign::Right => (lane_bot - used_h).max(lane_top),
            };
            let left_bar = cfg.bar_edge == BarEdge::Left;
            let v_plate_style = crate::taskbar::window::compute_control_plate_style(
                cfg.bar_style,
                cfg.material,
                dark,
                None,
            );
            let v_colors = [
                Rgba::new(56, 146, 232, 1.0),
                Rgba::new(224, 118, 72, 1.0),
                Rgba::new(42, 168, 124, 1.0),
                Rgba::new(168, 85, 247, 1.0),
            ];
            let now_instant = Instant::now();
            let v_motion = if let Some(started) = demos.alert_started {
                crate::taskbar::attention::attention_motion(Some(started), now_instant)
            } else {
                crate::taskbar::attention::AttentionMotion {
                    active: true,
                    ..Default::default()
                }
            };
            for vi in 0..max_slots {
                let slot_cy = vy + v_icon * 0.5;
                if vi == 1 {
                    demo_target_pos = (v_cx, slot_cy);
                }
                let plate_w = (bar_w - 6.0).max(v_icon + 4.0);
                let plate_h = v_icon + 6.0;
                let plate_x = v_cx - plate_w * 0.5;
                let plate_y = slot_cy - plate_h * 0.5;
                let is_alert = tab == SettingsTab::Taskbar && vi == 2;
                let attn = if is_alert {
                    crate::taskbar::attention::AttentionFrame::for_taskbar(
                        cfg.effective_notification_icon_effect(),
                        cfg.taskbar_alert_style,
                        v_motion,
                        true,
                        dark,
                        cfg.animations_enabled,
                    )
                } else {
                    crate::taskbar::attention::AttentionFrame::neutral()
                };
                if vi == 0 {
                    fill_round_rect(dc, plate_x, plate_y, plate_w, plate_h, 6.0, v_plate_style.active_fill);
                    if v_plate_style.active_border.a > 0.005 {
                        stroke_round_rect(
                            dc,
                            plate_x + 0.5,
                            plate_y + 0.5,
                            plate_w - 1.0,
                            plate_h - 1.0,
                            6.0,
                            1.0,
                            v_plate_style.active_border,
                        );
                    }
                }
                if is_alert {
                    if let Some(glow) = attn.glow_color {
                        crate::taskbar::attention::draw_taskbar_attention_glow_vertical(
                            dc, plate_x, plate_y, plate_w, plate_h, 6.0, left_bar, glow,
                        );
                    }
                    if attn.plate_fill.a > 0.0 {
                        fill_round_rect(dc, plate_x, plate_y, plate_w, plate_h, 6.0, attn.plate_fill);
                    }
                    if attn.plate_border.a > 0.0 {
                        stroke_round_rect(
                            dc,
                            plate_x + 0.5,
                            plate_y + 0.5,
                            plate_w - 1.0,
                            plate_h - 1.0,
                            6.0,
                            1.0,
                            attn.plate_border,
                        );
                    }
                }
                let lift_dir = if left_bar { 1.0 } else { -1.0 };
                let icx = v_cx + if is_alert { 4.5 * attn.lift * lift_dir } else { 0.0 };
                let iw = v_icon * attn.scale_x;
                let ih = v_icon * attn.scale_y;
                let ix = icx - iw * 0.5;
                let iy = slot_cy - ih * 0.5;
                if let Some(bmp) = preview_apps
                    .get(vi)
                    .and_then(|(key, path, hwnd)| icons.get_or_extract(dc, key, path, *hwnd))
                {
                    draw_bitmap(
                        dc,
                        &bmp,
                        D2D_RECT_F {
                            left: ix,
                            top: iy,
                            right: ix + iw,
                            bottom: iy + ih,
                        },
                    );
                } else {
                    fill_round_rect(dc, ix, iy, iw, ih, 5.0, v_colors[vi % v_colors.len()]);
                }
                if let Some(badge_col) = attn.badge_color {
                    crate::taskbar::attention::draw_taskbar_attention_badge(
                        dc,
                        ix + iw,
                        iy,
                        v_icon,
                        badge_col,
                        dark,
                        attn.pulse,
                    );
                }
                if vi == 0 || is_alert || vi == 1 {
                    let pill_col = if let Some(pc) = attn.pill_color {
                        pc
                    } else if vi == 0 {
                        fc.accent
                    } else {
                        pal.text_secondary.with_alpha(0.65)
                    };
                    let pill_h = if vi == 0 || attn.pill_color.is_some() {
                        (v_icon * 0.52).clamp(8.0, 14.0)
                    } else {
                        5.0
                    };
                    let pill_x = if left_bar {
                        plate_x + 1.5
                    } else {
                        plate_x + plate_w - 4.0
                    };
                    fill_round_rect(dc, pill_x, slot_cy - pill_h * 0.5, 2.5, pill_h, 1.25, pill_col);
                }
                vy += v_icon + v_gap;
            }
            draw_text(
                dc,
                "16:40",
                &engine.fonts.clock_date,
                bar_x + 2.0,
                bar_y + bar_h_vis - 28.0,
                (bar_w - 4.0).max(16.0),
                14.0,
                pal.text_primary,
            );
            if show_p_notif {
                draw_text(
                    dc,
                    "\u{EA8F}",
                    &engine.fonts.icon_xs,
                    bar_x + 2.0,
                    bar_y + bar_h_vis - 14.0,
                    (bar_w - 4.0).max(12.0),
                    12.0,
                    pal.text_secondary,
                );
            }
        } else {
            let bar_cy = bar_y + bar_h_vis * 0.5;
            draw_win11_start_emblem(
                dc,
                cluster_x + icon_sz_vis * 0.5,
                bar_cy,
                icon_sz_vis * 0.80,
                dark,
                false,
                false,
            );
            if show_p_search {
                draw_win11_search_icon(
                    dc,
                    cluster_x + icon_sz_vis + icon_gap_vis + icon_sz_vis * 0.5,
                    bar_cy,
                    icon_sz_vis * 0.68,
                    pal.text_primary,
                );
            }
            if show_p_task_view {
                let offset = (1 + u32::from(show_p_search)) as f32 * pitch;
                crate::render::draw_win11_task_view_icon(
                    dc,
                    cluster_x + offset + icon_sz_vis * 0.5,
                    bar_cy,
                    icon_sz_vis * 0.78,
                    dark,
                    false,
                    false,
                );
            }
            let mut eff_bounces = vec![0.0f32; icon_count];
            for i in 0..icon_count {
                let click_b = preview_bounces.get(i).copied().unwrap_or(0.0);
                let hb_inten = preview_hover_int.get(i).copied().unwrap_or(0.0);
                let (hb_lift, _) = eval_hover_bounce_wave(preview_hover_phase, hb_inten, cfg.hover_bounce_height);
                eff_bounces[i] = click_b + hb_lift;
            }
            let mut slots = compute_dock_slots(
                &preview_scales[..icon_count.min(preview_scales.len())],
                &eff_bounces,
                icon_sz_vis,
                icon_gap_vis,
                origin_x,
                bar_y,
                bar_h_vis,
                0.0,
                is_top,
            );
            if let Some(sl1) = slots.get(1) {
                demo_target_pos = (sl1.center_x, sl1.center_y);
            }
            let clip_right = (bar_x + bar_w - tray_w - 8.0).max(origin_x + 40.0).min(x + w - 4.0);
            let left_limit = origin_x.max(bar_x + 6.0);
            Self::constrain_preview_slots(&mut slots, left_limit, clip_right);
            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: bar_x.max(x),
                        top: y,
                        right: clip_right,
                        bottom: y + h,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
            Self::draw_specimen_icons(
                hits,
                icons,
                preview_apps,
                dc,
                cfg,
                tab,
                demos,
                &slots,
                hovered,
                is_top,
                is_dock,
                bar_y,
                bar_h_vis,
                icon_sz_vis,
                icon_gap_vis,
                dark,
                fc.accent,
                c_clip,
            );
            unsafe {
                dc.PopAxisAlignedClip();
            }
            if is_dock {
                let sep_x = bar_x + bar_w - tray_w - 8.0;
                if sep_x > origin_x + 20.0 {
                    let sep_h = (bar_h_vis * 0.46).max(12.0);
                    let sep_y = bar_y + (bar_h_vis - sep_h) * 0.5;
                    let sep_col = if dark {
                        Rgba::new(255, 255, 255, 0.26)
                    } else {
                        Rgba::new(0, 0, 0, 0.14)
                    };
                    fill_rect(dc, sep_x, sep_y, 1.0, sep_h, sep_col);
                }
            }

            let mut dot_x = bar_x + bar_w - tray_w;
            if tab == SettingsTab::Taskbar {
                let tray_eff = cfg.effective_tray_notification_effect();
                let now_inst = Instant::now();
                let tr_w = 18.0;
                let tr_h = (bar_h_vis - 8.0).clamp(18.0, 26.0);
                let tr_x = dot_x;
                let tr_y = bar_y + (bar_h_vis - tr_h) * 0.5;
                let tr_motion = if let Some(started) = demos.alert_started {
                    crate::taskbar::attention::attention_motion(Some(started), now_inst)
                } else {
                    crate::taskbar::attention::AttentionMotion {
                        active: true,
                        pulse: 0.45,
                        flash: 0.45,
                        ..Default::default()
                    }
                };
                let (tray_alpha, lift_y) = match tray_eff {
                    TrayNotificationEffect::NativeBlink => {
                        let blink_dim = demos.alert_started.is_some_and(|st| {
                            let el = now_inst.saturating_duration_since(st).as_secs_f32();
                            ((el * 2.0) as u32) % 2 == 1
                        });
                        if demos.alert_started.is_none() {
                            stroke_round_rect(
                                dc,
                                tr_x + 0.5,
                                tr_y + 0.5,
                                tr_w - 1.0,
                                tr_h - 1.0,
                                5.0,
                                1.0,
                                Rgba::new(251, 146, 60, 0.55),
                            );
                        }
                        (if blink_dim { 0.08 } else { 1.0 }, 0.0)
                    }
                    TrayNotificationEffect::Breathe
                    | TrayNotificationEffect::Flash
                    | TrayNotificationEffect::Bounce => {
                        let tf = crate::taskbar::attention::AttentionFrame::for_tray(
                            tray_eff,
                            tr_motion,
                            dark,
                            cfg.animations_enabled,
                        );
                        if tf.plate_fill.a > 0.005 {
                            fill_round_rect(dc, tr_x, tr_y, tr_w, tr_h, 5.0, tf.plate_fill);
                        }
                        if tf.plate_border.a > 0.005 {
                            stroke_round_rect(
                                dc,
                                tr_x + 0.5,
                                tr_y + 0.5,
                                tr_w - 1.0,
                                tr_h - 1.0,
                                5.0,
                                1.0,
                                tf.plate_border,
                            );
                        }
                        let dir = if is_top { 1.0 } else { -1.0 };
                        (tf.opacity, 5.0 * tf.lift * dir)
                    }
                    TrayNotificationEffect::Off => (0.42, 0.0),
                };
                draw_text(
                    dc,
                    "\u{E8BD}",
                    &engine.fonts.icon_xs,
                    tr_x,
                    tr_y + lift_y,
                    tr_w,
                    tr_h,
                    if tray_eff == TrayNotificationEffect::Off {
                        pal.text_secondary.with_alpha(tray_alpha)
                    } else {
                        pal.text_primary.with_alpha(tray_alpha)
                    },
                );
                dot_x += 22.0;
            }
            if show_p_ime {
                draw_text(
                    dc,
                    "中",
                    &engine.fonts.clock_date,
                    dot_x,
                    bar_y,
                    14.0,
                    bar_h_vis,
                    pal.text_secondary,
                );
                dot_x += 15.0;
            }
            for (show, glyph) in [
                (cfg.show_bar_wifi, "\u{E701}"),
                (cfg.show_bar_volume, crate::render::volume_level_glyph(0.85, false)),
                (cfg.show_bar_battery, crate::render::battery_level_glyph(85, false)),
            ] {
                if show {
                    draw_text(
                        dc,
                        glyph,
                        &engine.fonts.icon_sm,
                        dot_x,
                        bar_y,
                        14.0,
                        bar_h_vis,
                        pal.text_secondary,
                    );
                    dot_x += 13.0 + cfg.tray_outer_gap * 0.35;
                }
            }
            let clock_px = bar_x + bar_w - if show_p_notif { 58.0 } else { 46.0 };
            draw_text(
                dc,
                "16:40",
                &engine.fonts.clock_date,
                clock_px,
                bar_y,
                40.0,
                bar_h_vis,
                pal.text_primary,
            );
            if show_p_notif {
                draw_text(
                    dc,
                    "\u{EA8F}",
                    &engine.fonts.icon_xs,
                    bar_x + bar_w - 18.0,
                    bar_y,
                    12.0,
                    bar_h_vis,
                    pal.text_secondary,
                );
            }
        }

        // P0-3: Independent Flyout Material preview mini-card inside Material Hero Stage
        if tab == SettingsTab::Material && cfg.flyout_material_independent {
            let fw = 156.0f32.min((w - 36.0).max(112.0));
            let fh = 84.0f32;
            let mut fx = if is_vertical && cfg.bar_edge == BarEdge::Left {
                (bar_x + bar_w + 18.0).min(x + w - fw - 12.0)
            } else if is_vertical {
                (bar_x - fw - 18.0).max(x + 12.0)
            } else {
                (x + w - fw - 14.0).max(x + 12.0)
            };
            let fy = if is_vertical {
                y + (h - fh) * 0.5
            } else if is_top {
                (bar_y + bar_h_vis + 14.0).min(y + h - fh - 10.0)
            } else {
                (bar_y - fh - 12.0).max(y + 36.0)
            };
            if detail_zoom.is_some() && fx + fw > x + w - 196.0 {
                fx = (x + w - 196.0 - fw).max(x + 12.0);
            }
            let fly_mat = cfg.effective_flyout_material();
            let fly_blur = cfg.effective_flyout_glass_blur();
            let fly_pal = ThemePalette::for_flyout(cfg);
            let fly_crop = Some((
                D2D_RECT_F {
                    left: (fx - x).max(0.0),
                    top: (fy - y).max(0.0),
                    right: (fx - x + fw).min(w),
                    bottom: (fy - y + fh).min(h),
                },
                w,
                h,
            ));
            if matches!(fly_mat, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                if let (Some(ws), Some(crop_arg)) = (wp, fly_crop) {
                    let dst_fly = D2D_RECT_F {
                        left: fx,
                        top: fy,
                        right: fx + fw,
                        bottom: fy + fh,
                    };
                    let blur_mix = crate::render::compute_glass_backdrop_opacity(fly_mat, fly_blur);
                    if blur_mix > 0.01 {
                        if let Some(ref b_light) = ws.bmp_blur_light {
                            draw_wallpaper_crop_rounded(dc, b_light, ws.fit, dst_fly, 10.0, crop_arg, blur_mix);
                        }
                        let heavy_t = if fly_mat == BackdropMaterial::LiquidGlass {
                            ((fly_blur - 0.25) / 0.75).clamp(0.0, 1.0) * 0.55
                        } else {
                            ((fly_blur - 0.15) / 0.85).clamp(0.0, 1.0)
                        };
                        if heavy_t > 0.01 {
                            if let Some(ref b_heavy) = ws.bmp_blur_heavy {
                                draw_wallpaper_crop_rounded(dc, b_heavy, ws.fit, dst_fly, 10.0, crop_arg, heavy_t);
                            }
                        }
                    }
                }
            }
            let fly_mica = matches!(fly_mat, BackdropMaterial::Mica | BackdropMaterial::MicaAlt).then(|| {
                crate::render::MicaWallpaperCache {
                    key: String::new(),
                    bmp: wp.and_then(|w| w.bmp_blur_heavy.clone().or_else(|| w.bmp.clone())),
                    fit: wp.map(|w| w.fit).unwrap_or(crate::render::WallpaperFit::Fill),
                    fallback,
                }
            });
            crate::render::draw_bar_material_surface(
                dc,
                fx,
                fy,
                fw,
                fh,
                10.0,
                fly_pal.flyout_tint,
                &fly_pal,
                fly_mat,
                fly_mica.as_ref(),
                fly_crop,
                None,
            );
            let mat_lbl = match fly_mat {
                BackdropMaterial::LiquidGlass => "Liquid Glass",
                BackdropMaterial::Acrylic => "Acrylic",
                BackdropMaterial::Mica => "Mica",
                BackdropMaterial::MicaAlt => "Mica Alt",
                BackdropMaterial::Solid => "Solid",
            };
            let hdr_txt = if demos.lang == Lang::ZhCn {
                format!("浮层 · {mat_lbl}")
            } else {
                format!("Flyout · {mat_lbl}")
            };
            draw_text(
                dc,
                &hdr_txt,
                &engine.fonts.clock_date,
                fx + 10.0,
                fy + 6.0,
                fw - 20.0,
                15.0,
                fly_pal.text_secondary,
            );
            let tile_w = ((fw - 26.0) * 0.5).max(36.0);
            fill_round_rect(dc, fx + 10.0, fy + 26.0, tile_w, 26.0, 6.0, fly_pal.accent);
            draw_text(dc, "\u{E701}", &engine.fonts.icon_xs, fx + 10.0, fy + 26.0, tile_w, 26.0, fly_pal.accent_text);
            fill_round_rect(dc, fx + 16.0 + tile_w, fy + 26.0, tile_w, 26.0, 6.0, fly_pal.card_hover);
            draw_text(dc, "\u{E702}", &engine.fonts.icon_xs, fx + 16.0 + tile_w, fy + 26.0, tile_w, 26.0, fly_pal.text_primary);
            fill_round_rect(dc, fx + 10.0, fy + 61.0, fw - 20.0, 6.0, 3.0, fly_pal.card_hover);
            fill_round_rect(dc, fx + 10.0, fy + 61.0, (fw - 20.0) * 0.62, 6.0, 3.0, fly_pal.accent);
        }

        // P0-2: Live Window Minimize Animation Demo inside Taskbar Hero Stage
        if let Some(t_raw) = demos.win_anim_t {
            let t = t_raw.clamp(0.0, 1.0);
            let (tx, ty) = demo_target_pos;
            let mw = 112.0f32;
            let mh = 68.0f32;
            let rest_cx = x + w * 0.5;
            let rest_cy = if is_top {
                (bar_y + bar_h_vis + mh * 0.5 + 18.0).min(y + h - mh * 0.5 - 8.0)
            } else {
                (y + (bar_y - y) * 0.44).clamp(y + mh * 0.5 + 8.0, (bar_y - mh * 0.5 - 8.0).max(y + mh * 0.5 + 8.0))
            };
            let win_bg = if dark { Rgba::new(34, 40, 56, 0.94) } else { Rgba::new(248, 250, 254, 0.95) };
            let win_bd = if dark { Rgba::new(255, 255, 255, 0.24) } else { Rgba::new(0, 0, 0, 0.16) };
            let bar_bg = if dark { Rgba::new(48, 56, 76, 0.95) } else { Rgba::new(230, 236, 246, 0.95) };
            match cfg.window_anim_style {
                WindowAnimStyle::Native | WindowAnimStyle::DockScale => {
                    let is_scale = cfg.window_anim_style == WindowAnimStyle::DockScale;
                    let e = 1.0 - (1.0 - t).powi(3);
                    let sc = if is_scale { 1.0 - 0.84 * e } else { 1.0 - 0.46 * e };
                    let move_k = if is_scale { e } else { e * 0.46 };
                    let alpha = if is_scale { (1.0 - t * 0.82).max(0.08) } else { (1.0 - t).powf(1.25).max(0.04) };
                    let cur_w = (mw * sc).max(12.0);
                    let cur_h = (mh * sc).max(8.0);
                    let cur_x = rest_cx + (tx - rest_cx) * move_k - cur_w * 0.5;
                    let cur_y = rest_cy + (ty - rest_cy) * move_k - cur_h * 0.5;
                    fill_round_rect(dc, cur_x, cur_y, cur_w, cur_h, (8.0 * sc).max(2.0), win_bg.with_alpha(win_bg.a * alpha));
                    stroke_round_rect(dc, cur_x + 0.5, cur_y + 0.5, (cur_w - 1.0).max(1.0), (cur_h - 1.0).max(1.0), (8.0 * sc).max(2.0), 1.0, win_bd.with_alpha(win_bd.a * alpha));
                    fill_round_rect(dc, cur_x + 2.0 * sc, cur_y + 2.0 * sc, (cur_w - 4.0 * sc).max(4.0), (14.0 * sc).max(3.0), (4.0 * sc).max(1.0), bar_bg.with_alpha(bar_bg.a * alpha));
                    fill_round_rect(dc, cur_x + 10.0 * sc, cur_y + 24.0 * sc, (cur_w * 0.62).max(4.0), (6.0 * sc).max(2.0), 2.0, fc.accent.with_alpha(0.65 * alpha));
                    fill_round_rect(dc, cur_x + 10.0 * sc, cur_y + 36.0 * sc, (cur_w * 0.44).max(3.0), (5.0 * sc).max(2.0), 2.0, pal.text_secondary.with_alpha(0.40 * alpha));
                }
                WindowAnimStyle::MacGenie | WindowAnimStyle::MacSuck => {
                    let suck = cfg.window_anim_style == WindowAnimStyle::MacSuck;
                    const STRIPS: usize = 8;
                    let strip_h = mh / STRIPS as f32;
                    for row in 0..STRIPS {
                        let lead = if is_top { row } else { STRIPS - 1 - row };
                        let delay = lead as f32 / (STRIPS - 1) as f32 * if suck { 0.24 } else { 0.38 };
                        let u = ((t - delay) / (1.0 - delay)).clamp(0.0, 1.0);
                        let e = if suck { u.powf(1.35) } else { u * u * (3.0 - 2.0 * u) };
                        let neck = if suck { (1.0 - e * 0.88).max(0.10) } else { (1.0 - 0.86 * e * e).max(0.12) };
                        let sw = (mw * neck).max(10.0);
                        let sh = (strip_h + 0.8) * (1.0 - 0.35 * e);
                        let src_cy = rest_cy - mh * 0.5 + (row as f32 + 0.5) * strip_h;
                        let sy = src_cy + (ty - src_cy) * e - sh * 0.5;
                        let sx = rest_cx + (tx - rest_cx) * e - sw * 0.5;
                        let alpha = (1.0 - e * 0.72).clamp(0.15, 1.0);
                        let col = if row <= 1 { bar_bg } else { win_bg };
                        fill_round_rect(dc, sx, sy, sw, sh, 2.0, col.with_alpha(col.a * alpha));
                        if row == 3 {
                            fill_round_rect(dc, sx + sw * 0.14, sy + sh * 0.25, sw * 0.55, (sh * 0.5).max(2.0), 1.5, fc.accent.with_alpha(0.65 * alpha));
                        }
                    }
                }
                WindowAnimStyle::None => {
                    if t < 0.22 {
                        let wx = rest_cx - mw * 0.5;
                        let wy = rest_cy - mh * 0.5;
                        fill_round_rect(dc, wx, wy, mw, mh, 8.0, win_bg);
                        stroke_round_rect(dc, wx + 0.5, wy + 0.5, mw - 1.0, mh - 1.0, 8.0, 1.0, win_bd);
                        fill_round_rect(dc, wx + 2.0, wy + 2.0, mw - 4.0, 14.0, 4.0, bar_bg);
                    } else if t < 0.85 {
                        let lbl = if demos.lang == Lang::ZhCn { "无动画 · 瞬间收起" } else { "Instant · Zero delay" };
                        let pw = 122.0;
                        fill_squircle_ctx(dc, rest_cx - pw * 0.5, rest_cy - 12.0, pw, 24.0, 7.0, Rgba::new(14, 18, 28, 0.52));
                        draw_text(dc, lbl, &engine.fonts.clock_date, rest_cx - pw * 0.5, rest_cy - 12.0, pw, 24.0, Rgba::new(255, 255, 255, 0.94));
                    }
                }
            }
        }

        // Context-targeted 2.5x Detail Loupe ONLY while dragging fine-detail sliders
        if let Some(zoom_kind) = detail_zoom {
            let zw = 176.0;
            let zh = 84.0;
            let zx = (x + w - zw - 12.0).max(x + 12.0);
            let zy = if is_top {
                bar_y + bar_h_vis + 14.0
            } else {
                (bar_y - zh - 12.0).max(y + 40.0)
            };
            fill_round_rect(dc, zx, zy, zw, zh, 8.0, Rgba::new(16, 20, 30, 0.94));
            let lx = zx + 10.0;
            let ly = zy + 24.0;
            let lw = zw - 20.0;
            let lh = zh - 32.0;
            let blur_norm = cfg.glass_blur.clamp(0.0, 1.0);
            let blur_mix = crate::render::compute_glass_backdrop_opacity(cfg.material, cfg.glass_blur);
            let heavy_t = if cfg.material == BackdropMaterial::LiquidGlass {
                ((blur_norm - 0.25) / 0.75).clamp(0.0, 1.0) * 0.55
            } else {
                ((blur_norm - 0.15) / 0.85).clamp(0.0, 1.0)
            };
            let draw_zoomed_wp = |dx: f32, dy: f32, dw: f32, dh: f32, r_px: f32, with_blur: bool| {
                let dst_zoom = D2D_RECT_F {
                    left: dx,
                    top: dy,
                    right: dx + dw,
                    bottom: dy + dh,
                };
                if let Some(ws) = wp {
                    let crop_w = (dw / 2.5).max(16.0).min(w);
                    let crop_h = (dh / 2.5).max(12.0).min(h);
                    let cl = (bar_x - x + bar_w * 0.48).clamp(0.0, (w - crop_w).max(0.0));
                    let ct = (bar_y - y).clamp(0.0, (h - crop_h).max(0.0));
                    let zoom_crop = (
                        D2D_RECT_F {
                            left: cl,
                            top: ct,
                            right: cl + crop_w,
                            bottom: ct + crop_h,
                        },
                        w,
                        h,
                    );
                    if let Some(ref b_sharp) = ws.bmp {
                        draw_wallpaper_crop_rounded(dc, b_sharp, ws.fit, dst_zoom, r_px, zoom_crop, 1.0);
                    }
                    if with_blur && blur_mix > 0.01 {
                        if let Some(ref b_light) = ws.bmp_blur_light {
                            draw_wallpaper_crop_rounded(dc, b_light, ws.fit, dst_zoom, r_px, zoom_crop, blur_mix);
                        }
                        if heavy_t > 0.01 {
                            if let Some(ref b_heavy) = ws.bmp_blur_heavy {
                                draw_wallpaper_crop_rounded(dc, b_heavy, ws.fit, dst_zoom, r_px, zoom_crop, heavy_t);
                            }
                        }
                    }
                } else {
                    crate::render::fill_vertical_gradient_round_rect(
                        dc,
                        dx,
                        dy,
                        dw,
                        dh,
                        r_px,
                        Rgba::new(40, 118, 206, 0.92),
                        Rgba::new(64, 152, 232, 0.88),
                        Rgba::new(30, 88, 168, 0.94),
                    );
                }
            };

            let clip_rc = D2D_RECT_F {
                left: lx,
                top: ly,
                right: lx + lw,
                bottom: ly + lh,
            };
            unsafe {
                dc.PushAxisAlignedClip(&clip_rc, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            match zoom_kind {
                DetailZoomKind::SurfaceClarity | DetailZoomKind::FlyoutClarity => {
                    let is_fly = zoom_kind == DetailZoomKind::FlyoutClarity;
                    let lr = if is_fly {
                        12.0
                    } else if is_dock {
                        (cfg.dock_corner_radius * 0.9).clamp(4.0, 20.0)
                    } else {
                        0.0
                    };
                    let z_mat = if is_fly { cfg.effective_flyout_material() } else { cfg.material };
                    let z_blur = if is_fly { cfg.effective_flyout_glass_blur() } else { cfg.glass_blur };
                    let z_pal = if is_fly { ThemePalette::for_flyout(cfg) } else { *pal };
                    let z_tint = if is_fly { z_pal.flyout_tint } else { z_pal.bar_tint };
                    if matches!(z_mat, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                        if let Some(ws) = wp {
                            let crop_w = (lw / 2.5).max(16.0).min(w);
                            let crop_h = (lh / 2.5).max(12.0).min(h);
                            let cl = (bar_x - x + bar_w * 0.48).clamp(0.0, (w - crop_w).max(0.0));
                            let ct = (bar_y - y).clamp(0.0, (h - crop_h).max(0.0));
                            let zoom_crop = (
                                D2D_RECT_F { left: cl, top: ct, right: cl + crop_w, bottom: ct + crop_h },
                                w,
                                h,
                            );
                            let dst_zoom = D2D_RECT_F { left: lx, top: ly, right: lx + lw, bottom: ly + lh };
                            let z_mix = crate::render::compute_glass_backdrop_opacity(z_mat, z_blur);
                            let z_heavy = if z_mat == BackdropMaterial::LiquidGlass {
                                ((z_blur - 0.25) / 0.75).clamp(0.0, 1.0) * 0.55
                            } else {
                                ((z_blur - 0.15) / 0.85).clamp(0.0, 1.0)
                            };
                            if let Some(ref b_sharp) = ws.bmp {
                                draw_wallpaper_crop_rounded(dc, b_sharp, ws.fit, dst_zoom, lr, zoom_crop, 1.0);
                            }
                            if z_mix > 0.01 {
                                if let Some(ref b_light) = ws.bmp_blur_light {
                                    draw_wallpaper_crop_rounded(dc, b_light, ws.fit, dst_zoom, lr, zoom_crop, z_mix);
                                }
                                if z_heavy > 0.01 {
                                    if let Some(ref b_heavy) = ws.bmp_blur_heavy {
                                        draw_wallpaper_crop_rounded(dc, b_heavy, ws.fit, dst_zoom, lr, zoom_crop, z_heavy);
                                    }
                                }
                            }
                        } else {
                            draw_zoomed_wp(lx, ly, lw, lh, lr, true);
                        }
                    }
                    if is_fly {
                        crate::render::draw_bar_material_surface(
                            dc, lx, ly, lw, lh, lr, z_tint, &z_pal, z_mat, None, None, None,
                        );
                    } else if is_dock {
                        crate::render::draw_atrium_dock_glass(
                            dc,
                            lx,
                            ly,
                            lw,
                            lh,
                            lr,
                            z_tint,
                            &z_pal,
                            z_mat,
                            cfg.dock_shadow_strength,
                            cfg.dock_highlight_strength,
                        );
                    } else {
                        draw_glass_surface(
                            dc,
                            lx,
                            ly,
                            lw,
                            lh,
                            0.0,
                            z_tint,
                            &z_pal,
                            z_mat,
                        );
                    }
                }
                DetailZoomKind::EdgeHighlight => {
                    // Dark high-contrast slate exterior so the magnified 2.5x glass border pops unmistakably
                    fill_round_rect(dc, lx, ly, lw, lh, 4.0, Rgba::new(14, 19, 28, 1.0));
                    let bx = lx + 18.0;
                    let by = ly + 13.0;
                    let bw = lw + 20.0;
                    let bh = lh + 20.0;
                    let mr = if is_dock { (bar_r * 1.9).clamp(10.0, 32.0) } else { 0.0 };
                    if matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                        draw_zoomed_wp(bx, by, bw, bh, mr, true);
                    }
                    if pal.bar_tint.a > 0.002 || !matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                        fill_round_rect(dc, bx, by, bw, bh, mr, pal.bar_tint);
                    }
                    let hi = if cfg.liquid_specular { cfg.dock_highlight_strength.clamp(0.0, 1.0) } else { 0.0 };
                    let sheen_a = (0.055 * hi).clamp(0.0, 0.075);
                    if sheen_a > 0.002 {
                        crate::render::fill_vertical_gradient_round_rect(
                            dc,
                            bx,
                            by,
                            bw,
                            20.0,
                            mr,
                            Rgba::new(255, 255, 255, sheen_a),
                            Rgba::new(255, 255, 255, sheen_a * 0.25),
                            Rgba::new(255, 255, 255, 0.0),
                        );
                    }
                    // 2.5x magnified outer specular stroke (~2.6px wide) matching Atrium catchlight
                    if cfg.liquid_specular {
                        let rim_tl = (0.34 + 0.50 * hi).clamp(0.26, 0.92);
                        let rim_mid = (0.10 + 0.14 * hi).clamp(0.06, 0.26);
                        let rim_br = (0.18 + 0.22 * hi).clamp(0.12, 0.44);
                        crate::render::stroke_linear_gradient_round_rect(
                            dc,
                            bx + 1.0,
                            by + 1.0,
                            bw - 2.0,
                            bh - 2.0,
                            mr,
                            2.6,
                            &[
                                (0.0, Rgba::new(255, 255, 255, rim_tl)),
                                (0.42, Rgba::new(255, 255, 255, rim_mid)),
                                (1.0, Rgba::new(255, 255, 255, rim_br)),
                            ],
                            windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: bx, y: by },
                            windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: lx + lw, y: ly + lh },
                        );
                    } else {
                        stroke_round_rect(dc, bx + 1.0, by + 1.0, bw - 2.0, bh - 2.0, mr, 2.2, pal.border);
                    }
                    // Tiny accent pointer dot on magnified rim
                    fill_round_rect(dc, bx + if is_dock { mr * 0.42 } else { 18.0 }, by - 2.0, 5.0, 5.0, 2.5, fc.accent);
                }
                DetailZoomKind::OuterShadow => {
                    // Bright daylight canvas so outer drop-shadow attenuation is immediately visible
                    crate::render::fill_vertical_gradient_round_rect(
                        dc,
                        lx,
                        ly,
                        lw,
                        lh,
                        4.0,
                        Rgba::new(228, 240, 252, 1.0),
                        Rgba::new(238, 246, 255, 1.0),
                        Rgba::new(246, 250, 255, 1.0),
                    );
                    let bx = lx + 26.0;
                    let by = ly - 16.0;
                    let bw = lw + 12.0;
                    let bh = lh - 2.0;
                    let mr = (cfg.dock_corner_radius * 1.15).clamp(8.0, 28.0);
                    crate::render::draw_atrium_dock_glass(
                        dc,
                        bx,
                        by,
                        bw,
                        bh,
                        mr,
                        pal.bar_tint,
                        pal,
                        cfg.material,
                        cfg.dock_shadow_strength,
                        cfg.dock_highlight_strength,
                    );
                }
                DetailZoomKind::CornerRadius => {
                    fill_round_rect(dc, lx, ly, lw, lh, 4.0, Rgba::new(16, 21, 32, 1.0));
                    let bx = lx + 16.0;
                    let by = ly + 10.0;
                    let bw = lw + 20.0;
                    let bh = lh + 20.0;
                    let mr = (cfg.dock_corner_radius * 1.35).clamp(6.0, 38.0);
                    draw_zoomed_wp(bx, by, bw, bh, mr, true);
                    draw_glass_surface(dc, bx, by, bw, bh, mr, pal.bar_tint, pal, cfg.material);
                    stroke_round_rect(dc, bx + 1.0, by + 1.0, bw - 2.0, bh - 2.0, mr, 2.2, fc.accent);
                    draw_text(
                        dc,
                        &format!("R {:.0}px", cfg.dock_corner_radius),
                        &engine.fonts.clock_date,
                        lx + lw - 54.0,
                        ly + lh - 18.0,
                        50.0,
                        16.0,
                        Rgba::new(255, 255, 255, 0.92),
                    );
                }
                DetailZoomKind::EndPadding => {
                    fill_round_rect(dc, lx, ly, lw, lh, 4.0, Rgba::new(16, 21, 32, 1.0));
                    let bx = lx + 10.0;
                    let by = ly + 7.0;
                    let bw = lw + 24.0;
                    let bh = lh - 14.0;
                    let mr = (bar_r * 1.25).clamp(6.0, bh * 0.5);
                    draw_zoomed_wp(bx, by, bw, bh, mr, true);
                    draw_glass_surface(dc, bx, by, bw, bh, mr, pal.bar_tint, pal, cfg.material);
                    let pad_vis = (cfg.dock_padding * 1.6).clamp(8.0, 44.0);
                    fill_round_rect(dc, bx, by + 2.0, pad_vis, bh - 4.0, 2.0, fc.accent.with_alpha(0.24));
                    let rule_y = by + bh * 0.5;
                    fill_round_rect(dc, bx + 1.0, rule_y - 1.0, (pad_vis - 2.0).max(2.0), 2.0, 1.0, fc.accent);
                    fill_round_rect(dc, bx + pad_vis, by + 6.0, bh - 12.0, bh - 12.0, 6.0, Rgba::new(96, 205, 255, 0.85));
                    draw_text(
                        dc,
                        &format!("{:.0}px", cfg.dock_padding),
                        &engine.fonts.clock_date,
                        bx + pad_vis + bh - 4.0,
                        by + (bh - 16.0) * 0.5,
                        46.0,
                        16.0,
                        Rgba::new(255, 255, 255, 0.92),
                    );
                }
            }
            unsafe {
                dc.PopAxisAlignedClip();
            }
            stroke_round_rect(
                dc,
                zx + 0.5,
                zy + 0.5,
                zw - 1.0,
                zh - 1.0,
                8.0,
                1.5,
                fc.accent,
            );
            draw_text(
                dc,
                &format!("{} · 2.5×", active_dim_hint.unwrap_or(s.hint_drag_detail_zoom)),
                &engine.fonts.clock_date,
                zx + 8.0,
                zy + 4.0,
                zw - 16.0,
                16.0,
                Rgba::new(255, 255, 255, 0.94),
            );
        }

        if layer_pushed {
            unsafe {
                dc.PopLayer();
            }
        }
        crate::render::stroke_squircle(
            engine,
            dc,
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            11.5,
            1.0,
            fc.card_border,
        );

        Some(HeroMeta {
            zone: HitRect::new(origin_x - 20.0, bar_y - 16.0, icons_w + 40.0, bar_h_vis + 24.0),
            origin_x,
            pitch,
            count: icon_count,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_material_swatch_strip(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        wp: Option<&WallpaperSnapshot>,
        hovered: Option<usize>,
        pressed: Option<usize>,
        _dragging_slider: Option<&SettingAct>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let mats = [
            (BackdropMaterial::LiquidGlass, s.mat_liquid),
            (BackdropMaterial::Acrylic, s.mat_acrylic),
            (BackdropMaterial::Mica, s.mat_mica),
            (BackdropMaterial::MicaAlt, s.mat_mica_alt),
            (BackdropMaterial::Solid, s.mat_solid),
        ];
        let dm = ui_density();
        let mat_count = mats.len();
        let gap = dm.swatch_gap;
        let card_h = 90.0f32;
        let row_pitch = card_h + dm.card_gap;
        let cols = Self::compute_adaptive_grid_cols(w, 96.0, 5, gap);
        let mw = ((w - (cols.saturating_sub(1) as f32) * gap) / cols as f32).max(40.0);
        let fallback = wp
            .map(|w| w.fallback_color)
            .unwrap_or_else(|| if fc.dark { Rgba::new(30, 38, 56, 1.0) } else { Rgba::new(96, 168, 238, 1.0) });

        for (mi, (m, lbl)) in mats.into_iter().enumerate() {
            let col_i = mi % cols;
            let row_i = mi / cols;
            let r = HitRect::new(
                x + col_i as f32 * (mw + gap),
                *y + row_i as f32 * row_pitch,
                mw,
                card_h,
            );
            let active = cfg.material == m;
            let st = Self::item_state(hits.len(), hovered, pressed, false);
            let bg = if st == ControlVisualState::Pressed {
                fc.ctrl_pressed
            } else if st == ControlVisualState::Hover && !active {
                fc.card_hover
            } else {
                fc.card_bg
            };
            fill_squircle_ctx(dc, r.x, r.y, r.w, r.h, 10.0, bg);
            if fc.dark {
                fill_squircle_top_sheen_ctx(dc, r.x, r.y, r.w, r.h, 10.0, if active { 0.08 } else { 0.04 });
            }

            // Concentric inner scenic real-wallpaper preview (outer R10 - pad 5 = inner R5)
            let sx = r.x + 5.0;
            let sy = r.y + 5.0;
            let sw = (r.w - 10.0).max(16.0);
            let sh = 53.0f32;
            let inner_r = 5.0f32;
            let scenic_dst = D2D_RECT_F {
                left: sx,
                top: sy,
                right: sx + sw,
                bottom: sy + sh,
            };
            let mut sw_cfg = cfg.clone();
            sw_cfg.apply_material_preset(m);
            let sw_pal = ThemePalette::with_glass_options(
                fc.dark,
                sw_cfg.glass_opacity,
                m,
                sw_cfg.mica_tint_strength,
                sw_cfg.solid_color_preset,
                true,
                sw_cfg.glass_blur,
                sw_cfg.glass_refraction,
                sw_cfg.glass_tint,
                sw_cfg.dock_highlight_strength,
            );
            let layer_pushed = unsafe {
                if let Some(geo) = crate::render::create_squircle_geometry(&engine.d2d_factory, sx, sy, sw, sh, inner_r) {
                    let mut params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: scenic_dst,
                        geometricMask: ManuallyDrop::new(Some(geo.into())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    dc.PushLayer(&params, None);
                    ManuallyDrop::drop(&mut params.geometricMask);
                    true
                } else {
                    false
                }
            };

            fill_rect(dc, sx, sy, sw, sh, fallback);
            if let Some(ws) = wp {
                let bg_bmp = match m {
                    BackdropMaterial::Mica | BackdropMaterial::MicaAlt => {
                        ws.bmp_blur_heavy.as_ref().or(ws.bmp.as_ref())
                    }
                    _ => ws.bmp.as_ref(),
                };
                if let Some(bmp) = bg_bmp {
                    draw_wallpaper_cover(dc, bmp, scenic_dst, ws.fit);
                }
            } else {
                crate::render::fill_vertical_gradient_round_rect(
                    dc,
                    sx,
                    sy,
                    sw,
                    sh,
                    0.0,
                    Rgba::new(56, 152, 236, 0.96),
                    Rgba::new(42, 118, 214, 0.94),
                    Rgba::new(66, 92, 198, 0.96),
                );
            }

            let dock_x = sx + 6.0;
            let dock_y = sy + sh - 20.0;
            let dock_w = (sw - 12.0).max(14.0);
            let dock_h = 15.0f32;
            match m {
                BackdropMaterial::LiquidGlass => {
                    draw_glass_surface(dc, dock_x, dock_y, dock_w, dock_h, 5.5, sw_pal.bar_tint, &sw_pal, m);
                    fill_squircle_top_sheen_ctx(dc, dock_x, dock_y, dock_w, dock_h, 5.5, 0.25);
                }
                BackdropMaterial::Acrylic => {
                    if let Some(ws) = wp {
                        if let Some(ref b_blur) = ws.bmp_blur_light.as_ref().or(ws.bmp_blur_heavy.as_ref()) {
                            let crop = (
                                D2D_RECT_F {
                                    left: 6.0,
                                    top: sh - 20.0,
                                    right: 6.0 + dock_w,
                                    bottom: sh - 5.0,
                                },
                                sw,
                                sh,
                            );
                            draw_wallpaper_crop_rounded(
                                dc,
                                b_blur,
                                ws.fit,
                                D2D_RECT_F {
                                    left: dock_x,
                                    top: dock_y,
                                    right: dock_x + dock_w,
                                    bottom: dock_y + dock_h,
                                },
                                5.5,
                                crop,
                                0.92,
                            );
                        }
                    }
                    draw_glass_surface(dc, dock_x, dock_y, dock_w, dock_h, 5.5, sw_pal.bar_tint, &sw_pal, m);
                }
                BackdropMaterial::Mica | BackdropMaterial::MicaAlt => {
                    let veil_a = if m == BackdropMaterial::MicaAlt { 0.48 } else { 0.30 };
                    fill_rect(dc, sx, sy, sw, sh, sw_pal.bar_tint.with_alpha(veil_a));
                    draw_glass_surface(dc, sx, sy + sh - 16.0, sw, 16.0, 0.0, sw_pal.bar_tint, &sw_pal, m);
                }
                BackdropMaterial::Solid => {
                    fill_rect(dc, sx, sy + sh - 15.0, sw, 15.0, sw_pal.bar_tint.with_alpha(0.98));
                }
            }

            // Crisp miniature app dots inside taskbar/dock strip for immediate scale & depth cue
            let dot_y = if matches!(m, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                dock_y + (dock_h - 5.0) * 0.5
            } else {
                sy + sh - 15.0 + (15.0 - 5.0) * 0.5
            };
            let dot_cols = [
                Rgba::new(56, 189, 248, 0.96),
                Rgba::new(251, 146, 60, 0.96),
                Rgba::new(52, 211, 153, 0.96),
                Rgba::new(250, 204, 21, 0.96),
            ];
            let dot_span = dot_cols.len() as f32 * 5.0 + (dot_cols.len() - 1) as f32 * 4.0;
            let mut dx = sx + (sw - dot_span) * 0.5;
            for col in dot_cols {
                fill_round_rect(dc, dx, dot_y, 5.0, 5.0, 2.0, col);
                dx += 9.0;
            }

            if layer_pushed {
                unsafe {
                    dc.PopLayer();
                }
            }
            stroke_squircle_ctx(
                dc,
                sx + 0.5,
                sy + 0.5,
                (sw - 1.0).max(1.0),
                (sh - 1.0).max(1.0),
                (inner_r - 0.5).max(1.0),
                1.0,
                fc.card_border,
            );
            let sel_rim = if fc.dark {
                Rgba::new(255, 255, 255, 0.62)
            } else {
                Rgba::new(24, 30, 42, 0.72)
            };
            stroke_squircle_ctx(
                dc,
                r.x + 0.5,
                r.y + 0.5,
                (r.w - 1.0).max(1.0),
                (r.h - 1.0).max(1.0),
                9.5,
                if active { 1.6 } else { 1.0 },
                if active { sel_rim } else { fc.card_border },
            );
            if active {
                let lbl_w = engine.measure_text_width(lbl, &engine.fonts.caption_bold_center, (r.w - 20.0).max(8.0), 24.0);
                let dot_x = r.x + ((r.w - lbl_w - 9.0) * 0.5).max(6.0);
                fill_circle(dc, dot_x + 2.5, r.y + 73.0, 2.5, fc.accent);
                draw_text(
                    dc,
                    lbl,
                    &engine.fonts.caption_bold_center,
                    dot_x + 7.0,
                    r.y + 61.0,
                    (r.w - (dot_x - r.x) - 10.0).max(8.0),
                    24.0,
                    fc.ink_primary,
                );
            } else {
                draw_text(
                    dc,
                    lbl,
                    &engine.fonts.caption_center,
                    r.x + 4.0,
                    r.y + 61.0,
                    (r.w - 8.0).max(8.0),
                    24.0,
                    fc.ink_primary,
                );
            }
            Self::push_named_hit(hits, clip, r, SettingAct::Material(m), lbl, Role::Toggle(active));
        }
        let mat_rows = (mat_count + cols - 1) / cols;
        *y += mat_rows as f32 * row_pitch + 4.0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_motion_curve_card(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        lang: Lang,
        hovered: Option<usize>,
        pressed: Option<usize>,
        _dragging_slider: Option<&SettingAct>,
        display_hz: u32,
        curve_play_t: Option<f32>,
        popup_val: Option<f32>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let stack_hdr = w < 520.0;
        let h = if stack_hdr { 182.0 } else { 148.0 };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        let alert_lbl = if lang == Lang::ZhCn { "试看提醒" } else { "Test Alert" };
        let alert_w = (engine.measure_text_width(alert_lbl, &engine.fonts.caption_center, 150.0, 24.0) + 20.0)
            .clamp(70.0, 114.0);
        let pop_w = (engine.measure_text_width(
            s.motion_popup_btn,
            &engine.fonts.caption_center,
            160.0,
            24.0,
        ) + 22.0)
            .clamp(72.0, 128.0);
        let rep_w = (engine.measure_text_width(
            s.motion_replay_btn,
            &engine.fonts.caption_center,
            140.0,
            24.0,
        ) + 22.0)
            .clamp(68.0, 118.0);
        draw_text(
            dc,
            &format!("{} · {}Hz", s.motion_curve_title, display_hz),
            &engine.fonts.body_bold_left,
            x + 16.0,
            *y + 10.0,
            if stack_hdr {
                (w - 32.0).max(40.0)
            } else {
                (w - pop_w - rep_w - alert_w - 56.0).max(40.0)
            },
            24.0,
            fc.ink_primary,
        );

        let (r_rep, r_pop, r_alert) = if stack_hdr {
            let bw = ((w - 48.0) / 3.0).max(48.0);
            (
                HitRect::new(x + 16.0, *y + 39.0, bw, 26.0),
                HitRect::new(x + 24.0 + bw, *y + 39.0, bw, 26.0),
                HitRect::new(x + 32.0 + bw * 2.0, *y + 39.0, bw, 26.0),
            )
        } else {
            let r_alert = HitRect::new(x + w - alert_w - 16.0, *y + 9.0, alert_w, 26.0);
            let r_pop = HitRect::new(r_alert.x - pop_w - 8.0, *y + 9.0, pop_w, 26.0);
            let r_rep = HitRect::new(r_pop.x - rep_w - 8.0, *y + 9.0, rep_w, 26.0);
            (r_rep, r_pop, r_alert)
        };
        let st_rep = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_fluent_btn(dc, r_rep, 4.0, fc, st_rep);
        draw_text(
            dc,
            s.motion_replay_btn,
            &engine.fonts.caption_center,
            r_rep.x,
            r_rep.y,
            r_rep.w,
            r_rep.h,
            fc.accent,
        );
        Self::push_scroll_hit(hits, clip, r_rep, SettingAct::ReplayCurve, false);

        let st_pop = Self::item_state(hits.len(), hovered, pressed, false);
        if popup_val.is_some() {
            fill_squircle_ctx(dc, r_pop.x, r_pop.y, r_pop.w, r_pop.h, 9.0, fc.card_active);
            stroke_squircle_ctx(
                dc,
                r_pop.x + 0.5,
                r_pop.y + 0.5,
                r_pop.w - 1.0,
                r_pop.h - 1.0,
                8.5,
                1.0,
                fc.accent.with_alpha(0.6),
            );
        } else {
            Self::draw_fluent_btn(dc, r_pop, 4.0, fc, st_pop);
        }
        draw_text(
            dc,
            s.motion_popup_btn,
            &engine.fonts.caption_center,
            r_pop.x,
            r_pop.y,
            r_pop.w,
            r_pop.h,
            fc.accent,
        );
        Self::push_scroll_hit(hits, clip, r_pop, SettingAct::DemoPopup, false);

        let st_alert = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_fluent_btn(dc, r_alert, 4.0, fc, st_alert);
        draw_text(
            dc,
            alert_lbl,
            &engine.fonts.caption_center,
            r_alert.x,
            r_alert.y,
            r_alert.w,
            r_alert.h,
            fc.accent,
        );
        Self::push_scroll_hit(hits, clip, r_alert, SettingAct::ReplayAlertDemo, false);

        let px = x + 16.0;
        let py = *y + if stack_hdr { 74.0 } else { 40.0 };
        let pw = (w - 32.0).max(40.0);
        let ph = 86.0;
        fill_squircle_ctx(dc, px, py, pw, ph, 10.0, fc.seg_track);
        let y_zero = py + ph * 0.84;
        let y_one = py + ph * 0.30;
        let map_y = |v: f32| (y_zero - v * (y_zero - y_one)).clamp(py + 6.0, py + ph - 6.0);
        fill_rect(dc, px + 8.0, y_zero, pw - 16.0, 1.0, fc.divider);
        let curve = sample_spring_curve(cfg.spring_response, cfg.spring_bounce, 64, 0.85);
        let pts: Vec<(f32, f32)> = curve
            .iter()
            .map(|&(tf, val)| (px + 10.0 + tf * (pw - 20.0), map_y(val)))
            .collect();
        draw_polyline(dc, &pts, 2.2, fc.accent);
        if let Some(pt) = curve_play_t {
            let t = pt.clamp(0.0, 1.0);
            let idx = ((t * (curve.len() - 1) as f32).floor() as usize).min(curve.len() - 1);
            let dot_x = px + 10.0 + t * (pw - 20.0);
            let dot_y = map_y(curve[idx].1);
            fill_round_rect(dc, dot_x - 5.0, dot_y - 5.0, 10.0, 10.0, 5.0, fc.accent);
        }
        *y += h + 12.0;
    }

    pub(super) fn constrain_preview_slots(
        slots: &mut [crate::taskbar::IconSlotLayout],
        left_limit: f32,
        right_limit: f32,
    ) {
        if slots.is_empty() || right_limit <= left_limit + 4.0 {
            return;
        }
        let avail = right_limit - left_limit;
        let min_l = slots
            .iter()
            .map(|s| s.center_x - s.size * 0.5)
            .fold(f32::INFINITY, f32::min);
        let max_r = slots
            .iter()
            .map(|s| s.center_x + s.size * 0.5)
            .fold(f32::NEG_INFINITY, f32::max);
        let span = (max_r - min_l).max(1.0);
        if span > avail {
            let k = (avail / span).clamp(0.05, 1.0);
            for s in slots.iter_mut() {
                s.size *= k;
                s.center_x = left_limit + (s.center_x - min_l) * k;
            }
        } else if max_r > right_limit {
            let need_left = max_r - right_limit;
            let slack_left = (min_l - left_limit).max(0.0);
            let shift = need_left.min(slack_left);
            for s in slots.iter_mut() {
                s.center_x -= shift;
            }
        } else if min_l < left_limit {
            let shift = (left_limit - min_l).min((right_limit - max_r).max(0.0));
            for s in slots.iter_mut() {
                s.center_x += shift;
            }
        }
        let l_bound = left_limit.ceil() as i32;
        let r_bound = right_limit.floor() as i32;
        for s in slots.iter_mut() {
            let half = s.size * 0.5;
            let left = ((s.center_x - half).round() as i32).max(l_bound);
            let right = ((s.center_x + half).round() as i32).min(r_bound).max(left + 1);
            s.hit_rect = RECT {
                left,
                top: (s.center_y - half).round() as i32,
                right,
                bottom: (s.center_y + half).round() as i32,
            };
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_specimen_icons(
        hits: &mut Vec<HitItem>,
        icons: &mut IconCache,
        preview_apps: &[(String, String, isize)],
        dc: &ID2D1DeviceContext,
        cfg: &Config,
        tab: SettingsTab,
        demos: HeroPreviewDemos,
        slots: &[crate::taskbar::IconSlotLayout],
        hovered: Option<usize>,
        expand_downward: bool,
        is_dock: bool,
        bar_y: f32,
        bar_h: f32,
        rest_sz: f32,
        icon_gap: f32,
        dark: bool,
        accent: Rgba,
        clip: (f32, f32),
    ) {
        let palette = [
            (Rgba::new(56, 146, 232, 1.0), Rgba::new(220, 240, 255, 0.92)),
            (Rgba::new(224, 118, 72, 1.0), Rgba::new(255, 236, 224, 0.92)),
            (Rgba::new(42, 168, 124, 1.0), Rgba::new(220, 250, 236, 0.92)),
            (Rgba::new(230, 164, 48, 1.0), Rgba::new(255, 246, 218, 0.92)),
            (Rgba::new(88, 108, 224, 1.0), Rgba::new(232, 236, 255, 0.92)),
            (Rgba::new(214, 86, 118, 1.0), Rgba::new(255, 228, 236, 0.92)),
        ];
        let slot_plate = crate::taskbar::window::compute_control_plate_style(
            cfg.bar_style,
            cfg.material,
            dark,
            None,
        );
        let now_inst = Instant::now();
        let demo_motion = if let Some(started) = demos.alert_started {
            crate::taskbar::attention::attention_motion(Some(started), now_inst)
        } else {
            crate::taskbar::attention::AttentionMotion {
                active: true,
                ..Default::default()
            }
        };
        let icon_eff = cfg.effective_notification_icon_effect();

        for (i, sl) in slots.iter().enumerate() {
            let sz = sl.size;
            let hov = hovered == Some(hits.len());
            let show_alert = tab == SettingsTab::Taskbar && i == 2;
            let attn = if show_alert {
                crate::taskbar::attention::AttentionFrame::for_taskbar(
                    icon_eff,
                    cfg.taskbar_alert_style,
                    demo_motion,
                    true,
                    dark,
                    cfg.animations_enabled,
                )
            } else {
                crate::taskbar::attention::AttentionFrame::neutral()
            };

            let (px, py, pw, ph, pr) = crate::taskbar::window::compute_app_slot_plate_rect(
                sl.center_x,
                sl.center_y,
                sz,
                rest_sz,
                bar_y,
                bar_h,
                expand_downward,
                i < 3,
                icon_gap,
            );
            if i == 0 || hov {
                let fill = if i == 0 { slot_plate.active_fill } else { slot_plate.hover_fill };
                let border = if i == 0 { slot_plate.active_border } else { slot_plate.hover_border };
                fill_round_rect(dc, px, py, pw, ph, pr, fill);
                if border.a > 0.005 {
                    stroke_round_rect(dc, px + 0.5, py + 0.5, (pw - 1.0).max(1.0), (ph - 1.0).max(1.0), pr, 1.0, border);
                }
            }
            if show_alert {
                if let Some(glow) = attn.glow_color {
                    crate::taskbar::attention::draw_taskbar_attention_glow_horizontal(
                        dc, px, py, pw, ph, pr, expand_downward, glow,
                    );
                }
                if attn.plate_fill.a > 0.005 {
                    fill_round_rect(dc, px, py, pw, ph, pr, attn.plate_fill);
                }
                if attn.plate_border.a > 0.005 {
                    stroke_round_rect(
                        dc,
                        px + 0.5,
                        py + 0.5,
                        (pw - 1.0).max(1.0),
                        (ph - 1.0).max(1.0),
                        pr,
                        1.0,
                        attn.plate_border,
                    );
                }
            }

            let lift_dir = if expand_downward { 1.0 } else { -1.0 };
            let draw_w = sz * attn.scale_x;
            let draw_h = sz * attn.scale_y;
            let foot_dy = (sz - draw_h) * 0.5 * (-lift_dir);
            let bounce_dy = if show_alert { 7.5 * attn.lift * lift_dir } else { 0.0 };
            let ix = sl.center_x - draw_w * 0.5;
            let iy = sl.center_y + bounce_dy + foot_dy - draw_h * 0.5;
            let r = (sz * 0.24).clamp(4.0, 8.0);

            let real_bmp = preview_apps
                .get(i)
                .and_then(|(key, path, hwnd)| icons.get_or_extract(dc, key, path, *hwnd));

            if let Some(bmp) = real_bmp {
                if is_dock {
                    let sh_pad = (sz * 0.08).clamp(1.0, 2.5);
                    fill_round_rect(
                        dc,
                        ix + sh_pad * 0.3,
                        iy + 1.0 + sh_pad * 0.3,
                        draw_w - sh_pad * 0.6,
                        draw_h - sh_pad * 0.6,
                        r,
                        Rgba::new(0, 0, 0, if dark { 0.24 } else { 0.14 }),
                    );
                }
                draw_bitmap(
                    dc,
                    &bmp,
                    D2D_RECT_F {
                        left: ix,
                        top: iy,
                        right: ix + draw_w,
                        bottom: iy + draw_h,
                    },
                );
            } else {
                let (bg, fg) = palette[i % palette.len()];
                fill_round_rect(dc, ix, iy, draw_w, draw_h, r, bg);
                let em = draw_w * 0.44;
                let ex = sl.center_x - em * 0.5;
                let ey = iy + (draw_h - em) * 0.5;
                match i % 3 {
                    0 => fill_round_rect(dc, ex, ey, em, em, em * 0.25, fg),
                    1 => {
                        fill_round_rect(dc, ex, ey + em * 0.12, em, em * 0.24, 2.0, fg);
                        fill_round_rect(dc, ex, ey + em * 0.56, em * 0.72, em * 0.24, 2.0, fg);
                    }
                    _ => fill_round_rect(dc, ex, ey, em, em, em * 0.5, fg),
                }
            }
            if let Some(badge_col) = attn.badge_color {
                crate::taskbar::attention::draw_taskbar_attention_badge(
                    dc,
                    ix + draw_w,
                    iy,
                    sz,
                    badge_col,
                    dark,
                    attn.pulse,
                );
            }

            if i < 3 {
                let alert_pill = show_alert.then_some(attn.pill_color).flatten();
                let (ind_w, ind_h) = if is_dock {
                    (if i == 0 || alert_pill.is_some() { 7.5 } else { 3.2 }, 3.0)
                } else {
                    (if i == 0 || alert_pill.is_some() { (sz * 0.44).max(10.0) } else { 5.5 }, 2.5)
                };
                let ind_y = if expand_downward {
                    bar_y + if is_dock { 3.6 } else { 4.2 }
                } else {
                    bar_y + bar_h - if is_dock { 6.6 } else { 6.7 }
                };
                let ind_col = if let Some(pc) = alert_pill {
                    pc
                } else if i == 0 {
                    accent
                } else if dark {
                    Rgba::new(255, 255, 255, 0.52)
                } else {
                    Rgba::new(29, 29, 31, 0.36)
                };
                fill_round_rect(
                    dc,
                    sl.center_x - ind_w * 0.5,
                    ind_y,
                    ind_w,
                    ind_h,
                    ind_h * 0.5,
                    ind_col,
                );
            }

            let hit = HitRect::new(
                sl.hit_rect.left as f32,
                sl.hit_rect.top as f32,
                (sl.hit_rect.right - sl.hit_rect.left).max(1) as f32,
                (sl.hit_rect.bottom - sl.hit_rect.top).max(12) as f32,
            );
            Self::push_scroll_hit(hits, clip, hit, SettingAct::PreviewIcon(i), false);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_notif_hero_stage(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        _pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        lang: Lang,
        wp: Option<&WallpaperSnapshot>,
        sample: NotifPreviewSample,
        pinned: bool,
        motion_t: Option<f32>,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        h: f32,
    ) {
        use crate::config::{NotifBannerColorMode, NotifBannerMotion, NotifBannerPosition, NotifBannerPreset};
        use crate::flyouts::notif_banner::{
            contrast_ink_on, draw_banner_shell, effective_banner_position, mul_alpha,
            resolve_banner_backdrop_params, resolve_card_palette, ResolvedMaterial,
        };

        let dark = cfg.is_dark();
        let stage_h = (h + 44.0).clamp(256.0, 312.0);
        let stage_rc = D2D_RECT_F {
            left: x,
            top: *y,
            right: x + w,
            bottom: *y + stage_h,
        };
        let fallback = wp
            .map(|ws| ws.fallback_color)
            .unwrap_or_else(|| if dark { Rgba::new(22, 26, 38, 1.0) } else { Rgba::new(212, 224, 244, 1.0) });

        let layer_pushed = unsafe {
            if let Some(geo) = crate::render::create_squircle_geometry(&engine.d2d_factory, x, *y, w, stage_h, 12.0) {
                let mut params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: stage_rc,
                    geometricMask: ManuallyDrop::new(Some(geo.into())),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                dc.PushLayer(&params, None);
                ManuallyDrop::drop(&mut params.geometricMask);
                true
            } else {
                false
            }
        };

        fill_rect(dc, x, *y, w, stage_h, fallback);
        if let Some(ws) = wp {
            if let Some(ref bmp) = ws.bmp {
                draw_wallpaper_cover(dc, bmp, stage_rc, ws.fit);
            }
        }

        // Top-left live status/position readout inside desktop preview stage
        let eff_pos = effective_banner_position(cfg.notif_banner_preset, cfg.notif_banner_position, cfg.bar_edge);
        let pos_lbl = match eff_pos {
            NotifBannerPosition::TopLeft => s.pos_top_left,
            NotifBannerPosition::TopCenter => s.pos_top_center,
            NotifBannerPosition::TopRight => s.pos_top_right,
            NotifBannerPosition::BottomLeft => s.pos_bottom_left,
            NotifBannerPosition::BottomRight => s.pos_bottom_right,
            NotifBannerPosition::FollowTaskbar => s.pos_follow_taskbar,
        };
        let badge_txt = if !cfg.notif_takeover_enabled {
            format!(
                "{} · {}",
                pos_lbl,
                if lang == Lang::ZhCn { "试看（接管未开启）" } else { "Preview (Takeover Off)" }
            )
        } else if sample == NotifPreviewSample::Stacked {
            format!(
                "{} · {} px · {}+{}",
                pos_lbl,
                cfg.notif_banner_width.clamp(280, 520),
                cfg.notif_banner_max_visible.clamp(1, 5),
                if lang == Lang::ZhCn { "条" } else { " max" }
            )
        } else {
            format!(
                "{} · {} px ({},{})",
                pos_lbl,
                cfg.notif_banner_width.clamp(280, 520),
                cfg.notif_banner_margin_x,
                cfg.notif_banner_margin_y
            )
        };
        let bw = (engine.measure_text_width(&badge_txt, &engine.fonts.caption_left, 280.0, 22.0) + 18.0)
            .clamp(96.0, (w - 24.0).max(96.0));
        fill_squircle_ctx(dc, x + 8.0, *y + 8.0, bw, 22.0, 7.0, Rgba::new(14, 18, 28, 0.46));
        stroke_squircle_ctx(
            dc,
            x + 8.5,
            *y + 8.5,
            (bw - 1.0).max(1.0),
            21.0,
            6.5,
            1.0,
            Rgba::new(255, 255, 255, 0.22),
        );
        draw_text(
            dc,
            &badge_txt,
            &engine.fonts.caption_left,
            x + 17.0,
            *y + 8.0,
            (bw - 18.0).max(20.0),
            22.0,
            Rgba::new(255, 255, 255, 0.94),
        );

        // Render simulated 1:1 Banner(s) on top of real wallpaper
        let (mat, _, _, use_blur) = resolve_banner_backdrop_params(cfg);
        let accent_hint = if cfg.notif_banner_color_mode == NotifBannerColorMode::DynamicIcon {
            Some(Rgba::new(14, 165, 233, 1.0))
        } else if cfg.notif_banner_color_mode == NotifBannerColorMode::Custom {
            Some(Rgba::new(
                cfg.notif_banner_custom_accent_rgb[0],
                cfg.notif_banner_custom_accent_rgb[1],
                cfg.notif_banner_custom_accent_rgb[2],
                1.0,
            ))
        } else {
            None
        };
        let bpal = resolve_card_palette(cfg, mat, accent_hint);
        let card_w = (cfg.notif_banner_width.clamp(280, 520) as f32).min((w - 36.0).max(240.0));
        let is_compact = cfg.notif_banner_preset == NotifBannerPreset::CompactPill;
        let is_island = cfg.notif_banner_preset == NotifBannerPreset::DynamicIsland;
        let show_actions = cfg.notif_banner_show_actions && !is_compact && sample != NotifPreviewSample::Otp;
        let show_hero_img = cfg.notif_banner_show_images
            && !is_compact
            && !(sample == NotifPreviewSample::Otp && cfg.notif_banner_otp_detect)
            && sample != NotifPreviewSample::Stacked;
        let img_extra_h = if show_hero_img { 42.0 } else { 0.0 };
        let stacked_count = if sample == NotifPreviewSample::Stacked && !is_island {
            cfg.notif_banner_max_visible.clamp(1, 5) as usize
        } else {
            1
        };
        let card_h = if stacked_count > 1 {
            if is_compact {
                40.0
            } else if stacked_count >= 4 {
                56.0
            } else {
                68.0
            }
        } else if is_compact {
            46.0
        } else if sample == NotifPreviewSample::Otp && cfg.notif_banner_otp_detect {
            82.0
        } else if show_actions {
            116.0 + img_extra_h
        } else {
            86.0 + img_extra_h
        };
        let radius = if is_compact {
            card_h * 0.5
        } else {
            cfg.notif_banner_radius.clamp(4.0, 32.0).min(card_h * 0.5)
        };
        let extra_row_h = match stacked_count {
            1 => 0.0,
            2 => 44.0,
            3 => 30.0,
            _ => 22.0,
        };
        let stack_gap = if stacked_count >= 4 { 4.0 } else { 6.0 };
        let total_cards_h = if stacked_count > 1 {
            card_h + (stacked_count - 1) as f32 * (extra_row_h + stack_gap) + 22.0
        } else {
            card_h
        };
        let mx = (10.0 + cfg.notif_banner_margin_x as f32 * 0.24).clamp(10.0, 52.0);
        let my = (6.0 + cfg.notif_banner_margin_y as f32 * 0.18).clamp(6.0, 38.0);
        let base_cx = match eff_pos {
            NotifBannerPosition::TopLeft | NotifBannerPosition::BottomLeft => x + mx,
            NotifBannerPosition::TopRight | NotifBannerPosition::BottomRight | NotifBannerPosition::FollowTaskbar => {
                (x + w - mx - card_w).max(x + 10.0)
            }
            NotifBannerPosition::TopCenter => x + (w - card_w) * 0.5,
        };
        let dock_reserved = 58.0;
        let upper_h = (stage_h - dock_reserved).max(140.0);
        let base_cy = match eff_pos {
            NotifBannerPosition::BottomLeft | NotifBannerPosition::BottomRight => {
                (*y + upper_h - total_cards_h - my).max(*y + 34.0)
            }
            NotifBannerPosition::TopLeft | NotifBannerPosition::TopCenter | NotifBannerPosition::TopRight => {
                (*y + 34.0 + my * 0.6).min((*y + upper_h - total_cards_h - 4.0).max(*y + 34.0))
            }
            NotifBannerPosition::FollowTaskbar => {
                if cfg.bar_edge == BarEdge::Top {
                    (*y + 34.0 + my * 0.6).min((*y + upper_h - total_cards_h - 4.0).max(*y + 34.0))
                } else {
                    (*y + upper_h - total_cards_h - my).max(*y + 34.0)
                }
            }
        };
        let (anim_dx, anim_dy, anim_alpha) = if let Some(t_raw) = motion_t {
            let t = t_raw.clamp(0.0, 1.0);
            let slide_x = match eff_pos {
                NotifBannerPosition::TopLeft | NotifBannerPosition::BottomLeft => -42.0,
                NotifBannerPosition::TopCenter => 0.0,
                _ => 42.0,
            };
            let slide_y = if eff_pos == NotifBannerPosition::TopCenter { -28.0 } else { 0.0 };
            match cfg.notif_banner_motion {
                NotifBannerMotion::Reduced => (0.0, 0.0, t),
                NotifBannerMotion::Snappy => {
                    let u = (t * 1.45).clamp(0.0, 1.0);
                    let e = 1.0 - (1.0 - u).powi(3);
                    (slide_x * (1.0 - e), slide_y * (1.0 - e), (t * 2.0).clamp(0.2, 1.0))
                }
                NotifBannerMotion::Smooth => {
                    let e = 1.0 - (1.0 - t).powi(3);
                    (slide_x * (1.0 - e), slide_y * (1.0 - e), t.clamp(0.15, 1.0))
                }
                NotifBannerMotion::Jelly | NotifBannerMotion::FollowTaskbar => {
                    let e = crate::render::motion::ease_out_back(t, 1.65);
                    (slide_x * (1.0 - e), slide_y * (1.0 - e), (t * 1.8).clamp(0.2, 1.0))
                }
            }
        } else {
            (0.0, 0.0, 1.0)
        };
        let cx = base_cx + anim_dx;
        let start_cy = base_cy + anim_dy;
        let bpal = if anim_alpha < 0.999 {
            bpal.shell_with_alpha(anim_alpha)
        } else {
            bpal
        };

        let draw_blur_under = |bx: f32, by: f32, bw_: f32, bh_: f32, br: f32| {
            if !use_blur {
                return;
            }
            if let Some(ws) = wp {
                let crop = (
                    D2D_RECT_F {
                        left: (bx - x).max(0.0),
                        top: (by - *y).max(0.0),
                        right: (bx - x + bw_).min(w),
                        bottom: (by - *y + bh_).min(stage_h),
                    },
                    w,
                    stage_h,
                );
                let dst = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + bw_,
                    bottom: by + bh_,
                };
                if mat == ResolvedMaterial::Acrylic {
                    if let Some(ref b_heavy) = ws.bmp_blur_heavy {
                        draw_wallpaper_crop_rounded(dc, b_heavy, ws.fit, dst, br, crop, 0.92);
                    }
                } else if let Some(ref b_light) = ws.bmp_blur_light {
                    draw_wallpaper_crop_rounded(dc, b_light, ws.fit, dst, br, crop, 0.78);
                }
            }
        };

        if let Some(glow) = accent_hint {
            if is_island || cfg.notif_banner_color_mode == NotifBannerColorMode::DynamicIcon {
                crate::render::draw_squircle_glow(
                    engine,
                    dc,
                    cx,
                    start_cy,
                    card_w,
                    card_h,
                    radius,
                    glow.with_alpha(if is_island { 0.65 } else { 0.32 }),
                    if is_island { 0.62 } else { 0.40 },
                );
            }
        }
        draw_blur_under(cx, start_cy, card_w, card_h, radius);
        draw_banner_shell(engine, dc, cx, start_cy, card_w, card_h, radius, cfg.notif_banner_squircle, &bpal);

        // Card content
        let pad = 14.0;
        let icon_sz = if is_compact { 26.0 } else { 36.0 };
        let icon_x = cx + pad;
        let icon_y = if is_compact { start_cy + (card_h - icon_sz) * 0.5 } else { start_cy + 14.0 };
        crate::render::draw_batten_logo(dc, icon_x, icon_y, icon_sz);

        let text_x = icon_x + icon_sz + 10.0;
        let is_hovered = sample == NotifPreviewSample::Hovered;
        let text_w = (card_w - (text_x - cx) - if is_hovered { 62.0 } else { pad }).max(60.0);

        if is_compact {
            let summary = if sample == NotifPreviewSample::Otp {
                if lang == Lang::ZhCn { "Batten · 验证码 482910" } else { "Batten · Code 482910" }
            } else if lang == Lang::ZhCn {
                "Batten — 自定义通知样式实时预览"
            } else {
                "Batten — Live custom notification banner"
            };
            draw_text(
                dc,
                summary,
                &engine.fonts.body_left,
                text_x,
                start_cy,
                text_w,
                card_h,
                bpal.text_primary,
            );
        } else {
            let meta_y = start_cy + 10.0;
            draw_text(dc, "Batten", &engine.fonts.caption_bold_left, text_x, meta_y, (text_w - 50.0).max(40.0), 16.0, bpal.text_secondary);
            draw_text(
                dc,
                if lang == Lang::ZhCn { "刚刚" } else { "Now" },
                &engine.fonts.caption,
                cx + card_w - pad - 54.0 - if is_hovered { 48.0 } else { 0.0 },
                meta_y,
                54.0,
                16.0,
                bpal.text_secondary,
            );
            if sample == NotifPreviewSample::Otp && cfg.notif_banner_otp_detect {
                let code_y = meta_y + 20.0;
                let pill_w = 70.0;
                let pill_h = 28.0;
                let pill_x = cx + card_w - pad - pill_w;
                let pill_y = code_y + 2.0;
                draw_text(dc, "482910", &engine.fonts.title_lg, text_x, code_y, (pill_x - text_x - 8.0).max(60.0), 32.0, bpal.accent);
                let pill_active = is_hovered;
                let pbg = if pill_active { bpal.accent } else { bpal.accent.with_alpha(if bpal.is_dark_surface { 0.24 } else { 0.15 }) };
                let pfg = if pill_active { contrast_ink_on(bpal.accent, 1.0) } else { bpal.accent };
                fill_round_rect(dc, pill_x, pill_y, pill_w, pill_h, 14.0, pbg);
                if !pill_active {
                    stroke_round_rect(dc, pill_x + 0.5, pill_y + 0.5, pill_w - 1.0, pill_h - 1.0, 14.0, 1.0, bpal.accent.with_alpha(0.35));
                }
                draw_text(dc, s.notif_banner_copy_code, &engine.fonts.caption_bold_center, pill_x, pill_y, pill_w, pill_h, pfg);
            } else {
                let title = if lang == Lang::ZhCn { "自定义通知弹窗预览" } else { "Custom Banner Preview" };
                let body = if lang == Lang::ZhCn {
                    "真实桌面毛玻璃、G2 超椭圆与实时配色效果"
                } else {
                    "Live DWM glass blur, G2 squircles and theme colors."
                };
                draw_text(dc, title, &engine.fonts.body_bold_left, text_x, meta_y + 19.0, text_w, 20.0, bpal.text_primary);
                if stacked_count == 1 {
                    draw_text(dc, body, &engine.fonts.body_wrap, text_x, meta_y + 40.0, text_w, 34.0, bpal.text_secondary);
                } else {
                    draw_text(dc, body, &engine.fonts.caption_left, text_x, meta_y + 39.0, text_w, 16.0, bpal.text_secondary);
                }
                if show_hero_img {
                    let img_x = text_x;
                    let img_y = meta_y + 68.0;
                    let img_w = text_w.max(60.0);
                    let img_h = 34.0;
                    crate::render::fill_vertical_gradient_round_rect(
                        dc,
                        img_x,
                        img_y,
                        img_w,
                        img_h,
                        7.0,
                        bpal.accent.with_alpha(0.32),
                        bpal.accent.with_alpha(0.18),
                        bpal.card_btn,
                    );
                    stroke_round_rect(dc, img_x + 0.5, img_y + 0.5, img_w - 1.0, img_h - 1.0, 7.0, 1.0, bpal.border);
                    fill_circle(dc, img_x + 18.0, img_y + 13.0, 4.5, bpal.accent.with_alpha(0.85));
                    draw_text(
                        dc,
                        if lang == Lang::ZhCn { "媒体附件预览" } else { "Media attachment" },
                        &engine.fonts.caption_left,
                        img_x + 30.0,
                        img_y,
                        (img_w - 36.0).max(40.0),
                        img_h,
                        bpal.text_secondary,
                    );
                }
            }
            if show_actions && stacked_count == 1 {
                let btn_y = start_cy + card_h - 34.0;
                let btn_h = 24.0;
                let avail_w = (card_w - (text_x - cx) - pad).max(120.0);
                let gap = 6.0;
                let bw_a = ((avail_w - gap) * 0.5).clamp(56.0, 114.0);
                let labels = if lang == Lang::ZhCn { ["查看", "标为已读"] } else { ["View", "Mark read"] };
                for (bi, lbl) in labels.iter().enumerate() {
                    let bx = text_x + bi as f32 * (bw_a + gap);
                    let hov_b = is_hovered && bi == 0;
                    fill_round_rect(
                        dc,
                        bx,
                        btn_y,
                        bw_a,
                        btn_h,
                        8.0,
                        if hov_b {
                            bpal.accent.with_alpha(if bpal.is_dark_surface { 0.28 } else { 0.18 })
                        } else {
                            bpal.card_btn
                        },
                    );
                    stroke_round_rect(
                        dc,
                        bx + 0.5,
                        btn_y + 0.5,
                        bw_a - 1.0,
                        btn_h - 1.0,
                        8.0,
                        1.0,
                        if hov_b { bpal.accent.with_alpha(0.45) } else { bpal.card_btn_border },
                    );
                    draw_text(dc, lbl, &engine.fonts.caption_bold_center, bx + 4.0, btn_y, bw_a - 8.0, btn_h, bpal.text_primary);
                }
            }
        }

        if is_hovered {
            let r_c = HitRect::new(cx + card_w - 30.0, start_cy + 8.0, 22.0, 22.0);
            let r_m = HitRect::new(cx + card_w - 56.0, start_cy + 8.0, 22.0, 22.0);
            fill_round_rect(dc, r_c.x, r_c.y, r_c.w, r_c.h, 11.0, bpal.close_btn_hover);
            stroke_round_rect(dc, r_c.x + 0.5, r_c.y + 0.5, r_c.w - 1.0, r_c.h - 1.0, 11.0, 1.0, bpal.close_icon_hover.with_alpha(0.35));
            draw_text(dc, "\u{E711}", &engine.fonts.icon_xs, r_c.x, r_c.y, r_c.w, r_c.h, bpal.close_icon_hover);
            fill_round_rect(dc, r_m.x, r_m.y, r_m.w, r_m.h, 11.0, bpal.card_btn);
            stroke_round_rect(dc, r_m.x + 0.5, r_m.y + 0.5, r_m.w - 1.0, r_m.h - 1.0, 11.0, 1.0, bpal.card_btn_border);
            draw_text(dc, "\u{E74F}", &engine.fonts.icon_xs, r_m.x, r_m.y, r_m.w, r_m.h, bpal.text_secondary);
        }

        if is_island && sample == NotifPreviewSample::Stacked {
            let dot_w = 5.0;
            let dot_gap = 5.0;
            let dx0 = cx + (card_w - 24.0) * 0.5;
            let dy = start_cy + card_h - 9.0;
            for i in 0..3 {
                fill_round_rect(
                    dc,
                    dx0 + i as f32 * (dot_w + dot_gap),
                    dy,
                    if i == 0 { 9.0 } else { dot_w },
                    dot_w,
                    2.5,
                    if i == 0 { bpal.accent } else { mul_alpha(bpal.text_secondary, 0.45) },
                );
            }
        }
        if !is_compact {
            fill_round_rect(
                dc,
                cx + 18.0,
                start_cy + card_h - 3.5,
                (card_w - 36.0) * 0.68,
                2.0,
                1.0,
                bpal.accent.with_alpha(if is_hovered { 0.85 } else { 0.45 }),
            );
        }

        // Stacked cards + overflow pill when sample == Stacked & non-island
        if stacked_count > 1 {
            let extra_samples = [
                ("M", if lang == Lang::ZhCn { "邮件 · 新消息提醒" } else { "Mail · New message" }),
                ("C", if lang == Lang::ZhCn { "日历 · 15 分钟后会议" } else { "Calendar · Meeting in 15m" }),
                ("W", if lang == Lang::ZhCn { "聊天 · 收到一条语音" } else { "Chat · Voice message" }),
                ("S", if lang == Lang::ZhCn { "系统 · 同步已完成" } else { "System · Sync completed" }),
            ];
            let mut cur_y = start_cy + card_h + stack_gap;
            for k in 0..(stacked_count - 1) {
                let (glyph, msg) = extra_samples[k % extra_samples.len()];
                let hk = extra_row_h;
                let rk = if is_compact { hk * 0.5 } else { radius.min(hk * 0.5) };
                let palk = bpal.shell_with_alpha((0.92 - k as f32 * 0.06).max(0.72));
                draw_blur_under(cx, cur_y, card_w, hk, rk);
                draw_banner_shell(engine, dc, cx, cur_y, card_w, hk, rk, cfg.notif_banner_squircle, &palk);
                let badge_s = (hk - 10.0).clamp(16.0, 28.0);
                let badge_y = cur_y + (hk - badge_s) * 0.5;
                fill_round_rect(dc, cx + 12.0, badge_y, badge_s, badge_s, 6.0, bpal.accent.with_alpha(0.22));
                draw_text(dc, glyph, &engine.fonts.caption_bold_center, cx + 12.0, badge_y, badge_s, badge_s, bpal.accent);
                draw_text(
                    dc,
                    msg,
                    &engine.fonts.caption_bold_left,
                    cx + 18.0 + badge_s,
                    cur_y,
                    (card_w - 28.0 - badge_s).max(40.0),
                    hk,
                    palk.text_primary,
                );
                cur_y += hk + stack_gap;
            }
            let pill_w = 104.0;
            let pill_h = 20.0;
            let pill_x = cx + (card_w - pill_w) * 0.5;
            let pill_y = cur_y + 2.0;
            fill_round_rect(dc, pill_x, pill_y, pill_w, pill_h, 10.0, bpal.bg);
            stroke_round_rect(dc, pill_x + 0.5, pill_y + 0.5, pill_w - 1.0, pill_h - 1.0, 10.0, 1.0, bpal.border);
            draw_text(
                dc,
                &format!("{} {} {}", stacked_count, if lang == Lang::ZhCn { "条可见" } else { "visible" }, s.notif_banner_more),
                &engine.fonts.caption_bold_center,
                pill_x,
                pill_y,
                pill_w,
                pill_h,
                bpal.text_primary,
            );
        }

        // Floating Liquid Glass Control Dock INSIDE Hero Stage bottom
        let sample_opts = [
            (s.notif_sample_standard, sample == NotifPreviewSample::Standard, SettingAct::NotifPreviewSample(NotifPreviewSample::Standard)),
            (s.notif_sample_otp, sample == NotifPreviewSample::Otp, SettingAct::NotifPreviewSample(NotifPreviewSample::Otp)),
            (s.notif_sample_stacked, sample == NotifPreviewSample::Stacked, SettingAct::NotifPreviewSample(NotifPreviewSample::Stacked)),
            (s.notif_sample_hovered, sample == NotifPreviewSample::Hovered, SettingAct::NotifPreviewSample(NotifPreviewSample::Hovered)),
        ];
        // Lock Pin button width strictly to max(pin, unpin) so toggling state causes 0.0px layout shift
        let pin_on_w = engine.measure_text_width(s.notif_unpin_desktop, &engine.fonts.caption_bold_center, 180.0, 24.0);
        let pin_off_w = engine.measure_text_width(s.notif_pin_desktop, &engine.fonts.caption_bold_center, 180.0, 24.0);
        let pin_w = (pin_on_w.max(pin_off_w) + 34.0).clamp(96.0, 148.0);
        let play_w = (engine.measure_text_width(s.notif_play_once, &engine.fonts.caption_bold_center, 140.0, 24.0) + 24.0).clamp(72.0, 120.0);
        let btns_w = pin_w + 6.0 + play_w;
        let dock_x = x + 10.0;
        let dock_w = (w - 20.0).max(200.0);
        let single_row_dock = dock_w >= 460.0;
        let dock_h = 42.0;
        let dock_y = *y + stage_h - dock_h - 10.0;

        draw_soft_shadow(dc, dock_x, dock_y, dock_w, dock_h, 13.0, 0.36);
        let dock_bg = if dark {
            Rgba::new(20, 22, 30, 0.72)
        } else {
            Rgba::new(255, 255, 255, 0.76)
        };
        crate::render::fill_squircle(engine, dc, dock_x, dock_y, dock_w, dock_h, 13.0, dock_bg);
        crate::render::fill_squircle_top_sheen_ctx(dc, dock_x, dock_y, dock_w, dock_h, 13.0, if dark { 0.14 } else { 0.72 });
        crate::render::stroke_squircle(
            engine,
            dc,
            dock_x + 0.5,
            dock_y + 0.5,
            dock_w - 1.0,
            dock_h - 1.0,
            12.5,
            1.0,
            Rgba::new(255, 255, 255, if dark { 0.16 } else { 0.85 }),
        );

        let seg_x = dock_x + 5.0;
        let seg_w = if single_row_dock { (dock_w - btns_w - 16.0).max(200.0) } else { (dock_w - 10.0).max(160.0) };
        let seg_h = 32.0;
        let seg_y = dock_y + (dock_h - seg_h) * 0.5;
        Self::draw_compact_seg(hits, clip, engine, dc, fc, hovered, pressed, seg_x, seg_y, seg_w, seg_h, &sample_opts);

        let draw_dock_actions = |hits: &mut Vec<HitItem>, pin_x: f32, btn_y: f32| {
            let pin_lbl = if pinned { s.notif_unpin_desktop } else { s.notif_pin_desktop };
            let r_pin = HitRect::new(pin_x, btn_y, pin_w, 32.0);
            let st_pin = Self::item_state(hits.len(), hovered, pressed, false);
            if pinned {
                let pbg = fc.accent.with_alpha(if dark { 0.24 } else { 0.14 });
                let pbd = fc.accent.with_alpha(if dark { 0.45 } else { 0.30 });
                crate::render::fill_squircle_ctx(dc, r_pin.x, r_pin.y, r_pin.w, r_pin.h, 9.0, pbg);
                crate::render::stroke_squircle_ctx(dc, r_pin.x + 0.5, r_pin.y + 0.5, r_pin.w - 1.0, r_pin.h - 1.0, 8.5, 1.0, pbd);
                fill_circle(dc, r_pin.x + 13.0, r_pin.y + r_pin.h * 0.5, 3.2, Rgba::new(34, 197, 94, 1.0));
                draw_text(
                    dc,
                    pin_lbl,
                    &engine.fonts.caption_bold_center,
                    r_pin.x + 14.0,
                    r_pin.y,
                    (r_pin.w - 18.0).max(20.0),
                    r_pin.h,
                    fc.accent,
                );
            } else {
                Self::draw_styled_action_btn(engine, dc, fc, r_pin, pin_lbl, ActionBtnStyle::Neutral, st_pin);
            }
            Self::push_named_hit(hits, clip, r_pin, SettingAct::TogglePinNotifPreview, pin_lbl, Role::Toggle(pinned));

            let r_play = HitRect::new(pin_x + pin_w + 6.0, btn_y, play_w, 32.0);
            let st_play = Self::item_state(hits.len(), hovered, pressed, false);
            Self::draw_styled_action_btn(engine, dc, fc, r_play, s.notif_play_once, ActionBtnStyle::Neutral, st_play);
            Self::push_named_hit(
                hits,
                clip,
                r_play,
                SettingAct::TestNotifBanner { otp: sample == NotifPreviewSample::Otp },
                s.notif_play_once,
                Role::Button,
            );
        };

        if single_row_dock {
            draw_dock_actions(hits, dock_x + dock_w - btns_w - 5.0, seg_y);
        }

        if layer_pushed {
            unsafe {
                dc.PopLayer();
            }
        }
        crate::render::stroke_squircle(
            engine,
            dc,
            x + 0.5,
            *y + 0.5,
            w - 1.0,
            stage_h - 1.0,
            11.5,
            1.0,
            fc.card_border,
        );
        *y += stage_h + 12.0;

        if !single_row_dock {
            draw_dock_actions(hits, x, *y);
            *y += 42.0;
        }

        // 3-Column Standalone Scenic Mini-Wallpaper Preset Cards (zero nested outer box)
        let preset_card_h = 114.0;
        let presets = [
            (NotifBannerPreset::FluentGlass, s.preset_fluent_glass, if lang == Lang::ZhCn { "悬浮毛玻璃" } else { "Fluent Glass" }),
            (NotifBannerPreset::DynamicIsland, s.preset_dynamic_island, if lang == Lang::ZhCn { "顶部弹簧岛" } else { "Spring Island" }),
            (NotifBannerPreset::CompactPill, s.preset_compact_pill, if lang == Lang::ZhCn { "单行极简药丸" } else { "Minimal Pill" }),
        ];
        let gap = ui_density().swatch_gap;
        let col_w = ((w - gap * 2.0) / 3.0).max(80.0);
        for (idx, (preset, label, sub)) in presets.iter().enumerate() {
            let cx_p = x + idx as f32 * (col_w + gap);
            let cy_p = *y;
            let r = HitRect::new(cx_p, cy_p, col_w, preset_card_h);
            let active = cfg.notif_banner_preset == *preset;
            let st = Self::item_state(hits.len(), hovered, pressed, false);
            let tile_bg = if st == ControlVisualState::Hover {
                fc.card_hover
            } else {
                fc.card_bg
            };
            crate::render::fill_squircle(engine, dc, cx_p, cy_p, col_w, preset_card_h, 12.0, tile_bg);
            if dark {
                crate::render::fill_squircle_top_sheen_ctx(dc, cx_p, cy_p, col_w, preset_card_h, 12.0, 0.06);
            }
            if active {
                let sel_rim = if dark {
                    Rgba::new(255, 255, 255, 0.62)
                } else {
                    Rgba::new(24, 30, 42, 0.72)
                };
                crate::render::stroke_squircle(
                    engine,
                    dc,
                    cx_p + 0.75,
                    cy_p + 0.75,
                    col_w - 1.5,
                    preset_card_h - 1.5,
                    11.25,
                    1.6,
                    sel_rim,
                );
            } else {
                crate::render::stroke_squircle(
                    engine,
                    dc,
                    cx_p + 0.5,
                    cy_p + 0.5,
                    col_w - 1.0,
                    preset_card_h - 1.0,
                    11.5,
                    1.0,
                    fc.card_border,
                );
            }

            // Concentric miniature wallpaper scene (12.0 - 6.0 = 6.0px corner radius)
            let mx = cx_p + 6.0;
            let my = cy_p + 6.0;
            let mw = (col_w - 12.0).max(40.0);
            let mh = 56.0;
            let m_dst = D2D_RECT_F {
                left: mx,
                top: my,
                right: mx + mw,
                bottom: my + mh,
            };
            let scene_bg = if dark { Rgba::new(22, 28, 44, 1.0) } else { Rgba::new(208, 222, 245, 1.0) };
            crate::render::fill_squircle(engine, dc, mx, my, mw, mh, 6.0, scene_bg);
            if let Some(ws) = wp {
                if let Some(ref b_light) = ws.bmp_blur_light {
                    let crop = (
                        D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: stage_h },
                        w,
                        stage_h,
                    );
                    draw_wallpaper_crop_rounded(dc, b_light, ws.fit, m_dst, 6.0, crop, 0.92);
                }
            }
            crate::render::stroke_squircle(engine, dc, mx + 0.5, my + 0.5, mw - 1.0, mh - 1.0, 5.5, 1.0, Rgba::new(255, 255, 255, if dark { 0.10 } else { 0.45 }));

            let preview_w = (mw - 20.0).clamp(48.0, 108.0);
            let px = mx + (mw - preview_w) * 0.5;
            match preset {
                NotifBannerPreset::FluentGlass => {
                    let py = my + 14.0;
                    draw_soft_shadow(dc, px, py, preview_w, 28.0, 7.0, 0.35);
                    fill_round_rect(dc, px, py, preview_w, 28.0, 7.0, if dark { Rgba::new(34, 38, 48, 0.88) } else { Rgba::new(255, 255, 255, 0.86) });
                    stroke_round_rect(dc, px + 0.5, py + 0.5, preview_w - 1.0, 27.0, 6.5, 1.0, Rgba::new(255, 255, 255, if dark { 0.16 } else { 0.72 }));
                    fill_round_rect(dc, px + 7.0, py + 8.0, 12.0, 12.0, 3.5, fc.accent);
                    fill_round_rect(dc, px + 23.0, py + 9.0, (preview_w - 31.0).max(8.0), 4.0, 2.0, fc.ink_primary.with_alpha(0.78));
                    fill_round_rect(dc, px + 23.0, py + 16.0, (preview_w - 40.0).max(8.0), 3.0, 1.5, fc.ink_secondary.with_alpha(0.65));
                }
                NotifBannerPreset::DynamicIsland => {
                    let pw = (preview_w * 0.86).max(44.0);
                    let ipx = mx + (mw - pw) * 0.5;
                    let py = my + 16.0;
                    crate::render::draw_squircle_glow(engine, dc, ipx, py, pw, 24.0, 12.0, fc.accent.with_alpha(0.55), 0.45);
                    fill_round_rect(dc, ipx, py, pw, 24.0, 12.0, Rgba::new(14, 16, 22, 0.96));
                    stroke_round_rect(dc, ipx + 0.5, py + 0.5, pw - 1.0, 23.0, 11.5, 1.0, fc.accent.with_alpha(0.55));
                    fill_circle(dc, ipx + 11.0, py + 12.0, 4.5, fc.accent);
                    fill_round_rect(dc, ipx + 21.0, py + 10.0, (pw - 30.0).max(8.0), 4.0, 2.0, Rgba::new(240, 244, 250, 0.85));
                }
                NotifBannerPreset::CompactPill => {
                    let py = my + 18.0;
                    draw_soft_shadow(dc, px, py, preview_w, 20.0, 10.0, 0.30);
                    fill_round_rect(dc, px, py, preview_w, 20.0, 10.0, if dark { Rgba::new(34, 38, 48, 0.88) } else { Rgba::new(255, 255, 255, 0.90) });
                    stroke_round_rect(dc, px + 0.5, py + 0.5, preview_w - 1.0, 19.0, 9.5, 1.0, Rgba::new(255, 255, 255, if dark { 0.16 } else { 0.72 }));
                    fill_circle(dc, px + 10.0, py + 10.0, 4.0, fc.accent);
                    fill_round_rect(dc, px + 18.0, py + 8.5, (preview_w - 26.0).max(8.0), 3.0, 1.5, fc.ink_primary.with_alpha(0.78));
                }
            }

            draw_text(
                dc,
                label,
                if active { &engine.fonts.caption_bold_center } else { &engine.fonts.caption_center },
                cx_p + 6.0,
                cy_p + 70.0,
                col_w - 12.0,
                18.0,
                fc.ink_primary,
            );
            draw_text(
                dc,
                sub,
                &engine.fonts.caption_center,
                cx_p + 6.0,
                cy_p + 88.0,
                col_w - 12.0,
                16.0,
                fc.ink_secondary,
            );
            Self::push_named_hit(hits, clip, r, SettingAct::NotifBannerPreset(*preset), label, Role::Toggle(active));
        }
        *y += preset_card_h + 12.0;
    }
}
