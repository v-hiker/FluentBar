use super::*;

/// Returns authentic Windows 11 4-level + muted volume glyph from Segoe Fluent Icons.
pub fn volume_level_glyph(vol: f32, muted: bool) -> &'static str {
    if muted || vol < 0.01 {
        "\u{E74F}"
    } else if vol < 0.25 {
        "\u{E992}"
    } else if vol < 0.55 {
        "\u{E993}"
    } else if vol < 0.85 {
        "\u{E994}"
    } else {
        "\u{E767}"
    }
}

/// Returns authentic Windows 11 11-step horizontal battery glyph (`EBA0..=EBB5`).
pub fn battery_level_glyph(percent: u8, charging: bool) -> &'static str {
    const DISCHARGING: [&str; 11] = [
        "\u{EBA0}", "\u{EBA1}", "\u{EBA2}", "\u{EBA3}", "\u{EBA4}", "\u{EBA5}",
        "\u{EBA6}", "\u{EBA7}", "\u{EBA8}", "\u{EBA9}", "\u{EBAA}",
    ];
    const CHARGING: [&str; 11] = [
        "\u{EBAB}", "\u{EBAC}", "\u{EBAD}", "\u{EBAE}", "\u{EBAF}", "\u{EBB0}",
        "\u{EBB1}", "\u{EBB2}", "\u{EBB3}", "\u{EBB4}", "\u{EBB5}",
    ];
    let idx = ((percent.min(100) as usize + 5) / 10).min(10);
    if charging { CHARGING[idx] } else { DISCHARGING[idx] }
}

fn cached_start_emblem_geometry(factory: &windows::Win32::Graphics::Direct2D::ID2D1Factory) -> Option<ID2D1PathGeometry> {
    let fraw = factory.as_raw() as usize;
    if let Some(hit) = START_EMBLEM_UNIT_GEO.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().and_then(|(r, geo)| (*r == fraw).then(|| geo.clone())))
    }) {
        return Some(hit);
    }
    let pt = |vx: f32, vy: f32| D2D_POINT_2F { x: vx, y: vy };
    let arc_cw = |r: f32, target: D2D_POINT_2F| D2D1_ARC_SEGMENT {
        point: target,
        size: D2D_SIZE_F { width: r, height: r },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    };
    unsafe {
        let geo = factory.CreatePathGeometry().ok()?;
        let sink = geo.Open().ok()?;
        let r = 0.5f32;
        // Bottom-left pane (outer corner BL rounded)
        sink.BeginFigure(pt(5.5, 11.5), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(pt(0.5, 11.5));
        sink.AddArc(&arc_cw(r, pt(0.0, 11.0)));
        sink.AddLine(pt(0.0, 6.0));
        sink.AddLine(pt(5.5, 6.0));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);

        // Bottom-right pane (outer corner BR rounded)
        sink.BeginFigure(pt(11.5, 11.0), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddArc(&arc_cw(r, pt(11.0, 11.5)));
        sink.AddLine(pt(6.0, 11.5));
        sink.AddLine(pt(6.0, 6.0));
        sink.AddLine(pt(11.5, 6.0));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);

        // Top-left pane (outer corner TL rounded)
        sink.BeginFigure(pt(5.5, 5.5), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(pt(0.0, 5.5));
        sink.AddLine(pt(0.0, 0.5));
        sink.AddArc(&arc_cw(r, pt(0.5, 0.0)));
        sink.AddLine(pt(5.5, 0.0));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);

        // Top-right pane (outer corner TR rounded)
        sink.BeginFigure(pt(11.0, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddArc(&arc_cw(r, pt(11.5, 0.5)));
        sink.AddLine(pt(11.5, 5.5));
        sink.AddLine(pt(6.0, 5.5));
        sink.AddLine(pt(6.0, 0.0));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);

        let _ = sink.Close();
        START_EMBLEM_UNIT_GEO.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                *g = Some((fraw, geo.clone()));
            }
        });
        Some(geo)
    }
}

fn cached_start_emblem_brush(
    dc: &ID2D1DeviceContext,
    c_start: Rgba,
    c_end: Rgba,
) -> Option<ID2D1LinearGradientBrush> {
    let dc_raw = dc.as_raw() as usize;
    let s_bits = rgba_bits(c_start);
    let e_bits = rgba_bits(c_end);
    let key = (
        dc_raw,
        [
            s_bits[0], s_bits[1], s_bits[2], s_bits[3],
            e_bits[0], e_bits[1], e_bits[2], e_bits[3],
        ],
    );
    if let Some(hit) = START_EMBLEM_GRAD_CACHE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.iter().find(|(k, _)| *k == key).map(|(_, b)| b.clone()))
    }) {
        return Some(hit);
    }
    let stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: c_start.to_d2d() },
        D2D1_GRADIENT_STOP { position: 0.75, color: c_end.to_d2d() },
        D2D1_GRADIENT_STOP { position: 1.0, color: c_end.to_d2d() },
    ];
    unsafe {
        let col1 = dc
            .CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            )
            .ok()?;
        let col: ID2D1GradientStopCollection = col1.cast().ok()?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: 1.74259, y: 0.0 },
            endPoint: D2D_POINT_2F { x: 9.23502, y: 11.5 },
        };
        let lgb = dc.CreateLinearGradientBrush(&props, None, &col).ok()?;
        START_EMBLEM_GRAD_CACHE.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                if g.len() >= 8 {
                    g.remove(0);
                }
                g.push((key, lgb.clone()));
            }
        });
        Some(lgb)
    }
}

