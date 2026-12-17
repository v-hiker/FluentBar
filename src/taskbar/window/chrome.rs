use super::*;

pub(super) const BAR_INK_DARK_SURFACE_BELOW: f32 = 0.50;
pub(super) const BAR_INK_LIGHT_SURFACE_ABOVE: f32 = 0.58;
const BAR_INK_COHERENCE_MAX_DELTA: f32 = 0.08;

pub(super) fn backdrop_strip_changed(previous: &[f32], next: &[f32], tint_luma: f32, tint_alpha: f32) -> bool {
    let surface = |luma: f32| luma * (1.0 - tint_alpha) + tint_luma * tint_alpha;
    previous.len() != next.len() || previous.iter().zip(next).any(|(&old, &new)| {
        let old_surface = surface(old);
        let new_surface = surface(new);
        (old - new).abs() > 0.04
            || (old_surface < BAR_INK_DARK_SURFACE_BELOW) != (new_surface < BAR_INK_DARK_SURFACE_BELOW)
            || (old_surface > BAR_INK_LIGHT_SURFACE_ABOVE) != (new_surface > BAR_INK_LIGHT_SURFACE_ABOVE)
    })
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BarInkPalette {
    pub dark_backdrop: bool,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub border: Rgba,
}

#[inline]
pub(crate) fn resolve_bar_dark_backdrop(
    material: BackdropMaterial,
    theme_dark: bool,
    surface_luma: Option<f32>,
    prev_dark_backdrop: bool,
) -> bool {
    if material == BackdropMaterial::Solid {
        return theme_dark;
    }
    if let Some(luma) = surface_luma {
        if luma < BAR_INK_DARK_SURFACE_BELOW {
            true
        } else if luma > BAR_INK_LIGHT_SURFACE_ABOVE {
            false
        } else {
            prev_dark_backdrop
        }
    } else {
        theme_dark
    }
}

#[inline]
pub(crate) fn bar_ink_palette_for_backdrop(dark_backdrop: bool) -> BarInkPalette {
    if dark_backdrop {
        BarInkPalette {
            dark_backdrop: true,
            text_primary: Rgba::new(248, 250, 252, 0.96),
            text_secondary: Rgba::new(212, 220, 232, 0.88),
            accent: Rgba::new(96, 205, 255, 1.0),
            accent_text: Rgba::new(12, 16, 24, 0.98),
            border: Rgba::new(255, 255, 255, 0.22),
        }
    } else {
        BarInkPalette {
            dark_backdrop: false,
            text_primary: Rgba::new(22, 24, 29, 0.96),
            text_secondary: Rgba::new(46, 54, 68, 0.90),
            accent: Rgba::new(0, 109, 210, 1.0),
            accent_text: Rgba::new(255, 255, 255, 0.98),
            border: Rgba::new(0, 0, 0, 0.14),
        }
    }
}

pub(crate) fn compute_bar_ink_palette(
    material: BackdropMaterial,
    theme_dark: bool,
    surface_luma: Option<f32>,
    prev_dark_backdrop: bool,
) -> BarInkPalette {
    bar_ink_palette_for_backdrop(resolve_bar_dark_backdrop(
        material,
        theme_dark,
        surface_luma,
        prev_dark_backdrop,
    ))
}

/// Resolves per-column dark-backdrop polarity coherently across the bar strip so adjacent
/// controls on visually similar glass do not flip to opposite ink due to local deadband noise.
pub(crate) fn resolve_bar_segment_dark_strip(
    material: BackdropMaterial,
    theme_dark: bool,
    surface_strip: Option<&[f32]>,
    prev_dark: &[bool; crate::render::LIVE_BAR_LUMA_COLS],
) -> [bool; crate::render::LIVE_BAR_LUMA_COLS] {
    const N: usize = crate::render::LIVE_BAR_LUMA_COLS;
    if material == BackdropMaterial::Solid {
        return [theme_dark; N];
    }
    let Some(strip) = surface_strip else {
        return [theme_dark; N];
    };
    if strip.len() != N {
        return [theme_dark; N];
    }

    let mut smooth = [0.0f32; N];
    for i in 0..N {
        let s_m2 = strip[i.saturating_sub(2)];
        let s_m1 = strip[i.saturating_sub(1)];
        let s_0 = strip[i];
        let s_p1 = strip[(i + 1).min(N - 1)];
        let s_p2 = strip[(i + 2).min(N - 1)];
        smooth[i] = (0.10 * s_m2 + 0.20 * s_m1 + 0.40 * s_0 + 0.20 * s_p1 + 0.10 * s_p2)
            .clamp(0.0, 1.0);
    }

    let mut decided = [false; N];
    let mut resolved = *prev_dark;
    for i in 0..N {
        if smooth[i] < BAR_INK_DARK_SURFACE_BELOW {
            decided[i] = true;
            resolved[i] = true;
        } else if smooth[i] > BAR_INK_LIGHT_SURFACE_ABOVE {
            decided[i] = true;
            resolved[i] = false;
        }
    }

    let midpoint = (BAR_INK_DARK_SURFACE_BELOW + BAR_INK_LIGHT_SURFACE_ABOVE) * 0.5;
    for _ in 0..N {
        let mut next_decided = decided;
        let mut next_resolved = resolved;
        let mut changed = false;
        for i in 0..N {
            if decided[i] {
                continue;
            }
            let left = i
                .checked_sub(1)
                .filter(|&li| decided[li] && (smooth[i] - smooth[li]).abs() <= BAR_INK_COHERENCE_MAX_DELTA);
            let right = (i + 1 < N)
                .then_some(i + 1)
                .filter(|&ri| decided[ri] && (smooth[i] - smooth[ri]).abs() <= BAR_INK_COHERENCE_MAX_DELTA);
            let picked = match (left, right) {
                (Some(li), Some(ri)) => {
                    if resolved[li] == resolved[ri] {
                        Some(resolved[li])
                    } else {
                        let dl = (smooth[i] - smooth[li]).abs();
                        let dr = (smooth[i] - smooth[ri]).abs();
                        if (dl - dr).abs() < 1e-4 {
                            Some(smooth[i] < midpoint)
                        } else if dl < dr {
                            Some(resolved[li])
                        } else {
                            Some(resolved[ri])
                        }
                    }
                }
                (Some(li), None) => Some(resolved[li]),
                (None, Some(ri)) => Some(resolved[ri]),
                (None, None) => None,
            };
            if let Some(pol) = picked {
                next_decided[i] = true;
                next_resolved[i] = pol;
                changed = true;
            }
        }
        decided = next_decided;
        resolved = next_resolved;
        if !changed {
            break;
        }
    }

    // Unify any remaining undecided uniform runs so stale split prev_dark history cannot persist.
    let mut i = 0;
    while i < N {
        if decided[i] {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i;
        while end + 1 < N
            && !decided[end + 1]
            && (smooth[end + 1] - smooth[end]).abs() <= 0.06
        {
            end += 1;
        }
        let mut dark_votes = 0usize;
        let mut light_votes = 0usize;
        let mut luma_sum = 0.0f32;
        for k in start..=end {
            if resolved[k] {
                dark_votes += 1;
            } else {
                light_votes += 1;
            }
            luma_sum += smooth[k];
        }
        let avg_luma = luma_sum / (end - start + 1) as f32;
        let run_pol = if dark_votes != light_votes {
            dark_votes > light_votes
        } else {
            avg_luma < midpoint
        };
        for k in start..=end {
            resolved[k] = run_pol;
        }
        i = end + 1;
    }

    // Suppress isolated 1-column polarity islands and smooth-edge outliers.
    let snapshot = resolved;
    for k in 1..(N - 1) {
        if snapshot[k - 1] == snapshot[k + 1] && snapshot[k] != snapshot[k - 1] {
            resolved[k] = snapshot[k - 1];
        }
    }
    if N >= 2 {
        if resolved[0] != resolved[1] && (smooth[0] - smooth[1]).abs() <= BAR_INK_COHERENCE_MAX_DELTA {
            resolved[0] = resolved[1];
        }
        if resolved[N - 1] != resolved[N - 2]
            && (smooth[N - 1] - smooth[N - 2]).abs() <= BAR_INK_COHERENCE_MAX_DELTA
        {
            resolved[N - 1] = resolved[N - 2];
        }
    }

    resolved
}

/// Samples majority dark-backdrop polarity across normalized horizontal range `[u0, u1]`.
pub(crate) fn sample_segment_dark_backdrop(
    resolved_dark: &[bool; crate::render::LIVE_BAR_LUMA_COLS],
    surface_strip: Option<&[f32]>,
    material: BackdropMaterial,
    theme_dark: bool,
    u0: f32,
    u1: f32,
) -> bool {
    const N: usize = crate::render::LIVE_BAR_LUMA_COLS;
    if material == BackdropMaterial::Solid {
        return theme_dark;
    }
    let a = u0.clamp(0.0, 1.0);
    let b = u1.clamp(0.0, 1.0);
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let c0 = ((lo * N as f32).floor() as usize).min(N - 1);
    let c1 = ((hi * N as f32).ceil() as usize).saturating_sub(1).clamp(c0, N - 1);
    let mut dark_votes = 0usize;
    let mut light_votes = 0usize;
    for &pol in &resolved_dark[c0..=c1] {
        if pol {
            dark_votes += 1;
        } else {
            light_votes += 1;
        }
    }
    if dark_votes != light_votes {
        return dark_votes > light_votes;
    }
    let avg = surface_strip
        .filter(|s| s.len() == N)
        .map(|s| {
            let sum: f32 = s[c0..=c1].iter().sum();
            sum / (c1 - c0 + 1) as f32
        });
    resolve_bar_dark_backdrop(material, theme_dark, avg, resolved_dark[(c0 + c1) / 2])
}

pub(crate) fn compute_live_bar_sample_rect(
    bar_x: i32,
    bar_y: i32,
    bar_w: i32,
    bar_h: i32,
    scale: f32,
    bar_edge: BarEdge,
    bar_style: BarStyle,
    dock_corner_radius: f32,
) -> Option<(i32, i32, i32, i32)> {
    let sc = scale.max(1.0);
    if bar_edge.is_vertical() {
        let inset_y = if bar_style == BarStyle::FloatingDock {
            let bar_w_log = bar_w as f32 / sc;
            let dock_r = dock_corner_radius.min(bar_w_log * 0.5);
            (dock_r * 0.7 * sc).round() as i32
        } else {
            (2.0 * sc).round() as i32
        };
        let sy = bar_y + inset_y;
        let sh = bar_h - inset_y * 2;
        if sh < 16 || bar_w < 8 {
            return None;
        }
        let outer_rim_px = (0.5 * sc).round().clamp(1.0, 2.0) as i32;
        let strip_w = (1.2 * sc).round().clamp(1.0, 3.0) as i32;
        let sx = if bar_edge == BarEdge::Left {
            (bar_x + outer_rim_px).min(bar_x + bar_w - strip_w)
        } else {
            (bar_x + bar_w - outer_rim_px - strip_w).max(bar_x)
        };
        return Some((sx, sy, strip_w, sh));
    }
    let inset_x = if bar_style == BarStyle::FloatingDock {
        let bar_h_log = bar_h as f32 / sc;
        let dock_r = dock_corner_radius.min(bar_h_log * 0.5);
        (dock_r * 0.7 * sc).round() as i32
    } else {
        (2.0 * sc).round() as i32
    };
    let sx = bar_x + inset_x;
    let sw = bar_w - inset_x * 2;
    if sw < 16 || bar_h < 8 {
        return None;
    }
    let outer_rim_px = (0.5 * sc).round().clamp(1.0, 2.0) as i32;
    let strip_h = (1.2 * sc).round().clamp(1.0, 3.0) as i32;
    let sy = if bar_edge == BarEdge::Top {
        (bar_y + outer_rim_px).min(bar_y + bar_h - strip_h)
    } else {
        (bar_y + bar_h - outer_rim_px - strip_h).max(bar_y)
    };
    Some((sx, sy, sw, strip_h))
}

#[inline]
pub(super) fn smoothstep_luma(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-4)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn compute_control_plate_style(
    bar_style: BarStyle,
    material: BackdropMaterial,
    dark_mode: bool,
    local_luma: Option<f32>,
) -> BarControlPlateStyle {
    let light_t = if material == BackdropMaterial::Solid {
        if dark_mode { 0.0 } else { 1.0 }
    } else if let Some(luma) = local_luma {
        smoothstep_luma(0.36, 0.64, luma)
    } else if dark_mode {
        0.0
    } else {
        1.0
    };
    let is_dock = bar_style == BarStyle::FloatingDock;

    let (dark_plate, light_plate) = match material {
        BackdropMaterial::LiquidGlass => {
            if is_dock {
                (
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.09),
                        hover_border: Rgba::new(255, 255, 255, 0.11),
                        active_fill: Rgba::new(255, 255, 255, 0.145),
                        active_border: Rgba::new(255, 255, 255, 0.17),
                    },
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.42),
                        hover_border: Rgba::new(0, 0, 0, 0.07),
                        active_fill: Rgba::new(255, 255, 255, 0.60),
                        active_border: Rgba::new(0, 0, 0, 0.11),
                    },
                )
            } else {
                (
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.085),
                        hover_border: Rgba::new(255, 255, 255, 0.11),
                        active_fill: Rgba::new(255, 255, 255, 0.135),
                        active_border: Rgba::new(255, 255, 255, 0.165),
                    },
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.50),
                        hover_border: Rgba::new(0, 0, 0, 0.09),
                        active_fill: Rgba::new(255, 255, 255, 0.68),
                        active_border: Rgba::new(0, 0, 0, 0.13),
                    },
                )
            }
        }
        BackdropMaterial::Acrylic => {
            if is_dock {
                (
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.12),
                        hover_border: Rgba::new(255, 255, 255, 0.10),
                        active_fill: Rgba::new(255, 255, 255, 0.18),
                        active_border: Rgba::new(255, 255, 255, 0.15),
                    },
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.48),
                        hover_border: Rgba::new(0, 0, 0, 0.065),
                        active_fill: Rgba::new(255, 255, 255, 0.64),
                        active_border: Rgba::new(0, 0, 0, 0.10),
                    },
                )
            } else {
                (
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.12),
                        hover_border: Rgba::new(255, 255, 255, 0.12),
                        active_fill: Rgba::new(255, 255, 255, 0.18),
                        active_border: Rgba::new(255, 255, 255, 0.18),
                    },
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.56),
                        hover_border: Rgba::new(0, 0, 0, 0.08),
                        active_fill: Rgba::new(255, 255, 255, 0.72),
                        active_border: Rgba::new(0, 0, 0, 0.12),
                    },
                )
            }
        }
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt => (
            BarControlPlateStyle {
                hover_fill: Rgba::new(255, 255, 255, 0.09),
                hover_border: Rgba::new(255, 255, 255, 0.09),
                active_fill: Rgba::new(255, 255, 255, 0.14),
                active_border: Rgba::new(255, 255, 255, 0.14),
            },
            BarControlPlateStyle {
                hover_fill: Rgba::new(255, 255, 255, 0.68),
                hover_border: Rgba::new(0, 0, 0, 0.08),
                active_fill: Rgba::new(255, 255, 255, 0.84),
                active_border: Rgba::new(0, 0, 0, 0.11),
            },
        ),
        BackdropMaterial::Solid => (
            BarControlPlateStyle {
                hover_fill: Rgba::new(255, 255, 255, 0.095),
                hover_border: Rgba::new(255, 255, 255, 0.10),
                active_fill: Rgba::new(255, 255, 255, 0.15),
                active_border: Rgba::new(255, 255, 255, 0.16),
            },
            BarControlPlateStyle {
                hover_fill: Rgba::new(0, 0, 0, 0.055),
                hover_border: Rgba::new(0, 0, 0, 0.08),
                active_fill: Rgba::new(0, 0, 0, 0.095),
                active_border: Rgba::new(0, 0, 0, 0.12),
            },
        ),
    };

    BarControlPlateStyle {
        hover_fill: Rgba::lerp(dark_plate.hover_fill, light_plate.hover_fill, light_t),
        hover_border: Rgba::lerp(dark_plate.hover_border, light_plate.hover_border, light_t),
        active_fill: Rgba::lerp(dark_plate.active_fill, light_plate.active_fill, light_t),
        active_border: Rgba::lerp(dark_plate.active_border, light_plate.active_border, light_t),
    }
}

