mod anim;
mod events;
mod inspector;
mod pages;
mod preview;
mod render;
mod search;
mod widgets;
mod wndproc;
mod managers;
#[cfg(test)]
mod manager_preview_tests;
mod accessibility;
#[cfg(test)]
mod accessibility_tests;
mod keyboard;
use crate::accessibility::Role;
mod components;
#[cfg(test)]
mod tests;

use anim::*;
use search::*;
use wndproc::*;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::mem::ManuallyDrop;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_OPTIONS1_NONE,
    D2D1_LAYER_PARAMETERS1,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, GetUpdateRect, MonitorFromRect, MonitorFromWindow,
    ScreenToClient, ValidateRect, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, GetClientRect, GetWindowLongPtrW,
    GetWindowPlacement, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, KillTimer,
    LoadCursorW, PostMessageW, RegisterClassW, SendMessageW, SetCursor, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, CREATESTRUCTW, GWLP_USERDATA, HICON, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, HWND_NOTOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZEWE, MINMAXINFO,
    NCCALCSIZE_PARAMS,
    SET_WINDOW_POS_FLAGS, SIZE_MINIMIZED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, WINDOWPLACEMENT, WM_CLOSE,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_MOVE, WM_NCCALCSIZE, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_NULL, WM_PAINT,
    WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WPF_RESTORETOMAXIMIZED,
    WS_EX_APPWINDOW, WS_EX_NOREDIRECTIONBITMAP, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};

use crate::config::{
    AutoHideMode, BackdropMaterial, BarEdge, BarStyle, CalendarMonthMode, CalendarPanelLayout,
    ComponentScope, Config, DockAnimPreset, GlassTintPreset, HotkeyBinding, HotkeyConfig,
    IconAlign, LanguagePref, MaximizedBarStyle, MiddleClickAction, MultiMonitorMode,
    MultiWindowClickAction, NotifBadgeStyle, NotifBannerColorMode, NotifBannerMaterial,
    NotifBannerMotion, NotifBannerPosition, NotifBannerPreset, NotifBannerScreen,
    NotifFullscreenBehavior, NotifSoundPreset, NotifTakeoverMode, NotificationIconEffect,
    QuickTileKind, TaskbarAlertStyle,
    RemoteCompatMode, SettingsLayoutDensity, SolidColorPreset, StartMenuLayout, SysMonitorLayout,
    SysMonitorMetric, TaskbarOverflowMode, ThemeMode, TrayNotificationEffect, TrayOverflowLayout,
    UpdateChannel, UpdateRoute, WindowAnimStyle, WindowScope,
};
use crate::flyouts::calendar::draw_analog_clock;
use crate::i18n::{strings, Lang, Strings};
use crate::native::{
    apply_window_material, copy_text_to_clipboard, enumerate_monitors, frame_interval_ms,
    is_current_process_elevated, max_display_refresh_hz, os_capabilities, read_text_from_clipboard,
    set_autostart_registry, shell_open_folder, shell_open_uri_deelevated, to_wide, MonitorDesc,
    WM_APP_IME_RESTART_READY, WM_APP_UPDATE_READY,
};
use crate::services::indexer::pinyin_initial;
use crate::services::install::{current_install_status, InstallKind, PathSecurity};
use crate::services::updates::{
    build_download_url, cancel_update_download, current_version_changelog, format_byte_size,
    format_release_notes_preview, github_repo_urls_full, is_allowed_external_url,
    is_installer_asset_name, mit_license_text, proxy_display_name, resolve_update_repo,
    restore_pending_update, start_github_update_check, start_in_app_update_download,
    third_party_notices_text, UpdateStatus, CURRENT_VERSION, PROXY_PRESETS,
};
use crate::services::SystemState;
use crate::taskbar::ime::{
    activate_ime_profile_by_ref, clear_default_ime_override,
    enumerate_all_installed_ime_profiles_ordered, format_ime_restart_feedback,
    format_text_input_service_restart_feedback, ime_lang_badge, ime_lang_label,
    is_ime_hidden_in_win_space, reorder_ime_profile_in_order, restart_ime_profile,
    restart_windows_text_input_service, set_default_ime_profile, set_ime_hidden_in_win_space,
    set_ime_profile_enabled, ImeIconCache, ImeProfileInfo,
};
use crate::taskbar::plugins::TaskbarDrawingStatus;
use crate::render::motion::{sample_spring_curve, Spring};
use crate::render::{
    create_batten_app_hicon, draw_animated_chevron, draw_bitmap,
    draw_dnd_bell_zz, draw_drag_grip, draw_fluent_nav_indicator, draw_fluent_slider_animated,
    draw_fluent_toggle, draw_glass_surface, draw_polyline, draw_soft_shadow, draw_text,
    draw_wallpaper_cover, draw_wallpaper_crop_rounded, draw_win11_search_icon,
    draw_win11_start_emblem, fill_circle, fill_rect, fill_round_rect, fill_squircle_ctx,
    fill_squircle_top_sheen_ctx, load_wallpaper_d2d_bitmap, load_wallpaper_preview_triple,
    query_monitor_wallpaper_info, stroke_circle, stroke_round_rect, stroke_squircle_ctx,
    ControlVisualState, D2dFactoryGuard, DCompSurface, HitRect, RenderEngine, Rgba, ThemePalette,
    WallpaperSnapshot, WallpaperSource,
};
use crate::taskbar::monitor::{
    compute_monitor_width, draw_monitor_strip_fitted, metric_chip_label, metric_live_short,
    ordered_ui_groups, preview_sample_state, reorder_ui_group, toggle_metric_grouped,
    ui_group_subtitle, ui_group_title, MonitorColors,
};
use crate::taskbar::window::format_clock_string;
use crate::taskbar::{
    compute_dock_slots, compute_target_scales, eval_hover_bounce_wave, IconCache,
};

const TIMER_ANIM: usize = 1;
const TIMER_FLASH: usize = 2;
const TIMER_WALLPAPER_RETRY: usize = 3;
const TIMER_AUTOSAVE: usize = 4;
const TIMER_UNDO_TOAST: usize = 5;
pub(super) const UNDO_TOAST_DURATION_SEC: f32 = 6.0;
const PREVIEW_ICON_COUNT: usize = 6;
const HEADER_H: f32 = 50.0;
const NAV_W: f32 = 216.0;
const NAV_EXPAND_MIN_WINDOW_W: f32 = 500.0;
const NAV_EXPANDED_MIN_W: f32 = 176.0;
const NAV_EXPANDED_MAX_W: f32 = 384.0;
const NAV_COLLAPSED_W: f32 = 52.0;
const NAV_COLLAPSE_THRESHOLD: f32 = 116.0;
const NAV_MIN_CENTER_W: f32 = 300.0;
const NAV_DIVIDER_HIT_HALF_W: f32 = 4.0;
const INSPECTOR_W: f32 = 352.0;

