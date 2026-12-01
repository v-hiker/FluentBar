use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_PIXEL_FORMAT, D2D_MATRIX_4X4_F, D2D_MATRIX_4X4_F_0, D2D_MATRIX_4X4_F_0_0, D2D_POINT_2F,
    D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1Factory1, ID2D1Geometry, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_PROPERTIES, D2D1_INTERPOLATION_MODE_ANISOTROPIC,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    GetWindowDC, MonitorFromWindow, ReleaseDC, SelectObject, ValidateRect, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowPlacement, GetWindowRect, IsIconic,
    IsWindow, KillTimer, RegisterClassW, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    CREATESTRUCTW, GWLP_USERDATA, HTTRANSPARENT, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SW_HIDE, WINDOWPLACEMENT, WM_ERASEBKGND, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT,
    WM_TIMER, WNDCLASSW, WPF_RESTORETOMAXIMIZED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::config::WindowAnimStyle;
use crate::native::{
    enter_wndproc_lock, force_activate_window, minimize_task_window, to_wide, try_enter_wndproc_lock,
};
use crate::render::motion::ease_out_cubic;
use crate::render::{DCompSurface, RenderEngine, Rgba};

const ANIM_TIMER_ID: usize = 7101;
const CLEANUP_DWM_TIMER_ID: usize = 7102;
const WARP_STRIPS: usize = 112;
const WARP_SILHOUETTE_SAMPLES: usize = WARP_STRIPS;
const SNAPSHOT_CACHE_CAP: usize = 6;

type PfnPrintWindow = unsafe extern "system" fn(HWND, windows::Win32::Graphics::Gdi::HDC, u32) -> BOOL;

fn get_print_window_fn() -> Option<PfnPrintWindow> {
    static FN: OnceLock<Option<usize>> = OnceLock::new();
    let ptr = (*FN.get_or_init(|| unsafe {
        let dll = to_wide("user32.dll");
        let hmod = GetModuleHandleW(PCWSTR(dll.as_ptr()))
            .ok()
            .or_else(|| LoadLibraryW(PCWSTR(dll.as_ptr())).ok())?;
        GetProcAddress(hmod, PCSTR(b"PrintWindow\0".as_ptr())).map(|f| f as usize)
    }))?;
    Some(unsafe { std::mem::transmute(ptr) })
}

#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

#[derive(Debug, Clone, Copy)]
pub struct StripRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Computes the aspect-ratio-preserving macOS Scale Effect rectangle.
/// `collapse` is `0.0` at full window bounds and `1.0` inside the target taskbar icon center.
pub fn compute_dock_scale_rect(
    collapse: f32,
    win: (f32, f32, f32, f32),
    icon: (f32, f32, f32, f32),
) -> StripRect {
    let p = collapse.clamp(0.0, 1.0);
    let t = ease_in_out_cubic(p);
    let (wl, wt, wr, wb) = win;
    let (il, it, ir, ib) = icon;
    let win_w = (wr - wl).max(1.0);
    let win_h = (wb - wt).max(1.0);
    let icon_w = (ir - il).max(16.0);
    let icon_h = (ib - it).max(16.0);
    let end_scale = (icon_w / win_w).min(icon_h / win_h).clamp(0.025, 0.25);
    let scale = 1.0 + (end_scale - 1.0) * t;
    let cur_w = (win_w * scale).max(2.0);
    let cur_h = (win_h * scale).max(2.0);
    let cx = ((wl + wr) * 0.5) + (((il + ir) * 0.5) - ((wl + wr) * 0.5)) * t;
    let cy = ((wt + wb) * 0.5) + (((it + ib) * 0.5) - ((wt + wb) * 0.5)) * t;
    StripRect {
        left: cx - cur_w * 0.5,
        top: cy - cur_h * 0.5,
        right: cx + cur_w * 0.5,
        bottom: cy + cur_h * 0.5,
    }
}

/// Evaluates continuous `(left, right, y)` edge coordinates along normalized scanline `u in [0, 1]`.
pub fn eval_warp_edges(
    style: WindowAnimStyle,
    collapse: f32,
    u: f32,
    win: (f32, f32, f32, f32),
    icon: (f32, f32, f32, f32),
    dock_bottom: bool,
) -> (f32, f32, f32) {
    let p = collapse.clamp(0.0, 1.0);
    let u = u.clamp(0.0, 1.0);
    let (wl, wt, wr, wb) = win;
    let (il, it, ir, ib) = icon;
    let wh = (wb - wt).max(1.0);
    let ih = (ib - it).max(1.0);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let closeness = if dock_bottom { u } else { 1.0 - u };

    match style {
        WindowAnimStyle::MacGenie => {
            let p_pinch = smoothstep(0.0, 0.52, p);
            let p_slide = ease_in_out_cubic(((p - 0.18) / 0.82).clamp(0.0, 1.0));
            let curve = smoothstep(0.0, 1.0, closeness);
            let funnel_k = curve * p_pinch + (1.0 - curve) * smoothstep(0.32, 1.0, p_slide);
            let left = lerp(wl, il, funnel_k);
            let right = lerp(wr, ir, funnel_k);
            let y = lerp(wt + u * wh, it + u * ih, p_slide);
            (left, right, y)
        }
        WindowAnimStyle::MacSuck => {
            let p_e = ease_in_out_cubic(p);
            let tail_converge = smoothstep(0.38, 1.0, p_e);
            let taper = (lerp(0.30 + 0.70 * closeness * closeness, 1.0, tail_converge) * p_e).clamp(0.0, 1.0);
            let left = lerp(wl, il, taper);
            let right = lerp(wr, ir, taper);
            let y_t = (lerp(0.45 + 0.55 * closeness, 1.0, tail_converge) * p_e).clamp(0.0, 1.0);
            let y = lerp(wt + u * wh, it + u * ih, y_t);
            (left, right, y)
        }
        _ => {
            let t = ease_out_cubic(p);
            (
                lerp(wl, il, t),
                lerp(wr, ir, t),
                lerp(wt + u * wh, it + u * ih, t),
            )
        }
    }
}

/// Computes horizontal & vertical warped strip coordinates for macOS Genie / Suck effects.
/// `collapse` is `0.0` at full window rect and `1.0` inside the taskbar icon rect.
#[cfg(test)]
pub fn compute_warp_strip(
    style: WindowAnimStyle,
    collapse: f32,
    u0: f32,
    u1: f32,
    win: (f32, f32, f32, f32),   // (left, top, right, bottom)
    icon: (f32, f32, f32, f32),  // (left, top, right, bottom)
    dock_bottom: bool,
) -> StripRect {
    let (l0, r0, y0) = eval_warp_edges(style, collapse, u0, win, icon, dock_bottom);
    let (l1, r1, y1) = eval_warp_edges(style, collapse, u1, win, icon, dock_bottom);
    let left = (l0 + l1) * 0.5;
    let right = ((r0 + r1) * 0.5).max(left + 0.5);
    let top = y0.min(y1);
    let bottom = y0.max(y1).max(top + 0.5);
    StripRect { left, top, right, bottom }
}

