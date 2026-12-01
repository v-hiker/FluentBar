pub mod almanac;
pub mod calendar;
pub mod context_menu;
pub mod ime_switcher;
pub mod launcher;
pub mod monitor_panel;
pub mod notifications;
pub mod quick_settings;
pub mod start_menu;
pub mod task_view;
pub(crate) mod win_x;

use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_LBUTTON, VK_MBUTTON,
    VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCaretBlinkTime, GetCursorPos,
    GetWindowRect, KillTimer, LoadCursorW, RegisterClassW, SetCursor, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, CREATESTRUCTW, GWLP_USERDATA, HTCLIENT, HWND_TOPMOST, IDC_ARROW,
    IDC_HAND, IDC_IBEAM, IDC_SIZEALL, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED, WM_CHAR,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

use crate::config::{BackdropMaterial, BarEdge, Config};
use crate::native::{apply_window_material, to_wide, MonitorDesc};
use crate::native::text_input::Utf16Input;
use crate::render::motion::Spring;
use crate::render::{DCompSurface, RenderEngine};
use crate::services::indexer::{eval_math, IndexStore, SearchEntry};

#[derive(Default)]
struct CachedSearch<const LIMIT: usize> {
    query: String,
    generation: Option<u64>,
    entries: Vec<SearchEntry>,
    calculation: Option<String>,
}

impl<const LIMIT: usize> CachedSearch<LIMIT> {
    fn refresh(&mut self, index: &IndexStore, query: &str) {
        if self.generation == Some(index.generation) && self.query == query {
            return;
        }
        self.entries = index.search(query, LIMIT);
        self.calculation = eval_math(query).map(|v| v.to_string());
        query.clone_into(&mut self.query);
        self.generation = Some(index.generation);
    }
}

const POP_ANIM_TIMER: usize = 9001;
const POP_OUTSIDE_CLICK_TIMER: usize = 9002;
const POP_RETRY_TIMER: usize = 9003;
const POP_CARET_TIMER: usize = 9004;
const POP_REFRESH_TIMER: usize = 9005;

pub fn is_point_outside_rect(pt: POINT, rc: RECT) -> bool {
    pt.x < rc.left || pt.x >= rc.right || pt.y < rc.top || pt.y >= rc.bottom
}

