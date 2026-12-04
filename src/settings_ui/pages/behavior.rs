use super::super::*;

impl SettingsWindow {
    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_interaction_page(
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
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "悬停预览" } else { "Hover Preview" },
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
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
                    "\u{E8B9}",
                    s.sec_thumbnails,
                    if lang == Lang::ZhCn {
                        "鼠标悬停在任务栏应用图标上时显示实时窗口缩略图"
                    } else {
                        "Show live DWM window thumbnails when hovering over taskbar app icons"
                    },
                    cfg.show_thumbnails,
                    SettingAct::ToggleThumbs,
                );
                if cfg.show_thumbnails {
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
                        s.sec_thumb_delay,
                        &format!("{} ms", cfg.thumb_hover_delay_ms),
                        ((cfg.thumb_hover_delay_ms as f32 - 50.0) / 1450.0).clamp(0.0, 1.0),
                        cfg.thumb_hover_delay_ms != def_cfg.thumb_hover_delay_ms,
                        SettingAct::ThumbDelay,
                        SettingAct::ResetThumbDelay,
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
                        "\u{E890}",
                        s.sec_aero_peek,
                        if lang == Lang::ZhCn {
                            "鼠标移至缩略图卡片上时临时透视其他窗口以聚焦预览目标"
                        } else {
                            "Temporarily peek at the hovered window while resting over its thumbnail"
                        },
                        cfg.aero_peek_enabled,
                        SettingAct::ToggleAeroPeek,
                    );
                }
                *y += 8.0;
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "鼠标中键" } else { "Middle-Click" },
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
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
                    "\u{E962}",
                    if lang == Lang::ZhCn { "任务栏应用图标中键" } else { "Taskbar icon middle-click" },
                    if lang == Lang::ZhCn {
                        "中键点击任务栏或溢出面板中的应用图标时执行的操作"
                    } else {
                        "Action when middle-clicking an app icon on the taskbar or overflow list"
                    },
                    ComboId::MiddleClickAction,
                    &[
                        (
                            if lang == Lang::ZhCn { "新建窗口实例" } else { "Launch new instance" },
                            cfg.taskbar_middle_click == MiddleClickAction::LaunchNew,
                            SettingAct::MiddleClickApp(MiddleClickAction::LaunchNew),
                        ),
                        (
                            if lang == Lang::ZhCn { "关闭活动窗口" } else { "Close active window" },
                            cfg.taskbar_middle_click == MiddleClickAction::CloseWindow,
                            SettingAct::MiddleClickApp(MiddleClickAction::CloseWindow),
                        ),
                        (
                            if lang == Lang::ZhCn { "最小化 / 还原窗口" } else { "Minimize / Restore" },
                            cfg.taskbar_middle_click == MiddleClickAction::MinimizeOrRestore,
                            SettingAct::MiddleClickApp(MiddleClickAction::MinimizeOrRestore),
                        ),
                        (
                            if lang == Lang::ZhCn { "不执行操作" } else { "Do nothing" },
                            cfg.taskbar_middle_click == MiddleClickAction::None,
                            SettingAct::MiddleClickApp(MiddleClickAction::None),
                        ),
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
                    "\u{E8BB}",
                    if lang == Lang::ZhCn { "中键窗口缩略图直接关闭" } else { "Middle-click thumbnail closes window" },
                    if lang == Lang::ZhCn {
                        "中键点击悬停预览缩略图卡片时直接关闭对应窗口"
                    } else {
                        "Close the target window immediately when middle-clicking its thumbnail preview"
                    },
                    cfg.middle_click_thumb_close,
                    SettingAct::ToggleMiddleClickThumbClose,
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
                    "\u{E74F}",
                    if lang == Lang::ZhCn { "中键音量胶囊切换静音" } else { "Middle-click audio capsule mutes" },
                    if lang == Lang::ZhCn {
                        "中键点击右下角音量 / 状态胶囊快速切换系统静音"
                    } else {
                        "Toggle system audio mute when middle-clicking the taskbar audio capsule"
                    },
                    cfg.middle_click_qs_mute,
                    SettingAct::ToggleMiddleClickQsMute,
                );
    }

    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_auto_hide_page(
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
                    "\u{E740}",
                    s.sec_auto_hide,
                    s.desc_auto_hide,
                    cfg.auto_hide,
                    SettingAct::ToggleAutoHide,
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
                    "\u{E73F}",
                    s.sec_fullscreen_avoid,
                    s.desc_fullscreen_avoid,
                    cfg.fullscreen_avoidance,
                    SettingAct::ToggleFullscreenAvoid,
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
                    "\u{E765}",
                    s.sec_autohide_wake_win,
                    s.desc_autohide_wake_win,
                    cfg.auto_hide_wake_on_win_key,
                    SettingAct::ToggleAutoHideWakeOnWinKey,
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
                    s.sec_autohide_trigger_px,
                    &format!("{} px", cfg.auto_hide_trigger_px),
                    ((cfg.auto_hide_trigger_px as f32 - 1.0) / 11.0).clamp(0.0, 1.0),
                    cfg.auto_hide_trigger_px != def_cfg.auto_hide_trigger_px,
                    SettingAct::AutoHideTriggerPx,
                    SettingAct::ResetAutoHideTriggerPx,
                );
                {
                    let gauge_h = 116.0;
                    Self::draw_fluent_card(dc, x, *y, w, gauge_h, fc);
                    let gx = x + 16.0;
                    let gw = (w - 32.0).max(80.0);
                    let top_edge = cfg.bar_edge == BarEdge::Top;
                    let trigger_px = cfg.auto_hide_trigger_px.clamp(1, 12);
                    let is_drag = dragging_slider == Some(&SettingAct::AutoHideTriggerPx);
                    let gauge_label = if lang == Lang::ZhCn {
                        format!(
                            "边缘热区纵轴标尺：{} px（{}边缘 · 纵轴 0–12 px 放大 5×；拖动时屏幕边缘同步亮线）",
                            trigger_px,
                            if top_edge { "顶部" } else { "底部" }
                        )
                    } else {
                        format!(
                            "Vertical Hotzone Ruler: {} px ({} edge · 5× vertical 0–12 px; live screen guide while dragging)",
                            trigger_px,
                            if top_edge { "Top" } else { "Bottom" }
                        )
                    };
                    draw_text(
                        dc,
                        &gauge_label,
                        &engine.fonts.caption_left,
                        gx,
                        *y + 8.0,
                        gw,
                        18.0,
                        fc.ink_secondary,
                    );

                    let plot_y = *y + 34.0;
                    let plot_h = 60.0;
                    let show_actual_pane = gw >= 360.0;
                    let side_w = if show_actual_pane {
                        (gw * 0.30).clamp(126.0, 178.0)
                    } else {
                        0.0
                    };
                    let left_w = if show_actual_pane {
                        (gw - side_w - 12.0).max(160.0)
                    } else {
                        gw
                    };
                    let well_bg = if fc.dark {
                        Rgba::new(255, 255, 255, 0.03)
                    } else {
                        Rgba::new(0, 0, 0, 0.024)
                    };
                    let bezel_col = if fc.dark {
                        Rgba::new(255, 255, 255, 0.52)
                    } else {
                        Rgba::new(24, 30, 40, 0.42)
                    };

                    // Left: 5x vertical cross-section ruler (ticks strictly match vertical thickness axis).
                    let box_x = gx + 40.0;
                    let box_w = (left_w - 40.0).max(60.0);
                    let box_y = plot_y;
                    let box_h = plot_h;
                    fill_round_rect(dc, box_x, box_y, box_w, box_h, 5.0, well_bg);
                    stroke_round_rect(
                        dc,
                        box_x + 0.5,
                        box_y + 0.5,
                        box_w - 1.0,
                        box_h - 1.0,
                        5.0,
                        1.0,
                        fc.card_border,
                    );

                    for p in 1..=11 {
                        let ty = Self::edge_hotzone_ruler_y(box_y, box_h, p as f32, top_edge);
                        fill_rect(dc, box_x - 3.0, ty - 0.5, 3.0, 1.0, fc.divider);
                    }
                    for (px_mark, lbl) in [(0.0f32, "0px"), (4.0, "4px"), (8.0, "8px"), (12.0, "12px")]
                    {
                        let ty = Self::edge_hotzone_ruler_y(box_y, box_h, px_mark, top_edge);
                        fill_rect(
                            dc,
                            box_x - 5.0,
                            ty - 0.5,
                            5.0,
                            1.0,
                            fc.ink_secondary.with_alpha(0.65),
                        );
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.clock_date,
                            gx,
                            ty - 6.0,
                            32.0,
                            12.0,
                            fc.ink_secondary,
                        );
                        if px_mark > 0.0 && px_mark < 12.0 {
                            fill_rect(
                                dc,
                                box_x + 1.0,
                                ty - 0.5,
                                (box_w - 2.0).max(1.0),
                                1.0,
                                fc.divider,
                            );
                        }
                    }

                    let (band_top, band_h, active_y) =
                        Self::edge_hotzone_band_layout(box_y, box_h, trigger_px, top_edge);
                    let edge_y = Self::edge_hotzone_ruler_y(box_y, box_h, 0.0, top_edge);
                    fill_rect(
                        dc,
                        box_x + 1.0,
                        band_top,
                        (box_w - 2.0).max(1.0),
                        band_h,
                        fc.accent.with_alpha(if is_drag { 0.34 } else { 0.22 }),
                    );
                    let thresh_y = if top_edge {
                        (active_y - 1.5).max(box_y)
                    } else {
                        (active_y - 0.5).min(box_y + box_h - 2.0)
                    };
                    fill_rect(
                        dc,
                        box_x + 1.0,
                        thresh_y,
                        (box_w - 2.0).max(1.0),
                        2.0,
                        fc.accent,
                    );
                    fill_rect(dc, box_x - 6.0, active_y - 1.0, 6.0, 2.0, fc.accent);
                    let bezel_y = if top_edge { box_y } else { box_y + box_h - 2.0 };
                    fill_rect(
                        dc,
                        box_x + 1.0,
                        bezel_y,
                        (box_w - 2.0).max(1.0),
                        2.0,
                        bezel_col,
                    );

                    if box_w >= 96.0 {
                        let badge_w = 40.0;
                        let badge_h = 16.0;
                        let badge_x = box_x + box_w - badge_w - 6.0;
                        let badge_y = (active_y - badge_h * 0.5)
                            .clamp(box_y + 2.0, box_y + box_h - badge_h - 2.0);
                        let cal_x = badge_x - 8.0;
                        fill_rect(dc, cal_x, band_top, 1.5, band_h.max(2.0), fc.accent);
                        fill_rect(dc, cal_x - 1.75, edge_y - 0.5, 5.0, 1.0, fc.accent);
                        fill_rect(dc, cal_x - 1.75, active_y - 0.5, 5.0, 1.0, fc.accent);
                        fill_round_rect(dc, badge_x, badge_y, badge_w, badge_h, 4.0, fc.accent);
                        draw_text(
                            dc,
                            &format!("{}px", trigger_px),
                            &engine.fonts.clock_date,
                            badge_x,
                            badge_y,
                            badge_w,
                            badge_h,
                            fc.accent_text,
                        );
                    }

                    let left_foot = if lang == Lang::ZhCn {
                        if top_edge {
                            "▼ 屏幕顶边向下延展（纵轴即触发厚度）"
                        } else {
                            "▲ 屏幕底边向上延展（纵轴即触发厚度）"
                        }
                    } else if top_edge {
                        "▼ Extends down from top edge (vertical axis = thickness)"
                    } else {
                        "▲ Extends up from bottom edge (vertical axis = thickness)"
                    };
                    draw_text(
                        dc,
                        left_foot,
                        &engine.fonts.caption,
                        box_x,
                        plot_y + plot_h + 3.0,
                        box_w,
                        14.0,
                        fc.ink_secondary,
                    );

                    // Right: 1:1 true screen-edge thickness preview
                    if show_actual_pane {
                        let rx = gx + left_w + 12.0;
                        let rw = side_w;
                        let ry = plot_y;
                        let rh = plot_h;
                        fill_round_rect(dc, rx, ry, rw, rh, 5.0, well_bg);
                        stroke_round_rect(
                            dc,
                            rx + 0.5,
                            ry + 0.5,
                            rw - 1.0,
                            rh - 1.0,
                            5.0,
                            1.0,
                            fc.card_border,
                        );
                        let real_h = ((trigger_px as f32) / scale.max(1.0)).clamp(0.5, rh - 4.0);
                        let (actual_bezel_y, actual_band_y) = if top_edge {
                            (ry, ry + 1.0)
                        } else {
                            (ry + rh - 1.0, ry + rh - 1.0 - real_h)
                        };
                        fill_rect(
                            dc,
                            rx + 1.0,
                            actual_band_y,
                            (rw - 2.0).max(1.0),
                            real_h,
                            fc.accent,
                        );
                        fill_rect(
                            dc,
                            rx + 1.0,
                            actual_bezel_y,
                            (rw - 2.0).max(1.0),
                            1.0,
                            bezel_col,
                        );
                        let txt_y = if top_edge { ry + 18.0 } else { ry + 10.0 };
                        draw_text(
                            dc,
                            if lang == Lang::ZhCn {
                                "1:1 实际厚度"
                            } else {
                                "1:1 Actual"
                            },
                            &engine.fonts.caption_bold,
                            rx + 6.0,
                            txt_y,
                            (rw - 12.0).max(40.0),
                            15.0,
                            fc.ink_primary,
                        );
                        let dip_lbl = if (scale - 1.0).abs() > 0.05 {
                            format!(
                                "{} px ≈ {:.1} DIP",
                                trigger_px,
                                trigger_px as f32 / scale.max(1.0)
                            )
                        } else {
                            format!("{} px (100% DPI)", trigger_px)
                        };
                        draw_text(
                            dc,
                            &dip_lbl,
                            &engine.fonts.clock_date,
                            rx + 6.0,
                            txt_y + 16.0,
                            (rw - 12.0).max(40.0),
                            14.0,
                            fc.ink_secondary,
                        );
                        draw_text(
                            dc,
                            if lang == Lang::ZhCn {
                                "屏幕真实触发带"
                            } else {
                                "True screen strip"
                            },
                            &engine.fonts.clock_date,
                            rx,
                            ry + rh + 3.0,
                            rw,
                            14.0,
                            fc.ink_secondary,
                        );
                    }
                    *y += gauge_h + 10.0;
                }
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
                    s.sec_autohide_show_delay,
                    &format!("{} ms", cfg.auto_hide_show_delay_ms),
                    (cfg.auto_hide_show_delay_ms as f32 / 500.0).clamp(0.0, 1.0),
                    cfg.auto_hide_show_delay_ms != def_cfg.auto_hide_show_delay_ms,
                    SettingAct::AutoHideShowDelay,
                    SettingAct::ResetAutoHideShowDelay,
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
                    s.sec_autohide_hide_delay,
                    &format!("{} ms", cfg.auto_hide_hide_delay_ms),
                    ((cfg.auto_hide_hide_delay_ms as f32 - 150.0) / 1350.0).clamp(0.0, 1.0),
                    cfg.auto_hide_hide_delay_ms != def_cfg.auto_hide_hide_delay_ms,
                    SettingAct::AutoHideHideDelay,
                    SettingAct::ResetAutoHideHideDelay,
                );

                // Excluded Apps Card
                let cols = Self::compute_adaptive_grid_cols(w - 32.0, 148.0, 3, 8.0);
                let desc_w = (w - 32.0).max(80.0);
                let desc_h = engine
                    .measure_text_height(s.desc_autohide_excluded, &engine.fonts.caption_wrap, desc_w, 80.0)
                    .clamp(18.0, 64.0);
                let ex_rows = ((cfg.auto_hide_excluded_apps.len().max(1) + cols - 1) / cols) as f32;
                let add_list: Vec<_> = running_exes
                    .iter()
                    .filter(|exe| !cfg.auto_hide_excluded_apps.iter().any(|x| x == *exe))
                    .take(9)
                    .cloned()
                    .collect();
                let add_rows = ((add_list.len() + cols - 1) / cols) as f32;
                let card_h = 48.0
                    + desc_h
                    + 8.0
                    + ex_rows * 34.0
                    + if add_list.is_empty() {
                        0.0
                    } else {
                        28.0 + add_rows * 34.0
                    }
                    + 10.0;
                Self::draw_fluent_card(dc, x, *y, w, card_h, fc);
                draw_text(
                    dc,
                    s.grp_autohide_excluded,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 110.0).max(40.0),
                    20.0,
                    fc.ink_primary,
                );
                let r_ref = HitRect::new(x + w - 84.0, *y + 10.0, 68.0, 26.0);
                let st_ref = Self::item_state(hits.len(), hovered, pressed, false);
                Self::draw_fluent_btn(dc, r_ref, 4.0, fc, st_ref);
                draw_text(
                    dc,
                    s.refresh,
                    &engine.fonts.caption_center,
                    r_ref.x,
                    r_ref.y,
                    r_ref.w,
                    r_ref.h,
                    fc.ink_primary,
                );
                Self::push_scroll_hit(hits, clip, r_ref, SettingAct::RefreshRunningExes, false);
                draw_text(
                    dc,
                    s.desc_autohide_excluded,
                    &engine.fonts.caption_wrap,
                    x + 16.0,
                    *y + 40.0,
                    desc_w,
                    desc_h + 2.0,
                    fc.ink_secondary,
                );

                let mut cy = *y + 48.0 + desc_h;
                let cw = ((w - 32.0 - (cols.saturating_sub(1) as f32) * 8.0) / cols as f32).max(60.0);
                if cfg.auto_hide_excluded_apps.is_empty() {
                    draw_text(
                        dc,
                        s.autohide_excluded_empty,
                        &engine.fonts.caption_left,
                        x + 16.0,
                        cy + 4.0,
                        w - 32.0,
                        22.0,
                        fc.ink_secondary,
                    );
                    cy += 34.0;
                } else {
                    for (ei, exe) in cfg.auto_hide_excluded_apps.iter().enumerate() {
                        let rx = x + 16.0 + (ei % cols) as f32 * (cw + 8.0);
                        let ry = cy + (ei / cols) as f32 * 34.0;
                        let cr = HitRect::new(rx, ry, cw, 28.0);
                        fill_round_rect(dc, cr.x, cr.y, cr.w, cr.h, 4.0, fc.card_active);
                        stroke_round_rect(
                            dc,
                            cr.x + 0.5,
                            cr.y + 0.5,
                            cr.w - 1.0,
                            cr.h - 1.0,
                            4.0,
                            1.0,
                            fc.accent.with_alpha(0.55),
                        );
                        draw_text(
                            dc,
                            &format!("× {exe}"),
                            &engine.fonts.caption_left,
                            cr.x + 8.0,
                            cr.y,
                            cr.w - 12.0,
                            cr.h,
                            fc.accent,
                        );
                        Self::push_scroll_hit(
                            hits,
                            clip,
                            cr,
                            SettingAct::RemoveExcludedApp(exe.clone()),
                            false,
                        );
                    }
                    cy += ex_rows * 34.0;
                }

                if !add_list.is_empty() {
                    cy += 6.0;
                    draw_text(
                        dc,
                        s.autohide_running_add,
                        &engine.fonts.caption_left,
                        x + 16.0,
                        cy,
                        w - 32.0,
                        18.0,
                        fc.ink_secondary,
                    );
                    cy += 22.0;
                    for (ai, exe) in add_list.iter().enumerate() {
                        let rx = x + 16.0 + (ai % cols) as f32 * (cw + 8.0);
                        let ry = cy + (ai / cols) as f32 * 34.0;
                        let cr = HitRect::new(rx, ry, cw, 28.0);
                        let st_chip =
                            Self::item_state(hits.len(), hovered, pressed, false);
                        Self::draw_fluent_btn(dc, cr, 4.0, fc, st_chip);
                        draw_text(
                            dc,
                            &format!("+ {exe}"),
                            &engine.fonts.caption_left,
                            cr.x + 8.0,
                            cr.y,
                            cr.w - 12.0,
                            cr.h,
                            fc.ink_primary,
                        );
                        Self::push_scroll_hit(
                            hits,
                            clip,
                            cr,
                            SettingAct::AddExcludedApp(exe.clone()),
                            false,
                        );
                    }
                }
                *y += card_h + 10.0;
    }

    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_multi_monitor_page(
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
                // Compact Monitor Topology Card + One-Click Recommended Sizes
                Self::draw_card_action(
                    hits, clip, engine, dc, fc, hovered, pressed, x, y, w, "\u{E7F4}",
                    if lang == Lang::ZhCn { "布局预设" } else { "Layout presets" },
                    if lang == Lang::ZhCn { "保存当前布局，绑定显示器组合，或导入、导出预设" } else { "Save a layout, assign it to a display arrangement, or import and export presets" },
                    if lang == Lang::ZhCn { "管理预设" } else { "Manage" },
                    fc.ink_primary, SettingAct::ManageProfiles,
                );
                Self::draw_monitor_topology_card(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    cfg,
                    s,
                    lang,
                    monitors,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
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
                    "\u{E7F4}",
                    s.sec_mm_mode,
                    &[
                        (
                            s.mm_all,
                            cfg.multi_monitor_mode == MultiMonitorMode::AllMonitors,
                            SettingAct::MmMode(MultiMonitorMode::AllMonitors),
                        ),
                        (
                            s.mm_primary,
                            cfg.multi_monitor_mode == MultiMonitorMode::PrimaryOnly,
                            SettingAct::MmMode(MultiMonitorMode::PrimaryOnly),
                        ),
                    ],
                );
                Self::draw_card_combo(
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
                    "\u{E737}",
                    s.sec_window_scope,
                    ComboId::WinScope,
                    &[
                        (
                            s.scope_all_bars,
                            cfg.window_scope == WindowScope::AllBars,
                            SettingAct::WinScope(WindowScope::AllBars),
                        ),
                        (
                            s.scope_main_all_sec_own,
                            cfg.window_scope == WindowScope::MainAllSecondaryOwn,
                            SettingAct::WinScope(WindowScope::MainAllSecondaryOwn),
                        ),
                        (
                            s.scope_own,
                            cfg.window_scope == WindowScope::OwnMonitor,
                            SettingAct::WinScope(WindowScope::OwnMonitor),
                        ),
                    ],
                );
                Self::draw_card_combo(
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
                    "\u{E712}",
                    s.sec_overflow_mode,
                    ComboId::OverflowMode,
                    &[
                        (
                            s.overflow_mode_menu,
                            cfg.overflow_mode == TaskbarOverflowMode::OverflowMenu,
                            SettingAct::OverflowMode(TaskbarOverflowMode::OverflowMenu),
                        ),
                        (
                            s.overflow_mode_compact,
                            cfg.overflow_mode == TaskbarOverflowMode::CompactThenOverflow,
                            SettingAct::OverflowMode(TaskbarOverflowMode::CompactThenOverflow),
                        ),
                    ],
                );
                if cfg.magnification_enabled {
                    let zoom_sec_desc = if lang == Lang::ZhCn {
                        "关闭后副屏任务栏不放大图标，仅保留悬停选中底板"
                    } else {
                        "When off, secondary displays skip hover zoom and show selection plates only"
                    };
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
                        "\u{E945}",
                        s.sec_zoom_secondary,
                        zoom_sec_desc,
                        cfg.secondary_magnification_enabled,
                        SettingAct::ToggleZoomSecondary,
                    );
                }

                // Per-Component Scope Matrix Card
                let scopes: [(&str, ComponentScope, fn(ComponentScope) -> SettingAct); 9] = [
                    (s.comp_tray, cfg.tray_scope, SettingAct::TrayScope),
                    (
                        s.comp_sys_monitor,
                        cfg.sys_monitor_scope,
                        SettingAct::SysMonitorScope,
                    ),
                    (s.comp_search, cfg.search_scope, SettingAct::SearchScope),
                    (
                        s.comp_task_view,
                        cfg.task_view_scope,
                        SettingAct::TaskViewScope,
                    ),
                    (s.comp_ime, cfg.ime_scope, SettingAct::ImeScope),
                    (s.comp_qs, cfg.qs_scope, SettingAct::QsScope),
                    (s.comp_clock, cfg.clock_scope, SettingAct::ClockScope),
                    (s.comp_notifications, cfg.notif_scope, SettingAct::NotifScope),
                    (
                        s.comp_show_desktop,
                        cfg.show_desktop_scope,
                        SettingAct::ShowDesktopScope,
                    ),
                ];
                let stack_rows = w < 540.0;
                let seg_w = if stack_rows {
                    (w - 32.0).max(80.0)
                } else {
                    (w * 0.52).clamp(220.0, 380.0)
                };
                let sample_opts = [
                    (s.comp_scope_all, false, SettingAct::TaskViewScope(ComponentScope::All)),
                    (s.comp_scope_primary, false, SettingAct::TaskViewScope(ComponentScope::PrimaryOnly)),
                    (s.comp_scope_secondary, false, SettingAct::TaskViewScope(ComponentScope::SecondaryOnly)),
                    (s.comp_scope_hidden, false, SettingAct::TaskViewScope(ComponentScope::Hidden)),
                ];
                let seg_h = Self::draw_compact_seg_height(engine, &sample_opts, seg_w, 32.0);
                let row_stride = if stack_rows {
                    24.0 + seg_h + 10.0
                } else {
                    seg_h.max(32.0) + 10.0
                };
                let note_w = (w - 32.0).max(80.0);
                let note_h = engine
                    .measure_text_height(s.mm_component_note, &engine.fonts.caption_wrap, note_w, 80.0)
                    .clamp(20.0, 64.0);
                let mat_h = 44.0 + scopes.len() as f32 * row_stride + note_h + 14.0;
                Self::draw_fluent_card(dc, x, *y, w, mat_h, fc);
                draw_text(
                    dc,
                    s.grp_component_monitors,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0).max(40.0),
                    22.0,
                    fc.ink_primary,
                );
                let mut my = *y + 42.0;
                for (lbl, cur, ctor) in scopes {
                    let opts = [
                        (s.comp_scope_all, cur == ComponentScope::All, ctor(ComponentScope::All)),
                        (
                            s.comp_scope_primary,
                            cur == ComponentScope::PrimaryOnly,
                            ctor(ComponentScope::PrimaryOnly),
                        ),
                        (
                            s.comp_scope_secondary,
                            cur == ComponentScope::SecondaryOnly,
                            ctor(ComponentScope::SecondaryOnly),
                        ),
                        (
                            s.comp_scope_hidden,
                            cur == ComponentScope::Hidden,
                            ctor(ComponentScope::Hidden),
                        ),
                    ];
                    if stack_rows {
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.body_left,
                            x + 16.0,
                            my,
                            (w - 32.0).max(40.0),
                            22.0,
                            fc.ink_primary,
                        );
                        Self::draw_compact_seg(
                            hits,
                            clip,
                            engine,
                            dc,
                            fc,
                            hovered,
                            pressed,
                            x + 16.0,
                            my + 24.0,
                            seg_w,
                            seg_h,
                            &opts,
                        );
                    } else {
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.body_left,
                            x + 16.0,
                            my,
                            (w - seg_w - 40.0).max(80.0),
                            seg_h.max(32.0),
                            fc.ink_primary,
                        );
                        let seg_x = x + w - 16.0 - seg_w;
                        Self::draw_compact_seg(
                            hits,
                            clip,
                            engine,
                            dc,
                            fc,
                            hovered,
                            pressed,
                            seg_x,
                            my + ((seg_h.max(32.0) - seg_h) * 0.5),
                            seg_w,
                            seg_h,
                            &opts,
                        );
                    }
                    my += row_stride;
                }
                draw_text(
                    dc,
                    s.mm_component_note,
                    &engine.fonts.caption_wrap,
                    x + 16.0,
                    my + 4.0,
                    note_w,
                    note_h + 4.0,
                    fc.ink_secondary,
                );
                *y += mat_h + 10.0;
    }

    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_hotkeys_page(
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
                let zh_ui = lang == Lang::ZhCn;
                let (on_lbl, off_lbl) = (s.toggle_on, s.toggle_off);

                // Section 1: Native Panel Replacement & Inline Shortcuts (1 master toggle + inline shortcut sub-row)
                Self::draw_section_heading(
                    engine,
                    dc,
                    fc,
                    x,
                    y,
                    w,
                    if zh_ui {
                        "原生面板替换与快捷键"
                    } else {
                        "Native Panel Replacement & Shortcuts"
                    },
                );

                struct ReplaceFeatureSpec<'a> {
                    icon: &'a str,
                    title: &'a str,
                    desc: &'a str,
                    repl_on: bool,
                    repl_act: SettingAct,
                    win_keycap: &'a str,
                    win_hk_on: bool,
                    win_hk_act: SettingAct,
                    rec_target: Option<(RecordTarget, Option<HotkeyBinding>)>,
                }

                let start_title = if zh_ui { "开始菜单" } else { "Start Menu" };
                let search_title = if zh_ui { "极速搜索" } else { "Quick Search" };
                let taskview_title = if zh_ui { "任务视图" } else { "Task View" };
                let start_desc = if zh_ui {
                    "替换系统原生开始菜单，提供拼音首字母索引与可定制应用网格"
                } else {
                    "Replace native Start menu with Pinyin initial index & customizable pinned grid"
                };
                let search_desc = if zh_ui {
                    "替换系统原生搜索，呼出轻量极速应用与计算启动器"
                } else {
                    "Replace native Windows Search with Batten instant app & calculator launcher"
                };
                let taskview_desc = if zh_ui {
                    "替换系统原生任务视图，在虚拟桌面与运行窗口间快速切换"
                } else {
                    "Replace native Task View with unified window & virtual desktop switcher"
                };

                let features = [
                    ReplaceFeatureSpec {
                        icon: "\u{E71D}",
                        title: start_title,
                        desc: start_desc,
                        repl_on: cfg.custom_start_menu,
                        repl_act: SettingAct::ToggleCustomStart,
                        win_keycap: if zh_ui { "接管 Win" } else { "Take over Win" },
                        win_hk_on: cfg.hotkeys.intercept_win_key,
                        win_hk_act: SettingAct::ToggleWinKey,
                        rec_target: None,
                    },
                    ReplaceFeatureSpec {
                        icon: "\u{E721}",
                        title: search_title,
                        desc: search_desc,
                        repl_on: cfg.custom_search,
                        repl_act: SettingAct::ToggleCustomSearch,
                        win_keycap: if zh_ui { "接管 Win + S" } else { "Take over Win + S" },
                        win_hk_on: cfg.hotkeys.intercept_win_s,
                        win_hk_act: SettingAct::ToggleWinS,
                        rec_target: Some((RecordTarget::Launcher, cfg.hotkeys.launcher_hotkey)),
                    },
                    ReplaceFeatureSpec {
                        icon: "\u{E7C4}",
                        title: taskview_title,
                        desc: taskview_desc,
                        repl_on: cfg.custom_task_view,
                        repl_act: SettingAct::ToggleCustomTaskView,
                        win_keycap: if zh_ui { "接管 Win + Tab" } else { "Take over Win + Tab" },
                        win_hk_on: cfg.hotkeys.intercept_win_tab,
                        win_hk_act: SettingAct::ToggleWinTab,
                        rec_target: None,
                    },
                ];

                for feat in features {
                    let show_subrow = feat.repl_on || feat.rec_target.is_some();
                    let top_text_w = (w - 136.0).max(80.0);
                    let desc_h = engine
                        .measure_text_height(feat.desc, &engine.fonts.caption_wrap, top_text_w, 80.0)
                        .clamp(18.0, 56.0);
                    let top_h = (desc_h + 44.0).max(64.0);

                    let sub_lbl = if feat.rec_target.is_some() && feat.repl_on {
                        if zh_ui { "触发快捷键" } else { "Shortcuts" }
                    } else if feat.rec_target.is_some() {
                        if zh_ui { "自定义热键" } else { "Custom shortcut" }
                    } else if zh_ui {
                        "触发快捷键"
                    } else {
                        "Shortcut"
                    };
                    let lbl_w = engine
                        .measure_text_width(sub_lbl, &engine.fonts.caption_left, 160.0, 22.0)
                        .max(54.0);

                    let chip_text_w = if feat.repl_on {
                        engine.measure_text_width(feat.win_keycap, &engine.fonts.caption_bold_center, 180.0, 22.0)
                            + 24.0
                            + if feat.win_hk_on { 16.0 } else { 0.0 }
                    } else {
                        0.0
                    };
                    let rec_w = if let Some((target, binding)) = feat.rec_target {
                        let is_rec = recording == Some(target);
                        Self::measure_inline_recorder_w(
                            engine,
                            binding,
                            is_rec,
                            if zh_ui { "按下组合键… (Esc 取消)" } else { "Press keys… (Esc)" },
                            if zh_ui { "+ 自定义热键" } else { "+ Custom shortcut" },
                        )
                    } else {
                        0.0
                    };
                    let gap_controls = if feat.repl_on && feat.rec_target.is_some() { 8.0 } else { 0.0 };
                    let controls_w = (chip_text_w + gap_controls + rec_w).min((w - 64.0).max(120.0));

                    let (ctrl_x, ctrl_y, sub_h, wrapped_sub) = if show_subrow {
                        Self::compute_hotkey_subrow_layout(x, *y + top_h, w, lbl_w + 22.0, controls_w)
                    } else {
                        (0.0, 0.0, 0.0, false)
                    };
                    let card_h = top_h + sub_h;
                    Self::draw_fluent_card(dc, x, *y, w, card_h, fc);

                    // Top Master Switch Row
                    let r_head = HitRect::new(x + 1.0, *y + 1.0, (w - 2.0).max(40.0), (top_h - 2.0).max(32.0));
                    let st_head = Self::item_state(hits.len(), hovered, pressed, false);
                    if st_head != ControlVisualState::Rest {
                        let hbg = if st_head == ControlVisualState::Pressed {
                            fc.ctrl_pressed
                        } else {
                            fc.card_hover
                        };
                        fill_round_rect(dc, r_head.x, r_head.y, r_head.w, r_head.h, 5.0, hbg);
                    }
                    draw_text(
                        dc,
                        feat.icon,
                        &engine.fonts.icon_md,
                        x + 14.0,
                        *y,
                        26.0,
                        top_h,
                        fc.accent,
                    );
                    let top_pad = ((top_h - 20.0 - desc_h - 3.0) * 0.5).clamp(10.0, 14.0);
                    draw_text(
                        dc,
                        feat.title,
                        &engine.fonts.body_bold_left,
                        x + 48.0,
                        *y + top_pad,
                        top_text_w,
                        20.0,
                        fc.ink_primary,
                    );
                    draw_text(
                        dc,
                        feat.desc,
                        &engine.fonts.caption_wrap,
                        x + 48.0,
                        *y + top_pad + 23.0,
                        top_text_w,
                        desc_h + 2.0,
                        fc.ink_secondary,
                    );
                    if w >= 320.0 {
                        draw_text(
                            dc,
                            if feat.repl_on { on_lbl } else { off_lbl },
                            &engine.fonts.value_right,
                            x + w - 90.0,
                            *y + (top_h - 20.0) * 0.5,
                            26.0,
                            20.0,
                            fc.ink_secondary,
                        );
                    }
                    let feat_prog = with_ui_anim(if feat.repl_on { 1.0 } else { 0.0 }, |anim, en| {
                        anim.toggle_progress(UiAnimState::hash_key(&("hk_feat", feat.title)), feat.repl_on, en)
                    });
                    draw_fluent_toggle(
                        dc,
                        x + w - 56.0,
                        *y + (top_h - 20.0) * 0.5,
                        feat_prog,
                        pal,
                        st_head,
                    );
                    Self::push_named_hit(hits, clip, r_head, feat.repl_act, feat.title, Role::Toggle(feat.repl_on));

                    // Embedded Shortcut Sub-row
                    if show_subrow {
                        let div_y = *y + top_h;
                        fill_rect(dc, x + 48.0, div_y, (w - 64.0).max(20.0), 1.0, fc.divider);
                        let lbl_y = if wrapped_sub { div_y + 8.0 } else { div_y + (sub_h - 20.0) * 0.5 };
                        draw_text(
                            dc,
                            "\u{E765}",
                            &engine.fonts.icon_xs,
                            x + 48.0,
                            lbl_y,
                            16.0,
                            20.0,
                            fc.ink_secondary,
                        );
                        draw_text(
                            dc,
                            sub_lbl,
                            &engine.fonts.caption_left,
                            x + 68.0,
                            lbl_y,
                            lbl_w + 8.0,
                            20.0,
                            fc.ink_secondary,
                        );

                        let mut cx = ctrl_x;
                        if feat.repl_on {
                            let st_chip = Self::item_state(hits.len(), hovered, pressed, false);
                            let cap_w = chip_text_w.min((x + w - 16.0 - cx).max(68.0));
                            let r_chip = HitRect::new(cx, ctrl_y, cap_w, 26.0);
                            Self::draw_keycap_pill(
                                engine,
                                dc,
                                fc,
                                r_chip,
                                feat.win_keycap,
                                feat.win_hk_on,
                                feat.win_hk_on,
                                Some(st_chip),
                            );
                            Self::push_named_hit(hits, clip, r_chip, feat.win_hk_act, feat.win_keycap, Role::Toggle(feat.win_hk_on));
                            cx += cap_w + 8.0;
                        }
                        if let Some((target, binding)) = feat.rec_target {
                            let avail_rec_w = (x + w - 16.0 - cx).max(96.0);
                            let draw_rec_w = rec_w.min(avail_rec_w);
                            Self::draw_inline_shortcut_recorder(
                                hits,
                                clip,
                                engine,
                                dc,
                                fc,
                                hovered,
                                pressed,
                                cx,
                                ctrl_y,
                                draw_rec_w,
                                target,
                                binding,
                                recording == Some(target),
                                zh_ui,
                            );
                        }
                    }
                    *y += card_h + 8.0;
                }

                // Section 2: Flyout & Global Hotkeys (unified 1-toggle alignment + inline QS custom hotkey)
                *y += 4.0;
                Self::draw_section_heading(
                    engine,
                    dc,
                    fc,
                    x,
                    y,
                    w,
                    if zh_ui {
                        "系统浮层与全局热键"
                    } else {
                        "Flyouts & Global Hotkeys"
                    },
                );

                // Quick Settings card with embedded custom hotkey sub-row
                {
                    let qs_title = s.tab_quick_settings;
                    let qs_desc = if zh_ui {
                        "全局接管系统热键，快速呼出音量、WLAN、蓝牙与亮度面板"
                    } else {
                        "Intercept system shortcut to open Quick Settings & audio flyout"
                    };
                    let qs_on = cfg.hotkeys.intercept_win_a;
                    let top_text_w = (w - 136.0).max(80.0);
                    let desc_h = engine
                        .measure_text_height(qs_desc, &engine.fonts.caption_wrap, top_text_w, 80.0)
                        .clamp(18.0, 56.0);
                    let top_h = (desc_h + 44.0).max(64.0);

                    let sub_lbl = if zh_ui { "额外自定义热键" } else { "Custom shortcut" };
                    let lbl_w = engine
                        .measure_text_width(sub_lbl, &engine.fonts.caption_left, 160.0, 22.0)
                        .max(54.0);
                    let is_rec = recording == Some(RecordTarget::QuickSettings);
                    let rec_w = Self::measure_inline_recorder_w(
                        engine,
                        cfg.hotkeys.qs_hotkey,
                        is_rec,
                        if zh_ui { "按下组合键… (Esc 取消)" } else { "Press keys… (Esc)" },
                        if zh_ui { "+ 自定义热键" } else { "+ Custom shortcut" },
                    );
                    let (ctrl_x, ctrl_y, sub_h, wrapped_sub) =
                        Self::compute_hotkey_subrow_layout(x, *y + top_h, w, lbl_w + 22.0, rec_w);
                    let card_h = top_h + sub_h;
                    Self::draw_fluent_card(dc, x, *y, w, card_h, fc);

                    let r_head = HitRect::new(x + 1.0, *y + 1.0, (w - 2.0).max(40.0), (top_h - 2.0).max(32.0));
                    let st_head = Self::item_state(hits.len(), hovered, pressed, false);
                    if st_head != ControlVisualState::Rest {
                        let hbg = if st_head == ControlVisualState::Pressed {
                            fc.ctrl_pressed
                        } else {
                            fc.card_hover
                        };
                        fill_round_rect(dc, r_head.x, r_head.y, r_head.w, r_head.h, 5.0, hbg);
                    }
                    draw_text(dc, "\u{E713}", &engine.fonts.icon_md, x + 14.0, *y, 26.0, top_h, fc.accent);
                    let top_pad = ((top_h - 20.0 - desc_h - 3.0) * 0.5).clamp(10.0, 14.0);
                    let title_w = engine.measure_text_width(qs_title, &engine.fonts.body_bold_left, 260.0, 22.0);
                    draw_text(
                        dc,
                        qs_title,
                        &engine.fonts.body_bold_left,
                        x + 48.0,
                        *y + top_pad,
                        top_text_w.min(title_w + 6.0),
                        20.0,
                        fc.ink_primary,
                    );
                    let badge_w = engine.measure_text_width("Win + A", &engine.fonts.caption_bold_center, 120.0, 20.0) + 18.0;
                    let bx = x + 48.0 + title_w + 10.0;
                    if bx + badge_w <= x + 48.0 + top_text_w {
                        Self::draw_keycap_pill(
                            engine,
                            dc,
                            fc,
                            HitRect::new(bx, *y + top_pad - 2.0, badge_w, 22.0),
                            "Win + A",
                            qs_on,
                            false,
                            None,
                        );
                    }
                    draw_text(
                        dc,
                        qs_desc,
                        &engine.fonts.caption_wrap,
                        x + 48.0,
                        *y + top_pad + 23.0,
                        top_text_w,
                        desc_h + 2.0,
                        fc.ink_secondary,
                    );
                    if w >= 320.0 {
                        draw_text(
                            dc,
                            if qs_on { on_lbl } else { off_lbl },
                            &engine.fonts.value_right,
                            x + w - 90.0,
                            *y + (top_h - 20.0) * 0.5,
                            26.0,
                            20.0,
                            fc.ink_secondary,
                        );
                    }
                    let qs_prog = with_ui_anim(if qs_on { 1.0 } else { 0.0 }, |anim, en| {
                        anim.toggle_progress(UiAnimState::hash_key(&("hk_wina", "qs")), qs_on, en)
                    });
                    draw_fluent_toggle(
                        dc,
                        x + w - 56.0,
                        *y + (top_h - 20.0) * 0.5,
                        qs_prog,
                        pal,
                        st_head,
                    );
                    Self::push_named_hit(hits, clip, r_head, SettingAct::ToggleWinA, s.quick_settings_title, Role::Toggle(qs_on));

                    // Embedded Custom Shortcut Sub-row
                    let div_y = *y + top_h;
                    fill_rect(dc, x + 48.0, div_y, (w - 64.0).max(20.0), 1.0, fc.divider);
                    let lbl_y = if wrapped_sub { div_y + 8.0 } else { div_y + (sub_h - 20.0) * 0.5 };
                    draw_text(dc, "\u{E765}", &engine.fonts.icon_xs, x + 48.0, lbl_y, 16.0, 20.0, fc.ink_secondary);
                    draw_text(dc, sub_lbl, &engine.fonts.caption_left, x + 68.0, lbl_y, lbl_w + 8.0, 20.0, fc.ink_secondary);
                    Self::draw_inline_shortcut_recorder(
                        hits,
                        clip,
                        engine,
                        dc,
                        fc,
                        hovered,
                        pressed,
                        ctrl_x,
                        ctrl_y,
                        rec_w.min((x + w - 16.0 - ctrl_x).max(96.0)),
                        RecordTarget::QuickSettings,
                        cfg.hotkeys.qs_hotkey,
                        is_rec,
                        zh_ui,
                    );
                    *y += card_h + 8.0;
                }

                // Single-toggle cards with title-inline keycap badge
                Self::draw_card_hotkey_toggle(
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
                    "\u{EA8F}",
                    s.tab_notifications,
                    if zh_ui {
                        "全局接管系统通知快捷键，打开 Batten 通知中心"
                    } else {
                        "Open Batten Notifications center instead of Windows flyout"
                    },
                    "Win + N",
                    cfg.hotkeys.intercept_win_n,
                    SettingAct::ToggleWinN,
                );
                Self::draw_card_hotkey_toggle(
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
                    s.tab_ime,
                    if zh_ui {
                        "接管系统输入法切换快捷键，展示带图标的自研浮层"
                    } else {
                        "Show Batten icon-rich IME switcher on system input shortcut"
                    },
                    "Win + Space",
                    cfg.hotkeys.intercept_win_space,
                    SettingAct::ToggleWinSpace,
                );
                Self::draw_card_hotkey_toggle(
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
                    if zh_ui { "紧急恢复原生任务栏" } else { "Emergency Native Restore" },
                    if zh_ui {
                        "随时按下快捷键立即恢复 Windows 原生任务栏并退出 Batten"
                    } else {
                        "Immediately restore the native Windows taskbar and exit Batten"
                    },
                    "Ctrl + Alt + Shift + R",
                    cfg.hotkeys.emergency_restore_hotkey,
                    SettingAct::ToggleEmergency,
                );

                // Clean Preset & Clear Action Card
                *y += 2.0;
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
                    "\u{E734}",
                    if zh_ui { "快速配置方案" } else { "Quick Presets" },
                    if zh_ui {
                        "一键启用推荐的 Windows 风格快捷键接管，或清空全部热键绑定"
                    } else {
                        "Apply recommended Windows-style hotkeys or clear all shortcut bindings"
                    },
                    (
                        s.hk_apply_rec,
                        ActionBtnStyle::Accent,
                        SettingAct::ApplyRecommendedHotkeys,
                    ),
                    (
                        s.hk_clear_all,
                        ActionBtnStyle::Neutral,
                        SettingAct::ClearAllHotkeys,
                    ),
                );
    }

    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_system_page(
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
                Self::draw_card_combo(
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
                    "\u{F2B7}",
                    s.sec_language,
                    ComboId::Language,
                    &[
                        (
                            s.lang_auto,
                            cfg.language == LanguagePref::Auto,
                            SettingAct::Language(LanguagePref::Auto),
                        ),
                        (
                            "简体中文",
                            cfg.language == LanguagePref::ZhCn,
                            SettingAct::Language(LanguagePref::ZhCn),
                        ),
                        (
                            "English",
                            cfg.language == LanguagePref::EnUs,
                            SettingAct::Language(LanguagePref::EnUs),
                        ),
                    ],
                );

                // Privilege Status Card (Elevated by default; one-click elevate if launched unelevated)
                let elevated = is_current_process_elevated();
                let stack_uac = w < 410.0;
                let action_w = 94.0f32;
                let uac_text_w = if stack_uac {
                    (w - 48.0).max(80.0)
                } else {
                    (w - 44.0 - action_w - 16.0).max(100.0)
                };
                let uac_desc_txt = if elevated {
                    s.sys_admin_elevated_desc
                } else {
                    s.sys_admin_standard_desc
                };
                let uac_desc_h = engine
                    .measure_text_height(uac_desc_txt, &engine.fonts.caption_wrap, uac_text_w, 120.0)
                    .clamp(20.0, 90.0);
                let uac_h = if stack_uac {
                    (40.0 + uac_desc_h + 44.0).max(114.0)
                } else {
                    (44.0 + uac_desc_h).max(82.0)
                };
                Self::draw_fluent_card(dc, x, *y, w, uac_h, fc);
                fill_round_rect(
                    dc,
                    x + 16.0,
                    *y + 18.0,
                    8.0,
                    8.0,
                    4.0,
                    if elevated {
                        Rgba::new(34, 197, 94, 1.0)
                    } else {
                        Rgba::new(245, 158, 11, 1.0)
                    },
                );
                draw_text(
                    dc,
                    s.sys_admin_title,
                    &engine.fonts.body_bold_left,
                    x + 32.0,
                    *y + 12.0,
                    uac_text_w,
                    20.0,
                    fc.ink_primary,
                );
                draw_text(
                    dc,
                    uac_desc_txt,
                    &engine.fonts.caption_wrap,
                    x + 32.0,
                    *y + 36.0,
                    uac_text_w,
                    uac_desc_h + 2.0,
                    fc.ink_secondary,
                );
                if elevated {
                    let pill_r = if stack_uac {
                        HitRect::new(x + 16.0, *y + uac_h - 38.0, (w - 32.0).max(80.0), 28.0)
                    } else {
                        HitRect::new(x + w - action_w - 16.0, *y + (uac_h - 28.0) * 0.5, action_w, 28.0)
                    };
                    let ok_green = Rgba::new(34, 197, 94, 1.0);
                    fill_round_rect(dc, pill_r.x, pill_r.y, pill_r.w, pill_r.h, 6.0, ok_green.with_alpha(0.14));
                    stroke_round_rect(
                        dc,
                        pill_r.x + 0.5,
                        pill_r.y + 0.5,
                        pill_r.w - 1.0,
                        pill_r.h - 1.0,
                        6.0,
                        1.0,
                        ok_green.with_alpha(0.38),
                    );
                    draw_text(
                        dc,
                        if lang == Lang::ZhCn { "默认管理员" } else { "Admin" },
                        &engine.fonts.caption_bold_center,
                        pill_r.x,
                        pill_r.y,
                        pill_r.w,
                        pill_r.h,
                        if fc.dark { Rgba::new(134, 239, 172, 1.0) } else { Rgba::new(21, 128, 61, 1.0) },
                    );
                } else {
                    let r_adm = if stack_uac {
                        HitRect::new(x + 16.0, *y + uac_h - 40.0, (w - 32.0).max(80.0), 30.0)
                    } else {
                        HitRect::new(x + w - action_w - 16.0, *y + (uac_h - 32.0) * 0.5, action_w, 32.0)
                    };
                    let st_adm = Self::item_state(hits.len(), hovered, pressed, false);
                    let btn_col = match st_adm {
                        ControlVisualState::Pressed => pal.accent.with_alpha(0.78),
                        ControlVisualState::Hover => pal.accent.with_alpha(0.90),
                        _ => pal.accent,
                    };
                    fill_round_rect(dc, r_adm.x, r_adm.y, r_adm.w, r_adm.h, 6.0, btn_col);
                    draw_text(
                        dc,
                        if lang == Lang::ZhCn { "提权重启" } else { "Elevate" },
                        &engine.fonts.caption_bold_center,
                        r_adm.x,
                        r_adm.y,
                        r_adm.w,
                        r_adm.h,
                        pal.accent_text,
                    );
                    Self::push_scroll_hit(hits, clip, r_adm, SettingAct::ToggleRunAsAdmin, false);
                }
                *y += uac_h + 8.0;
                if allows_replacement {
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
                        "\u{E7F8}",
                        s.sec_hide_native,
                        s.desc_hide_native,
                        cfg.hide_native_taskbar,
                        SettingAct::ToggleHideNative,
                    );
                }
                let install_st = current_install_status();
                let autostart_desc = if install_st.security == PathSecurity::Protected {
                    s.desc_autostart
                } else if lang == Lang::ZhCn {
                    "当前位于普通用户可写目录，为防提权风险仅启用标准用户自启；请使用安装版安装到 Program Files 以开启免 UAC 管理员自启。"
                } else {
                    "Running from a user-writable folder; autostart uses standard user privileges for safety. Use the installer (Program Files) for seamless admin autostart."
                };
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
                    "\u{E7E8}",
                    s.sec_autostart,
                    autostart_desc,
                    cfg.autostart,
                    SettingAct::ToggleAutostart,
                );

                // Maintenance & Recovery Cards (compact WinUI 3 cards instead of wide stretched buttons)
                *y += 4.0;
                Self::draw_section_heading(
                    engine,
                    dc,
                    fc,
                    x,
                    y,
                    w,
                    if lang == Lang::ZhCn { "维护与恢复" } else { "Maintenance & Recovery" },
                );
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
                    "\u{E777}",
                    s.btn_reset_defaults,
                    if lang == Lang::ZhCn {
                        "将外观、尺寸与功能开关恢复为默认配置（保留语言与自定义快捷键）"
                    } else {
                        "Reset appearance, sizing and toggles to defaults (keeps language & hotkeys)"
                    },
                    if lang == Lang::ZhCn { "恢复默认" } else { "Reset" },
                    fc.ink_primary,
                    SettingAct::ResetDefaults,
                );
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
                    "\u{E72C}",
                    if lang == Lang::ZhCn { "应用生命周期与原生栏还原" } else { "App Lifecycle & Recovery" },
                    if lang == Lang::ZhCn {
                        "热重启可刷新托盘与渲染上下文；退出时将自动还原 Windows 原生任务栏"
                    } else {
                        "Restart reloads tray & compositor; exiting restores the native Windows taskbar"
                    },
                    (
                        s.btn_restart_app,
                        ActionBtnStyle::Accent,
                        SettingAct::RestartApp,
                    ),
                    (
                        if lang == Lang::ZhCn { "恢复原生栏并退出" } else { "Restore & Exit" },
                        ActionBtnStyle::DangerSoft,
                        SettingAct::RestoreAndExit,
                    ),
                );
    }
}
