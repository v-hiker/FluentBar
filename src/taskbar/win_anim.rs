use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_CLOSED, D2D1_PIXEL_FORMAT, D2D_MATRIX_4X4_F, D2D_MATRIX_4X4_F_0,
    D2D_MATRIX_4X4_F_0_0, D2D_POINT_2F,
    D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1Factory1, ID2D1Geometry, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_PROPERTIES,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_TRANSITIONS_FORCEDISABLED,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetClipBox,
    GetMonitorInfoW, GetWindowDC, MonitorFromWindow, ReleaseDC, SelectObject, SetBrushOrgEx,
    SetStretchBltMode, StretchBlt, ValidateRect, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HALFTONE, HBITMAP, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    NULLREGION, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow,
    GetLastActivePopup, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
    GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    KillTimer, RegisterClassW, SendMessageTimeoutW, SetForegroundWindow, SetTimer, SetWindowPos,
    ShowWindow, ShowWindowAsync, ASFW_ANY, GWL_EXSTYLE, HTTRANSPARENT, HWND_TOPMOST,
    SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, WINDOWPLACEMENT,
    WM_ERASEBKGND, WM_NCHITTEST, WM_NULL, WM_PAINT, WM_TIMER, WNDCLASSW, WPF_RESTORETOMAXIMIZED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::config::WindowAnimStyle;
use crate::native::{
    enter_wndproc_lock, force_activate_window, hwnd_matches_target_or_owned,
    is_window_foreground_or_same_app, minimize_task_window, to_wide, try_enter_wndproc_lock,
};
use crate::render::motion::ease_out_cubic;
use crate::render::{DCompSurface, RenderEngine, Rgba};

const CLEANUP_DWM_TIMER_ID: usize = 7102;
const RELEASE_SURFACE_TIMER_ID: usize = 7103;
const WARP_STRIPS: usize = 64;
const WARP_SILHOUETTE_SAMPLES: usize = WARP_STRIPS;
const SNAPSHOT_CACHE_CAP: usize = 6;
const SNAPSHOT_MAX_EDGE: u32 = 1600;
const MAX_OVERLAY_PIXELS: i64 = 10_000_000;
const PW_RENDERFULLCONTENT: u32 = 2;
const RESTORE_PRETRIGGER_PROGRESS: f32 = 0.94;
const RESTORE_HANDOFF_SETTLE: Duration = Duration::from_millis(8);
const RESTORE_HANDOFF_NUDGE_AFTER: Duration = Duration::from_millis(8);
const RESTORE_HANDOFF_TIMEOUT: Duration = Duration::from_millis(140);
const SYSTEM_TRANSITION_SETTLE: Duration = Duration::from_millis(260);
const SYSTEM_TRANSITION_TIMEOUT: Duration = Duration::from_millis(650);

// windows 0.58 exposes this User32 export behind the Win32_Storage_Xps feature.
#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(hwnd: HWND, hdc: HDC, flags: u32) -> BOOL;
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
    eval_warp_edges_ex(style, collapse, u, win, icon, dock_bottom, false)
}

