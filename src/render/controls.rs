use super::*;

/// Draws a thin WinUI 3 vertical accent indicator pill for NavigationView selected items.
pub fn draw_fluent_nav_indicator(dc: &ID2D1DeviceContext, x: f32, row_y: f32, row_h: f32, accent: Rgba) {
    let ih = 16.0f32.min((row_h - 8.0).max(10.0));
    let iy = row_y + (row_h - ih) * 0.5;
    fill_round_rect(dc, x, iy, 3.0, ih, 1.5, accent);
}

/// Authentic WinUI 3 Fluent slider with dynamic inner thumb expansion (hover) & contraction / thick ring (press/drag).
pub fn draw_fluent_slider(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fraction: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
) {
    let hover_t = if state == ControlVisualState::Hover { 1.0 } else { 0.0 };
    let press_t = if matches!(state, ControlVisualState::Pressed | ControlVisualState::Dragging) {
        1.0
    } else {
        0.0
    };
    draw_fluent_slider_animated(dc, x, y, w, h, fraction, pal, state, hover_t, press_t);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_fluent_slider_animated(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fraction: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
    hover_t: f32,
    press_t: f32,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let f = fraction.clamp(0.0, 1.0);
    let ht = if state == ControlVisualState::Disabled { 0.0 } else { hover_t.clamp(0.0, 1.0) };
    let pt = if state == ControlVisualState::Disabled { 0.0 } else { press_t.clamp(0.0, 1.0) };
    let interact_t = ht.max(pt);
    let cy = y + h * 0.5;
    let track_h = 4.5f32;
    let dark = pal.text_primary.r > 0.7;
    let track_rest = if dark {
        Rgba::new(255, 255, 255, 0.18)
    } else {
        Rgba::new(15, 23, 42, 0.15)
    };
    let track_active_bg = if dark {
        Rgba::new(255, 255, 255, 0.24)
    } else {
        Rgba::new(15, 23, 42, 0.20)
    };
    let track_col = if state == ControlVisualState::Disabled {
        pal.text_secondary.with_alpha(0.16)
    } else {
        Rgba::lerp(track_rest, track_active_bg, interact_t)
    };
    fill_round_rect(dc, x, cy - track_h * 0.5, w, track_h, track_h * 0.5, track_col);

    let accent_hover = Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.08);
    let accent_press = Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.08);
    let active_col = if state == ControlVisualState::Disabled {
        pal.text_secondary.with_alpha(0.30)
    } else {
        Rgba::lerp(Rgba::lerp(pal.accent, accent_hover, ht), accent_press, pt)
    };
    if state != ControlVisualState::Disabled || f > 0.001 {
        let fill_w = (w * f).max(track_h).min(w);
        fill_round_rect(dc, x, cy - track_h * 0.5, fill_w, track_h, track_h * 0.5, active_col);
    }

    let knob_w: f32 = 16.0 + 1.0 * ht + 1.0 * pt;
    let knob_h: f32 = knob_w;
    let knob_r: f32 = knob_w * 0.5;
    let thumb_pad = (knob_w * 0.5).min(w * 0.5);
    let tx = x + (w * f).clamp(thumb_pad, (w - thumb_pad).max(thumb_pad));
    let kl = tx - knob_w * 0.5;
    let kt = cy - knob_h * 0.5;
    let outer_fill = match (state, dark) {
        (ControlVisualState::Disabled, true) => Rgba::new(190, 194, 204, 0.68),
        (ControlVisualState::Disabled, false) => Rgba::new(250, 251, 254, 0.88),
        _ => Rgba::new(255, 255, 255, 0.99),
    };
    let rest_stroke = if dark {
        Rgba::new(0, 0, 0, 0.28)
    } else {
        Rgba::new(15, 23, 42, 0.18)
    };
    let hover_stroke = if dark {
        Rgba::new(0, 0, 0, 0.34)
    } else {
        Rgba::new(15, 23, 42, 0.26)
    };
    let press_stroke = pal.accent;
    let outer_stroke = if state == ControlVisualState::Disabled {
        rest_stroke
    } else {
        Rgba::lerp(Rgba::lerp(rest_stroke, hover_stroke, ht), press_stroke, pt)
    };
    let stroke_w = 1.0;
    fill_round_rect(dc, kl, kt, knob_w, knob_h, knob_r, outer_fill);
    stroke_round_rect(
        dc,
        kl + 0.5,
        kt + 0.5,
        knob_w - 1.0,
        knob_h - 1.0,
        (knob_r - 0.5).max(0.0),
        stroke_w,
        outer_stroke,
    );
}

