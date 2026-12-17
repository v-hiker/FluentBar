use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

use crate::config::{NotificationIconEffect, TaskbarAlertStyle, TrayNotificationEffect};
use crate::render::{
    fill_circle, fill_horizontal_gradient_round_rect, fill_vertical_gradient_round_rect,
    stroke_circle, Rgba,
};
use crate::services::NotificationItem;

use super::tray::TrayIconEntry;
use super::{collect_app_match_tokens, pick_notification_tray_match, TaskbarEntry};

const BREATHE_CYCLE_SECS: f32 = 2.60;
const BREATHE_INHALE_END: f32 = 0.85;
const BREATHE_EXHALE_END: f32 = 2.10;
const CYCLE_SECS: f32 = 1.50;
const SETTLE_END: f32 = 0.95;

/// C1-smooth asymmetric breathing curve: calm inhale, gentler damped exhale, then rest.
fn organic_breathe_curve(phase: f32, inhale_end: f32, exhale_end: f32) -> f32 {
    if phase < inhale_end {
        let u = (phase / inhale_end).clamp(0.0, 1.0);
        0.5 - 0.5 * (std::f32::consts::PI * u).cos()
    } else if phase < exhale_end {
        let u = ((phase - inhale_end) / (exhale_end - inhale_end)).clamp(0.0, 1.0);
        let c = (0.5 + 0.5 * (std::f32::consts::PI * u).cos()).clamp(0.0, 1.0);
        c.powf(1.25)
    } else {
        0.0
    }
}

fn rest_window_remaining_ms(started: Instant, now: Instant, cycle_secs: f32, active_end: f32) -> Option<u32> {
    let elapsed = now.saturating_duration_since(started).as_secs_f32();
    let phase = elapsed.rem_euclid(cycle_secs);
    if phase >= active_end {
        let rem_secs = (cycle_secs - phase).max(0.0);
        Some(((rem_secs * 1000.0).ceil() as u32).clamp(16, 600))
    } else {
        None
    }
}

fn breathe_rest_remaining_ms(started: Instant, now: Instant) -> Option<u32> {
    rest_window_remaining_ms(started, now, BREATHE_CYCLE_SECS, BREATHE_EXHALE_END)
}

fn bounce_rest_remaining_ms(started: Instant, now: Instant) -> Option<u32> {
    rest_window_remaining_ms(started, now, CYCLE_SECS, SETTLE_END)
}

#[derive(Clone, Copy, Debug)]
struct AttentionEntry {
    started: Instant,
    from_window_flash: bool,
    from_toast: bool,
    from_tray_blink: bool,
}

impl AttentionEntry {
    fn any_source(self) -> bool {
        self.from_window_flash || self.from_toast || self.from_tray_blink
    }
}

#[derive(Default)]
pub(super) struct AttentionPulses(HashMap<String, AttentionEntry>);

impl AttentionPulses {
    pub fn record_persistent(&mut self, key: &str, started: Instant) -> bool {
        if let Some(entry) = self.0.get_mut(key) {
            entry.from_window_flash = true;
            return false;
        }
        self.0.insert(
            key.to_owned(),
            AttentionEntry {
                started,
                from_window_flash: true,
                from_toast: false,
                from_tray_blink: false,
            },
        );
        true
    }

    pub fn record_toast(&mut self, key: &str, started: Instant) -> bool {
        if let Some(entry) = self.0.get_mut(key) {
            entry.from_toast = true;
            return false;
        }
        self.0.insert(
            key.to_owned(),
            AttentionEntry {
                started,
                from_window_flash: false,
                from_toast: true,
                from_tray_blink: false,
            },
        );
        true
    }

    pub fn record_tray_blink(&mut self, key: &str, started: Instant) -> bool {
        if let Some(entry) = self.0.get_mut(key) {
            entry.from_tray_blink = true;
            return false;
        }
        self.0.insert(
            key.to_owned(),
            AttentionEntry {
                started,
                from_window_flash: false,
                from_toast: false,
                from_tray_blink: true,
            },
        );
        true
    }

    pub fn has_tray_blink(&self) -> bool {
        self.0.values().any(|entry| entry.from_tray_blink)
    }

    pub fn retain_keys(&mut self, mut keep: impl FnMut(&str) -> bool) -> bool {
        let before = self.0.len();
        self.0.retain(|key, _| keep(key));
        self.0.len() != before
    }

    pub fn retain_tray_blinks(&mut self, mut blink_still_active: impl FnMut(&str) -> bool) -> bool {
        let before = self.0.len();
        let mut modified = false;
        self.0.retain(|key, entry| {
            if entry.from_tray_blink && !blink_still_active(key) {
                entry.from_tray_blink = false;
                modified = true;
            }
            entry.any_source()
        });
        modified || self.0.len() != before
    }

