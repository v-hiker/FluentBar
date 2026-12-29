use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_ESCAPE, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetWindowRect, GetWindowThreadProcessId, IsWindow, IsWindowVisible, KillTimer, LoadCursorW,
    PostMessageW, RegisterClassW, SetCursor, SetForegroundWindow, SetTimer, SetWindowPos,
    ShowWindow, ASFW_ANY, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND, SET_WINDOW_POS_FLAGS,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE;

use crate::config::{
    BackdropMaterial, BarEdge, Config, NotificationIconEffect, TaskbarAlertStyle,
};
use crate::i18n::Lang;
use crate::native::{
    enter_wndproc_lock, frame_interval_ms, to_wide, try_enter_wndproc_lock,
    MonitorDesc,
};
use crate::render::motion::Spring;
use crate::render::{
    draw_bitmap_alpha, draw_flyout_surface_ex, draw_text, fill_round_rect, stroke_round_rect,
    DCompSurface, HitRect, PopupBackdrop, RenderEngine, ThemePalette,
};
use crate::taskbar::{IconCache, TaskbarEntry};
use super::attention::{
    draw_taskbar_attention_badge, draw_taskbar_attention_glow_horizontal, AttentionFrame,
    AttentionPulses,
};
use super::tray::HwndGuard;

pub const WM_APP_APP_OVERFLOW_ACTION: u32 = WM_APP + 22;
const WM_MOUSELEAVE: u32 = 0x02A3;
const APP_OVERFLOW_ANIM_TIMER: usize = 1;

const MAX_COLS: usize = 8;
const CELL_W: f32 = 44.0;
const CELL_H: f32 = 44.0;
const CELL_GAP: f32 = 4.0;
const PAD_X: f32 = 10.0;
const PAD_Y: f32 = 10.0;

#[derive(Clone)]
pub enum AppOverflowAction {
    ActivateApp {
        entry: TaskbarEntry,
        icon_screen_rect: RECT,
        shift: bool,
        ctrl: bool,
        run_as_admin: bool,
    },
    LaunchNewInstance(TaskbarEntry),
    RequestContextMenu {
        entry: TaskbarEntry,
        anchor: POINT,
    },
    VisibilityChanged,
}

pub struct AppOverflowPopup {
    pub hwnd: HWND,
    engine: Arc<RenderEngine>,
    surface: DCompSurface,
    surface_gen: u64,
    icons: IconCache,
    notify_hwnd: HWND,
    pub visible: bool,
    pub owner_bar_idx: Option<usize>,
    pub escape_focus_hwnd: HWND,
    pub last_deactivated_at: Option<Instant>,
    backdrop: PopupBackdrop,
    last_w_px: i32,
    last_h_px: i32,
    entries: Vec<TaskbarEntry>,
    attention: AttentionPulses,
    attention_effect: NotificationIconEffect,
    attention_style: TaskbarAlertStyle,
    attention_animations_enabled: bool,
    attention_animating: bool,
    hit_items: Vec<(HitRect, TaskbarEntry)>,
    hovered: Option<usize>,
    pressed: Option<usize>,
    tracking_mouse: bool,
    pop_spring: Spring,
    last_frame: Instant,
    anim_timer_running: bool,
    last_anchor_x: i32,
    last_anchor_y: i32,
    last_mon: Option<MonitorDesc>,
    scale: f32,
    edge: BarEdge,
    dark: bool,
    opacity: f32,
    material: BackdropMaterial,
    glass_blur: f32,
    liquid_specular: bool,
    glass_highlight: f32,
    lang: Lang,
    pal: ThemePalette,
    sampled_backdrop_luma: Option<f32>,
    refresh_hz: u32,
    scroll_y: f32,
    max_scroll: f32,
    pub pending_actions: Vec<AppOverflowAction>,
}

static APP_OVERFLOW_ACTIVE_PTR: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);

impl AppOverflowPopup {
    pub fn new(engine: Arc<RenderEngine>, notify_hwnd: HWND) -> Option<Self> {
        let _lock = enter_wndproc_lock(&APP_OVERFLOW_LOCK);
        unsafe {
            let cls = to_wide("BattenAppOverflow");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(app_overflow_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let title = to_wide("TaskbarOverflow");
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                220,
                72,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;
            let hwnd_guard = HwndGuard::new(hwnd);
            let no_trans = windows::Win32::Foundation::BOOL::from(true);
            let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
                &no_trans as *const _ as *const _,
                std::mem::size_of_val(&no_trans) as u32,
            );
            let surface = DCompSurface::new_popup(&engine, hwnd, 1, 1).ok()?;
            let _ = ShowWindow(hwnd, SW_HIDE);
            Some(Self {
                hwnd: hwnd_guard.disarm(),
                engine,
                surface,
                surface_gen: 0,
                icons: IconCache::new(),
                notify_hwnd,
                visible: false,
                owner_bar_idx: None,
                escape_focus_hwnd: HWND::default(),
                last_deactivated_at: None,
                backdrop: PopupBackdrop::new(),
                last_w_px: 220,
                last_h_px: 72,
                entries: Vec::new(),
                attention: AttentionPulses::default(),
                attention_effect: NotificationIconEffect::Flash,
                attention_style: TaskbarAlertStyle::Glow,
                attention_animations_enabled: true,
                attention_animating: false,
                hit_items: Vec::new(),
                hovered: None,
                pressed: None,
                tracking_mouse: false,
                pop_spring: Spring::new(1.0, 0.22, 0.0),
                last_frame: Instant::now(),
                anim_timer_running: false,
                last_anchor_x: 0,
                last_anchor_y: 0,
                last_mon: None,
                scale: 1.0,
                edge: BarEdge::Bottom,
                dark: true,
                opacity: 0.78,
                material: BackdropMaterial::Mica,
                glass_blur: 0.65,
                liquid_specular: true,
                glass_highlight: 0.80,
                lang: Lang::ZhCn,
                pal: ThemePalette::for_mode(true, 0.78, BackdropMaterial::LiquidGlass),
                sampled_backdrop_luma: None,
                refresh_hz: 60,
                scroll_y: 0.0,
                max_scroll: 0.0,
                pending_actions: Vec::new(),
            })
        }
    }