/// macOS Control Center-style 28px sculpted capsule slider with integrated fill pill & grip mark.
#[allow(dead_code, clippy::too_many_arguments)]
pub fn draw_capsule_slider_animated(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fraction: f32,
    pal: &ThemePalette,
    dark: bool,
    state: ControlVisualState,
    hover_t: f32,
    press_t: f32,
) {
    if w <= 2.0 || h <= 2.0 {
        return;
    }
    let f = fraction.clamp(0.0, 1.0);
    let ht = if state == ControlVisualState::Disabled { 0.0 } else { hover_t.clamp(0.0, 1.0) };
    let pt = if state == ControlVisualState::Disabled { 0.0 } else { press_t.clamp(0.0, 1.0) };
    let interact_t = ht.max(pt);
    let r = h * 0.5;

    let track_bg = if dark {
        Rgba::new(255, 255, 255, 0.075 + 0.025 * interact_t)
    } else {
        Rgba::new(118, 118, 128, 0.13 + 0.03 * interact_t)
    };
    let track_rim = if dark {
        Rgba::new(255, 255, 255, 0.08 + 0.04 * interact_t)
    } else {
        Rgba::new(15, 23, 42, 0.055)
    };
    fill_round_rect(dc, x, y, w, h, r, track_bg);
    stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, (r - 0.5).max(1.0), 1.0, track_rim);

    let pad = 2.0;
    let inner_h = (h - pad * 2.0).max(4.0);
    let inner_r = inner_h * 0.5;
    let max_fw = (w - pad * 2.0).max(inner_h);
    let fill_w = (max_fw * f).clamp(inner_h, max_fw);
    let fx = x + pad;
    let fy = y + pad;

    if dark {
        let cap_col = pal.accent.with_alpha(0.24 + 0.12 * ht + 0.10 * pt);
        fill_round_rect(dc, fx, fy, fill_w, inner_h, inner_r, cap_col);
        stroke_round_rect(
            dc,
            fx + 0.5,
            fy + 0.5,
            (fill_w - 1.0).max(1.0),
            (inner_h - 1.0).max(1.0),
            (inner_r - 0.5).max(1.0),
            1.0,
            Rgba::new(255, 255, 255, 0.16 + 0.08 * interact_t),
        );
    } else {
        fill_round_rect(
            dc,
            fx,
            fy + 1.0,
            fill_w,
            inner_h,
            inner_r,
            Rgba::new(0, 0, 0, 0.09),
        );
        let cap_col = Rgba::lerp(
            Rgba::new(255, 255, 255, 0.98),
            pal.accent,
            0.05 + 0.06 * interact_t,
        );
        fill_round_rect(dc, fx, fy, fill_w, inner_h, inner_r, cap_col);
        stroke_round_rect(
            dc,
            fx + 0.5,
            fy + 0.5,
            (fill_w - 1.0).max(1.0),
            (inner_h - 1.0).max(1.0),
            (inner_r - 0.5).max(1.0),
            1.0,
            Rgba::new(15, 23, 42, 0.05),
        );
    }

    // Precision vertical pill grip mark near right cap of fill
    let grip_x = (fx + fill_w - 7.5).max(fx + inner_r - 1.5);
    let grip_h = (inner_h - 10.0).max(8.0);
    let grip_y = fy + (inner_h - grip_h) * 0.5;
    let grip_col = if dark {
        Rgba::new(255, 255, 255, 0.45 + 0.35 * interact_t)
    } else {
        pal.accent.with_alpha(0.55 + 0.35 * interact_t)
    };
    fill_round_rect(dc, grip_x, grip_y, 2.5, grip_h, 1.25, grip_col);
}

