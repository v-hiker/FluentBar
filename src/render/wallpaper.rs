use super::*;

#[derive(Clone)]
pub struct MicaWallpaperCache {
    pub key: String,
    pub bmp: Option<ID2D1Bitmap>,
    pub fit: WallpaperFit,
    pub fallback: Rgba,
}

pub const LIVE_BAR_LUMA_COLS: usize = 32;

/// Recovers the underlying backdrop luminance behind a translucent glass tint overlay:
/// `measured ≈ backdrop * (1 - a) + tint * a` -> `backdrop = (measured - tint * a) / (1 - a)`.
#[inline]
pub fn invert_glass_strip_luma(measured_luma: f32, tint_luma: f32, tint_a: f32) -> f32 {
    let a = tint_a.clamp(0.0, 1.0);
    if a < 0.85 {
        ((measured_luma - tint_luma.clamp(0.0, 1.0) * a) / (1.0 - a).max(0.15)).clamp(0.0, 1.0)
    } else {
        measured_luma.clamp(0.0, 1.0)
    }
}

/// Applies a mild [0.2, 0.6, 0.2] 3-tap horizontal filter to dampen single-pixel edge jitter.
pub fn smooth_luma_strip_3tap(raw: &[f32]) -> Vec<f32> {
    if raw.len() <= 2 {
        return raw.to_vec();
    }
    let last = raw.len() - 1;
    (0..raw.len())
        .map(|i| {
            let l = raw[i.saturating_sub(1)];
            let c = raw[i];
            let r = raw[(i + 1).min(last)];
            (0.2 * l + 0.6 * c + 0.2 * r).clamp(0.0, 1.0)
        })
        .collect()
}

/// Samples mean luminance across normalized horizontal range `[u0, u1]` within a 1D strip.
pub fn sample_luma_strip_range(strip: &[f32], u0: f32, u1: f32) -> f32 {
    if strip.is_empty() {
        return 0.5;
    }
    let a = u0.clamp(0.0, 1.0);
    let b = u1.clamp(0.0, 1.0);
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let n = strip.len();
    let c0 = ((lo * n as f32).floor() as usize).min(n - 1);
    let c1 = ((hi * n as f32).ceil() as usize).saturating_sub(1).clamp(c0, n - 1);
    let mut sum = 0.0f32;
    for &v in &strip[c0..=c1] {
        sum += v;
    }
    (sum / (c1 - c0 + 1) as f32).clamp(0.0, 1.0)
}