/// Draws the authentic Windows 11 4-pane Start emblem matching WindowsLogo.svg
/// (outer corners rounded, inner cross sharp 90°, continuous diagonal cyan-to-azure linear gradient).
pub fn draw_win11_start_emblem(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    dark: bool,
    hovered: bool,
    pressed: bool,
) {
    let sc = if pressed { 0.86 } else if hovered { 1.04 } else { 1.0 };
    let hover_t = if hovered && !pressed { 1.0 } else { 0.0 };
    draw_win11_start_emblem_animated(dc, cx, cy, size, dark, sc, hover_t);
}

/// Smoothly interpolated Windows 11 Start emblem driven by continuous spring scale & hover factors.
pub fn draw_win11_start_emblem_animated(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    dark: bool,
    scale_mul: f32,
    hover_t: f32,
) {
    let total = size * scale_mul.clamp(0.75, 1.35);
    let u = total / 11.5;
    let x0 = cx - total * 0.5;
    let y0 = cy - total * 0.5;
    let r = (0.5 * u).max(0.4);
    let boost = 0.06 * hover_t.clamp(0.0, 1.0);
    let lerp_white = |c: Rgba, t: f32| -> Rgba {
        if t <= 0.001 { c } else { Rgba::lerp(c, Rgba::new(255, 255, 255, 1.0), t) }
    };
    let (c_start, c_end) = if dark {
        (
            lerp_white(Rgba::new(100, 218, 255, 1.0), boost),
            lerp_white(Rgba::new(15, 134, 228, 1.0), boost),
        )
    } else {
        (
            lerp_white(Rgba::new(77, 210, 255, 1.0), boost),
            lerp_white(Rgba::new(0, 120, 212, 1.0), boost),
        )
    };

    unsafe {
        if let Ok(factory) = dc.GetFactory() {
            if let Some(geo) = cached_start_emblem_geometry(&factory) {
                let mut prev = Matrix3x2::default();
                dc.GetTransform(&mut prev);
                let combined = Matrix3x2 {
                    M11: u * prev.M11,
                    M12: u * prev.M12,
                    M21: u * prev.M21,
                    M22: u * prev.M22,
                    M31: x0 * prev.M11 + y0 * prev.M21 + prev.M31,
                    M32: x0 * prev.M12 + y0 * prev.M22 + prev.M32,
                };
                dc.SetTransform(&combined);
                if let Some(lgb) = cached_start_emblem_brush(dc, c_start, c_end) {
                    if let Ok(b) = lgb.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>() {
                        dc.FillGeometry(&geo, &b, None);
                        dc.SetTransform(&prev);
                        return;
                    }
                }
                if let Some(b) = brush(dc, c_end) {
                    dc.FillGeometry(&geo, &b, None);
                    dc.SetTransform(&prev);
                    return;
                }
                dc.SetTransform(&prev);
            }
        }
    }

    let q = 5.5 * u;
    let gap = 0.5 * u;
    fill_round_rect(dc, x0, y0, q, q, r, c_start);
    fill_round_rect(dc, x0 + q + gap, y0, q, q, r, Rgba::lerp(c_start, c_end, 0.5));
    fill_round_rect(dc, x0, y0 + q + gap, q, q, r, Rgba::lerp(c_start, c_end, 0.65));
    fill_round_rect(dc, x0 + q + gap, y0 + q + gap, q, q, r, c_end);
}

/// Draws a crisp anti-aliased Windows 11 magnifying glass search icon centered at `(cx, cy)`.
pub(super) fn cached_round_cap_stroke_style(factory: &ID2D1Factory) -> Option<ID2D1StrokeStyle> {
    let fraw = factory.as_raw() as usize;
    if let Some(hit) = ROUND_CAP_STROKE_STYLE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|(f, _)| *f == fraw).map(|(_, s)| s.clone()))
    }) {
        return Some(hit);
    }
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        ..Default::default()
    };
    let style = unsafe { factory.CreateStrokeStyle(&props, None).ok()? };
    ROUND_CAP_STROKE_STYLE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((fraw, style.clone()));
        }
    });
    Some(style)
}

fn cached_round_join_stroke_style(factory: &ID2D1Factory) -> Option<ID2D1StrokeStyle> {
    let fraw = factory.as_raw() as usize;
    if let Some(hit) = ROUND_JOIN_STROKE_STYLE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|(f, _)| *f == fraw).map(|(_, s)| s.clone()))
    }) {
        return Some(hit);
    }
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        ..Default::default()
    };
    let style = unsafe { factory.CreateStrokeStyle(&props, None).ok()? };
    ROUND_JOIN_STROKE_STYLE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((fraw, style.clone()));
        }
    });
    Some(style)
}

