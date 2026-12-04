use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

use crate::config::{Config, SysMonitorLayout, SysMonitorMetric};
use crate::i18n::{strings, Lang};
use crate::render::{
    draw_sparkline_area, draw_text, fill_circle, fill_round_rect, stroke_round_rect, RenderEngine,
    Rgba,
};
use crate::services::SystemState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceGroup {
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
    Battery,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonitorUiGroup {
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
    Other,
}

impl MonitorUiGroup {
    pub const ALL: [Self; 6] = [
        Self::Cpu,
        Self::Memory,
        Self::Gpu,
        Self::Disk,
        Self::Network,
        Self::Other,
    ];

    pub fn from_metric(metric: SysMonitorMetric) -> Self {
        match metric {
            SysMonitorMetric::Cpu
            | SysMonitorMetric::CpuPower
            | SysMonitorMetric::CpuTemp
            | SysMonitorMetric::CpuClock => Self::Cpu,
            SysMonitorMetric::Memory | SysMonitorMetric::MemoryUsed => Self::Memory,
            SysMonitorMetric::Gpu
            | SysMonitorMetric::GpuPower
            | SysMonitorMetric::GpuTemp
            | SysMonitorMetric::GpuVram
            | SysMonitorMetric::GpuClock
            | SysMonitorMetric::GpuFan => Self::Gpu,
            SysMonitorMetric::Disk | SysMonitorMetric::DiskActive => Self::Disk,
            SysMonitorMetric::Network => Self::Network,
            SysMonitorMetric::Battery | SysMonitorMetric::Uptime => Self::Other,
        }
    }

    pub fn metrics(self) -> &'static [SysMonitorMetric] {
        match self {
            Self::Cpu => &[
                SysMonitorMetric::Cpu,
                SysMonitorMetric::CpuPower,
                SysMonitorMetric::CpuTemp,
                SysMonitorMetric::CpuClock,
            ],
            Self::Memory => &[SysMonitorMetric::Memory, SysMonitorMetric::MemoryUsed],
            Self::Gpu => &[
                SysMonitorMetric::Gpu,
                SysMonitorMetric::GpuPower,
                SysMonitorMetric::GpuTemp,
                SysMonitorMetric::GpuVram,
                SysMonitorMetric::GpuClock,
                SysMonitorMetric::GpuFan,
            ],
            Self::Disk => &[SysMonitorMetric::Disk, SysMonitorMetric::DiskActive],
            Self::Network => &[SysMonitorMetric::Network],
            Self::Other => &[SysMonitorMetric::Battery, SysMonitorMetric::Uptime],
        }
    }

    pub fn tone(self) -> MonitorTone {
        match self {
            Self::Cpu => MonitorTone::Cpu,
            Self::Memory => MonitorTone::Memory,
            Self::Gpu => MonitorTone::Gpu,
            Self::Disk => MonitorTone::Disk,
            Self::Network => MonitorTone::Network,
            Self::Other => MonitorTone::Battery,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonitorTone {
    Plain,
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
    Battery,
}

pub fn metric_device_group(metric: SysMonitorMetric) -> DeviceGroup {
    match metric {
        SysMonitorMetric::Cpu
        | SysMonitorMetric::CpuPower
        | SysMonitorMetric::CpuTemp
        | SysMonitorMetric::CpuClock => DeviceGroup::Cpu,
        SysMonitorMetric::Memory | SysMonitorMetric::MemoryUsed => DeviceGroup::Memory,
        SysMonitorMetric::Gpu
        | SysMonitorMetric::GpuPower
        | SysMonitorMetric::GpuTemp
        | SysMonitorMetric::GpuVram
        | SysMonitorMetric::GpuClock
        | SysMonitorMetric::GpuFan => DeviceGroup::Gpu,
        SysMonitorMetric::Disk | SysMonitorMetric::DiskActive => DeviceGroup::Disk,
        SysMonitorMetric::Network => DeviceGroup::Network,
        SysMonitorMetric::Battery => DeviceGroup::Battery,
        SysMonitorMetric::Uptime => DeviceGroup::System,
    }
}

pub fn metric_tone(metric: SysMonitorMetric) -> MonitorTone {
    match metric_device_group(metric) {
        DeviceGroup::Cpu => MonitorTone::Cpu,
        DeviceGroup::Memory => MonitorTone::Memory,
        DeviceGroup::Gpu => MonitorTone::Gpu,
        DeviceGroup::Disk => MonitorTone::Disk,
        DeviceGroup::Network => MonitorTone::Network,
        DeviceGroup::Battery => MonitorTone::Battery,
        DeviceGroup::System => MonitorTone::Plain,
    }
}

pub struct MonitorColors {
    pub ink: Rgba,
    pub high: Rgba,
    pub name_alpha: f32,
    pub unit_alpha: f32,
    pub tile_fill: Rgba,
    pub pill_fill: Rgba,
    pub curve_fill_alpha: f32,
    pub curve_line_alpha: f32,
    pub dark_backdrop: bool,
    pub colored: bool,
}

impl MonitorColors {
    pub fn for_backdrop(dark_backdrop: bool, colored: bool) -> Self {
        if dark_backdrop {
            Self {
                ink: Rgba::new(255, 255, 255, 1.0),
                high: Rgba::new(244, 180, 70, 1.0),
                name_alpha: 0.84,
                unit_alpha: 0.74,
                tile_fill: Rgba::new(255, 255, 255, 0.08),
                pill_fill: Rgba::new(255, 255, 255, 0.10),
                curve_fill_alpha: 0.24,
                curve_line_alpha: 0.92,
                dark_backdrop,
                colored,
            }
        } else {
            Self {
                ink: Rgba::new(12, 14, 18, 1.0),
                high: Rgba::new(186, 102, 0, 1.0),
                name_alpha: 0.82,
                unit_alpha: 0.72,
                tile_fill: Rgba::new(0, 0, 0, 0.05),
                pill_fill: Rgba::new(0, 0, 0, 0.065),
                curve_fill_alpha: 0.16,
                curve_line_alpha: 0.82,
                dark_backdrop,
                colored,
            }
        }
    }

    pub fn tone_rgb(&self, tone: MonitorTone) -> Rgba {
        if !self.colored {
            return self.ink;
        }
        if self.dark_backdrop {
            match tone {
                MonitorTone::Plain => self.ink,
                MonitorTone::Cpu => Rgba::new(70, 207, 244, 1.0),
                MonitorTone::Memory => Rgba::new(155, 140, 255, 1.0),
                MonitorTone::Gpu => Rgba::new(255, 122, 168, 1.0),
                MonitorTone::Disk => Rgba::new(244, 180, 70, 1.0),
                MonitorTone::Network => Rgba::new(79, 209, 139, 1.0),
                MonitorTone::Battery => Rgba::new(163, 214, 92, 1.0),
            }
        } else {
            match tone {
                MonitorTone::Plain => self.ink,
                MonitorTone::Cpu => Rgba::new(10, 139, 189, 1.0),
                MonitorTone::Memory => Rgba::new(106, 82, 236, 1.0),
                MonitorTone::Gpu => Rgba::new(214, 51, 108, 1.0),
                MonitorTone::Disk => Rgba::new(194, 122, 0, 1.0),
                MonitorTone::Network => Rgba::new(31, 157, 85, 1.0),
                MonitorTone::Battery => Rgba::new(79, 138, 16, 1.0),
            }
        }
    }
}

/// Argus's figure/unit splitter: digits, `.`, `,`, and `—` form the figure;
/// trailing non-digit suffix forms the quieter unit. Multi-number values such
/// as `"2d 5h"` stay whole.
pub fn split_figure_unit(value: &str) -> (&str, &str) {
    let at = value
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '—')))
        .unwrap_or(value.len());
    let (figure, unit) = value.split_at(at);
    if unit.chars().any(|c| c.is_ascii_digit()) {
        (value, "")
    } else {
        (figure, unit)
    }
}

