use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, DeleteObject, MonitorFromWindow, SetWindowRgn, ValidateRect, HRGN,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    EnumThreadWindows, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    KillTimer, LoadCursorW,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterShellHookWindow, RegisterWindowMessageW,
    SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow,
    CREATESTRUCTW, CS_DBLCLKS, EVENT_SYSTEM_FOREGROUND, GA_ROOTOWNER, GWLP_USERDATA, GWL_EXSTYLE,
    GW_HWNDNEXT,
    HTCLIENT, HTTRANSPARENT, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_ARROW, IDNO,
    LWA_ALPHA, MA_ACTIVATE, MA_NOACTIVATE, MSGFLT_ALLOW, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, WINDOWPOS,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_CLOSE, WM_COMMAND, WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE,
    WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETTINGCHANGE,
    WM_THEMECHANGED, WM_TIMER, WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::config::{
    BackdropMaterial, BarEdge, BarStyle, Config, IconAlign, MiddleClickAction, MultiMonitorMode,
    NotifBadgeStyle, TaskbarOverflowMode,
};
use crate::flyouts::calendar::{lunar_day_label, lunar_full_string, solar_to_lunar};
use crate::flyouts::context_menu::{
    ContextMenuAction, ContextMenuEntry, ContextMenuRequest, MenuIcon,
};
use crate::i18n::{strings, Lang};
use crate::native::{
    allow_uipi_window_message, appbar_workarea_intact, enforce_native_taskbar_hidden,
    force_activate_window, is_appbar_registered, is_current_process_elevated,
    is_fullscreen_active_on_monitor, is_window_elevated, minimize_task_window,
    native_task_view_visible, native_taskbar_preview_area, promote_native_taskbars_topmost,
    refresh_native_task_view_visibility, register_appbar, register_wts_session_notification,
    restore_native_taskbar_shielded, set_native_taskbar_visible_ex,
    should_preserve_native_workarea, to_wide, trigger_native_start_menu, trigger_show_desktop,
    unregister_appbar, unregister_wts_session_notification, MonitorDesc, WM_APP_BAR_CB,
    WM_APP_EMERGENCY_RESTORE, WM_APP_FG_CHANGED, WM_APP_HANDOFF_QUIT, WM_APP_IME_UPDATED,
    WM_APP_OPEN_SETTINGS, WM_APP_UNHOOK_NATIVE,
};
use crate::render::motion::Spring;
use crate::render::{
    draw_bitmap, draw_bitmap_alpha, draw_win11_search_icon, draw_win11_start_emblem, DCompSurface,
    HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::services::SystemState;
use crate::settings_ui::SettingsTab;
use crate::taskbar::app_overflow::{
    AppOverflowAction, AppOverflowPopup, WM_APP_APP_OVERFLOW_ACTION,
};
use crate::taskbar::ime::{
    cycle_input_method_win_space, list_ime_profiles_for_menu_ordered,
    notify_ime_foreground_changed, query_ime_status, request_ime_refresh_async,
    request_ime_toggle_async, set_ime_watcher_flags, start_ime_watcher, stop_ime_watcher,
    take_latest_ime_status, try_native_tsf_right_click, ImeIconCache, ImeStatus,
    TsfLangBarButton, TsfMenuItem, TsfRightClickOutcome,
};
use crate::taskbar::plugins::{attached_drawings, native_attached_drawings, PluginHostManager};
use super::native_order::{self, NativeAppOrder};
use crate::taskbar::thumbnail::{
    ThumbnailPopup, WM_APP_THUMB_CLOSED_WIN, WM_APP_THUMB_MOUSE_LEAVE, WM_APP_THUMB_RCLICK,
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
    build_taskbar_entries, compute_dock_slots, compute_target_scales, enumerate_live_windows,
    pick_notification_tray_match,
    launch_new_instance, launch_pinned_entry, scan_pinned_apps, sync_running_order, DockAnimState,
    IconCache, IconSlotLayout, LiveWindow, PinnedApp, TaskbarEntry,
};

const OVERFLOW_PAD: i32 = 56;
const DOCK_SHADOW_PAD_LOG: f32 = 14.0;
const START_BUTTON_WIDTH: f32 = 40.0;

/// Computes Atrium concentric inner plate corner radius (`max(dock_r - inset_v, 6)` clamped to pill half-height).
pub(crate) fn compute_dock_plate_radius(
    bar_style: BarStyle,
    dock_corner_radius: f32,
    bar_h: f32,
    inset_v: f32,
    plate_h: f32,
    win11_radius: f32,
) -> f32 {
    if bar_style == BarStyle::FloatingDock {
        let dock_r = dock_corner_radius.min(bar_h * 0.5);
        (dock_r - inset_v).clamp(6.0, (plate_h * 0.5).max(6.0))
    } else {
        win11_radius
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BarControlPlateStyle {
    pub hover_fill: Rgba,
    pub hover_border: Rgba,
    pub active_fill: Rgba,
    pub active_border: Rgba,
}

const BAR_INK_DARK_SURFACE_BELOW: f32 = 0.44;
const BAR_INK_LIGHT_SURFACE_ABOVE: f32 = 0.54;

#[derive(Clone, Copy, Debug)]
pub(crate) struct BarInkPalette {
    pub dark_backdrop: bool,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub border: Rgba,
}

#[inline]
pub(crate) fn resolve_bar_dark_backdrop(
    material: BackdropMaterial,
    theme_dark: bool,
    surface_luma: Option<f32>,
    prev_dark_backdrop: bool,
) -> bool {
    if material == BackdropMaterial::Solid {
        return theme_dark;
    }
    if let Some(luma) = surface_luma {
        if luma < BAR_INK_DARK_SURFACE_BELOW {
            true
        } else if luma > BAR_INK_LIGHT_SURFACE_ABOVE {
            false
        } else {
            prev_dark_backdrop
        }
    } else {
        theme_dark
    }
}

pub(crate) fn compute_bar_ink_palette(
    material: BackdropMaterial,
    theme_dark: bool,
    surface_luma: Option<f32>,
    prev_dark_backdrop: bool,
) -> BarInkPalette {
    let dark_backdrop =
        resolve_bar_dark_backdrop(material, theme_dark, surface_luma, prev_dark_backdrop);
    if dark_backdrop {
        BarInkPalette {
            dark_backdrop: true,
            text_primary: Rgba::new(248, 250, 252, 0.96),
            text_secondary: Rgba::new(212, 220, 232, 0.88),
            accent: Rgba::new(96, 205, 255, 1.0),
            accent_text: Rgba::new(12, 16, 24, 0.98),
            border: Rgba::new(255, 255, 255, 0.22),
        }
    } else {
        BarInkPalette {
            dark_backdrop: false,
            text_primary: Rgba::new(22, 24, 29, 0.96),
            text_secondary: Rgba::new(66, 76, 92, 0.88),
            accent: Rgba::new(0, 109, 210, 1.0),
            accent_text: Rgba::new(255, 255, 255, 0.98),
            border: Rgba::new(0, 0, 0, 0.14),
        }
    }
}

pub(crate) fn compute_live_bar_sample_rect(
    bar_x: i32,
    bar_y: i32,
    bar_w: i32,
    bar_h: i32,
    scale: f32,
    bar_edge: BarEdge,
    bar_style: BarStyle,
    dock_corner_radius: f32,
) -> Option<(i32, i32, i32, i32)> {
    let sc = scale.max(1.0);
    let inset_x = if bar_style == BarStyle::FloatingDock {
        let bar_h_log = bar_h as f32 / sc;
        let dock_r = dock_corner_radius.min(bar_h_log * 0.5);
        (dock_r * 0.7 * sc).round() as i32
    } else {
        (2.0 * sc).round() as i32
    };
    let sx = bar_x + inset_x;
    let sw = bar_w - inset_x * 2;
    if sw < 16 || bar_h < 8 {
        return None;
    }
    let outer_rim_px = (0.5 * sc).round().clamp(1.0, 2.0) as i32;
    let strip_h = (1.2 * sc).round().clamp(1.0, 3.0) as i32;
    let sy = if bar_edge == BarEdge::Top {
        (bar_y + outer_rim_px).min(bar_y + bar_h - strip_h)
    } else {
        (bar_y + bar_h - outer_rim_px - strip_h).max(bar_y)
    };
    Some((sx, sy, sw, strip_h))
}

#[inline]
fn smoothstep_luma(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-4)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn compute_control_plate_style(
    bar_style: BarStyle,
    material: BackdropMaterial,
    dark_mode: bool,
    local_luma: Option<f32>,
) -> BarControlPlateStyle {
    let light_t = if material == BackdropMaterial::Solid {
        if dark_mode { 0.0 } else { 1.0 }
    } else if let Some(luma) = local_luma {
        smoothstep_luma(0.36, 0.64, luma)
    } else if dark_mode {
        0.0
    } else {
        1.0
    };
    let is_dock = bar_style == BarStyle::FloatingDock;

    let (dark_plate, light_plate) = match material {
        BackdropMaterial::LiquidGlass => {
            if is_dock {
                (
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.16),
                        hover_border: Rgba::new(255, 255, 255, 0.16),
                        active_fill: Rgba::new(255, 255, 255, 0.24),
                        active_border: Rgba::new(255, 255, 255, 0.24),
                    },
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.42),
                        hover_border: Rgba::new(0, 0, 0, 0.07),
                        active_fill: Rgba::new(255, 255, 255, 0.60),
                        active_border: Rgba::new(0, 0, 0, 0.11),
                    },
                )
            } else {
                (
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.15),
                        hover_border: Rgba::new(255, 255, 255, 0.20),
                        active_fill: Rgba::new(255, 255, 255, 0.23),
                        active_border: Rgba::new(255, 255, 255, 0.28),
                    },
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.50),
                        hover_border: Rgba::new(0, 0, 0, 0.09),
                        active_fill: Rgba::new(255, 255, 255, 0.68),
                        active_border: Rgba::new(0, 0, 0, 0.13),
                    },
                )
            }
        }
        BackdropMaterial::Acrylic => {
            if is_dock {
                (
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.12),
                        hover_border: Rgba::new(255, 255, 255, 0.10),
                        active_fill: Rgba::new(255, 255, 255, 0.18),
                        active_border: Rgba::new(255, 255, 255, 0.15),
                    },
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.48),
                        hover_border: Rgba::new(0, 0, 0, 0.065),
                        active_fill: Rgba::new(255, 255, 255, 0.64),
                        active_border: Rgba::new(0, 0, 0, 0.10),
                    },
                )
            } else {
                (
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.12),
                        hover_border: Rgba::new(255, 255, 255, 0.12),
                        active_fill: Rgba::new(255, 255, 255, 0.18),
                        active_border: Rgba::new(255, 255, 255, 0.18),
                    },
                    BarControlPlateStyle {
                        hover_fill: Rgba::new(255, 255, 255, 0.56),
                        hover_border: Rgba::new(0, 0, 0, 0.08),
                        active_fill: Rgba::new(255, 255, 255, 0.72),
                        active_border: Rgba::new(0, 0, 0, 0.12),
                    },
                )
            }
        }
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt => (
            BarControlPlateStyle {
                hover_fill: Rgba::new(255, 255, 255, 0.09),
                hover_border: Rgba::new(255, 255, 255, 0.09),
                active_fill: Rgba::new(255, 255, 255, 0.14),
                active_border: Rgba::new(255, 255, 255, 0.14),
            },
            BarControlPlateStyle {
                hover_fill: Rgba::new(255, 255, 255, 0.68),
                hover_border: Rgba::new(0, 0, 0, 0.08),
                active_fill: Rgba::new(255, 255, 255, 0.84),
                active_border: Rgba::new(0, 0, 0, 0.11),
            },
        ),
        BackdropMaterial::Solid => (
            BarControlPlateStyle {
                hover_fill: Rgba::new(255, 255, 255, 0.095),
                hover_border: Rgba::new(255, 255, 255, 0.10),
                active_fill: Rgba::new(255, 255, 255, 0.15),
                active_border: Rgba::new(255, 255, 255, 0.16),
            },
            BarControlPlateStyle {
                hover_fill: Rgba::new(0, 0, 0, 0.055),
                hover_border: Rgba::new(0, 0, 0, 0.08),
                active_fill: Rgba::new(0, 0, 0, 0.095),
                active_border: Rgba::new(0, 0, 0, 0.12),
            },
        ),
    };

    BarControlPlateStyle {
        hover_fill: Rgba::lerp(dark_plate.hover_fill, light_plate.hover_fill, light_t),
        hover_border: Rgba::lerp(dark_plate.hover_border, light_plate.hover_border, light_t),
        active_fill: Rgba::lerp(dark_plate.active_fill, light_plate.active_fill, light_t),
        active_border: Rgba::lerp(dark_plate.active_border, light_plate.active_border, light_t),
    }
}

fn draw_control_plate(
    surface: &DCompSurface,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    style: BarControlPlateStyle,
    active: bool,
) {
    let (fill, border) = if active {
        (style.active_fill, style.active_border)
    } else {
        (style.hover_fill, style.hover_border)
    };
    surface.fast_fill_round_rect(x, y, w, h, r, fill);
    if border.a > 0.005 {
        surface.fast_stroke_round_rect(
            x + 0.5,
            y + 0.5,
            (w - 1.0).max(1.0),
            (h - 1.0).max(1.0),
            r,
            1.0,
            border,
        );
    }
}

/// Computes balanced end padding inside a Floating Dock pill so outer items respect the curved capsule ends.
pub(crate) fn compute_dock_side_padding(
    dock_padding: f32,
    dock_corner_radius: f32,
    bar_h: f32,
) -> f32 {
    let dock_r = dock_corner_radius.min(bar_h * 0.5);
    dock_padding
        .clamp(6.0, 28.0)
        .max((dock_r * 0.44).round().min(22.0))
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
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_POWERBROADCAST_MSG: u32 = 0x0218;
const PBT_APMRESUMESUSPEND_CODE: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC_CODE: usize = 0x0012;
const WM_DPICHANGED_MSG: u32 = 0x02E0;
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

static FG_NOTIFY_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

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

#[derive(Debug, Clone)]
pub enum BarCommand {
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
    PromoteTrayIcon(String),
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
    RefitMaximizedWorkarea,
    OpenTaskManager,
    ClockSecondTick,
    ShowContextMenu(ContextMenuRequest),
    ShowTsfImeMenu {
        anchor: POINT,
        align_bottom: bool,
        items: Vec<TsfMenuItem>,
        button: TsfLangBarButton,
    },
    ThemeChanged,
    ExplorerRestarted,
    SystemResumed,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenFlyoutFlags {
    pub start: bool,
    pub search: bool,
    pub task_view: bool,
    pub qs: bool,
    pub cal: bool,
    pub notif: bool,
    pub ctx: bool,
    pub ime_switcher: bool,
    pub monitor_panel: bool,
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
    wallpaper_luma: Option<Option<crate::render::WallpaperLumaGrid>>,
    live_backdrop_luma: Option<Vec<f32>>,
    segment_dark_backdrop: [bool; crate::render::LIVE_BAR_LUMA_COLS],
    last_drawn_tint: (f32, f32),
    last_backdrop_sample_at: Option<Instant>,
    backdrop_resample_requested: bool,
    overlay_rgn_rect: Option<Option<RECT>>,
    overlay_hwnd: HWND,
    surface: DCompSurface,
    surface_gen: u64,
    icons: IconCache,
    tray_bitmaps: HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    ime_icons: ImeIconCache,
    entries: Vec<TaskbarEntry>,
    slots: Vec<IconSlotLayout>,
    anim: DockAnimState,
    cursor_local: Option<(f32, f32)>,
    hovered_slot: Option<usize>,
    pressed_slot: Option<usize>,
    hovered_control: Option<BarControlKind>,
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
    last_frame: Instant,
    needs_render: bool,
    first_frame_presented: bool,
    present_gen: u64,
    visible_promoted_count: usize,
    cached_clock_key: (u16, u16, u16, u16, u16, u16),
    cached_clock_sig: String,
    cached_time_str: String,
    cached_date_str: String,
    cached_clock_time_meas: (String, f32),
    cached_clock_date_meas: (String, f32),
    cached_clock_w: f32,
    hidden_for_fullscreen: bool,
    last_fullscreen_hwnd: Option<isize>,
    fullscreen_summoned_for: Option<isize>,
    fullscreen_detected_since: Option<Instant>,
    auto_hidden: bool,
    auto_hide_hover_since: Option<Instant>,
    auto_hide_leave_since: Option<Instant>,
    auto_hide_slide: Spring,
    start_rect: HitRect,
    search_rect: HitRect,
    task_view_rect: HitRect,
    app_overflow_rect: HitRect,
    tray_overflow_rect: HitRect,
    tray_rects: Vec<(HitRect, TrayIconEntry)>,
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

struct EdgeTriggerPreviewOverlay {
    hwnds: Vec<HWND>,
}

impl EdgeTriggerPreviewOverlay {
    fn sync(&mut self, monitors: &[MonitorDesc], edge: BarEdge, thickness_px: Option<i32>, accent: Rgba) {
        let Some(px) = thickness_px.filter(|&v| v > 0) else {
            self.clear();
            return;
        };
        let px = px.clamp(1, 24);
        unsafe extern "system" fn edge_preview_wndproc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_NCHITTEST {
                return LRESULT(HTTRANSPARENT as isize);
            }
            if msg == WM_ERASEBKGND {
                return LRESULT(1);
            }
            if msg == WM_PAINT {
                use windows::Win32::Graphics::Gdi::{
                    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT,
                };
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let cref = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32;
                let brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(cref));
                let mut rc = RECT::default();
                let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                let _ = FillRect(hdc, &rc, brush);
                let _ = DeleteObject(brush);
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls = to_wide("FluentBarEdgePreview");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(edge_preview_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let cref: u32 = ((accent.b.clamp(0.0, 1.0) * 255.0).round() as u32) << 16
                | ((accent.g.clamp(0.0, 1.0) * 255.0).round() as u32) << 8
                | ((accent.r.clamp(0.0, 1.0) * 255.0).round() as u32);
            while self.hwnds.len() > monitors.len() {
                if let Some(h) = self.hwnds.pop() {
                    let _ = DestroyWindow(h);
                }
            }
            for (i, mon) in monitors.iter().enumerate() {
                let x = mon.bounds.left;
                let w = mon.width_px().max(1);
                let y = match edge {
                    BarEdge::Top => mon.bounds.top,
                    BarEdge::Bottom => mon.bounds.bottom - px,
                };
                if i >= self.hwnds.len() {
                    if let Ok(h) = CreateWindowExW(
                        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                        PCWSTR(cls.as_ptr()),
                        PCWSTR::null(),
                        WS_POPUP,
                        x,
                        y,
                        w,
                        px,
                        None,
                        None,
                        hinst,
                        None,
                    ) {
                        let _ = SetLayeredWindowAttributes(h, windows::Win32::Foundation::COLORREF(0), 200, LWA_ALPHA);
                        self.hwnds.push(h);
                    }
                }
                if let Some(&h) = self.hwnds.get(i) {
                    SetWindowLongPtrW(h, GWLP_USERDATA, cref as isize);
                    let _ = SetWindowPos(h, HWND_TOPMOST, x, y, w, px, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, true);
                }
            }
        }
    }

    fn clear(&mut self) {
        for h in self.hwnds.drain(..) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}

impl Drop for EdgeTriggerPreviewOverlay {
    fn drop(&mut self) {
        self.clear();
    }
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AppSlotClickPlan {
    Launch,
    Activate(isize),
    Minimize(isize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AppSlotWindowProbe {
    pub hwnd: isize,
    pub is_iconic: bool,
    pub is_fg: bool,
    pub is_active: bool,
}

pub(crate) fn decide_app_slot_click_target(windows: &[AppSlotWindowProbe]) -> AppSlotClickPlan {
    if windows.is_empty() {
        return AppSlotClickPlan::Launch;
    }
    if windows.len() == 1 {
        let w = windows[0];
        if w.is_fg && !w.is_iconic {
            return AppSlotClickPlan::Minimize(w.hwnd);
        }
        return AppSlotClickPlan::Activate(w.hwnd);
    }
    let visible_indices: Vec<usize> = windows
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.is_iconic)
        .map(|(i, _)| i)
        .collect();
    if visible_indices.len() == 1 {
        let w = windows[visible_indices[0]];
        if w.is_fg {
            return AppSlotClickPlan::Minimize(w.hwnd);
        }
    }
    if let Some(ai) = windows
        .iter()
        .position(|w| w.is_fg)
        .or_else(|| windows.iter().position(|w| w.is_active))
    {
        AppSlotClickPlan::Activate(windows[(ai + 1) % windows.len()].hwnd)
    } else {
        AppSlotClickPlan::Activate(windows[0].hwnd)
    }
}

pub(crate) fn should_synthesize_click_after_lost_capture(
    has_pressed_slot: bool,
    start_pt: Option<POINT>,
    cur_pt: Option<POINT>,
    scale: f32,
) -> bool {
    if !has_pressed_slot {
        return false;
    }
    let (Some(start), Some(cur)) = (start_pt, cur_pt) else {
        return false;
    };
    let s = scale.max(1.0);
    let dx = (cur.x - start.x) as f32 / s;
    let dy = (cur.y - start.y) as f32 / s;
    dx.hypot(dy) < 8.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarClickActivationRegion {
    TrayIcon,
    AppSlot,
    FlyoutButton,
    ImeControl,
    ShowDesktop,
    Blank,
}

pub(crate) fn should_activate_bar_for_click(
    kind: BarClickActivationRegion,
    mouse_msg: u32,
    target_already_foreground: bool,
) -> bool {
    if mouse_msg == WM_RBUTTONDOWN {
        return true;
    }
    if target_already_foreground
        && matches!(
            kind,
            BarClickActivationRegion::TrayIcon | BarClickActivationRegion::AppSlot
        )
    {
        return false;
    }
    matches!(
        kind,
        BarClickActivationRegion::TrayIcon
            | BarClickActivationRegion::AppSlot
            | BarClickActivationRegion::FlyoutButton
            | BarClickActivationRegion::Blank
    )
}

#[cfg(test)]
pub(crate) fn should_activate_bar_on_click(
    kind: BarClickActivationRegion,
    mouse_msg: u32,
) -> bool {
    should_activate_bar_for_click(kind, mouse_msg, false)
}

pub(crate) fn should_activate_bar_for_click_ex(
    kind: BarClickActivationRegion,
    mouse_msg: u32,
    target_already_foreground: bool,
    fullscreen_summoned: bool,
) -> bool {
    if fullscreen_summoned && kind != BarClickActivationRegion::ShowDesktop {
        return true;
    }
    should_activate_bar_for_click(kind, mouse_msg, target_already_foreground)
}

pub(crate) fn hovered_control_after_ime_mode_click(
    cursor_still_inside: bool,
    has_mode_button: bool,
) -> Option<BarControlKind> {
    if cursor_still_inside && has_mode_button {
        Some(BarControlKind::ImeMode)
    } else {
        None
    }
}

pub(crate) fn next_ime_refresh_delay_ms(stage: u8) -> Option<u32> {
    match stage {
        0 => Some(50),
        1 => Some(140),
        2 => Some(320),
        _ => None,
    }
}

pub(crate) fn compute_interact_timer_ms(
    active_interaction: bool,
    auto_hide: bool,
    pending_workarea_refit: bool,
    pending_fs_confirm: bool,
    enforce_native_hide: bool,
) -> u32 {
    if active_interaction
        || auto_hide
        || pending_workarea_refit
        || pending_fs_confirm
        || enforce_native_hide
    {
        50
    } else {
        500
    }
}

pub(crate) fn should_wake_bar_for_shell_hotkey(
    matches_mon: bool,
    hidden_for_fullscreen: bool,
    has_active_fs: bool,
    has_known_fs_hwnd: bool,
) -> bool {
    matches_mon && (hidden_for_fullscreen || has_active_fs || has_known_fs_hwnd)
}

pub(crate) fn should_confirm_fullscreen_hide(
    already_hidden: bool,
    detected_fs: bool,
    in_transition_grace: bool,
    cursor_pressing_on_bar: bool,
    detected_elapsed: Option<Duration>,
    confirm_delay: Duration,
) -> bool {
    if !detected_fs {
        return false;
    }
    if already_hidden {
        return true;
    }
    if in_transition_grace || cursor_pressing_on_bar {
        return false;
    }
    detected_elapsed.is_some_and(|el| el >= confirm_delay)
}

pub(crate) fn should_suppress_tray_hover(
    suppressed: Option<&str>,
    hovered_key: Option<&str>,
    drag_or_press_active: bool,
) -> bool {
    if drag_or_press_active {
        return true;
    }
    matches!((suppressed, hovered_key), (Some(s), Some(h)) if s == h)
}

#[inline]
fn vertical_dist_to_rect_edge(pt: POINT, target_rc: RECT, toward_up: bool) -> i32 {
    if toward_up {
        (pt.y - target_rc.bottom).max(0)
    } else {
        (target_rc.top - pt.y).max(0)
    }
}

pub(crate) fn point_in_vertical_aim_corridor(
    pt: POINT,
    anchor: POINT,
    target_rc: RECT,
    toward_up: bool,
    edge_pad_px: i32,
) -> bool {
    let left_x = target_rc.left - edge_pad_px;
    let right_x = target_rc.right + edge_pad_px;
    if left_x >= right_x {
        return false;
    }
    let edge_y = if toward_up {
        target_rc.bottom as f32
    } else {
        target_rc.top as f32
    };
    let apex_y = if toward_up {
        (anchor.y + 4) as f32
    } else {
        (anchor.y - 4) as f32
    };
    if toward_up {
        if apex_y <= edge_y + 1.0 || (pt.y as f32) > apex_y || (pt.y as f32) < edge_y - 4.0 {
            return false;
        }
        if (pt.y as f32) < edge_y {
            return pt.x >= left_x && pt.x <= right_x;
        }
    } else {
        if apex_y >= edge_y - 1.0 || (pt.y as f32) < apex_y || (pt.y as f32) > edge_y + 4.0 {
            return false;
        }
        if (pt.y as f32) > edge_y {
            return pt.x >= left_x && pt.x <= right_x;
        }
    }

    let sign = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| -> f32 {
        (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1)
    };
    let p = (pt.x as f32, pt.y as f32);
    let v1 = (anchor.x as f32, apex_y);
    let v2 = (left_x as f32, edge_y);
    let v3 = (right_x as f32, edge_y);
    let d1 = sign(p, v1, v2);
    let d2 = sign(p, v2, v3);
    let d3 = sign(p, v3, v1);
    let has_neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
    let has_pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
    !(has_neg && has_pos)
}

pub(crate) fn compute_auto_hide_band_margin_px(
    bar_h: i32,
    scale: f32,
    mag_enabled: bool,
    max_zoom_scale: f32,
    has_active_hover: bool,
) -> i32 {
    let base = (14.0 * scale).round() as i32;
    if mag_enabled && has_active_hover {
        let extra = ((bar_h as f32 * (max_zoom_scale - 1.0).max(0.0)).round() as i32)
            .clamp(0, (48.0 * scale).round() as i32);
        base + extra
    } else {
        base
    }
}

pub struct TaskbarManager {
    pub main_hwnd: HWND,
    engine: Arc<RenderEngine>,
    bars: Vec<BarViewState>,
    pub pinned: Vec<PinnedApp>,
    running_order: Vec<String>,
    taskbar_order: Vec<String>,
    native_app_order: NativeAppOrder,
    native_order_refresh: Option<std::sync::mpsc::Receiver<NativeAppOrder>>,
    native_order_requested_at: Instant,
    native_order_dirty: bool,
    live_windows: Vec<LiveWindow>,
    flashing: HashSet<isize>,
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
    last_proxy_geom: Option<(i32, i32, i32, i32, i32, i32, i32, i32)>,
    proxy_rebroadcast_after_geom: bool,
    last_plugin_slot: Option<(i32, i32, i32, i32)>,
    pending_elev_fallback: Option<PendingElevFallback>,
    pending_toggle_verify: Option<PendingToggleVerify>,
    last_tray_click: Option<(String, Instant)>,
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
    thumb_locked_cursor_x: Option<f32>,
    thumb_aim_anchor: Option<POINT>,
    thumb_aim_until: Option<Instant>,
    thumb_aim_last_dist: Option<i32>,
    thumb_neighbor_dwell: Option<(usize, usize, Instant)>,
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
    cached_fg_exe: HashMap<usize, Option<String>>,
    last_sys_state: SystemState,
    open_flyouts: OpenFlyoutFlags,
    vol_osd_until: Option<Instant>,
    is_animating: bool,
    overflow_drag_promote_active: bool,
    incoming_promote_drag: Option<IncomingPromoteDrag>,
    incoming_promote_btn_up_since: Option<Instant>,
    fg_hook: isize,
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
    ime_refresh_stage: u8,
    last_shell_redraw_at: Option<Instant>,
    last_clock_second_key: (u16, u16, u16, u16, u16, u16),
    cfg: Config,
}

#[derive(Debug, Clone, Copy)]
pub struct BarAppsLayout {
    pub visible_count: usize,
    pub has_overflow: bool,
    pub overflow_btn_x: f32,
    pub eff_icon_size: f32,
    pub eff_icon_gap: f32,
    pub group_left: f32,
    pub apps_origin_x: f32,
    pub anchor_x: f32,
    pub align_f: f32,
    pub base_pitch: f32,
}

fn leading_buttons_width(show_search: bool, show_task_view: bool) -> f32 {
    START_BUTTON_WIDTH
        + LEADING_BUTTON_GAP
        + if show_search { SEARCH_BUTTON_WIDTH + LEADING_BUTTON_GAP } else { 0.0 }
        + if show_task_view { TASK_VIEW_BUTTON_WIDTH + LEADING_BUTTON_GAP } else { 0.0 }
        + 4.0
}

fn app_icon_draw_rect(cx: f32, cy: f32, size: f32, scale: f32, at_rest: bool) -> D2D_RECT_F {
    let (left, top, width) = if at_rest {
        let width_px = (size * scale).round().max(1.0);
        let left_px = (cx * scale - width_px * 0.5).round();
        let top_px = (cy * scale - width_px * 0.5).round();
        (left_px / scale, top_px / scale, width_px / scale)
    } else {
        (cx - size * 0.5, cy - size * 0.5, size)
    };
    D2D_RECT_F { left, top, right: left + width, bottom: top + width }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn compute_bar_apps_layout(
    total_entries: usize,
    log_w: f32,
    right_reserve_x: f32,
    show_search: bool,
    icon_align: IconAlign,
    icon_size: f32,
    icon_gap: f32,
    overflow_mode: TaskbarOverflowMode,
) -> BarAppsLayout {
    compute_bar_apps_layout_in(
        total_entries,
        log_w,
        10.0,
        right_reserve_x,
        show_search,
        false,
        icon_align,
        icon_size,
        icon_gap,
        overflow_mode,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn compute_bar_apps_layout_in(
    total_entries: usize,
    log_w: f32,
    min_left: f32,
    right_reserve_x: f32,
    show_search: bool,
    show_task_view: bool,
    icon_align: IconAlign,
    icon_size: f32,
    icon_gap: f32,
    overflow_mode: TaskbarOverflowMode,
) -> BarAppsLayout {
    let lead_w = leading_buttons_width(show_search, show_task_view);
    let mut eff_icon = if icon_size.is_finite() { icon_size.max(16.0) } else { 28.0 };
    let mut eff_gap = if icon_gap.is_finite() { icon_gap.max(2.0) } else { 10.0 };
    let base_left = if min_left.is_finite() { min_left.max(6.0) } else { 6.0 };
    let safe_right = if right_reserve_x.is_finite() { right_reserve_x } else { log_w.max(0.0) };
    let full_avail = (safe_right - base_left - lead_w).max(0.0);

    let width_for = |n: usize, sz: f32, gp: f32| -> f32 {
        if n == 0 {
            0.0
        } else {
            n as f32 * sz + (n - 1) as f32 * gp
        }
    };

    let mut has_overflow = false;
    let mut visible_count = total_entries;
    let raw_apps_w = width_for(total_entries, eff_icon, eff_gap);

    if total_entries > 0 && raw_apps_w > full_avail + 0.01 {
        let mut fitted_compact = false;
        if overflow_mode == TaskbarOverflowMode::CompactThenOverflow {
            let scale = (full_avail / raw_apps_w.max(1.0)).clamp(0.0, 1.0);
            let scaled_icon = (eff_icon * scale).floor().max(20.0);
            let min_gap = 4.0f32.min(eff_gap);
            let scaled_gap = (eff_gap * scale).clamp(min_gap, eff_gap);
            if scaled_icon >= 22.0 && width_for(total_entries, scaled_icon, scaled_gap) <= full_avail + 0.01 {
                eff_icon = scaled_icon;
                eff_gap = scaled_gap;
                fitted_compact = true;
            } else if eff_icon > 22.0 || eff_gap > min_gap {
                eff_icon = eff_icon.min(22.0f32.max(eff_icon * 0.78));
                eff_gap = eff_gap.min(5.0f32.max(eff_gap * 0.55));
            }
        }
        if !fitted_compact {
            has_overflow = true;
            let ob_reserve = 34.0 + 6.0;
            let avail_with_ob = (full_avail - ob_reserve).max(0.0);
            let mut fit = 0usize;
            for n in 1..total_entries {
                if width_for(n, eff_icon, eff_gap) <= avail_with_ob + 0.01 {
                    fit = n;
                } else {
                    break;
                }
            }
            visible_count = fit;
        }
    }

    let vis_apps_w = width_for(visible_count, eff_icon, eff_gap);
    let ob_tail = if has_overflow { 6.0 + 34.0 } else { 0.0 };
    let full_group_w = lead_w + vis_apps_w + ob_tail;
    let max_left = (right_reserve_x - full_group_w).max(base_left);

    let group_left = if has_overflow {
        match icon_align {
            IconAlign::Right => max_left,
            IconAlign::Center | IconAlign::Left => base_left,
        }
    } else {
        match icon_align {
            IconAlign::Center => ((log_w - full_group_w) * 0.5).clamp(base_left, max_left),
            IconAlign::Left => base_left,
            IconAlign::Right => max_left,
        }
    };

    let apps_origin_x = group_left + lead_w;
    let (anchor_x, align_f) = match icon_align {
        IconAlign::Center if !has_overflow => (apps_origin_x + vis_apps_w * 0.5, 0.5),
        IconAlign::Right => (apps_origin_x + vis_apps_w, 1.0),
        _ => (apps_origin_x, 0.0),
    };
    let overflow_btn_x = if visible_count > 0 {
        (apps_origin_x + vis_apps_w + 6.0).min(right_reserve_x - 34.0)
    } else {
        apps_origin_x.min(right_reserve_x - 34.0)
    };

    BarAppsLayout {
        visible_count,
        has_overflow,
        overflow_btn_x: overflow_btn_x.max(base_left),
        eff_icon_size: eff_icon,
        eff_icon_gap: eff_gap,
        group_left,
        apps_origin_x,
        anchor_x,
        align_f,
        base_pitch: eff_icon + eff_gap,
    }
}

pub(crate) fn should_clamp_overlay_insert_after(
    insert_after: isize,
    flags: u32,
    anchor_raw: isize,
    overlay_raw: isize,
    insert_after_above_anchor: bool,
) -> bool {
    if anchor_raw == 0 || anchor_raw == overlay_raw || insert_after == anchor_raw {
        return false;
    }
    if (flags & (SWP_NOZORDER.0 | SWP_HIDEWINDOW.0)) != 0 {
        return false;
    }
    if insert_after == HWND_BOTTOM.0 as isize || insert_after == HWND_NOTOPMOST.0 as isize {
        return false;
    }
    insert_after == 0
        || insert_after == HWND_TOP.0 as isize
        || insert_after == HWND_TOPMOST.0 as isize
        || insert_after_above_anchor
}

unsafe fn enforce_bar_z_order(
    bar: &BarViewState,
    cfg: &Config,
    visible: bool,
    above_anchor: Option<HWND>,
) {
    if !visible {
        if IsWindowVisible(bar.backdrop_hwnd).as_bool() {
            let _ = ShowWindow(bar.backdrop_hwnd, SW_HIDE);
        }
        if IsWindowVisible(bar.overlay_hwnd).as_bool() {
            let _ = ShowWindow(bar.overlay_hwnd, SW_HIDE);
        }
        return;
    }
    let valid_above = above_anchor.filter(|&ah| {
        !ah.0.is_null()
            && IsWindow(ah).as_bool()
            && IsWindowVisible(ah).as_bool()
            && (GetWindowLongPtrW(ah, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
    });
    let prot_below = crate::native::find_lowest_protected_topmost_above(bar.overlay_hwnd, bar.mon.bounds);
    let overlay_after = match (valid_above, prot_below) {
        (Some(a), Some(p)) => crate::native::pick_lower_in_z_order(a, p),
        (Some(a), None) => a,
        (None, Some(p)) => p,
        (None, None) => HWND_TOPMOST,
    };
    let mut ov_flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    if !IsWindowVisible(bar.overlay_hwnd).as_bool() {
        ov_flags |= SWP_SHOWWINDOW;
    }
    let _ = SetWindowPos(bar.overlay_hwnd, overlay_after, 0, 0, 0, 0, ov_flags);

    let want_backdrop = bar_needs_backdrop_host(cfg) && bar.rounded_backdrop.is_some();
    if !want_backdrop {
        if IsWindowVisible(bar.backdrop_hwnd).as_bool() {
            let _ = ShowWindow(bar.backdrop_hwnd, SW_HIDE);
        }
    } else {
        let mut bd_flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if !IsWindowVisible(bar.backdrop_hwnd).as_bool() {
            bd_flags |= SWP_SHOWWINDOW;
        }
        let _ = SetWindowPos(bar.backdrop_hwnd, bar.overlay_hwnd, 0, 0, 0, 0, bd_flags);
    }
}

fn bar_needs_backdrop_host(cfg: &Config) -> bool {
    crate::render::needs_glass_backdrop_host(
        cfg.material,
        cfg.glass_blur,
        cfg.dock_highlight_strength,
        cfg.liquid_specular,
    )
}

fn sync_bar_backdrop(bar: &mut BarViewState, geom: &BarGeom, cfg: &Config) {
    if !bar_needs_backdrop_host(cfg) {
        // Keep the WinRT DesktopWindowTarget & HostBackdropBrush warm so toggling blur/materials never tears down DWM backdrop.
        unsafe {
            if IsWindowVisible(bar.backdrop_hwnd).as_bool() {
                let _ = ShowWindow(bar.backdrop_hwnd, SW_HIDE);
            }
        }
        return;
    }
    let r_px = if cfg.bar_style == BarStyle::FloatingDock {
        (cfg.dock_corner_radius.min(cfg.bar_height as f32 * 0.5)) * geom.scale
    } else {
        0.0
    };
    let sigma = crate::render::compute_glass_blur_sigma(cfg.material, cfg.glass_blur);
    let sat = crate::render::compute_glass_vibrancy_saturation(
        cfg.material,
        cfg.dock_highlight_strength,
        cfg.liquid_specular,
    );
    let bd_op = crate::render::compute_glass_backdrop_opacity(cfg.material, cfg.glass_blur);
    if let Some(ref mut rb) = bar.rounded_backdrop {
        if let Err(err) = rb.update_effect(geom.bar_w as f32, geom.bar_h as f32, r_px, sigma, sat, bd_op) {
            eprintln!("[FluentBar] RoundedBackdropHost update_effect failed (keeping previous brush): {err}");
        }
    } else {
        bar.rounded_backdrop = crate::render::RoundedBackdropHost::new_with_options(
            bar.backdrop_hwnd,
            geom.bar_w as f32,
            geom.bar_h as f32,
            r_px,
            sigma,
            sat,
            bd_op,
        );
    }
    if bar.rounded_backdrop.is_none() {
        unsafe {
            let _ = ShowWindow(bar.backdrop_hwnd, SW_HIDE);
        }
    }
}

fn bar_bottom_visible_hwnd(bar: &BarViewState, cfg: &Config) -> HWND {
    if bar_needs_backdrop_host(cfg)
        && bar.rounded_backdrop.is_some()
        && !bar.backdrop_hwnd.0.is_null()
    {
        bar.backdrop_hwnd
    } else {
        bar.overlay_hwnd
    }
}

pub(crate) fn compute_overlay_clip_rect(
    bar_style: BarStyle,
    bar_edge: BarEdge,
    bar_x: i32,
    bar_y: i32,
    bar_w: i32,
    bar_h: i32,
    ov_x: i32,
    ov_y: i32,
    ov_w: i32,
    ov_h: i32,
    scale: f32,
    needs_headroom: bool,
) -> Option<RECT> {
    if needs_headroom || (ov_w <= bar_w && ov_h <= bar_h) {
        return None;
    }
    if bar_style == BarStyle::FloatingDock {
        let sh_pad = (DOCK_SHADOW_PAD_LOG * scale.max(1.0)).round() as i32;
        let (top, bottom) = if bar_edge == BarEdge::Top {
            (0, (bar_y - ov_y + bar_h + sh_pad).min(ov_h))
        } else {
            ((bar_y - ov_y - sh_pad).max(0), ov_h)
        };
        Some(RECT {
            left: 0,
            top,
            right: ov_w,
            bottom: bottom.max(top + 1),
        })
    } else {
        let rel_x = bar_x - ov_x;
        let rel_y = bar_y - ov_y;
        Some(RECT {
            left: rel_x.max(0),
            top: rel_y.max(0),
            right: (rel_x + bar_w).min(ov_w),
            bottom: (rel_y + bar_h).min(ov_h),
        })
    }
}

pub(crate) fn should_allow_hover_bounce(
    drag_active: bool,
    tray_drag_active: bool,
    any_flyout_open: bool,
    ctx_locked: bool,
) -> bool {
    !drag_active && !tray_drag_active && !any_flyout_open && !ctx_locked
}

pub(crate) fn compute_magnified_app_menu_y(
    bar_y: i32,
    bar_h: i32,
    bar_edge: BarEdge,
    base_icon_size: f32,
    locked_scale: f32,
    dpi_scale: f32,
) -> i32 {
    let base_offset = 8;
    let extra_px = if locked_scale > 1.01 {
        let sc = dpi_scale.max(1.0);
        let bar_h_log = (bar_h as f32) / sc;
        let zoomed_span = base_icon_size * locked_scale + (locked_scale - 1.0) * base_icon_size * 0.18 + 10.0;
        let stickout_log = (zoomed_span - (bar_h_log - 6.0)).max(0.0);
        (stickout_log * sc).ceil() as i32
    } else {
        0
    };
    let offset = base_offset + extra_px;
    if bar_edge == BarEdge::Top {
        bar_y + bar_h + offset
    } else {
        bar_y - offset
    }
}

fn compute_overlay_clip_region_for_bar(
    bar: &BarViewState,
    cfg: &Config,
    vol_osd_active: bool,
) -> Option<RECT> {
    let needs_headroom = bar.cursor_local.is_some()
        || bar.ctx_locked_cursor_x.is_some()
        || bar.hovered_slot.is_some()
        || bar.hovered_control.is_some()
        || bar.drag_active
        || bar.tray_drag_active
        || bar.tray_drag_over_overflow
        || bar.drag_lift.value > 0.01
        || bar.tray_drag_lift.value > 0.01
        || bar.anim.has_above_bar_motion()
        || vol_osd_active;
    compute_overlay_clip_rect(
        cfg.bar_style,
        cfg.bar_edge,
        bar.bar_x,
        bar.bar_y,
        bar.bar_w,
        bar.bar_h,
        bar.ov_x,
        bar.ov_y,
        bar.ov_w,
        bar.ov_h,
        bar.scale,
        needs_headroom,
    )
}

fn sync_overlay_clip_region_for_bar(bar: &mut BarViewState, cfg: &Config, vol_osd_active: bool) {
    if bar.overlay_hwnd.0.is_null() {
        return;
    }
    let target_rgn = compute_overlay_clip_region_for_bar(bar, cfg, vol_osd_active);
    if bar.overlay_rgn_rect == Some(target_rgn) {
        return;
    }
    unsafe {
        match target_rgn {
            Some(rc) => {
                let rgn = CreateRectRgn(rc.left, rc.top, rc.right, rc.bottom);
                if !rgn.0.is_null() && SetWindowRgn(bar.overlay_hwnd, rgn, false) == 0 {
                    let _ = DeleteObject(rgn);
                }
            }
            None => {
                let _ = SetWindowRgn(bar.overlay_hwnd, HRGN::default(), false);
            }
        }
    }
    bar.overlay_rgn_rect = Some(target_rgn);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RightTrayAndMonitorBudget {
    pub show_mon: bool,
    pub visible_promoted: usize,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_right_tray_and_monitor_budget(
    avail_for_tray_and_mon: f32,
    want_sys_mon: bool,
    mon_w: f32,
    show_tray: bool,
    promoted_len: usize,
    tray_icon_w: f32,
    tray_gap: f32,
    chev_w: f32,
    incoming_gap: f32,
) -> RightTrayAndMonitorBudget {
    let mut rem = avail_for_tray_and_mon.max(0.0);
    if show_tray {
        rem = (rem - chev_w - 4.0 - incoming_gap).max(0.0);
    }
    let mon_cost = if want_sys_mon && mon_w > 0.0 {
        mon_w + 8.0
    } else {
        0.0
    };
    let min_one_tray = if show_tray && promoted_len > 0 {
        tray_icon_w + 4.0
    } else {
        0.0
    };
    let show_mon = mon_cost > 0.0 && rem >= mon_cost + min_one_tray;
    if show_mon {
        rem = (rem - mon_cost).max(0.0);
    }
    let mut visible_promoted = 0usize;
    if show_tray && promoted_len > 0 && rem >= tray_icon_w + 4.0 {
        let tray_avail = rem - 4.0;
        let step = (tray_icon_w + tray_gap).max(1.0);
        let fit = 1 + ((tray_avail - tray_icon_w).max(0.0) / step).floor() as usize;
        visible_promoted = fit.min(promoted_len);
    }
    RightTrayAndMonitorBudget {
        show_mon,
        visible_promoted,
    }
}

static MANAGER_PTR: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static HOST_OVERLAY_HWND_ATOMIC: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);
static HOST_ABOVE_ANCHOR_ATOMIC: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);
static HOST_BACKDROP_HWND_ATOMIC: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);

unsafe fn clamp_host_overlay_windowpos_changing_atomic(hwnd: HWND, lparam: LPARAM) {
    if lparam.0 == 0
        || HOST_OVERLAY_HWND_ATOMIC.load(std::sync::atomic::Ordering::Relaxed) != hwnd.0 as isize
    {
        return;
    }
    let anchor_raw = HOST_ABOVE_ANCHOR_ATOMIC.load(std::sync::atomic::Ordering::Relaxed);
    if anchor_raw == 0 || anchor_raw == hwnd.0 as isize {
        return;
    }
    let anchor = HWND(anchor_raw as *mut _);
    if !IsWindow(anchor).as_bool()
        || !IsWindowVisible(anchor).as_bool()
        || (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) == 0
    {
        return;
    }
    let wp = &mut *(lparam.0 as *mut WINDOWPOS);
    let insert_after_above_anchor = !wp.hwndInsertAfter.0.is_null()
        && wp.hwndInsertAfter != HWND_TOPMOST
        && wp.hwndInsertAfter != HWND_NOTOPMOST
        && wp.hwndInsertAfter != HWND_BOTTOM
        && wp.hwndInsertAfter != hwnd
        && IsWindow(wp.hwndInsertAfter).as_bool()
        && crate::native::pick_lower_in_z_order(anchor, wp.hwndInsertAfter) == anchor;
    if should_clamp_overlay_insert_after(
        wp.hwndInsertAfter.0 as isize,
        wp.flags.0,
        anchor.0 as isize,
        hwnd.0 as isize,
        insert_after_above_anchor,
    ) {
        wp.hwndInsertAfter = anchor;
    }
}

unsafe fn repair_host_overlay_after_windowpos_changed_atomic(hwnd: HWND) {
    thread_local! {
        static HOST_Z_REPAIRING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    struct RepairReset(&'static std::thread::LocalKey<std::cell::Cell<bool>>);
    impl Drop for RepairReset {
        fn drop(&mut self) {
            self.0.with(|c| c.set(false));
        }
    }
    if HOST_Z_REPAIRING.with(|c| c.get())
        || HOST_OVERLAY_HWND_ATOMIC.load(std::sync::atomic::Ordering::Relaxed) != hwnd.0 as isize
    {
        return;
    }
    let anchor_raw = HOST_ABOVE_ANCHOR_ATOMIC.load(std::sync::atomic::Ordering::Relaxed);
    if anchor_raw == 0 || anchor_raw == hwnd.0 as isize {
        return;
    }
    let anchor = HWND(anchor_raw as *mut _);
    if !IsWindow(hwnd).as_bool()
        || !IsWindowVisible(hwnd).as_bool()
        || !IsWindow(anchor).as_bool()
        || !IsWindowVisible(anchor).as_bool()
        || (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) == 0
    {
        return;
    }
    if crate::native::pick_lower_in_z_order(anchor, hwnd) != anchor {
        return;
    }
    HOST_Z_REPAIRING.with(|c| c.set(true));
    let _reset = RepairReset(&HOST_Z_REPAIRING);
    let _ = SetWindowPos(
        hwnd,
        anchor,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
    );
    let bd_raw = HOST_BACKDROP_HWND_ATOMIC.load(std::sync::atomic::Ordering::Relaxed);
    if bd_raw != 0 {
        let bd = HWND(bd_raw as *mut _);
        if IsWindow(bd).as_bool() && IsWindowVisible(bd).as_bool() {
            let _ = SetWindowPos(
                bd,
                hwnd,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

impl TaskbarManager {
    pub fn new(
        engine: Arc<RenderEngine>,
        cfg: &Config,
        sys_state: SystemState,
        keep_native_preview: bool,
    ) -> windows::core::Result<Box<Self>> {
        let hinst = unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default() };
        unsafe {
            let bd_cls = to_wide("FluentBarBackdrop");
            let ov_cls = to_wide("FluentBarOverlay");
            let wc_bd = WNDCLASSW {
                lpfnWndProc: Some(backdrop_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(bd_cls.as_ptr()),
                ..Default::default()
            };
            let wc_ov = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(overlay_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(ov_cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_bd);
            let _ = RegisterClassW(&wc_ov);
        }

        refresh_native_task_view_visibility();
        let pinned = scan_pinned_apps(&cfg.pinned_order);
        let live_windows = enumerate_live_windows(&HashSet::new());
        let native_app_order = native_order::read();
        let win_anim = WindowAnimator::new(Arc::clone(&engine));

        let mut mgr = Box::new(Self {
            main_hwnd: HWND::default(),
            engine,
            bars: Vec::new(),
            pinned,
            running_order: Vec::new(),
            taskbar_order: cfg.taskbar_order.clone(),
            native_app_order,
            native_order_refresh: None,
            native_order_requested_at: Instant::now(),
            native_order_dirty: false,
            live_windows,
            flashing: HashSet::new(),
            tray_proxy: None,
            tray_promoted: Vec::new(),
            tray_overflow_list: Vec::new(),
            tray_reg_sync_at: Instant::now(),
            tray_overflow: None,
            app_overflow: None,
            thumbnails: None,
            win_anim,
            plugins: PluginHostManager::new(),
            plugin_width_px: 0,
            last_proxy_geom: None,
            proxy_rebroadcast_after_geom: false,
            last_plugin_slot: None,
            pending_elev_fallback: None,
            pending_toggle_verify: None,
            last_tray_click: None,
            ime_status: query_ime_status(),
            shell_hook_msg: 0,
            taskbar_created_msg: 0,
            last_explorer_recovery_at: None,
            wts_registered: false,
            pending_cmds: Vec::new(),
            hover_thumb_since: None,
            thumb_grace_until: None,
            thumb_source_bar: None,
            thumb_source_key: None,
            thumb_locked_cursor_x: None,
            thumb_aim_anchor: None,
            thumb_aim_until: None,
            thumb_aim_last_dist: None,
            thumb_neighbor_dwell: None,
            pending_workarea_refit_at: None,
            dock_auto_w_log: HashMap::new(),
            in_dock_resize: false,
            interact_timer_ms: 0,
            last_fs_check_at: Instant::now(),
            last_screenshot_check_at: Instant::now(),
            last_screenshot_active: false,
            last_host_anchor_check_at: Instant::now(),
            last_fg_exe_check_at: Instant::now(),
            last_native_enforce_check_at: Instant::now(),
            cached_fg_exe: HashMap::new(),
            last_sys_state: sys_state,
            open_flyouts: OpenFlyoutFlags::default(),
            vol_osd_until: None,
            is_animating: false,
            overflow_drag_promote_active: false,
            incoming_promote_drag: None,
            incoming_promote_btn_up_since: None,
            fg_hook: 0,
            last_effective_dark: cfg.is_dark(),
            keep_native_preview,
            edge_preview: EdgeTriggerPreviewOverlay { hwnds: Vec::new() },
            last_takeover_error: None,
            tray_tooltip: None,
            tray_hover: None,
            tray_neighbor_dwell: None,
            tray_tooltip_hot_until: None,
            suppressed_tray_hover_key: None,
            fg_before_bar_click: None,
            last_external_fg: None,
            app_overflow_prev_fg: None,
            native_hide_enforce_until: None,
            fullscreen_transition_grace_until: None,
            ime_refresh_stage: 0,
            last_shell_redraw_at: None,
            last_clock_second_key: (0, 0, 0, 0, 0, 99),
            cfg: cfg.clone(),
        });

        let raw_ptr: *mut TaskbarManager = &mut *mgr;
        MANAGER_PTR.store(raw_ptr as isize, std::sync::atomic::Ordering::SeqCst);
        if let Some(wa) = &mut mgr.win_anim {
            wa.bind_ptr();
        }

        // Create a dedicated persistent hidden controller window so main_hwnd, shell hooks,
        // timers, and emergency restore survive monitor rebuilds intact.
        let ctrl_hwnd = unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls = to_wide("FluentBarController");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(overlay_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                hinst,
                None,
            )?;
            let _ = ShowWindow(h, SW_HIDE);
            let _ = ChangeWindowMessageFilterEx(h, WM_APP_EMERGENCY_RESTORE, MSGFLT_ALLOW, None);
            let _ = ChangeWindowMessageFilterEx(h, WM_APP_OPEN_SETTINGS, MSGFLT_ALLOW, None);
            let _ = allow_uipi_window_message(h, WM_APP_HANDOFF_QUIT);
            h
        };
        mgr.main_hwnd = ctrl_hwnd;
        FG_NOTIFY_HWND.store(mgr.main_hwnd.0 as isize, std::sync::atomic::Ordering::SeqCst);
        let tc_name = to_wide("TaskbarCreated");
        mgr.taskbar_created_msg = unsafe { RegisterWindowMessageW(PCWSTR(tc_name.as_ptr())) };
        if mgr.taskbar_created_msg != 0 {
            let _ = allow_uipi_window_message(mgr.main_hwnd, mgr.taskbar_created_msg);
        }
        mgr.wts_registered = register_wts_session_notification(mgr.main_hwnd);

        mgr.rebuild_monitors(cfg)?;

        if let Some(first_bar) = mgr.bars.first() {
            let _ = first_bar;
            unsafe {
                let hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(fg_win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                mgr.fg_hook = hook.0 as isize;
                let _ = RegisterShellHookWindow(mgr.main_hwnd);
                let sh_name = to_wide("SHELLHOOK");
                mgr.shell_hook_msg = RegisterWindowMessageW(PCWSTR(sh_name.as_ptr()));
                SetTimer(mgr.main_hwnd, SLOW_TIMER_ID, 1200, None);
                mgr.schedule_next_clock_timer();
            }
            mgr.sync_interact_timer();
        }
        start_ime_watcher(mgr.main_hwnd);
        mgr.sync_ime_watcher_flags();
        mgr.tray_overflow = TrayOverflowPopup::new(Arc::clone(&mgr.engine), mgr.main_hwnd);
        mgr.app_overflow = AppOverflowPopup::new(Arc::clone(&mgr.engine), mgr.main_hwnd);
        mgr.thumbnails = ThumbnailPopup::new(Arc::clone(&mgr.engine), mgr.main_hwnd);
        let tray_overflow_hwnd = mgr
            .tray_overflow
            .as_ref()
            .map(|popup| popup.hwnd)
            .unwrap_or_default();
        mgr.tray_tooltip = TrayTooltipPopup::new(Arc::clone(&mgr.engine), tray_overflow_hwnd);

        mgr.sync_tray_partition();
        mgr.refresh_entries();
        mgr.render_all();
        Ok(mgr)
    }

    pub fn bars_active(&self) -> bool {
        self.cfg.hide_native_taskbar || self.keep_native_preview
    }

    pub fn control_anchor_on_monitor(&self, mon: &MonitorDesc, kind: BarControlKind) -> POINT {
        let bar = self
            .bars
            .iter()
            .find(|b| b.mon.handle == mon.handle)
            .or_else(|| self.bars.iter().find(|b| b.mon.is_primary))
            .or_else(|| self.bars.first());
        if let Some(bar) = bar {
            let sc = bar.scale.max(1.0);
            let bar_edge_y = if self.cfg.bar_edge == BarEdge::Top {
                bar.bar_y + bar.bar_h
            } else {
                bar.bar_y
            };
            let rect = match kind {
                BarControlKind::Start => bar.start_rect,
                BarControlKind::Search => {
                    if bar.search_rect.w > 0.0 { bar.search_rect } else { bar.start_rect }
                }
                BarControlKind::TaskView => {
                    if bar.task_view_rect.w > 0.0 { bar.task_view_rect } else { bar.start_rect }
                }
                BarControlKind::QuickSettings => {
                    if bar.qs_capsule_rect.w > 0.0 {
                        bar.qs_capsule_rect
                    } else if bar.clock_rect.w > 0.0 {
                        bar.clock_rect
                    } else {
                        HitRect::new(0.0, 0.0, 0.0, 0.0)
                    }
                }
                BarControlKind::Clock => bar.clock_rect,
                BarControlKind::Notifications => bar.notif_rect,
                _ => HitRect::new(0.0, 0.0, 0.0, 0.0),
            };
            if rect.w > 0.0 {
                return POINT {
                    x: bar.ov_x + ((rect.x + rect.w * 0.5) * sc).round() as i32,
                    y: bar_edge_y,
                };
            }
        }
        let ay = if self.cfg.bar_edge == BarEdge::Top {
            mon.bounds.top + self.cfg.bar_height
        } else {
            mon.bounds.bottom - self.cfg.bar_height
        };
        let wa = mon.work_area();
        let ax = match kind {
            BarControlKind::QuickSettings | BarControlKind::Clock | BarControlKind::Notifications => {
                mon.bounds.right - 24
            }
            _ => match self.cfg.icon_align {
                IconAlign::Left => wa.left + 26,
                IconAlign::Right => (mon.bounds.right - 260).max(wa.left + 26),
                IconAlign::Center => (mon.bounds.left + mon.bounds.right) / 2,
            },
        };
        POINT { x: ax, y: ay }
    }

    pub fn set_edge_trigger_preview(&mut self, thickness_px: Option<i32>) {
        let mons: Vec<MonitorDesc> = self.bars.iter().map(|b| b.mon.clone()).collect();
        let accent = ThemePalette::from_config(&self.cfg).accent;
        self.edge_preview
            .sync(&mons, self.cfg.bar_edge, thickness_px, accent);
    }

    pub fn has_presented_bar(&self) -> bool {
        self.all_bars_presented()
    }

    pub fn all_bars_presented(&self) -> bool {
        !self.bars.is_empty()
            && self.bars.iter().all(|b| {
                b.first_frame_presented
                    && b.present_gen == b.surface.device_generation
                    && !b.surface.needs_recover_redraw
            })
    }

    pub fn last_external_fg_hwnd(&self) -> Option<HWND> {
        self.last_external_fg.map(|(h, _)| HWND(h as *mut _))
    }

    pub fn sync_ime_watcher_flags(&self) {
        let show_ime = self
            .bars
            .iter()
            .any(|b| self.cfg.effective_show_ime(b.mon.is_primary));
        let kb_hook_active = crate::native::is_global_hotkey_hook_active();
        set_ime_watcher_flags(show_ime, kb_hook_active);
    }

    #[allow(dead_code)]
    fn query_current_ime_status(&self) -> ImeStatus {
        crate::taskbar::ime::query_ime_status_for(self.last_external_fg_hwnd())
    }

    #[allow(dead_code)]
    fn schedule_ime_refresh(&mut self) {
        if self.main_hwnd.0.is_null() {
            return;
        }
        self.ime_refresh_stage = 0;
        if let Some(delay) = next_ime_refresh_delay_ms(0) {
            unsafe {
                let _ = SetTimer(self.main_hwnd, IME_REFRESH_TIMER_ID, delay, None);
            }
        }
    }

    pub fn refresh_ime_status(&mut self) {
        request_ime_refresh_async(self.last_external_fg_hwnd());
    }

    fn sync_interact_timer(&mut self) {
        if self.main_hwnd.0.is_null() {
            return;
        }
        let active_interaction = self.tray_hover.is_some()
            || self.tray_neighbor_dwell.is_some()
            || self.hover_thumb_since.is_some()
            || self.thumb_grace_until.is_some()
            || self.thumb_neighbor_dwell.is_some()
            || self.thumb_aim_until.is_some()
            || self.incoming_promote_drag.is_some()
            || self.thumbnails.as_ref().is_some_and(|t| t.visible)
            || self.tray_tooltip.as_ref().is_some_and(|t| t.visible)
            || self.bars.iter().any(|b| {
                b.hovered_slot.is_some()
                    || b.hovered_control.is_some()
                    || b.drag_from.is_some()
                    || b.tray_drag_id.is_some()
            });
        let pending_fs_confirm = self.bars.iter().any(|b| b.fullscreen_detected_since.is_some());
        let desired = compute_interact_timer_ms(
            active_interaction,
            self.cfg.auto_hide,
            self.pending_workarea_refit_at.is_some(),
            pending_fs_confirm,
            self.native_hide_enforce_until.is_some(),
        );
        if desired != self.interact_timer_ms {
            self.interact_timer_ms = desired;
            unsafe {
                let _ = SetTimer(self.main_hwnd, INTERACT_TIMER_ID, desired, None);
            }
        }
    }

    pub fn is_native_taken_over(&self) -> bool {
        self.cfg.hide_native_taskbar && self.tray_proxy.is_some()
    }

    fn host_overlay_above_anchor(&self) -> Option<HWND> {
        self.tray_proxy
            .as_ref()
            .map(|p| p.hwnd)
            .filter(|&h| unsafe { IsWindow(h).as_bool() && IsWindowVisible(h).as_bool() })
            .or_else(|| self.plugins.primary_overlay_anchor())
    }

    pub fn sync_host_z_anchor_atomics(&self) {
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let ov_raw = self
            .bars
            .get(host_idx)
            .map(|b| b.overlay_hwnd.0 as isize)
            .unwrap_or(0);
        let bd_raw = self
            .bars
            .get(host_idx)
            .filter(|b| {
                matches!(
                    self.cfg.material,
                    BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
                ) && b.rounded_backdrop.is_some()
            })
            .map(|b| b.backdrop_hwnd.0 as isize)
            .unwrap_or(0);
        let anchor_raw = self.host_overlay_above_anchor().map(|h| h.0 as isize).unwrap_or(0);
        HOST_OVERLAY_HWND_ATOMIC.store(ov_raw, std::sync::atomic::Ordering::Relaxed);
        HOST_BACKDROP_HWND_ATOMIC.store(bd_raw, std::sync::atomic::Ordering::Relaxed);
        HOST_ABOVE_ANCHOR_ATOMIC.store(anchor_raw, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn ensure_host_overlay_below_anchor(&self) {
        let screenshot_active = if self.bars_active() {
            crate::native::is_screenshot_overlay_active()
        } else {
            false
        };
        self.ensure_host_overlay_below_anchor_with_screenshot(screenshot_active);
    }

    pub fn ensure_host_overlay_below_anchor_with_screenshot(&self, screenshot_active: bool) {
        self.sync_host_z_anchor_atomics();
        if !self.bars_active() || screenshot_active {
            return;
        }
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let Some(hb) = self.bars.get(host_idx) else {
            return;
        };
        if hb.hidden_for_fullscreen || hb.auto_hidden {
            return;
        }
        let Some(anchor) = self.host_overlay_above_anchor() else {
            return;
        };
        unsafe {
            if !IsWindow(hb.overlay_hwnd).as_bool()
                || !IsWindowVisible(hb.overlay_hwnd).as_bool()
                || !IsWindow(anchor).as_bool()
                || !IsWindowVisible(anchor).as_bool()
                || (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) == 0
            {
                return;
            }
            if crate::native::pick_lower_in_z_order(anchor, hb.overlay_hwnd) == anchor {
                let _ = SetWindowPos(
                    hb.overlay_hwnd,
                    anchor,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
                if matches!(
                    self.cfg.material,
                    BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
                ) && hb.rounded_backdrop.is_some()
                    && IsWindowVisible(hb.backdrop_hwnd).as_bool()
                {
                    let _ = SetWindowPos(
                        hb.backdrop_hwnd,
                        hb.overlay_hwnd,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
        }
    }

    pub fn last_takeover_error(&self) -> Option<&str> {
        self.last_takeover_error.as_deref()
    }

    pub fn release_hosted_windows(&mut self) -> bool {
        if !self.plugins.restore_all() {
            self.record_takeover_failure("plugin_restore_pending".to_owned());
            return false;
        }
        self.plugin_width_px = 0;
        self.last_plugin_slot = None;
        if let Some(proxy) = &self.tray_proxy {
            proxy.sync_plugin_clip();
        }
        true
    }

    fn record_takeover_failure(&mut self, msg: String) {
        eprintln!("[FluentBar] native takeover failed: {msg}");
        self.last_takeover_error = Some(msg.clone());
        let dir = crate::config::Config::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("takeover_diag.log"), format!("{msg}\n"));
    }

    pub fn max_refresh_hz(&self) -> u32 {
        self.bars
            .iter()
            .map(|b| b.mon.refresh_hz.max(60))
            .max()
            .unwrap_or_else(crate::native::max_display_refresh_hz)
    }

    /// Commits native Explorer taskbar takeover ONLY after confirming all replacement bars exist
    /// and cleanly presented a frame on their current device generation (`EndDraw -> Present -> Commit`).
    pub fn commit_native_takeover(&mut self, want_hide: bool) -> bool {
        self.last_takeover_error = None;
        if !want_hide {
            if !self.release_hosted_windows() {
                return false;
            }
            let had_takeover = self.is_native_taken_over()
                || crate::native::has_active_native_takeover_state();
            let shield_hwnd = self
                .bars
                .first()
                .filter(|b| unsafe { IsWindowVisible(b.overlay_hwnd).as_bool() })
                .map(|b| bar_bottom_visible_hwnd(b, &self.cfg));
            self.native_hide_enforce_until = None;
            self.pending_workarea_refit_at = None;
            self.clear_tray_hover_immediately();
            self.tray_proxy = None;
            self.last_proxy_geom = None;
            self.proxy_rebroadcast_after_geom = false;
            if had_takeover {
                let _ = restore_native_taskbar_shielded(shield_hwnd);
            }
            self.cfg.hide_native_taskbar = false;
            if !self.bars_active() {
                for b in &self.bars {
                    unsafe {
                        enforce_bar_z_order(b, &self.cfg, false, None);
                    }
                }
                unsafe {
                    let _ = DwmFlush();
                }
            }
            promote_native_taskbars_topmost();
            if had_takeover {
                let _ = TrayProxy::repopulate_native_tray();
            }
            self.sync_tray_partition();
            self.sync_host_z_anchor_atomics();
            self.render_all();
            return true;
        }
        if self.bars.is_empty() {
            if crate::native::has_active_native_takeover_state() {
                let _ = unregister_appbar();
            }
            self.record_takeover_failure("no_bars".to_string());
            return false;
        }
        if !self.all_bars_presented() {
            for idx in 0..self.bars.len() {
                self.render_bar_for_takeover(idx);
            }
        }
        if !self.all_bars_presented() {
            if crate::native::has_active_native_takeover_state() {
                let _ = unregister_appbar();
            }
            self.record_takeover_failure("first_frame_not_presented".to_string());
            return false;
        }

        // Cover-first: reveal pre-rendered FluentBar surfaces over the taskbar strip and flush DWM
        // BEFORE hiding Explorer's native taskbar underneath so no black uncomposited gap is exposed.
        unsafe {
            let _ = DwmFlush();
        }
        for idx in 0..self.bars.len() {
            let active_fs = if self.cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor(&self.bars[idx].mon)
            } else {
                None
            };
            let hide_fs = active_fs.is_some();
            self.bars[idx].last_fullscreen_hwnd = active_fs.map(|h| h.0 as isize);
            self.bars[idx].fullscreen_summoned_for = None;
            self.bars[idx].fullscreen_detected_since = None;
            self.bars[idx].hidden_for_fullscreen = hide_fs;
            let vis = !hide_fs && !self.cfg.auto_hide;
            unsafe {
                enforce_bar_z_order(&self.bars[idx], &self.cfg, vis, None);
            }
        }
        unsafe {
            let _ = DwmFlush();
        }

        let preserve_native = self.bars.first().is_some_and(|b0| {
            should_preserve_native_workarea(
                self.cfg.bar_style,
                self.cfg.auto_hide,
                self.cfg.bar_edge,
                b0.bar_h,
            )
        });

        // Step A: Hide Explorer's native taskbars underneath the FluentBar cover BEFORE creating TrayProxy.
        if !set_native_taskbar_visible_ex(false, !preserve_native) {
            for b in &self.bars {
                unsafe {
                    enforce_bar_z_order(b, &self.cfg, false, None);
                }
            }
            let detail = crate::native::last_takeover_error()
                .unwrap_or_else(|| "set_native_taskbar_visible_failed".to_string());
            self.record_takeover_failure(detail);
            return false;
        }

        // Step B: Register persistent AppBar ONLY when not preserving Explorer's matching 48px band.
        if !preserve_native && self.cfg.bar_style == BarStyle::Windows11 && !self.cfg.auto_hide {
            if let Some(b0) = self.bars.first() {
                let registered_appbar = register_appbar(
                    self.main_hwnd,
                    self.cfg.bar_edge,
                    RECT {
                        left: b0.bar_x,
                        top: b0.bar_y,
                        right: b0.bar_x + b0.bar_w,
                        bottom: b0.bar_y + b0.bar_h,
                    },
                );
                if !registered_appbar {
                    for b in &self.bars {
                        unsafe {
                            enforce_bar_z_order(b, &self.cfg, false, None);
                        }
                    }
                    crate::native::restore_native_taskbar_if_taken_over();
                    self.record_takeover_failure("register_appbar_failed".to_string());
                    return false;
                }
            }
        } else {
            let _ = unregister_appbar();
        }

        // Step C: Start TrayProxy host after native bars are hidden cleanly
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let init_rc = self
            .bars
            .get(host_idx)
            .or_else(|| self.bars.first())
            .map(|b| RECT {
                left: b.bar_x,
                top: b.bar_y,
                right: b.bar_x + b.bar_w,
                bottom: b.bar_y + b.bar_h,
            })
            .unwrap_or(RECT {
                left: 0,
                top: 1032,
                right: 1920,
                bottom: 1080,
            });
        if self.tray_proxy.is_none() {
            self.tray_proxy = TrayProxy::start(self.main_hwnd, &self.engine, init_rc, self.cfg.bar_edge);
            self.last_proxy_geom = None;
            self.proxy_rebroadcast_after_geom = false;
            if let Some(pop) = &mut self.tray_overflow {
                if let Some(p) = &self.tray_proxy {
                    pop.set_placement_store(p.placement_arc());
                }
            }
        }
        if self.tray_proxy.is_none() {
            for b in &self.bars {
                unsafe {
                    enforce_bar_z_order(b, &self.cfg, false, None);
                }
            }
            self.cfg.hide_native_taskbar = false;
            crate::native::restore_native_taskbar_if_taken_over();
            self.record_takeover_failure("tray_proxy_start_failed".to_string());
            return false;
        }

        // Step D: Commit active takeover state, adopt plugins, and reveal ALL monitor bars
        self.cfg.hide_native_taskbar = true;
        if let (Some(pop), Some(proxy)) = (&mut self.tray_overflow, &self.tray_proxy) {
            pop.set_placement_store(proxy.placement_arc());
        }
        let proxy_hwnd = self.tray_proxy.as_ref().map(|p| p.hwnd);
        let host_mon = self
            .bars
            .get(host_idx)
            .or_else(|| self.bars.first())
            .map(|b| b.mon.clone());
        self.plugins.set_diag_tray_count(self.tray_proxy.as_ref().map(|p| p.icon_count()).unwrap_or(0));
        self.plugin_width_px = self.plugins.scan_and_adopt(
            self.main_hwnd,
            proxy_hwnd,
            host_mon.as_ref(),
            self.cfg.bar_edge,
        );

        for idx in 0..self.bars.len() {
            let active_fs = if self.cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor(&self.bars[idx].mon)
            } else {
                None
            };
            let hide_fs = active_fs.is_some();
            self.bars[idx].last_fullscreen_hwnd = active_fs.map(|h| h.0 as isize);
            self.bars[idx].fullscreen_summoned_for = None;
            self.bars[idx].fullscreen_detected_since = None;
            self.bars[idx].hidden_for_fullscreen = hide_fs;
            if !self.cfg.auto_hide {
                self.bars[idx].auto_hidden = false;
                self.bars[idx].auto_hide_hover_since = None;
                self.bars[idx].auto_hide_leave_since = None;
                self.bars[idx].auto_hide_slide.snap(0.0);
                self.bars[idx].surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
                let _ = self.bars[idx].surface.commit_transform();
            }
            let vis = !self.bars[idx].hidden_for_fullscreen && !self.bars[idx].auto_hidden;
            if idx == host_idx {
                if let Some(p) = &self.tray_proxy {
                    p.set_visible(vis);
                    if vis {
                        p.keep_topmost(
                            true,
                            bar_bottom_visible_hwnd(&self.bars[idx], &self.cfg),
                        );
                    }
                }
            }
            let above_anchor = if idx == host_idx {
                self.host_overlay_above_anchor()
            } else {
                None
            };
            unsafe {
                enforce_bar_z_order(&self.bars[idx], &self.cfg, vis, above_anchor);
            }
        }
        self.native_hide_enforce_until = Some(Instant::now() + Duration::from_secs(2));
        self.sync_interact_timer();
        self.sync_tray_partition();
        self.sync_host_z_anchor_atomics();
        self.render_all();
        true
    }

    /// Renders and reveals replacement bars using `real_cfg` BEFORE signaling an existing instance
    /// to hand off via `WM_APP_HANDOFF_QUIT`, ensuring zero visual flash across restarts.
    pub fn prepare_and_reveal_for_handoff(&mut self, real_cfg: &Config) {
        let mut handoff_cfg = real_cfg.clone();
        handoff_cfg.hide_native_taskbar = false;
        self.update_config(&handoff_cfg);
        for idx in 0..self.bars.len() {
            self.render_bar_for_takeover(idx);
        }
        unsafe {
            let _ = DwmFlush();
        }
        for idx in 0..self.bars.len() {
            let active_fs = if handoff_cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor(&self.bars[idx].mon)
            } else {
                None
            };
            let hide_fs = active_fs.is_some();
            self.bars[idx].last_fullscreen_hwnd = active_fs.map(|h| h.0 as isize);
            self.bars[idx].fullscreen_summoned_for = None;
            self.bars[idx].fullscreen_detected_since = None;
            self.bars[idx].hidden_for_fullscreen = hide_fs;
            let vis = !hide_fs && !handoff_cfg.auto_hide;
            unsafe {
                enforce_bar_z_order(&self.bars[idx], &handoff_cfg, vis, None);
            }
        }
        unsafe {
            let _ = DwmFlush();
        }
    }

    pub fn rebuild_monitors(&mut self, cfg: &Config) -> windows::core::Result<()> {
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
        struct PartialBarsGuard(Vec<BarViewState>);
        impl Drop for PartialBarsGuard {
            fn drop(&mut self) {
                for b in self.0.drain(..) {
                    unsafe {
                        let _ = DestroyWindow(b.overlay_hwnd);
                        let _ = DestroyWindow(b.backdrop_hwnd);
                    }
                }
            }
        }

        if self.engine.is_device_lost() {
            if let Ok(fresh) = RenderEngine::new() {
                self.engine = Arc::new(fresh);
            }
        }

        sync_running_order(&self.pinned, &self.live_windows, &mut self.running_order);

        let monitors = crate::native::enumerate_monitors();
        let filtered: Vec<MonitorDesc> = match cfg.multi_monitor_mode {
            MultiMonitorMode::PrimaryOnly => monitors.into_iter().filter(|m| m.is_primary).collect(),
            MultiMonitorMode::AllMonitors => monitors,
        };

        let hinst = unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default() };
        let bd_cls = to_wide("FluentBarBackdrop");
        let ov_cls = to_wide("FluentBarOverlay");

        let mut new_bars = PartialBarsGuard(Vec::with_capacity(filtered.len()));
        let mut pending_appbar: Option<(HWND, BarEdge, RECT)> = None;

        for (idx, mon) in filtered.into_iter().enumerate() {
            let geom = compute_bar_geometry(&mon, cfg, None, self.keep_native_preview);
            let bd_title = to_wide(&format!("FluentBarBackdrop_{idx}"));
            let ov_title = to_wide(&format!("FluentBarOverlay_{idx}"));

            unsafe {
                let backdrop_hwnd = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST
                        | WS_EX_NOACTIVATE
                        | WS_EX_TRANSPARENT,
                    PCWSTR(bd_cls.as_ptr()),
                    PCWSTR(bd_title.as_ptr()),
                    WS_POPUP,
                    geom.bar_x,
                    geom.bar_y,
                    geom.bar_w,
                    geom.bar_h,
                    None,
                    None,
                    hinst,
                    None,
                )?;
                let mut bd_guard = HwndGuard(backdrop_hwnd);
                let use_blur_bd = bar_needs_backdrop_host(cfg);
                let mut rounded_backdrop = None;
                if use_blur_bd {
                    let r_px = if cfg.bar_style == BarStyle::FloatingDock {
                        (cfg.dock_corner_radius.min(cfg.bar_height as f32 * 0.5)) * geom.scale
                    } else {
                        0.0
                    };
                    let sigma = crate::render::compute_glass_blur_sigma(cfg.material, cfg.glass_blur);
                    let sat = crate::render::compute_glass_vibrancy_saturation(
                        cfg.material,
                        cfg.dock_highlight_strength,
                        cfg.liquid_specular,
                    );
                    let bd_op = crate::render::compute_glass_backdrop_opacity(cfg.material, cfg.glass_blur);
                    rounded_backdrop = crate::render::RoundedBackdropHost::new_with_options(
                        backdrop_hwnd,
                        geom.bar_w as f32,
                        geom.bar_h as f32,
                        r_px,
                        sigma,
                        sat,
                        bd_op,
                    );
                }
                let excl_peek: BOOL = BOOL::from(true);
                let _ = DwmSetWindowAttribute(
                    backdrop_hwnd,
                    DWMWA_EXCLUDED_FROM_PEEK,
                    &excl_peek as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
                let overlay_hwnd = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    PCWSTR(ov_cls.as_ptr()),
                    PCWSTR(ov_title.as_ptr()),
                    WS_POPUP,
                    geom.ov_x,
                    geom.ov_y,
                    geom.ov_w,
                    geom.ov_h,
                    None,
                    None,
                    hinst,
                    None,
                )?;
                let mut ov_guard = HwndGuard(overlay_hwnd);
                let _ = DwmSetWindowAttribute(
                    overlay_hwnd,
                    DWMWA_EXCLUDED_FROM_PEEK,
                    &excl_peek as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
                let surface = DCompSurface::new(&self.engine, overlay_hwnd, geom.ov_w, geom.ov_h)?;

                let _ = SetWindowPos(
                    overlay_hwnd,
                    HWND_TOPMOST,
                    geom.ov_x,
                    geom.ov_y,
                    geom.ov_w,
                    geom.ov_h,
                    SWP_NOACTIVATE,
                );
                if idx == 0
                    && cfg.hide_native_taskbar
                    && cfg.bar_style == BarStyle::Windows11
                    && !cfg.auto_hide
                    && !should_preserve_native_workarea(cfg.bar_style, cfg.auto_hide, cfg.bar_edge, geom.bar_h)
                {
                    pending_appbar = Some((
                        self.main_hwnd,
                        cfg.bar_edge,
                        RECT {
                            left: geom.bar_x,
                            top: geom.bar_y,
                            right: geom.bar_x + geom.bar_w,
                            bottom: geom.bar_y + geom.bar_h,
                        },
                    ));
                }

                ov_guard.0 = HWND::default();
                bd_guard.0 = HWND::default();
                let mut bar = BarViewState {
                    mon,
                    backdrop_hwnd,
                    rounded_backdrop,
                    mica_wallpaper: None,
                    wallpaper_luma: None,
                    live_backdrop_luma: None,
                    segment_dark_backdrop: [cfg.is_dark(); crate::render::LIVE_BAR_LUMA_COLS],
                    last_drawn_tint: (if cfg.is_dark() { 0.1 } else { 0.95 }, 0.05),
                    last_backdrop_sample_at: None,
                    backdrop_resample_requested: true,
                    overlay_rgn_rect: None,
                    overlay_hwnd,
                    surface,
                    surface_gen: 0,
                    icons: IconCache::new(),
                    tray_bitmaps: Default::default(),
                    ime_icons: ImeIconCache::new(),
                    entries: Vec::new(),
                    slots: Vec::new(),
                    anim: DockAnimState::new(),
                    cursor_local: None,
                    hovered_slot: None,
                    pressed_slot: None,
                    hovered_control: None,
                    ctx_locked_cursor_x: None,
                    ctx_locked_slot_key: None,
                    ctx_locked_since: None,
                    drag_from: None,
                    drag_start_pt: None,
                    drag_active: false,
                    drag_grab_offset_x: 0.0,
                    drag_cursor_lx: 0.0,
                    drag_lift: Spring::new(0.0, 0.16, 0.12),
                    drag_visual_x: Spring::new(0.0, 0.11, 0.0),
                    tray_drag_id: None,
                    tray_drag_key: None,
                    tray_drag_start: None,
                    tray_drag_active: false,
                    tray_drag_swapped: false,
                    tray_drag_lx: 0.0,
                    tray_drag_ly: 0.0,
                    tray_drag_over_overflow: false,
                    tray_drag_in_overflow_popup: false,
                    tray_drag_lift: Spring::new(0.0, 0.14, 0.12),
                    tray_x_offsets: Vec::new(),
                    last_drag_poll_pt: None,
                    pre_drag_btn_up_since: None,
                    suppress_lbutton_up_until: None,
                    last_frame: Instant::now(),
                    needs_render: true,
                    first_frame_presented: false,
                    present_gen: 0,
                    visible_promoted_count: 0,
                    cached_clock_key: (0, 0, 0, 0, 0, 99),
                    cached_clock_sig: String::new(),
                    cached_time_str: String::new(),
                    cached_date_str: String::new(),
                    cached_clock_time_meas: (String::new(), 0.0),
                    cached_clock_date_meas: (String::new(), 0.0),
                    cached_clock_w: 60.0,
                    hidden_for_fullscreen: false,
                    last_fullscreen_hwnd: None,
                    fullscreen_summoned_for: None,
                    fullscreen_detected_since: None,
                    auto_hidden: false,
                    auto_hide_hover_since: None,
                    auto_hide_leave_since: None,
                    auto_hide_slide: Spring::new(0.0, 0.14, 0.02),
                    layout_bounds: geom.layout_bounds,
                    start_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    search_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    task_view_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    app_overflow_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    tray_overflow_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    tray_rects: Vec::new(),
                    sys_monitor_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    ime_mode_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    ime_brand_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    qs_capsule_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    clock_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    notif_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    show_desktop_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    visible_app_count: 0,
                    eff_icon_size: cfg.icon_size,
                    eff_icon_gap: cfg.icon_gap,
                    bar_x: geom.bar_x,
                    bar_y: geom.bar_y,
                    bar_w: geom.bar_w,
                    bar_h: geom.bar_h,
                    ov_x: geom.ov_x,
                    ov_y: geom.ov_y,
                    ov_w: geom.ov_w,
                    ov_h: geom.ov_h,
                    scale: geom.scale,
                    right_reserve_x: (geom.ov_w as f32 / geom.scale) - 180.0,
                };
                bar.entries = build_taskbar_entries(
                    &self.pinned,
                    &self.live_windows,
                    bar.mon.handle,
                    bar.mon.is_primary,
                    cfg.window_scope,
                    &self.running_order,
                    &self.taskbar_order,
                );
                self.native_app_order.apply_with_moves(&mut bar.entries, &cfg.app_order_moves);
                bar.anim.sync_len_params(
                    bar.entries.len(),
                    cfg.dock_anim_preset,
                    cfg.spring_response,
                    cfg.spring_bounce,
                );
                new_bars.0.push(bar);
            }
        }

        // All new monitor surfaces succeeded; render first frame BEFORE showing new bars or tearing
        // down old bars so transitions never expose a black unrendered frame or empty taskbar gap.
        self.cfg = cfg.clone();
        self.dock_auto_w_log.clear();
        let old_bars = std::mem::take(&mut self.bars);
        self.bars = std::mem::take(&mut new_bars.0);
        if let Some((appbar_hwnd, edge, rc)) = pending_appbar {
            register_appbar(appbar_hwnd, edge, rc);
        } else {
            let _ = unregister_appbar();
        }
        self.render_all();
        unsafe {
            let _ = DwmFlush();
        }

        self.last_proxy_geom = None;
        self.last_plugin_slot = None;
        let bars_active = self.bars_active();
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        if bars_active {
            for idx in 0..self.bars.len() {
                let show_bar = !self.bars[idx].hidden_for_fullscreen && !self.bars[idx].auto_hidden;
                if idx == host_idx {
                    if let Some(proxy) = &self.tray_proxy {
                        proxy.set_visible(show_bar);
                        if show_bar {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(&self.bars[idx], cfg));
                        }
                    }
                }
                let anchor = if idx == host_idx {
                    self.host_overlay_above_anchor()
                } else {
                    None
                };
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], cfg, show_bar, anchor);
                }
            }
            if self.tray_proxy.is_none() {
                self.plugins.keep_above_bar();
            }
        } else {
            for b in &self.bars {
                unsafe {
                    enforce_bar_z_order(b, cfg, false, None);
                }
            }
        }
        unsafe {
            let _ = DwmFlush();
        }
        for b in old_bars {
            unsafe {
                let _ = DestroyWindow(b.overlay_hwnd);
                let _ = DestroyWindow(b.backdrop_hwnd);
            }
        }
        self.sync_host_z_anchor_atomics();
        Ok(())
    }

    fn reposition_bars_in_place(&mut self, cfg: &Config) {
        self.reposition_bars_in_place_ex(cfg, true);
    }

    fn reposition_bars_in_place_ex(&mut self, cfg: &Config, allow_workarea_sync: bool) {
        let mut geom_changed_any = false;
        let mut bd_toggled = Vec::new();
        let bars_active = self.bars_active();
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        for (idx, bar) in self.bars.iter_mut().enumerate() {
            let geom = compute_bar_geometry(
                &bar.mon,
                cfg,
                self.dock_auto_w_log.get(&idx).copied(),
                self.keep_native_preview,
            );
            bar.layout_bounds = geom.layout_bounds;
            let geom_changed = geom.bar_x != bar.bar_x
                || geom.bar_y != bar.bar_y
                || geom.bar_w != bar.bar_w
                || geom.bar_h != bar.bar_h
                || geom.ov_x != bar.ov_x
                || geom.ov_y != bar.ov_y
                || geom.ov_w != bar.ov_w
                || geom.ov_h != bar.ov_h;

            if geom_changed {
                geom_changed_any = true;
                bar.bar_x = geom.bar_x;
                bar.bar_y = geom.bar_y;
                bar.bar_w = geom.bar_w;
                bar.bar_h = geom.bar_h;
                bar.ov_x = geom.ov_x;
                bar.ov_y = geom.ov_y;
                bar.ov_w = geom.ov_w;
                bar.ov_h = geom.ov_h;
                bar.scale = geom.scale;
                let _ = bar.surface.resize(geom.ov_w, geom.ov_h);
                bar.overlay_rgn_rect = None;
                bar.first_frame_presented = false;
                bar.present_gen = 0;
                unsafe {
                    let _ = SetWindowPos(
                        bar.backdrop_hwnd,
                        HWND_TOPMOST,
                        geom.bar_x,
                        geom.bar_y,
                        geom.bar_w,
                        geom.bar_h,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                    let _ = SetWindowPos(
                        bar.overlay_hwnd,
                        HWND_TOPMOST,
                        geom.ov_x,
                        geom.ov_y,
                        geom.ov_w,
                        geom.ov_h,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
            }

            let was_bd_vis = unsafe { IsWindowVisible(bar.backdrop_hwnd).as_bool() };
            sync_bar_backdrop(bar, &geom, cfg);
            let bar_vis = bars_active && !bar.hidden_for_fullscreen && !bar.auto_hidden;
            let want_bd_vis = bar_vis && bar_needs_backdrop_host(cfg) && bar.rounded_backdrop.is_some();
            if was_bd_vis != want_bd_vis {
                bd_toggled.push(idx);
            }
            bar.needs_render = true;
        }

        // Present resized swapchain frames IMMEDIATELY before cross-process workarea/Z-order calls.
        self.render_dirty_bars();

        if geom_changed_any || !bd_toggled.is_empty() {
            for idx in 0..self.bars.len() {
                if !geom_changed_any && !bd_toggled.contains(&idx) {
                    continue;
                }
                let ext_attached = self.plugins.attached_drawing_rects().next().is_some();
                let above_anchor = if idx == proxy_host_idx {
                    self.tray_proxy
                        .as_ref()
                        .filter(|_| ext_attached)
                        .map(|p| p.hwnd)
                        .or_else(|| self.plugins.primary_overlay_anchor())
                } else {
                    None
                };
                unsafe {
                    let vis = bars_active && !self.bars[idx].hidden_for_fullscreen && !self.bars[idx].auto_hidden;
                    enforce_bar_z_order(&self.bars[idx], cfg, vis, above_anchor);
                }
            }
        }

        if geom_changed_any {
            self.last_proxy_geom = None;
            self.last_plugin_slot = None;
        }
        if (geom_changed_any || !bd_toggled.is_empty()) && !crate::native::is_screenshot_overlay_active() {
            self.plugins.keep_above_bar();
            let host_anchor = self.host_overlay_above_anchor();
            if let Some(host_bar) = self.bars.get(proxy_host_idx).or_else(|| self.bars.first()) {
                if let Some(proxy) = &self.tray_proxy {
                    let host_vis = !host_bar.hidden_for_fullscreen && !host_bar.auto_hidden;
                    proxy.set_visible(host_vis);
                    if host_vis {
                        proxy.keep_topmost(true, bar_bottom_visible_hwnd(host_bar, cfg));
                        unsafe {
                            enforce_bar_z_order(
                                host_bar,
                                cfg,
                                true,
                                host_anchor,
                            );
                        }
                    }
                } else if !host_bar.hidden_for_fullscreen && !host_bar.auto_hidden {
                    if let Some(ah) = self.plugins.primary_overlay_anchor() {
                        unsafe {
                            enforce_bar_z_order(host_bar, cfg, true, Some(ah));
                        }
                    }
                }
            }
        }
        if allow_workarea_sync && geom_changed_any && cfg.hide_native_taskbar {
            self.sync_workarea_for_config(cfg);
        }
    }

    pub fn update_config(&mut self, cfg: &Config) {
        if !cfg.hide_native_taskbar && self.cfg.hide_native_taskbar && !self.release_hosted_windows() {
            return;
        }
        if !self.bars.is_empty() && is_pure_visual_config_change(&self.cfg, cfg) {
            let reset_luma = cfg.theme_mode != self.cfg.theme_mode || cfg.material != self.cfg.material;
            self.last_effective_dark = cfg.is_dark();
            self.cfg = cfg.clone();
            let bars_active = self.bars_active();
            let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
            let mut z_toggle_bars = Vec::new();
            for (idx, bar) in self.bars.iter_mut().enumerate() {
                if reset_luma {
                    bar.live_backdrop_luma = None;
                    bar.segment_dark_backdrop = [cfg.is_dark(); crate::render::LIVE_BAR_LUMA_COLS];
                }
                bar.backdrop_resample_requested = true;
                let geom = BarGeom {
                    layout_bounds: bar.layout_bounds,
                    bar_x: bar.bar_x,
                    bar_y: bar.bar_y,
                    bar_w: bar.bar_w,
                    bar_h: bar.bar_h,
                    ov_x: bar.ov_x,
                    ov_y: bar.ov_y,
                    ov_w: bar.ov_w,
                    ov_h: bar.ov_h,
                    scale: bar.scale,
                };
                let was_bd_vis = unsafe { IsWindowVisible(bar.backdrop_hwnd).as_bool() };
                sync_bar_backdrop(bar, &geom, cfg);
                let bar_vis = bars_active && !bar.hidden_for_fullscreen && !bar.auto_hidden;
                let want_bd = bar_vis && bar_needs_backdrop_host(cfg) && bar.rounded_backdrop.is_some();
                if want_bd != was_bd_vis {
                    z_toggle_bars.push((idx, bar_vis));
                }
                bar.needs_render = true;
            }
            self.render_dirty_bars();
        self.sync_ime_watcher_flags();
            if !z_toggle_bars.is_empty() && !crate::native::is_screenshot_overlay_active() {
                let host_anchor = self.host_overlay_above_anchor();
                let ext_attached = self.plugins.attached_drawing_rects().next().is_some();
                for (idx, bar_vis) in z_toggle_bars {
                    if idx == proxy_host_idx {
                        if let Some(proxy) = &self.tray_proxy {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(&self.bars[idx], cfg));
                        }
                    }
                    let above_anchor = if idx == proxy_host_idx {
                        if ext_attached {
                            host_anchor
                        } else {
                            self.plugins.primary_overlay_anchor()
                        }
                    } else {
                        None
                    };
                    unsafe {
                        enforce_bar_z_order(&self.bars[idx], cfg, bar_vis, above_anchor);
                    }
                }
            }
            return;
        }
        let prev_auto_hide = self.cfg.auto_hide;
        let prev_bar_style = self.cfg.bar_style;
        let prev_bar_edge = self.cfg.bar_edge;
        let prev_bar_height = self.cfg.bar_height;

        let prev_theme_mode = self.cfg.theme_mode;
        let prev_material = self.cfg.material;
        let dark_changed = cfg.is_dark() != self.last_effective_dark;
        self.last_effective_dark = cfg.is_dark();

        let need_rebuild = cfg.bar_style != self.cfg.bar_style
            || cfg.bar_edge != self.cfg.bar_edge
            || cfg.multi_monitor_mode != self.cfg.multi_monitor_mode
            || cfg.hide_native_taskbar != self.cfg.hide_native_taskbar;

        let need_in_place = !need_rebuild
            && (cfg.bar_height != self.cfg.bar_height
                || (cfg.dock_margin - self.cfg.dock_margin).abs() > 0.2
                || (cfg.dock_corner_radius - self.cfg.dock_corner_radius).abs() > 0.2
                || cfg.dock_auto_width != self.cfg.dock_auto_width
                || cfg.tray_scope != self.cfg.tray_scope
                || cfg.theme_mode != self.cfg.theme_mode
                || dark_changed
                || cfg.material != self.cfg.material
                || (cfg.glass_blur - self.cfg.glass_blur).abs() > 0.01
                || (cfg.dock_highlight_strength - self.cfg.dock_highlight_strength).abs() > 0.02
                || cfg.liquid_specular != self.cfg.liquid_specular);

        if !cfg.dock_auto_width || cfg.bar_style != BarStyle::FloatingDock {
            self.dock_auto_w_log.clear();
        }

        let spring_changed = (cfg.spring_response - self.cfg.spring_response).abs() > 1e-4
            || (cfg.spring_bounce - self.cfg.spring_bounce).abs() > 1e-4
            || cfg.dock_anim_preset != self.cfg.dock_anim_preset;

        if cfg.pinned_order != self.cfg.pinned_order {
            self.pinned = scan_pinned_apps(&cfg.pinned_order);
        }
        if cfg.taskbar_order != self.cfg.taskbar_order && !cfg.taskbar_order.is_empty() {
            self.taskbar_order = cfg.taskbar_order.clone();
        }
        self.cfg = cfg.clone();
        if need_rebuild {
            let _ = self.rebuild_monitors(cfg);
            if cfg.hide_native_taskbar && self.tray_proxy.is_none() {
                let host_idx = self.tray_host_bar_idx().unwrap_or(0);
                let init_rc = self
                    .bars
                    .get(host_idx)
                    .or_else(|| self.bars.first())
                    .map(|b| RECT {
                        left: b.bar_x,
                        top: b.bar_y,
                        right: b.bar_x + b.bar_w,
                        bottom: b.bar_y + b.bar_h,
                    })
                    .unwrap_or(RECT {
                        left: 0,
                        top: 1032,
                        right: 1920,
                        bottom: 1080,
                    });
                self.tray_proxy = TrayProxy::start(self.main_hwnd, &self.engine, init_rc, cfg.bar_edge);
                if let Some((p, host_bar)) = self
                    .tray_proxy
                    .as_ref()
                    .zip(self.bars.get(host_idx).or_else(|| self.bars.first()))
                {
                    let host_vis = self.bars_active() && !host_bar.hidden_for_fullscreen && !host_bar.auto_hidden;
                    p.set_visible(host_vis);
                    if host_vis {
                        p.keep_topmost(true, bar_bottom_visible_hwnd(host_bar, cfg));
                    }
                    unsafe {
                        enforce_bar_z_order(
                            host_bar,
                            cfg,
                            host_vis,
                            self.host_overlay_above_anchor(),
                        );
                    }
                }
                self.last_proxy_geom = None;
                self.proxy_rebroadcast_after_geom = false;
                if let Some(pop) = &mut self.tray_overflow {
                    if let Some(p) = &self.tray_proxy {
                        pop.set_placement_store(p.placement_arc());
                    }
                }
            } else if !cfg.hide_native_taskbar {
                self.tray_proxy = None;
                self.last_proxy_geom = None;
                self.proxy_rebroadcast_after_geom = false;
            }
        } else {
            if need_in_place {
                self.reposition_bars_in_place_ex(cfg, false);
            }
            self.refresh_entries();
        }
        if spring_changed {
            for bar in &mut self.bars {
                bar.anim.sync_len_params(
                    bar.entries.len(),
                    cfg.dock_anim_preset,
                    cfg.spring_response,
                    cfg.spring_bounce,
                );
                bar.needs_render = true;
            }
            self.wake_vsync();
        }
        if need_in_place {
            for bar in &mut self.bars {
                if cfg.theme_mode != prev_theme_mode || cfg.material != prev_material {
                    bar.live_backdrop_luma = None;
                    bar.segment_dark_backdrop = [cfg.is_dark(); crate::render::LIVE_BAR_LUMA_COLS];
                }
                bar.backdrop_resample_requested = true;
            }
        }
        self.plugin_width_px = if cfg.hide_native_taskbar {
            let host_idx = self.tray_host_bar_idx().unwrap_or(0);
            let pmon = self.bars.get(host_idx).or_else(|| self.bars.first()).map(|b| b.mon.clone());
            let proxy_hwnd = self.tray_proxy.as_ref().map(|p| p.hwnd);
            self.plugins
                .scan_and_adopt(self.main_hwnd, proxy_hwnd, pmon.as_ref(), cfg.bar_edge)
        } else {
            0
        };
        if !self.bars_active() {
            for b in &self.bars {
                unsafe {
                    enforce_bar_z_order(b, cfg, false, None);
                }
            }
        } else if !cfg.auto_hide {
            let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
            for b_idx in 0..self.bars.len() {
                let was_hidden = self.bars[b_idx].auto_hidden;
                let slide_off = self.bars[b_idx].auto_hide_slide.value.abs() > 0.001;
                let b = &mut self.bars[b_idx];
                b.auto_hidden = false;
                b.auto_hide_hover_since = None;
                b.auto_hide_leave_since = None;
                if was_hidden || prev_auto_hide || slide_off {
                    b.auto_hide_slide.snap(0.0);
                    b.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
                    let _ = b.surface.commit_transform();
                }
                if (was_hidden || unsafe { !IsWindowVisible(b.overlay_hwnd).as_bool() })
                    && !b.hidden_for_fullscreen
                {
                    if b_idx == proxy_host_idx {
                        if let Some(proxy) = &self.tray_proxy {
                            proxy.set_visible(true);
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(b, cfg));
                        }
                    }
                    let anchor_for_bar = if b_idx == proxy_host_idx {
                        self.tray_proxy
                            .as_ref()
                            .map(|p| p.hwnd)
                            .filter(|&h| unsafe { IsWindow(h).as_bool() && IsWindowVisible(h).as_bool() })
                            .or_else(|| self.plugins.primary_overlay_anchor())
                    } else {
                        None
                    };
                    unsafe {
                        enforce_bar_z_order(&self.bars[b_idx], cfg, true, anchor_for_bar);
                    }
                    self.bars[b_idx].needs_render = true;
                }
            }
        } else if !cfg.animations_enabled {
            for b in &mut self.bars {
                b.auto_hide_slide.snap(0.0);
                b.auto_hide_slide.set_target(0.0);
                b.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
                let _ = b.surface.commit_transform();
            }
        }

        self.sync_tray_partition();
        self.sync_host_z_anchor_atomics();
        if !need_in_place {
            for b in &mut self.bars {
                b.needs_render = true;
            }
        }
        self.render_dirty_bars();
        self.sync_ime_watcher_flags();

        if !cfg.hide_native_taskbar {
            let _ = unregister_appbar();
            self.pending_workarea_refit_at = None;
        } else if cfg.auto_hide != prev_auto_hide
            || cfg.bar_style != prev_bar_style
            || cfg.bar_edge != prev_bar_edge
            || cfg.bar_height != prev_bar_height
        {
            self.sync_workarea_for_config(cfg);
            let preserve_native = self.bars.first().is_some_and(|b0| {
                should_preserve_native_workarea(cfg.bar_style, cfg.auto_hide, cfg.bar_edge, b0.bar_h)
            });
            if !preserve_native
                && (cfg.auto_hide != prev_auto_hide
                    || cfg.bar_style != prev_bar_style
                    || (cfg.bar_height != prev_bar_height && cfg.bar_style == BarStyle::Windows11 && !cfg.auto_hide))
            {
                self.pending_workarea_refit_at = Some(Instant::now() + Duration::from_millis(250));
            }
        }
        self.sync_interact_timer();
    }

    fn sync_workarea_for_config(&self, cfg: &Config) {
        if !cfg.hide_native_taskbar {
            let _ = unregister_appbar();
            return;
        }
        let Some(b0) = self.bars.first() else {
            return;
        };
        if should_preserve_native_workarea(cfg.bar_style, cfg.auto_hide, cfg.bar_edge, b0.bar_h) {
            let _ = unregister_appbar();
            let _ = crate::native::set_native_taskbar_autohide(false);
            enforce_native_taskbar_hidden();
        } else if cfg.bar_style == BarStyle::Windows11 && !cfg.auto_hide {
            let _ = crate::native::set_native_taskbar_autohide(true);
            let _ = register_appbar(
                self.main_hwnd,
                cfg.bar_edge,
                RECT {
                    left: b0.bar_x,
                    top: b0.bar_y,
                    right: b0.bar_x + b0.bar_w,
                    bottom: b0.bar_y + b0.bar_h,
                },
            );
        } else {
            let _ = crate::native::set_native_taskbar_autohide(true);
            let _ = unregister_appbar();
        }
    }

    fn monitors_layout_changed(&self, cfg: &Config) -> bool {
        let monitors = crate::native::enumerate_monitors();
        let filtered: Vec<MonitorDesc> = match cfg.multi_monitor_mode {
            MultiMonitorMode::PrimaryOnly => monitors.into_iter().filter(|m| m.is_primary).collect(),
            MultiMonitorMode::AllMonitors => monitors,
        };
        if filtered.len() != self.bars.len() {
            return true;
        }
        filtered.iter().zip(&self.bars).any(|(m, b)| {
            m.handle != b.mon.handle
                || m.bounds != b.mon.bounds
                || m.dpi != b.mon.dpi
                || m.is_primary != b.mon.is_primary
        })
    }

    fn refresh_in_place_after_system_event(&mut self) {
        self.invalidate_wallpaper_cache();
        if self.is_native_taken_over() {
            enforce_native_taskbar_hidden();
            if is_appbar_registered() {
                if let Some(b0) = self.bars.first() {
                    let rc = RECT {
                        left: b0.bar_x,
                        top: b0.bar_y,
                        right: b0.bar_x + b0.bar_w,
                        bottom: b0.bar_y + b0.bar_h,
                    };
                    if !appbar_workarea_intact(self.cfg.bar_edge, rc) {
                        let _ = register_appbar(self.main_hwnd, self.cfg.bar_edge, rc);
                    }
                }
            }
        }
        self.render_all();
        if self.bars_active() {
            let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
            for idx in 0..self.bars.len() {
                let show_bar = !self.bars[idx].hidden_for_fullscreen && !self.bars[idx].auto_hidden;
                if idx == proxy_host_idx {
                    if let Some(proxy) = &self.tray_proxy {
                        proxy.set_visible(show_bar);
                        if show_bar {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(&self.bars[idx], &self.cfg));
                        }
                    }
                }
                let anchor = if idx == proxy_host_idx {
                    self.host_overlay_above_anchor()
                } else {
                    None
                };
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], &self.cfg, show_bar, anchor);
                }
            }
            if !crate::native::is_screenshot_overlay_active() {
                self.plugins.keep_above_bar();
            }
        }
    }

    pub fn schedule_workarea_release_refit(&mut self) {
        if self.cfg.hide_native_taskbar
            && (self.cfg.bar_style == BarStyle::FloatingDock || self.cfg.auto_hide)
        {
            unregister_appbar();
            self.pending_workarea_refit_at = Some(Instant::now() + Duration::from_millis(300));
        }
    }

    pub fn native_drawing_counts(&self) -> (usize, usize) {
        let native = native_attached_drawings().len();
        let hosted = self.tray_proxy.as_ref().map_or(0, |proxy| attached_drawings(proxy.hwnd).len());
        (native, hosted)
    }

    pub fn native_drawing_status(&self) -> crate::taskbar::plugins::TaskbarDrawingStatus {
        let proxy_hwnd = self.tray_proxy.as_ref().map(|p| p.hwnd);
        self.plugins.drawing_status(proxy_hwnd)
    }

    pub fn tray_snapshot(&self) -> Vec<TrayIconEntry> {
        self.tray_proxy
            .as_ref()
            .map(|p| p.snapshot())
            .unwrap_or_default()
    }

    pub fn write_native_tray_promotion_for_id(&self, id: &str, promoted: bool) -> NativeTrayWriteResult {
        let Some(proxy) = &self.tray_proxy else {
            return NativeTrayWriteResult::SkippedUnsupported;
        };
        let all = proxy.snapshot();
        let mut combined = NativeTrayWriteResult::SkippedUnsupported;
        for ic in all {
            if ic.stable_id == id || ic.exe_name == id || ic.guid_str == id || ic.key == id {
                combined = combined.combine(write_native_tray_promotion(&ic, promoted));
            }
        }
        combined
    }

    pub fn write_native_tray_order_for_ids(&self, ordered_ids: &[String]) -> NativeTrayWriteResult {
        if ordered_ids.is_empty() {
            return NativeTrayWriteResult::SkippedUnsupported;
        }
        let Some(proxy) = &self.tray_proxy else {
            return NativeTrayWriteResult::SkippedUnsupported;
        };
        let all = proxy.snapshot();
        let mut ordered_entries = Vec::new();
        let mut used = vec![false; all.len()];
        for k in ordered_ids {
            if let Some((idx, ic)) = all.iter().enumerate().find(|(i, ic)| {
                !used[*i]
                    && (ic.stable_id == *k || ic.exe_name == *k || ic.guid_str == *k || ic.key == *k)
            }) {
                used[idx] = true;
                ordered_entries.push(ic.clone());
            }
        }
        for (i, ic) in all.into_iter().enumerate() {
            if !used[i] {
                ordered_entries.push(ic);
            }
        }
        write_native_tray_order(&ordered_entries)
    }

    pub fn snapshot_native_tray_reg_for_ids(&self, ids: &[String]) -> NativeTrayRegBackup {
        let Some(proxy) = &self.tray_proxy else {
            return NativeTrayRegBackup::empty_complete();
        };
        let all = proxy.snapshot();
        let matched: Vec<TrayIconEntry> = if ids.is_empty() {
            all
        } else {
            all.into_iter()
                .filter(|ic| {
                    ids.iter()
                        .any(|id| ic.stable_id == *id || ic.exe_name == *id || ic.guid_str == *id || ic.key == *id)
                })
                .collect()
        };
        snapshot_native_tray_reg(&matched)
    }

    pub fn restore_native_tray_reg(&self, backup: &NativeTrayRegBackup) -> bool {
        restore_native_tray_reg(backup)
    }

    pub fn resync_native_tray_from_registry(&mut self) {
        if let Some(proxy) = &mut self.tray_proxy {
            proxy.refresh_native_registry();
        }
        self.tray_reg_sync_at = Instant::now();
        self.sync_tray_partition();
        self.sync_host_z_anchor_atomics();
        self.render_all();
    }

    fn overflow_list_for_bar(&self, bar_idx: usize) -> Vec<TrayIconEntry> {
        let vis = self
            .bars
            .get(bar_idx)
            .map(|b| b.visible_promoted_count)
            .unwrap_or(self.tray_promoted.len())
            .min(self.tray_promoted.len());
        let empty_reg = NativeTrayRegistryState::default();
        let native_reg = self
            .tray_proxy
            .as_ref()
            .map(|p| &p.native_registry)
            .unwrap_or(&empty_reg);
        combine_tray_overflow(
            &self.tray_promoted,
            vis,
            &self.tray_overflow_list,
            native_reg,
            &self.cfg.tray_order,
        )
    }

    pub fn sync_dnd_enabled(&mut self, enabled: bool) {
        self.cfg.dnd_enabled = enabled;
        self.render_all();
    }

    pub fn sync_tray_partition(&mut self) {
        if let Some(proxy) = &mut self.tray_proxy {
            if self.tray_reg_sync_at.elapsed() >= Duration::from_secs(2)
                && !self.bars.iter().any(|b| b.tray_drag_active)
                && self.incoming_promote_drag.is_none()
            {
                proxy.refresh_native_registry_if_changed();
                self.tray_reg_sync_at = Instant::now();
            }
            let all = proxy.snapshot();
            let (prom, over) = partition_tray_icons_with_registry(
                &all,
                &proxy.native_registry,
                &self.cfg.pinned_tray_apps,
                &self.cfg.hidden_tray_apps,
                &self.cfg.tray_order,
            );
            let tray_changed = self.tray_promoted != prom || self.tray_overflow_list != over;
            if tray_changed {
                proxy.retain_live_icon_rects(&all);
            }
            self.tray_promoted = prom;
            self.tray_overflow_list = over;
            let n = self.tray_promoted.len();
            let live_keys: HashSet<&str> = self
                .tray_promoted
                .iter()
                .chain(self.tray_overflow_list.iter())
                .map(|ic| ic.key.as_str())
                .collect();
            if let Some(ref inc) = self.incoming_promote_drag {
                if !live_keys.contains(inc.key.as_str()) {
                    self.incoming_promote_drag = None;
                    self.overflow_drag_promote_active = false;
                }
            }
            for bar in &mut self.bars {
                if tray_changed && self.cfg.tray_scope.visible_on(bar.mon.is_primary) {
                    bar.needs_render = true;
                }
                while bar.tray_x_offsets.len() < n {
                    bar.tray_x_offsets.push(Spring::new(0.0, 0.16, 0.10));
                }
                bar.tray_x_offsets.truncate(n);
                bar.tray_bitmaps
                    .retain(|(k, _), _| live_keys.contains(k.as_str()));
            }
            let over_idx = self
                .tray_overflow
                .as_ref()
                .and_then(|p| p.owner_bar_idx)
                .unwrap_or_else(|| self.tray_host_bar_idx().unwrap_or(0));
            let combined_over = self.overflow_list_for_bar(over_idx);
            if let Some(pop) = &mut self.tray_overflow {
                pop.update_icons_if_visible(&combined_over, &live_keys, self.cfg.tray_inner_gap);
            }
            self.validate_active_tray_drags(false);
        } else {
            self.tray_promoted.clear();
            self.tray_overflow_list.clear();
            self.incoming_promote_drag = None;
            self.overflow_drag_promote_active = false;
            if let Some(pop) = &mut self.tray_overflow {
                let empty = HashSet::new();
                pop.update_icons_if_visible(&[], &empty, self.cfg.tray_inner_gap);
            }
            for bar in &mut self.bars {
                bar.tray_x_offsets.clear();
                bar.tray_bitmaps.clear();
            }
            self.validate_active_tray_drags(false);
        }
        self.refresh_active_tray_hover_tooltip();
    }

    fn cancel_bar_tray_drag(&mut self, idx: usize) {
        let ov_hwnd = self.bars[idx].overlay_hwnd;
        let bar = &mut self.bars[idx];
        bar.tray_drag_id = None;
        bar.tray_drag_key = None;
        bar.tray_drag_start = None;
        bar.tray_drag_active = false;
        bar.tray_drag_swapped = false;
        bar.tray_drag_over_overflow = false;
        bar.tray_drag_in_overflow_popup = false;
        bar.tray_drag_lift.snap(0.0);
        bar.tray_drag_lift.set_target(0.0);
        bar.needs_render = true;
        if let Some(pop) = &mut self.tray_overflow {
            pop.finish_incoming_drag(false);
        }
        unsafe {
            if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == ov_hwnd {
                let _ = ReleaseCapture();
            }
        }
    }

    pub fn validate_active_tray_drags(&mut self, check_bar_rects: bool) {
        for idx in 0..self.bars.len() {
            let Some(drag_key) = self.bars[idx].tray_drag_key.clone() else {
                continue;
            };
            let popup_active = self
                .tray_overflow
                .as_ref()
                .is_some_and(|p| p.is_active_incoming_drag_for(&drag_key));
            let in_promoted = self.tray_promoted.iter().any(|ic| ic.key == drag_key);
            let in_rects = !check_bar_rects
                || self.bars[idx]
                    .tray_rects
                    .iter()
                    .any(|(_, ic)| ic.key == drag_key);
            let still_valid = ((self.bars[idx].tray_drag_in_overflow_popup
                || self.bars[idx].tray_drag_over_overflow)
                && popup_active)
                || (in_promoted && in_rects);
            if !still_valid {
                self.cancel_bar_tray_drag(idx);
            }
        }
    }

    pub fn sync_tray_config(&mut self, cfg: &Config) {
        self.cfg.pinned_tray_apps = cfg.pinned_tray_apps.clone();
        self.cfg.hidden_tray_apps = cfg.hidden_tray_apps.clone();
        self.cfg.tray_order = cfg.tray_order.clone();
        if let Some(proxy) = &mut self.tray_proxy {
            proxy.refresh_native_registry();
        }
        self.tray_reg_sync_at = Instant::now();
        self.sync_tray_partition();
        self.sync_host_z_anchor_atomics();
        self.render_all();
    }

    pub fn set_overflow_drag_highlight(&mut self, active: bool) {
        if self.overflow_drag_promote_active != active {
            self.overflow_drag_promote_active = active;
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
        }
    }

    fn clear_thumb_tracking(&mut self) {
        let had_lock = self.thumb_locked_cursor_x.take().is_some();
        let src_bar = self.thumb_source_bar.take();
        self.thumb_source_key = None;
        self.thumb_aim_anchor = None;
        self.thumb_aim_until = None;
        self.thumb_aim_last_dist = None;
        self.thumb_neighbor_dwell = None;
        if had_lock {
            if let Some(b_idx) = src_bar {
                if let Some(bar) = self.bars.get_mut(b_idx) {
                    bar.needs_render = true;
                }
            }
            self.wake_vsync();
        }
    }

    pub fn hide_thumbnails_immediately(&mut self) {
        self.hover_thumb_since = None;
        self.thumb_grace_until = None;
        self.clear_thumb_tracking();
        if let Some(th) = &mut self.thumbnails {
            th.hide();
        }
    }

    fn any_flyout_blocks_thumbnails(&self) -> bool {
        self.open_flyouts != OpenFlyoutFlags::default()
            || self.tray_overflow.as_ref().map(|p| p.visible).unwrap_or(false)
            || self.app_overflow.as_ref().map(|p| p.visible).unwrap_or(false)
    }

    pub fn set_open_flyouts(&mut self, flags: OpenFlyoutFlags) {
        let only_ctx_open = flags.ctx
            && !flags.start
            && !flags.search
            && !flags.task_view
            && !flags.qs
            && !flags.cal
            && !flags.notif
            && !flags.ime_switcher
            && !flags.monitor_panel;
        if !flags.ctx {
            let mut released_lock = false;
            for b in &mut self.bars {
                if b.ctx_locked_cursor_x.take().is_some()
                    || b.ctx_locked_slot_key.take().is_some()
                    || b.ctx_locked_since.take().is_some()
                {
                    b.hovered_slot = None;
                    b.cursor_local = None;
                    b.needs_render = true;
                    released_lock = true;
                }
            }
            if released_lock {
                self.wake_vsync();
            }
        }
        if flags != OpenFlyoutFlags::default() {
            if only_ctx_open {
                self.clear_hover_and_tooltips_preserving_ctx_lock();
            } else {
                self.clear_hover_and_tooltips();
            }
        }
        if self.open_flyouts != flags {
            self.open_flyouts = flags;
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
        }
        self.ensure_host_overlay_below_anchor();
    }

    pub fn clear_hover_and_tooltips(&mut self) {
        for b in &mut self.bars {
            b.hovered_control = None;
            b.hovered_slot = None;
            b.pressed_slot = None;
            b.cursor_local = None;
            b.ctx_locked_cursor_x = None;
            b.ctx_locked_slot_key = None;
            b.ctx_locked_since = None;
            b.needs_render = true;
        }
        self.clear_tray_hover_immediately();
        self.hide_thumbnails_immediately();
        if !self.is_animating {
            self.render_all();
        }
        self.wake_vsync();
    }

    fn clear_hover_and_tooltips_preserving_ctx_lock(&mut self) {
        for b in &mut self.bars {
            b.hovered_control = None;
            b.pressed_slot = None;
            if b.ctx_locked_cursor_x.is_none() {
                b.hovered_slot = None;
                b.cursor_local = None;
            }
            b.needs_render = true;
        }
        self.clear_tray_hover_immediately();
        self.hide_thumbnails_immediately();
        if !self.is_animating {
            self.render_all();
        }
        self.wake_vsync();
    }

    pub fn hide_tray_overflow(&mut self) {
        self.hide_bar_popups();
    }

    pub fn refresh_popups_theme(&mut self) {
        if let Some(ov) = &mut self.app_overflow {
            ov.refresh_theme_if_visible(&self.cfg);
        }
        if let Some(to) = &mut self.tray_overflow {
            to.refresh_theme_if_visible(&self.cfg);
        }
        if let Some(th) = &mut self.thumbnails {
            th.refresh_theme_if_visible(&self.cfg);
        }
        if self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
            if let (Some(tt), Some(sess)) = (&mut self.tray_tooltip, &self.tray_hover) {
                let pal = ThemePalette::from_config(&self.cfg);
                tt.show_or_update(
                    &sess.entry.tooltip,
                    sess.anchor_rc,
                    sess.mon_bounds,
                    sess.scale,
                    sess.prefer_above,
                    &pal,
                    self.cfg.is_dark(),
                );
            }
        }
    }

    fn bar_tray_icon_screen_rect(bar: &BarViewState, r: HitRect) -> RECT {
        let sc = bar.scale.max(1.0);
        RECT {
            left: bar.ov_x + (r.x * sc).round() as i32,
            top: bar.ov_y + (r.y * sc).round() as i32,
            right: bar.ov_x + ((r.x + r.w) * sc).round() as i32,
            bottom: bar.ov_y + ((r.y + r.h) * sc).round() as i32,
        }
    }

    fn send_tray_popup_close(proxy: Option<&TrayProxy>, session: &TrayHoverSession) {
        if session.popup_open_sent && session.entry.version >= 4 {
            if let Some(p) = proxy {
                let pt = POINT {
                    x: (session.anchor_rc.left + session.anchor_rc.right) / 2,
                    y: (session.anchor_rc.top + session.anchor_rc.bottom) / 2,
                };
                p.forward_mouse(&session.entry, NIN_POPUPCLOSE, pt);
            }
        }
    }

    fn clear_tray_hover_immediately(&mut self) {
        self.tray_tooltip_hot_until = None;
        self.tray_neighbor_dwell = None;
        if let Some(tt) = &mut self.tray_tooltip {
            tt.hide();
        }
        if let Some(sess) = self.tray_hover.take() {
            Self::send_tray_popup_close(self.tray_proxy.as_ref(), &sess);
        }
    }

    fn refresh_active_tray_hover_tooltip(&mut self) {
        let Some(key) = self.tray_hover.as_ref().map(|s| s.entry.key.clone()) else {
            return;
        };
        let found = self
            .tray_promoted
            .iter()
            .chain(self.tray_overflow_list.iter())
            .find(|e| e.key == key)
            .cloned();
        let Some(fresh) = found else {
            self.clear_tray_hover_immediately();
            return;
        };
        if let Some(sess) = &mut self.tray_hover {
            let text_changed = sess.entry.tooltip != fresh.tooltip;
            sess.entry = fresh;
            if text_changed && self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
                if let Some(tt) = &mut self.tray_tooltip {
                    let pal = ThemePalette::from_config(&self.cfg);
                    tt.show_or_update(
                        &sess.entry.tooltip,
                        sess.anchor_rc,
                        sess.mon_bounds,
                        sess.scale,
                        sess.prefer_above,
                        &pal,
                        self.cfg.is_dark(),
                    );
                }
            }
        }
    }

    fn update_tray_hover(
        &mut self,
        next: Option<(TrayIconEntry, RECT, RECT, f32, bool, bool)>,
    ) {
        let now = Instant::now();
        match next {
            Some((entry, anchor_rc, mon_bounds, scale, prefer_above, from_overflow)) => {
                let pt = POINT {
                    x: (anchor_rc.left + anchor_rc.right) / 2,
                    y: (anchor_rc.top + anchor_rc.bottom) / 2,
                };
                if let Some(p) = &self.tray_proxy {
                    p.update_icon_rect(&entry, anchor_rc);
                }
                let same_icon = self
                    .tray_hover
                    .as_ref()
                    .is_some_and(|s| s.entry.key == entry.key && s.from_overflow == from_overflow);
                if same_icon {
                    self.tray_neighbor_dwell = None;
                    let tip_changed;
                    let should_forward_move;
                    {
                        let sess = self.tray_hover.as_mut().unwrap();
                        tip_changed = sess.entry.tooltip != entry.tooltip;
                        sess.entry = entry.clone();
                        sess.anchor_rc = anchor_rc;
                        sess.mon_bounds = mon_bounds;
                        sess.scale = scale;
                        sess.prefer_above = prefer_above;
                        sess.left_at = None;
                        if sess.popup_open_sent && sess.popup_rc.is_some() {
                            let mut pt_now = pt;
                            unsafe {
                                let _ = GetCursorPos(&mut pt_now);
                            }
                            sess.aim_anchor = Some(pt_now);
                            sess.aim_until = Some(now + Duration::from_millis(380));
                        }
                        should_forward_move =
                            now.duration_since(sess.last_move_sent_at) >= Duration::from_millis(120);
                        if should_forward_move {
                            sess.last_move_sent_at = now;
                        }
                    }
                    if should_forward_move {
                        if let Some(p) = &self.tray_proxy {
                            p.forward_mouse(&entry, WM_MOUSEMOVE, pt);
                        }
                    }
                    if tip_changed && self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
                        if let Some(tt) = &mut self.tray_tooltip {
                            let pal = ThemePalette::from_config(&self.cfg);
                            tt.show_or_update(
                                &entry.tooltip,
                                anchor_rc,
                                mon_bounds,
                                scale,
                                prefer_above,
                                &pal,
                                self.cfg.is_dark(),
                            );
                        }
                    }
                    return;
                }

                if let Some(sess) = &self.tray_hover {
                    if sess.popup_open_sent {
                        if let (Some(prc), Some(anchor), Some(until)) =
                            (sess.popup_rc, sess.aim_anchor, sess.aim_until)
                        {
                            let mut pt_now = pt;
                            unsafe {
                                let _ = GetCursorPos(&mut pt_now);
                            }
                            if now <= until
                                && point_in_vertical_aim_corridor(
                                    pt_now,
                                    anchor,
                                    prc,
                                    sess.prefer_above,
                                    14,
                                )
                            {
                                let same_pending = self
                                    .tray_neighbor_dwell
                                    .as_ref()
                                    .is_some_and(|(cand, _)| cand.0.key == entry.key && cand.5 == from_overflow);
                                if !same_pending {
                                    self.tray_neighbor_dwell = Some((
                                        (entry, anchor_rc, mon_bounds, scale, prefer_above, from_overflow),
                                        now,
                                    ));
                                }
                                return;
                            }
                        }
                    }
                }
                self.tray_neighbor_dwell = None;

                let was_tip_vis = self.tray_tooltip.as_ref().is_some_and(|t| t.visible);
                let is_warm = was_tip_vis
                    || self.tray_tooltip_hot_until.is_some_and(|u| now < u);
                if let Some(prev_sess) = self.tray_hover.take() {
                    Self::send_tray_popup_close(self.tray_proxy.as_ref(), &prev_sess);
                }
                let pre_existing_popups = snapshot_tray_owner_popups(entry.owner_hwnd);
                if let Some(p) = &self.tray_proxy {
                    p.forward_mouse(&entry, WM_MOUSEMOVE, pt);
                }
                let show_std = should_show_standard_tooltip(&entry);
                self.tray_hover = Some(TrayHoverSession {
                    entry: entry.clone(),
                    anchor_rc,
                    mon_bounds,
                    scale,
                    prefer_above,
                    from_overflow,
                    entered_at: now,
                    last_move_sent_at: now,
                    popup_open_sent: false,
                    popup_open_sent_at: None,
                    pre_existing_popups,
                    left_at: None,
                    popup_rc: None,
                    aim_anchor: None,
                    aim_until: None,
                });
                if is_warm && show_std && !entry.tooltip.trim().is_empty() {
                    if let Some(tt) = &mut self.tray_tooltip {
                        let pal = ThemePalette::from_config(&self.cfg);
                        tt.show_or_update(
                            &entry.tooltip,
                            anchor_rc,
                            mon_bounds,
                            scale,
                            prefer_above,
                            &pal,
                            self.cfg.is_dark(),
                        );
                    }
                } else if let Some(tt) = &mut self.tray_tooltip {
                    tt.hide();
                }
            }
            None => {
                self.tray_neighbor_dwell = None;
                if self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
                    self.tray_tooltip_hot_until = Some(now + Duration::from_millis(500));
                }
                if let Some(tt) = &mut self.tray_tooltip {
                    tt.hide();
                }
                if let Some(sess) = &mut self.tray_hover {
                    if sess.popup_open_sent {
                        if sess.left_at.is_none() {
                            sess.left_at = Some(now);
                        }
                    } else {
                        self.tray_hover = None;
                    }
                }
            }
        }
    }

    pub fn hide_bar_popups(&mut self) {
        self.clear_tray_hover_immediately();
        self.hide_thumbnails_immediately();
        let mut changed = false;
        if let Some(pop) = &mut self.tray_overflow {
            if pop.visible {
                pop.hide();
                changed = true;
            }
        }
        if let Some(apop) = &mut self.app_overflow {
            if apop.visible {
                apop.hide();
                changed = true;
            }
        }
        if changed {
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
        }
    }

    fn close_all_open_flyouts(&mut self) {
        self.hide_bar_popups();
        self.hide_thumbnails_immediately();
        if self.open_flyouts != OpenFlyoutFlags::default() {
            self.pending_cmds.push(BarCommand::CloseAllFlyouts);
        }
    }

    pub fn update_system_state(&mut self, sys: SystemState) {
        let prev = &self.last_sys_state;
        let volume_changed = prev.master_muted != sys.master_muted
            || prev.master_volume != sys.master_volume;
        let quick_settings_changed = volume_changed
            || prev.wifi_enabled != sys.wifi_enabled
            || prev.wifi_ssid != sys.wifi_ssid
            || taskbar_wifi_glyph(prev) != taskbar_wifi_glyph(&sys)
            || prev.bt_enabled != sys.bt_enabled
            || prev.bt_devices.iter().any(|d| d.audio_connected || d.connected)
                != sys.bt_devices.iter().any(|d| d.audio_connected || d.connected)
            || prev.battery.present != sys.battery.present
            || prev.battery.charging != sys.battery.charging
            || prev.battery.percent != sys.battery.percent;
        let notifications_changed = prev.unread_notifications != sys.unread_notifications;
        let telemetry_changed = prev.telemetry.sample_seq != sys.telemetry.sample_seq
            || prev.sys_cpu_pct != sys.sys_cpu_pct
            || prev.sys_gpu_pct != sys.sys_gpu_pct
            || prev.sys_mem_pct != sys.sys_mem_pct
            || prev.sys_net_down_bps != sys.sys_net_down_bps
            || prev.sys_net_up_bps != sys.sys_net_up_bps;
        let volume_osd_changed = volume_changed && self.vol_osd_until.is_some();
        self.last_sys_state = sys;
        for b in &mut self.bars {
            let is_primary = b.mon.is_primary;
            b.needs_render |= (quick_settings_changed && self.cfg.qs_scope.visible_on(is_primary))
                || (notifications_changed && self.cfg.effective_show_notifications(is_primary))
                || (telemetry_changed && b.sys_monitor_rect.w > 0.0)
                || volume_osd_changed;
        }
        if !self.is_animating {
            self.render_dirty_bars();
        }
    }

    pub fn is_animating(&self) -> bool {
        self.is_animating || self.win_anim.as_ref().is_some_and(|a| a.is_animating())
    }

    fn wake_vsync(&mut self) {
        if !self.is_animating {
            self.is_animating = true;
            let now = Instant::now();
            let prep = now.checked_sub(Duration::from_millis(8)).unwrap_or(now);
            for b in &mut self.bars {
                b.last_frame = prep;
            }
        }
    }

    pub fn preview_icon_sources(&self) -> Vec<(String, String, isize)> {
        let mut out = Vec::new();
        if let Some(first) = self.bars.first() {
            for e in first.entries.iter().take(6) {
                out.push((e.key.clone(), e.icon_source.clone(), e.icon_hwnd));
            }
        }
        if out.is_empty() {
            for p in self.pinned.iter().take(6) {
                let src = if !p.lnk_path.as_os_str().is_empty() {
                    p.lnk_path.to_string_lossy().to_string()
                } else {
                    p.target_exe.clone()
                };
                out.push((p.id.clone(), src, 0));
            }
        }
        out
    }

    fn compute_tray_insert_idx_for_screen_point(
        &self,
        owner_bar_idx: Option<usize>,
        screen_x: i32,
        screen_y: i32,
    ) -> (Option<usize>, Option<usize>) {
        let target_i = self
            .bars
            .iter()
            .position(|b| {
                screen_x >= b.mon.bounds.left
                    && screen_x < b.mon.bounds.right
                    && screen_y >= b.mon.bounds.top
                    && screen_y < b.mon.bounds.bottom
            })
            .or(owner_bar_idx)
            .or(if self.bars.is_empty() { None } else { Some(0) });
        let Some(bi) = target_i else {
            return (None, None);
        };
        let Some(bar) = self.bars.get(bi) else {
            return (None, None);
        };
        let lx = (screen_x - bar.ov_x) as f32 / bar.scale;
        let chev = bar.tray_overflow_rect;
        if bar.tray_rects.is_empty() {
            let slot = if lx >= chev.x - 16.0 && lx <= chev.x + 120.0 {
                Some(0)
            } else {
                None
            };
            return (Some(bi), slot);
        }
        let first_x = bar.tray_rects.first().map(|(r, _)| r.x).unwrap_or(chev.x + chev.w);
        let last_r = bar.tray_rects.last().map(|(r, _)| r.x + r.w).unwrap_or(first_x);
        if lx < first_x - 36.0 || lx > last_r + 36.0 {
            return (Some(bi), None);
        }
        let mut idx = 0usize;
        for (i, (r, _)) in bar.tray_rects.iter().enumerate() {
            if lx > r.x + r.w * 0.5 {
                idx = i + 1;
            }
        }
        (Some(bi), Some(idx.min(bar.tray_rects.len())))
    }

    fn process_pending_overflow_actions(&mut self) {
        let Some(pop) = &mut self.tray_overflow else {
            return;
        };
        let fallback_owner = pop.owner_bar_idx;
        let (ov_mon_bounds, ov_scale) = pop.owner_monitor_bounds_and_scale();
        let acts: Vec<OverflowAction> = pop.pending_actions.drain(..).collect();
        if acts.is_empty() {
            return;
        }
        let mut need_render = false;
        for act in acts {
            match act {
                OverflowAction::DragPromoteMove {
                    id,
                    key,
                    hicon,
                    screen_x,
                    screen_y,
                    source_bar_idx,
                } => {
                    self.incoming_promote_drag = Some(IncomingPromoteDrag {
                        id,
                        key,
                        hicon,
                        screen_x,
                        screen_y,
                        source_bar_idx: source_bar_idx.or(fallback_owner),
                    });
                    self.overflow_drag_promote_active = true;
                    need_render = true;
                }
                OverflowAction::DragPromoteCancel => {
                    if self.incoming_promote_drag.take().is_some() || self.overflow_drag_promote_active {
                        self.overflow_drag_promote_active = false;
                        need_render = true;
                    }
                }
                OverflowAction::PromoteAt {
                    id,
                    key,
                    screen_x,
                    screen_y,
                    source_bar_idx,
                } => {
                    self.incoming_promote_drag = None;
                    self.overflow_drag_promote_active = false;
                    let (target_bar_i, slot_opt) = self.compute_tray_insert_idx_for_screen_point(
                        source_bar_idx.or(fallback_owner),
                        screen_x,
                        screen_y,
                    );
                    let mut seen_keys: HashSet<String> = HashSet::new();
                    let mut prom_ids: Vec<String> = Vec::new();
                    for e in &self.tray_promoted {
                        if e.key != key && seen_keys.insert(e.key.clone()) {
                            prom_ids.push(e.stable_id.clone());
                        }
                    }
                    let fallback_vis = target_bar_i
                        .and_then(|bi| self.bars.get(bi))
                        .map(|b| b.visible_promoted_count)
                        .unwrap_or(prom_ids.len());
                    let ins = slot_opt.unwrap_or(fallback_vis);
                    let clamped = ins.min(prom_ids.len());
                    prom_ids.insert(clamped, id.clone());
                    seen_keys.insert(key);
                    for e in &self.tray_overflow_list {
                        if seen_keys.insert(e.key.clone()) {
                            prom_ids.push(e.stable_id.clone());
                        }
                    }
                    self.pending_cmds.push(BarCommand::PromoteTrayIconAt {
                        id,
                        tray_order: prom_ids,
                    });
                    need_render = true;
                }
                OverflowAction::Promote(id) => {
                    self.incoming_promote_drag = None;
                    self.overflow_drag_promote_active = false;
                    self.pending_cmds.push(BarCommand::PromoteTrayIcon(id));
                    need_render = true;
                }
                OverflowAction::RequestPinMenu { id, anchor } => {
                    let s = strings(Lang::resolve(self.cfg.language));
                    let is_top = self.cfg.bar_edge == BarEdge::Top;
                    self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                        anchor,
                        align_bottom: !is_top,
                        items: vec![ContextMenuEntry::Item {
                            label: s.tray_ctx_pin.to_string(),
                            icon: MenuIcon::Glyph("\u{E718}"),
                            danger: false,
                            checked: false,
                            action: ContextMenuAction::PinTrayIcon(id),
                        }],
                    }));
                }
                OverflowAction::ReorderOverflow(over_items) => {
                    let full_order = assemble_deduped_tray_order(&self.tray_promoted, &over_items, None);
                    self.pending_cmds.push(BarCommand::TrayOrderChanged(full_order));
                }
                OverflowAction::DragOutsideState(b) => {
                    let cleared_inc = if !b {
                        self.incoming_promote_drag.take().is_some()
                    } else {
                        false
                    };
                    if cleared_inc || self.overflow_drag_promote_active != b {
                        self.overflow_drag_promote_active = b;
                        need_render = true;
                    }
                }
                OverflowAction::HoverChanged(next_hover) => {
                    if let Some((ic, anchor_rc)) = next_hover {
                        self.update_tray_hover(Some((
                            ic,
                            anchor_rc,
                            ov_mon_bounds,
                            ov_scale,
                            self.cfg.bar_edge != BarEdge::Top,
                            true,
                        )));
                    } else if self.tray_hover.as_ref().is_some_and(|h| h.from_overflow) {
                        self.update_tray_hover(None);
                    }
                }
                OverflowAction::VisibilityChanged => {
                    need_render = true;
                }
            }
        }
        if need_render {
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
        }
    }

    pub fn drain_commands(&mut self) -> Vec<BarCommand> {
        self.process_pending_overflow_actions();
        self.process_pending_app_overflow_actions();
        std::mem::take(&mut self.pending_cmds)
    }

    fn resolve_prev_fg_for_slot_click(&self, entry: &TaskbarEntry) -> (Option<HWND>, isize) {
        let mut prev_fg_opt = self
            .fg_before_bar_click
            .filter(|(_, at)| at.elapsed() <= Duration::from_millis(1500))
            .map(|(h, _)| HWND(h as *mut _));
        if prev_fg_opt.is_none() {
            let cur_fg = unsafe { GetForegroundWindow() };
            let cur_is_chrome = cur_fg.0.is_null() || self.is_bar_chrome_hwnd(cur_fg);
            if cur_is_chrome {
                if let Some((h, at)) = self.app_overflow_prev_fg {
                    if at.elapsed() <= Duration::from_secs(15) {
                        prev_fg_opt = Some(HWND(h as *mut _));
                    }
                }
            }
            if prev_fg_opt.is_none() && cur_is_chrome {
                if let Some((h, at)) = self.last_external_fg {
                    if at.elapsed() <= Duration::from_millis(2500) {
                        prev_fg_opt = Some(HWND(h as *mut _));
                    }
                }
            }
            if prev_fg_opt.is_none() && cur_is_chrome {
                if let Some(active_w) = entry.windows.iter().find(|w| w.is_active) {
                    prev_fg_opt = Some(HWND(active_w.hwnd as *mut _));
                }
            }
        }
        let prev_fg_raw = prev_fg_opt.map(|h| h.0 as isize).unwrap_or(0);
        (prev_fg_opt, prev_fg_raw)
    }

    fn probe_app_slot_click_plan(
        &self,
        entry: &TaskbarEntry,
        prev_fg_opt: Option<HWND>,
    ) -> AppSlotClickPlan {
        let live_hwnds: Vec<HWND> = entry
            .windows
            .iter()
            .map(|w| HWND(w.hwnd as *mut _))
            .filter(|&w| unsafe { IsWindow(w).as_bool() })
            .collect();
        let probes: Vec<AppSlotWindowProbe> = entry
            .windows
            .iter()
            .filter(|w| unsafe { IsWindow(HWND(w.hwnd as *mut _)).as_bool() })
            .map(|w| {
                let h = HWND(w.hwnd as *mut _);
                let is_iconic = unsafe { IsIconic(h).as_bool() };
                let siblings: Vec<HWND> = live_hwnds
                    .iter()
                    .copied()
                    .filter(|&s| s != h)
                    .collect();
                let is_fg = !is_iconic
                    && crate::native::is_window_foreground_or_same_app(
                        h,
                        prev_fg_opt,
                        &siblings,
                    );
                AppSlotWindowProbe {
                    hwnd: w.hwnd,
                    is_iconic,
                    is_fg,
                    is_active: w.is_active,
                }
            })
            .collect();
        decide_app_slot_click_target(&probes)
    }

    fn activate_taskbar_entry(&mut self, entry: &TaskbarEntry, icon_screen_rect: RECT, shift: bool) {
        let (prev_fg_opt, prev_fg_raw) = self.resolve_prev_fg_for_slot_click(entry);
        self.fg_before_bar_click = None;
        self.app_overflow_prev_fg = None;
        if shift {
            if entry.windows.is_empty() {
                launch_pinned_entry(entry);
            } else {
                launch_new_instance(entry);
            }
            return;
        }
        let plan = self.probe_app_slot_click_plan(entry, prev_fg_opt);
        if plan == AppSlotClickPlan::Launch {
            launch_pinned_entry(entry);
            return;
        }
        let style = if self.cfg.animations_enabled {
            self.cfg.window_anim_style
        } else {
            crate::config::WindowAnimStyle::None
        };
        let (target_hwnd, expect_minimize, win32_ok) = match plan {
            AppSlotClickPlan::Minimize(h_raw) => {
                let h = HWND(h_raw as *mut _);
                let ok = if let Some(wa) = &mut self.win_anim {
                    wa.animate_toggle(h, true, style, icon_screen_rect)
                } else {
                    minimize_task_window(h)
                };
                (h, true, ok)
            }
            AppSlotClickPlan::Activate(h_raw) => {
                self.fullscreen_transition_grace_until = None;
                for b in &mut self.bars {
                    b.fullscreen_summoned_for = None;
                }
                let h = HWND(h_raw as *mut _);
                let ok = if let Some(wa) = &mut self.win_anim {
                    wa.animate_toggle(h, false, style, icon_screen_rect)
                } else {
                    force_activate_window(h)
                };
                (h, false, ok)
            }
            AppSlotClickPlan::Launch => unreachable!(),
        };

        // If target app runs elevated (e.g. Windhawk) while FluentBar runs Standard IL, UIPI drops
        // async ShowWindowAsync/SetForegroundWindow; defer checking state before falling back once to tray click.
        let _ = win32_ok;
        if !is_current_process_elevated() && is_window_elevated(target_hwnd) {
            self.pending_elev_fallback = Some(PendingElevFallback {
                hwnd: target_hwnd.0 as isize,
                entry_key: entry.key.clone(),
                entry_label: entry.label.clone(),
                expect_minimize,
                attempts: 0,
                click_pt: POINT {
                    x: (icon_screen_rect.left + icon_screen_rect.right) / 2,
                    y: (icon_screen_rect.top + icon_screen_rect.bottom) / 2,
                },
            });
            unsafe {
                SetTimer(self.main_hwnd, ELEV_FALLBACK_TIMER_ID, 150, None);
            }
        } else {
            self.pending_elev_fallback = None;
            unsafe {
                let _ = KillTimer(self.main_hwnd, ELEV_FALLBACK_TIMER_ID);
            }
        }
        self.pending_toggle_verify = Some(PendingToggleVerify {
            hwnd: target_hwnd.0 as isize,
            expect_minimize,
            prev_fg: prev_fg_raw,
            retry_stage: 0,
        });
        let animating = self.win_anim.as_ref().is_some_and(|a| a.is_animating());
        let verify_delay = if animating {
            380
        } else if expect_minimize {
            90
        } else {
            280
        };
        unsafe {
            SetTimer(self.main_hwnd, FOLLOWUP_REFRESH_TIMER_ID, verify_delay, None);
        }
        if animating {
            self.wake_vsync();
        }
    }

    fn process_pending_app_overflow_actions(&mut self) {
        let Some(pop) = &mut self.app_overflow else {
            return;
        };
        let acts: Vec<AppOverflowAction> = pop.pending_actions.drain(..).collect();
        if acts.is_empty() {
            return;
        }
        let mut need_render = false;
        for act in acts {
            match act {
                AppOverflowAction::ActivateApp {
                    entry,
                    icon_screen_rect,
                    shift,
                } => {
                    self.activate_taskbar_entry(&entry, icon_screen_rect, shift);
                    self.refresh_entries();
                    need_render = true;
                }
                AppOverflowAction::LaunchNewInstance(entry) => {
                    self.handle_entry_middle_click(&entry);
                }
                AppOverflowAction::RequestContextMenu { entry, anchor } => {
                    let is_top = self.cfg.bar_edge == BarEdge::Top;
                    let req = self.build_app_context_menu(&entry, anchor, is_top);
                    self.pending_cmds.push(BarCommand::ShowContextMenu(req));
                }
                AppOverflowAction::VisibilityChanged => {
                    need_render = true;
                }
            }
        }
        if need_render {
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
        }
    }

    pub fn refresh_entries(&mut self) {
        self.live_windows = enumerate_live_windows(&self.flashing);
        sync_running_order(&self.pinned, &self.live_windows, &mut self.running_order);
        let scope = self.cfg.window_scope;
        let preset = self.cfg.dock_anim_preset;
        let resp = self.cfg.spring_response;
        let bounce = self.cfg.spring_bounce;
        let mut overflow_sync: Option<(usize, Vec<TaskbarEntry>)> = None;
        let apop_owner = self
            .app_overflow
            .as_ref()
            .filter(|p| p.visible)
            .and_then(|p| p.owner_bar_idx);

        for (bi, bar) in self.bars.iter_mut().enumerate() {
            if bar.drag_from.is_some() {
                continue;
            }
            let mut entries = build_taskbar_entries(
                &self.pinned,
                &self.live_windows,
                bar.mon.handle,
                bar.mon.is_primary,
                scope,
                &self.running_order,
                &self.taskbar_order,
            );
            self.native_app_order.apply_with_moves(&mut entries, &self.cfg.app_order_moves);
            if bar.entries != entries {
                bar.entries = entries;
                bar.anim.sync_len_params(bar.entries.len(), preset, resp, bounce);
                bar.needs_render = true;
            }
            if apop_owner == Some(bi) {
                let vc = bar.visible_app_count.min(bar.entries.len());
                overflow_sync = Some((bi, bar.entries[vc..].to_vec()));
            }
        }
        if let (Some((bi, rem)), Some(apop)) = (overflow_sync, &mut self.app_overflow) {
            apop.update_entries_if_visible(bi, &rem);
        }
    }

    pub fn render_all(&mut self) {
        for idx in 0..self.bars.len() {
            self.render_bar(idx);
        }
        self.validate_active_tray_drags(true);
    }

    pub fn render_dirty_bars(&mut self) {
        let mut rendered = false;
        for idx in 0..self.bars.len() {
            let bar = &self.bars[idx];
            if !bar.hidden_for_fullscreen
                && !bar.auto_hidden
                && (bar.needs_render
                    || !bar.first_frame_presented
                    || bar.surface.needs_recover_redraw
                    || bar.present_gen != bar.surface.device_generation)
            {
                self.render_bar(idx);
                rendered = true;
            }
        }
        if rendered {
            self.validate_active_tray_drags(true);
        }
    }

    fn tray_host_bar_idx(&self) -> Option<usize> {
        self.bars
            .iter()
            .position(|b| self.cfg.tray_scope.visible_on(b.mon.is_primary))
    }

    fn compute_bar_layout(&self, bar: &BarViewState, right_reserve_x: f32) -> BarAppsLayout {
        let cap_x = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
        let bar_h = bar.bar_h as f32 / bar.scale;
        let min_left = if self.cfg.bar_style == BarStyle::FloatingDock {
            cap_x + compute_dock_side_padding(self.cfg.dock_padding, self.cfg.dock_corner_radius, bar_h)
        } else {
            10.0
        };
        compute_bar_apps_layout_in(
            bar.entries.len(),
            bar.ov_w as f32 / bar.scale,
            min_left,
            right_reserve_x,
            self.cfg.effective_show_search(bar.mon.is_primary),
            bar.mon.is_primary && native_task_view_visible(),
            self.cfg.icon_align,
            self.cfg.icon_size,
            self.cfg.icon_gap,
            self.cfg.overflow_mode,
        )
    }

    fn is_entry_pinned_to_start(&self, entry: &TaskbarEntry) -> bool {
        let exe_path = Self::best_entry_file_path(entry).unwrap_or_default().replace('/', "\\");
        self.cfg.start_pinned_items.iter().any(|item| {
            let p = item.path.replace('/', "\\");
            (!exe_path.is_empty() && p.eq_ignore_ascii_case(&exe_path))
                || (!entry.icon_source.is_empty() && p.eq_ignore_ascii_case(&entry.icon_source))
                || item.name.eq_ignore_ascii_case(&entry.label)
        })
    }

    fn best_entry_file_path(entry: &TaskbarEntry) -> Option<String> {
        if let Some(p) = entry.pinned.as_ref().filter(|p| !p.target_exe.is_empty()) {
            return Some(p.target_exe.clone());
        }
        if let Some(w) = entry.windows.iter().find(|w| !w.exe_path.is_empty()) {
            return Some(w.exe_path.clone());
        }
        if !entry.icon_source.is_empty() && !entry.icon_source.starts_with("appsfolder:") {
            return Some(entry.icon_source.clone());
        }
        entry
            .pinned
            .as_ref()
            .filter(|p| p.lnk_path.exists())
            .map(|p| p.lnk_path.to_string_lossy().to_string())
    }

    fn build_app_context_menu(
        &self,
        entry: &TaskbarEntry,
        anchor: POINT,
        is_top: bool,
    ) -> ContextMenuRequest {
        let lang = Lang::resolve(self.cfg.language);
        let jump_sections = crate::taskbar::jumplist::load_jumplist_sections(entry, lang);
        let is_pinned_to_start = self.is_entry_pinned_to_start(entry);
        Self::build_app_context_menu_from_sections(
            entry,
            jump_sections,
            anchor,
            is_top,
            lang,
            is_pinned_to_start,
        )
    }

    fn build_app_context_menu_from_sections(
        entry: &TaskbarEntry,
        jump_sections: Vec<crate::taskbar::jumplist::JumpListSection>,
        anchor: POINT,
        is_top: bool,
        lang: Lang,
        is_pinned_to_start: bool,
    ) -> ContextMenuRequest {
        let s = strings(lang);
        let mut items = Vec::new();
        for section in jump_sections {
            if section.items.is_empty() {
                continue;
            }
            if !section.title.is_empty() {
                items.push(ContextMenuEntry::Header(section.title));
            }
            for ji in section.items {
                let fallback_path = if !ji.fallback_icon_path.is_empty() {
                    ji.fallback_icon_path
                } else if !ji.launch.is_folder {
                    entry.icon_source.clone()
                } else {
                    String::new()
                };
                let is_folder = ji.launch.is_folder;
                let fallback_hwnd = if is_folder { 0 } else { entry.icon_hwnd };
                items.push(ContextMenuEntry::Item {
                    label: ji.title,
                    icon: MenuIcon::ResourceIcon {
                        key: format!("jl|{}|{}|{}", entry.key, ji.icon_path, ji.icon_index),
                        icon_path: ji.icon_path,
                        icon_index: ji.icon_index,
                        fallback_path,
                        fallback_hwnd,
                        is_folder,
                        fallback_glyph: if is_folder { "\u{E8B7}" } else { "\u{E8A5}" },
                    },
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::LaunchJumpListItem(ji.launch),
                });
            }
            items.push(ContextMenuEntry::Separator);
        }
        items.push(ContextMenuEntry::Item {
            label: entry.label.clone(),
            icon: MenuIcon::AppIcon {
                key: entry.key.clone(),
                source_path: entry.icon_source.clone(),
                hwnd: entry.icon_hwnd,
            },
            danger: false,
            checked: false,
            action: ContextMenuAction::LaunchApp(entry.clone()),
        });
        let real_file_path = Self::best_entry_file_path(entry);
        if let Some(ref admin_target) = real_file_path {
            if !admin_target.starts_with("appsfolder:") {
                items.push(ContextMenuEntry::Item {
                    label: s.ctx_run_as_admin.to_string(),
                    icon: MenuIcon::Glyph("\u{E7EF}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::RunAsAdmin(admin_target.clone()),
                });
            }
        }
        if let Some(pin) = &entry.pinned {
            items.push(ContextMenuEntry::Item {
                label: s.ctx_unpin_taskbar.to_string(),
                icon: MenuIcon::Glyph("\u{E77A}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::UnpinTaskbarApp(pin.lnk_path.clone()),
            });
        } else {
            items.push(ContextMenuEntry::Item {
                label: s.ctx_pin_taskbar.to_string(),
                icon: MenuIcon::Glyph("\u{E718}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::PinTaskbarApp(entry.clone()),
            });
        }

        let mut more_items = vec![
            ContextMenuEntry::Item {
                label: s.start_back_to_pinned.to_string(),
                icon: MenuIcon::Glyph("\u{E72B}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::SubmenuBack,
            },
            ContextMenuEntry::Separator,
            if is_pinned_to_start {
                ContextMenuEntry::Item {
                    label: s.ctx_unpin_start.to_string(),
                    icon: MenuIcon::Glyph("\u{E77A}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::TaskbarUnpinFromStart(entry.clone()),
                }
            } else {
                ContextMenuEntry::Item {
                    label: s.ctx_pin_start.to_string(),
                    icon: MenuIcon::Glyph("\u{E718}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::TaskbarPinToStart(entry.clone()),
                }
            },
        ];
        if let Some(ref p) = real_file_path {
            more_items.push(ContextMenuEntry::Item {
                label: s.ctx_open_folder.to_string(),
                icon: MenuIcon::Glyph("\u{E8DA}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::StartRevealFolder(std::path::PathBuf::from(p)),
            });
            more_items.push(ContextMenuEntry::Item {
                label: s.ctx_properties.to_string(),
                icon: MenuIcon::Glyph("\u{E946}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::ShowProperties(std::path::PathBuf::from(p)),
            });
        }
        if !entry.windows.is_empty() {
            let primary_hwnd = entry
                .windows
                .iter()
                .find(|w| w.is_active)
                .map(|w| w.hwnd)
                .unwrap_or(entry.windows[0].hwnd);
            more_items.push(ContextMenuEntry::Separator);
            if !crate::taskbar::is_hwnd_minimized(primary_hwnd) {
                more_items.push(ContextMenuEntry::Item {
                    label: s.ctx_minimize_window.to_string(),
                    icon: MenuIcon::Glyph("\u{E921}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::WindowMinimize(primary_hwnd),
                });
            }
            let can_restore = crate::taskbar::is_hwnd_maximized(primary_hwnd)
                || crate::taskbar::is_hwnd_minimized(primary_hwnd);
            more_items.push(ContextMenuEntry::Item {
                label: if can_restore {
                    s.ctx_restore_window.to_string()
                } else {
                    s.ctx_maximize_window.to_string()
                },
                icon: MenuIcon::Glyph(if can_restore { "\u{E923}" } else { "\u{E922}" }),
                danger: false,
                checked: false,
                action: ContextMenuAction::WindowMaximizeOrRestore(primary_hwnd),
            });
        }
        more_items.push(ContextMenuEntry::Separator);
        let uninstall_aumid = entry
            .icon_source
            .strip_prefix("appsfolder:")
            .map(ToString::to_string);
        more_items.push(ContextMenuEntry::Item {
            label: s.ctx_app_uninstall.to_string(),
            icon: MenuIcon::Glyph("\u{E74D}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenAppUninstall(uninstall_aumid),
        });
        items.push(ContextMenuEntry::Item {
            label: s.ctx_more.to_string(),
            icon: MenuIcon::Glyph("\u{E712}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenSubmenu(more_items),
        });

        if !entry.windows.is_empty() {
            items.push(ContextMenuEntry::Separator);
            items.push(ContextMenuEntry::Item {
                label: s.ctx_end_task.to_string(),
                icon: MenuIcon::Glyph("\u{E25B}"),
                danger: true,
                checked: false,
                action: ContextMenuAction::EndAppTask(crate::taskbar::capture_end_task_target(entry)),
            });
            let close_lbl = if entry.windows.len() > 1 {
                s.ctx_close_all
            } else {
                s.ctx_close_window
            };
            items.push(ContextMenuEntry::Item {
                label: close_lbl.to_string(),
                icon: MenuIcon::Glyph("\u{F78A}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::CloseAppWindows(entry.windows.iter().map(|w| w.hwnd).collect()),
            });
        }
        ContextMenuRequest {
            anchor,
            align_bottom: !is_top,
            items,
        }
    }

    fn build_taskbar_blank_menu_items(s: &crate::i18n::Strings) -> Vec<ContextMenuEntry> {
        vec![
            ContextMenuEntry::Item {
                label: s.ctx_task_manager.to_string(),
                icon: MenuIcon::Glyph("\u{E9D9}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenCmd("taskmgr.exe"),
            },
            ContextMenuEntry::Separator,
            ContextMenuEntry::Item {
                label: s.ctx_settings.to_string(),
                icon: MenuIcon::Glyph("\u{E713}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenFluentSettings(SettingsTab::Material),
            },
            ContextMenuEntry::Item {
                label: s.ctx_restart_fluentbar.to_string(),
                icon: MenuIcon::Glyph("\u{E777}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::RestartApp,
            },
            ContextMenuEntry::Item {
                label: s.ctx_restore_native.to_string(),
                icon: MenuIcon::Glyph("\u{E7E8}"),
                danger: true,
                checked: false,
                action: ContextMenuAction::RestoreNativeAndExit,
            },
        ]
    }

    fn render_bar(&mut self, idx: usize) {
        self.bars[idx].needs_render = false;
        self.render_bar_inner(idx, false);
        if self.bars[idx].needs_render {
            self.bars[idx].needs_render = false;
            self.render_bar_inner(idx, false);
        }
    }

    fn render_bar_for_takeover(&mut self, idx: usize) {
        self.bars[idx].needs_render = false;
        self.render_bar_inner(idx, true);
        if self.bars[idx].needs_render {
            self.bars[idx].needs_render = false;
            self.render_bar_inner(idx, true);
        }
    }

    fn render_bar_inner(&mut self, idx: usize, allow_hidden: bool) {
        let cfg = &self.cfg;
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        let pal = ThemePalette::from_config(cfg);
        let engine = &self.engine;
        let sys = &self.last_sys_state;
        let ime = &self.ime_status;
        let expand_downward = cfg.bar_edge == BarEdge::Top;
        let clock_second_only_or_custom = true;
        let _ = clock_second_only_or_custom;

        let mut proxy_geom: Option<(i32, i32, i32, i32, i32, i32)> = None;
        let mut proxy_apps_px: Option<(i32, i32)> = None;
        let mut proxy_chevron_rc = RECT::default();
        let mut proxy_bar_rc = RECT::default();
        let mut proxy_icon_rects: Vec<(TrayIconEntry, RECT)> = Vec::new();
        let mut plugin_layout_changed = false;
        let right_reserve_for_apps: f32;
        let open_flags = self.open_flyouts;
        let overflow_open = self.tray_overflow.as_ref().map(|p| p.visible).unwrap_or(false);
        let app_overflow_open_here = self
            .app_overflow
            .as_ref()
            .map(|p| p.visible && p.owner_bar_idx == Some(idx))
            .unwrap_or(false);
        let dark_mode = cfg.is_dark();
        let tray_host_idx = self.tray_host_bar_idx();
        let proxy_host_idx = tray_host_idx.unwrap_or(0);
        let is_proxy_host = idx == proxy_host_idx;

        let (
            is_primary,
            show_show_desktop,
            show_notif,
            show_clock,
            show_qs,
            show_ime,
            show_tray,
            show_search,
            show_sys_mon,
        ) = {
            let p = self.bars[idx].mon.is_primary;
            (
                p,
                cfg.show_desktop_scope.visible_on(p),
                cfg.effective_show_notifications(p),
                cfg.clock_scope.visible_on(p),
                cfg.qs_scope.visible_on(p),
                cfg.effective_show_ime(p),
                cfg.tray_scope.visible_on(p),
                cfg.effective_show_search(p),
                cfg.show_sys_monitor && cfg.sys_monitor_scope.visible_on(p),
            )
        };
        let show_task_view = cfg.effective_show_task_view(is_primary);
        let lead_w = leading_buttons_width(show_search, show_task_view);
        let is_dock = cfg.bar_style == BarStyle::FloatingDock;
        let incoming_target_idx = self.incoming_promote_drag.as_ref().and_then(|inc| {
            self.bars
                .iter()
                .position(|b| {
                    inc.screen_x >= b.mon.bounds.left
                        && inc.screen_x < b.mon.bounds.right
                        && inc.screen_y >= b.mon.bounds.top
                        && inc.screen_y < b.mon.bounds.bottom
                })
                .or(inc.source_bar_idx)
                .or(tray_host_idx)
        });

        let (
            luma_grid,
            live_strip,
            seg_dark,
            bar_x_px,
            bar_w_px,
            mon_w_px,
            bar_v0,
            bar_v1,
            mon_left,
            ov_x_px,
            tint_luma,
            tint_a,
            plate_sc,
            eff_mat_for_plate,
            ctrl_y,
            ctrl_h,
            ctrl_r,
        ) = {
            let bar = &mut self.bars[idx];
            if (bar.hidden_for_fullscreen || bar.auto_hidden) && !allow_hidden {
                return;
            }
            if bar.surface.device_generation != bar.surface_gen {
                bar.surface_gen = bar.surface.device_generation;
                bar.first_frame_presented = false;
                bar.present_gen = 0;
                bar.icons.clear();
                bar.tray_bitmaps.clear();
                bar.ime_icons.clear();
                bar.mica_wallpaper = None;
            }
            let sc = bar.scale;
            let bar_h = bar.bar_h as f32 / sc;
            let bar_top = (bar.bar_y - bar.ov_y) as f32 / sc;
            let blur_missing = bar_needs_backdrop_host(cfg) && bar.rounded_backdrop.is_none();
            let eff_tint = if blur_missing {
                pal.bar_tint.with_alpha(0.94)
            } else {
                pal.bar_tint
            };
            let eff_mat = if blur_missing {
                BackdropMaterial::Solid
            } else {
                cfg.material
            };
            if eff_mat != BackdropMaterial::Solid && bar.wallpaper_luma.is_none() {
                bar.wallpaper_luma =
                    Some(crate::render::sample_monitor_wallpaper_luma_grid(&bar.mon));
            }
            let luma_grid = if eff_mat != BackdropMaterial::Solid {
                bar.wallpaper_luma.as_ref().and_then(|opt| opt.clone())
            } else {
                None
            };
            let mon_w_px = (bar.mon.bounds.right - bar.mon.bounds.left).max(1) as f32;
            let mon_h_px = (bar.mon.bounds.bottom - bar.mon.bounds.top).max(1) as f32;
            let bar_v0 = ((bar.bar_y - bar.mon.bounds.top) as f32 / mon_h_px).clamp(0.0, 1.0);
            let bar_v1 =
                (((bar.bar_y + bar.bar_h) - bar.mon.bounds.top) as f32 / mon_h_px).clamp(0.0, 1.0);
            let tint_luma =
                (0.2126 * eff_tint.r + 0.7152 * eff_tint.g + 0.0722 * eff_tint.b).clamp(0.0, 1.0);
            let tint_a = eff_tint.a.clamp(0.0, 1.0);
            bar.last_drawn_tint = (tint_luma, tint_a);
            let live_strip = if matches!(eff_mat, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                bar.live_backdrop_luma.clone()
            } else {
                None
            };
            let seg_dark = bar.segment_dark_backdrop;
            let bar_x_px = bar.bar_x;
            let bar_w_px = bar.bar_w.max(1) as f32;
            const CTRL_INSET_V: f32 = 5.0;
            let ctrl_h = (bar_h - CTRL_INSET_V * 2.0).max(20.0);
            let ctrl_y = bar_top + CTRL_INSET_V;
            let ctrl_r = compute_dock_plate_radius(
                cfg.bar_style,
                cfg.dock_corner_radius,
                bar_h,
                CTRL_INSET_V,
                ctrl_h,
                6.0,
            );
            (
                luma_grid,
                live_strip,
                seg_dark,
                bar_x_px,
                bar_w_px,
                mon_w_px,
                bar_v0,
                bar_v1,
                bar.mon.bounds.left,
                bar.ov_x,
                tint_luma,
                tint_a,
                sc,
                eff_mat,
                ctrl_y,
                ctrl_h,
                ctrl_r,
            )
        };
        let bar_style_now = cfg.bar_style;
        let seg_dark_cell = std::cell::RefCell::new(seg_dark);
        let surface_luma_for = |rect_x: f32, rect_w: f32| -> Option<f32> {
            if eff_mat_for_plate == BackdropMaterial::Solid {
                return None;
            }
            if let Some(strip) = live_strip.as_ref() {
                let sx0 = ov_x_px as f32 + rect_x * plate_sc;
                let sx1 = sx0 + rect_w.max(1.0) * plate_sc;
                let u0 = ((sx0 - bar_x_px as f32) / bar_w_px).clamp(0.0, 1.0);
                let u1 = ((sx1 - bar_x_px as f32) / bar_w_px).clamp(0.0, 1.0);
                let bg_luma = crate::render::sample_luma_strip_range(strip, u0, u1);
                return Some((bg_luma * (1.0 - tint_a) + tint_luma * tint_a).clamp(0.0, 1.0));
            }
            luma_grid.as_ref().map(|grid| {
                let sx0 = ov_x_px as f32 + rect_x * plate_sc;
                let sx1 = sx0 + rect_w.max(1.0) * plate_sc;
                let u0 = ((sx0 - mon_left as f32) / mon_w_px).clamp(0.0, 1.0);
                let u1 = ((sx1 - mon_left as f32) / mon_w_px).clamp(0.0, 1.0);
                let wall_luma = grid.sample_norm_rect(u0, u1, bar_v0, bar_v1);
                (wall_luma * (1.0 - tint_a) + tint_luma * tint_a).clamp(0.0, 1.0)
            })
        };
        let plate_style_for = |rect_x: f32, rect_w: f32| -> BarControlPlateStyle {
            compute_control_plate_style(
                bar_style_now,
                eff_mat_for_plate,
                dark_mode,
                surface_luma_for(rect_x, rect_w),
            )
        };
        let ink_for = |rect_x: f32, rect_w: f32| -> BarInkPalette {
            let surf = surface_luma_for(rect_x, rect_w);
            let sx_mid = ov_x_px as f32 + (rect_x + rect_w * 0.5) * plate_sc;
            let u_mid = ((sx_mid - bar_x_px as f32) / bar_w_px).clamp(0.0, 1.0);
            let bucket = ((u_mid * crate::render::LIVE_BAR_LUMA_COLS as f32).floor() as usize)
                .min(crate::render::LIVE_BAR_LUMA_COLS - 1);
            let mut arr = seg_dark_cell.borrow_mut();
            let prev = arr[bucket];
            let ink = compute_bar_ink_palette(eff_mat_for_plate, dark_mode, surf, prev);
            arr[bucket] = ink.dark_backdrop;
            ink
        };
        let pal_with_ink = |ink: BarInkPalette| -> ThemePalette {
            let mut p = pal.clone();
            p.text_primary = ink.text_primary;
            p.text_secondary = ink.text_secondary;
            p.accent = ink.accent;
            p.accent_text = ink.accent_text;
            p.border = ink.border;
            p
        };

        {
            let bar = &mut self.bars[idx];
            let sc = bar.scale;
            let _log_w = bar.ov_w as f32 / sc;
            let _log_h = bar.ov_h as f32 / sc;
            let bar_h = bar.bar_h as f32 / sc;
            let cap_x = (bar.bar_x - bar.ov_x) as f32 / sc;
            let cap_w = bar.bar_w as f32 / sc;
            let bar_top = (bar.bar_y - bar.ov_y) as f32 / sc;

            if matches!(cfg.material, BackdropMaterial::Mica | BackdropMaterial::MicaAlt) && bar.mica_wallpaper.is_none() {
                bar.mica_wallpaper = Some(crate::render::build_mica_wallpaper_cache(
                    &bar.surface.dc,
                    &bar.mon,
                    bar.surface.device_generation,
                ));
            }
            let mica_crop = matches!(cfg.material, BackdropMaterial::Mica | BackdropMaterial::MicaAlt).then(|| (
                D2D_RECT_F {
                    left: (bar.bar_x - bar.mon.bounds.left) as f32,
                    top: (bar.bar_y - bar.mon.bounds.top) as f32,
                    right: (bar.bar_x + bar.bar_w - bar.mon.bounds.left) as f32,
                    bottom: (bar.bar_y + bar.bar_h - bar.mon.bounds.top) as f32,
                },
                bar.mon.width_px() as f32,
                bar.mon.height_px() as f32,
            ));

            bar.surface.begin_draw(sc);
            let dc = &bar.surface.dc;

            let blur_missing = bar_needs_backdrop_host(cfg) && bar.rounded_backdrop.is_none();
            let (eff_tint, eff_material) = if blur_missing {
                (pal.bar_tint.with_alpha(0.94), BackdropMaterial::Solid)
            } else {
                (pal.bar_tint, cfg.material)
            };

            if is_dock {
                let radius = cfg.dock_corner_radius.min(bar_h * 0.5);
                crate::render::draw_atrium_dock_glass_ex(
                    dc,
                    cap_x,
                    bar_top,
                    cap_w,
                    bar_h,
                    radius,
                    eff_tint,
                    &pal,
                    eff_material,
                    cfg.dock_shadow_strength,
                    cfg.dock_highlight_strength,
                    bar.mica_wallpaper.as_ref(),
                    mica_crop,
                    bar.surface.acrylic_noise_brush.as_ref(),
                );
            } else {
                bar.surface.draw_bar_material(
                    cap_x,
                    bar_top,
                    cap_w,
                    bar_h,
                    0.0,
                    eff_tint,
                    &pal,
                    eff_material,
                    bar.mica_wallpaper.as_ref(),
                    mica_crop,
                );
            }

            // Right-side layout (each component independently controlled by per-monitor scope)
            let right_pad = if is_dock {
                compute_dock_side_padding(cfg.dock_padding, cfg.dock_corner_radius, bar_h)
            } else {
                6.0
            };
            let mut rx = cap_x + cap_w - right_pad;
            if show_show_desktop {
                let (line_x, hit) = compute_show_desktop_rect(cap_x, cap_w, bar_top, bar_h, is_dock, right_pad);
                bar.show_desktop_rect = hit;
                let sd_ink = ink_for(hit.x, hit.w);
                if bar.hovered_control == Some(BarControlKind::ShowDesktop) {
                    let sd_x = line_x + 2.0;
                    let sd_w = (hit.w - 4.0).max(6.0);
                    draw_control_plate(&bar.surface, sd_x, ctrl_y, sd_w, ctrl_h, ctrl_r, plate_style_for(sd_x, sd_w), false);
                    bar.surface.fast_fill_round_rect(line_x, bar_top + 10.0, 2.0, bar_h - 20.0, 1.0, sd_ink.text_secondary);
                } else {
                    bar.surface.fast_fill_rect(line_x, bar_top + 14.0, 1.0, bar_h - 28.0, sd_ink.border);
                }
                rx = line_x - 4.0;
            } else {
                bar.show_desktop_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // Independent Notification Bell (customizable)
            if show_notif {
                let notif_w = 34.0;
                rx -= notif_w;
                bar.notif_rect = HitRect::new(rx, ctrl_y, notif_w, ctrl_h);
                let notif_ink = ink_for(rx, notif_w);
                if open_flags.notif {
                    draw_control_plate(&bar.surface, rx, ctrl_y, notif_w, ctrl_h, ctrl_r, plate_style_for(rx, notif_w), true);
                } else if bar.hovered_control == Some(BarControlKind::Notifications) {
                    draw_control_plate(&bar.surface, rx, ctrl_y, notif_w, ctrl_h, ctrl_r, plate_style_for(rx, notif_w), false);
                }
                let bell_col = if open_flags.notif { notif_ink.accent } else { notif_ink.text_primary };
                if cfg.dnd_enabled {
                    crate::render::draw_dnd_bell_zz(
                        engine,
                        &bar.surface.dc,
                        rx + 2.0,
                        bar_top + 6.0,
                        notif_w - 4.0,
                        bar_h - 12.0,
                        bell_col,
                        true,
                    );
                } else {
                    bar.surface.fast_draw_text(
                        "\u{EA8F}",
                        &engine.fonts.icon_md,
                        rx,
                        ctrl_y,
                        notif_w,
                        ctrl_h,
                        bell_col,
                    );
                    if sys.unread_notifications > 0 {
                        match cfg.notif_badge_style {
                            NotifBadgeStyle::Count => {
                                let badge_txt = if sys.unread_notifications > 99 {
                                    "99+".to_string()
                                } else {
                                    sys.unread_notifications.to_string()
                                };
                                let bw = if badge_txt.len() >= 3 { 20.0 } else if badge_txt.len() == 2 { 16.0 } else { 13.0 };
                                let bx = rx + notif_w - bw - 1.5;
                                let by = bar_top + 7.5;
                                bar.surface.fast_fill_round_rect(bx, by, bw, 13.0, 6.5, notif_ink.accent);
                                bar.surface.fast_draw_text(&badge_txt, &engine.fonts.clock_date, bx, by - 1.0, bw, 14.0, notif_ink.accent_text);
                            }
                            NotifBadgeStyle::Dot => {
                                let bx = rx + notif_w - 11.0;
                                let by = bar_top + 9.0;
                                bar.surface.fast_fill_round_rect(bx, by, 7.0, 7.0, 3.5, notif_ink.accent);
                            }
                            NotifBadgeStyle::Hidden => {}
                        }
                    }
                }
                rx -= 4.0;
            } else {
                bar.notif_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // Customizable Clock (cached per displayed second/minute & format signature)
            if show_clock {
                let st = unsafe { GetLocalTime() };
                let time_fmt = taskbar_time_format(cfg);
                let clock_key = taskbar_clock_key(cfg, &st);
                let clock_sig = format!(
                    "{lang:?}|{}|{}|{}|{}|{}",
                    cfg.show_clock_seconds,
                    cfg.clock_time_format,
                    cfg.clock_date_format,
                    cfg.clock_show_date,
                    cfg.clock_single_line,
                );
                if clock_key != bar.cached_clock_key || clock_sig != bar.cached_clock_sig {
                    bar.cached_clock_key = clock_key;
                    bar.cached_clock_sig = clock_sig;
                    bar.cached_time_str = format_clock_string(time_fmt, &st, lang);
                    bar.cached_date_str = if !cfg.clock_show_date || cfg.clock_date_format.trim().is_empty() {
                        String::new()
                    } else {
                        format_clock_string(&cfg.clock_date_format, &st, lang)
                    };
                    let time_meas = normalize_clock_measure_template(&bar.cached_time_str);
                    let tw = if bar.cached_clock_time_meas.0 == time_meas {
                        bar.cached_clock_time_meas.1
                    } else {
                        let w = engine.measure_text_width(&time_meas, &engine.fonts.clock_bar, 200.0, 20.0);
                        bar.cached_clock_time_meas = (time_meas, w);
                        w
                    };
                    let dw = if bar.cached_date_str.is_empty() {
                        0.0
                    } else {
                        let date_meas = normalize_clock_measure_template(&bar.cached_date_str);
                        if bar.cached_clock_date_meas.0 == date_meas {
                            bar.cached_clock_date_meas.1
                        } else {
                            let w = engine.measure_text_width(&date_meas, &engine.fonts.clock_date, 220.0, 18.0);
                            bar.cached_clock_date_meas = (date_meas, w);
                            w
                        }
                    };
                    if !bar.cached_date_str.is_empty() && cfg.clock_single_line {
                        let combo = format!("{}  {}", bar.cached_time_str, bar.cached_date_str);
                        let combo_meas = normalize_clock_measure_template(&combo);
                        let cw = engine.measure_text_width(&combo_meas, &engine.fonts.clock_bar, 320.0, 20.0);
                        bar.cached_clock_w = cw.max(64.0).ceil() + 18.0;
                    } else {
                        bar.cached_clock_w = tw.max(dw).max(52.0).ceil() + 16.0;
                    }
                }
                let clock_w = bar.cached_clock_w;
                rx -= clock_w;
                bar.clock_rect = HitRect::new(rx, ctrl_y, clock_w, ctrl_h);
                let clock_ink = ink_for(rx, clock_w);
                if open_flags.cal {
                    draw_control_plate(&bar.surface, rx, ctrl_y, clock_w, ctrl_h, ctrl_r, plate_style_for(rx, clock_w), true);
                } else if bar.hovered_control == Some(BarControlKind::Clock) {
                    draw_control_plate(&bar.surface, rx, ctrl_y, clock_w, ctrl_h, ctrl_r, plate_style_for(rx, clock_w), false);
                }
                if bar.cached_date_str.is_empty() {
                    bar.surface.fast_draw_text(&bar.cached_time_str, &engine.fonts.clock_bar, rx, ctrl_y, clock_w, ctrl_h, clock_ink.text_primary);
                } else if cfg.clock_single_line {
                    let single = format!("{}  {}", bar.cached_time_str, bar.cached_date_str);
                    bar.surface.fast_draw_text(&single, &engine.fonts.clock_bar, rx, ctrl_y, clock_w, ctrl_h, clock_ink.text_primary);
                } else {
                    let top_off = (bar_h - 36.0) * 0.5;
                    bar.surface.fast_draw_text(&bar.cached_time_str, &engine.fonts.clock_bar, rx, bar_top + top_off, clock_w, 18.0, clock_ink.text_primary);
                    bar.surface.fast_draw_text(&bar.cached_date_str, &engine.fonts.clock_date, rx, bar_top + top_off + 17.0, clock_w, 17.0, clock_ink.text_secondary);
                }
                rx -= 4.0;
            } else {
                bar.clock_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // Customizable Quick Settings Capsule
            if show_qs {
                let has_bat = cfg.show_bar_battery && sys.battery.present;
                enum QsCapItem {
                    Wifi { pct: u32, enabled: bool },
                    Glyph(&'static str, Rgba),
                }
                let mut qs_items: Vec<QsCapItem> = Vec::with_capacity(4);
                if cfg.show_bar_wifi {
                    let wifi_en = sys.wifi_available && sys.wifi_enabled && !sys.wifi_ssid.is_empty();
                    qs_items.push(QsCapItem::Wifi {
                        pct: sys.wifi_signal,
                        enabled: wifi_en,
                    });
                }
                if cfg.show_bar_bluetooth {
                    let any_bt_conn = sys.bt_devices.iter().any(|d| d.audio_connected || d.connected);
                    let bt_col = if !sys.bt_enabled {
                        pal.text_secondary
                    } else if any_bt_conn {
                        pal.accent
                    } else {
                        pal.text_primary
                    };
                    qs_items.push(QsCapItem::Glyph("\u{E702}", bt_col));
                }
                if cfg.show_bar_volume {
                    let vol_g = crate::render::volume_level_glyph(sys.master_volume, sys.master_muted);
                    qs_items.push(QsCapItem::Glyph(vol_g, pal.text_primary));
                }
                if has_bat {
                    let bat_g = crate::render::battery_level_glyph(sys.battery.percent, sys.battery.charging);
                    qs_items.push(QsCapItem::Glyph(bat_g, pal.text_primary));
                }
                if !qs_items.is_empty() {
                    let qs_w = qs_items.len() as f32 * 22.0 + 10.0;
                    rx -= qs_w;
                    bar.qs_capsule_rect = HitRect::new(rx, ctrl_y, qs_w, ctrl_h);
                    let qs_ink = ink_for(rx, qs_w);
                    if open_flags.qs {
                        draw_control_plate(&bar.surface, rx, ctrl_y, qs_w, ctrl_h, ctrl_r, plate_style_for(rx, qs_w), true);
                    } else if bar.hovered_control == Some(BarControlKind::QuickSettings) {
                        draw_control_plate(&bar.surface, rx, ctrl_y, qs_w, ctrl_h, ctrl_r, plate_style_for(rx, qs_w), false);
                    }
                    for (gi, item) in qs_items.into_iter().enumerate() {
                        let gx = rx + 5.0 + gi as f32 * 22.0;
                        match item {
                            QsCapItem::Wifi { pct, enabled } => {
                                crate::render::draw_win11_wifi_icon(
                                    &bar.surface.dc,
                                    engine,
                                    gx,
                                    ctrl_y,
                                    22.0,
                                    ctrl_h,
                                    pct,
                                    false,
                                    enabled,
                                    qs_ink.text_primary,
                                    pal.bar_tint,
                                );
                            }
                            QsCapItem::Glyph(glyph, col) => {
                                let eff_col = if glyph == "\u{E702}" {
                                    let any_bt_conn = sys.bt_devices.iter().any(|d| d.audio_connected || d.connected);
                                    if !sys.bt_enabled {
                                        qs_ink.text_secondary
                                    } else if any_bt_conn {
                                        qs_ink.accent
                                    } else {
                                        qs_ink.text_primary
                                    }
                                } else {
                                    let _ = col;
                                    qs_ink.text_primary
                                };
                                bar.surface.fast_draw_text(
                                    glyph,
                                    &engine.fonts.icon_md,
                                    gx,
                                    ctrl_y,
                                    22.0,
                                    ctrl_h,
                                    eff_col,
                                );
                            }
                        }
                    }
                    rx -= 4.0;
                } else {
                    let qs_w = 28.0;
                    rx -= qs_w;
                    bar.qs_capsule_rect = HitRect::new(rx, ctrl_y, qs_w, ctrl_h);
                    let qs_ink = ink_for(rx, qs_w);
                    if open_flags.qs {
                        draw_control_plate(&bar.surface, rx, ctrl_y, qs_w, ctrl_h, ctrl_r, plate_style_for(rx, qs_w), true);
                    } else if bar.hovered_control == Some(BarControlKind::QuickSettings) {
                        draw_control_plate(&bar.surface, rx, ctrl_y, qs_w, ctrl_h, ctrl_r, plate_style_for(rx, qs_w), false);
                    }
                    bar.surface.fast_draw_text(
                        "\u{E9E9}",
                        &engine.fonts.icon_md,
                        rx,
                        ctrl_y,
                        qs_w,
                        ctrl_h,
                        if open_flags.qs { qs_ink.accent } else { qs_ink.text_primary },
                    );
                    rx -= 4.0;
                }
            } else {
                bar.qs_capsule_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            // Language / IME Indicator: [Active Mode (only when IME supports input mode)] + [Active Layout/IME]
            if show_ime {
                let brand_w = if ime.icon_file.is_empty() { 28.0 } else { 26.0 };
                rx -= brand_w;
                bar.ime_brand_rect = HitRect::new(rx, ctrl_y, brand_w, ctrl_h);
                let brand_ink = ink_for(rx, brand_w);
                if bar.hovered_control == Some(BarControlKind::ImeBrand) {
                    draw_control_plate(&bar.surface, rx, ctrl_y, brand_w, ctrl_h, ctrl_r, plate_style_for(rx, brand_w), false);
                }
                if let Some(bmp) = bar.ime_icons.get(dc, &ime.icon_file, ime.icon_index) {
                    let dst = D2D_RECT_F {
                        left: rx + 5.0,
                        top: bar_top + (bar_h - 16.0) * 0.5,
                        right: rx + 21.0,
                        bottom: bar_top + (bar_h + 16.0) * 0.5,
                    };
                    draw_bitmap(dc, &bmp, dst);
                } else {
                    bar.surface.fast_draw_text(
                        &ime.lang_short,
                        &engine.fonts.caption_bold,
                        rx,
                        ctrl_y,
                        brand_w,
                        ctrl_h,
                        brand_ink.text_primary,
                    );
                }

                if ime.has_mode_button {
                    rx -= 2.0;
                    let mode_w = 24.0;
                    rx -= mode_w;
                    bar.ime_mode_rect = HitRect::new(rx, ctrl_y, mode_w, ctrl_h);
                    let mode_ink = ink_for(rx, mode_w);
                    if bar.hovered_control == Some(BarControlKind::ImeMode) {
                        draw_control_plate(&bar.surface, rx, ctrl_y, mode_w, ctrl_h, ctrl_r, plate_style_for(rx, mode_w), false);
                    }
                    if let Some(bmp) = ime
                        .mode_icon
                        .as_ref()
                        .and_then(|ic| bar.ime_icons.get_mode_icon(dc, ic, mode_ink.dark_backdrop))
                    {
                        let mx = rx + (mode_w - 16.0) * 0.5;
                        let my = bar_top + (bar_h - 16.0) * 0.5;
                        draw_bitmap(
                            dc,
                            &bmp,
                            D2D_RECT_F {
                                left: mx,
                                top: my,
                                right: mx + 16.0,
                                bottom: my + 16.0,
                            },
                        );
                    } else {
                        let ime_txt = if !ime.mode_text.is_empty() {
                            ime.mode_text.as_str()
                        } else if ime.is_chinese_mode {
                            s.ime_zh
                        } else {
                            s.ime_en
                        };
                        bar.surface.fast_draw_text(ime_txt, &engine.fonts.clock_bar, rx, ctrl_y, mode_w, ctrl_h, mode_ink.text_primary);
                    }
                } else {
                    bar.ime_mode_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                    if bar.hovered_control == Some(BarControlKind::ImeMode) {
                        bar.hovered_control = None;
                    }
                }
                rx -= 4.0;
            } else {
                bar.ime_brand_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                bar.ime_mode_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            let mon_w_est = crate::taskbar::monitor::compute_monitor_width(
                &cfg,
                ctrl_h,
                Lang::resolve(cfg.language),
            );
            let incoming_drag = if show_tray && incoming_target_idx == Some(idx) {
                self.incoming_promote_drag.clone()
            } else {
                None
            };
            let left_pad_min = if is_dock {
                compute_dock_side_padding(cfg.dock_padding, cfg.dock_corner_radius, bar_h)
            } else {
                10.0
            };
            let min_left_reserve = left_pad_min + lead_w + 34.0;
            let plugin_res = if is_proxy_host && self.plugin_width_px > 0 {
                self.plugin_width_px as f32 / sc + 10.0
            } else {
                0.0
            };
            let sep_res = if is_dock { 14.0 } else { 10.0 };
            let avail_for_tray_and_mon =
                (rx - (cap_x + min_left_reserve) - plugin_res - sep_res).max(0.0);
            let tw = 28.0f32;
            let tgap = 2.0 + cfg.tray_outer_gap.clamp(0.0, 16.0);
            let chev_w = 24.0f32;
            let incoming_gap_est = if incoming_drag.is_some() {
                tw + if !self.tray_promoted.is_empty() { tgap } else { 0.0 }
            } else {
                0.0
            };
            let budget = compute_right_tray_and_monitor_budget(
                avail_for_tray_and_mon,
                show_sys_mon,
                mon_w_est,
                show_tray,
                self.tray_promoted.len(),
                tw,
                tgap,
                chev_w,
                incoming_gap_est,
            );
            bar.visible_promoted_count = budget.visible_promoted;

            bar.tray_rects.clear();
            if show_tray {
                let inc_drag_key = incoming_drag.as_ref().map(|inc| inc.key.as_str());
                let promoted_view: Vec<&TrayIconEntry> = self
                    .tray_promoted
                    .iter()
                    .take(budget.visible_promoted)
                    .filter(|ic| inc_drag_key != Some(ic.key.as_str()))
                    .collect();
                let prom_count = promoted_view.len();
                while bar.tray_x_offsets.len() < prom_count {
                    bar.tray_x_offsets.push(Spring::new(0.0, 0.16, 0.10));
                }
                let base_total_tw = if prom_count > 0 {
                    prom_count as f32 * tw + (prom_count - 1) as f32 * tgap
                } else {
                    0.0
                };

                let incoming_insert: Option<(usize, f32, IncomingPromoteDrag)> = if let Some(inc) = incoming_drag {
                    let inc_lx = (inc.screen_x - bar.ov_x) as f32 / sc;
                    let gap_extra = tw + if prom_count > 0 { tgap } else { 0.0 };
                    let est_right = rx;
                    let est_left = rx - base_total_tw - gap_extra;
                    if inc_lx >= est_left - 48.0 && inc_lx <= est_right + 36.0 {
                        let mut ins_idx = 0usize;
                        let items_x0 = est_left;
                        for ti in 0..prom_count {
                            let cx = items_x0 + ti as f32 * (tw + tgap) + tw * 0.5;
                            if inc_lx > cx {
                                ins_idx = ti + 1;
                            }
                        }
                        Some((ins_idx.min(prom_count), inc_lx, inc))
                    } else {
                        None
                    }
                } else {
                    None
                };

                let mut tray_floating_draw: Option<(HitRect, TrayIconEntry)> = None;
                let has_gap_slot = incoming_insert.is_some();
                if prom_count > 0 || has_gap_slot {
                    let gap_extra = if has_gap_slot {
                        tw + if prom_count > 0 { tgap } else { 0.0 }
                    } else {
                        0.0
                    };
                    rx -= base_total_tw + gap_extra;
                    for (ti, &ic) in promoted_view.iter().enumerate() {
                        let ox = bar.tray_x_offsets.get(ti).map(|sp| sp.value).unwrap_or(0.0);
                        let shifted_slot = if let Some((ins_idx, _, _)) = &incoming_insert {
                            if ti >= *ins_idx { ti + 1 } else { ti }
                        } else {
                            ti
                        };
                        let base_tx = rx + shifted_slot as f32 * (tw + tgap);
                        let tr = HitRect::new(base_tx, ctrl_y, tw, ctrl_h);
                        let draw_tx = base_tx + ox;
                        let is_drag = bar.tray_drag_key.as_deref() == Some(ic.key.as_str());
                        if bar.tray_drag_active && is_drag {
                            // Single-owner invariant: when dragged inside the overflow popup, hide from taskbar;
                            // when reordering on taskbar, show a translucent drop-slot preview with the ghosted original icon
                            // plus the crisp 100% original icon following the cursor.
                            if !bar.tray_drag_in_overflow_popup {
                                if !bar.tray_drag_over_overflow {
                                    let slot_ink = ink_for(tr.x, tr.w);
                                    let slot_fill = if slot_ink.dark_backdrop {
                                        Rgba::new(255, 255, 255, 0.08)
                                    } else {
                                        Rgba::new(0, 0, 0, 0.05)
                                    };
                                    bar.surface.fast_fill_round_rect(tr.x, tr.y, tr.w, tr.h, 6.0, slot_fill);
                                    bar.surface.fast_stroke_round_rect(
                                        tr.x + 0.5,
                                        tr.y + 0.5,
                                        tr.w - 1.0,
                                        tr.h - 1.0,
                                        6.0,
                                        1.0,
                                        slot_ink.accent.with_alpha(0.32),
                                    );
                                    let dst = D2D_RECT_F {
                                        left: tr.x + (tw - 16.0) * 0.5,
                                        top: tr.y + (tr.h - 16.0) * 0.5,
                                        right: tr.x + (tw + 16.0) * 0.5,
                                        bottom: tr.y + (tr.h + 16.0) * 0.5,
                                    };
                                    let slot_pal = pal_with_ink(slot_ink);
                                    draw_tray_icon_or_fallback_alpha(
                                        dc,
                                        engine,
                                        &mut bar.tray_bitmaps,
                                        ic,
                                        slot_ink.dark_backdrop,
                                        &slot_pal,
                                        dst,
                                        0.42,
                                    );
                                }
                                tray_floating_draw = Some((
                                    HitRect::new(bar.tray_drag_lx - tw * 0.5, tr.y, tw, tr.h),
                                    ic.clone(),
                                ));
                            }
                        } else {
                            let rect_idx = bar.tray_rects.len();
                            let item_ink = ink_for(draw_tx, tr.w);
                            if is_drag {
                                draw_control_plate(&bar.surface, draw_tx, ctrl_y, tr.w, ctrl_h, ctrl_r, plate_style_for(draw_tx, tr.w), true);
                            } else if bar.hovered_control == Some(BarControlKind::TrayItem(rect_idx)) && !bar.tray_drag_active {
                                draw_control_plate(&bar.surface, draw_tx, ctrl_y, tr.w, ctrl_h, ctrl_r, plate_style_for(draw_tx, tr.w), false);
                            }
                            let dst = D2D_RECT_F {
                                left: draw_tx + (tw - 16.0) * 0.5,
                                top: tr.y + (tr.h - 16.0) * 0.5,
                                right: draw_tx + (tw + 16.0) * 0.5,
                                bottom: tr.y + (tr.h + 16.0) * 0.5,
                            };
                            let item_pal = pal_with_ink(item_ink);
                            draw_tray_icon_or_fallback(
                                dc,
                                engine,
                                &mut bar.tray_bitmaps,
                                ic,
                                item_ink.dark_backdrop,
                                &item_pal,
                                dst,
                            );
                        }
                        bar.tray_rects.push((tr, ic.clone()));
                    }

                    // Render ghosted original icon preview at incoming target slot + crisp original icon under cursor
                    if let Some((ins_idx, inc_lx, inc)) = incoming_insert {
                        let inc_entry = self
                            .tray_overflow_list
                            .iter()
                            .chain(self.tray_promoted.iter())
                            .find(|e| e.key == inc.key)
                            .cloned()
                            .unwrap_or_else(|| TrayIconEntry {
                                key: inc.key.clone(),
                                stable_id: inc.id.clone(),
                                owner_hwnd: 0,
                                u_id: 0,
                                callback_msg: 0,
                                hicon: inc.hicon,
                                hicon_owner: None,
                                icon_pixels: None,
                                icon_rev: 0,
                                tooltip: inc.id.clone(),
                                exe_name: inc.id.clone(),
                                exe_path: String::new(),
                                guid_str: String::new(),
                                hidden: false,
                                version: 4,
                                show_standard_tip: true,
                            });
                        let gx = rx + ins_idx as f32 * (tw + tgap);
                        let gy = bar_top + 5.0;
                        let gh = (bar_h - 10.0).max(20.0);
                        let slot_fill = if dark_mode {
                            Rgba::new(255, 255, 255, 0.08)
                        } else {
                            Rgba::new(0, 0, 0, 0.05)
                        };
                        bar.surface.fast_fill_round_rect(gx, gy, tw, gh, 6.0, slot_fill);
                        bar.surface.fast_stroke_round_rect(
                            gx + 0.5,
                            gy + 0.5,
                            tw - 1.0,
                            gh - 1.0,
                            6.0,
                            1.0,
                            pal.accent.with_alpha(0.32),
                        );
                        let g_dst = D2D_RECT_F {
                            left: gx + (tw - 16.0) * 0.5,
                            top: gy + (gh - 16.0) * 0.5,
                            right: gx + (tw + 16.0) * 0.5,
                            bottom: gy + (gh + 16.0) * 0.5,
                        };
                        draw_tray_icon_or_fallback_alpha(
                            dc,
                            engine,
                            &mut bar.tray_bitmaps,
                            &inc_entry,
                            dark_mode,
                            &pal,
                            g_dst,
                            0.42,
                        );
                        let fcx = inc_lx.clamp(rx, rx + base_total_tw + gap_extra);
                        let fcy = gy + gh * 0.5 - if expand_downward { -3.0 } else { 3.0 };
                        let isz = 18.0;
                        let dst = D2D_RECT_F {
                            left: fcx - isz * 0.5,
                            top: fcy - isz * 0.5,
                            right: fcx + isz * 0.5,
                            bottom: fcy + isz * 0.5,
                        };
                        draw_tray_icon_or_fallback(
                            dc,
                            engine,
                            &mut bar.tray_bitmaps,
                            &inc_entry,
                            dark_mode,
                            &pal,
                            dst,
                        );
                    }
                    rx -= 4.0;
                }

                // Tray Overflow ^ Chevron (flips when open!)
                let chev_w = 24.0;
                rx -= chev_w;
                bar.tray_overflow_rect = HitRect::new(rx, ctrl_y, chev_w, ctrl_h);
                let chev_ink = ink_for(rx, chev_w);
                if bar.tray_drag_over_overflow || overflow_open {
                    draw_control_plate(&bar.surface, rx, ctrl_y, chev_w, ctrl_h, ctrl_r, plate_style_for(rx, chev_w), true);
                } else if bar.hovered_control == Some(BarControlKind::TrayOverflow) {
                    draw_control_plate(&bar.surface, rx, ctrl_y, chev_w, ctrl_h, ctrl_r, plate_style_for(rx, chev_w), false);
                }
                let chev_glyph = match (expand_downward, overflow_open) {
                    (true, false) | (false, true) => "\u{E70D}",
                    (false, false) | (true, true) => "\u{E70E}",
                };
                bar.surface.fast_draw_text(
                    chev_glyph,
                    &engine.fonts.icon_sm,
                    rx,
                    ctrl_y,
                    chev_w,
                    ctrl_h,
                    if bar.tray_drag_over_overflow || overflow_open { chev_ink.accent } else { chev_ink.text_secondary },
                );

                // Render dragged outer tray icon cleanly above the chevron and neighbor icons
                if let Some((ftr, f_ic)) = tray_floating_draw {
                    let lift = bar.tray_drag_lift.value.clamp(0.0, 1.3);
                    let t_scale = 1.0 + 0.14 * lift;
                    let dy_follow = (bar.tray_drag_ly - (ftr.y + ftr.h * 0.5)).clamp(-12.0, 12.0) * lift;
                    let lift_y = if expand_downward { 3.5 * lift } else { -3.5 * lift };
                    let fcx = ftr.x + ftr.w * 0.5;
                    let fcy = ftr.y + ftr.h * 0.5 + lift_y + dy_follow;
                    let isz = 16.0 * t_scale;
                    let dst = D2D_RECT_F {
                        left: fcx - isz * 0.5,
                        top: fcy - isz * 0.5,
                        right: fcx + isz * 0.5,
                        bottom: fcy + isz * 0.5,
                    };
                    let f_ink = ink_for(ftr.x, ftr.w);
                    let f_pal = pal_with_ink(f_ink);
                    draw_tray_icon_or_fallback(
                        dc,
                        engine,
                        &mut bar.tray_bitmaps,
                        &f_ic,
                        f_ink.dark_backdrop,
                        &f_pal,
                        dst,
                    );
                }

                if tray_host_idx == Some(idx) {
                    let tray_left_px = ((rx - cap_x) * sc).round().max(60.0) as i32;
                    let tray_w_px = (bar.bar_w - tray_left_px).max(60);
                    proxy_geom = Some((bar.bar_x, bar.bar_y, bar.bar_w, bar.bar_h, tray_left_px, tray_w_px));
                    proxy_bar_rc = RECT {
                        left: bar.bar_x,
                        top: bar.bar_y,
                        right: bar.bar_x + bar.bar_w,
                        bottom: bar.bar_y + bar.bar_h,
                    };
                    proxy_chevron_rc = RECT {
                        left: bar.ov_x + (bar.tray_overflow_rect.x * sc).round() as i32,
                        top: bar.ov_y + (bar.tray_overflow_rect.y * sc).round() as i32,
                        right: bar.ov_x + ((bar.tray_overflow_rect.x + bar.tray_overflow_rect.w) * sc).round() as i32,
                        bottom: bar.ov_y + ((bar.tray_overflow_rect.y + bar.tray_overflow_rect.h) * sc).round() as i32,
                    };
                    for (tr, ic) in &bar.tray_rects {
                        proxy_icon_rects.push((
                            ic.clone(),
                            RECT {
                                left: bar.ov_x + (tr.x * sc).round() as i32,
                                top: bar.ov_y + (tr.y * sc).round() as i32,
                                right: bar.ov_x + ((tr.x + tr.w) * sc).round() as i32,
                                bottom: bar.ov_y + ((tr.y + tr.h) * sc).round() as i32,
                            },
                        ));
                    }
                }
            } else {
                bar.tray_overflow_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            if budget.show_mon {
                let mon_w = mon_w_est;
                if mon_w > 0.0 {
                    rx -= mon_w + 4.0;
                    bar.sys_monitor_rect = HitRect::new(rx, ctrl_y, mon_w, ctrl_h);
                    let hov = bar.hovered_control == Some(BarControlKind::SysMonitor);
                    let mon_plate = plate_style_for(rx, mon_w);
                    let mon_ink = ink_for(rx, mon_w);
                    crate::taskbar::monitor::draw_monitor_strip(
                        &bar.surface.dc,
                        &engine,
                        &cfg,
                        &sys,
                        Lang::resolve(cfg.language),
                        rx,
                        ctrl_y,
                        ctrl_h,
                        mon_ink.dark_backdrop,
                        hov,
                        ctrl_r,
                        Some((mon_plate.hover_fill, mon_plate.hover_border)),
                    );
                    rx -= 4.0;
                } else {
                    bar.sys_monitor_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
                }
            } else {
                bar.sys_monitor_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            }

            if let Some((_, _, bar_w, _, tray_left, tray_w)) = &mut proxy_geom {
                if bar.sys_monitor_rect.w > 0.0 {
                    // The proxy's notification area also reserves FluentBar's own monitor.
                    *tray_left = ((rx - cap_x) * sc).round().max(60.0) as i32;
                    *tray_w = (*bar_w - *tray_left).max(60);
                }
            }

            if is_proxy_host && proxy_geom.is_none() {
                let tray_left_px = ((rx - cap_x) * sc).round().max(60.0) as i32;
                let tray_w_px = (bar.bar_w - tray_left_px).max(60);
                proxy_geom = Some((bar.bar_x, bar.bar_y, bar.bar_w, bar.bar_h, tray_left_px, tray_w_px));
                proxy_bar_rc = RECT {
                    left: bar.bar_x,
                    top: bar.bar_y,
                    right: bar.bar_x + bar.bar_w,
                    bottom: bar.bar_y + bar.bar_h,
                };
            }

            // Reserve space for third-party taskbar plugins left of tray (exclusively on proxy host)
            let plugin_w_log = if is_proxy_host && self.plugin_width_px > 0 {
                let slot_right_px = bar.ov_x + ((rx - 6.0) * sc) as i32;
                let plugin_key = (slot_right_px, bar.bar_y, bar.bar_h, self.plugin_width_px);
                if self.last_plugin_slot != Some(plugin_key) {
                    self.plugins.layout_in_slot(slot_right_px, bar.bar_y, bar.bar_h, bar.overlay_hwnd);
                    self.last_plugin_slot = Some(plugin_key);
                    plugin_layout_changed = true;
                }
                self.plugin_width_px as f32 / sc + 10.0
            } else {
                0.0
            };
            if is_dock {
                let sep_x = rx - plugin_w_log - 5.0;
                let sep_h = (bar_h * 0.46).max(14.0);
                let sep_y = bar_top + (bar_h - sep_h) * 0.5;
                let sep_ink = ink_for(sep_x - 2.0, 5.0);
                let sep_col = if sep_ink.dark_backdrop {
                    Rgba::new(255, 255, 255, 0.26)
                } else {
                    Rgba::new(0, 0, 0, 0.14)
                };
                bar.surface
                    .fast_fill_rect(sep_x, sep_y, 1.0, sep_h, sep_col);
                right_reserve_for_apps = (sep_x - 8.0).max(cap_x + 90.0);
            } else {
                right_reserve_for_apps = (rx - plugin_w_log - 10.0).max(80.0);
            }
            bar.right_reserve_x = right_reserve_for_apps;
        }

        let layout = self.compute_bar_layout(&self.bars[idx], right_reserve_for_apps);
        let any_flyout_open = self.any_flyout_blocks_thumbnails();
        let tray_overflow_open = self.tray_overflow.as_ref().map(|p| p.visible).unwrap_or(false);

        let bar = &mut self.bars[idx];
        let log_w = bar.ov_w as f32 / bar.scale;
        let log_h = bar.ov_h as f32 / bar.scale;
        let bar_h = bar.bar_h as f32 / bar.scale;
        let cap_x = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
        let bar_top = (bar.bar_y - bar.ov_y) as f32 / bar.scale;

        bar.visible_app_count = layout.visible_count;
        bar.eff_icon_size = layout.eff_icon_size;
        bar.eff_icon_gap = layout.eff_icon_gap;

        // Dock App Slots for visible entries only (overflowed apps move cleanly to `···`)
        let vis_scales = &bar.anim.scales[..layout.visible_count.min(bar.anim.scales.len())];
        let vis_bounces = &bar.anim.bounces[..layout.visible_count.min(bar.anim.bounces.len())];
        bar.slots = compute_dock_slots(
            vis_scales,
            vis_bounces,
            layout.eff_icon_size,
            layout.eff_icon_gap,
            layout.anchor_x,
            bar_top,
            bar_h,
            layout.align_f,
            expand_downward,
        );
        if cfg.animations_enabled && cfg.hover_bounce_enabled {
            let max_bounce_pad = cfg.hover_bounce_height.max(0.0).ceil() as i32;
            if max_bounce_pad > 0 {
                if let Some(hi) = bar.hovered_slot {
                    if let Some(slot) = bar.slots.get_mut(hi) {
                        if expand_downward {
                            slot.hit_rect.bottom += max_bounce_pad;
                        } else {
                            slot.hit_rect.top -= max_bounce_pad;
                        }
                    }
                }
            }
        }
        let apps_base_w = if layout.visible_count == 0 {
            0.0
        } else {
            layout.visible_count as f32 * layout.eff_icon_size
                + (layout.visible_count - 1) as f32 * layout.eff_icon_gap
        };
        let apps_expanded_w = if bar.slots.is_empty() {
            0.0
        } else {
            let sum_w: f32 = bar.slots.iter().map(|s| s.size).sum();
            sum_w + (bar.slots.len().saturating_sub(1) as f32) * layout.eff_icon_gap
        };
        let expand_shift = (apps_expanded_w - apps_base_w).max(0.0) * layout.align_f;
        let min_left_pad = if is_dock {
            compute_dock_side_padding(cfg.dock_padding, cfg.dock_corner_radius, bar_h)
        } else {
            6.0
        };
        let eff_group_left = (layout.group_left - expand_shift).max(cap_x + min_left_pad);

        if let Some((_, _, _, _, tl_px, _)) = proxy_geom {
            let apps_left_px = ((eff_group_left - cap_x) * bar.scale).round().max(0.0) as i32;
            let apps_right_log = if layout.has_overflow {
                layout.overflow_btn_x + 34.0
            } else if let Some(last_s) = bar.slots.last() {
                last_s.center_x + last_s.size * 0.5
            } else {
                eff_group_left + lead_w
            };
            let max_apps_r = (tl_px - (self.plugin_width_px.max(160) + 12)).max(apps_left_px + 40);
            let apps_right_px = (((apps_right_log - cap_x) * bar.scale).round() as i32)
                .clamp(apps_left_px + 40, max_apps_r);
            proxy_apps_px = Some((apps_left_px, apps_right_px));
        }

        // Start Button
        let start_w = START_BUTTON_WIDTH;
        bar.start_rect = HitRect::new(eff_group_left, ctrl_y, start_w, ctrl_h);
        let start_hov = bar.hovered_control == Some(BarControlKind::Start);
        let start_ink = ink_for(bar.start_rect.x, start_w);
        if open_flags.start {
            draw_control_plate(&bar.surface, bar.start_rect.x, ctrl_y, start_w, ctrl_h, ctrl_r, plate_style_for(bar.start_rect.x, start_w), true);
        } else if start_hov {
            draw_control_plate(&bar.surface, bar.start_rect.x, ctrl_y, start_w, ctrl_h, ctrl_r, plate_style_for(bar.start_rect.x, start_w), false);
        }
        draw_win11_start_emblem(
            &bar.surface.dc,
            bar.start_rect.x + start_w * 0.5,
            bar_top + bar_h * 0.5,
            (bar_h * 0.47).clamp(18.0, 26.0),
            start_ink.dark_backdrop,
            start_hov || open_flags.start,
            false,
        );

        // Search Button (per-monitor component scope)
        let mut next_control_x = eff_group_left + start_w + LEADING_BUTTON_GAP;
        if show_search {
            let search_x = next_control_x;
            let search_w = SEARCH_BUTTON_WIDTH;
            bar.search_rect = HitRect::new(search_x, ctrl_y, search_w, ctrl_h);
            let search_ink = ink_for(search_x, search_w);
            if open_flags.search {
                draw_control_plate(&bar.surface, search_x, ctrl_y, search_w, ctrl_h, ctrl_r, plate_style_for(search_x, search_w), true);
            } else if bar.hovered_control == Some(BarControlKind::Search) {
                draw_control_plate(&bar.surface, search_x, ctrl_y, search_w, ctrl_h, ctrl_r, plate_style_for(search_x, search_w), false);
            }
            draw_win11_search_icon(
                &bar.surface.dc,
                search_x + search_w * 0.5,
                bar_top + bar_h * 0.5,
                (bar_h * 0.40).clamp(16.0, 22.0),
                if open_flags.search { search_ink.accent } else { search_ink.text_primary },
            );
            next_control_x += search_w + LEADING_BUTTON_GAP;
        } else {
            bar.search_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
        }

        if show_task_view {
            let r = HitRect::new(next_control_x, ctrl_y, TASK_VIEW_BUTTON_WIDTH, ctrl_h);
            bar.task_view_rect = r;
            let tv_ink = ink_for(r.x, r.w);
            if bar.hovered_control == Some(BarControlKind::TaskView) {
                draw_control_plate(&bar.surface, r.x, r.y, r.w, r.h, ctrl_r, plate_style_for(r.x, r.w), false);
            }
            let tv_hov = bar.hovered_control == Some(BarControlKind::TaskView);
            crate::render::draw_win11_task_view_icon(
                &bar.surface.dc,
                r.x + r.w * 0.5,
                r.y + r.h * 0.5,
                (bar_h * 0.46).clamp(18.0, 25.0),
                tv_ink.dark_backdrop,
                tv_hov,
                false,
            );
        } else {
            bar.task_view_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
        }

        // Strict horizontal clip so Dock icons NEVER overlap `···` or right-side status icons on narrow displays
        let dc = &bar.surface.dc;
        let app_clip_right = if layout.has_overflow {
            layout.overflow_btn_x - 2.0
        } else {
            right_reserve_for_apps
        };
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: cap_x,
                    top: 0.0,
                    right: app_clip_right.max(cap_x + 10.0),
                    bottom: log_h,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        // Dock App Icons (visible slice only, with stacked multi-window plates & press feedback)
        let dragged_idx = if bar.drag_active {
            bar.drag_from.filter(|&d| d < layout.visible_count)
        } else {
            None
        };
        for (i, entry) in bar.entries.iter().take(layout.visible_count).enumerate() {
            let Some(slot) = bar.slots.get(i) else {
                continue;
            };
            let cx = slot.center_x + bar.anim.offset_x(i);
            if dragged_idx == Some(i) {
                let plate_w = (layout.eff_icon_size + 10.0).max(28.0);
                let plate_h = (bar_h - 8.0).max(24.0);
                let px = slot.center_x - plate_w * 0.5;
                let py = slot.center_y - plate_h * 0.5;
                let slot_ink = ink_for(px, plate_w);
                let slot_fill = if slot_ink.dark_backdrop {
                    Rgba::new(255, 255, 255, 0.07)
                } else {
                    Rgba::new(0, 0, 0, 0.045)
                };
                bar.surface.fast_fill_round_rect(px, py, plate_w, plate_h, 7.0, slot_fill);
                bar.surface.fast_stroke_round_rect(
                    px + 0.5,
                    py + 0.5,
                    plate_w - 1.0,
                    plate_h - 1.0,
                    7.0,
                    1.0,
                    slot_ink.accent.with_alpha(0.32),
                );
                let g_sz = slot.size;
                if let Some(bmp) = bar
                    .icons
                    .get_or_extract(dc, &entry.key, &entry.icon_source, entry.icon_hwnd)
                {
                    let dst = D2D_RECT_F {
                        left: slot.center_x - g_sz * 0.5,
                        top: slot.center_y - g_sz * 0.5,
                        right: slot.center_x + g_sz * 0.5,
                        bottom: slot.center_y + g_sz * 0.5,
                    };
                    draw_bitmap_alpha(dc, &bmp, dst, 0.42);
                } else {
                    bar.surface.fast_fill_round_rect(
                        slot.center_x - g_sz * 0.45,
                        slot.center_y - g_sz * 0.45,
                        g_sz * 0.9,
                        g_sz * 0.9,
                        6.0,
                        pal.card_active.with_alpha(0.42),
                    );
                }
                if entry.is_running() {
                    let multi_win = entry.windows.len() > 1;
                    let base_col = if entry.any_flashing {
                        Rgba::new(251, 146, 60, 1.0)
                    } else if entry.any_active {
                        slot_ink.accent
                    } else {
                        slot_ink.text_secondary.with_alpha(if multi_win { 0.72 } else { 0.68 })
                    };
                    let pill_col = base_col.with_alpha(base_col.a * 0.42);
                    let rest_pill_y = if expand_downward { bar_top + 2.5 } else { bar_top + bar_h - 5.0 };
                    if !entry.any_active && multi_win {
                        bar.surface
                            .fast_fill_round_rect(slot.center_x - 6.0, rest_pill_y, 7.0, 3.0, 1.5, pill_col);
                        bar.surface
                            .fast_fill_round_rect(slot.center_x + 3.0, rest_pill_y, 3.0, 3.0, 1.5, pill_col);
                    } else {
                        let pill_w = if entry.any_active {
                            if multi_win { 18.0 } else { 16.0 }
                        } else {
                            6.0
                        };
                        bar.surface.fast_fill_round_rect(
                            slot.center_x - pill_w * 0.5,
                            rest_pill_y,
                            pill_w,
                            3.0,
                            1.5,
                            pill_col,
                        );
                    }
                }
                continue;
            }
            let is_hov = bar.hovered_slot == Some(i) && !bar.drag_active;
            let multi_win = entry.windows.len() > 1;
            let (hb_lift, hb_scale) = bar.anim.hover_bounce_transform(i, self.cfg.hover_bounce_height);
            let press_mul = if bar.pressed_slot == Some(i) && !bar.drag_active { 0.90 } else { 1.0 };
            let draw_sz = slot.size * press_mul * (1.0 + hb_scale);
            let draw_cy = slot.center_y + if expand_downward { hb_lift } else { -hb_lift };

            let rest_sz = layout.eff_icon_size.max(16.0);
            let rest_cy = bar_top + bar_h * 0.5;
            let zoom_ratio = (draw_sz / rest_sz).clamp(0.85, 2.2);
            let lift_dy = draw_cy - rest_cy;
            let rest_plate_w = (rest_sz + 10.0).max(28.0);
            let rest_plate_h = (bar_h - 8.0).max(24.0);
            let plate_w = (rest_plate_w * zoom_ratio).max(draw_sz + 8.0);
            let plate_h = (rest_plate_h * zoom_ratio).max(draw_sz + 6.0);
            let plate_x = cx - plate_w * 0.5;
            let plate_y = draw_cy - plate_h * 0.5;
            let slot_plate = plate_style_for(plate_x, plate_w);
            let slot_ink = ink_for(plate_x, plate_w);
            if is_dock {
                // Atrium-style Dock plates: concentric soft wash; fade out smoothly on hover wave.
                let dock_plate_r = compute_dock_plate_radius(
                    cfg.bar_style,
                    cfg.dock_corner_radius,
                    bar_h,
                    4.0,
                    plate_h,
                    7.0,
                );
                let wave_fade = (1.0 - (zoom_ratio - 1.02) / 0.14).clamp(0.0, 1.0);
                if entry.any_active && wave_fade > 0.03 {
                    let active_style = BarControlPlateStyle {
                        active_fill: slot_plate
                            .active_fill
                            .with_alpha(slot_plate.active_fill.a * wave_fade),
                        active_border: slot_plate
                            .active_border
                            .with_alpha(slot_plate.active_border.a * wave_fade),
                        ..slot_plate
                    };
                    draw_control_plate(
                        &bar.surface,
                        plate_x,
                        plate_y,
                        plate_w,
                        plate_h,
                        dock_plate_r,
                        active_style,
                        true,
                    );
                } else if is_hov && !cfg.magnification_enabled {
                    draw_control_plate(
                        &bar.surface,
                        plate_x,
                        plate_y,
                        plate_w,
                        plate_h,
                        dock_plate_r,
                        slot_plate,
                        false,
                    );
                }
            } else {
                let plate_r = (6.0 * zoom_ratio).clamp(5.0, 11.0);
                if entry.any_active {
                    draw_control_plate(
                        &bar.surface,
                        plate_x,
                        plate_y,
                        plate_w,
                        plate_h,
                        plate_r,
                        slot_plate,
                        true,
                    );
                } else if is_hov && !cfg.magnification_enabled {
                    draw_control_plate(
                        &bar.surface,
                        plate_x,
                        plate_y,
                        plate_w,
                        plate_h,
                        plate_r,
                        slot_plate,
                        false,
                    );
                }
            }

            if let Some(bmp) = bar
                .icons
                .get_or_extract(dc, &entry.key, &entry.icon_source, entry.icon_hwnd)
            {
                if is_dock {
                    // Subtle grounded elevation shadow behind each Dock icon so icons read crisply on transparent glass
                    let sh_pad = (draw_sz * 0.08).clamp(1.2, 3.0);
                    let sh_dy = (draw_sz * 0.045).clamp(0.8, 1.8);
                    let sh_r = (draw_sz * 0.24).clamp(4.0, 9.0);
                    bar.surface.fast_fill_round_rect(
                        cx - draw_sz * 0.5 + sh_pad * 0.3,
                        draw_cy - draw_sz * 0.5 + sh_dy + sh_pad * 0.3,
                        draw_sz - sh_pad * 0.6,
                        draw_sz - sh_pad * 0.6,
                        sh_r,
                        Rgba::new(0, 0, 0, if dark_mode { 0.24 } else { 0.15 }),
                    );
                }
                let scale = bar.scale.max(1.0);
                let at_rest = !bar.drag_active
                    && ((draw_sz - rest_sz) * scale).abs() < 0.25
                    && (lift_dy * scale).abs() < 0.25
                    && ((cx - slot.center_x) * scale).abs() < 0.25;
                let dst = app_icon_draw_rect(cx, draw_cy, draw_sz, scale, at_rest);
                draw_bitmap(dc, &bmp, dst);
            } else {
                bar.surface.fast_fill_round_rect(
                    cx - draw_sz * 0.45,
                    draw_cy - draw_sz * 0.45,
                    draw_sz * 0.9,
                    draw_sz * 0.9,
                    6.0,
                    pal.card_active,
                );
            }

            if entry.is_running() {
                if is_dock {
                    // Atrium-style minimal circular / compact pill running indicator cleanly inset from the curved Dock rim
                    let dot_y = if expand_downward { bar_top + 2.4 } else { bar_top + bar_h - 5.2 } + lift_dy * 0.25;
                    let dot_h = 3.4;
                    let dot_col = if entry.any_flashing {
                        Rgba::new(251, 146, 60, 1.0)
                    } else if entry.any_active {
                        slot_ink.accent
                    } else if slot_ink.dark_backdrop {
                        Rgba::new(255, 255, 255, 0.64)
                    } else {
                        Rgba::new(0, 0, 0, 0.46)
                    };
                    if !entry.any_active && multi_win {
                        let ds = 3.2;
                        let gap = 2.4;
                        bar.surface.fast_fill_round_rect(cx - ds - gap * 0.5, dot_y, ds, ds, ds * 0.5, dot_col);
                        bar.surface.fast_fill_round_rect(cx + gap * 0.5, dot_y, ds, ds, ds * 0.5, dot_col);
                    } else {
                        let dot_w = if entry.any_active {
                            if multi_win { 10.5 } else { 7.0 }
                        } else {
                            dot_h
                        } * zoom_ratio.clamp(0.95, 1.35);
                        bar.surface
                            .fast_fill_round_rect(cx - dot_w * 0.5, dot_y, dot_w, dot_h, dot_h * 0.5, dot_col);
                    }
                } else {
                    let pill_col = if entry.any_flashing {
                        Rgba::new(251, 146, 60, 1.0)
                    } else if entry.any_active {
                        slot_ink.accent
                    } else {
                        slot_ink.text_secondary.with_alpha(if multi_win { 0.72 } else { 0.68 })
                    };
                    let rest_pill_y = if expand_downward { bar_top + 2.5 } else { bar_top + bar_h - 5.0 };
                    let pill_y = rest_pill_y + lift_dy * 0.35;
                    if !entry.any_active && multi_win {
                        bar.surface
                            .fast_fill_round_rect(cx - 6.0 * zoom_ratio, pill_y, 7.0 * zoom_ratio, 3.0, 1.5, pill_col);
                        bar.surface
                            .fast_fill_round_rect(cx + 3.0 * zoom_ratio, pill_y, 3.0 * zoom_ratio, 3.0, 1.5, pill_col);
                    } else {
                        let pill_w = if entry.any_active {
                            if multi_win { 18.0 } else { 16.0 }
                        } else {
                            6.0
                        } * zoom_ratio;
                        bar.surface
                            .fast_fill_round_rect(cx - pill_w * 0.5, pill_y, pill_w, 3.0, 1.5, pill_col);
                    }
                }
            }

            if is_hov && (entry.windows.is_empty() || !cfg.show_thumbnails) {
                let anchor_y = if expand_downward {
                    slot.center_y + slot.size * 0.5
                } else {
                    slot.center_y - slot.size * 0.5
                };
                let tip_lbl = entry
                    .windows
                    .iter()
                    .find(|w| w.is_active)
                    .or_else(|| entry.windows.first())
                    .map(|w| w.title.as_str())
                    .filter(|t| !t.is_empty())
                    .unwrap_or(entry.label.as_str());
                bar.surface.fast_draw_tooltip(
                    engine,
                    tip_lbl,
                    cx,
                    anchor_y,
                    !expand_downward,
                    4.0,
                    log_w - 4.0,
                    &pal,
                );
            }
        }

        unsafe {
            dc.PopAxisAlignedClip();
        }

        // Native Win11 `···` Taskbar Overflow Button when narrow bar has extra icons
        if layout.has_overflow {
            let over_slice = &bar.entries[layout.visible_count..];
            let any_over_active = over_slice.iter().any(|e| e.any_active);
            let any_over_flashing = over_slice.iter().any(|e| e.any_flashing);
            let ob_w = 34.0f32;
            let ob_x = layout.overflow_btn_x;
            bar.app_overflow_rect = HitRect::new(ob_x, ctrl_y, ob_w, ctrl_h);
            let ov_ink = ink_for(ob_x, ob_w);
            if app_overflow_open_here || any_over_active {
                draw_control_plate(&bar.surface, ob_x, ctrl_y, ob_w, ctrl_h, ctrl_r, plate_style_for(ob_x, ob_w), true);
            } else if bar.hovered_control == Some(BarControlKind::AppOverflow) {
                draw_control_plate(&bar.surface, ob_x, ctrl_y, ob_w, ctrl_h, ctrl_r, plate_style_for(ob_x, ob_w), false);
            }
            bar.surface.fast_draw_text(
                "\u{E712}",
                &engine.fonts.icon_md,
                ob_x,
                ctrl_y,
                ob_w,
                ctrl_h,
                if app_overflow_open_here || any_over_active { ov_ink.accent } else { ov_ink.text_primary },
            );
            if any_over_flashing || any_over_active {
                let pcol = if any_over_flashing {
                    Rgba::new(251, 146, 60, 1.0)
                } else {
                    ov_ink.accent
                };
                let pill_y = if expand_downward { bar_top + 2.5 } else { bar_top + bar_h - 5.0 };
                bar.surface.fast_fill_round_rect(ob_x + (ob_w - 12.0) * 0.5, pill_y, 12.0, 3.0, 1.5, pcol);
            }
        } else {
            bar.app_overflow_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
        }

        // Floating dragged app icon rendered last on top of all icons (original icon directly, no placeholder frame)
        if let Some(di) = dragged_idx {
            if let (Some(entry), Some(slot)) = (bar.entries.get(di), bar.slots.get(di)) {
                let lift = bar.drag_lift.value.clamp(0.0, 1.3);
                let fsize = bar.eff_icon_size * (1.0 + 0.12 * lift);
                let lift_y = if expand_downward { 4.0 * lift } else { -4.0 * lift };
                let fcx = bar.drag_visual_x.value;
                let fcy = slot.center_y + lift_y;
                if let Some(bmp) = bar
                    .icons
                    .get_or_extract(dc, &entry.key, &entry.icon_source, entry.icon_hwnd)
                {
                    let dst = D2D_RECT_F {
                        left: fcx - fsize * 0.5,
                        top: fcy - fsize * 0.5,
                        right: fcx + fsize * 0.5,
                        bottom: fcy + fsize * 0.5,
                    };
                    draw_bitmap(dc, &bmp, dst);
                } else {
                    bar.surface.fast_fill_round_rect(
                        fcx - fsize * 0.45,
                        fcy - fsize * 0.45,
                        fsize * 0.9,
                        fsize * 0.9,
                        6.0,
                        pal.accent,
                    );
                }
                if entry.is_running() {
                    let multi_win = entry.windows.len() > 1;
                    let zoom_ratio = (1.0 + 0.12 * lift).clamp(0.85, 2.2);
                    let drag_ink = ink_for(fcx - fsize * 0.5, fsize);
                    let pill_col = if entry.any_flashing {
                        Rgba::new(251, 146, 60, 1.0)
                    } else if entry.any_active {
                        drag_ink.accent
                    } else {
                        drag_ink.text_secondary.with_alpha(if multi_win { 0.72 } else { 0.68 })
                    };
                    let rest_pill_y = if expand_downward { bar_top + 2.5 } else { bar_top + bar_h - 5.0 };
                    let pill_y = rest_pill_y + lift_y * 0.35;
                    if !entry.any_active && multi_win {
                        bar.surface
                            .fast_fill_round_rect(fcx - 6.0 * zoom_ratio, pill_y, 7.0 * zoom_ratio, 3.0, 1.5, pill_col);
                        bar.surface
                            .fast_fill_round_rect(fcx + 3.0 * zoom_ratio, pill_y, 3.0 * zoom_ratio, 3.0, 1.5, pill_col);
                    } else {
                        let pill_w = if entry.any_active {
                            if multi_win { 18.0 } else { 16.0 }
                        } else {
                            6.0
                        } * zoom_ratio;
                        bar.surface
                            .fast_fill_round_rect(fcx - pill_w * 0.5, pill_y, pill_w, 3.0, 1.5, pill_col);
                    }
                }
            }
        }

        // Tray Demote Tooltip, Volume OSD Tooltip or Control Tooltip
        let vol_osd_active = self.vol_osd_until.map(|u| Instant::now() < u).unwrap_or(false);
        if bar.tray_drag_over_overflow {
            let ay = if expand_downward { bar_top + bar_h } else { bar_top };
            bar.surface.fast_draw_tooltip(
                engine,
                s.tray_drag_demote_hint,
                bar.tray_overflow_rect.x + bar.tray_overflow_rect.w * 0.5,
                ay,
                !expand_downward,
                4.0,
                log_w - 4.0,
                &pal,
            );
        } else if vol_osd_active && bar.qs_capsule_rect.w > 0.0 {
            let ay = if expand_downward { bar_top + bar_h } else { bar_top };
            let vol_pct = (sys.master_volume * 100.0).round() as i32;
            let osd_txt = if sys.master_muted {
                if lang == Lang::ZhCn { "音量 · 已静音".to_string() } else { "Volume · Muted".to_string() }
            } else if lang == Lang::ZhCn {
                format!("音量 · {vol_pct}%")
            } else {
                format!("Volume · {vol_pct}%")
            };
            bar.surface.fast_draw_tooltip(
                engine,
                &osd_txt,
                bar.qs_capsule_rect.x + bar.qs_capsule_rect.w * 0.5,
                ay,
                !expand_downward,
                4.0,
                log_w - 4.0,
                &pal,
            );
        } else if should_draw_bar_control_tooltip(
            bar.drag_active,
            bar.tray_drag_active,
            any_flyout_open,
            tray_overflow_open,
            bar.hovered_control,
        ) {
            let ctrl_tip: Option<(HitRect, String)> = match bar.hovered_control {
                Some(BarControlKind::Start) => Some((bar.start_rect, s.start_tooltip.to_string())),
                Some(BarControlKind::Search) => Some((bar.search_rect, s.search_tooltip.to_string())),
                Some(BarControlKind::TaskView) => Some((bar.task_view_rect, s.task_view_tooltip.to_string())),
                Some(BarControlKind::AppOverflow) => {
                    let over_cnt = bar.entries.len().saturating_sub(bar.visible_app_count);
                    Some((bar.app_overflow_rect, format!("{} ({over_cnt})", s.app_overflow_tooltip)))
                }
                Some(BarControlKind::TrayOverflow) => {
                    if tray_overflow_open {
                        None
                    } else {
                        Some((bar.tray_overflow_rect, s.tray_expand.to_string()))
                    }
                }
                Some(BarControlKind::ShowDesktop) => Some((bar.show_desktop_rect, s.show_desktop_tooltip.to_string())),
                Some(BarControlKind::ImeBrand) => Some((bar.ime_brand_rect, ime.profile_name.clone())),
                Some(BarControlKind::ImeMode) => Some((
                    bar.ime_mode_rect,
                    if !ime.mode_tooltip.is_empty() {
                        ime.mode_tooltip.clone()
                    } else if lang == Lang::ZhCn {
                        format!("{} · 右键打开输入法设置", s.ime_switch_mode)
                    } else {
                        format!("{} · Right-click for IME menu", s.ime_switch_mode)
                    },
                )),
                Some(BarControlKind::QuickSettings) => {
                    let net_str = if !sys.wifi_enabled {
                        if lang == Lang::ZhCn { "WLAN 关闭" } else { "Wi-Fi off" }
                    } else if !sys.wifi_ssid.is_empty() {
                        sys.wifi_ssid.as_str()
                    } else if lang == Lang::ZhCn {
                        "未连接网络"
                    } else {
                        "Disconnected"
                    };
                    let vol_pct = (sys.master_volume * 100.0).round() as i32;
                    let mut tip = if sys.master_muted {
                        if lang == Lang::ZhCn { format!("{net_str} · 静音") } else { format!("{net_str} · Muted") }
                    } else if lang == Lang::ZhCn {
                        format!("{net_str} · 音量 {vol_pct}%")
                    } else {
                        format!("{net_str} · Vol {vol_pct}%")
                    };
                    if sys.battery.present {
                        tip.push_str(&format!(" · {}%", sys.battery.percent));
                    }
                    Some((bar.qs_capsule_rect, tip))
                }
                Some(BarControlKind::Clock) => {
                    let st = unsafe { GetLocalTime() };
                    let wd = s.weekdays_full.get(st.wDayOfWeek as usize).copied().unwrap_or("");
                    let tip = if lang == Lang::ZhCn {
                        let lunar = lunar_full_string(&solar_to_lunar(st.wYear as i32, st.wMonth as i32, st.wDay as i32));
                        format!("{}年{}月{}日 {} · {}", st.wYear, st.wMonth, st.wDay, wd, lunar)
                    } else {
                        format!("{}, {:04}-{:02}-{:02}", wd, st.wYear, st.wMonth, st.wDay)
                    };
                    Some((bar.clock_rect, tip))
                }
                Some(BarControlKind::Notifications) => {
                    let tip = if cfg.dnd_enabled {
                        if lang == Lang::ZhCn { "通知中心 · 勿扰模式".to_string() } else { "Notifications · Do not disturb".to_string() }
                    } else if sys.unread_notifications > 0 {
                        if lang == Lang::ZhCn {
                            format!("通知中心 · {} 条未读", sys.unread_notifications)
                        } else {
                            format!("Notifications · {} unread", sys.unread_notifications)
                        }
                    } else if lang == Lang::ZhCn {
                        "通知中心 · 无新通知".to_string()
                    } else {
                        "Notifications · No new notifications".to_string()
                    };
                    Some((bar.notif_rect, tip))
                }
                Some(BarControlKind::TrayItem(_)) => None,
                Some(BarControlKind::SysMonitor) => Some((
                    bar.sys_monitor_rect,
                    crate::taskbar::monitor::format_monitor_tooltip(sys, cfg, lang),
                )),
                _ => None,
            };
            if let Some((hr, label)) = ctrl_tip {
                if !label.is_empty() && hr.w > 0.0 {
                    let ay = if expand_downward { bar_top + bar_h } else { bar_top };
                    bar.surface.fast_draw_tooltip(
                        engine,
                        &label,
                        hr.x + hr.w * 0.5,
                        ay,
                        !expand_downward,
                        4.0,
                        log_w - 4.0,
                        &pal,
                    );
                }
            }
        }

        bar.segment_dark_backdrop = seg_dark_cell.into_inner();
        let present_ok = bar.surface.present_clean();
        if bar.surface.device_generation != bar.surface_gen {
            bar.surface_gen = bar.surface.device_generation;
            bar.first_frame_presented = false;
            bar.present_gen = 0;
            bar.icons.clear();
            bar.tray_bitmaps.clear();
            bar.ime_icons.clear();
        }
        if present_ok {
            bar.first_frame_presented = true;
            bar.present_gen = bar.surface.device_generation;
        } else {
            bar.first_frame_presented = false;
            bar.present_gen = 0;
            bar.surface.needs_recover_redraw = false;
            bar.needs_render = true;
            bar.mica_wallpaper = None;
        }
        let vol_osd_active = self.vol_osd_until.map(|u| Instant::now() < u).unwrap_or(false);
        let _ = (is_dock, self.tray_hover.is_some());
        sync_overlay_clip_region_for_bar(bar, cfg, vol_osd_active);
        let want_dock_w = if is_dock && cfg.dock_auto_width && !self.in_dock_resize {
        if let Some(bar) = self.bars.get(idx) {
            let cap_x_now = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
            let cap_w_now = bar.bar_w as f32 / bar.scale;
            let bar_h_now = bar.bar_h as f32 / bar.scale;
            let side_pad = compute_dock_side_padding(cfg.dock_padding, cfg.dock_corner_radius, bar_h_now);
            let right_used = ((cap_x_now + cap_w_now) - right_reserve_for_apps).max(0.0);
            let apps_n = bar.entries.len();
            let apps_w = if apps_n == 0 {
                0.0
            } else {
                apps_n as f32 * cfg.icon_size.max(16.0)
                    + (apps_n - 1) as f32 * cfg.icon_gap.max(2.0)
            };
            let margin = if self.keep_native_preview {
                cfg.dock_margin.max(DOCK_SHADOW_PAD_LOG)
            } else {
                cfg.dock_margin
            };
            let available_width = (bar.layout_bounds.right - bar.layout_bounds.left) as f32 / bar.scale;
            let width_floor = if self.keep_native_preview { 1.0 } else { 320.0 };
            let max_w_log = (available_width - margin * 2.0).max(width_floor);
            let min_w_log = 320.0_f32.min(max_w_log);
            let want_w = (side_pad + lead_w + apps_w + 18.0 + right_used).clamp(min_w_log, max_w_log);
            if (want_w - cap_w_now).abs() >= 4.0 {
                Some(want_w)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };
    if let Some((bx, by, bw, bh, tl, tw)) = proxy_geom {
        let (al, ar) = proxy_apps_px.unwrap_or((84, (tl - 180).max(124)));
        if let Some(proxy) = &self.tray_proxy {
            proxy.update_bar_placement(
                proxy_bar_rc,
                self.cfg.bar_edge,
                proxy_chevron_rc,
                self.cfg.auto_hide,
            );
            for (ic, rc) in proxy_icon_rects {
                proxy.update_icon_rect(&ic, rc);
            }
            if self.last_proxy_geom != Some((bx, by, bw, bh, al, ar, tl, tw)) {
                let ext_attached = self.plugins.attached_drawing_rects().next().is_some();
                let below = self
                    .bars
                    .get(proxy_host_idx)
                    .map(|b| bar_bottom_visible_hwnd(b, &self.cfg))
                    .unwrap_or_default();
                proxy.sync_geometry(ext_attached, below, bx, by, bw, bh, al, ar, tl, tw);
                self.last_proxy_geom = Some((bx, by, bw, bh, al, ar, tl, tw));
                plugin_layout_changed = true;
                if !self.proxy_rebroadcast_after_geom {
                    let _ = proxy.rebroadcast_taskbar_created_once();
                    if proxy.is_startup_broadcast_done() {
                        self.proxy_rebroadcast_after_geom = true;
                    }
                }
            }
            if plugin_layout_changed {
                proxy.sync_plugin_clip();
            }
        }
    }

    if let Some(want_w) = want_dock_w {
        self.dock_auto_w_log.insert(idx, want_w);
        self.in_dock_resize = true;
        let cfg_clone = self.cfg.clone();
        self.reposition_bars_in_place(&cfg_clone);
        self.render_bar(idx);
        self.in_dock_resize = false;
    }
    }

    fn hit_test_overflow_nchittest(&self, hwnd: HWND, screen_x: i32, screen_y: i32) -> Option<LRESULT> {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return None;
        };
        if idx == self.tray_host_bar_idx().unwrap_or(0) {
            for rc in self.plugins.attached_drawing_rects() {
                if screen_x >= rc.left && screen_x < rc.right && screen_y >= rc.top && screen_y < rc.bottom {
                    return Some(LRESULT(HTTRANSPARENT as isize));
                }
            }
        }
        let bar = &self.bars[idx];
        let lx = (screen_x - bar.ov_x) as f32 / bar.scale;
        let ly = (screen_y - bar.ov_y) as f32 / bar.scale;
        let bar_h = bar.bar_h as f32 / bar.scale;
        let cap_x = (bar.bar_x - bar.ov_x) as f32 / bar.scale;
        let cap_w = bar.bar_w as f32 / bar.scale;
        let bar_top = (bar.bar_y - bar.ov_y) as f32 / bar.scale;

        if lx >= cap_x && lx <= cap_x + cap_w && ly >= bar_top && ly <= bar_top + bar_h {
            return Some(LRESULT(HTCLIENT as isize));
        }
        for slot in &bar.slots {
            if lx >= slot.hit_rect.left as f32
                && lx <= slot.hit_rect.right as f32
                && ly >= slot.hit_rect.top as f32
                && ly <= slot.hit_rect.bottom as f32
            {
                return Some(LRESULT(HTCLIENT as isize));
            }
        }
        Some(LRESULT(HTTRANSPARENT as isize))
    }

    fn handle_mouse_move(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        if self.open_flyouts.ctx && self.bars[idx].ctx_locked_cursor_x.is_some() {
            return;
        }
        if (self.bars[idx].drag_active || self.bars[idx].tray_drag_active)
            && !crate::native::is_primary_mouse_button_down()
        {
            self.handle_lbutton_up(hwnd, x_px, y_px);
            self.bars[idx].suppress_lbutton_up_until =
                Some(Instant::now() + Duration::from_millis(120));
            return;
        }
        if self.bars[idx].drag_from.is_some() || self.bars[idx].tray_drag_key.is_some() {
            let cur_scr = POINT {
                x: self.bars[idx].ov_x + x_px,
                y: self.bars[idx].ov_y + y_px,
            };
            self.bars[idx].last_drag_poll_pt = Some(cur_scr);
        }
        let (lx, ly, bar_h_log, is_dragging, drag_start, drag_grab_off, tray_drag_id, tray_drag_key, tray_drag_start, ov_x, ov_y) = {
            let b = &self.bars[idx];
            (
                x_px as f32 / b.scale,
                y_px as f32 / b.scale,
                b.bar_h as f32 / b.scale,
                b.drag_from,
                b.drag_start_pt,
                b.drag_grab_offset_x,
                b.tray_drag_id.clone(),
                b.tray_drag_key.clone(),
                b.tray_drag_start,
                b.ov_x,
                b.ov_y,
            )
        };

        unsafe {
            let mut tme = windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT>() as u32,
                dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut tme);
        }

        {
            let bar = &mut self.bars[idx];
            let log_h = bar.ov_h as f32 / bar.scale;
            let expand_downward = self.cfg.bar_edge == BarEdge::Top;
            let bar_top = if expand_downward { 0.0 } else { log_h - bar_h_log };
            let in_bar_band = if expand_downward {
                ly <= bar_top + bar_h_log + 2.0
            } else {
                ly >= bar_top - 2.0
            };
            bar.cursor_local = if in_bar_band || bar.hovered_slot.is_some() {
                Some((lx, ly))
            } else {
                None
            };
        }

        // Smooth promoted tray icon drag reorder & auto-open overflow panel for continuous 2D placement
        if let (Some(drag_id), Some(drag_key), Some(ts)) = (tray_drag_id, tray_drag_key, tray_drag_start) {
            self.validate_active_tray_drags(true);
            if self.bars[idx].tray_drag_key.is_none() {
                return;
            }
            let cur_scr_x = ov_x + x_px;
            let cur_scr_y = ov_y + y_px;
            let sc_eff = self.bars[idx].scale.max(1.0);
            let dx_dip = (cur_scr_x - ts.x) as f32 / sc_eff;
            let dy_dip = (cur_scr_y - ts.y) as f32 / sc_eff;
            if dx_dip.hypot(dy_dip) >= 8.0 || self.bars[idx].tray_drag_active {
                let (chev_rect, bar_anchor_y, bar_mon, bar_scale, bar_top_log) = {
                    let bar = &mut self.bars[idx];
                    bar.tray_drag_active = true;
                    bar.tray_drag_lift.set_target(1.0);
                    bar.tray_drag_lx =
                        clamp_outer_tray_drag_lx(lx, bar.tray_overflow_rect, &bar.tray_rects);
                    bar.tray_drag_ly = ly;
                    let log_h = bar.ov_h as f32 / bar.scale;
                    let bar_top_log = if self.cfg.bar_edge == BarEdge::Top {
                        0.0
                    } else {
                        log_h - bar_h_log
                    };
                    let ay = match self.cfg.bar_edge {
                        BarEdge::Top => bar.bar_y + bar.bar_h,
                        BarEdge::Bottom => bar.bar_y,
                    };
                    (
                        bar.tray_overflow_rect,
                        ay,
                        bar.mon.clone(),
                        bar.scale,
                        bar_top_log,
                    )
                };

                let chev_screen_rc = RECT {
                    left: ov_x + (chev_rect.x * bar_scale).round() as i32,
                    top: ov_y + (chev_rect.y * bar_scale).round() as i32,
                    right: ov_x + ((chev_rect.x + chev_rect.w) * bar_scale).round() as i32,
                    bottom: ov_y + ((chev_rect.y + chev_rect.h) * bar_scale).round() as i32,
                };
                let over_chevron = lx <= chev_rect.x + chev_rect.w + 2.0;
                let in_bar_vertical = match self.cfg.bar_edge {
                    BarEdge::Bottom => ly >= bar_top_log,
                    BarEdge::Top => ly <= bar_top_log + bar_h_log,
                };
                let in_outer_tray_reorder_zone = in_bar_vertical && !over_chevron;
                let pulled_off_bar = match self.cfg.bar_edge {
                    BarEdge::Bottom => ly < bar_top_log - 14.0,
                    BarEdge::Top => ly > bar_top_log + bar_h_log + 14.0,
                };
                let near_open_pop = !in_outer_tray_reorder_zone
                    && self
                        .tray_overflow
                        .as_ref()
                        .is_some_and(|p| p.visible && p.is_point_in_or_near(cur_scr_x, cur_scr_y, 6.0));
                let want_overflow = !in_outer_tray_reorder_zone && (over_chevron || pulled_off_bar || near_open_pop);
                let mut in_overflow_pop = false;
                let mut keep_overflow_open = want_overflow;
                let over_list = if want_overflow {
                    Some(self.overflow_list_for_bar(idx))
                } else {
                    None
                };
                if let Some(pop) = &mut self.tray_overflow {
                    if in_outer_tray_reorder_zone {
                        if pop.visible && pop.is_active_incoming_drag_for(&drag_key) {
                            pop.finish_incoming_drag(false);
                        }
                        in_overflow_pop = false;
                        keep_overflow_open = false;
                    } else {
                        if want_overflow && !pop.is_active_incoming_drag_for(&drag_key) {
                            if let Some(dragged_entry) = self.tray_promoted.iter().find(|e| e.key == drag_key).cloned() {
                                pop.bind_ptr();
                                let over_slice = over_list.as_deref().unwrap_or(&self.tray_overflow_list);
                                let anchor_x = ov_x + ((chev_rect.x + chev_rect.w * 0.5) * bar_scale) as i32;
                                pop.owner_bar_idx = Some(idx);
                                pop.open_for_incoming_drag(
                                    over_slice,
                                    dragged_entry,
                                    anchor_x,
                                    bar_anchor_y,
                                    &bar_mon,
                                    &self.cfg,
                                );
                            }
                        }
                        if pop.visible {
                            match pop.update_incoming_drag(cur_scr_x, cur_scr_y, chev_screen_rc) {
                                crate::taskbar::tray::IncomingDragZone::InsidePanel => {
                                    in_overflow_pop = true;
                                    keep_overflow_open = true;
                                }
                                crate::taskbar::tray::IncomingDragZone::BridgeOrChevron => {
                                    in_overflow_pop = false;
                                    keep_overflow_open = true;
                                }
                                crate::taskbar::tray::IncomingDragZone::Outside => {
                                    in_overflow_pop = false;
                                    if !pulled_off_bar && !over_chevron {
                                        keep_overflow_open = false;
                                        pop.finish_incoming_drag(false);
                                    }
                                }
                            }
                        }
                    }
                }

                let bar = &mut self.bars[idx];
                bar.tray_drag_in_overflow_popup = in_overflow_pop;
                bar.tray_drag_over_overflow = in_overflow_pop || keep_overflow_open;

                if !bar.tray_drag_over_overflow {
                    if let Some(mut cur_vis) = bar.tray_rects.iter().position(|(_, ic)| ic.key == drag_key) {
                        let drag_x = bar.tray_drag_lx;
                        let mut swapped_now = false;
                        loop {
                            let mut swap_to: Option<usize> = None;
                            if cur_vis > 0 {
                                if let Some((pr, _)) = bar.tray_rects.get(cur_vis - 1) {
                                    if drag_x < pr.x + pr.w * 0.5 {
                                        swap_to = Some(cur_vis - 1);
                                    }
                                }
                            }
                            if swap_to.is_none() && cur_vis + 1 < bar.tray_rects.len() {
                                if let Some((nr, _)) = bar.tray_rects.get(cur_vis + 1) {
                                    if drag_x > nr.x + nr.w * 0.5 {
                                        swap_to = Some(cur_vis + 1);
                                    }
                                }
                            }
                            let Some(ti) = swap_to else {
                                break;
                            };
                            let target_key = bar.tray_rects[ti].1.key.clone();
                            let (Some(p_cur), Some(p_ti)) = (
                                self.tray_promoted.iter().position(|ic| ic.key == drag_key),
                                self.tray_promoted.iter().position(|ic| ic.key == target_key),
                            ) else {
                                break;
                            };
                            let from_cx = bar.tray_rects[cur_vis].0.x + bar.tray_rects[cur_vis].0.w * 0.5;
                            let to_cx = bar.tray_rects[ti].0.x + bar.tray_rects[ti].0.w * 0.5;
                            self.tray_promoted.swap(p_cur, p_ti);
                            swap_tray_rect_entries(&mut bar.tray_rects, cur_vis, ti);
                            while bar.tray_x_offsets.len() <= p_cur.max(p_ti) {
                                bar.tray_x_offsets.push(Spring::new(0.0, 0.16, 0.10));
                            }
                            bar.tray_x_offsets.swap(p_cur, p_ti);
                            bar.tray_x_offsets[p_cur].value += to_cx - from_cx;
                            bar.tray_x_offsets[p_cur].target = 0.0;
                            bar.tray_drag_swapped = true;
                            swapped_now = true;
                            cur_vis = ti;
                        }
                        if swapped_now {
                            let new_order: Vec<String> = self
                                .tray_promoted
                                .iter()
                                .chain(self.tray_overflow_list.iter())
                                .map(|e| e.stable_id.clone())
                                .collect();
                            self.pending_cmds.push(BarCommand::TrayOrderChanged(new_order));
                        }
                    } else {
                        bar.tray_drag_id = None;
                        bar.tray_drag_key = None;
                        bar.tray_drag_start = None;
                        bar.tray_drag_active = false;
                        bar.tray_drag_swapped = false;
                        bar.tray_drag_lift.snap(0.0);
                        bar.tray_drag_lift.set_target(0.0);
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                    }
                }
                let _ = drag_id;
                bar.needs_render = true;
            }
        }

        // Smooth FULL-SPAN app icon drag reorder (pinned + running unified across entire bar)
        let mut did_app_drag = false;
        if let (Some(mut cur_i), Some(start_pt)) = (is_dragging, drag_start) {
            let sc_eff = self.bars[idx].scale.max(1.0);
            let dx_dip = ((ov_x + x_px) - start_pt.x) as f32 / sc_eff;
            let dy_dip = ((ov_y + y_px) - start_pt.y) as f32 / sc_eff;
            if dx_dip.abs() >= 8.0 || dx_dip.hypot(dy_dip) >= 12.0 || self.bars[idx].drag_active {
                did_app_drag = true;
                self.hover_thumb_since = None;
                if let Some(th) = &mut self.thumbnails {
                    th.hide();
                }

                {
                    let bar = &mut self.bars[idx];
                    bar.drag_active = true;
                    bar.drag_lift.set_target(1.0);
                    if cur_i < bar.entries.len() && cur_i < bar.slots.len() && !bar.entries.is_empty() {
                        let min_x = bar.slots.first().map(|s| s.center_x - 18.0).unwrap_or(lx);
                        let max_x = bar.slots.last().map(|s| s.center_x + 18.0).unwrap_or(lx);
                        let drag_lx = (lx - drag_grab_off).clamp(min_x, max_x);
                        bar.drag_cursor_lx = drag_lx;
                        bar.drag_visual_x.set_target(bar.drag_cursor_lx);

                        let last_idx = bar.slots.len().saturating_sub(1);
                        loop {
                            let mut to_opt: Option<usize> = None;
                            if cur_i > 0 {
                                if let Some(prev_s) = bar.slots.get(cur_i - 1) {
                                    if drag_lx < prev_s.center_x {
                                        to_opt = Some(cur_i - 1);
                                    }
                                }
                            }
                            if to_opt.is_none() && cur_i < last_idx {
                                if let Some(next_s) = bar.slots.get(cur_i + 1) {
                                    if drag_lx > next_s.center_x {
                                        to_opt = Some(cur_i + 1);
                                    }
                                }
                            }
                            let Some(to_i) = to_opt else {
                                break;
                            };
                            let from_cx = bar.slots[cur_i].center_x;
                            let to_cx = bar.slots[to_i].center_x;
                            bar.entries.swap(cur_i, to_i);
                            bar.slots.swap(cur_i, to_i);
                            bar.slots[cur_i].center_x = from_cx;
                            bar.slots[to_i].center_x = to_cx;
                            bar.anim.swap_slots(cur_i, to_i);
                            bar.anim.nudge_x(cur_i, to_cx - from_cx);
                            cur_i = to_i;
                            bar.drag_from = Some(cur_i);
                        }
                    }
                    bar.needs_render = true;
                }
            }
        }

        let any_flyout_open = self.any_flyout_blocks_thumbnails();
        let bar = &mut self.bars[idx];
        let mut new_slot = None;
        if !did_app_drag && !bar.tray_drag_active {
            for (i, slot) in bar.slots.iter().enumerate() {
                if lx >= slot.hit_rect.left as f32
                    && lx <= slot.hit_rect.right as f32
                    && ly >= slot.hit_rect.top as f32
                    && ly <= slot.hit_rect.bottom as f32
                {
                    new_slot = Some(i);
                    break;
                }
            }
        }

        let new_ctrl = if did_app_drag || bar.tray_drag_active || new_slot.is_some() {
            None
        } else if bar.start_rect.contains(lx, ly) {
            Some(BarControlKind::Start)
        } else if bar.search_rect.w > 0.0 && bar.search_rect.contains(lx, ly) {
            Some(BarControlKind::Search)
        } else if bar.task_view_rect.w > 0.0 && bar.task_view_rect.contains(lx, ly) {
            Some(BarControlKind::TaskView)
        } else if bar.app_overflow_rect.w > 0.0 && bar.app_overflow_rect.contains(lx, ly) {
            Some(BarControlKind::AppOverflow)
        } else if bar.tray_overflow_rect.w > 0.0 && bar.tray_overflow_rect.contains(lx, ly) {
            Some(BarControlKind::TrayOverflow)
        } else if bar.sys_monitor_rect.w > 0.0 && bar.sys_monitor_rect.contains(lx, ly) {
            Some(BarControlKind::SysMonitor)
        } else if bar.ime_mode_rect.w > 0.0 && bar.ime_mode_rect.contains(lx, ly) {
            Some(BarControlKind::ImeMode)
        } else if bar.ime_brand_rect.w > 0.0 && bar.ime_brand_rect.contains(lx, ly) {
            Some(BarControlKind::ImeBrand)
        } else if bar.qs_capsule_rect.w > 0.0 && bar.qs_capsule_rect.contains(lx, ly) {
            Some(BarControlKind::QuickSettings)
        } else if bar.clock_rect.w > 0.0 && bar.clock_rect.contains(lx, ly) {
            Some(BarControlKind::Clock)
        } else if bar.notif_rect.w > 0.0 && bar.notif_rect.contains(lx, ly) {
            Some(BarControlKind::Notifications)
        } else if bar.show_desktop_rect.w > 0.0 && bar.show_desktop_rect.contains(lx, ly) {
            Some(BarControlKind::ShowDesktop)
        } else if let Some(ti) = bar.tray_rects.iter().position(|(r, _)| r.contains(lx, ly)) {
            Some(BarControlKind::TrayItem(ti))
        } else {
            None
        };

        let slot_changed = bar.hovered_slot != new_slot;
        let ctrl_changed = bar.hovered_control != new_ctrl;
        bar.hovered_slot = new_slot;
        bar.hovered_control = new_ctrl;
        let tray_press_or_drag = bar.tray_drag_key.is_some() || bar.tray_drag_active;
        let hovered_tray_key = if let Some(BarControlKind::TrayItem(ti)) = new_ctrl {
            bar.tray_rects.get(ti).map(|(_, ic)| ic.key.as_str())
        } else {
            None
        };
        let suppress_hover = any_flyout_open
            || should_suppress_tray_hover(
                self.suppressed_tray_hover_key.as_deref(),
                hovered_tray_key,
                tray_press_or_drag,
            );
        let clear_suppressed_hover = !tray_press_or_drag
            && self
                .suppressed_tray_hover_key
                .as_deref()
                .is_some_and(|k| Some(k) != hovered_tray_key);
        let next_tray_hover = if !suppress_hover {
            if let Some(BarControlKind::TrayItem(ti)) = new_ctrl {
                bar.tray_rects.get(ti).map(|(r, ic)| {
                    let rc = Self::bar_tray_icon_screen_rect(bar, *r);
                    (
                        ic.clone(),
                        rc,
                        bar.mon.bounds,
                        bar.scale,
                        self.cfg.bar_edge != BarEdge::Top,
                        false,
                    )
                })
            } else {
                None
            }
        } else {
            None
        };
        if slot_changed || ctrl_changed || bar.cursor_local.is_some() {
            bar.needs_render = true;
        }
        if clear_suppressed_hover {
            self.suppressed_tray_hover_key = None;
        }
        if let Some(next_h) = next_tray_hover {
            self.update_tray_hover(Some(next_h));
        } else if self.tray_hover.as_ref().is_some_and(|h| !h.from_overflow) {
            self.update_tray_hover(None);
        }

        if !did_app_drag {
            let now = Instant::now();
            let cur_screen_pt = POINT {
                x: ov_x + x_px,
                y: ov_y + y_px,
            };
            if self.any_flyout_blocks_thumbnails() {
                self.hide_thumbnails_immediately();
            } else if self.thumbnails.as_ref().is_some_and(|t| t.visible) {
                let is_source_slot = new_slot.is_some_and(|si| {
                    self.thumb_source_bar == Some(idx)
                        && self.bars[idx]
                            .entries
                            .get(si)
                            .map(|e| &e.key)
                            == self.thumb_source_key.as_ref()
                });
                if is_source_slot {
                    self.thumb_grace_until = None;
                    self.thumb_neighbor_dwell = None;
                    self.thumb_aim_anchor = Some(cur_screen_pt);
                    self.thumb_aim_until = Some(now + Duration::from_millis(420));
                    if let Some(rc) = self.thumbnails.as_ref().and_then(|t| t.screen_rect()) {
                        self.thumb_aim_last_dist = Some(vertical_dist_to_rect_edge(
                            cur_screen_pt,
                            rc,
                            self.cfg.bar_edge != BarEdge::Top,
                        ));
                    }
                    if let Some(si) = new_slot {
                        if let Some(slot) = self.bars[idx].slots.get(si) {
                            self.thumb_locked_cursor_x = Some(lx.clamp(
                                slot.center_x - slot.size * 0.5,
                                slot.center_x + slot.size * 0.5,
                            ));
                        }
                    }
                } else {
                    let toward_up = self.cfg.bar_edge != BarEdge::Top;
                    let th_rc = self.thumbnails.as_ref().and_then(|t| t.screen_rect());
                    let in_corridor = th_rc
                        .zip(self.thumb_aim_anchor)
                        .is_some_and(|(rc, anchor)| {
                            self.thumb_aim_until.is_some_and(|u| now <= u)
                                && point_in_vertical_aim_corridor(
                                    cur_screen_pt,
                                    anchor,
                                    rc,
                                    toward_up,
                                    14,
                                )
                        });
                    if in_corridor {
                        if let Some(rc) = th_rc {
                            let dist = vertical_dist_to_rect_edge(cur_screen_pt, rc, toward_up);
                            if self
                                .thumb_aim_last_dist
                                .is_some_and(|prev| dist + 2 <= prev)
                            {
                                self.thumb_aim_until = Some(now + Duration::from_millis(320));
                                self.thumb_aim_last_dist = Some(dist);
                            }
                        }
                        if let Some(si) = new_slot {
                            let same_dwell = self
                                .thumb_neighbor_dwell
                                .is_some_and(|(b, s, _)| b == idx && s == si);
                            if !same_dwell {
                                self.thumb_neighbor_dwell = Some((idx, si, now));
                            }
                        } else {
                            self.thumb_neighbor_dwell = None;
                            self.thumb_grace_until = Some(now + Duration::from_millis(260));
                        }
                    } else if slot_changed {
                        self.thumb_aim_anchor = None;
                        self.thumb_aim_until = None;
                        self.thumb_aim_last_dist = None;
                        self.thumb_neighbor_dwell = None;
                        self.thumb_locked_cursor_x = None;
                        if let Some(si) = new_slot {
                            self.thumb_grace_until = None;
                            let can_preview = self.cfg.show_thumbnails
                                && self.bars[idx]
                                    .entries
                                    .get(si)
                                    .is_some_and(|e| !e.windows.is_empty());
                            if !can_preview {
                                self.hide_thumbnails_immediately();
                            } else {
                                self.hover_thumb_since = None;
                                self.show_thumbnail_for_slot(idx, si);
                            }
                        } else {
                            self.hover_thumb_since = None;
                            self.thumb_grace_until = Some(now + Duration::from_millis(260));
                        }
                    }
                }
            } else if slot_changed {
                if let Some(si) = new_slot {
                    self.thumb_grace_until = None;
                    let can_preview = self.cfg.show_thumbnails
                        && self.bars[idx]
                            .entries
                            .get(si)
                            .is_some_and(|e| !e.windows.is_empty());
                    if !can_preview {
                        self.hide_thumbnails_immediately();
                    } else {
                        self.hover_thumb_since = Some((idx, si, now));
                    }
                } else {
                    self.hover_thumb_since = None;
                }
            }
        }

        self.sync_interact_timer();
        self.wake_vsync();
    }

    fn handle_mouse_leave(&mut self, hwnd: HWND) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let bar = &mut self.bars[idx];
        if bar.drag_from.is_some() || bar.tray_drag_id.is_some() {
            return;
        }
        if self.open_flyouts.ctx && bar.ctx_locked_cursor_x.is_some() {
            bar.pressed_slot = None;
            bar.hovered_control = None;
            return;
        }
        bar.cursor_local = None;
        bar.hovered_slot = None;
        bar.pressed_slot = None;
        bar.hovered_control = None;
        bar.needs_render = true;
        self.suppressed_tray_hover_key = None;
        if self.tray_hover.as_ref().is_some_and(|h| !h.from_overflow) {
            self.update_tray_hover(None);
        }
        self.wake_vsync();

        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let in_thumb = self
            .thumbnails
            .as_ref()
            .map(|t| t.contains_or_near_screen_pt(pt, 14))
            .unwrap_or(false);
        self.hover_thumb_since = None;
        self.thumb_neighbor_dwell = None;
        if !in_thumb && self.thumbnails.as_ref().map(|t| t.visible).unwrap_or(false) {
            let now = Instant::now();
            let toward_up = self.cfg.bar_edge != BarEdge::Top;
            let in_corridor = self
                .thumbnails
                .as_ref()
                .and_then(|t| t.screen_rect())
                .zip(self.thumb_aim_anchor)
                .is_some_and(|(rc, anchor)| {
                    self.thumb_aim_until.is_some_and(|u| now <= u)
                        && point_in_vertical_aim_corridor(pt, anchor, rc, toward_up, 14)
                });
            let grace_ms = if in_corridor { 340 } else { 260 };
            self.thumb_grace_until = Some(now + Duration::from_millis(grace_ms));
        }
    }

    fn handle_capture_changed(&mut self, hwnd: HWND) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            self.fg_before_bar_click = None;
            return;
        };
        let bar = &mut self.bars[idx];
        let restore_app_order = bar.drag_active;
        if bar.drag_active || bar.tray_drag_active {
            self.fg_before_bar_click = None;
        }
        bar.pressed_slot = None;
        if bar.drag_from.is_some() || bar.tray_drag_id.is_some() || bar.drag_active || bar.tray_drag_active {
            bar.drag_from = None;
            bar.drag_start_pt = None;
            bar.drag_active = false;
            bar.drag_lift.snap(0.0);
            bar.tray_drag_id = None;
            bar.tray_drag_key = None;
            bar.tray_drag_start = None;
            bar.tray_drag_active = false;
            bar.tray_drag_swapped = false;
            bar.tray_drag_over_overflow = false;
            bar.tray_drag_in_overflow_popup = false;
            bar.tray_drag_lift.snap(0.0);
            bar.last_drag_poll_pt = None;
            bar.pre_drag_btn_up_since = None;
            bar.needs_render = true;
            if let Some(pop) = &mut self.tray_overflow {
                pop.finish_incoming_drag(false);
            }
            if restore_app_order {
                self.refresh_entries();
            }
            self.wake_vsync();
        }
    }

    fn handle_lbutton_dblclk(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let hit_tray = {
            let bar = &self.bars[idx];
            let lx = x_px as f32 / bar.scale;
            let ly = y_px as f32 / bar.scale;
            bar.tray_rects
                .iter()
                .find(|(r, _)| r.contains(lx, ly))
                .map(|(r, ic)| {
                    let icon_rc = RECT {
                        left: bar.ov_x + (r.x * bar.scale).round() as i32,
                        top: bar.ov_y + (r.y * bar.scale).round() as i32,
                        right: bar.ov_x + ((r.x + r.w) * bar.scale).round() as i32,
                        bottom: bar.ov_y + ((r.y + r.h) * bar.scale).round() as i32,
                    };
                    let forward_pt = POINT {
                        x: (icon_rc.left + icon_rc.right) / 2,
                        y: (icon_rc.top + icon_rc.bottom) / 2,
                    };
                    (ic.clone(), icon_rc, forward_pt)
                })
        };
        if let Some((ic, icon_rc, forward_pt)) = hit_tray {
            self.suppressed_tray_hover_key = Some(ic.key.clone());
            self.clear_tray_hover_immediately();
            self.last_tray_click = None;
            {
                let bar = &mut self.bars[idx];
                bar.tray_drag_id = None;
                bar.tray_drag_key = None;
                bar.tray_drag_start = None;
                bar.tray_drag_active = false;
                bar.tray_drag_swapped = false;
                bar.tray_drag_over_overflow = false;
                bar.tray_drag_in_overflow_popup = false;
                bar.tray_drag_lift.snap(0.0);
                bar.suppress_lbutton_up_until = Some(Instant::now() + Duration::from_millis(300));
                bar.hovered_control = None;
            }
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(proxy) = &self.tray_proxy {
                proxy.update_icon_rect(&ic, icon_rc);
                proxy.forward_mouse(&ic, WM_LBUTTONDBLCLK, forward_pt);
            }
            self.close_all_open_flyouts();
            self.render_bar(idx);
            return;
        }
        self.handle_lbutton_down(hwnd, x_px, y_px);
    }

    fn handle_lbutton_down(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        self.hide_thumbnails_immediately();
        if self.open_flyouts.ctx {
            self.pending_cmds.push(BarCommand::CloseAllFlyouts);
        }
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let (lx, ly, scr_pt) = {
            let bar = &self.bars[idx];
            let lx = x_px as f32 / bar.scale;
            let ly = y_px as f32 / bar.scale;
            let scr_pt = POINT {
                x: bar.ov_x + x_px,
                y: bar.ov_y + y_px,
            };
            (lx, ly, scr_pt)
        };
        let region = self.classify_click_activation_region(&self.bars[idx], lx, ly);
        let on_tray_overflow_btn = self.bars[idx].tray_overflow_rect.w > 0.0
            && self.bars[idx].tray_overflow_rect.contains(lx, ly);
        if region == BarClickActivationRegion::Blank
            || region == BarClickActivationRegion::FlyoutButton
            || (self.bars[idx].fullscreen_summoned_for.is_some()
                && !matches!(
                    region,
                    BarClickActivationRegion::ShowDesktop
                        | BarClickActivationRegion::AppSlot
                        | BarClickActivationRegion::TrayIcon
                ))
        {
            self.extend_fullscreen_transition_grace(Duration::from_millis(350));
            if !self.is_bar_chrome_hwnd(unsafe { GetForegroundWindow() }) {
                if on_tray_overflow_btn {
                    unsafe {
                        let _ = SetForegroundWindow(hwnd);
                    }
                    self.ensure_host_overlay_below_anchor();
                } else {
                    let _ = self.activate_bar_overlay(hwnd);
                }
            }
        }
        let hit_tray_item = self.bars[idx]
            .tray_rects
            .iter()
            .find(|(r, _)| r.contains(lx, ly))
            .map(|(_, ic)| (ic.stable_id.clone(), ic.key.clone()));
        if let Some((sid, key)) = hit_tray_item {
            self.clear_tray_hover_immediately();
            let bar = &mut self.bars[idx];
            bar.tray_drag_id = Some(sid);
            bar.tray_drag_key = Some(key);
            bar.tray_drag_start = Some(scr_pt);
            bar.tray_drag_active = false;
            bar.tray_drag_swapped = false;
            bar.tray_drag_lx = lx;
            bar.tray_drag_ly = ly;
            bar.tray_drag_over_overflow = false;
            bar.tray_drag_in_overflow_popup = false;
            bar.tray_drag_lift.snap(0.0);
            bar.last_drag_poll_pt = Some(scr_pt);
            bar.pre_drag_btn_up_since = None;
            bar.suppress_lbutton_up_until = None;
            unsafe {
                SetCapture(hwnd);
            }
            self.wake_vsync();
            return;
        }
        let bar = &mut self.bars[idx];
        for (i, slot) in bar.slots.iter().enumerate() {
            if lx >= slot.hit_rect.left as f32
                && lx <= slot.hit_rect.right as f32
                && ly >= slot.hit_rect.top as f32
                && ly <= slot.hit_rect.bottom as f32
            {
                bar.pressed_slot = Some(i);
                bar.drag_from = Some(i);
                bar.drag_start_pt = Some(scr_pt);
                bar.drag_active = false;
                bar.drag_grab_offset_x = lx - slot.center_x;
                bar.drag_cursor_lx = slot.center_x;
                bar.drag_lift.snap(0.0);
                bar.drag_visual_x.snap(slot.center_x);
                bar.last_drag_poll_pt = Some(scr_pt);
                bar.pre_drag_btn_up_since = None;
                bar.suppress_lbutton_up_until = None;
                bar.needs_render = true;
                unsafe {
                    SetCapture(hwnd);
                }
                self.wake_vsync();
                return;
            }
        }
    }

    fn handle_lbutton_up(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let click_prev_fg = self.fg_before_bar_click.take();
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let (
            lx,
            ly,
            _screen_pt,
            anchor_y,
            app_drag_from,
            app_drag_start_idx,
            app_drag_active,
            app_drag_vx,
            tray_drag_id,
            tray_drag_key,
            tray_start,
            tray_active,
            tray_swapped,
            tray_over_overflow,
            tray_in_popup,
            tray_drag_lx,
        ) = {
            let b = &mut self.bars[idx];
            let af = b.drag_from.take();
            let app_start = b.pressed_slot.take();
            let aa = b.drag_active;
            let avx = b.drag_visual_x.value;
            b.drag_start_pt = None;
            b.drag_active = false;
            b.drag_lift.snap(0.0);

            let tid = b.tray_drag_id.take();
            let tkey = b.tray_drag_key.take();
            let ts = b.tray_drag_start.take();
            let ta = b.tray_drag_active;
            let tsw = b.tray_drag_swapped;
            let too = b.tray_drag_over_overflow;
            let tipop = b.tray_drag_in_overflow_popup;
            let tlx = b.tray_drag_lx;
            b.tray_drag_active = false;
            b.tray_drag_swapped = false;
            b.tray_drag_over_overflow = false;
            b.tray_drag_in_overflow_popup = false;
            b.tray_drag_lift.snap(0.0);

            let lx = x_px as f32 / b.scale;
            let ly = y_px as f32 / b.scale;
            let ay = match self.cfg.bar_edge {
                BarEdge::Top => b.bar_y + b.bar_h,
                BarEdge::Bottom => b.bar_y,
            };
            let pt = POINT {
                x: b.ov_x + x_px,
                y: b.ov_y + y_px,
            };
            (lx, ly, pt, ay, af, app_start, aa, avx, tid, tkey, ts, ta, tsw, too, tipop, tlx)
        };

        if app_drag_from.is_some() || tray_drag_id.is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }

        let clicked_tray_key = tray_drag_key.clone();

        // Finish tray drag-out demote onto ^ chevron / into overflow popup grid, or spring settle in place
        if let (Some(drag_id), Some(drag_key), Some(ts)) = (tray_drag_id, tray_drag_key, tray_start) {
            let popup_active = self
                .tray_overflow
                .as_ref()
                .is_some_and(|p| p.is_active_incoming_drag_for(&drag_key));
            let still_valid = ((tray_in_popup || tray_over_overflow) && popup_active)
                || self.bars[idx]
                    .tray_rects
                    .iter()
                    .any(|(_, ic)| ic.key == drag_key);
            if !still_valid {
                if let Some(pop) = &mut self.tray_overflow {
                    pop.finish_incoming_drag(false);
                }
                self.bars[idx].needs_render = true;
                self.wake_vsync();
                return;
            }
            let (_, over_chev_or_up) = {
                let bar = &self.bars[idx];
                let _ = ts;
                let log_h = bar.ov_h as f32 / bar.scale;
                let bar_h_log = bar.bar_h as f32 / bar.scale;
                let bar_top_log = if self.cfg.bar_edge == BarEdge::Top {
                    0.0
                } else {
                    log_h - bar_h_log
                };
                let pulled_off = match self.cfg.bar_edge {
                    BarEdge::Bottom => ly < bar_top_log - 14.0,
                    BarEdge::Top => ly > bar_top_log + bar_h_log + 14.0,
                };
                let over_overflow = ((tray_in_popup || tray_over_overflow) && popup_active)
                    || lx <= bar.tray_overflow_rect.x + bar.tray_overflow_rect.w + 2.0
                    || pulled_off;
                (0.0f32, over_overflow)
            };
            if tray_active && over_chev_or_up {
                let overflow_order = self
                    .tray_overflow
                    .as_mut()
                    .and_then(|pop| pop.finish_incoming_drag(true));
                if let Some(over_items) = overflow_order {
                    let tray_order = assemble_deduped_tray_order(
                        &self.tray_promoted,
                        &over_items,
                        Some(drag_key.as_str()),
                    );
                    self.pending_cmds.push(BarCommand::DemoteTrayIconWithOrder {
                        id: drag_id,
                        tray_order,
                    });
                } else {
                    self.pending_cmds.push(BarCommand::DemoteTrayIcon(drag_id));
                }
                self.bars[idx].needs_render = true;
                self.wake_vsync();
                return;
            }
            if let Some(pop) = &mut self.tray_overflow {
                pop.finish_incoming_drag(false);
            }
            if tray_active {
                let bar = &mut self.bars[idx];
                if let Some(ti) = bar.tray_rects.iter().position(|(_, ic)| ic.key == drag_key) {
                    if let (Some((tr, _)), Some(p_idx)) = (
                        bar.tray_rects.get(ti),
                        self.tray_promoted.iter().position(|ic| ic.key == drag_key),
                    ) {
                        if let Some(sp) = bar.tray_x_offsets.get_mut(p_idx) {
                            let slot_cx = tr.x + tr.w * 0.5;
                            sp.value += tray_drag_lx - slot_cx;
                            sp.target = 0.0;
                        }
                    }
                }
                bar.needs_render = true;
                self.wake_vsync();
                return;
            }
            if tray_swapped {
                self.bars[idx].needs_render = true;
                self.wake_vsync();
                return;
            }
        }

        if app_drag_active {
            if let Some(fi) = app_drag_from {
                let bar = &mut self.bars[idx];
                if let Some(slot) = bar.slots.get(fi) {
                    let delta = app_drag_vx - slot.center_x;
                    bar.anim.nudge_x(fi, delta);
                }
                bar.needs_render = true;
                if let Some(start) = app_drag_start_idx.filter(|&start| start != fi) {
                    let after_anchor = start < fi;
                    let left = fi.checked_sub(1).and_then(|i| bar.entries.get(i));
                    let right = bar.entries.get(fi + 1);
                    let (anchor, fallback) = if after_anchor { (left, right) } else { (right, left) };
                    if let (Some(entry), Some(anchor)) = (bar.entries.get(fi), anchor) {
                        let movement = crate::config::AppOrderMove {
                            key: entry.key.clone(),
                            anchor: anchor.key.clone(),
                            fallback_anchor: fallback.map(|entry| entry.key.clone()),
                            after_anchor,
                        };
                        self.cfg.app_order_moves.push(movement.clone());
                        self.pending_cmds.push(BarCommand::AppOrderChanged(movement));
                    }
                }
                self.refresh_entries();
                self.wake_vsync();
            }
            return;
        }

        let bar = &self.bars[idx];
        if bar.start_rect.contains(lx, ly) {
            if self.cfg.custom_start_menu {
                self.pending_cmds.push(BarCommand::ToggleStart(POINT {
                    x: bar.ov_x + ((bar.start_rect.x + bar.start_rect.w * 0.5) * bar.scale) as i32,
                    y: anchor_y,
                }));
            } else {
                self.close_all_open_flyouts();
                trigger_native_start_menu();
            }
            return;
        }
        if bar.search_rect.w > 0.0 && bar.search_rect.contains(lx, ly) {
            if self.cfg.custom_search {
                let sx = bar.ov_x + ((bar.search_rect.x + bar.search_rect.w * 0.5) * bar.scale) as i32;
                self.pending_cmds.push(BarCommand::ToggleSearch(POINT { x: sx, y: anchor_y }));
            } else {
                self.close_all_open_flyouts();
                crate::native::trigger_native_search();
            }
            return;
        }
        if bar.task_view_rect.w > 0.0 && bar.task_view_rect.contains(lx, ly) {
            let mon = bar.mon.clone();
            self.close_all_open_flyouts();
            self.pending_cmds.push(BarCommand::OpenTaskView(mon));
            return;
        }
        if bar.sys_monitor_rect.w > 0.0 && bar.sys_monitor_rect.contains(lx, ly) {
            self.close_all_open_flyouts();
            self.pending_cmds.push(BarCommand::OpenTaskManager);
            return;
        }
        if bar.ime_mode_rect.w > 0.0 && bar.ime_mode_rect.contains(lx, ly) {
            let is_top = self.cfg.bar_edge == BarEdge::Top;
            let icon_rc = RECT {
                left: bar.ov_x + (bar.ime_mode_rect.x * bar.scale).round() as i32,
                top: bar.ov_y + (bar.ime_mode_rect.y * bar.scale).round() as i32,
                right: bar.ov_x + ((bar.ime_mode_rect.x + bar.ime_mode_rect.w) * bar.scale).round() as i32,
                bottom: bar.ov_y + ((bar.ime_mode_rect.y + bar.ime_mode_rect.h) * bar.scale).round() as i32,
            };
            let pt = POINT {
                x: (icon_rc.left + icon_rc.right) / 2,
                y: if is_top { bar.bar_y + bar.bar_h + 4 } else { bar.bar_y - 4 },
            };
            let prev_external = self.last_external_fg_hwnd();
            let extra_tid = prev_external
                .map(|h| unsafe { GetWindowThreadProcessId(h, None) })
                .unwrap_or(0);
            self.close_all_open_flyouts();
            let cur_fg = unsafe { GetForegroundWindow() };
            if self.is_bar_chrome_hwnd(cur_fg) {
                if let Some(ext) = prev_external {
                    if unsafe { IsWindow(ext).as_bool() && IsWindowVisible(ext).as_bool() } {
                        unsafe {
                            let _ = SetForegroundWindow(ext);
                        }
                    }
                }
            }
            request_ime_toggle_async(icon_rc, pt, prev_external, extra_tid);
            let cursor_still_inside = {
                let mut cur = POINT::default();
                if unsafe { GetCursorPos(&mut cur).is_ok() } {
                    let bar = &self.bars[idx];
                    let clx = (cur.x - bar.ov_x) as f32 / bar.scale.max(1.0);
                    let cly = (cur.y - bar.ov_y) as f32 / bar.scale.max(1.0);
                    bar.ime_mode_rect.w > 0.0 && bar.ime_mode_rect.contains(clx, cly)
                } else {
                    true
                }
            };
            self.bars[idx].hovered_control = hovered_control_after_ime_mode_click(
                cursor_still_inside,
                self.ime_status.has_mode_button,
            );
            self.render_all();
            return;
        }
        if bar.ime_brand_rect.w > 0.0 && bar.ime_brand_rect.contains(lx, ly) {
            let is_top = self.cfg.bar_edge == BarEdge::Top;
            let pt = POINT {
                x: bar.ov_x + (bar.ime_brand_rect.x * bar.scale).round() as i32,
                y: if is_top { bar.bar_y + bar.bar_h + 4 } else { bar.bar_y - 4 },
            };
            self.close_all_open_flyouts();
            self.bars[idx].hovered_control = None;
            self.render_bar(idx);
            if let Some(req) = self.build_ime_menu_request(pt, !is_top) {
                self.pending_cmds.push(BarCommand::ShowContextMenu(req));
            } else {
                cycle_input_method_win_space();
                request_ime_refresh_async(self.last_external_fg_hwnd());
            }
            return;
        }
        if bar.qs_capsule_rect.w > 0.0 && bar.qs_capsule_rect.contains(lx, ly) {
            self.pending_cmds.push(BarCommand::ToggleQuickSettings(POINT {
                x: bar.mon.bounds.right,
                y: anchor_y,
            }));
            return;
        }
        if bar.clock_rect.w > 0.0 && bar.clock_rect.contains(lx, ly) {
            self.pending_cmds.push(BarCommand::ToggleCalendar(POINT {
                x: bar.mon.bounds.right,
                y: anchor_y,
            }));
            return;
        }
        if bar.notif_rect.w > 0.0 && bar.notif_rect.contains(lx, ly) {
            self.pending_cmds.push(BarCommand::ToggleNotifications(POINT {
                x: bar.mon.bounds.right,
                y: anchor_y,
            }));
            return;
        }
        if bar.show_desktop_rect.w > 0.0 && bar.show_desktop_rect.contains(lx, ly) {
            self.close_all_open_flyouts();
            trigger_show_desktop();
            return;
        }
        if bar.app_overflow_rect.w > 0.0 && bar.app_overflow_rect.contains(lx, ly) {
            let anchor_x = bar.ov_x + ((bar.app_overflow_rect.x + bar.app_overflow_rect.w * 0.5) * bar.scale) as i32;
            let mon = bar.mon.clone();
            let vc = bar.visible_app_count.min(bar.entries.len());
            let over_entries = bar.entries[vc..].to_vec();
            self.bars[idx].hovered_control = None;
            self.bars[idx].hovered_slot = None;
            self.bars[idx].cursor_local = None;
            self.clear_tray_hover_immediately();
            if let Some(pop) = &mut self.tray_overflow {
                pop.hide();
            }
            self.app_overflow_prev_fg = click_prev_fg.or(self.last_external_fg);
            let apop_toggle_hide = self
                .app_overflow
                .as_ref()
                .is_some_and(|apop| apop.visible && apop.owner_bar_idx == Some(idx));
            if apop_toggle_hide
                && (self.bars[idx].fullscreen_summoned_for.is_some()
                    || self
                        .app_overflow
                        .as_ref()
                        .is_some_and(|apop| unsafe { GetForegroundWindow() } == apop.hwnd))
            {
                let ov = self.bars[idx].overlay_hwnd;
                let _ = self.activate_bar_overlay(ov);
            }
            if let Some(apop) = &mut self.app_overflow {
                apop.bind_ptr();
                if apop.visible && apop.owner_bar_idx == Some(idx) {
                    apop.hide();
                } else if apop.was_just_deactivated(Duration::from_millis(350)) {
                    apop.clear_deactivated();
                } else {
                    self.pending_cmds.push(BarCommand::CloseOtherFlyouts);
                    apop.escape_focus_hwnd = if self.bars[idx].fullscreen_summoned_for.is_some() {
                        self.bars[idx].overlay_hwnd
                    } else {
                        HWND::default()
                    };
                    apop.render_and_show(idx, &over_entries, anchor_x, anchor_y, &mon, &self.cfg);
                }
            }
            self.render_all();
            return;
        }
        if bar.tray_overflow_rect.w > 0.0 && bar.tray_overflow_rect.contains(lx, ly) {
            let anchor_x = bar.ov_x + ((bar.tray_overflow_rect.x + bar.tray_overflow_rect.w * 0.5) * bar.scale) as i32;
            let mon = bar.mon.clone();
            let over = self.overflow_list_for_bar(idx);
            self.bars[idx].hovered_control = None;
            self.bars[idx].hovered_slot = None;
            self.bars[idx].cursor_local = None;
            self.clear_tray_hover_immediately();
            if let Some(apop) = &mut self.app_overflow {
                apop.hide();
            }
            let pop_toggle_hide = self.tray_overflow.as_ref().is_some_and(|pop| pop.visible);
            if pop_toggle_hide
                && (self.bars[idx].fullscreen_summoned_for.is_some()
                    || self
                        .tray_overflow
                        .as_ref()
                        .is_some_and(|pop| unsafe { GetForegroundWindow() } == pop.hwnd))
            {
                let ov = self.bars[idx].overlay_hwnd;
                let _ = self.activate_bar_overlay(ov);
            }
            if let Some(pop) = &mut self.tray_overflow {
                pop.bind_ptr();
                if pop.visible {
                    pop.hide();
                } else if pop.was_just_deactivated(Duration::from_millis(350)) {
                    pop.clear_deactivated();
                } else {
                    self.pending_cmds.push(BarCommand::CloseOtherFlyouts);
                    pop.owner_bar_idx = Some(idx);
                    pop.escape_focus_hwnd = if self.bars[idx].fullscreen_summoned_for.is_some() {
                        self.bars[idx].overlay_hwnd
                    } else {
                        HWND::default()
                    };
                    pop.render_and_show(&over, anchor_x, anchor_y, &mon, &self.cfg);
                }
            }
            self.render_all();
            return;
        }

        let hit_tray = bar
            .tray_rects
            .iter()
            .find(|(r, _)| r.contains(lx, ly))
            .or_else(|| {
                clicked_tray_key
                    .as_deref()
                    .and_then(|ck| bar.tray_rects.iter().find(|(_, ic)| ic.key == ck))
            })
            .map(|(r, ic)| {
                let icon_rc = RECT {
                    left: bar.ov_x + (r.x * bar.scale).round() as i32,
                    top: bar.ov_y + (r.y * bar.scale).round() as i32,
                    right: bar.ov_x + ((r.x + r.w) * bar.scale).round() as i32,
                    bottom: bar.ov_y + ((r.y + r.h) * bar.scale).round() as i32,
                };
                let forward_pt = POINT {
                    x: (icon_rc.left + icon_rc.right) / 2,
                    y: (icon_rc.top + icon_rc.bottom) / 2,
                };
                (ic.clone(), icon_rc, forward_pt)
            });
        if let Some((ic, icon_rc, forward_pt)) = hit_tray {
            self.suppressed_tray_hover_key = Some(ic.key.clone());
            self.clear_tray_hover_immediately();
            let now = Instant::now();
            let sys_dbl = unsafe {
                windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime()
            }
            .clamp(250, 1000) as u64;
            let is_dbl = self
                .last_tray_click
                .as_ref()
                .is_some_and(|(k, at)| k == &ic.key && now.duration_since(*at) <= Duration::from_millis(sys_dbl));
            let forward_msg = if is_dbl {
                self.last_tray_click = None;
                windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK
            } else {
                self.last_tray_click = Some((ic.key.clone(), now));
                WM_LBUTTONUP
            };
            if let Some(proxy) = &self.tray_proxy {
                proxy.update_icon_rect(&ic, icon_rc);
                proxy.forward_mouse(&ic, forward_msg, forward_pt);
            }
            self.close_all_open_flyouts();
            self.bars[idx].hovered_control = None;
            self.render_bar(idx);
            return;
        }

        let bar_top_log = (bar.bar_y - bar.ov_y) as f32 / bar.scale.max(1.0);
        let bar_h_log = bar.bar_h as f32 / bar.scale.max(1.0);
        let hit_app = bar
            .slots
            .iter()
            .position(|slot| {
                lx >= slot.hit_rect.left as f32
                    && lx <= slot.hit_rect.right as f32
                    && ly >= slot.hit_rect.top as f32
                    && ly <= slot.hit_rect.bottom as f32
            })
            .or_else(|| {
                app_drag_start_idx.filter(|&si| {
                    si < bar.slots.len()
                        && si < bar.entries.len()
                        && lx >= bar.slots[si].hit_rect.left as f32 - 6.0
                        && lx <= bar.slots[si].hit_rect.right as f32 + 6.0
                        && ly >= bar_top_log - 4.0
                        && ly <= bar_top_log + bar_h_log + 4.0
                })
            })
            .map(|si| {
                let entry = bar.entries[si].clone();
                let slot = bar.slots[si].clone();
                let icon_screen_rect = RECT {
                    left: bar.ov_x + ((slot.center_x - slot.size * 0.5) * bar.scale) as i32,
                    top: bar.ov_y + ((slot.center_y - slot.size * 0.5) * bar.scale) as i32,
                    right: bar.ov_x + ((slot.center_x + slot.size * 0.5) * bar.scale) as i32,
                    bottom: bar.ov_y + ((slot.center_y + slot.size * 0.5) * bar.scale) as i32,
                };
                (si, entry, icon_screen_rect)
            });
        if let Some((si, entry, icon_screen_rect)) = hit_app {
            let should_bounce = entry.windows.is_empty() && self.cfg.launch_bounce && self.cfg.animations_enabled;
            self.close_all_open_flyouts();
            if let Some(th) = &mut self.thumbnails {
                th.hide();
            }
            if entry.windows.is_empty() && should_bounce {
                self.bars[idx].anim.trigger_bounce(si);
                self.wake_vsync();
            }
            let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
            self.fg_before_bar_click = click_prev_fg;
            self.activate_taskbar_entry(&entry, icon_screen_rect, shift);
            self.refresh_entries();
            if !self.is_animating {
                self.render_all();
            }
            return;
        }
        let _ = self.activate_bar_overlay(hwnd);
        self.close_all_open_flyouts();
    }

    fn handle_entry_middle_click(&mut self, entry: &TaskbarEntry) {
        match self.cfg.taskbar_middle_click {
            MiddleClickAction::LaunchNew => {
                launch_new_instance(entry);
            }
            MiddleClickAction::CloseWindow => {
                if let Some(w) = entry
                    .windows
                    .iter()
                    .find(|w| w.is_active)
                    .or_else(|| entry.windows.first())
                {
                    crate::taskbar::close_hwnd(w.hwnd);
                }
            }
            MiddleClickAction::MinimizeOrRestore => {
                if !entry.windows.is_empty() {
                    let any_visible = entry
                        .windows
                        .iter()
                        .any(|w| !unsafe { IsIconic(HWND(w.hwnd as *mut _)).as_bool() });
                    if any_visible {
                        for w in &entry.windows {
                            let th = HWND(w.hwnd as *mut _);
                            if !unsafe { IsIconic(th).as_bool() } {
                                let _ = crate::native::force_minimize_window_async(th, false);
                            }
                        }
                    } else {
                        crate::native::force_activate_window(HWND(entry.windows[0].hwnd as *mut _));
                    }
                }
            }
            MiddleClickAction::None => {}
        }
    }

    fn handle_mbutton_up(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let (on_qs, entry_opt) = {
            let bar = &self.bars[idx];
            let lx = x_px as f32 / bar.scale;
            let ly = y_px as f32 / bar.scale;
            if bar.qs_capsule_rect.contains(lx, ly) {
                (true, None)
            } else {
                let entry = bar
                    .slots
                    .iter()
                    .position(|slot| {
                        lx >= slot.hit_rect.left as f32
                            && lx <= slot.hit_rect.right as f32
                            && ly >= slot.hit_rect.top as f32
                            && ly <= slot.hit_rect.bottom as f32
                    })
                    .map(|si| bar.entries[si].clone());
                (false, entry)
            }
        };
        if on_qs {
            if self.cfg.middle_click_qs_mute {
                self.pending_cmds.push(BarCommand::ToggleMute);
            }
            return;
        }
        if let Some(entry) = entry_opt {
            self.handle_entry_middle_click(&entry);
        }
    }

    fn handle_rbutton_up(&mut self, hwnd: HWND, x_px: i32, y_px: i32) {
        self.clear_tray_hover_immediately();
        self.hide_thumbnails_immediately();
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let is_top = self.cfg.bar_edge == BarEdge::Top;
        let lang = Lang::resolve(self.cfg.language);
        let s = strings(lang);

        let (lx, ly, hit_slot) = {
            let bar = &self.bars[idx];
            let lx = x_px as f32 / bar.scale;
            let ly = y_px as f32 / bar.scale;
            let hit_slot = bar.slots.iter().position(|slot| {
                lx >= slot.hit_rect.left as f32
                    && lx <= slot.hit_rect.right as f32
                    && ly >= slot.hit_rect.top as f32
                    && ly <= slot.hit_rect.bottom as f32
            });
            (lx, ly, hit_slot)
        };
        let keep_magnified = hit_slot.is_some_and(|si| {
            self.cfg.magnification_enabled
                && self.bars[idx]
                    .anim
                    .scales
                    .get(si)
                    .copied()
                    .unwrap_or(1.0)
                    > 1.01
        });
        for (bi, b) in self.bars.iter_mut().enumerate() {
            b.hovered_control = None;
            b.pressed_slot = None;
            if bi == idx && keep_magnified {
                if let Some(si) = hit_slot {
                    let cx = b
                        .cursor_local
                        .map(|(x, _)| x)
                        .or_else(|| b.slots.get(si).map(|sl| sl.center_x))
                        .unwrap_or(lx);
                    b.cursor_local = Some((cx, ly));
                    b.hovered_slot = Some(si);
                    b.ctx_locked_cursor_x = Some(cx);
                    b.ctx_locked_slot_key = b.entries.get(si).map(|e| e.key.clone());
                    b.ctx_locked_since = Some(Instant::now());
                }
            } else {
                b.cursor_local = None;
                b.hovered_slot = None;
                b.ctx_locked_cursor_x = None;
                b.ctx_locked_slot_key = None;
                b.ctx_locked_since = None;
            }
        }
        let (pt, menu_y, ime_mode_r, ime_brand_r, mon_rect, tray_rects) = {
            let bar = &mut self.bars[idx];
            bar.anim.sync_len_params(
                bar.entries.len(),
                self.cfg.dock_anim_preset,
                self.cfg.spring_response,
                self.cfg.spring_bounce,
            );
            let menu_y = if let Some(si) = hit_slot.filter(|_| keep_magnified) {
                let locked_scale = bar
                    .anim
                    .scales
                    .get(si)
                    .copied()
                    .unwrap_or(1.0)
                    .max(self.cfg.max_zoom_scale);
                compute_magnified_app_menu_y(
                    bar.bar_y,
                    bar.bar_h,
                    self.cfg.bar_edge,
                    bar.eff_icon_size.max(self.cfg.icon_size),
                    locked_scale,
                    bar.scale,
                )
            } else if is_top {
                bar.bar_y + bar.bar_h + 8
            } else {
                bar.bar_y - 8
            };
            let pt = POINT {
                x: bar.ov_x + x_px,
                y: menu_y,
            };
            (
                pt,
                menu_y,
                bar.ime_mode_rect,
                bar.ime_brand_rect,
                bar.sys_monitor_rect,
                bar.tray_rects.clone(),
            )
        };
        self.render_bar(idx);
        self.wake_vsync();

        if mon_rect.w > 0.0 && mon_rect.contains(lx, ly) {
            let bar = &self.bars[idx];
            let anchor_x = bar.ov_x + ((mon_rect.x + mon_rect.w * 0.5) * bar.scale).round() as i32;
            let anchor_y = if is_top {
                bar.bar_y + bar.bar_h
            } else {
                bar.bar_y
            };
            self.pending_cmds
                .push(BarCommand::ToggleMonitorPanel(POINT { x: anchor_x, y: anchor_y }));
            return;
        }

        if (ime_mode_r.w > 0.0 && ime_mode_r.contains(lx, ly))
            || (ime_brand_r.w > 0.0 && ime_brand_r.contains(lx, ly))
        {
            let target_r = if ime_brand_r.w > 0.0 && ime_brand_r.contains(lx, ly) {
                ime_brand_r
            } else {
                ime_mode_r
            };
            let bar = &self.bars[idx];
            let icon_rc = RECT {
                left: bar.ov_x + (target_r.x * bar.scale).round() as i32,
                top: bar.ov_y + (target_r.y * bar.scale).round() as i32,
                right: bar.ov_x + ((target_r.x + target_r.w) * bar.scale).round() as i32,
                bottom: bar.ov_y + ((target_r.y + target_r.h) * bar.scale).round() as i32,
            };
            let anchor_pt = POINT {
                x: bar.ov_x + x_px,
                y: menu_y,
            };
            let click_pt = POINT {
                x: bar.ov_x + x_px,
                y: bar.ov_y + y_px,
            };
            let ext_fg = self.last_external_fg_hwnd();
            let extra_tid = ext_fg
                .map(|h| unsafe {
                    let top_tid = GetWindowThreadProcessId(h, None);
                    if top_tid != 0 {
                        let mut gti = windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO {
                            cbSize: std::mem::size_of::<
                                windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO,
                            >() as u32,
                            ..Default::default()
                        };
                        if windows::Win32::UI::WindowsAndMessaging::GetGUIThreadInfo(
                            top_tid,
                            &mut gti,
                        )
                        .is_ok()
                        {
                            let fh = if !gti.hwndFocus.0.is_null() {
                                gti.hwndFocus
                            } else {
                                gti.hwndActive
                            };
                            if !fh.0.is_null() {
                                let ftid = GetWindowThreadProcessId(fh, None);
                                if ftid != 0 {
                                    return ftid;
                                }
                            }
                        }
                    }
                    top_tid
                })
                .unwrap_or(0);
            match try_native_tsf_right_click(hwnd, icon_rc, click_pt, is_top, extra_tid, ext_fg) {
                TsfRightClickOutcome::ModernMenu { items, button } => {
                    self.pending_cmds.push(BarCommand::ShowTsfImeMenu {
                        anchor: anchor_pt,
                        align_bottom: !is_top,
                        items,
                        button,
                    });
                    return;
                }
                TsfRightClickOutcome::HandledNative => {
                    self.ime_status = self.query_current_ime_status();
                    self.render_all();
                    self.schedule_ime_refresh();
                    return;
                }
                TsfRightClickOutcome::NotHandled => {}
            }
            let mut items = Vec::new();
            if self.ime_status.has_mode_button {
                items.push(ContextMenuEntry::Item {
                    label: s.ime_switch_mode.to_string(),
                    icon: MenuIcon::Glyph("\u{E765}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::ToggleImeZhEn,
                });
            }
            items.extend([
                ContextMenuEntry::Item {
                    label: s.ime_menu_manage.to_string(),
                    icon: MenuIcon::Glyph("\u{E713}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenFluentSettings(SettingsTab::Ime),
                },
                ContextMenuEntry::Separator,
                ContextMenuEntry::Item {
                    label: s.ime_settings_lang.to_string(),
                    icon: MenuIcon::Glyph("\u{E774}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenUri("ms-settings:regionlanguage"),
                },
                ContextMenuEntry::Item {
                    label: s.ime_settings_typing.to_string(),
                    icon: MenuIcon::Glyph("\u{E713}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenUri("ms-settings:typing"),
                },
            ]);
            self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                anchor: anchor_pt,
                align_bottom: !is_top,
                items,
            }));
            return;
        }

        for (r, ic) in &tray_rects {
            if r.contains(lx, ly) {
                let icon_rc = {
                    let bar = &self.bars[idx];
                    Self::bar_tray_icon_screen_rect(bar, *r)
                };
                self.suppressed_tray_hover_key = Some(ic.key.clone());
                self.clear_tray_hover_immediately();
                let shift = unsafe {
                    (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) as u16 & 0x8000) != 0
                };
                if shift {
                    self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                        anchor: POINT { x: icon_rc.left, y: menu_y },
                        align_bottom: !is_top,
                        items: vec![ContextMenuEntry::Item {
                            label: s.tray_ctx_unpin.to_string(),
                            icon: MenuIcon::Glyph("\u{E77A}"),
                            danger: false,
                            checked: false,
                            action: ContextMenuAction::UnpinTrayIcon(ic.stable_id.clone()),
                        }],
                    }));
                } else if let Some(proxy) = &self.tray_proxy {
                    let forward_pt = POINT {
                        x: (icon_rc.left + icon_rc.right) / 2,
                        y: (icon_rc.top + icon_rc.bottom) / 2,
                    };
                    proxy.update_icon_rect(ic, icon_rc);
                    proxy.forward_mouse(ic, WM_RBUTTONUP, forward_pt);
                }
                return;
            }
        }

        let bar = &self.bars[idx];
        // 1. Taskbar App Icon Menu (Focused strictly on App actions matching Modern Win11)
        if let Some(si) = hit_slot {
            let entry = bar.entries[si].clone();
            let slot = &bar.slots[si];
            let anchor_x = bar.ov_x + ((slot.center_x - slot.size * 0.5) * bar.scale) as i32;
            let req = self.build_app_context_menu(&entry, POINT { x: anchor_x, y: menu_y }, is_top);
            self.pending_cmds.push(BarCommand::ShowContextMenu(req));
            return;
        }

        // 2. Start Button Menu (Win+X System Power User Menu)
        if bar.start_rect.contains(lx, ly) {
            let anchor_x = bar.ov_x + (bar.start_rect.x * bar.scale) as i32;
            let menu = crate::flyouts::win_x::build_start_context_menu(
                POINT { x: anchor_x, y: menu_y },
                !is_top,
                lang,
                self.last_sys_state.battery.present,
            );
            self.pending_cmds.push(BarCommand::ShowContextMenu(menu));
            return;
        }

        // 3. Clock Area Menu
        if bar.clock_rect.contains(lx, ly) {
            let anchor_x = bar.ov_x + (bar.clock_rect.x * bar.scale) as i32;
            self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                anchor: POINT { x: anchor_x, y: menu_y },
                align_bottom: !is_top,
                items: vec![
                    ContextMenuEntry::Item {
                        label: s.ctx_adjust_datetime.to_string(),
                        icon: MenuIcon::Glyph("\u{E823}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::OpenUri("ms-settings:dateandtime"),
                    },
                    ContextMenuEntry::Item {
                        label: s.ctx_clock_bar_settings.to_string(),
                        icon: MenuIcon::Glyph("\u{E713}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::OpenFluentSettings(SettingsTab::Clock),
                    },
                ],
            }));
            return;
        }

        // 4. Notifications Bell Menu
        if bar.notif_rect.w > 0.0 && bar.notif_rect.contains(lx, ly) {
            let anchor_x = (bar.ov_x + (bar.notif_rect.x * bar.scale) as i32).min(bar.mon.bounds.right - 220);
            self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                anchor: POINT { x: anchor_x, y: menu_y },
                align_bottom: !is_top,
                items: vec![
                    ContextMenuEntry::Item {
                        label: s.ctx_toggle_dnd.to_string(),
                        icon: MenuIcon::Glyph("\u{EA8F}"),
                        danger: false,
                        checked: self.cfg.dnd_enabled,
                        action: ContextMenuAction::ToggleDnd,
                    },
                    ContextMenuEntry::Item {
                        label: s.notif_settings.to_string(),
                        icon: MenuIcon::Glyph("\u{E713}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::OpenUri("ms-settings:notifications"),
                    },
                ],
            }));
            return;
        }

        // 5. Taskbar Blank Area Menu
        self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
            anchor: pt,
            align_bottom: !is_top,
            items: Self::build_taskbar_blank_menu_items(s),
        }));
    }

    fn handle_wheel(&mut self, hwnd: HWND, delta: i16, x_px: i32, y_px: i32) {
        if !self.cfg.scroll_volume_enabled {
            return;
        }
        let Some(idx) = self.bars.iter().position(|b| b.overlay_hwnd == hwnd) else {
            return;
        };
        let bar = &self.bars[idx];
        let mut pt = POINT { x: x_px, y: y_px };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
        }
        let lx = pt.x as f32 / bar.scale;
        if should_handle_volume_wheel(self.cfg.scroll_volume_enabled, bar.qs_capsule_rect, lx) {
            let step = if delta > 0 { 0.04 } else { -0.04 };
            self.pending_cmds.push(BarCommand::VolumeDelta(step));
            self.vol_osd_until = Some(Instant::now() + Duration::from_millis(1200));
            for b in &mut self.bars {
                b.needs_render = true;
            }
            if !self.is_animating {
                self.render_all();
            }
        }
    }

    fn poll_active_drags_global(&mut self) -> bool {
        let has_bar_drag = self
            .bars
            .iter()
            .any(|b| b.drag_from.is_some() || b.tray_drag_key.is_some());
        let has_incoming =
            self.incoming_promote_drag.is_some() || self.overflow_drag_promote_active;
        if !has_bar_drag && !has_incoming {
            self.incoming_promote_btn_up_since = None;
            return false;
        }

        let btn_down = crate::native::is_primary_mouse_button_down();
        let mut cur = POINT::default();
        let has_cur = unsafe { GetCursorPos(&mut cur).is_ok() };
        let now = Instant::now();
        let mut keep_polling = false;

        for idx in 0..self.bars.len() {
            let (ov_hwnd, ov_x, ov_y, bar_y, bar_h, scale, any_drag, active_drag, fallback_lx, last_pt) = {
                let b = &self.bars[idx];
                let any_d = b.drag_from.is_some() || b.tray_drag_key.is_some();
                let act_d = b.drag_active || b.tray_drag_active;
                let flx = if b.tray_drag_key.is_some() {
                    b.tray_drag_lx
                } else {
                    b.drag_cursor_lx
                };
                (
                    b.overlay_hwnd,
                    b.ov_x,
                    b.ov_y,
                    b.bar_y,
                    b.bar_h,
                    b.scale.max(1.0),
                    any_d,
                    act_d,
                    flx,
                    b.last_drag_poll_pt,
                )
            };
            if !any_drag {
                continue;
            }
            keep_polling = true;
            if btn_down {
                self.bars[idx].pre_drag_btn_up_since = None;
                if has_cur && last_pt != Some(cur) {
                    self.bars[idx].last_drag_poll_pt = Some(cur);
                    self.handle_mouse_move(ov_hwnd, cur.x - ov_x, cur.y - ov_y);
                }
            } else if active_drag {
                self.bars[idx].last_drag_poll_pt = None;
                self.bars[idx].pre_drag_btn_up_since = None;
                let (x_px, y_px) = if has_cur {
                    (cur.x - ov_x, cur.y - ov_y)
                } else {
                    (
                        (fallback_lx * scale).round() as i32,
                        bar_y - ov_y + bar_h / 2,
                    )
                };
                self.handle_lbutton_up(ov_hwnd, x_px, y_px);
                self.bars[idx].suppress_lbutton_up_until =
                    Some(now + Duration::from_millis(120));
            } else {
                let since = *self.bars[idx].pre_drag_btn_up_since.get_or_insert(now);
                let has_pressed_slot = self.bars[idx].pressed_slot.is_some();
                let has_pressed_tray = self.bars[idx].tray_drag_key.is_some();
                let has_pressed_target = has_pressed_slot || has_pressed_tray;
                let start_pt = if has_pressed_tray {
                    self.bars[idx].tray_drag_start
                } else {
                    self.bars[idx].drag_start_pt
                };
                if has_pressed_target
                    && has_cur
                    && now.duration_since(since) >= Duration::from_millis(45)
                    && should_synthesize_click_after_lost_capture(
                        has_pressed_target,
                        start_pt,
                        Some(cur),
                        scale,
                    )
                {
                    self.bars[idx].last_drag_poll_pt = None;
                    self.bars[idx].pre_drag_btn_up_since = None;
                    self.handle_lbutton_up(ov_hwnd, cur.x - ov_x, cur.y - ov_y);
                    self.bars[idx].suppress_lbutton_up_until =
                        Some(now + Duration::from_millis(120));
                } else if now.duration_since(since) >= Duration::from_millis(120) {
                    self.bars[idx].last_drag_poll_pt = None;
                    self.bars[idx].pre_drag_btn_up_since = None;
                    self.handle_capture_changed(ov_hwnd);
                }
            }
        }

        if self.incoming_promote_drag.is_some() || self.overflow_drag_promote_active {
            keep_polling = true;
            if btn_down {
                self.incoming_promote_btn_up_since = None;
            } else {
                let since = *self.incoming_promote_btn_up_since.get_or_insert(now);
                if now.duration_since(since) >= Duration::from_millis(80) {
                    self.incoming_promote_btn_up_since = None;
                    self.incoming_promote_drag = None;
                    self.overflow_drag_promote_active = false;
                    if let Some(pop) = &mut self.tray_overflow {
                        pop.cancel_stuck_drag_if_any();
                    }
                    for b in &mut self.bars {
                        b.needs_render = true;
                    }
                }
            }
        } else {
            self.incoming_promote_btn_up_since = None;
        }

        keep_polling
    }

    pub fn tick_vsync_frame(&mut self) -> bool {
        let mut any_moving = self.poll_active_drags_global();
        if let Some(wa) = &mut self.win_anim {
            if wa.step_frame() {
                any_moving = true;
            }
        }
        for idx in 0..self.bars.len() {
            if self.step_and_render_bar_if_needed(idx) {
                any_moving = true;
            }
        }
        self.is_animating = any_moving;
        any_moving
    }

    fn step_and_render_bar_if_needed(&mut self, idx: usize) -> bool {
        let vol_osd_active = self.vol_osd_until.map(|u| Instant::now() < u).unwrap_or(false);
        let clip_dirty = if let Some(bar) = self.bars.get(idx) {
            let desired_rgn = compute_overlay_clip_region_for_bar(bar, &self.cfg, vol_osd_active);
            bar.overlay_rgn_rect != Some(desired_rgn)
        } else {
            false
        };
        let (apps_origin_x, base_pitch, vis_count) = {
            let bar = &self.bars[idx];
            let tray_settled = bar
                .tray_x_offsets
                .iter()
                .all(|s| s.value.abs() < 0.05 && s.velocity.abs() < 0.2);
            if !bar.needs_render
                && !clip_dirty
                && bar.cursor_local.is_none()
                && bar.ctx_locked_cursor_x.is_none()
                && bar.anim.is_settled()
                && tray_settled
                && bar.auto_hide_slide.value.abs() < 0.003
                && bar.auto_hide_slide.velocity.abs() < 0.01
                && !bar.drag_active
                && !bar.tray_drag_active
            {
                return false;
            }
            let rx = if bar.right_reserve_x > 80.0 {
                bar.right_reserve_x
            } else {
                (bar.ov_w as f32 / bar.scale - 140.0).max(160.0)
            };
            let layout = self.compute_bar_layout(bar, rx);
            (layout.apps_origin_x, layout.base_pitch, layout.visible_count)
        };

        let preset = self.cfg.dock_anim_preset;
        let resp = self.cfg.spring_response;
        let bounce = self.cfg.spring_bounce;
        let now = Instant::now();
        let thumb_vis_here =
            self.thumbnails.as_ref().is_some_and(|t| t.visible) && self.thumb_source_bar == Some(idx);
        let thumb_lock_x = if thumb_vis_here && self.is_thumb_corridor_or_popup_active_for_bar(idx, now) {
            self.thumb_locked_cursor_x
        } else {
            None
        };
        let (moving, dirty, force_commit_transform) = {
            let bar = &mut self.bars[idx];
            let dt = (now - bar.last_frame).as_secs_f32().clamp(0.002, 0.033);
            bar.last_frame = now;
            if bar.ctx_locked_cursor_x.is_some()
                && !self.open_flyouts.ctx
                && bar
                    .ctx_locked_since
                    .is_none_or(|t| now.saturating_duration_since(t) > Duration::from_millis(300))
            {
                bar.ctx_locked_cursor_x = None;
                bar.ctx_locked_slot_key = None;
                bar.ctx_locked_since = None;
                bar.hovered_slot = None;
                bar.cursor_local = None;
                bar.needs_render = true;
            }
            if !bar.drag_active
                && !bar.tray_drag_active
                && bar.ctx_locked_cursor_x.is_none()
                && thumb_lock_x.is_none()
                && (bar.cursor_local.is_some() || bar.hovered_slot.is_some())
                && !bar.overlay_hwnd.0.is_null()
            {
                let mut cur_pt = POINT::default();
                if unsafe { GetCursorPos(&mut cur_pt).is_ok() } {
                    let inside = cur_pt.x >= bar.ov_x - 4
                        && cur_pt.x <= bar.ov_x + bar.ov_w + 4
                        && cur_pt.y >= bar.ov_y - 4
                        && cur_pt.y <= bar.ov_y + bar.ov_h + 4;
                    if !inside {
                        bar.cursor_local = None;
                        bar.hovered_slot = None;
                        bar.hovered_control = None;
                        bar.needs_render = true;
                    }
                }
            }
            if let Some(ref key) = bar.ctx_locked_slot_key {
                if let Some(si) = bar.entries.iter().position(|e| &e.key == key) {
                    bar.hovered_slot = Some(si);
                }
            }
            let cursor_x = bar.ctx_locked_cursor_x.or(thumb_lock_x).or_else(|| {
                if bar.drag_active {
                    None
                } else {
                    bar.cursor_local.map(|(cx, _)| cx)
                }
            });
            let mut targets = compute_target_scales(
                vis_count.min(bar.entries.len()),
                base_pitch,
                apps_origin_x,
                cursor_x,
                self.cfg.magnification_enabled,
                self.cfg.max_zoom_scale,
                self.cfg.zoom_radius,
                preset,
            );
            targets.resize(bar.entries.len(), 1.0);
            let mut m = bar.anim.step_params(&targets, dt, self.cfg.animations_enabled, preset, resp, bounce);
            let active_hover_slot = if should_allow_hover_bounce(
                bar.drag_active,
                bar.tray_drag_active,
                self.open_flyouts != OpenFlyoutFlags::default(),
                bar.ctx_locked_cursor_x.is_some() || thumb_vis_here,
            ) {
                bar.hovered_slot
            } else {
                None
            };
            if bar.anim.step_hover_bounce(
                active_hover_slot,
                dt,
                self.cfg.animations_enabled && self.cfg.hover_bounce_enabled,
                self.cfg.hover_bounce_delay_ms,
            ) {
                m = true;
            }
            if bar.drag_active {
                if bar.drag_lift.step(dt) {
                    m = true;
                }
                if bar.drag_visual_x.step(dt) {
                    m = true;
                }
            }
            if bar.tray_drag_active {
                if bar.tray_drag_lift.step(dt) {
                    m = true;
                }
            }
            for sp in &mut bar.tray_x_offsets {
                sp.set_target(0.0);
                if sp.step(dt) {
                    m = true;
                }
                if sp.value.abs() < 0.05 && sp.velocity.abs() < 0.2 {
                    sp.snap(0.0);
                }
            }
            let mut force_commit_transform = false;
            if self.cfg.auto_hide && self.cfg.animations_enabled && !self.keep_native_preview {
                let slide_moving = bar.auto_hide_slide.step(dt);
                if slide_moving {
                    m = true;
                }
                let dir = if self.cfg.bar_edge == BarEdge::Top { -1.0 } else { 1.0 };
                let dy = bar.auto_hide_slide.value.clamp(0.0, 1.2) * (bar.bar_h as f32 + 12.0) * dir;
                bar.surface.set_visual_transform(1.0, 0.0, dy, 1.0);
            } else if bar.auto_hide_slide.value.abs() > 0.002 || !self.cfg.animations_enabled {
                if bar.auto_hide_slide.value.abs() > 0.002 || !self.cfg.animations_enabled {
                    force_commit_transform = true;
                }
                bar.auto_hide_slide.snap(0.0);
                bar.auto_hide_slide.set_target(0.0);
                bar.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
            }
            (m, bar.needs_render, force_commit_transform)
        };

        if moving || dirty {
            self.render_bar(idx);
        } else {
            if let Some(bar) = self.bars.get_mut(idx) {
                if force_commit_transform {
                    let _ = bar.surface.commit_transform();
                }
                sync_overlay_clip_region_for_bar(bar, &self.cfg, vol_osd_active);
            }
        }
        moving
    }

    fn is_thumb_corridor_or_popup_active_for_bar(&self, idx: usize, now: Instant) -> bool {
        let Some(th) = self.thumbnails.as_ref().filter(|t| t.visible) else {
            return false;
        };
        if self.thumb_source_bar != Some(idx) {
            return false;
        }
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt).is_ok() } {
            if th.contains_or_near_screen_pt(pt, 14) {
                return true;
            }
            let toward_up = self.cfg.bar_edge != BarEdge::Top;
            if let (Some(rc), Some(anchor), Some(until)) =
                (th.screen_rect(), self.thumb_aim_anchor, self.thumb_aim_until)
            {
                if now <= until && point_in_vertical_aim_corridor(pt, anchor, rc, toward_up, 14) {
                    return true;
                }
            }
        }
        self.thumb_grace_until.is_some_and(|u| now <= u)
    }

    fn show_thumbnail_for_slot(&mut self, b_idx: usize, s_idx: usize) {
        if self.any_flyout_blocks_thumbnails() {
            return;
        }
        let Some(bar) = self.bars.get(b_idx) else {
            return;
        };
        if bar.hidden_for_fullscreen || bar.auto_hidden {
            return;
        }
        let (Some(entry), Some(slot)) = (bar.entries.get(s_idx), bar.slots.get(s_idx)) else {
            return;
        };
        if entry.windows.is_empty() {
            return;
        }
        let anchor_cx = bar.ov_x + (slot.center_x * bar.scale) as i32;
        let anchor_edge_y = if self.cfg.bar_edge == BarEdge::Top {
            bar.ov_y + ((slot.center_y + slot.size * 0.5) * bar.scale) as i32
        } else {
            bar.ov_y + ((slot.center_y - slot.size * 0.5) * bar.scale) as i32
        };
        let locked_x = if bar.hovered_slot == Some(s_idx) {
            bar.cursor_local
                .map(|(cx, _)| cx.clamp(slot.center_x - slot.size * 0.5, slot.center_x + slot.size * 0.5))
                .unwrap_or(slot.center_x)
        } else {
            slot.center_x
        };
        let default_anchor = POINT {
            x: anchor_cx,
            y: bar.ov_y + (slot.center_y * bar.scale) as i32,
        };
        let dark = self.cfg.is_dark();
        let op = self.cfg.glass_opacity;
        let mat = self.cfg.material;
        let pal = ThemePalette::from_config(&self.cfg);
        let peek = self.cfg.aero_peek_enabled;
        let thumb_mid_close = self.cfg.middle_click_thumb_close;
        let edge = self.cfg.bar_edge;
        let bounds = bar.mon.work_area();
        let sc = bar.scale;
        let key = entry.key.clone();
        let windows = entry.windows.clone();
        let mut shown_rc = None;
        if let Some(th) = &mut self.thumbnails {
            th.bind_ptr();
            th.set_middle_click_close(thumb_mid_close);
            th.show_for_windows(
                &self.engine,
                &key,
                &windows,
                anchor_cx,
                anchor_edge_y,
                bounds,
                sc,
                edge,
                dark,
                op,
                mat,
                pal,
                peek,
            );
            shown_rc = th.screen_rect();
        }
        let now = Instant::now();
        let mut cur_pt = default_anchor;
        unsafe {
            let _ = GetCursorPos(&mut cur_pt);
        }
        self.thumb_source_bar = Some(b_idx);
        self.thumb_source_key = Some(key);
        self.thumb_locked_cursor_x = Some(locked_x);
        self.thumb_aim_anchor = Some(cur_pt);
        self.thumb_aim_until = Some(now + Duration::from_millis(420));
        self.thumb_aim_last_dist = shown_rc.map(|rc| {
            vertical_dist_to_rect_edge(cur_pt, rc, self.cfg.bar_edge != BarEdge::Top)
        });
        self.thumb_neighbor_dwell = None;
    }

    fn sync_fullscreen_visibility(&mut self) -> bool {
        if !self.bars_active() {
            for idx in 0..self.bars.len() {
                self.bars[idx].fullscreen_summoned_for = None;
                self.bars[idx].fullscreen_detected_since = None;
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], &self.cfg, false, None);
                }
            }
            if let Some(proxy) = &self.tray_proxy {
                proxy.set_visible(false);
            }
            return false;
        }
        let now = Instant::now();
        let in_grace = self
            .fullscreen_transition_grace_until
            .is_some_and(|until| now < until);
        let mut cur_pt = POINT::default();
        let has_cur = unsafe { GetCursorPos(&mut cur_pt).is_ok() };
        let btn_down = crate::native::is_primary_mouse_button_down();
        let cur_fg = unsafe { GetForegroundWindow() };
        let fg_is_our = !cur_fg.0.is_null() && self.is_bar_chrome_hwnd(cur_fg);
        let fg_is_excluded_shell = if cur_fg.0.is_null() || fg_is_our {
            false
        } else {
            let mut cls = [0u16; 96];
            let clen = unsafe { GetClassNameW(cur_fg, &mut cls) };
            let cname = if clen > 0 {
                String::from_utf16_lossy(&cls[..clen as usize])
            } else {
                String::new()
            };
            let ex = unsafe { GetWindowLongPtrW(cur_fg, GWL_EXSTYLE) as u32 };
            let exe = crate::native::window_exe_name(cur_fg);
            crate::native::is_excluded_fullscreen_window(exe.as_deref(), &cname, ex)
        };
        let bar_under_cursor = if btn_down && has_cur {
            self.bar_overlay_hwnd_at_screen_point(cur_pt)
        } else {
            None
        };

        let fg_mon_handle = (!cur_fg.0.is_null()).then(|| unsafe {
            MonitorFromWindow(cur_fg, MONITOR_DEFAULTTONEAREST).0 as isize
        });
        let mut need_render = false;
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let mut entered_fs = false;
        for idx in 0..self.bars.len() {
            let allow_bg_z_scan = !((fg_is_our || fg_is_excluded_shell)
                && (self.bars[idx].fullscreen_summoned_for.is_some()
                    || fg_mon_handle == Some(self.bars[idx].mon.handle)));
            let active_fs = if self.cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor_ex(
                    &self.bars[idx].mon,
                    allow_bg_z_scan,
                )
            } else {
                None
            };
            if let Some(fs_h) = active_fs {
                self.bars[idx].last_fullscreen_hwnd = Some(fs_h.0 as isize);
            } else if self.bars[idx].hidden_for_fullscreen {
                if let Some(prev_fs) = self.bars[idx].last_fullscreen_hwnd {
                    if (fg_is_our || fg_is_excluded_shell)
                        && (crate::native::is_hwnd_still_fullscreen_on_monitor(
                            HWND(prev_fs as *mut _),
                            &self.bars[idx].mon,
                        ) || crate::native::is_summoned_fullscreen_hwnd_alive_on_monitor(
                            HWND(prev_fs as *mut _),
                            &self.bars[idx].mon,
                        ))
                    {
                        self.bars[idx].fullscreen_summoned_for = Some(prev_fs);
                    }
                }
            } else if let Some(summoned_h) = self.bars[idx].fullscreen_summoned_for {
                let still_alive = if summoned_h != 0 {
                    crate::native::is_summoned_fullscreen_hwnd_alive_on_monitor(
                        HWND(summoned_h as *mut _),
                        &self.bars[idx].mon,
                    )
                } else {
                    fg_is_our || fg_is_excluded_shell
                };
                if !still_alive || (!cur_fg.0.is_null() && !fg_is_our && !fg_is_excluded_shell) {
                    self.bars[idx].fullscreen_summoned_for = None;
                }
            }

            let cursor_pressing_on_bar = bar_under_cursor == Some(self.bars[idx].overlay_hwnd);
            let detected_elapsed = if active_fs.is_some() && !in_grace && !cursor_pressing_on_bar {
                let since = *self.bars[idx].fullscreen_detected_since.get_or_insert(now);
                Some(now.duration_since(since))
            } else {
                self.bars[idx].fullscreen_detected_since = None;
                None
            };
            let hide_fs = should_confirm_fullscreen_hide(
                self.bars[idx].hidden_for_fullscreen,
                active_fs.is_some(),
                in_grace,
                cursor_pressing_on_bar,
                detected_elapsed,
                Duration::from_millis(120),
            );
            if hide_fs {
                self.bars[idx].fullscreen_summoned_for = None;
            }
            if hide_fs != self.bars[idx].hidden_for_fullscreen {
                self.bars[idx].hidden_for_fullscreen = hide_fs;
                if hide_fs {
                    entered_fs = true;
                }
                let vis = !hide_fs && !self.bars[idx].auto_hidden;
                if vis {
                    self.render_bar(idx);
                }
                if idx == proxy_host_idx {
                    if let Some(proxy) = &self.tray_proxy {
                        proxy.set_visible(vis);
                        if vis {
                            proxy.keep_topmost(
                                true,
                                bar_bottom_visible_hwnd(&self.bars[idx], &self.cfg),
                            );
                        }
                    }
                }
                let above_anchor = if idx == proxy_host_idx {
                    self.host_overlay_above_anchor()
                } else {
                    None
                };
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], &self.cfg, vis, above_anchor);
                }
                if !hide_fs {
                    need_render = true;
                }
            }
        }
        if entered_fs {
            self.hide_thumbnails_immediately();
            self.close_all_open_flyouts();
        }
        if let (Some(proxy), Some(host_bar)) = (
            &self.tray_proxy,
            self.bars.get(proxy_host_idx).or_else(|| self.bars.first()),
        ) {
            let host_vis = !host_bar.hidden_for_fullscreen && !host_bar.auto_hidden;
            let was_vis = unsafe { IsWindowVisible(proxy.hwnd).as_bool() };
            proxy.set_visible(host_vis);
            if host_vis && !was_vis {
                proxy.keep_topmost(true, bar_bottom_visible_hwnd(host_bar, &self.cfg));
                let host_anchor = self.host_overlay_above_anchor();
                unsafe {
                    enforce_bar_z_order(host_bar, &self.cfg, true, host_anchor);
                }
            }
        }
        need_render
    }

    fn interact_tick(&mut self) {
        let now = Instant::now();
        if let Some(refit_at) = self.pending_workarea_refit_at {
            if now >= refit_at {
                self.pending_workarea_refit_at = None;
                self.pending_cmds.push(BarCommand::RefitMaximizedWorkarea);
            }
        }
        let _ = self.sync_clock_if_changed(false);

        let pending_fs_confirm = self.bars.iter().any(|b| b.fullscreen_detected_since.is_some());
        let fs_period = Duration::from_millis(if pending_fs_confirm { 150 } else { 1000 });
        if self.cfg.fullscreen_avoidance && now.duration_since(self.last_fs_check_at) >= fs_period {
            self.last_fs_check_at = now;
            let _ = self.sync_fullscreen_visibility();
        }

        let any_hovered_ctrl = self.bars.iter().any(|b| b.hovered_control.is_some());
        let ss_period = if self.tray_hover.is_some() {
            Duration::from_millis(100)
        } else if any_hovered_ctrl {
            Duration::from_millis(250)
        } else {
            Duration::from_millis(500)
        };
        if !self.bars_active() {
            self.last_screenshot_active = false;
        } else if now.duration_since(self.last_screenshot_check_at) >= ss_period {
            self.last_screenshot_check_at = now;
            self.last_screenshot_active = crate::native::is_screenshot_overlay_active();
        }
        let screenshot_active = self.last_screenshot_active;

        if self.cfg.hide_native_taskbar {
            if let Some(until) = self.native_hide_enforce_until {
                if now < until {
                    if now.duration_since(self.last_native_enforce_check_at)
                        >= Duration::from_millis(100)
                    {
                        self.last_native_enforce_check_at = now;
                        enforce_native_taskbar_hidden();
                    }
                } else {
                    self.native_hide_enforce_until = None;
                }
            }
        } else {
            self.native_hide_enforce_until = None;
        }

        if screenshot_active || self.open_flyouts.ctx || !self.bars_active() {
            if self.tray_hover.is_some() || self.tray_tooltip.as_ref().is_some_and(|t| t.visible) {
                self.clear_tray_hover_immediately();
            }
        } else if let Some(sess) = &self.tray_hover {
            if let Some(left_at) = sess.left_at {
                let mut cur_pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut cur_pt);
                }
                let inside_app_popup = cursor_inside_tray_owner_popup(
                    sess.entry.owner_hwnd,
                    &sess.pre_existing_popups,
                    cur_pt,
                );
                if inside_app_popup {
                    if let Some(s) = &mut self.tray_hover {
                        s.left_at = Some(now);
                    }
                } else if now.duration_since(left_at) >= Duration::from_millis(260) {
                    if let Some(prev) = self.tray_hover.take() {
                        Self::send_tray_popup_close(self.tray_proxy.as_ref(), &prev);
                    }
                }
            } else {
                let entry_snap = sess.entry.clone();
                let anchor_rc = sess.anchor_rc;
                let mon_bounds = sess.mon_bounds;
                let scale = sess.scale;
                let prefer_above = sess.prefer_above;
                let entered_at = sess.entered_at;
                let mut popup_open_sent = sess.popup_open_sent;
                let mut popup_open_sent_at = sess.popup_open_sent_at;
                if entry_snap.version >= 4
                    && !popup_open_sent
                    && now.duration_since(entered_at) >= Duration::from_millis(250)
                {
                    let pt = POINT {
                        x: (anchor_rc.left + anchor_rc.right) / 2,
                        y: (anchor_rc.top + anchor_rc.bottom) / 2,
                    };
                    if let Some(p) = &self.tray_proxy {
                        p.update_icon_rect(&entry_snap, anchor_rc);
                        p.forward_mouse(&entry_snap, NIN_POPUPOPEN, pt);
                    }
                    popup_open_sent = true;
                    popup_open_sent_at = Some(now);
                    if let Some(s) = &mut self.tray_hover {
                        s.popup_open_sent = true;
                        s.popup_open_sent_at = Some(now);
                    }
                }

                let show_std = should_show_standard_tooltip(&entry_snap);
                if show_std {
                    if now.duration_since(entered_at) >= Duration::from_millis(250) {
                        if let Some(tt) = &mut self.tray_tooltip {
                            let pal = ThemePalette::from_config(&self.cfg);
                            tt.show_or_update(
                                &entry_snap.tooltip,
                                anchor_rc,
                                mon_bounds,
                                scale,
                                prefer_above,
                                &pal,
                                self.cfg.is_dark(),
                            );
                        }
                    }
                } else if popup_open_sent {
                    if let Some(sent_at) = popup_open_sent_at {
                        if now.duration_since(sent_at) >= Duration::from_millis(90) {
                            let popped_hwnd = self
                                .tray_hover
                                .as_ref()
                                .and_then(|s| {
                                    find_new_tray_owner_popup(
                                        entry_snap.owner_hwnd,
                                        &s.pre_existing_popups,
                                    )
                                });
                            if let Some(pop_h) = popped_hwnd {
                                let mut prc = RECT::default();
                                if unsafe {
                                    windows::Win32::UI::WindowsAndMessaging::GetWindowRect(
                                        pop_h, &mut prc,
                                    )
                                    .is_ok()
                                } {
                                    if let Some(s) = &mut self.tray_hover {
                                        s.popup_rc = Some(prc);
                                        if s.aim_anchor.is_none() {
                                            let mut apt = POINT::default();
                                            unsafe {
                                                let _ = GetCursorPos(&mut apt);
                                            }
                                            s.aim_anchor = Some(apt);
                                            s.aim_until = Some(now + Duration::from_millis(380));
                                        }
                                    }
                                }
                                if let Some(tt) = &mut self.tray_tooltip {
                                    tt.hide();
                                }
                            } else if !entry_snap.tooltip.trim().is_empty() {
                                if let Some(tt) = &mut self.tray_tooltip {
                                    let pal = ThemePalette::from_config(&self.cfg);
                                    tt.show_or_update(
                                        &entry_snap.tooltip,
                                        anchor_rc,
                                        mon_bounds,
                                        scale,
                                        prefer_above,
                                        &pal,
                                        self.cfg.is_dark(),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some((_, since)) = self.tray_neighbor_dwell {
            if now.duration_since(since) >= Duration::from_millis(140) {
                if let Some((next_args, _)) = self.tray_neighbor_dwell.take() {
                    let mut pt_now = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt_now);
                    }
                    let inside_tray_popup = self.tray_hover.as_ref().is_some_and(|sess| {
                        cursor_inside_tray_owner_popup(
                            sess.entry.owner_hwnd,
                            &sess.pre_existing_popups,
                            pt_now,
                        )
                    });
                    if !inside_tray_popup {
                        if let Some(s) = &mut self.tray_hover {
                            s.aim_until = None;
                        }
                        self.update_tray_hover(Some(next_args));
                    }
                }
            }
        }

        let tray_hover_popup = self.tray_hover.as_ref().map(|session| {
            let rect = session.anchor_rc;
            (
                session.entry.owner_hwnd,
                POINT {
                    x: (rect.left + rect.right) / 2,
                    y: (rect.top + rect.bottom) / 2,
                },
                &session.pre_existing_popups,
            )
        });
        let prev_external_fg = self.last_external_fg.map(|(h, _)| HWND(h as *mut _));
        let overflow_open_idle = self
            .tray_overflow
            .as_ref()
            .is_some_and(|popup| popup.visible && !popup.pending_click_close);
        sync_tray_popup_layers(
            !screenshot_active && self.bars_active(),
            tray_hover_popup,
            prev_external_fg,
            overflow_open_idle,
            |hwnd| {
                self.bars.iter().any(|bar| hwnd == bar.overlay_hwnd || hwnd == bar.backdrop_hwnd)
                    || self.tray_proxy.as_ref().is_some_and(|proxy| hwnd == proxy.hwnd)
                    || self.tray_overflow.as_ref().is_some_and(|popup| hwnd == popup.hwnd)
                    || self.tray_tooltip.as_ref().is_some_and(|popup| hwnd == popup.hwnd)
            },
        );
        if self.cfg.hide_native_taskbar && self.bars_active() {
            let mut docked_moved = false;
            if let Some((right, top, height, _)) = self.last_plugin_slot {
                if self.plugins.sync_docked_position(right, top, height) {
                    docked_moved = true;
                    if let Some(proxy) = &self.tray_proxy {
                        proxy.sync_plugin_clip();
                    }
                }
            }
            if docked_moved
                || now.duration_since(self.last_host_anchor_check_at) >= Duration::from_millis(500)
            {
                self.last_host_anchor_check_at = now;
                self.ensure_host_overlay_below_anchor_with_screenshot(screenshot_active);
            }
        }

        if self.cfg.show_thumbnails {
            if screenshot_active || self.any_flyout_blocks_thumbnails() {
                if self.hover_thumb_since.is_some()
                    || self.thumbnails.as_ref().map(|t| t.visible).unwrap_or(false)
                {
                    self.hide_thumbnails_immediately();
                }
            } else {
                if let Some((b_idx, s_idx, since)) = self.hover_thumb_since {
                    let delay = Duration::from_millis(self.cfg.thumb_hover_delay_ms.clamp(50, 1500).into());
                    if now.duration_since(since) >= delay {
                        self.hover_thumb_since = None;
                        if self.bars.get(b_idx).is_some_and(|b| b.hovered_slot == Some(s_idx)) {
                            self.show_thumbnail_for_slot(b_idx, s_idx);
                        }
                    }
                }
                if let Some((b_idx, s_idx, since)) = self.thumb_neighbor_dwell {
                    if now.duration_since(since) >= Duration::from_millis(140) {
                        let mut pt = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut pt);
                        }
                        let in_thumb = self
                            .thumbnails
                            .as_ref()
                            .is_some_and(|t| t.contains_or_near_screen_pt(pt, 14));
                        if in_thumb {
                            self.thumb_neighbor_dwell = None;
                        } else if self.bars.get(b_idx).is_some_and(|b| b.hovered_slot == Some(s_idx)) {
                            self.thumb_neighbor_dwell = None;
                            let can_preview = self
                                .bars
                                .get(b_idx)
                                .and_then(|b| b.entries.get(s_idx))
                                .is_some_and(|e| !e.windows.is_empty());
                            if can_preview {
                                self.show_thumbnail_for_slot(b_idx, s_idx);
                            } else {
                                self.hide_thumbnails_immediately();
                            }
                        } else {
                            self.thumb_neighbor_dwell = None;
                        }
                    }
                }
                if let Some(grace_until) = self.thumb_grace_until {
                    if now >= grace_until {
                        self.thumb_grace_until = None;
                        let mut pt = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut pt);
                        }
                        let in_thumb = self
                            .thumbnails
                            .as_ref()
                            .map(|t| t.contains_or_near_screen_pt(pt, 14))
                            .unwrap_or(false);
                        let hovering_source_slot = self.bars.iter().enumerate().any(|(bi, b)| {
                            self.thumb_source_bar == Some(bi)
                                && b.hovered_slot.is_some_and(|si| {
                                    b.entries.get(si).map(|e| &e.key) == self.thumb_source_key.as_ref()
                                })
                        });
                        let toward_up = self.cfg.bar_edge != BarEdge::Top;
                        let in_active_corridor = !in_thumb
                            && self
                                .thumbnails
                                .as_ref()
                                .and_then(|t| t.screen_rect())
                                .zip(self.thumb_aim_anchor)
                                .is_some_and(|(rc, anchor)| {
                                    self.thumb_aim_until.is_some_and(|u| now <= u)
                                        && point_in_vertical_aim_corridor(pt, anchor, rc, toward_up, 14)
                                });
                        if in_active_corridor {
                            self.thumb_grace_until = Some(now + Duration::from_millis(140));
                        } else if !in_thumb && !hovering_source_slot {
                            self.clear_thumb_tracking();
                            if let Some(th) = &mut self.thumbnails {
                                th.hide();
                            }
                        }
                    }
                }
            }
        }

        if self.cfg.auto_hide && self.bars_active() && !screenshot_active {
            let animate_reveal = self.cfg.animations_enabled && !self.keep_native_preview;
            let refresh_fg = !self.cfg.auto_hide_excluded_apps.is_empty()
                && now.duration_since(self.last_fg_exe_check_at) >= Duration::from_millis(200);
            if refresh_fg {
                self.last_fg_exe_check_at = now;
            }
            let any_flyout_open = self.open_flyouts != OpenFlyoutFlags::default()
                || self.tray_overflow.as_ref().map(|p| p.visible).unwrap_or(false)
                || self.app_overflow.as_ref().map(|p| p.visible).unwrap_or(false)
                || self.thumbnails.as_ref().map(|t| t.visible).unwrap_or(false)
                || self.hover_thumb_since.is_some()
                || self.thumb_grace_until.is_some()
                || self.thumb_aim_until.is_some_and(|u| now < u);
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let trig_px = self.cfg.auto_hide_trigger_px.clamp(1, 12);
            let show_delay = Duration::from_millis(self.cfg.auto_hide_show_delay_ms as u64);
            let hide_delay = Duration::from_millis(self.cfg.auto_hide_hide_delay_ms as u64);
            let mut any_revealed = false;
            let mut need_render = false;

            let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
            let above_anchor_host = self
                .tray_proxy
                .as_ref()
                .map(|p| p.hwnd)
                .or_else(|| self.plugins.primary_overlay_anchor());
            let fg_is_chrome = self.is_bar_chrome_hwnd(unsafe { GetForegroundWindow() });
            for idx in 0..self.bars.len() {
                if refresh_fg {
                    let mon_copy = self.bars[idx].mon.clone();
                    let fg_exe = crate::native::foreground_exe_name_on_monitor(&mon_copy);
                    self.cached_fg_exe.insert(idx, fg_exe);
                }
                let fg_excluded = self
                    .cached_fg_exe
                    .get(&idx)
                    .and_then(|o| o.as_ref())
                    .map(|exe| {
                        self.cfg
                            .auto_hide_excluded_apps
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(exe))
                    })
                    .unwrap_or(false);
                let fs_active_here = is_fullscreen_active_on_monitor(&self.bars[idx].mon);

                let above_anchor = if idx == proxy_host_idx {
                    above_anchor_host
                } else {
                    None
                };
                let bar = &mut self.bars[idx];
                if bar.hidden_for_fullscreen {
                    bar.auto_hide_hover_since = None;
                    bar.auto_hide_leave_since = None;
                    continue;
                }
                let bounds = bar.layout_bounds;
                let in_mon_x = pt.x >= bounds.left && pt.x <= bounds.right;
                let near_trigger = in_mon_x
                    && match self.cfg.bar_edge {
                        BarEdge::Top => pt.y >= bounds.top && pt.y <= bounds.top + trig_px,
                        BarEdge::Bottom => pt.y <= bounds.bottom && pt.y >= bounds.bottom - trig_px,
                    };
                let band_margin = compute_auto_hide_band_margin_px(
                    bar.bar_h,
                    bar.scale,
                    self.cfg.magnification_enabled,
                    self.cfg.max_zoom_scale,
                    bar.cursor_local.is_some() || bar.hovered_slot.is_some(),
                );
                let near_bar_band = in_mon_x
                    && match self.cfg.bar_edge {
                        BarEdge::Top => {
                            pt.y >= bounds.top && pt.y <= bar.bar_y + bar.bar_h + band_margin
                        }
                        BarEdge::Bottom => {
                            pt.y <= bounds.bottom && pt.y >= bar.bar_y - band_margin
                        }
                    };
                let drag_active = bar.drag_from.is_some() || bar.tray_drag_id.is_some();
                let summoned_focused = bar.fullscreen_summoned_for.is_some() && fg_is_chrome;
                let keep_shown = any_flyout_open || drag_active || summoned_focused;

                if bar.auto_hidden {
                    bar.auto_hide_leave_since = None;
                    if (fg_excluded || fs_active_here) && !keep_shown {
                        bar.auto_hide_hover_since = None;
                        continue;
                    }
                    if keep_shown {
                        bar.auto_hide_hover_since = None;
                        bar.auto_hidden = false;
                        if animate_reveal {
                            bar.auto_hide_slide.snap(1.0);
                            bar.auto_hide_slide.set_target(0.0);
                        } else {
                            bar.auto_hide_slide.snap(0.0);
                            bar.auto_hide_slide.set_target(0.0);
                            bar.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
                        }
                        if idx == proxy_host_idx {
                            if let Some(proxy) = &self.tray_proxy {
                                proxy.set_visible(true);
                                proxy.keep_topmost(true, bar_bottom_visible_hwnd(bar, &self.cfg));
                            }
                        }
                        unsafe {
                            enforce_bar_z_order(bar, &self.cfg, true, above_anchor);
                        }
                        need_render = true;
                        any_revealed = true;
                    } else if near_trigger {
                        let started = *bar.auto_hide_hover_since.get_or_insert(now);
                        if now.duration_since(started) >= show_delay {
                            bar.auto_hide_hover_since = None;
                            bar.auto_hidden = false;
                            if animate_reveal {
                                bar.auto_hide_slide.snap(1.0);
                                bar.auto_hide_slide.set_target(0.0);
                            } else {
                                bar.auto_hide_slide.snap(0.0);
                                bar.auto_hide_slide.set_target(0.0);
                                bar.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
                            }
                            if idx == proxy_host_idx {
                                if let Some(proxy) = &self.tray_proxy {
                                    proxy.set_visible(true);
                                    proxy.keep_topmost(true, bar_bottom_visible_hwnd(bar, &self.cfg));
                                }
                            }
                            unsafe {
                                enforce_bar_z_order(bar, &self.cfg, true, above_anchor);
                            }
                            need_render = true;
                            any_revealed = true;
                        }
                    } else {
                        bar.auto_hide_hover_since = None;
                    }
                } else {
                    bar.auto_hide_hover_since = None;
                    if keep_shown || near_bar_band {
                        bar.auto_hide_leave_since = None;
                    } else {
                        let left_at = *bar.auto_hide_leave_since.get_or_insert(now);
                        if now.duration_since(left_at) >= hide_delay {
                            bar.auto_hide_leave_since = None;
                            bar.auto_hidden = true;
                            unsafe {
                                enforce_bar_z_order(bar, &self.cfg, false, None);
                            }
                            if idx == proxy_host_idx {
                                if let Some(proxy) = &self.tray_proxy {
                                    proxy.set_visible(false);
                                }
                            }
                        }
                    }
                }
            }
            if any_revealed {
                self.plugins.keep_above_bar();
                self.wake_vsync();
            }
            if need_render && !self.is_animating {
                self.render_all();
            }
        }
        if self.refresh_live_backdrop_luma(screenshot_active) && !self.is_animating {
            self.render_dirty_bars();
        }
        self.sync_interact_timer();
    }

    fn refresh_live_backdrop_luma(&mut self, screenshot_active: bool) -> bool {
        if screenshot_active
            || self.is_animating
            || !matches!(
                self.cfg.material,
                BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
            )
        {
            return false;
        }
        let any_flyout_open = self.open_flyouts != OpenFlyoutFlags::default()
            || self.tray_overflow.as_ref().is_some_and(|p| p.visible)
            || self.app_overflow.as_ref().is_some_and(|p| p.visible)
            || self.thumbnails.as_ref().is_some_and(|t| t.visible);
        if any_flyout_open {
            return false;
        }
        let now = Instant::now();
        let mut any_changed = false;
        for bar in &mut self.bars {
            if bar.hidden_for_fullscreen
                || bar.auto_hidden
                || !bar.first_frame_presented
                || bar.hovered_slot.is_some()
                || bar.drag_active
                || bar.tray_drag_active
            {
                continue;
            }
            let wait = if bar.live_backdrop_luma.is_none() {
                Duration::from_millis(0)
            } else if bar.backdrop_resample_requested {
                Duration::from_millis(160)
            } else {
                Duration::from_millis(700)
            };
            if bar
                .last_backdrop_sample_at
                .is_some_and(|t| now.duration_since(t) < wait)
            {
                continue;
            }
            bar.last_backdrop_sample_at = Some(now);
            bar.backdrop_resample_requested = false;
            let Some((sx, sy, sw, sh)) = compute_live_bar_sample_rect(
                bar.bar_x,
                bar.bar_y,
                bar.bar_w,
                bar.bar_h,
                bar.scale,
                self.cfg.bar_edge,
                self.cfg.bar_style,
                self.cfg.dock_corner_radius,
            ) else {
                continue;
            };
            let (tint_luma, tint_a) = bar.last_drawn_tint;
            let Some(new_strip) =
                crate::render::sample_live_bar_strip_luma(sx, sy, sw, sh, tint_luma, tint_a)
            else {
                continue;
            };
            let changed = match bar.live_backdrop_luma.as_ref() {
                None => true,
                Some(prev) if prev.len() != new_strip.len() => true,
                Some(prev) => {
                    let mut diff = false;
                    for (i, (&p, &n)) in prev.iter().zip(new_strip.iter()).enumerate() {
                        if (p - n).abs() > 0.04 {
                            diff = true;
                            break;
                        }
                        let surf = (n * (1.0 - tint_a) + tint_luma * tint_a).clamp(0.0, 1.0);
                        let prev_dark = bar.segment_dark_backdrop[i];
                        let next_dark = resolve_bar_dark_backdrop(
                            self.cfg.material,
                            self.cfg.is_dark(),
                            Some(surf),
                            prev_dark,
                        );
                        if next_dark != prev_dark {
                            diff = true;
                            break;
                        }
                    }
                    diff
                }
            };
            bar.live_backdrop_luma = Some(new_strip);
            if changed {
                bar.needs_render = true;
                any_changed = true;
            }
        }
        any_changed
    }

    fn refresh_native_app_order(&mut self) {
        if self.bars.iter().any(|bar| bar.drag_from.is_some()) {
            return;
        }
        if let Some(receiver) = &self.native_order_refresh {
            match receiver.try_recv() {
                Ok(order) if !order.is_empty() => self.native_app_order = order,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                _ => {}
            }
            self.native_order_refresh = None;
        }

        // Coalesce shell window changes and catch reorderings that do not generate one.
        let age = self.native_order_requested_at.elapsed();
        let periodic_interval = if self.cfg.hide_native_taskbar {
            Duration::from_secs(60)
        } else {
            Duration::from_secs(12)
        };
        if age >= periodic_interval
            || (self.native_order_dirty && age >= Duration::from_millis(800))
        {
            if let Some(receiver) = native_order::request() {
                self.native_order_refresh = Some(receiver);
                self.native_order_requested_at = Instant::now();
                self.native_order_dirty = false;
            }
        }
    }

    fn schedule_next_clock_timer(&self) {
        if self.main_hwnd.0.is_null() {
            return;
        }
        let st = unsafe { GetLocalTime() };
        let delay = compute_next_clock_timer_delay_ms(&st);
        unsafe {
            let _ = SetTimer(self.main_hwnd, CLOCK_TIMER_ID, delay, None);
        }
    }

    fn sync_clock_if_changed(&mut self, force_render_now: bool) -> bool {
        let st = unsafe { GetLocalTime() };
        let key = taskbar_clock_key(&self.cfg, &st);
        let sec_key = (st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
        if sec_key != self.last_clock_second_key {
            self.last_clock_second_key = sec_key;
            self.pending_cmds.push(BarCommand::ClockSecondTick);
        }
        let mut clock_dirty = false;
        for bar in &mut self.bars {
            if self.cfg.clock_scope.visible_on(bar.mon.is_primary) && bar.cached_clock_key != key {
                bar.needs_render = true;
                clock_dirty = true;
            }
        }
        if clock_dirty && (force_render_now || !self.is_animating) {
            self.render_dirty_bars();
        }
        clock_dirty
    }

    fn slow_tick(&mut self) {
        crate::native::poll_hotkey_resync();
        let task_view_was_visible = native_task_view_visible();
        refresh_native_task_view_visibility();
        if native_task_view_visible() != task_view_was_visible {
            for bar in self.bars.iter_mut().filter(|bar| bar.mon.is_primary) {
                bar.needs_render = true;
            }
        }
        if !self.cfg.hide_native_taskbar && crate::native::has_active_native_takeover_state() {
            let _ = crate::native::restore_native_taskbar_if_taken_over();
        }
        let screenshot_active = if self.bars_active() {
            crate::native::is_screenshot_overlay_active()
        } else {
            false
        };
        self.ensure_host_overlay_below_anchor_with_screenshot(screenshot_active);
        if self.is_animating {
            return;
        }
        if !self.bars_active() {
            return;
        }
        let mut need_render = self.sync_fullscreen_visibility();
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let any_visible = self
            .bars
            .get(host_idx)
            .or_else(|| self.bars.first())
            .is_some_and(|b| !b.hidden_for_fullscreen && !b.auto_hidden);

        if self.cfg.hide_native_taskbar {
            enforce_native_taskbar_hidden();
            if !self.proxy_rebroadcast_after_geom {
                if let Some(proxy) = &self.tray_proxy {
                    let _ = proxy.rebroadcast_taskbar_created_once();
                    if proxy.is_startup_broadcast_done() {
                        self.proxy_rebroadcast_after_geom = true;
                    }
                }
            }
            if self.proxy_rebroadcast_after_geom {
                if let Some(proxy) = &self.tray_proxy {
                    let _ = proxy.retry_missing_promoted_icons();
                }
            }
            let pmon = self.bars.get(host_idx).or_else(|| self.bars.first()).map(|b| b.mon.clone());
            let proxy_hwnd = self.tray_proxy.as_ref().map(|p| p.hwnd);
            self.plugins
                .set_diag_tray_count(self.tray_proxy.as_ref().map(|p| p.icon_count()).unwrap_or(0));
            let pw = self.plugins.scan_and_adopt(
                self.main_hwnd,
                proxy_hwnd,
                pmon.as_ref(),
                self.cfg.bar_edge,
            );
            if pw != self.plugin_width_px {
                self.plugin_width_px = pw;
                self.last_plugin_slot = None;
                need_render = true;
            }
            if let Some((right, top, height, _)) = self.last_plugin_slot {
                self.plugins.sync_docked_position(right, top, height);
            }
            if let Some(proxy) = &self.tray_proxy {
                proxy.sync_plugin_clip();
            }
            if any_visible && !screenshot_active {
                self.plugins.keep_above_bar();
            }
        }

        let _ = self.sync_clock_if_changed(false);

        self.refresh_native_app_order();
        self.refresh_entries();
        self.sync_tray_partition();
        if self.refresh_live_backdrop_luma(screenshot_active) {
            need_render = true;
        }
        if need_render {
            self.render_all();
        } else {
            self.render_dirty_bars();
        }
        let above_anchor_now = self.host_overlay_above_anchor();
        let any_flyout_open = self.open_flyouts != OpenFlyoutFlags::default()
            || self.tray_overflow.as_ref().map(|p| p.visible).unwrap_or(false)
            || self.app_overflow.as_ref().map(|p| p.visible).unwrap_or(false);
        if any_visible && !screenshot_active && !any_flyout_open && self.bars_active() {
            let host_bar_ref = self.bars.get(host_idx).or_else(|| self.bars.first());
            let bar_protected = host_bar_ref.is_some_and(|hb| {
                let bar_rc = RECT {
                    left: hb.bar_x,
                    top: hb.bar_y,
                    right: hb.bar_x + hb.bar_w,
                    bottom: hb.bar_y + hb.bar_h,
                };
                crate::native::has_protected_topmost_above(hb.overlay_hwnd, bar_rc)
            });
            if !bar_protected {
                if let (Some(proxy), Some(hb)) = (&self.tray_proxy, host_bar_ref) {
                    let now = Instant::now();
                    let stuck_pids = self.plugins.retryable_stuck_pids(now);
                    if !stuck_pids.is_empty() {
                        if proxy.ensure_findwindow_topmost() {
                            let (sent, denied) = TrayProxy::notify_pids_taskbar_created(&stuck_pids);
                            self.plugins.record_reattach_delivery(&stuck_pids, now, sent, denied);
                        } else {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(hb, &self.cfg));
                            unsafe {
                                enforce_bar_z_order(hb, &self.cfg, true, above_anchor_now);
                            }
                        }
                    } else {
                        let ov_vis = unsafe { IsWindowVisible(hb.overlay_hwnd).as_bool() };
                        let want_bd = bar_needs_backdrop_host(&self.cfg)
                            && hb.rounded_backdrop.is_some();
                        let bd_mismatch = want_bd
                            && unsafe {
                                !IsWindowVisible(hb.backdrop_hwnd).as_bool()
                                    || GetWindow(hb.overlay_hwnd, GW_HWNDNEXT).unwrap_or_default() != hb.backdrop_hwnd
                            };
                        let proxy_lost_fw = !proxy.is_findwindow_winner();
                        let proxy_z_mismatch = unsafe {
                            IsWindowVisible(proxy.hwnd).as_bool()
                                && GetWindow(proxy.hwnd, GW_HWNDNEXT).unwrap_or_default() != hb.overlay_hwnd
                        };
                        if !ov_vis || bd_mismatch || proxy_lost_fw || proxy_z_mismatch {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(hb, &self.cfg));
                            unsafe {
                                enforce_bar_z_order(hb, &self.cfg, true, above_anchor_now);
                            }
                        }
                    }
                } else if let (Some(hb), Some(ah)) = (host_bar_ref, above_anchor_now) {
                    unsafe {
                        enforce_bar_z_order(hb, &self.cfg, true, Some(ah));
                    }
                }
            }
        } else if any_visible && !screenshot_active && any_flyout_open && self.bars_active() {
            let host_bar_ref = self.bars.get(host_idx).or_else(|| self.bars.first());
            if let (Some(hb), Some(anchor)) = (host_bar_ref, above_anchor_now) {
                if unsafe {
                    IsWindow(anchor).as_bool()
                        && IsWindowVisible(anchor).as_bool()
                        && (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
                } && crate::native::pick_lower_in_z_order(anchor, hb.overlay_hwnd) == anchor
                {
                    unsafe {
                        let _ = SetWindowPos(
                            hb.overlay_hwnd,
                            anchor,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                        );
                        if bar_needs_backdrop_host(&self.cfg)
                            && hb.rounded_backdrop.is_some()
                            && IsWindowVisible(hb.backdrop_hwnd).as_bool()
                        {
                            let _ = SetWindowPos(
                                hb.backdrop_hwnd,
                                hb.overlay_hwnd,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                            );
                        }
                    }
                }
            }
        }
    }

    pub fn invalidate_wallpaper_cache(&mut self) {
        for b in &mut self.bars {
            b.mica_wallpaper = None;
            b.wallpaper_luma = None;
            b.live_backdrop_luma = None;
            b.backdrop_resample_requested = true;
            b.needs_render = true;
        }
    }

    pub fn extend_fullscreen_transition_grace(&mut self, duration: Duration) {
        let next = Instant::now() + duration;
        self.fullscreen_transition_grace_until = Some(
            self.fullscreen_transition_grace_until
                .map_or(next, |prev| prev.max(next)),
        );
    }

    pub fn bar_overlay_hwnd_at_screen_point(&self, pt: POINT) -> Option<HWND> {
        self.bars.iter().find_map(|bar| {
            let vis = !bar.hidden_for_fullscreen && !bar.auto_hidden;
            if !vis || !unsafe { IsWindowVisible(bar.overlay_hwnd).as_bool() } {
                return None;
            }
            let in_bar = pt.x >= bar.bar_x
                && pt.x < bar.bar_x + bar.bar_w
                && pt.y >= bar.bar_y
                && pt.y < bar.bar_y + bar.bar_h;
            if in_bar {
                return Some(bar.overlay_hwnd);
            }
            let sc = bar.scale.max(1.0);
            let lx = (pt.x - bar.ov_x) as f32 / sc;
            let ly = (pt.y - bar.ov_y) as f32 / sc;
            let in_slot = bar.slots.iter().any(|slot| {
                lx >= slot.hit_rect.left as f32
                    && lx <= slot.hit_rect.right as f32
                    && ly >= slot.hit_rect.top as f32
                    && ly <= slot.hit_rect.bottom as f32
            });
            if in_slot {
                Some(bar.overlay_hwnd)
            } else {
                None
            }
        })
    }

    pub fn active_fullscreen_monitor(&self) -> Option<MonitorDesc> {
        if !self.cfg.fullscreen_avoidance {
            return None;
        }
        self.bars
            .iter()
            .find(|b| crate::native::active_fullscreen_hwnd_on_monitor_ex(&b.mon, false).is_some())
            .map(|b| b.mon.clone())
    }

    pub fn activate_bar_overlay(&mut self, bar_ov: HWND) -> bool {
        if bar_ov.0.is_null()
            || !unsafe { IsWindow(bar_ov).as_bool() && IsWindowVisible(bar_ov).as_bool() }
        {
            return false;
        }
        self.sync_host_z_anchor_atomics();
        self.extend_fullscreen_transition_grace(Duration::from_millis(350));
        let ok = unsafe {
            if GetForegroundWindow() == bar_ov {
                true
            } else {
                let _ = SetForegroundWindow(bar_ov);
                if GetForegroundWindow() == bar_ov {
                    true
                } else {
                    force_activate_window(bar_ov)
                }
            }
        };
        self.ensure_host_overlay_below_anchor();
        ok
    }

    pub fn has_fullscreen_summoned_bar(&self) -> bool {
        self.bars.iter().any(|b| b.fullscreen_summoned_for.is_some())
    }

    pub fn fullscreen_summoned_overlay_hwnd(&self, prefer_pt: Option<POINT>) -> Option<HWND> {
        if let Some(pt) = prefer_pt {
            if let Some(matched) = self.bars.iter().find(|b| {
                b.fullscreen_summoned_for.is_some()
                    && pt.x >= b.mon.bounds.left
                    && pt.x < b.mon.bounds.right
                    && pt.y >= b.mon.bounds.top
                    && pt.y < b.mon.bounds.bottom
                    && unsafe { IsWindowVisible(b.overlay_hwnd).as_bool() }
            }) {
                return Some(matched.overlay_hwnd);
            }
        }
        self.bars
            .iter()
            .find(|b| {
                b.fullscreen_summoned_for.is_some()
                    && unsafe { IsWindowVisible(b.overlay_hwnd).as_bool() }
            })
            .map(|b| b.overlay_hwnd)
    }

    pub fn wake_for_shell_hotkey(&mut self, target_mon: Option<&MonitorDesc>) {
        if !self.bars_active() {
            return;
        }
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let above_anchor_host = self
            .tray_proxy
            .as_ref()
            .map(|p| p.hwnd)
            .or_else(|| self.plugins.primary_overlay_anchor());
        let now = Instant::now();
        let allow_auto_wake = self.cfg.auto_hide && self.cfg.auto_hide_wake_on_win_key;
        let mut any_revealed = false;
        let mut indices_to_render = Vec::new();
        for idx in 0..self.bars.len() {
            let matches_mon = target_mon.is_none_or(|m| m.handle == self.bars[idx].mon.handle);
            let active_fs = if self.cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor(&self.bars[idx].mon)
            } else {
                None
            };
            let prev_fs_still = self.bars[idx]
                .fullscreen_summoned_for
                .or(self.bars[idx].last_fullscreen_hwnd)
                .filter(|&raw| {
                    raw != 0
                        && crate::native::is_summoned_fullscreen_hwnd_alive_on_monitor(
                            HWND(raw as *mut _),
                            &self.bars[idx].mon,
                        )
                });
            let fs_hwnd = active_fs.map(|h| h.0 as isize).or(prev_fs_still);
            let is_fs_target = should_wake_bar_for_shell_hotkey(
                matches_mon,
                self.bars[idx].hidden_for_fullscreen,
                active_fs.is_some(),
                fs_hwnd.is_some(),
            );

            if is_fs_target {
                let was_hidden = self.bars[idx].hidden_for_fullscreen || self.bars[idx].auto_hidden;
                self.bars[idx].last_fullscreen_hwnd = fs_hwnd;
                self.bars[idx].fullscreen_summoned_for = fs_hwnd.or(Some(0));
                self.bars[idx].hidden_for_fullscreen = false;
                self.bars[idx].fullscreen_detected_since = None;
                self.bars[idx].auto_hide_hover_since = None;
                self.bars[idx].auto_hide_leave_since = Some(now);
                self.bars[idx].auto_hidden = false;
                if was_hidden && self.cfg.auto_hide && self.cfg.animations_enabled {
                    self.bars[idx].auto_hide_slide.snap(1.0);
                    self.bars[idx].auto_hide_slide.set_target(0.0);
                } else {
                    self.bars[idx].auto_hide_slide.snap(0.0);
                    self.bars[idx].auto_hide_slide.set_target(0.0);
                    self.bars[idx]
                        .surface
                        .set_visual_transform(1.0, 0.0, 0.0, 1.0);
                    let _ = self.bars[idx].surface.commit_transform();
                }
                if was_hidden || active_fs.is_some() {
                    indices_to_render.push(idx);
                    any_revealed = true;
                }
            } else if allow_auto_wake && !self.bars[idx].hidden_for_fullscreen {
                let bar = &mut self.bars[idx];
                bar.auto_hide_hover_since = None;
                bar.auto_hide_leave_since = Some(now);
                if bar.auto_hidden {
                    bar.auto_hidden = false;
                    if self.cfg.animations_enabled {
                        bar.auto_hide_slide.snap(1.0);
                        bar.auto_hide_slide.set_target(0.0);
                    } else {
                        bar.auto_hide_slide.snap(0.0);
                        bar.auto_hide_slide.set_target(0.0);
                        bar.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
                    }
                    indices_to_render.push(idx);
                    any_revealed = true;
                }
            }
        }
        for idx in &indices_to_render {
            let idx = *idx;
            self.render_bar(idx);
            let bar = &self.bars[idx];
            let above_anchor = if idx == proxy_host_idx { above_anchor_host } else { None };
            if idx == proxy_host_idx {
                if let Some(proxy) = &self.tray_proxy {
                    proxy.set_visible(true);
                    proxy.keep_topmost(true, bar_bottom_visible_hwnd(bar, &self.cfg));
                }
            }
            unsafe {
                enforce_bar_z_order(bar, &self.cfg, true, above_anchor);
            }
            self.bars[idx].needs_render = true;
        }
        if any_revealed {
            self.extend_fullscreen_transition_grace(Duration::from_millis(360));
            self.plugins.keep_above_bar();
            self.wake_vsync();
            self.render_all();
        }
    }

    pub fn build_ime_menu_request(&self, anchor: POINT, align_bottom: bool) -> Option<ContextMenuRequest> {
        let lang = Lang::resolve(self.cfg.language);
        let s = strings(lang);
        let profiles = list_ime_profiles_for_menu_ordered(false, &self.cfg.ime_order);
        if profiles.is_empty() {
            return None;
        }
        let mut items: Vec<ContextMenuEntry> = profiles
            .into_iter()
            .map(|prof| {
                let active = prof.is_active;
                let desc = prof.description.clone();
                ContextMenuEntry::Item {
                    label: desc,
                    icon: MenuIcon::Glyph("\u{E765}"),
                    danger: false,
                    checked: active,
                    action: ContextMenuAction::ActivateImeProfile(prof),
                }
            })
            .collect();
        items.push(ContextMenuEntry::Separator);
        items.push(ContextMenuEntry::Item {
            label: s.ime_menu_manage.to_string(),
            icon: MenuIcon::Glyph("\u{E713}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenFluentSettings(SettingsTab::Ime),
        });
        items.push(ContextMenuEntry::Item {
            label: s.ime_settings_lang.to_string(),
            icon: MenuIcon::Glyph("\u{E774}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenUri("ms-settings:regionlanguage"),
        });
        Some(ContextMenuRequest {
            anchor,
            align_bottom,
            items,
        })
    }

    pub fn is_bar_chrome_hwnd(&self, candidate: HWND) -> bool {
        if candidate.0.is_null() {
            return false;
        }
        if candidate == self.main_hwnd
            || self
                .bars
                .iter()
                .any(|b| b.overlay_hwnd == candidate || b.backdrop_hwnd == candidate)
            || self.tray_proxy.as_ref().is_some_and(|p| p.hwnd == candidate)
            || self.tray_overflow.as_ref().is_some_and(|p| p.hwnd == candidate)
            || self.app_overflow.as_ref().is_some_and(|p| p.hwnd == candidate)
            || self.thumbnails.as_ref().is_some_and(|t| t.hwnd == candidate)
            || self.tray_tooltip.as_ref().is_some_and(|t| t.hwnd == candidate)
        {
            return true;
        }
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(candidate, Some(&mut pid));
            if pid != 0 && pid == std::process::id() {
                let mut cls = [0u16; 64];
                let n = GetClassNameW(candidate, &mut cls);
                let cname = String::from_utf16_lossy(&cls[..n as usize]);
                return cname != "FluentBarSettingsV3";
            }
        }
        false
    }

    fn classify_click_activation_region(
        &self,
        bar: &BarViewState,
        lx: f32,
        ly: f32,
    ) -> BarClickActivationRegion {
        if bar.tray_rects.iter().any(|(r, _)| r.contains(lx, ly)) {
            return BarClickActivationRegion::TrayIcon;
        }
        if bar.slots.iter().any(|slot| {
            lx >= slot.hit_rect.left as f32
                && lx <= slot.hit_rect.right as f32
                && ly >= slot.hit_rect.top as f32
                && ly <= slot.hit_rect.bottom as f32
        }) {
            return BarClickActivationRegion::AppSlot;
        }
        if (bar.ime_mode_rect.w > 0.0 && bar.ime_mode_rect.contains(lx, ly))
            || (bar.ime_brand_rect.w > 0.0 && bar.ime_brand_rect.contains(lx, ly))
        {
            return BarClickActivationRegion::ImeControl;
        }
        if bar.show_desktop_rect.w > 0.0 && bar.show_desktop_rect.contains(lx, ly) {
            return BarClickActivationRegion::ShowDesktop;
        }
        if bar.start_rect.contains(lx, ly)
            || (bar.search_rect.w > 0.0 && bar.search_rect.contains(lx, ly))
            || (bar.task_view_rect.w > 0.0 && bar.task_view_rect.contains(lx, ly))
            || (bar.app_overflow_rect.w > 0.0 && bar.app_overflow_rect.contains(lx, ly))
            || (bar.tray_overflow_rect.w > 0.0 && bar.tray_overflow_rect.contains(lx, ly))
            || (bar.sys_monitor_rect.w > 0.0 && bar.sys_monitor_rect.contains(lx, ly))
            || (bar.qs_capsule_rect.w > 0.0 && bar.qs_capsule_rect.contains(lx, ly))
            || (bar.clock_rect.w > 0.0 && bar.clock_rect.contains(lx, ly))
            || (bar.notif_rect.w > 0.0 && bar.notif_rect.contains(lx, ly))
        {
            return BarClickActivationRegion::FlyoutButton;
        }
        BarClickActivationRegion::Blank
    }

    fn handle_window_pos_changing(&self, hwnd: HWND, lparam: LPARAM) {
        if lparam.0 == 0 {
            return;
        }
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        if !self.bars.get(host_idx).is_some_and(|b| b.overlay_hwnd == hwnd) {
            return;
        }
        let Some(anchor) = self.host_overlay_above_anchor() else {
            return;
        };
        unsafe {
            if !IsWindow(anchor).as_bool()
                || !IsWindowVisible(anchor).as_bool()
                || (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) == 0
            {
                return;
            }
            let wp = &mut *(lparam.0 as *mut WINDOWPOS);
            let insert_after_above_anchor = !wp.hwndInsertAfter.0.is_null()
                && wp.hwndInsertAfter != HWND_TOPMOST
                && wp.hwndInsertAfter != HWND_NOTOPMOST
                && wp.hwndInsertAfter != HWND_BOTTOM
                && wp.hwndInsertAfter != hwnd
                && IsWindow(wp.hwndInsertAfter).as_bool()
                && crate::native::pick_lower_in_z_order(anchor, wp.hwndInsertAfter) == anchor;
            if should_clamp_overlay_insert_after(
                wp.hwndInsertAfter.0 as isize,
                wp.flags.0,
                anchor.0 as isize,
                hwnd.0 as isize,
                insert_after_above_anchor,
            ) {
                wp.hwndInsertAfter = anchor;
            }
        }
    }

    fn handle_mouse_activate(&mut self, hwnd: HWND, lparam: LPARAM) -> LRESULT {
        let mouse_msg = ((lparam.0 >> 16) & 0xFFFF) as u32;
        let cur_fg = unsafe { GetForegroundWindow() };
        let fg_is_external = !cur_fg.0.is_null() && !self.is_bar_chrome_hwnd(cur_fg);
        let clicked_bar = self.bars.iter().find(|b| b.overlay_hwnd == hwnd);
        let fullscreen_summoned = clicked_bar.is_some_and(|b| b.fullscreen_summoned_for.is_some());
        let any_fs_context = fullscreen_summoned
            || clicked_bar.is_some_and(|b| !b.hidden_for_fullscreen && b.last_fullscreen_hwnd.is_some());
        if fullscreen_summoned {
            self.extend_fullscreen_transition_grace(Duration::from_millis(350));
        }
        let (region, target_already_foreground) =
            if let Some(bar) = self.bars.iter().find(|b| b.overlay_hwnd == hwnd) {
                let mut pt = POINT::default();
                if unsafe { GetCursorPos(&mut pt).is_ok() } {
                    let lx = (pt.x - bar.ov_x) as f32 / bar.scale.max(1.0);
                    let ly = (pt.y - bar.ov_y) as f32 / bar.scale.max(1.0);
                    let region = self.classify_click_activation_region(bar, lx, ly);
                    let already_fg = if !fg_is_external {
                        false
                    } else {
                        match region {
                            BarClickActivationRegion::TrayIcon => bar
                                .tray_rects
                                .iter()
                                .find(|(r, _)| r.contains(lx, ly))
                                .is_some_and(|(_, ic)| unsafe {
                                    if ic.owner_hwnd == 0 {
                                        return false;
                                    }
                                    let mut owner_pid = 0u32;
                                    let mut fg_pid = 0u32;
                                    windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                                        HWND(ic.owner_hwnd as *mut _),
                                        Some(&mut owner_pid),
                                    );
                                    windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                                        cur_fg,
                                        Some(&mut fg_pid),
                                    );
                                    owner_pid != 0 && fg_pid == owner_pid
                                }),
                            BarClickActivationRegion::AppSlot => bar
                                .slots
                                .iter()
                                .position(|slot| {
                                    lx >= slot.hit_rect.left as f32
                                        && lx <= slot.hit_rect.right as f32
                                        && ly >= slot.hit_rect.top as f32
                                        && ly <= slot.hit_rect.bottom as f32
                                })
                                .and_then(|si| bar.entries.get(si))
                                .is_some_and(|entry| {
                                    matches!(
                                        self.probe_app_slot_click_plan(entry, Some(cur_fg)),
                                        AppSlotClickPlan::Minimize(_)
                                    )
                                }),
                            _ => false,
                        }
                    };
                    (region, already_fg)
                } else {
                    (BarClickActivationRegion::Blank, false)
                }
            } else {
                (BarClickActivationRegion::Blank, false)
            };
        if fg_is_external
            && matches!(
                region,
                BarClickActivationRegion::AppSlot
                    | BarClickActivationRegion::TrayIcon
                    | BarClickActivationRegion::FlyoutButton
            )
        {
            self.fg_before_bar_click = Some((cur_fg.0 as isize, Instant::now()));
        }
        let will_activate = should_activate_bar_for_click_ex(
            region,
            mouse_msg,
            target_already_foreground,
            fullscreen_summoned,
        );
        if will_activate && any_fs_context {
            self.extend_fullscreen_transition_grace(Duration::from_millis(350));
        }
        if will_activate {
            LRESULT(MA_ACTIVATE as isize)
        } else {
            LRESULT(MA_NOACTIVATE as isize)
        }
    }

    pub fn handle_message(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        if msg == WM_APP_OVERFLOW_ACTION {
            self.process_pending_overflow_actions();
            return Some(LRESULT(0));
        }
        if msg == WM_APP_APP_OVERFLOW_ACTION {
            self.process_pending_app_overflow_actions();
            return Some(LRESULT(0));
        }
        if msg == WM_APP_THUMB_CLOSED_WIN {
            self.refresh_entries();
            self.render_all();
            if self.pending_toggle_verify.is_none() {
                unsafe {
                    let _ = SetTimer(self.main_hwnd, FOLLOWUP_REFRESH_TIMER_ID, 150, None);
                }
            }
            return Some(LRESULT(0));
        }
        if msg == WM_APP_THUMB_MOUSE_LEAVE {
            if self.thumbnails.as_ref().is_some_and(|t| t.visible) {
                self.thumb_grace_until = Some(Instant::now() + Duration::from_millis(260));
                self.sync_interact_timer();
            }
            return Some(LRESULT(0));
        }
        if msg == WM_APP_THUMB_RCLICK {
            let req = self.thumbnails.as_mut().and_then(|t| t.take_pending_rclick());
            self.hide_thumbnails_immediately();
            if let Some((target_hwnd, anchor)) = req {
                let s = strings(Lang::resolve(self.cfg.language));
                let is_min = crate::taskbar::is_hwnd_minimized(target_hwnd);
                let can_restore = crate::taskbar::is_hwnd_maximized(target_hwnd) || is_min;
                let mut items = Vec::with_capacity(4);
                if !is_min {
                    items.push(ContextMenuEntry::Item {
                        label: s.ctx_minimize_window.to_string(),
                        icon: MenuIcon::Glyph("\u{E921}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::WindowMinimize(target_hwnd),
                    });
                }
                items.push(ContextMenuEntry::Item {
                    label: if can_restore {
                        s.ctx_restore_window.to_string()
                    } else {
                        s.ctx_maximize_window.to_string()
                    },
                    icon: MenuIcon::Glyph(if can_restore { "\u{E923}" } else { "\u{E922}" }),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::WindowMaximizeOrRestore(target_hwnd),
                });
                items.push(ContextMenuEntry::Separator);
                items.push(ContextMenuEntry::Item {
                    label: s.ctx_close_window.to_string(),
                    icon: MenuIcon::Glyph("\u{F78A}"),
                    danger: true,
                    checked: false,
                    action: ContextMenuAction::CloseAppWindows(vec![target_hwnd]),
                });
                self.pending_cmds.push(BarCommand::ShowContextMenu(ContextMenuRequest {
                    anchor,
                    align_bottom: self.cfg.bar_edge != BarEdge::Top,
                    items,
                }));
            }
            return Some(LRESULT(0));
        }
        if msg == WM_APP_IME_UPDATED {
            if let Some(new_ime) = take_latest_ime_status() {
                if new_ime != self.ime_status {
                    self.ime_status = new_ime;
                    if !self.ime_status.has_mode_button {
                        for bar in &mut self.bars {
                            if bar.hovered_control == Some(BarControlKind::ImeMode) {
                                bar.hovered_control = None;
                            }
                        }
                    }
                    for bar in &mut self.bars {
                        if self.cfg.effective_show_ime(bar.mon.is_primary) {
                            bar.needs_render = true;
                        }
                    }
                    if !self.is_animating {
                        self.render_dirty_bars();
                    }
                }
            }
            return Some(LRESULT(0));
        }
        if msg == WM_APP_FG_CHANGED {
            let fg_now = unsafe { GetForegroundWindow() };
            if !fg_now.0.is_null() && !self.is_bar_chrome_hwnd(fg_now) {
                self.last_external_fg = Some((fg_now.0 as isize, Instant::now()));
            }
            for b in &mut self.bars {
                b.backdrop_resample_requested = true;
            }
            notify_ime_foreground_changed(self.last_external_fg_hwnd());
            let _ = self.sync_fullscreen_visibility();
            return Some(LRESULT(0));
        }
        if msg == WM_APP_BAR_CB && hwnd == self.main_hwnd {
            // ABN_POSCHANGED == 1: re-assert our AppBar band ONLY if another AppBar changed WorkArea.
            if wparam.0 == 1 && is_appbar_registered() && self.is_native_taken_over() {
                if let Some(b0) = self.bars.first() {
                    let rc = RECT {
                        left: b0.bar_x,
                        top: b0.bar_y,
                        right: b0.bar_x + b0.bar_w,
                        bottom: b0.bar_y + b0.bar_h,
                    };
                    if !appbar_workarea_intact(self.cfg.bar_edge, rc) {
                        let _ = register_appbar(self.main_hwnd, self.cfg.bar_edge, rc);
                    }
                }
            }
            return Some(LRESULT(0));
        }
        if msg == self.taskbar_created_msg && self.taskbar_created_msg != 0 && hwnd == self.main_hwnd {
            let recently_recovered = self
                .last_explorer_recovery_at
                .is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
            if !recently_recovered {
                self.last_explorer_recovery_at = Some(Instant::now());
                if self.is_native_taken_over() {
                    let has_visible_native = crate::native::find_native_taskbars()
                        .iter()
                        .any(|&b| unsafe { IsWindowVisible(b).as_bool() });
                    if has_visible_native {
                        let _ = self.commit_native_takeover(true);
                    }
                    if let Some(proxy) = &self.tray_proxy {
                        proxy.reset_harvest_for_explorer_restart();
                    }
                    let cfg = self.cfg.clone();
                    if self.engine.is_device_lost() || self.monitors_layout_changed(&cfg) {
                        let _ = self.rebuild_monitors(&cfg);
                    } else {
                        self.refresh_in_place_after_system_event();
                    }
                }
                self.pending_cmds.push(BarCommand::ExplorerRestarted);
            }
            return Some(LRESULT(0));
        }
        if msg == self.shell_hook_msg && self.shell_hook_msg != 0 {
            let code = wparam.0;
            if matches!(code, HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED) {
                self.native_order_dirty = true;
            }
            if code == HSHELL_FLASH {
                self.flashing.insert(lparam.0);
                self.refresh_entries();
                self.render_all();
            } else if code == HSHELL_REDRAW {
                const SHELL_REDRAW_COALESCE_MS: u64 = 250;
                if self
                    .last_shell_redraw_at
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(SHELL_REDRAW_COALESCE_MS))
                {
                    if self.pending_toggle_verify.is_none() {
                        unsafe {
                            let _ = SetTimer(self.main_hwnd, FOLLOWUP_REFRESH_TIMER_ID, 250, None);
                        }
                    }
                } else {
                    self.last_shell_redraw_at = Some(Instant::now());
                    self.refresh_entries();
                    if !self.is_animating {
                        self.render_dirty_bars();
                    }
                }
            } else if matches!(
                code,
                HSHELL_WINDOWCREATED
                    | HSHELL_WINDOWDESTROYED
                    | HSHELL_ACTIVATESHELLWINDOW
                    | HSHELL_WINDOWACTIVATED
                    | HSHELL_RUDEAPPACTIVATED
            ) {
                if code == HSHELL_WINDOWACTIVATED || code == HSHELL_RUDEAPPACTIVATED {
                    self.flashing.remove(&lparam.0);
                    let fg_now = unsafe { GetForegroundWindow() };
                    if !fg_now.0.is_null() && !self.is_bar_chrome_hwnd(fg_now) {
                        self.last_external_fg = Some((fg_now.0 as isize, Instant::now()));
                    }
                    notify_ime_foreground_changed(self.last_external_fg_hwnd());
                    let _ = self.sync_fullscreen_visibility();
                }
                self.refresh_entries();
                if !self.is_animating {
                    self.render_all();
                }
            }
            return Some(LRESULT(0));
        }

        match msg {
            WM_MOUSEACTIVATE => Some(self.handle_mouse_activate(hwnd, lparam)),
            WM_NCHITTEST => {
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.hit_test_overflow_nchittest(hwnd, sx, sy)
            }
            WM_TIMER => {
                if wparam.0 == SLOW_TIMER_ID {
                    self.slow_tick();
                } else if wparam.0 == CLOCK_TIMER_ID {
                    self.schedule_next_clock_timer();
                    let volume_osd_expired = self.vol_osd_until.is_some_and(|until| Instant::now() >= until);
                    if volume_osd_expired {
                        self.vol_osd_until = None;
                    }
                    let _ = self.sync_clock_if_changed(true);
                    if volume_osd_expired {
                        for bar in &mut self.bars {
                            bar.needs_render = true;
                        }
                        self.render_dirty_bars();
                    }
                } else if wparam.0 == INTERACT_TIMER_ID {
                    self.interact_tick();
                } else if wparam.0 == FOLLOWUP_REFRESH_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, FOLLOWUP_REFRESH_TIMER_ID);
                    }
                    if let Some(pv) = self.pending_toggle_verify.take() {
                        let th = HWND(pv.hwnd as *mut _);
                        if unsafe { IsWindow(th).as_bool() } {
                            let need_retry = if pv.expect_minimize {
                                unsafe { IsWindowVisible(th).as_bool() && !IsIconic(th).as_bool() }
                            } else {
                                let cur_fg = unsafe { GetForegroundWindow() };
                                let still_stuck_fg = cur_fg.0.is_null()
                                    || self.is_bar_chrome_hwnd(cur_fg)
                                    || (pv.prev_fg != 0 && cur_fg.0 as isize == pv.prev_fg);
                                (unsafe { IsIconic(th).as_bool() })
                                    || (still_stuck_fg && !crate::native::is_window_foreground_or_owned(th))
                            };
                            if need_retry {
                                if pv.expect_minimize && pv.retry_stage < 2 {
                                    let use_force = pv.retry_stage >= 1;
                                    let _ = crate::native::force_minimize_window_async(th, use_force);
                                    let next_stage = pv.retry_stage + 1;
                                    let next_delay = if next_stage == 1 { 140 } else { 160 };
                                    self.pending_toggle_verify = Some(PendingToggleVerify {
                                        hwnd: pv.hwnd,
                                        expect_minimize: true,
                                        prev_fg: pv.prev_fg,
                                        retry_stage: next_stage,
                                    });
                                    unsafe {
                                        SetTimer(self.main_hwnd, FOLLOWUP_REFRESH_TIMER_ID, next_delay, None);
                                    }
                                } else if !pv.expect_minimize && pv.retry_stage == 0 {
                                    force_activate_window(th);
                                    self.pending_toggle_verify = Some(PendingToggleVerify {
                                        hwnd: pv.hwnd,
                                        expect_minimize: false,
                                        prev_fg: pv.prev_fg,
                                        retry_stage: 1,
                                    });
                                    unsafe {
                                        SetTimer(self.main_hwnd, FOLLOWUP_REFRESH_TIMER_ID, 160, None);
                                    }
                                }
                            }
                        }
                    }
                    self.refresh_entries();
                    self.render_all();
                } else if wparam.0 == ELEV_FALLBACK_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, ELEV_FALLBACK_TIMER_ID);
                    }
                    if let Some(pe) = self.pending_elev_fallback.take() {
                        let th = HWND(pe.hwnd as *mut _);
                        let target_failed = unsafe {
                            if !IsWindow(th).as_bool() {
                                false
                            } else if pe.expect_minimize {
                                !IsIconic(th).as_bool()
                            } else {
                                let fg = GetForegroundWindow();
                                let root_fg = if !fg.0.is_null() {
                                    GetAncestor(fg, GA_ROOTOWNER)
                                } else {
                                    HWND::default()
                                };
                                IsIconic(th).as_bool() || (fg != th && root_fg != th)
                            }
                        };
                        if target_failed {
                            if pe.attempts < 1 {
                                self.pending_elev_fallback = Some(PendingElevFallback {
                                    attempts: pe.attempts + 1,
                                    ..pe
                                });
                                unsafe {
                                    SetTimer(self.main_hwnd, ELEV_FALLBACK_TIMER_ID, 250, None);
                                }
                            } else {
                                let snap = self.tray_snapshot();
                                if let Some(ti_idx) =
                                    pick_notification_tray_match(&pe.entry_key, &pe.entry_label, &snap)
                                {
                                    forward_tray_mouse(&snap[ti_idx], WM_LBUTTONUP, pe.click_pt);
                                }
                                self.refresh_entries();
                                self.render_all();
                            }
                        } else {
                            self.refresh_entries();
                            self.render_all();
                        }
                    }
                } else if wparam.0 == IME_REFRESH_TIMER_ID {
                    unsafe {
                        let _ = KillTimer(hwnd, IME_REFRESH_TIMER_ID);
                    }
                    let new_ime = self.query_current_ime_status();
                    if new_ime != self.ime_status {
                        self.ime_status = new_ime;
                        if !self.ime_status.has_mode_button {
                            for bar in &mut self.bars {
                                if bar.hovered_control == Some(BarControlKind::ImeMode) {
                                    bar.hovered_control = None;
                                }
                            }
                        }
                        self.ime_refresh_stage = 0;
                        self.render_all();
                    } else {
                        self.ime_refresh_stage = self.ime_refresh_stage.saturating_add(1);
                        if let Some(delay) = next_ime_refresh_delay_ms(self.ime_refresh_stage) {
                            unsafe {
                                let _ = SetTimer(self.main_hwnd, IME_REFRESH_TIMER_ID, delay, None);
                            }
                        }
                    }
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_mouse_move(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                self.handle_mouse_leave(hwnd);
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                self.handle_capture_changed(hwnd);
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_lbutton_down(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_lbutton_dblclk(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                if let Some(bar) = self.bars.iter_mut().find(|b| b.overlay_hwnd == hwnd) {
                    if bar
                        .suppress_lbutton_up_until
                        .take()
                        .is_some_and(|u| Instant::now() < u)
                    {
                        return Some(LRESULT(0));
                    }
                }
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_lbutton_up(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_MBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_mbutton_up(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_rbutton_up(hwnd, x, y);
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                self.handle_wheel(hwnd, delta, x, y);
                Some(LRESULT(0))
            }
            WM_DISPLAYCHANGE => {
                if hwnd != self.main_hwnd {
                    return Some(LRESULT(0));
                }
                let cfg = self.cfg.clone();
                if self.engine.is_device_lost() || self.monitors_layout_changed(&cfg) {
                    self.invalidate_wallpaper_cache();
                    let _ = self.rebuild_monitors(&cfg);
                } else {
                    self.refresh_in_place_after_system_event();
                }
                Some(LRESULT(0))
            }
            WM_DPICHANGED_MSG => {
                let new_dpi = (wparam.0 & 0xFFFF) as u32;
                let dpi_changed = new_dpi >= 96
                    && self
                        .bars
                        .iter()
                        .any(|b| b.overlay_hwnd == hwnd && b.mon.dpi != new_dpi);
                if dpi_changed {
                    self.invalidate_wallpaper_cache();
                    let cfg = self.cfg.clone();
                    let _ = self.rebuild_monitors(&cfg);
                }
                Some(LRESULT(0))
            }
            WM_POWERBROADCAST_MSG => {
                if hwnd == self.main_hwnd
                    && (wparam.0 == PBT_APMRESUMEAUTOMATIC_CODE || wparam.0 == PBT_APMRESUMESUSPEND_CODE)
                {
                    let cfg = self.cfg.clone();
                    if self.engine.is_device_lost() || self.monitors_layout_changed(&cfg) {
                        self.invalidate_wallpaper_cache();
                        let _ = self.rebuild_monitors(&cfg);
                    } else {
                        self.refresh_in_place_after_system_event();
                    }
                    self.pending_cmds.push(BarCommand::SystemResumed);
                }
                Some(LRESULT(0))
            }
            WM_WTSSESSION_CHANGE_MSG => {
                if hwnd == self.main_hwnd
                    && matches!(
                        wparam.0,
                        WTS_CONSOLE_CONNECT_CODE | WTS_REMOTE_CONNECT_CODE | WTS_SESSION_UNLOCK_CODE
                    )
                {
                    let cfg = self.cfg.clone();
                    if self.engine.is_device_lost() || self.monitors_layout_changed(&cfg) {
                        self.invalidate_wallpaper_cache();
                        let _ = self.rebuild_monitors(&cfg);
                    } else {
                        self.refresh_in_place_after_system_event();
                    }
                    self.pending_cmds.push(BarCommand::SystemResumed);
                }
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => {
                if hwnd != self.main_hwnd {
                    return Some(LRESULT(0));
                }
                if msg == WM_SETTINGCHANGE {
                    refresh_native_task_view_visibility();
                    if self.keep_native_preview {
                        let cfg = self.cfg.clone();
                        self.reposition_bars_in_place(&cfg);
                    }
                }
                self.pending_cmds.push(BarCommand::ThemeChanged);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

impl Drop for TaskbarManager {
    fn drop(&mut self) {
        stop_ime_watcher();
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
        if let Some(t) = &mut self.thumbnails {
            t.hide();
        }
        self.edge_preview.clear();
        self.plugins.restore_all();
        MANAGER_PTR.store(0, std::sync::atomic::Ordering::SeqCst);
        unregister_appbar();
        for b in self.bars.drain(..) {
            unsafe {
                let _ = DestroyWindow(b.overlay_hwnd);
                let _ = DestroyWindow(b.backdrop_hwnd);
            }
        }
        if !self.main_hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.main_hwnd);
            }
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

pub fn format_net_rate(bps: u64) -> String {
    if bps < 1024 {
        format!("{bps} B/s")
    } else if bps < 1024 * 1024 {
        format!("{} KB/s", (bps + 512) / 1024)
    } else if bps < 1024 * 1024 * 1024 {
        format!("{:.1} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else if bps < 1024u64 * 1024 * 1024 * 1024 {
        format!("{:.2} GB/s", bps as f64 / (1024.0 * 1024.0 * 1024.0))
    } else {
        format!("{:.2} TB/s", bps as f64 / (1024.0 * 1024.0 * 1024.0 * 1024.0))
    }
}

pub fn format_net_rate_compact(bps: u64) -> String {
    if bps < 1024 {
        format!("{bps}B")
    } else if bps < 1024 * 1024 {
        format!("{}K", (bps + 512) / 1024)
    } else if bps < 1024 * 1024 * 1024 {
        format!("{:.1}M", bps as f64 / (1024.0 * 1024.0))
    } else if bps < 1024u64 * 1024 * 1024 * 1024 {
        format!("{:.1}G", bps as f64 / (1024.0 * 1024.0 * 1024.0))
    } else {
        format!("{:.1}T", bps as f64 / (1024.0 * 1024.0 * 1024.0 * 1024.0))
    }
}

pub fn compute_show_desktop_rect(
    cap_x: f32,
    cap_w: f32,
    bar_top: f32,
    bar_h: f32,
    is_dock: bool,
    right_pad: f32,
) -> (f32, HitRect) {
    let zone_w = if is_dock { (right_pad + 12.0).max(16.0) } else { 14.0 };
    let line_x = cap_x + cap_w - zone_w;
    let hit = HitRect::new(line_x, bar_top, cap_x + cap_w - line_x, bar_h);
    (line_x, hit)
}

pub fn compute_sys_monitor_width(cfg: &Config) -> f32 {
    crate::taskbar::monitor::compute_monitor_width(
        cfg,
        cfg.bar_height as f32,
        Lang::resolve(cfg.language),
    )
}

fn compute_bar_geometry(
    mon: &MonitorDesc,
    cfg: &Config,
    auto_w_log: Option<f32>,
    keep_native_preview: bool,
) -> BarGeom {
    let layout_bounds = if keep_native_preview { native_taskbar_preview_area(mon) } else { mon.bounds };
    let width = layout_bounds.right - layout_bounds.left;
    let scale = mon.scale();
    let bar_h = ((cfg.bar_height as f32) * scale).round() as i32;
    let overflow = ((OVERFLOW_PAD as f32) * scale).round() as i32;

    if cfg.bar_style == BarStyle::FloatingDock {
        let sh_pad = (DOCK_SHADOW_PAD_LOG * scale).round() as i32;
        let min_margin = if keep_native_preview { sh_pad } else { 0 };
        let margin_x = ((cfg.dock_margin * scale).round() as i32).max(min_margin);
        let margin_y = ((cfg.dock_margin * scale).round() as i32).max(min_margin);
        let min_w = (320.0 * scale).round() as i32;
        let max_w = (width - margin_x * 2).max(if keep_native_preview { 1 } else { min_w });
        let min_w = min_w.min(max_w);
        let bar_w = if cfg.dock_auto_width {
            if let Some(aw) = auto_w_log {
                ((aw * scale).round() as i32).clamp(min_w, max_w)
            } else {
                max_w
            }
        } else {
            max_w
        };
        let bar_x = layout_bounds.left + (width - bar_w) / 2;
        let bar_y = match cfg.bar_edge {
            BarEdge::Top => layout_bounds.top + margin_y,
            BarEdge::Bottom => layout_bounds.bottom - bar_h - margin_y,
        };
        let ov_x = bar_x - sh_pad;
        let ov_w = bar_w + sh_pad * 2;
        let ov_h = bar_h + overflow + sh_pad;
        let ov_y = match cfg.bar_edge {
            BarEdge::Top => bar_y - sh_pad,
            BarEdge::Bottom => bar_y - overflow,
        };
        BarGeom {
            layout_bounds,
            bar_x,
            bar_y,
            bar_w,
            bar_h,
            ov_x,
            ov_y,
            ov_w,
            ov_h,
            scale,
        }
    } else {
        let y = match cfg.bar_edge {
            BarEdge::Top => layout_bounds.top,
            BarEdge::Bottom => layout_bounds.bottom - bar_h,
        };
        let ov_h = bar_h + overflow;
        let ov_y = match cfg.bar_edge {
            BarEdge::Top => y,
            BarEdge::Bottom => y - overflow,
        };
        BarGeom {
            layout_bounds,
            bar_x: layout_bounds.left,
            bar_y: y,
            bar_w: width,
            bar_h,
            ov_x: layout_bounds.left,
            ov_y,
            ov_w: width,
            ov_h,
            scale,
        }
    }
}

fn taskbar_wifi_glyph(sys: &SystemState) -> &'static str {
    let signal = sys.wifi_networks.iter().find(|network| network.connected)
        .map_or(100, |network| network.signal);
    crate::render::wifi_signal_glyph(signal, sys.wifi_available && sys.wifi_enabled)
}

fn taskbar_time_format(cfg: &Config) -> &str {
    if !cfg.show_clock_seconds && cfg.clock_time_format == "HH:mm:ss" {
        "HH:mm"
    } else {
        &cfg.clock_time_format
    }
}

fn taskbar_clock_key(cfg: &Config, time: &SYSTEMTIME) -> (u16, u16, u16, u16, u16, u16) {
    let displays_seconds = taskbar_time_format(cfg).contains("ss") || cfg.clock_date_format.contains("ss");
    (time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, if displays_seconds { time.wSecond } else { 0 })
}

fn compute_next_clock_timer_delay_ms(time: &SYSTEMTIME) -> u32 {
    let ms = (time.wMilliseconds as u32).min(999);
    (1000 - ms + 15).clamp(25, 1020)
}

fn normalize_clock_measure_template(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_digit() { '8' } else { c })
        .collect()
}

pub fn format_clock_string(template: &str, st: &SYSTEMTIME, lang: Lang) -> String {
    let s = strings(lang);
    let h24 = st.wHour;
    let h12 = match h24 % 12 {
        0 => 12,
        n => n,
    };
    let tt = match lang {
        Lang::ZhCn => if h24 < 12 { "上午" } else { "下午" },
        Lang::EnUs => if h24 < 12 { "AM" } else { "PM" },
    };
    let wd_idx = (st.wDayOfWeek as usize).min(6);
    let ddd = match lang {
        Lang::ZhCn => format!("周{}", s.weekdays_short[wd_idx]),
        Lang::EnUs => s.weekdays_short[wd_idx].to_string(),
    };
    let template = match (template, lang) {
        ("M月d日 周E", Lang::EnUs) => "ddd, MMM d",
        ("ddd, MMM d", Lang::ZhCn) => "M月d日 周E",
        _ => template,
    };
    let lunar = if template.contains("农历") {
        let ld = solar_to_lunar(st.wYear as i32, st.wMonth as i32, st.wDay as i32);
        let m_names = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", "腊"];
        let mn = m_names.get((ld.lunar_month - 1) as usize).copied().unwrap_or("");
        let dl = lunar_day_label(&ld, st.wMonth as i32, st.wDay as i32);
        format!("{mn}月{dl}")
    } else {
        String::new()
    };

    let mut out = String::with_capacity(template.len() + 8);
    let mut rest = template;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("yyyy") {
            out.push_str(&format!("{:04}", st.wYear));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("HH") {
            out.push_str(&format!("{h24:02}"));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("hh") {
            out.push_str(&format!("{h12:02}"));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("mm") {
            out.push_str(&format!("{:02}", st.wMinute));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("ss") {
            out.push_str(&format!("{:02}", st.wSecond));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("tt") {
            out.push_str(tt);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("ddd") {
            out.push_str(&ddd);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("周E") {
            out.push_str(&ddd);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("MMM") {
            let mon_str = if lang == Lang::ZhCn {
                format!("{}月", st.wMonth)
            } else {
                const EN_MON: [&str; 12] = [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ];
                EN_MON
                    .get((st.wMonth as usize).saturating_sub(1))
                    .copied()
                    .unwrap_or("")
                    .to_string()
            };
            out.push_str(&mon_str);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("MM") {
            out.push_str(&format!("{:02}", st.wMonth));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("dd") {
            out.push_str(&format!("{:02}", st.wDay));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("农历") {
            out.push_str(&lunar);
            rest = after;
        } else if let Some(after) = rest.strip_prefix('M') {
            out.push_str(&format!("{}", st.wMonth));
            rest = after;
        } else if let Some(after) = rest.strip_prefix('d') {
            out.push_str(&format!("{}", st.wDay));
            rest = after;
        } else if let Some(after) = rest.strip_prefix('H') {
            out.push_str(&format!("{h24}"));
            rest = after;
        } else if let Some(after) = rest.strip_prefix('h') {
            out.push_str(&format!("{h12}"));
            rest = after;
        } else {
            let Some(ch) = rest.chars().next() else {
                break;
            };
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

unsafe extern "system" fn backdrop_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT {
        let _ = ValidateRect(hwnd, None);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Returns whether `overlay_wndproc` should dispatch `msg` to `TaskbarManager::handle_message`.
pub(crate) fn should_forward_overlay_wndproc_message(
    msg: u32,
    shell_hook_msg: u32,
    taskbar_created_msg: u32,
) -> bool {
    msg < WM_APP
        || msg == WM_APP_OVERFLOW_ACTION
        || msg == WM_APP_APP_OVERFLOW_ACTION
        || msg == WM_APP_THUMB_CLOSED_WIN
        || msg == WM_APP_THUMB_MOUSE_LEAVE
        || msg == WM_APP_THUMB_RCLICK
        || msg == WM_APP_FG_CHANGED
        || msg == WM_APP_IME_UPDATED
        || msg == WM_APP_BAR_CB
        || (msg == shell_hook_msg && shell_hook_msg != 0)
        || (msg == taskbar_created_msg && taskbar_created_msg != 0)
}

unsafe extern "system" fn overlay_wndproc(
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
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_NCDESTROY {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_APP_EMERGENCY_RESTORE {
        crate::services::stop_all_service_delivery();
        unsafe extern "system" fn close_modal_cb(h: HWND, _: LPARAM) -> BOOL {
            let mut cls = [0u16; 32];
            let n = GetClassNameW(h, &mut cls);
            if n > 0 && String::from_utf16_lossy(&cls[..n as usize]) == "#32770" {
                let _ = PostMessageW(h, WM_COMMAND, WPARAM(IDNO.0 as usize), LPARAM(0));
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            BOOL(1)
        }
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(close_modal_cb), LPARAM(0));
        crate::native::restore_native_taskbar_now();
        PostQuitMessage(0);
        return LRESULT(1);
    }
    if msg == WM_APP_UNHOOK_NATIVE {
        crate::native::uninstall_native_taskbar_watcher();
        return LRESULT(1);
    }
    if msg == WM_APP_OPEN_SETTINGS {
        if wparam.0 == 1 {
            let _ = PostMessageW(hwnd, WM_APP_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
            return LRESULT(1);
        }
        return LRESULT(0);
    }

    if msg == WM_WINDOWPOSCHANGING {
        clamp_host_overlay_windowpos_changing_atomic(hwnd, lparam);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_WINDOWPOSCHANGED {
        let res = DefWindowProcW(hwnd, msg, wparam, lparam);
        repair_host_overlay_after_windowpos_changed_atomic(hwnd);
        return res;
    }

    thread_local! {
        static OVERLAY_REENTRANT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    struct ReentryReset(&'static std::thread::LocalKey<std::cell::Cell<bool>>);
    impl Drop for ReentryReset {
        fn drop(&mut self) {
            self.0.with(|c| c.set(false));
        }
    }
    if OVERLAY_REENTRANT.with(|c| c.replace(true)) {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let _reset = ReentryReset(&OVERLAY_REENTRANT);

    let mgr_raw = MANAGER_PTR.load(std::sync::atomic::Ordering::Relaxed);
    if mgr_raw != 0 {
        let mgr = &mut *(mgr_raw as *mut TaskbarManager);
        if should_forward_overlay_wndproc_message(msg, mgr.shell_hook_msg, mgr.taskbar_created_msg)
        {
            if let Some(res) = mgr.handle_message(hwnd, msg, wparam, lparam) {
                if (!mgr.pending_cmds.is_empty()
                    || mgr
                        .tray_overflow
                        .as_ref()
                        .map(|p| !p.pending_actions.is_empty())
                        .unwrap_or(false)
                    || mgr
                        .app_overflow
                        .as_ref()
                        .map(|p| !p.pending_actions.is_empty())
                        .unwrap_or(false))
                    && !mgr.main_hwnd.0.is_null()
                {
                    let _ = PostMessageW(mgr.main_hwnd, WM_APP + 99, WPARAM(0), LPARAM(0));
                }
                return res;
            }
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SysMonitorLayout;

    #[test]
    fn resting_app_icon_bounds_align_to_physical_pixels() {
        let rect = app_icon_draw_rect(57.3, 23.6, 28.0, 2.0, true);
        assert_eq!((rect.left * 2.0, rect.top * 2.0), (87.0, 19.0));
        assert_eq!(((rect.right - rect.left) * 2.0, (rect.bottom - rect.top) * 2.0), (56.0, 56.0));

        let moving = app_icon_draw_rect(57.3, 23.6, 28.0, 2.0, false);
        assert!((moving.left * 2.0 - 86.6).abs() < 0.001);
        assert!((moving.top * 2.0 - 19.2).abs() < 0.001);
    }

    #[test]
    fn clock_update_key_matches_displayed_precision() {
        let mut cfg = Config::default();
        cfg.show_clock_seconds = false;
        let mut time = SYSTEMTIME { wYear: 2026, wMonth: 11, wDay: 29, wHour: 9, wMinute: 28, wSecond: 40, ..Default::default() };
        let minute_key = taskbar_clock_key(&cfg, &time);
        time.wSecond += 1;
        assert_eq!(taskbar_clock_key(&cfg, &time), minute_key);
        time.wMinute += 1;
        assert_ne!(taskbar_clock_key(&cfg, &time), minute_key);

        cfg.show_clock_seconds = true;
        let second_key = taskbar_clock_key(&cfg, &time);
        time.wSecond += 1;
        assert_ne!(taskbar_clock_key(&cfg, &time), second_key);
    }

    #[test]
    fn clock_format_tokens_work() {
        let st = SYSTEMTIME {
            wYear: 2026,
            wMonth: 11,
            wDay: 27,
            wDayOfWeek: 5,
            wHour: 16,
            wMinute: 5,
            wSecond: 9,
            ..Default::default()
        };
        assert_eq!(format_clock_string("HH:mm:ss", &st, Lang::ZhCn), "16:05:09");
        assert_eq!(format_clock_string("hh:mm tt", &st, Lang::EnUs), "04:05 PM");
        assert_eq!(format_clock_string("MM/dd ddd", &st, Lang::ZhCn), "11/27 周五");
        assert_eq!(format_clock_string("ddd MM/dd", &st, Lang::EnUs), "Fri 11/27");
        assert_eq!(format_clock_string("M月d日 周E", &st, Lang::EnUs), "Fri, Nov 27");
        assert_eq!(format_clock_string("ddd, MMM d", &st, Lang::ZhCn), "11月27日 周五");
        assert_eq!(format_net_rate(12_500_000_000), "11.64 GB/s");
        assert_eq!(format_net_rate_compact(12_500_000_000), "11.6G");
    }

    #[test]
    fn clock_timer_delay_and_measure_template_prevent_drift_and_jitter() {
        let mut st = SYSTEMTIME { wMilliseconds: 0, ..Default::default() };
        assert_eq!(compute_next_clock_timer_delay_ms(&st), 1015);
        st.wMilliseconds = 500;
        assert_eq!(compute_next_clock_timer_delay_ms(&st), 515);
        st.wMilliseconds = 985;
        assert_eq!(compute_next_clock_timer_delay_ms(&st), 30);
        st.wMilliseconds = 999;
        assert_eq!(compute_next_clock_timer_delay_ms(&st), 25);

        assert_eq!(normalize_clock_measure_template("14:03:11"), "88:88:88");
        assert_eq!(normalize_clock_measure_template("14:03:58"), "88:88:88");
        assert_eq!(normalize_clock_measure_template("2026/11/29"), "8888/88/88");
    }

    #[test]
    fn alignment_center_and_right_leave_no_phantom_gap() {
        let icon_size = 28.0f32;
        let gap = 10.0f32;
        let count = 4usize;
        let start_w = 38.0f32;
        let lead_w = start_w + 6.0 + 36.0 + 10.0;
        let apps_base_w = count as f32 * icon_size + (count - 1) as f32 * gap;
        let full_group_w = lead_w + apps_base_w;
        let right_reserve_x = 1200.0f32;

        // Right align: rightmost icon right edge sits flush at right_reserve_x
        let group_left_r = (right_reserve_x - full_group_w).max(10.0);
        let anchor_r = group_left_r + lead_w + apps_base_w;
        let slots_r = compute_dock_slots(&vec![1.0; count], &vec![0.0; count], icon_size, gap, anchor_r, 0.0, 48.0, 1.0, false);
        let rightmost_edge = slots_r.last().unwrap().center_x + icon_size * 0.5;
        assert!((rightmost_edge - right_reserve_x).abs() < 0.01);

        // Center align on 1920px bar: full group centered cleanly around 960
        let log_w = 1920.0f32;
        let group_left_c = ((log_w - full_group_w) * 0.5).clamp(10.0, (right_reserve_x - full_group_w).max(10.0));
        assert!((group_left_c + full_group_w * 0.5 - log_w * 0.5).abs() < 0.01);
    }

    #[test]
    fn task_view_reserves_space_before_apps_and_preserves_overflow() {
        for show_search in [true, false] {
            let right_edge = 320.0;
            let without = compute_bar_apps_layout(
                20, 540.0, right_edge, show_search, IconAlign::Left, 28.0, 10.0,
                TaskbarOverflowMode::OverflowMenu,
            );
            let with = compute_bar_apps_layout_in(
                20, 540.0, 10.0, right_edge, show_search, true, IconAlign::Left, 28.0, 10.0,
                TaskbarOverflowMode::OverflowMenu,
            );
            assert_eq!(
                with.apps_origin_x - without.apps_origin_x,
                TASK_VIEW_BUTTON_WIDTH + LEADING_BUTTON_GAP,
            );
            assert!(with.has_overflow && with.visible_count < without.visible_count);
            assert!(with.overflow_btn_x + 34.0 <= right_edge);
        }
    }

    #[test]
    fn narrow_secondary_monitor_never_overlaps_and_triggers_overflow() {
        let log_w = 1080.0f32;
        let right_reserve_x = 720.0f32;
        let layout_menu = compute_bar_apps_layout(
            20,
            log_w,
            right_reserve_x,
            false,
            IconAlign::Left,
            28.0,
            10.0,
            TaskbarOverflowMode::OverflowMenu,
        );
        assert!(layout_menu.has_overflow);
        assert!(layout_menu.visible_count < 20 && layout_menu.visible_count >= 15);
        assert!(layout_menu.overflow_btn_x + 34.0 <= right_reserve_x + 0.01);

        let layout_compact = compute_bar_apps_layout(
            20,
            log_w,
            right_reserve_x,
            false,
            IconAlign::Left,
            28.0,
            10.0,
            TaskbarOverflowMode::CompactThenOverflow,
        );
        assert_eq!(layout_compact.visible_count, 20);
        assert!(!layout_compact.has_overflow);
        let right_edge = layout_compact.apps_origin_x
            + layout_compact.visible_count as f32 * layout_compact.eff_icon_size
            + (layout_compact.visible_count.saturating_sub(1) as f32) * layout_compact.eff_icon_gap;
        assert!(right_edge <= right_reserve_x + 0.01);
    }

    #[test]
    fn context_menu_flag_marks_open_flyouts_non_default() {
        let flags = OpenFlyoutFlags {
            ctx: true,
            ..Default::default()
        };
        assert_ne!(flags, OpenFlyoutFlags::default());
    }

    #[test]
    fn show_desktop_hit_zone_covers_entire_right_edge() {
        let (line_x, win_hit) = compute_show_desktop_rect(0.0, 1920.0, 0.0, 48.0, false, 6.0);
        assert!((win_hit.x - line_x).abs() < 0.01);
        assert!(((win_hit.x + win_hit.w) - 1920.0).abs() < 0.01);
        assert_eq!(win_hit.y, 0.0);
        assert_eq!(win_hit.h, 48.0);
        assert!(win_hit.contains(1919.5, 4.0));
        assert!(win_hit.contains(1919.5, 46.0));

        let (dock_line_x, dock_hit) = compute_show_desktop_rect(400.0, 1000.0, 0.0, 52.0, true, 14.0);
        assert!((dock_hit.x - dock_line_x).abs() < 0.01);
        assert!(((dock_hit.x + dock_hit.w) - 1400.0).abs() < 0.01);
    }

    #[test]
    fn sys_monitor_width_tracks_enabled_metrics_and_layout() {
        let mut cfg = Config::default();
        cfg.sys_monitor_metrics.clear();
        assert_eq!(compute_sys_monitor_width(&cfg), 0.0);

        cfg.sys_monitor_metrics = vec![
            crate::config::SysMonitorMetric::Cpu,
            crate::config::SysMonitorMetric::Memory,
            crate::config::SysMonitorMetric::Network,
        ];
        cfg.sys_monitor_layout = SysMonitorLayout::Labels;
        let w_labels = compute_sys_monitor_width(&cfg);
        cfg.sys_monitor_layout = SysMonitorLayout::Curves;
        let w_curves = compute_sys_monitor_width(&cfg);
        cfg.sys_monitor_layout = SysMonitorLayout::Capsules;
        let w_capsules = compute_sys_monitor_width(&cfg);
        cfg.sys_monitor_layout = SysMonitorLayout::Figures;
        let w_figures = compute_sys_monitor_width(&cfg);
        assert!(w_curves > w_labels && w_capsules > w_labels && w_figures > 80.0);
    }

    #[test]
    fn compact_overflow_never_panics_with_narrow_icon_gap() {
        for gap in [2.0f32, 3.0, 4.0] {
            for (log_w, right_reserve_x) in [(540.0f32, 320.0f32), (1080.0, 820.0), (1920.0, 1500.0)] {
                let layout = compute_bar_apps_layout(
                    20,
                    log_w,
                    right_reserve_x,
                    true,
                    IconAlign::Center,
                    28.0,
                    gap,
                    TaskbarOverflowMode::CompactThenOverflow,
                );
                assert!(layout.eff_icon_size.is_finite() && layout.eff_icon_size >= 16.0);
                assert!(layout.eff_icon_gap.is_finite() && layout.eff_icon_gap >= gap.min(4.0) * 0.0 + 2.0);
                assert!(layout.base_pitch.is_finite() && layout.base_pitch > 0.0);
                assert!(layout.visible_count <= 20);
                if layout.visible_count > 0 {
                    let vis_w = layout.visible_count as f32 * layout.eff_icon_size
                        + (layout.visible_count - 1) as f32 * layout.eff_icon_gap;
                    assert!(layout.apps_origin_x + vis_w <= right_reserve_x + 0.01);
                }
            }
        }
    }

    #[test]
    fn right_budget_folds_monitor_and_spills_13_plus_tray_on_540_dip() {
        let narrow = compute_right_tray_and_monitor_budget(
            140.0,
            true,
            120.0,
            true,
            15,
            26.0,
            6.0,
            24.0,
            0.0,
        );
        assert!(!narrow.show_mon);
        assert!(narrow.visible_promoted > 0 && narrow.visible_promoted < 15);

        let wide = compute_right_tray_and_monitor_budget(
            1200.0,
            true,
            120.0,
            true,
            15,
            26.0,
            6.0,
            24.0,
            0.0,
        );
        assert!(wide.show_mon);
        assert_eq!(wide.visible_promoted, 15);
    }

    #[test]
    fn narrow_bar_demote_and_reorder_deduplicate_folded_promoted_icons() {
        let mk = |key: &str, sid: &str| TrayIconEntry {
            key: key.into(),
            stable_id: sid.into(),
            owner_hwnd: 1,
            u_id: 1,
            callback_msg: 0,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: sid.into(),
            exe_name: sid.into(),
            exe_path: String::new(),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
        };
        let promoted = vec![
            mk("1:1", "p0.exe:1"),
            mk("2:1", "p1.exe:1"),
            mk("3:1", "folded.exe:1"),
            mk("4:1", "dragged.exe:1"),
        ];
        // Popup shows folded promoted + existing overflow + dragged inserted at middle slot
        let over_items = vec![
            ("3:1".into(), "folded.exe:1".into()),
            ("4:1".into(), "dragged.exe:1".into()),
            ("5:1".into(), "over.exe:1".into()),
        ];
        let demote_order = assemble_deduped_tray_order(&promoted, &over_items, Some("4:1"));
        assert_eq!(
            demote_order,
            vec!["p0.exe:1", "p1.exe:1", "folded.exe:1", "dragged.exe:1", "over.exe:1"]
        );
        let reorder_order = assemble_deduped_tray_order(&promoted[..3], &over_items[..1], None);
        assert_eq!(reorder_order, vec!["p0.exe:1", "p1.exe:1", "folded.exe:1"]);
    }

    #[test]
    fn narrow_bar_combined_overflow_preserves_cross_group_order() {
        let mk = |key: &str, sid: &str| TrayIconEntry {
            key: key.into(),
            stable_id: sid.into(),
            owner_hwnd: 1,
            u_id: 1,
            callback_msg: 0,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: sid.into(),
            exe_name: sid.into(),
            exe_path: String::new(),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
        };
        let folded = vec![mk("3:1", "folded.exe:1")];
        let over = vec![mk("5:1", "over.exe:1")];
        let tray_order: Vec<String> = vec![
            "p0.exe:1".into(),
            "p1.exe:1".into(),
            "over.exe:1".into(),
            "folded.exe:1".into(),
        ];
        let combined = combine_tray_overflow(
            &folded,
            0,
            &over,
            &NativeTrayRegistryState::default(),
            &tray_order,
        );
        assert_eq!(
            combined.iter().map(|e| e.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["over.exe:1", "folded.exe:1"]
        );
    }

    #[test]
    fn narrow_bar_shared_native_subkey_preserves_user_tray_order() {
        use crate::taskbar::tray::NativeTrayRecord;
        let mk = |key: &str, uid: u32, sid: &str, exe: &str| TrayIconEntry {
            key: key.into(),
            stable_id: sid.into(),
            owner_hwnd: 10,
            u_id: uid,
            callback_msg: 0,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: sid.into(),
            exe_name: exe.into(),
            exe_path: format!("C:\\Apps\\{exe}"),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
        };
        let a1 = mk("10:1", 1, "app.exe:1", "app.exe");
        let a2 = mk("10:2", 2, "app.exe:2", "app.exe");
        let b = mk("20:1", 1, "b.exe:1", "b.exe");
        let c = mk("30:1", 1, "c.exe:1", "c.exe");
        let all = vec![a1, a2, b, c];
        let native_reg = NativeTrayRegistryState {
            records: vec![
                NativeTrayRecord {
                    subkey: "100".into(),
                    subkey_u64: Some(100),
                    exe_path_lower: "c:\\apps\\app.exe".into(),
                    exe_name_lower: "app.exe".into(),
                    guid_norm: None,
                    uid: None,
                    is_promoted: Some(true),
                    order_idx: Some(0),
                },
                NativeTrayRecord {
                    subkey: "200".into(),
                    subkey_u64: Some(200),
                    exe_path_lower: "c:\\apps\\b.exe".into(),
                    exe_name_lower: "b.exe".into(),
                    guid_norm: None,
                    uid: None,
                    is_promoted: Some(false),
                    order_idx: Some(1),
                },
                NativeTrayRecord {
                    subkey: "300".into(),
                    subkey_u64: Some(300),
                    exe_path_lower: "c:\\apps\\c.exe".into(),
                    exe_name_lower: "c.exe".into(),
                    guid_norm: None,
                    uid: None,
                    is_promoted: Some(false),
                    order_idx: Some(2),
                },
            ],
            ui_order_list: vec![100, 200, 300],
        };
        let pinned = vec!["app.exe:1".to_string(), "app.exe:2".to_string()];
        let tray_order = vec![
            "app.exe:1".to_string(),
            "c.exe:1".to_string(),
            "b.exe:1".to_string(),
            "app.exe:2".to_string(),
        ];
        let (promoted, overflow) =
            partition_tray_icons_with_registry(&all, &native_reg, &pinned, &[], &tray_order);
        assert_eq!(
            promoted.iter().map(|e| e.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["app.exe:1", "app.exe:2"]
        );
        let wide = combine_tray_overflow(&promoted, 2, &overflow, &native_reg, &tray_order);
        assert_eq!(
            wide.iter().map(|e| e.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["b.exe:1", "c.exe:1"]
        );
        let combined = combine_tray_overflow(&promoted, 1, &overflow, &native_reg, &tray_order);
        assert_eq!(
            combined.iter().map(|e| e.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["b.exe:1", "app.exe:2", "c.exe:1"]
        );
    }

    #[test]
    fn swap_tray_rect_entries_preserves_positional_hit_rects_on_multi_slot_sweep() {
        let mk = |key: &str| TrayIconEntry {
            key: key.into(),
            stable_id: key.into(),
            owner_hwnd: 1,
            u_id: 1,
            callback_msg: 0,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: key.into(),
            exe_name: key.into(),
            exe_path: String::new(),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
        };
        let mut rects = vec![
            (HitRect::new(100.0, 10.0, 28.0, 38.0), mk("a")),
            (HitRect::new(134.0, 10.0, 28.0, 38.0), mk("b")),
            (HitRect::new(168.0, 10.0, 28.0, 38.0), mk("c")),
        ];
        swap_tray_rect_entries(&mut rects, 0, 1);
        swap_tray_rect_entries(&mut rects, 1, 2);
        assert_eq!(
            rects.iter().map(|(r, _)| r.x as i32).collect::<Vec<_>>(),
            vec![100, 134, 168]
        );
        assert_eq!(
            rects.iter().map(|(_, ic)| ic.key.as_str()).collect::<Vec<_>>(),
            vec!["b", "c", "a"]
        );
    }

    #[test]
    fn clamp_outer_tray_drag_lx_allows_swapping_into_rightmost_slot() {
        let mk = |key: &str| TrayIconEntry {
            key: key.into(),
            stable_id: key.into(),
            owner_hwnd: 1,
            u_id: 1,
            callback_msg: 0,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: key.into(),
            exe_name: key.into(),
            exe_path: String::new(),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
        };
        let chev = HitRect::new(1500.0, 8.0, 24.0, 32.0);
        let last_rect = HitRect::new(1660.0, 5.0, 28.0, 38.0);
        let last_center = last_rect.x + last_rect.w * 0.5;
        let rects = vec![
            (HitRect::new(1528.0, 5.0, 28.0, 38.0), mk("a")),
            (HitRect::new(1594.0, 5.0, 28.0, 38.0), mk("b")),
            (last_rect, mk("c")),
        ];
        let clamped_past_right = clamp_outer_tray_drag_lx(1720.0, chev, &rects);
        assert!(
            clamped_past_right > last_center,
            "clamped_past_right={clamped_past_right} must exceed rightmost slot center={last_center}"
        );
        let clamped_left = clamp_outer_tray_drag_lx(1400.0, chev, &rects);
        assert_eq!(clamped_left, chev.x + chev.w * 0.5);
    }

    #[test]
    fn overlay_clip_region_clips_bar_when_resting_even_with_magnification() {
        // 4K 200% DPI Bottom Windows11 48 DIP bar (96px bar + 112px overflow = 208px overlay)
        let resting = compute_overlay_clip_rect(
            BarStyle::Windows11,
            BarEdge::Bottom,
            0,
            2064,
            3840,
            96,
            0,
            1952,
            3840,
            208,
            2.0,
            false,
        );
        assert_eq!(
            resting,
            Some(RECT {
                left: 0,
                top: 112,
                right: 3840,
                bottom: 208,
            })
        );
        assert_eq!(
            compute_overlay_clip_rect(
                BarStyle::Windows11,
                BarEdge::Bottom,
                0,
                2064,
                3840,
                96,
                0,
                1952,
                3840,
                208,
                2.0,
                true,
            ),
            None
        );
        // FloatingDock retains shadow padding (14*2=28px) while clipping the 112px overflow headroom
        let dock_resting = compute_overlay_clip_rect(
            BarStyle::FloatingDock,
            BarEdge::Bottom,
            100,
            2048,
            1200,
            96,
            72,
            1936,
            1256,
            236,
            2.0,
            false,
        );
        assert_eq!(
            dock_resting,
            Some(RECT {
                left: 0,
                top: 84,
                right: 1256,
                bottom: 236,
            })
        );
    }

    #[test]
    fn bar_click_activation_and_tray_hover_suppression_rules() {
        assert!(should_activate_bar_on_click(BarClickActivationRegion::TrayIcon, WM_LBUTTONDOWN));
        assert!(should_activate_bar_on_click(BarClickActivationRegion::AppSlot, WM_LBUTTONDOWN));
        assert!(should_activate_bar_on_click(BarClickActivationRegion::FlyoutButton, WM_LBUTTONDOWN));
        assert!(!should_activate_bar_on_click(BarClickActivationRegion::ImeControl, WM_LBUTTONDOWN));
        assert!(!should_activate_bar_on_click(BarClickActivationRegion::ShowDesktop, WM_LBUTTONDOWN));
        assert!(should_activate_bar_on_click(BarClickActivationRegion::Blank, WM_LBUTTONDOWN));
        // Left-clicking already-foreground AppSlot or TrayIcon returns MA_NOACTIVATE so collapse preserves target focus
        assert!(!should_activate_bar_for_click(BarClickActivationRegion::AppSlot, WM_LBUTTONDOWN, true));
        assert!(!should_activate_bar_for_click(BarClickActivationRegion::TrayIcon, WM_LBUTTONDOWN, true));
        assert!(should_activate_bar_for_click(BarClickActivationRegion::AppSlot, WM_LBUTTONDOWN, false));
        assert!(should_activate_bar_for_click(BarClickActivationRegion::TrayIcon, WM_LBUTTONDOWN, false));
        // Right-clicks acquire foreground lock so tray/app context menus can take focus
        assert!(should_activate_bar_on_click(BarClickActivationRegion::ImeControl, WM_RBUTTONDOWN));
        assert!(should_activate_bar_on_click(BarClickActivationRegion::Blank, WM_RBUTTONDOWN));
        assert!(should_activate_bar_for_click(BarClickActivationRegion::AppSlot, WM_RBUTTONDOWN, true));
        assert!(should_activate_bar_for_click(BarClickActivationRegion::TrayIcon, WM_RBUTTONDOWN, true));

        // Pressing/dragging suppresses hover; clicking suppresses same-icon hover until pointer leaves
        assert!(should_suppress_tray_hover(None, Some("a:1"), true));
        assert!(should_suppress_tray_hover(Some("a:1"), Some("a:1"), false));
        assert!(!should_suppress_tray_hover(Some("a:1"), Some("b:2"), false));
        assert!(!should_suppress_tray_hover(Some("a:1"), None, false));
        assert!(!should_suppress_tray_hover(None, Some("a:1"), false));
    }

    #[test]
    fn ime_mode_click_hover_and_refresh_schedule() {
        assert_eq!(
            hovered_control_after_ime_mode_click(true, true),
            Some(BarControlKind::ImeMode)
        );
        assert_eq!(hovered_control_after_ime_mode_click(false, true), None);
        assert_eq!(hovered_control_after_ime_mode_click(true, false), None);
        assert_eq!(hovered_control_after_ime_mode_click(false, false), None);
        assert_eq!(next_ime_refresh_delay_ms(0), Some(50));
        assert_eq!(next_ime_refresh_delay_ms(1), Some(140));
        assert_eq!(next_ime_refresh_delay_ms(2), Some(320));
        assert_eq!(next_ime_refresh_delay_ms(3), None);
    }

    #[test]
    fn fullscreen_summoned_bar_activates_on_clicks_and_uses_time_gated_hide_confirmation() {
        assert!(should_activate_bar_for_click_ex(
            BarClickActivationRegion::Blank,
            WM_LBUTTONDOWN,
            false,
            false,
        ));
        assert!(should_activate_bar_for_click_ex(
            BarClickActivationRegion::Blank,
            WM_LBUTTONDOWN,
            false,
            true,
        ));
        assert!(!should_activate_bar_for_click_ex(
            BarClickActivationRegion::ImeControl,
            WM_LBUTTONDOWN,
            false,
            false,
        ));
        assert!(should_activate_bar_for_click_ex(
            BarClickActivationRegion::ImeControl,
            WM_LBUTTONDOWN,
            false,
            true,
        ));
        assert!(!should_activate_bar_for_click_ex(
            BarClickActivationRegion::ShowDesktop,
            WM_LBUTTONDOWN,
            false,
            true,
        ));

        let delay = Duration::from_millis(120);
        // Reject < 120ms elapsed (immune to immediate WM_APP_FG_CHANGED + HSHELL_WINDOWACTIVATED pairs)
        assert!(!should_confirm_fullscreen_hide(
            false,
            true,
            false,
            false,
            Some(Duration::from_millis(1)),
            delay,
        ));
        assert!(!should_confirm_fullscreen_hide(
            false,
            true,
            true,
            false,
            Some(Duration::from_millis(250)),
            delay,
        ));
        assert!(!should_confirm_fullscreen_hide(
            false,
            true,
            false,
            true,
            Some(Duration::from_millis(250)),
            delay,
        ));
        assert!(should_confirm_fullscreen_hide(
            false,
            true,
            false,
            false,
            Some(Duration::from_millis(120)),
            delay,
        ));
        assert!(should_confirm_fullscreen_hide(
            true,
            true,
            false,
            false,
            None,
            delay,
        ));
        // Already-hidden fullscreen bar stays hidden even when another monitor triggers transition grace
        assert!(should_confirm_fullscreen_hide(
            true,
            true,
            true,
            false,
            None,
            delay,
        ));
        assert!(!should_confirm_fullscreen_hide(
            true,
            false,
            false,
            false,
            None,
            delay,
        ));
        // Shell hotkey on secondary monitor must not wake primary monitor's fullscreen bar
        assert!(!should_wake_bar_for_shell_hotkey(false, true, true, true));
        assert!(should_wake_bar_for_shell_hotkey(true, true, false, false));
    }

    #[test]
    fn taskbar_blank_context_menu_puts_task_manager_top_and_removes_win_settings() {
        let s = crate::i18n::strings(Lang::ZhCn);
        let items = TaskbarManager::build_taskbar_blank_menu_items(s);
        assert_eq!(items.len(), 5);
        assert!(matches!(
            &items[0],
            ContextMenuEntry::Item {
                label,
                action: ContextMenuAction::OpenCmd("taskmgr.exe"),
                ..
            } if label == s.ctx_task_manager
        ));
        assert!(matches!(items[1], ContextMenuEntry::Separator));
        assert!(matches!(
            &items[2],
            ContextMenuEntry::Item {
                label,
                action: ContextMenuAction::OpenFluentSettings(SettingsTab::Material),
                ..
            } if label == s.ctx_settings
        ));
        assert!(matches!(
            &items[3],
            ContextMenuEntry::Item {
                label,
                action: ContextMenuAction::RestartApp,
                ..
            } if label == s.ctx_restart_fluentbar
        ));
        assert!(matches!(
            &items[4],
            ContextMenuEntry::Item {
                label,
                danger: true,
                action: ContextMenuAction::RestoreNativeAndExit,
                ..
            } if label == s.ctx_restore_native
        ));
        assert!(!items.iter().any(|it| matches!(
            it,
            ContextMenuEntry::Item {
                action: ContextMenuAction::OpenUri("ms-settings:taskbar"),
                ..
            }
        )));
    }

    #[test]
    fn app_context_menu_uses_circle_slash_for_end_task_and_close_cross_for_close() {
        let entry = TaskbarEntry {
            key: "chrome.exe".to_string(),
            label: "Google Chrome".to_string(),
            pinned: None,
            windows: vec![crate::taskbar::LiveWindow {
                hwnd: 1234,
                pid: 42,
                process_image: r"c:\program files\google\chrome\application\chrome.exe".to_string(),
                process_creation_time: 1,
                title: "New Tab".to_string(),
                exe_path: r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
                exe_name: "Google Chrome".to_string(),
                app_user_model_id: Some("Chrome".to_string()),
                monitor_handle: 1,
                is_active: true,
                is_flashing: false,
            }],
            icon_source: r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
            icon_hwnd: 1234,
            any_active: true,
            any_flashing: false,
        };
        let jump_sections = vec![crate::taskbar::jumplist::JumpListSection {
            title: "任务".to_string(),
            items: vec![
                crate::taskbar::jumplist::JumpListItem {
                    title: "打开新的窗口(N)".to_string(),
                    icon_path: entry.icon_source.clone(),
                    icon_index: 0,
                    fallback_icon_path: entry.icon_source.clone(),
                    launch: crate::taskbar::jumplist::JumpListLaunch {
                        program: entry.icon_source.clone(),
                        args: String::new(),
                        working_dir: String::new(),
                        target: entry.icon_source.clone(),
                        is_folder: false,
                        aumid: None,
                    },
                },
                crate::taskbar::jumplist::JumpListItem {
                    title: "打开新的无痕式窗口(I)".to_string(),
                    icon_path: entry.icon_source.clone(),
                    icon_index: 7,
                    fallback_icon_path: entry.icon_source.clone(),
                    launch: crate::taskbar::jumplist::JumpListLaunch {
                        program: entry.icon_source.clone(),
                        args: "--incognito".to_string(),
                        working_dir: String::new(),
                        target: entry.icon_source.clone(),
                        is_folder: false,
                        aumid: None,
                    },
                },
            ],
        }];
        let req = TaskbarManager::build_app_context_menu_from_sections(
            &entry,
            jump_sections,
            POINT { x: 100, y: 100 },
            false,
            Lang::ZhCn,
            false,
        );
        assert!(matches!(&req.items[0], ContextMenuEntry::Header(h) if h == "任务"));
        assert!(matches!(
            &req.items[2],
            ContextMenuEntry::Item {
                label,
                icon: MenuIcon::ResourceIcon { icon_index: 7, .. },
                action: ContextMenuAction::LaunchJumpListItem(launch),
                ..
            } if label == "打开新的无痕式窗口(I)" && launch.args == "--incognito"
        ));
        assert!(matches!(req.items[3], ContextMenuEntry::Separator));
        assert!(req.items.iter().any(|it| matches!(
            it,
            ContextMenuEntry::Item {
                action: ContextMenuAction::RunAsAdmin(_),
                ..
            }
        )));
        assert!(req.items.iter().any(|it| matches!(
            it,
            ContextMenuEntry::Item {
                action: ContextMenuAction::OpenSubmenu(_),
                ..
            }
        )));
        let end_idx = req
            .items
            .iter()
            .position(|it| {
                matches!(
                    it,
                    ContextMenuEntry::Item {
                        icon: MenuIcon::Glyph("\u{E25B}"),
                        danger: true,
                        action: ContextMenuAction::EndAppTask(_),
                        ..
                    }
                )
            })
            .expect("EndAppTask item");
        assert!(matches!(
            &req.items[end_idx + 1],
            ContextMenuEntry::Item {
                icon: MenuIcon::Glyph("\u{F78A}"),
                action: ContextMenuAction::CloseAppWindows(_),
                ..
            }
        ));
    }

    #[test]
    fn magnified_app_menu_y_clears_zoomed_icon_extent() {
        let base_bottom = compute_magnified_app_menu_y(1032, 48, BarEdge::Bottom, 28.0, 1.0, 1.0);
        assert_eq!(base_bottom, 1024);
        let zoomed_bottom = compute_magnified_app_menu_y(1032, 48, BarEdge::Bottom, 28.0, 1.65, 1.0);
        assert!(zoomed_bottom < base_bottom, "bottom-bar menu must move higher to avoid overlapping zoomed icon");

        let base_top = compute_magnified_app_menu_y(0, 48, BarEdge::Top, 28.0, 1.0, 1.0);
        assert_eq!(base_top, 56);
        let zoomed_top = compute_magnified_app_menu_y(0, 48, BarEdge::Top, 28.0, 1.65, 1.0);
        assert!(zoomed_top > base_top, "top-bar menu must move lower to avoid overlapping zoomed icon");
    }

    #[test]
    fn context_menu_zoom_lock_suppresses_hover_bounce() {
        assert!(should_allow_hover_bounce(false, false, false, false));
        assert!(!should_allow_hover_bounce(false, false, true, false));
        assert!(!should_allow_hover_bounce(false, false, false, true));
        assert!(!should_allow_hover_bounce(false, false, true, true));
        assert!(!should_allow_hover_bounce(true, false, false, false));
        assert!(!should_allow_hover_bounce(false, true, false, false));
    }

    #[test]
    fn overlay_z_order_clamp_keeps_host_below_proxy_anchor() {
        let anchor = 0x2000isize;
        let overlay = 0x1000isize;
        assert!(should_clamp_overlay_insert_after(0, 0, anchor, overlay, false));
        assert!(should_clamp_overlay_insert_after(
            HWND_TOP.0 as isize,
            0,
            anchor,
            overlay,
            false
        ));
        assert!(should_clamp_overlay_insert_after(
            HWND_TOPMOST.0 as isize,
            0,
            anchor,
            overlay,
            false
        ));
        assert!(should_clamp_overlay_insert_after(
            0x3000,
            0,
            anchor,
            overlay,
            true
        ));
        assert!(!should_clamp_overlay_insert_after(
            0x3000,
            0,
            anchor,
            overlay,
            false
        ));
        assert!(!should_clamp_overlay_insert_after(
            HWND_BOTTOM.0 as isize,
            0,
            anchor,
            overlay,
            false
        ));
        assert!(!should_clamp_overlay_insert_after(
            HWND_NOTOPMOST.0 as isize,
            0,
            anchor,
            overlay,
            false
        ));
        assert!(!should_clamp_overlay_insert_after(
            HWND_TOPMOST.0 as isize,
            SWP_NOZORDER.0,
            anchor,
            overlay,
            false
        ));
        assert!(!should_clamp_overlay_insert_after(
            HWND_TOPMOST.0 as isize,
            SWP_HIDEWINDOW.0,
            anchor,
            overlay,
            false
        ));
        assert!(!should_clamp_overlay_insert_after(
            anchor,
            0,
            anchor,
            overlay,
            true
        ));
    }

    #[test]
    fn decide_app_slot_click_target_minimizes_single_or_sole_unminimized_fg_window() {
        assert_eq!(decide_app_slot_click_target(&[]), AppSlotClickPlan::Launch);
        assert_eq!(
            decide_app_slot_click_target(&[AppSlotWindowProbe {
                hwnd: 10,
                is_iconic: false,
                is_fg: true,
                is_active: true,
            }]),
            AppSlotClickPlan::Minimize(10)
        );
        assert_eq!(
            decide_app_slot_click_target(&[AppSlotWindowProbe {
                hwnd: 10,
                is_iconic: false,
                is_fg: false,
                is_active: false,
            }]),
            AppSlotClickPlan::Activate(10)
        );
        // When a multi-window entry has one foreground window and remaining windows are iconic,
        // clicking the taskbar slot minimizes that sole unminimized foreground window instead of waking iconic ones.
        assert_eq!(
            decide_app_slot_click_target(&[
                AppSlotWindowProbe {
                    hwnd: 10,
                    is_iconic: false,
                    is_fg: true,
                    is_active: true,
                },
                AppSlotWindowProbe {
                    hwnd: 20,
                    is_iconic: true,
                    is_fg: false,
                    is_active: false,
                },
            ]),
            AppSlotClickPlan::Minimize(10)
        );
        // Multiple visible windows still cycle as before.
        assert_eq!(
            decide_app_slot_click_target(&[
                AppSlotWindowProbe {
                    hwnd: 10,
                    is_iconic: false,
                    is_fg: true,
                    is_active: true,
                },
                AppSlotWindowProbe {
                    hwnd: 20,
                    is_iconic: false,
                    is_fg: false,
                    is_active: false,
                },
            ]),
            AppSlotClickPlan::Activate(20)
        );
    }

    #[test]
    fn should_synthesize_click_after_lost_capture_only_for_stationary_app_press() {
        let p0 = POINT { x: 200, y: 1050 };
        let p_near = POINT { x: 204, y: 1052 };
        let p_far = POINT { x: 240, y: 1050 };
        assert!(should_synthesize_click_after_lost_capture(true, Some(p0), Some(p_near), 1.0));
        assert!(!should_synthesize_click_after_lost_capture(true, Some(p0), Some(p_far), 1.0));
        assert!(!should_synthesize_click_after_lost_capture(false, Some(p0), Some(p_near), 1.0));
        assert!(!should_synthesize_click_after_lost_capture(true, None, Some(p_near), 1.0));
    }

    #[test]
    fn dock_concentric_plate_radius_and_full_margin_y_match_atrium_geometry() {
        let r_lead = compute_dock_plate_radius(BarStyle::FloatingDock, 26.0, 52.0, 4.0, 44.0, 6.0);
        assert!((r_lead - 22.0).abs() < 0.01);
        let r_tray = compute_dock_plate_radius(BarStyle::FloatingDock, 26.0, 52.0, 5.0, 42.0, 5.0);
        assert!((r_tray - 21.0).abs() < 0.01);
        assert_eq!(compute_dock_plate_radius(BarStyle::Windows11, 26.0, 52.0, 5.0, 42.0, 7.0), 7.0);

        let pad = compute_dock_side_padding(12.0, 32.0, 64.0);
        assert!(pad >= 14.0, "capsule end padding {pad} should clear curved radius");

        let mon = MonitorDesc {
            handle: 1,
            bounds: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 120,
        };
        let mut cfg = Config::default();
        cfg.bar_style = BarStyle::FloatingDock;
        cfg.dock_margin = 14.0;
        let geom = compute_bar_geometry(&mon, &cfg, Some(640.0), false);
        assert_eq!(1080 - (geom.bar_y + geom.bar_h), 14);
    }

    #[test]
    fn pure_visual_config_change_filter_is_exact() {
        let base = Config::default();
        let mut visual = base.clone();
        visual.material = BackdropMaterial::LiquidGlass;
        visual.glass_opacity = 0.0;
        visual.glass_blur = 0.92;
        visual.glass_refraction = 0.15;
        visual.glass_tint = crate::config::GlassTintPreset::CoolBlue;
        visual.liquid_specular = !base.liquid_specular;
        visual.mica_tint_strength = 0.62;
        visual.solid_color_preset = crate::config::SolidColorPreset::Midnight;
        visual.dock_shadow_strength = 0.85;
        visual.dock_highlight_strength = 0.25;
        assert!(super::is_pure_visual_config_change(&base, &visual));

        let mut geo = base.clone();
        geo.bar_height = base.bar_height + 4;
        assert!(!super::is_pure_visual_config_change(&base, &geo));

        let mut style = base.clone();
        style.bar_style = BarStyle::FloatingDock;
        assert!(!super::is_pure_visual_config_change(&base, &style));

        let mut align = base.clone();
        align.icon_align = IconAlign::Left;
        assert!(!super::is_pure_visual_config_change(&base, &align));
    }

    #[test]
    fn bar_control_tooltip_hides_when_flyout_or_tray_overflow_is_open() {
        assert!(should_draw_bar_control_tooltip(
            false,
            false,
            false,
            false,
            Some(BarControlKind::TrayOverflow)
        ));
        assert!(!should_draw_bar_control_tooltip(
            false,
            false,
            false,
            true,
            Some(BarControlKind::TrayOverflow)
        ));
        assert!(!should_draw_bar_control_tooltip(
            false,
            false,
            true,
            false,
            Some(BarControlKind::TrayOverflow)
        ));
        assert!(!should_draw_bar_control_tooltip(
            false,
            false,
            true,
            false,
            Some(BarControlKind::Clock)
        ));
        assert!(!should_draw_bar_control_tooltip(
            true,
            false,
            false,
            false,
            Some(BarControlKind::Start)
        ));
        assert!(!should_draw_bar_control_tooltip(
            false,
            false,
            false,
            false,
            None
        ));
    }

    #[test]
    fn overlay_wndproc_forwards_ime_updated_and_fg_messages() {
        assert!(should_forward_overlay_wndproc_message(WM_APP_IME_UPDATED, 0, 0));
        assert!(should_forward_overlay_wndproc_message(WM_APP_FG_CHANGED, 0, 0));
        assert!(!should_forward_overlay_wndproc_message(WM_APP + 99, 0, 0));
    }

    #[test]
    fn control_plate_style_adapts_by_material_theme_and_segment_luminance() {
        let dark_seg = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::LiquidGlass,
            false,
            Some(0.15),
        );
        let light_seg = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::LiquidGlass,
            false,
            Some(0.85),
        );
        // Dark wallpaper segment uses luminous white specular rim; light segment uses frosted card + dark rim.
        assert!(dark_seg.hover_border.r > 0.9 && dark_seg.hover_fill.a < 0.2);
        assert!(light_seg.hover_fill.a > 0.45 && light_seg.hover_border.r < 0.1);

        // Solid material follows light/dark theme cleanly, unaffected by wallpaper segment luma.
        let solid_light = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::Solid,
            false,
            Some(0.10),
        );
        let solid_dark = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::Solid,
            true,
            Some(0.90),
        );
        assert!(solid_light.hover_fill.r < 0.1);
        assert!(solid_dark.hover_fill.r > 0.9);

        // Mica light mode elevates with crisp light card + dark hairline border.
        let mica_light = compute_control_plate_style(
            BarStyle::Windows11,
            BackdropMaterial::Mica,
            false,
            None,
        );
        assert!(mica_light.hover_fill.r > 0.9 && mica_light.hover_fill.a > 0.6);
        assert!(mica_light.hover_border.r < 0.1 && mica_light.hover_border.a > 0.05);
    }

    #[test]
    fn interact_timer_relaxes_when_idle_and_speeds_up_on_interaction() {
        assert_eq!(
            compute_interact_timer_ms(false, false, false, false, false),
            500
        );
        assert_eq!(
            compute_interact_timer_ms(true, false, false, false, false),
            50
        );
        assert_eq!(
            compute_interact_timer_ms(false, true, false, false, false),
            50
        );
        assert_eq!(
            compute_interact_timer_ms(false, false, true, false, false),
            50
        );
        assert_eq!(
            compute_interact_timer_ms(false, false, false, true, false),
            50
        );
        assert_eq!(
            compute_interact_timer_ms(false, false, false, false, true),
            50
        );
    }

    #[test]
    fn volume_wheel_respects_scroll_toggle_and_capsule_visibility() {
        let cap = HitRect::new(1600.0, 4.0, 96.0, 40.0);
        let hidden_cap = HitRect::new(0.0, 0.0, 0.0, 0.0);

        assert!(!should_handle_volume_wheel(false, cap, 1620.0));
        assert!(!should_handle_volume_wheel(true, hidden_cap, 1620.0));
        assert!(!should_handle_volume_wheel(true, cap, 1580.0));
        assert!(should_handle_volume_wheel(true, cap, 1584.0));
        assert!(should_handle_volume_wheel(true, cap, 1650.0));
    }

    #[test]
    fn bar_ink_palette_adapts_to_dark_glass_and_respects_hysteresis() {
        // Light theme + LiquidGlass over black backdrop -> light ink (dark_backdrop=true)
        let dark_bg_ink = compute_bar_ink_palette(
            BackdropMaterial::LiquidGlass,
            false,
            Some(0.08),
            false,
        );
        assert!(dark_bg_ink.dark_backdrop);
        assert!(dark_bg_ink.text_primary.r > 0.9);
        assert!(dark_bg_ink.border.r > 0.9);

        // Light theme + LiquidGlass over bright backdrop -> dark ink (dark_backdrop=false)
        let light_bg_ink = compute_bar_ink_palette(
            BackdropMaterial::LiquidGlass,
            false,
            Some(0.88),
            true,
        );
        assert!(!light_bg_ink.dark_backdrop);
        assert!(light_bg_ink.text_primary.r < 0.2);

        // Deadband hysteresis (0.44..=0.54) preserves previous polarity
        assert!(resolve_bar_dark_backdrop(BackdropMaterial::LiquidGlass, false, Some(0.49), true));
        assert!(!resolve_bar_dark_backdrop(BackdropMaterial::LiquidGlass, false, Some(0.49), false));

        // Solid material strictly follows theme_dark regardless of sampled luminance
        assert!(!resolve_bar_dark_backdrop(BackdropMaterial::Solid, false, Some(0.05), true));
        assert!(resolve_bar_dark_backdrop(BackdropMaterial::Solid, true, Some(0.95), false));
    }

    #[test]
    fn live_bar_sample_rect_avoids_borders_controls_and_dock_corners() {
        let win11 = compute_live_bar_sample_rect(0, 2064, 3840, 96, 2.0, BarEdge::Bottom, BarStyle::Windows11, 24.0)
            .expect("valid win11 sample rect");
        assert!(win11.0 >= 4 && win11.2 <= 3832);
        // Strip sits on bottom screen-edge glass margin (2064 + 92..95), below running dots and away from top window blur bleed
        assert!(win11.1 >= 2064 + 92 && win11.1 + win11.3 <= 2064 + 95);

        let dock_top = compute_live_bar_sample_rect(400, 12, 1000, 96, 2.0, BarEdge::Top, BarStyle::FloatingDock, 24.0)
            .expect("valid dock sample rect");
        assert!(dock_top.0 > 420 && dock_top.2 < 960);
        // On top edge, strip sits on top screen-edge glass margin (12 + 1..4), above top running dots and away from bottom blur bleed
        assert!(dock_top.1 >= 12 + 1 && dock_top.1 + dock_top.3 <= 12 + 4);
    }

    #[test]
    fn vertical_aim_corridor_protects_diagonal_sweep_to_second_card_and_rejects_horizontal_scrub() {
        // Bottom taskbar: source icon at x=500, y=1040; 2-card thumbnail spans x=380..820, bottom=1008.
        let anchor_bot = POINT { x: 500, y: 1040 };
        let thumb_bot = RECT { left: 380, top: 850, right: 820, bottom: 1008 };
        // Moving diagonally toward the second card (rightward & slightly up across neighbor icon)
        assert!(point_in_vertical_aim_corridor(
            POINT { x: 560, y: 1028 },
            anchor_bot,
            thumb_bot,
            true,
            14,
        ));
        // Just crossing the bottom edge near the right card
        assert!(point_in_vertical_aim_corridor(
            POINT { x: 760, y: 1007 },
            anchor_bot,
            thumb_bot,
            true,
            14,
        ));
        // Scrubbing far horizontally along the bottom edge (outside corridor)
        assert!(!point_in_vertical_aim_corridor(
            POINT { x: 860, y: 1038 },
            anchor_bot,
            thumb_bot,
            true,
            14,
        ));

        // Top taskbar: mirror vertically
        let anchor_top = POINT { x: 500, y: 24 };
        let thumb_top = RECT { left: 380, top: 56, right: 820, bottom: 214 };
        assert!(point_in_vertical_aim_corridor(
            POINT { x: 565, y: 38 },
            anchor_top,
            thumb_top,
            false,
            14,
        ));
        assert!(!point_in_vertical_aim_corridor(
            POINT { x: 860, y: 26 },
            anchor_top,
            thumb_top,
            false,
            14,
        ));
    }

    #[test]
    fn auto_hide_band_margin_expands_for_magnified_hover() {
        let normal = compute_auto_hide_band_margin_px(48, 1.0, true, 1.6, false);
        let zoomed = compute_auto_hide_band_margin_px(48, 1.0, true, 1.6, true);
        let mag_off = compute_auto_hide_band_margin_px(48, 1.0, false, 1.6, true);
        assert_eq!(normal, 14);
        assert_eq!(mag_off, 14);
        assert!(zoomed >= normal + 20);
    }
}

fn should_handle_volume_wheel(
    scroll_volume_enabled: bool,
    qs_capsule_rect: HitRect,
    lx: f32,
) -> bool {
    scroll_volume_enabled
        && qs_capsule_rect.w > 0.0
        && lx >= qs_capsule_rect.x - 16.0
}

fn should_draw_bar_control_tooltip(
    drag_active: bool,
    tray_drag_active: bool,
    any_flyout_open: bool,
    tray_overflow_open: bool,
    ctrl: Option<BarControlKind>,
) -> bool {
    if drag_active || tray_drag_active || any_flyout_open {
        return false;
    }
    if tray_overflow_open && ctrl == Some(BarControlKind::TrayOverflow) {
        return false;
    }
    ctrl.is_some()
}

fn is_pure_visual_config_change(prev: &Config, next: &Config) -> bool {
    let mut norm = next.clone();
    norm.theme_mode = prev.theme_mode;
    norm.material = prev.material;
    norm.glass_opacity = prev.glass_opacity;
    norm.glass_blur = prev.glass_blur;
    norm.glass_refraction = prev.glass_refraction;
    norm.glass_tint = prev.glass_tint;
    norm.liquid_specular = prev.liquid_specular;
    norm.mica_tint_strength = prev.mica_tint_strength;
    norm.solid_color_preset = prev.solid_color_preset;
    norm.dock_shadow_strength = prev.dock_shadow_strength;
    norm.dock_highlight_strength = prev.dock_highlight_strength;
    prev.approx_eq(&norm)
}

fn clamp_outer_tray_drag_lx(
    lx: f32,
    chev_rect: HitRect,
    tray_rects: &[(HitRect, TrayIconEntry)],
) -> f32 {
    let min_lx = chev_rect.x + chev_rect.w * 0.5;
    let max_lx = tray_rects
        .last()
        .map(|(r, _)| r.x + r.w + 8.0)
        .unwrap_or(lx);
    lx.clamp(min_lx.min(max_lx), max_lx.max(min_lx))
}

fn swap_tray_rect_entries(rects: &mut [(HitRect, TrayIconEntry)], a: usize, b: usize) {
    if a == b || a >= rects.len() || b >= rects.len() {
        return;
    }
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let (left, right) = rects.split_at_mut(hi);
    std::mem::swap(&mut left[lo].1, &mut right[0].1);
}

fn assemble_deduped_tray_order(
    promoted: &[TrayIconEntry],
    over_items: &[(String, String)],
    exclude_key: Option<&str>,
) -> Vec<String> {
    let over_keys: HashSet<&str> = over_items.iter().map(|(k, _)| k.as_str()).collect();
    let mut seen_keys: HashSet<&str> = HashSet::new();
    let mut out = Vec::with_capacity(promoted.len() + over_items.len());
    for e in promoted {
        let k = e.key.as_str();
        if Some(k) != exclude_key && !over_keys.contains(k) && seen_keys.insert(k) {
            out.push(e.stable_id.clone());
        }
    }
    for (k, sid) in over_items {
        if seen_keys.insert(k.as_str()) {
            out.push(sid.clone());
        }
    }
    out
}