    pub fn bind_ptr(&mut self) {
        APP_OVERFLOW_ACTIVE_PTR.store(self as *mut Self as isize, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn was_just_deactivated(&self, window: Duration) -> bool {
        self.last_deactivated_at
            .map(|t| t.elapsed() <= window)
            .unwrap_or(false)
    }

    pub fn clear_deactivated(&mut self) {
        self.last_deactivated_at = None;
    }

    fn ensure_anim_timer(&mut self) {
        if !self.anim_timer_running {
            if self.last_frame.elapsed() > Duration::from_millis(50) {
                self.last_frame = Instant::now();
            }
            let interval = frame_interval_ms(self.refresh_hz);
            unsafe {
                let _ = SetTimer(self.hwnd, APP_OVERFLOW_ANIM_TIMER, interval, None);
            }
            self.anim_timer_running = true;
        }
    }

    fn stop_anim_timer(&mut self) {
        if self.anim_timer_running {
            unsafe {
                let _ = KillTimer(self.hwnd, APP_OVERFLOW_ANIM_TIMER);
            }
            self.anim_timer_running = false;
        }
    }

    fn apply_pop_transform(&self) {
        if (self.pop_spring.value - 1.0).abs() <= 1e-4 && self.pop_spring.velocity.abs() <= 1e-4 {
            self.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
            self.backdrop
                .set_visual_transform_anchored(1.0, 0.5, 0.5, 0.0, 0.0);
            return;
        }
        let s = self.pop_spring.value.clamp(0.975, 1.0);
        let prog = ((1.0 - s) / 0.025).clamp(0.0, 1.0);
        let dir = match self.edge {
            BarEdge::Top => -1.0,
            BarEdge::Bottom => 1.0,
            BarEdge::Left | BarEdge::Right => 0.0,
        };
        let py = match self.edge {
            BarEdge::Top => 0.0,
            BarEdge::Bottom => 1.0,
            BarEdge::Left | BarEdge::Right => 0.5,
        };
        let dy = prog * 5.0 * self.scale * dir;
        self.surface
            .set_visual_transform_anchored(s, 0.5, py, 0.0, dy);
        self.backdrop
            .set_visual_transform_anchored(s, 0.5, py, 0.0, dy);
    }

    fn pop_spring_active(&self) -> bool {
        (self.pop_spring.value - self.pop_spring.target).abs() > 0.0
            || self.pop_spring.velocity.abs() > 0.0
    }

    pub fn is_animating(&self) -> bool {
        self.visible && self.pop_spring_active()
    }

    pub fn tick_vsync(&mut self) -> bool {
        self.stop_anim_timer();
        if !self.is_animating() {
            return false;
        }
        self.step_animation()
    }

    fn step_animation(&mut self) -> bool {
        if !self.visible {
            self.stop_anim_timer();
            return false;
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.033);
        self.last_frame = now;
        let was_active = self.pop_spring_active();
        let moving = self.pop_spring.step(dt);
        if moving || was_active {
            if !moving {
                self.pop_spring.snap(self.pop_spring.target);
            }
            self.apply_pop_transform();
            let _ = self.surface.commit_transform();
            self.backdrop.commit_sync();
        }
        if !moving {
            self.stop_anim_timer();
        }
        moving
    }

    fn grid_layout(&self) -> (i32, i32, usize, usize, f32, f32, f32) {
        let (max_w, max_h) = self
            .last_mon
            .as_ref()
            .map(|m| {
                let wa = m.work_area();
                let sc = m.scale().max(1.0);
                let wa_w = ((wa.right - wa.left) as f32 / sc).max(1.0);
                let wa_h = ((wa.bottom - wa.top) as f32 / sc).max(1.0);
                let mx = (wa_w / 6.0).clamp(0.0, 8.0) * 2.0;
                let my = (wa_h / 6.0).clamp(0.0, 8.0) * 2.0;
                ((wa_w - mx).max(1.0), (wa_h - my).max(1.0))
            })
            .unwrap_or((1920.0, 1080.0));
        compute_app_overflow_layout_in(self.entries.len(), max_w, max_h)
    }

    fn grid_dims(&self) -> (i32, i32, usize, usize, f32) {
        let (w, h, cols, rows, view_h, _, _) = self.grid_layout();
        (w, h, cols, rows, view_h)
    }

    fn compute_popup_pos(&self, w_px: i32, h_px: i32, sc: f32) -> (i32, i32) {
        let mon_bounds = self.last_mon.as_ref().map(|m| m.work_area()).unwrap_or(RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        });
        let wa_w_px = (mon_bounds.right - mon_bounds.left).max(0);
        let wa_h_px = (mon_bounds.bottom - mon_bounds.top).max(0);
        let pad_x = (((wa_w_px as f32 / 6.0).clamp(0.0, 8.0 * sc)).round() as i32)
            .min((wa_w_px - w_px).max(0) / 2);
        let pad_y = (((wa_h_px as f32 / 6.0).clamp(0.0, 8.0 * sc)).round() as i32)
            .min((wa_h_px - h_px).max(0) / 2);
        match self.edge {
            BarEdge::Top => (
                (self.last_anchor_x - w_px / 2)
                    .clamp(mon_bounds.left + pad_x, (mon_bounds.right - w_px - pad_x).max(mon_bounds.left + pad_x)),
                (self.last_anchor_y + pad_y)
                    .clamp(mon_bounds.top + pad_y, (mon_bounds.bottom - h_px - pad_y).max(mon_bounds.top + pad_y)),
            ),
            BarEdge::Bottom => (
                (self.last_anchor_x - w_px / 2)
                    .clamp(mon_bounds.left + pad_x, (mon_bounds.right - w_px - pad_x).max(mon_bounds.left + pad_x)),
                (self.last_anchor_y - h_px - pad_y)
                    .clamp(mon_bounds.top + pad_y, (mon_bounds.bottom - h_px - pad_y).max(mon_bounds.top + pad_y)),
            ),
            BarEdge::Left => (
                (self.last_anchor_x + pad_x)
                    .clamp(mon_bounds.left + pad_x, (mon_bounds.right - w_px - pad_x).max(mon_bounds.left + pad_x)),
                (self.last_anchor_y - h_px / 2)
                    .clamp(mon_bounds.top + pad_y, (mon_bounds.bottom - h_px - pad_y).max(mon_bounds.top + pad_y)),
            ),
            BarEdge::Right => (
                (self.last_anchor_x - w_px - pad_x)
                    .clamp(mon_bounds.left + pad_x, (mon_bounds.right - w_px - pad_x).max(mon_bounds.left + pad_x)),
                (self.last_anchor_y - h_px / 2)
                    .clamp(mon_bounds.top + pad_y, (mon_bounds.bottom - h_px - pad_y).max(mon_bounds.top + pad_y)),
            ),
        }
    }

    fn apply_adaptive_theme(&mut self, cfg: &Config, sample_if_hidden: bool) {
        if sample_if_hidden && !self.visible {
            if matches!(
                self.material,
                BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
            ) {
                let (w_log, h_log, _, _, _) = self.grid_dims();
                let sc = self.scale;
                let w_px = (w_log as f32 * sc).round() as i32;
                let h_px = (h_log as f32 * sc).round() as i32;
                let (px, py) = self.compute_popup_pos(w_px, h_px, sc);
                self.sampled_backdrop_luma =
                    crate::render::sample_live_rect_luma(px, py, w_px, h_px);
            } else {
                self.sampled_backdrop_luma = None;
            }
        }
        self.dark = crate::render::resolve_flyout_dark_mode(cfg, self.sampled_backdrop_luma);
        self.pal = ThemePalette::for_flyout_with_dark(cfg, self.dark);
    }

    pub fn invalidate_backdrop(&mut self) {
        let _lock = enter_wndproc_lock(&APP_OVERFLOW_LOCK);
        self.backdrop.invalidate();
    }

    pub fn refresh_theme_if_visible(&mut self, cfg: &Config) {
        self.opacity = cfg.effective_flyout_glass_opacity();
        self.material = cfg.effective_flyout_material();
        self.glass_blur = cfg.effective_flyout_glass_blur();
        self.liquid_specular = cfg.liquid_specular;
        self.glass_highlight = cfg.dock_highlight_strength;
        self.attention_style = cfg.taskbar_alert_style;
        self.lang = Lang::resolve(cfg.language);
        self.apply_adaptive_theme(cfg, false);
        if self.visible {
            {
                let _lock = enter_wndproc_lock(&APP_OVERFLOW_LOCK);
                self.backdrop.sync_from_params(
                    self.hwnd,
                    self.dark,
                    self.material,
                    self.glass_blur,
                    self.opacity,
                    self.glass_highlight,
                    self.liquid_specular,
                    self.scale,
                    self.last_w_px,
                    self.last_h_px,
                    true,
                );
            }
            let _ = self.redraw(false, false);
        }
    }

    pub fn render_and_show(
        &mut self,
        bar_idx: usize,
        entries: &[TaskbarEntry],
        anchor_x: i32,
        anchor_y: i32,
        mon: &MonitorDesc,
        cfg: &Config,
    ) {
        self.stop_anim_timer();
        self.owner_bar_idx = Some(bar_idx);
        self.entries = entries.to_vec();
        self.last_anchor_x = anchor_x;
        self.last_anchor_y = anchor_y;
        self.last_mon = Some(mon.clone());
        self.scale = mon.scale();
        self.refresh_hz = mon.refresh_hz;
        self.edge = cfg.bar_edge;
        self.opacity = cfg.effective_flyout_glass_opacity();
        self.material = cfg.effective_flyout_material();
        self.glass_blur = cfg.effective_flyout_glass_blur();
        self.liquid_specular = cfg.liquid_specular;
        self.glass_highlight = cfg.dock_highlight_strength;
        self.attention_style = cfg.taskbar_alert_style;
        self.lang = Lang::resolve(cfg.language);
        self.apply_adaptive_theme(cfg, true);
        self.hovered = None;
        self.pressed = None;
        self.scroll_y = 0.0;
        self.last_deactivated_at = None;

        self.pop_spring.snap(if cfg.animations_enabled { 0.975 } else { 1.0 });
        self.pop_spring.set_target(1.0);
        if !self.redraw(true, true) && !self.visible {
            return;
        }
        self.visible = true;
        self.last_frame = Instant::now()
            .checked_sub(Duration::from_millis(4))
            .unwrap_or_else(Instant::now);
        if cfg.animations_enabled {
            self.ensure_anim_timer();
        }
        self.emit_action(AppOverflowAction::VisibilityChanged);
    }

    pub fn redraw_if_visible(&mut self) {
        if self.visible {
            let _ = self.redraw(false, false);
        }
    }

    pub fn update_entries_if_visible(&mut self, bar_idx: usize, entries: &[TaskbarEntry]) {
        if !self.visible || self.owner_bar_idx != Some(bar_idx) {
            return;
        }
        if entries.is_empty() {
            self.hide();
            return;
        }
        let prev_len = self.entries.len();
        self.entries = entries.to_vec();
        if self.hovered.map(|h| h >= self.entries.len()).unwrap_or(false) {
            self.hovered = None;
        }
        let _ = self.redraw(prev_len != self.entries.len(), false);
    }

    pub(super) fn tick_attention(
        &mut self,
        pulses: &AttentionPulses,
        effect: NotificationIconEffect,
        style: TaskbarAlertStyle,
        animations_enabled: bool,
    ) -> bool {
        let was_animating = self.attention_animating;
        let prev_style = self.attention_style;
        let needs_reset = !self.attention.is_empty();
        if !self.visible {
            self.attention.clear();
            self.attention_animating = false;
            return false;
        }
        if !needs_reset && pulses.is_empty() {
            self.attention_style = style;
            self.attention_animating = false;
            return false;
        }
        self.attention_effect = effect;
        self.attention_style = style;
        self.attention_animations_enabled = animations_enabled;
        self.attention = pulses.for_keys(self.entries.iter().map(|entry| entry.key.as_str()));
        let active = effect != NotificationIconEffect::Off && !self.attention.is_empty();
        let now = Instant::now();
        let wave_active = active
            && self.entries.iter().any(|entry| {
                self.attention
                    .is_animating_for_taskbar(&entry.key, effect, animations_enabled, now)
            });
        let vsync_needed = active
            && self.entries.iter().any(|entry| {
                self.attention
                    .needs_vsync_for_taskbar(&entry.key, effect, animations_enabled, now)
            });
        self.attention_animating = wave_active;
        if wave_active || was_animating || (needs_reset && !active) || (style != prev_style && active) {
            let _ = self.redraw(false, false);
        }
        vsync_needed
    }

    fn redraw(&mut self, reposition: bool, activate: bool) -> bool {
        let now = Instant::now();
        let (w_log, h_log, cols, vis_rows, view_h, eff_pad_y, footer_h) = self.grid_layout();
        let count = self.entries.len().max(1);
        let total_rows = (count + cols - 1) / cols;
        let content_h = total_rows as f32 * CELL_H + (total_rows.saturating_sub(1) as f32) * CELL_GAP;
        self.max_scroll = (content_h - view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        let sc = self.scale;
        let w_px = (w_log as f32 * sc).round() as i32;
        let h_px = (h_log as f32 * sc).round() as i32;
        self.last_w_px = w_px;
        self.last_h_px = h_px;

        let _ = self.surface.resize(w_px, h_px);

        let pal = self.pal;
        let mut presented_ok = false;
        for pass in 0..2 {
            if self.surface.device_generation != self.surface_gen {
                self.surface_gen = self.surface.device_generation;
                self.icons.sync_device_generation(self.surface_gen);
            }
            let engine = &self.engine;
            self.hit_items.clear();

            self.surface.begin_draw(sc);
            let dc = &self.surface.dc;
            draw_flyout_surface_ex(
                dc,
                w_log as f32,
                h_log as f32,
                pal.flyout_tint,
                &pal,
                self.material,
                self.surface.acrylic_noise_brush.as_ref(),
            );

            let grid_top = eff_pad_y;
            let grid_bottom = (eff_pad_y + view_h).min((h_log as f32 - eff_pad_y - footer_h).max(grid_top));
            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: grid_top,
                        right: w_log as f32,
                        bottom: grid_bottom,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }

            for (i, entry) in self.entries.iter().enumerate() {
                let r = i / cols;
                let c = i % cols;
                let ix = PAD_X + c as f32 * (CELL_W + CELL_GAP);
                let iy = eff_pad_y + r as f32 * (CELL_H + CELL_GAP) - self.scroll_y;
                if iy + CELL_H <= grid_top || iy >= grid_bottom {
                    continue;
                }
                let hit_top = iy.max(grid_top);
                let hit_bot = (iy + CELL_H).min(grid_bottom);
                let rect = HitRect::new(ix, hit_top, CELL_W, (hit_bot - hit_top).max(0.0));
                let cur_idx = self.hit_items.len();
                let is_hov = self.hovered == Some(cur_idx);
                let is_prs = self.pressed == Some(cur_idx);
                let multi_win = entry.windows.len() > 1;

                if multi_win {
                    fill_round_rect(dc, ix + 3.0, iy + 1.0, CELL_W - 2.0, CELL_H - 2.0, 8.0, pal.border.with_alpha(0.42));
                }
                let bg = if is_prs {
                    pal.card_active.with_alpha(0.58)
                } else if entry.any_active {
                    pal.card_active
                } else if is_hov {
                    pal.card_hover
                } else {
                    pal.card_bg
                };
                fill_round_rect(dc, ix, iy, CELL_W, CELL_H, 8.0, bg);
                if is_hov {
                    stroke_round_rect(dc, ix + 0.5, iy + 0.5, CELL_W - 1.0, CELL_H - 1.0, 8.0, 1.0, pal.border);
                }

                let motion = self.attention.motion(&entry.key, now);
                let force_highlight = !entry.any_active && entry.any_flashing;
                let attention = AttentionFrame::for_taskbar(
                    self.attention_effect,
                    self.attention_style,
                    motion,
                    force_highlight,
                    self.dark,
                    self.attention_animations_enabled,
                );
                if let Some(glow) = attention.glow_color {
                    draw_taskbar_attention_glow_horizontal(dc, ix, iy, CELL_W, CELL_H, 8.0, false, glow);
                }
                if attention.plate_fill.a > 0.0 {
                    fill_round_rect(dc, ix, iy, CELL_W, CELL_H, 8.0, attention.plate_fill);
                }
                if attention.plate_border.a > 0.0 {
                    stroke_round_rect(
                        dc,
                        ix + 0.5,
                        iy + 0.5,
                        CELL_W - 1.0,
                        CELL_H - 1.0,
                        8.0,
                        1.0,
                        attention.plate_border,
                    );
                }
                let isz = 26.0f32;
                let iw = isz * attention.scale_x;
                let ih = isz * attention.scale_y;
                let lift = 6.5 * attention.lift;
                let cx_ico = ix + CELL_W * 0.5;
                let cy_ico = iy + CELL_H * 0.5 - 1.0 - lift + (isz - ih) * 0.5;
                let dst = D2D_RECT_F {
                    left: cx_ico - iw * 0.5,
                    top: cy_ico - ih * 0.5,
                    right: cx_ico + iw * 0.5,
                    bottom: cy_ico + ih * 0.5,
                };
                if let Some(bmp) = self.icons.get_or_extract(dc, &entry.key, &entry.icon_source, entry.icon_hwnd) {
                    draw_bitmap_alpha(dc, &bmp, dst, attention.opacity);
                } else {
                    fill_round_rect(dc, dst.left, dst.top, isz, isz, 6.0, pal.accent.with_alpha(attention.opacity));
                }
                if let Some(badge_col) = attention.badge_color {
                    draw_taskbar_attention_badge(
                        dc,
                        dst.right,
                        dst.top,
                        isz,
                        badge_col,
                        self.dark,
                        attention.pulse,
                    );
                }

                if entry.is_running() {
                    let has_alert_pill = !entry.any_active && attention.pill_color.is_some();
                    let pw = if entry.any_active || has_alert_pill {
                        16.0
                    } else if multi_win {
                        10.0
                    } else {
                        6.0
                    };
                    let pcol = if let Some(alert_col) = (!entry.any_active).then_some(attention.pill_color).flatten() {
                        alert_col
                    } else if entry.any_active {
                        pal.accent
                    } else {
                        pal.text_secondary
                    };
                    fill_round_rect(dc, ix + (CELL_W - pw) * 0.5, iy + CELL_H - 5.0, pw, 2.5, 1.25, pcol);
                }

                self.hit_items.push((rect, entry.clone()));
            }

            unsafe {
                dc.PopAxisAlignedClip();
            }

            if self.max_scroll > 0.5 && (total_rows > vis_rows || content_h > view_h + 0.5) {
                let track_h = (grid_bottom - grid_top).max(0.0);
                if track_h >= 6.0 {
                    let min_thumb_h = track_h.min(18.0);
                    let thumb_h = (track_h * (view_h / content_h.max(view_h))).clamp(min_thumb_h, track_h);
                    let frac = (self.scroll_y / self.max_scroll).clamp(0.0, 1.0);
                    let ty = grid_top + frac * (track_h - thumb_h);
                    fill_round_rect(dc, w_log as f32 - 5.0, ty, 3.0, thumb_h, 1.5, pal.text_secondary.with_alpha(0.55));
                }
            }

            // Bottom caption showing hovered app / active window title
            let tip = self
                .hovered
                .and_then(|i| self.hit_items.get(i))
                .map(|(_, e)| {
                    e.windows
                        .iter()
                        .find(|w| w.is_active)
                        .or_else(|| e.windows.first())
                        .map(|w| w.title.as_str())
                        .filter(|t| !t.is_empty())
                        .unwrap_or(e.label.as_str())
                })
                .unwrap_or("");
            if footer_h >= 16.0 && !tip.is_empty() {
                draw_text(
                    dc,
                    tip,
                    &engine.fonts.caption,
                    PAD_X,
                    (h_log - 22) as f32,
                    (w_log as f32 - PAD_X * 2.0).max(40.0),
                    16.0,
                    pal.text_secondary,
                );
            }

            let ok = self.surface.end_and_present().is_ok();
            if self.surface.device_generation != self.surface_gen {
                self.surface_gen = self.surface.device_generation;
                self.icons.sync_device_generation(self.surface_gen);
            }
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
        if !presented_ok && !self.visible {
            return false;
        }
        {
            let _lock = enter_wndproc_lock(&APP_OVERFLOW_LOCK);
            self.backdrop.sync_from_params(
                self.hwnd,
                self.dark,
                self.material,
                self.glass_blur,
                self.opacity,
                self.glass_highlight,
                self.liquid_specular,
                sc,
                w_px,
                h_px,
                true,
            );
        }

        if reposition {
            self.apply_pop_transform();
            let _ = self.surface.commit_transform();
            self.backdrop.commit_sync();
            let (px, py) = self.compute_popup_pos(w_px, h_px, sc);
            let _lock = enter_wndproc_lock(&APP_OVERFLOW_LOCK);
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    px,
                    py,
                    w_px,
                    h_px,
                    SWP_SHOWWINDOW | if activate { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOACTIVATE },
                );
            }
            if activate {
                crate::native::force_activate_window(self.hwnd);
            }
        }
        presented_ok
    }

