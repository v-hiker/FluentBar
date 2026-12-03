mod pages;
mod managers;
#[cfg(test)]
mod manager_preview_tests;
mod accessibility;
#[cfg(test)]
mod accessibility_tests;
mod keyboard;
use crate::accessibility::Role;
mod components;

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::mem::ManuallyDrop;
use std::os::windows::io::AsRawHandle;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_OPTIONS1_NONE,
    D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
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
    LoadCursorW, RegisterClassW, SendMessageW, SetCursor, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, CREATESTRUCTW, GWLP_USERDATA, HICON, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, HWND_NOTOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZEWE, MINMAXINFO,
    NCCALCSIZE_PARAMS,
    SET_WINDOW_POS_FLAGS, SIZE_MINIMIZED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, WINDOWPLACEMENT, WM_CLOSE,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_MOVE, WM_NCCALCSIZE, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT,
    WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WPF_RESTORETOMAXIMIZED,
    WS_EX_APPWINDOW, WS_EX_NOREDIRECTIONBITMAP, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};

use crate::config::{
    BackdropMaterial, BarEdge, BarStyle, CalendarMonthMode, CalendarPanelLayout, ComponentScope,
    Config, DockAnimPreset, GlassTintPreset, HotkeyBinding, HotkeyConfig, IconAlign, LanguagePref,
    MiddleClickAction, MultiMonitorMode, NotifBadgeStyle, NotificationIconEffect, QuickTileKind,
    SolidColorPreset, StartMenuLayout, SysMonitorLayout, SysMonitorMetric, TaskbarOverflowMode,
    ThemeMode, TrayNotificationEffect, TrayOverflowLayout, UpdateChannel, UpdateRoute,
    WindowAnimStyle, WindowScope,
};
use crate::flyouts::calendar::draw_analog_clock;
use crate::i18n::{strings, Lang, Strings};
use crate::native::{
    apply_window_material, copy_text_to_clipboard, enumerate_monitors, frame_interval_ms,
    is_current_process_elevated, max_display_refresh_hz, os_capabilities, read_text_from_clipboard,
    set_autostart_registry, shell_open_folder, shell_open_uri_deelevated, to_wide, MonitorDesc,
    WM_APP_UPDATE_READY,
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
    enumerate_all_installed_ime_profiles_ordered, ime_lang_badge, ime_lang_label,
    reorder_ime_profile_in_order, set_default_ime_profile, set_ime_profile_enabled, ImeIconCache,
    ImeProfileInfo,
};
use crate::taskbar::plugins::TaskbarDrawingStatus;
use crate::render::motion::{sample_spring_curve, Spring};
use crate::render::{
    create_batten_app_hicon, draw_animated_chevron, draw_bitmap, draw_dnd_bell_zz, draw_drag_grip,
    draw_fluent_nav_indicator, draw_fluent_slider_animated, draw_fluent_toggle, draw_glass_surface,
    draw_polyline, draw_soft_shadow, draw_text, draw_wallpaper_cover, draw_wallpaper_crop_rounded,
    draw_win11_search_icon, draw_win11_start_emblem, fill_circle, fill_rect, fill_round_rect,
    load_wallpaper_d2d_bitmap, load_wallpaper_preview_triple, query_monitor_wallpaper_info,
    stroke_circle, stroke_round_rect, ControlVisualState, DCompSurface, HitRect, RenderEngine,
    Rgba, ThemePalette, WallpaperSnapshot, WallpaperSource,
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

thread_local! {
    static RENDER_LANGUAGE: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::ZhCn) };
    static ACTIVE_UI_ANIM: std::cell::RefCell<Option<(UiAnimState, bool)>> =
        const { std::cell::RefCell::new(None) };
}

pub(in crate::settings_ui) fn with_ui_anim<R>(
    fallback: R,
    f: impl FnOnce(&mut UiAnimState, bool) -> R,
) -> R {
    ACTIVE_UI_ANIM.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some((ref mut anim, enabled)) = *guard {
                return f(anim, enabled);
            }
        }
        fallback
    })
}

struct UiAnimGuard<'a>(&'a mut UiAnimState);

impl<'a> UiAnimGuard<'a> {
    fn enter(state: &'a mut UiAnimState, animations_enabled: bool) -> Self {
        let taken = std::mem::take(state);
        ACTIVE_UI_ANIM.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                *guard = Some((taken, animations_enabled));
            }
        });
        Self(state)
    }
}

impl Drop for UiAnimGuard<'_> {
    fn drop(&mut self) {
        ACTIVE_UI_ANIM.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some((taken, _)) = guard.take() {
                    *self.0 = taken;
                }
            }
        });
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ComboId {
    Language,
    Material,
    DockPreset,
    WinAnim,
    NotificationIconEffect,
    TrayNotificationEffect,
    MiddleClickAction,
    FlyoutMaterial,
    ClockTimeFmt,
    ClockDateFmt,
    CalendarWeekStart,
    CalendarMonthMode,
    WinScope,
    OverflowMode,
    MonitorInterval,
    UpdateChannel,
    UpdateRoute,
    UpdateProxy,
    NotifHistoryLimit,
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

#[derive(Clone, Copy)]
struct SettingsSearchEntry {
    tab: SettingsTab,
    icon: &'static str,
    title_zh: &'static str,
    title_en: &'static str,
    desc_zh: &'static str,
    desc_en: &'static str,
    keywords: &'static str,
    scroll_bottom: bool,
}

const SETTINGS_SEARCH_INDEX: &[SettingsSearchEntry] = &[
    SettingsSearchEntry {
        tab: SettingsTab::MultiMonitor,
        icon: "\u{E7F4}",
        title_zh: "布局预设与显示器绑定",
        title_en: "Layout presets and display bindings",
        desc_zh: "保存、应用、导入或导出布局，指定当前屏幕组合的预设",
        desc_en: "Save, apply, import or export layouts and assign them to displays",
        keywords: "布局预设 屏幕组合 自动切换 导入 导出 layout preset profile display binding import export",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Tray,
        icon: "\u{E74C}",
        title_zh: "第三方任务栏组件管理",
        title_en: "Third-party taskbar components",
        desc_zh: "查看组件所在的屏幕、挂载状态与失败原因，逐项启用或禁用",
        desc_en: "View each component's display and hosting status or enable and disable management",
        keywords: "第三方 任务栏组件 扩展 管理 Argus 插件 component plugin extension hosting",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Material,
        icon: "\u{E790}",
        title_zh: "背景材质（液态玻璃 / 磨砂 / 云母）",
        title_en: "Backdrop Material (Liquid Glass / Frosted / Mica)",
        desc_zh: "切换液态玻璃、磨砂玻璃、Mica、Mica Alt 与纯色材质",
        desc_en: "Switch Liquid Glass, Frosted Glass, Mica, Mica Alt or Solid",
        keywords: "material liquid glass acrylic frosted mica solid 材质 玻璃 磨砂 云母",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Material,
        icon: "\u{E790}",
        title_zh: "明暗主题（跟随系统 / 深色 / 浅色）",
        title_en: "Color Theme (System / Dark / Light)",
        desc_zh: "调整任务栏、菜单和设置的浅色与深色模式",
        desc_en: "Switch System, Dark, or Light theme",
        keywords: "theme dark light system 主题 深色 浅色 夜间",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Material,
        icon: "\u{E790}",
        title_zh: "透明度与背景模糊强度",
        title_en: "Opacity & Backdrop Blur",
        desc_zh: "调节玻璃通透度、模糊度、着色偏色与边缘高光描边",
        desc_en: "Adjust transparency, blur, glass tint and edge highlight",
        keywords: "opacity blur tint highlight specular 透明 模糊 高光 描边 着色",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Material,
        icon: "\u{E790}",
        title_zh: "浮层面板独立材质设置",
        title_en: "Independent Flyout Material",
        desc_zh: "默认跟随任务栏并增强可读性；开启后可单独调节开始菜单与托盘弹窗材质、透明度及模糊",
        desc_en: "Follows taskbar by default with optical legibility veil; enable to override Start & flyout backdrop",
        keywords: "flyout start menu tray popup backdrop material opacity blur 浮层 弹窗 开始菜单 托盘 独立 透字",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Shape,
        icon: "\u{E8A1}",
        title_zh: "任务栏形态（Win11 全宽 / 悬浮 Dock）",
        title_en: "Bar Style (Win11 Bar / Floating Dock)",
        desc_zh: "切换贴边通栏或 macOS 风格悬浮胶囊 Dock 形态",
        desc_en: "Choose full-width Win11 bar or floating Dock capsule",
        keywords: "dock win11 bar style floating 形态 悬浮 胶囊",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Shape,
        icon: "\u{E8A1}",
        title_zh: "屏幕位置与图标对齐（左 / 中 / 右）",
        title_en: "Screen Edge & Icon Alignment",
        desc_zh: "设置底部或顶部停靠，以及应用图标居中/靠左/靠右排列",
        desc_en: "Bottom or Top edge and Left/Center/Right icon alignment",
        keywords: "edge top bottom align center left right 顶部 底部 对齐 居中",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Shape,
        icon: "\u{E8A1}",
        title_zh: "任务栏高度、图标大小与圆角外边距",
        title_en: "Bar Height, Icon Size & Dock Geometry",
        desc_zh: "调节任务栏高度、图标尺寸、间距、圆角与悬浮边距",
        desc_en: "Configure height, icon size, gap, corner radius and margin",
        keywords: "height size gap radius margin padding 高度 大小 间距 圆角 边距",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Taskbar,
        icon: "\u{E945}",
        title_zh: "悬停波浪放大与弹簧动效",
        title_en: "Dock Magnification & Spring Motion",
        desc_zh: "开启主屏与副屏 Dock 鱼眼放大、弹簧响应速度、回弹幅度与悬停弹跳",
        desc_en: "Primary/secondary Dock magnification, spring response, bounce and hover jump",
        keywords: "zoom magnification spring wave bounce preset secondary 放大 副屏 弹簧 波浪 弹跳",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Taskbar,
        icon: "\u{E945}",
        title_zh: "窗口最小化动画（macOS 神奇效果 / 缩放）",
        title_en: "Window Minimize Animation (Genie / Scale / Suck)",
        desc_zh: "选择系统原生、macOS 神奇 / 缩放 / 吸入效果或极速无动画",
        desc_en: "Pick Native, MacGenie, MacScale, MacSuck or Instant",
        keywords: "genie suck scale window anim minimize 动画 神奇 缩放 吸入 最小化",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Taskbar,
        icon: "\u{E945}",
        title_zh: "任务栏与托盘消息提醒",
        title_en: "Taskbar & Tray Message Alerts",
        desc_zh: "分别设置任务栏应用底色高亮/跳动与托盘图标原生闪烁",
        desc_en: "Configure taskbar app highlight/bounce and tray native blink separately",
        keywords: "notification attention tray highlight blink bounce 消息 提醒 托盘 底色 高亮 闪烁 跳动",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Interaction,
        icon: "\u{E962}",
        title_zh: "缩略图悬停延迟",
        title_en: "Thumbnail Hover Delay",
        desc_zh: "调整窗口缩略图弹出前的等待时间，设置悬停预览和 Aero Peek",
        desc_en: "Adjust when window thumbnails appear, and configure hover preview and Aero Peek",
        keywords: "thumbnail preview peek hover delay interaction 缩略图 预览 延迟 交互",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Interaction,
        icon: "\u{E962}",
        title_zh: "鼠标中键行为（任务栏 / 缩略图 / 音量）",
        title_en: "Middle-Click Behavior (Bar / Thumbnails / Volume)",
        desc_zh: "设置中键应用图标（新开/关闭/最小化还原）、中键关缩略图与中键静音",
        desc_en: "Configure middle-click on app icons, thumbnail close and mute",
        keywords: "middle click mbutton close launch mute interaction 鼠标中键 中键 新建 关闭 静音 交互",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::StartMenu,
        icon: "\u{E71D}",
        title_zh: "开始菜单排版、最近使用、固定网格与底栏入口",
        title_en: "Start Menu Layout, Recent Items & Pinned Grid",
        desc_zh: "切换紧凑/标准/大屏排版、最近使用区、底栏文件夹以及固定列数行数",
        desc_en: "Configure Start menu size, Recent items, footer shortcuts and grid",
        keywords: "start menu layout compact standard spacious recent grid cols rows 开始 排版 最近使用 网格 行数 列数 底栏",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::StartMenu,
        icon: "\u{E71D}",
        title_zh: "显示搜索按钮与任务视图按钮",
        title_en: "Search & Task View Bar Buttons",
        desc_zh: "控制任务栏上是否显示搜索与多桌面任务视图入口图标",
        desc_en: "Show or hide Search and Task View buttons on taskbar",
        keywords: "search task view button bar 搜索 任务视图 按钮",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Tray,
        icon: "\u{E70E}",
        title_zh: "托盘溢出面板布局、列数与滚动",
        title_en: "Tray Overflow Layout, Count & Scroll",
        desc_zh: "配置系统托盘图标间距、溢出面板行列数与滚轮滚动",
        desc_en: "Configure tray icon spacing, overflow grid count and scroll",
        keywords: "tray overflow icon gap scroll 托盘 溢出 图标 间距 滚动",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::QuickSettings,
        icon: "\u{E767}",
        title_zh: "状态栏显示项与滚轮调节音量",
        title_en: "Status Bar Icons & Scroll-Wheel Volume",
        desc_zh: "控制右下角状态胶囊中的 WLAN、蓝牙、音量、电池显示及滚轮调音量开关",
        desc_en: "Toggle WLAN, Bluetooth, volume, battery status icons and wheel volume control",
        keywords: "status bar capsule wifi bluetooth volume battery scroll wheel quick settings 状态栏 胶囊 显示项 网络 蓝牙 音量 电池 滚轮 滚动 调节音量 快捷控制",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::QuickSettings,
        icon: "\u{E713}",
        title_zh: "快捷控制中心磁贴排序与显示",
        title_en: "Quick Settings Tiles",
        desc_zh: "自定义 WLAN、蓝牙、夜间模式、投屏、电源模式等快捷开关",
        desc_en: "Toggle tiles in Quick Settings flyout and DDC/CI brightness",
        keywords: "quick settings wifi bluetooth brightness tiles 快捷控制 磁贴 亮度 夜间模式",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Clock,
        icon: "\u{E823}",
        title_zh: "时钟单行排版、日期格式、日历尺寸与表盘农历",
        title_en: "Clock Layout, Calendar Size, Analog Dial & Lunar",
        desc_zh: "自定义时间日期是否显示与单行排版、日历面板尺寸与表盘",
        desc_en: "Customize single-line clock, date toggle, calendar size and analog dial",
        keywords: "clock date time single line calendar layout compact expanded header analog lunar 时间 日期 单行 表盘 日历 排版 紧凑 农历",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Notifications,
        icon: "\u{EA8F}",
        title_zh: "勿扰模式、通知角标样式、分组与历史保留上限",
        title_en: "Do Not Disturb, Notification Badge, Grouping & History Limit",
        desc_zh: "配置任务栏通知角标样式、面板宽度、按应用聚合、预览图片及历史通知保留条数",
        desc_en: "Configure badge style, panel width, grouping, card images, and history retention limit",
        keywords: "notification dnd badge dot width group image history limit retention 通知 勿扰 角标 圆点 宽度 分组 聚合 图片 历史 保留 上限 条数",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Monitor,
        icon: "\u{E9D9}",
        title_zh: "任务栏性能监控（样式 / 指标排序 / 功耗与曲线）",
        title_en: "Performance Monitor (Styles, Order & Curves)",
        desc_zh: "支持两行并列 / 实时曲线 / 圆角胶囊 / 大字数值与 17 项硬件指标拖拽排序",
        desc_en: "Labels, Curves, Capsules & Figures styles with drag-reordered metrics and amber alerts",
        keywords: "monitor cpu gpu power temp vram fan mem ram disk net uptime curve figure capsule alert 监控 性能 硬件 功耗 温度 频率 显存 风扇 网速 内存 磁盘 曲线 胶囊 大字 预警",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Ime,
        icon: "\u{E775}",
        title_zh: "输入法管理、默认输入法与语言栏",
        title_en: "IME Manager, Default IME & Language Bar",
        desc_zh: "启用/禁用输入法、一键设置系统默认输入法并显示语言栏",
        desc_en: "Enable/disable IMEs, set Windows default IME and toggle language bar",
        keywords: "ime input method default override langbar mrsrf 默认 输入法 语言栏 启用 禁用",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Ime,
        icon: "\u{E8AB}",
        title_zh: "Win+Space 输入法切换顺序",
        title_en: "Win+Space Input Method Order",
        desc_zh: "固定输入法切换面板与菜单排列顺序，支持拖动左侧抓手调整排列顺序",
        desc_en: "Keep a fixed Win+Space cycle order and drag handles to reorder",
        keywords: "ime order win space sort sequence drag 输入法 顺序 排序 固定 切换 拖动",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::AutoHide,
        icon: "\u{E740}",
        title_zh: "全屏避让、自动隐藏与边缘触发热区",
        title_en: "Auto-Hide, Fullscreen Avoidance & Hotzone",
        desc_zh: "配置全屏自动躲避、边缘呼出像素厚度、延迟与排除应用",
        desc_en: "Fullscreen hide, edge trigger thickness, delays and exclusions",
        keywords: "autohide auto hide fullscreen edge trigger delay exclude 自动隐藏 全屏 热区 延迟",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::MultiMonitor,
        icon: "\u{E7F4}",
        title_zh: "多显示器模式与组件分布规则",
        title_en: "Multi-Monitor & Component Scopes",
        desc_zh: "设置所有屏幕/仅主屏、窗口归属策略与各组件显示屏幕",
        desc_en: "Per-monitor bar mode, window scope and per-component display rules",
        keywords: "monitor display multi screen scope overflow 多显示器 主屏 副屏 组件分布",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Hotkeys,
        icon: "\u{E765}",
        title_zh: "原生面板替换与系统快捷键接管",
        title_en: "Native Replacement & Hotkeys",
        desc_zh: "管理 Win / Win+S / Win+Tab / Win+A / Win+N / Win+Space 及自定义热键",
        desc_en: "Manage Win, Win+S, Win+Tab, Win+A, Win+N, Win+Space & custom keys",
        keywords: "hotkey shortcut win+a win+s win+n win+tab win+space replace 快捷键 热键 接管 替换 输入法切换",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Hotkeys,
        icon: "\u{E7BA}",
        title_zh: "紧急恢复原生任务栏快捷键 (Ctrl+Alt+Shift+R)",
        title_en: "Emergency Native Restore Hotkey",
        desc_zh: "开关随时一键退出 Batten 并还原原生任务栏的安全热键",
        desc_en: "Toggle Ctrl+Alt+Shift+R safety hotkey",
        keywords: "emergency restore ctrl alt shift r 紧急 恢复 原生",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::System,
        icon: "\u{E770}",
        title_zh: "界面语言、管理员权限与开机自启",
        title_en: "Language, Admin Privilege & Autostart",
        desc_zh: "切换中文/English、提权、隐藏原生任务栏与开机启动",
        desc_en: "Switch UI language, elevation, hide native bar and autostart",
        keywords: "language chinese english admin uipi autostart hide native 语言 管理员 开机自启 隐藏原生",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::System,
        icon: "\u{E777}",
        title_zh: "恢复默认设置、重启与退出 Batten",
        title_en: "Reset Defaults, Restart & Exit",
        desc_zh: "重置配置默认值、热重启应用或退出并恢复原生任务栏",
        desc_en: "Reset to defaults, hot-restart app or restore native taskbar",
        keywords: "reset defaults restart exit restore 恢复默认 重启 退出",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Updates,
        icon: "\u{E895}",
        title_zh: "检查更新、应用内自更新与加速代理",
        title_en: "In-App Self-Update, Channel & Proxy",
        desc_zh: "自动检查、在线下载替换、本地安装包自更新、通道与加速代理",
        desc_en: "Auto-check, in-app self-update, local .exe update, channel and proxy",
        keywords: "update check release channel beta stable route proxy gh-proxy self-update local 更新 检查 自更新 本地更新 替换 安装包 通道 代理 线路",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::About,
        icon: "\u{E946}",
        title_zh: "关于、诊断信息、许可证与日志目录",
        title_en: "About, Diagnostics, License & Logs",
        desc_zh: "复制环境诊断信息、查看更新内容/MIT 许可证与打开配置日志文件夹",
        desc_en: "Copy diagnostics, view changelog/MIT license and open config logs",
        keywords: "about github diagnostics license thirdparty logs config 关于 诊断 许可证 日志 目录",
        scroll_bottom: false,
    },
];

#[derive(Clone)]
struct ComboOption {
    label: String,
    selected: bool,
    act: SettingAct,
}

#[derive(Clone)]
struct OpenComboMenu {
    id: ComboId,
    trigger_rect: HitRect,
    options: Vec<ComboOption>,
}

pub(in crate::settings_ui) struct UiAnimState {
    nav_width: Spring,
    nav_width_inited: bool,
    nav_indicator_y: Spring,
    nav_indicator_h: Spring,
    nav_indicator_inited: bool,
    last_nav_scroll_y: f32,
    combo_chevrons: HashMap<ComboId, Spring>,
    combo_popup_open: Spring,
    closing_combo: Option<OpenComboMenu>,
    toggles: HashMap<u64, Spring>,
    seg_pills: HashMap<u64, (Spring, Spring)>,
    slider_hover: HashMap<u64, Spring>,
    slider_press: HashMap<u64, Spring>,
}

impl Default for UiAnimState {
    fn default() -> Self {
        Self {
            nav_width: Spring::new(0.0, 0.22, 0.03),
            nav_width_inited: false,
            nav_indicator_y: Spring::new(0.0, 0.20, 0.06),
            nav_indicator_h: Spring::new(16.0, 0.20, 0.06),
            nav_indicator_inited: false,
            last_nav_scroll_y: 0.0,
            combo_chevrons: HashMap::new(),
            combo_popup_open: Spring::new(0.0, 0.19, 0.04),
            closing_combo: None,
            toggles: HashMap::new(),
            seg_pills: HashMap::new(),
            slider_hover: HashMap::new(),
            slider_press: HashMap::new(),
        }
    }
}

impl UiAnimState {
    pub(in crate::settings_ui) fn hash_key<T: Hash>(value: &T) -> u64 {
        let mut h = DefaultHasher::new();
        value.hash(&mut h);
        h.finish()
    }

    pub(in crate::settings_ui) fn toggle_progress(&mut self, key: u64, on: bool, animate: bool) -> f32 {
        let target = if on { 1.0 } else { 0.0 };
        let sp = self
            .toggles
            .entry(key)
            .or_insert_with(|| Spring::new(target, 0.20, 0.06));
        if animate {
            sp.set_target(target);
        } else {
            sp.snap(target);
        }
        sp.value.clamp(0.0, 1.0)
    }

    fn combo_open_progress(&mut self, id: ComboId, is_open: bool, animate: bool) -> f32 {
        let target = if is_open { 1.0 } else { 0.0 };
        let sp = self
            .combo_chevrons
            .entry(id)
            .or_insert_with(|| Spring::new(target, 0.20, 0.06));
        if animate {
            sp.set_target(target);
        } else {
            sp.snap(target);
        }
        sp.value.clamp(0.0, 1.0)
    }

    fn slider_visual_weights(
        &mut self,
        key: u64,
        state: ControlVisualState,
        animate: bool,
    ) -> (f32, f32) {
        let h_target = if state == ControlVisualState::Hover { 1.0 } else { 0.0 };
        let p_target = if matches!(state, ControlVisualState::Pressed | ControlVisualState::Dragging) {
            1.0
        } else {
            0.0
        };
        let h_sp = self
            .slider_hover
            .entry(key)
            .or_insert_with(|| Spring::new(h_target, 0.14, 0.0));
        let p_sp = self
            .slider_press
            .entry(key)
            .or_insert_with(|| Spring::new(p_target, 0.14, 0.0));
        if animate {
            h_sp.set_target(h_target);
            p_sp.set_target(p_target);
        } else {
            h_sp.snap(h_target);
            p_sp.snap(p_target);
        }
        (h_sp.value.clamp(0.0, 1.0), p_sp.value.clamp(0.0, 1.0))
    }

    fn seg_pill_bounds(
        &mut self,
        key: u64,
        target_rel_x: f32,
        target_w: f32,
        animate: bool,
    ) -> (f32, f32) {
        let (x_sp, w_sp) = self
            .seg_pills
            .entry(key)
            .or_insert_with(|| (Spring::new(target_rel_x, 0.20, 0.05), Spring::new(target_w, 0.20, 0.05)));
        if !animate {
            x_sp.snap(target_rel_x);
            w_sp.snap(target_w);
        } else {
            x_sp.set_target(target_rel_x);
            w_sp.set_target(target_w);
        }
        (x_sp.value, w_sp.value.max(4.0))
    }

    fn step(&mut self, dt: f32, animate: bool) -> bool {
        if !animate {
            let mut snapped = false;
            let mut snap_sp = |sp: &mut Spring, px: bool| {
                let eps = if px { 0.25 } else { 0.002 };
                let veps = if px { 0.5 } else { 0.01 };
                if (sp.value - sp.target).abs() >= eps || sp.velocity.abs() >= veps {
                    let t = sp.target;
                    sp.snap(t);
                    snapped = true;
                }
            };
            snap_sp(&mut self.nav_width, true);
            snap_sp(&mut self.nav_indicator_y, true);
            snap_sp(&mut self.nav_indicator_h, true);
            snap_sp(&mut self.combo_popup_open, false);
            for sp in self.combo_chevrons.values_mut() {
                snap_sp(sp, false);
            }
            for sp in self.toggles.values_mut() {
                snap_sp(sp, false);
            }
            for (x_sp, w_sp) in self.seg_pills.values_mut() {
                snap_sp(x_sp, true);
                snap_sp(w_sp, true);
            }
            for sp in self.slider_hover.values_mut() {
                snap_sp(sp, false);
            }
            for sp in self.slider_press.values_mut() {
                snap_sp(sp, false);
            }
            if self.closing_combo.take().is_some() {
                self.combo_popup_open.snap(0.0);
                snapped = true;
            }
            return snapped;
        }

        let mut moving = false;
        let step_px = |sp: &mut Spring| -> bool {
            let m = sp.step(dt);
            if (sp.value - sp.target).abs() < 0.25 && sp.velocity.abs() < 0.5 {
                let t = sp.target;
                sp.snap(t);
                false
            } else {
                m
            }
        };
        if self.nav_width_inited {
            moving |= step_px(&mut self.nav_width);
        }
        if self.nav_indicator_inited {
            moving |= step_px(&mut self.nav_indicator_y);
            moving |= step_px(&mut self.nav_indicator_h);
        }
        moving |= self.combo_popup_open.step(dt);
        if self.closing_combo.is_some()
            && self.combo_popup_open.target <= 0.01
            && self.combo_popup_open.value <= 0.01
        {
            self.closing_combo = None;
            self.combo_popup_open.snap(0.0);
        }
        for sp in self.combo_chevrons.values_mut() {
            moving |= sp.step(dt);
        }
        for sp in self.toggles.values_mut() {
            moving |= sp.step(dt);
        }
        for (x_sp, w_sp) in self.seg_pills.values_mut() {
            moving |= step_px(x_sp);
            moving |= step_px(w_sp);
        }
        for sp in self.slider_hover.values_mut() {
            moving |= sp.step(dt);
        }
        for sp in self.slider_press.values_mut() {
            moving |= sp.step(dt);
        }
        moving
    }

    fn is_animating(&self) -> bool {
        let unit = |sp: &Spring| (sp.value - sp.target).abs() >= 0.002 || sp.velocity.abs() >= 0.01;
        let px = |sp: &Spring| (sp.value - sp.target).abs() >= 0.25 || sp.velocity.abs() >= 0.5;
        (self.nav_width_inited && px(&self.nav_width))
            || (self.nav_indicator_inited && (px(&self.nav_indicator_y) || px(&self.nav_indicator_h)))
            || unit(&self.combo_popup_open)
            || self.combo_chevrons.values().any(unit)
            || self.toggles.values().any(unit)
            || self.seg_pills.values().any(|(x, w)| px(x) || px(w))
            || self.slider_hover.values().any(unit)
            || self.slider_press.values().any(unit)
    }

    fn clear_page_controls(&mut self) {
        self.combo_chevrons.clear();
        self.toggles.clear();
        self.seg_pills.clear();
        self.slider_hover.clear();
        self.slider_press.clear();
        self.cancel_closing_combo();
    }

    fn cancel_closing_combo(&mut self) {
        self.closing_combo = None;
        self.combo_popup_open.snap(0.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordTarget {
    Launcher,
    QuickSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DetailZoomKind {
    SurfaceClarity,
    EdgeHighlight,
    OuterShadow,
    CornerRadius,
    EndPadding,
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
    TrayNotificationEffect(TrayNotificationEffect),
    ToggleAnimations,
    ToggleBounce,
    ToggleThumbs,
    ToggleAeroPeek,
    MiddleClickApp(MiddleClickAction),
    ToggleMiddleClickThumbClose,
    ToggleMiddleClickQsMute,
    ThumbDelay,
    ToggleFullscreenAvoid,
    ToggleAutoHide,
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
    ToggleImeProfileDefault(usize),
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
    Paint,
    AnimTick,
    FlashExpired,
    WallpaperRetry,
}

pub enum SettingsSideEffect {
    ApplyProfile(crate::profiles::Layout),
    RefreshComponents,
    ToggleComponent(String, bool),
    None,
    ConfigPreview,
    ConfigSaved,
    PartialSaved(Config),
    ResyncNativeTray,
    ImeProfilesChanged,
    SetRunAsAdmin(bool),
    InstallStagedUpdate,
    PickAndInstallLocalUpdate,
    RestartApp,
    RestoreAndExit,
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
                header_bg: Rgba::new(32, 32, 32, 0.88),
                nav_bg: Rgba::new(32, 32, 32, 0.62),
                inspector_bg: Rgba::new(40, 40, 40, 0.92),
                divider: Rgba::new(255, 255, 255, 0.08),
                nav_hover: Rgba::new(255, 255, 255, 0.055),
                nav_selected: Rgba::new(255, 255, 255, 0.075),
                canvas_bg: Rgba::new(32, 32, 32, 0.96),
                card_bg: Rgba::new(255, 255, 255, 0.055),
                card_hover: Rgba::new(255, 255, 255, 0.085),
                card_active: pal.accent.with_alpha(0.18),
                card_border: Rgba::new(255, 255, 255, 0.075),
                ctrl_bg: Rgba::new(255, 255, 255, 0.065),
                ctrl_hover: Rgba::new(255, 255, 255, 0.095),
                ctrl_pressed: Rgba::new(255, 255, 255, 0.045),
                ctrl_border: Rgba::new(255, 255, 255, 0.095),
                ink_primary: Rgba::new(255, 255, 255, 0.94),
                ink_secondary: Rgba::new(196, 198, 204, 0.78),
                accent: pal.accent,
                accent_text: pal.accent_text,
                pill_bg: Rgba::new(255, 255, 255, 0.14),
                danger: Rgba::new(255, 92, 82, 1.0),
            }
        } else {
            Self {
                dark: false,
                header_bg: Rgba::new(241, 247, 255, 0.90),
                nav_bg: Rgba::new(229, 240, 255, 0.72),
                inspector_bg: Rgba::new(244, 249, 255, 0.94),
                divider: Rgba::new(0, 0, 0, 0.065),
                nav_hover: Rgba::new(0, 0, 0, 0.04),
                nav_selected: pal.accent.with_alpha(0.12),
                canvas_bg: Rgba::new(248, 251, 255, 0.98),
                card_bg: Rgba::new(255, 255, 255, 0.78),
                card_hover: Rgba::new(246, 246, 246, 0.96),
                card_active: pal.accent.with_alpha(0.11),
                card_border: Rgba::new(0, 0, 0, 0.065),
                ctrl_bg: Rgba::new(255, 255, 255, 0.85),
                ctrl_hover: Rgba::new(245, 245, 245, 0.96),
                ctrl_pressed: Rgba::new(236, 236, 236, 0.96),
                ctrl_border: Rgba::new(0, 0, 0, 0.095),
                ink_primary: Rgba::new(26, 26, 26, 0.92),
                ink_secondary: Rgba::new(96, 96, 96, 0.86),
                accent: pal.accent,
                accent_text: pal.accent_text,
                pill_bg: Rgba::new(0, 0, 0, 0.12),
                danger: Rgba::new(196, 43, 28, 1.0),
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
    active_dim_hint: Option<&'static str>,
    anim_timer_active: bool,
    last_anim_tick: Instant,
    saved_baseline: Option<Config>,
    saved_flash_until: Option<Instant>,
    save_error_msg: Option<String>,
    pending_close_confirm: bool,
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
    reorder_drag: Option<ReorderDragState>,
    reorder_list_meta: Option<ReorderListMeta>,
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
            let hwnd = CreateWindowExW(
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
            )?;
            const WM_SETICON_MSG: u32 = 0x0080;
            if !icon_big.0.is_null() {
                let _ = SendMessageW(hwnd, WM_SETICON_MSG, WPARAM(1), LPARAM(icon_big.0 as isize));
            }
            if !icon_small.0.is_null() {
                let _ = SendMessageW(hwnd, WM_SETICON_MSG, WPARAM(0), LPARAM(icon_small.0 as isize));
            }
            let surface = DCompSurface::new_popup(engine, hwnd, 1, 1)?;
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
                active_dim_hint: None,
                anim_timer_active: false,
                last_anim_tick: Instant::now(),
                last_slider_preview_at: None,
                pending_slider_preview: false,
                saved_baseline: None,
                saved_flash_until: None,
                save_error_msg: None,
                pending_close_confirm: false,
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
                reorder_drag: None,
                reorder_list_meta: None,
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
                } else if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::ConfigSaved
            }
            CommitOutcome::PartialAutostartFailed => {
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                self.saved_baseline
                    .clone()
                    .map(SettingsSideEffect::PartialSaved)
                    .unwrap_or(SettingsSideEffect::None)
            }
            CommitOutcome::Failed => {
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
                let _ = KillTimer(self.hwnd, TIMER_WALLPAPER_RETRY);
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
        let has_preview = matches!(
            self.tab,
            SettingsTab::Material | SettingsTab::Shape | SettingsTab::Taskbar
        );
        Self::compute_inspector_w(self.w_log as f32, has_preview)
    }

    fn navigation_width(&self) -> f32 {
        self.navigation_layout.width(self.w_log as f32, self.inspector_width())
    }

    fn navigation_viewport(height: f32, compact: bool) -> (f32, f32) {
        let search_height = if compact { 38.0 } else { 44.0 };
        let bottom = (height - 2.0).max(1.0);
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
        (stage_w * 0.46)
            .clamp(184.0, 480.0)
            .min((hf - HEADER_H - 160.0).max(168.0))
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

    fn compute_responsive_seg_rows(opt_count: usize, needed_w: f32, avail_w: f32) -> usize {
        if opt_count >= 4 && needed_w > avail_w * 0.94 {
            2
        } else {
            1
        }
    }

    fn compute_stage_geom(center_x: f32, center_w: f32, has_preview: bool) -> (f32, f32) {
        let c_pad_x = if center_w < 360.0 {
            10.0
        } else if center_w < 540.0 {
            16.0
        } else if center_w < 960.0 {
            28.0
        } else {
            40.0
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

    fn ensure_anim_timer(&mut self) {
        if !self.anim_timer_active && self.visible {
            let interval = frame_interval_ms(self.display_hz);
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_ANIM, interval, None);
            }
            self.anim_timer_active = true;
            self.last_anim_tick = Instant::now();
        }
    }

    fn stop_anim_timer(&mut self) {
        if self.anim_timer_active {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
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

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config) {
        let req_w = self.w_px.max(1);
        let req_h = self.h_px.max(1);
        if self.surface.width != req_w || self.surface.height != req_h {
            let _ = self.surface.resize(req_w, req_h);
        }
        if self.surface.device_generation != self.surface_gen {
            self.surface_gen = self.surface.device_generation;
            self.icons.clear();
            self.ime_icons.clear();
            self.wallpaper_cache = None;
            self.invalidate_wallpaper_cache();
        }
        let pal = ThemePalette::from_config(cfg);
        let dark = cfg.is_dark();
        let fc = FluentColors::from_palette(&pal, dark);
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        RENDER_LANGUAGE.with(|c| c.set(lang));
        let drag_act = self.dragging_slider.clone();
        let hovered = if drag_act.is_some() { None } else { self.hovered };
        let pressed = if drag_act.is_some() { None } else { self.pressed };
        let dragging_slider = drag_act.as_ref();
        let recording = self.recording;
        let curve_play_t = self.curve_play_t;
        let popup_val = if self.popup_demo_active {
            Some(self.popup_demo_spring.value)
        } else {
            None
        };
        let active_dim_hint = self.active_dim_hint;
        let detail_zoom = self.detail_zoom;
        let preview_scales = self.preview_scales.clone();
        let preview_bounces = self.preview_bounces.clone();
        let preview_hover_phase = self.preview_hover_phase_sec;
        let preview_hover_int = self.preview_hover_intensity.clone();
        let display_hz = self.display_hz;
        let tab = self.tab;
        let wf = self.w_log as f32;
        let hf = self.h_log as f32;

        let has_preview = matches!(
            tab,
            SettingsTab::Material | SettingsTab::Shape | SettingsTab::Taskbar
        );
        let insp_w = Self::compute_inspector_w(wf, has_preview);
        let wide_split = insp_w > 0.0;
        let target_nav_w = self.navigation_layout.width(wf, insp_w);
        if !self.ui_anim.nav_width_inited
            || self.navigation_resize.is_some()
            || !cfg.animations_enabled
        {
            self.ui_anim.nav_width.snap(target_nav_w);
            self.ui_anim.nav_width_inited = true;
        } else {
            self.ui_anim.nav_width.set_target(target_nav_w);
        }
        let nav_w = self.ui_anim.nav_width.value;
        let compact_nav = nav_w < 100.0;
        let nav_label_alpha = ((nav_w - NAV_COLLAPSED_W - 24.0) / 76.0).clamp(0.0, 1.0);
        let center_x = nav_w;
        let center_w = (wf - nav_w - insp_w).max(120.0);
        let insp_x = wf - insp_w;

        let mut next_preview_zone: Option<HitRect> = None;
        let mut next_preview_origin_x = self.preview_origin_x;
        let mut next_preview_pitch = self.preview_pitch;
        let mut next_preview_count = self.preview_icon_count;

        self.hits.clear();
        let dirty = self.is_dirty(cfg);
        let flash_saved = self
            .saved_flash_until
            .map(|u| Instant::now() < u)
            .unwrap_or(false);
        let copied_diag_flash = self
            .copied_diag_until
            .map(|u| Instant::now() < u)
            .unwrap_or(false);
        let update_snap = self
            .update_status
            .lock()
            .map(|g| g.clone())
            .unwrap_or(UpdateStatus::NotConfigured);
        let has_update_badge = matches!(
            update_snap,
            UpdateStatus::Available { .. } | UpdateStatus::Ready { .. }
        );
        let pending_close = self.pending_close_confirm;
        let running_exes = self.running_exes.clone();
        let taskbar_drawings = self.taskbar_drawings.clone();
        let open_combo = self.open_combo;
        let live_sys = Arc::clone(&self.live_sys);
        let mut pending_combo: Option<OpenComboMenu> = None;
        let reorder_drag = self.reorder_drag;
        self.reorder_list_meta = None;
        let monitors = self.monitors_cache.clone();
        let def_cfg = Config::default_for_current_system();

        if has_preview {
            self.ensure_wallpaper_loaded();
        }
        let wp_snap = self.wallpaper_cache.clone();
        self.surface.begin_draw(self.scale);
        let dc = &self.surface.dc;

        // 1. Fluent WinUI 3 Window Surfaces
        fill_rect(dc, 0.0, 0.0, wf, HEADER_H, fc.header_bg);
        fill_rect(dc, 0.0, HEADER_H - 1.0, wf, 1.0, fc.divider);
        fill_rect(dc, 0.0, HEADER_H, nav_w, hf - HEADER_H, fc.nav_bg);
        fill_rect(dc, center_x, HEADER_H, center_w, hf - HEADER_H, fc.canvas_bg);
        let divider_active = self.nav_divider_hovered || self.navigation_resize.is_some();
        let divider_color = if divider_active { fc.accent } else { fc.divider };
        let divider_width = if divider_active { 2.0 } else { 1.0 };
        fill_rect(dc, nav_w - 1.0, HEADER_H, divider_width, hf - HEADER_H, divider_color);
        if wide_split {
            fill_rect(dc, insp_x, HEADER_H, insp_w, hf - HEADER_H, fc.inspector_bg);
            fill_rect(dc, insp_x, HEADER_H, 1.0, hf - HEADER_H, fc.divider);
        }

        // 2. Title Bar (Nav Toggle + App Icon + Title Left | Draft Actions + Fluent Caption Buttons Right)
        const MIN_DRAG_W: f32 = 48.0;
        let can_toggle_nav = wf >= NAV_EXPAND_MIN_WINDOW_W;
        let mut nav_tog_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
        let logo_x = if can_toggle_nav {
            let r_nav_tog = HitRect::new(8.0, 9.0, 32.0, 32.0);
            let st_nt = Self::item_state(self.hits.len(), hovered, pressed, false);
            if st_nt != ControlVisualState::Rest {
                fill_round_rect(
                    dc,
                    r_nav_tog.x,
                    r_nav_tog.y,
                    r_nav_tog.w,
                    r_nav_tog.h,
                    4.0,
                    if st_nt == ControlVisualState::Pressed {
                        fc.ctrl_pressed
                    } else {
                        fc.nav_hover
                    },
                );
            }
            draw_text(
                dc,
                "\u{E700}",
                &engine.fonts.icon_sm,
                r_nav_tog.x,
                r_nav_tog.y,
                r_nav_tog.w,
                r_nav_tog.h,
                fc.ink_primary,
            );
            nav_tog_rect = r_nav_tog;
            self.hits.push(HitItem {
                semantics: None,
                rect: r_nav_tog,
                act: SettingAct::ToggleNavCollapse,
                is_slider: false,
            });
            46.0
        } else {
            16.0
        };
        crate::render::draw_batten_logo(dc, logo_x, 12.0, 26.0);
        let title_x = logo_x + 34.0;

        let cap_w = 46.0;
        let r_close = HitRect::new(wf - cap_w, 0.0, cap_w, HEADER_H - 1.0);
        let r_max = HitRect::new(r_close.x - cap_w, 0.0, cap_w, HEADER_H - 1.0);
        let r_min = HitRect::new(r_max.x - cap_w, 0.0, cap_w, HEADER_H - 1.0);
        let pill_y = 10.0;
        let pill_h = 30.0;

        let mut left_btn_edge = r_min.x - 10.0;
        let mut err_shown_in_header = false;
        if let Some(ref err_txt) = self.save_error_msg {
            let ew = (engine.measure_text_width(err_txt, &engine.fonts.caption_bold_left, 240.0, 22.0) + 20.0)
                .clamp(96.0, 248.0);
            if left_btn_edge - ew >= MIN_DRAG_W + 60.0 {
                let ex = left_btn_edge - ew;
                fill_round_rect(
                    dc,
                    ex,
                    pill_y + 2.0,
                    ew,
                    26.0,
                    4.0,
                    fc.danger.with_alpha(if dark { 0.22 } else { 0.14 }),
                );
                draw_text(
                    dc,
                    err_txt,
                    &engine.fonts.caption_bold_left,
                    ex + 10.0,
                    pill_y + 2.0,
                    ew - 16.0,
                    26.0,
                    fc.danger,
                );
                left_btn_edge = ex - 8.0;
                err_shown_in_header = true;
            }
        }
        if dirty {
            let save_w = (engine.measure_text_width(s.draft_save, &engine.fonts.caption_bold_center, 110.0, 24.0) + 28.0)
                .clamp(68.0, 110.0);
            if left_btn_edge - save_w >= MIN_DRAG_W {
                let r_save = HitRect::new(left_btn_edge - save_w, pill_y, save_w, pill_h);
                let st_save = Self::item_state(self.hits.len(), hovered, pressed, false);
                let save_bg = match st_save {
                    ControlVisualState::Hover => Rgba::lerp(fc.accent, Rgba::new(255, 255, 255, 1.0), 0.10),
                    ControlVisualState::Pressed => Rgba::lerp(fc.accent, Rgba::new(0, 0, 0, 1.0), 0.12),
                    _ => fc.accent,
                };
                fill_round_rect(dc, r_save.x, r_save.y, r_save.w, r_save.h, 4.0, save_bg);
                draw_text(
                    dc,
                    s.draft_save,
                    &engine.fonts.caption_bold_center,
                    r_save.x,
                    r_save.y,
                    r_save.w,
                    r_save.h,
                    fc.accent_text,
                );
                self.hits.push(HitItem {
                    semantics: None,
                    rect: r_save,
                    act: SettingAct::SaveDraft,
                    is_slider: false,
                });
                left_btn_edge = r_save.x - 8.0;

                let rev_w = (engine.measure_text_width(s.draft_revert, &engine.fonts.caption_bold_center, 110.0, 24.0) + 28.0)
                    .clamp(64.0, 104.0);
                if left_btn_edge - rev_w >= MIN_DRAG_W {
                    let r_rev = HitRect::new(left_btn_edge - rev_w, pill_y, rev_w, pill_h);
                    let st_rev = Self::item_state(self.hits.len(), hovered, pressed, false);
                    Self::draw_fluent_btn(dc, r_rev, 4.0, &fc, st_rev);
                    draw_text(
                        dc,
                        s.draft_revert,
                        &engine.fonts.caption_bold_center,
                        r_rev.x,
                        r_rev.y,
                        r_rev.w,
                        r_rev.h,
                        fc.ink_primary,
                    );
                    self.hits.push(HitItem {
                        semantics: None,
                        rect: r_rev,
                        act: SettingAct::RevertDraft,
                        is_slider: false,
                    });
                    left_btn_edge = r_rev.x - 8.0;

                    let uns_txt = if lang == Lang::ZhCn { "未保存" } else { "Unsaved" };
                    let uns_w = engine.measure_text_width(uns_txt, &engine.fonts.caption_left, 80.0, 20.0) + 18.0;
                    let ux = left_btn_edge - uns_w - 2.0;
                    if ux >= MIN_DRAG_W + 4.0 {
                        fill_round_rect(dc, ux, pill_y + 11.5, 7.0, 7.0, 3.5, Rgba::new(245, 158, 11, 1.0));
                        draw_text(
                            dc,
                            uns_txt,
                            &engine.fonts.caption_left,
                            ux + 11.0,
                            pill_y,
                            uns_w - 8.0,
                            pill_h,
                            fc.ink_secondary,
                        );
                        left_btn_edge = ux - 8.0;
                    }
                }
            }
        } else {
            let badge_txt = if flash_saved {
                format!("{} · {}Hz", s.draft_saved_flash, display_hz)
            } else {
                format!("{} · {}Hz", s.live_apply_badge, display_hz)
            };
            let badge_w = (engine.measure_text_width(&badge_txt, &engine.fonts.caption_left, 220.0, 24.0) + 28.0)
                .clamp(116.0, 224.0);
            if left_btn_edge - badge_w >= 140.0 {
                let bx = left_btn_edge - badge_w;
                fill_round_rect(
                    dc,
                    bx,
                    pill_y + 2.0,
                    badge_w,
                    26.0,
                    4.0,
                    Rgba::new(34, 197, 94, if dark { 0.16 } else { 0.10 }),
                );
                fill_round_rect(dc, bx + 9.0, pill_y + 12.0, 6.0, 6.0, 3.0, Rgba::new(34, 197, 94, 1.0));
                draw_text(
                    dc,
                    &badge_txt,
                    &engine.fonts.caption_left,
                    bx + 19.0,
                    pill_y + 2.0,
                    badge_w - 24.0,
                    26.0,
                    if dark {
                        Rgba::new(134, 239, 172, 0.96)
                    } else {
                        Rgba::new(21, 128, 61, 0.96)
                    },
                );
                left_btn_edge = bx - 8.0;
            }
        }

        if left_btn_edge >= title_x + 36.0 {
            draw_text(
                dc,
                "Batten",
                &engine.fonts.body_bold_left,
                title_x,
                0.0,
                (left_btn_edge - title_x - 4.0).clamp(24.0, 150.0),
                HEADER_H,
                fc.ink_primary,
            );
        }

        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WndUd;
            if !ptr.is_null() {
                (*ptr).hdr_drag_max_x.set(left_btn_edge.max(MIN_DRAG_W.min(r_min.x)));
                (*ptr).nav_tog_rect.set(nav_tog_rect);
                (*ptr).max_btn_rect.set(r_max);
            }
        }

        for (btn_rect, glyph, act, is_close) in [
            (r_min, "\u{E921}", SettingAct::Minimize, false),
            (
                r_max,
                if self.maximized { "\u{E923}" } else { "\u{E922}" },
                SettingAct::ToggleMaximize,
                false,
            ),
            (r_close, "\u{E8BB}", SettingAct::Close, true),
        ] {
            let st_cap = Self::item_state(self.hits.len(), hovered, pressed, false);
            if st_cap != ControlVisualState::Rest {
                let bg = if is_close {
                    if st_cap == ControlVisualState::Pressed {
                        Rgba::new(196, 43, 28, 0.85)
                    } else {
                        Rgba::new(196, 43, 28, 1.0)
                    }
                } else if st_cap == ControlVisualState::Pressed {
                    fc.ctrl_pressed
                } else {
                    fc.nav_hover
                };
                fill_rect(dc, btn_rect.x, btn_rect.y, btn_rect.w, btn_rect.h, bg);
            }
            let fg = if st_cap != ControlVisualState::Rest && is_close {
                Rgba::new(255, 255, 255, 0.98)
            } else {
                fc.ink_primary
            };
            draw_text(
                dc,
                glyph,
                &engine.fonts.icon_xs,
                btn_rect.x,
                btn_rect.y,
                btn_rect.w,
                btn_rect.h,
                fg,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: btn_rect,
                act,
                is_slider: false,
            });
        }

        // 3. Left WinUI 3 NavigationView Rail (subtle tile + 3x16 vertical accent pill)
        let nav_items: [(SettingsTab, &str, &str, bool); 17] = [
            (SettingsTab::Material, "\u{E790}", s.tab_material, false),
            (SettingsTab::Shape, "\u{E8A1}", s.tab_shape, false),
            (SettingsTab::Taskbar, "\u{E945}", s.tab_taskbar, false),
            (SettingsTab::StartMenu, "\u{E71D}", s.tab_start_menu, false),
            (SettingsTab::Tray, "\u{E70E}", s.tab_tray_nav, false),
            (SettingsTab::QuickSettings, "\u{E713}", s.tab_quick_settings, false),
            (SettingsTab::Clock, "\u{E823}", s.tab_clock, false),
            (SettingsTab::Notifications, "\u{EA8F}", s.tab_notifications, false),
            (SettingsTab::Monitor, "\u{E9D9}", s.tab_monitor, false),
            (SettingsTab::Ime, "\u{E775}", s.tab_ime, false),
            (SettingsTab::Interaction, "\u{E962}", s.tab_interaction, false),
            (SettingsTab::AutoHide, "\u{E740}", s.tab_autohide, false),
            (SettingsTab::MultiMonitor, "\u{E7F4}", s.tab_displays, false),
            (SettingsTab::Hotkeys, "\u{E765}", s.tab_hotkeys, false),
            (SettingsTab::System, "\u{E770}", s.tab_system, false),
            (SettingsTab::Updates, "\u{E895}", s.tab_updates, false),
            (SettingsTab::About, "\u{E946}", s.tab_about, false),
        ];

        let (nav_list_top, nav_list_bottom) = Self::navigation_viewport(hf, compact_nav);
        self.search_box_rect = None;
        if compact_nav {
            let r_s = HitRect::new(4.0, HEADER_H + 4.0, (nav_w - 8.0).max(16.0), 30.0);
            self.search_box_rect = Some(r_s);
            let st_s = Self::item_state(self.hits.len(), hovered, pressed, false);
            if st_s != ControlVisualState::Rest {
                fill_round_rect(
                    dc,
                    r_s.x,
                    r_s.y,
                    r_s.w,
                    r_s.h,
                    4.0,
                    if st_s == ControlVisualState::Pressed {
                        fc.ctrl_pressed
                    } else {
                        fc.nav_hover
                    },
                );
            }
            draw_text(
                dc,
                "\u{E721}",
                &engine.fonts.icon_sm,
                r_s.x,
                r_s.y,
                r_s.w,
                r_s.h,
                if self.search_focused { fc.accent } else { fc.ink_secondary },
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: r_s,
                act: SettingAct::FocusSettingsSearch,
                is_slider: false,
            });
        } else {
            let r_sb = HitRect::new(10.0, HEADER_H + 6.0, (nav_w - 20.0).max(48.0), 32.0);
            self.search_box_rect = Some(r_sb);
            let st_sb = Self::item_state(self.hits.len(), hovered, pressed, false);
            let sb_bg = if self.search_focused {
                fc.card_hover
            } else if st_sb == ControlVisualState::Hover {
                fc.ctrl_hover
            } else {
                fc.ctrl_bg
            };
            fill_round_rect(dc, r_sb.x, r_sb.y, r_sb.w, r_sb.h, 5.0, sb_bg);
            stroke_round_rect(
                dc,
                r_sb.x + 0.5,
                r_sb.y + 0.5,
                (r_sb.w - 1.0).max(1.0),
                (r_sb.h - 1.0).max(1.0),
                5.0,
                if self.search_focused { 1.4 } else { 1.0 },
                if self.search_focused {
                    fc.accent
                } else {
                    fc.ctrl_border
                },
            );
            if self.search_focused {
                fill_rect(dc, r_sb.x + 6.0, r_sb.y + r_sb.h - 2.0, (r_sb.w - 12.0).max(4.0), 2.0, fc.accent);
            }
            draw_text(
                dc,
                "\u{E721}",
                &engine.fonts.icon_xs,
                r_sb.x + 8.0,
                r_sb.y,
                16.0,
                r_sb.h,
                if self.search_focused { fc.accent } else { fc.ink_secondary },
            );
            let has_q = !self.search_query.is_empty();
            let ph = if lang == Lang::ZhCn {
                "搜索设置 (Ctrl+F)"
            } else {
                "Find a setting (Ctrl+F)"
            };
            let disp = if !has_q && !self.search_focused {
                ph.to_string()
            } else if self.search_focused {
                format!("{}|", self.search_query)
            } else {
                self.search_query.clone()
            };
            let text_right_pad = if has_q { 30.0 } else { 10.0 };
            draw_text(
                dc,
                &disp,
                &engine.fonts.caption_left,
                r_sb.x + 28.0,
                r_sb.y,
                (r_sb.w - 28.0 - text_right_pad).max(16.0),
                r_sb.h,
                if !has_q && !self.search_focused {
                    fc.ink_secondary
                } else {
                    fc.ink_primary
                },
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: r_sb,
                act: SettingAct::FocusSettingsSearch,
                is_slider: false,
            });
            if has_q {
                let r_clr = HitRect::new(r_sb.x + r_sb.w - 26.0, r_sb.y + 3.0, 24.0, 26.0);
                let st_c = Self::item_state(self.hits.len(), hovered, pressed, false);
                if st_c != ControlVisualState::Rest {
                    fill_round_rect(
                        dc,
                        r_clr.x,
                        r_clr.y,
                        r_clr.w,
                        r_clr.h,
                        4.0,
                        if st_c == ControlVisualState::Pressed {
                            fc.ctrl_pressed
                        } else {
                            fc.nav_hover
                        },
                    );
                }
                draw_text(
                    dc,
                    "\u{E711}",
                    &engine.fonts.icon_xs,
                    r_clr.x,
                    r_clr.y,
                    r_clr.w,
                    r_clr.h,
                    fc.ink_secondary,
                );
                self.hits.push(HitItem {
                    semantics: None,
                    rect: r_clr,
                    act: SettingAct::ClearSettingsSearch,
                    is_slider: false,
                });
            }
        }

        let nav_section_hdr = |idx: usize| -> Option<&'static str> {
            match idx {
                0 => Some(s.nav_grp_appearance),
                3 => Some(s.nav_grp_modules),
                10 => Some(s.nav_grp_behavior_sys),
                14 => Some(s.nav_grp_app),
                _ => None,
            }
        };
        let nav_total_h = nav_items
            .iter()
            .enumerate()
            .fold(12.0f32, |acc, (idx, &(_, _, _, sub))| {
                let div = if idx == 3 || idx == 10 || idx == 14 { 6.0 } else { 0.0 };
                let hdr_h = if !compact_nav && nav_section_hdr(idx).is_some() {
                    22.0
                } else {
                    0.0
                };
                let h_item = if compact_nav {
                    26.0
                } else if sub {
                    31.0
                } else {
                    33.0
                };
                acc + div + hdr_h + h_item + 3.0
            });
        let nav_view_h = nav_list_bottom - nav_list_top;
        self.nav_content_h = nav_total_h;
        self.nav_scroll_y = self
            .nav_scroll_y
            .clamp(0.0, (nav_total_h - nav_view_h).max(0.0));
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 0.0,
                    top: nav_list_top,
                    right: (nav_w - 1.0).max(1.0),
                    bottom: nav_list_bottom,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let mut ny = nav_list_top + 4.0 - self.nav_scroll_y;
        let mut active_nav_rect: Option<HitRect> = None;
        for (idx, (tb, icon, label, sub)) in nav_items.into_iter().enumerate() {
            if idx == 3 || idx == 10 || idx == 14 {
                let pad_d = if compact_nav { 8.0 } else { 14.0 };
                fill_rect(dc, pad_d, ny + 1.5, (nav_w - pad_d * 2.0).max(8.0), 1.0, fc.divider);
                ny += 6.0;
            }
            if !compact_nav {
                if let Some(hdr) = nav_section_hdr(idx) {
                    if nav_label_alpha > 0.01 {
                        draw_text(
                            dc,
                            hdr,
                            &engine.fonts.caption_bold_left,
                            18.0,
                            ny + 2.0,
                            (nav_w - 28.0).max(20.0),
                            18.0,
                            fc.ink_secondary.with_alpha(0.75 * nav_label_alpha),
                        );
                    }
                    ny += 22.0;
                }
            }
            let h_item = if compact_nav {
                26.0
            } else if sub {
                31.0
            } else {
                33.0
            };
            let pad_x = if compact_nav { 4.0 } else { 10.0 };
            let r = HitRect::new(pad_x, ny, (nav_w - pad_x * 2.0).max(16.0), h_item);
            let active = tab == tb;
            let st_nav = Self::item_state(self.hits.len(), hovered, pressed, false);
            if active {
                let bg = if st_nav == ControlVisualState::Hover {
                    fc.ctrl_hover
                } else {
                    fc.nav_selected
                };
                fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, bg);
                active_nav_rect = Some(r);
            } else if st_nav == ControlVisualState::Hover {
                fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.nav_hover);
            } else if st_nav == ControlVisualState::Pressed {
                fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.nav_selected);
            }
            let fg_ic = if active { fc.accent } else { fc.ink_secondary };
            let show_upd_dot = tb == SettingsTab::Updates && has_update_badge;
            if compact_nav {
                let ix = r.x + ((r.w - 18.0) * 0.5).max(2.0);
                draw_text(dc, icon, &engine.fonts.icon_sm, ix, r.y, 18.0, r.h, fg_ic);
                if show_upd_dot {
                    fill_round_rect(dc, ix + 13.0, r.y + 4.0, 6.0, 6.0, 3.0, Rgba::new(34, 197, 94, 1.0));
                }
            } else {
                let ix = if sub { r.x + 18.0 } else { r.x + 12.0 };
                let fg_lb = fc.ink_primary.with_alpha(fc.ink_primary.a * nav_label_alpha);
                draw_text(dc, icon, &engine.fonts.icon_sm, ix, r.y, 18.0, r.h, fg_ic);
                if nav_label_alpha > 0.01 {
                    draw_text(
                        dc,
                        label,
                        if active {
                            &engine.fonts.body_bold_left
                        } else {
                            &engine.fonts.body_left
                        },
                        ix + 24.0,
                        r.y,
                        (r.w - (ix - r.x) - if show_upd_dot { 40.0 } else { 28.0 }).max(12.0),
                        r.h,
                        fg_lb,
                    );
                }
                if show_upd_dot && nav_label_alpha > 0.25 {
                    fill_round_rect(
                        dc,
                        r.x + r.w - 14.0,
                        r.y + (r.h - 6.0) * 0.5,
                        6.0,
                        6.0,
                        3.0,
                        Rgba::new(34, 197, 94, nav_label_alpha),
                    );
                }
            }
            let vis_top = r.y.max(nav_list_top);
            let vis_bot = (r.y + r.h).min(nav_list_bottom);
            if vis_bot - vis_top >= 8.0 {
                self.hits.push(HitItem {
                    semantics: None,
                    rect: HitRect::new(r.x, vis_top, r.w, vis_bot - vis_top),
                    act: SettingAct::Tab(tb),
                    is_slider: false,
                });
            }
            ny += h_item + 3.0;
        }
        let nav_scroll_dy = self.nav_scroll_y - self.ui_anim.last_nav_scroll_y;
        self.ui_anim.last_nav_scroll_y = self.nav_scroll_y;
        if nav_scroll_dy.abs() > 0.01 && self.ui_anim.nav_indicator_inited {
            self.ui_anim.nav_indicator_y.value -= nav_scroll_dy;
            self.ui_anim.nav_indicator_y.target -= nav_scroll_dy;
        }
        if let Some(ar) = active_nav_rect {
            let base_ih = 16.0f32.min((ar.h - 8.0).max(10.0));
            let target_cy = ar.y + ar.h * 0.5;
            if !self.ui_anim.nav_indicator_inited || !cfg.animations_enabled {
                self.ui_anim.nav_indicator_y.snap(target_cy);
                self.ui_anim.nav_indicator_h.snap(base_ih);
                self.ui_anim.nav_indicator_inited = true;
            } else {
                self.ui_anim.nav_indicator_y.set_target(target_cy);
                self.ui_anim.nav_indicator_h.set_target(base_ih);
            }
            let stretch = (self.ui_anim.nav_indicator_y.velocity.abs() * 0.012).min(14.0);
            let ih = (self.ui_anim.nav_indicator_h.value + stretch).max(8.0);
            let iy = self.ui_anim.nav_indicator_y.value - ih * 0.5;
            fill_round_rect(dc, ar.x + 2.0, iy, 3.0, ih, 1.5, fc.accent);
        }
        unsafe {
            dc.PopAxisAlignedClip();
        }

        // 4. Center Workspace Stage & Page Body
        let close_layout: Option<CloseConfirmLayout> = if pending_close {
            let cancel_w = (engine.measure_text_width(
                if lang == Lang::ZhCn { "取消" } else { "Cancel" },
                &engine.fonts.caption_bold_center,
                100.0,
                22.0,
            ) + 22.0)
                .clamp(58.0, 90.0);
            let discard_w = (engine.measure_text_width(
                s.draft_discard_close,
                &engine.fonts.caption_bold_center,
                140.0,
                22.0,
            ) + 22.0)
                .clamp(82.0, 130.0);
            let save_w = (engine.measure_text_width(
                s.draft_save_close,
                &engine.fonts.caption_bold_center,
                140.0,
                22.0,
            ) + 22.0)
                .clamp(86.0, 136.0);
            let prompt_single_w = engine.measure_text_width(
                s.draft_close_prompt,
                &engine.fonts.caption_bold_left,
                600.0,
                22.0,
            );
            let prompt_wrapped_h = engine.measure_text_height(
                s.draft_close_prompt,
                &engine.fonts.caption_bold_wrap,
                Self::close_confirm_inner_w(center_x, wf),
                200.0,
            );
            Some(Self::compute_close_confirm_layout(
                center_x,
                wf,
                hf,
                save_w,
                discard_w,
                cancel_w,
                prompt_single_w,
                prompt_wrapped_h,
            ))
        } else {
            None
        };
        let fixed_err_h = if !err_shown_in_header && self.save_error_msg.is_some() {
            36.0
        } else {
            0.0
        };
        if fixed_err_h > 0.0 {
            if let Some(ref err_txt) = self.save_error_msg {
                let (err_x, err_w) = Self::compute_stage_geom(center_x, center_w, has_preview);
                let bh = 28.0;
                fill_round_rect(
                    dc,
                    err_x,
                    HEADER_H + 6.0,
                    err_w,
                    bh,
                    6.0,
                    fc.danger.with_alpha(if dark { 0.22 } else { 0.14 }),
                );
                draw_text(
                    dc,
                    err_txt,
                    &engine.fonts.caption_bold_left,
                    err_x + 10.0,
                    HEADER_H + 6.0,
                    (err_w - 20.0).max(20.0),
                    bh,
                    fc.danger,
                );
            }
        }
        let c_clip_top = HEADER_H + fixed_err_h;
        let c_clip_bottom = close_layout
            .map(|l| (l.card.y - 6.0).max(c_clip_top + 1.0))
            .unwrap_or(hf);
        self.last_close_bar_reserved = if pending_close {
            (hf - c_clip_bottom).max(0.0)
        } else {
            0.0
        };
        self.last_err_bar_reserved = fixed_err_h;
        let c_view_h = (c_clip_bottom - c_clip_top).max(1.0);
        if self.center_content_h > 0.0 {
            self.center_scroll_y = self
                .center_scroll_y
                .clamp(0.0, (self.center_content_h - c_view_h).max(0.0));
        } else {
            self.center_scroll_y = self.center_scroll_y.max(0.0);
        }
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: center_x,
                    top: c_clip_top,
                    right: center_x + center_w,
                    bottom: c_clip_bottom,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let page_title = match self.manager_page {
            Some(ManagerPage::Profiles) if lang == Lang::ZhCn => "布局预设",
            Some(ManagerPage::Profiles) => "Layout presets",
            Some(ManagerPage::Components) if lang == Lang::ZhCn => "第三方组件",
            Some(ManagerPage::Components) => "Third-party components",
            None => Self::tab_display_name(tab, s),
        };

        let c_start_y = c_clip_top + if fixed_err_h > 0.0 { 10.0 } else { 22.0 } - self.center_scroll_y;
        let mut cy = c_start_y;
        let (stage_x, stage_w) = Self::compute_stage_geom(center_x, center_w, has_preview);
        let c_clip = (c_clip_top, c_clip_bottom);
        let center_hits_start = self.hits.len();
        let ui_anim_guard = UiAnimGuard::enter(&mut self.ui_anim, cfg.animations_enabled);
        if self.manager_page.is_some() {
            let parent = Self::tab_display_name(tab, s);
            Self::draw_manager_back(&mut self.hits, c_clip, engine, dc, &fc, lang, parent,
                hovered, pressed, stage_x, &mut cy, stage_w);
        }

        // Header + Page Reset when single-column mode
        let show_page_reset = self.manager_page.is_none() && !wide_split && tab != SettingsTab::About;
        let rst_w = (engine.measure_text_width(s.btn_reset_page, &engine.fonts.caption_center, 130.0, 28.0) + 24.0)
            .clamp(56.0f32.min(stage_w * 0.45), 132.0f32.min(stage_w * 0.5));
        draw_text(
            dc,
            page_title,
            &engine.fonts.title_xl,
            stage_x,
            cy,
            if !show_page_reset {
                stage_w
            } else {
                (stage_w - rst_w - 8.0).max(40.0)
            },
            34.0,
            fc.ink_primary,
        );
        if show_page_reset {
            let r_rst = HitRect::new(stage_x + stage_w - rst_w, cy + 2.0, rst_w, 32.0);
            let st_rst = Self::item_state(self.hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, r_rst, 4.0, &fc, st_rst);
            let tab_mod = Self::is_tab_modified(tab, cfg, &def_cfg);
            draw_text(
                dc,
                s.btn_reset_page,
                &engine.fonts.caption_center,
                r_rst.x,
                r_rst.y,
                r_rst.w,
                r_rst.h,
                if tab_mod { fc.accent } else { fc.ink_secondary },
            );
            Self::push_scroll_hit(&mut self.hits, c_clip, r_rst, SettingAct::ResetPage(tab), false);
        }
        cy += 44.0;

        if let Some((ref loc_title, until)) = self.search_jump_banner {
            if Instant::now() < until {
                let b_txt = if lang == Lang::ZhCn {
                    format!("已定位设置项：{loc_title}")
                } else {
                    format!("Located setting: {loc_title}")
                };
                fill_round_rect(dc, stage_x, cy, stage_w, 30.0, 6.0, fc.card_active);
                stroke_round_rect(
                    dc,
                    stage_x + 0.5,
                    cy + 0.5,
                    (stage_w - 1.0).max(1.0),
                    29.0,
                    6.0,
                    1.0,
                    fc.accent.with_alpha(0.45),
                );
                draw_text(
                    dc,
                    "\u{E721}",
                    &engine.fonts.icon_xs,
                    stage_x + 10.0,
                    cy,
                    16.0,
                    30.0,
                    fc.accent,
                );
                draw_text(
                    dc,
                    &b_txt,
                    &engine.fonts.caption_bold_left,
                    stage_x + 30.0,
                    cy,
                    (stage_w - 42.0).max(40.0),
                    30.0,
                    fc.accent,
                );
                cy += 38.0;
            }
        }

        if has_preview {
            let stage_h = Self::compute_hero_stage_h(stage_w, hf);
            let hero_meta = Self::draw_fluent_hero_stage(
                &mut self.hits,
                &mut self.icons,
                &self.preview_apps,
                engine,
                dc,
                &pal,
                &fc,
                cfg,
                s,
                wp_snap.as_ref(),
                tab,
                detail_zoom,
                stage_x,
                cy,
                stage_w,
                stage_h,
                dark,
                hovered,
                display_hz,
                &preview_scales,
                &preview_bounces,
                preview_hover_phase,
                &preview_hover_int,
                active_dim_hint,
                c_clip,
            );
            next_preview_zone = hero_meta.as_ref().map(|m| m.zone);
            if let Some(m) = hero_meta {
                next_preview_origin_x = m.origin_x;
                next_preview_pitch = m.pitch;
                next_preview_count = m.count;
            }
            cy += stage_h + 16.0;

            match tab {
                SettingsTab::Material => {
                    Self::draw_material_swatch_strip(
                        &mut self.hits,
                        c_clip,
                        engine,
                        dc,
                        &fc,
                        cfg,
                        s,
                        hovered,
                        pressed,
                        dragging_slider,
                        stage_x,
                        &mut cy,
                        stage_w,
                    );
                }
                SettingsTab::Taskbar => {
                    Self::draw_motion_curve_card(
                        &mut self.hits,
                        c_clip,
                        engine,
                        dc,
                        &fc,
                        cfg,
                        s,
                        hovered,
                        pressed,
                        dragging_slider,
                        display_hz,
                        curve_play_t,
                        popup_val,
                        stage_x,
                        &mut cy,
                        stage_w,
                    );
                }
                _ => {}
            }

            if !wide_split {
                cy += 6.0;
                Self::draw_inspector_contents(
                    &mut self.hits,
                    c_clip,
                    engine,
                    dc,
                    &pal,
                    &fc,
                    cfg,
                    &def_cfg,
                    s,
                    lang,
                    &monitors,
                    &running_exes,
                    hovered,
                    pressed,
                    dragging_slider,
                    recording,
                    open_combo,
                    &mut pending_combo,
                    tab,
                    stage_x,
                    &mut cy,
                    stage_w,
                );
            }
        } else if let Some(manager) = self.manager_page {
            match manager {
                ManagerPage::Profiles => Self::draw_profiles_page(
                    &mut self.hits, c_clip, engine, dc, &fc, lang, &self.profile_page, hovered, pressed, stage_x, &mut cy, stage_w,
                ),
                ManagerPage::Components => self.component_page.draw(
                    &mut self.hits, c_clip, engine, dc, &fc, lang, hovered, pressed, stage_x, &mut cy, stage_w,
                ),
            }
        } else {
            // Full-width WinUI 3 SettingsCard flow (zero fake wallpaper preview)
            Self::draw_fullpage_settings_cards(
                &mut self.hits,
                c_clip,
                engine,
                dc,
                &pal,
                &fc,
                cfg,
                &def_cfg,
                s,
                lang,
                &monitors,
                &running_exes,
                &taskbar_drawings,
                self.allows_replacement,
                &live_sys,
                &update_snap,
                copied_diag_flash,
                &self.ime_profiles_cache,
                &mut self.ime_icons,
                self.ime_feedback.as_ref(),
                reorder_drag.as_ref(),
                &mut self.reorder_list_meta,
                hovered,
                pressed,
                dragging_slider,
                recording,
                open_combo,
                &mut pending_combo,
                tab,
                stage_x,
                &mut cy,
                stage_w,
                self.scale.max(1.0),
            );
        }

        Self::clip_hits_x(&mut self.hits, center_hits_start, center_x, center_x + center_w);
        self.center_content_h = (cy - c_start_y + 18.0).max(0.0);
        unsafe {
            dc.PopAxisAlignedClip();
        }

        self.preview_zone = next_preview_zone;
        self.preview_origin_x = next_preview_origin_x;
        self.preview_pitch = next_preview_pitch;
        self.preview_icon_count = next_preview_count;

        let c_view_h = (c_clip_bottom - c_clip_top).max(1.0);
        self.center_scroll_y = self
            .center_scroll_y
            .clamp(0.0, (self.center_content_h - c_view_h).max(0.0));
            if self.center_content_h > c_view_h {
                let max_s = (self.center_content_h - c_view_h).max(1.0);
                let sb_max = (c_view_h - 10.0).max(4.0);
                let sb_h = ((c_view_h / self.center_content_h) * c_view_h).clamp(28.0f32.min(sb_max), sb_max);
            let sb_y = c_clip_top + (self.center_scroll_y / max_s) * (c_view_h - sb_h);
            fill_round_rect(
                dc,
                center_x + center_w - 6.0,
                sb_y,
                3.5,
                sb_h,
                1.75,
                fc.pill_bg,
            );
        }

        // 5. Right Parameter Inspector Rail (only for wide visual preview tabs)
        if wide_split {
            let i_clip_top = HEADER_H;
            let i_clip_bottom = close_layout
                .map(|l| (l.card.y - 6.0).max(i_clip_top + 1.0))
                .unwrap_or(hf);
            let i_view_h_pre = (i_clip_bottom - i_clip_top).max(1.0);
            if self.inspector_content_h > 0.0 {
                self.inspector_scroll_y = self
                    .inspector_scroll_y
                    .clamp(0.0, (self.inspector_content_h - i_view_h_pre).max(0.0));
            } else {
                self.inspector_scroll_y = self.inspector_scroll_y.max(0.0);
            }
            let i_clip = (i_clip_top, i_clip_bottom);
            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: insp_x + 1.0,
                        top: i_clip_top,
                        right: wf,
                        bottom: i_clip_bottom,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }

            let ix = insp_x + 20.0;
            let iw = insp_w - 40.0;
            let i_start_y = HEADER_H + 18.0 - self.inspector_scroll_y;
            let mut iy = i_start_y;
            let insp_hits_start = self.hits.len();

            draw_text(
                dc,
                page_title,
                &engine.fonts.caption_bold_left,
                ix,
                iy + 2.0,
                iw - 96.0,
                22.0,
                fc.ink_secondary,
            );
            let r_rst = HitRect::new(ix + iw - 88.0, iy - 1.0, 88.0, 28.0);
            let st_rst = Self::item_state(self.hits.len(), hovered, pressed, false);
            let tab_mod = Self::is_tab_modified(tab, cfg, &def_cfg);
            if st_rst != ControlVisualState::Rest || tab_mod {
                fill_round_rect(
                    dc,
                    r_rst.x,
                    r_rst.y,
                    r_rst.w,
                    r_rst.h,
                    4.0,
                    if st_rst == ControlVisualState::Hover {
                        fc.ctrl_hover
                    } else if st_rst == ControlVisualState::Pressed {
                        fc.ctrl_pressed
                    } else {
                        fc.card_active
                    },
                );
            }
            draw_text(
                dc,
                s.btn_reset_page,
                &engine.fonts.caption_center,
                r_rst.x,
                r_rst.y,
                r_rst.w,
                r_rst.h,
                if tab_mod || st_rst != ControlVisualState::Rest {
                    fc.accent
                } else {
                    fc.ink_secondary
                },
            );
            Self::push_scroll_hit(&mut self.hits, i_clip, r_rst, SettingAct::ResetPage(tab), false);
            iy += 36.0;

            Self::draw_inspector_contents(
                &mut self.hits,
                i_clip,
                engine,
                dc,
                &pal,
                &fc,
                cfg,
                &def_cfg,
                s,
                lang,
                &monitors,
                &running_exes,
                hovered,
                pressed,
                dragging_slider,
                recording,
                open_combo,
                &mut pending_combo,
                tab,
                ix,
                &mut iy,
                iw,
            );

            Self::clip_hits_x(&mut self.hits, insp_hits_start, insp_x, insp_x + insp_w);
            self.inspector_content_h = (iy - i_start_y + 18.0).max(0.0);
            unsafe {
                dc.PopAxisAlignedClip();
            }

            let i_view_h = (i_clip_bottom - i_clip_top).max(1.0);
            self.inspector_scroll_y = self
                .inspector_scroll_y
                .clamp(0.0, (self.inspector_content_h - i_view_h).max(0.0));
            if self.inspector_content_h > i_view_h {
                let max_s = (self.inspector_content_h - i_view_h).max(1.0);
                let sb_max = (i_view_h - 10.0).max(4.0);
                let sb_h = ((i_view_h / self.inspector_content_h) * i_view_h).clamp(28.0f32.min(sb_max), sb_max);
                let sb_y = i_clip_top + (self.inspector_scroll_y / max_s) * (i_view_h - sb_h);
                fill_round_rect(dc, wf - 5.5, sb_y, 3.0, sb_h, 1.5, fc.pill_bg);
            }
        }

        // 6. Unsaved Close Confirmation Overlay Bar
        if let Some(cl) = close_layout {
            let HitRect { x: bx, y: by, w: bw, h: bh } = cl.card;
            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: bx,
                        top: by,
                        right: bx + bw,
                        bottom: by + bh,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
            Self::draw_fluent_card(dc, bx, by, bw, bh, &fc);
            stroke_round_rect(
                dc,
                bx + 0.5,
                by + 0.5,
                (bw - 1.0).max(0.5),
                (bh - 1.0).max(0.5),
                8.0,
                1.2,
                fc.accent.with_alpha(0.55),
            );
            draw_text(
                dc,
                s.draft_close_prompt,
                if cl.wraps {
                    &engine.fonts.caption_bold_wrap
                } else {
                    &engine.fonts.caption_bold_left
                },
                cl.prompt_rect.x,
                cl.prompt_rect.y,
                cl.prompt_rect.w,
                cl.prompt_rect.h,
                fc.ink_primary,
            );

            let close_hits_start = self.hits.len();
            let st_sc = Self::item_state(self.hits.len(), hovered, pressed, false);
            let sc_bg = match st_sc {
                ControlVisualState::Hover => Rgba::lerp(fc.accent, Rgba::new(255, 255, 255, 1.0), 0.10),
                ControlVisualState::Pressed => Rgba::lerp(fc.accent, Rgba::new(0, 0, 0, 1.0), 0.12),
                _ => fc.accent,
            };
            fill_round_rect(
                dc,
                cl.r_save_cls.x,
                cl.r_save_cls.y,
                cl.r_save_cls.w,
                cl.r_save_cls.h,
                4.0,
                sc_bg,
            );
            draw_text(
                dc,
                s.draft_save_close,
                &engine.fonts.caption_bold_center,
                cl.r_save_cls.x,
                cl.r_save_cls.y,
                cl.r_save_cls.w,
                cl.r_save_cls.h,
                fc.accent_text,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: cl.r_save_cls,
                act: SettingAct::SaveAndClose,
                is_slider: false,
            });

            let st_dc = Self::item_state(self.hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, cl.r_discard, 4.0, &fc, st_dc);
            draw_text(
                dc,
                s.draft_discard_close,
                &engine.fonts.caption_bold_center,
                cl.r_discard.x,
                cl.r_discard.y,
                cl.r_discard.w,
                cl.r_discard.h,
                fc.danger,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: cl.r_discard,
                act: SettingAct::DiscardAndClose,
                is_slider: false,
            });

            let st_ca = Self::item_state(self.hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, cl.r_cancel, 4.0, &fc, st_ca);
            let cancel_lbl = if lang == Lang::ZhCn { "取消" } else { "Cancel" };
            draw_text(
                dc,
                cancel_lbl,
                &engine.fonts.caption_bold_center,
                cl.r_cancel.x,
                cl.r_cancel.y,
                cl.r_cancel.w,
                cl.r_cancel.h,
                fc.ink_secondary,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: cl.r_cancel,
                act: SettingAct::CancelCloseConfirm,
                is_slider: false,
            });
            Self::clip_hits_x(&mut self.hits, close_hits_start, center_x, wf);
            unsafe {
                dc.PopAxisAlignedClip();
            }
        }

        drop(ui_anim_guard);

        // 7. WinUI 3 ComboBox Floating Dropdown Overlay (drawn topmost, above scroll clips & dividers)
        self.open_combo_popup_rect = None;
        self.open_combo_trigger_rect = None;
        self.popup_hit_start = None;
        let combo_draw = if let Some(menu) = pending_combo {
            self.ui_anim.closing_combo = Some(menu.clone());
            if cfg.animations_enabled {
                self.ui_anim.combo_popup_open.set_target(1.0);
            } else {
                self.ui_anim.combo_popup_open.snap(1.0);
            }
            Some((menu, true))
        } else if let Some(menu) = self.ui_anim.closing_combo.clone() {
            if !cfg.animations_enabled {
                self.ui_anim.cancel_closing_combo();
                None
            } else {
                self.ui_anim.combo_popup_open.set_target(0.0);
                if self.ui_anim.combo_popup_open.value > 0.01 {
                    Some((menu, false))
                } else {
                    self.ui_anim.closing_combo = None;
                    self.ui_anim.combo_popup_open.snap(0.0);
                    None
                }
            }
        } else {
            None
        };
        if let Some((menu, interactive)) = combo_draw {
            let pop_r = Self::compute_dropdown_popup_rect(menu.trigger_rect, menu.options.len(), wf, hf);
            let p = self.ui_anim.combo_popup_open.value.clamp(0.0, 1.0);
            let opens_down = pop_r.y >= menu.trigger_rect.y;
            let vis_h = (pop_r.h * p).max(2.0);
            let vis_y = if opens_down { pop_r.y } else { pop_r.y + pop_r.h - vis_h };
            let slide_dy = if opens_down { -(1.0 - p) * 8.0 } else { (1.0 - p) * 8.0 };
            let alpha_mul = p.sqrt();
            if interactive {
                self.open_combo_popup_rect = Some(pop_r);
                self.open_combo_trigger_rect = Some(menu.trigger_rect);
                self.popup_hit_start = Some(self.hits.len());
            }

            draw_soft_shadow(
                dc,
                pop_r.x,
                vis_y + 2.0,
                pop_r.w,
                vis_h,
                8.0,
                (if fc.dark { 0.85 } else { 0.45 }) * p,
            );
            let menu_bg = if fc.dark {
                Rgba::new(38, 40, 47, alpha_mul)
            } else {
                Rgba::new(255, 255, 255, alpha_mul)
            };
            fill_round_rect(dc, pop_r.x, vis_y, pop_r.w, vis_h, 8.0, menu_bg);
            stroke_round_rect(
                dc,
                pop_r.x + 0.5,
                vis_y + 0.5,
                pop_r.w - 1.0,
                (vis_h - 1.0).max(1.0),
                8.0,
                1.0,
                fc.ctrl_border.with_alpha(fc.ctrl_border.a * alpha_mul),
            );

            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: pop_r.x,
                        top: vis_y,
                        right: pop_r.x + pop_r.w,
                        bottom: vis_y + vis_h,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
            let row_h = ((pop_r.h - 8.0) / menu.options.len().max(1) as f32).min(32.0);
            let mut ry = pop_r.y + 4.0 + slide_dy;
            for opt in menu.options {
                let row_r = HitRect::new(pop_r.x + 4.0, ry, pop_r.w - 8.0, row_h);
                let st = if interactive {
                    Self::item_state(self.hits.len(), hovered, pressed, false)
                } else {
                    ControlVisualState::Rest
                };
                if st == ControlVisualState::Hover {
                    fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 4.0, fc.nav_hover.with_alpha(fc.nav_hover.a * alpha_mul));
                } else if st == ControlVisualState::Pressed {
                    fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 4.0, fc.ctrl_pressed.with_alpha(fc.ctrl_pressed.a * alpha_mul));
                } else if opt.selected {
                    fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 4.0, fc.card_active.with_alpha(fc.card_active.a * alpha_mul));
                }
                if opt.selected {
                    let ih = 16.0f32.min((row_r.h - 8.0).max(10.0));
                    let iy = row_r.y + (row_r.h - ih) * 0.5;
                    fill_round_rect(dc, row_r.x + 2.0, iy, 3.0, ih, 1.5, fc.accent.with_alpha(fc.accent.a * alpha_mul));
                }
                let text_col = if opt.selected { fc.accent } else { fc.ink_primary };
                draw_text(
                    dc,
                    &opt.label,
                    if opt.selected {
                        &engine.fonts.caption_bold_left
                    } else {
                        &engine.fonts.caption_left
                    },
                    row_r.x + 12.0,
                    row_r.y,
                    row_r.w - 20.0,
                    row_r.h,
                    text_col.with_alpha(text_col.a * alpha_mul),
                );
                if interactive {
                    self.hits.push(HitItem {
                        semantics: Some((opt.label, Role::Toggle(opt.selected))),
                        rect: HitRect::new(pop_r.x + 4.0, pop_r.y + 4.0 + (ry - (pop_r.y + 4.0 + slide_dy)), pop_r.w - 8.0, row_h),
                        act: opt.act,
                        is_slider: false,
                    });
                }
                ry += row_h;
            }
            unsafe {
                dc.PopAxisAlignedClip();
            }
        }

        // 7b. Settings Search Floating Dropdown Overlay
        self.search_popup_rect = None;
        self.search_hit_start = None;
        if self.search_focused && !self.search_query.trim().is_empty() && self.info_modal.is_none() {
            let matches = Self::search_settings_entries(&self.search_query, lang);
            if matches.is_empty() {
                self.search_sel_idx = 0;
            } else {
                self.search_sel_idx = self.search_sel_idx.min(matches.len() - 1);
            }
            let pop_x = 10.0;
            let pop_y = HEADER_H + 42.0;
            let pop_w = (wf - 20.0).min(380.0).max(220.0);
            let row_h = 52.0f32;
            let count_rows = matches.len().max(1);
            let max_pop_h = (hf - pop_y - 14.0).max(76.0);
            let pop_h = (12.0 + count_rows as f32 * row_h).min(max_pop_h);
            let pop_r = HitRect::new(pop_x, pop_y, pop_w, pop_h);
            self.search_popup_rect = Some(pop_r);
            self.search_hit_start = Some(self.hits.len());

            draw_soft_shadow(
                dc,
                pop_r.x,
                pop_r.y + 3.0,
                pop_r.w,
                pop_r.h,
                8.0,
                if fc.dark { 0.85 } else { 0.45 },
            );
            let menu_bg = if fc.dark {
                Rgba::new(38, 40, 47, 1.0)
            } else {
                Rgba::new(255, 255, 255, 1.0)
            };
            fill_round_rect(dc, pop_r.x, pop_r.y, pop_r.w, pop_r.h, 8.0, menu_bg);
            stroke_round_rect(
                dc,
                pop_r.x + 0.5,
                pop_r.y + 0.5,
                (pop_r.w - 1.0).max(1.0),
                (pop_r.h - 1.0).max(1.0),
                8.0,
                1.0,
                fc.ctrl_border,
            );

            if matches.is_empty() {
                let empty_txt = if lang == Lang::ZhCn {
                    "未找到匹配的设置项"
                } else {
                    "No matching settings found"
                };
                draw_text(
                    dc,
                    empty_txt,
                    &engine.fonts.caption_center,
                    pop_r.x + 12.0,
                    pop_r.y + 6.0,
                    (pop_r.w - 24.0).max(40.0),
                    (pop_r.h - 12.0).max(24.0),
                    fc.ink_secondary,
                );
            } else {
                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: pop_r.x + 2.0,
                            top: pop_r.y + 4.0,
                            right: pop_r.x + pop_r.w - 2.0,
                            bottom: pop_r.y + pop_r.h - 4.0,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let mut ry = pop_r.y + 6.0;
                for (row_i, &entry_idx) in matches.iter().enumerate() {
                    if ry + row_h > pop_r.y + pop_r.h + 1.0 {
                        break;
                    }
                    let entry = &SETTINGS_SEARCH_INDEX[entry_idx];
                    let row_r = HitRect::new(pop_r.x + 6.0, ry, pop_r.w - 12.0, row_h - 4.0);
                    let st = Self::item_state(self.hits.len(), hovered, pressed, false);
                    let selected_kbd = row_i == self.search_sel_idx;
                    if st == ControlVisualState::Pressed {
                        fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 6.0, fc.ctrl_pressed);
                    } else if st == ControlVisualState::Hover || selected_kbd {
                        fill_round_rect(dc, row_r.x, row_r.y, row_r.w, row_r.h, 6.0, fc.nav_hover);
                    }
                    if selected_kbd {
                        draw_fluent_nav_indicator(dc, row_r.x + 2.0, row_r.y, row_r.h, fc.accent);
                    }
                    let title = if lang == Lang::ZhCn { entry.title_zh } else { entry.title_en };
                    let desc = if lang == Lang::ZhCn { entry.desc_zh } else { entry.desc_en };
                    let tab_lbl = Self::tab_display_name(entry.tab, s);
                    let badge_w =
                        (engine.measure_text_width(tab_lbl, &engine.fonts.caption_center, 120.0, 20.0)
                            + 14.0)
                            .clamp(46.0, 108.0);

                    draw_text(
                        dc,
                        entry.icon,
                        &engine.fonts.icon_sm,
                        row_r.x + 10.0,
                        row_r.y,
                        20.0,
                        row_r.h,
                        fc.accent,
                    );
                    draw_text(
                        dc,
                        title,
                        &engine.fonts.caption_bold_left,
                        row_r.x + 36.0,
                        row_r.y + 4.0,
                        (row_r.w - 46.0 - badge_w).max(40.0),
                        20.0,
                        fc.ink_primary,
                    );
                    fill_round_rect(
                        dc,
                        row_r.x + row_r.w - badge_w - 6.0,
                        row_r.y + 5.0,
                        badge_w,
                        18.0,
                        4.0,
                        fc.ctrl_bg,
                    );
                    draw_text(
                        dc,
                        tab_lbl,
                        &engine.fonts.caption_center,
                        row_r.x + row_r.w - badge_w - 6.0,
                        row_r.y + 5.0,
                        badge_w,
                        18.0,
                        fc.ink_secondary,
                    );
                    draw_text(
                        dc,
                        desc,
                        &engine.fonts.caption_left,
                        row_r.x + 36.0,
                        row_r.y + 24.0,
                        (row_r.w - 44.0).max(40.0),
                        18.0,
                        fc.ink_secondary,
                    );
                    self.hits.push(HitItem {
                        semantics: None,
                        rect: row_r,
                        act: SettingAct::JumpToSearchResult(
                            entry.tab,
                            title.to_string(),
                            entry.scroll_bottom,
                        ),
                        is_slider: false,
                    });
                    ry += row_h;
                }
                unsafe {
                    dc.PopAxisAlignedClip();
                }
            }
        }

        // 8. In-App Info Modal Overlay (Changelog / MIT License / Third-Party Notices)
        self.modal_card_rect = None;
        self.modal_hit_start = None;
        if let Some(kind) = self.info_modal {
            fill_rect(
                dc,
                0.0,
                0.0,
                wf,
                hf,
                Rgba::new(0, 0, 0, if fc.dark { 0.56 } else { 0.34 }),
            );
            let mw = (wf - 64.0).clamp(240.0, 660.0);
            let mh = (hf - 72.0).clamp(220.0, 520.0);
            let mx = (wf - mw) * 0.5;
            let my = (hf - mh) * 0.5;
            let card_r = HitRect::new(mx, my, mw, mh);
            self.modal_card_rect = Some(card_r);
            self.modal_hit_start = Some(self.hits.len());

            draw_soft_shadow(
                dc,
                mx,
                my + 4.0,
                mw,
                mh,
                10.0,
                if fc.dark { 0.85 } else { 0.42 },
            );
            let modal_bg = if fc.dark {
                Rgba::new(38, 40, 47, 1.0)
            } else {
                Rgba::new(255, 255, 255, 1.0)
            };
            fill_round_rect(dc, mx, my, mw, mh, 10.0, modal_bg);
            stroke_round_rect(
                dc,
                mx + 0.5,
                my + 0.5,
                mw - 1.0,
                mh - 1.0,
                10.0,
                1.0,
                fc.ctrl_border,
            );

            let (modal_title, modal_body) = match kind {
                InfoModalKind::Changelog => {
                    let (hdr, items) = current_version_changelog(lang);
                    (hdr.to_string(), items.join("\n\n"))
                }
                InfoModalKind::License => (
                    s.about_license_title.to_string(),
                    mit_license_text().to_string(),
                ),
                InfoModalKind::ThirdParty => (
                    s.about_thirdparty_title.to_string(),
                    third_party_notices_text(lang).to_string(),
                ),
            };
            draw_text(
                dc,
                &modal_title,
                &engine.fonts.title_md,
                mx + 22.0,
                my + 14.0,
                (mw - 44.0).max(60.0),
                28.0,
                fc.ink_primary,
            );
            fill_rect(dc, mx + 1.0, my + 52.0, mw - 2.0, 1.0, fc.divider);

            let body_top = my + 60.0;
            let body_bot = (my + mh - 58.0).max(body_top + 20.0);
            let body_view_h = (body_bot - body_top).max(20.0);
            let body_w = (mw - 44.0).max(60.0);
            let measured_h = engine
                .measure_text_height(&modal_body, &engine.fonts.caption_wrap, body_w, 2400.0)
                .max(24.0);
            self.modal_max_scroll = (measured_h - body_view_h + 12.0).max(0.0);
            self.modal_scroll_y = self.modal_scroll_y.clamp(0.0, self.modal_max_scroll);

            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: mx + 12.0,
                        top: body_top,
                        right: mx + mw - 12.0,
                        bottom: body_bot,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
            draw_text(
                dc,
                &modal_body,
                &engine.fonts.caption_wrap,
                mx + 22.0,
                body_top + 4.0 - self.modal_scroll_y,
                body_w,
                measured_h + 8.0,
                fc.ink_primary,
            );
            unsafe {
                dc.PopAxisAlignedClip();
            }

            fill_rect(dc, mx + 1.0, my + mh - 54.0, mw - 2.0, 1.0, fc.divider);
            let close_w = (engine.measure_text_width(s.modal_close, &engine.fonts.caption_bold_center, 140.0, 24.0)
                + 28.0)
                .clamp(78.0, 128.0);
            let r_cls = HitRect::new(mx + mw - close_w - 18.0, my + mh - 43.0, close_w, 30.0);
            let st_cls = Self::item_state(self.hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, r_cls, 4.0, &fc, st_cls);
            draw_text(
                dc,
                s.modal_close,
                &engine.fonts.caption_bold_center,
                r_cls.x,
                r_cls.y,
                r_cls.w,
                r_cls.h,
                fc.ink_primary,
            );
            self.hits.push(HitItem {
                semantics: None,
                rect: r_cls,
                act: SettingAct::CloseInfoModal,
                is_slider: false,
            });
        }
        let controls = self.access_controls(s, cfg);
        let popup_open = self.open_combo.is_some() || self.info_modal.is_some() || self.pending_close_confirm;
        let popup_focus = self.keyboard_popup.transition(self.hwnd, popup_open, &controls, &self.hits);
        crate::accessibility::publish(self.hwnd, s.settings_title, self.scale, controls.into_iter().map(|(_, c)| c).collect());
        if let Some(key) = popup_focus {
            crate::accessibility::focus_control(self.hwnd, &key);
        }
        if let Some(r) = crate::accessibility::focus_rect(self.hwnd) {
            stroke_round_rect(dc, r.x + 1.5, r.y + 1.5, (r.w-3.0).max(1.0), (r.h-3.0).max(1.0), 4.0, 2.0, fc.ink_primary);
        }
        if self.visible && self.manager_page == Some(ManagerPage::Profiles) && self.profile_page.is_editing() {
            self.profile_page.place_ime(self.hwnd, self.scale);
        }
    }

    fn tab_display_name(tab: SettingsTab, s: &Strings) -> &'static str {
        match tab {
            SettingsTab::Material => s.tab_material,
            SettingsTab::Shape => s.tab_shape,
            SettingsTab::Taskbar => s.tab_taskbar,
            SettingsTab::StartMenu => s.tab_start_menu,
            SettingsTab::Tray => s.tab_tray_nav,
            SettingsTab::QuickSettings => s.tab_quick_settings,
            SettingsTab::Clock => s.tab_clock,
            SettingsTab::Notifications => s.tab_notifications,
            SettingsTab::Monitor => s.tab_monitor,
            SettingsTab::Ime => s.tab_ime,
            SettingsTab::Interaction => s.tab_interaction,
            SettingsTab::AutoHide => s.tab_autohide,
            SettingsTab::MultiMonitor => s.tab_displays,
            SettingsTab::Hotkeys => s.tab_hotkeys,
            SettingsTab::System => s.tab_system,
            SettingsTab::Updates => s.tab_updates,
            SettingsTab::About => s.tab_about,
        }
    }

    fn pinyin_initials_str(text: &str) -> String {
        let mut out = String::new();
        for ch in text.chars() {
            if ch.is_ascii_alphanumeric() {
                out.push(ch.to_ascii_lowercase());
            } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
                let mut buf = [0u8; 4];
                let s_ch = ch.encode_utf8(&mut buf);
                let ini = pinyin_initial(s_ch).to_ascii_lowercase();
                if ini.is_ascii_alphabetic() {
                    out.push(ini);
                }
            }
        }
        out
    }

    fn search_settings_entries(query: &str, lang: Lang) -> Vec<usize> {
        let trimmed = query.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.is_empty() {
            return Vec::new();
        }
        let s_loc = strings(lang);
        let s_zh = strings(Lang::ZhCn);
        let s_en = strings(Lang::EnUs);
        let mut scored: Vec<(i32, usize)> = Vec::new();
        for (idx, entry) in SETTINGS_SEARCH_INDEX.iter().enumerate() {
            let (pri_raw, sec_raw) = if lang == Lang::ZhCn {
                (entry.title_zh, entry.title_en)
            } else {
                (entry.title_en, entry.title_zh)
            };
            let pri = pri_raw.to_ascii_lowercase();
            let sec = sec_raw.to_ascii_lowercase();
            let desc_zh = entry.desc_zh.to_ascii_lowercase();
            let desc_en = entry.desc_en.to_ascii_lowercase();
            let kw = entry.keywords.to_ascii_lowercase();
            let tab_loc = Self::tab_display_name(entry.tab, s_loc).to_ascii_lowercase();
            let tab_zh = Self::tab_display_name(entry.tab, s_zh).to_ascii_lowercase();
            let tab_en = Self::tab_display_name(entry.tab, s_en).to_ascii_lowercase();
            let py_title = Self::pinyin_initials_str(entry.title_zh);
            let py_desc = Self::pinyin_initials_str(entry.desc_zh);
            let py_tab = Self::pinyin_initials_str(Self::tab_display_name(entry.tab, s_zh));

            let mut total_score = 0i32;
            let mut all_matched = true;
            for tok in &tokens {
                let mut ts = 0i32;
                if pri == *tok {
                    ts = ts.max(120);
                } else if pri.starts_with(tok) {
                    ts = ts.max(95);
                } else if pri.contains(tok) {
                    ts = ts.max(80);
                }
                if sec == *tok {
                    ts = ts.max(100);
                } else if sec.starts_with(tok) {
                    ts = ts.max(75);
                } else if sec.contains(tok) {
                    ts = ts.max(60);
                }
                if tab_loc.contains(tok) || tab_zh.contains(tok) || tab_en.contains(tok) {
                    ts = ts.max(55);
                }
                if py_title.starts_with(tok) {
                    ts = ts.max(70);
                } else if py_title.contains(tok) {
                    ts = ts.max(55);
                }
                if py_tab.contains(tok) {
                    ts = ts.max(45);
                }
                if kw.contains(tok) {
                    ts = ts.max(50);
                }
                if desc_zh.contains(tok) || desc_en.contains(tok) {
                    ts = ts.max(35);
                }
                if py_desc.contains(tok) {
                    ts = ts.max(25);
                }
                if ts == 0 {
                    all_matched = false;
                    break;
                }
                total_score += ts;
            }
            if all_matched {
                scored.push((total_score, idx));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.truncate(8);
        scored.into_iter().map(|(_, idx)| idx).collect()
    }

    fn apply_search_jump(
        &mut self,
        tab: SettingsTab,
        title: String,
        scroll_bottom: bool,
        engine: &RenderEngine,
        cfg: &Config,
    ) {
        self.leave_manager();
        self.tab = tab;
        self.open_combo = None;
        self.info_modal = None;
        self.reorder_drag = None;
        self.modal_scroll_y = 0.0;
        self.search_focused = false;
        self.hovered = None;
        self.detail_zoom = None;
        self.preview_cursor_x = None;
        self.preview_hover_slot = None;
        self.center_scroll_y = 0.0;
        self.inspector_scroll_y = 0.0;
        if tab == SettingsTab::AutoHide {
            self.running_exes = crate::native::list_running_app_exes();
        } else if tab == SettingsTab::MultiMonitor || tab == SettingsTab::Shape || tab == SettingsTab::About {
            self.monitors_cache = enumerate_monitors();
        } else if tab == SettingsTab::Ime {
            self.refresh_ime_profiles_cache(cfg);
            self.ime_feedback = None;
        }
        if tab == SettingsTab::Updates {
            self.maybe_auto_check_updates(cfg);
        }
        self.search_jump_banner = Some((title, Instant::now() + std::time::Duration::from_secs(3)));
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_FLASH, 3100, None);
            }
        }
        self.pending_scroll_bottom = scroll_bottom;
        if self.visible {
            self.render_and_present(engine, cfg);
            if self.pending_scroll_bottom {
                self.pending_scroll_bottom = false;
                self.center_scroll_y = self.center_content_h;
                self.inspector_scroll_y = self.inspector_content_h;
                if self.center_scroll_y > 0.5 || self.inspector_scroll_y > 0.5 {
                    self.render_and_present(engine, cfg);
                }
            }
        } else {
            self.pending_scroll_bottom = false;
        }
    }

    fn icon_align_options(s: &Strings, cur: IconAlign) -> [(&'static str, bool, SettingAct); 3] {
        [
            (
                s.align_left,
                cur == IconAlign::Left,
                SettingAct::IconAlign(IconAlign::Left),
            ),
            (
                s.align_center,
                cur == IconAlign::Center,
                SettingAct::IconAlign(IconAlign::Center),
            ),
            (
                s.align_right,
                cur == IconAlign::Right,
                SettingAct::IconAlign(IconAlign::Right),
            ),
        ]
    }

    fn edge_hotzone_ruler_y(box_y: f32, box_h: f32, px: f32, top_edge: bool) -> f32 {
        let frac = (px / 12.0).clamp(0.0, 1.0);
        if top_edge {
            box_y + frac * box_h
        } else {
            box_y + box_h - frac * box_h
        }
    }

    fn edge_hotzone_band_layout(
        box_y: f32,
        box_h: f32,
        trigger_px: i32,
        top_edge: bool,
    ) -> (f32, f32, f32) {
        let px = (trigger_px as f32).clamp(1.0, 12.0);
        let band_h = (px / 12.0) * box_h;
        let active_y = Self::edge_hotzone_ruler_y(box_y, box_h, px, top_edge);
        let band_top = if top_edge { box_y } else { active_y };
        (band_top, band_h, active_y)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_inspector_contents(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        def_cfg: &Config,
        s: &Strings,
        lang: Lang,
        monitors: &[MonitorDesc],
        running_exes: &[String],
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        recording: Option<RecordTarget>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        tab: SettingsTab,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let _ = (monitors, running_exes, recording, lang);
        match tab {
            SettingsTab::Material => {
                Self::draw_insp_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    s.sec_theme,
                    &[
                        (
                            s.theme_system,
                            cfg.theme_mode == ThemeMode::System,
                            SettingAct::Theme(ThemeMode::System),
                        ),
                        (
                            s.theme_dark,
                            cfg.theme_mode == ThemeMode::Dark,
                            SettingAct::Theme(ThemeMode::Dark),
                        ),
                        (
                            s.theme_light,
                            cfg.theme_mode == ThemeMode::Light,
                            SettingAct::Theme(ThemeMode::Light),
                        ),
                    ],
                );
                Self::draw_insp_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    s.sec_material,
                    ComboId::Material,
                    &[
                        (
                            s.mat_liquid,
                            cfg.material == BackdropMaterial::LiquidGlass,
                            SettingAct::Material(BackdropMaterial::LiquidGlass),
                        ),
                        (
                            s.mat_acrylic,
                            cfg.material == BackdropMaterial::Acrylic,
                            SettingAct::Material(BackdropMaterial::Acrylic),
                        ),
                        (
                            "Mica",
                            cfg.material == BackdropMaterial::Mica,
                            SettingAct::Material(BackdropMaterial::Mica),
                        ),
                        (
                            "Mica Alt",
                            cfg.material == BackdropMaterial::MicaAlt,
                            SettingAct::Material(BackdropMaterial::MicaAlt),
                        ),
                        (
                            s.mat_solid,
                            cfg.material == BackdropMaterial::Solid,
                            SettingAct::Material(BackdropMaterial::Solid),
                        ),
                    ],
                );
                let mut mat_ref = def_cfg.clone();
                mat_ref.apply_material_preset(cfg.material);
                match cfg.material {
                    BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic => {
                        Self::draw_insp_label(engine, dc, fc, x, y, w, s.grp_glass_texture);
                        let transparency = (1.0 - cfg.glass_opacity).clamp(0.0, 1.0);
                        Self::draw_insp_slider(
                            hits,
                            clip,
                            engine,
                            dc,
                            pal,
                            fc,
                            hovered,
                            pressed,
                            dragging_slider,
                            x,
                            y,
                            w,
                            s.sec_opacity,
                            &format!("{}%", (transparency * 100.0).round() as i32),
                            transparency,
                            (cfg.glass_opacity - mat_ref.glass_opacity).abs() > 0.015,
                            SettingAct::Opacity,
                            SettingAct::ResetOpacity,
                        );
                        Self::draw_insp_slider(
                            hits,
                            clip,
                            engine,
                            dc,
                            pal,
                            fc,
                            hovered,
                            pressed,
                            dragging_slider,
                            x,
                            y,
                            w,
                            s.sec_glass_blur,
                            &format!("{}%", (cfg.glass_blur * 100.0).round() as i32),
                            cfg.glass_blur.clamp(0.0, 1.0),
                            (cfg.glass_blur - mat_ref.glass_blur).abs() > 0.015,
                            SettingAct::GlassBlur,
                            SettingAct::ResetGlassBlur,
                        );
                        Self::draw_insp_label(engine, dc, fc, x, y, w, s.sec_glass_tint);
                        let tints = [
                            (GlassTintPreset::Auto, s.tint_auto, None),
                            (GlassTintPreset::White, s.tint_white, Some(Rgba::new(255, 255, 255, 1.0))),
                            (GlassTintPreset::WarmWhite, s.tint_warm_white, Some(Rgba::new(255, 230, 200, 1.0))),
                            (GlassTintPreset::CoolBlue, s.tint_cool_blue, Some(Rgba::new(211, 230, 255, 1.0))),
                            (GlassTintPreset::Rose, s.tint_rose, Some(Rgba::new(255, 208, 220, 1.0))),
                            (GlassTintPreset::Mint, s.tint_mint, Some(Rgba::new(204, 244, 224, 1.0))),
                            (GlassTintPreset::Graphite, s.tint_graphite, Some(Rgba::new(46, 49, 56, 1.0))),
                        ];
                        let t_count = tints.len();
                        let t_gap = 5.0f32;
                        let t_cols = Self::compute_adaptive_grid_cols(w, 28.0, 7, t_gap);
                        let tw = ((w - (t_cols.saturating_sub(1) as f32) * t_gap) / t_cols as f32).max(22.0);
                        for (ti, (gt, lbl, opt_col)) in tints.into_iter().enumerate() {
                            let ci = ti % t_cols;
                            let ri = ti / t_cols;
                            let tr = HitRect::new(
                                x + ci as f32 * (tw + t_gap),
                                *y + ri as f32 * 32.0,
                                tw,
                                26.0,
                            );
                            let selected = cfg.glass_tint == gt;
                            if let Some(c) = opt_col {
                                fill_round_rect(dc, tr.x, tr.y, tr.w, tr.h, 6.0, c);
                            } else {
                                fill_round_rect(dc, tr.x, tr.y, tr.w, tr.h, 6.0, fc.card_bg);
                                draw_text(
                                    dc,
                                    lbl,
                                    &engine.fonts.caption_center,
                                    tr.x + 2.0,
                                    tr.y,
                                    (tr.w - 4.0).max(8.0),
                                    tr.h,
                                    if selected { fc.accent } else { fc.ink_primary },
                                );
                            }
                            stroke_round_rect(
                                dc,
                                tr.x + 0.5,
                                tr.y + 0.5,
                                tr.w - 1.0,
                                tr.h - 1.0,
                                6.0,
                                1.0,
                                fc.ctrl_border,
                            );
                            if selected {
                                stroke_round_rect(
                                    dc,
                                    tr.x - 1.5,
                                    tr.y - 1.5,
                                    tr.w + 3.0,
                                    tr.h + 3.0,
                                    7.5,
                                    2.0,
                                    fc.accent,
                                );
                            }
                            Self::push_named_hit(hits, clip, tr, SettingAct::GlassTint(gt), lbl, Role::Toggle(selected));
                        }
                        let t_rows = (t_count + t_cols - 1) / t_cols;
                        *y += t_rows as f32 * 32.0 + 6.0;

                        Self::draw_insp_label(engine, dc, fc, x, y, w, s.grp_glass_lighting);
                        Self::draw_insp_toggle(
                            hits,
                            clip,
                            engine,
                            dc,
                            pal,
                            fc,
                            hovered,
                            pressed,
                            x,
                            y,
                            w,
                            s.sec_liquid_specular,
                            cfg.liquid_specular,
                            SettingAct::ToggleLiquidSpecular,
                        );
                        if cfg.liquid_specular {
                            Self::draw_insp_slider(
                                hits,
                                clip,
                                engine,
                                dc,
                                pal,
                                fc,
                                hovered,
                                pressed,
                                dragging_slider,
                                x,
                                y,
                                w,
                                s.sec_dock_highlight,
                                &format!("{}%", (cfg.dock_highlight_strength * 100.0).round() as i32),
                                cfg.dock_highlight_strength.clamp(0.0, 1.0),
                                (cfg.dock_highlight_strength - mat_ref.dock_highlight_strength).abs() > 0.015,
                                SettingAct::DockHighlight,
                                SettingAct::ResetDockHighlight,
                            );
                        }
                    }
                    BackdropMaterial::Mica | BackdropMaterial::MicaAlt => {
                        Self::draw_insp_slider(
                            hits,
                            clip,
                            engine,
                            dc,
                            pal,
                            fc,
                            hovered,
                            pressed,
                            dragging_slider,
                            x,
                            y,
                            w,
                            s.sec_mica_tint,
                            &format!("{}%", (cfg.mica_tint_strength * 100.0).round() as i32),
                            ((cfg.mica_tint_strength - 0.05) / (0.85 - 0.05)).clamp(0.0, 1.0),
                            (cfg.mica_tint_strength - def_cfg.mica_tint_strength).abs() > 0.01,
                            SettingAct::MicaTint,
                            SettingAct::ResetMicaTint,
                        );
                        if cfg.bar_style == BarStyle::FloatingDock {
                            Self::draw_insp_slider(
                                hits,
                                clip,
                                engine,
                                dc,
                                pal,
                                fc,
                                hovered,
                                pressed,
                                dragging_slider,
                                x,
                                y,
                                w,
                                s.sec_dock_highlight,
                                &format!("{}%", (cfg.dock_highlight_strength * 100.0).round() as i32),
                                cfg.dock_highlight_strength.clamp(0.0, 1.0),
                                (cfg.dock_highlight_strength - def_cfg.dock_highlight_strength).abs() > 0.01,
                                SettingAct::DockHighlight,
                                SettingAct::ResetDockHighlight,
                            );
                        }
                    }
                    BackdropMaterial::Solid => {
                        Self::draw_insp_label(engine, dc, fc, x, y, w, s.sec_solid_palette);
                        let presets = [
                            (SolidColorPreset::Slate, Rgba::new(54, 62, 78, 1.0)),
                            (SolidColorPreset::Charcoal, Rgba::new(28, 30, 36, 1.0)),
                            (SolidColorPreset::Midnight, Rgba::new(26, 44, 78, 1.0)),
                            (SolidColorPreset::Pearl, Rgba::new(235, 238, 245, 1.0)),
                            (SolidColorPreset::Mist, Rgba::new(186, 208, 210, 1.0)),
                        ];
                        let preset_count = presets.len();
                        let cols = Self::compute_adaptive_grid_cols(w, 42.0, 5, 8.0);
                        let sw = ((w - (cols.saturating_sub(1) as f32) * 8.0) / cols as f32).max(20.0);
                        for (si, (pr, col)) in presets.into_iter().enumerate() {
                            let col_i = si % cols;
                            let row_i = si / cols;
                            let sr = HitRect::new(
                                x + col_i as f32 * (sw + 8.0),
                                *y + row_i as f32 * 34.0,
                                sw,
                                26.0,
                            );
                            fill_round_rect(dc, sr.x, sr.y, sr.w, sr.h, 4.0, col);
                            stroke_round_rect(
                                dc,
                                sr.x + 0.5,
                                sr.y + 0.5,
                                sr.w - 1.0,
                                sr.h - 1.0,
                                4.0,
                                1.0,
                                fc.ctrl_border,
                            );
                            if cfg.solid_color_preset == pr {
                                stroke_round_rect(
                                    dc,
                                    sr.x - 1.5,
                                    sr.y - 1.5,
                                    sr.w + 3.0,
                                    sr.h + 3.0,
                                    5.0,
                                    2.0,
                                    fc.accent,
                                );
                            }
                            let name = match pr {
                                SolidColorPreset::Slate => if lang == Lang::ZhCn {"板岩灰"} else {"Slate"},
                                SolidColorPreset::Charcoal => if lang == Lang::ZhCn {"炭灰"} else {"Charcoal"},
                                SolidColorPreset::Midnight => if lang == Lang::ZhCn {"午夜蓝"} else {"Midnight"},
                                SolidColorPreset::Pearl => if lang == Lang::ZhCn {"珍珠白"} else {"Pearl"},
                                SolidColorPreset::Mist => if lang == Lang::ZhCn {"雾青"} else {"Mist"},
                            };
                            Self::push_named_hit(hits, clip, sr, SettingAct::SolidPreset(pr), name, Role::Toggle(cfg.solid_color_preset == pr));
                        }
                        let rows = (preset_count + cols - 1) / cols;
                        *y += rows as f32 * 34.0 + 4.0;
                    }
                }
                if cfg.bar_style == BarStyle::FloatingDock {
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.sec_dock_shadow,
                        &format!("{}%", (cfg.dock_shadow_strength * 100.0).round() as i32),
                        cfg.dock_shadow_strength.clamp(0.0, 1.0),
                        (cfg.dock_shadow_strength - def_cfg.dock_shadow_strength).abs() > 0.01,
                        SettingAct::DockShadow,
                        SettingAct::ResetDockShadow,
                    );
                }

                Self::draw_insp_label(engine, dc, fc, x, y, w, s.grp_flyout_backdrop);
                Self::draw_insp_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    s.sec_flyout_material_independent,
                    cfg.flyout_material_independent,
                    SettingAct::ToggleFlyoutMaterialIndependent,
                );
                if cfg.flyout_material_independent {
                    Self::draw_insp_combo(
                        hits,
                        clip,
                        engine,
                        dc,
                        fc,
                        hovered,
                        pressed,
                        open_combo,
                        pending_combo,
                        x,
                        y,
                        w,
                        s.sec_flyout_material,
                        ComboId::FlyoutMaterial,
                        &[
                            (
                                s.mat_liquid,
                                cfg.flyout_material == BackdropMaterial::LiquidGlass,
                                SettingAct::FlyoutMaterial(BackdropMaterial::LiquidGlass),
                            ),
                            (
                                s.mat_acrylic,
                                cfg.flyout_material == BackdropMaterial::Acrylic,
                                SettingAct::FlyoutMaterial(BackdropMaterial::Acrylic),
                            ),
                            (
                                "Mica",
                                cfg.flyout_material == BackdropMaterial::Mica,
                                SettingAct::FlyoutMaterial(BackdropMaterial::Mica),
                            ),
                            (
                                "Mica Alt",
                                cfg.flyout_material == BackdropMaterial::MicaAlt,
                                SettingAct::FlyoutMaterial(BackdropMaterial::MicaAlt),
                            ),
                            (
                                s.mat_solid,
                                cfg.flyout_material == BackdropMaterial::Solid,
                                SettingAct::FlyoutMaterial(BackdropMaterial::Solid),
                            ),
                        ],
                    );
                    if matches!(
                        cfg.flyout_material,
                        BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
                    ) {
                        let mut fly_ref = def_cfg.clone();
                        fly_ref.apply_flyout_material_preset(cfg.flyout_material);
                        let fly_transp = (1.0 - cfg.flyout_glass_opacity).clamp(0.0, 1.0);
                        Self::draw_insp_slider(
                            hits,
                            clip,
                            engine,
                            dc,
                            pal,
                            fc,
                            hovered,
                            pressed,
                            dragging_slider,
                            x,
                            y,
                            w,
                            s.sec_flyout_opacity,
                            &format!("{}%", (fly_transp * 100.0).round() as i32),
                            fly_transp,
                            (cfg.flyout_glass_opacity - fly_ref.flyout_glass_opacity).abs()
                                > 0.015,
                            SettingAct::FlyoutOpacity,
                            SettingAct::ResetFlyoutOpacity,
                        );
                        Self::draw_insp_slider(
                            hits,
                            clip,
                            engine,
                            dc,
                            pal,
                            fc,
                            hovered,
                            pressed,
                            dragging_slider,
                            x,
                            y,
                            w,
                            s.sec_flyout_blur,
                            &format!("{}%", (cfg.flyout_glass_blur * 100.0).round() as i32),
                            cfg.flyout_glass_blur.clamp(0.0, 1.0),
                            (cfg.flyout_glass_blur - fly_ref.flyout_glass_blur).abs() > 0.015,
                            SettingAct::FlyoutGlassBlur,
                            SettingAct::ResetFlyoutGlassBlur,
                        );
                    }
                }
            }

            SettingsTab::Shape => {
                Self::draw_insp_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    s.sec_bar_style,
                    &[
                        (
                            s.style_win11,
                            cfg.bar_style == BarStyle::Windows11,
                            SettingAct::BarStyle(BarStyle::Windows11),
                        ),
                        (
                            s.style_dock,
                            cfg.bar_style == BarStyle::FloatingDock,
                            SettingAct::BarStyle(BarStyle::FloatingDock),
                        ),
                    ],
                );
                Self::draw_insp_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    s.sec_edge,
                    &[
                        (
                            s.edge_bottom,
                            cfg.bar_edge == BarEdge::Bottom,
                            SettingAct::BarEdge(BarEdge::Bottom),
                        ),
                        (
                            s.edge_top,
                            cfg.bar_edge == BarEdge::Top,
                            SettingAct::BarEdge(BarEdge::Top),
                        ),
                    ],
                );
                Self::draw_insp_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    s.sec_align,
                    &Self::icon_align_options(s, cfg.icon_align),
                );
                Self::draw_insp_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_bar_height,
                    &format!("{} px", cfg.bar_height),
                    ((cfg.bar_height as f32 - 40.0) / 32.0).clamp(0.0, 1.0),
                    cfg.bar_height != def_cfg.bar_height,
                    SettingAct::BarHeight,
                    SettingAct::ResetBarHeight,
                );
                Self::draw_insp_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_icon_size,
                    &format!("{} px", cfg.icon_size.round() as i32),
                    ((cfg.icon_size - 20.0) / 24.0).clamp(0.0, 1.0),
                    (cfg.icon_size - def_cfg.icon_size).abs() > 0.2,
                    SettingAct::IconSize,
                    SettingAct::ResetIconSize,
                );
                Self::draw_insp_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_icon_gap,
                    &format!("{} px", cfg.icon_gap.round() as i32),
                    ((cfg.icon_gap - 2.0) / 18.0).clamp(0.0, 1.0),
                    (cfg.icon_gap - def_cfg.icon_gap).abs() > 0.2,
                    SettingAct::IconGap,
                    SettingAct::ResetIconGap,
                );
                if cfg.bar_style == BarStyle::FloatingDock {
                    Self::draw_insp_toggle(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        s.sec_dock_auto_width,
                        cfg.dock_auto_width,
                        SettingAct::ToggleDockAutoWidth,
                    );
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.sec_dock_radius,
                        &format!("{} px", cfg.dock_corner_radius.round() as i32),
                        ((cfg.dock_corner_radius - 6.0) / 30.0).clamp(0.0, 1.0),
                        (cfg.dock_corner_radius - def_cfg.dock_corner_radius).abs() > 0.2,
                        SettingAct::DockRadius,
                        SettingAct::ResetDockRadius,
                    );
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.sec_dock_margin,
                        &format!("{} px", cfg.dock_margin.round() as i32),
                        ((cfg.dock_margin - 4.0) / 36.0).clamp(0.0, 1.0),
                        (cfg.dock_margin - def_cfg.dock_margin).abs() > 0.2,
                        SettingAct::DockMargin,
                        SettingAct::ResetDockMargin,
                    );
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.sec_dock_padding,
                        &format!("{} px", cfg.dock_padding.round() as i32),
                        ((cfg.dock_padding - 6.0) / 22.0).clamp(0.0, 1.0),
                        (cfg.dock_padding - def_cfg.dock_padding).abs() > 0.2,
                        SettingAct::DockPadding,
                        SettingAct::ResetDockPadding,
                    );
                }
            }

            SettingsTab::Taskbar => {
                Self::draw_insp_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    s.sec_zoom_enabled,
                    cfg.magnification_enabled,
                    SettingAct::ToggleZoom,
                );
                if cfg.magnification_enabled {
                    Self::draw_insp_toggle(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        s.sec_zoom_secondary,
                        cfg.secondary_magnification_enabled,
                        SettingAct::ToggleZoomSecondary,
                    );
                    Self::draw_insp_combo(
                        hits,
                        clip,
                        engine,
                        dc,
                        fc,
                        hovered,
                        pressed,
                        open_combo,
                        pending_combo,
                        x,
                        y,
                        w,
                        s.sec_zoom_preset,
                        ComboId::DockPreset,
                        &[
                            (
                                s.preset_macos_wave,
                                cfg.dock_anim_preset == DockAnimPreset::MacOsWave,
                                SettingAct::DockPreset(DockAnimPreset::MacOsWave),
                            ),
                            (
                                s.preset_snappy,
                                cfg.dock_anim_preset == DockAnimPreset::SnappySpring,
                                SettingAct::DockPreset(DockAnimPreset::SnappySpring),
                            ),
                            (
                                s.preset_fluent,
                                cfg.dock_anim_preset == DockAnimPreset::FluentSmooth,
                                SettingAct::DockPreset(DockAnimPreset::FluentSmooth),
                            ),
                        ],
                    );
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.sec_zoom_scale,
                        &format!("{:.2}x", cfg.max_zoom_scale),
                        ((cfg.max_zoom_scale - 1.05) / 1.15).clamp(0.0, 1.0),
                        (cfg.max_zoom_scale - def_cfg.max_zoom_scale).abs() > 0.01,
                        SettingAct::ZoomScale,
                        SettingAct::ResetZoomScale,
                    );
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.sec_zoom_radius,
                        &format!("{} px", cfg.zoom_radius.round() as i32),
                        ((cfg.zoom_radius - 60.0) / 180.0).clamp(0.0, 1.0),
                        (cfg.zoom_radius - def_cfg.zoom_radius).abs() > 0.5,
                        SettingAct::ZoomRadius,
                        SettingAct::ResetZoomRadius,
                    );
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.motion_response_label,
                        &format!("{:.2} s", cfg.spring_response),
                        ((cfg.spring_response - 0.10) / 0.35).clamp(0.0, 1.0),
                        (cfg.spring_response - def_cfg.spring_response).abs() > 0.005,
                        SettingAct::SpringResponse,
                        SettingAct::ResetSpringResponse,
                    );
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.motion_bounce_label,
                        &format!("{:.2}", cfg.spring_bounce),
                        (cfg.spring_bounce / 0.45).clamp(0.0, 1.0),
                        (cfg.spring_bounce - def_cfg.spring_bounce).abs() > 0.005,
                        SettingAct::SpringBounce,
                        SettingAct::ResetSpringBounce,
                    );
                }

                Self::draw_insp_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    s.sec_hover_bounce,
                    cfg.hover_bounce_enabled,
                    SettingAct::ToggleHoverBounce,
                );
                if cfg.hover_bounce_enabled {
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.sec_hover_bounce_delay,
                        &format!("{} ms", cfg.hover_bounce_delay_ms),
                        ((cfg.hover_bounce_delay_ms as f32 - 100.0) / 1400.0).clamp(0.0, 1.0),
                        cfg.hover_bounce_delay_ms != def_cfg.hover_bounce_delay_ms,
                        SettingAct::HoverBounceDelay,
                        SettingAct::ResetHoverBounceDelay,
                    );
                    Self::draw_insp_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.sec_hover_bounce_height,
                        &format!("{:.1} px", cfg.hover_bounce_height),
                        ((cfg.hover_bounce_height - 1.0) / 9.0).clamp(0.0, 1.0),
                        (cfg.hover_bounce_height - def_cfg.hover_bounce_height).abs() > 0.1,
                        SettingAct::HoverBounceHeight,
                        SettingAct::ResetHoverBounceHeight,
                    );
                }

                Self::draw_insp_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    s.sec_win_anim,
                    ComboId::WinAnim,
                    &[
                        (
                            s.win_anim_native,
                            cfg.window_anim_style == WindowAnimStyle::Native,
                            SettingAct::WinAnim(WindowAnimStyle::Native),
                        ),
                        (
                            s.win_anim_mac_genie,
                            cfg.window_anim_style == WindowAnimStyle::MacGenie,
                            SettingAct::WinAnim(WindowAnimStyle::MacGenie),
                        ),
                        (
                            s.win_anim_scale,
                            cfg.window_anim_style == WindowAnimStyle::DockScale,
                            SettingAct::WinAnim(WindowAnimStyle::DockScale),
                        ),
                        (
                            s.win_anim_mac_suck,
                            cfg.window_anim_style == WindowAnimStyle::MacSuck,
                            SettingAct::WinAnim(WindowAnimStyle::MacSuck),
                        ),
                        (
                            s.win_anim_none,
                            cfg.window_anim_style == WindowAnimStyle::None,
                            SettingAct::WinAnim(WindowAnimStyle::None),
                        ),
                    ],
                );
                Self::draw_insp_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    s.sec_animations,
                    cfg.animations_enabled,
                    SettingAct::ToggleAnimations,
                );
                Self::draw_insp_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    s.sec_launch_bounce,
                    cfg.launch_bounce,
                    SettingAct::ToggleBounce,
                );
                Self::draw_insp_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    s.sec_notification_icon_effect,
                    ComboId::NotificationIconEffect,
                    &[
                        (s.notification_icon_flash, NotificationIconEffect::Flash),
                        (s.notification_icon_bounce, NotificationIconEffect::Bounce),
                        (s.notification_icon_off, NotificationIconEffect::Off),
                    ].map(|(label, effect)| {
                        (label, cfg.notification_icon_effect == effect, SettingAct::NotificationIconEffect(effect))
                    }),
                );
                Self::draw_insp_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    s.sec_tray_notification_effect,
                    ComboId::TrayNotificationEffect,
                    &[
                        (s.tray_notification_native, TrayNotificationEffect::NativeBlink),
                        (s.tray_notification_bounce, TrayNotificationEffect::Bounce),
                        (s.tray_notification_flash, TrayNotificationEffect::Flash),
                        (s.tray_notification_off, TrayNotificationEffect::Off),
                    ].map(|(label, effect)| {
                        (label, cfg.tray_notification_effect == effect, SettingAct::TrayNotificationEffect(effect))
                    }),
                );
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_fullpage_settings_cards(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        def_cfg: &Config,
        s: &Strings,
        lang: Lang,
        monitors: &[MonitorDesc],
        running_exes: &[String],
        taskbar_drawings: &TaskbarDrawingStatus,
        allows_replacement: bool,
        live_sys: &SystemState,
        update_status: &UpdateStatus,
        copied_diag_flash: bool,
        ime_profiles: &[ImeProfileInfo],
        ime_icons: &mut ImeIconCache,
        ime_feedback: Option<&(String, bool)>,
        reorder_drag: Option<&ReorderDragState>,
        reorder_list_meta: &mut Option<ReorderListMeta>,
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        recording: Option<RecordTarget>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        tab: SettingsTab,
        x: f32,
        y: &mut f32,
        w: f32,
        scale: f32,
    ) {
        match tab {
            SettingsTab::StartMenu => {
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "任务栏入口" } else { "Taskbar Entries" },
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E721}",
                    s.comp_search,
                    s.desc_comp_search,
                    cfg.show_bar_search,
                    SettingAct::ToggleBarSearch,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E7C4}",
                    s.comp_task_view,
                    s.desc_comp_task_view,
                    cfg.show_bar_task_view,
                    SettingAct::ToggleBarTaskView,
                );
                *y += 6.0;
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "固定网格" } else { "Pinned Grid" },
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{F0E2}",
                    s.sec_start_cols,
                    &[
                        ("4", cfg.start_pinned_cols == 4, SettingAct::StartCols(4)),
                        ("5", cfg.start_pinned_cols == 5, SettingAct::StartCols(5)),
                        ("6", cfg.start_pinned_cols == 6, SettingAct::StartCols(6)),
                        ("7", cfg.start_pinned_cols == 7, SettingAct::StartCols(7)),
                        ("8", cfg.start_pinned_cols == 8, SettingAct::StartCols(8)),
                    ],
                );
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E8FD}",
                    s.sec_start_rows,
                    &[
                        ("2", cfg.start_pinned_rows == 2, SettingAct::StartRows(2)),
                        ("3", cfg.start_pinned_rows == 3, SettingAct::StartRows(3)),
                        ("4", cfg.start_pinned_rows == 4, SettingAct::StartRows(4)),
                    ],
                );
                *y += 6.0;
                draw_text(
                    dc,
                    s.grp_start_appearance,
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E740}",
                    s.sec_start_layout,
                    &[
                        (
                            s.start_layout_compact,
                            cfg.start_menu_layout == StartMenuLayout::Compact,
                            SettingAct::StartMenuLayoutMode(StartMenuLayout::Compact),
                        ),
                        (
                            s.start_layout_standard,
                            cfg.start_menu_layout == StartMenuLayout::Standard,
                            SettingAct::StartMenuLayoutMode(StartMenuLayout::Standard),
                        ),
                        (
                            s.start_layout_spacious,
                            cfg.start_menu_layout == StartMenuLayout::Spacious,
                            SettingAct::StartMenuLayoutMode(StartMenuLayout::Spacious),
                        ),
                    ],
                );
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E80F}",
                    s.sec_start_default_view,
                    &[
                        (
                            s.start_view_pinned,
                            !cfg.start_default_all_apps,
                            SettingAct::StartDefaultAllApps(false),
                        ),
                        (
                            s.start_view_all_apps,
                            cfg.start_default_all_apps,
                            SettingAct::StartDefaultAllApps(true),
                        ),
                    ],
                );
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E8A9}",
                    s.sec_start_all_apps_view,
                    &[
                        (
                            s.view_grid,
                            cfg.start_all_apps_grid,
                            SettingAct::StartAllAppsGrid(true),
                        ),
                        (
                            s.view_list,
                            !cfg.start_all_apps_grid,
                            SettingAct::StartAllAppsGrid(false),
                        ),
                    ],
                );
                *y += 6.0;
                draw_text(
                    dc,
                    s.grp_start_content,
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E734}",
                    s.sec_start_highlight_new,
                    if lang == Lang::ZhCn {
                        "在推荐区、全部应用顶部「最近添加」与磁贴上以角标凸显新安装的应用"
                    } else {
                        "Highlight newly installed apps with badges in Recommended, All apps, and Pinned"
                    },
                    cfg.start_highlight_new_apps,
                    SettingAct::ToggleStartHighlightNewApps,
                );
                if cfg.start_highlight_new_apps {
                    Self::draw_card_seg(
                        hits,
                        clip,
                        engine,
                        dc,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        "\u{E787}",
                        s.sec_start_new_app_days,
                        &[
                            (
                                if lang == Lang::ZhCn { "3 天" } else { "3d" },
                                cfg.start_new_app_days == 3,
                                SettingAct::StartNewAppDays(3),
                            ),
                            (
                                if lang == Lang::ZhCn { "7 天" } else { "7d" },
                                cfg.start_new_app_days == 7,
                                SettingAct::StartNewAppDays(7),
                            ),
                            (
                                if lang == Lang::ZhCn { "14 天" } else { "14d" },
                                cfg.start_new_app_days == 14,
                                SettingAct::StartNewAppDays(14),
                            ),
                            (
                                if lang == Lang::ZhCn { "30 天" } else { "30d" },
                                cfg.start_new_app_days == 30,
                                SettingAct::StartNewAppDays(30),
                            ),
                        ],
                    );
                }
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E81C}",
                    s.sec_start_show_recent,
                    if lang == Lang::ZhCn {
                        "在开始菜单下半区显示最近添加的应用与最近打开的文件（无广告）"
                    } else {
                        "Display recently added apps and recent files in the lower section (ad-free)"
                    },
                    cfg.start_show_recent,
                    SettingAct::ToggleStartShowRecent,
                );
                if cfg.start_show_recent {
                    Self::draw_card_toggle(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        "\u{E8A5}",
                        s.sec_start_show_recent_files,
                        if lang == Lang::ZhCn {
                            "推荐区除了新安装应用外，也显示最近打开的文档与文件夹"
                        } else {
                            "Also include recently opened files and folders alongside new apps"
                        },
                        cfg.start_show_recent_files,
                        SettingAct::ToggleStartShowRecentFiles,
                    );
                }
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E721}",
                    s.sec_start_show_search_bar,
                    if lang == Lang::ZhCn {
                        "在开始菜单顶部显示搜索框（关闭后仍可直接打字触发搜索）"
                    } else {
                        "Display the top search pill (typing still searches even when hidden)"
                    },
                    cfg.start_show_search_bar,
                    SettingAct::ToggleStartShowSearchBar,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E77B}",
                    s.sec_start_show_account_name,
                    if lang == Lang::ZhCn {
                        "在开始菜单左下角显示当前 Windows 账户头像与用户名"
                    } else {
                        "Show your Windows account avatar and name on the bottom left"
                    },
                    cfg.start_show_account_name,
                    SettingAct::ToggleStartShowAccountName,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E8B7}",
                    s.sec_start_show_footer_folders,
                    if lang == Lang::ZhCn {
                        "在开始菜单底部右侧显示下载、文档与桌面快捷入口"
                    } else {
                        "Show Downloads, Documents, and Desktop shortcuts next to Power"
                    },
                    cfg.start_show_footer_folders,
                    SettingAct::ToggleStartShowFooterFolders,
                );
            }

            SettingsTab::Tray => {
                Self::draw_card_action(
                    hits, clip, engine, dc, fc, hovered, pressed, x, y, w, "\u{E74C}",
                    if lang == Lang::ZhCn { "第三方任务栏组件" } else { "Third-party taskbar components" },
                    if lang == Lang::ZhCn { "查看组件所在的屏幕、承载状态，并逐项启用或禁用管理" } else { "Inspect each component’s display and hosting status, or change who manages it" },
                    if lang == Lang::ZhCn { "管理组件" } else { "Manage" },
                    fc.ink_primary, SettingAct::ManageComponents,
                );
                if taskbar_drawings.native > 0 || taskbar_drawings.hosted > 0 {
                    let native = taskbar_drawings.native;
                    let hosted = taskbar_drawings.hosted;
                    let names_joined = if taskbar_drawings.names.is_empty() {
                        String::new()
                    } else if lang == Lang::ZhCn {
                        format!("（{}）", taskbar_drawings.names.join("、"))
                    } else {
                        format!(" ({})", taskbar_drawings.names.join(", "))
                    };
                    let is_hosted = hosted > 0;
                    let card_h = if is_hosted { 78.0 } else { 88.0 };
                    Self::draw_fluent_card(dc, x, *y, w, card_h, fc);
                    let dot_c = if is_hosted {
                        Rgba::new(34, 197, 94, 1.0)
                    } else {
                        Rgba::new(245, 158, 11, 1.0)
                    };
                    fill_round_rect(dc, x + 16.0, *y + 20.0, 8.0, 8.0, 4.0, dot_c);
                    let title_txt = if is_hosted {
                        if lang == Lang::ZhCn {
                            "已承载第三方任务栏扩展"
                        } else {
                            "Third-party taskbar extension hosted"
                        }
                    } else if taskbar_drawings.blocked_uipi {
                        if lang == Lang::ZhCn {
                            "第三方组件访问被拒绝"
                        } else {
                            "Access denied for a taskbar component"
                        }
                    } else if lang == Lang::ZhCn {
                        "检测到第三方任务栏绘制项"
                    } else {
                        "Third-party taskbar drawings detected"
                    };
                    let desc_txt = if is_hosted {
                        if lang == Lang::ZhCn {
                            format!("Batten 已承载 {hosted} 项{names_joined} · Windows 原生栏剩余 {native} 项")
                        } else {
                            format!("Batten hosts {hosted}{names_joined} · Windows hosts {native}")
                        }
                    } else if taskbar_drawings.blocked_uipi {
                        if lang == Lang::ZhCn {
                            format!(
                                "Windows 当前承载 {native} 项{names_joined}。打开组件管理器可查看各项状态和详细原因。"
                            )
                        } else {
                            format!(
                                "Windows hosts {native} item(s){names_joined}. Open the component manager for individual diagnostics."
                            )
                        }
                    } else if lang == Lang::ZhCn {
                        format!("Windows 承载 {native} 项{names_joined} · Batten 承载 {hosted} 项")
                    } else {
                        format!("Windows hosts {native}{names_joined} · Batten hosts {hosted}")
                    };
                    draw_text(
                        dc,
                        title_txt,
                        &engine.fonts.body_bold_left,
                        x + 32.0,
                        *y + 12.0,
                        w - 48.0,
                        20.0,
                        fc.ink_primary,
                    );
                    draw_text(
                        dc,
                        &desc_txt,
                        &engine.fonts.caption_wrap,
                        x + 32.0,
                        *y + 36.0,
                        w - 48.0,
                        card_h - 42.0,
                        fc.ink_secondary,
                    );
                    *y += card_h + 10.0;
                }

                Self::draw_card_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_tray_outer_gap,
                    &format!("{} px", cfg.tray_outer_gap.round() as i32),
                    (cfg.tray_outer_gap / 16.0).clamp(0.0, 1.0),
                    (cfg.tray_outer_gap - def_cfg.tray_outer_gap).abs() > 0.2,
                    SettingAct::TrayOuterGap,
                    SettingAct::ResetTrayOuterGap,
                );
                Self::draw_card_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_tray_inner_gap,
                    &format!("{} px", cfg.tray_inner_gap.round() as i32),
                    ((cfg.tray_inner_gap - 2.0) / 14.0).clamp(0.0, 1.0),
                    (cfg.tray_inner_gap - def_cfg.tray_inner_gap).abs() > 0.2,
                    SettingAct::TrayInnerGap,
                    SettingAct::ResetTrayInnerGap,
                );
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{F0E2}",
                    s.sec_tray_overflow_layout,
                    &[
                        (
                            s.tray_layout_fixed_cols,
                            cfg.tray_overflow_layout == TrayOverflowLayout::FixedColumns,
                            SettingAct::TrayOverflowLayoutMode(TrayOverflowLayout::FixedColumns),
                        ),
                        (
                            s.tray_layout_fixed_rows,
                            cfg.tray_overflow_layout == TrayOverflowLayout::FixedRows,
                            SettingAct::TrayOverflowLayoutMode(TrayOverflowLayout::FixedRows),
                        ),
                    ],
                );
                Self::draw_card_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_tray_overflow_count,
                    &format!("{}", cfg.tray_overflow_fixed_count),
                    ((cfg.tray_overflow_fixed_count as f32 - 2.0) / 8.0).clamp(0.0, 1.0),
                    cfg.tray_overflow_fixed_count != def_cfg.tray_overflow_fixed_count,
                    SettingAct::TrayOverflowCount,
                    SettingAct::ResetTrayOverflowCount,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E762}",
                    s.sec_tray_overflow_scrollable,
                    s.desc_tray_overflow_scrollable,
                    cfg.tray_overflow_scrollable,
                    SettingAct::ToggleTrayOverflowScroll,
                );
            }

            SettingsTab::QuickSettings => {
                draw_text(
                    dc,
                    s.grp_status_icons,
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 4.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 30.0;
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E701}",
                    s.comp_wifi,
                    s.desc_comp_wifi,
                    cfg.show_bar_wifi,
                    SettingAct::ToggleBarWifi,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E702}",
                    s.comp_bluetooth,
                    s.desc_comp_bt,
                    cfg.show_bar_bluetooth,
                    SettingAct::ToggleBarBt,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E767}",
                    s.comp_volume,
                    s.desc_comp_vol,
                    cfg.show_bar_volume,
                    SettingAct::ToggleBarVol,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E962}",
                    s.comp_scroll_volume,
                    s.desc_comp_scroll_volume,
                    cfg.scroll_volume_enabled,
                    SettingAct::ToggleScrollVolume,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E83F}",
                    s.comp_battery,
                    s.desc_comp_bat,
                    cfg.show_bar_battery,
                    SettingAct::ToggleBarBat,
                );
                *y += 8.0;

                let mut enabled_tiles: Vec<QuickTileKind> = Vec::with_capacity(cfg.quick_tiles.len());
                for &tk in &cfg.quick_tiles {
                    if !enabled_tiles.contains(&tk) {
                        enabled_tiles.push(tk);
                    }
                }
                let enabled_cnt = enabled_tiles.len();
                let mut all_tiles: Vec<(QuickTileKind, bool)> = enabled_tiles
                    .into_iter()
                    .map(|tk| (tk, true))
                    .collect();
                for &tk in QuickTileKind::ALL_NATIVE {
                    if !all_tiles.iter().any(|&(k, _)| k == tk) {
                        all_tiles.push((tk, false));
                    }
                }
                let total_cnt = all_tiles.len();
                let zh_ui = lang == Lang::ZhCn;
                let summary = if zh_ui {
                    format!("已启用 {enabled_cnt} / 共 {total_cnt} 项 · 拖动左侧抓手调整快捷面板顺序")
                } else {
                    format!("{enabled_cnt} enabled / {total_cnt} total · Drag left handle to reorder panel")
                };

                let row_h = 46.0f32;
                let row_pitch = row_h + 6.0;
                let rows_h = all_tiles.len() as f32 * row_pitch;
                let card_h = 56.0 + rows_h + 8.0;
                Self::draw_fluent_card(dc, x, *y, w, card_h, fc);
                draw_text(
                    dc,
                    s.sec_tiles_hint,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0).max(40.0),
                    20.0,
                    fc.ink_primary,
                );
                draw_text(
                    dc,
                    &summary,
                    &engine.fonts.caption_left,
                    x + 16.0,
                    *y + 33.0,
                    (w - 32.0).max(40.0),
                    16.0,
                    fc.ink_secondary,
                );

                let list_top_y = *y + 56.0;
                let row_x = x + 14.0;
                let row_w = (w - 28.0).max(120.0);
                let has_grips = enabled_cnt > 1;
                if has_grips {
                    *reorder_list_meta = Some(ReorderListMeta {
                        kind: ReorderListKind::QuickTiles,
                        list_top_y,
                        row_h,
                        row_pitch,
                        row_x,
                        row_w,
                        count: enabled_cnt,
                    });
                }

                let draw_tile_row = |hits: &mut Vec<HitItem>,
                                     idx: usize,
                                     tk: QuickTileKind,
                                     on: bool,
                                     rr: HitRect,
                                     is_dragged: bool,
                                     suppress_hits: bool| {
                    let row_bg = if is_dragged {
                        fc.card_hover
                    } else if on {
                        fc.ctrl_bg
                    } else {
                        fc.card_bg
                    };
                    let row_border = if is_dragged {
                        fc.accent
                    } else {
                        fc.ctrl_border
                    };
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 6.0, row_bg);
                    stroke_round_rect(
                        dc,
                        rr.x + 0.5,
                        rr.y + 0.5,
                        rr.w - 1.0,
                        rr.h - 1.0,
                        6.0,
                        if is_dragged { 1.5 } else { 1.0 },
                        row_border,
                    );

                    if has_grips && on {
                        let r_grip = HitRect::new(rr.x + 2.0, rr.y, 26.0, rr.h);
                        let grip_st = if suppress_hits {
                            ControlVisualState::Rest
                        } else {
                            Self::item_state(hits.len(), hovered, pressed, false)
                        };
                        let grip_col = if is_dragged {
                            fc.accent
                        } else if grip_st != ControlVisualState::Rest {
                            fc.ink_primary
                        } else {
                            fc.ink_secondary.with_alpha(0.55)
                        };
                        draw_drag_grip(dc, rr.x + 15.0, rr.y + rr.h * 0.5, grip_col);
                        if !suppress_hits {
                            Self::push_scroll_hit(
                                hits,
                                clip,
                                r_grip,
                                SettingAct::DragReorder(ReorderListKind::QuickTiles, idx),
                                false,
                            );
                        }
                    }

                    let ix = rr.x + if has_grips { 30.0 } else { 12.0 };
                    let iy_ic = rr.y + (rr.h - 28.0) * 0.5;
                    fill_round_rect(
                        dc,
                        ix,
                        iy_ic,
                        28.0,
                        28.0,
                        6.0,
                        if on {
                            fc.accent.with_alpha(0.14)
                        } else {
                            pal.pill_bg
                        },
                    );
                    draw_text(
                        dc,
                        Self::tile_icon_glyph(tk),
                        &engine.fonts.icon_sm,
                        ix,
                        iy_ic,
                        28.0,
                        28.0,
                        if on { fc.accent } else { fc.ink_secondary },
                    );

                    let right_anchor = rr.x + rr.w - 12.0;
                    let tog_x = right_anchor - 40.0;
                    let text_x = ix + 38.0;
                    let text_w = (tog_x - 10.0 - text_x).max(40.0);
                    draw_text(
                        dc,
                        Self::tile_label(tk, s),
                        &engine.fonts.body_bold_left,
                        text_x,
                        rr.y,
                        text_w,
                        rr.h,
                        if on { fc.ink_primary } else { fc.ink_secondary },
                    );

                    let act_y = rr.y + (rr.h - 28.0) * 0.5;
                    let r_tog = HitRect::new(tog_x - 4.0, act_y - 2.0, 48.0, 32.0);
                    let st_t = if suppress_hits {
                        ControlVisualState::Rest
                    } else {
                        Self::item_state(hits.len(), hovered, pressed, false)
                    };
                    let tile_prog = with_ui_anim(if on { 1.0 } else { 0.0 }, |anim, en| {
                        anim.toggle_progress(UiAnimState::hash_key(&("tile_tog", format!("{tk:?}"))), on, en)
                    });
                    draw_fluent_toggle(
                        dc,
                        tog_x,
                        act_y + 4.0,
                        tile_prog,
                        pal,
                        st_t,
                    );
                    if !suppress_hits {
                        Self::push_named_hit(hits, clip, r_tog, SettingAct::ToggleTile(tk), Self::tile_label(tk,s), Role::Toggle(on));
                    }
                };

                let active_drag = reorder_drag.filter(|d| {
                    d.kind == ReorderListKind::QuickTiles
                        && has_grips
                        && d.from_idx < enabled_cnt
                        && d.count == enabled_cnt
                });
                if let Some(drag) = active_drag {
                    let slot_y = list_top_y + drag.target_idx as f32 * row_pitch;
                    fill_round_rect(
                        dc,
                        row_x,
                        slot_y,
                        row_w,
                        row_h,
                        6.0,
                        fc.accent.with_alpha(0.08),
                    );
                    stroke_round_rect(
                        dc,
                        row_x + 0.75,
                        slot_y + 0.75,
                        row_w - 1.5,
                        row_h - 1.5,
                        6.0,
                        1.5,
                        fc.accent.with_alpha(0.55),
                    );
                    for (idx, &(tk, on)) in all_tiles.iter().enumerate() {
                        if idx == drag.from_idx {
                            continue;
                        }
                        let visual_idx = if idx < enabled_cnt {
                            Self::reorder_visual_slot(idx, drag.from_idx, drag.target_idx)
                        } else {
                            idx
                        };
                        let ry = list_top_y + visual_idx as f32 * row_pitch;
                        draw_tile_row(hits, idx, tk, on, HitRect::new(row_x, ry, row_w, row_h), false, true);
                    }
                    let (tk, on) = all_tiles[drag.from_idx];
                    let max_drag_y = list_top_y + (enabled_cnt.saturating_sub(1) as f32) * row_pitch + 8.0;
                    let drag_y = (drag.cursor_y - drag.grab_offset_y)
                        .clamp(list_top_y - 8.0, max_drag_y);
                    draw_tile_row(
                        hits,
                        drag.from_idx,
                        tk,
                        on,
                        HitRect::new(row_x, drag_y, row_w, row_h),
                        true,
                        true,
                    );
                } else {
                    for (idx, &(tk, on)) in all_tiles.iter().enumerate() {
                        let ry = list_top_y + idx as f32 * row_pitch;
                        draw_tile_row(hits, idx, tk, on, HitRect::new(row_x, ry, row_w, row_h), false, false);
                    }
                }
                *y += card_h + 10.0;

                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E706}",
                    s.sec_unsupported_brightness,
                    s.desc_unsupported_brightness,
                    cfg.show_unsupported_brightness,
                    SettingAct::ToggleUnsupportedBrightness,
                );
            }

            SettingsTab::Clock => {
                // Compact Inline Live Clock Preview Card (supports Analog Dial + Digital)
                let st_local = unsafe { GetLocalTime() };
                let live_t = format_clock_string(&cfg.clock_time_format, &st_local, lang);
                let live_d = format_clock_string(&cfg.clock_date_format, &st_local, lang);
                let analog_reserve = if cfg.calendar_show_analog_clock { 74.0 } else { 0.0 };
                let stack_preview = w < (380.0 + analog_reserve);
                let preview_h = if stack_preview {
                    if cfg.calendar_show_analog_clock { 134.0 } else { 124.0 }
                } else if cfg.calendar_show_analog_clock {
                    84.0
                } else {
                    72.0
                };
                Self::draw_fluent_card(dc, x, *y, w, preview_h, fc);
                let text_w = if stack_preview {
                    (w - 32.0).max(60.0)
                } else {
                    (w - 200.0 - analog_reserve).max(90.0)
                };
                let text_top = if stack_preview {
                    *y + 12.0
                } else {
                    *y + (preview_h - 44.0) * 0.5
                };
                draw_text(
                    dc,
                    s.clock_preview_label,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    text_top,
                    text_w,
                    20.0,
                    fc.ink_primary,
                );
                draw_text(
                    dc,
                    &format!("{} · {}", cfg.clock_time_format, cfg.clock_date_format),
                    &engine.fonts.caption_left,
                    x + 16.0,
                    text_top + 22.0,
                    text_w,
                    18.0,
                    fc.ink_secondary,
                );
                let sample_box = if stack_preview {
                    let row2_y = *y + 62.0;
                    if cfg.calendar_show_analog_clock {
                        let dial_r = 26.0;
                        let dial_cx = x + 16.0 + dial_r;
                        let dial_cy = row2_y + 28.0;
                        draw_analog_clock(
                            dc,
                            dial_cx,
                            dial_cy,
                            dial_r,
                            &st_local,
                            cfg.show_clock_seconds,
                            pal,
                            cfg.is_dark(),
                        );
                        let bx = dial_cx + dial_r + 14.0;
                        HitRect::new(bx, row2_y + 4.0, (x + w - 16.0 - bx).max(80.0), 48.0)
                    } else {
                        HitRect::new(x + 16.0, row2_y, (w - 32.0).max(80.0), 48.0)
                    }
                } else {
                    if cfg.calendar_show_analog_clock {
                        let dial_cx = x + w - 178.0 - 38.0;
                        let dial_cy = *y + preview_h * 0.5;
                        draw_analog_clock(
                            dc,
                            dial_cx,
                            dial_cy,
                            28.0,
                            &st_local,
                            cfg.show_clock_seconds,
                            pal,
                            cfg.is_dark(),
                        );
                    }
                    HitRect::new(x + w - 178.0, *y + (preview_h - 48.0) * 0.5, 162.0, 48.0)
                };
                fill_round_rect(
                    dc,
                    sample_box.x,
                    sample_box.y,
                    sample_box.w,
                    sample_box.h,
                    6.0,
                    fc.ctrl_bg,
                );
                stroke_round_rect(
                    dc,
                    sample_box.x + 0.5,
                    sample_box.y + 0.5,
                    sample_box.w - 1.0,
                    sample_box.h - 1.0,
                    6.0,
                    1.0,
                    fc.ctrl_border,
                );
                if !cfg.clock_show_date || live_d.is_empty() {
                    draw_text(
                        dc,
                        &live_t,
                        &engine.fonts.body_bold_center,
                        sample_box.x + 6.0,
                        sample_box.y,
                        sample_box.w - 12.0,
                        sample_box.h,
                        fc.ink_primary,
                    );
                } else if cfg.clock_single_line {
                    draw_text(
                        dc,
                        &format!("{live_t}  {live_d}"),
                        &engine.fonts.body_bold_center,
                        sample_box.x + 6.0,
                        sample_box.y,
                        sample_box.w - 12.0,
                        sample_box.h,
                        fc.ink_primary,
                    );
                } else {
                    draw_text(
                        dc,
                        &live_t,
                        &engine.fonts.body_bold_center,
                        sample_box.x + 6.0,
                        sample_box.y + 5.0,
                        sample_box.w - 12.0,
                        20.0,
                        fc.ink_primary,
                    );
                    draw_text(
                        dc,
                        &live_d,
                        &engine.fonts.caption_center,
                        sample_box.x + 6.0,
                        sample_box.y + 26.0,
                        sample_box.w - 12.0,
                        16.0,
                        fc.ink_secondary,
                    );
                }
                *y += preview_h + 10.0;

                let mut time_opts: Vec<(&str, bool, SettingAct)> = vec![
                    (
                        "HH:mm",
                        cfg.clock_time_format == "HH:mm",
                        SettingAct::ClockTimeFmt("HH:mm".to_string()),
                    ),
                    (
                        "HH:mm:ss",
                        cfg.clock_time_format == "HH:mm:ss",
                        SettingAct::ClockTimeFmt("HH:mm:ss".to_string()),
                    ),
                    (
                        "h:mm tt",
                        cfg.clock_time_format == "h:mm tt",
                        SettingAct::ClockTimeFmt("h:mm tt".to_string()),
                    ),
                ];
                if !time_opts.iter().any(|(_, sel, _)| *sel) && !cfg.clock_time_format.is_empty() {
                    let custom = cfg.clock_time_format.as_str();
                    time_opts.push((custom, true, SettingAct::ClockTimeFmt(custom.to_string())));
                }
                Self::draw_card_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E823}",
                    s.sec_clock_time_fmt,
                    ComboId::ClockTimeFmt,
                    &time_opts,
                );
                let df3 = if lang == Lang::ZhCn {
                    "M月d日 周E"
                } else {
                    "ddd, MMM d"
                };
                let alt_df3 = if lang == Lang::ZhCn { "ddd, MMM d" } else { "M月d日 周E" };
                let mut date_opts: Vec<(&str, bool, SettingAct)> = vec![
                    (
                        "yyyy/MM/dd",
                        cfg.clock_date_format == "yyyy/MM/dd",
                        SettingAct::ClockDateFmt("yyyy/MM/dd".to_string()),
                    ),
                    (
                        df3,
                        cfg.clock_date_format == df3 || cfg.clock_date_format == alt_df3,
                        SettingAct::ClockDateFmt(df3.to_string()),
                    ),
                    (
                        "MM-dd",
                        cfg.clock_date_format == "MM-dd",
                        SettingAct::ClockDateFmt("MM-dd".to_string()),
                    ),
                ];
                if !date_opts.iter().any(|(_, sel, _)| *sel) && !cfg.clock_date_format.is_empty() {
                    let custom = cfg.clock_date_format.as_str();
                    date_opts.push((custom, true, SettingAct::ClockDateFmt(custom.to_string())));
                }
                Self::draw_card_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E787}",
                    s.sec_clock_date_fmt,
                    ComboId::ClockDateFmt,
                    &date_opts,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E787}",
                    s.sec_clock_show_date,
                    if lang == Lang::ZhCn {
                        "在任务栏时钟下方或旁边显示当前日期"
                    } else {
                        "Display date alongside or beneath the taskbar time"
                    },
                    cfg.clock_show_date,
                    SettingAct::ToggleClockShowDate,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E8FD}",
                    s.sec_clock_single_line,
                    if lang == Lang::ZhCn {
                        "将时间和日期合并显示在同一行，节省纵向空间"
                    } else {
                        "Display time and date on a single compact line"
                    },
                    cfg.clock_single_line,
                    SettingAct::ToggleClockSingleLine,
                );

                *y += 8.0;
                draw_text(
                    dc,
                    s.grp_calendar_display,
                    &engine.fonts.body_bold_left,
                    x,
                    *y,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;

                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E740}",
                    s.sec_calendar_layout,
                    &[
                        (
                            s.cal_layout_compact,
                            cfg.calendar_panel_layout == CalendarPanelLayout::Compact,
                            SettingAct::CalendarPanelLayoutMode(CalendarPanelLayout::Compact),
                        ),
                        (
                            s.cal_layout_standard,
                            cfg.calendar_panel_layout == CalendarPanelLayout::Standard,
                            SettingAct::CalendarPanelLayoutMode(CalendarPanelLayout::Standard),
                        ),
                        (
                            s.cal_layout_expanded,
                            cfg.calendar_panel_layout == CalendarPanelLayout::Expanded,
                            SettingAct::CalendarPanelLayoutMode(CalendarPanelLayout::Expanded),
                        ),
                    ],
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E823}",
                    s.sec_calendar_show_clock_header,
                    if lang == Lang::ZhCn {
                        "在日历弹窗顶部展示大号实时数字时钟"
                    } else {
                        "Show the large digital clock header above the calendar"
                    },
                    cfg.calendar_show_clock_header,
                    SettingAct::ToggleCalendarClockHeader,
                );

                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E916}",
                    s.sec_cal_analog_clock,
                    s.desc_cal_analog_clock,
                    cfg.calendar_show_analog_clock,
                    SettingAct::ToggleCalendarAnalogClock,
                );

                let wk_order: [u8; 7] = [1, 0, 6, 2, 3, 4, 5];
                let wk_opts: Vec<(&str, bool, SettingAct)> = wk_order
                    .into_iter()
                    .map(|d| {
                        (
                            s.weekdays_full[d as usize],
                            cfg.calendar_week_start % 7 == d,
                            SettingAct::CalendarWeekStart(d),
                        )
                    })
                    .collect();
                Self::draw_card_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E8BF}",
                    s.sec_cal_week_start,
                    ComboId::CalendarWeekStart,
                    &wk_opts,
                );

                let month_mode_opts = [
                    (
                        s.cal_mode_full_week,
                        cfg.calendar_month_mode == CalendarMonthMode::FullWeek,
                        SettingAct::CalendarMonthMode(CalendarMonthMode::FullWeek),
                    ),
                    (
                        s.cal_mode_month_only,
                        cfg.calendar_month_mode == CalendarMonthMode::MonthOnly,
                        SettingAct::CalendarMonthMode(CalendarMonthMode::MonthOnly),
                    ),
                    (
                        s.cal_mode_align_day1,
                        cfg.calendar_month_mode == CalendarMonthMode::AlignDayOne,
                        SettingAct::CalendarMonthMode(CalendarMonthMode::AlignDayOne),
                    ),
                ];
                Self::draw_card_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E787}",
                    s.sec_cal_month_mode,
                    ComboId::CalendarMonthMode,
                    &month_mode_opts,
                );

                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E8FD}",
                    s.sec_cal_week_numbers,
                    s.desc_cal_week_numbers,
                    cfg.calendar_show_week_numbers,
                    SettingAct::ToggleCalendarWeekNumbers,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E734}",
                    s.sec_cal_highlight_weekends,
                    s.desc_cal_highlight_weekends,
                    cfg.calendar_highlight_weekends,
                    SettingAct::ToggleCalendarHighlightWeekends,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E7C1}",
                    s.sec_cal_show_holidays,
                    s.desc_cal_show_holidays,
                    cfg.calendar_show_holidays,
                    SettingAct::ToggleCalendarHolidays,
                );
                if lang == Lang::ZhCn {
                    Self::draw_card_toggle(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        "\u{E8A1}",
                        s.sec_cal_show_lunar,
                        s.desc_cal_show_lunar,
                        cfg.calendar_show_lunar,
                        SettingAct::ToggleCalendarLunar,
                    );
                }
            }

            SettingsTab::Monitor => {
                // 1. Master Enable Card + Live Status Summary
                let bar_h = cfg.bar_height as f32;
                let cap_h = bar_h.clamp(38.0, 48.0);
                let cap_w = compute_monitor_width(cfg, cap_h, lang);
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E9D9}",
                    s.mon_enable,
                    s.desc_mon_enable,
                    cfg.show_sys_monitor,
                    SettingAct::ToggleSysMonitor,
                );

                // 2. Four Visual Style Preview Cards (Argus-style 2x2 or 4-across)
                let preview_sys = preview_sample_state(&live_sys);
                let preview_dark = cfg.is_dark();
                let styles = [
                    (SysMonitorLayout::Labels, s.mon_layout_labels),
                    (SysMonitorLayout::Curves, s.mon_layout_curves),
                    (SysMonitorLayout::Capsules, s.mon_layout_capsules),
                    (SysMonitorLayout::Figures, s.mon_layout_figures),
                ];
                let cols_n = if w >= 660.0 { 4 } else { 2 };
                let rows_n = if cols_n == 4 { 1 } else { 2 };
                let s_gap = 8.0f32;
                let style_card_w = ((w - 28.0 - s_gap * (cols_n - 1) as f32) / cols_n as f32).max(110.0);
                let style_card_h = 72.0f32;
                let styles_box_h = 56.0 + rows_n as f32 * style_card_h + (rows_n - 1) as f32 * s_gap + 12.0;
                Self::draw_fluent_card(dc, x, *y, w, styles_box_h, fc);
                draw_text(
                    dc,
                    s.mon_layout,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0).max(80.0),
                    20.0,
                    fc.ink_primary,
                );
                let strip_info = if lang == Lang::ZhCn {
                    format!(
                        "当前已选 {} 项 · 任务栏实宽 {} px · 点击卡片切换并实时预览",
                        cfg.sys_monitor_metrics.len(),
                        cap_w.round() as i32
                    )
                } else {
                    format!(
                        "{} active · Taskbar width {} px · Click any style card to preview & switch",
                        cfg.sys_monitor_metrics.len(),
                        cap_w.round() as i32
                    )
                };
                draw_text(
                    dc,
                    &strip_info,
                    &engine.fonts.caption_left,
                    x + 16.0,
                    *y + 33.0,
                    (w - 32.0).max(80.0),
                    16.0,
                    fc.ink_secondary,
                );

                let mut preview_cfg = cfg.clone();
                if preview_cfg.sys_monitor_metrics.is_empty() {
                    preview_cfg.sys_monitor_metrics = crate::config::default_sys_monitor_metrics();
                } else if cols_n == 2 && preview_cfg.sys_monitor_metrics.len() > 3 {
                    preview_cfg.sys_monitor_metrics.truncate(3);
                }

                let grid_y = *y + 54.0;
                let strip_bg = if preview_dark {
                    Rgba::new(22, 24, 30, 0.92)
                } else {
                    Rgba::new(236, 240, 246, 0.95)
                };
                for (i, (st_kind, st_name)) in styles.iter().enumerate() {
                    let c_idx = i % cols_n;
                    let r_idx = i / cols_n;
                    let sx = x + 14.0 + c_idx as f32 * (style_card_w + s_gap);
                    let sy = grid_y + r_idx as f32 * (style_card_h + s_gap);
                    let rr = HitRect::new(sx, sy, style_card_w, style_card_h);
                    let vis_st = Self::item_state(hits.len(), hovered, pressed, false);
                    let is_on = cfg.sys_monitor_layout == *st_kind;

                    let card_bg = if is_on {
                        fc.accent.with_alpha(if vis_st == ControlVisualState::Pressed { 0.16 } else { 0.10 })
                    } else if vis_st == ControlVisualState::Pressed {
                        fc.card_hover
                    } else if vis_st == ControlVisualState::Hover {
                        fc.ctrl_bg
                    } else {
                        fc.card_bg
                    };
                    let card_border = if is_on {
                        fc.accent
                    } else if vis_st == ControlVisualState::Hover {
                        fc.ctrl_border
                    } else {
                        fc.ctrl_border.with_alpha((fc.ctrl_border.a * 0.75).max(0.05))
                    };
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 7.0, card_bg);
                    stroke_round_rect(
                        dc,
                        rr.x + 0.5,
                        rr.y + 0.5,
                        rr.w - 1.0,
                        rr.h - 1.0,
                        7.0,
                        if is_on { 1.5 } else { 1.0 },
                        card_border,
                    );

                    // Fitted miniature live taskbar preview inside each style card
                    let pv_x = sx + 6.0;
                    let pv_y = sy + 5.0;
                    let pv_w = (style_card_w - 12.0).max(40.0);
                    let pv_h = 40.0;
                    let pv_border = if preview_dark {
                        Rgba::new(255, 255, 255, 0.06)
                    } else {
                        Rgba::new(0, 0, 0, 0.05)
                    };
                    fill_round_rect(dc, pv_x, pv_y, pv_w, pv_h, 5.0, strip_bg);
                    stroke_round_rect(
                        dc,
                        pv_x + 0.5,
                        pv_y + 0.5,
                        pv_w - 1.0,
                        pv_h - 1.0,
                        5.0,
                        1.0,
                        pv_border,
                    );
                    preview_cfg.sys_monitor_layout = *st_kind;
                    draw_monitor_strip_fitted(
                        dc,
                        engine,
                        &preview_cfg,
                        &preview_sys,
                        lang,
                        pv_x,
                        pv_y,
                        pv_w,
                        pv_h,
                        preview_dark,
                    );

                    // Bottom label + radio indicator
                    let bot_y = sy + style_card_h - 21.0;
                    let dot_x = sx + 14.0;
                    let dot_y = bot_y + 8.0;
                    if is_on {
                        fill_circle(dc, dot_x, dot_y, 4.8, fc.accent);
                        fill_circle(dc, dot_x, dot_y, 2.0, pal.accent_text);
                    } else {
                        stroke_circle(
                            dc,
                            dot_x,
                            dot_y,
                            4.5,
                            1.25,
                            fc.ink_secondary.with_alpha(0.42),
                        );
                    }
                    draw_text(
                        dc,
                        st_name,
                        if is_on { &engine.fonts.caption_bold_left } else { &engine.fonts.caption_left },
                        sx + 24.0,
                        bot_y,
                        style_card_w - 30.0,
                        18.0,
                        if is_on { fc.ink_primary } else { fc.ink_secondary },
                    );
                    Self::push_named_hit(hits, clip, rr, SettingAct::MonitorLayout(*st_kind), st_name, Role::Toggle(is_on));
                }
                *y += styles_box_h + 10.0;

                // 3. Compact 6-Device Group × Clickable Metric Chip Matrix (drag left handle to reorder groups)
                let groups = ordered_ui_groups(&cfg.sys_monitor_metrics);
                let group_cnt = groups.len();
                let row_h = 68.0f32;
                let row_pitch = 74.0f32;
                let card_h = 62.0 + group_cnt as f32 * row_pitch + 4.0;
                Self::draw_fluent_card(dc, x, *y, w, card_h, fc);
                draw_text(
                    dc,
                    s.mon_metrics_title,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0).max(40.0),
                    20.0,
                    fc.ink_primary,
                );
                let matrix_desc = if lang == Lang::ZhCn {
                    "同设备指标自动归组展示：右侧直接点选芯片开关，拖动左侧抓手调整设备大类顺序"
                } else {
                    "Same-device metrics stay grouped: click chips to toggle, drag left grips to reorder groups"
                };
                draw_text(
                    dc,
                    matrix_desc,
                    &engine.fonts.caption_left,
                    x + 16.0,
                    *y + 33.0,
                    (w - 32.0).max(40.0),
                    16.0,
                    fc.ink_secondary,
                );

                let list_top_y = *y + 56.0;
                let row_x = x + 14.0;
                let row_w = (w - 28.0).max(160.0);
                *reorder_list_meta = Some(ReorderListMeta {
                    kind: ReorderListKind::MonitorMetrics,
                    list_top_y,
                    row_h,
                    row_pitch,
                    row_x,
                    row_w,
                    count: group_cnt,
                });
                let mcols = MonitorColors::for_backdrop(cfg.is_dark(), true);

                let draw_group_row = |hits: &mut Vec<HitItem>,
                                      idx: usize,
                                      grp: crate::taskbar::monitor::MonitorUiGroup,
                                      rr: HitRect,
                                      is_dragged: bool,
                                      suppress_hits: bool| {
                    let grp_metrics = grp.metrics();
                    let any_on = grp_metrics.iter().any(|m| cfg.sys_monitor_metrics.contains(m));
                    let tone_col = mcols.tone_rgb(grp.tone());
                    let row_bg = if is_dragged {
                        fc.card_hover
                    } else if any_on {
                        fc.ctrl_bg
                    } else {
                        fc.card_bg
                    };
                    let row_border = if is_dragged {
                        fc.accent
                    } else {
                        fc.ctrl_border
                    };
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 7.0, row_bg);
                    stroke_round_rect(
                        dc,
                        rr.x + 0.5,
                        rr.y + 0.5,
                        rr.w - 1.0,
                        rr.h - 1.0,
                        7.0,
                        if is_dragged { 1.5 } else { 1.0 },
                        row_border,
                    );

                    // Left Drag Grip for the device group
                    let r_grip = HitRect::new(rr.x + 2.0, rr.y, 24.0, rr.h);
                    let grip_st = if suppress_hits {
                        ControlVisualState::Rest
                    } else {
                        Self::item_state(hits.len(), hovered, pressed, false)
                    };
                    let grip_col = if is_dragged {
                        fc.accent
                    } else if grip_st != ControlVisualState::Rest {
                        fc.ink_primary
                    } else {
                        fc.ink_secondary.with_alpha(0.55)
                    };
                    draw_drag_grip(dc, rr.x + 14.0, rr.y + rr.h * 0.5, grip_col);
                    if !suppress_hits {
                        Self::push_scroll_hit(
                            hits,
                            clip,
                            r_grip,
                            SettingAct::DragReorder(ReorderListKind::MonitorMetrics, idx),
                            false,
                        );
                    }

                    // Device Name + Subtitle Column
                    let name_col_w: f32 = if rr.w >= 480.0 { 136.0 } else { 98.0 };
                    let title_x = rr.x + 30.0;
                    fill_circle(dc, title_x + 4.0, rr.y + 24.0, 4.0, tone_col);
                    draw_text(
                        dc,
                        ui_group_title(grp, lang),
                        &engine.fonts.body_bold_left,
                        title_x + 13.0,
                        rr.y + 14.0,
                        (name_col_w - 16.0).max(40.0),
                        20.0,
                        fc.ink_primary,
                    );
                    let sub = ui_group_subtitle(grp, &live_sys, lang);
                    if !sub.is_empty() {
                        draw_text(
                            dc,
                            &sub,
                            &engine.fonts.caption_left,
                            title_x + 13.0,
                            rr.y + 35.0,
                            (name_col_w - 16.0).max(40.0),
                            16.0,
                            fc.ink_secondary,
                        );
                    }

                    // Right 3-Column Clickable Metric Chips Grid
                    let chips_x = rr.x + 28.0 + name_col_w;
                    let chips_avail_w = (rr.x + rr.w - 10.0 - chips_x).max(120.0);
                    let chip_cols = 3usize;
                    let c_gap = 6.0f32;
                    let chip_w = ((chips_avail_w - c_gap * (chip_cols - 1) as f32) / chip_cols as f32).max(52.0);
                    let chip_h = 26.0f32;
                    let chip_rows = (grp_metrics.len() + chip_cols - 1) / chip_cols;
                    let grid_total_h = chip_rows as f32 * chip_h + chip_rows.saturating_sub(1) as f32 * 5.0;
                    let grid_top_y = rr.y + (rr.h - grid_total_h) * 0.5;

                    for (mi, &mk) in grp_metrics.iter().enumerate() {
                        let mc = mi % chip_cols;
                        let mr = mi / chip_cols;
                        let cx = chips_x + mc as f32 * (chip_w + c_gap);
                        let cy = grid_top_y + mr as f32 * (chip_h + 5.0);
                        let cr = HitRect::new(cx, cy, chip_w, chip_h);
                        let on = cfg.sys_monitor_metrics.contains(&mk);
                        let vis_c = if suppress_hits {
                            ControlVisualState::Rest
                        } else {
                            Self::item_state(hits.len(), hovered, pressed, false)
                        };
                        let c_bg = if on {
                            tone_col.with_alpha(if vis_c == ControlVisualState::Pressed {
                                0.28
                            } else if vis_c == ControlVisualState::Hover {
                                0.23
                            } else {
                                0.16
                            })
                        } else if vis_c == ControlVisualState::Pressed {
                            fc.card_hover
                        } else if vis_c == ControlVisualState::Hover {
                            fc.ctrl_bg
                        } else {
                            fc.card_bg
                        };
                        let c_border = if on {
                            tone_col.with_alpha(0.80)
                        } else if vis_c == ControlVisualState::Hover {
                            fc.ctrl_border
                        } else {
                            fc.ctrl_border.with_alpha(0.55)
                        };
                        fill_round_rect(dc, cr.x, cr.y, cr.w, cr.h, 5.5, c_bg);
                        stroke_round_rect(
                            dc,
                            cr.x + 0.5,
                            cr.y + 0.5,
                            cr.w - 1.0,
                            cr.h - 1.0,
                            5.5,
                            1.0,
                            c_border,
                        );
                        // Small check dot on left
                        let chk_x = cr.x + 9.0;
                        let chk_y = cr.y + cr.h * 0.5;
                        if on {
                            fill_circle(dc, chk_x, chk_y, 3.5, tone_col);
                        } else {
                            fill_circle(dc, chk_x, chk_y, 3.0, fc.ink_secondary.with_alpha(0.28));
                        }
                        let live_v = metric_live_short(mk, &live_sys, cfg, lang);
                        let show_val = chip_w >= 88.0 && live_v != "—" && grp_metrics.len() > 1;
                        let lbl_w = if show_val {
                            (chip_w - 52.0).max(24.0)
                        } else {
                            (chip_w - 22.0).max(24.0)
                        };
                        draw_text(
                            dc,
                            metric_chip_label(mk, lang),
                            if on { &engine.fonts.caption_bold_left } else { &engine.fonts.caption_left },
                            cr.x + 17.0,
                            cr.y,
                            lbl_w,
                            cr.h,
                            if on { fc.ink_primary } else { fc.ink_secondary },
                        );
                        if show_val {
                            draw_text(
                                dc,
                                &live_v,
                                &engine.fonts.caption,
                                cr.x + chip_w - 46.0,
                                cr.y,
                                40.0,
                                cr.h,
                                if on { tone_col } else { fc.ink_secondary.with_alpha(0.65) },
                            );
                        }
                        if !suppress_hits {
                            Self::push_named_hit(hits,clip,cr,SettingAct::ToggleMonitorMetric(mk),metric_chip_label(mk, lang),Role::Toggle(on));
                        }
                    }
                };

                let active_drag = reorder_drag.filter(|d| {
                    d.kind == ReorderListKind::MonitorMetrics
                        && d.from_idx < group_cnt
                        && d.count == group_cnt
                });
                if let Some(drag) = active_drag {
                    let slot_y = list_top_y + drag.target_idx as f32 * row_pitch;
                    fill_round_rect(
                        dc,
                        row_x,
                        slot_y,
                        row_w,
                        row_h,
                        7.0,
                        fc.accent.with_alpha(0.08),
                    );
                    stroke_round_rect(
                        dc,
                        row_x + 0.75,
                        slot_y + 0.75,
                        row_w - 1.5,
                        row_h - 1.5,
                        7.0,
                        1.5,
                        fc.accent.with_alpha(0.55),
                    );
                    for (idx, &grp) in groups.iter().enumerate() {
                        if idx == drag.from_idx {
                            continue;
                        }
                        let visual_idx = Self::reorder_visual_slot(idx, drag.from_idx, drag.target_idx);
                        let ry = list_top_y + visual_idx as f32 * row_pitch;
                        draw_group_row(hits, idx, grp, HitRect::new(row_x, ry, row_w, row_h), false, true);
                    }
                    let grp = groups[drag.from_idx];
                    let max_drag_y = list_top_y + (group_cnt.saturating_sub(1) as f32) * row_pitch + 8.0;
                    let drag_y = (drag.cursor_y - drag.grab_offset_y).clamp(list_top_y - 8.0, max_drag_y);
                    draw_group_row(
                        hits,
                        drag.from_idx,
                        grp,
                        HitRect::new(row_x, drag_y, row_w, row_h),
                        true,
                        true,
                    );
                } else {
                    for (idx, &grp) in groups.iter().enumerate() {
                        let ry = list_top_y + idx as f32 * row_pitch;
                        draw_group_row(hits, idx, grp, HitRect::new(row_x, ry, row_w, row_h), false, false);
                    }
                }
                *y += card_h + 10.0;

                // 4. Colors, High-Load Amber Alert, Network Units, Interval & Scope
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E790}",
                    s.mon_colored,
                    s.desc_mon_colored,
                    cfg.sys_monitor_colored,
                    SettingAct::ToggleMonitorColored,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E7BA}",
                    s.mon_high_alert,
                    s.desc_mon_high_alert,
                    cfg.sys_monitor_high_alert,
                    SettingAct::ToggleMonitorHighAlert,
                );
                if cfg.sys_monitor_high_alert {
                    Self::draw_card_seg(
                        hits,
                        clip,
                        engine,
                        dc,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        "\u{EC49}",
                        s.mon_high_threshold,
                        &[
                            (
                                "70%",
                                cfg.sys_monitor_high_threshold == 70,
                                SettingAct::SetMonitorHighThreshold(70),
                            ),
                            (
                                "80%",
                                cfg.sys_monitor_high_threshold == 80,
                                SettingAct::SetMonitorHighThreshold(80),
                            ),
                            (
                                "90%",
                                cfg.sys_monitor_high_threshold == 90,
                                SettingAct::SetMonitorHighThreshold(90),
                            ),
                        ],
                    );
                }
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E968}",
                    s.mon_net_unit,
                    &[
                        (
                            s.mon_net_bytes,
                            !cfg.sys_monitor_net_bits,
                            SettingAct::SetMonitorNetBits(false),
                        ),
                        (
                            s.mon_net_bits,
                            cfg.sys_monitor_net_bits,
                            SettingAct::SetMonitorNetBits(true),
                        ),
                    ],
                );
                Self::draw_card_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E916}",
                    s.mon_interval,
                    ComboId::MonitorInterval,
                    &[
                        ("500 ms", cfg.sys_monitor_interval_ms == 500, SettingAct::MonitorInterval(500)),
                        ("1000 ms", cfg.sys_monitor_interval_ms == 1000, SettingAct::MonitorInterval(1000)),
                        ("2000 ms", cfg.sys_monitor_interval_ms == 2000, SettingAct::MonitorInterval(2000)),
                        ("3000 ms", cfg.sys_monitor_interval_ms == 3000, SettingAct::MonitorInterval(3000)),
                        ("5000 ms", cfg.sys_monitor_interval_ms == 5000, SettingAct::MonitorInterval(5000)),
                    ],
                );
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E7F4}",
                    s.mon_scope,
                    &[
                        (
                            s.comp_scope_primary,
                            cfg.sys_monitor_scope == ComponentScope::PrimaryOnly,
                            SettingAct::SysMonitorScope(ComponentScope::PrimaryOnly),
                        ),
                        (
                            s.comp_scope_secondary,
                            cfg.sys_monitor_scope == ComponentScope::SecondaryOnly,
                            SettingAct::SysMonitorScope(ComponentScope::SecondaryOnly),
                        ),
                        (
                            s.comp_scope_all,
                            cfg.sys_monitor_scope == ComponentScope::All,
                            SettingAct::SysMonitorScope(ComponentScope::All),
                        ),
                    ],
                );
            }

            SettingsTab::Ime => {
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E775}",
                    s.comp_ime,
                    s.desc_comp_ime,
                    cfg.show_bar_ime,
                    SettingAct::ToggleBarIme,
                );

                // Installed IME Management Card
                let enabled_cnt = ime_profiles.iter().filter(|p| p.enabled).count();
                let total_cnt = ime_profiles.len();
                let default_name = ime_profiles
                    .iter()
                    .find(|p| p.is_default)
                    .map(|p| p.description.as_str());
                let summary = if lang == Lang::ZhCn {
                    match default_name {
                        Some(dn) => format!(
                            "已启用 {enabled_cnt} / 共 {total_cnt} 项 · 默认: {dn} · 拖动左侧抓手调整顺序"
                        ),
                        None => format!(
                            "已启用 {enabled_cnt} / 共 {total_cnt} 项 · 默认: 跟随系统语言列表 · 拖动左侧抓手调整顺序"
                        ),
                    }
                } else {
                    match default_name {
                        Some(dn) => format!(
                            "{enabled_cnt} enabled / {total_cnt} total · Default: {dn} · Drag handle to reorder"
                        ),
                        None => format!(
                            "{enabled_cnt} enabled / {total_cnt} total · Default: Language list · Drag handle to reorder"
                        ),
                    }
                };
                let zh_ui = lang == Lang::ZhCn;
                let feedback_h = if ime_feedback.is_some() { 34.0 } else { 0.0 };
                let wrap_row = w < 560.0;
                let row_h = if wrap_row { 86.0 } else { 58.0 };
                let row_pitch = row_h + 6.0;
                let rows_h = if ime_profiles.is_empty() {
                    44.0
                } else {
                    ime_profiles.len() as f32 * row_pitch
                };
                let stack_links = w < 380.0;
                let links_h = if stack_links { 78.0 } else { 42.0 };
                let card_h = 56.0 + feedback_h + rows_h + links_h + 14.0;
                Self::draw_fluent_card(dc, x, *y, w, card_h, fc);

                let ref_w = 88.0f32;
                draw_text(
                    dc,
                    s.sec_ime_installed,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0 - ref_w - 12.0).max(80.0),
                    20.0,
                    fc.ink_primary,
                );
                draw_text(
                    dc,
                    &summary,
                    &engine.fonts.caption_left,
                    x + 16.0,
                    *y + 33.0,
                    (w - 32.0 - ref_w - 12.0).max(80.0),
                    16.0,
                    fc.ink_secondary,
                );
                let r_ref = HitRect::new(x + w - 16.0 - ref_w, *y + 14.0, ref_w, 30.0);
                let st_ref = Self::item_state(hits.len(), hovered, pressed, false);
                Self::draw_fluent_btn(dc, r_ref, 4.0, fc, st_ref);
                draw_text(
                    dc,
                    s.btn_refresh_ime,
                    &engine.fonts.caption_bold_center,
                    r_ref.x,
                    r_ref.y,
                    r_ref.w,
                    r_ref.h,
                    fc.accent,
                );
                Self::push_scroll_hit(hits, clip, r_ref, SettingAct::RefreshImeProfiles, false);

                let mut iy = *y + 56.0;
                if let Some((msg, is_err)) = ime_feedback {
                    let banner_bg = if *is_err {
                        fc.danger.with_alpha(0.14)
                    } else {
                        fc.accent.with_alpha(0.12)
                    };
                    let banner_fg = if *is_err { fc.danger } else { fc.accent };
                    fill_round_rect(dc, x + 16.0, iy, w - 32.0, 26.0, 4.0, banner_bg);
                    draw_text(
                        dc,
                        msg,
                        &engine.fonts.caption_left,
                        x + 24.0,
                        iy,
                        (w - 48.0).max(40.0),
                        26.0,
                        banner_fg,
                    );
                    iy += feedback_h;
                }

                if ime_profiles.is_empty() {
                    draw_text(
                        dc,
                        if zh_ui { "未检测到系统输入法" } else { "No input methods found" },
                        &engine.fonts.caption_center,
                        x + 16.0,
                        iy + 6.0,
                        w - 32.0,
                        32.0,
                        fc.ink_secondary,
                    );
                    iy += 44.0;
                } else {
                    let list_top_y = iy;
                    let row_x = x + 14.0;
                    let row_w = (w - 28.0).max(120.0);
                    let has_grips = enabled_cnt > 1;
                    if has_grips {
                        *reorder_list_meta = Some(ReorderListMeta {
                            kind: ReorderListKind::Ime,
                            list_top_y,
                            row_h,
                            row_pitch,
                            row_x,
                            row_w,
                            count: enabled_cnt,
                        });
                    }

                    let mut draw_ime_row = |hits: &mut Vec<HitItem>,
                                            idx: usize,
                                            prof: &ImeProfileInfo,
                                            rr: HitRect,
                                            is_dragged: bool,
                                            suppress_hits: bool| {
                        let row_bg = if is_dragged {
                            fc.card_hover
                        } else if prof.is_active {
                            fc.card_active
                        } else {
                            fc.ctrl_bg
                        };
                        let row_border = if is_dragged {
                            fc.accent
                        } else if prof.is_active {
                            fc.accent.with_alpha(0.55)
                        } else {
                            fc.ctrl_border
                        };
                        fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 6.0, row_bg);
                        stroke_round_rect(
                            dc,
                            rr.x + 0.5,
                            rr.y + 0.5,
                            rr.w - 1.0,
                            rr.h - 1.0,
                            6.0,
                            if is_dragged { 1.5 } else { 1.0 },
                            row_border,
                        );

                        if has_grips && prof.enabled {
                            let r_grip = HitRect::new(rr.x + 2.0, rr.y, 26.0, rr.h);
                            let grip_st = if suppress_hits {
                                ControlVisualState::Rest
                            } else {
                                Self::item_state(hits.len(), hovered, pressed, false)
                            };
                            let grip_col = if is_dragged {
                                fc.accent
                            } else if grip_st != ControlVisualState::Rest {
                                fc.ink_primary
                            } else {
                                fc.ink_secondary.with_alpha(0.55)
                            };
                            draw_drag_grip(dc, rr.x + 15.0, rr.y + rr.h * 0.5, grip_col);
                            if !suppress_hits {
                                Self::push_scroll_hit(
                                    hits,
                                    clip,
                                    r_grip,
                                    SettingAct::DragReorder(ReorderListKind::Ime, idx),
                                    false,
                                );
                            }
                        }

                        let ix = rr.x + if has_grips { 30.0 } else { 12.0 };
                        let iy_ic = rr.y + 12.0;
                        fill_round_rect(dc, ix, iy_ic, 32.0, 32.0, 6.0, pal.pill_bg);
                        if let Some(bmp) = ime_icons.get(dc, &prof.icon_file, prof.icon_index) {
                            draw_bitmap(
                                dc,
                                &bmp,
                                D2D_RECT_F {
                                    left: ix + 5.0,
                                    top: iy_ic + 5.0,
                                    right: ix + 27.0,
                                    bottom: iy_ic + 27.0,
                                },
                            );
                        } else {
                            draw_text(
                                dc,
                                ime_lang_badge(prof.lang_id),
                                &engine.fonts.body_bold_center,
                                ix,
                                iy_ic,
                                32.0,
                                32.0,
                                if prof.is_active { fc.accent } else { fc.ink_primary },
                            );
                        }

                        let is_tip = prof.dw_profile_type == 1;
                        let def_btn_w = if zh_ui { 78.0 } else { 86.0 };
                        let ctrl_w = if prof.enabled { def_btn_w + 136.0 } else { 58.0 };
                        let text_x = ix + 42.0;
                        let left_used = (text_x - rr.x) + 8.0;
                        let text_w = if wrap_row {
                            (rr.w - left_used).max(60.0)
                        } else {
                            (rr.w - left_used - ctrl_w).max(60.0)
                        };
                        let badge_w = if prof.is_default {
                            if zh_ui { 38.0 } else { 52.0 }
                        } else {
                            0.0
                        };
                        let title_raw_w = if prof.is_default {
                            engine.measure_text_width(
                                &prof.description,
                                &engine.fonts.body_bold_left,
                                text_w,
                                20.0,
                            )
                        } else {
                            0.0
                        };
                        let inline_badge = prof.is_default && title_raw_w + 8.0 + badge_w <= text_w;
                        let title_draw_w = if inline_badge {
                            (title_raw_w + 4.0).min(text_w - badge_w - 6.0).max(40.0)
                        } else {
                            text_w
                        };
                        draw_text(
                            dc,
                            &prof.description,
                            &engine.fonts.body_bold_left,
                            text_x,
                            rr.y + 9.0,
                            title_draw_w,
                            20.0,
                            if prof.enabled { fc.ink_primary } else { fc.ink_secondary },
                        );
                        if inline_badge {
                            let bx = text_x + title_raw_w + 8.0;
                            let by = rr.y + 10.0;
                            fill_round_rect(
                                dc,
                                bx,
                                by,
                                badge_w,
                                18.0,
                                9.0,
                                fc.accent.with_alpha(0.16),
                            );
                            stroke_round_rect(
                                dc,
                                bx + 0.5,
                                by + 0.5,
                                badge_w - 1.0,
                                17.0,
                                9.0,
                                1.0,
                                fc.accent.with_alpha(0.45),
                            );
                            draw_text(
                                dc,
                                s.ime_default_badge,
                                &engine.fonts.caption_bold_center,
                                bx,
                                by,
                                badge_w,
                                18.0,
                                fc.accent,
                            );
                        }
                        let mut sub = ime_lang_label(prof.lang_id, zh_ui);
                        if prof.is_default && !inline_badge {
                            sub.push_str(" · ");
                            sub.push_str(s.ime_default_badge);
                        }
                        if prof.is_active {
                            sub.push_str(" · ");
                            sub.push_str(s.ime_active_now);
                        } else if !prof.enabled {
                            sub.push_str(" · ");
                            sub.push_str(s.ime_status_disabled);
                        } else if !is_tip {
                            sub.push_str(" · ");
                            sub.push_str(s.ime_status_layout);
                        }
                        draw_text(
                            dc,
                            &sub,
                            &engine.fonts.caption_left,
                            text_x,
                            rr.y + 30.0,
                            text_w,
                            16.0,
                            fc.ink_secondary,
                        );

                        let right_anchor = rr.x + rr.w - 12.0;
                        let act_y = if wrap_row { rr.y + rr.h - 34.0 } else { rr.y + (rr.h - 28.0) * 0.5 };
                        let tog_x = right_anchor - 40.0;
                        let r_tog = HitRect::new(tog_x - 4.0, act_y - 2.0, 48.0, 32.0);
                        let st_t = if suppress_hits {
                            ControlVisualState::Rest
                        } else {
                            Self::item_state(hits.len(), hovered, pressed, false)
                        };
                        let ime_prog = with_ui_anim(if prof.enabled { 1.0 } else { 0.0 }, |anim, en| {
                            anim.toggle_progress(
                                UiAnimState::hash_key(&("ime_tog", &prof.description, prof.lang_id, prof.hkl, idx)),
                                prof.enabled,
                                en,
                            )
                        });
                        draw_fluent_toggle(
                            dc,
                            tog_x,
                            act_y + 4.0,
                            ime_prog,
                            pal,
                            st_t,
                        );
                        if !suppress_hits {
                            Self::push_scroll_hit(
                                hits,
                                clip,
                                r_tog,
                                SettingAct::ToggleImeProfileEnabled(idx),
                                false,
                            );
                        }

                        let mut btn_right = tog_x - 10.0;
                        if prof.is_active {
                            let r_act = HitRect::new(btn_right - 68.0, act_y + 2.0, 68.0, 24.0);
                            fill_round_rect(dc, r_act.x, r_act.y, r_act.w, r_act.h, 12.0, fc.accent.with_alpha(0.16));
                            draw_text(
                                dc,
                                s.ime_active_now,
                                &engine.fonts.caption_bold_center,
                                r_act.x,
                                r_act.y,
                                r_act.w,
                                r_act.h,
                                fc.accent,
                            );
                            btn_right = r_act.x - 8.0;
                        } else if prof.enabled {
                            let r_sw = HitRect::new(btn_right - 68.0, act_y, 68.0, 28.0);
                            let st_s = if suppress_hits {
                                ControlVisualState::Rest
                            } else {
                                Self::item_state(hits.len(), hovered, pressed, false)
                            };
                            Self::draw_fluent_btn(dc, r_sw, 4.0, fc, st_s);
                            draw_text(
                                dc,
                                s.ime_switch_to,
                                &engine.fonts.caption_bold_center,
                                r_sw.x,
                                r_sw.y,
                                r_sw.w,
                                r_sw.h,
                                fc.accent,
                            );
                            if !suppress_hits {
                                Self::push_scroll_hit(
                                    hits,
                                    clip,
                                    r_sw,
                                    SettingAct::ActivateImeProfile(idx),
                                    false,
                                );
                            }
                            btn_right = r_sw.x - 8.0;
                        }

                        if prof.enabled {
                            let r_def = HitRect::new(btn_right - def_btn_w, act_y, def_btn_w, 28.0);
                            let st_def = if suppress_hits {
                                ControlVisualState::Rest
                            } else {
                                Self::item_state(hits.len(), hovered, pressed, false)
                            };
                            if prof.is_default {
                                let fill_a = match st_def {
                                    ControlVisualState::Pressed => 0.28,
                                    ControlVisualState::Hover => 0.22,
                                    _ => 0.16,
                                };
                                fill_round_rect(
                                    dc,
                                    r_def.x,
                                    r_def.y,
                                    r_def.w,
                                    r_def.h,
                                    4.0,
                                    fc.accent.with_alpha(fill_a),
                                );
                                stroke_round_rect(
                                    dc,
                                    r_def.x + 0.5,
                                    r_def.y + 0.5,
                                    r_def.w - 1.0,
                                    r_def.h - 1.0,
                                    4.0,
                                    1.0,
                                    fc.accent.with_alpha(0.55),
                                );
                            } else {
                                Self::draw_fluent_btn(dc, r_def, 4.0, fc, st_def);
                            }
                            let def_col = if prof.is_default || st_def != ControlVisualState::Rest {
                                fc.accent
                            } else {
                                fc.ink_secondary
                            };
                            draw_text(
                                dc,
                                if prof.is_default { "\u{E735}" } else { "\u{E734}" },
                                &engine.fonts.icon_xs,
                                r_def.x + 7.0,
                                r_def.y,
                                15.0,
                                r_def.h,
                                def_col,
                            );
                            draw_text(
                                dc,
                                if prof.is_default { s.ime_is_default } else { s.ime_set_default },
                                if prof.is_default {
                                    &engine.fonts.caption_bold_left
                                } else {
                                    &engine.fonts.caption_left
                                },
                                r_def.x + 24.0,
                                r_def.y,
                                r_def.w - 28.0,
                                r_def.h,
                                def_col,
                            );
                            if !suppress_hits {
                                Self::push_scroll_hit(
                                    hits,
                                    clip,
                                    r_def,
                                    SettingAct::ToggleImeProfileDefault(idx),
                                    false,
                                );
                            }
                        }
                    };

                    let active_drag = reorder_drag.filter(|d| {
                        d.kind == ReorderListKind::Ime
                            && has_grips
                            && d.from_idx < enabled_cnt
                            && d.count == enabled_cnt
                            && d.from_idx < ime_profiles.len()
                    });
                    if let Some(drag) = active_drag {
                        let slot_y = list_top_y + drag.target_idx as f32 * row_pitch;
                        fill_round_rect(
                            dc,
                            row_x,
                            slot_y,
                            row_w,
                            row_h,
                            6.0,
                            fc.accent.with_alpha(0.08),
                        );
                        stroke_round_rect(
                            dc,
                            row_x + 0.75,
                            slot_y + 0.75,
                            row_w - 1.5,
                            row_h - 1.5,
                            6.0,
                            1.5,
                            fc.accent.with_alpha(0.55),
                        );
                        for (idx, prof) in ime_profiles.iter().enumerate() {
                            if idx == drag.from_idx {
                                continue;
                            }
                            let visual_idx = if idx < enabled_cnt {
                                Self::reorder_visual_slot(idx, drag.from_idx, drag.target_idx)
                            } else {
                                idx
                            };
                            let ry = list_top_y + visual_idx as f32 * row_pitch;
                            draw_ime_row(hits, idx, prof, HitRect::new(row_x, ry, row_w, row_h), false, true);
                        }
                        let drag_prof = &ime_profiles[drag.from_idx];
                        let max_drag_y = list_top_y + (enabled_cnt.saturating_sub(1) as f32) * row_pitch + 10.0;
                        let drag_y = (drag.cursor_y - drag.grab_offset_y)
                            .clamp(list_top_y - 10.0, max_drag_y);
                        draw_ime_row(
                            hits,
                            drag.from_idx,
                            drag_prof,
                            HitRect::new(row_x, drag_y, row_w, row_h),
                            true,
                            true,
                        );
                    } else {
                        for (idx, prof) in ime_profiles.iter().enumerate() {
                            let ry = list_top_y + idx as f32 * row_pitch;
                            draw_ime_row(hits, idx, prof, HitRect::new(row_x, ry, row_w, row_h), false, false);
                        }
                    }
                    iy += ime_profiles.len() as f32 * row_pitch;
                }

                // Bottom system settings quick links
                let link_lbl_1 = if zh_ui { "Windows 语言与区域设置" } else { "Windows Language Settings" };
                let link_lbl_2 = if zh_ui { "高级键盘与输入设置" } else { "Advanced Keyboard Settings" };
                let (r_l1, r_l2) = if stack_links {
                    let fw = (w - 32.0).max(80.0);
                    (
                        HitRect::new(x + 16.0, iy + 4.0, fw, 32.0),
                        HitRect::new(x + 16.0, iy + 42.0, fw, 32.0),
                    )
                } else {
                    let hw = ((w - 42.0) * 0.5).max(80.0);
                    (
                        HitRect::new(x + 16.0, iy + 4.0, hw, 32.0),
                        HitRect::new(x + 16.0 + hw + 10.0, iy + 4.0, hw, 32.0),
                    )
                };
                let st_l1 = Self::item_state(hits.len(), hovered, pressed, false);
                Self::draw_fluent_btn(dc, r_l1, 4.0, fc, st_l1);
                draw_text(
                    dc,
                    link_lbl_1,
                    &engine.fonts.caption_center,
                    r_l1.x,
                    r_l1.y,
                    r_l1.w,
                    r_l1.h,
                    fc.ink_primary,
                );
                Self::push_scroll_hit(
                    hits,
                    clip,
                    r_l1,
                    SettingAct::OpenSystemUri("ms-settings:regionlanguage"),
                    false,
                );
                let st_l2 = Self::item_state(hits.len(), hovered, pressed, false);
                Self::draw_fluent_btn(dc, r_l2, 4.0, fc, st_l2);
                draw_text(
                    dc,
                    link_lbl_2,
                    &engine.fonts.caption_center,
                    r_l2.x,
                    r_l2.y,
                    r_l2.w,
                    r_l2.h,
                    fc.ink_primary,
                );
                Self::push_scroll_hit(
                    hits,
                    clip,
                    r_l2,
                    SettingAct::OpenSystemUri("ms-settings:typing"),
                    false,
                );
                *y += card_h + 10.0;
            }

            SettingsTab::Notifications => {
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{EA8F}",
                    s.comp_notifications,
                    s.desc_comp_notif,
                    cfg.show_bar_notifications,
                    SettingAct::ToggleBarNotif,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E708}",
                    s.dnd,
                    if lang == Lang::ZhCn {
                        "开启后静默收起横幅弹窗，通知铃铛显示请勿打扰标识"
                    } else {
                        "Silences toast popups and displays the DND badge on the notification bell"
                    },
                    cfg.dnd_enabled,
                    SettingAct::ToggleDndSetting,
                );
                // Inline small specimen badge showing bell + DND zzz indicator cleanly
                Self::draw_fluent_card(dc, x, *y, w, 58.0, fc);
                draw_dnd_bell_zz(engine, dc, x + 16.0, *y + 15.0, 28.0, 28.0, fc.accent, cfg.dnd_enabled);
                draw_text(
                    dc,
                    if cfg.dnd_enabled {
                        s.notif_dnd_on_tip
                    } else {
                        s.notif_dnd_off_tip
                    },
                    &engine.fonts.body,
                    x + 54.0,
                    *y,
                    w - 72.0,
                    58.0,
                    fc.ink_secondary,
                );
                *y += 68.0;

                draw_text(
                    dc,
                    s.grp_notif_badge,
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{EA8F}",
                    s.sec_notif_badge_style,
                    &[
                        (
                            s.notif_badge_count,
                            cfg.notif_badge_style == NotifBadgeStyle::Count,
                            SettingAct::NotifBadgeStyleMode(NotifBadgeStyle::Count),
                        ),
                        (
                            s.notif_badge_dot,
                            cfg.notif_badge_style == NotifBadgeStyle::Dot,
                            SettingAct::NotifBadgeStyleMode(NotifBadgeStyle::Dot),
                        ),
                        (
                            s.notif_badge_hidden,
                            cfg.notif_badge_style == NotifBadgeStyle::Hidden,
                            SettingAct::NotifBadgeStyleMode(NotifBadgeStyle::Hidden),
                        ),
                    ],
                );

                *y += 6.0;
                draw_text(
                    dc,
                    s.grp_notif_layout,
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                Self::draw_card_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_notif_panel_width,
                    &format!("{} px", cfg.notif_panel_width),
                    ((cfg.notif_panel_width - 340) as f32 / 180.0).clamp(0.0, 1.0),
                    cfg.notif_panel_width != def_cfg.notif_panel_width,
                    SettingAct::NotifPanelWidth,
                    SettingAct::ResetNotifPanelWidth,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E8FD}",
                    s.sec_notif_group_by_app,
                    if lang == Lang::ZhCn {
                        "将同一个应用的未读通知折叠聚合为一组"
                    } else {
                        "Group unread notifications from the same app together"
                    },
                    cfg.notif_group_by_app,
                    SettingAct::ToggleNotifGroupByApp,
                );
                if cfg.notif_group_by_app {
                    Self::draw_card_toggle(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        "\u{E70D}",
                        s.sec_notif_expand_groups,
                        if lang == Lang::ZhCn {
                            "打开通知中心时默认展开应用分组内全部条目"
                        } else {
                            "Show all notifications inside each app group automatically"
                        },
                        cfg.notif_expand_groups_default,
                        SettingAct::ToggleNotifExpandGroupsDefault,
                    );
                }
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{EB9F}",
                    s.sec_notif_show_images,
                    if lang == Lang::ZhCn {
                        "在通知卡片中展示应用推送的横幅大图和内嵌图片"
                    } else {
                        "Display hero and inline preview images inside notification cards"
                    },
                    cfg.notif_show_images,
                    SettingAct::ToggleNotifShowImages,
                );

                *y += 6.0;
                draw_text(
                    dc,
                    s.grp_notif_history,
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                let hist_custom_label = match cfg.notif_history_limit {
                    0 | 100 | 300 | 500 | 1000 | 2000 | 5000 => None,
                    n => Some(if lang == Lang::ZhCn {
                        format!("{n} 条（自定义）")
                    } else {
                        format!("{n} items (Custom)")
                    }),
                };
                let mut hist_opts: Vec<(&str, bool, SettingAct)> = if lang == Lang::ZhCn {
                    vec![
                        ("100 条", cfg.notif_history_limit == 100, SettingAct::NotifHistoryLimit(100)),
                        ("300 条（默认）", cfg.notif_history_limit == 300, SettingAct::NotifHistoryLimit(300)),
                        ("500 条", cfg.notif_history_limit == 500, SettingAct::NotifHistoryLimit(500)),
                        ("1000 条", cfg.notif_history_limit == 1000, SettingAct::NotifHistoryLimit(1000)),
                        ("2000 条", cfg.notif_history_limit == 2000, SettingAct::NotifHistoryLimit(2000)),
                        ("5000 条", cfg.notif_history_limit == 5000, SettingAct::NotifHistoryLimit(5000)),
                        (s.notif_history_unlimited, cfg.notif_history_limit == 0, SettingAct::NotifHistoryLimit(0)),
                    ]
                } else {
                    vec![
                        ("100 items", cfg.notif_history_limit == 100, SettingAct::NotifHistoryLimit(100)),
                        ("300 items (Default)", cfg.notif_history_limit == 300, SettingAct::NotifHistoryLimit(300)),
                        ("500 items", cfg.notif_history_limit == 500, SettingAct::NotifHistoryLimit(500)),
                        ("1000 items", cfg.notif_history_limit == 1000, SettingAct::NotifHistoryLimit(1000)),
                        ("2000 items", cfg.notif_history_limit == 2000, SettingAct::NotifHistoryLimit(2000)),
                        ("5000 items", cfg.notif_history_limit == 5000, SettingAct::NotifHistoryLimit(5000)),
                        (s.notif_history_unlimited, cfg.notif_history_limit == 0, SettingAct::NotifHistoryLimit(0)),
                    ]
                };
                if let Some(ref custom_lbl) = hist_custom_label {
                    hist_opts.push((
                        custom_lbl.as_str(),
                        true,
                        SettingAct::NotifHistoryLimit(cfg.notif_history_limit),
                    ));
                }
                Self::draw_card_combo_desc(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E81C}",
                    s.sec_notif_history_limit,
                    s.desc_notif_history_limit,
                    ComboId::NotifHistoryLimit,
                    &hist_opts,
                );
            }

            SettingsTab::Interaction => {
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "悬停预览" } else { "Hover Preview" },
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E8B9}",
                    s.sec_thumbnails,
                    if lang == Lang::ZhCn {
                        "鼠标悬停在任务栏应用图标上时显示实时窗口缩略图"
                    } else {
                        "Show live DWM window thumbnails when hovering over taskbar app icons"
                    },
                    cfg.show_thumbnails,
                    SettingAct::ToggleThumbs,
                );
                if cfg.show_thumbnails {
                    Self::draw_card_slider(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        dragging_slider,
                        x,
                        y,
                        w,
                        s.sec_thumb_delay,
                        &format!("{} ms", cfg.thumb_hover_delay_ms),
                        ((cfg.thumb_hover_delay_ms as f32 - 50.0) / 1450.0).clamp(0.0, 1.0),
                        cfg.thumb_hover_delay_ms != def_cfg.thumb_hover_delay_ms,
                        SettingAct::ThumbDelay,
                        SettingAct::ResetThumbDelay,
                    );
                    Self::draw_card_toggle(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        "\u{E890}",
                        s.sec_aero_peek,
                        if lang == Lang::ZhCn {
                            "鼠标移至缩略图卡片上时临时透视其他窗口以聚焦预览目标"
                        } else {
                            "Temporarily peek at the hovered window while resting over its thumbnail"
                        },
                        cfg.aero_peek_enabled,
                        SettingAct::ToggleAeroPeek,
                    );
                }
                *y += 8.0;
                draw_text(
                    dc,
                    if lang == Lang::ZhCn { "鼠标中键" } else { "Middle-Click" },
                    &engine.fonts.body_bold_left,
                    x,
                    *y + 2.0,
                    w,
                    22.0,
                    fc.ink_primary,
                );
                *y += 28.0;
                Self::draw_card_combo_desc(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E962}",
                    if lang == Lang::ZhCn { "任务栏应用图标中键" } else { "Taskbar icon middle-click" },
                    if lang == Lang::ZhCn {
                        "中键点击任务栏或溢出面板中的应用图标时执行的操作"
                    } else {
                        "Action when middle-clicking an app icon on the taskbar or overflow list"
                    },
                    ComboId::MiddleClickAction,
                    &[
                        (
                            if lang == Lang::ZhCn { "新建窗口实例" } else { "Launch new instance" },
                            cfg.taskbar_middle_click == MiddleClickAction::LaunchNew,
                            SettingAct::MiddleClickApp(MiddleClickAction::LaunchNew),
                        ),
                        (
                            if lang == Lang::ZhCn { "关闭活动窗口" } else { "Close active window" },
                            cfg.taskbar_middle_click == MiddleClickAction::CloseWindow,
                            SettingAct::MiddleClickApp(MiddleClickAction::CloseWindow),
                        ),
                        (
                            if lang == Lang::ZhCn { "最小化 / 还原窗口" } else { "Minimize / Restore" },
                            cfg.taskbar_middle_click == MiddleClickAction::MinimizeOrRestore,
                            SettingAct::MiddleClickApp(MiddleClickAction::MinimizeOrRestore),
                        ),
                        (
                            if lang == Lang::ZhCn { "不执行操作" } else { "Do nothing" },
                            cfg.taskbar_middle_click == MiddleClickAction::None,
                            SettingAct::MiddleClickApp(MiddleClickAction::None),
                        ),
                    ],
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E8BB}",
                    if lang == Lang::ZhCn { "中键窗口缩略图直接关闭" } else { "Middle-click thumbnail closes window" },
                    if lang == Lang::ZhCn {
                        "中键点击悬停预览缩略图卡片时直接关闭对应窗口"
                    } else {
                        "Close the target window immediately when middle-clicking its thumbnail preview"
                    },
                    cfg.middle_click_thumb_close,
                    SettingAct::ToggleMiddleClickThumbClose,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E74F}",
                    if lang == Lang::ZhCn { "中键音量胶囊切换静音" } else { "Middle-click audio capsule mutes" },
                    if lang == Lang::ZhCn {
                        "中键点击右下角音量 / 状态胶囊快速切换系统静音"
                    } else {
                        "Toggle system audio mute when middle-clicking the taskbar audio capsule"
                    },
                    cfg.middle_click_qs_mute,
                    SettingAct::ToggleMiddleClickQsMute,
                );
            }

            SettingsTab::AutoHide => {
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E740}",
                    s.sec_auto_hide,
                    s.desc_auto_hide,
                    cfg.auto_hide,
                    SettingAct::ToggleAutoHide,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E73F}",
                    s.sec_fullscreen_avoid,
                    s.desc_fullscreen_avoid,
                    cfg.fullscreen_avoidance,
                    SettingAct::ToggleFullscreenAvoid,
                );
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E765}",
                    s.sec_autohide_wake_win,
                    s.desc_autohide_wake_win,
                    cfg.auto_hide_wake_on_win_key,
                    SettingAct::ToggleAutoHideWakeOnWinKey,
                );
                Self::draw_card_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_autohide_trigger_px,
                    &format!("{} px", cfg.auto_hide_trigger_px),
                    ((cfg.auto_hide_trigger_px as f32 - 1.0) / 11.0).clamp(0.0, 1.0),
                    cfg.auto_hide_trigger_px != def_cfg.auto_hide_trigger_px,
                    SettingAct::AutoHideTriggerPx,
                    SettingAct::ResetAutoHideTriggerPx,
                );
                {
                    let gauge_h = 116.0;
                    Self::draw_fluent_card(dc, x, *y, w, gauge_h, fc);
                    let gx = x + 16.0;
                    let gw = (w - 32.0).max(80.0);
                    let top_edge = cfg.bar_edge == BarEdge::Top;
                    let trigger_px = cfg.auto_hide_trigger_px.clamp(1, 12);
                    let is_drag = dragging_slider == Some(&SettingAct::AutoHideTriggerPx);
                    let gauge_label = if lang == Lang::ZhCn {
                        format!(
                            "边缘热区纵轴标尺：{} px（{}边缘 · 纵轴 0–12 px 放大 5×；拖动时屏幕边缘同步亮线）",
                            trigger_px,
                            if top_edge { "顶部" } else { "底部" }
                        )
                    } else {
                        format!(
                            "Vertical Hotzone Ruler: {} px ({} edge · 5× vertical 0–12 px; live screen guide while dragging)",
                            trigger_px,
                            if top_edge { "Top" } else { "Bottom" }
                        )
                    };
                    draw_text(
                        dc,
                        &gauge_label,
                        &engine.fonts.caption_left,
                        gx,
                        *y + 8.0,
                        gw,
                        18.0,
                        fc.ink_secondary,
                    );

                    let plot_y = *y + 34.0;
                    let plot_h = 60.0;
                    let show_actual_pane = gw >= 360.0;
                    let side_w = if show_actual_pane {
                        (gw * 0.30).clamp(126.0, 178.0)
                    } else {
                        0.0
                    };
                    let left_w = if show_actual_pane {
                        (gw - side_w - 12.0).max(160.0)
                    } else {
                        gw
                    };
                    let well_bg = if fc.dark {
                        Rgba::new(255, 255, 255, 0.03)
                    } else {
                        Rgba::new(0, 0, 0, 0.024)
                    };
                    let bezel_col = if fc.dark {
                        Rgba::new(255, 255, 255, 0.52)
                    } else {
                        Rgba::new(24, 30, 40, 0.42)
                    };

                    // Left: 5x vertical cross-section ruler (ticks strictly match vertical thickness axis).
                    let box_x = gx + 40.0;
                    let box_w = (left_w - 40.0).max(60.0);
                    let box_y = plot_y;
                    let box_h = plot_h;
                    fill_round_rect(dc, box_x, box_y, box_w, box_h, 5.0, well_bg);
                    stroke_round_rect(
                        dc,
                        box_x + 0.5,
                        box_y + 0.5,
                        box_w - 1.0,
                        box_h - 1.0,
                        5.0,
                        1.0,
                        fc.card_border,
                    );

                    for p in 1..=11 {
                        let ty = Self::edge_hotzone_ruler_y(box_y, box_h, p as f32, top_edge);
                        fill_rect(dc, box_x - 3.0, ty - 0.5, 3.0, 1.0, fc.divider);
                    }
                    for (px_mark, lbl) in [(0.0f32, "0px"), (4.0, "4px"), (8.0, "8px"), (12.0, "12px")]
                    {
                        let ty = Self::edge_hotzone_ruler_y(box_y, box_h, px_mark, top_edge);
                        fill_rect(
                            dc,
                            box_x - 5.0,
                            ty - 0.5,
                            5.0,
                            1.0,
                            fc.ink_secondary.with_alpha(0.65),
                        );
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.clock_date,
                            gx,
                            ty - 6.0,
                            32.0,
                            12.0,
                            fc.ink_secondary,
                        );
                        if px_mark > 0.0 && px_mark < 12.0 {
                            fill_rect(
                                dc,
                                box_x + 1.0,
                                ty - 0.5,
                                (box_w - 2.0).max(1.0),
                                1.0,
                                fc.divider,
                            );
                        }
                    }

                    let (band_top, band_h, active_y) =
                        Self::edge_hotzone_band_layout(box_y, box_h, trigger_px, top_edge);
                    let edge_y = Self::edge_hotzone_ruler_y(box_y, box_h, 0.0, top_edge);
                    fill_rect(
                        dc,
                        box_x + 1.0,
                        band_top,
                        (box_w - 2.0).max(1.0),
                        band_h,
                        fc.accent.with_alpha(if is_drag { 0.34 } else { 0.22 }),
                    );
                    let thresh_y = if top_edge {
                        (active_y - 1.5).max(box_y)
                    } else {
                        (active_y - 0.5).min(box_y + box_h - 2.0)
                    };
                    fill_rect(
                        dc,
                        box_x + 1.0,
                        thresh_y,
                        (box_w - 2.0).max(1.0),
                        2.0,
                        fc.accent,
                    );
                    fill_rect(dc, box_x - 6.0, active_y - 1.0, 6.0, 2.0, fc.accent);
                    let bezel_y = if top_edge { box_y } else { box_y + box_h - 2.0 };
                    fill_rect(
                        dc,
                        box_x + 1.0,
                        bezel_y,
                        (box_w - 2.0).max(1.0),
                        2.0,
                        bezel_col,
                    );

                    if box_w >= 96.0 {
                        let badge_w = 40.0;
                        let badge_h = 16.0;
                        let badge_x = box_x + box_w - badge_w - 6.0;
                        let badge_y = (active_y - badge_h * 0.5)
                            .clamp(box_y + 2.0, box_y + box_h - badge_h - 2.0);
                        let cal_x = badge_x - 8.0;
                        fill_rect(dc, cal_x, band_top, 1.5, band_h.max(2.0), fc.accent);
                        fill_rect(dc, cal_x - 1.75, edge_y - 0.5, 5.0, 1.0, fc.accent);
                        fill_rect(dc, cal_x - 1.75, active_y - 0.5, 5.0, 1.0, fc.accent);
                        fill_round_rect(dc, badge_x, badge_y, badge_w, badge_h, 4.0, fc.accent);
                        draw_text(
                            dc,
                            &format!("{}px", trigger_px),
                            &engine.fonts.clock_date,
                            badge_x,
                            badge_y,
                            badge_w,
                            badge_h,
                            fc.accent_text,
                        );
                    }

                    let left_foot = if lang == Lang::ZhCn {
                        if top_edge {
                            "▼ 屏幕顶边向下延展（纵轴即触发厚度）"
                        } else {
                            "▲ 屏幕底边向上延展（纵轴即触发厚度）"
                        }
                    } else if top_edge {
                        "▼ Extends down from top edge (vertical axis = thickness)"
                    } else {
                        "▲ Extends up from bottom edge (vertical axis = thickness)"
                    };
                    draw_text(
                        dc,
                        left_foot,
                        &engine.fonts.caption,
                        box_x,
                        plot_y + plot_h + 3.0,
                        box_w,
                        14.0,
                        fc.ink_secondary,
                    );

                    // Right: 1:1 true screen-edge thickness preview
                    if show_actual_pane {
                        let rx = gx + left_w + 12.0;
                        let rw = side_w;
                        let ry = plot_y;
                        let rh = plot_h;
                        fill_round_rect(dc, rx, ry, rw, rh, 5.0, well_bg);
                        stroke_round_rect(
                            dc,
                            rx + 0.5,
                            ry + 0.5,
                            rw - 1.0,
                            rh - 1.0,
                            5.0,
                            1.0,
                            fc.card_border,
                        );
                        let real_h = ((trigger_px as f32) / scale.max(1.0)).clamp(0.5, rh - 4.0);
                        let (actual_bezel_y, actual_band_y) = if top_edge {
                            (ry, ry + 1.0)
                        } else {
                            (ry + rh - 1.0, ry + rh - 1.0 - real_h)
                        };
                        fill_rect(
                            dc,
                            rx + 1.0,
                            actual_band_y,
                            (rw - 2.0).max(1.0),
                            real_h,
                            fc.accent,
                        );
                        fill_rect(
                            dc,
                            rx + 1.0,
                            actual_bezel_y,
                            (rw - 2.0).max(1.0),
                            1.0,
                            bezel_col,
                        );
                        let txt_y = if top_edge { ry + 18.0 } else { ry + 10.0 };
                        draw_text(
                            dc,
                            if lang == Lang::ZhCn {
                                "1:1 实际厚度"
                            } else {
                                "1:1 Actual"
                            },
                            &engine.fonts.caption_bold,
                            rx + 6.0,
                            txt_y,
                            (rw - 12.0).max(40.0),
                            15.0,
                            fc.ink_primary,
                        );
                        let dip_lbl = if (scale - 1.0).abs() > 0.05 {
                            format!(
                                "{} px ≈ {:.1} DIP",
                                trigger_px,
                                trigger_px as f32 / scale.max(1.0)
                            )
                        } else {
                            format!("{} px (100% DPI)", trigger_px)
                        };
                        draw_text(
                            dc,
                            &dip_lbl,
                            &engine.fonts.clock_date,
                            rx + 6.0,
                            txt_y + 16.0,
                            (rw - 12.0).max(40.0),
                            14.0,
                            fc.ink_secondary,
                        );
                        draw_text(
                            dc,
                            if lang == Lang::ZhCn {
                                "屏幕真实触发带"
                            } else {
                                "True screen strip"
                            },
                            &engine.fonts.clock_date,
                            rx,
                            ry + rh + 3.0,
                            rw,
                            14.0,
                            fc.ink_secondary,
                        );
                    }
                    *y += gauge_h + 10.0;
                }
                Self::draw_card_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_autohide_show_delay,
                    &format!("{} ms", cfg.auto_hide_show_delay_ms),
                    (cfg.auto_hide_show_delay_ms as f32 / 500.0).clamp(0.0, 1.0),
                    cfg.auto_hide_show_delay_ms != def_cfg.auto_hide_show_delay_ms,
                    SettingAct::AutoHideShowDelay,
                    SettingAct::ResetAutoHideShowDelay,
                );
                Self::draw_card_slider(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                    s.sec_autohide_hide_delay,
                    &format!("{} ms", cfg.auto_hide_hide_delay_ms),
                    ((cfg.auto_hide_hide_delay_ms as f32 - 150.0) / 1350.0).clamp(0.0, 1.0),
                    cfg.auto_hide_hide_delay_ms != def_cfg.auto_hide_hide_delay_ms,
                    SettingAct::AutoHideHideDelay,
                    SettingAct::ResetAutoHideHideDelay,
                );

                // Excluded Apps Card
                let cols = Self::compute_adaptive_grid_cols(w - 32.0, 148.0, 3, 8.0);
                let desc_w = (w - 32.0).max(80.0);
                let desc_h = engine
                    .measure_text_height(s.desc_autohide_excluded, &engine.fonts.caption_wrap, desc_w, 80.0)
                    .clamp(18.0, 64.0);
                let ex_rows = ((cfg.auto_hide_excluded_apps.len().max(1) + cols - 1) / cols) as f32;
                let add_list: Vec<_> = running_exes
                    .iter()
                    .filter(|exe| !cfg.auto_hide_excluded_apps.iter().any(|x| x == *exe))
                    .take(9)
                    .cloned()
                    .collect();
                let add_rows = ((add_list.len() + cols - 1) / cols) as f32;
                let card_h = 48.0
                    + desc_h
                    + 8.0
                    + ex_rows * 34.0
                    + if add_list.is_empty() {
                        0.0
                    } else {
                        28.0 + add_rows * 34.0
                    }
                    + 10.0;
                Self::draw_fluent_card(dc, x, *y, w, card_h, fc);
                draw_text(
                    dc,
                    s.grp_autohide_excluded,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 110.0).max(40.0),
                    20.0,
                    fc.ink_primary,
                );
                let r_ref = HitRect::new(x + w - 84.0, *y + 10.0, 68.0, 26.0);
                let st_ref = Self::item_state(hits.len(), hovered, pressed, false);
                Self::draw_fluent_btn(dc, r_ref, 4.0, fc, st_ref);
                draw_text(
                    dc,
                    s.refresh,
                    &engine.fonts.caption_center,
                    r_ref.x,
                    r_ref.y,
                    r_ref.w,
                    r_ref.h,
                    fc.ink_primary,
                );
                Self::push_scroll_hit(hits, clip, r_ref, SettingAct::RefreshRunningExes, false);
                draw_text(
                    dc,
                    s.desc_autohide_excluded,
                    &engine.fonts.caption_wrap,
                    x + 16.0,
                    *y + 40.0,
                    desc_w,
                    desc_h + 2.0,
                    fc.ink_secondary,
                );

                let mut cy = *y + 48.0 + desc_h;
                let cw = ((w - 32.0 - (cols.saturating_sub(1) as f32) * 8.0) / cols as f32).max(60.0);
                if cfg.auto_hide_excluded_apps.is_empty() {
                    draw_text(
                        dc,
                        s.autohide_excluded_empty,
                        &engine.fonts.caption_left,
                        x + 16.0,
                        cy + 4.0,
                        w - 32.0,
                        22.0,
                        fc.ink_secondary,
                    );
                    cy += 34.0;
                } else {
                    for (ei, exe) in cfg.auto_hide_excluded_apps.iter().enumerate() {
                        let rx = x + 16.0 + (ei % cols) as f32 * (cw + 8.0);
                        let ry = cy + (ei / cols) as f32 * 34.0;
                        let cr = HitRect::new(rx, ry, cw, 28.0);
                        fill_round_rect(dc, cr.x, cr.y, cr.w, cr.h, 4.0, fc.card_active);
                        stroke_round_rect(
                            dc,
                            cr.x + 0.5,
                            cr.y + 0.5,
                            cr.w - 1.0,
                            cr.h - 1.0,
                            4.0,
                            1.0,
                            fc.accent.with_alpha(0.55),
                        );
                        draw_text(
                            dc,
                            &format!("× {exe}"),
                            &engine.fonts.caption_left,
                            cr.x + 8.0,
                            cr.y,
                            cr.w - 12.0,
                            cr.h,
                            fc.accent,
                        );
                        Self::push_scroll_hit(
                            hits,
                            clip,
                            cr,
                            SettingAct::RemoveExcludedApp(exe.clone()),
                            false,
                        );
                    }
                    cy += ex_rows * 34.0;
                }

                if !add_list.is_empty() {
                    cy += 6.0;
                    draw_text(
                        dc,
                        s.autohide_running_add,
                        &engine.fonts.caption_left,
                        x + 16.0,
                        cy,
                        w - 32.0,
                        18.0,
                        fc.ink_secondary,
                    );
                    cy += 22.0;
                    for (ai, exe) in add_list.iter().enumerate() {
                        let rx = x + 16.0 + (ai % cols) as f32 * (cw + 8.0);
                        let ry = cy + (ai / cols) as f32 * 34.0;
                        let cr = HitRect::new(rx, ry, cw, 28.0);
                        let st_chip =
                            Self::item_state(hits.len(), hovered, pressed, false);
                        Self::draw_fluent_btn(dc, cr, 4.0, fc, st_chip);
                        draw_text(
                            dc,
                            &format!("+ {exe}"),
                            &engine.fonts.caption_left,
                            cr.x + 8.0,
                            cr.y,
                            cr.w - 12.0,
                            cr.h,
                            fc.ink_primary,
                        );
                        Self::push_scroll_hit(
                            hits,
                            clip,
                            cr,
                            SettingAct::AddExcludedApp(exe.clone()),
                            false,
                        );
                    }
                }
                *y += card_h + 10.0;
            }

            SettingsTab::MultiMonitor => {
                // Compact Monitor Topology Card + One-Click Recommended Sizes
                Self::draw_card_action(
                    hits, clip, engine, dc, fc, hovered, pressed, x, y, w, "\u{E7F4}",
                    if lang == Lang::ZhCn { "布局预设" } else { "Layout presets" },
                    if lang == Lang::ZhCn { "保存当前布局，绑定显示器组合，或导入、导出预设" } else { "Save a layout, assign it to a display arrangement, or import and export presets" },
                    if lang == Lang::ZhCn { "管理预设" } else { "Manage" },
                    fc.ink_primary, SettingAct::ManageProfiles,
                );
                Self::draw_monitor_topology_card(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    cfg,
                    s,
                    lang,
                    monitors,
                    hovered,
                    pressed,
                    dragging_slider,
                    x,
                    y,
                    w,
                );

                Self::draw_card_seg(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E7F4}",
                    s.sec_mm_mode,
                    &[
                        (
                            s.mm_all,
                            cfg.multi_monitor_mode == MultiMonitorMode::AllMonitors,
                            SettingAct::MmMode(MultiMonitorMode::AllMonitors),
                        ),
                        (
                            s.mm_primary,
                            cfg.multi_monitor_mode == MultiMonitorMode::PrimaryOnly,
                            SettingAct::MmMode(MultiMonitorMode::PrimaryOnly),
                        ),
                    ],
                );
                Self::draw_card_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E737}",
                    s.sec_window_scope,
                    ComboId::WinScope,
                    &[
                        (
                            s.scope_all_bars,
                            cfg.window_scope == WindowScope::AllBars,
                            SettingAct::WinScope(WindowScope::AllBars),
                        ),
                        (
                            s.scope_main_all_sec_own,
                            cfg.window_scope == WindowScope::MainAllSecondaryOwn,
                            SettingAct::WinScope(WindowScope::MainAllSecondaryOwn),
                        ),
                        (
                            s.scope_own,
                            cfg.window_scope == WindowScope::OwnMonitor,
                            SettingAct::WinScope(WindowScope::OwnMonitor),
                        ),
                    ],
                );
                Self::draw_card_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{E712}",
                    s.sec_overflow_mode,
                    ComboId::OverflowMode,
                    &[
                        (
                            s.overflow_mode_menu,
                            cfg.overflow_mode == TaskbarOverflowMode::OverflowMenu,
                            SettingAct::OverflowMode(TaskbarOverflowMode::OverflowMenu),
                        ),
                        (
                            s.overflow_mode_compact,
                            cfg.overflow_mode == TaskbarOverflowMode::CompactThenOverflow,
                            SettingAct::OverflowMode(TaskbarOverflowMode::CompactThenOverflow),
                        ),
                    ],
                );
                if cfg.magnification_enabled {
                    let zoom_sec_desc = if lang == Lang::ZhCn {
                        "关闭后副屏任务栏不放大图标，仅保留悬停选中底板"
                    } else {
                        "When off, secondary displays skip hover zoom and show selection plates only"
                    };
                    Self::draw_card_toggle(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        "\u{E945}",
                        s.sec_zoom_secondary,
                        zoom_sec_desc,
                        cfg.secondary_magnification_enabled,
                        SettingAct::ToggleZoomSecondary,
                    );
                }

                // Per-Component Scope Matrix Card
                let scopes: [(&str, ComponentScope, fn(ComponentScope) -> SettingAct); 9] = [
                    (s.comp_tray, cfg.tray_scope, SettingAct::TrayScope),
                    (
                        s.comp_sys_monitor,
                        cfg.sys_monitor_scope,
                        SettingAct::SysMonitorScope,
                    ),
                    (s.comp_search, cfg.search_scope, SettingAct::SearchScope),
                    (
                        s.comp_task_view,
                        cfg.task_view_scope,
                        SettingAct::TaskViewScope,
                    ),
                    (s.comp_ime, cfg.ime_scope, SettingAct::ImeScope),
                    (s.comp_qs, cfg.qs_scope, SettingAct::QsScope),
                    (s.comp_clock, cfg.clock_scope, SettingAct::ClockScope),
                    (s.comp_notifications, cfg.notif_scope, SettingAct::NotifScope),
                    (
                        s.comp_show_desktop,
                        cfg.show_desktop_scope,
                        SettingAct::ShowDesktopScope,
                    ),
                ];
                let stack_rows = w < 540.0;
                let seg_w = if stack_rows {
                    (w - 32.0).max(80.0)
                } else {
                    (w * 0.52).clamp(220.0, 380.0)
                };
                let sample_opts = [
                    (s.comp_scope_all, false, SettingAct::TaskViewScope(ComponentScope::All)),
                    (s.comp_scope_primary, false, SettingAct::TaskViewScope(ComponentScope::PrimaryOnly)),
                    (s.comp_scope_secondary, false, SettingAct::TaskViewScope(ComponentScope::SecondaryOnly)),
                    (s.comp_scope_hidden, false, SettingAct::TaskViewScope(ComponentScope::Hidden)),
                ];
                let seg_h = Self::draw_compact_seg_height(engine, &sample_opts, seg_w, 32.0);
                let row_stride = if stack_rows {
                    24.0 + seg_h + 10.0
                } else {
                    seg_h.max(32.0) + 10.0
                };
                let note_w = (w - 32.0).max(80.0);
                let note_h = engine
                    .measure_text_height(s.mm_component_note, &engine.fonts.caption_wrap, note_w, 80.0)
                    .clamp(20.0, 64.0);
                let mat_h = 44.0 + scopes.len() as f32 * row_stride + note_h + 14.0;
                Self::draw_fluent_card(dc, x, *y, w, mat_h, fc);
                draw_text(
                    dc,
                    s.grp_component_monitors,
                    &engine.fonts.body_bold_left,
                    x + 16.0,
                    *y + 12.0,
                    (w - 32.0).max(40.0),
                    22.0,
                    fc.ink_primary,
                );
                let mut my = *y + 42.0;
                for (lbl, cur, ctor) in scopes {
                    let opts = [
                        (s.comp_scope_all, cur == ComponentScope::All, ctor(ComponentScope::All)),
                        (
                            s.comp_scope_primary,
                            cur == ComponentScope::PrimaryOnly,
                            ctor(ComponentScope::PrimaryOnly),
                        ),
                        (
                            s.comp_scope_secondary,
                            cur == ComponentScope::SecondaryOnly,
                            ctor(ComponentScope::SecondaryOnly),
                        ),
                        (
                            s.comp_scope_hidden,
                            cur == ComponentScope::Hidden,
                            ctor(ComponentScope::Hidden),
                        ),
                    ];
                    if stack_rows {
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.body_left,
                            x + 16.0,
                            my,
                            (w - 32.0).max(40.0),
                            22.0,
                            fc.ink_primary,
                        );
                        Self::draw_compact_seg(
                            hits,
                            clip,
                            engine,
                            dc,
                            fc,
                            hovered,
                            pressed,
                            x + 16.0,
                            my + 24.0,
                            seg_w,
                            seg_h,
                            &opts,
                        );
                    } else {
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.body_left,
                            x + 16.0,
                            my,
                            (w - seg_w - 40.0).max(80.0),
                            seg_h.max(32.0),
                            fc.ink_primary,
                        );
                        let seg_x = x + w - 16.0 - seg_w;
                        Self::draw_compact_seg(
                            hits,
                            clip,
                            engine,
                            dc,
                            fc,
                            hovered,
                            pressed,
                            seg_x,
                            my + ((seg_h.max(32.0) - seg_h) * 0.5),
                            seg_w,
                            seg_h,
                            &opts,
                        );
                    }
                    my += row_stride;
                }
                draw_text(
                    dc,
                    s.mm_component_note,
                    &engine.fonts.caption_wrap,
                    x + 16.0,
                    my + 4.0,
                    note_w,
                    note_h + 4.0,
                    fc.ink_secondary,
                );
                *y += mat_h + 10.0;
            }

            SettingsTab::Hotkeys => {
                let zh_ui = lang == Lang::ZhCn;
                let (on_lbl, off_lbl) = (s.toggle_on, s.toggle_off);

                // Section 1: Native Panel Replacement & Inline Shortcuts (1 master toggle + inline shortcut sub-row)
                Self::draw_section_heading(
                    engine,
                    dc,
                    fc,
                    x,
                    y,
                    w,
                    if zh_ui {
                        "原生面板替换与快捷键"
                    } else {
                        "Native Panel Replacement & Shortcuts"
                    },
                );

                struct ReplaceFeatureSpec<'a> {
                    icon: &'a str,
                    title: &'a str,
                    desc: &'a str,
                    repl_on: bool,
                    repl_act: SettingAct,
                    win_keycap: &'a str,
                    win_hk_on: bool,
                    win_hk_act: SettingAct,
                    rec_target: Option<(RecordTarget, Option<HotkeyBinding>)>,
                }

                let start_title = if zh_ui { "开始菜单" } else { "Start Menu" };
                let search_title = if zh_ui { "极速搜索" } else { "Quick Search" };
                let taskview_title = if zh_ui { "任务视图" } else { "Task View" };
                let start_desc = if zh_ui {
                    "替换系统原生开始菜单，提供拼音首字母索引与可定制应用网格"
                } else {
                    "Replace native Start menu with Pinyin initial index & customizable pinned grid"
                };
                let search_desc = if zh_ui {
                    "替换系统原生搜索，呼出轻量极速应用与计算启动器"
                } else {
                    "Replace native Windows Search with Batten instant app & calculator launcher"
                };
                let taskview_desc = if zh_ui {
                    "替换系统原生任务视图，在虚拟桌面与运行窗口间快速切换"
                } else {
                    "Replace native Task View with unified window & virtual desktop switcher"
                };

                let features = [
                    ReplaceFeatureSpec {
                        icon: "\u{E71D}",
                        title: start_title,
                        desc: start_desc,
                        repl_on: cfg.custom_start_menu,
                        repl_act: SettingAct::ToggleCustomStart,
                        win_keycap: if zh_ui { "接管 Win" } else { "Take over Win" },
                        win_hk_on: cfg.hotkeys.intercept_win_key,
                        win_hk_act: SettingAct::ToggleWinKey,
                        rec_target: None,
                    },
                    ReplaceFeatureSpec {
                        icon: "\u{E721}",
                        title: search_title,
                        desc: search_desc,
                        repl_on: cfg.custom_search,
                        repl_act: SettingAct::ToggleCustomSearch,
                        win_keycap: if zh_ui { "接管 Win + S" } else { "Take over Win + S" },
                        win_hk_on: cfg.hotkeys.intercept_win_s,
                        win_hk_act: SettingAct::ToggleWinS,
                        rec_target: Some((RecordTarget::Launcher, cfg.hotkeys.launcher_hotkey)),
                    },
                    ReplaceFeatureSpec {
                        icon: "\u{E7C4}",
                        title: taskview_title,
                        desc: taskview_desc,
                        repl_on: cfg.custom_task_view,
                        repl_act: SettingAct::ToggleCustomTaskView,
                        win_keycap: if zh_ui { "接管 Win + Tab" } else { "Take over Win + Tab" },
                        win_hk_on: cfg.hotkeys.intercept_win_tab,
                        win_hk_act: SettingAct::ToggleWinTab,
                        rec_target: None,
                    },
                ];

                for feat in features {
                    let show_subrow = feat.repl_on || feat.rec_target.is_some();
                    let top_text_w = (w - 136.0).max(80.0);
                    let desc_h = engine
                        .measure_text_height(feat.desc, &engine.fonts.caption_wrap, top_text_w, 80.0)
                        .clamp(18.0, 56.0);
                    let top_h = (desc_h + 44.0).max(64.0);

                    let sub_lbl = if feat.rec_target.is_some() && feat.repl_on {
                        if zh_ui { "触发快捷键" } else { "Shortcuts" }
                    } else if feat.rec_target.is_some() {
                        if zh_ui { "自定义热键" } else { "Custom shortcut" }
                    } else if zh_ui {
                        "触发快捷键"
                    } else {
                        "Shortcut"
                    };
                    let lbl_w = engine
                        .measure_text_width(sub_lbl, &engine.fonts.caption_left, 160.0, 22.0)
                        .max(54.0);

                    let chip_text_w = if feat.repl_on {
                        engine.measure_text_width(feat.win_keycap, &engine.fonts.caption_bold_center, 180.0, 22.0)
                            + 24.0
                            + if feat.win_hk_on { 16.0 } else { 0.0 }
                    } else {
                        0.0
                    };
                    let rec_w = if let Some((target, binding)) = feat.rec_target {
                        let is_rec = recording == Some(target);
                        Self::measure_inline_recorder_w(
                            engine,
                            binding,
                            is_rec,
                            if zh_ui { "按下组合键… (Esc 取消)" } else { "Press keys… (Esc)" },
                            if zh_ui { "+ 自定义热键" } else { "+ Custom shortcut" },
                        )
                    } else {
                        0.0
                    };
                    let gap_controls = if feat.repl_on && feat.rec_target.is_some() { 8.0 } else { 0.0 };
                    let controls_w = (chip_text_w + gap_controls + rec_w).min((w - 64.0).max(120.0));

                    let (ctrl_x, ctrl_y, sub_h, wrapped_sub) = if show_subrow {
                        Self::compute_hotkey_subrow_layout(x, *y + top_h, w, lbl_w + 22.0, controls_w)
                    } else {
                        (0.0, 0.0, 0.0, false)
                    };
                    let card_h = top_h + sub_h;
                    Self::draw_fluent_card(dc, x, *y, w, card_h, fc);

                    // Top Master Switch Row
                    let r_head = HitRect::new(x + 1.0, *y + 1.0, (w - 2.0).max(40.0), (top_h - 2.0).max(32.0));
                    let st_head = Self::item_state(hits.len(), hovered, pressed, false);
                    if st_head != ControlVisualState::Rest {
                        let hbg = if st_head == ControlVisualState::Pressed {
                            fc.ctrl_pressed
                        } else {
                            fc.card_hover
                        };
                        fill_round_rect(dc, r_head.x, r_head.y, r_head.w, r_head.h, 5.0, hbg);
                    }
                    draw_text(
                        dc,
                        feat.icon,
                        &engine.fonts.icon_md,
                        x + 14.0,
                        *y,
                        26.0,
                        top_h,
                        fc.accent,
                    );
                    let top_pad = ((top_h - 20.0 - desc_h - 3.0) * 0.5).clamp(10.0, 14.0);
                    draw_text(
                        dc,
                        feat.title,
                        &engine.fonts.body_bold_left,
                        x + 48.0,
                        *y + top_pad,
                        top_text_w,
                        20.0,
                        fc.ink_primary,
                    );
                    draw_text(
                        dc,
                        feat.desc,
                        &engine.fonts.caption_wrap,
                        x + 48.0,
                        *y + top_pad + 23.0,
                        top_text_w,
                        desc_h + 2.0,
                        fc.ink_secondary,
                    );
                    if w >= 320.0 {
                        draw_text(
                            dc,
                            if feat.repl_on { on_lbl } else { off_lbl },
                            &engine.fonts.value_right,
                            x + w - 90.0,
                            *y + (top_h - 20.0) * 0.5,
                            26.0,
                            20.0,
                            fc.ink_secondary,
                        );
                    }
                    let feat_prog = with_ui_anim(if feat.repl_on { 1.0 } else { 0.0 }, |anim, en| {
                        anim.toggle_progress(UiAnimState::hash_key(&("hk_feat", feat.title)), feat.repl_on, en)
                    });
                    draw_fluent_toggle(
                        dc,
                        x + w - 56.0,
                        *y + (top_h - 20.0) * 0.5,
                        feat_prog,
                        pal,
                        st_head,
                    );
                    Self::push_named_hit(hits, clip, r_head, feat.repl_act, feat.title, Role::Toggle(feat.repl_on));

                    // Embedded Shortcut Sub-row
                    if show_subrow {
                        let div_y = *y + top_h;
                        fill_rect(dc, x + 48.0, div_y, (w - 64.0).max(20.0), 1.0, fc.divider);
                        let lbl_y = if wrapped_sub { div_y + 8.0 } else { div_y + (sub_h - 20.0) * 0.5 };
                        draw_text(
                            dc,
                            "\u{E765}",
                            &engine.fonts.icon_xs,
                            x + 48.0,
                            lbl_y,
                            16.0,
                            20.0,
                            fc.ink_secondary,
                        );
                        draw_text(
                            dc,
                            sub_lbl,
                            &engine.fonts.caption_left,
                            x + 68.0,
                            lbl_y,
                            lbl_w + 8.0,
                            20.0,
                            fc.ink_secondary,
                        );

                        let mut cx = ctrl_x;
                        if feat.repl_on {
                            let st_chip = Self::item_state(hits.len(), hovered, pressed, false);
                            let cap_w = chip_text_w.min((x + w - 16.0 - cx).max(68.0));
                            let r_chip = HitRect::new(cx, ctrl_y, cap_w, 26.0);
                            Self::draw_keycap_pill(
                                engine,
                                dc,
                                fc,
                                r_chip,
                                feat.win_keycap,
                                feat.win_hk_on,
                                feat.win_hk_on,
                                Some(st_chip),
                            );
                            Self::push_named_hit(hits, clip, r_chip, feat.win_hk_act, feat.win_keycap, Role::Toggle(feat.win_hk_on));
                            cx += cap_w + 8.0;
                        }
                        if let Some((target, binding)) = feat.rec_target {
                            let avail_rec_w = (x + w - 16.0 - cx).max(96.0);
                            let draw_rec_w = rec_w.min(avail_rec_w);
                            Self::draw_inline_shortcut_recorder(
                                hits,
                                clip,
                                engine,
                                dc,
                                fc,
                                hovered,
                                pressed,
                                cx,
                                ctrl_y,
                                draw_rec_w,
                                target,
                                binding,
                                recording == Some(target),
                                zh_ui,
                            );
                        }
                    }
                    *y += card_h + 8.0;
                }

                // Section 2: Flyout & Global Hotkeys (unified 1-toggle alignment + inline QS custom hotkey)
                *y += 4.0;
                Self::draw_section_heading(
                    engine,
                    dc,
                    fc,
                    x,
                    y,
                    w,
                    if zh_ui {
                        "系统浮层与全局热键"
                    } else {
                        "Flyouts & Global Hotkeys"
                    },
                );

                // Quick Settings card with embedded custom hotkey sub-row
                {
                    let qs_title = s.tab_quick_settings;
                    let qs_desc = if zh_ui {
                        "全局接管系统热键，快速呼出音量、WLAN、蓝牙与亮度面板"
                    } else {
                        "Intercept system shortcut to open Quick Settings & audio flyout"
                    };
                    let qs_on = cfg.hotkeys.intercept_win_a;
                    let top_text_w = (w - 136.0).max(80.0);
                    let desc_h = engine
                        .measure_text_height(qs_desc, &engine.fonts.caption_wrap, top_text_w, 80.0)
                        .clamp(18.0, 56.0);
                    let top_h = (desc_h + 44.0).max(64.0);

                    let sub_lbl = if zh_ui { "额外自定义热键" } else { "Custom shortcut" };
                    let lbl_w = engine
                        .measure_text_width(sub_lbl, &engine.fonts.caption_left, 160.0, 22.0)
                        .max(54.0);
                    let is_rec = recording == Some(RecordTarget::QuickSettings);
                    let rec_w = Self::measure_inline_recorder_w(
                        engine,
                        cfg.hotkeys.qs_hotkey,
                        is_rec,
                        if zh_ui { "按下组合键… (Esc 取消)" } else { "Press keys… (Esc)" },
                        if zh_ui { "+ 自定义热键" } else { "+ Custom shortcut" },
                    );
                    let (ctrl_x, ctrl_y, sub_h, wrapped_sub) =
                        Self::compute_hotkey_subrow_layout(x, *y + top_h, w, lbl_w + 22.0, rec_w);
                    let card_h = top_h + sub_h;
                    Self::draw_fluent_card(dc, x, *y, w, card_h, fc);

                    let r_head = HitRect::new(x + 1.0, *y + 1.0, (w - 2.0).max(40.0), (top_h - 2.0).max(32.0));
                    let st_head = Self::item_state(hits.len(), hovered, pressed, false);
                    if st_head != ControlVisualState::Rest {
                        let hbg = if st_head == ControlVisualState::Pressed {
                            fc.ctrl_pressed
                        } else {
                            fc.card_hover
                        };
                        fill_round_rect(dc, r_head.x, r_head.y, r_head.w, r_head.h, 5.0, hbg);
                    }
                    draw_text(dc, "\u{E713}", &engine.fonts.icon_md, x + 14.0, *y, 26.0, top_h, fc.accent);
                    let top_pad = ((top_h - 20.0 - desc_h - 3.0) * 0.5).clamp(10.0, 14.0);
                    let title_w = engine.measure_text_width(qs_title, &engine.fonts.body_bold_left, 260.0, 22.0);
                    draw_text(
                        dc,
                        qs_title,
                        &engine.fonts.body_bold_left,
                        x + 48.0,
                        *y + top_pad,
                        top_text_w.min(title_w + 6.0),
                        20.0,
                        fc.ink_primary,
                    );
                    let badge_w = engine.measure_text_width("Win + A", &engine.fonts.caption_bold_center, 120.0, 20.0) + 18.0;
                    let bx = x + 48.0 + title_w + 10.0;
                    if bx + badge_w <= x + 48.0 + top_text_w {
                        Self::draw_keycap_pill(
                            engine,
                            dc,
                            fc,
                            HitRect::new(bx, *y + top_pad - 2.0, badge_w, 22.0),
                            "Win + A",
                            qs_on,
                            false,
                            None,
                        );
                    }
                    draw_text(
                        dc,
                        qs_desc,
                        &engine.fonts.caption_wrap,
                        x + 48.0,
                        *y + top_pad + 23.0,
                        top_text_w,
                        desc_h + 2.0,
                        fc.ink_secondary,
                    );
                    if w >= 320.0 {
                        draw_text(
                            dc,
                            if qs_on { on_lbl } else { off_lbl },
                            &engine.fonts.value_right,
                            x + w - 90.0,
                            *y + (top_h - 20.0) * 0.5,
                            26.0,
                            20.0,
                            fc.ink_secondary,
                        );
                    }
                    let qs_prog = with_ui_anim(if qs_on { 1.0 } else { 0.0 }, |anim, en| {
                        anim.toggle_progress(UiAnimState::hash_key(&("hk_wina", "qs")), qs_on, en)
                    });
                    draw_fluent_toggle(
                        dc,
                        x + w - 56.0,
                        *y + (top_h - 20.0) * 0.5,
                        qs_prog,
                        pal,
                        st_head,
                    );
                    Self::push_named_hit(hits, clip, r_head, SettingAct::ToggleWinA, s.quick_settings_title, Role::Toggle(qs_on));

                    // Embedded Custom Shortcut Sub-row
                    let div_y = *y + top_h;
                    fill_rect(dc, x + 48.0, div_y, (w - 64.0).max(20.0), 1.0, fc.divider);
                    let lbl_y = if wrapped_sub { div_y + 8.0 } else { div_y + (sub_h - 20.0) * 0.5 };
                    draw_text(dc, "\u{E765}", &engine.fonts.icon_xs, x + 48.0, lbl_y, 16.0, 20.0, fc.ink_secondary);
                    draw_text(dc, sub_lbl, &engine.fonts.caption_left, x + 68.0, lbl_y, lbl_w + 8.0, 20.0, fc.ink_secondary);
                    Self::draw_inline_shortcut_recorder(
                        hits,
                        clip,
                        engine,
                        dc,
                        fc,
                        hovered,
                        pressed,
                        ctrl_x,
                        ctrl_y,
                        rec_w.min((x + w - 16.0 - ctrl_x).max(96.0)),
                        RecordTarget::QuickSettings,
                        cfg.hotkeys.qs_hotkey,
                        is_rec,
                        zh_ui,
                    );
                    *y += card_h + 8.0;
                }

                // Single-toggle cards with title-inline keycap badge
                Self::draw_card_hotkey_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{EA8F}",
                    s.tab_notifications,
                    if zh_ui {
                        "全局接管系统通知快捷键，打开 Batten 通知中心"
                    } else {
                        "Open Batten Notifications center instead of Windows flyout"
                    },
                    "Win + N",
                    cfg.hotkeys.intercept_win_n,
                    SettingAct::ToggleWinN,
                );
                Self::draw_card_hotkey_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E775}",
                    s.tab_ime,
                    if zh_ui {
                        "接管系统输入法切换快捷键，展示带图标的自研浮层"
                    } else {
                        "Show Batten icon-rich IME switcher on system input shortcut"
                    },
                    "Win + Space",
                    cfg.hotkeys.intercept_win_space,
                    SettingAct::ToggleWinSpace,
                );
                Self::draw_card_hotkey_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E7BA}",
                    if zh_ui { "紧急恢复原生任务栏" } else { "Emergency Native Restore" },
                    if zh_ui {
                        "随时按下快捷键立即恢复 Windows 原生任务栏并退出 Batten"
                    } else {
                        "Immediately restore the native Windows taskbar and exit Batten"
                    },
                    "Ctrl + Alt + Shift + R",
                    cfg.hotkeys.emergency_restore_hotkey,
                    SettingAct::ToggleEmergency,
                );

                // Clean Preset & Clear Action Card
                *y += 2.0;
                Self::draw_card_dual_action(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E734}",
                    if zh_ui { "快速配置方案" } else { "Quick Presets" },
                    if zh_ui {
                        "一键启用推荐的 Windows 风格快捷键接管，或清空全部热键绑定"
                    } else {
                        "Apply recommended Windows-style hotkeys or clear all shortcut bindings"
                    },
                    (
                        s.hk_apply_rec,
                        ActionBtnStyle::Accent,
                        SettingAct::ApplyRecommendedHotkeys,
                    ),
                    (
                        s.hk_clear_all,
                        ActionBtnStyle::Neutral,
                        SettingAct::ClearAllHotkeys,
                    ),
                );
            }

            SettingsTab::System => {
                Self::draw_card_combo(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                    "\u{F2B7}",
                    s.sec_language,
                    ComboId::Language,
                    &[
                        (
                            s.lang_auto,
                            cfg.language == LanguagePref::Auto,
                            SettingAct::Language(LanguagePref::Auto),
                        ),
                        (
                            "简体中文",
                            cfg.language == LanguagePref::ZhCn,
                            SettingAct::Language(LanguagePref::ZhCn),
                        ),
                        (
                            "English",
                            cfg.language == LanguagePref::EnUs,
                            SettingAct::Language(LanguagePref::EnUs),
                        ),
                    ],
                );

                // Privilege Status Card (Elevated by default; one-click elevate if launched unelevated)
                let elevated = is_current_process_elevated();
                let stack_uac = w < 410.0;
                let action_w = 94.0f32;
                let uac_text_w = if stack_uac {
                    (w - 48.0).max(80.0)
                } else {
                    (w - 44.0 - action_w - 16.0).max(100.0)
                };
                let uac_desc_txt = if elevated {
                    s.sys_admin_elevated_desc
                } else {
                    s.sys_admin_standard_desc
                };
                let uac_desc_h = engine
                    .measure_text_height(uac_desc_txt, &engine.fonts.caption_wrap, uac_text_w, 120.0)
                    .clamp(20.0, 90.0);
                let uac_h = if stack_uac {
                    (40.0 + uac_desc_h + 44.0).max(114.0)
                } else {
                    (44.0 + uac_desc_h).max(82.0)
                };
                Self::draw_fluent_card(dc, x, *y, w, uac_h, fc);
                fill_round_rect(
                    dc,
                    x + 16.0,
                    *y + 18.0,
                    8.0,
                    8.0,
                    4.0,
                    if elevated {
                        Rgba::new(34, 197, 94, 1.0)
                    } else {
                        Rgba::new(245, 158, 11, 1.0)
                    },
                );
                draw_text(
                    dc,
                    s.sys_admin_title,
                    &engine.fonts.body_bold_left,
                    x + 32.0,
                    *y + 12.0,
                    uac_text_w,
                    20.0,
                    fc.ink_primary,
                );
                draw_text(
                    dc,
                    uac_desc_txt,
                    &engine.fonts.caption_wrap,
                    x + 32.0,
                    *y + 36.0,
                    uac_text_w,
                    uac_desc_h + 2.0,
                    fc.ink_secondary,
                );
                if elevated {
                    let pill_r = if stack_uac {
                        HitRect::new(x + 16.0, *y + uac_h - 38.0, (w - 32.0).max(80.0), 28.0)
                    } else {
                        HitRect::new(x + w - action_w - 16.0, *y + (uac_h - 28.0) * 0.5, action_w, 28.0)
                    };
                    let ok_green = Rgba::new(34, 197, 94, 1.0);
                    fill_round_rect(dc, pill_r.x, pill_r.y, pill_r.w, pill_r.h, 6.0, ok_green.with_alpha(0.14));
                    stroke_round_rect(
                        dc,
                        pill_r.x + 0.5,
                        pill_r.y + 0.5,
                        pill_r.w - 1.0,
                        pill_r.h - 1.0,
                        6.0,
                        1.0,
                        ok_green.with_alpha(0.38),
                    );
                    draw_text(
                        dc,
                        if lang == Lang::ZhCn { "默认管理员" } else { "Admin" },
                        &engine.fonts.caption_bold_center,
                        pill_r.x,
                        pill_r.y,
                        pill_r.w,
                        pill_r.h,
                        if fc.dark { Rgba::new(134, 239, 172, 1.0) } else { Rgba::new(21, 128, 61, 1.0) },
                    );
                } else {
                    let r_adm = if stack_uac {
                        HitRect::new(x + 16.0, *y + uac_h - 40.0, (w - 32.0).max(80.0), 30.0)
                    } else {
                        HitRect::new(x + w - action_w - 16.0, *y + (uac_h - 32.0) * 0.5, action_w, 32.0)
                    };
                    let st_adm = Self::item_state(hits.len(), hovered, pressed, false);
                    let btn_col = match st_adm {
                        ControlVisualState::Pressed => pal.accent.with_alpha(0.78),
                        ControlVisualState::Hover => pal.accent.with_alpha(0.90),
                        _ => pal.accent,
                    };
                    fill_round_rect(dc, r_adm.x, r_adm.y, r_adm.w, r_adm.h, 6.0, btn_col);
                    draw_text(
                        dc,
                        if lang == Lang::ZhCn { "提权重启" } else { "Elevate" },
                        &engine.fonts.caption_bold_center,
                        r_adm.x,
                        r_adm.y,
                        r_adm.w,
                        r_adm.h,
                        pal.accent_text,
                    );
                    Self::push_scroll_hit(hits, clip, r_adm, SettingAct::ToggleRunAsAdmin, false);
                }
                *y += uac_h + 8.0;
                if allows_replacement {
                    Self::draw_card_toggle(
                        hits,
                        clip,
                        engine,
                        dc,
                        pal,
                        fc,
                        hovered,
                        pressed,
                        x,
                        y,
                        w,
                        "\u{E7F8}",
                        s.sec_hide_native,
                        s.desc_hide_native,
                        cfg.hide_native_taskbar,
                        SettingAct::ToggleHideNative,
                    );
                }
                let install_st = current_install_status();
                let autostart_desc = if install_st.security == PathSecurity::Protected {
                    s.desc_autostart
                } else if lang == Lang::ZhCn {
                    "当前位于普通用户可写目录，为防提权风险仅启用标准用户自启；请使用安装版安装到 Program Files 以开启免 UAC 管理员自启。"
                } else {
                    "Running from a user-writable folder; autostart uses standard user privileges for safety. Use the installer (Program Files) for seamless admin autostart."
                };
                Self::draw_card_toggle(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E7E8}",
                    s.sec_autostart,
                    autostart_desc,
                    cfg.autostart,
                    SettingAct::ToggleAutostart,
                );

                // Maintenance & Recovery Cards (compact WinUI 3 cards instead of wide stretched buttons)
                *y += 4.0;
                Self::draw_section_heading(
                    engine,
                    dc,
                    fc,
                    x,
                    y,
                    w,
                    if lang == Lang::ZhCn { "维护与恢复" } else { "Maintenance & Recovery" },
                );
                Self::draw_card_action(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E777}",
                    s.btn_reset_defaults,
                    if lang == Lang::ZhCn {
                        "将外观、尺寸与功能开关恢复为默认配置（保留语言与自定义快捷键）"
                    } else {
                        "Reset appearance, sizing and toggles to defaults (keeps language & hotkeys)"
                    },
                    if lang == Lang::ZhCn { "恢复默认" } else { "Reset" },
                    fc.ink_primary,
                    SettingAct::ResetDefaults,
                );
                Self::draw_card_dual_action(
                    hits,
                    clip,
                    engine,
                    dc,
                    fc,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                    "\u{E72C}",
                    if lang == Lang::ZhCn { "应用生命周期与原生栏还原" } else { "App Lifecycle & Recovery" },
                    if lang == Lang::ZhCn {
                        "热重启可刷新托盘与渲染上下文；退出时将自动还原 Windows 原生任务栏"
                    } else {
                        "Restart reloads tray & compositor; exiting restores the native Windows taskbar"
                    },
                    (
                        s.btn_restart_app,
                        ActionBtnStyle::Accent,
                        SettingAct::RestartApp,
                    ),
                    (
                        if lang == Lang::ZhCn { "恢复原生栏并退出" } else { "Restore & Exit" },
                        ActionBtnStyle::DangerSoft,
                        SettingAct::RestoreAndExit,
                    ),
                );
            }
            SettingsTab::Updates => {
                Self::draw_updates_page(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    cfg,
                    s,
                    lang,
                    update_status,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                );
            }
            SettingsTab::About => {
                Self::draw_about_page(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    cfg,
                    s,
                    lang,
                    monitors,
                    copied_diag_flash,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                );
            }
            _ => {}
        }
    }

    fn format_diagnostics_summary(cfg: &Config, lang: Lang, monitors: &[MonitorDesc]) -> String {
        let os_ver = os_capabilities().version;
        let priv_lbl = if is_current_process_elevated() {
            if lang == Lang::ZhCn { "管理员" } else { "Admin" }
        } else if lang == Lang::ZhCn {
            "标准用户"
        } else {
            "Standard"
        };
        let prim_info = monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| monitors.first())
            .map(|m| {
                let mw = (m.bounds.right - m.bounds.left).max(1);
                let mh = (m.bounds.bottom - m.bounds.top).max(1);
                let scale_pct = ((m.dpi as f32 / 96.0) * 100.0).round() as u32;
                format!("{}x{} @ {}Hz ({}% DPI)", mw, mh, m.refresh_hz.max(60), scale_pct)
            })
            .unwrap_or_else(|| "Unknown".to_string());
        let repo_disp = resolve_update_repo(&cfg.github_repo);
        let cfg_dir = Config::config_dir();
        let install_st = current_install_status();
        let install_mode = match install_st.kind {
            InstallKind::Installed => "Installed",
            InstallKind::Portable => "Portable",
        };
        let install_sec = match install_st.security {
            PathSecurity::Protected => "protected",
            PathSecurity::Unprotected(_) => "unprotected",
        };
        format!(
            "Batten v{} ({})\nInstall: {} ({})\nOS: Windows {}.{} Build {}\nPrivilege: {}\nDisplays: {} ({})\nMaterial: {:?} | Theme: {:?}\nGitHub: {}\nConfig: {}",
            CURRENT_VERSION,
            std::env::consts::ARCH,
            install_mode,
            install_sec,
            os_ver.major,
            os_ver.minor,
            os_ver.build,
            priv_lbl,
            monitors.len(),
            prim_info,
            cfg.material,
            cfg.theme_mode,
            repo_disp,
            cfg_dir.display()
        )
    }

    fn compute_topology_monitor_rects(
        monitors: &[MonitorDesc],
        area_x: f32,
        area_y: f32,
        area_w: f32,
        area_h: f32,
    ) -> Vec<(f32, f32, f32, f32)> {
        if monitors.is_empty() {
            return Vec::new();
        }
        let min_x = monitors.iter().map(|m| m.bounds.left).min().unwrap_or(0);
        let min_y = monitors.iter().map(|m| m.bounds.top).min().unwrap_or(0);
        let max_x = monitors.iter().map(|m| m.bounds.right).max().unwrap_or(1920);
        let max_y = monitors.iter().map(|m| m.bounds.bottom).max().unwrap_or(1080);
        let span_w = (max_x - min_x).max(1) as f32;
        let span_h = (max_y - min_y).max(1) as f32;
        let scale = ((area_w - 36.0) / span_w).min((area_h - 32.0) / span_h).max(0.001);
        let ox = area_x + (area_w - span_w * scale) * 0.5;
        let oy = area_y + (area_h - span_h * scale) * 0.5;
        monitors
            .iter()
            .map(|m| {
                let raw_x = ox + (m.bounds.left - min_x) as f32 * scale;
                let raw_y = oy + (m.bounds.top - min_y) as f32 * scale;
                let raw_w = m.width_px() as f32 * scale;
                let raw_h = m.height_px() as f32 * scale;
                let pad_x = if raw_w > 4.0 { (raw_w * 0.12).min(3.0) } else { (raw_w * 0.10).min(0.4) };
                let pad_y = if raw_h > 4.0 { (raw_h * 0.12).min(3.0) } else { (raw_h * 0.10).min(0.4) };
                let rx = raw_x + pad_x;
                let ry = raw_y + pad_y;
                let rw = (raw_w - pad_x * 2.0).max(raw_w.min(1.0)).max(0.5);
                let rh = (raw_h - pad_y * 2.0).max(raw_h.min(1.0)).max(0.5);
                (rx, ry, rw, rh)
            })
            .collect()
    }

    fn compute_topology_external_badges(
        ext_badges: &[(usize, f32, f32, f32, f32, bool)],
        all_rects: &[(f32, f32, f32, f32)],
        area: (f32, f32, f32, f32),
    ) -> (Vec<(usize, f32, f32, f32, f32, bool)>, usize) {
        let (ax, ay, aw, ah) = area;
        let bw = 16.0f32;
        let bh = 14.0f32;
        let overlaps = |x0: f32, y0: f32, w0: f32, h0: f32, x1: f32, y1: f32, w1: f32, h1: f32| -> bool {
            x0 < x1 + w1 && x0 + w0 > x1 && y0 < y1 + h1 && y0 + h0 > y1
        };
        let is_clear_sized = |cx: f32,
                              cy: f32,
                              cw: f32,
                              ch: f32,
                              placed: &[(usize, f32, f32, f32, f32, bool)]|
         -> bool {
            cx >= ax + 1.0
                && cx + cw <= ax + aw - 1.0
                && cy >= ay + 1.0
                && cy + ch <= ay + ah - 1.0
                && !all_rects
                    .iter()
                    .any(|&(mx, my, mw, mh)| overlaps(cx, cy, cw, ch, mx, my, mw, mh))
                && !placed
                    .iter()
                    .any(|&(_, px, py, pw, ph, _)| overlaps(cx, cy, cw, ch, px, py, pw, ph))
        };
        let push_perimeter_strips = |cw: f32, ch: f32, out: &mut Vec<(f32, f32)>| {
            let top_y = ay + 1.0;
            let bot_y = (ay + ah - ch - 1.0).max(ay + 1.0);
            let mut col_x = ax + 1.0;
            while col_x + cw <= ax + aw - 1.0 {
                out.push((col_x, top_y));
                out.push((col_x, bot_y));
                col_x += cw + 2.0;
            }
            let left_x = ax + 1.0;
            let right_x = (ax + aw - cw - 1.0).max(ax + 1.0);
            let mut row_y = (top_y + ch + 2.0).min(ay + ah - ch - 1.0);
            while row_y + ch <= ay + ah - 1.0 {
                out.push((left_x, row_y));
                out.push((right_x, row_y));
                row_y += ch + 2.0;
            }
        };
        let mut placed: Vec<(usize, f32, f32, f32, f32, bool)> = Vec::new();
        let mut overflow_count = 0usize;
        for &(mi, rx, ry, rw, rh, is_pri) in ext_badges {
            let base_y = (ry + (rh - bh) * 0.5).clamp(ay + 1.0, (ay + ah - bh - 1.0).max(ay + 1.0));
            let base_rx = rx + rw + 4.0;
            let base_lx = rx - bw - 4.0;
            let mut candidates: Vec<(f32, f32)> = Vec::new();
            for step in 0..8 {
                let dx = step as f32 * (bw + 2.0);
                candidates.push((base_rx + dx, base_y));
                if step > 0 {
                    let dy = step as f32 * (bh + 2.0);
                    candidates.push((base_rx, base_y + dy));
                    candidates.push((base_rx, base_y - dy));
                }
            }
            for step in 0..6 {
                let dy = step as f32 * (bh + 2.0);
                candidates.push((base_lx, base_y + dy));
                if step > 0 {
                    candidates.push((base_lx, base_y - dy));
                }
            }
            // Margin strips along all 4 outer padding sides guaranteed by compute_topology_monitor_rects
            push_perimeter_strips(bw, bh, &mut candidates);
            // Full canvas grid sweep as final clean search at full readable 16x14 size
            let mut gx = ax + 2.0;
            while gx + bw <= ax + aw - 2.0 {
                let mut gy = ay + 2.0;
                while gy + bh <= ay + ah - 2.0 {
                    candidates.push((gx, gy));
                    gy += bh + 2.0;
                }
                gx += bw + 4.0;
            }

            if let Some((cx, cy)) = candidates
                .into_iter()
                .find(|&(cx, cy)| is_clear_sized(cx, cy, bw, bh, &placed))
            {
                placed.push((mi, cx, cy, bw, bh, is_pri));
            } else {
                // Only place zero-overlap full-size badges; count overflow instead of drawing overlapping glyphs.
                overflow_count += 1;
            }
        }
        (placed, overflow_count)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_monitor_topology_card(
        _hits: &mut Vec<HitItem>,
        _clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        lang: Lang,
        monitors: &[MonitorDesc],
        _hovered: Option<usize>,
        _pressed: Option<usize>,
        _dragging_slider: Option<&SettingAct>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let card_h = 218.0;
        Self::draw_fluent_card(dc, x, *y, w, card_h, fc);

        let primary = monitors.first();
        let px_w = primary.map(|m| m.width_px()).unwrap_or(1920);
        let sc = primary.map(|m| m.scale()).unwrap_or(1.0);
        let log_w = (px_w as f32 / sc).round() as i32;

        let area_x = x + 16.0;
        let area_y = *y + 50.0;
        let area_w = w - 32.0;
        let area_h = 152.0;
        let rects = Self::compute_topology_monitor_rects(monitors, area_x, area_y, area_w, area_h);
        let ext_badges: Vec<(usize, f32, f32, f32, f32, bool)> = monitors
            .iter()
            .zip(rects.iter())
            .enumerate()
            .filter_map(|(mi, (m, &(rx, ry, rw, rh)))| {
                (rw < 16.0 || rh < 16.0).then_some((mi, rx, ry, rw, rh, m.is_primary))
            })
            .collect();
        let (placed_badges, badge_overflow) = if ext_badges.is_empty() {
            (Vec::new(), 0)
        } else {
            Self::compute_topology_external_badges(&ext_badges, &rects, (area_x, area_y, area_w, area_h))
        };

        let mut hdr = if lang == Lang::ZhCn {
            format!(
                "已连接 {} 台显示器 · 主屏逻辑宽 {} DIP",
                monitors.len().max(1),
                log_w
            )
        } else {
            format!(
                "{} display(s) · Primary {} DIP",
                monitors.len().max(1),
                log_w
            )
        };
        if badge_overflow > 0 {
            hdr.push_str(&format!(" · +{badge_overflow}"));
        }
        draw_text(
            dc,
            &hdr,
            &engine.fonts.body_bold_left,
            x + 16.0,
            *y + 13.0,
            w - 32.0,
            24.0,
            fc.ink_primary,
        );

        fill_round_rect(dc, area_x, area_y, area_w, area_h, 6.0, fc.ctrl_bg);

        for (mi, (m, &(rx, ry, rw, rh))) in monitors.iter().zip(rects.iter()).enumerate() {
            let active = m.is_primary || cfg.multi_monitor_mode == MultiMonitorMode::AllMonitors;
            fill_round_rect(
                dc,
                rx,
                ry,
                rw,
                rh,
                4.0,
                if active { fc.card_active } else { fc.card_bg },
            );
            stroke_round_rect(
                dc,
                rx + 0.5,
                ry + 0.5,
                rw - 1.0,
                rh - 1.0,
                4.0,
                1.0,
                if m.is_primary { fc.accent } else { fc.ctrl_border },
            );
            if rw < 16.0 || rh < 16.0 {
                continue;
            }
            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: rx + 2.0,
                        top: ry + 2.0,
                        right: rx + rw - 2.0,
                        bottom: ry + rh - 2.0,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
            let badge = if m.is_primary {
                format!("{} {}", mi + 1, s.primary_badge)
            } else {
                format!("{} {}", mi + 1, s.secondary_badge)
            };
            let cy_mid = ry + rh * 0.5;
            if rh < 42.0 || rw < 64.0 {
                let short_badge = format!("{}", mi + 1);
                draw_text(
                    dc,
                    &short_badge,
                    &engine.fonts.caption_bold_center,
                    rx + 2.0,
                    ry + (rh - 18.0) * 0.5,
                    (rw - 4.0).max(8.0),
                    18.0,
                    if m.is_primary { fc.accent } else { fc.ink_primary },
                );
            } else {
                draw_text(
                    dc,
                    &badge,
                    &engine.fonts.caption_bold_center,
                    rx + 4.0,
                    (cy_mid - 19.0).max(ry + 4.0),
                    (rw - 8.0).max(12.0),
                    18.0,
                    if m.is_primary { fc.accent } else { fc.ink_primary },
                );
                let spec = if rw >= 112.0 {
                    format!("{}×{} @{}Hz", m.width_px(), m.height_px(), m.refresh_hz)
                } else {
                    format!("{}×{}", m.width_px(), m.height_px())
                };
                draw_text(
                    dc,
                    &spec,
                    &engine.fonts.caption_center,
                    rx + 4.0,
                    (cy_mid + 1.0).max(ry + 22.0),
                    (rw - 8.0).max(12.0),
                    18.0,
                    fc.ink_secondary,
                );
            }
            unsafe {
                dc.PopAxisAlignedClip();
            }
        }
        if !placed_badges.is_empty() {
            for (mi, bx, by, bw, bh, is_pri) in placed_badges {
                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: bx,
                            top: by,
                            right: bx + bw,
                            bottom: by + bh,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let lbl = format!("{}", mi + 1);
                draw_text(
                    dc,
                    &lbl,
                    &engine.fonts.caption_bold_center,
                    bx,
                    by,
                    bw,
                    bh,
                    if is_pri { fc.accent } else { fc.ink_primary },
                );
                unsafe {
                    dc.PopAxisAlignedClip();
                }
            }
        }
        *y += card_h + 10.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_fluent_hero_stage(
        hits: &mut Vec<HitItem>,
        icons: &mut IconCache,
        preview_apps: &[(String, String, isize)],
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        wp: Option<&WallpaperSnapshot>,
        _tab: SettingsTab,
        detail_zoom: Option<DetailZoomKind>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        dark: bool,
        hovered: Option<usize>,
        display_hz: u32,
        preview_scales: &[f32],
        preview_bounces: &[f32],
        preview_hover_phase: f32,
        preview_hover_int: &[f32],
        active_dim_hint: Option<&'static str>,
        c_clip: (f32, f32),
    ) -> Option<HeroMeta> {
        let fallback = wp
            .map(|w| w.fallback_color)
            .unwrap_or_else(|| if dark { Rgba::new(26, 30, 42, 1.0) } else { Rgba::new(224, 232, 242, 1.0) });

        // Clip cleanly to 8 DIP Fluent rounded container using geometry layer
        let stage_rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        let layer_pushed = unsafe {
            if let Ok(geo) = engine.d2d_factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                rect: stage_rc,
                radiusX: 8.0,
                radiusY: 8.0,
            }) {
                let mut params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: stage_rc,
                    geometricMask: ManuallyDrop::new(Some(geo.into())),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                dc.PushLayer(&params, None);
                ManuallyDrop::drop(&mut params.geometricMask);
                true
            } else {
                false
            }
        };

        fill_rect(dc, x, y, w, h, fallback);
        if let Some(ws) = wp {
            if let Some(ref bmp) = ws.bmp {
                draw_wallpaper_cover(dc, bmp, stage_rc, ws.fit);
            }
        }

        let is_dock = cfg.bar_style == BarStyle::FloatingDock;
        let is_top = cfg.bar_edge == BarEdge::Top;

        // Compact readout badge (placed at bottom-right when bar is anchored to Top so it never overlaps top bar)
        let readout = match active_dim_hint {
            Some(hint) => format!("{hint} · {}Hz", display_hz),
            None => format!(
                "{} px · {} px · {}Hz",
                cfg.bar_height,
                cfg.icon_size.round() as i32,
                display_hz
            ),
        };
        let rw = (engine.measure_text_width(&readout, &engine.fonts.clock_date, 240.0, 22.0) + 20.0)
            .clamp(110.0, 250.0);
        let badge_y = if is_top { y + h - 34.0 } else { y + 12.0 };
        fill_round_rect(
            dc,
            x + w - rw - 12.0,
            badge_y,
            rw,
            22.0,
            4.0,
            Rgba::new(0, 0, 0, 0.42),
        );
        draw_text(
            dc,
            &readout,
            &engine.fonts.clock_date,
            x + w - rw - 8.0,
            badge_y,
            rw - 8.0,
            22.0,
            Rgba::new(255, 255, 255, 0.94),
        );
        let bar_h_vis = (cfg.bar_height as f32 * 0.88).clamp(36.0, 62.0);
        let mut icon_sz_vis = (cfg.icon_size * 0.86).clamp(18.0, 38.0);
        let mut icon_gap_vis = (cfg.icon_gap * 0.84).clamp(4.0, 18.0);
        let margin_vis = if is_dock {
            (cfg.dock_margin * 0.72).clamp(8.0, 24.0)
        } else {
            0.0
        };
        let bar_y = if is_top {
            y + margin_vis
        } else {
            y + h - bar_h_vis - margin_vis
        };

        let show_p_search = cfg.effective_show_search(true);
        let show_p_task_view = cfg.effective_show_task_view(true);
        let show_p_ime = cfg.effective_show_ime(true);
        let show_p_notif = cfg.effective_show_notifications(true);
        let icon_count = PREVIEW_ICON_COUNT;
        let control_count = 1 + u32::from(show_p_search) + u32::from(show_p_task_view);
        let mut controls_w = control_count as f32 * (icon_sz_vis + icon_gap_vis);
        let mut icons_w = icon_count as f32 * icon_sz_vis + (icon_count - 1) as f32 * icon_gap_vis;
        let tray_w = 104.0
            + if show_p_ime { 16.0 } else { 0.0 }
            + if show_p_notif { 14.0 } else { 0.0 };
        let (bar_x, bar_w, bar_r) = if is_dock {
            let auto_bw = controls_w + icons_w + tray_w + cfg.dock_padding * 2.0 + 36.0;
            let max_bw = (w - 24.0).max(120.0);
            let min_bw = 300.0f32.min(max_bw);
            let bw = if cfg.dock_auto_width {
                auto_bw.clamp(min_bw, max_bw)
            } else {
                (w - 36.0).clamp(min_bw, max_bw)
            };
            let max_cluster_avail = (bw - tray_w - 24.0).max(60.0);
            if controls_w + icons_w > max_cluster_avail {
                let ratio = (max_cluster_avail / (controls_w + icons_w)).clamp(0.45, 1.0);
                icon_sz_vis = (icon_sz_vis * ratio).max(14.0);
                icon_gap_vis = (icon_gap_vis * ratio).max(3.0);
                controls_w = control_count as f32 * (icon_sz_vis + icon_gap_vis);
                icons_w = icon_count as f32 * icon_sz_vis + (icon_count - 1) as f32 * icon_gap_vis;
            }
            let bx = match cfg.icon_align {
                IconAlign::Left => x + 14.0,
                IconAlign::Right => x + w - bw - 14.0,
                IconAlign::Center => x + (w - bw) * 0.5,
            };
            let br = (cfg.dock_corner_radius * 0.85).clamp(4.0, bar_h_vis * 0.5);
            (bx, bw, br)
        } else {
            // Non-Dock Windows 11 mode: strictly flush edge-to-edge (0 inset, 0 radius)
            (x, w, 0.0)
        };

        let hero_mica = matches!(cfg.material, BackdropMaterial::Mica | BackdropMaterial::MicaAlt).then(|| {
            crate::render::MicaWallpaperCache {
                key: String::new(),
                bmp: wp.and_then(|w| w.bmp_blur_heavy.clone().or_else(|| w.bmp.clone())),
                fit: wp.map(|w| w.fit).unwrap_or(crate::render::WallpaperFit::Fill),
                fallback,
            }
        });
        let hero_crop = Some((
            D2D_RECT_F {
                left: bar_x - x,
                top: bar_y - y,
                right: bar_x - x + bar_w,
                bottom: bar_y - y + bar_h_vis,
            },
            w,
            h,
        ));
        if matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
            if let (Some(ws), Some(crop_arg)) = (wp, hero_crop) {
                let dst_bar = D2D_RECT_F {
                    left: bar_x,
                    top: bar_y,
                    right: bar_x + bar_w,
                    bottom: bar_y + bar_h_vis,
                };
                let fit = ws.fit;
                let blur_norm = cfg.glass_blur.clamp(0.0, 1.0);
                let blur_mix = crate::render::compute_glass_backdrop_opacity(cfg.material, cfg.glass_blur);
                if blur_mix > 0.01 {
                    if let Some(ref b_light) = ws.bmp_blur_light {
                        draw_wallpaper_crop_rounded(dc, b_light, fit, dst_bar, bar_r, crop_arg, blur_mix);
                    }
                    let heavy_t = if cfg.material == BackdropMaterial::LiquidGlass {
                        ((blur_norm - 0.25) / 0.75).clamp(0.0, 1.0) * 0.55
                    } else {
                        ((blur_norm - 0.15) / 0.85).clamp(0.0, 1.0)
                    };
                    if heavy_t > 0.01 {
                        if let Some(ref b_heavy) = ws.bmp_blur_heavy {
                            draw_wallpaper_crop_rounded(dc, b_heavy, fit, dst_bar, bar_r, crop_arg, heavy_t);
                        }
                    }
                }
            }
        }
        if is_dock {
            crate::render::draw_atrium_dock_glass_ex(
                dc,
                bar_x,
                bar_y,
                bar_w,
                bar_h_vis,
                bar_r,
                pal.bar_tint,
                pal,
                cfg.material,
                cfg.dock_shadow_strength,
                cfg.dock_highlight_strength,
                hero_mica.as_ref(),
                hero_crop,
                None,
            );
        } else {
            crate::render::draw_bar_material_surface(
                dc,
                bar_x,
                bar_y,
                bar_w,
                bar_h_vis,
                0.0,
                pal.bar_tint,
                pal,
                cfg.material,
                hero_mica.as_ref(),
                hero_crop,
                None,
            );
        }

        let cluster_w = controls_w + icons_w;
        let cluster_x = if is_dock {
            let side_pad_vis = crate::taskbar::window::compute_dock_side_padding(
                cfg.dock_padding * 0.85,
                cfg.dock_corner_radius * 0.85,
                bar_h_vis,
            );
            bar_x + side_pad_vis
        } else {
            match cfg.icon_align {
                IconAlign::Left => bar_x + 16.0,
                IconAlign::Right => (bar_x + bar_w - tray_w - 18.0 - cluster_w).max(bar_x + 16.0),
                IconAlign::Center => (bar_x + (bar_w - cluster_w) * 0.5)
                    .clamp(bar_x + 16.0, (bar_x + bar_w - tray_w - 16.0 - cluster_w).max(bar_x + 16.0)),
            }
        };
        let bar_cy = bar_y + bar_h_vis * 0.5;
        draw_win11_start_emblem(
            dc,
            cluster_x + icon_sz_vis * 0.5,
            bar_cy,
            icon_sz_vis * 0.80,
            dark,
            false,
            false,
        );
        if show_p_search {
            draw_win11_search_icon(
                dc,
                cluster_x + icon_sz_vis + icon_gap_vis + icon_sz_vis * 0.5,
                bar_cy,
                icon_sz_vis * 0.68,
                pal.text_primary,
            );
        }
        let pitch = icon_sz_vis + icon_gap_vis;
        if show_p_task_view {
            let offset = (1 + u32::from(show_p_search)) as f32 * pitch;
            crate::render::draw_win11_task_view_icon(
                dc,
                cluster_x + offset + icon_sz_vis * 0.5,
                bar_cy,
                icon_sz_vis * 0.78,
                dark,
                false,
                false,
            );
        }
        let origin_x = cluster_x + controls_w;
        let mut eff_bounces = vec![0.0f32; icon_count];
        for i in 0..icon_count {
            let click_b = preview_bounces.get(i).copied().unwrap_or(0.0);
            let hb_inten = preview_hover_int.get(i).copied().unwrap_or(0.0);
            let (hb_lift, _) = eval_hover_bounce_wave(preview_hover_phase, hb_inten, cfg.hover_bounce_height);
            eff_bounces[i] = click_b + hb_lift;
        }
        let mut slots = compute_dock_slots(
            &preview_scales[..icon_count.min(preview_scales.len())],
            &eff_bounces,
            icon_sz_vis,
            icon_gap_vis,
            origin_x,
            bar_y,
            bar_h_vis,
            0.0,
            is_top,
        );
        let clip_right = (bar_x + bar_w - tray_w - 8.0).max(origin_x + 40.0).min(x + w - 4.0);
        let left_limit = origin_x.max(bar_x + 6.0);
        Self::constrain_preview_slots(&mut slots, left_limit, clip_right);
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: bar_x.max(x),
                    top: y,
                    right: clip_right,
                    bottom: y + h,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
        Self::draw_specimen_icons(
            hits,
            icons,
            preview_apps,
            dc,
            &slots,
            hovered,
            is_top,
            is_dock,
            bar_y,
            bar_h_vis,
            dark,
            fc.accent,
            c_clip,
        );
        unsafe {
            dc.PopAxisAlignedClip();
        }
        if is_dock {
            let sep_x = bar_x + bar_w - tray_w - 8.0;
            if sep_x > origin_x + 20.0 {
                let sep_h = (bar_h_vis * 0.46).max(12.0);
                let sep_y = bar_y + (bar_h_vis - sep_h) * 0.5;
                let sep_col = if dark {
                    Rgba::new(255, 255, 255, 0.26)
                } else {
                    Rgba::new(0, 0, 0, 0.14)
                };
                fill_rect(dc, sep_x, sep_y, 1.0, sep_h, sep_col);
            }
        }

        let mut dot_x = bar_x + bar_w - tray_w;
        if show_p_ime {
            draw_text(
                dc,
                "中",
                &engine.fonts.clock_date,
                dot_x,
                bar_y,
                14.0,
                bar_h_vis,
                pal.text_secondary,
            );
            dot_x += 15.0;
        }
        for (show, glyph) in [
            (cfg.show_bar_wifi, "\u{E701}"),
            (cfg.show_bar_volume, crate::render::volume_level_glyph(0.85, false)),
            (cfg.show_bar_battery, crate::render::battery_level_glyph(85, false)),
        ] {
            if show {
                draw_text(
                    dc,
                    glyph,
                    &engine.fonts.icon_sm,
                    dot_x,
                    bar_y,
                    14.0,
                    bar_h_vis,
                    pal.text_secondary,
                );
                dot_x += 13.0 + cfg.tray_outer_gap * 0.35;
            }
        }
        let clock_px = bar_x + bar_w - if show_p_notif { 58.0 } else { 46.0 };
        draw_text(
            dc,
            "16:40",
            &engine.fonts.clock_date,
            clock_px,
            bar_y,
            40.0,
            bar_h_vis,
            pal.text_primary,
        );
        if show_p_notif {
            draw_text(
                dc,
                "\u{EA8F}",
                &engine.fonts.icon_xs,
                bar_x + bar_w - 18.0,
                bar_y,
                12.0,
                bar_h_vis,
                pal.text_secondary,
            );
        }

        // Context-targeted 2.5x Detail Loupe ONLY while dragging fine-detail sliders
        if let Some(zoom_kind) = detail_zoom {
            let zw = 176.0;
            let zh = 84.0;
            let zx = (x + w - zw - 12.0).max(x + 12.0);
            let zy = if is_top {
                bar_y + bar_h_vis + 14.0
            } else {
                (bar_y - zh - 12.0).max(y + 40.0)
            };
            fill_round_rect(dc, zx, zy, zw, zh, 8.0, Rgba::new(16, 20, 30, 0.94));
            let lx = zx + 10.0;
            let ly = zy + 24.0;
            let lw = zw - 20.0;
            let lh = zh - 32.0;
            let blur_norm = cfg.glass_blur.clamp(0.0, 1.0);
            let blur_mix = crate::render::compute_glass_backdrop_opacity(cfg.material, cfg.glass_blur);
            let heavy_t = if cfg.material == BackdropMaterial::LiquidGlass {
                ((blur_norm - 0.25) / 0.75).clamp(0.0, 1.0) * 0.55
            } else {
                ((blur_norm - 0.15) / 0.85).clamp(0.0, 1.0)
            };
            let draw_zoomed_wp = |dx: f32, dy: f32, dw: f32, dh: f32, r_px: f32, with_blur: bool| {
                let dst_zoom = D2D_RECT_F {
                    left: dx,
                    top: dy,
                    right: dx + dw,
                    bottom: dy + dh,
                };
                if let Some(ws) = wp {
                    let crop_w = (dw / 2.5).max(16.0).min(w);
                    let crop_h = (dh / 2.5).max(12.0).min(h);
                    let cl = (bar_x - x + bar_w * 0.48).clamp(0.0, (w - crop_w).max(0.0));
                    let ct = (bar_y - y).clamp(0.0, (h - crop_h).max(0.0));
                    let zoom_crop = (
                        D2D_RECT_F {
                            left: cl,
                            top: ct,
                            right: cl + crop_w,
                            bottom: ct + crop_h,
                        },
                        w,
                        h,
                    );
                    if let Some(ref b_sharp) = ws.bmp {
                        draw_wallpaper_crop_rounded(dc, b_sharp, ws.fit, dst_zoom, r_px, zoom_crop, 1.0);
                    }
                    if with_blur && blur_mix > 0.01 {
                        if let Some(ref b_light) = ws.bmp_blur_light {
                            draw_wallpaper_crop_rounded(dc, b_light, ws.fit, dst_zoom, r_px, zoom_crop, blur_mix);
                        }
                        if heavy_t > 0.01 {
                            if let Some(ref b_heavy) = ws.bmp_blur_heavy {
                                draw_wallpaper_crop_rounded(dc, b_heavy, ws.fit, dst_zoom, r_px, zoom_crop, heavy_t);
                            }
                        }
                    }
                } else {
                    crate::render::fill_vertical_gradient_round_rect(
                        dc,
                        dx,
                        dy,
                        dw,
                        dh,
                        r_px,
                        Rgba::new(40, 118, 206, 0.92),
                        Rgba::new(64, 152, 232, 0.88),
                        Rgba::new(30, 88, 168, 0.94),
                    );
                }
            };

            let clip_rc = D2D_RECT_F {
                left: lx,
                top: ly,
                right: lx + lw,
                bottom: ly + lh,
            };
            unsafe {
                dc.PushAxisAlignedClip(&clip_rc, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            match zoom_kind {
                DetailZoomKind::SurfaceClarity => {
                    let lr = if is_dock { (cfg.dock_corner_radius * 0.9).clamp(4.0, 20.0) } else { 0.0 };
                    if matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                        draw_zoomed_wp(lx, ly, lw, lh, lr, true);
                    }
                    if is_dock {
                        crate::render::draw_atrium_dock_glass(
                            dc,
                            lx,
                            ly,
                            lw,
                            lh,
                            lr,
                            pal.bar_tint,
                            pal,
                            cfg.material,
                            cfg.dock_shadow_strength,
                            cfg.dock_highlight_strength,
                        );
                    } else {
                        draw_glass_surface(
                            dc,
                            lx,
                            ly,
                            lw,
                            lh,
                            0.0,
                            pal.bar_tint,
                            pal,
                            cfg.material,
                        );
                    }
                }
                DetailZoomKind::EdgeHighlight => {
                    // Dark high-contrast slate exterior so the magnified 2.5x glass border pops unmistakably
                    fill_round_rect(dc, lx, ly, lw, lh, 4.0, Rgba::new(14, 19, 28, 1.0));
                    let bx = lx + 18.0;
                    let by = ly + 13.0;
                    let bw = lw + 20.0;
                    let bh = lh + 20.0;
                    let mr = if is_dock { (bar_r * 1.9).clamp(10.0, 32.0) } else { 0.0 };
                    if matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                        draw_zoomed_wp(bx, by, bw, bh, mr, true);
                    }
                    if pal.bar_tint.a > 0.002 || !matches!(cfg.material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
                        fill_round_rect(dc, bx, by, bw, bh, mr, pal.bar_tint);
                    }
                    let hi = if cfg.liquid_specular { cfg.dock_highlight_strength.clamp(0.0, 1.0) } else { 0.0 };
                    let sheen_a = (0.055 * hi).clamp(0.0, 0.075);
                    if sheen_a > 0.002 {
                        crate::render::fill_vertical_gradient_round_rect(
                            dc,
                            bx,
                            by,
                            bw,
                            20.0,
                            mr,
                            Rgba::new(255, 255, 255, sheen_a),
                            Rgba::new(255, 255, 255, sheen_a * 0.25),
                            Rgba::new(255, 255, 255, 0.0),
                        );
                    }
                    // 2.5x magnified outer specular stroke (~2.6px wide) matching Atrium catchlight
                    if cfg.liquid_specular {
                        let rim_tl = (0.34 + 0.50 * hi).clamp(0.26, 0.92);
                        let rim_mid = (0.10 + 0.14 * hi).clamp(0.06, 0.26);
                        let rim_br = (0.18 + 0.22 * hi).clamp(0.12, 0.44);
                        crate::render::stroke_linear_gradient_round_rect(
                            dc,
                            bx + 1.0,
                            by + 1.0,
                            bw - 2.0,
                            bh - 2.0,
                            mr,
                            2.6,
                            &[
                                (0.0, Rgba::new(255, 255, 255, rim_tl)),
                                (0.42, Rgba::new(255, 255, 255, rim_mid)),
                                (1.0, Rgba::new(255, 255, 255, rim_br)),
                            ],
                            windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: bx, y: by },
                            windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: lx + lw, y: ly + lh },
                        );
                    } else {
                        stroke_round_rect(dc, bx + 1.0, by + 1.0, bw - 2.0, bh - 2.0, mr, 2.2, pal.border);
                    }
                    // Tiny accent pointer dot on magnified rim
                    fill_round_rect(dc, bx + if is_dock { mr * 0.42 } else { 18.0 }, by - 2.0, 5.0, 5.0, 2.5, fc.accent);
                }
                DetailZoomKind::OuterShadow => {
                    // Bright daylight canvas so outer drop-shadow attenuation is immediately visible
                    crate::render::fill_vertical_gradient_round_rect(
                        dc,
                        lx,
                        ly,
                        lw,
                        lh,
                        4.0,
                        Rgba::new(228, 240, 252, 1.0),
                        Rgba::new(238, 246, 255, 1.0),
                        Rgba::new(246, 250, 255, 1.0),
                    );
                    let bx = lx + 26.0;
                    let by = ly - 16.0;
                    let bw = lw + 12.0;
                    let bh = lh - 2.0;
                    let mr = (cfg.dock_corner_radius * 1.15).clamp(8.0, 28.0);
                    crate::render::draw_atrium_dock_glass(
                        dc,
                        bx,
                        by,
                        bw,
                        bh,
                        mr,
                        pal.bar_tint,
                        pal,
                        cfg.material,
                        cfg.dock_shadow_strength,
                        cfg.dock_highlight_strength,
                    );
                }
                DetailZoomKind::CornerRadius => {
                    fill_round_rect(dc, lx, ly, lw, lh, 4.0, Rgba::new(16, 21, 32, 1.0));
                    let bx = lx + 16.0;
                    let by = ly + 10.0;
                    let bw = lw + 20.0;
                    let bh = lh + 20.0;
                    let mr = (cfg.dock_corner_radius * 1.35).clamp(6.0, 38.0);
                    draw_zoomed_wp(bx, by, bw, bh, mr, true);
                    draw_glass_surface(dc, bx, by, bw, bh, mr, pal.bar_tint, pal, cfg.material);
                    stroke_round_rect(dc, bx + 1.0, by + 1.0, bw - 2.0, bh - 2.0, mr, 2.2, fc.accent);
                    draw_text(
                        dc,
                        &format!("R {:.0}px", cfg.dock_corner_radius),
                        &engine.fonts.clock_date,
                        lx + lw - 54.0,
                        ly + lh - 18.0,
                        50.0,
                        16.0,
                        Rgba::new(255, 255, 255, 0.92),
                    );
                }
                DetailZoomKind::EndPadding => {
                    fill_round_rect(dc, lx, ly, lw, lh, 4.0, Rgba::new(16, 21, 32, 1.0));
                    let bx = lx + 10.0;
                    let by = ly + 7.0;
                    let bw = lw + 24.0;
                    let bh = lh - 14.0;
                    let mr = (bar_r * 1.25).clamp(6.0, bh * 0.5);
                    draw_zoomed_wp(bx, by, bw, bh, mr, true);
                    draw_glass_surface(dc, bx, by, bw, bh, mr, pal.bar_tint, pal, cfg.material);
                    let pad_vis = (cfg.dock_padding * 1.6).clamp(8.0, 44.0);
                    fill_round_rect(dc, bx, by + 2.0, pad_vis, bh - 4.0, 2.0, fc.accent.with_alpha(0.24));
                    let rule_y = by + bh * 0.5;
                    fill_round_rect(dc, bx + 1.0, rule_y - 1.0, (pad_vis - 2.0).max(2.0), 2.0, 1.0, fc.accent);
                    fill_round_rect(dc, bx + pad_vis, by + 6.0, bh - 12.0, bh - 12.0, 6.0, Rgba::new(96, 205, 255, 0.85));
                    draw_text(
                        dc,
                        &format!("{:.0}px", cfg.dock_padding),
                        &engine.fonts.clock_date,
                        bx + pad_vis + bh - 4.0,
                        by + (bh - 16.0) * 0.5,
                        46.0,
                        16.0,
                        Rgba::new(255, 255, 255, 0.92),
                    );
                }
            }
            unsafe {
                dc.PopAxisAlignedClip();
            }
            stroke_round_rect(
                dc,
                zx + 0.5,
                zy + 0.5,
                zw - 1.0,
                zh - 1.0,
                8.0,
                1.5,
                fc.accent,
            );
            draw_text(
                dc,
                &format!("{} · 2.5×", active_dim_hint.unwrap_or(s.hint_drag_detail_zoom)),
                &engine.fonts.clock_date,
                zx + 8.0,
                zy + 4.0,
                zw - 16.0,
                16.0,
                Rgba::new(255, 255, 255, 0.94),
            );
        }

        if layer_pushed {
            unsafe {
                dc.PopLayer();
            }
        }
        stroke_round_rect(
            dc,
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            8.0,
            1.0,
            fc.card_border,
        );

        Some(HeroMeta {
            zone: HitRect::new(origin_x - 20.0, bar_y - 16.0, icons_w + 40.0, bar_h_vis + 24.0),
            origin_x,
            pitch,
            count: icon_count,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_material_swatch_strip(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        hovered: Option<usize>,
        pressed: Option<usize>,
        _dragging_slider: Option<&SettingAct>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let mats = [
            (BackdropMaterial::LiquidGlass, s.mat_liquid),
            (BackdropMaterial::Acrylic, s.mat_acrylic),
            (BackdropMaterial::Mica, s.mat_mica),
            (BackdropMaterial::MicaAlt, s.mat_mica_alt),
            (BackdropMaterial::Solid, s.mat_solid),
        ];
        let mat_count = mats.len();
        let cols = Self::compute_adaptive_grid_cols(w, 96.0, 5, 8.0);
        let mw = ((w - (cols.saturating_sub(1) as f32) * 8.0) / cols as f32).max(40.0);
        for (mi, (m, lbl)) in mats.into_iter().enumerate() {
            let col_i = mi % cols;
            let row_i = mi / cols;
            let r = HitRect::new(
                x + col_i as f32 * (mw + 8.0),
                *y + row_i as f32 * 64.0,
                mw,
                56.0,
            );
            let active = cfg.material == m;
            let st = Self::item_state(hits.len(), hovered, pressed, false);
            let bg = if active {
                fc.card_active
            } else if st == ControlVisualState::Pressed {
                fc.ctrl_pressed
            } else if st == ControlVisualState::Hover {
                fc.card_hover
            } else {
                fc.card_bg
            };
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
            // Rich material swatch preview matching each material's own Atrium optical preset
            let sx = r.x + 8.0;
            let sy = r.y + 8.0;
            let sw = r.w - 16.0;
            let sh = 20.0;
            let mut sw_cfg = cfg.clone();
            sw_cfg.apply_material_preset(m);
            let sw_pal = ThemePalette::with_glass_options(
                fc.dark,
                sw_cfg.glass_opacity,
                m,
                sw_cfg.mica_tint_strength,
                sw_cfg.solid_color_preset,
                true,
                sw_cfg.glass_blur,
                sw_cfg.glass_refraction,
                sw_cfg.glass_tint,
                sw_cfg.dock_highlight_strength,
            );
            match m {
                BackdropMaterial::LiquidGlass => {
                    crate::render::fill_vertical_gradient_round_rect(
                        dc,
                        sx,
                        sy,
                        sw,
                        sh,
                        4.0,
                        Rgba::new(64, 172, 242, 0.92),
                        Rgba::new(42, 120, 212, 0.90),
                        Rgba::new(78, 92, 206, 0.88),
                    );
                }
                BackdropMaterial::Acrylic => {
                    crate::render::fill_vertical_gradient_round_rect(
                        dc,
                        sx,
                        sy,
                        sw,
                        sh,
                        4.0,
                        Rgba::new(138, 178, 214, 0.72),
                        Rgba::new(104, 146, 186, 0.72),
                        Rgba::new(84, 120, 158, 0.76),
                    );
                }
                _ => {}
            }
            draw_glass_surface(dc, sx, sy, sw, sh, 4.0, sw_pal.bar_tint, &sw_pal, m);
            stroke_round_rect(
                dc,
                r.x + 0.5,
                r.y + 0.5,
                r.w - 1.0,
                r.h - 1.0,
                6.0,
                if active { 1.5 } else { 1.0 },
                if active { fc.accent } else { fc.card_border },
            );
            draw_text(
                dc,
                lbl,
                &engine.fonts.clock_date,
                r.x + 2.0,
                r.y + 32.0,
                r.w - 4.0,
                18.0,
                if active { fc.accent } else { fc.ink_primary },
            );
            Self::push_named_hit(hits, clip, r, SettingAct::Material(m), lbl, Role::Toggle(active));
        }
        let mat_rows = (mat_count + cols - 1) / cols;
        *y += mat_rows as f32 * 64.0 + 4.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_motion_curve_card(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        cfg: &Config,
        s: &Strings,
        hovered: Option<usize>,
        pressed: Option<usize>,
        _dragging_slider: Option<&SettingAct>,
        display_hz: u32,
        curve_play_t: Option<f32>,
        popup_val: Option<f32>,
        x: f32,
        y: &mut f32,
        w: f32,
    ) {
        let stack_hdr = w < 430.0;
        let h = if stack_hdr { 182.0 } else { 148.0 };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        let pop_w = (engine.measure_text_width(
            s.motion_popup_btn,
            &engine.fonts.caption_center,
            160.0,
            24.0,
        ) + 22.0)
            .clamp(72.0, 128.0);
        let rep_w = (engine.measure_text_width(
            s.motion_replay_btn,
            &engine.fonts.caption_center,
            140.0,
            24.0,
        ) + 22.0)
            .clamp(68.0, 118.0);
        draw_text(
            dc,
            &format!("{} · {}Hz", s.motion_curve_title, display_hz),
            &engine.fonts.body_bold_left,
            x + 16.0,
            *y + 10.0,
            if stack_hdr {
                (w - 32.0).max(40.0)
            } else {
                (w - pop_w - rep_w - 48.0).max(40.0)
            },
            24.0,
            fc.ink_primary,
        );

        let (r_rep, r_pop) = if stack_hdr {
            let bw = ((w - 40.0) * 0.5).max(48.0);
            (
                HitRect::new(x + 16.0, *y + 39.0, bw, 26.0),
                HitRect::new(x + 24.0 + bw, *y + 39.0, bw, 26.0),
            )
        } else {
            let r_pop = HitRect::new(x + w - pop_w - 16.0, *y + 9.0, pop_w, 26.0);
            let r_rep = HitRect::new(r_pop.x - rep_w - 8.0, *y + 9.0, rep_w, 26.0);
            (r_rep, r_pop)
        };
        let st_rep = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_fluent_btn(dc, r_rep, 4.0, fc, st_rep);
        draw_text(
            dc,
            s.motion_replay_btn,
            &engine.fonts.caption_center,
            r_rep.x,
            r_rep.y,
            r_rep.w,
            r_rep.h,
            fc.accent,
        );
        Self::push_scroll_hit(hits, clip, r_rep, SettingAct::ReplayCurve, false);

        let st_pop = Self::item_state(hits.len(), hovered, pressed, false);
        if popup_val.is_some() {
            fill_round_rect(dc, r_pop.x, r_pop.y, r_pop.w, r_pop.h, 4.0, fc.card_active);
            stroke_round_rect(
                dc,
                r_pop.x + 0.5,
                r_pop.y + 0.5,
                r_pop.w - 1.0,
                r_pop.h - 1.0,
                4.0,
                1.0,
                fc.accent.with_alpha(0.6),
            );
        } else {
            Self::draw_fluent_btn(dc, r_pop, 4.0, fc, st_pop);
        }
        draw_text(
            dc,
            s.motion_popup_btn,
            &engine.fonts.caption_center,
            r_pop.x,
            r_pop.y,
            r_pop.w,
            r_pop.h,
            fc.accent,
        );
        Self::push_scroll_hit(hits, clip, r_pop, SettingAct::DemoPopup, false);

        let px = x + 16.0;
        let py = *y + if stack_hdr { 74.0 } else { 40.0 };
        let pw = (w - 32.0).max(40.0);
        let ph = 86.0;
        fill_round_rect(dc, px, py, pw, ph, 6.0, fc.ctrl_bg);
        let y_zero = py + ph * 0.84;
        let y_one = py + ph * 0.30;
        let map_y = |v: f32| (y_zero - v * (y_zero - y_one)).clamp(py + 6.0, py + ph - 6.0);
        fill_rect(dc, px + 8.0, y_zero, pw - 16.0, 1.0, fc.divider);
        let curve = sample_spring_curve(cfg.spring_response, cfg.spring_bounce, 64, 0.85);
        let pts: Vec<(f32, f32)> = curve
            .iter()
            .map(|&(tf, val)| (px + 10.0 + tf * (pw - 20.0), map_y(val)))
            .collect();
        draw_polyline(dc, &pts, 2.2, fc.accent);
        if let Some(pt) = curve_play_t {
            let t = pt.clamp(0.0, 1.0);
            let idx = ((t * (curve.len() - 1) as f32).floor() as usize).min(curve.len() - 1);
            let dot_x = px + 10.0 + t * (pw - 20.0);
            let dot_y = map_y(curve[idx].1);
            fill_round_rect(dc, dot_x - 5.0, dot_y - 5.0, 10.0, 10.0, 5.0, fc.accent);
        }
        *y += h + 12.0;
    }

    fn constrain_preview_slots(
        slots: &mut [crate::taskbar::IconSlotLayout],
        left_limit: f32,
        right_limit: f32,
    ) {
        if slots.is_empty() || right_limit <= left_limit + 4.0 {
            return;
        }
        let avail = right_limit - left_limit;
        let min_l = slots
            .iter()
            .map(|s| s.center_x - s.size * 0.5)
            .fold(f32::INFINITY, f32::min);
        let max_r = slots
            .iter()
            .map(|s| s.center_x + s.size * 0.5)
            .fold(f32::NEG_INFINITY, f32::max);
        let span = (max_r - min_l).max(1.0);
        if span > avail {
            let k = (avail / span).clamp(0.05, 1.0);
            for s in slots.iter_mut() {
                s.size *= k;
                s.center_x = left_limit + (s.center_x - min_l) * k;
            }
        } else if max_r > right_limit {
            let need_left = max_r - right_limit;
            let slack_left = (min_l - left_limit).max(0.0);
            let shift = need_left.min(slack_left);
            for s in slots.iter_mut() {
                s.center_x -= shift;
            }
        } else if min_l < left_limit {
            let shift = (left_limit - min_l).min((right_limit - max_r).max(0.0));
            for s in slots.iter_mut() {
                s.center_x += shift;
            }
        }
        let l_bound = left_limit.ceil() as i32;
        let r_bound = right_limit.floor() as i32;
        for s in slots.iter_mut() {
            let half = s.size * 0.5;
            let left = ((s.center_x - half).round() as i32).max(l_bound);
            let right = ((s.center_x + half).round() as i32).min(r_bound).max(left + 1);
            s.hit_rect = RECT {
                left,
                top: (s.center_y - half).round() as i32,
                right,
                bottom: (s.center_y + half).round() as i32,
            };
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_specimen_icons(
        hits: &mut Vec<HitItem>,
        icons: &mut IconCache,
        preview_apps: &[(String, String, isize)],
        dc: &ID2D1DeviceContext,
        slots: &[crate::taskbar::IconSlotLayout],
        hovered: Option<usize>,
        expand_downward: bool,
        is_dock: bool,
        bar_y: f32,
        bar_h: f32,
        dark: bool,
        accent: Rgba,
        clip: (f32, f32),
    ) {
        let palette = [
            (Rgba::new(56, 146, 232, 1.0), Rgba::new(220, 240, 255, 0.92)),
            (Rgba::new(224, 118, 72, 1.0), Rgba::new(255, 236, 224, 0.92)),
            (Rgba::new(42, 168, 124, 1.0), Rgba::new(220, 250, 236, 0.92)),
            (Rgba::new(230, 164, 48, 1.0), Rgba::new(255, 246, 218, 0.92)),
            (Rgba::new(88, 108, 224, 1.0), Rgba::new(232, 236, 255, 0.92)),
            (Rgba::new(214, 86, 118, 1.0), Rgba::new(255, 228, 236, 0.92)),
        ];

        for (i, sl) in slots.iter().enumerate() {
            let sz = sl.size;
            let ix = sl.center_x - sz * 0.5;
            let iy = sl.center_y - sz * 0.5;
            let r = (sz * 0.24).clamp(4.0, 8.0);
            let hov = hovered == Some(hits.len());

            let real_bmp = preview_apps
                .get(i)
                .and_then(|(key, path, hwnd)| icons.get_or_extract(dc, key, path, *hwnd));

            if let Some(bmp) = real_bmp {
                if is_dock {
                    let sh_pad = (sz * 0.08).clamp(1.0, 2.5);
                    fill_round_rect(
                        dc,
                        ix + sh_pad * 0.3,
                        iy + 1.0 + sh_pad * 0.3,
                        sz - sh_pad * 0.6,
                        sz - sh_pad * 0.6,
                        r,
                        Rgba::new(0, 0, 0, if dark { 0.24 } else { 0.14 }),
                    );
                }
                draw_bitmap(
                    dc,
                    &bmp,
                    D2D_RECT_F {
                        left: ix,
                        top: iy,
                        right: ix + sz,
                        bottom: iy + sz,
                    },
                );
                if hov {
                    stroke_round_rect(
                        dc,
                        ix - 1.5,
                        iy - 1.5,
                        sz + 3.0,
                        sz + 3.0,
                        r,
                        1.0,
                        Rgba::new(255, 255, 255, 0.45),
                    );
                }
            } else {
                let (bg, fg) = palette[i % palette.len()];
                fill_round_rect(dc, ix, iy, sz, sz, r, bg);
                let em = sz * 0.44;
                let ex = sl.center_x - em * 0.5;
                let ey = sl.center_y - em * 0.5;
                match i % 3 {
                    0 => fill_round_rect(dc, ex, ey, em, em, em * 0.25, fg),
                    1 => {
                        fill_round_rect(dc, ex, ey + em * 0.12, em, em * 0.24, 2.0, fg);
                        fill_round_rect(dc, ex, ey + em * 0.56, em * 0.72, em * 0.24, 2.0, fg);
                    }
                    _ => fill_round_rect(dc, ex, ey, em, em, em * 0.5, fg),
                }
            }

            if i < 3 {
                let (ind_w, ind_h) = if is_dock {
                    (if i == 0 { 6.5 } else { 3.2 }, 3.2)
                } else {
                    (if i == 0 { (sz * 0.42).max(8.0) } else { 5.0 }, 2.5)
                };
                let ind_y = if expand_downward {
                    bar_y + 2.0
                } else {
                    bar_y + bar_h - if is_dock { 4.8 } else { 4.5 }
                };
                let ind_col = if i == 0 {
                    if dark {
                        Rgba::new(255, 255, 255, 0.92)
                    } else {
                        accent
                    }
                } else if dark {
                    Rgba::new(255, 255, 255, 0.52)
                } else {
                    Rgba::new(29, 29, 31, 0.36)
                };
                fill_round_rect(
                    dc,
                    sl.center_x - ind_w * 0.5,
                    ind_y,
                    ind_w,
                    ind_h,
                    ind_h * 0.5,
                    ind_col,
                );
            }

            let hit = HitRect::new(
                sl.hit_rect.left as f32,
                sl.hit_rect.top as f32,
                (sl.hit_rect.right - sl.hit_rect.left).max(1) as f32,
                (sl.hit_rect.bottom - sl.hit_rect.top).max(12) as f32,
            );
            Self::push_scroll_hit(hits, clip, hit, SettingAct::PreviewIcon(i), false);
        }
    }

    // --- Shared WinUI 3 Fluent Primitives (Zero shadow halos, 4 DIP buttons, 8 DIP cards) ---

    fn draw_section_heading(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        x: f32,
        y: &mut f32,
        w: f32,
        title: &str,
    ) {
        draw_text(
            dc,
            title,
            &engine.fonts.caption_bold_left,
            x + 2.0,
            *y + 4.0,
            (w - 4.0).max(40.0),
            20.0,
            fc.ink_secondary,
        );
        *y += 28.0;
    }

    fn draw_fluent_card(
        dc: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fc: &FluentColors,
    ) {
        fill_round_rect(dc, x, y, w, h, 6.0, fc.card_bg);
        stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 6.0, 1.0, fc.card_border);
    }

    fn draw_fluent_btn(
        dc: &ID2D1DeviceContext,
        r: HitRect,
        radius: f32,
        fc: &FluentColors,
        state: ControlVisualState,
    ) {
        let bg = match state {
            ControlVisualState::Hover => fc.ctrl_hover,
            ControlVisualState::Pressed | ControlVisualState::Dragging => fc.ctrl_pressed,
            _ => fc.ctrl_bg,
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, radius, bg);
        stroke_round_rect(
            dc,
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            radius,
            1.0,
            fc.ctrl_border,
        );
        if state != ControlVisualState::Pressed {
            fill_rect(
                dc,
                r.x + radius,
                r.y + r.h - 1.0,
                (r.w - radius * 2.0).max(0.0),
                1.0,
                fc.ctrl_border.with_alpha((fc.ctrl_border.a * 1.45).min(0.45)),
            );
        }
    }

    fn draw_insp_label(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
    ) {
        draw_text(
            dc,
            label,
            &engine.fonts.caption_bold_left,
            x,
            *y + 2.0,
            w,
            18.0,
            fc.ink_secondary,
        );
        *y += 22.0;
    }

    fn compute_proportional_seg_widths(measured: &[f32], total_w: f32, gap: f32) -> Vec<f32> {
        let n = measured.len();
        if n == 0 {
            return Vec::new();
        }
        let avail = (total_w - gap * (n.saturating_sub(1) as f32)).max(n as f32 * 24.0);
        if n == 1 {
            return vec![avail];
        }
        let min_m = measured.iter().copied().fold(f32::INFINITY, f32::min).max(1.0);
        let max_m = measured.iter().copied().fold(0.0f32, f32::max);
        if max_m <= min_m * 1.35 {
            return vec![avail / n as f32; n];
        }
        let weights: Vec<f32> = measured.iter().map(|m| (m + 22.0).max(28.0)).collect();
        let w_sum: f32 = weights.iter().sum();
        if w_sum <= 1e-3 {
            return vec![avail / n as f32; n];
        }
        weights.into_iter().map(|wt| avail * (wt / w_sum)).collect()
    }

    fn measure_compact_seg_needed_w(engine: &RenderEngine, opts: &[(&str, bool, SettingAct)], row_h: f32) -> f32 {
        let mut needed_w = 0.0f32;
        for (oi, (txt, _, _)) in opts.iter().enumerate() {
            let tw = engine.measure_text_width(txt, &engine.fonts.caption_bold_center, 260.0, row_h);
            needed_w += tw + 26.0 + if oi > 0 { 2.0 } else { 0.0 };
        }
        needed_w
    }

    fn draw_compact_seg_height(engine: &RenderEngine, opts: &[(&str, bool, SettingAct)], w: f32, single_h: f32) -> f32 {
        let needed_w = Self::measure_compact_seg_needed_w(engine, opts, single_h);
        let rows = Self::compute_responsive_seg_rows(opts.len(), needed_w, (w - 4.0).max(40.0));
        if rows == 2 {
            single_h * 2.0 + 4.0
        } else {
            single_h
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_compact_seg(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        opts: &[(&str, bool, SettingAct)],
    ) {
        fill_round_rect(dc, x, y, w, h, 4.0, fc.ctrl_bg);
        stroke_round_rect(
            dc,
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            4.0,
            1.0,
            fc.ctrl_border,
        );
        let pad = 2.0;
        let gap = 2.0;
        let measured: Vec<f32> = opts
            .iter()
            .map(|(txt, _, _)| engine.measure_text_width(txt, &engine.fonts.caption_bold_center, 320.0, h))
            .collect();
        let needed_w: f32 = measured.iter().enumerate().map(|(oi, mw)| mw + 26.0 + if oi > 0 { 2.0 } else { 0.0 }).sum();
        let rows = Self::compute_responsive_seg_rows(opts.len(), needed_w, (w - pad * 2.0).max(40.0));
        if rows == 2 && h >= 44.0 {
            let mid = (opts.len() + 1) / 2;
            let row_h = ((h - pad * 2.0 - gap) * 0.5).max(18.0);
            for (row_idx, chunk) in [&opts[..mid], &opts[mid..]].iter().enumerate() {
                let slice_m = if row_idx == 0 { &measured[..mid] } else { &measured[mid..] };
                let widths = Self::compute_proportional_seg_widths(slice_m, (w - pad * 2.0).max(20.0), gap);
                let by = y + pad + row_idx as f32 * (row_h + gap);
                let mut bx = x + pad;
                for (i, (txt, active, act)) in chunk.iter().enumerate() {
                    let bw = widths[i];
                    let r = HitRect::new(bx, by, bw, row_h);
                    bx += bw + gap;
                    let st = Self::item_state(hits.len(), hovered, pressed, false);
                    if *active {
                        fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.card_active);
                        stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 4.0, 1.0, fc.accent.with_alpha(0.65));
                    } else if st == ControlVisualState::Hover {
                        fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.nav_hover);
                    } else if st == ControlVisualState::Pressed {
                        fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
                    }
                    let fg = if *active { fc.accent } else if st != ControlVisualState::Rest { fc.ink_primary } else { fc.ink_secondary };
                    draw_text(
                        dc,
                        txt,
                        if *active { &engine.fonts.caption_bold_center } else { &engine.fonts.caption_center },
                        r.x + 2.0,
                        r.y,
                        (r.w - 4.0).max(8.0),
                        r.h,
                        fg,
                    );
                    Self::push_named_hit(hits, clip, r, act.clone(), txt, Role::Toggle(*active));
                }
            }
            return;
        }
        let widths = Self::compute_proportional_seg_widths(&measured, (w - pad * 2.0).max(20.0), gap);
        let by = y + pad;
        let bh = h - pad * 2.0;
        let mut bx = x + pad;
        let mut active_bounds: Option<(f32, f32)> = None;
        {
            let mut scan_x = pad;
            for (i, &(_, active, _)) in opts.iter().enumerate() {
                let bw = widths[i];
                if active {
                    active_bounds = Some((scan_x, bw));
                    break;
                }
                scan_x += bw + gap;
            }
        }
        let pill_rect = active_bounds.map(|(target_rel_x, target_w)| {
            let mut h = DefaultHasher::new();
            opts.len().hash(&mut h);
            for &(txt, _, _) in opts {
                txt.hash(&mut h);
            }
            let key = h.finish();
            let (rel_x, pw) = with_ui_anim((target_rel_x, target_w), |anim, en| {
                anim.seg_pill_bounds(key, target_rel_x, target_w, en)
            });
            HitRect::new(x + rel_x, by, pw, bh)
        });
        for (i, (_, active, _)) in opts.iter().enumerate() {
            let bw = widths[i];
            let r = HitRect::new(bx, by, bw, bh);
            bx += bw + gap;
            let st = Self::item_state(hits.len() + i, hovered, pressed, false);
            if !*active {
                if st == ControlVisualState::Hover {
                    fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.nav_hover);
                } else if st == ControlVisualState::Pressed {
                    fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
                }
            }
        }
        if let Some(pr) = pill_rect {
            fill_round_rect(dc, pr.x, pr.y, pr.w, pr.h, 4.0, fc.card_active);
            stroke_round_rect(
                dc,
                pr.x + 0.5,
                pr.y + 0.5,
                (pr.w - 1.0).max(1.0),
                (pr.h - 1.0).max(1.0),
                4.0,
                1.0,
                fc.accent.with_alpha(0.65),
            );
        }
        bx = x + pad;
        for (i, (txt, active, act)) in opts.iter().enumerate() {
            let bw = widths[i];
            let r = HitRect::new(bx, by, bw, bh);
            bx += bw + gap;
            let st = Self::item_state(hits.len(), hovered, pressed, false);
            let fg = if *active {
                fc.accent
            } else if st != ControlVisualState::Rest {
                fc.ink_primary
            } else {
                fc.ink_secondary
            };
            draw_text(
                dc,
                txt,
                if *active {
                    &engine.fonts.caption_bold_center
                } else {
                    &engine.fonts.caption_center
                },
                r.x + 2.0,
                r.y,
                r.w - 4.0,
                r.h,
                fg,
            );
            Self::push_named_hit(hits, clip, r, act.clone(), txt, Role::Toggle(*active));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_insp_combo(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        id: ComboId,
        opts: &[(&str, bool, SettingAct)],
    ) {
        draw_text(dc, label, &engine.fonts.caption_left, x, *y, w, 18.0, fc.ink_secondary);
        let r = HitRect::new(x, *y + 21.0, w, 34.0);
        let is_open = open_combo == Some(id);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        if is_open {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
            stroke_round_rect(
                dc,
                r.x + 0.5,
                r.y + 0.5,
                r.w - 1.0,
                r.h - 1.0,
                4.0,
                1.5,
                fc.accent,
            );
        } else {
            Self::draw_fluent_btn(dc, r, 4.0, fc, st);
        }
        let cur_lbl = opts
            .iter()
            .find(|(_, sel, _)| *sel)
            .or_else(|| opts.first())
            .map(|(txt, _, _)| *txt)
            .unwrap_or("");
        draw_text(
            dc,
            cur_lbl,
            &engine.fonts.caption_left,
            r.x + 11.0,
            r.y,
            r.w - 34.0,
            r.h,
            fc.ink_primary,
        );
        let open_p = with_ui_anim(if is_open { 1.0 } else { 0.0 }, |anim, en| {
            anim.combo_open_progress(id, is_open, en)
        });
        draw_animated_chevron(
            dc,
            r.x + r.w - 17.0,
            r.y + r.h * 0.5,
            8.5,
            1.25,
            180.0 * open_p,
            fc.ink_secondary,
        );
        Self::push_named_hit(hits, clip, r, SettingAct::ToggleCombo(id), &format!("{label} · {cur_lbl}"), Role::Button);
        if is_open && r.y + r.h > clip.0 && r.y < clip.1 {
            *pending_combo = Some(OpenComboMenu {
                id,
                trigger_rect: r,
                options: opts
                    .iter()
                    .map(|(t, sel, act)| ComboOption {
                        label: (*t).to_string(),
                        selected: *sel,
                        act: act.clone(),
                    })
                    .collect(),
            });
        }
        *y += 66.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card_combo(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        id: ComboId,
        opts: &[(&str, bool, SettingAct)],
    ) {
        let max_opt_w = opts
            .iter()
            .map(|(txt, _, _)| engine.measure_text_width(txt, &engine.fonts.caption_bold_left, 260.0, 24.0))
            .fold(100.0f32, f32::max);
        let box_w_inline = (max_opt_w + 48.0).clamp(168.0, (w * 0.44).max(168.0));
        let title_w = engine.measure_text_width(title, &engine.fonts.body_bold_left, 360.0, 24.0);
        let stack_combo = w < 430.0 || 50.0 + title_w + 18.0 + box_w_inline + 16.0 > w;
        let h = if stack_combo { 96.0 } else { 64.0 };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 16.0,
            if stack_combo { *y + 10.0 } else { *y },
            26.0,
            if stack_combo { 28.0 } else { h },
            fc.ink_secondary,
        );
        draw_text(
            dc,
            title,
            &engine.fonts.body_bold_left,
            x + 50.0,
            if stack_combo { *y + 10.0 } else { *y },
            if stack_combo {
                (w - 66.0).max(40.0)
            } else {
                (w - box_w_inline - 76.0).max(80.0)
            },
            if stack_combo { 28.0 } else { h },
            fc.ink_primary,
        );
        let r = if stack_combo {
            HitRect::new(x + 16.0, *y + 46.0, (w - 32.0).max(60.0), 34.0)
        } else {
            HitRect::new(x + w - box_w_inline - 16.0, *y + 15.0, box_w_inline, 34.0)
        };
        let is_open = open_combo == Some(id);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        if is_open {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
            stroke_round_rect(
                dc,
                r.x + 0.5,
                r.y + 0.5,
                r.w - 1.0,
                r.h - 1.0,
                4.0,
                1.5,
                fc.accent,
            );
        } else {
            Self::draw_fluent_btn(dc, r, 4.0, fc, st);
        }
        let cur_lbl = opts
            .iter()
            .find(|(_, sel, _)| *sel)
            .or_else(|| opts.first())
            .map(|(txt, _, _)| *txt)
            .unwrap_or("");
        draw_text(
            dc,
            cur_lbl,
            &engine.fonts.caption_left,
            r.x + 11.0,
            r.y,
            r.w - 34.0,
            r.h,
            fc.ink_primary,
        );
        let open_p = with_ui_anim(if is_open { 1.0 } else { 0.0 }, |anim, en| {
            anim.combo_open_progress(id, is_open, en)
        });
        draw_animated_chevron(
            dc,
            r.x + r.w - 17.0,
            r.y + r.h * 0.5,
            8.5,
            1.25,
            180.0 * open_p,
            fc.ink_secondary,
        );
        Self::push_named_hit(hits, clip, r, SettingAct::ToggleCombo(id), &format!("{title} · {cur_lbl}"), Role::Button);
        if is_open && r.y + r.h > clip.0 && r.y < clip.1 {
            *pending_combo = Some(OpenComboMenu {
                id,
                trigger_rect: r,
                options: opts
                    .iter()
                    .map(|(t, sel, act)| ComboOption {
                        label: (*t).to_string(),
                        selected: *sel,
                        act: act.clone(),
                    })
                    .collect(),
            });
        }
        *y += h + 8.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card_combo_desc(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        id: ComboId,
        opts: &[(&str, bool, SettingAct)],
    ) {
        let max_opt_w = opts
            .iter()
            .map(|(txt, _, _)| engine.measure_text_width(txt, &engine.fonts.caption_bold_left, 340.0, 24.0))
            .fold(100.0f32, f32::max);
        let box_w_inline = (max_opt_w + 48.0).clamp(156.0, (w * 0.44).max(156.0));
        let stack_combo = w < 500.0 || (w - box_w_inline - 90.0) < 160.0;
        let text_w = if stack_combo {
            (w - 66.0).max(60.0)
        } else {
            (w - box_w_inline - 84.0).max(80.0)
        };
        let title_wraps =
            engine.measure_text_width(title, &engine.fonts.body_bold_left, 600.0, 22.0) > text_w;
        let title_h = if title_wraps {
            engine
                .measure_text_height(title, &engine.fonts.body_wrap, text_w, 60.0)
                .clamp(20.0, 44.0)
        } else {
            20.0
        };
        let desc_h = if desc.is_empty() {
            0.0
        } else {
            engine
                .measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 120.0)
                .clamp(18.0, 88.0)
        };
        let body_h = title_h + if desc.is_empty() { 0.0 } else { 3.0 + desc_h };
        let h = if stack_combo {
            (14.0 + body_h + 12.0 + 34.0 + 14.0).max(98.0)
        } else {
            (body_h + 26.0).max(68.0)
        };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            if stack_combo { 52.0 } else { h },
            fc.ink_secondary,
        );
        let top_pad = if stack_combo {
            12.0
        } else {
            ((h - body_h) * 0.5).clamp(10.0, 16.0)
        };
        draw_text(
            dc,
            title,
            if title_wraps {
                &engine.fonts.body_wrap
            } else {
                &engine.fonts.body_bold_left
            },
            x + 48.0,
            *y + top_pad,
            text_w,
            title_h,
            fc.ink_primary,
        );
        if !desc.is_empty() {
            draw_text(
                dc,
                desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + top_pad + title_h + 3.0,
                text_w,
                desc_h + 2.0,
                fc.ink_secondary,
            );
        }
        let r = if stack_combo {
            HitRect::new(x + 48.0, *y + 14.0 + body_h + 10.0, (w - 64.0).max(60.0), 34.0)
        } else {
            HitRect::new(x + w - box_w_inline - 16.0, *y + (h - 34.0) * 0.5, box_w_inline, 34.0)
        };
        let is_open = open_combo == Some(id);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        if is_open {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
            stroke_round_rect(
                dc,
                r.x + 0.5,
                r.y + 0.5,
                r.w - 1.0,
                r.h - 1.0,
                4.0,
                1.5,
                fc.accent,
            );
        } else {
            Self::draw_fluent_btn(dc, r, 4.0, fc, st);
        }
        let cur_lbl = opts
            .iter()
            .find(|(_, sel, _)| *sel)
            .or_else(|| opts.first())
            .map(|(txt, _, _)| *txt)
            .unwrap_or("");
        draw_text(
            dc,
            cur_lbl,
            &engine.fonts.caption_left,
            r.x + 11.0,
            r.y,
            (r.w - 34.0).max(16.0),
            r.h,
            fc.ink_primary,
        );
        let open_p = with_ui_anim(if is_open { 1.0 } else { 0.0 }, |anim, en| {
            anim.combo_open_progress(id, is_open, en)
        });
        draw_animated_chevron(
            dc,
            r.x + r.w - 17.0,
            r.y + r.h * 0.5,
            8.5,
            1.25,
            180.0 * open_p,
            fc.ink_secondary,
        );
        Self::push_named_hit(hits, clip, r, SettingAct::ToggleCombo(id), &format!("{title} · {cur_lbl}"), Role::Button);
        if is_open && r.y + r.h > clip.0 && r.y < clip.1 {
            *pending_combo = Some(OpenComboMenu {
                id,
                trigger_rect: r,
                options: opts
                    .iter()
                    .map(|(t, sel, act)| ComboOption {
                        label: (*t).to_string(),
                        selected: *sel,
                        act: act.clone(),
                    })
                    .collect(),
            });
        }
        *y += h + 8.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card_action(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        btn_label: &str,
        btn_color: Rgba,
        act: SettingAct,
    ) {
        let btn_w = (engine.measure_text_width(btn_label, &engine.fonts.caption_bold_center, 200.0, 24.0)
            + 28.0)
            .clamp(92.0, 176.0);
        let stack_btn = w < 480.0;
        let text_w = if stack_btn {
            (w - 66.0).max(60.0)
        } else {
            (w - btn_w - 84.0).max(80.0)
        };
        let title_wraps =
            engine.measure_text_width(title, &engine.fonts.body_bold_left, 600.0, 22.0) > text_w;
        let title_h = if title_wraps {
            engine
                .measure_text_height(title, &engine.fonts.body_wrap, text_w, 60.0)
                .clamp(20.0, 44.0)
        } else {
            20.0
        };
        let desc_h = if desc.is_empty() {
            0.0
        } else {
            engine
                .measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 120.0)
                .clamp(18.0, 88.0)
        };
        let body_h = title_h + if desc.is_empty() { 0.0 } else { 3.0 + desc_h };
        let h = if stack_btn {
            (14.0 + body_h + 12.0 + 32.0 + 14.0).max(96.0)
        } else {
            (body_h + 26.0).max(66.0)
        };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            if stack_btn { 52.0 } else { h },
            fc.ink_secondary,
        );
        let top_pad = if stack_btn {
            12.0
        } else {
            ((h - body_h) * 0.5).clamp(10.0, 16.0)
        };
        draw_text(
            dc,
            title,
            if title_wraps {
                &engine.fonts.body_wrap
            } else {
                &engine.fonts.body_bold_left
            },
            x + 48.0,
            *y + top_pad,
            text_w,
            title_h,
            fc.ink_primary,
        );
        if !desc.is_empty() {
            draw_text(
                dc,
                desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + top_pad + title_h + 3.0,
                text_w,
                desc_h + 2.0,
                fc.ink_secondary,
            );
        }
        let r_btn = if stack_btn {
            HitRect::new(x + 48.0, *y + 14.0 + body_h + 10.0, (w - 64.0).max(80.0), 32.0)
        } else {
            HitRect::new(x + w - btn_w - 16.0, *y + (h - 32.0) * 0.5, btn_w, 32.0)
        };
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_fluent_btn(dc, r_btn, 4.0, fc, st);
        draw_text(
            dc,
            btn_label,
            &engine.fonts.caption_bold_center,
            r_btn.x,
            r_btn.y,
            r_btn.w,
            r_btn.h,
            btn_color,
        );
        Self::push_named_hit(hits, clip, r_btn, act, &format!("{title} · {btn_label}"), Role::Button);
        *y += h + 8.0;
    }

    fn draw_styled_action_btn(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        r: HitRect,
        label: &str,
        style: ActionBtnStyle,
        st: ControlVisualState,
    ) {
        match style {
            ActionBtnStyle::Neutral => {
                Self::draw_fluent_btn(dc, r, 5.0, fc, st);
                draw_text(
                    dc,
                    label,
                    &engine.fonts.caption_bold_center,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    fc.ink_primary,
                );
            }
            ActionBtnStyle::Accent => {
                let bg = match st {
                    ControlVisualState::Hover => {
                        Rgba::lerp(fc.accent, Rgba::new(255, 255, 255, 1.0), 0.12)
                    }
                    ControlVisualState::Pressed => {
                        Rgba::lerp(fc.accent, Rgba::new(0, 0, 0, 1.0), 0.14)
                    }
                    _ => fc.accent,
                };
                fill_round_rect(dc, r.x, r.y, r.w, r.h, 5.0, bg);
                draw_text(
                    dc,
                    label,
                    &engine.fonts.caption_bold_center,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    fc.accent_text,
                );
            }
            ActionBtnStyle::DangerSoft => {
                let bg = match st {
                    ControlVisualState::Hover => {
                        fc.danger.with_alpha(if fc.dark { 0.24 } else { 0.14 })
                    }
                    ControlVisualState::Pressed => {
                        fc.danger.with_alpha(if fc.dark { 0.32 } else { 0.20 })
                    }
                    _ => fc.danger.with_alpha(if fc.dark { 0.16 } else { 0.08 }),
                };
                fill_round_rect(dc, r.x, r.y, r.w, r.h, 5.0, bg);
                stroke_round_rect(
                    dc,
                    r.x + 0.5,
                    r.y + 0.5,
                    (r.w - 1.0).max(1.0),
                    (r.h - 1.0).max(1.0),
                    5.0,
                    1.0,
                    fc.danger.with_alpha(if fc.dark { 0.36 } else { 0.28 }),
                );
                draw_text(
                    dc,
                    label,
                    &engine.fonts.caption_bold_center,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    fc.danger,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card_dual_action(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        btn1: (&str, ActionBtnStyle, SettingAct),
        btn2: (&str, ActionBtnStyle, SettingAct),
    ) {
        let b1_w = (engine.measure_text_width(btn1.0, &engine.fonts.caption_bold_center, 180.0, 24.0)
            + 28.0)
            .clamp(78.0, 168.0);
        let b2_w = (engine.measure_text_width(btn2.0, &engine.fonts.caption_bold_center, 180.0, 24.0)
            + 28.0)
            .clamp(78.0, 168.0);
        let btns_w = b1_w + 8.0 + b2_w;
        let stack_btns = w < 540.0 || (w - btns_w - 84.0) < 150.0;
        let text_w = if stack_btns {
            (w - 66.0).max(60.0)
        } else {
            (w - btns_w - 84.0).max(80.0)
        };
        let title_wraps =
            engine.measure_text_width(title, &engine.fonts.body_bold_left, 600.0, 22.0) > text_w;
        let title_h = if title_wraps {
            engine
                .measure_text_height(title, &engine.fonts.body_wrap, text_w, 60.0)
                .clamp(20.0, 44.0)
        } else {
            20.0
        };
        let desc_h = if desc.is_empty() {
            0.0
        } else {
            engine
                .measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 120.0)
                .clamp(18.0, 88.0)
        };
        let body_h = title_h + if desc.is_empty() { 0.0 } else { 3.0 + desc_h };
        let h = if stack_btns {
            (14.0 + body_h + 12.0 + 32.0 + 14.0).max(98.0)
        } else {
            (body_h + 26.0).max(66.0)
        };
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            if stack_btns { 52.0 } else { h },
            fc.ink_secondary,
        );
        let top_pad = if stack_btns {
            12.0
        } else {
            ((h - body_h) * 0.5).clamp(10.0, 16.0)
        };
        draw_text(
            dc,
            title,
            if title_wraps {
                &engine.fonts.body_wrap
            } else {
                &engine.fonts.body_bold_left
            },
            x + 48.0,
            *y + top_pad,
            text_w,
            title_h,
            fc.ink_primary,
        );
        if !desc.is_empty() {
            draw_text(
                dc,
                desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + top_pad + title_h + 3.0,
                text_w,
                desc_h + 2.0,
                fc.ink_secondary,
            );
        }
        let (r1, r2) = if stack_btns {
            let row_y = *y + 14.0 + body_h + 10.0;
            let avail = (w - 64.0).max(80.0);
            if b1_w + 8.0 + b2_w <= avail {
                (
                    HitRect::new(x + 48.0, row_y, b1_w, 32.0),
                    HitRect::new(x + 48.0 + b1_w + 8.0, row_y, b2_w, 32.0),
                )
            } else {
                let half = ((avail - 8.0) * 0.5).max(36.0);
                (
                    HitRect::new(x + 48.0, row_y, half, 32.0),
                    HitRect::new(x + 48.0 + half + 8.0, row_y, half, 32.0),
                )
            }
        } else {
            let by = *y + (h - 32.0) * 0.5;
            (
                HitRect::new(x + w - 16.0 - btns_w, by, b1_w, 32.0),
                HitRect::new(x + w - 16.0 - b2_w, by, b2_w, 32.0),
            )
        };
        let st1 = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_styled_action_btn(engine, dc, fc, r1, btn1.0, btn1.1, st1);
        Self::push_named_hit(hits, clip, r1, btn1.2, btn1.0, Role::Button);

        let st2 = Self::item_state(hits.len(), hovered, pressed, false);
        Self::draw_styled_action_btn(engine, dc, fc, r2, btn2.0, btn2.1, st2);
        Self::push_named_hit(hits, clip, r2, btn2.2, btn2.0, Role::Button);
        *y += h + 8.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_insp_seg(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        opts: &[(&str, bool, SettingAct)],
    ) {
        draw_text(dc, label, &engine.fonts.caption_left, x, *y, w, 18.0, fc.ink_secondary);
        Self::draw_compact_seg(
            hits,
            clip,
            engine,
            dc,
            fc,
            hovered,
            pressed,
            x,
            *y + 21.0,
            w,
            34.0,
            opts,
        );
        *y += 66.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_insp_toggle(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        on: bool,
        act: SettingAct,
    ) {
        let h = 38.0;
        let r = HitRect::new(x - 4.0, *y, w + 8.0, h);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        if st == ControlVisualState::Hover {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.nav_hover);
        } else if st == ControlVisualState::Pressed {
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 4.0, fc.ctrl_pressed);
        }
        draw_text(
            dc,
            label,
            &engine.fonts.caption_left,
            x,
            *y,
            w - 48.0,
            h,
            fc.ink_primary,
        );
        let prog = with_ui_anim(if on { 1.0 } else { 0.0 }, |anim, en| {
            anim.toggle_progress(UiAnimState::hash_key(&("insp_tog", label)), on, en)
        });
        draw_fluent_toggle(dc, x + w - 40.0, *y + 9.0, prog, pal, st);
        fill_rect(dc, x, *y + h - 0.5, w, 1.0, fc.divider);
        Self::push_named_hit(hits, clip, r, act, label, Role::Toggle(on));
        *y += h + 2.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_insp_slider(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        val_txt: &str,
        frac: f32,
        is_modified: bool,
        act: SettingAct,
        reset_act: SettingAct,
    ) {
        let sl_idx = if is_modified { hits.len() + 1 } else { hits.len() };
        let is_drag = dragging_slider == Some(&act);
        let st_sl = Self::item_state(sl_idx, hovered, pressed, is_drag);
        let right_pad = if is_modified { 88.0 } else { 64.0 };
        draw_text(
            dc,
            label,
            &engine.fonts.caption_left,
            x,
            *y,
            (w - right_pad).max(60.0),
            18.0,
            fc.ink_primary,
        );
        if is_modified {
            let r_rst = HitRect::new(x + w - 82.0, *y - 1.0, 20.0, 20.0);
            let st_rst = Self::item_state(hits.len(), hovered, pressed, false);
            if st_rst != ControlVisualState::Rest {
                fill_round_rect(dc, r_rst.x, r_rst.y, r_rst.w, r_rst.h, 4.0, fc.card_active);
            }
            draw_text(
                dc,
                "\u{E7A7}",
                &engine.fonts.icon_xs,
                r_rst.x,
                r_rst.y,
                r_rst.w,
                r_rst.h,
                if st_rst != ControlVisualState::Rest {
                    fc.accent
                } else {
                    fc.ink_secondary
                },
            );
            let reset_label = strings(RENDER_LANGUAGE.with(|c| c.get())).btn_reset_defaults;
            Self::push_named_hit(hits, clip, r_rst, reset_act, &format!("{label} · {reset_label}"), Role::Button);
        }
        draw_text(
            dc,
            val_txt,
            &engine.fonts.value_right,
            x + w - 60.0,
            *y,
            60.0,
            18.0,
            fc.accent,
        );
        let sl = HitRect::new(x, *y + 20.0, w, 24.0);
        let fallback_h = if st_sl == ControlVisualState::Hover { 1.0 } else { 0.0 };
        let fallback_p = if matches!(st_sl, ControlVisualState::Pressed | ControlVisualState::Dragging) {
            1.0
        } else {
            0.0
        };
        let (hover_t, press_t) = with_ui_anim((fallback_h, fallback_p), |anim, en| {
            anim.slider_visual_weights(UiAnimState::hash_key(&("slider", label)), st_sl, en)
        });
        draw_fluent_slider_animated(dc, sl.x, sl.y, sl.w, sl.h, frac, pal, st_sl, hover_t, press_t);
        let role = Self::slider_role(&act, frac);
        Self::push_named_hit(hits, clip, sl, act, label, role);
        *y += 50.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card_toggle(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        on: bool,
        act: SettingAct,
    ) {
        let show_state_lbl = w >= 320.0;
        let text_w = (w - if show_state_lbl { 136.0 } else { 110.0 }).max(60.0);
        let title_wraps = engine.measure_text_width(title, &engine.fonts.body_bold_left, 600.0, 22.0) > text_w;
        let title_h = if title_wraps {
            engine.measure_text_height(title, &engine.fonts.body_wrap, text_w, 60.0).clamp(20.0, 44.0)
        } else {
            20.0
        };
        let desc_h = if desc.is_empty() {
            0.0
        } else {
            engine.measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 120.0).clamp(18.0, 88.0)
        };
        let h = if desc.is_empty() {
            (title_h + 28.0).max(58.0)
        } else {
            (title_h + desc_h + 26.0).max(64.0)
        };
        let r = HitRect::new(x, *y, w, h);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        let bg = match st {
            ControlVisualState::Hover => fc.card_hover,
            ControlVisualState::Pressed => fc.ctrl_pressed,
            _ => fc.card_bg,
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
        stroke_round_rect(
            dc,
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            6.0,
            1.0,
            fc.card_border,
        );
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            h,
            fc.ink_secondary,
        );
        if desc.is_empty() {
            draw_text(
                dc,
                title,
                if title_wraps { &engine.fonts.body_wrap } else { &engine.fonts.body_bold_left },
                x + 48.0,
                *y + ((h - title_h) * 0.5).max(8.0),
                text_w,
                title_h,
                fc.ink_primary,
            );
        } else {
            let top_pad = ((h - title_h - desc_h - 4.0) * 0.5).clamp(9.0, 14.0);
            draw_text(
                dc,
                title,
                if title_wraps { &engine.fonts.body_wrap } else { &engine.fonts.body_bold_left },
                x + 48.0,
                *y + top_pad,
                text_w,
                title_h,
                fc.ink_primary,
            );
            draw_text(
                dc,
                desc,
                &engine.fonts.caption_wrap,
                x + 48.0,
                *y + top_pad + title_h + 3.0,
                text_w,
                desc_h + 2.0,
                fc.ink_secondary,
            );
        }
        if show_state_lbl {
            let lang = strings(RENDER_LANGUAGE.with(|c| c.get()));
            let (on_lbl, off_lbl) = (lang.toggle_on, lang.toggle_off);
            draw_text(
                dc,
                if on { on_lbl } else { off_lbl },
                &engine.fonts.value_right,
                x + w - 90.0,
                *y + (h - 20.0) * 0.5,
                26.0,
                20.0,
                fc.ink_secondary,
            );
        }
        let prog = with_ui_anim(if on { 1.0 } else { 0.0 }, |anim, en| {
            anim.toggle_progress(UiAnimState::hash_key(&("card_tog", title)), on, en)
        });
        draw_fluent_toggle(dc, x + w - 56.0, *y + (h - 20.0) * 0.5, prog, pal, st);
        Self::push_named_hit(hits, clip, r, act, title, Role::Toggle(on));
        *y += h + 8.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card_seg(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        opts: &[(&str, bool, SettingAct)],
    ) {
        let avail = (w - 32.0).max(80.0);
        let needed_w = Self::measure_compact_seg_needed_w(engine, opts, 24.0);
        let title_w = engine.measure_text_width(title, &engine.fonts.body_bold_left, 360.0, 24.0);
        let inline_seg_w = needed_w.max(160.0).min(avail * 0.56);
        let seg_h_row2 = Self::draw_compact_seg_height(engine, opts, avail, 34.0);
        let use_two_rows = opts.len() > 3
            || needed_w > (avail * 0.56)
            || w < 420.0
            || 50.0 + title_w + 18.0 + inline_seg_w + 20.0 > w
            || seg_h_row2 > 36.0;
        if use_two_rows {
            let h = 56.0 + seg_h_row2 + 8.0;
            Self::draw_fluent_card(dc, x, *y, w, h, fc);
            draw_text(
                dc,
                icon,
                &engine.fonts.icon_md,
                x + 16.0,
                *y + 12.0,
                26.0,
                28.0,
                fc.ink_secondary,
            );
            draw_text(
                dc,
                title,
                &engine.fonts.body_bold_left,
                x + 50.0,
                *y + 12.0,
                (w - 66.0).max(40.0),
                28.0,
                fc.ink_primary,
            );
            Self::draw_compact_seg(
                hits,
                clip,
                engine,
                dc,
                fc,
                hovered,
                pressed,
                x + 16.0,
                *y + 48.0,
                avail,
                seg_h_row2,
                opts,
            );
            *y += h + 8.0;
        } else {
            let h = 68.0;
            let seg_w = inline_seg_w;
            Self::draw_fluent_card(dc, x, *y, w, h, fc);
            draw_text(
                dc,
                icon,
                &engine.fonts.icon_md,
                x + 16.0,
                *y,
                26.0,
                h,
                fc.ink_secondary,
            );
            draw_text(
                dc,
                title,
                &engine.fonts.body_bold_left,
                x + 50.0,
                *y,
                (w - seg_w - 76.0).max(80.0),
                h,
                fc.ink_primary,
            );
            Self::draw_compact_seg(
                hits,
                clip,
                engine,
                dc,
                fc,
                hovered,
                pressed,
                x + w - 16.0 - seg_w,
                *y + 17.0,
                seg_w,
                34.0,
                opts,
            );
            *y += h + 8.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card_slider(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        x: f32,
        y: &mut f32,
        w: f32,
        label: &str,
        val_txt: &str,
        frac: f32,
        is_modified: bool,
        act: SettingAct,
        reset_act: SettingAct,
    ) {
        let h = 64.0;
        Self::draw_fluent_card(dc, x, *y, w, h, fc);
        let mut inner_y = *y + 10.0;
        Self::draw_insp_slider(
            hits,
            clip,
            engine,
            dc,
            pal,
            fc,
            hovered,
            pressed,
            dragging_slider,
            x + 16.0,
            &mut inner_y,
            w - 32.0,
            label,
            val_txt,
            frac,
            is_modified,
            act,
            reset_act,
        );
        *y += h + 8.0;
    }

    fn compute_hotkey_subrow_layout(
        card_x: f32,
        sub_top_y: f32,
        card_w: f32,
        label_area_w: f32,
        controls_w: f32,
    ) -> (f32, f32, f32, bool) {
        let lbl_left = card_x + 48.0;
        let ctrl_right = card_x + card_w - 16.0;
        if card_w >= 480.0 && lbl_left + label_area_w + 16.0 + controls_w <= ctrl_right {
            (ctrl_right - controls_w, sub_top_y + 10.0, 46.0, false)
        } else {
            (lbl_left, sub_top_y + 34.0, 72.0, true)
        }
    }

    fn measure_inline_recorder_w(
        engine: &RenderEngine,
        binding: Option<HotkeyBinding>,
        is_recording: bool,
        rec_txt: &str,
        add_txt: &str,
    ) -> f32 {
        if is_recording {
            (engine.measure_text_width(rec_txt, &engine.fonts.caption_bold_center, 220.0, 22.0)
                + 24.0)
                .clamp(124.0, 210.0)
        } else if let Some(b) = binding {
            let disp = b.display();
            let pw = (engine.measure_text_width(&disp, &engine.fonts.caption_bold_center, 200.0, 22.0)
                + 22.0)
                .clamp(78.0, 180.0);
            pw + 30.0
        } else {
            (engine.measure_text_width(add_txt, &engine.fonts.caption_center, 180.0, 22.0) + 22.0)
                .clamp(92.0, 152.0)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_keycap_pill(
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        r: HitRect,
        label: &str,
        active: bool,
        show_check: bool,
        visual_state: Option<ControlVisualState>,
    ) {
        let st = visual_state.unwrap_or(ControlVisualState::Rest);
        let bg = if active {
            match st {
                ControlVisualState::Hover => fc.accent.with_alpha(if fc.dark { 0.28 } else { 0.19 }),
                ControlVisualState::Pressed => fc.accent.with_alpha(if fc.dark { 0.36 } else { 0.25 }),
                _ => fc.accent.with_alpha(if fc.dark { 0.20 } else { 0.12 }),
            }
        } else {
            match st {
                ControlVisualState::Hover => fc.ctrl_hover,
                ControlVisualState::Pressed => fc.ctrl_pressed,
                _ => fc.ctrl_bg,
            }
        };
        let border = if active {
            fc.accent.with_alpha(if fc.dark { 0.65 } else { 0.55 })
        } else {
            fc.ctrl_border
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
        stroke_round_rect(
            dc,
            r.x + 0.5,
            r.y + 0.5,
            (r.w - 1.0).max(1.0),
            (r.h - 1.0).max(1.0),
            6.0,
            1.0,
            border,
        );
        let fg = if active { fc.accent } else { fc.ink_secondary };
        if show_check && active && r.w > 46.0 {
            draw_text(
                dc,
                "\u{E73E}",
                &engine.fonts.icon_xs,
                r.x + 8.0,
                r.y,
                14.0,
                r.h,
                fg,
            );
            draw_text(
                dc,
                label,
                &engine.fonts.caption_bold_center,
                r.x + 22.0,
                r.y,
                (r.w - 28.0).max(12.0),
                r.h,
                fg,
            );
        } else {
            draw_text(
                dc,
                label,
                if active {
                    &engine.fonts.caption_bold_center
                } else {
                    &engine.fonts.caption_center
                },
                r.x + 6.0,
                r.y,
                (r.w - 12.0).max(12.0),
                r.h,
                fg,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_inline_shortcut_recorder(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: f32,
        w: f32,
        target: RecordTarget,
        binding: Option<HotkeyBinding>,
        is_recording: bool,
        zh_ui: bool,
    ) {
        let rec_txt = if zh_ui {
            "按下组合键… (Esc 取消)"
        } else {
            "Press keys… (Esc)"
        };
        let add_txt = if zh_ui { "+ 自定义热键" } else { "+ Custom shortcut" };

        if is_recording {
            let r_pill = HitRect::new(x, y, w, 26.0);
            fill_round_rect(
                dc,
                r_pill.x,
                r_pill.y,
                r_pill.w,
                r_pill.h,
                6.0,
                fc.card_active,
            );
            stroke_round_rect(
                dc,
                r_pill.x + 0.5,
                r_pill.y + 0.5,
                (r_pill.w - 1.0).max(1.0),
                (r_pill.h - 1.0).max(1.0),
                6.0,
                1.4,
                fc.accent,
            );
            draw_text(
                dc,
                rec_txt,
                &engine.fonts.caption_bold_center,
                r_pill.x + 6.0,
                r_pill.y,
                (r_pill.w - 12.0).max(12.0),
                r_pill.h,
                fc.accent,
            );
            Self::push_scroll_hit(hits, clip, r_pill, SettingAct::RecordHotkey(target), false);
        } else if let Some(b) = binding {
            let pill_w = (w - 30.0).max(48.0);
            let r_pill = HitRect::new(x, y, pill_w, 26.0);
            let st_p = Self::item_state(hits.len(), hovered, pressed, false);
            let disp = b.display();
            Self::draw_keycap_pill(engine, dc, fc, r_pill, &disp, true, false, Some(st_p));
            Self::push_scroll_hit(hits, clip, r_pill, SettingAct::RecordHotkey(target), false);

            let r_clr = HitRect::new(x + pill_w + 4.0, y, 26.0, 26.0);
            let st_c = Self::item_state(hits.len(), hovered, pressed, false);
            Self::draw_fluent_btn(dc, r_clr, 6.0, fc, st_c);
            draw_text(
                dc,
                "\u{E711}",
                &engine.fonts.icon_xs,
                r_clr.x,
                r_clr.y,
                r_clr.w,
                r_clr.h,
                fc.ink_secondary,
            );
            Self::push_scroll_hit(hits, clip, r_clr, SettingAct::ClearHotkey(target), false);
        } else {
            let r_add = HitRect::new(x, y, w, 26.0);
            let st_a = Self::item_state(hits.len(), hovered, pressed, false);
            Self::draw_keycap_pill(engine, dc, fc, r_add, add_txt, false, false, Some(st_a));
            Self::push_scroll_hit(hits, clip, r_add, SettingAct::RecordHotkey(target), false);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card_hotkey_toggle(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        w: f32,
        icon: &str,
        title: &str,
        desc: &str,
        keycap: &str,
        on: bool,
        act: SettingAct,
    ) {
        let show_state_lbl = w >= 320.0;
        let text_w = (w - if show_state_lbl { 136.0 } else { 110.0 }).max(60.0);
        let title_w = engine.measure_text_width(title, &engine.fonts.body_bold_left, 260.0, 22.0);
        let badge_w =
            (engine.measure_text_width(keycap, &engine.fonts.caption_bold_center, 220.0, 20.0) + 18.0)
                .clamp(54.0, (text_w - 8.0).max(54.0));
        let inline_badge = title_w + 10.0 + badge_w <= text_w;
        let desc_h = engine
            .measure_text_height(desc, &engine.fonts.caption_wrap, text_w, 100.0)
            .clamp(18.0, 72.0);
        let badge_below_h = if inline_badge { 0.0 } else { 28.0 };
        let h = (26.0 + 20.0 + 3.0 + desc_h + badge_below_h).max(66.0);
        let r = HitRect::new(x, *y, w, h);
        let st = Self::item_state(hits.len(), hovered, pressed, false);
        let bg = match st {
            ControlVisualState::Hover => fc.card_hover,
            ControlVisualState::Pressed => fc.ctrl_pressed,
            _ => fc.card_bg,
        };
        fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
        stroke_round_rect(
            dc,
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            6.0,
            1.0,
            fc.card_border,
        );
        draw_text(
            dc,
            icon,
            &engine.fonts.icon_md,
            x + 14.0,
            *y,
            26.0,
            h,
            if on { fc.accent } else { fc.ink_secondary },
        );
        let top_pad = ((h - 20.0 - 3.0 - desc_h - badge_below_h) * 0.5).clamp(9.0, 14.0);
        draw_text(
            dc,
            title,
            &engine.fonts.body_bold_left,
            x + 48.0,
            *y + top_pad,
            if inline_badge {
                title_w + 4.0
            } else {
                text_w
            },
            20.0,
            fc.ink_primary,
        );
        if inline_badge {
            Self::draw_keycap_pill(
                engine,
                dc,
                fc,
                HitRect::new(x + 48.0 + title_w + 10.0, *y + top_pad - 2.0, badge_w, 22.0),
                keycap,
                on,
                false,
                None,
            );
        }
        draw_text(
            dc,
            desc,
            &engine.fonts.caption_wrap,
            x + 48.0,
            *y + top_pad + 23.0,
            text_w,
            desc_h + 2.0,
            fc.ink_secondary,
        );
        if !inline_badge {
            Self::draw_keycap_pill(
                engine,
                dc,
                fc,
                HitRect::new(x + 48.0, *y + top_pad + 26.0 + desc_h, badge_w, 22.0),
                keycap,
                on,
                false,
                None,
            );
        }
        if show_state_lbl {
            let lang = strings(RENDER_LANGUAGE.with(|c| c.get()));
            let (on_lbl, off_lbl) = (lang.toggle_on, lang.toggle_off);
            draw_text(
                dc,
                if on { on_lbl } else { off_lbl },
                &engine.fonts.value_right,
                x + w - 90.0,
                *y + (h - 20.0) * 0.5,
                26.0,
                20.0,
                fc.ink_secondary,
            );
        }
        let hk_prog = with_ui_anim(if on { 1.0 } else { 0.0 }, |anim, en| {
            anim.toggle_progress(UiAnimState::hash_key(&("hk_tog", title)), on, en)
        });
        draw_fluent_toggle(
            dc,
            x + w - 56.0,
            *y + (h - 20.0) * 0.5,
            hk_prog,
            pal,
            st,
        );
        Self::push_named_hit(hits, clip, r, act, title, Role::Toggle(on));
        *y += h + 8.0;
    }

    fn tile_icon_glyph(tk: QuickTileKind) -> &'static str {
        match tk {
            QuickTileKind::Wifi => "\u{E701}",
            QuickTileKind::Bluetooth => "\u{E702}",
            QuickTileKind::Airplane => "\u{E709}",
            QuickTileKind::PowerMode => "\u{E945}",
            QuickTileKind::NightLight => "\u{E708}",
            QuickTileKind::Projection => "\u{E7F4}",
            QuickTileKind::Accessibility => "\u{E776}",
            QuickTileKind::NearbyShare => "\u{E72D}",
            QuickTileKind::MobileHotspot => "\u{E704}",
            QuickTileKind::Dnd => "\u{EA8F}",
            QuickTileKind::Screenshot => "\u{F407}",
            QuickTileKind::Sleep => "\u{E72E}",
        }
    }

    fn compute_reorder_drop_index(
        drag_center_y: f32,
        list_top_y: f32,
        row_pitch: f32,
        count: usize,
    ) -> usize {
        if count <= 1 || row_pitch <= 1.0 {
            return 0;
        }
        (((drag_center_y - list_top_y) / row_pitch).floor() as isize)
            .clamp(0, (count - 1) as isize) as usize
    }

    fn reorder_visual_slot(idx: usize, from_idx: usize, target_idx: usize) -> usize {
        if from_idx < target_idx && idx > from_idx && idx <= target_idx {
            idx - 1
        } else if from_idx > target_idx && idx >= target_idx && idx < from_idx {
            idx + 1
        } else {
            idx
        }
    }

    fn tile_label<'a>(tk: QuickTileKind, s: &'a Strings) -> &'a str {
        match tk {
            QuickTileKind::Wifi => s.wifi,
            QuickTileKind::Bluetooth => s.bluetooth,
            QuickTileKind::Airplane => s.airplane_mode,
            QuickTileKind::PowerMode => s.power_mode,
            QuickTileKind::NightLight => s.night_light,
            QuickTileKind::Projection => s.projection,
            QuickTileKind::Accessibility => s.accessibility,
            QuickTileKind::NearbyShare => s.nearby_share,
            QuickTileKind::MobileHotspot => s.mobile_hotspot,
            QuickTileKind::Dnd => s.dnd,
            QuickTileKind::Screenshot => s.screenshot,
            QuickTileKind::Sleep => s.sleep_lock,
        }
    }

    fn push_scroll_hit(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        rect: HitRect,
        act: SettingAct,
        is_slider: bool,
    ) {
        let top = rect.y.max(clip.0);
        let bottom = (rect.y + rect.h).min(clip.1);
        if bottom - top > 2.0 {
            hits.push(HitItem {
                semantics: None,
                rect: HitRect::new(rect.x, top, rect.w, bottom - top),
                act,
                is_slider,
            });
        }
    }

    fn push_named_hit(hits: &mut Vec<HitItem>, clip: (f32, f32), rect: HitRect, act: SettingAct, name: &str, role: crate::accessibility::Role) {
        let pos = hits.len();
        Self::push_scroll_hit(hits, clip, rect, act, matches!(role, crate::accessibility::Role::Slider {..}));
        if let Some(h) = hits.get_mut(pos) { h.semantics = Some((name.to_owned(),role)); }
    }

    fn clip_hits_x(hits: &mut Vec<HitItem>, start_idx: usize, min_x: f32, max_x: f32) {
        let mut idx = start_idx;
        while idx < hits.len() {
            let r = hits[idx].rect;
            let left = r.x.max(min_x);
            let right = (r.x + r.w).min(max_x);
            if right - left > 2.0 {
                hits[idx].rect.x = left;
                hits[idx].rect.w = right - left;
                idx += 1;
            } else {
                hits.remove(idx);
            }
        }
    }

    fn is_tab_modified(tab: SettingsTab, cfg: &Config, def: &Config) -> bool {
        match tab {
            SettingsTab::Material => {
                cfg.theme_mode != def.theme_mode
                    || cfg.material != def.material
                    || (cfg.glass_opacity - def.glass_opacity).abs() > 0.01
                    || (cfg.glass_blur - def.glass_blur).abs() > 0.01
                    || cfg.flyout_material_independent != def.flyout_material_independent
                    || cfg.flyout_material != def.flyout_material
                    || (cfg.flyout_glass_opacity - def.flyout_glass_opacity).abs() > 0.01
                    || (cfg.flyout_glass_blur - def.flyout_glass_blur).abs() > 0.01
                    || (cfg.glass_refraction - def.glass_refraction).abs() > 0.01
                    || cfg.glass_tint != def.glass_tint
                    || cfg.liquid_specular != def.liquid_specular
                    || (cfg.mica_tint_strength - def.mica_tint_strength).abs() > 0.01
                    || cfg.solid_color_preset != def.solid_color_preset
                    || (cfg.dock_shadow_strength - def.dock_shadow_strength).abs() > 0.01
                    || (cfg.dock_highlight_strength - def.dock_highlight_strength).abs() > 0.01
            }
            SettingsTab::Shape => {
                cfg.bar_style != def.bar_style
                    || cfg.bar_edge != def.bar_edge
                    || cfg.icon_align != def.icon_align
                    || cfg.bar_height != def.bar_height
                    || (cfg.icon_size - def.icon_size).abs() > 0.2
                    || (cfg.icon_gap - def.icon_gap).abs() > 0.2
                    || cfg.dock_auto_width != def.dock_auto_width
                    || (cfg.dock_corner_radius - def.dock_corner_radius).abs() > 0.2
                    || (cfg.dock_margin - def.dock_margin).abs() > 0.2
                    || (cfg.dock_padding - def.dock_padding).abs() > 0.2
            }
            SettingsTab::Taskbar => {
                cfg.magnification_enabled != def.magnification_enabled
                    || cfg.secondary_magnification_enabled != def.secondary_magnification_enabled
                    || cfg.dock_anim_preset != def.dock_anim_preset
                    || (cfg.max_zoom_scale - def.max_zoom_scale).abs() > 0.01
                    || (cfg.zoom_radius - def.zoom_radius).abs() > 0.5
                    || (cfg.spring_response - def.spring_response).abs() > 0.002
                    || (cfg.spring_bounce - def.spring_bounce).abs() > 0.002
                    || cfg.hover_bounce_enabled != def.hover_bounce_enabled
                    || cfg.hover_bounce_delay_ms != def.hover_bounce_delay_ms
                    || (cfg.hover_bounce_height - def.hover_bounce_height).abs() > 0.1
                    || cfg.window_anim_style != def.window_anim_style
                    || cfg.animations_enabled != def.animations_enabled
                    || cfg.launch_bounce != def.launch_bounce
                    || cfg.notification_icon_effect != def.notification_icon_effect
                    || cfg.tray_notification_effect != def.tray_notification_effect
            }
            SettingsTab::Interaction => {
                cfg.show_thumbnails != def.show_thumbnails
                    || cfg.aero_peek_enabled != def.aero_peek_enabled
                    || cfg.thumb_hover_delay_ms != def.thumb_hover_delay_ms
                    || cfg.taskbar_middle_click != def.taskbar_middle_click
                    || cfg.middle_click_thumb_close != def.middle_click_thumb_close
                    || cfg.middle_click_qs_mute != def.middle_click_qs_mute
            }
            SettingsTab::StartMenu => {
                cfg.show_bar_search != def.show_bar_search
                    || cfg.show_bar_task_view != def.show_bar_task_view
                    || cfg.start_pinned_cols != def.start_pinned_cols
                    || cfg.start_pinned_rows != def.start_pinned_rows
                    || cfg.start_menu_layout != def.start_menu_layout
                    || cfg.start_default_all_apps != def.start_default_all_apps
                    || cfg.start_all_apps_grid != def.start_all_apps_grid
                    || cfg.start_highlight_new_apps != def.start_highlight_new_apps
                    || cfg.start_new_app_days != def.start_new_app_days
                    || cfg.start_show_recent != def.start_show_recent
                    || cfg.start_show_recent_files != def.start_show_recent_files
                    || cfg.start_show_search_bar != def.start_show_search_bar
                    || cfg.start_show_account_name != def.start_show_account_name
                    || cfg.start_show_footer_folders != def.start_show_footer_folders
            }
            SettingsTab::Tray => {
                (cfg.tray_outer_gap - def.tray_outer_gap).abs() > 0.2
                    || (cfg.tray_inner_gap - def.tray_inner_gap).abs() > 0.2
                    || cfg.tray_overflow_layout != def.tray_overflow_layout
                    || cfg.tray_overflow_fixed_count != def.tray_overflow_fixed_count
                    || cfg.tray_overflow_scrollable != def.tray_overflow_scrollable
            }
            SettingsTab::QuickSettings => {
                cfg.quick_tiles != def.quick_tiles
                    || cfg.show_unsupported_brightness != def.show_unsupported_brightness
                    || cfg.show_bar_wifi != def.show_bar_wifi
                    || cfg.show_bar_bluetooth != def.show_bar_bluetooth
                    || cfg.show_bar_volume != def.show_bar_volume
                    || cfg.scroll_volume_enabled != def.scroll_volume_enabled
                    || cfg.show_bar_battery != def.show_bar_battery
            }
            SettingsTab::Clock => {
                cfg.clock_time_format != def.clock_time_format
                    || cfg.clock_date_format != def.clock_date_format
                    || cfg.clock_show_date != def.clock_show_date
                    || cfg.clock_single_line != def.clock_single_line
                    || cfg.calendar_panel_layout != def.calendar_panel_layout
                    || cfg.calendar_show_clock_header != def.calendar_show_clock_header
                    || cfg.calendar_show_analog_clock != def.calendar_show_analog_clock
                    || cfg.calendar_week_start != def.calendar_week_start
                    || cfg.calendar_month_mode != def.calendar_month_mode
                    || cfg.calendar_show_week_numbers != def.calendar_show_week_numbers
                    || cfg.calendar_highlight_weekends != def.calendar_highlight_weekends
                    || cfg.calendar_show_holidays != def.calendar_show_holidays
                    || cfg.calendar_show_lunar != def.calendar_show_lunar
            }
            SettingsTab::Notifications => {
                cfg.show_bar_notifications != def.show_bar_notifications
                    || cfg.dnd_enabled != def.dnd_enabled
                    || cfg.notif_badge_style != def.notif_badge_style
                    || cfg.notif_panel_width != def.notif_panel_width
                    || cfg.notif_group_by_app != def.notif_group_by_app
                    || cfg.notif_expand_groups_default != def.notif_expand_groups_default
                    || cfg.notif_show_images != def.notif_show_images
                    || cfg.notif_history_limit != def.notif_history_limit
            }
            SettingsTab::Monitor => {
                cfg.show_sys_monitor != def.show_sys_monitor
                    || cfg.sys_monitor_metrics != def.sys_monitor_metrics
                    || cfg.sys_monitor_layout != def.sys_monitor_layout
                    || cfg.sys_monitor_colored != def.sys_monitor_colored
                    || cfg.sys_monitor_high_alert != def.sys_monitor_high_alert
                    || cfg.sys_monitor_high_threshold != def.sys_monitor_high_threshold
                    || cfg.sys_monitor_net_bits != def.sys_monitor_net_bits
                    || cfg.sys_monitor_interval_ms != def.sys_monitor_interval_ms
                    || cfg.sys_monitor_scope != def.sys_monitor_scope
            }
            SettingsTab::Ime => {
                cfg.show_bar_ime != def.show_bar_ime || cfg.ime_order != def.ime_order
            }
            SettingsTab::AutoHide => {
                cfg.auto_hide != def.auto_hide
                    || cfg.fullscreen_avoidance != def.fullscreen_avoidance
                    || cfg.auto_hide_wake_on_win_key != def.auto_hide_wake_on_win_key
                    || cfg.auto_hide_trigger_px != def.auto_hide_trigger_px
                    || cfg.auto_hide_show_delay_ms != def.auto_hide_show_delay_ms
                    || cfg.auto_hide_hide_delay_ms != def.auto_hide_hide_delay_ms
                    || !cfg.auto_hide_excluded_apps.is_empty()
            }
            SettingsTab::MultiMonitor => {
                cfg.multi_monitor_mode != def.multi_monitor_mode
                    || cfg.secondary_magnification_enabled != def.secondary_magnification_enabled
                    || cfg.window_scope != def.window_scope
                    || cfg.overflow_mode != def.overflow_mode
                    || cfg.tray_scope != def.tray_scope
                    || cfg.sys_monitor_scope != def.sys_monitor_scope
                    || cfg.ime_scope != def.ime_scope
                    || cfg.qs_scope != def.qs_scope
                    || cfg.clock_scope != def.clock_scope
                    || cfg.notif_scope != def.notif_scope
                    || cfg.search_scope != def.search_scope
                    || cfg.task_view_scope != def.task_view_scope
                    || cfg.show_desktop_scope != def.show_desktop_scope
            }
            SettingsTab::Hotkeys => {
                cfg.custom_start_menu != def.custom_start_menu
                    || cfg.custom_search != def.custom_search
                    || cfg.custom_task_view != def.custom_task_view
                    || cfg.hotkeys != def.hotkeys
            }
            SettingsTab::System => cfg.language != def.language,
            SettingsTab::Updates => {
                cfg.update_auto_check != def.update_auto_check
                    || cfg.update_notify_new != def.update_notify_new
                    || cfg.update_show_notes_after != def.update_show_notes_after
                    || cfg.update_channel != def.update_channel
                    || cfg.update_route != def.update_route
                    || cfg.update_proxy != def.update_proxy
            }
            SettingsTab::About => false,
        }
    }

    fn open_allowed_github_url(url: &str) {
        if is_allowed_external_url(url) {
            shell_open_uri_deelevated(url.trim());
        }
    }

    fn sync_recording_flag(&self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let raw = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA);
                if raw != 0 {
                    (*(raw as *const WndUd))
                        .is_recording
                        .set(self.recording.is_some());
                }
            }
        }
    }

    fn sync_cursor_kind(&self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let raw = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA);
                if raw != 0 {
                    let kind = if self.navigation_resize.is_some() || self.nav_divider_hovered {
                        4
                    } else if self.reorder_drag.is_some() {
                        3
                    } else if self.dragging_slider.is_some() {
                        1
                    } else if let Some(idx) = self.hovered {
                        if let Some(hit) = self.hits.get(idx) {
                            if matches!(hit.act, SettingAct::DragReorder(_, _)) {
                                3
                            } else if matches!(hit.act, SettingAct::FocusSettingsSearch)
                                && self.navigation_width() >= 100.0
                            {
                                2
                            } else {
                                1
                            }
                        } else {
                            1
                        }
                    } else {
                        0
                    };
                    (*(raw as *const WndUd)).cursor_kind.set(kind);
                }
            }
        }
    }

    fn finish_reorder_drag(
        &mut self,
        x: f32,
        y: f32,
        engine: &RenderEngine,
        cfg: &mut Config,
    ) -> SettingsSideEffect {
        let Some(drag) = self.reorder_drag.take() else {
            return SettingsSideEffect::None;
        };
        let center_y = y - drag.grab_offset_y + drag.row_h * 0.5;
        let target_idx = Self::compute_reorder_drop_index(
            center_y,
            drag.list_top_y,
            drag.row_pitch,
            drag.count,
        );
        let result = self.reorder_setting(drag.kind,drag.from_idx,target_idx,engine,cfg);
        self.hovered = self.hits.iter().rposition(|h| h.rect.contains(x, y));
        result
    }

    fn reorder_setting(&mut self, kind: ReorderListKind, from:usize, target_idx:usize, engine:&RenderEngine,cfg:&mut Config) -> SettingsSideEffect {
        let mut changed = false;
        if target_idx != from {
            match kind {
                ReorderListKind::Ime => {
                    if let Some(next_order) = reorder_ime_profile_in_order(
                        &self.ime_profiles_cache,
                        &cfg.ime_order,
                        from,
                        target_idx,
                    ) {
                        cfg.ime_order = next_order;
                        self.refresh_ime_profiles_cache(cfg);
                        self.ime_feedback = None;
                        changed = true;
                    }
                }
                ReorderListKind::QuickTiles => {
                    if from < cfg.quick_tiles.len() && target_idx < cfg.quick_tiles.len() {
                        let moved = cfg.quick_tiles.remove(from);
                        cfg.quick_tiles.insert(target_idx, moved);
                        changed = true;
                    }
                }
                ReorderListKind::MonitorMetrics => {
                    reorder_ui_group(&mut cfg.sys_monitor_metrics, from, target_idx);
                    changed = true;
                }
            }
        }
        if self.visible {
            self.render_and_present(engine, cfg);
        }
        if changed {
            SettingsSideEffect::ConfigPreview
        } else {
            SettingsSideEffect::None
        }
    }

    pub fn handle_event(
        &mut self,
        ev: SettingsEv,
        engine: &RenderEngine,
        cfg: &mut Config,
    ) -> SettingsSideEffect {
        let eff = self.handle_event_inner(ev, engine, cfg);
        self.sync_recording_flag();
        self.sync_cursor_kind();
        eff
    }

    fn handle_event_inner(
        &mut self,
        ev: SettingsEv,
        engine: &RenderEngine,
        cfg: &mut Config,
    ) -> SettingsSideEffect {
        match ev {
            SettingsEv::Access(r) => self.handle_access(r,engine,cfg),
            SettingsEv::RefreshComponents => {
                if self.viewing_components() && !self.is_minimized() {
                    SettingsSideEffect::RefreshComponents
                } else {
                    SettingsSideEffect::None
                }
            }
            SettingsEv::Close => {
                self.cancel_navigation_resize();
                if self.is_dirty(cfg) {
                    self.pending_close_confirm = true;
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                } else {
                    self.hide();
                }
                SettingsSideEffect::None
            }
            SettingsEv::Moved(x, y) => {
                if self.visible && !self.maximized {
                    self.pos_x = x;
                    self.pos_y = y;
                    self.has_custom_pos = true;
                }
                SettingsSideEffect::None
            }
            SettingsEv::Resized(w_px, h_px, is_zoomed) => {
                self.cancel_navigation_resize();
                self.ui_anim.cancel_closing_combo();
                let sc = self.scale.max(1.0);
                self.w_px = w_px.max(1);
                self.h_px = h_px.max(1);
                self.w_log = ((self.w_px as f32) / sc).floor().max(1.0) as i32;
                self.h_log = ((self.h_px as f32) / sc).floor().max(1.0) as i32;
                self.maximized = is_zoomed;
                self.has_custom_size = true;
                let _ = self.surface.resize(self.w_px, self.h_px);
                if self.visible {
                    if self.render_and_present_checked(engine, cfg) {
                        self.apply_material_if_needed(cfg.is_dark());
                    } else {
                        self.last_mat_sig.set(None);
                    }
                } else {
                    self.last_mat_sig.set(None);
                }
                SettingsSideEffect::None
            }
            SettingsEv::DpiChanged(new_sc, x, y, w_px, h_px) => {
                self.cancel_navigation_resize();
                self.scale = new_sc.max(1.0);
                self.w_px = w_px.max(1);
                self.h_px = h_px.max(1);
                self.w_log = ((self.w_px as f32) / self.scale).floor().max(1.0) as i32;
                self.h_log = ((self.h_px as f32) / self.scale).floor().max(1.0) as i32;
                if !self.maximized {
                    self.pos_x = x;
                    self.pos_y = y;
                }
                let _ = self.surface.resize(self.w_px, self.h_px);
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::FlashExpired => {
                self.saved_flash_until = None;
                self.copied_diag_until = None;
                self.search_jump_banner = None;
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Char(ch) => {
                if self.manager_page == Some(ManagerPage::Profiles) && !self.search_focused
                    && !self.pending_close_confirm && self.profile_page.input_char(ch) {
                    self.render_and_present(engine, cfg);
                    return SettingsSideEffect::None;
                }
                if self.search_focused
                    && self.recording.is_none()
                    && self.info_modal.is_none()
                    && !ch.is_control()
                {
                    if self.search_query.chars().count() < 48 {
                        self.search_query.push(ch);
                        self.search_sel_idx = 0;
                        if self.visible {
                            self.render_and_present(engine, cfg);
                        }
                    }
                }
                SettingsSideEffect::None
            }
            SettingsEv::UpdateStatusReady => {
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::WallpaperRetry => {
                if self.visible && !self.is_minimized() {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Paint => {
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::NcMaxClick => {
                unsafe {
                    let zoomed = IsZoomed(self.hwnd).as_bool();
                    let _ = ShowWindow(self.hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
                }
                SettingsSideEffect::None
            }
            SettingsEv::Leave => {
                if self.navigation_resize.is_some() || self.profile_page.dragging_name() {
                    return SettingsSideEffect::None;
                }
                self.nav_divider_hovered = false;
                self.hovered = None;
                self.pressed = None;
                self.pressed_act = None;
                self.dragging_slider = None;
                self.preview_cursor_x = None;
                unsafe {
                    if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.hwnd {
                        let _ = ReleaseCapture();
                    }
                }
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Cancel => {
                self.profile_page.end_name_selection();
                self.cancel_navigation_resize();
                self.hovered = None;
                self.pressed = None;
                self.pressed_act = None;
                self.dragging_slider = None;
                self.reorder_drag = None;
                self.pending_slider_preview = false;
                self.last_slider_preview_at = Some(Instant::now());
                self.detail_zoom = None;
                self.active_dim_hint = None;
                self.open_combo = None;
                unsafe {
                    if !self.hwnd.0.is_null()
                        && windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.hwnd
                    {
                        let raw = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA);
                        if raw != 0 {
                            let ud = &*(raw as *const WndUd);
                            ud.releasing_capture.set(true);
                            let _ = ReleaseCapture();
                            ud.releasing_capture.set(false);
                        } else {
                            let _ = ReleaseCapture();
                        }
                    }
                }
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::AnimTick => {
                let now = Instant::now();
                let dt = (now - self.last_anim_tick).as_secs_f32().clamp(0.002, 0.033);
                self.last_anim_tick = now;

                let mut moving = false;
                let count = self.preview_icon_count.min(self.preview_springs.len());
                let targets = compute_target_scales(
                    count,
                    self.preview_pitch,
                    self.preview_origin_x,
                    self.preview_cursor_x,
                    cfg.magnification_enabled,
                    cfg.max_zoom_scale,
                    cfg.zoom_radius,
                    cfg.dock_anim_preset,
                );
                let resp = cfg.spring_response.max(0.06);
                let bounce = cfg.spring_bounce.clamp(-0.5, 0.8);

                let hovered_idx_in_bar = self.preview_cursor_x.and_then(|cx| {
                    if self.preview_pitch > 1.0 {
                        let raw = ((cx - self.preview_origin_x) / self.preview_pitch).floor() as isize;
                        if raw >= 0 && (raw as usize) < count {
                            Some(raw as usize)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                });
                if hovered_idx_in_bar != self.preview_hover_slot {
                    self.preview_hover_slot = hovered_idx_in_bar;
                    self.preview_hover_dwell_sec = 0.0;
                    self.preview_hover_phase_sec = 0.0;
                }
                let delay_s = cfg.hover_bounce_delay_ms as f32 / 1000.0;
                if cfg.hover_bounce_enabled && hovered_idx_in_bar.is_some() {
                    self.preview_hover_dwell_sec += dt;
                    if self.preview_hover_dwell_sec >= delay_s {
                        self.preview_hover_phase_sec += dt;
                    }
                    moving = true;
                }

                let fade_step = (dt / 0.16).clamp(0.0, 1.0);
                for i in 0..count {
                    self.preview_springs[i].response = resp;
                    self.preview_springs[i].bounce = bounce;
                    self.preview_springs[i].set_target(targets[i]);
                    if self.preview_springs[i].step(dt) {
                        moving = true;
                    }
                    self.preview_scales[i] = self.preview_springs[i].value.clamp(0.90, 2.40);

                    let hb_t = if cfg.hover_bounce_enabled
                        && hovered_idx_in_bar == Some(i)
                        && self.preview_hover_dwell_sec >= delay_s
                    {
                        1.0
                    } else {
                        0.0
                    };
                    if (self.preview_hover_intensity[i] - hb_t).abs() <= fade_step {
                        self.preview_hover_intensity[i] = hb_t;
                    } else if self.preview_hover_intensity[i] < hb_t {
                        self.preview_hover_intensity[i] =
                            (self.preview_hover_intensity[i] + fade_step).min(1.0);
                    } else {
                        self.preview_hover_intensity[i] =
                            (self.preview_hover_intensity[i] - fade_step).max(0.0);
                    }
                    if self.preview_hover_intensity[i] > 0.002 {
                        moving = true;
                    }

                    if self.preview_bounce_phase[i] > 0.0 {
                        self.preview_bounce_phase[i] =
                            (self.preview_bounce_phase[i] - dt * 2.1).max(0.0);
                        let t = 1.0 - self.preview_bounce_phase[i];
                        let s = (std::f32::consts::PI * t).sin();
                        self.preview_bounces[i] = s * s * 10.0;
                        moving = true;
                    } else {
                        self.preview_bounces[i] = 0.0;
                    }
                }

                if let Some(t) = self.curve_play_t {
                    let next_t = t + dt / 0.85;
                    if next_t >= 1.0 {
                        self.curve_play_t = None;
                    } else {
                        self.curve_play_t = Some(next_t);
                        moving = true;
                    }
                }
                if self.popup_demo_active {
                    let sp_moving = self.popup_demo_spring.step(dt);
                    if sp_moving {
                        moving = true;
                    }
                    if self.popup_demo_spring.target > 0.5 {
                        self.popup_demo_hold += dt;
                        moving = true;
                        if self.popup_demo_hold >= 1.6 {
                            self.popup_demo_spring.set_target(0.0);
                        }
                    } else if !sp_moving && self.popup_demo_spring.value <= 0.01 {
                        self.popup_demo_active = false;
                    }
                }

                if self.ui_anim.step(dt, cfg.animations_enabled) {
                    moving = true;
                }

                if !moving {
                    self.stop_anim_timer();
                }
                if self.pending_slider_preview {
                    self.pending_slider_preview = false;
                    self.last_slider_preview_at = Some(Instant::now());
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::ConfigPreview;
                }
                if self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::KeyDown(vk) => {
                if let Some(target) = self.recording {
                    if vk == VK_ESCAPE.0 {
                        self.recording = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if matches!(vk, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
                        return SettingsSideEffect::None;
                    }
                    let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                    let alt = unsafe { (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                    let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
                    let win = unsafe {
                        ((GetKeyState(VK_LWIN.0 as i32) | GetKeyState(VK_RWIN.0 as i32)) as u16
                            & 0x8000)
                            != 0
                    };
                    if ctrl || alt || shift || win {
                        let b = HotkeyBinding {
                            ctrl,
                            alt,
                            shift,
                            win,
                            vk,
                        };
                        match target {
                            RecordTarget::Launcher => cfg.hotkeys.launcher_hotkey = Some(b),
                            RecordTarget::QuickSettings => cfg.hotkeys.qs_hotkey = Some(b),
                        }
                        self.recording = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::ConfigPreview;
                    }
                    return SettingsSideEffect::None;
                }
                let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                if self.manager_page == Some(ManagerPage::Profiles) && !self.search_focused
                    && !self.pending_close_confirm && self.info_modal.is_none() {
                    if vk == VK_ESCAPE.0 && self.profile_page.has_confirmation() {
                        return self.activate_profile_action(pages::profiles::Act::Cancel, engine, cfg);
                    }
                    let editing = self.profile_page.is_editing();
                    if self.profile_page.input_key(vk, self.hwnd, Lang::resolve(cfg.language)) {
                        self.render_and_present(engine, cfg);
                        if vk == VK_RETURN.0 && editing && !self.profile_page.is_editing() && self.profile_page.has_name() {
                            self.focus_manager_action(SettingAct::Profile(pages::profiles::Act::Add), cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                }
                if !ctrl && self.navigate_keyboard(vk, engine, cfg) {
                    return SettingsSideEffect::None;
                }
                if !ctrl && (!self.search_focused || vk == 0x09) && crate::accessibility::key_down(self.hwnd, vk) {
                    return SettingsSideEffect::None;
                }
                if ctrl && vk == 0x53 {
                    return self.apply_commit_outcome(engine, cfg, false);
                }
                if ctrl && vk == 0x46 && self.info_modal.is_none() {
                    self.profile_page.sync_focus(false);
                    self.search_focused = true;
                    if self.w_log as f32 >= NAV_EXPAND_MIN_WINDOW_W {
                        self.navigation_layout.collapsed = false;
                    }
                    self.nav_divider_hovered = false;
                    self.open_combo = None;
                    self.hovered = None;
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                if self.search_focused && self.info_modal.is_none() {
                    if ctrl && vk == 0x56 {
                        if let Some(txt) = read_text_from_clipboard(self.hwnd) {
                            let mut cnt = self.search_query.chars().count();
                            for ch in txt.chars() {
                                if !ch.is_control() && cnt < 48 {
                                    self.search_query.push(ch);
                                    cnt += 1;
                                }
                            }
                            self.search_sel_idx = 0;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                        }
                        return SettingsSideEffect::None;
                    }
                    if vk == 0x08 {
                        if self.search_query.pop().is_some() {
                            self.search_sel_idx = 0;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                        }
                        return SettingsSideEffect::None;
                    }
                    if vk == 0x26 || vk == 0x28 {
                        let lang = Lang::resolve(cfg.language);
                        let matches = Self::search_settings_entries(&self.search_query, lang);
                        if !matches.is_empty() {
                            let len = matches.len();
                            if vk == 0x26 {
                                self.search_sel_idx = if self.search_sel_idx == 0 {
                                    len - 1
                                } else {
                                    self.search_sel_idx - 1
                                };
                            } else {
                                self.search_sel_idx = (self.search_sel_idx + 1) % len;
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                        }
                        return SettingsSideEffect::None;
                    }
                    if vk == 0x0D && !self.search_query.trim().is_empty() {
                        let lang = Lang::resolve(cfg.language);
                        let matches = Self::search_settings_entries(&self.search_query, lang);
                        if !matches.is_empty() {
                            let idx = self.search_sel_idx.min(matches.len() - 1);
                            let entry = &SETTINGS_SEARCH_INDEX[matches[idx]];
                            let title = if lang == Lang::ZhCn {
                                entry.title_zh
                            } else {
                                entry.title_en
                            }
                            .to_string();
                            self.apply_search_jump(entry.tab, title, entry.scroll_bottom, engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                    if vk == VK_ESCAPE.0 {
                        if !self.search_query.is_empty() {
                            self.search_query.clear();
                            self.search_sel_idx = 0;
                        } else {
                            self.search_focused = false;
                        }
                        if self.visible {
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                }
                if vk == VK_ESCAPE.0 {
                    if self.pending_close_confirm {
                        self.pending_close_confirm = false;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.navigation_resize.is_some() {
                        self.cancel_navigation_resize();
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.info_modal.take().is_some() {
                        self.modal_scroll_y = 0.0;
                        self.hovered = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.open_combo.take().is_some() {
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.manager_page.is_some() {
                        self.back_from_manager(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if self.is_dirty(cfg) {
                        self.pending_close_confirm = true;
                        self.render_and_present(engine, cfg);
                    } else {
                        self.hide();
                    }
                }
                SettingsSideEffect::None
            }
            SettingsEv::Wheel(delta, wx, wy) => {
                if self.reorder_drag.is_some() {
                    return SettingsSideEffect::None;
                }
                self.open_combo = None;
                self.ui_anim.cancel_closing_combo();
                self.last_cursor = (wx, wy);
                let step = if delta > 0 { -46.0 } else { 46.0 };
                if self.info_modal.is_some() {
                    self.modal_scroll_y = (self.modal_scroll_y + step).clamp(0.0, self.modal_max_scroll);
                    self.render_and_present(engine, cfg);
                    return SettingsSideEffect::None;
                }
                if self.search_popup_rect.map(|r| r.contains(wx, wy)).unwrap_or(false) {
                    return SettingsSideEffect::None;
                }
                let wf = self.w_log as f32;
                let hf = self.h_log as f32;
                let nav_w = self.navigation_width();
                let (nav_top, nav_bottom) = Self::navigation_viewport(hf, nav_w < 100.0);
                let has_preview = matches!(
                    self.tab,
                    SettingsTab::Material | SettingsTab::Shape | SettingsTab::Taskbar
                );
                let insp_w = Self::compute_inspector_w(wf, has_preview);
                let wide_split = insp_w > 0.0;
                let insp_x = wf - insp_w;
                let view_h = (hf
                    - HEADER_H
                    - self.last_err_bar_reserved
                    - if self.pending_close_confirm {
                        self.last_close_bar_reserved
                    } else {
                        0.0
                    })
                .max(1.0);
                let insp_view_h = (hf
                    - HEADER_H
                    - if self.pending_close_confirm {
                        self.last_close_bar_reserved
                    } else {
                        0.0
                    })
                .max(1.0);
                if wx < nav_w {
                    let max_s = (self.nav_content_h - (nav_bottom - nav_top)).max(0.0);
                    let next_scroll = (self.nav_scroll_y + step).clamp(0.0, max_s);
                    if next_scroll == self.nav_scroll_y {
                        return SettingsSideEffect::None;
                    }
                    self.nav_scroll_y = next_scroll;
                } else if wide_split && wx >= insp_x {
                    let max_s = (self.inspector_content_h - insp_view_h).max(0.0);
                    self.inspector_scroll_y = (self.inspector_scroll_y + step).clamp(0.0, max_s);
                } else {
                    let max_s = (self.center_content_h - view_h).max(0.0);
                    self.center_scroll_y = (self.center_scroll_y + step).clamp(0.0, max_s);
                }
                self.render_and_present(engine, cfg);
                SettingsSideEffect::None
            }
            SettingsEv::Move(x, y) => {
                self.last_cursor = (x, y);
                if self.profile_page.dragging_name() {
                    self.profile_page.move_name_selection(x, engine);
                    if self.visible { self.render_and_present(engine, cfg); }
                    return SettingsSideEffect::None;
                }
                if let Some(resize) = self.navigation_resize {
                    if self.preview_navigation_resize(resize, x) && self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                if self.reorder_drag.is_some() {
                    let lbtn_down = unsafe { (GetKeyState(0x01) as u16 & 0x8000) != 0 };
                    if !lbtn_down {
                        return self.finish_reorder_drag(x, y, engine, cfg);
                    }
                    if let Some(drag) = self.reorder_drag.as_mut() {
                        drag.cursor_y = y;
                        let center_y = y - drag.grab_offset_y + drag.row_h * 0.5;
                        drag.target_idx = Self::compute_reorder_drop_index(
                            center_y,
                            drag.list_top_y,
                            drag.row_pitch,
                            drag.count,
                        );
                    }
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                if let Some(drag_act) = self.dragging_slider.clone() {
                    let lbtn_down = unsafe { (GetKeyState(0x01) as u16 & 0x8000) != 0 };
                    if !lbtn_down {
                        self.dragging_slider = None;
                        self.pending_slider_preview = false;
                        self.last_slider_preview_at = Some(Instant::now());
                        self.detail_zoom = None;
                        self.active_dim_hint = None;
                        self.hovered = self.hits.iter().rposition(|h| h.rect.contains(x, y));
                        if self.visible {
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::ConfigPreview;
                    }
                    if let Some(item) = Self::find_slider_hit(&self.hits, &drag_act).cloned() {
                        let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                        self.apply_slider(&drag_act, frac, cfg);
                        let now = Instant::now();
                        let hit_edge = frac <= 0.001 || frac >= 0.999;
                        let due = hit_edge
                            || self
                                .last_slider_preview_at
                                .map(|t| now.duration_since(t) >= std::time::Duration::from_millis(14))
                                .unwrap_or(true);
                        if due {
                            self.pending_slider_preview = false;
                            self.last_slider_preview_at = Some(now);
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::ConfigPreview;
                        }
                        self.pending_slider_preview = true;
                        self.ensure_anim_timer();
                        return SettingsSideEffect::None;
                    }
                    return SettingsSideEffect::None;
                }
                let in_preview = self.preview_zone.map(|z| z.contains(x, y)).unwrap_or(false);
                if in_preview {
                    self.preview_cursor_x = Some(x);
                    if cfg.magnification_enabled || cfg.hover_bounce_enabled {
                        self.ensure_anim_timer();
                    }
                } else if self.preview_cursor_x.is_some() {
                    self.preview_cursor_x = None;
                    self.ensure_anim_timer();
                }

                let on_divider = self.nav_divider_contains(x, y);
                let divider_changed = self.nav_divider_hovered != on_divider;
                self.nav_divider_hovered = on_divider;
                let nh = if on_divider {
                    None
                } else if self.info_modal.is_some() {
                    let start = self.modal_hit_start.unwrap_or(self.hits.len());
                    self.hits[start..]
                        .iter()
                        .rposition(|h| h.rect.contains(x, y))
                        .map(|rel| start + rel)
                } else if self.search_popup_rect.map(|r| r.contains(x, y)).unwrap_or(false) {
                    let start = self.search_hit_start.unwrap_or(self.hits.len());
                    self.hits[start..]
                        .iter()
                        .rposition(|h| h.rect.contains(x, y))
                        .map(|rel| start + rel)
                } else {
                    self.hits.iter().rposition(|h| h.rect.contains(x, y))
                };
                if nh != self.hovered || divider_changed {
                    self.hovered = nh;
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Down(x, y, shift) => {
                self.last_cursor = (x, y);
                if self.manager_page == Some(ManagerPage::Profiles) && self.profile_page.is_editing()
                    && !self.hits.iter().any(|h| h.act == SettingAct::Profile(pages::profiles::Act::EditName) && h.rect.contains(x,y)) {
                    self.profile_page.sync_focus(false);
                }
                if self.info_modal.is_some() {
                    let in_modal = self
                        .modal_card_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    if !in_modal {
                        self.info_modal = None;
                        self.modal_scroll_y = 0.0;
                        self.pressed = None;
                        self.pressed_act = None;
                        self.hovered = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    let start = self.modal_hit_start.unwrap_or(self.hits.len());
                    if let Some(rel) = self.hits[start..]
                        .iter()
                        .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                    {
                        let idx = start + rel;
                        self.pressed = Some(idx);
                        self.pressed_act = Some(self.hits[idx].act.clone());
                        self.hovered = Some(idx);
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                if self.search_focused {
                    let in_search_popup = self
                        .search_popup_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    let in_search_box = self
                        .search_box_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    if in_search_popup {
                        let start = self.search_hit_start.unwrap_or(self.hits.len());
                        if let Some(rel) = self.hits[start..]
                            .iter()
                            .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                        {
                            let idx = start + rel;
                            self.pressed = Some(idx);
                            self.pressed_act = Some(self.hits[idx].act.clone());
                            self.hovered = Some(idx);
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                    if !in_search_box {
                        let had_popup = self.search_popup_rect.is_some();
                        self.search_focused = false;
                        if had_popup {
                            self.pressed = None;
                            self.pressed_act = None;
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                    }
                }
                if self.open_combo.is_some() {
                    let in_popup = self
                        .open_combo_popup_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    let in_trigger = self
                        .open_combo_trigger_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    if !in_popup && !in_trigger {
                        self.open_combo = None;
                        self.pressed = None;
                        self.pressed_act = None;
                        self.render_and_present(engine, cfg);
                        return SettingsSideEffect::None;
                    }
                    if in_popup {
                        let start = self.popup_hit_start.unwrap_or(self.hits.len());
                        if let Some(rel) = self.hits[start..]
                            .iter()
                            .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                        {
                            let idx = start + rel;
                            self.pressed = Some(idx);
                            self.pressed_act = Some(self.hits[idx].act.clone());
                            self.hovered = Some(idx);
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                }
                if self.nav_divider_contains(x, y) {
                    self.navigation_resize = Some(NavigationResize {
                        original: self.navigation_layout,
                        pointer_x: x,
                        divider_x: self.navigation_width(),
                    });
                    self.nav_divider_hovered = true;
                    self.pressed = None;
                    self.pressed_act = None;
                    self.hovered = None;
                    self.render_and_present(engine, cfg);
                    return SettingsSideEffect::None;
                }
                if let Some(si) = self
                    .hits
                    .iter()
                    .rposition(|h| h.is_slider && h.rect.contains(x, y))
                {
                    let item = self.hits[si].clone();
                    self.dragging_slider = Some(item.act.clone());
                    self.pending_slider_preview = false;
                    self.last_slider_preview_at = Some(Instant::now());
                    self.pressed = None;
                    self.pressed_act = None;
                    self.hovered = None;
                    let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                    self.apply_slider(&item.act, frac, cfg);
                    self.render_and_present(engine, cfg);
                    return SettingsSideEffect::ConfigPreview;
                }
                if let Some(idx) = self.hits.iter().rposition(|h| h.rect.contains(x, y)) {
                    if !self.pending_close_confirm
                        && self.manager_page == Some(ManagerPage::Profiles)
                        && self.hits[idx].act == SettingAct::Profile(pages::profiles::Act::EditName) {
                        self.profile_page.begin_name_selection(x,self.hits[idx].rect,shift,engine);
                        self.pressed = None;
                        self.pressed_act = None;
                        self.hovered = Some(idx);
                        if self.visible { self.render_and_present(engine,cfg); }
                        self.focus_manager_action(SettingAct::Profile(pages::profiles::Act::EditName),cfg);
                        return SettingsSideEffect::None;
                    }
                    if let SettingAct::DragReorder(kind, row_idx) = self.hits[idx].act {
                        if let Some(meta) = self.reorder_list_meta {
                            if meta.kind == kind && meta.count >= 2 && row_idx < meta.count {
                                let row_y = meta.list_top_y + row_idx as f32 * meta.row_pitch;
                                self.reorder_drag = Some(ReorderDragState {
                                    kind,
                                    from_idx: row_idx,
                                    target_idx: row_idx,
                                    count: meta.count,
                                    list_top_y: meta.list_top_y,
                                    row_h: meta.row_h,
                                    row_pitch: meta.row_pitch,
                                    row_x: meta.row_x,
                                    row_w: meta.row_w,
                                    grab_offset_y: (y - row_y).clamp(0.0, meta.row_h),
                                    cursor_y: y,
                                });
                                self.pressed = None;
                                self.pressed_act = None;
                                self.hovered = None;
                                self.render_and_present(engine, cfg);
                                return SettingsSideEffect::None;
                            }
                        }
                    }
                    self.pressed = Some(idx);
                    self.pressed_act = Some(self.hits[idx].act.clone());
                    self.hovered = Some(idx);
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::Up(x, y) => {
                self.last_cursor = (x, y);
                if self.profile_page.dragging_name() {
                    self.profile_page.move_name_selection(x,engine);
                    self.profile_page.end_name_selection();
                    if self.visible { self.render_and_present(engine,cfg); }
                    return SettingsSideEffect::None;
                }
                if let Some(resize) = self.navigation_resize.take() {
                    self.preview_navigation_resize(resize, x);
                    self.nav_divider_hovered = self.nav_divider_contains(x, y);
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::None;
                }
                let prev_pressed = self.pressed.take();
                let prev_pressed_act = self.pressed_act.take();
                if self.reorder_drag.is_some() {
                    return self.finish_reorder_drag(x, y, engine, cfg);
                }
                if self.dragging_slider.take().is_some() {
                    self.pending_slider_preview = false;
                    self.last_slider_preview_at = Some(Instant::now());
                    self.detail_zoom = None;
                    self.active_dim_hint = None;
                    self.hovered = self.hits.iter().rposition(|h| h.rect.contains(x, y));
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    return SettingsSideEffect::ConfigPreview;
                }
                let popup_hit = if self.info_modal.is_some() {
                    let start = self.modal_hit_start.unwrap_or(self.hits.len());
                    let found = self.hits[start..]
                        .iter()
                        .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                        .map(|rel| start + rel);
                    if found.is_none() {
                        if prev_pressed.is_some() && self.visible {
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                    found
                } else if self.open_combo.is_some() {
                    let in_popup = self
                        .open_combo_popup_rect
                        .map(|r| r.contains(x, y))
                        .unwrap_or(false);
                    if in_popup {
                        let start = self.popup_hit_start.unwrap_or(self.hits.len());
                        let found = self.hits[start..]
                            .iter()
                            .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                            .map(|rel| start + rel);
                        if found.is_none() {
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        found
                    } else {
                        self.hits
                            .iter()
                            .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                    }
                } else if self.search_popup_rect.map(|r| r.contains(x, y)).unwrap_or(false) {
                    let start = self.search_hit_start.unwrap_or(self.hits.len());
                    self.hits[start..]
                        .iter()
                        .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                        .map(|rel| start + rel)
                } else {
                    self.hits
                        .iter()
                        .rposition(|h| !h.is_slider && h.rect.contains(x, y))
                };
                if let Some(idx) = popup_hit
                {
                    let act = self.hits[idx].act.clone();
                    if prev_pressed_act.as_ref() != Some(&act) {
                        self.hovered = Some(idx);
                        if self.visible {
                            self.render_and_present(engine, cfg);
                        }
                        return SettingsSideEffect::None;
                    }
                    return self.handle_event(SettingsEv::ActivateHit(idx), engine, cfg);
                }
                if prev_pressed.is_some() && self.visible {
                    self.render_and_present(engine, cfg);
                }
                SettingsSideEffect::None
            }
            SettingsEv::ActivateHit(idx) => {
                    let Some(act) = self.hits.get(idx).map(|h| h.act.clone()) else {return SettingsSideEffect::None};
                    let prev_recording = self.recording.take();
                    if !matches!(act, SettingAct::ToggleCombo(_)) {
                        self.open_combo = None;
                    }
                    match act {
                        SettingAct::Close => {
                            self.open_combo = None;
                            if self.is_dirty(cfg) {
                                self.pending_close_confirm = true;
                                self.render_and_present(engine, cfg);
                            } else {
                                self.hide();
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::SaveDraft => {
                            return self.apply_commit_outcome(engine, cfg, false);
                        }
                        SettingAct::RevertDraft => {
                            self.reorder_drag = None;
                            if let Some(ref base) = self.saved_baseline {
                                *cfg = base.clone();
                                self.apply_material_if_needed(cfg.is_dark());
                            }
                            self.save_error_msg = None;
                            self.pending_close_confirm = false;
                            self.clamp_scrolls_for_current_viewport();
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::ConfigPreview;
                        }
                        SettingAct::SaveAndClose => {
                            return self.apply_commit_outcome(engine, cfg, true);
                        }
                        SettingAct::DiscardAndClose => {
                            self.reorder_drag = None;
                            if let Some(ref base) = self.saved_baseline {
                                *cfg = base.clone();
                                self.last_mat_sig.set(None);
                            }
                            self.save_error_msg = None;
                            self.pending_close_confirm = false;
                            self.hide();
                            return SettingsSideEffect::ConfigPreview;
                        }
                        SettingAct::CancelCloseConfirm => {
                            self.pending_close_confirm = false;
                            let vh_i = (self.h_log as f32 - HEADER_H).max(1.0);
                            let vh_c = (self.h_log as f32 - HEADER_H - self.last_err_bar_reserved).max(1.0);
                            self.center_scroll_y = self
                                .center_scroll_y
                                .clamp(0.0, (self.center_content_h - vh_c).max(0.0));
                            self.inspector_scroll_y = self
                                .inspector_scroll_y
                                .clamp(0.0, (self.inspector_content_h - vh_i).max(0.0));
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::Minimize => {
                            unsafe {
                                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleMaximize => {
                            unsafe {
                                let zoomed = IsZoomed(self.hwnd).as_bool();
                                let _ = ShowWindow(
                                    self.hwnd,
                                    if zoomed { SW_RESTORE } else { SW_MAXIMIZE },
                                );
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::Tab(tb) => {
                            self.leave_manager();
                            self.tab = tb;
                            self.open_combo = None;
                            self.ui_anim.clear_page_controls();
                            self.info_modal = None;
                            self.reorder_drag = None;
                            self.modal_scroll_y = 0.0;
                            self.center_scroll_y = 0.0;
                            self.inspector_scroll_y = 0.0;
                            self.hovered = None;
                            self.detail_zoom = None;
                            self.preview_cursor_x = None;
                            self.preview_hover_slot = None;
                            if tb == SettingsTab::AutoHide {
                                self.running_exes = crate::native::list_running_app_exes();
                            } else if tb == SettingsTab::MultiMonitor || tb == SettingsTab::Shape || tb == SettingsTab::About {
                                self.monitors_cache = enumerate_monitors();
                            } else if tb == SettingsTab::Ime {
                                self.refresh_ime_profiles_cache(cfg);
                                self.ime_feedback = None;
                            }
                            if tb == SettingsTab::Updates {
                                self.maybe_auto_check_updates(cfg);
                            }
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleCombo(id) => {
                            self.open_combo = if self.open_combo == Some(id) {
                                None
                            } else {
                                Some(id)
                            };
                            if cfg.animations_enabled {
                                self.ensure_anim_timer();
                            }
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::PreviewIcon(i) => {
                            if i < self.preview_bounce_phase.len() {
                                self.preview_bounce_phase[i] = 1.0;
                                self.ensure_anim_timer();
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ReplayCurve => {
                            self.curve_play_t = Some(0.0);
                            self.ensure_anim_timer();
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::DemoPopup => {
                            self.popup_demo_active = true;
                            self.popup_demo_hold = 0.0;
                            self.popup_demo_spring.snap(0.0);
                            self.popup_demo_spring.set_target(1.0);
                            self.ensure_anim_timer();
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ManageProfiles => return self.enter_manager(ManagerPage::Profiles, engine, cfg),
                        SettingAct::ManageComponents => return self.enter_manager(ManagerPage::Components, engine, cfg),
                        SettingAct::BackFromManager => {
                            self.back_from_manager(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::Profile(act) if self.manager_page == Some(ManagerPage::Profiles) => {
                            return self.activate_profile_action(act, engine, cfg);
                        }
                        SettingAct::Component(act) if self.manager_page == Some(ManagerPage::Components) => {
                            return self.component_page.activate(act);
                        }
                        SettingAct::Profile(_) | SettingAct::Component(_) => return SettingsSideEffect::None,
                        SettingAct::ToggleRunAsAdmin => {
                            if !crate::native::is_current_process_elevated() {
                                return SettingsSideEffect::SetRunAsAdmin(true);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::BarStyle(bs) => cfg.bar_style = bs,
                        SettingAct::BarEdge(be) => cfg.bar_edge = be,
                        SettingAct::IconAlign(ia) => cfg.icon_align = ia,
                        SettingAct::Theme(tm) => {
                            cfg.theme_mode = tm;
                            self.apply_material_if_needed(cfg.is_dark());
                        }
                        SettingAct::Material(m) => {
                            if cfg.material != m {
                                cfg.apply_material_preset(m);
                            }
                        }
                        SettingAct::ToggleFlyoutMaterialIndependent => {
                            cfg.flyout_material_independent = !cfg.flyout_material_independent;
                        }
                        SettingAct::FlyoutMaterial(m) => {
                            if cfg.flyout_material != m {
                                cfg.apply_flyout_material_preset(m);
                            }
                        }
                        SettingAct::GlassTint(gt) => cfg.glass_tint = gt,
                        SettingAct::SolidPreset(sp) => cfg.solid_color_preset = sp,
                        SettingAct::ToggleLiquidSpecular => {
                            cfg.liquid_specular = !cfg.liquid_specular
                        }
                        SettingAct::ToggleDockAutoWidth => {
                            cfg.dock_auto_width = !cfg.dock_auto_width
                        }
                        SettingAct::ToggleZoom => {
                            cfg.magnification_enabled = !cfg.magnification_enabled
                        }
                        SettingAct::ToggleZoomSecondary => {
                            cfg.secondary_magnification_enabled = !cfg.secondary_magnification_enabled
                        }
                        SettingAct::DockPreset(p) => {
                            cfg.dock_anim_preset = p;
                            let (resp, bounce) = p.default_params();
                            cfg.spring_response = resp;
                            cfg.spring_bounce = bounce;
                            self.curve_play_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::ToggleHoverBounce => {
                            cfg.hover_bounce_enabled = !cfg.hover_bounce_enabled
                        }
                        SettingAct::WinAnim(wa) => cfg.window_anim_style = wa,
                        SettingAct::ToggleAnimations => {
                            cfg.animations_enabled = !cfg.animations_enabled
                        }
                        SettingAct::ToggleBounce => cfg.launch_bounce = !cfg.launch_bounce,
                        SettingAct::NotificationIconEffect(effect) => cfg.notification_icon_effect = effect,
                        SettingAct::TrayNotificationEffect(effect) => cfg.tray_notification_effect = effect,
                        SettingAct::ToggleThumbs => cfg.show_thumbnails = !cfg.show_thumbnails,
                        SettingAct::ToggleAeroPeek => cfg.aero_peek_enabled = !cfg.aero_peek_enabled,
                        SettingAct::MiddleClickApp(act) => cfg.taskbar_middle_click = act,
                        SettingAct::ToggleMiddleClickThumbClose => {
                            cfg.middle_click_thumb_close = !cfg.middle_click_thumb_close
                        }
                        SettingAct::ToggleMiddleClickQsMute => {
                            cfg.middle_click_qs_mute = !cfg.middle_click_qs_mute
                        }
                        SettingAct::ToggleFullscreenAvoid => {
                            cfg.fullscreen_avoidance = !cfg.fullscreen_avoidance
                        }
                        SettingAct::ToggleAutoHide => cfg.auto_hide = !cfg.auto_hide,
                        SettingAct::ToggleAutoHideWakeOnWinKey => {
                            cfg.auto_hide_wake_on_win_key = !cfg.auto_hide_wake_on_win_key
                        }
                        SettingAct::AddExcludedApp(exe) => {
                            let low = exe.to_lowercase();
                            if !cfg.auto_hide_excluded_apps.iter().any(|x| x == &low) {
                                cfg.auto_hide_excluded_apps.push(low);
                            }
                        }
                        SettingAct::RemoveExcludedApp(exe) => {
                            cfg.auto_hide_excluded_apps.retain(|x| x != &exe);
                        }
                        SettingAct::RefreshRunningExes => {
                            self.running_exes = crate::native::list_running_app_exes();
                            self.render_and_present(engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleCustomStart => {
                            cfg.custom_start_menu = !cfg.custom_start_menu;
                            if cfg.custom_start_menu {
                                cfg.hotkeys.intercept_win_key = true;
                            }
                        }
                        SettingAct::StartCols(c) => cfg.start_pinned_cols = c,
                        SettingAct::StartRows(r) => cfg.start_pinned_rows = r,
                        SettingAct::StartMenuLayoutMode(m) => cfg.start_menu_layout = m,
                        SettingAct::StartDefaultAllApps(v) => cfg.start_default_all_apps = v,
                        SettingAct::StartAllAppsGrid(v) => cfg.start_all_apps_grid = v,
                        SettingAct::ToggleStartHighlightNewApps => {
                            cfg.start_highlight_new_apps = !cfg.start_highlight_new_apps
                        }
                        SettingAct::StartNewAppDays(d) => cfg.start_new_app_days = d.clamp(1, 30),
                        SettingAct::ToggleStartShowRecent => {
                            cfg.start_show_recent = !cfg.start_show_recent
                        }
                        SettingAct::ToggleStartShowRecentFiles => {
                            cfg.start_show_recent_files = !cfg.start_show_recent_files
                        }
                        SettingAct::ToggleStartShowSearchBar => {
                            cfg.start_show_search_bar = !cfg.start_show_search_bar
                        }
                        SettingAct::ToggleStartShowAccountName => {
                            cfg.start_show_account_name = !cfg.start_show_account_name
                        }
                        SettingAct::ToggleStartShowFooterFolders => {
                            cfg.start_show_footer_folders = !cfg.start_show_footer_folders
                        }
                        SettingAct::NotifBadgeStyleMode(m) => cfg.notif_badge_style = m,
                        SettingAct::ToggleNotifGroupByApp => {
                            cfg.notif_group_by_app = !cfg.notif_group_by_app
                        }
                        SettingAct::ToggleNotifExpandGroupsDefault => {
                            cfg.notif_expand_groups_default = !cfg.notif_expand_groups_default
                        }
                        SettingAct::ToggleNotifShowImages => {
                            cfg.notif_show_images = !cfg.notif_show_images
                        }
                        SettingAct::NotifHistoryLimit(n) => {
                            cfg.notif_history_limit = if n == 0 {
                                0
                            } else {
                                n.clamp(
                                    crate::config::MIN_NOTIF_HISTORY_LIMIT,
                                    crate::config::MAX_NOTIF_HISTORY_LIMIT,
                                )
                            };
                        }
                        SettingAct::ToggleClockShowDate => {
                            cfg.clock_show_date = !cfg.clock_show_date
                        }
                        SettingAct::ToggleClockSingleLine => {
                            cfg.clock_single_line = !cfg.clock_single_line
                        }
                        SettingAct::CalendarPanelLayoutMode(m) => cfg.calendar_panel_layout = m,
                        SettingAct::ToggleCalendarClockHeader => {
                            cfg.calendar_show_clock_header = !cfg.calendar_show_clock_header
                        }
                        SettingAct::ClockTimeFmt(fmt) => {
                            cfg.show_clock_seconds = fmt.contains("ss");
                            cfg.clock_time_format = fmt;
                        }
                        SettingAct::ClockDateFmt(fmt) => cfg.clock_date_format = fmt,
                        SettingAct::ToggleCalendarAnalogClock => {
                            cfg.calendar_show_analog_clock = !cfg.calendar_show_analog_clock
                        }
                        SettingAct::CalendarWeekStart(d) => cfg.calendar_week_start = d % 7,
                        SettingAct::CalendarMonthMode(m) => cfg.calendar_month_mode = m,
                        SettingAct::ToggleCalendarWeekNumbers => {
                            cfg.calendar_show_week_numbers = !cfg.calendar_show_week_numbers
                        }
                        SettingAct::ToggleCalendarHighlightWeekends => {
                            cfg.calendar_highlight_weekends = !cfg.calendar_highlight_weekends
                        }
                        SettingAct::ToggleCalendarHolidays => {
                            cfg.calendar_show_holidays = !cfg.calendar_show_holidays
                        }
                        SettingAct::ToggleCalendarLunar => {
                            cfg.calendar_show_lunar = !cfg.calendar_show_lunar
                        }
                        SettingAct::ToggleBarSearch => cfg.show_bar_search = !cfg.show_bar_search,
                        SettingAct::ToggleCustomSearch => {
                            cfg.custom_search = !cfg.custom_search;
                            if cfg.custom_search {
                                cfg.hotkeys.intercept_win_s = true;
                            }
                        }
                        SettingAct::ToggleBarTaskView => {
                            cfg.show_bar_task_view = !cfg.show_bar_task_view
                        }
                        SettingAct::ToggleCustomTaskView => {
                            cfg.custom_task_view = !cfg.custom_task_view;
                            if cfg.custom_task_view {
                                cfg.hotkeys.intercept_win_tab = true;
                            }
                        }
                        SettingAct::TrayOverflowLayoutMode(m) => cfg.tray_overflow_layout = m,
                        SettingAct::ToggleTrayOverflowScroll => {
                            cfg.tray_overflow_scrollable = !cfg.tray_overflow_scrollable
                        }
                        SettingAct::ToggleBarWifi => cfg.show_bar_wifi = !cfg.show_bar_wifi,
                        SettingAct::ToggleBarBt => cfg.show_bar_bluetooth = !cfg.show_bar_bluetooth,
                        SettingAct::ToggleBarVol => cfg.show_bar_volume = !cfg.show_bar_volume,
                        SettingAct::ToggleScrollVolume => {
                            cfg.scroll_volume_enabled = !cfg.scroll_volume_enabled
                        }
                        SettingAct::ToggleBarBat => cfg.show_bar_battery = !cfg.show_bar_battery,
                        SettingAct::ToggleBarIme => cfg.show_bar_ime = !cfg.show_bar_ime,
                        SettingAct::ToggleBarNotif => {
                            cfg.show_bar_notifications = !cfg.show_bar_notifications
                        }
                        SettingAct::ToggleSysMonitor => cfg.show_sys_monitor = !cfg.show_sys_monitor,
                        SettingAct::ToggleMonitorMetric(mk) => {
                            toggle_metric_grouped(&mut cfg.sys_monitor_metrics, mk);
                        }
                        SettingAct::ToggleMonitorColored => {
                            cfg.sys_monitor_colored = !cfg.sys_monitor_colored
                        }
                        SettingAct::ToggleMonitorHighAlert => {
                            cfg.sys_monitor_high_alert = !cfg.sys_monitor_high_alert
                        }
                        SettingAct::SetMonitorHighThreshold(t) => {
                            cfg.sys_monitor_high_threshold = t.clamp(60, 95)
                        }
                        SettingAct::SetMonitorNetBits(b) => cfg.sys_monitor_net_bits = b,
                        SettingAct::MonitorLayout(l) => cfg.sys_monitor_layout = l,
                        SettingAct::MonitorInterval(ms) => cfg.sys_monitor_interval_ms = ms,
                        SettingAct::ToggleDndSetting => cfg.dnd_enabled = !cfg.dnd_enabled,
                        SettingAct::ToggleUnsupportedBrightness => {
                            cfg.show_unsupported_brightness = !cfg.show_unsupported_brightness
                        }
                        SettingAct::MmMode(m) => cfg.multi_monitor_mode = m,
                        SettingAct::WinScope(ws) => cfg.window_scope = ws,
                        SettingAct::OverflowMode(om) => cfg.overflow_mode = om,
                        SettingAct::SearchScope(sc) => cfg.search_scope = sc,
                        SettingAct::TaskViewScope(sc) => cfg.task_view_scope = sc,
                        SettingAct::TrayScope(sc) => cfg.tray_scope = sc,
                        SettingAct::SysMonitorScope(sc) => cfg.sys_monitor_scope = sc,
                        SettingAct::ImeScope(sc) => cfg.ime_scope = sc,
                        SettingAct::QsScope(sc) => cfg.qs_scope = sc,
                        SettingAct::ClockScope(sc) => cfg.clock_scope = sc,
                        SettingAct::NotifScope(sc) => cfg.notif_scope = sc,
                        SettingAct::ShowDesktopScope(sc) => cfg.show_desktop_scope = sc,
                        SettingAct::ToggleTile(tk) => {
                            if cfg.quick_tiles.contains(&tk) {
                                if cfg.quick_tiles.len() > 1 {
                                    cfg.quick_tiles.retain(|&x| x != tk);
                                }
                            } else {
                                cfg.quick_tiles.push(tk);
                            }
                        }
                        SettingAct::Language(lp) => cfg.language = lp,
                        SettingAct::ToggleAutostart => {
                            cfg.autostart = !cfg.autostart;
                        }
                        SettingAct::ToggleHideNative => {
                            cfg.hide_native_taskbar = !cfg.hide_native_taskbar
                        }
                        SettingAct::ToggleWinA => {
                            cfg.hotkeys.intercept_win_a = !cfg.hotkeys.intercept_win_a
                        }
                        SettingAct::ToggleWinS => {
                            cfg.hotkeys.intercept_win_s = !cfg.hotkeys.intercept_win_s
                        }
                        SettingAct::ToggleWinTab => {
                            cfg.hotkeys.intercept_win_tab = !cfg.hotkeys.intercept_win_tab
                        }
                        SettingAct::ToggleWinKey => {
                            cfg.hotkeys.intercept_win_key = !cfg.hotkeys.intercept_win_key
                        }
                        SettingAct::ToggleWinN => {
                            cfg.hotkeys.intercept_win_n = !cfg.hotkeys.intercept_win_n
                        }
                        SettingAct::ToggleWinSpace => {
                            cfg.hotkeys.intercept_win_space = !cfg.hotkeys.intercept_win_space
                        }
                        SettingAct::ToggleEmergency => {
                            cfg.hotkeys.emergency_restore_hotkey =
                                !cfg.hotkeys.emergency_restore_hotkey
                        }
                        SettingAct::RefreshImeProfiles => {
                            self.refresh_ime_profiles_cache(cfg);
                            self.ime_feedback = None;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ActivateImeProfile(idx) => {
                            let s = strings(Lang::resolve(cfg.language));
                            if let Some(prof) = self.ime_profiles_cache.get(idx).cloned() {
                                let ok = activate_ime_profile_by_ref(&prof);
                                self.refresh_ime_profiles_cache(cfg);
                                self.ime_feedback = if ok {
                                    None
                                } else {
                                    Some((
                                        format!("{} ({})", s.ime_switch_to, prof.description),
                                        true,
                                    ))
                                };
                                if self.visible {
                                    self.render_and_present(engine, cfg);
                                }
                                return SettingsSideEffect::ImeProfilesChanged;
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleImeProfileEnabled(idx) => {
                            let s = strings(Lang::resolve(cfg.language));
                            if let Some(prof) = self.ime_profiles_cache.get(idx).cloned() {
                                let want = !prof.enabled;
                                if !want && self.ime_profiles_cache.iter().filter(|p| p.enabled).count() <= 1 {
                                    self.ime_feedback = Some((s.ime_last_enabled_guard.to_string(), true));
                                    if self.visible {
                                        self.render_and_present(engine, cfg);
                                    }
                                    return SettingsSideEffect::None;
                                }
                                let ok = set_ime_profile_enabled(&prof, want);
                                self.refresh_ime_profiles_cache(cfg);
                                if ok {
                                    self.ime_feedback = Some((
                                        format!(
                                            "{}: {}",
                                            prof.description,
                                            if want {
                                                if Lang::resolve(cfg.language) == Lang::ZhCn {
                                                    "已启用"
                                                } else {
                                                    "Enabled"
                                                }
                                            } else {
                                                s.ime_status_disabled
                                            }
                                        ),
                                        false,
                                    ));
                                } else {
                                    self.ime_feedback = Some((
                                        format!(
                                            "{}: {}",
                                            prof.description,
                                            if want { "Enable failed" } else { "Disable failed" }
                                        ),
                                        true,
                                    ));
                                }
                                if self.visible {
                                    self.render_and_present(engine, cfg);
                                }
                                return SettingsSideEffect::ImeProfilesChanged;
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleImeProfileDefault(idx) => {
                            if let Some(prof) = self.ime_profiles_cache.get(idx).cloned() {
                                let zh = Lang::resolve(cfg.language) == Lang::ZhCn;
                                let clearing = prof.is_default;
                                let ok = if clearing {
                                    clear_default_ime_override()
                                } else {
                                    set_default_ime_profile(&prof)
                                };
                                self.refresh_ime_profiles_cache(cfg);
                                self.ime_feedback = if ok {
                                    let msg = if clearing {
                                        if zh {
                                            "已取消默认输入法锁定（跟随系统语言列表）".to_string()
                                        } else {
                                            "Cleared default input method override".to_string()
                                        }
                                    } else if zh {
                                        format!("已将「{}」设为系统默认输入法", prof.description)
                                    } else {
                                        format!("Default input method set to {}", prof.description)
                                    };
                                    Some((msg, false))
                                } else {
                                    let msg = if zh {
                                        format!("{}：设置默认输入法失败", prof.description)
                                    } else {
                                        format!("{}: Failed to update default IME", prof.description)
                                    };
                                    Some((msg, true))
                                };
                                if self.visible {
                                    self.render_and_present(engine, cfg);
                                }
                                return SettingsSideEffect::ImeProfilesChanged;
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::DragReorder(_, _) => return SettingsSideEffect::None,
                        SettingAct::OpenSystemUri(uri) => {
                            shell_open_uri_deelevated(uri);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::RecordHotkey(target) => {
                            self.recording = if prev_recording == Some(target) {
                                None
                            } else {
                                Some(target)
                            };
                        }
                        SettingAct::ClearHotkey(target) => match target {
                            RecordTarget::Launcher => cfg.hotkeys.launcher_hotkey = None,
                            RecordTarget::QuickSettings => cfg.hotkeys.qs_hotkey = None,
                        },
                        SettingAct::ApplyRecommendedHotkeys => {
                            cfg.hotkeys = HotkeyConfig::recommended();
                            cfg.custom_start_menu = true;
                            cfg.custom_search = true;
                            cfg.custom_task_view = true;
                        }
                        SettingAct::ClearAllHotkeys => cfg.hotkeys = HotkeyConfig::disabled(),
                        SettingAct::ResetPage(target_tab) => {
                            self.reorder_drag = None;
                            let d = Config::default_for_current_system();
                            match target_tab {
                                SettingsTab::Material => {
                                    cfg.theme_mode = d.theme_mode;
                                    cfg.material = d.material;
                                    cfg.glass_opacity = d.glass_opacity;
                                    cfg.glass_blur = d.glass_blur;
                                    cfg.flyout_material_independent = d.flyout_material_independent;
                                    cfg.flyout_material = d.flyout_material;
                                    cfg.flyout_glass_opacity = d.flyout_glass_opacity;
                                    cfg.flyout_glass_blur = d.flyout_glass_blur;
                                    cfg.glass_refraction = d.glass_refraction;
                                    cfg.glass_tint = d.glass_tint;
                                    cfg.liquid_specular = d.liquid_specular;
                                    cfg.mica_tint_strength = d.mica_tint_strength;
                                    cfg.solid_color_preset = d.solid_color_preset;
                                    cfg.dock_shadow_strength = d.dock_shadow_strength;
                                    cfg.dock_highlight_strength = d.dock_highlight_strength;
                                    self.apply_material_if_needed(cfg.is_dark());
                                }
                                SettingsTab::Shape => {
                                    cfg.bar_style = d.bar_style;
                                    cfg.bar_edge = d.bar_edge;
                                    cfg.icon_align = d.icon_align;
                                    cfg.bar_height = d.bar_height;
                                    cfg.icon_size = d.icon_size;
                                    cfg.icon_gap = d.icon_gap;
                                    cfg.dock_auto_width = d.dock_auto_width;
                                    cfg.dock_corner_radius = d.dock_corner_radius;
                                    cfg.dock_margin = d.dock_margin;
                                    cfg.dock_padding = d.dock_padding;
                                }
                                SettingsTab::Taskbar => {
                                    cfg.magnification_enabled = d.magnification_enabled;
                                    cfg.secondary_magnification_enabled = d.secondary_magnification_enabled;
                                    cfg.dock_anim_preset = d.dock_anim_preset;
                                    cfg.max_zoom_scale = d.max_zoom_scale;
                                    cfg.zoom_radius = d.zoom_radius;
                                    cfg.spring_response = d.spring_response;
                                    cfg.spring_bounce = d.spring_bounce;
                                    cfg.hover_bounce_enabled = d.hover_bounce_enabled;
                                    cfg.hover_bounce_delay_ms = d.hover_bounce_delay_ms;
                                    cfg.hover_bounce_height = d.hover_bounce_height;
                                    cfg.window_anim_style = d.window_anim_style;
                                    cfg.animations_enabled = d.animations_enabled;
                                    cfg.launch_bounce = d.launch_bounce;
                                    cfg.notification_icon_effect = d.notification_icon_effect;
                                    cfg.tray_notification_effect = d.tray_notification_effect;
                                }
                                SettingsTab::Interaction => {
                                    cfg.show_thumbnails = d.show_thumbnails;
                                    cfg.aero_peek_enabled = d.aero_peek_enabled;
                                    cfg.thumb_hover_delay_ms = d.thumb_hover_delay_ms;
                                    cfg.taskbar_middle_click = d.taskbar_middle_click;
                                    cfg.middle_click_thumb_close = d.middle_click_thumb_close;
                                    cfg.middle_click_qs_mute = d.middle_click_qs_mute;
                                }
                                SettingsTab::StartMenu => {
                                    cfg.show_bar_search = d.show_bar_search;
                                    cfg.show_bar_task_view = d.show_bar_task_view;
                                    cfg.start_pinned_cols = d.start_pinned_cols;
                                    cfg.start_pinned_rows = d.start_pinned_rows;
                                    cfg.start_menu_layout = d.start_menu_layout;
                                    cfg.start_default_all_apps = d.start_default_all_apps;
                                    cfg.start_all_apps_grid = d.start_all_apps_grid;
                                    cfg.start_highlight_new_apps = d.start_highlight_new_apps;
                                    cfg.start_new_app_days = d.start_new_app_days;
                                    cfg.start_show_recent = d.start_show_recent;
                                    cfg.start_show_recent_files = d.start_show_recent_files;
                                    cfg.start_show_search_bar = d.start_show_search_bar;
                                    cfg.start_show_account_name = d.start_show_account_name;
                                    cfg.start_show_footer_folders = d.start_show_footer_folders;
                                }
                                SettingsTab::Tray => {
                                    cfg.tray_outer_gap = d.tray_outer_gap;
                                    cfg.tray_inner_gap = d.tray_inner_gap;
                                    cfg.tray_overflow_layout = d.tray_overflow_layout;
                                    cfg.tray_overflow_fixed_count = d.tray_overflow_fixed_count;
                                    cfg.tray_overflow_scrollable = d.tray_overflow_scrollable;
                                }
                                SettingsTab::QuickSettings => {
                                    cfg.quick_tiles = d.quick_tiles;
                                    cfg.show_unsupported_brightness = d.show_unsupported_brightness;
                                    cfg.show_bar_wifi = d.show_bar_wifi;
                                    cfg.show_bar_bluetooth = d.show_bar_bluetooth;
                                    cfg.show_bar_volume = d.show_bar_volume;
                                    cfg.scroll_volume_enabled = d.scroll_volume_enabled;
                                    cfg.show_bar_battery = d.show_bar_battery;
                                }
                                SettingsTab::Clock => {
                                    cfg.clock_time_format = d.clock_time_format;
                                    cfg.clock_date_format = d.clock_date_format;
                                    cfg.show_clock_seconds = d.show_clock_seconds;
                                    cfg.clock_show_date = d.clock_show_date;
                                    cfg.clock_single_line = d.clock_single_line;
                                    cfg.calendar_panel_layout = d.calendar_panel_layout;
                                    cfg.calendar_show_clock_header = d.calendar_show_clock_header;
                                    cfg.calendar_show_analog_clock = d.calendar_show_analog_clock;
                                    cfg.calendar_week_start = d.calendar_week_start;
                                    cfg.calendar_month_mode = d.calendar_month_mode;
                                    cfg.calendar_show_week_numbers = d.calendar_show_week_numbers;
                                    cfg.calendar_highlight_weekends = d.calendar_highlight_weekends;
                                    cfg.calendar_show_holidays = d.calendar_show_holidays;
                                    cfg.calendar_show_lunar = d.calendar_show_lunar;
                                }
                                SettingsTab::Notifications => {
                                    cfg.show_bar_notifications = d.show_bar_notifications;
                                    cfg.dnd_enabled = d.dnd_enabled;
                                    cfg.notif_badge_style = d.notif_badge_style;
                                    cfg.notif_panel_width = d.notif_panel_width;
                                    cfg.notif_group_by_app = d.notif_group_by_app;
                                    cfg.notif_expand_groups_default = d.notif_expand_groups_default;
                                    cfg.notif_show_images = d.notif_show_images;
                                    cfg.notif_history_limit = d.notif_history_limit;
                                }
                                SettingsTab::Monitor => {
                                    cfg.show_sys_monitor = d.show_sys_monitor;
                                    cfg.sys_monitor_metrics = d.sys_monitor_metrics;
                                    cfg.sys_monitor_layout = d.sys_monitor_layout;
                                    cfg.sys_monitor_colored = d.sys_monitor_colored;
                                    cfg.sys_monitor_high_alert = d.sys_monitor_high_alert;
                                    cfg.sys_monitor_high_threshold = d.sys_monitor_high_threshold;
                                    cfg.sys_monitor_net_bits = d.sys_monitor_net_bits;
                                    cfg.sys_monitor_interval_ms = d.sys_monitor_interval_ms;
                                    cfg.sys_monitor_scope = d.sys_monitor_scope;
                                }
                                SettingsTab::Ime => {
                                    cfg.show_bar_ime = d.show_bar_ime;
                                    cfg.show_disabled_imes = d.show_disabled_imes;
                                    cfg.ime_order = d.ime_order;
                                    self.refresh_ime_profiles_cache(cfg);
                                }
                                SettingsTab::AutoHide => {
                                    cfg.auto_hide = d.auto_hide;
                                    cfg.fullscreen_avoidance = d.fullscreen_avoidance;
                                    cfg.auto_hide_wake_on_win_key = d.auto_hide_wake_on_win_key;
                                    cfg.auto_hide_trigger_px = d.auto_hide_trigger_px;
                                    cfg.auto_hide_show_delay_ms = d.auto_hide_show_delay_ms;
                                    cfg.auto_hide_hide_delay_ms = d.auto_hide_hide_delay_ms;
                                    cfg.auto_hide_excluded_apps = d.auto_hide_excluded_apps;
                                }
                                SettingsTab::MultiMonitor => {
                                    cfg.multi_monitor_mode = d.multi_monitor_mode;
                                    cfg.secondary_magnification_enabled = d.secondary_magnification_enabled;
                                    cfg.window_scope = d.window_scope;
                                    cfg.overflow_mode = d.overflow_mode;
                                    cfg.tray_scope = d.tray_scope;
                                    cfg.sys_monitor_scope = d.sys_monitor_scope;
                                    cfg.ime_scope = d.ime_scope;
                                    cfg.qs_scope = d.qs_scope;
                                    cfg.clock_scope = d.clock_scope;
                                    cfg.notif_scope = d.notif_scope;
                                    cfg.search_scope = d.search_scope;
                                    cfg.task_view_scope = d.task_view_scope;
                                    cfg.show_desktop_scope = d.show_desktop_scope;
                                }
                                SettingsTab::Hotkeys => {
                                    cfg.custom_start_menu = d.custom_start_menu;
                                    cfg.custom_search = d.custom_search;
                                    cfg.custom_task_view = d.custom_task_view;
                                    cfg.hotkeys = d.hotkeys;
                                }
                                SettingsTab::System => {
                                    cfg.language = d.language;
                                }
                                SettingsTab::Updates => {
                                    cfg.update_auto_check = d.update_auto_check;
                                    cfg.update_notify_new = d.update_notify_new;
                                    cfg.update_show_notes_after = d.update_show_notes_after;
                                    cfg.update_channel = d.update_channel;
                                    cfg.update_route = d.update_route;
                                    cfg.update_proxy = d.update_proxy.clone();
                                    if let Ok(mut g) = self.update_status.lock() {
                                        *g = UpdateStatus::Idle;
                                    }
                                }
                                SettingsTab::About => {}
                            }
                        }
                        SettingAct::ResetOpacity => {
                            let mut p = Config::default_for_current_system();
                            p.apply_material_preset(cfg.material);
                            cfg.glass_opacity = p.glass_opacity;
                        }
                        SettingAct::ResetGlassBlur => {
                            let mut p = Config::default_for_current_system();
                            p.apply_material_preset(cfg.material);
                            cfg.glass_blur = p.glass_blur;
                        }
                        SettingAct::ResetFlyoutOpacity => {
                            let mut p = Config::default_for_current_system();
                            p.apply_flyout_material_preset(cfg.flyout_material);
                            cfg.flyout_glass_opacity = p.flyout_glass_opacity;
                        }
                        SettingAct::ResetFlyoutGlassBlur => {
                            let mut p = Config::default_for_current_system();
                            p.apply_flyout_material_preset(cfg.flyout_material);
                            cfg.flyout_glass_blur = p.flyout_glass_blur;
                        }
                        SettingAct::ResetMicaTint => {
                            cfg.mica_tint_strength = Config::default_for_current_system().mica_tint_strength
                        }
                        SettingAct::ResetDockShadow => {
                            cfg.dock_shadow_strength = Config::default_for_current_system().dock_shadow_strength
                        }
                        SettingAct::ResetDockHighlight => {
                            let mut p = Config::default_for_current_system();
                            p.apply_material_preset(cfg.material);
                            cfg.dock_highlight_strength = p.dock_highlight_strength;
                        }
                        SettingAct::ResetBarHeight => cfg.bar_height = Config::default_for_current_system().bar_height,
                        SettingAct::ResetIconSize => cfg.icon_size = Config::default_for_current_system().icon_size,
                        SettingAct::ResetIconGap => cfg.icon_gap = Config::default_for_current_system().icon_gap,
                        SettingAct::ResetTrayOuterGap => {
                            cfg.tray_outer_gap = Config::default_for_current_system().tray_outer_gap
                        }
                        SettingAct::ResetTrayInnerGap => {
                            cfg.tray_inner_gap = Config::default_for_current_system().tray_inner_gap
                        }
                        SettingAct::ResetTrayOverflowCount => {
                            cfg.tray_overflow_fixed_count =
                                Config::default_for_current_system().tray_overflow_fixed_count
                        }
                        SettingAct::ResetNotifPanelWidth => {
                            cfg.notif_panel_width =
                                Config::default_for_current_system().notif_panel_width
                        }
                        SettingAct::ResetDockRadius => {
                            cfg.dock_corner_radius = Config::default_for_current_system().dock_corner_radius
                        }
                        SettingAct::ResetDockMargin => cfg.dock_margin = Config::default_for_current_system().dock_margin,
                        SettingAct::ResetDockPadding => {
                            cfg.dock_padding = Config::default_for_current_system().dock_padding
                        }
                        SettingAct::ResetZoomScale => {
                            cfg.max_zoom_scale = Config::default_for_current_system().max_zoom_scale
                        }
                        SettingAct::ResetZoomRadius => cfg.zoom_radius = Config::default_for_current_system().zoom_radius,
                        SettingAct::ResetSpringResponse => {
                            cfg.spring_response = Config::default_for_current_system().spring_response;
                            self.curve_play_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::ResetSpringBounce => {
                            cfg.spring_bounce = Config::default_for_current_system().spring_bounce;
                            self.curve_play_t = Some(0.0);
                            self.ensure_anim_timer();
                        }
                        SettingAct::ResetHoverBounceDelay => {
                            cfg.hover_bounce_delay_ms = Config::default_for_current_system().hover_bounce_delay_ms
                        }
                        SettingAct::ResetHoverBounceHeight => {
                            cfg.hover_bounce_height = Config::default_for_current_system().hover_bounce_height
                        }
                        SettingAct::ResetThumbDelay => {
                            cfg.thumb_hover_delay_ms = Config::default_for_current_system().thumb_hover_delay_ms
                        }
                        SettingAct::ResetAutoHideTriggerPx => {
                            cfg.auto_hide_trigger_px = Config::default_for_current_system().auto_hide_trigger_px
                        }
                        SettingAct::ResetAutoHideShowDelay => {
                            cfg.auto_hide_show_delay_ms = Config::default_for_current_system().auto_hide_show_delay_ms
                        }
                        SettingAct::ResetAutoHideHideDelay => {
                            cfg.auto_hide_hide_delay_ms = Config::default_for_current_system().auto_hide_hide_delay_ms
                        }
                        SettingAct::ResetDefaults => {
                            self.reorder_drag = None;
                            let hk = cfg.hotkeys.clone();
                            let auto = cfg.autostart;
                            let lang_p = cfg.language;
                            *cfg = Config::default_for_current_system();
                            cfg.hotkeys = hk;
                            cfg.autostart = auto;
                            cfg.language = lang_p;
                            self.open_combo = None;
                            self.apply_material_if_needed(cfg.is_dark());
                        }
                        SettingAct::RestartApp => {
                            self.hide();
                            return SettingsSideEffect::RestartApp;
                        }
                        SettingAct::RestoreAndExit => {
                            self.hide();
                            return SettingsSideEffect::RestoreAndExit;
                        }
                        SettingAct::ToggleNavCollapse => {
                            self.navigation_layout.collapsed = !self.navigation_layout.collapsed;
                            self.nav_divider_hovered = false;
                            if cfg.animations_enabled {
                                self.ensure_anim_timer();
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::CheckUpdatesNow => {
                            let norm = resolve_update_repo(&cfg.github_repo);
                            start_github_update_check(
                                norm,
                                cfg.update_channel,
                                Lang::resolve(cfg.language),
                                self.hwnd,
                                Arc::clone(&self.update_status),
                            );
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::DownloadUpdate => {
                            let info_opt = self.update_status.lock().ok().and_then(|g| {
                                if let UpdateStatus::Available { info, .. } = &*g {
                                    Some(info.clone())
                                } else {
                                    None
                                }
                            });
                            if let Some(info) = info_opt {
                                start_in_app_update_download(
                                    info,
                                    cfg.update_route,
                                    cfg.update_proxy.clone(),
                                    cfg.update_channel,
                                    Lang::resolve(cfg.language),
                                    self.hwnd,
                                    Arc::clone(&self.update_status),
                                );
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::CancelUpdateDownload => {
                            cancel_update_download();
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::InstallStagedUpdate => {
                            return SettingsSideEffect::InstallStagedUpdate;
                        }
                        SettingAct::InstallLocalUpdate => {
                            return SettingsSideEffect::PickAndInstallLocalUpdate;
                        }
                        SettingAct::OpenUpdateDownload(url)
                        | SettingAct::OpenExternalUrl(url) => {
                            Self::open_allowed_github_url(&url);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ToggleUpdateAutoCheck => {
                            cfg.update_auto_check = !cfg.update_auto_check;
                        }
                        SettingAct::ToggleUpdateNotifyNew => {
                            cfg.update_notify_new = !cfg.update_notify_new;
                        }
                        SettingAct::ToggleUpdateShowNotesAfter => {
                            cfg.update_show_notes_after = !cfg.update_show_notes_after;
                        }
                        SettingAct::UpdateChannel(ch) => {
                            cfg.update_channel = ch;
                            let norm = resolve_update_repo(&cfg.github_repo);
                            start_github_update_check(
                                norm,
                                cfg.update_channel,
                                Lang::resolve(cfg.language),
                                self.hwnd,
                                Arc::clone(&self.update_status),
                            );
                        }
                        SettingAct::UpdateRoute(route) => {
                            cfg.update_route = route;
                        }
                        SettingAct::UpdateProxy(proxy) => {
                            cfg.update_proxy = proxy;
                        }
                        SettingAct::OpenInfoModal(kind) => {
                            self.info_modal = Some(kind);
                            self.modal_scroll_y = 0.0;
                            self.open_combo = None;
                            self.hovered = None;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::CloseInfoModal => {
                            self.info_modal = None;
                            self.modal_scroll_y = 0.0;
                            self.hovered = None;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::CopyDiagnostics => {
                            let summary = Self::format_diagnostics_summary(
                                cfg,
                                Lang::resolve(cfg.language),
                                &self.monitors_cache,
                            );
                            let _ = copy_text_to_clipboard(self.hwnd, &summary);
                            self.copied_diag_until =
                                Some(Instant::now() + std::time::Duration::from_millis(2000));
                            unsafe {
                                let _ = SetTimer(self.hwnd, TIMER_FLASH, 2050, None);
                            }
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::OpenConfigFolder => {
                            shell_open_folder(&Config::config_dir());
                            return SettingsSideEffect::None;
                        }
                        SettingAct::JumpToUpdatesAndCheck => {
                            self.leave_manager();
                            self.tab = SettingsTab::Updates;
                            self.open_combo = None;
                            self.info_modal = None;
                            self.reorder_drag = None;
                            self.modal_scroll_y = 0.0;
                            self.center_scroll_y = 0.0;
                            self.inspector_scroll_y = 0.0;
                            self.hovered = None;
                            let norm = resolve_update_repo(&cfg.github_repo);
                            start_github_update_check(
                                norm,
                                cfg.update_channel,
                                Lang::resolve(cfg.language),
                                self.hwnd,
                                Arc::clone(&self.update_status),
                            );
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::FocusSettingsSearch => {
                            self.search_focused = true;
                            self.navigation_layout.collapsed = false;
                            self.nav_divider_hovered = false;
                            self.open_combo = None;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::ClearSettingsSearch => {
                            self.search_query.clear();
                            self.search_sel_idx = 0;
                            self.search_focused = true;
                            if self.visible {
                                self.render_and_present(engine, cfg);
                            }
                            return SettingsSideEffect::None;
                        }
                        SettingAct::JumpToSearchResult(tb, title, scroll_bottom) => {
                            self.apply_search_jump(tb, title, scroll_bottom, engine, cfg);
                            return SettingsSideEffect::None;
                        }
                        SettingAct::Opacity
                        | SettingAct::GlassBlur
                        | SettingAct::FlyoutOpacity
                        | SettingAct::FlyoutGlassBlur
                        | SettingAct::MicaTint
                        | SettingAct::DockShadow
                        | SettingAct::DockHighlight
                        | SettingAct::BarHeight
                        | SettingAct::IconSize
                        | SettingAct::IconGap
                        | SettingAct::TrayOuterGap
                        | SettingAct::TrayInnerGap
                        | SettingAct::TrayOverflowCount
                        | SettingAct::NotifPanelWidth
                        | SettingAct::DockRadius
                        | SettingAct::DockMargin
                        | SettingAct::DockPadding
                        | SettingAct::ZoomScale
                        | SettingAct::ZoomRadius
                        | SettingAct::SpringResponse
                        | SettingAct::SpringBounce
                        | SettingAct::HoverBounceDelay
                        | SettingAct::HoverBounceHeight
                        | SettingAct::ThumbDelay
                        | SettingAct::AutoHideTriggerPx
                        | SettingAct::AutoHideShowDelay
                        | SettingAct::AutoHideHideDelay => {}
                    }
                    if self.visible {
                        self.render_and_present(engine, cfg);
                    }
                    SettingsSideEffect::ConfigPreview
            }
        }
    }

    fn apply_slider(&mut self, act: &SettingAct, frac: f32, cfg: &mut Config) {
        let s = strings(Lang::resolve(cfg.language));
        self.detail_zoom = None;
        match act {
            SettingAct::Opacity => {
                cfg.glass_opacity = (1.0 - frac.clamp(0.0, 1.0)).clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_opacity);
                self.detail_zoom = Some(DetailZoomKind::SurfaceClarity);
            }
            SettingAct::GlassBlur => {
                cfg.glass_blur = frac.clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_glass_blur);
                self.detail_zoom = Some(DetailZoomKind::SurfaceClarity);
            }
            SettingAct::FlyoutOpacity => {
                cfg.flyout_glass_opacity = (1.0 - frac.clamp(0.0, 1.0)).clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_flyout_opacity);
            }
            SettingAct::FlyoutGlassBlur => {
                cfg.flyout_glass_blur = frac.clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_flyout_blur);
            }
            SettingAct::MicaTint => {
                cfg.mica_tint_strength = 0.05 + frac * (0.85 - 0.05);
                self.active_dim_hint = Some(s.sec_mica_tint);
                self.detail_zoom = Some(DetailZoomKind::SurfaceClarity);
            }
            SettingAct::DockShadow => {
                cfg.dock_shadow_strength = frac.clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_dock_shadow);
                self.detail_zoom = Some(DetailZoomKind::OuterShadow);
            }
            SettingAct::DockHighlight => {
                cfg.dock_highlight_strength = frac.clamp(0.0, 1.0);
                self.active_dim_hint = Some(s.sec_dock_highlight);
                self.detail_zoom = Some(DetailZoomKind::EdgeHighlight);
            }
            SettingAct::BarHeight => {
                cfg.bar_height = (40.0 + frac * 32.0).round() as i32;
                self.active_dim_hint = Some(s.sec_bar_height);
            }
            SettingAct::IconSize => {
                cfg.icon_size = (20.0 + frac * 24.0).round();
                self.active_dim_hint = Some(s.sec_icon_size);
            }
            SettingAct::IconGap => {
                cfg.icon_gap = (2.0 + frac * 18.0).round();
                self.active_dim_hint = Some(s.sec_icon_gap);
            }
            SettingAct::TrayOuterGap => {
                cfg.tray_outer_gap = (frac * 16.0).round();
                self.active_dim_hint = Some(s.sec_tray_outer_gap);
            }
            SettingAct::TrayInnerGap => {
                cfg.tray_inner_gap = (2.0 + frac * 14.0).round();
                self.active_dim_hint = Some(s.sec_tray_inner_gap);
            }
            SettingAct::TrayOverflowCount => {
                cfg.tray_overflow_fixed_count =
                    (2.0 + frac.clamp(0.0, 1.0) * 8.0).round().clamp(2.0, 10.0) as u8;
                self.active_dim_hint = Some(s.sec_tray_overflow_count);
            }
            SettingAct::NotifPanelWidth => {
                cfg.notif_panel_width =
                    (340.0 + frac.clamp(0.0, 1.0) * 180.0).round().clamp(340.0, 520.0) as i32;
                self.active_dim_hint = Some(s.sec_notif_panel_width);
            }
            SettingAct::DockRadius => {
                cfg.dock_corner_radius = (6.0 + frac * 30.0).round();
                self.active_dim_hint = Some(s.sec_dock_radius);
                self.detail_zoom = Some(DetailZoomKind::CornerRadius);
            }
            SettingAct::DockMargin => {
                cfg.dock_margin = (4.0 + frac * 36.0).round();
                self.active_dim_hint = Some(s.sec_dock_margin);
            }
            SettingAct::DockPadding => {
                cfg.dock_padding = (6.0 + frac * 22.0).round();
                self.active_dim_hint = Some(s.sec_dock_padding);
                self.detail_zoom = Some(DetailZoomKind::EndPadding);
            }
            SettingAct::ZoomScale => {
                cfg.max_zoom_scale = 1.05 + frac * 1.15;
                self.active_dim_hint = Some(s.sec_zoom_scale);
            }
            SettingAct::ZoomRadius => {
                cfg.zoom_radius = 60.0 + frac * 180.0;
                self.active_dim_hint = Some(s.sec_zoom_radius);
            }
            SettingAct::SpringResponse => {
                cfg.spring_response = (0.10 + frac * 0.35).clamp(0.10, 0.45);
                self.active_dim_hint = Some(s.motion_response_label);
                self.curve_play_t = Some(0.0);
                self.ensure_anim_timer();
            }
            SettingAct::SpringBounce => {
                cfg.spring_bounce = (frac * 0.45).clamp(0.0, 0.45);
                self.active_dim_hint = Some(s.motion_bounce_label);
                self.curve_play_t = Some(0.0);
                self.ensure_anim_timer();
            }
            SettingAct::HoverBounceDelay => {
                cfg.hover_bounce_delay_ms = ((100.0 + frac * 1400.0) / 50.0).round() as u32 * 50;
                self.active_dim_hint = Some(s.sec_hover_bounce_delay);
            }
            SettingAct::HoverBounceHeight => {
                cfg.hover_bounce_height = ((1.0 + frac * 9.0) * 2.0).round() * 0.5;
                self.active_dim_hint = Some(s.sec_hover_bounce_height);
            }
            SettingAct::ThumbDelay => {
                cfg.thumb_hover_delay_ms = ((50.0 + frac * 1450.0) / 50.0).round() as u32 * 50;
                self.active_dim_hint = Some(s.sec_thumb_delay);
            }
            SettingAct::AutoHideTriggerPx => {
                cfg.auto_hide_trigger_px = (1.0 + frac * 11.0).round() as i32;
                self.active_dim_hint = Some(s.sec_autohide_trigger_px);
            }
            SettingAct::AutoHideShowDelay => {
                cfg.auto_hide_show_delay_ms = ((frac * 500.0) / 25.0).round() as u32 * 25;
                self.active_dim_hint = Some(s.sec_autohide_show_delay);
            }
            SettingAct::AutoHideHideDelay => {
                cfg.auto_hide_hide_delay_ms = ((150.0 + frac * 1350.0) / 50.0).round() as u32 * 50;
                self.active_dim_hint = Some(s.sec_autohide_hide_delay);
            }
            _ => {}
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

unsafe fn resolve_restore_monitor(
    hwnd: HWND,
    ud: &WndUd,
    proposed: Option<RECT>,
) -> HMONITOR {
    let valid_hmon = |raw: isize| -> Option<HMONITOR> {
        if raw == 0 {
            return None;
        }
        let hm = HMONITOR(raw as *mut _);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hm, &mut mi).as_bool() {
            Some(hm)
        } else {
            None
        }
    };

    if let Some(hm) = valid_hmon(ud.restoring_hmon.get()) {
        return hm;
    }

    let iconic = IsIconic(hwnd).as_bool();
    if iconic {
        ud.was_minimized.set(true);
    }
    let mut wr = RECT::default();
    let wr_ok = GetWindowRect(hwnd, &mut wr).is_ok();
    let offscreen = !wr_ok || (wr.left <= -20000 && wr.top <= -20000);

    if iconic || offscreen || ud.was_minimized.get() {
        if let Some(hm) = valid_hmon(ud.last_hmon.get()) {
            return hm;
        }
        if iconic {
            let hm = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if !hm.0.is_null() {
                ud.last_hmon.set(hm.0 as isize);
                return hm;
            }
        }
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(hwnd, &mut wp).is_ok() {
            let nrc = wp.rcNormalPosition;
            if nrc.right > nrc.left && nrc.bottom > nrc.top {
                let hm = MonitorFromRect(&nrc, MONITOR_DEFAULTTONEAREST);
                if !hm.0.is_null() {
                    ud.last_hmon.set(hm.0 as isize);
                    return hm;
                }
            }
        }
    }

    if let Some(rc) = proposed {
        if rc.right > rc.left && rc.bottom > rc.top && rc.left > -20000 && rc.top > -20000 {
            let hm = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
            if !hm.0.is_null() {
                return hm;
            }
        }
    }

    let hm = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if !hm.0.is_null() {
        return hm;
    }
    valid_hmon(ud.last_hmon.get()).unwrap_or(hm)
}

unsafe extern "system" fn settings_wndproc(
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WndUd;
    if let Some(ud) = ptr.as_ref() {
        keyboard::owned_window_focus(hwnd, msg, wparam, ud);
    }
    if let Some(r) = crate::accessibility::window_message(hwnd,msg,wparam,lparam) {return r;}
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
    let ud = &*ptr;
    let sc = ud.scale.get().max(1.0);
    let cb = ud.cb;
    let tag = ud.tag;
    match msg {
        crate::accessibility::WM_ACCESS_ACTION => {
            if let Some(r) = crate::accessibility::take_request(hwnd,wparam,lparam) { cb(tag,SettingsEv::Access(r)); }
            LRESULT(0)
        }
        WM_NCCALCSIZE if wparam.0 != 0 => {
            let ncp = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
            if IsZoomed(hwnd).as_bool() {
                let hmon = resolve_restore_monitor(hwnd, ud, Some(ncp.rgrc[0]));
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if !hmon.0.is_null() && GetMonitorInfoW(hmon, &mut mi).as_bool() {
                    ncp.rgrc[0] = mi.rcWork;
                    ud.last_hmon.set(hmon.0 as isize);
                }
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let has_update = GetUpdateRect(hwnd, None, false).as_bool();
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            let skip_empty_dpi = ud.dpi_paint_skip.replace(false);
            if has_update || !skip_empty_dpi {
                cb(tag, SettingsEv::Paint);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let hmon = resolve_restore_monitor(hwnd, ud, None);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !hmon.0.is_null() && GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let work_w = (mi.rcWork.right - mi.rcWork.left).max(1);
                let work_h = (mi.rcWork.bottom - mi.rcWork.top).max(1);
                let (fit_w, fit_h) = SettingsWindow::fit_size_in_work_px(work_w, work_h, sc);
                mmi.ptMinTrackSize.x = ((520.0 * sc).round() as i32).min(fit_w);
                mmi.ptMinTrackSize.y = ((420.0 * sc).round() as i32).min(fit_h);
                mmi.ptMaxPosition.x = mi.rcWork.left - mi.rcMonitor.left;
                mmi.ptMaxPosition.y = mi.rcWork.top - mi.rcMonitor.top;
                mmi.ptMaxSize.x = work_w;
                mmi.ptMaxSize.y = work_h;
            } else {
                mmi.ptMinTrackSize.x = (520.0 * sc).round() as i32;
                mmi.ptMinTrackSize.y = (420.0 * sc).round() as i32;
            }
            LRESULT(0)
        }
        WM_DPICHANGED_MSG => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            let new_sc = (new_dpi / 96.0).max(1.0);
            let rc = *(lparam.0 as *const RECT);
            let zoomed = IsZoomed(hwnd).as_bool();
            let mut px = rc.left;
            let mut py = rc.top;
            let mut w_px = (rc.right - rc.left).max(1);
            let mut h_px = (rc.bottom - rc.top).max(1);
            let hmon = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !hmon.0.is_null() && GetMonitorInfoW(hmon, &mut mi).as_bool() {
                ud.last_hmon.set(hmon.0 as isize);
                let ww = (mi.rcWork.right - mi.rcWork.left).max(1);
                let wh = (mi.rcWork.bottom - mi.rcWork.top).max(1);
                if zoomed {
                    px = mi.rcWork.left;
                    py = mi.rcWork.top;
                    w_px = ww;
                    h_px = wh;
                } else {
                    w_px = w_px.clamp(1, ww);
                    h_px = h_px.clamp(1, wh);
                    px = px.clamp(mi.rcWork.left, (mi.rcWork.right - w_px).max(mi.rcWork.left));
                    py = py.clamp(mi.rcWork.top, (mi.rcWork.bottom - h_px).max(mi.rcWork.top));
                }
            }
            ud.scale.set(new_sc);
            ud.in_dpi_change.set(true);
            let _ = SetWindowPos(
                hwnd,
                None,
                px,
                py,
                w_px,
                h_px,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            ud.in_dpi_change.set(false);
            let _ = ValidateRect(hwnd, None);
            ud.dpi_paint_skip.set(true);
            let mut cli = RECT::default();
            let (cw, ch) = if GetClientRect(hwnd, &mut cli).is_ok() {
                ((cli.right - cli.left).max(1), (cli.bottom - cli.top).max(1))
            } else {
                (w_px.max(1), h_px.max(1))
            };
            let zoomed_after = IsZoomed(hwnd).as_bool();
            ud.w_log.set(((cw as f32) / new_sc).floor().max(1.0) as i32);
            ud.h_log.set(((ch as f32) / new_sc).floor().max(1.0) as i32);
            ud.maximized.set(zoomed_after);
            cb(tag, SettingsEv::DpiChanged(new_sc, px, py, cw, ch));
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                let lx = (sx - rc.left) as f32 / sc;
                let ly = (sy - rc.top) as f32 / sc;
                if !ud.maximized.get() {
                    let b = 6.0f32;
                    let w_l = ud.w_log.get() as f32;
                    let h_l = ud.h_log.get() as f32;
                    let left = lx < b;
                    let right = lx >= w_l - b;
                    let top = ly < b;
                    let bottom = ly >= h_l - b;
                    if top && left {
                        return LRESULT(HTTOPLEFT as isize);
                    }
                    if top && right {
                        return LRESULT(HTTOPRIGHT as isize);
                    }
                    if bottom && left {
                        return LRESULT(HTBOTTOMLEFT as isize);
                    }
                    if bottom && right {
                        return LRESULT(HTBOTTOMRIGHT as isize);
                    }
                    if left {
                        return LRESULT(HTLEFT as isize);
                    }
                    if right {
                        return LRESULT(HTRIGHT as isize);
                    }
                    if top {
                        return LRESULT(HTTOP as isize);
                    }
                    if bottom {
                        return LRESULT(HTBOTTOM as isize);
                    }
                }
                if ud.max_btn_rect.get().contains(lx, ly) {
                    return LRESULT(HTMAXBUTTON as isize);
                }
                if ly < HEADER_H && lx < ud.hdr_drag_max_x.get() && !ud.nav_tog_rect.get().contains(lx, ly) {
                    return LRESULT(HTCAPTION as isize);
                }
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_NCMOUSEMOVE_MSG => {
            if wparam.0 == HTMAXBUTTON as usize {
                let r = ud.max_btn_rect.get();
                let cx = r.x + r.w * 0.5;
                let cy = r.y + r.h * 0.5;
                cb(tag, SettingsEv::Move(cx, cy));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCMOUSELEAVE_MSG => {
            ud.nc_max_pressed.set(false);
            cb(tag, SettingsEv::Leave);
            LRESULT(0)
        }
        WM_NCLBUTTONDOWN_MSG if wparam.0 == HTMAXBUTTON as usize => {
            ud.nc_max_pressed.set(true);
            LRESULT(0)
        }
        WM_NCLBUTTONUP_MSG if wparam.0 == HTMAXBUTTON as usize => {
            let was = ud.nc_max_pressed.replace(false);
            if was {
                cb(tag, SettingsEv::NcMaxClick);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let idc = match ud.cursor_kind.get() {
                    4 => IDC_SIZEWE,
                    3 => IDC_SIZEALL,
                    2 => IDC_IBEAM,
                    1 => IDC_HAND,
                    _ => IDC_ARROW,
                };
                unsafe {
                    SetCursor(LoadCursorW(None, idc).unwrap_or_default());
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            cb(tag, SettingsEv::Close);
            LRESULT(0)
        }
        WM_MOVE => {
            let mut rc = RECT::default();
            if !IsIconic(hwnd).as_bool()
                && !ud.was_minimized.get()
                && GetWindowRect(hwnd, &mut rc).is_ok()
                && rc.left > -20000
                && rc.top > -20000
            {
                let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                if !hmon.0.is_null() {
                    ud.last_hmon.set(hmon.0 as isize);
                }
                cb(tag, SettingsEv::Moved(rc.left, rc.top));
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if wparam.0 == SIZE_MINIMIZED as usize {
                ud.was_minimized.set(true);
            } else if !ud.in_dpi_change.get() {
                let w = (lparam.0 & 0xFFFF) as i16 as i32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if w > 0 && h > 0 {
                    if !IsIconic(hwnd).as_bool() {
                        ud.was_minimized.set(false);
                        let mut rc = RECT::default();
                        if GetWindowRect(hwnd, &mut rc).is_ok()
                            && rc.left > -20000
                            && rc.top > -20000
                        {
                            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                            if !hmon.0.is_null() {
                                ud.last_hmon.set(hmon.0 as isize);
                            }
                        }
                    }
                    let zoomed = IsZoomed(hwnd).as_bool();
                    ud.w_log.set(((w as f32) / sc).floor().max(1.0) as i32);
                    ud.h_log.set(((h as f32) / sc).floor().max(1.0) as i32);
                    ud.maximized.set(zoomed);
                    cb(tag, SettingsEv::Resized(w, h, zoomed));
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ANIM {
                cb(tag, SettingsEv::AnimTick);
            } else if wparam.0 == TIMER_FLASH {
                let _ = KillTimer(hwnd, TIMER_FLASH);
                cb(tag, SettingsEv::FlashExpired);
            } else if wparam.0 == TIMER_WALLPAPER_RETRY {
                let _ = KillTimer(hwnd, TIMER_WALLPAPER_RETRY);
                cb(tag, SettingsEv::WallpaperRetry);
            } else if wparam.0 == managers::COMPONENT_TIMER {
                cb(tag, SettingsEv::RefreshComponents);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !ud.tracking_mouse.get() {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    ud.tracking_mouse.set(true);
                }
            }
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            cb(tag, SettingsEv::Move(x, y));
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            ud.tracking_mouse.set(false);
            cb(tag, SettingsEv::Leave);
            LRESULT(0)
        }
        WM_CANCELMODE_MSG => {
            if unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() } == hwnd {
                ud.releasing_capture.set(true);
                let _ = ReleaseCapture();
                ud.releasing_capture.set(false);
            }
            ud.tracking_mouse.set(false);
            ud.nc_max_pressed.set(false);
            cb(tag, SettingsEv::Cancel);
            LRESULT(0)
        }
        WM_CAPTURECHANGED_MSG => {
            if ud.releasing_capture.get() || (lparam.0 as isize == hwnd.0 as isize) {
                return LRESULT(0);
            }
            ud.tracking_mouse.set(false);
            ud.nc_max_pressed.set(false);
            cb(tag, SettingsEv::Cancel);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = SetCapture(hwnd);
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            let shift = wparam.0 & windows::Win32::System::SystemServices::MK_SHIFT.0 as usize != 0;
            cb(tag, SettingsEv::Down(x, y, shift));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            ud.releasing_capture.set(true);
            let _ = ReleaseCapture();
            ud.releasing_capture.set(false);
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            cb(tag, SettingsEv::Up(x, y));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            cb(
                tag,
                SettingsEv::Wheel(delta, pt.x as f32 / sc, pt.y as f32 / sc),
            );
            LRESULT(0)
        }
        WM_KEYDOWN => {
            cb(tag, SettingsEv::KeyDown(wparam.0 as u16));
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_KILLFOCUS => {
            ud.text_input.reset();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CHAR_MSG => {
            if let Some(ch) = ud.text_input.push(wparam.0 as u16) {
                cb(tag, SettingsEv::Char(ch));
            }
            LRESULT(0)
        }
        x if x == WM_APP_UPDATE_READY => {
            cb(tag, SettingsEv::UpdateStatusReady);
            LRESULT(0)
        }
        WM_SYSKEYDOWN => {
            let recording = unsafe {
                let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if raw != 0 {
                    (*(raw as *const WndUd)).is_recording.get()
                } else {
                    false
                }
            };
            if recording {
                cb(tag, SettingsEv::KeyDown(wparam.0 as u16));
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_lookup_by_action_survives_dynamic_hit_list_shifts() {
        let slider_rect = HitRect::new(20.0, 120.0, 220.0, 24.0);
        let toggle_rect = HitRect::new(20.0, 150.0, 220.0, 36.0);

        // Before crossing default: [ResetOpacity, OpacitySlider, ToggleLiquidSpecular]
        let hits_with_reset = vec![
            HitItem {
                semantics: None,
                rect: HitRect::new(160.0, 99.0, 20.0, 20.0),
                act: SettingAct::ResetOpacity,
                is_slider: false,
            },
            HitItem {
                semantics: None,
                rect: slider_rect,
                act: SettingAct::Opacity,
                is_slider: true,
            },
            HitItem {
                semantics: None,
                rect: toggle_rect,
                act: SettingAct::ToggleLiquidSpecular,
                is_slider: false,
            },
        ];
        // When crossing default (ResetOpacity disappears): index 1 becomes ToggleLiquidSpecular!
        let hits_without_reset = vec![
            HitItem {
                semantics: None,
                rect: slider_rect,
                act: SettingAct::Opacity,
                is_slider: true,
            },
            HitItem {
                semantics: None,
                rect: toggle_rect,
                act: SettingAct::ToggleLiquidSpecular,
                is_slider: false,
            },
        ];

        assert_eq!(hits_with_reset[1].act, SettingAct::Opacity);
        assert_eq!(hits_without_reset[1].act, SettingAct::ToggleLiquidSpecular);
        let found = SettingsWindow::find_slider_hit(&hits_without_reset, &SettingAct::Opacity)
            .expect("slider should still be found by action identity");
        assert!(found.is_slider);
        assert_eq!(found.rect.y, slider_rect.y);
    }

    #[test]
    fn topology_rects_do_not_overlap_on_mixed_landscape_portrait_monitors() {
        let monitors = vec![
            MonitorDesc {
                handle: 1,
                bounds: RECT { left: 0, top: 0, right: 3840, bottom: 2160 },
                dpi: 192,
                is_primary: true,
                device_name: "DISPLAY1".into(),
                refresh_hz: 119,
            },
            MonitorDesc {
                handle: 2,
                bounds: RECT { left: 3840, top: -840, right: 6000, bottom: 3000 },
                dpi: 192,
                is_primary: false,
                device_name: "DISPLAY2".into(),
                refresh_hz: 119,
            },
        ];
        let rects = SettingsWindow::compute_topology_monitor_rects(&monitors, 16.0, 50.0, 768.0, 152.0);
        assert_eq!(rects.len(), 2);
        let (x0, _y0, w0, _h0) = rects[0];
        let (x1, _y1, _w1, _h1) = rects[1];
        assert!(
            x0 + w0 < x1,
            "monitor boxes overlapped: first right={} >= second left={}",
            x0 + w0,
            x1
        );
    }

    #[test]
    fn proportional_seg_widths_preserve_sum_and_allocate_more_to_wider_labels() {
        let widths = SettingsWindow::compute_proportional_seg_widths(&[80.0, 160.0, 90.0], 400.0, 2.0);
        assert_eq!(widths.len(), 3);
        let sum: f32 = widths.iter().sum();
        assert!((sum - 396.0).abs() < 0.01);
        assert!(widths[1] > widths[0] * 1.4);
    }

    #[test]
    fn dropdown_popup_rect_opens_below_and_flips_above_near_bottom() {
        let trigger_top = HitRect::new(600.0, 120.0, 220.0, 34.0);
        let pop_below = SettingsWindow::compute_dropdown_popup_rect(trigger_top, 4, 1220.0, 790.0);
        assert!(pop_below.y > trigger_top.y);
        assert!((pop_below.x - 600.0).abs() < 0.01);

        let trigger_bottom = HitRect::new(600.0, 730.0, 220.0, 34.0);
        let pop_above = SettingsWindow::compute_dropdown_popup_rect(trigger_bottom, 5, 1220.0, 790.0);
        assert!(pop_above.y + pop_above.h <= trigger_bottom.y);
        assert!(pop_above.y >= HEADER_H + 4.0);
    }

    #[test]
    fn clock_format_supports_mmm_and_zhou_e_tokens() {
        let st = windows::Win32::Foundation::SYSTEMTIME {
            wYear: 2026,
            wMonth: 11,
            wDayOfWeek: 6,
            wDay: 28,
            wHour: 14,
            wMinute: 5,
            wSecond: 9,
            wMilliseconds: 0,
        };
        let zh = format_clock_string("yyyy年M月d日 周E", &st, Lang::ZhCn);
        assert_eq!(zh, "2026年11月28日 周六");
        let en = format_clock_string("MMM d, ddd", &st, Lang::EnUs);
        assert_eq!(en, "Nov 28, Sat");
    }

    #[test]
    fn dock_preview_slots_never_exceed_tray_clip_at_900_or_1220() {
        for win_w in [569.0f32, 640.0f32, 900.0f32, 1220.0f32] {
            let center_w = (win_w - NAV_W - if win_w >= 1040.0 { INSPECTOR_W } else { 0.0 }).max(200.0);
            let w = (center_w - 56.0).min(720.0).max(300.0);
            let scales = vec![1.1, 1.35, 2.0, 1.35, 1.1, 1.0];
            let bounces = vec![0.0; 6];
            let tray_w = 132.0f32;
            let bar_x = 14.0f32;
            let bar_w = w - 28.0;
            let origin_x = bar_x + 76.0;
            let clip_right = (bar_x + bar_w - tray_w - 8.0).max(origin_x + 40.0).min(w - 4.0);
            let mut slots = compute_dock_slots(&scales, &bounces, 24.0, 8.0, origin_x, 60.0, 44.0, 0.0, true);
            SettingsWindow::constrain_preview_slots(&mut slots, origin_x.max(bar_x + 6.0), clip_right);
            for (i, sl) in slots.iter().enumerate() {
                let hit_w = (sl.hit_rect.right - sl.hit_rect.left).max(1) as f32;
                let hit_right = sl.hit_rect.left as f32 + hit_w;
                assert!(
                    hit_right <= clip_right,
                    "win_w={win_w} slot {i} hit_right {} exceeded clip_right {}",
                    hit_right,
                    clip_right
                );
                assert!(
                    (sl.hit_rect.left as f32) >= origin_x.max(bar_x + 6.0),
                    "win_w={win_w} slot {i} left {} below left_limit",
                    sl.hit_rect.left
                );
            }
        }
    }

    #[test]
    fn topology_tiny_screens_stacked_with_giant_screens_never_overlap() {
        let monitors = vec![
            MonitorDesc {
                handle: 1,
                bounds: RECT { left: 0, top: 0, right: 640, bottom: 480 },
                dpi: 96,
                is_primary: true,
                device_name: "T1".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 2,
                bounds: RECT { left: 0, top: 480, right: 640, bottom: 960 },
                dpi: 96,
                is_primary: false,
                device_name: "T2".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 3,
                bounds: RECT { left: 640, top: -3000, right: 4960, bottom: 4680 },
                dpi: 192,
                is_primary: false,
                device_name: "G1".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 4,
                bounds: RECT { left: 4960, top: -3000, right: 9280, bottom: 4680 },
                dpi: 192,
                is_primary: false,
                device_name: "G2".into(),
                refresh_hz: 60,
            },
        ];
        let area = (16.0f32, 50.0f32, 768.0f32, 152.0f32);
        let rects = SettingsWindow::compute_topology_monitor_rects(&monitors, area.0, area.1, area.2, area.3);
        let mut combined: Vec<(f32, f32, f32, f32)> = rects.clone();
        let ext_in: Vec<(usize, f32, f32, f32, f32, bool)> = rects
            .iter()
            .enumerate()
            .filter(|(_, &(_, _, rw, rh))| rw < 16.0 || rh < 16.0)
            .map(|(mi, &(rx, ry, rw, rh))| (mi, rx, ry, rw, rh, mi == 0))
            .collect();
        let (badges, badge_overflow) = SettingsWindow::compute_topology_external_badges(&ext_in, &rects, area);
        assert_eq!(badge_overflow, 0);
        for (_, bx, by, bw, bh, _) in badges {
            combined.push((bx, by, bw, bh));
        }
        for i in 0..combined.len() {
            for j in (i + 1)..combined.len() {
                let (ax, ay, aw, ah) = combined[i];
                let (bx, by, bw, bh) = combined[j];
                let overlap_x = ax < bx + bw && ax + aw > bx;
                let overlap_y = ay < by + bh && ay + ah > by;
                assert!(
                    !(overlap_x && overlap_y),
                    "combined[{i}]={:?} and combined[{j}]={:?} overlapped",
                    combined[i],
                    combined[j]
                );
            }
        }

        // Sandwiched tiny screens between two 7680x4320 monitors in a 760 DIP card
        let sandwiched = vec![
            MonitorDesc {
                handle: 1,
                bounds: RECT { left: 0, top: 0, right: 7680, bottom: 4320 },
                dpi: 192,
                is_primary: true,
                device_name: "L".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 2,
                bounds: RECT { left: 7680, top: 536, right: 8320, bottom: 1016 },
                dpi: 96,
                is_primary: false,
                device_name: "T1".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 3,
                bounds: RECT { left: 7680, top: 1016, right: 8320, bottom: 1496 },
                dpi: 96,
                is_primary: false,
                device_name: "T2".into(),
                refresh_hz: 60,
            },
            MonitorDesc {
                handle: 4,
                bounds: RECT { left: 8320, top: 0, right: 16000, bottom: 4320 },
                dpi: 192,
                is_primary: false,
                device_name: "R".into(),
                refresh_hz: 60,
            },
        ];
        let s_area = (16.0f32, 50.0f32, 728.0f32, 152.0f32);
        let s_rects = SettingsWindow::compute_topology_monitor_rects(&sandwiched, s_area.0, s_area.1, s_area.2, s_area.3);
        let s_ext: Vec<(usize, f32, f32, f32, f32, bool)> = s_rects
            .iter()
            .enumerate()
            .filter(|(_, &(_, _, rw, rh))| rw < 16.0 || rh < 16.0)
            .map(|(mi, &(rx, ry, rw, rh))| (mi, rx, ry, rw, rh, mi == 0))
            .collect();
        let (s_badges, s_overflow) = SettingsWindow::compute_topology_external_badges(&s_ext, &s_rects, s_area);
        assert_eq!(s_overflow, 0);
        let mut s_all = s_rects;
        for (_, bx, by, bw, bh, _) in s_badges {
            s_all.push((bx, by, bw, bh));
        }
        for i in 0..s_all.len() {
            for j in (i + 1)..s_all.len() {
                let (ax, ay, aw, ah) = s_all[i];
                let (bx, by, bw, bh) = s_all[j];
                let overlap_x = ax < bx + bw && ax + aw > bx;
                let overlap_y = ay < by + bh && ay + ah > by;
                assert!(
                    !(overlap_x && overlap_y),
                    "sandwiched[{i}]={:?} and sandwiched[{j}]={:?} overlapped",
                    s_all[i],
                    s_all[j]
                );
            }
        }
    }

    #[test]
    fn small_workarea_fit_never_exceeds_bounds() {
        let (fw, fh) = SettingsWindow::fit_size_in_work_px(640, 480, 2.25);
        assert!(fw <= 640 && fw > 0);
        assert!(fh <= 480 && fh > 0);
        let w_log = ((fw as f32) / 2.25).floor().max(1.0) as i32;
        let h_log = ((fh as f32) / 2.25).floor().max(1.0) as i32;
        assert!(w_log as f32 * 2.25 <= 640.0);
        assert!(h_log as f32 * 2.25 <= 480.0);
    }

    #[test]
    fn topology_external_badges_zero_overlap_on_23_monitor_stress() {
        let mut mons = vec![
            MonitorDesc { handle: 1, bounds: RECT { left: 0, top: 0, right: 7680, bottom: 4320 }, dpi: 192, is_primary: true, device_name: "L0".into(), refresh_hz: 60 },
            MonitorDesc { handle: 2, bounds: RECT { left: 0, top: 4320, right: 7680, bottom: 8640 }, dpi: 192, is_primary: false, device_name: "L1".into(), refresh_hz: 60 },
            MonitorDesc { handle: 3, bounds: RECT { left: 8960, top: 0, right: 16640, bottom: 4320 }, dpi: 192, is_primary: false, device_name: "R0".into(), refresh_hz: 60 },
            MonitorDesc { handle: 4, bounds: RECT { left: 8960, top: 4320, right: 16640, bottom: 8640 }, dpi: 192, is_primary: false, device_name: "R1".into(), refresh_hz: 60 },
        ];
        for i in 0..19 {
            let col = i % 2;
            let row = i / 2;
            let x = 7680 + col * 640;
            let y = row * 480;
            mons.push(MonitorDesc {
                handle: (5 + i) as isize,
                bounds: RECT { left: x, top: y, right: x + 640, bottom: y + 480 },
                dpi: 96,
                is_primary: false,
                device_name: format!("S{i}"),
                refresh_hz: 60,
            });
        }
        let area = (16.0f32, 50.0f32, 281.0f32, 152.0f32);
        let rects = SettingsWindow::compute_topology_monitor_rects(&mons, area.0, area.1, area.2, area.3);
        let ext: Vec<(usize, f32, f32, f32, f32, bool)> = rects
            .iter()
            .enumerate()
            .filter(|(_, &(_, _, rw, rh))| rw < 16.0 || rh < 16.0)
            .map(|(mi, &(rx, ry, rw, rh))| (mi, rx, ry, rw, rh, mi == 0))
            .collect();
        let (badges, overflow) = SettingsWindow::compute_topology_external_badges(&ext, &rects, area);
        assert_eq!(overflow, 0);
        assert_eq!(badges.len(), ext.len());
        let mut all = rects;
        for (_, bx, by, bw, bh, _) in badges {
            assert!(bx >= area.0 && bx + bw <= area.0 + area.2);
            assert!(by >= area.1 && by + bh <= area.1 + area.3);
            all.push((bx, by, bw, bh));
        }
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                let (ax, ay, aw, ah) = all[i];
                let (bx, by, bw, bh) = all[j];
                let overlap_x = ax < bx + bw && ax + aw > bx;
                let overlap_y = ay < by + bh && ay + ah > by;
                assert!(!(overlap_x && overlap_y), "stress[{i}]={:?} and stress[{j}]={:?} overlapped", all[i], all[j]);
            }
        }
    }

    #[test]
    fn compact_252x181_layout_keeps_usable_center_and_nav() {
        let nav_w = NavigationLayout::default().width(252.0, 0.0);
        assert!(nav_w <= 48.0 && nav_w >= 40.0);
        let center_w = (252.0 - nav_w).max(120.0);
        assert!(center_w >= 204.0);
        let (stage_x, stage_w) = SettingsWindow::compute_stage_geom(nav_w, center_w, true);
        assert!(stage_x >= nav_w);
        assert!(stage_w <= center_w);
        let r_min_x = 252.0f32 - 46.0 * 3.0;
        let hdr_drag_max_x = (r_min_x - 10.0).max(48.0f32.min(r_min_x));
        assert!(hdr_drag_max_x >= 48.0);
    }

    #[test]
    fn clip_hits_x_prevents_center_hitboxes_leaking_into_nav() {
        let mut hits = vec![
            HitItem {
                semantics: None,
                rect: HitRect::new(10.0, 60.0, 28.0, 26.0),
                act: SettingAct::Tab(SettingsTab::Material),
                is_slider: false,
            },
            HitItem {
                semantics: None,
                rect: HitRect::new(0.0, 60.0, 90.0, 50.0),
                act: SettingAct::Material(BackdropMaterial::Mica),
                is_slider: false,
            },
        ];
        SettingsWindow::clip_hits_x(&mut hits, 1, 48.0, 252.0);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].rect.contains(24.0, 70.0));
        assert!(!hits[1].rect.contains(24.0, 70.0));
        assert!(hits[1].rect.x >= 48.0);
        assert!((hits[1].rect.w - 42.0).abs() < 0.01);
    }

    #[test]
    fn topology_external_badges_56_monitor_zero_overlap_and_readable() {
        let mut mons = vec![
            MonitorDesc { handle: 1, bounds: RECT { left: 0, top: 0, right: 7680, bottom: 4320 }, dpi: 192, is_primary: true, device_name: "L0".into(), refresh_hz: 60 },
            MonitorDesc { handle: 2, bounds: RECT { left: 0, top: 4320, right: 7680, bottom: 8640 }, dpi: 192, is_primary: false, device_name: "L1".into(), refresh_hz: 60 },
            MonitorDesc { handle: 3, bounds: RECT { left: 9600, top: 0, right: 17280, bottom: 4320 }, dpi: 192, is_primary: false, device_name: "R0".into(), refresh_hz: 60 },
            MonitorDesc { handle: 4, bounds: RECT { left: 9600, top: 4320, right: 17280, bottom: 8640 }, dpi: 192, is_primary: false, device_name: "R1".into(), refresh_hz: 60 },
        ];
        for i in 0..52 {
            let col = i % 3;
            let row = i / 3;
            let x = 7680 + col * 640;
            let y = row * 480;
            mons.push(MonitorDesc {
                handle: (5 + i) as isize,
                bounds: RECT { left: x, top: y, right: x + 640, bottom: y + 480 },
                dpi: 96,
                is_primary: false,
                device_name: format!("M{i}"),
                refresh_hz: 60,
            });
        }
        let area = (16.0f32, 50.0f32, 281.0f32, 152.0f32);
        let rects = SettingsWindow::compute_topology_monitor_rects(&mons, area.0, area.1, area.2, area.3);
        let ext: Vec<(usize, f32, f32, f32, f32, bool)> = rects
            .iter()
            .enumerate()
            .filter(|(_, &(_, _, rw, rh))| rw < 16.0 || rh < 16.0)
            .map(|(mi, &(rx, ry, rw, rh))| (mi, rx, ry, rw, rh, mi == 0))
            .collect();
        let (badges, overflow) = SettingsWindow::compute_topology_external_badges(&ext, &rects, area);
        assert_eq!(badges.len() + overflow, ext.len());
        let mut all = rects;
        for (_, bx, by, bw, bh, _) in badges {
            assert!((bw - 16.0).abs() < 0.01 && (bh - 14.0).abs() < 0.01);
            assert!(bx >= area.0 && bx + bw <= area.0 + area.2);
            assert!(by >= area.1 && by + bh <= area.1 + area.3);
            all.push((bx, by, bw, bh));
        }
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                let (ax, ay, aw, ah) = all[i];
                let (bx, by, bw, bh) = all[j];
                let overlap_x = ax < bx + bw && ax + aw > bx;
                let overlap_y = ay < by + bh && ay + ah > by;
                assert!(!(overlap_x && overlap_y), "stress56[{i}]={:?} and stress56[{j}]={:?} overlapped", all[i], all[j]);
            }
        }
    }

    #[test]
    fn compact_252x181_close_confirm_never_overlaps_nav_or_buttons() {
        let assert_layout = |center_x: f32, wf: f32, hf: f32, save_w: f32, discard_w: f32, cancel_w: f32, prompt_h_need: f32| {
            let cl = SettingsWindow::compute_close_confirm_layout(
                center_x, wf, hf, save_w, discard_w, cancel_w, 280.0, prompt_h_need,
            );
            assert!(cl.card.x >= center_x, "card left {} < center_x {center_x}", cl.card.x);
            assert!(
                cl.card.x + cl.card.w <= wf + 0.01,
                "card right {} > wf {wf}",
                cl.card.x + cl.card.w
            );
            assert!(cl.card.y >= HEADER_H, "card top {} < HEADER_H", cl.card.y);
            assert!(
                cl.card.y + cl.card.h <= hf + 0.01,
                "card bottom {} > hf {hf}",
                cl.card.y + cl.card.h
            );
            assert!(
                cl.prompt_rect.h >= prompt_h_need,
                "prompt_rect.h {} < required {}",
                cl.prompt_rect.h,
                prompt_h_need
            );
            assert!(
                cl.prompt_rect.y + cl.prompt_rect.h <= cl.r_save_cls.y + 0.01 || cl.prompt_rect.x + cl.prompt_rect.w <= cl.r_save_cls.x + 0.01,
                "prompt {:?} overlapped button {:?}",
                cl.prompt_rect,
                cl.r_save_cls
            );

            let btns = [cl.r_save_cls, cl.r_discard, cl.r_cancel];
            for (i, b) in btns.iter().enumerate() {
                assert!(b.w > 0.0 && b.h > 0.0);
                assert!(
                    b.x >= cl.card.x && b.x + b.w <= cl.card.x + cl.card.w + 0.01,
                    "btn[{i}] {:?} escaped card {:?}",
                    b,
                    cl.card
                );
                assert!(
                    b.y >= cl.card.y && b.y + b.h <= cl.card.y + cl.card.h + 0.01,
                    "btn[{i}] {:?} vertically escaped card {:?}",
                    b,
                    cl.card
                );
                assert!(
                    b.x >= center_x && !b.contains(24.0, 150.0),
                    "btn[{i}] {:?} overlapped nav rail at (24, 150)",
                    b
                );
            }
            for i in 0..btns.len() {
                for j in (i + 1)..btns.len() {
                    let a = btns[i];
                    let b = btns[j];
                    let ox = a.x < b.x + b.w && a.x + a.w > b.x;
                    let oy = a.y < b.y + b.h && a.y + a.h > b.y;
                    assert!(!(ox && oy), "btn[{i}] {a:?} overlapped btn[{j}] {b:?}");
                }
            }
        };

        // Compact 252x181 DIP (EN + ZH maximum widths & DirectWrite measured wrapped heights)
        assert_layout(48.0, 252.0, 181.0, 136.0, 130.0, 90.0, 45.72);
        assert_layout(48.0, 252.0, 181.0, 96.0, 92.0, 60.0, 30.48);
        // Compact 640x480 & desktop 1220x790
        assert_layout(232.0, 640.0, 480.0, 136.0, 130.0, 90.0, 30.48);
        assert_layout(232.0, 1220.0, 790.0, 136.0, 130.0, 90.0, 16.0);
    }

    #[test]
    fn nav_width_respects_manual_collapse_and_compact_breakpoints() {
        let layout = NavigationLayout::default();
        assert_eq!(layout.width(252.0, 0.0), 48.0);
        assert_eq!(layout.width(499.0, 0.0), 48.0);
        assert_eq!(layout.width(500.0, 0.0), 184.0);
        assert_eq!(layout.width(1220.0 / 2.0, 0.0), 184.0);
        assert_eq!(layout.width(1220.0, 0.0), NAV_W);

        let collapsed = NavigationLayout { collapsed: true, ..layout };
        assert_eq!(collapsed.width(610.0, 0.0), NAV_COLLAPSED_W);
        assert_eq!(collapsed.width(1220.0, 0.0), NAV_COLLAPSED_W);
    }

    #[test]
    fn navigation_viewport_reaches_window_bottom_in_both_modes() {
        assert_eq!(SettingsWindow::navigation_viewport(181.0, true), (88.0, 179.0));
        assert_eq!(SettingsWindow::navigation_viewport(181.0, false), (94.0, 179.0));
        assert_eq!(SettingsWindow::navigation_viewport(900.0, false), (94.0, 898.0));
    }

    #[test]
    fn navigation_drag_can_collapse_and_expand_without_losing_the_last_open_width() {
        let layout = NavigationLayout { preferred_width: Some(265.0), collapsed: false };
        let resize = NavigationResize { original: layout, pointer_x: 268.0, divider_x: 265.0 };
        assert_eq!(resize.layout_at(266.0, 610.0, 0.0), layout);
        let collapsed = resize.layout_at(102.0, 610.0, 0.0);
        assert!(collapsed.collapsed);
        assert_eq!(collapsed.preferred_width, Some(265.0));
        assert_eq!(NavigationLayout { collapsed: false, ..collapsed }.width(610.0, 0.0), 265.0);

        let reopen = NavigationResize { original: collapsed, pointer_x: 52.0, divider_x: 52.0 };
        assert_eq!(reopen.layout_at(94.0, 610.0, 0.0), collapsed);
        let expanded = reopen.layout_at(280.0, 610.0, 0.0);
        assert!(!expanded.collapsed);
        assert_eq!(expanded.width(610.0, 0.0), 280.0);
    }

    #[test]
    fn navigation_width_recovers_after_a_narrow_viewport_or_active_inspector() {
        let layout = NavigationLayout { preferred_width: Some(374.0), collapsed: false };
        assert_eq!(layout.width(610.0, 0.0), 310.0);
        assert_eq!(layout.width(1000.0, 352.0), 348.0);
        assert_eq!(layout.width(252.0, 0.0), 48.0);
        assert_eq!(layout.width(1920.0, 420.0), 374.0);
        let resize = NavigationResize { original: layout, pointer_x: 310.0, divider_x: 310.0 };
        assert_eq!(resize.layout_at(347.0, 610.0, 0.0), layout);
    }

    #[test]
    fn inspector_width_and_hero_stage_height_scale_cleanly() {
        assert_eq!(SettingsWindow::compute_inspector_w(999.0, true), 0.0);
        assert_eq!(SettingsWindow::compute_inspector_w(1000.0, true), 312.0);
        assert_eq!(SettingsWindow::compute_inspector_w(1220.0, true), INSPECTOR_W);
        let insp_1920 = SettingsWindow::compute_inspector_w(1920.0, true);
        assert!((368.0..=420.0).contains(&insp_1920));
        assert_eq!(SettingsWindow::compute_inspector_w(1600.0, false), 0.0);

        let h_compact = SettingsWindow::compute_hero_stage_h(200.0, 181.0);
        let h_mid = SettingsWindow::compute_hero_stage_h(520.0, 720.0);
        let h_4k = SettingsWindow::compute_hero_stage_h(1080.0, 1440.0);
        assert!((168.0..=480.0).contains(&h_compact));
        assert!((184.0..=480.0).contains(&h_mid));
        assert!(h_4k <= 480.0);
        assert!(h_4k > h_mid);
    }

    #[test]
    fn fullscreen_1920x1080_layout_expands_preview_and_cards_cleanly() {
        let nav_w = NavigationLayout::default().width(1920.0, 0.0);
        let insp_w = SettingsWindow::compute_inspector_w(1920.0, true);
        let center_w_preview = 1920.0 - nav_w - insp_w;
        let (_sx_p, sw_p) = SettingsWindow::compute_stage_geom(nav_w, center_w_preview, true);
        assert!(sw_p >= 1000.0 && sw_p <= 1080.0);

        let center_w_full = 1920.0 - nav_w;
        let (_sx_f, sw_f) = SettingsWindow::compute_stage_geom(nav_w, center_w_full, false);
        assert!((sw_f - 940.0).abs() < 0.01);
    }

    #[test]
    fn hotkey_subrow_layout_adapts_cleanly_without_overlap() {
        // Fullscreen / desktop wide card (940 DIP): inline on the right of the divider row
        let (cx_w, cy_w, sh_w, wrapped_w) =
            SettingsWindow::compute_hotkey_subrow_layout(200.0, 300.0, 940.0, 96.0, 260.0);
        assert!(!wrapped_w);
        assert_eq!(sh_w, 46.0);
        assert!((cy_w - 310.0).abs() < 0.01);
        assert!(cx_w >= 200.0 + 48.0 + 96.0 + 16.0);
        assert!((cx_w + 260.0 - (200.0 + 940.0 - 16.0)).abs() < 0.01);

        // Medium card (520 DIP) with wider dual controls: cleanly wraps instead of colliding
        let (cx_m, cy_m, sh_m, wrapped_m) =
            SettingsWindow::compute_hotkey_subrow_layout(100.0, 300.0, 520.0, 120.0, 340.0);
        assert!(wrapped_m);
        assert_eq!(sh_m, 72.0);
        assert!((cx_m - 148.0).abs() < 0.01);
        assert!((cy_m - 334.0).abs() < 0.01);

        // Compact narrow card (340 DIP): wraps cleanly below the sub-row label
        let (cx_n, cy_n, sh_n, wrapped_n) =
            SettingsWindow::compute_hotkey_subrow_layout(50.0, 200.0, 340.0, 84.0, 120.0);
        assert!(wrapped_n);
        assert_eq!(sh_n, 72.0);
        assert!((cx_n - 98.0).abs() < 0.01);
        assert!((cy_n - 234.0).abs() < 0.01);
    }

    #[test]
    fn adaptive_grid_cols_and_seg_rows_prevent_crushing() {
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(700.0, 148.0, 3, 8.0), 3);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(340.0, 148.0, 3, 8.0), 2);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(200.0, 148.0, 3, 8.0), 1);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(700.0, 96.0, 5, 8.0), 5);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(320.0, 96.0, 5, 8.0), 3);
        assert_eq!(SettingsWindow::compute_adaptive_grid_cols(210.0, 96.0, 5, 8.0), 2);

        assert_eq!(SettingsWindow::compute_responsive_seg_rows(4, 340.0, 400.0), 1);
        assert_eq!(SettingsWindow::compute_responsive_seg_rows(4, 340.0, 260.0), 2);
        assert_eq!(SettingsWindow::compute_responsive_seg_rows(2, 180.0, 160.0), 1);
    }

    #[test]
    fn icon_align_segmented_options_follow_left_center_right_order() {
        for lang in [Lang::ZhCn, Lang::EnUs] {
            let s = strings(lang);
            let opts = SettingsWindow::icon_align_options(s, IconAlign::Center);
            assert_eq!(opts[0].0, s.align_left);
            assert!(!opts[0].1);
            assert_eq!(opts[0].2, SettingAct::IconAlign(IconAlign::Left));
            assert_eq!(opts[1].0, s.align_center);
            assert!(opts[1].1);
            assert_eq!(opts[1].2, SettingAct::IconAlign(IconAlign::Center));
            assert_eq!(opts[2].0, s.align_right);
            assert!(!opts[2].1);
            assert_eq!(opts[2].2, SettingAct::IconAlign(IconAlign::Right));
        }
    }

    #[test]
    fn edge_hotzone_ruler_ticks_align_with_vertical_band_for_both_edges() {
        let box_y = 100.0f32;
        let box_h = 60.0f32;

        // Bottom edge: 0 px is at bottom edge (box_y + box_h), growing upward as px increases.
        let y0 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 0.0, false);
        let y4 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 4.0, false);
        let y8 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 8.0, false);
        let y12 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 12.0, false);
        assert!((y0 - (box_y + box_h)).abs() < 1e-4);
        assert!(y0 > y4 && y4 > y8 && y8 > y12);
        assert!((y12 - box_y).abs() < 1e-4);

        for px in 1..=12 {
            let (band_top, band_h, active_y) =
                SettingsWindow::edge_hotzone_band_layout(box_y, box_h, px, false);
            let tick_y = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, px as f32, false);
            assert!((active_y - tick_y).abs() < 1e-4);
            assert!((band_top - active_y).abs() < 1e-4);
            assert!(((band_top + band_h) - (box_y + box_h)).abs() < 1e-4);
            assert!(band_top >= box_y - 1e-4 && band_top + band_h <= box_y + box_h + 1e-4);
        }

        // Top edge: 0 px is at top edge (box_y), growing downward as px increases.
        let ty0 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 0.0, true);
        let ty4 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 4.0, true);
        let ty8 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 8.0, true);
        let ty12 = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, 12.0, true);
        assert!((ty0 - box_y).abs() < 1e-4);
        assert!(ty0 < ty4 && ty4 < ty8 && ty8 < ty12);
        assert!((ty12 - (box_y + box_h)).abs() < 1e-4);

        for px in 1..=12 {
            let (band_top, band_h, active_y) =
                SettingsWindow::edge_hotzone_band_layout(box_y, box_h, px, true);
            let tick_y = SettingsWindow::edge_hotzone_ruler_y(box_y, box_h, px as f32, true);
            assert!((active_y - tick_y).abs() < 1e-4);
            assert!((band_top - box_y).abs() < 1e-4);
            assert!(((band_top + band_h) - active_y).abs() < 1e-4);
            assert!(band_top >= box_y - 1e-4 && band_top + band_h <= box_y + box_h + 1e-4);
        }
    }

    #[test]
    fn settings_search_matches_zh_en_and_pinyin_initials() {
        assert!(SettingsWindow::search_settings_entries("", Lang::ZhCn).is_empty());
        assert!(SettingsWindow::search_settings_entries("   ", Lang::EnUs).is_empty());

        // Chinese query for middle-click
        let res_zj_zh = SettingsWindow::search_settings_entries("中键", Lang::ZhCn);
        assert!(!res_zj_zh.is_empty());
        assert_eq!(SETTINGS_SEARCH_INDEX[res_zj_zh[0]].tab, SettingsTab::Interaction);
        assert!(SETTINGS_SEARCH_INDEX[res_zj_zh[0]].title_zh.contains("中键"));
        assert!(SETTINGS_SEARCH_INDEX[res_zj_zh[0]].scroll_bottom);

        let hover_delay = SettingsWindow::search_settings_entries("悬停延迟", Lang::ZhCn);
        let entry = &SETTINGS_SEARCH_INDEX[hover_delay[0]];
        assert_eq!(entry.tab, SettingsTab::Interaction);
        assert!(entry.title_zh.contains("悬停延迟"));
        assert!(!entry.scroll_bottom);

        // English query
        let res_en = SettingsWindow::search_settings_entries("middle", Lang::EnUs);
        assert!(!res_en.is_empty());
        assert_eq!(SETTINGS_SEARCH_INDEX[res_en[0]].tab, SettingsTab::Interaction);

        // Simplified tab name queries
        let res_dh = SettingsWindow::search_settings_entries("动画", Lang::ZhCn);
        assert!(res_dh.iter().any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::Taskbar));
        let res_cg = SettingsWindow::search_settings_entries("常规", Lang::ZhCn);
        assert!(res_cg.iter().any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::System));

        // Pinyin initials: "zj" / "sbzj" -> Middle-Click, "tmd" -> Opacity, "zdyc" -> AutoHide
        let res_zj_py = SettingsWindow::search_settings_entries("sbzj", Lang::ZhCn);
        assert!(!res_zj_py.is_empty());
        assert!(
            res_zj_py
                .iter()
                .any(|&i| SETTINGS_SEARCH_INDEX[i].title_zh.contains("中键"))
        );

        let res_tmd = SettingsWindow::search_settings_entries("tmd", Lang::ZhCn);
        assert!(!res_tmd.is_empty());
        assert!(
            res_tmd
                .iter()
                .any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::Material
                    && SETTINGS_SEARCH_INDEX[i].title_zh.contains("透明度"))
        );

        let res_zdyc = SettingsWindow::search_settings_entries("zdyc", Lang::ZhCn);
        assert!(!res_zdyc.is_empty());
        assert!(
            res_zdyc
                .iter()
                .any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::AutoHide)
        );
    }

    #[test]
    fn settings_drag_reorder_drop_index_and_slot_shift_work() {
        // Row pitch = 64.0, top = 100.0, count = 4
        assert_eq!(SettingsWindow::compute_reorder_drop_index(50.0, 100.0, 64.0, 4), 0);
        assert_eq!(SettingsWindow::compute_reorder_drop_index(120.0, 100.0, 64.0, 4), 0);
        assert_eq!(SettingsWindow::compute_reorder_drop_index(165.0, 100.0, 64.0, 4), 1);
        assert_eq!(SettingsWindow::compute_reorder_drop_index(290.0, 100.0, 64.0, 4), 2);
        assert_eq!(SettingsWindow::compute_reorder_drop_index(600.0, 100.0, 64.0, 4), 3);

        // Dragging index 0 down to target 2 shifts 1->0, 2->1, keeps 3->3
        assert_eq!(SettingsWindow::reorder_visual_slot(1, 0, 2), 0);
        assert_eq!(SettingsWindow::reorder_visual_slot(2, 0, 2), 1);
        assert_eq!(SettingsWindow::reorder_visual_slot(3, 0, 2), 3);

        // Dragging index 3 up to target 1 shifts 1->2, 2->3, keeps 0->0
        assert_eq!(SettingsWindow::reorder_visual_slot(0, 3, 1), 0);
        assert_eq!(SettingsWindow::reorder_visual_slot(1, 3, 1), 2);
        assert_eq!(SettingsWindow::reorder_visual_slot(2, 3, 1), 3);
    }

    #[test]
    fn flyout_independent_material_search_and_modified_tracking_work() {
        let zh = SettingsWindow::search_settings_entries("浮层", Lang::ZhCn);
        assert!(
            zh.iter().any(|&i| SETTINGS_SEARCH_INDEX[i].tab == SettingsTab::Material
                && SETTINGS_SEARCH_INDEX[i].title_zh.contains("浮层")),
            "search index should expose independent flyout material in Material tab"
        );

        let def = Config::default();
        let mut modified = def.clone();
        assert!(!SettingsWindow::is_tab_modified(SettingsTab::Material, &modified, &def));
        modified.flyout_material_independent = true;
        assert!(SettingsWindow::is_tab_modified(SettingsTab::Material, &modified, &def));

        let mut task_mod = def.clone();
        assert!(!SettingsWindow::is_tab_modified(SettingsTab::Taskbar, &task_mod, &def));
        task_mod.tray_notification_effect = TrayNotificationEffect::Bounce;
        assert!(SettingsWindow::is_tab_modified(SettingsTab::Taskbar, &task_mod, &def));

        let mut sec_zoom_mod = def.clone();
        assert!(!SettingsWindow::is_tab_modified(SettingsTab::MultiMonitor, &sec_zoom_mod, &def));
        sec_zoom_mod.secondary_magnification_enabled = false;
        assert!(SettingsWindow::is_tab_modified(SettingsTab::Taskbar, &sec_zoom_mod, &def));
        assert!(SettingsWindow::is_tab_modified(SettingsTab::MultiMonitor, &sec_zoom_mod, &def));
    }

    #[test]
    fn ui_anim_state_settles_first_paint_and_transitions_controls() {
        let mut anim = UiAnimState::default();
        let tog_key = UiAnimState::hash_key(&("card_tog", "demo"));

        // First sight settles immediately without spurious animation
        assert_eq!(anim.toggle_progress(tog_key, false, true), 0.0);
        assert_eq!(anim.combo_open_progress(ComboId::Material, false, true), 0.0);
        assert!(!anim.is_animating());

        // Flipping state targets smoothly interpolates when animations enabled
        let p0 = anim.toggle_progress(tog_key, true, true);
        let c0 = anim.combo_open_progress(ComboId::Material, true, true);
        assert!((p0 - 0.0).abs() < 1e-5);
        assert!((c0 - 0.0).abs() < 1e-5);
        assert!(anim.is_animating());

        assert!(anim.step(0.016, true));
        let p1 = anim.toggle_progress(tog_key, true, true);
        let c1 = anim.combo_open_progress(ComboId::Material, true, true);
        assert!(p1 > 0.0 && p1 < 1.0);
        assert!(c1 > 0.0 && c1 < 1.0);

        for _ in 0..120 {
            anim.step(0.016, true);
        }
        assert!((anim.toggle_progress(tog_key, true, true) - 1.0).abs() < 0.002);
        assert!((anim.combo_open_progress(ComboId::Material, true, true) - 1.0).abs() < 0.002);

        // Closing combo clears closing_combo after fade/collapse settles
        anim.closing_combo = Some(OpenComboMenu {
            id: ComboId::Material,
            trigger_rect: HitRect::new(10.0, 10.0, 120.0, 32.0),
            options: Vec::new(),
        });
        anim.combo_popup_open.snap(1.0);
        anim.combo_popup_open.set_target(0.0);
        for _ in 0..120 {
            anim.step(0.016, true);
        }
        assert!(anim.closing_combo.is_none());

        // Nav width & indicator transitions
        anim.nav_width.snap(NAV_W);
        anim.nav_width_inited = true;
        anim.nav_width.set_target(NAV_COLLAPSED_W);
        anim.nav_indicator_y.snap(120.0);
        anim.nav_indicator_h.snap(16.0);
        anim.nav_indicator_inited = true;
        anim.nav_indicator_y.set_target(240.0);
        assert!(anim.is_animating());
        assert!(anim.step(0.016, true));
        assert!(anim.nav_width.value < NAV_W && anim.nav_width.value > NAV_COLLAPSED_W);
        assert!(anim.nav_indicator_y.value > 120.0 && anim.nav_indicator_y.value < 240.0);

        // Reduced motion snaps immediately and leaves nothing animating after sync
        assert_eq!(anim.toggle_progress(tog_key, false, false), 0.0);
        let _ = anim.step(0.016, false);
        assert!(!anim.is_animating());
        assert!(!anim.step(0.016, false));
    }
}