    pub fn retain_toasts(&mut self, mut toast_still_active: impl FnMut(&str) -> bool) -> bool {
        let before = self.0.len();
        let mut modified = false;
        self.0.retain(|key, entry| {
            if entry.from_toast && !toast_still_active(key) {
                entry.from_toast = false;
                modified = true;
            }
            entry.any_source()
        });
        modified || self.0.len() != before
    }

    pub fn remove(&mut self, key: &str) -> bool {
        self.0.remove(key).is_some()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn contains(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn started(&self, key: &str) -> Option<Instant> {
        self.0.get(key).map(|entry| entry.started)
    }

    pub fn motion(&self, key: &str, now: Instant) -> AttentionMotion {
        attention_motion(self.started(key), now)
    }

    pub fn is_animating_for_taskbar(
        &self,
        key: &str,
        effect: NotificationIconEffect,
        animations_enabled: bool,
        now: Instant,
    ) -> bool {
        match effect {
            NotificationIconEffect::Off => false,
            NotificationIconEffect::Flash => {
                animations_enabled && self.motion(key, now).pulse > 0.001
            }
            NotificationIconEffect::Bounce => {
                if animations_enabled {
                    self.motion(key, now).is_bounce_active()
                } else {
                    false
                }
            }
        }
    }

    pub fn needs_vsync_for_taskbar(
        &self,
        key: &str,
        effect: NotificationIconEffect,
        animations_enabled: bool,
        now: Instant,
    ) -> bool {
        match effect {
            NotificationIconEffect::Off => false,
            NotificationIconEffect::Flash => {
                animations_enabled
                    && self
                        .started(key)
                        .is_some_and(|s| breathe_rest_remaining_ms(s, now).is_none())
            }
            NotificationIconEffect::Bounce => {
                animations_enabled
                    && self
                        .started(key)
                        .is_some_and(|s| bounce_rest_remaining_ms(s, now).is_none())
            }
        }
    }

    pub fn next_wake_delay_ms_for_taskbar(
        &self,
        key: &str,
        effect: NotificationIconEffect,
        animations_enabled: bool,
        now: Instant,
    ) -> Option<u32> {
        if !animations_enabled {
            return None;
        }
        let started = self.started(key)?;
        match effect {
            NotificationIconEffect::Flash => breathe_rest_remaining_ms(started, now),
            NotificationIconEffect::Bounce => bounce_rest_remaining_ms(started, now),
            NotificationIconEffect::Off => None,
        }
    }

    pub fn is_animating_for_tray(
        &self,
        key: &str,
        effect: TrayNotificationEffect,
        animations_enabled: bool,
        now: Instant,
    ) -> bool {
        match effect {
            TrayNotificationEffect::NativeBlink | TrayNotificationEffect::Off => false,
            TrayNotificationEffect::Breathe | TrayNotificationEffect::Flash => {
                animations_enabled && self.motion(key, now).pulse > 0.001
            }
            TrayNotificationEffect::Bounce => {
                animations_enabled && self.motion(key, now).is_bounce_active()
            }
        }
    }

    pub fn needs_vsync_for_tray(
        &self,
        key: &str,
        effect: TrayNotificationEffect,
        animations_enabled: bool,
        now: Instant,
    ) -> bool {
        match effect {
            TrayNotificationEffect::NativeBlink | TrayNotificationEffect::Off => false,
            TrayNotificationEffect::Breathe | TrayNotificationEffect::Flash => {
                animations_enabled
                    && self
                        .started(key)
                        .is_some_and(|s| breathe_rest_remaining_ms(s, now).is_none())
            }
            TrayNotificationEffect::Bounce => {
                animations_enabled
                    && self
                        .started(key)
                        .is_some_and(|s| bounce_rest_remaining_ms(s, now).is_none())
            }
        }
    }

    pub fn next_wake_delay_ms_for_tray(
        &self,
        key: &str,
        effect: TrayNotificationEffect,
        animations_enabled: bool,
        now: Instant,
    ) -> Option<u32> {
        if !animations_enabled {
            return None;
        }
        let started = self.started(key)?;
        match effect {
            TrayNotificationEffect::Breathe | TrayNotificationEffect::Flash => {
                breathe_rest_remaining_ms(started, now)
            }
            TrayNotificationEffect::Bounce => bounce_rest_remaining_ms(started, now),
            TrayNotificationEffect::NativeBlink | TrayNotificationEffect::Off => None,
        }
    }

    pub fn strongest_motion<'a>(&self, keys: impl Iterator<Item = &'a str>, now: Instant) -> AttentionMotion {
        let mut best = AttentionMotion::default();
        let mut best_mag = 0.0f32;
        for key in keys {
            let m = self.motion(key, now);
            let active_floor = if m.active { 0.01 } else { 0.0 };
            let mag = m
                .lift
                .max(m.squash.abs())
                .max(m.pulse)
                .max(m.flash)
                .max(active_floor);
            if mag > best_mag {
                best = m;
                best_mag = mag;
            }
        }
        best
    }

    #[cfg(test)]
    pub fn wave(&self, key: &str, now: Instant) -> f32 {
        attention_motion(self.started(key), now).lift
    }

    pub fn for_keys<'a>(&self, keys: impl Iterator<Item = &'a str>) -> Self {
        Self(
            keys.filter_map(|key| self.0.get(key).map(|&entry| (key.to_owned(), entry)))
                .collect(),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct AttentionMotion {
    pub active: bool,
    pub pulse: f32,
    pub lift: f32,
    pub squash: f32,
    pub flash: f32,
}

impl AttentionMotion {
    pub fn is_bounce_active(&self) -> bool {
        self.lift > 0.001 || self.squash.abs() > 0.001 || self.flash > 0.001
    }
}

pub(crate) struct AttentionFrame {
    pub lift: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub opacity: f32,
    pub plate_fill: Rgba,
    pub plate_border: Rgba,
    pub glow_color: Option<Rgba>,
    pub badge_color: Option<Rgba>,
    pub pill_color: Option<Rgba>,
    pub pulse: f32,
}

impl AttentionFrame {
    pub fn neutral() -> Self {
        Self {
            lift: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            opacity: 1.0,
            plate_fill: Rgba::new(0, 0, 0, 0.0),
            plate_border: Rgba::new(0, 0, 0, 0.0),
            glow_color: None,
            badge_color: None,
            pill_color: None,
            pulse: 0.0,
        }
    }

    pub fn for_taskbar(
        effect: NotificationIconEffect,
        style: TaskbarAlertStyle,
        motion: AttentionMotion,
        force_highlight: bool,
        dark_backdrop: bool,
        animations_enabled: bool,
    ) -> Self {
        let active = motion.active || force_highlight;
        if effect == NotificationIconEffect::Off || !active {
            return Self::neutral();
        }
        let p = if !animations_enabled {
            0.0
        } else if effect == NotificationIconEffect::Bounce {
            motion.flash
        } else {
            motion.pulse
        };
        let (plate_fill, plate_border, glow_color, badge_color, pill_color) = match style {
            TaskbarAlertStyle::Glow => {
                if dark_backdrop {
                    (
                        Rgba::new(0, 0, 0, 0.0),
                        Rgba::new(0, 0, 0, 0.0),
                        Some(Rgba::new(255, 134, 86, 0.22 + 0.26 * p)),
                        None,
                        Rgba::new(255, 148, 96, 0.72 + 0.28 * p),
                    )
                } else {
                    (
                        Rgba::new(0, 0, 0, 0.0),
                        Rgba::new(0, 0, 0, 0.0),
                        Some(Rgba::new(232, 92, 58, 0.18 + 0.22 * p)),
                        None,
                        Rgba::new(214, 68, 36, 0.72 + 0.24 * p),
                    )
                }
            }
            TaskbarAlertStyle::SoftPlate => {
                if dark_backdrop {
                    (
                        Rgba::new(255, 132, 94, 0.10 + 0.14 * p),
                        Rgba::new(255, 168, 134, 0.08 + 0.12 * p),
                        None,
                        None,
                        Rgba::new(255, 146, 98, 0.72 + 0.28 * p),
                    )
                } else {
                    (
                        Rgba::new(224, 82, 62, 0.12 + 0.14 * p),
                        Rgba::new(196, 54, 36, 0.08 + 0.10 * p),
                        None,
                        None,
                        Rgba::new(204, 52, 32, 0.72 + 0.24 * p),
                    )
                }
            }
            TaskbarAlertStyle::Badge => {
                if dark_backdrop {
                    (
                        Rgba::new(0, 0, 0, 0.0),
                        Rgba::new(0, 0, 0, 0.0),
                        None,
                        Some(Rgba::new(255, 76, 66, 1.0)),
                        Rgba::new(255, 132, 96, 0.68 + 0.28 * p),
                    )
                } else {
                    (
                        Rgba::new(0, 0, 0, 0.0),
                        Rgba::new(0, 0, 0, 0.0),
                        None,
                        Some(Rgba::new(235, 56, 48, 1.0)),
                        Rgba::new(220, 62, 46, 0.68 + 0.28 * p),
                    )
                }
            }
        };
        match effect {
            NotificationIconEffect::Flash => Self {
                lift: 0.0,
                scale_x: 1.0,
                scale_y: 1.0,
                opacity: 1.0,
                plate_fill,
                plate_border,
                glow_color,
                badge_color,
                pill_color: Some(pill_color),
                pulse: p,
            },
            NotificationIconEffect::Bounce => Self {
                lift: if animations_enabled { motion.lift } else { 0.0 },
                scale_x: if animations_enabled { 1.0 + 0.075 * motion.squash } else { 1.0 },
                scale_y: if animations_enabled { 1.0 - 0.085 * motion.squash } else { 1.0 },
                opacity: 1.0,
                plate_fill,
                plate_border,
                glow_color,
                badge_color,
                pill_color: Some(pill_color),
                pulse: p,
            },
            NotificationIconEffect::Off => Self::neutral(),
        }
    }

    pub fn for_tray(
        effect: TrayNotificationEffect,
        motion: AttentionMotion,
        dark_backdrop: bool,
        animations_enabled: bool,
    ) -> Self {
        if !motion.active
            || matches!(
                effect,
                TrayNotificationEffect::NativeBlink | TrayNotificationEffect::Off
            )
        {
            return Self::neutral();
        }
        let p = if !animations_enabled {
            0.0
        } else if effect == TrayNotificationEffect::Bounce {
            motion.flash
        } else {
            motion.pulse
        };
        match effect {
            TrayNotificationEffect::Breathe => {
                let plate_fill = if dark_backdrop {
                    Rgba::new(255, 138, 92, 0.05 + 0.15 * p)
                } else {
                    Rgba::new(228, 88, 56, 0.06 + 0.14 * p)
                };
                Self {
                    lift: 0.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                    opacity: if animations_enabled { 1.0 - 0.66 * p } else { 1.0 },
                    plate_fill,
                    plate_border: Rgba::new(0, 0, 0, 0.0),
                    glow_color: None,
                    badge_color: None,
                    pill_color: None,
                    pulse: p,
                }
            }
            TrayNotificationEffect::Flash => {
                let (plate_fill, plate_border) = if dark_backdrop {
                    (
                        Rgba::new(255, 134, 88, 0.11 + 0.17 * p),
                        Rgba::new(255, 168, 130, 0.08 + 0.12 * p),
                    )
                } else {
                    (
                        Rgba::new(228, 86, 56, 0.12 + 0.16 * p),
                        Rgba::new(208, 66, 40, 0.08 + 0.10 * p),
                    )
                };
                Self {
                    lift: 0.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                    opacity: 1.0,
                    plate_fill,
                    plate_border,
                    glow_color: None,
                    badge_color: None,
                    pill_color: None,
                    pulse: p,
                }
            }
            TrayNotificationEffect::Bounce => {
                let plate_fill = if dark_backdrop {
                    Rgba::new(255, 134, 88, 0.10 + 0.14 * p)
                } else {
                    Rgba::new(228, 86, 56, 0.11 + 0.14 * p)
                };
                Self {
                    lift: if animations_enabled { motion.lift } else { 0.0 },
                    scale_x: if animations_enabled { 1.0 + 0.075 * motion.squash } else { 1.0 },
                    scale_y: if animations_enabled { 1.0 - 0.085 * motion.squash } else { 1.0 },
                    opacity: 1.0,
                    plate_fill,
                    plate_border: Rgba::new(0, 0, 0, 0.0),
                    glow_color: None,
                    badge_color: None,
                    pill_color: None,
                    pulse: p,
                }
            }
            TrayNotificationEffect::NativeBlink | TrayNotificationEffect::Off => Self::neutral(),
        }
    }
}

pub(crate) fn draw_taskbar_attention_glow_horizontal(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    expand_downward: bool,
    glow: Rgba,
) {
    if glow.a <= 0.002 || w <= 1.0 || h <= 1.0 {
        return;
    }
    let glow_h = (h * 0.54).clamp(13.0, 23.0).min(h);
    if expand_downward {
        fill_vertical_gradient_round_rect(
            dc,
            x,
            y,
            w,
            glow_h,
            r,
            glow,
            glow.with_alpha(glow.a * 0.32),
            glow.with_alpha(0.0),
        );
    } else {
        fill_vertical_gradient_round_rect(
            dc,
            x,
            y + h - glow_h,
            w,
            glow_h,
            r,
            glow.with_alpha(0.0),
            glow.with_alpha(glow.a * 0.32),
            glow,
        );
    }
}

pub(crate) fn draw_taskbar_attention_glow_vertical(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    left_bar: bool,
    glow: Rgba,
) {
    if glow.a <= 0.002 || w <= 1.0 || h <= 1.0 {
        return;
    }
    let glow_w = (w * 0.54).clamp(13.0, 23.0).min(w);
    if left_bar {
        fill_horizontal_gradient_round_rect(
            dc,
            x,
            y,
            glow_w,
            h,
            r,
            glow,
            glow.with_alpha(glow.a * 0.32),
            glow.with_alpha(0.0),
        );
    } else {
        fill_horizontal_gradient_round_rect(
            dc,
            x + w - glow_w,
            y,
            glow_w,
            h,
            r,
            glow.with_alpha(0.0),
            glow.with_alpha(glow.a * 0.32),
            glow,
        );
    }
}

pub(crate) fn draw_taskbar_attention_badge(
    dc: &ID2D1DeviceContext,
    icon_right: f32,
    icon_top: f32,
    icon_sz: f32,
    badge_col: Rgba,
    dark_backdrop: bool,
    pulse: f32,
) {
    let p = pulse.clamp(0.0, 1.0);
    let r = (icon_sz * 0.145).clamp(3.2, 4.6) * (1.0 + 0.08 * p);
    let bx = icon_right - r * 0.22;
    let by = icon_top + r * 0.22;
    if p > 0.01 {
        let aura_r = r + 1.8 + 2.8 * p;
        let aura_a = (if dark_backdrop { 0.34 } else { 0.28 }) * p;
        fill_circle(dc, bx, by, aura_r, badge_col.with_alpha(aura_a));
    }
    let halo = if dark_backdrop {
        Rgba::new(16, 18, 24, 0.76)
    } else {
        Rgba::new(255, 255, 255, 0.90)
    };
    fill_circle(dc, bx, by, r + 1.35, halo);
    fill_circle(dc, bx, by, r, badge_col);
    stroke_circle(dc, bx, by, (r - 0.35).max(1.0), 0.7, Rgba::new(255, 255, 255, 0.28));
}

pub(crate) fn attention_motion(started: Option<Instant>, now: Instant) -> AttentionMotion {
    let Some(started) = started else {
        return AttentionMotion::default();
    };
    const PREP_END: f32 = 0.07;
    const HOP1_END: f32 = 0.45;
    const SQUASH1_END: f32 = 0.53;
    const HOP2_END: f32 = 0.81;

    let elapsed = now.saturating_duration_since(started).as_secs_f32();
    let pulse = organic_breathe_curve(
        elapsed.rem_euclid(BREATHE_CYCLE_SECS),
        BREATHE_INHALE_END,
        BREATHE_EXHALE_END,
    );

    let t = elapsed % CYCLE_SECS;
    let flash = organic_breathe_curve(t, 0.34, SETTLE_END);

    let (lift, squash) = if t < PREP_END {
        let u = (t / PREP_END).clamp(0.0, 1.0);
        let s = (std::f32::consts::PI * u).sin();
        (0.0, 0.50 * s * s)
    } else if t < HOP1_END {
        let u = ((t - PREP_END) / (HOP1_END - PREP_END)).clamp(0.0, 1.0);
        let arc = (4.0 * u * (1.0 - u)).max(0.0);
        let stretch = -0.45 * (1.0 - 2.0 * u).abs() * (std::f32::consts::PI * u).sin();
        (arc, stretch)
    } else if t < SQUASH1_END {
        let u = ((t - HOP1_END) / (SQUASH1_END - HOP1_END)).clamp(0.0, 1.0);
        let s = (std::f32::consts::PI * u).sin();
        (0.0, 0.85 * s * s)
    } else if t < HOP2_END {
        let u = ((t - SQUASH1_END) / (HOP2_END - SQUASH1_END)).clamp(0.0, 1.0);
        let arc = 0.48 * (4.0 * u * (1.0 - u)).max(0.0);
        let stretch = -0.24 * (1.0 - 2.0 * u).abs() * (std::f32::consts::PI * u).sin();
        (arc, stretch)
    } else if t < SETTLE_END {
        let u = ((t - HOP2_END) / (SETTLE_END - HOP2_END)).clamp(0.0, 1.0);
        let s = (std::f32::consts::PI * u).sin();
        (0.0, 0.42 * s * s)
    } else {
        (0.0, 0.0)
    };

    AttentionMotion {
        active: true,
        pulse,
        lift,
        squash,
        flash,
    }
}

pub(super) fn toast_clock() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    (i64::from(ft.dwHighDateTime) << 32) | i64::from(ft.dwLowDateTime)
}

pub(super) fn new_toasts<'a>(
    previous: &[NotificationItem],
    current: &'a [NotificationItem],
    started_at: i64,
    now: i64,
) -> impl Iterator<Item = &'a NotificationItem> {
    const FRESHNESS: i64 = 15 * 10_000_000;
    const CLOCK_SKEW: i64 = 5 * 10_000_000;
    let previous: HashSet<_> = previous.iter().map(|n| (n.id, n.arrival_time)).collect();
    current.iter().filter(move |n| {
        !n.read
            && n.arrival_time >= started_at.max(now.saturating_sub(FRESHNESS))
            && n.arrival_time <= now.saturating_add(CLOCK_SKEW)
            && !previous.contains(&(n.id, n.arrival_time))
    })
}