/// Computes `(full_w, full_h, crop_x, crop_y, crop_w, crop_h)` to crop the visible
/// `DWMWA_EXTENDED_FRAME_BOUNDS` sub-rectangle out of a `GetWindowRect` DIB buffer.
pub fn compute_capture_crop(full_rc: RECT, ext_rc: RECT) -> (u32, u32, u32, u32, u32, u32) {
    let full_w = (full_rc.right - full_rc.left).max(1) as u32;
    let full_h = (full_rc.bottom - full_rc.top).max(1) as u32;
    let ix0 = ext_rc.left.max(full_rc.left);
    let iy0 = ext_rc.top.max(full_rc.top);
    let ix1 = ext_rc.right.min(full_rc.right);
    let iy1 = ext_rc.bottom.min(full_rc.bottom);
    if ix1 > ix0 && iy1 > iy0 {
        let crop_x = (ix0 - full_rc.left) as u32;
        let crop_y = (iy0 - full_rc.top) as u32;
        let crop_w = (ix1 - ix0) as u32;
        let crop_h = (iy1 - iy0) as u32;
        (full_w, full_h, crop_x, crop_y, crop_w, crop_h)
    } else {
        (full_w, full_h, 0, 0, full_w, full_h)
    }
}

/// Builds a row-vector 2D projective homography `D2D_MATRIX_4X4_F` mapping
/// source rectangle `[0, sw] x [0, sh]` onto the horizontal trapezoid
/// `(l0, y0)-(r0, y0)-(r1, y1)-(l1, y1)`.
#[allow(clippy::too_many_arguments)]
pub fn compute_trapezoid_matrix(
    sw: f32,
    sh: f32,
    l0: f32,
    r0: f32,
    y0: f32,
    l1: f32,
    r1: f32,
    y1: f32,
) -> D2D_MATRIX_4X4_F {
    let sw = sw.max(1e-3);
    let sh = sh.max(1e-3);
    let w0 = (r0 - l0).max(0.5);
    let w1 = (r1 - l1).max(0.5);
    let q = (w0 / w1).clamp(0.05, 20.0);
    D2D_MATRIX_4X4_F {
        Anonymous: D2D_MATRIX_4X4_F_0 {
            Anonymous: D2D_MATRIX_4X4_F_0_0 {
                _11: w0 / sw,
                _12: 0.0,
                _13: 0.0,
                _14: 0.0,
                _21: (l1 * q - l0) / sh,
                _22: (y1 * q - y0) / sh,
                _23: 0.0,
                _24: (q - 1.0) / sh,
                _31: 0.0,
                _32: 0.0,
                _33: 1.0,
                _34: 0.0,
                _41: l0,
                _42: y0,
                _43: 0.0,
                _44: 1.0,
            },
        },
    }
}

/// Computes `(l0, r0, y0, l1, r1, y1)` for warp strip `i` of `total_strips`, optionally expanding
/// outward by slope-aware overdraw margin when clipped by an antialiased silhouette mask.
#[allow(clippy::too_many_arguments)]
pub fn compute_warp_strip_trapezoid_bounds(
    style: WindowAnimStyle,
    collapse: f32,
    i: usize,
    total_strips: usize,
    win: (f32, f32, f32, f32),
    icon: (f32, f32, f32, f32),
    dock_bottom: bool,
    overdraw: bool,
) -> (f32, f32, f32, f32, f32, f32) {
    let total = total_strips.max(1);
    let u0 = i as f32 / total as f32;
    let u1 = (i + 1) as f32 / total as f32;
    let (l0, r0, y0) = eval_warp_edges(style, collapse, u0, win, icon, dock_bottom);
    let (l1, r1, y1) = eval_warp_edges(style, collapse, u1, win, icon, dock_bottom);
    if !overdraw {
        return (l0, r0, y0, l1, r1, y1);
    }
    let h_strip = (y1 - y0).abs().max(0.5);
    let max_dx = (l1 - l0).abs().max((r1 - r0).abs());
    let pad_x = (2.5 + (max_dx / h_strip) * 1.25).clamp(2.5, 16.0);
    let dir = if y1 >= y0 { 1.0 } else { -1.0 };
    let pad_top = if i == 0 { 1.5 } else { 0.4 };
    let pad_bot = if i + 1 == total { 1.5 } else { 0.4 };
    (
        l0 - pad_x,
        r0 + pad_x,
        y0 - dir * pad_top,
        l1 - pad_x,
        r1 + pad_x,
        y1 + dir * pad_bot,
    )
}

enum ActiveAnim {
    Thumb {
        target_hwnd: isize,
        thumb: isize,
        minimize: bool,
        from_rc: RECT,
        to_rc: RECT,
        started: Instant,
        duration_ms: f32,
    },
    Warp {
        target_hwnd: isize,
        bmp: ID2D1Bitmap,
        minimize: bool,
        pending_restore_commit: bool,
        style: WindowAnimStyle,
        win_local: RECT,
        icon_local: RECT,
        overlay_w: f32,
        overlay_h: f32,
        dock_bottom: bool,
        started: Instant,
        duration_ms: f32,
    },
}

struct SnapshotCacheEntry {
    hwnd: isize,
    bmp: ID2D1Bitmap,
    win_rc: RECT,
    device_gen: u64,
    last_used: Instant,
}

struct PendingDwmRestore {
    hwnd: isize,
    expect_minimized: bool,
    started: Instant,
}

pub struct WindowAnimator {
    engine: Arc<RenderEngine>,
    overlay: HWND,
    warp_surface: Option<DCompSurface>,
    active: Option<ActiveAnim>,
    snapshot_cache: Vec<SnapshotCacheEntry>,
    pending_dwm_restores: HashMap<isize, PendingDwmRestore>,
}

static ANIM_PTR: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

impl WindowAnimator {
    pub fn new(engine: Arc<RenderEngine>) -> Option<Self> {
        unsafe {
            let cls = to_wide("FluentBarWinAnim");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(anim_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let overlay = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_NOREDIRECTIONBITMAP,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;
            let _ = ShowWindow(overlay, SW_HIDE);
            let warp_surface = DCompSurface::new_popup(&engine, overlay, 1, 1).ok();
            Some(Self {
                engine,
                overlay,
                warp_surface,
                active: None,
                snapshot_cache: Vec::with_capacity(SNAPSHOT_CACHE_CAP),
                pending_dwm_restores: HashMap::new(),
            })
        }
    }

    pub fn bind_ptr(&mut self) {
        ANIM_PTR.store(self as *mut Self as isize, std::sync::atomic::Ordering::SeqCst);
    }

    #[inline]
    pub fn is_animating(&self) -> bool {
        self.active.is_some()
    }

    pub fn step_frame(&mut self) -> bool {
        if self.active.is_some() {
            self.step();
        }
        self.active.is_some()
    }

    fn store_snapshot(&mut self, hwnd_raw: isize, bmp: ID2D1Bitmap, win_rc: RECT, device_gen: u64) {
        self.snapshot_cache.retain(|e| e.hwnd != hwnd_raw);
        if self.snapshot_cache.len() >= SNAPSHOT_CACHE_CAP {
            if let Some((oldest_i, _)) = self
                .snapshot_cache
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.last_used)
            {
                self.snapshot_cache.swap_remove(oldest_i);
            }
        }
        self.snapshot_cache.push(SnapshotCacheEntry {
            hwnd: hwnd_raw,
            bmp,
            win_rc,
            device_gen,
            last_used: Instant::now(),
        });
    }