pub fn draw_fluent_focus_ring(dc: &ID2D1DeviceContext, r: HitRect, outer_r: f32, pal: &ThemePalette) {
    if r.w <= 2.0 || r.h <= 2.0 {
        return;
    }
    let dark = pal.text_primary.r > 0.5;
    let rad = (outer_r - 1.5).max(3.0);
    let ow = (r.w - 2.5).max(1.0);
    let oh = (r.h - 2.5).max(1.0);
    let outer_color = if dark { Rgba::new(12, 14, 18, 0.88) } else { Rgba::new(18, 20, 26, 0.92) };
    stroke_round_rect(
        dc, r.x + 1.25, r.y + 1.25, ow, oh, rad.min(ow * 0.5).min(oh * 0.5), 1.5, outer_color,
    );

    let iw = (r.w - 5.0).max(1.0);
    let ih = (r.h - 5.0).max(1.0);
    let inner_rad = (rad - 1.25).max(2.0).min(iw * 0.5).min(ih * 0.5);
    stroke_round_rect(dc, r.x + 2.5, r.y + 2.5, iw, ih, inner_rad, 1.5, Rgba::new(255, 255, 255, 0.96));
}

pub fn draw_slider(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fraction: f32,
    pal: &ThemePalette,
    hovered: bool,
) {
    draw_fluent_slider(
        dc,
        x,
        y,
        w,
        h,
        fraction,
        pal,
        if hovered {
            ControlVisualState::Hover
        } else {
            ControlVisualState::Rest
        },
    );
}

/// Tahoe-styled 40x20 toggle switch with neutral track & elevated pure-white dome knob.
pub fn draw_fluent_toggle(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    on_progress: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
) {
    let w = 40.0;
    let h = 20.0;
    let p = on_progress.clamp(0.0, 1.0);
    let dark = pal.text_primary.r > 0.6;
    let off_base = Rgba::new(120, 120, 128, if dark { 0.38 } else { 0.26 });
    let track_off = match state {
        ControlVisualState::Hover => Rgba::new(120, 120, 128, if dark { 0.48 } else { 0.33 }),
        ControlVisualState::Pressed => Rgba::new(120, 120, 128, if dark { 0.54 } else { 0.38 }),
        _ => off_base,
    };
    let track_on = match state {
        ControlVisualState::Hover => Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.10),
        ControlVisualState::Pressed => Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.10),
        _ => pal.accent,
    };
    let track_col = Rgba::lerp(track_off, track_on, p);
    fill_round_rect(dc, x, y, w, h, h * 0.5, track_col);
    if p < 0.85 {
        let rim = if dark {
            Rgba::new(255, 255, 255, (1.0 - p) * 0.14)
        } else {
            Rgba::new(15, 23, 42, (1.0 - p) * 0.12)
        };
        stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, (h - 1.0) * 0.5, 1.0, rim);
    }

    let knob_h = match state {
        ControlVisualState::Hover => 15.6,
        ControlVisualState::Pressed => 14.6,
        _ => 15.0,
    };
    let base_knob_w = match state {
        ControlVisualState::Pressed => 18.0,
        _ => knob_h,
    };
    let travel_stretch = 4.0 * p * (1.0 - p);
    let knob_w = base_knob_w + travel_stretch * 3.2;
    let pad = (h - knob_h) * 0.5;
    let kx = x + pad + (w - pad * 2.0 - knob_w) * p;
    let ky = y + pad;
    fill_round_rect(
        dc,
        kx,
        ky + 0.9,
        knob_w,
        knob_h,
        knob_h * 0.5,
        Rgba::new(0, 0, 0, if dark { 0.28 } else { 0.18 }),
    );
    fill_round_rect(dc, kx, ky, knob_w, knob_h, knob_h * 0.5, Rgba::new(255, 255, 255, 0.98));
}

pub fn draw_toggle_switch(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    on_progress: f32,
    pal: &ThemePalette,
) {
    let w = 44.0;
    let h = 22.0;
    let p = on_progress.clamp(0.0, 1.0);
    let track_col = Rgba::lerp(pal.switch_off, pal.accent, p);
    fill_round_rect(dc, x, y, w, h, 11.0, track_col);
    if p < 0.5 {
        stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 10.5, 1.0, pal.border);
    }
    let knob_d = 16.0;
    let kx = x + 3.0 + (w - 6.0 - knob_d) * p;
    let ky = y + (h - knob_d) * 0.5;
    let knob_col = if p > 0.5 { pal.accent_text } else { pal.text_primary };
    fill_round_rect(dc, kx, ky, knob_d, knob_d, knob_d * 0.5, knob_col);
}

