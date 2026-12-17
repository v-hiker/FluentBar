use super::*;
use crate::accessibility::{self, Action, Control, Role};
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_LEFT, VK_RIGHT};

const FIXED: &[(BarControlKind, &str)] = &[
    (BarControlKind::Start, "start"),
    (BarControlKind::Search, "search"),
    (BarControlKind::TaskView, "task-view"),
    (BarControlKind::AppOverflow, "more-apps"),
    (BarControlKind::TrayOverflow, "more-icons"),
    (BarControlKind::SysMonitor, "monitor"),
    (BarControlKind::ImeMode, "ime-mode"),
    (BarControlKind::ImeBrand, "ime-list"),
    (BarControlKind::QuickSettings, "quick-settings"),
    (BarControlKind::Clock, "clock"),
    (BarControlKind::Notifications, "notifications"),
    (BarControlKind::ShowDesktop, "desktop"),
];

#[derive(Clone, Copy)]
pub(super) enum Target {
    Control(BarControlKind),
    App(usize),
}

pub(super) fn app_slot_fallback_contains(
    x: f32,
    y: f32,
    slot_rect: HitRect,
    bar_top: f32,
    bar_height: f32,
) -> bool {
    let min_y = slot_rect.y.min(bar_top) - 4.;
    let max_y = (slot_rect.y + slot_rect.h).max(bar_top + bar_height) + 4.;
    x >= slot_rect.x - 6. && x <= slot_rect.x + slot_rect.w + 6. && y >= min_y && y <= max_y
}

impl BarViewState {
    pub(super) fn control_rect(&self, kind: BarControlKind) -> HitRect {
        use BarControlKind::*;
        match kind {
            Start => self.start_rect,
            Search => self.search_rect,
            TaskView => self.task_view_rect,
            AppOverflow => self.app_overflow_rect,
            TrayOverflow => self.tray_overflow_rect,
            TrayItem(i) => self
                .tray_rects
                .get(i)
                .map(|(r, _)| *r)
                .unwrap_or(HitRect::new(0., 0., 0., 0.)),
            SysMonitor => self.sys_monitor_rect,
            ImeMode => self.ime_mode_rect,
            ImeBrand => self.ime_brand_rect,
            QuickSettings => self.qs_capsule_rect,
            Clock => self.clock_rect,
            Notifications => self.notif_rect,
            ShowDesktop => self.show_desktop_rect,
        }
    }

    pub(super) fn control_at(&self, x: f32, y: f32) -> Option<BarControlKind> {
        FIXED
            .iter()
            .find_map(|&(kind, _)| {
                let r = self.control_rect(kind);
                (r.w > 0. && r.h > 0. && r.contains(x, y)).then_some(kind)
            })
            .or_else(|| {
                self.tray_rects
                    .iter()
                    .position(|(r, _)| r.contains(x, y))
                    .map(BarControlKind::TrayItem)
            })
    }

    fn app_slots(&self) -> impl Iterator<Item = (&TaskbarEntry, HitRect)> {
        self.entries
            .iter()
            .zip(&self.slots)
            .take(self.visible_app_count)
            .map(|(e, slot)| {
                let r = slot.hit_rect;
                (
                    e,
                    HitRect::new(
                        r.left as f32,
                        r.top as f32,
                        (r.right - r.left) as f32,
                        (r.bottom - r.top) as f32,
                    ),
                )
            })
    }

    pub(super) fn pointer_target(
        &self,
        x: f32,
        y: f32,
        pressed_tray: Option<&str>,
        pressed_app: Option<usize>,
        promoted: &[TrayIconEntry],
    ) -> Option<Target> {
        if let Some(kind) = self.control_at(x, y) {
            return Some(Target::Control(kind));
        }
        if let Some(i) =
            pressed_tray.and_then(|id| self.tray_rects.iter().position(|(_, ti)| {
                promoted.get(*ti).is_some_and(|entry| entry.key == id)
            }))
        {
            return Some(Target::Control(BarControlKind::TrayItem(i)));
        }
        let slot = self
            .app_slots()
            .position(|(_, r)| r.contains(x, y))
            .or_else(|| {
                let i = pressed_app?;
                let (_, r) = self.app_slots().nth(i)?;
                let top = (self.bar_y - self.ov_y) as f32 / self.scale.max(1.);
                let height = self.bar_h as f32 / self.scale.max(1.);
                app_slot_fallback_contains(x, y, r, top, height).then_some(i)
            })?;
        Some(Target::App(slot))
    }