/// Evaluates continuous `(left, right, y)` edge coordinates along normalized scanline `u in [0, 1]`,
/// using a continuous ease-out restore funnel for `MacGenie` when `restore` is `true`.
pub fn eval_warp_edges_ex(
    style: WindowAnimStyle,
    collapse: f32,
    u: f32,
    win: (f32, f32, f32, f32),
    icon: (f32, f32, f32, f32),
    dock_bottom: bool,
    restore: bool,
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
        WindowAnimStyle::MacGenie if restore => {
            let y_t = p.powf(2.15);
            let top_k = p.powf(3.2);
            let bot_k = p.powf(1.85);
            let curve = smoothstep(0.0, 1.0, closeness);
            let funnel_k = curve * bot_k + (1.0 - curve) * top_k;
            let left = lerp(wl, il, funnel_k);
            let right = lerp(wr, ir, funnel_k);
            let y = lerp(wt + u * wh, it + u * ih, y_t);
            (left, right, y)
        }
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
    compute_warp_strip_trapezoid_bounds_ex(
        style,
        collapse,
        i,
        total_strips,
        win,
        icon,
        dock_bottom,
        overdraw,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn compute_warp_strip_trapezoid_bounds_ex(
    style: WindowAnimStyle,
    collapse: f32,
    i: usize,
    total_strips: usize,
    win: (f32, f32, f32, f32),
    icon: (f32, f32, f32, f32),
    dock_bottom: bool,
    overdraw: bool,
    restore: bool,
) -> (f32, f32, f32, f32, f32, f32) {
    let total = total_strips.max(1);
    let u0 = i as f32 / total as f32;
    let u1 = (i + 1) as f32 / total as f32;
    let (l0, r0, y0) = eval_warp_edges_ex(style, collapse, u0, win, icon, dock_bottom, restore);
    let (l1, r1, y1) = eval_warp_edges_ex(style, collapse, u1, win, icon, dock_bottom, restore);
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

struct ActiveAnim {
    target: HWND,
    foreground: TransitionForeground,
    bmp: ID2D1Bitmap,
    minimize: bool,
    restore_handoff: Option<RestoreHandoff>,
    restore_triggered: bool,
    restore_requested_at: Option<Instant>,
    restore_failed: bool,
    pre_ready_since: Option<Instant>,
    pre_ready_frames: u8,
    last_rendered_progress: f32,
    final_minimize_frame_shown: bool,
    style: WindowAnimStyle,
    win_screen: RECT,
    win_local: RECT,
    icon_local: RECT,
    overlay_w: f32,
    overlay_h: f32,
    dpi_scale: f32,
    dock_bottom: bool,
    started: Instant,
    duration_ms: f32,
}

struct RestoreHandoff {
    requested_at: Instant,
    ready_since: Option<Instant>,
    ready_frames: u8,
    activation_nudged: bool,
    paint_synced: bool,
}

impl RestoreHandoff {
    fn new(requested_at: Instant) -> Self {
        Self {
            requested_at,
            ready_since: None,
            ready_frames: 0,
            activation_nudged: false,
            paint_synced: false,
        }
    }

    fn should_nudge_activation(&self, now: Instant, unminimized: bool, is_fg: bool) -> bool {
        !self.activation_nudged
            && unminimized
            && !is_fg
            && now.duration_since(self.requested_at) >= RESTORE_HANDOFF_NUDGE_AFTER
    }

    fn complete(&mut self, now: Instant, ready: bool) -> bool {
        if ready {
            let since = *self.ready_since.get_or_insert(now);
            self.ready_frames = self.ready_frames.saturating_add(1);
            (self.ready_frames >= 2 && now.duration_since(since) >= RESTORE_HANDOFF_SETTLE)
                || now.duration_since(self.requested_at) >= RESTORE_HANDOFF_TIMEOUT
        } else {
            self.ready_since = None;
            self.ready_frames = 0;
            now.duration_since(self.requested_at) >= RESTORE_HANDOFF_TIMEOUT
        }
    }

    fn sync_paint(&mut self, target: HWND) {
        if !self.paint_synced {
            self.paint_synced = true;
            unsafe {
                let _ = SendMessageTimeoutW(
                    target, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 8, None,
                );
            }
        }
    }
}

struct TransitionForeground {
    last: HWND,
    handed_off: bool,
}

impl TransitionForeground {
    fn accepts_change(
        &mut self,
        foreground: HWND,
        belongs_to_target: bool,
        can_follow_minimize: bool,
    ) -> bool {
        if foreground.0.is_null() || foreground == self.last {
            return true;
        }
        if belongs_to_target || (can_follow_minimize && !self.handed_off) {
            self.last = foreground;
            self.handed_off |= !belongs_to_target;
            return true;
        }
        false
    }
}

struct SnapshotCacheEntry {
    hwnd: isize,
    bmp: ID2D1Bitmap,
    win_rc: RECT,
    placement: RestorePlacement,
    device_gen: u64,
    last_used: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RestorePlacement {
    normal_frame: RECT,
    monitor: RECT,
    work_area: RECT,
    dpi: u32,
    maximized: bool,
}

impl RestorePlacement {
    fn read(hwnd: HWND) -> Option<Self> {
        unsafe {
            let mut placement = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            GetWindowPlacement(hwnd, &mut placement).ok()?;
            let mut monitor = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let handle = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let dpi = GetDpiForWindow(hwnd);
            if !GetMonitorInfoW(handle, &mut monitor).as_bool() || dpi == 0 {
                return None;
            }
            let screen_coordinates = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32
                & WS_EX_TOOLWINDOW.0 != 0;
            let maximized = if IsIconic(hwnd).as_bool() {
                (placement.flags.0 & WPF_RESTORETOMAXIMIZED.0) != 0
            } else {
                IsZoomed(hwnd).as_bool()
            };
            Some(Self {
                normal_frame: placement_frame_in_screen(
                    placement.rcNormalPosition, monitor.rcMonitor, monitor.rcWork, screen_coordinates,
                ),
                monitor: monitor.rcMonitor,
                work_area: monitor.rcWork,
                dpi,
                maximized,
            })
        }
    }

    fn for_snapshot(hwnd: HWND) -> Option<Self> {
        let mut frame = RECT::default();
        unsafe {
            if IsZoomed(hwnd).as_bool() {
                let placement = Self::read(hwnd)?;
                let ext = WindowAnimator::effective_win_rect(hwnd)?;
                let monitor = placement.monitor;
                return (placement.maximized
                    && ext.right > ext.left && ext.bottom > ext.top
                    && ext.left < monitor.right && ext.right > monitor.left
                    && ext.top < monitor.bottom && ext.bottom > monitor.top)
                    .then_some(placement);
            }
            GetWindowRect(hwnd, &mut frame).ok()?;
        }
        let placement = Self::read(hwnd)?;
        (!placement.maximized && rects_align(frame, placement.normal_frame)).then_some(placement)
    }

    fn matches_for_restore(&self, current: &Self) -> bool {
        self.maximized == current.maximized
            && self.monitor == current.monitor
            && self.work_area == current.work_area
            && self.dpi == current.dpi
            && (self.maximized || self.normal_frame == current.normal_frame)
    }
}

fn placement_frame_in_screen(frame: RECT, monitor: RECT, work: RECT, already_screen: bool) -> RECT {
    if already_screen {
        return frame;
    }
    let x = work.left - monitor.left;
    let y = work.top - monitor.top;
    RECT { left: frame.left + x, top: frame.top + y, right: frame.right + x, bottom: frame.bottom + y }
}

fn rects_align_tol(a: RECT, b: RECT, tol: u32) -> bool {
    a.left.abs_diff(b.left) <= tol
        && a.top.abs_diff(b.top) <= tol
        && a.right.abs_diff(b.right) <= tol
        && a.bottom.abs_diff(b.bottom) <= tol
}

fn rects_align(a: RECT, b: RECT) -> bool {
    rects_align_tol(a, b, 1)
}

struct PendingDwmRestore {
    hwnd: isize,
    expect_minimized: bool,
    requested_at: Option<Instant>,
}

impl PendingDwmRestore {
    fn can_release(&self, now: Instant, iconic: Option<bool>) -> bool {
        let Some(iconic) = iconic else {
            return true;
        };
        self.requested_at.is_some_and(|at| {
            let elapsed = now.duration_since(at);
            elapsed >= SYSTEM_TRANSITION_TIMEOUT
                || (elapsed >= SYSTEM_TRANSITION_SETTLE && iconic == self.expect_minimized)
        })
    }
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
            let cls = to_wide("BattenWinAnim");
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
        ANIM_PTR.store(self as *mut Self as isize, Ordering::SeqCst);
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

    pub fn invalidate_snapshots(&mut self) {
        self.snapshot_cache.clear();
    }

    pub fn invalidate_snapshot_for(&mut self, hwnd: isize) {
        self.snapshot_cache.retain(|entry| entry.hwnd != hwnd);
    }

    fn store_snapshot(
        &mut self, hwnd_raw: isize, bmp: ID2D1Bitmap, win_rc: RECT, device_gen: u64,
        placement: RestorePlacement,
    ) {
        self.invalidate_snapshot_for(hwnd_raw);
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
            placement,
            device_gen,
            last_used: Instant::now(),
        });
    }

    fn cached_snapshot(&mut self, hwnd: HWND, device_gen: u64) -> Option<(ID2D1Bitmap, RECT)> {
        let entry = self.snapshot_cache.iter_mut().find(|e| {
            e.hwnd == hwnd.0 as isize && e.device_gen == device_gen
        })?;
        let current = RestorePlacement::read(hwnd)?;
        if !entry.placement.matches_for_restore(&current) {
            return None;
        }
        entry.last_used = Instant::now();
        Some((entry.bmp.clone(), entry.win_rc))
    }

    fn capture_window_bitmap(&self, hwnd: HWND, win_rc: RECT) -> Option<ID2D1Bitmap> {
        let surf = self.warp_surface.as_ref()?;
        let mut full_rc = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut full_rc).ok()? };
        let (full_w, full_h, crop_x, crop_y, crop_w, crop_h) = compute_capture_crop(full_rc, win_rc);
        let size = snapshot_size(crop_w, crop_h)?;
        let crop = RECT {
            left: crop_x as i32,
            top: crop_y as i32,
            right: (crop_x + crop_w) as i32,
            bottom: (crop_y + crop_h) as i32,
        };
        unsafe {
            let mut output = CaptureDib::new(size)?;
            let _ = SetStretchBltMode(output.dc, HALFTONE);
            let _ = SetBrushOrgEx(output.dc, 0, 0, None);
            // PrintWindow paints at native size, so crop and downscale in a second DC.
            let printed = i64::from(full_w) * i64::from(full_h) <= MAX_OVERLAY_PIXELS
                && !IsHungAppWindow(hwnd).as_bool()
                && SendMessageTimeoutW(
                    hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 30, None,
                )
                .0 != 0
                && CaptureDib::new(D2D_SIZE_U { width: full_w, height: full_h })
                    .is_some_and(|mut printed| {
                        printed.clear();
                        PrintWindow(hwnd, printed.dc, PW_RENDERFULLCONTENT).as_bool()
                            && output.copy_from(printed.dc, crop)
                    });
            if !printed {
                let source = GetWindowDC(hwnd);
                if source.is_invalid() {
                    return None;
                }
                let mut clip = RECT::default();
                let copied = GetClipBox(source, &mut clip).0 > NULLREGION.0
                    && output.copy_from(source, crop_for_window_dc(crop, full_w, full_h, clip));
                let _ = ReleaseDC(hwnd, source);
                if !copied {
                    return None;
                }
            }
            create_snapshot_bitmap(surf, size, output.bits.cast()).ok()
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

    pub fn is_pending_restore(&self, hwnd: HWND) -> bool {
        self.active.as_ref().is_some_and(|a| {
            a.target == hwnd && !a.minimize && !a.restore_triggered && a.restore_handoff.is_none()
        })
    }

    pub fn observe_foreground(&mut self, foreground: HWND, needs_native: impl FnOnce(HWND) -> bool) {
        let Some(active) = &mut self.active else {
            return;
        };
        if foreground.0.is_null() || foreground == active.foreground.last {
            return;
        }
        let belongs_to_target = unsafe { hwnd_matches_target_or_owned(foreground, active.target) };
        if belongs_to_target && !active.minimize && !active.restore_triggered && active.restore_handoff.is_none()
            && !unsafe { IsIconic(active.target).as_bool() }
        {
            self.finish_active();
            return;
        }
        // Windows normally selects the next app when the target of a minimize leaves the foreground.
        let follows_minimize = !belongs_to_target
            && active.minimize
            && !active.foreground.handed_off
            && unsafe { IsIconic(active.target).as_bool() || !IsWindowVisible(active.target).as_bool() }
            && !needs_native(foreground);
        if !active.foreground.accepts_change(foreground, belongs_to_target, follows_minimize) {
            self.finish_active();
        }
    }

    pub fn animate_toggle(
        &mut self,
        hwnd: HWND,
        minimize: bool,
        style: WindowAnimStyle,
        icon_screen_rect: RECT,
        foreground: HWND,
    ) {
        let _lock = enter_wndproc_lock(&ANIM_LOCK);
        self.finish_active();
        let hwnd_raw = hwnd.0 as isize;
        unsafe {
            if !IsWindow(hwnd).as_bool() {
                self.flush_pending_dwm_restore_for(hwnd_raw);
                return;
            }
            let iconic = IsIconic(hwnd).as_bool();
            if minimize && iconic {
                return;
            }
            if style == WindowAnimStyle::None {
                self.invalidate_snapshot_for(hwnd_raw);
                self.toggle_without_system_animation(hwnd, minimize);
            } else if style == WindowAnimStyle::Native
                || (!minimize && !iconic)
                || !self.start_custom_animation(hwnd, minimize, style, icon_screen_rect, foreground)
            {
                self.invalidate_snapshot_for(hwnd_raw);
                self.flush_pending_dwm_restore_for(hwnd_raw);
                if minimize {
                    minimize_task_window(hwnd);
                } else if !iconic || !request_restore(hwnd) {
                    force_activate_window(hwnd);
                }
            }
        }
    }

    pub fn activate_without_overlay(&mut self, hwnd: HWND, native: bool) {
        let _lock = enter_wndproc_lock(&ANIM_LOCK);
        self.finish_active();
        self.invalidate_snapshot_for(hwnd.0 as isize);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                if !native {
                    self.toggle_without_system_animation(hwnd, false);
                    return;
                }
                self.flush_pending_dwm_restore_for(hwnd.0 as isize);
                if request_restore(hwnd) {
                    return;
                }
            }
            force_activate_window(hwnd);
        }
    }

    fn start_custom_animation(
        &mut self,
        hwnd: HWND,
        minimize: bool,
        style: WindowAnimStyle,
        icon: RECT,
        foreground: HWND,
    ) -> bool {
        let Some(surface) = self.warp_surface.as_ref() else {
            return false;
        };
        let (cached_bmp, win) = if minimize {
            self.invalidate_snapshot_for(hwnd.0 as isize);
            let Some(win) = Self::effective_win_rect(hwnd) else {
                return false;
            };
            (None, win)
        } else {
            let Some((bmp, win)) = self.cached_snapshot(hwnd, surface.device_generation) else {
                return false;
            };
            (Some(bmp), win)
        };
        let snapshot_placement = if minimize {
            RestorePlacement::for_snapshot(hwnd)
        } else {
            None
        };
        let union = RECT {
            left: win.left.min(icon.left),
            top: win.top.min(icon.top),
            right: win.right.max(icon.right),
            bottom: win.bottom.max(icon.bottom),
        };
        let width = (union.right - union.left).max(64);
        let height = (union.bottom - union.top).max(64);
        if i64::from(width) * i64::from(height) > MAX_OVERLAY_PIXELS {
            return false;
        }

        let Some(surf) = self.warp_surface.as_mut() else {
            return false;
        };
        let generation = surf.device_generation;
        // Keep the buffers warm for adjacent clicks and release them when the overlay is idle.
        unsafe { SetTimer(self.overlay, RELEASE_SURFACE_TIMER_ID, 1800, None) };
        if surf.resize(width, height).is_err() || surf.device_generation != generation {
            return false;
        }
        let Some(bmp) = cached_bmp.or_else(|| self.capture_window_bitmap(hwnd, win)) else {
            return false;
        };

        let local = |rc: RECT| RECT {
            left: rc.left - union.left,
            top: rc.top - union.top,
            right: rc.right - union.left,
            bottom: rc.bottom - union.top,
        };
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let dpi_scale = if dpi >= 96 {
            (dpi as f32 / 96.0).clamp(1.0, 3.0)
        } else {
            1.0
        };
        let mut active = ActiveAnim {
            target: hwnd,
            foreground: TransitionForeground { last: foreground, handed_off: false },
            bmp,
            minimize,
            restore_handoff: None,
            restore_triggered: false,
            restore_requested_at: None,
            restore_failed: false,
            pre_ready_since: None,
            pre_ready_frames: 0,
            last_rendered_progress: if minimize { 0.0 } else { 0.05 },
            final_minimize_frame_shown: false,
            style,
            win_screen: win,
            win_local: local(win),
            icon_local: local(icon),
            overlay_w: width as f32,
            overlay_h: height as f32,
            dpi_scale,
            dock_bottom: icon.top + icon.bottom >= win.top + win.bottom,
            started: Instant::now(),
            duration_ms: match (style, minimize) {
                (WindowAnimStyle::MacGenie, true) => 280.0,
                (WindowAnimStyle::MacSuck, true) => 245.0,
                (_, true) => 200.0,
                (WindowAnimStyle::MacGenie, false) => 210.0,
                (WindowAnimStyle::MacSuck, false) => 175.0,
                (_, false) => 150.0,
            },
        };
        // Present the first frame before exposing a surface that may still hold the last animation.
        if !self.render_frame(&active, active.last_rendered_progress) {
            return false;
        }
        if !self.prepare_without_system_animation(hwnd, minimize) {
            return false;
        }
        let positioned = unsafe {
            SetWindowPos(
                self.overlay, HWND_TOPMOST, union.left, union.top, width, height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_ok()
        };
        if !positioned {
            self.flush_pending_dwm_restore_for(hwnd.0 as isize);
            return false;
        }
        if minimize {
            if let Some(placement) = snapshot_placement.filter(|_| {
                Self::effective_win_rect(hwnd).is_some_and(|rect| rects_align(rect, win))
            }) {
                self.store_snapshot(hwnd.0 as isize, active.bmp.clone(), win, generation, placement);
            }
            if !self.toggle_without_system_animation(hwnd, true) {
                unsafe {
                    let _ = ShowWindow(self.overlay, SW_HIDE);
                }
                self.invalidate_snapshot_for(hwnd.0 as isize);
                return false;
            }
        }
        active.started = if minimize {
            Instant::now()
        } else {
            Instant::now()
                .checked_sub(Duration::from_millis(10))
                .unwrap_or_else(Instant::now)
        };
        self.active = Some(active);
        true
    }

    fn prepare_without_system_animation(&mut self, hwnd: HWND, minimize: bool) -> bool {
        let hwnd_raw = hwnd.0 as isize;
        if let Some(entry) = self.pending_dwm_restores.get_mut(&hwnd_raw) {
            entry.expect_minimized = minimize;
            entry.requested_at = None;
            return true;
        }
        unsafe {
            let on = BOOL(1);
            let suppressed = DwmSetWindowAttribute(
                hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            if suppressed.is_err() {
                return false;
            }
        }
        self.pending_dwm_restores.insert(hwnd_raw, PendingDwmRestore {
            hwnd: hwnd_raw,
            expect_minimized: minimize,
            requested_at: None,
        });
        true
    }

    fn toggle_without_system_animation(&mut self, hwnd: HWND, minimize: bool) -> bool {
        self.toggle_without_system_animation_inner(hwnd, minimize, false)
    }

    fn toggle_without_system_animation_inner(
        &mut self,
        hwnd: HWND,
        minimize: bool,
        async_restore: bool,
    ) -> bool {
        let suppressed = self.prepare_without_system_animation(hwnd, minimize);
        let requested = unsafe {
            if minimize {
                minimize_task_window(hwnd)
            } else if IsIconic(hwnd).as_bool() {
                let restored = if async_restore {
                    request_restore_async(hwnd)
                } else {
                    request_restore(hwnd)
                };
                restored || force_activate_window(hwnd)
            } else {
                force_activate_window(hwnd)
            }
        };
        if suppressed {
            let hwnd_raw = hwnd.0 as isize;
            if requested {
                if let Some(transition) = self.pending_dwm_restores.get_mut(&hwnd_raw) {
                    transition.requested_at = Some(Instant::now());
                }
                if unsafe { SetTimer(self.overlay, CLEANUP_DWM_TIMER_ID, 80, None) } == 0 {
                    self.flush_pending_dwm_restore_for(hwnd_raw);
                }
            } else {
                self.flush_pending_dwm_restore_for(hwnd_raw);
            }
        }
        requested
    }
}

struct CaptureDib {
    dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u32,
    size: D2D_SIZE_U,
}

impl CaptureDib {
    unsafe fn new(size: D2D_SIZE_U) -> Option<Self> {
        let dc = CreateCompatibleDC(HDC::default());
        if dc.is_invalid() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.width as i32,
                biHeight: -(size.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old_bitmap = SelectObject(dc, bitmap);
        if old_bitmap.is_invalid() || bits.is_null() {
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bitmap);
            return None;
        }
        Some(Self { dc, bitmap, old_bitmap, bits: bits.cast(), size })
    }

    unsafe fn clear(&mut self) {
        self.bits.write_bytes(0, (self.size.width * self.size.height) as usize);
    }

    unsafe fn copy_from(&mut self, source: HDC, crop: RECT) -> bool {
        if crop.right <= crop.left || crop.bottom <= crop.top {
            return false;
        }
        let copied = StretchBlt(
            self.dc, 0, 0, self.size.width as i32, self.size.height as i32, source,
            crop.left, crop.top, crop.right - crop.left, crop.bottom - crop.top, SRCCOPY,
        )
        .as_bool();
        if !GdiFlush().as_bool() || !copied {
            return false;
        }

        let width = self.size.width as usize;
        let height = self.size.height as usize;
        let pixels = std::slice::from_raw_parts(self.bits, width * height);
        // Sample a 16x16 interior grid (ignoring alpha & borders) instead of scanning every pixel.
        let x_start = width / 8;
        let x_end = width - width / 8;
        let y_start = height / 8;
        let y_end = height - height / 8;
        let inner_w = x_end.saturating_sub(x_start);
        let inner_h = y_end.saturating_sub(y_start);
        if inner_w == 0 || inner_h == 0 {
            return false;
        }
        let step_x = (inner_w / 16).max(1);
        let step_y = (inner_h / 16).max(1);
        let mut first = None;
        for y in (y_start..y_end).step_by(step_y) {
            let row = &pixels[y * width..y * width + width];
            for x in (x_start..x_end).step_by(step_x) {
                let rgb = row[x] & 0x00ff_ffff;
                match first {
                    None => first = Some(rgb),
                    Some(prev) if rgb != prev => return true,
                    Some(_) => {}
                }
            }
        }
        false
    }
}

impl Drop for CaptureDib {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.dc, self.old_bitmap);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap);
        }
    }
}

