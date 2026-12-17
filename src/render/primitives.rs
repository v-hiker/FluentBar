use super::*;

#[inline]
pub fn draw_bitmap(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap, dst: D2D_RECT_F) {
    draw_bitmap_alpha(dc, bmp, dst, 1.0);
}

#[inline]
pub fn draw_bitmap_alpha(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap, dst: D2D_RECT_F, opacity: f32) {
    unsafe {
        dc.DrawBitmap(
            bmp,
            Some(&dst),
            opacity.clamp(0.0, 1.0),
            D2D1_INTERPOLATION_MODE_LINEAR,
            None,
            None,
        );
    }
}

/// Draws a bitmap into `dst` with optional rounded/circular clipping and aspect-ratio preservation.
pub fn draw_bitmap_rounded(
    dc: &ID2D1DeviceContext,
    bmp: &ID2D1Bitmap,
    dst: D2D_RECT_F,
    radius: f32,
    cover: bool,
) {
    let dw = (dst.right - dst.left).max(1.0);
    let dh = (dst.bottom - dst.top).max(1.0);
    let sz = unsafe { bmp.GetSize() };
    let sw = sz.width.max(1.0);
    let sh = sz.height.max(1.0);

    let (actual_dst, src_crop) = if cover {
        let scale = (dw / sw).max(dh / sh);
        let vis_w = (dw / scale).min(sw);
        let vis_h = (dh / scale).min(sh);
        let sx = ((sw - vis_w) * 0.5).max(0.0);
        let sy = ((sh - vis_h) * 0.5).max(0.0);
        (
            dst,
            Some(D2D_RECT_F {
                left: sx,
                top: sy,
                right: (sx + vis_w).max(sx + 1.0),
                bottom: (sy + vis_h).max(sy + 1.0),
            }),
        )
    } else {
        let scale = (dw / sw).min(dh / sh);
        let tw = sw * scale;
        let th = sh * scale;
        let x0 = dst.left + (dw - tw) * 0.5;
        let y0 = dst.top + (dh - th) * 0.5;
        (
            D2D_RECT_F {
                left: x0,
                top: y0,
                right: x0 + tw,
                bottom: y0 + th,
            },
            None,
        )
    };

    let clip_rect = if cover { dst } else { actual_dst };
    let r = radius
        .min((clip_rect.right - clip_rect.left) * 0.5)
        .min((clip_rect.bottom - clip_rect.top) * 0.5);
    let mut layer_pushed = false;
    unsafe {
        if r > 0.5 {
            if let Ok(factory) = dc.GetFactory() {
                if let Ok(geo) = factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                    rect: clip_rect,
                    radiusX: r,
                    radiusY: r,
                }) {
                    let mut params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: clip_rect,
                        geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    dc.PushLayer(&params, None);
                    std::mem::ManuallyDrop::drop(&mut params.geometricMask);
                    layer_pushed = true;
                }
            }
        }
        dc.DrawBitmap(
            bmp,
            Some(&actual_dst),
            1.0,
            D2D1_INTERPOLATION_MODE_LINEAR,
            src_crop.as_ref().map(|r| r as *const D2D_RECT_F),
            None,
        );
        if layer_pushed {
            dc.PopLayer();
        }
    }
}