    fn resolve_target(&self, key: &str, promoted: &[TrayIconEntry]) -> Option<(Target, HitRect)> {
        let (target, rect) = if let Some(id) = key.strip_prefix("app:") {
            let (index, (_, r)) = self
                .app_slots()
                .enumerate()
                .find(|(_, (e, _))| e.key == id)?;
            (Target::App(index), r)
        } else if let Some(id) = key.strip_prefix("tray:") {
            let (index, (r, _)) = self
                .tray_rects
                .iter()
                .enumerate()
                .find(|(_, (_, ti))| promoted.get(*ti).is_some_and(|entry| entry.key == id))?;
            (Target::Control(BarControlKind::TrayItem(index)), *r)
        } else {
            let kind = FIXED.iter().find(|(_, id)| *id == key)?.0;
            (Target::Control(kind), self.control_rect(kind))
        };
        (rect.w > 0. && rect.h > 0.).then_some((target, rect))
    }

    pub(super) fn draw_keyboard_focus(
        &self,
        ctrl_y: f32,
        ctrl_h: f32,
        ctrl_r: f32,
        pal: &ThemePalette,
        promoted: &[TrayIconEntry],
    ) {
        let Some((_, r)) = accessibility::focused_key(self.overlay_hwnd)
            .and_then(|key| self.resolve_target(&key, promoted))
        else {
            return;
        };
        let r = HitRect::new(r.x, ctrl_y, r.w, ctrl_h);
        let outer_r = ctrl_r.min(r.w * 0.5).min(r.h * 0.5);
        crate::render::draw_fluent_focus_ring(&self.surface.dc, r, outer_r, pal);
    }

    pub(super) fn publish_controls(&self, lang: Lang, ime: &ImeStatus, sys: &SystemState, promoted: &[TrayIconEntry]) {
        fn geometry(h: &mut DefaultHasher, r: HitRect) {
            [r.x, r.y, r.w, r.h].map(f32::to_bits).hash(h);
        }
        let zh = lang == Lang::ZhCn;
        let mut hash = DefaultHasher::new();
        (
            zh,
            self.scale.to_bits(),
            &self.mon.device_name,
            &self.cached_time_str,
            &self.cached_date_str,
            &ime.profile_name,
            &ime.mode_tooltip,
            sys.unread_notifications,
        )
            .hash(&mut hash);
        for &(kind, _) in FIXED {
            geometry(&mut hash, self.control_rect(kind));
        }
        for (e, r) in self.app_slots() {
            (&e.key, &e.label, e.windows.len(), e.any_active).hash(&mut hash);
            geometry(&mut hash, r);
        }
        for (r, ti) in &self.tray_rects {
            let Some(e) = promoted.get(*ti) else { continue };
            (&e.key, &e.tooltip, &e.exe_name).hash(&mut hash);
            geometry(&mut hash, *r);
        }
        if !accessibility::needs_update(self.overlay_hwnd, hash.finish()) {
            return;
        }
        let s = strings(lang);
        let mut controls = Vec::new();
        let mut add = |key: String, name: String, rect: HitRect| {
            if rect.w > 0. && rect.h > 0. {
                controls.push(Control {
                    key,
                    name,
                    rect,
                    role: Role::Button,
                    enabled: true,
                });
            }
        };
        for &(kind, id) in FIXED {
            use BarControlKind::*;
            let name = match kind {
                Start => s.start_tooltip.into(),
                Search => s.search_tooltip.into(),
                TaskView => s.task_view_tooltip.into(),
                AppOverflow => s.app_overflow_tooltip.into(),
                TrayOverflow => s.tray_expand.into(),
                SysMonitor => if zh {
                    "系统监控，打开任务管理器"
                } else {
                    "System monitor, open Task Manager"
                }
                .into(),
                ImeMode => {
                    if ime.mode_tooltip.is_empty() {
                        s.ime_switch_mode.into()
                    } else {
                        ime.mode_tooltip.clone()
                    }
                }
                ImeBrand => format!(
                    "{} {}",
                    if zh { "输入法" } else { "Input method" },
                    ime.profile_name
                ),
                QuickSettings => if zh { "快速设置" } else { "Quick settings" }.into(),
                Clock => format!(
                    "{} {} {}",
                    if zh { "日历" } else { "Calendar" },
                    self.cached_time_str,
                    self.cached_date_str
                ),
                Notifications => {
                    if zh {
                        format!("通知中心，{} 条未读", sys.unread_notifications)
                    } else {
                        format!("Notifications, {} unread", sys.unread_notifications)
                    }
                }
                ShowDesktop => s.show_desktop_tooltip.into(),
                TrayItem(_) => continue,
            };
            add(id.into(), name, self.control_rect(kind));
        }
        for (e, r) in self.app_slots() {
            let state = match (e.windows.len(), zh) {
                (0, true) => "已固定".into(),
                (0, false) => "Pinned".into(),
                (n, true) => format!("{n} 个窗口"),
                (n, false) => format!("{n} windows"),
            };
            let active = if e.any_active {
                if zh {
                    " · 当前"
                } else {
                    " · Active"
                }
            } else {
                ""
            };
            add(
                format!("app:{}", e.key),
                format!("{} · {state}{active}", e.label),
                r,
            );
        }
        for (r, ti) in &self.tray_rects {
            let Some(e) = promoted.get(*ti) else { continue };
            let name = if e.tooltip.is_empty() {
                &e.exe_name
            } else {
                &e.tooltip
            };
            add(
                format!("tray:{}", e.key),
                if name.is_empty() {
                    if zh { "托盘图标" } else { "Tray icon" }.into()
                } else {
                    name.clone()
                },
                *r,
            );
        }
        controls.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        let name = format!(
            "Batten {} · {}",
            if zh { "任务栏" } else { "taskbar" },
            self.mon.device_name
        );
        accessibility::publish(self.overlay_hwnd, &name, self.scale, controls);
    }
}

