use super::*;

impl QuickSettingsFlyout {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_main_page(
        env: &QsRenderEnv<'_>,
        qst: &mut QsPageMut<'_>,
        _y: f32,
        media_visible: bool,
        media_height: i32,
        media_advance: i32,
        visible_displays: &[&crate::services::MonitorBrightnessInfo],
        unpinned: &[QuickTileKind],
    ) {
        let QsRenderEnv { dc, engine, cfg, sys, pal, s, lang, dark, wf, hf, anim_phase, slide_dx } = *env;
                let fy = hf - 42.0;
                let main_clip_top = 8.0f32;
                let main_view_h = (fy - main_clip_top).max(1.0);
                *qst.main_view_h = main_view_h;
                let tiles_adv = ((cfg.quick_tiles.len() + 2) / 3).max(1) as f32 * TILE_ROW_HEIGHT as f32 + 2.0;
                let tail_adv = if qst.edit_mode {
                    let add_adv = if qst.add_picker_open {
                        if unpinned.is_empty() {
                            30.0
                        } else {
                            ((unpinned.len() + 2) / 3).max(1) as f32 * 40.0 + 4.0
                        }
                    } else {
                        0.0
                    };
                    40.0 + add_adv
                } else {
                    let disp_adv = if visible_displays.is_empty() {
                        42.0
                    } else {
                        visible_displays
                            .iter()
                            .map(|d| if d.supported { 54.0 } else { 30.0 })
                            .sum::<f32>()
                    };
                    disp_adv + 42.0
                };
                let exact_content_h = ((16.0 - main_clip_top) + media_advance as f32 + tiles_adv + tail_adv).max(0.0);
                *qst.main_content_h = exact_content_h;
                *qst.main_scroll_y = (*qst
                    .main_scroll_y)
                    .clamp(0.0, (exact_content_h - main_view_h).max(0.0));
                let mut y = 16.0 - (*qst.main_scroll_y);
                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 0.0,
                            top: main_clip_top,
                            right: wf,
                            bottom: fy,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                if media_visible {
                    let card = HitRect::new(16.0 + slide_dx, y, wf - 32.0, media_height as f32);
                    Self::draw_media_card(
                        dc,
                        engine,
                        cfg,
                        &pal,
                        dark,
                        &sys.media,
                        qst.media_artwork_bitmap.as_ref().and_then(|(_, bitmap)| bitmap.as_ref()),
                        card,
                        (main_clip_top, fy),
                        &qst.active_slider,
                        qst.drag_settle_until,
                        &mut qst.ui,
                    );
                    y += media_advance as f32;
                }

                // Native Windows 11 3-column Quick Tiles Grid
                let col_gap = 10.0f32;
                let tile_w = (wf - 32.0 - col_gap * 2.0) / 3.0;
                let pill_h = 46.0f32;
                let row_h = TILE_ROW_HEIGHT as f32;
                let grid_x = 16.0 + slide_dx;
                let tile_count = cfg.quick_tiles.len();
                if qst.edit_mode {
                    *qst.tile_grid_meta =
                        Some((grid_x, y, tile_w, col_gap, row_h, pill_h, tile_count));
                    let active_drag = qst
                        .tile_drag
                        .filter(|d| d.from_idx < tile_count && d.count == tile_count);

                    let mut draw_edit_tile = |idx: usize,
                                              kind: QuickTileKind,
                                              tx: f32,
                                              ty: f32,
                                              is_dragged: bool,
                                              suppress_hits: bool| {
                        let pill_r = HitRect::new(tx, ty, tile_w, pill_h);
                        let (icon_g, label, active, _, _) =
                            Self::tile_meta(kind, s, cfg, sys);
                        let fg = if active {
                            pal.accent_text
                        } else {
                            pal.text_primary
                        };
                        let id_drag = QsControlId::TileDrag(idx);
                        let st_drag = if suppress_hits {
                            ControlVisualState::Rest
                        } else {
                            qst.ui.ctrl_state(&id_drag)
                        };
                        let base_bg = if is_dragged {
                            if active { pal.accent } else { pal.card_hover }
                        } else if active {
                            pal.accent
                        } else {
                            pal.card_bg
                        };
                        fill_round_rect(dc, pill_r.x, pill_r.y, pill_r.w, pill_r.h, 8.0, base_bg);
                        stroke_round_rect(
                            dc,
                            pill_r.x + 0.5,
                            pill_r.y + 0.5,
                            pill_r.w - 1.0,
                            pill_r.h - 1.0,
                            7.5,
                            if is_dragged { 1.5 } else { 1.0 },
                            if is_dragged { pal.accent } else { pal.border },
                        );

                        if tile_count > 1 {
                            let grip_col = if is_dragged {
                                if active {
                                    pal.accent_text
                                } else {
                                    pal.accent
                                }
                            } else if st_drag != ControlVisualState::Rest {
                                fg
                            } else {
                                fg.with_alpha(0.65)
                            };
                            draw_drag_grip(
                                dc.dc,
                                pill_r.x + 11.0,
                                pill_r.y + pill_r.h * 0.5,
                                grip_col,
                            );
                        }

                        draw_text(
                            dc,
                            icon_g,
                            &engine.fonts.icon_md,
                            pill_r.x + if tile_count > 1 { 6.0 } else { 0.0 },
                            pill_r.y,
                            pill_r.w - if tile_count > 1 { 12.0 } else { 0.0 },
                            pill_r.h,
                            fg,
                        );

                        if !suppress_hits && tile_count > 1 {
                            Self::push_clipped_hit(
                                &mut qst.ui.hits,
                                main_clip_top,
                                fy,
                                id_drag,
                                pill_r,
                                None,
                                false,
                            );
                        }

                        let id_rm = QsControlId::TileRemove(kind);
                        let st_rm = if suppress_hits {
                            ControlVisualState::Rest
                        } else {
                            qst.ui.ctrl_state(&id_rm)
                        };
                        let r_rm = HitRect::new(pill_r.x + pill_r.w - 22.0, pill_r.y + 3.0, 19.0, 19.0);
                        let (rm_bg, rm_fg) = match st_rm {
                            ControlVisualState::Pressed => (pal.danger, Rgba::new(255, 255, 255, 1.0)),
                            ControlVisualState::Hover => {
                                (pal.danger.with_alpha(0.85), Rgba::new(255, 255, 255, 1.0))
                            }
                            _ if active => (pal.accent_text.with_alpha(0.14), pal.accent_text),
                            _ => (pal.card_active, pal.text_primary),
                        };
                        fill_round_rect(dc, r_rm.x, r_rm.y, r_rm.w, r_rm.h, 4.0, rm_bg);
                        draw_text(
                            dc,
                            "\u{E711}",
                            &engine.fonts.icon_xs,
                            r_rm.x,
                            r_rm.y,
                            r_rm.w,
                            r_rm.h,
                            rm_fg,
                        );
                        if !suppress_hits {
                            Self::push_clipped_hit(
                                &mut qst.ui.hits,
                                main_clip_top,
                                fy,
                                id_rm,
                                r_rm,
                                Some(QsAction::RemoveTile(kind)),
                                false,
                            );
                        }

                        crate::render::draw_text_clipped(
                            dc.dc,
                            &label,
                            &engine.fonts.caption_center_wrap,
                            tx - 2.0,
                            ty + pill_h + 3.0,
                            tile_w + 4.0,
                            28.0,
                            pal.text_primary,
                        );
                    };

                    if let Some(drag) = active_drag {
                        let t_row = (drag.target_idx / 3) as f32;
                        let t_col = (drag.target_idx % 3) as f32;
                        let sx = grid_x + t_col * (tile_w + col_gap);
                        let sy = y + t_row * row_h;
                        fill_round_rect(
                            dc,
                            sx,
                            sy,
                            tile_w,
                            pill_h,
                            6.0,
                            pal.accent.with_alpha(0.10),
                        );
                        stroke_round_rect(
                            dc,
                            sx + 0.75,
                            sy + 0.75,
                            tile_w - 1.5,
                            pill_h - 1.5,
                            6.0,
                            1.5,
                            pal.accent.with_alpha(0.60),
                        );
                        for (i, &kind) in cfg.quick_tiles.iter().enumerate() {
                            if i == drag.from_idx {
                                continue;
                            }
                            let vi = qs_reorder_visual_slot(i, drag.from_idx, drag.target_idx);
                            let tx = grid_x + (vi % 3) as f32 * (tile_w + col_gap);
                            let ty = y + (vi / 3) as f32 * row_h;
                            draw_edit_tile(i, kind, tx, ty, false, true);
                        }
                        let kind = cfg.quick_tiles[drag.from_idx];
                        let dx = (drag.cursor_x - drag.grab_dx)
                            .clamp(8.0, wf - tile_w - 8.0);
                        let max_row = (tile_count.saturating_sub(1) / 3) as f32;
                        let dy = (drag.cursor_y - drag.grab_dy)
                            .clamp(y - 10.0, y + max_row * row_h + 10.0);
                        draw_edit_tile(drag.from_idx, kind, dx, dy, true, true);
                    } else {
                        for (i, &kind) in cfg.quick_tiles.iter().enumerate() {
                            let tx = grid_x + (i % 3) as f32 * (tile_w + col_gap);
                            let ty = y + (i / 3) as f32 * row_h;
                            draw_edit_tile(i, kind, tx, ty, false, false);
                        }
                    }
                } else {
                for (i, &kind) in cfg.quick_tiles.iter().enumerate() {
                    let row = (i / 3) as f32;
                    let col = (i % 3) as f32;
                    let tx = grid_x + col * (tile_w + col_gap);
                    let ty = y + row * row_h;
                    let pill_r = HitRect::new(tx, ty, tile_w, pill_h);

                    let (icon_g, label, active, sub_page, main_act) =
                        Self::tile_meta(kind, s, cfg, sys);
                    let id_main = QsControlId::TileMain(kind);
                    let id_chev = QsControlId::TileChevron(kind);
                    let st_main = qst.ui.ctrl_state(&id_main);
                    let st_chev = if sub_page.is_some() {
                        qst.ui.ctrl_state(&id_chev)
                    } else {
                        ControlVisualState::Rest
                    };
                    let any_interactive =
                        st_main != ControlVisualState::Rest || st_chev != ControlVisualState::Rest;
                    let fg = if active {
                        pal.accent_text
                    } else {
                        pal.text_primary
                    };
                    let trailing_w = 32.0;
                    let main_w = pill_r.w - trailing_w;
                    let trailing_r = HitRect::new(pill_r.x + main_w, pill_r.y, trailing_w, pill_r.h);
                    let trailing_icon = if sub_page.is_some() || matches!(main_act, QsAction::OpenPage(_)) {
                        Some(("\u{E76C}", &engine.fonts.icon_sm, fg))
                    } else if matches!(main_act, QsAction::OpenNightLight) {
                        Some((
                            "\u{E8A7}",
                            &engine.fonts.icon_xs,
                            fg.with_alpha((fg.a * 0.78).clamp(0.35, 0.9)),
                        ))
                    } else {
                        None
                    };

                    // Base tile shell
                    let base_bg = if active { pal.accent } else { pal.card_bg };
                    fill_round_rect(dc, pill_r.x, pill_r.y, pill_r.w, pill_r.h, 8.0, base_bg);

                    if let Some(sp) = sub_page {
                        let main_r = HitRect::new(pill_r.x, pill_r.y, main_w, pill_r.h);

                        Self::paint_tile_half_overlay(dc, pill_r, main_r, 8.0, active, dark, &pal, st_main);
                        Self::paint_tile_half_overlay(dc, pill_r, trailing_r, 8.0, active, dark, &pal, st_chev);

                        let border_col = if active {
                            if any_interactive {
                                pal.accent_text.with_alpha(if pal.accent_text.r < 0.5 { 0.24 } else { 0.30 })
                            } else {
                                pal.accent_text.with_alpha(0.10)
                            }
                        } else if any_interactive {
                            pal.border.with_alpha((pal.border.a * 1.8).clamp(0.18, 0.45))
                        } else {
                            pal.border
                        };
                        stroke_round_rect(
                            dc,
                            pill_r.x + 0.5,
                            pill_r.y + 0.5,
                            pill_r.w - 1.0,
                            pill_r.h - 1.0,
                            7.5,
                            1.0,
                            border_col,
                        );

                        let div_col = if active {
                            pal.accent_text.with_alpha(0.22)
                        } else {
                            pal.border
                        };
                        fill_round_rect(
                            dc,
                            pill_r.x + main_w - 0.5,
                            pill_r.y + 10.0,
                            1.0,
                            pill_r.h - 20.0,
                            0.5,
                            div_col,
                        );

                        let is_toggling = (kind == QuickTileKind::Wifi && sys.wifi_toggling)
                            || (kind == QuickTileKind::Bluetooth && sys.bt_toggling);
                        if is_toggling {
                            draw_spinner_ring(
                                engine,
                                dc,
                                main_r.x + main_r.w * 0.5,
                                main_r.y + main_r.h * 0.5,
                                8.0,
                                2.0,
                                anim_phase,
                                fg,
                            );
                        } else {
                            draw_text(
                                dc,
                                icon_g,
                                &engine.fonts.icon_md,
                                main_r.x,
                                main_r.y,
                                main_r.w,
                                main_r.h,
                                fg,
                            );
                        }
                        Self::push_clipped_hit(
                            &mut qst.ui.hits,
                            main_clip_top,
                            fy,
                            id_main,
                            main_r,
                            Some(main_act),
                            false,
                        );
                        Self::push_clipped_hit(
                            &mut qst.ui.hits,
                            main_clip_top,
                            fy,
                            id_chev,
                            trailing_r,
                            Some(QsAction::OpenPage(sp)),
                            false,
                        );
                    } else {
                        Self::paint_tile_half_overlay(dc, pill_r, pill_r, 8.0, active, dark, &pal, st_main);
                        let border_col = if active {
                            if st_main != ControlVisualState::Rest {
                                pal.accent_text.with_alpha(if pal.accent_text.r < 0.5 { 0.24 } else { 0.30 })
                            } else {
                                pal.accent_text.with_alpha(0.10)
                            }
                        } else if st_main != ControlVisualState::Rest {
                            pal.border.with_alpha((pal.border.a * 1.8).clamp(0.18, 0.45))
                        } else {
                            pal.border
                        };
                        stroke_round_rect(
                            dc,
                            pill_r.x + 0.5,
                            pill_r.y + 0.5,
                            pill_r.w - 1.0,
                            pill_r.h - 1.0,
                            7.5,
                            1.0,
                            border_col,
                        );
                        draw_text(
                            dc,
                            icon_g,
                            &engine.fonts.icon_md,
                            pill_r.x,
                            pill_r.y,
                            pill_r.w,
                            pill_r.h,
                            fg,
                        );
                        Self::push_clipped_hit(
                            &mut qst.ui.hits,
                            main_clip_top,
                            fy,
                            id_main,
                            pill_r,
                            Some(main_act),
                            false,
                        );
                    }
                    if let Some((glyph, font, color)) = trailing_icon {
                        if glyph == "\u{E76C}" {
                            let nudge_x = match st_chev {
                                ControlVisualState::Hover => 1.5,
                                ControlVisualState::Pressed => -0.5,
                                _ => 0.0,
                            };
                            dc.draw_animated_chevron(
                                trailing_r.x + trailing_r.w * 0.5 + nudge_x,
                                trailing_r.y + trailing_r.h * 0.5,
                                8.5,
                                1.3,
                                -90.0,
                                color,
                            );
                        } else {
                            draw_text(
                                dc,
                                glyph,
                                font,
                                trailing_r.x,
                                trailing_r.y,
                                trailing_r.w,
                                trailing_r.h,
                                color,
                            );
                        }
                    }

                    crate::render::draw_text_clipped(
                        dc.dc,
                        &label,
                        &engine.fonts.caption_center_wrap,
                        tx - 2.0,
                        ty + pill_h + 3.0,
                        tile_w + 4.0,
                        28.0,
                        pal.text_primary,
                    );
                }
                }

                let rows = ((cfg.quick_tiles.len() + 2) / 3).max(1) as f32;
                y += rows * row_h + 2.0;

                if qst.edit_mode {
                    let id_add = QsControlId::AddTileBtn;
                    let st_add = qst.ui.ctrl_state(&id_add);
                    let r_add = HitRect::new((wf - 108.0) * 0.5, y, 108.0, 32.0);
                    let add_bg = if qst.add_picker_open || st_add == ControlVisualState::Pressed {
                        pal.card_active
                    } else {
                        crate::flyouts::ui::card_fill(&pal, dark, st_add == ControlVisualState::Hover, false)
                    };
                    fill_round_rect(dc, r_add.x, r_add.y, r_add.w, r_add.h, crate::flyouts::ui::RADIUS_CONTROL, add_bg);
                    stroke_round_rect(
                        dc,
                        r_add.x + 0.5,
                        r_add.y + 0.5,
                        r_add.w - 1.0,
                        r_add.h - 1.0,
                        crate::flyouts::ui::RADIUS_CONTROL,
                        1.0,
                        crate::flyouts::ui::card_border(&pal, dark, st_add == ControlVisualState::Hover),
                    );
                    draw_text(
                        dc,
                        s.qs_add_tile,
                        &engine.fonts.caption_bold,
                        r_add.x,
                        r_add.y,
                        r_add.w,
                        r_add.h,
                        pal.accent,
                    );
                    Self::push_clipped_hit(
                        &mut qst.ui.hits,
                        main_clip_top,
                        fy,
                        id_add,
                        r_add,
                        Some(QsAction::ToggleAddPicker),
                        false,
                    );
                    y += 40.0;

                    if qst.add_picker_open {
                        if unpinned.is_empty() {
                            draw_text(
                                dc,
                                s.qs_no_more_tiles,
                                &engine.fonts.caption,
                                16.0,
                                y + 6.0,
                                wf - 32.0,
                                22.0,
                                pal.text_secondary,
                            );
                        } else {
                            let cw = (wf - 32.0 - 16.0) / 3.0;
                            for (ui, &kind) in unpinned.iter().enumerate() {
                                let rx = 16.0 + (ui % 3) as f32 * (cw + 8.0);
                                let ry = y + (ui / 3) as f32 * 40.0;
                                let r = HitRect::new(rx, ry, cw, 34.0);
                                let id_cat = QsControlId::AddCatalogTile(kind);
                                let st_cat = qst.ui.ctrl_state(&id_cat);
                                let (ic_g, lbl, _, _, _) = Self::tile_meta(kind, s, cfg, sys);
                                Self::draw_btn(dc, r, 4.0, &pal, st_cat);
                                draw_text(
                                    dc,
                                    ic_g,
                                    &engine.fonts.icon_sm,
                                    r.x + 6.0,
                                    r.y,
                                    20.0,
                                    r.h,
                                    pal.accent,
                                );
                                draw_text(
                                    dc,
                                    &lbl,
                                    &engine.fonts.caption,
                                    r.x + 26.0,
                                    r.y,
                                    r.w - 30.0,
                                    r.h,
                                    pal.text_primary,
                                );
                                Self::push_clipped_hit(
                                    &mut qst.ui.hits,
                                    main_clip_top,
                                    fy,
                                    id_cat,
                                    r,
                                    Some(QsAction::AddTile(kind)),
                                    false,
                                );
                            }
                        }
                    }
                } else {
                    // Brightness Slider(s)
                    if visible_displays.is_empty() {
                        let b_y = y;
                        draw_text(
                            dc,
                            "\u{E706}",
                            &engine.fonts.icon_md,
                            16.0 + slide_dx,
                            b_y,
                            28.0,
                            32.0,
                            pal.text_secondary,
                        );
                        let r_sl = HitRect::new(50.0 + slide_dx, b_y + 2.0, wf - 102.0, 28.0);
                        draw_fluent_slider(
                            dc,
                            r_sl.x,
                            r_sl.y,
                            r_sl.w,
                            r_sl.h,
                            0.0,
                            &pal,
                            ControlVisualState::Disabled,
                        );
                        draw_text(
                            dc,
                            "--",
                            &engine.fonts.value_right,
                            wf - 50.0,
                            b_y + 6.0,
                            32.0,
                            20.0,
                            pal.text_secondary,
                        );
                        y += 42.0;
                    } else {
                        for disp in visible_displays {
                            let role = if disp.is_primary {
                                s.primary_badge
                            } else {
                                s.secondary_badge
                            };
                            if disp.supported {
                                let b_act = QsAction::SetBrightness(disp.id.clone());
                                let id_b = QsControlId::BrightnessSlider(disp.id.clone());
                                let st_b = qst.ui.ctrl_state(&id_b);
                                let b_frac = Self::resolve_slider_frac(
                                    &qst.active_slider,
                                    &qst.ui.dragging_slider_id,
                                    qst.drag_settle_until,
                                    &b_act,
                                    disp.current as f32 / 100.0,
                                );
                                let b_pct = (b_frac * 100.0).round() as u32;
                                let name_line = format!("{} · {}", disp.label, role);
                                draw_text(
                                    dc,
                                    &name_line,
                                    &engine.fonts.caption,
                                    48.0 + slide_dx,
                                    y,
                                    wf - 110.0,
                                    16.0,
                                    pal.text_secondary,
                                );
                                let val_col = if matches!(
                                    st_b,
                                    ControlVisualState::Dragging | ControlVisualState::Pressed
                                ) {
                                    pal.accent
                                } else {
                                    pal.text_primary
                                };
                                draw_text(
                                    dc,
                                    &format!("{}%", b_pct),
                                    &engine.fonts.value_right,
                                    wf - 60.0 + slide_dx,
                                    y,
                                    42.0,
                                    16.0,
                                    val_col,
                                );
                                draw_text(
                                    dc,
                                    "\u{E706}",
                                    &engine.fonts.icon_md,
                                    16.0 + slide_dx,
                                    y + 16.0,
                                    28.0,
                                    28.0,
                                    pal.text_primary,
                                );
                                let r_bslider =
                                    HitRect::new(48.0 + slide_dx, y + 16.0, wf - 66.0, 28.0);
                                draw_fluent_slider(
                                    dc,
                                    r_bslider.x,
                                    r_bslider.y,
                                    r_bslider.w,
                                    r_bslider.h,
                                    b_frac,
                                    &pal,
                                    st_b,
                                );
                                Self::push_clipped_hit(
                                    &mut qst.ui.hits,
                                    main_clip_top,
                                    fy,
                                    id_b,
                                    r_bslider,
                                    Some(b_act),
                                    true,
                                );
                                y += 54.0;
                            } else {
                                let txt = format!("{} · {} · {}", disp.label, role, s.ddc_unsupported);
                                draw_text(
                                    dc,
                                    "\u{E7F4}",
                                    &engine.fonts.icon_sm,
                                    16.0 + slide_dx,
                                    y + 3.0,
                                    24.0,
                                    22.0,
                                    pal.text_secondary,
                                );
                                draw_text(
                                    dc,
                                    &txt,
                                    &engine.fonts.caption,
                                    44.0 + slide_dx,
                                    y + 4.0,
                                    wf - 62.0,
                                    20.0,
                                    pal.text_secondary,
                                );
                                y += 30.0;
                            }
                        }
                    }

                    // Volume Slider Row
                    let vy = y + 2.0;
                    let id_mute = QsControlId::MasterMute;
                    let st_mute = qst.ui.ctrl_state(&id_mute);
                    let r_mute = HitRect::new(14.0 + slide_dx, vy, 32.0, 34.0);
                    Self::draw_subtle_btn(dc, r_mute, 4.0, &pal, st_mute);
                    let vol_g = crate::render::volume_level_glyph(sys.master_volume, sys.master_muted);
                    draw_text(
                        dc,
                        vol_g,
                        &engine.fonts.icon_md,
                        r_mute.x,
                        r_mute.y,
                        r_mute.w,
                        r_mute.h,
                        pal.text_primary,
                    );
                    Self::push_clipped_hit(
                        &mut qst.ui.hits,
                        main_clip_top,
                        fy,
                        id_mute,
                        r_mute,
                        Some(QsAction::ToggleMute),
                        false,
                    );

                    let id_vol = QsControlId::MasterVolSlider;
                    let st_vol = qst.ui.ctrl_state(&id_vol);
                    let r_vol_slider = HitRect::new(48.0 + slide_dx, vy + 2.0, wf - 134.0, 30.0);
                    let raw_vol_frac = if sys.master_muted {
                        0.0
                    } else {
                        sys.master_volume
                    };
                    let vol_frac = Self::resolve_slider_frac(
                        &qst.active_slider,
                        &qst.ui.dragging_slider_id,
                        qst.drag_settle_until,
                        &QsAction::SetMasterVol,
                        raw_vol_frac,
                    );
                    draw_fluent_slider(
                        dc,
                        r_vol_slider.x,
                        r_vol_slider.y,
                        r_vol_slider.w,
                        r_vol_slider.h,
                        vol_frac,
                        &pal,
                        st_vol,
                    );
                    Self::push_clipped_hit(
                        &mut qst.ui.hits,
                        main_clip_top,
                        fy,
                        id_vol,
                        r_vol_slider,
                        Some(QsAction::SetMasterVol),
                        true,
                    );

                    let pct_str = format!("{}%", (vol_frac * 100.0).round() as i32);
                    let vol_pct_col = if matches!(
                        st_vol,
                        ControlVisualState::Dragging | ControlVisualState::Pressed
                    ) {
                        pal.accent
                    } else {
                        pal.text_secondary
                    };
                    draw_text(
                        dc,
                        &pct_str,
                        &engine.fonts.value_right,
                        wf - 84.0 + slide_dx,
                        vy + 7.0,
                        38.0,
                        20.0,
                        vol_pct_col,
                    );

                    let id_audio_sub = QsControlId::AudioSubChevron;
                    let st_audio_sub = qst.ui.ctrl_state(&id_audio_sub);
                    let r_audio_sub = HitRect::new(wf - 44.0 + slide_dx, vy, 30.0, 34.0);
                    Self::draw_subtle_btn(dc, r_audio_sub, 4.0, &pal, st_audio_sub);
                    let audio_nudge_x = match st_audio_sub {
                        ControlVisualState::Hover => 1.5,
                        ControlVisualState::Pressed => -0.5,
                        _ => 0.0,
                    };
                    dc.draw_animated_chevron(
                        r_audio_sub.x + r_audio_sub.w * 0.5 + audio_nudge_x,
                        r_audio_sub.y + r_audio_sub.h * 0.5,
                        8.5,
                        1.3,
                        -90.0,
                        pal.text_secondary,
                    );
                    Self::push_clipped_hit(
                        &mut qst.ui.hits,
                        main_clip_top,
                        fy,
                        id_audio_sub,
                        r_audio_sub,
                        Some(QsAction::OpenPage(QsPage::Audio)),
                        false,
                    );
                }

                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(
                    dc,
                    wf,
                    main_clip_top,
                    main_view_h,
                    *qst.main_scroll_y,
                    *qst.main_content_h,
                    &pal,
                );

                // Footer Strip
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let lowest_periph = sys
                    .peripherals
                    .iter()
                    .min_by_key(|p| (p.charging, p.battery_percent));
                let has_low_periph = lowest_periph
                    .is_some_and(|p| p.battery_percent <= 20 && !p.charging);
                if sys.battery.present {
                    let st = if sys.battery.charging {
                        s.battery_charging
                    } else {
                        s.battery_remaining
                    };
                    let bat_g = crate::render::battery_level_glyph(sys.battery.percent, sys.battery.charging);
                    let id_bat = QsControlId::FooterPeripherals;
                    let st_bat = qst.ui.ctrl_state(&id_bat);
                    let max_bat_w = if qst.edit_mode {
                        (wf - 168.0).max(80.0)
                    } else {
                        (wf - 98.0).max(120.0)
                    };
                    let r_bat = HitRect::new(10.0, fy + 6.0, max_bat_w, 30.0);
                    Self::draw_subtle_btn(dc, r_bat, 6.0, &pal, st_bat);
                    draw_text(
                        dc,
                        bat_g,
                        &engine.fonts.icon_sm,
                        r_bat.x + 6.0,
                        r_bat.y,
                        20.0,
                        r_bat.h,
                        pal.text_secondary,
                    );
                    let summary_txt = if !qst.edit_mode {
                        if let Some(low) = lowest_periph {
                            if has_low_periph {
                                if lang == Lang::ZhCn {
                                    format!("{}% · 低电 {} {}%", sys.battery.percent, low.name, low.battery_percent)
                                } else {
                                    format!("{}% · Low {} {}%", sys.battery.percent, low.name, low.battery_percent)
                                }
                            } else if sys.peripherals.len() == 1 {
                                format!("{}% · {} {}%", sys.battery.percent, low.name, low.battery_percent)
                            } else if lang == Lang::ZhCn {
                                format!("{}% · {} 台外设", sys.battery.percent, sys.peripherals.len())
                            } else {
                                format!("{}% · {} devices", sys.battery.percent, sys.peripherals.len())
                            }
                        } else {
                            format!("{}% · {}", sys.battery.percent, st)
                        }
                    } else {
                        format!("{}%", sys.battery.percent)
                    };
                    draw_text_clipped(
                        dc.dc,
                        &summary_txt,
                        &engine.fonts.caption,
                        r_bat.x + 28.0,
                        r_bat.y + 6.0,
                        (r_bat.w - 48.0).max(20.0),
                        18.0,
                        if has_low_periph { pal.danger } else { pal.text_secondary },
                    );
                    dc.draw_animated_chevron(
                        r_bat.x + r_bat.w - 11.0,
                        r_bat.y + r_bat.h * 0.5,
                        7.0,
                        1.2,
                        -90.0,
                        pal.text_secondary,
                    );
                    qst.ui.push_hit(
                        id_bat,
                        r_bat,
                        Some(QsAction::OpenPage(QsPage::Peripherals)),
                        false,
                    );
                } else {
                    let id_fb = QsControlId::FooterFluentSettings;
                    let st_fb = qst.ui.ctrl_state(&id_fb);
                    let r_fb = HitRect::new(12.0, fy + 6.0, 30.0, 30.0);
                    Self::draw_subtle_btn(dc, r_fb, 4.0, &pal, st_fb);
                    draw_text(
                        dc,
                        "\u{E9E9}",
                        &engine.fonts.icon_sm,
                        r_fb.x,
                        r_fb.y,
                        r_fb.w,
                        r_fb.h,
                        pal.text_secondary,
                    );
                    qst.ui.push_hit(id_fb, r_fb, Some(QsAction::OpenFluentSettings), false);

                    if !qst.edit_mode {
                        let id_per = QsControlId::FooterPeripherals;
                        let st_per = qst.ui.ctrl_state(&id_per);
                        let r_per = HitRect::new(46.0, fy + 6.0, (wf - 130.0).max(96.0), 30.0);
                        Self::draw_subtle_btn(dc, r_per, 6.0, &pal, st_per);
                        let (icon_g, label_txt, col) = if let Some(p) = lowest_periph {
                            let g = match p.kind {
                                crate::services::PeripheralKind::Mouse => "\u{E962}",
                                crate::services::PeripheralKind::Keyboard => "\u{E765}",
                                crate::services::PeripheralKind::Headset => "\u{E7F6}",
                                crate::services::PeripheralKind::Gamepad => "\u{E7FC}",
                                crate::services::PeripheralKind::Pen => "\u{EDFB}",
                                crate::services::PeripheralKind::Other => "\u{E702}",
                            };
                            let lbl = if sys.peripherals.len() == 1 {
                                format!("{} {}%", p.name, p.battery_percent)
                            } else if lang == Lang::ZhCn {
                                format!("{} {}% 等 {} 台外设", p.name, p.battery_percent, sys.peripherals.len())
                            } else {
                                format!("{} {}% +{} more", p.name, p.battery_percent, sys.peripherals.len() - 1)
                            };
                            (g, lbl, if has_low_periph { pal.danger } else { pal.text_secondary })
                        } else {
                            let lbl = if lang == Lang::ZhCn {
                                "外设电量".to_string()
                            } else {
                                "Devices & Battery".to_string()
                            };
                            ("\u{E962}", lbl, pal.text_secondary)
                        };
                        draw_text(
                            dc,
                            icon_g,
                            &engine.fonts.icon_sm,
                            r_per.x + 6.0,
                            r_per.y,
                            20.0,
                            r_per.h,
                            col,
                        );
                        draw_text_clipped(
                            dc.dc,
                            &label_txt,
                            &engine.fonts.caption,
                            r_per.x + 28.0,
                            r_per.y + 6.0,
                            (r_per.w - 48.0).max(20.0),
                            18.0,
                            col,
                        );
                        dc.draw_animated_chevron(
                            r_per.x + r_per.w - 11.0,
                            r_per.y + r_per.h * 0.5,
                            7.0,
                            1.2,
                            -90.0,
                            pal.text_secondary,
                        );
                        qst.ui.push_hit(
                            id_per,
                            r_per,
                            Some(QsAction::OpenPage(QsPage::Peripherals)),
                            false,
                        );
                    }
                }

                if qst.edit_mode {
                    let id_rst = QsControlId::FooterResetTiles;
                    let st_rst = qst.ui.ctrl_state(&id_rst);
                    let r_rst = HitRect::new(wf - 156.0, fy + 7.0, 72.0, 28.0);
                    Self::draw_btn(dc, r_rst, 4.0, &pal, st_rst);
                    draw_text(
                        dc,
                        s.qs_reset_tiles,
                        &engine.fonts.caption,
                        r_rst.x,
                        r_rst.y,
                        r_rst.w,
                        r_rst.h,
                        pal.text_secondary,
                    );
                    qst.ui.push_hit(id_rst, r_rst, Some(QsAction::ResetDefaultTiles), false);

                    let id_done = QsControlId::FooterDoneEdit;
                    let st_done = qst.ui.ctrl_state(&id_done);
                    let r_done = HitRect::new(wf - 78.0, fy + 7.0, 64.0, 28.0);
                    let done_bg = match st_done {
                        ControlVisualState::Hover => {
                            Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.12)
                        }
                        ControlVisualState::Pressed => {
                            Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.12)
                        }
                        _ => pal.accent,
                    };
                    fill_round_rect(dc, r_done.x, r_done.y, r_done.w, r_done.h, crate::flyouts::ui::RADIUS_CONTROL, done_bg);
                    draw_text(
                        dc,
                        s.qs_done,
                        &engine.fonts.caption_bold,
                        r_done.x,
                        r_done.y,
                        r_done.w,
                        r_done.h,
                        pal.accent_text,
                    );
                    qst.ui.push_hit(id_done, r_done, Some(QsAction::ToggleEditMode), false);
                } else {
                    let id_edit = QsControlId::FooterEditMode;
                    let st_edit = qst.ui.ctrl_state(&id_edit);
                    let r_edit = HitRect::new(wf - 78.0, fy + 6.0, 30.0, 30.0);
                    Self::draw_subtle_btn(dc, r_edit, 4.0, &pal, st_edit);
                    draw_text(
                        dc,
                        "\u{E70F}",
                        &engine.fonts.icon_sm,
                        r_edit.x,
                        r_edit.y,
                        r_edit.w,
                        r_edit.h,
                        pal.text_primary,
                    );
                    qst.ui.push_hit(id_edit, r_edit, Some(QsAction::ToggleEditMode), false);

                    let id_wset = QsControlId::FooterWinSettings;
                    let st_wset = qst.ui.ctrl_state(&id_wset);
                    let r_wset = HitRect::new(wf - 44.0, fy + 6.0, 30.0, 30.0);
                    Self::draw_subtle_btn(dc, r_wset, 4.0, &pal, st_wset);
                    draw_text(
                        dc,
                        "\u{E713}",
                        &engine.fonts.icon_sm,
                        r_wset.x,
                        r_wset.y,
                        r_wset.w,
                        r_wset.h,
                        pal.text_primary,
                    );
                    qst.ui.push_hit(id_wset, r_wset, Some(QsAction::OpenWinSettings), false);
                }
    }
}
