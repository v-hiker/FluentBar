use super::*;

impl TaskbarManager {
    pub(super) fn render_vertical_bar_inner(&mut self, idx: usize, allow_hidden: bool) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let cfg = &self.cfg;
        let icon_effect = cfg.effective_notification_icon_effect();
        let tray_effect = cfg.effective_tray_notification_effect();
        let alert_style = cfg.taskbar_alert_style;
        let anims_enabled = cfg.animations_enabled;
        let now = Instant::now();
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        let pal = ThemePalette::from_config(cfg);
        let engine = &self.engine;
        let sys = &self.last_sys_state;
        let ime = &self.ime_status;
        let main_hwnd = self.main_hwnd;
        let left_bar = cfg.bar_edge == BarEdge::Left;

        let mut proxy_geom: Option<(i32, i32, i32, i32, i32, i32)> = None;
        let mut proxy_apps_px: Option<(i32, i32)> = None;
        let mut proxy_chevron_rc = RECT::default();
        let mut proxy_bar_rc = RECT::default();
        let mut device_recovered = false;
        let mut plugin_layout_changed = false;
        let open_flags = self.open_flyouts;
        let tray_overflow_open_here = self
            .tray_overflow
            .as_ref()
            .is_some_and(|popup| popup.visible && popup.owner_bar_idx == Some(idx));
        let app_overflow_open_here = self
            .app_overflow
            .as_ref()
            .is_some_and(|p| p.visible && p.owner_bar_idx == Some(idx));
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
        let (eff_bar_style, max_min_alpha) =
            compute_effective_bar_for_maximized(cfg, self.bars[idx].has_maximized_window);
        let is_dock = eff_bar_style == BarStyle::FloatingDock;

        if self.bars[idx].hidden_for_fullscreen && !allow_hidden {
            return;
        }
        if self.bars[idx].auto_hidden && !allow_hidden {
            return;
        }