pub fn format_rate(bps: u64, bits: bool) -> String {
    if bits {
        let bits_ps = bps as f64 * 8.0;
        if bits_ps < 1_000.0 {
            format!("{bits_ps:.0} bps")
        } else if bits_ps < 1_000_000.0 {
            format!("{:.0} Kbps", bits_ps / 1_000.0)
        } else if bits_ps < 1_000_000_000.0 {
            format!("{:.1} Mbps", bits_ps / 1_000_000.0)
        } else {
            format!("{:.2} Gbps", bits_ps / 1_000_000_000.0)
        }
    } else if bps < 1024 {
        format!("{bps} B/s")
    } else if bps < 1024 * 1024 {
        format!("{} KB/s", (bps + 512) / 1024)
    } else if bps < 1024 * 1024 * 1024 {
        format!("{:.1} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB/s", bps as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub fn format_uptime_compact(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

#[derive(Clone, Debug)]
pub struct MonitorSubRow {
    pub mark: &'static str,
    pub value: String,
    pub widest: &'static str,
}

#[derive(Clone, Debug)]
pub enum MonitorItemKind {
    Single {
        label: &'static str,
        short_after_same: &'static str,
        value: String,
        widest: &'static str,
        high: bool,
    },
    Pair {
        rows: [MonitorSubRow; 2],
    },
}

#[derive(Clone, Debug)]
pub struct MonitorItem<'a> {
    pub group: DeviceGroup,
    pub tone: MonitorTone,
    pub kind: MonitorItemKind,
    pub history: &'a [f32],
}

impl<'a> MonitorItem<'a> {
    fn display_label(&self, prev_group: Option<DeviceGroup>, prefer_short: bool) -> &'static str {
        match &self.kind {
            MonitorItemKind::Single {
                label,
                short_after_same,
                ..
            } => {
                if prefer_short && prev_group == Some(self.group) {
                    short_after_same
                } else {
                    label
                }
            }
            MonitorItemKind::Pair { .. } => "",
        }
    }
}

pub fn metric_display_name(metric: SysMonitorMetric, lang: Lang) -> &'static str {
    let s = strings(lang);
    match metric {
        SysMonitorMetric::Cpu => s.mon_metric_cpu,
        SysMonitorMetric::CpuPower => s.mon_metric_cpu_power,
        SysMonitorMetric::CpuTemp => s.mon_metric_cpu_temp,
        SysMonitorMetric::CpuClock => s.mon_metric_cpu_clock,
        SysMonitorMetric::Gpu => s.mon_metric_gpu,
        SysMonitorMetric::GpuPower => s.mon_metric_gpu_power,
        SysMonitorMetric::GpuTemp => s.mon_metric_gpu_temp,
        SysMonitorMetric::GpuVram => s.mon_metric_gpu_vram,
        SysMonitorMetric::GpuClock => s.mon_metric_gpu_clock,
        SysMonitorMetric::GpuFan => s.mon_metric_gpu_fan,
        SysMonitorMetric::Memory => s.mon_metric_mem,
        SysMonitorMetric::MemoryUsed => s.mon_metric_mem_used,
        SysMonitorMetric::Disk => s.mon_metric_disk,
        SysMonitorMetric::DiskActive => s.mon_metric_disk_active,
        SysMonitorMetric::Network => s.mon_metric_net,
        SysMonitorMetric::Battery => s.mon_metric_battery,
        SysMonitorMetric::Uptime => s.mon_metric_uptime,
    }
}

pub fn metric_chip_label(metric: SysMonitorMetric, lang: Lang) -> &'static str {
    let zh = lang == Lang::ZhCn;
    match metric {
        SysMonitorMetric::Cpu => if zh { "占用" } else { "Usage" },
        SysMonitorMetric::CpuPower => if zh { "功耗" } else { "Power" },
        SysMonitorMetric::CpuTemp => if zh { "温度" } else { "Temp" },
        SysMonitorMetric::CpuClock => if zh { "频率" } else { "Clock" },
        SysMonitorMetric::Memory => if zh { "占用" } else { "Usage" },
        SysMonitorMetric::MemoryUsed => if zh { "已用" } else { "Used" },
        SysMonitorMetric::Gpu => if zh { "占用" } else { "Usage" },
        SysMonitorMetric::GpuPower => if zh { "功耗" } else { "Power" },
        SysMonitorMetric::GpuTemp => if zh { "温度" } else { "Temp" },
        SysMonitorMetric::GpuVram => if zh { "显存" } else { "VRAM" },
        SysMonitorMetric::GpuClock => if zh { "频率" } else { "Clock" },
        SysMonitorMetric::GpuFan => if zh { "风扇" } else { "Fan" },
        SysMonitorMetric::Disk => if zh { "读写" } else { "R / W" },
        SysMonitorMetric::DiskActive => if zh { "活动" } else { "Active" },
        SysMonitorMetric::Network => if zh { "↓/↑ 网速" } else { "Down / Up" },
        SysMonitorMetric::Battery => if zh { "电量" } else { "Battery" },
        SysMonitorMetric::Uptime => if zh { "运行时间" } else { "Uptime" },
    }
}

pub fn ui_group_title(group: MonitorUiGroup, lang: Lang) -> &'static str {
    let zh = lang == Lang::ZhCn;
    match group {
        MonitorUiGroup::Cpu => "CPU",
        MonitorUiGroup::Memory => if zh { "内存" } else { "Memory" },
        MonitorUiGroup::Gpu => "GPU",
        MonitorUiGroup::Disk => if zh { "磁盘" } else { "Disk" },
        MonitorUiGroup::Network => if zh { "网络" } else { "Network" },
        MonitorUiGroup::Other => if zh { "其他" } else { "Other" },
    }
}

pub fn ui_group_subtitle(group: MonitorUiGroup, sys: &SystemState, lang: Lang) -> String {
    let t = &sys.telemetry;
    match group {
        MonitorUiGroup::Cpu => t
            .cpu_clock_mhz
            .map(|mhz| format!("{:.2} GHz", mhz / 1000.0))
            .unwrap_or_default(),
        MonitorUiGroup::Memory => {
            if t.mem_total_bytes > 0 {
                let gb = t.mem_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                format!("{:.0} GB", gb)
            } else {
                String::new()
            }
        }
        MonitorUiGroup::Gpu => t.gpu_name.clone(),
        MonitorUiGroup::Disk | MonitorUiGroup::Network | MonitorUiGroup::Other => String::new(),
    }
    .chars()
    .take(28)
    .collect::<String>()
    .trim()
    .to_string()
    .tap_or_lang(lang)
}

trait TapOrLang {
    fn tap_or_lang(self, _lang: Lang) -> Self;
}
impl TapOrLang for String {
    fn tap_or_lang(self, _lang: Lang) -> Self {
        self
    }
}

pub fn ordered_ui_groups(metrics: &[SysMonitorMetric]) -> Vec<MonitorUiGroup> {
    let mut out = Vec::with_capacity(MonitorUiGroup::ALL.len());
    for &m in metrics {
        let g = MonitorUiGroup::from_metric(m);
        if !out.contains(&g) {
            out.push(g);
        }
    }
    for g in MonitorUiGroup::ALL {
        if !out.contains(&g) {
            out.push(g);
        }
    }
    out
}

pub fn toggle_metric_grouped(metrics: &mut Vec<SysMonitorMetric>, metric: SysMonitorMetric) {
    if let Some(pos) = metrics.iter().position(|&m| m == metric) {
        metrics.remove(pos);
        return;
    }
    let group = MonitorUiGroup::from_metric(metric);
    let canon = group.metrics();
    let target_canon = canon.iter().position(|&m| m == metric).unwrap_or(0);
    let mut last_group_pos: Option<usize> = None;
    let mut insert_at: Option<usize> = None;
    for (idx, &existing) in metrics.iter().enumerate() {
        if MonitorUiGroup::from_metric(existing) == group {
            last_group_pos = Some(idx);
            let ex_canon = canon.iter().position(|&m| m == existing).unwrap_or(0);
            if insert_at.is_none() && ex_canon > target_canon {
                insert_at = Some(idx);
            }
        }
    }
    let pos = insert_at.or_else(|| last_group_pos.map(|p| p + 1)).unwrap_or(metrics.len());
    metrics.insert(pos, metric);
}

pub fn reorder_ui_group(metrics: &mut Vec<SysMonitorMetric>, from_idx: usize, to_idx: usize) {
    let mut groups = ordered_ui_groups(metrics);
    if from_idx >= groups.len() || to_idx >= groups.len() || from_idx == to_idx {
        return;
    }
    let moved = groups.remove(from_idx);
    groups.insert(to_idx, moved);

    let mut rebuilt = Vec::with_capacity(metrics.len());
    for g in groups {
        for &m in metrics.iter() {
            if MonitorUiGroup::from_metric(m) == g {
                rebuilt.push(m);
            }
        }
    }
    *metrics = rebuilt;
}