thread_local! {
    pub(super) static ACTIVE_DC_BRUSH: std::cell::RefCell<Option<(usize, ID2D1SolidColorBrush)>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static APP_LOGO_BITMAP: std::cell::RefCell<Option<(usize, ID2D1Bitmap)>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static START_EMBLEM_UNIT_GEO: std::cell::RefCell<Option<(usize, ID2D1PathGeometry)>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static ROUND_CAP_STROKE_STYLE: std::cell::RefCell<Option<(usize, ID2D1StrokeStyle)>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static ROUND_JOIN_STROKE_STYLE: std::cell::RefCell<Option<(usize, ID2D1StrokeStyle)>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static UNIT_CHEVRON_GEO: std::cell::RefCell<Option<(usize, ID2D1PathGeometry)>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static WIC_FACTORY_CACHE: std::cell::RefCell<Option<windows::Win32::Graphics::Imaging::IWICImagingFactory>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static START_EMBLEM_GRAD_CACHE: std::cell::RefCell<Vec<((usize, [u32; 8]), ID2D1LinearGradientBrush)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    pub(super) static LINEAR_GRAD_CACHE: std::cell::RefCell<[Option<(LinearGradKey, ID2D1LinearGradientBrush)>; 24]> =
        const { std::cell::RefCell::new([const { None }; 24]) };
    pub(super) static MICA_BITMAP_BRUSH_CACHE: std::cell::RefCell<Vec<((usize, usize), ID2D1BitmapBrush1)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    pub(super) static WALLPAPER_SCALED_CACHE: std::cell::RefCell<Vec<(WallpaperScaledCacheKey, Vec<u8>, u32, u32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct WallpaperScaledCacheKey {
    pub(super) path: String,
    pub(super) file_len: u64,
    pub(super) mtime_nanos: u128,
    pub(super) max_w: u32,
    pub(super) max_h: u32,
}

pub(super) fn wallpaper_file_sig(path: &str) -> Option<(u64, u128)> {
    if path.is_empty() {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    let mtime_nanos = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((meta.len(), mtime_nanos))
}

pub(super) const MAX_CACHED_GRAD_STOPS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct LinearGradKey {
    dc_raw: usize,
    pub(super) coords: [i32; 4],
    pub(super) stop_count: u8,
    pub(super) stops: [[u32; 5]; MAX_CACHED_GRAD_STOPS],
}

impl LinearGradKey {
    pub(super) fn new(dc_raw: usize, p0: D2D_POINT_2F, p1: D2D_POINT_2F, stops: &[(f32, Rgba)]) -> Self {
        debug_assert!(stops.len() <= MAX_CACHED_GRAD_STOPS);
        let q = |v: f32| (v * 10.0).round() as i32;
        let mut key = Self {
            dc_raw,
            coords: [q(p0.x), q(p0.y), q(p1.x), q(p1.y)],
            stop_count: stops.len() as u8,
            stops: [[0; 5]; MAX_CACHED_GRAD_STOPS],
        };
        for (encoded, &(pos, color)) in key.stops.iter_mut().zip(stops) {
            let [r, g, b, a] = rgba_bits(color);
            *encoded = [pos.to_bits(), r, g, b, a];
        }
        key
    }
}

#[inline]
pub(super) fn rgba_bits(c: Rgba) -> [u32; 4] {
    [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]
}

#[inline]
pub fn clear_render_thread_caches() {
    WIC_FACTORY_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    ROUND_CAP_STROKE_STYLE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    ROUND_JOIN_STROKE_STYLE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    UNIT_CHEVRON_GEO.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    ACTIVE_DC_BRUSH.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    APP_LOGO_BITMAP.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    START_EMBLEM_UNIT_GEO.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    START_EMBLEM_GRAD_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            g.clear();
        }
    });
    LINEAR_GRAD_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            for e in g.iter_mut() {
                *e = None;
            }
        }
    });
    MICA_BITMAP_BRUSH_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            g.clear();
        }
    });
    WALLPAPER_SCALED_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            g.clear();
        }
    });
    shutdown_shared_winrt_compositor();
}

pub(super) fn cached_wic_factory() -> Option<windows::Win32::Graphics::Imaging::IWICImagingFactory> {
    use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    WIC_FACTORY_CACHE.with(|cell| {
        if let Ok(g) = cell.try_borrow() {
            if let Some(f) = g.as_ref() {
                return Some(f.clone());
            }
        }
        let f: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
                .ok()?;
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some(f.clone());
        }
        Some(f)
    })
}

