use super::*;

pub(super) fn push_rounded_rect_exclusion(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory,
    bounds: D2D_RECT_F,
    cutout: D2D1_ROUNDED_RECT,
) -> windows::core::Result<()> {
    unsafe {
        let outer = factory.CreateRectangleGeometry(&bounds)?;
        let inner = factory.CreateRoundedRectangleGeometry(&cutout)?;
        let mask = factory.CreatePathGeometry()?;
        let sink = mask.Open()?;
        outer.CombineWithGeometry(&inner, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)?;
        sink.Close()?;
        let mut params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: bounds,
            geometricMask: std::mem::ManuallyDrop::new(Some(mask.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&params, None);
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
    }
    Ok(())
}

fn fill_atrium_dock_shadow(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    shadow_strength: f32,
) {
    let sh = shadow_strength.clamp(0.0, 1.0);
    if sh <= 0.01 {
        return;
    }
    // Build an exterior-only mask (outer bounds minus the bar's rounded interior) so all 8
    // feathered shadow rings render strictly outside the Dock without muddying transparent glass.
    let max_spread = 11.5f32;
    let outer_bounds = D2D_RECT_F {
        left: x - max_spread - 2.0,
        top: y - max_spread - 2.0,
        right: x + w + max_spread + 2.0,
        bottom: y + h + max_spread + 8.0,
    };
    let interior = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
        radiusX: r,
        radiusY: r,
    };
    let layer_pushed = unsafe { dc.GetFactory() }
        .and_then(|factory| push_rounded_rect_exclusion(dc, &factory, outer_bounds, interior))
        .is_ok();

    let steps = 8usize;
    let min_spread = 1.0f32;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let spread = max_spread + (min_spread - max_spread) * t;
        let dist = 1.0 - t;
        let exp_w = (-dist * (0.95 + 0.45 * dist)).exp();
        let dy = 0.7 + spread * 0.22;
        let alpha = (0.072 * exp_w * sh).clamp(0.0, 0.22);
        if alpha > 0.002 {
            if layer_pushed {
                fill_round_rect(
                    dc,
                    x - spread,
                    y - spread * 0.45 + dy,
                    w + spread * 2.0,
                    h + spread * 1.15,
                    r + spread,
                    Rgba::new(0, 0, 0, alpha),
                );
            } else {
                // Safe exterior ring fallback if geometry combination wasn't created
                stroke_round_rect(
                    dc,
                    x - spread * 0.5,
                    y - spread * 0.25 + dy * 0.6,
                    w + spread,
                    h + spread * 0.7,
                    r + spread * 0.5,
                    1.6,
                    Rgba::new(0, 0, 0, alpha * 0.7),
                );
            }
        }
    }
    if layer_pushed {
        unsafe {
            dc.PopLayer();
        }
    }
}