const WM_CHAR_MSG: u32 = 0x0102;
const WM_DPICHANGED_MSG: u32 = 0x02E0;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const WM_NCMOUSELEAVE_MSG: u32 = 0x02A2;
const WM_NCLBUTTONDOWN_MSG: u32 = 0x00A1;
const WM_NCLBUTTONUP_MSG: u32 = 0x00A2;
const WM_NCMOUSEMOVE_MSG: u32 = 0x00A0;
const WM_CANCELMODE_MSG: u32 = 0x001F;
const WM_CAPTURECHANGED_MSG: u32 = 0x0215;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Material,
    Shape,
    Taskbar,
    StartMenu,
    Tray,
    QuickSettings,
    Clock,
    Notifications,
    Monitor,
    Ime,
    Interaction,
    AutoHide,
    MultiMonitor,
    Hotkeys,
    System,
    Updates,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsLivePreview {
    StartMenu,
    QuickSettings,
    Calendar,
    Notifications,
    MonitorPanel,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ComboId {
    Material,
    FlyoutMaterial,
    WinAnim,
    ClockTimeFmt,
    ClockDateFmt,
    CalendarWeekStart,
    NotifHistoryLimit,
    NotifTakeoverMode,
    NotifBannerMaterial,
    NotifBannerMotion,
    UpdateProxy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotifSubTab {
    Banner,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotifPreviewSample {
    Standard,
    Otp,
    Stacked,
    Hovered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum AccordionId {
    NotifGeometry,
    NotifBehavior,
    AutoHideDelays,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InfoModalKind {
    Changelog,
    License,
    ThirdParty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActionBtnStyle {
    Neutral,
    Accent,
    DangerSoft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordTarget {
    Launcher,
    QuickSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DetailZoomKind {
    SurfaceClarity,
    FlyoutClarity,
    EdgeHighlight,
    OuterShadow,
    CornerRadius,
    EndPadding,
}

#[derive(Clone, Copy)]
pub(super) struct HeroPreviewDemos {
    pub alert_started: Option<Instant>,
    pub win_anim_t: Option<f32>,
    pub lang: Lang,
}

#[derive(Debug, Clone, PartialEq)]
enum SettingAct {
    ManageProfiles,
    ManageComponents,
    BackFromManager,
    Profile(pages::profiles::Act),
    Component(components::Act),
    Close,
    Minimize,
    ToggleMaximize,
    SaveDraft,
    RevertDraft,
    SaveAndClose,
    DiscardAndClose,
    CancelCloseConfirm,
    Tab(SettingsTab),
    ToggleCombo(ComboId),
    PreviewIcon(usize),
    ReplayCurve,
    DemoPopup,
    ReplayAlertDemo,
    ToggleRunAsAdmin,
    BarStyle(BarStyle),
    BarEdge(BarEdge),
    IconAlign(IconAlign),
    Theme(ThemeMode),
    Material(BackdropMaterial),
    SolidPreset(SolidColorPreset),
    GlassTint(GlassTintPreset),
    ToggleLiquidSpecular,
    Opacity,
    GlassBlur,
    ToggleFlyoutMaterialIndependent,
    FlyoutMaterial(BackdropMaterial),
    FlyoutOpacity,
    FlyoutGlassBlur,
    MicaTint,
    DockShadow,
    DockHighlight,
    BarHeight,
    IconSize,
    IconGap,
    TrayOuterGap,
    TrayInnerGap,
    ToggleDockAutoWidth,
    DockRadius,
    DockMargin,
    DockPadding,
    ToggleZoom,
    ToggleZoomSecondary,
    DockPreset(DockAnimPreset),
    ZoomScale,
    ZoomRadius,
    SpringResponse,
    SpringBounce,
    ToggleHoverBounce,
    HoverBounceDelay,
    HoverBounceHeight,
    WinAnim(WindowAnimStyle),
    NotificationIconEffect(NotificationIconEffect),
    TaskbarAlertStyle(TaskbarAlertStyle),
    TrayNotificationEffect(TrayNotificationEffect),
    ToggleAnimations,
    ToggleBounce,
    ToggleThumbs,
    ToggleAeroPeek,
    MiddleClickApp(MiddleClickAction),
    MultiWindowClickApp(MultiWindowClickAction),
    ToggleMiddleClickThumbClose,
    ToggleMiddleClickQsMute,
    ToggleConfirmEndTask,
    ThumbDelay,
    ToggleFullscreenAvoid,
    ToggleAutoHide,
    AutoHideMode(AutoHideMode),
    MaximizedBarStyle(MaximizedBarStyle),
    RemoteCompatMode(RemoteCompatMode),
    ToggleGameModeSuspendHooks,
    ToggleAutoHideWakeOnWinKey,
    AutoHideTriggerPx,
    AutoHideShowDelay,
    AutoHideHideDelay,
    AddExcludedApp(String),
    RemoveExcludedApp(String),
    RefreshRunningExes,
    ToggleCustomStart,
    StartCols(usize),
    StartRows(usize),
    StartMenuLayoutMode(StartMenuLayout),
    StartDefaultAllApps(bool),
    StartAllAppsGrid(bool),
    ToggleStartHighlightNewApps,
    StartNewAppDays(u32),
    ToggleStartShowRecent,
    ToggleStartShowRecentFiles,
    ToggleStartShowSearchBar,
    ToggleStartShowAccountName,
    ToggleStartShowFooterFolders,
    NotifBadgeStyleMode(NotifBadgeStyle),
    NotifPanelWidth,
    ResetNotifPanelWidth,
    ToggleNotifGroupByApp,
    ToggleNotifExpandGroupsDefault,
    ToggleNotifShowImages,
    NotifHistoryLimit(usize),
    ToggleNotifTakeover,
    NotifTakeoverMode(NotifTakeoverMode),
    ToggleNotifTakeoverSound,
    NotifSoundPreset(NotifSoundPreset),
    PreviewNotifSound,
    PickCustomNotifSound,
    ToggleNotifTakeoverImFlash,
    NotifBannerPreset(NotifBannerPreset),
    NotifBannerPosition(NotifBannerPosition),
    NotifBannerScreen(NotifBannerScreen),
    NotifBannerMaterial(NotifBannerMaterial),
    NotifBannerColorMode(NotifBannerColorMode),
    NotifBannerMotion(NotifBannerMotion),
    NotifBannerFullscreen(NotifFullscreenBehavior),
    NotifBannerCustomBgRgb([u8; 3]),
    NotifBannerCustomAccentRgb([u8; 3]),
    NotifBannerCustomTextRgb([u8; 3]),
    ToggleNotifBannerSquircle,
    NotifBannerWidth,
    ResetNotifBannerWidth,
    NotifBannerRadius,
    ResetNotifBannerRadius,
    NotifBannerOpacity,
    ResetNotifBannerOpacity,
    NotifBannerDuration,
    ResetNotifBannerDuration,
    NotifBannerOtpDuration,
    ResetNotifBannerOtpDuration,
    NotifBannerMaxVisible,
    ResetNotifBannerMaxVisible,
    NotifBannerMarginX,
    ResetNotifBannerMarginX,
    NotifBannerMarginY,
    ResetNotifBannerMarginY,
    ToggleNotifBannerOtpDetect,
    ToggleNotifBannerShowActions,
    ToggleNotifBannerShowImages,
    RemoveNotifBlockedApp(String),
    TestNotifBanner { otp: bool },
    Undo,
    NotifSubTab(NotifSubTab),
    NotifPreviewSample(NotifPreviewSample),
    TogglePinNotifPreview,
    ToggleLivePanelPreview,
    ToggleAccordion(AccordionId),
    ToggleClockShowDate,
    ToggleClockSingleLine,
    CalendarPanelLayoutMode(CalendarPanelLayout),
    ToggleCalendarClockHeader,
    ClockTimeFmt(String),
    ClockDateFmt(String),
    ToggleCalendarAnalogClock,
    CalendarWeekStart(u8),
    CalendarMonthMode(CalendarMonthMode),
    ToggleCalendarWeekNumbers,
    ToggleCalendarHighlightWeekends,
    ToggleCalendarHolidays,
    ToggleCalendarLunar,
    ToggleBarSearch,
    ToggleBarWifi,
    ToggleBarBt,
    ToggleBarVol,
    ToggleScrollVolume,
    ToggleBarBat,
    ToggleBarIme,
    ToggleBarNotif,
    ToggleSysMonitor,
    ToggleMonitorMetric(SysMonitorMetric),
    ToggleMonitorColored,
    ToggleMonitorHighAlert,
    SetMonitorHighThreshold(u8),
    SetMonitorNetBits(bool),
    MonitorLayout(SysMonitorLayout),
    MonitorInterval(u32),
    ToggleDndSetting,
    ToggleUnsupportedBrightness,
    MmMode(MultiMonitorMode),
    WinScope(WindowScope),
    OverflowMode(TaskbarOverflowMode),
    SearchScope(ComponentScope),
    TaskViewScope(ComponentScope),
    TrayScope(ComponentScope),
    SysMonitorScope(ComponentScope),
    ImeScope(ComponentScope),
    QsScope(ComponentScope),
    ClockScope(ComponentScope),
    NotifScope(ComponentScope),
    ShowDesktopScope(ComponentScope),
    ToggleBarTaskView,
    ToggleCustomSearch,
    ToggleCustomTaskView,
    TrayOverflowLayoutMode(TrayOverflowLayout),
    TrayOverflowCount,
    ResetTrayOverflowCount,
    ToggleTrayOverflowScroll,
    ToggleTile(QuickTileKind),
    Language(LanguagePref),
    SettingsDensity(SettingsLayoutDensity),
    ToggleAutostart,
    ToggleHideNative,
    ToggleWinA,
    ToggleWinS,
    ToggleWinTab,
    ToggleWinKey,
    ToggleWinN,
    ToggleWinSpace,
    ToggleEmergency,
    RefreshImeProfiles,
    ActivateImeProfile(usize),
    ToggleImeProfileEnabled(usize),
    ToggleImeProfileWinSpace(usize),
    ToggleImeProfileDefault(usize),
    RestartImeProfile(usize),
    RestartTextInputService,
    DragReorder(ReorderListKind, usize),
    OpenSystemUri(&'static str),
    RecordHotkey(RecordTarget),
    ClearHotkey(RecordTarget),
    ApplyRecommendedHotkeys,
    ClearAllHotkeys,
    ResetPage(SettingsTab),
    ResetOpacity,
    ResetGlassBlur,
    ResetFlyoutOpacity,
    ResetFlyoutGlassBlur,
    ResetMicaTint,
    ResetDockShadow,
    ResetDockHighlight,
    ResetBarHeight,
    ResetIconSize,
    ResetIconGap,
    ResetTrayOuterGap,
    ResetTrayInnerGap,
    ResetDockRadius,
    ResetDockMargin,
    ResetDockPadding,
    ResetZoomScale,
    ResetZoomRadius,
    ResetSpringResponse,
    ResetSpringBounce,
    ResetHoverBounceDelay,
    ResetHoverBounceHeight,
    ResetThumbDelay,
    ResetAutoHideTriggerPx,
    ResetAutoHideShowDelay,
    ResetAutoHideHideDelay,
    ResetDefaults,
    RestartApp,
    RestoreAndExit,
    ToggleNavCollapse,
    CheckUpdatesNow,
    DownloadUpdate,
    CancelUpdateDownload,
    InstallStagedUpdate,
    InstallLocalUpdate,
    OpenUpdateDownload(String),
    OpenExternalUrl(String),
    ToggleUpdateAutoCheck,
    ToggleUpdateNotifyNew,
    ToggleUpdateShowNotesAfter,
    UpdateChannel(UpdateChannel),
    UpdateRoute(UpdateRoute),
    UpdateProxy(String),
    OpenInfoModal(InfoModalKind),
    CloseInfoModal,
    CopyDiagnostics,
    OpenConfigFolder,
    JumpToUpdatesAndCheck,
    FocusSettingsSearch,
    ClearSettingsSearch,
    JumpToSearchResult(SettingsTab, String, bool),
}

#[derive(Clone)]
struct HitItem {
    semantics: Option<(String, crate::accessibility::Role)>,
    rect: HitRect,
    act: SettingAct,
    is_slider: bool,
}

pub enum SettingsEv {
    RefreshComponents,
    Access(crate::accessibility::Request),
    ActivateHit(usize),
    Close,
    Moved(i32, i32),
    Minimized(bool),
    Resized(i32, i32, bool),
    DpiChanged(f32, i32, i32, i32, i32),
    NcMaxClick,
    Move(f32, f32),
    Down(f32, f32, bool),
    Up(f32, f32),
    Leave,
    Cancel,
    Wheel(i16, f32, f32),
    KeyDown(u16),
    Char(char),
    UpdateStatusReady,
    ImeRestartReady,
    Paint,
    AnimTick,
    FlashExpired,
    UndoToastExpired,
    WallpaperRetry,
    AutoSaveTick,
}

pub enum SettingsSideEffect {
    ApplyProfile(crate::profiles::Layout),
    RefreshComponents,
    ToggleComponent(String, bool),
    None,
    ConfigPreview,
    ConfigPreviewWithNotifSound,
    ConfigSaved,
    PartialSaved(Config),
    ResyncNativeTray,
    ImeProfilesChanged,
    SetRunAsAdmin(bool),
    InstallStagedUpdate,
    PickAndInstallLocalUpdate,
    RestartApp,
    RestoreAndExit,
    TestNotifBanner { otp: bool },
    PreviewNotifSound,
    PickCustomNotifSound,
    SetPinnedNotifPreview { pinned: bool, otp: bool },
    SetLivePanelPreview(Option<SettingsLivePreview>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommitOutcome {
    FullSaved,
    PartialAutostartFailed,
    Failed,
}

type SettingsCb = unsafe fn(usize, SettingsEv);

struct FluentColors {
    dark: bool,
    header_bg: Rgba,
    nav_bg: Rgba,
    inspector_bg: Rgba,
    divider: Rgba,
    nav_hover: Rgba,
    nav_selected: Rgba,
    canvas_bg: Rgba,
    card_bg: Rgba,
    card_hover: Rgba,
    card_active: Rgba,
    card_border: Rgba,
    ctrl_bg: Rgba,
    ctrl_hover: Rgba,
    ctrl_pressed: Rgba,
    ctrl_border: Rgba,
    seg_track: Rgba,
    seg_thumb: Rgba,
    seg_thumb_border: Rgba,
    specular_rim: Rgba,
    island_border: Rgba,
    ink_primary: Rgba,
    ink_secondary: Rgba,
    accent: Rgba,
    accent_text: Rgba,
    pill_bg: Rgba,
    danger: Rgba,
}

impl FluentColors {
    fn from_palette(pal: &ThemePalette, dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                header_bg: Rgba::new(14, 16, 20, 1.0),
                nav_bg: Rgba::new(14, 16, 20, 1.0),
                inspector_bg: Rgba::new(14, 16, 20, 1.0),
                divider: Rgba::new(255, 255, 255, 0.115),
                nav_hover: Rgba::new(255, 255, 255, 0.08),
                nav_selected: Rgba::new(34, 38, 50, 1.0),
                canvas_bg: Rgba::new(21, 24, 31, 1.0),
                card_bg: Rgba::new(31, 35, 45, 1.0),
                card_hover: Rgba::new(38, 43, 55, 1.0),
                card_active: pal.accent.with_alpha(0.18),
                card_border: Rgba::new(255, 255, 255, 0.13),
                ctrl_bg: Rgba::new(36, 40, 52, 1.0),
                ctrl_hover: Rgba::new(46, 52, 66, 1.0),
                ctrl_pressed: Rgba::new(26, 29, 38, 1.0),
                ctrl_border: Rgba::new(255, 255, 255, 0.16),
                seg_track: Rgba::new(255, 255, 255, 0.095),
                seg_thumb: Rgba::new(50, 56, 72, 1.0),
                seg_thumb_border: Rgba::new(255, 255, 255, 0.17),
                specular_rim: Rgba::new(255, 255, 255, 0.12),
                island_border: Rgba::new(255, 255, 255, 0.088),
                ink_primary: Rgba::new(246, 247, 250, 0.98),
                ink_secondary: Rgba::new(226, 232, 244, 0.68),
                accent: pal.accent,
                accent_text: pal.accent_text,
                pill_bg: Rgba::new(255, 255, 255, 0.22),
                danger: Rgba::new(255, 92, 82, 1.0),
            }
        } else {
            Self {
                dark: false,
                header_bg: Rgba::new(233, 236, 241, 1.0),
                nav_bg: Rgba::new(233, 236, 241, 1.0),
                inspector_bg: Rgba::new(233, 236, 241, 1.0),
                divider: Rgba::new(15, 23, 42, 0.115),
                nav_hover: Rgba::new(15, 23, 42, 0.068),
                nav_selected: Rgba::new(255, 255, 255, 1.0),
                canvas_bg: Rgba::new(243, 244, 247, 1.0),
                card_bg: Rgba::new(255, 255, 255, 1.0),
                card_hover: Rgba::new(249, 250, 252, 1.0),
                card_active: pal.accent.with_alpha(0.10),
                card_border: Rgba::new(15, 23, 42, 0.125),
                ctrl_bg: Rgba::new(255, 255, 255, 1.0),
                ctrl_hover: Rgba::new(244, 246, 250, 1.0),
                ctrl_pressed: Rgba::new(233, 236, 242, 1.0),
                ctrl_border: Rgba::new(15, 23, 42, 0.165),
                seg_track: Rgba::new(15, 23, 42, 0.09),
                seg_thumb: Rgba::new(255, 255, 255, 1.0),
                seg_thumb_border: Rgba::new(15, 23, 42, 0.135),
                specular_rim: Rgba::new(255, 255, 255, 0.92),
                island_border: Rgba::new(15, 23, 42, 0.068),
                ink_primary: Rgba::new(15, 17, 21, 0.96),
                ink_secondary: Rgba::new(15, 23, 42, 0.64),
                accent: pal.accent,
                accent_text: pal.accent_text,
                pill_bg: Rgba::new(15, 23, 42, 0.18),
                danger: Rgba::new(220, 38, 38, 1.0),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ReorderListKind {
    Ime,
    QuickTiles,
    MonitorMetrics,
}

#[derive(Clone, Copy, Debug)]
struct ReorderListMeta {
    kind: ReorderListKind,
    list_top_y: f32,
    row_h: f32,
    row_pitch: f32,
    row_x: f32,
    row_w: f32,
    count: usize,
}

#[derive(Clone, Copy, Debug)]
struct ReorderDragState {
    kind: ReorderListKind,
    from_idx: usize,
    target_idx: usize,
    count: usize,
    list_top_y: f32,
    row_h: f32,
    row_pitch: f32,
    row_x: f32,
    row_w: f32,
    grab_offset_y: f32,
    cursor_y: f32,
}

#[derive(Clone, Copy, Debug)]
struct CloseConfirmLayout {
    card: HitRect,
    prompt_rect: HitRect,
    r_save_cls: HitRect,
    r_discard: HitRect,
    r_cancel: HitRect,
    wraps: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct NavigationLayout {
    preferred_width: Option<f32>,
    collapsed: bool,
}

impl NavigationLayout {
    fn max_expanded_width(window_width: f32, inspector_width: f32) -> f32 {
        (window_width - inspector_width - NAV_MIN_CENTER_W)
            .clamp(NAV_EXPANDED_MIN_W, NAV_EXPANDED_MAX_W)
    }

    fn width(self, window_width: f32, inspector_width: f32) -> f32 {
        if window_width < NAV_EXPAND_MIN_WINDOW_W {
            return 48.0f32.min((window_width * 0.24).max(40.0));
        }
        if self.collapsed {
            return NAV_COLLAPSED_W;
        }
        let default_width = if window_width < 860.0 { 184.0 } else { NAV_W };
        self.preferred_width
            .unwrap_or(default_width)
            .min(Self::max_expanded_width(window_width, inspector_width))
    }
}

#[derive(Clone, Copy, Debug)]
struct NavigationResize {
    original: NavigationLayout,
    pointer_x: f32,
    divider_x: f32,
}

impl NavigationResize {
    fn layout_at(self, pointer_x: f32, window_width: f32, inspector_width: f32) -> NavigationLayout {
        let delta = pointer_x - self.pointer_x;
        if delta.abs() < NAV_DIVIDER_HIT_HALF_W {
            return self.original;
        }
        let desired_width = self.divider_x + delta;
        if desired_width <= NAV_COLLAPSE_THRESHOLD {
            return NavigationLayout {
                collapsed: true,
                ..self.original
            };
        }
        let width = desired_width.round().clamp(
            NAV_EXPANDED_MIN_W,
            NavigationLayout::max_expanded_width(window_width, inspector_width),
        );
        if !self.original.collapsed && width == self.divider_x {
            return self.original;
        }
        NavigationLayout {
            preferred_width: Some(width),
            collapsed: false,
        }
    }
}

struct WndUd {
    text_input: crate::native::text_input::Utf16Input,
    owned_dialog_focus: std::cell::RefCell<Option<String>>,
    tag: usize,
    cb: SettingsCb,
    scale: std::cell::Cell<f32>,
    w_log: std::cell::Cell<i32>,
    h_log: std::cell::Cell<i32>,
    maximized: std::cell::Cell<bool>,
    last_hmon: std::cell::Cell<isize>,
    restoring_hmon: std::cell::Cell<isize>,
    was_minimized: std::cell::Cell<bool>,
    hdr_drag_max_x: std::cell::Cell<f32>,
    nav_tog_rect: std::cell::Cell<HitRect>,
    is_recording: std::cell::Cell<bool>,
    max_btn_rect: std::cell::Cell<HitRect>,
    nc_max_pressed: std::cell::Cell<bool>,
    tracking_mouse: std::cell::Cell<bool>,
    releasing_capture: std::cell::Cell<bool>,
    in_dpi_change: std::cell::Cell<bool>,
    dpi_paint_skip: std::cell::Cell<bool>,
    cursor_kind: std::cell::Cell<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ManagerPage {
    Profiles,
    Components,
}

pub struct SettingsWindow {
    manager_page: Option<ManagerPage>,
    manager_parent_scroll: f32,
    profile_confirmation_origin: Option<(pages::profiles::Act, f32)>,
    profile_page: pages::profiles::ProfilePage,
    component_page: components::ComponentPage,
    pub hwnd: HWND,
    surface: DCompSurface,
    surface_gen: u64,
    pub visible: bool,
    maximized: bool,
    tab: SettingsTab,
    wallpaper_cache: Option<WallpaperSnapshot>,
    wallpaper_mon_key: String,
    wallpaper_retry_at: Option<Instant>,
    wallpaper_last_probe: Option<Instant>,
    wallpaper_dirty: bool,
    detail_zoom: Option<DetailZoomKind>,
    hits: Vec<HitItem>,
    hovered: Option<usize>,
    pressed: Option<usize>,
    pressed_act: Option<SettingAct>,
    dragging_slider: Option<SettingAct>,
    recording: Option<RecordTarget>,
    nav_scroll_y: f32,
    nav_content_h: f32,
    center_scroll_y: f32,
    center_content_h: f32,
    inspector_scroll_y: f32,
    inspector_content_h: f32,
    last_cursor: (f32, f32),
    scale: f32,
    display_hz: u32,
    pos_x: i32,
    pos_y: i32,
    has_custom_pos: bool,
    has_custom_size: bool,
    w_log: i32,
    h_log: i32,
    w_px: i32,
    h_px: i32,
    icons: IconCache,
    preview_apps: Vec<(String, String, isize)>,
    monitors_cache: Vec<MonitorDesc>,

    // Live interactive preview state
    preview_cursor_x: Option<f32>,
    preview_springs: Vec<Spring>,
    preview_scales: Vec<f32>,
    preview_bounces: Vec<f32>,
    preview_bounce_phase: Vec<f32>,
    preview_hover_slot: Option<usize>,
    preview_hover_dwell_sec: f32,
    preview_hover_phase_sec: f32,
    preview_hover_intensity: Vec<f32>,
    preview_zone: Option<HitRect>,
    preview_origin_x: f32,
    preview_pitch: f32,
    preview_icon_count: usize,
    curve_play_t: Option<f32>,
    popup_demo_spring: Spring,
    popup_demo_active: bool,
    popup_demo_hold: f32,
    alert_demo_started: Option<Instant>,
    win_anim_demo_t: Option<f32>,
    hover_bounce_demo_sec: f32,
    notif_motion_demo_t: Option<f32>,
    active_dim_hint: Option<&'static str>,
    anim_timer_active: bool,
    vsync_driven: bool,
    last_anim_tick: Instant,
    dt_carry_sec: f32,
    saved_baseline: Option<Config>,
    saved_flash_until: Option<Instant>,
    save_error_msg: Option<String>,
    pending_close_confirm: bool,
    undo_stack: Vec<Config>,
    undo_toast_remaining_sec: f32,
    undo_toast_paused: bool,
    undo_toast_last_tick: Option<Instant>,
    undo_pill_rect: Option<HitRect>,
    cursor_in_window: bool,
    autosave_pending: bool,
    persist_on_autosave: bool,
    slider_drag_snapshot: Option<Config>,
    notif_sub_tab: NotifSubTab,
    notif_preview_sample: NotifPreviewSample,
    notif_preview_pinned: bool,
    live_panel_preview: Option<SettingsLivePreview>,
    expanded_accordions: std::collections::HashSet<AccordionId>,
    last_close_bar_reserved: f32,
    last_err_bar_reserved: f32,
    last_mat_sig: std::cell::Cell<Option<(bool, bool)>>,
    icon_big: HICON,
    icon_small: HICON,
    running_exes: Vec<String>,
    taskbar_drawings: TaskbarDrawingStatus,
    allows_replacement: bool,
    open_combo: Option<ComboId>,
    open_combo_popup_rect: Option<HitRect>,
    open_combo_trigger_rect: Option<HitRect>,
    popup_hit_start: Option<usize>,
    live_sys: Arc<SystemState>,
    navigation_layout: NavigationLayout,
    navigation_resize: Option<NavigationResize>,
    nav_divider_hovered: bool,
    search_focused: bool,
    search_query: String,
    search_sel_idx: usize,
    search_box_rect: Option<HitRect>,
    search_popup_rect: Option<HitRect>,
    search_hit_start: Option<usize>,
    search_jump_banner: Option<(String, Instant)>,
    pending_scroll_bottom: bool,
    update_status: Arc<Mutex<UpdateStatus>>,
    info_modal: Option<InfoModalKind>,
    keyboard_popup: keyboard::PopupFocus,
    modal_scroll_y: f32,
    modal_max_scroll: f32,
    modal_card_rect: Option<HitRect>,
    modal_hit_start: Option<usize>,
    copied_diag_until: Option<Instant>,
    last_slider_preview_at: Option<Instant>,
    pending_slider_preview: bool,
    ime_profiles_cache: Vec<ImeProfileInfo>,
    ime_icons: ImeIconCache,
    ime_feedback: Option<(String, bool)>,
    ime_restarting: Arc<AtomicBool>,
    ime_restart_result: Arc<Mutex<Option<(String, bool)>>>,
    reorder_drag: Option<ReorderDragState>,
    reorder_list_meta: Option<ReorderListMeta>,
    default_cfg: Config,
    ui_anim: UiAnimState,
}

impl SettingsWindow {
    pub fn new(engine: &RenderEngine, tag: usize, cb: SettingsCb) -> windows::core::Result<Self> {
        let w = 1220;
        let h = 790;
        unsafe {
            // Existing installs locate the settings window through this class name.
            let cls = to_wide("FluentBarSettingsV3");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let icon_big = create_batten_app_hicon(48);
            let icon_small = create_batten_app_hicon(20);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(settings_wndproc),
                hInstance: hinst.into(),
                hIcon: icon_big,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let title = to_wide("Batten");
            let ud = Box::new(WndUd {
                text_input: Default::default(),
                owned_dialog_focus: Default::default(),
                tag,
                cb,
                scale: std::cell::Cell::new(1.0),
                w_log: std::cell::Cell::new(w),
                h_log: std::cell::Cell::new(h),
                maximized: std::cell::Cell::new(false),
                last_hmon: std::cell::Cell::new(0),
                restoring_hmon: std::cell::Cell::new(0),
                was_minimized: std::cell::Cell::new(false),
                hdr_drag_max_x: std::cell::Cell::new(w as f32 - 380.0),
                nav_tog_rect: std::cell::Cell::new(HitRect::new(0.0, 0.0, 0.0, 0.0)),
                is_recording: std::cell::Cell::new(false),
                max_btn_rect: std::cell::Cell::new(HitRect::new((w - 78) as f32, 8.0, 34.0, 32.0)),
                nc_max_pressed: std::cell::Cell::new(false),
                tracking_mouse: std::cell::Cell::new(false),
                releasing_capture: std::cell::Cell::new(false),
                in_dpi_change: std::cell::Cell::new(false),
                dpi_paint_skip: std::cell::Cell::new(false),
                cursor_kind: std::cell::Cell::new(0),
            });
            struct NewSettingsGuard(HWND, HICON);
            impl Drop for NewSettingsGuard {
                fn drop(&mut self) {
                    if !self.0.0.is_null() {
                        unsafe {
                            let _ = DestroyWindow(self.0);
                        }
                    }
                    if !self.1.0.is_null() {
                        unsafe {
                            let _ = DestroyIcon(self.1);
                        }
                    }
                }
            }
            let hwnd = match CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
                100,
                100,
                w,
                h,
                None,
                None,
                hinst,
                Some(Box::into_raw(ud) as *const _),
            ) {
                Ok(h) => h,
                Err(e) => {
                    if !icon_small.0.is_null() {
                        let _ = DestroyIcon(icon_small);
                    }
                    return Err(e);
                }
            };
            let mut guard = NewSettingsGuard(hwnd, icon_small);
            const WM_SETICON_MSG: u32 = 0x0080;
            if !icon_big.0.is_null() {
                let _ = SendMessageW(hwnd, WM_SETICON_MSG, WPARAM(1), LPARAM(icon_big.0 as isize));
            }
            if !icon_small.0.is_null() {
                let _ = SendMessageW(hwnd, WM_SETICON_MSG, WPARAM(0), LPARAM(icon_small.0 as isize));
            }
            let surface = DCompSurface::new_popup_buffered(engine, hwnd, 1, 1, 3)?;
            guard.0 = HWND::default();
            guard.1 = HICON::default();
            let _ = ShowWindow(hwnd, SW_HIDE);
            Ok(Self {
                hwnd,
                manager_page: None,
                manager_parent_scroll: 0.0,
                profile_confirmation_origin: None,
                profile_page: Default::default(),
                component_page: Default::default(),
                surface,
                surface_gen: 0,
                visible: false,
                maximized: false,
                tab: SettingsTab::Material,
                wallpaper_cache: None,
                wallpaper_mon_key: String::new(),
                wallpaper_retry_at: None,
                wallpaper_last_probe: None,
                wallpaper_dirty: true,
                detail_zoom: None,
                hits: Vec::new(),
                hovered: None,
                pressed: None,
                pressed_act: None,
                dragging_slider: None,
                recording: None,
                center_scroll_y: 0.0,
                center_content_h: 0.0,
                nav_scroll_y: 0.0,
                nav_content_h: 0.0,
                inspector_scroll_y: 0.0,
                inspector_content_h: 0.0,
                last_cursor: (0.0, 0.0),
                scale: 1.0,
                display_hz: max_display_refresh_hz(),
                pos_x: 100,
                pos_y: 100,
                has_custom_pos: false,
                has_custom_size: false,
                w_log: w,
                h_log: h,
                w_px: w,
                h_px: h,
                icons: IconCache::new(),
                preview_apps: Vec::new(),
                monitors_cache: enumerate_monitors(),
                preview_cursor_x: None,
                preview_springs: (0..PREVIEW_ICON_COUNT)
                    .map(|_| Spring::with_params(1.0, 0.21, 0.04))
                    .collect(),
                preview_scales: vec![1.0; PREVIEW_ICON_COUNT],
                preview_bounces: vec![0.0; PREVIEW_ICON_COUNT],
                preview_bounce_phase: vec![0.0; PREVIEW_ICON_COUNT],
                preview_hover_slot: None,
                preview_hover_dwell_sec: 0.0,
                preview_hover_phase_sec: 0.0,
                preview_hover_intensity: vec![0.0; PREVIEW_ICON_COUNT],
                preview_zone: None,
                preview_origin_x: 0.0,
                preview_pitch: 32.0,
                preview_icon_count: PREVIEW_ICON_COUNT,
                curve_play_t: None,
                popup_demo_spring: Spring::pop(0.0),
                popup_demo_active: false,
                popup_demo_hold: 0.0,
                alert_demo_started: None,
                win_anim_demo_t: None,
                hover_bounce_demo_sec: 0.0,
                notif_motion_demo_t: None,
                active_dim_hint: None,
                anim_timer_active: false,
                vsync_driven: false,
                last_anim_tick: Instant::now(),
                dt_carry_sec: 0.0,
                last_slider_preview_at: None,
                pending_slider_preview: false,
                saved_baseline: None,
                saved_flash_until: None,
                save_error_msg: None,
                pending_close_confirm: false,
                undo_stack: Vec::new(),
                undo_toast_remaining_sec: 0.0,
                undo_toast_paused: false,
                undo_toast_last_tick: None,
                undo_pill_rect: None,
                cursor_in_window: false,
                autosave_pending: false,
                persist_on_autosave: !cfg!(test),
                slider_drag_snapshot: None,
                notif_sub_tab: NotifSubTab::Banner,
                notif_preview_sample: NotifPreviewSample::Standard,
                notif_preview_pinned: false,
                live_panel_preview: None,
                expanded_accordions: std::collections::HashSet::new(),
                last_close_bar_reserved: 0.0,
                last_err_bar_reserved: 0.0,
                last_mat_sig: std::cell::Cell::new(None),
                icon_big,
                icon_small,
                running_exes: Vec::new(),
                taskbar_drawings: TaskbarDrawingStatus::default(),
                allows_replacement: true,
                open_combo: None,
                open_combo_popup_rect: None,
                open_combo_trigger_rect: None,
                popup_hit_start: None,
                live_sys: Arc::new(SystemState::default()),
                navigation_layout: NavigationLayout::default(),
                navigation_resize: None,
                nav_divider_hovered: false,
                search_focused: false,
                search_query: String::new(),
                search_sel_idx: 0,
                search_box_rect: None,
                search_popup_rect: None,
                search_hit_start: None,
                search_jump_banner: None,
                pending_scroll_bottom: false,
                update_status: Arc::new(Mutex::new(UpdateStatus::Idle)),
                info_modal: None,
                keyboard_popup: Default::default(),
                modal_scroll_y: 0.0,
                modal_max_scroll: 0.0,
                modal_card_rect: None,
                modal_hit_start: None,
                copied_diag_until: None,
                ime_profiles_cache: Vec::new(),
                ime_icons: ImeIconCache::new(),
                ime_feedback: None,
                ime_restarting: Arc::new(AtomicBool::new(false)),
                ime_restart_result: Arc::new(Mutex::new(None)),
                reorder_drag: None,
                reorder_list_meta: None,
                default_cfg: Config::default_for_current_system(),
                ui_anim: UiAnimState::default(),
            })
        }
    }

    pub fn set_session(&mut self, allows_replacement: bool) {
        self.allows_replacement = allows_replacement;
    }

    pub fn snapshot_update_status(&self) -> UpdateStatus {
        self.update_status
            .lock()
            .map(|g| g.clone())
            .unwrap_or(UpdateStatus::Idle)
    }

    pub fn set_update_status_and_redraw(
        &mut self,
        status: UpdateStatus,
        engine: &RenderEngine,
        cfg: &Config,
    ) {
        if let Ok(mut g) = self.update_status.lock() {
            *g = status;
        }
        if self.visible {
            self.render_and_present(engine, cfg);
        }
    }

    pub fn open_updates_changelog(&mut self, engine: &RenderEngine, cfg: &Config) {
        self.show_tab(engine, cfg, SettingsTab::Updates);
        self.info_modal = Some(InfoModalKind::Changelog);
        self.modal_scroll_y = 0.0;
        self.open_combo = None;
        self.hovered = None;
        if self.visible {
            self.render_and_present(engine, cfg);
        }
    }

    pub fn set_taskbar_drawings(&mut self, native: usize, hosted: usize) -> bool {
        self.set_taskbar_drawing_status(TaskbarDrawingStatus {
            native,
            hosted,
            blocked_uipi: false,
            names: Vec::new(),
        })
    }

    pub fn set_taskbar_drawing_status(&mut self, next: TaskbarDrawingStatus) -> bool {
        let changed = self.taskbar_drawings != next;
        self.taskbar_drawings = next;
        changed
    }

    pub fn set_live_system_state(&mut self, sys: impl Into<Arc<SystemState>>) {
        self.live_sys = sys.into();
    }

    pub fn sync_external_saved(&mut self, saved: &Config) {
        if let Some(ref mut base) = self.saved_baseline {
            base.dnd_enabled = saved.dnd_enabled;
            base.night_light_enabled = saved.night_light_enabled;
            base.pinned_tray_apps = saved.pinned_tray_apps.clone();
            base.hidden_tray_apps = saved.hidden_tray_apps.clone();
            base.disabled_taskbar_components.clone_from(&saved.disabled_taskbar_components);
            base.tray_order = saved.tray_order.clone();
            base.pinned_order = saved.pinned_order.clone();
            base.taskbar_order = saved.taskbar_order.clone();
            base.app_order_moves = saved.app_order_moves.clone();
            base.start_all_apps_grid = saved.start_all_apps_grid;
            base.sync_start_pins_from(saved);
            base.quick_tiles = saved.quick_tiles.clone();
            base.bar_style = saved.bar_style;
            base.show_sys_monitor = saved.show_sys_monitor;
            base.sys_monitor_metrics = saved.sys_monitor_metrics.clone();
            base.sys_monitor_layout = saved.sys_monitor_layout;
            base.hide_native_taskbar = saved.hide_native_taskbar;
            base.notif_takeover_sound_preset = saved.notif_takeover_sound_preset;
            base.notif_takeover_custom_sound_path = saved.notif_takeover_custom_sound_path.clone();
        }
    }

    pub fn sync_layout_baseline(&mut self, layout: &crate::profiles::Layout) {
        if let Some(base) = &mut self.saved_baseline {
            layout.apply_to(base);
        }
    }

    pub fn active_tab(&self) -> SettingsTab {
        self.tab
    }

    pub fn is_minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd).as_bool() }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn live_preview_kind_for(&self) -> Option<SettingsLivePreview> {
        if self.manager_page.is_some() {
            return None;
        }
        match self.tab {
            SettingsTab::StartMenu => Some(SettingsLivePreview::StartMenu),
            SettingsTab::QuickSettings => Some(SettingsLivePreview::QuickSettings),
            SettingsTab::Clock => Some(SettingsLivePreview::Calendar),
            SettingsTab::Notifications if self.notif_sub_tab == NotifSubTab::Center => {
                Some(SettingsLivePreview::Notifications)
            }
            SettingsTab::Monitor => Some(SettingsLivePreview::MonitorPanel),
            _ => None,
        }
    }

    pub fn live_panel_preview(&self) -> Option<SettingsLivePreview> {
        self.live_panel_preview
    }

    pub fn sync_live_panel_preview(
        &mut self,
        active: Option<SettingsLivePreview>,
        engine: &RenderEngine,
        cfg: &Config,
    ) {
        if self.live_panel_preview != active {
            self.live_panel_preview = active;
            if self.visible && !self.is_minimized() {
                self.render_and_present(engine, cfg);
            }
        }
    }

    pub fn active_edge_trigger_preview(&self, cfg: &Config) -> Option<i32> {
        if self.visible
            && self.tab == SettingsTab::AutoHide
            && self.dragging_slider == Some(SettingAct::AutoHideTriggerPx)
        {
            Some(cfg.auto_hide_trigger_px)
        } else {
            None
        }
    }

    pub fn save_error_msg(&self) -> Option<&str> {
        self.save_error_msg.as_deref()
    }

    pub fn set_save_error(&mut self, msg: Option<String>) {
        self.save_error_msg = msg;
    }

    pub fn set_save_error_and_redraw(
        &mut self,
        msg: Option<String>,
        engine: &RenderEngine,
        cfg: &Config,
    ) {
        self.save_error_msg = msg;
        self.clamp_scrolls_for_current_viewport();
        if self.visible && !self.is_minimized() {
            self.render_and_present(engine, cfg);
        }
    }

    #[cfg(test)]
    pub(crate) fn render_readme_preview(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> windows::core::Result<&DCompSurface> {
        self.surface.resize(self.w_px, self.h_px)?;
        self.surface_gen = self.surface.device_generation;
        self.tab = SettingsTab::Material;
        self.display_hz = 60;
        self.saved_baseline = Some(cfg.clone());
        self.wallpaper_cache = Some(WallpaperSnapshot {
            bmp: None,
            bmp_blur_light: None,
            bmp_blur_heavy: None,
            fallback_color: Rgba::new(137, 172, 215, 1.0),
            fit: crate::render::WallpaperFit::Fill,
            key: "readme-preview".into(),
        });
        self.wallpaper_dirty = false;
        self.wallpaper_retry_at = None;
        self.render(engine, cfg);
        Ok(&self.surface)
    }

    pub fn self_test_render_all_tabs(&mut self, engine: &RenderEngine, cfg: &Config) -> bool {
        self.saved_baseline = Some(cfg.clone());
        self.monitors_cache = enumerate_monitors();
        self.refresh_ime_profiles_cache(cfg);
        for tab in [
            SettingsTab::Material,
            SettingsTab::Shape,
            SettingsTab::Taskbar,
            SettingsTab::StartMenu,
            SettingsTab::Tray,
            SettingsTab::QuickSettings,
            SettingsTab::Clock,
            SettingsTab::Notifications,
            SettingsTab::Monitor,
            SettingsTab::Ime,
            SettingsTab::Interaction,
            SettingsTab::AutoHide,
            SettingsTab::MultiMonitor,
            SettingsTab::Hotkeys,
            SettingsTab::System,
            SettingsTab::Updates,
            SettingsTab::About,
        ] {
            self.tab = tab;
            self.render(engine, cfg);
            if !self.surface.present_clean() {
                self.render(engine, cfg);
                if !self.surface.present_clean() {
                    return false;
                }
            }
        }
        true
    }

    fn commit_save(&mut self, cfg: &mut Config) -> CommitOutcome {
        let prev_auto = self
            .saved_baseline
            .as_ref()
            .map(|b| b.autostart)
            .unwrap_or_else(crate::native::is_autostart_enabled);
        let lang = Lang::resolve(cfg.language);
        let want_auto = cfg.autostart;
        let mut committed = cfg.clone();
        committed.autostart = prev_auto;

        if let Err(err) = committed.save() {
            self.save_error_msg = Some(if lang == Lang::ZhCn {
                format!("保存配置失败: {err}")
            } else {
                format!("Save failed: {err}")
            });
            return CommitOutcome::Failed;
        }
        self.saved_baseline = Some(committed.clone());

        if want_auto != prev_auto {
            let reg_res = set_autostart_registry(want_auto);
            let actual_res = crate::native::try_is_autostart_enabled();
            let reg_ok = reg_res.is_ok() && matches!(actual_res, Ok(v) if v == want_auto);
            if !reg_ok {
                // Keep user's autostart draft and previous committed baseline intact so error stays visible.
                self.saved_flash_until = None;
                self.pending_close_confirm = false;
                self.save_error_msg = Some(if lang == Lang::ZhCn {
                    "其余设置已保存，但开机启动注册表写入或校验失败".to_string()
                } else {
                    "Settings saved, but autostart registry write/verify failed".to_string()
                });
                self.clamp_scrolls_for_current_viewport();
                return CommitOutcome::PartialAutostartFailed;
            }
            committed.autostart = want_auto;
            if let Err(err) = committed.save() {
                let rollback_ok = set_autostart_registry(prev_auto).is_ok()
                    && matches!(crate::native::try_is_autostart_enabled(), Ok(v) if v == prev_auto);
                self.saved_flash_until = None;
                self.pending_close_confirm = false;
                if rollback_ok {
                    self.save_error_msg = Some(if lang == Lang::ZhCn {
                        format!("开机启动配置写盘失败，已回滚注册表: {err}")
                    } else {
                        format!("Autostart config write failed; registry rolled back: {err}")
                    });
                } else {
                    let live_state = match crate::native::try_is_autostart_enabled() {
                        Ok(true) => if lang == Lang::ZhCn { "已开启" } else { "enabled" },
                        Ok(false) => if lang == Lang::ZhCn { "未开启" } else { "disabled" },
                        Err(_) => if lang == Lang::ZhCn { "未知" } else { "unknown" },
                    };
                    self.save_error_msg = Some(if lang == Lang::ZhCn {
                        format!("开机启动写盘与回滚均失败（当前系统注册表状态: {live_state}），请重试保存: {err}")
                    } else {
                        format!("Autostart write & rollback failed (live registry: {live_state}), please retry save: {err}")
                    });
                }
                self.clamp_scrolls_for_current_viewport();
                return CommitOutcome::PartialAutostartFailed;
            }
            self.saved_baseline = Some(committed);
        }

        self.save_error_msg = None;
        self.saved_flash_until = Some(Instant::now() + std::time::Duration::from_secs(2));
        self.pending_close_confirm = false;
        self.clamp_scrolls_for_current_viewport();
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_FLASH, 2100, None);
        }
        CommitOutcome::FullSaved
    }

    fn apply_commit_outcome(
        &mut self,
        engine: &RenderEngine,
        cfg: &mut Config,
        close_on_full: bool,
    ) -> SettingsSideEffect {
        match self.commit_save(cfg) {
            CommitOutcome::FullSaved => {
                if close_on_full {
                    self.hide();
                } else {
                    let cur = self.cursor_in_window.then_some(self.last_cursor);
                    self.refresh_undo_toast_pause(cur, cfg.animations_enabled);
                    self.sync_undo_toast_timer(cfg.animations_enabled);
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                }
                SettingsSideEffect::ConfigSaved
            }
            CommitOutcome::PartialAutostartFailed => {
                let cur = self.cursor_in_window.then_some(self.last_cursor);
                self.refresh_undo_toast_pause(cur, cfg.animations_enabled);
                self.sync_undo_toast_timer(cfg.animations_enabled);
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                self.saved_baseline
                    .clone()
                    .map(SettingsSideEffect::PartialSaved)
                    .unwrap_or(SettingsSideEffect::None)
            }
            CommitOutcome::Failed => {
                let cur = self.cursor_in_window.then_some(self.last_cursor);
                self.refresh_undo_toast_pause(cur, cfg.animations_enabled);
                self.sync_undo_toast_timer(cfg.animations_enabled);
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
        }
    }

    fn is_dirty(&self, cfg: &Config) -> bool {
        self.saved_baseline
            .as_ref()
            .map(|b| !b.approx_eq(cfg))
            .unwrap_or(false)
    }

    pub(super) fn tab_has_preview(&self, tab: SettingsTab) -> bool {
        matches!(
            tab,
            SettingsTab::Material | SettingsTab::Shape | SettingsTab::Taskbar
        ) || (tab == SettingsTab::Notifications && self.notif_sub_tab == NotifSubTab::Banner)
    }

    pub(super) fn is_undo_toast_visible(&self) -> bool {
        !self.undo_stack.is_empty() && self.undo_toast_remaining_sec > 0.0
    }

    pub(super) fn undo_toast_progress(&self) -> f32 {
        (self.undo_toast_remaining_sec / UNDO_TOAST_DURATION_SEC).clamp(0.0, 1.0)
    }

    pub(super) fn is_undo_focused(&self) -> bool {
        !self.hwnd.0.is_null()
            && crate::accessibility::focused_key(self.hwnd).as_deref() == Some("Undo#0")
    }

    fn adjust_hover_for_undo_visibility(&mut self, became_visible: bool) {
        if became_visible {
            if self.hits.iter().all(|h| h.act != SettingAct::Undo) {
                if let Some(min_idx) = self
                    .hits
                    .iter()
                    .position(|h| matches!(h.act, SettingAct::Minimize))
                {
                    if let Some(h) = self.hovered {
                        if h >= min_idx {
                            self.hovered = Some(h + 1);
                        }
                    }
                    if let Some(p) = self.pressed {
                        if p >= min_idx {
                            self.pressed = Some(p + 1);
                        }
                    }
                }
            }
        } else if let Some(undo_idx) = self.hits.iter().position(|h| h.act == SettingAct::Undo) {
            self.hovered = match self.hovered {
                Some(h) if h == undo_idx => None,
                Some(h) if h > undo_idx => Some(h - 1),
                other => other,
            };
            self.pressed = match self.pressed {
                Some(p) if p == undo_idx => None,
                Some(p) if p > undo_idx => Some(p - 1),
                other => other,
            };
        }
    }

    pub(super) fn arm_undo_toast(&mut self) {
        let was_visible = self.is_undo_toast_visible();
        self.undo_toast_remaining_sec = UNDO_TOAST_DURATION_SEC;
        self.undo_toast_last_tick = Some(Instant::now());
        if !was_visible && self.is_undo_toast_visible() {
            self.adjust_hover_for_undo_visibility(true);
        }
    }

    pub(super) fn dismiss_undo_toast(&mut self) {
        let was_visible = self.is_undo_toast_visible();
        self.undo_toast_remaining_sec = 0.0;
        self.undo_toast_paused = false;
        self.undo_toast_last_tick = None;
        self.undo_pill_rect = None;
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_UNDO_TOAST);
            }
        }
        if was_visible {
            self.adjust_hover_for_undo_visibility(false);
        }
    }

    pub(super) fn step_undo_toast_dt(&mut self, dt: f32) -> bool {
        if !self.is_undo_toast_visible() {
            self.undo_toast_remaining_sec = 0.0;
            self.undo_toast_paused = false;
            self.undo_toast_last_tick = None;
            return false;
        }
        if self.autosave_pending || self.undo_toast_paused {
            self.undo_toast_last_tick = Some(Instant::now());
            return false;
        }
        let next = (self.undo_toast_remaining_sec - dt.max(0.0)).max(0.0);
        if next <= 0.0 {
            self.dismiss_undo_toast();
            return false;
        }
        self.undo_toast_remaining_sec = next;
        self.undo_toast_last_tick = Some(Instant::now());
        true
    }

    pub(super) fn sync_undo_toast_timer(&mut self, animations_enabled: bool) {
        if !self.is_undo_toast_visible()
            || self.undo_toast_paused
            || self.autosave_pending
            || !self.visible
            || self.is_minimized()
        {
            if !self.hwnd.0.is_null() {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_UNDO_TOAST);
                }
            }
            return;
        }
        self.undo_toast_last_tick = Some(Instant::now());
        if animations_enabled {
            if !self.hwnd.0.is_null() {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_UNDO_TOAST);
                }
            }
            self.ensure_anim_timer();
        } else if !self.hwnd.0.is_null() {
            let ms = (self.undo_toast_remaining_sec * 1000.0)
                .ceil()
                .clamp(50.0, 60_000.0) as u32;
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_UNDO_TOAST, ms, None);
            }
        }
    }

    pub(super) fn refresh_undo_toast_pause(
        &mut self,
        cursor: Option<(f32, f32)>,
        animations_enabled: bool,
    ) -> bool {
        if !self.is_undo_toast_visible() {
            let changed = self.undo_toast_paused;
            self.undo_toast_paused = false;
            return changed;
        }
        let cursor_on_pill = cursor.is_some_and(|(x, y)| {
            self.info_modal.is_none()
                && !self.search_popup_rect.is_some_and(|r| r.contains(x, y))
                && !self.open_combo_popup_rect.is_some_and(|r| r.contains(x, y))
                && self.undo_pill_rect.is_some_and(|r| r.contains(x, y))
        });
        let want_paused = cursor_on_pill || self.is_undo_focused();
        if want_paused == self.undo_toast_paused {
            return false;
        }
        if !animations_enabled && !self.undo_toast_paused && !self.autosave_pending {
            if let Some(prev) = self.undo_toast_last_tick {
                let elapsed = Instant::now().saturating_duration_since(prev).as_secs_f32();
                if !self.step_undo_toast_dt(elapsed) {
                    return true;
                }
            }
        }
        self.undo_toast_paused = want_paused;
        self.sync_undo_toast_timer(animations_enabled);
        true
    }

    pub(super) fn push_undo_snapshot(&mut self, prev: &Config) {
        if self.undo_stack.last().is_some_and(|last| last.approx_eq(prev)) {
            return;
        }
        if self.undo_stack.len() >= 24 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(prev.clone());
        self.arm_undo_toast();
    }

    pub(super) fn schedule_autosave(&mut self) {
        self.autosave_pending = true;
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_AUTOSAVE, 320, None);
        }
    }

    pub(super) fn flush_autosave(
        &mut self,
        engine: &RenderEngine,
        cfg: &mut Config,
        close_on_full: bool,
    ) -> SettingsSideEffect {
        self.autosave_pending = false;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_AUTOSAVE);
        }
        if !self.persist_on_autosave {
            self.saved_baseline = Some(cfg.clone());
            self.save_error_msg = None;
            self.saved_flash_until = Some(Instant::now() + std::time::Duration::from_secs(2));
            if close_on_full {
                self.hide();
            } else {
                let cur = self.cursor_in_window.then_some(self.last_cursor);
                self.refresh_undo_toast_pause(cur, cfg.animations_enabled);
                self.sync_undo_toast_timer(cfg.animations_enabled);
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
            }
            return SettingsSideEffect::ConfigSaved;
        }
        self.apply_commit_outcome(engine, cfg, close_on_full)
    }

    pub fn set_preview_apps(&mut self, apps: Vec<(String, String, isize)>) {
        self.preview_apps = apps;
    }

    pub fn show_tab(&mut self, engine: &RenderEngine, cfg: &Config, tab: SettingsTab) {
        self.leave_manager();
        if self.tab != tab {
            self.center_scroll_y = 0.0;
            self.inspector_scroll_y = 0.0;
            self.open_combo = None;
            self.dragging_slider = None;
            self.cancel_navigation_resize();
            self.info_modal = None;
            self.modal_scroll_y = 0.0;
            unsafe {
                if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.hwnd {
                    let _ = ReleaseCapture();
                }
            }
        }
        self.tab = tab;
        self.hovered = None;
        self.pressed = None;
        self.pressed_act = None;
        if tab == SettingsTab::Updates {
            self.maybe_auto_check_updates(cfg);
        }
        self.show(engine, cfg);
    }

    fn maybe_auto_check_updates(&mut self, cfg: &Config) {
        let should_run = self
            .update_status
            .lock()
            .map(|g| matches!(*g, UpdateStatus::NotConfigured | UpdateStatus::Idle))
            .unwrap_or(false);
        if should_run {
            if let Some(ready) = restore_pending_update(cfg.update_channel) {
                if let Ok(mut g) = self.update_status.lock() {
                    *g = ready;
                }
                return;
            }
            let norm_repo = resolve_update_repo(&cfg.github_repo);
            if cfg.update_auto_check {
                start_github_update_check(
                    norm_repo,
                    cfg.update_channel,
                    Lang::resolve(cfg.language),
                    self.hwnd,
                    Arc::clone(&self.update_status),
                );
            } else if let Ok(mut g) = self.update_status.lock() {
                *g = UpdateStatus::Idle;
            }
        }
    }

    fn apply_material_if_needed(&self, dark: bool) {
        let sig = (dark, !self.maximized);
        let shown = unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() };
        if !self.visible || !shown {
            self.last_mat_sig.set(None);
            return;
        }
        if self.last_mat_sig.get() != Some(sig) {
            apply_window_material(self.hwnd, sig.0, BackdropMaterial::Mica, sig.1);
            self.last_mat_sig.set(Some(sig));
        }
    }

    pub fn sync_theme(&self, cfg: &Config) {
        self.apply_material_if_needed(cfg.is_dark());
    }

    fn refresh_ime_profiles_cache(&mut self, cfg: &Config) {
        self.ime_profiles_cache = enumerate_all_installed_ime_profiles_ordered(&cfg.ime_order);
    }

    pub fn show(&mut self, engine: &RenderEngine, cfg: &Config) {
        if !self.visible {
            self.saved_baseline = Some(cfg.clone());
            self.pending_close_confirm = false;
            self.undo_stack.clear();
            self.dismiss_undo_toast();
            self.cursor_in_window = false;
            self.autosave_pending = false;
            self.slider_drag_snapshot = None;
        }
        self.monitors_cache = enumerate_monitors();
        self.running_exes = crate::native::list_running_app_exes();
        self.refresh_ime_profiles_cache(cfg);
        self.ime_feedback = None;
        let primary = self.monitors_cache.first().cloned();
        let target_mon = unsafe {
            let hmon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST).0 as isize;
            self.monitors_cache
                .iter()
                .find(|m| m.handle == hmon)
                .cloned()
                .or_else(|| {
                    let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *const WndUd;
                    let saved_h = if !ptr.is_null() {
                        (*ptr).last_hmon.get()
                    } else {
                        0
                    };
                    self.monitors_cache
                        .iter()
                        .find(|m| m.handle == saved_h)
                        .cloned()
                })
                .or_else(|| primary.clone())
        };
        let was_iconic = unsafe { IsIconic(self.hwnd).as_bool() };
        self.maximized = if was_iconic {
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            unsafe {
                GetWindowPlacement(self.hwnd, &mut wp).is_ok()
                    && (wp.flags.0 & WPF_RESTORETOMAXIMIZED.0) != 0
            }
        } else {
            unsafe { IsZoomed(self.hwnd).as_bool() }
        };
        let mon_for_scale = if self.visible || self.maximized || was_iconic || self.has_custom_pos {
            target_mon.as_ref().or(primary.as_ref())
        } else {
            primary.as_ref()
        };
        let win_dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.scale = if win_dpi >= 96 && !was_iconic && (self.visible || self.maximized) {
            (win_dpi as f32 / 96.0).max(1.0)
        } else {
            mon_for_scale.map(|m| m.scale()).unwrap_or(1.0)
        };
        self.display_hz = mon_for_scale
            .map(|m| m.refresh_hz.max(60))
            .unwrap_or_else(max_display_refresh_hz);

        if self.maximized {
            let (mut cw, mut ch) = (0i32, 0i32);
            if !was_iconic {
                unsafe {
                    let mut cli = RECT::default();
                    if GetClientRect(self.hwnd, &mut cli).is_ok() {
                        cw = cli.right - cli.left;
                        ch = cli.bottom - cli.top;
                    }
                }
            }
            if cw <= 1 || ch <= 1 {
                let mut work_rc = mon_for_scale.map(|m| m.bounds).unwrap_or(RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                });
                if let Some(m) = mon_for_scale {
                    let mut mi = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if unsafe { GetMonitorInfoW(HMONITOR(m.handle as *mut _), &mut mi).as_bool() } {
                        work_rc = mi.rcWork;
                    }
                }
                cw = (work_rc.right - work_rc.left).max(1);
                ch = (work_rc.bottom - work_rc.top).max(1);
            }
            self.w_px = cw;
            self.h_px = ch;
            self.w_log = ((cw as f32) / self.scale).floor().max(1.0) as i32;
            self.h_log = ((ch as f32) / self.scale).floor().max(1.0) as i32;
            let _ = self.surface.resize(cw, ch);
        } else {
            let mut work_rc = mon_for_scale.map(|m| m.bounds).unwrap_or(RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            });
            if let Some(m) = mon_for_scale {
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if unsafe { GetMonitorInfoW(HMONITOR(m.handle as *mut _), &mut mi).as_bool() } {
                    work_rc = mi.rcWork;
                }
            }
            let work_w = (work_rc.right - work_rc.left).max(1);
            let work_h = (work_rc.bottom - work_rc.top).max(1);
            let (fit_w, fit_h) = Self::fit_size_in_work_px(work_w, work_h, self.scale);
            let w = if !self.has_custom_size {
                (1220.0 * self.scale).round() as i32
            } else {
                self.w_px
            }
            .clamp(1, fit_w);
            let h = if !self.has_custom_size {
                (790.0 * self.scale).round() as i32
            } else {
                self.h_px
            }
            .clamp(1, fit_h);
            self.w_px = w;
            self.h_px = h;
            self.w_log = ((w as f32) / self.scale).floor().max(1.0) as i32;
            self.h_log = ((h as f32) / self.scale).floor().max(1.0) as i32;
            if !self.has_custom_pos {
                self.pos_x = work_rc.left + (work_w - w) / 2;
                self.pos_y = work_rc.top + (work_h - h) / 2;
                self.has_custom_pos = true;
            }
            let pad_x = if w + 16 <= work_w { 8 } else { 0 };
            let pad_y = if h + 16 <= work_h { 8 } else { 0 };
            let min_x = work_rc.left + pad_x;
            let min_y = work_rc.top + pad_y;
            let max_x = (work_rc.right - w - pad_x).max(min_x);
            let max_y = (work_rc.bottom - h - pad_y).max(min_y);
            self.pos_x = self.pos_x.clamp(min_x, max_x);
            self.pos_y = self.pos_y.clamp(min_y, max_y);
            let _ = self.surface.resize(w, h);
        }

        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WndUd;
            if !ptr.is_null() {
                (*ptr).scale.set(self.scale);
                (*ptr).w_log.set(self.w_log);
                (*ptr).h_log.set(self.h_log);
                (*ptr).maximized.set(self.maximized);
                if let Some(m) = mon_for_scale {
                    (*ptr).last_hmon.set(m.handle);
                }
            }
        }
        self.render(engine, cfg);
        if !self.present_show(true, cfg.is_dark()) {
            self.render(engine, cfg);
            let _ = self.present_show(true, cfg.is_dark());
        }
    }

    pub fn hide(&mut self) {
        self.keyboard_popup = Default::default();
        self.notif_preview_pinned = false;
        self.live_panel_preview = None;
        self.autosave_pending = false;
        self.slider_drag_snapshot = None;
        self.dismiss_undo_toast();
        self.saved_flash_until = None;
        self.cursor_in_window = false;
        crate::accessibility::clear_focus(self.hwnd);
        self.leave_manager();
        if self.visible {
            self.visible = false;
            self.last_mat_sig.set(None);
            self.recording = None;
            self.hovered = None;
            self.pressed = None;
            self.pressed_act = None;
            self.dragging_slider = None;
            self.cancel_navigation_resize();
            self.reorder_drag = None;
            self.reorder_list_meta = None;
            self.detail_zoom = None;
            self.active_dim_hint = None;
            self.info_modal = None;
            self.modal_scroll_y = 0.0;
            self.search_focused = false;
            self.search_popup_rect = None;
            self.search_hit_start = None;
            self.pending_scroll_bottom = false;
            self.preview_cursor_x = None;
            self.preview_hover_slot = None;
            self.ui_anim.clear_page_controls();
            self.stop_anim_timer();
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_FLASH);
                let _ = KillTimer(self.hwnd, TIMER_WALLPAPER_RETRY);
                let _ = KillTimer(self.hwnd, TIMER_AUTOSAVE);
                let _ = ReleaseCapture();
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.wallpaper_cache = None;
        self.wallpaper_dirty = true;
        self.wallpaper_last_probe = None;
        self.wallpaper_retry_at = None;
        self.icons.clear();
        self.ime_icons.clear();
        self.surface.shrink_for_hide();
    }

    fn fit_size_in_work_px(work_w: i32, work_h: i32, scale: f32) -> (i32, i32) {
        let work_w = work_w.max(1);
        let work_h = work_h.max(1);
        let sc = scale.max(1.0);
        let pad = (32.0 * sc).round() as i32;
        let fit_w = if work_w > pad + 64 {
            work_w - pad
        } else {
            (work_w - 8).max(1).min(work_w)
        };
        let fit_h = if work_h > pad + 64 {
            work_h - pad
        } else {
            (work_h - 8).max(1).min(work_h)
        };
        (fit_w.min(work_w), fit_h.min(work_h))
    }

    pub fn render_and_present(&mut self, engine: &RenderEngine, cfg: &Config) {
        let _ = self.render_and_present_checked(engine, cfg);
    }

    fn render_and_present_checked(&mut self, engine: &RenderEngine, cfg: &Config) -> bool {
        self.render(engine, cfg);
        let mut res = self.surface.end_and_present();
        if res.is_err() || self.surface.needs_recover_redraw {
            self.surface.needs_recover_redraw = false;
            self.render(engine, cfg);
            res = self.surface.end_and_present();
        }
        let ok = res.is_ok() && !self.surface.needs_recover_redraw;
        if self.surface.needs_recover_redraw {
            self.surface.needs_recover_redraw = false;
        }
        if cfg.animations_enabled && self.ui_anim.is_animating() {
            self.ensure_anim_timer();
        }
        ok
    }

    pub fn invalidate_wallpaper_cache(&mut self) {
        self.wallpaper_retry_at = None;
        self.wallpaper_dirty = true;
    }

    fn inspector_width(&self) -> f32 {
        let has_preview = self.tab_has_preview(self.tab);
        Self::compute_inspector_w(self.w_log as f32, has_preview)
    }

    fn navigation_width(&self) -> f32 {
        self.navigation_layout.width(self.w_log as f32, self.inspector_width())
    }

    fn navigation_viewport(height: f32, compact: bool) -> (f32, f32) {
        let search_height = if compact { 38.0 } else { 44.0 };
        let bottom = (height - 8.0).max(1.0);
        let top = (HEADER_H + search_height).min(bottom - 1.0);
        (top, bottom)
    }

    fn nav_divider_contains(&self, x: f32, y: f32) -> bool {
        self.w_log as f32 >= NAV_EXPAND_MIN_WINDOW_W
            && self.info_modal.is_none()
            && !self.pending_close_confirm
            && !self.search_popup_rect.is_some_and(|rect| rect.contains(x, y))
            && !self.open_combo_popup_rect.is_some_and(|rect| rect.contains(x, y))
            && y >= HEADER_H
            && y < self.h_log as f32
            && (x - self.navigation_width()).abs() <= NAV_DIVIDER_HIT_HALF_W
    }

    fn preview_navigation_resize(&mut self, resize: NavigationResize, pointer_x: f32) -> bool {
        let layout = resize.layout_at(pointer_x, self.w_log as f32, self.inspector_width());
        let changed = self.navigation_layout != layout;
        self.navigation_layout = layout;
        changed
    }

    fn cancel_navigation_resize(&mut self) {
        if let Some(resize) = self.navigation_resize.take() {
            self.navigation_layout = resize.original;
            unsafe {
                if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.hwnd {
                    let raw = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA);
                    if raw != 0 {
                        let ud = &*(raw as *const WndUd);
                        ud.releasing_capture.set(true);
                        let _ = ReleaseCapture();
                        ud.releasing_capture.set(false);
                    }
                }
            }
        }
        self.nav_divider_hovered = false;
    }

    fn compute_inspector_w(wf: f32, has_preview: bool) -> f32 {
        if !has_preview || wf < 1000.0 {
            0.0
        } else if wf < 1160.0 {
            312.0
        } else if wf < 1460.0 {
            INSPECTOR_W
        } else {
            (wf * 0.22).clamp(368.0, 420.0).round()
        }
    }

    fn compute_hero_stage_h(stage_w: f32, hf: f32) -> f32 {
        (stage_w * 0.56)
            .clamp(220.0, 480.0)
            .min((hf - HEADER_H - 188.0).max(200.0))
    }

    fn compute_adaptive_grid_cols(
        avail_w: f32,
        min_col_w: f32,
        max_cols: usize,
        gap: f32,
    ) -> usize {
        if max_cols <= 1 || avail_w <= min_col_w {
            return 1;
        }
        let fit = ((avail_w + gap) / (min_col_w + gap)).floor().max(1.0) as usize;
        fit.clamp(1, max_cols)
    }

    #[cfg(test)]
    fn compute_responsive_seg_rows(opt_count: usize, needed_w: f32, avail_w: f32) -> usize {
        if opt_count >= 3 && needed_w > avail_w * 0.96 {
            2
        } else {
            1
        }
    }

    pub(super) fn compute_seg_row_plan(
        measured: &[f32],
        avail_w: f32,
    ) -> Vec<std::ops::Range<usize>> {
        fn slice_needed_w(slice: &[f32]) -> f32 {
            slice
                .iter()
                .enumerate()
                .map(|(idx, &mw)| mw + 26.0 + if idx > 0 { 2.0 } else { 0.0 })
                .sum()
        }
        let n = measured.len();
        if n <= 1 || slice_needed_w(measured) <= avail_w * 0.98 {
            return vec![0..n];
        }
        if n == 2 {
            return if slice_needed_w(measured) > avail_w * 1.05 {
                vec![0..1, 1..2]
            } else {
                vec![0..2]
            };
        }
        let preferred_mid = (n + 1) / 2;
        let mut best_mid = preferred_mid;
        let mut best_max = f32::INFINITY;
        for mid in 1..n {
            let max_row = slice_needed_w(&measured[..mid]).max(slice_needed_w(&measured[mid..]));
            let tie_better = (max_row - best_max).abs() < 0.5
                && mid.abs_diff(preferred_mid) < best_mid.abs_diff(preferred_mid);
            if max_row + 0.5 < best_max || tie_better {
                best_max = max_row;
                best_mid = mid;
            }
        }
        if n == 3 && best_max > avail_w * 1.02 {
            vec![0..1, 1..2, 2..3]
        } else {
            vec![0..best_mid, best_mid..n]
        }
    }

    fn compute_stage_geom(center_x: f32, center_w: f32, has_preview: bool) -> (f32, f32) {
        let extra = if center_w >= 540.0 { ui_density().stage_pad_add } else { 0.0 };
        let c_pad_x = if center_w < 360.0 {
            10.0
        } else if center_w < 540.0 {
            16.0
        } else if center_w < 960.0 {
            28.0 + extra
        } else {
            40.0 + extra
        };
        let stage_max_w = if has_preview { 1080.0 } else { 940.0 };
        let stage_w = (center_w - c_pad_x * 2.0)
            .min(stage_max_w)
            .max(120.0)
            .min(center_w);
        let stage_x = center_x + ((center_w - stage_w) * 0.5).max(0.0);
        (stage_x, stage_w)
    }

    fn close_confirm_inner_w(center_x: f32, wf: f32) -> f32 {
        let avail_w = (wf - center_x).max(1.0);
        let pad_outer = if avail_w < 300.0 { 6.0 } else { 14.0 };
        let bw = (avail_w - pad_outer * 2.0).max(1.0).min(avail_w);
        let inner_pad = if bw < 260.0 { 8.0 } else { 10.0 };
        (bw - inner_pad * 2.0).max(1.0)
    }

    fn compute_close_confirm_layout(
        center_x: f32,
        wf: f32,
        hf: f32,
        save_w: f32,
        discard_w: f32,
        cancel_w: f32,
        prompt_single_w: f32,
        prompt_wrapped_h: f32,
    ) -> CloseConfirmLayout {
        let avail_w = (wf - center_x).max(1.0);
        let pad_outer = if avail_w < 300.0 { 6.0 } else { 14.0 };
        let bw = (avail_w - pad_outer * 2.0).max(1.0).min(avail_w);
        let bx = center_x + ((avail_w - bw) * 0.5).max(0.0);
        let inner_pad = if bw < 260.0 { 8.0 } else { 10.0 };
        let inner_x = bx + inner_pad;
        let inner_w = (bw - inner_pad * 2.0).max(1.0);
        let btn_gap = if bw < 260.0 { 6.0 } else { 8.0 };
        let row_btns_w = save_w + discard_w + cancel_w + btn_gap * 2.0;
        let bottom_margin = if hf < 240.0 { 4.0 } else { 8.0 };
        let max_bh = (hf - HEADER_H - bottom_margin - 4.0).max(40.0);

        if row_btns_w > inner_w {
            let top_pad = 6.0;
            let prompt_gap = 4.0;
            let row_gap = 4.0;
            let bot_pad = 6.0;
            let need_prompt_h = (prompt_wrapped_h.ceil() + 2.0).max(32.0);
            let chrome = top_pad + prompt_gap + row_gap + bot_pad;
            let mut btn_h = 22.0f32;
            if chrome + need_prompt_h + btn_h * 2.0 > max_bh {
                btn_h = ((max_bh - chrome - need_prompt_h) * 0.5).clamp(18.0, 22.0);
            }
            let bh = (chrome + need_prompt_h + btn_h * 2.0).clamp(56.0f32.min(max_bh), max_bh);
            let by = (hf - bh - bottom_margin).max(HEADER_H + 4.0);
            let row2_y = by + bh - bot_pad - btn_h;
            let row1_y = (row2_y - row_gap - btn_h).max(by + top_pad + 14.0);
            let prompt_y = by + top_pad;
            let prompt_h = (row1_y - prompt_y - prompt_gap).max(12.0);
            let r_save_cls = HitRect::new(inner_x, row1_y, inner_w, btn_h);
            let w_avail = (inner_w - btn_gap).max(2.0);
            let frac = (discard_w / (discard_w + cancel_w).max(1.0)).clamp(0.45, 0.62);
            let w_disc = (w_avail * frac).floor().max(1.0);
            let w_canc = (w_avail - w_disc).max(1.0);
            let r_discard = HitRect::new(inner_x, row2_y, w_disc, btn_h);
            let r_cancel = HitRect::new(inner_x + w_disc + btn_gap, row2_y, w_canc, btn_h);
            let prompt_rect = HitRect::new(inner_x, prompt_y, inner_w, prompt_h);
            CloseConfirmLayout {
                card: HitRect::new(bx, by, bw, bh),
                prompt_rect,
                r_save_cls,
                r_discard,
                r_cancel,
                wraps: true,
            }
        } else {
            let btn_h = 28.0;
            let prompt_x = bx + 14.0;
            let btns_left = inner_x + inner_w - row_btns_w;
            let avail_prompt_w = btns_left - prompt_x - 10.0;
            let stacked = avail_prompt_w < 110.0;
            let wraps = stacked || prompt_single_w > avail_prompt_w;
            let bh_raw: f32 = if stacked {
                (8.0 + (prompt_wrapped_h.ceil() + 2.0).max(34.0) + 6.0 + btn_h + 10.0).max(82.0)
            } else if wraps {
                58.0
            } else {
                46.0
            };
            let bh = bh_raw.min(max_bh);
            let by = (hf - bh - bottom_margin).max(HEADER_H + 4.0);
            let btn_y = if stacked {
                by + bh - btn_h - 10.0
            } else {
                by + (bh - btn_h) * 0.5
            };
            let r_cancel = HitRect::new(inner_x + inner_w - cancel_w, btn_y, cancel_w, btn_h);
            let r_discard = HitRect::new(r_cancel.x - btn_gap - discard_w, btn_y, discard_w, btn_h);
            let r_save_cls = HitRect::new(r_discard.x - btn_gap - save_w, btn_y, save_w, btn_h);
            let prompt_w = if stacked {
                (bw - 28.0).max(40.0)
            } else {
                (r_save_cls.x - prompt_x - 10.0).max(40.0)
            };
            let prompt_h = if stacked {
                (btn_y - (by + 8.0) - 2.0).max(14.0)
            } else if wraps {
                bh - 12.0
            } else {
                bh - 8.0
            };
            let prompt_rect = HitRect::new(
                prompt_x,
                if wraps { by + 8.0 } else { by + 4.0 },
                prompt_w,
                prompt_h,
            );
            CloseConfirmLayout {
                card: HitRect::new(bx, by, bw, bh),
                prompt_rect,
                r_save_cls,
                r_discard,
                r_cancel,
                wraps,
            }
        }
    }

    fn clamp_scrolls_for_current_viewport(&mut self) {
        let hf = self.h_log as f32;
        let (nav_top, nav_bottom) = Self::navigation_viewport(hf, self.navigation_width() < 100.0);
        self.nav_scroll_y = self
            .nav_scroll_y
            .clamp(0.0, (self.nav_content_h - (nav_bottom - nav_top)).max(0.0));
        let close_res = if self.pending_close_confirm {
            self.last_close_bar_reserved
        } else {
            0.0
        };
        let err_res = if self.save_error_msg.is_some() {
            self.last_err_bar_reserved
        } else {
            0.0
        };
        let c_vh = (hf - HEADER_H - close_res - err_res).max(1.0);
        let i_vh = (hf - HEADER_H - close_res).max(1.0);
        self.center_scroll_y = self
            .center_scroll_y
            .clamp(0.0, (self.center_content_h - c_vh).max(0.0));
        self.inspector_scroll_y = self
            .inspector_scroll_y
            .clamp(0.0, (self.inspector_content_h - i_vh).max(0.0));
    }

    pub fn set_vsync_driven(&mut self, enabled: bool) {
        self.vsync_driven = enabled;
        if enabled && self.anim_timer_active && !self.hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
            }
        }
    }

    pub fn is_animating(&self) -> bool {
        self.visible && !self.is_minimized() && self.anim_timer_active
    }

    pub fn display_hz(&self) -> u32 {
        self.display_hz
    }

    pub fn tick_vsync(&mut self, engine: &RenderEngine, cfg: &Config) -> (bool, SettingsSideEffect) {
        if !self.is_animating() {
            self.stop_anim_timer();
            return (false, SettingsSideEffect::None);
        }
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
            }
        }
        self.step_anim_frame(engine, cfg)
    }

    fn ensure_anim_timer(&mut self) {
        if !self.anim_timer_active && self.visible {
            self.anim_timer_active = true;
            self.last_anim_tick = Instant::now();
            self.dt_carry_sec = 0.0;
            if self.vsync_driven {
                if !self.hwnd.0.is_null() {
                    unsafe {
                        let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
                    }
                }
            } else {
                let interval = frame_interval_ms(self.display_hz);
                unsafe {
                    let _ = SetTimer(self.hwnd, TIMER_ANIM, interval, None);
                }
            }
        }
    }

    fn stop_anim_timer(&mut self) {
        self.dt_carry_sec = 0.0;
        if self.anim_timer_active {
            if !self.hwnd.0.is_null() {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_ANIM);
                }
            }
            self.anim_timer_active = false;
        }
    }

    fn present_show(&mut self, activate: bool, dark: bool) -> bool {
        let w = self.w_px.max(1);
        let h = self.h_px.max(1);
        let is_iconic = unsafe { IsIconic(self.hwnd).as_bool() };
        let present_ok = self.surface.end_and_present().is_ok();
        let recovered = self.surface.needs_recover_redraw;
        if recovered {
            self.surface.needs_recover_redraw = false;
        }
        let presented_ok = present_ok && !recovered;
        if !presented_ok {
            return false;
        }
        let mut swp_ok = true;
        unsafe {
            let ud_ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WndUd;
            if !ud_ptr.is_null() && (is_iconic || self.maximized) {
                let target = (*ud_ptr).last_hmon.get();
                if target != 0 {
                    (*ud_ptr).restoring_hmon.set(target);
                }
            }
            if is_iconic {
                let _ = ShowWindow(
                    self.hwnd,
                    if self.maximized { SW_MAXIMIZE } else { SW_RESTORE },
                );
            }
            if !self.maximized {
                let mut flags = if activate {
                    SET_WINDOW_POS_FLAGS(0)
                } else {
                    SWP_NOACTIVATE
                };
                if self.visible && !activate {
                    flags |= SWP_NOZORDER;
                }
                swp_ok = SetWindowPos(self.hwnd, HWND_NOTOPMOST, self.pos_x, self.pos_y, w, h, flags).is_ok();
            } else if !self.visible || activate {
                swp_ok = SetWindowPos(
                    self.hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | if activate {
                            SET_WINDOW_POS_FLAGS(0)
                        } else {
                            SWP_NOACTIVATE
                        },
                )
                .is_ok();
            }
            let _ = ShowWindow(
                self.hwnd,
                if self.maximized { SW_MAXIMIZE } else { SW_SHOW },
            );
            if !ud_ptr.is_null() {
                (*ud_ptr).restoring_hmon.set(0);
            }
            let now_visible = IsWindowVisible(self.hwnd).as_bool();
            let now_iconic = IsIconic(self.hwnd).as_bool();
            self.visible = now_visible;
            if activate && now_visible {
                crate::native::force_activate_window(self.hwnd);
            }
            if swp_ok && now_visible && !now_iconic {
                self.apply_material_if_needed(dark);
            } else {
                self.last_mat_sig.set(None);
            }
        }
        presented_ok && swp_ok && self.visible
    }

    fn compute_dropdown_popup_rect(trigger: HitRect, count: usize, win_w: f32, win_h: f32) -> HitRect {
        let row_h = 32.0;
        let pop_w = trigger.w.max(168.0).min((win_w - 24.0).max(120.0));
        let max_h = (win_h - HEADER_H - 16.0).max(64.0);
        let pop_h = (count.max(1) as f32 * row_h + 8.0).min(max_h);
        let pop_x = trigger.x.clamp(12.0, (win_w - pop_w - 12.0).max(12.0));
        let below_y = trigger.y + trigger.h + 4.0;
        let above_y = trigger.y - pop_h - 4.0;
        let pop_y = if below_y + pop_h <= win_h - 10.0 {
            below_y
        } else if above_y >= HEADER_H + 4.0 {
            above_y
        } else {
            below_y.clamp(HEADER_H + 4.0, (win_h - pop_h - 10.0).max(HEADER_H + 4.0))
        };
        HitRect::new(pop_x, pop_y, pop_w, pop_h)
    }

    fn item_state(
        idx: usize,
        hovered: Option<usize>,
        pressed: Option<usize>,
        is_dragging: bool,
    ) -> ControlVisualState {
        if is_dragging {
            ControlVisualState::Dragging
        } else if pressed == Some(idx) {
            ControlVisualState::Pressed
        } else if hovered == Some(idx) {
            ControlVisualState::Hover
        } else {
            ControlVisualState::Rest
        }
    }

    fn find_slider_hit<'a>(hits: &'a [HitItem], act: &SettingAct) -> Option<&'a HitItem> {
        hits.iter().find(|h| h.is_slider && &h.act == act)
    }

    fn wallpaper_file_fingerprint(path: &str) -> String {
        if let Ok(file) = std::fs::File::open(path) {
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            if unsafe {
                GetFileInformationByHandle(HANDLE(file.as_raw_handle() as *mut _), &mut info).is_ok()
            } {
                return format!(
                    "{}:{}:{}:{}:{}:{}:{}:{}:{}",
                    info.dwVolumeSerialNumber,
                    info.nFileIndexHigh,
                    info.nFileIndexLow,
                    info.nFileSizeHigh,
                    info.nFileSizeLow,
                    info.ftLastWriteTime.dwHighDateTime,
                    info.ftLastWriteTime.dwLowDateTime,
                    info.ftCreationTime.dwHighDateTime,
                    info.ftCreationTime.dwLowDateTime
                );
            }
        }
        std::fs::metadata(path)
            .map(|m| {
                let ns = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                format!("{}:{}", m.len(), ns)
            })
            .unwrap_or_default()
    }

    fn ensure_wallpaper_loaded(&mut self) {
        let now = Instant::now();
        let retry_ready = self.wallpaper_retry_at.map(|t| now >= t).unwrap_or(false);
        let need_refresh = self.wallpaper_dirty || self.wallpaper_cache.is_none() || retry_ready;
        if !need_refresh {
            return;
        }
        if let Some(last) = self.wallpaper_last_probe {
            let elapsed = now.duration_since(last);
            let cooldown = std::time::Duration::from_millis(1500);
            if elapsed < cooldown {
                let rem_ms = (cooldown - elapsed).as_millis().max(40).min(2000) as u32;
                if !self.hwnd.0.is_null() {
                    unsafe {
                        let _ = SetTimer(self.hwnd, TIMER_WALLPAPER_RETRY, rem_ms + 30, None);
                    }
                }
                return;
            }
        }
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_WALLPAPER_RETRY);
            }
        }
        self.wallpaper_last_probe = Some(now);
        let forced_dirty = self.wallpaper_dirty;
        self.wallpaper_dirty = false;
        let primary = self
            .monitors_cache
            .first()
            .cloned()
            .unwrap_or_else(|| MonitorDesc {
                handle: 0,
                bounds: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                dpi: 96,
                is_primary: true,
                device_name: String::new(),
                refresh_hz: 60,
            });
        let (source, fit, fallback_color) = query_monitor_wallpaper_info(&primary);
        match source {
            WallpaperSource::Unavailable => {
                self.wallpaper_retry_at = Some(Instant::now() + std::time::Duration::from_secs(3));
                if !self.hwnd.0.is_null() {
                    unsafe {
                        let _ = SetTimer(self.hwnd, TIMER_WALLPAPER_RETRY, 3050, None);
                    }
                }
                if let Some(ref mut ws) = self.wallpaper_cache {
                    ws.fallback_color = fallback_color;
                    ws.fit = fit;
                } else {
                    self.wallpaper_cache = Some(WallpaperSnapshot {
                        bmp: None,
                        bmp_blur_light: None,
                        bmp_blur_heavy: None,
                        fallback_color,
                        fit,
                        key: self.wallpaper_mon_key.clone(),
                    });
                }
            }
            WallpaperSource::Image(path) => {
                let file_fp = Self::wallpaper_file_fingerprint(&path);
                let key = format!("{path}|{fit:?}|{file_fp}");
                if forced_dirty || self.wallpaper_mon_key != key || self.wallpaper_cache.is_none() || retry_ready {
                    let (bmp, bmp_blur_light, bmp_blur_heavy) =
                        match load_wallpaper_preview_triple(&self.surface.dc, &path, 1280, 720) {
                            Some((b0, b1, b2)) => (Some(b0), Some(b1), Some(b2)),
                            None => (load_wallpaper_d2d_bitmap(&self.surface.dc, &path, 1280, 720), None, None),
                        };
                    if bmp.is_none() {
                        self.wallpaper_retry_at =
                            Some(Instant::now() + std::time::Duration::from_secs(3));
                        if !self.hwnd.0.is_null() {
                            unsafe {
                                let _ = SetTimer(self.hwnd, TIMER_WALLPAPER_RETRY, 3050, None);
                            }
                        }
                        if let Some(ref mut ws) = self.wallpaper_cache {
                            ws.fallback_color = fallback_color;
                            ws.fit = fit;
                            return;
                        }
                    } else {
                        self.wallpaper_retry_at = None;
                    }
                    self.wallpaper_mon_key = key.clone();
                    self.wallpaper_cache = Some(WallpaperSnapshot {
                        bmp,
                        bmp_blur_light,
                        bmp_blur_heavy,
                        fallback_color,
                        fit,
                        key,
                    });
                } else if let Some(ref mut ws) = self.wallpaper_cache {
                    ws.fallback_color = fallback_color;
                    ws.fit = fit;
                }
            }
            WallpaperSource::SolidColor => {
                let key = format!("solid|{fit:?}");
                self.wallpaper_retry_at = None;
                if forced_dirty || self.wallpaper_mon_key != key || self.wallpaper_cache.is_none() || retry_ready {
                    self.wallpaper_mon_key = key.clone();
                    self.wallpaper_cache = Some(WallpaperSnapshot {
                        bmp: None,
                        bmp_blur_light: None,
                        bmp_blur_heavy: None,
                        fallback_color,
                        fit,
                        key,
                    });
                } else if let Some(ref mut ws) = self.wallpaper_cache {
                    ws.fallback_color = fallback_color;
                    ws.fit = fit;
                }
            }
        }
    }
}

struct HeroMeta {
    zone: HitRect,
    origin_x: f32,
    pitch: f32,
    count: usize,
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        self.stop_anim_timer();
        self.surface.detach_for_destroy();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            if !self.icon_big.0.is_null() {
                let _ = DestroyIcon(self.icon_big);
            }
            if !self.icon_small.0.is_null() {
                let _ = DestroyIcon(self.icon_small);
            }
        }
    }
}
