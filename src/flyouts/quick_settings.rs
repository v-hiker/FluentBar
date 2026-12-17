use std::{sync::Arc, time::Instant};
mod accessibility;
mod wifi;
use wifi::{WifiExpandedTarget, WifiInputField};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteTextFormat, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VK_BACK, VK_ESCAPE, VK_RETURN, VK_TAB,
};

use crate::config::{Config, QuickTileKind};
use crate::flyouts::{PopupCursor, PopupEvent, PopupHost};
use crate::i18n::{strings, Lang};
use crate::native::{
    query_display_topology, read_text_from_clipboard, set_display_topology, shell_open,
    try_shell_open, DisplayTopology, MonitorDesc,
};
use crate::render::motion::{ease_out_cubic, Spring};
use crate::render::{
    audio_device_glyph, bgra_to_d2d_bitmap, bluetooth_device_glyph, draw_bitmap,
    draw_bitmap_rounded, draw_drag_grip, draw_text_clipped, draw_text_layout, ControlVisualState,
    DrawCtx, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::services::{
    wifi::validate_wifi_passphrase, MediaArtwork, MediaInfo, PowerMode, ServiceCmd, ServiceHub,
    SystemState, WifiConnectError, WifiHiddenSecurity,
};
use crate::taskbar::IconCache;

mod draw;
mod events;
mod render_audio;
mod render_main;
mod render_subpages;
mod types;
#[cfg(test)]
mod tests;

use draw::*;
pub use types::*;

pub struct QuickSettingsFlyout {
    return_focus: Option<String>,
    pub host: PopupHost,
    pub page: QsPage,
    edit_mode: bool,
    add_picker_open: bool,
    scroll_y: f32,
    content_h: f32,
    view_h: f32,
    main_scroll_y: f32,
    main_content_h: f32,
    main_view_h: f32,
    icons: IconCache,
    media_artwork_bitmap: Option<(Arc<MediaArtwork>, Option<ID2D1Bitmap>)>,
    surface_gen: u64,
    ui: QsInteraction,
    active_slider: Option<(QsAction, f32)>,
    last_slider_send: Instant,
    last_sent_val: f32,
    drag_settle_until: Option<Instant>,
    page_anim_start: Option<Instant>,
    page_slide_dir: f32,
    anim_epoch: Instant,
    bt_toggle_spring: Spring,
    wifi_toggle_spring: Spring,
    saved_audio_expanded: bool,
    saved_audio_spring: Spring,
    last_toggle_tick: Instant,
    proj_topology: Option<DisplayTopology>,
    last_anchor: POINT,
    last_mon: Option<MonitorDesc>,
    tile_drag: Option<QsTileDragState>,
    tile_grid_meta: Option<(f32, f32, f32, f32, f32, f32, usize)>,
    wifi_expanded: Option<WifiExpandedTarget>,
    wifi_input_focus: WifiInputField,
    wifi_user_text: String,
    wifi_pw_text: String,
    wifi_hidden_ssid: String,
    wifi_hidden_sec: WifiHiddenSecurity,
    wifi_pw_reveal: bool,
    wifi_pw_auto_connect: bool,
    wifi_pw_local_err: Option<String>,
    wifi_caret_on: bool,
    wifi_tab: WifiSubTab,
    audio_tab: AudioSubTab,
}

#[derive(Clone, Copy)]
struct QsRenderEnv<'a> {
    dc: DrawCtx<'a>,
    engine: &'a RenderEngine,
    cfg: &'a Config,
    sys: &'a SystemState,
    pal: &'a ThemePalette,
    s: &'a crate::i18n::Strings,
    lang: Lang,
    dark: bool,
    wf: f32,
    hf: f32,
    anim_phase: f32,
    slide_dx: f32,
}

struct QsPageMut<'a> {
    ui: &'a mut QsInteraction,
    icons: &'a mut IconCache,
    media_artwork_bitmap: &'a mut Option<(Arc<MediaArtwork>, Option<ID2D1Bitmap>)>,
    active_slider: &'a Option<(QsAction, f32)>,
    drag_settle_until: Option<Instant>,
    edit_mode: bool,
    add_picker_open: bool,
    scroll_y: &'a mut f32,
    content_h: &'a mut f32,
    view_h: &'a mut f32,
    main_scroll_y: &'a mut f32,
    main_content_h: &'a mut f32,
    main_view_h: &'a mut f32,
    tile_drag: &'a Option<QsTileDragState>,
    tile_grid_meta: &'a mut Option<(f32, f32, f32, f32, f32, f32, usize)>,
    bt_toggle_spring: &'a mut Spring,
    saved_audio_expanded: bool,
    saved_audio_spring: &'a mut Spring,
    proj_topology: &'a mut Option<DisplayTopology>,
    audio_tab: AudioSubTab,
}