/// Renders all 5 backdrop materials with distinct optical & textural treatments.
#[allow(clippy::too_many_arguments)]
pub fn draw_bar_material_surface(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    mica_wp: Option<&MicaWallpaperCache>,
    mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    noise_brush: Option<&ID2D1BitmapBrush1>,
) {
    draw_bar_material_surface_ex(
        dc, x, y, w, h, r, tint, pal, material, mica_wp, mica_crop_in_mon, noise_brush, None,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_bar_material_surface_ex(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    mica_wp: Option<&MicaWallpaperCache>,
    mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    noise_brush: Option<&ID2D1BitmapBrush1>,
    docked_edge: Option<crate::config::BarEdge>,
) {
    draw_bar_material_surface_inner(
        dc, x, y, w, h, r, tint, pal, material, mica_wp, mica_crop_in_mon, noise_brush, docked_edge, 0.0,
    );
}

pub(crate) fn liquid_glass_bottom_bevel_alpha(
    docked_edge: Option<BarEdge>,
    dark_tint: bool,
    tint_alpha: f32,
    h: f32,
) -> f32 {
    if docked_edge.is_some() || h < 18.0 {
        return 0.0;
    }
    let a = (if dark_tint { 0.032 } else { 0.014 }) * (1.0 - 0.65 * tint_alpha).clamp(0.25, 1.0);
    if a > 0.002 { a } else { 0.0 }
}

#[allow(clippy::too_many_arguments)]
fn draw_bar_material_surface_inner(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    mica_wp: Option<&MicaWallpaperCache>,
    mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    noise_brush: Option<&ID2D1BitmapBrush1>,
    docked_edge: Option<BarEdge>,
    mica_hi_boost: f32,
) {
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let dst = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
    let p_tl = D2D_POINT_2F { x, y };
    let p_br = D2D_POINT_2F { x: x + w, y: y + h };
    let rim_radius = (r - 0.5).max(0.0);
    let dark_tint = (tint.r + tint.g + tint.b) < 1.3;
    let hi = if pal.liquid_specular { pal.glass_highlight.clamp(0.0, 1.0) } else { 0.15 };
    let rim = match material {
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt => {
            let alt = material == BackdropMaterial::MicaAlt;
            if let Some(wp) = mica_wp {
                draw_mica_wallpaper_crop(dc, wp, dst, r, mica_crop_in_mon, alt);
            } else {
                fill_vertical_gradient_round_rect(
                    dc,
                    x,
                    y,
                    w,
                    h,
                    r,
                    tint.with_alpha((tint.a + 0.08).min(0.98)),
                    tint.with_alpha(tint.a.max(0.84)),
                    tint.with_alpha((tint.a + 0.10).min(0.99)),
                );
            }
            fill_round_rect(dc, x, y, w, h, r, tint);
            let base_rim = if alt {
                pal.border.with_alpha((pal.border.a * 1.15).min(0.45))
            } else {
                pal.border
            };
            if mica_hi_boost > 0.10 {
                base_rim.with_alpha((base_rim.a + 0.16 * mica_hi_boost).min(0.65))
            } else {
                base_rim
            }
        }
        BackdropMaterial::Acrylic => {
            // Frosted Glass (Atrium preset): frosted tint & grain proportional to opacity + clean single outer rim
            if tint.a > 0.002 {
                fill_round_rect(dc, x, y, w, h, r, tint);
            }
            let tint_presence = (tint.a / 0.18).clamp(0.0, 1.0);
            let top_a = (0.028 * hi + 0.055 * tint_presence).min(0.095);
            let mid_a = 0.018 * tint_presence;
            let bot_a = (if dark_tint { 0.032 } else { 0.016 }) * tint_presence;
            if top_a > 0.002 || mid_a > 0.002 || bot_a > 0.002 {
                fill_vertical_gradient_round_rect(
                    dc,
                    x,
                    y,
                    w,
                    h,
                    r,
                    Rgba::new(255, 255, 255, top_a),
                    Rgba::new(255, 255, 255, mid_a),
                    Rgba::new(0, 0, 0, bot_a),
                );
            }
            let noise_op = (tint.a / 0.12).clamp(0.0, 1.0);
            if noise_op > 0.02 {
                if let Some(nb) = noise_brush {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: dst,
                        radiusX: r,
                        radiusY: r,
                    };
                    unsafe {
                        if let Ok(b) = nb.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>() {
                            b.SetOpacity(noise_op);
                            dc.FillRoundedRectangle(&rr, &b);
                            b.SetOpacity(1.0);
                        }
                    }
                }
            }
            if docked_edge.is_none() {
                let rim_tl = (0.20 + 0.28 * hi).clamp(0.14, 0.56);
                let rim_mid = (0.08 + 0.08 * hi).clamp(0.06, 0.20);
                let rim_br = (0.12 + 0.16 * hi).clamp(0.08, 0.36);
                stroke_linear_gradient_round_rect(
                    dc,
                    x + 0.5,
                    y + 0.5,
                    (w - 1.0).max(1.0),
                    (h - 1.0).max(1.0),
                    rim_radius,
                    1.0,
                    &[
                        (0.0, Rgba::new(255, 255, 255, rim_tl)),
                        (0.45, Rgba::new(255, 255, 255, rim_mid)),
                        (1.0, Rgba::new(255, 255, 255, rim_br)),
                    ],
                    p_tl,
                    p_br,
                );
                return;
            }
            if dark_tint {
                Rgba::new(255, 255, 255, (0.14 + 0.16 * hi).clamp(0.10, 0.32))
            } else {
                pal.border
            }
        }
        BackdropMaterial::LiquidGlass => {
            // Liquid Glass (Atrium glass.hlsl optical stack): clear core + flush top sheen + subtle bottom bevel + clean single outer rim
            if tint.a > 0.002 {
                fill_round_rect(dc, x, y, w, h, r, tint);
            }

            // Atrium glass.hlsl: Highlight * 0.045 * sheen^2 curved top sheen flush to outer glass edge
            let sheen_h = (h * 0.42).clamp(6.0, 22.0);
            let sheen_a = (0.045 * hi).clamp(0.0, 0.055);
            if sheen_a > 0.002 {
                fill_vertical_gradient_round_rect(
                    dc,
                    x,
                    y,
                    w,
                    sheen_h,
                    r,
                    Rgba::new(255, 255, 255, sheen_a),
                    Rgba::new(255, 255, 255, sheen_a * 0.22),
                    Rgba::new(255, 255, 255, 0.0),
                );
            }
            let bevel_a = liquid_glass_bottom_bevel_alpha(docked_edge, dark_tint, tint.a, h);
            if bevel_a > 0.002 {
                let bot_h = (h * 0.28).clamp(5.0, 14.0);
                fill_vertical_gradient_round_rect(
                    dc,
                    x,
                    y + h - bot_h,
                    w,
                    bot_h,
                    r,
                    Rgba::new(0, 0, 0, 0.0),
                    Rgba::new(0, 0, 0, bevel_a * 0.35),
                    Rgba::new(0, 0, 0, bevel_a),
                );
            }

            if pal.liquid_specular && docked_edge.is_none() {
                let rim_tl = (0.34 + 0.50 * hi).clamp(0.26, 0.90);
                let rim_mid = (0.08 + 0.10 * hi).clamp(0.06, 0.22);
                let rim_br = (0.16 + 0.22 * hi).clamp(0.12, 0.44);
                stroke_linear_gradient_round_rect(
                    dc,
                    x + 0.5,
                    y + 0.5,
                    (w - 1.0).max(1.0),
                    (h - 1.0).max(1.0),
                    rim_radius,
                    1.0,
                    &[
                        (0.0, Rgba::new(255, 255, 255, rim_tl)),
                        (0.42, Rgba::new(255, 255, 255, rim_mid)),
                        (1.0, Rgba::new(255, 255, 255, rim_br)),
                    ],
                    p_tl,
                    p_br,
                );
                return;
            }
            if !pal.liquid_specular {
                pal.border
            } else if dark_tint {
                Rgba::new(255, 255, 255, (0.20 + 0.24 * hi).clamp(0.14, 0.48))
            } else {
                pal.border.with_alpha((pal.border.a + 0.08 * hi).min(0.28))
            }
        }
        BackdropMaterial::Solid => {
            fill_round_rect(dc, x, y, w, h, r, tint);
            pal.border
        }
    };
    match docked_edge {
        Some(BarEdge::Bottom) => fill_rect(dc, x, y, w, 1.0, rim),
        Some(BarEdge::Top) => fill_rect(dc, x, y + h - 1.0, w, 1.0, rim),
        Some(BarEdge::Left) => fill_rect(dc, x + w - 1.0, y, 1.0, h, rim),
        Some(BarEdge::Right) => fill_rect(dc, x, y, 1.0, h, rim),
        None => {
            stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, rim_radius, 1.0, rim);
        }
    }
}