    fn take_cached_snapshot(&mut self, hwnd_raw: isize, device_gen: u64) -> Option<(ID2D1Bitmap, RECT)> {
        let idx = self
            .snapshot_cache
            .iter()
            .position(|e| e.hwnd == hwnd_raw && e.device_gen == device_gen)?;
        self.snapshot_cache[idx].last_used = Instant::now();
        Some((self.snapshot_cache[idx].bmp.clone(), self.snapshot_cache[idx].win_rc))
    }

    fn capture_window_bitmap(
        &self,
        hwnd: HWND,
        win_rc: RECT,
        allow_screen_fallback: bool,
    ) -> Option<ID2D1Bitmap> {
        let surf = self.warp_surface.as_ref()?;
        let mut full_rc = RECT::default();
        let got_full = unsafe { GetWindowRect(hwnd, &mut full_rc).is_ok() }
            && full_rc.right > full_rc.left
            && full_rc.bottom > full_rc.top;
        if !got_full {
            full_rc = win_rc;
        }
        let (full_w, full_h, crop_x, crop_y, crop_w, crop_h) =
            compute_capture_crop(full_rc, win_rc);
        if full_w < 8 || full_h < 8 || crop_w < 8 || crop_h < 8 {
            return None;
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        unsafe {
            let mut bmp_opt: Option<ID2D1Bitmap> = None;
            let mem_dc = CreateCompatibleDC(HDC::default());
            if !mem_dc.is_invalid() {
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: full_w as i32,
                        biHeight: -(full_h as i32), // top-down
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                if let Ok(hbmp) =
                    CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
                {
                    let old = SelectObject(mem_dc, hbmp);
                    let mut captured = false;
                    if let Some(print_win) = get_print_window_fn() {
                        // PW_RENDERFULLCONTENT (2) captures GPU/DWM/Chromium windows crisply.
                        if print_win(hwnd, mem_dc, 2).as_bool()
                            || print_win(hwnd, mem_dc, 0).as_bool()
                        {
                            captured = true;
                        }
                    }
                    if !captured {
                        let wdc = GetWindowDC(hwnd);
                        if !wdc.is_invalid() {
                            captured = BitBlt(
                                mem_dc,
                                0,
                                0,
                                full_w as i32,
                                full_h as i32,
                                wdc,
                                0,
                                0,
                                SRCCOPY,
                            )
                            .is_ok();
                            let _ = ReleaseDC(hwnd, wdc);
                        }
                    }
                    if captured && !bits_ptr.is_null() {
                        let fw = full_w as usize;
                        let cx0 = crop_x as usize;
                        let cy0 = crop_y as usize;
                        let cw = crop_w as usize;
                        let ch = crop_h as usize;
                        let words = std::slice::from_raw_parts_mut(
                            bits_ptr as *mut u32,
                            fw * (full_h as usize),
                        );
                        let mut any_rgb = false;
                        let mut any_alpha = false;
                        'scan: for y in (cy0..cy0 + ch).step_by(3) {
                            let row = &words[y * fw + cx0..y * fw + cx0 + cw];
                            for &w in row.iter().step_by(5) {
                                if (w & 0x00FF_FFFF) != 0 {
                                    any_rgb = true;
                                }
                                if (w & 0xFF00_0000) != 0 {
                                    any_alpha = true;
                                }
                                if any_rgb && any_alpha {
                                    break 'scan;
                                }
                            }
                        }
                        if any_rgb {
                            for y in cy0..cy0 + ch {
                                let row = &mut words[y * fw + cx0..y * fw + cx0 + cw];
                                if !any_alpha {
                                    for w in row.iter_mut() {
                                        *w |= 0xFF00_0000;
                                    }
                                } else {
                                    for w in row.iter_mut() {
                                        if (*w & 0xFF00_0000) == 0 && *w != 0 {
                                            *w |= 0xFF00_0000;
                                        }
                                    }
                                }
                            }
                            let byte_slice = std::slice::from_raw_parts(
                                bits_ptr as *const u8,
                                fw * (full_h as usize) * 4,
                            );
                            let start_off = (cy0 * fw + cx0) * 4;
                            bmp_opt = windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
                                &surf.dc,
                                D2D_SIZE_U {
                                    width: crop_w,
                                    height: crop_h,
                                },
                                Some(byte_slice.as_ptr().add(start_off) as *const _),
                                full_w * 4,
                                &props,
                            )
                            .ok();
                        }
                    }
                    SelectObject(mem_dc, old);
                    let _ = DeleteObject(hbmp);
                }
                let _ = DeleteDC(mem_dc);
            }

            if bmp_opt.is_none() && allow_screen_fallback {
                let ext_w = (win_rc.right - win_rc.left).max(1) as u32;
                let ext_h = (win_rc.bottom - win_rc.top).max(1) as u32;
                if ext_w >= 8 && ext_h >= 8 {
                    let sdc = GetDC(None);
                    if !sdc.is_invalid() {
                        let mem_dc = CreateCompatibleDC(HDC::default());
                        if !mem_dc.is_invalid() {
                            let bmi = BITMAPINFO {
                                bmiHeader: BITMAPINFOHEADER {
                                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                    biWidth: ext_w as i32,
                                    biHeight: -(ext_h as i32),
                                    biPlanes: 1,
                                    biBitCount: 32,
                                    biCompression: BI_RGB.0,
                                    ..Default::default()
                                },
                                ..Default::default()
                            };
                            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                            if let Ok(hbmp) = CreateDIBSection(
                                mem_dc,
                                &bmi,
                                DIB_RGB_COLORS,
                                &mut bits_ptr,
                                None,
                                0,
                            ) {
                                let old = SelectObject(mem_dc, hbmp);
                                let ok = BitBlt(
                                    mem_dc,
                                    0,
                                    0,
                                    ext_w as i32,
                                    ext_h as i32,
                                    sdc,
                                    win_rc.left,
                                    win_rc.top,
                                    SRCCOPY,
                                )
                                .is_ok();
                                if ok && !bits_ptr.is_null() {
                                    let words = std::slice::from_raw_parts_mut(
                                        bits_ptr as *mut u32,
                                        (ext_w * ext_h) as usize,
                                    );
                                    let any_rgb = words
                                        .iter()
                                        .step_by(17)
                                        .any(|&w| (w & 0x00FF_FFFF) != 0);
                                    if any_rgb {
                                        for w in words.iter_mut() {
                                            *w |= 0xFF00_0000;
                                        }
                                        let byte_slice = std::slice::from_raw_parts(
                                            bits_ptr as *const u8,
                                            (ext_w * ext_h * 4) as usize,
                                        );
                                        bmp_opt = windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
                                            &surf.dc,
                                            D2D_SIZE_U {
                                                width: ext_w,
                                                height: ext_h,
                                            },
                                            Some(byte_slice.as_ptr() as *const _),
                                            ext_w * 4,
                                            &props,
                                        )
                                        .ok();
                                    }
                                }
                                SelectObject(mem_dc, old);
                                let _ = DeleteObject(hbmp);
                            }
                            let _ = DeleteDC(mem_dc);
                        }
                        let _ = ReleaseDC(None, sdc);
                    }
                }
            }