pub(super) fn create_top_down_dib(mem_dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u8)> {
    let bmi = BITMAPINFO {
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
    let mut bits_ptr = std::ptr::null_mut();
    unsafe {
        let hdib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()?;
        if hdib.is_invalid() {
            return None;
        }
        if bits_ptr.is_null() {
            let _ = DeleteObject(hdib);
            return None;
        }
        Some((hdib, bits_ptr.cast()))
    }
}

struct LiveLumaScratch {
    mem_dc: HDC,
    hdib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits_ptr: *mut u8,
}

impl LiveLumaScratch {
    fn new() -> Option<Self> {
        unsafe {
            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.is_invalid() {
                return None;
            }
            let Some((hdib, bits_ptr)) = create_top_down_dib(mem_dc, LIVE_BAR_LUMA_COLS as i32, 1) else {
                let _ = DeleteDC(mem_dc);
                return None;
            };
            let old_bmp = SelectObject(mem_dc, hdib);
            if old_bmp.is_invalid() {
                let _ = DeleteObject(hdib);
                let _ = DeleteDC(mem_dc);
                return None;
            }
            let _ = SetStretchBltMode(mem_dc, HALFTONE);
            let _ = SetBrushOrgEx(mem_dc, 0, 0, None);
            Some(Self { mem_dc, hdib, old_bmp, bits_ptr })
        }
    }
}

impl Drop for LiveLumaScratch {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.mem_dc, self.old_bmp);
            let _ = DeleteObject(self.hdib);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

thread_local! {
    static LIVE_LUMA_SCRATCH: std::cell::RefCell<Option<LiveLumaScratch>> =
        const { std::cell::RefCell::new(None) };
}

/// Samples a thin live screen strip directly behind the translucent glass bar using `StretchBlt`
/// into a 32x1 DIB, recovering per-column backdrop luminance with tint compensation.
pub fn sample_live_bar_strip_luma(
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    tint_luma: f32,
    tint_a: f32,
) -> Option<Vec<f32>> {
    if w_px < 16 || h_px < 1 {
        return None;
    }
    LIVE_LUMA_SCRATCH.with(|cell| {
        let mut cached = cell.try_borrow_mut().ok()?;
        if cached.is_none() {
            *cached = Some(LiveLumaScratch::new()?);
        }
        let scratch = cached.as_ref()?;
        unsafe {
            let screen_dc = GetDC(HWND::default());
            if screen_dc.is_invalid() {
                return None;
            }
            let copied = StretchBlt(
                scratch.mem_dc, 0, 0, LIVE_BAR_LUMA_COLS as i32, 1,
                screen_dc, x_px, y_px, w_px, h_px, SRCCOPY,
            ).as_bool();
            let _ = ReleaseDC(HWND::default(), screen_dc);
            let _ = GdiFlush();
            if !copied {
                return None;
            }
            let px = std::slice::from_raw_parts(scratch.bits_ptr, LIVE_BAR_LUMA_COLS * 4);
            let mut raw = [0.0; LIVE_BAR_LUMA_COLS];
            for (luma, bgra) in raw.iter_mut().zip(px.chunks_exact(4)) {
                let b = bgra[0] as f32 / 255.0;
                let g = bgra[1] as f32 / 255.0;
                let r = bgra[2] as f32 / 255.0;
                let measured = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
                *luma = invert_glass_strip_luma(measured, tint_luma, tint_a);
            }
            Some(smooth_luma_strip_3tap(&raw))
        }
    })
}

const LIVE_RECT_LUMA_DIM: usize = 8;

struct LiveRectLumaScratch {
    mem_dc: HDC,
    hdib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits_ptr: *mut u8,
}

impl LiveRectLumaScratch {
    fn new() -> Option<Self> {
        unsafe {
            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.is_invalid() {
                return None;
            }
            let Some((hdib, bits_ptr)) =
                create_top_down_dib(mem_dc, LIVE_RECT_LUMA_DIM as i32, LIVE_RECT_LUMA_DIM as i32)
            else {
                let _ = DeleteDC(mem_dc);
                return None;
            };
            let old_bmp = SelectObject(mem_dc, hdib);
            if old_bmp.is_invalid() {
                let _ = DeleteObject(hdib);
                let _ = DeleteDC(mem_dc);
                return None;
            }
            let _ = SetStretchBltMode(mem_dc, HALFTONE);
            let _ = SetBrushOrgEx(mem_dc, 0, 0, None);
            Some(Self {
                mem_dc,
                hdib,
                old_bmp,
                bits_ptr,
            })
        }
    }
}

impl Drop for LiveRectLumaScratch {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.mem_dc, self.old_bmp);
            let _ = DeleteObject(self.hdib);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

thread_local! {
    static LIVE_RECT_LUMA_SCRATCH: std::cell::RefCell<Option<LiveRectLumaScratch>> =
        const { std::cell::RefCell::new(None) };
}

/// Samples the average Rec.709 luminance of the live desktop rectangle before a flyout shows.
pub(crate) fn sample_live_rect_luma_sync(x_px: i32, y_px: i32, w_px: i32, h_px: i32) -> Option<f32> {
    if w_px < 16 || h_px < 16 {
        return None;
    }
    LIVE_RECT_LUMA_SCRATCH.with(|cell| {
        let mut cached = cell.try_borrow_mut().ok()?;
        if cached.is_none() {
            *cached = Some(LiveRectLumaScratch::new()?);
        }
        let scratch = cached.as_ref()?;
        unsafe {
            let screen_dc = GetDC(HWND::default());
            if screen_dc.is_invalid() {
                return None;
            }
            let copied = StretchBlt(
                scratch.mem_dc,
                0,
                0,
                LIVE_RECT_LUMA_DIM as i32,
                LIVE_RECT_LUMA_DIM as i32,
                screen_dc,
                x_px,
                y_px,
                w_px,
                h_px,
                SRCCOPY,
            )
            .as_bool();
            let _ = ReleaseDC(HWND::default(), screen_dc);
            let _ = GdiFlush();
            if !copied {
                return None;
            }
            let samples = LIVE_RECT_LUMA_DIM * LIVE_RECT_LUMA_DIM;
            let px = std::slice::from_raw_parts(scratch.bits_ptr, samples * 4);
            let mut sum = 0.0f32;
            for bgra in px.chunks_exact(4) {
                let b = bgra[0] as f32 / 255.0;
                let g = bgra[1] as f32 / 255.0;
                let r = bgra[2] as f32 / 255.0;
                sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
            }
            Some((sum / samples as f32).clamp(0.0, 1.0))
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveBarLumaRequest {
    pub mon_handle: isize,
    pub x_px: i32,
    pub y_px: i32,
    pub w_px: i32,
    pub h_px: i32,
    pub tint_luma: f32,
    pub tint_a: f32,
}

#[derive(Clone, Debug)]
pub struct LiveBarLumaSample {
    pub mon_handle: isize,
    pub tint_luma: f32,
    pub tint_a: f32,
    pub strip: Vec<f32>,
}

const LIVE_RECT_LUMA_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(30);

struct InFlightGuard(&'static std::sync::atomic::AtomicBool);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

pub(crate) fn run_bounded_inflight_request<Req, Resp, F>(
    in_flight: &std::sync::atomic::AtomicBool,
    worker_tx: &std::sync::mpsc::Sender<(Req, std::sync::mpsc::SyncSender<Resp>)>,
    req: Req,
    timeout: std::time::Duration,
    on_send_fail: F,
) -> Option<Resp>
where
    F: FnOnce(),
{
    if in_flight.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return None;
    }
    let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
    if worker_tx.send((req, reply_tx)).is_err() {
        in_flight.store(false, std::sync::atomic::Ordering::Release);
        on_send_fail();
        return None;
    }
    reply_rx.recv_timeout(timeout).ok()
}

struct BarLumaJob {
    requests: Vec<LiveBarLumaRequest>,
    notify_hwnd_raw: isize,
    notify_msg: u32,
    reply_tx: std::sync::mpsc::SyncSender<Vec<LiveBarLumaSample>>,
}

/// Schedules an asynchronous off-thread strip luminance sample batch for all requested monitors.
/// Returns `None` immediately if a previous batch is still in flight or `requests` is empty.
pub fn request_live_bar_strip_luma_batch(
    requests: Vec<LiveBarLumaRequest>,
    notify_hwnd: HWND,
    notify_msg: u32,
) -> Option<std::sync::mpsc::Receiver<Vec<LiveBarLumaSample>>> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, OnceLock};
    use std::time::Instant;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

    if requests.is_empty() {
        return None;
    }
    static BAR_LUMA_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
    if BAR_LUMA_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        return None;
    }
    static WORKER_TX: OnceLock<Option<mpsc::Sender<BarLumaJob>>> = OnceLock::new();
    let worker_opt = WORKER_TX.get_or_init(|| {
        let (req_tx, req_rx) = mpsc::channel::<BarLumaJob>();
        std::thread::Builder::new()
            .name("batten-bar-luma".into())
            .spawn(move || {
                while let Ok(job) = req_rx.recv() {
                    let _guard = InFlightGuard(&BAR_LUMA_IN_FLIGHT);
                    let started = Instant::now();
                    let count = job.requests.len();
                    let mut samples = Vec::with_capacity(count);
                    for req in job.requests {
                        if let Some(strip) = sample_live_bar_strip_luma(
                            req.x_px,
                            req.y_px,
                            req.w_px,
                            req.h_px,
                            req.tint_luma,
                            req.tint_a,
                        ) {
                            samples.push(LiveBarLumaSample {
                                mon_handle: req.mon_handle,
                                tint_luma: req.tint_luma,
                                tint_a: req.tint_a,
                                strip,
                            });
                        }
                    }
                    let elapsed_ms = started.elapsed().as_millis() as u64;
                    if elapsed_ms >= crate::native::crash_diag::SLOW_OP_LOG_THRESHOLD_MS {
                        let detail = format!("bars={count}");
                        crate::native::crash_diag::log_slow_op_event(
                            "luma_bar_worker",
                            elapsed_ms,
                            &detail,
                        );
                    }
                    let _ = job.reply_tx.send(samples);
                    if job.notify_hwnd_raw != 0 && job.notify_msg != 0 {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(job.notify_hwnd_raw as *mut _),
                                job.notify_msg,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            })
            .ok()
            .map(|_| req_tx)
    });
    let Some(worker_tx) = worker_opt.as_ref() else {
        BAR_LUMA_IN_FLIGHT.store(false, Ordering::Release);
        return None;
    };
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let job = BarLumaJob {
        requests,
        notify_hwnd_raw: notify_hwnd.0 as isize,
        notify_msg,
        reply_tx,
    };
    if worker_tx.send(job).is_err() {
        BAR_LUMA_IN_FLIGHT.store(false, Ordering::Release);
        return None;
    }
    Some(reply_rx)
}

/// Samples the average Rec.709 luminance of the live desktop rectangle off the UI thread with a
/// short timeout so DWM/GDI contention cannot freeze flyout or overflow opening.
pub fn sample_live_rect_luma(x_px: i32, y_px: i32, w_px: i32, h_px: i32) -> Option<f32> {
    use std::sync::atomic::AtomicBool;
    use std::sync::{mpsc, OnceLock};
    use std::time::Instant;

    if w_px < 16 || h_px < 16 {
        return None;
    }
    type RectLumaJob = ((i32, i32, i32, i32), mpsc::SyncSender<Option<f32>>);
    static RECT_LUMA_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
    static WORKER_TX: OnceLock<Option<mpsc::Sender<RectLumaJob>>> = OnceLock::new();
    let worker_opt = WORKER_TX.get_or_init(|| {
        let (req_tx, req_rx) = mpsc::channel::<RectLumaJob>();
        std::thread::Builder::new()
            .name("batten-rect-luma".into())
            .spawn(move || {
                while let Ok(((rx, ry, rw, rh), reply_tx)) = req_rx.recv() {
                    let _guard = InFlightGuard(&RECT_LUMA_IN_FLIGHT);
                    let started = Instant::now();
                    let luma = sample_live_rect_luma_sync(rx, ry, rw, rh);
                    let elapsed_ms = started.elapsed().as_millis() as u64;
                    if elapsed_ms >= crate::native::crash_diag::SLOW_OP_LOG_THRESHOLD_MS {
                        let detail = format!("w={rw} h={rh}");
                        crate::native::crash_diag::log_slow_op_event(
                            "luma_rect_worker",
                            elapsed_ms,
                            &detail,
                        );
                    }
                    let _ = reply_tx.send(luma);
                }
            })
            .ok()
            .map(|_| req_tx)
    });
    let worker_tx = worker_opt.as_ref()?;
    run_bounded_inflight_request(
        &RECT_LUMA_IN_FLIGHT,
        worker_tx,
        (x_px, y_px, w_px, h_px),
        LIVE_RECT_LUMA_TIMEOUT,
        || {},
    )?
}

#[derive(Clone, Debug)]
pub struct WallpaperLumaGrid {
    pub width: usize,
    pub height: usize,
    pub lumas: Vec<f32>,
}

impl WallpaperLumaGrid {
    pub fn uniform(luma: f32) -> Self {
        Self {
            width: 1,
            height: 1,
            lumas: vec![luma.clamp(0.0, 1.0)],
        }
    }

    pub fn from_bgra_with_fit(
        pixels: &[u8],
        src_w: usize,
        src_h: usize,
        mon_w: usize,
        mon_h: usize,
        fit: WallpaperFit,
        fallback: Rgba,
    ) -> Self {
        let fb_luma = (0.2126 * fallback.r + 0.7152 * fallback.g + 0.0722 * fallback.b).clamp(0.0, 1.0);
        if src_w == 0 || src_h == 0 || pixels.len() < src_w * src_h * 4 {
            return Self::uniform(fb_luma);
        }
        const GRID_W: usize = 32;
        const GRID_H: usize = 18;
        let dw = mon_w.max(1) as f32;
        let dh = mon_h.max(1) as f32;
        let sw = src_w as f32;
        let sh = src_h as f32;
        let dst_aspect = dw / dh;
        let src_aspect = sw / sh;
        let mut lumas = Vec::with_capacity(GRID_W * GRID_H);

        for gy in 0..GRID_H {
            let ny = (gy as f32 + 0.5) / GRID_H as f32;
            for gx in 0..GRID_W {
                let nx = (gx as f32 + 0.5) / GRID_W as f32;
                let uv = match fit {
                    WallpaperFit::Stretch => Some((nx, ny)),
                    WallpaperFit::Fit => {
                        let sc = (dw / sw).min(dh / sh);
                        let rw = (sw * sc) / dw;
                        let rh = (sh * sc) / dh;
                        let lx = (1.0 - rw) * 0.5;
                        let ty = (1.0 - rh) * 0.5;
                        if nx >= lx && nx <= lx + rw && ny >= ty && ny <= ty + rh {
                            Some(((nx - lx) / rw.max(1e-4), (ny - ty) / rh.max(1e-4)))
                        } else {
                            None
                        }
                    }
                    WallpaperFit::Fill
                    | WallpaperFit::Span
                    | WallpaperFit::Center
                    | WallpaperFit::Tile => {
                        if src_aspect > dst_aspect {
                            let crop_u = (dst_aspect / src_aspect).clamp(0.01, 1.0);
                            let u0 = (1.0 - crop_u) * 0.5;
                            Some((u0 + nx * crop_u, ny))
                        } else {
                            let crop_v = (src_aspect / dst_aspect).clamp(0.01, 1.0);
                            let v0 = (1.0 - crop_v) * 0.5;
                            Some((nx, v0 + ny * crop_v))
                        }
                    }
                };
                let luma = if let Some((u, v)) = uv {
                    let sx = ((u.clamp(0.0, 1.0)) * (src_w - 1) as f32).round() as usize;
                    let sy = ((v.clamp(0.0, 1.0)) * (src_h - 1) as f32).round() as usize;
                    let idx = (sy * src_w + sx) * 4;
                    let b = pixels[idx] as f32;
                    let g = pixels[idx + 1] as f32;
                    let r = pixels[idx + 2] as f32;
                    ((0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0).clamp(0.0, 1.0)
                } else {
                    fb_luma
                };
                lumas.push(luma);
            }
        }
        Self {
            width: GRID_W,
            height: GRID_H,
            lumas,
        }
    }

    pub fn sample_norm_rect(&self, u0: f32, u1: f32, v0: f32, v1: f32) -> f32 {
        if self.width == 0 || self.height == 0 || self.lumas.is_empty() {
            return 0.5;
        }
        let ua = u0.min(u1).clamp(0.0, 1.0);
        let ub = u0.max(u1).clamp(0.0, 1.0);
        let va = v0.min(v1).clamp(0.0, 1.0);
        let vb = v0.max(v1).clamp(0.0, 1.0);
        let x0 = ((ua * self.width as f32).floor() as usize).min(self.width - 1);
        let x1 = (((ub * self.width as f32).ceil() as usize).saturating_sub(1))
            .max(x0)
            .min(self.width - 1);
        let y0 = ((va * self.height as f32).floor() as usize).min(self.height - 1);
        let y1 = (((vb * self.height as f32).ceil() as usize).saturating_sub(1))
            .max(y0)
            .min(self.height - 1);
        let mut sum = 0.0f32;
        let mut cnt = 0usize;
        for y in y0..=y1 {
            for x in x0..=x1 {
                sum += self.lumas[y * self.width + x];
                cnt += 1;
            }
        }
        if cnt > 0 { (sum / cnt as f32).clamp(0.0, 1.0) } else { 0.5 }
    }
}

pub fn blur_mica_bgra(pixels: &mut [u8], width: usize, height: usize, radius: usize, passes: usize) {
    blur_bgra_box(pixels, width, height, radius, passes, 0.80);
}

pub fn build_mica_wallpaper_cache(
    dc: &ID2D1DeviceContext,
    mon: &crate::native::MonitorDesc,
    gen: u64,
) -> MicaWallpaperCache {
    let (src, fit, fallback) = query_monitor_wallpaper_info(mon);
    let bmp = match &src {
        WallpaperSource::Image(p) => load_mica_blurred_d2d_bitmap(dc, p, 64, 36),
        _ => None,
    };
    let key = match src {
        WallpaperSource::Image(p) => format!("{gen}:{p}"),
        WallpaperSource::SolidColor => format!("{gen}:solid"),
        WallpaperSource::Unavailable => format!("{gen}:none"),
    };
    MicaWallpaperCache { key, bmp, fit, fallback }
}

pub(super) fn draw_mica_wallpaper_crop(
    dc: &ID2D1DeviceContext,
    cache: &MicaWallpaperCache,
    dst: D2D_RECT_F,
    r: f32,
    crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    _alt: bool,
) {
    fill_round_rect(
        dc,
        dst.left,
        dst.top,
        dst.right - dst.left,
        dst.bottom - dst.top,
        r,
        cache.fallback.with_alpha(1.0),
    );
    let Some(ref bmp) = cache.bmp else {
        return;
    };
    let sz = unsafe { bmp.GetSize() };
    let sw = sz.width.max(1.0);
    let sh = sz.height.max(1.0);
    let (rel_l, rel_t, rel_r, rel_b) = if let Some((bar_rc, mw, mh)) = crop_in_mon {
        let mw = mw.max(1.0);
        let mh = mh.max(1.0);
        (
            (bar_rc.left / mw).clamp(0.0, 1.0),
            (bar_rc.top / mh).clamp(0.0, 1.0),
            (bar_rc.right / mw).clamp(0.0, 1.0),
            (bar_rc.bottom / mh).clamp(0.0, 1.0),
        )
    } else {
        (0.0, 0.88, 1.0, 1.0)
    };
    let src = D2D_RECT_F {
        left: rel_l * sw,
        top: rel_t * sh,
        right: (rel_r * sw).max(rel_l * sw + 1.0),
        bottom: (rel_b * sh).max(rel_t * sh + 1.0),
    };
    let sx = (dst.right - dst.left) / (src.right - src.left).max(1e-3);
    let sy = (dst.bottom - dst.top) / (src.bottom - src.top).max(1e-3);
    let transform = Matrix3x2 {
        M11: sx,
        M12: 0.0,
        M21: 0.0,
        M22: sy,
        M31: dst.left - src.left * sx,
        M32: dst.top - src.top * sy,
    };
    if let Some(b) = cached_mica_bitmap_brush(dc, bmp) {
        let rr = D2D1_ROUNDED_RECT { rect: dst, radiusX: r.max(0.0), radiusY: r.max(0.0) };
        unsafe {
            b.SetTransform(&transform);
            dc.FillRoundedRectangle(&rr, &b);
        }
    }
}

fn cached_mica_bitmap_brush(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap) -> Option<ID2D1BitmapBrush1> {
    let key = (dc.as_raw() as usize, bmp.as_raw() as usize);
    if let Some(b) = MICA_BITMAP_BRUSH_CACHE.with(|cell| {
        let mut cache = cell.try_borrow_mut().ok()?;
        let index = cache.iter().position(|(k, _)| *k == key)?;
        let entry = cache.remove(index);
        let b = entry.1.clone();
        cache.push(entry);
        Some(b)
    }) {
        return Some(b);
    }
    let props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
        extendModeX: D2D1_EXTEND_MODE_CLAMP,
        extendModeY: D2D1_EXTEND_MODE_CLAMP,
        interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
    };
    let b = unsafe { dc.CreateBitmapBrush(bmp, Some(&props), None) }.ok()?;
    MICA_BITMAP_BRUSH_CACHE.with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            if cache.len() >= 8 {
                cache.remove(0);
            }
            cache.push((key, b.clone()));
        }
    });
    Some(b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperFit {
    Fill,
    Fit,
    Stretch,
    Tile,
    Center,
    Span,
}

#[derive(Clone)]
pub struct WallpaperSnapshot {
    pub bmp: Option<ID2D1Bitmap>,
    pub bmp_blur_light: Option<ID2D1Bitmap>,
    pub bmp_blur_heavy: Option<ID2D1Bitmap>,
    pub fallback_color: Rgba,
    pub fit: WallpaperFit,
    pub key: String,
}

/// Queries the active Windows 11 desktop wallpaper image path, fit mode, and fallback desktop color for a monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WallpaperSource {
    Image(String),
    SolidColor,
    Unavailable,
}

pub fn query_monitor_wallpaper_info(mon: &crate::native::MonitorDesc) -> (WallpaperSource, WallpaperFit, Rgba) {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{GetSysColor, COLOR_DESKTOP};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_LOCAL_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        DesktopWallpaper, IDesktopWallpaper, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN,
        DWPOS_STRETCH, DWPOS_TILE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_UPDATEINIFILE, SPI_GETDESKWALLPAPER,
    };

    let sys_rgb = unsafe { GetSysColor(COLOR_DESKTOP) };
    let mut fallback_col = Rgba::new((sys_rgb & 0xFF) as u8, ((sys_rgb >> 8) & 0xFF) as u8, ((sys_rgb >> 16) & 0xFF) as u8, 1.0);
    let mut found_path: Option<String> = None;
    let mut target_mon_outcome: Option<WallpaperSource> = None;
    let mut saw_configured_missing = false;
    let mut confirmed_solid = false;
    let mut fit = WallpaperFit::Fill;

    unsafe {
        let co_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Ok(dw) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_LOCAL_SERVER) {
            if let Ok(cr) = dw.GetBackgroundColor() {
                fallback_col = Rgba::new(
                    (cr.0 & 0xFF) as u8,
                    ((cr.0 >> 8) & 0xFF) as u8,
                    ((cr.0 >> 16) & 0xFF) as u8,
                    1.0,
                );
            }
            if let Ok(pos) = dw.GetPosition() {
                fit = match pos {
                    x if x == DWPOS_CENTER => WallpaperFit::Center,
                    x if x == DWPOS_TILE => WallpaperFit::Tile,
                    x if x == DWPOS_STRETCH => WallpaperFit::Stretch,
                    x if x == DWPOS_FIT => WallpaperFit::Fit,
                    x if x == DWPOS_SPAN => WallpaperFit::Span,
                    x if x == DWPOS_FILL => WallpaperFit::Fill,
                    _ => WallpaperFit::Fill,
                };
            }
            if let Ok(cnt) = dw.GetMonitorDevicePathCount() {
                let mut first_valid: Option<String> = None;
                for i in 0..cnt {
                    let Ok(mon_id) = dw.GetMonitorDevicePathAt(i) else { continue };
                    let rect_matches = dw
                        .GetMonitorRECT(PCWSTR(mon_id.0))
                        .map(|rc| {
                            rc.left == mon.bounds.left
                                && rc.top == mon.bounds.top
                                && rc.right == mon.bounds.right
                                && rc.bottom == mon.bounds.bottom
                        })
                        .unwrap_or(false);
                    if let Ok(wp) = dw.GetWallpaper(PCWSTR(mon_id.0)) {
                        let s = wp.to_string().unwrap_or_default().trim().to_string();
                        CoTaskMemFree(Some(wp.0 as *const _));
                        if rect_matches {
                            target_mon_outcome = Some(if s.is_empty() {
                                confirmed_solid = true;
                                WallpaperSource::SolidColor
                            } else if std::path::Path::new(&s).exists() {
                                WallpaperSource::Image(s)
                            } else {
                                saw_configured_missing = true;
                                WallpaperSource::Unavailable
                            });
                            CoTaskMemFree(Some(mon_id.0 as *const _));
                            break;
                        } else if s.is_empty() {
                            // Other monitor is solid; leave target monitor status undecided.
                        } else if std::path::Path::new(&s).exists() {
                            if first_valid.is_none() {
                                first_valid = Some(s);
                            }
                        } else if first_valid.is_none() {
                            saw_configured_missing = true;
                        }
                    }
                    CoTaskMemFree(Some(mon_id.0 as *const _));
                }
                if target_mon_outcome.is_none() && found_path.is_none() {
                    found_path = first_valid;
                }
            }
            if target_mon_outcome.is_none() && found_path.is_none() {
                if let Ok(wp) = dw.GetWallpaper(PCWSTR::null()) {
                    let s = wp.to_string().unwrap_or_default().trim().to_string();
                    CoTaskMemFree(Some(wp.0 as *const _));
                    if s.is_empty() {
                        confirmed_solid = true;
                    } else if std::path::Path::new(&s).exists() {
                        found_path = Some(s);
                    } else {
                        saw_configured_missing = true;
                    }
                }
            }
        }
        if co_ok {
            CoUninitialize();
        }
    }

    if target_mon_outcome.is_none() && found_path.is_none() {
        let mut buf = [0u16; 520];
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETDESKWALLPAPER,
                buf.len() as u32,
                Some(buf.as_mut_ptr() as *mut _),
                SPIF_UPDATEINIFILE,
            )
            .is_ok()
        };
        if ok {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..len]).trim().to_string();
            if s.is_empty() {
                confirmed_solid = true;
            } else if std::path::Path::new(&s).exists() {
                found_path = Some(s);
            } else {
                saw_configured_missing = true;
            }
        }
    }

    if target_mon_outcome.is_none() && found_path.is_none() && !confirmed_solid && !saw_configured_missing {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let p = std::path::PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Themes")
                .join("TranscodedWallpaper");
            if p.exists() {
                found_path = Some(p.to_string_lossy().into_owned());
            }
        }
    }

    let source = target_mon_outcome.unwrap_or_else(|| {
        if let Some(p) = found_path {
            WallpaperSource::Image(p)
        } else if saw_configured_missing || !confirmed_solid {
            WallpaperSource::Unavailable
        } else {
            WallpaperSource::SolidColor
        }
    });

    (source, fit, fallback_col)
}

