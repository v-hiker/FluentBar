pub mod almanac;
mod app_icons;
pub mod calendar;
pub mod context_menu;
pub mod ime_switcher;
pub mod launcher;
pub mod monitor_panel;
pub mod notif_banner;
pub mod notifications;
pub mod quick_settings;
mod search_edit;
pub mod start_menu;
pub mod task_view;
pub(crate) mod ui;
pub(crate) mod win_x;

use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetActiveWindow, GetAsyncKeyState, GetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, CreateWindowExW, DefWindowProcW, DeferWindowPos, DestroyWindow,
    EndDeferWindowPos, GetCaretBlinkTime, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo,
    GetWindowRect, KillTimer, LoadCursorW, RegisterClassW, SetCursor, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, CREATESTRUCTW, GUITHREADINFO, GUI_INMENUMODE, GUI_POPUPMENUMODE,
    GWLP_USERDATA, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEALL,
    MA_NOACTIVATE, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_HIDE, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_CHAR, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETFOCUS, WM_TIMER, WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const WM_APP_SEARCH_FOCUS_CHANGED: u32 = WM_APP + 51;

use crate::config::{BackdropMaterial, BarEdge, Config};
use crate::native::{to_wide, MonitorDesc};
use crate::native::text_input::Utf16Input;
use crate::render::motion::Spring;
use crate::render::{
    DCompSurface, HitRect, PopupBackdrop, RenderEngine, Rgba, ThemePalette,
};
use crate::services::indexer::{eval_calc_or_unit, IndexStore, SearchEntry};
use search_edit::{DeferredHostPlacement, SearchEdit};

pub(super) fn draw_fluent_search_box(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    rect: HitRect,
    radius: f32,
    dark: bool,
    focused: bool,
    hovered: bool,
    pal: &ThemePalette,
) -> Rgba {
    ui::draw_search_box(dc, rect, radius, dark, focused, hovered, pal)
}

#[allow(dead_code, reason = "entry point for application-wide flyout visibility tracking")]
pub fn trim_shared_app_icons_if_idle(
    max_idle: std::time::Duration,
    any_flyout_visible: bool,
) -> usize {
    app_icons::trim_shared_if_idle(max_idle, any_flyout_visible)
}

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
        self.entries = index.search_with_live_sources(query, LIMIT);
        self.calculation = eval_calc_or_unit(query);
        query.clone_into(&mut self.query);
        self.generation = Some(index.generation);
    }
}

const POP_ANIM_TIMER: usize = 9001;
const POP_OUTSIDE_CLICK_TIMER: usize = 9002;
const POP_RETRY_TIMER: usize = 9003;
const POP_CARET_TIMER: usize = 9004;
pub(super) const POP_REFRESH_TIMER: usize = 9005;

pub fn is_point_outside_rect(pt: POINT, rc: RECT) -> bool {
    pt.x < rc.left || pt.x >= rc.right || pt.y < rc.top || pt.y >= rc.bottom
}

unsafe fn cursor_is_outside(hwnd: HWND) -> bool {
    let mut pt = POINT::default();
    let mut rc = RECT::default();
    GetCursorPos(&mut pt).is_ok()
        && GetWindowRect(hwnd, &mut rc).is_ok()
        && is_point_outside_rect(pt, rc)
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
    SearchChanged(String),
    SearchActivated,
    Deactivate,
    AnimTick,
    RecoverRedraw,
    CaretTick,
    RefreshTick,
}

struct ShowCloakGuard {
    hwnds: [HWND; 2],
    count: usize,
}

impl ShowCloakGuard {
    fn cloak(primary: HWND, secondary: Option<HWND>) -> Self {
        let mut guard = Self {
            hwnds: [HWND::default(); 2],
            count: 0,
        };
        let cloak = BOOL::from(true);
        for hwnd in std::iter::once(primary).chain(secondary) {
            if !hwnd.0.is_null() {
                unsafe {
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_CLOAK,
                        std::ptr::from_ref(&cloak).cast(),
                        std::mem::size_of_val(&cloak) as u32,
                    );
                }
                guard.hwnds[guard.count] = hwnd;
                guard.count += 1;
            }
        }
        guard
    }
}