/// Computes the 3 polyline vertices of a centroid-locked chevron at `(cx, cy)`.
/// `0°` points down (`v`), `180°` points up (`^`), `-90°` points right (`>`), `+90°` points left (`<`).
pub(crate) fn chevron_points(cx: f32, cy: f32, size: f32, angle_deg: f32) -> [(f32, f32); 3] {
    let hw = size * 0.44;
    let hh = size * 0.22;
    let rad = angle_deg.to_radians();
    let (sin, cos) = rad.sin_cos();
    let rot = |lx: f32, ly: f32| -> (f32, f32) { (cx + lx * cos - ly * sin, cy + lx * sin + ly * cos) };
    [rot(-hw, -hh), rot(0.0, hh), rot(hw, -hh)]
}

fn cached_unit_chevron_geo(factory: &ID2D1Factory) -> Option<ID2D1PathGeometry> {
    let fraw = factory.as_raw() as usize;
    if let Some(hit) = UNIT_CHEVRON_GEO.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|(f, _)| *f == fraw).map(|(_, geo)| geo.clone()))
    }) {
        return Some(hit);
    }
    let geo = unsafe { factory.CreatePathGeometry().ok()? };
    unsafe {
        let sink = geo.Open().ok()?;
        sink.BeginFigure(D2D_POINT_2F { x: -0.44, y: -0.22 }, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLine(D2D_POINT_2F { x: 0.0, y: 0.22 });
        sink.AddLine(D2D_POINT_2F { x: 0.44, y: -0.22 });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close().ok()?;
    }
    UNIT_CHEVRON_GEO.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((fraw, geo.clone()));
        }
    });
    Some(geo)
}

pub(super) fn draw_chevron_with_brush(
    dc: &ID2D1DeviceContext,
    b: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    size: f32,
    stroke_w: f32,
    angle_deg: f32,
) {
    let eff_size = size.max(1e-3);
    unsafe {
        if let Ok(factory) = dc.GetFactory() {
            if let Some(geo) = cached_unit_chevron_geo(&factory) {
                let (sin, cos) = angle_deg.to_radians().sin_cos();
                let local_to_world = Matrix3x2 {
                    M11: eff_size * cos,
                    M12: eff_size * sin,
                    M21: -eff_size * sin,
                    M22: eff_size * cos,
                    M31: cx,
                    M32: cy,
                };
                let mut prev = Matrix3x2::default();
                dc.GetTransform(&mut prev);
                let combined = Matrix3x2 {
                    M11: local_to_world.M11 * prev.M11 + local_to_world.M12 * prev.M21,
                    M12: local_to_world.M11 * prev.M12 + local_to_world.M12 * prev.M22,
                    M21: local_to_world.M21 * prev.M11 + local_to_world.M22 * prev.M21,
                    M22: local_to_world.M21 * prev.M12 + local_to_world.M22 * prev.M22,
                    M31: local_to_world.M31 * prev.M11 + local_to_world.M32 * prev.M21 + prev.M31,
                    M32: local_to_world.M31 * prev.M12 + local_to_world.M32 * prev.M22 + prev.M32,
                };
                let style = cached_round_join_stroke_style(&factory);
                dc.SetTransform(&combined);
                dc.DrawGeometry(&geo, b, stroke_w / eff_size, style.as_ref());
                dc.SetTransform(&prev);
                return;
            }
            let [p0, p1, p2] = chevron_points(cx, cy, size, angle_deg);
            let style = cached_round_cap_stroke_style(&factory);
            let dp0 = D2D_POINT_2F { x: p0.0, y: p0.1 };
            let dp1 = D2D_POINT_2F { x: p1.0, y: p1.1 };
            let dp2 = D2D_POINT_2F { x: p2.0, y: p2.1 };
            dc.DrawLine(dp0, dp1, b, stroke_w, style.as_ref());
            dc.DrawLine(dp1, dp2, b, stroke_w, style.as_ref());
        }
    }
}

/// Draws a crisp centroid-locked vector chevron rotated smoothly by `angle_deg` (`0°` = down, `180°` = up).
pub fn draw_animated_chevron(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    stroke_w: f32,
    angle_deg: f32,
    color: Rgba,
) {
    if let Some(b) = brush(dc, color) {
        draw_chevron_with_brush(dc, &b, cx, cy, size, stroke_w, angle_deg);
    }
}

pub fn draw_win11_search_icon(dc: &ID2D1DeviceContext, cx: f32, cy: f32, size: f32, color: Rgba) {
    draw_win11_search_icon_animated(dc, cx, cy, size, color, 0.0, 0.0);
}

pub fn draw_win11_search_icon_animated(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    color: Rgba,
    hover_t: f32,
    press_t: f32,
) {
    let ht = hover_t.clamp(0.0, 1.0);
    let pt = press_t.clamp(0.0, 1.0);
    let eff_size = size * (1.0 + 0.05 * ht - 0.12 * pt);
    let angle_deg = -7.0 * ht;
    let draw_inner = || {
        let lens_d = eff_size * 0.66;
        let lens_r = lens_d * 0.5;
        let lens_cx = cx - eff_size * 0.12;
        let lens_cy = cy - eff_size * 0.12;
        let stroke = (eff_size * 0.11).clamp(1.3, 2.2);

        stroke_round_rect(
            dc,
            lens_cx - lens_r,
            lens_cy - lens_r,
            lens_d,
            lens_d,
            lens_r,
            stroke,
            color,
        );

        if let Some(b) = brush(dc, color) {
            let diag = std::f32::consts::FRAC_1_SQRT_2;
            let p0 = D2D_POINT_2F {
                x: lens_cx + lens_r * diag + stroke * 0.18,
                y: lens_cy + lens_r * diag + stroke * 0.18,
            };
            let p1 = D2D_POINT_2F {
                x: cx + eff_size * 0.42,
                y: cy + eff_size * 0.42,
            };
            unsafe {
                if let Ok(factory) = dc.GetFactory() {
                    if let Some(style) = cached_round_cap_stroke_style(&factory) {
                        dc.DrawLine(p0, p1, &b, stroke, &style);
                        return;
                    }
                }
                dc.DrawLine(p0, p1, &b, stroke, None);
            }
        }
    };

    if angle_deg.abs() < 0.05 {
        draw_inner();
        return;
    }
    let rad = angle_deg.to_radians();
    let (sin, cos) = rad.sin_cos();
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
        draw_inner();
        dc.SetTransform(&prev);
    }
}