/// Decodes and scales an image file via WIC into a Direct2D bitmap capped at `max_w x max_h`.
pub fn load_wallpaper_d2d_bitmap(
    dc: &ID2D1DeviceContext,
    path: &str,
    max_w: u32,
    max_h: u32,
) -> Option<ID2D1Bitmap> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };

    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    let wide = to_wide(path);
    unsafe {
        let wic = cached_wic_factory()?;
        let dec = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&mut sw, &mut sh).ok()?;
        if sw == 0 || sh == 0 {
            return None;
        }
        let scale = (max_w.max(64) as f32 / sw as f32)
            .min(max_h.max(64) as f32 / sh as f32)
            .min(1.0);
        let tw = ((sw as f32 * scale).round() as u32).max(1);
        let th = ((sh as f32 * scale).round() as u32).max(1);

        let conv = wic.CreateFormatConverter().ok()?;
        if tw != sw || th != sh {
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
            conv.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        } else {
            conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        }

        let stride = tw * 4;
        let mut pixels = vec![0u8; (stride * th) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut pixels).ok()?;
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
            dc,
            D2D_SIZE_U { width: tw, height: th },
            Some(pixels.as_ptr() as *const _),
            stride,
            &props,
        )
        .ok()
    }
}

pub fn decode_wallpaper_scaled_bgra(
    path: &str,
    max_w: u32,
    max_h: u32,
) -> Option<(Vec<u8>, u32, u32)> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };

    let (file_len, mtime_nanos) = wallpaper_file_sig(path)?;
    let cap_w = max_w.max(32);
    let cap_h = max_h.max(18);
    let cache_key = WallpaperScaledCacheKey {
        path: path.to_string(),
        file_len,
        mtime_nanos,
        max_w: cap_w,
        max_h: cap_h,
    };
    if let Some(hit) = WALLPAPER_SCALED_CACHE.with(|cell| {
        cell.try_borrow().ok().and_then(|vec| {
            vec.iter()
                .find(|(k, _, _, _)| *k == cache_key)
                .map(|(_, px, w, h)| (px.clone(), *w, *h))
        })
    }) {
        return Some(hit);
    }

    let wide = to_wide(path);
    unsafe {
        let wic = cached_wic_factory()?;
        let dec = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&mut sw, &mut sh).ok()?;
        if sw == 0 || sh == 0 {
            return None;
        }
        let scale = (cap_w as f32 / sw as f32)
            .min(cap_h as f32 / sh as f32)
            .min(1.0);
        let tw = ((sw as f32 * scale).round() as u32).max(1);
        let th = ((sh as f32 * scale).round() as u32).max(1);

        let conv = wic.CreateFormatConverter().ok()?;
        if tw != sw || th != sh {
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
            conv.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        } else {
            conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        }

        let stride = tw * 4;
        let mut pixels = vec![0u8; (stride * th) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut pixels).ok()?;
        WALLPAPER_SCALED_CACHE.with(|cell| {
            if let Ok(mut vec) = cell.try_borrow_mut() {
                if vec.len() >= 8 {
                    vec.remove(0);
                }
                vec.push((cache_key, pixels.clone(), tw, th));
            }
        });
        Some((pixels, tw, th))
    }
}