impl Drop for ShowCloakGuard {
    fn drop(&mut self) {
        let uncloak = BOOL::from(false);
        for &hwnd in &self.hwnds[..self.count] {
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAK,
                    std::ptr::from_ref(&uncloak).cast(),
                    std::mem::size_of_val(&uncloak) as u32,
                );
            }
        }
    }
}

pub struct PopupHost {
    pub hwnd: HWND,
    pub surface: DCompSurface,
    pub visible: bool,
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
    dt_carry_sec: f32,
    vsync_driven: bool,
    pub(crate) pop_timer_armed: std::cell::Cell<bool>,
    backdrop: PopupBackdrop,
    sampled_backdrop_luma: Option<f32>,
    last_placed_rect: Option<(i32, i32, i32, i32)>,
    recover_retries: u8,
    refresh_timer_ms: Option<u32>,
    pending_search_text: Option<String>,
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
    search_edit: Option<Box<SearchEdit>>,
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
        Self::new_inner(engine, class_name, width, height, tag, cb, false)
    }

    pub fn new_with_search(
        engine: &RenderEngine, class_name: &str, width: i32, height: i32, tag: usize, cb: PopupCallback,
    ) -> windows::core::Result<Self> {
        Self::new_inner(engine, class_name, width, height, tag, cb, true)
    }

    fn new_inner(
        engine: &RenderEngine, class_name: &str, width: i32, height: i32, tag: usize, cb: PopupCallback,
        with_search: bool,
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
                search_edit: None,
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
            let disable_transitions = windows::Win32::Foundation::BOOL::from(true);
            let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
                std::ptr::from_ref(&disable_transitions).cast(),
                std::mem::size_of_val(&disable_transitions) as u32,
            );
            let setup = (|| {
                if with_search {
                    let edit = SearchEdit::new(hwnd, hinst.into())?;
                    (*popup_user_data(hwnd)).search_edit = Some(edit);
                }
                DCompSurface::new_popup(engine, hwnd, 1, 1)
            })();
            let surface = match setup {
                Ok(surface) => surface,
                Err(err) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(err);
                }
            };
            let _ = ShowWindow(hwnd, SW_HIDE);
            Ok(Self {
                hwnd,
                surface,
                visible: false,
                last_deactivated_at: None,
                width,
                height,
                scale: 1.0,
                x: 0,
                y: 0,
                refresh_hz: 60,
                pop_spring: if with_search {
                    Spring::new(1.0, 0.18, 0.0)
                } else {
                    Spring::new(1.0, 0.20, 0.0)
                },
                slide_dir: 1.0,
                anchor_rel_x: 0.5,
                last_tick: Instant::now(),
                dt_carry_sec: 0.0,
                vsync_driven: false,
                pop_timer_armed: std::cell::Cell::new(false),
                backdrop: PopupBackdrop::new(),
                sampled_backdrop_luma: None,
                last_placed_rect: None,
                recover_retries: 0,
                refresh_timer_ms: None,
                pending_search_text: None,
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
        self.set_size_and_place_at_edge(w_log, h_log, anchor, mon, center_x, cfg, cfg.bar_edge);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn set_size_and_place_at_edge(
        &mut self, w_log: i32, h_log: i32, anchor: POINT, mon: &MonitorDesc,
        center_x: bool, cfg: &Config, edge: BarEdge,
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

        let (x, y) = match edge {
            BarEdge::Top => {
                self.slide_dir = -1.0;
                let px = if center_x {
                    (anchor.x - w / 2).clamp(wa.left + pad_x, (wa.right - w - pad_x).max(wa.left + pad_x))
                } else {
                    (anchor.x - w - pad_x).clamp(wa.left + pad_x, (wa.right - w - pad_x).max(wa.left + pad_x))
                };
                let py = (anchor.y + pad_y).clamp(wa.top + pad_y, (wa.bottom - h - pad_y).max(wa.top + pad_y));
                (px, py)
            }
            BarEdge::Bottom => {
                self.slide_dir = 1.0;
                let px = if center_x {
                    (anchor.x - w / 2).clamp(wa.left + pad_x, (wa.right - w - pad_x).max(wa.left + pad_x))
                } else {
                    (anchor.x - w - pad_x).clamp(wa.left + pad_x, (wa.right - w - pad_x).max(wa.left + pad_x))
                };
                let py = (anchor.y - h - pad_y).clamp(wa.top + pad_y, (wa.bottom - h - pad_y).max(wa.top + pad_y));
                (px, py)
            }
            BarEdge::Left => {
                self.slide_dir = 0.0;
                let px = (anchor.x + pad_x).clamp(wa.left + pad_x, (wa.right - w - pad_x).max(wa.left + pad_x));
                let py = if center_x {
                    anchor.y - h / 2
                } else {
                    anchor.y - h
                }
                .clamp(wa.top + pad_y, (wa.bottom - h - pad_y).max(wa.top + pad_y));
                (px, py)
            }
            BarEdge::Right => {
                self.slide_dir = 0.0;
                let px = (anchor.x - w - pad_x).clamp(wa.left + pad_x, (wa.right - w - pad_x).max(wa.left + pad_x));
                let py = if center_x {
                    anchor.y - h / 2
                } else {
                    anchor.y - h
                }
                .clamp(wa.top + pad_y, (wa.bottom - h - pad_y).max(wa.top + pad_y));
                (px, py)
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
            if !self.visible {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    self.width.max(1),
                    self.height.max(1),
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
                );
            }
        }
        self.refresh_backdrop_luma_if_hidden(cfg);
        self.sync_material(cfg);
    }

    fn refresh_backdrop_luma_if_hidden(&mut self, cfg: &Config) {
        if self.visible {
            return;
        }
        if matches!(
            cfg.effective_flyout_material(),
            BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
        ) {
            self.sampled_backdrop_luma =
                crate::render::sample_live_rect_luma(self.x, self.y, self.width, self.height);
        } else {
            self.sampled_backdrop_luma = None;
        }
    }

    pub fn effective_dark(&self, cfg: &Config) -> bool {
        crate::render::resolve_flyout_dark_mode(cfg, self.sampled_backdrop_luma)
    }

    pub fn flyout_palette(&self, cfg: &Config) -> ThemePalette {
        ThemePalette::for_flyout_with_dark(cfg, self.effective_dark(cfg))
    }

    pub(crate) fn warm_backdrop(&mut self, w_log: i32, h_log: i32, mon: &MonitorDesc, cfg: &Config) {
        if self.visible {
            return;
        }
        let scale = mon.scale();
        let w_px = ((w_log as f32) * scale).round().max(1.0) as i32;
        let h_px = ((h_log as f32) * scale).round().max(1.0) as i32;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
            );
        }
        self.backdrop.sync(self.hwnd, cfg, w_px, h_px, scale, true);
        self.backdrop.commit_sync();
    }

    pub fn sync_material(&mut self, cfg: &Config) {
        self.backdrop.sync_with_dark(
            self.hwnd,
            cfg,
            self.effective_dark(cfg),
            self.width,
            self.height,
            self.scale,
            true,
        );
    }

    pub fn draw_surface(
        &self,
        w: f32,
        h: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
    ) {
        crate::render::draw_flyout_surface_ex(
            &self.surface.dc,
            w,
            h,
            tint,
            pal,
            material,
            self.surface.acrylic_noise_brush.as_ref(),
        );
    }

    pub(crate) fn compute_menu_position(
        w: i32,
        h: i32,
        anchor: POINT,
        align_bottom: bool,
        wa: RECT,
        scale: f32,
    ) -> POINT {
        let wa_w_px = (wa.right - wa.left).max(0);
        let wa_h_px = (wa.bottom - wa.top).max(0);
        let pad_x = (((wa_w_px as f32 / 6.0).clamp(0.0, 6.0 * scale)).round() as i32)
            .min((wa_w_px - w).max(0) / 2);
        let pad_y = (((wa_h_px as f32 / 6.0).clamp(0.0, 6.0 * scale)).round() as i32)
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
        POINT { x, y }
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
        let position = Self::compute_menu_position(w, h, anchor, align_bottom, wa, self.scale);

        self.slide_dir = if align_bottom { 1.0 } else { -1.0 };
        self.x = position.x;
        self.y = position.y;
        self.anchor_rel_x = ((anchor.x - position.x) as f32 / (w.max(1) as f32)).clamp(0.06, 0.94);

        unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut HostUserData;
            if !ptr.is_null() {
                (*ptr).scale = self.scale;
            }
        }
        self.refresh_backdrop_luma_if_hidden(cfg);
        self.sync_material(cfg);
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
        self.refresh_backdrop_luma_if_hidden(cfg);
        self.sync_material(cfg);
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

    fn search_edit(&self) -> Option<&SearchEdit> {
        unsafe { popup_user_data(self.hwnd).as_ref()?.search_edit.as_deref() }
    }

    pub fn owns_hwnd(&self, hwnd: HWND) -> bool {
        hwnd == self.hwnd
            || self.search_edit().is_some_and(|edit| edit.owns_hwnd(hwnd))
    }

    pub(crate) fn configure_search(
        &self, bounds: Option<HitRect>, language: crate::i18n::Lang,
        foreground: Rgba, background: Rgba, cue: &'static str,
    ) {
        if let Some(edit) = self.search_edit() {
            edit.set_rendered_focus(!self.visible || edit.has_focus());
            edit.configure(bounds, self.scale, language, foreground, background, cue);
        }
    }

    pub(crate) fn queue_search_text_and_focus(&mut self, text: &str) {
        self.pending_search_text = Some(text.to_owned());
    }

    pub(crate) fn clear_search_edit(&mut self) {
        self.pending_search_text = None;
        if let Some(edit) = self.search_edit() {
            edit.clear();
        }
    }

    pub(crate) fn focus_search(&self) {
        if let Some(edit) = self.search_edit() { edit.focus(); }
    }

    pub(crate) fn search_is_composing(&self) -> bool {
        self.search_edit().is_some_and(SearchEdit::is_composing)
    }

    pub(crate) fn search_has_focus(&self) -> bool {
        self.search_edit().is_some_and(SearchEdit::has_focus)
    }

    pub fn begin_show_round(&mut self) {
        self.recover_retries = 0;
        self.pending_show = None;
        unsafe {
            let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
        }
    }

    pub fn try_present_and_show(&mut self, activate: bool, animate_open: bool) -> bool {
        self.last_deactivated_at = None;
        let has_search = self.search_edit().is_some();
        if animate_open {
            self.pop_spring.snap(if has_search { 0.90 } else { 0.975 });
            self.pop_spring.set_target(1.0);
            self.last_tick = Instant::now();
            self.dt_carry_sec = 0.0;
        } else if activate || !self.visible {
            self.pop_spring.snap(1.0);
            if self.pop_timer_armed.get() || !self.visible {
                self.cancel_anim_timer();
            }
        }
        if !has_search {
            if animate_open || self.pop_spring_active() {
                self.apply_pop_transform();
            } else {
                self.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
                self.backdrop
                    .set_visual_transform_anchored(1.0, 0.5, 0.5, 0.0, 0.0);
            }
        }

        let present_ok = self.surface.end_and_present().is_ok();
        let recovered = self.surface.needs_recover_redraw;
        if recovered {
            self.surface.needs_recover_redraw = false;
        }
        if !present_ok || recovered {
            self.pending_show = Some((activate, animate_open));
            return false;
        }
        let was_visible = self.visible;
        let dwm_on = crate::native::is_dwm_composition_enabled();
        let needs_sync_flush = self.backdrop.take_needs_sync_flush();
        let cloak_guard = (!was_visible && dwm_on).then(|| {
            ShowCloakGuard::cloak(self.hwnd, self.search_edit().map(SearchEdit::host_hwnd))
        });
        self.backdrop.commit_sync();
        let rect_sig = self.popup_rect();
        let need_move = !was_visible || self.last_placed_rect != Some(rect_sig);
        let mut search_placed = false;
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
                if let Some(edit) = self.search_edit() {
                    let (x, y, width, height) = rect_sig;
                    let owner = RECT {
                        left: x,
                        top: y,
                        right: x + width,
                        bottom: y + height,
                    };
                    if let Some(placement) = edit.prepare_host_placement(owner, self.scale) {
                        search_placed = self.try_defer_search_placement(
                            edit,
                            &placement,
                            rect_sig,
                            Some(&HWND_TOPMOST),
                            flags,
                        );
                    }
                }
                if !search_placed
                    && SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        rect_sig.0,
                        rect_sig.1,
                        rect_sig.2,
                        rect_sig.3,
                        flags,
                    )
                    .is_err()
                {
                    self.pending_show = Some((activate, animate_open));
                    return false;
                }
                if need_move {
                    self.last_placed_rect = Some(rect_sig);
                }
            }
            if search_placed {
                self.apply_pending_search_text();
            } else {
                self.place_search_edit();
            }
            if animate_open && !self.vsync_driven {
                let interval = crate::native::frame_interval_ms(self.refresh_hz);
                self.pop_timer_armed
                    .set(SetTimer(self.hwnd, POP_ANIM_TIMER, interval, None) != 0);
            }
            if activate {
                crate::native::force_activate_window(self.hwnd);
                self.focus_search();
            }
            if !was_visible {
                if let Some(edit) = self.search_edit() {
                    edit.flush_paint();
                }
                if dwm_on && (self.backdrop.is_winrt_active() || needs_sync_flush || has_search) {
                    let _ = DwmFlush();
                }
                if animate_open {
                    self.last_tick = Instant::now();
                }
            }
            drop(cloak_guard);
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
            self.place_search_edit();
            self.recover_retries = 0;
            unsafe {
                let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
            }
            true
        } else {
            false
        }
    }

    pub(crate) fn placement_is_current(&self) -> bool {
        self.visible && self.last_placed_rect == Some(self.popup_rect())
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
        if self.pop_timer_armed.get() {
            return;
        }
        let interval = crate::native::frame_interval_ms(self.refresh_hz);
        unsafe {
            let armed = SetTimer(self.hwnd, POP_ANIM_TIMER, interval, None) != 0;
            self.pop_timer_armed.set(armed);
        }
    }

    #[allow(dead_code, reason = "entry point for the application VSync driver")]
    pub fn set_vsync_driven(&mut self, enabled: bool) {
        self.vsync_driven = enabled;
        if enabled && self.pop_timer_armed.get() {
            self.cancel_anim_timer();
        }
    }

    pub fn is_vsync_driven(&self) -> bool {
        self.vsync_driven
    }

    pub fn cancel_anim_timer(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, POP_ANIM_TIMER);
        }
        self.pop_timer_armed.set(false);
        self.dt_carry_sec = 0.0;
    }

    pub fn is_animating(&self) -> bool {
        self.visible && self.pop_spring_active()
    }

    pub fn tick_vsync(&mut self) -> bool {
        if !self.is_animating() {
            return false;
        }
        if self.pop_timer_armed.get() {
            self.cancel_anim_timer();
        }
        self.step_pop_anim()
    }

    pub fn tick_anim_keep_timer(&mut self) -> bool {
        self.step_pop_anim()
    }

    pub fn tick_anim(&mut self) -> bool {
        let moving = self.step_pop_anim();
        if !moving {
            self.cancel_anim_timer();
        }
        moving
    }

    fn pop_spring_active(&self) -> bool {
        (self.pop_spring.value - self.pop_spring.target).abs() > 0.0
            || self.pop_spring.velocity.abs() > 0.0
    }

    fn step_pop_anim(&mut self) -> bool {
        let now = Instant::now();
        let raw_dt = (now - self.last_tick).as_secs_f32();
        let dt = crate::render::motion::pace_vsync_dt(raw_dt, self.refresh_hz, &mut self.dt_carry_sec);
        self.last_tick = now;
        let moving = self.pop_spring.step(dt);
        if self.search_edit().is_some() {
            self.slide_search_popup();
        } else {
            self.apply_pop_transform();
            let _ = self.surface.commit_transform();
            self.backdrop.commit_sync();
        }
        moving
    }

    fn slide_offset(&self) -> f32 {
        if !self.pop_spring_active() {
            return 0.0;
        }
        let progress = ((1.0 - self.pop_spring.value) / 0.10).clamp(0.0, 1.0);
        progress * 18.0 * self.scale * self.slide_dir
    }

    fn popup_rect(&self) -> (i32, i32, i32, i32) {
        let offset = if self.search_edit().is_some() { self.slide_offset().round() as i32 } else { 0 };
        (self.x, self.y + offset, self.width, self.height)
    }

    fn slide_search_popup(&mut self) {
        let Some((x, old_y, width, height)) = self.last_placed_rect.filter(|_| self.visible) else {
            return;
        };
        let y = self.y + self.slide_offset().round() as i32;
        if y == old_y {
            return;
        }
        let rect = (x, y, width, height);
        let flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER;
        let mut place_edit = false;
        if let Some(edit) = self.search_edit() {
            let owner = RECT {
                left: x,
                top: y,
                right: x + width,
                bottom: y + height,
            };
            if let Some(placement) = edit.prepare_host_placement(owner, self.scale) {
                if self.try_defer_search_placement(edit, &placement, rect, None, flags) {
                    self.last_placed_rect = Some(rect);
                    self.apply_pending_search_text();
                    return;
                }
                place_edit = true;
            }
        }
        if unsafe { SetWindowPos(self.hwnd, None, x, y, 0, 0, flags) }.is_ok() {
            self.last_placed_rect = Some(rect);
            if place_edit {
                self.place_search_edit();
            }
        }
    }

    fn try_defer_search_placement(
        &self,
        edit: &SearchEdit,
        placement: &DeferredHostPlacement,
        rect: (i32, i32, i32, i32),
        insert_after: Option<&HWND>,
        flags: SET_WINDOW_POS_FLAGS,
    ) -> bool {
        if !placement.needs_update {
            return false;
        }
        let (x, y, width, height) = rect;
        let (width, height) = if (flags & SWP_NOSIZE).0 != 0 {
            (0, 0)
        } else {
            (width, height)
        };
        // Each successful call returns the handle for the next call. On a
        // DeferWindowPos error, Win32 has already released the batch.
        let result = unsafe {
            BeginDeferWindowPos(2)
                .and_then(|hdwp| {
                    DeferWindowPos(hdwp, self.hwnd, insert_after, x, y, width, height, flags)
                })
                .and_then(|hdwp| edit.defer_place(hdwp, placement))
                .and_then(|hdwp| EndDeferWindowPos(hdwp))
        };
        if result.is_ok() {
            edit.commit_host_placed(placement.rect);
        }
        result.is_ok()
    }

    fn apply_pop_transform(&self) {
        if !self.pop_spring_active() {
            self.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
            self.backdrop
                .set_visual_transform_anchored(1.0, 0.5, 0.5, 0.0, 0.0);
            return;
        }
        let s = self.pop_spring.value.clamp(0.975, 1.0);
        let progress = ((1.0 - s) / 0.025).clamp(0.0, 1.0);
        let dy = progress * 8.0 * self.scale * self.slide_dir;
        let py = if self.slide_dir >= 0.0 { 1.0 } else { 0.0 };
        self.surface.set_visual_transform_anchored(s, self.anchor_rel_x, py, 0.0, dy);
        self.backdrop
            .set_visual_transform_anchored(s, self.anchor_rel_x, py, 0.0, dy);
    }

    fn place_search_edit(&mut self) {
        if let Some(edit) = self.search_edit() {
            edit.place(self.hwnd, self.scale);
        }
        self.apply_pending_search_text();
    }

    fn apply_pending_search_text(&mut self) {
        if self.pending_search_text.as_deref().is_some_and(|text| {
            self.search_edit()
                .is_some_and(|edit| edit.set_text_and_focus(text))
        }) {
            self.pending_search_text = None;
        }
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
        self.pop_spring.snap(1.0);
        self.cancel_anim_timer();
        self.recover_retries = 0;
        self.pending_show = None;
        self.pending_search_text = None;
        self.sampled_backdrop_luma = None;
        if self.visible {
            self.visible = false;
            self.last_placed_rect = None;
            unsafe {
                let _ = KillTimer(self.hwnd, POP_OUTSIDE_CLICK_TIMER);
                let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
                let _ = KillTimer(self.hwnd, POP_CARET_TIMER);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        } else {
            unsafe {
                let _ = KillTimer(self.hwnd, POP_OUTSIDE_CLICK_TIMER);
                let _ = KillTimer(self.hwnd, POP_RETRY_TIMER);
                let _ = KillTimer(self.hwnd, POP_CARET_TIMER);
            }
        }
        if let Some(edit) = self.search_edit() {
            edit.hide();
        }
        self.backdrop
            .set_visual_transform_anchored(1.0, 0.5, 0.5, 0.0, 0.0);
        self.surface.shrink_for_hide();
    }

    pub fn invalidate_backdrop(&mut self) {
        self.backdrop.invalidate();
    }
}