pub fn draw_tooltip_bubble(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    text: &str,
    anchor_cx: f32,
    anchor_y: f32,
    point_down: bool,
    min_x: f32,
    max_x: f32,
    pal: &ThemePalette,
) -> D2D_RECT_F {
    let fmt = &engine.fonts.caption_bold;
    let max_w = (max_x - min_x).max(24.0).min(320.0);
    let min_w = 48.0f32.min(max_w);
    let measured = engine.measure_text_width(text, fmt, (max_w - 20.0).max(8.0), 24.0);
    let tw = (measured + 22.0).clamp(min_w, max_w);
    let th = 26.0;
    let tx = (anchor_cx - tw * 0.5).clamp(min_x, (max_x - tw).max(min_x));
    let ty = if point_down { anchor_y - th - 6.0 } else { anchor_y + 6.0 };
    let rad = 9.0f32.min(tw * 0.5).min(th * 0.5);
    let (hw, ph) = (5.0f32, 5.0f32);
    let margin = rad + hw + 1.0;
    let (px, hw) = if tw >= 2.0 * margin {
        (anchor_cx.clamp(tx + margin, (tx + tw - margin).max(tx + margin)), hw)
    } else {
        (tx + tw * 0.5, (tw * 0.5 - rad - 1.0).max(0.0))
    };
    draw_soft_shadow(dc, tx, ty, tw, th, rad, 0.45);
    let rect = D2D_RECT_F { left: tx, top: ty, right: tx + tw, bottom: ty + th };
    let inset = D2D_RECT_F {
        left: rect.left + 0.5,
        top: rect.top + 0.5,
        right: rect.right - 0.5,
        bottom: rect.bottom - 0.5,
    };
    let inner_rad = (rad - 0.5).max(0.0);
    if let (Ok(fill), Ok(outline)) = (
        tooltip_path(&engine.d2d_factory, rect, rad, px, hw, ph, point_down),
        tooltip_path(&engine.d2d_factory, inset, inner_rad, px, hw - 0.25, ph - 0.25, point_down),
    ) {
        if let Some(b) = brush(dc, pal.tooltip_bg) {
            unsafe { dc.FillGeometry(&fill, &b, None) };
        }
        if let Some(b) = brush(dc, pal.border) {
            unsafe { dc.DrawGeometry(&outline, &b, 1.0, None) };
        }
    } else {
        fill_round_rect(dc, tx, ty, tw, th, rad, pal.tooltip_bg);
        stroke_round_rect(dc, inset.left, inset.top, tw - 1.0, th - 1.0, inner_rad, 1.0, pal.border);
    }
    draw_text_clipped(dc, text, fmt, tx + 10.0, ty, (tw - 20.0).max(1.0), th, pal.text_primary);
    if point_down {
        D2D_RECT_F { left: tx, top: ty, right: tx + tw, bottom: ty + th + ph }
    } else {
        D2D_RECT_F { left: tx, top: ty - ph, right: tx + tw, bottom: ty + th }
    }
}

fn tooltip_path(
    factory: &ID2D1Factory,
    bounds: D2D_RECT_F,
    radius: f32,
    px: f32,
    hw: f32,
    ph: f32,
    point_down: bool,
) -> windows::core::Result<ID2D1PathGeometry> {
    let D2D_RECT_F { left, top, right, bottom } = bounds;
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let line_to = |x, y| sink.AddLine(D2D_POINT_2F { x, y });
        let arc_to = |x, y| {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x, y },
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        };
        sink.BeginFigure(D2D_POINT_2F { x: left + radius, y: top }, D2D1_FIGURE_BEGIN_FILLED);
        if !point_down {
            line_to(px - hw, top);
            line_to(px, top - ph);
            line_to(px + hw, top);
        }
        line_to(right - radius, top);
        arc_to(right, top + radius);
        line_to(right, bottom - radius);
        arc_to(right - radius, bottom);
        if point_down {
            line_to(px + hw, bottom);
            line_to(px, bottom + ph);
            line_to(px - hw, bottom);
        }
        line_to(left + radius, bottom);
        arc_to(left, bottom - radius);
        line_to(left, top + radius);
        arc_to(left + radius, top);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(path)
    }
}