/// Decodes a wallpaper once to produce a luminance grid and a blurred premultiplied BGRA buffer.
pub fn decode_wallpaper_for_luma_and_mica(
    path: &str,
    mon_w: usize,
    mon_h: usize,
    fit: WallpaperFit,
    fallback: Rgba,
    max_w: u32,
    max_h: u32,
) -> Option<(WallpaperLumaGrid, Vec<u8>, u32, u32)> {
    let (mut pixels, tw, th) = decode_wallpaper_scaled_bgra(path, max_w.max(32), max_h.max(18))?;
    let grid = WallpaperLumaGrid::from_bgra_with_fit(
        &pixels, tw as usize, th as usize, mon_w, mon_h, fit, fallback,
    );
    blur_mica_bgra(&mut pixels, tw as usize, th as usize, 5, 3);
    Some((grid, pixels, tw, th))
}

/// Queries a monitor's wallpaper once and prepares its luminance and Mica resources together.
pub fn build_monitor_wallpaper_luma_and_mica(
    dc: &ID2D1DeviceContext,
    mon: &crate::native::MonitorDesc,
    gen: u64,
) -> (Option<WallpaperLumaGrid>, MicaWallpaperCache) {
    let (source, fit, fallback) = query_monitor_wallpaper_info(mon);
    let (key, grid, bmp) = match source {
        WallpaperSource::Image(path) => {
            let decoded = decode_wallpaper_for_luma_and_mica(
                &path, mon.width_px().max(1) as usize, mon.height_px().max(1) as usize,
                fit, fallback, 64, 36,
            );
            let (grid, bmp) = if let Some((grid, pixels, w, h)) = decoded {
                (Some(grid), bgra_to_d2d_bitmap(dc, w, h, &pixels, None))
            } else {
                (None, None)
            };
            (format!("{gen}:{path}"), grid, bmp)
        }
        WallpaperSource::SolidColor => {
            let grid = WallpaperLumaGrid::uniform(0.2126 * fallback.r + 0.7152 * fallback.g + 0.0722 * fallback.b);
            (format!("{gen}:solid"), Some(grid), None)
        }
        WallpaperSource::Unavailable => (format!("{gen}:none"), None, None),
    };
    (grid, MicaWallpaperCache { key, bmp, fit, fallback })
}

