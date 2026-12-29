mod activation;
mod chrome;
mod context_menu;
mod controls;
mod geometry;
mod input;
mod lifecycle;
mod popups;
mod render;
mod render_vertical;
mod timers;
mod wndproc;
#[cfg(test)]
mod tests;

pub use geometry::{
    compute_bar_apps_layout_in, compute_show_desktop_rect, format_clock_string, BarAppsLayout,
};
#[cfg(test)]
pub(crate) use geometry::{compute_bar_apps_layout, is_cursor_outside_bar_rect};
pub(crate) use geometry::{
    compute_auto_hide_band_margin_px, compute_dock_plate_radius, compute_dock_side_padding,
    compute_magnified_app_menu_y, compute_right_tray_and_monitor_budget,
    is_cursor_outside_bar_interactive_area, should_allow_hover_bounce,
};
pub(crate) use chrome::{compute_app_slot_plate_rect, compute_control_plate_style};
pub use wndproc::take_pending_handoff_quit;

use activation::*;
use chrome::*;
use geometry::*;
use wndproc::*;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, MonitorFromWindow, SetWindowRgn, ValidateRect, HRGN,
    MONITOR_DEFAULTTONEAREST, RGN_OR,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DeregisterShellHookWindow, DestroyWindow, EndMenu, EnumThreadWindows, GetAncestor, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, KillTimer, LoadCursorW,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterShellHookWindow, RegisterWindowMessageW,
    SendMessageW, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, ASFW_ANY, CREATESTRUCTW, CS_DBLCLKS, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GA_ROOTOWNER,
    GWLP_USERDATA, GWL_EXSTYLE, GWL_STYLE, GW_HWNDNEXT, HTCLIENT, HTTRANSPARENT, HWND_BOTTOM,
    HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_ARROW, IDCANCEL, IDNO, LWA_ALPHA, MA_ACTIVATE,
    MA_NOACTIVATE, MSGFLT_ALLOW, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, WINDOWPLACEMENT, WINDOWPOS,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_CLOSE, WM_COMMAND, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE,
    WM_NCDESTROY, WM_NCHITTEST, WM_NULL, WM_PAINT, WM_QUERYENDSESSION, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETTINGCHANGE,
    WM_THEMECHANGED, WM_TIMER, WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING, WNDCLASSW,
    WPF_RESTORETOMAXIMIZED, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::config::{
    AutoHideMode, BackdropMaterial, BarEdge, BarStyle, Config, IconAlign, MaximizedBarStyle,
    MiddleClickAction, MultiMonitorMode, MultiWindowClickAction, NotifBadgeStyle,
    NotificationIconEffect, TaskbarOverflowMode, TrayNotificationEffect,
};
use crate::flyouts::calendar::{lunar_day_label, lunar_full_string, solar_to_lunar};
use crate::flyouts::context_menu::{
    ContextMenuAction, ContextMenuEntry, ContextMenuRequest, FluentPanel, MenuIcon,
};
use crate::i18n::{strings, Lang};
use crate::native::{
    allow_uipi_window_message, appbar_workarea_intact, enforce_native_taskbar_hidden,
    force_activate_window, is_appbar_registered, is_current_process_elevated,
    is_fullscreen_active_on_monitor, is_window_elevated, minimize_task_window,
    native_taskbar_preview_area, promote_native_taskbars_topmost,
    register_appbar, register_wts_session_notification,
    restore_native_taskbar_shielded, set_native_taskbar_visible_ex,
    should_preserve_native_workarea, to_wide, trigger_native_start_menu, trigger_show_desktop,
    unregister_appbar, unregister_wts_session_notification, MonitorDesc, WM_APP_BAR_CB,
    WM_APP_EMERGENCY_RESTORE, WM_APP_FG_CHANGED, WM_APP_HANDOFF_QUIT, WM_APP_IME_UPDATED,
    WM_APP_OPEN_SETTINGS, WM_APP_UNHOOK_NATIVE,
};
use crate::render::motion::Spring;
use crate::render::{
    draw_bitmap, draw_bitmap_alpha, draw_win11_search_icon_animated, draw_win11_start_emblem_animated,
    draw_win11_task_view_icon_animated, DCompSurface, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::services::{NotificationItem, SystemState};
use crate::settings_ui::SettingsTab;
use crate::taskbar::app_overflow::{
    AppOverflowAction, AppOverflowPopup, WM_APP_APP_OVERFLOW_ACTION,
};
use crate::taskbar::ime::{
    cycle_input_method_win_space, list_ime_profiles_for_menu_ordered,
    notify_ime_foreground_changed, query_ime_status, request_ime_refresh_async,
    request_ime_toggle_async, set_ime_watcher_flags, start_ime_watcher, stop_ime_watcher,
    take_latest_ime_status, ImeIconCache, ImeStatus, TsfRightClickRequest,
};
use crate::taskbar::plugins::{attached_drawings, native_attached_drawings, PluginHostManager};
use super::native_order::{self, NativeAppOrder};
use super::attention::{
    draw_taskbar_attention_badge, draw_taskbar_attention_glow_horizontal,
    draw_taskbar_attention_glow_vertical, new_toasts, toast_clock, AttentionFrame, AttentionPulses,
    ToastAppMatch,
};
use crate::taskbar::thumbnail::{
    ThumbnailPopup, WM_APP_THUMB_ACTIVATE_WIN, WM_APP_THUMB_CLOSED_WIN, WM_APP_THUMB_MOUSE_LEAVE,
    WM_APP_THUMB_RCLICK,
};
use crate::taskbar::tray::{
    combine_tray_overflow, cursor_inside_tray_owner_popup, draw_tray_icon_or_fallback,
    draw_tray_icon_or_fallback_alpha, find_new_tray_owner_popup, forward_tray_mouse,
    partition_tray_icons_with_registry,
    restore_native_tray_reg, should_show_standard_tooltip, snapshot_native_tray_reg,
    snapshot_tray_owner_popups, sync_tray_popup_layers, write_native_tray_order,
    write_native_tray_promotion, NativeTrayRegBackup, NativeTrayRegistryState,
    NativeTrayWriteResult, OverflowAction, TrayIconEntry, TrayOverflowPopup, TrayProxy,
    TrayTooltipPopup, NIN_POPUPCLOSE, NIN_POPUPOPEN, WM_APP_OVERFLOW_ACTION,
};
use crate::taskbar::win_anim::WindowAnimator;
use crate::taskbar::{
    build_taskbar_entries, compute_dock_slots_bounded, compute_target_scales_for_layout,
    enumerate_live_windows, pick_notification_tray_match, launch_new_instance,
    launch_pinned_entry, scan_pinned_apps, sync_running_order, DockAnimState, IconCache,
    IconSlotLayout, LiveWindow, PinnedApp, TaskbarEntry,
};

const OVERFLOW_PAD: i32 = 56;
const DOCK_SHADOW_PAD_LOG: f32 = 14.0;
const START_BUTTON_WIDTH: f32 = 40.0;


#[derive(Clone, Copy, Debug)]
pub(crate) struct BarControlPlateStyle {
    pub hover_fill: Rgba,
    pub hover_border: Rgba,
    pub active_fill: Rgba,
    pub active_border: Rgba,
}

const SEARCH_BUTTON_WIDTH: f32 = 38.0;
const TASK_VIEW_BUTTON_WIDTH: f32 = 40.0;
const LEADING_BUTTON_GAP: f32 = 4.0;
pub(crate) const TASK_VIEW_GLYPH: &str = "\u{E7C4}";
const SLOW_TIMER_ID: usize = 2;
const CLOCK_TIMER_ID: usize = 3;
const INTERACT_TIMER_ID: usize = 5;
const FOLLOWUP_REFRESH_TIMER_ID: usize = 6;
const ELEV_FALLBACK_TIMER_ID: usize = 7;
const IME_REFRESH_TIMER_ID: usize = 8;
const DISPLAY_TOPOLOGY_TIMER_ID: usize = 9;
const WINDOW_TOGGLE_VERIFY_TIMER_ID: usize = 10;
const ATTENTION_WAKE_TIMER_ID: usize = 11;
const DEVICE_RECOVERY_RETRY_TIMER_ID: usize = 12;
const MAX_DEVICE_RECOVERY_RETRIES: u8 = 25;
const DEVICE_RECOVERY_RETRY_MS: u32 = 600;
const DEFERRED_REBUILD_COALESCE_TIMER_ID: usize = 13;
const DEFERRED_REBUILD_COALESCE_MS: u32 = 70;
const DEFERRED_REBUILD_MAX_COALESCE_MS: u64 = 220;
const TAKEOVER_READY_TIMER_ID: usize = 14;
const TAKEOVER_READY_POLL_MS: u32 = 250;
const ICON_REFRESH_COALESCE_TIMER_ID: usize = 15;
const ICON_REFRESH_COALESCE_MS: u32 = 250;
const ICON_SIG_SWEEP_INTERVAL: Duration = Duration::from_secs(10);
const APP_SWITCH_SETTLE_TIME: Duration = Duration::from_millis(450);
const DBT_DEVNODES_CHANGED: usize = 0x0007;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_POWERBROADCAST_MSG: u32 = 0x0218;
const PBT_APMRESUMESUSPEND_CODE: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC_CODE: usize = 0x0012;
const WM_DPICHANGED_MSG: u32 = 0x02E0;
const WM_DWMCOMPOSITIONCHANGED_MSG: u32 = 0x031E;
const WM_WTSSESSION_CHANGE_MSG: u32 = 0x02B1;
const WTS_CONSOLE_CONNECT_CODE: usize = 0x1;
const WTS_REMOTE_CONNECT_CODE: usize = 0x3;
const WTS_SESSION_UNLOCK_CODE: usize = 0x8;

const HSHELL_WINDOWCREATED: usize = 1;
const HSHELL_WINDOWDESTROYED: usize = 2;
const HSHELL_ACTIVATESHELLWINDOW: usize = 3;
const HSHELL_WINDOWACTIVATED: usize = 4;
const HSHELL_RUDEAPPACTIVATED: usize = 0x8004;
const HSHELL_REDRAW: usize = 6;
const HSHELL_FLASH: usize = 0x8006;

const WM_APP_FS_STATE_HINT: u32 = WM_APP + 54;

static FG_NOTIFY_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static FS_HINT_PENDING: AtomicBool = AtomicBool::new(false);
pub(super) static PENDING_TOPOLOGY_RECONCILE: AtomicBool = AtomicBool::new(false);
pub(super) static PENDING_DWM_RECOVER: AtomicBool = AtomicBool::new(false);
const MAX_TRACKED_FS_HWNDS: usize = 8;
static TRACKED_FS_HWNDS: [AtomicIsize; MAX_TRACKED_FS_HWNDS] =
    [const { AtomicIsize::new(0) }; MAX_TRACKED_FS_HWNDS];

unsafe extern "system" fn fg_win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if id_object == 0 && id_child == 0 {
        let raw = FG_NOTIFY_HWND.load(std::sync::atomic::Ordering::Relaxed);
        if raw != 0 {
            let _ = PostMessageW(HWND(raw as *mut _), WM_APP_FG_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn fs_state_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if id_object != 0 || id_child != 0 {
        return;
    }
    let relevant = match event {
        EVENT_OBJECT_LOCATIONCHANGE => {
            !hwnd.0.is_null()
                && (hwnd == GetForegroundWindow()
                    || TRACKED_FS_HWNDS
                        .iter()
                        .any(|slot| slot.load(Ordering::Relaxed) == hwnd.0 as isize))
        }
        EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND => true,
        _ => false,
    };
    if !relevant {
        return;
    }
    let raw = FG_NOTIFY_HWND.load(Ordering::Relaxed);
    if raw != 0
        && FS_HINT_PENDING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    {
        let _ = PostMessageW(HWND(raw as *mut _), WM_APP_FS_STATE_HINT, WPARAM(0), LPARAM(0));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeoverAttempt {
    Committed,
    Deferred,
    Failed,
}

#[derive(Debug, Clone)]
pub enum BarCommand {
    RunTsfRightClick(TsfRightClickRequest),
    DisplayTopologyChanged,
    ToggleStart(POINT),
    ToggleSearch(POINT),
    OpenTaskView(MonitorDesc),
    ToggleQuickSettings(POINT),
    ToggleMonitorPanel(POINT),
    ToggleCalendar(POINT),
    ToggleNotifications(POINT),
    OpenSettingsWindow,
    ToggleBarStyle,
    RestoreNativeAndExit,
    VolumeDelta(f32),
    ToggleMute,
    AppOrderChanged(crate::config::AppOrderMove),
    ToggleTrayPin(String),
    PromoteTrayIconAt {
        id: String,
        tray_order: Vec<String>,
    },
    DemoteTrayIcon(String),
    DemoteTrayIconWithOrder {
        id: String,
        tray_order: Vec<String>,
    },
    TrayOrderChanged(Vec<String>),
    OverflowDragHighlight(bool),
    CloseOtherFlyouts,
    CloseAllFlyouts,
    ActivateTaskbarEntry {
        entry: Box<TaskbarEntry>,
        icon_screen_rect: RECT,
        shift: bool,
        ctrl: bool,
        run_as_admin: bool,
        previous: Option<(isize, Instant)>,
        bar_slot: Option<(usize, usize)>,
        thumb_was_open: bool,
    },
    RefitMaximizedWorkarea,
    OpenTaskManager,
    ClockSecondTick,
    ShowContextMenu(ContextMenuRequest),
    ThemeChanged,
    DwmCompositionChanged,
    SyncSelfTray,
    ExplorerRestarted,
    SystemResumed,
    FullscreenHookStateChanged(bool),
    DeferredTakeoverCompleted(bool),
    ImWindowFlashed {
        hwnd: isize,
        exe_name: String,
        title: String,
    },
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenFlyoutFlags {
    pub clock_second_tick: bool,
    pub start: bool,
    pub search: bool,
    pub task_view: bool,
    pub qs: bool,
    pub cal: bool,
    pub notif: bool,
    pub ctx: bool,
    pub ime_switcher: bool,
    pub monitor_panel: bool,
    pub monitor_handle: Option<isize>,
}

impl OpenFlyoutFlags {
    fn any_open(self) -> bool {
        Self {
            clock_second_tick: false,
            monitor_handle: None,
            ..self
        } != Self::default()
    }

    pub(crate) fn any_open_on_monitor(self, mon_handle: isize) -> bool {
        if !self.any_open() {
            return false;
        }
        if self.task_view {
            return true;
        }
        self.monitor_handle.is_none_or(|h| h == mon_handle)
    }
}

#[derive(Clone)]
struct IncomingPromoteDrag {
    id: String,
    key: String,
    hicon: isize,
    screen_x: i32,
    screen_y: i32,
    source_bar_idx: Option<usize>,
}

#[derive(Clone)]
struct PendingElevFallback {
    hwnd: isize,
    prev_fg: isize,
    entry_key: String,
    entry_label: String,
    expect_minimize: bool,
    attempts: u8,
    click_pt: POINT,
}

struct BarViewState {
    mon: MonitorDesc,
    layout_bounds: RECT,
    backdrop_hwnd: HWND,
    rounded_backdrop: Option<crate::render::RoundedBackdropHost>,
    mica_wallpaper: Option<crate::render::MicaWallpaperCache>,
    wallpaper_luma: Option<Option<std::rc::Rc<crate::render::WallpaperLumaGrid>>>,
    live_backdrop_luma: Option<std::rc::Rc<[f32]>>,
    segment_dark_backdrop: [bool; crate::render::LIVE_BAR_LUMA_COLS],
    last_drawn_tint: (f32, f32),
    last_backdrop_sample_at: Option<Instant>,
    backdrop_resample_requested: bool,
    overlay_rgn_rects: Option<Option<Vec<RECT>>>,
    overlay_rgn_hover_envelope: bool,
    apps_lane_clip_px: Option<(i32, i32)>,
    icon_protrusions: Vec<RECT>,
    tooltip_protrusions: Vec<RECT>,
    overlay_hwnd: HWND,
    surface: DCompSurface,
    surface_gen: u64,
    dock_surface_cache: crate::render::DockSurfaceCache,
    ime_icons: ImeIconCache,
    recovered_icons: Option<IconCache>,
    recovered_tray_bitmaps: HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    entries: Vec<TaskbarEntry>,
    slots: Vec<IconSlotLayout>,
    anim: DockAnimState,
    cursor_local: Option<(f32, f32)>,
    mouse_leave_tracked: bool,
    thumb_click_suppressed: Option<String>,
    thumb_open_on_lbutton_down: Option<String>,
    hovered_slot: Option<usize>,
    pressed_slot: Option<usize>,
    hovered_control: Option<BarControlKind>,
    pressed_control: Option<BarControlKind>,
    control_anim: BarControlAnimState,
    ctx_locked_control: Option<BarControlKind>,
    ctx_locked_cursor_x: Option<f32>,
    ctx_locked_slot_key: Option<String>,
    ctx_locked_since: Option<Instant>,
    drag_from: Option<usize>,
    drag_start_pt: Option<POINT>,
    drag_active: bool,
    drag_grab_offset_x: f32,
    drag_cursor_lx: f32,
    drag_lift: Spring,
    drag_visual_x: Spring,
    tray_drag_id: Option<String>,
    tray_drag_key: Option<String>,
    tray_drag_start: Option<POINT>,
    tray_drag_active: bool,
    tray_drag_swapped: bool,
    tray_drag_lx: f32,
    tray_drag_ly: f32,
    tray_drag_over_overflow: bool,
    tray_drag_in_overflow_popup: bool,
    tray_drag_lift: Spring,
    tray_x_offsets: Vec<Spring>,
    last_drag_poll_pt: Option<POINT>,
    pre_drag_btn_up_since: Option<Instant>,
    suppress_lbutton_up_until: Option<Instant>,
    suppress_mbutton_up_until: Option<Instant>,
    last_frame: Instant,
    dt_carry_sec: f32,
    needs_render: bool,
    attention_animating: bool,
    first_frame_presented: bool,
    present_gen: u64,
    visible_promoted_count: usize,
    cached_clock_key: (u16, u16, u16, u16, u16, u16),
    cached_clock_sig: (Lang, bool, bool, bool, u64, u64),
    cached_time_str: String,
    cached_date_str: String,
    cached_clock_time_meas: (String, f32),
    cached_clock_date_meas: (String, f32),
    cached_clock_w: f32,
    hidden_for_fullscreen: bool,
    last_fullscreen_hwnd: Option<isize>,
    fullscreen_summoned_for: Option<isize>,
    fullscreen_detected_since: Option<Instant>,
    pre_hidden_for_fullscreen_until: Option<(isize, isize, Instant)>,
    fullscreen_seam: FullscreenSeamCover,
    auto_hidden: bool,
    auto_hide_hover_since: Option<Instant>,
    auto_hide_leave_since: Option<Instant>,
    auto_hide_slide: Spring,
    auto_hiding_out: bool,
    backdrop_slide_dx_px: i32,
    backdrop_slide_dy_px: i32,
    cached_fs_active: bool,
    window_overlaps_bar: bool,
    has_maximized_window: bool,
    dynamic_maximized_snapped: bool,
    remote_compat_active: bool,
    start_rect: HitRect,
    search_rect: HitRect,
    task_view_rect: HitRect,
    app_overflow_rect: HitRect,
    tray_overflow_rect: HitRect,
    tray_rects: Vec<(HitRect, usize)>,
    sys_monitor_rect: HitRect,
    ime_mode_rect: HitRect,
    ime_brand_rect: HitRect,
    qs_capsule_rect: HitRect,
    clock_rect: HitRect,
    notif_rect: HitRect,
    show_desktop_rect: HitRect,
    visible_app_count: usize,
    eff_icon_size: f32,
    eff_icon_gap: f32,
    bar_x: i32,
    bar_y: i32,
    bar_w: i32,
    bar_h: i32,
    ov_x: i32,
    ov_y: i32,
    ov_w: i32,
    ov_h: i32,
    scale: f32,
    right_reserve_x: f32,
}

impl BarViewState {
    fn sync_surface_generation(&mut self) -> bool {
        let generation = self.surface.device_generation;
        if generation == self.surface_gen {
            return false;
        }
        self.surface_gen = generation;
        self.first_frame_presented = false;
        self.present_gen = 0;
        self.dock_surface_cache.invalidate();
        self.ime_icons.clear();
        self.mica_wallpaper = None;
        self.recovered_tray_bitmaps.clear();
        if generation == 0 {
            self.recovered_icons = None;
        } else if let Some(icons) = &mut self.recovered_icons {
            icons.sync_device_generation(generation);
        }
        true
    }
}

fn app_icon_cache_for_bar<'a>(
    generation: u64,
    shared: &'a mut IconCache,
    recovered: &'a mut Option<IconCache>,
    main_hwnd: HWND,
) -> &'a mut IconCache {
    if generation == 0 {
        shared
    } else {
        // Recovered bars own separate D2D devices even when their generations match.
        recovered.get_or_insert_with(|| {
            let mut icons = IconCache::new_async(main_hwnd, crate::taskbar::WM_APP_ICON_CACHE_READY);
            icons.sync_device_generation(generation);
            icons
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarControlKind {
    Start,
    Search,
    TaskView,
    AppOverflow,
    TrayOverflow,
    TrayItem(usize),
    SysMonitor,
    ImeMode,
    ImeBrand,
    QuickSettings,
    Clock,
    Notifications,
    ShowDesktop,
}

struct TrayHoverSession {
    entry: TrayIconEntry,
    anchor_rc: RECT,
    mon_bounds: RECT,
    scale: f32,
    prefer_above: bool,
    from_overflow: bool,
    entered_at: Instant,
    last_move_sent_at: Instant,
    popup_open_sent: bool,
    popup_open_sent_at: Option<Instant>,
    pre_existing_popups: HashSet<isize>,
    left_at: Option<Instant>,
    popup_rc: Option<RECT>,
    aim_anchor: Option<POINT>,
    aim_until: Option<Instant>,
}

struct PendingToggleVerify {
    hwnd: isize,
    expect_minimize: bool,
    prev_fg: isize,
    retry_stage: u8,
    native_restore: bool,
}

pub(crate) fn should_schedule_device_recovery_retry(
    rebuild_ok: bool,
    engine_lost: bool,
    engine_warp: bool,
    bars_empty: bool,
    all_presented: bool,
    retries: u8,
) -> bool {
    if retries >= MAX_DEVICE_RECOVERY_RETRIES {
        return false;
    }
    !rebuild_ok || engine_lost || engine_warp || bars_empty || !all_presented
}

pub(crate) fn device_recovery_retry_delay_ms(retries: u8) -> u32 {
    match retries {
        0 => 120,
        1 => 240,
        2 => 450,
        _ => DEVICE_RECOVERY_RETRY_MS,
    }
}

pub(crate) fn plan_deferred_rebuild_delay_ms(
    requested_delay_ms: u32,
    engine_lost: bool,
    bars_empty: bool,
    elapsed_since_first_ms: u64,
) -> u32 {
    if requested_delay_ms == 0
        || engine_lost
        || bars_empty
        || elapsed_since_first_ms >= DEFERRED_REBUILD_MAX_COALESCE_MS
    {
        return 0;
    }
    let remaining = DEFERRED_REBUILD_MAX_COALESCE_MS - elapsed_since_first_ms;
    requested_delay_ms.min(remaining as u32).max(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeferredRebuildPath {
    LightRefreshInPlace,
    RepositionInPlace,
    FullRebuild,
}

pub(crate) fn decide_deferred_rebuild_path(
    has_prebuilt_engine: bool,
    forced_dwm: bool,
    engine_lost: bool,
    engine_warp: bool,
    all_bars_healthy: bool,
    expected: &[MonitorDesc],
    current: &[MonitorDesc],
) -> DeferredRebuildPath {
    if has_prebuilt_engine
        || forced_dwm
        || engine_lost
        || engine_warp
        || !all_bars_healthy
        || expected.is_empty()
        || current.is_empty()
    {
        return DeferredRebuildPath::FullRebuild;
    }
    if !monitors_layout_differs(expected, current) {
        return DeferredRebuildPath::LightRefreshInPlace;
    }
    if expected.len() == current.len()
        && expected
            .iter()
            .zip(current)
            .all(|(a, b)| a.handle == b.handle)
    {
        return DeferredRebuildPath::RepositionInPlace;
    }
    DeferredRebuildPath::FullRebuild
}

pub struct TaskbarManager {
    pub main_hwnd: HWND,
    engine: Arc<RenderEngine>,
    bars: Vec<BarViewState>,
    pub pinned: Vec<PinnedApp>,
    pub(crate) start_pin_snapshot: Option<crate::flyouts::start_menu::StartPinSnapshot>,
    running_order: Vec<String>,
    taskbar_order: Vec<String>,
    native_app_order: NativeAppOrder,
    native_order_refresh: Option<std::sync::mpsc::Receiver<NativeAppOrder>>,
    native_order_requested_at: Instant,
    native_order_dirty: bool,
    live_windows: Vec<LiveWindow>,
    window_order_seq: HashMap<isize, u64>,
    next_window_order_seq: u64,
    window_mru_seq: HashMap<isize, u64>,
    next_window_mru_seq: u64,
    multi_window_cycle_state: Option<(String, Vec<isize>)>,
    flashing: HashMap<isize, Instant>,
    app_attention: AttentionPulses,
    tray_attention: AttentionPulses,
    last_tray_attention_seen: HashMap<String, Instant>,
    last_tray_balloon_seen: HashMap<String, Instant>,
    toast_attention_since: i64,
    icon_attention_since: Instant,
    pending_launch_target: Option<PendingLaunchTarget>,
    last_app_context_menu_target: Option<(String, Option<String>)>,
    tray_proxy: Option<TrayProxy>,
    tray_promoted: Vec<TrayIconEntry>,
    tray_overflow_list: Vec<TrayIconEntry>,
    tray_reg_sync_at: Instant,
    tray_overflow: Option<TrayOverflowPopup>,
    app_overflow: Option<AppOverflowPopup>,
    thumbnails: Option<ThumbnailPopup>,
    win_anim: Option<WindowAnimator>,
    plugins: PluginHostManager,
    plugin_width_px: i32,
    icons: IconCache,
    tray_bitmaps: HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    last_proxy_icon_rects: Vec<(String, RECT)>,
    last_proxy_geom: Option<(i32, i32, i32, i32, i32, i32, i32, i32)>,
    last_proxy_placement: Option<(RECT, BarEdge, RECT, bool)>,
    proxy_rebroadcast_after_geom: bool,
    last_plugin_slot: Option<(i32, i32, i32, i32)>,
    pending_elev_fallback: Option<PendingElevFallback>,
    pending_toggle_verify: Option<PendingToggleVerify>,
    last_tray_click: Option<(String, Instant)>,
    last_tray_mclick: Option<(String, Instant)>,
    last_tray_rclick: Option<(u32, Instant)>,
    native_modal_control: Option<(HWND, BarControlKind)>,
    ime_status: ImeStatus,
    shell_hook_msg: u32,
    taskbar_created_msg: u32,
    last_explorer_recovery_at: Option<Instant>,
    wts_registered: bool,
    pending_cmds: Vec<BarCommand>,
    hover_thumb_since: Option<(usize, usize, Instant)>,
    thumb_grace_until: Option<Instant>,
    thumb_source_bar: Option<usize>,
    thumb_source_key: Option<String>,
    thumb_aim_anchor: Option<POINT>,
    thumb_aim_until: Option<Instant>,
    thumb_aim_last_dist: Option<i32>,
    thumb_neighbor_dwell: Option<(usize, usize, Instant, Duration)>,
    pending_workarea_refit_at: Option<Instant>,
    dock_auto_w_log: HashMap<usize, f32>,
    in_dock_resize: bool,
    interact_timer_ms: u32,
    last_fs_check_at: Instant,
    last_screenshot_check_at: Instant,
    last_screenshot_active: bool,
    last_host_anchor_check_at: Instant,
    last_fg_exe_check_at: Instant,
    last_native_enforce_check_at: Instant,
    last_occupancy_check_at: Instant,
    last_remote_check_at: Instant,
    remote_compat_active: bool,
    last_any_fullscreen_hidden: bool,
    cached_fg_exe: HashMap<usize, Option<String>>,
    last_sys_state: Arc<SystemState>,
    deferred_rebuild_pending: bool,
    deferred_rebuild_invalidate_wallpaper: bool,
    deferred_rebuild_timer_armed: bool,
    deferred_rebuild_first_queued_at: Option<Instant>,
    device_recovery_retries: u8,
    device_recovery_timer_armed: bool,
    pending_prebuilt_engine: Option<RenderEngine>,
    open_flyouts: OpenFlyoutFlags,
    vol_osd_until: Option<Instant>,
    is_animating: bool,
    attention_wake_armed: bool,
    overflow_drag_promote_active: bool,
    incoming_promote_drag: Option<IncomingPromoteDrag>,
    incoming_promote_btn_up_since: Option<Instant>,
    fg_hook: isize,
    fs_loc_hook: isize,
    fs_min_hook: isize,
    last_effective_dark: bool,
    keep_native_preview: bool,
    edge_preview: EdgeTriggerPreviewOverlay,
    last_takeover_error: Option<String>,
    tray_tooltip: Option<TrayTooltipPopup>,
    tray_hover: Option<TrayHoverSession>,
    tray_neighbor_dwell: Option<((TrayIconEntry, RECT, RECT, f32, bool, bool), Instant)>,
    tray_tooltip_hot_until: Option<Instant>,
    suppressed_tray_hover_key: Option<String>,
    fg_before_bar_click: Option<(isize, Instant)>,
    last_external_fg: Option<(isize, Instant)>,
    app_overflow_prev_fg: Option<(isize, Instant)>,
    native_hide_enforce_until: Option<Instant>,
    fullscreen_transition_grace_until: Option<Instant>,
    last_explicit_activate: Option<(isize, Instant)>,
    known_fullscreen_monitors: HashMap<isize, Vec<isize>>,
    ime_refresh_stage: u8,
    window_list_refresh_queued: bool,
    last_app_switch_at: Option<Instant>,
    last_clock_second_key: (u16, u16, u16, u16, u16, u16),
    last_im_flash_at: HashMap<isize, Instant>,
    pending_native_takeover_since: Option<Instant>,
    pending_takeover_for_explorer_restart: bool,
    live_backdrop_luma_rx: Option<std::sync::mpsc::Receiver<Vec<crate::render::LiveBarLumaSample>>>,
    shell_notify_id: u32,
    pinned_dir_stop: Option<Arc<StopEventGuard>>,
    seen_process_starts: HashMap<String, (u32, u64)>,
    window_icon_handles: HashMap<isize, (usize, usize)>,
    last_icon_sig_sweep_at: Instant,
    icon_refresh_coalesce_armed: bool,
    cfg: Config,
}

pub(super) struct StopEventGuard(isize);

unsafe impl Send for StopEventGuard {}
unsafe impl Sync for StopEventGuard {}

impl StopEventGuard {
    pub(super) fn new() -> Option<Self> {
        let h = unsafe {
            windows::Win32::System::Threading::CreateEventW(
                None,
                true,
                false,
                PCWSTR::null(),
            )
            .ok()?
        };
        if h.is_invalid() || h.0.is_null() {
            return None;
        }
        Some(Self(h.0 as isize))
    }

    pub(super) fn handle(&self) -> windows::Win32::Foundation::HANDLE {
        windows::Win32::Foundation::HANDLE(self.0 as *mut _)
    }

    pub(super) fn signal(&self) {
        if self.0 != 0 {
            unsafe {
                let _ = windows::Win32::System::Threading::SetEvent(self.handle());
            }
        }
    }
}

impl Drop for StopEventGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.handle());
            }
            self.0 = 0;
        }
    }
}

static MANAGER_PTR: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static HOST_OVERLAY_HWND_ATOMIC: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);
static HOST_ABOVE_ANCHOR_ATOMIC: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);
static HOST_BACKDROP_HWND_ATOMIC: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);

impl Drop for TaskbarManager {
    fn drop(&mut self) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        stop_ime_watcher();
        if self.shell_notify_id != 0 {
            unsafe {
                let _ = windows::Win32::UI::Shell::SHChangeNotifyDeregister(self.shell_notify_id);
            }
            self.shell_notify_id = 0;
        }
        if let Some(stop) = self.pinned_dir_stop.take() {
            stop.signal();
        }
        sync_tray_popup_layers(false, None, None, false, |_| false);
        FG_NOTIFY_HWND.store(0, std::sync::atomic::Ordering::SeqCst);
        if self.wts_registered && !self.main_hwnd.0.is_null() {
            let _ = unregister_wts_session_notification(self.main_hwnd);
            self.wts_registered = false;
        }
        if self.fg_hook != 0 {
            unsafe {
                let _ = UnhookWinEvent(HWINEVENTHOOK(self.fg_hook as *mut _));
            }
            self.fg_hook = 0;
        }
        if self.fs_loc_hook != 0 {
            unsafe {
                let _ = UnhookWinEvent(HWINEVENTHOOK(self.fs_loc_hook as *mut _));
            }
            self.fs_loc_hook = 0;
        }
        if self.fs_min_hook != 0 {
            unsafe {
                let _ = UnhookWinEvent(HWINEVENTHOOK(self.fs_min_hook as *mut _));
            }
            self.fs_min_hook = 0;
        }
        for slot in &TRACKED_FS_HWNDS {
            slot.store(0, Ordering::Relaxed);
        }
        FS_HINT_PENDING.store(false, Ordering::Relaxed);
        if let Some(t) = &mut self.thumbnails {
            t.hide();
        }
        self.edge_preview.clear();
        self.plugins.restore_all();
        MANAGER_PTR.store(0, std::sync::atomic::Ordering::SeqCst);
        unregister_appbar();
        for b in self.bars.drain(..) {
            let (ov, bd) = (b.overlay_hwnd, b.backdrop_hwnd);
            drop(b);
            unsafe {
                let _ = DestroyWindow(ov);
                let _ = DestroyWindow(bd);
            }
        }
        if !self.main_hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.main_hwnd, TAKEOVER_READY_TIMER_ID);
                let _ = KillTimer(self.main_hwnd, ICON_REFRESH_COALESCE_TIMER_ID);
                let _ = DeregisterShellHookWindow(self.main_hwnd);
                let _ = DestroyWindow(self.main_hwnd);
            }
            MAIN_OVERLAY_HWND.store(0, Ordering::Relaxed);
            self.main_hwnd = HWND::default();
        }
    }
}

struct BarGeom {
    layout_bounds: RECT,
    bar_x: i32,
    bar_y: i32,
    bar_w: i32,
    bar_h: i32,
    ov_x: i32,
    ov_y: i32,
    ov_w: i32,
    ov_h: i32,
    scale: f32,
}

pub const WM_APP_DEFERRED_REBUILD: u32 = WM_APP + 53;
pub(crate) const WM_APP_BACKDROP_LUMA_READY: u32 = WM_APP + 55;
pub(crate) const WM_APP_SHELL_NOTIFY: u32 = WM_APP + 56;
pub(crate) const WM_APP_PINNED_DIR_CHANGED: u32 = WM_APP + 57;

thread_local! {
    static OVERLAY_LOCK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

static PENDING_HANDOFF_QUIT: AtomicBool = AtomicBool::new(false);
static SESSION_END_RESTORED: AtomicBool = AtomicBool::new(false);
static MAIN_OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);