#[inline]
pub(super) fn clear_dc_render_caches(dc: &ID2D1DeviceContext) {
    let raw = dc.as_raw() as usize;
    APP_LOGO_BITMAP.with_borrow_mut(|cache| {
        if cache.as_ref().is_some_and(|(context, _)| *context == raw) {
            *cache = None;
        }
    });
    START_EMBLEM_GRAD_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            g.retain(|((r, _), _)| *r != raw);
        }
    });
    LINEAR_GRAD_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            for entry in g.iter_mut() {
                if entry.as_ref().is_some_and(|(k, _)| k.dc_raw == raw) {
                    *entry = None;
                }
            }
        }
    });
    MICA_BITMAP_BRUSH_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            g.retain(|((context, _), _)| *context != raw);
        }
    });
}

#[inline]
pub(super) fn set_active_dc_brush(dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush) {
    let raw = dc.as_raw() as usize;
    ACTIVE_DC_BRUSH.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((raw, brush.clone()));
        }
    });
}

#[inline]
pub(super) fn clear_active_dc_brush(dc: &ID2D1DeviceContext) {
    let raw = dc.as_raw() as usize;
    ACTIVE_DC_BRUSH.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if matches!(&*g, Some((r, _)) if *r == raw) {
                *g = None;
            }
        }
    });
}

#[inline]
pub fn brush(dc: &ID2D1DeviceContext, color: Rgba) -> Option<ID2D1SolidColorBrush> {
    let raw = dc.as_raw() as usize;
    let cached = ACTIVE_DC_BRUSH.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().and_then(|(r, b)| (*r == raw).then(|| b.clone())))
    });
    if let Some(b) = cached {
        unsafe {
            b.SetColor(&color.to_d2d());
        }
        return Some(b);
    }
    unsafe { dc.CreateSolidColorBrush(&color.to_d2d(), None).ok() }
}

pub fn fill_round_rect(dc: &ID2D1DeviceContext, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
    if let Some(b) = brush(dc, color) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.FillRoundedRectangle(&rr, &b) };
    }
}

pub fn fill_circle(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, color: Rgba) {
    if r <= 0.0 {
        return;
    }
    if let Some(b) = brush(dc, color) {
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.FillEllipse(&ell, &b) };
    }
}

pub fn stroke_circle(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    r: f32,
    stroke_w: f32,
    color: Rgba,
) {
    if r <= 0.0 || stroke_w <= 0.0 {
        return;
    }
    if let Some(b) = brush(dc, color) {
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.DrawEllipse(&ell, &b, stroke_w, None) };
    }
}

/// Draws a crisp 2×3 six-dot drag grip centered at `(cx, cy)`.
pub fn draw_drag_grip(dc: &ID2D1DeviceContext, cx: f32, cy: f32, color: Rgba) {
    let dot = 2.6f32;
    let r = 1.3f32;
    for &ox in &[-2.5f32, 2.5f32] {
        for &oy in &[-5.0f32, 0.0f32, 5.0f32] {
            fill_round_rect(dc, cx + ox - dot * 0.5, cy + oy - dot * 0.5, dot, dot, r, color);
        }
    }
}

pub fn stroke_round_rect(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke: f32,
    color: Rgba,
) {
    if let Some(b) = brush(dc, color) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.DrawRoundedRectangle(&rr, &b, stroke, None) };
    }
}

thread_local! {
    static ACTIVE_D2D_FACTORY: std::cell::RefCell<Option<ID2D1Factory1>> =
        const { std::cell::RefCell::new(None) };
}

/// RAII scope guard binding the active `ID2D1Factory1` so stateless draw helpers
/// can emit genuine 3-segment G2 continuous squircles without changing signatures.
pub struct D2dFactoryGuard(Option<ID2D1Factory1>);

impl D2dFactoryGuard {
    pub fn enter(factory: &ID2D1Factory1) -> Self {
        let prev = ACTIVE_D2D_FACTORY.with(|cell| cell.borrow_mut().replace(factory.clone()));
        Self(prev)
    }
}

impl Drop for D2dFactoryGuard {
    fn drop(&mut self) {
        let prev = self.0.take();
        ACTIVE_D2D_FACTORY.with(|cell| {
            *cell.borrow_mut() = prev;
        });
    }
}