pub fn sample_monitor_wallpaper_luma_grid(
    mon: &crate::native::MonitorDesc,
) -> Option<WallpaperLumaGrid> {
    let (src, fit, fallback) = query_monitor_wallpaper_info(mon);
    match src {
        WallpaperSource::Image(p) => {
            let (pixels, tw, th) = decode_wallpaper_scaled_bgra(&p, 64, 36)?;
            Some(WallpaperLumaGrid::from_bgra_with_fit(
                &pixels,
                tw as usize,
                th as usize,
                mon.width_px().max(1) as usize,
                mon.height_px().max(1) as usize,
                fit,
                fallback,
            ))
        }
        WallpaperSource::SolidColor => Some(WallpaperLumaGrid::uniform(
            0.2126 * fallback.r + 0.7152 * fallback.g + 0.0722 * fallback.b,
        )),
        WallpaperSource::Unavailable => None,
    }
}

/// Decodes and softens a wallpaper image into a blurred ambient Mica bitmap.
pub fn load_mica_blurred_d2d_bitmap(
    dc: &ID2D1DeviceContext,
    path: &str,
    max_w: u32,
    max_h: u32,
) -> Option<ID2D1Bitmap> {
    let (mut pixels, tw, th) = decode_wallpaper_scaled_bgra(path, max_w.max(32), max_h.max(18))?;
    blur_mica_bgra(&mut pixels, tw as usize, th as usize, 5, 3);
    let stride = tw * 4;
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
            dc,
            D2D_SIZE_U { width: tw, height: th },
            Some(pixels.as_ptr() as *const _),
            stride,
            &props,
        )
        .ok()
    }
}