unsafe fn any_mouse_button_down() -> bool {
    (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0
        || (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0
        || (GetAsyncKeyState(VK_MBUTTON.0 as i32) as u16 & 0x8000) != 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupCursor {
    Arrow,
    Hand,
    IBeam,
    SizeAll,
}

unsafe fn load_popup_cursor(cursor: PopupCursor) -> windows::Win32::UI::WindowsAndMessaging::HCURSOR {
    let id = match cursor {
        PopupCursor::Arrow => IDC_ARROW,
        PopupCursor::Hand => IDC_HAND,
        PopupCursor::IBeam => IDC_IBEAM,
        PopupCursor::SizeAll => IDC_SIZEALL,
    };
    LoadCursorW(None, id).unwrap_or_default()
}

pub enum PopupEvent {
    Access(crate::accessibility::Request),
    Move(f32, f32),
    Down(f32, f32),
    Up(f32, f32),
    RightUp(f32, f32),
    Leave,
    Cancel,
    Wheel(i16),
    Char(char),
    KeyDown(u16),
    Deactivate,
    AnimTick,
    RecoverRedraw,
    CaretTick,
    RefreshTick,
}

pub struct PopupHost {
    pub hwnd: HWND,
    pub surface: DCompSurface,
    pub visible: bool,
    pub closing: bool,
    pub last_deactivated_at: Option<Instant>,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub x: i32,
    pub y: i32,
    pub refresh_hz: u32,
    pub pop_spring: Spring,
    pub slide_dir: f32, // +1 from bottom, -1 from top
    pub anchor_rel_x: f32,
    last_tick: Instant,
    last_mat_sig: Option<(bool, BackdropMaterial, bool)>,
    last_placed_rect: Option<(i32, i32, i32, i32)>,
    recover_retries: u8,
    refresh_timer_ms: Option<u32>,
    pub pending_show: Option<(bool, bool)>,
}

type PopupCallback = unsafe fn(usize, PopupEvent);

struct HostUserData {
    tag: usize,
    cb: PopupCallback,
    scale: f32,
    prev_btn_down: bool,
    tracking_mouse: bool,
    cursor: PopupCursor,
    text_input: Utf16Input,
}

impl PopupHost {
    pub fn new(
        engine: &RenderEngine,
        class_name: &str,
        width: i32,
        height: i32,
        tag: usize,
        cb: PopupCallback,
    ) -> windows::core::Result<Self> {
        unsafe {
            let cls = to_wide(class_name);
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(popup_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let ud = Box::new(HostUserData {
                tag,
                cb,
                scale: 1.0,
                prev_btn_down: false,
                tracking_mouse: false,
                cursor: PopupCursor::Arrow,
                text_input: Utf16Input::default(),
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                PCWSTR(cls.as_ptr()),
                PCWSTR(cls.as_ptr()),
                WS_POPUP,
                0,
                0,
                width,
                height,
                None,
                None,
                hinst,
                Some(Box::into_raw(ud) as *const _),
            )?;
            let surface = DCompSurface::new_popup(engine, hwnd, 1, 1)?;
            apply_window_material(hwnd, true, BackdropMaterial::Mica, true);
            let _ = ShowWindow(hwnd, SW_HIDE);
            Ok(Self {
                hwnd,
                surface,
                visible: false,
                closing: false,
                last_deactivated_at: None,
                width,
                height,
                scale: 1.0,
                x: 0,
                y: 0,
                refresh_hz: 60,
                pop_spring: Spring::pop(1.0),
                slide_dir: 1.0,
                anchor_rel_x: 0.5,
                last_tick: Instant::now(),
                last_mat_sig: Some((true, BackdropMaterial::Mica, true)),
                last_placed_rect: None,
                recover_retries: 0,
                refresh_timer_ms: None,
                pending_show: None,
            })
        }
    }

    pub fn compute_clamped_viewport(pref_w: i32, pref_h: i32, mon: &MonitorDesc) -> (i32, i32) {
        let sc = mon.scale().max(1.0);
        let wa = mon.work_area();
        let wa_w_log = ((wa.right - wa.left) as f32 / sc).floor().max(1.0);
        let wa_h_log = ((wa.bottom - wa.top) as f32 / sc).floor().max(1.0);
        let mx = (wa_w_log / 6.0).clamp(0.0, 10.0) * 2.0;
        let my = (wa_h_log / 6.0).clamp(0.0, 10.0) * 2.0;
        let max_w = (wa_w_log - mx).floor().max(1.0) as i32;
        let max_h = (wa_h_log - my).floor().max(1.0) as i32;
        (pref_w.min(max_w).max(1), pref_h.min(max_h).max(1))
    }

    pub fn set_size_and_place(
        &mut self,
        w_log: i32,
        h_log: i32,
        anchor: POINT,
        mon: &MonitorDesc,
        center_x: bool,
        cfg: &Config,
    ) {
        self.scale = mon.scale();
        self.refresh_hz = mon.refresh_hz;
        let w = ((w_log as f32) * self.scale).round() as i32;
        let h = ((h_log as f32) * self.scale).round() as i32;
        self.width = w;
        self.height = h;
        let _ = self.surface.resize(w, h);
        let wa = mon.work_area();
        let wa_w_px = (wa.right - wa.left).max(0);
        let wa_h_px = (wa.bottom - wa.top).max(0);
        let pad_x = (((wa_w_px as f32 / 6.0).clamp(0.0, 10.0 * self.scale)).round() as i32)
            .min((wa_w_px - w).max(0) / 2);
        let pad_y = (((wa_h_px as f32 / 6.0).clamp(0.0, 10.0 * self.scale)).round() as i32)
            .min((wa_h_px - h).max(0) / 2);

        let x = if center_x {
            (anchor.x - w / 2).clamp(wa.left + pad_x, (wa.right - w - pad_x).max(wa.left + pad_x))
        } else {
            (anchor.x - w - pad_x).clamp(wa.left + pad_x, (wa.right - w - pad_x).max(wa.left + pad_x))
        };

        let y = match cfg.bar_edge {
            BarEdge::Top => {
                self.slide_dir = -1.0;
                (anchor.y + pad_y).clamp(wa.top + pad_y, (wa.bottom - h - pad_y).max(wa.top + pad_y))
            }
            BarEdge::Bottom => {
                self.slide_dir = 1.0;
                (anchor.y - h - pad_y).clamp(wa.top + pad_y, (wa.bottom - h - pad_y).max(wa.top + pad_y))
            }
        };
        self.x = x;
        self.y = y;
        self.anchor_rel_x = ((anchor.x - x) as f32 / (w.max(1) as f32)).clamp(0.06, 0.94);

        unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut HostUserData;
            if !ptr.is_null() {
                (*ptr).scale = self.scale;
            }
        }
        let mat_sig = (cfg.is_dark(), cfg.material, true);
        if self.last_mat_sig != Some(mat_sig) {
            apply_window_material(self.hwnd, mat_sig.0, mat_sig.1, mat_sig.2);
            self.last_mat_sig = Some(mat_sig);
        }
    }

    pub fn set_size_and_place_menu(
        &mut self,
        w_log: i32,
        h_log: i32,
        anchor: POINT,
        align_bottom: bool,
        mon: &MonitorDesc,
        cfg: &Config,
    ) {
        self.scale = mon.scale();
        self.refresh_hz = mon.refresh_hz;
        let w = ((w_log as f32) * self.scale).round() as i32;
        let h = ((h_log as f32) * self.scale).round() as i32;
        self.width = w;
        self.height = h;
        let _ = self.surface.resize(w, h);
        let wa = mon.work_area();
        let wa_w_px = (wa.right - wa.left).max(0);
        let wa_h_px = (wa.bottom - wa.top).max(0);
        let pad_x = (((wa_w_px as f32 / 6.0).clamp(0.0, 6.0 * self.scale)).round() as i32)
            .min((wa_w_px - w).max(0) / 2);
        let pad_y = (((wa_h_px as f32 / 6.0).clamp(0.0, 6.0 * self.scale)).round() as i32)
            .min((wa_h_px - h).max(0) / 2);

        let x = anchor
            .x
            .clamp(wa.left + pad_x, (wa.right - w - pad_x).max(wa.left + pad_x));
        let mut y = if align_bottom { anchor.y - h } else { anchor.y };
        if !align_bottom && y + h > wa.bottom - pad_y {
            y = anchor.y - h;
        } else if align_bottom && y < wa.top + pad_y {
            y = anchor.y;
        }
        y = y.clamp(wa.top + pad_y, (wa.bottom - h - pad_y).max(wa.top + pad_y));

        self.slide_dir = if align_bottom { 1.0 } else { -1.0 };
        self.x = x;
        self.y = y;
        self.anchor_rel_x = ((anchor.x - x) as f32 / (w.max(1) as f32)).clamp(0.06, 0.94);

        unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut HostUserData;
            if !ptr.is_null() {
                (*ptr).scale = self.scale;
            }
        }
        let mat_sig = (cfg.is_dark(), cfg.material, true);
        if self.last_mat_sig != Some(mat_sig) {
            apply_window_material(self.hwnd, mat_sig.0, mat_sig.1, mat_sig.2);
            self.last_mat_sig = Some(mat_sig);
        }
    }

    pub fn compute_floating_submenu_pos(
        parent_x: i32,
        parent_w: i32,
        row_screen_y: i32,
        sub_w: i32,
        sub_h: i32,
        gap_px: i32,
        pad_px: i32,
        wa: RECT,
    ) -> Option<POINT> {
        let rx = parent_x + parent_w + gap_px;
        let lx = parent_x - gap_px - sub_w;
        let x = if rx + sub_w <= wa.right - pad_px {
            rx
        } else if lx >= wa.left + pad_px {
            lx
        } else {
            return None;
        };
        let min_y = wa.top + pad_px;
        let max_y = (wa.bottom - sub_h - pad_px).max(min_y);
        Some(POINT {
            x,
            y: row_screen_y.clamp(min_y, max_y),
        })
    }

    pub fn set_size_and_place_submenu(
        &mut self,
        w_log: i32,
        h_log: i32,
        parent_host: &PopupHost,
        row_top_log: f32,
        mon: &MonitorDesc,
        cfg: &Config,
    ) -> bool {
        let scale = mon.scale();
        let w = ((w_log as f32) * scale).round() as i32;
        let h = ((h_log as f32) * scale).round() as i32;
        let gap = (2.0 * scale).round() as i32;
        let pad = (4.0 * scale).round() as i32;
        let row_screen_y = parent_host.y + ((row_top_log - 6.0) * scale).round() as i32;
        let wa = mon.work_area();
        let Some(pos) = Self::compute_floating_submenu_pos(
            parent_host.x,
            parent_host.width,
            row_screen_y,
            w,
            h,
            gap,
            pad,
            wa,
        ) else {
            return false;
        };
        self.scale = scale;
        self.refresh_hz = mon.refresh_hz;
        self.width = w;
        self.height = h;
        let _ = self.surface.resize(w, h);
        self.x = pos.x;
        self.y = pos.y;
        self.slide_dir = if pos.x >= parent_host.x { -1.0 } else { 1.0 };
        self.anchor_rel_x = if pos.x >= parent_host.x { 0.08 } else { 0.92 };
        unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                self.hwnd,
                GWLP_USERDATA,
            ) as *mut HostUserData;
            if !ptr.is_null() {
                (*ptr).scale = self.scale;
            }
        }
        let mat_sig = (cfg.is_dark(), cfg.material, true);
        if self.last_mat_sig != Some(mat_sig) {
            apply_window_material(self.hwnd, mat_sig.0, mat_sig.1, mat_sig.2);
            self.last_mat_sig = Some(mat_sig);
        }
        true
    }

    pub fn begin_draw(&mut self) {
        let w = self.width.max(1);
        let h = self.height.max(1);
        if self.surface.width != w || self.surface.height != h {
            let _ = self.surface.resize(w, h);
        }
        self.surface.begin_draw(self.scale);
    }

    pub fn begin_show_round(&mut self) {
        self.recover_retries = 0;
        self.pending_show = None;
        unsafe {
            let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
        }
    }

    pub fn try_present_and_show(&mut self, activate: bool, animate_open: bool) -> bool {
        self.closing = false;
        self.last_deactivated_at = None;
        let start_anim_timer = if animate_open {
            self.pop_spring.snap(0.90);
            self.pop_spring.set_target(1.0);
            self.last_tick = Instant::now();
            self.apply_pop_transform();
            true
        } else {
            self.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
            false
        };

        let present_ok = self.surface.end_and_present().is_ok();
        let recovered = self.surface.needs_recover_redraw;
        if recovered {
            self.surface.needs_recover_redraw = false;
        }
        if !present_ok || recovered {
            self.pending_show = Some((activate, animate_open));
            return false;
        }
        if start_anim_timer {
            let interval = crate::native::frame_interval_ms(self.refresh_hz);
            unsafe {
                SetTimer(self.hwnd, POP_ANIM_TIMER, interval, None);
            }
        }
        let rect_sig = (self.x, self.y, self.width, self.height);
        let need_move = !self.visible || self.last_placed_rect != Some(rect_sig);
        let was_visible = self.visible;
        unsafe {
            if need_move || activate || !was_visible {
                let mut flags = if activate {
                    SET_WINDOW_POS_FLAGS(0)
                } else {
                    SWP_NOACTIVATE
                };
                if !need_move {
                    flags |= SWP_NOMOVE | SWP_NOSIZE;
                }
                if !was_visible {
                    flags |= SWP_SHOWWINDOW;
                }
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.x,
                    self.y,
                    self.width,
                    self.height,
                    flags,
                );
                if need_move {
                    self.last_placed_rect = Some(rect_sig);
                }
            }
            if activate {
                crate::native::force_activate_window(self.hwnd);
            }
            if !was_visible || activate {
                let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    self.hwnd,
                    GWLP_USERDATA,
                ) as *mut HostUserData;
                if !ptr.is_null() {
                    (*ptr).prev_btn_down = any_mouse_button_down();
                }
                let _ = SetTimer(self.hwnd, POP_OUTSIDE_CLICK_TIMER, 30, None);
            }
        }
        self.visible = true;
        self.pending_show = None;
        self.recover_retries = 0;
        unsafe {
            let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
        }
        true
    }

    pub fn try_end_and_present(&mut self) -> bool {
        let present_ok = self.surface.end_and_present().is_ok();
        let recovered = self.surface.needs_recover_redraw;
        if recovered {
            self.surface.needs_recover_redraw = false;
        }
        if present_ok && !recovered {
            self.recover_retries = 0;
            unsafe {
                let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
            }
            true
        } else {
            false
        }
    }

    pub fn present_and_show(&mut self, activate: bool, animate_open: bool) -> bool {
        if self.try_present_and_show(activate, animate_open) {
            return true;
        }
        self.schedule_recover_retry();
        false
    }

    pub fn schedule_recover_retry(&mut self) {
        if self.recover_retries < 3 {
            self.recover_retries += 1;
            unsafe {
                let _ = SetTimer(self.hwnd, POP_RETRY_TIMER, 32, None);
            }
        } else {
            self.pending_show = None;
            unsafe {
                let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
            }
        }
    }

    pub fn ensure_anim_timer(&self) {
        let interval = crate::native::frame_interval_ms(self.refresh_hz);
        unsafe {
            SetTimer(self.hwnd, POP_ANIM_TIMER, interval, None);
        }
    }

    pub fn tick_anim(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().clamp(0.002, 0.033);
        self.last_tick = now;
        let moving = self.pop_spring.step(dt);
        self.apply_pop_transform();
        let _ = self.surface.commit_transform();
        if !moving {
            unsafe {
                let _ = KillTimer(self.hwnd, POP_ANIM_TIMER);
            }
            if self.closing {
                self.force_hide_now();
            }
        }
        moving
    }

    fn apply_pop_transform(&self) {
        let s = self.pop_spring.value.clamp(0.86, 1.03);
        let prog = ((1.0 - s) / 0.10).clamp(0.0, 1.0);
        let dy = prog * 18.0 * self.scale * self.slide_dir;
        let py = if self.slide_dir >= 0.0 { 1.0 } else { 0.0 };
        self.surface.set_visual_transform_anchored(s, self.anchor_rel_x, py, 0.0, dy);
    }

    pub fn mark_deactivated(&mut self) {
        self.last_deactivated_at = Some(Instant::now());
    }

    pub fn was_just_deactivated(&self, window: std::time::Duration) -> bool {
        was_recently_deactivated(self.last_deactivated_at, window)
    }

    pub fn clear_deactivated(&mut self) {
        self.last_deactivated_at = None;
    }

    pub fn set_cursor(&self, cursor: PopupCursor) {
        unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                self.hwnd,
                GWLP_USERDATA,
            ) as *mut HostUserData;
            if !ptr.is_null() {
                (*ptr).cursor = cursor;
            }
            let hcur = load_popup_cursor(cursor);
            if !hcur.is_invalid() {
                let _ = SetCursor(hcur);
            }
        }
    }

    pub fn start_caret_blink(&self) {
        unsafe {
            let sys_ms = GetCaretBlinkTime();
            if sys_ms == u32::MAX {
                self.stop_caret_blink();
                return;
            }
            let ms = if sys_ms == 0 { 530 } else { sys_ms };
            let _ = SetTimer(self.hwnd, POP_CARET_TIMER, ms, None);
        }
    }

    pub fn stop_caret_blink(&self) {
        unsafe {
            let _ = KillTimer(self.hwnd, POP_CARET_TIMER);
        }
    }

    pub fn set_refresh_timer_interval(&mut self, interval_ms: Option<u32>) {
        if interval_ms == self.refresh_timer_ms {
            return;
        }
        unsafe {
            match interval_ms {
                Some(ms) => {
                    let clamped = ms.max(10);
                    let ok = SetTimer(self.hwnd, POP_REFRESH_TIMER, clamped, None) != 0;
                    self.refresh_timer_ms = ok.then_some(interval_ms).flatten();
                }
                None => {
                    let _ = KillTimer(self.hwnd, POP_REFRESH_TIMER);
                    self.refresh_timer_ms = None;
                }
            }
        }
    }

    pub fn set_refresh_timer(&mut self, enabled: bool) {
        self.set_refresh_timer_interval(enabled.then_some(1000));
    }

    pub fn hide(&mut self) {
        self.force_hide_now();
    }

    pub fn force_hide_now(&mut self) {
        self.set_refresh_timer(false);
        self.recover_retries = 0;
        self.pending_show = None;
        if self.visible {
            self.visible = false;
            self.closing = false;
            self.last_placed_rect = None;
            unsafe {
                let _ = KillTimer(self.hwnd, POP_ANIM_TIMER);
                let _ = KillTimer(self.hwnd, POP_OUTSIDE_CLICK_TIMER);
                let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
                let _ = KillTimer(self.hwnd, POP_CARET_TIMER);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.surface.shrink_for_hide();
        } else {
            unsafe {
                let _ = KillTimer(self.hwnd, POP_OUTSIDE_CLICK_TIMER);
                let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
                let _ = KillTimer(self.hwnd, POP_CARET_TIMER);
            }
            self.surface.shrink_for_hide();
        }
    }
}