            bmp_opt
        }
    }

    fn effective_win_rect(hwnd: HWND) -> Option<RECT> {
        unsafe {
            let mut rc = RECT::default();
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rc as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok()
                && rc.right > rc.left
                && rc.bottom > rc.top
            {
                return Some(rc);
            }
            GetWindowRect(hwnd, &mut rc).ok().map(|_| rc)
        }
    }

    pub fn animate_toggle(
        &mut self,
        hwnd: HWND,
        currently_active: bool,
        style: WindowAnimStyle,
        icon_screen_rect: RECT,
    ) -> bool {
        unsafe {
            if !IsWindow(hwnd).as_bool() {
                return false;
            }
            let iconic = IsIconic(hwnd).as_bool();
            let minimize = !iconic && currently_active;

            match style {
                WindowAnimStyle::Native => {
                    return if minimize {
                        minimize_task_window(hwnd)
                    } else {
                        force_activate_window(hwnd)
                    };
                }
                WindowAnimStyle::None => {
                    self.flush_pending_dwm_restore_for(hwnd.0 as isize);
                    let on = BOOL(1);
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_TRANSITIONS_FORCEDISABLED,
                        &on as *const _ as *const _,
                        std::mem::size_of::<BOOL>() as u32,
                    );
                    let ok = if minimize {
                        minimize_task_window(hwnd)
                    } else {
                        force_activate_window(hwnd)
                    };
                    self.pending_dwm_restores.insert(
                        hwnd.0 as isize,
                        PendingDwmRestore {
                            hwnd: hwnd.0 as isize,
                            expect_minimized: minimize,
                            started: Instant::now(),
                        },
                    );
                    SetTimer(self.overlay, CLEANUP_DWM_TIMER_ID, 40, None);
                    return ok;
                }
                WindowAnimStyle::DockScale
                | WindowAnimStyle::MacGenie
                | WindowAnimStyle::MacSuck => {
                    if !minimize && !iconic {
                        return force_activate_window(hwnd);
                    }
                }
            }

            self.finish_active();
            self.flush_pending_dwm_restore_for(hwnd.0 as isize);

            let Some(mut win_rc) = Self::effective_win_rect(hwnd) else {
                return if minimize {
                    minimize_task_window(hwnd)
                } else {
                    force_activate_window(hwnd)
                };
            };
            let want_warp = matches!(
                style,
                WindowAnimStyle::MacGenie | WindowAnimStyle::MacSuck | WindowAnimStyle::DockScale
            );
            let mut deferred_restore_bmp: Option<ID2D1Bitmap> = None;
            let mut win32_ok = true;
            if iconic {
                let on = BOOL(1);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_TRANSITIONS_FORCEDISABLED,
                    &on as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
                let mut wp = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(hwnd, &mut wp).is_ok() {
                    if (wp.flags.0 & WPF_RESTORETOMAXIMIZED.0) != 0 {
                        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                        let mut mi = MONITORINFO {
                            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                            ..Default::default()
                        };
                        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                            win_rc = mi.rcWork;
                        }
                    } else if wp.rcNormalPosition.right > wp.rcNormalPosition.left
                        && wp.rcNormalPosition.bottom > wp.rcNormalPosition.top
                    {
                        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                        let mut mi = MONITORINFO {
                            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                            ..Default::default()
                        };
                        let (ox, oy) = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                            (
                                mi.rcWork.left - mi.rcMonitor.left,
                                mi.rcWork.top - mi.rcMonitor.top,
                            )
                        } else {
                            (0, 0)
                        };
                        win_rc = RECT {
                            left: wp.rcNormalPosition.left + ox,
                            top: wp.rcNormalPosition.top + oy,
                            right: wp.rcNormalPosition.right + ox,
                            bottom: wp.rcNormalPosition.bottom + oy,
                        };
                    }
                }
                if want_warp {
                    let dev_gen = self.warp_surface.as_ref().map(|s| s.device_generation).unwrap_or(0);
                    if let Some((cached_bmp, cached_rc)) = self.take_cached_snapshot(hwnd.0 as isize, dev_gen) {
                        win_rc = cached_rc;
                        deferred_restore_bmp = Some(cached_bmp);
                    }
                }
                if deferred_restore_bmp.is_none() {
                    win32_ok = force_activate_window(hwnd);
                }
            }

            let union_rc = RECT {
                left: win_rc.left.min(icon_screen_rect.left),
                top: win_rc.top.min(icon_screen_rect.top),
                right: win_rc.right.max(icon_screen_rect.right),
                bottom: win_rc.bottom.max(icon_screen_rect.bottom),
            };
            let uw = (union_rc.right - union_rc.left).max(64);
            let uh = (union_rc.bottom - union_rc.top).max(64);
            let local_win = RECT {
                left: win_rc.left - union_rc.left,
                top: win_rc.top - union_rc.top,
                right: win_rc.right - union_rc.left,
                bottom: win_rc.bottom - union_rc.top,
            };
            let local_icon = RECT {
                left: icon_screen_rect.left - union_rc.left,
                top: icon_screen_rect.top - union_rc.top,
                right: icon_screen_rect.right - union_rc.left,
                bottom: icon_screen_rect.bottom - union_rc.top,
            };

            let icon_cy = (icon_screen_rect.top + icon_screen_rect.bottom) / 2;
            let win_cy = (win_rc.top + win_rc.bottom) / 2;
            let dock_bottom = icon_cy >= win_cy;

            if want_warp {
                let bmp_opt = deferred_restore_bmp
                    .clone()
                    .or_else(|| self.capture_window_bitmap(hwnd, win_rc, minimize && !iconic));
                if let (Some(bmp), Some(surf)) = (bmp_opt, self.warp_surface.as_mut()) {
                    let surf_gen = surf.device_generation;
                    if minimize {
                        let on = BOOL(1);
                        let _ = DwmSetWindowAttribute(
                            hwnd,
                            DWMWA_TRANSITIONS_FORCEDISABLED,
                            &on as *const _ as *const _,
                            4,
                        );
                    }
                    let _ = surf.resize(uw, uh);
                    let _lock = enter_wndproc_lock(&ANIM_LOCK);
                    let _ = SetWindowPos(
                        self.overlay,
                        HWND_TOPMOST,
                        union_rc.left,
                        union_rc.top,
                        uw,
                        uh,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    drop(_lock);
                    let pending_restore_commit = !minimize && iconic && deferred_restore_bmp.is_some();
                    self.active = Some(ActiveAnim::Warp {
                        target_hwnd: hwnd.0 as isize,
                        bmp: bmp.clone(),
                        minimize,
                        pending_restore_commit,
                        style,
                        win_local: local_win,
                        icon_local: local_icon,
                        overlay_w: uw as f32,
                        overlay_h: uh as f32,
                        dock_bottom,
                        started: Instant::now(),
                        duration_ms: match style {
                            WindowAnimStyle::MacGenie => 320.0,
                            WindowAnimStyle::MacSuck => 270.0,
                            WindowAnimStyle::DockScale => 220.0,
                            _ => 240.0,
                        },
                    });
                    if minimize {
                        self.store_snapshot(hwnd.0 as isize, bmp, win_rc, surf_gen);
                    }
                    self.step();
                    if minimize {
                        win32_ok = minimize_task_window(hwnd);
                    }
                    let interval = crate::native::frame_interval_ms(crate::native::max_display_refresh_hz());
                    SetTimer(self.overlay, ANIM_TIMER_ID, interval, None);
                    return win32_ok;
                }
                if iconic && deferred_restore_bmp.is_some() {
                    win32_ok = force_activate_window(hwnd);
                }
            }

            // Thumbnail path for DockScale / FluentFade / warp capture fallback
            let Ok(thumb) = DwmRegisterThumbnail(self.overlay, hwnd) else {
                if iconic && IsIconic(hwnd).as_bool() {
                    self.pending_dwm_restores.insert(
                        hwnd.0 as isize,
                        PendingDwmRestore {
                            hwnd: hwnd.0 as isize,
                            expect_minimized: false,
                            started: Instant::now(),
                        },
                    );
                    SetTimer(self.overlay, CLEANUP_DWM_TIMER_ID, 40, None);
                } else {
                    let off = BOOL(0);
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_TRANSITIONS_FORCEDISABLED,
                        &off as *const _ as *const _,
                        4,
                    );
                }
                if minimize {
                    return minimize_task_window(hwnd);
                }
                return win32_ok;
            };

            if minimize {
                let on = BOOL(1);
                let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as *const _, 4);
            }

            let _lock = enter_wndproc_lock(&ANIM_LOCK);
            let _ = SetWindowPos(
                self.overlay,
                HWND_TOPMOST,
                union_rc.left,
                union_rc.top,
                uw,
                uh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            drop(_lock);

            let (from_rc, to_rc) = if minimize {
                (local_win, local_icon)
            } else {
                (local_icon, local_win)
            };

            self.active = Some(ActiveAnim::Thumb {
                target_hwnd: hwnd.0 as isize,
                thumb,
                minimize,
                from_rc,
                to_rc,
                started: Instant::now(),
                duration_ms: if want_warp || style == WindowAnimStyle::DockScale {
                    220.0
                } else {
                    185.0
                },
            });
            self.step();
            if minimize {
                win32_ok = minimize_task_window(hwnd);
            }
            let interval = crate::native::frame_interval_ms(crate::native::max_display_refresh_hz());
            SetTimer(self.overlay, ANIM_TIMER_ID, interval, None);
            win32_ok
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_warp_frame(
    d2d_factory: &ID2D1Factory1,
    surf: &mut DCompSurface,
    bmp: &ID2D1Bitmap,
    style: WindowAnimStyle,
    collapse: f32,
    alpha: f32,
    win_f: (f32, f32, f32, f32),
    icon_f: (f32, f32, f32, f32),
    overlay_w: f32,
    overlay_h: f32,
    dock_bottom: bool,
) -> windows::core::Result<()> {
    let bmp_sz = unsafe { bmp.GetSize() };
    let bw = bmp_sz.width.max(1.0);
    let bh = bmp_sz.height.max(1.0);

    if style == WindowAnimStyle::DockScale {
        let sr = compute_dock_scale_rect(collapse, win_f, icon_f);
        let cur_w = (sr.right - sr.left).max(1.0);
        let cur_h = (sr.bottom - sr.top).max(1.0);
        let detach = smoothstep(0.0, 0.14, collapse);
        let rad = (2.0 + 8.0 * detach).min((cur_w.min(cur_h) * 0.18).max(2.0));
        let rrect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: sr.left,
                top: sr.top,
                right: sr.right,
                bottom: sr.bottom,
            },
            radiusX: rad,
            radiusY: rad,
        };
        let round_geo = unsafe { d2d_factory.CreateRoundedRectangleGeometry(&rrect).ok() };
        surf.begin_draw(1.0);
        unsafe {
            surf.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let mask_geo: Option<ID2D1Geometry> = round_geo.as_ref().and_then(|g| g.cast().ok());
        let mut pushed_layer = false;
        if let Some(ref mask) = mask_geo {
            let mut params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: overlay_w,
                    bottom: overlay_h,
                },
                geometricMask: ManuallyDrop::new(Some(mask.clone())),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: alpha,
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            unsafe {
                surf.dc.PushLayer(&params, None);
                ManuallyDrop::drop(&mut params.geometricMask);
                ManuallyDrop::drop(&mut params.opacityBrush);
                surf.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            }
            pushed_layer = true;
        }
        let src = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: bw,
            bottom: bh,
        };
        let dst = if pushed_layer {
            D2D_RECT_F {
                left: sr.left - 0.75,
                top: sr.top - 0.75,
                right: sr.right + 0.75,
                bottom: sr.bottom + 0.75,
            }
        } else {
            D2D_RECT_F {
                left: sr.left,
                top: sr.top,
                right: sr.right,
                bottom: sr.bottom,
            }
        };
        unsafe {
            surf.dc.DrawBitmap(
                bmp,
                Some(&dst),
                if pushed_layer { 1.0 } else { alpha },
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                Some(&src),
                None,
            );
        }
        if pushed_layer {
            unsafe {
                surf.dc.PopLayer();
                surf.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
        }
        if let Some(ref geo) = round_geo {
            unsafe {
                surf.brush
                    .SetColor(&Rgba::new(255, 255, 255, 0.14 * alpha).to_d2d());
                surf.dc.DrawGeometry(geo, &surf.brush, 0.85, None);
            }
        }
        return surf.end_and_present();
    }

    // Build smooth closed vector silhouette so D2D hardware antialiasing eliminates staircase edges.
    let silhouette = unsafe {
        d2d_factory.CreatePathGeometry().ok().and_then(|geo| {
            if let Ok(sink) = geo.Open() {
                let (l0, _, y0) = eval_warp_edges(style, collapse, 0.0, win_f, icon_f, dock_bottom);
                sink.BeginFigure(D2D_POINT_2F { x: l0, y: y0 }, D2D1_FIGURE_BEGIN_FILLED);
                for s in 1..=WARP_SILHOUETTE_SAMPLES {
                    let u = s as f32 / WARP_SILHOUETTE_SAMPLES as f32;
                    let (ls, _, ys) =
                        eval_warp_edges(style, collapse, u, win_f, icon_f, dock_bottom);
                    sink.AddLine(D2D_POINT_2F { x: ls, y: ys });
                }
                for s in (0..=WARP_SILHOUETTE_SAMPLES).rev() {
                    let u = s as f32 / WARP_SILHOUETTE_SAMPLES as f32;
                    let (_, rs, ys) =
                        eval_warp_edges(style, collapse, u, win_f, icon_f, dock_bottom);
                    sink.AddLine(D2D_POINT_2F { x: rs, y: ys });
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = sink.Close();
                Some(geo)
            } else {
                None
            }
        })
    };

    surf.begin_draw(1.0);
    unsafe {
        surf.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    let mask_geo: Option<ID2D1Geometry> = silhouette.as_ref().and_then(|g| g.cast().ok());
    let mut pushed_layer = false;
    if let Some(ref mask) = mask_geo {
        let mut params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: overlay_w,
                bottom: overlay_h,
            },
            geometricMask: ManuallyDrop::new(Some(mask.clone())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: alpha,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            surf.dc.PushLayer(&params, None);
            ManuallyDrop::drop(&mut params.geometricMask);
            ManuallyDrop::drop(&mut params.opacityBrush);
            surf.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
        pushed_layer = true;
    }

    for i in 0..WARP_STRIPS {
        let u0 = i as f32 / WARP_STRIPS as f32;
        let u1 = (i + 1) as f32 / WARP_STRIPS as f32;
        let sh = ((u1 - u0) * bh).max(1e-3);
        let (l0_d, r0_d, y0_d, l1_d, r1_d, y1_d) = compute_warp_strip_trapezoid_bounds(
            style,
            collapse,
            i,
            WARP_STRIPS,
            win_f,
            icon_f,
            dock_bottom,
            pushed_layer,
        );
        let mat = compute_trapezoid_matrix(bw, sh, l0_d, r0_d, y0_d, l1_d, r1_d, y1_d);
        let src = D2D_RECT_F {
            left: 0.0,
            top: u0 * bh,
            right: bw,
            bottom: u1 * bh,
        };
        let dst = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: bw,
            bottom: sh,
        };
        unsafe {
            surf.dc.DrawBitmap(
                bmp,
                Some(&dst),
                if pushed_layer { 1.0 } else { alpha },
                D2D1_INTERPOLATION_MODE_ANISOTROPIC,
                Some(&src),
                Some(&mat),
            );
        }
    }

    if pushed_layer {
        unsafe {
            surf.dc.PopLayer();
            surf.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        if let Some(ref geo) = silhouette {
            unsafe {
                surf.brush
                    .SetColor(&Rgba::new(255, 255, 255, 0.14 * alpha).to_d2d());
                surf.dc.DrawGeometry(geo, &surf.brush, 0.85, None);
            }
        }
    }
    surf.end_and_present()
}

impl WindowAnimator {
    /// Headless GPU self-test verifying `MacGenie`, `MacSuck`, and `DockScale` rendering
    /// (trapezoid perspective projection, anisotropic filtering, bicubic scale, and silhouette layers).
    pub fn self_test_render_styles(engine: &Arc<RenderEngine>) -> bool {
        let Some(mut anim) = Self::new(Arc::clone(engine)) else {
            return false;
        };
        let w = 640u32;
        let h = 360u32;
        let mut pixels = vec![0u32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let border = x < 4 || x + 4 >= w || y < 28 || y + 4 >= h;
                let px = if border {
                    0xFF28_64C8
                } else if ((x / 16) + (y / 16)) % 2 == 0 {
                    0xFFE8_EEF5
                } else {
                    0xFFD0_DCE8
                };
                pixels[(y * w + x) as usize] = px;
            }
        }
        let bmp = {
            let Some(surf) = anim.warp_surface.as_mut() else {
                return false;
            };
            if surf.resize(w as i32, h as i32).is_err() {
                return false;
            }
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let Ok(bmp) = (unsafe {
                windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
                    &surf.dc,
                    D2D_SIZE_U { width: w, height: h },
                    Some(pixels.as_ptr() as *const _),
                    w * 4,
                    &props,
                )
            }) else {
                return false;
            };
            let win_f = (0.0, 0.0, w as f32, h as f32);
            let icon_f = (60.0, h as f32 + 24.0, 108.0, h as f32 + 72.0);
            for style in [
                WindowAnimStyle::MacGenie,
                WindowAnimStyle::MacSuck,
                WindowAnimStyle::DockScale,
            ] {
                if render_warp_frame(
                    &engine.d2d_factory,
                    surf,
                    &bmp,
                    style,
                    0.45,
                    0.85,
                    win_f,
                    icon_f,
                    w as f32,
                    h as f32 + 80.0,
                    true,
                )
                .is_err()
                {
                    surf.shrink_for_hide();
                    return false;
                }
            }
            surf.shrink_for_hide();
            true
        };
        bmp
    }
}