pub fn draw_glass_surface(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
) {
    draw_bar_material_surface(dc, x, y, w, h, r, tint, pal, material, None, None, None);
}

/// Renders the outer surface of a DWM-rounded flyout (`DWMWCP_ROUND`) seamlessly to the
/// client edges without drawing a mismatched inner rounded corner or concentric border.
pub fn draw_flyout_surface(
    dc: &ID2D1DeviceContext,
    w: f32,
    h: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
) {
    draw_flyout_surface_ex(dc, w, h, tint, pal, material, None);
}

/// Renders a flyout/popup surface with Liquid Glass specular inner rim, bottom depth bevel,
/// and Acrylic micro-grain noise overlay when available.
pub fn draw_flyout_surface_ex(
    dc: &ID2D1DeviceContext,
    w: f32,
    h: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    noise_brush: Option<&ID2D1BitmapBrush1>,
) {
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let caps = crate::native::os_capabilities();
    let r_card = if caps.supports_dwm_round_corners { 8.0 } else { 0.0 };
    fill_round_rect(dc, 0.0, 0.0, w, h, r_card, tint);
    let dark_surface = pal.text_primary.r > 0.5;
    let hi = if pal.liquid_specular { pal.glass_highlight.clamp(0.0, 1.0) } else { 0.0 };
    let top_a = match material {
        BackdropMaterial::LiquidGlass if pal.liquid_specular && dark_surface => {
            (0.024 + 0.066 * hi).clamp(0.0, 0.095)
        }
        BackdropMaterial::LiquidGlass if pal.liquid_specular => (0.014 + 0.068 * hi).clamp(0.0, 0.085),
        BackdropMaterial::Acrylic => (0.012 + 0.038 * hi).clamp(0.0, 0.055),
        _ => 0.0,
    };
    if top_a > 0.002 {
        let sheen_h = if dark_surface && material == BackdropMaterial::LiquidGlass {
            (h * 0.24).clamp(18.0, 84.0)
        } else {
            (h * 0.28).clamp(16.0, 96.0)
        };
        fill_vertical_gradient_round_rect(
            dc,
            0.0,
            0.0,
            w,
            sheen_h,
            r_card,
            Rgba::new(255, 255, 255, top_a),
            Rgba::new(255, 255, 255, top_a * 0.25),
            Rgba::new(255, 255, 255, 0.0),
        );
    }
    if matches!(material, BackdropMaterial::Acrylic | BackdropMaterial::LiquidGlass) {
        if let Some(nb) = noise_brush {
            let noise_op = if material == BackdropMaterial::Acrylic {
                (tint.a / 0.14).clamp(0.15, 0.85)
            } else if dark_surface {
                0.14
            } else {
                0.20
            };
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: w,
                    bottom: h,
                },
                radiusX: r_card,
                radiusY: r_card,
            };
            unsafe {
                if let Ok(b) = nb.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>() {
                    b.SetOpacity(noise_op);
                    dc.FillRoundedRectangle(&rr, &b);
                    b.SetOpacity(1.0);
                }
            }
        }
    }
    if material == BackdropMaterial::LiquidGlass && pal.liquid_specular {
        let (bevel_a, bot_h) = if dark_surface {
            (
                (0.062 * (0.45 + 0.55 * hi)).clamp(0.020, 0.064),
                (h * 0.16).clamp(8.0, 20.0),
            )
        } else {
            (
                (0.036 * (0.40 + 0.60 * hi)).clamp(0.012, 0.036),
                (h * 0.14).clamp(6.0, 16.0),
            )
        };
        if h >= 24.0 {
            fill_vertical_gradient_round_rect(
                dc,
                0.0,
                h - bot_h,
                w,
                bot_h,
                r_card,
                Rgba::new(0, 0, 0, 0.0),
                Rgba::new(0, 0, 0, bevel_a * 0.35),
                Rgba::new(0, 0, 0, bevel_a),
            );
        }
        let r_rim = if caps.supports_dwm_round_corners { 7.5 } else { 0.0 };
        let (rim_tl, rim_mid, rim_br) = if dark_surface {
            (
                Rgba::new(255, 255, 255, (0.38 + 0.34 * hi).clamp(0.30, 0.74)),
                Rgba::new(255, 255, 255, (0.12 + 0.10 * hi).clamp(0.10, 0.24)),
                Rgba::new(255, 255, 255, (0.18 + 0.14 * hi).clamp(0.14, 0.34)),
            )
        } else {
            (
                pal.specular.with_alpha((0.26 + 0.40 * hi).clamp(0.20, 0.64)),
                pal.border.with_alpha((0.16 + 0.14 * hi).clamp(0.12, 0.34)),
                pal.specular.with_alpha((0.10 + 0.14 * hi).clamp(0.08, 0.24)),
            )
        };
        stroke_linear_gradient_round_rect(
            dc,
            0.5,
            0.5,
            (w - 1.0).max(1.0),
            (h - 1.0).max(1.0),
            r_rim,
            1.0,
            &[(0.0, rim_tl), (0.45, rim_mid), (1.0, rim_br)],
            D2D_POINT_2F { x: 0.0, y: 0.0 },
            D2D_POINT_2F { x: w, y: h },
        );
        if dark_surface && hi > 0.05 {
            let inset = r_card.max(4.0);
            let catch_w = (w - 2.0 * inset).max(0.0);
            if catch_w > 2.0 {
                fill_rect(
                    dc,
                    inset,
                    1.0,
                    catch_w,
                    1.0,
                    Rgba::new(255, 255, 255, (0.14 * hi).clamp(0.0, 0.16)),
                );
            }
        }
        return;
    }
    if !caps.supports_dwm_round_corners {
        stroke_round_rect(dc, 0.5, 0.5, w - 1.0, h - 1.0, 0.0, 1.0, pal.border);
    }
}