pub fn preview_sample_state(live: &SystemState) -> SystemState {
    let mut s = live.clone();
    if s.telemetry.sample_seq == 0 {
        s.telemetry.sample_seq = 1;
        s.telemetry.cpu_pct = Some(18.0);
        s.telemetry.cpu_power_w = Some(55.0);
        s.telemetry.cpu_temp_c = Some(56.0);
        s.telemetry.cpu_clock_mhz = Some(4650.0);
        s.telemetry.gpu_pct = Some(33.0);
        s.telemetry.gpu_power_w = Some(48.0);
        s.telemetry.gpu_temp_c = Some(42.0);
        s.telemetry.mem_pct = Some(46.0);
        s.telemetry.net_down_bps = 245 * 1024;
        s.telemetry.net_up_bps = 18 * 1024;
        s.sys_cpu_pct = 18;
        s.sys_gpu_pct = 33;
        s.sys_mem_pct = 46;
        s.sys_net_down_bps = s.telemetry.net_down_bps;
        s.sys_net_up_bps = s.telemetry.net_up_bps;
    }
    let sample_curve = vec![
        0.22, 0.28, 0.35, 0.31, 0.42, 0.56, 0.49, 0.38, 0.44, 0.62, 0.54, 0.48, 0.36, 0.41, 0.52,
        0.47,
    ];
    let h = &mut s.telemetry.history;
    if h.cpu.len() < 2 {
        h.cpu = sample_curve.clone();
    }
    if h.cpu_power.len() < 2 {
        h.cpu_power = sample_curve.iter().map(|v| (v * 0.85).clamp(0.1, 1.0)).collect();
    }
    if h.gpu.len() < 2 {
        h.gpu = sample_curve.iter().map(|v| (v * 0.92).clamp(0.1, 1.0)).collect();
    }
    if h.gpu_power.len() < 2 {
        h.gpu_power = sample_curve.iter().map(|v| (v * 0.72).clamp(0.1, 1.0)).collect();
    }
    if h.memory.len() < 2 {
        h.memory = vec![0.44; 16];
    }
    if h.net_rate.len() < 2 {
        h.net_rate = vec![
            0.12, 0.38, 0.24, 0.68, 0.45, 0.30, 0.55, 0.22, 0.18, 0.40, 0.28, 0.15,
        ];
    }
    if h.disk_rate.len() < 2 {
        h.disk_rate = vec![0.08, 0.24, 0.12, 0.48, 0.16, 0.10, 0.22, 0.14];
    }
    s
}

pub fn metric_live_short(
    metric: SysMonitorMetric,
    sys: &SystemState,
    cfg: &Config,
    lang: Lang,
) -> String {
    match build_monitor_item(metric, sys, cfg, lang).kind {
        MonitorItemKind::Single { value, .. } => value,
        MonitorItemKind::Pair { rows } => {
            format!("{} {} {} {}", rows[0].mark, rows[0].value, rows[1].mark, rows[1].value)
        }
    }
}

fn metric_history<'a>(metric: SysMonitorMetric, sys: &'a SystemState) -> &'a [f32] {
    let t = &sys.telemetry;
    match metric {
        SysMonitorMetric::Cpu => &t.history.cpu,
        SysMonitorMetric::CpuPower => &t.history.cpu_power,
        SysMonitorMetric::CpuTemp => &t.history.cpu_temp,
        SysMonitorMetric::CpuClock => &t.history.cpu_clock,
        SysMonitorMetric::Gpu => &t.history.gpu,
        SysMonitorMetric::GpuPower => &t.history.gpu_power,
        SysMonitorMetric::GpuTemp => &t.history.gpu_temp,
        SysMonitorMetric::GpuVram => &t.history.gpu_vram,
        SysMonitorMetric::GpuClock => &t.history.gpu_clock,
        SysMonitorMetric::GpuFan => &t.history.gpu_fan,
        SysMonitorMetric::Memory | SysMonitorMetric::MemoryUsed => &t.history.memory,
        SysMonitorMetric::Disk => &t.history.disk_rate,
        SysMonitorMetric::DiskActive => &t.history.disk_active,
        SysMonitorMetric::Network => &t.history.net_rate,
        SysMonitorMetric::Battery => &t.history.battery,
        SysMonitorMetric::Uptime => &[],
    }
}

#[derive(Clone, PartialEq, Eq)]
struct MonitorItemsCacheKey {
    metrics_hash: u64,
    sample_seq: u64,
    fallback_stats: Option<(u8, u8, u8, u64, u64)>,
    battery_present: bool,
    battery_charging: bool,
    battery_percent: u8,
    uptime_secs: u64,
    high_threshold: u8,
    high_alert: bool,
    net_bits: bool,
    lang: u8,
}

thread_local! {
    static MONITOR_ITEMS_CACHE: RefCell<Option<(MonitorItemsCacheKey, Vec<(DeviceGroup, MonitorTone, MonitorItemKind)>)>> =
        const { RefCell::new(None) };
}

fn cached_monitor_items<'a>(sys: &'a SystemState, cfg: &Config, lang: Lang) -> Vec<MonitorItem<'a>> {
    let mut hasher = DefaultHasher::new();
    cfg.sys_monitor_metrics.len().hash(&mut hasher);
    for m in &cfg.sys_monitor_metrics {
        std::mem::discriminant(m).hash(&mut hasher);
    }
    let fallback_stats = (sys.telemetry.sample_seq == 0).then_some((
        sys.sys_cpu_pct,
        sys.sys_gpu_pct,
        sys.sys_mem_pct,
        sys.sys_net_down_bps,
        sys.sys_net_up_bps,
    ));
    let key = MonitorItemsCacheKey {
        metrics_hash: hasher.finish(),
        sample_seq: sys.telemetry.sample_seq,
        fallback_stats,
        battery_present: sys.battery.present,
        battery_charging: sys.battery.charging,
        battery_percent: sys.battery.percent,
        uptime_secs: sys.telemetry.uptime_secs,
        high_threshold: cfg.sys_monitor_high_threshold,
        high_alert: cfg.sys_monitor_high_alert,
        net_bits: cfg.sys_monitor_net_bits,
        lang: lang as u8,
    };
    let cached_kinds = MONITOR_ITEMS_CACHE.with(|cell| {
        if let Ok(g) = cell.try_borrow() {
            if let Some((k, items)) = g.as_ref() {
                if *k == key {
                    return Some(items.clone());
                }
            }
        }
        None
    });
    let kinds = match cached_kinds {
        Some(v) => v,
        None => {
            let built: Vec<(DeviceGroup, MonitorTone, MonitorItemKind)> = cfg
                .sys_monitor_metrics
                .iter()
                .map(|&m| {
                    let it = build_monitor_item(m, sys, cfg, lang);
                    (it.group, it.tone, it.kind)
                })
                .collect();
            MONITOR_ITEMS_CACHE.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    *g = Some((key, built.clone()));
                }
            });
            built
        }
    };
    cfg.sys_monitor_metrics
        .iter()
        .zip(kinds)
        .map(|(&m, (group, tone, kind))| MonitorItem {
            group,
            tone,
            kind,
            history: metric_history(m, sys),
        })
        .collect()
}

