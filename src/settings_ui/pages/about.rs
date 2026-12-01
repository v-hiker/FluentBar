use super::super::*;

impl SettingsWindow {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::settings_ui) fn draw_about_page(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        _pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        lang: Lang,
        _monitors: &[MonitorDesc],
        copied_diag_flash: bool,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let ch_lbl = match cfg.update_channel {
            UpdateChannel::Stable => s.upd_channel_stable,
            UpdateChannel::Beta => s.upd_channel_beta,
        };
        let elevated = is_current_process_elevated();
        let elev_line = if lang == Lang::ZhCn {
            if elevated { "正在以管理员身份运行。" } else { "正在以标准用户权限运行。" }
        } else if elevated {
            "Running as administrator."
        } else {
            "Running as standard user."
        };
        let copy_line = "© 2026 Batten contributors";

        // 1. Hero Brand Card (Argus-aligned)
        let stack_hero = w < 560.0;
        let btn1_w = (engine.measure_text_width(s.about_btn_changelog, &engine.fonts.caption_bold_center, 150.0, 24.0)
            + 24.0)
            .clamp(84.0, 132.0);
        let btn2_w = (engine.measure_text_width(s.about_btn_exit, &engine.fonts.caption_bold_center, 160.0, 24.0)
            + 24.0)
            .clamp(92.0, 148.0);
        let btns_total_w = btn1_w + 8.0 + btn2_w;
        let text_left = x + 84.0;
        let text_w = if stack_hero {
            (x + w - 16.0 - text_left).max(80.0)
        } else {
            (x + w - 16.0 - btns_total_w - 14.0 - text_left).max(100.0)
        };
        let tag_h = engine
            .measure_text_height(s.about_tagline, &engine.fonts.caption_wrap, text_w, 80.0)
            .clamp(18.0, 56.0);
        let hero_h = if stack_hero {
            (46.0 + tag_h + 44.0 + 44.0).max(158.0)
        } else {
            (46.0 + tag_h + 46.0).max(118.0)
        };
        Self::draw_fluent_card(dc, x, *y, w, hero_h, fc);
        crate::render::draw_batten_logo(dc, x + 18.0, *y + 20.0, 50.0);
        draw_text(
            dc,
            "Batten",
            &engine.fonts.title_lg,
            text_left,
            *y + 14.0,
            116.0,
            26.0,
            fc.ink_primary,
        );
        let ver_txt = format!("{CURRENT_VERSION} · {ch_lbl}");
        draw_text(
            dc,
            &ver_txt,
            &engine.fonts.caption_left,
            text_left + 112.0,
            *y + 19.0,
            (text_w - 112.0).max(40.0),
            20.0,
            fc.ink_secondary,
        );
        draw_text(
            dc,
            s.about_tagline,
            &engine.fonts.caption_wrap,
            text_left,
            *y + 44.0,
            text_w,
            tag_h + 2.0,
            fc.ink_primary,
        );
        draw_text(
            dc,
            elev_line,
            &engine.fonts.caption_left,
            text_left,
            *y + 46.0 + tag_h,
            text_w,
            18.0,
            fc.ink_secondary,
        );
        draw_text(
            dc,
            copy_line,
            &engine.fonts.caption_left,
            text_left,
            *y + 64.0 + tag_h,
            text_w,
            18.0,
            fc.ink_secondary,
        );

        let (r_notes, r_exit) = if stack_hero {
            let bw = ((w - 40.0) * 0.5).max(72.0);
            (
                HitRect::new(x + 16.0, *y + hero_h - 42.0, bw, 30.0),
                HitRect::new(x + 24.0 + bw, *y + hero_h - 42.0, bw, 30.0),
            )
        } else {
            let by = *y + 16.0;
            (
                HitRect::new(x + w - 16.0 - btns_total_w, by, btn1_w, 30.0),
                HitRect::new(x + w - 16.0 - btn2_w, by, btn2_w, 30.0),
            )
        };
        let st_n = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_fluent_btn(dc, r_notes, 4.0, fc, st_n);
        draw_text(
            dc,
            s.about_btn_changelog,
            &engine.fonts.caption_bold_center,
            r_notes.x,
            r_notes.y,
            r_notes.w,
            r_notes.h,
            fc.ink_primary,
        );
        Self::push_scroll_hit(
            hits,
            clip,
            r_notes,
            SettingAct::OpenInfoModal(InfoModalKind::Changelog),
            false,
        );

        let st_ex = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_fluent_btn(dc, r_exit, 4.0, fc, st_ex);
        draw_text(
            dc,
            s.about_btn_exit,
            &engine.fonts.caption_bold_center,
            r_exit.x,
            r_exit.y,
            r_exit.w,
            r_exit.h,
            fc.ink_primary,
        );
        Self::push_scroll_hit(hits, clip, r_exit, SettingAct::RestoreAndExit, false);
        *y += hero_h + 10.0;

        // 2. Full-Width GitHub Repository Card (NO Website / NO QQ / NO Telegram)
        let repo_slug = resolve_update_repo(&cfg.github_repo);
        let (repo_url, iss_url, disc_url, rel_url) = github_repo_urls_full(&cfg.github_repo);
        let link_items = [
            ("\u{E9CE}", s.about_link_issues, iss_url),
            ("\u{E8F2}", s.about_link_discussions, disc_url),
            ("\u{E8EC}", s.about_link_releases, rel_url),
        ];
        let stack_links = w < 380.0;
        let repo_card_h = if stack_links { 68.0 + 36.0 * 3.0 } else { 68.0 + 44.0 };
        Self::draw_fluent_card(dc, x, *y, w, repo_card_h, fc);

        let top_hit = HitRect::new(x + 2.0, *y + 2.0, (w - 4.0).max(40.0), 64.0);
        let st_top = Self::item_state(hits.len(), hovered, pressed, false);
        if st_top != ControlVisualState::Rest {
            fill_round_rect(
                dc,
                top_hit.x,
                top_hit.y,
                top_hit.w,
                top_hit.h,
                5.0,
                if st_top == ControlVisualState::Pressed {
                    fc.ctrl_pressed
                } else {
                    fc.nav_hover
                },
            );
        }
        let badge_bg = if fc.dark {
            Rgba::new(24, 26, 32, 1.0)
        } else {
            Rgba::new(34, 38, 46, 1.0)
        };
        fill_round_rect(dc, x + 16.0, *y + 15.0, 38.0, 38.0, 8.0, badge_bg);
        draw_text(
            dc,
            "\u{E774}",
            &engine.fonts.icon_md,
            x + 16.0,
            *y + 15.0,
            38.0,
            38.0,
            Rgba::new(255, 255, 255, 0.96),
        );
        draw_text(
            dc,
            s.about_repo_card_title,
            &engine.fonts.body_bold_left,
            x + 66.0,
            *y + 14.0,
            (w - 110.0).max(40.0),
            20.0,
            fc.ink_primary,
        );
        let repo_sub = format!("github.com/{repo_slug}");
        draw_text(
            dc,
            &repo_sub,
            &engine.fonts.caption_left,
            x + 66.0,
            *y + 36.0,
            (w - 110.0).max(40.0),
            18.0,
            fc.ink_secondary,
        );
        draw_text(
            dc,
            "\u{E8A7}",
            &engine.fonts.icon_sm,
            x + w - 34.0,
            *y + 24.0,
            18.0,
            18.0,
            fc.ink_secondary,
        );
        Self::push_scroll_hit(hits, clip, top_hit, SettingAct::OpenExternalUrl(repo_url), false);

        fill_rect(dc, x + 1.0, *y + 68.0, w - 2.0, 1.0, fc.divider);

        if stack_links {
            let mut ly = *y + 73.0;
            for (ic, lbl, url) in link_items {
                let rr = HitRect::new(x + 14.0, ly, (w - 28.0).max(60.0), 30.0);
                let st_l = Self::item_state(hits.len(), hovered, pressed, false);
                if st_l != ControlVisualState::Rest {
                    fill_round_rect(
                        dc,
                        rr.x,
                        rr.y,
                        rr.w,
                        rr.h,
                        4.0,
                        if st_l == ControlVisualState::Pressed {
                            fc.ctrl_pressed
                        } else {
                            fc.nav_hover
                        },
                    );
                }
                draw_text(dc, ic, &engine.fonts.icon_xs, rr.x + 8.0, rr.y, 16.0, rr.h, fc.ink_secondary);
                draw_text(
                    dc,
                    lbl,
                    &engine.fonts.caption_left,
                    rr.x + 28.0,
                    rr.y,
                    (rr.w - 34.0).max(20.0),
                    rr.h,
                    fc.ink_primary,
                );
                Self::push_scroll_hit(hits, clip, rr, SettingAct::OpenExternalUrl(url), false);
                ly += 34.0;
            }
        } else {
            let mut lx = x + 16.0;
            let ry = *y + 75.0;
            for (ic, lbl, url) in link_items {
                let lw = (engine.measure_text_width(lbl, &engine.fonts.caption_left, 140.0, 24.0) + 40.0)
                    .clamp(76.0, 148.0);
                let rr = HitRect::new(lx, ry, lw, 30.0);
                let st_l = Self::item_state(hits.len(), hovered, pressed, false);
                if st_l != ControlVisualState::Rest {
                    fill_round_rect(
                        dc,
                        rr.x,
                        rr.y,
                        rr.w,
                        rr.h,
                        4.0,
                        if st_l == ControlVisualState::Pressed {
                            fc.ctrl_pressed
                        } else {
                            fc.nav_hover
                        },
                    );
                }
                draw_text(dc, ic, &engine.fonts.icon_xs, rr.x + 8.0, rr.y, 16.0, rr.h, fc.ink_secondary);
                draw_text(
                    dc,
                    lbl,
                    &engine.fonts.caption_left,
                    rr.x + 28.0,
                    rr.y,
                    (rr.w - 34.0).max(20.0),
                    rr.h,
                    fc.ink_primary,
                );
                Self::push_scroll_hit(hits, clip, rr, SettingAct::OpenExternalUrl(url), false);
                lx += lw + 8.0;
            }
        }
        *y += repo_card_h + 14.0;

        // 3. Support & Legal Section
        Self::draw_section_heading(engine, dc, fc, x, y, w, s.about_section_support);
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
            "\u{E9F9}",
            s.about_diagnostics_title,
            s.about_diagnostics_desc,
            if copied_diag_flash {
                s.about_copied
            } else {
                s.about_copy_diagnostics
            },
            if copied_diag_flash {
                if fc.dark {
                    Rgba::new(134, 239, 172, 1.0)
                } else {
                    Rgba::new(21, 128, 61, 1.0)
                }
            } else {
                fc.ink_primary
            },
            SettingAct::CopyDiagnostics,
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
            "\u{E8A5}",
            s.about_license_title,
            s.about_license_desc,
            s.about_btn_license,
            fc.ink_primary,
            SettingAct::OpenInfoModal(InfoModalKind::License),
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
            "\u{E8F1}",
            s.about_thirdparty_title,
            s.about_thirdparty_desc,
            s.about_btn_thirdparty,
            fc.ink_primary,
            SettingAct::OpenInfoModal(InfoModalKind::ThirdParty),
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
            "\u{E8B7}",
            s.about_logs_title,
            s.about_logs_desc,
            s.about_open_config,
            fc.ink_primary,
            SettingAct::OpenConfigFolder,
        );
    }
}