/// Creates a genuine 3-segment Apple/Figma-style G2-continuous squircle (`smoothing = 0.60`):
/// each corner uses an ease-in cubic Bézier from the flat edge, a central circular arc,
/// and an ease-out cubic Bézier to the perpendicular edge, avoiding distortion on wide pills.
pub fn create_squircle_geometry(
    factory: &ID2D1Factory1,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
) -> Option<ID2D1PathGeometry> {
    create_squircle_geometry_with_smoothing(factory, x, y, w, h, r, 0.30)
}

pub fn create_squircle_geometry_with_smoothing(
    factory: &ID2D1Factory1,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    smoothing: f32,
) -> Option<ID2D1PathGeometry> {
    use windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT;
    if w <= 1.0 || h <= 1.0 {
        return None;
    }
    let max_side = (w * 0.5).min(h * 0.5);
    let rr = r.max(0.0).min(max_side);
    if rr < 0.5 {
        return None;
    }
    let avail_s = ((max_side / rr) - 1.0).max(0.0);
    let eff_s = smoothing.clamp(0.0, 1.0).min(avail_s * 0.96);
    unsafe {
        let geo = factory.CreatePathGeometry().ok()?;
        let sink = geo.Open().ok()?;
        let r_x = x + w;
        let b_y = y + h;
        let arc_to = |px: f32, py: f32, radius: f32| {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x: px, y: py },
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        };
        if eff_s <= 0.02 {
            sink.BeginFigure(D2D_POINT_2F { x: x + rr, y }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: r_x - rr, y });
            arc_to(r_x, y + rr, rr);
            sink.AddLine(D2D_POINT_2F { x: r_x, y: b_y - rr });
            arc_to(r_x - rr, b_y, rr);
            sink.AddLine(D2D_POINT_2F { x: x + rr, y: b_y });
            arc_to(x, b_y - rr, rr);
            sink.AddLine(D2D_POINT_2F { x, y: y + rr });
            arc_to(x + rr, y, rr);
        } else {
            let p = (rr * (1.0 + eff_s)).min(max_side);
            let phi = std::f32::consts::FRAC_PI_4 * eff_s;
            let sin_p = phi.sin();
            let cos_p = phi.cos();
            let tan_half = (phi * 0.5).tan();
            let p1x = -rr * (1.0 - sin_p);
            let p1y = rr * (1.0 - cos_p);
            let l2 = rr * tan_half;
            let vx = p1x - l2 * cos_p;
            let l1 = ((p + vx).max(0.0) * 0.85).min((1.5 * l2 * l2) / (rr * sin_p).max(1e-4));
            let c1x = vx - l1;
            let p2x = -p1y;
            let p2y = -p1x;
            let vy = -vx;
            let c2y = -c1x;

            sink.BeginFigure(D2D_POINT_2F { x: x + p, y }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: r_x - p, y });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x: r_x + c1x, y },
                point2: D2D_POINT_2F { x: r_x + vx, y },
                point3: D2D_POINT_2F {
                    x: r_x + p1x,
                    y: y + p1y,
                },
            });
            arc_to(r_x + p2x, y + p2y, rr);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x: r_x, y: y + vy },
                point2: D2D_POINT_2F { x: r_x, y: y + c2y },
                point3: D2D_POINT_2F { x: r_x, y: y + p },
            });

            sink.AddLine(D2D_POINT_2F { x: r_x, y: b_y - p });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F {
                    x: r_x,
                    y: b_y - c2y,
                },
                point2: D2D_POINT_2F {
                    x: r_x,
                    y: b_y - vy,
                },
                point3: D2D_POINT_2F {
                    x: r_x + p2x,
                    y: b_y - p2y,
                },
            });
            arc_to(r_x + p1x, b_y - p1y, rr);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x: r_x + vx, y: b_y },
                point2: D2D_POINT_2F {
                    x: r_x + c1x,
                    y: b_y,
                },
                point3: D2D_POINT_2F { x: r_x - p, y: b_y },
            });

            sink.AddLine(D2D_POINT_2F { x: x + p, y: b_y });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x: x - c1x, y: b_y },
                point2: D2D_POINT_2F { x: x - vx, y: b_y },
                point3: D2D_POINT_2F {
                    x: x - p1x,
                    y: b_y - p1y,
                },
            });
            arc_to(x - p2x, b_y - p2y, rr);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x, y: b_y - vy },
                point2: D2D_POINT_2F { x, y: b_y - c2y },
                point3: D2D_POINT_2F { x, y: b_y - p },
            });

            sink.AddLine(D2D_POINT_2F { x, y: y + p });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x, y: y + c2y },
                point2: D2D_POINT_2F { x, y: y + vy },
                point3: D2D_POINT_2F {
                    x: x - p2x,
                    y: y + p2y,
                },
            });
            arc_to(x - p1x, y + p1y, rr);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { x: x - vx, y },
                point2: D2D_POINT_2F { x: x - c1x, y },
                point3: D2D_POINT_2F { x: x + p, y },
            });
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        let _ = sink.Close();
        Some(geo.into())
    }
}