fn crop_for_window_dc(mut crop: RECT, full_w: u32, full_h: u32, clip: RECT) -> RECT {
    let width = i64::from(clip.right);
    let height = i64::from(clip.bottom);
    let full_w = i64::from(full_w);
    let full_h = i64::from(full_h);
    // A DPI-virtualized DC can expose a smaller, proportionally scaled window at (0, 0).
    if clip.left == 0 && clip.top == 0 && width > 0 && height > 0
        && width < full_w && height < full_h
        && (width * full_h - height * full_w).abs() <= full_w + full_h
    {
        let scale = |edge: i32, source, full| ((i64::from(edge) * source + full / 2) / full) as i32;
        crop.left = scale(crop.left, width, full_w);
        crop.right = scale(crop.right, width, full_w);
        crop.top = scale(crop.top, height, full_h);
        crop.bottom = scale(crop.bottom, height, full_h);
    }
    RECT {
        left: crop.left.max(clip.left),
        top: crop.top.max(clip.top),
        right: crop.right.min(clip.right),
        bottom: crop.bottom.min(clip.bottom),
    }
}

fn snapshot_size(width: u32, height: u32) -> Option<D2D_SIZE_U> {
    if width < 8 || height < 8 {
        return None;
    }
    let long = width.max(height);
    let scale = |edge| (u64::from(edge) * u64::from(SNAPSHOT_MAX_EDGE) / u64::from(long)).max(1) as u32;
    Some(D2D_SIZE_U {
        width: if long > SNAPSHOT_MAX_EDGE { scale(width) } else { width },
        height: if long > SNAPSHOT_MAX_EDGE { scale(height) } else { height },
    })
}