pub(super) struct ToastAppMatch<'a> {
    item: &'a NotificationItem,
    app_id: String,
    tokens: Vec<String>,
}

impl<'a> ToastAppMatch<'a> {
    pub fn new(item: &'a NotificationItem) -> Self {
        Self {
            item,
            app_id: item.raw_app_id.replace('/', "\\"),
            tokens: collect_app_match_tokens(&item.raw_app_id, &item.app_name),
        }
    }

    pub fn best_entry<'b>(&self, entries: &'b [TaskbarEntry]) -> Option<&'b TaskbarEntry> {
        entries
            .iter()
            .filter_map(|entry| {
                let score = self.entry_score(entry);
                (score > 0).then_some(((score, entry.is_running()), entry))
            })
            .max_by_key(|&(score, _)| score)
            .map(|(_, entry)| entry)
    }

    pub fn best_tray<'b>(&self, icons: &'b [TrayIconEntry]) -> Option<&'b TrayIconEntry> {
        let index =
            pick_notification_tray_match(&self.item.raw_app_id, &self.item.app_name, icons)?;
        let fallback = &icons[index];
        let title = self.item.title.trim().to_lowercase();
        if fallback.owner_pid == 0 || title.chars().count() < 3 {
            return Some(fallback);
        }
        // One process can own both an ordinary tray entry and a separate message icon.
        icons
            .iter()
            .filter(|icon| icon.owner_pid == fallback.owner_pid)
            .filter_map(|icon| {
                let tip = icon
                    .tooltip
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
                let specific =
                    tip.chars().count() >= 3 && (tip.contains(&title) || title.contains(&tip));
                specific.then_some(((tip == title, tip.chars().count()), icon))
            })
            .max_by_key(|&(score, _)| score)
            .map(|(_, icon)| icon)
            .or(Some(fallback))
    }

    fn identity_score(&self, aumid: Option<&str>, exe: &str) -> u8 {
        if !self.app_id.is_empty()
            && (aumid.is_some_and(|id| id.eq_ignore_ascii_case(&self.app_id))
                || exe.eq_ignore_ascii_case(&self.app_id))
        {
            return 3;
        }
        if Path::new(exe)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| {
                !["app", "windows", "microsoft"]
                    .iter()
                    .any(|name| stem.eq_ignore_ascii_case(name))
                    && self
                        .tokens
                        .iter()
                        .any(|token| token.eq_ignore_ascii_case(stem))
            })
        {
            return 1;
        }
        0
    }

    fn entry_score(&self, entry: &TaskbarEntry) -> u8 {
        let mut score = entry
            .windows
            .iter()
            .map(|window| {
                self.identity_score(window.app_user_model_id.as_deref(), &window.exe_path)
            })
            .max()
            .unwrap_or(0);
        if let Some(pin) = &entry.pinned {
            score =
                score.max(self.identity_score(pin.app_user_model_id.as_deref(), &pin.target_exe));
        }
        if !self.item.app_name.is_empty() && entry.label.eq_ignore_ascii_case(&self.item.app_name) {
            score = score.max(2);
        }
        score
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::time::Duration;

    #[test]
    fn message_icon_effect_defaults_to_breathe_highlight_and_each_mode_is_exclusive() {
        let mut cfg: Config = toml::from_str("").unwrap();
        assert_eq!(
            cfg.effective_notification_icon_effect(),
            NotificationIconEffect::Flash
        );
        assert_eq!(cfg.taskbar_alert_style, TaskbarAlertStyle::Glow);
        assert_eq!(
            cfg.effective_tray_notification_effect(),
            TrayNotificationEffect::Breathe
        );
        let sample_motion = AttentionMotion {
            active: true,
            pulse: 0.75,
            lift: 0.8,
            squash: 0.4,
            flash: 0.8,
        };
        let flash_glow = AttentionFrame::for_taskbar(
            cfg.effective_notification_icon_effect(),
            TaskbarAlertStyle::Glow,
            sample_motion,
            false,
            false,
            true,
        );
        assert_eq!(flash_glow.lift, 0.0);
        assert_eq!((flash_glow.scale_x, flash_glow.scale_y), (1.0, 1.0));
        assert_eq!(flash_glow.opacity, 1.0);
        assert_eq!(flash_glow.plate_fill.a, 0.0);
        assert!(flash_glow.glow_color.is_some_and(|c| c.a > 0.25));
        assert!(flash_glow.badge_color.is_none());
        assert!(flash_glow.pill_color.is_some());

        let soft = AttentionFrame::for_taskbar(
            cfg.effective_notification_icon_effect(),
            TaskbarAlertStyle::SoftPlate,
            sample_motion,
            false,
            true,
            true,
        );
        assert!(soft.plate_fill.a > 0.14 && soft.plate_fill.a < 0.30);
        assert!(soft.plate_border.a > 0.10 && soft.plate_border.a < 0.25);
        assert!(soft.glow_color.is_none() && soft.badge_color.is_none());

        let badge = AttentionFrame::for_taskbar(
            cfg.effective_notification_icon_effect(),
            TaskbarAlertStyle::Badge,
            sample_motion,
            false,
            true,
            true,
        );
        assert_eq!(badge.plate_fill.a, 0.0);
        assert_eq!(badge.plate_border.a, 0.0);
        assert!(badge.glow_color.is_none());
        assert!(badge.badge_color.is_some_and(|c| c.a > 0.9));
        assert!(badge.pill_color.is_some());

        let breathe_tray = AttentionFrame::for_tray(TrayNotificationEffect::Breathe, sample_motion, true, true);
        assert!(breathe_tray.opacity < 0.65 && breathe_tray.opacity > 0.35);
        assert!(breathe_tray.plate_fill.a > 0.10 && breathe_tray.plate_fill.a < 0.25);
        assert_eq!(breathe_tray.plate_border.a, 0.0);
        assert_eq!(breathe_tray.pulse, 0.75);

        cfg = toml::from_str("notification_icon_effect = 'bounce'").unwrap();
        let bounce = AttentionFrame::for_taskbar(
            cfg.effective_notification_icon_effect(),
            cfg.taskbar_alert_style,
            sample_motion,
            false,
            true,
            true,
        );
        assert_eq!(bounce.lift, 0.8);
        assert!(bounce.scale_x > 1.0 && bounce.scale_y < 1.0);
        assert_eq!(bounce.opacity, 1.0);
        assert!(bounce.glow_color.is_some() && bounce.pill_color.is_some());

        assert_eq!(
            AttentionFrame::for_tray(TrayNotificationEffect::NativeBlink, sample_motion, false, true).plate_fill.a,
            0.0
        );

        cfg.notification_icon_effect = NotificationIconEffect::Off;
        let off = AttentionFrame::for_taskbar(
            cfg.effective_notification_icon_effect(),
            cfg.taskbar_alert_style,
            sample_motion,
            true,
            false,
            true,
        );
        assert_eq!((off.lift, off.scale_x, off.scale_y, off.opacity, off.plate_fill.a), (0.0, 1.0, 1.0, 1.0, 0.0));
        assert!(off.glow_color.is_none() && off.badge_color.is_none() && off.pill_color.is_none());
    }

    #[test]
    fn attention_pulses_breathe_continuously_with_rest_wake_and_settle_cleanly() {
        let start = Instant::now();
        let mut pulses = AttentionPulses::default();
        assert!(pulses.record_persistent("app", start));
        let first_peak = start + Duration::from_millis(260);
        // Coalesces without resetting phase
        assert!(!pulses.record_persistent("app", start + Duration::from_secs(2)));
        assert!((pulses.wave("app", first_peak) - 1.0).abs() < 1e-4);
        assert_eq!(pulses.wave("other", first_peak), 0.0);

        // Organic breathing curve peaks smoothly at 850ms, fades gently, and rests in [2100..2600)
        let breathe_peak = start + Duration::from_millis(850);
        let peak_motion = pulses.motion("app", breathe_peak);
        assert!((peak_motion.pulse - 1.0).abs() < 1e-4);
        assert!(pulses.needs_vsync_for_taskbar("app", NotificationIconEffect::Flash, true, breathe_peak));
        assert!(pulses.is_animating_for_taskbar("app", NotificationIconEffect::Flash, true, breathe_peak));
        assert!(pulses.needs_vsync_for_tray("app", TrayNotificationEffect::Breathe, true, breathe_peak));
        assert!(pulses.is_animating_for_tray("app", TrayNotificationEffect::Breathe, true, breathe_peak));

        let breathe_rest = start + Duration::from_millis(2300);
        assert_eq!(pulses.motion("app", breathe_rest).pulse, 0.0);
        assert!(!pulses.needs_vsync_for_taskbar("app", NotificationIconEffect::Flash, true, breathe_rest));
        assert!(!pulses.is_animating_for_taskbar("app", NotificationIconEffect::Flash, true, breathe_rest));
        assert!(!pulses.needs_vsync_for_tray("app", TrayNotificationEffect::Breathe, true, breathe_rest));
        let breathe_wake = pulses
            .next_wake_delay_ms_for_tray("app", TrayNotificationEffect::Breathe, true, breathe_rest)
            .expect("breathe rest window schedules wake timer");
        assert!((250..=350).contains(&breathe_wake));
        let flash_wake = pulses
            .next_wake_delay_ms_for_taskbar("app", NotificationIconEffect::Flash, true, breathe_rest)
            .expect("flash rest window schedules wake timer");
        assert!((250..=350).contains(&flash_wake));

        // Continues breathing smoothly past 78s without settling flat
        let breathe_78s_peak = start + Duration::from_millis(30 * 2600 + 850);
        assert!((pulses.motion("app", breathe_78s_peak).pulse - 1.0).abs() < 1e-3);
        assert!(pulses.needs_vsync_for_taskbar("app", NotificationIconEffect::Flash, true, breathe_78s_peak));
        let rest_frame = AttentionFrame::for_taskbar(
            NotificationIconEffect::Flash,
            TaskbarAlertStyle::Glow,
            pulses.motion("app", breathe_rest),
            false,
            false,
            true,
        );
        assert!(rest_frame.glow_color.is_some_and(|c| c.a >= 0.17));

        // Landing squash at 490ms and secondary hop peak at 670ms
        let squash_mid = pulses.motion("app", start + Duration::from_millis(490));
        assert_eq!(squash_mid.lift, 0.0);
        assert!(squash_mid.squash > 0.8);
        let hop2_peak = pulses.motion("app", start + Duration::from_millis(670));
        assert!((hop2_peak.lift - 0.48).abs() < 1e-3);

        // Bounce continues looping past 72s, pausing VSync during its static rest window [0.95..1.50).
        let loop_72s = start + Duration::from_millis(48 * 1500 + 260);
        assert!((pulses.wave("app", loop_72s) - 1.0).abs() < 1e-4);
        assert!(pulses.needs_vsync_for_taskbar("app", NotificationIconEffect::Bounce, true, loop_72s));
        let loop_72s_rest = start + Duration::from_millis(48 * 1500 + 1200);
        assert!(!pulses.needs_vsync_for_taskbar("app", NotificationIconEffect::Bounce, true, loop_72s_rest));
        let wake_ms = pulses
            .next_wake_delay_ms_for_taskbar("app", NotificationIconEffect::Bounce, true, loop_72s_rest)
            .expect("rest window schedules wake timer");
        assert!((250..=350).contains(&wake_ms));

        assert!(pulses.remove("app"));
        assert!(pulses.is_empty());
    }

    #[test]
    fn tray_blink_and_toast_sources_clear_independently_of_window_flash() {
        let start = Instant::now();
        let mut pulses = AttentionPulses::default();
        assert!(pulses.record_tray_blink("wechat_tray", start));
        assert!(pulses.record_toast("qq_app", start));
        assert!(!pulses.record_persistent("qq_app", start + Duration::from_secs(1)));

        // Clearing toast only removes toast-only sources, keeping window_flash entries
        assert!(pulses.record_toast("mail_app", start));
        assert!(pulses.retain_toasts(|_| false));
        assert!(!pulses.contains("mail_app"));
        assert!(pulses.contains("qq_app"));

        assert!(pulses.retain_tray_blinks(|key| key != "wechat_tray"));
        assert!(!pulses.contains("wechat_tray"));
    }

    #[test]
    fn toast_replacement_does_not_replay_previous_or_startup_notifications() {
        let now = 1_000_000_000;
        let notification = |id, arrival_time| NotificationItem {
            id,
            arrival_time,
            ..Default::default()
        };
        let previous = [notification(42, now - 20)];
        let current = [
            notification(42, now - 20),
            notification(42, now - 10),
            notification(2, now - 200),
            notification(3, now + 5 * 10_000_000),
            notification(4, now + 5 * 10_000_000 + 1),
        ];
        let arrivals: Vec<_> = new_toasts(&previous, &current, now - 100, now)
            .map(|item| item.arrival_time)
            .collect();
        assert_eq!(arrivals, vec![now - 10, now + 5 * 10_000_000]);
    }

    #[test]
    fn tray_bounce_preserves_plate_color_in_dark_and_light_modes() {
        let now = Instant::now();
        let motion = attention_motion(Some(now - Duration::from_millis(120)), now);
        let dark = AttentionFrame::for_tray(TrayNotificationEffect::Bounce, motion, true, true);
        let light = AttentionFrame::for_tray(TrayNotificationEffect::Bounce, motion, false, true);
        assert!(dark.plate_fill.r > 0.5);
        assert!(light.plate_fill.r > 0.5);
    }
}