pub fn fill_squircle_ctx(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: Rgba,
) {
    if color.a <= 0.001 {
        return;
    }
    let geo = ACTIVE_D2D_FACTORY
        .with(|cell| cell.borrow().as_ref().and_then(|f| create_squircle_geometry(f, x, y, w, h, r)));
    if let Some(geo) = geo {
        if let Some(b) = brush(dc, color) {
            unsafe { dc.FillGeometry(&geo, &b, None) };
            return;
        }
    }
    fill_round_rect(dc, x, y, w, h, r, color);
}

pub fn stroke_squircle_ctx(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke: f32,
    color: Rgba,
) {
    if stroke <= 0.0 || color.a <= 0.001 {
        return;
    }
    let geo = ACTIVE_D2D_FACTORY
        .with(|cell| cell.borrow().as_ref().and_then(|f| create_squircle_geometry(f, x, y, w, h, r)));
    if let Some(geo) = geo {
        if let Some(b) = brush(dc, color) {
            unsafe { dc.DrawGeometry(&geo, &b, stroke, None) };
            return;
        }
    }
    stroke_round_rect(dc, x, y, w, h, r, stroke, color);
}

pub fn fill_squircle_top_sheen_ctx(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    _h: f32,
    r: f32,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.002 {
        return;
    }
    let inset = (r * 0.72).min(w * 0.3);
    let sw = (w - inset * 2.0).max(0.0);
    if sw > 2.0 {
        fill_rect(dc, x + inset, y + 0.75, sw, 1.0, Rgba::new(255, 255, 255, a));
    }
}

pub fn fill_squircle(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: Rgba,
) {
    if let Some(geo) = create_squircle_geometry(&engine.d2d_factory, x, y, w, h, r) {
        if let Some(b) = brush(dc, color) {
            unsafe { dc.FillGeometry(&geo, &b, None) };
            return;
        }
    }
    fill_round_rect(dc, x, y, w, h, r, color);
}

pub fn stroke_squircle(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke: f32,
    color: Rgba,
) {
    if stroke <= 0.0 {
        return;
    }
    if let Some(geo) = create_squircle_geometry(&engine.d2d_factory, x, y, w, h, r) {
        if let Some(b) = brush(dc, color) {
            unsafe { dc.DrawGeometry(&geo, &b, stroke, None) };
            return;
        }
    }
    stroke_round_rect(dc, x, y, w, h, r, stroke, color);
}

pub fn draw_squircle_glow(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: Rgba,
    intensity: f32,
) {
    let inten = intensity.clamp(0.0, 1.5);
    if inten <= 0.01 || color.a <= 0.01 {
        return;
    }
    let Some(geo) = create_squircle_geometry(&engine.d2d_factory, x, y, w, h, r) else {
        return;
    };
    let steps = 6;
    for i in (0..steps).rev() {
        let t = i as f32 / (steps - 1) as f32;
        let stroke_w = 2.0 + t * 14.0;
        let alpha = color.a * inten * 0.24 * (-2.3 * t).exp();
        if alpha > 0.002 {
            if let Some(b) = brush(dc, color.with_alpha(alpha)) {
                unsafe { dc.DrawGeometry(&geo, &b, stroke_w, None) };
            }
        }
    }
}

