use super::*;

impl SettingsWindow {
    pub(super) fn icon_align_options(s: &Strings, cur: IconAlign) -> [(&'static str, bool, SettingAct); 3] {
        [
            (
                s.align_left,
                cur == IconAlign::Left,
                SettingAct::IconAlign(IconAlign::Left),
            ),
            (
                s.align_center,
                cur == IconAlign::Center,
                SettingAct::IconAlign(IconAlign::Center),
            ),
            (
                s.align_right,
                cur == IconAlign::Right,
                SettingAct::IconAlign(IconAlign::Right),
            ),
        ]
    }

    pub(super) fn edge_hotzone_ruler_y(box_y: f32, box_h: f32, px: f32, top_edge: bool) -> f32 {
        let frac = (px / 12.0).clamp(0.0, 1.0);
        if top_edge {
            box_y + frac * box_h
        } else {
            box_y + box_h - frac * box_h
        }
    }

    pub(super) fn edge_hotzone_band_layout(
        box_y: f32,
        box_h: f32,
        trigger_px: i32,
        top_edge: bool,
    ) -> (f32, f32, f32) {
        let px = (trigger_px as f32).clamp(1.0, 12.0);
        let band_h = (px / 12.0) * box_h;
        let active_y = Self::edge_hotzone_ruler_y(box_y, box_h, px, top_edge);
        let band_top = if top_edge { box_y } else { active_y };
        (band_top, band_h, active_y)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_inspector_contents(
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
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        recording: Option<RecordTarget>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        tab: SettingsTab,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let _ = (monitors, running_exes, recording, lang);
        match tab {
            SettingsTab::Material => {
                Self::draw_insp_seg(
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
                    s.sec_theme,
                    &[
                        (
                            s.theme_system,
                            cfg.theme_mode == ThemeMode::System,
                            SettingAct::Theme(ThemeMode::System),
                        ),
                        (
                            s.theme_dark,
                            cfg.theme_mode == ThemeMode::Dark,
                            SettingAct::Theme(ThemeMode::Dark),
                        ),
                        (
                            s.theme_light,
                            cfg.theme_mode == ThemeMode::Light,
                            SettingAct::Theme(ThemeMode::Light),
                        ),
                    ],
                );
                Self::draw_insp_combo(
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
                    s.sec_material,
                    ComboId::Material,
                    &[
                        (
                            s.mat_liquid,
                            cfg.material == BackdropMaterial::LiquidGlass,
                            SettingAct::Material(BackdropMaterial::LiquidGlass),
                        ),
                        (
                            s.mat_acrylic,
                            cfg.material == BackdropMaterial::Acrylic,
                            SettingAct::Material(BackdropMaterial::Acrylic),
                        ),
                        (
                            "Mica",
                            cfg.material == BackdropMaterial::Mica,
                            SettingAct::Material(BackdropMaterial::Mica),
                        ),
                        (
                            "Mica Alt",
                            cfg.material == BackdropMaterial::MicaAlt,
                            SettingAct::Material(BackdropMaterial::MicaAlt),
                        ),
                        (
                            s.mat_solid,
                            cfg.material == BackdropMaterial::Solid,
                            SettingAct::Material(BackdropMaterial::Solid),
                        ),
                    ],
                );
                let mut mat_ref = def_cfg.clone();
                mat_ref.apply_material_preset(cfg.material);
                match cfg.material {
                    BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic => {
                        Self::draw_insp_label(engine, dc, fc, x, y, w, s.grp_glass_texture);
                        let transparency = (1.0 - cfg.glass_opacity).clamp(0.0, 1.0);
                        Self::draw_insp_slider(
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
                            s.sec_opacity,
                            &format!("{}%", (transparency * 100.0).round() as i32),
                            transparency,
                            (cfg.glass_opacity - mat_ref.glass_opacity).abs() > 0.015,
                            SettingAct::Opacity,
                            SettingAct::ResetOpacity,
                        );
                        Self::draw_insp_slider(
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
                            s.sec_glass_blur,
                            &format!("{}%", (cfg.glass_blur * 100.0).round() as i32),
                            cfg.glass_blur.clamp(0.0, 1.0),
                            (cfg.glass_blur - mat_ref.glass_blur).abs() > 0.015,
                            SettingAct::GlassBlur,
                            SettingAct::ResetGlassBlur,
                        );
                        Self::draw_insp_label(engine, dc, fc, x, y, w, s.sec_glass_tint);
                        let tints = [
                            (GlassTintPreset::Auto, s.tint_auto, None),
                            (GlassTintPreset::White, s.tint_white, Some(Rgba::new(255, 255, 255, 1.0))),
                            (GlassTintPreset::WarmWhite, s.tint_warm_white, Some(Rgba::new(255, 230, 200, 1.0))),
                            (GlassTintPreset::CoolBlue, s.tint_cool_blue, Some(Rgba::new(211, 230, 255, 1.0))),
                            (GlassTintPreset::Rose, s.tint_rose, Some(Rgba::new(255, 208, 220, 1.0))),
                            (GlassTintPreset::Mint, s.tint_mint, Some(Rgba::new(204, 244, 224, 1.0))),
                            (GlassTintPreset::Graphite, s.tint_graphite, Some(Rgba::new(46, 49, 56, 1.0))),
                        ];
                        let t_count = tints.len();
                        let t_gap = 5.0f32;
                        let t_cols = Self::compute_adaptive_grid_cols(w, 28.0, 7, t_gap);
                        let tw = ((w - (t_cols.saturating_sub(1) as f32) * t_gap) / t_cols as f32).max(22.0);
                        for (ti, (gt, lbl, opt_col)) in tints.into_iter().enumerate() {
                            let ci = ti % t_cols;
                            let ri = ti / t_cols;
                            let tr = HitRect::new(
                                x + ci as f32 * (tw + t_gap),
                                *y + ri as f32 * 32.0,
                                tw,
                                26.0,
                            );
                            let selected = cfg.glass_tint == gt;
                            if let Some(c) = opt_col {
                                fill_round_rect(dc, tr.x, tr.y, tr.w, tr.h, 6.0, c);
                            } else {
                                fill_round_rect(dc, tr.x, tr.y, tr.w, tr.h, 6.0, fc.card_bg);
                                draw_text(
                                    dc,
                                    lbl,
                                    &engine.fonts.caption_center,
                                    tr.x + 2.0,
                                    tr.y,
                                    (tr.w - 4.0).max(8.0),
                                    tr.h,
                                    if selected { fc.accent } else { fc.ink_primary },
                                );
                            }
                            stroke_round_rect(
                                dc,
                                tr.x + 0.5,
                                tr.y + 0.5,
                                tr.w - 1.0,
                                tr.h - 1.0,
                                6.0,
                                1.0,
                                fc.ctrl_border,
                            );
                            if selected {
                                stroke_round_rect(
                                    dc,
                                    tr.x - 1.5,
                                    tr.y - 1.5,
                                    tr.w + 3.0,
                                    tr.h + 3.0,
                                    7.5,
                                    2.0,
                                    fc.accent,
                                );
                            }
                            Self::push_named_hit(hits, clip, tr, SettingAct::GlassTint(gt), lbl, Role::Toggle(selected));
                        }
                        let t_rows = (t_count + t_cols - 1) / t_cols;
                        *y += t_rows as f32 * 32.0 + 6.0;

                        Self::draw_insp_label(engine, dc, fc, x, y, w, s.grp_glass_lighting);
                        Self::draw_insp_toggle(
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
                            s.sec_liquid_specular,
                            cfg.liquid_specular,
                            SettingAct::ToggleLiquidSpecular,
                        );
                        if cfg.liquid_specular {
                            Self::draw_insp_slider(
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
                                s.sec_dock_highlight,
                                &format!("{}%", (cfg.dock_highlight_strength * 100.0).round() as i32),
                                cfg.dock_highlight_strength.clamp(0.0, 1.0),
                                (cfg.dock_highlight_strength - mat_ref.dock_highlight_strength).abs() > 0.015,
                                SettingAct::DockHighlight,
                                SettingAct::ResetDockHighlight,
                            );
                        }
                    }
                    BackdropMaterial::Mica | BackdropMaterial::MicaAlt => {
                        Self::draw_insp_slider(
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
                            s.sec_mica_tint,
                            &format!("{}%", (cfg.mica_tint_strength * 100.0).round() as i32),
                            ((cfg.mica_tint_strength - 0.05) / (0.85 - 0.05)).clamp(0.0, 1.0),
                            (cfg.mica_tint_strength - def_cfg.mica_tint_strength).abs() > 0.01,
                            SettingAct::MicaTint,
                            SettingAct::ResetMicaTint,
                        );
                        if cfg.bar_style == BarStyle::FloatingDock {
                            Self::draw_insp_slider(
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
                                s.sec_dock_highlight,
                                &format!("{}%", (cfg.dock_highlight_strength * 100.0).round() as i32),
                                cfg.dock_highlight_strength.clamp(0.0, 1.0),
                                (cfg.dock_highlight_strength - def_cfg.dock_highlight_strength).abs() > 0.01,
                                SettingAct::DockHighlight,
                                SettingAct::ResetDockHighlight,
                            );
                        }
                    }
                    BackdropMaterial::Solid => {
                        Self::draw_insp_label(engine, dc, fc, x, y, w, s.sec_solid_palette);
                        let presets = [
                            (SolidColorPreset::Slate, Rgba::new(54, 62, 78, 1.0)),
                            (SolidColorPreset::Charcoal, Rgba::new(28, 30, 36, 1.0)),
                            (SolidColorPreset::Midnight, Rgba::new(26, 44, 78, 1.0)),
                            (SolidColorPreset::Pearl, Rgba::new(235, 238, 245, 1.0)),
                            (SolidColorPreset::Mist, Rgba::new(186, 208, 210, 1.0)),
                        ];
                        let preset_count = presets.len();
                        let cols = Self::compute_adaptive_grid_cols(w, 42.0, 5, 8.0);
                        let sw = ((w - (cols.saturating_sub(1) as f32) * 8.0) / cols as f32).max(20.0);
                        for (si, (pr, col)) in presets.into_iter().enumerate() {
                            let col_i = si % cols;
                            let row_i = si / cols;
                            let sr = HitRect::new(
                                x + col_i as f32 * (sw + 8.0),
                                *y + row_i as f32 * 34.0,
                                sw,
                                26.0,
                            );
                            fill_round_rect(dc, sr.x, sr.y, sr.w, sr.h, 4.0, col);
                            stroke_round_rect(
                                dc,
                                sr.x + 0.5,
                                sr.y + 0.5,
                                sr.w - 1.0,
                                sr.h - 1.0,
                                4.0,
                                1.0,
                                fc.ctrl_border,
                            );
                            if cfg.solid_color_preset == pr {
                                stroke_round_rect(
                                    dc,
                                    sr.x - 1.5,
                                    sr.y - 1.5,
                                    sr.w + 3.0,
                                    sr.h + 3.0,
                                    5.0,
                                    2.0,
                                    fc.accent,
                                );
                            }
                            let name = match pr {
                                SolidColorPreset::Slate => if lang == Lang::ZhCn {"板岩灰"} else {"Slate"},
                                SolidColorPreset::Charcoal => if lang == Lang::ZhCn {"炭灰"} else {"Charcoal"},
                                SolidColorPreset::Midnight => if lang == Lang::ZhCn {"午夜蓝"} else {"Midnight"},
                                SolidColorPreset::Pearl => if lang == Lang::ZhCn {"珍珠白"} else {"Pearl"},
                                SolidColorPreset::Mist => if lang == Lang::ZhCn {"雾青"} else {"Mist"},
                            };
                            Self::push_named_hit(hits, clip, sr, SettingAct::SolidPreset(pr), name, Role::Toggle(cfg.solid_color_preset == pr));
                        }
                        let rows = (preset_count + cols - 1) / cols;
                        *y += rows as f32 * 34.0 + 4.0;
                    }
                }
                if cfg.bar_style == BarStyle::FloatingDock {
                    Self::draw_insp_slider(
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
                        s.sec_dock_shadow,
                        &format!("{}%", (cfg.dock_shadow_strength * 100.0).round() as i32),
                        cfg.dock_shadow_strength.clamp(0.0, 1.0),
                        (cfg.dock_shadow_strength - def_cfg.dock_shadow_strength).abs() > 0.01,
                        SettingAct::DockShadow,
                        SettingAct::ResetDockShadow,
                    );
                }

                Self::draw_insp_label(engine, dc, fc, x, y, w, s.grp_flyout_backdrop);
                Self::draw_insp_toggle(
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
                    s.sec_flyout_material_independent,
                    cfg.flyout_material_independent,
                    SettingAct::ToggleFlyoutMaterialIndependent,
                );
                if cfg.flyout_material_independent {
                    Self::draw_insp_combo(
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
                        s.sec_flyout_material,
                        ComboId::FlyoutMaterial,
                        &[
                            (
                                s.mat_liquid,
                                cfg.flyout_material == BackdropMaterial::LiquidGlass,
                                SettingAct::FlyoutMaterial(BackdropMaterial::LiquidGlass),
                            ),
                            (
                                s.mat_acrylic,
                                cfg.flyout_material == BackdropMaterial::Acrylic,
                                SettingAct::FlyoutMaterial(BackdropMaterial::Acrylic),
                            ),
                            (
                                "Mica",
                                cfg.flyout_material == BackdropMaterial::Mica,
                                SettingAct::FlyoutMaterial(BackdropMaterial::Mica),
                            ),
                            (
                                "Mica Alt",
                                cfg.flyout_material == BackdropMaterial::MicaAlt,
                                SettingAct::FlyoutMaterial(BackdropMaterial::MicaAlt),
                            ),
                            (
                                s.mat_solid,
                                cfg.flyout_material == BackdropMaterial::Solid,
                                SettingAct::FlyoutMaterial(BackdropMaterial::Solid),
                            ),
                        ],
                    );
                    if matches!(
                        cfg.flyout_material,
                        BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
                    ) {
                        let mut fly_ref = def_cfg.clone();
                        fly_ref.apply_flyout_material_preset(cfg.flyout_material);
                        let fly_transp = (1.0 - cfg.flyout_glass_opacity).clamp(0.0, 1.0);
                        Self::draw_insp_slider(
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
                            s.sec_flyout_opacity,
                            &format!("{}%", (fly_transp * 100.0).round() as i32),
                            fly_transp,
                            (cfg.flyout_glass_opacity - fly_ref.flyout_glass_opacity).abs()
                                > 0.015,
                            SettingAct::FlyoutOpacity,
                            SettingAct::ResetFlyoutOpacity,
                        );
                        Self::draw_insp_slider(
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
                            s.sec_flyout_blur,
                            &format!("{}%", (cfg.flyout_glass_blur * 100.0).round() as i32),
                            cfg.flyout_glass_blur.clamp(0.0, 1.0),
                            (cfg.flyout_glass_blur - fly_ref.flyout_glass_blur).abs() > 0.015,
                            SettingAct::FlyoutGlassBlur,
                            SettingAct::ResetFlyoutGlassBlur,
                        );
                    }
                }
            }

            SettingsTab::Shape => {
                Self::draw_insp_seg(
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
                    s.sec_bar_style,
                    &[
                        (
                            s.style_win11,
                            cfg.bar_style == BarStyle::Windows11,
                            SettingAct::BarStyle(BarStyle::Windows11),
                        ),
                        (
                            s.style_dock,
                            cfg.bar_style == BarStyle::FloatingDock,
                            SettingAct::BarStyle(BarStyle::FloatingDock),
                        ),
                    ],
                );
                Self::draw_insp_seg(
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
                    s.sec_edge,
                    &[
                        (
                            s.edge_bottom,
                            cfg.bar_edge == BarEdge::Bottom,
                            SettingAct::BarEdge(BarEdge::Bottom),
                        ),
                        (
                            s.edge_top,
                            cfg.bar_edge == BarEdge::Top,
                            SettingAct::BarEdge(BarEdge::Top),
                        ),
                    ],
                );
                Self::draw_insp_seg(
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
                    s.sec_align,
                    &Self::icon_align_options(s, cfg.icon_align),
                );
                Self::draw_insp_slider(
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
                    s.sec_bar_height,
                    &format!("{} px", cfg.bar_height),
                    ((cfg.bar_height as f32 - 40.0) / 32.0).clamp(0.0, 1.0),
                    cfg.bar_height != def_cfg.bar_height,
                    SettingAct::BarHeight,
                    SettingAct::ResetBarHeight,
                );
                Self::draw_insp_slider(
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
                    s.sec_icon_size,
                    &format!("{} px", cfg.icon_size.round() as i32),
                    ((cfg.icon_size - 20.0) / 24.0).clamp(0.0, 1.0),
                    (cfg.icon_size - def_cfg.icon_size).abs() > 0.2,
                    SettingAct::IconSize,
                    SettingAct::ResetIconSize,
                );
                Self::draw_insp_slider(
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
                    s.sec_icon_gap,
                    &format!("{} px", cfg.icon_gap.round() as i32),
                    ((cfg.icon_gap - 2.0) / 18.0).clamp(0.0, 1.0),
                    (cfg.icon_gap - def_cfg.icon_gap).abs() > 0.2,
                    SettingAct::IconGap,
                    SettingAct::ResetIconGap,
                );
                if cfg.bar_style == BarStyle::FloatingDock {
                    Self::draw_insp_toggle(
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
                        s.sec_dock_auto_width,
                        cfg.dock_auto_width,
                        SettingAct::ToggleDockAutoWidth,
                    );
                    Self::draw_insp_slider(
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
                        s.sec_dock_radius,
                        &format!("{} px", cfg.dock_corner_radius.round() as i32),
                        ((cfg.dock_corner_radius - 6.0) / 30.0).clamp(0.0, 1.0),
                        (cfg.dock_corner_radius - def_cfg.dock_corner_radius).abs() > 0.2,
                        SettingAct::DockRadius,
                        SettingAct::ResetDockRadius,
                    );
                    Self::draw_insp_slider(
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
                        s.sec_dock_margin,
                        &format!("{} px", cfg.dock_margin.round() as i32),
                        ((cfg.dock_margin - 4.0) / 36.0).clamp(0.0, 1.0),
                        (cfg.dock_margin - def_cfg.dock_margin).abs() > 0.2,
                        SettingAct::DockMargin,
                        SettingAct::ResetDockMargin,
                    );
                    Self::draw_insp_slider(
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
                        s.sec_dock_padding,
                        &format!("{} px", cfg.dock_padding.round() as i32),
                        ((cfg.dock_padding - 6.0) / 22.0).clamp(0.0, 1.0),
                        (cfg.dock_padding - def_cfg.dock_padding).abs() > 0.2,
                        SettingAct::DockPadding,
                        SettingAct::ResetDockPadding,
                    );
                }
            }

            SettingsTab::Taskbar => {
                Self::draw_insp_toggle(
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
                    s.sec_zoom_enabled,
                    cfg.magnification_enabled,
                    SettingAct::ToggleZoom,
                );
                if cfg.magnification_enabled {
                    Self::draw_insp_toggle(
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
                        s.sec_zoom_secondary,
                        cfg.secondary_magnification_enabled,
                        SettingAct::ToggleZoomSecondary,
                    );
                    Self::draw_insp_combo(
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
                        s.sec_zoom_preset,
                        ComboId::DockPreset,
                        &[
                            (
                                s.preset_macos_wave,
                                cfg.dock_anim_preset == DockAnimPreset::MacOsWave,
                                SettingAct::DockPreset(DockAnimPreset::MacOsWave),
                            ),
                            (
                                s.preset_snappy,
                                cfg.dock_anim_preset == DockAnimPreset::SnappySpring,
                                SettingAct::DockPreset(DockAnimPreset::SnappySpring),
                            ),
                            (
                                s.preset_fluent,
                                cfg.dock_anim_preset == DockAnimPreset::FluentSmooth,
                                SettingAct::DockPreset(DockAnimPreset::FluentSmooth),
                            ),
                        ],
                    );
                    Self::draw_insp_slider(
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
                        s.sec_zoom_scale,
                        &format!("{:.2}x", cfg.max_zoom_scale),
                        ((cfg.max_zoom_scale - 1.05) / 1.15).clamp(0.0, 1.0),
                        (cfg.max_zoom_scale - def_cfg.max_zoom_scale).abs() > 0.01,
                        SettingAct::ZoomScale,
                        SettingAct::ResetZoomScale,
                    );
                    Self::draw_insp_slider(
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
                        s.sec_zoom_radius,
                        &format!("{} px", cfg.zoom_radius.round() as i32),
                        ((cfg.zoom_radius - 60.0) / 180.0).clamp(0.0, 1.0),
                        (cfg.zoom_radius - def_cfg.zoom_radius).abs() > 0.5,
                        SettingAct::ZoomRadius,
                        SettingAct::ResetZoomRadius,
                    );
                    Self::draw_insp_slider(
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
                        s.motion_response_label,
                        &format!("{:.2} s", cfg.spring_response),
                        ((cfg.spring_response - 0.10) / 0.35).clamp(0.0, 1.0),
                        (cfg.spring_response - def_cfg.spring_response).abs() > 0.005,
                        SettingAct::SpringResponse,
                        SettingAct::ResetSpringResponse,
                    );
                    Self::draw_insp_slider(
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
                        s.motion_bounce_label,
                        &format!("{:.2}", cfg.spring_bounce),
                        (cfg.spring_bounce / 0.45).clamp(0.0, 1.0),
                        (cfg.spring_bounce - def_cfg.spring_bounce).abs() > 0.005,
                        SettingAct::SpringBounce,
                        SettingAct::ResetSpringBounce,
                    );
                }

                Self::draw_insp_toggle(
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
                    s.sec_hover_bounce,
                    cfg.hover_bounce_enabled,
                    SettingAct::ToggleHoverBounce,
                );
                if cfg.hover_bounce_enabled {
                    Self::draw_insp_slider(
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
                        s.sec_hover_bounce_delay,
                        &format!("{} ms", cfg.hover_bounce_delay_ms),
                        ((cfg.hover_bounce_delay_ms as f32 - 100.0) / 1400.0).clamp(0.0, 1.0),
                        cfg.hover_bounce_delay_ms != def_cfg.hover_bounce_delay_ms,
                        SettingAct::HoverBounceDelay,
                        SettingAct::ResetHoverBounceDelay,
                    );
                    Self::draw_insp_slider(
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
                        s.sec_hover_bounce_height,
                        &format!("{:.1} px", cfg.hover_bounce_height),
                        ((cfg.hover_bounce_height - 1.0) / 9.0).clamp(0.0, 1.0),
                        (cfg.hover_bounce_height - def_cfg.hover_bounce_height).abs() > 0.1,
                        SettingAct::HoverBounceHeight,
                        SettingAct::ResetHoverBounceHeight,
                    );
                }

                Self::draw_insp_combo(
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
                    s.sec_win_anim,
                    ComboId::WinAnim,
                    &[
                        (
                            s.win_anim_native,
                            cfg.window_anim_style == WindowAnimStyle::Native,
                            SettingAct::WinAnim(WindowAnimStyle::Native),
                        ),
                        (
                            s.win_anim_mac_genie,
                            cfg.window_anim_style == WindowAnimStyle::MacGenie,
                            SettingAct::WinAnim(WindowAnimStyle::MacGenie),
                        ),
                        (
                            s.win_anim_scale,
                            cfg.window_anim_style == WindowAnimStyle::DockScale,
                            SettingAct::WinAnim(WindowAnimStyle::DockScale),
                        ),
                        (
                            s.win_anim_mac_suck,
                            cfg.window_anim_style == WindowAnimStyle::MacSuck,
                            SettingAct::WinAnim(WindowAnimStyle::MacSuck),
                        ),
                        (
                            s.win_anim_none,
                            cfg.window_anim_style == WindowAnimStyle::None,
                            SettingAct::WinAnim(WindowAnimStyle::None),
                        ),
                    ],
                );
                Self::draw_insp_toggle(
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
                    s.sec_animations,
                    cfg.animations_enabled,
                    SettingAct::ToggleAnimations,
                );
                Self::draw_insp_toggle(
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
                    s.sec_launch_bounce,
                    cfg.launch_bounce,
                    SettingAct::ToggleBounce,
                );
                Self::draw_insp_combo(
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
                    s.sec_notification_icon_effect,
                    ComboId::NotificationIconEffect,
                    &[
                        (s.notification_icon_flash, NotificationIconEffect::Flash),
                        (s.notification_icon_bounce, NotificationIconEffect::Bounce),
                        (s.notification_icon_off, NotificationIconEffect::Off),
                    ].map(|(label, effect)| {
                        (label, cfg.notification_icon_effect == effect, SettingAct::NotificationIconEffect(effect))
                    }),
                );
                Self::draw_insp_combo(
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
                    s.sec_tray_notification_effect,
                    ComboId::TrayNotificationEffect,
                    &[
                        (s.tray_notification_native, TrayNotificationEffect::NativeBlink),
                        (s.tray_notification_bounce, TrayNotificationEffect::Bounce),
                        (s.tray_notification_flash, TrayNotificationEffect::Flash),
                        (s.tray_notification_off, TrayNotificationEffect::Off),
                    ].map(|(label, effect)| {
                        (label, cfg.tray_notification_effect == effect, SettingAct::TrayNotificationEffect(effect))
                    }),
                );
            }
            _ => {}
        }
    }
}