pub fn indeterminate_bar_segments(phase_sec: f32) -> [(f32, f32); 2] {
    let p = (phase_sec.rem_euclid(2.0)) / 2.0;
    let calc = |u: f32| -> (f32, f32) {
        if u <= 0.0 || u >= 1.0 {
            return (0.0, 0.0);
        }
        let head = (1.35 * u * (2.0 - u)).clamp(0.0, 1.0);
        let tail = (1.35 * ((u - 0.16).max(0.0)).powf(1.45)).clamp(0.0, 1.0);
        if head > tail {
            (tail, head)
        } else {
            (0.0, 0.0)
        }
    };
    let s1 = calc((p / 0.65).clamp(0.0, 1.0));
    let u2 = ((p - 0.42).rem_euclid(1.0) / 0.65).clamp(0.0, 1.0);
    let s2 = if p >= 0.42 { calc(u2) } else { (0.0, 0.0) };
    [s1, s2]
}

pub fn draw_indeterminate_bar(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    phase_sec: f32,
    accent: Rgba,
    track: Rgba,
) {
    if w <= 1.0 || h <= 0.1 {
        return;
    }
    let rad = h * 0.5;
    fill_round_rect(dc, x, y, w, h, rad, track);
    for (s, e) in indeterminate_bar_segments(phase_sec) {
        if e - s > 0.01 {
            let sx = x + w * s;
            let sw = (w * (e - s)).max(h);
            fill_round_rect(dc, sx, y, sw.min((x + w - sx).max(0.0)), h, rad, accent);
        }
    }
}

pub fn draw_spinner_ring(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    radius: f32,
    stroke: f32,
    phase_sec: f32,
    color: Rgba,
) {
    let r = radius.max(2.0);
    stroke_round_rect(
        dc,
        cx - r,
        cy - r,
        r * 2.0,
        r * 2.0,
        r,
        stroke,
        color.with_alpha(color.a * 0.22),
    );
    let rot_rad = phase_sec * 1.25 * std::f32::consts::TAU;
    let breath = (phase_sec * 2.6).sin() * 0.5 + 0.5;
    let sweep_deg = 85.0 + breath * 170.0;
    let sweep_rad = sweep_deg.to_radians();
    let start_rad = rot_rad;
    let end_rad = start_rad + sweep_rad;

    let p0 = D2D_POINT_2F {
        x: cx + r * start_rad.cos(),
        y: cy + r * start_rad.sin(),
    };
    let p1 = D2D_POINT_2F {
        x: cx + r * end_rad.cos(),
        y: cy + r * end_rad.sin(),
    };

    if let (Ok(geo), Some(b)) = (
        unsafe { engine.d2d_factory.CreatePathGeometry() },
        brush(dc, color),
    ) {
        let stroke_style = engine
            .d2d_factory
            .cast::<ID2D1Factory>()
            .ok()
            .and_then(|f| cached_round_cap_stroke_style(&f));
        unsafe {
            if let Ok(sink) = geo.Open() {
                sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: p1,
                    size: D2D_SIZE_F { width: r, height: r },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: if sweep_deg >= 180.0 {
                        D2D1_ARC_SIZE_LARGE
                    } else {
                        D2D1_ARC_SIZE_SMALL
                    },
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();
                dc.DrawGeometry(&geo, &b, stroke, stroke_style.as_ref());
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_rotating_text(
    dc: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    angle_deg: f32,
    color: Rgba,
) {
    if angle_deg.abs() < 0.05 {
        draw_text(dc, text, fmt, x, y, w, h, color);
        return;
    }
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let rad = angle_deg.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();
    let rot = Matrix3x2 {
        M11: cos,
        M12: sin,
        M21: -sin,
        M22: cos,
        M31: cx - cx * cos + cy * sin,
        M32: cy - cx * sin - cy * cos,
    };
    unsafe {
        let mut prev = Matrix3x2::default();
        dc.GetTransform(&mut prev);
        let combined = Matrix3x2 {
            M11: rot.M11 * prev.M11 + rot.M12 * prev.M21,
            M12: rot.M11 * prev.M12 + rot.M12 * prev.M22,
            M21: rot.M21 * prev.M11 + rot.M22 * prev.M21,
            M22: rot.M21 * prev.M12 + rot.M22 * prev.M22,
            M31: rot.M31 * prev.M11 + rot.M32 * prev.M21 + prev.M31,
            M32: rot.M31 * prev.M12 + rot.M32 * prev.M22 + prev.M32,
        };
        dc.SetTransform(&combined);
        draw_text(dc, text, fmt, x, y, w, h, color);
        dc.SetTransform(&prev);
    }
}