pub fn build_monitor_item<'a>(
    metric: SysMonitorMetric,
    sys: &'a SystemState,
    cfg: &Config,
    lang: Lang,
) -> MonitorItem<'a> {
    let t = &sys.telemetry;
    let hi_thresh = cfg.sys_monitor_high_threshold.clamp(60, 95) as f32;
    let alert_on = cfg.sys_monitor_high_alert;
    let zh = lang == Lang::ZhCn;
    let group = metric_device_group(metric);
    let tone = metric_tone(metric);

    let pct_val = |v: Option<f32>, fallback_u8: Option<u8>| -> (String, bool) {
        let p = v.or_else(|| fallback_u8.filter(|_| t.sample_seq > 0).map(|b| b as f32));
        match p {
            Some(p) => (
                format!("{}%", p.round() as i32),
                alert_on && p.round() >= hi_thresh,
            ),
            None => ("—".to_string(), false),
        }
    };

    let temp_val = |c: Option<f32>| -> (String, bool) {
        match c {
            Some(c) => (
                format!("{}°C", c.round() as i32),
                alert_on && c.round() >= hi_thresh,
            ),
            None => ("—".to_string(), false),
        }
    };

    let watts_val = |w: Option<f32>| -> String {
        match w {
            Some(w) if w >= 10.0 => format!("{} W", w.round() as i32),
            Some(w) => format!("{w:.1} W"),
            None => "—".to_string(),
        }
    };

    let clock_val = |mhz: Option<f32>| -> String {
        match mhz {
            Some(mhz) if mhz >= 1000.0 => format!("{:.2} GHz", mhz / 1000.0),
            Some(mhz) => format!("{} MHz", mhz.round() as i32),
            None => "—".to_string(),
        }
    };

    let (kind, history): (MonitorItemKind, &'a [f32]) = match metric {
        SysMonitorMetric::Cpu => {
            let (value, high) = pct_val(t.cpu_pct, Some(sys.sys_cpu_pct));
            (
                MonitorItemKind::Single {
                    label: "CPU",
                    short_after_same: "CPU",
                    value,
                    widest: "100%",
                    high,
                },
                &t.history.cpu,
            )
        }
        SysMonitorMetric::CpuPower => (
            MonitorItemKind::Single {
                label: if zh { "CPU 功耗" } else { "CPU Pwr" },
                short_after_same: if zh { "功耗" } else { "Power" },
                value: watts_val(t.cpu_power_w),
                widest: "188 W",
                high: false,
            },
            &t.history.cpu_power,
        ),
        SysMonitorMetric::CpuTemp => {
            let (value, high) = temp_val(t.cpu_temp_c);
            (
                MonitorItemKind::Single {
                    label: if zh { "CPU 温度" } else { "CPU Temp" },
                    short_after_same: if zh { "温度" } else { "Temp" },
                    value,
                    widest: "100°C",
                    high,
                },
                &t.history.cpu_temp,
            )
        }
        SysMonitorMetric::CpuClock => (
            MonitorItemKind::Single {
                label: if zh { "CPU 频率" } else { "CPU Clk" },
                short_after_same: if zh { "频率" } else { "Clock" },
                value: clock_val(t.cpu_clock_mhz),
                widest: "5.88 GHz",
                high: false,
            },
            &t.history.cpu_clock,
        ),
        SysMonitorMetric::Gpu => {
            let (value, high) = pct_val(t.gpu_pct, Some(sys.sys_gpu_pct));
            (
                MonitorItemKind::Single {
                    label: "GPU",
                    short_after_same: "GPU",
                    value,
                    widest: "100%",
                    high,
                },
                &t.history.gpu,
            )
        }
        SysMonitorMetric::GpuPower => (
            MonitorItemKind::Single {
                label: if zh { "GPU 功耗" } else { "GPU Pwr" },
                short_after_same: if zh { "功耗" } else { "Power" },
                value: watts_val(t.gpu_power_w),
                widest: "450 W",
                high: false,
            },
            &t.history.gpu_power,
        ),
        SysMonitorMetric::GpuTemp => {
            let (value, high) = temp_val(t.gpu_temp_c);
            (
                MonitorItemKind::Single {
                    label: if zh { "GPU 温度" } else { "GPU Temp" },
                    short_after_same: if zh { "温度" } else { "Temp" },
                    value,
                    widest: "100°C",
                    high,
                },
                &t.history.gpu_temp,
            )
        }
        SysMonitorMetric::GpuVram => {
            let (value, high) = match (t.gpu_vram_used_bytes, t.gpu_vram_total_bytes) {
                (Some(used), Some(total)) if total > 0 => {
                    let pct = used as f32 / total as f32 * 100.0;
                    let used_gb = used as f64 / (1024.0 * 1024.0 * 1024.0);
                    (format!("{used_gb:.1} GB"), alert_on && pct.round() >= hi_thresh)
                }
                _ => ("—".to_string(), false),
            };
            (
                MonitorItemKind::Single {
                    label: if zh { "GPU 显存" } else { "VRAM" },
                    short_after_same: if zh { "显存" } else { "VRAM" },
                    value,
                    widest: "24.0 GB",
                    high,
                },
                &t.history.gpu_vram,
            )
        }
        SysMonitorMetric::GpuClock => (
            MonitorItemKind::Single {
                label: if zh { "GPU 频率" } else { "GPU Clk" },
                short_after_same: if zh { "频率" } else { "Clock" },
                value: clock_val(t.gpu_clock_mhz),
                widest: "3.00 GHz",
                high: false,
            },
            &t.history.gpu_clock,
        ),
        SysMonitorMetric::GpuFan => (
            MonitorItemKind::Single {
                label: if zh { "GPU 风扇" } else { "GPU Fan" },
                short_after_same: if zh { "风扇" } else { "Fan" },
                value: t
                    .gpu_fan_pct
                    .map(|f| format!("{f}%"))
                    .unwrap_or_else(|| "—".to_string()),
                widest: "100%",
                high: false,
            },
            &t.history.gpu_fan,
        ),
        SysMonitorMetric::Memory => {
            let (value, high) = pct_val(t.mem_pct, Some(sys.sys_mem_pct));
            (
                MonitorItemKind::Single {
                    label: if zh { "内存" } else { "RAM" },
                    short_after_same: if zh { "内存" } else { "RAM" },
                    value,
                    widest: "100%",
                    high,
                },
                &t.history.memory,
            )
        }
        SysMonitorMetric::MemoryUsed => {
            let (value, high) = if t.mem_total_bytes > 0 {
                let pct = t.mem_used_bytes as f32 / t.mem_total_bytes as f32 * 100.0;
                let gb = t.mem_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                (format!("{gb:.1} GB"), alert_on && pct.round() >= hi_thresh)
            } else {
                ("—".to_string(), false)
            };
            (
                MonitorItemKind::Single {
                    label: if zh { "已用内存" } else { "RAM GB" },
                    short_after_same: if zh { "已用" } else { "Used" },
                    value,
                    widest: "64.0 GB",
                    high,
                },
                &t.history.memory,
            )
        }
        SysMonitorMetric::Disk => (
            MonitorItemKind::Pair {
                rows: [
                    MonitorSubRow {
                        mark: if zh { "读" } else { "R" },
                        value: format_rate(t.disk_read_bps, false),
                        widest: "999 KB/s",
                    },
                    MonitorSubRow {
                        mark: if zh { "写" } else { "W" },
                        value: format_rate(t.disk_write_bps, false),
                        widest: "999 KB/s",
                    },
                ],
            },
            &t.history.disk_rate,
        ),
        SysMonitorMetric::DiskActive => {
            let (value, high) = pct_val(t.disk_active_pct, None);
            (
                MonitorItemKind::Single {
                    label: if zh { "磁盘" } else { "Disk" },
                    short_after_same: if zh { "活动" } else { "Active" },
                    value,
                    widest: "100%",
                    high,
                },
                &t.history.disk_active,
            )
        }
        SysMonitorMetric::Network => {
            let dn = if t.sample_seq > 0 {
                t.net_down_bps
            } else {
                sys.sys_net_down_bps
            };
            let up = if t.sample_seq > 0 {
                t.net_up_bps
            } else {
                sys.sys_net_up_bps
            };
            let widest = if cfg.sys_monitor_net_bits {
                "99.9 Mbps"
            } else {
                "999 KB/s"
            };
            (
                MonitorItemKind::Pair {
                    rows: [
                        MonitorSubRow {
                            mark: "↓",
                            value: format_rate(dn, cfg.sys_monitor_net_bits),
                            widest,
                        },
                        MonitorSubRow {
                            mark: "↑",
                            value: format_rate(up, cfg.sys_monitor_net_bits),
                            widest,
                        },
                    ],
                },
                &t.history.net_rate,
            )
        }
        SysMonitorMetric::Battery => {
            let (value, high) = if sys.battery.present {
                let low = alert_on && !sys.battery.charging && sys.battery.percent <= 20;
                (format!("{}%", sys.battery.percent), low)
            } else {
                ("—".to_string(), false)
            };
            (
                MonitorItemKind::Single {
                    label: if zh { "电池" } else { "BAT" },
                    short_after_same: if zh { "电池" } else { "BAT" },
                    value,
                    widest: "100%",
                    high,
                },
                &t.history.battery,
            )
        }
        SysMonitorMetric::Uptime => (
            MonitorItemKind::Single {
                label: if zh { "运行" } else { "UP" },
                short_after_same: if zh { "运行" } else { "UP" },
                value: if t.uptime_secs > 0 {
                    format_uptime_compact(t.uptime_secs)
                } else {
                    "—".to_string()
                },
                widest: "88d 23h",
                high: false,
            },
            &[],
        ),
    };

    MonitorItem {
        group,
        tone,
        kind,
        history,
    }
}

fn approx_text_w(text: &str, char_px: f32) -> f32 {
    let mut w = 0.0f32;
    for ch in text.chars() {
        if ch as u32 > 0x7f {
            w += char_px * 1.45;
        } else if ch == ' ' {
            w += char_px * 0.42;
        } else if matches!(ch, '.' | ':' | '/') {
            w += char_px * 0.45;
        } else {
            w += char_px * 0.88;
        }
    }
    w
}