impl WindowAnimator {
    fn step(&mut self) {
        let Some(act) = &mut self.active else {
            return;
        };
        let done = match act {
            ActiveAnim::Warp {
                target_hwnd,
                bmp,
                minimize,
                pending_restore_commit,
                style,
                win_local,
                icon_local,
                overlay_w,
                overlay_h,
                dock_bottom,
                started,
                duration_ms,
            } => {
                let raw_t = (started.elapsed().as_secs_f32() * 1000.0 / *duration_ms).clamp(0.0, 1.0);
                if *pending_restore_commit && raw_t >= 0.78 {
                    *pending_restore_commit = false;
                    let th = HWND(*target_hwnd as *mut _);
                    let _ = force_activate_window(th);
                }
                let collapse = if *minimize { raw_t } else { 1.0 - raw_t };
                let alpha = if *minimize {
                    (1.0 - smoothstep(0.68, 1.0, raw_t)).clamp(0.0, 1.0)
                } else {
                    smoothstep(0.0, 0.25, raw_t).clamp(0.15, 1.0)
                };
                if let Some(surf) = self.warp_surface.as_mut() {
                    let win_f = (
                        win_local.left as f32,
                        win_local.top as f32,
                        win_local.right as f32,
                        win_local.bottom as f32,
                    );
                    let icon_f = (
                        icon_local.left as f32,
                        icon_local.top as f32,
                        icon_local.right as f32,
                        icon_local.bottom as f32,
                    );
                    let _ = render_warp_frame(
                        &self.engine.d2d_factory,
                        surf,
                        bmp,
                        *style,
                        collapse,
                        alpha,
                        win_f,
                        icon_f,
                        *overlay_w,
                        *overlay_h,
                        *dock_bottom,
                    );
                }
                raw_t >= 1.0
            }
            ActiveAnim::Thumb {
                thumb,
                minimize,
                from_rc,
                to_rc,
                started,
                duration_ms,
                ..
            } => {
                let raw_t = (started.elapsed().as_secs_f32() * 1000.0 / *duration_ms).clamp(0.0, 1.0);
                let t = ease_out_cubic(raw_t);
                let lerp = |x: i32, y: i32| x + ((y - x) as f32 * t).round() as i32;
                let cur = RECT {
                    left: lerp(from_rc.left, to_rc.left),
                    top: lerp(from_rc.top, to_rc.top),
                    right: lerp(from_rc.right, to_rc.right),
                    bottom: lerp(from_rc.bottom, to_rc.bottom),
                };
                let opacity = if *minimize {
                    ((1.0 - t) * 255.0).round() as u8
                } else {
                    (t * 255.0).round() as u8
                };
                unsafe {
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION
                            | DWM_TNP_OPACITY
                            | DWM_TNP_VISIBLE
                            | DWM_TNP_SOURCECLIENTAREAONLY,
                        rcDestination: cur,
                        opacity,
                        fVisible: BOOL(1),
                        fSourceClientAreaOnly: BOOL(0),
                        ..Default::default()
                    };
                    let _ = DwmUpdateThumbnailProperties(*thumb, &props);
                }
                raw_t >= 1.0
            }
        };