/// Decodes a wallpaper image once into sharp + light-blur (Liquid Glass) + heavy-blur (Frosted/Mica) bitmaps.
pub fn load_wallpaper_preview_triple(
    dc: &ID2D1DeviceContext,
    path: &str,
    max_w: u32,
    max_h: u32,
) -> Option<(ID2D1Bitmap, ID2D1Bitmap, ID2D1Bitmap)> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, WICBitmapDitherTypeNone,
        WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };

    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    let wide = to_wide(path);
    unsafe {
        let wic = cached_wic_factory()?;
        let dec = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&mut sw, &mut sh).ok()?;
        if sw == 0 || sh == 0 {
            return None;
        }
        let make_scaled = |cap_w: u32, cap_h: u32| -> Option<(u32, u32, Vec<u8>)> {
            let scale = (cap_w.max(32) as f32 / sw as f32)
                .min(cap_h.max(18) as f32 / sh as f32)
                .min(1.0);
            let tw = ((sw as f32 * scale).round() as u32).max(16);
            let th = ((sh as f32 * scale).round() as u32).max(9);
            let conv = wic.CreateFormatConverter().ok()?;
            if tw != sw || th != sh {
                let scaler = wic.CreateBitmapScaler().ok()?;
                scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
                conv.Initialize(
                    &scaler,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            } else {
                let src_base: IWICBitmapSource = frame.cast().ok()?;
                conv.Initialize(
                    &src_base,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            }
            let stride = tw * 4;
            let mut px = vec![0u8; (stride * th) as usize];
            conv.CopyPixels(std::ptr::null(), stride, &mut px).ok()?;
            Some((tw, th, px))
        };

        let (tw0, th0, px_sharp) = make_scaled(max_w.max(64), max_h.max(64))?;
        let (tw1, th1, mut px_light) = make_scaled(320, 180)?;
        blur_bgra_box(&mut px_light, tw1 as usize, th1 as usize, 3, 2, 1.08);
        let (tw2, th2, mut px_heavy) = make_scaled(160, 90)?;
        blur_bgra_box(&mut px_heavy, tw2 as usize, th2 as usize, 6, 3, 0.94);

        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let to_bmp = |w: u32, h: u32, data: &[u8]| -> Option<ID2D1Bitmap> {
            windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
                dc,
                D2D_SIZE_U { width: w, height: h },
                Some(data.as_ptr() as *const _),
                w * 4,
                &props,
            )
            .ok()
        };
        let b_sharp = to_bmp(tw0, th0, &px_sharp)?;
        let b_light = to_bmp(tw1, th1, &px_light)?;
        let b_heavy = to_bmp(tw2, th2, &px_heavy)?;
        Some((b_sharp, b_light, b_heavy))
    }
}