impl TaskbarManager {
    pub fn focus_keyboard_on_monitor(&mut self, mon: &MonitorDesc, reverse: bool) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let Some(idx) = self
            .bars
            .iter()
            .position(|b| b.mon.handle == mon.handle)
            .or_else(|| self.bars.iter().position(|b| b.mon.is_primary))
        else {
            return;
        };
        let monitor = self.bars[idx].mon.clone();
        self.reveal_for_hotkey(Some(&monitor), true);
        let hwnd = self.bars[idx].overlay_hwnd;
        if self.activate_bar_overlay(hwnd) {
            unsafe {
                let _ = SetFocus(hwnd);
            }
            self.render_bar(idx);
            accessibility::key_down(hwnd, if reverse { VK_LEFT.0 } else { VK_RIGHT.0 });
        }
    }

    pub(super) fn keyboard_message(
        &mut self,
        hwnd: HWND,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
    ) -> Option<LRESULT> {
        use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KILLFOCUS};
        if !matches!(
            msg,
            WM_KEYDOWN | WM_KILLFOCUS | accessibility::WM_ACCESS_ACTION
        ) {
            return None;
        }
        let idx = self.bars.iter().position(|b| b.overlay_hwnd == hwnd)?;
        if msg == WM_KILLFOCUS {
            self.bars[idx].needs_render = true;
            self.wake_vsync();
            return None;
        }
        if msg == WM_KEYDOWN {
            if w.0 == VK_ESCAPE.0 as usize {
                accessibility::clear_focus(hwnd);
                if let Some(target) = self.last_external_fg_hwnd() {
                    force_activate_window(target);
                }
                self.render_bar(idx);
            } else if !accessibility::key_down(hwnd, w.0 as u16) {
                return None;
            }
        } else if let Some(req) = accessibility::take_request(hwnd, w, l) {
            let bar = &self.bars[idx];
            let (target, _) = bar.resolve_target(&req.key, &self.tray_promoted)?;
            match req.action {
                Action::Focus => {
                    self.activate_bar_overlay(hwnd);
                    self.render_bar(idx);
                }
                Action::Invoke if !bar.drag_active && !bar.tray_drag_active => {
                    let edge_coord = match self.cfg.bar_edge {
                        BarEdge::Top => bar.bar_y + bar.bar_h,
                        BarEdge::Bottom => bar.bar_y,
                        BarEdge::Left => bar.bar_x + bar.bar_w,
                        BarEdge::Right => bar.bar_x,
                    };
                    self.activate_target(idx, Some(target), edge_coord, self.last_external_fg, None);
                }
                _ => {}
            }
        }
        Some(LRESULT(0))
    }
}

#[cfg(test)]
#[path = "controls_tests.rs"]
mod tests;