impl QuickSettingsFlyout {
    fn close_wifi_pw_prompt(&mut self) {
        self.wifi_expanded = None;
        self.wifi_input_focus = WifiInputField::Password;
        self.wifi_user_text.clear();
        self.wifi_pw_text.clear();
        self.wifi_pw_reveal = false;
        self.wifi_pw_local_err = None;
        self.wifi_caret_on = false;
        self.host.stop_caret_blink();
    }
    #[cfg(test)]
    pub(crate) fn set_readme_viewport(&mut self, anchor: POINT, monitor: MonitorDesc) {
        self.last_anchor = anchor;
        self.last_mon = Some(monitor);
    }

    pub fn new(
        engine: &RenderEngine,
        tag: usize,
        cb: unsafe fn(usize, PopupEvent),
    ) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "BattenQuickSettings", 360, 480, tag, cb)?;
        let now = Instant::now();
        Ok(Self {
            host,
            return_focus: None,
            page: QsPage::Main,
            edit_mode: false,
            add_picker_open: false,
            scroll_y: 0.0,
            content_h: 0.0,
            view_h: 360.0,
            main_scroll_y: 0.0,
            main_content_h: 0.0,
            main_view_h: 360.0,
            icons: IconCache::new(),
            media_artwork_bitmap: None,
            surface_gen: 0,
            ui: QsInteraction::default(),
            active_slider: None,
            last_slider_send: now,
            last_sent_val: -1.0,
            drag_settle_until: None,
            page_anim_start: None,
            page_slide_dir: 1.0,
            anim_epoch: now,
            bt_toggle_spring: Spring::new(0.0, 0.24, 0.0),
            wifi_toggle_spring: Spring::new(0.0, 0.24, 0.0),
            saved_audio_expanded: false,
            saved_audio_spring: Spring::new(0.0, 0.22, 0.0),
            last_toggle_tick: now,
            proj_topology: None,
            last_anchor: POINT { x: 0, y: 0 },
            last_mon: None,
            tile_drag: None,
            tile_grid_meta: None,
            wifi_expanded: None,
            wifi_input_focus: WifiInputField::Password,
            wifi_user_text: String::new(),
            wifi_pw_text: String::new(),
            wifi_hidden_ssid: String::new(),
            wifi_hidden_sec: WifiHiddenSecurity::Wpa2Psk,
            wifi_pw_reveal: false,
            wifi_pw_auto_connect: true,
            wifi_pw_local_err: None,
            wifi_caret_on: false,
            wifi_tab: WifiSubTab::Available,
            audio_tab: AudioSubTab::Output,
        })
    }

    #[allow(dead_code)]
    pub fn is_animating(&self) -> bool {
        self.host.is_animating()
    }

    #[allow(dead_code)]
    pub fn tick_vsync(&mut self) -> bool {
        let host_moving = self.host.tick_vsync();
        if !host_moving
            && self.host.visible
            && self.has_pending_internal_anim()
            && !self.host.is_vsync_driven()
        {
            self.host.ensure_anim_timer();
        }
        host_moving
    }

    pub fn is_animating_with(&self, cfg: &Config, sys: &SystemState) -> bool {
        self.host.is_animating() || self.needs_continuous_anim(cfg, sys)
    }

    pub fn tick_vsync_with(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
    ) -> bool {
        if !self.host.visible {
            return false;
        }
        self.host.cancel_anim_timer();
        let host_moving = self.host.tick_vsync();
        let internal_moving = self.step_internal_anim(engine, cfg, sys);
        host_moving || internal_moving
    }

    pub fn show(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        anchor: POINT,
        mon: &MonitorDesc,
    ) {
        self.show_page(QsPage::Main, engine, cfg, sys, anchor, mon);
    }

    pub fn show_preview(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        anchor: POINT,
        mon: &MonitorDesc,
    ) {
        if self.host.visible {
            self.last_anchor = anchor;
            self.last_mon = Some(mon.clone());
            self.render(engine, cfg, sys);
            self.present_after_render(engine, cfg, sys, false, false);
        } else {
            self.show_page_inner(QsPage::Main, engine, cfg, sys, anchor, mon, false);
        }
    }

    pub fn show_page(
        &mut self,
        page: QsPage,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        anchor: POINT,
        mon: &MonitorDesc,
    ) {
        self.show_page_inner(page, engine, cfg, sys, anchor, mon, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn show_page_inner(
        &mut self,
        page: QsPage,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        anchor: POINT,
        mon: &MonitorDesc,
        activate: bool,
    ) {
        self.host.begin_show_round();
        self.page = page;
        self.edit_mode = false;
        self.add_picker_open = false;
        self.saved_audio_expanded = false;
        self.saved_audio_spring.snap(0.0);
        self.close_wifi_pw_prompt();
        self.tile_drag = None;
        self.tile_grid_meta = None;
        self.scroll_y = 0.0;
        self.content_h = 0.0;
        self.main_scroll_y = 0.0;
        self.main_content_h = 0.0;
        self.page_anim_start = None;
        self.ui.clear_pointer();
        self.last_toggle_tick = Instant::now();
        self.bt_toggle_spring
            .snap(if sys.bt_enabled { 1.0 } else { 0.0 });
        self.wifi_toggle_spring
            .snap(if sys.wifi_enabled { 1.0 } else { 0.0 });
        if page == QsPage::Projection {
            self.proj_topology = query_display_topology();
        }
        self.last_anchor = anchor;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg, sys);
        self.present_after_render(engine, cfg, sys, activate, cfg.animations_enabled);
        if self.needs_continuous_anim(cfg, sys) && !self.host.is_vsync_driven() {
            self.host.ensure_anim_timer();
        }
    }

    fn present_after_render(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        activate: bool,
        animate_open: bool,
    ) {
        if !self.host.try_present_and_show(activate, animate_open) {
            self.render(engine, cfg, sys);
            if !self.host.try_present_and_show(activate, animate_open) {
                self.host.schedule_recover_retry();
            }
        }
        self.sync_media_progress_timer(&sys.media);
    }

    fn sync_media_progress_timer(&mut self, media: &MediaInfo) {
        let running = self.host.visible
            && self.page == QsPage::Main
            && !self.edit_mode
            && media.active
            && media.playing
            && media.timeline.as_ref().is_some_and(|timeline| timeline.is_advancing(Instant::now()));
        self.host.set_refresh_timer(running);
    }

    fn end_and_present_with_recover(&mut self, engine: &RenderEngine, cfg: &Config, sys: &SystemState) {
        if !self.host.try_end_and_present() {
            self.render(engine, cfg, sys);
            if !self.host.try_end_and_present() {
                self.host.schedule_recover_retry();
            }
        }
    }

    pub fn redraw_if_visible(&mut self, engine: &RenderEngine, cfg: &Config, sys: &SystemState) {
        if self.host.visible && self.ui.dragging_slider_id.is_none() {
            if let Some((QsAction::SetMasterVol, val)) = &self.active_slider {
                if (sys.master_volume - *val).abs() > 0.015
                    && self.drag_settle_until.is_none_or(|until| Instant::now() >= until) {
                    self.active_slider = None;
                    self.drag_settle_until = None;
                }
            }
            self.bt_toggle_spring
                .set_target(if sys.bt_enabled { 1.0 } else { 0.0 });
            self.wifi_toggle_spring
                .set_target(if sys.wifi_enabled { 1.0 } else { 0.0 });
            let saved_target = if self.saved_audio_expanded { 1.0 } else { 0.0 };
            self.saved_audio_spring.set_target(saved_target);
            if !cfg.animations_enabled {
                self.bt_toggle_spring
                    .snap(if sys.bt_enabled { 1.0 } else { 0.0 });
                self.wifi_toggle_spring
                    .snap(if sys.wifi_enabled { 1.0 } else { 0.0 });
                self.saved_audio_spring.snap(saved_target);
            }
            self.render(engine, cfg, sys);
            if self.ui.recompute_hover() {
                self.render(engine, cfg, sys);
            }
            self.present_after_render(engine, cfg, sys, false, false);
            if self.needs_continuous_anim(cfg, sys) && !self.host.is_vsync_driven() {
                self.host.ensure_anim_timer();
            }
        }
    }

    fn has_pending_internal_anim(&self) -> bool {
        self.page_anim_start.is_some()
            || (self.bt_toggle_spring.value - self.bt_toggle_spring.target).abs() > 0.005
            || self.bt_toggle_spring.velocity.abs() > 0.005
            || (self.wifi_toggle_spring.value - self.wifi_toggle_spring.target).abs() > 0.005
            || self.wifi_toggle_spring.velocity.abs() > 0.005
            || (self.saved_audio_spring.value - self.saved_audio_spring.target).abs() > 0.005
            || self.saved_audio_spring.velocity.abs() > 0.005
    }

    fn needs_continuous_anim(&self, cfg: &Config, sys: &SystemState) -> bool {
        if !self.host.visible || !cfg.animations_enabled {
            return false;
        }
        if self.has_pending_internal_anim() {
            return true;
        }
        let bt_busy = sys.bt_scanning || sys.bt_toggling || sys.bt_devices.iter().any(|d| d.busy);
        let wifi_busy = sys.wifi_scanning
            || sys.wifi_toggling
            || sys.wifi_busy_ssid.is_some()
            || sys.wifi_disconnecting;
        match self.page {
            QsPage::Main => sys.bt_toggling || sys.wifi_toggling,
            QsPage::Bluetooth => bt_busy,
            QsPage::Wifi => wifi_busy,
            QsPage::Audio => sys.bt_devices.iter().any(|d| d.is_audio && d.busy),
            QsPage::Projection | QsPage::Accessibility => false,
            QsPage::Peripherals => sys.peripherals_scanning,
        }
    }

    fn step_internal_anim(&mut self, engine: &RenderEngine, cfg: &Config, sys: &SystemState) -> bool {
        if !self.host.visible {
            return false;
        }
        let now = Instant::now();
        let dt = (now - self.last_toggle_tick).as_secs_f32().clamp(0.001, 0.033);
        self.last_toggle_tick = now;

        let had_internal = self.has_pending_internal_anim();
        let bt_moving = self.bt_toggle_spring.step(dt);
        let wifi_moving = self.wifi_toggle_spring.step(dt);
        let saved_moving = self.saved_audio_spring.step(dt);
        let need_redraw = had_internal
            || bt_moving
            || wifi_moving
            || saved_moving
            || self.needs_continuous_anim(cfg, sys);
        if need_redraw {
            self.render(engine, cfg, sys);
            if self.host.placement_is_current() {
                self.end_and_present_with_recover(engine, cfg, sys);
            } else {
                self.present_after_render(engine, cfg, sys, false, false);
            }
        }
        bt_moving || wifi_moving || saved_moving || self.needs_continuous_anim(cfg, sys)
    }

    fn tile_meta<'a>(
        kind: QuickTileKind,
        s: &'a crate::i18n::Strings,
        cfg: &Config,
        sys: &'a SystemState,
    ) -> (&'static str, std::borrow::Cow<'a, str>, bool, Option<QsPage>, QsAction) {
        use std::borrow::Cow;
        match kind {
            QuickTileKind::Wifi => {
                let active = sys.wifi_available && sys.wifi_enabled;
                let lbl = if active && !sys.wifi_ssid.trim().is_empty() {
                    Cow::Borrowed(sys.wifi_ssid.trim())
                } else {
                    Cow::Borrowed(s.wifi)
                };
                (
                    "\u{E701}",
                    lbl,
                    active,
                    Some(QsPage::Wifi),
                    QsAction::ToggleWifiRadio,
                )
            }
            QuickTileKind::Bluetooth => {
                let active = sys.bt_available && sys.bt_enabled;
                let connected_dev = if active {
                    sys.bt_devices
                        .iter()
                        .find(|d| d.audio_connected && !d.name.trim().is_empty())
                        .or_else(|| {
                            sys.bt_devices
                                .iter()
                                .find(|d| d.connected && !d.name.trim().is_empty())
                        })
                } else {
                    None
                };
                let lbl = if let Some(dev) = connected_dev {
                    Cow::Borrowed(dev.name.trim())
                } else {
                    Cow::Borrowed(s.bluetooth)
                };
                (
                    "\u{E702}",
                    lbl,
                    active,
                    Some(QsPage::Bluetooth),
                    QsAction::ToggleBtRadio,
                )
            }
            QuickTileKind::Airplane => (
                "\u{E709}",
                Cow::Borrowed(s.airplane_mode),
                false,
                None,
                QsAction::OpenWinUri("ms-settings:network-airplanemode"),
            ),
            QuickTileKind::PowerMode => {
                let lbl = match sys.power_mode {
                    PowerMode::Saver => s.power_saver,
                    PowerMode::Balanced => s.power_mode,
                    PowerMode::Performance => s.power_performance,
                };
                let glyph = if sys.power_mode == PowerMode::Saver {
                    "\u{EBC0}"
                } else {
                    "\u{E945}"
                };
                (
                    glyph,
                    Cow::Borrowed(lbl),
                    sys.power_mode == PowerMode::Saver
                        || sys.power_mode == PowerMode::Performance,
                    None,
                    QsAction::CyclePowerMode,
                )
            }
            QuickTileKind::NightLight => (
                "\u{E708}",
                Cow::Borrowed(s.night_light),
                false,
                None,
                QsAction::OpenNightLight,
            ),
            QuickTileKind::Projection => (
                "\u{E7F4}",
                Cow::Borrowed(s.projection),
                false,
                None,
                QsAction::OpenPage(QsPage::Projection),
            ),
            QuickTileKind::Accessibility => (
                "\u{E776}",
                Cow::Borrowed(s.accessibility),
                false,
                None,
                QsAction::OpenPage(QsPage::Accessibility),
            ),
            QuickTileKind::NearbyShare => (
                "\u{E72D}",
                Cow::Borrowed(s.nearby_share),
                false,
                None,
                QsAction::OpenWinUri("ms-settings:crossdevice"),
            ),
            QuickTileKind::MobileHotspot => (
                "\u{E704}",
                Cow::Borrowed(s.mobile_hotspot),
                false,
                None,
                QsAction::OpenWinUri("ms-settings:network-mobilehotspot"),
            ),
            QuickTileKind::Dnd => (
                "\u{EA8F}",
                Cow::Borrowed(s.dnd),
                cfg.dnd_enabled,
                None,
                QsAction::ToggleDnd,
            ),
            QuickTileKind::Screenshot => (
                "\u{F407}",
                Cow::Borrowed(s.screenshot),
                false,
                None,
                QsAction::RunScreenshot,
            ),
            QuickTileKind::Sleep => (
                "\u{E72E}",
                Cow::Borrowed(s.sleep_lock),
                false,
                None,
                QsAction::LockScreen,
            ),
        }
    }

    fn resolve_slider_frac(
        active_slider: &Option<(QsAction, f32)>,
        dragging_slider_id: &Option<QsControlId>,
        drag_settle_until: Option<Instant>,
        act: &QsAction,
        fallback: f32,
    ) -> f32 {
        if let Some((ref cur_act, val)) = active_slider {
            if cur_act == act {
                let live = dragging_slider_id.is_some()
                    || drag_settle_until
                        .map(|t| Instant::now() < t)
                        .unwrap_or(false);
                if live {
                    return val.clamp(0.0, 1.0);
                }
            }
        }
        fallback.clamp(0.0, 1.0)
    }

    fn exit_edit_mode(&mut self) {
        self.edit_mode = false;
        self.add_picker_open = false;
        self.main_scroll_y = 0.0;
        self.tile_drag = None;
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config, sys: &SystemState) {
        let pref_w = 360i32;
        let media_visible = self.page == QsPage::Main && !self.edit_mode && sys.media.active;
        let media_height = MEDIA_CARD_HEIGHT
            + if sys.media.timeline.is_some() { MEDIA_TIMELINE_HEIGHT } else { 0 };
        let media_advance = if media_visible { media_height + MEDIA_CARD_GAP } else { 0 };
        self.sync_media_progress_timer(&sys.media);
        let visible_displays: Vec<_> = sys
            .displays
            .iter()
            .filter(|d| d.supported || cfg.show_unsupported_brightness)
            .take(3)
            .collect();
        let unpinned: Vec<QuickTileKind> = QuickTileKind::ALL_NATIVE
            .iter()
            .copied()
            .filter(|k| !cfg.quick_tiles.contains(k))
            .collect();

        let pref_h = match self.page {
            QsPage::Main => {
                let tile_rows = ((cfg.quick_tiles.len() + 2) / 3).max(1) as i32;
                let tiles_h = 16 + tile_rows * TILE_ROW_HEIGHT;
                let edit_extra = if self.edit_mode {
                    let add_rows = if self.add_picker_open {
                        ((unpinned.len() + 2) / 3).max(1) as i32 * 40 + 14
                    } else {
                        0
                    };
                    42 + add_rows
                } else {
                    0
                };
                let disp_h = if self.edit_mode {
                    0
                } else if visible_displays.is_empty() {
                    44
                } else {
                    visible_displays
                        .iter()
                        .map(|d| if d.supported { 56 } else { 32 })
                        .sum::<i32>()
                };
                let vol_h = if self.edit_mode { 0 } else { 50 };
                let footer_h = 44;
                media_advance + tiles_h + edit_extra + disp_h + vol_h + footer_h + 10
            }
            _ => 456,
        };
        let (w, h) = if let Some(mon) = &self.last_mon {
            let (cw, ch) = PopupHost::compute_clamped_viewport(pref_w, pref_h, mon);
            self.host
                .set_size_and_place(cw, ch, self.last_anchor, mon, false, cfg);
            (cw, ch)
        } else {
            (pref_w, pref_h)
        };

        let pal = self.host.flyout_palette(cfg);
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        let dark = self.host.effective_dark(cfg);

        // Clear hits after reading persistent `self.ui.hovered_id` / `pressed_id` / `dragging_slider_id`.
        self.ui.hits.clear();
        self.tile_grid_meta = None;

        let anim_phase = self.anim_epoch.elapsed().as_secs_f32();
        let slide_dx = if let Some(st) = self.page_anim_start {
            let p = (st.elapsed().as_secs_f32() / 0.22).clamp(0.0, 1.0);
            if p >= 1.0 {
                self.page_anim_start = None;
                0.0
            } else {
                (1.0 - ease_out_cubic(p)) * 32.0 * self.page_slide_dir
            }
        } else {
            0.0
        };

        if self.host.surface.device_generation != self.surface_gen {
            self.surface_gen = self.host.surface.device_generation;
            self.icons.clear();
            self.media_artwork_bitmap = None;
        }
        if media_visible {
            if let Some(art) = &sys.media.artwork {
                if !self.media_artwork_bitmap.as_ref().is_some_and(|(current, _)| Arc::ptr_eq(current, art)) {
                    let bitmap = bgra_to_d2d_bitmap(
                        self.host.surface.ctx().dc, art.width, art.height, &art.pixels, None,
                    );
                    self.media_artwork_bitmap = Some((Arc::clone(art), bitmap));
                }
            } else {
                self.media_artwork_bitmap = None;
            }
        }
        if self.page == QsPage::Wifi {
            if let Some(WifiExpandedTarget::Network(pw_ssid) | WifiExpandedTarget::Saved(pw_ssid)) =
                self.wifi_expanded.clone()
            {
                if !sys.wifi_ssid.is_empty() && sys.wifi_ssid == pw_ssid {
                    self.close_wifi_pw_prompt();
                }
            } else if matches!(self.wifi_expanded, Some(WifiExpandedTarget::Hidden)) {
                let target = self.wifi_hidden_ssid.trim();
                if !target.is_empty() && !sys.wifi_ssid.is_empty() && sys.wifi_ssid == target {
                    self.close_wifi_pw_prompt();
                }
            } else if let Some((err_ssid, WifiConnectError::PasswordRequired)) = &sys.wifi_error {
                self.open_wifi_expand(WifiExpandedTarget::Network(err_ssid.clone()), sys, false);
            }
        }
        self.host.begin_draw();
        let dc = self.host.surface.ctx();
        let wf = w as f32;
        let hf = h as f32;

        dc.draw_flyout_surface_with_noise(
            wf,
            hf,
            pal.flyout_tint,
            &pal,
            cfg.effective_flyout_material(),
            self.host.surface.acrylic_noise_brush.as_ref(),
        );

        let y = 16.0f32;

        let env = QsRenderEnv {
            dc,
            engine,
            cfg,
            sys,
            pal: &pal,
            s,
            lang,
            dark,
            wf,
            hf,
            anim_phase,
            slide_dx,
        };
        let mut st = QsPageMut {
            ui: &mut self.ui,
            icons: &mut self.icons,
            media_artwork_bitmap: &mut self.media_artwork_bitmap,
            active_slider: &self.active_slider,
            drag_settle_until: self.drag_settle_until,
            edit_mode: self.edit_mode,
            add_picker_open: self.add_picker_open,
            scroll_y: &mut self.scroll_y,
            content_h: &mut self.content_h,
            view_h: &mut self.view_h,
            main_scroll_y: &mut self.main_scroll_y,
            main_content_h: &mut self.main_content_h,
            main_view_h: &mut self.main_view_h,
            tile_drag: &self.tile_drag,
            tile_grid_meta: &mut self.tile_grid_meta,
            bt_toggle_spring: &mut self.bt_toggle_spring,
            saved_audio_expanded: self.saved_audio_expanded,
            saved_audio_spring: &mut self.saved_audio_spring,
            proj_topology: &mut self.proj_topology,
            audio_tab: self.audio_tab,
        };
        match self.page {
            QsPage::Main => {
                Self::render_main_page(
                    &env,
                    &mut st,
                    y,
                    media_visible,
                    media_height,
                    media_advance,
                    &visible_displays,
                    &unpinned,
                );
            }
            QsPage::Bluetooth => Self::render_bluetooth_page(&env, &mut st, y),
            QsPage::Audio => Self::render_audio_page(&env, &mut st, y),
            QsPage::Wifi => {
                let wifi_state = wifi::WifiPageState {
                    expanded: &self.wifi_expanded,
                    input_focus: self.wifi_input_focus,
                    user_text: &self.wifi_user_text,
                    pw_text: &self.wifi_pw_text,
                    hidden_ssid: &self.wifi_hidden_ssid,
                    hidden_sec: self.wifi_hidden_sec,
                    pw_reveal: self.wifi_pw_reveal,
                    pw_auto_connect: self.wifi_pw_auto_connect,
                    pw_local_err: &self.wifi_pw_local_err,
                    caret_on: self.wifi_caret_on,
                    wifi_toggle_val: self.wifi_toggle_spring.value,
                    active_tab: self.wifi_tab,
                };
                Self::render_wifi_page(
                    dc,
                    engine,
                    cfg,
                    sys,
                    &pal,
                    lang,
                    s,
                    wf,
                    hf,
                    y,
                    slide_dx,
                    anim_phase,
                    &wifi_state,
                    &mut self.ui,
                    &mut self.scroll_y,
                    &mut self.content_h,
                    &mut self.view_h,
                );
            }
            QsPage::Projection => Self::render_projection_page(&env, &mut st, y),
            QsPage::Accessibility => Self::render_accessibility_page(&env, &mut st, y),
            QsPage::Peripherals => Self::render_peripherals_page(&env, &mut st, y),
        }
        self.publish_controls(cfg, sys);
        if let Some(r) = crate::accessibility::focus_rect(self.host.hwnd) {
            let base_r: f32 = match crate::accessibility::focused_key(self.host.hwnd).as_deref() {
                Some("AddTileBtn" | "BtRadioToggle" | "WifiRadioToggle") => 16.0,
                Some("MediaPlayPause") => 9.0,
                Some("MediaPrev" | "MediaNext" | "WifiConnectedCard") => 8.0,
                Some(k)
                    if k.starts_with("BtDeviceRow(")
                        || k.starts_with("WifiNetworkRow(")
                        || k.starts_with("WifiSavedRow(")
                        || k.starts_with("AudioOutput(")
                        || k.starts_with("ProjOption(")
                        || k.starts_with("A11yItem(") =>
                {
                    8.0
                }
                _ => 6.0,
            };
            let focus_outer_r = base_r.min(r.w.min(r.h) * 0.5);
            dc.draw_fluent_focus_ring(r, focus_outer_r, &pal);
        }
    }

    pub fn hide(&mut self) {
        if self.ui.dragging_slider_id.is_some() || self.tile_drag.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.ui.clear_pointer();
        self.active_slider = None;
        self.drag_settle_until = None;
        self.edit_mode = false;
        self.add_picker_open = false;
        self.saved_audio_expanded = false;
        self.saved_audio_spring.snap(0.0);
        self.close_wifi_pw_prompt();
        self.host.hide();
    }
}