struct MetricStaticMeta {
    group: DeviceGroup,
    is_pair: bool,
    label: &'static str,
    short: &'static str,
    widest: &'static str,
    pair_marks: [&'static str; 2],
    pair_widest: &'static str,
}

fn metric_static_meta(metric: SysMonitorMetric, net_bits: bool, lang: Lang) -> MetricStaticMeta {
    let zh = lang == Lang::ZhCn;
    let group = metric_device_group(metric);
    match metric {
        SysMonitorMetric::Cpu => MetricStaticMeta {
            group,
            is_pair: false,
            label: "CPU",
            short: "CPU",
            widest: "100%",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::CpuPower => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "CPU 功耗" } else { "CPU Pwr" },
            short: if zh { "功耗" } else { "Power" },
            widest: "188 W",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::CpuTemp => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "CPU 温度" } else { "CPU Temp" },
            short: if zh { "温度" } else { "Temp" },
            widest: "100°C",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::CpuClock => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "CPU 频率" } else { "CPU Clk" },
            short: if zh { "频率" } else { "Clock" },
            widest: "5.88 GHz",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::Gpu => MetricStaticMeta {
            group,
            is_pair: false,
            label: "GPU",
            short: "GPU",
            widest: "100%",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::GpuPower => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "GPU 功耗" } else { "GPU Pwr" },
            short: if zh { "功耗" } else { "Power" },
            widest: "450 W",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::GpuTemp => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "GPU 温度" } else { "GPU Temp" },
            short: if zh { "温度" } else { "Temp" },
            widest: "100°C",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::GpuVram => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "GPU 显存" } else { "VRAM" },
            short: if zh { "显存" } else { "VRAM" },
            widest: "24.0 GB",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::GpuClock => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "GPU 频率" } else { "GPU Clk" },
            short: if zh { "频率" } else { "Clock" },
            widest: "3.00 GHz",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::GpuFan => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "GPU 风扇" } else { "GPU Fan" },
            short: if zh { "风扇" } else { "Fan" },
            widest: "100%",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::Memory => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "内存" } else { "RAM" },
            short: if zh { "内存" } else { "RAM" },
            widest: "100%",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::MemoryUsed => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "已用内存" } else { "RAM GB" },
            short: if zh { "已用" } else { "Used" },
            widest: "64.0 GB",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::Disk => MetricStaticMeta {
            group,
            is_pair: true,
            label: if zh { "磁盘" } else { "Disk" },
            short: if zh { "磁盘" } else { "Disk" },
            widest: "999 KB/s",
            pair_marks: if zh { ["读", "写"] } else { ["R", "W"] },
            pair_widest: "999 KB/s",
        },
        SysMonitorMetric::DiskActive => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "磁盘" } else { "Disk" },
            short: if zh { "活动" } else { "Active" },
            widest: "100%",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::Network => MetricStaticMeta {
            group,
            is_pair: true,
            label: if zh { "网络" } else { "Net" },
            short: if zh { "网络" } else { "Net" },
            widest: "999 KB/s",
            pair_marks: ["↓", "↑"],
            pair_widest: if net_bits { "99.9 Mbps" } else { "999 KB/s" },
        },
        SysMonitorMetric::Battery => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "电池" } else { "BAT" },
            short: if zh { "电池" } else { "BAT" },
            widest: "100%",
            pair_marks: ["", ""],
            pair_widest: "",
        },
        SysMonitorMetric::Uptime => MetricStaticMeta {
            group,
            is_pair: false,
            label: if zh { "运行" } else { "UP" },
            short: if zh { "运行" } else { "UP" },
            widest: "88d 23h",
            pair_marks: ["", ""],
            pair_widest: "",
        },
    }
}

fn item_effective_style(cfg: &Config, bar_h: f32) -> SysMonitorLayout {
    if bar_h < 32.0 {
        SysMonitorLayout::Labels
    } else {
        cfg.sys_monitor_layout
    }
}

struct LabelsCol {
    indices: Vec<usize>,
    col_w: f32,
}

fn build_labels_columns_from_meta(metas: &[MetricStaticMeta]) -> Vec<LabelsCol> {
    let mut cols: Vec<LabelsCol> = Vec::new();
    let mut open_col: Option<usize> = None;

    for (idx, meta) in metas.iter().enumerate() {
        if !meta.is_pair {
            if let Some(ci) = open_col.take() {
                cols[ci].indices.push(idx);
            } else {
                open_col = Some(cols.len());
                cols.push(LabelsCol {
                    indices: vec![idx],
                    col_w: 0.0,
                });
            }
        } else {
            open_col = None;
            cols.push(LabelsCol {
                indices: vec![idx],
                col_w: 0.0,
            });
        }
    }

    for col in &mut cols {
        let mut max_w = 60.0f32;
        let mut prev_group: Option<DeviceGroup> = None;
        for &idx in &col.indices {
            let m = &metas[idx];
            if !m.is_pair {
                let lbl = if prev_group == Some(m.group) {
                    m.short
                } else {
                    m.label
                };
                let lw = approx_text_w(lbl, 7.6);
                let vw = approx_text_w(m.widest, 8.0);
                max_w = max_w.max(lw + 8.0 + vw);
                prev_group = Some(m.group);
            } else {
                for mark in m.pair_marks {
                    let mw = approx_text_w(mark, 7.6);
                    let vw = approx_text_w(m.pair_widest, 8.0);
                    max_w = max_w.max(mw + 6.0 + vw);
                }
                prev_group = None;
            }
        }
        col.col_w = max_w.ceil();
    }
    cols
}

fn static_item_width(
    m: &MetricStaticMeta,
    prev_group: Option<DeviceGroup>,
    style: SysMonitorLayout,
) -> f32 {
    if !m.is_pair {
        let lbl = if prev_group == Some(m.group) {
            m.short
        } else {
            m.label
        };
        match style {
            SysMonitorLayout::Curves => {
                let lw = approx_text_w(lbl, 7.2);
                let vw = approx_text_w(m.widest, 8.8);
                (16.0 + lw + 8.0 + vw).ceil().max(64.0)
            }
            SysMonitorLayout::Capsules => {
                let lw = approx_text_w(lbl, 7.6);
                let vw = approx_text_w(m.widest, 8.8);
                (14.0 + 11.0 + lw + 5.0 + vw).ceil().max(58.0)
            }
            SysMonitorLayout::Figures => {
                let lw = approx_text_w(lbl, 7.2);
                let (w_fig, w_unit) = split_figure_unit(m.widest);
                let wide_w = approx_text_w(w_fig, 12.0) + approx_text_w(w_unit, 7.0);
                lw.max(wide_w).ceil().max(38.0)
            }
            SysMonitorLayout::Labels => 60.0,
        }
    } else {
        match style {
            SysMonitorLayout::Capsules => {
                let mut sum = 14.0f32;
                for (i, mark) in m.pair_marks.iter().enumerate() {
                    if i > 0 {
                        sum += 7.0;
                    }
                    let mw = approx_text_w(mark, 7.6);
                    let vw = approx_text_w(m.pair_widest, 8.4);
                    sum += mw + 3.0 + vw;
                }
                sum.ceil()
            }
            _ => {
                let mut max_rw = 64.0f32;
                for mark in m.pair_marks {
                    let mw = approx_text_w(mark, 7.6);
                    let vw = approx_text_w(m.pair_widest, 8.4);
                    max_rw = max_rw.max(mw + 5.0 + vw);
                }
                let pad = if style == SysMonitorLayout::Curves { 16.0 } else { 2.0 };
                (max_rw + pad).ceil()
            }
        }
    }
}

type MonitorWidthCacheKey = (u64, bool, u8, u8, i32);

thread_local! {
    static MONITOR_WIDTH_CACHE: RefCell<Vec<(MonitorWidthCacheKey, f32)>> =
        RefCell::new(Vec::with_capacity(16));
}

/// Computes monitor strip width from static metric metadata with ZERO telemetry clones.
pub fn compute_monitor_width(cfg: &Config, bar_h: f32, lang: Lang) -> f32 {
    if cfg.sys_monitor_metrics.is_empty() {
        return 0.0;
    }
    let mut hasher = DefaultHasher::new();
    cfg.sys_monitor_metrics.len().hash(&mut hasher);
    for m in &cfg.sys_monitor_metrics {
        std::mem::discriminant(m).hash(&mut hasher);
    }
    let style = item_effective_style(cfg, bar_h);
    let key = (
        hasher.finish(),
        cfg.sys_monitor_net_bits,
        lang as u8,
        style as u8,
        (bar_h * 10.0).round() as i32,
    );
    if let Some(hit) = MONITOR_WIDTH_CACHE.with(|cell| {
        cell.borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, w)| *w)
    }) {
        return hit;
    }
    let metas: Vec<MetricStaticMeta> = cfg
        .sys_monitor_metrics
        .iter()
        .map(|&m| metric_static_meta(m, cfg.sys_monitor_net_bits, lang))
        .collect();

    let width = match style {
        SysMonitorLayout::Labels => {
            let cols = build_labels_columns_from_meta(&metas);
            let sum: f32 = cols.iter().map(|c| c.col_w).sum();
            let gaps = cols.len().saturating_sub(1) as f32 * 10.0;
            12.0 + sum + gaps
        }
        style @ (SysMonitorLayout::Curves | SysMonitorLayout::Capsules) => {
            let mut w = 8.0f32;
            let mut prev: Option<DeviceGroup> = None;
            for (i, m) in metas.iter().enumerate() {
                if i > 0 {
                    w += 5.0;
                }
                w += static_item_width(m, prev, style);
                prev = Some(m.group);
            }
            w + 4.0
        }
        SysMonitorLayout::Figures => {
            let mut w = 14.0f32;
            let mut prev: Option<DeviceGroup> = None;
            for (i, m) in metas.iter().enumerate() {
                if i > 0 {
                    w += 11.0;
                }
                w += static_item_width(m, prev, SysMonitorLayout::Figures);
                prev = Some(m.group);
            }
            w
        }
    };
    MONITOR_WIDTH_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.len() >= 16 {
            cache.remove(0);
        }
        cache.push((key, width));
    });
    width
}

const FMT_LABEL_SM: u8 = 1;
const FMT_VAL_SM: u8 = 2;
const FMT_VAL_MD: u8 = 3;
const FMT_VAL_LG: u8 = 4;

