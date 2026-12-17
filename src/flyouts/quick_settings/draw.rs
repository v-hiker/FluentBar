use super::*;

#[inline]
pub(super) fn fill_round_rect(ctx: DrawCtx<'_>, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
    ctx.fill_round_rect(x, y, w, h, radius, color);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn stroke_round_rect(
    ctx: DrawCtx<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    stroke_width: f32,
    color: Rgba,
) {
    ctx.stroke_round_rect(x, y, w, h, radius, stroke_width, color);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_text(
    ctx: DrawCtx<'_>,
    text: &str,
    format: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Rgba,
) {
    ctx.draw_text(text, format, x, y, w, h, color);
}

pub(super) fn draw_media_label(
    dc: DrawCtx<'_>,
    engine: &RenderEngine,
    text: &str,
    format: &IDWriteTextFormat,
    rect: HitRect,
    color: Rgba,
    wrap: bool,
) {
    if text.is_empty() || rect.w <= 0.0 {
        return;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let factory = &engine.dwrite_factory;
    unsafe {
        let Ok(layout) = factory.CreateTextLayout(&wide, format, rect.w, rect.h) else {
            return;
        };
        if wrap {
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        }
        if let Ok(sign) = factory.CreateEllipsisTrimmingSign(format) {
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            let _ = layout.SetTrimming(&trimming, &sign);
        }
        draw_text_layout(dc.dc, &layout, rect.x, rect.y, color);
    }
}

pub(super) fn format_media_time(ms: u64, show_hours: bool) -> String {
    let seconds = ms / 1000;
    if show_hours {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_fluent_slider(
    ctx: DrawCtx<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frac: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
) {
    ctx.draw_fluent_slider(x, y, w, h, frac, pal, state);
}

#[inline]
pub(super) fn draw_fluent_toggle(
    ctx: DrawCtx<'_>,
    x: f32,
    y: f32,
    progress: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
) {
    ctx.draw_fluent_toggle(x, y, progress, pal, state);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_indeterminate_bar(
    ctx: DrawCtx<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    phase: f32,
    accent: Rgba,
    track: Rgba,
) {
    ctx.draw_indeterminate_bar(x, y, w, h, phase, accent, track);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_spinner_ring(
    engine: &RenderEngine,
    ctx: DrawCtx<'_>,
    cx: f32,
    cy: f32,
    r: f32,
    stroke_w: f32,
    phase: f32,
    color: Rgba,
) {
    ctx.draw_spinner_ring(engine, cx, cy, r, stroke_w, phase, color);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_win11_wifi_icon(
    ctx: DrawCtx<'_>,
    engine: &RenderEngine,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    signal_pct: u32,
    secured: bool,
    enabled: bool,
    color: Rgba,
    cutout_bg: Rgba,
) {
    ctx.draw_win11_wifi_icon(
        engine,
        x,
        y,
        w,
        h,
        signal_pct,
        secured,
        enabled,
        color,
        cutout_bg,
    );
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_rotating_text(
    ctx: DrawCtx<'_>,
    text: &str,
    format: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    deg: f32,
    color: Rgba,
) {
    ctx.draw_rotating_text(text, format, x, y, w, h, deg, color);
}

pub(super) fn wifi_error_text(err: &WifiConnectError, lang: Lang) -> String {
    let zh = lang == Lang::ZhCn;
    match err {
        WifiConnectError::PasswordRequired => {
            if zh { "请输入网络安全密钥".into() } else { "Enter the network security key".into() }
        }
        WifiConnectError::InvalidPasswordLength => {
            if zh { "密码长度不符合要求（需 8–63 位或 WEP 密钥）".into() } else { "Key length is invalid (8–63 chars for WPA)".into() }
        }
        WifiConnectError::InvalidSsid => {
            if zh { "请输入有效的网络名称 (1–32 字节)".into() } else { "Enter a valid network name (1–32 bytes)".into() }
        }
        WifiConnectError::CredentialsRequired => {
            if zh { "请输入用户名和密码".into() } else { "Enter username and password".into() }
        }
        WifiConnectError::BadPasswordOrTimeout => {
            if zh { "无法连接到此网络，请检查凭据或信号".into() } else { "Can't connect to this network; check credentials or signal".into() }
        }
        WifiConnectError::EnterpriseRequired => {
            if zh { "企业级 802.1X 网络请在系统设置完成认证".into() } else { "Complete 802.1X authentication in Windows Settings".into() }
        }
        WifiConnectError::SystemError(code) => {
            if zh { format!("连接失败（错误码 {code}）") } else { format!("Connection failed (code {code})") }
        }
    }
}

impl QuickSettingsFlyout {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_media_card(
        dc: DrawCtx<'_>,
        engine: &RenderEngine,
        cfg: &Config,
        pal: &ThemePalette,
        dark: bool,
        media: &MediaInfo,
        artwork: Option<&ID2D1Bitmap>,
        card: HitRect,
        clip: (f32, f32),
        active_slider: &Option<(QsAction, f32)>,
        drag_settle_until: Option<Instant>,
        ui: &mut QsInteraction,
    ) {
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        fill_round_rect(dc, card.x, card.y, card.w, card.h, crate::flyouts::ui::RADIUS_CARD, pal.card_bg);
        stroke_round_rect(
            dc,
            card.x + 0.5,
            card.y + 0.5,
            card.w - 1.0,
            card.h - 1.0,
            crate::flyouts::ui::RADIUS_CARD,
            1.0,
            pal.border,
        );

        let can_jump = !media.source_aumid.is_empty() || !media.source_name.trim().is_empty();
        let jump_rect = HitRect::new(card.x + 6.0, card.y + 6.0, card.w - 12.0, 82.0);
        let jump_state = ui.ctrl_state(&QsControlId::MediaActivateSource);
        if can_jump && matches!(jump_state, ControlVisualState::Hover | ControlVisualState::Pressed) {
            let bg = crate::flyouts::ui::card_fill(
                pal,
                dark,
                jump_state == ControlVisualState::Hover,
                jump_state == ControlVisualState::Pressed,
            );
            fill_round_rect(dc, jump_rect.x, jump_rect.y, jump_rect.w, jump_rect.h, crate::flyouts::ui::RADIUS_CONTROL, bg);
        }
        if can_jump {
            Self::push_clipped_hit(
                &mut ui.hits,
                clip.0,
                clip.1,
                QsControlId::MediaActivateSource,
                jump_rect,
                Some(QsAction::MediaActivateSource),
                false,
            );
        }

        let art = HitRect::new(card.x + 12.0, card.y + 12.0, 70.0, 70.0);
        fill_round_rect(dc, art.x, art.y, art.w, art.h, crate::flyouts::ui::RADIUS_CONTROL, pal.card_active);
        if let Some(bitmap) = artwork {
            let dst = D2D_RECT_F {
                left: art.x,
                top: art.y,
                right: art.x + art.w,
                bottom: art.y + art.h,
            };
            draw_bitmap_rounded(dc.dc, bitmap, dst, crate::flyouts::ui::RADIUS_CONTROL, true);
        } else {
            draw_text(
                dc, "\u{E8D6}", &engine.fonts.icon_lg,
                art.x, art.y, art.w, art.h, pal.accent,
            );
        }

        let status = if media.playing {
            s.now_playing
        } else if media.paused {
            if lang == Lang::ZhCn { "已暂停" } else { "Paused" }
        } else if lang == Lang::ZhCn {
            "未播放"
        } else {
            "Not playing"
        };
        let meta_x = art.x + art.w + 12.0;
        let meta_w = card.x + card.w - 12.0 - meta_x;
        let label_y = card.y + 10.0;
        let fonts = &engine.fonts;
        let source = media.source_name.trim();
        let jump_hint_w = if can_jump && jump_state != ControlVisualState::Rest {
            16.0
        } else {
            0.0
        };
        let status_w = if source.is_empty() {
            (meta_w - jump_hint_w).max(20.0)
        } else {
            engine.measure_text_width(status, &fonts.caption, meta_w - jump_hint_w, 18.0).ceil() + 2.0
        };
        draw_media_label(
            dc, engine, source, &fonts.caption,
            HitRect::new(meta_x, label_y, (meta_w - status_w - jump_hint_w - 8.0).max(20.0), 18.0),
            pal.text_secondary, false,
        );
        draw_text(
            dc, status, &fonts.caption, meta_x + meta_w - status_w - jump_hint_w, label_y, status_w, 18.0,
            if media.playing { pal.accent } else { pal.text_secondary },
        );
        if jump_hint_w > 0.0 {
            draw_text(
                dc, "\u{E8A7}", &fonts.icon_xs,
                meta_x + meta_w - 14.0, label_y + 1.0, 14.0, 16.0, pal.accent,
            );
        }

        let title = if media.title.trim().is_empty() {
            if lang == Lang::ZhCn { "未命名媒体" } else { "Untitled media" }
        } else {
            media.title.trim()
        };
        draw_media_label(
            dc, engine, title, &fonts.title_md,
            HitRect::new(meta_x, card.y + 30.0, meta_w, 44.0),
            pal.text_primary, true,
        );
        let artist = media.artist.trim();
        let album = media.album.trim();
        let subtitle = if artist.is_empty() {
            std::borrow::Cow::Borrowed(album)
        } else if album.is_empty() || album == artist {
            std::borrow::Cow::Borrowed(artist)
        } else {
            std::borrow::Cow::Owned(format!("{artist} · {album}"))
        };
        draw_media_label(
            dc, engine, &subtitle, &fonts.caption,
            HitRect::new(meta_x, card.y + 74.0, meta_w, 16.0),
            pal.text_secondary, false,
        );

        let center = card.x + card.w * 0.5;
        let controls_y = card.y + 92.0;
        let controls = [
            (
                QsControlId::MediaPrev, QsAction::MediaPrev, "\u{E892}",
                HitRect::new(center - 69.0, controls_y, 38.0, 32.0), media.can_previous,
            ),
            (
                QsControlId::MediaPlayPause, QsAction::MediaPlayPause,
                if media.playing { "\u{E769}" } else { "\u{E768}" },
                HitRect::new(center - 24.0, controls_y, 48.0, 32.0), media.can_play_pause,
            ),
            (
                QsControlId::MediaNext, QsAction::MediaNext, "\u{E893}",
                HitRect::new(center + 31.0, controls_y, 38.0, 32.0), media.can_next,
            ),
        ];
        for (id, action, glyph, rect, enabled) in controls {
            let state = ui.ctrl_state(&id);
            let color = if !enabled {
                pal.text_secondary.with_alpha(0.54)
            } else if id == QsControlId::MediaPlayPause {
                fill_round_rect(dc, rect.x, rect.y, rect.w, rect.h, 9.0, pal.accent);
                Self::paint_tile_half_overlay(dc, rect, rect, 9.0, true, dark, pal, state);
                pal.accent_text
            } else {
                Self::draw_subtle_btn(dc, rect, 8.0, pal, state);
                pal.text_primary
            };
            draw_text(dc, glyph, &fonts.icon_md, rect.x, rect.y, rect.w, rect.h, color);
            if enabled {
                Self::push_clipped_hit(&mut ui.hits, clip.0, clip.1, id, rect, Some(action), false);
            }
        }

        if media.session_count > 1 {
            let r_prev_s = HitRect::new(card.x + 12.0, controls_y + 4.0, 22.0, 24.0);
            let st_ps = ui.ctrl_state(&QsControlId::MediaPrevSession);
            Self::draw_subtle_btn(dc, r_prev_s, 6.0, pal, st_ps);
            draw_text(
                dc, "\u{E76B}", &fonts.icon_xs,
                r_prev_s.x, r_prev_s.y, r_prev_s.w, r_prev_s.h, pal.text_secondary,
            );
            Self::push_clipped_hit(
                &mut ui.hits,
                clip.0,
                clip.1,
                QsControlId::MediaPrevSession,
                r_prev_s,
                Some(QsAction::MediaCycleSession(-1)),
                false,
            );

            let r_next_s = HitRect::new(card.x + card.w - 34.0, controls_y + 4.0, 22.0, 24.0);
            let st_ns = ui.ctrl_state(&QsControlId::MediaNextSession);
            Self::draw_subtle_btn(dc, r_next_s, 6.0, pal, st_ns);
            draw_text(
                dc, "\u{E76C}", &fonts.icon_xs,
                r_next_s.x, r_next_s.y, r_next_s.w, r_next_s.h, pal.text_secondary,
            );
            Self::push_clipped_hit(
                &mut ui.hits,
                clip.0,
                clip.1,
                QsControlId::MediaNextSession,
                r_next_s,
                Some(QsAction::MediaCycleSession(1)),
                false,
            );

            let badge = format!("{}/{}", media.session_index + 1, media.session_count);
            draw_text(
                dc, &badge, &fonts.clock_date,
                r_prev_s.x + r_prev_s.w + 2.0, controls_y + 8.0, 28.0, 16.0, pal.text_secondary,
            );
        }

        if let Some(timeline) = &media.timeline {
            let duration = timeline.duration_ms;
            let raw_pos = timeline.position_ms(Instant::now());
            let raw_frac = if duration > 0 {
                (raw_pos as f32 / duration as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let seek_act = QsAction::MediaSeek(duration);
            let display_frac = if media.can_seek {
                Self::resolve_slider_frac(
                    active_slider,
                    &ui.dragging_slider_id,
                    drag_settle_until,
                    &seek_act,
                    raw_frac,
                )
            } else {
                raw_frac
            };
            let display_pos = ((display_frac * duration as f32).round() as u64).min(duration);
            let show_hours = duration >= 3_600_000;
            let time_w = if show_hours { 51.0 } else { 36.0 };
            let time_y = card.y + 132.0;
            draw_text(
                dc, &format_media_time(display_pos, show_hours), &fonts.caption_center,
                card.x + 8.0, time_y, time_w, 16.0, pal.text_secondary,
            );
            draw_text(
                dc, &format_media_time(duration, show_hours), &fonts.caption_center,
                card.x + card.w - 8.0 - time_w, time_y, time_w, 16.0, pal.text_secondary,
            );
            let track_x = card.x + time_w + 12.0;
            let track_w = (card.w - 2.0 * (track_x - card.x)).max(1.0);
            let st_seek = ui.ctrl_state(&QsControlId::MediaSeekSlider);
            if media.can_seek
                && matches!(
                    st_seek,
                    ControlVisualState::Hover | ControlVisualState::Pressed | ControlVisualState::Dragging
                )
            {
                draw_fluent_slider(dc, track_x, time_y - 2.0, track_w, 20.0, display_frac, pal, st_seek);
            } else {
                let filled = track_w * display_frac;
                fill_round_rect(dc, track_x, time_y + 7.0, track_w, 3.0, 1.5, pal.switch_off);
                if filled > 0.0 {
                    fill_round_rect(dc, track_x, time_y + 7.0, filled, 3.0, 1.5, pal.accent);
                }
            }
            if media.can_seek && duration > 0 {
                Self::push_clipped_hit(
                    &mut ui.hits,
                    clip.0,
                    clip.1,
                    QsControlId::MediaSeekSlider,
                    HitRect::new(track_x, time_y - 2.0, track_w, 20.0),
                    Some(seek_act),
                    true,
                );
            }
        }
    }

    pub(super) fn push_clipped_hit(
        hits: &mut Vec<HitItem>,
        clip_top: f32,
        clip_bottom: f32,
        id: QsControlId,
        rect: HitRect,
        action: Option<QsAction>,
        is_slider: bool,
    ) {
        let y0 = rect.y.max(clip_top);
        let y1 = (rect.y + rect.h).min(clip_bottom);
        if y1 > y0 {
            hits.push(HitItem {
                id,
                rect: HitRect::new(rect.x, y0, rect.w, y1 - y0),
                action,
                is_slider,
            });
        }
    }

    pub(super) fn draw_scrollbar(
        dc: DrawCtx<'_>,
        wf: f32,
        clip_top: f32,
        view_h: f32,
        scroll_y: f32,
        content_h: f32,
        pal: &ThemePalette,
    ) {
        let track_h = view_h - 8.0;
        if content_h > view_h && track_h >= 6.0 {
            let max_s = (content_h - view_h).max(1.0);
            let min_h = 24.0f32.min(track_h);
            let bar_h = ((view_h / content_h) * view_h).clamp(min_h, track_h);
            let bar_y = clip_top + (scroll_y / max_s).clamp(0.0, 1.0) * (view_h - bar_h);
            fill_round_rect(dc, wf - 7.0, bar_y, 3.0, bar_h, 1.5, pal.pill_bg);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_tile_half_overlay(
        dc: DrawCtx<'_>,
        outer_r: HitRect,
        clip_r: HitRect,
        radius: f32,
        active: bool,
        dark: bool,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        let dark_on_accent = pal.accent_text.r < 0.5;
        let overlay = match state {
            ControlVisualState::Rest | ControlVisualState::Disabled => return,
            ControlVisualState::Hover => {
                if active {
                    pal.accent_text.with_alpha(if dark_on_accent { 0.10 } else { 0.14 })
                } else if dark {
                    Rgba::new(255, 255, 255, 0.08)
                } else {
                    Rgba::new(0, 0, 0, 0.05)
                }
            }
            ControlVisualState::Pressed | ControlVisualState::Dragging => {
                if active {
                    if dark_on_accent {
                        pal.accent_text.with_alpha(0.18)
                    } else {
                        Rgba::new(0, 0, 0, 0.16)
                    }
                } else if dark {
                    Rgba::new(255, 255, 255, 0.04)
                } else {
                    Rgba::new(0, 0, 0, 0.09)
                }
            }
        };
        let needs_clip = (clip_r.x - outer_r.x).abs() > 0.01
            || (clip_r.y - outer_r.y).abs() > 0.01
            || (clip_r.w - outer_r.w).abs() > 0.01
            || (clip_r.h - outer_r.h).abs() > 0.01;
        if needs_clip {
            unsafe {
                dc.dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: clip_r.x,
                        top: clip_r.y,
                        right: clip_r.x + clip_r.w,
                        bottom: clip_r.y + clip_r.h,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
        }
        fill_round_rect(dc, outer_r.x, outer_r.y, outer_r.w, outer_r.h, radius, overlay);
        if needs_clip {
            unsafe { dc.dc.PopAxisAlignedClip() };
        }
    }

    pub(super) fn draw_btn(
        dc: DrawCtx<'_>,
        r: HitRect,
        radius: f32,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        let dark = pal.text_primary.r > 0.5;
        let eff_r = radius.max(crate::flyouts::ui::RADIUS_PILL).min((r.h * 0.5).max(4.0));
        let hov = state == ControlVisualState::Hover;
        let prs = matches!(state, ControlVisualState::Pressed | ControlVisualState::Dragging);
        let bg = if dark {
            Rgba::new(255, 255, 255, if prs { 0.19 } else if hov { 0.14 } else { 0.09 })
        } else {
            Rgba::new(15, 23, 42, if prs { 0.14 } else if hov { 0.095 } else { 0.055 })
        };
        let bd = if dark {
            Rgba::new(255, 255, 255, if hov || prs { 0.20 } else { 0.14 })
        } else {
            Rgba::new(15, 23, 42, if hov || prs { 0.18 } else { 0.12 })
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, eff_r, bg);
        stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, eff_r, 1.0, bd);
    }

    pub(super) fn draw_subtle_btn(
        dc: DrawCtx<'_>,
        r: HitRect,
        radius: f32,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        let dark = pal.text_primary.r > 0.5;
        let eff_r = radius.max(crate::flyouts::ui::RADIUS_PILL).min((r.h * 0.5).max(4.0));
        let hov = state == ControlVisualState::Hover;
        let prs = matches!(state, ControlVisualState::Pressed | ControlVisualState::Dragging);
        crate::flyouts::ui::draw_ghost_btn_bg(dc.dc, r, eff_r, false, hov, prs, pal, dark);
    }
}
