use super::*;

impl TaskbarManager {
    pub(super) fn render_bar(&mut self, idx: usize) {
        self.bars[idx].needs_render = false;
        self.render_bar_inner(idx, false);
        if self.bars[idx].needs_render {
            self.bars[idx].needs_render = false;
            self.render_bar_inner(idx, false);
        }
    }

    pub(super) fn render_bar_for_takeover(&mut self, idx: usize) {
        self.bars[idx].needs_render = false;
        self.render_bar_inner(idx, true);
        if self.bars[idx].needs_render {
            self.bars[idx].needs_render = false;
            self.render_bar_inner(idx, true);
        }
    }

    pub(super) fn render_bar_inner(&mut self, idx: usize, allow_hidden: bool) {
        if self.cfg.bar_edge.is_vertical() {
            self.render_vertical_bar_inner(idx, allow_hidden);
            return;
        }
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let cfg = &self.cfg;
        let icon_effect = cfg.effective_notification_icon_effect();
        let alert_style = cfg.taskbar_alert_style;
        let tray_effect = cfg.effective_tray_notification_effect();
        let anims_enabled = cfg.animations_enabled;
        let now = Instant::now();
        let lift_direction = if cfg.bar_edge == BarEdge::Top { 1.0 } else { -1.0 };
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        let pal = ThemePalette::from_config(cfg);
        let engine = &self.engine;
        let sys = &self.last_sys_state;
        let ime = &self.ime_status;
        let main_hwnd = self.main_hwnd;
        let expand_downward = cfg.bar_edge == BarEdge::Top;

        let mut proxy_geom: Option<(i32, i32, i32, i32, i32, i32)> = None;
        let mut proxy_apps_px: Option<(i32, i32)> = None;
        let mut proxy_chevron_rc = RECT::default();
        let mut proxy_bar_rc = RECT::default();
        let mut device_recovered = false;
        let mut plugin_layout_changed = false;
        let right_reserve_for_apps: f32;
        let open_flags = self.open_flyouts;
        let tray_overflow_open_here = self.tray_overflow.as_ref()
            .is_some_and(|popup| popup.visible && popup.owner_bar_idx == Some(idx));
        let app_overflow_open_here = self
            .app_overflow
            .as_ref()
            .map(|p| p.visible && p.owner_bar_idx == Some(idx))
            .unwrap_or(false);
        if !anims_enabled {
            let snap_targets = compute_bar_control_anim_targets(
                tray_overflow_open_here,
                self.bars[idx].tray_drag_over_overflow,
                app_overflow_open_here,
                open_flags,
                self.bars[idx].hovered_control,
                self.bars[idx].pressed_control,
                self.bars[idx].ctx_locked_control,
            );
            self.bars[idx].control_anim.sync_targets(&snap_targets, false);
        }
        let dark_mode = cfg.is_dark();
        let tray_host_idx = self.tray_host_bar_idx();
        let proxy_host_idx = tray_host_idx.unwrap_or(0);
        let is_proxy_host = idx == proxy_host_idx;

        let (
            is_primary,
            show_show_desktop,
            show_notif,
            show_clock,
            show_qs,
            show_ime,
            show_tray,
            show_search,
            show_sys_mon,
        ) = {
            let p = self.bars[idx].mon.is_primary;
            (
                p,
                cfg.show_desktop_scope.visible_on(p),
                cfg.effective_show_notifications(p),
                cfg.clock_scope.visible_on(p),
                cfg.qs_scope.visible_on(p),
                cfg.effective_show_ime(p),
                cfg.tray_scope.visible_on(p),
                cfg.effective_show_search(p),
                cfg.show_sys_monitor && cfg.sys_monitor_scope.visible_on(p),
            )
        };
        let show_task_view = cfg.effective_show_task_view(is_primary);
        let lead_w = leading_buttons_width(show_search, show_task_view);
        let (eff_bar_style, max_min_alpha) =
            compute_effective_bar_for_maximized(cfg, self.bars[idx].has_maximized_window);
        let is_dock = eff_bar_style == BarStyle::FloatingDock;
        let incoming_target_idx = self.incoming_promote_drag.as_ref().and_then(|inc| {
            self.bars
                .iter()
                .position(|b| {
                    inc.screen_x >= b.mon.bounds.left
                        && inc.screen_x < b.mon.bounds.right
                        && inc.screen_y >= b.mon.bounds.top
                        && inc.screen_y < b.mon.bounds.bottom
                })
                .or(inc.source_bar_idx)
                .or(tray_host_idx)
        });

        let (
            luma_grid,
            live_strip,
            seg_dark,
            bar_x_px,
            bar_w_px,
            mon_w_px,
            bar_v0,
            bar_v1,
            mon_left,
            ov_x_px,
            tint_luma,
            tint_a,
            plate_sc,
            eff_mat_for_plate,
            ctrl_y,
            ctrl_h,
            ctrl_r,
        ) = {
            let bar = &mut self.bars[idx];
            if (bar.hidden_for_fullscreen
                || bar.auto_hidden
                || bar.pre_hidden_for_fullscreen_until.is_some())
                && !allow_hidden
            {
                return;
            }
            device_recovered |= bar.sync_surface_generation();
            let sc = bar.scale;
            let bar_h = bar.bar_h as f32 / sc;
            let bar_top = (bar.bar_y - bar.ov_y) as f32 / sc;
            let remote_fallback = bar.remote_compat_active
                && matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic);
            let blur_missing =
                bar_needs_backdrop_host_for_bar(bar, cfg) && bar.rounded_backdrop.is_none();
            let mut eff_tint = if blur_missing {
                pal.bar_tint.with_alpha(0.94)
            } else if remote_fallback {
                pal.bar_tint.with_alpha(pal.bar_tint.a.max(0.72))
            } else {
                pal.bar_tint
            };
            if max_min_alpha > 0.0 {
                eff_tint.a = eff_tint.a.max(max_min_alpha);
            }
            let eff_mat = if blur_missing {
                BackdropMaterial::Solid
            } else if remote_fallback {
                BackdropMaterial::Mica
            } else {
                cfg.material
            };
            if matches!(eff_mat, BackdropMaterial::Mica | BackdropMaterial::MicaAlt) {
                if bar.mica_wallpaper.is_none() {
                    let (luma, mica) = crate::render::build_monitor_wallpaper_luma_and_mica(
                        &bar.surface.dc, &bar.mon, bar.surface.device_generation,
                    );
                    bar.mica_wallpaper = Some(mica);
                    if bar.wallpaper_luma.is_none() {
                        bar.wallpaper_luma = Some(luma.map(std::rc::Rc::new));
                    }
                }
            } else if eff_mat != BackdropMaterial::Solid && bar.wallpaper_luma.is_none() {
                bar.wallpaper_luma = Some(
                    crate::render::sample_monitor_wallpaper_luma_grid(&bar.mon).map(std::rc::Rc::new)
                );
            }
            let luma_grid = if eff_mat != BackdropMaterial::Solid {
                bar.wallpaper_luma.as_ref().and_then(|opt| opt.clone())
            } else {
                None
            };
            let mon_w_px = (bar.mon.bounds.right - bar.mon.bounds.left).max(1) as f32;
            let mon_h_px = (bar.mon.bounds.bottom - bar.mon.bounds.top).max(1) as f32;
            let bar_v0 = ((bar.bar_y - bar.mon.bounds.top) as f32 / mon_h_px).clamp(0.0, 1.0);
            let bar_v1 =
                (((bar.bar_y + bar.bar_h) - bar.mon.bounds.top) as f32 / mon_h_px).clamp(0.0, 1.0);
            let tint_luma =
                (0.2126 * eff_tint.r + 0.7152 * eff_tint.g + 0.0722 * eff_tint.b).clamp(0.0, 1.0);
            let tint_a = eff_tint.a.clamp(0.0, 1.0);
            bar.last_drawn_tint = (tint_luma, tint_a);
            let live_strip = if matches!(eff_mat, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                bar.live_backdrop_luma.clone()
            } else {
                None
            };
            let seg_dark = bar.segment_dark_backdrop;
            let bar_x_px = bar.bar_x;
            let bar_w_px = bar.bar_w.max(1) as f32;
            const CTRL_INSET_V: f32 = 5.0;
            let ctrl_h = (bar_h - CTRL_INSET_V * 2.0).max(20.0);
            let ctrl_y = bar_top + CTRL_INSET_V;
                let ctrl_r = compute_dock_plate_radius(
                eff_bar_style,
                cfg.dock_corner_radius,
                bar_h,
                CTRL_INSET_V,
                ctrl_h,
                6.0,
            );
            (
                luma_grid,
                live_strip,
                seg_dark,
                bar_x_px,
                bar_w_px,
                mon_w_px,
                bar_v0,
                bar_v1,
                bar.mon.bounds.left,
                bar.ov_x,
                tint_luma,
                tint_a,
                sc,
                eff_mat,
                ctrl_y,
                ctrl_h,
                ctrl_r,
            )
        };
        let bar_style_now = eff_bar_style;
        let surface_strip: Option<[f32; crate::render::LIVE_BAR_LUMA_COLS]> =
            if eff_mat_for_plate == BackdropMaterial::Solid {
                None
            } else if let Some(strip) = live_strip.as_ref().filter(|s| s.len() == crate::render::LIVE_BAR_LUMA_COLS) {
                let mut out = [0.5f32; crate::render::LIVE_BAR_LUMA_COLS];
                for (dst, &bg) in out.iter_mut().zip(strip.iter()) {
                    *dst = (bg * (1.0 - tint_a) + tint_luma * tint_a).clamp(0.0, 1.0);
                }
                Some(out)
            } else {
                luma_grid.as_ref().map(|grid| {
                    let mut out = [0.5f32; crate::render::LIVE_BAR_LUMA_COLS];
                    let n = crate::render::LIVE_BAR_LUMA_COLS as f32;
                    for (i, dst) in out.iter_mut().enumerate() {
                        let sx0 = bar_x_px as f32 + (i as f32 / n) * bar_w_px;
                        let sx1 = bar_x_px as f32 + ((i + 1) as f32 / n) * bar_w_px;
                        let u0 = ((sx0 - mon_left as f32) / mon_w_px).clamp(0.0, 1.0);
                        let u1 = ((sx1 - mon_left as f32) / mon_w_px).clamp(0.0, 1.0);
                        let wall_luma = grid.sample_norm_rect(u0, u1, bar_v0, bar_v1);
                        *dst = (wall_luma * (1.0 - tint_a) + tint_luma * tint_a).clamp(0.0, 1.0);
                    }
                    out
                })
            };
        let resolved_dark_strip = resolve_bar_segment_dark_strip(
            eff_mat_for_plate,
            dark_mode,
            surface_strip.as_ref().map(|s| s.as_slice()),
            &seg_dark,
        );
        let surface_luma_for = |rect_x: f32, rect_w: f32| -> Option<f32> {
            if eff_mat_for_plate == BackdropMaterial::Solid {
                return None;
            }
            if let Some(strip) = live_strip.as_ref() {
                let sx0 = ov_x_px as f32 + rect_x * plate_sc;
                let sx1 = sx0 + rect_w.max(1.0) * plate_sc;
                let u0 = ((sx0 - bar_x_px as f32) / bar_w_px).clamp(0.0, 1.0);
                let u1 = ((sx1 - bar_x_px as f32) / bar_w_px).clamp(0.0, 1.0);
                let bg_luma = crate::render::sample_luma_strip_range(strip, u0, u1);
                return Some((bg_luma * (1.0 - tint_a) + tint_luma * tint_a).clamp(0.0, 1.0));
            }
            luma_grid.as_ref().map(|grid| {
                let sx0 = ov_x_px as f32 + rect_x * plate_sc;
                let sx1 = sx0 + rect_w.max(1.0) * plate_sc;
                let u0 = ((sx0 - mon_left as f32) / mon_w_px).clamp(0.0, 1.0);
                let u1 = ((sx1 - mon_left as f32) / mon_w_px).clamp(0.0, 1.0);
                let wall_luma = grid.sample_norm_rect(u0, u1, bar_v0, bar_v1);
                (wall_luma * (1.0 - tint_a) + tint_luma * tint_a).clamp(0.0, 1.0)
            })
        };
        let plate_style_for = |rect_x: f32, rect_w: f32| -> BarControlPlateStyle {
            compute_control_plate_style(
                bar_style_now,
                eff_mat_for_plate,
                dark_mode,
                surface_luma_for(rect_x, rect_w),
            )
        };
        let ink_for = |rect_x: f32, rect_w: f32| -> BarInkPalette {
            let sx0 = ov_x_px as f32 + rect_x * plate_sc;
            let sx1 = sx0 + rect_w.max(1.0) * plate_sc;
            let u0 = ((sx0 - bar_x_px as f32) / bar_w_px).clamp(0.0, 1.0);
            let u1 = ((sx1 - bar_x_px as f32) / bar_w_px).clamp(0.0, 1.0);
            let dark_backdrop = sample_segment_dark_backdrop(
                &resolved_dark_strip,
                surface_strip.as_ref().map(|s| s.as_slice()),
                eff_mat_for_plate,
                dark_mode,
                u0,
                u1,
            );
            bar_ink_palette_for_backdrop(dark_backdrop)
        };
        let pal_with_ink = |ink: BarInkPalette| -> ThemePalette {
            let mut p = pal.clone();
            p.text_primary = ink.text_primary;
            p.text_secondary = ink.text_secondary;
            p.accent = ink.accent;
            p.accent_text = ink.accent_text;
            p.border = ink.border;
            p
        };

