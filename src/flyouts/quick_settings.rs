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

const TILE_ROW_HEIGHT: i32 = 82;
const MEDIA_CARD_HEIGHT: i32 = 134;
const MEDIA_TIMELINE_HEIGHT: i32 = 24;
const MEDIA_CARD_GAP: i32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum WifiSubTab {
    #[default]
    Available,
    Known,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum AudioSubTab {
    #[default]
    Output,
    Input,
    Apps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QsPage {
    Main,
    Bluetooth,
    Audio,
    Wifi,
    Projection,
    Accessibility,
    Peripherals,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum QsControlId {
    MediaActivateSource,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaPrevSession,
    MediaNextSession,
    MediaSeekSlider,
    TileMain(QuickTileKind),
    TileChevron(QuickTileKind),
    TileRemove(QuickTileKind),
    TileDrag(usize),
    AddTileBtn,
    AddCatalogTile(QuickTileKind),
    BrightnessSlider(String),
    MasterMute,
    MasterVolSlider,
    AudioSubChevron,
    FooterFluentSettings,
    FooterResetTiles,
    FooterDoneEdit,
    FooterEditMode,
    FooterWinSettings,
    SubBack,
    BtRadioToggle,
    BtDeviceRow(u64),
    BtDeviceAction(u64),
    BtDeviceDrop(u64),
    BtMoreSettings,
    BtRefresh,
    AudioOutput(String),
    AudioInput(String),
    AudioSubMasterMute,
    AudioSubMasterVolSlider,
    InputMute,
    InputVolSlider,
    AppMute(String),
    AppVolSlider(String),
    SavedAppAudioToggle,
    SavedAppMute(String),
    SavedAppVolSlider(String),
    SavedAppRemove(String),
    AudioMoreSettings,
    AudioRefresh,
    WifiRadioToggle,
    WifiConnectedCard,
    WifiInfo,
    WifiPortalLogin,
    WifiConnectedAutoConnect,
    WifiConnectedForget,
    WifiDisconnect,
    WifiNetworkRow(String),
    WifiConnect(String),
    WifiNetAutoConnect(String),
    WifiNetForget(String),
    WifiEntUserInput,
    WifiEntSettings,
    WifiPwInput,
    WifiPwReveal,
    WifiPwAutoConnect,
    WifiPwSubmit,
    WifiPwCancel,
    WifiHiddenRow,
    WifiHiddenSsidInput,
    WifiHiddenSec(u8),
    WifiHiddenPassInput,
    WifiHiddenSubmit,
    WifiHiddenCancel,
    WifiSavedRow(String),
    WifiSavedConnect(String),
    WifiSavedAutoConnect(String),
    WifiSavedForget(String),
    WifiMoreSettings,
    WifiScan,
    ProjOption(u8),
    ProjMoreSettings,
    A11yItem(u8),
    A11yMoreSettings,
    FooterPeripherals,
    PeripheralsRefresh,
    PeripheralsMoreSettings,
    WifiTab(u8),
    AudioTab(u8),
}

#[derive(Debug, Clone, PartialEq)]
enum QsAction {
    OpenFluentSettings,
    OpenWinSettings,
    OpenWinUri(&'static str),
    BackMain,
    OpenPage(QsPage),
    ToggleBtRadio,
    ToggleBtDevice(u64, bool),
    RefreshBt,
    RefreshAudio,
    RefreshPeripherals,
    OpenWinBtSettings,
    ToggleWifiRadio,
    ScanWifi,
    ToggleWifiExpand(WifiExpandedTarget),
    OpenWifiPortal,
    ConnectWifi(String),
    ConnectWifiWithAuto(String),
    SetWifiAutoConnect {
        profile_name: String,
        auto_connect: bool,
    },
    ForgetWifi(String),
    FocusWifiInput(WifiInputField),
    ToggleWifiPwReveal,
    ToggleWifiPwAutoConnect,
    SubmitWifiPassword,
    SubmitWifiEnterprise,
    SetWifiHiddenSec(WifiHiddenSecurity),
    SubmitWifiHidden,
    CancelWifiPassword,
    DisconnectWifi,
    CyclePowerMode,
    OpenNightLight,
    ToggleDnd,
    RunScreenshot,
    LockScreen,
    ToggleMute,
    SetMasterVol,
    ToggleInputMute,
    SetInputVol,
    SetDefaultAudio(String, bool),
    SetAppVol(String),
    ToggleAppMute(String),
    ToggleSavedAppAudio,
    SetSavedAppVol(String),
    ToggleSavedAppMute(String),
    RemoveSavedAppAudio(String),
    SetBrightness(String),
    MediaActivateSource,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaSeek(u64),
    MediaCycleSession(i32),
    ToggleEditMode,
    ToggleAddPicker,
    RemoveTile(QuickTileKind),
    AddTile(QuickTileKind),
    ResetDefaultTiles,
    SetProjection(DisplayTopology),
    LaunchA11y(&'static str),
    SetWifiTab(WifiSubTab),
    SetAudioTab(AudioSubTab),
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum QsTileOp {
    Add(QuickTileKind),
    Remove(QuickTileKind),
    Move(QuickTileKind, i32),
    Reorder(usize, usize),
    Reset,
}

#[derive(Clone, Copy, Debug)]
struct QsTileDragState {
    from_idx: usize,
    target_idx: usize,
    count: usize,
    grid_x: f32,
    grid_y: f32,
    tile_w: f32,
    col_gap: f32,
    row_h: f32,
    pill_h: f32,
    grab_dx: f32,
    grab_dy: f32,
    cursor_x: f32,
    cursor_y: f32,
}

fn compute_qs_grid_drop_index(
    cx: f32,
    cy: f32,
    grid_x: f32,
    grid_y: f32,
    tile_w: f32,
    col_gap: f32,
    row_h: f32,
    count: usize,
) -> usize {
    if count <= 1 {
        return 0;
    }
    let step_x = (tile_w + col_gap).max(1.0);
    let col = (((cx - grid_x) / step_x).floor() as isize).clamp(0, 2) as usize;
    let max_row = (count - 1) / 3;
    let row = (((cy - grid_y) / row_h.max(1.0)).floor() as isize).clamp(0, max_row as isize) as usize;
    (row * 3 + col).min(count - 1)
}

fn qs_reorder_visual_slot(idx: usize, from_idx: usize, target_idx: usize) -> usize {
    if from_idx < target_idx && idx > from_idx && idx <= target_idx {
        idx - 1
    } else if from_idx > target_idx && idx >= target_idx && idx < from_idx {
        idx + 1
    } else {
        idx
    }
}

pub enum QsSideEffect {
    None,
    OpenFluentSettings,
    ToggleDnd,
    TileOp(QsTileOp),
    ActivateMediaSource {
        aumid: String,
        app_name: String,
        title: String,
        artist: String,
    },
}

#[derive(Clone)]
struct HitItem {
    id: QsControlId,
    rect: HitRect,
    action: Option<QsAction>,
    is_slider: bool,
}

#[derive(Default)]
struct QsInteraction {
    hits: Vec<HitItem>,
    hovered_id: Option<QsControlId>,
    pressed_id: Option<QsControlId>,
    dragging_slider_id: Option<QsControlId>,
    last_cursor: Option<(f32, f32)>,
}

impl QsInteraction {
    fn hit_test_id(&self, x: f32, y: f32) -> Option<QsControlId> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.rect.contains(x, y))
            .map(|h| h.id.clone())
    }

    fn hit_test_actionable(&self, x: f32, y: f32) -> Option<&HitItem> {
        self.hits
            .iter()
            .rev()
            .find(|h| !h.is_slider && h.action.is_some() && h.rect.contains(x, y))
    }

    fn find_by_id(&self, id: &QsControlId) -> Option<&HitItem> {
        self.hits.iter().find(|h| &h.id == id)
    }

    fn ctrl_state(&self, id: &QsControlId) -> ControlVisualState {
        if self.dragging_slider_id.as_ref() == Some(id) {
            ControlVisualState::Dragging
        } else if self.pressed_id.as_ref() == Some(id) {
            ControlVisualState::Pressed
        } else if self.hovered_id.as_ref() == Some(id) {
            ControlVisualState::Hover
        } else {
            ControlVisualState::Rest
        }
    }

    fn recompute_hover(&mut self) -> bool {
        let next = self
            .last_cursor
            .and_then(|(x, y)| self.hit_test_id(x, y));
        if next != self.hovered_id {
            self.hovered_id = next;
            true
        } else {
            false
        }
    }

    fn clear_pointer(&mut self) {
        self.hovered_id = None;
        self.pressed_id = None;
        self.dragging_slider_id = None;
        self.last_cursor = None;
    }

    fn push_hit(
        &mut self,
        id: QsControlId,
        rect: HitRect,
        action: Option<QsAction>,
        is_slider: bool,
    ) {
        self.hits.push(HitItem {
            id,
            rect,
            action,
            is_slider,
        });
    }
}

#[inline]
fn fill_round_rect(ctx: DrawCtx<'_>, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
    ctx.fill_round_rect(x, y, w, h, radius, color);
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn stroke_round_rect(
    ctx: DrawCtx<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    stroke_width: f32,
    color: Rgba,
) {
    ctx.stroke_round_rect(x, y, w, h, radius, stroke_width, color);
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn draw_text(
    ctx: DrawCtx<'_>,
    text: &str,
    format: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Rgba,
) {
    ctx.draw_text(text, format, x, y, w, h, color);
}

fn draw_media_label(
    dc: DrawCtx<'_>,
    engine: &RenderEngine,
    text: &str,
    format: &IDWriteTextFormat,
    rect: HitRect,
    color: Rgba,
    wrap: bool,
) {
    if text.is_empty() || rect.w <= 0.0 {
        return;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let factory = &engine.dwrite_factory;
    unsafe {
        let Ok(layout) = factory.CreateTextLayout(&wide, format, rect.w, rect.h) else {
            return;
        };
        if wrap {
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        }
        if let Ok(sign) = factory.CreateEllipsisTrimmingSign(format) {
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            let _ = layout.SetTrimming(&trimming, &sign);
        }
        draw_text_layout(dc.dc, &layout, rect.x, rect.y, color);
    }
}

fn format_media_time(ms: u64, show_hours: bool) -> String {
    let seconds = ms / 1000;
    if show_hours {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn draw_fluent_slider(
    ctx: DrawCtx<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frac: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
) {
    ctx.draw_fluent_slider(x, y, w, h, frac, pal, state);
}

#[inline]
fn draw_fluent_toggle(
    ctx: DrawCtx<'_>,
    x: f32,
    y: f32,
    progress: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
) {
    ctx.draw_fluent_toggle(x, y, progress, pal, state);
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn draw_indeterminate_bar(
    ctx: DrawCtx<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    phase: f32,
    accent: Rgba,
    track: Rgba,
) {
    ctx.draw_indeterminate_bar(x, y, w, h, phase, accent, track);
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn draw_spinner_ring(
    engine: &RenderEngine,
    ctx: DrawCtx<'_>,
    cx: f32,
    cy: f32,
    r: f32,
    stroke_w: f32,
    phase: f32,
    color: Rgba,
) {
    ctx.draw_spinner_ring(engine, cx, cy, r, stroke_w, phase, color);
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn draw_win11_wifi_icon(
    ctx: DrawCtx<'_>,
    engine: &RenderEngine,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    signal_pct: u32,
    secured: bool,
    enabled: bool,
    color: Rgba,
    cutout_bg: Rgba,
) {
    ctx.draw_win11_wifi_icon(
        engine,
        x,
        y,
        w,
        h,
        signal_pct,
        secured,
        enabled,
        color,
        cutout_bg,
    );
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn draw_rotating_text(
    ctx: DrawCtx<'_>,
    text: &str,
    format: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    deg: f32,
    color: Rgba,
) {
    ctx.draw_rotating_text(text, format, x, y, w, h, deg, color);
}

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

fn wifi_error_text(err: &WifiConnectError, lang: Lang) -> String {
    let zh = lang == Lang::ZhCn;
    match err {
        WifiConnectError::PasswordRequired => {
            if zh { "请输入网络安全密钥".into() } else { "Enter the network security key".into() }
        }
        WifiConnectError::InvalidPasswordLength => {
            if zh { "密码长度不符合要求（需 8–63 位或 WEP 密钥）".into() } else { "Key length is invalid (8–63 chars for WPA)".into() }
        }
        WifiConnectError::InvalidSsid => {
            if zh { "请输入有效的网络名称 (1–32 字节)".into() } else { "Enter a valid network name (1–32 bytes)".into() }
        }
        WifiConnectError::CredentialsRequired => {
            if zh { "请输入用户名和密码".into() } else { "Enter username and password".into() }
        }
        WifiConnectError::BadPasswordOrTimeout => {
            if zh { "无法连接到此网络，请检查凭据或信号".into() } else { "Can't connect to this network; check credentials or signal".into() }
        }
        WifiConnectError::EnterpriseRequired => {
            if zh { "企业级 802.1X 网络请在系统设置完成认证".into() } else { "Complete 802.1X authentication in Windows Settings".into() }
        }
        WifiConnectError::SystemError(code) => {
            if zh { format!("连接失败（错误码 {code}）") } else { format!("Connection failed (code {code})") }
        }
    }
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

    #[allow(clippy::too_many_arguments)]
    fn draw_media_card(
        dc: DrawCtx<'_>,
        engine: &RenderEngine,
        cfg: &Config,
        pal: &ThemePalette,
        dark: bool,
        media: &MediaInfo,
        artwork: Option<&ID2D1Bitmap>,
        card: HitRect,
        clip: (f32, f32),
        active_slider: &Option<(QsAction, f32)>,
        drag_settle_until: Option<Instant>,
        ui: &mut QsInteraction,
    ) {
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        fill_round_rect(dc, card.x, card.y, card.w, card.h, crate::flyouts::ui::RADIUS_CARD, pal.card_bg);
        stroke_round_rect(
            dc,
            card.x + 0.5,
            card.y + 0.5,
            card.w - 1.0,
            card.h - 1.0,
            crate::flyouts::ui::RADIUS_CARD,
            1.0,
            pal.border,
        );

        let can_jump = !media.source_aumid.is_empty() || !media.source_name.trim().is_empty();
        let jump_rect = HitRect::new(card.x + 6.0, card.y + 6.0, card.w - 12.0, 82.0);
        let jump_state = ui.ctrl_state(&QsControlId::MediaActivateSource);
        if can_jump && matches!(jump_state, ControlVisualState::Hover | ControlVisualState::Pressed) {
            let bg = crate::flyouts::ui::card_fill(
                pal,
                dark,
                jump_state == ControlVisualState::Hover,
                jump_state == ControlVisualState::Pressed,
            );
            fill_round_rect(dc, jump_rect.x, jump_rect.y, jump_rect.w, jump_rect.h, crate::flyouts::ui::RADIUS_CONTROL, bg);
        }
        if can_jump {
            Self::push_clipped_hit(
                &mut ui.hits,
                clip.0,
                clip.1,
                QsControlId::MediaActivateSource,
                jump_rect,
                Some(QsAction::MediaActivateSource),
                false,
            );
        }

        let art = HitRect::new(card.x + 12.0, card.y + 12.0, 70.0, 70.0);
        fill_round_rect(dc, art.x, art.y, art.w, art.h, crate::flyouts::ui::RADIUS_CONTROL, pal.card_active);
        if let Some(bitmap) = artwork {
            let dst = D2D_RECT_F {
                left: art.x,
                top: art.y,
                right: art.x + art.w,
                bottom: art.y + art.h,
            };
            draw_bitmap_rounded(dc.dc, bitmap, dst, crate::flyouts::ui::RADIUS_CONTROL, true);
        } else {
            draw_text(
                dc, "\u{E8D6}", &engine.fonts.icon_lg,
                art.x, art.y, art.w, art.h, pal.accent,
            );
        }

        let status = if media.playing {
            s.now_playing
        } else if media.paused {
            if lang == Lang::ZhCn { "已暂停" } else { "Paused" }
        } else if lang == Lang::ZhCn {
            "未播放"
        } else {
            "Not playing"
        };
        let meta_x = art.x + art.w + 12.0;
        let meta_w = card.x + card.w - 12.0 - meta_x;
        let label_y = card.y + 10.0;
        let fonts = &engine.fonts;
        let source = media.source_name.trim();
        let jump_hint_w = if can_jump && jump_state != ControlVisualState::Rest {
            16.0
        } else {
            0.0
        };
        let status_w = if source.is_empty() {
            (meta_w - jump_hint_w).max(20.0)
        } else {
            engine.measure_text_width(status, &fonts.caption, meta_w - jump_hint_w, 18.0).ceil() + 2.0
        };
        draw_media_label(
            dc, engine, source, &fonts.caption,
            HitRect::new(meta_x, label_y, (meta_w - status_w - jump_hint_w - 8.0).max(20.0), 18.0),
            pal.text_secondary, false,
        );
        draw_text(
            dc, status, &fonts.caption, meta_x + meta_w - status_w - jump_hint_w, label_y, status_w, 18.0,
            if media.playing { pal.accent } else { pal.text_secondary },
        );
        if jump_hint_w > 0.0 {
            draw_text(
                dc, "\u{E8A7}", &fonts.icon_xs,
                meta_x + meta_w - 14.0, label_y + 1.0, 14.0, 16.0, pal.accent,
            );
        }

        let title = if media.title.trim().is_empty() {
            if lang == Lang::ZhCn { "未命名媒体" } else { "Untitled media" }
        } else {
            media.title.trim()
        };
        draw_media_label(
            dc, engine, title, &fonts.title_md,
            HitRect::new(meta_x, card.y + 30.0, meta_w, 44.0),
            pal.text_primary, true,
        );
        let artist = media.artist.trim();
        let album = media.album.trim();
        let subtitle = if artist.is_empty() {
            std::borrow::Cow::Borrowed(album)
        } else if album.is_empty() || album == artist {
            std::borrow::Cow::Borrowed(artist)
        } else {
            std::borrow::Cow::Owned(format!("{artist} · {album}"))
        };
        draw_media_label(
            dc, engine, &subtitle, &fonts.caption,
            HitRect::new(meta_x, card.y + 74.0, meta_w, 16.0),
            pal.text_secondary, false,
        );

        let center = card.x + card.w * 0.5;
        let controls_y = card.y + 92.0;
        let controls = [
            (
                QsControlId::MediaPrev, QsAction::MediaPrev, "\u{E892}",
                HitRect::new(center - 69.0, controls_y, 38.0, 32.0), media.can_previous,
            ),
            (
                QsControlId::MediaPlayPause, QsAction::MediaPlayPause,
                if media.playing { "\u{E769}" } else { "\u{E768}" },
                HitRect::new(center - 24.0, controls_y, 48.0, 32.0), media.can_play_pause,
            ),
            (
                QsControlId::MediaNext, QsAction::MediaNext, "\u{E893}",
                HitRect::new(center + 31.0, controls_y, 38.0, 32.0), media.can_next,
            ),
        ];
        for (id, action, glyph, rect, enabled) in controls {
            let state = ui.ctrl_state(&id);
            let color = if !enabled {
                pal.text_secondary.with_alpha(0.54)
            } else if id == QsControlId::MediaPlayPause {
                fill_round_rect(dc, rect.x, rect.y, rect.w, rect.h, 9.0, pal.accent);
                Self::paint_tile_half_overlay(dc, rect, rect, 9.0, true, dark, pal, state);
                pal.accent_text
            } else {
                Self::draw_subtle_btn(dc, rect, 8.0, pal, state);
                pal.text_primary
            };
            draw_text(dc, glyph, &fonts.icon_md, rect.x, rect.y, rect.w, rect.h, color);
            if enabled {
                Self::push_clipped_hit(&mut ui.hits, clip.0, clip.1, id, rect, Some(action), false);
            }
        }

        if media.session_count > 1 {
            let r_prev_s = HitRect::new(card.x + 12.0, controls_y + 4.0, 22.0, 24.0);
            let st_ps = ui.ctrl_state(&QsControlId::MediaPrevSession);
            Self::draw_subtle_btn(dc, r_prev_s, 6.0, pal, st_ps);
            draw_text(
                dc, "\u{E76B}", &fonts.icon_xs,
                r_prev_s.x, r_prev_s.y, r_prev_s.w, r_prev_s.h, pal.text_secondary,
            );
            Self::push_clipped_hit(
                &mut ui.hits,
                clip.0,
                clip.1,
                QsControlId::MediaPrevSession,
                r_prev_s,
                Some(QsAction::MediaCycleSession(-1)),
                false,
            );

            let r_next_s = HitRect::new(card.x + card.w - 34.0, controls_y + 4.0, 22.0, 24.0);
            let st_ns = ui.ctrl_state(&QsControlId::MediaNextSession);
            Self::draw_subtle_btn(dc, r_next_s, 6.0, pal, st_ns);
            draw_text(
                dc, "\u{E76C}", &fonts.icon_xs,
                r_next_s.x, r_next_s.y, r_next_s.w, r_next_s.h, pal.text_secondary,
            );
            Self::push_clipped_hit(
                &mut ui.hits,
                clip.0,
                clip.1,
                QsControlId::MediaNextSession,
                r_next_s,
                Some(QsAction::MediaCycleSession(1)),
                false,
            );

            let badge = format!("{}/{}", media.session_index + 1, media.session_count);
            draw_text(
                dc, &badge, &fonts.clock_date,
                r_prev_s.x + r_prev_s.w + 2.0, controls_y + 8.0, 28.0, 16.0, pal.text_secondary,
            );
        }

        if let Some(timeline) = &media.timeline {
            let duration = timeline.duration_ms;
            let raw_pos = timeline.position_ms(Instant::now());
            let raw_frac = if duration > 0 {
                (raw_pos as f32 / duration as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let seek_act = QsAction::MediaSeek(duration);
            let display_frac = if media.can_seek {
                Self::resolve_slider_frac(
                    active_slider,
                    &ui.dragging_slider_id,
                    drag_settle_until,
                    &seek_act,
                    raw_frac,
                )
            } else {
                raw_frac
            };
            let display_pos = ((display_frac * duration as f32).round() as u64).min(duration);
            let show_hours = duration >= 3_600_000;
            let time_w = if show_hours { 51.0 } else { 36.0 };
            let time_y = card.y + 132.0;
            draw_text(
                dc, &format_media_time(display_pos, show_hours), &fonts.caption_center,
                card.x + 8.0, time_y, time_w, 16.0, pal.text_secondary,
            );
            draw_text(
                dc, &format_media_time(duration, show_hours), &fonts.caption_center,
                card.x + card.w - 8.0 - time_w, time_y, time_w, 16.0, pal.text_secondary,
            );
            let track_x = card.x + time_w + 12.0;
            let track_w = (card.w - 2.0 * (track_x - card.x)).max(1.0);
            let st_seek = ui.ctrl_state(&QsControlId::MediaSeekSlider);
            if media.can_seek
                && matches!(
                    st_seek,
                    ControlVisualState::Hover | ControlVisualState::Pressed | ControlVisualState::Dragging
                )
            {
                draw_fluent_slider(dc, track_x, time_y - 2.0, track_w, 20.0, display_frac, pal, st_seek);
            } else {
                let filled = track_w * display_frac;
                fill_round_rect(dc, track_x, time_y + 7.0, track_w, 3.0, 1.5, pal.switch_off);
                if filled > 0.0 {
                    fill_round_rect(dc, track_x, time_y + 7.0, filled, 3.0, 1.5, pal.accent);
                }
            }
            if media.can_seek && duration > 0 {
                Self::push_clipped_hit(
                    &mut ui.hits,
                    clip.0,
                    clip.1,
                    QsControlId::MediaSeekSlider,
                    HitRect::new(track_x, time_y - 2.0, track_w, 20.0),
                    Some(seek_act),
                    true,
                );
            }
        }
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

        let mut y = 16.0f32;

        match self.page {
            QsPage::Main => {
                let fy = hf - 42.0;
                let main_clip_top = 8.0f32;
                let main_view_h = (fy - main_clip_top).max(1.0);
                self.main_view_h = main_view_h;
                let tiles_adv = ((cfg.quick_tiles.len() + 2) / 3).max(1) as f32 * TILE_ROW_HEIGHT as f32 + 2.0;
                let tail_adv = if self.edit_mode {
                    let add_adv = if self.add_picker_open {
                        if unpinned.is_empty() {
                            30.0
                        } else {
                            ((unpinned.len() + 2) / 3).max(1) as f32 * 40.0 + 4.0
                        }
                    } else {
                        0.0
                    };
                    40.0 + add_adv
                } else {
                    let disp_adv = if visible_displays.is_empty() {
                        42.0
                    } else {
                        visible_displays
                            .iter()
                            .map(|d| if d.supported { 54.0 } else { 30.0 })
                            .sum::<f32>()
                    };
                    disp_adv + 42.0
                };
                let exact_content_h = ((16.0 - main_clip_top) + media_advance as f32 + tiles_adv + tail_adv).max(0.0);
                self.main_content_h = exact_content_h;
                self.main_scroll_y = self
                    .main_scroll_y
                    .clamp(0.0, (exact_content_h - main_view_h).max(0.0));
                y = 16.0 - self.main_scroll_y;
                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 0.0,
                            top: main_clip_top,
                            right: wf,
                            bottom: fy,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                if media_visible {
                    let card = HitRect::new(16.0 + slide_dx, y, wf - 32.0, media_height as f32);
                    Self::draw_media_card(
                        dc,
                        engine,
                        cfg,
                        &pal,
                        dark,
                        &sys.media,
                        self.media_artwork_bitmap.as_ref().and_then(|(_, bitmap)| bitmap.as_ref()),
                        card,
                        (main_clip_top, fy),
                        &self.active_slider,
                        self.drag_settle_until,
                        &mut self.ui,
                    );
                    y += media_advance as f32;
                }

                // Native Windows 11 3-column Quick Tiles Grid
                let col_gap = 10.0f32;
                let tile_w = (wf - 32.0 - col_gap * 2.0) / 3.0;
                let pill_h = 46.0f32;
                let row_h = TILE_ROW_HEIGHT as f32;
                let grid_x = 16.0 + slide_dx;
                let tile_count = cfg.quick_tiles.len();
                if self.edit_mode {
                    self.tile_grid_meta =
                        Some((grid_x, y, tile_w, col_gap, row_h, pill_h, tile_count));
                    let active_drag = self
                        .tile_drag
                        .filter(|d| d.from_idx < tile_count && d.count == tile_count);

                    let mut draw_edit_tile = |idx: usize,
                                              kind: QuickTileKind,
                                              tx: f32,
                                              ty: f32,
                                              is_dragged: bool,
                                              suppress_hits: bool| {
                        let pill_r = HitRect::new(tx, ty, tile_w, pill_h);
                        let (icon_g, label, active, _, _) =
                            Self::tile_meta(kind, s, cfg, sys);
                        let fg = if active {
                            pal.accent_text
                        } else {
                            pal.text_primary
                        };
                        let id_drag = QsControlId::TileDrag(idx);
                        let st_drag = if suppress_hits {
                            ControlVisualState::Rest
                        } else {
                            self.ui.ctrl_state(&id_drag)
                        };
                        let base_bg = if is_dragged {
                            if active { pal.accent } else { pal.card_hover }
                        } else if active {
                            pal.accent
                        } else {
                            pal.card_bg
                        };
                        fill_round_rect(dc, pill_r.x, pill_r.y, pill_r.w, pill_r.h, 8.0, base_bg);
                        stroke_round_rect(
                            dc,
                            pill_r.x + 0.5,
                            pill_r.y + 0.5,
                            pill_r.w - 1.0,
                            pill_r.h - 1.0,
                            7.5,
                            if is_dragged { 1.5 } else { 1.0 },
                            if is_dragged { pal.accent } else { pal.border },
                        );

                        if tile_count > 1 {
                            let grip_col = if is_dragged {
                                if active {
                                    pal.accent_text
                                } else {
                                    pal.accent
                                }
                            } else if st_drag != ControlVisualState::Rest {
                                fg
                            } else {
                                fg.with_alpha(0.65)
                            };
                            draw_drag_grip(
                                dc.dc,
                                pill_r.x + 11.0,
                                pill_r.y + pill_r.h * 0.5,
                                grip_col,
                            );
                        }

                        draw_text(
                            dc,
                            icon_g,
                            &engine.fonts.icon_md,
                            pill_r.x + if tile_count > 1 { 6.0 } else { 0.0 },
                            pill_r.y,
                            pill_r.w - if tile_count > 1 { 12.0 } else { 0.0 },
                            pill_r.h,
                            fg,
                        );

                        if !suppress_hits && tile_count > 1 {
                            Self::push_clipped_hit(
                                &mut self.ui.hits,
                                main_clip_top,
                                fy,
                                id_drag,
                                pill_r,
                                None,
                                false,
                            );
                        }

                        let id_rm = QsControlId::TileRemove(kind);
                        let st_rm = if suppress_hits {
                            ControlVisualState::Rest
                        } else {
                            self.ui.ctrl_state(&id_rm)
                        };
                        let r_rm = HitRect::new(pill_r.x + pill_r.w - 22.0, pill_r.y + 3.0, 19.0, 19.0);
                        let (rm_bg, rm_fg) = match st_rm {
                            ControlVisualState::Pressed => (pal.danger, Rgba::new(255, 255, 255, 1.0)),
                            ControlVisualState::Hover => {
                                (pal.danger.with_alpha(0.85), Rgba::new(255, 255, 255, 1.0))
                            }
                            _ if active => (pal.accent_text.with_alpha(0.14), pal.accent_text),
                            _ => (pal.card_active, pal.text_primary),
                        };
                        fill_round_rect(dc, r_rm.x, r_rm.y, r_rm.w, r_rm.h, 4.0, rm_bg);
                        draw_text(
                            dc,
                            "\u{E711}",
                            &engine.fonts.icon_xs,
                            r_rm.x,
                            r_rm.y,
                            r_rm.w,
                            r_rm.h,
                            rm_fg,
                        );
                        if !suppress_hits {
                            Self::push_clipped_hit(
                                &mut self.ui.hits,
                                main_clip_top,
                                fy,
                                id_rm,
                                r_rm,
                                Some(QsAction::RemoveTile(kind)),
                                false,
                            );
                        }

                        crate::render::draw_text_clipped(
                            dc.dc,
                            &label,
                            &engine.fonts.caption_center_wrap,
                            tx - 2.0,
                            ty + pill_h + 3.0,
                            tile_w + 4.0,
                            28.0,
                            pal.text_primary,
                        );
                    };

                    if let Some(drag) = active_drag {
                        let t_row = (drag.target_idx / 3) as f32;
                        let t_col = (drag.target_idx % 3) as f32;
                        let sx = grid_x + t_col * (tile_w + col_gap);
                        let sy = y + t_row * row_h;
                        fill_round_rect(
                            dc,
                            sx,
                            sy,
                            tile_w,
                            pill_h,
                            6.0,
                            pal.accent.with_alpha(0.10),
                        );
                        stroke_round_rect(
                            dc,
                            sx + 0.75,
                            sy + 0.75,
                            tile_w - 1.5,
                            pill_h - 1.5,
                            6.0,
                            1.5,
                            pal.accent.with_alpha(0.60),
                        );
                        for (i, &kind) in cfg.quick_tiles.iter().enumerate() {
                            if i == drag.from_idx {
                                continue;
                            }
                            let vi = qs_reorder_visual_slot(i, drag.from_idx, drag.target_idx);
                            let tx = grid_x + (vi % 3) as f32 * (tile_w + col_gap);
                            let ty = y + (vi / 3) as f32 * row_h;
                            draw_edit_tile(i, kind, tx, ty, false, true);
                        }
                        let kind = cfg.quick_tiles[drag.from_idx];
                        let dx = (drag.cursor_x - drag.grab_dx)
                            .clamp(8.0, wf - tile_w - 8.0);
                        let max_row = (tile_count.saturating_sub(1) / 3) as f32;
                        let dy = (drag.cursor_y - drag.grab_dy)
                            .clamp(y - 10.0, y + max_row * row_h + 10.0);
                        draw_edit_tile(drag.from_idx, kind, dx, dy, true, true);
                    } else {
                        for (i, &kind) in cfg.quick_tiles.iter().enumerate() {
                            let tx = grid_x + (i % 3) as f32 * (tile_w + col_gap);
                            let ty = y + (i / 3) as f32 * row_h;
                            draw_edit_tile(i, kind, tx, ty, false, false);
                        }
                    }
                } else {
                for (i, &kind) in cfg.quick_tiles.iter().enumerate() {
                    let row = (i / 3) as f32;
                    let col = (i % 3) as f32;
                    let tx = grid_x + col * (tile_w + col_gap);
                    let ty = y + row * row_h;
                    let pill_r = HitRect::new(tx, ty, tile_w, pill_h);

                    let (icon_g, label, active, sub_page, main_act) =
                        Self::tile_meta(kind, s, cfg, sys);
                    let id_main = QsControlId::TileMain(kind);
                    let id_chev = QsControlId::TileChevron(kind);
                    let st_main = self.ui.ctrl_state(&id_main);
                    let st_chev = if sub_page.is_some() {
                        self.ui.ctrl_state(&id_chev)
                    } else {
                        ControlVisualState::Rest
                    };
                    let any_interactive =
                        st_main != ControlVisualState::Rest || st_chev != ControlVisualState::Rest;
                    let fg = if active {
                        pal.accent_text
                    } else {
                        pal.text_primary
                    };
                    let trailing_w = 32.0;
                    let main_w = pill_r.w - trailing_w;
                    let trailing_r = HitRect::new(pill_r.x + main_w, pill_r.y, trailing_w, pill_r.h);
                    let trailing_icon = if sub_page.is_some() || matches!(main_act, QsAction::OpenPage(_)) {
                        Some(("\u{E76C}", &engine.fonts.icon_sm, fg))
                    } else if matches!(main_act, QsAction::OpenNightLight) {
                        Some((
                            "\u{E8A7}",
                            &engine.fonts.icon_xs,
                            fg.with_alpha((fg.a * 0.78).clamp(0.35, 0.9)),
                        ))
                    } else {
                        None
                    };

                    // Base tile shell
                    let base_bg = if active { pal.accent } else { pal.card_bg };
                    fill_round_rect(dc, pill_r.x, pill_r.y, pill_r.w, pill_r.h, 8.0, base_bg);

                    if let Some(sp) = sub_page {
                        let main_r = HitRect::new(pill_r.x, pill_r.y, main_w, pill_r.h);

                        Self::paint_tile_half_overlay(dc, pill_r, main_r, 8.0, active, dark, &pal, st_main);
                        Self::paint_tile_half_overlay(dc, pill_r, trailing_r, 8.0, active, dark, &pal, st_chev);

                        let border_col = if active {
                            if any_interactive {
                                pal.accent_text.with_alpha(if pal.accent_text.r < 0.5 { 0.24 } else { 0.30 })
                            } else {
                                pal.accent_text.with_alpha(0.10)
                            }
                        } else if any_interactive {
                            pal.border.with_alpha((pal.border.a * 1.8).clamp(0.18, 0.45))
                        } else {
                            pal.border
                        };
                        stroke_round_rect(
                            dc,
                            pill_r.x + 0.5,
                            pill_r.y + 0.5,
                            pill_r.w - 1.0,
                            pill_r.h - 1.0,
                            7.5,
                            1.0,
                            border_col,
                        );

                        let div_col = if active {
                            pal.accent_text.with_alpha(0.22)
                        } else {
                            pal.border
                        };
                        fill_round_rect(
                            dc,
                            pill_r.x + main_w - 0.5,
                            pill_r.y + 10.0,
                            1.0,
                            pill_r.h - 20.0,
                            0.5,
                            div_col,
                        );

                        let is_toggling = (kind == QuickTileKind::Wifi && sys.wifi_toggling)
                            || (kind == QuickTileKind::Bluetooth && sys.bt_toggling);
                        if is_toggling {
                            draw_spinner_ring(
                                engine,
                                dc,
                                main_r.x + main_r.w * 0.5,
                                main_r.y + main_r.h * 0.5,
                                8.0,
                                2.0,
                                anim_phase,
                                fg,
                            );
                        } else {
                            draw_text(
                                dc,
                                icon_g,
                                &engine.fonts.icon_md,
                                main_r.x,
                                main_r.y,
                                main_r.w,
                                main_r.h,
                                fg,
                            );
                        }
                        Self::push_clipped_hit(
                            &mut self.ui.hits,
                            main_clip_top,
                            fy,
                            id_main,
                            main_r,
                            Some(main_act),
                            false,
                        );
                        Self::push_clipped_hit(
                            &mut self.ui.hits,
                            main_clip_top,
                            fy,
                            id_chev,
                            trailing_r,
                            Some(QsAction::OpenPage(sp)),
                            false,
                        );
                    } else {
                        Self::paint_tile_half_overlay(dc, pill_r, pill_r, 8.0, active, dark, &pal, st_main);
                        let border_col = if active {
                            if st_main != ControlVisualState::Rest {
                                pal.accent_text.with_alpha(if pal.accent_text.r < 0.5 { 0.24 } else { 0.30 })
                            } else {
                                pal.accent_text.with_alpha(0.10)
                            }
                        } else if st_main != ControlVisualState::Rest {
                            pal.border.with_alpha((pal.border.a * 1.8).clamp(0.18, 0.45))
                        } else {
                            pal.border
                        };
                        stroke_round_rect(
                            dc,
                            pill_r.x + 0.5,
                            pill_r.y + 0.5,
                            pill_r.w - 1.0,
                            pill_r.h - 1.0,
                            7.5,
                            1.0,
                            border_col,
                        );
                        draw_text(
                            dc,
                            icon_g,
                            &engine.fonts.icon_md,
                            pill_r.x,
                            pill_r.y,
                            pill_r.w,
                            pill_r.h,
                            fg,
                        );
                        Self::push_clipped_hit(
                            &mut self.ui.hits,
                            main_clip_top,
                            fy,
                            id_main,
                            pill_r,
                            Some(main_act),
                            false,
                        );
                    }
                    if let Some((glyph, font, color)) = trailing_icon {
                        if glyph == "\u{E76C}" {
                            let nudge_x = match st_chev {
                                ControlVisualState::Hover => 1.5,
                                ControlVisualState::Pressed => -0.5,
                                _ => 0.0,
                            };
                            dc.draw_animated_chevron(
                                trailing_r.x + trailing_r.w * 0.5 + nudge_x,
                                trailing_r.y + trailing_r.h * 0.5,
                                8.5,
                                1.3,
                                -90.0,
                                color,
                            );
                        } else {
                            draw_text(
                                dc,
                                glyph,
                                font,
                                trailing_r.x,
                                trailing_r.y,
                                trailing_r.w,
                                trailing_r.h,
                                color,
                            );
                        }
                    }

                    crate::render::draw_text_clipped(
                        dc.dc,
                        &label,
                        &engine.fonts.caption_center_wrap,
                        tx - 2.0,
                        ty + pill_h + 3.0,
                        tile_w + 4.0,
                        28.0,
                        pal.text_primary,
                    );
                }
                }

                let rows = ((cfg.quick_tiles.len() + 2) / 3).max(1) as f32;
                y += rows * row_h + 2.0;

                if self.edit_mode {
                    let id_add = QsControlId::AddTileBtn;
                    let st_add = self.ui.ctrl_state(&id_add);
                    let r_add = HitRect::new((wf - 108.0) * 0.5, y, 108.0, 32.0);
                    let add_bg = if self.add_picker_open || st_add == ControlVisualState::Pressed {
                        pal.card_active
                    } else {
                        crate::flyouts::ui::card_fill(&pal, dark, st_add == ControlVisualState::Hover, false)
                    };
                    fill_round_rect(dc, r_add.x, r_add.y, r_add.w, r_add.h, crate::flyouts::ui::RADIUS_CONTROL, add_bg);
                    stroke_round_rect(
                        dc,
                        r_add.x + 0.5,
                        r_add.y + 0.5,
                        r_add.w - 1.0,
                        r_add.h - 1.0,
                        crate::flyouts::ui::RADIUS_CONTROL,
                        1.0,
                        crate::flyouts::ui::card_border(&pal, dark, st_add == ControlVisualState::Hover),
                    );
                    draw_text(
                        dc,
                        s.qs_add_tile,
                        &engine.fonts.caption_bold,
                        r_add.x,
                        r_add.y,
                        r_add.w,
                        r_add.h,
                        pal.accent,
                    );
                    Self::push_clipped_hit(
                        &mut self.ui.hits,
                        main_clip_top,
                        fy,
                        id_add,
                        r_add,
                        Some(QsAction::ToggleAddPicker),
                        false,
                    );
                    y += 40.0;

                    if self.add_picker_open {
                        if unpinned.is_empty() {
                            draw_text(
                                dc,
                                s.qs_no_more_tiles,
                                &engine.fonts.caption,
                                16.0,
                                y + 6.0,
                                wf - 32.0,
                                22.0,
                                pal.text_secondary,
                            );
                        } else {
                            let cw = (wf - 32.0 - 16.0) / 3.0;
                            for (ui, &kind) in unpinned.iter().enumerate() {
                                let rx = 16.0 + (ui % 3) as f32 * (cw + 8.0);
                                let ry = y + (ui / 3) as f32 * 40.0;
                                let r = HitRect::new(rx, ry, cw, 34.0);
                                let id_cat = QsControlId::AddCatalogTile(kind);
                                let st_cat = self.ui.ctrl_state(&id_cat);
                                let (ic_g, lbl, _, _, _) = Self::tile_meta(kind, s, cfg, sys);
                                Self::draw_btn(dc, r, 4.0, &pal, st_cat);
                                draw_text(
                                    dc,
                                    ic_g,
                                    &engine.fonts.icon_sm,
                                    r.x + 6.0,
                                    r.y,
                                    20.0,
                                    r.h,
                                    pal.accent,
                                );
                                draw_text(
                                    dc,
                                    &lbl,
                                    &engine.fonts.caption,
                                    r.x + 26.0,
                                    r.y,
                                    r.w - 30.0,
                                    r.h,
                                    pal.text_primary,
                                );
                                Self::push_clipped_hit(
                                    &mut self.ui.hits,
                                    main_clip_top,
                                    fy,
                                    id_cat,
                                    r,
                                    Some(QsAction::AddTile(kind)),
                                    false,
                                );
                            }
                        }
                    }
                } else {
                    // Brightness Slider(s)
                    if visible_displays.is_empty() {
                        let b_y = y;
                        draw_text(
                            dc,
                            "\u{E706}",
                            &engine.fonts.icon_md,
                            16.0 + slide_dx,
                            b_y,
                            28.0,
                            32.0,
                            pal.text_secondary,
                        );
                        let r_sl = HitRect::new(50.0 + slide_dx, b_y + 2.0, wf - 102.0, 28.0);
                        draw_fluent_slider(
                            dc,
                            r_sl.x,
                            r_sl.y,
                            r_sl.w,
                            r_sl.h,
                            0.0,
                            &pal,
                            ControlVisualState::Disabled,
                        );
                        draw_text(
                            dc,
                            "--",
                            &engine.fonts.value_right,
                            wf - 50.0,
                            b_y + 6.0,
                            32.0,
                            20.0,
                            pal.text_secondary,
                        );
                        y += 42.0;
                    } else {
                        for disp in visible_displays {
                            let role = if disp.is_primary {
                                s.primary_badge
                            } else {
                                s.secondary_badge
                            };
                            if disp.supported {
                                let b_act = QsAction::SetBrightness(disp.id.clone());
                                let id_b = QsControlId::BrightnessSlider(disp.id.clone());
                                let st_b = self.ui.ctrl_state(&id_b);
                                let b_frac = Self::resolve_slider_frac(
                                    &self.active_slider,
                                    &self.ui.dragging_slider_id,
                                    self.drag_settle_until,
                                    &b_act,
                                    disp.current as f32 / 100.0,
                                );
                                let b_pct = (b_frac * 100.0).round() as u32;
                                let name_line = format!("{} · {}", disp.label, role);
                                draw_text(
                                    dc,
                                    &name_line,
                                    &engine.fonts.caption,
                                    48.0 + slide_dx,
                                    y,
                                    wf - 110.0,
                                    16.0,
                                    pal.text_secondary,
                                );
                                let val_col = if matches!(
                                    st_b,
                                    ControlVisualState::Dragging | ControlVisualState::Pressed
                                ) {
                                    pal.accent
                                } else {
                                    pal.text_primary
                                };
                                draw_text(
                                    dc,
                                    &format!("{}%", b_pct),
                                    &engine.fonts.value_right,
                                    wf - 60.0 + slide_dx,
                                    y,
                                    42.0,
                                    16.0,
                                    val_col,
                                );
                                draw_text(
                                    dc,
                                    "\u{E706}",
                                    &engine.fonts.icon_md,
                                    16.0 + slide_dx,
                                    y + 16.0,
                                    28.0,
                                    28.0,
                                    pal.text_primary,
                                );
                                let r_bslider =
                                    HitRect::new(48.0 + slide_dx, y + 16.0, wf - 66.0, 28.0);
                                draw_fluent_slider(
                                    dc,
                                    r_bslider.x,
                                    r_bslider.y,
                                    r_bslider.w,
                                    r_bslider.h,
                                    b_frac,
                                    &pal,
                                    st_b,
                                );
                                Self::push_clipped_hit(
                                    &mut self.ui.hits,
                                    main_clip_top,
                                    fy,
                                    id_b,
                                    r_bslider,
                                    Some(b_act),
                                    true,
                                );
                                y += 54.0;
                            } else {
                                let txt = format!("{} · {} · {}", disp.label, role, s.ddc_unsupported);
                                draw_text(
                                    dc,
                                    "\u{E7F4}",
                                    &engine.fonts.icon_sm,
                                    16.0 + slide_dx,
                                    y + 3.0,
                                    24.0,
                                    22.0,
                                    pal.text_secondary,
                                );
                                draw_text(
                                    dc,
                                    &txt,
                                    &engine.fonts.caption,
                                    44.0 + slide_dx,
                                    y + 4.0,
                                    wf - 62.0,
                                    20.0,
                                    pal.text_secondary,
                                );
                                y += 30.0;
                            }
                        }
                    }

                    // Volume Slider Row
                    let vy = y + 2.0;
                    let id_mute = QsControlId::MasterMute;
                    let st_mute = self.ui.ctrl_state(&id_mute);
                    let r_mute = HitRect::new(14.0 + slide_dx, vy, 32.0, 34.0);
                    Self::draw_subtle_btn(dc, r_mute, 4.0, &pal, st_mute);
                    let vol_g = crate::render::volume_level_glyph(sys.master_volume, sys.master_muted);
                    draw_text(
                        dc,
                        vol_g,
                        &engine.fonts.icon_md,
                        r_mute.x,
                        r_mute.y,
                        r_mute.w,
                        r_mute.h,
                        pal.text_primary,
                    );
                    Self::push_clipped_hit(
                        &mut self.ui.hits,
                        main_clip_top,
                        fy,
                        id_mute,
                        r_mute,
                        Some(QsAction::ToggleMute),
                        false,
                    );

                    let id_vol = QsControlId::MasterVolSlider;
                    let st_vol = self.ui.ctrl_state(&id_vol);
                    let r_vol_slider = HitRect::new(48.0 + slide_dx, vy + 2.0, wf - 134.0, 30.0);
                    let raw_vol_frac = if sys.master_muted {
                        0.0
                    } else {
                        sys.master_volume
                    };
                    let vol_frac = Self::resolve_slider_frac(
                        &self.active_slider,
                        &self.ui.dragging_slider_id,
                        self.drag_settle_until,
                        &QsAction::SetMasterVol,
                        raw_vol_frac,
                    );
                    draw_fluent_slider(
                        dc,
                        r_vol_slider.x,
                        r_vol_slider.y,
                        r_vol_slider.w,
                        r_vol_slider.h,
                        vol_frac,
                        &pal,
                        st_vol,
                    );
                    Self::push_clipped_hit(
                        &mut self.ui.hits,
                        main_clip_top,
                        fy,
                        id_vol,
                        r_vol_slider,
                        Some(QsAction::SetMasterVol),
                        true,
                    );

                    let pct_str = format!("{}%", (vol_frac * 100.0).round() as i32);
                    let vol_pct_col = if matches!(
                        st_vol,
                        ControlVisualState::Dragging | ControlVisualState::Pressed
                    ) {
                        pal.accent
                    } else {
                        pal.text_secondary
                    };
                    draw_text(
                        dc,
                        &pct_str,
                        &engine.fonts.value_right,
                        wf - 84.0 + slide_dx,
                        vy + 7.0,
                        38.0,
                        20.0,
                        vol_pct_col,
                    );

                    let id_audio_sub = QsControlId::AudioSubChevron;
                    let st_audio_sub = self.ui.ctrl_state(&id_audio_sub);
                    let r_audio_sub = HitRect::new(wf - 44.0 + slide_dx, vy, 30.0, 34.0);
                    Self::draw_subtle_btn(dc, r_audio_sub, 4.0, &pal, st_audio_sub);
                    let audio_nudge_x = match st_audio_sub {
                        ControlVisualState::Hover => 1.5,
                        ControlVisualState::Pressed => -0.5,
                        _ => 0.0,
                    };
                    dc.draw_animated_chevron(
                        r_audio_sub.x + r_audio_sub.w * 0.5 + audio_nudge_x,
                        r_audio_sub.y + r_audio_sub.h * 0.5,
                        8.5,
                        1.3,
                        -90.0,
                        pal.text_secondary,
                    );
                    Self::push_clipped_hit(
                        &mut self.ui.hits,
                        main_clip_top,
                        fy,
                        id_audio_sub,
                        r_audio_sub,
                        Some(QsAction::OpenPage(QsPage::Audio)),
                        false,
                    );
                }

                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(
                    dc,
                    wf,
                    main_clip_top,
                    main_view_h,
                    self.main_scroll_y,
                    self.main_content_h,
                    &pal,
                );

                // Footer Strip
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let lowest_periph = sys
                    .peripherals
                    .iter()
                    .min_by_key(|p| (p.charging, p.battery_percent));
                let has_low_periph = lowest_periph
                    .is_some_and(|p| p.battery_percent <= 20 && !p.charging);
                if sys.battery.present {
                    let st = if sys.battery.charging {
                        s.battery_charging
                    } else {
                        s.battery_remaining
                    };
                    let bat_g = crate::render::battery_level_glyph(sys.battery.percent, sys.battery.charging);
                    let id_bat = QsControlId::FooterPeripherals;
                    let st_bat = self.ui.ctrl_state(&id_bat);
                    let max_bat_w = if self.edit_mode {
                        (wf - 168.0).max(80.0)
                    } else {
                        (wf - 98.0).max(120.0)
                    };
                    let r_bat = HitRect::new(10.0, fy + 6.0, max_bat_w, 30.0);
                    Self::draw_subtle_btn(dc, r_bat, 6.0, &pal, st_bat);
                    draw_text(
                        dc,
                        bat_g,
                        &engine.fonts.icon_sm,
                        r_bat.x + 6.0,
                        r_bat.y,
                        20.0,
                        r_bat.h,
                        pal.text_secondary,
                    );
                    let summary_txt = if !self.edit_mode {
                        if let Some(low) = lowest_periph {
                            if has_low_periph {
                                if lang == Lang::ZhCn {
                                    format!("{}% · 低电 {} {}%", sys.battery.percent, low.name, low.battery_percent)
                                } else {
                                    format!("{}% · Low {} {}%", sys.battery.percent, low.name, low.battery_percent)
                                }
                            } else if sys.peripherals.len() == 1 {
                                format!("{}% · {} {}%", sys.battery.percent, low.name, low.battery_percent)
                            } else if lang == Lang::ZhCn {
                                format!("{}% · {} 台外设", sys.battery.percent, sys.peripherals.len())
                            } else {
                                format!("{}% · {} devices", sys.battery.percent, sys.peripherals.len())
                            }
                        } else {
                            format!("{}% · {}", sys.battery.percent, st)
                        }
                    } else {
                        format!("{}%", sys.battery.percent)
                    };
                    draw_text_clipped(
                        dc.dc,
                        &summary_txt,
                        &engine.fonts.caption,
                        r_bat.x + 28.0,
                        r_bat.y + 6.0,
                        (r_bat.w - 48.0).max(20.0),
                        18.0,
                        if has_low_periph { pal.danger } else { pal.text_secondary },
                    );
                    dc.draw_animated_chevron(
                        r_bat.x + r_bat.w - 11.0,
                        r_bat.y + r_bat.h * 0.5,
                        7.0,
                        1.2,
                        -90.0,
                        pal.text_secondary,
                    );
                    self.ui.push_hit(
                        id_bat,
                        r_bat,
                        Some(QsAction::OpenPage(QsPage::Peripherals)),
                        false,
                    );
                } else {
                    let id_fb = QsControlId::FooterFluentSettings;
                    let st_fb = self.ui.ctrl_state(&id_fb);
                    let r_fb = HitRect::new(12.0, fy + 6.0, 30.0, 30.0);
                    Self::draw_subtle_btn(dc, r_fb, 4.0, &pal, st_fb);
                    draw_text(
                        dc,
                        "\u{E9E9}",
                        &engine.fonts.icon_sm,
                        r_fb.x,
                        r_fb.y,
                        r_fb.w,
                        r_fb.h,
                        pal.text_secondary,
                    );
                    self.ui.push_hit(id_fb, r_fb, Some(QsAction::OpenFluentSettings), false);

                    if !self.edit_mode {
                        let id_per = QsControlId::FooterPeripherals;
                        let st_per = self.ui.ctrl_state(&id_per);
                        let r_per = HitRect::new(46.0, fy + 6.0, (wf - 130.0).max(96.0), 30.0);
                        Self::draw_subtle_btn(dc, r_per, 6.0, &pal, st_per);
                        let (icon_g, label_txt, col) = if let Some(p) = lowest_periph {
                            let g = match p.kind {
                                crate::services::PeripheralKind::Mouse => "\u{E962}",
                                crate::services::PeripheralKind::Keyboard => "\u{E765}",
                                crate::services::PeripheralKind::Headset => "\u{E7F6}",
                                crate::services::PeripheralKind::Gamepad => "\u{E7FC}",
                                crate::services::PeripheralKind::Pen => "\u{EDFB}",
                                crate::services::PeripheralKind::Other => "\u{E702}",
                            };
                            let lbl = if sys.peripherals.len() == 1 {
                                format!("{} {}%", p.name, p.battery_percent)
                            } else if lang == Lang::ZhCn {
                                format!("{} {}% 等 {} 台外设", p.name, p.battery_percent, sys.peripherals.len())
                            } else {
                                format!("{} {}% +{} more", p.name, p.battery_percent, sys.peripherals.len() - 1)
                            };
                            (g, lbl, if has_low_periph { pal.danger } else { pal.text_secondary })
                        } else {
                            let lbl = if lang == Lang::ZhCn {
                                "外设电量".to_string()
                            } else {
                                "Devices & Battery".to_string()
                            };
                            ("\u{E962}", lbl, pal.text_secondary)
                        };
                        draw_text(
                            dc,
                            icon_g,
                            &engine.fonts.icon_sm,
                            r_per.x + 6.0,
                            r_per.y,
                            20.0,
                            r_per.h,
                            col,
                        );
                        draw_text_clipped(
                            dc.dc,
                            &label_txt,
                            &engine.fonts.caption,
                            r_per.x + 28.0,
                            r_per.y + 6.0,
                            (r_per.w - 48.0).max(20.0),
                            18.0,
                            col,
                        );
                        dc.draw_animated_chevron(
                            r_per.x + r_per.w - 11.0,
                            r_per.y + r_per.h * 0.5,
                            7.0,
                            1.2,
                            -90.0,
                            pal.text_secondary,
                        );
                        self.ui.push_hit(
                            id_per,
                            r_per,
                            Some(QsAction::OpenPage(QsPage::Peripherals)),
                            false,
                        );
                    }
                }

                if self.edit_mode {
                    let id_rst = QsControlId::FooterResetTiles;
                    let st_rst = self.ui.ctrl_state(&id_rst);
                    let r_rst = HitRect::new(wf - 156.0, fy + 7.0, 72.0, 28.0);
                    Self::draw_btn(dc, r_rst, 4.0, &pal, st_rst);
                    draw_text(
                        dc,
                        s.qs_reset_tiles,
                        &engine.fonts.caption,
                        r_rst.x,
                        r_rst.y,
                        r_rst.w,
                        r_rst.h,
                        pal.text_secondary,
                    );
                    self.ui.push_hit(id_rst, r_rst, Some(QsAction::ResetDefaultTiles), false);

                    let id_done = QsControlId::FooterDoneEdit;
                    let st_done = self.ui.ctrl_state(&id_done);
                    let r_done = HitRect::new(wf - 78.0, fy + 7.0, 64.0, 28.0);
                    let done_bg = match st_done {
                        ControlVisualState::Hover => {
                            Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.12)
                        }
                        ControlVisualState::Pressed => {
                            Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.12)
                        }
                        _ => pal.accent,
                    };
                    fill_round_rect(dc, r_done.x, r_done.y, r_done.w, r_done.h, crate::flyouts::ui::RADIUS_CONTROL, done_bg);
                    draw_text(
                        dc,
                        s.qs_done,
                        &engine.fonts.caption_bold,
                        r_done.x,
                        r_done.y,
                        r_done.w,
                        r_done.h,
                        pal.accent_text,
                    );
                    self.ui.push_hit(id_done, r_done, Some(QsAction::ToggleEditMode), false);
                } else {
                    let id_edit = QsControlId::FooterEditMode;
                    let st_edit = self.ui.ctrl_state(&id_edit);
                    let r_edit = HitRect::new(wf - 78.0, fy + 6.0, 30.0, 30.0);
                    Self::draw_subtle_btn(dc, r_edit, 4.0, &pal, st_edit);
                    draw_text(
                        dc,
                        "\u{E70F}",
                        &engine.fonts.icon_sm,
                        r_edit.x,
                        r_edit.y,
                        r_edit.w,
                        r_edit.h,
                        pal.text_primary,
                    );
                    self.ui.push_hit(id_edit, r_edit, Some(QsAction::ToggleEditMode), false);

                    let id_wset = QsControlId::FooterWinSettings;
                    let st_wset = self.ui.ctrl_state(&id_wset);
                    let r_wset = HitRect::new(wf - 44.0, fy + 6.0, 30.0, 30.0);
                    Self::draw_subtle_btn(dc, r_wset, 4.0, &pal, st_wset);
                    draw_text(
                        dc,
                        "\u{E713}",
                        &engine.fonts.icon_sm,
                        r_wset.x,
                        r_wset.y,
                        r_wset.w,
                        r_wset.h,
                        pal.text_primary,
                    );
                    self.ui.push_hit(id_wset, r_wset, Some(QsAction::OpenWinSettings), false);
                }
            }

            QsPage::Bluetooth => {
                let id_back = QsControlId::SubBack;
                let st_back = self.ui.ctrl_state(&id_back);
                let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
                Self::draw_subtle_btn(dc, r_back, 4.0, &pal, st_back);
                draw_text(
                    dc,
                    "\u{E72B}",
                    &engine.fonts.icon_md,
                    r_back.x,
                    r_back.y,
                    r_back.w,
                    r_back.h,
                    pal.text_primary,
                );
                self.ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);

                let header_clipped = slide_dx.abs() > 0.01;
                if header_clipped {
                    unsafe {
                        dc.dc.PushAxisAlignedClip(
                            &D2D_RECT_F {
                                left: 48.0,
                                top: (y - 6.0).max(0.0),
                                right: wf - 8.0,
                                bottom: y + 34.0,
                            },
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                }
                draw_text(
                    dc,
                    s.bluetooth,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    150.0,
                    30.0,
                    pal.text_primary,
                );

                let id_tog = QsControlId::BtRadioToggle;
                let st_tog = self.ui.ctrl_state(&id_tog);
                let r_toggle = HitRect::new(wf - 56.0 + slide_dx, y + 3.0, 40.0, 20.0);
                draw_fluent_toggle(
                    dc,
                    r_toggle.x,
                    r_toggle.y,
                    self.bt_toggle_spring.value,
                    &pal,
                    st_tog,
                );
                self.ui.push_hit(
                    id_tog,
                    HitRect::new(r_toggle.x - 4.0, r_toggle.y - 4.0, 48.0, 28.0),
                    Some(QsAction::ToggleBtRadio),
                    false,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                let bt_busy_any =
                    sys.bt_scanning || sys.bt_toggling || sys.bt_devices.iter().any(|d| d.busy);
                if bt_busy_any {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                let clip_top = y + 2.0;
                let clip_bottom = hf - 46.0;
                let view_h = (clip_bottom - clip_top).max(1.0);
                self.view_h = view_h;

                let pre_bt_h = if !sys.bt_enabled {
                    68.0
                } else if sys.bt_devices.is_empty() {
                    54.0
                } else {
                    sys.bt_devices.len() as f32 * 62.0
                };
                self.content_h = pre_bt_h;
                self.scroll_y = self
                    .scroll_y
                    .clamp(0.0, (self.content_h - view_h).max(0.0));

                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 8.0,
                            top: clip_top,
                            right: wf - 8.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }

                let mut cy = clip_top - self.scroll_y;
                let start_y = cy;

                if !sys.bt_enabled {
                    if cy + 56.0 >= clip_top && cy <= clip_bottom {
                        draw_text(
                            dc,
                            "\u{E702}",
                            &engine.fonts.icon_md,
                            18.0 + slide_dx,
                            cy + 4.0,
                            28.0,
                            28.0,
                            pal.text_secondary,
                        );
                        draw_text(
                            dc,
                            s.bluetooth_off,
                            &engine.fonts.body_bold,
                            50.0 + slide_dx,
                            cy + 4.0,
                            wf - 68.0,
                            22.0,
                            pal.text_primary,
                        );
                        crate::render::draw_text_clipped(
                            dc.dc,
                            s.bt_off_hint,
                            &engine.fonts.caption_wrap,
                            50.0 + slide_dx,
                            cy + 28.0,
                            wf - 68.0,
                            32.0,
                            pal.text_secondary,
                        );
                    }
                    cy += 68.0;
                } else if sys.bt_devices.is_empty() {
                    draw_text(
                        dc,
                        s.no_paired_devices,
                        &engine.fonts.body,
                        18.0 + slide_dx,
                        cy + 16.0,
                        wf - 36.0,
                        30.0,
                        pal.text_secondary,
                    );
                    cy += 54.0;
                } else {
                    for dev in &sys.bt_devices {
                        let is_active_ready =
                            dev.audio_connected || (!dev.is_audio && dev.connected);
                        let is_stray_acl =
                            dev.is_audio && dev.connected && !dev.audio_connected;
                        let card_h = 56.0;
                            let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, card_h);
                            if card.y + card.h >= clip_top && card.y <= clip_bottom {
                                let id_row = QsControlId::BtDeviceRow(dev.address);
                                let id_act = QsControlId::BtDeviceAction(dev.address);
                                let id_drop = QsControlId::BtDeviceDrop(dev.address);
                                let row_hov = self.ui.ctrl_state(&id_row) != ControlVisualState::Rest
                                    || self.ui.ctrl_state(&id_act) != ControlVisualState::Rest
                                    || self.ui.ctrl_state(&id_drop) != ControlVisualState::Rest;

                                let row_bg = if is_active_ready {
                                    pal.card_active
                                } else if dev.busy || row_hov {
                                    pal.card_hover
                                } else {
                                    pal.card_bg
                                };
                                fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, row_bg);
                                stroke_round_rect(
                                    dc,
                                    card.x + 0.5,
                                    card.y + 0.5,
                                    card.w - 1.0,
                                    card.h - 1.0,
                                    8.0,
                                    1.0,
                                    if row_hov {
                                        pal.border.with_alpha((pal.border.a * 1.9).clamp(0.18, 0.45))
                                    } else {
                                        pal.border
                                    },
                                );
                                if is_active_ready {
                                    fill_round_rect(
                                        dc,
                                        card.x + 3.0,
                                        card.y + (card.h - 20.0) * 0.5,
                                        3.0,
                                        20.0,
                                        1.5,
                                        pal.accent,
                                    );
                                }
                                Self::push_clipped_hit(
                                    &mut self.ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    id_row,
                                    card,
                                    None,
                                    false,
                                );

                                let g = bluetooth_device_glyph(dev.device_class, dev.is_audio);
                                let icon_col =
                                    if is_active_ready || (dev.busy && dev.busy_connecting) {
                                        pal.accent
                                    } else {
                                        pal.text_primary
                                    };
                                draw_text(
                                    dc,
                                    g,
                                    &engine.fonts.icon_md,
                                    card.x + 10.0,
                                    card.y + (card.h - 30.0) * 0.5,
                                    28.0,
                                    30.0,
                                    icon_col,
                                );

                                let right_reserve = if dev.busy {
                                    96.0
                                } else if is_stray_acl {
                                    118.0
                                } else {
                                    90.0
                                };
                                let text_w = (card.w - 44.0 - right_reserve).max(70.0);
                                draw_text(
                                    dc,
                                    &dev.name,
                                    &engine.fonts.body_bold,
                                    card.x + 42.0,
                                    card.y + 7.0,
                                    text_w,
                                    20.0,
                                    pal.text_primary,
                                );

                                let status_str = if dev.busy {
                                    if dev.busy_connecting {
                                        s.connecting
                                    } else {
                                        s.disconnecting
                                    }
                                } else if dev.is_audio {
                                    if dev.has_music && dev.has_voice {
                                        s.bt_connected_voice_music
                                    } else if dev.has_music {
                                        s.bt_connected_music
                                    } else if dev.has_voice {
                                        s.bt_connected_voice
                                    } else if dev.connected {
                                        s.bt_connected_no_audio
                                    } else {
                                        s.paired
                                    }
                                } else if dev.connected {
                                    s.connected
                                } else {
                                    s.paired
                                };
                                let mut meta = status_str.to_string();
                                if let Some(bat) = dev.battery {
                                    meta.push_str(&format!(" · {bat}%"));
                                }
                                let meta_col = if dev.busy || is_active_ready {
                                    pal.accent
                                } else if is_stray_acl {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                };
                                draw_text(
                                    dc,
                                    &meta,
                                    &engine.fonts.caption,
                                    card.x + 42.0,
                                    card.y + 29.0,
                                    text_w,
                                    16.0,
                                    meta_col,
                                );

                                let cy_btn = card.y + (card.h - 28.0) * 0.5;
                                if dev.busy {
                                    let r_busy =
                                        HitRect::new(card.x + card.w - 86.0, cy_btn, 76.0, 28.0);
                                    fill_round_rect(
                                        dc,
                                        r_busy.x,
                                        r_busy.y,
                                        r_busy.w,
                                        r_busy.h,
                                        4.0,
                                        pal.pill_bg,
                                    );
                                    draw_spinner_ring(
                                        engine,
                                        dc,
                                        r_busy.x + r_busy.w * 0.5,
                                        r_busy.y + r_busy.h * 0.5,
                                        7.5,
                                        2.0,
                                        anim_phase,
                                        pal.accent,
                                    );
                                } else if is_stray_acl {
                                    let r_conn =
                                        HitRect::new(card.x + card.w - 110.0, cy_btn, 72.0, 28.0);
                                    let st_act = self.ui.ctrl_state(&id_act);
                                    let conn_bg = match st_act {
                                        ControlVisualState::Hover => {
                                            Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.12)
                                        }
                                        ControlVisualState::Pressed => {
                                            Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.12)
                                        }
                                        _ => pal.accent,
                                    };
                                    fill_round_rect(
                                        dc,
                                        r_conn.x,
                                        r_conn.y,
                                        r_conn.w,
                                        r_conn.h,
                                        4.0,
                                        conn_bg,
                                    );
                                    draw_text(
                                        dc,
                                        s.bt_connect_audio,
                                        &engine.fonts.caption_bold,
                                        r_conn.x,
                                        r_conn.y,
                                        r_conn.w,
                                        r_conn.h,
                                        pal.accent_text,
                                    );
                                    Self::push_clipped_hit(
                                        &mut self.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_act,
                                        r_conn,
                                        Some(QsAction::ToggleBtDevice(dev.address, true)),
                                        false,
                                    );

                                    let r_drop =
                                        HitRect::new(card.x + card.w - 34.0, cy_btn, 26.0, 28.0);
                                    let st_drop = self.ui.ctrl_state(&id_drop);
                                    Self::draw_btn(dc, r_drop, 4.0, &pal, st_drop);
                                    draw_text(
                                        dc,
                                        "\u{E711}",
                                        &engine.fonts.icon_xs,
                                        r_drop.x,
                                        r_drop.y,
                                        r_drop.w,
                                        r_drop.h,
                                        pal.text_secondary,
                                    );
                                    Self::push_clipped_hit(
                                        &mut self.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_drop,
                                        r_drop,
                                        Some(QsAction::ToggleBtDevice(dev.address, false)),
                                        false,
                                    );
                                } else if dev.is_audio {
                                    let r_act =
                                        HitRect::new(card.x + card.w - 84.0, cy_btn, 74.0, 28.0);
                                    let st_act = self.ui.ctrl_state(&id_act);
                                    Self::draw_btn(dc, r_act, 4.0, &pal, st_act);
                                    let lbl = if dev.audio_connected {
                                        s.bt_disconnect_full
                                    } else {
                                        s.connect
                                    };
                                    let fg_btn = if dev.audio_connected {
                                        pal.text_primary
                                    } else {
                                        pal.accent
                                    };
                                    draw_text(
                                        dc,
                                        lbl,
                                        &engine.fonts.caption_bold,
                                        r_act.x,
                                        r_act.y,
                                        r_act.w,
                                        r_act.h,
                                        fg_btn,
                                    );
                                    Self::push_clipped_hit(
                                        &mut self.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_act,
                                        r_act,
                                        Some(QsAction::ToggleBtDevice(
                                            dev.address,
                                            !dev.audio_connected,
                                        )),
                                        false,
                                    );
                                } else if dev.connected {
                                    let r_act =
                                        HitRect::new(card.x + card.w - 76.0, cy_btn, 66.0, 28.0);
                                    let st_act = self.ui.ctrl_state(&id_act);
                                    Self::draw_btn(dc, r_act, 4.0, &pal, st_act);
                                    draw_text(
                                        dc,
                                        s.disconnect,
                                        &engine.fonts.caption_bold,
                                        r_act.x,
                                        r_act.y,
                                        r_act.w,
                                        r_act.h,
                                        pal.text_primary,
                                    );
                                    Self::push_clipped_hit(
                                        &mut self.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_act,
                                        r_act,
                                        Some(QsAction::ToggleBtDevice(dev.address, false)),
                                        false,
                                    );
                                }
                            }
                            cy += card_h + 6.0;
                        }
                    }

                self.content_h = (cy - start_y).max(0.0);
                self.scroll_y = self
                    .scroll_y
                    .clamp(0.0, (self.content_h - view_h).max(0.0));
                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(dc, wf, clip_top, view_h, self.scroll_y, self.content_h, &pal);

                let fy = hf - 42.0;
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let id_more = QsControlId::BtMoreSettings;
                let st_more = self.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 64.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.open_bt_settings,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 12.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                self.ui.push_hit(id_more, r_more, Some(QsAction::OpenWinBtSettings), false);

                let id_scan = QsControlId::BtRefresh;
                let st_scan = self.ui.ctrl_state(&id_scan);
                let r_scan = HitRect::new(wf - 44.0 + slide_dx, fy + 6.0, 30.0, 30.0);
                Self::draw_subtle_btn(dc, r_scan, 4.0, &pal, st_scan);
                let rot_deg = if sys.bt_scanning {
                    (anim_phase * 390.0) % 360.0
                } else {
                    0.0
                };
                draw_rotating_text(
                    dc,
                    "\u{E72C}",
                    &engine.fonts.icon_md,
                    r_scan.x,
                    r_scan.y,
                    r_scan.w,
                    r_scan.h,
                    rot_deg,
                    if sys.bt_scanning {
                        pal.accent
                    } else {
                        pal.text_primary
                    },
                );
                self.ui.push_hit(id_scan, r_scan, Some(QsAction::RefreshBt), false);
            }

            QsPage::Audio => {
                let id_back = QsControlId::SubBack;
                let st_back = self.ui.ctrl_state(&id_back);
                let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
                Self::draw_subtle_btn(dc, r_back, 4.0, &pal, st_back);
                draw_text(
                    dc,
                    "\u{E72B}",
                    &engine.fonts.icon_md,
                    r_back.x,
                    r_back.y,
                    r_back.w,
                    r_back.h,
                    pal.text_primary,
                );
                self.ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);
                let header_clipped = slide_dx.abs() > 0.01;
                if header_clipped {
                    unsafe {
                        dc.dc.PushAxisAlignedClip(
                            &D2D_RECT_F {
                                left: 48.0,
                                top: (y - 6.0).max(0.0),
                                right: wf - 8.0,
                                bottom: y + 34.0,
                            },
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                }
                draw_text(
                    dc,
                    s.audio_outputs_title,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    wf - 80.0,
                    30.0,
                    pal.text_primary,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                if sys.bt_devices.iter().any(|d| d.is_audio && d.busy) {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                // Segmented category tabs: Output / Input / App Mixer
                let zh = lang == Lang::ZhCn;
                let tab_outer = HitRect::new(14.0 + slide_dx, y + 2.0, wf - 28.0, 32.0);
                let tab_pad = 3.0f32;
                let tab_w = (tab_outer.w - tab_pad * 2.0) / 3.0;
                let active_idx = match self.audio_tab {
                    AudioSubTab::Output => 0usize,
                    AudioSubTab::Input => 1usize,
                    AudioSubTab::Apps => 2usize,
                };
                let tab_defs = [
                    (AudioSubTab::Output, if zh { "输出" } else { "Output" }),
                    (AudioSubTab::Input, if zh { "输入" } else { "Input" }),
                    (
                        AudioSubTab::Apps,
                        if zh { "应用混音" } else { "Apps" },
                    ),
                ];
                let hovered_seg = (0..3).find_map(|ti| {
                    let st = self.ui.ctrl_state(&QsControlId::AudioTab(ti as u8));
                    (ti != active_idx && st != ControlVisualState::Rest).then(|| {
                        HitRect::new(
                            tab_outer.x + tab_pad + ti as f32 * tab_w,
                            tab_outer.y + tab_pad,
                            tab_w,
                            tab_outer.h - tab_pad * 2.0,
                        )
                    })
                });
                crate::flyouts::ui::draw_segmented_track(
                    dc.dc,
                    tab_outer,
                    tab_outer.x + tab_pad + active_idx as f32 * tab_w,
                    tab_w,
                    hovered_seg,
                    &pal,
                    dark,
                );
                for (ti, (tab_val, tab_lbl)) in tab_defs.into_iter().enumerate() {
                    let seg_r = HitRect::new(
                        tab_outer.x + tab_pad + ti as f32 * tab_w,
                        tab_outer.y + tab_pad,
                        tab_w,
                        tab_outer.h - tab_pad * 2.0,
                    );
                    let active = ti == active_idx;
                    let disp_lbl = if tab_val == AudioSubTab::Apps && !sys.app_sessions.is_empty() {
                        if zh {
                            format!("应用 ({})", sys.app_sessions.len())
                        } else {
                            format!("Apps ({})", sys.app_sessions.len())
                        }
                    } else {
                        tab_lbl.to_string()
                    };
                    crate::flyouts::ui::draw_segmented_tab_label(
                        dc.dc,
                        engine,
                        seg_r,
                        &disp_lbl,
                        active,
                        &pal,
                    );
                    self.ui.push_hit(
                        QsControlId::AudioTab(ti as u8),
                        seg_r,
                        Some(QsAction::SetAudioTab(tab_val)),
                        false,
                    );
                }
                y += 38.0;

                if sys.peripherals_scanning {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                let clip_top = y + 2.0;
                let clip_bottom = hf - 46.0;
                let view_h = (clip_bottom - clip_top).max(1.0);
                self.view_h = view_h;

                let has_inputs = !sys.audio_inputs.is_empty() || sys.input_available;
                let saved_sec_h = 40.0
                    + if self.saved_audio_expanded {
                        if sys.saved_app_audio.is_empty() {
                            36.0
                        } else {
                            sys.saved_app_audio.len() as f32 * 56.0
                        }
                    } else {
                        0.0
                    };
                let pre_audio_h = match self.audio_tab {
                    AudioSubTab::Output => {
                        56.0 + if sys.audio_outputs.is_empty() {
                            36.0
                        } else {
                            sys.audio_outputs.len() as f32 * 44.0
                        }
                    }
                    AudioSubTab::Input => {
                        if has_inputs {
                            56.0 + sys.audio_inputs.len() as f32 * 44.0
                        } else {
                            64.0
                        }
                    }
                    AudioSubTab::Apps => {
                        (if sys.app_sessions.is_empty() {
                            36.0
                        } else {
                            sys.app_sessions.len() as f32 * 56.0
                        }) + saved_sec_h
                    }
                };
                self.content_h = pre_audio_h;
                self.scroll_y = self
                    .scroll_y
                    .clamp(0.0, (self.content_h - view_h).max(0.0));

                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 8.0,
                            top: clip_top,
                            right: wf - 8.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }

                let mut cy = clip_top - self.scroll_y;
                let start_y = cy;

                if self.audio_tab == AudioSubTab::Output {
                    // Master Volume card directly above output devices
                    {
                        let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 50.0);
                        if card.y + card.h >= clip_top && card.y <= clip_bottom {
                            fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                            stroke_round_rect(
                                dc,
                                card.x + 0.5,
                                card.y + 0.5,
                                card.w - 1.0,
                                card.h - 1.0,
                                8.0,
                                1.0,
                                pal.border,
                            );
                            fill_round_rect(
                                dc,
                                card.x + 3.0,
                                card.y + 13.0,
                                3.0,
                                24.0,
                                1.5,
                                if sys.master_muted {
                                    pal.text_secondary.with_alpha(0.5)
                                } else {
                                    pal.accent
                                },
                            );

                            let default_dev_name = sys
                                .audio_outputs
                                .iter()
                                .find(|d| d.is_default)
                                .map(|d| d.name.as_str())
                                .unwrap_or("");
                            let master_title = if default_dev_name.is_empty() {
                                s.audio_master_volume.to_string()
                            } else {
                                format!("{} · {}", s.audio_master_volume, default_dev_name)
                            };
                            draw_text(
                                dc,
                                "\u{E7F3}",
                                &engine.fonts.icon_md,
                                card.x + 8.0,
                                card.y + 11.0,
                                24.0,
                                28.0,
                                if sys.master_muted {
                                    pal.text_secondary
                                } else {
                                    pal.accent
                                },
                            );
                            draw_text(
                                dc,
                                &master_title,
                                &engine.fonts.caption,
                                card.x + 37.0,
                                card.y + 4.0,
                                (card.w - 47.0).max(40.0),
                                16.0,
                                pal.text_primary,
                            );

                            let id_mm = QsControlId::AudioSubMasterMute;
                            let st_mm = self.ui.ctrl_state(&id_mm);
                            let r_mm = HitRect::new(card.x + 35.0, card.y + 21.0, 24.0, 24.0);
                            Self::draw_subtle_btn(dc, r_mm, 4.0, &pal, st_mm);
                            draw_text(
                                dc,
                                crate::render::volume_level_glyph(sys.master_volume, sys.master_muted),
                                &engine.fonts.icon_sm,
                                r_mm.x,
                                r_mm.y,
                                r_mm.w,
                                r_mm.h,
                                pal.text_primary,
                            );
                            Self::push_clipped_hit(
                                &mut self.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_mm,
                                r_mm,
                                Some(QsAction::ToggleMute),
                                false,
                            );

                            let id_msl = QsControlId::AudioSubMasterVolSlider;
                            let st_msl = self.ui.ctrl_state(&id_msl);
                            let r_msl = HitRect::new(card.x + 62.0, card.y + 21.0, card.w - 108.0, 24.0);
                            let raw_mf = if sys.master_muted {
                                0.0
                            } else {
                                sys.master_volume
                            };
                            let mf = Self::resolve_slider_frac(
                                &self.active_slider,
                                &self.ui.dragging_slider_id,
                                self.drag_settle_until,
                                &QsAction::SetMasterVol,
                                raw_mf,
                            );
                            draw_fluent_slider(dc, r_msl.x, r_msl.y, r_msl.w, r_msl.h, mf, &pal, st_msl);
                            Self::push_clipped_hit(
                                &mut self.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_msl,
                                r_msl,
                                Some(QsAction::SetMasterVol),
                                true,
                            );

                            let m_pct = format!("{}%", (mf * 100.0).round() as i32);
                            let m_pct_col = if matches!(
                                st_msl,
                                ControlVisualState::Dragging | ControlVisualState::Pressed
                            ) {
                                pal.accent
                            } else {
                                pal.text_secondary
                            };
                            draw_text(
                                dc,
                                &m_pct,
                                &engine.fonts.value_right,
                                card.x + card.w - 44.0,
                                card.y + 23.0,
                                36.0,
                                20.0,
                                m_pct_col,
                            );
                        }
                        cy += 56.0;
                    }

                    for ep in &sys.audio_outputs {
                        let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 38.0);
                        if card.y + card.h >= clip_top && card.y <= clip_bottom {
                            let id_ep = QsControlId::AudioOutput(ep.id.clone());
                            let st_ep = self.ui.ctrl_state(&id_ep);
                            let row_hov = st_ep != ControlVisualState::Rest;
                            let (bg, bd) = if ep.is_default {
                                crate::flyouts::ui::selection_surface(&pal, dark, row_hov)
                            } else {
                                (
                                    crate::flyouts::ui::card_fill(
                                        &pal,
                                        dark,
                                        st_ep == ControlVisualState::Hover,
                                        st_ep == ControlVisualState::Pressed,
                                    ),
                                    crate::flyouts::ui::card_border(&pal, dark, row_hov),
                                )
                            };
                            fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, bg);
                            stroke_round_rect(
                                dc,
                                card.x + 0.5,
                                card.y + 0.5,
                                card.w - 1.0,
                                card.h - 1.0,
                                8.0,
                                1.0,
                                bd,
                            );
                            if ep.is_default {
                                fill_round_rect(
                                    dc,
                                    card.x + 3.0,
                                    card.y + 10.0,
                                    3.0,
                                    18.0,
                                    1.5,
                                    pal.accent,
                                );
                            }
                            let dev_glyph = audio_device_glyph(&ep.name);
                            draw_text(
                                dc,
                                dev_glyph,
                                &engine.fonts.icon_md,
                                card.x + 10.0,
                                card.y + 3.0,
                                26.0,
                                32.0,
                                if ep.is_default {
                                    pal.accent
                                } else {
                                    pal.text_secondary
                                },
                            );
                            draw_text_clipped(
                                dc.dc,
                                &ep.name,
                                &engine.fonts.body,
                                card.x + 40.0,
                                card.y + 8.0,
                                card.w - 72.0,
                                22.0,
                                pal.text_primary,
                            );
                            if ep.is_default {
                                draw_text(
                                    dc,
                                    "\u{E73E}",
                                    &engine.fonts.icon_sm,
                                    card.x + card.w - 28.0,
                                    card.y + 3.0,
                                    22.0,
                                    32.0,
                                    pal.accent,
                                );
                            }
                            Self::push_clipped_hit(
                                &mut self.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_ep,
                                card,
                                Some(QsAction::SetDefaultAudio(ep.id.clone(), false)),
                                false,
                            );
                        }
                        cy += 44.0;
                    }
                } else if self.audio_tab == AudioSubTab::Apps {

                if sys.app_sessions.is_empty() {
                    if cy + 26.0 >= clip_top && cy <= clip_bottom {
                        draw_text(
                            dc,
                            s.no_active_sessions,
                            &engine.fonts.body,
                            18.0 + slide_dx,
                            cy + 6.0,
                            wf - 36.0,
                            26.0,
                            pal.text_secondary,
                        );
                    }
                    cy += 36.0;
                } else {
                    for sess in &sys.app_sessions {
                        let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 50.0);
                        if card.y + card.h >= clip_top && card.y <= clip_bottom {
                            let (ep_vol, ep_muted) = if sess.is_default_device {
                                (sys.master_volume, sys.master_muted)
                            } else {
                                (sess.device_volume, sess.device_muted)
                            };
                            let (raw_vf, icon_muted, silenced_by_master) =
                                crate::services::audio::resolve_app_mixer_display(
                                    sess.volume,
                                    sess.muted,
                                    ep_vol,
                                    ep_muted,
                                );

                            fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                            stroke_round_rect(
                                dc,
                                card.x + 0.5,
                                card.y + 0.5,
                                card.w - 1.0,
                                card.h - 1.0,
                                8.0,
                                1.0,
                                pal.border,
                            );

                            let icon_key = if !sess.exe_path.is_empty() {
                                sess.exe_path.as_str()
                            } else {
                                sess.id.as_str()
                            };
                            if let Some(bmp) = self.icons.get_or_extract(dc.dc, icon_key, &sess.exe_path, 0) {
                                draw_bitmap(
                                    dc.dc,
                                    &bmp,
                                    D2D_RECT_F {
                                        left: card.x + 8.0,
                                        top: card.y + 14.0,
                                        right: card.x + 30.0,
                                        bottom: card.y + 36.0,
                                    },
                                );
                            } else {
                                draw_text(
                                    dc,
                                    "\u{E767}",
                                    &engine.fonts.icon_md,
                                    card.x + 6.0,
                                    card.y + 11.0,
                                    26.0,
                                    28.0,
                                    pal.text_secondary,
                                );
                            }

                            let name_x = if sess.is_active {
                                fill_round_rect(
                                    dc,
                                    card.x + 37.0,
                                    card.y + 10.0,
                                    5.0,
                                    5.0,
                                    2.5,
                                    if icon_muted {
                                        pal.text_secondary.with_alpha(0.5)
                                    } else {
                                        pal.accent
                                    },
                                );
                                card.x + 46.0
                            } else {
                                card.x + 37.0
                            };
                            let mut label = sess.name.clone();
                            if !sess.is_default_device && !sess.device_name.is_empty() {
                                label.push_str(" · ");
                                label.push_str(&sess.device_name);
                            }
                            if silenced_by_master {
                                label.push_str(" · ");
                                label.push_str(s.audio_muted_by_master);
                            }
                            let name_w = (card.x + card.w - 10.0 - name_x).max(40.0);
                            draw_text(
                                dc,
                                &label,
                                &engine.fonts.caption,
                                name_x,
                                card.y + 4.0,
                                name_w,
                                16.0,
                                if silenced_by_master {
                                    pal.text_secondary
                                } else {
                                    pal.text_primary
                                },
                            );

                            let id_m = QsControlId::AppMute(sess.id.clone());
                            let st_m = self.ui.ctrl_state(&id_m);
                            let r_m = HitRect::new(card.x + 35.0, card.y + 21.0, 24.0, 24.0);
                            Self::draw_subtle_btn(dc, r_m, 4.0, &pal, st_m);
                            draw_text(
                                dc,
                                if icon_muted { "\u{E74F}" } else { "\u{E767}" },
                                &engine.fonts.icon_sm,
                                r_m.x,
                                r_m.y,
                                r_m.w,
                                r_m.h,
                                if silenced_by_master {
                                    pal.text_secondary
                                } else {
                                    pal.text_primary
                                },
                            );
                            Self::push_clipped_hit(
                                &mut self.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_m,
                                r_m,
                                Some(QsAction::ToggleAppMute(sess.id.clone())),
                                false,
                            );

                            let id_sl = QsControlId::AppVolSlider(sess.id.clone());
                            let st_sl = self.ui.ctrl_state(&id_sl);
                            let r_sl = HitRect::new(
                                card.x + 62.0,
                                card.y + 21.0,
                                card.w - 108.0,
                                24.0,
                            );
                            let app_act = QsAction::SetAppVol(sess.id.clone());
                            let vf = Self::resolve_slider_frac(
                                &self.active_slider,
                                &self.ui.dragging_slider_id,
                                self.drag_settle_until,
                                &app_act,
                                raw_vf,
                            );
                            let mut sl_pal = pal;
                            if silenced_by_master {
                                sl_pal.accent = pal.text_secondary.with_alpha(0.45);
                            }
                            draw_fluent_slider(dc, r_sl.x, r_sl.y, r_sl.w, r_sl.h, vf, &sl_pal, st_sl);
                            Self::push_clipped_hit(
                                &mut self.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_sl,
                                r_sl,
                                Some(app_act),
                                true,
                            );

                            let pct = format!("{}%", (vf * 100.0).round() as i32);
                            let pct_col = if silenced_by_master {
                                pal.text_secondary.with_alpha(0.75)
                            } else if matches!(
                                st_sl,
                                ControlVisualState::Dragging | ControlVisualState::Pressed
                            ) {
                                pal.accent
                            } else {
                                pal.text_secondary
                            };
                            draw_text(
                                dc,
                                &pct,
                                &engine.fonts.value_right,
                                card.x + card.w - 44.0,
                                card.y + 23.0,
                                36.0,
                                20.0,
                                pct_col,
                            );
                        }
                        cy += 56.0;
                    }
                }

                // Default-collapsed section for previously adjusted (currently inactive) apps
                {
                    let zh = lang == Lang::ZhCn;
                    let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 34.0);
                    if card.y + card.h >= clip_top && card.y <= clip_bottom {
                        let id_tog = QsControlId::SavedAppAudioToggle;
                        let st_tog = self.ui.ctrl_state(&id_tog);
                        let bg = if st_tog == ControlVisualState::Pressed {
                            pal.card_active
                        } else if st_tog == ControlVisualState::Hover {
                            pal.card_hover
                        } else {
                            pal.card_bg
                        };
                        fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, bg);
                        stroke_round_rect(
                            dc,
                            card.x + 0.5,
                            card.y + 0.5,
                            card.w - 1.0,
                            card.h - 1.0,
                            8.0,
                            1.0,
                            if st_tog != ControlVisualState::Rest {
                                pal.border.with_alpha((pal.border.a * 1.9).clamp(0.18, 0.45))
                            } else {
                                pal.border
                            },
                        );
                        draw_text(
                            dc,
                            "\u{E81C}",
                            &engine.fonts.icon_sm,
                            card.x + 10.0,
                            card.y + 1.0,
                            20.0,
                            32.0,
                            pal.text_secondary,
                        );
                        let hdr_title = if zh {
                            "已调整应用（未占用）"
                        } else {
                            "Adjusted apps (inactive)"
                        };
                        draw_text(
                            dc,
                            hdr_title,
                            &engine.fonts.body,
                            card.x + 34.0,
                            card.y,
                            (card.w - 98.0).max(60.0),
                            card.h,
                            pal.text_primary,
                        );
                        let count_txt = format!("{}", sys.saved_app_audio.len());
                        let badge_w = if count_txt.len() >= 2 { 28.0 } else { 22.0 };
                        let badge = HitRect::new(card.x + card.w - 30.0 - badge_w, card.y + 8.0, badge_w, 18.0);
                        let has_pending = sys.saved_app_audio.iter().any(|e| e.pending_apply);
                        fill_round_rect(dc, badge.x, badge.y, badge.w, badge.h, 9.0, pal.pill_bg);
                        if has_pending {
                            stroke_round_rect(
                                dc,
                                badge.x + 0.5,
                                badge.y + 0.5,
                                badge.w - 1.0,
                                badge.h - 1.0,
                                9.0,
                                1.0,
                                pal.accent.with_alpha(0.65),
                            );
                        }
                        draw_text(
                            dc,
                            &count_txt,
                            &engine.fonts.caption_center,
                            badge.x,
                            badge.y,
                            badge.w,
                            badge.h,
                            if has_pending { pal.accent } else { pal.text_secondary },
                        );
                        dc.draw_animated_chevron(
                            card.x + card.w - 16.0,
                            card.y + card.h * 0.5,
                            8.5,
                            1.3,
                            self.saved_audio_spring.value * 180.0,
                            pal.text_secondary,
                        );
                        Self::push_clipped_hit(
                            &mut self.ui.hits,
                            clip_top,
                            clip_bottom,
                            id_tog,
                            card,
                            Some(QsAction::ToggleSavedAppAudio),
                            false,
                        );
                    }
                    cy += 40.0;

                    if self.saved_audio_expanded {
                        if sys.saved_app_audio.is_empty() {
                            if cy + 26.0 >= clip_top && cy <= clip_bottom {
                                draw_text(
                                    dc,
                                    if zh {
                                        "暂无未占用的已调整应用"
                                    } else {
                                        "No inactive adjusted apps yet"
                                    },
                                    &engine.fonts.caption,
                                    18.0 + slide_dx,
                                    cy + 6.0,
                                    wf - 36.0,
                                    24.0,
                                    pal.text_secondary,
                                );
                            }
                            cy += 36.0;
                        } else {
                            for saved in &sys.saved_app_audio {
                                let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 50.0);
                                if card.y + card.h >= clip_top && card.y <= clip_bottom {
                                    fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                                    stroke_round_rect(
                                        dc,
                                        card.x + 0.5,
                                        card.y + 0.5,
                                        card.w - 1.0,
                                        card.h - 1.0,
                                        8.0,
                                        1.0,
                                        pal.border,
                                    );

                                    if let Some(bmp) = self.icons.get_or_extract(
                                        dc.dc,
                                        &saved.exe_path,
                                        &saved.exe_path,
                                        0,
                                    ) {
                                        draw_bitmap(
                                            dc.dc,
                                            &bmp,
                                            D2D_RECT_F {
                                                left: card.x + 8.0,
                                                top: card.y + 14.0,
                                                right: card.x + 30.0,
                                                bottom: card.y + 36.0,
                                            },
                                        );
                                    } else {
                                        draw_text(
                                            dc,
                                            "\u{E767}",
                                            &engine.fonts.icon_md,
                                            card.x + 6.0,
                                            card.y + 11.0,
                                            26.0,
                                            28.0,
                                            pal.text_secondary,
                                        );
                                    }

                                    let name_x = if saved.pending_apply {
                                        fill_round_rect(
                                            dc,
                                            card.x + 37.0,
                                            card.y + 10.0,
                                            5.0,
                                            5.0,
                                            2.5,
                                            pal.accent,
                                        );
                                        card.x + 46.0
                                    } else {
                                        card.x + 37.0
                                    };
                                    let label = if saved.pending_apply {
                                        if zh {
                                            format!("{} · 待生效", saved.name)
                                        } else {
                                            format!("{} · Pending", saved.name)
                                        }
                                    } else {
                                        saved.name.clone()
                                    };
                                    let name_w = (card.x + card.w - 28.0 - name_x).max(40.0);
                                    draw_text(
                                        dc,
                                        &label,
                                        &engine.fonts.caption,
                                        name_x,
                                        card.y + 4.0,
                                        name_w,
                                        16.0,
                                        pal.text_primary,
                                    );

                                    let id_rm = QsControlId::SavedAppRemove(saved.app_key.clone());
                                    let st_rm = self.ui.ctrl_state(&id_rm);
                                    let r_rm = HitRect::new(card.x + card.w - 24.0, card.y + 2.0, 18.0, 18.0);
                                    Self::draw_subtle_btn(dc, r_rm, 4.0, &pal, st_rm);
                                    draw_text(
                                        dc,
                                        "\u{E711}",
                                        &engine.fonts.icon_xs,
                                        r_rm.x,
                                        r_rm.y,
                                        r_rm.w,
                                        r_rm.h,
                                        if st_rm != ControlVisualState::Rest {
                                            pal.text_primary
                                        } else {
                                            pal.text_secondary
                                        },
                                    );
                                    Self::push_clipped_hit(
                                        &mut self.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_rm,
                                        r_rm,
                                        Some(QsAction::RemoveSavedAppAudio(saved.app_key.clone())),
                                        false,
                                    );

                                    let id_m = QsControlId::SavedAppMute(saved.app_key.clone());
                                    let st_m = self.ui.ctrl_state(&id_m);
                                    let r_m = HitRect::new(card.x + 35.0, card.y + 21.0, 24.0, 24.0);
                                    Self::draw_subtle_btn(dc, r_m, 4.0, &pal, st_m);
                                    draw_text(
                                        dc,
                                        if saved.muted { "\u{E74F}" } else { "\u{E767}" },
                                        &engine.fonts.icon_sm,
                                        r_m.x,
                                        r_m.y,
                                        r_m.w,
                                        r_m.h,
                                        pal.text_primary,
                                    );
                                    Self::push_clipped_hit(
                                        &mut self.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_m,
                                        r_m,
                                        Some(QsAction::ToggleSavedAppMute(saved.app_key.clone())),
                                        false,
                                    );

                                    let id_sl = QsControlId::SavedAppVolSlider(saved.app_key.clone());
                                    let st_sl = self.ui.ctrl_state(&id_sl);
                                    let r_sl = HitRect::new(
                                        card.x + 62.0,
                                        card.y + 21.0,
                                        card.w - 108.0,
                                        24.0,
                                    );
                                    let raw_vf = if saved.muted {
                                        0.0
                                    } else {
                                        saved.volume.clamp(0.0, 1.0)
                                    };
                                    let saved_act = QsAction::SetSavedAppVol(saved.app_key.clone());
                                    let vf = Self::resolve_slider_frac(
                                        &self.active_slider,
                                        &self.ui.dragging_slider_id,
                                        self.drag_settle_until,
                                        &saved_act,
                                        raw_vf,
                                    );
                                    draw_fluent_slider(
                                        dc, r_sl.x, r_sl.y, r_sl.w, r_sl.h, vf, &pal, st_sl,
                                    );
                                    Self::push_clipped_hit(
                                        &mut self.ui.hits,
                                        clip_top,
                                        clip_bottom,
                                        id_sl,
                                        r_sl,
                                        Some(saved_act),
                                        true,
                                    );

                                    let pct = format!("{}%", (vf * 100.0).round() as i32);
                                    let pct_col = if matches!(
                                        st_sl,
                                        ControlVisualState::Dragging | ControlVisualState::Pressed
                                    ) {
                                        pal.accent
                                    } else {
                                        pal.text_secondary
                                    };
                                    draw_text(
                                        dc,
                                        &pct,
                                        &engine.fonts.value_right,
                                        card.x + card.w - 44.0,
                                        card.y + 23.0,
                                        36.0,
                                        20.0,
                                        pct_col,
                                    );
                                }
                                cy += 56.0;
                            }
                        }
                    }
                }

                } else if self.audio_tab == AudioSubTab::Input {
                    if !has_inputs {
                        let empty = if zh {
                            "未检测到可用输入设备"
                        } else {
                            "No microphone / input device found"
                        };
                        draw_text(
                            dc,
                            empty,
                            &engine.fonts.body,
                            18.0 + slide_dx,
                            cy + 12.0,
                            wf - 36.0,
                            28.0,
                            pal.text_secondary,
                        );
                        cy += 44.0;
                    } else {
                        let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 50.0);
                        if card.y + card.h >= clip_top && card.y <= clip_bottom {
                            fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                            stroke_round_rect(
                                dc,
                                card.x + 0.5,
                                card.y + 0.5,
                                card.w - 1.0,
                                card.h - 1.0,
                                8.0,
                                1.0,
                                pal.border,
                            );
                            fill_round_rect(
                                dc,
                                card.x + 3.0,
                                card.y + 13.0,
                                3.0,
                                24.0,
                                1.5,
                                if sys.input_muted {
                                    pal.text_secondary.with_alpha(0.5)
                                } else {
                                    pal.accent
                                },
                            );
                            let default_in_name = sys
                                .audio_inputs
                                .iter()
                                .find(|e| e.is_default)
                                .map(|e| e.name.as_str())
                                .unwrap_or("");
                            let in_title = if default_in_name.is_empty() {
                                if zh { "麦克风音量".to_string() } else { "Microphone volume".to_string() }
                            } else {
                                format!("{} · {}", if zh { "麦克风" } else { "Mic" }, default_in_name)
                            };
                            draw_text(
                                dc,
                                "\u{E720}",
                                &engine.fonts.icon_md,
                                card.x + 6.0,
                                card.y + 11.0,
                                26.0,
                                28.0,
                                if sys.input_muted {
                                    pal.text_secondary
                                } else {
                                    pal.accent
                                },
                            );
                            draw_text(
                                dc,
                                &in_title,
                                &engine.fonts.caption,
                                card.x + 37.0,
                                card.y + 4.0,
                                (card.w - 47.0).max(40.0),
                                16.0,
                                pal.text_primary,
                            );

                            let id_im = QsControlId::InputMute;
                            let st_im = self.ui.ctrl_state(&id_im);
                            let r_im = HitRect::new(card.x + 35.0, card.y + 21.0, 24.0, 24.0);
                            Self::draw_subtle_btn(dc, r_im, 4.0, &pal, st_im);
                            draw_text(
                                dc,
                                if sys.input_muted { "\u{F781}" } else { "\u{E720}" },
                                &engine.fonts.icon_sm,
                                r_im.x,
                                r_im.y,
                                r_im.w,
                                r_im.h,
                                if sys.input_muted { pal.text_secondary } else { pal.text_primary },
                            );
                            Self::push_clipped_hit(
                                &mut self.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_im,
                                r_im,
                                Some(QsAction::ToggleInputMute),
                                false,
                            );

                            let id_isl = QsControlId::InputVolSlider;
                            let st_isl = self.ui.ctrl_state(&id_isl);
                            let r_isl = HitRect::new(card.x + 62.0, card.y + 21.0, card.w - 108.0, 24.0);
                            let raw_if = if sys.input_muted { 0.0 } else { sys.input_volume };
                            let ivf = Self::resolve_slider_frac(
                                &self.active_slider,
                                &self.ui.dragging_slider_id,
                                self.drag_settle_until,
                                &QsAction::SetInputVol,
                                raw_if,
                            );
                            draw_fluent_slider(dc, r_isl.x, r_isl.y, r_isl.w, r_isl.h, ivf, &pal, st_isl);
                            Self::push_clipped_hit(
                                &mut self.ui.hits,
                                clip_top,
                                clip_bottom,
                                id_isl,
                                r_isl,
                                Some(QsAction::SetInputVol),
                                true,
                            );

                            let i_pct = format!("{}%", (ivf * 100.0).round() as i32);
                            let i_pct_col = if matches!(
                                st_isl,
                                ControlVisualState::Dragging | ControlVisualState::Pressed
                            ) {
                                pal.accent
                            } else {
                                pal.text_secondary
                            };
                            draw_text(
                                dc,
                                &i_pct,
                                &engine.fonts.value_right,
                                card.x + card.w - 44.0,
                                card.y + 23.0,
                                36.0,
                                20.0,
                                i_pct_col,
                            );
                        }
                        cy += 56.0;

                        for ep in &sys.audio_inputs {
                            let card = HitRect::new(16.0 + slide_dx, cy, wf - 32.0, 38.0);
                            if card.y + card.h >= clip_top && card.y <= clip_bottom {
                                let id_ep = QsControlId::AudioInput(ep.id.clone());
                                let st_ep = self.ui.ctrl_state(&id_ep);
                                let row_hov = st_ep != ControlVisualState::Rest;
                                let (bg, bd) = if ep.is_default {
                                    crate::flyouts::ui::selection_surface(&pal, dark, row_hov)
                                } else {
                                    (
                                        crate::flyouts::ui::card_fill(
                                            &pal,
                                            dark,
                                            st_ep == ControlVisualState::Hover,
                                            st_ep == ControlVisualState::Pressed,
                                        ),
                                        crate::flyouts::ui::card_border(&pal, dark, row_hov),
                                    )
                                };
                                fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, bg);
                                stroke_round_rect(
                                    dc,
                                    card.x + 0.5,
                                    card.y + 0.5,
                                    card.w - 1.0,
                                    card.h - 1.0,
                                    8.0,
                                    1.0,
                                    bd,
                                );
                                if ep.is_default {
                                    fill_round_rect(
                                        dc,
                                        card.x + 3.0,
                                        card.y + 10.0,
                                        3.0,
                                        18.0,
                                        1.5,
                                        pal.accent,
                                    );
                                }
                                draw_text(
                                    dc,
                                    "\u{E720}",
                                    &engine.fonts.icon_md,
                                    card.x + 10.0,
                                    card.y + 3.0,
                                    26.0,
                                    32.0,
                                    if ep.is_default {
                                        pal.accent
                                    } else {
                                        pal.text_secondary
                                    },
                                );
                                draw_text_clipped(
                                    dc.dc,
                                    &ep.name,
                                    &engine.fonts.body,
                                    card.x + 40.0,
                                    card.y + 8.0,
                                    card.w - 72.0,
                                    22.0,
                                    pal.text_primary,
                                );
                                if ep.is_default {
                                    draw_text(
                                        dc,
                                        "\u{E73E}",
                                        &engine.fonts.icon_sm,
                                        card.x + card.w - 28.0,
                                        card.y + 3.0,
                                        22.0,
                                        32.0,
                                        pal.accent,
                                    );
                                }
                                Self::push_clipped_hit(
                                    &mut self.ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    id_ep,
                                    card,
                                    Some(QsAction::SetDefaultAudio(ep.id.clone(), true)),
                                    false,
                                );
                            }
                            cy += 44.0;
                        }
                    }
                }

                self.content_h = (cy - start_y).max(0.0);
                self.scroll_y = self
                    .scroll_y
                    .clamp(0.0, (self.content_h - view_h).max(0.0));
                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(dc, wf, clip_top, view_h, self.scroll_y, self.content_h, &pal);

                let fy = hf - 42.0;
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let id_more = QsControlId::AudioMoreSettings;
                let st_more = self.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 64.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.audio_more_settings,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 12.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                self.ui.push_hit(
                    id_more,
                    r_more,
                    Some(QsAction::OpenWinUri("ms-settings:apps-volume")),
                    false,
                );

                let id_ref = QsControlId::AudioRefresh;
                let st_ref = self.ui.ctrl_state(&id_ref);
                let r_ref = HitRect::new(wf - 44.0 + slide_dx, fy + 6.0, 30.0, 30.0);
                Self::draw_subtle_btn(dc, r_ref, 4.0, &pal, st_ref);
                draw_text(
                    dc,
                    "\u{E72C}",
                    &engine.fonts.icon_md,
                    r_ref.x,
                    r_ref.y,
                    r_ref.w,
                    r_ref.h,
                    pal.text_primary,
                );
                self.ui.push_hit(id_ref, r_ref, Some(QsAction::RefreshAudio), false);
            }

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

            QsPage::Projection => {
                let id_back = QsControlId::SubBack;
                let st_back = self.ui.ctrl_state(&id_back);
                let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
                Self::draw_subtle_btn(dc, r_back, 4.0, &pal, st_back);
                draw_text(
                    dc,
                    "\u{E72B}",
                    &engine.fonts.icon_md,
                    r_back.x,
                    r_back.y,
                    r_back.w,
                    r_back.h,
                    pal.text_primary,
                );
                self.ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);

                let header_clipped = slide_dx.abs() > 0.01;
                if header_clipped {
                    unsafe {
                        dc.dc.PushAxisAlignedClip(
                            &D2D_RECT_F {
                                left: 48.0,
                                top: (y - 6.0).max(0.0),
                                right: wf - 8.0,
                                bottom: y + 34.0,
                            },
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                }
                draw_text(
                    dc,
                    s.projection,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    220.0,
                    30.0,
                    pal.text_primary,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                if sys.peripherals_scanning {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                let clip_top = y + 2.0;
                let clip_bottom = hf - 46.0;
                let view_h = (clip_bottom - clip_top).max(1.0);
                self.view_h = view_h;

                let modes = [
                    (DisplayTopology::Internal, "\u{E977}", s.proj_internal),
                    (DisplayTopology::Clone, "\u{E8C8}", s.proj_clone),
                    (DisplayTopology::Extend, "\u{E7EA}", s.proj_extend),
                    (DisplayTopology::External, "\u{E7F4}", s.proj_external),
                ];
                self.content_h = modes.len() as f32 * 56.0;
                self.scroll_y = self
                    .scroll_y
                    .clamp(0.0, (self.content_h - view_h).max(0.0));

                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 8.0,
                            top: clip_top,
                            right: wf - 8.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let mut cy = clip_top - self.scroll_y;
                for (i, (topo, glyph, lbl)) in modes.into_iter().enumerate() {
                    let row_r = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 50.0);
                    let active = self.proj_topology == Some(topo);
                    let id_opt = QsControlId::ProjOption(i as u8);
                    let st_opt = self.ui.ctrl_state(&id_opt);
                    if cy + row_r.h >= clip_top && cy <= clip_bottom {
                        let bg = match st_opt {
                            ControlVisualState::Pressed | ControlVisualState::Dragging => pal.card_active,
                            ControlVisualState::Hover => pal.card_hover,
                            _ => {
                                if active {
                                    pal.card_active
                                } else {
                                    pal.card_bg
                                }
                            }
                        };
                        fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 8.0, bg);
                        if active {
                            fill_round_rect(
                                dc,
                                row_r.x + 2.0,
                                row_r.y + 13.0,
                                3.0,
                                24.0,
                                1.5,
                                pal.accent,
                            );
                        } else {
                            stroke_round_rect(
                                dc,
                                row_r.x + 0.5,
                                row_r.y + 0.5,
                                row_r.w - 1.0,
                                row_r.h - 1.0,
                                8.0,
                                1.0,
                                pal.border,
                            );
                        }
                        draw_text(
                            dc,
                            glyph,
                            &engine.fonts.icon_md,
                            row_r.x + 12.0,
                            row_r.y,
                            28.0,
                            row_r.h,
                            if active { pal.accent } else { pal.text_primary },
                        );
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.body_bold,
                            row_r.x + 48.0,
                            row_r.y,
                            row_r.w - 60.0,
                            row_r.h,
                            pal.text_primary,
                        );
                        Self::push_clipped_hit(
                            &mut self.ui.hits,
                            clip_top,
                            clip_bottom,
                            id_opt,
                            row_r,
                            Some(QsAction::SetProjection(topo)),
                            false,
                        );
                    }
                    cy += 56.0;
                }
                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(dc, wf, clip_top, view_h, self.scroll_y, self.content_h, &pal);

                let fy = hf - 42.0;
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let id_more = QsControlId::ProjMoreSettings;
                let st_more = self.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 28.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.proj_more_display,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 16.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                self.ui.push_hit(
                    id_more,
                    r_more,
                    Some(QsAction::OpenWinUri("ms-settings:display")),
                    false,
                );
            }

            QsPage::Accessibility => {
                let id_back = QsControlId::SubBack;
                let st_back = self.ui.ctrl_state(&id_back);
                let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
                Self::draw_subtle_btn(dc, r_back, 4.0, &pal, st_back);
                draw_text(
                    dc,
                    "\u{E72B}",
                    &engine.fonts.icon_md,
                    r_back.x,
                    r_back.y,
                    r_back.w,
                    r_back.h,
                    pal.text_primary,
                );
                self.ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);

                let header_clipped = slide_dx.abs() > 0.01;
                if header_clipped {
                    unsafe {
                        dc.dc.PushAxisAlignedClip(
                            &D2D_RECT_F {
                                left: 48.0,
                                top: (y - 6.0).max(0.0),
                                right: wf - 8.0,
                                bottom: y + 34.0,
                            },
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                }
                draw_text(
                    dc,
                    s.accessibility,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    220.0,
                    30.0,
                    pal.text_primary,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                if sys.peripherals_scanning {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                let clip_top = y + 2.0;
                let clip_bottom = hf - 46.0;
                let view_h = (clip_bottom - clip_top).max(1.0);
                self.view_h = view_h;

                let tools = [
                    ("\u{E721}", s.a11y_magnifier, "magnify.exe"),
                    ("\u{E765}", s.a11y_osk, "osk.exe"),
                    ("\u{E7F6}", s.a11y_narrator, "narrator.exe"),
                    ("\u{E7F0}", s.a11y_live_captions, "LiveCaptions.exe"),
                ];
                self.content_h = tools.len() as f32 * 52.0;
                self.scroll_y = self
                    .scroll_y
                    .clamp(0.0, (self.content_h - view_h).max(0.0));

                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 8.0,
                            top: clip_top,
                            right: wf - 8.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let mut cy = clip_top - self.scroll_y;
                for (i, (glyph, lbl, exe)) in tools.into_iter().enumerate() {
                    let row_r = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 46.0);
                    let id_item = QsControlId::A11yItem(i as u8);
                    let st_item = self.ui.ctrl_state(&id_item);
                    if cy + row_r.h >= clip_top && cy <= clip_bottom {
                        let bg = match st_item {
                            ControlVisualState::Pressed | ControlVisualState::Dragging => pal.card_active,
                            ControlVisualState::Hover => pal.card_hover,
                            _ => pal.card_bg,
                        };
                        fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 8.0, bg);
                        stroke_round_rect(
                            dc,
                            row_r.x + 0.5,
                            row_r.y + 0.5,
                            row_r.w - 1.0,
                            row_r.h - 1.0,
                            8.0,
                            1.0,
                            pal.border,
                        );
                        draw_text(
                            dc,
                            glyph,
                            &engine.fonts.icon_md,
                            row_r.x + 12.0,
                            row_r.y,
                            28.0,
                            row_r.h,
                            pal.text_primary,
                        );
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.body_bold,
                            row_r.x + 48.0,
                            row_r.y,
                            row_r.w - 78.0,
                            row_r.h,
                            pal.text_primary,
                        );
                        draw_text(
                            dc,
                            "\u{E8A7}",
                            &engine.fonts.icon_xs,
                            row_r.x + row_r.w - 26.0,
                            row_r.y,
                            18.0,
                            row_r.h,
                            pal.text_secondary,
                        );
                        Self::push_clipped_hit(
                            &mut self.ui.hits,
                            clip_top,
                            clip_bottom,
                            id_item,
                            row_r,
                            Some(QsAction::LaunchA11y(exe)),
                            false,
                        );
                    }
                    cy += 52.0;
                }
                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(dc, wf, clip_top, view_h, self.scroll_y, self.content_h, &pal);

                let fy = hf - 42.0;
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let id_more = QsControlId::A11yMoreSettings;
                let st_more = self.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 28.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.a11y_more,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 16.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                self.ui.push_hit(
                    id_more,
                    r_more,
                    Some(QsAction::OpenWinUri("ms-settings:easeofaccess")),
                    false,
                );
            }

            QsPage::Peripherals => {
                let id_back = QsControlId::SubBack;
                let st_back = self.ui.ctrl_state(&id_back);
                let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
                Self::draw_subtle_btn(dc, r_back, 4.0, &pal, st_back);
                draw_text(
                    dc,
                    "\u{E72B}",
                    &engine.fonts.icon_md,
                    r_back.x,
                    r_back.y,
                    r_back.w,
                    r_back.h,
                    pal.text_primary,
                );
                self.ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);

                let header_clipped = slide_dx.abs() > 0.01;
                if header_clipped {
                    unsafe {
                        dc.dc.PushAxisAlignedClip(
                            &D2D_RECT_F {
                                left: 48.0,
                                top: (y - 6.0).max(0.0),
                                right: wf - 8.0,
                                bottom: y + 34.0,
                            },
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                }
                let page_title = if lang == Lang::ZhCn {
                    "外设与电量"
                } else {
                    "Devices & Battery"
                };
                draw_text(
                    dc,
                    page_title,
                    &engine.fonts.title_md,
                    52.0 + slide_dx,
                    y - 2.0,
                    240.0,
                    30.0,
                    pal.text_primary,
                );
                if header_clipped {
                    unsafe {
                        dc.dc.PopAxisAlignedClip();
                    }
                }
                y += 38.0;

                if sys.peripherals_scanning {
                    draw_indeterminate_bar(
                        dc,
                        14.0,
                        y - 4.0,
                        wf - 28.0,
                        2.5,
                        anim_phase,
                        pal.accent,
                        pal.pill_bg,
                    );
                }

                let clip_top = y + 2.0;
                let clip_bottom = hf - 46.0;
                let view_h = (clip_bottom - clip_top).max(1.0);
                self.view_h = view_h;

                let sys_card_h = if sys.battery.present { 64.0 } else { 0.0 };
                let list_h = if sys.peripherals.is_empty() {
                    96.0
                } else {
                    sys.peripherals.len() as f32 * 64.0
                };
                self.content_h = sys_card_h + list_h + 6.0;
                self.scroll_y = self
                    .scroll_y
                    .clamp(0.0, (self.content_h - view_h).max(0.0));

                unsafe {
                    dc.dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 8.0,
                            top: clip_top,
                            right: wf - 8.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let mut cy = clip_top - self.scroll_y;
                if sys.battery.present {
                    let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 56.0);
                    if card.y + card.h >= clip_top && card.y <= clip_bottom {
                        fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                        stroke_round_rect(
                            dc,
                            card.x + 0.5,
                            card.y + 0.5,
                            card.w - 1.0,
                            card.h - 1.0,
                            8.0,
                            1.0,
                            pal.border,
                        );
                        let bat_g = crate::render::battery_level_glyph(
                            sys.battery.percent,
                            sys.battery.charging,
                        );
                        draw_text(
                            dc,
                            bat_g,
                            &engine.fonts.icon_md,
                            card.x + 12.0,
                            card.y + (card.h - 28.0) * 0.5,
                            28.0,
                            28.0,
                            pal.accent,
                        );
                        let pc_title = if lang == Lang::ZhCn { "本机电池" } else { "This PC" };
                        let pc_sub = if sys.battery.charging {
                            if lang == Lang::ZhCn { "正在充电 · 接通电源" } else { "Charging · AC power" }
                        } else if sys.battery.ac_online {
                            if lang == Lang::ZhCn { "已接通电源" } else { "Plugged in" }
                        } else if lang == Lang::ZhCn {
                            "正在使用电池"
                        } else {
                            "On battery"
                        };
                        draw_text_clipped(
                            dc.dc,
                            pc_title,
                            &engine.fonts.body_bold,
                            card.x + 44.0,
                            card.y + 8.0,
                            card.w - 122.0,
                            20.0,
                            pal.text_primary,
                        );
                        draw_text_clipped(
                            dc.dc,
                            pc_sub,
                            &engine.fonts.caption,
                            card.x + 44.0,
                            card.y + 29.0,
                            card.w - 122.0,
                            16.0,
                            pal.text_secondary,
                        );
                        let pct_col = if sys.battery.percent <= 20 && !sys.battery.charging {
                            pal.danger
                        } else {
                            pal.text_primary
                        };
                        draw_text(
                            dc,
                            &format!("{}%", sys.battery.percent),
                            &engine.fonts.value_right,
                            card.x + card.w - 68.0,
                            card.y + 11.0,
                            56.0,
                            18.0,
                            pct_col,
                        );
                        let bar_w = 56.0f32;
                        let bar_x = card.x + card.w - 68.0;
                        let bar_y = card.y + 35.0;
                        fill_round_rect(dc, bar_x, bar_y, bar_w, 4.0, 2.0, pal.switch_off);
                        let fill_w = (bar_w * (sys.battery.percent as f32 / 100.0)).max(3.0);
                        fill_round_rect(dc, bar_x, bar_y, fill_w, 4.0, 2.0, pct_col);
                    }
                    cy += 64.0;
                }

                if sys.peripherals.is_empty() {
                    let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 88.0);
                    fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                    stroke_round_rect(
                        dc,
                        card.x + 0.5,
                        card.y + 0.5,
                        card.w - 1.0,
                        card.h - 1.0,
                        8.0,
                        1.0,
                        pal.border,
                    );
                    let empty_title = if lang == Lang::ZhCn {
                        "未检测到无线外设电量"
                    } else {
                        "No wireless peripheral battery detected"
                    };
                    let empty_sub = if lang == Lang::ZhCn {
                        "已支持蓝牙键鼠/耳机、罗技 Bolt/Unifying/LIGHTSPEED、Xbox 及 DualSense 手柄"
                    } else {
                        "Supports Bluetooth/BLE, Logitech HID++, Xbox & DualSense controllers"
                    };
                    draw_text_clipped(
                        dc.dc,
                        empty_title,
                        &engine.fonts.body_bold,
                        card.x + 14.0,
                        card.y + 14.0,
                        card.w - 28.0,
                        20.0,
                        pal.text_primary,
                    );
                    draw_text(
                        dc,
                        empty_sub,
                        &engine.fonts.caption_wrap,
                        card.x + 14.0,
                        card.y + 38.0,
                        card.w - 28.0,
                        40.0,
                        pal.text_secondary,
                    );
                } else {
                    for dev in &sys.peripherals {
                        let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, 58.0);
                        if card.y + card.h >= clip_top && card.y <= clip_bottom {
                            fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, pal.card_bg);
                            stroke_round_rect(
                                dc,
                                card.x + 0.5,
                                card.y + 0.5,
                                card.w - 1.0,
                                card.h - 1.0,
                                8.0,
                                1.0,
                                pal.border,
                            );
                            let icon_g = match dev.kind {
                                crate::services::PeripheralKind::Mouse => "\u{E962}",
                                crate::services::PeripheralKind::Keyboard => "\u{E765}",
                                crate::services::PeripheralKind::Headset => "\u{E7F6}",
                                crate::services::PeripheralKind::Gamepad => "\u{E7FC}",
                                crate::services::PeripheralKind::Pen => "\u{EDFB}",
                                crate::services::PeripheralKind::Other => "\u{E702}",
                            };
                            let low = dev.battery_percent <= 20 && !dev.charging;
                            let bar_col = if low { pal.danger } else { pal.accent };
                            draw_text(
                                dc,
                                icon_g,
                                &engine.fonts.icon_md,
                                card.x + 12.0,
                                card.y + (card.h - 28.0) * 0.5,
                                28.0,
                                28.0,
                                if low { pal.danger } else { pal.text_primary },
                            );
                            draw_text_clipped(
                                dc.dc,
                                &dev.name,
                                &engine.fonts.body_bold,
                                card.x + 44.0,
                                card.y + 9.0,
                                card.w - 124.0,
                                20.0,
                                pal.text_primary,
                            );
                            let transport_lbl = match dev.transport {
                                crate::services::PeripheralTransport::Bluetooth => {
                                    if lang == Lang::ZhCn { "蓝牙 / BLE" } else { "Bluetooth" }
                                }
                                crate::services::PeripheralTransport::LogitechHidpp => "Logitech HID++",
                                crate::services::PeripheralTransport::XInput => "Xbox Wireless",
                                crate::services::PeripheralTransport::PlayStationHid => "PlayStation HID",
                            };
                            let sub_txt = if dev.charging {
                                if lang == Lang::ZhCn {
                                    format!("{transport_lbl} · 充电中")
                                } else {
                                    format!("{transport_lbl} · Charging")
                                }
                            } else if low {
                                if lang == Lang::ZhCn {
                                    format!("{transport_lbl} · 电量低")
                                } else {
                                    format!("{transport_lbl} · Low battery")
                                }
                            } else {
                                transport_lbl.to_string()
                            };
                            draw_text_clipped(
                                dc.dc,
                                &sub_txt,
                                &engine.fonts.caption,
                                card.x + 44.0,
                                card.y + 30.0,
                                card.w - 124.0,
                                16.0,
                                if low { pal.danger } else { pal.text_secondary },
                            );

                            let pct_str = if dev.charging {
                                format!("⚡ {}%", dev.battery_percent)
                            } else {
                                format!("{}%", dev.battery_percent)
                            };
                            draw_text(
                                dc,
                                &pct_str,
                                &engine.fonts.value_right,
                                card.x + card.w - 72.0,
                                card.y + 11.0,
                                60.0,
                                18.0,
                                if low { pal.danger } else { pal.text_primary },
                            );
                            let bar_w = 56.0f32;
                            let bar_x = card.x + card.w - 68.0;
                            let bar_y = card.y + 36.0;
                            fill_round_rect(dc, bar_x, bar_y, bar_w, 4.0, 2.0, pal.switch_off);
                            let fill_w = (bar_w * (dev.battery_percent as f32 / 100.0)).max(3.0);
                            fill_round_rect(dc, bar_x, bar_y, fill_w, 4.0, 2.0, bar_col);
                        }
                        cy += 64.0;
                    }
                }

                unsafe {
                    dc.dc.PopAxisAlignedClip();
                }
                Self::draw_scrollbar(dc, wf, clip_top, view_h, self.scroll_y, self.content_h, &pal);

                let fy = hf - 42.0;
                fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
                let id_more = QsControlId::PeripheralsMoreSettings;
                let st_more = self.ui.ctrl_state(&id_more);
                let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 64.0, 30.0);
                Self::draw_subtle_btn(dc, r_more, 4.0, &pal, st_more);
                draw_text(
                    dc,
                    s.open_bt_settings,
                    &engine.fonts.body,
                    r_more.x + 8.0,
                    r_more.y,
                    r_more.w - 12.0,
                    r_more.h,
                    pal.text_primary.with_alpha(0.88),
                );
                self.ui.push_hit(id_more, r_more, Some(QsAction::OpenWinBtSettings), false);

                let id_scan = QsControlId::PeripheralsRefresh;
                let st_scan = self.ui.ctrl_state(&id_scan);
                let r_scan = HitRect::new(wf - 44.0 + slide_dx, fy + 6.0, 30.0, 30.0);
                Self::draw_subtle_btn(dc, r_scan, 4.0, &pal, st_scan);
                let rot_deg = if sys.peripherals_scanning {
                    (anim_phase * 390.0) % 360.0
                } else {
                    0.0
                };
                draw_rotating_text(
                    dc,
                    "\u{E72C}",
                    &engine.fonts.icon_md,
                    r_scan.x,
                    r_scan.y,
                    r_scan.w,
                    r_scan.h,
                    rot_deg,
                    if sys.peripherals_scanning {
                        pal.accent
                    } else {
                        pal.text_primary
                    },
                );
                self.ui.push_hit(id_scan, r_scan, Some(QsAction::RefreshPeripherals), false);
            }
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

    fn push_clipped_hit(
        hits: &mut Vec<HitItem>,
        clip_top: f32,
        clip_bottom: f32,
        id: QsControlId,
        rect: HitRect,
        action: Option<QsAction>,
        is_slider: bool,
    ) {
        let y0 = rect.y.max(clip_top);
        let y1 = (rect.y + rect.h).min(clip_bottom);
        if y1 > y0 {
            hits.push(HitItem {
                id,
                rect: HitRect::new(rect.x, y0, rect.w, y1 - y0),
                action,
                is_slider,
            });
        }
    }

    fn draw_scrollbar(
        dc: DrawCtx<'_>,
        wf: f32,
        clip_top: f32,
        view_h: f32,
        scroll_y: f32,
        content_h: f32,
        pal: &ThemePalette,
    ) {
        let track_h = view_h - 8.0;
        if content_h > view_h && track_h >= 6.0 {
            let max_s = (content_h - view_h).max(1.0);
            let min_h = 24.0f32.min(track_h);
            let bar_h = ((view_h / content_h) * view_h).clamp(min_h, track_h);
            let bar_y = clip_top + (scroll_y / max_s).clamp(0.0, 1.0) * (view_h - bar_h);
            fill_round_rect(dc, wf - 7.0, bar_y, 3.0, bar_h, 1.5, pal.pill_bg);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_tile_half_overlay(
        dc: DrawCtx<'_>,
        outer_r: HitRect,
        clip_r: HitRect,
        radius: f32,
        active: bool,
        dark: bool,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        let dark_on_accent = pal.accent_text.r < 0.5;
        let overlay = match state {
            ControlVisualState::Rest | ControlVisualState::Disabled => return,
            ControlVisualState::Hover => {
                if active {
                    pal.accent_text.with_alpha(if dark_on_accent { 0.10 } else { 0.14 })
                } else if dark {
                    Rgba::new(255, 255, 255, 0.08)
                } else {
                    Rgba::new(0, 0, 0, 0.05)
                }
            }
            ControlVisualState::Pressed | ControlVisualState::Dragging => {
                if active {
                    if dark_on_accent {
                        pal.accent_text.with_alpha(0.18)
                    } else {
                        Rgba::new(0, 0, 0, 0.16)
                    }
                } else if dark {
                    Rgba::new(255, 255, 255, 0.04)
                } else {
                    Rgba::new(0, 0, 0, 0.09)
                }
            }
        };
        let needs_clip = (clip_r.x - outer_r.x).abs() > 0.01
            || (clip_r.y - outer_r.y).abs() > 0.01
            || (clip_r.w - outer_r.w).abs() > 0.01
            || (clip_r.h - outer_r.h).abs() > 0.01;
        if needs_clip {
            unsafe {
                dc.dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: clip_r.x,
                        top: clip_r.y,
                        right: clip_r.x + clip_r.w,
                        bottom: clip_r.y + clip_r.h,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
        }
        fill_round_rect(dc, outer_r.x, outer_r.y, outer_r.w, outer_r.h, radius, overlay);
        if needs_clip {
            unsafe { dc.dc.PopAxisAlignedClip() };
        }
    }

    fn draw_btn(
        dc: DrawCtx<'_>,
        r: HitRect,
        radius: f32,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        let dark = pal.text_primary.r > 0.5;
        let eff_r = radius.max(crate::flyouts::ui::RADIUS_PILL).min((r.h * 0.5).max(4.0));
        let hov = state == ControlVisualState::Hover;
        let prs = matches!(state, ControlVisualState::Pressed | ControlVisualState::Dragging);
        let bg = if dark {
            Rgba::new(255, 255, 255, if prs { 0.19 } else if hov { 0.14 } else { 0.09 })
        } else {
            Rgba::new(15, 23, 42, if prs { 0.14 } else if hov { 0.095 } else { 0.055 })
        };
        let bd = if dark {
            Rgba::new(255, 255, 255, if hov || prs { 0.20 } else { 0.14 })
        } else {
            Rgba::new(15, 23, 42, if hov || prs { 0.18 } else { 0.12 })
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, eff_r, bg);
        stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, eff_r, 1.0, bd);
    }

    fn draw_subtle_btn(
        dc: DrawCtx<'_>,
        r: HitRect,
        radius: f32,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        let dark = pal.text_primary.r > 0.5;
        let eff_r = radius.max(crate::flyouts::ui::RADIUS_PILL).min((r.h * 0.5).max(4.0));
        let hov = state == ControlVisualState::Hover;
        let prs = matches!(state, ControlVisualState::Pressed | ControlVisualState::Dragging);
        crate::flyouts::ui::draw_ghost_btn_bg(dc.dc, r, eff_r, false, hov, prs, pal, dark);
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

    pub fn handle_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        hub: &ServiceHub,
    ) -> QsSideEffect {
        match ev {
            PopupEvent::Access(request) => self.handle_access(request, engine, cfg, sys, hub),
            PopupEvent::KeyDown(vk) if crate::accessibility::key_down(self.host.hwnd, vk) => QsSideEffect::None,
            PopupEvent::KeyDown(0x21 | 0x22) => {
                let up = matches!(ev, PopupEvent::KeyDown(0x21));
                self.handle_event(PopupEvent::Wheel(if up { 480 } else { -480 }), engine, cfg, sys, hub)
            }
            PopupEvent::AnimTick => {
                let host_moving = self.host.tick_anim_keep_timer();
                let internal_moving = self.step_internal_anim(engine, cfg, sys);
                if !(host_moving || internal_moving) || self.host.is_vsync_driven() {
                    self.host.cancel_anim_timer();
                } else {
                    self.host.ensure_anim_timer();
                }
                QsSideEffect::None
            }
            PopupEvent::RefreshTick => {
                if self.page == QsPage::Main && !self.edit_mode {
                    self.redraw_if_visible(engine, cfg, sys);
                }
                QsSideEffect::None
            }
            PopupEvent::RecoverRedraw => {
                if self.host.visible || self.host.pending_show.is_some() {
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    self.render(engine, cfg, sys);
                    self.present_after_render(engine, cfg, sys, act, anim);
                }
                QsSideEffect::None
            }
            PopupEvent::Deactivate => {
                self.hide();
                QsSideEffect::None
            }
            PopupEvent::CaretTick => {
                if self.page == QsPage::Wifi && self.wifi_has_text_input(sys) {
                    self.wifi_caret_on = !self.wifi_caret_on;
                    self.redraw_if_visible(engine, cfg, sys);
                } else {
                    self.host.stop_caret_blink();
                }
                QsSideEffect::None
            }
            PopupEvent::Char(ch) => {
                if self.page == QsPage::Wifi && self.wifi_has_text_input(sys) {
                    let active_key = self.wifi_active_input_key();
                    let a11y_ok = crate::accessibility::focused_key(self.host.hwnd)
                        .is_none_or(|key| active_key == Some(key.as_str()));
                    if a11y_ok {
                        if ch == '\u{0016}' {
                            // Ctrl+V paste
                            if let Some(clip) = read_text_from_clipboard(self.host.hwnd) {
                                let clean: String = clip.chars().filter(|c| !c.is_control()).collect();
                                if !clean.is_empty() {
                                    if let Some((buf, cap)) = self.wifi_active_text_mut() {
                                        let room = cap.saturating_sub(buf.chars().count());
                                        let piece: String = clean.chars().take(room).collect();
                                        if !piece.is_empty() {
                                            buf.push_str(&piece);
                                            self.wifi_pw_local_err = None;
                                            self.wifi_caret_on = true;
                                            self.host.start_caret_blink();
                                            self.redraw_if_visible(engine, cfg, sys);
                                        }
                                    }
                                }
                            }
                        } else if !ch.is_control() {
                            if let Some((buf, cap)) = self.wifi_active_text_mut() {
                                if buf.chars().count() < cap {
                                    buf.push(ch);
                                    self.wifi_pw_local_err = None;
                                    self.wifi_caret_on = true;
                                    self.host.start_caret_blink();
                                    self.redraw_if_visible(engine, cfg, sys);
                                }
                            }
                        }
                    }
                }
                QsSideEffect::None
            }
            PopupEvent::Leave => {
                self.ui.last_cursor = None;
                self.host.set_cursor(PopupCursor::Arrow);
                if self.tile_drag.is_none()
                    && self.ui.dragging_slider_id.is_none()
                    && self.ui.hovered_id.take().is_some()
                {
                    self.redraw_if_visible(engine, cfg, sys);
                }
                QsSideEffect::None
            }
            PopupEvent::Cancel => {
                if self.ui.dragging_slider_id.is_some() || self.tile_drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                self.ui.clear_pointer();
                self.redraw_if_visible(engine, cfg, sys);
                QsSideEffect::None
            }
            PopupEvent::KeyDown(vk) if self.page == QsPage::Wifi && self.wifi_expanded.is_some() => {
                if vk == VK_ESCAPE.0 {
                    self.close_wifi_pw_prompt();
                    self.redraw_if_visible(engine, cfg, sys);
                } else if vk == VK_TAB.0 && self.cycle_wifi_input_focus(sys) {
                    self.redraw_if_visible(engine, cfg, sys);
                } else if vk == VK_BACK.0 && self.wifi_has_text_input(sys) {
                    let active_key = self.wifi_active_input_key();
                    if crate::accessibility::focused_key(self.host.hwnd)
                        .is_none_or(|key| active_key == Some(key.as_str()))
                    {
                        if let Some((buf, _)) = self.wifi_active_text_mut() {
                            if buf.pop().is_some() {
                                self.wifi_pw_local_err = None;
                            }
                        }
                        self.wifi_caret_on = true;
                        self.host.start_caret_blink();
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                } else if vk == VK_RETURN.0 {
                    match self.wifi_expanded.clone() {
                        Some(WifiExpandedTarget::Hidden) => {
                            return self.trigger_action(
                                QsAction::SubmitWifiHidden,
                                engine,
                                cfg,
                                sys,
                                hub,
                            );
                        }
                        Some(WifiExpandedTarget::Network(ssid)) => {
                            let net = sys.wifi_networks.iter().find(|n| n.ssid == ssid);
                            let act = if net.is_some_and(|n| n.is_enterprise() && !n.is_saved) {
                                QsAction::SubmitWifiEnterprise
                            } else if net.is_some_and(crate::services::WifiNetworkInfo::needs_password) {
                                QsAction::SubmitWifiPassword
                            } else if net.is_some_and(|n| !n.is_saved) {
                                QsAction::ConnectWifiWithAuto(ssid)
                            } else {
                                QsAction::ConnectWifi(ssid)
                            };
                            return self.trigger_action(act, engine, cfg, sys, hub);
                        }
                        _ => {}
                    }
                }
                QsSideEffect::None
            }
            PopupEvent::RightUp(x, y) => {
                if self.page == QsPage::Wifi {
                    if let Some(hit) = self
                        .ui
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.rect.contains(x, y))
                        .cloned()
                    {
                        let expand_target = match hit.id {
                            QsControlId::WifiConnectedCard => Some(WifiExpandedTarget::Connected),
                            QsControlId::WifiNetworkRow(ssid) => Some(WifiExpandedTarget::Network(ssid)),
                            QsControlId::WifiSavedRow(name) => Some(WifiExpandedTarget::Saved(name)),
                            QsControlId::WifiHiddenRow => Some(WifiExpandedTarget::Hidden),
                            _ => None,
                        };
                        if let Some(t) = expand_target {
                            self.open_wifi_expand(t, sys, true);
                            self.redraw_if_visible(engine, cfg, sys);
                        }
                    }
                }
                QsSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_ESCAPE.0 => {
                if self.ui.dragging_slider_id.is_some() || self.tile_drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                self.ui.clear_pointer();
                self.active_slider = None;
                self.drag_settle_until = None;
                if self.edit_mode {
                    self.exit_edit_mode();
                    self.redraw_if_visible(engine, cfg, sys);
                    return QsSideEffect::None;
                }
                self.hide();
                QsSideEffect::None
            }
            PopupEvent::Wheel(delta) => {
                if self.page == QsPage::Main {
                    let max_s = (self.main_content_h - self.main_view_h).max(0.0);
                    let step = -(delta as f32 / 120.0) * 44.0;
                    let next = (self.main_scroll_y + step).clamp(0.0, max_s);
                    if (next - self.main_scroll_y).abs() > 0.1 {
                        self.main_scroll_y = next;
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                } else {
                    let max_s = (self.content_h - self.view_h).max(0.0);
                    let step = -(delta as f32 / 120.0) * 44.0;
                    let next = (self.scroll_y + step).clamp(0.0, max_s);
                    if (next - self.scroll_y).abs() > 0.1 {
                        self.scroll_y = next;
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                }
                QsSideEffect::None
            }
            PopupEvent::Move(x, y) => {
                self.ui.last_cursor = Some((x, y));
                if let Some(drag) = self.tile_drag.as_mut() {
                    drag.cursor_x = x;
                    drag.cursor_y = y;
                    let cx = x - drag.grab_dx + drag.tile_w * 0.5;
                    let cy = y - drag.grab_dy + drag.pill_h * 0.5;
                    drag.target_idx = compute_qs_grid_drop_index(
                        cx,
                        cy,
                        drag.grid_x,
                        drag.grid_y,
                        drag.tile_w,
                        drag.col_gap,
                        drag.row_h,
                        drag.count,
                    );
                    self.host.set_cursor(PopupCursor::SizeAll);
                    self.redraw_if_visible(engine, cfg, sys);
                    return QsSideEffect::None;
                }
                if let Some(drag_id) = self.ui.dragging_slider_id.clone() {
                    if let Some(item) = self.ui.find_by_id(&drag_id).cloned() {
                        if let Some(act) = item.action.clone() {
                            let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                            self.active_slider = Some((act.clone(), frac));
                            self.drag_settle_until = None;
                            self.render(engine, cfg, sys);
                            self.end_and_present_with_recover(engine, cfg, sys);
                            self.apply_slider_action_throttled(&act, frac, hub, false);
                        }
                    }
                    return QsSideEffect::None;
                }
                if self.ui.recompute_hover() {
                    self.redraw_if_visible(engine, cfg, sys);
                }
                let cursor = if matches!(self.ui.hovered_id, Some(QsControlId::TileDrag(_))) {
                    PopupCursor::SizeAll
                } else if matches!(self.ui.hovered_id, Some(QsControlId::WifiPwInput)) {
                    PopupCursor::IBeam
                } else if self.ui.hovered_id.is_some() || self.ui.dragging_slider_id.is_some() {
                    PopupCursor::Hand
                } else {
                    PopupCursor::Arrow
                };
                self.host.set_cursor(cursor);
                QsSideEffect::None
            }
            PopupEvent::Down(x, y) => {
                self.ui.last_cursor = Some((x, y));
                if self.edit_mode {
                    if let Some(hit) = self
                        .ui
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.rect.contains(x, y))
                        .cloned()
                    {
                        if let QsControlId::TileDrag(idx) = hit.id {
                            if let Some((gx, gy, tw, gap, rh, ph, cnt)) = self.tile_grid_meta {
                                if cnt > 1 && idx < cnt {
                                    let tx = gx + (idx % 3) as f32 * (tw + gap);
                                    let ty = gy + (idx / 3) as f32 * rh;
                                    self.tile_drag = Some(QsTileDragState {
                                        from_idx: idx,
                                        target_idx: idx,
                                        count: cnt,
                                        grid_x: gx,
                                        grid_y: gy,
                                        tile_w: tw,
                                        col_gap: gap,
                                        row_h: rh,
                                        pill_h: ph,
                                        grab_dx: (x - tx).clamp(0.0, tw),
                                        grab_dy: (y - ty).clamp(0.0, ph),
                                        cursor_x: x,
                                        cursor_y: y,
                                    });
                                    self.ui.pressed_id = None;
                                    self.ui.hovered_id = None;
                                    unsafe {
                                        SetCapture(self.host.hwnd);
                                    }
                                    self.host.set_cursor(PopupCursor::SizeAll);
                                    self.redraw_if_visible(engine, cfg, sys);
                                    return QsSideEffect::None;
                                }
                            }
                        }
                    }
                }
                if let Some(item) = self
                    .ui
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.is_slider && h.rect.contains(x, y))
                    .cloned()
                {
                    self.ui.dragging_slider_id = Some(item.id.clone());
                    self.ui.pressed_id = Some(item.id.clone());
                    self.ui.hovered_id = Some(item.id.clone());
                    unsafe {
                        SetCapture(self.host.hwnd);
                    }
                    if let Some(act) = item.action.clone() {
                        let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                        self.active_slider = Some((act.clone(), frac));
                        self.drag_settle_until = None;
                        self.render(engine, cfg, sys);
                        self.end_and_present_with_recover(engine, cfg, sys);
                        self.apply_slider_action_throttled(&act, frac, hub, true);
                    }
                } else if let Some(item) = self.ui.hit_test_actionable(x, y).cloned() {
                    self.ui.pressed_id = Some(item.id.clone());
                    self.ui.hovered_id = Some(item.id);
                    self.redraw_if_visible(engine, cfg, sys);
                }
                QsSideEffect::None
            }
            PopupEvent::Up(x, y) => {
                self.ui.last_cursor = Some((x, y));
                if let Some(drag) = self.tile_drag.take() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    let cx = x - drag.grab_dx + drag.tile_w * 0.5;
                    let cy = y - drag.grab_dy + drag.pill_h * 0.5;
                    let target_idx = compute_qs_grid_drop_index(
                        cx,
                        cy,
                        drag.grid_x,
                        drag.grid_y,
                        drag.tile_w,
                        drag.col_gap,
                        drag.row_h,
                        drag.count,
                    );
                    self.host.set_cursor(PopupCursor::Arrow);
                    if target_idx != drag.from_idx {
                        return QsSideEffect::TileOp(QsTileOp::Reorder(drag.from_idx, target_idx));
                    }
                    self.ui.recompute_hover();
                    self.redraw_if_visible(engine, cfg, sys);
                    return QsSideEffect::None;
                }
                if let Some(drag_id) = self.ui.dragging_slider_id.take() {
                    self.ui.pressed_id = None;
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    if let Some(item) = self.ui.find_by_id(&drag_id).cloned() {
                        if let Some(act) = item.action.clone() {
                            let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                            self.active_slider = Some((act.clone(), frac));
                            self.drag_settle_until =
                                Some(Instant::now() + std::time::Duration::from_millis(350));
                            self.ui.recompute_hover();
                            self.render(engine, cfg, sys);
                            self.end_and_present_with_recover(engine, cfg, sys);
                            self.apply_slider_action_throttled(&act, frac, hub, true);
                        }
                    } else {
                        self.ui.recompute_hover();
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                    return QsSideEffect::None;
                }
                let pressed = self.ui.pressed_id.take();
                let released = self.ui.hit_test_actionable(x, y).cloned();
                self.ui.recompute_hover();
                if let (Some(pid), Some(item)) = (pressed, released) {
                    if pid == item.id {
                        if let Some(act) = item.action {
                            return self.trigger_action(act, engine, cfg, sys, hub);
                        }
                    }
                }
                self.redraw_if_visible(engine, cfg, sys);
                QsSideEffect::None
            }
            _ => QsSideEffect::None,
        }
    }

    fn apply_slider_action_throttled(
        &mut self,
        act: &QsAction,
        frac: f32,
        hub: &ServiceHub,
        force: bool,
    ) {
        let now = Instant::now();
        let min_interval_ms = match act {
            QsAction::SetBrightness(_) => 70u64,
            QsAction::MediaSeek(_) => 120u64,
            _ => 25u64,
        };
        if !force {
            if now.duration_since(self.last_slider_send).as_millis() < min_interval_ms as u128 {
                return;
            }
            if (frac - self.last_sent_val).abs() < 0.008 {
                return;
            }
        }
        self.last_slider_send = now;
        self.last_sent_val = frac;
        match act {
            QsAction::SetMasterVol => hub.send(ServiceCmd::SetMasterVolume(frac)),
            QsAction::SetInputVol => hub.send(ServiceCmd::SetInputVolume(frac)),
            QsAction::SetAppVol(id) => hub.send(ServiceCmd::SetAppVolume(id.clone(), frac)),
            QsAction::SetSavedAppVol(key) => {
                hub.send(ServiceCmd::SetSavedAppVolume(key.clone(), frac));
            }
            QsAction::SetBrightness(id) => {
                hub.send(ServiceCmd::SetBrightness(
                    id.clone(),
                    (frac * 100.0).round() as u32,
                ));
            }
            QsAction::MediaSeek(dur_ms) => {
                let target_ms = ((frac.clamp(0.0, 1.0) * (*dur_ms as f32)).round() as u64).min(*dur_ms);
                hub.send(ServiceCmd::MediaSeek(target_ms));
            }
            _ => {}
        }
    }

    fn trigger_action(
        &mut self,
        act: QsAction,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        hub: &ServiceHub,
    ) -> QsSideEffect {
        match act {
            QsAction::OpenFluentSettings => {
                self.host.hide();
                return QsSideEffect::OpenFluentSettings;
            }
            QsAction::OpenWinSettings => {
                self.host.hide();
                shell_open("ms-settings:", None);
            }
            QsAction::OpenWinUri(uri) => {
                self.host.hide();
                shell_open(uri, None);
            }
            QsAction::BackMain => {
                self.page = QsPage::Main;
                self.scroll_y = 0.0;
                self.content_h = 0.0;
                self.ui.pressed_id = None;
                self.saved_audio_expanded = false;
                self.saved_audio_spring.snap(0.0);
                self.close_wifi_pw_prompt();
                self.page_slide_dir = -1.0;
                self.page_anim_start = if cfg.animations_enabled {
                    Some(Instant::now())
                } else {
                    None
                };
                self.redraw_if_visible(engine, cfg, sys);
                if let Some(key) = self.return_focus.take() { crate::accessibility::focus_control(self.host.hwnd, &key); }
                if self.page_anim_start.is_some() && !self.host.is_vsync_driven() {
                    self.host.ensure_anim_timer();
                }
            }
            QsAction::OpenPage(p) => {
                self.return_focus = crate::accessibility::focused_key(self.host.hwnd);
                self.page = p;
                self.scroll_y = 0.0;
                self.content_h = 0.0;
                self.ui.pressed_id = None;
                self.close_wifi_pw_prompt();
                self.page_slide_dir = 1.0;
                self.page_anim_start = if cfg.animations_enabled {
                    Some(Instant::now())
                } else {
                    None
                };
                match p {
                    QsPage::Bluetooth => {
                        if sys.bt_enabled {
                            hub.send(ServiceCmd::ScanBluetooth);
                        } else {
                            hub.send(ServiceCmd::RefreshBluetooth);
                        }
                    }
                    QsPage::Audio => {
                        self.saved_audio_expanded = false;
                        self.saved_audio_spring.snap(0.0);
                        hub.send(ServiceCmd::RefreshAudio);
                    }
                    QsPage::Wifi => {
                        if sys.wifi_enabled {
                            hub.send(ServiceCmd::ScanWifi);
                        } else {
                            hub.send(ServiceCmd::RefreshWifi);
                        }
                    }
                    QsPage::Projection => {
                        self.proj_topology = query_display_topology();
                    }
                    QsPage::Peripherals => {
                        hub.send(ServiceCmd::RefreshPeripherals);
                    }
                    QsPage::Accessibility | QsPage::Main => {}
                }
                self.redraw_if_visible(engine, cfg, sys);
                if self.return_focus.is_some() { crate::accessibility::focus_control(self.host.hwnd, "SubBack"); }
                if self.needs_continuous_anim(cfg, sys) && !self.host.is_vsync_driven() {
                    self.host.ensure_anim_timer();
                }
            }
            QsAction::SetProjection(topo) => {
                let _ = set_display_topology(topo);
                self.proj_topology = query_display_topology().or(Some(topo));
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::LaunchA11y(exe) => {
                self.host.hide();
                shell_open(exe, None);
            }
            QsAction::SetWifiTab(tab) => {
                if self.wifi_tab != tab {
                    self.wifi_tab = tab;
                    self.scroll_y = 0.0;
                    self.close_wifi_pw_prompt();
                    self.redraw_if_visible(engine, cfg, sys);
                }
            }
            QsAction::SetAudioTab(tab) => {
                if self.audio_tab != tab {
                    self.audio_tab = tab;
                    self.scroll_y = 0.0;
                    self.redraw_if_visible(engine, cfg, sys);
                }
            }
            QsAction::ToggleBtRadio => hub.send(ServiceCmd::ToggleBluetoothRadio(!sys.bt_enabled)),
            QsAction::ToggleBtDevice(addr, conn) => {
                hub.send(ServiceCmd::ToggleBluetoothAudioDevice(addr, conn))
            }
            QsAction::RefreshBt => hub.send(ServiceCmd::ScanBluetooth),
            QsAction::RefreshAudio => hub.send(ServiceCmd::RefreshAudio),
            QsAction::RefreshPeripherals => {
                if !sys.peripherals_scanning {
                    hub.send(ServiceCmd::RefreshPeripherals);
                }
            }
            QsAction::OpenWinBtSettings => {
                self.host.hide();
                shell_open("ms-settings:bluetooth", None);
            }
            QsAction::ToggleWifiRadio => hub.send(ServiceCmd::ToggleWifiRadio(!sys.wifi_enabled)),
            QsAction::ScanWifi => {
                if !sys.wifi_scanning {
                    hub.send(ServiceCmd::ScanWifi);
                }
            }
            QsAction::ToggleWifiExpand(target) => {
                let from_keyboard = crate::accessibility::focused_key(self.host.hwnd).is_some();
                self.open_wifi_expand(target, sys, true);
                self.redraw_if_visible(engine, cfg, sys);
                if from_keyboard {
                    if let Some(key) = self.wifi_active_input_key() {
                        crate::accessibility::focus_control(self.host.hwnd, key);
                    }
                }
            }
            QsAction::OpenWifiPortal => {
                self.host.hide();
                shell_open("http://www.msftconnecttest.com/redirect", None);
            }
            QsAction::ConnectWifi(ssid) => {
                self.close_wifi_pw_prompt();
                hub.send(ServiceCmd::ConnectWifi(ssid));
            }
            QsAction::ConnectWifiWithAuto(ssid) => {
                let auto = self.wifi_pw_auto_connect;
                self.close_wifi_pw_prompt();
                hub.send(ServiceCmd::ConnectWifiWithOptions {
                    ssid,
                    auto_connect: auto,
                });
            }
            QsAction::SetWifiAutoConnect {
                profile_name,
                auto_connect,
            } => {
                hub.send(ServiceCmd::SetWifiAutoConnect {
                    profile_name,
                    auto_connect,
                });
            }
            QsAction::ForgetWifi(profile_name) => {
                self.close_wifi_pw_prompt();
                hub.send(ServiceCmd::ForgetWifi(profile_name));
            }
            QsAction::FocusWifiInput(field) => {
                self.wifi_input_focus = field;
                self.wifi_caret_on = true;
                self.host.start_caret_blink();
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::ToggleWifiPwReveal => {
                self.wifi_pw_reveal = !self.wifi_pw_reveal;
                self.wifi_caret_on = true;
                self.host.start_caret_blink();
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::ToggleWifiPwAutoConnect => {
                self.wifi_pw_auto_connect = !self.wifi_pw_auto_connect;
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::SubmitWifiPassword => {
                if let Some(WifiExpandedTarget::Network(ssid)) = self.wifi_expanded.clone() {
                    let net = sys.wifi_networks.iter().find(|n| n.ssid == ssid);
                    let auth = net.map(|n| n.auth_algo).unwrap_or(7);
                    let cipher = net.map(|n| n.cipher_algo).unwrap_or(4);
                    if !validate_wifi_passphrase(auth, cipher, &self.wifi_pw_text) {
                        self.wifi_pw_local_err = Some(wifi_error_text(
                            &WifiConnectError::InvalidPasswordLength,
                            Lang::resolve(cfg.language),
                        ));
                        self.redraw_if_visible(engine, cfg, sys);
                    } else {
                        self.wifi_pw_local_err = None;
                        hub.send(ServiceCmd::ConnectWifiWithPassword {
                            ssid,
                            password: self.wifi_pw_text.clone(),
                            auto_connect: self.wifi_pw_auto_connect,
                        });
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                }
            }
            QsAction::SubmitWifiEnterprise => {
                if let Some(WifiExpandedTarget::Network(ssid)) = self.wifi_expanded.clone() {
                    if self.wifi_user_text.trim().is_empty() || self.wifi_pw_text.is_empty() {
                        self.wifi_pw_local_err = Some(wifi_error_text(
                            &WifiConnectError::CredentialsRequired,
                            Lang::resolve(cfg.language),
                        ));
                        self.redraw_if_visible(engine, cfg, sys);
                    } else {
                        let auth_algo = sys
                            .wifi_networks
                            .iter()
                            .find(|n| n.ssid == ssid)
                            .map(|n| n.auth_algo)
                            .unwrap_or(6);
                        self.wifi_pw_local_err = None;
                        hub.send(ServiceCmd::ConnectWifiEnterprise {
                            ssid,
                            auth_algo,
                            username: self.wifi_user_text.trim().to_string(),
                            password: self.wifi_pw_text.clone(),
                            auto_connect: self.wifi_pw_auto_connect,
                        });
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                }
            }
            QsAction::SetWifiHiddenSec(sec) => {
                self.wifi_hidden_sec = sec;
                self.wifi_pw_local_err = None;
                if sec == WifiHiddenSecurity::Open {
                    self.wifi_input_focus = WifiInputField::HiddenSsid;
                }
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::SubmitWifiHidden => {
                let ssid = self.wifi_hidden_ssid.trim().to_string();
                if ssid.is_empty() || ssid.len() > 32 {
                    self.wifi_pw_local_err = Some(wifi_error_text(
                        &WifiConnectError::InvalidSsid,
                        Lang::resolve(cfg.language),
                    ));
                    self.redraw_if_visible(engine, cfg, sys);
                } else {
                    let (auth, pass_opt) = match self.wifi_hidden_sec {
                        WifiHiddenSecurity::Open => (1, None),
                        WifiHiddenSecurity::Wpa2Psk => (7, Some(self.wifi_pw_text.clone())),
                        WifiHiddenSecurity::Wpa3Sae => (9, Some(self.wifi_pw_text.clone())),
                    };
                    if let Some(p) = pass_opt.as_deref() {
                        if !validate_wifi_passphrase(auth, 4, p) {
                            self.wifi_pw_local_err = Some(wifi_error_text(
                                &WifiConnectError::InvalidPasswordLength,
                                Lang::resolve(cfg.language),
                            ));
                            self.redraw_if_visible(engine, cfg, sys);
                            return QsSideEffect::None;
                        }
                    }
                    self.wifi_pw_local_err = None;
                    hub.send(ServiceCmd::ConnectHiddenWifi {
                        ssid,
                        security: self.wifi_hidden_sec,
                        password: pass_opt,
                        auto_connect: self.wifi_pw_auto_connect,
                    });
                    self.redraw_if_visible(engine, cfg, sys);
                }
            }
            QsAction::CancelWifiPassword => {
                self.close_wifi_pw_prompt();
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::DisconnectWifi => hub.send(ServiceCmd::DisconnectWifi),
            QsAction::CyclePowerMode => hub.send(ServiceCmd::CyclePowerMode),
            QsAction::OpenNightLight => {
                self.host.hide();
                if !try_shell_open("ms-settings:nightlight", None) {
                    let _ = try_shell_open("ms-settings:display", None);
                }
            }
            QsAction::ToggleDnd => return QsSideEffect::ToggleDnd,
            QsAction::RunScreenshot => {
                self.host.hide();
                shell_open("ms-screenclip:", None);
            }
            QsAction::LockScreen => {
                self.host.hide();
                unsafe {
                    let _ = LockWorkStation();
                }
            }
            QsAction::ToggleMute => hub.send(ServiceCmd::ToggleMute),
            QsAction::ToggleInputMute => hub.send(ServiceCmd::ToggleInputMute),
            QsAction::SetDefaultAudio(id, inp) => hub.send(ServiceCmd::SetDefaultAudio(id, inp)),
            QsAction::ToggleAppMute(id) => hub.send(ServiceCmd::ToggleAppMute(id)),
            QsAction::ToggleSavedAppAudio => {
                self.saved_audio_expanded = !self.saved_audio_expanded;
                let target = if self.saved_audio_expanded { 1.0 } else { 0.0 };
                if cfg.animations_enabled {
                    self.saved_audio_spring.set_target(target);
                } else {
                    self.saved_audio_spring.snap(target);
                }
                self.redraw_if_visible(engine, cfg, sys);
                if self.needs_continuous_anim(cfg, sys) && !self.host.is_vsync_driven() {
                    self.host.ensure_anim_timer();
                }
                return QsSideEffect::None;
            }
            QsAction::ToggleSavedAppMute(key) => hub.send(ServiceCmd::ToggleSavedAppMute(key)),
            QsAction::RemoveSavedAppAudio(key) => hub.send(ServiceCmd::RemoveSavedAppAudio(key)),
            QsAction::MediaActivateSource => {
                let side_effect = QsSideEffect::ActivateMediaSource {
                    aumid: sys.media.source_aumid.clone(),
                    app_name: sys.media.source_name.clone(),
                    title: sys.media.title.clone(),
                    artist: sys.media.artist.clone(),
                };
                self.hide();
                return side_effect;
            }
            QsAction::MediaPrev => hub.send(ServiceCmd::MediaPrev),
            QsAction::MediaPlayPause => hub.send(ServiceCmd::MediaPlayPause),
            QsAction::MediaNext => hub.send(ServiceCmd::MediaNext),
            QsAction::MediaCycleSession(delta) => {
                if matches!(self.active_slider, Some((QsAction::MediaSeek(_), _))) {
                    self.active_slider = None;
                }
                hub.send(ServiceCmd::MediaCycleSession(delta));
            }
            QsAction::ToggleEditMode => {
                if self.edit_mode {
                    self.exit_edit_mode();
                } else {
                    self.edit_mode = true;
                    self.add_picker_open = false;
                    self.main_scroll_y = 0.0;
                }
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::ToggleAddPicker => {
                self.add_picker_open = !self.add_picker_open;
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::RemoveTile(kind) => {
                return QsSideEffect::TileOp(QsTileOp::Remove(kind));
            }
            QsAction::AddTile(kind) => {
                return QsSideEffect::TileOp(QsTileOp::Add(kind));
            }
            QsAction::ResetDefaultTiles => {
                return QsSideEffect::TileOp(QsTileOp::Reset);
            }
            QsAction::SetMasterVol
            | QsAction::SetInputVol
            | QsAction::SetAppVol(_)
            | QsAction::SetSavedAppVol(_)
            | QsAction::SetBrightness(_)
            | QsAction::MediaSeek(_) => {}
        }
        self.redraw_if_visible(engine, cfg, sys);
        QsSideEffect::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_state_survives_hits_clear_and_verifies_release_identity() {
        let mut ui = QsInteraction::default();
        let wifi_main = QsControlId::TileMain(QuickTileKind::Wifi);
        let wifi_chev = QsControlId::TileChevron(QuickTileKind::Wifi);
        let vol_sl = QsControlId::MasterVolSlider;

        ui.hits.push(HitItem {
            id: wifi_main.clone(),
            rect: HitRect::new(10.0, 10.0, 60.0, 40.0),
            action: Some(QsAction::ToggleWifiRadio),
            is_slider: false,
        });
        ui.hits.push(HitItem {
            id: wifi_chev.clone(),
            rect: HitRect::new(70.0, 10.0, 30.0, 40.0),
            action: Some(QsAction::OpenPage(QsPage::Wifi)),
            is_slider: false,
        });
        ui.hits.push(HitItem {
            id: vol_sl.clone(),
            rect: HitRect::new(10.0, 70.0, 150.0, 28.0),
            action: Some(QsAction::SetMasterVol),
            is_slider: true,
        });

        ui.last_cursor = Some((25.0, 25.0));
        assert!(ui.recompute_hover());
        assert_eq!(ui.ctrl_state(&wifi_main), ControlVisualState::Hover);
        assert_eq!(ui.ctrl_state(&wifi_chev), ControlVisualState::Rest);

        // Simulate start of render() clearing hits before drawing controls
        ui.hits.clear();
        assert_eq!(ui.ctrl_state(&wifi_main), ControlVisualState::Hover);

        // Press and drag slider
        ui.dragging_slider_id = Some(vol_sl.clone());
        ui.pressed_id = Some(vol_sl.clone());
        assert_eq!(ui.ctrl_state(&vol_sl), ControlVisualState::Dragging);

        // Leave resets hover when not dragging, cancel resets all
        ui.dragging_slider_id = None;
        ui.pressed_id = Some(wifi_main.clone());
        assert_eq!(ui.ctrl_state(&wifi_main), ControlVisualState::Pressed);
        ui.clear_pointer();
        assert_eq!(ui.ctrl_state(&wifi_main), ControlVisualState::Rest);
    }

    #[test]
    fn quick_settings_grid_drag_drop_index_and_slots_work() {
        // 3 columns, grid_x = 16, grid_y = 100, tile_w = 102, col_gap = 10, row_h = 82, count = 5
        assert_eq!(compute_qs_grid_drop_index(5.0, 50.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 0);
        assert_eq!(compute_qs_grid_drop_index(140.0, 120.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 1);
        assert_eq!(compute_qs_grid_drop_index(260.0, 120.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 2);
        assert_eq!(compute_qs_grid_drop_index(40.0, 200.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 3);
        // Clamps bottom-right empty 6th slot to count - 1 (= 4)
        assert_eq!(compute_qs_grid_drop_index(300.0, 260.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 4);
        assert_eq!(qs_reorder_visual_slot(2, 1, 3), 1);
        assert_eq!(qs_reorder_visual_slot(3, 1, 3), 2);
        assert_eq!(qs_reorder_visual_slot(2, 4, 1), 3);
    }
}