/// Draws the authentic Windows 11 Task View icon: dark matte charcoal card bottom-left behind,
/// frosted translucent white card top-right in front.
pub fn draw_win11_task_view_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    dark: bool,
    hovered: bool,
    pressed: bool,
) {
    let sc = if pressed { 0.90 } else if hovered { 1.04 } else { 1.0 };
    let spread_t = if hovered && !pressed { 1.0 } else { 0.0 };
    draw_win11_task_view_icon_animated(dc, cx, cy, size, dark, spread_t, sc);
}

pub fn draw_win11_task_view_icon_animated(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    dark: bool,
    spread_t: f32,
    scale_mul: f32,
) {
    let spread = spread_t.clamp(0.0, 1.0);
    let s = size * scale_mul.clamp(0.75, 1.35);
    let card_w = s * 0.65;
    let card_h = s * 0.62;
    let r = (s * 0.11).clamp(1.6, 2.8);
    let dx = s * (0.14 + 0.055 * spread);
    let dy = s * (0.13 + 0.045 * spread);

    let bx = cx - card_w * 0.5 - dx;
    let by = cy - card_h * 0.5 + dy;
    let (back_top, back_bot, back_rim) = if dark {
        (
            Rgba::new(82, 86, 96, 0.94),
            Rgba::new(48, 52, 60, 0.96),
            Rgba::new(255, 255, 255, 0.14),
        )
    } else {
        (
            Rgba::new(62, 66, 72, 0.96),
            Rgba::new(26, 28, 32, 0.98),
            Rgba::new(0, 0, 0, 0.25),
        )
    };
    fill_vertical_gradient_round_rect(
        dc,
        bx,
        by,
        card_w,
        card_h,
        r,
        back_top,
        Rgba::lerp(back_top, back_bot, 0.5),
        back_bot,
    );
    stroke_round_rect(dc, bx + 0.5, by + 0.5, card_w - 1.0, card_h - 1.0, (r - 0.5).max(0.0), 0.7, back_rim);

    let fx = cx - card_w * 0.5 + dx;
    let fy = cy - card_h * 0.5 - dy;
    fill_round_rect(dc, fx - 0.5, fy + 1.2, card_w, card_h, r, Rgba::new(0, 0, 0, 0.16));
    let (front_top, front_bot, front_rim) = if dark {
        (
            Rgba::new(252, 253, 255, 0.90),
            Rgba::new(220, 226, 236, 0.80),
            Rgba::new(255, 255, 255, 0.85),
        )
    } else {
        (
            Rgba::new(255, 255, 255, 0.92),
            Rgba::new(230, 234, 240, 0.80),
            Rgba::new(255, 255, 255, 0.92),
        )
    };
    fill_vertical_gradient_round_rect(
        dc,
        fx,
        fy,
        card_w,
        card_h,
        r,
        front_top,
        Rgba::lerp(front_top, front_bot, 0.5),
        front_bot,
    );
    stroke_round_rect(dc, fx + 0.5, fy + 0.5, card_w - 1.0, card_h - 1.0, (r - 0.5).max(0.0), 0.8, front_rim);
}

/// Draws a clear Windows 11 style Do-Not-Disturb bell + "zZ" badge icon.
pub fn draw_dnd_bell_zz(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fg: Rgba,
    active: bool,
) {
    draw_text(dc, "\u{EA8F}", &engine.fonts.icon_sm, x + 1.0, y + 1.5, w - 8.0, h - 2.0, fg);
    let z_col = if active { fg } else { fg.with_alpha((fg.a * 0.85).max(0.5)) };
    draw_text(
        dc,
        "zZ",
        &engine.fonts.clock_date,
        x + w - 16.0,
        y + 2.0,
        14.0,
        13.0,
        z_col,
    );
}

pub fn hbitmap_to_d2d_bitmap(dc: &ID2D1DeviceContext, hbmp: HBITMAP) -> Option<ID2D1Bitmap> {
    let (width, height, pixels) = hbitmap_to_premul_bgra(hbmp)?;
    bgra_to_d2d_bitmap(dc, width, height, &pixels, None)
}

