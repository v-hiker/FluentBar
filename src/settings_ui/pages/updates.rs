use super::super::*;

impl SettingsWindow {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::settings_ui) fn draw_updates_page(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        lang: Lang,
        update_status: &UpdateStatus,
        hovered: Option<usize>,
        pressed: Option<usize>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let install_st = current_install_status();
        let kind_lbl = match (install_st.kind, lang) {
            (InstallKind::Installed, Lang::ZhCn) => "安装版",
            (InstallKind::Portable, Lang::ZhCn) => "便携版",
            (InstallKind::Installed, _) => "Installed",
            (InstallKind::Portable, _) => "Portable",
        };
        let ch_lbl = match cfg.update_channel {
            UpdateChannel::Stable => s.upd_channel_stable,
            UpdateChannel::Beta => s.upd_channel_beta,
        };
        let line1 = if lang == Lang::ZhCn {
            format!("当前版本 {CURRENT_VERSION} · {kind_lbl} · {ch_lbl}")
        } else {
            format!("Current version {CURRENT_VERSION} · {kind_lbl} · {ch_lbl}")
        };
        let mut progress_ratio: Option<f32> = None;
        let (st_title, line2, btn_lbl, btn_act, primary_accent, is_err) = match update_status {
            UpdateStatus::NotConfigured | UpdateStatus::Idle => (
                s.upd_status_uptodate.to_string(),
                if lang == Lang::ZhCn {
                    format!("准备就绪，来源 GitHub ({})。", resolve_update_repo(&cfg.github_repo))
                } else {
                    format!("Ready to check GitHub ({}).", resolve_update_repo(&cfg.github_repo))
                },
                s.upd_btn_check,
                Some(SettingAct::CheckUpdatesNow),
                false,
                false,
            ),
            UpdateStatus::Checking => (
                s.upd_status_checking.to_string(),
                if lang == Lang::ZhCn {
                    format!("正在查询 GitHub ({})…", resolve_update_repo(&cfg.github_repo))
                } else {
                    format!("Querying GitHub ({})…", resolve_update_repo(&cfg.github_repo))
                },
                s.upd_btn_checking,
                None,
                false,
                false,
            ),
            UpdateStatus::UpToDate {
                checked_at,
                source,
                ..
            } => (
                s.upd_status_uptodate.to_string(),
                if lang == Lang::ZhCn {
                    format!("上次检查：{checked_at}，来自 {source}。")
                } else {
                    format!("Last checked: {checked_at}, from {source}.")
                },
                s.upd_btn_check,
                Some(SettingAct::CheckUpdatesNow),
                false,
                false,
            ),
            UpdateStatus::Available {
                info,
                checked_at,
                source,
            } => {
                let can_inapp = !info.asset_download_url.is_empty()
                    && info.asset_name.to_ascii_lowercase().ends_with(".exe");
                let raw_dl = if !info.asset_download_url.is_empty() {
                    info.asset_download_url.as_str()
                } else {
                    info.html_url.as_str()
                };
                let dl_url = build_download_url(raw_dl, cfg.update_route, &cfg.update_proxy);
                let size_hint = if info.asset_size > 0 {
                    format!(" · {}", format_byte_size(info.asset_size))
                } else {
                    String::new()
                };
                (
                    format!("{} · {}", s.upd_status_available, info.tag_name),
                    if lang == Lang::ZhCn {
                        format!("上次检查：{checked_at}，来自 {source}{size_hint}。")
                    } else {
                        format!("Last checked: {checked_at}, from {source}{size_hint}.")
                    },
                    if can_inapp { s.upd_btn_download_inapp } else { s.upd_btn_download },
                    Some(if can_inapp {
                        SettingAct::DownloadUpdate
                    } else {
                        SettingAct::OpenUpdateDownload(dl_url)
                    }),
                    true,
                    false,
                )
            }
            UpdateStatus::Downloading {
                info,
                received,
                total,
                source,
            } => {
                let ratio = if *total > 0 {
                    (*received as f32 / *total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                progress_ratio = Some(ratio);
                let title = if *total > 0 {
                    let pct = (ratio * 100.0).floor() as u32;
                    format!("{} {} ({pct}%)", s.upd_status_downloading, info.tag_name)
                } else {
                    format!("{} {}…", s.upd_status_downloading, info.tag_name)
                };
                let l2 = if *total > 0 {
                    if lang == Lang::ZhCn {
                        format!("{} / {} · 来源 {source}", format_byte_size(*received), format_byte_size(*total))
                    } else {
                        format!("{} / {} · from {source}", format_byte_size(*received), format_byte_size(*total))
                    }
                } else if lang == Lang::ZhCn {
                    format!("已下载 {} · 来源 {source}", format_byte_size(*received))
                } else {
                    format!("Downloaded {} · from {source}", format_byte_size(*received))
                };
                (
                    title,
                    l2,
                    s.upd_btn_cancel_download,
                    Some(SettingAct::CancelUpdateDownload),
                    false,
                    false,
                )
            }
            UpdateStatus::Ready {
                info,
                size,
                source,
                ..
            } => {
                let is_inst = is_installer_asset_name(&info.asset_name);
                let msg = if is_inst {
                    if lang == Lang::ZhCn {
                        format!(
                            "已完成 SHA-256 校验（{} · {source}），重启后将通过安装程序原地升级并自动恢复运行。",
                            format_byte_size(*size)
                        )
                    } else {
                        format!(
                            "SHA-256 verified ({} · {source}); restart to upgrade in place via the installer.",
                            format_byte_size(*size)
                        )
                    }
                } else if lang == Lang::ZhCn {
                    format!(
                        "已完成 SHA-256 校验（{} · {source}），重启即可替换并启动新版本。",
                        format_byte_size(*size)
                    )
                } else {
                    format!(
                        "SHA-256 verified ({} · {source}); ready to replace & relaunch.",
                        format_byte_size(*size)
                    )
                };
                (
                    format!("{} · {}", s.upd_status_ready, info.tag_name),
                    msg,
                    s.upd_btn_restart_install,
                    Some(SettingAct::InstallStagedUpdate),
                    true,
                    false,
                )
            }
            UpdateStatus::Installing { version } => (
                format!("{} · {version}", s.upd_status_installing),
                if lang == Lang::ZhCn {
                    "正在校验并切换至新版本，请稍候…".to_string()
                } else {
                    "Verifying and switching to the new version…".to_string()
                },
                s.upd_btn_installing,
                None,
                false,
                false,
            ),
            UpdateStatus::Error {
                message,
                checked_at,
            } => (
                s.upd_status_error.to_string(),
                if checked_at.is_empty() {
                    message.clone()
                } else if lang == Lang::ZhCn {
                    format!("上次检查：{checked_at} · {message}")
                } else {
                    format!("Last checked: {checked_at} · {message}")
                },
                s.upd_btn_check,
                Some(SettingAct::CheckUpdatesNow),
                false,
                true,
            ),
        };

        // 1. Version Status Card (Argus-aligned)
        let stack_cta = w < 460.0;
        let cta_w = (engine.measure_text_width(btn_lbl, &engine.fonts.caption_bold_center, 180.0, 24.0)
            + 28.0)
            .clamp(92.0, 160.0);
        let st_text_w = if stack_cta {
            (w - 66.0).max(80.0)
        } else {
            (w - 64.0 - cta_w - 16.0).max(80.0)
        };
        let l1_h = engine
            .measure_text_height(&line1, &engine.fonts.caption_wrap, st_text_w, 60.0)
            .clamp(16.0, 40.0);
        let l2_h = engine
            .measure_text_height(&line2, &engine.fonts.caption_wrap, st_text_w, 90.0)
            .clamp(16.0, 56.0);
        let prog_extra = if progress_ratio.is_some() { 14.0 } else { 0.0 };
        let st_card_h = if stack_cta {
            (14.0 + 22.0 + l1_h + l2_h + prog_extra + 14.0 + 32.0 + 14.0).max(124.0)
        } else {
            (14.0 + 22.0 + l1_h + l2_h + prog_extra + 18.0).max(88.0)
        };
        Self::draw_fluent_card(dc, x, *y, w, st_card_h, fc);
        draw_text(
            dc,
            "\u{E896}",
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            if stack_cta { 56.0 } else { st_card_h },
            fc.ink_secondary,
        );
        draw_text(
            dc,
            &st_title,
            &engine.fonts.body_bold_left,
            x + 48.0,
            *y + 12.0,
            st_text_w,
            22.0,
            fc.ink_primary,
        );
        draw_text(
            dc,
            &line1,
            &engine.fonts.caption_wrap,
            x + 48.0,
            *y + 36.0,
            st_text_w,
            l1_h + 2.0,
            fc.ink_secondary,
        );
        draw_text(
            dc,
            &line2,
            &engine.fonts.caption_wrap,
            x + 48.0,
            *y + 36.0 + l1_h + 2.0,
            st_text_w,
            l2_h + 2.0,
            if is_err { fc.danger } else { fc.ink_secondary },
        );
        if let Some(ratio) = progress_ratio {
            let py = *y + 36.0 + l1_h + 2.0 + l2_h + 6.0;
            let pw = st_text_w.min(320.0).max(80.0);
            fill_round_rect(dc, x + 48.0, py, pw, 4.0, 2.0, fc.pill_bg);
            let fw = (pw * ratio).max(6.0);
            fill_round_rect(dc, x + 48.0, py, fw, 4.0, 2.0, fc.accent);
        }
        let r_cta = if stack_cta {
            HitRect::new(x + 48.0, *y + st_card_h - 44.0, (w - 64.0).max(80.0), 32.0)
        } else {
            HitRect::new(x + w - cta_w - 16.0, *y + (st_card_h - 32.0) * 0.5, cta_w, 32.0)
        };
        let st_cta = if btn_act.is_some() {
            Self::item_state(hits.len(), hovered, pressed, false)
        } else {
            ControlVisualState::Rest
        };
        if primary_accent && btn_act.is_some() {
            let bg = match st_cta {
                ControlVisualState::Hover => Rgba::lerp(fc.accent, Rgba::new(255, 255, 255, 1.0), 0.10),
                ControlVisualState::Pressed => Rgba::lerp(fc.accent, Rgba::new(0, 0, 0, 1.0), 0.12),
                _ => fc.accent,
            };
            fill_round_rect(dc, r_cta.x, r_cta.y, r_cta.w, r_cta.h, 4.0, bg);
            draw_text(
                dc,
                btn_lbl,
                &engine.fonts.caption_bold_center,
                r_cta.x,
                r_cta.y,
                r_cta.w,
                r_cta.h,
                fc.accent_text,
            );
        } else {
            Self::draw_fluent_btn(dc, r_cta, 4.0, fc, st_cta);
            draw_text(
                dc,
                btn_lbl,
                &engine.fonts.caption_bold_center,
                r_cta.x,
                r_cta.y,
                r_cta.w,
                r_cta.h,
                if btn_act.is_some() {
                    fc.ink_primary
                } else {
                    fc.ink_secondary
                },
            );
        }
        if let Some(act) = btn_act {
            Self::push_named_hit(hits, clip, r_cta, act, btn_lbl, Role::Button);
        }
        *y += st_card_h + 8.0;

        if install_st.kind == InstallKind::Portable {
            let releases_url = github_repo_urls_full(&cfg.github_repo).3;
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
                "\u{E896}",
                if lang == Lang::ZhCn {
                    "当前正在运行便携版"
                } else {
                    "Running portable edition"
                },
                if lang == Lang::ZhCn {
                    "建议使用安装版安装到 Program Files，以获得目录写保护、开始菜单快捷方式、标准卸载入口与安装程序自动升级。"
                } else {
                    "The installer is recommended for Program Files protection, Start Menu shortcut, standard uninstall, and installer-based updates."
                },
                if lang == Lang::ZhCn {
                    "获取安装版"
                } else {
                    "Get Installer"
                },
                fc.accent,
                SettingAct::OpenExternalUrl(releases_url),
            );
        }

        // Release Notes Card when a newer release is found / downloading / ready
        let offered_info = match update_status {
            UpdateStatus::Available { info, .. }
            | UpdateStatus::Downloading { info, .. }
            | UpdateStatus::Ready { info, .. } => Some(info),
            _ => None,
        };
        if let Some(info) = offered_info {
            let notes_lines = format_release_notes_preview(&info.body, 8);
            let notes = if notes_lines.is_empty() {
                info.name.clone()
            } else {
                notes_lines.join("\n")
            };
            let stack_rel = w < 380.0;
            let rel_btn_w = (engine.measure_text_width(
                s.upd_btn_open_releases,
                &engine.fonts.caption_center,
                160.0,
                24.0,
            ) + 24.0)
                .clamp(92.0, 148.0);
            let notes_w = (w - 32.0).max(80.0);
            let notes_h = engine
                .measure_text_height(&notes, &engine.fonts.caption_wrap, notes_w, 240.0)
                .clamp(22.0, 190.0);
            let hdr_extra = if stack_rel { 34.0 } else { 0.0 };
            let notes_card_h = 46.0 + hdr_extra + notes_h + 14.0;
            Self::draw_fluent_card(dc, x, *y, w, notes_card_h, fc);
            draw_text(
                dc,
                s.upd_notes_title,
                &engine.fonts.body_bold_left,
                x + 16.0,
                *y + 12.0,
                if stack_rel {
                    (w - 32.0).max(40.0)
                } else {
                    (w - rel_btn_w - 42.0).max(40.0)
                },
                22.0,
                fc.ink_primary,
            );
            let r_rel = if stack_rel {
                HitRect::new(x + 16.0, *y + 38.0, (w - 32.0).max(80.0), 26.0)
            } else {
                HitRect::new(x + w - rel_btn_w - 16.0, *y + 10.0, rel_btn_w, 26.0)
            };
            let st_rel = Self::item_state(hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, r_rel, 4.0, fc, st_rel);
            draw_text(
                dc,
                s.upd_btn_open_releases,
                &engine.fonts.caption_center,
                r_rel.x,
                r_rel.y,
                r_rel.w,
                r_rel.h,
                fc.accent,
            );
            Self::push_scroll_hit(
                hits,
                clip,
                r_rel,
                SettingAct::OpenExternalUrl(info.html_url.clone()),
                false,
            );
            draw_text(
                dc,
                &notes,
                &engine.fonts.caption_wrap,
                x + 16.0,
                *y + 42.0 + hdr_extra,
                notes_w,
                notes_h + 4.0,
                fc.ink_secondary,
            );
            *y += notes_card_h + 8.0;
        }

        // Local .exe package self-update card (zero-UAC same-privilege swap)
        {
            let stack_local = w < 520.0;
            let lbtn_w = (engine.measure_text_width(s.upd_local_btn, &engine.fonts.caption_bold_center, 180.0, 24.0)
                + 24.0)
                .clamp(98.0, 168.0);
            let ltxt_w = if stack_local {
                (w - 66.0).max(80.0)
            } else {
                (w - 64.0 - lbtn_w - 16.0).max(80.0)
            };
            let desc_h = engine
                .measure_text_height(s.upd_local_desc, &engine.fonts.caption_wrap, ltxt_w, 84.0)
                .clamp(18.0, 64.0);
            let lcard_h = if stack_local {
                (14.0 + 22.0 + desc_h + 12.0 + 30.0 + 14.0).max(106.0)
            } else {
                (22.0 + desc_h + 26.0).max(74.0)
            };
            Self::draw_fluent_card(dc, x, *y, w, lcard_h, fc);
            draw_text(
                dc,
                "\u{E8E5}",
                &engine.fonts.icon_md,
                x + 14.0,
                *y,
                26.0,
                if stack_local { 52.0 } else { lcard_h },
                fc.ink_secondary,
            );
            draw_text(
                dc,
                s.upd_local_title,
                &engine.fonts.body_left,
                x + 48.0,
                *y + 12.0,
                ltxt_w,
                20.0,
                fc.ink_primary,
            );
            draw_text(
                dc,
                s.upd_local_desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + 34.0,
                ltxt_w,
                desc_h + 4.0,
                fc.ink_secondary,
            );
            let r_local = if stack_local {
                HitRect::new(x + 48.0, *y + lcard_h - 42.0, (w - 64.0).max(80.0), 30.0)
            } else {
                HitRect::new(x + w - lbtn_w - 16.0, *y + (lcard_h - 30.0) * 0.5, lbtn_w, 30.0)
            };
            let is_installing = matches!(update_status, UpdateStatus::Installing { .. });
            let st_local = if is_installing {
                ControlVisualState::Rest
            } else {
                Self::item_state(hits.len(), hovered, pressed, false)
            };
            Self::draw_fluent_btn(dc, r_local, 4.0, fc, st_local);
            draw_text(
                dc,
                s.upd_local_btn,
                &engine.fonts.caption_bold_center,
                r_local.x,
                r_local.y,
                r_local.w,
                r_local.h,
                if is_installing { fc.ink_secondary } else { fc.ink_primary },
            );
            if !is_installing {
                Self::push_scroll_hit(hits, clip, r_local, SettingAct::InstallLocalUpdate, false);
            }
            *y += lcard_h + 8.0;
        }

        // 2. Auto check updates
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
            s.upd_auto_check_title,
            s.upd_auto_check_desc,
            cfg.update_auto_check,
            SettingAct::ToggleUpdateAutoCheck,
        );

        // 3. Notify on new version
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
            "\u{EA8F}",
            s.upd_notify_title,
            s.upd_notify_desc,
            cfg.update_notify_new,
            SettingAct::ToggleUpdateNotifyNew,
        );

        // 4. Show release notes after update + "View release notes" button + toggle
        {
            let notes_btn_w = (engine.measure_text_width(
                s.upd_btn_view_this_notes,
                &engine.fonts.caption_center,
                200.0,
                24.0,
            ) + 24.0)
                .clamp(108.0, 168.0);
            let stack_ctrl = w < 540.0;
            let text_w = if stack_ctrl {
                (w - 66.0).max(60.0)
            } else {
                (w - notes_btn_w - 156.0).max(80.0)
            };
            let title_h = 20.0;
            let desc_h = engine
                .measure_text_height(s.upd_show_notes_desc, &engine.fonts.caption_wrap, text_w, 80.0)
                .clamp(18.0, 56.0);
            let card_h = if stack_ctrl {
                (14.0 + title_h + 3.0 + desc_h + 12.0 + 32.0 + 14.0).max(106.0)
            } else {
                (title_h + desc_h + 26.0).max(68.0)
            };
            Self::draw_fluent_card(dc, x, *y, w, card_h, fc);
            draw_text(
                dc,
                "\u{E8A5}",
                &engine.fonts.icon_md,
                x + 14.0,
                *y,
                26.0,
                if stack_ctrl { 52.0 } else { card_h },
                fc.ink_secondary,
            );
            let top_pad = if stack_ctrl {
                12.0
            } else {
                ((card_h - title_h - desc_h - 3.0) * 0.5).clamp(10.0, 15.0)
            };
            draw_text(
                dc,
                s.upd_show_notes_title,
                &engine.fonts.body_bold_left,
                x + 48.0,
                *y + top_pad,
                text_w,
                title_h,
                fc.ink_primary,
            );
            draw_text(
                dc,
                s.upd_show_notes_desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + top_pad + title_h + 3.0,
                text_w,
                desc_h + 2.0,
                fc.ink_secondary,
            );

            let (r_btn, r_tog_area, cy_tog) = if stack_ctrl {
                let row_y = *y + card_h - 44.0;
                (
                    HitRect::new(x + 48.0, row_y, notes_btn_w.min((w - 150.0).max(88.0)), 30.0),
                    HitRect::new(x + w - 96.0, row_y - 2.0, 88.0, 34.0),
                    row_y + 5.0,
                )
            } else {
                (
                    HitRect::new(x + w - 104.0 - notes_btn_w, *y + (card_h - 30.0) * 0.5, notes_btn_w, 30.0),
                    HitRect::new(x + w - 96.0, *y, 96.0, card_h),
                    *y + (card_h - 20.0) * 0.5,
                )
            };
            let st_b = Self::item_state(hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, r_btn, 4.0, fc, st_b);
            draw_text(
                dc,
                s.upd_btn_view_this_notes,
                &engine.fonts.caption_center,
                r_btn.x,
                r_btn.y,
                r_btn.w,
                r_btn.h,
                fc.ink_primary,
            );
            Self::push_scroll_hit(
                hits,
                clip,
                r_btn,
                SettingAct::OpenInfoModal(InfoModalKind::Changelog),
                false,
            );

            let st_t = Self::item_state(hits.len(), hovered, pressed, false);
            let (on_lbl, off_lbl) = (s.toggle_on, s.toggle_off);
            draw_text(
                dc,
                if cfg.update_show_notes_after { on_lbl } else { off_lbl },
                &engine.fonts.value_right,
                x + w - 90.0,
                cy_tog,
                26.0,
                20.0,
                fc.ink_secondary,
            );
            let upd_prog = with_ui_anim(
                if cfg.update_show_notes_after { 1.0 } else { 0.0 },
                |anim, en| {
                    anim.toggle_progress(
                        UiAnimState::hash_key(&"upd_show_notes"),
                        cfg.update_show_notes_after,
                        en,
                    )
                },
            );
            draw_fluent_toggle(
                dc,
                x + w - 56.0,
                cy_tog,
                upd_prog,
                pal,
                st_t,
            );
            Self::push_scroll_hit(
                hits,
                clip,
                r_tog_area,
                SettingAct::ToggleUpdateShowNotesAfter,
                false,
            );
            *y += card_h + 8.0;
        }

        // 5. Update channel dropdown card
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
            "\u{E734}",
            s.upd_channel_title,
            s.upd_channel_desc_argus,
            ComboId::UpdateChannel,
            &[
                (
                    s.upd_channel_stable,
                    cfg.update_channel == UpdateChannel::Stable,
                    SettingAct::UpdateChannel(UpdateChannel::Stable),
                ),
                (
                    s.upd_channel_beta,
                    cfg.update_channel == UpdateChannel::Beta,
                    SettingAct::UpdateChannel(UpdateChannel::Beta),
                ),
            ],
        );

        // 6. Download route dropdown card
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
            "\u{E774}",
            s.upd_route_title,
            s.upd_route_desc,
            ComboId::UpdateRoute,
            &[
                (
                    s.upd_route_auto,
                    cfg.update_route == UpdateRoute::Auto,
                    SettingAct::UpdateRoute(UpdateRoute::Auto),
                ),
                (
                    s.upd_route_direct,
                    cfg.update_route == UpdateRoute::Direct,
                    SettingAct::UpdateRoute(UpdateRoute::Direct),
                ),
                (
                    s.upd_route_proxy,
                    cfg.update_route == UpdateRoute::ProxyOnly,
                    SettingAct::UpdateRoute(UpdateRoute::ProxyOnly),
                ),
            ],
        );

        // 7. Acceleration proxy dropdown card (shown when not Direct)
        if cfg.update_route != UpdateRoute::Direct {
            let proxy_opts: Vec<(&str, bool, SettingAct)> = PROXY_PRESETS
                .iter()
                .map(|p| {
                    (
                        proxy_display_name(p),
                        cfg.update_proxy.eq_ignore_ascii_case(p),
                        SettingAct::UpdateProxy((*p).to_string()),
                    )
                })
                .collect();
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
                "\u{E8CB}",
                s.upd_proxy_title,
                s.upd_proxy_desc,
                ComboId::UpdateProxy,
                &proxy_opts,
            );
        }
    }
}