pub(super) fn draw_control_plate(
    surface: &DCompSurface,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    style: BarControlPlateStyle,
    active: bool,
) {
    let (fill, border) = if active {
        (style.active_fill, style.active_border)
    } else {
        (style.hover_fill, style.hover_border)
    };
    surface.fast_fill_round_rect(x, y, w, h, r, fill);
    if border.a > 0.005 {
        surface.fast_stroke_round_rect(
            x + 0.5,
            y + 0.5,
            (w - 1.0).max(1.0),
            (h - 1.0).max(1.0),
            r,
            1.0,
            border,
        );
    }
}

pub(super) fn draw_control_plate_level(
    surface: &DCompSurface,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    style: BarControlPlateStyle,
    level: f32,
) {
    let lv = level.clamp(0.0, 1.0);
    if lv <= 0.004 {
        return;
    }
    let (fill, border) = if lv <= 0.5 {
        let t = lv * 2.0;
        (
            style.hover_fill.with_alpha(style.hover_fill.a * t),
            style.hover_border.with_alpha(style.hover_border.a * t),
        )
    } else {
        let t = (lv - 0.5) * 2.0;
        (
            Rgba::lerp(style.hover_fill, style.active_fill, t),
            Rgba::lerp(style.hover_border, style.active_border, t),
        )
    };
    surface.fast_fill_round_rect(x, y, w, h, r, fill);
    if border.a > 0.005 {
        surface.fast_stroke_round_rect(
            x + 0.5,
            y + 0.5,
            (w - 1.0).max(1.0),
            (h - 1.0).max(1.0),
            r,
            1.0,
            border,
        );
    }
}

