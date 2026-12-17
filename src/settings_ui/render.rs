use super::*;

impl SettingsWindow {
    fn draw_undo_progress_bar(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        r: HitRect,
        radius: f32,
        progress: f32,
        paused: bool,
        dark: bool,
    ) {
        let frac = progress.clamp(0.0, 1.0);
        let bar_h = 2.0f32;
        let bar_y = r.y + r.h - bar_h - 0.5;
        let track_col = Rgba::new(34, 197, 94, if dark { 0.14 } else { 0.11 });
        let fill_col = if paused {
            if dark {
                Rgba::new(52, 211, 153, 0.94)
            } else {
                Rgba::new(22, 163, 74, 0.90)
            }
        } else if dark {
            Rgba::new(34, 197, 94, 0.76)
        } else {
            Rgba::new(22, 163, 74, 0.72)
        };
        let clip_rc = D2D_RECT_F {
            left: r.x,
            top: r.y,
            right: r.x + r.w,
            bottom: r.y + r.h,
        };
        let layer_pushed = unsafe {
            if let Some(geo) = crate::render::create_squircle_geometry(
                &engine.d2d_factory,
                r.x + 0.75,
                r.y + 0.75,
                (r.w - 1.5).max(1.0),
                (r.h - 1.5).max(1.0),
                (radius - 0.75).max(1.0),
            ) {
                let mut params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: clip_rc,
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
        if layer_pushed {
            fill_rect(dc, r.x, bar_y, r.w, bar_h, track_col);
            let fw = r.w * frac;
            if fw > 0.5 {
                fill_rect(dc, r.x, bar_y, fw, bar_h, fill_col);
            }
            unsafe {
                dc.PopLayer();
            }
        } else {
            let inset = (radius * 0.8).min(r.w * 0.25);
            let tw = (r.w - inset * 2.0).max(0.0);
            if tw > 1.0 {
                fill_round_rect(dc, r.x + inset, bar_y, tw, bar_h, 1.0, track_col);
                let fw = tw * frac;
                if fw > 0.5 {
                    fill_round_rect(dc, r.x + inset, bar_y, fw, bar_h, 1.0, fill_col);
                }
            }
        }
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config) {
        let req_w = self.w_px.max(1);
        let req_h = self.h_px.max(1);
        if self.surface.width != req_w || self.surface.height != req_h {
            let _ = self.surface.resize(req_w, req_h);
        }
        if self.surface.device_generation != self.surface_gen {
            self.surface_gen = self.surface.device_generation;
            self.icons.clear();
            self.ime_icons.clear();
            self.wallpaper_cache = None;
            self.invalidate_wallpaper_cache();
        }
        let pal = ThemePalette::from_config(cfg);
        let dark = cfg.is_dark();
        let fc = FluentColors::from_palette(&pal, dark);
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        RENDER_LANGUAGE.with(|c| c.set(lang));
        RENDER_DENSITY.with(|c| c.set(cfg.settings_density));
        let dm = ui_density();
        let drag_act = self.dragging_slider.clone();
        let hovered = if drag_act.is_some() { None } else { self.hovered };
        let pressed = if drag_act.is_some() { None } else { self.pressed };
        let dragging_slider = drag_act.as_ref();
        let recording = self.recording;
        let curve_play_t = self.curve_play_t;
        let popup_val = if self.popup_demo_active {
            Some(self.popup_demo_spring.value)
        } else {
            None
        };
        let active_dim_hint = self.active_dim_hint;
        let detail_zoom = self.detail_zoom;
        let preview_scales = self.preview_scales.clone();
        let preview_bounces = self.preview_bounces.clone();
        let preview_hover_phase = self.preview_hover_phase_sec;
        let preview_hover_int = self.preview_hover_intensity.clone();
        let display_hz = self.display_hz;
        let tab = self.tab;
        let wf = self.w_log as f32;
        let hf = self.h_log as f32;

        let has_preview = self.tab_has_preview(tab);
        let insp_w = Self::compute_inspector_w(wf, has_preview);
        let wide_split = insp_w > 0.0;
        let target_nav_w = self.navigation_layout.width(wf, insp_w);
        if !self.ui_anim.nav_width_inited
            || self.navigation_resize.is_some()
            || !cfg.animations_enabled
        {
            self.ui_anim.nav_width.snap(target_nav_w);
            self.ui_anim.nav_width_inited = true;
        } else {
            self.ui_anim.nav_width.set_target(target_nav_w);
        }
        let nav_w = self.ui_anim.nav_width.value;
        let compact_nav = nav_w < 100.0;
        let nav_label_alpha = ((nav_w - NAV_COLLAPSED_W - 24.0) / 76.0).clamp(0.0, 1.0);
        let center_x = nav_w;
        let center_w = (wf - nav_w - insp_w).max(120.0);
        let insp_x = wf - insp_w;

        let mut next_preview_zone: Option<HitRect> = None;
        let mut next_preview_origin_x = self.preview_origin_x;
        let mut next_preview_pitch = self.preview_pitch;
        let mut next_preview_count = self.preview_icon_count;

        self.hits.clear();
        let flash_saved = self
            .saved_flash_until
            .map(|u| Instant::now() < u)
            .unwrap_or(false);
        let copied_diag_flash = self
            .copied_diag_until
            .map(|u| Instant::now() < u)
            .unwrap_or(false);
        let update_snap = self
            .update_status
            .lock()
            .map(|g| g.clone())
            .unwrap_or(UpdateStatus::NotConfigured);
        let has_update_badge = matches!(
            update_snap,
            UpdateStatus::Available { .. } | UpdateStatus::Ready { .. }
        );
        let pending_close = self.pending_close_confirm;
        let running_exes = self.running_exes.clone();
        let taskbar_drawings = self.taskbar_drawings.clone();
        let open_combo = self.open_combo;
        let live_sys = Arc::clone(&self.live_sys);
        let mut pending_combo: Option<OpenComboMenu> = None;
        let reorder_drag = self.reorder_drag;
        self.reorder_list_meta = None;
        let monitors = self.monitors_cache.clone();
        let def_cfg = self.default_cfg.clone();

        if has_preview {
            self.ensure_wallpaper_loaded();
        }
        let wp_snap = self.wallpaper_cache.clone();
        self.surface.begin_draw(self.scale);
        let _factory_guard = D2dFactoryGuard::enter(&engine.d2d_factory);
        let dc = &self.surface.dc;

        // 1. Clean Native Flush 3-Column SplitView Chrome (Header + Left Nav Rail + Canvas + Right Inspector Rail)
        fill_rect(dc, 0.0, 0.0, wf, hf, fc.canvas_bg);
        fill_rect(dc, 0.0, 0.0, wf, HEADER_H, fc.header_bg);
        fill_rect(dc, 0.0, HEADER_H - 1.0, wf, 1.0, fc.divider);

        let rail_h = (hf - HEADER_H).max(1.0);
        fill_rect(dc, 0.0, HEADER_H, nav_w, rail_h, fc.nav_bg);
        fill_rect(dc, (nav_w - 1.0).max(0.0), HEADER_H, 1.0, rail_h, fc.divider);
        if self.nav_divider_hovered || self.navigation_resize.is_some() {
            let grab_h = 40.0f32.min(rail_h * 0.5);
            let grab_y = HEADER_H + (rail_h - grab_h) * 0.5;
            fill_round_rect(
                dc,
                (nav_w - 1.5).max(0.0),
                grab_y,
                2.5,
                grab_h,
                1.25,
                fc.accent.with_alpha(0.75),
            );
        }
        if wide_split {
            fill_rect(dc, insp_x, HEADER_H, insp_w, rail_h, fc.inspector_bg);
            fill_rect(dc, insp_x, HEADER_H, 1.0, rail_h, fc.divider);
        }

        // 2. Title Bar (Nav Toggle + App Icon + Title Left | Draft Actions + Fluent Caption Buttons Right)
        const MIN_DRAG_W: f32 = 48.0;
        let can_toggle_nav = wf >= NAV_EXPAND_MIN_WINDOW_W;
        let mut nav_tog_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
        let logo_x = if can_toggle_nav {
            let r_nav_tog = HitRect::new(8.0, 9.0, 32.0, 32.0);
            let st_nt = Self::item_state(self.hits.len(), hovered, pressed, false);
            if st_nt != ControlVisualState::Rest {
                fill_squircle_ctx(
                    dc,
                    r_nav_tog.x,
                    r_nav_tog.y,
                    r_nav_tog.w,
                    r_nav_tog.h,
                    9.0,
                    if st_nt == ControlVisualState::Pressed {
                        fc.ctrl_pressed
                    } else {
                        fc.nav_hover
                    },
                );
            }
            draw_text(
                dc,
                "\u{E700}",
                &engine.fonts.icon_md,
                r_nav_tog.x,
                r_nav_tog.y,
                r_nav_tog.w,
                r_nav_tog.h,
                fc.ink_primary,
            );
            nav_tog_rect = r_nav_tog;
            self.hits.push(HitItem {
                semantics: None,
                rect: r_nav_tog,
                act: SettingAct::ToggleNavCollapse,
                is_slider: false,
            });
            46.0
        } else {
            16.0
        };
        crate::render::draw_batten_logo(dc, logo_x, 12.0, 26.0);
        let title_x = logo_x + 34.0;

        let cap_w = 46.0;
        let r_close = HitRect::new(wf - cap_w, 0.0, cap_w, HEADER_H - 1.0);
        let r_max = HitRect::new(r_close.x - cap_w, 0.0, cap_w, HEADER_H - 1.0);
        let r_min = HitRect::new(r_max.x - cap_w, 0.0, cap_w, HEADER_H - 1.0);
        let pill_y = 10.0;
        let pill_h = 30.0;

        let mut left_btn_edge = r_min.x - 10.0;
        let mut err_shown_in_header = false;
        if let Some(ref err_txt) = self.save_error_msg {
            let ew = (engine.measure_text_width(err_txt, &engine.fonts.caption_bold_left, 240.0, 22.0) + 20.0)
                .clamp(96.0, 248.0);
            if left_btn_edge - ew >= MIN_DRAG_W + 60.0 {
                let ex = left_btn_edge - ew;
                fill_squircle_ctx(
                    dc,
                    ex,
                    pill_y + 2.0,
                    ew,
                    26.0,
                    9.0,
                    fc.danger.with_alpha(if dark { 0.22 } else { 0.14 }),
                );
                draw_text(
                    dc,
                    err_txt,
                    &engine.fonts.caption_bold_left,
                    ex + 10.0,
                    pill_y + 2.0,
                    ew - 16.0,
                    26.0,
                    fc.danger,
                );
                left_btn_edge = ex - 8.0;
                err_shown_in_header = true;
            }
        }
        if self.save_error_msg.is_some() {
            let save_w = (engine.measure_text_width(s.btn_retry_save, &engine.fonts.caption_bold_center, 120.0, 24.0) + 28.0)
                .clamp(76.0, 124.0);
            if left_btn_edge - save_w >= MIN_DRAG_W {
                let r_save = HitRect::new(left_btn_edge - save_w, pill_y, save_w, pill_h);
                let st_save = Self::item_state(self.hits.len(), hovered, pressed, false);
                let save_bg = match st_save {
                    ControlVisualState::Hover => Rgba::lerp(fc.accent, Rgba::new(255, 255, 255, 1.0), 0.10),
                    ControlVisualState::Pressed => Rgba::lerp(fc.accent, Rgba::new(0, 0, 0, 1.0), 0.12),
                    _ => fc.accent,
                };
                fill_squircle_ctx(dc, r_save.x, r_save.y, r_save.w, r_save.h, 9.0, save_bg);
                draw_text(
                    dc,
                    s.btn_retry_save,
                    &engine.fonts.caption_bold_center,
                    r_save.x,
                    r_save.y,
                    r_save.w,
                    r_save.h,
                    fc.accent_text,
                );
                self.hits.push(HitItem {
                    semantics: None,
                    rect: r_save,
                    act: SettingAct::SaveDraft,
                    is_slider: false,
                });
                left_btn_edge = r_save.x - 8.0;
            }
        }
        {
            self.undo_pill_rect = None;
            let undo_toast_active = self.is_undo_toast_visible();
            let undo_progress = self.undo_toast_progress();
            let mut handled_undo_pill = false;
            if undo_toast_active && self.save_error_msg.is_none() {
                let status_txt = s.autosaved_flash;
                let status_seg_w = (engine.measure_text_width(status_txt, &engine.fonts.caption_left, 160.0, 24.0) + 32.0)
                    .clamp(76.0, 148.0);
                let undo_seg_w = (engine.measure_text_width(s.btn_undo, &engine.fonts.caption_bold_left, 100.0, 24.0) + 39.0)
                    .clamp(58.0, 106.0);
                let compound_w = status_seg_w + 1.0 + undo_seg_w;
                if left_btn_edge - compound_w >= 140.0 {
                    let pill_rect = HitRect::new(left_btn_edge - compound_w, pill_y, compound_w, pill_h);
                    self.undo_pill_rect = Some(pill_rect);
                    let undo_btn_rect = HitRect::new(
                        pill_rect.x + status_seg_w + 3.0,
                        pill_rect.y + 2.0,
                        (undo_seg_w - 5.0).max(24.0),
                        pill_rect.h - 5.0,
                    );
                    let st_u = Self::item_state(self.hits.len(), hovered, pressed, false);
                    fill_squircle_ctx(dc, pill_rect.x, pill_rect.y, pill_rect.w, pill_rect.h, 10.0, fc.ctrl_bg);
                    fill_squircle_ctx(
                        dc,
                        pill_rect.x,
                        pill_rect.y,
                        pill_rect.w,
                        pill_rect.h,
                        10.0,
                        Rgba::new(34, 197, 94, if dark { 0.09 } else { 0.065 }),
                    );
                    if dark {
                        fill_squircle_top_sheen_ctx(dc, pill_rect.x, pill_rect.y, pill_rect.w, pill_rect.h, 10.0, 0.06);
                    }
                    fill_round_rect(
                        dc,
                        pill_rect.x + 10.0,
                        pill_rect.y + 11.5,
                        6.0,
                        6.0,
                        3.0,
                        Rgba::new(34, 197, 94, if self.autosave_pending { 0.72 } else { 0.96 }),
                    );
                    draw_text(
                        dc,
                        status_txt,
                        &engine.fonts.caption_left,
                        pill_rect.x + 21.0,
                        pill_rect.y - 0.5,
                        (status_seg_w - 28.0).max(20.0),
                        pill_rect.h - 1.0,
                        if dark {
                            Rgba::new(134, 239, 172, 0.96)
                        } else {
                            Rgba::new(21, 128, 61, 0.96)
                        },
                    );
                    fill_rect(dc, pill_rect.x + status_seg_w, pill_rect.y + 7.5, 1.0, 14.0, fc.divider);
                    if st_u != ControlVisualState::Rest {
                        let act_bg = if st_u == ControlVisualState::Pressed {
                            fc.ctrl_pressed
                        } else if dark {
                            Rgba::new(255, 255, 255, 0.10)
                        } else {
                            Rgba::new(15, 23, 42, 0.065)
                        };
                        fill_squircle_ctx(
                            dc,
                            undo_btn_rect.x,
                            undo_btn_rect.y,
                            undo_btn_rect.w,
                            undo_btn_rect.h,
                            7.0,
                            act_bg,
                        );
                    }
                    draw_text(
                        dc,
                        "\u{E7A7}",
                        &engine.fonts.icon_xs,
                        undo_btn_rect.x + 7.0,
                        pill_rect.y - 0.5,
                        13.0,
                        pill_rect.h - 1.0,
                        fc.ink_primary,
                    );
                    draw_text(
                        dc,
                        s.btn_undo,
                        &engine.fonts.caption_bold_left,
                        undo_btn_rect.x + 23.0,
                        pill_rect.y - 0.5,
                        (undo_btn_rect.w - 28.0).max(20.0),
                        pill_rect.h - 1.0,
                        fc.ink_primary,
                    );
                    Self::draw_undo_progress_bar(
                        engine,
                        dc,
                        pill_rect,
                        10.0,
                        undo_progress,
                        self.undo_toast_paused,
                        dark,
                    );
                    stroke_squircle_ctx(
                        dc,
                        pill_rect.x + 0.5,
                        pill_rect.y + 0.5,
                        (pill_rect.w - 1.0).max(1.0),
                        (pill_rect.h - 1.0).max(1.0),
                        9.5,
                        1.0,
                        if self.undo_toast_paused {
                            Rgba::new(34, 197, 94, if dark { 0.38 } else { 0.34 })
                        } else {
                            fc.ctrl_border
                        },
                    );
                    self.hits.push(HitItem {
                        semantics: Some((s.btn_undo.to_owned(), Role::Button)),
                        rect: undo_btn_rect,
                        act: SettingAct::Undo,
                        is_slider: false,
                    });
                    left_btn_edge = pill_rect.x - 8.0;
                    handled_undo_pill = true;
                }
            }
            if undo_toast_active && !handled_undo_pill {
                let txt_w = engine.measure_text_width(s.btn_undo, &engine.fonts.caption_bold_left, 100.0, 24.0);
                let uw = (txt_w + 40.0).clamp(72.0, 118.0);
                if left_btn_edge - uw >= MIN_DRAG_W {
                    let r_u = HitRect::new(left_btn_edge - uw, pill_y, uw, pill_h);
                    self.undo_pill_rect = Some(r_u);
                    let st_u = Self::item_state(self.hits.len(), hovered, pressed, false);
                    let bg = match st_u {
                        ControlVisualState::Hover => fc.ctrl_hover,
                        ControlVisualState::Pressed | ControlVisualState::Dragging => fc.ctrl_pressed,
                        _ => fc.ctrl_bg,
                    };
                    fill_squircle_ctx(dc, r_u.x, r_u.y, r_u.w, r_u.h, 10.0, bg);
                    if dark && st_u != ControlVisualState::Pressed {
                        fill_squircle_top_sheen_ctx(dc, r_u.x, r_u.y, r_u.w, r_u.h, 10.0, 0.08);
                    }
                    draw_text(
                        dc,
                        "\u{E7A7}",
                        &engine.fonts.icon_xs,
                        r_u.x + 11.0,
                        r_u.y - 0.5,
                        14.0,
                        r_u.h - 1.0,
                        fc.ink_primary,
                    );
                    draw_text(
                        dc,
                        s.btn_undo,
                        &engine.fonts.caption_bold_left,
                        r_u.x + 28.0,
                        r_u.y - 0.5,
                        (r_u.w - 36.0).max(20.0),
                        r_u.h - 1.0,
                        fc.ink_primary,
                    );
                    Self::draw_undo_progress_bar(
                        engine,
                        dc,
                        r_u,
                        10.0,
                        undo_progress,
                        self.undo_toast_paused,
                        dark,
                    );
                    stroke_squircle_ctx(
                        dc,
                        r_u.x + 0.5,
                        r_u.y + 0.5,
                        (r_u.w - 1.0).max(1.0),
                        (r_u.h - 1.0).max(1.0),
                        9.5,
                        1.0,
                        if self.undo_toast_paused {
                            Rgba::new(34, 197, 94, if dark { 0.38 } else { 0.34 })
                        } else {
                            fc.ctrl_border
                        },
                    );
                    self.hits.push(HitItem {
                        semantics: Some((s.btn_undo.to_owned(), Role::Button)),
                        rect: r_u,
                        act: SettingAct::Undo,
                        is_slider: false,
                    });
                    left_btn_edge = r_u.x - 8.0;
                }
            } else if !undo_toast_active {
                let badge_txt = if flash_saved {
                    s.autosaved_flash
                } else {
                    s.live_apply_badge
                };
                let badge_w = (engine.measure_text_width(badge_txt, &engine.fonts.caption_left, 200.0, 24.0) + 28.0)
                    .clamp(92.0, 204.0);
                if left_btn_edge - badge_w >= 140.0 {
                    let bx = left_btn_edge - badge_w;
                    if flash_saved {
                        fill_squircle_ctx(
                            dc,
                            bx,
                            pill_y + 2.0,
                            badge_w,
                            26.0,
                            13.0,
                            Rgba::new(34, 197, 94, if dark { 0.16 } else { 0.11 }),
                        );
                    }
                    fill_round_rect(dc, bx + 9.0, pill_y + 12.0, 6.0, 6.0, 3.0, Rgba::new(34, 197, 94, 0.95));
                    draw_text(
                        dc,
                        badge_txt,
                        &engine.fonts.caption_left,
                        bx + 19.0,
                        pill_y + 2.0,
                        badge_w - 24.0,
                        26.0,
                        if flash_saved {
                            if dark { Rgba::new(134, 239, 172, 0.96) } else { Rgba::new(21, 128, 61, 0.96) }
                        } else {
                            fc.ink_secondary.with_alpha(if dark { 0.62 } else { 0.56 })
                        },
                    );
                    left_btn_edge = bx - 8.0;
                }
            }
        }

        if left_btn_edge >= title_x + 36.0 {
            draw_text(
                dc,
                "Batten",
                &engine.fonts.body_bold_left,
                title_x,
                0.0,
                (left_btn_edge - title_x - 4.0).clamp(24.0, 150.0),
                HEADER_H,
                fc.ink_primary,
            );
        }

        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WndUd;
            if !ptr.is_null() {
                (*ptr).hdr_drag_max_x.set(left_btn_edge.max(MIN_DRAG_W.min(r_min.x)));
                (*ptr).nav_tog_rect.set(nav_tog_rect);
                (*ptr).max_btn_rect.set(r_max);
            }
        }

        for (btn_rect, glyph, act, is_close) in [
            (r_min, "\u{E921}", SettingAct::Minimize, false),
            (
                r_max,
                if self.maximized { "\u{E923}" } else { "\u{E922}" },
                SettingAct::ToggleMaximize,
                false,
            ),
            (r_close, "\u{E8BB}", SettingAct::Close, true),
        ] {
            let st_cap = Self::item_state(self.hits.len(), hovered, pressed, false);
            if st_cap != ControlVisualState::Rest {
                let bg = if is_close {
                    if st_cap == ControlVisualState::Pressed {
                        Rgba::new(196, 43, 28, 0.85)
                    } else {
                        Rgba::new(196, 43, 28, 1.0)
                    }
                } else if st_cap == ControlVisualState::Pressed {
                    fc.ctrl_pressed
                } else {
                    fc.nav_hover
                };
                fill_squircle_ctx(
                    dc,
                    btn_rect.x + 3.0,
                    btn_rect.y + 5.0,
                    (btn_rect.w - 6.0).max(8.0),
                    (btn_rect.h - 10.0).max(8.0),
                    8.0,
                    bg,
                );
            }
            let fg = if st_cap != ControlVisualState::Rest && is_close {
                Rgba::new(255, 255, 255, 0.98)
            } else {
                fc.ink_primary
            };
            draw_text(
                dc,
                glyph,
                &engine.fonts.icon_xs,
                btn_rect.x,
                btn_rect.y,
                btn_rect.w,
                btn_rect.h,
                fg,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: btn_rect,
                act,
                is_slider: false,
            });
        }

        // 3. Left WinUI 3 NavigationView Rail (subtle tile + 3x16 vertical accent pill)
        let nav_items: [(SettingsTab, &str, &str, bool); 17] = [
            (SettingsTab::Material, "\u{E790}", s.tab_material, false),
            (SettingsTab::Shape, "\u{E8A1}", s.tab_shape, false),
            (SettingsTab::Taskbar, "\u{E945}", s.tab_taskbar, false),
            (SettingsTab::StartMenu, "\u{E71D}", s.tab_start_menu, false),
            (SettingsTab::Tray, "\u{E70E}", s.tab_tray_nav, false),
            (SettingsTab::QuickSettings, "\u{E713}", s.tab_quick_settings, false),
            (SettingsTab::Clock, "\u{E823}", s.tab_clock, false),
            (SettingsTab::Notifications, "\u{EA8F}", s.tab_notifications, false),
            (SettingsTab::Monitor, "\u{E9D9}", s.tab_monitor, false),
            (SettingsTab::Ime, "\u{E775}", s.tab_ime, false),
            (SettingsTab::Interaction, "\u{E962}", s.tab_interaction, false),
            (SettingsTab::AutoHide, "\u{E740}", s.tab_autohide, false),
            (SettingsTab::MultiMonitor, "\u{E7F4}", s.tab_displays, false),
            (SettingsTab::Hotkeys, "\u{E765}", s.tab_hotkeys, false),
            (SettingsTab::System, "\u{E770}", s.tab_system, false),
            (SettingsTab::Updates, "\u{E895}", s.tab_updates, false),
            (SettingsTab::About, "\u{E946}", s.tab_about, false),
        ];

        let (nav_list_top, nav_list_bottom) = Self::navigation_viewport(hf, compact_nav);
        self.search_box_rect = None;
        if compact_nav {
            let r_s = HitRect::new(4.0, HEADER_H + 4.0, (nav_w - 8.0).max(16.0), 30.0);
            self.search_box_rect = Some(r_s);
            let st_s = Self::item_state(self.hits.len(), hovered, pressed, false);
            if st_s != ControlVisualState::Rest {
                fill_squircle_ctx(
                    dc,
                    r_s.x,
                    r_s.y,
                    r_s.w,
                    r_s.h,
                    9.0,
                    if st_s == ControlVisualState::Pressed {
                        fc.ctrl_pressed
                    } else {
                        fc.nav_hover
                    },
                );
            }
            draw_text(
                dc,
                "\u{E721}",
                &engine.fonts.icon_sm,
                r_s.x,
                r_s.y,
                r_s.w,
                r_s.h,
                if self.search_focused { fc.accent } else { fc.ink_secondary },
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: r_s,
                act: SettingAct::FocusSettingsSearch,
                is_slider: false,
            });
        } else {
            let r_sb = HitRect::new(12.0, HEADER_H + 10.0, (nav_w - 24.0).max(48.0), 32.0);
            self.search_box_rect = Some(r_sb);
            let st_sb = Self::item_state(self.hits.len(), hovered, pressed, false);
            let sb_bg = if self.search_focused || st_sb == ControlVisualState::Hover {
                fc.ctrl_hover
            } else if fc.dark {
                Rgba::new(255, 255, 255, 0.07)
            } else {
                Rgba::new(255, 255, 255, 0.72)
            };
            fill_squircle_ctx(dc, r_sb.x, r_sb.y, r_sb.w, r_sb.h, 8.0, sb_bg);
            stroke_squircle_ctx(
                dc,
                r_sb.x + 0.5,
                r_sb.y + 0.5,
                (r_sb.w - 1.0).max(1.0),
                (r_sb.h - 1.0).max(1.0),
                7.5,
                if self.search_focused { 1.5 } else { 1.0 },
                if self.search_focused {
                    fc.accent
                } else {
                    fc.card_border
                },
            );
            draw_text(
                dc,
                "\u{E721}",
                &engine.fonts.icon_xs,
                r_sb.x + 8.0,
                r_sb.y,
                16.0,
                r_sb.h,
                if self.search_focused { fc.accent } else { fc.ink_secondary },
            );
            let has_q = !self.search_query.is_empty();
            let ph = if lang == Lang::ZhCn {
                "搜索设置 (Ctrl+F)"
            } else {
                "Find a setting (Ctrl+F)"
            };
            let disp = if !has_q && !self.search_focused {
                ph.to_string()
            } else if self.search_focused {
                format!("{}|", self.search_query)
            } else {
                self.search_query.clone()
            };
            let text_right_pad = if has_q { 30.0 } else { 10.0 };
            draw_text(
                dc,
                &disp,
                &engine.fonts.caption_left,
                r_sb.x + 28.0,
                r_sb.y,
                (r_sb.w - 28.0 - text_right_pad).max(16.0),
                r_sb.h,
                if !has_q && !self.search_focused {
                    fc.ink_secondary
                } else {
                    fc.ink_primary
                },
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: r_sb,
                act: SettingAct::FocusSettingsSearch,
                is_slider: false,
            });
            if has_q {
                let r_clr = HitRect::new(r_sb.x + r_sb.w - 26.0, r_sb.y + 3.0, 24.0, 26.0);
                let st_c = Self::item_state(self.hits.len(), hovered, pressed, false);
                if st_c != ControlVisualState::Rest {
                    fill_round_rect(
                        dc,
                        r_clr.x,
                        r_clr.y,
                        r_clr.w,
                        r_clr.h,
                        4.0,
                        if st_c == ControlVisualState::Pressed {
                            fc.ctrl_pressed
                        } else {
                            fc.nav_hover
                        },
                    );
                }
                draw_text(
                    dc,
                    "\u{E711}",
                    &engine.fonts.icon_xs,
                    r_clr.x,
                    r_clr.y,
                    r_clr.w,
                    r_clr.h,
                    fc.ink_secondary,
                );
                self.hits.push(HitItem {
                    semantics: None,
                    rect: r_clr,
                    act: SettingAct::ClearSettingsSearch,
                    is_slider: false,
                });
            }
        }

        let nav_section_hdr = |idx: usize| -> Option<&'static str> {
            match idx {
                0 => Some(s.nav_grp_appearance),
                3 => Some(s.nav_grp_modules),
                10 => Some(s.nav_grp_behavior_sys),
                14 => Some(s.nav_grp_app),
                _ => None,
            }
        };
        let nav_total_h = nav_items
            .iter()
            .enumerate()
            .fold(8.0f32, |acc, (idx, &(_, _, _, sub))| {
                let div = if idx == 3 || idx == 10 || idx == 14 { dm.nav_div_h } else { 0.0 };
                let hdr_h = if !compact_nav && nav_section_hdr(idx).is_some() {
                    dm.nav_hdr_h
                } else {
                    0.0
                };
                let h_item = if compact_nav {
                    26.0
                } else if sub {
                    dm.nav_sub_h
                } else {
                    dm.nav_item_h
                };
                acc + div + hdr_h + h_item + dm.nav_item_gap
            });
        let nav_view_h = (nav_list_bottom - nav_list_top).max(1.0);
        self.nav_content_h = nav_total_h;
        self.nav_scroll_y = self
            .nav_scroll_y
            .clamp(0.0, (nav_total_h - nav_view_h).max(0.0));
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 0.0,
                    top: nav_list_top,
                    right: (nav_w - 1.0).max(1.0),
                    bottom: nav_list_bottom,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let mut ny = nav_list_top + 4.0 - self.nav_scroll_y;
        let mut active_nav_rect: Option<HitRect> = None;
        for (idx, (tb, icon, label, sub)) in nav_items.into_iter().enumerate() {
            if idx == 3 || idx == 10 || idx == 14 {
                let pad_d = if compact_nav { 8.0 } else { 14.0 };
                fill_rect(dc, pad_d, ny + dm.nav_div_h * 0.4, (nav_w - pad_d * 2.0).max(8.0), 1.0, fc.divider);
                ny += dm.nav_div_h;
            }
            if !compact_nav {
                if let Some(hdr) = nav_section_hdr(idx) {
                    if nav_label_alpha > 0.01 {
                        draw_text(
                            dc,
                            hdr,
                            &engine.fonts.caption_bold_left,
                            14.0,
                            ny + (dm.nav_hdr_h - 18.0) * 0.5,
                            (nav_w - 24.0).max(20.0),
                            18.0,
                            fc.ink_secondary.with_alpha(0.75 * nav_label_alpha),
                        );
                    }
                    ny += dm.nav_hdr_h;
                }
            }
            let h_item = if compact_nav {
                26.0
            } else if sub {
                dm.nav_sub_h
            } else {
                dm.nav_item_h
            };
            let pad_x = if compact_nav { 6.0 } else { 10.0 };
            let r = HitRect::new(pad_x, ny, (nav_w - pad_x * 2.0).max(16.0), h_item);
            let active = tab == tb;
            let st_nav = Self::item_state(self.hits.len(), hovered, pressed, false);
            if active {
                let bg = if st_nav == ControlVisualState::Hover {
                    fc.card_hover
                } else {
                    fc.nav_selected
                };
                fill_squircle_ctx(dc, r.x, r.y, r.w, r.h, 8.0, bg);
                stroke_squircle_ctx(
                    dc,
                    r.x + 0.5,
                    r.y + 0.5,
                    (r.w - 1.0).max(1.0),
                    (r.h - 1.0).max(1.0),
                    7.5,
                    1.0,
                    fc.ctrl_border,
                );
                active_nav_rect = Some(r);
            } else if st_nav == ControlVisualState::Hover {
                fill_squircle_ctx(dc, r.x, r.y, r.w, r.h, 8.0, fc.nav_hover);
            } else if st_nav == ControlVisualState::Pressed {
                fill_squircle_ctx(dc, r.x, r.y, r.w, r.h, 8.0, fc.ctrl_pressed);
            }
            let fg_ic = if active {
                fc.accent
            } else {
                fc.ink_primary.with_alpha(if fc.dark { 0.78 } else { 0.76 })
            };
            let show_upd_dot = tb == SettingsTab::Updates && has_update_badge;
            if compact_nav {
                let ix = r.x + ((r.w - 20.0) * 0.5).max(2.0);
                draw_text(dc, icon, &engine.fonts.icon_md, ix, r.y, 20.0, r.h, fg_ic);
                if show_upd_dot {
                    fill_round_rect(dc, ix + 15.0, r.y + 4.0, 6.0, 6.0, 3.0, Rgba::new(34, 197, 94, 1.0));
                }
            } else {
                let ix = if sub { r.x + 16.0 } else { r.x + 11.0 };
                let fg_lb = fc.ink_primary.with_alpha(fc.ink_primary.a * nav_label_alpha);
                draw_text(dc, icon, &engine.fonts.icon_md, ix, r.y, 20.0, r.h, fg_ic);
                if nav_label_alpha > 0.01 {
                    draw_text(
                        dc,
                        label,
                        if active {
                            &engine.fonts.body_bold_left
                        } else {
                            &engine.fonts.body_left
                        },
                        ix + 28.0,
                        r.y,
                        (r.w - (ix - r.x) - if show_upd_dot { 44.0 } else { 32.0 }).max(12.0),
                        r.h,
                        fg_lb,
                    );
                }
                if show_upd_dot && nav_label_alpha > 0.25 {
                    fill_round_rect(
                        dc,
                        r.x + r.w - 14.0,
                        r.y + (r.h - 6.0) * 0.5,
                        6.0,
                        6.0,
                        3.0,
                        Rgba::new(34, 197, 94, nav_label_alpha),
                    );
                }
            }
            let vis_top = r.y.max(nav_list_top);
            let vis_bot = (r.y + r.h).min(nav_list_bottom);
            if vis_bot - vis_top >= 8.0 {
                self.hits.push(HitItem {
                    semantics: None,
                    rect: HitRect::new(r.x, vis_top, r.w, vis_bot - vis_top),
                    act: SettingAct::Tab(tb),
                    is_slider: false,
                });
            }
            ny += h_item + dm.nav_item_gap;
        }
        let nav_scroll_dy = self.nav_scroll_y - self.ui_anim.last_nav_scroll_y;
        self.ui_anim.last_nav_scroll_y = self.nav_scroll_y;
        if nav_scroll_dy.abs() > 0.01 && self.ui_anim.nav_indicator_inited {
            self.ui_anim.nav_indicator_y.value -= nav_scroll_dy;
            self.ui_anim.nav_indicator_y.target -= nav_scroll_dy;
        }
        if let Some(ar) = active_nav_rect {
            let base_ih = 16.0f32.min((ar.h - 8.0).max(10.0));
            let target_cy = ar.y + ar.h * 0.5;
            if !self.ui_anim.nav_indicator_inited || !cfg.animations_enabled {
                self.ui_anim.nav_indicator_y.snap(target_cy);
                self.ui_anim.nav_indicator_h.snap(base_ih);
                self.ui_anim.nav_indicator_inited = true;
            } else {
                self.ui_anim.nav_indicator_y.set_target(target_cy);
                self.ui_anim.nav_indicator_h.set_target(base_ih);
            }
        }
        unsafe {
            dc.PopAxisAlignedClip();
        }
        if self.nav_content_h > nav_view_h {
            let max_s = (self.nav_content_h - nav_view_h).max(1.0);
            let sb_max = (nav_view_h - 10.0).max(4.0);
            let sb_h = ((nav_view_h / self.nav_content_h) * nav_view_h).clamp(24.0f32.min(sb_max), sb_max);
            let sb_y = nav_list_top + (self.nav_scroll_y / max_s) * (nav_view_h - sb_h);
            let sb_x = (nav_w - 5.5).max(2.0);
            fill_round_rect(
                dc,
                sb_x,
                sb_y,
                3.0,
                sb_h,
                1.5,
                fc.pill_bg.with_alpha(fc.pill_bg.a * 0.85),
            );
        }

        // 4. Center Workspace Stage & Page Body
        let close_layout: Option<CloseConfirmLayout> = if pending_close {
            let cancel_w = (engine.measure_text_width(
                if lang == Lang::ZhCn { "取消" } else { "Cancel" },
                &engine.fonts.caption_bold_center,
                100.0,
                22.0,
            ) + 22.0)
                .clamp(58.0, 90.0);
            let discard_w = (engine.measure_text_width(
                s.draft_discard_close,
                &engine.fonts.caption_bold_center,
                140.0,
                22.0,
            ) + 22.0)
                .clamp(82.0, 130.0);
            let save_w = (engine.measure_text_width(
                s.draft_save_close,
                &engine.fonts.caption_bold_center,
                140.0,
                22.0,
            ) + 22.0)
                .clamp(86.0, 136.0);
            let prompt_single_w = engine.measure_text_width(
                s.draft_close_prompt,
                &engine.fonts.caption_bold_left,
                600.0,
                22.0,
            );
            let prompt_wrapped_h = engine.measure_text_height(
                s.draft_close_prompt,
                &engine.fonts.caption_bold_wrap,
                Self::close_confirm_inner_w(center_x, wf),
                200.0,
            );
            Some(Self::compute_close_confirm_layout(
                center_x,
                wf,
                hf,
                save_w,
                discard_w,
                cancel_w,
                prompt_single_w,
                prompt_wrapped_h,
            ))
        } else {
            None
        };
        let fixed_err_h = if !err_shown_in_header && self.save_error_msg.is_some() {
            36.0
        } else {
            0.0
        };
        if fixed_err_h > 0.0 {
            if let Some(ref err_txt) = self.save_error_msg {
                let (err_x, err_w) = Self::compute_stage_geom(center_x, center_w, has_preview);
                let bh = 28.0;
                fill_round_rect(
                    dc,
                    err_x,
                    HEADER_H + 6.0,
                    err_w,
                    bh,
                    6.0,
                    fc.danger.with_alpha(if dark { 0.22 } else { 0.14 }),
                );
                draw_text(
                    dc,
                    err_txt,
                    &engine.fonts.caption_bold_left,
                    err_x + 10.0,
                    HEADER_H + 6.0,
                    (err_w - 20.0).max(20.0),
                    bh,
                    fc.danger,
                );
            }
        }
        let c_clip_top = HEADER_H + fixed_err_h;
        let c_clip_bottom = close_layout
            .map(|l| (l.card.y - 6.0).max(c_clip_top + 1.0))
            .unwrap_or(hf);
        self.last_close_bar_reserved = if pending_close {
            (hf - c_clip_bottom).max(0.0)
        } else {
            0.0
        };
        self.last_err_bar_reserved = fixed_err_h;
        let c_view_h = (c_clip_bottom - c_clip_top).max(1.0);
        if self.center_content_h > 0.0 {
            self.center_scroll_y = self
                .center_scroll_y
                .clamp(0.0, (self.center_content_h - c_view_h).max(0.0));
        } else {
            self.center_scroll_y = self.center_scroll_y.max(0.0);
        }
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: center_x,
                    top: c_clip_top,
                    right: center_x + center_w,
                    bottom: c_clip_bottom,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let page_title = match self.manager_page {
            Some(ManagerPage::Profiles) if lang == Lang::ZhCn => "布局预设",
            Some(ManagerPage::Profiles) => "Layout presets",
            Some(ManagerPage::Components) if lang == Lang::ZhCn => "第三方组件",
            Some(ManagerPage::Components) => "Third-party components",
            None => Self::tab_display_name(tab, s),
        };

        let enter_dy = if cfg.animations_enabled {
            (1.0 - self.ui_anim.page_enter_progress()) * 10.0
        } else {
            0.0
        };
        let c_start_y = c_clip_top + if fixed_err_h > 0.0 { 10.0 } else { dm.page_top_pad } - self.center_scroll_y;
        let mut cy = c_start_y + enter_dy;
        let (stage_x, stage_w) = Self::compute_stage_geom(center_x, center_w, has_preview);
        let c_clip = (c_clip_top, c_clip_bottom);
        let center_hits_start = self.hits.len();
        let header_preview_kind = if self.manager_page.is_none() && !wide_split {
            self.live_preview_kind_for()
        } else {
            None
        };
        let header_preview_active = self.live_panel_preview;
        let ui_anim_guard = UiAnimGuard::enter(&mut self.ui_anim, cfg.animations_enabled);
        if self.manager_page.is_some() {
            let parent = Self::tab_display_name(tab, s);
            Self::draw_manager_back(&mut self.hits, c_clip, engine, dc, &fc, lang, parent,
                hovered, pressed, stage_x, &mut cy, stage_w);
        }

        // Header + Live Preview + Page Reset when single-column mode
        let show_page_reset = self.manager_page.is_none() && !wide_split && tab != SettingsTab::About;
        let preview_active =
            header_preview_kind.is_some() && header_preview_active == header_preview_kind;
        let preview_lbl = if preview_active {
            if lang == Lang::ZhCn { "预览中" } else { "Previewing" }
        } else if lang == Lang::ZhCn {
            "实时预览"
        } else {
            "Live preview"
        };
        let rst_w = (engine.measure_text_width(s.btn_reset_page, &engine.fonts.caption_center, 130.0, 28.0) + 24.0)
            .clamp(56.0f32.min(stage_w * 0.45), 132.0f32.min(stage_w * 0.5));
        let prev_w = if header_preview_kind.is_some() {
            (engine.measure_text_width(preview_lbl, &engine.fonts.caption_bold_center, 130.0, 28.0) + 38.0)
                .clamp(84.0f32.min(stage_w * 0.40), 138.0f32.min(stage_w * 0.45))
        } else {
            0.0
        };
        let header_reserved = if show_page_reset { rst_w + 8.0 } else { 0.0 }
            + if prev_w > 0.0 { prev_w + 8.0 } else { 0.0 };
        draw_text(
            dc,
            page_title,
            &engine.fonts.title_xl,
            stage_x,
            cy,
            (stage_w - header_reserved).max(40.0),
            34.0,
            fc.ink_primary,
        );
        if header_preview_kind.is_some() {
            let prev_right = if show_page_reset {
                stage_x + stage_w - rst_w - 8.0
            } else {
                stage_x + stage_w
            };
            let r_prev = HitRect::new(prev_right - prev_w, cy + 2.0, prev_w, 32.0);
            let st_prev = Self::item_state(self.hits.len(), hovered, pressed, false);
            if preview_active {
                fill_squircle_ctx(dc, r_prev.x, r_prev.y, r_prev.w, r_prev.h, 4.0, fc.card_active);
                stroke_squircle_ctx(
                    dc,
                    r_prev.x + 0.5,
                    r_prev.y + 0.5,
                    (r_prev.w - 1.0).max(1.0),
                    (r_prev.h - 1.0).max(1.0),
                    3.5,
                    1.0,
                    fc.accent.with_alpha(0.55),
                );
            } else {
                Self::draw_fluent_btn(dc, r_prev, 4.0, &fc, st_prev);
            }
            let prev_fg = if preview_active {
                fc.accent
            } else if st_prev != ControlVisualState::Rest {
                fc.ink_primary
            } else {
                fc.ink_secondary
            };
            draw_text(
                dc,
                "\u{E890}",
                &engine.fonts.icon_xs,
                r_prev.x + 9.0,
                r_prev.y,
                14.0,
                r_prev.h,
                prev_fg,
            );
            draw_text(
                dc,
                preview_lbl,
                if preview_active {
                    &engine.fonts.caption_bold_center
                } else {
                    &engine.fonts.caption_center
                },
                r_prev.x + 22.0,
                r_prev.y,
                (r_prev.w - 28.0).max(20.0),
                r_prev.h,
                prev_fg,
            );
            Self::push_named_hit(
                &mut self.hits,
                c_clip,
                r_prev,
                SettingAct::ToggleLivePanelPreview,
                preview_lbl,
                Role::Toggle(preview_active),
            );
        }
        if show_page_reset {
            let r_rst = HitRect::new(stage_x + stage_w - rst_w, cy + 2.0, rst_w, 32.0);
            let st_rst = Self::item_state(self.hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, r_rst, 4.0, &fc, st_rst);
            let tab_mod = Self::is_tab_modified(tab, cfg, &def_cfg);
            draw_text(
                dc,
                s.btn_reset_page,
                &engine.fonts.caption_center,
                r_rst.x,
                r_rst.y,
                r_rst.w,
                r_rst.h,
                if tab_mod { fc.accent } else { fc.ink_secondary },
            );
            Self::push_scroll_hit(&mut self.hits, c_clip, r_rst, SettingAct::ResetPage(tab), false);
        }
        cy += 44.0;

        if let Some((ref loc_title, until)) = self.search_jump_banner {
            if Instant::now() < until {
                let b_txt = if lang == Lang::ZhCn {
                    format!("已定位设置项：{loc_title}")
                } else {
                    format!("Located setting: {loc_title}")
                };
                fill_squircle_ctx(dc, stage_x, cy, stage_w, 30.0, 10.0, fc.card_active);
                stroke_squircle_ctx(
                    dc,
                    stage_x + 0.5,
                    cy + 0.5,
                    (stage_w - 1.0).max(1.0),
                    29.0,
                    9.5,
                    1.0,
                    fc.accent.with_alpha(0.45),
                );
                draw_text(
                    dc,
                    "\u{E721}",
                    &engine.fonts.icon_xs,
                    stage_x + 10.0,
                    cy,
                    16.0,
                    30.0,
                    fc.accent,
                );
                draw_text(
                    dc,
                    &b_txt,
                    &engine.fonts.caption_bold_left,
                    stage_x + 30.0,
                    cy,
                    (stage_w - 42.0).max(40.0),
                    30.0,
                    fc.accent,
                );
                cy += 38.0;
            }
        }

        let notif_sub_tab = self.notif_sub_tab;
        let notif_preview_sample = self.notif_preview_sample;
        let notif_preview_pinned = self.notif_preview_pinned;
        let hero_demos = HeroPreviewDemos {
            alert_started: self.alert_demo_started,
            win_anim_t: self.win_anim_demo_t,
            lang,
        };
        let notif_motion_t = self.notif_motion_demo_t;
        let expanded_accordions = self.expanded_accordions.clone();

        if tab == SettingsTab::Notifications && self.manager_page.is_none() {
            Self::draw_pivot_tabs(
                &mut self.hits,
                c_clip,
                engine,
                dc,
                &fc,
                hovered,
                pressed,
                stage_x,
                &mut cy,
                stage_w,
                &[
                    (
                        s.notif_subtab_banner,
                        notif_sub_tab == NotifSubTab::Banner,
                        SettingAct::NotifSubTab(NotifSubTab::Banner),
                    ),
                    (
                        s.notif_subtab_center,
                        notif_sub_tab == NotifSubTab::Center,
                        SettingAct::NotifSubTab(NotifSubTab::Center),
                    ),
                ],
            );
        }

        if has_preview {
            let stage_h = Self::compute_hero_stage_h(stage_w, hf);
            if tab == SettingsTab::Notifications {
                let notif_stage_h = (stage_h - 32.0).clamp(210.0, 360.0);
                Self::draw_notif_hero_stage(
                    &mut self.hits,
                    c_clip,
                    engine,
                    dc,
                    &pal,
                    &fc,
                    cfg,
                    s,
                    lang,
                    wp_snap.as_ref(),
                    notif_preview_sample,
                    notif_preview_pinned,
                    notif_motion_t,
                    hovered,
                    pressed,
                    stage_x,
                    &mut cy,
                    stage_w,
                    notif_stage_h,
                );
            } else {
                let hero_meta = Self::draw_fluent_hero_stage(
                    &mut self.hits,
                    &mut self.icons,
                    &self.preview_apps,
                    engine,
                    dc,
                    &pal,
                    &fc,
                    cfg,
                    s,
                    wp_snap.as_ref(),
                    tab,
                    detail_zoom,
                    hero_demos,
                    stage_x,
                    cy,
                    stage_w,
                    stage_h,
                    dark,
                    hovered,
                    display_hz,
                    &preview_scales,
                    &preview_bounces,
                    preview_hover_phase,
                    &preview_hover_int,
                    active_dim_hint,
                    c_clip,
                );
                next_preview_zone = hero_meta.as_ref().map(|m| m.zone);
                if let Some(m) = hero_meta {
                    next_preview_origin_x = m.origin_x;
                    next_preview_pitch = m.pitch;
                    next_preview_count = m.count;
                }
                cy += stage_h + 16.0;
            }

            match tab {
                SettingsTab::Material => {
                    Self::draw_material_swatch_strip(
                        &mut self.hits,
                        c_clip,
                        engine,
                        dc,
                        &fc,
                        cfg,
                        s,
                        wp_snap.as_ref(),
                        hovered,
                        pressed,
                        dragging_slider,
                        stage_x,
                        &mut cy,
                        stage_w,
                    );
                }
                SettingsTab::Taskbar => {
                    Self::draw_motion_curve_card(
                        &mut self.hits,
                        c_clip,
                        engine,
                        dc,
                        &fc,
                        cfg,
                        s,
                        lang,
                        hovered,
                        pressed,
                        dragging_slider,
                        display_hz,
                        curve_play_t,
                        popup_val,
                        stage_x,
                        &mut cy,
                        stage_w,
                    );
                }
                _ => {}
            }

            if !wide_split {
                cy += 6.0;
                Self::draw_inspector_contents(
                    &mut self.hits,
                    c_clip,
                    engine,
                    dc,
                    &pal,
                    &fc,
                    cfg,
                    &def_cfg,
                    s,
                    lang,
                    &monitors,
                    &running_exes,
                    &expanded_accordions,
                    hovered,
                    pressed,
                    dragging_slider,
                    recording,
                    open_combo,
                    &mut pending_combo,
                    tab,
                    stage_x,
                    &mut cy,
                    stage_w,
                );
            }
        } else if let Some(manager) = self.manager_page {
            match manager {
                ManagerPage::Profiles => Self::draw_profiles_page(
                    &mut self.hits, c_clip, engine, dc, &fc, lang, &self.profile_page, hovered, pressed, stage_x, &mut cy, stage_w,
                ),
                ManagerPage::Components => self.component_page.draw(
                    &mut self.hits, c_clip, engine, dc, &fc, lang, hovered, pressed, stage_x, &mut cy, stage_w,
                ),
            }
        } else {
            // Full-width WinUI 3 SettingsCard flow (zero fake wallpaper preview)
            Self::draw_fullpage_settings_cards(
                &mut self.hits,
                c_clip,
                engine,
                dc,
                &pal,
                &fc,
                cfg,
                &def_cfg,
                s,
                lang,
                &monitors,
                &running_exes,
                &taskbar_drawings,
                self.allows_replacement,
                &live_sys,
                &update_snap,
                copied_diag_flash,
                &self.ime_profiles_cache,
                &mut self.ime_icons,
                self.ime_feedback.as_ref(),
                self.ime_restarting.load(Ordering::Acquire),
                reorder_drag.as_ref(),
                &mut self.reorder_list_meta,
                &expanded_accordions,
                hovered,
                pressed,
                dragging_slider,
                recording,
                open_combo,
                &mut pending_combo,
                tab,
                stage_x,
                &mut cy,
                stage_w,
                self.scale.max(1.0),
            );
        }

        Self::clip_hits_x(&mut self.hits, center_hits_start, center_x, center_x + center_w);
        self.center_content_h = (cy - c_start_y + 18.0).max(0.0);
        unsafe {
            dc.PopAxisAlignedClip();
        }

        self.preview_zone = next_preview_zone;
        self.preview_origin_x = next_preview_origin_x;
        self.preview_pitch = next_preview_pitch;
        self.preview_icon_count = next_preview_count;

        let c_view_h = (c_clip_bottom - c_clip_top).max(1.0);
        self.center_scroll_y = self
            .center_scroll_y
            .clamp(0.0, (self.center_content_h - c_view_h).max(0.0));
            if self.center_content_h > c_view_h {
                let max_s = (self.center_content_h - c_view_h).max(1.0);
                let sb_max = (c_view_h - 10.0).max(4.0);
                let sb_h = ((c_view_h / self.center_content_h) * c_view_h).clamp(28.0f32.min(sb_max), sb_max);
            let sb_y = c_clip_top + (self.center_scroll_y / max_s) * (c_view_h - sb_h);
            fill_round_rect(
                dc,
                center_x + center_w - 6.0,
                sb_y,
                3.5,
                sb_h,
                1.75,
                fc.pill_bg,
            );
        }

        // 5. Right Parameter Inspector Rail (only for wide visual preview tabs)
        if wide_split {
            let i_clip_top = HEADER_H;
            let i_clip_bottom = close_layout
                .map(|l| (l.card.y - 6.0).max(i_clip_top + 1.0))
                .unwrap_or((hf - 6.0).max(i_clip_top + 1.0));
            let i_view_h_pre = (i_clip_bottom - i_clip_top).max(1.0);
            if self.inspector_content_h > 0.0 {
                self.inspector_scroll_y = self
                    .inspector_scroll_y
                    .clamp(0.0, (self.inspector_content_h - i_view_h_pre).max(0.0));
            } else {
                self.inspector_scroll_y = self.inspector_scroll_y.max(0.0);
            }
            let i_clip = (i_clip_top, i_clip_bottom);
            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: insp_x + 1.0,
                        top: i_clip_top,
                        right: wf,
                        bottom: i_clip_bottom,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }

            let ix = insp_x + dm.insp_pad_x;
            let iw = (insp_w - dm.insp_pad_x * 2.0).max(120.0);
            let i_start_y = HEADER_H + dm.insp_pad_x - self.inspector_scroll_y;
            let mut iy = i_start_y;
            let insp_hits_start = self.hits.len();

            let insp_hdr = if lang == Lang::ZhCn { "参数调整" } else { "Inspector" };
            draw_text(
                dc,
                insp_hdr,
                &engine.fonts.caption_bold_left,
                ix,
                iy + 2.0,
                iw - 96.0,
                22.0,
                fc.ink_secondary,
            );
            let r_rst = HitRect::new(ix + iw - 88.0, iy - 1.0, 88.0, 28.0);
            let st_rst = Self::item_state(self.hits.len(), hovered, pressed, false);
            let tab_mod = Self::is_tab_modified(tab, cfg, &def_cfg);
            if st_rst != ControlVisualState::Rest || tab_mod {
                fill_squircle_ctx(
                    dc,
                    r_rst.x,
                    r_rst.y,
                    r_rst.w,
                    r_rst.h,
                    9.0,
                    if st_rst == ControlVisualState::Hover {
                        fc.ctrl_hover
                    } else if st_rst == ControlVisualState::Pressed {
                        fc.ctrl_pressed
                    } else {
                        fc.seg_track
                    },
                );
            }
            draw_text(
                dc,
                s.btn_reset_page,
                &engine.fonts.caption_center,
                r_rst.x,
                r_rst.y,
                r_rst.w,
                r_rst.h,
                if st_rst != ControlVisualState::Rest {
                    fc.accent
                } else if tab_mod {
                    fc.ink_primary
                } else {
                    fc.ink_secondary
                },
            );
            Self::push_scroll_hit(&mut self.hits, i_clip, r_rst, SettingAct::ResetPage(tab), false);
            iy += 36.0;

            Self::draw_inspector_contents(
                &mut self.hits,
                i_clip,
                engine,
                dc,
                &pal,
                &fc,
                cfg,
                &def_cfg,
                s,
                lang,
                &monitors,
                &running_exes,
                &expanded_accordions,
                hovered,
                pressed,
                dragging_slider,
                recording,
                open_combo,
                &mut pending_combo,
                tab,
                ix,
                &mut iy,
                iw,
            );

            Self::clip_hits_x(&mut self.hits, insp_hits_start, insp_x, insp_x + insp_w);
            self.inspector_content_h = (iy - i_start_y + 18.0).max(0.0);
            unsafe {
                dc.PopAxisAlignedClip();
            }

            let i_view_h = (i_clip_bottom - i_clip_top).max(1.0);
            self.inspector_scroll_y = self
                .inspector_scroll_y
                .clamp(0.0, (self.inspector_content_h - i_view_h).max(0.0));
            if self.inspector_content_h > i_view_h {
                let max_s = (self.inspector_content_h - i_view_h).max(1.0);
                let sb_max = (i_view_h - 10.0).max(4.0);
                let sb_h = ((i_view_h / self.inspector_content_h) * i_view_h).clamp(28.0f32.min(sb_max), sb_max);
                let sb_y = i_clip_top + (self.inspector_scroll_y / max_s) * (i_view_h - sb_h);
                fill_round_rect(dc, (wf - 5.5).max(insp_x + 2.0), sb_y, 3.0, sb_h, 1.5, fc.pill_bg);
            }
        }

        // 6. Unsaved Close Confirmation Overlay Bar
        if let Some(cl) = close_layout {
            let HitRect { x: bx, y: by, w: bw, h: bh } = cl.card;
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
            Self::draw_fluent_card(dc, bx, by, bw, bh, &fc);
            stroke_round_rect(
                dc,
                bx + 0.5,
                by + 0.5,
                (bw - 1.0).max(0.5),
                (bh - 1.0).max(0.5),
                8.0,
                1.2,
                fc.accent.with_alpha(0.55),
            );
            draw_text(
                dc,
                s.draft_close_prompt,
                if cl.wraps {
                    &engine.fonts.caption_bold_wrap
                } else {
                    &engine.fonts.caption_bold_left
                },
                cl.prompt_rect.x,
                cl.prompt_rect.y,
                cl.prompt_rect.w,
                cl.prompt_rect.h,
                fc.ink_primary,
            );

            let close_hits_start = self.hits.len();
            let st_sc = Self::item_state(self.hits.len(), hovered, pressed, false);
            let sc_bg = match st_sc {
                ControlVisualState::Hover => Rgba::lerp(fc.accent, Rgba::new(255, 255, 255, 1.0), 0.10),
                ControlVisualState::Pressed => Rgba::lerp(fc.accent, Rgba::new(0, 0, 0, 1.0), 0.12),
                _ => fc.accent,
            };
            fill_round_rect(
                dc,
                cl.r_save_cls.x,
                cl.r_save_cls.y,
                cl.r_save_cls.w,
                cl.r_save_cls.h,
                4.0,
                sc_bg,
            );
            draw_text(
                dc,
                s.draft_save_close,
                &engine.fonts.caption_bold_center,
                cl.r_save_cls.x,
                cl.r_save_cls.y,
                cl.r_save_cls.w,
                cl.r_save_cls.h,
                fc.accent_text,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: cl.r_save_cls,
                act: SettingAct::SaveAndClose,
                is_slider: false,
            });

            let st_dc = Self::item_state(self.hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, cl.r_discard, 4.0, &fc, st_dc);
            draw_text(
                dc,
                s.draft_discard_close,
                &engine.fonts.caption_bold_center,
                cl.r_discard.x,
                cl.r_discard.y,
                cl.r_discard.w,
                cl.r_discard.h,
                fc.danger,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: cl.r_discard,
                act: SettingAct::DiscardAndClose,
                is_slider: false,
            });

            let st_ca = Self::item_state(self.hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, cl.r_cancel, 4.0, &fc, st_ca);
            let cancel_lbl = if lang == Lang::ZhCn { "取消" } else { "Cancel" };
            draw_text(
                dc,
                cancel_lbl,
                &engine.fonts.caption_bold_center,
                cl.r_cancel.x,
                cl.r_cancel.y,
                cl.r_cancel.w,
                cl.r_cancel.h,
                fc.ink_secondary,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: cl.r_cancel,
                act: SettingAct::CancelCloseConfirm,
                is_slider: false,
            });
            Self::clip_hits_x(&mut self.hits, close_hits_start, center_x, wf);
            unsafe {
                dc.PopAxisAlignedClip();
            }
        }

        drop(ui_anim_guard);

        // 7. WinUI 3 ComboBox Floating Dropdown Overlay (drawn topmost, above scroll clips & dividers)
        self.open_combo_popup_rect = None;
        self.open_combo_trigger_rect = None;
        self.popup_hit_start = None;
        let combo_draw = if let Some(menu) = pending_combo {
            self.ui_anim.closing_combo = Some(menu.clone());
            if cfg.animations_enabled {
                self.ui_anim.combo_popup_open.set_target(1.0);
            } else {
                self.ui_anim.combo_popup_open.snap(1.0);
            }
            Some((menu, true))
        } else if let Some(menu) = self.ui_anim.closing_combo.clone() {
            if !cfg.animations_enabled {
                self.ui_anim.cancel_closing_combo();
                None
            } else {
                self.ui_anim.combo_popup_open.set_target(0.0);
                if self.ui_anim.combo_popup_open.value > 0.01 {
                    Some((menu, false))
                } else {
                    self.ui_anim.closing_combo = None;
                    self.ui_anim.combo_popup_open.snap(0.0);
                    None
                }
            }
        } else {
            None
        };
        if let Some((menu, interactive)) = combo_draw {
            let pop_r = Self::compute_dropdown_popup_rect(menu.trigger_rect, menu.options.len(), wf, hf);
            let p = self.ui_anim.combo_popup_open.value.clamp(0.0, 1.0);
            let opens_down = pop_r.y >= menu.trigger_rect.y;
            let vis_h = (pop_r.h * p).max(2.0);
            let vis_y = if opens_down { pop_r.y } else { pop_r.y + pop_r.h - vis_h };
            let slide_dy = if opens_down { -(1.0 - p) * 8.0 } else { (1.0 - p) * 8.0 };
            let alpha_mul = p.sqrt();
            if interactive {
                self.open_combo_popup_rect = Some(pop_r);
                self.open_combo_trigger_rect = Some(menu.trigger_rect);
                self.popup_hit_start = Some(self.hits.len());
            }

            draw_soft_shadow(
                dc,
                pop_r.x,
                vis_y + 2.0,
                pop_r.w,
                vis_h,
                8.0,
                (if fc.dark { 0.85 } else { 0.45 }) * p,
            );
            let menu_bg = if fc.dark {
                Rgba::new(36, 38, 46, alpha_mul)
            } else {
                Rgba::new(255, 255, 255, alpha_mul)
            };
            fill_squircle_ctx(dc, pop_r.x, vis_y, pop_r.w, vis_h, 12.0, menu_bg);
            stroke_squircle_ctx(
                dc,
                pop_r.x + 0.5,
                vis_y + 0.5,
                pop_r.w - 1.0,
                (vis_h - 1.0).max(1.0),
                11.5,
                1.0,
                fc.ctrl_border.with_alpha(fc.ctrl_border.a * alpha_mul),
            );

            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: pop_r.x,
                        top: vis_y,
                        right: pop_r.x + pop_r.w,
                        bottom: vis_y + vis_h,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
            let row_h = ((pop_r.h - 8.0) / menu.options.len().max(1) as f32).min(32.0);
            let mut ry = pop_r.y + 4.0 + slide_dy;
            for opt in menu.options {
                let row_r = HitRect::new(pop_r.x + 4.0, ry, pop_r.w - 8.0, row_h);
                let st = if interactive {
                    Self::item_state(self.hits.len(), hovered, pressed, false)
                } else {
                    ControlVisualState::Rest
                };
                if st == ControlVisualState::Hover {
                    fill_squircle_ctx(dc, row_r.x, row_r.y, row_r.w, row_r.h, 8.0, fc.nav_hover.with_alpha(fc.nav_hover.a * alpha_mul));
                } else if st == ControlVisualState::Pressed {
                    fill_squircle_ctx(dc, row_r.x, row_r.y, row_r.w, row_r.h, 8.0, fc.ctrl_pressed.with_alpha(fc.ctrl_pressed.a * alpha_mul));
                } else if opt.selected {
                    fill_squircle_ctx(dc, row_r.x, row_r.y, row_r.w, row_r.h, 8.0, fc.card_active.with_alpha(fc.card_active.a * alpha_mul));
                }
                if opt.selected {
                    let ih = 16.0f32.min((row_r.h - 8.0).max(10.0));
                    let iy = row_r.y + (row_r.h - ih) * 0.5;
                    fill_round_rect(dc, row_r.x + 2.0, iy, 3.0, ih, 1.5, fc.accent.with_alpha(fc.accent.a * alpha_mul));
                }
                let text_col = if opt.selected { fc.accent } else { fc.ink_primary };
                draw_text(
                    dc,
                    &opt.label,
                    if opt.selected {
                        &engine.fonts.caption_bold_left
                    } else {
                        &engine.fonts.caption_left
                    },
                    row_r.x + 12.0,
                    row_r.y,
                    row_r.w - 20.0,
                    row_r.h,
                    text_col.with_alpha(text_col.a * alpha_mul),
                );
                if interactive {
                    self.hits.push(HitItem {
                        semantics: Some((opt.label, Role::Toggle(opt.selected))),
                        rect: HitRect::new(pop_r.x + 4.0, pop_r.y + 4.0 + (ry - (pop_r.y + 4.0 + slide_dy)), pop_r.w - 8.0, row_h),
                        act: opt.act,
                        is_slider: false,
                    });
                }
                ry += row_h;
            }
            unsafe {
                dc.PopAxisAlignedClip();
            }
        }

        // 7b. Settings Search Floating Dropdown Overlay
        self.search_popup_rect = None;
        self.search_hit_start = None;
        if self.search_focused && !self.search_query.trim().is_empty() && self.info_modal.is_none() {
            let matches = Self::search_settings_entries(&self.search_query, lang);
            if matches.is_empty() {
                self.search_sel_idx = 0;
            } else {
                self.search_sel_idx = self.search_sel_idx.min(matches.len() - 1);
            }
            let pop_x = 10.0;
            let pop_y = HEADER_H + 42.0;
            let pop_w = (wf - 20.0).min(380.0).max(220.0);
            let row_h = 52.0f32;
            let count_rows = matches.len().max(1);
            let max_pop_h = (hf - pop_y - 14.0).max(76.0);
            let pop_h = (12.0 + count_rows as f32 * row_h).min(max_pop_h);
            let pop_r = HitRect::new(pop_x, pop_y, pop_w, pop_h);
            self.search_popup_rect = Some(pop_r);
            self.search_hit_start = Some(self.hits.len());

            draw_soft_shadow(
                dc,
                pop_r.x,
                pop_r.y + 3.0,
                pop_r.w,
                pop_r.h,
                8.0,
                if fc.dark { 0.85 } else { 0.45 },
            );
            let menu_bg = if fc.dark {
                Rgba::new(38, 40, 47, 1.0)
            } else {
                Rgba::new(255, 255, 255, 1.0)
            };
            fill_round_rect(dc, pop_r.x, pop_r.y, pop_r.w, pop_r.h, 8.0, menu_bg);
            stroke_round_rect(
                dc,
                pop_r.x + 0.5,
                pop_r.y + 0.5,
                (pop_r.w - 1.0).max(1.0),
                (pop_r.h - 1.0).max(1.0),
                8.0,
                1.0,
                fc.ctrl_border,
            );

            if matches.is_empty() {
                let empty_txt = if lang == Lang::ZhCn {
                    "未找到匹配的设置项"
                } else {
                    "No matching settings found"
                };
                draw_text(
                    dc,
                    empty_txt,
                    &engine.fonts.caption_center,
                    pop_r.x + 12.0,
                    pop_r.y + 6.0,
                    (pop_r.w - 24.0).max(40.0),
                    (pop_r.h - 12.0).max(24.0),
                    fc.ink_secondary,
                );
            } else {
                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: pop_r.x + 2.0,
                            top: pop_r.y + 4.0,
                            right: pop_r.x + pop_r.w - 2.0,
                            bottom: pop_r.y + pop_r.h - 4.0,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let mut ry = pop_r.y + 6.0;
                for (row_i, &entry_idx) in matches.iter().enumerate() {
                    if ry + row_h > pop_r.y + pop_r.h + 1.0 {
                        break;
                    }
                    let entry = &SETTINGS_SEARCH_INDEX[entry_idx];
                    let row_r = HitRect::new(pop_r.x + 6.0, ry, pop_r.w - 12.0, row_h - 4.0);
                    let st = Self::item_state(self.hits.len(), hovered, pressed, false);
                    let selected_kbd = row_i == self.search_sel_idx;
                    if st == ControlVisualState::Pressed {
                        fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 6.0, fc.ctrl_pressed);
                    } else if st == ControlVisualState::Hover || selected_kbd {
                        fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 6.0, fc.nav_hover);
                    }
                    if selected_kbd {
                        draw_fluent_nav_indicator(dc, row_r.x + 2.0, row_r.y, row_r.h, fc.accent);
                    }
                    let title = if lang == Lang::ZhCn { entry.title_zh } else { entry.title_en };
                    let desc = if lang == Lang::ZhCn { entry.desc_zh } else { entry.desc_en };
                    let tab_lbl = Self::tab_display_name(entry.tab, s);
                    let badge_w =
                        (engine.measure_text_width(tab_lbl, &engine.fonts.caption_center, 120.0, 20.0)
                            + 14.0)
                            .clamp(46.0, 108.0);

                    draw_text(
                        dc,
                        entry.icon,
                        &engine.fonts.icon_sm,
                        row_r.x + 10.0,
                        row_r.y,
                        20.0,
                        row_r.h,
                        fc.accent,
                    );
                    draw_text(
                        dc,
                        title,
                        &engine.fonts.caption_bold_left,
                        row_r.x + 36.0,
                        row_r.y + 4.0,
                        (row_r.w - 46.0 - badge_w).max(40.0),
                        20.0,
                        fc.ink_primary,
                    );
                    fill_round_rect(
                        dc,
                        row_r.x + row_r.w - badge_w - 6.0,
                        row_r.y + 5.0,
                        badge_w,
                        18.0,
                        4.0,
                        fc.ctrl_bg,
                    );
                    draw_text(
                        dc,
                        tab_lbl,
                        &engine.fonts.caption_center,
                        row_r.x + row_r.w - badge_w - 6.0,
                        row_r.y + 5.0,
                        badge_w,
                        18.0,
                        fc.ink_secondary,
                    );
                    draw_text(
                        dc,
                        desc,
                        &engine.fonts.caption_left,
                        row_r.x + 36.0,
                        row_r.y + 24.0,
                        (row_r.w - 44.0).max(40.0),
                        18.0,
                        fc.ink_secondary,
                    );
                    self.hits.push(HitItem {
                        semantics: None,
                        rect: row_r,
                        act: SettingAct::JumpToSearchResult(
                            entry.tab,
                            title.to_string(),
                            entry.scroll_bottom,
                        ),
                        is_slider: false,
                    });
                    ry += row_h;
                }
                unsafe {
                    dc.PopAxisAlignedClip();
                }
            }
        }

        // 8. In-App Info Modal Overlay (Changelog / MIT License / Third-Party Notices)
        self.modal_card_rect = None;
        self.modal_hit_start = None;
        if let Some(kind) = self.info_modal {
            fill_rect(
                dc,
                0.0,
                0.0,
                wf,
                hf,
                Rgba::new(0, 0, 0, if fc.dark { 0.56 } else { 0.34 }),
            );
            let mw = (wf - 64.0).clamp(240.0, 660.0);
            let mh = (hf - 72.0).clamp(220.0, 520.0);
            let mx = (wf - mw) * 0.5;
            let my = (hf - mh) * 0.5;
            let card_r = HitRect::new(mx, my, mw, mh);
            self.modal_card_rect = Some(card_r);
            self.modal_hit_start = Some(self.hits.len());

            draw_soft_shadow(
                dc,
                mx,
                my + 4.0,
                mw,
                mh,
                10.0,
                if fc.dark { 0.85 } else { 0.42 },
            );
            let modal_bg = if fc.dark {
                Rgba::new(38, 40, 47, 1.0)
            } else {
                Rgba::new(255, 255, 255, 1.0)
            };
            fill_round_rect(dc, mx, my, mw, mh, 10.0, modal_bg);
            stroke_round_rect(
                dc,
                mx + 0.5,
                my + 0.5,
                mw - 1.0,
                mh - 1.0,
                10.0,
                1.0,
                fc.ctrl_border,
            );

            let (modal_title, modal_body) = match kind {
                InfoModalKind::Changelog => {
                    let (hdr, items) = current_version_changelog(lang);
                    (hdr.to_string(), items.join("\n\n"))
                }
                InfoModalKind::License => (
                    s.about_license_title.to_string(),
                    mit_license_text().to_string(),
                ),
                InfoModalKind::ThirdParty => (
                    s.about_thirdparty_title.to_string(),
                    third_party_notices_text(lang).to_string(),
                ),
            };
            draw_text(
                dc,
                &modal_title,
                &engine.fonts.title_md,
                mx + 22.0,
                my + 14.0,
                (mw - 44.0).max(60.0),
                28.0,
                fc.ink_primary,
            );
            fill_rect(dc, mx + 1.0, my + 52.0, mw - 2.0, 1.0, fc.divider);

            let body_top = my + 60.0;
            let body_bot = (my + mh - 58.0).max(body_top + 20.0);
            let body_view_h = (body_bot - body_top).max(20.0);
            let body_w = (mw - 44.0).max(60.0);
            let measured_h = engine
                .measure_text_height(&modal_body, &engine.fonts.caption_wrap, body_w, 2400.0)
                .max(24.0);
            self.modal_max_scroll = (measured_h - body_view_h + 12.0).max(0.0);
            self.modal_scroll_y = self.modal_scroll_y.clamp(0.0, self.modal_max_scroll);

            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: mx + 12.0,
                        top: body_top,
                        right: mx + mw - 12.0,
                        bottom: body_bot,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
            draw_text(
                dc,
                &modal_body,
                &engine.fonts.caption_wrap,
                mx + 22.0,
                body_top + 4.0 - self.modal_scroll_y,
                body_w,
                measured_h + 8.0,
                fc.ink_primary,
            );
            unsafe {
                dc.PopAxisAlignedClip();
            }

            fill_rect(dc, mx + 1.0, my + mh - 54.0, mw - 2.0, 1.0, fc.divider);
            let close_w = (engine.measure_text_width(s.modal_close, &engine.fonts.caption_bold_center, 140.0, 24.0)
                + 28.0)
                .clamp(78.0, 128.0);
            let r_cls = HitRect::new(mx + mw - close_w - 18.0, my + mh - 43.0, close_w, 30.0);
            let st_cls = Self::item_state(self.hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, r_cls, 4.0, &fc, st_cls);
            draw_text(
                dc,
                s.modal_close,
                &engine.fonts.caption_bold_center,
                r_cls.x,
                r_cls.y,
                r_cls.w,
                r_cls.h,
                fc.ink_primary,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: r_cls,
                act: SettingAct::CloseInfoModal,
                is_slider: false,
            });
        }
        let controls = self.access_controls(s, cfg);
        let popup_open = self.open_combo.is_some() || self.info_modal.is_some() || self.pending_close_confirm;
        let popup_focus = self.keyboard_popup.transition(self.hwnd, popup_open, &controls, &self.hits);
        crate::accessibility::publish_if_changed(self.hwnd, s.settings_title, self.scale, controls.into_iter().map(|(_, c)| c).collect());
        if let Some(key) = popup_focus {
            crate::accessibility::focus_control(self.hwnd, &key);
        }
        if let Some(r) = crate::accessibility::focus_rect(self.hwnd) {
            stroke_round_rect(dc, r.x + 1.5, r.y + 1.5, (r.w-3.0).max(1.0), (r.h-3.0).max(1.0), 4.0, 2.0, fc.ink_primary);
        }
        if self.visible && self.manager_page == Some(ManagerPage::Profiles) && self.profile_page.is_editing() {
            self.profile_page.place_ime(self.hwnd, self.scale);
        }
    }
}