pub fn was_recently_deactivated(ts: Option<Instant>, window: std::time::Duration) -> bool {
    ts.map(|t| t.elapsed() <= window).unwrap_or(false)
}

impl Drop for PopupHost {
    fn drop(&mut self) {
        self.backdrop.invalidate();
        self.surface.detach_for_destroy();
        unsafe {
            let edit = popup_user_data(self.hwnd)
                .as_mut()
                .and_then(|data| data.search_edit.take());
            drop(edit);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe fn popup_user_data(hwnd: HWND) -> *mut HostUserData {
    windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostUserData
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
    let ptr = popup_user_data(hwnd);
    if msg == WM_NCDESTROY {
        if !ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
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
        // IME candidate windows can sit outside the popup without taking keyboard focus.
        let selecting_candidate = (*ptr).search_edit.as_deref().is_some_and(SearchEdit::is_composing);
        if pressed_edge && !selecting_candidate && GetCapture() != hwnd {
            let mut gui = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let in_menu = GetGUIThreadInfo(GetCurrentThreadId(), &mut gui).is_ok()
                && (gui.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE)).0 != 0;
            if !in_menu && cursor_is_outside(hwnd) {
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
        crate::native::WM_APP_START_PINS_UPDATED => {
            cb(tag, PopupEvent::RecoverRedraw);
            LRESULT(0)
        }
        WM_APP_SEARCH_FOCUS_CHANGED => {
            if (*ptr)
                .search_edit
                .as_deref()
                .is_some_and(SearchEdit::focus_needs_redraw)
            {
                cb(tag, PopupEvent::RecoverRedraw);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == POP_RETRY_TIMER => {
            let _ = KillTimer(hwnd, POP_RETRY_TIMER);
            cb(tag, PopupEvent::RecoverRedraw);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == POP_REFRESH_TIMER => {
            cb(tag, PopupEvent::RefreshTick);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == POP_CARET_TIMER => {
            cb(tag, PopupEvent::CaretTick);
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
            if cursor_is_outside(hwnd) {
                (*ptr).cursor = PopupCursor::Arrow;
                cb(tag, PopupEvent::Leave);
            }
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
        WM_MOUSEACTIVATE => {
            let fg = GetForegroundWindow();
            let active = GetActiveWindow();
            if (*ptr)
                .search_edit
                .as_deref()
                .is_some_and(|edit| edit.owns_hwnd(fg) || edit.owns_hwnd(active))
            {
                return LRESULT(MA_NOACTIVATE as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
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
        WM_SETFOCUS => {
            if let Some(edit) = (*ptr).search_edit.as_deref() {
                edit.focus();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_ACTIVATE if (wparam.0 & 0xffff) as u32 == WA_INACTIVE => {
            (*ptr).text_input.reset();
            let other = HWND(lparam.0 as *mut _);
            if !(*ptr)
                .search_edit
                .as_deref()
                .is_some_and(|edit| edit.owns_hwnd(other))
            {
                cb(tag, PopupEvent::Deactivate);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => DefWindowProcW(hwnd, msg, wparam, lparam),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn context_menu_anchors_at_cursor_and_clamps_within_work_area() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        let scale = 1.0;
        // Cursor inside a bottom tray overflow popup anchors directly at cursor rather than jumping outside it.
        let pos = PopupHost::compute_menu_position(
            260,
            320,
            POINT { x: 1450, y: 780 },
            true,
            work,
            scale,
        );
        assert_eq!(pos, POINT { x: 1450, y: 460 });

        // Near right edge: clamps horizontally inside work area with padding.
        let clamped_x = PopupHost::compute_menu_position(
            260,
            320,
            POINT { x: 1890, y: 780 },
            true,
            work,
            scale,
        );
        assert_eq!(clamped_x, POINT { x: 1654, y: 460 });

        // Near top edge with align_bottom=true: flips downward to open below anchor.
        let flipped_down = PopupHost::compute_menu_position(
            260,
            320,
            POINT { x: 400, y: 120 },
            true,
            work,
            scale,
        );
        assert_eq!(flipped_down, POINT { x: 400, y: 120 });

        // Near bottom edge with align_bottom=false: flips upward above anchor.
        let flipped_up = PopupHost::compute_menu_position(
            260,
            320,
            POINT { x: 400, y: 920 },
            false,
            work,
            scale,
        );
        assert_eq!(flipped_up, POINT { x: 400, y: 600 });
    }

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