/// Extracts a balanced dominant accent color from premultiplied or straight BGRA pixels
/// using 12 hue buckets weighted by saturation and luminance.
pub fn extract_dominant_accent_rgb(bgra: &[u8], width: u32, height: u32) -> Option<Rgba> {
    let total = width.checked_mul(height)? as usize;
    if total == 0 || bgra.len() < total * 4 {
        return None;
    }
    let mut bucket_weight = [0.0f32; 12];
    let mut bucket_rgb = [[0.0f32; 3]; 12];
    let stride_px = (total / 256).max(1);
    for idx in (0..total).step_by(stride_px) {
        let o = idx * 4;
        let a = bgra[o + 3] as f32 / 255.0;
        if a < 0.25 {
            continue;
        }
        let inv_a = if a < 0.99 { 1.0 / a } else { 1.0 };
        let b = (bgra[o] as f32 / 255.0 * inv_a).clamp(0.0, 1.0);
        let g = (bgra[o + 1] as f32 / 255.0 * inv_a).clamp(0.0, 1.0);
        let r = (bgra[o + 2] as f32 / 255.0 * inv_a).clamp(0.0, 1.0);
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        if max_c < 0.12 || min_c > 0.92 || delta < 0.12 {
            continue;
        }
        let sat = delta / max_c.max(1e-4);
        let mut hue = if (max_c - r).abs() < 1e-5 {
            ((g - b) / delta).rem_euclid(6.0)
        } else if (max_c - g).abs() < 1e-5 {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        hue = (hue / 6.0).rem_euclid(1.0);
        let bucket = ((hue * 12.0).floor() as usize).min(11);
        let weight = a * sat * (0.4 + 0.6 * max_c);
        bucket_weight[bucket] += weight;
        bucket_rgb[bucket][0] += r * weight;
        bucket_rgb[bucket][1] += g * weight;
        bucket_rgb[bucket][2] += b * weight;
    }
    let (best_idx, &best_w) = bucket_weight
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    if best_w <= 0.01 {
        return None;
    }
    let mut r = (bucket_rgb[best_idx][0] / best_w).clamp(0.0, 1.0);
    let mut g = (bucket_rgb[best_idx][1] / best_w).clamp(0.0, 1.0);
    let mut b = (bucket_rgb[best_idx][2] / best_w).clamp(0.0, 1.0);
    // Keep accent readable on dark & frosted surfaces
    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
    if luma < 0.36 {
        let boost = (0.36 / luma.max(0.08)).min(2.2);
        r = (r * boost).clamp(0.0, 1.0);
        g = (g * boost).clamp(0.0, 1.0);
        b = (b * boost).clamp(0.0, 1.0);
    }
    Some(Rgba { r, g, b, a: 1.0 })
}

pub fn fill_rect(dc: &ID2D1DeviceContext, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
    if let Some(b) = brush(dc, color) {
        let rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe { dc.FillRectangle(&rc, &b) };
    }
}

/// Two-stage physical elevation shadow (wide ambient bloom + mid elevation + tight contact occlusion).
pub fn draw_soft_shadow(dc: &ID2D1DeviceContext, x: f32, y: f32, w: f32, h: f32, r: f32, intensity: f32) {
    let alpha = intensity.clamp(0.0, 1.0);
    if alpha <= 0.01 {
        return;
    }
    fill_squircle_ctx(
        dc,
        x - 1.5,
        y + 5.0,
        w + 3.0,
        h + 1.5,
        r + 1.5,
        Rgba::new(15, 23, 42, 0.014 * alpha),
    );
    fill_squircle_ctx(
        dc,
        x - 1.0,
        y + 3.5,
        w + 2.0,
        h + 1.0,
        r + 1.0,
        Rgba::new(15, 23, 42, 0.026 * alpha),
    );
    fill_squircle_ctx(
        dc,
        x - 0.5,
        y + 2.0,
        w + 1.0,
        h + 0.5,
        r + 0.5,
        Rgba::new(15, 23, 42, 0.042 * alpha),
    );
    fill_squircle_ctx(
        dc,
        x,
        y + 1.0,
        w,
        h,
        r,
        Rgba::new(15, 23, 42, 0.064 * alpha),
    );
}


/// Draws a crisp anti-aliased polyline chart.
pub fn draw_polyline(dc: &ID2D1DeviceContext, pts: &[(f32, f32)], stroke_w: f32, color: Rgba) {
    if pts.len() < 2 {
        return;
    }
    if let Some(b) = brush(dc, color) {
        unsafe {
            for win in pts.windows(2) {
                dc.DrawLine(
                    D2D_POINT_2F { x: win[0].0, y: win[0].1 },
                    D2D_POINT_2F { x: win[1].0, y: win[1].1 },
                    &b,
                    stroke_w,
                    None,
                );
            }
        }
    }
}

/// Draws a filled sparkline area + crisp top polyline inside `[x, y, w, h]`.
#[allow(clippy::too_many_arguments)]
pub fn draw_sparkline_area(
    dc: &ID2D1DeviceContext,
    d2d_factory: &ID2D1Factory1,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    values: &[f32],
    fill_color: Rgba,
    line_color: Rgba,
    stroke_w: f32,
) {
    if w < 3.0 || h < 3.0 {
        return;
    }
    if values.len() < 2 {
        let by = y + h - 1.5;
        draw_polyline(dc, &[(x, by), (x + w, by)], stroke_w.max(1.0), line_color);
        return;
    }
    let usable_h = (h - 2.0).max(1.0);
    let bottom = y + h;
    let count = values.len();
    let step = w / (count - 1) as f32;
    let mut pts = Vec::with_capacity(count);
    for (i, &val) in values.iter().enumerate() {
        let px = x + i as f32 * step;
        let py = bottom - usable_h * val.clamp(0.0, 1.0);
        pts.push((px, py));
    }

    unsafe {
        if let Ok(path) = d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F { x: x, y: bottom },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                for &(px, py) in &pts {
                    sink.AddLine(D2D_POINT_2F { x: px, y: py });
                }
                sink.AddLine(D2D_POINT_2F {
                    x: pts.last().map(|p| p.0).unwrap_or(x + w),
                    y: bottom,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    if let Some(fb) = brush(dc, fill_color) {
                        dc.FillGeometry(&path, &fb, None);
                    }
                }
            }
        }
    }
    draw_polyline(dc, &pts, stroke_w, line_color);
}

