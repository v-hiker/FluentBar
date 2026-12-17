use super::super::*;

impl SettingsWindow {
    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_start_menu_page(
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
                    if lang == Lang::ZhCn { "任务栏入口" } else { "Taskbar Entries" },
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
                    "\u{E721}",
                    s.comp_search,
                    s.desc_comp_search,
                    cfg.show_bar_search,
                    SettingAct::ToggleBarSearch,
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
                    "\u{E7C4}",
                    s.comp_task_view,
                    s.desc_comp_task_view,
                    cfg.show_bar_task_view,
                    SettingAct::ToggleBarTaskView,
                );
                *y += 6.0;
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "固定网格" } else { "Pinned Grid" },
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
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
                    "\u{F0E2}",
                    s.sec_start_cols,
                    &[
                        ("4", cfg.start_pinned_cols == 4, SettingAct::StartCols(4)),
                        ("5", cfg.start_pinned_cols == 5, SettingAct::StartCols(5)),
                        ("6", cfg.start_pinned_cols == 6, SettingAct::StartCols(6)),
                        ("7", cfg.start_pinned_cols == 7, SettingAct::StartCols(7)),
                        ("8", cfg.start_pinned_cols == 8, SettingAct::StartCols(8)),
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
                    "\u{E8FD}",
                    s.sec_start_rows,
                    &[
                        ("2", cfg.start_pinned_rows == 2, SettingAct::StartRows(2)),
                        ("3", cfg.start_pinned_rows == 3, SettingAct::StartRows(3)),
                        ("4", cfg.start_pinned_rows == 4, SettingAct::StartRows(4)),
                    ],
                );
                *y += 6.0;
                draw_text(
                    dc,
                    s.grp_start_appearance,
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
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
                    s.sec_start_layout,
                    &[
                        (
                            s.start_layout_compact,
                            cfg.start_menu_layout == StartMenuLayout::Compact,
                            SettingAct::StartMenuLayoutMode(StartMenuLayout::Compact),
                        ),
                        (
                            s.start_layout_standard,
                            cfg.start_menu_layout == StartMenuLayout::Standard,
                            SettingAct::StartMenuLayoutMode(StartMenuLayout::Standard),
                        ),
                        (
                            s.start_layout_spacious,
                            cfg.start_menu_layout == StartMenuLayout::Spacious,
                            SettingAct::StartMenuLayoutMode(StartMenuLayout::Spacious),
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
                    "\u{E80F}",
                    s.sec_start_default_view,
                    &[
                        (
                            s.start_view_pinned,
                            !cfg.start_default_all_apps,
                            SettingAct::StartDefaultAllApps(false),
                        ),
                        (
                            s.start_view_all_apps,
                            cfg.start_default_all_apps,
                            SettingAct::StartDefaultAllApps(true),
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
                    "\u{E8A9}",
                    s.sec_start_all_apps_view,
                    &[
                        (
                            s.view_grid,
                            cfg.start_all_apps_grid,
                            SettingAct::StartAllAppsGrid(true),
                        ),
                        (
                            s.view_list,
                            !cfg.start_all_apps_grid,
                            SettingAct::StartAllAppsGrid(false),
                        ),
                    ],
                );
                *y += 6.0;
                draw_text(
                    dc,
                    s.grp_start_content,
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
                    "\u{E734}",
                    s.sec_start_highlight_new,
                    if lang == Lang::ZhCn {
                        "在推荐区、全部应用顶部「最近添加」与磁贴上以角标凸显新安装的应用"
                    } else {
                        "Highlight newly installed apps with badges in Recommended, All apps, and Pinned"
                    },
                    cfg.start_highlight_new_apps,
                    SettingAct::ToggleStartHighlightNewApps,
                );
                if cfg.start_highlight_new_apps {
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
                        "\u{E787}",
                        s.sec_start_new_app_days,
                        &[
                            (
                                if lang == Lang::ZhCn { "3 天" } else { "3d" },
                                cfg.start_new_app_days == 3,
                                SettingAct::StartNewAppDays(3),
                            ),
                            (
                                if lang == Lang::ZhCn { "7 天" } else { "7d" },
                                cfg.start_new_app_days == 7,
                                SettingAct::StartNewAppDays(7),
                            ),
                            (
                                if lang == Lang::ZhCn { "14 天" } else { "14d" },
                                cfg.start_new_app_days == 14,
                                SettingAct::StartNewAppDays(14),
                            ),
                            (
                                if lang == Lang::ZhCn { "30 天" } else { "30d" },
                                cfg.start_new_app_days == 30,
                                SettingAct::StartNewAppDays(30),
                            ),
                        ],
                    );
                }
                let d_recent = if lang == Lang::ZhCn {
                    "在开始菜单下半区显示最近添加的应用与最近打开的文件（无广告）"
                } else {
                    "Display recently added apps and recent files in the lower section (ad-free)"
                };
                let d_recent_files = if lang == Lang::ZhCn {
                    "推荐区除了新安装应用外，也显示最近打开的文档与文件夹"
                } else {
                    "Also include recently opened files and folders alongside new apps"
                };
                let d_search_bar = if lang == Lang::ZhCn {
                    "在开始菜单顶部显示搜索框（关闭后仍可直接打字触发搜索）"
                } else {
                    "Display the top search pill (typing still searches even when hidden)"
                };
                let d_account = if lang == Lang::ZhCn {
                    "在开始菜单左下角显示当前 Windows 账户头像与用户名"
                } else {
                    "Show your Windows account avatar and name on the bottom left"
                };
                let d_folders = if lang == Lang::ZhCn {
                    "在开始菜单底部右侧显示下载、文档与桌面快捷入口"
                } else {
                    "Show Downloads, Documents, and Desktop shortcuts next to Power"
                };
                let mut start_toggles = Vec::with_capacity(5);
                start_toggles.push(("\u{E81C}", s.sec_start_show_recent, d_recent, cfg.start_show_recent, SettingAct::ToggleStartShowRecent));
                if cfg.start_show_recent {
                    start_toggles.push(("\u{E8A5}", s.sec_start_show_recent_files, d_recent_files, cfg.start_show_recent_files, SettingAct::ToggleStartShowRecentFiles));
                }
                start_toggles.push(("\u{E721}", s.sec_start_show_search_bar, d_search_bar, cfg.start_show_search_bar, SettingAct::ToggleStartShowSearchBar));
                start_toggles.push(("\u{E77B}", s.sec_start_show_account_name, d_account, cfg.start_show_account_name, SettingAct::ToggleStartShowAccountName));
                start_toggles.push(("\u{E8B7}", s.sec_start_show_footer_folders, d_folders, cfg.start_show_footer_folders, SettingAct::ToggleStartShowFooterFolders));
                Self::draw_card_toggle_group(
                    hits, clip, engine, dc, pal, fc, hovered, pressed, x, y, w, &start_toggles,
                );
    }

    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_tray_page(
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
                Self::draw_card_action(
                    hits, clip, engine, dc, fc, hovered, pressed, x, y, w, "\u{E74C}",
                    if lang == Lang::ZhCn { "第三方任务栏组件" } else { "Third-party taskbar components" },
                    if lang == Lang::ZhCn { "查看组件所在的屏幕、承载状态，并逐项启用或禁用管理" } else { "Inspect each component’s display and hosting status, or change who manages it" },
                    if lang == Lang::ZhCn { "管理组件" } else { "Manage" },
                    fc.ink_primary, SettingAct::ManageComponents,
                );
                if taskbar_drawings.native > 0 || taskbar_drawings.hosted > 0 {
                    let native = taskbar_drawings.native;
                    let hosted = taskbar_drawings.hosted;
                    let names_joined = if taskbar_drawings.names.is_empty() {
                        String::new()
                    } else if lang == Lang::ZhCn {
                        format!("（{}）", taskbar_drawings.names.join("、"))
                    } else {
                        format!(" ({})", taskbar_drawings.names.join(", "))
                    };
                    let is_hosted = hosted > 0;
                    let card_h = if is_hosted { 78.0 } else { 88.0 };
                    Self::draw_fluent_card(dc, x, *y, w, card_h, fc);
                    let dot_c = if is_hosted {
                        Rgba::new(34, 197, 94, 1.0)
                    } else {
                        Rgba::new(245, 158, 11, 1.0)
                    };
                    fill_round_rect(dc, x + 16.0, *y + 20.0, 8.0, 8.0, 4.0, dot_c);
                    let title_txt = if is_hosted {
                        if lang == Lang::ZhCn {
                            "已承载第三方任务栏扩展"
                        } else {
                            "Third-party taskbar extension hosted"
                        }
                    } else if taskbar_drawings.blocked_uipi {
                        if lang == Lang::ZhCn {
                            "第三方组件访问被拒绝"
                        } else {
                            "Access denied for a taskbar component"
                        }
                    } else if lang == Lang::ZhCn {
                        "检测到第三方任务栏绘制项"
                    } else {
                        "Third-party taskbar drawings detected"
                    };
                    let desc_txt = if is_hosted {
                        if lang == Lang::ZhCn {
                            format!("Batten 已承载 {hosted} 项{names_joined} · Windows 原生栏剩余 {native} 项")
                        } else {
                            format!("Batten hosts {hosted}{names_joined} · Windows hosts {native}")
                        }
                    } else if taskbar_drawings.blocked_uipi {
                        if lang == Lang::ZhCn {
                            format!(
                                "Windows 当前承载 {native} 项{names_joined}。打开组件管理器可查看各项状态和详细原因。"
                            )
                        } else {
                            format!(
                                "Windows hosts {native} item(s){names_joined}. Open the component manager for individual diagnostics."
                            )
                        }
                    } else if lang == Lang::ZhCn {
                        format!("Windows 承载 {native} 项{names_joined} · Batten 承载 {hosted} 项")
                    } else {
                        format!("Windows hosts {native}{names_joined} · Batten hosts {hosted}")
                    };
                    draw_text(
                        dc,
                        title_txt,
                        &engine.fonts.body_bold_left,
                        x + 32.0,
                        *y + 12.0,
                        w - 48.0,
                        20.0,
                        fc.ink_primary,
                    );
                    draw_text(
                        dc,
                        &desc_txt,
                        &engine.fonts.caption_wrap,
                        x + 32.0,
                        *y + 36.0,
                        w - 48.0,
                        card_h - 42.0,
                        fc.ink_secondary,
                    );
                    *y += card_h + 10.0;
                }

                Self::draw_tray_layout_preview_card(engine, dc, fc, cfg, lang, x, y, w);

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
                    s.sec_tray_outer_gap,
                    &format!("{} px", cfg.tray_outer_gap.round() as i32),
                    (cfg.tray_outer_gap / 16.0).clamp(0.0, 1.0),
                    (cfg.tray_outer_gap - def_cfg.tray_outer_gap).abs() > 0.2,
                    SettingAct::TrayOuterGap,
                    SettingAct::ResetTrayOuterGap,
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
                    s.sec_tray_inner_gap,
                    &format!("{} px", cfg.tray_inner_gap.round() as i32),
                    ((cfg.tray_inner_gap - 2.0) / 14.0).clamp(0.0, 1.0),
                    (cfg.tray_inner_gap - def_cfg.tray_inner_gap).abs() > 0.2,
                    SettingAct::TrayInnerGap,
                    SettingAct::ResetTrayInnerGap,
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
                    "\u{F0E2}",
                    s.sec_tray_overflow_layout,
                    &[
                        (
                            s.tray_layout_fixed_cols,
                            cfg.tray_overflow_layout == TrayOverflowLayout::FixedColumns,
                            SettingAct::TrayOverflowLayoutMode(TrayOverflowLayout::FixedColumns),
                        ),
                        (
                            s.tray_layout_fixed_rows,
                            cfg.tray_overflow_layout == TrayOverflowLayout::FixedRows,
                            SettingAct::TrayOverflowLayoutMode(TrayOverflowLayout::FixedRows),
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
                    s.sec_tray_overflow_count,
                    &format!("{}", cfg.tray_overflow_fixed_count),
                    ((cfg.tray_overflow_fixed_count as f32 - 2.0) / 8.0).clamp(0.0, 1.0),
                    cfg.tray_overflow_fixed_count != def_cfg.tray_overflow_fixed_count,
                    SettingAct::TrayOverflowCount,
                    SettingAct::ResetTrayOverflowCount,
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
                    "\u{E762}",
                    s.sec_tray_overflow_scrollable,
                    s.desc_tray_overflow_scrollable,
                    cfg.tray_overflow_scrollable,
                    SettingAct::ToggleTrayOverflowScroll,
                );
    }

    pub(in crate::settings_ui) fn compute_tray_preview_grid(
        layout: TrayOverflowLayout,
        fixed_count: u8,
        item_count: usize,
    ) -> (usize, usize) {
        let count = fixed_count.clamp(2, 10) as usize;
        let items = item_count.max(1);
        match layout {
            TrayOverflowLayout::FixedColumns => {
                let cols = count.min(items).max(1);
                let rows = items.div_ceil(cols).max(1);
                (cols, rows)
            }
            TrayOverflowLayout::FixedRows => {
                let rows = count.min(items).max(1);
                let cols = items.div_ceil(rows).max(1);
                (cols, rows)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tray_layout_preview_card(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        cfg: &Config,
        lang: Lang,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let h = 152.0;
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        draw_text(
            dc,
            if lang == Lang::ZhCn { "托盘间距与折叠网格实时示例" } else { "Tray spacing & overflow grid preview" },
            &engine.fonts.body_bold_left,
            x + 16.0,
            *y + 10.0,
            (w - 32.0).max(80.0),
            20.0,
            fc.ink_primary,
        );

        let split_gap = 12.0;
        let pane_w = ((w - 32.0 - split_gap) * 0.5).max(120.0);
        let left_x = x + 16.0;
        let right_x = left_x + pane_w + split_gap;
        let pane_y = *y + 38.0;
        let pane_h = h - 50.0;

        // Left pane: tray outer/inner spacing miniature strip
        let strip_bg = if fc.dark { Rgba::new(18, 22, 30, 0.92) } else { Rgba::new(236, 240, 248, 0.95) };
        fill_round_rect(dc, left_x, pane_y, pane_w, pane_h, 8.0, strip_bg);
        stroke_round_rect(dc, left_x + 0.5, pane_y + 0.5, pane_w - 1.0, pane_h - 1.0, 8.0, 1.0, fc.card_border);

        let inner_g = (cfg.tray_inner_gap * 0.72).clamp(1.5, 11.5);
        let outer_g = (cfg.tray_outer_gap * 0.85).clamp(2.0, 14.0);
        let icon_s = 14.0;
        let bar_h = 30.0;
        let bar_y = pane_y + (pane_h - bar_h) * 0.5 - 8.0;
        let tray_icons = ["\u{E71B}", "\u{E946}", "\u{E721}", "\u{E7F4}"];
        let icons_w = tray_icons.len() as f32 * icon_s + (tray_icons.len() - 1) as f32 * inner_g;
        let sys_w = 58.0;
        let total_w = 18.0 + inner_g + icons_w + outer_g + sys_w;
        let mut sx = left_x + ((pane_w - total_w) * 0.5).max(8.0);
        let bar_x = (sx - 8.0).max(left_x + 6.0);
        let bar_w = (total_w + 16.0).min(pane_w - 12.0);
        fill_round_rect(dc, bar_x, bar_y, bar_w, bar_h, 7.0, fc.card_bg);
        stroke_round_rect(dc, bar_x + 0.5, bar_y + 0.5, bar_w - 1.0, bar_h - 1.0, 7.0, 1.0, fc.card_border);

        draw_text(dc, "\u{E70E}", &engine.fonts.icon_xs, sx, bar_y, 16.0, bar_h, fc.ink_secondary);
        sx += 16.0 + inner_g;
        for (ti, glyph) in tray_icons.iter().enumerate() {
            if sx + icon_s > bar_x + bar_w - sys_w {
                break;
            }
            fill_round_rect(dc, sx, bar_y + (bar_h - 18.0) * 0.5, icon_s, 18.0, 4.0, fc.card_hover);
            draw_text(dc, glyph, &engine.fonts.icon_xs, sx, bar_y, icon_s, bar_h, fc.ink_primary);
            if ti + 1 < tray_icons.len() {
                fill_rect(dc, sx + icon_s, bar_y + 6.0, inner_g.max(1.0), bar_h - 12.0, fc.accent.with_alpha(0.28));
                sx += icon_s + inner_g;
            } else {
                sx += icon_s;
            }
        }
        fill_rect(dc, sx, bar_y + 5.0, outer_g.max(2.0), bar_h - 10.0, Rgba::new(251, 146, 60, 0.36));
        sx += outer_g;
        if sx + 48.0 <= bar_x + bar_w {
            draw_text(dc, "\u{E701}", &engine.fonts.icon_xs, sx, bar_y, 14.0, bar_h, fc.ink_secondary);
            draw_text(dc, "16:40", &engine.fonts.clock_date, sx + 16.0, bar_y, 38.0, bar_h, fc.ink_primary);
        }
        draw_text(
            dc,
            &format!(
                "{} {}px · {} {}px",
                if lang == Lang::ZhCn { "内" } else { "In" },
                cfg.tray_inner_gap.round() as i32,
                if lang == Lang::ZhCn { "外" } else { "Out" },
                cfg.tray_outer_gap.round() as i32
            ),
            &engine.fonts.caption_center,
            left_x + 6.0,
            pane_y + pane_h - 22.0,
            pane_w - 12.0,
            18.0,
            fc.ink_secondary,
        );

        // Right pane: miniature tray overflow popup grid
        fill_round_rect(dc, right_x, pane_y, pane_w, pane_h, 8.0, strip_bg);
        stroke_round_rect(dc, right_x + 0.5, pane_y + 0.5, pane_w - 1.0, pane_h - 1.0, 8.0, 1.0, fc.card_border);

        const SAMPLE_ITEMS: usize = 12;
        let (cols, rows) = Self::compute_tray_preview_grid(
            cfg.tray_overflow_layout,
            cfg.tray_overflow_fixed_count,
            SAMPLE_ITEMS,
        );
        let cell = if cols >= 7 || rows >= 5 { 11.0 } else { 14.0 };
        let cgap = 3.0;
        let pad = 6.0;
        let raw_pw = cols as f32 * cell + (cols.saturating_sub(1)) as f32 * cgap + pad * 2.0 + if cfg.tray_overflow_scrollable { 6.0 } else { 0.0 };
        let raw_ph = rows as f32 * cell + (rows.saturating_sub(1)) as f32 * cgap + pad * 2.0;
        let max_pw = pane_w - 14.0;
        let max_ph = pane_h - 28.0;
        let box_w = raw_pw.clamp(42.0, max_pw);
        let box_h = raw_ph.clamp(28.0, max_ph);
        let box_x = right_x + (pane_w - box_w) * 0.5;
        let box_y = pane_y + 6.0 + ((max_ph - box_h).max(0.0)) * 0.5;

        fill_round_rect(dc, box_x, box_y, box_w, box_h, 7.0, fc.card_bg);
        stroke_round_rect(dc, box_x + 0.5, box_y + 0.5, box_w - 1.0, box_h - 1.0, 7.0, 1.0, fc.card_border);

        let clip_rc = D2D_RECT_F {
            left: box_x + 2.0,
            top: box_y + 2.0,
            right: box_x + box_w - 2.0,
            bottom: box_y + box_h - 2.0,
        };
        unsafe {
            dc.PushAxisAlignedClip(&clip_rc, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let cell_colors = [
            Rgba::new(56, 146, 232, 0.85),
            Rgba::new(34, 197, 94, 0.85),
            Rgba::new(245, 158, 11, 0.85),
            Rgba::new(168, 85, 247, 0.85),
        ];
        for idx in 0..SAMPLE_ITEMS {
            let (r, c) = if cfg.tray_overflow_layout == TrayOverflowLayout::FixedColumns {
                (idx / cols, idx % cols)
            } else {
                (idx % rows, idx / rows)
            };
            let cx = box_x + pad + c as f32 * (cell + cgap);
            let cy = box_y + pad + r as f32 * (cell + cgap);
            fill_round_rect(dc, cx, cy, cell, cell, 3.5, cell_colors[idx % cell_colors.len()]);
        }
        if cfg.tray_overflow_scrollable && raw_ph > box_h + 1.0 {
            let sb_x = box_x + box_w - 4.5;
            let sb_h = ((box_h / raw_ph) * (box_h - 10.0)).clamp(10.0, box_h - 10.0);
            fill_round_rect(dc, sb_x, box_y + 5.0, 2.5, sb_h, 1.25, fc.accent);
        }
        unsafe {
            dc.PopAxisAlignedClip();
        }
        draw_text(
            dc,
            &format!("{cols}×{rows}{}", if cfg.tray_overflow_scrollable {
                if lang == Lang::ZhCn { " · 可滚动" } else { " · Scroll" }
            } else {
                ""
            }),
            &engine.fonts.caption_center,
            right_x + 6.0,
            pane_y + pane_h - 22.0,
            pane_w - 12.0,
            18.0,
            fc.ink_secondary,
        );
        *y += h + 10.0;
    }

    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_quick_settings_page(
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
                    s.grp_status_icons,
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 4.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 30.0;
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
                        ("\u{E701}", s.comp_wifi, s.desc_comp_wifi, cfg.show_bar_wifi, SettingAct::ToggleBarWifi),
                        ("\u{E702}", s.comp_bluetooth, s.desc_comp_bt, cfg.show_bar_bluetooth, SettingAct::ToggleBarBt),
                        ("\u{E767}", s.comp_volume, s.desc_comp_vol, cfg.show_bar_volume, SettingAct::ToggleBarVol),
                        ("\u{E962}", s.comp_scroll_volume, s.desc_comp_scroll_volume, cfg.scroll_volume_enabled, SettingAct::ToggleScrollVolume),
                        ("\u{E83F}", s.comp_battery, s.desc_comp_bat, cfg.show_bar_battery, SettingAct::ToggleBarBat),
                    ],
                );
                *y += 8.0;

                let mut enabled_tiles: Vec<QuickTileKind> = Vec::with_capacity(cfg.quick_tiles.len());
                for &tk in &cfg.quick_tiles {
                    if !enabled_tiles.contains(&tk) {
                        enabled_tiles.push(tk);
                    }
                }
                let enabled_cnt = enabled_tiles.len();
                let mut all_tiles: Vec<(QuickTileKind, bool)> = enabled_tiles
                    .into_iter()
                    .map(|tk| (tk, true))
                    .collect();
                for &tk in QuickTileKind::ALL_NATIVE {
                    if !all_tiles.iter().any(|&(k, _)| k == tk) {
                        all_tiles.push((tk, false));
                    }
                }
                let total_cnt = all_tiles.len();
                let zh_ui = lang == Lang::ZhCn;
                let summary = if zh_ui {
                    format!("已启用 {enabled_cnt} / 共 {total_cnt} 项 · 拖动左侧抓手调整快捷面板顺序")
                } else {
                    format!("{enabled_cnt} enabled / {total_cnt} total · Drag left handle to reorder panel")
                };

                let row_h = 46.0f32;
                let row_pitch = row_h + 6.0;
                let rows_h = all_tiles.len() as f32 * row_pitch;
                let card_h = 56.0 + rows_h + 8.0;
                Self::draw_fluent_card(dc, x, *y, w, card_h, fc);
                draw_text(
                    dc,
                    s.sec_tiles_hint,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0).max(40.0),
                    20.0,
                    fc.ink_primary,
                );
                draw_text(
                    dc,
                    &summary,
                    &engine.fonts.caption_left,
                    x + 16.0,
                    *y + 33.0,
                    (w - 32.0).max(40.0),
                    16.0,
                    fc.ink_secondary,
                );

                let list_top_y = *y + 56.0;
                let row_x = x + 14.0;
                let row_w = (w - 28.0).max(120.0);
                let has_grips = enabled_cnt > 1;
                if has_grips {
                    *reorder_list_meta = Some(ReorderListMeta {
                        kind: ReorderListKind::QuickTiles,
                        list_top_y,
                        row_h,
                        row_pitch,
                        row_x,
                        row_w,
                        count: enabled_cnt,
                    });
                }

                let draw_tile_row = |hits: &mut Vec<HitItem>,
                                     idx: usize,
                                     tk: QuickTileKind,
                                     on: bool,
                                     rr: HitRect,
                                     is_dragged: bool,
                                     suppress_hits: bool| {
                    let row_bg = if is_dragged {
                        fc.card_hover
                    } else if on {
                        fc.ctrl_bg
                    } else {
                        fc.card_bg
                    };
                    let row_border = if is_dragged {
                        fc.accent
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

                    if has_grips && on {
                        let r_grip = HitRect::new(rr.x + 2.0, rr.y, 26.0, rr.h);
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
                        draw_drag_grip(dc, rr.x + 15.0, rr.y + rr.h * 0.5, grip_col);
                        if !suppress_hits {
                            Self::push_scroll_hit(
                                hits,
                                clip,
                                r_grip,
                                SettingAct::DragReorder(ReorderListKind::QuickTiles, idx),
                                false,
                            );
                        }
                    }

                    let ix = rr.x + if has_grips { 30.0 } else { 12.0 };
                    let iy_ic = rr.y + (rr.h - 28.0) * 0.5;
                    fill_round_rect(
                        dc,
                        ix,
                        iy_ic,
                        28.0,
                        28.0,
                        6.0,
                        if on {
                            fc.accent.with_alpha(0.14)
                        } else {
                            pal.pill_bg
                        },
                    );
                    draw_text(
                        dc,
                        Self::tile_icon_glyph(tk),
                        &engine.fonts.icon_sm,
                        ix,
                        iy_ic,
                        28.0,
                        28.0,
                        if on { fc.accent } else { fc.ink_secondary },
                    );

                    let right_anchor = rr.x + rr.w - 12.0;
                    let tog_x = right_anchor - 40.0;
                    let text_x = ix + 38.0;
                    let text_w = (tog_x - 10.0 - text_x).max(40.0);
                    draw_text(
                        dc,
                        Self::tile_label(tk, s),
                        &engine.fonts.body_bold_left,
                        text_x,
                        rr.y,
                        text_w,
                        rr.h,
                        if on { fc.ink_primary } else { fc.ink_secondary },
                    );

                    let act_y = rr.y + (rr.h - 28.0) * 0.5;
                    let r_tog = HitRect::new(tog_x - 4.0, act_y - 2.0, 48.0, 32.0);
                    let st_t = if suppress_hits {
                        ControlVisualState::Rest
                    } else {
                        Self::item_state(hits.len(), hovered, pressed, false)
                    };
                    let tile_prog = with_ui_anim(if on { 1.0 } else { 0.0 }, |anim, en| {
                        anim.toggle_progress(UiAnimState::hash_key(&("tile_tog", format!("{tk:?}"))), on, en)
                    });
                    draw_fluent_toggle(
                        dc,
                        tog_x,
                        act_y + 4.0,
                        tile_prog,
                        pal,
                        st_t,
                    );
                    if !suppress_hits {
                        Self::push_named_hit(hits, clip, r_tog, SettingAct::ToggleTile(tk), Self::tile_label(tk,s), Role::Toggle(on));
                    }
                };

                let active_drag = reorder_drag.filter(|d| {
                    d.kind == ReorderListKind::QuickTiles
                        && has_grips
                        && d.from_idx < enabled_cnt
                        && d.count == enabled_cnt
                });
                if let Some(drag) = active_drag {
                    let slot_y = list_top_y + drag.target_idx as f32 * row_pitch;
                    fill_round_rect(
                        dc,
                        row_x,
                        slot_y,
                        row_w,
                        row_h,
                        6.0,
                        fc.accent.with_alpha(0.08),
                    );
                    stroke_round_rect(
                        dc,
                        row_x + 0.75,
                        slot_y + 0.75,
                        row_w - 1.5,
                        row_h - 1.5,
                        6.0,
                        1.5,
                        fc.accent.with_alpha(0.55),
                    );
                    for (idx, &(tk, on)) in all_tiles.iter().enumerate() {
                        if idx == drag.from_idx {
                            continue;
                        }
                        let visual_idx = if idx < enabled_cnt {
                            Self::reorder_visual_slot(idx, drag.from_idx, drag.target_idx)
                        } else {
                            idx
                        };
                        let ry = list_top_y + visual_idx as f32 * row_pitch;
                        draw_tile_row(hits, idx, tk, on, HitRect::new(row_x, ry, row_w, row_h), false, true);
                    }
                    let (tk, on) = all_tiles[drag.from_idx];
                    let max_drag_y = list_top_y + (enabled_cnt.saturating_sub(1) as f32) * row_pitch + 8.0;
                    let drag_y = (drag.cursor_y - drag.grab_offset_y)
                        .clamp(list_top_y - 8.0, max_drag_y);
                    draw_tile_row(
                        hits,
                        drag.from_idx,
                        tk,
                        on,
                        HitRect::new(row_x, drag_y, row_w, row_h),
                        true,
                        true,
                    );
                } else {
                    for (idx, &(tk, on)) in all_tiles.iter().enumerate() {
                        let ry = list_top_y + idx as f32 * row_pitch;
                        draw_tile_row(hits, idx, tk, on, HitRect::new(row_x, ry, row_w, row_h), false, false);
                    }
                }
                *y += card_h + 10.0;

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
                    "\u{E706}",
                    s.sec_unsupported_brightness,
                    s.desc_unsupported_brightness,
                    cfg.show_unsupported_brightness,
                    SettingAct::ToggleUnsupportedBrightness,
                );
    }

    #[allow(clippy::too_many_arguments, unused_variables)]
    pub(super) fn draw_clock_page(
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
                // Compact Inline Live Clock Preview Card (supports Analog Dial + Digital)
                let st_local = unsafe { GetLocalTime() };
                let live_t = format_clock_string(&cfg.clock_time_format, &st_local, lang);
                let live_d = format_clock_string(&cfg.clock_date_format, &st_local, lang);
                let analog_reserve = if cfg.calendar_show_analog_clock { 74.0 } else { 0.0 };
                let stack_preview = w < (380.0 + analog_reserve);
                let preview_h = if stack_preview {
                    if cfg.calendar_show_analog_clock { 134.0 } else { 124.0 }
                } else if cfg.calendar_show_analog_clock {
                    84.0
                } else {
                    72.0
                };
                Self::draw_fluent_card(dc, x, *y, w, preview_h, fc);
                let text_w = if stack_preview {
                    (w - 32.0).max(60.0)
                } else {
                    (w - 200.0 - analog_reserve).max(90.0)
                };
                let text_top = if stack_preview {
                    *y + 12.0
                } else {
                    *y + (preview_h - 44.0) * 0.5
                };
                draw_text(
                    dc,
                    s.clock_preview_label,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    text_top,
                    text_w,
                    20.0,
                    fc.ink_primary,
                );
                draw_text(
                    dc,
                    &format!("{} · {}", cfg.clock_time_format, cfg.clock_date_format),
                    &engine.fonts.caption_left,
                    x + 16.0,
                    text_top + 22.0,
                    text_w,
                    18.0,
                    fc.ink_secondary,
                );
                let sample_box = if stack_preview {
                    let row2_y = *y + 62.0;
                    if cfg.calendar_show_analog_clock {
                        let dial_r = 26.0;
                        let dial_cx = x + 16.0 + dial_r;
                        let dial_cy = row2_y + 28.0;
                        draw_analog_clock(
                            dc,
                            dial_cx,
                            dial_cy,
                            dial_r,
                            &st_local,
                            cfg.show_clock_seconds,
                            pal,
                            cfg.is_dark(),
                        );
                        let bx = dial_cx + dial_r + 14.0;
                        HitRect::new(bx, row2_y + 4.0, (x + w - 16.0 - bx).max(80.0), 48.0)
                    } else {
                        HitRect::new(x + 16.0, row2_y, (w - 32.0).max(80.0), 48.0)
                    }
                } else {
                    if cfg.calendar_show_analog_clock {
                        let dial_cx = x + w - 178.0 - 38.0;
                        let dial_cy = *y + preview_h * 0.5;
                        draw_analog_clock(
                            dc,
                            dial_cx,
                            dial_cy,
                            28.0,
                            &st_local,
                            cfg.show_clock_seconds,
                            pal,
                            cfg.is_dark(),
                        );
                    }
                    HitRect::new(x + w - 178.0, *y + (preview_h - 48.0) * 0.5, 162.0, 48.0)
                };
                fill_round_rect(
                    dc,
                    sample_box.x,
                    sample_box.y,
                    sample_box.w,
                    sample_box.h,
                    6.0,
                    fc.ctrl_bg,
                );
                stroke_round_rect(
                    dc,
                    sample_box.x + 0.5,
                    sample_box.y + 0.5,
                    sample_box.w - 1.0,
                    sample_box.h - 1.0,
                    6.0,
                    1.0,
                    fc.ctrl_border,
                );
                if !cfg.clock_show_date || live_d.is_empty() {
                    draw_text(
                        dc,
                        &live_t,
                        &engine.fonts.body_bold_center,
                        sample_box.x + 6.0,
                        sample_box.y,
                        sample_box.w - 12.0,
                        sample_box.h,
                        fc.ink_primary,
                    );
                } else if cfg.clock_single_line {
                    draw_text(
                        dc,
                        &format!("{live_t}  {live_d}"),
                        &engine.fonts.body_bold_center,
                        sample_box.x + 6.0,
                        sample_box.y,
                        sample_box.w - 12.0,
                        sample_box.h,
                        fc.ink_primary,
                    );
                } else {
                    draw_text(
                        dc,
                        &live_t,
                        &engine.fonts.body_bold_center,
                        sample_box.x + 6.0,
                        sample_box.y + 5.0,
                        sample_box.w - 12.0,
                        20.0,
                        fc.ink_primary,
                    );
                    draw_text(
                        dc,
                        &live_d,
                        &engine.fonts.caption_center,
                        sample_box.x + 6.0,
                        sample_box.y + 26.0,
                        sample_box.w - 12.0,
                        16.0,
                        fc.ink_secondary,
                    );
                }
                *y += preview_h + 10.0;

                let mut time_opts: Vec<(&str, bool, SettingAct)> = vec![
                    (
                        "HH:mm",
                        cfg.clock_time_format == "HH:mm",
                        SettingAct::ClockTimeFmt("HH:mm".to_string()),
                    ),
                    (
                        "HH:mm:ss",
                        cfg.clock_time_format == "HH:mm:ss",
                        SettingAct::ClockTimeFmt("HH:mm:ss".to_string()),
                    ),
                    (
                        "h:mm tt",
                        cfg.clock_time_format == "h:mm tt",
                        SettingAct::ClockTimeFmt("h:mm tt".to_string()),
                    ),
                ];
                if !time_opts.iter().any(|(_, sel, _)| *sel) && !cfg.clock_time_format.is_empty() {
                    let custom = cfg.clock_time_format.as_str();
                    time_opts.push((custom, true, SettingAct::ClockTimeFmt(custom.to_string())));
                }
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
                    "\u{E823}",
                    s.sec_clock_time_fmt,
                    ComboId::ClockTimeFmt,
                    &time_opts,
                );
                let df3 = if lang == Lang::ZhCn {
                    "M月d日 周E"
                } else {
                    "ddd, MMM d"
                };
                let alt_df3 = if lang == Lang::ZhCn { "ddd, MMM d" } else { "M月d日 周E" };
                let mut date_opts: Vec<(&str, bool, SettingAct)> = vec![
                    (
                        "yyyy/MM/dd",
                        cfg.clock_date_format == "yyyy/MM/dd",
                        SettingAct::ClockDateFmt("yyyy/MM/dd".to_string()),
                    ),
                    (
                        df3,
                        cfg.clock_date_format == df3 || cfg.clock_date_format == alt_df3,
                        SettingAct::ClockDateFmt(df3.to_string()),
                    ),
                    (
                        "MM-dd",
                        cfg.clock_date_format == "MM-dd",
                        SettingAct::ClockDateFmt("MM-dd".to_string()),
                    ),
                ];
                if !date_opts.iter().any(|(_, sel, _)| *sel) && !cfg.clock_date_format.is_empty() {
                    let custom = cfg.clock_date_format.as_str();
                    date_opts.push((custom, true, SettingAct::ClockDateFmt(custom.to_string())));
                }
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
                    "\u{E787}",
                    s.sec_clock_date_fmt,
                    ComboId::ClockDateFmt,
                    &date_opts,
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
                    "\u{E787}",
                    s.sec_clock_show_date,
                    if lang == Lang::ZhCn {
                        "在任务栏时钟下方或旁边显示当前日期"
                    } else {
                        "Display date alongside or beneath the taskbar time"
                    },
                    cfg.clock_show_date,
                    SettingAct::ToggleClockShowDate,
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
                    "\u{E8FD}",
                    s.sec_clock_single_line,
                    if lang == Lang::ZhCn {
                        "将时间和日期合并显示在同一行，节省纵向空间"
                    } else {
                        "Display time and date on a single compact line"
                    },
                    cfg.clock_single_line,
                    SettingAct::ToggleClockSingleLine,
                );

                *y += 8.0;
                draw_text(
                    dc,
                    s.grp_calendar_display,
                    &engine.fonts.body_bold_left,
                    x,
                    *y,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;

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
                    s.sec_calendar_layout,
                    &[
                        (
                            s.cal_layout_compact,
                            cfg.calendar_panel_layout == CalendarPanelLayout::Compact,
                            SettingAct::CalendarPanelLayoutMode(CalendarPanelLayout::Compact),
                        ),
                        (
                            s.cal_layout_standard,
                            cfg.calendar_panel_layout == CalendarPanelLayout::Standard,
                            SettingAct::CalendarPanelLayoutMode(CalendarPanelLayout::Standard),
                        ),
                        (
                            s.cal_layout_expanded,
                            cfg.calendar_panel_layout == CalendarPanelLayout::Expanded,
                            SettingAct::CalendarPanelLayoutMode(CalendarPanelLayout::Expanded),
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
                    "\u{E823}",
                    s.sec_calendar_show_clock_header,
                    if lang == Lang::ZhCn {
                        "在日历弹窗顶部展示大号实时数字时钟"
                    } else {
                        "Show the large digital clock header above the calendar"
                    },
                    cfg.calendar_show_clock_header,
                    SettingAct::ToggleCalendarClockHeader,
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
                    "\u{E916}",
                    s.sec_cal_analog_clock,
                    s.desc_cal_analog_clock,
                    cfg.calendar_show_analog_clock,
                    SettingAct::ToggleCalendarAnalogClock,
                );

                let wk_order: [u8; 7] = [1, 0, 6, 2, 3, 4, 5];
                let wk_opts: Vec<(&str, bool, SettingAct)> = wk_order
                    .into_iter()
                    .map(|d| {
                        (
                            s.weekdays_full[d as usize],
                            cfg.calendar_week_start % 7 == d,
                            SettingAct::CalendarWeekStart(d),
                        )
                    })
                    .collect();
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
                    "\u{E8BF}",
                    s.sec_cal_week_start,
                    ComboId::CalendarWeekStart,
                    &wk_opts,
                );

                let month_mode_opts = [
                    (
                        s.cal_mode_full_week,
                        cfg.calendar_month_mode == CalendarMonthMode::FullWeek,
                        SettingAct::CalendarMonthMode(CalendarMonthMode::FullWeek),
                    ),
                    (
                        s.cal_mode_month_only,
                        cfg.calendar_month_mode == CalendarMonthMode::MonthOnly,
                        SettingAct::CalendarMonthMode(CalendarMonthMode::MonthOnly),
                    ),
                    (
                        s.cal_mode_align_day1,
                        cfg.calendar_month_mode == CalendarMonthMode::AlignDayOne,
                        SettingAct::CalendarMonthMode(CalendarMonthMode::AlignDayOne),
                    ),
                ];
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
                    "\u{E787}",
                    s.sec_cal_month_mode,
                    &month_mode_opts,
                );

                let mut cal_toggles = vec![
                    ("\u{E8FD}", s.sec_cal_week_numbers, s.desc_cal_week_numbers, cfg.calendar_show_week_numbers, SettingAct::ToggleCalendarWeekNumbers),
                    ("\u{E734}", s.sec_cal_highlight_weekends, s.desc_cal_highlight_weekends, cfg.calendar_highlight_weekends, SettingAct::ToggleCalendarHighlightWeekends),
                    ("\u{E7C1}", s.sec_cal_show_holidays, s.desc_cal_show_holidays, cfg.calendar_show_holidays, SettingAct::ToggleCalendarHolidays),
                ];
                if lang == Lang::ZhCn {
                    cal_toggles.push(("\u{E8A1}", s.sec_cal_show_lunar, s.desc_cal_show_lunar, cfg.calendar_show_lunar, SettingAct::ToggleCalendarLunar));
                }
                Self::draw_card_toggle_group(
                    hits, clip, engine, dc, pal, fc, hovered, pressed, x, y, w, &cal_toggles,
                );
    }
}
