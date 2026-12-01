use std::mem::ManuallyDrop;
use std::sync::{Arc, OnceLock};
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1Geometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute,
    DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_EXCLUDED_FROM_PEEK,
    DWMWA_EXTENDED_FRAME_BOUNDS, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW, GetProcAddress};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowRect, IsWindow,
    KillTimer, LoadCursorW, PostMessageW, RegisterClassW, SetCursor, SetTimer, SetWindowPos,
    ShowWindow, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SW_HIDE, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::config::{BackdropMaterial, BarEdge};
use crate::native::{
    apply_window_material, enter_wndproc_lock, force_activate_window, to_wide, try_enter_wndproc_lock,
};
use crate::render::{
    draw_bitmap, draw_flyout_surface, draw_text, draw_text_layout, fill_rect, fill_round_rect,
    DCompSurface, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::taskbar::{close_hwnd, IconCache, LiveWindow};

pub const WM_APP_THUMB_CLOSED_WIN: u32 = WM_APP + 23;
pub const WM_APP_THUMB_MOUSE_LEAVE: u32 = WM_APP + 48;
pub const WM_APP_THUMB_RCLICK: u32 = WM_APP + 49;
const WM_MOUSELEAVE: u32 = 0x02A3;
const THUMB_PEEK_TIMER_ID: usize = 7101;
const PEEK_ENTER_DELAY_MS: u32 = 400;
const PEEK_SWITCH_DEBOUNCE_MS: u32 = 80;

type PfnDwmpActivateLivePreview =
    unsafe extern "system" fn(BOOL, HWND, HWND, u32, *const RECT) -> i32;

fn dwmp_activate_live_preview_fn() -> Option<PfnDwmpActivateLivePreview> {
    static FN: OnceLock<Option<PfnDwmpActivateLivePreview>> = OnceLock::new();
    *FN.get_or_init(|| unsafe {
        let name = to_wide("dwmapi.dll");
        let hmod: HMODULE = LoadLibraryW(PCWSTR(name.as_ptr())).ok()?;
        let proc_addr = GetProcAddress(hmod, PCSTR(113 as *const u8))?;
        Some(std::mem::transmute::<_, PfnDwmpActivateLivePreview>(proc_addr))
    })
}

fn call_dwmp_live_preview(activate: bool, target: HWND, topmost: HWND, peek_type: u32) -> i32 {
    let Some(f) = dwmp_activate_live_preview_fn() else {
        return -1;
    };
    unsafe {
        f(
            BOOL::from(activate),
            target,
            topmost,
            peek_type,
            std::ptr::null(),
        )
    }
}

/// Computes trimmed `rcSource` rectangle stripping invisible DWM shadow/resize frame borders.
pub fn compute_thumbnail_source_crop(win_rc: RECT, ext_rc: RECT, src_sz: SIZE) -> Option<RECT> {
    if src_sz.cx <= 24 || src_sz.cy <= 24 {
        return None;
    }
    let win_w = (win_rc.right - win_rc.left).max(1);
    let win_h = (win_rc.bottom - win_rc.top).max(1);
    let pad_l = (ext_rc.left - win_rc.left).clamp(0, win_w / 4);
    let pad_t = (ext_rc.top - win_rc.top).clamp(0, win_h / 4);
    let pad_r = (win_rc.right - ext_rc.right).clamp(0, win_w / 4);
    let pad_b = (win_rc.bottom - ext_rc.bottom).clamp(0, win_h / 4);
    if pad_l == 0 && pad_t == 0 && pad_r == 0 && pad_b == 0 {
        return None;
    }
    let sx = src_sz.cx as f32 / win_w as f32;
    let sy = src_sz.cy as f32 / win_h as f32;
    let left = (pad_l as f32 * sx).round() as i32;
    let top = (pad_t as f32 * sy).round() as i32;
    let right = src_sz.cx - (pad_r as f32 * sx).round() as i32;
    let bottom = src_sz.cy - (pad_b as f32 * sy).round() as i32;
    if right > left + 16 && bottom > top + 16 {
        Some(RECT {
            left,
            top,
            right,
            bottom,
        })
    } else {
        None
    }
}

#[derive(Clone)]
struct ThumbSlot {
    hwnd: isize,
    exe_path: String,
    card_rect: HitRect,
    close_rect: HitRect,
    thumb_rect: HitRect,
    title: String,
    thumb_handle: isize,
}

#[derive(Clone, Copy)]
struct ThumbLayoutResult {
    total_w: f32,
    total_h: f32,
    content_h: f32,
    list_mode: bool,
}

fn query_window_aspect(hwnd: isize) -> f32 {
    if hwnd == 0 {
        return 16.0 / 9.0;
    }
    unsafe {
        let target = HWND(hwnd as *mut _);
        let mut rc = RECT::default();
        let ok = DwmGetWindowAttribute(
            target,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rc as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
            || GetWindowRect(target, &mut rc).is_ok();
        if ok {
            let w = (rc.right - rc.left) as f32;
            let h = (rc.bottom - rc.top) as f32;
            if w > 32.0 && h > 32.0 {
                return (w / h).clamp(0.72, 2.05);
            }
        }
    }
    16.0 / 9.0
}

/// Computes Windows 11 single-layer flush-cell layout (zero outer padding, zero inter-card gap).
fn compute_thumbnail_layout_ex(
    hwnds: &[isize],
    max_avail_w: f32,
) -> (ThumbLayoutResult, Vec<(HitRect, HitRect, HitRect)>) {
    compute_thumbnail_layout_ex_in(hwnds, max_avail_w, 340.0)
}

fn compute_thumbnail_layout_ex_in(
    hwnds: &[isize],
    max_avail_w: f32,
    max_avail_h: f32,
) -> (ThumbLayoutResult, Vec<(HitRect, HitRect, HitRect)>) {
    let n = hwnds.len();
    if n == 0 {
        return (
            ThumbLayoutResult {
                total_w: 220.0,
                total_h: 150.0,
                content_h: 150.0,
                list_mode: false,
            },
            Vec::new(),
        );
    }

    if n <= 6 {
        let title_h = 30.0f32;
        let thumb_h = if n == 1 { 128.0f32 } else { 122.0f32 };
        let bottom_pad = 8.0f32;
        let mut total_h = title_h + thumb_h + bottom_pad;

        let mut card_ws: Vec<f32> = hwnds
            .iter()
            .map(|&h| {
                let thumb_w = (thumb_h * query_window_aspect(h)).clamp(158.0, 232.0);
                thumb_w + 16.0
            })
            .collect();
        let sum_cards: f32 = card_ws.iter().sum();
        if sum_cards > max_avail_w {
            let ratio = max_avail_w / sum_cards.max(1.0);
            for w in &mut card_ws {
                *w *= ratio;
            }
        }
        let min_w = card_ws.iter().copied().fold(f32::MAX, f32::min);
        if n == 1 || (min_w >= 124.0 && max_avail_h >= title_h + 44.0) {
            if total_h > max_avail_h {
                total_h = max_avail_h.max(1.0);
            }
            let eff_title_h = if n == 1 && total_h < title_h + 32.0 {
                (total_h * 0.35).clamp(10.0, title_h)
            } else {
                title_h
            };
            let eff_bottom_pad = if n == 1 && total_h < title_h + 32.0 {
                (total_h * 0.08).clamp(2.0, bottom_pad)
            } else {
                bottom_pad
            };
            let eff_thumb_h = (total_h - eff_title_h - eff_bottom_pad).max(1.0);
            let mut out = Vec::with_capacity(n);
            let mut cx = 0.0f32;
            for card_w in card_ws {
                let card_rect = HitRect::new(cx, 0.0, card_w, total_h);
                let close_sz = 22.0f32.min(eff_title_h - 2.0).max(8.0);
                let close_rect = HitRect::new((cx + card_w - close_sz - 4.0).max(cx), 2.0, close_sz, close_sz);
                let thumb_rect = HitRect::new(cx + 8.0, eff_title_h, (card_w - 16.0).max(4.0), eff_thumb_h);
                out.push((card_rect, close_rect, thumb_rect));
                cx += card_w;
            }
            return (
                ThumbLayoutResult {
                    total_w: cx,
                    total_h,
                    content_h: total_h,
                    list_mode: false,
                },
                out,
            );
        }
    }

    // Compact flush title-list fallback when > 6 windows or narrow display (scrollable above 10 rows)
    let list_w = max_avail_w.min(290.0).max(max_avail_w.min(160.0));
    let row_h = 34.0f32;
    let content_h = n as f32 * row_h;
    let max_list_h = max_avail_h.min(340.0).max(1.0);
    let total_h = content_h.min(max_list_h).max(1.0);
    let has_sb = content_h > total_h + 0.5;
    let close_x = if has_sb { list_w - 38.0 } else { list_w - 28.0 };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let cy = i as f32 * row_h;
        let card_rect = HitRect::new(0.0, cy, list_w, row_h);
        let close_rect = HitRect::new(close_x, cy + 6.0, 22.0, 22.0);
        let thumb_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
        out.push((card_rect, close_rect, thumb_rect));
    }
    (
        ThumbLayoutResult {
            total_w: list_w,
            total_h,
            content_h,
            list_mode: true,
        },
        out,
    )
}

pub struct ThumbnailPopup {
    pub hwnd: HWND,
    notify_hwnd: HWND,
    engine: Arc<RenderEngine>,
    surface: DCompSurface,
    surface_gen: u64,
    icons: IconCache,
    pub visible: bool,
    pub anchor_key: String,
    slots: Vec<ThumbSlot>,
    list_mode: bool,
    hovered_idx: Option<usize>,
    hovered_close: Option<usize>,
    pressed_target: Option<(isize, bool)>,
    scale: f32,
    total_w_log: f32,
    total_h_log: f32,
    content_h_log: f32,
    scroll_y: f32,
    max_scroll: f32,
    dragging_sb: bool,
    sb_grab_offset_y: f32,
    last_screen_bounds: RECT,
    last_dark: bool,
    last_opacity: f32,
    last_material: BackdropMaterial,
    last_mat_sig: Option<(bool, BackdropMaterial)>,
    last_pal: ThemePalette,
    aero_peek_enabled: bool,
    middle_click_close: bool,
    peek_active_hwnd: Option<isize>,
    peek_active_type: u32,
    peek_pending_hwnd: Option<isize>,
    peek_gen: u64,
    pending_rclick: Option<(isize, POINT)>,
}

fn draw_trimmed_caption(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Rgba,
) {
    if text.is_empty() || w <= 1.0 || h <= 1.0 {
        return;
    }
    let wide = to_wide(text);
    let len = wide.len().saturating_sub(1);
    let layout = unsafe { engine.dwrite_factory.CreateTextLayout(&wide[..len], &engine.fonts.caption, w, h).ok() };
    if let Some(layout) = layout {
        unsafe {
            if let Ok(sign) = engine.dwrite_factory.CreateEllipsisTrimmingSign(&engine.fonts.caption) {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                let _ = layout.SetTrimming(&trimming, &sign);
            }
        }
        draw_text_layout(dc, &layout, x, y, color);
    } else {
        draw_text(dc, text, &engine.fonts.caption, x, y, w, h, color);
    }
}

static THUMB_ACTIVE_PTR: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

impl ThumbnailPopup {
    pub fn new(engine: Arc<RenderEngine>, notify_hwnd: HWND) -> Option<Self> {
        unsafe {
            let cls = to_wide("FluentBarThumbPopup");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(thumb_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let title = to_wide("FluentBarThumb");
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                240,
                160,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;
            let excl_peek: BOOL = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_EXCLUDED_FROM_PEEK,
                &excl_peek as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            let surface = DCompSurface::new_popup(&engine, hwnd, 1, 1).ok()?;
            apply_window_material(hwnd, true, BackdropMaterial::Mica, true);
            let _ = ShowWindow(hwnd, SW_HIDE);
            Some(Self {
                hwnd,
                notify_hwnd,
                engine,
                surface,
                surface_gen: 0,
                icons: IconCache::new(),
                visible: false,
                anchor_key: String::new(),
                slots: Vec::new(),
                list_mode: false,
                hovered_idx: None,
                hovered_close: None,
                pressed_target: None,
                scale: 1.0,
                total_w_log: 240.0,
                total_h_log: 160.0,
                content_h_log: 160.0,
                scroll_y: 0.0,
                max_scroll: 0.0,
                dragging_sb: false,
                sb_grab_offset_y: 0.0,
                last_screen_bounds: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                last_dark: true,
                last_opacity: 0.78,
                last_material: BackdropMaterial::LiquidGlass,
                last_mat_sig: None,
                last_pal: ThemePalette::for_mode(true, 0.78, BackdropMaterial::LiquidGlass),
                aero_peek_enabled: true,
                middle_click_close: true,
                peek_active_hwnd: None,
                peek_active_type: 1,
                peek_pending_hwnd: None,
                peek_gen: 0,
                pending_rclick: None,
            })
        }
    }

    pub fn bind_ptr(&mut self) {
        THUMB_ACTIVE_PTR.store(self as *mut Self as isize, std::sync::atomic::Ordering::SeqCst);
    }

    fn cancel_peek_timer(&mut self) {
        self.peek_pending_hwnd = None;
        self.peek_gen = self.peek_gen.wrapping_add(1);
        unsafe {
            let _ = KillTimer(self.hwnd, THUMB_PEEK_TIMER_ID);
        }
    }

    fn end_peek_now(&mut self) {
        self.cancel_peek_timer();
        if let Some(prev) = self.peek_active_hwnd.take() {
            let pt = self.peek_active_type;
            let _ = call_dwmp_live_preview(false, HWND(prev as *mut _), self.hwnd, pt);
        }
    }

    fn schedule_peek(&mut self, target_hwnd: isize) {
        if !self.aero_peek_enabled || target_hwnd == 0 {
            return;
        }
        if !unsafe { IsWindow(HWND(target_hwnd as *mut _)).as_bool() } {
            self.end_peek_now();
            return;
        }
        if self.peek_active_hwnd == Some(target_hwnd) && self.peek_pending_hwnd.is_none() {
            return;
        }
        if self.peek_pending_hwnd == Some(target_hwnd) {
            return;
        }
        self.peek_gen = self.peek_gen.wrapping_add(1);
        self.peek_pending_hwnd = Some(target_hwnd);
        let delay = if self.peek_active_hwnd.is_some() {
            PEEK_SWITCH_DEBOUNCE_MS
        } else {
            PEEK_ENTER_DELAY_MS
        };
        unsafe {
            let _ = SetTimer(self.hwnd, THUMB_PEEK_TIMER_ID, delay, None);
        }
    }

    fn on_peek_timer(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, THUMB_PEEK_TIMER_ID);
        }
        let Some(target) = self.peek_pending_hwnd.take() else {
            return;
        };
        if !self.visible || !self.aero_peek_enabled {
            return;
        }
        if !unsafe { IsWindow(HWND(target as *mut _)).as_bool() } {
            self.end_peek_now();
            return;
        }
        let target_h = HWND(target as *mut _);
        if let Some(prev) = self.peek_active_hwnd.take() {
            if prev != target {
                let _ = call_dwmp_live_preview(
                    false,
                    HWND(prev as *mut _),
                    self.hwnd,
                    self.peek_active_type,
                );
            }
        }
        for pt in [1u32, 3u32] {
            let hr = call_dwmp_live_preview(true, target_h, self.hwnd, pt);
            if hr >= 0 {
                self.peek_active_hwnd = Some(target);
                self.peek_active_type = pt;
                return;
            }
        }
    }

    fn redraw_cards(&mut self) -> bool {
        if self.slots.is_empty() {
            return false;
        }
        let pal = self.last_pal;
        let hovered_idx = self.hovered_idx;
        let hovered_close = self.hovered_close;
        let list_mode = self.list_mode;
        self.max_scroll = if list_mode {
            (self.content_h_log - self.total_h_log).max(0.0)
        } else {
            0.0
        };
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
        let scroll_off = if list_mode { self.scroll_y } else { 0.0 };
        let engine = &self.engine;
        let mut presented_ok = false;

        for pass in 0..2 {
            if self.surface.device_generation != self.surface_gen {
                self.surface_gen = self.surface.device_generation;
                self.icons.clear();
            }
            self.surface.begin_draw(self.scale);
            let dc = &self.surface.dc;
            let outer_r = 8.0f32;
            draw_flyout_surface(
                dc,
                self.total_w_log,
                self.total_h_log,
                pal.flyout_tint,
                &pal,
                self.last_material,
            );

            let clip_geom = unsafe {
                engine
                    .d2d_factory
                    .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 1.0,
                            top: 1.0,
                            right: (self.total_w_log - 1.0).max(2.0),
                            bottom: (self.total_h_log - 1.0).max(2.0),
                        },
                        radiusX: (outer_r - 1.0).max(2.0),
                        radiusY: (outer_r - 1.0).max(2.0),
                    })
                    .ok()
                    .and_then(|g| g.cast::<ID2D1Geometry>().ok())
            };

            if list_mode {
                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: self.total_w_log,
                            bottom: self.total_h_log,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
            }

            for (i, slot) in self.slots.iter().enumerate() {
                let mut r = slot.card_rect;
                r.y -= scroll_off;
                if list_mode && (r.y + r.h <= 0.0 || r.y >= self.total_h_log) {
                    continue;
                }
                let is_hov = hovered_idx == Some(i);
                let is_close_hov = hovered_close == Some(i);

                if is_hov {
                    let hov_col = pal.card_hover.with_alpha((pal.card_hover.a * 0.65).clamp(0.06, 0.22));
                    if let Some(ref mask) = clip_geom {
                        let params = D2D1_LAYER_PARAMETERS1 {
                            contentBounds: D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: self.total_w_log,
                            bottom: self.total_h_log,
                        },
                        geometricMask: ManuallyDrop::new(Some(mask.clone())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    unsafe {
                        dc.PushLayer(&params, None);
                        fill_rect(dc, r.x, r.y, r.w, r.h, hov_col);
                        dc.PopLayer();
                        let mut p = params;
                        ManuallyDrop::drop(&mut p.geometricMask);
                        ManuallyDrop::drop(&mut p.opacityBrush);
                    }
                } else {
                    fill_rect(dc, r.x + 1.0, r.y + 1.0, (r.w - 2.0).max(1.0), (r.h - 2.0).max(1.0), hov_col);
                }
            } else if i > 0 && hovered_idx != Some(i - 1) {
                if list_mode {
                    fill_rect(dc, 10.0, r.y, (r.w - 20.0).max(1.0), 1.0, pal.border.with_alpha(0.24));
                } else {
                    fill_rect(dc, r.x, 8.0, 1.0, (r.h - 16.0).max(1.0), pal.border.with_alpha(0.24));
                }
            }

            let icon_x = r.x + 10.0;
            let icon_y = if list_mode { r.y + 9.0 } else { r.y + 7.5 };
            let title_y = if list_mode { r.y + 6.0 } else { r.y + 4.0 };
            let mut cr = slot.close_rect;
            cr.y -= scroll_off;
            let text_right = cr.x - 4.0;

            if let Some(bmp) = self.icons.get_or_extract(dc, &slot.exe_path, &slot.exe_path, slot.hwnd) {
                let dst = D2D_RECT_F {
                    left: icon_x,
                    top: icon_y,
                    right: icon_x + 15.0,
                    bottom: icon_y + 15.0,
                };
                draw_bitmap(dc, &bmp, dst);
                draw_trimmed_caption(
                    engine,
                    dc,
                    &slot.title,
                    icon_x + 21.0,
                    title_y,
                    (text_right - (icon_x + 21.0)).max(24.0),
                    22.0,
                    pal.text_primary,
                );
            } else {
                draw_trimmed_caption(
                    engine,
                    dc,
                    &slot.title,
                    icon_x,
                    title_y,
                    (text_right - icon_x).max(24.0),
                    22.0,
                    pal.text_primary,
                );
            }

            // Native Win11 behavior: show and allow close button ONLY on the hovered cell
            if is_hov {
                if is_close_hov {
                    fill_round_rect(dc, cr.x, cr.y, cr.w, cr.h, 4.0, pal.danger);
                }
                draw_text(
                    dc,
                    "\u{E8BB}",
                    &engine.fonts.icon_xs,
                    cr.x,
                    cr.y,
                    cr.w,
                    cr.h,
                    if is_close_hov {
                        Rgba::new(255, 255, 255, 1.0)
                    } else {
                        pal.text_primary
                    },
                );
            }
        }

            if list_mode {
                unsafe {
                    dc.PopAxisAlignedClip();
                }
                if self.max_scroll > 0.5 && self.content_h_log > self.total_h_log {
                    let track_h = (self.total_h_log - 12.0).max(20.0);
                    let thumb_h = (track_h * (self.total_h_log / self.content_h_log)).max(18.0);
                    let frac = (self.scroll_y / self.max_scroll).clamp(0.0, 1.0);
                    let ty = 6.0 + frac * (track_h - thumb_h);
                    fill_round_rect(
                        dc,
                        self.total_w_log - 10.0,
                        6.0,
                        6.0,
                        track_h,
                        3.0,
                        pal.border.with_alpha(0.22),
                    );
                    fill_round_rect(
                        dc,
                        self.total_w_log - 9.0,
                        ty,
                        4.0,
                        thumb_h,
                        2.0,
                        pal.text_secondary.with_alpha(if self.dragging_sb { 0.85 } else { 0.60 }),
                    );
                }
            }

            let ok = self.surface.end_and_present().is_ok();
            let need_retry = !ok || self.surface.needs_recover_redraw;
            self.surface.needs_recover_redraw = false;
            if !need_retry {
                presented_ok = true;
                break;
            }
            if pass == 0 {
                continue;
            }
        }
        presented_ok
    }

    pub fn refresh_theme_if_visible(&mut self, cfg: &crate::config::Config) {
        self.last_dark = cfg.is_dark();
        self.last_opacity = cfg.glass_opacity;
        self.last_material = cfg.material;
        self.last_pal = ThemePalette::from_config(cfg);
        if self.visible {
            let mat_sig = (self.last_dark, self.last_material);
            if self.last_mat_sig != Some(mat_sig) {
                apply_window_material(self.hwnd, self.last_dark, self.last_material, true);
                self.last_mat_sig = Some(mat_sig);
            }
            let _ = self.redraw_cards();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_for_windows(
        &mut self,
        _engine: &RenderEngine,
        key: &str,
        windows: &[LiveWindow],
        anchor_cx: i32,
        anchor_edge_y: i32,
        screen_bounds: RECT,
        scale: f32,
        edge: BarEdge,
        dark: bool,
        opacity: f32,
        material: BackdropMaterial,
        pal: ThemePalette,
        aero_peek_enabled: bool,
    ) {
        if windows.is_empty() {
            self.hide();
            return;
        }
        self.scale = scale;
        self.last_screen_bounds = screen_bounds;
        self.last_dark = dark;
        self.last_opacity = opacity;
        self.last_material = material;
        self.last_pal = pal;
        self.aero_peek_enabled = aero_peek_enabled;
        if !aero_peek_enabled {
            self.end_peek_now();
        }

        let max_cards = windows.len();
        let hwnds: Vec<isize> = windows.iter().take(max_cards).map(|w| w.hwnd).collect();
        let (max_avail_log, max_avail_h_log, pad_x_log, pad_y_log) =
            compute_thumb_avail_bounds(screen_bounds, scale);
        let (layout_res, geoms) = compute_thumbnail_layout_ex_in(&hwnds, max_avail_log, max_avail_h_log);
        self.list_mode = layout_res.list_mode;
        self.total_w_log = layout_res.total_w;
        self.total_h_log = layout_res.total_h;
        self.content_h_log = layout_res.content_h;
        self.max_scroll = if self.list_mode {
            (self.content_h_log - self.total_h_log).max(0.0)
        } else {
            0.0
        };
        let total_w = (self.total_w_log * scale).round() as i32;
        let total_h = (self.total_h_log * scale).round() as i32;

        let same_hwnds = self.anchor_key == key
            && self.slots.len() == hwnds.len()
            && self.slots.iter().zip(&hwnds).all(|(s, &h)| s.hwnd == h);
        if !same_hwnds {
            self.end_peek_now();
            self.unregister_thumbs();
            self.anchor_key = key.to_string();
            self.scroll_y = 0.0;
        } else {
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
        }

        let _ = self.surface.resize(total_w, total_h);
        let mat_sig = (dark, material);
        if self.last_mat_sig != Some(mat_sig) {
            apply_window_material(self.hwnd, dark, material, true);
            self.last_mat_sig = Some(mat_sig);
        }

        let wa_w_px = (screen_bounds.right - screen_bounds.left).max(0);
        let wa_h_px = (screen_bounds.bottom - screen_bounds.top).max(0);
        let pad_x = ((pad_x_log * scale).round() as i32).min((wa_w_px - total_w).max(0) / 2);
        let pad_y = ((pad_y_log * scale).round() as i32).min((wa_h_px - total_h).max(0) / 2);
        let px = (anchor_cx - total_w / 2).clamp(
            screen_bounds.left + pad_x,
            (screen_bounds.right - total_w - pad_x).max(screen_bounds.left + pad_x),
        );
        let py = match edge {
            BarEdge::Top => (anchor_edge_y + pad_y).clamp(
                screen_bounds.top + pad_y,
                (screen_bounds.bottom - total_h - pad_y).max(screen_bounds.top + pad_y),
            ),
            BarEdge::Bottom => (anchor_edge_y - total_h - pad_y).clamp(
                screen_bounds.top + pad_y,
                (screen_bounds.bottom - total_h - pad_y).max(screen_bounds.top + pad_y),
            ),
        };

        if self.slots.is_empty() {
            for (i, w) in windows.iter().take(max_cards).enumerate() {
                let (card_rect, close_rect, thumb_rect) = geoms[i];
                self.slots.push(ThumbSlot {
                    hwnd: w.hwnd,
                    exe_path: w.exe_path.clone(),
                    card_rect,
                    close_rect,
                    thumb_rect,
                    title: w.title.clone(),
                    thumb_handle: 0,
                });
            }
        } else {
            for (i, w) in windows.iter().take(max_cards).enumerate() {
                let (card_rect, close_rect, thumb_rect) = geoms[i];
                self.slots[i].title = w.title.clone();
                self.slots[i].exe_path = w.exe_path.clone();
                self.slots[i].card_rect = card_rect;
                self.slots[i].close_rect = close_rect;
                self.slots[i].thumb_rect = thumb_rect;
            }
        }
        self.sync_slot_dwm_thumbnails();

        if !self.redraw_cards() && !self.visible {
            self.hide();
            return;
        }

        let _lock = enter_wndproc_lock(&THUMB_LOCK);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                px,
                py,
                total_w,
                total_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            if !self.list_mode {
                Self::update_all_dwm_thumbnails(&self.slots, scale);
            }
        }
        self.visible = true;
    }

    fn sync_slot_dwm_thumbnails(&mut self) {
        if self.list_mode {
            self.end_peek_now();
            for s in &mut self.slots {
                if s.thumb_handle != 0 {
                    unsafe {
                        let _ = DwmUnregisterThumbnail(s.thumb_handle);
                    }
                    s.thumb_handle = 0;
                }
            }
        } else {
            for s in &mut self.slots {
                if s.thumb_handle == 0 {
                    s.thumb_handle = unsafe {
                        DwmRegisterThumbnail(self.hwnd, HWND(s.hwnd as *mut _)).unwrap_or(0)
                    };
                }
            }
        }
    }

    unsafe fn update_all_dwm_thumbnails(slots: &[ThumbSlot], scale: f32) {
        for slot in slots {
            if slot.thumb_handle == 0 {
                continue;
            }
            let tr = slot.thumb_rect;
            let avail_w = (tr.w * scale).round() as i32;
            let avail_h = (tr.h * scale).round() as i32;
            if avail_w < 8 || avail_h < 8 {
                continue;
            }
            let src_sz = DwmQueryThumbnailSourceSize(slot.thumb_handle)
                .unwrap_or(SIZE { cx: avail_w, cy: avail_h });

            let target = HWND(slot.hwnd as *mut _);
            let mut win_rc = RECT::default();
            let mut crop_opt = None;
            if GetWindowRect(target, &mut win_rc).is_ok() {
                let mut ext_rc = win_rc;
                if DwmGetWindowAttribute(
                    target,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut ext_rc as *mut _ as *mut _,
                    std::mem::size_of::<RECT>() as u32,
                )
                .is_ok()
                {
                    crop_opt = compute_thumbnail_source_crop(win_rc, ext_rc, src_sz);
                }
            }

            let (eff_w, eff_h) = if let Some(cr) = crop_opt {
                ((cr.right - cr.left).max(1), (cr.bottom - cr.top).max(1))
            } else {
                (src_sz.cx.max(1), src_sz.cy.max(1))
            };
            let ratio = (avail_w as f32 / eff_w as f32)
                .min(avail_h as f32 / eff_h as f32)
                .min(1.0);
            let dw = ((eff_w as f32 * ratio) as i32).max(20);
            let dh = ((eff_h as f32 * ratio) as i32).max(20);
            let dx = (tr.x * scale).round() as i32 + (avail_w - dw) / 2;
            let dy = (tr.y * scale).round() as i32 + (avail_h - dh) / 2;

            let mut flags = DWM_TNP_RECTDESTINATION
                | DWM_TNP_VISIBLE
                | DWM_TNP_OPACITY
                | DWM_TNP_SOURCECLIENTAREAONLY;
            if crop_opt.is_some() {
                flags |= DWM_TNP_RECTSOURCE;
            }
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: flags,
                rcDestination: RECT {
                    left: dx,
                    top: dy,
                    right: dx + dw,
                    bottom: dy + dh,
                },
                rcSource: crop_opt.unwrap_or_default(),
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
            };
            let _ = DwmUpdateThumbnailProperties(slot.thumb_handle, &props);
        }
    }

    fn scrollbar_metrics(&self) -> Option<(f32, f32, f32)> {
        if !(self.list_mode && self.max_scroll > 0.5 && self.content_h_log > self.total_h_log) {
            return None;
        }
        let track_h = (self.total_h_log - 12.0).max(0.0);
        if track_h < 6.0 {
            return None;
        }
        let min_thumb_h = track_h.min(18.0);
        let thumb_h = (track_h * (self.total_h_log / self.content_h_log)).clamp(min_thumb_h, track_h);
        let frac = (self.scroll_y / self.max_scroll).clamp(0.0, 1.0);
        let ty = 6.0 + frac * (track_h - thumb_h);
        Some((track_h, thumb_h, ty))
    }

    pub fn handle_move(&mut self, x: f32, y: f32) {
        if self.dragging_sb {
            if let Some((track_h, thumb_h, _)) = self.scrollbar_metrics() {
                let travel = (track_h - thumb_h).max(1.0);
                let frac = ((y - 6.0 - self.sb_grab_offset_y) / travel).clamp(0.0, 1.0);
                let next = frac * self.max_scroll;
                if (next - self.scroll_y).abs() > 0.1 {
                    self.scroll_y = next;
                    self.hovered_idx = None;
                    self.hovered_close = None;
                    let _ = self.redraw_cards();
                }
            }
            return;
        }
        let cy = if self.list_mode { y + self.scroll_y } else { y };
        let in_sb = self.scrollbar_metrics().is_some() && x >= self.total_w_log - 14.0;
        let ni = if !in_sb && y >= 0.0 && y <= self.total_h_log {
            self.slots.iter().position(|s| s.card_rect.contains(x, cy))
        } else {
            None
        };
        let nc = ni.and_then(|i| {
            if self.slots[i].close_rect.contains(x, cy) {
                Some(i)
            } else {
                None
            }
        });

        if ni != self.hovered_idx || nc != self.hovered_close {
            self.hovered_idx = ni;
            self.hovered_close = nc;
            if !self.redraw_cards() && !self.visible {
                self.hide();
                return;
            }
        }

        if let Some(i) = ni {
            if nc.is_some() {
                self.end_peek_now();
            } else {
                self.schedule_peek(self.slots[i].hwnd);
            }
        } else {
            self.end_peek_now();
        }
    }

    pub fn handle_down(&mut self, x: f32, y: f32) {
        if let Some((track_h, thumb_h, ty)) = self.scrollbar_metrics() {
            if x >= self.total_w_log - 14.0 && y >= 0.0 && y <= self.total_h_log {
                self.pressed_target = None;
                self.dragging_sb = true;
                if y >= ty && y <= ty + thumb_h {
                    self.sb_grab_offset_y = y - ty;
                } else {
                    self.sb_grab_offset_y = thumb_h * 0.5;
                    let travel = (track_h - thumb_h).max(1.0);
                    let frac = ((y - 6.0 - self.sb_grab_offset_y) / travel).clamp(0.0, 1.0);
                    self.scroll_y = frac * self.max_scroll;
                }
                let _ = self.redraw_cards();
                return;
            }
        }
        let cy = if self.list_mode { y + self.scroll_y } else { y };
        if y >= 0.0 && y <= self.total_h_log {
            if let Some(i) = self.slots.iter().position(|s| s.card_rect.contains(x, cy)) {
                let is_close =
                    self.hovered_idx == Some(i) && self.slots[i].close_rect.contains(x, cy);
                self.pressed_target = Some((self.slots[i].hwnd, is_close));
            } else {
                self.pressed_target = None;
            }
        } else {
            self.pressed_target = None;
        }
    }

    fn close_slot_and_notify(&mut self, i: usize) {
        self.end_peek_now();
        let slot = self.slots.remove(i);
        close_hwnd(slot.hwnd);
        unsafe {
            if slot.thumb_handle != 0 {
                let _ = DwmUnregisterThumbnail(slot.thumb_handle);
            }
            if !self.notify_hwnd.0.is_null() {
                let _ = PostMessageW(
                    self.notify_hwnd,
                    WM_APP_THUMB_CLOSED_WIN,
                    WPARAM(slot.hwnd as usize),
                    LPARAM(0),
                );
            }
        }
        if self.slots.is_empty() {
            self.hide();
        } else {
            let hwnds: Vec<isize> = self.slots.iter().map(|s| s.hwnd).collect();
            let sb = self.last_screen_bounds;
            let (max_w, max_h, pad_x_log, pad_y_log) = compute_thumb_avail_bounds(sb, self.scale);
            let (layout_res, geoms) = compute_thumbnail_layout_ex_in(&hwnds, max_w, max_h);
            self.list_mode = layout_res.list_mode;
            self.total_w_log = layout_res.total_w;
            self.total_h_log = layout_res.total_h;
            self.content_h_log = layout_res.content_h;
            self.max_scroll = if self.list_mode {
                (self.content_h_log - self.total_h_log).max(0.0)
            } else {
                0.0
            };
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
            for (k, s) in self.slots.iter_mut().enumerate() {
                let (card_rect, close_rect, thumb_rect) = geoms[k];
                s.card_rect = card_rect;
                s.close_rect = close_rect;
                s.thumb_rect = thumb_rect;
            }
            self.sync_slot_dwm_thumbnails();
            let sc = self.scale.max(0.5);
            let w_px = (self.total_w_log * sc).round() as i32;
            let h_px = (self.total_h_log * sc).round() as i32;
            let _ = self.surface.resize(w_px, h_px);
            self.hovered_idx = None;
            self.hovered_close = None;
            if !self.redraw_cards() && !self.visible {
                self.hide();
                return;
            }
            let wa_w_px = (sb.right - sb.left).max(0);
            let wa_h_px = (sb.bottom - sb.top).max(0);
            let pad_x = ((pad_x_log * sc).round() as i32).min((wa_w_px - w_px).max(0) / 2);
            let pad_y = ((pad_y_log * sc).round() as i32).min((wa_h_px - h_px).max(0) / 2);
            let mut cur_rc = RECT::default();
            let (cur_x, cur_y) = if unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetWindowRect(self.hwnd, &mut cur_rc)
            }
            .is_ok()
            {
                (cur_rc.left, cur_rc.top)
            } else {
                (sb.left + pad_x, sb.top + pad_y)
            };
            let nx = cur_x.clamp(sb.left + pad_x, (sb.right - w_px - pad_x).max(sb.left + pad_x));
            let ny = cur_y.clamp(sb.top + pad_y, (sb.bottom - h_px - pad_y).max(sb.top + pad_y));
            unsafe {
                let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, nx, ny, w_px, h_px, SWP_NOACTIVATE);
                if !self.list_mode {
                    Self::update_all_dwm_thumbnails(&self.slots, self.scale);
                }
            }
        }
    }

    pub fn handle_click(&mut self, x: f32, y: f32) {
        if self.dragging_sb {
            self.dragging_sb = false;
            let _ = self.redraw_cards();
            return;
        }
        let Some((down_hwnd, down_close)) = self.pressed_target.take() else {
            return;
        };
        let cy = if self.list_mode { y + self.scroll_y } else { y };
        if y < 0.0 || y > self.total_h_log {
            return;
        }
        let Some(i) = self.slots.iter().position(|s| s.card_rect.contains(x, cy)) else {
            return;
        };
        if self.slots[i].hwnd != down_hwnd {
            return;
        }
        let rel_close = self.hovered_idx == Some(i) && self.slots[i].close_rect.contains(x, cy);
        if down_close && rel_close {
            self.close_slot_and_notify(i);
            return;
        }
        if !down_close && !rel_close {
            let h = self.slots[i].hwnd;
            self.end_peek_now();
            force_activate_window(HWND(h as *mut _));
            self.hide();
        }
    }

    pub fn set_middle_click_close(&mut self, enabled: bool) {
        self.middle_click_close = enabled;
    }

    pub fn handle_middle_click(&mut self, x: f32, y: f32) {
        if !self.middle_click_close {
            return;
        }
        if self.scrollbar_metrics().is_some() && x >= self.total_w_log - 14.0 {
            return;
        }
        let cy = if self.list_mode { y + self.scroll_y } else { y };
        if y < 0.0 || y > self.total_h_log {
            return;
        }
        if let Some(i) = self.slots.iter().position(|s| s.card_rect.contains(x, cy)) {
            self.close_slot_and_notify(i);
        }
    }

    pub fn take_pending_rclick(&mut self) -> Option<(isize, POINT)> {
        self.pending_rclick.take()
    }

    pub fn screen_rect(&self) -> Option<RECT> {
        if !self.visible {
            return None;
        }
        let mut rc = RECT::default();
        unsafe { GetWindowRect(self.hwnd, &mut rc).ok().map(|()| rc) }
    }

    pub fn handle_rclick(&mut self, x: f32, y: f32) {
        if self.scrollbar_metrics().is_some() && x >= self.total_w_log - 14.0 {
            return;
        }
        let cy = if self.list_mode { y + self.scroll_y } else { y };
        if y < 0.0 || y > self.total_h_log {
            return;
        }
        let Some(i) = self.slots.iter().position(|s| s.card_rect.contains(x, cy)) else {
            return;
        };
        let hwnd = self.slots[i].hwnd;
        if hwnd == 0 {
            return;
        }
        self.end_peek_now();
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            self.pending_rclick = Some((hwnd, pt));
            if !self.notify_hwnd.0.is_null() {
                let _ = PostMessageW(self.notify_hwnd, WM_APP_THUMB_RCLICK, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn contains_screen_pt(&self, pt: POINT) -> bool {
        self.contains_or_near_screen_pt(pt, 0)
    }

    pub fn contains_or_near_screen_pt(&self, pt: POINT, margin_px: i32) -> bool {
        if !self.visible {
            return false;
        }
        let mut rc = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &mut rc).is_ok() {
                return pt.x >= rc.left - margin_px
                    && pt.x <= rc.right + margin_px
                    && pt.y >= rc.top - margin_px
                    && pt.y <= rc.bottom + margin_px;
            }
        }
        false
    }

    pub fn hide(&mut self) {
        self.end_peek_now();
        self.dragging_sb = false;
        self.pressed_target = None;
        self.unregister_thumbs();
        if self.visible {
            self.visible = false;
            let _lock = enter_wndproc_lock(&THUMB_LOCK);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.anchor_key.clear();
        self.surface.shrink_for_hide();
    }

    fn unregister_thumbs(&mut self) {
        unsafe {
            for s in &self.slots {
                if s.thumb_handle != 0 {
                    let _ = DwmUnregisterThumbnail(s.thumb_handle);
                }
            }
        }
        self.slots.clear();
        self.hovered_idx = None;
        self.hovered_close = None;
    }
}

impl Drop for ThumbnailPopup {
    fn drop(&mut self) {
        self.end_peek_now();
        let _lock = enter_wndproc_lock(&THUMB_LOCK);
        THUMB_ACTIVE_PTR.store(0, std::sync::atomic::Ordering::SeqCst);
        self.unregister_thumbs();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

thread_local! {
    static THUMB_LOCK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

unsafe extern "system" fn thumb_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT {
        let _ = ValidateRect(hwnd, None);
        return LRESULT(0);
    }
    let Some(_lock) = try_enter_wndproc_lock(&THUMB_LOCK) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    let raw = THUMB_ACTIVE_PTR.load(std::sync::atomic::Ordering::Relaxed);
    if raw != 0 {
        let pop = &mut *(raw as *mut ThumbnailPopup);
        let sc = pop.scale.max(1.0);
        if msg == WM_SETCURSOR {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let idc = if pop.hovered_idx.is_some() || pop.hovered_close.is_some() {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                let _ = SetCursor(LoadCursorW(None, idc).unwrap_or_default());
                return LRESULT(1);
            }
        } else if msg == WM_TIMER && wparam.0 == THUMB_PEEK_TIMER_ID {
            pop.on_peek_timer();
            return LRESULT(0);
        } else if msg == WM_LBUTTONDOWN {
            let _ = SetCapture(hwnd);
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            pop.handle_down(x, y);
            return LRESULT(0);
        } else if msg == WM_MOUSEMOVE {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            pop.handle_move(x, y);
            return LRESULT(0);
        } else if msg == WM_MOUSELEAVE {
            pop.end_peek_now();
            pop.pressed_target = None;
            pop.hovered_idx = None;
            pop.hovered_close = None;
            let _ = pop.redraw_cards();
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            if !pop.contains_screen_pt(pt) {
                if !pop.notify_hwnd.0.is_null() {
                    let _ = PostMessageW(pop.notify_hwnd, WM_APP_THUMB_MOUSE_LEAVE, WPARAM(0), LPARAM(0));
                } else {
                    pop.hide();
                }
            }
            return LRESULT(0);
        } else if msg == WM_CANCELMODE || msg == WM_CAPTURECHANGED {
            pop.end_peek_now();
            pop.dragging_sb = false;
            pop.pressed_target = None;
            return LRESULT(0);
        } else if msg == WM_LBUTTONUP {
            let _ = ReleaseCapture();
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            pop.handle_click(x, y);
            return LRESULT(0);
        } else if msg == WM_RBUTTONUP {
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            pop.handle_rclick(x, y);
            return LRESULT(0);
        } else if msg == WM_MBUTTONUP {
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            pop.handle_middle_click(x, y);
            return LRESULT(0);
        } else if msg == WM_MOUSEWHEEL {
            if pop.list_mode && pop.max_scroll > 0.5 {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let step = -(delta as f32 / 120.0) * 34.0;
                let next = (pop.scroll_y + step).clamp(0.0, pop.max_scroll);
                if (next - pop.scroll_y).abs() > 0.1 {
                    pop.scroll_y = next;
                    pop.hovered_idx = None;
                    pop.hovered_close = None;
                    let _ = pop.redraw_cards();
                }
            }
            return LRESULT(0);
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_source_crop_strips_dwm_shadow_margins() {
        let win_rc = RECT {
            left: 100,
            top: 200,
            right: 1100,
            bottom: 900,
        };
        let ext_rc = RECT {
            left: 108,
            top: 200,
            right: 1092,
            bottom: 892,
        };
        let crop = compute_thumbnail_source_crop(win_rc, ext_rc, SIZE { cx: 1000, cy: 700 }).unwrap();
        assert_eq!(crop.left, 8);
        assert_eq!(crop.top, 0);
        assert_eq!(crop.right, 992);
        assert_eq!(crop.bottom, 692);
        assert!(compute_thumbnail_source_crop(win_rc, win_rc, SIZE { cx: 1000, cy: 700 }).is_none());
    }

    #[test]
    fn single_layer_layout_is_flush_without_outer_pad_or_gaps() {
        let (res, geoms) = compute_thumbnail_layout_ex(&[0, 0], 1200.0);
        assert!(!res.list_mode);
        assert_eq!(geoms.len(), 2);
        let (c0, _, _) = geoms[0];
        let (c1, _, _) = geoms[1];
        assert_eq!(c0.x, 0.0);
        assert_eq!(c0.y, 0.0);
        assert_eq!(c0.h, res.total_h);
        assert!((c1.x - c0.w).abs() < 0.01);
        assert!((c0.w + c1.w - res.total_w).abs() < 0.01);
    }

    #[test]
    fn list_mode_triggers_above_six_windows() {
        let (res, geoms) = compute_thumbnail_layout_ex(&[0; 7], 1200.0);
        assert!(res.list_mode);
        assert_eq!(geoms.len(), 7);
        assert_eq!(geoms[0].0.x, 0.0);
        assert_eq!(geoms[0].0.w, res.total_w);
    }

    #[test]
    fn list_mode_above_ten_windows_preserves_all_and_scrolls() {
        let (res, geoms) = compute_thumbnail_layout_ex(&[0; 12], 1200.0);
        assert!(res.list_mode);
        assert_eq!(geoms.len(), 12);
        assert_eq!(res.total_h, 340.0);
        let max_scroll = (res.content_h - res.total_h).max(0.0);
        assert!((max_scroll - 68.0).abs() < 0.01);
        let last_bottom_after_scroll = geoms[11].0.y + geoms[11].0.h - max_scroll;
        assert!((last_bottom_after_scroll - res.total_h).abs() < 0.01);
    }

    #[test]
    fn list_mode_clamps_to_short_300_dip_work_area_and_reaches_last() {
        let (res, geoms) = compute_thumbnail_layout_ex_in(&[0; 12], 280.0, 220.0);
        assert!(res.list_mode);
        assert!(res.total_h <= 220.0);
        assert_eq!(geoms.len(), 12);
        let max_scroll = (res.content_h - res.total_h).max(0.0);
        let last_bottom = geoms[11].0.y + geoms[11].0.h - max_scroll;
        assert!((last_bottom - res.total_h).abs() < 0.01);
    }

    #[test]
    fn closing_from_list_to_single_card_in_640x60_stays_clamped_and_exits_list_mode() {
        let sb = RECT {
            left: 0,
            top: 0,
            right: 640,
            bottom: 60,
        };
        let (max_w, max_h, _, _) = compute_thumb_avail_bounds(sb, 1.0);
        assert!((max_h - 40.0).abs() < 0.01);
        let (res2, _) = compute_thumbnail_layout_ex_in(&[1, 2], max_w, max_h);
        assert!(res2.list_mode);
        assert!(res2.total_h <= 40.01);
        let (res1, geoms1) = compute_thumbnail_layout_ex_in(&[1], max_w, max_h);
        assert!(!res1.list_mode);
        assert!(res1.total_h <= 40.01);
        assert_eq!(geoms1.len(), 1);
    }
}

fn compute_thumb_avail_bounds(screen_bounds: RECT, scale: f32) -> (f32, f32, f32, f32) {
    let sc = scale.max(0.5);
    let wa_w_log = (screen_bounds.right - screen_bounds.left) as f32 / sc;
    let wa_h_log = (screen_bounds.bottom - screen_bounds.top) as f32 / sc;
    let pad_x_log = (wa_w_log / 6.0).clamp(0.0, 10.0);
    let pad_y_log = (wa_h_log / 6.0).clamp(0.0, 10.0);
    let max_w = (wa_w_log * 0.90)
        .min(wa_w_log - pad_x_log * 2.0)
        .max(1.0);
    let max_h = (wa_h_log - pad_y_log * 2.0).clamp(1.0, 340.0);
    (max_w, max_h, pad_x_log, pad_y_log)
}