fn cached_linear_gradient_brush(
    dc: &ID2D1DeviceContext,
    p0: D2D_POINT_2F,
    p1: D2D_POINT_2F,
    stops: &[(f32, Rgba)],
) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Brush> {
    if stops.is_empty() {
        return None;
    }
    let to_d2d_stop = |&(position, color): &(f32, Rgba)| D2D1_GRADIENT_STOP {
        position,
        color: color.to_d2d(),
    };
    if stops.len() > MAX_CACHED_GRAD_STOPS {
        let d2d_stops: Vec<_> = stops.iter().map(to_d2d_stop).collect();
        return create_linear_gradient_brush(dc, p0, p1, &d2d_stops)?.cast().ok();
    }
    let key = LinearGradKey::new(dc.as_raw() as usize, p0, p1, stops);
    if let Some(hit) = LINEAR_GRAD_CACHE.with(|cell| {
        let mut cache = cell.try_borrow_mut().ok()?;
        let idx = cache.iter().position(|entry| entry.as_ref().is_some_and(|(k, _)| *k == key))?;
        cache[..=idx].rotate_right(1);
        cache[0].as_ref()?.1.cast().ok()
    }) {
        return Some(hit);
    }
    let mut d2d_stops = [D2D1_GRADIENT_STOP::default(); MAX_CACHED_GRAD_STOPS];
    for (slot, stop) in d2d_stops.iter_mut().zip(stops) {
        *slot = to_d2d_stop(stop);
    }
    let lgb = create_linear_gradient_brush(dc, p0, p1, &d2d_stops[..stops.len()])?;
    let result = lgb.cast().ok()?;
    LINEAR_GRAD_CACHE.with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            let slot = cache.iter().position(Option::is_none).unwrap_or(cache.len() - 1);
            cache[..=slot].rotate_right(1);
            cache[0] = Some((key, lgb));
        }
    });
    Some(result)
}