/// Draws a region of a wallpaper bitmap clipped cleanly to a rounded bar rectangle.
pub fn draw_wallpaper_crop_rounded(
    dc: &ID2D1DeviceContext,
    bmp: &ID2D1Bitmap,
    fit: WallpaperFit,
    dst: D2D_RECT_F,
    r: f32,
    crop_in_stage: (D2D_RECT_F, f32, f32),
    opacity: f32,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.005 || dst.right <= dst.left || dst.bottom <= dst.top {
        return;
    }
    let (crop_rc, stage_w, stage_h) = crop_in_stage;
    let st_w = stage_w.max(1.0);
    let st_h = stage_h.max(1.0);
    let sz = unsafe { bmp.GetSize() };
    let sw = sz.width.max(1.0);
    let sh = sz.height.max(1.0);

    let full_src = match fit {
        WallpaperFit::Stretch | WallpaperFit::Fit => D2D_RECT_F { left: 0.0, top: 0.0, right: sw, bottom: sh },
        WallpaperFit::Fill | WallpaperFit::Span | WallpaperFit::Center | WallpaperFit::Tile => {
            let dst_aspect = st_w / st_h;
            let src_aspect = sw / sh;
            if src_aspect > dst_aspect {
                let cw = sh * dst_aspect;
                let lx = (sw - cw) * 0.5;
                D2D_RECT_F { left: lx, top: 0.0, right: lx + cw, bottom: sh }
            } else {
                let ch = sw / dst_aspect;
                let ty = (sh - ch) * 0.5;
                D2D_RECT_F { left: 0.0, top: ty, right: sw, bottom: ty + ch }
            }
        }
    };
    let fx_w = (full_src.right - full_src.left).max(1.0);
    let fx_h = (full_src.bottom - full_src.top).max(1.0);
    let u0 = (crop_rc.left / st_w).clamp(0.0, 1.0);
    let v0 = (crop_rc.top / st_h).clamp(0.0, 1.0);
    let u1 = (crop_rc.right / st_w).clamp(u0, 1.0);
    let v1 = (crop_rc.bottom / st_h).clamp(v0, 1.0);
    let src = D2D_RECT_F {
        left: full_src.left + u0 * fx_w,
        top: full_src.top + v0 * fx_h,
        right: (full_src.left + u1 * fx_w).max(full_src.left + u0 * fx_w + 1.0),
        bottom: (full_src.top + v1 * fx_h).max(full_src.top + v0 * fx_h + 1.0),
    };

    let mut layer_pushed = false;
    unsafe {
        if r > 0.5 {
            if let Ok(factory) = dc.GetFactory() {
                if let Ok(geo) = factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                    rect: dst,
                    radiusX: r,
                    radiusY: r,
                }) {
                    let mut params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: dst,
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
            Some(&dst),
            op,
            D2D1_INTERPOLATION_MODE_LINEAR,
            Some(&src),
            None,
        );
        if layer_pushed {
            dc.PopLayer();
        }
    }
}

