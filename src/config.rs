use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguagePref {
    Auto,
    ZhCn,
    EnUs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsLayoutDensity {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarStyle {
    Windows11,
    FloatingDock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarEdge {
    Bottom,
    Top,
    Left,
    Right,
}

impl BarEdge {
    #[inline]
    pub const fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconAlign {
    Center,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiMonitorMode {
    AllMonitors,
    PrimaryOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowScope {
    AllBars,
    MainAllSecondaryOwn,
    OwnMonitor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentScope {
    All,
    PrimaryOnly,
    SecondaryOnly,
    Hidden,
}

impl ComponentScope {
    pub fn visible_on(self, is_primary: bool) -> bool {
        match self {
            ComponentScope::All => true,
            ComponentScope::PrimaryOnly => is_primary,
            ComponentScope::SecondaryOnly => !is_primary,
            ComponentScope::Hidden => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarOverflowMode {
    OverflowMenu,
    CompactThenOverflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SysMonitorLayout {
    #[serde(alias = "two_row")]
    Labels,
    Curves,
    #[serde(alias = "single_line")]
    Capsules,
    #[serde(alias = "minimal")]
    Figures,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SysMonitorMetric {
    Cpu,
    CpuPower,
    CpuTemp,
    CpuClock,
    Gpu,
    GpuPower,
    GpuTemp,
    GpuVram,
    GpuClock,
    GpuFan,
    Memory,
    MemoryUsed,
    Disk,
    DiskActive,
    Network,
    Battery,
    Uptime,
}

impl SysMonitorMetric {
    pub const ALL: &'static [Self] = &[
        Self::Cpu,
        Self::CpuPower,
        Self::CpuTemp,
        Self::CpuClock,
        Self::Gpu,
        Self::GpuPower,
        Self::GpuTemp,
        Self::GpuVram,
        Self::GpuClock,
        Self::GpuFan,
        Self::Memory,
        Self::MemoryUsed,
        Self::Disk,
        Self::DiskActive,
        Self::Network,
        Self::Battery,
        Self::Uptime,
    ];
}

pub fn default_sys_monitor_metrics() -> Vec<SysMonitorMetric> {
    vec![
        SysMonitorMetric::Cpu,
        SysMonitorMetric::CpuPower,
        SysMonitorMetric::Gpu,
        SysMonitorMetric::GpuPower,
        SysMonitorMetric::Network,
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackdropMaterial {
    LiquidGlass,
    Acrylic,
    Mica,
    MicaAlt,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockAnimPreset {
    MacOsWave,
    SnappySpring,
    FluentSmooth,
}

impl DockAnimPreset {
    pub fn default_params(self) -> (f32, f32) {
        match self {
            DockAnimPreset::MacOsWave => (0.21, 0.04),
            DockAnimPreset::SnappySpring => (0.16, 0.22),
            DockAnimPreset::FluentSmooth => (0.27, 0.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationIconEffect {
    Bounce,
    #[serde(alias = "highlight")]
    Flash,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarAlertStyle {
    #[default]
    Glow,
    SoftPlate,
    Badge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayNotificationEffect {
    #[default]
    Breathe,
    NativeBlink,
    Bounce,
    Flash,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowAnimStyle {
    #[serde(alias = "fluent_fade")]
    Native,
    DockScale,
    MacGenie,
    MacSuck,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrayOverflowLayout {
    #[default]
    FixedColumns,
    FixedRows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StartMenuLayout {
    Compact,
    #[default]
    Standard,
    Spacious,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifBadgeStyle {
    #[default]
    Count,
    Dot,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CalendarPanelLayout {
    Compact,
    #[default]
    Standard,
    Expanded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SolidColorPreset {
    Slate,
    Charcoal,
    Midnight,
    Pearl,
    Mist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GlassTintPreset {
    #[default]
    Auto,
    White,
    WarmWhite,
    CoolBlue,
    Rose,
    Mint,
    Graphite,
}

impl GlassTintPreset {
    /// Returns Atrium's curated tint RGB when a manual glass tint swatch is selected.
    pub fn rgb(self) -> Option<(u8, u8, u8)> {
        match self {
            GlassTintPreset::Auto => None,
            GlassTintPreset::White => Some((255, 255, 255)),
            GlassTintPreset::WarmWhite => Some((255, 230, 200)),
            GlassTintPreset::CoolBlue => Some((211, 230, 255)),
            GlassTintPreset::Rose => Some((255, 208, 220)),
            GlassTintPreset::Mint => Some((204, 244, 224)),
            GlassTintPreset::Graphite => Some((46, 49, 56)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartShortcut {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickTileKind {
    Wifi,
    Bluetooth,
    Airplane,
    PowerMode,
    NightLight,
    Projection,
    Accessibility,
    NearbyShare,
    MobileHotspot,
    Dnd,
    Screenshot,
    Sleep,
}

impl QuickTileKind {
    pub const ALL_NATIVE: &'static [QuickTileKind] = &[
        QuickTileKind::Wifi,
        QuickTileKind::Bluetooth,
        QuickTileKind::Airplane,
        QuickTileKind::PowerMode,
        QuickTileKind::NightLight,
        QuickTileKind::Projection,
        QuickTileKind::Accessibility,
        QuickTileKind::NearbyShare,
        QuickTileKind::MobileHotspot,
        QuickTileKind::Dnd,
        QuickTileKind::Screenshot,
        QuickTileKind::Sleep,
    ];

    pub fn default_win11() -> Vec<QuickTileKind> {
        vec![
            QuickTileKind::Wifi,
            QuickTileKind::Bluetooth,
            QuickTileKind::Airplane,
            QuickTileKind::PowerMode,
            QuickTileKind::NightLight,
            QuickTileKind::Projection,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u16,
}

impl HotkeyBinding {
    pub fn display(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push("Win".to_string());
        }
        let key_name = match self.vk {
            0x20 => "Space".to_string(),
            0x09 => "Tab".to_string(),
            0x0D => "Enter".to_string(),
            0x30..=0x39 | 0x41..=0x5A => ((self.vk as u8) as char).to_string(),
            0x70..=0x7B => format!("F{}", self.vk - 0x6F),
            v => format!("0x{v:02X}"),
        };
        parts.push(key_name);
        parts.join(" + ")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    /// `default()` / `disabled()` keep all global hotkeys OFF for partial TOML deserialization,
    /// preview mode, and Clear All; `Config::default()` uses `native_replacement()`.
    pub intercept_win_a: bool,
    pub intercept_win_n: bool,
    pub intercept_win_space: bool,
    pub intercept_win_key: bool,
    pub intercept_win_s: bool,
    pub intercept_win_tab: bool,
    pub emergency_restore_hotkey: bool,
    pub launcher_hotkey: Option<HotkeyBinding>,
    pub qs_hotkey: Option<HotkeyBinding>,
}

impl HotkeyConfig {
    pub fn disabled() -> Self {
        Self::default()
    }

    pub fn native_replacement() -> Self {
        Self {
            intercept_win_a: true,
            intercept_win_n: true,
            intercept_win_space: true,
            intercept_win_key: true,
            intercept_win_s: true,
            intercept_win_tab: true,
            emergency_restore_hotkey: true,
            launcher_hotkey: None,
            qs_hotkey: None,
        }
    }

    pub fn any_active(&self) -> bool {
        self.intercept_win_a
            || self.intercept_win_n
            || self.intercept_win_space
            || self.intercept_win_key
            || self.intercept_win_s
            || self.intercept_win_tab
            || self.emergency_restore_hotkey
            || self.launcher_hotkey.is_some()
            || self.qs_hotkey.is_some()
    }

    pub fn recommended() -> Self {
        Self {
            launcher_hotkey: Some(HotkeyBinding {
                ctrl: false,
                alt: true,
                shift: false,
                win: false,
                vk: 0x20, // Alt + Space
            }),
            ..Self::native_replacement()
        }
    }
}

/// First-run Windows native taskbar preferences read from HKCU.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeTaskbarPrefs {
    pub icon_align: Option<IconAlign>,
    pub show_bar_search: Option<bool>,
    pub show_bar_task_view: Option<bool>,
    pub multi_monitor_mode: Option<MultiMonitorMode>,
    pub window_scope: Option<WindowScope>,
    pub auto_hide: Option<bool>,
    pub bar_edge: Option<BarEdge>,
}

impl NativeTaskbarPrefs {
    /// Parses raw HKCU values (`TaskbarAl`, `SearchboxTaskbarMode`, `ShowTaskViewButton`,
    /// `MMTaskbarEnabled`, `MMTaskbarMode`, `StuckRects3/Settings`).
    pub fn from_raw(
        taskbar_al: Option<u32>,
        searchbox_mode: Option<u32>,
        show_task_view: Option<u32>,
        mm_enabled: Option<u32>,
        mm_mode: Option<u32>,
        stuck_rects3_settings: Option<&[u8]>,
    ) -> Self {
        let icon_align = match taskbar_al {
            Some(0) => Some(IconAlign::Left),
            Some(1) => Some(IconAlign::Center),
            _ => None,
        };
        let show_bar_search = searchbox_mode.map(|v| v != 0);
        let show_bar_task_view = show_task_view.map(|v| v != 0);
        let multi_monitor_mode = mm_enabled.map(|v| {
            if v == 0 {
                MultiMonitorMode::PrimaryOnly
            } else {
                MultiMonitorMode::AllMonitors
            }
        });
        let window_scope = match mm_mode {
            Some(0) => Some(WindowScope::AllBars),
            Some(1) => Some(WindowScope::MainAllSecondaryOwn),
            Some(2) => Some(WindowScope::OwnMonitor),
            _ => None,
        };
        let (auto_hide, bar_edge) = match stuck_rects3_settings {
            Some(bytes) if bytes.len() >= 13 => {
                let auto_hide = Some((bytes[8] & 0x01) != 0);
                let bar_edge = match bytes[12] {
                    0 => Some(BarEdge::Left),
                    1 => Some(BarEdge::Top),
                    2 => Some(BarEdge::Right),
                    3 => Some(BarEdge::Bottom),
                    _ => None,
                };
                (auto_hide, bar_edge)
            }
            _ => (None, None),
        };
        Self {
            icon_align,
            show_bar_search,
            show_bar_task_view,
            multi_monitor_mode,
            window_scope,
            auto_hide,
            bar_edge,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CalendarMonthMode {
    #[default]
    FullWeek,
    MonthOnly,
    AlignDayOne,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpdateRoute {
    #[default]
    Auto,
    Direct,
    ProxyOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MiddleClickAction {
    #[default]
    LaunchNew,
    CloseWindow,
    MinimizeOrRestore,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MultiWindowClickAction {
    #[default]
    SmartToggle,
    ShowThumbnails,
    CycleWindows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifTakeoverMode {
    #[default]
    Auto,
    FocusAssist,
    WindowHide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifBannerPreset {
    #[default]
    FluentGlass,
    DynamicIsland,
    CompactPill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifBannerPosition {
    #[default]
    TopRight,
    TopCenter,
    TopLeft,
    BottomRight,
    BottomLeft,
    FollowTaskbar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifBannerScreen {
    #[default]
    Primary,
    Cursor,
    FollowTaskbar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifBannerMaterial {
    #[default]
    FollowFlyout,
    FollowTaskbar,
    LiquidGlass,
    Acrylic,
    SmokedCrystal,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifSoundPreset {
    #[default]
    SoftChime,
    WaterDrop,
    Crystal,
    Pebble,
    Marimba,
    DoubleBell,
    NatureBirds,
    AnimalRainforest,
    AnimalSavanna,
    AnimalAustralia,
    AnimalArctic,
    SystemDefault,
    Custom,
}

impl NotifSoundPreset {
    #[allow(dead_code)]
    pub const ALL_BUILT_IN: &'static [Self] = &[
        Self::SoftChime,
        Self::WaterDrop,
        Self::Crystal,
        Self::Pebble,
        Self::Marimba,
        Self::DoubleBell,
        Self::NatureBirds,
        Self::AnimalRainforest,
        Self::AnimalSavanna,
        Self::AnimalAustralia,
        Self::AnimalArctic,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifBannerColorMode {
    #[default]
    FollowSystem,
    DynamicIcon,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifFullscreenBehavior {
    #[default]
    Suppress,
    RedirectToOtherScreen,
    CompactPill,
    ShowNormal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotifBannerMotion {
    #[default]
    FollowTaskbar,
    Jelly,
    Smooth,
    Snappy,
    Reduced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoHideMode {
    #[default]
    Never,
    Always,
    DodgeWindows,
    DodgeMaximized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaximizedBarStyle {
    #[default]
    Keep,
    EnhanceBackdrop,
    SnapToEdge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteCompatMode {
    #[default]
    Auto,
    Always,
    Off,
}

fn default_true() -> bool {
    true
}

fn default_notif_banner_margin() -> i32 {
    16
}

fn default_notif_banner_width() -> i32 {
    384
}

fn default_notif_banner_radius() -> f32 {
    18.0
}

fn default_notif_banner_custom_bg_rgb() -> [u8; 3] {
    [22, 24, 30]
}

fn default_notif_banner_custom_accent_rgb() -> [u8; 3] {
    [96, 165, 250]
}

fn default_notif_banner_custom_text_rgb() -> [u8; 3] {
    [245, 247, 250]
}

fn default_notif_banner_opacity() -> f32 {
    0.86
}

fn default_notif_banner_duration_ms() -> u32 {
    5000
}

fn default_notif_banner_otp_duration_ms() -> u32 {
    8000
}

fn default_notif_banner_max_visible() -> u8 {
    3
}

fn default_sys_monitor_high_threshold() -> u8 {
    80
}

fn default_update_proxy() -> String {
    "https://gh-proxy.com/".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppOrderMove {
    pub key: String,
    pub anchor: String,
    pub fallback_anchor: Option<String>,
    pub after_anchor: bool,
}

pub const DEFAULT_NOTIF_HISTORY_LIMIT: usize = 300;
pub const MIN_NOTIF_HISTORY_LIMIT: usize = 50;
pub const MAX_NOTIF_HISTORY_LIMIT: usize = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: LanguagePref,
    pub settings_density: SettingsLayoutDensity,
    pub bar_style: BarStyle,
    pub bar_edge: BarEdge,
    pub icon_align: IconAlign,
    pub theme_mode: ThemeMode,
    pub material: BackdropMaterial,
    pub glass_opacity: f32,
    pub glass_blur: f32,
    pub glass_refraction: f32,
    pub glass_tint: GlassTintPreset,
    pub liquid_specular: bool,
    pub flyout_material_independent: bool,
    pub flyout_material: BackdropMaterial,
    pub flyout_glass_opacity: f32,
    pub flyout_glass_blur: f32,
    pub mica_tint_strength: f32,
    pub solid_color_preset: SolidColorPreset,
    pub bar_height: i32,
    pub icon_size: f32,
    pub icon_gap: f32,
    pub dock_corner_radius: f32,
    pub dock_margin: f32,
    pub magnification_enabled: bool,
    pub secondary_magnification_enabled: bool,
    pub dock_anim_preset: DockAnimPreset,
    pub max_zoom_scale: f32,
    pub zoom_radius: f32,
    pub spring_response: f32,
    pub spring_bounce: f32,
    pub hover_bounce_enabled: bool,
    pub hover_bounce_delay_ms: u32,
    pub hover_bounce_height: f32,
    pub window_anim_style: WindowAnimStyle,
    pub launch_bounce: bool,
    pub notification_icon_effect: NotificationIconEffect,
    #[serde(default)]
    pub taskbar_alert_style: TaskbarAlertStyle,
    pub tray_notification_effect: TrayNotificationEffect,
    pub animations_enabled: bool,
    pub show_thumbnails: bool,
    pub aero_peek_enabled: bool,
    pub fullscreen_avoidance: bool,
    pub auto_hide: bool,
    #[serde(default)]
    pub auto_hide_mode: AutoHideMode,
    #[serde(default)]
    pub maximized_bar_style: MaximizedBarStyle,
    #[serde(default)]
    pub remote_compat_mode: RemoteCompatMode,
    #[serde(default)]
    pub game_mode_suspend_hooks: bool,
    pub hide_native_taskbar: bool,
    pub custom_start_menu: bool,
    pub custom_search: bool,
    pub custom_task_view: bool,
    pub start_all_apps_grid: bool,
    pub start_menu_layout: StartMenuLayout,
    pub start_pinned_cols: usize,
    pub start_pinned_rows: usize,
    pub start_show_recent: bool,
    pub start_show_footer_folders: bool,
    pub start_highlight_new_apps: bool,
    pub start_new_app_days: u32,
    pub start_show_recent_files: bool,
    pub start_default_all_apps: bool,
    pub start_show_search_bar: bool,
    pub start_show_account_name: bool,
    pub start_pinned_items: Vec<StartShortcut>,
    pub start_pinned_customized: bool,
    pub start_local_only_pins: Vec<StartShortcut>,
    pub start_pin_order_base: Option<Vec<String>>,
    pub start_hidden_native_pins: BTreeSet<String>,
    pub notif_badge_style: NotifBadgeStyle,
    pub notif_panel_width: i32,
    pub notif_group_by_app: bool,
    pub notif_expand_groups_default: bool,
    pub notif_show_images: bool,
    pub notif_history_limit: usize,
    pub show_clock_seconds: bool,
    pub clock_show_date: bool,
    pub clock_single_line: bool,
    pub clock_time_format: String,
    pub clock_date_format: String,
    pub calendar_panel_layout: CalendarPanelLayout,
    pub calendar_show_clock_header: bool,
    pub calendar_show_analog_clock: bool,
    pub calendar_week_start: u8,
    pub calendar_month_mode: CalendarMonthMode,
    pub calendar_show_week_numbers: bool,
    pub calendar_highlight_weekends: bool,
    pub calendar_show_holidays: bool,
    pub calendar_show_lunar: bool,
    pub show_bar_search: bool,
    pub show_bar_task_view: bool,
    pub show_bar_wifi: bool,
    pub show_bar_bluetooth: bool,
    pub show_bar_volume: bool,
    pub show_bar_battery: bool,
    pub show_bar_ime: bool,
    pub show_bar_notifications: bool,
    pub host_third_party_plugins: bool,
    pub show_unsupported_brightness: bool,
    pub multi_monitor_mode: MultiMonitorMode,
    pub window_scope: WindowScope,
    pub overflow_mode: TaskbarOverflowMode,
    pub search_scope: ComponentScope,
    pub task_view_scope: ComponentScope,
    pub tray_scope: ComponentScope,
    pub ime_scope: ComponentScope,
    pub qs_scope: ComponentScope,
    pub clock_scope: ComponentScope,
    pub notif_scope: ComponentScope,
    pub show_desktop_scope: ComponentScope,
    pub thumb_hover_delay_ms: u32,
    #[serde(default)]
    pub taskbar_middle_click: MiddleClickAction,
    #[serde(default)]
    pub taskbar_multi_window_click: MultiWindowClickAction,
    #[serde(default = "default_true")]
    pub middle_click_thumb_close: bool,
    #[serde(default = "default_true")]
    pub middle_click_qs_mute: bool,
    #[serde(default = "default_true")]
    pub scroll_volume_enabled: bool,
    #[serde(default = "default_true")]
    pub confirm_end_task: bool,
    pub tray_outer_gap: f32,
    pub tray_inner_gap: f32,
    pub tray_overflow_layout: TrayOverflowLayout,
    pub tray_overflow_fixed_count: u8,
    pub tray_overflow_scrollable: bool,
    pub dock_auto_width: bool,
    pub dock_padding: f32,
    pub dock_shadow_strength: f32,
    pub dock_highlight_strength: f32,
    pub auto_hide_trigger_px: i32,
    pub auto_hide_show_delay_ms: u32,
    pub auto_hide_hide_delay_ms: u32,
    pub auto_hide_wake_on_win_key: bool,
    pub auto_hide_excluded_apps: Vec<String>,
    pub show_disabled_imes: bool,
    #[serde(default)]
    pub ime_order: Vec<String>,
    #[serde(default)]
    pub ime_hidden_in_win_space: Vec<String>,
    pub run_as_admin: bool,
    pub show_sys_monitor: bool,
    pub sys_monitor_scope: ComponentScope,
    #[serde(default = "default_sys_monitor_metrics")]
    pub sys_monitor_metrics: Vec<SysMonitorMetric>,
    pub sys_monitor_layout: SysMonitorLayout,
    pub sys_monitor_colored: bool,
    #[serde(default = "default_true")]
    pub sys_monitor_high_alert: bool,
    #[serde(default = "default_sys_monitor_high_threshold")]
    pub sys_monitor_high_threshold: u8,
    #[serde(default)]
    pub sys_monitor_net_bits: bool,
    pub sys_monitor_interval_ms: u32,
    pub autostart: bool,
    pub dnd_enabled: bool,
    pub night_light_enabled: bool,
    pub hotkeys: HotkeyConfig,
    pub pinned_tray_apps: Vec<String>,
    pub hidden_tray_apps: Vec<String>,
    #[serde(default)]
    pub disabled_taskbar_components: Vec<String>,
    pub tray_order: Vec<String>,
    pub quick_tiles: Vec<QuickTileKind>,
    pub pinned_order: Vec<String>,
    pub taskbar_order: Vec<String>,
    pub app_order_moves: Vec<AppOrderMove>,
    pub update_auto_check: bool,
    #[serde(default = "default_true")]
    pub update_notify_new: bool,
    #[serde(default = "default_true")]
    pub update_show_notes_after: bool,
    pub update_channel: UpdateChannel,
    #[serde(default)]
    pub update_route: UpdateRoute,
    #[serde(default = "default_update_proxy")]
    pub update_proxy: String,
    pub github_repo: String,
    #[serde(default)]
    pub notif_takeover_enabled: bool,
    #[serde(default)]
    pub notif_takeover_mode: NotifTakeoverMode,
    #[serde(default = "default_true")]
    pub notif_takeover_play_sound: bool,
    #[serde(default)]
    pub notif_takeover_sound_preset: NotifSoundPreset,
    #[serde(default)]
    pub notif_takeover_custom_sound_path: String,
    #[serde(default)]
    pub notif_takeover_im_flash: bool,
    #[serde(default)]
    pub notif_banner_preset: NotifBannerPreset,
    #[serde(default)]
    pub notif_banner_position: NotifBannerPosition,
    #[serde(default)]
    pub notif_banner_screen: NotifBannerScreen,
    #[serde(default = "default_notif_banner_margin")]
    pub notif_banner_margin_x: i32,
    #[serde(default = "default_notif_banner_margin")]
    pub notif_banner_margin_y: i32,
    #[serde(default = "default_notif_banner_width")]
    pub notif_banner_width: i32,
    #[serde(default = "default_notif_banner_radius")]
    pub notif_banner_radius: f32,
    #[serde(default = "default_true")]
    pub notif_banner_squircle: bool,
    #[serde(default)]
    pub notif_banner_material: NotifBannerMaterial,
    #[serde(default)]
    pub notif_banner_color_mode: NotifBannerColorMode,
    #[serde(default = "default_notif_banner_custom_bg_rgb")]
    pub notif_banner_custom_bg_rgb: [u8; 3],
    #[serde(default = "default_notif_banner_custom_accent_rgb")]
    pub notif_banner_custom_accent_rgb: [u8; 3],
    #[serde(default = "default_notif_banner_custom_text_rgb")]
    pub notif_banner_custom_text_rgb: [u8; 3],
    #[serde(default = "default_notif_banner_opacity")]
    pub notif_banner_opacity: f32,
    #[serde(default)]
    pub notif_banner_motion: NotifBannerMotion,
    #[serde(default = "default_notif_banner_duration_ms")]
    pub notif_banner_duration_ms: u32,
    #[serde(default = "default_notif_banner_otp_duration_ms")]
    pub notif_banner_otp_duration_ms: u32,
    #[serde(default = "default_notif_banner_max_visible")]
    pub notif_banner_max_visible: u8,
    #[serde(default = "default_true")]
    pub notif_banner_show_actions: bool,
    #[serde(default = "default_true")]
    pub notif_banner_show_images: bool,
    #[serde(default = "default_true")]
    pub notif_banner_otp_detect: bool,
    #[serde(default)]
    pub notif_banner_fullscreen: NotifFullscreenBehavior,
    #[serde(default)]
    pub notif_banner_blocked_apps: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: LanguagePref::Auto,
            settings_density: SettingsLayoutDensity::Comfortable,
            bar_style: BarStyle::Windows11,
            bar_edge: BarEdge::Bottom,
            icon_align: IconAlign::Center,
            theme_mode: ThemeMode::System,
            material: BackdropMaterial::Mica,
            glass_opacity: 0.05,
            glass_blur: 0.45,
            glass_refraction: 0.68,
            glass_tint: GlassTintPreset::Auto,
            liquid_specular: true,
            flyout_material_independent: false,
            flyout_material: BackdropMaterial::LiquidGlass,
            flyout_glass_opacity: 0.62,
            flyout_glass_blur: 0.78,
            mica_tint_strength: 0.35,
            solid_color_preset: SolidColorPreset::Slate,
            bar_height: 48,
            icon_size: 24.0,
            icon_gap: 8.0,
            dock_corner_radius: 24.0,
            dock_margin: 12.0,
            magnification_enabled: true,
            secondary_magnification_enabled: true,
            dock_anim_preset: DockAnimPreset::MacOsWave,
            max_zoom_scale: 2.20,
            zoom_radius: 130.0,
            spring_response: 0.21,
            spring_bounce: 0.04,
            hover_bounce_enabled: true,
            hover_bounce_delay_ms: 450,
            hover_bounce_height: 4.5,
            window_anim_style: WindowAnimStyle::Native,
            launch_bounce: true,
            notification_icon_effect: NotificationIconEffect::Flash,
            taskbar_alert_style: TaskbarAlertStyle::Glow,
            tray_notification_effect: TrayNotificationEffect::Breathe,
            animations_enabled: true,
            show_thumbnails: true,
            aero_peek_enabled: true,
            fullscreen_avoidance: true,
            auto_hide: false,
            auto_hide_mode: AutoHideMode::Never,
            maximized_bar_style: MaximizedBarStyle::Keep,
            remote_compat_mode: RemoteCompatMode::Auto,
            game_mode_suspend_hooks: false,
            hide_native_taskbar: true,
            custom_start_menu: true,
            custom_search: true,
            custom_task_view: true,
            start_all_apps_grid: true,
            start_menu_layout: StartMenuLayout::Standard,
            start_pinned_cols: 6,
            start_pinned_rows: 3,
            start_show_recent: true,
            start_show_footer_folders: true,
            start_highlight_new_apps: true,
            start_new_app_days: 7,
            start_show_recent_files: true,
            start_default_all_apps: false,
            start_show_search_bar: true,
            start_show_account_name: true,
            start_pinned_items: Vec::new(),
            start_pinned_customized: false,
            start_local_only_pins: Vec::new(),
            start_pin_order_base: None,
            start_hidden_native_pins: BTreeSet::new(),
            notif_badge_style: NotifBadgeStyle::Count,
            notif_panel_width: 408,
            notif_group_by_app: true,
            notif_expand_groups_default: false,
            notif_show_images: true,
            notif_history_limit: DEFAULT_NOTIF_HISTORY_LIMIT,
            show_clock_seconds: true,
            clock_show_date: true,
            clock_single_line: false,
            clock_time_format: "HH:mm:ss".to_string(),
            clock_date_format: "yyyy/MM/dd".to_string(),
            calendar_panel_layout: CalendarPanelLayout::Standard,
            calendar_show_clock_header: true,
            calendar_show_analog_clock: false,
            calendar_week_start: 1,
            calendar_month_mode: CalendarMonthMode::FullWeek,
            calendar_show_week_numbers: false,
            calendar_highlight_weekends: true,
            calendar_show_holidays: true,
            calendar_show_lunar: true,
            show_bar_search: true,
            show_bar_task_view: true,
            show_bar_wifi: true,
            show_bar_bluetooth: false,
            show_bar_volume: true,
            show_bar_battery: true,
            show_bar_ime: true,
            show_bar_notifications: true,
            host_third_party_plugins: true,
            show_unsupported_brightness: false,
            multi_monitor_mode: MultiMonitorMode::AllMonitors,
            window_scope: WindowScope::MainAllSecondaryOwn,
            overflow_mode: TaskbarOverflowMode::OverflowMenu,
            search_scope: ComponentScope::PrimaryOnly,
            task_view_scope: ComponentScope::PrimaryOnly,
            tray_scope: ComponentScope::PrimaryOnly,
            ime_scope: ComponentScope::PrimaryOnly,
            qs_scope: ComponentScope::PrimaryOnly,
            clock_scope: ComponentScope::All,
            notif_scope: ComponentScope::PrimaryOnly,
            show_desktop_scope: ComponentScope::PrimaryOnly,
            thumb_hover_delay_ms: 400,
            taskbar_middle_click: MiddleClickAction::LaunchNew,
            taskbar_multi_window_click: MultiWindowClickAction::SmartToggle,
            middle_click_thumb_close: true,
            middle_click_qs_mute: true,
            scroll_volume_enabled: true,
            confirm_end_task: true,
            tray_outer_gap: 4.0,
            tray_inner_gap: 6.0,
            tray_overflow_layout: TrayOverflowLayout::FixedColumns,
            tray_overflow_fixed_count: 5,
            tray_overflow_scrollable: false,
            dock_auto_width: true,
            dock_padding: 12.0,
            dock_shadow_strength: 0.42,
            dock_highlight_strength: 0.78,
            auto_hide_trigger_px: 3,
            auto_hide_show_delay_ms: 0,
            auto_hide_hide_delay_ms: 500,
            auto_hide_wake_on_win_key: true,
            auto_hide_excluded_apps: Vec::new(),
            show_disabled_imes: false,
            ime_order: Vec::new(),
            ime_hidden_in_win_space: Vec::new(),
            run_as_admin: true,
            show_sys_monitor: false,
            sys_monitor_scope: ComponentScope::PrimaryOnly,
            sys_monitor_metrics: default_sys_monitor_metrics(),
            sys_monitor_layout: SysMonitorLayout::Figures,
            sys_monitor_colored: true,
            sys_monitor_high_alert: true,
            sys_monitor_high_threshold: default_sys_monitor_high_threshold(),
            sys_monitor_net_bits: false,
            sys_monitor_interval_ms: 1000,
            autostart: false,
            dnd_enabled: false,
            night_light_enabled: false,
            hotkeys: HotkeyConfig::native_replacement(),
            pinned_tray_apps: Vec::new(),
            hidden_tray_apps: Vec::new(),
            disabled_taskbar_components: Vec::new(),
            tray_order: Vec::new(),
            quick_tiles: QuickTileKind::default_win11(),
            pinned_order: Vec::new(),
            taskbar_order: Vec::new(),
            app_order_moves: Vec::new(),
            update_auto_check: true,
            update_notify_new: true,
            update_show_notes_after: true,
            update_channel: UpdateChannel::Stable,
            update_route: UpdateRoute::Auto,
            update_proxy: default_update_proxy(),
            github_repo: String::new(),
            notif_takeover_enabled: false,
            notif_takeover_mode: NotifTakeoverMode::Auto,
            notif_takeover_play_sound: true,
            notif_takeover_sound_preset: NotifSoundPreset::SoftChime,
            notif_takeover_custom_sound_path: String::new(),
            notif_takeover_im_flash: false,
            notif_banner_preset: NotifBannerPreset::FluentGlass,
            notif_banner_position: NotifBannerPosition::TopRight,
            notif_banner_screen: NotifBannerScreen::Primary,
            notif_banner_margin_x: default_notif_banner_margin(),
            notif_banner_margin_y: default_notif_banner_margin(),
            notif_banner_width: default_notif_banner_width(),
            notif_banner_radius: default_notif_banner_radius(),
            notif_banner_squircle: true,
            notif_banner_material: NotifBannerMaterial::FollowFlyout,
            notif_banner_color_mode: NotifBannerColorMode::FollowSystem,
            notif_banner_custom_bg_rgb: default_notif_banner_custom_bg_rgb(),
            notif_banner_custom_accent_rgb: default_notif_banner_custom_accent_rgb(),
            notif_banner_custom_text_rgb: default_notif_banner_custom_text_rgb(),
            notif_banner_opacity: default_notif_banner_opacity(),
            notif_banner_motion: NotifBannerMotion::FollowTaskbar,
            notif_banner_duration_ms: default_notif_banner_duration_ms(),
            notif_banner_otp_duration_ms: default_notif_banner_otp_duration_ms(),
            notif_banner_max_visible: default_notif_banner_max_visible(),
            notif_banner_show_actions: true,
            notif_banner_show_images: true,
            notif_banner_otp_detect: true,
            notif_banner_fullscreen: NotifFullscreenBehavior::Suppress,
            notif_banner_blocked_apps: Vec::new(),
        }
    }
}

impl Config {
    pub(crate) fn sync_start_pins_from(&mut self, saved: &Self) {
        self.start_pinned_items.clone_from(&saved.start_pinned_items);
        self.start_pinned_customized = saved.start_pinned_customized;
        self.start_local_only_pins.clone_from(&saved.start_local_only_pins);
        self.start_pin_order_base.clone_from(&saved.start_pin_order_base);
        self.start_hidden_native_pins.clone_from(&saved.start_hidden_native_pins);
    }

    pub(crate) fn effective_notification_icon_effect(&self) -> NotificationIconEffect {
        match self.notification_icon_effect {
            NotificationIconEffect::Bounce if self.animations_enabled => NotificationIconEffect::Bounce,
            NotificationIconEffect::Bounce => NotificationIconEffect::Flash,
            other => other,
        }
    }

    pub(crate) fn effective_tray_notification_effect(&self) -> TrayNotificationEffect {
        match self.tray_notification_effect {
            TrayNotificationEffect::Breathe if self.animations_enabled => TrayNotificationEffect::Breathe,
            TrayNotificationEffect::Breathe => TrayNotificationEffect::Flash,
            TrayNotificationEffect::Bounce if self.animations_enabled => TrayNotificationEffect::Bounce,
            TrayNotificationEffect::Bounce => TrayNotificationEffect::Flash,
            other => other,
        }
    }

    pub(crate) fn tray_replaces_native_blink(&self) -> bool {
        matches!(
            self.effective_tray_notification_effect(),
            TrayNotificationEffect::Breathe
                | TrayNotificationEffect::Bounce
                | TrayNotificationEffect::Flash
        )
    }

    pub fn effective_magnification_enabled(&self, is_primary: bool) -> bool {
        self.magnification_enabled && (is_primary || self.secondary_magnification_enabled)
    }

    pub fn effective_auto_hide_mode(&self) -> AutoHideMode {
        match (self.auto_hide, self.auto_hide_mode) {
            (true, AutoHideMode::Never) => AutoHideMode::Always,
            (false, AutoHideMode::Always) => AutoHideMode::Never,
            (_, mode) => mode,
        }
    }

    pub fn is_auto_hide_active(&self) -> bool {
        self.effective_auto_hide_mode() != AutoHideMode::Never
    }

    pub fn set_auto_hide_mode(&mut self, mode: AutoHideMode) {
        self.auto_hide_mode = mode;
        self.auto_hide = mode != AutoHideMode::Never;
    }

    pub fn resolve_remote_compat_active(mode: RemoteCompatMode, detected: bool) -> bool {
        match mode {
            RemoteCompatMode::Auto => detected,
            RemoteCompatMode::Always => true,
            RemoteCompatMode::Off => false,
        }
    }

    pub fn apply_native_taskbar_prefs(&mut self, prefs: &NativeTaskbarPrefs) {
        if let Some(align) = prefs.icon_align {
            self.icon_align = align;
        }
        if let Some(show_search) = prefs.show_bar_search {
            self.show_bar_search = show_search;
        }
        if let Some(show_task_view) = prefs.show_bar_task_view {
            self.show_bar_task_view = show_task_view;
        }
        if let Some(mm_mode) = prefs.multi_monitor_mode {
            self.multi_monitor_mode = mm_mode;
        }
        if let Some(scope) = prefs.window_scope {
            self.window_scope = scope;
        }
        if let Some(auto_hide) = prefs.auto_hide {
            self.set_auto_hide_mode(if auto_hide {
                AutoHideMode::Always
            } else {
                AutoHideMode::Never
            });
        }
        if let Some(edge) = prefs.bar_edge {
            self.bar_edge = edge;
        }
    }

    pub fn recommended_sizes_for_logical_width(log_w: i32) -> (i32, f32, f32, f32) {
        if log_w <= 1440 {
            (48, 24.0, 10.0, 2.20)
        } else {
            (48, 24.0, 12.0, 2.20)
        }
    }

    pub fn default_for_logical_width(log_w: i32) -> Self {
        let mut cfg = Self::default();
        let (h, ic, mar, zoom) = Self::recommended_sizes_for_logical_width(log_w);
        cfg.bar_height = h;
        cfg.icon_size = ic;
        cfg.dock_margin = mar;
        cfg.max_zoom_scale = zoom;
        cfg
    }

    pub fn default_for_current_system() -> Self {
        let mons = crate::native::enumerate_monitors();
        let primary = mons.iter().find(|m| m.is_primary).or_else(|| mons.first());
        let log_w = primary
            .map(|m| (m.width_px() as f32 / m.scale()).round() as i32)
            .unwrap_or(1920);
        let mut cfg = Self::default_for_logical_width(log_w);
        cfg.apply_native_taskbar_prefs(&crate::native::probe_native_taskbar_prefs());
        cfg
    }

    pub fn config_dir() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        Self::profile_dir_in(&base)
    }

    fn profile_dir_in(base: &std::path::Path) -> PathBuf {
        let current = base.join("Batten");
        let legacy = base.join("FluentBar");
        if !current.exists() && legacy.is_dir() {
            legacy
        } else {
            current
        }
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::config_path())
    }

    pub fn load_from(path: &PathBuf) -> Self {
        let try_recover_bak = || -> Option<Self> {
            let bak_path = path.with_extension("toml.bak");
            let bytes = fs::read(&bak_path).ok()?;
            let text = std::str::from_utf8(&bytes).ok()?;
            let parsed = toml::from_str::<Config>(text).ok()?;
            Some(parsed.sanitized())
        };

        match fs::read(path) {
            Ok(bytes) => {
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    if let Ok(parsed) = toml::from_str::<Config>(text) {
                        return parsed.sanitized();
                    }
                }
                let corrupt_path = path.with_extension("toml.corrupt");
                let _ = fs::write(&corrupt_path, &bytes);
                try_recover_bak().unwrap_or_else(Self::default_for_current_system)
            }
            Err(_) => try_recover_bak().unwrap_or_else(Self::default_for_current_system),
        }
    }

    pub fn effective_show_search(&self, is_primary: bool) -> bool {
        self.show_bar_search && self.search_scope.visible_on(is_primary)
    }

    pub fn effective_show_task_view(&self, is_primary: bool) -> bool {
        self.show_bar_task_view && self.task_view_scope.visible_on(is_primary)
    }

    pub fn effective_calendar_show_lunar(&self, lang: crate::i18n::Lang) -> bool {
        lang == crate::i18n::Lang::ZhCn && self.calendar_show_lunar
    }

    pub fn effective_show_ime(&self, is_primary: bool) -> bool {
        self.show_bar_ime && self.ime_scope.visible_on(is_primary)
    }

    pub fn effective_show_notifications(&self, is_primary: bool) -> bool {
        self.show_bar_notifications && self.notif_scope.visible_on(is_primary)
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &PathBuf) -> std::io::Result<()> {
        let clean = self.clone().sanitized();
        let body = toml::to_string_pretty(&clean).map_err(std::io::Error::other)?;
        Self::write_toml_atomically(path, &body, Some(|text| toml::from_str::<Config>(text).is_ok()))
    }

    /// Publish a complete document. When a validator is supplied, retain a verified previous revision.
    pub(crate) fn write_toml_atomically(
        path: &std::path::Path,
        body: &str,
        validator: Option<fn(&str) -> bool>,
    ) -> std::io::Result<()> {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, ReplaceFileW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            REPLACEFILE_IGNORE_MERGE_ERRORS,
        };

        struct TmpGuard(Option<PathBuf>);
        impl Drop for TmpGuard {
            fn drop(&mut self) {
                if let Some(p) = self.0.take() {
                    let _ = fs::remove_file(p);
                }
            }
        }

        static SAVE_SEQ: AtomicU64 = AtomicU64::new(1);

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let seq = SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("config.toml");
        let tmp = path.with_file_name(format!("{file_name}.{pid}.{seq}.tmp"));

        {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            let mut guard = TmpGuard(Some(tmp.clone()));
            f.write_all(body.as_bytes())?;
            f.sync_all()?;
            drop(f);

            let to_wide_os = |p: &std::path::Path| -> Vec<u16> {
                use std::os::windows::ffi::OsStrExt;
                p.as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect()
            };

            let w_dst = to_wide_os(path);
            let w_tmp = to_wide_os(&tmp);
            let Some(validate) = validator else {
                unsafe {
                    MoveFileExW(
                        PCWSTR(w_tmp.as_ptr()), PCWSTR(w_dst.as_ptr()),
                        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                    )
                    .map_err(std::io::Error::other)?;
                }
                guard.0 = None;
                return Ok(());
            };
            let existing_valid = match fs::read(path) {
                Ok(bytes) => {
                    let valid = std::str::from_utf8(&bytes).is_ok_and(validate);
                    if !valid {
                        let corrupt_path = path.with_extension("toml.corrupt");
                        let ctmp = path.with_file_name(format!("{file_name}.{pid}.{seq}.corrupt.tmp"));
                        let mut cf = fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&ctmp)?;
                        let mut cguard = TmpGuard(Some(ctmp.clone()));
                        cf.write_all(&bytes)?;
                        cf.sync_all()?;
                        drop(cf);
                        let w_ctmp = to_wide_os(&ctmp);
                        let w_corrupt = to_wide_os(&corrupt_path);
                        unsafe {
                            MoveFileExW(
                                PCWSTR(w_ctmp.as_ptr()),
                                PCWSTR(w_corrupt.as_ptr()),
                                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                            )
                            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?;
                        }
                        cguard.0 = None;
                    }
                    Some(valid)
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            };

            let bak = path.with_extension("toml.bak");
            let w_bak = to_wide_os(&bak);
            let res = match existing_valid {
                Some(true) => unsafe {
                    ReplaceFileW(
                        PCWSTR(w_dst.as_ptr()),
                        PCWSTR(w_tmp.as_ptr()),
                        PCWSTR(w_bak.as_ptr()),
                        REPLACEFILE_IGNORE_MERGE_ERRORS,
                        None,
                        None,
                    )
                },
                Some(false) => unsafe {
                    // Existing main file is corrupt: replace it atomically without rotating it over `.bak`.
                    MoveFileExW(
                        PCWSTR(w_tmp.as_ptr()),
                        PCWSTR(w_dst.as_ptr()),
                        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                    )
                },
                None => unsafe {
                    MoveFileExW(
                        PCWSTR(w_tmp.as_ptr()),
                        PCWSTR(w_dst.as_ptr()),
                        MOVEFILE_WRITE_THROUGH,
                    )
                },
            };

            if let Err(err) = res {
                // Recover main config by copying verified `.bak` through a sibling temp file so `.bak` itself stays intact.
                if existing_valid == Some(true) && !path.exists() && bak.exists() {
                    if let Ok(bak_bytes) = fs::read(&bak) {
                            let bak_ok = std::str::from_utf8(&bak_bytes).is_ok_and(validate);
                        if bak_ok {
                            let rtmp = path.with_file_name(format!("{file_name}.{pid}.{seq}.recover.tmp"));
                            if let Ok(mut rf) = fs::OpenOptions::new().write(true).create_new(true).open(&rtmp) {
                                let mut rguard = TmpGuard(Some(rtmp.clone()));
                                if rf.write_all(&bak_bytes).is_ok() && rf.sync_all().is_ok() {
                                    drop(rf);
                                    let w_rtmp = to_wide_os(&rtmp);
                                    let mv_ok = unsafe {
                                        MoveFileExW(
                                            PCWSTR(w_rtmp.as_ptr()),
                                            PCWSTR(w_dst.as_ptr()),
                                            MOVEFILE_WRITE_THROUGH,
                                        )
                                        .is_ok()
                                    };
                                    if mv_ok {
                                        rguard.0 = None;
                                    }
                                }
                            }
                        }
                    }
                }
                return Err(std::io::Error::from_raw_os_error(err.code().0));
            }
            guard.0 = None;
        }
        Ok(())
    }

    pub fn sanitized(mut self) -> Self {
        let def = Self::default();
        let cf = |v: f32, d: f32, lo: f32, hi: f32| -> f32 {
            if v.is_finite() { v.clamp(lo, hi) } else { d }
        };
        self.glass_opacity = cf(self.glass_opacity, def.glass_opacity, 0.0, 1.0);
        self.glass_blur = cf(self.glass_blur, def.glass_blur, 0.0, 1.0);
        self.glass_refraction = cf(self.glass_refraction, def.glass_refraction, 0.0, 1.0);
        self.flyout_glass_opacity =
            cf(self.flyout_glass_opacity, def.flyout_glass_opacity, 0.0, 1.0);
        self.flyout_glass_blur = cf(self.flyout_glass_blur, def.flyout_glass_blur, 0.0, 1.0);
        self.mica_tint_strength = cf(self.mica_tint_strength, def.mica_tint_strength, 0.05, 0.85);
        self.bar_height = self.bar_height.clamp(40, 72);
        self.icon_size = cf(self.icon_size, def.icon_size, 20.0, 44.0);
        self.icon_gap = cf(self.icon_gap, def.icon_gap, 2.0, 20.0);
        self.dock_corner_radius = cf(self.dock_corner_radius, def.dock_corner_radius, 6.0, 36.0);
        self.dock_margin = cf(self.dock_margin, def.dock_margin, 4.0, 40.0);
        self.thumb_hover_delay_ms = self.thumb_hover_delay_ms.clamp(50, 1500);
        self.tray_outer_gap = cf(self.tray_outer_gap, def.tray_outer_gap, 0.0, 16.0);
        self.tray_inner_gap = cf(self.tray_inner_gap, def.tray_inner_gap, 2.0, 16.0);
        self.tray_overflow_fixed_count = self.tray_overflow_fixed_count.clamp(2, 10);
        self.dock_padding = cf(self.dock_padding, def.dock_padding, 6.0, 28.0);
        self.dock_shadow_strength = cf(self.dock_shadow_strength, def.dock_shadow_strength, 0.0, 1.0);
        self.dock_highlight_strength = cf(self.dock_highlight_strength, def.dock_highlight_strength, 0.0, 1.0);
        self.auto_hide_trigger_px = self.auto_hide_trigger_px.clamp(1, 12);
        self.auto_hide_show_delay_ms = self.auto_hide_show_delay_ms.clamp(0, 500);
        self.auto_hide_hide_delay_ms = self.auto_hide_hide_delay_ms.clamp(150, 1500);
        let eff_hide = self.effective_auto_hide_mode();
        self.set_auto_hide_mode(eff_hide);
        self.sys_monitor_interval_ms = self.sys_monitor_interval_ms.clamp(500, 5000);
        self.sys_monitor_high_threshold = self.sys_monitor_high_threshold.clamp(60, 95);
        let mut seen_mon = std::collections::HashSet::new();
        self.sys_monitor_metrics.retain(|m| seen_mon.insert(*m));
        let mut seen_excl = std::collections::HashSet::new();
        self.auto_hide_excluded_apps = self
            .auto_hide_excluded_apps
            .drain(..)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && seen_excl.insert(s.clone()))
            .collect();
        let mut seen_hidden_ime = std::collections::HashSet::new();
        self.ime_hidden_in_win_space = self
            .ime_hidden_in_win_space
            .drain(..)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && seen_hidden_ime.insert(s.to_ascii_lowercase()))
            .collect();
        self.max_zoom_scale = cf(self.max_zoom_scale, def.max_zoom_scale, 1.05, 2.20);
        self.zoom_radius = cf(self.zoom_radius, def.zoom_radius, 60.0, 240.0);
        self.spring_response = cf(self.spring_response, def.spring_response, 0.10, 0.45);
        self.spring_bounce = cf(self.spring_bounce, def.spring_bounce, 0.0, 0.45);
        self.hover_bounce_delay_ms = self.hover_bounce_delay_ms.clamp(100, 1500);
        self.hover_bounce_height = cf(self.hover_bounce_height, def.hover_bounce_height, 1.0, 10.0);
        self.start_pinned_cols = self.start_pinned_cols.clamp(4, 8);
        self.start_pinned_rows = self.start_pinned_rows.clamp(2, 4);
        self.start_new_app_days = self.start_new_app_days.clamp(1, 30);
        self.notif_panel_width = if self.notif_panel_width <= 0 {
            def.notif_panel_width
        } else {
            self.notif_panel_width.clamp(340, 520)
        };
        if self.notif_history_limit > 0 {
            self.notif_history_limit = self
                .notif_history_limit
                .clamp(MIN_NOTIF_HISTORY_LIMIT, MAX_NOTIF_HISTORY_LIMIT);
        }
        self.notif_banner_margin_x = self.notif_banner_margin_x.clamp(0, 160);
        self.notif_banner_margin_y = self.notif_banner_margin_y.clamp(0, 160);
        self.notif_banner_width = if self.notif_banner_width <= 0 {
            def.notif_banner_width
        } else {
            self.notif_banner_width.clamp(280, 520)
        };
        self.notif_banner_radius = cf(self.notif_banner_radius, def.notif_banner_radius, 4.0, 32.0);
        self.notif_banner_opacity = cf(self.notif_banner_opacity, def.notif_banner_opacity, 0.35, 1.0);
        self.notif_banner_duration_ms = self.notif_banner_duration_ms.clamp(2000, 15000);
        self.notif_banner_otp_duration_ms = self.notif_banner_otp_duration_ms.clamp(3000, 20000);
        self.notif_banner_max_visible = self.notif_banner_max_visible.clamp(1, 5);
        self.notif_banner_blocked_apps.retain(|s| !s.trim().is_empty());
        self.calendar_week_start %= 7;
        self.host_third_party_plugins = true;
        if self.clock_time_format.trim().is_empty() {
            self.clock_time_format = if self.show_clock_seconds {
                "HH:mm:ss".to_string()
            } else {
                "HH:mm".to_string()
            };
        }
        if self.quick_tiles.is_empty() {
            self.quick_tiles = Config::default().quick_tiles;
        }
        if self.update_proxy.trim().is_empty() {
            self.update_proxy = default_update_proxy();
        }
        self
    }

    /// Switches material and applies Atrium's paired optical preset defaults for Liquid/Frosted Glass.
    pub fn apply_material_preset(&mut self, mat: BackdropMaterial) {
        self.material = mat;
        match mat {
            BackdropMaterial::LiquidGlass => {
                self.glass_opacity = 0.05;
                self.glass_blur = 0.45;
                self.glass_refraction = 0.68;
                self.dock_highlight_strength = 0.80;
                self.dock_shadow_strength = 0.36;
                self.liquid_specular = true;
            }
            BackdropMaterial::Acrylic => {
                self.glass_opacity = 0.20;
                self.glass_blur = 0.90;
                self.glass_refraction = 0.22;
                self.dock_highlight_strength = 0.45;
                self.dock_shadow_strength = 0.36;
                self.liquid_specular = true;
            }
            BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => {}
        }
    }

    pub fn effective_flyout_material(&self) -> BackdropMaterial {
        if self.flyout_material_independent {
            self.flyout_material
        } else {
            self.material
        }
    }

    pub fn effective_flyout_glass_opacity(&self) -> f32 {
        if self.flyout_material_independent {
            self.flyout_glass_opacity
        } else {
            self.glass_opacity
        }
    }

    pub fn effective_flyout_glass_blur(&self) -> f32 {
        if self.flyout_material_independent {
            self.flyout_glass_blur
        } else {
            self.glass_blur
        }
    }

    /// Switches independent flyout material and applies balanced readability defaults.
    pub fn apply_flyout_material_preset(&mut self, mat: BackdropMaterial) {
        self.flyout_material = mat;
        match mat {
            BackdropMaterial::LiquidGlass => {
                self.flyout_glass_opacity = 0.58;
                self.flyout_glass_blur = 0.78;
            }
            BackdropMaterial::Acrylic => {
                self.flyout_glass_opacity = 0.68;
                self.flyout_glass_blur = 0.90;
            }
            BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => {}
        }
    }

    pub fn is_dark(&self) -> bool {
        match self.theme_mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => crate::native::detect_system_dark_mode(),
        }
    }

    pub fn approx_eq(&self, other: &Self) -> bool {
        let eqf = |a: f32, b: f32| (a - b).abs() < 1e-3;
        self.language == other.language
            && self.bar_style == other.bar_style
            && self.bar_edge == other.bar_edge
            && self.icon_align == other.icon_align
            && self.theme_mode == other.theme_mode
            && self.material == other.material
            && eqf(self.glass_opacity, other.glass_opacity)
            && eqf(self.glass_blur, other.glass_blur)
            && eqf(self.glass_refraction, other.glass_refraction)
            && self.glass_tint == other.glass_tint
            && self.liquid_specular == other.liquid_specular
            && self.flyout_material_independent == other.flyout_material_independent
            && self.flyout_material == other.flyout_material
            && eqf(self.flyout_glass_opacity, other.flyout_glass_opacity)
            && eqf(self.flyout_glass_blur, other.flyout_glass_blur)
            && eqf(self.mica_tint_strength, other.mica_tint_strength)
            && self.solid_color_preset == other.solid_color_preset
            && self.bar_height == other.bar_height
            && eqf(self.icon_size, other.icon_size)
            && eqf(self.icon_gap, other.icon_gap)
            && eqf(self.dock_corner_radius, other.dock_corner_radius)
            && eqf(self.dock_margin, other.dock_margin)
            && self.magnification_enabled == other.magnification_enabled
            && self.secondary_magnification_enabled == other.secondary_magnification_enabled
            && self.dock_anim_preset == other.dock_anim_preset
            && eqf(self.max_zoom_scale, other.max_zoom_scale)
            && eqf(self.zoom_radius, other.zoom_radius)
            && eqf(self.spring_response, other.spring_response)
            && eqf(self.spring_bounce, other.spring_bounce)
            && self.hover_bounce_enabled == other.hover_bounce_enabled
            && self.hover_bounce_delay_ms == other.hover_bounce_delay_ms
            && eqf(self.hover_bounce_height, other.hover_bounce_height)
            && self.window_anim_style == other.window_anim_style
            && self.launch_bounce == other.launch_bounce
            && self.notification_icon_effect == other.notification_icon_effect
            && self.taskbar_alert_style == other.taskbar_alert_style
            && self.tray_notification_effect == other.tray_notification_effect
            && self.animations_enabled == other.animations_enabled
            && self.show_thumbnails == other.show_thumbnails
            && self.aero_peek_enabled == other.aero_peek_enabled
            && self.taskbar_middle_click == other.taskbar_middle_click
            && self.taskbar_multi_window_click == other.taskbar_multi_window_click
            && self.middle_click_thumb_close == other.middle_click_thumb_close
            && self.middle_click_qs_mute == other.middle_click_qs_mute
            && self.scroll_volume_enabled == other.scroll_volume_enabled
            && self.confirm_end_task == other.confirm_end_task
            && self.fullscreen_avoidance == other.fullscreen_avoidance
            && self.auto_hide == other.auto_hide
            && self.auto_hide_mode == other.auto_hide_mode
            && self.maximized_bar_style == other.maximized_bar_style
            && self.remote_compat_mode == other.remote_compat_mode
            && self.game_mode_suspend_hooks == other.game_mode_suspend_hooks
            && self.hide_native_taskbar == other.hide_native_taskbar
            && self.custom_start_menu == other.custom_start_menu
            && self.custom_search == other.custom_search
            && self.custom_task_view == other.custom_task_view
            && self.start_all_apps_grid == other.start_all_apps_grid
            && self.start_menu_layout == other.start_menu_layout
            && self.start_pinned_cols == other.start_pinned_cols
            && self.start_pinned_rows == other.start_pinned_rows
            && self.start_show_recent == other.start_show_recent
            && self.start_show_footer_folders == other.start_show_footer_folders
            && self.start_highlight_new_apps == other.start_highlight_new_apps
            && self.start_new_app_days == other.start_new_app_days
            && self.start_show_recent_files == other.start_show_recent_files
            && self.start_default_all_apps == other.start_default_all_apps
            && self.start_show_search_bar == other.start_show_search_bar
            && self.start_show_account_name == other.start_show_account_name
            && self.start_pinned_items == other.start_pinned_items
            && self.start_pinned_customized == other.start_pinned_customized
            && self.start_local_only_pins == other.start_local_only_pins
            && self.start_pin_order_base == other.start_pin_order_base
            && self.start_hidden_native_pins == other.start_hidden_native_pins
            && self.notif_badge_style == other.notif_badge_style
            && self.notif_panel_width == other.notif_panel_width
            && self.notif_group_by_app == other.notif_group_by_app
            && self.notif_expand_groups_default == other.notif_expand_groups_default
            && self.notif_show_images == other.notif_show_images
            && self.notif_history_limit == other.notif_history_limit
            && self.show_clock_seconds == other.show_clock_seconds
            && self.clock_show_date == other.clock_show_date
            && self.clock_single_line == other.clock_single_line
            && self.clock_time_format == other.clock_time_format
            && self.clock_date_format == other.clock_date_format
            && self.calendar_panel_layout == other.calendar_panel_layout
            && self.calendar_show_clock_header == other.calendar_show_clock_header
            && self.calendar_show_analog_clock == other.calendar_show_analog_clock
            && self.calendar_week_start == other.calendar_week_start
            && self.calendar_month_mode == other.calendar_month_mode
            && self.calendar_show_week_numbers == other.calendar_show_week_numbers
            && self.calendar_highlight_weekends == other.calendar_highlight_weekends
            && self.calendar_show_holidays == other.calendar_show_holidays
            && self.calendar_show_lunar == other.calendar_show_lunar
            && self.show_bar_search == other.show_bar_search
            && self.show_bar_task_view == other.show_bar_task_view
            && self.show_bar_wifi == other.show_bar_wifi
            && self.show_bar_bluetooth == other.show_bar_bluetooth
            && self.show_bar_volume == other.show_bar_volume
            && self.show_bar_battery == other.show_bar_battery
            && self.show_bar_ime == other.show_bar_ime
            && self.show_bar_notifications == other.show_bar_notifications
            && self.host_third_party_plugins == other.host_third_party_plugins
            && self.show_unsupported_brightness == other.show_unsupported_brightness
            && self.multi_monitor_mode == other.multi_monitor_mode
            && self.window_scope == other.window_scope
            && self.overflow_mode == other.overflow_mode
            && self.search_scope == other.search_scope
            && self.task_view_scope == other.task_view_scope
            && self.tray_scope == other.tray_scope
            && self.ime_scope == other.ime_scope
            && self.qs_scope == other.qs_scope
            && self.clock_scope == other.clock_scope
            && self.notif_scope == other.notif_scope
            && self.show_desktop_scope == other.show_desktop_scope
            && self.thumb_hover_delay_ms == other.thumb_hover_delay_ms
            && eqf(self.tray_outer_gap, other.tray_outer_gap)
            && eqf(self.tray_inner_gap, other.tray_inner_gap)
            && self.tray_overflow_layout == other.tray_overflow_layout
            && self.tray_overflow_fixed_count == other.tray_overflow_fixed_count
            && self.tray_overflow_scrollable == other.tray_overflow_scrollable
            && self.dock_auto_width == other.dock_auto_width
            && eqf(self.dock_padding, other.dock_padding)
            && eqf(self.dock_shadow_strength, other.dock_shadow_strength)
            && eqf(self.dock_highlight_strength, other.dock_highlight_strength)
            && self.auto_hide_trigger_px == other.auto_hide_trigger_px
            && self.auto_hide_show_delay_ms == other.auto_hide_show_delay_ms
            && self.auto_hide_hide_delay_ms == other.auto_hide_hide_delay_ms
            && self.auto_hide_wake_on_win_key == other.auto_hide_wake_on_win_key
            && self.auto_hide_excluded_apps == other.auto_hide_excluded_apps
            && self.show_disabled_imes == other.show_disabled_imes
            && self.ime_order == other.ime_order
            && self.ime_hidden_in_win_space == other.ime_hidden_in_win_space
            && self.run_as_admin == other.run_as_admin
            && self.show_sys_monitor == other.show_sys_monitor
            && self.sys_monitor_scope == other.sys_monitor_scope
            && self.sys_monitor_metrics == other.sys_monitor_metrics
            && self.sys_monitor_layout == other.sys_monitor_layout
            && self.sys_monitor_colored == other.sys_monitor_colored
            && self.sys_monitor_high_alert == other.sys_monitor_high_alert
            && self.sys_monitor_high_threshold == other.sys_monitor_high_threshold
            && self.sys_monitor_net_bits == other.sys_monitor_net_bits
            && self.sys_monitor_interval_ms == other.sys_monitor_interval_ms
            && self.autostart == other.autostart
            && self.dnd_enabled == other.dnd_enabled
            && self.night_light_enabled == other.night_light_enabled
            && self.hotkeys == other.hotkeys
            && self.pinned_tray_apps == other.pinned_tray_apps
            && self.hidden_tray_apps == other.hidden_tray_apps
            && self.disabled_taskbar_components == other.disabled_taskbar_components
            && self.tray_order == other.tray_order
            && self.quick_tiles == other.quick_tiles
            && self.pinned_order == other.pinned_order
            && self.taskbar_order == other.taskbar_order
            && self.app_order_moves == other.app_order_moves
            && self.update_auto_check == other.update_auto_check
            && self.update_notify_new == other.update_notify_new
            && self.update_show_notes_after == other.update_show_notes_after
            && self.update_channel == other.update_channel
            && self.update_route == other.update_route
            && self.update_proxy == other.update_proxy
            && self.github_repo == other.github_repo
            && self.notif_takeover_enabled == other.notif_takeover_enabled
            && self.notif_takeover_mode == other.notif_takeover_mode
            && self.notif_takeover_play_sound == other.notif_takeover_play_sound
            && self.notif_takeover_sound_preset == other.notif_takeover_sound_preset
            && self.notif_takeover_custom_sound_path == other.notif_takeover_custom_sound_path
            && self.notif_takeover_im_flash == other.notif_takeover_im_flash
            && self.notif_banner_preset == other.notif_banner_preset
            && self.notif_banner_position == other.notif_banner_position
            && self.notif_banner_screen == other.notif_banner_screen
            && self.notif_banner_margin_x == other.notif_banner_margin_x
            && self.notif_banner_margin_y == other.notif_banner_margin_y
            && self.notif_banner_width == other.notif_banner_width
            && eqf(self.notif_banner_radius, other.notif_banner_radius)
            && self.notif_banner_squircle == other.notif_banner_squircle
            && self.notif_banner_material == other.notif_banner_material
            && self.notif_banner_color_mode == other.notif_banner_color_mode
            && self.notif_banner_custom_bg_rgb == other.notif_banner_custom_bg_rgb
            && self.notif_banner_custom_accent_rgb == other.notif_banner_custom_accent_rgb
            && self.notif_banner_custom_text_rgb == other.notif_banner_custom_text_rgb
            && eqf(self.notif_banner_opacity, other.notif_banner_opacity)
            && self.notif_banner_motion == other.notif_banner_motion
            && self.notif_banner_duration_ms == other.notif_banner_duration_ms
            && self.notif_banner_otp_duration_ms == other.notif_banner_otp_duration_ms
            && self.notif_banner_max_visible == other.notif_banner_max_visible
            && self.notif_banner_show_actions == other.notif_banner_show_actions
            && self.notif_banner_show_images == other.notif_banner_show_images
            && self.notif_banner_otp_detect == other.notif_banner_otp_detect
            && self.notif_banner_fullscreen == other.notif_banner_fullscreen
            && self.notif_banner_blocked_apps == other.notif_banner_blocked_apps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_modified_roundtrip(def: &Config, mutate: impl FnOnce(&mut Config)) -> Config {
        let mut modified = def.clone();
        mutate(&mut modified);
        assert!(!def.approx_eq(&modified));
        crate::test_support::config_roundtrip(&modified)
    }

    #[test]
    fn component_preferences_round_trip_and_old_configs_enable_management() {
        let old: Config = toml::from_str("bar_height = 48").unwrap();
        assert!(old.disabled_taskbar_components.is_empty());
        let restored = assert_modified_roundtrip(&old, |c| {
            c.disabled_taskbar_components.push("component-a".to_owned());
        });
        assert!(restored.disabled_taskbar_components == vec!["component-a".to_owned()]);
    }

    #[test]
    fn existing_profiles_keep_their_directory_across_the_rename() {
        let dir = crate::test_support::TempTestDir::new("batten-profile-test");
        let base = dir.path();
        let legacy = base.join("FluentBar");
        let current = base.join("Batten");
        assert_eq!(Config::profile_dir_in(base), current);
        fs::create_dir_all(&legacy).unwrap();
        assert_eq!(Config::profile_dir_in(base), legacy);
        fs::create_dir(&current).unwrap();
        assert_eq!(Config::profile_dir_in(base), current);
    }

    #[test]
    fn config_round_trip_and_seamless_native_defaults() {
        let mut cfg = Config::default();
        assert_eq!(cfg.hotkeys, HotkeyConfig::native_replacement());
        assert!(cfg.hotkeys.any_active(), "seamless replacement defaults must enable native Win hotkeys");
        assert!(cfg.hotkeys.launcher_hotkey.is_none());
        assert!(cfg.hotkeys.qs_hotkey.is_none());
        assert_eq!(cfg.theme_mode, ThemeMode::System);
        assert_eq!(cfg.material, BackdropMaterial::Mica);
        assert_eq!(cfg.window_anim_style, WindowAnimStyle::Native);
        assert!(cfg.magnification_enabled);
        assert!(cfg.hover_bounce_enabled);
        assert!(cfg.launch_bounce);
        assert!((cfg.max_zoom_scale - 2.20).abs() < 0.01);
        assert!(!cfg.tray_overflow_scrollable);
        assert_eq!(cfg.tray_overflow_fixed_count, 5);
        assert_eq!(cfg.tray_overflow_layout, TrayOverflowLayout::FixedColumns);
        assert!(cfg.show_bar_task_view && cfg.custom_search && cfg.custom_task_view);
        assert_eq!(cfg.bar_height, 48);
        assert_eq!(cfg.icon_size, 24.0);
        assert_eq!(cfg.icon_gap, 8.0);
        assert_eq!(cfg.start_pinned_cols, 6);
        assert_eq!(cfg.start_pinned_rows, 3);
        assert!(!cfg.show_bar_bluetooth);
        assert!(cfg.show_clock_seconds);
        assert_eq!(cfg.clock_time_format, "HH:mm:ss");

        cfg.language = LanguagePref::ZhCn;
        cfg.bar_style = BarStyle::FloatingDock;
        cfg.max_zoom_scale = 9.0;
        cfg.glass_opacity = -1.0;
        cfg.icon_size = 99.0;
        cfg.spring_response = 0.01;
        cfg.spring_bounce = 2.0;
        cfg.start_menu_layout = StartMenuLayout::Spacious;
        cfg.start_show_recent = false;
        cfg.start_highlight_new_apps = false;
        cfg.start_new_app_days = 99;
        cfg.start_show_recent_files = false;
        cfg.start_default_all_apps = true;
        cfg.start_show_search_bar = false;
        cfg.start_show_account_name = false;
        cfg.notif_badge_style = NotifBadgeStyle::Dot;
        cfg.notif_panel_width = 999;
        cfg.clock_single_line = true;
        cfg.calendar_panel_layout = CalendarPanelLayout::Expanded;

        let dir = crate::test_support::TempTestDir::new("batten_test_cfg_v3");
        let path = dir.path().join("config.toml");
        cfg.save_to(&path).expect("save config");
        let loaded = Config::load_from(&path);
        assert_eq!(loaded.language, LanguagePref::ZhCn);
        assert_eq!(loaded.bar_style, BarStyle::FloatingDock);
        assert!((loaded.max_zoom_scale - 2.20).abs() < 0.001);
        assert!((loaded.glass_opacity - 0.0).abs() < 0.001);
        assert!((loaded.icon_size - 44.0).abs() < 0.001);
        assert!((loaded.spring_response - 0.10).abs() < 0.001);
        assert!((loaded.spring_bounce - 0.45).abs() < 0.001);
        assert_eq!(loaded.start_menu_layout, StartMenuLayout::Spacious);
        assert!(!loaded.start_show_recent);
        assert!(!loaded.start_highlight_new_apps);
        assert_eq!(loaded.start_new_app_days, 30);
        assert!(!loaded.start_show_recent_files);
        assert!(loaded.start_default_all_apps);
        assert!(!loaded.start_show_search_bar);
        assert!(!loaded.start_show_account_name);
        assert_eq!(loaded.notif_badge_style, NotifBadgeStyle::Dot);
        assert_eq!(loaded.notif_panel_width, 520);
        assert!(loaded.clock_single_line);
        assert_eq!(loaded.calendar_panel_layout, CalendarPanelLayout::Expanded);
    }

    #[test]
    fn notif_history_limit_defaults_clamps_and_persists_unlimited() {
        let def = Config::default();
        assert_eq!(def.notif_history_limit, 300);

        let dir = crate::test_support::TempTestDir::new("batten_test_cfg_hist_limit");
        let path = dir.path().join("config.toml");

        let mut unlimited = def.clone();
        unlimited.notif_history_limit = 0;
        assert!(!def.approx_eq(&unlimited));
        unlimited.save_to(&path).expect("save unlimited");
        assert_eq!(Config::load_from(&path).notif_history_limit, 0);

        let mut too_small = def.clone();
        too_small.notif_history_limit = 10;
        too_small.save_to(&path).expect("save too small");
        assert_eq!(Config::load_from(&path).notif_history_limit, 50);

        let mut too_large = def.clone();
        too_large.notif_history_limit = 99999;
        too_large.save_to(&path).expect("save too large");
        assert_eq!(Config::load_from(&path).notif_history_limit, 10_000);

        let mut custom = def;
        custom.notif_history_limit = 1000;
        custom.save_to(&path).expect("save custom");
        assert_eq!(Config::load_from(&path).notif_history_limit, 1000);
    }

    #[test]
    fn component_scope_matches_win11_defaults_and_visibility() {
        let def = Config::default();
        assert_eq!(def.overflow_mode, TaskbarOverflowMode::OverflowMenu);
        assert!(def.tray_scope.visible_on(true) && !def.tray_scope.visible_on(false));
        assert!(def.ime_scope.visible_on(true) && !def.ime_scope.visible_on(false));
        assert!(def.qs_scope.visible_on(true) && !def.qs_scope.visible_on(false));
        assert!(def.notif_scope.visible_on(true) && !def.notif_scope.visible_on(false));
        assert!(def.search_scope.visible_on(true) && !def.search_scope.visible_on(false));
        assert!(def.show_desktop_scope.visible_on(true) && !def.show_desktop_scope.visible_on(false));
        assert!(def.clock_scope.visible_on(true) && def.clock_scope.visible_on(false));

        assert!(!ComponentScope::SecondaryOnly.visible_on(true));
        assert!(ComponentScope::SecondaryOnly.visible_on(false));
        assert!(!ComponentScope::Hidden.visible_on(true) && !ComponentScope::Hidden.visible_on(false));
    }

    #[test]
    fn new_spacing_dock_autohide_and_approx_eq_work() {
        let mut a = Config::default();
        assert!(a.aero_peek_enabled);
        assert!(a.run_as_admin);
        let mut b = a.clone();
        assert!(a.approx_eq(&b));
        b.glass_opacity += 0.0001;
        assert!(a.approx_eq(&b));
        b.dock_auto_width = false;
        assert!(!a.approx_eq(&b));

        a.thumb_hover_delay_ms = 5;
        a.tray_outer_gap = 99.0;
        a.tray_inner_gap = 0.0;
        a.dock_padding = 100.0;
        a.dock_corner_radius = 30.0;
        a.auto_hide_excluded_apps = vec![" Code.EXE ".into(), "code.exe".into(), " ".into()];
        let s = a.sanitized();
        assert_eq!(s.thumb_hover_delay_ms, 50);
        assert!((s.tray_outer_gap - 16.0).abs() < 0.01);
        assert!((s.tray_inner_gap - 2.0).abs() < 0.01);
        assert!((s.dock_padding - 28.0).abs() < 0.01);
        assert!((s.dock_corner_radius - 30.0).abs() < 0.01);
        assert_eq!(s.auto_hide_excluded_apps, vec!["code.exe".to_string()]);
    }

    #[test]
    fn adaptive_defaults_and_sys_monitor_config_round_trip() {
        let small = Config::default_for_logical_width(1366);
        assert_eq!(small.bar_height, 48);
        assert!((small.icon_size - 24.0).abs() < 0.01);
        assert!((small.dock_margin - 10.0).abs() < 0.01);
        assert!((small.max_zoom_scale - 2.20).abs() < 0.01);

        let mut cfg = Config::default_for_logical_width(2560);
        assert_eq!(cfg.bar_height, 48);
        assert!((cfg.icon_size - 24.0).abs() < 0.01);
        assert!((cfg.dock_margin - 12.0).abs() < 0.01);
        assert!((cfg.max_zoom_scale - 2.20).abs() < 0.01);
        assert!(cfg.sys_monitor_metrics.contains(&SysMonitorMetric::Cpu));
        assert!(cfg.sys_monitor_metrics.contains(&SysMonitorMetric::Gpu));
        assert!(cfg.sys_monitor_metrics.contains(&SysMonitorMetric::Network));
        cfg.sys_monitor_layout = SysMonitorLayout::Curves;
        cfg.sys_monitor_colored = false;
        cfg.sys_monitor_interval_ms = 120;
        cfg.sys_monitor_high_threshold = 99;
        cfg.sys_monitor_metrics = vec![
            SysMonitorMetric::Cpu,
            SysMonitorMetric::Cpu,
            SysMonitorMetric::Memory,
        ];
        let clean = cfg.sanitized();
        assert_eq!(clean.sys_monitor_interval_ms, 500);
        assert_eq!(clean.sys_monitor_high_threshold, 95);
        assert_eq!(clean.sys_monitor_layout, SysMonitorLayout::Curves);
        assert_eq!(
            clean.sys_monitor_metrics,
            vec![SysMonitorMetric::Cpu, SysMonitorMetric::Memory]
        );
    }

    #[test]
    fn sys_monitor_legacy_layout_aliases_deserialize_cleanly() {
        #[derive(Deserialize)]
        struct Wrap {
            sys_monitor_layout: SysMonitorLayout,
        }
        let a: Wrap = toml::from_str("sys_monitor_layout = \"two_row\"").unwrap();
        let b: Wrap = toml::from_str("sys_monitor_layout = \"single_line\"").unwrap();
        let c: Wrap = toml::from_str("sys_monitor_layout = \"minimal\"").unwrap();
        assert_eq!(a.sys_monitor_layout, SysMonitorLayout::Labels);
        assert_eq!(b.sys_monitor_layout, SysMonitorLayout::Capsules);
        assert_eq!(c.sys_monitor_layout, SysMonitorLayout::Figures);

        let full = toml::from_str::<Config>(
            "sys_monitor_layout = \"two_row\"\nsys_monitor_high_threshold = 75\nsys_monitor_net_bits = true\n",
        )
        .unwrap()
        .sanitized();
        assert_eq!(full.sys_monitor_layout, SysMonitorLayout::Labels);
        assert_eq!(full.sys_monitor_high_threshold, 75);
        assert!(full.sys_monitor_net_bits);
        assert_eq!(full.sys_monitor_metrics, default_sys_monitor_metrics());
    }

    #[test]
    fn atomic_save_creates_backup_and_recovers_corrupt_toml() {
        let temp_dir = crate::test_support::TempTestDir::new("batten_atomic_test");
        let dir = temp_dir.path().to_path_buf();
        let path = dir.join("config.toml");

        let mut cfg1 = Config::default();
        cfg1.bar_height = 54;
        cfg1.save_to(&path).expect("first atomic save");

        let mut cfg2 = cfg1.clone();
        cfg2.bar_height = 60;
        cfg2.save_to(&path).expect("overwrite with ReplaceFileW");
        assert!(path.with_extension("toml.bak").exists(), "backup file must exist after replace");

        // Corrupt main config and ensure load_from preserves .corrupt and recovers from .bak
        fs::write(&path, "invalid = [toml").unwrap();
        let recovered = Config::load_from(&path);
        assert!(path.with_extension("toml.corrupt").exists(), ".corrupt snapshot must be preserved");
        assert_eq!(recovered.bar_height, 54, "must recover valid backup");

        // Writing to a directory target must fail without clobbering existing contents
        assert!(cfg2.save_to(&dir).is_err());

        // Invalid UTF-8 recovers from .bak, preserves .corrupt raw bytes, and subsequent save preserves .bak
        fs::write(&path, &[0xFF, 0xFE, 0x00, 0x61]).unwrap();
        let rec_utf8 = Config::load_from(&path);
        assert_eq!(rec_utf8.bar_height, 54);
        assert_eq!(
            fs::read(path.with_extension("toml.corrupt")).unwrap(),
            vec![0xFF, 0xFE, 0x00, 0x61]
        );
        let mut cfg3 = rec_utf8.clone();
        cfg3.bar_height = 58;
        cfg3.save_to(&path).expect("save over corrupt main succeeds");
        let bak_after = fs::read_to_string(path.with_extension("toml.bak")).unwrap();
        let parsed_bak: Config = toml::from_str(&bak_after).unwrap();
        assert_eq!(parsed_bak.bar_height, 54, "saving over corrupt main must not overwrite valid .bak");

        // Subsequent save over a newly corrupted main file must overwrite stale `.corrupt` with latest raw bytes and keep `.bak`.
        let corrupt2 = b"broken_v2 = [";
        fs::write(&path, corrupt2).unwrap();
        let mut cfg4 = cfg3.clone();
        cfg4.bar_height = 56;
        cfg4.save_to(&path).expect("save over second corrupt main succeeds");
        assert_eq!(fs::read(path.with_extension("toml.corrupt")).unwrap(), corrupt2);
        let bak_after2: Config =
            toml::from_str(&fs::read_to_string(path.with_extension("toml.bak")).unwrap()).unwrap();
        assert_eq!(bak_after2.bar_height, 54);

        // Missing main file recovers from .bak while keeping .bak intact
        fs::remove_file(&path).unwrap();
        let rec_missing = Config::load_from(&path);
        assert_eq!(rec_missing.bar_height, 54);
        assert!(path.with_extension("toml.bak").exists());

        // Non-finite floats in TOML reset cleanly to defaults
        let nan_toml = "max_zoom_scale = nan\nspring_response = inf\n";
        fs::write(&path, nan_toml).unwrap();
        let rec_nan = Config::load_from(&path);
        assert!(rec_nan.max_zoom_scale.is_finite());
        assert!(rec_nan.spring_response.is_finite());
        assert!((rec_nan.max_zoom_scale - Config::default().max_zoom_scale).abs() < 1e-4);

        // Legacy TOML missing newer fields loads cleanly with Mica & Native defaults
        let legacy_toml = "bar_height = 50\nshow_bar_search = false\nwindow_anim_style = \"fluent_fade\"\n";
        fs::write(&path, legacy_toml).unwrap();
        let rec_legacy = Config::load_from(&path);
        assert_eq!(rec_legacy.bar_height, 50);
        assert!(!rec_legacy.show_bar_search);
        assert_eq!(rec_legacy.material, BackdropMaterial::Mica);
        assert_eq!(rec_legacy.window_anim_style, WindowAnimStyle::Native);
        assert_eq!(rec_legacy.tray_overflow_layout, TrayOverflowLayout::FixedColumns);
        assert_eq!(rec_legacy.tray_overflow_fixed_count, 5);
        assert!(!rec_legacy.tray_overflow_scrollable);
    }

    #[test]
    fn glass_presets_and_new_glass_fields_sanitize_and_roundtrip() {
        let mut cfg = Config::default();
        assert_eq!(cfg.glass_tint, GlassTintPreset::Auto);

        cfg.apply_material_preset(BackdropMaterial::LiquidGlass);
        assert_eq!(cfg.material, BackdropMaterial::LiquidGlass);
        assert!((cfg.glass_opacity - 0.05).abs() < 1e-4);
        assert!((cfg.glass_blur - 0.45).abs() < 1e-4);
        assert!((cfg.glass_refraction - 0.68).abs() < 1e-4);
        assert!((cfg.dock_highlight_strength - 0.80).abs() < 1e-4);

        let mut frosted = cfg.clone();
        frosted.apply_material_preset(BackdropMaterial::Acrylic);
        assert_eq!(frosted.material, BackdropMaterial::Acrylic);
        assert!((frosted.glass_opacity - 0.20).abs() < 1e-4);
        assert!(frosted.glass_opacity > cfg.glass_opacity);
        assert!(frosted.glass_blur > cfg.glass_blur);
        assert!(frosted.glass_refraction < cfg.glass_refraction);
        assert!(frosted.dock_highlight_strength < cfg.dock_highlight_strength);
        assert!(!cfg.approx_eq(&frosted));

        let mut changed = cfg.clone();
        changed.glass_blur = 0.90;
        assert!(!cfg.approx_eq(&changed));
        changed = cfg.clone();
        changed.glass_refraction = 0.15;
        assert!(!cfg.approx_eq(&changed));
        changed = cfg.clone();
        changed.glass_tint = GlassTintPreset::CoolBlue;
        assert!(!cfg.approx_eq(&changed));

        cfg.glass_opacity = 0.0;
        cfg.glass_blur = f32::NAN;
        cfg.glass_refraction = 3.5;
        cfg.bar_height = 68;
        cfg.dock_corner_radius = 34.0;
        let clean = cfg.sanitized();
        assert!((clean.glass_opacity - 0.0).abs() < 1e-5);
        assert!((clean.glass_blur - Config::default().glass_blur).abs() < 1e-4);
        assert!((clean.glass_refraction - 1.0).abs() < 1e-4);
        assert_eq!(clean.bar_height, 68);
        assert!((clean.dock_corner_radius - 34.0).abs() < 1e-4);
    }

    #[test]
    fn hotkey_config_win_n_and_win_space_defaults_recommended_and_roundtrip() {
        let def = HotkeyConfig::disabled();
        assert_eq!(def, HotkeyConfig::default());
        assert!(!def.intercept_win_n);
        assert!(!def.intercept_win_space);
        assert!(!def.any_active());

        let native = HotkeyConfig::native_replacement();
        assert!(native.intercept_win_a);
        assert!(native.intercept_win_n);
        assert!(native.intercept_win_space);
        assert!(native.intercept_win_key);
        assert!(native.intercept_win_s);
        assert!(native.intercept_win_tab);
        assert!(native.emergency_restore_hotkey);
        assert!(native.launcher_hotkey.is_none());
        assert!(native.qs_hotkey.is_none());
        assert!(native.any_active());

        let rec = HotkeyConfig::recommended();
        assert!(rec.intercept_win_n);
        assert!(rec.intercept_win_space);
        assert!(rec.launcher_hotkey.is_some());
        assert!(rec.any_active());

        let mut only_n = HotkeyConfig::default();
        only_n.intercept_win_n = true;
        assert!(only_n.any_active());

        let mut only_space = HotkeyConfig::default();
        only_space.intercept_win_space = true;
        assert!(only_space.any_active());

        let mut cfg = Config::default();
        cfg.hotkeys = rec;
        let parsed = crate::test_support::config_roundtrip(&cfg);
        assert!(parsed.hotkeys.intercept_win_n);
        assert!(parsed.hotkeys.intercept_win_space);
    }

    #[test]
    fn update_route_and_preferences_roundtrip_and_default_safely() {
        let def = Config::default();
        assert!(def.update_auto_check);
        assert!(def.update_notify_new);
        assert!(def.update_show_notes_after);
        assert_eq!(def.update_channel, UpdateChannel::Stable);
        assert_eq!(def.update_route, UpdateRoute::Auto);
        assert_eq!(def.update_proxy, "https://gh-proxy.com/");

        let parsed = assert_modified_roundtrip(&def, |c| {
            c.update_notify_new = false;
            c.update_show_notes_after = false;
            c.update_route = UpdateRoute::ProxyOnly;
            c.update_proxy = "https://ghfast.top/".to_string();
        });
        assert!(!parsed.update_notify_new);
        assert!(!parsed.update_show_notes_after);
        assert_eq!(parsed.update_route, UpdateRoute::ProxyOnly);
        assert_eq!(parsed.update_proxy, "https://ghfast.top/");

        let mut blank_proxy = parsed;
        blank_proxy.update_proxy = "   ".to_string();
        assert_eq!(blank_proxy.sanitized().update_proxy, "https://gh-proxy.com/");
    }

    #[test]
    fn middle_click_settings_roundtrip_and_default_safely() {
        let def = Config::default();
        assert_eq!(def.taskbar_middle_click, MiddleClickAction::LaunchNew);
        assert!(def.middle_click_thumb_close);
        assert!(def.middle_click_qs_mute);
        assert!(def.confirm_end_task);

        let parsed = assert_modified_roundtrip(&def, |c| {
            c.taskbar_middle_click = MiddleClickAction::MinimizeOrRestore;
            c.middle_click_thumb_close = false;
            c.middle_click_qs_mute = false;
            c.confirm_end_task = false;
        });
        assert_eq!(parsed.taskbar_middle_click, MiddleClickAction::MinimizeOrRestore);
        assert!(!parsed.middle_click_thumb_close);
        assert!(!parsed.middle_click_qs_mute);
        assert!(!parsed.confirm_end_task);

        let legacy: Config = toml::from_str("").expect("deserialize legacy config");
        assert!(legacy.confirm_end_task);
    }

    #[test]
    fn multi_window_click_settings_roundtrip_and_default_safely() {
        let def = Config::default();
        assert_eq!(def.taskbar_multi_window_click, MultiWindowClickAction::SmartToggle);

        for variant in [
            MultiWindowClickAction::SmartToggle,
            MultiWindowClickAction::ShowThumbnails,
            MultiWindowClickAction::CycleWindows,
        ] {
            let mut custom = def.clone();
            custom.taskbar_multi_window_click = variant;
            assert_eq!(def.approx_eq(&custom), variant == MultiWindowClickAction::SmartToggle);
            assert_eq!(crate::test_support::config_roundtrip(&custom).taskbar_multi_window_click, variant);
        }

        let parsed_default: Config = toml::from_str("theme_mode = \"system\"").expect("deserialize");
        assert_eq!(parsed_default.taskbar_multi_window_click, MultiWindowClickAction::SmartToggle);
    }

    #[test]
    fn scroll_volume_setting_defaults_true_and_roundtrips() {
        let def = Config::default();
        assert!(def.scroll_volume_enabled);
        let parsed = assert_modified_roundtrip(&def, |c| c.scroll_volume_enabled = false);
        assert!(!parsed.scroll_volume_enabled);
        let omitted: Config = toml::from_str("").expect("deserialize empty config");
        assert!(omitted.scroll_volume_enabled);
    }

    #[test]
    fn ime_order_defaults_empty_and_roundtrips() {
        let def = Config::default();
        assert!(def.ime_order.is_empty());
        let expected = vec![
            "kbd:0409:04090409".to_string(),
            "tip:0804:{4FDCA82D-E923-49BF-9E75-BB906B93B8BB}{8119F8E0-CF81-423B-9189-C0D7374324B3}".to_string(),
        ];
        let parsed = assert_modified_roundtrip(&def, |c| c.ime_order = expected.clone());
        assert_eq!(parsed.ime_order, expected);
    }

    #[test]
    fn ime_hidden_in_win_space_defaults_empty_sanitizes_and_roundtrips() {
        let def = Config::default();
        assert!(def.ime_hidden_in_win_space.is_empty());
        let mut custom = def.clone();
        custom.ime_hidden_in_win_space = vec![
            " tip:0804:{9D2B2E2B-3C93-4D2F-9D35-6EEB85F0D2B0}{2B4D4B3A-4D4F-4C0A-8E66-7F771A2B9C10} ".to_string(),
            "TIP:0804:{9D2B2E2B-3C93-4D2F-9D35-6EEB85F0D2B0}{2B4D4B3A-4D4F-4C0A-8E66-7F771A2B9C10}".to_string(),
            "".to_string(),
        ];
        custom = custom.sanitized();
        assert_eq!(custom.ime_hidden_in_win_space.len(), 1);
        assert!(!def.approx_eq(&custom));
        assert_eq!(crate::test_support::config_roundtrip(&custom).ime_hidden_in_win_space, custom.ime_hidden_in_win_space);
    }

    #[test]
    fn flyout_material_defaults_follow_taskbar_and_independent_override_sanitizes() {
        let mut cfg = Config::default();
        cfg.apply_material_preset(BackdropMaterial::LiquidGlass);
        cfg.glass_opacity = 0.44;
        cfg.glass_blur = 0.69;
        assert!(!cfg.flyout_material_independent);
        assert_eq!(cfg.effective_flyout_material(), BackdropMaterial::LiquidGlass);
        assert!((cfg.effective_flyout_glass_opacity() - 0.44).abs() < 1e-4);
        assert!((cfg.effective_flyout_glass_blur() - 0.69).abs() < 1e-4);

        cfg.flyout_material_independent = true;
        cfg.apply_flyout_material_preset(BackdropMaterial::Acrylic);
        assert_eq!(cfg.effective_flyout_material(), BackdropMaterial::Acrylic);
        assert!((cfg.effective_flyout_glass_opacity() - 0.68).abs() < 1e-4);
        assert!((cfg.effective_flyout_glass_blur() - 0.90).abs() < 1e-4);

        cfg.flyout_glass_opacity = f32::NAN;
        cfg.flyout_glass_blur = 2.4;
        let clean = cfg.sanitized();
        assert!((clean.flyout_glass_opacity - Config::default().flyout_glass_opacity).abs() < 1e-4);
        assert!((clean.flyout_glass_blur - 1.0).abs() < 1e-4);
    }

    #[test]
    fn taskbar_and_tray_notification_effects_default_to_breathe_and_degrade_when_animations_off() {
        let def = Config::default();
        assert_eq!(def.notification_icon_effect, NotificationIconEffect::Flash);
        assert_eq!(def.taskbar_alert_style, TaskbarAlertStyle::Glow);
        assert_eq!(def.tray_notification_effect, TrayNotificationEffect::Breathe);
        assert!(def.tray_replaces_native_blink());

        let parsed_breathe: Config =
            toml::from_str("tray_notification_effect = 'breathe'").expect("parse breathe effect");
        assert_eq!(parsed_breathe.tray_notification_effect, TrayNotificationEffect::Breathe);
        assert!(parsed_breathe.tray_replaces_native_blink());

        let parsed_native: Config =
            toml::from_str("tray_notification_effect = 'native_blink'").expect("parse native_blink effect");
        assert_eq!(parsed_native.tray_notification_effect, TrayNotificationEffect::NativeBlink);
        assert!(!parsed_native.tray_replaces_native_blink());

        let parsed: Config =
            toml::from_str("notification_icon_effect = 'highlight'\ntray_notification_effect = 'bounce'")
                .expect("parse notification alert fields");
        assert_eq!(parsed.notification_icon_effect, NotificationIconEffect::Flash);
        assert_eq!(parsed.taskbar_alert_style, TaskbarAlertStyle::Glow);
        assert_eq!(parsed.tray_notification_effect, TrayNotificationEffect::Bounce);
        assert!(parsed.tray_replaces_native_blink());

        let soft: Config =
            toml::from_str("taskbar_alert_style = 'soft_plate'").expect("parse soft_plate alert style");
        assert_eq!(soft.taskbar_alert_style, TaskbarAlertStyle::SoftPlate);
        let badge: Config =
            toml::from_str("taskbar_alert_style = 'badge'").expect("parse badge alert style");
        assert_eq!(badge.taskbar_alert_style, TaskbarAlertStyle::Badge);

        let mut static_cfg = parsed.clone();
        static_cfg.notification_icon_effect = NotificationIconEffect::Bounce;
        static_cfg.animations_enabled = false;
        assert_eq!(static_cfg.effective_notification_icon_effect(), NotificationIconEffect::Flash);
        assert_eq!(static_cfg.effective_tray_notification_effect(), TrayNotificationEffect::Flash);
        assert!(static_cfg.tray_replaces_native_blink());

        let mut breathe_off = def.clone();
        breathe_off.animations_enabled = false;
        assert_eq!(breathe_off.effective_tray_notification_effect(), TrayNotificationEffect::Flash);
        assert!(breathe_off.tray_replaces_native_blink());

        let mut changed = def.clone();
        changed.tray_notification_effect = TrayNotificationEffect::Flash;
        assert!(!def.approx_eq(&changed));
        let mut style_changed = def.clone();
        style_changed.taskbar_alert_style = TaskbarAlertStyle::Badge;
        assert!(!def.approx_eq(&style_changed));
    }

    #[test]
    fn secondary_magnification_defaults_persists_and_resolves_per_monitor() {
        let def = Config::default();
        assert!(def.magnification_enabled);
        assert!(def.secondary_magnification_enabled);
        assert!(def.effective_magnification_enabled(true));
        assert!(def.effective_magnification_enabled(false));

        let legacy: Config = toml::from_str("magnification_enabled = true").expect("parse legacy config");
        assert!(legacy.secondary_magnification_enabled);
        assert!(legacy.effective_magnification_enabled(true));
        assert!(legacy.effective_magnification_enabled(false));

        let parsed: Config = toml::from_str("magnification_enabled = true\nsecondary_magnification_enabled = false")
            .expect("parse disabled secondary zoom");
        assert!(!parsed.secondary_magnification_enabled);
        assert!(parsed.effective_magnification_enabled(true));
        assert!(!parsed.effective_magnification_enabled(false));

        let mut master_off = parsed.clone();
        master_off.magnification_enabled = false;
        master_off.secondary_magnification_enabled = true;
        assert!(!master_off.effective_magnification_enabled(true));
        assert!(!master_off.effective_magnification_enabled(false));

        let mut changed = def.clone();
        changed.secondary_magnification_enabled = false;
        assert!(!def.approx_eq(&changed));
    }

    #[test]
    fn native_taskbar_prefs_parses_registry_values_and_keeps_clock_seconds_default() {
        let mut stuck_top_autohide = [0u8; 48];
        stuck_top_autohide[8] = 0x03; // bit 0 => auto-hide ON
        stuck_top_autohide[12] = 1; // Top edge

        let prefs = NativeTaskbarPrefs::from_raw(
            Some(0),
            Some(0),
            Some(0),
            Some(0),
            Some(2),
            Some(&stuck_top_autohide),
        );
        assert_eq!(prefs.icon_align, Some(IconAlign::Left));
        assert_eq!(prefs.show_bar_search, Some(false));
        assert_eq!(prefs.show_bar_task_view, Some(false));
        assert_eq!(prefs.multi_monitor_mode, Some(MultiMonitorMode::PrimaryOnly));
        assert_eq!(prefs.window_scope, Some(WindowScope::OwnMonitor));
        assert_eq!(prefs.auto_hide, Some(true));
        assert_eq!(prefs.bar_edge, Some(BarEdge::Top));

        let mut cfg = Config::default();
        cfg.apply_native_taskbar_prefs(&prefs);
        assert_eq!(cfg.icon_align, IconAlign::Left);
        assert!(!cfg.show_bar_search);
        assert!(!cfg.show_bar_task_view);
        assert_eq!(cfg.multi_monitor_mode, MultiMonitorMode::PrimaryOnly);
        assert_eq!(cfg.window_scope, WindowScope::OwnMonitor);
        assert!(cfg.auto_hide);
        assert_eq!(cfg.bar_edge, BarEdge::Top);
        // Clock seconds stay enabled by default regardless of native registry prefs
        assert!(cfg.show_clock_seconds);
        assert_eq!(cfg.clock_time_format, "HH:mm:ss");

        let mut stuck_bottom_fixed = [0u8; 48];
        stuck_bottom_fixed[8] = 0x02;
        stuck_bottom_fixed[12] = 3; // Bottom edge
        let prefs2 = NativeTaskbarPrefs::from_raw(
            Some(1),
            Some(2),
            Some(1),
            Some(1),
            Some(0),
            Some(&stuck_bottom_fixed),
        );
        assert_eq!(prefs2.icon_align, Some(IconAlign::Center));
        assert_eq!(prefs2.show_bar_search, Some(true));
        assert_eq!(prefs2.show_bar_task_view, Some(true));
        assert_eq!(prefs2.multi_monitor_mode, Some(MultiMonitorMode::AllMonitors));
        assert_eq!(prefs2.window_scope, Some(WindowScope::AllBars));
        assert_eq!(prefs2.auto_hide, Some(false));
        assert_eq!(prefs2.bar_edge, Some(BarEdge::Bottom));

        // Left / Right edges parse cleanly; unknown values and truncated buffers are ignored cleanly
        let mut stuck_left_side = [0u8; 48];
        stuck_left_side[8] = 0x00;
        stuck_left_side[12] = 0; // Left edge
        let parsed_left = NativeTaskbarPrefs::from_raw(
            Some(9),
            None,
            None,
            None,
            Some(99),
            Some(&stuck_left_side),
        );
        assert_eq!(parsed_left.icon_align, None);
        assert_eq!(parsed_left.window_scope, None);
        assert_eq!(parsed_left.auto_hide, Some(false));
        assert_eq!(parsed_left.bar_edge, Some(BarEdge::Left));

        let mut stuck_right_side = [0u8; 48];
        stuck_right_side[8] = 0x00;
        stuck_right_side[12] = 2; // Right edge
        assert_eq!(
            NativeTaskbarPrefs::from_raw(None, None, None, None, None, Some(&stuck_right_side)).bar_edge,
            Some(BarEdge::Right)
        );

        let mut stuck_unknown_edge = [0u8; 48];
        stuck_unknown_edge[12] = 9;
        assert_eq!(
            NativeTaskbarPrefs::from_raw(None, None, None, None, None, Some(&stuck_unknown_edge)).bar_edge,
            None
        );

        let truncated = NativeTaskbarPrefs::from_raw(None, None, None, None, None, Some(&[0u8; 12]));
        assert_eq!(truncated, NativeTaskbarPrefs::default());
    }

    #[test]
    fn notif_takeover_and_banner_theme_deserialize_with_backward_compat_and_clamp() {
        let legacy_toml = r#"
            bar_height = 44
            dnd_enabled = true
        "#;
        let loaded: Config = toml::from_str(legacy_toml).expect("legacy config should parse");
        assert!(!loaded.notif_takeover_enabled);
        assert_eq!(loaded.notif_takeover_mode, NotifTakeoverMode::Auto);
        assert_eq!(loaded.notif_takeover_sound_preset, NotifSoundPreset::SoftChime);
        assert!(loaded.notif_takeover_custom_sound_path.is_empty());
        assert_eq!(loaded.notif_banner_preset, NotifBannerPreset::FluentGlass);
        assert_eq!(loaded.notif_banner_width, 384);
        assert_eq!(loaded.notif_banner_max_visible, 3);
        assert!(loaded.notif_banner_squircle);
        assert!(loaded.notif_banner_otp_detect);

        let mut dirty = Config::default();
        dirty.notif_banner_width = 999;
        dirty.notif_banner_radius = 100.0;
        dirty.notif_banner_opacity = 0.05;
        dirty.notif_banner_max_visible = 99;
        dirty.notif_banner_duration_ms = 200;
        dirty.notif_banner_otp_duration_ms = 99999;
        dirty.notif_banner_blocked_apps = vec!["".into(), "  ".into(), "demo.app".into()];
        let clean = dirty.sanitized();
        assert_eq!(clean.notif_banner_width, 520);
        assert!((clean.notif_banner_radius - 32.0).abs() < 1e-3);
        assert!((clean.notif_banner_opacity - 0.35).abs() < 1e-3);
        assert_eq!(clean.notif_banner_max_visible, 5);
        assert_eq!(clean.notif_banner_duration_ms, 2000);
        assert_eq!(clean.notif_banner_otp_duration_ms, 20000);
        assert_eq!(clean.notif_banner_blocked_apps, vec!["demo.app"]);
    }

    #[test]
    fn smart_dodge_maximized_remote_and_game_mode_config_compat() {
        let legacy_ah: Config = toml::from_str("auto_hide = true").unwrap();
        assert_eq!(legacy_ah.effective_auto_hide_mode(), AutoHideMode::Always);
        assert!(legacy_ah.is_auto_hide_active());

        let dodge: Config = toml::from_str(r#"auto_hide_mode = "dodge_windows""#).unwrap();
        assert_eq!(dodge.effective_auto_hide_mode(), AutoHideMode::DodgeWindows);
        assert!(dodge.is_auto_hide_active());
        let cleaned = dodge.clone().sanitized();
        assert!(cleaned.auto_hide);

        let mut mod_cfg = Config::default();
        mod_cfg.maximized_bar_style = MaximizedBarStyle::SnapToEdge;
        assert!(!Config::default().approx_eq(&mod_cfg));

        mod_cfg = Config::default();
        mod_cfg.remote_compat_mode = RemoteCompatMode::Always;
        assert!(!Config::default().approx_eq(&mod_cfg));

        mod_cfg = Config::default();
        mod_cfg.game_mode_suspend_hooks = true;
        assert!(!Config::default().approx_eq(&mod_cfg));

        assert!(!Config::resolve_remote_compat_active(RemoteCompatMode::Auto, false));
        assert!(Config::resolve_remote_compat_active(RemoteCompatMode::Auto, true));
        assert!(Config::resolve_remote_compat_active(RemoteCompatMode::Always, false));
        assert!(!Config::resolve_remote_compat_active(RemoteCompatMode::Off, true));
    }

    #[test]
    fn notif_sound_preset_and_custom_path_roundtrip_and_compare() {
        let def = Config::default();
        let parsed = assert_modified_roundtrip(&def, |c| {
            c.notif_takeover_sound_preset = NotifSoundPreset::Custom;
            c.notif_takeover_custom_sound_path = r"C:\Sounds\chime.wav".to_string();
        });
        assert_eq!(parsed.notif_takeover_sound_preset, NotifSoundPreset::Custom);
        assert_eq!(parsed.notif_takeover_custom_sound_path, r"C:\Sounds\chime.wav");

        for preset in [
            NotifSoundPreset::Pebble,
            NotifSoundPreset::NatureBirds,
            NotifSoundPreset::AnimalRainforest,
            NotifSoundPreset::AnimalSavanna,
            NotifSoundPreset::AnimalAustralia,
            NotifSoundPreset::AnimalArctic,
        ] {
            let rt = assert_modified_roundtrip(&def, |c| {
                c.notif_takeover_sound_preset = preset;
            });
            assert_eq!(rt.notif_takeover_sound_preset, preset);
        }

        for (raw, expected) in [
            ("soft_chime", NotifSoundPreset::SoftChime),
            ("water_drop", NotifSoundPreset::WaterDrop),
            ("crystal", NotifSoundPreset::Crystal),
            ("marimba", NotifSoundPreset::Marimba),
            ("double_bell", NotifSoundPreset::DoubleBell),
            ("system_default", NotifSoundPreset::SystemDefault),
            ("custom", NotifSoundPreset::Custom),
        ] {
            let toml_str = format!("notif_takeover_sound_preset = \"{raw}\"");
            let loaded: Config = toml::from_str(&toml_str).expect("legacy preset should parse");
            assert_eq!(loaded.notif_takeover_sound_preset, expected);
        }
    }
}