/// Atrium-inspired layered floating dock glass with soft outer shadow, top sheen and directional specular rim.
#[allow(clippy::too_many_arguments)]
pub fn draw_atrium_dock_glass(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    shadow_strength: f32,
    highlight_strength: f32,
) {
    draw_atrium_dock_glass_ex(
        dc,
        x,
        y,
        w,
        h,
        r,
        tint,
        pal,
        material,
        shadow_strength,
        highlight_strength,
        None,
        None,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_atrium_dock_glass_ex(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    shadow_strength: f32,
    highlight_strength: f32,
    mica_wp: Option<&MicaWallpaperCache>,
    mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    noise_brush: Option<&ID2D1BitmapBrush1>,
) {
    fill_atrium_dock_shadow(dc, x, y, w, h, r, shadow_strength);

    let hi = if pal.liquid_specular {
        highlight_strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut dock_pal = *pal;
    dock_pal.glass_highlight = hi;

    draw_bar_material_surface_inner(
        dc,
        x,
        y,
        w,
        h,
        r,
        tint,
        &dock_pal,
        material,
        mica_wp,
        mica_crop_in_mon,
        noise_brush,
        None,
        hi,
    );
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct DockSurfaceCacheKey {
    pub(super) bar_w_px: u32,
    pub(super) bar_h_px: u32,
    pub(super) scale_bits: u32,
    pub(super) r_bits: u32,
    pub(super) material: BackdropMaterial,
    pub(super) tint: [u32; 4],
    pub(super) border: [u32; 4],
    pub(super) liquid_specular: bool,
    pub(super) shadow_strength_bits: u32,
    pub(super) highlight_bits: u32,
    pub(super) dark: bool,
    pub(super) docked_edge: Option<BarEdge>,
    pub(super) mica_key: Option<String>,
    pub(super) mica_crop_bits: Option<[u32; 6]>,
    pub(super) device_gen: u64,
}

/// Caches a floating dock or docked taskbar's glass plate (and dock shadow) for its surface's device generation.
#[derive(Default)]
pub struct DockSurfaceCache {
    pub(super) key: Option<DockSurfaceCacheKey>,
    pub(super) bitmap: Option<ID2D1Bitmap1>,
    pub(super) pad_l_dip: f32,
    pub(super) pad_t_dip: f32,
    pub(super) tex_w_dip: f32,
    pub(super) tex_h_dip: f32,
}

impl DockSurfaceCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn invalidate(&mut self) {
        self.key = None;
        self.bitmap = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        dc: &ID2D1DeviceContext,
        dpi_scale: f32,
        device_gen: u64,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        shadow_strength: f32,
        highlight_strength: f32,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
        noise_brush: Option<&ID2D1BitmapBrush1>,
    ) {
        self.draw_inner(
            dc,
            dpi_scale,
            device_gen,
            x,
            y,
            w,
            h,
            r,
            tint,
            pal,
            material,
            shadow_strength,
            highlight_strength,
            mica_wp,
            mica_crop_in_mon,
            noise_brush,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_docked(
        &mut self,
        dc: &ID2D1DeviceContext,
        dpi_scale: f32,
        device_gen: u64,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
        noise_brush: Option<&ID2D1BitmapBrush1>,
        docked_edge: BarEdge,
    ) {
        self.draw_inner(
            dc,
            dpi_scale,
            device_gen,
            x,
            y,
            w,
            h,
            0.0,
            tint,
            pal,
            material,
            0.0,
            pal.glass_highlight,
            mica_wp,
            mica_crop_in_mon,
            noise_brush,
            Some(docked_edge),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_inner(
        &mut self,
        dc: &ID2D1DeviceContext,
        dpi_scale: f32,
        device_gen: u64,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        shadow_strength: f32,
        highlight_strength: f32,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
        noise_brush: Option<&ID2D1BitmapBrush1>,
        docked_edge: Option<BarEdge>,
    ) {
        let (pad_l, pad_t, pad_r, pad_b) = if docked_edge.is_some() {
            (0.0f32, 0.0f32, 0.0f32, 0.0f32)
        } else {
            (14.0f32, 14.0f32, 14.0f32, 20.0f32)
        };

        let scale = dpi_scale.max(1.0);
        let bar_w_px = (w * scale).round().max(1.0) as u32;
        let bar_h_px = (h * scale).round().max(1.0) as u32;
        let (mica_key, mica_crop_bits) = if matches!(material, BackdropMaterial::Mica | BackdropMaterial::MicaAlt) {
            let crop_bits = mica_crop_in_mon.map(|(rc, mw, mh)| {
                [rc.left, rc.top, rc.right, rc.bottom, mw, mh].map(f32::to_bits)
            });
            (mica_wp.map(|wp| wp.key.clone()), crop_bits)
        } else {
            (None, None)
        };
        let key = DockSurfaceCacheKey {
            bar_w_px,
            bar_h_px,
            scale_bits: scale.to_bits(),
            r_bits: r.to_bits(),
            material,
            tint: rgba_bits(tint),
            border: rgba_bits(pal.border),
            liquid_specular: pal.liquid_specular,
            shadow_strength_bits: shadow_strength.to_bits(),
            highlight_bits: highlight_strength.to_bits(),
            dark: pal.text_primary.r > 0.5,
            docked_edge,
            mica_key,
            mica_crop_bits,
            device_gen,
        };

        if self.key.as_ref() != Some(&key) || self.bitmap.is_none() {
            self.invalidate();
            let pad_l_px = (pad_l * scale).ceil() as u32;
            let pad_t_px = (pad_t * scale).ceil() as u32;
            let pad_r_px = (pad_r * scale).ceil() as u32;
            let pad_b_px = (pad_b * scale).ceil() as u32;
            let tex_w = bar_w_px.saturating_add(pad_l_px).saturating_add(pad_r_px).max(1);
            let tex_h = bar_h_px.saturating_add(pad_t_px).saturating_add(pad_b_px).max(1);
            let pad_l_dip = pad_l_px as f32 / scale;
            let pad_t_dip = pad_t_px as f32 / scale;
            let dpi = 96.0 * scale;

            let bitmap = (|| unsafe {
                // The main context is already drawing. Use another context on the same device.
                let d2d_dev = dc.GetDevice().ok()?;
                let off_dc = d2d_dev.CreateDeviceContext(Default::default()).ok()?;
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: dpi,
                    dpiY: dpi,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                    ..Default::default()
                };
                let bmp = off_dc.CreateBitmap(D2D_SIZE_U { width: tex_w, height: tex_h }, None, 0, &props).ok()?;
                off_dc.SetTarget(&bmp);
                off_dc.SetUnitMode(D2D1_UNIT_MODE_DIPS);
                off_dc.SetDpi(dpi, dpi);
                off_dc.BeginDraw();
                off_dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                if let Some(edge) = docked_edge {
                    draw_bar_material_surface_ex(
                        &off_dc,
                        pad_l_dip,
                        pad_t_dip,
                        w,
                        h,
                        r,
                        tint,
                        pal,
                        material,
                        mica_wp,
                        mica_crop_in_mon,
                        noise_brush,
                        Some(edge),
                    );
                } else {
                    draw_atrium_dock_glass_ex(
                        &off_dc,
                        pad_l_dip,
                        pad_t_dip,
                        w,
                        h,
                        r,
                        tint,
                        pal,
                        material,
                        shadow_strength,
                        highlight_strength,
                        mica_wp,
                        mica_crop_in_mon,
                        noise_brush,
                    );
                }
                let end_ok = off_dc.EndDraw(None, None).is_ok();
                off_dc.SetTarget(None);
                clear_dc_render_caches(&off_dc);
                end_ok.then_some(bmp)
            })();
            if let Some(bmp) = bitmap {
                self.bitmap = Some(bmp);
                self.key = Some(key);
                self.pad_l_dip = pad_l_dip;
                self.pad_t_dip = pad_t_dip;
                self.tex_w_dip = tex_w as f32 / scale;
                self.tex_h_dip = tex_h as f32 / scale;
            }
        }

        if let Some(bmp) = self.bitmap.as_ref() {
            let left = x - self.pad_l_dip;
            let top = y - self.pad_t_dip;
            let dst = D2D_RECT_F { left, top, right: left + self.tex_w_dip, bottom: top + self.tex_h_dip };
            unsafe { dc.DrawBitmap(bmp, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None) };
        } else if let Some(edge) = docked_edge {
            draw_bar_material_surface_ex(
                dc,
                x,
                y,
                w,
                h,
                r,
                tint,
                pal,
                material,
                mica_wp,
                mica_crop_in_mon,
                noise_brush,
                Some(edge),
            );
        } else {
            draw_atrium_dock_glass_ex(
                dc, x, y, w, h, r, tint, pal, material, shadow_strength, highlight_strength,
                mica_wp, mica_crop_in_mon, noise_brush,
            );
        }
    }
}