fn create_linear_gradient_brush(
    dc: &ID2D1DeviceContext,
    p0: D2D_POINT_2F,
    p1: D2D_POINT_2F,
    stops: &[D2D1_GRADIENT_STOP],
) -> Option<ID2D1LinearGradientBrush> {
    unsafe {
        let col1 = dc
            .CreateGradientStopCollection(
                stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            )
            .ok()?;
        let col: ID2D1GradientStopCollection = col1.cast().ok()?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: p0,
            endPoint: p1,
        };
        dc.CreateLinearGradientBrush(&props, None, &col).ok()
    }
}

pub fn fill_vertical_gradient_round_rect(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    top_col: Rgba,
    mid_col: Rgba,
    bot_col: Rgba,
) {
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let stops = [(0.0f32, top_col), (0.45f32, mid_col), (1.0f32, bot_col)];
    if let Some(b) = cached_linear_gradient_brush(
        dc,
        D2D_POINT_2F { x: 0.0, y },
        D2D_POINT_2F { x: 0.0, y: y + h },
        &stops,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.FillRoundedRectangle(&rr, &b) };
        return;
    }
    fill_round_rect(dc, x, y, w, h, r, mid_col);
}

pub fn fill_horizontal_gradient_round_rect(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    left_col: Rgba,
    mid_col: Rgba,
    right_col: Rgba,
) {
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let stops = [(0.0f32, left_col), (0.45f32, mid_col), (1.0f32, right_col)];
    if let Some(b) = cached_linear_gradient_brush(
        dc,
        D2D_POINT_2F { x, y: 0.0 },
        D2D_POINT_2F { x: x + w, y: 0.0 },
        &stops,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.FillRoundedRectangle(&rr, &b) };
        return;
    }
    fill_round_rect(dc, x, y, w, h, r, mid_col);
}

pub fn stroke_linear_gradient_round_rect(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke_w: f32,
    stops: &[(f32, Rgba)],
    p0: D2D_POINT_2F,
    p1: D2D_POINT_2F,
) {
    if w <= 1.0 || h <= 1.0 || stops.is_empty() {
        return;
    }
    if let Some(b) = cached_linear_gradient_brush(dc, p0, p1, stops) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.DrawRoundedRectangle(&rr, &b, stroke_w, None) };
        return;
    }
    let fallback_col = stops[0].1;
    stroke_round_rect(dc, x, y, w, h, r, stroke_w, fallback_col);
}

fn draw_text_with_options(
    dc: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Rgba,
    opts: windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS,
) {
    if text.is_empty() || w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(b) = brush(dc, color) {
        let rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        with_utf16_stack(text, |wide| unsafe {
            dc.DrawText(
                wide,
                fmt,
                &rc,
                &b,
                opts,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        });
    }
}

pub fn draw_text(
    dc: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Rgba,
) {
    draw_text_with_options(
        dc,
        text,
        fmt,
        x,
        y,
        w,
        h,
        color,
        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    );
}

pub fn draw_text_clipped(
    dc: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Rgba,
) {
    draw_text_with_options(
        dc,
        text,
        fmt,
        x,
        y,
        w,
        h,
        color,
        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlVisualState {
    Rest,
    Hover,
    Pressed,
    Dragging,
    Disabled,
}

#[derive(Clone, Copy, Debug)]
pub struct HitRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl HitRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

