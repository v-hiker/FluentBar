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
        expanded_accordions: &std::collections::HashSet<AccordionId>,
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
                            (GlassTintPreset::Graphite, s.tint_graphite, Some(Rgba::new(58, 62, 72, 1.0))),
                        ];
                        let inner_x = x + 10.0;
                        let inner_w = (w - 20.0).max(40.0);
                        let auto_w = 40.0f32.min(inner_w * 0.36);
                        let dot_sz = 20.0f32;
                        let dot_gap = 7.5f32;
                        let mut cur_x = inner_x;
                        let mut rel_y = 0.0f32;
                        let mut placed = Vec::with_capacity(tints.len());
                        for (ti, (gt, lbl, opt_col)) in tints.into_iter().enumerate() {
                            if ti == 0 {
                                let r = HitRect::new(cur_x, rel_y, auto_w, 22.0);
                                cur_x += auto_w + 9.0;
                                placed.push((gt, lbl, opt_col, r, true));
                            } else {
                                if cur_x + dot_sz > inner_x + inner_w + 0.5 {
                                    cur_x = inner_x;
                                    rel_y += 28.0;
                                }
                                let r = HitRect::new(cur_x, rel_y + 1.0, dot_sz, dot_sz);
                                cur_x += dot_sz + dot_gap;
                                placed.push((gt, lbl, opt_col, r, false));
                            }
                        }
                        let card_h = rel_y + 22.0 + 20.0;
                        fill_squircle_ctx(dc, x, *y, w, card_h, 10.0, fc.card_bg);
                        if fc.dark {
                            fill_squircle_top_sheen_ctx(dc, x, *y, w, card_h, 10.0, 0.05);
                        }
                        stroke_squircle_ctx(
                            dc,
                            x + 0.5,
                            *y + 0.5,
                            (w - 1.0).max(1.0),
                            (card_h - 1.0).max(1.0),
                            9.5,
                            1.0,
                            fc.card_border,
                        );
                        let sel_ring = if fc.dark {
                            Rgba::new(255, 255, 255, 0.78)
                        } else {
                            Rgba::new(24, 30, 42, 0.68)
                        };
                        let base_y = *y + 10.0;
                        for (gt, lbl, opt_col, mut r, is_auto) in placed {
                            r.y += base_y;
                            let selected = cfg.glass_tint == gt;
                            if is_auto {
                                let auto_bg = if selected {
                                    if fc.dark { Rgba::new(255, 255, 255, 0.14) } else { Rgba::new(24, 30, 42, 0.08) }
                                } else {
                                    fc.seg_track
                                };
                                fill_squircle_ctx(dc, r.x, r.y, r.w, r.h, 11.0, auto_bg);
                                if selected {
                                    stroke_squircle_ctx(
                                        dc,
                                        r.x + 0.5,
                                        r.y + 0.5,
                                        r.w - 1.0,
                                        r.h - 1.0,
                                        10.5,
                                        1.4,
                                        sel_ring,
                                    );
                                }
                                draw_text(
                                    dc,
                                    lbl,
                                    if selected {
                                        &engine.fonts.caption_bold_center
                                    } else {
                                        &engine.fonts.caption_center
                                    },
                                    r.x + 2.0,
                                    r.y,
                                    (r.w - 4.0).max(8.0),
                                    r.h,
                                    if selected { fc.ink_primary } else { fc.ink_secondary },
                                );
                            } else {
                                let cx = r.x + r.w * 0.5;
                                let cy = r.y + r.h * 0.5;
                                if let Some(c) = opt_col {
                                    fill_circle(dc, cx, cy, 9.5, c);
                                }
                                stroke_circle(
                                    dc,
                                    cx,
                                    cy,
                                    9.25,
                                    1.0,
                                    Rgba::new(15, 23, 42, if fc.dark { 0.35 } else { 0.16 }),
                                );
                                if fc.dark {
                                    stroke_circle(dc, cx, cy, 9.25, 0.75, Rgba::new(255, 255, 255, 0.22));
                                }
                                if selected {
                                    stroke_circle(dc, cx, cy, 12.0, 1.6, sel_ring);
                                }
                            }
                            Self::push_named_hit(hits, clip, r, SettingAct::GlassTint(gt), lbl, Role::Toggle(selected));
                        }
                        *y += card_h + ui_density().insp_card_gap;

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
                        let inner_x = x + 12.0;
                        let inner_w = (w - 24.0).max(40.0);
                        let dot_sz = 22.0f32;
                        let dot_gap = 10.0f32;
                        let mut cur_x = inner_x;
                        let mut rel_y = 0.0f32;
                        let mut placed = Vec::with_capacity(presets.len());
                        for (pr, col) in presets {
                            if cur_x + dot_sz > inner_x + inner_w + 0.5 {
                                cur_x = inner_x;
                                rel_y += 30.0;
                            }
                            placed.push((pr, col, HitRect::new(cur_x, rel_y, dot_sz, dot_sz)));
                            cur_x += dot_sz + dot_gap;
                        }
                        let card_h = rel_y + dot_sz + 20.0;
                        fill_squircle_ctx(dc, x, *y, w, card_h, 10.0, fc.card_bg);
                        if fc.dark {
                            fill_squircle_top_sheen_ctx(dc, x, *y, w, card_h, 10.0, 0.05);
                        }
                        stroke_squircle_ctx(
                            dc,
                            x + 0.5,
                            *y + 0.5,
                            (w - 1.0).max(1.0),
                            (card_h - 1.0).max(1.0),
                            9.5,
                            1.0,
                            fc.card_border,
                        );
                        let sel_ring = if fc.dark {
                            Rgba::new(255, 255, 255, 0.78)
                        } else {
                            Rgba::new(24, 30, 42, 0.68)
                        };
                        let base_y = *y + 10.0;
                        for (pr, col, mut sr) in placed {
                            sr.y += base_y;
                            let cx = sr.x + sr.w * 0.5;
                            let cy = sr.y + sr.h * 0.5;
                            fill_circle(dc, cx, cy, 10.5, col);
                            stroke_circle(
                                dc,
                                cx,
                                cy,
                                10.25,
                                1.0,
                                Rgba::new(15, 23, 42, if fc.dark { 0.35 } else { 0.16 }),
                            );
                            if fc.dark {
                                stroke_circle(dc, cx, cy, 10.25, 0.75, Rgba::new(255, 255, 255, 0.22));
                            }
                            if cfg.solid_color_preset == pr {
                                stroke_circle(dc, cx, cy, 13.0, 1.6, sel_ring);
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
                        *y += card_h + ui_density().insp_card_gap;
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
                        (
                            s.edge_left,
                            cfg.bar_edge == BarEdge::Left,
                            SettingAct::BarEdge(BarEdge::Left),
                        ),
                        (
                            s.edge_right,
                            cfg.bar_edge == BarEdge::Right,
                            SettingAct::BarEdge(BarEdge::Right),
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
                        s.sec_zoom_preset,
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
                    s.sec_notification_icon_effect,
                    &[
                        (s.notification_icon_flash, NotificationIconEffect::Flash),
                        (s.notification_icon_bounce, NotificationIconEffect::Bounce),
                        (s.notification_icon_off, NotificationIconEffect::Off),
                    ].map(|(label, effect)| {
                        (label, cfg.notification_icon_effect == effect, SettingAct::NotificationIconEffect(effect))
                    }),
                );
                if cfg.notification_icon_effect != NotificationIconEffect::Off {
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
                        s.sec_taskbar_alert_style,
                        &[
                            (s.taskbar_alert_style_glow, TaskbarAlertStyle::Glow),
                            (s.taskbar_alert_style_soft_plate, TaskbarAlertStyle::SoftPlate),
                            (s.taskbar_alert_style_badge, TaskbarAlertStyle::Badge),
                        ].map(|(label, style)| {
                            (label, cfg.taskbar_alert_style == style, SettingAct::TaskbarAlertStyle(style))
                        }),
                    );
                }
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
                    s.sec_tray_notification_effect,
                    &[
                        (s.tray_notification_breathe, TrayNotificationEffect::Breathe),
                        (s.tray_notification_bounce, TrayNotificationEffect::Bounce),
                        (s.tray_notification_flash, TrayNotificationEffect::Flash),
                        (s.tray_notification_native, TrayNotificationEffect::NativeBlink),
                        (s.tray_notification_off, TrayNotificationEffect::Off),
                    ].map(|(label, effect)| {
                        (label, cfg.tray_notification_effect == effect, SettingAct::TrayNotificationEffect(effect))
                    }),
                );
            }
            SettingsTab::Notifications => {
                Self::draw_banner_position_grid(
                    hits, clip, engine, dc, fc, hovered, pressed, x, y, w, s, cfg,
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
                    s.sec_notif_banner_screen,
                    &[
                        (s.scr_primary, cfg.notif_banner_screen == NotifBannerScreen::Primary, SettingAct::NotifBannerScreen(NotifBannerScreen::Primary)),
                        (s.scr_cursor, cfg.notif_banner_screen == NotifBannerScreen::Cursor, SettingAct::NotifBannerScreen(NotifBannerScreen::Cursor)),
                        (s.scr_follow_taskbar, cfg.notif_banner_screen == NotifBannerScreen::FollowTaskbar, SettingAct::NotifBannerScreen(NotifBannerScreen::FollowTaskbar)),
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
                    s.sec_notif_banner_material,
                    ComboId::NotifBannerMaterial,
                    &[
                        (s.mat_follow_flyout, cfg.notif_banner_material == NotifBannerMaterial::FollowFlyout, SettingAct::NotifBannerMaterial(NotifBannerMaterial::FollowFlyout)),
                        (s.mat_follow_taskbar, cfg.notif_banner_material == NotifBannerMaterial::FollowTaskbar, SettingAct::NotifBannerMaterial(NotifBannerMaterial::FollowTaskbar)),
                        (s.mat_liquid, cfg.notif_banner_material == NotifBannerMaterial::LiquidGlass, SettingAct::NotifBannerMaterial(NotifBannerMaterial::LiquidGlass)),
                        (s.mat_acrylic, cfg.notif_banner_material == NotifBannerMaterial::Acrylic, SettingAct::NotifBannerMaterial(NotifBannerMaterial::Acrylic)),
                        (s.mat_smoked_crystal, cfg.notif_banner_material == NotifBannerMaterial::SmokedCrystal, SettingAct::NotifBannerMaterial(NotifBannerMaterial::SmokedCrystal)),
                        (s.mat_solid, cfg.notif_banner_material == NotifBannerMaterial::Solid, SettingAct::NotifBannerMaterial(NotifBannerMaterial::Solid)),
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
                    s.sec_notif_banner_color,
                    &[
                        (s.color_follow_system, cfg.notif_banner_color_mode == NotifBannerColorMode::FollowSystem, SettingAct::NotifBannerColorMode(NotifBannerColorMode::FollowSystem)),
                        (s.color_dynamic_icon, cfg.notif_banner_color_mode == NotifBannerColorMode::DynamicIcon, SettingAct::NotifBannerColorMode(NotifBannerColorMode::DynamicIcon)),
                        (s.color_custom, cfg.notif_banner_color_mode == NotifBannerColorMode::Custom, SettingAct::NotifBannerColorMode(NotifBannerColorMode::Custom)),
                    ],
                );
                if cfg.notif_banner_color_mode == NotifBannerColorMode::Custom {
                    let sw_h = 98.0;
                    Self::draw_fluent_card(dc, x, *y, w, sw_h, fc);
                    let rows: [(&str, [u8; 3], &[[u8; 3]], fn([u8; 3]) -> SettingAct); 3] = [
                        (
                            if lang == Lang::ZhCn { "背景底色" } else { "Background" },
                            cfg.notif_banner_custom_bg_rgb,
                            &[[18, 20, 28], [28, 32, 42], [16, 36, 46], [38, 22, 34], [244, 246, 250], [234, 238, 245]],
                            SettingAct::NotifBannerCustomBgRgb,
                        ),
                        (
                            if lang == Lang::ZhCn { "强调光晕" } else { "Accent Glow" },
                            cfg.notif_banner_custom_accent_rgb,
                            &[[0, 120, 212], [16, 185, 129], [245, 158, 11], [239, 68, 68], [217, 70, 239], [56, 189, 248]],
                            SettingAct::NotifBannerCustomAccentRgb,
                        ),
                        (
                            if lang == Lang::ZhCn { "文字前景" } else { "Text Ink" },
                            cfg.notif_banner_custom_text_rgb,
                            &[[245, 247, 252], [222, 234, 246], [250, 240, 220], [24, 26, 32], [44, 52, 66]],
                            SettingAct::NotifBannerCustomTextRgb,
                        ),
                    ];
                    for (ri, (row_lbl, cur_rgb, palette, mk_act)) in rows.iter().enumerate() {
                        let ry = *y + 10.0 + ri as f32 * 28.0;
                        draw_text(dc, row_lbl, &engine.fonts.caption_bold_left, x + 10.0, ry + 2.0, 66.0, 18.0, fc.ink_secondary);
                        for (si, rgb) in palette.iter().enumerate() {
                            let sx = x + 80.0 + si as f32 * 26.0;
                            let sy = ry;
                            if sx + 20.0 > x + w - 8.0 {
                                break;
                            }
                            let r = HitRect::new(sx, sy, 20.0, 20.0);
                            let selected = *cur_rgb == *rgb;
                            let hov = hovered == Some(hits.len());
                            let cx = sx + 10.0;
                            let cy = sy + 10.0;
                            fill_circle(dc, cx, cy, 9.5, Rgba::new(rgb[0], rgb[1], rgb[2], 1.0));
                            stroke_circle(
                                dc,
                                cx,
                                cy,
                                9.25,
                                1.0,
                                if hov && !selected { fc.ink_primary } else { Rgba::new(15, 23, 42, if fc.dark { 0.35 } else { 0.16 }) },
                            );
                            if selected {
                                stroke_circle(dc, cx, cy, 12.0, 1.8, fc.accent);
                            }
                            let sem_name = format!("{row_lbl} #{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                            Self::push_named_hit(hits, clip, r, mk_act(*rgb), &sem_name, Role::Toggle(selected));
                        }
                    }
                    *y += sw_h + 10.0;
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
                    s.sec_notif_banner_motion,
                    ComboId::NotifBannerMotion,
                    &[
                        (s.mot_follow_taskbar, cfg.notif_banner_motion == NotifBannerMotion::FollowTaskbar, SettingAct::NotifBannerMotion(NotifBannerMotion::FollowTaskbar)),
                        (s.mot_jelly, cfg.notif_banner_motion == NotifBannerMotion::Jelly, SettingAct::NotifBannerMotion(NotifBannerMotion::Jelly)),
                        (s.mot_smooth, cfg.notif_banner_motion == NotifBannerMotion::Smooth, SettingAct::NotifBannerMotion(NotifBannerMotion::Smooth)),
                        (s.mot_snappy, cfg.notif_banner_motion == NotifBannerMotion::Snappy, SettingAct::NotifBannerMotion(NotifBannerMotion::Snappy)),
                        (s.mot_reduced, cfg.notif_banner_motion == NotifBannerMotion::Reduced, SettingAct::NotifBannerMotion(NotifBannerMotion::Reduced)),
                    ],
                );
                Self::draw_insp_toggle(
                    hits, clip, engine, dc, pal, fc, hovered, pressed, x, y, w,
                    s.sec_notif_banner_squircle,
                    cfg.notif_banner_squircle,
                    SettingAct::ToggleNotifBannerSquircle,
                );

                // Collapsible Accordion 1: Dimensions, Corners & Timing
                let geo_open = expanded_accordions.contains(&AccordionId::NotifGeometry);
                let geo_p = Self::draw_insp_accordion_header(
                    hits, clip, engine, dc, fc, hovered, pressed, x, y, w,
                    AccordionId::NotifGeometry, geo_open, s.acc_notif_geometry, Some("8"),
                );
                if geo_open && geo_p >= 0.0 {
                    Self::draw_insp_slider(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, dragging_slider, x, y, w,
                        s.sec_notif_banner_width,
                        &format!("{} px", cfg.notif_banner_width),
                        ((cfg.notif_banner_width as f32 - 280.0) / 240.0).clamp(0.0, 1.0),
                        cfg.notif_banner_width != def_cfg.notif_banner_width,
                        SettingAct::NotifBannerWidth,
                        SettingAct::ResetNotifBannerWidth,
                    );
                    Self::draw_insp_slider(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, dragging_slider, x, y, w,
                        s.sec_notif_banner_radius,
                        &format!("{:.0} px", cfg.notif_banner_radius),
                        ((cfg.notif_banner_radius - 4.0) / 28.0).clamp(0.0, 1.0),
                        (cfg.notif_banner_radius - def_cfg.notif_banner_radius).abs() > 0.1,
                        SettingAct::NotifBannerRadius,
                        SettingAct::ResetNotifBannerRadius,
                    );
                    Self::draw_insp_slider(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, dragging_slider, x, y, w,
                        s.sec_notif_banner_opacity,
                        &format!("{}%", (cfg.notif_banner_opacity * 100.0).round() as i32),
                        ((cfg.notif_banner_opacity - 0.35) / 0.65).clamp(0.0, 1.0),
                        (cfg.notif_banner_opacity - def_cfg.notif_banner_opacity).abs() > 0.01,
                        SettingAct::NotifBannerOpacity,
                        SettingAct::ResetNotifBannerOpacity,
                    );
                    Self::draw_insp_slider(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, dragging_slider, x, y, w,
                        s.sec_notif_banner_duration,
                        &format!("{:.1} s", cfg.notif_banner_duration_ms as f32 / 1000.0),
                        ((cfg.notif_banner_duration_ms as f32 - 2000.0) / 13000.0).clamp(0.0, 1.0),
                        cfg.notif_banner_duration_ms != def_cfg.notif_banner_duration_ms,
                        SettingAct::NotifBannerDuration,
                        SettingAct::ResetNotifBannerDuration,
                    );
                    Self::draw_insp_slider(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, dragging_slider, x, y, w,
                        s.sec_notif_banner_otp_duration,
                        &format!("{:.1} s", cfg.notif_banner_otp_duration_ms as f32 / 1000.0),
                        ((cfg.notif_banner_otp_duration_ms as f32 - 3000.0) / 17000.0).clamp(0.0, 1.0),
                        cfg.notif_banner_otp_duration_ms != def_cfg.notif_banner_otp_duration_ms,
                        SettingAct::NotifBannerOtpDuration,
                        SettingAct::ResetNotifBannerOtpDuration,
                    );
                    Self::draw_insp_slider(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, dragging_slider, x, y, w,
                        s.sec_notif_banner_max_visible,
                        &format!("{}", cfg.notif_banner_max_visible),
                        ((cfg.notif_banner_max_visible as f32 - 1.0) / 4.0).clamp(0.0, 1.0),
                        cfg.notif_banner_max_visible != def_cfg.notif_banner_max_visible,
                        SettingAct::NotifBannerMaxVisible,
                        SettingAct::ResetNotifBannerMaxVisible,
                    );
                    Self::draw_insp_slider(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, dragging_slider, x, y, w,
                        s.sec_notif_banner_margin_x,
                        &format!("{} px", cfg.notif_banner_margin_x),
                        (cfg.notif_banner_margin_x as f32 / 160.0).clamp(0.0, 1.0),
                        cfg.notif_banner_margin_x != def_cfg.notif_banner_margin_x,
                        SettingAct::NotifBannerMarginX,
                        SettingAct::ResetNotifBannerMarginX,
                    );
                    Self::draw_insp_slider(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, dragging_slider, x, y, w,
                        s.sec_notif_banner_margin_y,
                        &format!("{} px", cfg.notif_banner_margin_y),
                        (cfg.notif_banner_margin_y as f32 / 160.0).clamp(0.0, 1.0),
                        cfg.notif_banner_margin_y != def_cfg.notif_banner_margin_y,
                        SettingAct::NotifBannerMarginY,
                        SettingAct::ResetNotifBannerMarginY,
                    );
                }

                // Collapsible Accordion 2: Banner Content Features
                let beh_open = expanded_accordions.contains(&AccordionId::NotifBehavior);
                let beh_p = Self::draw_insp_accordion_header(
                    hits, clip, engine, dc, fc, hovered, pressed, x, y, w,
                    AccordionId::NotifBehavior, beh_open, s.acc_notif_behavior, Some("3"),
                );
                if beh_open && beh_p >= 0.0 {
                    Self::draw_insp_toggle(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, x, y, w,
                        s.sec_notif_banner_otp,
                        cfg.notif_banner_otp_detect,
                        SettingAct::ToggleNotifBannerOtpDetect,
                    );
                    Self::draw_insp_toggle(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, x, y, w,
                        s.sec_notif_banner_actions,
                        cfg.notif_banner_show_actions,
                        SettingAct::ToggleNotifBannerShowActions,
                    );
                    Self::draw_insp_toggle(
                        hits, clip, engine, dc, pal, fc, hovered, pressed, x, y, w,
                        s.sec_notif_banner_images,
                        cfg.notif_banner_show_images,
                        SettingAct::ToggleNotifBannerShowImages,
                    );
                }
            }
            _ => {}
        }
    }
}
