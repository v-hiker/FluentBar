use super::*;
use crate::accessibility::{focus_control, focused_key, Control, Role};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F6, VK_NEXT, VK_PRIOR};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GA_ROOTOWNER, WM_KILLFOCUS, WM_SETFOCUS, WM_SHOWWINDOW,
};

pub(super) unsafe fn owned_window_focus(hwnd: HWND, msg: u32, w: WPARAM, ud: &WndUd) {
    match msg {
        WM_KILLFOCUS => {
            let next = HWND(w.0 as *mut _);
            let owned = !next.0.is_null() && GetAncestor(next, GA_ROOTOWNER) == hwnd;
            ud.owned_dialog_focus
                .replace(if owned { focused_key(hwnd) } else { None });
        }
        WM_SETFOCUS => {
            if let Some(origin) = ud.owned_dialog_focus.take() {
                focus_control(hwnd, &origin);
            }
        }
        WM_SHOWWINDOW if w.0 == 0 => {
            ud.owned_dialog_focus.take();
        }
        _ => {}
    }
}

#[derive(Default)]
pub(super) struct PopupFocus {
    open: bool,
    origin: Option<String>,
}

impl PopupFocus {
    pub(super) fn transition(
        &mut self,
        hwnd: HWND,
        open: bool,
        controls: &[(usize, Control)],
        hits: &[HitItem],
    ) -> Option<String> {
        if self.open == open {
            return None;
        }
        self.open = open;
        if !open {
            return self.origin.take();
        }
        self.origin = focused_key(hwnd);
        self.origin.as_ref()?;
        controls
            .iter()
            .find(|(i, c)| {
                c.role == Role::Toggle(true) || hits[*i].act == SettingAct::CancelCloseConfirm
            })
            .or_else(|| controls.first())
            .map(|(_, c)| c.key.clone())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Region {
    Navigation,
    Content,
    Inspector,
}

impl SettingsWindow {
    fn key_region(&self, idx: usize) -> Option<Region> {
        let hit = &self.hits[idx];
        if matches!(
            hit.act,
            SettingAct::Tab(_) | SettingAct::FocusSettingsSearch | SettingAct::ClearSettingsSearch
        ) {
            return Some(Region::Navigation);
        }
        if hit.rect.y < HEADER_H || hit.rect.x < self.navigation_width() {
            return None;
        }
        if hit.rect.x >= self.w_log as f32 - self.inspector_width() {
            return Some(Region::Inspector);
        }
        Some(Region::Content)
    }

    pub(super) fn navigate_keyboard(
        &mut self,
        vk: u16,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> bool {
        if vk != VK_F6.0 && vk != VK_PRIOR.0 && vk != VK_NEXT.0 {
            return false;
        }
        if self.info_modal.is_some() && vk != VK_F6.0 {
            let distance = self.modal_card_rect.map_or(self.h_log as f32, |r| r.h);
            let offset = (distance - 100.0).max(32.0);
            let direction = if vk == VK_NEXT.0 { 1.0 } else { -1.0 };
            self.modal_scroll_y =
                (self.modal_scroll_y + direction * offset).clamp(0.0, self.modal_max_scroll);
            self.render_and_present(engine, cfg);
            return true;
        }
        if self.info_modal.is_some()
            || self.open_combo.is_some()
            || self.pending_close_confirm
            || self.search_popup_rect.is_some()
        {
            return true;
        }
        let s = strings(Lang::resolve(cfg.language));
        let controls = self.access_controls(s, cfg);
        let key = focused_key(self.hwnd);
        let focus = controls.iter().find(|(_, c)| Some(&c.key) == key.as_ref());
        let region = focus.and_then(|(i, _)| self.key_region(*i));
        if vk == VK_F6.0 {
            let mut regions = [Region::Navigation, Region::Content, Region::Inspector];
            if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 {
                regions.reverse();
            }
            let next = regions
                .iter()
                .position(|r| Some(*r) == region)
                .map_or(0, |i| i + 1);
            for region in regions.iter().cycle().skip(next).take(regions.len()) {
                let mut candidates = controls
                    .iter()
                    .filter(|(i, _)| self.key_region(*i) == Some(*region));
                let target = if *region == Region::Navigation {
                    candidates
                        .clone()
                        .find(|(i, _)| self.hits[*i].act == SettingAct::Tab(self.tab))
                        .or_else(|| {
                            candidates
                                .clone()
                                .find(|(i, _)| matches!(self.hits[*i].act, SettingAct::Tab(_)))
                        })
                        .or_else(|| candidates.next())
                } else {
                    candidates.next()
                };
                if let Some((_, c)) = target {
                    focus_control(self.hwnd, &c.key);
                    break;
                }
            }
            return true;
        }
        let region = region.unwrap_or(Region::Content);
        let anchor_y = focus.map_or(HEADER_H, |(_, c)| c.rect.y);
        let height = self.h_log as f32;
        let viewport = match region {
            Region::Navigation => {
                let (top, bottom) =
                    Self::navigation_viewport(height, self.navigation_width() < 100.);
                bottom - top
            }
            Region::Content | Region::Inspector => height - HEADER_H,
        };
        let offset = (viewport - 40.).max(32.) * if vk == VK_NEXT.0 { 1. } else { -1. };
        match region {
            Region::Navigation => self.nav_scroll_y += offset,
            Region::Content => self.center_scroll_y += offset,
            Region::Inspector => self.inspector_scroll_y += offset,
        }
        self.clamp_scrolls_for_current_viewport();
        self.render_and_present(engine, cfg);
        if focused_key(self.hwnd).is_none() {
            let candidates = self.access_controls(s, cfg);
            if let Some((_, c)) = candidates
                .iter()
                .filter(|(i, _)| self.key_region(*i) == Some(region))
                .filter(|(i, _)| {
                    region != Region::Navigation || matches!(self.hits[*i].act, SettingAct::Tab(_))
                })
                .min_by(|(_, a), (_, b)| {
                    (a.rect.y - anchor_y)
                        .abs()
                        .total_cmp(&(b.rect.y - anchor_y).abs())
                })
            {
                focus_control(self.hwnd, &c.key);
            }
        }
        true
    }
}