        let base_clip_rc = compute_overlay_base_clip_rect(&self.bars[idx], cfg);
        let mut icon_protrusions: Vec<RECT> = Vec::new();
        let mut tooltip_protrusions: Vec<RECT> = Vec::new();

        {
            let bar = &mut self.bars[idx];
            let sc = bar.scale;
            let _log_w = bar.ov_w as f32 / sc;
            let _log_h = bar.ov_h as f32 / sc;
            let bar_h = bar.bar_h as f32 / sc;
            let cap_x = (bar.bar_x - bar.ov_x) as f32 / sc;
            let cap_w = bar.bar_w as f32 / sc;
            let bar_top = (bar.bar_y - bar.ov_y) as f32 / sc;

            let mica_crop = matches!(cfg.material, BackdropMaterial::Mica | BackdropMaterial::MicaAlt).then(|| (
                D2D_RECT_F {
                    left: (bar.bar_x - bar.mon.bounds.left) as f32,
                    top: (bar.bar_y - bar.mon.bounds.top) as f32,
                    right: (bar.bar_x + bar.bar_w - bar.mon.bounds.left) as f32,
                    bottom: (bar.bar_y + bar.bar_h - bar.mon.bounds.top) as f32,
                },
                bar.mon.width_px() as f32,
                bar.mon.height_px() as f32,
            ));

            bar.surface.begin_draw(sc);
            let dc = &bar.surface.dc;

            let remote_fallback = bar.remote_compat_active
                && matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic);
            let blur_missing =
                bar_needs_backdrop_host_for_bar(bar, cfg) && bar.rounded_backdrop.is_none();
            let (mut eff_tint, eff_material) = if blur_missing {
                (pal.bar_tint.with_alpha(0.94), BackdropMaterial::Solid)
            } else if remote_fallback {
                let mat = if bar.mica_wallpaper.is_some() {
                    BackdropMaterial::Mica
                } else {
                    BackdropMaterial::Solid
                };
                (pal.bar_tint.with_alpha(pal.bar_tint.a.max(0.72)), mat)
            } else {
                (pal.bar_tint, cfg.material)
            };
            if max_min_alpha > 0.0 {
                eff_tint.a = eff_tint.a.max(max_min_alpha);
            }

            if is_dock {
                let radius = cfg.dock_corner_radius.min(bar_h * 0.5);
                bar.dock_surface_cache.draw(
                    dc,
                    sc,
                    bar.surface.device_generation,
                    cap_x,
                    bar_top,
                    cap_w,
                    bar_h,
                    radius,
                    eff_tint,
                    &pal,
                    eff_material,
                    cfg.dock_shadow_strength,
                    cfg.dock_highlight_strength,
                    bar.mica_wallpaper.as_ref(),
                    mica_crop,
                    bar.surface.acrylic_noise_brush.as_ref(),
                );
            } else {
                bar.dock_surface_cache.draw_docked(
                    dc,
                    sc,
                    bar.surface.device_generation,
                    cap_x,
                    bar_top,
                    cap_w,
                    bar_h,
                    eff_tint,
                    &pal,
                    eff_material,
                    bar.mica_wallpaper.as_ref(),
                    mica_crop,
                    bar.surface.acrylic_noise_brush.as_ref(),
                    cfg.bar_edge,
                );
            }

