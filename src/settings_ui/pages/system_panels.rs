use super::super::*;

impl SettingsWindow {
    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_monitor_page(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        def_cfg: &Config,
        s: &Strings,
        lang: Lang,
        monitors: &[MonitorDesc],
        running_exes: &[String],
        taskbar_drawings: &TaskbarDrawingStatus,
        allows_replacement: bool,
        live_sys: &SystemState,
        update_status: &UpdateStatus,
        copied_diag_flash: bool,
        ime_profiles: &[ImeProfileInfo],
        ime_icons: &mut ImeIconCache,
        ime_feedback: Option<&(String, bool)>,
        reorder_drag: Option<&ReorderDragState>,
        reorder_list_meta: &mut Option<ReorderListMeta>,
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        recording: Option<RecordTarget>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
        scale: f32,
    ) {
                // 1. Master Enable Card + Live Status Summary
                let bar_h = cfg.bar_height as f32;
                let cap_h = bar_h.clamp(38.0, 48.0);
                let cap_w = compute_monitor_width(cfg, cap_h, lang);
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E9D9}",
                    s.mon_enable,
                    s.desc_mon_enable,
                    cfg.show_sys_monitor,
                    SettingAct::ToggleSysMonitor,
                );

                // 2. Four Visual Style Preview Cards (Argus-style 2x2 or 4-across)
                let preview_sys = preview_sample_state(&live_sys);
                let preview_dark = cfg.is_dark();
                let styles = [
                    (SysMonitorLayout::Labels, s.mon_layout_labels),
                    (SysMonitorLayout::Curves, s.mon_layout_curves),
                    (SysMonitorLayout::Capsules, s.mon_layout_capsules),
                    (SysMonitorLayout::Figures, s.mon_layout_figures),
                ];
                let cols_n = if w >= 660.0 { 4 } else { 2 };
                let rows_n = if cols_n == 4 { 1 } else { 2 };
                let s_gap = 8.0f32;
                let style_card_w = ((w - 28.0 - s_gap * (cols_n - 1) as f32) / cols_n as f32).max(110.0);
                let style_card_h = 72.0f32;
                let styles_box_h = 56.0 + rows_n as f32 * style_card_h + (rows_n - 1) as f32 * s_gap + 12.0;
                Self::draw_fluent_card(dc, x, *y, w, styles_box_h, fc);
                draw_text(
                    dc,
                    s.mon_layout,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0).max(80.0),
                    20.0,
                    fc.ink_primary,
                );
                let strip_info = if lang == Lang::ZhCn {
                    format!(
                        "当前已选 {} 项 · 任务栏实宽 {} px · 点击卡片切换并实时预览",
                        cfg.sys_monitor_metrics.len(),
                        cap_w.round() as i32
                    )
                } else {
                    format!(
                        "{} active · Taskbar width {} px · Click any style card to preview & switch",
                        cfg.sys_monitor_metrics.len(),
                        cap_w.round() as i32
                    )
                };
                draw_text(
                    dc,
                    &strip_info,
                    &engine.fonts.caption_left,
                    x + 16.0,
                    *y + 33.0,
                    (w - 32.0).max(80.0),
                    16.0,
                    fc.ink_secondary,
                );

                let mut preview_cfg = cfg.clone();
                if preview_cfg.sys_monitor_metrics.is_empty() {
                    preview_cfg.sys_monitor_metrics = crate::config::default_sys_monitor_metrics();
                } else if cols_n == 2 && preview_cfg.sys_monitor_metrics.len() > 3 {
                    preview_cfg.sys_monitor_metrics.truncate(3);
                }

                let grid_y = *y + 54.0;
                let strip_bg = if preview_dark {
                    Rgba::new(22, 24, 30, 0.92)
                } else {
                    Rgba::new(236, 240, 246, 0.95)
                };
                for (i, (st_kind, st_name)) in styles.iter().enumerate() {
                    let c_idx = i % cols_n;
                    let r_idx = i / cols_n;
                    let sx = x + 14.0 + c_idx as f32 * (style_card_w + s_gap);
                    let sy = grid_y + r_idx as f32 * (style_card_h + s_gap);
                    let rr = HitRect::new(sx, sy, style_card_w, style_card_h);
                    let vis_st = Self::item_state(hits.len(), hovered, pressed, false);
                    let is_on = cfg.sys_monitor_layout == *st_kind;

                    let card_bg = if is_on {
                        fc.accent.with_alpha(if vis_st == ControlVisualState::Pressed { 0.16 } else { 0.10 })
                    } else if vis_st == ControlVisualState::Pressed {
                        fc.card_hover
                    } else if vis_st == ControlVisualState::Hover {
                        fc.ctrl_bg
                    } else {
                        fc.card_bg
                    };
                    let card_border = if is_on {
                        fc.accent
                    } else if vis_st == ControlVisualState::Hover {
                        fc.ctrl_border
                    } else {
                        fc.ctrl_border.with_alpha((fc.ctrl_border.a * 0.75).max(0.05))
                    };
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 7.0, card_bg);
                    stroke_round_rect(
                        dc,
                        rr.x + 0.5,
                        rr.y + 0.5,
                        rr.w - 1.0,
                        rr.h - 1.0,
                        7.0,
                        if is_on { 1.5 } else { 1.0 },
                        card_border,
                    );

                    // Fitted miniature live taskbar preview inside each style card
                    let pv_x = sx + 6.0;
                    let pv_y = sy + 5.0;
                    let pv_w = (style_card_w - 12.0).max(40.0);
                    let pv_h = 40.0;
                    let pv_border = if preview_dark {
                        Rgba::new(255, 255, 255, 0.06)
                    } else {
                        Rgba::new(0, 0, 0, 0.05)
                    };
                    fill_round_rect(dc, pv_x, pv_y, pv_w, pv_h, 5.0, strip_bg);
                    stroke_round_rect(
                        dc,
                        pv_x + 0.5,
                        pv_y + 0.5,
                        pv_w - 1.0,
                        pv_h - 1.0,
                        5.0,
                        1.0,
                        pv_border,
                    );
                    preview_cfg.sys_monitor_layout = *st_kind;
                    draw_monitor_strip_fitted(
                        dc,
                        engine,
                        &preview_cfg,
                        &preview_sys,
                        lang,
                        pv_x,
                        pv_y,
                        pv_w,
                        pv_h,
                        preview_dark,
                    );

                    // Bottom label + radio indicator
                    let bot_y = sy + style_card_h - 21.0;
                    let dot_x = sx + 14.0;
                    let dot_y = bot_y + 8.0;
                    if is_on {
                        fill_circle(dc, dot_x, dot_y, 4.8, fc.accent);
                        fill_circle(dc, dot_x, dot_y, 2.0, pal.accent_text);
                    } else {
                        stroke_circle(
                            dc,
                            dot_x,
                            dot_y,
                            4.5,
                            1.25,
                            fc.ink_secondary.with_alpha(0.42),
                        );
                    }
                    draw_text(
                        dc,
                        st_name,
                        if is_on { &engine.fonts.caption_bold_left } else { &engine.fonts.caption_left },
                        sx + 24.0,
                        bot_y,
                        style_card_w - 30.0,
                        18.0,
                        if is_on { fc.ink_primary } else { fc.ink_secondary },
                    );
                    Self::push_named_hit(hits, clip, rr, SettingAct::MonitorLayout(*st_kind), st_name, Role::Toggle(is_on));
                }
                *y += styles_box_h + 10.0;

                // 3. Compact 6-Device Group × Clickable Metric Chip Matrix (drag left handle to reorder groups)
                let groups = ordered_ui_groups(&cfg.sys_monitor_metrics);
                let group_cnt = groups.len();
                let row_h = 68.0f32;
                let row_pitch = 74.0f32;
                let card_h = 62.0 + group_cnt as f32 * row_pitch + 4.0;
                Self::draw_fluent_card(dc, x, *y, w, card_h, fc);
                draw_text(
                    dc,
                    s.mon_metrics_title,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0).max(40.0),
                    20.0,
                    fc.ink_primary,
                );
                let matrix_desc = if lang == Lang::ZhCn {
                    "同设备指标自动归组展示：右侧直接点选芯片开关，拖动左侧抓手调整设备大类顺序"
                } else {
                    "Same-device metrics stay grouped: click chips to toggle, drag left grips to reorder groups"
                };
                draw_text(
                    dc,
                    matrix_desc,
                    &engine.fonts.caption_left,
                    x + 16.0,
                    *y + 33.0,
                    (w - 32.0).max(40.0),
                    16.0,
                    fc.ink_secondary,
                );

                let list_top_y = *y + 56.0;
                let row_x = x + 14.0;
                let row_w = (w - 28.0).max(160.0);
                *reorder_list_meta = Some(ReorderListMeta {
                    kind: ReorderListKind::MonitorMetrics,
                    list_top_y,
                    row_h,
                    row_pitch,
                    row_x,
                    row_w,
                    count: group_cnt,
                });
                let mcols = MonitorColors::for_backdrop(cfg.is_dark(), true);

                let draw_group_row = |hits: &mut Vec<HitItem>,
                                      idx: usize,
                                      grp: crate::taskbar::monitor::MonitorUiGroup,
                                      rr: HitRect,
                                      is_dragged: bool,
                                      suppress_hits: bool| {
                    let grp_metrics = grp.metrics();
                    let any_on = grp_metrics.iter().any(|m| cfg.sys_monitor_metrics.contains(m));
                    let tone_col = mcols.tone_rgb(grp.tone());
                    let row_bg = if is_dragged {
                        fc.card_hover
                    } else if any_on {
                        fc.ctrl_bg
                    } else {
                        fc.card_bg
                    };
                    let row_border = if is_dragged {
                        fc.accent
                    } else {
                        fc.ctrl_border
                    };
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 7.0, row_bg);
                    stroke_round_rect(
                        dc,
                        rr.x + 0.5,
                        rr.y + 0.5,
                        rr.w - 1.0,
                        rr.h - 1.0,
                        7.0,
                        if is_dragged { 1.5 } else { 1.0 },
                        row_border,
                    );

                    // Left Drag Grip for the device group
                    let r_grip = HitRect::new(rr.x + 2.0, rr.y, 24.0, rr.h);
                    let grip_st = if suppress_hits {
                        ControlVisualState::Rest
                    } else {
                        Self::item_state(hits.len(), hovered, pressed, false)
                    };
                    let grip_col = if is_dragged {
                        fc.accent
                    } else if grip_st != ControlVisualState::Rest {
                        fc.ink_primary
                    } else {
                        fc.ink_secondary.with_alpha(0.55)
                    };
                    draw_drag_grip(dc, rr.x + 14.0, rr.y + rr.h * 0.5, grip_col);
                    if !suppress_hits {
                        Self::push_scroll_hit(
                            hits,
                            clip,
                            r_grip,
                            SettingAct::DragReorder(ReorderListKind::MonitorMetrics, idx),
                            false,
                        );
                    }

                    // Device Name + Subtitle Column
                    let name_col_w: f32 = if rr.w >= 480.0 { 136.0 } else { 98.0 };
                    let title_x = rr.x + 30.0;
                    fill_circle(dc, title_x + 4.0, rr.y + 24.0, 4.0, tone_col);
                    draw_text(
                        dc,
                        ui_group_title(grp, lang),
                        &engine.fonts.body_bold_left,
                        title_x + 13.0,
                        rr.y + 14.0,
                        (name_col_w - 16.0).max(40.0),
                        20.0,
                        fc.ink_primary,
                    );
                    let sub = ui_group_subtitle(grp, &live_sys, lang);
                    if !sub.is_empty() {
                        draw_text(
                            dc,
                            &sub,
                            &engine.fonts.caption_left,
                            title_x + 13.0,
                            rr.y + 35.0,
                            (name_col_w - 16.0).max(40.0),
                            16.0,
                            fc.ink_secondary,
                        );
                    }

                    // Right 3-Column Clickable Metric Chips Grid
                    let chips_x = rr.x + 28.0 + name_col_w;
                    let chips_avail_w = (rr.x + rr.w - 10.0 - chips_x).max(120.0);
                    let chip_cols = 3usize;
                    let c_gap = 6.0f32;
                    let chip_w = ((chips_avail_w - c_gap * (chip_cols - 1) as f32) / chip_cols as f32).max(52.0);
                    let chip_h = 26.0f32;
                    let chip_rows = (grp_metrics.len() + chip_cols - 1) / chip_cols;
                    let grid_total_h = chip_rows as f32 * chip_h + chip_rows.saturating_sub(1) as f32 * 5.0;
                    let grid_top_y = rr.y + (rr.h - grid_total_h) * 0.5;

                    for (mi, &mk) in grp_metrics.iter().enumerate() {
                        let mc = mi % chip_cols;
                        let mr = mi / chip_cols;
                        let cx = chips_x + mc as f32 * (chip_w + c_gap);
                        let cy = grid_top_y + mr as f32 * (chip_h + 5.0);
                        let cr = HitRect::new(cx, cy, chip_w, chip_h);
                        let on = cfg.sys_monitor_metrics.contains(&mk);
                        let vis_c = if suppress_hits {
                            ControlVisualState::Rest
                        } else {
                            Self::item_state(hits.len(), hovered, pressed, false)
                        };
                        let c_bg = if on {
                            tone_col.with_alpha(if vis_c == ControlVisualState::Pressed {
                                0.28
                            } else if vis_c == ControlVisualState::Hover {
                                0.23
                            } else {
                                0.16
                            })
                        } else if vis_c == ControlVisualState::Pressed {
                            fc.card_hover
                        } else if vis_c == ControlVisualState::Hover {
                            fc.ctrl_bg
                        } else {
                            fc.card_bg
                        };
                        let c_border = if on {
                            tone_col.with_alpha(0.80)
                        } else if vis_c == ControlVisualState::Hover {
                            fc.ctrl_border
                        } else {
                            fc.ctrl_border.with_alpha(0.55)
                        };
                        fill_round_rect(dc, cr.x, cr.y, cr.w, cr.h, 5.5, c_bg);
                        stroke_round_rect(
                            dc,
                            cr.x + 0.5,
                            cr.y + 0.5,
                            cr.w - 1.0,
                            cr.h - 1.0,
                            5.5,
                            1.0,
                            c_border,
                        );
                        // Small check dot on left
                        let chk_x = cr.x + 9.0;
                        let chk_y = cr.y + cr.h * 0.5;
                        if on {
                            fill_circle(dc, chk_x, chk_y, 3.5, tone_col);
                        } else {
                            fill_circle(dc, chk_x, chk_y, 3.0, fc.ink_secondary.with_alpha(0.28));
                        }
                        let live_v = metric_live_short(mk, &live_sys, cfg, lang);
                        let show_val = chip_w >= 88.0 && live_v != "—" && grp_metrics.len() > 1;
                        let lbl_w = if show_val {
                            (chip_w - 52.0).max(24.0)
                        } else {
                            (chip_w - 22.0).max(24.0)
                        };
                        draw_text(
                            dc,
                            metric_chip_label(mk, lang),
                            if on { &engine.fonts.caption_bold_left } else { &engine.fonts.caption_left },
                            cr.x + 17.0,
                            cr.y,
                            lbl_w,
                            cr.h,
                            if on { fc.ink_primary } else { fc.ink_secondary },
                        );
                        if show_val {
                            draw_text(
                                dc,
                                &live_v,
                                &engine.fonts.caption,
                                cr.x + chip_w - 46.0,
                                cr.y,
                                40.0,
                                cr.h,
                                if on { tone_col } else { fc.ink_secondary.with_alpha(0.65) },
                            );
                        }
                        if !suppress_hits {
                            Self::push_named_hit(hits,clip,cr,SettingAct::ToggleMonitorMetric(mk),metric_chip_label(mk, lang),Role::Toggle(on));
                        }
                    }
                };

                let active_drag = reorder_drag.filter(|d| {
                    d.kind == ReorderListKind::MonitorMetrics
                        && d.from_idx < group_cnt
                        && d.count == group_cnt
                });
                if let Some(drag) = active_drag {
                    let slot_y = list_top_y + drag.target_idx as f32 * row_pitch;
                    fill_round_rect(
                        dc,
                        row_x,
                        slot_y,
                        row_w,
                        row_h,
                        7.0,
                        fc.accent.with_alpha(0.08),
                    );
                    stroke_round_rect(
                        dc,
                        row_x + 0.75,
                        slot_y + 0.75,
                        row_w - 1.5,
                        row_h - 1.5,
                        7.0,
                        1.5,
                        fc.accent.with_alpha(0.55),
                    );
                    for (idx, &grp) in groups.iter().enumerate() {
                        if idx == drag.from_idx {
                            continue;
                        }
                        let visual_idx = Self::reorder_visual_slot(idx, drag.from_idx, drag.target_idx);
                        let ry = list_top_y + visual_idx as f32 * row_pitch;
                        draw_group_row(hits, idx, grp, HitRect::new(row_x, ry, row_w, row_h), false, true);
                    }
                    let grp = groups[drag.from_idx];
                    let max_drag_y = list_top_y + (group_cnt.saturating_sub(1) as f32) * row_pitch + 8.0;
                    let drag_y = (drag.cursor_y - drag.grab_offset_y).clamp(list_top_y - 8.0, max_drag_y);
                    draw_group_row(
                        hits,
                        drag.from_idx,
                        grp,
                        HitRect::new(row_x, drag_y, row_w, row_h),
                        true,
                        true,
                    );
                } else {
                    for (idx, &grp) in groups.iter().enumerate() {
                        let ry = list_top_y + idx as f32 * row_pitch;
                        draw_group_row(hits, idx, grp, HitRect::new(row_x, ry, row_w, row_h), false, false);
                    }
                }
                *y += card_h + 10.0;

                // 4. Colors, High-Load Amber Alert, Network Units, Interval & Scope
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E790}",
                    s.mon_colored,
                    s.desc_mon_colored,
                    cfg.sys_monitor_colored,
                    SettingAct::ToggleMonitorColored,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E7BA}",
                    s.mon_high_alert,
                    s.desc_mon_high_alert,
                    cfg.sys_monitor_high_alert,
                    SettingAct::ToggleMonitorHighAlert,
                );
                if cfg.sys_monitor_high_alert {
                    Self::draw_card_seg(
                        hits,
                        clip,
                        engine,
                        dc,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        "\u{EC49}",
                        s.mon_high_threshold,
                        &[
                            (
                                "70%",
                                cfg.sys_monitor_high_threshold == 70,
                                SettingAct::SetMonitorHighThreshold(70),
                            ),
                            (
                                "80%",
                                cfg.sys_monitor_high_threshold == 80,
                                SettingAct::SetMonitorHighThreshold(80),
                            ),
                            (
                                "90%",
                                cfg.sys_monitor_high_threshold == 90,
                                SettingAct::SetMonitorHighThreshold(90),
                            ),
                        ],
                    );
                }
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E968}",
                    s.mon_net_unit,
                    &[
                        (
                            s.mon_net_bytes,
                            !cfg.sys_monitor_net_bits,
                            SettingAct::SetMonitorNetBits(false),
                        ),
                        (
                            s.mon_net_bits,
                            cfg.sys_monitor_net_bits,
                            SettingAct::SetMonitorNetBits(true),
                        ),
                    ],
                );
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E916}",
                    s.mon_interval,
                    &[
                        ("0.5s", cfg.sys_monitor_interval_ms == 500, SettingAct::MonitorInterval(500)),
                        ("1s", cfg.sys_monitor_interval_ms == 1000, SettingAct::MonitorInterval(1000)),
                        ("2s", cfg.sys_monitor_interval_ms == 2000, SettingAct::MonitorInterval(2000)),
                        ("3s", cfg.sys_monitor_interval_ms == 3000, SettingAct::MonitorInterval(3000)),
                        ("5s", cfg.sys_monitor_interval_ms == 5000, SettingAct::MonitorInterval(5000)),
                    ],
                );
    }

    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_ime_page(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        def_cfg: &Config,
        s: &Strings,
        lang: Lang,
        monitors: &[MonitorDesc],
        running_exes: &[String],
        taskbar_drawings: &TaskbarDrawingStatus,
        allows_replacement: bool,
        live_sys: &SystemState,
        update_status: &UpdateStatus,
        copied_diag_flash: bool,
        ime_profiles: &[ImeProfileInfo],
        ime_icons: &mut ImeIconCache,
        ime_feedback: Option<&(String, bool)>,
        ime_restarting: bool,
        reorder_drag: Option<&ReorderDragState>,
        reorder_list_meta: &mut Option<ReorderListMeta>,
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        recording: Option<RecordTarget>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
        scale: f32,
    ) {
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E775}",
                    s.comp_ime,
                    s.desc_comp_ime,
                    cfg.show_bar_ime,
                    SettingAct::ToggleBarIme,
                );

                // Installed IME Management Card
                let enabled_cnt = ime_profiles.iter().filter(|p| p.enabled).count();
                let win_space_cnt = ime_profiles
                    .iter()
                    .filter(|p| p.enabled && !is_ime_hidden_in_win_space(p, &cfg.ime_hidden_in_win_space))
                    .count();
                let total_cnt = ime_profiles.len();
                let default_name = ime_profiles
                    .iter()
                    .find(|p| p.is_default)
                    .map(|p| p.description.as_str());
                let summary = if lang == Lang::ZhCn {
                    match default_name {
                        Some(dn) => format!(
                            "已启用 {enabled_cnt} · Win+Space {win_space_cnt} / 共 {total_cnt} 项 · 默认: {dn} · 拖动左侧抓手调整顺序"
                        ),
                        None => format!(
                            "已启用 {enabled_cnt} · Win+Space {win_space_cnt} / 共 {total_cnt} 项 · 默认: 跟随系统语言列表 · 拖动左侧抓手调整顺序"
                        ),
                    }
                } else {
                    match default_name {
                        Some(dn) => format!(
                            "{enabled_cnt} enabled · {win_space_cnt} in Win+Space / {total_cnt} total · Default: {dn}"
                        ),
                        None => format!(
                            "{enabled_cnt} enabled · {win_space_cnt} in Win+Space / {total_cnt} total · Default: Language list"
                        ),
                    }
                };
                let zh_ui = lang == Lang::ZhCn;
                let feedback_h = if ime_feedback.is_some() { 34.0 } else { 0.0 };
                let wrap_actions = w < 460.0;
                let enabled_row_h = if wrap_actions { 116.0 } else { 88.0 };
                let enabled_row_pitch = enabled_row_h + 6.0;
                let disabled_row_h = 58.0f32;
                let disabled_row_pitch = disabled_row_h + 6.0;
                let disabled_cnt = total_cnt.saturating_sub(enabled_cnt);
                let rows_h = if ime_profiles.is_empty() {
                    44.0
                } else {
                    enabled_cnt as f32 * enabled_row_pitch + disabled_cnt as f32 * disabled_row_pitch
                };
                let stack_links = w < 520.0;
                let links_h = if stack_links { 118.0 } else { 42.0 };
                let card_h = 56.0 + feedback_h + rows_h + links_h + 14.0;
                Self::draw_fluent_card(dc, x, *y, w, card_h, fc);

                let ref_w = 88.0f32;
                draw_text(
                    dc,
                    s.sec_ime_installed,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0 - ref_w - 12.0).max(80.0),
                    20.0,
                    fc.ink_primary,
                );
                draw_text(
                    dc,
                    &summary,
                    &engine.fonts.caption_left,
                    x + 16.0,
                    *y + 33.0,
                    (w - 32.0 - ref_w - 12.0).max(80.0),
                    16.0,
                    fc.ink_secondary,
                );
                let r_ref = HitRect::new(x + w - 16.0 - ref_w, *y + 14.0, ref_w, 30.0);
                let st_ref = Self::item_state(hits.len(), hovered, pressed, false);
                Self::draw_fluent_btn(dc, r_ref, 4.0, fc, st_ref);
                draw_text(
                    dc,
                    s.btn_refresh_ime,
                    &engine.fonts.caption_bold_center,
                    r_ref.x,
                    r_ref.y,
                    r_ref.w,
                    r_ref.h,
                    fc.accent,
                );
                Self::push_scroll_hit(hits, clip, r_ref, SettingAct::RefreshImeProfiles, false);

                let mut iy = *y + 56.0;
                if let Some((msg, is_err)) = ime_feedback {
                    let banner_bg = if *is_err {
                        fc.danger.with_alpha(0.14)
                    } else {
                        fc.accent.with_alpha(0.12)
                    };
                    let banner_fg = if *is_err { fc.danger } else { fc.accent };
                    fill_round_rect(dc, x + 16.0, iy, w - 32.0, 26.0, 4.0, banner_bg);
                    draw_text(
                        dc,
                        msg,
                        &engine.fonts.caption_left,
                        x + 24.0,
                        iy,
                        (w - 48.0).max(40.0),
                        26.0,
                        banner_fg,
                    );
                    iy += feedback_h;
                }

                if ime_profiles.is_empty() {
                    draw_text(
                        dc,
                        if zh_ui { "未检测到系统输入法" } else { "No input methods found" },
                        &engine.fonts.caption_center,
                        x + 16.0,
                        iy + 6.0,
                        w - 32.0,
                        32.0,
                        fc.ink_secondary,
                    );
                    iy += 44.0;
                } else {
                    let list_top_y = iy;
                    let row_x = x + 14.0;
                    let row_w = (w - 28.0).max(120.0);
                    let has_grips = enabled_cnt > 1;
                    if has_grips {
                        *reorder_list_meta = Some(ReorderListMeta {
                            kind: ReorderListKind::Ime,
                            list_top_y,
                            row_h: enabled_row_h,
                            row_pitch: enabled_row_pitch,
                            row_x,
                            row_w,
                            count: enabled_cnt,
                        });
                    }

                    let row_y_for = |idx: usize| -> f32 {
                        if idx < enabled_cnt {
                            list_top_y + idx as f32 * enabled_row_pitch
                        } else {
                            list_top_y
                                + enabled_cnt as f32 * enabled_row_pitch
                                + (idx - enabled_cnt) as f32 * disabled_row_pitch
                        }
                    };
                    let row_h_for = |prof: &ImeProfileInfo| -> f32 {
                        if prof.enabled { enabled_row_h } else { disabled_row_h }
                    };

                    let mut draw_ime_row = |hits: &mut Vec<HitItem>,
                                            idx: usize,
                                            prof: &ImeProfileInfo,
                                            rr: HitRect,
                                            is_dragged: bool,
                                            suppress_hits: bool| {
                        let row_bg = if is_dragged {
                            fc.card_hover
                        } else if prof.is_active {
                            fc.card_active
                        } else {
                            fc.ctrl_bg
                        };
                        let row_border = if is_dragged {
                            fc.accent
                        } else if prof.is_active {
                            fc.accent.with_alpha(0.55)
                        } else {
                            fc.ctrl_border
                        };
                        fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 6.0, row_bg);
                        stroke_round_rect(
                            dc,
                            rr.x + 0.5,
                            rr.y + 0.5,
                            rr.w - 1.0,
                            rr.h - 1.0,
                            6.0,
                            if is_dragged { 1.5 } else { 1.0 },
                            row_border,
                        );

                        if has_grips && prof.enabled {
                            let r_grip = HitRect::new(rr.x + 2.0, rr.y, 26.0, 56.0);
                            let grip_st = if suppress_hits {
                                ControlVisualState::Rest
                            } else {
                                Self::item_state(hits.len(), hovered, pressed, false)
                            };
                            let grip_col = if is_dragged {
                                fc.accent
                            } else if grip_st != ControlVisualState::Rest {
                                fc.ink_primary
                            } else {
                                fc.ink_secondary.with_alpha(0.55)
                            };
                            draw_drag_grip(dc, rr.x + 15.0, rr.y + 28.0, grip_col);
                            if !suppress_hits {
                                Self::push_scroll_hit(
                                    hits,
                                    clip,
                                    r_grip,
                                    SettingAct::DragReorder(ReorderListKind::Ime, idx),
                                    false,
                                );
                            }
                        }

                        let ix = rr.x + if has_grips { 30.0 } else { 12.0 };
                        let iy_ic = rr.y + 12.0;
                        fill_round_rect(dc, ix, iy_ic, 32.0, 32.0, 6.0, pal.pill_bg);
                        if let Some(bmp) = ime_icons.get(dc, &prof.icon_file, prof.icon_index) {
                            draw_bitmap(
                                dc,
                                &bmp,
                                D2D_RECT_F {
                                    left: ix + 5.0,
                                    top: iy_ic + 5.0,
                                    right: ix + 27.0,
                                    bottom: iy_ic + 27.0,
                                },
                            );
                        } else {
                            draw_text(
                                dc,
                                ime_lang_badge(prof.lang_id),
                                &engine.fonts.body_bold_center,
                                ix,
                                iy_ic,
                                32.0,
                                32.0,
                                if prof.is_active { fc.accent } else { fc.ink_primary },
                            );
                        }

                        let is_tip = prof.dw_profile_type == 1;
                        let hidden_in_ws = prof.enabled
                            && is_ime_hidden_in_win_space(prof, &cfg.ime_hidden_in_win_space);

                        // Top-right controls: [Active / Switch] + [Enable label + Toggle]
                        let right_anchor = rr.x + rr.w - 12.0;
                        let act_y = rr.y + 14.0;
                        let tog_x = right_anchor - 40.0;
                        let en_lbl_w = if zh_ui { 28.0 } else { 40.0 };
                        let en_lbl_x = tog_x - en_lbl_w - 4.0;
                        let r_tog = HitRect::new(tog_x - 4.0, act_y - 2.0, 48.0, 32.0);
                        let st_t = if suppress_hits {
                            ControlVisualState::Rest
                        } else {
                            Self::item_state(hits.len(), hovered, pressed, false)
                        };
                        draw_text(
                            dc,
                            s.ime_enable_label,
                            &engine.fonts.caption_left,
                            en_lbl_x,
                            act_y,
                            en_lbl_w,
                            28.0,
                            fc.ink_secondary,
                        );
                        let ime_prog = with_ui_anim(if prof.enabled { 1.0 } else { 0.0 }, |anim, en| {
                            anim.toggle_progress(
                                UiAnimState::hash_key(&("ime_tog", &prof.description, prof.lang_id, prof.hkl, idx)),
                                prof.enabled,
                                en,
                            )
                        });
                        draw_fluent_toggle(
                            dc,
                            tog_x,
                            act_y + 4.0,
                            ime_prog,
                            pal,
                            st_t,
                        );
                        if !suppress_hits {
                            Self::push_scroll_hit(
                                hits,
                                clip,
                                r_tog,
                                SettingAct::ToggleImeProfileEnabled(idx),
                                false,
                            );
                        }

                        let mut top_btn_right = en_lbl_x - 10.0;
                        if prof.is_active {
                            let r_act = HitRect::new(top_btn_right - 68.0, act_y + 2.0, 68.0, 24.0);
                            fill_round_rect(dc, r_act.x, r_act.y, r_act.w, r_act.h, 12.0, fc.accent.with_alpha(0.16));
                            draw_text(
                                dc,
                                s.ime_active_now,
                                &engine.fonts.caption_bold_center,
                                r_act.x,
                                r_act.y,
                                r_act.w,
                                r_act.h,
                                fc.accent,
                            );
                            top_btn_right = r_act.x - 8.0;
                        } else if prof.enabled {
                            let r_sw = HitRect::new(top_btn_right - 68.0, act_y, 68.0, 28.0);
                            let st_s = if suppress_hits {
                                ControlVisualState::Rest
                            } else {
                                Self::item_state(hits.len(), hovered, pressed, false)
                            };
                            Self::draw_fluent_btn(dc, r_sw, 4.0, fc, st_s);
                            draw_text(
                                dc,
                                s.ime_switch_to,
                                &engine.fonts.caption_bold_center,
                                r_sw.x,
                                r_sw.y,
                                r_sw.w,
                                r_sw.h,
                                fc.accent,
                            );
                            if !suppress_hits {
                                Self::push_scroll_hit(
                                    hits,
                                    clip,
                                    r_sw,
                                    SettingAct::ActivateImeProfile(idx),
                                    false,
                                );
                            }
                            top_btn_right = r_sw.x - 8.0;
                        }

                        let text_x = ix + 42.0;
                        let text_w = (top_btn_right - text_x - 6.0).max(60.0);
                        let badge_w = if prof.is_default {
                            if zh_ui { 38.0 } else { 52.0 }
                        } else {
                            0.0
                        };
                        let title_raw_w = if prof.is_default {
                            engine.measure_text_width(
                                &prof.description,
                                &engine.fonts.body_bold_left,
                                text_w,
                                20.0,
                            )
                        } else {
                            0.0
                        };
                        let inline_badge = prof.is_default && title_raw_w + 8.0 + badge_w <= text_w;
                        let title_draw_w = if inline_badge {
                            (title_raw_w + 4.0).min(text_w - badge_w - 6.0).max(40.0)
                        } else {
                            text_w
                        };
                        draw_text(
                            dc,
                            &prof.description,
                            &engine.fonts.body_bold_left,
                            text_x,
                            rr.y + 9.0,
                            title_draw_w,
                            20.0,
                            if prof.enabled { fc.ink_primary } else { fc.ink_secondary },
                        );
                        if inline_badge {
                            let bx = text_x + title_raw_w + 8.0;
                            let by = rr.y + 10.0;
                            fill_round_rect(
                                dc,
                                bx,
                                by,
                                badge_w,
                                18.0,
                                9.0,
                                fc.accent.with_alpha(0.16),
                            );
                            stroke_round_rect(
                                dc,
                                bx + 0.5,
                                by + 0.5,
                                badge_w - 1.0,
                                17.0,
                                9.0,
                                1.0,
                                fc.accent.with_alpha(0.45),
                            );
                            draw_text(
                                dc,
                                s.ime_default_badge,
                                &engine.fonts.caption_bold_center,
                                bx,
                                by,
                                badge_w,
                                18.0,
                                fc.accent,
                            );
                        }
                        let mut sub = ime_lang_label(prof.lang_id, zh_ui);
                        if prof.is_default && !inline_badge {
                            sub.push_str(" · ");
                            sub.push_str(s.ime_default_badge);
                        }
                        if prof.is_active {
                            sub.push_str(" · ");
                            sub.push_str(s.ime_active_now);
                        } else if !prof.enabled {
                            sub.push_str(" · ");
                            sub.push_str(s.ime_status_disabled);
                        } else if !is_tip {
                            sub.push_str(" · ");
                            sub.push_str(s.ime_status_layout);
                        }
                        if hidden_in_ws {
                            sub.push_str(" · ");
                            sub.push_str(s.ime_win_space_hidden_sub);
                        }
                        draw_text(
                            dc,
                            &sub,
                            &engine.fonts.caption_left,
                            text_x,
                            rr.y + 30.0,
                            text_w,
                            16.0,
                            fc.ink_secondary,
                        );

                        // Bottom action strip for enabled profiles: [Win+Space visibility] [Set default] [Restart]
                        if prof.enabled {
                            let strip_x0 = if wrap_actions { rr.x + 12.0 } else { text_x };
                            let strip_max_r = rr.x + rr.w - 12.0;
                            let mut cur_x = strip_x0;
                            let mut cur_y = rr.y + 52.0;
                            let btn_h = 26.0f32;

                            // 1. Win+Space visibility chip
                            let ws_w = if zh_ui { 126.0 } else { 142.0 };
                            let r_ws = HitRect::new(cur_x, cur_y, ws_w, btn_h);
                            let st_ws = if suppress_hits {
                                ControlVisualState::Rest
                            } else {
                                Self::item_state(hits.len(), hovered, pressed, false)
                            };
                            let ws_shown = !hidden_in_ws;
                            if ws_shown {
                                let fill_a = match st_ws {
                                    ControlVisualState::Pressed => 0.24,
                                    ControlVisualState::Hover => 0.19,
                                    _ => 0.13,
                                };
                                fill_round_rect(
                                    dc,
                                    r_ws.x,
                                    r_ws.y,
                                    r_ws.w,
                                    r_ws.h,
                                    4.0,
                                    fc.accent.with_alpha(fill_a),
                                );
                                stroke_round_rect(
                                    dc,
                                    r_ws.x + 0.5,
                                    r_ws.y + 0.5,
                                    r_ws.w - 1.0,
                                    r_ws.h - 1.0,
                                    4.0,
                                    1.0,
                                    fc.accent.with_alpha(0.45),
                                );
                            } else {
                                Self::draw_fluent_btn(dc, r_ws, 4.0, fc, st_ws);
                            }
                            let ws_col = if ws_shown {
                                fc.accent
                            } else if st_ws != ControlVisualState::Rest {
                                fc.ink_primary
                            } else {
                                fc.ink_secondary
                            };
                            draw_text(
                                dc,
                                if ws_shown { "\u{E890}" } else { "\u{ED1A}" },
                                &engine.fonts.icon_xs,
                                r_ws.x + 7.0,
                                r_ws.y,
                                15.0,
                                r_ws.h,
                                ws_col,
                            );
                            draw_text(
                                dc,
                                if ws_shown {
                                    s.ime_win_space_shown
                                } else {
                                    s.ime_win_space_hidden
                                },
                                if ws_shown {
                                    &engine.fonts.caption_bold_left
                                } else {
                                    &engine.fonts.caption_left
                                },
                                r_ws.x + 24.0,
                                r_ws.y,
                                r_ws.w - 28.0,
                                r_ws.h,
                                ws_col,
                            );
                            if !suppress_hits {
                                Self::push_scroll_hit(
                                    hits,
                                    clip,
                                    r_ws,
                                    SettingAct::ToggleImeProfileWinSpace(idx),
                                    false,
                                );
                            }
                            cur_x += ws_w + 8.0;

                            // 2. Set default button
                            let def_btn_w = if zh_ui { 78.0 } else { 88.0 };
                            if cur_x + def_btn_w > strip_max_r {
                                cur_x = strip_x0;
                                cur_y += 30.0;
                            }
                            let r_def = HitRect::new(cur_x, cur_y, def_btn_w, btn_h);
                            let st_def = if suppress_hits {
                                ControlVisualState::Rest
                            } else {
                                Self::item_state(hits.len(), hovered, pressed, false)
                            };
                            if prof.is_default {
                                let fill_a = match st_def {
                                    ControlVisualState::Pressed => 0.28,
                                    ControlVisualState::Hover => 0.22,
                                    _ => 0.16,
                                };
                                fill_round_rect(
                                    dc,
                                    r_def.x,
                                    r_def.y,
                                    r_def.w,
                                    r_def.h,
                                    4.0,
                                    fc.accent.with_alpha(fill_a),
                                );
                                stroke_round_rect(
                                    dc,
                                    r_def.x + 0.5,
                                    r_def.y + 0.5,
                                    r_def.w - 1.0,
                                    r_def.h - 1.0,
                                    4.0,
                                    1.0,
                                    fc.accent.with_alpha(0.55),
                                );
                            } else {
                                Self::draw_fluent_btn(dc, r_def, 4.0, fc, st_def);
                            }
                            let def_col = if prof.is_default || st_def != ControlVisualState::Rest {
                                fc.accent
                            } else {
                                fc.ink_secondary
                            };
                            draw_text(
                                dc,
                                if prof.is_default { "\u{E735}" } else { "\u{E734}" },
                                &engine.fonts.icon_xs,
                                r_def.x + 7.0,
                                r_def.y,
                                15.0,
                                r_def.h,
                                def_col,
                            );
                            draw_text(
                                dc,
                                if prof.is_default { s.ime_is_default } else { s.ime_set_default },
                                if prof.is_default {
                                    &engine.fonts.caption_bold_left
                                } else {
                                    &engine.fonts.caption_left
                                },
                                r_def.x + 24.0,
                                r_def.y,
                                r_def.w - 28.0,
                                r_def.h,
                                def_col,
                            );
                            if !suppress_hits {
                                Self::push_scroll_hit(
                                    hits,
                                    clip,
                                    r_def,
                                    SettingAct::ToggleImeProfileDefault(idx),
                                    false,
                                );
                            }
                            cur_x += def_btn_w + 8.0;

                            // 3. Restart IME button (for TSF IME profiles)
                            if is_tip {
                                let rst_w = if ime_restarting {
                                    if zh_ui { 84.0 } else { 96.0 }
                                } else if zh_ui {
                                    64.0
                                } else {
                                    76.0
                                };
                                if cur_x + rst_w > strip_max_r {
                                    cur_x = strip_x0;
                                    cur_y += 30.0;
                                }
                                let r_rst = HitRect::new(cur_x, cur_y, rst_w, btn_h);
                                let st_rst = if suppress_hits || ime_restarting {
                                    ControlVisualState::Rest
                                } else {
                                    Self::item_state(hits.len(), hovered, pressed, false)
                                };
                                Self::draw_fluent_btn(dc, r_rst, 4.0, fc, st_rst);
                                let rst_col = if ime_restarting {
                                    fc.ink_secondary.with_alpha(0.55)
                                } else if st_rst != ControlVisualState::Rest {
                                    fc.accent
                                } else {
                                    fc.ink_primary
                                };
                                draw_text(
                                    dc,
                                    "\u{E72C}",
                                    &engine.fonts.icon_xs,
                                    r_rst.x + 7.0,
                                    r_rst.y,
                                    15.0,
                                    r_rst.h,
                                    rst_col,
                                );
                                draw_text(
                                    dc,
                                    if ime_restarting {
                                        s.ime_btn_restarting
                                    } else {
                                        s.ime_btn_restart
                                    },
                                    &engine.fonts.caption_left,
                                    r_rst.x + 24.0,
                                    r_rst.y,
                                    r_rst.w - 28.0,
                                    r_rst.h,
                                    rst_col,
                                );
                                if !suppress_hits && !ime_restarting {
                                    Self::push_scroll_hit(
                                        hits,
                                        clip,
                                        r_rst,
                                        SettingAct::RestartImeProfile(idx),
                                        false,
                                    );
                                }
                            }
                        }
                    };

                    let active_drag = reorder_drag.filter(|d| {
                        d.kind == ReorderListKind::Ime
                            && has_grips
                            && d.from_idx < enabled_cnt
                            && d.count == enabled_cnt
                            && d.from_idx < ime_profiles.len()
                    });
                    if let Some(drag) = active_drag {
                        let slot_y = list_top_y + drag.target_idx as f32 * enabled_row_pitch;
                        fill_round_rect(
                            dc,
                            row_x,
                            slot_y,
                            row_w,
                            enabled_row_h,
                            6.0,
                            fc.accent.with_alpha(0.08),
                        );
                        stroke_round_rect(
                            dc,
                            row_x + 0.75,
                            slot_y + 0.75,
                            row_w - 1.5,
                            enabled_row_h - 1.5,
                            6.0,
                            1.5,
                            fc.accent.with_alpha(0.55),
                        );
                        for (idx, prof) in ime_profiles.iter().enumerate() {
                            if idx == drag.from_idx {
                                continue;
                            }
                            let ry = if idx < enabled_cnt {
                                let visual_idx = Self::reorder_visual_slot(idx, drag.from_idx, drag.target_idx);
                                list_top_y + visual_idx as f32 * enabled_row_pitch
                            } else {
                                row_y_for(idx)
                            };
                            draw_ime_row(hits, idx, prof, HitRect::new(row_x, ry, row_w, row_h_for(prof)), false, true);
                        }
                        let drag_prof = &ime_profiles[drag.from_idx];
                        let max_drag_y = list_top_y + (enabled_cnt.saturating_sub(1) as f32) * enabled_row_pitch + 10.0;
                        let drag_y = (drag.cursor_y - drag.grab_offset_y)
                            .clamp(list_top_y - 10.0, max_drag_y);
                        draw_ime_row(
                            hits,
                            drag.from_idx,
                            drag_prof,
                            HitRect::new(row_x, drag_y, row_w, enabled_row_h),
                            true,
                            true,
                        );
                    } else {
                        for (idx, prof) in ime_profiles.iter().enumerate() {
                            let ry = row_y_for(idx);
                            draw_ime_row(hits, idx, prof, HitRect::new(row_x, ry, row_w, row_h_for(prof)), false, false);
                        }
                    }
                    iy += enabled_cnt as f32 * enabled_row_pitch + disabled_cnt as f32 * disabled_row_pitch;
                }

                // Bottom rescue + system settings quick links
                let link_lbl_0 = if ime_restarting {
                    s.ime_btn_restarting
                } else {
                    s.ime_btn_restart_service
                };
                let link_lbl_1 = if zh_ui { "Windows 语言与区域设置" } else { "Windows Language Settings" };
                let link_lbl_2 = if zh_ui { "高级键盘与输入设置" } else { "Advanced Keyboard Settings" };
                let (r_l0, r_l1, r_l2) = if stack_links {
                    let fw = (w - 32.0).max(80.0);
                    (
                        HitRect::new(x + 16.0, iy + 4.0, fw, 32.0),
                        HitRect::new(x + 16.0, iy + 42.0, fw, 32.0),
                        HitRect::new(x + 16.0, iy + 80.0, fw, 32.0),
                    )
                } else {
                    let bw = ((w - 52.0) / 3.0).max(80.0);
                    (
                        HitRect::new(x + 16.0, iy + 4.0, bw, 32.0),
                        HitRect::new(x + 16.0 + bw + 10.0, iy + 4.0, bw, 32.0),
                        HitRect::new(x + 16.0 + (bw + 10.0) * 2.0, iy + 4.0, bw, 32.0),
                    )
                };
                let st_l0 = if ime_restarting {
                    ControlVisualState::Rest
                } else {
                    Self::item_state(hits.len(), hovered, pressed, false)
                };
                Self::draw_fluent_btn(dc, r_l0, 4.0, fc, st_l0);
                draw_text(
                    dc,
                    link_lbl_0,
                    &engine.fonts.caption_center,
                    r_l0.x,
                    r_l0.y,
                    r_l0.w,
                    r_l0.h,
                    if ime_restarting {
                        fc.ink_secondary.with_alpha(0.55)
                    } else if st_l0 != ControlVisualState::Rest {
                        fc.accent
                    } else {
                        fc.ink_primary
                    },
                );
                if !ime_restarting {
                    Self::push_scroll_hit(
                        hits,
                        clip,
                        r_l0,
                        SettingAct::RestartTextInputService,
                        false,
                    );
                }
                let st_l1 = Self::item_state(hits.len(), hovered, pressed, false);
                Self::draw_fluent_btn(dc, r_l1, 4.0, fc, st_l1);
                draw_text(
                    dc,
                    link_lbl_1,
                    &engine.fonts.caption_center,
                    r_l1.x,
                    r_l1.y,
                    r_l1.w,
                    r_l1.h,
                    fc.ink_primary,
                );
                Self::push_scroll_hit(
                    hits,
                    clip,
                    r_l1,
                    SettingAct::OpenSystemUri("ms-settings:regionlanguage"),
                    false,
                );
                let st_l2 = Self::item_state(hits.len(), hovered, pressed, false);
                Self::draw_fluent_btn(dc, r_l2, 4.0, fc, st_l2);
                draw_text(
                    dc,
                    link_lbl_2,
                    &engine.fonts.caption_center,
                    r_l2.x,
                    r_l2.y,
                    r_l2.w,
                    r_l2.h,
                    fc.ink_primary,
                );
                Self::push_scroll_hit(
                    hits,
                    clip,
                    r_l2,
                    SettingAct::OpenSystemUri("ms-settings:typing"),
                    false,
                );
                *y += card_h + 10.0;
    }

    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_notifications_page(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        def_cfg: &Config,
        s: &Strings,
        lang: Lang,
        monitors: &[MonitorDesc],
        running_exes: &[String],
        taskbar_drawings: &TaskbarDrawingStatus,
        allows_replacement: bool,
        live_sys: &SystemState,
        update_status: &UpdateStatus,
        copied_diag_flash: bool,
        ime_profiles: &[ImeProfileInfo],
        ime_icons: &mut ImeIconCache,
        ime_feedback: Option<&(String, bool)>,
        reorder_drag: Option<&ReorderDragState>,
        reorder_list_meta: &mut Option<ReorderListMeta>,
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        recording: Option<RecordTarget>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
        scale: f32,
    ) {
                Self::draw_section_heading(engine, dc, fc, x, y, w, s.grp_notif_takeover);
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E7E7}",
                    s.sec_notif_takeover_enable,
                    s.desc_notif_takeover_enable,
                    cfg.notif_takeover_enabled,
                    SettingAct::ToggleNotifTakeover,
                );
                Self::draw_card_combo_desc(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E72E}",
                    s.sec_notif_takeover_mode,
                    s.desc_notif_takeover_mode,
                    ComboId::NotifTakeoverMode,
                    &[
                        (s.notif_mode_auto, cfg.notif_takeover_mode == NotifTakeoverMode::Auto, SettingAct::NotifTakeoverMode(NotifTakeoverMode::Auto)),
                        (s.notif_mode_focus, cfg.notif_takeover_mode == NotifTakeoverMode::FocusAssist, SettingAct::NotifTakeoverMode(NotifTakeoverMode::FocusAssist)),
                        (s.notif_mode_window_hide, cfg.notif_takeover_mode == NotifTakeoverMode::WindowHide, SettingAct::NotifTakeoverMode(NotifTakeoverMode::WindowHide)),
                    ],
                );
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E740}",
                    s.sec_notif_banner_fullscreen,
                    &[
                        (s.fs_suppress, cfg.notif_banner_fullscreen == NotifFullscreenBehavior::Suppress, SettingAct::NotifBannerFullscreen(NotifFullscreenBehavior::Suppress)),
                        (s.fs_redirect_other_screen, cfg.notif_banner_fullscreen == NotifFullscreenBehavior::RedirectToOtherScreen, SettingAct::NotifBannerFullscreen(NotifFullscreenBehavior::RedirectToOtherScreen)),
                        (s.fs_compact_pill, cfg.notif_banner_fullscreen == NotifFullscreenBehavior::CompactPill, SettingAct::NotifBannerFullscreen(NotifFullscreenBehavior::CompactPill)),
                        (s.fs_show_normal, cfg.notif_banner_fullscreen == NotifFullscreenBehavior::ShowNormal, SettingAct::NotifBannerFullscreen(NotifFullscreenBehavior::ShowNormal)),
                    ],
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E767}",
                    s.sec_notif_takeover_sound,
                    s.desc_notif_takeover_sound,
                    cfg.notif_takeover_play_sound,
                    SettingAct::ToggleNotifTakeoverSound,
                );
                if cfg.notif_takeover_play_sound {
                    let sound_preset_desc = if cfg.notif_takeover_sound_preset == NotifSoundPreset::Custom {
                        if lang == Lang::ZhCn {
                            "支持选择本地 .wav 音频文件作为接管提示音"
                        } else {
                            "Use a local .wav file for incoming takeover notifications"
                        }
                    } else if lang == Lang::ZhCn {
                        "可在 5 套内置合成轻柔音效、系统默认音或自定义 WAV 间切换"
                    } else {
                        "Choose from 5 built-in chimes, Windows default sound, or a custom WAV"
                    };
                    Self::draw_card_combo_desc(
                        hits,
                        clip,
                        engine,
                        dc,
                        fc,
                        hovered,
                        pressed,
                        open_combo,
                        pending_combo,
                        x,
                        y,
                        w,
                        "\u{E8D6}",
                        s.sec_notif_takeover_sound_preset,
                        sound_preset_desc,
                        ComboId::NotifSoundPreset,
                        &[
                            (s.sound_preset_soft_chime, cfg.notif_takeover_sound_preset == NotifSoundPreset::SoftChime, SettingAct::NotifSoundPreset(NotifSoundPreset::SoftChime)),
                            (s.sound_preset_crystal, cfg.notif_takeover_sound_preset == NotifSoundPreset::Crystal, SettingAct::NotifSoundPreset(NotifSoundPreset::Crystal)),
                            (s.sound_preset_marimba, cfg.notif_takeover_sound_preset == NotifSoundPreset::Marimba, SettingAct::NotifSoundPreset(NotifSoundPreset::Marimba)),
                            (s.sound_preset_double_bell, cfg.notif_takeover_sound_preset == NotifSoundPreset::DoubleBell, SettingAct::NotifSoundPreset(NotifSoundPreset::DoubleBell)),
                            (s.sound_preset_water_drop, cfg.notif_takeover_sound_preset == NotifSoundPreset::WaterDrop, SettingAct::NotifSoundPreset(NotifSoundPreset::WaterDrop)),
                            (s.sound_preset_system_default, cfg.notif_takeover_sound_preset == NotifSoundPreset::SystemDefault, SettingAct::NotifSoundPreset(NotifSoundPreset::SystemDefault)),
                            (s.sound_preset_custom, cfg.notif_takeover_sound_preset == NotifSoundPreset::Custom, SettingAct::NotifSoundPreset(NotifSoundPreset::Custom)),
                        ],
                    );
                    if cfg.notif_takeover_sound_preset == NotifSoundPreset::Custom {
                        let raw_path = cfg.notif_takeover_custom_sound_path.trim();
                        let file_desc = if raw_path.is_empty() {
                            if lang == Lang::ZhCn {
                                "尚未选择文件，当前将回退播放「轻柔双音」".to_string()
                            } else {
                                "No file selected yet (falls back to Soft Chime)".to_string()
                            }
                        } else {
                            let p = std::path::Path::new(raw_path);
                            let base = p.file_name().and_then(|n| n.to_str()).unwrap_or(raw_path);
                            if crate::services::notif_takeover::is_valid_wav_file(p) {
                                if lang == Lang::ZhCn {
                                    format!("当前文件：{base}")
                                } else {
                                    format!("Current file: {base}")
                                }
                            } else if lang == Lang::ZhCn {
                                format!("文件不存在或不是有效 WAV：{base}（将回退默认音）")
                            } else {
                                format!("Missing or invalid WAV: {base} (falls back to Soft Chime)")
                            }
                        };
                        Self::draw_card_dual_action(
                            hits,
                            clip,
                            engine,
                            dc,
                            fc,
                            hovered,
                            pressed,
                            x,
                            y,
                            w,
                            "\u{E8E5}",
                            s.sec_notif_custom_sound_file,
                            &file_desc,
                            (s.btn_pick_custom_sound, ActionBtnStyle::Neutral, SettingAct::PickCustomNotifSound),
                            (s.btn_preview_sound, ActionBtnStyle::Accent, SettingAct::PreviewNotifSound),
                        );
                    } else {
                        let cur_name = match cfg.notif_takeover_sound_preset {
                            NotifSoundPreset::SoftChime => s.sound_preset_soft_chime,
                            NotifSoundPreset::Crystal => s.sound_preset_crystal,
                            NotifSoundPreset::Marimba => s.sound_preset_marimba,
                            NotifSoundPreset::DoubleBell => s.sound_preset_double_bell,
                            NotifSoundPreset::WaterDrop => s.sound_preset_water_drop,
                            NotifSoundPreset::SystemDefault => s.sound_preset_system_default,
                            NotifSoundPreset::Custom => s.sound_preset_custom,
                        };
                        let preview_desc = if lang == Lang::ZhCn {
                            format!("当前已选：{cur_name}")
                        } else {
                            format!("Selected: {cur_name}")
                        };
                        Self::draw_card_action(
                            hits,
                            clip,
                            engine,
                            dc,
                            fc,
                            hovered,
                            pressed,
                            x,
                            y,
                            w,
                            "\u{E768}",
                            s.sec_notif_preview_sound,
                            &preview_desc,
                            s.btn_preview_sound,
                            fc.accent,
                            SettingAct::PreviewNotifSound,
                        );
                    }
                }
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E8BD}",
                    s.sec_notif_takeover_im_flash,
                    s.desc_notif_takeover_im_flash,
                    cfg.notif_takeover_im_flash,
                    SettingAct::ToggleNotifTakeoverImFlash,
                );
                if !cfg.notif_banner_blocked_apps.is_empty() {
                    Self::draw_section_heading(engine, dc, fc, x, y, w, s.grp_notif_blocked_apps);
                    let blocked_desc = if lang == Lang::ZhCn {
                        "该应用通知当前已静默横幅弹窗（仍可在通知中心查看）"
                    } else {
                        "Banner popups muted for this app (still kept in Notification Center)"
                    };
                    let unmute_btn = if lang == Lang::ZhCn { "取消静默" } else { "Unmute" };
                    for app in &cfg.notif_banner_blocked_apps {
                        Self::draw_card_action(
                            hits,
                            clip,
                            engine,
                            dc,
                            fc,
                            hovered,
                            pressed,
                            x,
                            y,
                            w,
                            "\u{E74F}",
                            app,
                            blocked_desc,
                            unmute_btn,
                            fc.danger,
                            SettingAct::RemoveNotifBlockedApp(app.clone()),
                        );
                    }
                }

                Self::draw_section_heading(engine, dc, fc, x, y, w, s.grp_notif_center_badge);
                let dnd_desc = if lang == Lang::ZhCn {
                    "开启后静默收起横幅弹窗，通知铃铛显示请勿打扰标识"
                } else {
                    "Silences toast popups and displays the DND badge on the notification bell"
                };
                Self::draw_card_toggle_group(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    &[
                        ("\u{EA8F}", s.comp_notifications, s.desc_comp_notif, cfg.show_bar_notifications, SettingAct::ToggleBarNotif),
                        ("\u{E708}", s.dnd, dnd_desc, cfg.dnd_enabled, SettingAct::ToggleDndSetting),
                    ],
                );
                Self::draw_fluent_card(dc, x, *y, w, 54.0, fc);
                draw_dnd_bell_zz(engine, dc, x + 16.0, *y + 13.0, 28.0, 28.0, fc.accent, cfg.dnd_enabled);
                draw_text(
                    dc,
                    if cfg.dnd_enabled {
                        s.notif_dnd_on_tip
                    } else {
                        s.notif_dnd_off_tip
                    },
                    &engine.fonts.body,
                    x + 54.0,
                    *y,
                    w - 72.0,
                    54.0,
                    fc.ink_secondary,
                );
                *y += 64.0;

                // Live miniature bell + badge preview card
                let bcard_h = 64.0;
                Self::draw_fluent_card(dc, x, *y, w, bcard_h, fc);
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "任务栏角标实时预览" } else { "Taskbar badge preview" },
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 10.0,
                    (w - 196.0).max(80.0),
                    20.0,
                    fc.ink_primary,
                );
                let badge_desc = match cfg.notif_badge_style {
                    NotifBadgeStyle::Count => if lang == Lang::ZhCn { "存在 3 条未读通知时显示精确数量胶囊" } else { "Shows unread count pill when 3 notifications exist" },
                    NotifBadgeStyle::Dot => if lang == Lang::ZhCn { "存在未读通知时仅显示极简角标圆点" } else { "Shows minimal accent dot when unread notifications exist" },
                    NotifBadgeStyle::Hidden => if lang == Lang::ZhCn { "有未读通知时保持图标纯净无角标" } else { "Keeps notification bell clean without badge" },
                };
                draw_text(
                    dc,
                    badge_desc,
                    &engine.fonts.caption_left,
                    x + 16.0,
                    *y + 32.0,
                    (w - 196.0).max(80.0),
                    20.0,
                    fc.ink_secondary,
                );
                let pill_w = 148.0;
                let pill_h = 36.0;
                let pill_x = x + w - pill_w - 16.0;
                let pill_y = *y + (bcard_h - pill_h) * 0.5;
                let strip_bg = if fc.dark { Rgba::new(18, 22, 30, 0.92) } else { Rgba::new(236, 240, 248, 0.96) };
                fill_round_rect(dc, pill_x, pill_y, pill_w, pill_h, 9.0, strip_bg);
                stroke_round_rect(dc, pill_x + 0.5, pill_y + 0.5, pill_w - 1.0, pill_h - 1.0, 9.0, 1.0, fc.card_border);
                draw_text(dc, "\u{E701}", &engine.fonts.icon_xs, pill_x + 12.0, pill_y, 16.0, pill_h, fc.ink_secondary);
                draw_text(dc, "16:40", &engine.fonts.clock_date, pill_x + 36.0, pill_y, 46.0, pill_h, fc.ink_primary);
                let bx = pill_x + 98.0;
                let by = pill_y + (pill_h - 24.0) * 0.5;
                fill_round_rect(dc, bx, by, 34.0, 24.0, 6.0, fc.card_hover);
                draw_text(dc, "\u{EA8F}", &engine.fonts.icon_xs, bx, by, 34.0, 24.0, fc.ink_primary);
                match cfg.notif_badge_style {
                    NotifBadgeStyle::Count => {
                        fill_round_rect(dc, bx + 20.0, by - 2.0, 15.0, 13.0, 6.5, fc.accent);
                        draw_text(dc, "3", &engine.fonts.caption_bold_center, bx + 20.0, by - 2.0, 15.0, 13.0, fc.accent_text);
                    }
                    NotifBadgeStyle::Dot => {
                        fill_circle(dc, bx + 25.0, by + 5.0, 3.8, fc.accent);
                    }
                    NotifBadgeStyle::Hidden => {}
                }
                *y += bcard_h + 10.0;

                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{EA8F}",
                    s.sec_notif_badge_style,
                    &[
                        (
                            s.notif_badge_count,
                            cfg.notif_badge_style == NotifBadgeStyle::Count,
                            SettingAct::NotifBadgeStyleMode(NotifBadgeStyle::Count),
                        ),
                        (
                            s.notif_badge_dot,
                            cfg.notif_badge_style == NotifBadgeStyle::Dot,
                            SettingAct::NotifBadgeStyleMode(NotifBadgeStyle::Dot),
                        ),
                        (
                            s.notif_badge_hidden,
                            cfg.notif_badge_style == NotifBadgeStyle::Hidden,
                            SettingAct::NotifBadgeStyleMode(NotifBadgeStyle::Hidden),
                        ),
                    ],
                );

                Self::draw_card_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_notif_panel_width,
                    &format!("{} px", cfg.notif_panel_width),
                    ((cfg.notif_panel_width - 340) as f32 / 180.0).clamp(0.0, 1.0),
                    cfg.notif_panel_width != def_cfg.notif_panel_width,
                    SettingAct::NotifPanelWidth,
                    SettingAct::ResetNotifPanelWidth,
                );

                let d_grp = if lang == Lang::ZhCn { "将同一个应用的未读通知折叠聚合为一组" } else { "Group unread notifications from the same app together" };
                let d_exp = if lang == Lang::ZhCn { "打开通知中心时默认展开应用分组内全部条目" } else { "Show all notifications inside each app group automatically" };
                let d_img = if lang == Lang::ZhCn { "在通知卡片中展示应用推送的横幅大图和内嵌图片" } else { "Display hero and inline preview images inside notification cards" };
                let mut list_toggles = vec![
                    ("\u{E8FD}", s.sec_notif_group_by_app, d_grp, cfg.notif_group_by_app, SettingAct::ToggleNotifGroupByApp),
                ];
                if cfg.notif_group_by_app {
                    list_toggles.push(("\u{E70D}", s.sec_notif_expand_groups, d_exp, cfg.notif_expand_groups_default, SettingAct::ToggleNotifExpandGroupsDefault));
                }
                list_toggles.push(("\u{EB9F}", s.sec_notif_show_images, d_img, cfg.notif_show_images, SettingAct::ToggleNotifShowImages));
                Self::draw_card_toggle_group(
                    hits, clip, engine, dc, pal, fc, hovered, pressed, x, y, w, &list_toggles,
                );

                *y += 6.0;
                draw_text(
                    dc,
                    s.grp_notif_history,
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                let hist_custom_label = match cfg.notif_history_limit {
                    0 | 100 | 300 | 500 | 1000 | 2000 | 5000 => None,
                    n => Some(if lang == Lang::ZhCn {
                        format!("{n} 条（自定义）")
                    } else {
                        format!("{n} items (Custom)")
                    }),
                };
                let mut hist_opts: Vec<(&str, bool, SettingAct)> = if lang == Lang::ZhCn {
                    vec![
                        ("100 条", cfg.notif_history_limit == 100, SettingAct::NotifHistoryLimit(100)),
                        ("300 条（默认）", cfg.notif_history_limit == 300, SettingAct::NotifHistoryLimit(300)),
                        ("500 条", cfg.notif_history_limit == 500, SettingAct::NotifHistoryLimit(500)),
                        ("1000 条", cfg.notif_history_limit == 1000, SettingAct::NotifHistoryLimit(1000)),
                        ("2000 条", cfg.notif_history_limit == 2000, SettingAct::NotifHistoryLimit(2000)),
                        ("5000 条", cfg.notif_history_limit == 5000, SettingAct::NotifHistoryLimit(5000)),
                        (s.notif_history_unlimited, cfg.notif_history_limit == 0, SettingAct::NotifHistoryLimit(0)),
                    ]
                } else {
                    vec![
                        ("100 items", cfg.notif_history_limit == 100, SettingAct::NotifHistoryLimit(100)),
                        ("300 items (Default)", cfg.notif_history_limit == 300, SettingAct::NotifHistoryLimit(300)),
                        ("500 items", cfg.notif_history_limit == 500, SettingAct::NotifHistoryLimit(500)),
                        ("1000 items", cfg.notif_history_limit == 1000, SettingAct::NotifHistoryLimit(1000)),
                        ("2000 items", cfg.notif_history_limit == 2000, SettingAct::NotifHistoryLimit(2000)),
                        ("5000 items", cfg.notif_history_limit == 5000, SettingAct::NotifHistoryLimit(5000)),
                        (s.notif_history_unlimited, cfg.notif_history_limit == 0, SettingAct::NotifHistoryLimit(0)),
                    ]
                };
                if let Some(ref custom_lbl) = hist_custom_label {
                    hist_opts.push((
                        custom_lbl.as_str(),
                        true,
                        SettingAct::NotifHistoryLimit(cfg.notif_history_limit),
                    ));
                }
                Self::draw_card_combo_desc(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E81C}",
                    s.sec_notif_history_limit,
                    s.desc_notif_history_limit,
                    ComboId::NotifHistoryLimit,
                    &hist_opts,
                );
    }
}
