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
        expanded_accordions: &std::collections::HashSet<AccordionId>,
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
                    if lang == Lang::ZhCn { "鼠标左键" } else { "Left-Click" },
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                Self::draw_card_seg_desc(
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
                    "\u{E7C4}",
                    if lang == Lang::ZhCn { "多窗口应用图标左键" } else { "Multi-window app left-click" },
                    if lang == Lang::ZhCn {
                        "点击含多个窗口的应用图标时的行为；任意模式下按住 Ctrl + 左键均按固定顺序循环切换"
                    } else {
                        "Action when left-clicking a grouped app with multiple windows; Ctrl+Click always cycles in stable order"
                    },
                    &[
                        (
                            if lang == Lang::ZhCn { "智能切回 + 展开缩略图" } else { "Smart switch & thumbnails" },
                            cfg.taskbar_multi_window_click == MultiWindowClickAction::SmartToggle,
                            SettingAct::MultiWindowClickApp(MultiWindowClickAction::SmartToggle),
                        ),
                        (
                            if lang == Lang::ZhCn { "展开缩略图（原生）" } else { "Show thumbnails (Native)" },
                            cfg.taskbar_multi_window_click == MultiWindowClickAction::ShowThumbnails,
                            SettingAct::MultiWindowClickApp(MultiWindowClickAction::ShowThumbnails),
                        ),
                        (
                            if lang == Lang::ZhCn { "顺序循环 + 全部最小化" } else { "Cycle & minimize all" },
                            cfg.taskbar_multi_window_click == MultiWindowClickAction::CycleWindows,
                            SettingAct::MultiWindowClickApp(MultiWindowClickAction::CycleWindows),
                        ),
                    ],
                );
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
                Self::draw_card_seg_desc(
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
                    "\u{E962}",
                    if lang == Lang::ZhCn { "任务栏应用图标中键" } else { "Taskbar icon middle-click" },
                    if lang == Lang::ZhCn {
                        "中键点击任务栏或溢出面板中的应用图标时执行的操作"
                    } else {
                        "Action when middle-clicking an app icon on the taskbar or overflow list"
                    },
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
                *y += 8.0;
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "鼠标右键" } else { "Right-Click" },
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
                    "\u{E25B}",
                    if lang == Lang::ZhCn { "结束任务前弹出确认提示" } else { "Confirm before ending task" },
                    if lang == Lang::ZhCn {
                        "右键点击「结束任务」强制终止进程前显示确认提示；关闭后将直接结束进程"
                    } else {
                        "Show a confirmation prompt before force-terminating processes via \"End task\"; turn off to end immediately"
                    },
                    cfg.confirm_end_task,
                    SettingAct::ToggleConfirmEndTask,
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
        expanded_accordions: &std::collections::HashSet<AccordionId>,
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
                        ("\u{E740}", s.sec_auto_hide, s.desc_auto_hide, cfg.is_auto_hide_active(), SettingAct::ToggleAutoHide),
                        ("\u{E73F}", s.sec_fullscreen_avoid, s.desc_fullscreen_avoid, cfg.fullscreen_avoidance, SettingAct::ToggleFullscreenAvoid),
                    ],
                );
                let ah_mode = cfg.effective_auto_hide_mode();
                Self::draw_autohide_behavior_preview_card(engine, dc, fc, cfg, lang, x, y, w);
                Self::draw_card_seg_desc(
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
                    if lang == Lang::ZhCn { "自动隐藏策略" } else { "Auto-hide strategy" },
                    if lang == Lang::ZhCn {
                        "可选择始终隐藏，或在窗口遮挡、窗口最大化时智能避让"
                    } else {
                        "Always hide, or smartly dodge only when windows overlap or maximize"
                    },
                    &[
                        (
                            if lang == Lang::ZhCn { "关闭" } else { "Off" },
                            ah_mode == AutoHideMode::Never,
                            SettingAct::AutoHideMode(AutoHideMode::Never),
                        ),
                        (
                            if lang == Lang::ZhCn { "始终隐藏" } else { "Always" },
                            ah_mode == AutoHideMode::Always,
                            SettingAct::AutoHideMode(AutoHideMode::Always),
                        ),
                        (
                            if lang == Lang::ZhCn { "窗口遮挡避让" } else { "Dodge windows" },
                            ah_mode == AutoHideMode::DodgeWindows,
                            SettingAct::AutoHideMode(AutoHideMode::DodgeWindows),
                        ),
                        (
                            if lang == Lang::ZhCn { "最大化避让" } else { "Dodge maximized" },
                            ah_mode == AutoHideMode::DodgeMaximized,
                            SettingAct::AutoHideMode(AutoHideMode::DodgeMaximized),
                        ),
                    ],
                );
                Self::draw_card_seg_desc(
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
                    "\u{E90C}",
                    if lang == Lang::ZhCn { "最大化窗口外观" } else { "Maximized window appearance" },
                    if lang == Lang::ZhCn {
                        "存在最大化窗口时加深背景质感，或将悬浮 Dock 临时贴边为完整任务栏"
                    } else {
                        "Keep style, deepen backdrop opacity, or snap Floating Dock to edge when a window is maximized"
                    },
                    &[
                        (
                            if lang == Lang::ZhCn { "保持不变" } else { "Keep" },
                            cfg.maximized_bar_style == MaximizedBarStyle::Keep,
                            SettingAct::MaximizedBarStyle(MaximizedBarStyle::Keep),
                        ),
                        (
                            if lang == Lang::ZhCn { "加深背景" } else { "Deepen tint" },
                            cfg.maximized_bar_style == MaximizedBarStyle::EnhanceBackdrop,
                            SettingAct::MaximizedBarStyle(MaximizedBarStyle::EnhanceBackdrop),
                        ),
                        (
                            if lang == Lang::ZhCn { "贴边成整栏" } else { "Snap to edge" },
                            cfg.maximized_bar_style == MaximizedBarStyle::SnapToEdge,
                            SettingAct::MaximizedBarStyle(MaximizedBarStyle::SnapToEdge),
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
                    "\u{E7FC}",
                    if lang == Lang::ZhCn { "全屏游戏模式（暂停键盘钩子）" } else { "Game mode (suspend keyboard hooks in fullscreen)" },
                    if lang == Lang::ZhCn {
                        "全屏游戏或视频隐藏任务栏期间临时卸载底层键盘钩子，避免输入延迟与反作弊干扰"
                    } else {
                        "Temporarily unhook low-level keyboard shortcuts while a fullscreen app hides the taskbar"
                    },
                    cfg.game_mode_suspend_hooks,
                    SettingAct::ToggleGameModeSuspendHooks,
                );
                Self::draw_card_seg_desc(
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
                    "\u{E8AF}",
                    if lang == Lang::ZhCn { "远程桌面与远控兼容" } else { "Remote control compatibility" },
                    if lang == Lang::ZhCn {
                        "在 RDP、RustDesk、UU 远程、ToDesk 等会话中回退为壁纸磨砂底面，保证远控端清晰可见"
                    } else {
                        "Fall back from HostBackdrop to wallpaper-tinted surface during RDP, RustDesk, or ToDesk sessions"
                    },
                    &[
                        (
                            if lang == Lang::ZhCn { "自动识别" } else { "Auto" },
                            cfg.remote_compat_mode == RemoteCompatMode::Auto,
                            SettingAct::RemoteCompatMode(RemoteCompatMode::Auto),
                        ),
                        (
                            if lang == Lang::ZhCn { "始终开启" } else { "Always" },
                            cfg.remote_compat_mode == RemoteCompatMode::Always,
                            SettingAct::RemoteCompatMode(RemoteCompatMode::Always),
                        ),
                        (
                            if lang == Lang::ZhCn { "关闭" } else { "Off" },
                            cfg.remote_compat_mode == RemoteCompatMode::Off,
                            SettingAct::RemoteCompatMode(RemoteCompatMode::Off),
                        ),
                    ],
                );
                if cfg.is_auto_hide_active() {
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
                    let delay_open = expanded_accordions.contains(&AccordionId::AutoHideDelays);
                    let _ = Self::draw_insp_accordion_header(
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
                        AccordionId::AutoHideDelays,
                        delay_open,
                        s.acc_autohide_delays,
                        Some("3"),
                    );
                    if delay_open {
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
                            let edge_name = match (cfg.bar_edge, lang == Lang::ZhCn) {
                                (BarEdge::Top, true) => "顶部",
                                (BarEdge::Top, false) => "Top",
                                (BarEdge::Bottom, true) => "底部",
                                (BarEdge::Bottom, false) => "Bottom",
                                (BarEdge::Left, true) => "左侧",
                                (BarEdge::Left, false) => "Left",
                                (BarEdge::Right, true) => "右侧",
                                (BarEdge::Right, false) => "Right",
                            };
                            let trigger_px = cfg.auto_hide_trigger_px.clamp(1, 12);
                            let is_drag = dragging_slider == Some(&SettingAct::AutoHideTriggerPx);
                            let gauge_label = if lang == Lang::ZhCn {
                                format!(
                                    "边缘热区纵轴标尺：{} px（{}边缘 · 纵轴 0–12 px 放大 5×；拖动时屏幕边缘同步亮线）",
                                    trigger_px,
                                    edge_name
                                )
                            } else {
                                format!(
                                    "Vertical Hotzone Ruler: {} px ({} edge · 5× vertical 0–12 px; live screen guide while dragging)",
                                    trigger_px,
                                    edge_name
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
                    }
                }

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
        expanded_accordions: &std::collections::HashSet<AccordionId>,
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
                // Layout Presets + Multi-Monitor Rules
                Self::draw_card_action(
                    hits, clip, engine, dc, fc, hovered, pressed, x, y, w, "\u{E7F4}",
                    if lang == Lang::ZhCn { "布局预设" } else { "Layout presets" },
                    if lang == Lang::ZhCn { "保存当前布局，绑定显示器组合，或导入、导出预设" } else { "Save a layout, assign it to a display arrangement, or import and export presets" },
                    if lang == Lang::ZhCn { "管理预设" } else { "Manage" },
                    fc.ink_primary, SettingAct::ManageProfiles,
                );

                Self::draw_multi_monitor_topology_card(engine, dc, fc, cfg, s, lang, monitors, x, y, w);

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
                    "\u{E737}",
                    s.sec_window_scope,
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
                    "\u{E712}",
                    s.sec_overflow_mode,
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
        expanded_accordions: &std::collections::HashSet<AccordionId>,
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
        expanded_accordions: &std::collections::HashSet<AccordionId>,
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
                    "\u{F2B7}",
                    s.sec_language,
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
                Self::draw_card_seg_desc(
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
                    "\u{E8A1}",
                    s.sec_settings_density,
                    s.desc_settings_density,
                    &[
                        (
                            s.density_compact,
                            cfg.settings_density == SettingsLayoutDensity::Compact,
                            SettingAct::SettingsDensity(SettingsLayoutDensity::Compact),
                        ),
                        (
                            s.density_comfortable,
                            cfg.settings_density == SettingsLayoutDensity::Comfortable,
                            SettingAct::SettingsDensity(SettingsLayoutDensity::Comfortable),
                        ),
                        (
                            s.density_spacious,
                            cfg.settings_density == SettingsLayoutDensity::Spacious,
                            SettingAct::SettingsDensity(SettingsLayoutDensity::Spacious),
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
                let install_st = current_install_status();
                let autostart_desc = if install_st.security == PathSecurity::Protected {
                    s.desc_autostart
                } else if lang == Lang::ZhCn {
                    "当前位于普通用户可写目录，为防提权风险仅启用标准用户自启；请使用安装版安装到 Program Files 以开启免 UAC 管理员自启。"
                } else {
                    "Running from a user-writable folder; autostart uses standard user privileges for safety. Use the installer (Program Files) for seamless admin autostart."
                };
                let mut sys_toggles = Vec::with_capacity(2);
                if allows_replacement {
                    sys_toggles.push((
                        "\u{E7F8}",
                        s.sec_hide_native,
                        s.desc_hide_native,
                        cfg.hide_native_taskbar,
                        SettingAct::ToggleHideNative,
                    ));
                }
                sys_toggles.push((
                    "\u{E7E8}",
                    s.sec_autostart,
                    autostart_desc,
                    cfg.autostart,
                    SettingAct::ToggleAutostart,
                ));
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
                    &sys_toggles,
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

    fn draw_autohide_behavior_preview_card(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        cfg: &Config,
        lang: Lang,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let h = 134.0;
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        let gap = 12.0;
        let pane_w = ((w - 32.0 - gap) * 0.5).max(110.0);
        let lx = x + 16.0;
        let rx = lx + pane_w + gap;
        let py = *y + 30.0;
        let ph = h - 62.0;

        draw_text(
            dc,
            if lang == Lang::ZhCn { "自动隐藏状态示意" } else { "Auto-hide behavior" },
            &engine.fonts.caption_bold_left,
            lx,
            *y + 8.0,
            pane_w,
            18.0,
            fc.ink_primary,
        );
        draw_text(
            dc,
            if lang == Lang::ZhCn { "最大化窗口时任务栏样式" } else { "Maximized window style" },
            &engine.fonts.caption_bold_left,
            rx,
            *y + 8.0,
            pane_w,
            18.0,
            fc.ink_primary,
        );

        let bg = if fc.dark { Rgba::new(18, 22, 30, 0.92) } else { Rgba::new(236, 240, 248, 0.95) };
        let win_fill = if fc.dark { Rgba::new(42, 48, 66, 0.95) } else { Rgba::new(255, 255, 255, 0.96) };
        let ah_mode = cfg.effective_auto_hide_mode();
        let top_edge = cfg.bar_edge == BarEdge::Top;

        // Left pane: Auto-hide mode visual
        fill_round_rect(dc, lx, py, pane_w, ph, 7.0, bg);
        stroke_round_rect(dc, lx + 0.5, py + 0.5, pane_w - 1.0, ph - 1.0, 7.0, 1.0, fc.card_border);
        let bar_h = 11.0;
        let bar_y = if top_edge { py + 4.0 } else { py + ph - bar_h - 4.0 };
        match ah_mode {
            AutoHideMode::Never => {
                fill_round_rect(dc, lx + 18.0, py + 12.0, pane_w * 0.45, ph * 0.46, 4.0, win_fill);
                fill_round_rect(dc, lx + 8.0, bar_y, pane_w - 16.0, bar_h, 4.0, fc.accent);
            }
            AutoHideMode::Always => {
                stroke_round_rect(dc, lx + 8.5, bar_y + 0.5, pane_w - 17.0, bar_h - 1.0, 4.0, 1.0, fc.ink_secondary.with_alpha(0.35));
                let hot_y = if top_edge { py + 1.0 } else { py + ph - 3.0 };
                fill_rect(dc, lx + 8.0, hot_y, pane_w - 16.0, 2.0, Rgba::new(251, 146, 60, 0.9));
            }
            AutoHideMode::DodgeWindows => {
                fill_round_rect(dc, lx + 16.0, py + 8.0, pane_w - 32.0, ph - 14.0, 4.0, win_fill);
                stroke_round_rect(dc, lx + 16.5, py + 8.5, pane_w - 33.0, ph - 15.0, 4.0, 1.0, fc.accent.with_alpha(0.6));
                let hot_y = if top_edge { py + 1.0 } else { py + ph - 3.0 };
                fill_rect(dc, lx + 8.0, hot_y, pane_w - 16.0, 2.0, Rgba::new(251, 146, 60, 0.9));
            }
            AutoHideMode::DodgeMaximized => {
                fill_round_rect(dc, lx + 3.0, py + 3.0, pane_w - 6.0, ph - 6.0, 5.0, win_fill);
                stroke_round_rect(dc, lx + 3.5, py + 3.5, pane_w - 7.0, ph - 7.0, 5.0, 1.0, fc.accent.with_alpha(0.6));
                let hot_y = if top_edge { py + 1.0 } else { py + ph - 3.0 };
                fill_rect(dc, lx + 8.0, hot_y, pane_w - 16.0, 2.0, Rgba::new(251, 146, 60, 0.9));
            }
        }
        let ah_lbl = match (ah_mode, lang == Lang::ZhCn) {
            (AutoHideMode::Never, true) => "常驻显示 · 不自动隐藏",
            (AutoHideMode::Never, false) => "Always visible",
            (AutoHideMode::Always, true) => "始终隐藏 · 悬停橙色热区唤出",
            (AutoHideMode::Always, false) => "Always auto-hide · hover edge",
            (AutoHideMode::DodgeWindows, true) => "智能避让 · 窗口靠近即隐藏",
            (AutoHideMode::DodgeWindows, false) => "Dodge nearby windows",
            (AutoHideMode::DodgeMaximized, true) => "仅在窗口最大化时自动隐藏",
            (AutoHideMode::DodgeMaximized, false) => "Hide on maximized window",
        };
        draw_text(dc, ah_lbl, &engine.fonts.caption_center, lx, py + ph + 4.0, pane_w, 18.0, fc.ink_secondary);

        // Right pane: Maximized window bar appearance
        fill_round_rect(dc, rx, py, pane_w, ph, 7.0, bg);
        stroke_round_rect(dc, rx + 0.5, py + 0.5, pane_w - 1.0, ph - 1.0, 7.0, 1.0, fc.card_border);
        let max_wh = ph - bar_h - 6.0;
        let max_wy = if top_edge { py + bar_h + 3.0 } else { py + 3.0 };
        fill_round_rect(dc, rx + 3.0, max_wy, pane_w - 6.0, max_wh, 4.0, win_fill);
        let is_dock = cfg.bar_style == BarStyle::FloatingDock;
        let (bx, bw, br, bcol) = match cfg.maximized_bar_style {
            MaximizedBarStyle::Keep => {
                if is_dock {
                    (rx + 22.0, pane_w - 44.0, 5.0, fc.card_hover)
                } else {
                    (rx + 2.0, pane_w - 4.0, 2.0, fc.card_hover)
                }
            }
            MaximizedBarStyle::EnhanceBackdrop => {
                let col = if fc.dark { Rgba::new(26, 32, 46, 0.96) } else { Rgba::new(220, 228, 244, 0.96) };
                if is_dock {
                    (rx + 22.0, pane_w - 44.0, 5.0, col)
                } else {
                    (rx + 2.0, pane_w - 4.0, 2.0, col)
                }
            }
            MaximizedBarStyle::SnapToEdge => {
                let col = if fc.dark { Rgba::new(20, 25, 38, 0.98) } else { Rgba::new(228, 234, 246, 0.98) };
                (rx + 1.0, pane_w - 2.0, 0.0, col)
            }
        };
        let mb_y = if top_edge { py + 1.0 } else { py + ph - bar_h - 1.0 };
        fill_round_rect(dc, bx, mb_y, bw, bar_h, br, bcol);
        stroke_round_rect(dc, bx + 0.5, mb_y + 0.5, (bw - 1.0).max(1.0), bar_h - 1.0, br, 1.0, fc.accent.with_alpha(0.65));
        let max_lbl = match (cfg.maximized_bar_style, lang == Lang::ZhCn) {
            (MaximizedBarStyle::Keep, true) => "保持原外观 · 透明与圆角不变",
            (MaximizedBarStyle::Keep, false) => "Keep current appearance",
            (MaximizedBarStyle::EnhanceBackdrop, true) => "增强背板对比 · 提升可读性",
            (MaximizedBarStyle::EnhanceBackdrop, false) => "Boost backdrop contrast",
            (MaximizedBarStyle::SnapToEdge, true) => "贴边铺满 · 取消悬浮圆角",
            (MaximizedBarStyle::SnapToEdge, false) => "Snap to edge · flat bar",
        };
        draw_text(dc, max_lbl, &engine.fonts.caption_center, rx, py + ph + 4.0, pane_w, 18.0, fc.ink_secondary);
        *y += h + 10.0;
    }

    fn draw_multi_monitor_topology_card(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        cfg: &Config,
        _s: &Strings,
        lang: Lang,
        monitors: &[MonitorDesc],
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let simulated_second = monitors.len() <= 1;
        let disp_mons: Vec<MonitorDesc> = if !monitors.is_empty() && simulated_second {
            let m0 = &monitors[0];
            let mw = m0.width_px().max(1920);
            let mh = m0.height_px().max(1080);
            vec![
                m0.clone(),
                MonitorDesc {
                    handle: 0,
                    bounds: windows::Win32::Foundation::RECT {
                        left: m0.bounds.right + 40,
                        top: m0.bounds.top + mh / 10,
                        right: m0.bounds.right + 40 + (mw * 85) / 100,
                        bottom: m0.bounds.top + mh / 10 + (mh * 85) / 100,
                    },
                    dpi: m0.dpi,
                    is_primary: false,
                    device_name: "SIMULATED2".to_string(),
                    refresh_hz: m0.refresh_hz,
                },
            ]
        } else if monitors.is_empty() {
            vec![
                MonitorDesc {
                    handle: 0,
                    bounds: windows::Win32::Foundation::RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
                    dpi: 96,
                    is_primary: true,
                    device_name: "PRIMARY".to_string(),
                    refresh_hz: 60,
                },
                MonitorDesc {
                    handle: 0,
                    bounds: windows::Win32::Foundation::RECT { left: 1960, top: 100, right: 3560, bottom: 1000 },
                    dpi: 96,
                    is_primary: false,
                    device_name: "SIMULATED2".to_string(),
                    refresh_hz: 60,
                },
            ]
        } else {
            monitors.to_vec()
        };

        let stacked = w < 560.0;
        let card_h = if stacked { 324.0 } else { 206.0 };
        Self::draw_fluent_card(dc, x, *y, w, card_h, fc);

        let pri_col = fc.accent;
        let sec_col = if fc.dark { Rgba::new(52, 211, 153, 1.0) } else { Rgba::new(16, 163, 114, 1.0) };
        let hdr_txt = if simulated_second {
            if lang == Lang::ZhCn { "多屏任务栏与组件分布预览（单屏时模拟副屏）" } else { "Display & taskbar distribution (sim #2)" }
        } else if lang == Lang::ZhCn {
            "多屏任务栏与组件分布实时预览"
        } else {
            "Multi-monitor taskbar & component preview"
        };

        let pri_leg = if lang == Lang::ZhCn { "主屏窗口" } else { "Primary app" };
        let sec_leg = if lang == Lang::ZhCn { "副屏窗口" } else { "Secondary app" };
        let pri_leg_w = engine.measure_text_width(pri_leg, &engine.fonts.clock_date, 140.0, 18.0);
        let sec_leg_w = engine.measure_text_width(sec_leg, &engine.fonts.clock_date, 140.0, 18.0);
        let leg_total_w = 10.0 + pri_leg_w + 14.0 + 10.0 + sec_leg_w;
        let hdr_max_w = (w - 32.0 - leg_total_w - 12.0).max(80.0);
        draw_text(dc, hdr_txt, &engine.fonts.body_bold_left, x + 16.0, *y + 10.0, hdr_max_w, 20.0, fc.ink_primary);

        let mut lx_leg = x + w - 16.0 - sec_leg_w;
        draw_text(dc, sec_leg, &engine.fonts.clock_date, lx_leg, *y + 11.0, sec_leg_w + 2.0, 18.0, fc.ink_secondary);
        lx_leg -= 10.0;
        fill_circle(dc, lx_leg + 3.5, *y + 20.0, 3.5, sec_col);
        lx_leg -= 14.0 + pri_leg_w;
        draw_text(dc, pri_leg, &engine.fonts.clock_date, lx_leg, *y + 11.0, pri_leg_w + 2.0, 18.0, fc.ink_secondary);
        lx_leg -= 10.0;
        fill_circle(dc, lx_leg + 3.5, *y + 20.0, 3.5, pri_col);

        let inner_x = x + 14.0;
        let inner_y = *y + 36.0;
        let inner_w = (w - 28.0).max(160.0);
        let bg = if fc.dark { Rgba::new(16, 20, 28, 0.92) } else { Rgba::new(236, 240, 248, 0.95) };

        let (topo_rect, strips_rect) = if stacked {
            (
                HitRect::new(inner_x, inner_y, inner_w, 114.0),
                HitRect::new(inner_x, inner_y + 124.0, inner_w, card_h - 36.0 - 134.0),
            )
        } else {
            let topo_w = (inner_w * 0.28).clamp(158.0, 208.0);
            let gap = 12.0;
            let body_h = card_h - 48.0;
            (
                HitRect::new(inner_x, inner_y, topo_w, body_h),
                HitRect::new(inner_x + topo_w + gap, inner_y, (inner_w - topo_w - gap).max(200.0), body_h),
            )
        };

        // Left Panel: Physical Display Topology Map
        fill_round_rect(dc, topo_rect.x, topo_rect.y, topo_rect.w, topo_rect.h, 8.0, bg);
        stroke_round_rect(
            dc,
            topo_rect.x + 0.5,
            topo_rect.y + 0.5,
            topo_rect.w - 1.0,
            topo_rect.h - 1.0,
            8.0,
            1.0,
            fc.card_border,
        );
        let map_h = (topo_rect.h - 22.0).max(40.0);
        let map_rects = Self::compute_topology_monitor_rects(
            &disp_mons,
            topo_rect.x + 6.0,
            topo_rect.y + 4.0,
            (topo_rect.w - 12.0).max(60.0),
            map_h,
        );
        let mut ext_badges: Vec<(usize, f32, f32, f32, f32, bool)> = Vec::new();
        for (mi, (&(mx, my, mw, mh), mon)) in map_rects.iter().zip(disp_mons.iter()).enumerate() {
            let is_pri = mon.is_primary;
            let bar_here = cfg.multi_monitor_mode == MultiMonitorMode::AllMonitors || is_pri;
            let tint_col = if is_pri { pri_col } else { sec_col };
            let screen_fill = if bar_here {
                if fc.dark { Rgba::new(34, 40, 56, 0.96) } else { Rgba::new(252, 253, 255, 0.98) }
            } else {
                fc.card_bg.with_alpha(0.55)
            };
            fill_round_rect(dc, mx, my, mw, mh, 5.0, screen_fill);
            stroke_round_rect(
                dc,
                mx + 0.5,
                my + 0.5,
                (mw - 1.0).max(1.0),
                (mh - 1.0).max(1.0),
                5.0,
                if bar_here { 1.4 } else { 1.0 },
                if bar_here { tint_col } else { fc.card_border },
            );

            // Subtle desktop window silhouette inside monitor
            if mw >= 24.0 && mh >= 24.0 {
                let win_w = (mw * 0.56).clamp(10.0, mw - 10.0);
                let win_h = (mh * 0.42).clamp(8.0, mh - 14.0);
                let wx = mx + (mw - win_w) * 0.5;
                let wy = my + (mh - win_h) * 0.42;
                fill_round_rect(dc, wx, wy, win_w, win_h, 2.5, tint_col.with_alpha(if bar_here { 0.18 } else { 0.10 }));
            }

            if bar_here && mw >= 18.0 && mh >= 18.0 {
                let bar_thick = 4.5f32;
                let (bx, by, rw, rh) = match cfg.bar_edge {
                    BarEdge::Bottom => (mx + 2.0, my + mh - bar_thick - 2.0, mw - 4.0, bar_thick),
                    BarEdge::Top => (mx + 2.0, my + 2.0, mw - 4.0, bar_thick),
                    BarEdge::Left => (mx + 2.0, my + 2.0, bar_thick, mh - 4.0),
                    BarEdge::Right => (mx + mw - bar_thick - 2.0, my + 2.0, bar_thick, mh - 4.0),
                };
                fill_round_rect(dc, bx, by, rw, rh, 2.0, tint_col.with_alpha(0.90));
            }

            if mw >= 22.0 && mh >= 20.0 {
                let short_lbl = if mw >= 44.0 && mh >= 38.0 {
                    if is_pri {
                        if lang == Lang::ZhCn { "主屏" } else { "Pri" }
                    } else if lang == Lang::ZhCn {
                        "副屏"
                    } else {
                        "Sec"
                    }
                } else if is_pri {
                    if lang == Lang::ZhCn { "主" } else { "1" }
                } else if lang == Lang::ZhCn {
                    "副"
                } else {
                    "2"
                };
                let pw = if short_lbl.chars().count() >= 2 { 32.0f32 } else { 20.0f32 }.min((mw - 4.0).max(16.0));
                let ph = 15.0f32;
                let px = mx + (mw - pw) * 0.5;
                let py = my + (mh - ph) * 0.44;
                fill_round_rect(
                    dc,
                    px,
                    py,
                    pw,
                    ph,
                    4.0,
                    if bar_here { tint_col.with_alpha(0.22) } else { fc.card_hover },
                );
                draw_text(
                    dc,
                    short_lbl,
                    &engine.fonts.clock_date,
                    px,
                    py,
                    pw,
                    ph,
                    if bar_here { tint_col } else { fc.ink_secondary },
                );
            } else {
                ext_badges.push((mi, mx, my, mw, mh, is_pri));
            }
        }
        if !ext_badges.is_empty() {
            let (placed, _) = Self::compute_topology_external_badges(
                &ext_badges,
                &map_rects,
                (topo_rect.x + 6.0, topo_rect.y + 4.0, (topo_rect.w - 12.0).max(60.0), map_h),
            );
            for (mi, bx, by, bw, bh, is_pri) in placed {
                fill_round_rect(dc, bx, by, bw, bh, 3.0, if is_pri { pri_col } else { sec_col });
                draw_text(dc, &format!("{}", mi + 1), &engine.fonts.clock_date, bx, by, bw, bh, fc.accent_text);
            }
        }
        let edge_name = match (cfg.bar_edge, lang == Lang::ZhCn) {
            (BarEdge::Bottom, true) => "底部停靠",
            (BarEdge::Top, true) => "顶部停靠",
            (BarEdge::Left, true) => "左侧停靠",
            (BarEdge::Right, true) => "右侧停靠",
            (BarEdge::Bottom, false) => "Bottom",
            (BarEdge::Top, false) => "Top",
            (BarEdge::Left, false) => "Left",
            (BarEdge::Right, false) => "Right",
        };
        let topo_cap = if lang == Lang::ZhCn {
            format!("{} 块屏幕 · {edge_name}", disp_mons.len())
        } else {
            format!("{} displays · {edge_name}", disp_mons.len())
        };
        draw_text(
            dc,
            &topo_cap,
            &engine.fonts.caption_center,
            topo_rect.x + 6.0,
            topo_rect.y + topo_rect.h - 20.0,
            (topo_rect.w - 12.0).max(40.0),
            16.0,
            fc.ink_secondary,
        );

        // Right Panel: Enlarged Live Primary & Secondary Taskbar Strips
        let pri_mon = disp_mons.iter().find(|m| m.is_primary).unwrap_or(&disp_mons[0]);
        let sec_mon = disp_mons
            .iter()
            .find(|m| !m.is_primary)
            .or_else(|| disp_mons.get(1))
            .unwrap_or(pri_mon);
        let fmt_spec = |m: &MonitorDesc| -> String {
            let mw = m.width_px();
            let mh = m.height_px();
            let dpi = ((m.dpi as f32 / 96.0) * 100.0).round() as u32;
            let orient = if mh > mw {
                if lang == Lang::ZhCn { " 竖屏" } else { " Portrait" }
            } else {
                ""
            };
            format!("{mw}×{mh}{orient} · {dpi}%")
        };

        let row_gap = 10.0;
        let row_h = ((strips_rect.h - row_gap) * 0.5).max(54.0);
        for (row_idx, (mon, is_pri)) in [(pri_mon, true), (sec_mon, false)].into_iter().enumerate() {
            let ry = strips_rect.y + row_idx as f32 * (row_h + row_gap);
            let bar_here = cfg.multi_monitor_mode == MultiMonitorMode::AllMonitors || is_pri;
            let role_col = if is_pri { pri_col } else { sec_col };
            let badge_ch = if is_pri {
                if lang == Lang::ZhCn { "主" } else { "P" }
            } else if lang == Lang::ZhCn {
                "副"
            } else {
                "S"
            };
            let title_str = if is_pri {
                if lang == Lang::ZhCn {
                    format!("主屏任务栏  {}", fmt_spec(mon))
                } else {
                    format!("Primary Bar  {}", fmt_spec(mon))
                }
            } else {
                let sec_base = if simulated_second {
                    if lang == Lang::ZhCn { "模拟副屏任务栏" } else { "Simulated #2 Bar" }
                } else if lang == Lang::ZhCn {
                    "副屏任务栏"
                } else {
                    "Secondary Bar"
                };
                format!("{sec_base}  {}", fmt_spec(mon))
            };
            let scope_tag = if !bar_here {
                if lang == Lang::ZhCn { "已隐藏（仅主屏）" } else { "Hidden (Primary only)" }
            } else {
                match (cfg.window_scope, is_pri, lang == Lang::ZhCn) {
                    (WindowScope::AllBars, _, true) => "全部窗口（含跨屏）",
                    (WindowScope::AllBars, _, false) => "All windows",
                    (WindowScope::MainAllSecondaryOwn, true, true) => "主屏看全部窗口",
                    (WindowScope::MainAllSecondaryOwn, true, false) => "All windows",
                    (WindowScope::MainAllSecondaryOwn, false, true) => "仅本屏窗口",
                    (WindowScope::MainAllSecondaryOwn, false, false) => "Own screen only",
                    (WindowScope::OwnMonitor, _, true) => "仅本屏窗口",
                    (WindowScope::OwnMonitor, _, false) => "Own screen only",
                }
            };

            fill_round_rect(
                dc,
                strips_rect.x,
                ry + 1.0,
                16.0,
                16.0,
                4.0,
                if bar_here { role_col } else { fc.card_hover },
            );
            draw_text(
                dc,
                badge_ch,
                &engine.fonts.clock_date,
                strips_rect.x,
                ry + 1.0,
                16.0,
                16.0,
                if bar_here { fc.accent_text } else { fc.ink_secondary },
            );

            let tag_w = engine.measure_text_width(scope_tag, &engine.fonts.clock_date, 180.0, 18.0);
            let title_x = strips_rect.x + 22.0;
            let title_w = (strips_rect.w - 22.0 - tag_w - 10.0).max(60.0);
            draw_text(
                dc,
                &title_str,
                &engine.fonts.caption_bold_left,
                title_x,
                ry,
                title_w,
                18.0,
                if bar_here { fc.ink_primary } else { fc.ink_secondary },
            );
            draw_text(
                dc,
                scope_tag,
                &engine.fonts.clock_date,
                strips_rect.x + strips_rect.w - tag_w - 2.0,
                ry + 1.0,
                tag_w + 2.0,
                18.0,
                if bar_here { role_col } else { fc.ink_secondary },
            );

            let bar_y = ry + 21.0;
            let bar_h = (row_h - 21.0).clamp(32.0, 44.0);
            let bar_x = strips_rect.x;
            let bar_w = strips_rect.w;
            fill_round_rect(
                dc,
                bar_x,
                bar_y,
                bar_w,
                bar_h,
                9.0,
                if bar_here { bg } else { bg.with_alpha(0.50) },
            );
            stroke_round_rect(
                dc,
                bar_x + 0.5,
                bar_y + 0.5,
                bar_w - 1.0,
                bar_h - 1.0,
                9.0,
                1.0,
                if bar_here { role_col.with_alpha(0.32) } else { fc.card_border },
            );

            if !bar_here {
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "当前设置仅在主显示器显示任务栏" } else { "Taskbar hidden on secondary monitor" },
                    &engine.fonts.caption_center,
                    bar_x + 12.0,
                    bar_y,
                    (bar_w - 24.0).max(60.0),
                    bar_h,
                    fc.ink_secondary,
                );
                continue;
            }

            // Left cluster: Start + optional Search + optional TaskView
            let mut lx = bar_x + 8.0;
            let btn_h = (bar_h - 12.0).clamp(18.0, 24.0);
            let btn_y = bar_y + (bar_h - btn_h) * 0.5;
            fill_round_rect(dc, lx, btn_y, 22.0, btn_h, 5.0, fc.card_bg);
            draw_text(dc, "\u{E80F}", &engine.fonts.icon_xs, lx, btn_y, 22.0, btn_h, role_col);
            lx += 26.0;
            if cfg.effective_show_search(is_pri) {
                fill_round_rect(dc, lx, btn_y, 20.0, btn_h, 5.0, fc.card_hover);
                draw_text(dc, "\u{E721}", &engine.fonts.icon_xs, lx, btn_y, 20.0, btn_h, fc.ink_primary);
                lx += 24.0;
            }
            if cfg.effective_show_task_view(is_pri) {
                fill_round_rect(dc, lx, btn_y, 20.0, btn_h, 5.0, fc.card_hover);
                draw_text(dc, "\u{E7C4}", &engine.fonts.icon_xs, lx, btn_y, 20.0, btn_h, fc.ink_primary);
                lx += 24.0;
            }
            fill_rect(dc, lx + 2.0, bar_y + 9.0, 1.0, bar_h - 18.0, fc.card_border);
            lx += 8.0;

            // Right cluster (right-to-left component visibility reflection)
            let mut rx = bar_x + bar_w - 6.0;
            let min_rx = lx + 56.0;
            if cfg.show_desktop_scope.visible_on(is_pri) && rx - 7.0 >= min_rx {
                rx -= 6.0;
                fill_round_rect(dc, rx, bar_y + 8.0, 3.0, bar_h - 16.0, 1.5, role_col.with_alpha(0.65));
                rx -= 4.0;
            }
            if cfg.effective_show_notifications(is_pri) && rx - 18.0 >= min_rx {
                rx -= 18.0;
                draw_text(dc, "\u{EA8F}", &engine.fonts.icon_xs, rx, bar_y, 18.0, bar_h, fc.ink_primary);
                rx -= 2.0;
            }
            if cfg.clock_scope.visible_on(is_pri) && rx - 34.0 >= min_rx {
                rx -= 34.0;
                draw_text(dc, "19:07", &engine.fonts.clock_date, rx, bar_y, 34.0, bar_h, fc.ink_primary);
                rx -= 3.0;
            }
            if cfg.qs_scope.visible_on(is_pri) && rx - 32.0 >= min_rx {
                rx -= 32.0;
                fill_round_rect(dc, rx, btn_y, 32.0, btn_h, 5.0, fc.card_bg);
                draw_text(dc, "\u{E701}", &engine.fonts.icon_xs, rx + 1.0, btn_y, 15.0, btn_h, fc.ink_primary);
                draw_text(dc, "\u{E767}", &engine.fonts.icon_xs, rx + 16.0, btn_y, 15.0, btn_h, fc.ink_primary);
                rx -= 4.0;
            }
            if cfg.effective_show_ime(is_pri) && rx - 18.0 >= min_rx {
                rx -= 18.0;
                fill_round_rect(dc, rx, btn_y + 2.0, 18.0, btn_h - 4.0, 4.0, fc.card_hover);
                draw_text(dc, if lang == Lang::ZhCn { "中" } else { "EN" }, &engine.fonts.clock_date, rx, btn_y + 2.0, 18.0, btn_h - 4.0, fc.ink_primary);
                rx -= 4.0;
            }
            if cfg.tray_scope.visible_on(is_pri) && rx - 36.0 >= min_rx {
                rx -= 36.0;
                draw_text(dc, "\u{E70E}", &engine.fonts.icon_xs, rx, bar_y, 12.0, bar_h, fc.ink_secondary);
                draw_text(dc, "\u{E71B}", &engine.fonts.icon_xs, rx + 12.0, bar_y, 12.0, bar_h, fc.ink_primary);
                draw_text(dc, "\u{E946}", &engine.fonts.icon_xs, rx + 24.0, bar_y, 12.0, bar_h, fc.ink_primary);
                rx -= 3.0;
            }
            if cfg.show_sys_monitor && cfg.sys_monitor_scope.visible_on(is_pri) && rx - 36.0 >= min_rx {
                rx -= 36.0;
                fill_round_rect(dc, rx, btn_y + 1.0, 36.0, btn_h - 2.0, 4.0, fc.card_hover);
                draw_text(dc, "C 18%", &engine.fonts.clock_date, rx, btn_y + 1.0, 36.0, btn_h - 2.0, fc.ink_secondary);
                rx -= 4.0;
            }
            if rx < bar_x + bar_w - 8.0 {
                fill_rect(dc, rx - 1.0, bar_y + 9.0, 1.0, bar_h - 18.0, fc.card_border);
                rx -= 6.0;
            }

            // Center App Window Cluster (demonstrating window_scope & narrow overflow_mode)
            let apps_list: Vec<bool> = match (cfg.window_scope, is_pri) {
                (WindowScope::OwnMonitor, true) => vec![true, true, true],
                (WindowScope::AllBars | WindowScope::MainAllSecondaryOwn, true) => {
                    vec![true, true, true, false, false]
                }
                (WindowScope::AllBars, false) => vec![true, true, true, false, false, false],
                (WindowScope::MainAllSecondaryOwn | WindowScope::OwnMonitor, false) => {
                    vec![false, false, false, false]
                }
            };
            let apps_avail = (rx - lx).max(20.0);
            let sec_is_portrait = mon.height_px() > mon.width_px();
            let app_budget = if !is_pri {
                apps_avail.min(if sec_is_portrait { 86.0 } else { 98.0 })
            } else {
                apps_avail
            };

            let compact_ov = cfg.overflow_mode == TaskbarOverflowMode::CompactThenOverflow && !is_pri;
            let (tile_sz, tile_gap) = if compact_ov { (15.0f32, 2.5f32) } else { (20.0f32, 4.5f32) };
            let ov_pill_w = 26.0f32;
            let all_w = apps_list.len() as f32 * tile_sz + apps_list.len().saturating_sub(1) as f32 * tile_gap;
            let fit_cnt = if all_w <= app_budget + 0.5 {
                apps_list.len()
            } else {
                let rem = (app_budget - ov_pill_w - tile_gap).max(tile_sz);
                (1 + ((rem - tile_sz) / (tile_sz + tile_gap)).floor().max(0.0) as usize).min(apps_list.len())
            };
            let hidden_cnt = apps_list.len().saturating_sub(fit_cnt);

            let mut ax = lx;
            let tile_y = bar_y + (bar_h - tile_sz) * 0.5 - 1.5;
            for (ti, &is_pri_win) in apps_list.iter().take(fit_cnt).enumerate() {
                let w_col = if is_pri_win { pri_col } else { sec_col };
                fill_round_rect(dc, ax, tile_y, tile_sz, tile_sz, if compact_ov { 4.0 } else { 5.5 }, w_col.with_alpha(0.24));
                stroke_round_rect(
                    dc,
                    ax + 0.5,
                    tile_y + 0.5,
                    tile_sz - 1.0,
                    tile_sz - 1.0,
                    if compact_ov { 4.0 } else { 5.5 },
                    1.0,
                    w_col.with_alpha(0.75),
                );
                let em = (tile_sz * 0.42).max(5.0);
                fill_round_rect(
                    dc,
                    ax + (tile_sz - em) * 0.5,
                    tile_y + (tile_sz - em) * 0.5,
                    em,
                    em,
                    if is_pri_win { em * 0.25 } else { em * 0.5 },
                    w_col,
                );
                let pill_w = if ti == 0 { tile_sz * 0.52 } else { 5.0 };
                fill_round_rect(
                    dc,
                    ax + (tile_sz - pill_w) * 0.5,
                    bar_y + bar_h - 4.5,
                    pill_w,
                    2.2,
                    1.1,
                    w_col,
                );
                ax += tile_sz + tile_gap;
            }
            if hidden_cnt > 0 && ax + ov_pill_w <= rx + 1.0 {
                fill_round_rect(dc, ax, btn_y + 1.0, ov_pill_w, btn_h - 2.0, 5.0, role_col.with_alpha(0.20));
                stroke_round_rect(
                    dc,
                    ax + 0.5,
                    btn_y + 1.5,
                    ov_pill_w - 1.0,
                    btn_h - 3.0,
                    5.0,
                    1.0,
                    role_col.with_alpha(0.55),
                );
                draw_text(
                    dc,
                    &format!("+{hidden_cnt}"),
                    &engine.fonts.clock_date,
                    ax,
                    btn_y + 1.0,
                    ov_pill_w,
                    btn_h - 2.0,
                    role_col,
                );
            }
        }
        *y += card_h + 10.0;
    }
}