        let bar_ink_and_plate = {
            let bar = &mut self.bars[idx];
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
                        &bar.surface.dc,
                        &bar.mon,
                        bar.surface.device_generation,
                    );
                    bar.mica_wallpaper = Some(mica);
                    if bar.wallpaper_luma.is_none() {
                        bar.wallpaper_luma = Some(luma.map(std::rc::Rc::new));
                    }
                }
            } else if eff_mat != BackdropMaterial::Solid && bar.wallpaper_luma.is_none() {
                bar.wallpaper_luma = Some(
                    crate::render::sample_monitor_wallpaper_luma_grid(&bar.mon).map(std::rc::Rc::new),
                );
            }
            let tint_luma =
                (0.2126 * eff_tint.r + 0.7152 * eff_tint.g + 0.0722 * eff_tint.b).clamp(0.0, 1.0);
            let tint_a = eff_tint.a.clamp(0.0, 1.0);
            bar.last_drawn_tint = (tint_luma, tint_a);

            let mon_w_px = (bar.mon.bounds.right - bar.mon.bounds.left).max(1) as f32;
            let mon_h_px = (bar.mon.bounds.bottom - bar.mon.bounds.top).max(1) as f32;
            let u0 = ((bar.bar_x - bar.mon.bounds.left) as f32 / mon_w_px).clamp(0.0, 1.0);
            let u1 =
                (((bar.bar_x + bar.bar_w) - bar.mon.bounds.left) as f32 / mon_w_px).clamp(0.0, 1.0);
            let v0 = ((bar.bar_y - bar.mon.bounds.top) as f32 / mon_h_px).clamp(0.0, 1.0);
            let v1 =
                (((bar.bar_y + bar.bar_h) - bar.mon.bounds.top) as f32 / mon_h_px).clamp(0.0, 1.0);

            let luma = if eff_mat == BackdropMaterial::Solid {
                None
            } else {
                bar.wallpaper_luma
                    .as_ref()
                    .and_then(|o| o.as_ref())
                    .map(|grid| (grid.sample_norm_rect(u0, u1, v0, v1) * (1.0 - tint_a) + tint_luma * tint_a).clamp(0.0, 1.0))
            };
            let dark_backdrop = match (eff_mat, luma) {
                (BackdropMaterial::Solid, _) => dark_mode,
                (_, Some(l)) => l < 0.48,
                _ => dark_mode,
            };
            let plate_style = compute_control_plate_style(eff_bar_style, eff_mat, dark_mode, luma);
            let ink = bar_ink_palette_for_backdrop(dark_backdrop);
            (ink, plate_style, eff_tint, eff_mat)
        };
        let (bar_ink, plate_style, eff_tint, eff_mat) = bar_ink_and_plate;
        let pal_ink = {
            let mut p = pal.clone();
            p.text_primary = bar_ink.text_primary;
            p.text_secondary = bar_ink.text_secondary;
            p.accent = bar_ink.accent;
            p.border = bar_ink.border;
            p
        };

        let base_clip_rc = compute_overlay_base_clip_rect(&self.bars[idx], cfg);
        let icon_protrusions: Vec<RECT> = Vec::new();
        let mut tooltip_protrusions: Vec<RECT> = Vec::new();

        let (want_dock_h, right_reserve_y) = {
            let bar = &mut self.bars[idx];
            let sc = bar.scale.max(1.0);
            let log_w = bar.ov_w as f32 / sc;
            let log_h = bar.ov_h as f32 / sc;
            let bar_left = (bar.bar_x - bar.ov_x) as f32 / sc;
            let bar_top = (bar.bar_y - bar.ov_y) as f32 / sc;
            let bar_w = bar.bar_w as f32 / sc;
            let bar_h = bar.bar_h as f32 / sc;

            let mica_crop = matches!(eff_mat, BackdropMaterial::Mica | BackdropMaterial::MicaAlt).then(|| {
                (
                    D2D_RECT_F {
                        left: (bar.bar_x - bar.mon.bounds.left) as f32,
                        top: (bar.bar_y - bar.mon.bounds.top) as f32,
                        right: (bar.bar_x + bar.bar_w - bar.mon.bounds.left) as f32,
                        bottom: (bar.bar_y + bar.bar_h - bar.mon.bounds.top) as f32,
                    },
                    bar.mon.width_px() as f32,
                    bar.mon.height_px() as f32,
                )
            });

            bar.surface.begin_draw(sc);
            let dc = &bar.surface.dc;

            if is_dock {
                let radius = cfg.dock_corner_radius.min(bar_w * 0.5);
                bar.dock_surface_cache.draw(
                    dc,
                    sc,
                    bar.surface.device_generation,
                    bar_left,
                    bar_top,
                    bar_w,
                    bar_h,
                    radius,
                    eff_tint,
                    &pal,
                    eff_mat,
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
                    bar_left,
                    bar_top,
                    bar_w,
                    bar_h,
                    eff_tint,
                    &pal,
                    eff_mat,
                    bar.mica_wallpaper.as_ref(),
                    mica_crop,
                    bar.surface.acrylic_noise_brush.as_ref(),
                    cfg.bar_edge,
                );
            }

            let ctrl_sz = (bar_w - 8.0).clamp(28.0, 44.0);
            let ctrl_h = ctrl_sz.clamp(28.0, 38.0);
            let ctrl_x = bar_left + (bar_w - ctrl_sz) * 0.5;
            let ctrl_r = compute_dock_plate_radius(
                eff_bar_style,
                cfg.dock_corner_radius,
                bar_w,
                4.0,
                ctrl_h,
                6.0,
            );
            let end_pad = if is_dock {
                compute_dock_side_padding(cfg.dock_padding, cfg.dock_corner_radius, bar_w)
            } else {
                6.0
            };

            bar.app_overflow_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);

            // Top leading cluster (Start, Search, TaskView) stacked vertically
            let mut ty = bar_top + end_pad;
            bar.start_rect = HitRect::new(ctrl_x, ty, ctrl_sz, ctrl_h);
            draw_control_plate_level(
                &bar.surface,
                ctrl_x,
                ty,
                ctrl_sz,
                ctrl_h,
                ctrl_r,
                plate_style,
                bar.control_anim.plate_level(BarControlKind::Start),
            );
            let start_hover_t = bar.control_anim.start_hover.value.clamp(0.0, 1.0);
            let start_press_t = bar.control_anim.start_press.value.clamp(0.0, 1.0);
            draw_win11_start_emblem_animated(
                dc,
                ctrl_x + ctrl_sz * 0.5,
                ty + ctrl_h * 0.5,
                (ctrl_h * 0.54).clamp(18.0, 24.0),
                bar_ink.dark_backdrop,
                1.0 + 0.045 * start_hover_t - 0.14 * start_press_t,
                start_hover_t,
            );
            ty += ctrl_h + 4.0;

            if show_search {
                bar.search_rect = HitRect::new(ctrl_x, ty, ctrl_sz, ctrl_h);
                let search_lv = bar.control_anim.plate_level(BarControlKind::Search);
                draw_control_plate_level(&bar.surface, ctrl_x, ty, ctrl_sz, ctrl_h, ctrl_r, plate_style, search_lv);
                let open_t = ((search_lv - 0.5) * 2.0).clamp(0.0, 1.0);
                draw_win11_search_icon_animated(
                    dc,
                    ctrl_x + ctrl_sz * 0.5,
                    ty + ctrl_h * 0.5,
                    (ctrl_h * 0.46).clamp(15.0, 21.0),
                    Rgba::lerp(bar_ink.text_primary, bar_ink.accent, open_t),
                    bar.control_anim.search_hover.value.clamp(0.0, 1.0),
                    bar.control_anim.search_press.value.clamp(0.0, 1.0),
                );
                ty += ctrl_h + 4.0;
            } else {
                bar.search_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            if show_task_view {
                bar.task_view_rect = HitRect::new(ctrl_x, ty, ctrl_sz, ctrl_h);
                draw_control_plate_level(
                    &bar.surface,
                    ctrl_x,
                    ty,
                    ctrl_sz,
                    ctrl_h,
                    ctrl_r,
                    plate_style,
                    bar.control_anim.plate_level(BarControlKind::TaskView),
                );
                let tv_spread = bar.control_anim.task_view_spread.value.clamp(0.0, 1.0);
                let tv_press = bar.control_anim.task_view_press.value.clamp(0.0, 1.0);
                draw_win11_task_view_icon_animated(
                    dc,
                    ctrl_x + ctrl_sz * 0.5,
                    ty + ctrl_h * 0.5,
                    (ctrl_h * 0.52).clamp(17.0, 23.0),
                    bar_ink.dark_backdrop,
                    tv_spread,
                    1.0 + 0.04 * tv_spread - 0.10 * tv_press,
                );
                ty += ctrl_h + 4.0;
            } else {
                bar.task_view_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            let sep_col = if bar_ink.dark_backdrop {
                Rgba::new(255, 255, 255, 0.22)
            } else {
                Rgba::new(0, 0, 0, 0.14)
            };
            bar.surface.fast_fill_rect(bar_left + 10.0, ty + 1.0, (bar_w - 20.0).max(8.0), 1.0, sep_col);
            let apps_top = ty + 6.0;
            let top_used = apps_top - bar_top;

            // Bottom utility stack (Show Desktop -> Notifications -> Clock -> QS -> IME -> SysMon -> Tray)
            let mut by = bar_top + bar_h - end_pad;
            if show_show_desktop {
                let sd_h = 6.0;
                by -= sd_h;
                let hit = HitRect::new(bar_left + 4.0, by, (bar_w - 8.0).max(16.0), sd_h);
                bar.show_desktop_rect = hit;
                let sd_lv = bar.control_anim.plate_level(BarControlKind::ShowDesktop);
                let sd_t = (sd_lv * 2.0).clamp(0.0, 1.0);
                let line_col = Rgba::lerp(bar_ink.border, bar_ink.text_secondary, sd_t);
                bar.surface.fast_fill_round_rect(
                    bar_left + 12.0,
                    by + 2.0,
                    (bar_w - 24.0).max(8.0),
                    1.0 + sd_t,
                    1.0,
                    line_col,
                );
                by -= 4.0;
            } else {
                bar.show_desktop_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            if show_notif {
                let nh = 28.0;
                by -= nh;
                bar.notif_rect = HitRect::new(ctrl_x, by, ctrl_sz, nh);
                draw_control_plate_level(
                    &bar.surface,
                    ctrl_x,
                    by,
                    ctrl_sz,
                    nh,
                    ctrl_r,
                    plate_style,
                    bar.control_anim.plate_level(BarControlKind::Notifications),
                );
                let bell_open_t =
                    ((bar.control_anim.plate_level(BarControlKind::Notifications) - 0.5) * 2.0)
                        .clamp(0.0, 1.0);
                let bell_col = Rgba::lerp(bar_ink.text_primary, bar_ink.accent, bell_open_t);
                if cfg.dnd_enabled {
                    crate::render::draw_dnd_bell_zz(
                        engine,
                        dc,
                        ctrl_x + 2.0,
                        by + 2.0,
                        ctrl_sz - 4.0,
                        nh - 4.0,
                        bell_col,
                        true,
                    );
                } else {
                    bar.surface
                        .fast_draw_text("\u{EA8F}", &engine.fonts.icon_sm, ctrl_x, by, ctrl_sz, nh, bell_col);
                    if sys.unread_notifications > 0 {
                        let bx = ctrl_x + ctrl_sz - 9.0;
                        let bdy = by + 4.0;
                        bar.surface.fast_fill_round_rect(bx, bdy, 6.0, 6.0, 3.0, bar_ink.accent);
                    }
                }
                by -= 4.0;
            } else {
                bar.notif_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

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
                }
                let short_time = if bar.cached_time_str.len() > 5 {
                    format!("{:02}:{:02}", st.wHour, st.wMinute)
                } else {
                    bar.cached_time_str.clone()
                };
                let ch = if bar.cached_date_str.is_empty() { 24.0 } else { 34.0 };
                by -= ch;
                let cr = HitRect::new(bar_left + 3.0, by, (bar_w - 6.0).max(20.0), ch);
                bar.clock_rect = cr;
                draw_control_plate_level(
                    &bar.surface,
                    cr.x,
                    cr.y,
                    cr.w,
                    cr.h,
                    ctrl_r,
                    plate_style,
                    bar.control_anim.plate_level(BarControlKind::Clock),
                );
                if bar.cached_date_str.is_empty() {
                    bar.surface.fast_draw_text(&short_time, &engine.fonts.clock_date, cr.x, cr.y, cr.w, cr.h, bar_ink.text_primary);
                } else {
                    let short_date = format!("{}/{}", st.wMonth, st.wDay);
                    bar.surface.fast_draw_text(&short_time, &engine.fonts.clock_date, cr.x, cr.y + 2.0, cr.w, 15.0, bar_ink.text_primary);
                    bar.surface.fast_draw_text(&short_date, &engine.fonts.clock_date, cr.x, cr.y + 16.0, cr.w, 15.0, bar_ink.text_secondary);
                }
                by -= 4.0;
            } else {
                bar.clock_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            if show_qs {
                let mut qs_glyphs: Vec<(&'static str, Rgba, bool)> = Vec::with_capacity(4);
                if cfg.show_bar_wifi {
                    let wifi_en = sys.wifi_available && sys.wifi_enabled && !sys.wifi_ssid.is_empty();
                    qs_glyphs.push((
                        if wifi_en { "\u{E701}" } else { "\u{F384}" },
                        if wifi_en { bar_ink.text_primary } else { bar_ink.text_secondary },
                        true,
                    ));
                }
                if cfg.show_bar_bluetooth {
                    let any_bt = sys.bt_devices.iter().any(|d| d.audio_connected || d.connected);
                    qs_glyphs.push((
                        "\u{E702}",
                        if !sys.bt_enabled { bar_ink.text_secondary } else if any_bt { bar_ink.accent } else { bar_ink.text_primary },
                        false,
                    ));
                }
                if cfg.show_bar_volume {
                    qs_glyphs.push((
                        crate::render::volume_level_glyph(sys.master_volume, sys.master_muted),
                        bar_ink.text_primary,
                        false,
                    ));
                }
                if cfg.show_bar_battery && sys.battery.present {
                    qs_glyphs.push((
                        crate::render::battery_level_glyph(sys.battery.percent, sys.battery.ac_online),
                        if sys.battery.percent <= 15 && !sys.battery.ac_online {
                            Rgba::new(239, 68, 68, 1.0)
                        } else {
                            bar_ink.text_primary
                        },
                        false,
                    ));
                }
                if qs_glyphs.is_empty() {
                    qs_glyphs.push(("\u{E713}", bar_ink.text_primary, false));
                }
                let qh = (qs_glyphs.len() as f32 * 19.0 + 6.0).clamp(26.0, 82.0);
                by -= qh;
                let qr = HitRect::new(ctrl_x, by, ctrl_sz, qh);
                bar.qs_capsule_rect = qr;
                draw_control_plate_level(
                    &bar.surface,
                    qr.x,
                    qr.y,
                    qr.w,
                    qr.h,
                    ctrl_r,
                    plate_style,
                    bar.control_anim.plate_level(BarControlKind::QuickSettings),
                );
                let step_y = (qr.h - 4.0) / qs_glyphs.len() as f32;
                let mut qy = qr.y + 2.0;
                for (g, col, is_wifi) in qs_glyphs {
                    if is_wifi && sys.wifi_available && sys.wifi_enabled && !sys.wifi_ssid.is_empty() {
                        crate::render::draw_win11_wifi_icon(
                            dc,
                            engine,
                            qr.x + (qr.w - 16.0) * 0.5,
                            qy + (step_y - 16.0) * 0.5,
                            16.0,
                            16.0,
                            sys.wifi_signal,
                            false,
                            true,
                            col,
                            pal.bar_tint,
                        );
                    } else {
                        bar.surface.fast_draw_text(g, &engine.fonts.icon_sm, qr.x, qy, qr.w, step_y, col);
                    }
                    qy += step_y;
                }
                by -= 4.0;
            } else {
                bar.qs_capsule_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            if show_ime {
                let ih = 24.0;
                by -= ih;
                let ir = HitRect::new(ctrl_x, by, ctrl_sz, ih);
                if ime.has_mode_button {
                    bar.ime_mode_rect = ir;
                    bar.ime_brand_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                    draw_control_plate_level(
                        &bar.surface,
                        ir.x,
                        ir.y,
                        ir.w,
                        ir.h,
                        ctrl_r,
                        plate_style,
                        bar.control_anim.plate_level(BarControlKind::ImeMode),
                    );
                    if let Some(bmp) = ime
                        .mode_icon
                        .as_ref()
                        .and_then(|ic| bar.ime_icons.get_mode_icon(dc, ic, bar_ink.dark_backdrop))
                    {
                        let mx = ir.x + (ir.w - 16.0) * 0.5;
                        let my = ir.y + (ir.h - 16.0) * 0.5;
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
                        bar.surface.fast_draw_text(ime_txt, &engine.fonts.clock_date, ir.x, ir.y, ir.w, ir.h, bar_ink.text_primary);
                    }
                } else {
                    bar.ime_brand_rect = ir;
                    bar.ime_mode_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                    draw_control_plate_level(
                        &bar.surface,
                        ir.x,
                        ir.y,
                        ir.w,
                        ir.h,
                        ctrl_r,
                        plate_style,
                        bar.control_anim.plate_level(BarControlKind::ImeBrand),
                    );
                    bar.surface.fast_draw_text(&ime.lang_short, &engine.fonts.clock_date, ir.x, ir.y, ir.w, ir.h, bar_ink.text_primary);
                }
                by -= 4.0;
            } else {
                bar.ime_brand_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                bar.ime_mode_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // SysMonitor compact readout if enough vertical room remains
            if show_sys_mon && (by - apps_top) > 150.0 {
                let mh = 32.0;
                by -= mh;
                let mr = HitRect::new(bar_left + 3.0, by, (bar_w - 6.0).max(20.0), mh);
                bar.sys_monitor_rect = mr;
                draw_control_plate_level(
                    &bar.surface,
                    mr.x,
                    mr.y,
                    mr.w,
                    mr.h,
                    ctrl_r,
                    plate_style,
                    bar.control_anim.plate_level(BarControlKind::SysMonitor),
                );
                let cpu_txt = format!("C {}%", sys.sys_cpu_pct);
                let mem_txt = format!("M {}%", sys.sys_mem_pct);
                bar.surface.fast_draw_text(&cpu_txt, &engine.fonts.clock_date, mr.x, mr.y + 2.0, mr.w, 14.0, bar_ink.text_primary);
                bar.surface.fast_draw_text(&mem_txt, &engine.fonts.clock_date, mr.x, mr.y + 16.0, mr.w, 14.0, bar_ink.text_secondary);
                by -= 4.0;
            } else {
                bar.sys_monitor_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // Tray icons stacked vertically downward below chevron (spill overflow cleanly)
            bar.tray_rects.clear();
            let min_apps_reserve = 110.0f32;
            if show_tray {
                let chev_h = 22.0f32;
                let t_sz = 24.0f32;
                let t_gap = 2.0 + (cfg.tray_outer_gap * 0.5).clamp(0.0, 8.0);
                let avail_tray_h = (by - apps_top - min_apps_reserve - chev_h - 8.0).max(0.0);
                let max_fit_tray = if avail_tray_h >= t_sz {
                    1 + ((avail_tray_h - t_sz) / (t_sz + t_gap)).floor() as usize
                } else {
                    0
                };
                let vis_tray = self.tray_promoted.len().min(max_fit_tray);
                bar.visible_promoted_count = vis_tray;

                let tray_icons_h = if vis_tray > 0 {
                    vis_tray as f32 * t_sz + (vis_tray - 1) as f32 * t_gap
                } else {
                    0.0
                };
                if tray_icons_h > 0.0 {
                    by -= tray_icons_h;
                    let tray_bitmaps = if bar.surface.device_generation == 0 {
                        &mut self.tray_bitmaps
                    } else {
                        &mut bar.recovered_tray_bitmaps
                    };
                    let mut iy = by;
                    let lift_dir = if left_bar { 1.0 } else { -1.0 };
                    let mut floating_tray_draw = None;
                    for (ti, ic) in self.tray_promoted.iter().enumerate().take(vis_tray) {
                        let tr = HitRect::new(ctrl_x, iy, ctrl_sz, t_sz);
                        let is_drag = bar.tray_drag_active && bar.tray_drag_key.as_deref() == Some(&ic.key);
                        if is_drag {
                            floating_tray_draw = Some((tr, ic));
                        } else {
                            let rect_idx = bar.tray_rects.len();
                            let motion = self.tray_attention.motion(&ic.key, now);
                            if let Some(active) = resolve_control_plate_active(
                                bar.ctx_locked_control == Some(BarControlKind::TrayItem(rect_idx)),
                                bar.hovered_control == Some(BarControlKind::TrayItem(rect_idx)) && !bar.tray_drag_active,
                            ) {
                                draw_control_plate(&bar.surface, tr.x, tr.y, tr.w, tr.h, ctrl_r, plate_style, active);
                            }
                            let attention = AttentionFrame::for_tray(
                                tray_effect,
                                motion,
                                bar_ink.dark_backdrop,
                                anims_enabled,
                            );
                            if attention.plate_fill.a > 0.0 {
                                bar.surface.fast_fill_round_rect(tr.x, tr.y, tr.w, tr.h, ctrl_r, attention.plate_fill);
                            }
                            if attention.plate_border.a > 0.0 {
                                bar.surface.fast_stroke_round_rect(
                                    tr.x + 0.5,
                                    tr.y + 0.5,
                                    tr.w - 1.0,
                                    tr.h - 1.0,
                                    ctrl_r,
                                    1.0,
                                    attention.plate_border,
                                );
                            }
                            let tw_ico = 16.0 * attention.scale_x;
                            let th_ico = 16.0 * attention.scale_y;
                            let lift_x = 4.5 * attention.lift * lift_dir;
                            let cx_ico = tr.x + tr.w * 0.5 + lift_x;
                            let cy_ico = tr.y + tr.h * 0.5 + (16.0 - th_ico) * 0.5;
                            let dst = D2D_RECT_F {
                                left: cx_ico - tw_ico * 0.5,
                                top: cy_ico - th_ico * 0.5,
                                right: cx_ico + tw_ico * 0.5,
                                bottom: cy_ico + th_ico * 0.5,
                            };
                            draw_tray_icon_or_fallback_alpha(
                                dc,
                                engine,
                                tray_bitmaps,
                                ic,
                                bar_ink.dark_backdrop,
                                &pal_ink,
                                dst,
                                attention.opacity,
                            );
                        }
                        bar.tray_rects.push((tr, ti));
                        iy += t_sz + t_gap;
                    }
                    if let Some((ftr, f_ic)) = floating_tray_draw {
                        let dst = D2D_RECT_F {
                            left: ftr.x + (ftr.w - 16.0) * 0.5,
                            top: bar.tray_drag_ly - 8.0,
                            right: ftr.x + (ftr.w + 16.0) * 0.5,
                            bottom: bar.tray_drag_ly + 8.0,
                        };
                        draw_tray_icon_or_fallback(
                            dc,
                            engine,
                            tray_bitmaps,
                            f_ic,
                            bar_ink.dark_backdrop,
                            &pal_ink,
                            dst,
                        );
                    }
                    by -= 4.0;
                }

                by -= chev_h;
                let chev_r = HitRect::new(ctrl_x, by, ctrl_sz, chev_h);
                bar.tray_overflow_rect = chev_r;
                draw_control_plate_level(
                    &bar.surface,
                    chev_r.x,
                    chev_r.y,
                    chev_r.w,
                    chev_r.h,
                    ctrl_r,
                    plate_style,
                    bar.control_anim.plate_level(BarControlKind::TrayOverflow),
                );
                let open_t = bar.control_anim.tray_chevron_open.value.clamp(0.0, 1.0);
                let any_over_tray_attention = !tray_overflow_open_here
                    && !self.tray_attention.is_empty()
                    && self
                        .tray_promoted
                        .iter()
                        .skip(vis_tray)
                        .chain(&self.tray_overflow_list)
                        .any(|icon| self.tray_attention.contains(&icon.key));
                let overflow_motion = if any_over_tray_attention {
                    self.tray_attention.strongest_motion(
                        self.tray_promoted
                            .iter()
                            .skip(vis_tray)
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
                    bar_ink.dark_backdrop,
                    anims_enabled,
                );
                if attention.plate_fill.a > 0.0 {
                    bar.surface.fast_fill_round_rect(chev_r.x, chev_r.y, chev_r.w, chev_r.h, ctrl_r, attention.plate_fill);
                }
                if attention.plate_border.a > 0.0 {
                    bar.surface.fast_stroke_round_rect(
                        chev_r.x + 0.5,
                        chev_r.y + 0.5,
                        chev_r.w - 1.0,
                        chev_r.h - 1.0,
                        ctrl_r,
                        1.0,
                        attention.plate_border,
                    );
                }
                let chev_col = if any_over_tray_attention {
                    let a = if tray_effect == TrayNotificationEffect::Breathe {
                        attention.opacity
                    } else {
                        0.72 + 0.28 * attention.pulse
                    };
                    Rgba::new(251, 146, 60, a)
                } else {
                    Rgba::lerp(bar_ink.text_primary, bar_ink.accent, open_t)
                };
                let chev_angle = match (left_bar, open_t > 0.5) {
                    (true, false) => 90.0,
                    (true, true) => 270.0,
                    (false, false) => 270.0,
                    (false, true) => 90.0,
                };
                let lift_dir = if left_bar { 1.0 } else { -1.0 };
                bar.surface.fast_draw_chevron(
                    chev_r.x + chev_r.w * 0.5 + 4.0 * attention.lift * lift_dir,
                    chev_r.y + chev_r.h * 0.5,
                    8.5,
                    1.35,
                    chev_angle,
                    chev_col,
                );
                proxy_chevron_rc = Self::bar_tray_icon_screen_rect(bar, chev_r);
                by -= 4.0;
            } else {
                bar.tray_overflow_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                bar.visible_promoted_count = 0;
            }

            bar.surface.fast_fill_rect(bar_left + 10.0, by - 1.0, (bar_w - 20.0).max(8.0), 1.0, sep_col);
            let apps_bottom = (by - 6.0).max(apps_top + 32.0);
            let bottom_used = (bar_top + bar_h) - by + 6.0;

            if is_proxy_host {
                let tray_top_px = ((by - bar_top) * sc).round().max(0.0) as i32;
                let tray_h_px = (bar.bar_h - tray_top_px).max(60);
                proxy_geom = Some((bar.bar_x, bar.bar_y, bar.bar_w, bar.bar_h, tray_top_px, tray_h_px));
                proxy_bar_rc = RECT {
                    left: bar.bar_x,
                    top: bar.bar_y,
                    right: bar.bar_x + bar.bar_w,
                    bottom: bar.bar_y + bar.bar_h,
                };
                proxy_apps_px = Some((
                    ((apps_top - bar_top) * sc).round() as i32,
                    ((apps_bottom - bar_top) * sc).round() as i32,
                ));
            }

            // Middle Apps Lane (vertical stacking, overflow button if needed)
            let icon_sz = cfg.icon_size.min(ctrl_sz - 4.0).clamp(18.0, 38.0);
            let slot_pitch = (ctrl_sz.clamp(28.0, 42.0) + cfg.icon_gap.clamp(2.0, 10.0)).max(icon_sz + 8.0);
            let avail_apps_h = (apps_bottom - apps_top).max(slot_pitch);
            let total_entries = bar.entries.len();
            let fit_all = ((avail_apps_h + cfg.icon_gap.clamp(2.0, 10.0)) / slot_pitch).floor().max(0.0) as usize;
            let (vis_count, has_overflow) = if total_entries <= fit_all {
                (total_entries, false)
            } else {
                let avail_with_ov = (avail_apps_h - 32.0).max(0.0);
                let fit_ov = ((avail_with_ov + cfg.icon_gap.clamp(2.0, 10.0)) / slot_pitch)
                    .floor()
                    .max(0.0) as usize;
                (fit_ov.min(total_entries), true)
            };
            bar.visible_app_count = vis_count;
            bar.eff_icon_size = icon_sz;
            bar.eff_icon_gap = (slot_pitch - ctrl_sz.clamp(28.0, 42.0)).max(2.0);
            bar.slots.clear();
            bar.anim.sync_len_params(
                bar.entries.len(),
                cfg.dock_anim_preset,
                cfg.spring_response,
                cfg.spring_bounce,
            );

            let lane_end = if has_overflow { apps_bottom - 32.0 } else { apps_bottom };
            let apps_used_h = if vis_count > 0 {
                vis_count as f32 * slot_pitch - (slot_pitch - ctrl_sz.clamp(28.0, 42.0)).max(2.0)
            } else {
                0.0
            };
            let mut cy = match cfg.icon_align {
                IconAlign::Left => apps_top + slot_pitch * 0.5,
                IconAlign::Center => apps_top + ((lane_end - apps_top - apps_used_h).max(0.0)) * 0.5 + ctrl_sz.clamp(28.0, 42.0) * 0.5,
                IconAlign::Right => (lane_end - apps_used_h).max(apps_top) + ctrl_sz.clamp(28.0, 42.0) * 0.5,
            };

            let app_cx = bar_left + bar_w * 0.5;
            for _ in 0..vis_count {
                bar.slots.push(IconSlotLayout {
                    center_x: app_cx,
                    center_y: cy,
                    size: icon_sz,
                    hit_rect: RECT {
                        left: (bar_left + 2.0).round() as i32,
                        top: (cy - slot_pitch * 0.5).round() as i32,
                        right: (bar_left + bar_w - 2.0).round() as i32,
                        bottom: (cy + slot_pitch * 0.5).round() as i32,
                    },
                });
                cy += slot_pitch;
            }
            bar.apps_lane_clip_px = Some((
                (apps_top * sc).floor() as i32,
                (apps_bottom * sc).ceil() as i32,
            ));

            let dragged_idx = if bar.drag_active {
                bar.drag_from.filter(|&d| d < vis_count)
            } else {
                None
            };
            let generation = bar.surface.device_generation;
            let icons = app_icon_cache_for_bar(generation, &mut self.icons, &mut bar.recovered_icons, main_hwnd);
            let mut deferred_app_tooltip: Option<(String, f32, f32)> = None;

            for (i, entry) in bar.entries.iter().take(vis_count).enumerate() {
                let Some(slot) = bar.slots.get(i) else { continue };
                let plate_x = ctrl_x;
                let plate_w = ctrl_sz;
                let plate_h = ctrl_h;
                let plate_y = slot.center_y - plate_h * 0.5;
                if dragged_idx == Some(i) {
                    let slot_fill = if bar_ink.dark_backdrop {
                        Rgba::new(255, 255, 255, 0.07)
                    } else {
                        Rgba::new(0, 0, 0, 0.045)
                    };
                    bar.surface.fast_fill_round_rect(plate_x, plate_y, plate_w, plate_h, ctrl_r, slot_fill);
                    bar.surface.fast_stroke_round_rect(
                        plate_x + 0.5,
                        plate_y + 0.5,
                        plate_w - 1.0,
                        plate_h - 1.0,
                        ctrl_r,
                        1.0,
                        bar_ink.accent.with_alpha(0.32),
                    );
                    continue;
                }
                let is_hov = bar.hovered_slot == Some(i) && !bar.drag_active;
                let press_mul = if bar.pressed_slot == Some(i) && !bar.drag_active { 0.90 } else { 1.0 };
                let draw_sz = slot.size * press_mul;
                let alert_active = !entry.any_active && (entry.any_flashing || self.app_attention.contains(&entry.key));
                let motion = if !bar.drag_active {
                    self.app_attention.motion(&entry.key, now)
                } else {
                    Default::default()
                };
                let attention = AttentionFrame::for_taskbar(
                    icon_effect,
                    alert_style,
                    motion,
                    alert_active,
                    bar_ink.dark_backdrop,
                    anims_enabled,
                );
                if let Some((pstyle, active)) = resolve_app_slot_plate_style(
                    plate_style,
                    is_dock,
                    entry.any_active,
                    is_hov,
                    1.0,
                    false,
                ) {
                    draw_control_plate(&bar.surface, plate_x, plate_y, plate_w, plate_h, ctrl_r, pstyle, active);
                }
                if let Some(glow) = attention.glow_color {
                    draw_taskbar_attention_glow_vertical(
                        dc,
                        plate_x,
                        plate_y,
                        plate_w,
                        plate_h,
                        ctrl_r,
                        left_bar,
                        glow,
                    );
                }
                if attention.plate_fill.a > 0.0 {
                    bar.surface.fast_fill_round_rect(plate_x, plate_y, plate_w, plate_h, ctrl_r, attention.plate_fill);
                }
                if attention.plate_border.a > 0.0 {
                    bar.surface.fast_stroke_round_rect(
                        plate_x + 0.5,
                        plate_y + 0.5,
                        plate_w - 1.0,
                        plate_h - 1.0,
                        ctrl_r,
                        1.0,
                        attention.plate_border,
                    );
                }
                let (badge_right, badge_top) = if let Some(bmp) = icons.get_or_enqueue_for_generation(
                    generation,
                    &entry.key,
                    &entry.icon_source,
                    entry.icon_hwnd,
                ) {
                    let dst = app_icon_draw_rect_ex(slot.center_x, slot.center_y, draw_sz, draw_sz, sc, !bar.drag_active);
                    draw_bitmap_alpha(dc, &bmp, dst, attention.opacity);
                    (dst.right, dst.top)
                } else {
                    bar.surface.fast_fill_round_rect(
                        slot.center_x - draw_sz * 0.45,
                        slot.center_y - draw_sz * 0.45,
                        draw_sz * 0.9,
                        draw_sz * 0.9,
                        6.0,
                        pal.card_active,
                    );
                    (slot.center_x + draw_sz * 0.45, slot.center_y - draw_sz * 0.45)
                };
                if let Some(badge_col) = attention.badge_color {
                    draw_taskbar_attention_badge(
                        dc,
                        badge_right,
                        badge_top,
                        draw_sz,
                        badge_col,
                        bar_ink.dark_backdrop,
                        attention.pulse,
                    );
                }
                if entry.is_running() {
                    let alert_pill = (!entry.any_active).then_some(attention.pill_color).flatten();
                    let pill_col = if let Some(col) = alert_pill {
                        col
                    } else if entry.any_active {
                        bar_ink.accent
                    } else {
                        bar_ink.text_secondary.with_alpha(0.72)
                    };
                    let pill_h = if entry.any_active || alert_pill.is_some() {
                        if entry.windows.len() > 1 { 16.0 } else { 14.0 }
                    } else {
                        6.0
                    };
                    let pill_w = 2.5;
                    let pill_x = if left_bar {
                        plate_x + 1.5
                    } else {
                        plate_x + plate_w - 1.5 - pill_w
                    };
                    bar.surface.fast_fill_round_rect(
                        pill_x,
                        slot.center_y - pill_h * 0.5,
                        pill_w,
                        pill_h,
                        pill_w * 0.5,
                        pill_col,
                    );
                }
                if is_hov && (entry.windows.is_empty() || !cfg.show_thumbnails) {
                    let tip_lbl = entry
                        .windows
                        .iter()
                        .find(|w| w.is_active)
                        .or_else(|| entry.windows.first())
                        .map(|w| w.title.as_str())
                        .filter(|t| !t.is_empty())
                        .unwrap_or(entry.label.as_str());
                    deferred_app_tooltip = Some((tip_lbl.to_string(), slot.center_x, slot.center_y));
                }
            }

            if let Some(di) = dragged_idx {
                let entry = &bar.entries[di];
                let d_cy = bar.drag_cursor_lx;
                let dst = app_icon_draw_rect_ex(app_cx, d_cy, icon_sz * 1.08, icon_sz * 1.08, sc, false);
                if let Some(bmp) = icons.get_or_enqueue_for_generation(
                    generation,
                    &entry.key,
                    &entry.icon_source,
                    entry.icon_hwnd,
                ) {
                    draw_bitmap_alpha(dc, &bmp, dst, 0.96);
                }
            }

            if has_overflow {
                let over_slice = &bar.entries[vis_count..];
                let any_over_active = over_slice.iter().any(|e| e.any_active);
                let any_over_flashing = over_slice.iter().any(|e| e.any_flashing);
                let ob_y = (apps_bottom - 28.0).max(apps_top);
                bar.app_overflow_rect = HitRect::new(ctrl_x, ob_y, ctrl_sz, 26.0);
                let ov_lv = bar.control_anim.plate_level(BarControlKind::AppOverflow);
                let eff_ov_lv = if any_over_active { 1.0f32.max(ov_lv) } else { ov_lv };
                draw_control_plate_level(&bar.surface, ctrl_x, ob_y, ctrl_sz, 26.0, ctrl_r, plate_style, eff_ov_lv);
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
                    bar_ink.dark_backdrop,
                    anims_enabled,
                );
                if let Some(glow) = attention.glow_color {
                    draw_taskbar_attention_glow_vertical(dc, ctrl_x, ob_y, ctrl_sz, 26.0, ctrl_r, left_bar, glow);
                }
                if attention.plate_fill.a > 0.0 {
                    bar.surface.fast_fill_round_rect(ctrl_x, ob_y, ctrl_sz, 26.0, ctrl_r, attention.plate_fill);
                }
                if attention.plate_border.a > 0.0 {
                    bar.surface.fast_stroke_round_rect(
                        ctrl_x + 0.5,
                        ob_y + 0.5,
                        ctrl_sz - 1.0,
                        25.0,
                        ctrl_r,
                        1.0,
                        attention.plate_border,
                    );
                }
                bar.surface.fast_draw_text(
                    "\u{E712}",
                    &engine.fonts.icon_sm,
                    ctrl_x,
                    ob_y,
                    ctrl_sz,
                    26.0,
                    if app_overflow_open_here || any_over_active { bar_ink.accent } else { bar_ink.text_primary },
                );
                if let Some(badge_col) = attention.badge_color {
                    draw_taskbar_attention_badge(
                        dc,
                        ctrl_x + ctrl_sz - 4.0,
                        ob_y + 3.0,
                        20.0,
                        badge_col,
                        bar_ink.dark_backdrop,
                        attention.pulse,
                    );
                }
                if let Some(alert_col) = (!any_over_active).then_some(attention.pill_color).flatten() {
                    let pill_x = if left_bar { ctrl_x + 1.5 } else { ctrl_x + ctrl_sz - 4.0 };
                    bar.surface.fast_fill_round_rect(pill_x, ob_y + 7.0, 2.5, 12.0, 1.25, alert_col);
                } else if any_over_active {
                    let pill_x = if left_bar { ctrl_x + 1.5 } else { ctrl_x + ctrl_sz - 4.0 };
                    bar.surface.fast_fill_round_rect(pill_x, ob_y + 7.0, 2.5, 12.0, 1.25, bar_ink.accent);
                }
            }

            // Tooltip (rendered horizontally beside the vertical bar into inward overlay canvas)
            let tip_req: Option<(String, f32)> = if let Some((lbl, _, cy)) = deferred_app_tooltip {
                Some((lbl, cy))
            } else {
                let tip = match bar.hovered_control {
                    Some(BarControlKind::Start) => Some((bar.start_rect, s.start_tooltip.to_string())),
                    Some(BarControlKind::Search) => Some((bar.search_rect, s.search_tooltip.to_string())),
                    Some(BarControlKind::TaskView) => Some((bar.task_view_rect, s.task_view_tooltip.to_string())),
                    Some(BarControlKind::AppOverflow) => Some((bar.app_overflow_rect, if lang == Lang::ZhCn { "更多应用".to_string() } else { "More apps".to_string() })),
                    Some(BarControlKind::TrayOverflow) => Some((bar.tray_overflow_rect, s.tray_overflow_tooltip.to_string())),
                    Some(BarControlKind::ShowDesktop) => Some((bar.show_desktop_rect, s.show_desktop_tooltip.to_string())),
                    Some(BarControlKind::QuickSettings) => Some((bar.qs_capsule_rect, s.quick_settings_title.to_string())),
                    Some(BarControlKind::Clock) => Some((
                        bar.clock_rect,
                        if lang == Lang::ZhCn { "日期与时间".to_string() } else { "Date and time".to_string() },
                    )),
                    Some(BarControlKind::Notifications) => Some((
                        bar.notif_rect,
                        if lang == Lang::ZhCn { "通知中心".to_string() } else { "Notifications".to_string() },
                    )),
                    Some(BarControlKind::SysMonitor) => Some((bar.sys_monitor_rect, crate::taskbar::monitor::format_monitor_tooltip(sys, cfg, lang))),
                    _ => None,
                };
                tip.and_then(|(hr, lbl)| (hr.w > 0.0 && !lbl.is_empty()).then(|| (lbl, hr.y + hr.h * 0.5)))
            };
            if let Some((lbl, center_y)) = tip_req {
                let fmt = &engine.fonts.caption_bold;
                let max_tip_w = (log_w - bar_w - 16.0).clamp(48.0, 210.0);
                let measured = engine.measure_text_width(&lbl, fmt, (max_tip_w - 18.0).max(20.0), 22.0);
                let tw = (measured + 20.0).clamp(44.0, max_tip_w);
                let th = 26.0;
                let tx = if left_bar {
                    (bar_left + bar_w + 8.0).min((log_w - tw - 4.0).max(4.0))
                } else {
                    (bar_left - 8.0 - tw).max(4.0)
                };
                let ty_tip = (center_y - th * 0.5).clamp(4.0, (log_h - th - 4.0).max(4.0));
                crate::render::draw_soft_shadow(dc, tx, ty_tip, tw, th, 8.0, 0.42);
                bar.surface.fast_fill_round_rect(tx, ty_tip, tw, th, 8.0, pal.tooltip_bg);
                bar.surface.fast_stroke_round_rect(tx + 0.5, ty_tip + 0.5, tw - 1.0, th - 1.0, 7.5, 1.0, pal.border);
                bar.surface.fast_draw_text(&lbl, fmt, tx + 8.0, ty_tip, (tw - 16.0).max(12.0), th, pal.text_primary);
                let tip_rect = D2D_RECT_F {
                    left: tx,
                    top: ty_tip,
                    right: tx + tw,
                    bottom: ty_tip + th,
                };
                if let Some(r) = base_clip_rc.and_then(|brc| {
                    collect_protruding_rect(brc, tip_rect, 2.0, bar.scale, bar.ov_w, bar.ov_h)
                }) {
                    tooltip_protrusions.push(r);
                }
            }

            bar.draw_keyboard_focus(ctrl_x, ctrl_h, ctrl_r, &pal, &self.tray_promoted);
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
            sync_overlay_clip_region_for_bar(bar, cfg);

            let want_dock_h = if is_dock && cfg.dock_auto_width && !self.in_dock_resize {
                let apps_n = bar.entries.len();
                let apps_need = if apps_n == 0 {
                    0.0
                } else {
                    apps_n as f32 * slot_pitch
                };
                let margin = if self.keep_native_preview {
                    cfg.dock_margin.max(DOCK_SHADOW_PAD_LOG)
                } else {
                    cfg.dock_margin
                };
                let avail_h = (bar.layout_bounds.bottom - bar.layout_bounds.top) as f32 / bar.scale;
                let h_floor = if self.keep_native_preview { 1.0 } else { 280.0 };
                let max_h_log = (avail_h - margin * 2.0).max(h_floor);
                let min_h_log = 280.0_f32.min(max_h_log);
                let want_h = (top_used + apps_need + bottom_used + 16.0).clamp(min_h_log, max_h_log);
                if (want_h - bar_h).abs() >= 4.0 {
                    Some(want_h)
                } else {
                    None
                }
            } else {
                None
            };
            (want_dock_h, right_reserve_y_placeholder(apps_bottom))
        };
        let _ = right_reserve_y;

        if let Some((bx, by, bw, bh, tl, tw)) = proxy_geom {
            let (al, ar) = proxy_apps_px.unwrap_or((60, (bh - 120).max(80)));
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
                let entry_rects = || {
                    bar.tray_rects.iter().filter_map(|(r, ti)| {
                        self.tray_promoted
                            .get(*ti)
                            .map(|icon| (icon, Self::bar_tray_icon_screen_rect(bar, *r)))
                    })
                };
                if bar.tray_rects.len() != self.last_proxy_icon_rects.len()
                    || entry_rects()
                        .zip(&self.last_proxy_icon_rects)
                        .any(|((icon, rect), (key, previous))| icon.key != *key || rect != *previous)
                {
                    self.last_proxy_icon_rects.clear();
                    self.last_proxy_icon_rects
                        .extend(entry_rects().map(|(icon, rect)| (icon.key.clone(), rect)));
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
        if let Some(want_h) = want_dock_h {
            self.dock_auto_w_log.insert(idx, want_h);
            self.in_dock_resize = true;
            let cfg_clone = self.cfg.clone();
            self.reposition_bars_in_place_ex(&cfg_clone, false);
            self.in_dock_resize = false;
        }
    }
}

#[inline]
fn right_reserve_y_placeholder(v: f32) -> f32 {
    v
}
