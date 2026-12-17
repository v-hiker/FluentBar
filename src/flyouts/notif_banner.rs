use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
};
use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_OR};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW, LoadCursorW,
    PostMessageW, RegisterClassW, SetCursor, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    CREATESTRUCTW, GWLP_USERDATA, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND, MA_NOACTIVATE,
    SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_NULL, WM_PAINT,
    WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::config::{
    BackdropMaterial, BarEdge, Config, NotifBannerColorMode, NotifBannerMaterial,
    NotifBannerMotion, NotifBannerPosition, NotifBannerPreset, NotifBannerScreen,
    NotifFullscreenBehavior,
};
use crate::i18n::{strings, Lang};
use crate::native::{copy_text_to_clipboard, to_wide, MonitorDesc};
use crate::render::motion::Spring;
use crate::render::{
    compute_bar_glass_blur_sigma, compute_glass_vibrancy_saturation,
    compute_popup_glass_blur_sigma, draw_bitmap_rounded, draw_squircle_glow, draw_text,
    draw_text_clipped, extract_dominant_accent_rgb, fill_round_rect, fill_squircle,
    load_wallpaper_d2d_bitmap, stroke_round_rect, stroke_squircle, DCompSurface, HitRect,
    MultiCardWinrtBackdrop, RenderEngine, Rgba, ThemePalette,
};
use crate::services::indexer::IndexStore;
use crate::services::notifications::format_filetime_label;
use crate::services::{NotificationItem, ToastAction};
use crate::taskbar::IconCache;

const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const CANVAS_PAD_X_DIP: f32 = 24.0;
const CANVAS_PAD_Y_DIP: f32 = 22.0;
const ISLAND_COLLAPSED_W: f32 = 164.0;
const ISLAND_COLLAPSED_H: f32 = 34.0;
const COMPACT_PILL_H: f32 = 46.0;
const STACK_GAP: f32 = 10.0;

#[derive(Clone, Debug)]
pub enum BannerAction {
    ActivateNotification(NotificationItem),
    ActivateToastButton(NotificationItem, ToastAction),
    ActivateImWindow(isize),
    MuteApp(String),
    OpenNotificationCenter(POINT),
    CopyToastFeedback,
}

#[derive(Clone, Debug)]
pub struct BannerEntry {
    pub uid: u64,
    pub item: NotificationItem,
    pub im_hwnd: Option<isize>,
    pub compact_override: bool,
    pub elapsed_ms: f32,
    pub duration_ms: f32,
    pub hovered: bool,
    pub copied_at: Option<Instant>,
    pub accent_hint: Option<Rgba>,
    pub y_spring: Spring,
    pub x_spring: Spring,
    pub scale_spring: Spring,
    pub alpha_spring: Spring,
    pub removing: bool,
}

#[derive(Clone)]
enum HitAct {
    CardBody(usize),
    CopyOtp(usize),
    Dismiss(usize),
    MuteApp(usize),
    ToastBtn(usize, usize),
    OverflowOpenCenter,
}

#[derive(Clone, Copy)]
struct CardRectMeta {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    alpha: f32,
}

pub struct NotificationBannerHost {
    pub hwnd: HWND,
    surface: DCompSurface,
    backdrop: Option<MultiCardWinrtBackdrop>,
    backdrop_failed: bool,
    visible: bool,
    active: Vec<BannerEntry>,
    queued: VecDeque<BannerEntry>,
    next_uid: u64,
    island_idx: usize,
    island_cx: Spring,
    island_y: Spring,
    island_w: Spring,
    island_h: Spring,
    island_r: Spring,
    island_content_alpha: Spring,
    island_collapsing: bool,
    last_anim_tick: Instant,
    hits: Vec<(HitRect, HitAct)>,
    hovered_hit: Option<usize>,
    hovered_card_uid: Option<u64>,
    hover_pt: Option<(f32, f32)>,
    last_rgn_rects: Option<Vec<RECT>>,
    canvas_rect_px: RECT,
    canvas_scale: f32,
    canvas_mon_handle: isize,
    icons: IconCache,
    images: HashMap<String, (u64, Option<(ID2D1Bitmap, f32, f32)>)>,
    icon_accents: HashMap<String, Option<Rgba>>,
    image_tick: u64,
    surface_gen: u64,
    pending_actions: VecDeque<BannerAction>,
    last_cfg: Config,
    pinned_preview: bool,
    pinned_sample_otp: bool,
}

impl NotificationBannerHost {
    pub fn new(engine: &RenderEngine, cfg: &Config) -> windows::core::Result<Box<Self>> {
        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls = to_wide("BattenNotifBanner");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(banner_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                64,
                64,
                None,
                None,
                hinst,
                None,
            )?;
            let _ = ShowWindow(hwnd, SW_HIDE);

            let surface = DCompSurface::new_popup(engine, hwnd, 64, 64)?;
            let (resp, bounce) = banner_motion_params(cfg);
            let mut host = Box::new(Self {
                hwnd,
                surface,
                backdrop: None,
                backdrop_failed: false,
                visible: false,
                active: Vec::new(),
                queued: VecDeque::new(),
                next_uid: 1,
                island_idx: 0,
                island_cx: Spring::new(0.0, resp, bounce),
                island_y: Spring::new(0.0, resp, bounce),
                island_w: Spring::new(ISLAND_COLLAPSED_W, resp, bounce),
                island_h: Spring::new(ISLAND_COLLAPSED_H, resp, bounce),
                island_r: Spring::new(ISLAND_COLLAPSED_H * 0.5, resp, bounce),
                island_content_alpha: Spring::new(0.0, 0.18, 0.0),
                island_collapsing: false,
                last_anim_tick: Instant::now(),
                hits: Vec::new(),
                hovered_hit: None,
                hovered_card_uid: None,
                hover_pt: None,
                last_rgn_rects: None,
                canvas_rect_px: RECT {
                    left: 0,
                    top: 0,
                    right: 64,
                    bottom: 64,
                },
                canvas_scale: 1.0,
                canvas_mon_handle: 0,
                icons: IconCache::new(),
                images: HashMap::new(),
                icon_accents: HashMap::new(),
                image_tick: 0,
                surface_gen: 0,
                pending_actions: VecDeque::new(),
                last_cfg: cfg.clone(),
                pinned_preview: false,
                pinned_sample_otp: false,
            });
            let ptr: *mut Self = &mut *host;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
            Ok(host)
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn canvas_mon_handle(&self) -> isize {
        self.canvas_mon_handle
    }

    pub fn relocate_to_monitor(
        &mut self,
        target_mon: &MonitorDesc,
        cfg: &Config,
        index: &IndexStore,
        engine: &RenderEngine,
    ) {
        if !self.visible || self.canvas_mon_handle == target_mon.handle {
            return;
        }
        self.last_cfg = cfg.clone();
        self.recompute_canvas_and_targets(cfg, Some(target_mon));
        let is_island = cfg.notif_banner_preset == NotifBannerPreset::DynamicIsland
            && self.active.first().is_none_or(|e| !e.compact_override);
        if is_island {
            self.sync_island_targets(cfg);
        } else {
            self.sync_stack_targets(cfg, false);
        }
        self.render_and_present(engine, cfg, index);
    }

    pub fn is_animating(&self) -> bool {
        if !self.visible {
            return false;
        }
        if !self.queued.is_empty() || self.island_collapsing {
            return true;
        }
        let unit = |sp: &Spring| (sp.value - sp.target).abs() >= 0.002 || sp.velocity.abs() >= 0.01;
        let px = |sp: &Spring| (sp.value - sp.target).abs() >= 0.25 || sp.velocity.abs() >= 0.5;
        if self.active.iter().any(|e| {
            e.duration_ms > 0.0
                || e.removing
                || e.copied_at.is_some()
                || px(&e.y_spring)
                || px(&e.x_spring)
                || unit(&e.scale_spring)
                || unit(&e.alpha_spring)
        }) {
            return true;
        }
        px(&self.island_cx)
            || px(&self.island_y)
            || px(&self.island_w)
            || px(&self.island_h)
            || px(&self.island_r)
            || unit(&self.island_content_alpha)
    }

    pub fn is_pinned_preview(&self) -> bool {
        self.pinned_preview
    }

    pub fn set_pinned_preview(
        &mut self,
        pinned: bool,
        otp: bool,
        cfg: &Config,
        target_mon: &MonitorDesc,
        index: &IndexStore,
        engine: &RenderEngine,
    ) {
        const PINNED_PREVIEW_UID: u64 = u64::MAX;
        self.last_cfg = cfg.clone();
        if !pinned {
            self.pinned_preview = false;
            self.active.retain(|e| e.uid != PINNED_PREVIEW_UID);
            self.queued.retain(|e| e.uid != PINNED_PREVIEW_UID);
            if self.active.is_empty() && self.queued.is_empty() {
                self.hide_and_trim();
            } else {
                self.recompute_canvas_and_targets(cfg, Some(target_mon));
                self.render_and_present(engine, cfg, index);
            }
            return;
        }

        self.pinned_preview = true;
        self.pinned_sample_otp = otp;
        let lang = Lang::resolve(cfg.language);
        let mut item = build_test_notification(otp, lang);
        item.id = -9999;
        let accent_hint = resolve_item_accent_hint(&item, &mut self.icon_accents, index);
        let (resp, bounce) = banner_motion_params(cfg);
        let is_island = cfg.notif_banner_preset == NotifBannerPreset::DynamicIsland;

        self.recompute_canvas_and_targets(cfg, Some(target_mon));

        if let Some(existing) = self.active.iter_mut().find(|e| e.uid == PINNED_PREVIEW_UID) {
            existing.item = item;
            existing.accent_hint = accent_hint;
            existing.removing = false;
            existing.copied_at = None;
            existing.elapsed_ms = 0.0;
            existing.duration_ms = 0.0;
            existing.alpha_spring.set_target(1.0);
            existing.scale_spring.set_target(1.0);
            existing.x_spring.set_target(0.0);
        } else {
            let mut x_spring = Spring::new(entry_slide_x_offset(cfg.notif_banner_position), resp, bounce);
            x_spring.set_target(0.0);
            let mut scale_spring = Spring::new(0.92, resp, bounce);
            scale_spring.set_target(1.0);
            let mut alpha_spring = Spring::new(0.0, 0.16, 0.0);
            alpha_spring.set_target(1.0);
            self.active.push(BannerEntry {
                uid: PINNED_PREVIEW_UID,
                item,
                im_hwnd: None,
                compact_override: false,
                elapsed_ms: 0.0,
                duration_ms: 0.0,
                hovered: false,
                copied_at: None,
                accent_hint,
                y_spring: Spring::new(0.0, resp, bounce),
                x_spring,
                scale_spring,
                alpha_spring,
                removing: false,
            });
        }

        if is_island {
            if let Some(idx) = self.active.iter().position(|e| e.uid == PINNED_PREVIEW_UID) {
                self.island_idx = idx;
            }
            self.island_collapsing = false;
            if !self.visible {
                let cx = self.canvas_logical_w() * 0.5;
                self.island_cx.snap(cx);
                self.island_y.snap(CANVAS_PAD_Y_DIP);
                self.island_w.snap(ISLAND_COLLAPSED_W);
                self.island_h.snap(ISLAND_COLLAPSED_H);
                self.island_r.snap(ISLAND_COLLAPSED_H * 0.5);
                self.island_content_alpha.snap(0.0);
            }
            self.sync_island_targets(cfg);
        } else {
            self.sync_stack_targets(cfg, !self.visible);
        }

        self.visible = true;
        self.last_anim_tick = Instant::now();
        self.render_and_present(engine, cfg, index);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.canvas_rect_px.left,
                self.canvas_rect_px.top,
                self.canvas_rect_px.right - self.canvas_rect_px.left,
                self.canvas_rect_px.bottom - self.canvas_rect_px.top,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
        }
    }