thread_local! {
    static MON_TEXT_WIDTH_CACHE: RefCell<HashMap<u8, HashMap<String, f32>>> =
        RefCell::new(HashMap::with_capacity(8));
}

fn cached_text_width(
    engine: &RenderEngine,
    fmt_id: u8,
    fmt: &IDWriteTextFormat,
    text: &str,
    h: f32,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    MON_TEXT_WIDTH_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some(&w) = cache.get(&fmt_id).and_then(|bucket| bucket.get(text)) {
            return w;
        }
        let w = engine.measure_text_width(text, fmt, 200.0, h.max(12.0));
        let bucket = cache
            .entry(fmt_id)
            .or_insert_with(|| HashMap::with_capacity(48));
        if bucket.len() >= 96 {
            bucket.clear();
        }
        bucket.insert(text.to_owned(), w);
        w
    })
}

#[allow(clippy::too_many_arguments)]
fn draw_figure_unit(
    dc: &ID2D1DeviceContext,
    engine: &RenderEngine,
    value: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    right_align: bool,
    val_fmt_id: u8,
    val_fmt: &IDWriteTextFormat,
    unit_fmt: &IDWriteTextFormat,
    color: Rgba,
    unit_alpha: f32,
) {
    let (fig, unit) = split_figure_unit(value);
    if unit.is_empty() {
        if right_align {
            let fw = cached_text_width(engine, val_fmt_id, val_fmt, fig, h).min(w);
            draw_text(dc, fig, val_fmt, x + w - fw, y, fw, h, color);
        } else {
            draw_text(dc, fig, val_fmt, x, y, w, h, color);
        }
        return;
    }

    let fig_w = cached_text_width(engine, val_fmt_id, val_fmt, fig, h);
    let unit_w = cached_text_width(engine, FMT_LABEL_SM, unit_fmt, unit, h);
    let unit_col = color.with_alpha(color.a * unit_alpha);
    let unit_y_off = if h >= 20.0 { 2.5 } else { 0.8 };
    if right_align {
        let ux = x + w - unit_w;
        let fx = ux - fig_w;
        draw_text(dc, fig, val_fmt, fx, y, fig_w + 2.0, h, color);
        draw_text(dc, unit, unit_fmt, ux, y + unit_y_off, unit_w + 2.0, h, unit_col);
    } else {
        draw_text(dc, fig, val_fmt, x, y, fig_w + 2.0, h, color);
        draw_text(dc, unit, unit_fmt, x + fig_w, y + unit_y_off, unit_w + 2.0, h, unit_col);
    }
}

/// Computes a uniform scale-to-fit factor so style preview strips never clip horizontally.
pub fn compute_preview_fit_scale(content_w: f32, box_w: f32) -> f32 {
    let avail = (box_w - 6.0).max(1.0);
    if content_w <= avail || content_w <= 0.0 {
        1.0
    } else {
        (avail / content_w).clamp(0.55, 1.0)
    }
}