            // Right-side layout (each component independently controlled by per-monitor scope)
            let right_pad = if is_dock {
                compute_dock_side_padding(cfg.dock_padding, cfg.dock_corner_radius, bar_h)
            } else {
                6.0
            };
            let mut rx = cap_x + cap_w - right_pad;
            if show_show_desktop {
                let (line_x, hit) = compute_show_desktop_rect(cap_x, cap_w, bar_top, bar_h, is_dock, right_pad);
                bar.show_desktop_rect = hit;
                let sd_ink = ink_for(hit.x, hit.w);
                let sd_lv = bar.control_anim.plate_level(BarControlKind::ShowDesktop);
                let sd_t = (sd_lv * 2.0).clamp(0.0, 1.0);
                let sd_x = line_x + 2.0;
                let sd_w = (hit.w - 4.0).max(6.0);
                draw_control_plate_level(&bar.surface, sd_x, ctrl_y, sd_w, ctrl_h, ctrl_r, plate_style_for(sd_x, sd_w), sd_lv);
                let line_w = 1.0 + sd_t;
                let pad_v = 14.0 - 4.0 * sd_t;
                let line_col = Rgba::lerp(sd_ink.border, sd_ink.text_secondary, sd_t);
                bar.surface.fast_fill_round_rect(line_x, bar_top + pad_v, line_w, (bar_h - pad_v * 2.0).max(4.0), line_w * 0.5, line_col);
                rx = line_x - 4.0;
            } else {
                bar.show_desktop_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // Independent Notification Bell (customizable)
            if show_notif {
                let notif_w = 34.0;
                rx -= notif_w;
                bar.notif_rect = HitRect::new(rx, ctrl_y, notif_w, ctrl_h);
                let notif_ink = ink_for(rx, notif_w);
                draw_control_plate_level(&bar.surface, rx, ctrl_y, notif_w, ctrl_h, ctrl_r, plate_style_for(rx, notif_w), bar.control_anim.plate_level(BarControlKind::Notifications));
                let bell_open_t = ((bar.control_anim.plate_level(BarControlKind::Notifications) - 0.5) * 2.0).clamp(0.0, 1.0);
                let bell_col = Rgba::lerp(notif_ink.text_primary, notif_ink.accent, bell_open_t);
                if cfg.dnd_enabled {
                    crate::render::draw_dnd_bell_zz(
                        engine,
                        &bar.surface.dc,
                        rx + 2.0,
                        bar_top + 6.0,
                        notif_w - 4.0,
                        bar_h - 12.0,
                        bell_col,
                        true,
                    );
                } else {
                    bar.surface.fast_draw_text(
                        "\u{EA8F}",
                        &engine.fonts.icon_md,
                        rx,
                        ctrl_y,
                        notif_w,
                        ctrl_h,
                        bell_col,
                    );
                    if sys.unread_notifications > 0 {
                        match cfg.notif_badge_style {
                            NotifBadgeStyle::Count => {
                                let badge_txt = if sys.unread_notifications > 99 {
                                    "99+".to_string()
                                } else {
                                    sys.unread_notifications.to_string()
                                };
                                let bw = if badge_txt.len() >= 3 { 20.0 } else if badge_txt.len() == 2 { 16.0 } else { 13.0 };
                                let bx = rx + notif_w - bw - 1.5;
                                let by = bar_top + 7.5;
                                bar.surface.fast_fill_round_rect(bx, by, bw, 13.0, 6.5, notif_ink.accent);
                                bar.surface.fast_draw_text(&badge_txt, &engine.fonts.clock_date, bx, by - 1.0, bw, 14.0, notif_ink.accent_text);
                            }
                            NotifBadgeStyle::Dot => {
                                let bx = rx + notif_w - 11.0;
                                let by = bar_top + 9.0;
                                bar.surface.fast_fill_round_rect(bx, by, 7.0, 7.0, 3.5, notif_ink.accent);
                            }
                            NotifBadgeStyle::Hidden => {}
                        }
                    }
                }
                rx -= 4.0;
            } else {
                bar.notif_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // Customizable Clock (cached per displayed second/minute & format signature)
            if show_clock {
                let st = unsafe { GetLocalTime() };
                let time_fmt = taskbar_time_format(cfg);
                let clock_key = taskbar_clock_key(cfg, &st);
                let clock_sig = (
                    lang,
                    cfg.show_clock_seconds,
                    cfg.clock_show_date,
                    cfg.clock_single_line,
                    clock_format_hash(cfg.clock_time_format.as_bytes()),
                    clock_format_hash(cfg.clock_date_format.as_bytes()),
                );
                if clock_key != bar.cached_clock_key || clock_sig != bar.cached_clock_sig {
                    bar.cached_clock_key = clock_key;
                    bar.cached_clock_sig = clock_sig;
                    bar.cached_time_str = format_clock_string(time_fmt, &st, lang);
                    bar.cached_date_str = if !cfg.clock_show_date || cfg.clock_date_format.trim().is_empty() {
                        String::new()
                    } else {
                        format_clock_string(&cfg.clock_date_format, &st, lang)
                    };
                    let time_meas = normalize_clock_measure_template(&bar.cached_time_str);
                    let tw = if bar.cached_clock_time_meas.0 == time_meas {
                        bar.cached_clock_time_meas.1
                    } else {
                        let w = engine.measure_text_width(&time_meas, &engine.fonts.clock_bar, 200.0, 20.0);
                        bar.cached_clock_time_meas = (time_meas, w);
                        w
                    };
                    let dw = if bar.cached_date_str.is_empty() {
                        0.0
                    } else {
                        let date_meas = normalize_clock_measure_template(&bar.cached_date_str);
                        if bar.cached_clock_date_meas.0 == date_meas {
                            bar.cached_clock_date_meas.1
                        } else {
                            let w = engine.measure_text_width(&date_meas, &engine.fonts.clock_date, 220.0, 18.0);
                            bar.cached_clock_date_meas = (date_meas, w);
                            w
                        }
                    };
                    if !bar.cached_date_str.is_empty() && cfg.clock_single_line {
                        let combo = format!("{}  {}", bar.cached_time_str, bar.cached_date_str);
                        let combo_meas = normalize_clock_measure_template(&combo);
                        let cw = engine.measure_text_width(&combo_meas, &engine.fonts.clock_bar, 320.0, 20.0);
                        bar.cached_clock_w = cw.max(64.0).ceil() + 18.0;
                    } else {
                        bar.cached_clock_w = tw.max(dw).max(52.0).ceil() + 16.0;
                    }
                }
                let clock_w = bar.cached_clock_w;
                rx -= clock_w;
                bar.clock_rect = HitRect::new(rx, ctrl_y, clock_w, ctrl_h);
                let clock_ink = ink_for(rx, clock_w);
                draw_control_plate_level(
                    &bar.surface,
                    rx,
                    ctrl_y,
                    clock_w,
                    ctrl_h,
                    ctrl_r,
                    plate_style_for(rx, clock_w),
                    bar.control_anim.plate_level(BarControlKind::Clock),
                );
                if bar.cached_date_str.is_empty() {
                    bar.surface.fast_draw_text(&bar.cached_time_str, &engine.fonts.clock_bar, rx, ctrl_y, clock_w, ctrl_h, clock_ink.text_primary);
                } else if cfg.clock_single_line {
                    let single = format!("{}  {}", bar.cached_time_str, bar.cached_date_str);
                    bar.surface.fast_draw_text(&single, &engine.fonts.clock_bar, rx, ctrl_y, clock_w, ctrl_h, clock_ink.text_primary);
                } else {
                    let top_off = (bar_h - 36.0) * 0.5;
                    bar.surface.fast_draw_text(&bar.cached_time_str, &engine.fonts.clock_bar, rx, bar_top + top_off, clock_w, 18.0, clock_ink.text_primary);
                    bar.surface.fast_draw_text(&bar.cached_date_str, &engine.fonts.clock_date, rx, bar_top + top_off + 17.0, clock_w, 17.0, clock_ink.text_secondary);
                }
                rx -= 4.0;
            } else {
                bar.clock_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // Customizable Quick Settings Capsule
            if show_qs {
                let has_bat = cfg.show_bar_battery && sys.battery.present;
                enum QsCapItem {
                    Wifi { pct: u32, enabled: bool },
                    Glyph(&'static str, Rgba),
                }
                let mut qs_items: Vec<QsCapItem> = Vec::with_capacity(4);
                if cfg.show_bar_wifi {
                    let wifi_en = sys.wifi_available && sys.wifi_enabled && !sys.wifi_ssid.is_empty();
                    qs_items.push(QsCapItem::Wifi {
                        pct: sys.wifi_signal,
                        enabled: wifi_en,
                    });
                }
                if cfg.show_bar_bluetooth {
                    let any_bt_conn = sys.bt_devices.iter().any(|d| d.audio_connected || d.connected);
                    let bt_col = if !sys.bt_enabled {
                        pal.text_secondary
                    } else if any_bt_conn {
                        pal.accent
                    } else {
                        pal.text_primary
                    };
                    qs_items.push(QsCapItem::Glyph("\u{E702}", bt_col));
                }
                if cfg.show_bar_volume {
                    let vol_g = crate::render::volume_level_glyph(sys.master_volume, sys.master_muted);
                    qs_items.push(QsCapItem::Glyph(vol_g, pal.text_primary));
                }
                if has_bat {
                    let bat_g = crate::render::battery_level_glyph(sys.battery.percent, sys.battery.charging);
                    qs_items.push(QsCapItem::Glyph(bat_g, pal.text_primary));
                }
                if !qs_items.is_empty() {
                    let qs_w = qs_items.len() as f32 * 22.0 + 10.0;
                    rx -= qs_w;
                    bar.qs_capsule_rect = HitRect::new(rx, ctrl_y, qs_w, ctrl_h);
                    let qs_ink = ink_for(rx, qs_w);
                    draw_control_plate_level(
                        &bar.surface,
                        rx,
                        ctrl_y,
                        qs_w,
                        ctrl_h,
                        ctrl_r,
                        plate_style_for(rx, qs_w),
                        bar.control_anim.plate_level(BarControlKind::QuickSettings),
                    );
                    for (gi, item) in qs_items.into_iter().enumerate() {
                        let gx = rx + 5.0 + gi as f32 * 22.0;
                        match item {
                            QsCapItem::Wifi { pct, enabled } => {
                                crate::render::draw_win11_wifi_icon(
                                    &bar.surface.dc,
                                    engine,
                                    gx,
                                    ctrl_y,
                                    22.0,
                                    ctrl_h,
                                    pct,
                                    false,
                                    enabled,
                                    qs_ink.text_primary,
                                    pal.bar_tint,
                                );
                            }
                            QsCapItem::Glyph(glyph, col) => {
                                let eff_col = if glyph == "\u{E702}" {
                                    let any_bt_conn = sys.bt_devices.iter().any(|d| d.audio_connected || d.connected);
                                    if !sys.bt_enabled {
                                        qs_ink.text_secondary
                                    } else if any_bt_conn {
                                        qs_ink.accent
                                    } else {
                                        qs_ink.text_primary
                                    }
                                } else {
                                    let _ = col;
                                    qs_ink.text_primary
                                };
                                bar.surface.fast_draw_text(
                                    glyph,
                                    &engine.fonts.icon_md,
                                    gx,
                                    ctrl_y,
                                    22.0,
                                    ctrl_h,
                                    eff_col,
                                );
                            }
                        }
                    }
                    rx -= 4.0;
                } else {
                    let qs_w = 28.0;
                    rx -= qs_w;
                    bar.qs_capsule_rect = HitRect::new(rx, ctrl_y, qs_w, ctrl_h);
                    let qs_ink = ink_for(rx, qs_w);
                    let qs_lv = bar.control_anim.plate_level(BarControlKind::QuickSettings);
                    draw_control_plate_level(&bar.surface, rx, ctrl_y, qs_w, ctrl_h, ctrl_r, plate_style_for(rx, qs_w), qs_lv);
                    let qs_open_t = ((qs_lv - 0.5) * 2.0).clamp(0.0, 1.0);
                    bar.surface.fast_draw_text(
                        "\u{E9E9}",
                        &engine.fonts.icon_md,
                        rx,
                        ctrl_y,
                        qs_w,
                        ctrl_h,
                        Rgba::lerp(qs_ink.text_primary, qs_ink.accent, qs_open_t),
                    );
                    rx -= 4.0;
                }
            } else {
                bar.qs_capsule_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // Language / IME Indicator: [Active Mode (only when IME supports input mode)] + [Active Layout/IME]
            if show_ime {
                let brand_w = if ime.icon_file.is_empty() { 28.0 } else { 26.0 };
                rx -= brand_w;
                bar.ime_brand_rect = HitRect::new(rx, ctrl_y, brand_w, ctrl_h);
                let brand_ink = ink_for(rx, brand_w);
                draw_control_plate_level(
                    &bar.surface,
                    rx,
                    ctrl_y,
                    brand_w,
                    ctrl_h,
                    ctrl_r,
                    plate_style_for(rx, brand_w),
                    bar.control_anim.plate_level(BarControlKind::ImeBrand),
                );
                if let Some(bmp) = bar.ime_icons.get(dc, &ime.icon_file, ime.icon_index) {
                    let dst = D2D_RECT_F {
                        left: rx + 5.0,
                        top: bar_top + (bar_h - 16.0) * 0.5,
                        right: rx + 21.0,
                        bottom: bar_top + (bar_h + 16.0) * 0.5,
                    };
                    draw_bitmap(dc, &bmp, dst);
                } else {
                    bar.surface.fast_draw_text(
                        &ime.lang_short,
                        &engine.fonts.caption_bold,
                        rx,
                        ctrl_y,
                        brand_w,
                        ctrl_h,
                        brand_ink.text_primary,
                    );
                }

                if ime.has_mode_button {
                    rx -= 2.0;
                    let mode_w = 24.0;
                    rx -= mode_w;
                    bar.ime_mode_rect = HitRect::new(rx, ctrl_y, mode_w, ctrl_h);
                    let mode_ink = ink_for(rx, mode_w);
                    draw_control_plate_level(
                        &bar.surface,
                        rx,
                        ctrl_y,
                        mode_w,
                        ctrl_h,
                        ctrl_r,
                        plate_style_for(rx, mode_w),
                        bar.control_anim.plate_level(BarControlKind::ImeMode),
                    );
                    if let Some(bmp) = ime
                        .mode_icon
                        .as_ref()
                        .and_then(|ic| bar.ime_icons.get_mode_icon(dc, ic, mode_ink.dark_backdrop))
                    {
                        let mx = rx + (mode_w - 16.0) * 0.5;
                        let my = bar_top + (bar_h - 16.0) * 0.5;
                        draw_bitmap(
                            dc,
                            &bmp,
                            D2D_RECT_F {
                                left: mx,
                                top: my,
                                right: mx + 16.0,
                                bottom: my + 16.0,
                            },
                        );
                    } else {
                        let ime_txt = if !ime.mode_text.is_empty() {
                            ime.mode_text.as_str()
                        } else if ime.is_chinese_mode {
                            s.ime_zh
                        } else {
                            s.ime_en
                        };
                        bar.surface.fast_draw_text(ime_txt, &engine.fonts.clock_bar, rx, ctrl_y, mode_w, ctrl_h, mode_ink.text_primary);
                    }
                } else {
                    bar.ime_mode_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                    if bar.hovered_control == Some(BarControlKind::ImeMode) {
                        bar.hovered_control = None;
                    }
                    if bar.ctx_locked_control == Some(BarControlKind::ImeMode) {
                        bar.ctx_locked_control = None;
                    }
                }
                rx -= 4.0;
            } else {
                bar.ime_brand_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                bar.ime_mode_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                if matches!(bar.ctx_locked_control, Some(BarControlKind::ImeBrand | BarControlKind::ImeMode)) {
                    bar.ctx_locked_control = None;
                }
            }

            let mon_w_est = crate::taskbar::monitor::compute_monitor_width(
                &cfg,
                ctrl_h,
                Lang::resolve(cfg.language),
            );
            let incoming_drag = if show_tray && incoming_target_idx == Some(idx) {
                self.incoming_promote_drag.as_ref()
            } else {
                None
            };
            let left_pad_min = if is_dock {
                compute_dock_side_padding(cfg.dock_padding, cfg.dock_corner_radius, bar_h)
            } else {
                10.0
            };
            let desired_app_floor = ((rx - cap_x - left_pad_min - lead_w) * 0.30).clamp(56.0, 160.0);
            let min_left_reserve = left_pad_min + lead_w + desired_app_floor;
            let plugin_res = if is_proxy_host && self.plugin_width_px > 0 {
                self.plugin_width_px as f32 / sc + 10.0
            } else {
                0.0
            };
            let sep_res = if is_dock { 14.0 } else { 10.0 };
            let avail_for_tray_and_mon =
                (rx - (cap_x + min_left_reserve) - plugin_res - sep_res).max(0.0);
            let tw = 28.0f32;
            let tgap = 2.0 + cfg.tray_outer_gap.clamp(0.0, 16.0);
            let chev_w = 24.0f32;
            let incoming_gap_est = if incoming_drag.is_some() {
                tw + if !self.tray_promoted.is_empty() { tgap } else { 0.0 }
            } else {
                0.0
            };
            let budget = compute_right_tray_and_monitor_budget(
                avail_for_tray_and_mon,
                show_sys_mon,
                mon_w_est,
                show_tray,
                self.tray_promoted.len(),
                tw,
                tgap,
                chev_w,
                incoming_gap_est,
            );
            bar.visible_promoted_count = budget.visible_promoted;

            bar.tray_rects.clear();
            if show_tray {
                let tray_bitmaps = if bar.surface.device_generation == 0 {
                    &mut self.tray_bitmaps
                } else {
                    &mut bar.recovered_tray_bitmaps
                };
                let inc_drag_key = incoming_drag.map(|inc| inc.key.as_str());
                let promoted_view = self.tray_promoted.iter().enumerate()
                    .take(budget.visible_promoted)
                    .filter(|(_, ic)| inc_drag_key != Some(ic.key.as_str()));
                let prom_count = promoted_view.clone().count();
                while bar.tray_x_offsets.len() < prom_count {
                    bar.tray_x_offsets.push(Spring::new(0.0, 0.16, 0.10));
                }
                let base_total_tw = if prom_count > 0 {
                    prom_count as f32 * tw + (prom_count - 1) as f32 * tgap
                } else {
                    0.0
                };

                let incoming_insert = if let Some(inc) = incoming_drag {
                    let inc_lx = (inc.screen_x - bar.ov_x) as f32 / sc;
                    let gap_extra = tw + if prom_count > 0 { tgap } else { 0.0 };
                    let est_right = rx;
                    let est_left = rx - base_total_tw - gap_extra;
                    if inc_lx >= est_left - 48.0 && inc_lx <= est_right + 36.0 {
                        let mut ins_idx = 0usize;
                        let items_x0 = est_left;
                        for ti in 0..prom_count {
                            let cx = items_x0 + ti as f32 * (tw + tgap) + tw * 0.5;
                            if inc_lx > cx {
                                ins_idx = ti + 1;
                            }
                        }
                        Some((ins_idx.min(prom_count), inc_lx, inc))
                    } else {
                        None
                    }
                } else {
                    None
                };

                let mut tray_floating_draw = None;
                let has_gap_slot = incoming_insert.is_some();
                if prom_count > 0 || has_gap_slot {
                    let gap_extra = if has_gap_slot {
                        tw + if prom_count > 0 { tgap } else { 0.0 }
                    } else {
                        0.0
                    };
                    rx -= base_total_tw + gap_extra;
                    for (slot, (ti, ic)) in promoted_view.enumerate() {
                        let ox = bar.tray_x_offsets.get(ti).map(|sp| sp.value).unwrap_or(0.0);
                        let shifted_slot = if let Some((ins_idx, _, _)) = &incoming_insert {
                            if slot >= *ins_idx { slot + 1 } else { slot }
                        } else {
                            slot
                        };
                        let base_tx = rx + shifted_slot as f32 * (tw + tgap);
                        let tr = HitRect::new(base_tx, ctrl_y, tw, ctrl_h);
                        let draw_tx = base_tx + ox;
                        let is_drag = bar.tray_drag_key.as_deref() == Some(ic.key.as_str());
                        if bar.tray_drag_active && is_drag {
                            // Single-owner invariant: when dragged inside the overflow popup, hide from taskbar;
                            // when reordering on taskbar, show a translucent drop-slot preview with the ghosted original icon
                            // plus the crisp 100% original icon following the cursor.
                            if !bar.tray_drag_in_overflow_popup {
                                if !bar.tray_drag_over_overflow {
                                    let slot_ink = ink_for(tr.x, tr.w);
                                    let slot_fill = if slot_ink.dark_backdrop {
                                        Rgba::new(255, 255, 255, 0.08)
                                    } else {
                                        Rgba::new(0, 0, 0, 0.05)
                                    };
                                    bar.surface.fast_fill_round_rect(tr.x, tr.y, tr.w, tr.h, ctrl_r, slot_fill);
                                    bar.surface.fast_stroke_round_rect(
                                        tr.x + 0.5,
                                        tr.y + 0.5,
                                        tr.w - 1.0,
                                        tr.h - 1.0,
                                        (ctrl_r - 0.5).max(0.0),
                                        1.0,
                                        slot_ink.accent.with_alpha(0.32),
                                    );
                                    let dst = D2D_RECT_F {
                                        left: tr.x + (tw - 16.0) * 0.5,
                                        top: tr.y + (tr.h - 16.0) * 0.5,
                                        right: tr.x + (tw + 16.0) * 0.5,
                                        bottom: tr.y + (tr.h + 16.0) * 0.5,
                                    };
                                    let slot_pal = pal_with_ink(slot_ink);
                                    draw_tray_icon_or_fallback_alpha(
                                        dc,
                                        engine,
                                        tray_bitmaps,
                                        ic,
                                        slot_ink.dark_backdrop,
                                        &slot_pal,
                                        dst,
                                        0.42,
                                    );
                                }
                                tray_floating_draw = Some((
                                    HitRect::new(bar.tray_drag_lx - tw * 0.5, tr.y, tw, tr.h),
                                    ic,
                                ));
                            }
                        } else {
                            let rect_idx = bar.tray_rects.len();
                            let item_ink = ink_for(draw_tx, tr.w);
                            let motion = if !is_drag {
                                self.tray_attention.motion(&ic.key, now)
                            } else {
                                Default::default()
                            };
                            if let Some(active) = resolve_control_plate_active(
                                is_drag || bar.ctx_locked_control == Some(BarControlKind::TrayItem(rect_idx)),
                                bar.hovered_control == Some(BarControlKind::TrayItem(rect_idx)) && !bar.tray_drag_active,
                            ) {
                                draw_control_plate(&bar.surface, draw_tx, ctrl_y, tr.w, ctrl_h, ctrl_r, plate_style_for(draw_tx, tr.w), active);
                            }
                            let attention = AttentionFrame::for_tray(
                                tray_effect,
                                motion,
                                item_ink.dark_backdrop,
                                anims_enabled,
                            );
                            if attention.plate_fill.a > 0.0 {
                                bar.surface.fast_fill_round_rect(draw_tx, ctrl_y, tr.w, ctrl_h, ctrl_r, attention.plate_fill);
                            }
                            if attention.plate_border.a > 0.0 {
                                bar.surface.fast_stroke_round_rect(
                                    draw_tx + 0.5,
                                    ctrl_y + 0.5,
                                    tr.w - 1.0,
                                    ctrl_h - 1.0,
                                    ctrl_r,
                                    1.0,
                                    attention.plate_border,
                                );
                            }
                            let tw_ico = 16.0 * attention.scale_x;
                            let th_ico = 16.0 * attention.scale_y;
                            let foot_anchor = (16.0 - th_ico) * 0.5 * (-lift_direction);
                            let lift = 5.5 * attention.lift * lift_direction;
                            let cx_ico = draw_tx + tw * 0.5;
                            let cy_ico = tr.y + tr.h * 0.5 + lift + foot_anchor;
                            let dst = D2D_RECT_F {
                                left: cx_ico - tw_ico * 0.5,
                                top: cy_ico - th_ico * 0.5,
                                right: cx_ico + tw_ico * 0.5,
                                bottom: cy_ico + th_ico * 0.5,
                            };
                            if let Some(r) = base_clip_rc.and_then(|brc| {
                                collect_protruding_rect(brc, dst, 2.0, bar.scale, bar.ov_w, bar.ov_h)
                            }) {
                                icon_protrusions.push(r);
                            }
                            let item_pal = pal_with_ink(item_ink);
                            draw_tray_icon_or_fallback_alpha(
                                dc,
                                engine,
                                tray_bitmaps,
                                ic,
                                item_ink.dark_backdrop,
                                &item_pal,
                                dst,
                                attention.opacity,
                            );
                        }
                        bar.tray_rects.push((tr, ti));
                    }

                    // Render ghosted original icon preview at incoming target slot + crisp original icon under cursor
                    if let Some((ins_idx, inc_lx, inc)) = incoming_insert {
                        let fallback;
                        let inc_entry = if let Some(icon) = self
                            .tray_overflow_list
                            .iter()
                            .chain(self.tray_promoted.iter())
                            .find(|e| e.key == inc.key)
                        {
                            icon
                        } else {
                            fallback = TrayIconEntry {
                                key: inc.key.clone(),
                                stable_id: inc.id.clone(),
                                owner_hwnd: 0,
                                owner_pid: 0,
                                u_id: 0,
                                callback_msg: 0,
                                hicon: inc.hicon,
                                hicon_owner: None,
                                icon_pixels: None,
                                icon_rev: 0,
                                tooltip: inc.id.clone(),
                                exe_name: inc.id.clone(),
                                exe_path: String::new(),
                                guid_str: String::new(),
                                hidden: false,
                                version: 4,
                                show_standard_tip: true,
                                attention: Default::default(),
                            };
                            &fallback
                        };
                        let gx = rx + ins_idx as f32 * (tw + tgap);
                        let gy = bar_top + 5.0;
                        let gh = (bar_h - 10.0).max(20.0);
                        let inc_ink = ink_for(gx, tw);
                        let inc_pal = pal_with_ink(inc_ink);
                        let slot_fill = if inc_ink.dark_backdrop {
                            Rgba::new(255, 255, 255, 0.08)
                        } else {
                            Rgba::new(0, 0, 0, 0.05)
                        };
                        bar.surface.fast_fill_round_rect(gx, gy, tw, gh, ctrl_r, slot_fill);
                        bar.surface.fast_stroke_round_rect(
                            gx + 0.5,
                            gy + 0.5,
                            tw - 1.0,
                            gh - 1.0,
                            (ctrl_r - 0.5).max(0.0),
                            1.0,
                            inc_pal.accent.with_alpha(0.32),
                        );
                        let g_dst = D2D_RECT_F {
                            left: gx + (tw - 16.0) * 0.5,
                            top: gy + (gh - 16.0) * 0.5,
                            right: gx + (tw + 16.0) * 0.5,
                            bottom: gy + (gh + 16.0) * 0.5,
                        };
                        draw_tray_icon_or_fallback_alpha(
                            dc,
                            engine,
                            tray_bitmaps,
                            inc_entry,
                            inc_ink.dark_backdrop,
                            &inc_pal,
                            g_dst,
                            0.42,
                        );
                        let fcx = inc_lx.clamp(rx, rx + base_total_tw + gap_extra);
                        let fcy = gy + gh * 0.5 - if expand_downward { -3.0 } else { 3.0 };
                        let isz = 18.0;
                        let dst = D2D_RECT_F {
                            left: fcx - isz * 0.5,
                            top: fcy - isz * 0.5,
                            right: fcx + isz * 0.5,
                            bottom: fcy + isz * 0.5,
                        };
                        if let Some(r) = base_clip_rc.and_then(|brc| {
                            collect_protruding_rect(brc, dst, 3.0, bar.scale, bar.ov_w, bar.ov_h)
                        }) {
                            icon_protrusions.push(r);
                        }
                        let drag_ink = ink_for(fcx - isz * 0.5, isz);
                        let drag_pal = pal_with_ink(drag_ink);
                        draw_tray_icon_or_fallback(
                            dc,
                            engine,
                            tray_bitmaps,
                            inc_entry,
                            drag_ink.dark_backdrop,
                            &drag_pal,
                            dst,
                        );
                    }
                    rx -= 4.0;
                }

                // Tray Overflow Chevron (rotates smoothly between closed and open)
                let chev_w = 24.0;
                rx -= chev_w;
                bar.tray_overflow_rect = HitRect::new(rx, ctrl_y, chev_w, ctrl_h);
                let chev_ink = ink_for(rx, chev_w);
                draw_control_plate_level(
                    &bar.surface,
                    rx,
                    ctrl_y,
                    chev_w,
                    ctrl_h,
                    ctrl_r,
                    plate_style_for(rx, chev_w),
                    bar.control_anim.plate_level(BarControlKind::TrayOverflow),
                );
                let any_over_tray_attention = !tray_overflow_open_here
                    && !self.tray_attention.is_empty()
                    && self
                        .tray_promoted
                        .iter()
                        .skip(budget.visible_promoted)
                        .chain(&self.tray_overflow_list)
                        .any(|icon| self.tray_attention.contains(&icon.key));
                let overflow_motion = if any_over_tray_attention {
                    self.tray_attention.strongest_motion(
                        self.tray_promoted
                            .iter()
                            .skip(budget.visible_promoted)
                            .chain(&self.tray_overflow_list)
                            .map(|icon| icon.key.as_str()),
                        now,
                    )
                } else {
                    Default::default()
                };
                let attention = AttentionFrame::for_tray(
                    tray_effect,
                    overflow_motion,
                    chev_ink.dark_backdrop,
                    anims_enabled,
                );
                if attention.plate_fill.a > 0.0 {
                    bar.surface.fast_fill_round_rect(rx, ctrl_y, chev_w, ctrl_h, ctrl_r, attention.plate_fill);
                }
                if attention.plate_border.a > 0.0 {
                    bar.surface.fast_stroke_round_rect(
                        rx + 0.5,
                        ctrl_y + 0.5,
                        chev_w - 1.0,
                        ctrl_h - 1.0,
                        ctrl_r,
                        1.0,
                        attention.plate_border,
                    );
                }
                let open_t = bar.control_anim.tray_chevron_open.value.clamp(0.0, 1.0);
                let angle_deg = tray_chevron_angle_deg(expand_downward, open_t);
                let chev_col = if any_over_tray_attention {
                    let a = if tray_effect == TrayNotificationEffect::Breathe {
                        attention.opacity
                    } else {
                        0.72 + 0.28 * attention.pulse
                    };
                    Rgba::new(251, 146, 60, a)
                } else {
                    Rgba::lerp(chev_ink.text_primary, chev_ink.accent, open_t)
                };
                let press_nudge = if bar.pressed_control == Some(BarControlKind::TrayOverflow) {
                    if expand_downward { 1.0 } else { -1.0 }
                } else {
                    0.0
                };
                bar.surface.fast_draw_chevron(
                    rx + chev_w * 0.5,
                    ctrl_y + ctrl_h * 0.5 + 4.5 * attention.lift * lift_direction + press_nudge,
                    9.5,
                    1.35,
                    angle_deg,
                    chev_col,
                );

                // Render dragged outer tray icon cleanly above the chevron and neighbor icons
                if let Some((ftr, f_ic)) = tray_floating_draw {
                    let lift = bar.tray_drag_lift.value.clamp(0.0, 1.3);
                    let t_scale = 1.0 + 0.14 * lift;
                    let dy_follow = (bar.tray_drag_ly - (ftr.y + ftr.h * 0.5)).clamp(-12.0, 12.0) * lift;
                    let lift_y = if expand_downward { 3.5 * lift } else { -3.5 * lift };
                    let fcx = ftr.x + ftr.w * 0.5;
                    let fcy = ftr.y + ftr.h * 0.5 + lift_y + dy_follow;
                    let isz = 16.0 * t_scale;
                    let dst = D2D_RECT_F {
                        left: fcx - isz * 0.5,
                        top: fcy - isz * 0.5,
                        right: fcx + isz * 0.5,
                        bottom: fcy + isz * 0.5,
                    };
                    if let Some(r) = base_clip_rc.and_then(|brc| {
                        collect_protruding_rect(brc, dst, 3.0, bar.scale, bar.ov_w, bar.ov_h)
                    }) {
                        icon_protrusions.push(r);
                    }
                    let f_ink = ink_for(ftr.x, ftr.w);
                    let f_pal = pal_with_ink(f_ink);
                    draw_tray_icon_or_fallback(
                        dc,
                        engine,
                        tray_bitmaps,
                        f_ic,
                        f_ink.dark_backdrop,
                        &f_pal,
                        dst,
                    );
                }

                if tray_host_idx == Some(idx) {
                    let tray_left_px = ((rx - cap_x) * sc).round().max(60.0) as i32;
                    let tray_w_px = (bar.bar_w - tray_left_px).max(60);
                    proxy_geom = Some((bar.bar_x, bar.bar_y, bar.bar_w, bar.bar_h, tray_left_px, tray_w_px));
                    proxy_bar_rc = RECT {
                        left: bar.bar_x,
                        top: bar.bar_y,
                        right: bar.bar_x + bar.bar_w,
                        bottom: bar.bar_y + bar.bar_h,
                    };
                    proxy_chevron_rc = RECT {
                        left: bar.ov_x + (bar.tray_overflow_rect.x * sc).round() as i32,
                        top: bar.ov_y + (bar.tray_overflow_rect.y * sc).round() as i32,
                        right: bar.ov_x + ((bar.tray_overflow_rect.x + bar.tray_overflow_rect.w) * sc).round() as i32,
                        bottom: bar.ov_y + ((bar.tray_overflow_rect.y + bar.tray_overflow_rect.h) * sc).round() as i32,
                    };
                }
            } else {
                bar.tray_overflow_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            if budget.show_mon {
                let mon_w = mon_w_est;
                if mon_w > 0.0 {
                    rx -= mon_w + 4.0;
                    bar.sys_monitor_rect = HitRect::new(rx, ctrl_y, mon_w, ctrl_h);
                    let hov = bar.hovered_control == Some(BarControlKind::SysMonitor);
                    let mon_active = open_flags.monitor_panel;
                    let mon_plate = plate_style_for(rx, mon_w);
                    let mon_ink = ink_for(rx, mon_w);
                    let mon_lv = bar.control_anim.plate_level(BarControlKind::SysMonitor);
                    let mon_style = if mon_lv > 0.004 {
                        let (fill, border) = if mon_lv <= 0.5 {
                            let t = mon_lv * 2.0;
                            (mon_plate.hover_fill.with_alpha(mon_plate.hover_fill.a * t), mon_plate.hover_border.with_alpha(mon_plate.hover_border.a * t))
                        } else {
                            let t = (mon_lv - 0.5) * 2.0;
                            (Rgba::lerp(mon_plate.hover_fill, mon_plate.active_fill, t), Rgba::lerp(mon_plate.hover_border, mon_plate.active_border, t))
                        };
                        Some((fill, border))
                    } else {
                        None
                    };
                    crate::taskbar::monitor::draw_monitor_strip(
                        &bar.surface.dc,
                        &engine,
                        &cfg,
                        &sys,
                        Lang::resolve(cfg.language),
                        rx,
                        ctrl_y,
                        ctrl_h,
                        mon_ink.dark_backdrop,
                        mon_active || hov || mon_lv > 0.004,
                        ctrl_r,
                        mon_style,
                    );
                    rx -= 4.0;
                } else {
                    bar.sys_monitor_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                }
            } else {
                bar.sys_monitor_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            if let Some((_, _, bar_w, _, tray_left, tray_w)) = &mut proxy_geom {
                if bar.sys_monitor_rect.w > 0.0 {
                    // The proxy's notification area also reserves Batten's own monitor.
                    *tray_left = ((rx - cap_x) * sc).round().max(60.0) as i32;
                    *tray_w = (*bar_w - *tray_left).max(60);
                }
            }

            if is_proxy_host && proxy_geom.is_none() {
                let tray_left_px = ((rx - cap_x) * sc).round().max(60.0) as i32;
                let tray_w_px = (bar.bar_w - tray_left_px).max(60);
                proxy_geom = Some((bar.bar_x, bar.bar_y, bar.bar_w, bar.bar_h, tray_left_px, tray_w_px));
                proxy_bar_rc = RECT {
                    left: bar.bar_x,
                    top: bar.bar_y,
                    right: bar.bar_x + bar.bar_w,
                    bottom: bar.bar_y + bar.bar_h,
                };
            }

            // Reserve space for third-party taskbar plugins left of tray (exclusively on proxy host)
            let plugin_w_log = if is_proxy_host && self.plugin_width_px > 0 {
                let slot_right_px = bar.ov_x + ((rx - 6.0) * sc) as i32;
                let plugin_key = (slot_right_px, bar.bar_y, bar.bar_h, self.plugin_width_px);
                if self.last_plugin_slot != Some(plugin_key) {
                    self.plugins.layout_in_slot(slot_right_px, bar.bar_y, bar.bar_h, bar.overlay_hwnd);
                    self.last_plugin_slot = Some(plugin_key);
                    plugin_layout_changed = true;
                }
                self.plugin_width_px as f32 / sc + 10.0
            } else {
                0.0
            };
            if is_dock {
                let sep_x = rx - plugin_w_log - 5.0;
                let sep_h = (bar_h * 0.46).max(14.0);
                let sep_y = bar_top + (bar_h - sep_h) * 0.5;
                let sep_ink = ink_for(sep_x - 2.0, 5.0);
                let sep_col = if sep_ink.dark_backdrop {
                    Rgba::new(255, 255, 255, 0.26)
                } else {
                    Rgba::new(0, 0, 0, 0.14)
                };
                bar.surface
                    .fast_fill_rect(sep_x, sep_y, 1.0, sep_h, sep_col);
                right_reserve_for_apps = (sep_x - 8.0).max(cap_x + 90.0);
            } else {
                right_reserve_for_apps = (rx - plugin_w_log - 10.0).max(80.0);
            }
            bar.right_reserve_x = right_reserve_for_apps;
        }

        let layout = self.compute_bar_layout(&self.bars[idx], right_reserve_for_apps);
        let any_flyout_open = self.any_flyout_blocks_thumbnails();
        let tray_overflow_open = self.tray_overflow.as_ref().map(|p| p.visible).unwrap_or(false);

        let bar = &mut self.bars[idx];
        let log_w = bar.ov_w as f32 / bar.scale;
        let log_h = bar.ov_h as f32 / bar.scale;
        let bar_h = bar.bar_h as f32 / bar.scale;
        let cap_x = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
        let bar_top = (bar.bar_y - bar.ov_y) as f32 / bar.scale;

        bar.visible_app_count = layout.visible_count;
        bar.eff_icon_size = layout.eff_icon_size;
        bar.eff_icon_gap = layout.eff_icon_gap;

        // Dock App Slots for visible entries only (overflowed apps move cleanly to `···`)
        let min_left_pad = if is_dock {
            compute_dock_side_padding(cfg.dock_padding, cfg.dock_corner_radius, bar_h)
        } else {
            6.0
        };
        let min_apps_x = if layout.align_f > 0.0 {
            cap_x + min_left_pad + lead_w
        } else {
            layout.apps_origin_x
        };
        let max_apps_right = if layout.has_overflow {
            (bar.right_reserve_x - 40.0)
                .max(layout.overflow_btn_x - 6.0)
                .max(min_apps_x)
        } else {
            bar.right_reserve_x.max(min_apps_x)
        };
        let vis_scales = &bar.anim.scales[..layout.visible_count.min(bar.anim.scales.len())];
        let vis_bounces = &bar.anim.bounces[..layout.visible_count.min(bar.anim.bounces.len())];
        bar.slots = compute_dock_slots_bounded(
            vis_scales,
            vis_bounces,
            layout.eff_icon_size,
            layout.eff_icon_gap,
            layout.anchor_x,
            bar_top,
            bar_h,
            layout.align_f,
            expand_downward,
            min_apps_x,
            max_apps_right,
        );
        let eff_overflow_btn_x = if layout.has_overflow {
            let last_right = bar
                .slots
                .last()
                .map(|s| s.center_x + s.size * 0.5)
                .unwrap_or(layout.apps_origin_x);
            let max_ob_x = (bar.right_reserve_x - 34.0).max(layout.overflow_btn_x);
            (last_right + 6.0).clamp(layout.overflow_btn_x, max_ob_x)
        } else {
            layout.overflow_btn_x
        };
        if layout.has_overflow {
            bar.app_overflow_rect = HitRect::new(eff_overflow_btn_x, ctrl_y, 34.0, ctrl_h);
        }
        let first_slot_left = bar
            .slots
            .first()
            .map(|s| s.center_x - s.size * 0.5)
            .unwrap_or(layout.apps_origin_x);
        let eff_group_left = if !bar.slots.is_empty() && layout.align_f > 0.0 {
            (first_slot_left - lead_w).max(cap_x + min_left_pad)
        } else {
            layout.group_left
        };
        if !bar.drag_active && !bar.tray_drag_active && bar.ctx_locked_cursor_x.is_none() {
            if let Some((lx, ly)) = bar.cursor_local {
                let blocked_by_ctrl = lx < first_slot_left
                    || lx > max_apps_right
                    || (layout.has_overflow && lx >= eff_overflow_btn_x)
                    || bar.control_at(lx, ly).is_some_and(|c| {
                        !matches!(
                            c,
                            BarControlKind::Start
                                | BarControlKind::Search
                                | BarControlKind::TaskView
                        )
                    });
                let live_slot = if blocked_by_ctrl {
                    None
                } else {
                    bar.slots.iter().position(|slot| {
                        lx >= slot.hit_rect.left as f32
                            && lx <= slot.hit_rect.right as f32
                            && ly >= slot.hit_rect.top as f32
                            && ly <= slot.hit_rect.bottom as f32
                    })
                };
                if live_slot != bar.hovered_slot {
                    bar.hovered_slot = live_slot;
                }
            }
        }
        if cfg.animations_enabled && cfg.hover_bounce_enabled {
            let max_bounce_pad = cfg.hover_bounce_height.max(0.0).ceil() as i32;
            if max_bounce_pad > 0 {
                if let Some(hi) = bar.hovered_slot {
                    if let Some(slot) = bar.slots.get_mut(hi) {
                        if expand_downward {
                            slot.hit_rect.bottom += max_bounce_pad;
                        } else {
                            slot.hit_rect.top -= max_bounce_pad;
                        }
                    }
                }
            }
        }
        let apps_base_w = if layout.visible_count == 0 {
            0.0
        } else {
            layout.visible_count as f32 * layout.eff_icon_size
                + (layout.visible_count - 1) as f32 * layout.eff_icon_gap
        };

        if let Some((_, _, _, _, tl_px, _)) = proxy_geom {
            proxy_apps_px = Some(compute_resting_proxy_apps_px(
                layout.group_left,
                layout.apps_origin_x,
                apps_base_w,
                lead_w,
                layout.has_overflow,
                layout.overflow_btn_x,
                cap_x,
                bar.scale,
                tl_px,
                self.plugin_width_px,
            ));
        }

        // Start Button
        let start_w = START_BUTTON_WIDTH;
        bar.start_rect = HitRect::new(eff_group_left, ctrl_y, start_w, ctrl_h);
        let start_ink = ink_for(bar.start_rect.x, start_w);
        draw_control_plate_level(
            &bar.surface,
            bar.start_rect.x,
            ctrl_y,
            start_w,
            ctrl_h,
            ctrl_r,
            plate_style_for(bar.start_rect.x, start_w),
            bar.control_anim.plate_level(BarControlKind::Start),
        );
        let start_hover_t = bar.control_anim.start_hover.value.clamp(0.0, 1.0);
        let start_press_t = bar.control_anim.start_press.value.clamp(0.0, 1.0);
        draw_win11_start_emblem_animated(
            &bar.surface.dc,
            bar.start_rect.x + start_w * 0.5,
            bar_top + bar_h * 0.5,
            (bar_h * 0.47).clamp(18.0, 26.0),
            start_ink.dark_backdrop,
            1.0 + 0.045 * start_hover_t - 0.14 * start_press_t,
            start_hover_t,
        );

        // Search Button (per-monitor component scope)
        let mut next_control_x = eff_group_left + start_w + LEADING_BUTTON_GAP;
        if show_search {
            let search_x = next_control_x;
            let search_w = SEARCH_BUTTON_WIDTH;
            bar.search_rect = HitRect::new(search_x, ctrl_y, search_w, ctrl_h);
            let search_ink = ink_for(search_x, search_w);
            let search_plate_lv = bar.control_anim.plate_level(BarControlKind::Search);
            draw_control_plate_level(
                &bar.surface,
                search_x,
                ctrl_y,
                search_w,
                ctrl_h,
                ctrl_r,
                plate_style_for(search_x, search_w),
                search_plate_lv,
            );
            let search_open_t = ((search_plate_lv - 0.5) * 2.0).clamp(0.0, 1.0);
            draw_win11_search_icon_animated(
                &bar.surface.dc,
                search_x + search_w * 0.5,
                bar_top + bar_h * 0.5,
                (bar_h * 0.40).clamp(16.0, 22.0),
                Rgba::lerp(search_ink.text_primary, search_ink.accent, search_open_t),
                bar.control_anim.search_hover.value.clamp(0.0, 1.0),
                bar.control_anim.search_press.value.clamp(0.0, 1.0),
            );
            next_control_x += search_w + LEADING_BUTTON_GAP;
        } else {
            bar.search_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
        }

        if show_task_view {
            let r = HitRect::new(next_control_x, ctrl_y, TASK_VIEW_BUTTON_WIDTH, ctrl_h);
            bar.task_view_rect = r;
            let tv_ink = ink_for(r.x, r.w);
            draw_control_plate_level(
                &bar.surface,
                r.x,
                r.y,
                r.w,
                r.h,
                ctrl_r,
                plate_style_for(r.x, r.w),
                bar.control_anim.plate_level(BarControlKind::TaskView),
            );
            let tv_spread = bar.control_anim.task_view_spread.value.clamp(0.0, 1.0);
            let tv_press = bar.control_anim.task_view_press.value.clamp(0.0, 1.0);
            draw_win11_task_view_icon_animated(
                &bar.surface.dc,
                r.x + r.w * 0.5,
                r.y + r.h * 0.5,
                (bar_h * 0.46).clamp(18.0, 25.0),
                tv_ink.dark_backdrop,
                tv_spread,
                1.0 + 0.04 * tv_spread - 0.10 * tv_press,
            );
        } else {
            bar.task_view_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
        }

        // Strict horizontal clip so Dock icons NEVER overlap `···` or right-side status icons on narrow displays
        let dc = &bar.surface.dc;
        let generation = bar.surface.device_generation;
        let icons = app_icon_cache_for_bar(
            generation,
            &mut self.icons,
            &mut bar.recovered_icons,
            main_hwnd,
        );
        let app_clip_right = if layout.has_overflow {
            eff_overflow_btn_x - 2.0
        } else {
            right_reserve_for_apps
        };
        let apps_lane_right = app_clip_right.max(cap_x + 10.0);
        bar.apps_lane_clip_px = Some((
            (cap_x * bar.scale).floor() as i32,
            (apps_lane_right * bar.scale).ceil() as i32,
        ));
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: cap_x,
                    top: 0.0,
                    right: apps_lane_right,
                    bottom: log_h,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        // Dock App Icons (visible slice only, with stacked multi-window plates & press feedback)
        let dragged_idx = if bar.drag_active {
            bar.drag_from.filter(|&d| d < layout.visible_count)
        } else {
            None
        };
        let mut deferred_app_tooltip: Option<(String, f32, f32)> = None;
        for (i, entry) in bar.entries.iter().take(layout.visible_count).enumerate() {
            let Some(slot) = bar.slots.get(i) else {
                continue;
            };
            let cx = slot.center_x + bar.anim.offset_x(i);
            if dragged_idx == Some(i) {
                let plate_w = (layout.eff_icon_size + 10.0).max(28.0);
                let plate_h = (bar_h - 8.0).max(24.0);
                let px = slot.center_x - plate_w * 0.5;
                let py = slot.center_y - plate_h * 0.5;
                let slot_ink = ink_for(px, plate_w);
                let slot_fill = if slot_ink.dark_backdrop {
                    Rgba::new(255, 255, 255, 0.07)
                } else {
                    Rgba::new(0, 0, 0, 0.045)
                };
                bar.surface.fast_fill_round_rect(px, py, plate_w, plate_h, 7.0, slot_fill);
                bar.surface.fast_stroke_round_rect(
                    px + 0.5,
                    py + 0.5,
                    plate_w - 1.0,
                    plate_h - 1.0,
                    7.0,
                    1.0,
                    slot_ink.accent.with_alpha(0.32),
                );
                let g_sz = slot.size;
                if let Some(bmp) = icons.get_or_enqueue_for_generation(
                    generation,
                    &entry.key,
                    &entry.icon_source,
                    entry.icon_hwnd,
                ) {
                    let dst = D2D_RECT_F {
                        left: slot.center_x - g_sz * 0.5,
                        top: slot.center_y - g_sz * 0.5,
                        right: slot.center_x + g_sz * 0.5,
                        bottom: slot.center_y + g_sz * 0.5,
                    };
                    draw_bitmap_alpha(dc, &bmp, dst, 0.42);
                } else {
                    bar.surface.fast_fill_round_rect(
                        slot.center_x - g_sz * 0.45,
                        slot.center_y - g_sz * 0.45,
                        g_sz * 0.9,
                        g_sz * 0.9,
                        6.0,
                        pal.card_active.with_alpha(0.42),
                    );
                }
                if entry.is_running() {
                    let multi_win = entry.windows.len() > 1;
                    let base_col = if entry.any_flashing {
                        Rgba::new(251, 146, 60, 1.0)
                    } else if entry.any_active {
                        slot_ink.accent
                    } else {
                        slot_ink.text_secondary.with_alpha(if multi_win { 0.72 } else { 0.68 })
                    };
                    let pill_col = base_col.with_alpha(base_col.a * 0.42);
                    let rest_pill_y = if expand_downward { bar_top + 2.5 } else { bar_top + bar_h - 5.0 };
                    if !entry.any_active && multi_win {
                        bar.surface
                            .fast_fill_round_rect(slot.center_x - 6.0, rest_pill_y, 7.0, 3.0, 1.5, pill_col);
                        bar.surface
                            .fast_fill_round_rect(slot.center_x + 3.0, rest_pill_y, 3.0, 3.0, 1.5, pill_col);
                    } else {
                        let pill_w = if entry.any_active {
                            if multi_win { 18.0 } else { 16.0 }
                        } else {
                            6.0
                        };
                        bar.surface.fast_fill_round_rect(
                            slot.center_x - pill_w * 0.5,
                            rest_pill_y,
                            pill_w,
                            3.0,
                            1.5,
                            pill_col,
                        );
                    }
                }
                continue;
            }
            let is_hov = bar.hovered_slot == Some(i) && !bar.drag_active;
            let multi_win = entry.windows.len() > 1;
            let (hb_lift, hb_scale) = bar.anim.hover_bounce_transform(i, self.cfg.hover_bounce_height);
            let motion = if !bar.drag_active {
                self.app_attention.motion(&entry.key, now)
            } else {
                Default::default()
            };
            let press_mul = if bar.pressed_slot == Some(i) && !bar.drag_active { 0.90 } else { 1.0 };
            let draw_sz = slot.size * press_mul * (1.0 + hb_scale);
            let plate_cy = slot.center_y;
            let rest_sz = layout.eff_icon_size.max(16.0);
            let rest_cy = bar_top + bar_h * 0.5;
            let zoom_ratio = (draw_sz / rest_sz).clamp(0.85, 2.2);
            let lift_dy = plate_cy - rest_cy;
            let prev_gap = i
                .checked_sub(1)
                .and_then(|pi| bar.slots.get(pi))
                .map(|p| (slot.center_x - slot.size * 0.5) - (p.center_x + p.size * 0.5));
            let next_gap = bar
                .slots
                .get(i + 1)
                .map(|n| (n.center_x - n.size * 0.5) - (slot.center_x + slot.size * 0.5));
            let neighbor_gap = match (prev_gap, next_gap) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => layout.eff_icon_gap,
            }
            .max(0.0);
            let (plate_x, plate_y, plate_w, plate_h, plate_r) = compute_app_slot_plate_rect(
                cx,
                plate_cy,
                draw_sz,
                rest_sz,
                bar_top,
                bar_h,
                expand_downward,
                entry.is_running(),
                neighbor_gap,
            );
            let slot_plate = plate_style_for(plate_x, plate_w);
            let slot_ink = ink_for(plate_x, plate_w);
            let dock_plate_r = compute_dock_plate_radius(
                eff_bar_style,
                cfg.dock_corner_radius,
                bar_h,
                4.0,
                plate_h,
                7.0,
            );
            let slot_plate_r = if is_dock { dock_plate_r } else { plate_r };
            let bar_mag_enabled = cfg.effective_magnification_enabled(is_primary);
            let alert_active = !entry.any_active && (entry.any_flashing || self.app_attention.contains(&entry.key));
            let attention = AttentionFrame::for_taskbar(
                icon_effect,
                alert_style,
                motion,
                alert_active,
                slot_ink.dark_backdrop,
                anims_enabled,
            );
            let draw_w = draw_sz * attention.scale_x;
            let draw_h = draw_sz * attention.scale_y;
            let foot_anchor_dy = (draw_sz - draw_h) * 0.5 * (-lift_direction);
            let bounce_dy = (hb_lift + 9.0 * attention.lift) * lift_direction;
            let icon_cy = plate_cy + bounce_dy + foot_anchor_dy;
            if let Some((plate_style, active)) = resolve_app_slot_plate_style(
                slot_plate,
                is_dock,
                entry.any_active,
                is_hov,
                zoom_ratio,
                bar_mag_enabled,
            ) {
                draw_control_plate(
                    &bar.surface,
                    plate_x,
                    plate_y,
                    plate_w,
                    plate_h,
                    slot_plate_r,
                    plate_style,
                    active,
                );
            }

            if let Some(glow) = attention.glow_color {
                draw_taskbar_attention_glow_horizontal(
                    dc,
                    plate_x,
                    plate_y,
                    plate_w,
                    plate_h,
                    slot_plate_r,
                    expand_downward,
                    glow,
                );
            }
            if attention.plate_fill.a > 0.0 {
                bar.surface.fast_fill_round_rect(plate_x, plate_y, plate_w, plate_h, slot_plate_r, attention.plate_fill);
            }
            if attention.plate_border.a > 0.0 {
                bar.surface.fast_stroke_round_rect(
                    plate_x + 0.5,
                    plate_y + 0.5,
                    plate_w - 1.0,
                    plate_h - 1.0,
                    slot_plate_r,
                    1.0,
                    attention.plate_border,
                );
            }
            let clip_l = cap_x;
            let clip_r = app_clip_right.max(cap_x + 10.0);
            if let Some(brc) = base_clip_rc {
                let mut elem_l = plate_x
                    .min(cx - draw_w * 0.5)
                    .max(clip_l);
                let mut elem_r = (plate_x + plate_w)
                    .max(cx + draw_w * 0.5)
                    .min(clip_r);
                let mut elem_t = plate_y.min(icon_cy - draw_h * 0.5);
                let mut elem_b = (plate_y + plate_h).max(icon_cy + draw_h * 0.5);
                if attention.badge_color.is_some() {
                    elem_r = (elem_r + 3.0).min(clip_r);
                    elem_t -= 3.0;
                }
                let slot_protrudes = if expand_downward {
                    (slot.hit_rect.bottom as f32) > bar_top + bar_h + 0.5
                } else {
                    (slot.hit_rect.top as f32) < bar_top - 0.5
                };
                if slot_protrudes {
                    elem_l = elem_l.min(slot.hit_rect.left as f32).max(clip_l);
                    elem_r = elem_r.max(slot.hit_rect.right as f32).min(clip_r);
                    elem_t = elem_t.min(slot.hit_rect.top as f32);
                    elem_b = elem_b.max(slot.hit_rect.bottom as f32);
                }
                if elem_r > elem_l {
                    let union_log = D2D_RECT_F {
                        left: elem_l,
                        top: elem_t,
                        right: elem_r,
                        bottom: elem_b,
                    };
                    if let Some(r) = collect_protruding_rect(brc, union_log, 2.0, bar.scale, bar.ov_w, bar.ov_h) {
                        icon_protrusions.push(r);
                    }
                }
            }
            let (badge_right, badge_top) = if let Some(bmp) = icons.get_or_enqueue_for_generation(
                generation,
                &entry.key,
                &entry.icon_source,
                entry.icon_hwnd,
            ) {
                if is_dock {
                    // Subtle grounded elevation shadow behind each Dock icon so icons read crisply on transparent glass
                    let sh_pad = (draw_sz * 0.08).clamp(1.2, 3.0);
                    let sh_dy = (draw_sz * 0.045).clamp(0.8, 1.8);
                    let sh_r = (draw_sz * 0.24).clamp(4.0, 9.0);
                    bar.surface.fast_fill_round_rect(
                        cx - draw_w * 0.5 + sh_pad * 0.3,
                        icon_cy - draw_h * 0.5 + sh_dy + sh_pad * 0.3,
                        draw_w - sh_pad * 0.6,
                        draw_h - sh_pad * 0.6,
                        sh_r,
                        Rgba::new(0, 0, 0, if dark_mode { 0.24 } else { 0.15 }),
                    );
                }
                let scale = bar.scale.max(1.0);
                let at_rest = !bar.drag_active
                    && ((draw_sz - rest_sz) * scale).abs() < 0.25
                    && (lift_dy * scale).abs() < 0.25
                    && ((cx - slot.center_x) * scale).abs() < 0.25
                    && attention.lift < 1e-3
                    && (attention.scale_x - 1.0).abs() < 1e-3
                    && (attention.scale_y - 1.0).abs() < 1e-3
                    && hb_lift.abs() < 1e-3;
                let dst = app_icon_draw_rect_ex(cx, icon_cy, draw_w, draw_h, scale, at_rest);
                draw_bitmap_alpha(dc, &bmp, dst, attention.opacity);
                (dst.right, dst.top)
            } else {
                bar.surface.fast_fill_round_rect(
                    cx - draw_w * 0.45,
                    icon_cy - draw_h * 0.45,
                    draw_w * 0.9,
                    draw_h * 0.9,
                    6.0,
                    pal.card_active.with_alpha(pal.card_active.a * attention.opacity),
                );
                (cx + draw_w * 0.45, icon_cy - draw_h * 0.45)
            };
            if let Some(badge_col) = attention.badge_color {
                draw_taskbar_attention_badge(
                    dc,
                    badge_right,
                    badge_top,
                    draw_sz,
                    badge_col,
                    slot_ink.dark_backdrop,
                    attention.pulse,
                );
            }

            if entry.is_running() {
                let alert_pill = (!entry.any_active).then_some(attention.pill_color).flatten();
                if is_dock {
                    // Atrium-style minimal circular / compact pill running indicator cleanly inset inside the plate
                    let dot_y = if expand_downward { bar_top + 3.8 } else { bar_top + bar_h - 6.8 } + lift_dy * 0.25;
                    let dot_h = 3.0;
                    let dot_col = if let Some(col) = alert_pill {
                        col
                    } else if entry.any_active {
                        slot_ink.accent
                    } else if slot_ink.dark_backdrop {
                        Rgba::new(255, 255, 255, 0.64)
                    } else {
                        Rgba::new(0, 0, 0, 0.46)
                    };
                    if !entry.any_active && multi_win && alert_pill.is_none() {
                        let ds = 3.0;
                        let gap = 2.4;
                        bar.surface.fast_fill_round_rect(cx - ds - gap * 0.5, dot_y, ds, ds, ds * 0.5, dot_col);
                        bar.surface.fast_fill_round_rect(cx + gap * 0.5, dot_y, ds, ds, ds * 0.5, dot_col);
                    } else {
                        let dot_w = if entry.any_active || alert_pill.is_some() {
                            if multi_win { 10.5 } else { 7.0 }
                        } else {
                            dot_h
                        } * zoom_ratio.clamp(0.95, 1.35);
                        bar.surface
                            .fast_fill_round_rect(cx - dot_w * 0.5, dot_y, dot_w, dot_h, dot_h * 0.5, dot_col);
                    }
                } else {
                    let pill_col = if let Some(col) = alert_pill {
                        col
                    } else if entry.any_active {
                        slot_ink.accent
                    } else {
                        slot_ink.text_secondary.with_alpha(if multi_win { 0.72 } else { 0.68 })
                    };
                    let rest_pill_y = if expand_downward { bar_top + 4.5 } else { bar_top + bar_h - 7.0 };
                    let pill_y = rest_pill_y + lift_dy * 0.35;
                    if !entry.any_active && multi_win && alert_pill.is_none() {
                        bar.surface
                            .fast_fill_round_rect(cx - 6.0 * zoom_ratio, pill_y, 7.0 * zoom_ratio, 2.5, 1.25, pill_col);
                        bar.surface
                            .fast_fill_round_rect(cx + 3.0 * zoom_ratio, pill_y, 3.0 * zoom_ratio, 2.5, 1.25, pill_col);
                    } else {
                        let pill_w = if entry.any_active || alert_pill.is_some() {
                            if multi_win { 18.0 } else { 16.0 }
                        } else {
                            6.0
                        } * zoom_ratio;
                        bar.surface
                            .fast_fill_round_rect(cx - pill_w * 0.5, pill_y, pill_w, 2.5, 1.25, pill_col);
                    }
                }
            }

            if is_hov && (entry.windows.is_empty() || !cfg.show_thumbnails) {
                let anchor_y = if expand_downward {
                    slot.center_y + slot.size * 0.5
                } else {
                    slot.center_y - slot.size * 0.5
                };
                let tip_lbl = entry
                    .windows
                    .iter()
                    .find(|w| w.is_active)
                    .or_else(|| entry.windows.first())
                    .map(|w| w.title.as_str())
                    .filter(|t| !t.is_empty())
                    .unwrap_or(entry.label.as_str());
                deferred_app_tooltip = Some((tip_lbl.to_string(), cx, anchor_y));
            }
        }

        unsafe {
            dc.PopAxisAlignedClip();
        }

        // Native Win11 `···` Taskbar Overflow Button when narrow bar has extra icons
        if layout.has_overflow {
            let over_slice = &bar.entries[layout.visible_count..];
            let any_over_active = over_slice.iter().any(|e| e.any_active);
            let any_over_flashing = over_slice.iter().any(|e| e.any_flashing);
            let ob_w = 34.0f32;
            let ob_x = eff_overflow_btn_x;
            bar.app_overflow_rect = HitRect::new(ob_x, ctrl_y, ob_w, ctrl_h);
            let ov_ink = ink_for(ob_x, ob_w);
            let app_ov_lv = bar.control_anim.plate_level(BarControlKind::AppOverflow);
            let eff_app_ov_lv = if any_over_active { 1.0f32.max(app_ov_lv) } else { app_ov_lv };
            draw_control_plate_level(&bar.surface, ob_x, ctrl_y, ob_w, ctrl_h, ctrl_r, plate_style_for(ob_x, ob_w), eff_app_ov_lv);
            let overflow_motion = if !app_overflow_open_here && !self.app_attention.is_empty() {
                self.app_attention
                    .strongest_motion(over_slice.iter().map(|entry| entry.key.as_str()), now)
            } else {
                Default::default()
            };
            let over_alert = !app_overflow_open_here
                && !any_over_active
                && (any_over_flashing || over_slice.iter().any(|entry| self.app_attention.contains(&entry.key)));
            let attention = AttentionFrame::for_taskbar(
                icon_effect,
                alert_style,
                overflow_motion,
                over_alert,
                ov_ink.dark_backdrop,
                anims_enabled,
            );
            if let Some(glow) = attention.glow_color {
                draw_taskbar_attention_glow_horizontal(
                    dc,
                    ob_x,
                    ctrl_y,
                    ob_w,
                    ctrl_h,
                    ctrl_r,
                    expand_downward,
                    glow,
                );
            }
            if attention.plate_fill.a > 0.0 {
                bar.surface.fast_fill_round_rect(ob_x, ctrl_y, ob_w, ctrl_h, ctrl_r, attention.plate_fill);
            }
            if attention.plate_border.a > 0.0 {
                bar.surface.fast_stroke_round_rect(
                    ob_x + 0.5,
                    ctrl_y + 0.5,
                    ob_w - 1.0,
                    ctrl_h - 1.0,
                    ctrl_r,
                    1.0,
                    attention.plate_border,
                );
            }
            bar.surface.fast_draw_text(
                "\u{E712}",
                &engine.fonts.icon_md,
                ob_x,
                ctrl_y + 4.5 * attention.lift * lift_direction,
                ob_w,
                ctrl_h,
                if app_overflow_open_here || any_over_active { ov_ink.accent } else { ov_ink.text_primary },
            );
            if let Some(badge_col) = attention.badge_color {
                draw_taskbar_attention_badge(
                    dc,
                    ob_x + ob_w - 5.0,
                    ctrl_y + 4.0,
                    22.0,
                    badge_col,
                    ov_ink.dark_backdrop,
                    attention.pulse,
                );
            }
            if let Some(alert_col) = (!any_over_active).then_some(attention.pill_color).flatten() {
                let pill_y = if expand_downward { ctrl_y + 1.5 } else { ctrl_y + ctrl_h - 4.0 };
                bar.surface.fast_fill_round_rect(ob_x + (ob_w - 12.0) * 0.5, pill_y, 12.0, 2.5, 1.25, alert_col);
            } else if any_over_active {
                let pill_y = if expand_downward { ctrl_y + 1.5 } else { ctrl_y + ctrl_h - 4.0 };
                bar.surface.fast_fill_round_rect(ob_x + (ob_w - 12.0) * 0.5, pill_y, 12.0, 2.5, 1.25, ov_ink.accent);
            }
        } else {
            bar.app_overflow_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
        }

        // Floating dragged app icon rendered last on top of all icons (original icon directly, no placeholder frame)
        if let Some(di) = dragged_idx {
            if let (Some(entry), Some(slot)) = (bar.entries.get(di), bar.slots.get(di)) {
                let lift = bar.drag_lift.value.clamp(0.0, 1.3);
                let fsize = bar.eff_icon_size * (1.0 + 0.12 * lift);
                let lift_y = if expand_downward { 4.0 * lift } else { -4.0 * lift };
                let fcx = bar.drag_visual_x.value;
                let fcy = slot.center_y + lift_y;
                if let Some(bmp) = icons.get_or_enqueue_for_generation(
                    generation,
                    &entry.key,
                    &entry.icon_source,
                    entry.icon_hwnd,
                ) {
                    let dst = D2D_RECT_F {
                        left: fcx - fsize * 0.5,
                        top: fcy - fsize * 0.5,
                        right: fcx + fsize * 0.5,
                        bottom: fcy + fsize * 0.5,
                    };
                    if let Some(r) = base_clip_rc.and_then(|brc| {
                        collect_protruding_rect(brc, dst, 3.0, bar.scale, bar.ov_w, bar.ov_h)
                    }) {
                        icon_protrusions.push(r);
                    }
                    draw_bitmap(dc, &bmp, dst);
                } else {
                    bar.surface.fast_fill_round_rect(
                        fcx - fsize * 0.45,
                        fcy - fsize * 0.45,
                        fsize * 0.9,
                        fsize * 0.9,
                        6.0,
                        pal.accent,
                    );
                }
                if entry.is_running() {
                    let multi_win = entry.windows.len() > 1;
                    let zoom_ratio = (1.0 + 0.12 * lift).clamp(0.85, 2.2);
                    let drag_ink = ink_for(fcx - fsize * 0.5, fsize);
                    let pill_col = if entry.any_flashing {
                        Rgba::new(251, 146, 60, 1.0)
                    } else if entry.any_active {
                        drag_ink.accent
                    } else {
                        drag_ink.text_secondary.with_alpha(if multi_win { 0.72 } else { 0.68 })
                    };
                    let rest_pill_y = if expand_downward { bar_top + 2.5 } else { bar_top + bar_h - 5.0 };
                    let pill_y = rest_pill_y + lift_y * 0.35;
                    if !entry.any_active && multi_win {
                        bar.surface
                            .fast_fill_round_rect(fcx - 6.0 * zoom_ratio, pill_y, 7.0 * zoom_ratio, 3.0, 1.5, pill_col);
                        bar.surface
                            .fast_fill_round_rect(fcx + 3.0 * zoom_ratio, pill_y, 3.0 * zoom_ratio, 3.0, 1.5, pill_col);
                    } else {
                        let pill_w = if entry.any_active {
                            if multi_win { 18.0 } else { 16.0 }
                        } else {
                            6.0
                        } * zoom_ratio;
                        bar.surface
                            .fast_fill_round_rect(fcx - pill_w * 0.5, pill_y, pill_w, 3.0, 1.5, pill_col);
                    }
                }
            }
        }

        // Tooltips draw above the entire app lane, including the floating drag icon.
        let vol_osd_active = self.vol_osd_until.map(|u| Instant::now() < u).unwrap_or(false);
        let tooltip_y = |anchor_y: f32| {
            // A compact surface may have no space outside the bar for the 26-DIP bubble.
            if expand_downward { anchor_y.min((log_h - 32.0).max(0.0)) } else { anchor_y.max(32.0) }
        };
        if let Some((label, cx, y)) = deferred_app_tooltip.filter(|_| {
            !bar.tray_drag_over_overflow && !vol_osd_active && !bar.drag_active
                && !bar.tray_drag_active && !any_flyout_open
        }) {
            let tip_rc = bar.surface.fast_draw_tooltip(engine, &label, cx, tooltip_y(y), !expand_downward, 4.0, log_w - 4.0, &pal);
            if let Some(r) = base_clip_rc.and_then(|brc| {
                collect_protruding_rect(brc, tip_rc, 2.0, bar.scale, bar.ov_w, bar.ov_h)
            }) {
                tooltip_protrusions.push(r);
            }
        }
        if bar.tray_drag_over_overflow {
            let ay = if expand_downward { bar_top + bar_h } else { bar_top };
            let tip_rc = bar.surface.fast_draw_tooltip(
                engine,
                s.tray_drag_demote_hint,
                bar.tray_overflow_rect.x + bar.tray_overflow_rect.w * 0.5,
                tooltip_y(ay),
                !expand_downward,
                4.0,
                log_w - 4.0,
                &pal,
            );
            if let Some(r) = base_clip_rc.and_then(|brc| {
                collect_protruding_rect(brc, tip_rc, 2.0, bar.scale, bar.ov_w, bar.ov_h)
            }) {
                tooltip_protrusions.push(r);
            }
        } else if vol_osd_active && bar.qs_capsule_rect.w > 0.0 {
            let ay = if expand_downward { bar_top + bar_h } else { bar_top };
            let vol_pct = (sys.master_volume * 100.0).round() as i32;
            let osd_txt = if sys.master_muted {
                if lang == Lang::ZhCn { "音量 · 已静音".to_string() } else { "Volume · Muted".to_string() }
            } else if lang == Lang::ZhCn {
                format!("音量 · {vol_pct}%")
            } else {
                format!("Volume · {vol_pct}%")
            };
            let tip_rc = bar.surface.fast_draw_tooltip(
                engine,
                &osd_txt,
                bar.qs_capsule_rect.x + bar.qs_capsule_rect.w * 0.5,
                tooltip_y(ay),
                !expand_downward,
                4.0,
                log_w - 4.0,
                &pal,
            );
            if let Some(r) = base_clip_rc.and_then(|brc| {
                collect_protruding_rect(brc, tip_rc, 2.0, bar.scale, bar.ov_w, bar.ov_h)
            }) {
                tooltip_protrusions.push(r);
            }
        } else if should_draw_bar_control_tooltip(
            bar.drag_active,
            bar.tray_drag_active,
            any_flyout_open,
            tray_overflow_open,
            bar.hovered_control,
        ) {
            let ctrl_tip: Option<(HitRect, String)> = match bar.hovered_control {
                Some(BarControlKind::Start) => Some((bar.start_rect, s.start_tooltip.to_string())),
                Some(BarControlKind::Search) => Some((bar.search_rect, s.search_tooltip.to_string())),
                Some(BarControlKind::TaskView) => Some((bar.task_view_rect, s.task_view_tooltip.to_string())),
                Some(BarControlKind::AppOverflow) => {
                    let over_cnt = bar.entries.len().saturating_sub(bar.visible_app_count);
                    Some((bar.app_overflow_rect, format!("{} ({over_cnt})", s.app_overflow_tooltip)))
                }
                Some(BarControlKind::TrayOverflow) => {
                    if tray_overflow_open {
                        None
                    } else {
                        Some((bar.tray_overflow_rect, s.tray_expand.to_string()))
                    }
                }
                Some(BarControlKind::ShowDesktop) => Some((bar.show_desktop_rect, s.show_desktop_tooltip.to_string())),
                Some(BarControlKind::ImeBrand) => Some((bar.ime_brand_rect, ime.profile_name.clone())),
                Some(BarControlKind::ImeMode) => Some((
                    bar.ime_mode_rect,
                    if !ime.mode_tooltip.is_empty() {
                        ime.mode_tooltip.clone()
                    } else if lang == Lang::ZhCn {
                        format!("{} · 右键打开输入法设置", s.ime_switch_mode)
                    } else {
                        format!("{} · Right-click for IME menu", s.ime_switch_mode)
                    },
                )),
                Some(BarControlKind::QuickSettings) => {
                    let net_str = if !sys.wifi_enabled {
                        if lang == Lang::ZhCn { "WLAN 关闭" } else { "Wi-Fi off" }
                    } else if !sys.wifi_ssid.is_empty() {
                        sys.wifi_ssid.as_str()
                    } else if lang == Lang::ZhCn {
                        "未连接网络"
                    } else {
                        "Disconnected"
                    };
                    let vol_pct = (sys.master_volume * 100.0).round() as i32;
                    let mut tip = if sys.master_muted {
                        if lang == Lang::ZhCn { format!("{net_str} · 静音") } else { format!("{net_str} · Muted") }
                    } else if lang == Lang::ZhCn {
                        format!("{net_str} · 音量 {vol_pct}%")
                    } else {
                        format!("{net_str} · Vol {vol_pct}%")
                    };
                    if sys.battery.present {
                        tip.push_str(&format!(" · {}%", sys.battery.percent));
                    }
                    if !sys.peripherals.is_empty() {
                        for dev in sys.peripherals.iter().take(2) {
                            let chg = if dev.charging { "⚡" } else { "" };
                            tip.push_str(&format!(" · {} {}%{}", dev.name, dev.battery_percent, chg));
                        }
                        if sys.peripherals.len() > 2 {
                            tip.push_str(&format!(" +{}", sys.peripherals.len() - 2));
                        }
                    }
                    Some((bar.qs_capsule_rect, tip))
                }
                Some(BarControlKind::Clock) => {
                    let st = unsafe { GetLocalTime() };
                    let wd = s.weekdays_full.get(st.wDayOfWeek as usize).copied().unwrap_or("");
                    let tip = if lang == Lang::ZhCn {
                        let lunar = lunar_full_string(&solar_to_lunar(st.wYear as i32, st.wMonth as i32, st.wDay as i32));
                        format!("{}年{}月{}日 {} · {}", st.wYear, st.wMonth, st.wDay, wd, lunar)
                    } else {
                        format!("{}, {:04}-{:02}-{:02}", wd, st.wYear, st.wMonth, st.wDay)
                    };
                    Some((bar.clock_rect, tip))
                }
                Some(BarControlKind::Notifications) => {
                    let tip = if cfg.dnd_enabled {
                        if lang == Lang::ZhCn { "通知中心 · 勿扰模式".to_string() } else { "Notifications · Do not disturb".to_string() }
                    } else if sys.unread_notifications > 0 {
                        if lang == Lang::ZhCn {
                            format!("通知中心 · {} 条未读", sys.unread_notifications)
                        } else {
                            format!("Notifications · {} unread", sys.unread_notifications)
                        }
                    } else if lang == Lang::ZhCn {
                        "通知中心 · 无新通知".to_string()
                    } else {
                        "Notifications · No new notifications".to_string()
                    };
                    Some((bar.notif_rect, tip))
                }
                Some(BarControlKind::TrayItem(_)) => None,
                Some(BarControlKind::SysMonitor) => Some((
                    bar.sys_monitor_rect,
                    crate::taskbar::monitor::format_monitor_tooltip(sys, cfg, lang),
                )),
                _ => None,
            };
            if let Some((hr, label)) = ctrl_tip {
                if !label.is_empty() && hr.w > 0.0 {
                    let ay = if expand_downward { bar_top + bar_h } else { bar_top };
                    let tip_rc = bar.surface.fast_draw_tooltip(
                        engine,
                        &label,
                        hr.x + hr.w * 0.5,
                        tooltip_y(ay),
                        !expand_downward,
                        4.0,
                        log_w - 4.0,
                        &pal,
                    );
                    if let Some(r) = base_clip_rc.and_then(|brc| {
                        collect_protruding_rect(brc, tip_rc, 2.0, bar.scale, bar.ov_w, bar.ov_h)
                    }) {
                        tooltip_protrusions.push(r);
                    }
                }
            }
        }

        bar.segment_dark_backdrop = resolved_dark_strip;
        bar.draw_keyboard_focus(ctrl_y, ctrl_h, ctrl_r, &pal, &self.tray_promoted);
        bar.icon_protrusions = icon_protrusions;
        bar.tooltip_protrusions = tooltip_protrusions;
        if overlay_clip_region_needs_expand_before_present(
            bar.overlay_rgn_rects.as_ref(),
            base_clip_rc,
            &bar.icon_protrusions,
            &bar.tooltip_protrusions,
            bar.ov_w,
            bar.ov_h,
        ) {
            sync_overlay_clip_region_for_bar(bar, cfg);
        }
        let present_ok = bar.surface.present_clean();
        device_recovered |= bar.sync_surface_generation();
        if present_ok {
            let first_present = !bar.first_frame_presented;
            bar.first_frame_presented = true;
            bar.present_gen = bar.surface.device_generation;
            if first_present
                || (!bar.anim.has_moving_springs() && !bar.drag_active && !bar.tray_drag_active)
                || crate::accessibility::focused_key(bar.overlay_hwnd).is_some()
            {
                bar.publish_controls(lang, ime, sys, &self.tray_promoted);
            }
        } else {
            bar.first_frame_presented = false;
            bar.present_gen = 0;
            bar.surface.needs_recover_redraw = false;
            bar.needs_render = true;
            bar.dock_surface_cache.invalidate();
            bar.mica_wallpaper = None;
        }
        let _ = (is_dock, self.tray_hover.is_some());
        sync_overlay_clip_region_for_bar(bar, cfg);
        let want_dock_w = if is_dock && cfg.dock_auto_width && !self.in_dock_resize {
        if let Some(bar) = self.bars.get(idx) {
            let cap_x_now = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
            let cap_w_now = bar.bar_w as f32 / bar.scale;
            let bar_h_now = bar.bar_h as f32 / bar.scale;
            let side_pad = compute_dock_side_padding(cfg.dock_padding, cfg.dock_corner_radius, bar_h_now);
            let right_used = ((cap_x_now + cap_w_now) - right_reserve_for_apps).max(0.0);
            let apps_n = bar.entries.len();
            let apps_w = if apps_n == 0 {
                0.0
            } else {
                apps_n as f32 * cfg.icon_size.max(16.0)
                    + (apps_n - 1) as f32 * cfg.icon_gap.max(2.0)
            };
            let margin = if self.keep_native_preview {
                cfg.dock_margin.max(DOCK_SHADOW_PAD_LOG)
            } else {
                cfg.dock_margin
            };
            let available_width = (bar.layout_bounds.right - bar.layout_bounds.left) as f32 / bar.scale;
            let width_floor = if self.keep_native_preview { 1.0 } else { 320.0 };
            let max_w_log = (available_width - margin * 2.0).max(width_floor);
            let min_w_log = 320.0_f32.min(max_w_log);
            let want_w = (side_pad + lead_w + apps_w + 18.0 + right_used).clamp(min_w_log, max_w_log);
            if (want_w - cap_w_now).abs() >= 4.0 {
                Some(want_w)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };
    if let Some((bx, by, bw, bh, tl, tw)) = proxy_geom {
        let (al, ar) = proxy_apps_px.unwrap_or((84, (tl - 180).max(124)));
        if let Some(proxy) = &self.tray_proxy {
            let next_placement = (
                proxy_bar_rc,
                self.cfg.bar_edge,
                proxy_chevron_rc,
                self.cfg.is_auto_hide_active(),
            );
            if self.last_proxy_placement != Some(next_placement) {
                proxy.update_bar_placement(
                    proxy_bar_rc,
                    self.cfg.bar_edge,
                    proxy_chevron_rc,
                    self.cfg.is_auto_hide_active(),
                );
                self.last_proxy_placement = Some(next_placement);
            }
            let bar = &self.bars[idx];
            let entry_rects = || bar.tray_rects.iter().filter_map(|(r, ti)| {
                self.tray_promoted.get(*ti).map(|icon| (icon, Self::bar_tray_icon_screen_rect(bar, *r)))
            });
            if bar.tray_rects.len() != self.last_proxy_icon_rects.len()
                || entry_rects().zip(&self.last_proxy_icon_rects)
                    .any(|((icon, rect), (key, previous))| icon.key != *key || rect != *previous)
            {
                self.last_proxy_icon_rects.clear();
                self.last_proxy_icon_rects.extend(entry_rects().map(|(icon, rect)| (icon.key.clone(), rect)));
                proxy.update_entry_rects_batch(entry_rects());
            }
            if self.last_proxy_geom != Some((bx, by, bw, bh, al, ar, tl, tw)) {
                let ext_attached = self.plugins.attached_drawing_rects().next().is_some();
                let below = self
                    .bars
                    .get(proxy_host_idx)
                    .map(|b| bar_bottom_visible_hwnd(b, &self.cfg))
                    .unwrap_or_default();
                proxy.sync_geometry(ext_attached, below, bx, by, bw, bh, al, ar, tl, tw);
                self.last_proxy_geom = Some((bx, by, bw, bh, al, ar, tl, tw));
                plugin_layout_changed = true;
                if !self.proxy_rebroadcast_after_geom {
                    let _ = proxy.rebroadcast_taskbar_created_once();
                    if proxy.is_startup_broadcast_done() {
                        self.proxy_rebroadcast_after_geom = true;
                    }
                }
            }
            if plugin_layout_changed {
                proxy.sync_plugin_clip();
            }
        }
    }

    if device_recovered {
        self.queue_deferred_rebuild(false);
    }
    if let Some(want_w) = want_dock_w {
        self.dock_auto_w_log.insert(idx, want_w);
        self.in_dock_resize = true;
        let cfg_clone = self.cfg.clone();
        self.reposition_bars_in_place_ex(&cfg_clone, false);
        self.in_dock_resize = false;
    }
    }
}