    pub fn refresh_pinned_preview(
        &mut self,
        cfg: &Config,
        target_mon: &MonitorDesc,
        index: &IndexStore,
        engine: &RenderEngine,
    ) {
        if self.pinned_preview {
            self.set_pinned_preview(true, self.pinned_sample_otp, cfg, target_mon, index, engine);
        }
    }

    pub fn invalidate_backdrop(&mut self) {
        self.backdrop = None;
        self.backdrop_failed = false;
    }

    pub fn update_config(&mut self, cfg: &Config) {
        self.last_cfg = cfg.clone();
        self.backdrop_failed = false;
        if self.visible {
            self.recompute_canvas_and_targets(cfg, None);
        }
    }

    pub fn sync_display_bounds(&mut self, cfg: &Config) {
        self.last_cfg = cfg.clone();
        if self.visible {
            self.recompute_canvas_and_targets(cfg, None);
        }
    }

    pub fn drain_actions(&mut self) -> Vec<BannerAction> {
        self.pending_actions.drain(..).collect()
    }

    pub fn push_notification(
        &mut self,
        item: NotificationItem,
        im_hwnd: Option<isize>,
        cfg: &Config,
        target_mon: &MonitorDesc,
        target_fullscreen: bool,
        index: &IndexStore,
        engine: &RenderEngine,
    ) -> bool {
        self.last_cfg = cfg.clone();
        if !cfg.notif_takeover_enabled || cfg.dnd_enabled {
            return false;
        }
        if is_app_blocked(&item.raw_app_id, &item.app_name, &cfg.notif_banner_blocked_apps) {
            return false;
        }
        let compact_override = match decide_fullscreen_action(cfg.notif_banner_fullscreen, target_fullscreen) {
            FullscreenBannerAction::Suppress => return false,
            FullscreenBannerAction::CompactPill => true,
            FullscreenBannerAction::Normal => false,
        };

        // Coalesce duplicate live notifications
        if item.id != 0
            && (self.active.iter().any(|e| !e.removing && e.item.id == item.id)
                || self.queued.iter().any(|e| e.item.id == item.id))
        {
            return false;
        }

        self.push_entry_inner(item, im_hwnd, compact_override, cfg, target_mon, index, engine);
        true
    }

    /// Triggers an immediate demo banner with current draft config (for Settings live preview).
    pub fn push_test_banner(
        &mut self,
        otp: bool,
        cfg: &Config,
        target_mon: &MonitorDesc,
        index: &IndexStore,
        engine: &RenderEngine,
    ) {
        self.last_cfg = cfg.clone();
        let lang = Lang::resolve(cfg.language);
        let item = build_test_notification(otp, lang);
        self.push_entry_inner(item, None, false, cfg, target_mon, index, engine);
    }

    fn push_entry_inner(
        &mut self,
        item: NotificationItem,
        im_hwnd: Option<isize>,
        compact_override: bool,
        cfg: &Config,
        target_mon: &MonitorDesc,
        index: &IndexStore,
        engine: &RenderEngine,
    ) {
        let uid = self.next_uid;
        self.next_uid = self.next_uid.saturating_add(1);
        let is_otp = cfg.notif_banner_otp_detect && item.otp_code.is_some();
        let duration_ms = effective_duration_ms(is_otp, cfg) as f32;
        let (resp, bounce) = banner_motion_params(cfg);
        let slide_dir = entry_slide_x_offset(cfg.notif_banner_position);

        let mut x_spring = Spring::new(slide_dir, resp, bounce);
        x_spring.set_target(0.0);
        let mut scale_spring = Spring::new(0.92, resp, bounce);
        scale_spring.set_target(1.0);
        let mut alpha_spring = Spring::new(0.0, 0.16, 0.0);
        alpha_spring.set_target(1.0);

        let accent_hint = resolve_item_accent_hint(&item, &mut self.icon_accents, index);
        let entry = BannerEntry {
            uid,
            item,
            im_hwnd,
            compact_override,
            elapsed_ms: 0.0,
            duration_ms,
            hovered: false,
            copied_at: None,
            accent_hint,
            y_spring: Spring::new(0.0, resp, bounce),
            x_spring,
            scale_spring,
            alpha_spring,
            removing: false,
        };

        let was_empty = self.active.is_empty();
        self.recompute_canvas_and_targets(cfg, Some(target_mon));

        if cfg.notif_banner_preset == NotifBannerPreset::DynamicIsland && !compact_override {
            self.active.push(entry);
            while self.active.len() > 8 {
                self.active.remove(0);
            }
            self.island_idx = self.active.len().saturating_sub(1);
            self.island_collapsing = false;
            if was_empty {
                let cx = self.canvas_logical_w() * 0.5;
                self.island_cx.snap(cx);
                self.island_y.snap(CANVAS_PAD_Y_DIP);
                self.island_w.snap(ISLAND_COLLAPSED_W);
                self.island_h.snap(ISLAND_COLLAPSED_H);
                self.island_r.snap(ISLAND_COLLAPSED_H * 0.5);
                self.island_content_alpha.snap(0.0);
            }
            self.sync_island_targets(cfg);
        } else {
            let max_vis = if compact_override || cfg.notif_banner_preset == NotifBannerPreset::CompactPill {
                1
            } else {
                cfg.notif_banner_max_visible.clamp(1, 5) as usize
            };
            if self.active.iter().filter(|e| !e.removing).count() < max_vis {
                self.active.push(entry);
                self.sync_stack_targets(cfg, true);
            } else {
                self.queued.push_back(entry);
            }
        }

        if !self.visible {
            self.visible = true;
            self.last_anim_tick = Instant::now();
            self.render_and_present(engine, cfg, index);
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.canvas_rect_px.left,
                    self.canvas_rect_px.top,
                    self.canvas_rect_px.right - self.canvas_rect_px.left,
                    self.canvas_rect_px.bottom - self.canvas_rect_px.top,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
        } else {
            self.render_and_present(engine, cfg, index);
        }
    }

    pub fn tick_vsync(&mut self, engine: &RenderEngine, cfg: &Config, index: &IndexStore) -> bool {
        if !self.visible {
            return false;
        }
        self.last_cfg = cfg.clone();
        let now = Instant::now();
        let raw_dt = now.saturating_duration_since(self.last_anim_tick).as_secs_f32();
        self.last_anim_tick = now;
        let dt = raw_dt.clamp(0.001, 0.05);
        let dt_ms = dt * 1000.0;
        let anim_on = cfg.animations_enabled && cfg.notif_banner_motion != NotifBannerMotion::Reduced;

        // Advance timers & copied feedback expiry
        let mut any_changed = false;
        for e in &mut self.active {
            if let Some(cp) = e.copied_at {
                if now.saturating_duration_since(cp) >= Duration::from_millis(850) {
                    e.copied_at = None;
                    if !e.removing && e.duration_ms > 0.0 {
                        e.removing = true;
                        e.alpha_spring.set_target(0.0);
                        e.scale_spring.set_target(0.92);
                        any_changed = true;
                    }
                }
            }
            if !e.removing && !e.hovered && e.duration_ms > 0.0 {
                e.elapsed_ms += dt_ms;
                if e.elapsed_ms >= e.duration_ms {
                    e.removing = true;
                    e.alpha_spring.set_target(0.0);
                    e.scale_spring.set_target(0.92);
                    e.x_spring.set_target(entry_slide_x_offset(cfg.notif_banner_position) * 0.65);
                    any_changed = true;
                }
            }
        }

        let is_island = cfg.notif_banner_preset == NotifBannerPreset::DynamicIsland
            && self.active.first().is_none_or(|e| !e.compact_override);

        if is_island {
            self.active.retain(|e| !e.removing);
            if self.active.is_empty() {
                if !self.island_collapsing {
                    self.island_collapsing = true;
                    self.island_w.set_target(ISLAND_COLLAPSED_W);
                    self.island_h.set_target(ISLAND_COLLAPSED_H);
                    self.island_r.set_target(ISLAND_COLLAPSED_H * 0.5);
                    self.island_content_alpha.set_target(0.0);
                    any_changed = true;
                }
            } else {
                if self.island_idx >= self.active.len() {
                    self.island_idx = self.active.len() - 1;
                }
                self.island_collapsing = false;
                self.sync_island_targets(cfg);
            }

            if anim_on {
                any_changed |= self.island_cx.step(dt);
                any_changed |= self.island_y.step(dt);
                any_changed |= self.island_w.step(dt);
                any_changed |= self.island_h.step(dt);
                any_changed |= self.island_r.step(dt);
                any_changed |= self.island_content_alpha.step(dt);
            } else {
                self.island_cx.snap(self.island_cx.target);
                self.island_y.snap(self.island_y.target);
                self.island_w.snap(self.island_w.target);
                self.island_h.snap(self.island_h.target);
                self.island_r.snap(self.island_r.target);
                self.island_content_alpha.snap(self.island_content_alpha.target);
            }

            if self.island_collapsing
                && (self.island_w.value - ISLAND_COLLAPSED_W).abs() < 2.0
                && self.island_content_alpha.value < 0.04
            {
                self.hide_and_trim();
                return false;
            }
        } else {
            let max_vis = cfg.notif_banner_max_visible.clamp(1, 5) as usize;
            let live_cnt = self.active.iter().filter(|e| !e.removing).count();
            if live_cnt < max_vis {
                while self.active.iter().filter(|e| !e.removing).count() < max_vis {
                    let Some(next) = self.queued.pop_front() else {
                        break;
                    };
                    self.active.push(next);
                    any_changed = true;
                }
            }
            self.sync_stack_targets(cfg, false);
            for e in &mut self.active {
                if anim_on {
                    any_changed |= e.y_spring.step(dt);
                    any_changed |= e.x_spring.step(dt);
                    any_changed |= e.scale_spring.step(dt);
                    any_changed |= e.alpha_spring.step(dt);
                } else {
                    e.y_spring.snap(e.y_spring.target);
                    e.x_spring.snap(e.x_spring.target);
                    e.scale_spring.snap(e.scale_spring.target);
                    e.alpha_spring.snap(e.alpha_spring.target);
                }
            }
            let prev_len = self.active.len();
            self.active.retain(|e| !(e.removing && e.alpha_spring.value <= 0.03));
            if self.active.len() != prev_len {
                any_changed = true;
            }
            if self.active.is_empty() && self.queued.is_empty() {
                self.hide_and_trim();
                return false;
            }
        }

        // Always redraw when progress bar or hover/springs are ticking
        self.render_and_present(engine, cfg, index);
        let _ = any_changed;
        true
    }