/// Draws a decoded wallpaper bitmap cleanly into `dst` according to its desktop fit mode.
pub fn draw_wallpaper_cover(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap, dst: D2D_RECT_F, fit: WallpaperFit) {
    let dw = (dst.right - dst.left).max(1.0);
    let dh = (dst.bottom - dst.top).max(1.0);
    let sz = unsafe { bmp.GetSize() };
    let sw = sz.width.max(1.0);
    let sh = sz.height.max(1.0);

    let (eff_dst, src) = match fit {
        WallpaperFit::Stretch => (dst, D2D_RECT_F { left: 0.0, top: 0.0, right: sw, bottom: sh }),
        WallpaperFit::Fit => {
            let sc = (dw / sw).min(dh / sh);
            let rw = sw * sc;
            let rh = sh * sc;
            let lx = dst.left + (dw - rw) * 0.5;
            let ty = dst.top + (dh - rh) * 0.5;
            (
                D2D_RECT_F { left: lx, top: ty, right: lx + rw, bottom: ty + rh },
                D2D_RECT_F { left: 0.0, top: 0.0, right: sw, bottom: sh },
            )
        }
        WallpaperFit::Fill | WallpaperFit::Span | WallpaperFit::Center | WallpaperFit::Tile => {
            let dst_aspect = dw / dh;
            let src_aspect = sw / sh;
            let src_rc = if src_aspect > dst_aspect {
                let crop_w = sh * dst_aspect;
                let lx = (sw - crop_w) * 0.5;
                D2D_RECT_F { left: lx, top: 0.0, right: lx + crop_w, bottom: sh }
            } else {
                let crop_h = sw / dst_aspect;
                let ty = (sh - crop_h) * 0.5;
                D2D_RECT_F { left: 0.0, top: ty, right: sw, bottom: ty + crop_h }
            };
            (dst, src_rc)
        }
    };
    unsafe {
        dc.DrawBitmap(
            bmp,
            Some(&eff_dst),
            1.0,
            D2D1_INTERPOLATION_MODE_LINEAR,
            Some(&src),
            None,
        );
    }
}