    pub fn hide(&mut self) {
        self.stop_anim_timer();
        self.tracking_mouse = false;
        self.sampled_backdrop_luma = None;
        if self.visible {
            self.visible = false;
            self.owner_bar_idx = None;
            self.hovered = None;
            self.pressed = None;
            self.backdrop
                .set_visual_transform_anchored(1.0, 0.5, 0.5, 0.0, 0.0);
            let _lock = enter_wndproc_lock(&APP_OVERFLOW_LOCK);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            drop(_lock);
            self.emit_action(AppOverflowAction::VisibilityChanged);
        }
        self.surface.shrink_for_hide();
    }

    fn emit_action(&mut self, act: AppOverflowAction) {
        self.pending_actions.push(act);
        if !self.notify_hwnd.0.is_null() {
            unsafe {
                let _ = PostMessageW(self.notify_hwnd, WM_APP_APP_OVERFLOW_ACTION, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for AppOverflowPopup {
    fn drop(&mut self) {
        self.stop_anim_timer();
        let _lock = enter_wndproc_lock(&APP_OVERFLOW_LOCK);
        APP_OVERFLOW_ACTIVE_PTR.store(0, std::sync::atomic::Ordering::SeqCst);
        self.backdrop.invalidate();
        self.surface.detach_for_destroy();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

thread_local! {
    static APP_OVERFLOW_LOCK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

unsafe extern "system" fn app_overflow_wndproc(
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
    let Some(_lock) = try_enter_wndproc_lock(&APP_OVERFLOW_LOCK) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    let raw = APP_OVERFLOW_ACTIVE_PTR.load(std::sync::atomic::Ordering::Relaxed);
    if raw != 0 {
        let pop = &mut *(raw as *mut AppOverflowPopup);
        let sc = pop.scale.max(1.0);
        match msg {
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    if lparam.0 == 0
                        && !pop.escape_focus_hwnd.0.is_null()
                        && IsWindow(pop.escape_focus_hwnd).as_bool()
                        && IsWindowVisible(pop.escape_focus_hwnd).as_bool()
                    {
                        let mut pt = POINT::default();
                        let mut rc = RECT::default();
                        if GetCursorPos(&mut pt).is_ok()
                            && GetWindowRect(pop.escape_focus_hwnd, &mut rc).is_ok()
                            && pt.x >= rc.left
                            && pt.x < rc.right
                            && pt.y >= rc.top
                            && pt.y < rc.bottom
                        {
                            let _ = SetForegroundWindow(pop.escape_focus_hwnd);
                        }
                    }
                    pop.last_deactivated_at = Some(Instant::now());
                    pop.pressed = None;
                    pop.hide();
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                if wparam.0 == VK_ESCAPE.0 as usize {
                    if !pop.escape_focus_hwnd.0.is_null()
                        && IsWindow(pop.escape_focus_hwnd).as_bool()
                        && IsWindowVisible(pop.escape_focus_hwnd).as_bool()
                    {
                        let _ = SetForegroundWindow(pop.escape_focus_hwnd);
                    }
                    pop.hide();
                    return LRESULT(0);
                }
            }
            WM_TIMER => {
                if wparam.0 == APP_OVERFLOW_ANIM_TIMER {
                    if pop.anim_timer_running {
                        pop.step_animation();
                    }
                    return LRESULT(0);
                }
            }
            WM_SETCURSOR => {
                if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                    let idc = if pop.hovered.is_some() { IDC_HAND } else { IDC_ARROW };
                    let _ = SetCursor(LoadCursorW(None, idc).unwrap_or_default());
                    return LRESULT(1);
                }
            }
            WM_MOUSEMOVE => {
                if !pop.tracking_mouse {
                    pop.tracking_mouse = true;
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
                let nh = pop.hit_items.iter().position(|(r, _)| r.contains(x, y));
                if nh != pop.hovered {
                    pop.hovered = nh;
                    pop.redraw(false, false);
                }
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                pop.tracking_mouse = false;
                let had_state = pop.hovered.take().is_some() || pop.pressed.take().is_some();
                if had_state && pop.visible {
                    pop.redraw(false, false);
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                let np = pop.hit_items.iter().position(|(r, _)| r.contains(x, y));
                if np != pop.pressed {
                    pop.pressed = np;
                    pop.redraw(false, false);
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                pop.pressed = None;
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some((r, entry)) = pop.hit_items.iter().find(|(r, _)| r.contains(x, y)).cloned() {
                    let mut wr = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut wr);
                    let icon_screen_rect = RECT {
                        left: wr.left + (r.x * sc).round() as i32,
                        top: wr.top + (r.y * sc).round() as i32,
                        right: wr.left + ((r.x + r.w) * sc).round() as i32,
                        bottom: wr.top + ((r.y + r.h) * sc).round() as i32,
                    };
                    let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                    let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    let run_as_admin = shift && ctrl;
                    if let Some(target_win) = entry
                        .windows
                        .iter()
                        .find(|w| IsWindow(HWND(w.hwnd as *mut _)).as_bool())
                    {
                        let mut target_pid = target_win.pid;
                        if target_pid == 0 {
                            let _ = GetWindowThreadProcessId(
                                HWND(target_win.hwnd as *mut _),
                                Some(&mut target_pid),
                            );
                        }
                        if target_pid != 0 {
                            let _ = AllowSetForegroundWindow(target_pid);
                        }
                    }
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                    pop.hide();
                    pop.emit_action(AppOverflowAction::ActivateApp {
                        entry,
                        icon_screen_rect,
                        shift,
                        ctrl,
                        run_as_admin,
                    });
                    return LRESULT(0);
                }
            }
            WM_MBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some((_, entry)) = pop.hit_items.iter().find(|(r, _)| r.contains(x, y)).cloned() {
                    pop.hide();
                    pop.emit_action(AppOverflowAction::LaunchNewInstance(entry));
                    return LRESULT(0);
                }
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some((_, entry)) = pop.hit_items.iter().find(|(r, _)| r.contains(x, y)).cloned() {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    pop.hide();
                    pop.emit_action(AppOverflowAction::RequestContextMenu { entry, anchor: pt });
                    return LRESULT(0);
                }
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                if pop.max_scroll > 0.5 {
                    let step = -(delta as f32 / 120.0) * (CELL_H + CELL_GAP);
                    let next = (pop.scroll_y + step).clamp(0.0, pop.max_scroll);
                    if (next - pop.scroll_y).abs() > 0.1 {
                        pop.scroll_y = next;
                        pop.hovered = None;
                        pop.redraw(false, false);
                    }
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn compute_app_overflow_layout_in(
    entry_count: usize,
    max_w_log: f32,
    max_h_log: f32,
) -> (i32, i32, usize, usize, f32, f32, f32) {
    let count = entry_count.max(1);
    let max_fit_cols =
        (((max_w_log - PAD_X * 2.0 + CELL_GAP) / (CELL_W + CELL_GAP)).floor() as usize).clamp(1, MAX_COLS);
    let min_cols = 2usize.min(max_fit_cols);
    let cols = count.min(max_fit_cols).max(min_cols);
    let total_rows = (count + cols - 1) / cols;
    let eff_pad_y = if max_h_log < 80.0 {
        (max_h_log * 0.08).clamp(2.0, PAD_Y)
    } else {
        PAD_Y
    };
    let footer_h = if max_h_log < 80.0 { 0.0 } else { 22.0 };
    let avail_grid_h = (max_h_log - eff_pad_y * 2.0 - footer_h).max(1.0);
    let max_fit_rows = (((avail_grid_h + CELL_GAP) / (CELL_H + CELL_GAP)).floor() as usize).clamp(1, 5);
    let vis_rows = total_rows.clamp(1, max_fit_rows);
    let view_h = (vis_rows as f32 * CELL_H + (vis_rows.saturating_sub(1) as f32) * CELL_GAP).min(avail_grid_h);
    let w_log = (PAD_X * 2.0 + cols as f32 * CELL_W + (cols - 1) as f32 * CELL_GAP).ceil() as i32;
    let h_log = (eff_pad_y * 2.0 + view_h + footer_h).ceil() as i32;
    let w_cap = max_w_log.floor().max(1.0) as i32;
    let h_cap = max_h_log.floor().max(1.0) as i32;
    (
        w_log.clamp(72.min(w_cap), w_cap),
        h_log.clamp(1, h_cap),
        cols,
        vis_rows,
        view_h,
        eff_pad_y,
        footer_h,
    )
}

fn compute_app_overflow_grid_in(
    entry_count: usize,
    max_w_log: f32,
    max_h_log: f32,
) -> (i32, i32, usize, usize, f32) {
    let (w, h, cols, rows, view_h, _, _) = compute_app_overflow_layout_in(entry_count, max_w_log, max_h_log);
    (w, h, cols, rows, view_h)
}

#[allow(dead_code)]
fn compute_app_overflow_grid(entry_count: usize) -> (i32, i32, usize, usize, f32) {
    compute_app_overflow_grid_in(entry_count, 1920.0, 1080.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_pop_spring_settles_without_overshooting() {
        for dt in [0.001, 1.0 / 120.0, 1.0 / 60.0, 0.033] {
            let mut spring = Spring::new(1.0, 0.22, 0.0);
            spring.snap(0.975);
            spring.set_target(1.0);
            for _ in 0..1000 {
                let moving = spring.step(dt);
                assert!((0.975..=1.0).contains(&spring.value));
                if !moving {
                    break;
                }
            }
            assert_eq!((spring.value, spring.velocity), (1.0, 0.0));
        }
    }

    #[test]
    fn app_overflow_above_forty_items_enables_scroll_and_reaches_last() {
        let count = 45usize;
        let (_w_log, _h_log, cols, vis_rows, view_h) = compute_app_overflow_grid(count);
        assert_eq!(cols, MAX_COLS);
        assert_eq!(vis_rows, 5);
        let total_rows = (count + cols - 1) / cols;
        assert_eq!(total_rows, 6);
        let content_h = total_rows as f32 * CELL_H + (total_rows - 1) as f32 * CELL_GAP;
        let max_scroll = (content_h - view_h).max(0.0);
        assert!(max_scroll >= CELL_H);
        let last_row = (count - 1) / cols;
        let iy_at_max = PAD_Y + last_row as f32 * (CELL_H + CELL_GAP) - max_scroll;
        let grid_top = PAD_Y;
        let grid_bottom = PAD_Y + view_h;
        assert!(iy_at_max >= grid_top && iy_at_max + CELL_H <= grid_bottom + 0.5);
    }

    #[test]
    fn app_overflow_clamps_columns_to_320_dip_work_area_and_reaches_last() {
        let count = 45usize;
        let (w_log, h_log, cols, _vis_rows, view_h) = compute_app_overflow_grid_in(count, 304.0, 260.0);
        assert!(w_log <= 304, "width {w_log} exceeded 304 DIP");
        assert!(h_log <= 260, "height {h_log} exceeded 260 DIP");
        assert!(cols <= 6);
        let total_rows = (count + cols - 1) / cols;
        let content_h = total_rows as f32 * CELL_H + (total_rows - 1) as f32 * CELL_GAP;
        let max_scroll = (content_h - view_h).max(0.0);
        let last_row = (count - 1) / cols;
        let iy_at_max = PAD_Y + last_row as f32 * (CELL_H + CELL_GAP) - max_scroll;
        assert!(iy_at_max >= PAD_Y && iy_at_max + CELL_H <= PAD_Y + view_h + 0.5);
    }

    #[test]
    fn single_row_in_normal_work_area_preserves_footer_and_tiny_stays_clamped() {
        let (_w1, h1, _c1, r1, view_h1, pad_y1, footer1) =
            compute_app_overflow_layout_in(3, 1904.0, 1064.0);
        assert_eq!(r1, 1);
        assert_eq!(pad_y1, PAD_Y);
        assert_eq!(footer1, 22.0);
        assert!(h1 as f32 >= pad_y1 * 2.0 + view_h1 + footer1);

        let (wt, ht, _ct, _rt, _vt, _pt, footert) =
            compute_app_overflow_layout_in(3, 44.0, 44.0);
        assert!(wt <= 44);
        assert!(ht <= 44);
        assert_eq!(footert, 0.0);
    }
}