    pub fn hide_and_trim(&mut self) {
        self.visible = false;
        self.pinned_preview = false;
        self.active.clear();
        self.queued.clear();
        self.hits.clear();
        self.hovered_hit = None;
        self.hovered_card_uid = None;
        self.hover_pt = None;
        self.last_rgn_rects = None;
        self.images.clear();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let _ = SetWindowRgn(self.hwnd, None, false);
        }
        if let Some(bd) = &mut self.backdrop {
            let _ = bd.sync_cards(false, true, &[], 0.0, 1.0);
        }
        self.surface.trim_gpu_memory();
    }

    fn canvas_logical_w(&self) -> f32 {
        (self.canvas_rect_px.right - self.canvas_rect_px.left).max(1) as f32 / self.canvas_scale.max(1.0)
    }

    fn canvas_logical_h(&self) -> f32 {
        (self.canvas_rect_px.bottom - self.canvas_rect_px.top).max(1) as f32 / self.canvas_scale.max(1.0)
    }

    fn recompute_canvas_and_targets(&mut self, cfg: &Config, mon_override: Option<&MonitorDesc>) {
        let mon = mon_override.cloned().unwrap_or_else(|| {
            if self.visible && self.canvas_mon_handle != 0 {
                if let Some(existing) = crate::native::enumerate_monitors()
                    .into_iter()
                    .find(|m| m.handle == self.canvas_mon_handle)
                {
                    return existing;
                }
            }
            resolve_target_monitor(cfg)
        });
        let scale = mon.scale().max(1.0);
        let mon_w_dip = mon.width_px() as f32 / scale;
        let mon_h_dip = mon.height_px() as f32 / scale;

        let card_w = cfg.notif_banner_width.clamp(280, 520) as f32;
        let canvas_w_dip = (card_w + CANVAS_PAD_X_DIP * 2.0 + 48.0).min(mon_w_dip).max(360.0);
        let canvas_h_dip = match cfg.notif_banner_preset {
            NotifBannerPreset::DynamicIsland => 240.0f32.min(mon_h_dip),
            NotifBannerPreset::CompactPill => 120.0f32.min(mon_h_dip),
            NotifBannerPreset::FluentGlass => {
                let max_c = cfg.notif_banner_max_visible.clamp(1, 5) as f32;
                (max_c * 145.0 + 90.0).min(mon_h_dip * 0.78).max(220.0)
            }
        };

        let cw_px = (canvas_w_dip * scale).round() as i32;
        let ch_px = (canvas_h_dip * scale).round() as i32;

        let margin_x_px = (cfg.notif_banner_margin_x.clamp(0, 160) as f32 * scale).round() as i32;
        let margin_y_px = (cfg.notif_banner_margin_y.clamp(0, 160) as f32 * scale).round() as i32;
        let pad_x_px = (CANVAS_PAD_X_DIP * scale).round() as i32;
        let pad_y_px = (CANVAS_PAD_Y_DIP * scale).round() as i32;
        let task_reserve_px = (54.0 * scale).round() as i32;

        let pos = effective_banner_position(cfg.notif_banner_preset, cfg.notif_banner_position, cfg.bar_edge);
        let left_px = match pos {
            NotifBannerPosition::TopCenter => mon.bounds.left + (mon.width_px() - cw_px) / 2,
            NotifBannerPosition::TopLeft | NotifBannerPosition::BottomLeft => {
                mon.bounds.left + margin_x_px - pad_x_px
            }
            NotifBannerPosition::TopRight | NotifBannerPosition::BottomRight | NotifBannerPosition::FollowTaskbar => {
                mon.bounds.right - margin_x_px + pad_x_px - cw_px
            }
        };
        let top_px = match pos {
            NotifBannerPosition::TopCenter => mon.bounds.top + margin_y_px - pad_y_px,
            NotifBannerPosition::TopLeft | NotifBannerPosition::TopRight => {
                mon.bounds.top + margin_y_px - pad_y_px
            }
            NotifBannerPosition::BottomLeft | NotifBannerPosition::BottomRight | NotifBannerPosition::FollowTaskbar => {
                mon.bounds.bottom - margin_y_px - task_reserve_px + pad_y_px - ch_px
            }
        };

        let next_rect = RECT {
            left: left_px,
            top: top_px,
            right: left_px + cw_px,
            bottom: top_px + ch_px,
        };
        let size_changed = self.surface.width != cw_px || self.surface.height != ch_px;
        let rect_changed = self.canvas_rect_px != next_rect;
        self.canvas_rect_px = next_rect;
        self.canvas_scale = scale;
        self.canvas_mon_handle = mon.handle;

        if size_changed {
            let _ = self.surface.resize(cw_px.max(1), ch_px.max(1));
        }
        if size_changed || rect_changed {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    next_rect.left,
                    next_rect.top,
                    cw_px.max(1),
                    ch_px.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
    }

    fn sync_island_targets(&mut self, cfg: &Config) {
        let cw = self.canvas_logical_w();
        let cx = cw * 0.5;
        self.island_cx.set_target(cx);
        self.island_y.set_target(CANVAS_PAD_Y_DIP);
        if let Some(entry) = self.active.get(self.island_idx) {
            let w = cfg.notif_banner_width.clamp(280, 520) as f32;
            let h = compute_card_height(entry, cfg, w, true);
            let r = cfg.notif_banner_radius.clamp(6.0, 32.0).min(h * 0.5);
            self.island_w.set_target(w);
            self.island_h.set_target(h);
            self.island_r.set_target(r);
            self.island_content_alpha.set_target(1.0);
        }
    }

    fn sync_stack_targets(&mut self, cfg: &Config, snap_new_y: bool) {
        let card_w = if cfg.notif_banner_preset == NotifBannerPreset::CompactPill {
            (cfg.notif_banner_width.clamp(280, 520) as f32).min(360.0)
        } else {
            cfg.notif_banner_width.clamp(280, 520) as f32
        };
        let pos = effective_banner_position(cfg.notif_banner_preset, cfg.notif_banner_position, cfg.bar_edge);
        let bottom_up = matches!(
            pos,
            NotifBannerPosition::BottomLeft | NotifBannerPosition::BottomRight | NotifBannerPosition::FollowTaskbar
        );
        let ch = self.canvas_logical_h();
        let mut cursor_y = if bottom_up {
            ch - CANVAS_PAD_Y_DIP
        } else {
            CANVAS_PAD_Y_DIP
        };

        for entry in &mut self.active {
            let h = compute_card_height(entry, cfg, card_w, false);
            let target_y = if bottom_up {
                cursor_y - h
            } else {
                cursor_y
            };
            if snap_new_y && (entry.y_spring.value == 0.0 && entry.alpha_spring.value < 0.05) {
                entry.y_spring.snap(target_y);
            } else {
                entry.y_spring.set_target(target_y);
            }
            if !entry.removing {
                if bottom_up {
                    cursor_y -= h + STACK_GAP;
                } else {
                    cursor_y += h + STACK_GAP;
                }
            }
        }
    }

    fn render_and_present(&mut self, engine: &RenderEngine, cfg: &Config, index: &IndexStore) {
        if self.surface.is_device_lost() {
            let _ = self.surface.recover();
        }
        if self.surface.device_generation != self.surface_gen {
            self.surface_gen = self.surface.device_generation;
            self.images.clear();
            self.icons.clear();
        }

        let scale = self.canvas_scale.max(1.0);
        let cw_dip = self.canvas_logical_w();
        let ch_dip = self.canvas_logical_h();
        let pos = effective_banner_position(cfg.notif_banner_preset, cfg.notif_banner_position, cfg.bar_edge);
        let is_island = cfg.notif_banner_preset == NotifBannerPreset::DynamicIsland
            && self.active.first().is_none_or(|e| !e.compact_override);
        let dark = cfg.is_dark();
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);

        let (mat, blur_sigma, blur_sat, use_winrt_blur) =
            resolve_banner_backdrop_params_scaled(cfg, scale);
        let mut card_rects_meta: Vec<CardRectMeta> = Vec::new();
        let mut rgn_rects_px: Vec<RECT> = Vec::new();

        self.hits.clear();
        self.image_tick = self.image_tick.wrapping_add(1);

        self.surface.begin_draw(scale);
        let dc = self.surface.dc.clone();
        let dc = &dc;
        unsafe {
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            dc.Clear(None);
        }

        if is_island {
            let w = self.island_w.value.max(40.0);
            let h = self.island_h.value.max(24.0);
            let x = self.island_cx.value - w * 0.5;
            let y = self.island_y.value;
            let r = self.island_r.value.min(w * 0.5).min(h * 0.5);
            let c_alpha = self.island_content_alpha.value.clamp(0.0, 1.0);

            if let Some(entry) = self.active.get(self.island_idx).cloned() {
                let accent_override = match cfg.notif_banner_color_mode {
                    NotifBannerColorMode::DynamicIcon => entry.accent_hint,
                    NotifBannerColorMode::Custom => Some(Rgba::new(
                        cfg.notif_banner_custom_accent_rgb[0],
                        cfg.notif_banner_custom_accent_rgb[1],
                        cfg.notif_banner_custom_accent_rgb[2],
                        1.0,
                    )),
                    NotifBannerColorMode::FollowSystem => None,
                };
                if let Some(glow) = accent_override {
                    draw_squircle_glow(engine, dc, x, y, w, h, r, glow.with_alpha(0.75 * c_alpha), 0.72);
                }
                let pal = resolve_card_palette(cfg, mat, accent_override);
                draw_banner_shell(engine, dc, x, y, w, h, r, cfg.notif_banner_squircle, &pal);
                if c_alpha > 0.06 {
                    self.draw_entry_contents(
                        engine,
                        dc,
                        &entry,
                        self.island_idx,
                        x,
                        y,
                        w,
                        h,
                        c_alpha,
                        false,
                        self.active.len(),
                        self.island_idx,
                        cfg,
                        &pal,
                        index,
                        s,
                    );
                }
                card_rects_meta.push(CardRectMeta {
                    x,
                    y,
                    w,
                    h,
                    r,
                    alpha: 1.0,
                });
                rgn_rects_px.push(dip_rect_to_px(x - 2.0, y - 2.0, w + 4.0, h + 4.0, scale));
            } else {
                let pal = resolve_card_palette(cfg, mat, None);
                draw_banner_shell(engine, dc, x, y, w, h, r, cfg.notif_banner_squircle, &pal);
                card_rects_meta.push(CardRectMeta {
                    x,
                    y,
                    w,
                    h,
                    r,
                    alpha: (w / ISLAND_COLLAPSED_W).clamp(0.2, 1.0),
                });
            }
        } else {
            let card_w = if cfg.notif_banner_preset == NotifBannerPreset::CompactPill {
                (cfg.notif_banner_width.clamp(280, 520) as f32).min(360.0)
            } else {
                cfg.notif_banner_width.clamp(280, 520) as f32
            };
            let base_x = match pos {
                NotifBannerPosition::TopCenter => (cw_dip - card_w) * 0.5,
                NotifBannerPosition::TopLeft | NotifBannerPosition::BottomLeft => CANVAS_PAD_X_DIP,
                _ => cw_dip - CANVAS_PAD_X_DIP - card_w,
            };
            let entries = self.active.clone();
            for (idx, entry) in entries.iter().enumerate() {
                let compact = entry.compact_override
                    || cfg.notif_banner_preset == NotifBannerPreset::CompactPill;
                let h = compute_card_height(entry, cfg, card_w, false);
                let sc = entry.scale_spring.value.clamp(0.75, 1.06);
                let w = card_w * sc;
                let ch = h * sc;
                let x = base_x + entry.x_spring.value + (card_w - w) * 0.5;
                let y = entry.y_spring.value + (h - ch) * 0.5;
                let r = if compact {
                    ch * 0.5
                } else {
                    cfg.notif_banner_radius.clamp(4.0, 32.0).min(ch * 0.5)
                };
                let alpha = entry.alpha_spring.value.clamp(0.0, 1.0);
                if alpha <= 0.02 {
                    continue;
                }
                let accent_override = match cfg.notif_banner_color_mode {
                    NotifBannerColorMode::DynamicIcon => entry.accent_hint,
                    NotifBannerColorMode::Custom => Some(Rgba::new(
                        cfg.notif_banner_custom_accent_rgb[0],
                        cfg.notif_banner_custom_accent_rgb[1],
                        cfg.notif_banner_custom_accent_rgb[2],
                        1.0,
                    )),
                    NotifBannerColorMode::FollowSystem => None,
                };
                if cfg.notif_banner_color_mode == NotifBannerColorMode::DynamicIcon {
                    if let Some(glow) = accent_override {
                        draw_squircle_glow(engine, dc, x, y, w, ch, r, glow.with_alpha(0.35 * alpha), 0.45);
                    }
                }
                let pal = resolve_card_palette(cfg, mat, accent_override);
                let shell_pal = pal.shell_with_alpha(alpha);
                draw_banner_shell(engine, dc, x, y, w, ch, r, cfg.notif_banner_squircle, &shell_pal);
                self.draw_entry_contents(
                    engine,
                    dc,
                    entry,
                    idx,
                    x,
                    y,
                    w,
                    ch,
                    alpha,
                    compact,
                    1,
                    0,
                    cfg,
                    &pal,
                    index,
                    s,
                );
                card_rects_meta.push(CardRectMeta {
                    x,
                    y,
                    w,
                    h: ch,
                    r,
                    alpha,
                });
                rgn_rects_px.push(dip_rect_to_px(x - 2.0, y - 2.0, w + 4.0, ch + 4.0, scale));
            }

            if !self.queued.is_empty() && !entries.is_empty() {
                let pill_w = 136.0;
                let pill_h = 26.0;
                let last_y = entries
                    .iter()
                    .map(|e| e.y_spring.value + compute_card_height(e, cfg, card_w, false))
                    .fold(CANVAS_PAD_Y_DIP, f32::max);
                let pill_y = if matches!(
                    pos,
                    NotifBannerPosition::BottomLeft
                        | NotifBannerPosition::BottomRight
                        | NotifBannerPosition::FollowTaskbar
                ) {
                    (entries
                        .iter()
                        .map(|e| e.y_spring.value)
                        .fold(ch_dip, f32::min)
                        - pill_h
                        - 8.0)
                        .max(4.0)
                } else {
                    (last_y + 8.0).min(ch_dip - pill_h - 4.0)
                };
                let pill_x = base_x + (card_w - pill_w) * 0.5;
                let pal = resolve_card_palette(cfg, mat, None);
                fill_round_rect(dc, pill_x, pill_y, pill_w, pill_h, 13.0, pal.bg);
                stroke_round_rect(dc, pill_x + 0.5, pill_y + 0.5, pill_w - 1.0, pill_h - 1.0, 13.0, 1.0, pal.border);
                let more_lbl = format!("+{} {}", self.queued.len(), s.notif_banner_more);
                draw_text(
                    dc,
                    &more_lbl,
                    &engine.fonts.caption_bold_center,
                    pill_x,
                    pill_y,
                    pill_w,
                    pill_h,
                    pal.text_primary,
                );
                self.hits.push((
                    HitRect::new(pill_x, pill_y, pill_w, pill_h),
                    HitAct::OverflowOpenCenter,
                ));
                card_rects_meta.push(CardRectMeta {
                    x: pill_x,
                    y: pill_y,
                    w: pill_w,
                    h: pill_h,
                    r: 13.0,
                    alpha: 1.0,
                });
                rgn_rects_px.push(dip_rect_to_px(
                    pill_x - 2.0,
                    pill_y - 2.0,
                    pill_w + 4.0,
                    pill_h + 4.0,
                    scale,
                ));
            }
        }

        let _ = self.surface.end_and_present();

        // Sync multi-card WinRT live blur under DCompSurface
        if use_winrt_blur {
            if self.backdrop.as_ref().is_some_and(MultiCardWinrtBackdrop::is_retired) {
                self.backdrop = None;
            }
            if self.backdrop.is_none() && !self.backdrop_failed {
                match MultiCardWinrtBackdrop::new(self.hwnd, dark, blur_sigma, blur_sat) {
                    Ok(bd) => self.backdrop = Some(bd),
                    Err(_) => self.backdrop_failed = true,
                }
            }
            if let Some(bd) = &mut self.backdrop {
                let px_cards: Vec<(f32, f32, f32, f32, f32, f32)> = card_rects_meta
                    .iter()
                    .map(|c| {
                        (
                            c.x * scale,
                            c.y * scale,
                            c.w * scale,
                            c.h * scale,
                            c.r * scale,
                            c.alpha,
                        )
                    })
                    .collect();
                if bd.sync_cards(true, dark, &px_cards, blur_sigma, blur_sat).is_err() {
                    self.backdrop = None;
                }
            }
        } else if let Some(bd) = &mut self.backdrop {
            let _ = bd.sync_cards(false, dark, &[], 0.0, 1.0);
        }

        self.sync_window_rgn(&rgn_rects_px);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_entry_contents(
        &mut self,
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        entry: &BannerEntry,
        entry_idx: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        alpha: f32,
        compact: bool,
        island_total: usize,
        island_cur: usize,
        cfg: &Config,
        pal: &BannerPalette,
        index: &IndexStore,
        s: &crate::i18n::Strings,
    ) {
        let pad = 12.0;
        let icon_sz = if compact { 26.0 } else { 40.0 };
        let icon_x = x + pad;
        let icon_y = if compact {
            y + (h - icon_sz) * 0.5
        } else {
            y + pad + 2.0
        };

        let icon_bmp = self.resolve_entry_icon(dc, &entry.item, entry.im_hwnd, index);
        if let Some(bmp) = icon_bmp {
            let dst = D2D_RECT_F {
                left: icon_x,
                top: icon_y,
                right: icon_x + icon_sz,
                bottom: icon_y + icon_sz,
            };
            let ir = if entry.item.logo_circle {
                icon_sz * 0.5
            } else if compact {
                7.0
            } else {
                10.0
            };
            draw_bitmap_rounded(dc, &bmp, dst, ir, true);
        } else {
            let ir = if compact { 7.0 } else { 10.0 };
            fill_round_rect(
                dc,
                icon_x,
                icon_y,
                icon_sz,
                icon_sz,
                ir,
                mul_alpha(pal.accent, 0.24 * alpha),
            );
            let ch = entry
                .item
                .app_name
                .chars()
                .next()
                .unwrap_or('N')
                .to_uppercase()
                .to_string();
            draw_text(
                dc,
                &ch,
                &engine.fonts.body_bold_center,
                icon_x,
                icon_y,
                icon_sz,
                icon_sz,
                mul_alpha(pal.accent, alpha),
            );
        }

        let text_x = icon_x + icon_sz + 10.0;
        let right_pad = if entry.hovered { 56.0 } else { 14.0 };
        let mut text_w = (w - (text_x - x) - right_pad).max(60.0);

        if compact {
            let summary = if let Some(ref otp) = entry.item.otp_code {
                format!("{} · {}", entry.item.app_name, otp)
            } else if !entry.item.title.is_empty() && !entry.item.body.is_empty() {
                format!("{} — {}", entry.item.title, entry.item.body)
            } else if !entry.item.title.is_empty() {
                entry.item.title.clone()
            } else {
                entry.item.app_name.clone()
            };
            draw_text_clipped(
                dc,
                &summary,
                &engine.fonts.body_left,
                text_x,
                y,
                text_w,
                h,
                mul_alpha(pal.text_primary, alpha),
            );
            self.hits.push((HitRect::new(x, y, w, h), HitAct::CardBody(entry_idx)));
            return;
        }

        // Optional inline/hero thumbnail on the right (non-OTP, non-hovered overlap safe)
        let hero_path = if cfg.notif_banner_show_images && entry.item.otp_code.is_none() {
            if !entry.item.hero_image.is_empty() {
                Some(entry.item.hero_image.as_str())
            } else if !entry.item.inline_image.is_empty() {
                Some(entry.item.inline_image.as_str())
            } else {
                None
            }
        } else {
            None
        };
        let hero_bmp = hero_path.and_then(|p| self.get_image(dc, p, 240, 240));
        if let Some((ref bmp, _, _)) = hero_bmp {
            let thumb = 48.0;
            let tx = x + w - pad - thumb - if entry.hovered { 30.0 } else { 0.0 };
            let ty = y + 26.0;
            text_w = (tx - text_x - 8.0).max(60.0);
            draw_bitmap_rounded(
                dc,
                bmp,
                D2D_RECT_F {
                    left: tx,
                    top: ty,
                    right: tx + thumb,
                    bottom: ty + thumb,
                },
                8.0,
                true,
            );
        }

        // Top meta line: app name + timestamp (or copied badge)
        let meta_y = y + 10.0;
        let ts_label = if entry.copied_at.is_some() {
            s.notif_banner_copied.to_string()
        } else if entry.item.arrival_time > 0 {
            format_filetime_label(entry.item.arrival_time, Lang::resolve(cfg.language))
        } else {
            String::new()
        };
        let app_lbl = if entry.item.app_name.is_empty() {
            "Windows".to_string()
        } else {
            entry.item.app_name.clone()
        };
        draw_text_clipped(
            dc,
            &app_lbl,
            &engine.fonts.caption_bold_left,
            text_x,
            meta_y,
            (text_w - 58.0).max(40.0),
            16.0,
            mul_alpha(pal.text_secondary, alpha),
        );
        if !ts_label.is_empty() {
            let ts_col = if entry.copied_at.is_some() {
                pal.accent
            } else {
                pal.text_secondary
            };
            draw_text(
                dc,
                &ts_label,
                &engine.fonts.caption,
                x + w - pad - 68.0 - if entry.hovered { 48.0 } else { 0.0 },
                meta_y,
                68.0,
                16.0,
                mul_alpha(ts_col, alpha),
            );
        }

        // OTP specialized layout vs standard title + body
        if let Some(ref otp) = entry.item.otp_code {
            if cfg.notif_banner_otp_detect {
                let code_y = meta_y + 20.0;
                let pill_w = 72.0;
                let pill_h = 30.0;
                let pill_x = x + w - pad - pill_w;
                let pill_y = code_y + 2.0;

                draw_text_clipped(
                    dc,
                    otp,
                    &engine.fonts.title_lg,
                    text_x,
                    code_y,
                    (pill_x - text_x - 8.0).max(70.0),
                    34.0,
                    mul_alpha(pal.accent, alpha),
                );
                let cp_rect = HitRect::new(pill_x, pill_y, pill_w, pill_h);
                let cp_hov = self.hovered_hit == Some(self.hits.len());
                let pill_active = entry.copied_at.is_some() || cp_hov;
                let pill_bg = if pill_active {
                    mul_alpha(pal.accent, alpha)
                } else {
                    pal.accent.with_alpha(if pal.is_dark_surface { 0.24 } else { 0.15 } * alpha)
                };
                let pill_fg = if pill_active {
                    contrast_ink_on(pal.accent, alpha)
                } else {
                    mul_alpha(pal.accent, alpha)
                };
                fill_round_rect(dc, cp_rect.x, cp_rect.y, cp_rect.w, cp_rect.h, 15.0, pill_bg);
                if !pill_active {
                    stroke_round_rect(
                        dc,
                        cp_rect.x + 0.5,
                        cp_rect.y + 0.5,
                        cp_rect.w - 1.0,
                        cp_rect.h - 1.0,
                        15.0,
                        1.0,
                        pal.accent.with_alpha(0.35 * alpha),
                    );
                }
                let btn_txt = if entry.copied_at.is_some() {
                    s.notif_banner_copied
                } else {
                    s.notif_banner_copy_code
                };
                draw_text(
                    dc,
                    btn_txt,
                    &engine.fonts.caption_bold_center,
                    cp_rect.x,
                    cp_rect.y,
                    cp_rect.w,
                    cp_rect.h,
                    pill_fg,
                );
                self.hits.push((cp_rect, HitAct::CopyOtp(entry_idx)));
            }
        } else {
            let mut cur_y = meta_y + 19.0;
            if !entry.item.title.is_empty() {
                draw_text_clipped(
                    dc,
                    &entry.item.title,
                    &engine.fonts.body_bold_left,
                    text_x,
                    cur_y,
                    text_w,
                    20.0,
                    mul_alpha(pal.text_primary, alpha),
                );
                cur_y += 21.0;
            }
            if !entry.item.body.is_empty() {
                let body_h = (h - (cur_y - y) - 14.0
                    - if cfg.notif_banner_show_actions && !entry.item.actions.is_empty() {
                        32.0
                    } else {
                        0.0
                    })
                .clamp(18.0, 46.0);
                draw_text_clipped(
                    dc,
                    &entry.item.body,
                    &engine.fonts.body_wrap,
                    text_x,
                    cur_y,
                    text_w,
                    body_h,
                    mul_alpha(pal.text_secondary, alpha),
                );
            }
        }

        // Action buttons row
        if cfg.notif_banner_show_actions && !entry.item.actions.is_empty() {
            let btn_y = y + h - 36.0;
            let btn_h = 24.0;
            let max_btns = entry.item.actions.len().min(3);
            let avail_w = (w - (text_x - x) - pad).max(120.0);
            let gap = 6.0;
            let btn_w = ((avail_w - gap * (max_btns as f32 - 1.0)) / max_btns as f32).clamp(56.0, 118.0);
            let btn_r = (cfg.notif_banner_radius.clamp(4.0, 32.0) - 8.0).clamp(6.0, 12.0);
            for (a_idx, act) in entry.item.actions.iter().take(max_btns).enumerate() {
                let bx = text_x + a_idx as f32 * (btn_w + gap);
                let br = HitRect::new(bx, btn_y, btn_w, btn_h);
                let hov = self.hovered_hit == Some(self.hits.len());
                fill_round_rect(
                    dc,
                    br.x,
                    br.y,
                    br.w,
                    br.h,
                    btn_r,
                    if hov {
                        pal.accent.with_alpha(if pal.is_dark_surface { 0.28 } else { 0.18 } * alpha)
                    } else {
                        mul_alpha(pal.card_btn, alpha)
                    },
                );
                stroke_round_rect(
                    dc,
                    br.x + 0.5,
                    br.y + 0.5,
                    br.w - 1.0,
                    br.h - 1.0,
                    (btn_r - 0.5).max(1.0),
                    1.0,
                    if hov {
                        pal.accent.with_alpha(0.45 * alpha)
                    } else {
                        mul_alpha(pal.card_btn_border, alpha)
                    },
                );
                draw_text_clipped(
                    dc,
                    &act.content,
                    &engine.fonts.caption_bold_center,
                    br.x + 6.0,
                    br.y,
                    (br.w - 12.0).max(20.0),
                    br.h,
                    mul_alpha(pal.text_primary, alpha),
                );
                self.hits.push((br, HitAct::ToastBtn(entry_idx, a_idx)));
            }
        }

        // Hover overlay controls: Dismiss (x) and Mute app (bell-off)
        if entry.hovered {
            let r_close = HitRect::new(x + w - 30.0, y + 8.0, 22.0, 22.0);
            let hov_c = self.hovered_hit == Some(self.hits.len());
            fill_round_rect(
                dc,
                r_close.x,
                r_close.y,
                r_close.w,
                r_close.h,
                11.0,
                mul_alpha(if hov_c { pal.close_btn_hover } else { pal.card_btn }, alpha),
            );
            stroke_round_rect(
                dc,
                r_close.x + 0.5,
                r_close.y + 0.5,
                r_close.w - 1.0,
                r_close.h - 1.0,
                11.0,
                1.0,
                mul_alpha(
                    if hov_c {
                        pal.close_icon_hover.with_alpha(0.35)
                    } else {
                        pal.card_btn_border
                    },
                    alpha,
                ),
            );
            draw_text(
                dc,
                "\u{E711}",
                &engine.fonts.icon_xs,
                r_close.x,
                r_close.y,
                r_close.w,
                r_close.h,
                mul_alpha(if hov_c { pal.close_icon_hover } else { pal.text_primary }, alpha),
            );
            self.hits.push((r_close, HitAct::Dismiss(entry_idx)));

            if !entry.item.raw_app_id.is_empty() {
                let r_mute = HitRect::new(x + w - 56.0, y + 8.0, 22.0, 22.0);
                let hov_m = self.hovered_hit == Some(self.hits.len());
                fill_round_rect(
                    dc,
                    r_mute.x,
                    r_mute.y,
                    r_mute.w,
                    r_mute.h,
                    11.0,
                    mul_alpha(if hov_m { pal.card_btn_hover } else { pal.card_btn }, alpha),
                );
                stroke_round_rect(
                    dc,
                    r_mute.x + 0.5,
                    r_mute.y + 0.5,
                    r_mute.w - 1.0,
                    r_mute.h - 1.0,
                    11.0,
                    1.0,
                    mul_alpha(pal.card_btn_border, alpha),
                );
                draw_text(
                    dc,
                    "\u{E74F}",
                    &engine.fonts.icon_xs,
                    r_mute.x,
                    r_mute.y,
                    r_mute.w,
                    r_mute.h,
                    mul_alpha(if hov_m { pal.text_primary } else { pal.text_secondary }, alpha),
                );
                self.hits.push((r_mute, HitAct::MuteApp(entry_idx)));
            }
        }

        // Dynamic Island page indicator dots when multiple notices queued in island
        if island_total > 1 {
            let dot_w = 5.0;
            let dot_gap = 5.0;
            let total_dots_w = island_total as f32 * dot_w + (island_total - 1) as f32 * dot_gap;
            let dx0 = x + (w - total_dots_w) * 0.5;
            let dy = y + h - 9.0;
            for i in 0..island_total {
                let col = if i == island_cur {
                    mul_alpha(pal.accent, alpha)
                } else {
                    mul_alpha(pal.text_secondary, 0.45 * alpha)
                };
                fill_round_rect(
                    dc,
                    dx0 + i as f32 * (dot_w + dot_gap),
                    dy,
                    if i == island_cur { 9.0 } else { dot_w },
                    dot_w,
                    2.5,
                    col,
                );
            }
        }

        // Subtle remaining-time progress bar at bottom edge
        if entry.duration_ms > 0.0 {
            let rem = (1.0 - (entry.elapsed_ms / entry.duration_ms)).clamp(0.0, 1.0);
            let bar_w = (w - 36.0) * rem;
            if bar_w > 2.0 {
                fill_round_rect(
                    dc,
                    x + 18.0,
                    y + h - 3.5,
                    bar_w,
                    2.0,
                    1.0,
                    pal.accent.with_alpha(if entry.hovered { 0.85 } else { 0.45 } * alpha),
                );
            }
        }

        // Card body catch-all hit (pushed last so child buttons win hit test)
        self.hits.push((HitRect::new(x, y, w, h), HitAct::CardBody(entry_idx)));
    }

    fn resolve_entry_icon(
        &mut self,
        dc: &ID2D1DeviceContext,
        item: &NotificationItem,
        im_hwnd: Option<isize>,
        index: &IndexStore,
    ) -> Option<ID2D1Bitmap> {
        if !item.logo_image.is_empty() {
            if let Some((bmp, _, _)) = self.get_image(dc, &item.logo_image, 128, 128) {
                return Some(bmp);
            }
        }
        if let Some(hw) = im_hwnd {
            if let Some(bmp) = self.icons.get_or_extract(dc, &item.raw_app_id, "", hw) {
                return Some(bmp);
            }
        }
        let exe_path = index
            .apps
            .iter()
            .find_map(|a| {
                let p = a.path.to_string_lossy();
                if p.eq_ignore_ascii_case(&item.raw_app_id)
                    || a.name.eq_ignore_ascii_case(&item.app_name)
                    || (!item.raw_app_id.is_empty()
                        && p.rsplit('\\')
                            .next()
                            .is_some_and(|f| f.eq_ignore_ascii_case(&item.raw_app_id)))
                {
                    Some(p.into_owned())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        if !exe_path.is_empty() {
            if let Some(bmp) = self.icons.get_or_extract(dc, &item.raw_app_id, &exe_path, 0) {
                return Some(bmp);
            }
        }
        let key = format!("aumid:{}", item.raw_app_id);
        let aumid_src = if !item.raw_app_id.is_empty() {
            item.raw_app_id.as_str()
        } else {
            ""
        };
        if !aumid_src.is_empty() {
            return self.icons.get_or_extract(dc, &key, aumid_src, 0);
        }
        None
    }

    fn get_image(
        &mut self,
        dc: &ID2D1DeviceContext,
        path: &str,
        max_w: u32,
        max_h: u32,
    ) -> Option<(ID2D1Bitmap, f32, f32)> {
        if path.trim().is_empty() {
            return None;
        }
        let tick = self.image_tick;
        let key = format!("{path}@{max_w}x{max_h}");
        if let Some((stamp, cached)) = self.images.get_mut(&key) {
            *stamp = tick;
            return cached.clone();
        }
        if self.images.len() >= 64 {
            if let Some(oldest) = self
                .images
                .iter()
                .min_by_key(|(_, (st, _))| *st)
                .map(|(k, _)| k.clone())
            {
                self.images.remove(&oldest);
            }
        }
        let loaded = load_wallpaper_d2d_bitmap(dc, path, max_w, max_h).map(|bmp| {
            let sz = unsafe { bmp.GetSize() };
            (bmp, sz.width.max(1.0), sz.height.max(1.0))
        });
        self.images.insert(key, (tick, loaded.clone()));
        loaded
    }

    fn sync_window_rgn(&mut self, rects_px: &[RECT]) {
        if rects_px.is_empty() {
            if self.last_rgn_rects.is_some() {
                self.last_rgn_rects = None;
                unsafe {
                    let _ = SetWindowRgn(self.hwnd, None, true);
                }
            }
            return;
        }
        if self.last_rgn_rects.as_deref() == Some(rects_px) {
            return;
        }
        unsafe {
            let rgn = CreateRectRgn(
                rects_px[0].left,
                rects_px[0].top,
                rects_px[0].right,
                rects_px[0].bottom,
            );
            for rc in &rects_px[1..] {
                let sub = CreateRectRgn(rc.left, rc.top, rc.right, rc.bottom);
                if !sub.0.is_null() {
                    let _ = CombineRgn(rgn, rgn, sub, RGN_OR);
                    let _ = DeleteObject(sub);
                }
            }
            if SetWindowRgn(self.hwnd, rgn, true) == 0 {
                let _ = DeleteObject(rgn);
            } else {
                self.last_rgn_rects = Some(rects_px.to_vec());
            }
        }
    }

    fn hit_at(&self, x_dip: f32, y_dip: f32) -> Option<usize> {
        self.hits.iter().position(|(r, _)| r.contains(x_dip, y_dip))
    }

    fn handle_mouse_move(&mut self, x_px: i32, y_px: i32) {
        let scale = self.canvas_scale.max(1.0);
        let x = x_px as f32 / scale;
        let y = y_px as f32 / scale;
        self.hover_pt = Some((x, y));
        let next_hit = self.hit_at(x, y);
        self.hovered_hit = next_hit;

        let mut new_hovered_uid = None;
        if let Some(idx) = next_hit {
            let entry_idx = match self.hits[idx].1 {
                HitAct::CardBody(i)
                | HitAct::CopyOtp(i)
                | HitAct::Dismiss(i)
                | HitAct::MuteApp(i)
                | HitAct::ToastBtn(i, _) => Some(i),
                _ => None,
            };
            if let Some(i) = entry_idx {
                if let Some(e) = self.active.get(i) {
                    new_hovered_uid = Some(e.uid);
                }
            }
        }
        self.hovered_card_uid = new_hovered_uid;
        for e in &mut self.active {
            e.hovered = Some(e.uid) == new_hovered_uid;
        }
        unsafe {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
        }
    }

    fn handle_mouse_leave(&mut self) {
        self.hover_pt = None;
        self.hovered_hit = None;
        self.hovered_card_uid = None;
        for e in &mut self.active {
            e.hovered = false;
        }
    }

    fn handle_click(&mut self, x_px: i32, y_px: i32, button: u32) {
        let scale = self.canvas_scale.max(1.0);
        let x = x_px as f32 / scale;
        let y = y_px as f32 / scale;
        let Some(hit_idx) = self.hit_at(x, y) else {
            return;
        };
        let act = self.hits[hit_idx].1.clone();

        // Right-click or middle-click anywhere on a card dismisses it quickly
        if button == WM_RBUTTONUP || button == WM_MBUTTONUP {
            let entry_idx = match act {
                HitAct::CardBody(i)
                | HitAct::CopyOtp(i)
                | HitAct::Dismiss(i)
                | HitAct::MuteApp(i)
                | HitAct::ToastBtn(i, _) => Some(i),
                _ => None,
            };
            if let Some(i) = entry_idx {
                self.dismiss_entry_at(i);
            }
            return;
        }

        match act {
            HitAct::Dismiss(i) => self.dismiss_entry_at(i),
            HitAct::MuteApp(i) => {
                if let Some(e) = self.active.get(i) {
                    let app_id = if !e.item.raw_app_id.is_empty() {
                        e.item.raw_app_id.clone()
                    } else {
                        e.item.app_name.clone()
                    };
                    if !app_id.is_empty() {
                        self.pending_actions.push_back(BannerAction::MuteApp(app_id));
                    }
                }
                self.dismiss_entry_at(i);
            }
            HitAct::CopyOtp(i) => {
                if let Some(e) = self.active.get_mut(i) {
                    if let Some(ref otp) = e.item.otp_code {
                        if copy_text_to_clipboard(self.hwnd, otp) {
                            e.copied_at = Some(Instant::now());
                            self.pending_actions.push_back(BannerAction::CopyToastFeedback);
                        }
                    }
                }
            }
            HitAct::ToastBtn(i, a_idx) => {
                if let Some(e) = self.active.get(i) {
                    if let Some(btn) = e.item.actions.get(a_idx).cloned() {
                        self.pending_actions
                            .push_back(BannerAction::ActivateToastButton(e.item.clone(), btn));
                    }
                }
                self.dismiss_entry_at(i);
            }
            HitAct::CardBody(i) => {
                if let Some(e) = self.active.get_mut(i) {
                    if let Some(ref otp) = e.item.otp_code {
                        if self.last_cfg.notif_banner_otp_detect && copy_text_to_clipboard(self.hwnd, otp) {
                            e.copied_at = Some(Instant::now());
                            self.pending_actions.push_back(BannerAction::CopyToastFeedback);
                            return;
                        }
                    }
                    if let Some(im_hw) = e.im_hwnd {
                        self.pending_actions.push_back(BannerAction::ActivateImWindow(im_hw));
                    } else {
                        self.pending_actions
                            .push_back(BannerAction::ActivateNotification(e.item.clone()));
                    }
                }
                self.dismiss_entry_at(i);
            }
            HitAct::OverflowOpenCenter => {
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                self.pending_actions
                    .push_back(BannerAction::OpenNotificationCenter(pt));
            }
        }
        self.wake_main_loop();
    }

    fn dismiss_entry_at(&mut self, idx: usize) {
        if let Some(e) = self.active.get_mut(idx) {
            e.removing = true;
            e.alpha_spring.set_target(0.0);
            e.scale_spring.set_target(0.92);
        }
    }

    fn wake_main_loop(&self) {
        let _ = unsafe { PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for NotificationBannerHost {
    fn drop(&mut self) {
        self.backdrop = None;
        self.surface.detach_for_destroy();
        if !self.hwnd.0.is_null() {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

unsafe extern "system" fn banner_wndproc(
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
        let _ = windows::Win32::Graphics::Gdi::ValidateRect(hwnd, None);
        return LRESULT(0);
    }
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NotificationBannerHost;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let host = &mut *ptr;

    match msg {
        WM_NCHITTEST => {
            if host.hover_pt.is_some() || host.hovered_hit.is_some() {
                return LRESULT(HTCLIENT as isize);
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_SETCURSOR => {
            let cursor = if host.hovered_hit.is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            if let Ok(hc) = LoadCursorW(None, cursor) {
                let _ = SetCursor(hc);
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            host.handle_mouse_move(x, y);
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            host.handle_mouse_leave();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => LRESULT(0),
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            host.handle_click(x, y, msg);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            if !host.active.is_empty() && delta != 0 {
                let step = if delta > 0 { -1 } else { 1 };
                let len = host.active.len() as i32;
                host.island_idx = ((host.island_idx as i32 + step).rem_euclid(len)) as usize;
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[inline]
pub(crate) fn mul_alpha(c: Rgba, factor: f32) -> Rgba {
    c.with_alpha((c.a * factor).clamp(0.0, 1.0))
}

#[inline]
pub(crate) fn contrast_ink_on(bg: Rgba, alpha: f32) -> Rgba {
    let lum = 0.299 * bg.r + 0.587 * bg.g + 0.114 * bg.b;
    if lum > 0.60 {
        Rgba::new(15, 23, 42, alpha)
    } else {
        Rgba::new(255, 255, 255, alpha)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct BannerPalette {
    pub(crate) bg: Rgba,
    pub(crate) border: Rgba,
    pub(crate) specular: Rgba,
    pub(crate) text_primary: Rgba,
    pub(crate) text_secondary: Rgba,
    pub(crate) accent: Rgba,
    pub(crate) card_btn: Rgba,
    pub(crate) card_btn_hover: Rgba,
    pub(crate) card_btn_border: Rgba,
    pub(crate) close_btn_hover: Rgba,
    pub(crate) close_icon_hover: Rgba,
    pub(crate) is_dark_surface: bool,
}

impl BannerPalette {
    pub(crate) fn shell_with_alpha(&self, a: f32) -> Self {
        let mut copy = *self;
        copy.bg = mul_alpha(copy.bg, a);
        copy.border = mul_alpha(copy.border, a);
        copy.specular = mul_alpha(copy.specular, a);
        copy
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResolvedMaterial {
    LiquidGlass,
    Acrylic,
    SmokedCrystal,
    Solid,
}

pub(crate) fn resolve_banner_backdrop_params(cfg: &Config) -> (ResolvedMaterial, f32, f32, bool) {
    resolve_banner_backdrop_params_scaled(cfg, 1.0)
}

pub(crate) fn resolve_banner_backdrop_params_scaled(
    cfg: &Config,
    dpi_scale: f32,
) -> (ResolvedMaterial, f32, f32, bool) {
    let sc = dpi_scale.clamp(1.0, 2.5);
    let resolve_mat = |m: BackdropMaterial| match m {
        BackdropMaterial::LiquidGlass => ResolvedMaterial::LiquidGlass,
        BackdropMaterial::Acrylic | BackdropMaterial::Mica | BackdropMaterial::MicaAlt => {
            ResolvedMaterial::Acrylic
        }
        BackdropMaterial::Solid => ResolvedMaterial::Solid,
    };
    let (mat, sigma, sat) = match cfg.notif_banner_material {
        NotifBannerMaterial::FollowTaskbar => {
            let src_mat = cfg.material;
            let mat = resolve_mat(src_mat);
            let blur = cfg.glass_blur.clamp(0.0, 1.0);
            match mat {
                ResolvedMaterial::LiquidGlass => {
                    let s = compute_bar_glass_blur_sigma(BackdropMaterial::LiquidGlass, blur, sc)
                        .max(if blur > 0.01 { 2.0 * sc } else { 0.0 });
                    let sat = compute_glass_vibrancy_saturation(
                        BackdropMaterial::LiquidGlass,
                        cfg.dock_highlight_strength,
                        cfg.liquid_specular,
                    );
                    (mat, s, sat)
                }
                ResolvedMaterial::Acrylic => {
                    let eff_b = if matches!(src_mat, BackdropMaterial::Mica | BackdropMaterial::MicaAlt) {
                        blur.max(0.75)
                    } else {
                        blur
                    };
                    let s = compute_bar_glass_blur_sigma(BackdropMaterial::Acrylic, eff_b, sc)
                        .max(if eff_b > 0.01 { 4.0 * sc } else { 0.0 });
                    let sat = compute_glass_vibrancy_saturation(
                        BackdropMaterial::Acrylic,
                        cfg.dock_highlight_strength,
                        cfg.liquid_specular,
                    );
                    (mat, s, sat)
                }
                ResolvedMaterial::SmokedCrystal | ResolvedMaterial::Solid => (mat, 0.0, 1.0),
            }
        }
        NotifBannerMaterial::FollowFlyout => {
            let src_mat = cfg.effective_flyout_material();
            let mat = resolve_mat(src_mat);
            let blur = cfg.effective_flyout_glass_blur().clamp(0.0, 1.0);
            match mat {
                ResolvedMaterial::LiquidGlass => {
                    let s = compute_popup_glass_blur_sigma(BackdropMaterial::LiquidGlass, blur, sc);
                    let sat = compute_glass_vibrancy_saturation(
                        BackdropMaterial::LiquidGlass,
                        cfg.dock_highlight_strength,
                        cfg.liquid_specular,
                    );
                    (mat, s, sat)
                }
                ResolvedMaterial::Acrylic => {
                    let eff_b = if matches!(src_mat, BackdropMaterial::Mica | BackdropMaterial::MicaAlt) {
                        blur.max(0.75)
                    } else {
                        blur
                    };
                    let s = compute_popup_glass_blur_sigma(BackdropMaterial::Acrylic, eff_b, sc);
                    let sat = compute_glass_vibrancy_saturation(
                        BackdropMaterial::Acrylic,
                        cfg.dock_highlight_strength,
                        cfg.liquid_specular,
                    );
                    (mat, s, sat)
                }
                ResolvedMaterial::SmokedCrystal | ResolvedMaterial::Solid => (mat, 0.0, 1.0),
            }
        }
        NotifBannerMaterial::LiquidGlass => {
            let blur = cfg.effective_flyout_glass_blur().max(0.45);
            let s = compute_popup_glass_blur_sigma(BackdropMaterial::LiquidGlass, blur, sc);
            let sat = compute_glass_vibrancy_saturation(
                BackdropMaterial::LiquidGlass,
                cfg.dock_highlight_strength,
                cfg.liquid_specular,
            );
            (ResolvedMaterial::LiquidGlass, s, sat)
        }
        NotifBannerMaterial::Acrylic => {
            let blur = cfg.effective_flyout_glass_blur().max(0.75);
            let s = compute_popup_glass_blur_sigma(BackdropMaterial::Acrylic, blur, sc);
            let sat = compute_glass_vibrancy_saturation(
                BackdropMaterial::Acrylic,
                cfg.dock_highlight_strength,
                cfg.liquid_specular,
            );
            (ResolvedMaterial::Acrylic, s, sat)
        }
        NotifBannerMaterial::SmokedCrystal => (ResolvedMaterial::SmokedCrystal, 0.0, 1.0),
        NotifBannerMaterial::Solid => (ResolvedMaterial::Solid, 0.0, 1.0),
    };
    let use_winrt_blur =
        matches!(mat, ResolvedMaterial::LiquidGlass | ResolvedMaterial::Acrylic) && sigma > 0.05;
    (mat, sigma, sat, use_winrt_blur)
}

pub(crate) fn resolve_card_palette(
    cfg: &Config,
    mat: ResolvedMaterial,
    accent_override: Option<Rgba>,
) -> BannerPalette {
    let follow_taskbar = cfg.notif_banner_material == NotifBannerMaterial::FollowTaskbar;
    let base = if follow_taskbar {
        ThemePalette::from_config(cfg)
    } else {
        ThemePalette::for_flyout(cfg)
    };
    let src_tint = if follow_taskbar {
        base.bar_tint
    } else {
        base.flyout_tint
    };
    let dark = cfg.is_dark();
    let op = cfg.notif_banner_opacity.clamp(0.35, 1.0);

    let mut bg = match mat {
        ResolvedMaterial::SmokedCrystal => Rgba::new(14, 16, 21, (0.94 * op).clamp(0.70, 0.98)),
        ResolvedMaterial::Solid => src_tint.with_alpha(op.max(0.88)),
        ResolvedMaterial::LiquidGlass => match cfg.notif_banner_material {
            NotifBannerMaterial::FollowTaskbar => {
                src_tint.with_alpha(((src_tint.a + 0.14) * (0.45 + 0.62 * op)).clamp(0.24, 0.88))
            }
            NotifBannerMaterial::FollowFlyout => {
                src_tint.with_alpha((src_tint.a * (0.45 + 0.62 * op)).clamp(0.26, 0.90))
            }
            _ => {
                let a = (if dark { 0.48 } else { 0.56 } * op).clamp(0.24, 0.80);
                src_tint.with_alpha(a)
            }
        },
        ResolvedMaterial::Acrylic => match cfg.notif_banner_material {
            NotifBannerMaterial::FollowTaskbar => {
                src_tint.with_alpha(((src_tint.a + 0.14) * (0.45 + 0.62 * op)).clamp(0.24, 0.88))
            }
            NotifBannerMaterial::FollowFlyout => {
                src_tint.with_alpha((src_tint.a * (0.45 + 0.62 * op)).clamp(0.26, 0.90))
            }
            _ => {
                let a = (if dark { 0.70 } else { 0.76 } * op).clamp(0.42, 0.92);
                src_tint.with_alpha(a)
            }
        },
    };

    let mut text_primary = if mat == ResolvedMaterial::SmokedCrystal {
        Rgba::new(246, 248, 252, 1.0)
    } else {
        base.text_primary
    };
    let mut text_secondary = if mat == ResolvedMaterial::SmokedCrystal {
        Rgba::new(186, 194, 208, 0.92)
    } else {
        base.text_secondary
    };
    let mut accent = accent_override.unwrap_or(base.accent);

    if cfg.notif_banner_color_mode == NotifBannerColorMode::Custom {
        bg = Rgba::new(
            cfg.notif_banner_custom_bg_rgb[0],
            cfg.notif_banner_custom_bg_rgb[1],
            cfg.notif_banner_custom_bg_rgb[2],
            bg.a,
        );
        accent = Rgba::new(
            cfg.notif_banner_custom_accent_rgb[0],
            cfg.notif_banner_custom_accent_rgb[1],
            cfg.notif_banner_custom_accent_rgb[2],
            1.0,
        );
        text_primary = Rgba::new(
            cfg.notif_banner_custom_text_rgb[0],
            cfg.notif_banner_custom_text_rgb[1],
            cfg.notif_banner_custom_text_rgb[2],
            1.0,
        );
        text_secondary = text_primary.with_alpha(0.72);
    }

    let is_dark_surface = mat == ResolvedMaterial::SmokedCrystal
        || (cfg.notif_banner_color_mode == NotifBannerColorMode::Custom
            && (0.299 * bg.r + 0.587 * bg.g + 0.114 * bg.b) < 0.5)
        || (cfg.notif_banner_color_mode != NotifBannerColorMode::Custom && dark);

    let border = if let Some(acc) = accent_override {
        acc.with_alpha(if is_dark_surface { 0.34 } else { 0.28 })
    } else if is_dark_surface {
        Rgba::new(255, 255, 255, 0.16)
    } else {
        Rgba::new(15, 23, 42, 0.12)
    };

    let hi = if cfg.liquid_specular {
        cfg.dock_highlight_strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let specular = if is_dark_surface {
        Rgba::new(255, 255, 255, 0.05 + 0.14 * hi)
    } else {
        Rgba::new(255, 255, 255, 0.18 + 0.42 * hi)
    };
    let (card_btn, card_btn_hover, card_btn_border, close_btn_hover, close_icon_hover) =
        if is_dark_surface {
            (
                Rgba::new(255, 255, 255, 0.11),
                Rgba::new(255, 255, 255, 0.19),
                Rgba::new(255, 255, 255, 0.16),
                Rgba::new(248, 113, 113, 0.24),
                Rgba::new(254, 202, 202, 1.0),
            )
        } else {
            (
                Rgba::new(15, 23, 42, 0.065),
                Rgba::new(15, 23, 42, 0.12),
                Rgba::new(15, 23, 42, 0.11),
                Rgba::new(220, 38, 38, 0.15),
                Rgba::new(185, 28, 28, 1.0),
            )
        };

    BannerPalette {
        bg,
        border,
        specular,
        text_primary,
        text_secondary,
        accent,
        card_btn,
        card_btn_hover,
        card_btn_border,
        close_btn_hover,
        close_icon_hover,
        is_dark_surface,
    }
}

pub(crate) fn draw_banner_shell(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    squircle: bool,
    pal: &BannerPalette,
) {
    if squircle {
        fill_squircle(engine, dc, x, y, w, h, r, pal.bg);
        crate::render::fill_squircle_top_sheen_ctx(dc, x, y, w, h, r, pal.specular.a * 0.45);
        stroke_squircle(engine, dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, pal.border);
        if w > 12.0 && h > 12.0 {
            stroke_squircle(
                engine,
                dc,
                x + 1.5,
                y + 1.5,
                w - 3.0,
                h - 3.0,
                (r - 1.0).max(0.0),
                0.75,
                pal.specular,
            );
        }
    } else {
        fill_round_rect(dc, x, y, w, h, r, pal.bg);
        stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, pal.border);
    }
}

fn banner_motion_params(cfg: &Config) -> (f32, f32) {
    match cfg.notif_banner_motion {
        NotifBannerMotion::FollowTaskbar => cfg.dock_anim_preset.default_params(),
        NotifBannerMotion::Jelly => (0.28, 0.30),
        NotifBannerMotion::Smooth => (0.34, 0.08),
        NotifBannerMotion::Snappy => (0.18, 0.16),
        NotifBannerMotion::Reduced => (0.06, 0.0),
    }
}

fn entry_slide_x_offset(pos: NotifBannerPosition) -> f32 {
    match pos {
        NotifBannerPosition::TopLeft | NotifBannerPosition::BottomLeft => -28.0,
        NotifBannerPosition::TopCenter => 0.0,
        NotifBannerPosition::TopRight
        | NotifBannerPosition::BottomRight
        | NotifBannerPosition::FollowTaskbar => 28.0,
    }
}

pub fn effective_banner_position(
    preset: NotifBannerPreset,
    pos: NotifBannerPosition,
    bar_edge: BarEdge,
) -> NotifBannerPosition {
    if preset == NotifBannerPreset::DynamicIsland && pos == NotifBannerPosition::TopRight {
        return NotifBannerPosition::TopCenter;
    }
    if pos == NotifBannerPosition::FollowTaskbar {
        return match bar_edge {
            BarEdge::Top => NotifBannerPosition::TopRight,
            BarEdge::Bottom => NotifBannerPosition::BottomRight,
            BarEdge::Left => NotifBannerPosition::BottomLeft,
            BarEdge::Right => NotifBannerPosition::BottomRight,
        };
    }
    pos
}

fn compute_card_height(
    entry: &BannerEntry,
    cfg: &Config,
    _card_w: f32,
    island_mode: bool,
) -> f32 {
    if entry.compact_override || cfg.notif_banner_preset == NotifBannerPreset::CompactPill {
        return COMPACT_PILL_H;
    }
    if cfg.notif_banner_otp_detect && entry.item.otp_code.is_some() {
        return 82.0;
    }
    let has_actions = cfg.notif_banner_show_actions && !entry.item.actions.is_empty();
    let has_body = !entry.item.body.is_empty();
    if island_mode {
        if has_actions {
            118.0
        } else if has_body {
            92.0
        } else {
            76.0
        }
    } else if has_actions {
        120.0
    } else if has_body && entry.item.body.chars().count() > 38 {
        98.0
    } else {
        84.0
    }
}

fn dip_rect_to_px(x: f32, y: f32, w: f32, h: f32, scale: f32) -> RECT {
    RECT {
        left: (x * scale).floor() as i32,
        top: (y * scale).floor() as i32,
        right: ((x + w) * scale).ceil() as i32,
        bottom: ((y + h) * scale).ceil() as i32,
    }
}

fn resolve_target_monitor(cfg: &Config) -> MonitorDesc {
    let mons = crate::native::enumerate_monitors();
    match cfg.notif_banner_screen {
        NotifBannerScreen::Cursor => {
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            mons.iter()
                .find(|m| {
                    pt.x >= m.bounds.left
                        && pt.x < m.bounds.right
                        && pt.y >= m.bounds.top
                        && pt.y < m.bounds.bottom
                })
                .cloned()
                .or_else(|| mons.iter().find(|m| m.is_primary).cloned())
                .or_else(|| mons.into_iter().next())
                .unwrap_or_default()
        }
        NotifBannerScreen::Primary | NotifBannerScreen::FollowTaskbar => mons
            .iter()
            .find(|m| m.is_primary)
            .cloned()
            .or_else(|| mons.into_iter().next())
            .unwrap_or_default(),
    }
}

fn resolve_item_accent_hint(
    item: &NotificationItem,
    cache: &mut HashMap<String, Option<Rgba>>,
    index: &IndexStore,
) -> Option<Rgba> {
    let key = format!("{}|{}", item.raw_app_id, item.logo_image);
    if let Some(cached) = cache.get(&key) {
        return *cached;
    }
    let exe_path = index
        .apps
        .iter()
        .find_map(|a| {
            let p = a.path.to_string_lossy();
            if p.eq_ignore_ascii_case(&item.raw_app_id)
                || a.name.eq_ignore_ascii_case(&item.app_name)
            {
                Some(p.into_owned())
            } else {
                None
            }
        })
        .unwrap_or_default();
    let src = if !exe_path.is_empty() {
        exe_path.as_str()
    } else if !item.raw_app_id.is_empty() {
        item.raw_app_id.as_str()
    } else {
        ""
    };
    let extracted = if !src.is_empty() {
        crate::taskbar::extract_d2d_icon_pixels(src, 0)
            .and_then(|(w, h, px)| extract_dominant_accent_rgb(&px, w, h))
    } else {
        None
    };
    cache.insert(key, extracted);
    extracted
}

#[derive(Debug, Clone)]
pub enum BannerTargetPlan {
    Show {
        monitor: MonitorDesc,
        is_fullscreen: bool,
        #[allow(dead_code)]
        redirected: bool,
    },
    Suppress,
}

pub fn resolve_fullscreen_banner_target<F>(
    preferred: &MonitorDesc,
    all_monitors: &[MonitorDesc],
    bar_mon_handles: &[isize],
    cursor_mon_handle: Option<isize>,
    policy: NotifFullscreenBehavior,
    mut is_fullscreen: F,
) -> BannerTargetPlan
where
    F: FnMut(&MonitorDesc) -> bool,
{
    if !is_fullscreen(preferred) {
        return BannerTargetPlan::Show {
            monitor: preferred.clone(),
            is_fullscreen: false,
            redirected: false,
        };
    }
    match policy {
        NotifFullscreenBehavior::Suppress => BannerTargetPlan::Suppress,
        NotifFullscreenBehavior::CompactPill | NotifFullscreenBehavior::ShowNormal => {
            BannerTargetPlan::Show {
                monitor: preferred.clone(),
                is_fullscreen: true,
                redirected: false,
            }
        }
        NotifFullscreenBehavior::RedirectToOtherScreen => {
            let mut best: Option<(u8, usize, &MonitorDesc)> = None;
            for (idx, m) in all_monitors.iter().enumerate() {
                if m.handle == preferred.handle || is_fullscreen(m) {
                    continue;
                }
                let has_bar = bar_mon_handles.contains(&m.handle);
                let tier = if cursor_mon_handle == Some(m.handle) {
                    0
                } else if has_bar && m.is_primary {
                    1
                } else if has_bar {
                    2
                } else if m.is_primary {
                    3
                } else {
                    4
                };
                if best.is_none_or(|(b_tier, b_idx, _)| (tier, idx) < (b_tier, b_idx)) {
                    best = Some((tier, idx, m));
                }
            }
            if let Some((_, _, chosen)) = best {
                BannerTargetPlan::Show {
                    monitor: chosen.clone(),
                    is_fullscreen: false,
                    redirected: true,
                }
            } else {
                BannerTargetPlan::Suppress
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullscreenBannerAction {
    Normal,
    CompactPill,
    Suppress,
}

pub fn decide_fullscreen_action(
    policy: NotifFullscreenBehavior,
    is_fullscreen: bool,
) -> FullscreenBannerAction {
    if !is_fullscreen {
        return FullscreenBannerAction::Normal;
    }
    match policy {
        NotifFullscreenBehavior::Suppress | NotifFullscreenBehavior::RedirectToOtherScreen => {
            FullscreenBannerAction::Suppress
        }
        NotifFullscreenBehavior::CompactPill => FullscreenBannerAction::CompactPill,
        NotifFullscreenBehavior::ShowNormal => FullscreenBannerAction::Normal,
    }
}

pub fn effective_duration_ms(is_otp: bool, cfg: &Config) -> u32 {
    if is_otp {
        cfg.notif_banner_otp_duration_ms.clamp(3000, 20000)
    } else {
        cfg.notif_banner_duration_ms.clamp(2000, 15000)
    }
}

pub fn is_app_blocked(raw_app_id: &str, app_name: &str, blocked: &[String]) -> bool {
    blocked.iter().any(|b| {
        let bt = b.trim();
        !bt.is_empty()
            && (raw_app_id.eq_ignore_ascii_case(bt) || app_name.eq_ignore_ascii_case(bt))
    })
}

pub fn build_test_notification(otp: bool, lang: Lang) -> NotificationItem {
    if otp {
        NotificationItem {
            id: -1001,
            raw_app_id: "Batten.Preview.OTP".into(),
            app_name: if lang == Lang::ZhCn {
                "安全验证".into()
            } else {
                "Security Code".into()
            },
            title: if lang == Lang::ZhCn {
                "登录验证码".into()
            } else {
                "Verification Code".into()
            },
            body: if lang == Lang::ZhCn {
                "您的验证码为 482916，点击卡片可一键复制".into()
            } else {
                "Your verification code is 482916. Click to copy.".into()
            },
            otp_code: Some("482916".into()),
            ..Default::default()
        }
    } else {
        NotificationItem {
            id: -1002,
            raw_app_id: "Batten.Preview.Banner".into(),
            app_name: "Batten".into(),
            title: if lang == Lang::ZhCn {
                "自定义通知弹窗预览".into()
            } else {
                "Custom Notification Preview".into()
            },
            body: if lang == Lang::ZhCn {
                "支持真实时毛玻璃、G2 超椭圆与可定制主题预设".into()
            } else {
                "Live DWM glass, squircle geometry, and customizable presets.".into()
            },
            actions: vec![
                ToastAction {
                    content: if lang == Lang::ZhCn { "查看".into() } else { "View".into() },
                    arguments: String::new(),
                    activation_type: "foreground".into(),
                },
                ToastAction {
                    content: if lang == Lang::ZhCn { "标为已读".into() } else { "Mark read".into() },
                    arguments: String::new(),
                    activation_type: "foreground".into(),
                },
            ],
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_policy_and_app_block_filter_work_as_expected() {
        assert_eq!(
            decide_fullscreen_action(NotifFullscreenBehavior::Suppress, true),
            FullscreenBannerAction::Suppress
        );
        assert_eq!(
            decide_fullscreen_action(NotifFullscreenBehavior::CompactPill, true),
            FullscreenBannerAction::CompactPill
        );
        assert_eq!(
            decide_fullscreen_action(NotifFullscreenBehavior::ShowNormal, true),
            FullscreenBannerAction::Normal
        );
        assert_eq!(
            decide_fullscreen_action(NotifFullscreenBehavior::Suppress, false),
            FullscreenBannerAction::Normal
        );

        let blocked = vec!["WeChat.exe".to_string(), "demo.app".to_string()];
        assert!(is_app_blocked("DEMO.APP", "Demo", &blocked));
        assert!(is_app_blocked("id", "wechat.exe", &blocked));
        assert!(!is_app_blocked("Mail", "Mail", &blocked));
    }

    #[test]
    fn effective_duration_and_position_follow_preset_and_bar_edge() {
        let mut cfg = Config::default();
        cfg.notif_banner_duration_ms = 4200;
        cfg.notif_banner_otp_duration_ms = 9000;
        assert_eq!(effective_duration_ms(false, &cfg), 4200);
        assert_eq!(effective_duration_ms(true, &cfg), 9000);

        assert_eq!(
            effective_banner_position(
                NotifBannerPreset::DynamicIsland,
                NotifBannerPosition::TopRight,
                BarEdge::Bottom
            ),
            NotifBannerPosition::TopCenter
        );
        assert_eq!(
            effective_banner_position(
                NotifBannerPreset::FluentGlass,
                NotifBannerPosition::FollowTaskbar,
                BarEdge::Bottom
            ),
            NotifBannerPosition::BottomRight
        );
        assert_eq!(
            effective_banner_position(
                NotifBannerPreset::FluentGlass,
                NotifBannerPosition::FollowTaskbar,
                BarEdge::Top
            ),
            NotifBannerPosition::TopRight
        );
        assert_eq!(
            effective_banner_position(
                NotifBannerPreset::FluentGlass,
                NotifBannerPosition::FollowTaskbar,
                BarEdge::Left
            ),
            NotifBannerPosition::BottomLeft
        );
        assert_eq!(
            effective_banner_position(
                NotifBannerPreset::FluentGlass,
                NotifBannerPosition::FollowTaskbar,
                BarEdge::Right
            ),
            NotifBannerPosition::BottomRight
        );
    }

    #[test]
    fn banner_palette_preserves_translucent_buttons_and_readable_contrast() {
        let mut light_cfg = Config::default();
        light_cfg.theme_mode = crate::config::ThemeMode::Light;
        let light_pal = resolve_card_palette(&light_cfg, ResolvedMaterial::LiquidGlass, None);
        assert!(!light_pal.is_dark_surface);
        assert!(mul_alpha(light_pal.card_btn, 1.0).a < 0.20);
        assert!(light_pal.card_btn_border.a < 0.25);

        let mut dark_cfg = Config::default();
        dark_cfg.theme_mode = crate::config::ThemeMode::Dark;
        let dark_pal = resolve_card_palette(&dark_cfg, ResolvedMaterial::LiquidGlass, None);
        assert!(dark_pal.is_dark_surface);
        assert!(mul_alpha(dark_pal.card_btn, 0.8).a < 0.20);

        let smoked_pal = resolve_card_palette(&light_cfg, ResolvedMaterial::SmokedCrystal, None);
        assert!(smoked_pal.is_dark_surface);
        assert!(mul_alpha(smoked_pal.card_btn, 1.0).a < 0.20);

        let mut custom_cfg = Config::default();
        custom_cfg.notif_banner_color_mode = NotifBannerColorMode::Custom;
        custom_cfg.notif_banner_custom_bg_rgb = [245, 247, 252];
        custom_cfg.notif_banner_custom_accent_rgb = [14, 165, 233];
        let custom_pal = resolve_card_palette(&custom_cfg, ResolvedMaterial::Solid, None);
        assert!(!custom_pal.is_dark_surface);
        assert!(custom_pal.card_btn.a < 0.20);

        let dark_ink = contrast_ink_on(Rgba::new(240, 244, 248, 1.0), 1.0);
        assert!(dark_ink.r < 0.2 && dark_ink.b < 0.25);
        let light_ink = contrast_ink_on(Rgba::new(0, 120, 212, 1.0), 1.0);
        assert!(light_ink.r > 0.9 && light_ink.g > 0.9 && light_ink.b > 0.9);
    }

    #[test]
    fn follow_banner_material_responds_to_appearance_blur_tint_and_specular() {
        let mut cfg = Config::default();
        cfg.theme_mode = crate::config::ThemeMode::Light;
        cfg.material = BackdropMaterial::LiquidGlass;
        cfg.flyout_material_independent = false;
        cfg.notif_banner_material = NotifBannerMaterial::FollowFlyout;
        cfg.glass_blur = 0.20;
        let (_, sigma_low, _, blur_low) = resolve_banner_backdrop_params_scaled(&cfg, 1.5);
        cfg.glass_blur = 0.92;
        let (_, sigma_high, _, blur_high) = resolve_banner_backdrop_params_scaled(&cfg, 1.5);
        assert!(blur_low && blur_high && sigma_high > sigma_low * 2.0);

        cfg.notif_banner_material = NotifBannerMaterial::FollowTaskbar;
        cfg.glass_blur = 0.15;
        let (_, tb_low, _, _) = resolve_banner_backdrop_params_scaled(&cfg, 1.0);
        cfg.glass_blur = 0.85;
        let (_, tb_high, _, _) = resolve_banner_backdrop_params_scaled(&cfg, 1.0);
        assert!(tb_high > tb_low * 2.0);

        cfg.glass_tint = crate::config::GlassTintPreset::CoolBlue;
        cfg.dock_highlight_strength = 0.95;
        cfg.liquid_specular = true;
        let pal_hi = resolve_card_palette(&cfg, ResolvedMaterial::LiquidGlass, None);
        cfg.dock_highlight_strength = 0.0;
        cfg.liquid_specular = false;
        let pal_no = resolve_card_palette(&cfg, ResolvedMaterial::LiquidGlass, None);
        assert!(pal_hi.bg.b > pal_hi.bg.r);
        assert!(pal_hi.specular.a > pal_no.specular.a + 0.30);
    }

    fn make_test_monitor(handle: isize, left: i32, is_primary: bool) -> MonitorDesc {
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
            device_name: format!("\\\\.\\DISPLAY{handle}"),
            refresh_hz: 60,
        }
    }

    #[test]
    fn fullscreen_redirect_picks_best_non_fullscreen_monitor_and_suppresses_when_none() {
        assert_eq!(
            decide_fullscreen_action(NotifFullscreenBehavior::RedirectToOtherScreen, true),
            FullscreenBannerAction::Suppress
        );

        let mon_primary = make_test_monitor(101, 0, true);
        let mon_sec_bar = make_test_monitor(102, 1920, false);
        let mon_third_no_bar = make_test_monitor(103, 3840, false);
        let all = [mon_primary.clone(), mon_sec_bar.clone(), mon_third_no_bar.clone()];

        let expect_show = |plan: BannerTargetPlan| match plan {
            BannerTargetPlan::Show {
                monitor,
                is_fullscreen,
                redirected,
            } => (monitor.handle, is_fullscreen, redirected),
            BannerTargetPlan::Suppress => panic!("expected Show, got Suppress"),
        };

        // Preferred non-fullscreen stays on preferred.
        assert_eq!(
            expect_show(resolve_fullscreen_banner_target(
                &mon_primary,
                &all,
                &[101, 102],
                Some(102),
                NotifFullscreenBehavior::RedirectToOtherScreen,
                |_| false,
            )),
            (101, false, false)
        );

        // Primary fullscreen -> prefers bar-hosted non-fullscreen over bar-less non-fullscreen.
        assert_eq!(
            expect_show(resolve_fullscreen_banner_target(
                &mon_primary,
                &all,
                &[101, 102],
                Some(101),
                NotifFullscreenBehavior::RedirectToOtherScreen,
                |m| m.handle == 101,
            )),
            (102, false, true)
        );

        // Cursor on non-fullscreen monitor wins over other non-fullscreen monitors.
        assert_eq!(
            expect_show(resolve_fullscreen_banner_target(
                &mon_primary,
                &all,
                &[101, 102],
                Some(103),
                NotifFullscreenBehavior::RedirectToOtherScreen,
                |m| m.handle == 101,
            )),
            (103, false, true)
        );

        // All monitors fullscreen -> Suppress.
        assert!(matches!(
            resolve_fullscreen_banner_target(
                &mon_primary,
                &all,
                &[101, 102],
                Some(102),
                NotifFullscreenBehavior::RedirectToOtherScreen,
                |_| true,
            ),
            BannerTargetPlan::Suppress
        ));

        // Single monitor fullscreen -> Suppress.
        assert!(matches!(
            resolve_fullscreen_banner_target(
                &mon_primary,
                std::slice::from_ref(&mon_primary),
                &[101],
                Some(101),
                NotifFullscreenBehavior::RedirectToOtherScreen,
                |_| true,
            ),
            BannerTargetPlan::Suppress
        ));

        // TOML serialization check.
        let mut cfg = Config::default();
        cfg.notif_banner_fullscreen = NotifFullscreenBehavior::RedirectToOtherScreen;
        let toml_text = toml::to_string(&cfg).unwrap();
        assert!(toml_text.contains("notif_banner_fullscreen = \"redirect_to_other_screen\""));
        let decoded: Config = toml::from_str(&toml_text).unwrap();
        assert_eq!(
            decoded.notif_banner_fullscreen,
            NotifFullscreenBehavior::RedirectToOtherScreen
        );
    }
}