        if done {
            self.finish_active();
        }
    }

    fn flush_pending_dwm_restore_for(&mut self, hwnd_raw: isize) {
        if let Some(p) = self.pending_dwm_restores.remove(&hwnd_raw) {
            unsafe {
                let hwnd = HWND(p.hwnd as *mut _);
                if IsWindow(hwnd).as_bool() {
                    let off = BOOL(0);
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_TRANSITIONS_FORCEDISABLED,
                        &off as *const _ as *const _,
                        std::mem::size_of::<BOOL>() as u32,
                    );
                }
                if self.pending_dwm_restores.is_empty() {
                    let _ = KillTimer(self.overlay, CLEANUP_DWM_TIMER_ID);
                }
            }
        }
    }

    fn flush_all_pending_dwm_restores(&mut self) {
        let pending: Vec<PendingDwmRestore> = self.pending_dwm_restores.drain().map(|(_, v)| v).collect();
        unsafe {
            let _ = KillTimer(self.overlay, CLEANUP_DWM_TIMER_ID);
            for p in pending {
                let hwnd = HWND(p.hwnd as *mut _);
                if IsWindow(hwnd).as_bool() {
                    let off = BOOL(0);
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_TRANSITIONS_FORCEDISABLED,
                        &off as *const _ as *const _,
                        std::mem::size_of::<BOOL>() as u32,
                    );
                }
            }
        }
    }

    fn poll_pending_dwm_restore(&mut self) {
        if self.pending_dwm_restores.is_empty() {
            unsafe {
                let _ = KillTimer(self.overlay, CLEANUP_DWM_TIMER_ID);
            }
            return;
        }
        let done_keys: Vec<isize> = self
            .pending_dwm_restores
            .iter()
            .filter_map(|(&k, p)| {
                let hwnd = HWND(p.hwnd as *mut _);
                let done = unsafe {
                    !IsWindow(hwnd).as_bool()
                        || IsIconic(hwnd).as_bool() == p.expect_minimized
                        || p.started.elapsed().as_millis() >= 650
                };
                done.then_some(k)
            })
            .collect();
        for k in done_keys {
            self.flush_pending_dwm_restore_for(k);
        }
    }

    fn finish_active(&mut self) {
        let _lock = enter_wndproc_lock(&ANIM_LOCK);
        unsafe {
            let _ = KillTimer(self.overlay, ANIM_TIMER_ID);
            let _ = ShowWindow(self.overlay, SW_HIDE);
            if let Some(a) = self.active.take() {
                let (target_hwnd, minimize, started) = match a {
                    ActiveAnim::Thumb {
                        target_hwnd,
                        thumb,
                        minimize,
                        started,
                        ..
                    } => {
                        let _ = DwmUnregisterThumbnail(thumb);
                        (target_hwnd, minimize, started)
                    }
                    ActiveAnim::Warp {
                        target_hwnd,
                        minimize,
                        pending_restore_commit,
                        started,
                        ..
                    } => {
                        if pending_restore_commit {
                            let th = HWND(target_hwnd as *mut _);
                            let _ = force_activate_window(th);
                        }
                        (target_hwnd, minimize, started)
                    }
                };
                let hwnd = HWND(target_hwnd as *mut _);
                if IsWindow(hwnd).as_bool() {
                    if IsIconic(hwnd).as_bool() == minimize {
                        let off = BOOL(0);
                        let _ = DwmSetWindowAttribute(
                            hwnd,
                            DWMWA_TRANSITIONS_FORCEDISABLED,
                            &off as *const _ as *const _,
                            std::mem::size_of::<BOOL>() as u32,
                        );
                    } else {
                        self.pending_dwm_restores.insert(
                            target_hwnd,
                            PendingDwmRestore {
                                hwnd: target_hwnd,
                                expect_minimized: minimize,
                                started,
                            },
                        );
                        SetTimer(self.overlay, CLEANUP_DWM_TIMER_ID, 40, None);
                    }
                }
            }
        }
        if let Some(surf) = self.warp_surface.as_mut() {
            surf.shrink_for_hide();
        }
    }
}

