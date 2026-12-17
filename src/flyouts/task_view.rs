use std::collections::HashSet;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute,
    DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_CLOAK, DWMWA_EXCLUDED_FROM_PEEK,
    DWMWA_TRANSITIONS_FORCEDISABLED, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DELETE, VK_DOWN,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetForegroundWindow,
    GetWindowRect, KillTimer, LoadCursorW, PostMessageW, RegisterClassW, SetCursor, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, CREATESTRUCTW, GWLP_USERDATA, HTCLIENT,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SW_HIDE, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::config::{BackdropMaterial, Config};
use crate::i18n::{strings, Lang};
use crate::native::{
    apply_window_material, close_current_virtual_desktop, create_virtual_desktop,
    enter_wndproc_lock, enumerate_monitors, force_activate_window,
    is_window_on_current_virtual_desktop, move_window_to_virtual_desktop, query_virtual_desktops,
    switch_virtual_desktop_steps, to_wide, try_enter_wndproc_lock, MonitorDesc, VirtualDesktopInfo,
};
use crate::render::motion::Spring;
use crate::render::{
    draw_bitmap, draw_soft_shadow, draw_text, draw_text_clipped, fill_round_rect,
    stroke_round_rect, DCompSurface, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::taskbar::{close_hwnd, enumerate_live_windows, IconCache, LiveWindow};

pub const WM_APP_TASK_VIEW_SYNC: u32 = WM_APP + 31;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TV_REFRESH_TIMER: usize = 7301;
const TV_NEW_DESKTOP_MOVE_TIMER: usize = 7302;
const TV_ANIM_TIMER: usize = 7303;
const TV_CLASS_NAME: &str = "BattenTaskView";

#[derive(Clone)]
pub struct TaskViewContextRequest {
    pub hwnd: isize,
    pub title: String,
    pub exe_path: String,
    pub anchor: POINT,
    pub mon: MonitorDesc,
    pub desktops: Vec<VirtualDesktopInfo>,
    pub monitors: Vec<MonitorDesc>,
}

#[derive(Clone)]
struct WindowCard {
    win: LiveWindow,
    aspect: f32,
    src_size: Option<(i32, i32)>,
    card_rect: HitRect,
    close_rect: HitRect,
    thumb_rect: HitRect,
    thumb_handle: isize,
}

#[derive(Clone)]
struct DesktopCard {
    info: VirtualDesktopInfo,
    card_rect: HitRect,
    close_rect: Option<HitRect>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    WindowCard(usize),
    WindowClose(usize),
    DesktopCard(usize),
    DesktopClose(usize),
    NewDesktop,
}

static TASK_VIEW_PTR: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

struct TaskViewPane {
    hwnd: HWND,
    surface: DCompSurface,
    surface_gen: u64,
    mon: MonitorDesc,
    scale: f32,
    w_log: f32,
    h_log: f32,
    icons: IconCache,
    wallpaper_bmp: Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap>,
    wallpaper_gen: u64,
    cards: Vec<WindowCard>,
    desktops: Vec<DesktopCard>,
    cur_desktop_idx: usize,
    new_desktop_rect: HitRect,
    hovered: Option<HoverTarget>,
    mouse_leave_tracked: bool,
    selected_idx: Option<usize>,
    scroll_y: f32,
    max_scroll: f32,
}

impl TaskViewPane {
    fn new(
        engine: &RenderEngine,
        mon: &MonitorDesc,
        pane_idx: usize,
    ) -> Option<Self> {
        unsafe {
            let cls = to_wide(TV_CLASS_NAME);
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(task_view_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let title = to_wide("TaskView");
            let wa = mon.work_area();
            let w_px = (wa.right - wa.left).max(1);
            let h_px = (wa.bottom - wa.top).max(1);
            let ud = (pane_idx + 1) as *const std::ffi::c_void;
            struct HwndGuard(HWND);
            impl Drop for HwndGuard {
                fn drop(&mut self) {
                    if !self.0.0.is_null() {
                        unsafe {
                            let _ = DestroyWindow(self.0);
                        }
                    }
                }
            }
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                wa.left,
                wa.top,
                w_px,
                h_px,
                None,
                None,
                hinst,
                Some(ud),
            )
            .ok()?;
            let mut hwnd_guard = HwndGuard(hwnd);
            let excl_peek: BOOL = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_EXCLUDED_FROM_PEEK,
                &excl_peek as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            let disable_trans: BOOL = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                &disable_trans as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            let surface = DCompSurface::new_popup(engine, hwnd, 1, 1).ok()?;
            hwnd_guard.0 = HWND::default();
            apply_window_material(hwnd, true, BackdropMaterial::Solid, false);
            let _ = ShowWindow(hwnd, SW_HIDE);
            let scale = mon.scale().max(1.0);
            Some(Self {
                hwnd,
                surface,
                surface_gen: 0,
                mon: mon.clone(),
                scale,
                w_log: w_px as f32 / scale,
                h_log: h_px as f32 / scale,
                icons: IconCache::new(),
                wallpaper_bmp: None,
                wallpaper_gen: 0,
                cards: Vec::new(),
                desktops: Vec::new(),
                cur_desktop_idx: 0,
                new_desktop_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                hovered: None,
                mouse_leave_tracked: false,
                selected_idx: None,
                scroll_y: 0.0,
                max_scroll: 0.0,
            })
        }
    }

    fn unregister_thumbs(&mut self) {
        unsafe {
            for c in &mut self.cards {
                if c.thumb_handle != 0 {
                    let _ = DwmUnregisterThumbnail(c.thumb_handle);
                    c.thumb_handle = 0;
                }
            }
        }
    }

    fn hit_test(&self, lx: f32, ly: f32) -> Option<HoverTarget> {
        let strip_h = 136.0f32;
        let top_clip = 40.0f32;
        let bot_clip = (self.h_log - strip_h - 6.0).max(top_clip + 1.0);
        if ly >= top_clip && ly <= bot_clip {
            for (i, c) in self.cards.iter().enumerate() {
                if c.close_rect.contains(lx, ly) {
                    return Some(HoverTarget::WindowClose(i));
                }
                if c.card_rect.contains(lx, ly) {
                    return Some(HoverTarget::WindowCard(i));
                }
            }
        }
        for (i, d) in self.desktops.iter().enumerate() {
            if let Some(cr) = d.close_rect {
                if cr.contains(lx, ly) {
                    return Some(HoverTarget::DesktopClose(i));
                }
            }
            if d.card_rect.contains(lx, ly) {
                return Some(HoverTarget::DesktopCard(i));
            }
        }
        if self.new_desktop_rect.contains(lx, ly) {
            return Some(HoverTarget::NewDesktop);
        }
        None
    }

    fn hit_desktop_drop(&self, lx: f32, ly: f32) -> Option<HoverTarget> {
        for (i, d) in self.desktops.iter().enumerate() {
            if d.card_rect.contains(lx, ly) {
                return Some(HoverTarget::DesktopCard(i));
            }
        }
        if self.new_desktop_rect.contains(lx, ly) {
            return Some(HoverTarget::NewDesktop);
        }
        None
    }

    fn sync_thumbnails(&self, visible: bool) {
        self.sync_thumbnails_transformed(visible, 1.0, 0.0);
    }

    fn sync_thumbnails_transformed(&self, visible: bool, scale: f32, dy_px: f32) {
        if !visible {
            return;
        }
        let sc = self.scale.max(1.0);
        let top_limit_px = (40.0 * sc).round() as i32;
        let bot_limit_px = ((self.h_log - 142.0) * sc).round() as i32;
        let transformed = (scale - 1.0).abs() > 1e-4 || dy_px.abs() > 0.25;
        let tx = self.surface.width as f32 * 0.5 * (1.0 - scale);
        let ty = self.surface.height as f32 * 0.5 * (1.0 - scale) + dy_px;
        let map_x = |x: i32| (x as f32 * scale + tx).round() as i32;
        let map_y = |y: i32| (y as f32 * scale + ty).round() as i32;
        for c in &self.cards {
            if c.thumb_handle == 0 {
                continue;
            }
            let r = c.thumb_rect;
            let dst_x = (r.x * sc).round() as i32;
            let dst_y = (r.y * sc).round() as i32;
            let dst_w = (r.w * sc).round().max(1.0) as i32;
            let dst_h = (r.h * sc).round().max(1.0) as i32;

            let in_view = dst_y + dst_h > top_limit_px && dst_y < bot_limit_px;
            if !in_view {
                unsafe {
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_VISIBLE,
                        fVisible: BOOL(0),
                        ..Default::default()
                    };
                    let _ = DwmUpdateThumbnailProperties(c.thumb_handle, &props);
                }
                continue;
            }

            let mut fit_rc = match c.src_size {
                Some((src_cx, src_cy)) if src_cx > 0 && src_cy > 0 => {
                    let sx = dst_w as f32 / src_cx as f32;
                    let sy = dst_h as f32 / src_cy as f32;
                    let s = sx.min(sy).min(1.5);
                    let fw = (src_cx as f32 * s).round().max(1.0) as i32;
                    let fh = (src_cy as f32 * s).round().max(1.0) as i32;
                    let ox = dst_x + (dst_w - fw) / 2;
                    let oy = dst_y + (dst_h - fh) / 2;
                    RECT {
                        left: ox,
                        top: oy,
                        right: ox + fw,
                        bottom: oy + fh,
                    }
                }
                _ => RECT {
                    left: dst_x,
                    top: dst_y,
                    right: dst_x + dst_w,
                    bottom: dst_y + dst_h,
                },
            };
            if transformed {
                fit_rc = RECT {
                    left: map_x(fit_rc.left),
                    top: map_y(fit_rc.top).max(map_y(top_limit_px)),
                    right: map_x(fit_rc.right),
                    bottom: map_y(fit_rc.bottom).min(map_y(bot_limit_px)),
                };
            } else {
                fit_rc.top = fit_rc.top.max(top_limit_px);
                fit_rc.bottom = fit_rc.bottom.min(bot_limit_px);
            }

            if fit_rc.bottom <= fit_rc.top + 8 {
                unsafe {
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_VISIBLE,
                        fVisible: BOOL(0),
                        ..Default::default()
                    };
                    let _ = DwmUpdateThumbnailProperties(c.thumb_handle, &props);
                }
                continue;
            }

            unsafe {
                let props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION
                        | DWM_TNP_OPACITY
                        | DWM_TNP_VISIBLE
                        | DWM_TNP_SOURCECLIENTAREAONLY,
                    rcDestination: fit_rc,
                    opacity: 255,
                    fVisible: BOOL(1),
                    fSourceClientAreaOnly: BOOL(0),
                    ..Default::default()
                };
                let _ = DwmUpdateThumbnailProperties(c.thumb_handle, &props);
            }
        }
    }

    fn relayout_cards(&mut self) {
        let aspects: Vec<f32> = self.cards.iter().map(|c| c.aspect).collect();
        let (max_scroll, rects) =
            compute_proportional_card_rects(&aspects, self.w_log, self.h_log, &mut self.scroll_y);
        self.max_scroll = max_scroll;
        for (c, (card_rect, close_rect, thumb_rect)) in self.cards.iter_mut().zip(rects) {
            c.card_rect = card_rect;
            c.close_rect = close_rect;
            c.thumb_rect = thumb_rect;
        }
    }
}