/// Renders a monitor strip centered and scaled uniformly to fit inside `[box_x, box_y, box_w, box_h]`.
#[allow(clippy::too_many_arguments)]
pub fn draw_monitor_strip_fitted(
    dc: &ID2D1DeviceContext,
    engine: &RenderEngine,
    cfg: &Config,
    sys: &SystemState,
    lang: Lang,
    box_x: f32,
    box_y: f32,
    box_w: f32,
    box_h: f32,
    dark_backdrop: bool,
) {
    let mw = compute_monitor_width(cfg, box_h, lang).max(1.0);
    let fit = compute_preview_fit_scale(mw, box_w);
    let scaled_w = mw * fit;
    let scaled_h = box_h * fit;
    let tx = box_x + ((box_w - scaled_w) * 0.5).max(2.0);
    let ty = box_y + (box_h - scaled_h) * 0.5;

    unsafe {
        dc.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: box_x + 1.0,
                top: box_y,
                right: box_x + box_w - 1.0,
                bottom: box_y + box_h,
            },
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
        let mut prev = Matrix3x2::default();
        dc.GetTransform(&mut prev);
        // Row-vector composition: p' = p * (Scale(fit) * Translate(tx, ty)) * prev
        let combined = Matrix3x2 {
            M11: fit * prev.M11,
            M12: fit * prev.M12,
            M21: fit * prev.M21,
            M22: fit * prev.M22,
            M31: tx * prev.M11 + ty * prev.M21 + prev.M31,
            M32: tx * prev.M12 + ty * prev.M22 + prev.M32,
        };
        dc.SetTransform(&combined);
        let _ = draw_monitor_strip(
            dc,
            engine,
            cfg,
            sys,
            lang,
            0.0,
            0.0,
            box_h,
            dark_backdrop,
            false,
            4.0,
            None,
        );
        dc.SetTransform(&prev);
        dc.PopAxisAlignedClip();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_monitor_strip(
    dc: &ID2D1DeviceContext,
    engine: &RenderEngine,
    cfg: &Config,
    sys: &SystemState,
    lang: Lang,
    x: f32,
    y: f32,
    h: f32,
    dark_backdrop: bool,
    hovered: bool,
    radius: f32,
    hover_style: Option<(Rgba, Rgba)>,
) -> f32 {
    if cfg.sys_monitor_metrics.is_empty() {
        return 0.0;
    }
    let metas: Vec<MetricStaticMeta> = cfg
        .sys_monitor_metrics
        .iter()
        .map(|&m| metric_static_meta(m, cfg.sys_monitor_net_bits, lang))
        .collect();
    let items: Vec<MonitorItem<'_>> = cached_monitor_items(sys, cfg, lang);
    if items.is_empty() {
        return 0.0;
    }
    let w = compute_monitor_width(cfg, h, lang);
    if w <= 0.0 {
        return 0.0;
    }

    let colors = MonitorColors::for_backdrop(dark_backdrop, cfg.sys_monitor_colored);

    if hovered {
        let (bg, border) = hover_style.unwrap_or((colors.pill_fill, Rgba::new(0, 0, 0, 0.0)));
        fill_round_rect(dc, x, y, w, h, radius, bg);
        if border.a > 0.005 {
            stroke_round_rect(
                dc,
                x + 0.5,
                y + 0.5,
                (w - 1.0).max(1.0),
                (h - 1.0).max(1.0),
                radius,
                1.0,
                border,
            );
        }
    }

    match item_effective_style(cfg, h) {
        SysMonitorLayout::Labels => {
            let cols = build_labels_columns_from_meta(&metas);
            let row_h = ((h - 4.0) * 0.5).clamp(15.0, 17.0);
            let top_y = y + (h - row_h * 2.0) * 0.5;
            let mut cx = x + 6.0;
            for (ci, col) in cols.iter().enumerate() {
                if ci > 0 {
                    cx += 10.0;
                }
                let mut prev_group: Option<DeviceGroup> = None;
                for (row_idx, &item_idx) in col.indices.iter().take(2).enumerate() {
                    let item = &items[item_idx];
                    let tone_col = colors.tone_rgb(item.tone);
                    match &item.kind {
                        MonitorItemKind::Single { value, high, .. } => {
                            let ry = if col.indices.len() == 1 {
                                y + (h - row_h) * 0.5
                            } else {
                                top_y + row_idx as f32 * row_h
                            };
                            let lbl = item.display_label(prev_group, true);
                            let name_col = tone_col.with_alpha(colors.name_alpha);
                            draw_text(
                                dc,
                                lbl,
                                &engine.fonts.mon_label_sm,
                                cx,
                                ry,
                                col.col_w * 0.55,
                                row_h,
                                name_col,
                            );
                            let val_col = if *high { colors.high } else { colors.ink };
                            draw_figure_unit(
                                dc,
                                engine,
                                value,
                                cx,
                                ry,
                                col.col_w,
                                row_h,
                                true,
                                FMT_VAL_SM,
                                &engine.fonts.mon_val_sm,
                                &engine.fonts.mon_label_sm,
                                val_col,
                                colors.unit_alpha,
                            );
                            prev_group = Some(item.group);
                        }
                        MonitorItemKind::Pair { rows } => {
                            for (r_i, r) in rows.iter().enumerate() {
                                let ry = top_y + r_i as f32 * row_h;
                                draw_text(
                                    dc,
                                    r.mark,
                                    &engine.fonts.mon_val_sm,
                                    cx,
                                    ry,
                                    18.0,
                                    row_h,
                                    tone_col,
                                );
                                draw_figure_unit(
                                    dc,
                                    engine,
                                    &r.value,
                                    cx + 14.0,
                                    ry,
                                    col.col_w - 14.0,
                                    row_h,
                                    true,
                                    FMT_VAL_SM,
                                    &engine.fonts.mon_val_sm,
                                    &engine.fonts.mon_label_sm,
                                    colors.ink,
                                    colors.unit_alpha,
                                );
                            }
                            prev_group = None;
                        }
                    }
                }
                cx += col.col_w;
            }
        }

        SysMonitorLayout::Curves => {
            let tile_h = h.min(36.0);
            let tile_y = y + (h - tile_h) * 0.5;
            let mut cx = x + 4.0;
            let mut prev_group: Option<DeviceGroup> = None;
            for (i, (item, meta)) in items.iter().zip(metas.iter()).enumerate() {
                if i > 0 {
                    cx += 5.0;
                }
                let tw = static_item_width(meta, prev_group, SysMonitorLayout::Curves);
                fill_round_rect(dc, cx, tile_y, tw, tile_h, 6.0, colors.tile_fill);

                let tone_col = colors.tone_rgb(item.tone);
                let mut is_high = false;
                let curve_top = match &item.kind {
                    MonitorItemKind::Single { value, high, .. } => {
                        is_high = *high;
                        let lbl = item.display_label(prev_group, true);
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.mon_label_sm,
                            cx + 7.0,
                            tile_y + 2.0,
                            tw * 0.55,
                            15.0,
                            colors.ink.with_alpha(colors.name_alpha),
                        );
                        let val_col = if *high { colors.high } else { colors.ink };
                        draw_figure_unit(
                            dc,
                            engine,
                            value,
                            cx + 7.0,
                            tile_y + 1.0,
                            tw - 14.0,
                            17.0,
                            true,
                            FMT_VAL_SM,
                            &engine.fonts.mon_val_sm,
                            &engine.fonts.mon_label_sm,
                            val_col,
                            colors.unit_alpha,
                        );
                        tile_y + 18.0
                    }
                    MonitorItemKind::Pair { rows } => {
                        for (r_i, r) in rows.iter().enumerate() {
                            let ry = tile_y + 2.0 + r_i as f32 * 12.0;
                            draw_text(
                                dc,
                                r.mark,
                                &engine.fonts.mon_label_sm,
                                cx + 7.0,
                                ry,
                                16.0,
                                12.0,
                                tone_col,
                            );
                            draw_figure_unit(
                                dc,
                                engine,
                                &r.value,
                                cx + 18.0,
                                ry,
                                tw - 25.0,
                                12.0,
                                true,
                                FMT_LABEL_SM,
                                &engine.fonts.mon_label_sm,
                                &engine.fonts.mon_label_sm,
                                colors.ink,
                                colors.unit_alpha,
                            );
                        }
                        tile_y + 25.0
                    }
                };
                let curve_col = if is_high { colors.high } else { tone_col };
                let curve_h = (tile_y + tile_h - 2.0 - curve_top).max(4.0);
                draw_sparkline_area(
                    dc,
                    &engine.d2d_factory,
                    cx + 2.0,
                    curve_top,
                    (tw - 4.0).max(4.0),
                    curve_h,
                    item.history,
                    curve_col.with_alpha(colors.curve_fill_alpha),
                    curve_col.with_alpha(colors.curve_line_alpha),
                    1.25,
                );

                cx += tw;
                prev_group = Some(item.group);
            }
        }

        SysMonitorLayout::Capsules => {
            let pill_h = (h - 6.0).clamp(22.0, 28.0);
            let pill_y = y + (h - pill_h) * 0.5;
            let pill_r = (pill_h * 0.5).min(12.0);
            let mut cx = x + 4.0;
            let mut prev_group: Option<DeviceGroup> = None;
            for (i, (item, meta)) in items.iter().zip(metas.iter()).enumerate() {
                if i > 0 {
                    cx += 5.0;
                }
                let pw = static_item_width(meta, prev_group, SysMonitorLayout::Capsules);
                fill_round_rect(dc, cx, pill_y, pw, pill_h, pill_r, colors.pill_fill);
                let tone_col = colors.tone_rgb(item.tone);
                let mut ix = cx + 7.0;
                match &item.kind {
                    MonitorItemKind::Single { value, high, .. } => {
                        fill_circle(dc, ix + 3.0, pill_y + pill_h * 0.5, 3.0, tone_col);
                        ix += 10.0;
                        let lbl = item.display_label(prev_group, true);
                        let lw = cached_text_width(
                            engine,
                            FMT_LABEL_SM,
                            &engine.fonts.mon_label_sm,
                            lbl,
                            pill_h,
                        );
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.mon_label_sm,
                            ix,
                            pill_y,
                            lw + 2.0,
                            pill_h,
                            colors.ink.with_alpha(colors.name_alpha),
                        );
                        ix += lw + 4.0;
                        let val_col = if *high { colors.high } else { colors.ink };
                        draw_figure_unit(
                            dc,
                            engine,
                            value,
                            ix,
                            pill_y,
                            (cx + pw - 7.0 - ix).max(16.0),
                            pill_h,
                            false,
                            FMT_VAL_SM,
                            &engine.fonts.mon_val_sm,
                            &engine.fonts.mon_label_sm,
                            val_col,
                            colors.unit_alpha,
                        );
                    }
                    MonitorItemKind::Pair { rows } => {
                        for (r_i, r) in rows.iter().enumerate() {
                            if r_i > 0 {
                                ix += 6.0;
                            }
                            let mw = cached_text_width(
                                engine,
                                FMT_VAL_SM,
                                &engine.fonts.mon_val_sm,
                                r.mark,
                                pill_h,
                            );
                            draw_text(
                                dc,
                                r.mark,
                                &engine.fonts.mon_val_sm,
                                ix,
                                pill_y,
                                mw + 2.0,
                                pill_h,
                                tone_col,
                            );
                            ix += mw + 3.0;
                            let vw = cached_text_width(
                                engine,
                                FMT_VAL_SM,
                                &engine.fonts.mon_val_sm,
                                &r.value,
                                pill_h,
                            );
                            draw_figure_unit(
                                dc,
                                engine,
                                &r.value,
                                ix,
                                pill_y,
                                vw + 4.0,
                                pill_h,
                                false,
                                FMT_VAL_SM,
                                &engine.fonts.mon_val_sm,
                                &engine.fonts.mon_label_sm,
                                colors.ink,
                                colors.unit_alpha,
                            );
                            ix += vw + 2.0;
                        }
                    }
                }
                cx += pw;
                prev_group = Some(item.group);
            }
        }

        SysMonitorLayout::Figures => {
            let mut cx = x + 7.0;
            let mut prev_group: Option<DeviceGroup> = None;
            let top_lbl_y = y + (h * 0.5 - 17.5).max(1.0);
            let big_val_y = top_lbl_y + 11.5;
            for (i, (item, meta)) in items.iter().zip(metas.iter()).enumerate() {
                if i > 0 {
                    cx += 11.0;
                }
                let fw = static_item_width(meta, prev_group, SysMonitorLayout::Figures);
                let tone_col = colors.tone_rgb(item.tone);
                match &item.kind {
                    MonitorItemKind::Single { value, high, .. } => {
                        let lbl = item.display_label(prev_group, true);
                        draw_text(
                            dc,
                            lbl,
                            &engine.fonts.mon_label_sm,
                            cx,
                            top_lbl_y,
                            fw + 6.0,
                            14.0,
                            tone_col,
                        );
                        let val_col = if *high { colors.high } else { colors.ink };
                        draw_figure_unit(
                            dc,
                            engine,
                            value,
                            cx,
                            big_val_y,
                            fw + 6.0,
                            23.0,
                            false,
                            FMT_VAL_LG,
                            &engine.fonts.mon_val_lg,
                            &engine.fonts.mon_label_sm,
                            val_col,
                            colors.unit_alpha,
                        );
                    }
                    MonitorItemKind::Pair { rows } => {
                        let row_h = 15.0f32;
                        let py = y + (h - row_h * 2.0) * 0.5;
                        for (r_i, r) in rows.iter().enumerate() {
                            let ry = py + r_i as f32 * row_h;
                            draw_text(
                                dc,
                                r.mark,
                                &engine.fonts.mon_val_md,
                                cx,
                                ry,
                                18.0,
                                row_h,
                                tone_col,
                            );
                            draw_figure_unit(
                                dc,
                                engine,
                                &r.value,
                                cx + 16.0,
                                ry,
                                fw - 16.0,
                                row_h,
                                true,
                                FMT_VAL_MD,
                                &engine.fonts.mon_val_md,
                                &engine.fonts.mon_label_sm,
                                colors.ink,
                                colors.unit_alpha,
                            );
                        }
                    }
                }
                cx += fw;
                prev_group = Some(item.group);
            }
        }
    }

    w
}