impl Drop for WindowAnimator {
    fn drop(&mut self) {
        self.finish_active();
        self.flush_all_pending_dwm_restores();
        let _lock = enter_wndproc_lock(&ANIM_LOCK);
        ANIM_PTR.store(0, std::sync::atomic::Ordering::SeqCst);
        unsafe {
            let _ = DestroyWindow(self.overlay);
        }
    }
}

thread_local! {
    static ANIM_LOCK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

unsafe extern "system" fn anim_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    } else if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    } else if msg == WM_ERASEBKGND {
        return LRESULT(1);
    } else if msg == WM_PAINT {
        let _ = ValidateRect(hwnd, None);
        return LRESULT(0);
    } else if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    } else if msg == WM_TIMER {
        let Some(_lock) = try_enter_wndproc_lock(&ANIM_LOCK) else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        let raw = ANIM_PTR.load(std::sync::atomic::Ordering::Relaxed);
        if raw != 0 {
            let anim = &mut *(raw as *mut WindowAnimator);
            if wparam.0 == ANIM_TIMER_ID {
                anim.step();
                return LRESULT(0);
            }
            if wparam.0 == CLEANUP_DWM_TIMER_ID {
                anim.poll_pending_dwm_restore();
                return LRESULT(0);
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_genie_and_suck_converge_to_bounds() {
        let win = (100.0, 80.0, 900.0, 680.0);
        let icon = (220.0, 1032.0, 268.0, 1080.0);
        for style in [WindowAnimStyle::MacGenie, WindowAnimStyle::MacSuck] {
            for edge_bottom in [true, false] {
                let s0 = compute_warp_strip(style, 0.0, 0.25, 0.5, win, icon, edge_bottom);
                assert!((s0.left - win.0).abs() < 0.5);
                assert!((s0.right - win.2).abs() < 0.5);

                let s1 = compute_warp_strip(style, 1.0, 0.25, 0.5, win, icon, edge_bottom);
                assert!(s1.left.is_finite() && s1.right.is_finite() && s1.top.is_finite() && s1.bottom.is_finite());
                assert!((s1.left - icon.0).abs() <= 1.0);
                assert!((s1.right - icon.2).abs() <= 1.0);
            }
        }
    }

    #[test]
    fn mac_genie_and_suck_edges_are_smooth_and_converge() {
        let win = (100.0, 80.0, 1100.0, 780.0);
        let icon = (320.0, 1032.0, 368.0, 1080.0);
        for style in [WindowAnimStyle::MacGenie, WindowAnimStyle::MacSuck] {
            let mut prev = eval_warp_edges(style, 0.45, 0.0, win, icon, true);
            for s in 1..=WARP_STRIPS {
                let u = s as f32 / WARP_STRIPS as f32;
                let cur = eval_warp_edges(style, 0.45, u, win, icon, true);
                assert!((cur.0 - prev.0).abs() < 24.0);
                assert!((cur.1 - prev.1).abs() < 24.0);
                assert!(cur.2 >= prev.2 - 0.5);
                prev = cur;
            }
            let e_top = eval_warp_edges(style, 1.0, 0.0, win, icon, true);
            let e_bot = eval_warp_edges(style, 1.0, 1.0, win, icon, true);
            assert!((e_top.0 - icon.0).abs() < 0.5 && (e_top.1 - icon.2).abs() < 0.5);
            assert!((e_bot.0 - icon.0).abs() < 0.5 && (e_bot.1 - icon.2).abs() < 0.5);
        }
    }

    #[test]
    fn dock_scale_preserves_aspect_ratio_and_converges_to_icon_center() {
        let win = (100.0, 80.0, 1100.0, 580.0); // 1000x500 (2:1 aspect)
        let icon = (320.0, 1032.0, 368.0, 1080.0); // 48x48
        let r0 = compute_dock_scale_rect(0.0, win, icon);
        assert!((r0.left - 100.0).abs() < 0.1 && (r0.right - 1100.0).abs() < 0.1);
        assert!((r0.top - 80.0).abs() < 0.1 && (r0.bottom - 580.0).abs() < 0.1);

        let r_mid = compute_dock_scale_rect(0.5, win, icon);
        let mid_w = r_mid.right - r_mid.left;
        let mid_h = r_mid.bottom - r_mid.top;
        assert!(((mid_w / mid_h) - 2.0).abs() < 0.02, "expected 2:1 aspect ratio, got {mid_w}x{mid_h}");

        let r1 = compute_dock_scale_rect(1.0, win, icon);
        let cx = (r1.left + r1.right) * 0.5;
        let cy = (r1.top + r1.bottom) * 0.5;
        assert!((cx - 344.0).abs() < 0.5);
        assert!((cy - 1056.0).abs() < 0.5);
    }

    #[test]
    fn capture_crop_removes_maximized_and_normal_dwm_frame_borders() {
        // Normal Win11 window with 7px left/right/bottom invisible shadow border.
        let full = RECT { left: 93, top: 80, right: 1107, bottom: 787 };
        let ext = RECT { left: 100, top: 80, right: 1100, bottom: 780 };
        assert_eq!(compute_capture_crop(full, ext), (1014, 707, 7, 0, 1000, 700));

        // Maximized window with 8px frame border on all four edges.
        let max_full = RECT { left: -8, top: -8, right: 1928, bottom: 1040 };
        let max_ext = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        assert_eq!(compute_capture_crop(max_full, max_ext), (1936, 1048, 8, 8, 1920, 1032));

        // Borderless exact match.
        assert_eq!(compute_capture_crop(max_ext, max_ext), (1920, 1032, 0, 0, 1920, 1032));

        // Non-overlapping fallback stays safe without underflow.
        let off = RECT { left: -32000, top: -32000, right: -31900, bottom: -31900 };
        assert_eq!(compute_capture_crop(off, max_ext), (100, 100, 0, 0, 100, 100));
    }

    #[test]
    fn trapezoid_matrix_maps_all_four_corners_and_straight_sloped_edges() {
        let project = |mat: &D2D_MATRIX_4X4_F, x: f32, y: f32| -> (f32, f32) {
            let m = unsafe { mat.Anonymous.Anonymous };
            let px = x * m._11 + y * m._21 + m._41;
            let py = x * m._12 + y * m._22 + m._42;
            let pw = x * m._14 + y * m._24 + m._44;
            (px / pw, py / pw)
        };
        let (sw, sh) = (2560.0_f32, 14.0_f32);
        let (l0, r0, y0) = (20.0_f32, 2540.0_f32, 820.0_f32);
        let (l1, r1, y1) = (90.0_f32, 2410.0_f32, 836.0_f32);
        let mat = compute_trapezoid_matrix(sw, sh, l0, r0, y0, l1, r1, y1);
        for ((sx, sy), (ex, ey)) in [
            ((0.0, 0.0), (l0, y0)),
            ((sw, 0.0), (r0, y0)),
            ((0.0, sh), (l1, y1)),
            ((sw, sh), (r1, y1)),
        ] {
            let (gx, gy) = project(&mat, sx, sy);
            assert!((gx - ex).abs() < 1e-2 && (gy - ey).abs() < 1e-2, "({sx},{sy}) -> ({gx},{gy}) vs ({ex},{ey})");
        }
        // Interior left-edge point must lie strictly on segment (l0,y0)->(l1,y1) with zero stair-step.
        let (mx, my) = project(&mat, 0.0, sh * 0.5);
        let t = (my - y0) / (y1 - y0);
        let line_x = l0 + (l1 - l0) * t;
        assert!((mx - line_x).abs() < 1e-3, "mid left edge deviated: {mx} vs {line_x}");

        // Equal-width affine shear case (w0 == w1).
        let shear = compute_trapezoid_matrix(1000.0, 12.0, 100.0, 900.0, 50.0, 118.0, 918.0, 62.0);
        let (sx1, sy1) = project(&shear, 1000.0, 12.0);
        assert!((sx1 - 918.0).abs() < 1e-3 && (sy1 - 62.0).abs() < 1e-3);
    }

    #[test]
    fn warp_trapezoid_bounds_fully_cover_4k_remote_desktop_silhouette() {
        let win = (0.0_f32, 0.0_f32, 2560.0_f32, 1392.0_f32);
        let icon = (120.0_f32, 1396.0_f32, 168.0_f32, 1440.0_f32);
        for style in [WindowAnimStyle::MacGenie, WindowAnimStyle::MacSuck] {
            for collapse in [0.18_f32, 0.45, 0.72] {
                for i in 0..WARP_STRIPS {
                    let u0 = i as f32 / WARP_STRIPS as f32;
                    let u1 = (i + 1) as f32 / WARP_STRIPS as f32;
                    let (l0, r0, y0) = eval_warp_edges(style, collapse, u0, win, icon, true);
                    let (l1, r1, y1) = eval_warp_edges(style, collapse, u1, win, icon, true);
                    let (l0d, r0d, y0d, l1d, r1d, y1d) = compute_warp_strip_trapezoid_bounds(
                        style, collapse, i, WARP_STRIPS, win, icon, true, true,
                    );
                    assert!(l0d < l0 && r0d > r0 && y0d < y0, "strip {i} top failed coverage");
                    assert!(l1d < l1 && r1d > r1 && y1d > y1, "strip {i} bottom failed coverage");
                }
            }
        }
    }
}