pub(crate) fn hbitmap_to_premul_bgra(hbmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if hbmp.0.is_null() {
        return None;
    }
    unsafe {
        let mut bm = windows::Win32::Graphics::Gdi::BITMAP::default();
        if windows::Win32::Graphics::Gdi::GetObjectW(
            hbmp,
            std::mem::size_of::<windows::Win32::Graphics::Gdi::BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }
        let w = bm.bmWidth.max(1);
        let h = bm.bmHeight.abs().max(1);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let mem_dc = CreateCompatibleDC(HDC::default());
        let rows = GetDIBits(
            mem_dc,
            hbmp,
            0,
            h as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(mem_dc);
        if rows == 0 {
            return None;
        }
        let any_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
        for px in pixels.chunks_exact_mut(4) {
            if !any_alpha {
                px[3] = 255;
            } else {
                let a = px[3] as u16;
                px[0] = ((px[0] as u16 * a) / 255) as u8;
                px[1] = ((px[1] as u16 * a) / 255) as u8;
                px[2] = ((px[2] as u16 * a) / 255) as u8;
            }
        }
        Some((w as u32, h as u32, pixels))
    }
}

/// Recovers true premultiplied BGRA pixels from two GDI `DrawIconEx` passes:
/// one over a solid black matte and one over a solid white matte.
/// Handles 32bpp alpha icons, legacy 24bpp/1bpp AND+XOR masked icons (such as Electron/Qt/G HUB tray icons),
/// and monochrome icons cleanly without dropping transparency or turning backgrounds black.
pub fn recover_premul_bgra_from_dual_matte(black_px: &[u8], white_px: &[u8]) -> Vec<u8> {
    let len = black_px.len().min(white_px.len());
    let mut out = vec![0u8; len];
    for i in (0..len).step_by(4) {
        if i + 3 >= len {
            break;
        }
        let b0 = black_px[i] as i32;
        let b1 = black_px[i + 1] as i32;
        let b2 = black_px[i + 2] as i32;
        let w0 = white_px[i] as i32;
        let w1 = white_px[i + 1] as i32;
        let w2 = white_px[i + 2] as i32;
        let diff = ((w0 - b0) + (w1 - b1) + (w2 - b2)) / 3;
        let a = (255 - diff).clamp(0, 255);
        out[i] = b0.clamp(0, a) as u8;
        out[i + 1] = b1.clamp(0, a) as u8;
        out[i + 2] = b2.clamp(0, a) as u8;
        out[i + 3] = a as u8;
    }
    out
}

/// Enhances visibility of pure monochrome white icons on light tiles (or pure black on dark tiles)
/// while leaving multi-color icons, colored status badges, and filled app-icon tiles untouched.
pub fn adapt_monochrome_contrast_for_theme(pixels: &mut [u8], dark: bool) {
    adapt_monochrome_contrast_for_theme_inner(pixels, None, dark);
}

/// Dimension-aware variant of `adapt_monochrome_contrast_for_theme` that also guards filled
/// rounded-square/circular app-icon tiles containing colored interior artwork from inversion.
pub fn adapt_monochrome_contrast_for_theme_sized(pixels: &mut [u8], w: u32, h: u32, dark: bool) {
    adapt_monochrome_contrast_for_theme_inner(pixels, Some((w, h)), dark);
}

fn adapt_monochrome_contrast_for_theme_inner(
    pixels: &mut [u8],
    dims: Option<(u32, u32)>,
    dark: bool,
) {
    let mut opaque_cnt = 0usize;
    let mut neutral_cnt = 0usize;
    let mut opaque_w = 0.0f32;
    let mut neutral_w = 0.0f32;
    let mut bright_w = 0.0f32;
    let mut dark_w = 0.0f32;
    let mut neutral_lum_w = 0.0f32;
    let mut solid_neutral_cnt = 0usize;
    let mut solid_bright_cnt = 0usize;
    let mut solid_dark_cnt = 0usize;

    for px in pixels.chunks_exact(4) {
        let a = px[3];
        if a < 48 {
            continue;
        }
        let af = a as f32 / 255.0;
        let b = (px[0] as f32 / af).min(255.0);
        let g = (px[1] as f32 / af).min(255.0);
        let r = (px[2] as f32 / af).min(255.0);
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
        opaque_cnt += 1;
        opaque_w += af;
        if (max_c - min_c) <= 30.0 {
            neutral_cnt += 1;
            neutral_w += af;
            neutral_lum_w += lum * af;
            if lum >= 180.0 {
                bright_w += af;
            } else if lum <= 85.0 {
                dark_w += af;
            }
            if a >= 160 {
                solid_neutral_cnt += 1;
                if lum >= 180.0 {
                    solid_bright_cnt += 1;
                } else if lum <= 85.0 {
                    solid_dark_cnt += 1;
                }
            }
        }
    }

    if opaque_cnt < 6 || neutral_cnt < 6 || neutral_w <= 0.0 || neutral_w < opaque_w * 0.78 {
        return;
    }

    let colored_frac = (1.0 - neutral_w / opaque_w).clamp(0.0, 1.0);
    let (bright_frac, dark_frac) = if solid_neutral_cnt >= 6 {
        (
            solid_bright_cnt as f32 / solid_neutral_cnt as f32,
            solid_dark_cnt as f32 / solid_neutral_cnt as f32,
        )
    } else {
        (bright_w / neutral_w, dark_w / neutral_w)
    };

    // Two-tone monochrome badges (e.g. light rounded tile + dark silhouette like Magpie,
    // or crisp outlined badges) already carry their own backdrop contrast and must never invert.
    if bright_frac >= 0.08 && dark_frac >= 0.08 {
        return;
    }

    let avg_lum = neutral_lum_w / neutral_w;
    let invert_white_on_light = !dark && avg_lum >= 168.0 && dark_frac < 0.08;
    let invert_black_on_dark = dark && avg_lum <= 82.0 && bright_frac < 0.08;
    if !invert_white_on_light && !invert_black_on_dark {
        return;
    }

    // Preserve filled rounded-square / circular app-icon tiles that surround colored logos
    // (e.g. white card with a blue logo on light theme, or dark navy card with a green glyph).
    if let Some((w, h)) = dims {
        if colored_frac >= 0.04
            && w >= 8
            && h >= 8
            && pixels.len() >= (w as usize * h as usize * 4)
        {
            let mut min_x = w;
            let mut max_x = 0u32;
            let mut min_y = h;
            let mut max_y = 0u32;
            let mut solid_opaque_cnt = 0usize;
            for y in 0..h {
                for x in 0..w {
                    let idx = ((y * w + x) as usize) * 4;
                    let a = pixels[idx + 3];
                    if a >= 48 {
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                        if a >= 160 {
                            solid_opaque_cnt += 1;
                        }
                    }
                }
            }
            if solid_opaque_cnt >= 12 && min_x <= max_x && min_y <= max_y {
                let bbox_w = max_x - min_x + 1;
                let bbox_h = max_y - min_y + 1;
                let bbox_area = (bbox_w as usize * bbox_h as usize).max(1);
                let bbox_fill = solid_opaque_cnt as f32 / bbox_area as f32;
                if bbox_fill >= 0.68 {
                    let rim = (bbox_w.min(bbox_h) / 10).clamp(1, 3);
                    let mut rim_total = 0usize;
                    let mut rim_same_polarity = 0usize;
                    for y in min_y..=max_y {
                        for x in min_x..=max_x {
                            if (x - min_x) >= rim
                                && (max_x - x) >= rim
                                && (y - min_y) >= rim
                                && (max_y - y) >= rim
                            {
                                continue;
                            }
                            let idx = ((y * w + x) as usize) * 4;
                            let a = pixels[idx + 3];
                            if a < 160 {
                                continue;
                            }
                            rim_total += 1;
                            let af = a as f32 / 255.0;
                            let b = (pixels[idx] as f32 / af).min(255.0);
                            let g = (pixels[idx + 1] as f32 / af).min(255.0);
                            let r = (pixels[idx + 2] as f32 / af).min(255.0);
                            let max_c = r.max(g).max(b);
                            let min_c = r.min(g).min(b);
                            let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                            if (max_c - min_c) <= 30.0
                                && ((invert_white_on_light && lum >= 165.0)
                                    || (invert_black_on_dark && lum <= 95.0))
                            {
                                rim_same_polarity += 1;
                            }
                        }
                    }
                    if rim_total > 0 && (rim_same_polarity as f32 / rim_total as f32) >= 0.55 {
                        return;
                    }
                }
            }
        }
    }

    for px in pixels.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            continue;
        }
        let af = a as f32 / 255.0;
        let b = (px[0] as f32 / af).clamp(0.0, 255.0);
        let g = (px[1] as f32 / af).clamp(0.0, 255.0);
        let r = (px[2] as f32 / af).clamp(0.0, 255.0);
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if (max_c - min_c) > 34.0 {
            continue;
        }
        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
        // Preserve soft translucent drop shadows / outer fringes instead of inverting them into bright halos.
        if (invert_white_on_light && a < 160 && lum <= 115.0)
            || (invert_black_on_dark && a < 160 && lum >= 165.0)
        {
            continue;
        }
        for ch in px[..3].iter_mut() {
            let unpremul = (*ch as f32 / af).clamp(0.0, 255.0);
            let mapped = if invert_white_on_light {
                (255.0 - unpremul) * 0.84 + 28.0
            } else {
                (255.0 - unpremul) * 0.88 + 24.0
            };
            *ch = (mapped * af).clamp(0.0, a as f32).round() as u8;
        }
    }
}

