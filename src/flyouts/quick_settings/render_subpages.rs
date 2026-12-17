use super::*;

impl QuickSettingsFlyout {
    pub(super) fn render_bluetooth_page(env: &QsRenderEnv<'_>, qst: &mut QsPageMut<'_>, mut y: f32) {
        let QsRenderEnv { dc, engine, cfg: _, sys, pal, s, lang: _, dark: _, wf, hf, anim_phase, slide_dx } = *env;
                let id_back = QsControlId::SubBack;
                let st_back = qst.ui.ctrl_state(&id_back);
                let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
                Self::draw_subtle_btn(dc, r_back, 4.0, &pal, st_back);
                draw_text(
                    dc,
                    "\u{E72B}",
                    &engine.fonts.icon_md,
                    r_back.x,
                    r_back.y,
                    r_back.w,
                    r_back.h,
                    pal.text_primary,
                );
                qst.ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);

                let header_clipped = slide_dx.abs() > 0.01;
                if header_clipped {
                    unsafe {
                        dc.dc.PushAxisAlignedClip(
                            &D2D_RECT_F {
                                left: 48.0,
                                top: (y - 6.0).max(0.0),
                                right: wf - 8.0,
                                bottom: y + 34.0,
                            },
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                }
                draw_text(
                    dc,
                    s.bluetooth,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    150.0,
                    30.0,
                    pal.text_primary,
                );

                let id_tog = QsControlId::BtRadioToggle;
                let st_tog = qst.ui.ctrl_state(&id_tog);
                let r_toggle = HitRect::new(wf - 56.0 + slide_dx, y + 3.0, 40.0, 20.0);
                draw_fluent_toggle(
                    dc,
                    r_toggle.x,
                    r_toggle.y,
                    qst.bt_toggle_spring.value,
                    &pal,
                    st_tog,
                );
                qst.ui.push_hit(
                    id_tog,
                    HitRect::new(r_toggle.x - 4.0, r_toggle.y - 4.0, 48.0, 28.0),
                    Some(QsAction::ToggleBtRadio),
                    false,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                let bt_busy_any =
                    sys.bt_scanning || sys.bt_toggling || sys.bt_devices.iter().any(|d| d.busy);
                if bt_busy_any {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                let clip_top = y + 2.0;
                let clip_bottom = hf - 46.0;
                let view_h = (clip_bottom - clip_top).max(1.0);
                *qst.view_h = view_h;

                let pre_bt_h = if !sys.bt_enabled {
                    68.0
                } else if sys.bt_devices.is_empty() {
                    54.0
                } else {
                    sys.bt_devices.len() as f32 * 62.0
                };
                *qst.content_h = pre_bt_h;
                *qst.scroll_y = (*qst
                    .scroll_y)
                    .clamp(0.0, (*qst.content_h - view_h).max(0.0));

                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 8.0,
                            top: clip_top,
                            right: wf - 8.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }

                let mut cy = clip_top - (*qst.scroll_y);
                let start_y = cy;

                if !sys.bt_enabled {
                    if cy + 56.0 >= clip_top && cy <= clip_bottom {
                        draw_text(
                            dc,
                            "\u{E702}",
                            &engine.fonts.icon_md,
                            18.0 + slide_dx,
                            cy + 4.0,
                            28.0,
                            28.0,
                            pal.text_secondary,
                        );
                        draw_text(
                            dc,
                            s.bluetooth_off,
                            &engine.fonts.body_bold,
                            50.0 + slide_dx,
                            cy + 4.0,
                            wf - 68.0,
                            22.0,
                            pal.text_primary,
                        );
                        crate::render::draw_text_clipped(
                            dc.dc,
                            s.bt_off_hint,
                            &engine.fonts.caption_wrap,
                            50.0 + slide_dx,
                            cy + 28.0,
                            wf - 68.0,
                            32.0,
                            pal.text_secondary,
                        );
                    }
                    cy += 68.0;
                } else if sys.bt_devices.is_empty() {
                    draw_text(
                        dc,
                        s.no_paired_devices,
                        &engine.fonts.body,
                        18.0 + slide_dx,
                        cy + 16.0,
                        wf - 36.0,
                        30.0,
                        pal.text_secondary,
                    );
                    cy += 54.0;
                } else {
                    for dev in &sys.bt_devices {
                        let is_active_ready =
                            dev.audio_connected || (!dev.is_audio && dev.connected);
                        let is_stray_acl =
                            dev.is_audio && dev.connected && !dev.audio_connected;
                        let card_h = 56.0;
                            let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, card_h);
                            if card.y + card.h >= clip_top && card.y <= clip_bottom {
                                let id_row = QsControlId::BtDeviceRow(dev.address);
                                let id_act = QsControlId::BtDeviceAction(dev.address);
                                let id_drop = QsControlId::BtDeviceDrop(dev.address);
                                let row_hov = qst.ui.ctrl_state(&id_row) != ControlVisualState::Rest
                                    || qst.ui.ctrl_state(&id_act) != ControlVisualState::Rest
                                    || qst.ui.ctrl_state(&id_drop) != ControlVisualState::Rest;

                                let row_bg = if is_active_ready {
                                    pal.card_active
                                } else if dev.busy || row_hov {
                                    pal.card_hover
                                } else {
                                    pal.card_bg
                                };
                                fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, row_bg);
                                stroke_round_rect(
                                    dc,
                                    card.x + 0.5,
                                    card.y + 0.5,
                                    card.w - 1.0,
                                    card.h - 1.0,
                                    8.0,
                                    1.0,
                                    if row_hov {
                                        pal.border.with_alpha((pal.border.a * 1.9).clamp(0.18, 0.45))
                                    } else {
                                        pal.border
                                    },
                                );
                                if is_active_ready {
                                    fill_round_rect(
                                        dc,
                                        card.x + 3.0,
                                        card.y + (card.h - 20.0) * 0.5,
                                        3.0,
                                        20.0,
                                        1.5,
                                        pal.accent,
                                    );
                                }
                                Self::push_clipped_hit(
                                    &mut qst.ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    id_row,
                                    card,
                                    None,
                                    false,
                                );

                                let g = bluetooth_device_glyph(dev.device_class, dev.is_audio);
                                let icon_col =
                                    if is_active_ready || (dev.busy && dev.busy_connecting) {
                                        pal.accent
                                    } else {
                                        pal.text_primary
                                    };
                                draw_text(
                                    dc,
                                    g,
                                    &engine.fonts.icon_md,
                                    card.x + 10.0,
                                    card.y + (card.h - 30.0) * 0.5,
                                    28.0,
                                    30.0,
                                    icon_col,
                                );

                                let right_reserve = if dev.busy {
                                    96.0
                                } else if is_stray_acl {
                                    118.0
                                } else {
                                    90.0
                                };
                                let text_w = (card.w - 44.0 - right_reserve).max(70.0);
                                draw_text(
                                    dc,
                                    &dev.name,
                                    &engine.fonts.body_bold,
                                    card.x + 42.0,
                                    card.y + 7.0,
                                    text_w,
                                    20.0,
                                    pal.text_primary,
                                );

                                let status_str = if dev.busy {
                                    if dev.busy_connecting {
                                        s.connecting
                                    } else {
                                        s.disconnecting
                                    }
                                } else if dev.is_audio {
                                    if dev.has_music && dev.has_voice {
                                        s.bt_connected_voice_music
                                    } else if dev.has_music {
                                        s.bt_connected_music
                                    } else if dev.has_voice {
                                        s.bt_connected_voice
                                    } else if dev.connected {
                                        s.bt_connected_no_audio
                                    } else {
                                        s.paired
                                    }
                                } else if dev.connected {
                                    s.connected
                                } else {
                                    s.paired
                                };
                                let mut meta = status_str.to_string();
                                if let Some(bat) = dev.battery {
                                    meta.push_str(&format!(" · {bat}%"));
                                }
                                let meta_col = if dev.busy || is_active_ready {
                                    pal.accent
                                } else if is_stray_acl {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                };
                                draw_text(
                                    dc,
                                    &meta,
                                    &engine.fonts.caption,
                                    card.x + 42.0,
                                    card.y + 29.0,
                                    text_w,
                                    16.0,
                                    meta_col,
                                );

                                let cy_btn = card.y + (card.h - 28.0) * 0.5;
                                if dev.busy {
                                    let r_busy =
                                        HitRect::new(card.x + card.w - 86.0, cy_btn, 76.0, 28.0);
                                    fill_round_rect(
                                        dc,
                                        r_busy.x,
                                        r_busy.y,
                                        r_busy.w,
                                        r_busy.h,
                                        4.0,
                                        pal.pill_bg,
                                    );
                                    draw_spinner_ring(
                                        engine,
                                        dc,
                                        r_busy.x + r_busy.w * 0.5,
                                        r_busy.y + r_busy.h * 0.5,
                                        7.5,
                                        2.0,
                                        anim_phase,
                                        pal.accent,
                                    );
                                } else if is_stray_acl {
                                    let r_conn =
                                        HitRect::new(card.x + card.w - 110.0, cy_btn, 72.0, 28.0);
                                    let st_act = qst.ui.ctrl_state(&id_act);
                                    let conn_bg = match st_act {
                                        ControlVisualState::Hover => {
                                            Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.12)
                                        }
                                        ControlVisualState::Pressed => {
                                            Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.12)
                                        }
                                        _ => pal.accent,
                                    };
                                    fill_round_rect(
                                        dc,
                                        r_conn.x,
                                        r_conn.y,
                                        r_conn.w,
                                        r_conn.h,
                                        4.0,
                                        conn_bg,
                                    );
                                    draw_text(
                                        dc,
                                        s.bt_connect_audio,
                                        &engine.fonts.caption_bold,
                                        r_conn.x,
                                        r_conn.y,
                                        r_conn.w,
                                        r_conn.h,
                                        pal.accent_text,
                                    );
                                    Self::push_clipped_hit(
                                        &mut qst.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_act,
                                        r_conn,
                                        Some(QsAction::ToggleBtDevice(dev.address, true)),
                                        false,
                                    );

                                    let r_drop =
                                        HitRect::new(card.x + card.w - 34.0, cy_btn, 26.0, 28.0);
                                    let st_drop = qst.ui.ctrl_state(&id_drop);
                                    Self::draw_btn(dc, r_drop, 4.0, &pal, st_drop);
                                    draw_text(
                                        dc,
                                        "\u{E711}",
                                        &engine.fonts.icon_xs,
                                        r_drop.x,
                                        r_drop.y,
                                        r_drop.w,
                                        r_drop.h,
                                        pal.text_secondary,
                                    );
                                    Self::push_clipped_hit(
                                        &mut qst.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_drop,
                                        r_drop,
                                        Some(QsAction::ToggleBtDevice(dev.address, false)),
                                        false,
                                    );
                                } else if dev.is_audio {
                                    let r_act =
                                        HitRect::new(card.x + card.w - 84.0, cy_btn, 74.0, 28.0);
                                    let st_act = qst.ui.ctrl_state(&id_act);
                                    Self::draw_btn(dc, r_act, 4.0, &pal, st_act);
                                    let lbl = if dev.audio_connected {
                                        s.bt_disconnect_full
                                    } else {
                                        s.connect
                                    };
                                    let fg_btn = if dev.audio_connected {
                                        pal.text_primary
                                    } else {
                                        pal.accent
                                    };
                                    draw_text(
                                        dc,
                                        lbl,
                                        &engine.fonts.caption_bold,
                                        r_act.x,
                                        r_act.y,
                                        r_act.w,
                                        r_act.h,
                                        fg_btn,
                                    );
                                    Self::push_clipped_hit(
                                        &mut qst.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_act,
                                        r_act,
                                        Some(QsAction::ToggleBtDevice(
                                            dev.address,
                                            !dev.audio_connected,
                                        )),
                                        false,
                                    );
                                } else if dev.connected {
                                    let r_act =
                                        HitRect::new(card.x + card.w - 76.0, cy_btn, 66.0, 28.0);
                                    let st_act = qst.ui.ctrl_state(&id_act);
                                    Self::draw_btn(dc, r_act, 4.0, &pal, st_act);
                                    draw_text(
                                        dc,
                                        s.disconnect,
                                        &engine.fonts.caption_bold,
                                        r_act.x,
                                        r_act.y,
                                        r_act.w,
                                        r_act.h,
                                        pal.text_primary,
                                    );
                                    Self::push_clipped_hit(
                                        &mut qst.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_act,
                                        r_act,
                                        Some(QsAction::ToggleBtDevice(dev.address, false)),
                                        false,
                                    );
                                }
                            }
                            cy += card_h + 6.0;
                        }
                    }

                *qst.content_h = (cy - start_y).max(0.0);
                *qst.scroll_y = (*qst
                    .scroll_y)
                    .clamp(0.0, (*qst.content_h - view_h).max(0.0));
                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(dc, wf, clip_top, view_h, *qst.scroll_y, *qst.content_h, &pal);

                let fy = hf - 42.0;
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let id_more = QsControlId::BtMoreSettings;
                let st_more = qst.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 64.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.open_bt_settings,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 12.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                qst.ui.push_hit(id_more, r_more, Some(QsAction::OpenWinBtSettings), false);

                let id_scan = QsControlId::BtRefresh;
                let st_scan = qst.ui.ctrl_state(&id_scan);
                let r_scan = HitRect::new(wf - 44.0 + slide_dx, fy + 6.0, 30.0, 30.0);
                Self::draw_subtle_btn(dc, r_scan, 4.0, &pal, st_scan);
                let rot_deg = if sys.bt_scanning {
                    (anim_phase * 390.0) % 360.0
                } else {
                    0.0
                };
                draw_rotating_text(
                    dc,
                    "\u{E72C}",
                    &engine.fonts.icon_md,
                    r_scan.x,
                    r_scan.y,
                    r_scan.w,
                    r_scan.h,
                    rot_deg,
                    if sys.bt_scanning {
                        pal.accent
                    } else {
                        pal.text_primary
                    },
                );
                qst.ui.push_hit(id_scan, r_scan, Some(QsAction::RefreshBt), false);
    }

    pub(super) fn render_projection_page(env: &QsRenderEnv<'_>, qst: &mut QsPageMut<'_>, mut y: f32) {
        let QsRenderEnv { dc, engine, cfg: _, sys, pal, s, lang: _, dark: _, wf, hf, anim_phase, slide_dx } = *env;
                let id_back = QsControlId::SubBack;
                let st_back = qst.ui.ctrl_state(&id_back);
                let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
                Self::draw_subtle_btn(dc, r_back, 4.0, &pal, st_back);
                draw_text(
                    dc,
                    "\u{E72B}",
                    &engine.fonts.icon_md,
                    r_back.x,
                    r_back.y,
                    r_back.w,
                    r_back.h,
                    pal.text_primary,
                );
                qst.ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);

                let header_clipped = slide_dx.abs() > 0.01;
                if header_clipped {
                    unsafe {
                        dc.dc.PushAxisAlignedClip(
                            &D2D_RECT_F {
                                left: 48.0,
                                top: (y - 6.0).max(0.0),
                                right: wf - 8.0,
                                bottom: y + 34.0,
                            },
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                }
                draw_text(
                    dc,
                    s.projection,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    220.0,
                    30.0,
                    pal.text_primary,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                if sys.peripherals_scanning {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                let clip_top = y + 2.0;
                let clip_bottom = hf - 46.0;
                let view_h = (clip_bottom - clip_top).max(1.0);
                *qst.view_h = view_h;

                let modes = [
                    (DisplayTopology::Internal, "\u{E977}", s.proj_internal),
                    (DisplayTopology::Clone, "\u{E8C8}", s.proj_clone),
                    (DisplayTopology::Extend, "\u{E7EA}", s.proj_extend),
                    (DisplayTopology::External, "\u{E7F4}", s.proj_external),
                ];
                *qst.content_h = modes.len() as f32 * 56.0;
                *qst.scroll_y = (*qst
                    .scroll_y)
                    .clamp(0.0, (*qst.content_h - view_h).max(0.0));

                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 8.0,
                            top: clip_top,
                            right: wf - 8.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let mut cy = clip_top - (*qst.scroll_y);
                for (i, (topo, glyph, lbl)) in modes.into_iter().enumerate() {
                    let row_r = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 50.0);
                    let active = *qst.proj_topology == Some(topo);
                    let id_opt = QsControlId::ProjOption(i as u8);
                    let st_opt = qst.ui.ctrl_state(&id_opt);
                    if cy + row_r.h >= clip_top && cy <= clip_bottom {
                        let bg = match st_opt {
                            ControlVisualState::Pressed | ControlVisualState::Dragging => pal.card_active,
                            ControlVisualState::Hover => pal.card_hover,
                            _ => {
                                if active {
                                    pal.card_active
                                } else {
                                    pal.card_bg
                                }
                            }
                        };
                        fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 8.0, bg);
                        if active {
                            fill_round_rect(
                                dc,
                                row_r.x + 2.0,
                                row_r.y + 13.0,
                                3.0,
                                24.0,
                                1.5,
                                pal.accent,
                            );
                        } else {
                            stroke_round_rect(
                                dc,
                                row_r.x + 0.5,
                                row_r.y + 0.5,
                                row_r.w - 1.0,
                                row_r.h - 1.0,
                                8.0,
                                1.0,
                                pal.border,
                            );
                        }
                        draw_text(
                            dc,
                            glyph,
                            &engine.fonts.icon_md,
                            row_r.x + 12.0,
                            row_r.y,
                            28.0,
                            row_r.h,
                            if active { pal.accent } else { pal.text_primary },
                        );
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.body_bold,
                            row_r.x + 48.0,
                            row_r.y,
                            row_r.w - 60.0,
                            row_r.h,
                            pal.text_primary,
                        );
                        Self::push_clipped_hit(
                            &mut qst.ui.hits,
                            clip_top,
                            clip_bottom,
                            id_opt,
                            row_r,
                            Some(QsAction::SetProjection(topo)),
                            false,
                        );
                    }
                    cy += 56.0;
                }
                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(dc, wf, clip_top, view_h, *qst.scroll_y, *qst.content_h, &pal);

                let fy = hf - 42.0;
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let id_more = QsControlId::ProjMoreSettings;
                let st_more = qst.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 28.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.proj_more_display,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 16.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                qst.ui.push_hit(
                    id_more,
                    r_more,
                    Some(QsAction::OpenWinUri("ms-settings:display")),
                    false,
                );
    }

    pub(super) fn render_accessibility_page(env: &QsRenderEnv<'_>, qst: &mut QsPageMut<'_>, mut y: f32) {
        let QsRenderEnv { dc, engine, cfg: _, sys, pal, s, lang: _, dark: _, wf, hf, anim_phase, slide_dx } = *env;
                let id_back = QsControlId::SubBack;
                let st_back = qst.ui.ctrl_state(&id_back);
                let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
                Self::draw_subtle_btn(dc, r_back, 4.0, &pal, st_back);
                draw_text(
                    dc,
                    "\u{E72B}",
                    &engine.fonts.icon_md,
                    r_back.x,
                    r_back.y,
                    r_back.w,
                    r_back.h,
                    pal.text_primary,
                );
                qst.ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);

                let header_clipped = slide_dx.abs() > 0.01;
                if header_clipped {
                    unsafe {
                        dc.dc.PushAxisAlignedClip(
                            &D2D_RECT_F {
                                left: 48.0,
                                top: (y - 6.0).max(0.0),
                                right: wf - 8.0,
                                bottom: y + 34.0,
                            },
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                }
                draw_text(
                    dc,
                    s.accessibility,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    220.0,
                    30.0,
                    pal.text_primary,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                if sys.peripherals_scanning {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                let clip_top = y + 2.0;
                let clip_bottom = hf - 46.0;
                let view_h = (clip_bottom - clip_top).max(1.0);
                *qst.view_h = view_h;

                let tools = [
                    ("\u{E721}", s.a11y_magnifier, "magnify.exe"),
                    ("\u{E765}", s.a11y_osk, "osk.exe"),
                    ("\u{E7F6}", s.a11y_narrator, "narrator.exe"),
                    ("\u{E7F0}", s.a11y_live_captions, "LiveCaptions.exe"),
                ];
                *qst.content_h = tools.len() as f32 * 52.0;
                *qst.scroll_y = (*qst
                    .scroll_y)
                    .clamp(0.0, (*qst.content_h - view_h).max(0.0));

                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 8.0,
                            top: clip_top,
                            right: wf - 8.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let mut cy = clip_top - (*qst.scroll_y);
                for (i, (glyph, lbl, exe)) in tools.into_iter().enumerate() {
                    let row_r = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 46.0);
                    let id_item = QsControlId::A11yItem(i as u8);
                    let st_item = qst.ui.ctrl_state(&id_item);
                    if cy + row_r.h >= clip_top && cy <= clip_bottom {
                        let bg = match st_item {
                            ControlVisualState::Pressed | ControlVisualState::Dragging => pal.card_active,
                            ControlVisualState::Hover => pal.card_hover,
                            _ => pal.card_bg,
                        };
                        fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 8.0, bg);
                        stroke_round_rect(
                            dc,
                            row_r.x + 0.5,
                            row_r.y + 0.5,
                            row_r.w - 1.0,
                            row_r.h - 1.0,
                            8.0,
                            1.0,
                            pal.border,
                        );
                        draw_text(
                            dc,
                            glyph,
                            &engine.fonts.icon_md,
                            row_r.x + 12.0,
                            row_r.y,
                            28.0,
                            row_r.h,
                            pal.text_primary,
                        );
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.body_bold,
                            row_r.x + 48.0,
                            row_r.y,
                            row_r.w - 78.0,
                            row_r.h,
                            pal.text_primary,
                        );
                        draw_text(
                            dc,
                            "\u{E8A7}",
                            &engine.fonts.icon_xs,
                            row_r.x + row_r.w - 26.0,
                            row_r.y,
                            18.0,
                            row_r.h,
                            pal.text_secondary,
                        );
                        Self::push_clipped_hit(
                            &mut qst.ui.hits,
                            clip_top,
                            clip_bottom,
                            id_item,
                            row_r,
                            Some(QsAction::LaunchA11y(exe)),
                            false,
                        );
                    }
                    cy += 52.0;
                }
                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(dc, wf, clip_top, view_h, *qst.scroll_y, *qst.content_h, &pal);

                let fy = hf - 42.0;
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let id_more = QsControlId::A11yMoreSettings;
                let st_more = qst.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 28.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.a11y_more,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 16.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                qst.ui.push_hit(
                    id_more,
                    r_more,
                    Some(QsAction::OpenWinUri("ms-settings:easeofaccess")),
                    false,
                );
    }

    pub(super) fn render_peripherals_page(env: &QsRenderEnv<'_>, qst: &mut QsPageMut<'_>, mut y: f32) {
        let QsRenderEnv { dc, engine, cfg: _, sys, pal, s, lang, dark: _, wf, hf, anim_phase, slide_dx } = *env;
                let id_back = QsControlId::SubBack;
                let st_back = qst.ui.ctrl_state(&id_back);
                let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
                Self::draw_subtle_btn(dc, r_back, 4.0, &pal, st_back);
                draw_text(
                    dc,
                    "\u{E72B}",
                    &engine.fonts.icon_md,
                    r_back.x,
                    r_back.y,
                    r_back.w,
                    r_back.h,
                    pal.text_primary,
                );
                qst.ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);

                let header_clipped = slide_dx.abs() > 0.01;
                if header_clipped {
                    unsafe {
                        dc.dc.PushAxisAlignedClip(
                            &D2D_RECT_F {
                                left: 48.0,
                                top: (y - 6.0).max(0.0),
                                right: wf - 8.0,
                                bottom: y + 34.0,
                            },
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                }
                let page_title = if lang == Lang::ZhCn {
                    "外设与电量"
                } else {
                    "Devices & Battery"
                };
                draw_text(
                    dc,
                    page_title,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    240.0,
                    30.0,
                    pal.text_primary,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                if sys.peripherals_scanning {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                let clip_top = y + 2.0;
                let clip_bottom = hf - 46.0;
                let view_h = (clip_bottom - clip_top).max(1.0);
                *qst.view_h = view_h;

                let sys_card_h = if sys.battery.present { 64.0 } else { 0.0 };
                let list_h = if sys.peripherals.is_empty() {
                    96.0
                } else {
                    sys.peripherals.len() as f32 * 64.0
                };
                *qst.content_h = sys_card_h + list_h + 6.0;
                *qst.scroll_y = (*qst
                    .scroll_y)
                    .clamp(0.0, (*qst.content_h - view_h).max(0.0));

                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 8.0,
                            top: clip_top,
                            right: wf - 8.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let mut cy = clip_top - (*qst.scroll_y);
                if sys.battery.present {
                    let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 56.0);
                    if card.y + card.h >= clip_top && card.y <= clip_bottom {
                        fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                        stroke_round_rect(
                            dc,
                            card.x + 0.5,
                            card.y + 0.5,
                            card.w - 1.0,
                            card.h - 1.0,
                            8.0,
                            1.0,
                            pal.border,
                        );
                        let bat_g = crate::render::battery_level_glyph(
                            sys.battery.percent,
                            sys.battery.charging,
                        );
                        draw_text(
                            dc,
                            bat_g,
                            &engine.fonts.icon_md,
                            card.x + 12.0,
                            card.y + (card.h - 28.0) * 0.5,
                            28.0,
                            28.0,
                            pal.accent,
                        );
                        let pc_title = if lang == Lang::ZhCn { "本机电池" } else { "This PC" };
                        let pc_sub = if sys.battery.charging {
                            if lang == Lang::ZhCn { "正在充电 · 接通电源" } else { "Charging · AC power" }
                        } else if sys.battery.ac_online {
                            if lang == Lang::ZhCn { "已接通电源" } else { "Plugged in" }
                        } else if lang == Lang::ZhCn {
                            "正在使用电池"
                        } else {
                            "On battery"
                        };
                        draw_text_clipped(
                            dc.dc,
                            pc_title,
                            &engine.fonts.body_bold,
                            card.x + 44.0,
                            card.y + 8.0,
                            card.w - 122.0,
                            20.0,
                            pal.text_primary,
                        );
                        draw_text_clipped(
                            dc.dc,
                            pc_sub,
                            &engine.fonts.caption,
                            card.x + 44.0,
                            card.y + 29.0,
                            card.w - 122.0,
                            16.0,
                            pal.text_secondary,
                        );
                        let pct_col = if sys.battery.percent <= 20 && !sys.battery.charging {
                            pal.danger
                        } else {
                            pal.text_primary
                        };
                        draw_text(
                            dc,
                            &format!("{}%", sys.battery.percent),
                            &engine.fonts.value_right,
                            card.x + card.w - 68.0,
                            card.y + 11.0,
                            56.0,
                            18.0,
                            pct_col,
                        );
                        let bar_w = 56.0f32;
                        let bar_x = card.x + card.w - 68.0;
                        let bar_y = card.y + 35.0;
                        fill_round_rect(dc, bar_x, bar_y, bar_w, 4.0, 2.0, pal.switch_off);
                        let fill_w = (bar_w * (sys.battery.percent as f32 / 100.0)).max(3.0);
                        fill_round_rect(dc, bar_x, bar_y, fill_w, 4.0, 2.0, pct_col);
                    }
                    cy += 64.0;
                }

                if sys.peripherals.is_empty() {
                    let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 88.0);
                    fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                    stroke_round_rect(
                        dc,
                        card.x + 0.5,
                        card.y + 0.5,
                        card.w - 1.0,
                        card.h - 1.0,
                        8.0,
                        1.0,
                        pal.border,
                    );
                    let empty_title = if lang == Lang::ZhCn {
                        "未检测到无线外设电量"
                    } else {
                        "No wireless peripheral battery detected"
                    };
                    let empty_sub = if lang == Lang::ZhCn {
                        "已支持蓝牙键鼠/耳机、罗技 Bolt/Unifying/LIGHTSPEED、Xbox 及 DualSense 手柄"
                    } else {
                        "Supports Bluetooth/BLE, Logitech HID++, Xbox & DualSense controllers"
                    };
                    draw_text_clipped(
                        dc.dc,
                        empty_title,
                        &engine.fonts.body_bold,
                        card.x + 14.0,
                        card.y + 14.0,
                        card.w - 28.0,
                        20.0,
                        pal.text_primary,
                    );
                    draw_text(
                        dc,
                        empty_sub,
                        &engine.fonts.caption_wrap,
                        card.x + 14.0,
                        card.y + 38.0,
                        card.w - 28.0,
                        40.0,
                        pal.text_secondary,
                    );
                } else {
                    for dev in &sys.peripherals {
                        let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 58.0);
                        if card.y + card.h >= clip_top && card.y <= clip_bottom {
                            fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                            stroke_round_rect(
                                dc,
                                card.x + 0.5,
                                card.y + 0.5,
                                card.w - 1.0,
                                card.h - 1.0,
                                8.0,
                                1.0,
                                pal.border,
                            );
                            let icon_g = match dev.kind {
                                crate::services::PeripheralKind::Mouse => "\u{E962}",
                                crate::services::PeripheralKind::Keyboard => "\u{E765}",
                                crate::services::PeripheralKind::Headset => "\u{E7F6}",
                                crate::services::PeripheralKind::Gamepad => "\u{E7FC}",
                                crate::services::PeripheralKind::Pen => "\u{EDFB}",
                                crate::services::PeripheralKind::Other => "\u{E702}",
                            };
                            let low = dev.battery_percent <= 20 && !dev.charging;
                            let bar_col = if low { pal.danger } else { pal.accent };
                            draw_text(
                                dc,
                                icon_g,
                                &engine.fonts.icon_md,
                                card.x + 12.0,
                                card.y + (card.h - 28.0) * 0.5,
                                28.0,
                                28.0,
                                if low { pal.danger } else { pal.text_primary },
                            );
                            draw_text_clipped(
                                dc.dc,
                                &dev.name,
                                &engine.fonts.body_bold,
                                card.x + 44.0,
                                card.y + 9.0,
                                card.w - 124.0,
                                20.0,
                                pal.text_primary,
                            );
                            let transport_lbl = match dev.transport {
                                crate::services::PeripheralTransport::Bluetooth => {
                                    if lang == Lang::ZhCn { "蓝牙 / BLE" } else { "Bluetooth" }
                                }
                                crate::services::PeripheralTransport::LogitechHidpp => "Logitech HID++",
                                crate::services::PeripheralTransport::XInput => "Xbox Wireless",
                                crate::services::PeripheralTransport::PlayStationHid => "PlayStation HID",
                            };
                            let sub_txt = if dev.charging {
                                if lang == Lang::ZhCn {
                                    format!("{transport_lbl} · 充电中")
                                } else {
                                    format!("{transport_lbl} · Charging")
                                }
                            } else if low {
                                if lang == Lang::ZhCn {
                                    format!("{transport_lbl} · 电量低")
                                } else {
                                    format!("{transport_lbl} · Low battery")
                                }
                            } else {
                                transport_lbl.to_string()
                            };
                            draw_text_clipped(
                                dc.dc,
                                &sub_txt,
                                &engine.fonts.caption,
                                card.x + 44.0,
                                card.y + 30.0,
                                card.w - 124.0,
                                16.0,
                                if low { pal.danger } else { pal.text_secondary },
                            );

                            let pct_str = if dev.charging {
                                format!("⚡ {}%", dev.battery_percent)
                            } else {
                                format!("{}%", dev.battery_percent)
                            };
                            draw_text(
                                dc,
                                &pct_str,
                                &engine.fonts.value_right,
                                card.x + card.w - 72.0,
                                card.y + 11.0,
                                60.0,
                                18.0,
                                if low { pal.danger } else { pal.text_primary },
                            );
                            let bar_w = 56.0f32;
                            let bar_x = card.x + card.w - 68.0;
                            let bar_y = card.y + 36.0;
                            fill_round_rect(dc, bar_x, bar_y, bar_w, 4.0, 2.0, pal.switch_off);
                            let fill_w = (bar_w * (dev.battery_percent as f32 / 100.0)).max(3.0);
                            fill_round_rect(dc, bar_x, bar_y, fill_w, 4.0, 2.0, bar_col);
                        }
                        cy += 64.0;
                    }
                }

                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(dc, wf, clip_top, view_h, *qst.scroll_y, *qst.content_h, &pal);

                let fy = hf - 42.0;
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let id_more = QsControlId::PeripheralsMoreSettings;
                let st_more = qst.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 64.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.open_bt_settings,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 12.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                qst.ui.push_hit(id_more, r_more, Some(QsAction::OpenWinBtSettings), false);

                let id_scan = QsControlId::PeripheralsRefresh;
                let st_scan = qst.ui.ctrl_state(&id_scan);
                let r_scan = HitRect::new(wf - 44.0 + slide_dx, fy + 6.0, 30.0, 30.0);
                Self::draw_subtle_btn(dc, r_scan, 4.0, &pal, st_scan);
                let rot_deg = if sys.peripherals_scanning {
                    (anim_phase * 390.0) % 360.0
                } else {
                    0.0
                };
                draw_rotating_text(
                    dc,
                    "\u{E72C}",
                    &engine.fonts.icon_md,
                    r_scan.x,
                    r_scan.y,
                    r_scan.w,
                    r_scan.h,
                    rot_deg,
                    if sys.peripherals_scanning {
                        pal.accent
                    } else {
                        pal.text_primary
                    },
                );
                qst.ui.push_hit(id_scan, r_scan, Some(QsAction::RefreshPeripherals), false);
    }
}
