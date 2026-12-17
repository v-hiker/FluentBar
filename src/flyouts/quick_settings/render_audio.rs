use super::*;

impl QuickSettingsFlyout {
    pub(super) fn render_audio_page(env: &QsRenderEnv<'_>, qst: &mut QsPageMut<'_>, mut y: f32) {
        let QsRenderEnv { dc, engine, cfg: _, sys, pal, s, lang, dark, wf, hf, anim_phase, slide_dx } = *env;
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
                    s.audio_outputs_title,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    wf - 80.0,
                    30.0,
                    pal.text_primary,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                if sys.bt_devices.iter().any(|d| d.is_audio && d.busy) {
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

                // Segmented category tabs: Output / Input / App Mixer
                let zh = lang == Lang::ZhCn;
                let tab_outer = HitRect::new(14.0 + slide_dx, y + 2.0, wf - 28.0, 32.0);
                let tab_pad = 3.0f32;
                let tab_w = (tab_outer.w - tab_pad * 2.0) / 3.0;
                let active_idx = match qst.audio_tab {
                    AudioSubTab::Output => 0usize,
                    AudioSubTab::Input => 1usize,
                    AudioSubTab::Apps => 2usize,
                };
                let tab_defs = [
                    (AudioSubTab::Output, if zh { "输出" } else { "Output" }),
                    (AudioSubTab::Input, if zh { "输入" } else { "Input" }),
                    (
                        AudioSubTab::Apps,
                        if zh { "应用混音" } else { "Apps" },
                    ),
                ];
                let hovered_seg = (0..3).find_map(|ti| {
                    let st = qst.ui.ctrl_state(&QsControlId::AudioTab(ti as u8));
                    (ti != active_idx && st != ControlVisualState::Rest).then(|| {
                        HitRect::new(
                            tab_outer.x + tab_pad + ti as f32 * tab_w,
                            tab_outer.y + tab_pad,
                            tab_w,
                            tab_outer.h - tab_pad * 2.0,
                        )
                    })
                });
                crate::flyouts::ui::draw_segmented_track(
                    dc.dc,
                    tab_outer,
                    tab_outer.x + tab_pad + active_idx as f32 * tab_w,
                    tab_w,
                    hovered_seg,
                    &pal,
                    dark,
                );
                for (ti, (tab_val, tab_lbl)) in tab_defs.into_iter().enumerate() {
                    let seg_r = HitRect::new(
                        tab_outer.x + tab_pad + ti as f32 * tab_w,
                        tab_outer.y + tab_pad,
                        tab_w,
                        tab_outer.h - tab_pad * 2.0,
                    );
                    let active = ti == active_idx;
                    let disp_lbl = if tab_val == AudioSubTab::Apps && !sys.app_sessions.is_empty() {
                        if zh {
                            format!("应用 ({})", sys.app_sessions.len())
                        } else {
                            format!("Apps ({})", sys.app_sessions.len())
                        }
                    } else {
                        tab_lbl.to_string()
                    };
                    crate::flyouts::ui::draw_segmented_tab_label(
                        dc.dc,
                        engine,
                        seg_r,
                        &disp_lbl,
                        active,
                        &pal,
                    );
                    qst.ui.push_hit(
                        QsControlId::AudioTab(ti as u8),
                        seg_r,
                        Some(QsAction::SetAudioTab(tab_val)),
                        false,
                    );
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

                let has_inputs = !sys.audio_inputs.is_empty() || sys.input_available;
                let saved_sec_h = 40.0
                    + if qst.saved_audio_expanded {
                        if sys.saved_app_audio.is_empty() {
                            36.0
                        } else {
                            sys.saved_app_audio.len() as f32 * 56.0
                        }
                    } else {
                        0.0
                    };
                let pre_audio_h = match qst.audio_tab {
                    AudioSubTab::Output => {
                        56.0 + if sys.audio_outputs.is_empty() {
                            36.0
                        } else {
                            sys.audio_outputs.len() as f32 * 44.0
                        }
                    }
                    AudioSubTab::Input => {
                        if has_inputs {
                            56.0 + sys.audio_inputs.len() as f32 * 44.0
                        } else {
                            64.0
                        }
                    }
                    AudioSubTab::Apps => {
                        (if sys.app_sessions.is_empty() {
                            36.0
                        } else {
                            sys.app_sessions.len() as f32 * 56.0
                        }) + saved_sec_h
                    }
                };
                *qst.content_h = pre_audio_h;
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

                if qst.audio_tab == AudioSubTab::Output {
                    // Master Volume card directly above output devices
                    {
                        let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 50.0);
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
                            fill_round_rect(
                                dc,
                                card.x + 3.0,
                                card.y + 13.0,
                                3.0,
                                24.0,
                                1.5,
                                if sys.master_muted {
                                    pal.text_secondary.with_alpha(0.5)
                                } else {
                                    pal.accent
                                },
                            );

                            let default_dev_name = sys
                                .audio_outputs
                                .iter()
                                .find(|d| d.is_default)
                                .map(|d| d.name.as_str())
                                .unwrap_or("");
                            let master_title = if default_dev_name.is_empty() {
                                s.audio_master_volume.to_string()
                            } else {
                                format!("{} · {}", s.audio_master_volume, default_dev_name)
                            };
                            draw_text(
                                dc,
                                "\u{E7F3}",
                                &engine.fonts.icon_md,
                                card.x + 8.0,
                                card.y + 11.0,
                                24.0,
                                28.0,
                                if sys.master_muted {
                                    pal.text_secondary
                                } else {
                                    pal.accent
                                },
                            );
                            draw_text(
                                dc,
                                &master_title,
                                &engine.fonts.caption,
                                card.x + 37.0,
                                card.y + 4.0,
                                (card.w - 47.0).max(40.0),
                                16.0,
                                pal.text_primary,
                            );

                            let id_mm = QsControlId::AudioSubMasterMute;
                            let st_mm = qst.ui.ctrl_state(&id_mm);
                            let r_mm = HitRect::new(card.x + 35.0, card.y + 21.0, 24.0, 24.0);
                            Self::draw_subtle_btn(dc, r_mm, 4.0, &pal, st_mm);
                            draw_text(
                                dc,
                                crate::render::volume_level_glyph(sys.master_volume, sys.master_muted),
                                &engine.fonts.icon_sm,
                                r_mm.x,
                                r_mm.y,
                                r_mm.w,
                                r_mm.h,
                                pal.text_primary,
                            );
                            Self::push_clipped_hit(
                                &mut qst.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_mm,
                                r_mm,
                                Some(QsAction::ToggleMute),
                                false,
                            );

                            let id_msl = QsControlId::AudioSubMasterVolSlider;
                            let st_msl = qst.ui.ctrl_state(&id_msl);
                            let r_msl = HitRect::new(card.x + 62.0, card.y + 21.0, card.w - 108.0, 24.0);
                            let raw_mf = if sys.master_muted {
                                0.0
                            } else {
                                sys.master_volume
                            };
                            let mf = Self::resolve_slider_frac(
                                &qst.active_slider,
                                &qst.ui.dragging_slider_id,
                                qst.drag_settle_until,
                                &QsAction::SetMasterVol,
                                raw_mf,
                            );
                            draw_fluent_slider(dc, r_msl.x, r_msl.y, r_msl.w, r_msl.h, mf, &pal, st_msl);
                            Self::push_clipped_hit(
                                &mut qst.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_msl,
                                r_msl,
                                Some(QsAction::SetMasterVol),
                                true,
                            );

                            let m_pct = format!("{}%", (mf * 100.0).round() as i32);
                            let m_pct_col = if matches!(
                                st_msl,
                                ControlVisualState::Dragging | ControlVisualState::Pressed
                            ) {
                                pal.accent
                            } else {
                                pal.text_secondary
                            };
                            draw_text(
                                dc,
                                &m_pct,
                                &engine.fonts.value_right,
                                card.x + card.w - 44.0,
                                card.y + 23.0,
                                36.0,
                                20.0,
                                m_pct_col,
                            );
                        }
                        cy += 56.0;
                    }

                    for ep in &sys.audio_outputs {
                        let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 38.0);
                        if card.y + card.h >= clip_top && card.y <= clip_bottom {
                            let id_ep = QsControlId::AudioOutput(ep.id.clone());
                            let st_ep = qst.ui.ctrl_state(&id_ep);
                            let row_hov = st_ep != ControlVisualState::Rest;
                            let (bg, bd) = if ep.is_default {
                                crate::flyouts::ui::selection_surface(&pal, dark, row_hov)
                            } else {
                                (
                                    crate::flyouts::ui::card_fill(
                                        &pal,
                                        dark,
                                        st_ep == ControlVisualState::Hover,
                                        st_ep == ControlVisualState::Pressed,
                                    ),
                                    crate::flyouts::ui::card_border(&pal, dark, row_hov),
                                )
                            };
                            fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, bg);
                            stroke_round_rect(
                                dc,
                                card.x + 0.5,
                                card.y + 0.5,
                                card.w - 1.0,
                                card.h - 1.0,
                                8.0,
                                1.0,
                                bd,
                            );
                            if ep.is_default {
                                fill_round_rect(
                                    dc,
                                    card.x + 3.0,
                                    card.y + 10.0,
                                    3.0,
                                    18.0,
                                    1.5,
                                    pal.accent,
                                );
                            }
                            let dev_glyph = audio_device_glyph(&ep.name);
                            draw_text(
                                dc,
                                dev_glyph,
                                &engine.fonts.icon_md,
                                card.x + 10.0,
                                card.y + 3.0,
                                26.0,
                                32.0,
                                if ep.is_default {
                                    pal.accent
                                } else {
                                    pal.text_secondary
                                },
                            );
                            draw_text_clipped(
                                dc.dc,
                                &ep.name,
                                &engine.fonts.body,
                                card.x + 40.0,
                                card.y + 8.0,
                                card.w - 72.0,
                                22.0,
                                pal.text_primary,
                            );
                            if ep.is_default {
                                draw_text(
                                    dc,
                                    "\u{E73E}",
                                    &engine.fonts.icon_sm,
                                    card.x + card.w - 28.0,
                                    card.y + 3.0,
                                    22.0,
                                    32.0,
                                    pal.accent,
                                );
                            }
                            Self::push_clipped_hit(
                                &mut qst.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_ep,
                                card,
                                Some(QsAction::SetDefaultAudio(ep.id.clone(), false)),
                                false,
                            );
                        }
                        cy += 44.0;
                    }
                } else if qst.audio_tab == AudioSubTab::Apps {

                if sys.app_sessions.is_empty() {
                    if cy + 26.0 >= clip_top && cy <= clip_bottom {
                        draw_text(
                            dc,
                            s.no_active_sessions,
                            &engine.fonts.body,
                            18.0 + slide_dx,
                            cy + 6.0,
                            wf - 36.0,
                            26.0,
                            pal.text_secondary,
                        );
                    }
                    cy += 36.0;
                } else {
                    for sess in &sys.app_sessions {
                        let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 50.0);
                        if card.y + card.h >= clip_top && card.y <= clip_bottom {
                            let (ep_vol, ep_muted) = if sess.is_default_device {
                                (sys.master_volume, sys.master_muted)
                            } else {
                                (sess.device_volume, sess.device_muted)
                            };
                            let (raw_vf, icon_muted, silenced_by_master) =
                                crate::services::audio::resolve_app_mixer_display(
                                    sess.volume,
                                    sess.muted,
                                    ep_vol,
                                    ep_muted,
                                );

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

                            let icon_key = if !sess.exe_path.is_empty() {
                                sess.exe_path.as_str()
                            } else {
                                sess.id.as_str()
                            };
                            if let Some(bmp) = qst.icons.get_or_extract(dc.dc, icon_key, &sess.exe_path, 0) {
                                draw_bitmap(
                                    dc.dc,
                                    &bmp,
                                    D2D_RECT_F {
                                        left: card.x + 8.0,
                                        top: card.y + 14.0,
                                        right: card.x + 30.0,
                                        bottom: card.y + 36.0,
                                    },
                                );
                            } else {
                                draw_text(
                                    dc,
                                    "\u{E767}",
                                    &engine.fonts.icon_md,
                                    card.x + 6.0,
                                    card.y + 11.0,
                                    26.0,
                                    28.0,
                                    pal.text_secondary,
                                );
                            }

                            let name_x = if sess.is_active {
                                fill_round_rect(
                                    dc,
                                    card.x + 37.0,
                                    card.y + 10.0,
                                    5.0,
                                    5.0,
                                    2.5,
                                    if icon_muted {
                                        pal.text_secondary.with_alpha(0.5)
                                    } else {
                                        pal.accent
                                    },
                                );
                                card.x + 46.0
                            } else {
                                card.x + 37.0
                            };
                            let mut label = sess.name.clone();
                            if !sess.is_default_device && !sess.device_name.is_empty() {
                                label.push_str(" · ");
                                label.push_str(&sess.device_name);
                            }
                            if silenced_by_master {
                                label.push_str(" · ");
                                label.push_str(s.audio_muted_by_master);
                            }
                            let name_w = (card.x + card.w - 10.0 - name_x).max(40.0);
                            draw_text(
                                dc,
                                &label,
                                &engine.fonts.caption,
                                name_x,
                                card.y + 4.0,
                                name_w,
                                16.0,
                                if silenced_by_master {
                                    pal.text_secondary
                                } else {
                                    pal.text_primary
                                },
                            );

                            let id_m = QsControlId::AppMute(sess.id.clone());
                            let st_m = qst.ui.ctrl_state(&id_m);
                            let r_m = HitRect::new(card.x + 35.0, card.y + 21.0, 24.0, 24.0);
                            Self::draw_subtle_btn(dc, r_m, 4.0, &pal, st_m);
                            draw_text(
                                dc,
                                if icon_muted { "\u{E74F}" } else { "\u{E767}" },
                                &engine.fonts.icon_sm,
                                r_m.x,
                                r_m.y,
                                r_m.w,
                                r_m.h,
                                if silenced_by_master {
                                    pal.text_secondary
                                } else {
                                    pal.text_primary
                                },
                            );
                            Self::push_clipped_hit(
                                &mut qst.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_m,
                                r_m,
                                Some(QsAction::ToggleAppMute(sess.id.clone())),
                                false,
                            );

                            let id_sl = QsControlId::AppVolSlider(sess.id.clone());
                            let st_sl = qst.ui.ctrl_state(&id_sl);
                            let r_sl = HitRect::new(
                                card.x + 62.0,
                                card.y + 21.0,
                                card.w - 108.0,
                                24.0,
                            );
                            let app_act = QsAction::SetAppVol(sess.id.clone());
                            let vf = Self::resolve_slider_frac(
                                &qst.active_slider,
                                &qst.ui.dragging_slider_id,
                                qst.drag_settle_until,
                                &app_act,
                                raw_vf,
                            );
                            let mut sl_pal = *pal;
                            if silenced_by_master {
                                sl_pal.accent = pal.text_secondary.with_alpha(0.45);
                            }
                            draw_fluent_slider(dc, r_sl.x, r_sl.y, r_sl.w, r_sl.h, vf, &sl_pal, st_sl);
                            Self::push_clipped_hit(
                                &mut qst.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_sl,
                                r_sl,
                                Some(app_act),
                                true,
                            );

                            let pct = format!("{}%", (vf * 100.0).round() as i32);
                            let pct_col = if silenced_by_master {
                                pal.text_secondary.with_alpha(0.75)
                            } else if matches!(
                                st_sl,
                                ControlVisualState::Dragging | ControlVisualState::Pressed
                            ) {
                                pal.accent
                            } else {
                                pal.text_secondary
                            };
                            draw_text(
                                dc,
                                &pct,
                                &engine.fonts.value_right,
                                card.x + card.w - 44.0,
                                card.y + 23.0,
                                36.0,
                                20.0,
                                pct_col,
                            );
                        }
                        cy += 56.0;
                    }
                }

                // Default-collapsed section for previously adjusted (currently inactive) apps
                {
                    let zh = lang == Lang::ZhCn;
                    let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 34.0);
                    if card.y + card.h >= clip_top && card.y <= clip_bottom {
                        let id_tog = QsControlId::SavedAppAudioToggle;
                        let st_tog = qst.ui.ctrl_state(&id_tog);
                        let bg = if st_tog == ControlVisualState::Pressed {
                            pal.card_active
                        } else if st_tog == ControlVisualState::Hover {
                            pal.card_hover
                        } else {
                            pal.card_bg
                        };
                        fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, bg);
                        stroke_round_rect(
                            dc,
                            card.x + 0.5,
                            card.y + 0.5,
                            card.w - 1.0,
                            card.h - 1.0,
                            8.0,
                            1.0,
                            if st_tog != ControlVisualState::Rest {
                                pal.border.with_alpha((pal.border.a * 1.9).clamp(0.18, 0.45))
                            } else {
                                pal.border
                            },
                        );
                        draw_text(
                            dc,
                            "\u{E81C}",
                            &engine.fonts.icon_sm,
                            card.x + 10.0,
                            card.y + 1.0,
                            20.0,
                            32.0,
                            pal.text_secondary,
                        );
                        let hdr_title = if zh {
                            "已调整应用（未占用）"
                        } else {
                            "Adjusted apps (inactive)"
                        };
                        draw_text(
                            dc,
                            hdr_title,
                            &engine.fonts.body,
                            card.x + 34.0,
                            card.y,
                            (card.w - 98.0).max(60.0),
                            card.h,
                            pal.text_primary,
                        );
                        let count_txt = format!("{}", sys.saved_app_audio.len());
                        let badge_w = if count_txt.len() >= 2 { 28.0 } else { 22.0 };
                        let badge = HitRect::new(card.x + card.w - 30.0 - badge_w, card.y + 8.0, badge_w, 18.0);
                        let has_pending = sys.saved_app_audio.iter().any(|e| e.pending_apply);
                        fill_round_rect(dc, badge.x, badge.y, badge.w, badge.h, 9.0, pal.pill_bg);
                        if has_pending {
                            stroke_round_rect(
                                dc,
                                badge.x + 0.5,
                                badge.y + 0.5,
                                badge.w - 1.0,
                                badge.h - 1.0,
                                9.0,
                                1.0,
                                pal.accent.with_alpha(0.65),
                            );
                        }
                        draw_text(
                            dc,
                            &count_txt,
                            &engine.fonts.caption_center,
                            badge.x,
                            badge.y,
                            badge.w,
                            badge.h,
                            if has_pending { pal.accent } else { pal.text_secondary },
                        );
                        dc.draw_animated_chevron(
                            card.x + card.w - 16.0,
                            card.y + card.h * 0.5,
                            8.5,
                            1.3,
                            qst.saved_audio_spring.value * 180.0,
                            pal.text_secondary,
                        );
                        Self::push_clipped_hit(
                            &mut qst.ui.hits,
                            clip_top,
                            clip_bottom,
                            id_tog,
                            card,
                            Some(QsAction::ToggleSavedAppAudio),
                            false,
                        );
                    }
                    cy += 40.0;

                    if qst.saved_audio_expanded {
                        if sys.saved_app_audio.is_empty() {
                            if cy + 26.0 >= clip_top && cy <= clip_bottom {
                                draw_text(
                                    dc,
                                    if zh {
                                        "暂无未占用的已调整应用"
                                    } else {
                                        "No inactive adjusted apps yet"
                                    },
                                    &engine.fonts.caption,
                                    18.0 + slide_dx,
                                    cy + 6.0,
                                    wf - 36.0,
                                    24.0,
                                    pal.text_secondary,
                                );
                            }
                            cy += 36.0;
                        } else {
                            for saved in &sys.saved_app_audio {
                                let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 50.0);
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

                                    if let Some(bmp) = qst.icons.get_or_extract(
                                        dc.dc,
                                        &saved.exe_path,
                                        &saved.exe_path,
                                        0,
                                    ) {
                                        draw_bitmap(
                                            dc.dc,
                                            &bmp,
                                            D2D_RECT_F {
                                                left: card.x + 8.0,
                                                top: card.y + 14.0,
                                                right: card.x + 30.0,
                                                bottom: card.y + 36.0,
                                            },
                                        );
                                    } else {
                                        draw_text(
                                            dc,
                                            "\u{E767}",
                                            &engine.fonts.icon_md,
                                            card.x + 6.0,
                                            card.y + 11.0,
                                            26.0,
                                            28.0,
                                            pal.text_secondary,
                                        );
                                    }

                                    let name_x = if saved.pending_apply {
                                        fill_round_rect(
                                            dc,
                                            card.x + 37.0,
                                            card.y + 10.0,
                                            5.0,
                                            5.0,
                                            2.5,
                                            pal.accent,
                                        );
                                        card.x + 46.0
                                    } else {
                                        card.x + 37.0
                                    };
                                    let label = if saved.pending_apply {
                                        if zh {
                                            format!("{} · 待生效", saved.name)
                                        } else {
                                            format!("{} · Pending", saved.name)
                                        }
                                    } else {
                                        saved.name.clone()
                                    };
                                    let name_w = (card.x + card.w - 28.0 - name_x).max(40.0);
                                    draw_text(
                                        dc,
                                        &label,
                                        &engine.fonts.caption,
                                        name_x,
                                        card.y + 4.0,
                                        name_w,
                                        16.0,
                                        pal.text_primary,
                                    );

                                    let id_rm = QsControlId::SavedAppRemove(saved.app_key.clone());
                                    let st_rm = qst.ui.ctrl_state(&id_rm);
                                    let r_rm = HitRect::new(card.x + card.w - 24.0, card.y + 2.0, 18.0, 18.0);
                                    Self::draw_subtle_btn(dc, r_rm, 4.0, &pal, st_rm);
                                    draw_text(
                                        dc,
                                        "\u{E711}",
                                        &engine.fonts.icon_xs,
                                        r_rm.x,
                                        r_rm.y,
                                        r_rm.w,
                                        r_rm.h,
                                        if st_rm != ControlVisualState::Rest {
                                            pal.text_primary
                                        } else {
                                            pal.text_secondary
                                        },
                                    );
                                    Self::push_clipped_hit(
                                        &mut qst.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_rm,
                                        r_rm,
                                        Some(QsAction::RemoveSavedAppAudio(saved.app_key.clone())),
                                        false,
                                    );

                                    let id_m = QsControlId::SavedAppMute(saved.app_key.clone());
                                    let st_m = qst.ui.ctrl_state(&id_m);
                                    let r_m = HitRect::new(card.x + 35.0, card.y + 21.0, 24.0, 24.0);
                                    Self::draw_subtle_btn(dc, r_m, 4.0, &pal, st_m);
                                    draw_text(
                                        dc,
                                        if saved.muted { "\u{E74F}" } else { "\u{E767}" },
                                        &engine.fonts.icon_sm,
                                        r_m.x,
                                        r_m.y,
                                        r_m.w,
                                        r_m.h,
                                        pal.text_primary,
                                    );
                                    Self::push_clipped_hit(
                                        &mut qst.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_m,
                                        r_m,
                                        Some(QsAction::ToggleSavedAppMute(saved.app_key.clone())),
                                        false,
                                    );

                                    let id_sl = QsControlId::SavedAppVolSlider(saved.app_key.clone());
                                    let st_sl = qst.ui.ctrl_state(&id_sl);
                                    let r_sl = HitRect::new(
                                        card.x + 62.0,
                                        card.y + 21.0,
                                        card.w - 108.0,
                                        24.0,
                                    );
                                    let raw_vf = if saved.muted {
                                        0.0
                                    } else {
                                        saved.volume.clamp(0.0, 1.0)
                                    };
                                    let saved_act = QsAction::SetSavedAppVol(saved.app_key.clone());
                                    let vf = Self::resolve_slider_frac(
                                        &qst.active_slider,
                                        &qst.ui.dragging_slider_id,
                                        qst.drag_settle_until,
                                        &saved_act,
                                        raw_vf,
                                    );
                                    draw_fluent_slider(
                                        dc, r_sl.x, r_sl.y, r_sl.w, r_sl.h, vf, &pal, st_sl,
                                    );
                                    Self::push_clipped_hit(
                                        &mut qst.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_sl,
                                        r_sl,
                                        Some(saved_act),
                                        true,
                                    );

                                    let pct = format!("{}%", (vf * 100.0).round() as i32);
                                    let pct_col = if matches!(
                                        st_sl,
                                        ControlVisualState::Dragging | ControlVisualState::Pressed
                                    ) {
                                        pal.accent
                                    } else {
                                        pal.text_secondary
                                    };
                                    draw_text(
                                        dc,
                                        &pct,
                                        &engine.fonts.value_right,
                                        card.x + card.w - 44.0,
                                        card.y + 23.0,
                                        36.0,
                                        20.0,
                                        pct_col,
                                    );
                                }
                                cy += 56.0;
                            }
                        }
                    }
                }

                } else if qst.audio_tab == AudioSubTab::Input {
                    if !has_inputs {
                        let empty = if zh {
                            "未检测到可用输入设备"
                        } else {
                            "No microphone / input device found"
                        };
                        draw_text(
                            dc,
                            empty,
                            &engine.fonts.body,
                            18.0 + slide_dx,
                            cy + 12.0,
                            wf - 36.0,
                            28.0,
                            pal.text_secondary,
                        );
                        cy += 44.0;
                    } else {
                        let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 50.0);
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
                            fill_round_rect(
                                dc,
                                card.x + 3.0,
                                card.y + 13.0,
                                3.0,
                                24.0,
                                1.5,
                                if sys.input_muted {
                                    pal.text_secondary.with_alpha(0.5)
                                } else {
                                    pal.accent
                                },
                            );
                            let default_in_name = sys
                                .audio_inputs
                                .iter()
                                .find(|e| e.is_default)
                                .map(|e| e.name.as_str())
                                .unwrap_or("");
                            let in_title = if default_in_name.is_empty() {
                                if zh { "麦克风音量".to_string() } else { "Microphone volume".to_string() }
                            } else {
                                format!("{} · {}", if zh { "麦克风" } else { "Mic" }, default_in_name)
                            };
                            draw_text(
                                dc,
                                "\u{E720}",
                                &engine.fonts.icon_md,
                                card.x + 6.0,
                                card.y + 11.0,
                                26.0,
                                28.0,
                                if sys.input_muted {
                                    pal.text_secondary
                                } else {
                                    pal.accent
                                },
                            );
                            draw_text(
                                dc,
                                &in_title,
                                &engine.fonts.caption,
                                card.x + 37.0,
                                card.y + 4.0,
                                (card.w - 47.0).max(40.0),
                                16.0,
                                pal.text_primary,
                            );

                            let id_im = QsControlId::InputMute;
                            let st_im = qst.ui.ctrl_state(&id_im);
                            let r_im = HitRect::new(card.x + 35.0, card.y + 21.0, 24.0, 24.0);
                            Self::draw_subtle_btn(dc, r_im, 4.0, &pal, st_im);
                            draw_text(
                                dc,
                                if sys.input_muted { "\u{F781}" } else { "\u{E720}" },
                                &engine.fonts.icon_sm,
                                r_im.x,
                                r_im.y,
                                r_im.w,
                                r_im.h,
                                if sys.input_muted { pal.text_secondary } else { pal.text_primary },
                            );
                            Self::push_clipped_hit(
                                &mut qst.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_im,
                                r_im,
                                Some(QsAction::ToggleInputMute),
                                false,
                            );

                            let id_isl = QsControlId::InputVolSlider;
                            let st_isl = qst.ui.ctrl_state(&id_isl);
                            let r_isl = HitRect::new(card.x + 62.0, card.y + 21.0, card.w - 108.0, 24.0);
                            let raw_if = if sys.input_muted { 0.0 } else { sys.input_volume };
                            let ivf = Self::resolve_slider_frac(
                                &qst.active_slider,
                                &qst.ui.dragging_slider_id,
                                qst.drag_settle_until,
                                &QsAction::SetInputVol,
                                raw_if,
                            );
                            draw_fluent_slider(dc, r_isl.x, r_isl.y, r_isl.w, r_isl.h, ivf, &pal, st_isl);
                            Self::push_clipped_hit(
                                &mut qst.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_isl,
                                r_isl,
                                Some(QsAction::SetInputVol),
                                true,
                            );

                            let i_pct = format!("{}%", (ivf * 100.0).round() as i32);
                            let i_pct_col = if matches!(
                                st_isl,
                                ControlVisualState::Dragging | ControlVisualState::Pressed
                            ) {
                                pal.accent
                            } else {
                                pal.text_secondary
                            };
                            draw_text(
                                dc,
                                &i_pct,
                                &engine.fonts.value_right,
                                card.x + card.w - 44.0,
                                card.y + 23.0,
                                36.0,
                                20.0,
                                i_pct_col,
                            );
                        }
                        cy += 56.0;

                        for ep in &sys.audio_inputs {
                            let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 38.0);
                            if card.y + card.h >= clip_top && card.y <= clip_bottom {
                                let id_ep = QsControlId::AudioInput(ep.id.clone());
                                let st_ep = qst.ui.ctrl_state(&id_ep);
                                let row_hov = st_ep != ControlVisualState::Rest;
                                let (bg, bd) = if ep.is_default {
                                    crate::flyouts::ui::selection_surface(&pal, dark, row_hov)
                                } else {
                                    (
                                        crate::flyouts::ui::card_fill(
                                            &pal,
                                            dark,
                                            st_ep == ControlVisualState::Hover,
                                            st_ep == ControlVisualState::Pressed,
                                        ),
                                        crate::flyouts::ui::card_border(&pal, dark, row_hov),
                                    )
                                };
                                fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, bg);
                                stroke_round_rect(
                                    dc,
                                    card.x + 0.5,
                                    card.y + 0.5,
                                    card.w - 1.0,
                                    card.h - 1.0,
                                    8.0,
                                    1.0,
                                    bd,
                                );
                                if ep.is_default {
                                    fill_round_rect(
                                        dc,
                                        card.x + 3.0,
                                        card.y + 10.0,
                                        3.0,
                                        18.0,
                                        1.5,
                                        pal.accent,
                                    );
                                }
                                draw_text(
                                    dc,
                                    "\u{E720}",
                                    &engine.fonts.icon_md,
                                    card.x + 10.0,
                                    card.y + 3.0,
                                    26.0,
                                    32.0,
                                    if ep.is_default {
                                        pal.accent
                                    } else {
                                        pal.text_secondary
                                    },
                                );
                                draw_text_clipped(
                                    dc.dc,
                                    &ep.name,
                                    &engine.fonts.body,
                                    card.x + 40.0,
                                    card.y + 8.0,
                                    card.w - 72.0,
                                    22.0,
                                    pal.text_primary,
                                );
                                if ep.is_default {
                                    draw_text(
                                        dc,
                                        "\u{E73E}",
                                        &engine.fonts.icon_sm,
                                        card.x + card.w - 28.0,
                                        card.y + 3.0,
                                        22.0,
                                        32.0,
                                        pal.accent,
                                    );
                                }
                                Self::push_clipped_hit(
                                    &mut qst.ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    id_ep,
                                    card,
                                    Some(QsAction::SetDefaultAudio(ep.id.clone(), true)),
                                    false,
                                );
                            }
                            cy += 44.0;
                        }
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
                let id_more = QsControlId::AudioMoreSettings;
                let st_more = qst.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 64.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.audio_more_settings,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 12.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                qst.ui.push_hit(
                    id_more,
                    r_more,
                    Some(QsAction::OpenWinUri("ms-settings:apps-volume")),
                    false,
                );

                let id_ref = QsControlId::AudioRefresh;
                let st_ref = qst.ui.ctrl_state(&id_ref);
                let r_ref = HitRect::new(wf - 44.0 + slide_dx, fy + 6.0, 30.0, 30.0);
                Self::draw_subtle_btn(dc, r_ref, 4.0, &pal, st_ref);
                draw_text(
                    dc,
                    "\u{E72C}",
                    &engine.fonts.icon_md,
                    r_ref.x,
                    r_ref.y,
                    r_ref.w,
                    r_ref.h,
                    pal.text_primary,
                );
                qst.ui.push_hit(id_ref, r_ref, Some(QsAction::RefreshAudio), false);
    }
}