/// Extracts premultiplied 32bpp BGRA pixel data from an HICON using dual-matte `DrawIconEx`.
pub fn extract_hicon_premul_bgra(hicon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    extract_hicon_premul_bgra_with_limit(hicon, 64)
}

struct HiconExtractScratch {
    mem_dc: HDC,
    hdib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits_ptr: *mut u8,
    dim: i32,
    black_buf: Vec<u8>,
}

impl HiconExtractScratch {
    fn new() -> Option<Self> {
        let mem_dc = unsafe { CreateCompatibleDC(HDC::default()) };
        if mem_dc.is_invalid() {
            return None;
        }
        Some(Self {
            mem_dc,
            hdib: HBITMAP::default(),
            old_bmp: HGDIOBJ::default(),
            bits_ptr: std::ptr::null_mut(),
            dim: 0,
            black_buf: Vec::new(),
        })
    }

    fn extract(&mut self, hicon: HICON, dim: i32) -> Option<(u32, u32, Vec<u8>)> {
        if self.dim != dim {
            let (hdib, bits_ptr) = create_top_down_dib(self.mem_dc, dim, dim)?;
            unsafe {
                let previous = SelectObject(self.mem_dc, hdib);
                if previous.is_invalid() {
                    let _ = DeleteObject(hdib);
                    return None;
                }
                if self.hdib.is_invalid() {
                    self.old_bmp = previous;
                } else {
                    let _ = DeleteObject(self.hdib);
                }
            }
            self.hdib = hdib;
            self.bits_ptr = bits_ptr;
            self.dim = dim;
        }

        unsafe {
            let len = (dim * dim * 4) as usize;
            std::slice::from_raw_parts_mut(self.bits_ptr, len).fill(0x00);
            let black = DrawIconEx(self.mem_dc, 0, 0, hicon, dim, dim, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            black.ok()?;
            self.black_buf.clear();
            self.black_buf.extend_from_slice(std::slice::from_raw_parts(self.bits_ptr, len));

            std::slice::from_raw_parts_mut(self.bits_ptr, len).fill(0xFF);
            let white = DrawIconEx(self.mem_dc, 0, 0, hicon, dim, dim, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            white.ok()?;

            let slice = std::slice::from_raw_parts(self.bits_ptr, len);
            let premul = recover_premul_bgra_from_dual_matte(&self.black_buf, slice);
            if !premul.chunks_exact(4).any(|p| p[3] >= 12) {
                return None;
            }
            Some((dim as u32, dim as u32, premul))
        }
    }
}

impl Drop for HiconExtractScratch {
    fn drop(&mut self) {
        unsafe {
            if !self.hdib.is_invalid() {
                let _ = SelectObject(self.mem_dc, self.old_bmp);
                let _ = DeleteObject(self.hdib);
            }
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

thread_local! {
    static HICON_EXTRACT_SCRATCH: std::cell::RefCell<Option<HiconExtractScratch>> =
        const { std::cell::RefCell::new(None) };
}

pub(super) fn extract_hicon_premul_bgra_with_limit(
    hicon: HICON,
    limit: i32,
) -> Option<(u32, u32, Vec<u8>)> {
    if hicon.0.is_null() {
        return None;
    }
    let mut dim = 32i32;
    unsafe {
        let mut ii = ICONINFO::default();
        if GetIconInfo(hicon, &mut ii).is_ok() {
            if !ii.hbmColor.0.is_null() {
                let mut bm = BITMAP::default();
                if GetObjectW(
                    ii.hbmColor,
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bm as *mut _ as *mut _),
                ) > 0
                {
                    let native_dim = bm.bmWidth.max(bm.bmHeight.abs());
                    if native_dim >= 40 {
                        dim = native_dim.clamp(32, limit);
                    }
                }
                let _ = DeleteObject(ii.hbmColor);
            }
            if !ii.hbmMask.0.is_null() {
                let _ = DeleteObject(ii.hbmMask);
            }
        }
    }
    HICON_EXTRACT_SCRATCH.with(|cell| {
        let Ok(mut cached) = cell.try_borrow_mut() else {
            return HiconExtractScratch::new()?.extract(hicon, dim);
        };
        if cached.is_none() {
            *cached = Some(HiconExtractScratch::new()?);
        }
        cached.as_mut()?.extract(hicon, dim)
    })
}

pub fn bgra_to_d2d_bitmap(
    dc: &ID2D1DeviceContext,
    w: u32,
    h: u32,
    pixels: &[u8],
    adapt_theme_dark: Option<bool>,
) -> Option<ID2D1Bitmap> {
    if w == 0 || h == 0 || pixels.len() < (w * h * 4) as usize {
        return None;
    }
    let adapted;
    let src: &[u8] = if let Some(dark) = adapt_theme_dark {
        adapted = {
            let mut v = pixels.to_vec();
            adapt_monochrome_contrast_for_theme_sized(&mut v, w, h, dark);
            v
        };
        &adapted
    } else {
        pixels
    };
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe {
        ID2D1RenderTarget::CreateBitmap(
            dc,
            D2D_SIZE_U { width: w, height: h },
            Some(src.as_ptr() as *const _),
            w * 4,
            &props,
        )
        .ok()
    }
}

pub fn hicon_to_d2d_bitmap(dc: &ID2D1DeviceContext, hicon: HICON, destroy_after: bool) -> Option<ID2D1Bitmap> {
    hicon_to_d2d_bitmap_with_limit(dc, hicon, destroy_after, 64)
}

fn hicon_to_d2d_bitmap_with_limit(
    dc: &ID2D1DeviceContext,
    hicon: HICON,
    destroy_after: bool,
    limit: i32,
) -> Option<ID2D1Bitmap> {
    if hicon.0.is_null() {
        return None;
    }
    let res = if let Some((w, h, px)) = extract_hicon_premul_bgra_with_limit(hicon, limit) {
        bgra_to_d2d_bitmap(dc, w, h, &px, None)
    } else {
        unsafe {
            let mut ii = ICONINFO::default();
            if GetIconInfo(hicon, &mut ii).is_ok() {
                let bmp = if !ii.hbmColor.0.is_null() {
                    hbitmap_to_d2d_bitmap(dc, ii.hbmColor)
                } else {
                    hbitmap_to_d2d_bitmap(dc, ii.hbmMask)
                };
                if !ii.hbmColor.0.is_null() {
                    let _ = DeleteObject(ii.hbmColor);
                }
                if !ii.hbmMask.0.is_null() {
                    let _ = DeleteObject(ii.hbmMask);
                }
                bmp
            } else {
                None
            }
        }
    };
    if destroy_after {
        unsafe {
            let _ = DestroyIcon(hicon);
        }
    }
    res
}

pub fn wifi_signal_glyph(signal_pct: u32, enabled: bool) -> &'static str {
    if !enabled {
        "\u{F384}"
    } else if signal_pct <= 25 {
        "\u{E872}"
    } else if signal_pct <= 50 {
        "\u{E873}"
    } else if signal_pct <= 75 {
        "\u{E874}"
    } else {
        "\u{E701}"
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_win11_wifi_icon(
    dc: &ID2D1DeviceContext,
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
    let show_lock = secured && enabled;
    let badge_x = x + w - 12.5;
    let badge_y = y + h - 13.5;
    let clip_pushed = show_lock && push_rounded_rect_exclusion(
        dc,
        &engine.d2d_factory,
        D2D_RECT_F { left: x - 4.0, top: y - 4.0, right: x + w + 4.0, bottom: y + h + 4.0 },
        D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: badge_x, top: badge_y, right: badge_x + 11.5, bottom: badge_y + 11.5 },
            radiusX: 3.0,
            radiusY: 3.0,
        },
    ).is_ok();

    if enabled {
        // Full 4-arc hollow silhouette underneath active signal bars for instant Win11 clarity.
        draw_text(
            dc,
            "\u{E701}",
            &engine.fonts.icon_md,
            x,
            y,
            w,
            h,
            color.with_alpha((color.a * 0.24).clamp(0.10, 0.36)),
        );
    }
    let g = wifi_signal_glyph(signal_pct, enabled);
    draw_text(dc, g, &engine.fonts.icon_md, x, y, w, h, color);
    if clip_pushed {
        unsafe { dc.PopLayer() };
    }
    if show_lock {
        if !clip_pushed {
            fill_round_rect(dc, badge_x, badge_y, 11.5, 11.5, 3.0, cutout_bg.with_alpha(1.0));
        }
        draw_text(dc, "\u{E72E}", &engine.fonts.icon_xs, x + w - 13.0, y + h - 14.0, 12.5, 12.5, color);
    }
}

pub fn audio_device_glyph(name: &str) -> &'static str {
    let low = name.to_ascii_lowercase();
    if low.contains("headphone")
        || low.contains("headset")
        || low.contains("earbud")
        || low.contains("freeclip")
        || low.contains("enco")
        || low.contains("airpods")
        || low.contains("buds")
        || name.contains("耳机")
        || name.contains("耳麦")
    {
        "\u{E7F6}"
    } else if low.contains("monitor")
        || low.contains("display")
        || low.contains("hdmi")
        || low.contains("nvidia")
        || low.contains("amd")
        || name.contains("显示器")
    {
        "\u{E7F4}"
    } else {
        "\u{E7F5}"
    }
}

pub fn bluetooth_device_glyph(device_class: u32, is_audio: bool) -> &'static str {
    let major = (device_class >> 8) & 0x1F;
    let minor = (device_class >> 2) & 0x3F;
    if is_audio || major == 0x04 {
        return match minor {
            0x05..=0x0A => "\u{E7F5}", // Speaker / HiFi
            _ => "\u{E7F6}",           // Headphones / Headset
        };
    }
    match major {
        0x05 => {
            // Peripheral major class
            if (minor & 0x30) == 0x20 || minor == 0x20 {
                "\u{E962}" // Mouse
            } else if (minor & 0x10) != 0 {
                "\u{E765}" // Keyboard
            } else if (minor & 0x0F) == 0x01 || (minor & 0x0F) == 0x02 {
                "\u{E7FC}" // Gamepad
            } else {
                "\u{E702}"
            }
        }
        0x02 => "\u{E8EA}", // Phone
        _ => "\u{E702}",
    }
}

/// Uses the executable's icon resource in the settings header and about page.
pub fn draw_batten_logo(dc: &ID2D1DeviceContext, x: f32, y: f32, size: f32) {
    APP_LOGO_BITMAP.with_borrow_mut(|cache| {
        let raw = dc.as_raw() as usize;
        if cache.as_ref().is_none_or(|(context, _)| *context != raw) {
            *cache = create_batten_app_bitmap(dc).map(|bitmap| (raw, bitmap));
        }
        if let Some((_, bitmap)) = cache {
            draw_bitmap(dc, bitmap, D2D_RECT_F { left: x, top: y, right: x + size, bottom: y + size });
        }
    });
}

pub(super) const APP_ICON_BITMAP_SIZE: i32 = 128;

/// Keep the full embedded frame for high DPI and for taskbar magnification.
pub(crate) fn create_batten_app_bitmap(dc: &ID2D1DeviceContext) -> Option<ID2D1Bitmap> {
    hicon_to_d2d_bitmap_with_limit(
        dc,
        create_batten_app_hicon(APP_ICON_BITMAP_SIZE),
        true,
        APP_ICON_BITMAP_SIZE,
    )
}

/// Returns an owned icon handle for the requested size.
pub fn create_batten_app_hicon(size: i32) -> HICON {
    let size = size.clamp(16, 128);
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return HICON::default() };
        let module: HINSTANCE = module.into();
        let resource_id = windows::core::PCWSTR(1usize as *const u16);
        LoadImageW(module, resource_id, IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|handle| HICON(handle.0))
            .unwrap_or_default()
    }
}