unsafe fn create_snapshot_bitmap(
    surf: &DCompSurface,
    size: D2D_SIZE_U,
    bits: *const std::ffi::c_void,
) -> windows::core::Result<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_IGNORE,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
        &surf.dc,
        size,
        Some(bits),
        size.width * 4,
        &props,
    )
}

unsafe fn request_restore_async(hwnd: HWND) -> bool {
    let popup = GetLastActivePopup(hwnd);
    let target = if !popup.0.is_null() { popup } else { hwnd };
    let mut pid = 0;
    GetWindowThreadProcessId(target, Some(&mut pid));
    if pid != 0 {
        let _ = AllowSetForegroundWindow(pid);
    }
    let _ = AllowSetForegroundWindow(ASFW_ANY);
    let posted = ShowWindowAsync(hwnd, SW_RESTORE).as_bool();
    if !popup.0.is_null() && popup != hwnd && IsIconic(popup).as_bool() {
        let _ = ShowWindowAsync(popup, SW_RESTORE);
    }
    let _ = SetForegroundWindow(target);
    posted
}

unsafe fn request_restore(hwnd: HWND) -> bool {
    let fg = GetForegroundWindow();
    if !fg.0.is_null() {
        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        if fg_pid != 0 && fg_pid != std::process::id() {
            return false;
        }
    }
    request_restore_async(hwnd)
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
    dpi_scale: f32,
    dock_bottom: bool,
    restore: bool,
) -> windows::core::Result<()> {
    let sc = dpi_scale.clamp(1.0, 3.0);
    let bmp_sz = unsafe { bmp.GetSize() };
    let bw = bmp_sz.width.max(1.0);
    let bh = bmp_sz.height.max(1.0);

    if alpha <= 0.0 {
        surf.begin_draw(1.0);
        return surf.end_and_present();
    }
    if collapse <= 0.001 {
        let src = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: bw,
            bottom: bh,
        };
        let dst = D2D_RECT_F {
            left: win_f.0,
            top: win_f.1,
            right: win_f.2,
            bottom: win_f.3,
        };
        surf.begin_draw(1.0);
        unsafe {
            surf.dc.DrawBitmap(
                bmp,
                Some(&dst),
                alpha,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                Some(&src),
                None,
            );
        }
        return surf.end_and_present();
    }
    let edge_alpha = 0.14 * alpha * smoothstep(0.0, 0.12, collapse);
    if style == WindowAnimStyle::DockScale {
        let sr = compute_dock_scale_rect(collapse, win_f, icon_f);
        let cur_w = (sr.right - sr.left).max(1.0);
        let cur_h = (sr.bottom - sr.top).max(1.0);
        let detach = smoothstep(0.0, 0.14, collapse);
        let rad = ((2.0 + 8.0 * detach) * sc).min((cur_w.min(cur_h) * 0.18).max(2.0 * sc));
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
                    left: sr.left - 1.0 * sc,
                    top: sr.top - 1.0 * sc,
                    right: sr.right + 1.0 * sc,
                    bottom: sr.bottom + 1.0 * sc,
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
        let bleed = 0.75 * sc;
        let dst = if pushed_layer {
            D2D_RECT_F {
                left: sr.left - bleed,
                top: sr.top - bleed,
                right: sr.right + bleed,
                bottom: sr.bottom + bleed,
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
        if edge_alpha > 0.001 {
            if let Some(ref geo) = round_geo {
                unsafe {
                    surf.brush
                        .SetColor(&Rgba::new(255, 255, 255, edge_alpha).to_d2d());
                    surf.dc.DrawGeometry(geo, &surf.brush, 0.85 * sc, None);
                }
            }
        }
        return surf.end_and_present();
    }

    // Build smooth closed vector silhouette so D2D hardware antialiasing eliminates staircase edges.
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let silhouette = unsafe {
        d2d_factory.CreatePathGeometry().ok().and_then(|geo| {
            if let Ok(sink) = geo.Open() {
                let mut track = |x: f32, y: f32| {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                };
                let (l0, r0, y0) =
                    eval_warp_edges_ex(style, collapse, 0.0, win_f, icon_f, dock_bottom, restore);
                track(l0, y0);
                track(r0, y0);
                sink.BeginFigure(D2D_POINT_2F { x: l0, y: y0 }, D2D1_FIGURE_BEGIN_FILLED);
                for s in 1..=WARP_SILHOUETTE_SAMPLES {
                    let u = s as f32 / WARP_SILHOUETTE_SAMPLES as f32;
                    let (ls, _, ys) =
                        eval_warp_edges_ex(style, collapse, u, win_f, icon_f, dock_bottom, restore);
                    track(ls, ys);
                    sink.AddLine(D2D_POINT_2F { x: ls, y: ys });
                }
                for s in (0..=WARP_SILHOUETTE_SAMPLES).rev() {
                    let u = s as f32 / WARP_SILHOUETTE_SAMPLES as f32;
                    let (_, rs, ys) =
                        eval_warp_edges_ex(style, collapse, u, win_f, icon_f, dock_bottom, restore);
                    track(rs, ys);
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
        let pad = 2.0 * sc;
        let cb_left = if min_x.is_finite() {
            (min_x - pad).clamp(0.0, overlay_w)
        } else {
            0.0
        };
        let cb_top = if min_y.is_finite() {
            (min_y - pad).clamp(0.0, overlay_h)
        } else {
            0.0
        };
        let cb_right = if max_x.is_finite() {
            (max_x + pad).clamp(cb_left, overlay_w)
        } else {
            overlay_w
        };
        let cb_bottom = if max_y.is_finite() {
            (max_y + pad).clamp(cb_top, overlay_h)
        } else {
            overlay_h
        };
        let mut params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F {
                left: cb_left,
                top: cb_top,
                right: cb_right,
                bottom: cb_bottom,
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
        let (l0_d, r0_d, y0_d, l1_d, r1_d, y1_d) = compute_warp_strip_trapezoid_bounds_ex(
            style,
            collapse,
            i,
            WARP_STRIPS,
            win_f,
            icon_f,
            dock_bottom,
            pushed_layer,
            restore,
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
                D2D1_INTERPOLATION_MODE_LINEAR,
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
        if edge_alpha > 0.001 {
            if let Some(ref geo) = silhouette {
                unsafe {
                    surf.brush
                        .SetColor(&Rgba::new(255, 255, 255, edge_alpha).to_d2d());
                    surf.dc.DrawGeometry(geo, &surf.brush, 0.85 * sc, None);
                }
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
            let Ok(bmp) = (unsafe {
                create_snapshot_bitmap(
                    surf,
                    D2D_SIZE_U { width: w, height: h },
                    pixels.as_ptr().cast(),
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
                for restore in [false, true] {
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
                        1.0,
                        true,
                        restore,
                    )
                    .is_err()
                    {
                        surf.shrink_for_hide();
                        return false;
                    }
                }
            }
            surf.shrink_for_hide();
            true
        };
        bmp
    }
}

impl WindowAnimator {
    fn render_frame(&mut self, active: &ActiveAnim, progress: f32) -> bool {
        let Some(surf) = self.warp_surface.as_mut() else {
            return false;
        };
        let (collapse, alpha) = transition_visuals(active.minimize, progress);
        let as_floats = |rc: RECT| (rc.left as f32, rc.top as f32, rc.right as f32, rc.bottom as f32);
        render_warp_frame(
            &self.engine.d2d_factory, surf, &active.bmp, active.style, collapse, alpha,
            as_floats(active.win_local), as_floats(active.icon_local), active.overlay_w,
            active.overlay_h, active.dpi_scale, active.dock_bottom, !active.minimize,
        )
        .is_ok() && !surf.needs_recover_redraw
    }

    fn step(&mut self) {
        let _lock = enter_wndproc_lock(&ANIM_LOCK);
        let Some(mut active) = self.active.take() else {
            return;
        };
        let keep = self.advance_animation(&mut active, Instant::now());
        self.active = Some(active);
        if !keep {
            self.finish_active();
        }
    }

    fn advance_animation(&mut self, active: &mut ActiveAnim, now: Instant) -> bool {
        if !unsafe { IsWindow(active.target).as_bool() } {
            return false;
        }
        if let Some(handoff) = &mut active.restore_handoff {
            // Keep the already presented bitmap in place until the real window can replace it.
            let unminimized = unsafe {
                !IsIconic(active.target).as_bool() && IsWindowVisible(active.target).as_bool()
            };
            let mut is_fg = is_target_foreground(active.target);
            if handoff.should_nudge_activation(now, unminimized, is_fg) {
                handoff.activation_nudged = true;
                force_activate_window(active.target);
                is_fg = is_target_foreground(active.target);
            }
            let ready = unminimized && is_fg;
            if ready {
                handoff.sync_paint(active.target);
            }
            if ready
                && handoff.ready_frames >= 1
                && Self::effective_win_rect(active.target).is_some_and(|rect| {
                    rect.left > -10_000
                        && rect.top > -10_000
                        && !rects_align_tol(rect, active.win_screen, 4)
                })
            {
                return false;
            }
            return !handoff.complete(now, ready);
        }
        let progress = (now.duration_since(active.started).as_secs_f32() * 1000.0
            / active.duration_ms)
            .clamp(0.0, 1.0);
        if active.minimize {
            let frame = if progress < 1.0 {
                progress
            } else if let Some(final_progress) = should_render_final_minimize_frame(
                progress, active.last_rendered_progress, active.final_minimize_frame_shown,
            ) {
                active.final_minimize_frame_shown = true;
                final_progress
            } else {
                return false;
            };
            let rendered = self.render_frame(active, frame);
            if rendered {
                active.last_rendered_progress = frame;
            }
            return rendered;
        }
        let rendered = self.render_frame(active, progress);
        if rendered {
            active.last_rendered_progress = progress;
        }
        if !active.restore_triggered
            && (!rendered || progress >= 1.0
                || (progress >= RESTORE_PRETRIGGER_PROGRESS && unsafe {
                    GetWindowLongPtrW(active.target, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0
                }))
        {
            active.restore_triggered = true;
            self.invalidate_snapshot_for(active.target.0 as isize);
            active.restore_failed = !self.toggle_without_system_animation_inner(active.target, false, true);
            active.restore_requested_at = Some(now);
        }
        if progress < 1.0 && rendered {
            if active.restore_triggered && !active.restore_failed {
                if restore_target_is_ready(active.target) {
                    active.pre_ready_since.get_or_insert(now);
                    active.pre_ready_frames = active.pre_ready_frames.saturating_add(1);
                } else {
                    active.pre_ready_since = None;
                    active.pre_ready_frames = 0;
                }
            }
            return true;
        }

        if active.restore_failed || !rendered {
            return false;
        }
        let mut handoff = RestoreHandoff::new(active.restore_requested_at.unwrap_or(now));
        if restore_target_is_ready(active.target) {
            if let Some(since) = active.pre_ready_since {
                handoff.ready_since = Some(since);
                handoff.ready_frames = active.pre_ready_frames;
            }
            handoff.sync_paint(active.target);
            if handoff.complete(now, true) {
                return false;
            }
        }
        active.restore_handoff = Some(handoff);
        true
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
        let now = Instant::now();
        let done_keys: Vec<isize> = self
            .pending_dwm_restores
            .iter()
            .filter_map(|(&k, p)| {
                let hwnd = HWND(p.hwnd as *mut _);
                let iconic = unsafe {
                    IsWindow(hwnd).as_bool().then(|| IsIconic(hwnd).as_bool())
                };
                p.can_release(now, iconic).then_some(k)
            })
            .collect();
        for k in done_keys {
            self.flush_pending_dwm_restore_for(k);
        }
    }

    pub fn finish_active(&mut self) {
        if let Some(active) = self.active.take() {
            let _lock = enter_wndproc_lock(&ANIM_LOCK);
            let hwnd_raw = active.target.0 as isize;
            if self.pending_dwm_restores.get(&hwnd_raw).is_some_and(|p| p.requested_at.is_none()) {
                self.flush_pending_dwm_restore_for(hwnd_raw);
            }
            unsafe {
                let _ = ShowWindow(self.overlay, SW_HIDE);
                SetTimer(self.overlay, RELEASE_SURFACE_TIMER_ID, 1800, None);
            }
        }
    }
}

fn is_target_foreground(target: HWND) -> bool {
    unsafe {
        hwnd_matches_target_or_owned(GetForegroundWindow(), target)
            || is_window_foreground_or_same_app(target, None, &[])
    }
}

fn restore_target_is_ready(target: HWND) -> bool {
    unsafe {
        !IsIconic(target).as_bool()
            && IsWindowVisible(target).as_bool()
            && is_target_foreground(target)
    }
}

fn should_render_final_minimize_frame(
    progress: f32, last_rendered: f32, already_shown: bool,
) -> Option<f32> {
    (progress >= 1.0 && last_rendered < 0.96 && !already_shown).then_some(0.96)
}

fn transition_visuals(minimize: bool, progress: f32) -> (f32, f32) {
    if minimize {
        return (progress, 1.0 - smoothstep(0.68, 1.0, progress));
    }
    (1.0 - progress, smoothstep(0.0, 0.22, progress))
}


impl Drop for WindowAnimator {
    fn drop(&mut self) {
        self.finish_active();
        self.flush_all_pending_dwm_restores();
        let _lock = enter_wndproc_lock(&ANIM_LOCK);
        let _ = ANIM_PTR.compare_exchange(
            self as *mut Self as isize, 0, Ordering::SeqCst, Ordering::SeqCst,
        );
        self.warp_surface = None;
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
    if msg == WM_ERASEBKGND {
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
        let raw = ANIM_PTR.load(Ordering::Relaxed);
        if raw != 0 {
            let anim = &mut *(raw as *mut WindowAnimator);
            if wparam.0 == RELEASE_SURFACE_TIMER_ID {
                let _ = KillTimer(hwnd, RELEASE_SURFACE_TIMER_ID);
                if !anim.is_animating() {
                    if let Some(surf) = anim.warp_surface.as_mut() {
                        surf.shrink_for_hide();
                    }
                }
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
    fn maximized_snapshot_requires_the_same_monitor_work_area_and_dpi() {
        let monitor = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        let work_area = RECT { bottom: 1040, ..monitor };
        let cached = RestorePlacement {
            normal_frame: RECT { left: -900, top: 100, right: -100, bottom: 700 },
            monitor,
            work_area,
            dpi: 120,
            maximized: true,
        };
        let mut current = cached;
        current.normal_frame.left += 24;
        assert!(cached.matches_for_restore(&current));
        assert!(!cached.matches_for_restore(&RestorePlacement { dpi: 144, ..current }));
        assert!(!cached.matches_for_restore(&RestorePlacement { work_area: monitor, ..current }));
        assert!(!cached.matches_for_restore(&RestorePlacement { monitor: work_area, ..current }));
        assert!(!cached.matches_for_restore(&RestorePlacement { maximized: false, ..current }));

        let normal_cached = RestorePlacement { maximized: false, ..cached };
        let normal_current = RestorePlacement { maximized: false, ..current };
        assert!(normal_cached.matches_for_restore(&normal_cached));
        assert!(!normal_cached.matches_for_restore(&normal_current));
    }

    #[test]
    fn skipped_minimize_tail_gets_one_near_end_frame() {
        assert_eq!(should_render_final_minimize_frame(0.95, 0.90, false), None);
        assert_eq!(should_render_final_minimize_frame(1.0, 0.90, false), Some(0.96));
        assert_eq!(should_render_final_minimize_frame(1.0, 0.96, false), None);
        assert_eq!(should_render_final_minimize_frame(1.0, 0.90, true), None);
    }

    #[test]
    fn system_transition_stays_suppressed_through_the_restore() {
        let requested_at = Instant::now();
        let time = |ms| requested_at + Duration::from_millis(ms);
        let mut pending = PendingDwmRestore {
            hwnd: 1,
            expect_minimized: false,
            requested_at: None,
        };
        assert!(!pending.can_release(time(180), Some(true)));
        assert!(pending.can_release(time(180), None));
        pending.requested_at = Some(requested_at);
        assert!(!pending.can_release(time(40), Some(false)));
        assert!(!pending.can_release(time(259), Some(false)));
        assert!(pending.can_release(time(260), Some(false)));
        assert!(!pending.can_release(time(649), Some(true)));
        assert!(pending.can_release(time(650), Some(true)));
    }

    #[test]
    fn normal_bounds_include_the_work_area_offset_on_the_correct_monitor() {
        let monitor = RECT { left: -1920, top: -1080, right: 0, bottom: 0 };
        let work = RECT { left: -1920, top: -1040, right: 0, bottom: 0 };
        let normal = RECT { left: -1750, top: -1000, right: -550, bottom: -260 };
        let actual = RECT { left: -1750, top: -960, right: -550, bottom: -220 };
        assert_eq!(placement_frame_in_screen(normal, monitor, work, false), actual);
        assert_eq!(placement_frame_in_screen(normal, monitor, work, true), normal);
        assert!(!rects_align(normal, actual));
    }

    #[test]
    fn vertical_edges_approach_the_restore_endpoint_without_reversing() {
        let window = (160.0, 110.0, 1060.0, 850.0);
        for icon in [(20.0, 1010.0, 60.0, 1050.0), (20.0, 0.0, 60.0, 40.0)] {
            for style in [WindowAnimStyle::MacGenie, WindowAnimStyle::MacSuck, WindowAnimStyle::DockScale] {
                let mut previous = [f32::INFINITY; 5];
                for step in 0..=100 {
                    let (collapse, _) = transition_visuals(false, step as f32 / 100.0);
                    for (index, distance) in previous.iter_mut().enumerate() {
                        let u = index as f32 / 4.0;
                        let y = if style == WindowAnimStyle::DockScale {
                            let rect = compute_dock_scale_rect(collapse, window, icon);
                            rect.top + (rect.bottom - rect.top) * u
                        } else {
                            eval_warp_edges_ex(style, collapse, u, window, icon, icon.1 > window.1, true).2
                        };
                        let remaining = (y - (window.1 + (window.3 - window.1) * u)).abs();
                        assert!(remaining <= *distance + 0.001);
                        *distance = remaining;
                    }
                }
                assert!(previous.iter().all(|distance| *distance < 0.001));
            }
        }
    }

    #[test]
    fn newer_foreground_cancels_pending_restore() {
        let local = HWND(1usize as *mut _);
        let remote = HWND(2usize as *mut _);
        let target = HWND(3usize as *mut _);
        let mut route = TransitionForeground { last: local, handed_off: false };

        assert!(route.accepts_change(HWND::default(), false, false));
        assert!(route.accepts_change(local, false, false));
        assert!(!route.accepts_change(remote, false, false));
        assert!(route.accepts_change(target, true, false));
        assert!(!route.accepts_change(local, false, false));
    }

    #[test]
    fn minimize_allows_one_ordinary_handoff_but_yields_to_remote_foreground() {
        let target = HWND(1usize as *mut _);
        let next_app = HWND(2usize as *mut _);
        let remote = HWND(3usize as *mut _);
        let mut route = TransitionForeground { last: target, handed_off: false };

        assert!(!route.accepts_change(remote, false, false));
        assert!(route.accepts_change(next_app, false, true));
        assert!(route.accepts_change(next_app, false, true));
        assert!(!route.accepts_change(remote, false, false));
        assert!(!route.accepts_change(HWND(4usize as *mut _), false, true));
    }

    #[test]
    fn restore_reaches_window_bounds_at_full_opacity() {
        assert_eq!(transition_visuals(false, 0.0), (1.0, 0.0));
        assert_eq!(transition_visuals(false, 0.75), (0.25, 1.0));
        assert_eq!(transition_visuals(false, 1.0), (0.0, 1.0));
        assert_eq!(transition_visuals(true, 1.0), (1.0, 0.0));
    }

    #[test]
    fn mac_genie_restore_keeps_moving_through_tail_and_unpinches_before_pretrigger() {
        let window = (160.0, 110.0, 1060.0, 850.0);
        let icon = (20.0, 1010.0, 60.0, 1050.0);
        let win_w = window.2 - window.0;

        // At progress = 0.80 (collapse = 0.20), vertical edges must still be advancing smoothly.
        let (collapse_80, _) = transition_visuals(false, 0.80);
        let (_, _, top_80) = eval_warp_edges_ex(WindowAnimStyle::MacGenie, collapse_80, 0.0, window, icon, true, true);
        let (_, _, bot_80) = eval_warp_edges_ex(WindowAnimStyle::MacGenie, collapse_80, 1.0, window, icon, true, true);
        assert!((top_80 - window.1).abs() > 0.02 * (icon.1 - window.1).abs());
        assert!((bot_80 - window.3).abs() > 0.02 * (icon.3 - window.3).abs());

        // By RESTORE_PRETRIGGER_PROGRESS (0.94), bottom funnel edges must be < 1% away from full width.
        let (collapse_94, _) = transition_visuals(false, RESTORE_PRETRIGGER_PROGRESS);
        let (bot_l, bot_r, _) = eval_warp_edges_ex(WindowAnimStyle::MacGenie, collapse_94, 1.0, window, icon, true, true);
        assert!((bot_l - window.0).abs() < 0.01 * win_w);
        assert!((bot_r - window.2).abs() < 0.01 * win_w);

        // Mid-transition preserves authentic Genie funnel (bottom narrower than top for bottom dock).
        let (top_mid_l, top_mid_r, _) = eval_warp_edges_ex(WindowAnimStyle::MacGenie, 0.5, 0.0, window, icon, true, true);
        let (bot_mid_l, bot_mid_r, _) = eval_warp_edges_ex(WindowAnimStyle::MacGenie, 0.5, 1.0, window, icon, true, true);
        assert!(bot_mid_r - bot_mid_l < top_mid_r - top_mid_l);
    }

    #[test]
    fn restore_handoff_waits_for_a_stable_window_and_has_a_deadline() {
        let requested_at = Instant::now();
        let time = |ms| requested_at + Duration::from_millis(ms);
        let mut handoff = RestoreHandoff::new(requested_at);
        // Activation nudge fires only after 8ms when unminimized but not yet foreground, and only once.
        assert!(!handoff.should_nudge_activation(time(7), true, false));
        assert!(!handoff.should_nudge_activation(time(8), false, false));
        assert!(!handoff.should_nudge_activation(time(8), true, true));
        assert!(handoff.should_nudge_activation(time(8), true, false));
        handoff.activation_nudged = true;
        assert!(!handoff.should_nudge_activation(time(20), true, false));

        // High-refresh ready ticks before RESTORE_HANDOFF_SETTLE (8ms) stay open.
        assert!(!handoff.complete(time(4), false));
        assert!(!handoff.complete(time(8), true));
        assert!(!handoff.complete(time(12), true));
        assert!(!handoff.complete(time(15), true));
        // Dropping readiness resets the settle timer.
        assert!(!handoff.complete(time(16), false));
        assert!(!handoff.complete(time(20), true));
        assert!(!handoff.complete(time(27), true));
        assert!(handoff.complete(time(28), true));

        let mut stalled = RestoreHandoff::new(requested_at);
        assert!(!stalled.complete(time(139), false));
        assert!(stalled.complete(time(140), false));
    }

    #[test]
    fn snapshot_size_bounds_4k_and_portrait_uploads() {
        for (source, expected) in [
            ((3840, 2160), (1600, 900)),
            ((2160, 3840), (900, 1600)),
            ((1280, 720), (1280, 720)),
        ] {
            let size = snapshot_size(source.0, source.1).unwrap();
            assert_eq!((size.width, size.height), expected);
        }
        assert!(snapshot_size(1, 1).is_none());
    }

    #[test]
    fn window_dc_crop_scales_for_virtualized_dpi_and_stays_inside_the_clip() {
        let crop = RECT { left: 12, top: 12, right: 1188, bottom: 788 };
        let virtualized = RECT { left: 0, top: 0, right: 800, bottom: 533 };
        assert_eq!(
            crop_for_window_dc(crop, 1200, 800, virtualized),
            RECT { left: 8, top: 8, right: 792, bottom: 525 },
        );

        let clipped = RECT { left: 100, top: 0, right: 1200, bottom: 760 };
        assert_eq!(
            crop_for_window_dc(crop, 1200, 800, clipped),
            RECT { left: 100, top: 12, right: 1188, bottom: 760 },
        );
    }

    #[test]
    fn animation_rendering_and_interruption_on_a_private_desktop() {
        use windows::core::HSTRING;
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        use windows::Win32::System::StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, SetThreadDesktop, DESKTOP_CONTROL_FLAGS,
            DESKTOP_CREATEWINDOW, DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, HDESK,
        };

        let desktop = unsafe {
            CreateDesktopW(
                &HSTRING::from(format!("BattenWindowAnimation-{}", std::process::id())),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                DESKTOP_READOBJECTS.0 | DESKTOP_CREATEWINDOW.0 | DESKTOP_WRITEOBJECTS.0,
                None,
            )
        }
        .unwrap();
        let handle = desktop.0 as usize;
        let result = std::thread::spawn(move || {
            unsafe {
                SetThreadDesktop(HDESK(handle as *mut _)).unwrap();
                CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            }
            {
                let engine = Arc::new(RenderEngine::new().unwrap());
                assert!(WindowAnimator::self_test_render_styles(&engine));
                check_restore_interruption(engine);
            }
            unsafe { CoUninitialize() };
        })
        .join();
        unsafe { CloseDesktop(desktop).unwrap() };
        result.unwrap();
    }

    fn check_restore_interruption(engine: Arc<RenderEngine>) {
        use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE};

        struct TestWindow(HWND);

        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }

        let create_window = || unsafe {
            let hwnd = CreateWindowExW(
                Default::default(), windows::core::w!("STATIC"), PCWSTR::null(), WS_POPUP,
                50, 50, 200, 150, None, None, GetModuleHandleW(PCWSTR::null()).unwrap(), None,
            )
            .unwrap();
            TestWindow(hwnd)
        };
        let windows = [create_window(), create_window(), create_window()];
        let [source, target, newer] = windows.each_ref().map(|window| window.0);
        unsafe {
            let _ = ShowWindow(target, SW_SHOWNOACTIVATE);
        }
        let placement = RestorePlacement::for_snapshot(target).unwrap();
        let win = WindowAnimator::effective_win_rect(target).unwrap();
        unsafe {
            let _ = ShowWindow(target, SW_SHOWMINNOACTIVE);
        }
        assert!(unsafe { IsIconic(target).as_bool() });
        assert_eq!(RestorePlacement::read(target), Some(placement));

        let mut animator = WindowAnimator::new(engine).unwrap();
        let style = WindowAnimStyle::DockScale;
        let icon = RECT { left: 60, top: 240, right: 100, bottom: 280 };
        assert!(!animator.start_custom_animation(target, false, style, icon, source));

        let surf = animator.warp_surface.as_ref().unwrap();
        let size = D2D_SIZE_U { width: 200, height: 150 };
        let pixels = vec![0x0011_2233u32; (size.width * size.height) as usize];
        let bitmap = unsafe { create_snapshot_bitmap(surf, size, pixels.as_ptr().cast()) }.unwrap();
        animator.store_snapshot(target.0 as isize, bitmap, win, surf.device_generation, placement);
        assert!(animator.start_custom_animation(target, false, style, icon, source));
        assert!(animator.is_pending_restore(target));
        assert!(unsafe { IsWindowVisible(animator.overlay).as_bool() });
        assert!(animator.pending_dwm_restores[&(target.0 as isize)].requested_at.is_none());

        check_rapid_toggle_reuses_dwm_guard(&mut animator, target, style, icon, source);
        animator.observe_foreground(newer, |_| true);
        assert!(!animator.step_frame());
        assert!(!unsafe { IsWindowVisible(animator.overlay).as_bool() });
        assert!(unsafe { IsIconic(target).as_bool() });
        assert!(!animator.pending_dwm_restores.contains_key(&(target.0 as isize)));

        // A subsequent click can reuse the snapshot, and a second click cancels the pending restore.
        assert!(animator.start_custom_animation(target, false, style, icon, newer));
        assert!(animator.is_pending_restore(target));
        animator.finish_active();
        assert!(!animator.is_animating());
        assert!(unsafe { IsIconic(target).as_bool() });

        let mut moved = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        unsafe { GetWindowPlacement(target, &mut moved).unwrap() };
        moved.rcNormalPosition.top += 32;
        moved.rcNormalPosition.bottom += 32;
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetWindowPlacement(target, &moved).unwrap();
        }
        assert!(unsafe { IsIconic(target).as_bool() });
        assert!(!animator.start_custom_animation(target, false, style, icon, newer));
        assert!(!unsafe { IsWindowVisible(animator.overlay).as_bool() });
        let target_raw = target.0 as isize;
        assert!(animator.prepare_without_system_animation(target, true));
        animator.pending_dwm_restores.get_mut(&target_raw).unwrap().requested_at = Some(Instant::now());
        animator.animate_toggle(target, false, style, icon, newer);
        assert!(!animator.is_animating());
        assert!(!animator.pending_dwm_restores.contains_key(&target_raw));
    }

    fn check_rapid_toggle_reuses_dwm_guard(
        animator: &mut WindowAnimator, target: HWND, style: WindowAnimStyle, icon: RECT, source: HWND,
    ) {
        let key = target.0 as isize;
        // Model an iconic target with its minimize overlay still on screen.
        animator.active.as_mut().unwrap().minimize = true;
        let entry = animator.pending_dwm_restores.get_mut(&key).unwrap();
        entry.expect_minimized = true;
        entry.requested_at = Some(Instant::now());
        // Mark the existing record to detect a flush followed by reinsertion.
        entry.hwnd = 0;
        animator.animate_toggle(target, false, style, icon, source);
        let entry = animator.pending_dwm_restores.get_mut(&key).unwrap();
        let preserved = entry.hwnd == 0;
        entry.hwnd = key;
        assert!(preserved);
        assert!(!entry.expect_minimized && entry.requested_at.is_none());
        assert!(animator.is_pending_restore(target));
    }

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