pub fn was_recently_deactivated(ts: Option<Instant>, window: std::time::Duration) -> bool {
    ts.map(|t| t.elapsed() <= window).unwrap_or(false)
}

impl Drop for PopupHost {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn popup_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(result) = crate::accessibility::window_message(hwnd, msg, wparam, lparam) { return result; }
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
        as *mut HostUserData;
    if msg == WM_NCDESTROY {
        if !ptr.is_null() {
            drop(Box::from_raw(ptr));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_TIMER && wparam.0 == POP_OUTSIDE_CLICK_TIMER {
        let down = any_mouse_button_down();
        let (tag, cb, pressed_edge) = {
            let ud_mut = &mut *ptr;
            let prev = ud_mut.prev_btn_down;
            ud_mut.prev_btn_down = down;
            (ud_mut.tag, ud_mut.cb, down && !prev)
        };
        if pressed_edge {
            let mut pt = POINT::default();
            let mut rc = RECT::default();
            if GetCursorPos(&mut pt).is_ok() && GetWindowRect(hwnd, &mut rc).is_ok() && is_point_outside_rect(pt, rc) {
                cb(tag, PopupEvent::Deactivate);
            }
        }
        return LRESULT(0);
    }
    let (tag, cb, sc) = {
        let ud = &*ptr;
        (ud.tag, ud.cb, ud.scale.max(1.0))
    };

    match msg {
        crate::accessibility::WM_ACCESS_ACTION => {
            if let Some(r) = crate::accessibility::take_request(hwnd, wparam, lparam) {
                cb(tag, PopupEvent::Access(r));
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == POP_ANIM_TIMER => {
            cb(tag, PopupEvent::AnimTick);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == POP_RETRY_TIMER => {
            let _ = KillTimer(hwnd, POP_RETRY_TIMER);
            cb(tag, PopupEvent::RecoverRedraw);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == POP_CARET_TIMER => {
            cb(tag, PopupEvent::CaretTick);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == POP_REFRESH_TIMER => {
            cb(tag, PopupEvent::RefreshTick);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let hcur = load_popup_cursor((*ptr).cursor);
                if !hcur.is_invalid() {
                    let _ = SetCursor(hcur);
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let ud_mut = &mut *ptr;
            if !ud_mut.tracking_mouse {
                ud_mut.tracking_mouse = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            cb(tag, PopupEvent::Move(x, y));
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            (*ptr).tracking_mouse = false;
            (*ptr).cursor = PopupCursor::Arrow;
            cb(tag, PopupEvent::Leave);
            LRESULT(0)
        }
        WM_CANCELMODE => {
            (*ptr).tracking_mouse = false;
            cb(tag, PopupEvent::Cancel);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if lparam.0 as isize == hwnd.0 as isize {
                return LRESULT(0);
            }
            (*ptr).tracking_mouse = false;
            cb(tag, PopupEvent::Cancel);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            cb(tag, PopupEvent::Down(x, y));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            cb(tag, PopupEvent::Up(x, y));
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            cb(tag, PopupEvent::RightUp(x, y));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            cb(tag, PopupEvent::Wheel(delta));
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = (*ptr).text_input.push(wparam.0 as u16) {
                cb(tag, PopupEvent::Char(ch));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            cb(tag, PopupEvent::KeyDown(wparam.0 as u16));
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                (*ptr).text_input.reset();
                cb(tag, PopupEvent::Deactivate);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn search_results_reuse_a_frame_and_follow_index_updates() {
        use crate::services::indexer::EntryKind;
        let app = SearchEntry {
            name: "Batten".into(),
            subtitle: "Taskbar".into(),
            path: "Batten.exe".into(),
            kind: EntryKind::App,
            initial: 'B',
            installed_secs: 0,
        };
        let mut index = IndexStore {
            apps: vec![app].into(),
            ..Default::default()
        };
        let mut search = CachedSearch::<7>::default();
        search.refresh(&index, "bat");
        assert_eq!(search.entries[0].name, "Batten");
        let first = search.entries.as_ptr();
        search.refresh(&index, "bat");
        assert_eq!(search.entries.as_ptr(), first);
        index.apps = Default::default();
        index.generation += 1;
        search.refresh(&index, "bat");
        assert!(search.entries.is_empty());
        search.refresh(&index, "2+2");
        assert_eq!(search.calculation.as_deref(), Some("4"));
    }

    #[test]
    fn deactivate_debounce_prevents_immediate_reopen() {
        let now = Instant::now();
        assert!(was_recently_deactivated(Some(now), Duration::from_millis(350)));
        assert!(!was_recently_deactivated(None, Duration::from_millis(350)));
        let old = now.checked_sub(Duration::from_millis(600)).unwrap();
        assert!(!was_recently_deactivated(Some(old), Duration::from_millis(350)));
    }

    #[test]
    fn outside_rect_detection_works() {
        let rc = RECT { left: 100, top: 200, right: 300, bottom: 400 };
        assert!(!is_point_outside_rect(POINT { x: 100, y: 200 }, rc));
        assert!(!is_point_outside_rect(POINT { x: 250, y: 399 }, rc));
        assert!(is_point_outside_rect(POINT { x: 99, y: 250 }, rc));
        assert!(is_point_outside_rect(POINT { x: 300, y: 250 }, rc));
        assert!(is_point_outside_rect(POINT { x: 150, y: 400 }, rc));
    }

    #[test]
    fn clamped_viewport_adapts_to_portrait_and_short_work_areas() {
        let portrait = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 540, bottom: 960 },
            dpi: 96,
            is_primary: true,
            device_name: "PORTRAIT".to_string(),
            refresh_hz: 60,
        };
        let (pw, ph) = PopupHost::compute_clamped_viewport(620, 660, &portrait);
        assert_eq!(pw, 520);
        assert_eq!(ph, 660);

        let short = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 731, bottom: 411 },
            dpi: 96,
            is_primary: false,
            device_name: "SHORT".to_string(),
            refresh_hz: 60,
        };
        let (sw, sh) = PopupHost::compute_clamped_viewport(386, 520, &short);
        assert_eq!(sw, 386);
        assert_eq!(sh, 391);
    }
}