#[inline]
pub(super) fn resolve_control_plate_active(active: bool, hovered: bool) -> Option<bool> {
    if active {
        Some(true)
    } else if hovered {
        Some(false)
    } else {
        None
    }
}

const FIXED_CONTROL_COUNT: usize = 12;

pub(super) fn fixed_control_slot_idx(kind: BarControlKind) -> Option<usize> {
    match kind {
        BarControlKind::Start => Some(0),
        BarControlKind::Search => Some(1),
        BarControlKind::TaskView => Some(2),
        BarControlKind::AppOverflow => Some(3),
        BarControlKind::TrayOverflow => Some(4),
        BarControlKind::SysMonitor => Some(5),
        BarControlKind::ImeMode => Some(6),
        BarControlKind::ImeBrand => Some(7),
        BarControlKind::QuickSettings => Some(8),
        BarControlKind::Clock => Some(9),
        BarControlKind::Notifications => Some(10),
        BarControlKind::ShowDesktop => Some(11),
        BarControlKind::TrayItem(_) => None,
    }
}

/// Computes the centroid-locked rotation angle (degrees, 0° = down, 180° = up)
/// for the Tray Overflow chevron given bar orientation and open progress `0.0..=1.0`.
pub(crate) fn tray_chevron_angle_deg(expand_downward: bool, open_t: f32) -> f32 {
    let t = open_t.clamp(0.0, 1.0);
    if expand_downward {
        180.0 * t
    } else {
        180.0 * (1.0 - t)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BarControlAnimTargets {
    pub(super) tray_chevron_open: f32,
    pub(super) app_overflow_open: f32,
    pub(super) start_hover: f32,
    pub(super) start_press: f32,
    pub(super) search_hover: f32,
    pub(super) search_press: f32,
    pub(super) task_view_spread: f32,
    pub(super) task_view_press: f32,
    pub(super) plate_levels: [f32; FIXED_CONTROL_COUNT],
}

#[derive(Clone, Debug)]
pub(super) struct BarControlAnimState {
    pub(super) tray_chevron_open: Spring,
    pub(super) app_overflow_open: Spring,
    pub(super) start_hover: Spring,
    pub(super) start_press: Spring,
    pub(super) search_hover: Spring,
    pub(super) search_press: Spring,
    pub(super) task_view_spread: Spring,
    pub(super) task_view_press: Spring,
    pub(super) plate_levels: [Spring; FIXED_CONTROL_COUNT],
}

impl Default for BarControlAnimState {
    fn default() -> Self {
        Self {
            tray_chevron_open: Spring::new(0.0, 0.22, 0.08),
            app_overflow_open: Spring::new(0.0, 0.20, 0.06),
            start_hover: Spring::new(0.0, 0.16, 0.10),
            start_press: Spring::new(0.0, 0.13, 0.04),
            search_hover: Spring::new(0.0, 0.16, 0.08),
            search_press: Spring::new(0.0, 0.13, 0.04),
            task_view_spread: Spring::new(0.0, 0.18, 0.10),
            task_view_press: Spring::new(0.0, 0.13, 0.04),
            plate_levels: std::array::from_fn(|_| Spring::new(0.0, 0.14, 0.04)),
        }
    }
}

impl BarControlAnimState {
    pub(super) fn plate_level(&self, kind: BarControlKind) -> f32 {
        fixed_control_slot_idx(kind)
            .map(|i| self.plate_levels[i].value.clamp(0.0, 1.0))
            .unwrap_or(0.0)
    }

    pub(super) fn sync_targets(&mut self, targets: &BarControlAnimTargets, animate: bool) -> bool {
        let mut snapped = false;
        let mut apply = |sp: &mut Spring, t: f32| {
            if animate {
                sp.set_target(t);
            } else {
                if (sp.value - t).abs() >= 0.001 || sp.velocity.abs() >= 0.005 {
                    snapped = true;
                }
                sp.snap(t);
            }
        };
        apply(&mut self.tray_chevron_open, targets.tray_chevron_open);
        apply(&mut self.app_overflow_open, targets.app_overflow_open);
        apply(&mut self.start_hover, targets.start_hover);
        apply(&mut self.start_press, targets.start_press);
        apply(&mut self.search_hover, targets.search_hover);
        apply(&mut self.search_press, targets.search_press);
        apply(&mut self.task_view_spread, targets.task_view_spread);
        apply(&mut self.task_view_press, targets.task_view_press);
        for i in 0..FIXED_CONTROL_COUNT {
            apply(&mut self.plate_levels[i], targets.plate_levels[i]);
        }
        snapped
    }

    pub(super) fn step(&mut self, dt: f32) -> bool {
        let mut moving = false;
        moving |= self.tray_chevron_open.step(dt);
        moving |= self.app_overflow_open.step(dt);
        moving |= self.start_hover.step(dt);
        moving |= self.start_press.step(dt);
        moving |= self.search_hover.step(dt);
        moving |= self.search_press.step(dt);
        moving |= self.task_view_spread.step(dt);
        moving |= self.task_view_press.step(dt);
        for sp in &mut self.plate_levels {
            moving |= sp.step(dt);
        }
        moving
    }

    pub(super) fn is_settled_at(&self, targets: &BarControlAnimTargets) -> bool {
        let settled = |sp: &Spring, t: f32| (sp.value - t).abs() < 0.002 && sp.velocity.abs() < 0.01;
        settled(&self.tray_chevron_open, targets.tray_chevron_open)
            && settled(&self.app_overflow_open, targets.app_overflow_open)
            && settled(&self.start_hover, targets.start_hover)
            && settled(&self.start_press, targets.start_press)
            && settled(&self.search_hover, targets.search_hover)
            && settled(&self.search_press, targets.search_press)
            && settled(&self.task_view_spread, targets.task_view_spread)
            && settled(&self.task_view_press, targets.task_view_press)
            && self
                .plate_levels
                .iter()
                .zip(targets.plate_levels.iter())
                .all(|(sp, &t)| settled(sp, t))
    }

    pub(super) fn snap_rest(&mut self) {
        self.tray_chevron_open.snap(0.0);
        self.app_overflow_open.snap(0.0);
        self.start_hover.snap(0.0);
        self.start_press.snap(0.0);
        self.search_hover.snap(0.0);
        self.search_press.snap(0.0);
        self.task_view_spread.snap(0.0);
        self.task_view_press.snap(0.0);
        for sp in &mut self.plate_levels {
            sp.snap(0.0);
        }
    }
}

pub(super) fn compute_bar_control_anim_targets(
    tray_open_here: bool,
    tray_drag_over_overflow: bool,
    app_overflow_open_here: bool,
    open_flags: OpenFlyoutFlags,
    hovered_control: Option<BarControlKind>,
    pressed_control: Option<BarControlKind>,
    ctx_locked_control: Option<BarControlKind>,
) -> BarControlAnimTargets {
    let tray_active = tray_open_here || tray_drag_over_overflow;
    let is_hov = |k: BarControlKind| hovered_control == Some(k);
    let is_press = |k: BarControlKind| pressed_control == Some(k);
    let is_ctx = |k: BarControlKind| ctx_locked_control == Some(k);

    let active_flags = [
        open_flags.start || is_ctx(BarControlKind::Start),
        open_flags.search || is_ctx(BarControlKind::Search),
        open_flags.task_view || is_ctx(BarControlKind::TaskView),
        app_overflow_open_here || is_ctx(BarControlKind::AppOverflow),
        tray_active || is_ctx(BarControlKind::TrayOverflow),
        open_flags.monitor_panel || is_ctx(BarControlKind::SysMonitor),
        is_ctx(BarControlKind::ImeMode),
        open_flags.ime_switcher || is_ctx(BarControlKind::ImeBrand),
        open_flags.qs || is_ctx(BarControlKind::QuickSettings),
        open_flags.cal || is_ctx(BarControlKind::Clock),
        open_flags.notif || is_ctx(BarControlKind::Notifications),
        is_ctx(BarControlKind::ShowDesktop),
    ];
    let kinds = [
        BarControlKind::Start,
        BarControlKind::Search,
        BarControlKind::TaskView,
        BarControlKind::AppOverflow,
        BarControlKind::TrayOverflow,
        BarControlKind::SysMonitor,
        BarControlKind::ImeMode,
        BarControlKind::ImeBrand,
        BarControlKind::QuickSettings,
        BarControlKind::Clock,
        BarControlKind::Notifications,
        BarControlKind::ShowDesktop,
    ];
    let mut plate_levels = [0.0f32; FIXED_CONTROL_COUNT];
    for i in 0..FIXED_CONTROL_COUNT {
        let k = kinds[i];
        plate_levels[i] = if active_flags[i] || is_press(k) {
            1.0
        } else if is_hov(k) {
            0.5
        } else {
            0.0
        };
    }

    BarControlAnimTargets {
        tray_chevron_open: if tray_active { 1.0 } else { 0.0 },
        app_overflow_open: if app_overflow_open_here { 1.0 } else { 0.0 },
        start_hover: if is_hov(BarControlKind::Start) || active_flags[0] { 1.0 } else { 0.0 },
        start_press: if is_press(BarControlKind::Start) { 1.0 } else { 0.0 },
        search_hover: if is_hov(BarControlKind::Search) || active_flags[1] { 1.0 } else { 0.0 },
        search_press: if is_press(BarControlKind::Search) { 1.0 } else { 0.0 },
        task_view_spread: if is_hov(BarControlKind::TaskView) || active_flags[2] { 1.0 } else { 0.0 },
        task_view_press: if is_press(BarControlKind::TaskView) { 1.0 } else { 0.0 },
        plate_levels,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_app_slot_plate_rect(
    cx: f32,
    plate_cy: f32,
    draw_sz: f32,
    rest_sz: f32,
    bar_top: f32,
    bar_h: f32,
    expand_downward: bool,
    is_running: bool,
    neighbor_gap: f32,
) -> (f32, f32, f32, f32, f32) {
    let zoom_ratio = (draw_sz / rest_sz.max(16.0)).clamp(0.85, 2.2);
    let desired_plate_gap = 3.0f32.min(neighbor_gap * 0.45);
    let safe_rest_pad_x = (neighbor_gap - desired_plate_gap).clamp(2.0, 10.0);
    let rest_plate_w = (rest_sz + safe_rest_pad_x).max(24.0);
    let rest_plate_h = (bar_h - 6.0).max(24.0);
    let rest_cy = bar_top + bar_h * 0.5;
    let lift_dy = plate_cy - rest_cy;

    let (plate_w, plate_y, plate_h, plate_r) = if zoom_ratio <= 1.001 {
        let w = rest_plate_w;
        let h = rest_plate_h.max(rest_sz + 6.0).min((bar_h - 4.0).max(24.0));
        (w, plate_cy - h * 0.5, h, 7.0)
    } else {
        let rest_pad_x = (rest_plate_w - rest_sz).max(2.0);
        let zoom_t = ((zoom_ratio - 1.0) / 0.25).clamp(0.0, 1.0);
        let safe_mag_pad_x = rest_pad_x.min((neighbor_gap * 0.88).max(2.0));
        let pad_x = rest_pad_x + (safe_mag_pad_x - rest_pad_x) * zoom_t;
        let w = (draw_sz + pad_x).max(24.0);

        let rest_pad_y = (rest_plate_h - rest_sz).max(8.0);
        let pad_y = rest_pad_y + (zoom_ratio - 1.0).clamp(0.0, 1.2) * 3.0;
        let half_h = (draw_sz + pad_y) * 0.5;
        let mut top = plate_cy - half_h;
        let mut bot = plate_cy + half_h;
        if !expand_downward {
            let max_bot = bar_top + bar_h - 3.0;
            if is_running && zoom_ratio > 1.05 {
                let pill_y = bar_top + bar_h - 7.0 + lift_dy * 0.35;
                bot = bot.max(pill_y + 3.5);
            }
            bot = bot.min(max_bot);
            top = top.min(plate_cy - draw_sz * 0.5 - 3.0);
            bot = bot
                .max(plate_cy + draw_sz * 0.5 + 3.0)
                .min(bar_top + bar_h - 2.0);
        } else {
            let min_top = bar_top + 3.0;
            if is_running && zoom_ratio > 1.05 {
                let pill_y = bar_top + 4.5 + lift_dy * 0.35;
                top = top.min(pill_y - 1.5);
            }
            top = top.max(min_top);
            bot = bot.max(plate_cy + draw_sz * 0.5 + 3.0);
            top = top
                .min(plate_cy - draw_sz * 0.5 - 3.0)
                .max(bar_top + 2.0);
        }
        let h = (bot - top).max(24.0);
        let r = (7.0 + (zoom_ratio - 1.0).clamp(0.0, 1.2) * 4.0).clamp(5.0, 11.0);
        (w, top, h, r)
    };

    let plate_x = cx - plate_w * 0.5;
    (plate_x, plate_y, plate_w, plate_h, plate_r)
}

pub(crate) fn resolve_app_slot_plate_style(
    slot_plate: BarControlPlateStyle,
    is_dock: bool,
    any_active: bool,
    is_hov: bool,
    zoom_ratio: f32,
    bar_mag_enabled: bool,
) -> Option<(BarControlPlateStyle, bool)> {
    if !is_dock {
        if any_active && is_hov {
            return Some((
                BarControlPlateStyle {
                    active_fill: slot_plate
                        .active_fill
                        .with_alpha((slot_plate.active_fill.a * 1.12).min(0.86)),
                    active_border: slot_plate
                        .active_border
                        .with_alpha((slot_plate.active_border.a * 1.16).min(0.42)),
                    ..slot_plate
                },
                true,
            ));
        }
        if any_active {
            return Some((slot_plate, true));
        }
        if is_hov {
            return Some((slot_plate, false));
        }
        return None;
    }

    let wave_fade = (1.0 - (zoom_ratio - 1.02) / 0.14).clamp(0.0, 1.0);
    if any_active {
        let floor = if is_hov { 0.78 } else { 0.0 };
        let alpha_mul = wave_fade.max(floor);
        if alpha_mul > 0.03 {
            return Some((
                BarControlPlateStyle {
                    active_fill: slot_plate.active_fill.with_alpha(slot_plate.active_fill.a * alpha_mul),
                    active_border: slot_plate.active_border.with_alpha(slot_plate.active_border.a * alpha_mul),
                    ..slot_plate
                },
                true,
            ));
        }
    } else if is_hov {
        if !bar_mag_enabled || zoom_ratio <= 1.02 {
            return Some((slot_plate, false));
        }
        return Some((
            BarControlPlateStyle {
                hover_fill: slot_plate.hover_fill.with_alpha(slot_plate.hover_fill.a * 0.78),
                hover_border: slot_plate.hover_border.with_alpha(slot_plate.hover_border.a * 0.78),
                ..slot_plate
            },
            false,
        ));
    }
    None
}

pub(super) struct EdgeTriggerPreviewOverlay {
    pub(super) hwnds: Vec<HWND>,
}

impl EdgeTriggerPreviewOverlay {
    pub(super) fn sync(&mut self, monitors: &[MonitorDesc], edge: BarEdge, thickness_px: Option<i32>, accent: Rgba) {
        let Some(px) = thickness_px.filter(|&v| v > 0) else {
            self.clear();
            return;
        };
        let px = px.clamp(1, 24);
        unsafe extern "system" fn edge_preview_wndproc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_NCHITTEST {
                return LRESULT(HTTRANSPARENT as isize);
            }
            if msg == WM_ERASEBKGND {
                return LRESULT(1);
            }
            if msg == WM_PAINT {
                use windows::Win32::Graphics::Gdi::{
                    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT,
                };
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let cref = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32;
                let brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(cref));
                let mut rc = RECT::default();
                let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                let _ = FillRect(hdc, &rc, brush);
                let _ = DeleteObject(brush);
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls = to_wide("BattenEdgePreview");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(edge_preview_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let cref: u32 = ((accent.b.clamp(0.0, 1.0) * 255.0).round() as u32) << 16
                | ((accent.g.clamp(0.0, 1.0) * 255.0).round() as u32) << 8
                | ((accent.r.clamp(0.0, 1.0) * 255.0).round() as u32);
            while self.hwnds.len() > monitors.len() {
                if let Some(h) = self.hwnds.pop() {
                    let _ = DestroyWindow(h);
                }
            }
            for (i, mon) in monitors.iter().enumerate() {
                let (x, y, w, h) = match edge {
                    BarEdge::Top => (mon.bounds.left, mon.bounds.top, mon.width_px().max(1), px),
                    BarEdge::Bottom => (mon.bounds.left, mon.bounds.bottom - px, mon.width_px().max(1), px),
                    BarEdge::Left => (mon.bounds.left, mon.bounds.top, px, mon.height_px().max(1)),
                    BarEdge::Right => (mon.bounds.right - px, mon.bounds.top, px, mon.height_px().max(1)),
                };
                if i >= self.hwnds.len() {
                    if let Ok(h_wnd) = CreateWindowExW(
                        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                        PCWSTR(cls.as_ptr()),
                        PCWSTR::null(),
                        WS_POPUP,
                        x,
                        y,
                        w,
                        h,
                        None,
                        None,
                        hinst,
                        None,
                    ) {
                        let _ = SetLayeredWindowAttributes(h_wnd, windows::Win32::Foundation::COLORREF(0), 200, LWA_ALPHA);
                        self.hwnds.push(h_wnd);
                    }
                }
                if let Some(&h_wnd) = self.hwnds.get(i) {
                    SetWindowLongPtrW(h_wnd, GWLP_USERDATA, cref as isize);
                    let _ = SetWindowPos(h_wnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h_wnd, None, true);
                }
            }
        }
    }

    pub(super) fn clear(&mut self) {
        for h in self.hwnds.drain(..) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}

impl Drop for EdgeTriggerPreviewOverlay {
    fn drop(&mut self) {
        self.clear();
    }
}

pub(crate) fn compute_fullscreen_bottom_seam_rect(fs_rc: RECT, mon_bounds: RECT) -> Option<RECT> {
    if mon_bounds.right <= mon_bounds.left || mon_bounds.bottom <= mon_bounds.top {
        return None;
    }
    if fs_rc.right <= fs_rc.left || fs_rc.bottom <= fs_rc.top {
        return None;
    }
    if fs_rc.left > mon_bounds.left + 2
        || fs_rc.top > mon_bounds.top + 2
        || fs_rc.right < mon_bounds.right - 2
    {
        return None;
    }
    let gap_h = mon_bounds.bottom - fs_rc.bottom;
    if !(1..=2).contains(&gap_h) {
        return None;
    }
    let left = fs_rc.left.max(mon_bounds.left);
    let right = fs_rc.right.min(mon_bounds.right);
    if right <= left {
        return None;
    }
    Some(RECT {
        left,
        top: fs_rc.bottom,
        right,
        bottom: mon_bounds.bottom,
    })
}

pub(crate) fn compute_fullscreen_seam_source_rect(
    fs_rc: RECT,
    mon_bounds: RECT,
    src_w: i32,
    src_h: i32,
    gap_h: i32,
) -> Option<RECT> {
    if src_w <= 0 || src_h <= 0 || !(1..=2).contains(&gap_h) {
        return None;
    }
    let fs_w = fs_rc.right - fs_rc.left;
    let fs_h = fs_rc.bottom - fs_rc.top;
    if fs_w <= 0 || fs_h <= 0 {
        return None;
    }
    let dest_left = fs_rc.left.max(mon_bounds.left);
    let dest_right = fs_rc.right.min(mon_bounds.right);
    if dest_right <= dest_left {
        return None;
    }
    let src_left = (((dest_left - fs_rc.left) as i64 * src_w as i64) / fs_w as i64)
        .clamp(0, (src_w - 1) as i64) as i32;
    let src_right = (((dest_right - fs_rc.left) as i64 * src_w as i64) / fs_w as i64)
        .clamp((src_left + 1) as i64, src_w as i64) as i32;
    let sample_h = gap_h.min(src_h);
    let src_top = (src_h - sample_h).max(0);
    Some(RECT {
        left: src_left,
        top: src_top,
        right: src_right,
        bottom: src_h,
    })
}

#[derive(Default)]
pub(super) struct FullscreenSeamCover {
    hwnd: HWND,
    thumb: isize,
    source_hwnd: isize,
    last_rect: Option<RECT>,
    last_src_rect: Option<RECT>,
}

impl FullscreenSeamCover {
    fn ensure_hwnd(&mut self) -> HWND {
        use std::sync::Once;
        use windows::Win32::Foundation::COLORREF;
        use windows::Win32::Graphics::Dwm::{
            DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        };
        use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            RegisterClassExW, CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, MA_NOACTIVATE, WM_MOUSEACTIVATE,
            WM_NCHITTEST, WNDCLASSEXW,
        };

        unsafe extern "system" fn seam_cover_wndproc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            match msg {
                WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
                WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }

        if !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() } {
            return self.hwnd;
        }
        static SEAM_CLASS_REG: Once = Once::new();
        let class_w = to_wide("BattenFullscreenSeamCover");
        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            SEAM_CLASS_REG.call_once(|| {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(seam_cover_wndproc),
                    hInstance: hinst.into(),
                    hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                    lpszClassName: PCWSTR(class_w.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassExW(&wc);
            });
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class_w.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            if !hwnd.0.is_null() {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let val_true = BOOL(1);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_EXCLUDED_FROM_PEEK,
                    &val_true as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_TRANSITIONS_FORCEDISABLED,
                    &val_true as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
                let corner = DWMWCP_DONOTROUND;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &corner as *const _ as *const _,
                    std::mem::size_of_val(&corner) as u32,
                );
            }
            self.hwnd = hwnd;
            self.last_rect = None;
            hwnd
        }
    }

    fn unregister_thumb(&mut self) {
        use windows::Win32::Graphics::Dwm::DwmUnregisterThumbnail;

        if self.thumb != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.thumb);
            }
            self.thumb = 0;
        }
        self.source_hwnd = 0;
        self.last_src_rect = None;
    }

    pub(super) fn show_for(&mut self, fs_hwnd: HWND, fs_rc: RECT, mon_bounds: RECT) {
        use windows::Win32::Graphics::Dwm::{
            DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUpdateThumbnailProperties,
            DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
            DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
        };
        use windows::Win32::UI::WindowsAndMessaging::{GetWindow, GW_HWNDNEXT};

        let Some(seam_rc) = compute_fullscreen_bottom_seam_rect(fs_rc, mon_bounds) else {
            self.hide();
            return;
        };
        if fs_hwnd.0.is_null() || !unsafe { IsWindow(fs_hwnd).as_bool() } {
            self.hide();
            return;
        }
        let hwnd = self.ensure_hwnd();
        if hwnd.0.is_null() {
            return;
        }
        let _diag = crate::native::crash_diag::enter_diag_op(
            crate::native::crash_diag::DiagOp::FullscreenSeamShow,
            0,
        );

        let source_raw = fs_hwnd.0 as isize;
        let mut source_changed = false;
        if self.source_hwnd != source_raw || self.thumb == 0 {
            self.unregister_thumb();
            self.source_hwnd = source_raw;
            self.thumb = unsafe { DwmRegisterThumbnail(hwnd, fs_hwnd).unwrap_or(0) };
            source_changed = true;
        }

        let w = (seam_rc.right - seam_rc.left).max(1);
        let h = (seam_rc.bottom - seam_rc.top).max(1);
        let was_visible = unsafe { IsWindowVisible(hwnd).as_bool() };
        let rect_changed = self.last_rect != Some(seam_rc);
        let z_drifted = unsafe { GetWindow(fs_hwnd, GW_HWNDNEXT) != Ok(hwnd) };
        if !was_visible || rect_changed || z_drifted {
            unsafe {
                let fs_topmost =
                    (GetWindowLongPtrW(fs_hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
                let self_topmost =
                    (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
                if fs_topmost && !self_topmost {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        seam_rc.left,
                        seam_rc.top,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
                let _ = SetWindowPos(
                    hwnd,
                    fs_hwnd,
                    seam_rc.left,
                    seam_rc.top,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                );
            }
            self.last_rect = Some(seam_rc);
        }

        if self.thumb != 0 {
            if let Ok(sz) = unsafe { DwmQueryThumbnailSourceSize(self.thumb) } {
                if let Some(src_rc) =
                    compute_fullscreen_seam_source_rect(fs_rc, mon_bounds, sz.cx, sz.cy, h)
                {
                    if !was_visible || source_changed || rect_changed || self.last_src_rect != Some(src_rc) {
                        let props = DWM_THUMBNAIL_PROPERTIES {
                            dwFlags: DWM_TNP_RECTDESTINATION
                                | DWM_TNP_RECTSOURCE
                                | DWM_TNP_OPACITY
                                | DWM_TNP_VISIBLE
                                | DWM_TNP_SOURCECLIENTAREAONLY,
                            rcDestination: RECT {
                                left: 0,
                                top: 0,
                                right: w,
                                bottom: h,
                            },
                            rcSource: src_rc,
                            opacity: 255,
                            fVisible: BOOL(1),
                            fSourceClientAreaOnly: BOOL(0),
                        };
                        unsafe {
                            let _ = DwmUpdateThumbnailProperties(self.thumb, &props);
                        }
                        self.last_src_rect = Some(src_rc);
                    }
                }
            }
        }
    }

    pub(super) fn hide(&mut self) {
        self.unregister_thumb();
        self.last_rect = None;
        if !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() } {
            if unsafe { IsWindowVisible(self.hwnd).as_bool() } {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }
    }
}

impl Drop for FullscreenSeamCover {
    fn drop(&mut self) {
        self.unregister_thumb();
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

pub(super) unsafe fn enforce_bar_z_order(
    bar: &BarViewState,
    cfg: &Config,
    visible: bool,
    above_anchor: Option<HWND>,
) {
    if !visible {
        if IsWindowVisible(bar.backdrop_hwnd).as_bool() {
            let _ = ShowWindow(bar.backdrop_hwnd, SW_HIDE);
        }
        if IsWindowVisible(bar.overlay_hwnd).as_bool() {
            let _ = ShowWindow(bar.overlay_hwnd, SW_HIDE);
        }
        return;
    }
    let valid_above = above_anchor.filter(|&ah| {
        !ah.0.is_null()
            && IsWindow(ah).as_bool()
            && IsWindowVisible(ah).as_bool()
            && (GetWindowLongPtrW(ah, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
    });
    let prot_below = crate::native::find_lowest_protected_topmost_above(bar.overlay_hwnd, bar.mon.bounds);
    let overlay_after = match (valid_above, prot_below) {
        (Some(a), Some(p)) => crate::native::pick_lower_in_z_order(a, p),
        (Some(a), None) => a,
        (None, Some(p)) => p,
        (None, None) => HWND_TOPMOST,
    };
    let mut ov_flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    if !IsWindowVisible(bar.overlay_hwnd).as_bool() {
        ov_flags |= SWP_SHOWWINDOW;
    }
    let ov_is_topmost = (GetWindowLongPtrW(bar.overlay_hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
    if overlay_after != HWND_TOPMOST && !ov_is_topmost {
        let _ = SetWindowPos(
            bar.overlay_hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
    let _ = SetWindowPos(bar.overlay_hwnd, overlay_after, 0, 0, 0, 0, ov_flags);

    let want_backdrop = bar_needs_backdrop_host_for_bar(bar, cfg) && bar.rounded_backdrop.is_some();
    if !want_backdrop {
        if IsWindowVisible(bar.backdrop_hwnd).as_bool() {
            let _ = ShowWindow(bar.backdrop_hwnd, SW_HIDE);
        }
    } else {
        let mut bd_flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if !IsWindowVisible(bar.backdrop_hwnd).as_bool() {
            bd_flags |= SWP_SHOWWINDOW;
        }
        let bd_is_topmost = (GetWindowLongPtrW(bar.backdrop_hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
        if !bd_is_topmost {
            let _ = SetWindowPos(
                bar.backdrop_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        let _ = SetWindowPos(bar.backdrop_hwnd, bar.overlay_hwnd, 0, 0, 0, 0, bd_flags);
    }
}

pub(super) fn move_bar_backdrop_for_slide(bar: &mut BarViewState, dx: i32, dy: i32) {
    if (bar.backdrop_slide_dx_px != dx || bar.backdrop_slide_dy_px != dy)
        && !bar.backdrop_hwnd.0.is_null()
    {
        bar.backdrop_slide_dx_px = dx;
        bar.backdrop_slide_dy_px = dy;
        unsafe {
            let _ = SetWindowPos(
                bar.backdrop_hwnd,
                HWND::default(),
                bar.bar_x + dx,
                bar.bar_y + dy,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

pub(super) fn sync_bar_auto_hide_transform(bar: &mut BarViewState, cfg: &Config, commit_surface: bool) {
    let slide = bar.auto_hide_slide.value.clamp(0.0, 1.2);
    let (dx, dy) = match cfg.bar_edge {
        BarEdge::Top => (0.0, -slide * (bar.bar_h as f32 + 12.0)),
        BarEdge::Bottom => (0.0, slide * (bar.bar_h as f32 + 12.0)),
        BarEdge::Left => (-slide * (bar.bar_w as f32 + 12.0), 0.0),
        BarEdge::Right => (slide * (bar.bar_w as f32 + 12.0), 0.0),
    };
    bar.surface.set_visual_transform(1.0, dx, dy, 1.0);
    if commit_surface {
        let _ = bar.surface.commit_transform();
    }
    move_bar_backdrop_for_slide(bar, dx.round() as i32, dy.round() as i32);
}

pub(super) fn reset_bar_auto_hide_transform(bar: &mut BarViewState, commit_surface: bool) {
    bar.auto_hiding_out = false;
    bar.auto_hide_slide.snap(0.0);
    bar.auto_hide_slide.set_target(0.0);
    bar.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
    if commit_surface {
        let _ = bar.surface.commit_transform();
    }
    move_bar_backdrop_for_slide(bar, 0, 0);
}

pub(super) fn start_bar_auto_hide_reveal(bar: &mut BarViewState, cfg: &Config, animate: bool) {
    bar.auto_hidden = false;
    bar.auto_hiding_out = false;
    bar.auto_hide_slide.snap(if animate { 1.0 } else { 0.0 });
    bar.auto_hide_slide.set_target(0.0);
    sync_bar_auto_hide_transform(bar, cfg, true);
}

pub(crate) fn should_bar_dodge_hide(
    mode: AutoHideMode,
    overlaps_bar: bool,
    has_maximized: bool,
) -> bool {
    match mode {
        AutoHideMode::Never => false,
        AutoHideMode::Always => true,
        AutoHideMode::DodgeWindows => overlaps_bar || has_maximized,
        AutoHideMode::DodgeMaximized => has_maximized,
    }
}

pub(crate) fn compute_effective_bar_for_maximized(
    cfg: &Config,
    has_maximized: bool,
) -> (BarStyle, f32) {
    if !has_maximized {
        return (cfg.bar_style, 0.0);
    }
    match cfg.maximized_bar_style {
        MaximizedBarStyle::Keep => (cfg.bar_style, 0.0),
        MaximizedBarStyle::EnhanceBackdrop => {
            (cfg.bar_style, if cfg.is_dark() { 0.82 } else { 0.88 })
        }
        MaximizedBarStyle::SnapToEdge => {
            (BarStyle::Windows11, if cfg.is_dark() { 0.86 } else { 0.90 })
        }
    }
}

pub(super) fn bar_needs_backdrop_host(cfg: &Config) -> bool {
    crate::render::needs_glass_backdrop_host(
        cfg.material,
        cfg.glass_blur,
        cfg.dock_highlight_strength,
        cfg.liquid_specular,
    )
}

pub(super) fn bar_needs_backdrop_host_for_bar(bar: &BarViewState, cfg: &Config) -> bool {
    !bar.remote_compat_active && bar_needs_backdrop_host(cfg)
}

pub(super) fn sync_bar_backdrop(bar: &mut BarViewState, geom: &BarGeom, cfg: &Config) {
    if !bar_needs_backdrop_host_for_bar(bar, cfg) {
        // Keep the WinRT DesktopWindowTarget & HostBackdropBrush warm so toggling blur/materials never tears down DWM backdrop.
        unsafe {
            if IsWindowVisible(bar.backdrop_hwnd).as_bool() {
                let _ = ShowWindow(bar.backdrop_hwnd, SW_HIDE);
            }
        }
        return;
    }
    let eff_style = effective_bar_style_for_bar(bar, cfg);
    let r_px = if eff_style == BarStyle::FloatingDock {
        (cfg.dock_corner_radius.min(cfg.bar_height as f32 * 0.5)) * geom.scale
    } else {
        0.0
    };
    let sigma = crate::render::compute_bar_glass_blur_sigma(
        cfg.material,
        cfg.glass_blur,
        geom.scale,
    );
    let sat = crate::render::compute_glass_vibrancy_saturation(
        cfg.material,
        cfg.dock_highlight_strength,
        cfg.liquid_specular,
    );
    let bd_op = crate::render::compute_glass_backdrop_opacity(cfg.material, cfg.glass_blur);
    if let Some(ref mut rb) = bar.rounded_backdrop {
        if let Err(err) = rb.update_effect(geom.bar_w as f32, geom.bar_h as f32, r_px, sigma, sat, bd_op) {
            eprintln!("[Batten] RoundedBackdropHost update_effect failed (recreating): {err}");
            bar.rounded_backdrop = None;
        }
    }
    if bar.rounded_backdrop.is_none() {
        bar.rounded_backdrop = crate::render::RoundedBackdropHost::new_with_options(
            bar.backdrop_hwnd,
            geom.bar_w as f32,
            geom.bar_h as f32,
            r_px,
            sigma,
            sat,
            bd_op,
        );
    }
    if bar.rounded_backdrop.is_none() {
        unsafe {
            let _ = ShowWindow(bar.backdrop_hwnd, SW_HIDE);
        }
    }
}

pub(super) fn bar_bottom_visible_hwnd(bar: &BarViewState, cfg: &Config) -> HWND {
    if bar_needs_backdrop_host_for_bar(bar, cfg)
        && bar.rounded_backdrop.is_some()
        && !bar.backdrop_hwnd.0.is_null()
    {
        bar.backdrop_hwnd
    } else {
        bar.overlay_hwnd
    }
}

#[inline]
pub(super) fn bar_is_effectively_visible(bar: &BarViewState) -> bool {
    !bar.hidden_for_fullscreen && !bar.auto_hidden && bar.pre_hidden_for_fullscreen_until.is_none()
}

pub(super) fn clear_bar_transient_hover(bar: &mut BarViewState) {
    bar.hovered_control = None;
    bar.pressed_control = None;
    bar.hovered_slot = None;
    bar.pressed_slot = None;
    bar.cursor_local = None;
    bar.mouse_leave_tracked = false;
    bar.thumb_click_suppressed = None;
    bar.thumb_open_on_lbutton_down = None;
    bar.ctx_locked_control = None;
    bar.ctx_locked_cursor_x = None;
    bar.ctx_locked_slot_key = None;
    bar.ctx_locked_since = None;
}

pub(super) fn reset_bar_hover_and_anim_to_rest(bar: &mut BarViewState) {
    clear_bar_transient_hover(bar);
    bar.mouse_leave_tracked = false;
    bar.anim.reset_to_rest();
    bar.control_anim.snap_rest();
    for sp in &mut bar.tray_x_offsets {
        sp.snap(0.0);
    }
    bar.icon_protrusions.clear();
    bar.tooltip_protrusions.clear();
    bar.dt_carry_sec = 0.0;
    bar.needs_render = true;
}

pub(super) fn bar_has_unsettled_dock_motion(bar: &BarViewState) -> bool {
    !bar.anim.is_settled()
        || bar
            .tray_x_offsets
            .iter()
            .any(|s| s.value.abs() >= 0.05 || s.velocity.abs() >= 0.2)
}