pub fn format_monitor_tooltip(sys: &SystemState, cfg: &Config, lang: Lang) -> String {
    let t = &sys.telemetry;
    let zh = lang == Lang::ZhCn;
    let mut lines: Vec<String> = Vec::new();

    let cpu_pct = t
        .cpu_pct
        .map(|v| format!("{}%", v.round() as i32))
        .unwrap_or_else(|| format!("{}%", sys.sys_cpu_pct));
    let mut cpu_parts = vec![format!("CPU {cpu_pct}")];
    if let Some(w) = t.cpu_power_w {
        cpu_parts.push(format!("{:.0} W", w));
    }
    if let Some(c) = t.cpu_temp_c {
        cpu_parts.push(format!("{:.0}°C", c));
    }
    if let Some(mhz) = t.cpu_clock_mhz {
        cpu_parts.push(format!("{:.2} GHz", mhz / 1000.0));
    }
    lines.push(cpu_parts.join(" · "));

    let gpu_name = if t.gpu_name.is_empty() {
        "GPU".to_string()
    } else {
        t.gpu_name.clone()
    };
    let gpu_pct = t
        .gpu_pct
        .map(|v| format!("{}%", v.round() as i32))
        .unwrap_or_else(|| format!("{}%", sys.sys_gpu_pct));
    let mut gpu_parts = vec![format!("{gpu_name} {gpu_pct}")];
    if let Some(w) = t.gpu_power_w {
        gpu_parts.push(format!("{:.0} W", w));
    }
    if let Some(c) = t.gpu_temp_c {
        gpu_parts.push(format!("{:.0}°C", c));
    }
    if let (Some(u), Some(tot)) = (t.gpu_vram_used_bytes, t.gpu_vram_total_bytes) {
        let gib = 1024.0 * 1024.0 * 1024.0;
        gpu_parts.push(format!("{:.1}/{:.0} GB", u as f64 / gib, tot as f64 / gib));
    }
    if let Some(fan) = t.gpu_fan_pct {
        gpu_parts.push(format!("{} {fan}%", if zh { "风扇" } else { "Fan" }));
    }
    lines.push(gpu_parts.join(" · "));

    let mem_pct = t
        .mem_pct
        .map(|v| format!("{}%", v.round() as i32))
        .unwrap_or_else(|| format!("{}%", sys.sys_mem_pct));
    let mem_detail = if t.mem_total_bytes > 0 {
        let gib = 1024.0 * 1024.0 * 1024.0;
        format!(
            "{} {mem_pct} ({:.1}/{:.0} GB)",
            if zh { "内存" } else { "RAM" },
            t.mem_used_bytes as f64 / gib,
            t.mem_total_bytes as f64 / gib
        )
    } else {
        format!("{} {mem_pct}", if zh { "内存" } else { "RAM" })
    };
    let disk_detail = format!(
        "{} {}/{}",
        if zh { "磁盘" } else { "Disk" },
        format_rate(t.disk_read_bps, false),
        format_rate(t.disk_write_bps, false)
    );
    lines.push(format!("{mem_detail} · {disk_detail}"));

    let net_detail = format!(
        "↓ {}  ↑ {}",
        format_rate(
            if t.sample_seq > 0 {
                t.net_down_bps
            } else {
                sys.sys_net_down_bps
            },
            cfg.sys_monitor_net_bits
        ),
        format_rate(
            if t.sample_seq > 0 {
                t.net_up_bps
            } else {
                sys.sys_net_up_bps
            },
            cfg.sys_monitor_net_bits
        )
    );
    let hint = if zh {
        "左键任务管理器 · 右键打开快捷配置面板"
    } else {
        "Left-click Task Manager · Right-click quick config"
    };
    lines.push(format!("{net_detail} · {hint}"));

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_figure_unit_matches_argus_rules() {
        assert_eq!(split_figure_unit("15%"), ("15", "%"));
        assert_eq!(split_figure_unit("55 W"), ("55", " W"));
        assert_eq!(split_figure_unit("12.4 MB/s"), ("12.4", " MB/s"));
        assert_eq!(split_figure_unit("—"), ("—", ""));
        assert_eq!(split_figure_unit("2d 5h"), ("2d 5h", ""));
    }

    #[test]
    fn monitor_width_varies_by_style_and_respects_empty_metrics() {
        let mut cfg = Config::default();
        cfg.sys_monitor_metrics.clear();
        assert_eq!(compute_monitor_width(&cfg, 48.0, Lang::ZhCn), 0.0);

        cfg.sys_monitor_metrics = vec![
            SysMonitorMetric::Cpu,
            SysMonitorMetric::CpuPower,
            SysMonitorMetric::Gpu,
            SysMonitorMetric::Network,
        ];
        cfg.sys_monitor_layout = SysMonitorLayout::Labels;
        let w_labels = compute_monitor_width(&cfg, 48.0, Lang::ZhCn);
        cfg.sys_monitor_layout = SysMonitorLayout::Curves;
        let w_curves = compute_monitor_width(&cfg, 48.0, Lang::ZhCn);
        cfg.sys_monitor_layout = SysMonitorLayout::Capsules;
        let w_capsules = compute_monitor_width(&cfg, 48.0, Lang::ZhCn);
        cfg.sys_monitor_layout = SysMonitorLayout::Figures;
        let w_figures = compute_monitor_width(&cfg, 48.0, Lang::ZhCn);

        assert!(w_labels > 80.0 && w_curves > w_labels && w_capsules > w_labels && w_figures > 80.0);
        assert_eq!(compute_monitor_width(&cfg, 28.0, Lang::ZhCn), {
            let mut c2 = cfg.clone();
            c2.sys_monitor_layout = SysMonitorLayout::Labels;
            compute_monitor_width(&c2, 28.0, Lang::ZhCn)
        });
    }

    #[test]
    fn high_threshold_alerts_and_same_device_short_labels_work() {
        let mut cfg = Config::default();
        cfg.sys_monitor_high_threshold = 80;
        let mut sys = SystemState::default();
        sys.telemetry.sample_seq = 1;
        sys.telemetry.cpu_pct = Some(82.0);
        sys.telemetry.cpu_power_w = Some(55.0);
        sys.telemetry.gpu_temp_c = Some(79.0);

        let cpu = build_monitor_item(SysMonitorMetric::Cpu, &sys, &cfg, Lang::ZhCn);
        let pwr = build_monitor_item(SysMonitorMetric::CpuPower, &sys, &cfg, Lang::ZhCn);
        let gpu_t = build_monitor_item(SysMonitorMetric::GpuTemp, &sys, &cfg, Lang::ZhCn);

        match &cpu.kind {
            MonitorItemKind::Single { value, high, .. } => {
                assert_eq!(value, "82%");
                assert!(*high);
            }
            _ => panic!("expected single"),
        }
        assert_eq!(pwr.display_label(Some(DeviceGroup::Cpu), true), "功耗");
        assert_eq!(pwr.display_label(None, true), "CPU 功耗");
        match &gpu_t.kind {
            MonitorItemKind::Single { value, high, .. } => {
                assert_eq!(value, "79°C");
                assert!(!*high);
            }
            _ => panic!("expected single"),
        }
    }

    #[test]
    fn toggle_metric_grouped_keeps_same_device_metrics_adjacent() {
        let mut metrics = vec![
            SysMonitorMetric::Cpu,
            SysMonitorMetric::Gpu,
            SysMonitorMetric::Network,
        ];
        toggle_metric_grouped(&mut metrics, SysMonitorMetric::CpuTemp);
        assert_eq!(
            metrics,
            vec![
                SysMonitorMetric::Cpu,
                SysMonitorMetric::CpuTemp,
                SysMonitorMetric::Gpu,
                SysMonitorMetric::Network,
            ]
        );
        toggle_metric_grouped(&mut metrics, SysMonitorMetric::CpuPower);
        assert_eq!(
            metrics,
            vec![
                SysMonitorMetric::Cpu,
                SysMonitorMetric::CpuPower,
                SysMonitorMetric::CpuTemp,
                SysMonitorMetric::Gpu,
                SysMonitorMetric::Network,
            ]
        );
        toggle_metric_grouped(&mut metrics, SysMonitorMetric::CpuPower);
        assert!(!metrics.contains(&SysMonitorMetric::CpuPower));
    }

    #[test]
    fn reorder_ui_group_moves_device_block_cleanly() {
        let mut metrics = vec![
            SysMonitorMetric::Cpu,
            SysMonitorMetric::CpuPower,
            SysMonitorMetric::Gpu,
            SysMonitorMetric::GpuPower,
            SysMonitorMetric::Network,
        ];
        // Groups in order: [Cpu, Gpu, Network, Memory, Disk, Other]
        // Move Gpu (index 1) ahead of Cpu (index 0)
        reorder_ui_group(&mut metrics, 1, 0);
        assert_eq!(
            metrics,
            vec![
                SysMonitorMetric::Gpu,
                SysMonitorMetric::GpuPower,
                SysMonitorMetric::Cpu,
                SysMonitorMetric::CpuPower,
                SysMonitorMetric::Network,
            ]
        );
    }

    #[test]
    fn preview_fit_scale_prevents_overflow_and_clamps_cleanly() {
        assert!((compute_preview_fit_scale(140.0, 176.0) - 1.0).abs() < 1e-5);
        let mid = compute_preview_fit_scale(220.0, 176.0);
        assert!(mid > 0.70 && mid < 0.85, "unexpected mid scale {mid}");
        assert!((compute_preview_fit_scale(600.0, 176.0) - 0.55).abs() < 1e-5);
    }
}
