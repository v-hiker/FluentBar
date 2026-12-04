use super::*;

impl SettingsWindow {
    pub(super) fn draw_section_heading(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        x: f32,
        y: &mut f32,
        w: f32,
        title: &str,
    ) {
        draw_text(
            dc,
            title,
            &engine.fonts.caption_bold_left,
            x + 2.0,
            *y + 4.0,
            (w - 4.0).max(40.0),
            20.0,
            fc.ink_secondary,
        );
        *y += 28.0;
    }

    pub(super) fn draw_fluent_card(
        dc: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fc: &FluentColors,
    ) {
        fill_round_rect(dc, x, y, w, h, 6.0, fc.card_bg);
        stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 6.0, 1.0, fc.card_border);
    }

    pub(super) fn draw_fluent_btn(
        dc: &ID2D1DeviceContext,
        r: HitRect,
        radius: f32,
        fc: &FluentColors,
        state: ControlVisualState,
    ) {
        let bg = match state {
            ControlVisualState::Hover => fc.ctrl_hover,
            ControlVisualState::Pressed | ControlVisualState::Dragging => fc.ctrl_pressed,
            _ => fc.ctrl_bg,
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, radius, bg);
        stroke_round_rect(
            dc,
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            radius,
            1.0,
            fc.ctrl_border,
        );
        if state != ControlVisualState::Pressed {
            fill_rect(
                dc,
                r.x + radius,
                r.y + r.h - 1.0,
                (r.w - radius * 2.0).max(0.0),
                1.0,
                fc.ctrl_border.with_alpha((fc.ctrl_border.a * 1.45).min(0.45)),
            );
        }
    }

    pub(super) fn draw_insp_label(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
    ) {
        draw_text(
            dc,
            label,
            &engine.fonts.caption_bold_left,
            x,
            *y + 2.0,
            w,
            18.0,
            fc.ink_secondary,
        );
        *y += 22.0;
    }

    pub(super) fn compute_proportional_seg_widths(measured: &[f32], total_w: f32, gap: f32) -> Vec<f32> {
        let n = measured.len();
        if n == 0 {
            return Vec::new();
        }
        let avail = (total_w - gap * (n.saturating_sub(1) as f32)).max(n as f32 * 24.0);
        if n == 1 {
            return vec![avail];
        }
        let min_m = measured.iter().copied().fold(f32::INFINITY, f32::min).max(1.0);
        let max_m = measured.iter().copied().fold(0.0f32, f32::max);
        if max_m <= min_m * 1.35 {
            return vec![avail / n as f32; n];
        }
        let weights: Vec<f32> = measured.iter().map(|m| (m + 22.0).max(28.0)).collect();
        let w_sum: f32 = weights.iter().sum();
        if w_sum <= 1e-3 {
            return vec![avail / n as f32; n];
        }
        weights.into_iter().map(|wt| avail * (wt / w_sum)).collect()
    }

    pub(super) fn measure_compact_seg_needed_w(engine: &RenderEngine, opts: &[(&str, bool, SettingAct)], row_h: f32) -> f32 {
        let mut needed_w = 0.0f32;
        for (oi, (txt, _, _)) in opts.iter().enumerate() {
            let tw = engine.measure_text_width(txt, &engine.fonts.caption_bold_center, 260.0, row_h);
            needed_w += tw + 26.0 + if oi > 0 { 2.0 } else { 0.0 };
        }
        needed_w
    }

    pub(super) fn draw_compact_seg_height(engine: &RenderEngine, opts: &[(&str, bool, SettingAct)], w: f32, single_h: f32) -> f32 {
        let needed_w = Self::measure_compact_seg_needed_w(engine, opts, single_h);
        let rows = Self::compute_responsive_seg_rows(opts.len(), needed_w, (w - 4.0).max(40.0));
        if rows == 2 {
            single_h * 2.0 + 4.0
        } else {
            single_h
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_compact_seg(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        opts: &[(&str, bool, SettingAct)],
    ) {
        fill_round_rect(dc, x, y, w, h, 4.0, fc.ctrl_bg);
        stroke_round_rect(
            dc,
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            4.0,
            1.0,
            fc.ctrl_border,
        );
        let pad = 2.0;
        let gap = 2.0;
        let measured: Vec<f32> = opts
            .iter()
            .map(|(txt, _, _)| engine.measure_text_width(txt, &engine.fonts.caption_bold_center, 320.0, h))
            .collect();
        let needed_w: f32 = measured.iter().enumerate().map(|(oi, mw)| mw + 26.0 + if oi > 0 { 2.0 } else { 0.0 }).sum();
        let rows = Self::compute_responsive_seg_rows(opts.len(), needed_w, (w - pad * 2.0).max(40.0));
        if rows == 2 && h >= 44.0 {
            let mid = (opts.len() + 1) / 2;
            let row_h = ((h - pad * 2.0 - gap) * 0.5).max(18.0);
            for (row_idx, chunk) in [&opts[..mid], &opts[mid..]].iter().enumerate() {
                let slice_m = if row_idx == 0 { &measured[..mid] } else { &measured[mid..] };
                let widths = Self::compute_proportional_seg_widths(slice_m, (w - pad * 2.0).max(20.0), gap);
                let by = y + pad + row_idx as f32 * (row_h + gap);
                let mut bx = x + pad;
                for (i, (txt, active, act)) in chunk.iter().enumerate() {
                    let bw = widths[i];
                    let r = HitRect::new(bx, by, bw, row_h);
                    bx += bw + gap;
                    let st = Self::item_state(hits.len(), hovered, pressed, false);
                    if *active {
                        fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.card_active);
                        stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 4.0, 1.0, fc.accent.with_alpha(0.65));
                    } else if st == ControlVisualState::Hover {
                        fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.nav_hover);
                    } else if st == ControlVisualState::Pressed {
                        fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
                    }
                    let fg = if *active { fc.accent } else if st != ControlVisualState::Rest { fc.ink_primary } else { fc.ink_secondary };
                    draw_text(
                        dc,
                        txt,
                        if *active { &engine.fonts.caption_bold_center } else { &engine.fonts.caption_center },
                        r.x + 2.0,
                        r.y,
                        (r.w - 4.0).max(8.0),
                        r.h,
                        fg,
                    );
                    Self::push_named_hit(hits, clip, r, act.clone(), txt, Role::Toggle(*active));
                }
            }
            return;
        }
        let widths = Self::compute_proportional_seg_widths(&measured, (w - pad * 2.0).max(20.0), gap);
        let by = y + pad;
        let bh = h - pad * 2.0;
        let mut bx = x + pad;
        let mut active_bounds: Option<(f32, f32)> = None;
        {
            let mut scan_x = pad;
            for (i, &(_, active, _)) in opts.iter().enumerate() {
                let bw = widths[i];
                if active {
                    active_bounds = Some((scan_x, bw));
                    break;
                }
                scan_x += bw + gap;
            }
        }
        let pill_rect = active_bounds.map(|(target_rel_x, target_w)| {
            let mut h = DefaultHasher::new();
            opts.len().hash(&mut h);
            for &(txt, _, _) in opts {
                txt.hash(&mut h);
            }
            let key = h.finish();
            let (rel_x, pw) = with_ui_anim((target_rel_x, target_w), |anim, en| {
                anim.seg_pill_bounds(key, target_rel_x, target_w, en)
            });
            HitRect::new(x + rel_x, by, pw, bh)
        });
        for (i, (_, active, _)) in opts.iter().enumerate() {
            let bw = widths[i];
            let r = HitRect::new(bx, by, bw, bh);
            bx += bw + gap;
            let st = Self::item_state(hits.len() + i, hovered, pressed, false);
            if !*active {
                if st == ControlVisualState::Hover {
                    fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.nav_hover);
                } else if st == ControlVisualState::Pressed {
                    fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
                }
            }
        }
        if let Some(pr) = pill_rect {
            fill_round_rect(dc, pr.x, pr.y, pr.w, pr.h, 4.0, fc.card_active);
            stroke_round_rect(
                dc,
                pr.x + 0.5,
                pr.y + 0.5,
                (pr.w - 1.0).max(1.0),
                (pr.h - 1.0).max(1.0),
                4.0,
                1.0,
                fc.accent.with_alpha(0.65),
            );
        }
        bx = x + pad;
        for (i, (txt, active, act)) in opts.iter().enumerate() {
            let bw = widths[i];
            let r = HitRect::new(bx, by, bw, bh);
            bx += bw + gap;
            let st = Self::item_state(hits.len(), hovered, pressed, false);
            let fg = if *active {
                fc.accent
            } else if st != ControlVisualState::Rest {
                fc.ink_primary
            } else {
                fc.ink_secondary
            };
            draw_text(
                dc,
                txt,
                if *active {
                    &engine.fonts.caption_bold_center
                } else {
                    &engine.fonts.caption_center
                },
                r.x + 2.0,
                r.y,
                r.w - 4.0,
                r.h,
                fg,
            );
            Self::push_named_hit(hits, clip, r, act.clone(), txt, Role::Toggle(*active));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_insp_combo(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        id: ComboId,
        opts: &[(&str, bool, SettingAct)],
    ) {
        draw_text(dc, label, &engine.fonts.caption_left, x, *y, w, 18.0, fc.ink_secondary);
        let r = HitRect::new(x, *y + 21.0, w, 34.0);
        let is_open = open_combo == Some(id);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        if is_open {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
            stroke_round_rect(
                dc,
                r.x + 0.5,
                r.y + 0.5,
                r.w - 1.0,
                r.h - 1.0,
                4.0,
                1.5,
                fc.accent,
            );
        } else {
            Self::draw_fluent_btn(dc, r, 4.0, fc, st);
        }
        let cur_lbl = opts
            .iter()
            .find(|(_, sel, _)| *sel)
            .or_else(|| opts.first())
            .map(|(txt, _, _)| *txt)
            .unwrap_or("");
        draw_text(
            dc,
            cur_lbl,
            &engine.fonts.caption_left,
            r.x + 11.0,
            r.y,
            r.w - 34.0,
            r.h,
            fc.ink_primary,
        );
        let open_p = with_ui_anim(if is_open { 1.0 } else { 0.0 }, |anim, en| {
            anim.combo_open_progress(id, is_open, en)
        });
        draw_animated_chevron(
            dc,
            r.x + r.w - 17.0,
            r.y + r.h * 0.5,
            8.5,
            1.25,
            180.0 * open_p,
            fc.ink_secondary,
        );
        Self::push_named_hit(hits, clip, r, SettingAct::ToggleCombo(id), &format!("{label} · {cur_lbl}"), Role::Button);
        if is_open && r.y + r.h > clip.0 && r.y < clip.1 {
            *pending_combo = Some(OpenComboMenu {
                id,
                trigger_rect: r,
                options: opts
                    .iter()
                    .map(|(t, sel, act)| ComboOption {
                        label: (*t).to_string(),
                        selected: *sel,
                        act: act.clone(),
                    })
                    .collect(),
            });
        }
        *y += 66.0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_card_combo(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        id: ComboId,
        opts: &[(&str, bool, SettingAct)],
    ) {
        let max_opt_w = opts
            .iter()
            .map(|(txt, _, _)| engine.measure_text_width(txt, &engine.fonts.caption_bold_left, 260.0, 24.0))
            .fold(100.0f32, f32::max);
        let box_w_inline = (max_opt_w + 48.0).clamp(168.0, (w * 0.44).max(168.0));
        let title_w = engine.measure_text_width(title, &engine.fonts.body_bold_left, 360.0, 24.0);
        let stack_combo = w < 430.0 || 50.0 + title_w + 18.0 + box_w_inline + 16.0 > w;
        let h = if stack_combo { 96.0 } else { 64.0 };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 16.0,
            if stack_combo { *y + 10.0 } else { *y },
            26.0,
            if stack_combo { 28.0 } else { h },
            fc.ink_secondary,
        );
        draw_text(
            dc,
            title,
            &engine.fonts.body_bold_left,
            x + 50.0,
            if stack_combo { *y + 10.0 } else { *y },
            if stack_combo {
                (w - 66.0).max(40.0)
            } else {
                (w - box_w_inline - 76.0).max(80.0)
            },
            if stack_combo { 28.0 } else { h },
            fc.ink_primary,
        );
        let r = if stack_combo {
            HitRect::new(x + 16.0, *y + 46.0, (w - 32.0).max(60.0), 34.0)
        } else {
            HitRect::new(x + w - box_w_inline - 16.0, *y + 15.0, box_w_inline, 34.0)
        };
        let is_open = open_combo == Some(id);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        if is_open {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
            stroke_round_rect(
                dc,
                r.x + 0.5,
                r.y + 0.5,
                r.w - 1.0,
                r.h - 1.0,
                4.0,
                1.5,
                fc.accent,
            );
        } else {
            Self::draw_fluent_btn(dc, r, 4.0, fc, st);
        }
        let cur_lbl = opts
            .iter()
            .find(|(_, sel, _)| *sel)
            .or_else(|| opts.first())
            .map(|(txt, _, _)| *txt)
            .unwrap_or("");
        draw_text(
            dc,
            cur_lbl,
            &engine.fonts.caption_left,
            r.x + 11.0,
            r.y,
            r.w - 34.0,
            r.h,
            fc.ink_primary,
        );
        let open_p = with_ui_anim(if is_open { 1.0 } else { 0.0 }, |anim, en| {
            anim.combo_open_progress(id, is_open, en)
        });
        draw_animated_chevron(
            dc,
            r.x + r.w - 17.0,
            r.y + r.h * 0.5,
            8.5,
            1.25,
            180.0 * open_p,
            fc.ink_secondary,
        );
        Self::push_named_hit(hits, clip, r, SettingAct::ToggleCombo(id), &format!("{title} · {cur_lbl}"), Role::Button);
        if is_open && r.y + r.h > clip.0 && r.y < clip.1 {
            *pending_combo = Some(OpenComboMenu {
                id,
                trigger_rect: r,
                options: opts
                    .iter()
                    .map(|(t, sel, act)| ComboOption {
                        label: (*t).to_string(),
                        selected: *sel,
                        act: act.clone(),
                    })
                    .collect(),
            });
        }
        *y += h + 8.0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_card_combo_desc(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        id: ComboId,
        opts: &[(&str, bool, SettingAct)],
    ) {
        let max_opt_w = opts
            .iter()
            .map(|(txt, _, _)| engine.measure_text_width(txt, &engine.fonts.caption_bold_left, 340.0, 24.0))
            .fold(100.0f32, f32::max);
        let box_w_inline = (max_opt_w + 48.0).clamp(156.0, (w * 0.44).max(156.0));
        let stack_combo = w < 500.0 || (w - box_w_inline - 90.0) < 160.0;
        let text_w = if stack_combo {
            (w - 66.0).max(60.0)
        } else {
            (w - box_w_inline - 84.0).max(80.0)
        };
        let title_wraps =
            engine.measure_text_width(title, &engine.fonts.body_bold_left, 600.0, 22.0) > text_w;
        let title_h = if title_wraps {
            engine
                .measure_text_height(title, &engine.fonts.body_wrap, text_w, 60.0)
                .clamp(20.0, 44.0)
        } else {
            20.0
        };
        let desc_h = if desc.is_empty() {
            0.0
        } else {
            engine
                .measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 120.0)
                .clamp(18.0, 88.0)
        };
        let body_h = title_h + if desc.is_empty() { 0.0 } else { 3.0 + desc_h };
        let h = if stack_combo {
            (14.0 + body_h + 12.0 + 34.0 + 14.0).max(98.0)
        } else {
            (body_h + 26.0).max(68.0)
        };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            if stack_combo { 52.0 } else { h },
            fc.ink_secondary,
        );
        let top_pad = if stack_combo {
            12.0
        } else {
            ((h - body_h) * 0.5).clamp(10.0, 16.0)
        };
        draw_text(
            dc,
            title,
            if title_wraps {
                &engine.fonts.body_wrap
            } else {
                &engine.fonts.body_bold_left
            },
            x + 48.0,
            *y + top_pad,
            text_w,
            title_h,
            fc.ink_primary,
        );
        if !desc.is_empty() {
            draw_text(
                dc,
                desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + top_pad + title_h + 3.0,
                text_w,
                desc_h + 2.0,
                fc.ink_secondary,
            );
        }
        let r = if stack_combo {
            HitRect::new(x + 48.0, *y + 14.0 + body_h + 10.0, (w - 64.0).max(60.0), 34.0)
        } else {
            HitRect::new(x + w - box_w_inline - 16.0, *y + (h - 34.0) * 0.5, box_w_inline, 34.0)
        };
        let is_open = open_combo == Some(id);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        if is_open {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
            stroke_round_rect(
                dc,
                r.x + 0.5,
                r.y + 0.5,
                r.w - 1.0,
                r.h - 1.0,
                4.0,
                1.5,
                fc.accent,
            );
        } else {
            Self::draw_fluent_btn(dc, r, 4.0, fc, st);
        }
        let cur_lbl = opts
            .iter()
            .find(|(_, sel, _)| *sel)
            .or_else(|| opts.first())
            .map(|(txt, _, _)| *txt)
            .unwrap_or("");
        draw_text(
            dc,
            cur_lbl,
            &engine.fonts.caption_left,
            r.x + 11.0,
            r.y,
            (r.w - 34.0).max(16.0),
            r.h,
            fc.ink_primary,
        );
        let open_p = with_ui_anim(if is_open { 1.0 } else { 0.0 }, |anim, en| {
            anim.combo_open_progress(id, is_open, en)
        });
        draw_animated_chevron(
            dc,
            r.x + r.w - 17.0,
            r.y + r.h * 0.5,
            8.5,
            1.25,
            180.0 * open_p,
            fc.ink_secondary,
        );
        Self::push_named_hit(hits, clip, r, SettingAct::ToggleCombo(id), &format!("{title} · {cur_lbl}"), Role::Button);
        if is_open && r.y + r.h > clip.0 && r.y < clip.1 {
            *pending_combo = Some(OpenComboMenu {
                id,
                trigger_rect: r,
                options: opts
                    .iter()
                    .map(|(t, sel, act)| ComboOption {
                        label: (*t).to_string(),
                        selected: *sel,
                        act: act.clone(),
                    })
                    .collect(),
            });
        }
        *y += h + 8.0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_card_action(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        btn_label: &str,
        btn_color: Rgba,
        act: SettingAct,
    ) {
        let btn_w = (engine.measure_text_width(btn_label, &engine.fonts.caption_bold_center, 200.0, 24.0)
            + 28.0)
            .clamp(92.0, 176.0);
        let stack_btn = w < 480.0;
        let text_w = if stack_btn {
            (w - 66.0).max(60.0)
        } else {
            (w - btn_w - 84.0).max(80.0)
        };
        let title_wraps =
            engine.measure_text_width(title, &engine.fonts.body_bold_left, 600.0, 22.0) > text_w;
        let title_h = if title_wraps {
            engine
                .measure_text_height(title, &engine.fonts.body_wrap, text_w, 60.0)
                .clamp(20.0, 44.0)
        } else {
            20.0
        };
        let desc_h = if desc.is_empty() {
            0.0
        } else {
            engine
                .measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 120.0)
                .clamp(18.0, 88.0)
        };
        let body_h = title_h + if desc.is_empty() { 0.0 } else { 3.0 + desc_h };
        let h = if stack_btn {
            (14.0 + body_h + 12.0 + 32.0 + 14.0).max(96.0)
        } else {
            (body_h + 26.0).max(66.0)
        };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            if stack_btn { 52.0 } else { h },
            fc.ink_secondary,
        );
        let top_pad = if stack_btn {
            12.0
        } else {
            ((h - body_h) * 0.5).clamp(10.0, 16.0)
        };
        draw_text(
            dc,
            title,
            if title_wraps {
                &engine.fonts.body_wrap
            } else {
                &engine.fonts.body_bold_left
            },
            x + 48.0,
            *y + top_pad,
            text_w,
            title_h,
            fc.ink_primary,
        );
        if !desc.is_empty() {
            draw_text(
                dc,
                desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + top_pad + title_h + 3.0,
                text_w,
                desc_h + 2.0,
                fc.ink_secondary,
            );
        }
        let r_btn = if stack_btn {
            HitRect::new(x + 48.0, *y + 14.0 + body_h + 10.0, (w - 64.0).max(80.0), 32.0)
        } else {
            HitRect::new(x + w - btn_w - 16.0, *y + (h - 32.0) * 0.5, btn_w, 32.0)
        };
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_fluent_btn(dc, r_btn, 4.0, fc, st);
        draw_text(
            dc,
            btn_label,
            &engine.fonts.caption_bold_center,
            r_btn.x,
            r_btn.y,
            r_btn.w,
            r_btn.h,
            btn_color,
        );
        Self::push_named_hit(hits, clip, r_btn, act, &format!("{title} · {btn_label}"), Role::Button);
        *y += h + 8.0;
    }

    pub(super) fn draw_styled_action_btn(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        r: HitRect,
        label: &str,
        style: ActionBtnStyle,
        st: ControlVisualState,
    ) {
        match style {
            ActionBtnStyle::Neutral => {
                Self::draw_fluent_btn(dc, r, 5.0, fc, st);
                draw_text(
                    dc,
                    label,
                    &engine.fonts.caption_bold_center,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    fc.ink_primary,
                );
            }
            ActionBtnStyle::Accent => {
                let bg = match st {
                    ControlVisualState::Hover => {
                        Rgba::lerp(fc.accent, Rgba::new(255, 255, 255, 1.0), 0.12)
                    }
                    ControlVisualState::Pressed => {
                        Rgba::lerp(fc.accent, Rgba::new(0, 0, 0, 1.0), 0.14)
                    }
                    _ => fc.accent,
                };
                fill_round_rect(dc, r.x, r.y, r.w, r.h, 5.0, bg);
                draw_text(
                    dc,
                    label,
                    &engine.fonts.caption_bold_center,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    fc.accent_text,
                );
            }
            ActionBtnStyle::DangerSoft => {
                let bg = match st {
                    ControlVisualState::Hover => {
                        fc.danger.with_alpha(if fc.dark { 0.24 } else { 0.14 })
                    }
                    ControlVisualState::Pressed => {
                        fc.danger.with_alpha(if fc.dark { 0.32 } else { 0.20 })
                    }
                    _ => fc.danger.with_alpha(if fc.dark { 0.16 } else { 0.08 }),
                };
                fill_round_rect(dc, r.x, r.y, r.w, r.h, 5.0, bg);
                stroke_round_rect(
                    dc,
                    r.x + 0.5,
                    r.y + 0.5,
                    (r.w - 1.0).max(1.0),
                    (r.h - 1.0).max(1.0),
                    5.0,
                    1.0,
                    fc.danger.with_alpha(if fc.dark { 0.36 } else { 0.28 }),
                );
                draw_text(
                    dc,
                    label,
                    &engine.fonts.caption_bold_center,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    fc.danger,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_card_dual_action(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        btn1: (&str, ActionBtnStyle, SettingAct),
        btn2: (&str, ActionBtnStyle, SettingAct),
    ) {
        let b1_w = (engine.measure_text_width(btn1.0, &engine.fonts.caption_bold_center, 180.0, 24.0)
            + 28.0)
            .clamp(78.0, 168.0);
        let b2_w = (engine.measure_text_width(btn2.0, &engine.fonts.caption_bold_center, 180.0, 24.0)
            + 28.0)
            .clamp(78.0, 168.0);
        let btns_w = b1_w + 8.0 + b2_w;
        let stack_btns = w < 540.0 || (w - btns_w - 84.0) < 150.0;
        let text_w = if stack_btns {
            (w - 66.0).max(60.0)
        } else {
            (w - btns_w - 84.0).max(80.0)
        };
        let title_wraps =
            engine.measure_text_width(title, &engine.fonts.body_bold_left, 600.0, 22.0) > text_w;
        let title_h = if title_wraps {
            engine
                .measure_text_height(title, &engine.fonts.body_wrap, text_w, 60.0)
                .clamp(20.0, 44.0)
        } else {
            20.0
        };
        let desc_h = if desc.is_empty() {
            0.0
        } else {
            engine
                .measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 120.0)
                .clamp(18.0, 88.0)
        };
        let body_h = title_h + if desc.is_empty() { 0.0 } else { 3.0 + desc_h };
        let h = if stack_btns {
            (14.0 + body_h + 12.0 + 32.0 + 14.0).max(98.0)
        } else {
            (body_h + 26.0).max(66.0)
        };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            if stack_btns { 52.0 } else { h },
            fc.ink_secondary,
        );
        let top_pad = if stack_btns {
            12.0
        } else {
            ((h - body_h) * 0.5).clamp(10.0, 16.0)
        };
        draw_text(
            dc,
            title,
            if title_wraps {
                &engine.fonts.body_wrap
            } else {
                &engine.fonts.body_bold_left
            },
            x + 48.0,
            *y + top_pad,
            text_w,
            title_h,
            fc.ink_primary,
        );
        if !desc.is_empty() {
            draw_text(
                dc,
                desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + top_pad + title_h + 3.0,
                text_w,
                desc_h + 2.0,
                fc.ink_secondary,
            );
        }
        let (r1, r2) = if stack_btns {
            let row_y = *y + 14.0 + body_h + 10.0;
            let avail = (w - 64.0).max(80.0);
            if b1_w + 8.0 + b2_w <= avail {
                (
                    HitRect::new(x + 48.0, row_y, b1_w, 32.0),
                    HitRect::new(x + 48.0 + b1_w + 8.0, row_y, b2_w, 32.0),
                )
            } else {
                let half = ((avail - 8.0) * 0.5).max(36.0);
                (
                    HitRect::new(x + 48.0, row_y, half, 32.0),
                    HitRect::new(x + 48.0 + half + 8.0, row_y, half, 32.0),
                )
            }
        } else {
            let by = *y + (h - 32.0) * 0.5;
            (
                HitRect::new(x + w - 16.0 - btns_w, by, b1_w, 32.0),
                HitRect::new(x + w - 16.0 - b2_w, by, b2_w, 32.0),
            )
        };
        let st1 = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_styled_action_btn(engine, dc, fc, r1, btn1.0, btn1.1, st1);
        Self::push_named_hit(hits, clip, r1, btn1.2, btn1.0, Role::Button);

        let st2 = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_styled_action_btn(engine, dc, fc, r2, btn2.0, btn2.1, st2);
        Self::push_named_hit(hits, clip, r2, btn2.2, btn2.0, Role::Button);
        *y += h + 8.0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_insp_seg(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        opts: &[(&str, bool, SettingAct)],
    ) {
        draw_text(dc, label, &engine.fonts.caption_left, x, *y, w, 18.0, fc.ink_secondary);
        Self::draw_compact_seg(
            hits,
            clip,
            engine,
            dc,
            fc,
            hovered,
            pressed,
            x,
            *y + 21.0,
            w,
            34.0,
            opts,
        );
        *y += 66.0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_insp_toggle(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        on: bool,
        act: SettingAct,
    ) {
        let h = 38.0;
        let r = HitRect::new(x - 4.0, *y, w + 8.0, h);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        if st == ControlVisualState::Hover {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.nav_hover);
        } else if st == ControlVisualState::Pressed {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
        }
        draw_text(
            dc,
            label,
            &engine.fonts.caption_left,
            x,
            *y,
            w - 48.0,
            h,
            fc.ink_primary,
        );
        let prog = with_ui_anim(if on { 1.0 } else { 0.0 }, |anim, en| {
            anim.toggle_progress(UiAnimState::hash_key(&("insp_tog", label)), on, en)
        });
        draw_fluent_toggle(dc, x + w - 40.0, *y + 9.0, prog, pal, st);
        fill_rect(dc, x, *y + h - 0.5, w, 1.0, fc.divider);
        Self::push_named_hit(hits, clip, r, act, label, Role::Toggle(on));
        *y += h + 2.0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_insp_slider(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        val_txt: &str,
        frac: f32,
        is_modified: bool,
        act: SettingAct,
        reset_act: SettingAct,
    ) {
        let sl_idx = if is_modified { hits.len() + 1 } else { hits.len() };
        let is_drag = dragging_slider == Some(&act);
        let st_sl = Self::item_state(sl_idx, hovered, pressed, is_drag);
        let right_pad = if is_modified { 88.0 } else { 64.0 };
        draw_text(
            dc,
            label,
            &engine.fonts.caption_left,
            x,
            *y,
            (w - right_pad).max(60.0),
            18.0,
            fc.ink_primary,
        );
        if is_modified {
            let r_rst = HitRect::new(x + w - 82.0, *y - 1.0, 20.0, 20.0);
            let st_rst = Self::item_state(hits.len(), hovered, pressed, false);
            if st_rst != ControlVisualState::Rest {
                fill_round_rect(dc, r_rst.x, r_rst.y, r_rst.w, r_rst.h, 4.0, fc.card_active);
            }
            draw_text(
                dc,
                "\u{E7A7}",
                &engine.fonts.icon_xs,
                r_rst.x,
                r_rst.y,
                r_rst.w,
                r_rst.h,
                if st_rst != ControlVisualState::Rest {
                    fc.accent
                } else {
                    fc.ink_secondary
                },
            );
            let reset_label = strings(RENDER_LANGUAGE.with(|c| c.get())).btn_reset_defaults;
            Self::push_named_hit(hits, clip, r_rst, reset_act, &format!("{label} · {reset_label}"), Role::Button);
        }
        draw_text(
            dc,
            val_txt,
            &engine.fonts.value_right,
            x + w - 60.0,
            *y,
            60.0,
            18.0,
            fc.accent,
        );
        let sl = HitRect::new(x, *y + 20.0, w, 24.0);
        let fallback_h = if st_sl == ControlVisualState::Hover { 1.0 } else { 0.0 };
        let fallback_p = if matches!(st_sl, ControlVisualState::Pressed | ControlVisualState::Dragging) {
            1.0
        } else {
            0.0
        };
        let (hover_t, press_t) = with_ui_anim((fallback_h, fallback_p), |anim, en| {
            anim.slider_visual_weights(UiAnimState::hash_key(&("slider", label)), st_sl, en)
        });
        draw_fluent_slider_animated(dc, sl.x, sl.y, sl.w, sl.h, frac, pal, st_sl, hover_t, press_t);
        let role = Self::slider_role(&act, frac);
        Self::push_named_hit(hits, clip, sl, act, label, role);
        *y += 50.0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_card_toggle(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        on: bool,
        act: SettingAct,
    ) {
        let show_state_lbl = w >= 320.0;
        let text_w = (w - if show_state_lbl { 136.0 } else { 110.0 }).max(60.0);
        let title_wraps = engine.measure_text_width(title, &engine.fonts.body_bold_left, 600.0, 22.0) > text_w;
        let title_h = if title_wraps {
            engine.measure_text_height(title, &engine.fonts.body_wrap, text_w, 60.0).clamp(20.0, 44.0)
        } else {
            20.0
        };
        let desc_h = if desc.is_empty() {
            0.0
        } else {
            engine.measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 120.0).clamp(18.0, 88.0)
        };
        let h = if desc.is_empty() {
            (title_h + 28.0).max(58.0)
        } else {
            (title_h + desc_h + 26.0).max(64.0)
        };
        let r = HitRect::new(x, *y, w, h);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        let bg = match st {
            ControlVisualState::Hover => fc.card_hover,
            ControlVisualState::Pressed => fc.ctrl_pressed,
            _ => fc.card_bg,
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
        stroke_round_rect(
            dc,
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            6.0,
            1.0,
            fc.card_border,
        );
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            h,
            fc.ink_secondary,
        );
        if desc.is_empty() {
            draw_text(
                dc,
                title,
                if title_wraps { &engine.fonts.body_wrap } else { &engine.fonts.body_bold_left },
                x + 48.0,
                *y + ((h - title_h) * 0.5).max(8.0),
                text_w,
                title_h,
                fc.ink_primary,
            );
        } else {
            let top_pad = ((h - title_h - desc_h - 4.0) * 0.5).clamp(9.0, 14.0);
            draw_text(
                dc,
                title,
                if title_wraps { &engine.fonts.body_wrap } else { &engine.fonts.body_bold_left },
                x + 48.0,
                *y + top_pad,
                text_w,
                title_h,
                fc.ink_primary,
            );
            draw_text(
                dc,
                desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + top_pad + title_h + 3.0,
                text_w,
                desc_h + 2.0,
                fc.ink_secondary,
            );
        }
        if show_state_lbl {
            let lang = strings(RENDER_LANGUAGE.with(|c| c.get()));
            let (on_lbl, off_lbl) = (lang.toggle_on, lang.toggle_off);
            draw_text(
                dc,
                if on { on_lbl } else { off_lbl },
                &engine.fonts.value_right,
                x + w - 90.0,
                *y + (h - 20.0) * 0.5,
                26.0,
                20.0,
                fc.ink_secondary,
            );
        }
        let prog = with_ui_anim(if on { 1.0 } else { 0.0 }, |anim, en| {
            anim.toggle_progress(UiAnimState::hash_key(&("card_tog", title)), on, en)
        });
        draw_fluent_toggle(dc, x + w - 56.0, *y + (h - 20.0) * 0.5, prog, pal, st);
        Self::push_named_hit(hits, clip, r, act, title, Role::Toggle(on));
        *y += h + 8.0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_card_seg(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        opts: &[(&str, bool, SettingAct)],
    ) {
        let avail = (w - 32.0).max(80.0);
        let needed_w = Self::measure_compact_seg_needed_w(engine, opts, 24.0);
        let title_w = engine.measure_text_width(title, &engine.fonts.body_bold_left, 360.0, 24.0);
        let inline_seg_w = needed_w.max(160.0).min(avail * 0.56);
        let seg_h_row2 = Self::draw_compact_seg_height(engine, opts, avail, 34.0);
        let use_two_rows = opts.len() > 3
            || needed_w > (avail * 0.56)
            || w < 420.0
            || 50.0 + title_w + 18.0 + inline_seg_w + 20.0 > w
            || seg_h_row2 > 36.0;
        if use_two_rows {
            let h = 56.0 + seg_h_row2 + 8.0;
            Self::draw_fluent_card(dc, x, *y, w, h, fc);
            draw_text(
                dc,
                icon,
                &engine.fonts.icon_md,
                x + 16.0,
                *y + 12.0,
                26.0,
                28.0,
                fc.ink_secondary,
            );
            draw_text(
                dc,
                title,
                &engine.fonts.body_bold_left,
                x + 50.0,
                *y + 12.0,
                (w - 66.0).max(40.0),
                28.0,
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
                *y + 48.0,
                avail,
                seg_h_row2,
                opts,
            );
            *y += h + 8.0;
        } else {
            let h = 68.0;
            let seg_w = inline_seg_w;
            Self::draw_fluent_card(dc, x, *y, w, h, fc);
            draw_text(
                dc,
                icon,
                &engine.fonts.icon_md,
                x + 16.0,
                *y,
                26.0,
                h,
                fc.ink_secondary,
            );
            draw_text(
                dc,
                title,
                &engine.fonts.body_bold_left,
                x + 50.0,
                *y,
                (w - seg_w - 76.0).max(80.0),
                h,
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
                x + w - 16.0 - seg_w,
                *y + 17.0,
                seg_w,
                34.0,
                opts,
            );
            *y += h + 8.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_card_slider(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        val_txt: &str,
        frac: f32,
        is_modified: bool,
        act: SettingAct,
        reset_act: SettingAct,
    ) {
        let h = 64.0;
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        let mut inner_y = *y + 10.0;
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
            x + 16.0,
            &mut inner_y,
            w - 32.0,
            label,
            val_txt,
            frac,
            is_modified,
            act,
            reset_act,
        );
        *y += h + 8.0;
    }

    pub(super) fn compute_hotkey_subrow_layout(
        card_x: f32,
        sub_top_y: f32,
        card_w: f32,
        label_area_w: f32,
        controls_w: f32,
    ) -> (f32, f32, f32, bool) {
        let lbl_left = card_x + 48.0;
        let ctrl_right = card_x + card_w - 16.0;
        if card_w >= 480.0 && lbl_left + label_area_w + 16.0 + controls_w <= ctrl_right {
            (ctrl_right - controls_w, sub_top_y + 10.0, 46.0, false)
        } else {
            (lbl_left, sub_top_y + 34.0, 72.0, true)
        }
    }

    pub(super) fn measure_inline_recorder_w(
        engine: &RenderEngine,
        binding: Option<HotkeyBinding>,
        is_recording: bool,
        rec_txt: &str,
        add_txt: &str,
    ) -> f32 {
        if is_recording {
            (engine.measure_text_width(rec_txt, &engine.fonts.caption_bold_center, 220.0, 22.0)
                + 24.0)
                .clamp(124.0, 210.0)
        } else if let Some(b) = binding {
            let disp = b.display();
            let pw = (engine.measure_text_width(&disp, &engine.fonts.caption_bold_center, 200.0, 22.0)
                + 22.0)
                .clamp(78.0, 180.0);
            pw + 30.0
        } else {
            (engine.measure_text_width(add_txt, &engine.fonts.caption_center, 180.0, 22.0) + 22.0)
                .clamp(92.0, 152.0)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_keycap_pill(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        r: HitRect,
        label: &str,
        active: bool,
        show_check: bool,
        visual_state: Option<ControlVisualState>,
    ) {
        let st = visual_state.unwrap_or(ControlVisualState::Rest);
        let bg = if active {
            match st {
                ControlVisualState::Hover => fc.accent.with_alpha(if fc.dark { 0.28 } else { 0.19 }),
                ControlVisualState::Pressed => fc.accent.with_alpha(if fc.dark { 0.36 } else { 0.25 }),
                _ => fc.accent.with_alpha(if fc.dark { 0.20 } else { 0.12 }),
            }
        } else {
            match st {
                ControlVisualState::Hover => fc.ctrl_hover,
                ControlVisualState::Pressed => fc.ctrl_pressed,
                _ => fc.ctrl_bg,
            }
        };
        let border = if active {
            fc.accent.with_alpha(if fc.dark { 0.65 } else { 0.55 })
        } else {
            fc.ctrl_border
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
        stroke_round_rect(
            dc,
            r.x + 0.5,
            r.y + 0.5,
            (r.w - 1.0).max(1.0),
            (r.h - 1.0).max(1.0),
            6.0,
            1.0,
            border,
        );
        let fg = if active { fc.accent } else { fc.ink_secondary };
        if show_check && active && r.w > 46.0 {
            draw_text(
                dc,
                "\u{E73E}",
                &engine.fonts.icon_xs,
                r.x + 8.0,
                r.y,
                14.0,
                r.h,
                fg,
            );
            draw_text(
                dc,
                label,
                &engine.fonts.caption_bold_center,
                r.x + 22.0,
                r.y,
                (r.w - 28.0).max(12.0),
                r.h,
                fg,
            );
        } else {
            draw_text(
                dc,
                label,
                if active {
                    &engine.fonts.caption_bold_center
                } else {
                    &engine.fonts.caption_center
                },
                r.x + 6.0,
                r.y,
                (r.w - 12.0).max(12.0),
                r.h,
                fg,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_inline_shortcut_recorder(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: f32,
        w: f32,
        target: RecordTarget,
        binding: Option<HotkeyBinding>,
        is_recording: bool,
        zh_ui: bool,
    ) {
        let rec_txt = if zh_ui {
            "按下组合键… (Esc 取消)"
        } else {
            "Press keys… (Esc)"
        };
        let add_txt = if zh_ui { "+ 自定义热键" } else { "+ Custom shortcut" };

        if is_recording {
            let r_pill = HitRect::new(x, y, w, 26.0);
            fill_round_rect(
                dc,
                r_pill.x,
                r_pill.y,
                r_pill.w,
                r_pill.h,
                6.0,
                fc.card_active,
            );
            stroke_round_rect(
                dc,
                r_pill.x + 0.5,
                r_pill.y + 0.5,
                (r_pill.w - 1.0).max(1.0),
                (r_pill.h - 1.0).max(1.0),
                6.0,
                1.4,
                fc.accent,
            );
            draw_text(
                dc,
                rec_txt,
                &engine.fonts.caption_bold_center,
                r_pill.x + 6.0,
                r_pill.y,
                (r_pill.w - 12.0).max(12.0),
                r_pill.h,
                fc.accent,
            );
            Self::push_scroll_hit(hits, clip, r_pill, SettingAct::RecordHotkey(target), false);
        } else if let Some(b) = binding {
            let pill_w = (w - 30.0).max(48.0);
            let r_pill = HitRect::new(x, y, pill_w, 26.0);
            let st_p = Self::item_state(hits.len(), hovered, pressed, false);
            let disp = b.display();
            Self::draw_keycap_pill(engine, dc, fc, r_pill, &disp, true, false, Some(st_p));
            Self::push_scroll_hit(hits, clip, r_pill, SettingAct::RecordHotkey(target), false);

            let r_clr = HitRect::new(x + pill_w + 4.0, y, 26.0, 26.0);
            let st_c = Self::item_state(hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, r_clr, 6.0, fc, st_c);
            draw_text(
                dc,
                "\u{E711}",
                &engine.fonts.icon_xs,
                r_clr.x,
                r_clr.y,
                r_clr.w,
                r_clr.h,
                fc.ink_secondary,
            );
            Self::push_scroll_hit(hits, clip, r_clr, SettingAct::ClearHotkey(target), false);
        } else {
            let r_add = HitRect::new(x, y, w, 26.0);
            let st_a = Self::item_state(hits.len(), hovered, pressed, false);
            Self::draw_keycap_pill(engine, dc, fc, r_add, add_txt, false, false, Some(st_a));
            Self::push_scroll_hit(hits, clip, r_add, SettingAct::RecordHotkey(target), false);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_card_hotkey_toggle(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        keycap: &str,
        on: bool,
        act: SettingAct,
    ) {
        let show_state_lbl = w >= 320.0;
        let text_w = (w - if show_state_lbl { 136.0 } else { 110.0 }).max(60.0);
        let title_w = engine.measure_text_width(title, &engine.fonts.body_bold_left, 260.0, 22.0);
        let badge_w =
            (engine.measure_text_width(keycap, &engine.fonts.caption_bold_center, 220.0, 20.0) + 18.0)
                .clamp(54.0, (text_w - 8.0).max(54.0));
        let inline_badge = title_w + 10.0 + badge_w <= text_w;
        let desc_h = engine
            .measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 100.0)
            .clamp(18.0, 72.0);
        let badge_below_h = if inline_badge { 0.0 } else { 28.0 };
        let h = (26.0 + 20.0 + 3.0 + desc_h + badge_below_h).max(66.0);
        let r = HitRect::new(x, *y, w, h);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        let bg = match st {
            ControlVisualState::Hover => fc.card_hover,
            ControlVisualState::Pressed => fc.ctrl_pressed,
            _ => fc.card_bg,
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
        stroke_round_rect(
            dc,
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            6.0,
            1.0,
            fc.card_border,
        );
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            h,
            if on { fc.accent } else { fc.ink_secondary },
        );
        let top_pad = ((h - 20.0 - 3.0 - desc_h - badge_below_h) * 0.5).clamp(9.0, 14.0);
        draw_text(
            dc,
            title,
            &engine.fonts.body_bold_left,
            x + 48.0,
            *y + top_pad,
            if inline_badge {
                title_w + 4.0
            } else {
                text_w
            },
            20.0,
            fc.ink_primary,
        );
        if inline_badge {
            Self::draw_keycap_pill(
                engine,
                dc,
                fc,
                HitRect::new(x + 48.0 + title_w + 10.0, *y + top_pad - 2.0, badge_w, 22.0),
                keycap,
                on,
                false,
                None,
            );
        }
        draw_text(
            dc,
            desc,
            &engine.fonts.caption_wrap,
            x + 48.0,
            *y + top_pad + 23.0,
            text_w,
            desc_h + 2.0,
            fc.ink_secondary,
        );
        if !inline_badge {
            Self::draw_keycap_pill(
                engine,
                dc,
                fc,
                HitRect::new(x + 48.0, *y + top_pad + 26.0 + desc_h, badge_w, 22.0),
                keycap,
                on,
                false,
                None,
            );
        }
        if show_state_lbl {
            let lang = strings(RENDER_LANGUAGE.with(|c| c.get()));
            let (on_lbl, off_lbl) = (lang.toggle_on, lang.toggle_off);
            draw_text(
                dc,
                if on { on_lbl } else { off_lbl },
                &engine.fonts.value_right,
                x + w - 90.0,
                *y + (h - 20.0) * 0.5,
                26.0,
                20.0,
                fc.ink_secondary,
            );
        }
        let hk_prog = with_ui_anim(if on { 1.0 } else { 0.0 }, |anim, en| {
            anim.toggle_progress(UiAnimState::hash_key(&("hk_tog", title)), on, en)
        });
        draw_fluent_toggle(
            dc,
            x + w - 56.0,
            *y + (h - 20.0) * 0.5,
            hk_prog,
            pal,
            st,
        );
        Self::push_named_hit(hits, clip, r, act, title, Role::Toggle(on));
        *y += h + 8.0;
    }

    pub(super) fn tile_icon_glyph(tk: QuickTileKind) -> &'static str {
        match tk {
            QuickTileKind::Wifi => "\u{E701}",
            QuickTileKind::Bluetooth => "\u{E702}",
            QuickTileKind::Airplane => "\u{E709}",
            QuickTileKind::PowerMode => "\u{E945}",
            QuickTileKind::NightLight => "\u{E708}",
            QuickTileKind::Projection => "\u{E7F4}",
            QuickTileKind::Accessibility => "\u{E776}",
            QuickTileKind::NearbyShare => "\u{E72D}",
            QuickTileKind::MobileHotspot => "\u{E704}",
            QuickTileKind::Dnd => "\u{EA8F}",
            QuickTileKind::Screenshot => "\u{F407}",
            QuickTileKind::Sleep => "\u{E72E}",
        }
    }

    pub(super) fn compute_reorder_drop_index(
        drag_center_y: f32,
        list_top_y: f32,
        row_pitch: f32,
        count: usize,
    ) -> usize {
        if count <= 1 || row_pitch <= 1.0 {
            return 0;
        }
        (((drag_center_y - list_top_y) / row_pitch).floor() as isize)
            .clamp(0, (count - 1) as isize) as usize
    }

    pub(super) fn reorder_visual_slot(idx: usize, from_idx: usize, target_idx: usize) -> usize {
        if from_idx < target_idx && idx > from_idx && idx <= target_idx {
            idx - 1
        } else if from_idx > target_idx && idx >= target_idx && idx < from_idx {
            idx + 1
        } else {
            idx
        }
    }

    pub(super) fn tile_label<'a>(tk: QuickTileKind, s: &'a Strings) -> &'a str {
        match tk {
            QuickTileKind::Wifi => s.wifi,
            QuickTileKind::Bluetooth => s.bluetooth,
            QuickTileKind::Airplane => s.airplane_mode,
            QuickTileKind::PowerMode => s.power_mode,
            QuickTileKind::NightLight => s.night_light,
            QuickTileKind::Projection => s.projection,
            QuickTileKind::Accessibility => s.accessibility,
            QuickTileKind::NearbyShare => s.nearby_share,
            QuickTileKind::MobileHotspot => s.mobile_hotspot,
            QuickTileKind::Dnd => s.dnd,
            QuickTileKind::Screenshot => s.screenshot,
            QuickTileKind::Sleep => s.sleep_lock,
        }
    }

    pub(super) fn push_scroll_hit(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        rect: HitRect,
        act: SettingAct,
        is_slider: bool,
    ) {
        let top = rect.y.max(clip.0);
        let bottom = (rect.y + rect.h).min(clip.1);
        if bottom - top > 2.0 {
            hits.push(HitItem {
                semantics: None,
                rect: HitRect::new(rect.x, top, rect.w, bottom - top),
                act,
                is_slider,
            });
        }
    }

    pub(super) fn push_named_hit(hits: &mut Vec<HitItem>, clip: (f32, f32), rect: HitRect, act: SettingAct, name: &str, role: crate::accessibility::Role) {
        let pos = hits.len();
        Self::push_scroll_hit(hits, clip, rect, act, matches!(role, crate::accessibility::Role::Slider {..}));
        if let Some(h) = hits.get_mut(pos) { h.semantics = Some((name.to_owned(),role)); }
    }

    pub(super) fn clip_hits_x(hits: &mut Vec<HitItem>, start_idx: usize, min_x: f32, max_x: f32) {
        let mut idx = start_idx;
        while idx < hits.len() {
            let r = hits[idx].rect;
            let left = r.x.max(min_x);
            let right = (r.x + r.w).min(max_x);
            if right - left > 2.0 {
                hits[idx].rect.x = left;
                hits[idx].rect.w = right - left;
                idx += 1;
            } else {
                hits.remove(idx);
            }
        }
    }
}
