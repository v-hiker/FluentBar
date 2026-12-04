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
    pub(super) fn draw_monitor_topology_card(
        _hits: &mut Vec<HitItem>,
        _clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        lang: Lang,
        monitors: &[MonitorDesc],
        _hovered: Option<usize>,
        _pressed: Option<usize>,
        _dragging_slider: Option<&SettingAct>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let card_h = 218.0;
        Self::draw_fluent_card(dc, x, *y, w, card_h, fc);

        let primary = monitors.first();
        let px_w = primary.map(|m| m.width_px()).unwrap_or(1920);
        let sc = primary.map(|m| m.scale()).unwrap_or(1.0);
        let log_w = (px_w as f32 / sc).round() as i32;

        let area_x = x + 16.0;
        let area_y = *y + 50.0;
        let area_w = w - 32.0;
        let area_h = 152.0;
        let rects = Self::compute_topology_monitor_rects(monitors, area_x, area_y, area_w, area_h);
        let ext_badges: Vec<(usize, f32, f32, f32, f32, bool)> = monitors
            .iter()
            .zip(rects.iter())
            .enumerate()
            .filter_map(|(mi, (m, &(rx, ry, rw, rh)))| {
                (rw < 16.0 || rh < 16.0).then_some((mi, rx, ry, rw, rh, m.is_primary))
            })
            .collect();
        let (placed_badges, badge_overflow) = if ext_badges.is_empty() {
            (Vec::new(), 0)
        } else {
            Self::compute_topology_external_badges(&ext_badges, &rects, (area_x, area_y, area_w, area_h))
        };

        let mut hdr = if lang == Lang::ZhCn {
            format!(
                "已连接 {} 台显示器 · 主屏逻辑宽 {} DIP",
                monitors.len().max(1),
                log_w
            )
        } else {
            format!(
                "{} display(s) · Primary {} DIP",
                monitors.len().max(1),
                log_w
            )
        };
        if badge_overflow > 0 {
            hdr.push_str(&format!(" · +{badge_overflow}"));
        }
        draw_text(
            dc,
            &hdr,
            &engine.fonts.body_bold_left,
            x + 16.0,
            *y + 13.0,
            w - 32.0,
            24.0,
            fc.ink_primary,
        );

        fill_round_rect(dc, area_x, area_y, area_w, area_h, 6.0, fc.ctrl_bg);

        for (mi, (m, &(rx, ry, rw, rh))) in monitors.iter().zip(rects.iter()).enumerate() {
            let active = m.is_primary || cfg.multi_monitor_mode == MultiMonitorMode::AllMonitors;
            fill_round_rect(
                dc,
                rx,
                ry,
                rw,
                rh,
                4.0,
                if active { fc.card_active } else { fc.card_bg },
            );
            stroke_round_rect(
                dc,
                rx + 0.5,
                ry + 0.5,
                rw - 1.0,
                rh - 1.0,
                4.0,
                1.0,
                if m.is_primary { fc.accent } else { fc.ctrl_border },
            );
            if rw < 16.0 || rh < 16.0 {
                continue;
            }
            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: rx + 2.0,
                        top: ry + 2.0,
                        right: rx + rw - 2.0,
                        bottom: ry + rh - 2.0,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
            let badge = if m.is_primary {
                format!("{} {}", mi + 1, s.primary_badge)
            } else {
                format!("{} {}", mi + 1, s.secondary_badge)
            };
            let cy_mid = ry + rh * 0.5;
            if rh < 42.0 || rw < 64.0 {
                let short_badge = format!("{}", mi + 1);
                draw_text(
                    dc,
                    &short_badge,
                    &engine.fonts.caption_bold_center,
                    rx + 2.0,
                    ry + (rh - 18.0) * 0.5,
                    (rw - 4.0).max(8.0),
                    18.0,
                    if m.is_primary { fc.accent } else { fc.ink_primary },
                );
            } else {
                draw_text(
                    dc,
                    &badge,
                    &engine.fonts.caption_bold_center,
                    rx + 4.0,
                    (cy_mid - 19.0).max(ry + 4.0),
                    (rw - 8.0).max(12.0),
                    18.0,
                    if m.is_primary { fc.accent } else { fc.ink_primary },
                );
                let spec = if rw >= 112.0 {
                    format!("{}×{} @{}Hz", m.width_px(), m.height_px(), m.refresh_hz)
                } else {
                    format!("{}×{}", m.width_px(), m.height_px())
                };
                draw_text(
                    dc,
                    &spec,
                    &engine.fonts.caption_center,
                    rx + 4.0,
                    (cy_mid + 1.0).max(ry + 22.0),
                    (rw - 8.0).max(12.0),
                    18.0,
                    fc.ink_secondary,
                );
            }
            unsafe {
                dc.PopAxisAlignedClip();
            }
        }
        if !placed_badges.is_empty() {
            for (mi, bx, by, bw, bh, is_pri) in placed_badges {
                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: bx,
                            top: by,
                            right: bx + bw,
                            bottom: by + bh,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let lbl = format!("{}", mi + 1);
                draw_text(
                    dc,
                    &lbl,
                    &engine.fonts.caption_bold_center,
                    bx,
                    by,
                    bw,
                    bh,
                    if is_pri { fc.accent } else { fc.ink_primary },
                );
                unsafe {
                    dc.PopAxisAlignedClip();
                }
            }
        }
        *y += card_h + 10.0;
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
        _tab: SettingsTab,
        detail_zoom: Option<DetailZoomKind>,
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

        // Clip cleanly to 8 DIP Fluent rounded container using geometry layer
        let stage_rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        let layer_pushed = unsafe {
            if let Ok(geo) = engine.d2d_factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                rect: stage_rc,
                radiusX: 8.0,
                radiusY: 8.0,
            }) {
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

        // Compact readout badge (placed at bottom-right when bar is anchored to Top so it never overlaps top bar)
        let readout = match active_dim_hint {
            Some(hint) => format!("{hint} · {}Hz", display_hz),
            None => format!(
                "{} px · {} px · {}Hz",
                cfg.bar_height,
                cfg.icon_size.round() as i32,
                display_hz
            ),
        };
        let rw = (engine.measure_text_width(&readout, &engine.fonts.clock_date, 240.0, 22.0) + 20.0)
            .clamp(110.0, 250.0);
        let badge_y = if is_top { y + h - 34.0 } else { y + 12.0 };
        fill_round_rect(
            dc,
            x + w - rw - 12.0,
            badge_y,
            rw,
            22.0,
            4.0,
            Rgba::new(0, 0, 0, 0.42),
        );
        draw_text(
            dc,
            &readout,
            &engine.fonts.clock_date,
            x + w - rw - 8.0,
            badge_y,
            rw - 8.0,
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
        let pitch = icon_sz_vis + icon_gap_vis;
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
        let origin_x = cluster_x + controls_w;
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
            &slots,
            hovered,
            is_top,
            is_dock,
            bar_y,
            bar_h_vis,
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
                DetailZoomKind::SurfaceClarity => {
                    let lr = if is_dock { (cfg.dock_corner_radius * 0.9).clamp(4.0, 20.0) } else { 0.0 };
                    if matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                        draw_zoomed_wp(lx, ly, lw, lh, lr, true);
                    }
                    if is_dock {
                        crate::render::draw_atrium_dock_glass(
                            dc,
                            lx,
                            ly,
                            lw,
                            lh,
                            lr,
                            pal.bar_tint,
                            pal,
                            cfg.material,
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
                            pal.bar_tint,
                            pal,
                            cfg.material,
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
        stroke_round_rect(
            dc,
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            8.0,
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
        let mat_count = mats.len();
        let cols = Self::compute_adaptive_grid_cols(w, 96.0, 5, 8.0);
        let mw = ((w - (cols.saturating_sub(1) as f32) * 8.0) / cols as f32).max(40.0);
        for (mi, (m, lbl)) in mats.into_iter().enumerate() {
            let col_i = mi % cols;
            let row_i = mi / cols;
            let r = HitRect::new(
                x + col_i as f32 * (mw + 8.0),
                *y + row_i as f32 * 64.0,
                mw,
                56.0,
            );
            let active = cfg.material == m;
            let st = Self::item_state(hits.len(), hovered, pressed, false);
            let bg = if active {
                fc.card_active
            } else if st == ControlVisualState::Pressed {
                fc.ctrl_pressed
            } else if st == ControlVisualState::Hover {
                fc.card_hover
            } else {
                fc.card_bg
            };
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
            // Rich material swatch preview matching each material's own Atrium optical preset
            let sx = r.x + 8.0;
            let sy = r.y + 8.0;
            let sw = r.w - 16.0;
            let sh = 20.0;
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
            match m {
                BackdropMaterial::LiquidGlass => {
                    crate::render::fill_vertical_gradient_round_rect(
                        dc,
                        sx,
                        sy,
                        sw,
                        sh,
                        4.0,
                        Rgba::new(64, 172, 242, 0.92),
                        Rgba::new(42, 120, 212, 0.90),
                        Rgba::new(78, 92, 206, 0.88),
                    );
                }
                BackdropMaterial::Acrylic => {
                    crate::render::fill_vertical_gradient_round_rect(
                        dc,
                        sx,
                        sy,
                        sw,
                        sh,
                        4.0,
                        Rgba::new(138, 178, 214, 0.72),
                        Rgba::new(104, 146, 186, 0.72),
                        Rgba::new(84, 120, 158, 0.76),
                    );
                }
                _ => {}
            }
            draw_glass_surface(dc, sx, sy, sw, sh, 4.0, sw_pal.bar_tint, &sw_pal, m);
            stroke_round_rect(
                dc,
                r.x + 0.5,
                r.y + 0.5,
                r.w - 1.0,
                r.h - 1.0,
                6.0,
                if active { 1.5 } else { 1.0 },
                if active { fc.accent } else { fc.card_border },
            );
            draw_text(
                dc,
                lbl,
                &engine.fonts.clock_date,
                r.x + 2.0,
                r.y + 32.0,
                r.w - 4.0,
                18.0,
                if active { fc.accent } else { fc.ink_primary },
            );
            Self::push_named_hit(hits, clip, r, SettingAct::Material(m), lbl, Role::Toggle(active));
        }
        let mat_rows = (mat_count + cols - 1) / cols;
        *y += mat_rows as f32 * 64.0 + 4.0;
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
        let stack_hdr = w < 430.0;
        let h = if stack_hdr { 182.0 } else { 148.0 };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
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
                (w - pop_w - rep_w - 48.0).max(40.0)
            },
            24.0,
            fc.ink_primary,
        );

        let (r_rep, r_pop) = if stack_hdr {
            let bw = ((w - 40.0) * 0.5).max(48.0);
            (
                HitRect::new(x + 16.0, *y + 39.0, bw, 26.0),
                HitRect::new(x + 24.0 + bw, *y + 39.0, bw, 26.0),
            )
        } else {
            let r_pop = HitRect::new(x + w - pop_w - 16.0, *y + 9.0, pop_w, 26.0);
            let r_rep = HitRect::new(r_pop.x - rep_w - 8.0, *y + 9.0, rep_w, 26.0);
            (r_rep, r_pop)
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
            fill_round_rect(dc, r_pop.x, r_pop.y, r_pop.w, r_pop.h, 4.0, fc.card_active);
            stroke_round_rect(
                dc,
                r_pop.x + 0.5,
                r_pop.y + 0.5,
                r_pop.w - 1.0,
                r_pop.h - 1.0,
                4.0,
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

        let px = x + 16.0;
        let py = *y + if stack_hdr { 74.0 } else { 40.0 };
        let pw = (w - 32.0).max(40.0);
        let ph = 86.0;
        fill_round_rect(dc, px, py, pw, ph, 6.0, fc.ctrl_bg);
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
    pub(super) fn draw_specimen_icons(
        hits: &mut Vec<HitItem>,
        icons: &mut IconCache,
        preview_apps: &[(String, String, isize)],
        dc: &ID2D1DeviceContext,
        slots: &[crate::taskbar::IconSlotLayout],
        hovered: Option<usize>,
        expand_downward: bool,
        is_dock: bool,
        bar_y: f32,
        bar_h: f32,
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

        for (i, sl) in slots.iter().enumerate() {
            let sz = sl.size;
            let ix = sl.center_x - sz * 0.5;
            let iy = sl.center_y - sz * 0.5;
            let r = (sz * 0.24).clamp(4.0, 8.0);
            let hov = hovered == Some(hits.len());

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
                        sz - sh_pad * 0.6,
                        sz - sh_pad * 0.6,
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
                        right: ix + sz,
                        bottom: iy + sz,
                    },
                );
                if hov {
                    stroke_round_rect(
                        dc,
                        ix - 1.5,
                        iy - 1.5,
                        sz + 3.0,
                        sz + 3.0,
                        r,
                        1.0,
                        Rgba::new(255, 255, 255, 0.45),
                    );
                }
            } else {
                let (bg, fg) = palette[i % palette.len()];
                fill_round_rect(dc, ix, iy, sz, sz, r, bg);
                let em = sz * 0.44;
                let ex = sl.center_x - em * 0.5;
                let ey = sl.center_y - em * 0.5;
                match i % 3 {
                    0 => fill_round_rect(dc, ex, ey, em, em, em * 0.25, fg),
                    1 => {
                        fill_round_rect(dc, ex, ey + em * 0.12, em, em * 0.24, 2.0, fg);
                        fill_round_rect(dc, ex, ey + em * 0.56, em * 0.72, em * 0.24, 2.0, fg);
                    }
                    _ => fill_round_rect(dc, ex, ey, em, em, em * 0.5, fg),
                }
            }

            if i < 3 {
                let (ind_w, ind_h) = if is_dock {
                    (if i == 0 { 6.5 } else { 3.2 }, 3.2)
                } else {
                    (if i == 0 { (sz * 0.42).max(8.0) } else { 5.0 }, 2.5)
                };
                let ind_y = if expand_downward {
                    bar_y + 2.0
                } else {
                    bar_y + bar_h - if is_dock { 4.8 } else { 4.5 }
                };
                let ind_col = if i == 0 {
                    if dark {
                        Rgba::new(255, 255, 255, 0.92)
                    } else {
                        accent
                    }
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
}