impl Drop for TaskViewPane {
    fn drop(&mut self) {
        self.unregister_thumbs();
        self.surface.detach_for_destroy();
        unsafe {
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

pub(crate) fn compute_proportional_card_rects(
    aspects: &[f32],
    w_log: f32,
    h_log: f32,
    scroll_y: &mut f32,
) -> (f32, Vec<(HitRect, HitRect, HitRect)>) {
    let n = aspects.len();
    let mut out = Vec::with_capacity(n);
    if n == 0 {
        *scroll_y = 0.0;
        return (0.0, out);
    }
    let pad_x = 44.0f32;
    let top_y = 46.0f32;
    let strip_h = 136.0f32;
    let bot_y = (h_log - strip_h - 14.0).max(top_y + 120.0);
    let avail_w = (w_log - pad_x * 2.0).max(240.0);
    let avail_h = (bot_y - top_y).max(120.0);
    let gap = 20.0f32;
    let header_h = 30.0f32;

    let target_thumb_h = match n {
        1 => (avail_h * 0.62).clamp(180.0, 360.0),
        2 => (avail_h * 0.52).clamp(165.0, 300.0),
        3..=6 => (avail_h * 0.36).clamp(140.0, 235.0),
        _ => (avail_h * 0.28).clamp(124.0, 195.0),
    };

    let raw_sizes: Vec<(f32, f32)> = aspects
        .iter()
        .map(|&asp| {
            let a = asp.clamp(0.65, 2.25);
            let tw = (target_thumb_h * a).clamp(170.0, avail_w * 0.48);
            let cw = tw + 16.0;
            let ch = target_thumb_h + header_h + 10.0;
            (cw, ch)
        })
        .collect();

    let mut rows: Vec<Vec<(usize, f32, f32)>> = Vec::new();
    let mut cur_row: Vec<(usize, f32, f32)> = Vec::new();
    let mut cur_w = 0.0f32;
    for (idx, (cw, ch)) in raw_sizes.into_iter().enumerate() {
        let extra = if cur_row.is_empty() { cw } else { gap + cw };
        if !cur_row.is_empty() && cur_w + extra > avail_w {
            rows.push(std::mem::take(&mut cur_row));
            cur_w = 0.0;
        }
        cur_w += if cur_row.is_empty() { cw } else { gap + cw };
        cur_row.push((idx, cw, ch));
    }
    if !cur_row.is_empty() {
        rows.push(cur_row);
    }

    let row_gap = 20.0f32;
    let row_heights: Vec<f32> = rows
        .iter()
        .map(|r| r.iter().map(|(_, _, ch)| *ch).fold(0.0f32, f32::max))
        .collect();
    let total_grid_h: f32 =
        row_heights.iter().sum::<f32>() + (rows.len().saturating_sub(1) as f32) * row_gap;
    let max_scroll = (total_grid_h - avail_h).max(0.0);
    *scroll_y = (*scroll_y).clamp(0.0, max_scroll);

    let mut y_cur = if total_grid_h < avail_h {
        top_y + (avail_h - total_grid_h) * 0.42 - *scroll_y
    } else {
        top_y - *scroll_y
    };

    out.resize(
        n,
        (
            HitRect::new(0.0, 0.0, 0.0, 0.0),
            HitRect::new(0.0, 0.0, 0.0, 0.0),
            HitRect::new(0.0, 0.0, 0.0, 0.0),
        ),
    );
    for (ri, row) in rows.iter().enumerate() {
        let row_w: f32 =
            row.iter().map(|(_, w, _)| *w).sum::<f32>() + (row.len().saturating_sub(1) as f32) * gap;
        let mut cx = pad_x + (avail_w - row_w) * 0.5;
        let rh = row_heights[ri];
        for &(idx, cw, ch) in row {
            let cy = y_cur + (rh - ch) * 0.5;
            let card_rect = HitRect::new(cx, cy, cw, ch);
            let close_rect = HitRect::new(cx + cw - 30.0, cy + 4.0, 24.0, 22.0);
            let thumb_rect = HitRect::new(cx + 8.0, cy + header_h + 2.0, cw - 16.0, (ch - header_h - 10.0).max(40.0));
            out[idx] = (card_rect, close_rect, thumb_rect);
            cx += cw + gap;
        }
        y_cur += rh + row_gap;
    }
    (max_scroll, out)
}

pub(crate) fn partition_windows_by_monitor(
    wins: Vec<LiveWindow>,
    monitors: &[MonitorDesc],
) -> Vec<Vec<LiveWindow>> {
    let mut out: Vec<Vec<LiveWindow>> = vec![Vec::new(); monitors.len()];
    if monitors.is_empty() {
        return out;
    }
    let primary_idx = monitors.iter().position(|m| m.is_primary).unwrap_or(0);
    for w in wins {
        let idx = monitors
            .iter()
            .position(|m| m.handle == w.monitor_handle)
            .unwrap_or(primary_idx);
        out[idx].push(w);
    }
    out
}

pub(crate) fn should_hide_task_view_on_deactivate(
    activating_hwnd: isize,
    pane_hwnds: &[isize],
    allowed_menu_hwnd: isize,
) -> bool {
    if activating_hwnd != 0 {
        if pane_hwnds.contains(&activating_hwnd) || activating_hwnd == allowed_menu_hwnd {
            return false;
        }
    }
    true
}

fn aspect_and_src_size_for_window(hwnd: HWND, thumb_handle: isize) -> (f32, Option<(i32, i32)>) {
    unsafe {
        if thumb_handle != 0 {
            if let Ok(sz) = DwmQueryThumbnailSourceSize(thumb_handle) {
                if sz.cx > 0 && sz.cy > 0 {
                    return (
                        (sz.cx as f32 / sz.cy as f32).clamp(0.65, 2.25),
                        Some((sz.cx, sz.cy)),
                    );
                }
            }
        }
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_ok() {
            let w = (rc.right - rc.left) as f32;
            let h = (rc.bottom - rc.top) as f32;
            if w > 10.0 && h > 10.0 {
                return ((w / h).clamp(0.65, 2.25), None);
            }
        }
    }
    (16.0 / 10.0, None)
}

pub struct TaskViewFlyout {
    engine: std::sync::Arc<RenderEngine>,
    notify_hwnd: HWND,
    allowed_menu_hwnd: HWND,
    pub visible: bool,
    pub last_deactivated_at: Option<Instant>,
    panes: Vec<TaskViewPane>,
    entry_spring: Spring,
    last_entry_tick: Instant,
    vsync_driven: bool,
    last_cfg: Config,
    last_mat_sig: Option<(bool, BackdropMaterial)>,
    drag_source: Option<(usize, usize)>,
    drag_start_px: POINT,
    drag_cur_log: (f32, f32),
    drag_active: bool,
    drag_drop_target: Option<HoverTarget>,
    pending_new_desktop_hwnd: Option<isize>,
    pending_menu: Option<TaskViewContextRequest>,
}

impl TaskViewFlyout {
    pub fn new(engine: std::sync::Arc<RenderEngine>, notify_hwnd: HWND) -> Option<Self> {
        Some(Self {
            engine,
            notify_hwnd,
            allowed_menu_hwnd: HWND::default(),
            visible: false,
            last_deactivated_at: None,
            panes: Vec::new(),
            entry_spring: Spring::new(1.0, 0.22, 0.0),
            last_entry_tick: Instant::now(),
            vsync_driven: false,
            last_cfg: Config::default(),
            last_mat_sig: None,
            drag_source: None,
            drag_start_px: POINT::default(),
            drag_cur_log: (0.0, 0.0),
            drag_active: false,
            drag_drop_target: None,
            pending_new_desktop_hwnd: None,
            pending_menu: None,
        })
    }

    fn bind_ptr(&mut self) {
        TASK_VIEW_PTR.store(self as *mut Self as isize, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn set_allowed_menu_hwnd(&mut self, hwnd: HWND) {
        self.allowed_menu_hwnd = hwnd;
    }

    pub fn take_pending_menu(&mut self) -> Option<TaskViewContextRequest> {
        self.pending_menu.take()
    }

    pub fn owns_hwnd(&self, hwnd: HWND) -> bool {
        !hwnd.0.is_null() && self.panes.iter().any(|p| p.hwnd == hwnd)
    }

    pub fn cursor_inside_any_pane(&self) -> bool {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt).is_err() } {
            return false;
        }
        self.panes.iter().any(|p| {
            let mut rc = RECT::default();
            unsafe {
                !p.hwnd.0.is_null()
                    && GetWindowRect(p.hwnd, &mut rc).is_ok()
                    && pt.x >= rc.left
                    && pt.x < rc.right
                    && pt.y >= rc.top
                    && pt.y < rc.bottom
            }
        })
    }

    fn ensure_panes_match_monitors(&mut self) {
        let mons = enumerate_monitors();
        if mons.is_empty() {
            return;
        }
        let same = self.panes.len() == mons.len()
            && self
                .panes
                .iter()
                .zip(mons.iter())
                .all(|(p, m)| p.mon.handle == m.handle && p.mon.bounds == m.bounds && p.mon.dpi == m.dpi);
        if same {
            return;
        }
        self.panes.clear();
        for (i, mon) in mons.iter().enumerate() {
            if let Some(p) = TaskViewPane::new(&self.engine, mon, i) {
                self.panes.push(p);
            }
        }
        self.last_mat_sig = None;
    }

    pub fn toggle(&mut self, cfg: &Config, mon: &MonitorDesc) {
        let debounce = std::time::Duration::from_millis(320);
        if self.visible {
            self.hide();
            return;
        }
        if crate::flyouts::was_recently_deactivated(self.last_deactivated_at, debounce) {
            self.last_deactivated_at = None;
            return;
        }
        self.show(cfg, mon);
    }

    pub fn show(&mut self, cfg: &Config, active_mon: &MonitorDesc) {
        self.bind_ptr();
        self.last_deactivated_at = None;
        self.last_cfg = cfg.clone();
        self.drag_source = None;
        self.drag_active = false;
        self.drag_drop_target = None;
        self.pending_menu = None;
        self.ensure_panes_match_monitors();

        let dark = cfg.is_dark();
        let mat_sig = (dark, BackdropMaterial::Solid);
        let apply_mat = self.last_mat_sig != Some(mat_sig);

        for (pi, pane) in self.panes.iter_mut().enumerate() {
            unsafe {
                SetWindowLongPtrW(pane.hwnd, GWLP_USERDATA, (pi + 1) as isize);
            }
            let wa = pane.mon.work_area();
            let w_px = (wa.right - wa.left).max(1);
            let mut h_px = (wa.bottom - wa.top).max(1);
            if wa == pane.mon.bounds && h_px > 2 {
                h_px -= 1;
            }
            pane.scale = pane.mon.scale().max(1.0);
            pane.w_log = w_px as f32 / pane.scale;
            pane.h_log = h_px as f32 / pane.scale;
            pane.hovered = None;
            pane.scroll_y = 0.0;
            if apply_mat {
                apply_window_material(pane.hwnd, dark, BackdropMaterial::Solid, false);
            }
            let _ = pane.surface.resize(w_px, h_px);
        }
        self.last_mat_sig = Some(mat_sig);

        self.rebuild_snapshot(cfg);
        if cfg.animations_enabled {
            self.entry_spring.snap(0.97);
            self.entry_spring.set_target(1.0);
            self.last_entry_tick = Instant::now();
        } else {
            self.entry_spring.snap(1.0);
        }
        self.apply_entry_transforms(false);
        self.render_all(cfg);

        let active_pane_idx = self
            .panes
            .iter()
            .position(|p| p.mon.handle == active_mon.handle)
            .unwrap_or(0);

        struct PaneCloakGuard(Vec<HWND>);
        impl PaneCloakGuard {
            fn cloak(hwnds: Vec<HWND>) -> Self {
                let on: BOOL = BOOL::from(true);
                for &hwnd in &hwnds {
                    unsafe {
                        let _ = DwmSetWindowAttribute(
                            hwnd,
                            DWMWA_CLOAK,
                            &on as *const _ as *const _,
                            std::mem::size_of::<BOOL>() as u32,
                        );
                    }
                }
                Self(hwnds)
            }
        }
        impl Drop for PaneCloakGuard {
            fn drop(&mut self) {
                let off: BOOL = BOOL::from(false);
                for &hwnd in &self.0 {
                    unsafe {
                        let _ = DwmSetWindowAttribute(
                            hwnd,
                            DWMWA_CLOAK,
                            &off as *const _ as *const _,
                            std::mem::size_of::<BOOL>() as u32,
                        );
                    }
                }
            }
        }

        let dwm_on = crate::native::is_dwm_composition_enabled();
        let cloak_guard = dwm_on.then(|| {
            PaneCloakGuard::cloak(self.panes.iter().map(|p| p.hwnd).collect())
        });

        {
            let _lock = enter_wndproc_lock(&TASK_VIEW_LOCK);
            for (pi, pane) in self.panes.iter().enumerate() {
                let wa = pane.mon.work_area();
                let w_px = (wa.right - wa.left).max(1);
                let mut h_px = (wa.bottom - wa.top).max(1);
                if wa == pane.mon.bounds && h_px > 2 {
                    h_px -= 1;
                }
                let mut flags = SET_WINDOW_POS_FLAGS(0) | SWP_SHOWWINDOW;
                if pi != active_pane_idx {
                    flags |= SWP_NOACTIVATE;
                }
                unsafe {
                    let _ = SetWindowPos(pane.hwnd, HWND_TOPMOST, wa.left, wa.top, w_px, h_px, flags);
                }
            }
            if let Some(active_pane) = self.panes.get(active_pane_idx) {
                force_activate_window(active_pane.hwnd);
            }
        }

        self.visible = true;
        self.sync_all_thumbnails();
        if dwm_on {
            unsafe {
                let _ = DwmFlush();
            }
        }
        drop(cloak_guard);
        if self.is_animating() && !self.vsync_driven {
            if let Some(pane) = self.panes.first() {
                let interval = crate::native::frame_interval_ms(pane.mon.refresh_hz);
                unsafe {
                    let _ = SetTimer(pane.hwnd, TV_ANIM_TIMER, interval, None);
                }
            }
        }
        self.notify_parent_sync();
    }

    pub fn hide(&mut self) {
        self.cancel_entry_timer();
        self.entry_spring.snap(1.0);
        self.drag_source = None;
        self.drag_active = false;
        self.drag_drop_target = None;
        self.pending_new_desktop_hwnd = None;
        unsafe {
            let _ = ReleaseCapture();
        }
        for pane in &mut self.panes {
            unsafe {
                let _ = KillTimer(pane.hwnd, TV_REFRESH_TIMER);
                let _ = KillTimer(pane.hwnd, TV_NEW_DESKTOP_MOVE_TIMER);
            }
            pane.unregister_thumbs();
            pane.cards.clear();
            pane.desktops.clear();
            pane.hovered = None;
            pane.mouse_leave_tracked = false;
            pane.selected_idx = None;
        }
        if self.visible {
            self.visible = false;
            let _lock = enter_wndproc_lock(&TASK_VIEW_LOCK);
            for pane in &self.panes {
                unsafe {
                    let _ = ShowWindow(pane.hwnd, SW_HIDE);
                }
            }
            drop(_lock);
            self.notify_parent_sync();
        }
        self.apply_entry_transforms(true);
        for pane in &mut self.panes {
            pane.surface.shrink_for_hide();
        }
    }

    #[allow(dead_code, reason = "entry point for the application VSync driver")]
    pub fn set_vsync_driven(&mut self, enabled: bool) {
        self.vsync_driven = enabled;
        if enabled {
            self.cancel_entry_timer();
        }
    }

    pub fn is_animating(&self) -> bool {
        self.visible && self.entry_spring_active()
    }

    #[allow(dead_code, reason = "entry point for the application VSync driver")]
    pub fn tick_vsync(&mut self) -> bool {
        if !self.visible {
            return false;
        }
        self.cancel_entry_timer();
        if !self.entry_spring_active() {
            return false;
        }
        self.step_entry_anim()
    }

    fn cancel_entry_timer(&self) {
        for pane in &self.panes {
            unsafe {
                let _ = KillTimer(pane.hwnd, TV_ANIM_TIMER);
            }
        }
    }

    fn entry_spring_active(&self) -> bool {
        (self.entry_spring.value - self.entry_spring.target).abs() > 0.0
            || self.entry_spring.velocity.abs() > 0.0
    }

    fn entry_transform_params(&self, pane_scale: f32) -> (f32, f32) {
        if self.entry_spring_active() {
            entry_transform_for_value(self.entry_spring.value, pane_scale)
        } else {
            (1.0, 0.0)
        }
    }

    fn apply_entry_transforms(&self, commit: bool) {
        let active = self.entry_spring_active();
        for pane in &self.panes {
            if active {
                let (scale, dy_px) = self.entry_transform_params(pane.scale);
                pane.surface.set_visual_transform_anchored(scale, 0.5, 0.5, 0.0, dy_px);
            } else {
                pane.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
            }
            if commit {
                let _ = pane.surface.commit_transform();
            }
        }
    }

    fn step_entry_anim(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.last_entry_tick).as_secs_f32().clamp(0.001, 0.033);
        self.last_entry_tick = now;
        let moving = self.entry_spring.step(dt);
        self.apply_entry_transforms(true);
        self.sync_all_thumbnails();
        moving
    }

    fn sync_all_thumbnails(&self) {
        for pi in 0..self.panes.len() {
            self.sync_pane_thumbnails(pi);
        }
    }

    fn sync_pane_thumbnails(&self, pi: usize) {
        let pane = &self.panes[pi];
        let (scale, dy_px) = self.entry_transform_params(pane.scale);
        if scale == 1.0 && dy_px == 0.0 {
            pane.sync_thumbnails(self.visible);
        } else {
            pane.sync_thumbnails_transformed(self.visible, scale, dy_px);
        }
    }

    pub fn refresh_if_visible(&mut self) {
        if !self.visible {
            return;
        }
        let cfg = self.last_cfg.clone();
        self.rebuild_snapshot(&cfg);
        self.redraw_all(true);
    }

    fn notify_parent_sync(&self) {
        if !self.notify_hwnd.0.is_null() {
            unsafe {
                let _ = PostMessageW(self.notify_hwnd, WM_APP_TASK_VIEW_SYNC, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn rebuild_snapshot(&mut self, cfg: &Config) {
        for pane in &mut self.panes {
            pane.unregister_thumbs();
            pane.cards.clear();
            pane.desktops.clear();
        }

        let self_hwnds: HashSet<isize> = self.panes.iter().map(|p| p.hwnd.0 as isize).collect();
        let allowed_menu_raw = self.allowed_menu_hwnd.0 as isize;
        let wins: Vec<LiveWindow> = enumerate_live_windows(&HashSet::new())
            .into_iter()
            .filter(|w| {
                if self_hwnds.contains(&w.hwnd) || w.hwnd == allowed_menu_raw {
                    return false;
                }
                !matches!(
                    is_window_on_current_virtual_desktop(HWND(w.hwnd as *mut _)),
                    Some(false)
                )
            })
            .collect();

        let mons: Vec<MonitorDesc> = self.panes.iter().map(|p| p.mon.clone()).collect();
        let partitioned = partition_windows_by_monitor(wins, &mons);

        let s = strings(Lang::resolve(cfg.language));
        let vd_list = query_virtual_desktops(s.task_view_desktop_prefix);
        let cur_desktop_idx = vd_list.iter().position(|d| d.is_current).unwrap_or(0);

        for (pane, pane_wins) in self.panes.iter_mut().zip(partitioned.into_iter()) {
            let mut aspect_sizes = Vec::with_capacity(pane_wins.len());
            let mut aspects = Vec::with_capacity(pane_wins.len());
            let mut thumbs = Vec::with_capacity(pane_wins.len());
            for w in &pane_wins {
                let th = unsafe {
                    DwmRegisterThumbnail(pane.hwnd, HWND(w.hwnd as *mut _)).unwrap_or(0)
                };
                let (asp, src_size) = aspect_and_src_size_for_window(HWND(w.hwnd as *mut _), th);
                aspects.push(asp);
                aspect_sizes.push((asp, src_size));
                thumbs.push(th);
            }
            let (max_scroll, rects) = compute_proportional_card_rects(
                &aspects,
                pane.w_log,
                pane.h_log,
                &mut pane.scroll_y,
            );
            pane.max_scroll = max_scroll;
            for ((w, ((asp, src_size), th)), (card_rect, close_rect, thumb_rect)) in pane_wins
                .into_iter()
                .zip(aspect_sizes.into_iter().zip(thumbs.into_iter()))
                .zip(rects)
            {
                pane.cards.push(WindowCard {
                    win: w,
                    aspect: asp,
                    src_size,
                    card_rect,
                    close_rect,
                    thumb_rect,
                    thumb_handle: th,
                });
            }
            pane.selected_idx = if pane.cards.is_empty() { None } else { Some(0) };

            let strip_h = 136.0f32;
            pane.cur_desktop_idx = cur_desktop_idx;
            let d_w = 172.0f32;
            let d_h = 90.0f32;
            let d_gap = 16.0f32;
            let total_items = vd_list.len() + 1;
            let total_strip_w =
                total_items as f32 * d_w + (total_items.saturating_sub(1) as f32) * d_gap;
            let strip_x0 = ((pane.w_log - total_strip_w) * 0.5).max(24.0);
            let strip_card_y = pane.h_log - strip_h + 28.0;
            let can_close_vd = vd_list.len() > 1;

            for (i, info) in vd_list.iter().enumerate() {
                let x = strip_x0 + i as f32 * (d_w + d_gap);
                let card_rect = HitRect::new(x, strip_card_y, d_w, d_h);
                let close_rect = if can_close_vd {
                    Some(HitRect::new(x + d_w - 24.0, strip_card_y + 4.0, 20.0, 20.0))
                } else {
                    None
                };
                pane.desktops.push(DesktopCard {
                    info: info.clone(),
                    card_rect,
                    close_rect,
                });
            }
            let new_x = strip_x0 + pane.desktops.len() as f32 * (d_w + d_gap);
            pane.new_desktop_rect = HitRect::new(new_x, strip_card_y, d_w, d_h);
        }
    }

    fn render_pane(&mut self, pi: usize, cfg: &Config) {
        let multi_pane = self.panes.len() > 1;
        let Some(pane) = self.panes.get_mut(pi) else {
            return;
        };
        if pane.surface.device_generation != pane.surface_gen {
            pane.surface_gen = pane.surface.device_generation;
            pane.icons.clear();
        }
        if pane.wallpaper_bmp.is_none() || pane.wallpaper_gen != pane.surface.device_generation {
            let cache = crate::render::build_mica_wallpaper_cache(
                &pane.surface.dc,
                &pane.mon,
                pane.surface.device_generation,
            );
            pane.wallpaper_bmp = cache.bmp;
            pane.wallpaper_gen = pane.surface.device_generation;
        }

        let pal = ThemePalette::from_config(cfg);
        let dark = cfg.is_dark();
        let s = strings(Lang::resolve(cfg.language));
        let engine = &self.engine;
        let wf = pane.w_log;
        let hf = pane.h_log;
        let dragging_this = self.drag_active && self.drag_source.is_some_and(|(dpi, _)| dpi == pi);

        pane.surface.begin_draw(pane.scale);
        let dc = &pane.surface.dc;

        if let Some(ref bmp) = pane.wallpaper_bmp {
            draw_bitmap(
                dc,
                bmp,
                D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: wf,
                    bottom: hf,
                },
            );
        }
        let scrim = if dark {
            Rgba::new(14, 17, 24, 0.68)
        } else {
            Rgba::new(236, 240, 247, 0.72)
        };
        crate::render::fill_rect(dc, 0.0, 0.0, wf, hf, scrim);

        let hdr_text = if multi_pane {
            format!("{} · {} ({})", s.task_view_title, pane.mon.device_name, pane.cards.len())
        } else {
            format!("{} ({})", s.task_view_title, pane.cards.len())
        };
        draw_text(
            dc,
            &hdr_text,
            &engine.fonts.body_bold,
            44.0,
            12.0,
            340.0,
            24.0,
            pal.text_secondary,
        );

        let strip_h = 136.0f32;
        let top_clip = 40.0f32;
        let bot_clip = (hf - strip_h - 6.0).max(top_clip + 1.0);
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 0.0,
                    top: top_clip,
                    right: wf,
                    bottom: bot_clip,
                },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        if pane.cards.is_empty() {
            draw_text(
                dc,
                s.task_view_empty,
                &engine.fonts.title_md,
                40.0,
                top_clip + (bot_clip - top_clip) * 0.42,
                wf - 80.0,
                32.0,
                pal.text_secondary,
            );
        } else {
            for (i, c) in pane.cards.iter().enumerate() {
                if c.card_rect.y + c.card_rect.h <= top_clip || c.card_rect.y >= bot_clip {
                    continue;
                }
                let is_hov = matches!(
                    pane.hovered,
                    Some(HoverTarget::WindowCard(j)) | Some(HoverTarget::WindowClose(j)) if j == i
                );
                let is_close_hov = pane.hovered == Some(HoverTarget::WindowClose(i));
                let is_sel = pane.selected_idx == Some(i);
                let is_drag_src = dragging_this && self.drag_source == Some((pi, i));

                draw_soft_shadow(
                    dc,
                    c.card_rect.x,
                    c.card_rect.y,
                    c.card_rect.w,
                    c.card_rect.h,
                    10.0,
                    if is_hov { 0.85 } else { 0.45 },
                );
                let card_bg = if is_drag_src {
                    pal.card_active
                } else if is_hov {
                    pal.card_hover
                } else {
                    pal.card_bg
                };
                fill_round_rect(
                    dc,
                    c.card_rect.x,
                    c.card_rect.y,
                    c.card_rect.w,
                    c.card_rect.h,
                    10.0,
                    card_bg,
                );
                let rim = if is_sel || is_hov || is_drag_src {
                    pal.accent.with_alpha(0.72)
                } else {
                    pal.border
                };
                stroke_round_rect(
                    dc,
                    c.card_rect.x + 0.5,
                    c.card_rect.y + 0.5,
                    c.card_rect.w - 1.0,
                    c.card_rect.h - 1.0,
                    crate::flyouts::ui::RADIUS_CARD,
                    if is_sel || is_hov || is_drag_src { 1.35 } else { 1.0 },
                    rim,
                );

                let icon_x = c.card_rect.x + 10.0;
                let icon_y = c.card_rect.y + 7.0;
                if let Some(bmp) = pane.icons.get_or_extract(dc, &c.win.exe_path, &c.win.exe_path, c.win.hwnd) {
                    let dst = D2D_RECT_F {
                        left: icon_x,
                        top: icon_y,
                        right: icon_x + 16.0,
                        bottom: icon_y + 16.0,
                    };
                    draw_bitmap(dc, &bmp, dst);
                }
                let title_x = icon_x + 22.0;
                let title_w = (c.close_rect.x - 6.0 - title_x).max(40.0);
                let label = if c.win.title.is_empty() { &c.win.exe_name } else { &c.win.title };
                draw_text_clipped(
                    dc,
                    label,
                    &engine.fonts.caption,
                    title_x,
                    c.card_rect.y + 5.0,
                    title_w,
                    20.0,
                    pal.text_primary,
                );

                if is_hov || is_sel {
                    if is_close_hov {
                        fill_round_rect(dc, c.close_rect.x, c.close_rect.y, c.close_rect.w, c.close_rect.h, 5.0, pal.danger);
                    } else {
                        fill_round_rect(dc, c.close_rect.x, c.close_rect.y, c.close_rect.w, c.close_rect.h, 5.0, pal.pill_bg);
                    }
                    draw_text(
                        dc,
                        "\u{E8BB}",
                        &engine.fonts.icon_xs,
                        c.close_rect.x,
                        c.close_rect.y,
                        c.close_rect.w,
                        c.close_rect.h,
                        if is_close_hov { Rgba::new(255, 255, 255, 1.0) } else { pal.text_primary },
                    );
                }

                fill_round_rect(
                    dc,
                    c.thumb_rect.x,
                    c.thumb_rect.y,
                    c.thumb_rect.w,
                    c.thumb_rect.h,
                    6.0,
                    if dark { Rgba::new(0, 0, 0, 0.25) } else { Rgba::new(255, 255, 255, 0.35) },
                );
                if c.thumb_handle == 0 {
                    if let Some(bmp) = pane.icons.get_or_extract(dc, &c.win.exe_path, &c.win.exe_path, c.win.hwnd) {
                        let cx = c.thumb_rect.x + c.thumb_rect.w * 0.5;
                        let cy = c.thumb_rect.y + c.thumb_rect.h * 0.5;
                        draw_bitmap(
                            dc,
                            &bmp,
                            D2D_RECT_F {
                                left: cx - 24.0,
                                top: cy - 24.0,
                                right: cx + 24.0,
                                bottom: cy + 24.0,
                            },
                        );
                    }
                }
            }
        }

        unsafe {
            dc.PopAxisAlignedClip();
        }

        // Bottom Virtual Desktop strip
        let strip_y = hf - strip_h;
        let strip_bg = if dark {
            Rgba::new(16, 19, 27, 0.80)
        } else {
            Rgba::new(245, 247, 252, 0.82)
        };
        crate::render::fill_rect(dc, 0.0, strip_y, wf, strip_h, strip_bg);
        crate::render::fill_rect(dc, 0.0, strip_y, wf, 1.0, pal.border);

        for (i, d) in pane.desktops.iter().enumerate() {
            let is_hov = matches!(
                pane.hovered,
                Some(HoverTarget::DesktopCard(j)) | Some(HoverTarget::DesktopClose(j)) if j == i
            );
            let is_drop_hov = dragging_this && self.drag_drop_target == Some(HoverTarget::DesktopCard(i));
            let is_close_hov = pane.hovered == Some(HoverTarget::DesktopClose(i));
            draw_text_clipped(
                dc,
                &d.info.name,
                &engine.fonts.caption_bold,
                d.card_rect.x,
                d.card_rect.y - 22.0,
                d.card_rect.w - 20.0,
                18.0,
                if d.info.is_current || is_drop_hov { pal.accent } else { pal.text_primary },
            );

            fill_round_rect(dc, d.card_rect.x, d.card_rect.y, d.card_rect.w, d.card_rect.h, 8.0, pal.card_bg);
            if let Some(ref bmp) = pane.wallpaper_bmp {
                draw_bitmap(
                    dc,
                    bmp,
                    D2D_RECT_F {
                        left: d.card_rect.x + 2.0,
                        top: d.card_rect.y + 2.0,
                        right: d.card_rect.x + d.card_rect.w - 2.0,
                        bottom: d.card_rect.y + d.card_rect.h - 2.0,
                    },
                );
            }
            if is_hov || is_drop_hov {
                fill_round_rect(
                    dc,
                    d.card_rect.x,
                    d.card_rect.y,
                    d.card_rect.w,
                    d.card_rect.h,
                    8.0,
                    Rgba::new(255, 255, 255, if is_drop_hov { 0.20 } else if dark { 0.08 } else { 0.14 }),
                );
            }
            let rim = if d.info.is_current || is_hov || is_drop_hov { pal.accent } else { pal.border };
            stroke_round_rect(
                dc,
                d.card_rect.x + 0.5,
                d.card_rect.y + 0.5,
                d.card_rect.w - 1.0,
                d.card_rect.h - 1.0,
                8.0,
                if is_drop_hov { 2.4 } else if d.info.is_current { 2.0 } else { 1.0 },
                rim,
            );

            if let Some(cr) = d.close_rect {
                if is_hov && !dragging_this {
                    fill_round_rect(
                        dc,
                        cr.x,
                        cr.y,
                        cr.w,
                        cr.h,
                        4.0,
                        if is_close_hov { pal.danger } else { pal.tooltip_bg },
                    );
                    draw_text(
                        dc,
                        "\u{E8BB}",
                        &engine.fonts.icon_xs,
                        cr.x,
                        cr.y,
                        cr.w,
                        cr.h,
                        if is_close_hov { Rgba::new(255, 255, 255, 1.0) } else { pal.text_primary },
                    );
                }
            }
        }

        let new_hov = pane.hovered == Some(HoverTarget::NewDesktop)
            || (dragging_this && self.drag_drop_target == Some(HoverTarget::NewDesktop));
        let nr = pane.new_desktop_rect;
        draw_text_clipped(
            dc,
            s.task_view_new_desktop,
            &engine.fonts.caption,
            nr.x,
            nr.y - 22.0,
            nr.w,
            18.0,
            if new_hov { pal.accent } else { pal.text_secondary },
        );
        fill_round_rect(dc, nr.x, nr.y, nr.w, nr.h, 8.0, if new_hov { pal.card_hover } else { pal.card_bg });
        stroke_round_rect(
            dc,
            nr.x + 0.5,
            nr.y + 0.5,
            nr.w - 1.0,
            nr.h - 1.0,
            8.0,
            if new_hov { 1.8 } else { 1.0 },
            if new_hov { pal.accent } else { pal.border },
        );
        draw_text(
            dc,
            "\u{E710}",
            &engine.fonts.icon_md,
            nr.x,
            nr.y,
            nr.w,
            nr.h,
            if new_hov { pal.accent } else { pal.text_primary },
        );

        // Floating dragged window preview badge
        if dragging_this {
            if let Some((_, card_idx)) = self.drag_source {
                if let Some(c) = pane.cards.get(card_idx) {
                    let bw = 180.0f32;
                    let bh = 36.0f32;
                    let bx = (self.drag_cur_log.0 - bw * 0.5).clamp(8.0, (wf - bw - 8.0).max(8.0));
                    let by = (self.drag_cur_log.1 - bh * 0.5).clamp(8.0, (hf - bh - 8.0).max(8.0));
                    draw_soft_shadow(dc, bx, by, bw, bh, 8.0, 0.85);
                    fill_round_rect(dc, bx, by, bw, bh, 8.0, pal.tooltip_bg);
                    stroke_round_rect(dc, bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, 8.0, 1.5, pal.accent);
                    let lbl = if c.win.title.is_empty() { &c.win.exe_name } else { &c.win.title };
                    draw_text_clipped(dc, lbl, &engine.fonts.caption_bold, bx + 10.0, by, bw - 20.0, bh, pal.text_primary);
                }
            }
        }
    }

    fn render_all(&mut self, cfg: &Config) {
        let len = self.panes.len();
        for pi in 0..len {
            self.render_pane(pi, cfg);
            if self.panes[pi].surface.end_and_present().is_err() {
                self.render_pane(pi, cfg);
                let _ = self.panes[pi].surface.end_and_present();
            }
        }
    }

    fn redraw_pane(&mut self, pi: usize, sync_thumbs: bool) {
        if !self.visible {
            return;
        }
        let cfg = self.last_cfg.clone();
        self.render_pane(pi, &cfg);
        if let Some(pane) = self.panes.get_mut(pi) {
            let _ = pane.surface.end_and_present();
            if sync_thumbs {
                self.sync_pane_thumbnails(pi);
            }
        }
    }

    fn redraw_all(&mut self, sync_thumbs: bool) {
        if !self.visible {
            return;
        }
        let cfg = self.last_cfg.clone();
        self.render_all(&cfg);
        if sync_thumbs {
            self.sync_all_thumbnails();
        }
    }

    fn activate_card(&mut self, pi: usize, i: usize) {
        let Some(card) = self.panes.get(pi).and_then(|p| p.cards.get(i)).cloned() else {
            return;
        };
        let target = HWND(card.win.hwnd as *mut _);
        self.hide();
        force_activate_window(target);
    }

    fn close_card(&mut self, pi: usize, i: usize) {
        let Some((hwnd_raw, pane_hwnd)) = self
            .panes
            .get(pi)
            .and_then(|p| p.cards.get(i).map(|c| (c.win.hwnd, p.hwnd)))
        else {
            return;
        };
        close_hwnd(hwnd_raw);
        unsafe {
            let _ = SetTimer(pane_hwnd, TV_REFRESH_TIMER, 150, None);
        }
    }

    fn handle_mouse_move(&mut self, pi: usize, x_px: i32, y_px: i32) {
        let Some(scale) = self.panes.get(pi).map(|p| p.scale.max(1.0)) else {
            return;
        };
        let lx = x_px as f32 / scale;
        let ly = y_px as f32 / scale;
        if let Some((src_pi, _)) = self.drag_source {
            if src_pi == pi {
                let dx = (x_px - self.drag_start_px.x) as f32 / scale;
                let dy = (y_px - self.drag_start_px.y) as f32 / scale;
                if !self.drag_active && (dx * dx + dy * dy).sqrt() >= 8.0 {
                    self.drag_active = true;
                }
                if self.drag_active {
                    self.drag_cur_log = (lx, ly);
                    self.drag_drop_target = self.panes[pi].hit_desktop_drop(lx, ly);
                    self.redraw_pane(pi, false);
                }
                return;
            }
        }

        let next = self.panes[pi].hit_test(lx, ly);
        unsafe {
            let idc = if next.is_some() { IDC_HAND } else { IDC_ARROW };
            let _ = SetCursor(LoadCursorW(None, idc).unwrap_or_default());
        }
        if next != self.panes[pi].hovered {
            self.panes[pi].hovered = next;
            if let Some(HoverTarget::WindowCard(i) | HoverTarget::WindowClose(i)) = next {
                self.panes[pi].selected_idx = Some(i);
            }
            self.redraw_pane(pi, false);
        }
    }

    fn handle_lbutton_down(&mut self, pi: usize, x_px: i32, y_px: i32) {
        let Some(pane) = self.panes.get(pi) else {
            return;
        };
        let lx = x_px as f32 / pane.scale.max(1.0);
        let ly = y_px as f32 / pane.scale.max(1.0);
        if let Some(HoverTarget::WindowCard(ci)) = pane.hit_test(lx, ly) {
            self.drag_source = Some((pi, ci));
            self.drag_start_px = POINT { x: x_px, y: y_px };
            self.drag_cur_log = (lx, ly);
            self.drag_active = false;
            self.drag_drop_target = None;
            unsafe {
                let _ = SetCapture(pane.hwnd);
            }
        }
    }

    fn handle_lbutton_up(&mut self, pi: usize, x_px: i32, y_px: i32) {
        let was_dragging = self.drag_active;
        let drag_src = self.drag_source.take();
        self.drag_active = false;
        let drop_target = self.drag_drop_target.take();
        unsafe {
            let _ = ReleaseCapture();
        }
        if was_dragging {
            if let Some((src_pi, card_idx)) = drag_src {
                let Some(pane) = self.panes.get(src_pi) else {
                    return;
                };
                let lx = x_px as f32 / pane.scale.max(1.0);
                let ly = y_px as f32 / pane.scale.max(1.0);
                let final_drop = drop_target.or_else(|| pane.hit_desktop_drop(lx, ly));
                let card_hwnd = pane.cards.get(card_idx).map(|c| c.win.hwnd);
                match final_drop {
                    Some(HoverTarget::DesktopCard(di)) if di != pane.cur_desktop_idx => {
                        if let (Some(wh), Some(d)) = (card_hwnd, pane.desktops.get(di)) {
                            let _ = move_window_to_virtual_desktop(
                                HWND(wh as *mut _),
                                d.info.guid,
                            );
                            let pane_hwnd = pane.hwnd;
                            unsafe {
                                let _ = SetTimer(pane_hwnd, TV_REFRESH_TIMER, 120, None);
                            }
                            return;
                        }
                    }
                    Some(HoverTarget::NewDesktop) => {
                        if let Some(wh) = card_hwnd {
                            self.pending_new_desktop_hwnd = Some(wh);
                            let pane_hwnd = pane.hwnd;
                            create_virtual_desktop();
                            unsafe {
                                let _ = SetTimer(pane_hwnd, TV_NEW_DESKTOP_MOVE_TIMER, 220, None);
                            }
                            return;
                        }
                    }
                    _ => {}
                }
                self.redraw_pane(src_pi, false);
                return;
            }
        }

        let Some(pane) = self.panes.get(pi) else {
            return;
        };
        let lx = x_px as f32 / pane.scale.max(1.0);
        let ly = y_px as f32 / pane.scale.max(1.0);
        let hit = pane.hit_test(lx, ly);
        let cur_vd = pane.cur_desktop_idx;
        let vd_len = pane.desktops.len();
        let pane_hwnd = pane.hwnd;

        match hit {
            Some(HoverTarget::WindowClose(i)) => self.close_card(pi, i),
            Some(HoverTarget::WindowCard(i)) => self.activate_card(pi, i),
            Some(HoverTarget::DesktopCard(i)) => {
                let delta = i as i32 - cur_vd as i32;
                self.hide();
                if delta != 0 {
                    switch_virtual_desktop_steps(delta);
                }
            }
            Some(HoverTarget::DesktopClose(i)) => {
                if vd_len > 1 {
                    let delta = i as i32 - cur_vd as i32;
                    if delta != 0 {
                        switch_virtual_desktop_steps(delta);
                    }
                    close_current_virtual_desktop();
                    unsafe {
                        let _ = SetTimer(pane_hwnd, TV_REFRESH_TIMER, 180, None);
                    }
                }
            }
            Some(HoverTarget::NewDesktop) => {
                create_virtual_desktop();
                unsafe {
                    let _ = SetTimer(pane_hwnd, TV_REFRESH_TIMER, 220, None);
                }
            }
            None => self.hide(),
        }
    }

    fn handle_rbutton_up(&mut self, pi: usize, x_px: i32, y_px: i32) {
        let Some(pane) = self.panes.get(pi) else {
            return;
        };
        let lx = x_px as f32 / pane.scale.max(1.0);
        let ly = y_px as f32 / pane.scale.max(1.0);
        if let Some(HoverTarget::WindowCard(i)) = pane.hit_test(lx, ly) {
            if let Some(card) = pane.cards.get(i) {
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                let desktops: Vec<VirtualDesktopInfo> =
                    pane.desktops.iter().map(|d| d.info.clone()).collect();
                let monitors: Vec<MonitorDesc> = self.panes.iter().map(|p| p.mon.clone()).collect();
                self.pending_menu = Some(TaskViewContextRequest {
                    hwnd: card.win.hwnd,
                    title: if card.win.title.is_empty() {
                        card.win.exe_name.clone()
                    } else {
                        card.win.title.clone()
                    },
                    exe_path: card.win.exe_path.clone(),
                    anchor: pt,
                    mon: pane.mon.clone(),
                    desktops,
                    monitors,
                });
                self.notify_parent_sync();
            }
        }
    }

    fn handle_mbutton_up(&mut self, pi: usize, x_px: i32, y_px: i32) {
        let Some(pane) = self.panes.get(pi) else {
            return;
        };
        let lx = x_px as f32 / pane.scale.max(1.0);
        let ly = y_px as f32 / pane.scale.max(1.0);
        if let Some(HoverTarget::WindowCard(i) | HoverTarget::WindowClose(i)) = pane.hit_test(lx, ly) {
            self.close_card(pi, i);
        }
    }

    fn handle_wheel(&mut self, pi: usize, delta: i16) {
        let Some(pane) = self.panes.get_mut(pi) else {
            return;
        };
        if pane.max_scroll <= 0.5 {
            return;
        }
        let step = -(delta as f32 / 120.0) * 64.0;
        let next = (pane.scroll_y + step).clamp(0.0, pane.max_scroll);
        if (next - pane.scroll_y).abs() > 0.5 {
            pane.scroll_y = next;
            pane.relayout_cards();
            self.redraw_pane(pi, true);
        }
    }

    fn handle_keydown(&mut self, pi: usize, vk: u16) {
        let Some(pane) = self.panes.get_mut(pi) else {
            return;
        };
        let total = pane.cards.len();
        match vk {
            x if x == VK_ESCAPE.0 => self.hide(),
            x if x == VK_RETURN.0 || x == VK_SPACE.0 => {
                if let Some(i) = pane.selected_idx {
                    self.activate_card(pi, i);
                }
            }
            x if x == VK_DELETE.0 => {
                if let Some(i) = pane.selected_idx {
                    self.close_card(pi, i);
                }
            }
            x if x == VK_RIGHT.0 || x == VK_TAB.0 || x == VK_DOWN.0 => {
                if total > 0 {
                    let cur = pane.selected_idx.unwrap_or(0);
                    pane.selected_idx = Some((cur + 1) % total);
                    self.redraw_pane(pi, false);
                }
            }
            x if x == VK_LEFT.0 || x == VK_UP.0 => {
                if total > 0 {
                    let cur = pane.selected_idx.unwrap_or(0);
                    pane.selected_idx = Some(if cur == 0 { total - 1 } else { cur - 1 });
                    self.redraw_pane(pi, false);
                }
            }
            _ => {}
        }
    }
}

fn entry_transform_for_value(value: f32, pane_scale: f32) -> (f32, f32) {
    let scale = value.clamp(0.97, 1.0);
    let progress = ((1.0 - scale) / 0.03).clamp(0.0, 1.0);
    (scale, progress * 10.0 * pane_scale)
}

impl Drop for TaskViewFlyout {
    fn drop(&mut self) {
        for pane in &mut self.panes {
            pane.unregister_thumbs();
        }
        let _lock = enter_wndproc_lock(&TASK_VIEW_LOCK);
        TASK_VIEW_PTR.store(0, std::sync::atomic::Ordering::SeqCst);
        self.panes.clear();
    }
}

thread_local! {
    static TASK_VIEW_LOCK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

unsafe extern "system" fn task_view_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT {
        let _ = ValidateRect(hwnd, None);
        return LRESULT(0);
    }
    let Some(_lock) = try_enter_wndproc_lock(&TASK_VIEW_LOCK) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let raw = TASK_VIEW_PTR.load(std::sync::atomic::Ordering::Relaxed);
    if raw == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let tv = &mut *(raw as *mut TaskViewFlyout);
    let Some(pi) = tv.panes.iter().position(|p| p.hwnd == hwnd) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    match msg {
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let idc = if tv.panes[pi].hovered.is_some() || tv.drag_active {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                let _ = SetCursor(LoadCursorW(None, idc).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            if !tv.panes[pi].mouse_leave_tracked {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    tv.panes[pi].mouse_leave_tracked = true;
                }
            }
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            tv.handle_mouse_move(pi, x, y);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            tv.panes[pi].mouse_leave_tracked = false;
            if !tv.drag_active && tv.panes[pi].hovered.is_some() {
                tv.panes[pi].hovered = None;
                tv.redraw_pane(pi, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            tv.handle_lbutton_down(pi, x, y);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            tv.handle_lbutton_up(pi, x, y);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            tv.handle_rbutton_up(pi, x, y);
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            tv.handle_mbutton_up(pi, x, y);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            tv.handle_wheel(pi, delta);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            tv.handle_keydown(pi, (wparam.0 & 0xFFFF) as u16);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TV_ANIM_TIMER {
                let moving = tv.is_animating() && !tv.vsync_driven && tv.step_entry_anim();
                if !moving {
                    let _ = KillTimer(hwnd, TV_ANIM_TIMER);
                }
            } else if wparam.0 == TV_REFRESH_TIMER {
                let _ = KillTimer(hwnd, TV_REFRESH_TIMER);
                if tv.visible {
                    let cfg = tv.last_cfg.clone();
                    tv.rebuild_snapshot(&cfg);
                    tv.redraw_all(true);
                }
            } else if wparam.0 == TV_NEW_DESKTOP_MOVE_TIMER {
                let _ = KillTimer(hwnd, TV_NEW_DESKTOP_MOVE_TIMER);
                if let Some(wh) = tv.pending_new_desktop_hwnd.take() {
                    let s = strings(Lang::resolve(tv.last_cfg.language));
                    let vd = query_virtual_desktops(s.task_view_desktop_prefix);
                    if let Some(last_d) = vd.last() {
                        let _ = move_window_to_virtual_desktop(HWND(wh as *mut _), last_d.guid);
                    }
                }
                if tv.visible {
                    let cfg = tv.last_cfg.clone();
                    tv.rebuild_snapshot(&cfg);
                    tv.redraw_all(true);
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if tv.drag_source.is_some() {
                tv.drag_source = None;
                tv.drag_active = false;
                tv.drag_drop_target = None;
                tv.redraw_pane(pi, false);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let next_hwnd = if lparam.0 != 0 {
                    lparam.0
                } else {
                    GetForegroundWindow().0 as isize
                };
                let pane_hwnds: Vec<isize> = tv.panes.iter().map(|p| p.hwnd.0 as isize).collect();
                if should_hide_task_view_on_deactivate(
                    next_hwnd,
                    &pane_hwnds,
                    tv.allowed_menu_hwnd.0 as isize,
                ) {
                    tv.last_deactivated_at = Some(Instant::now());
                    tv.hide();
                }
            }
            LRESULT(0)
        }
        WM_CANCELMODE => {
            tv.drag_source = None;
            tv.drag_active = false;
            tv.drag_drop_target = None;
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_spring_eases_upward_and_settles_at_identity() {
        let mut spring = Spring::new(1.0, 0.22, 0.0);
        spring.snap(0.97);
        spring.set_target(1.0);
        let (mut scale, mut dy_px) = entry_transform_for_value(spring.value, 1.0);
        assert_eq!(scale, 0.97);
        assert!((dy_px - 10.0).abs() < 1e-4);

        for _ in 0..60 {
            let moving = spring.step(0.016);
            let (next_scale, next_dy_px) = entry_transform_for_value(spring.value, 1.0);
            assert!((scale..=1.0).contains(&spring.value));
            assert!((0.0..=dy_px).contains(&next_dy_px));
            (scale, dy_px) = (next_scale, next_dy_px);
            if !moving {
                break;
            }
        }
        assert_eq!(spring.velocity, 0.0);
        assert_eq!((scale, dy_px), (1.0, 0.0));
    }

    fn dummy_mon(handle: isize, is_primary: bool, left: i32) -> MonitorDesc {
        MonitorDesc {
            handle,
            bounds: RECT {
                left,
                top: 0,
                right: left + 1920,
                bottom: 1080,
            },
            dpi: 96,
            is_primary,
            device_name: format!("MON{handle}"),
            refresh_hz: 60,
        }
    }

    fn dummy_win(hwnd: isize, monitor_handle: isize) -> LiveWindow {
        LiveWindow {
            hwnd,
            pid: 1,
            process_image: String::new(),
            process_creation_time: 0,
            title: format!("Win{hwnd}"),
            exe_path: String::new(),
            exe_name: "app".into(),
            app_user_model_id: None,
            monitor_handle,
            is_active: false,
            is_flashing: false,
        }
    }

    #[test]
    fn windows_partition_strictly_by_monitor_with_primary_fallback() {
        let mons = vec![dummy_mon(10, true, 0), dummy_mon(20, false, 1920)];
        let wins = vec![dummy_win(1, 10), dummy_win(2, 20), dummy_win(3, 999)];
        let parts = partition_windows_by_monitor(wins, &mons);
        assert_eq!(parts[0].iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 3]);
        assert_eq!(parts[1].iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn proportional_card_layout_respects_aspect_and_bounds() {
        let aspects = vec![16.0 / 9.0, 0.75, 16.0 / 10.0, 1.33];
        let mut scroll_y = 0.0;
        let (_max_s, rects) = compute_proportional_card_rects(&aspects, 1920.0, 1040.0, &mut scroll_y);
        assert_eq!(rects.len(), 4);
        assert!(rects[0].0.w > rects[1].0.w);
        for (card, close, thumb) in &rects {
            assert!(card.x >= 44.0 && card.x + card.w <= 1920.0 - 44.0);
            assert!(close.x >= card.x && close.x + close.w <= card.x + card.w);
            assert!(thumb.w > 0.0 && thumb.h > 0.0);
        }
    }

    #[test]
    fn deactivate_whitelist_keeps_task_view_alive_across_panes_and_menu() {
        assert!(!should_hide_task_view_on_deactivate(200, &[100, 200], 300));
        assert!(!should_hide_task_view_on_deactivate(300, &[100, 200], 300));
        assert!(should_hide_task_view_on_deactivate(999, &[100, 200], 300));
        assert!(should_hide_task_view_on_deactivate(0, &[100, 200], 300));
    }
}
