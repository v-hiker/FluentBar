use super::*;
use crate::taskbar::plugins::ComponentInfo;

pub(super) const COMPONENT_TIMER: usize = 4;

impl SettingsWindow {
    pub(super) fn draw_manager_back(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        fc: &FluentColors,
        lang: Lang,
        parent: &str,
        hovered: Option<usize>,
        pressed: Option<usize>,
        x: f32,
        y: &mut f32,
        width: f32,
    ) {
        let text_width = engine.measure_text_width(parent, &engine.fonts.caption_left, width, 28.0);
        let r = HitRect::new(x, *y, (text_width + 36.0).min(width), 28.0);
        if hovered == Some(hits.len()) || pressed == Some(hits.len()) {
            fill_round_rect(
                dc,
                r.x,
                r.y,
                r.w,
                r.h,
                4.0,
                if pressed == Some(hits.len()) {
                    fc.ctrl_pressed
                } else {
                    fc.nav_hover
                },
            );
        }
        draw_text(
            dc,
            "\u{E72B}",
            &engine.fonts.icon_xs,
            x,
            *y,
            22.0,
            r.h,
            fc.ink_secondary,
        );
        draw_text(
            dc,
            parent,
            &engine.fonts.caption_left,
            x + 25.0,
            *y,
            r.w - 25.0,
            r.h,
            fc.ink_secondary,
        );
        let name = if lang == Lang::ZhCn {
            format!("返回{parent}")
        } else {
            format!("Back to {parent}")
        };
        Self::push_named_hit(
            hits,
            clip,
            r,
            SettingAct::BackFromManager,
            &name,
            Role::Button,
        );
        *y += r.h + 5.0;
    }

    pub(super) fn focus_manager_action(&self, act: SettingAct, cfg: &Config) -> bool {
        let labels = strings(Lang::resolve(cfg.language));
        if let Some((_, control)) = self
            .access_controls(labels, cfg)
            .into_iter()
            .find(|(i, _)| self.hits[*i].act == act)
        {
            return crate::accessibility::focus_control(self.hwnd, &control.key);
        }
        false
    }

    pub(super) fn activate_profile_action(
        &mut self,
        act: pages::profiles::Act,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> SettingsSideEffect {
        use pages::profiles::Act;
        let keyboard = crate::accessibility::focused_key(self.hwnd).is_some();
        let confirming = self.profile_page.has_confirmation();
        let effect =
            self.profile_page
                .activate(act.clone(), self.hwnd, cfg, Lang::resolve(cfg.language));
        let focus = match (confirming, self.profile_page.has_confirmation()) {
            (false, true) => {
                self.profile_confirmation_origin = Some((act, self.center_scroll_y));
                self.center_content_h = 0.0;
                self.center_scroll_y = 0.0;
                keyboard.then_some(Act::Cancel)
            }
            (true, false) => {
                self.profile_confirmation_origin
                    .take()
                    .and_then(|(origin, offset)| {
                        self.center_content_h = 0.0;
                        self.center_scroll_y = offset;
                        keyboard.then_some(origin)
                    })
            }
            _ => (act == Act::EditName).then_some(Act::EditName),
        };
        self.render_and_present(engine, cfg);
        if let Some(action) = focus {
            if !self.focus_manager_action(SettingAct::Profile(action), cfg) {
                self.focus_manager_action(SettingAct::BackFromManager, cfg);
            }
        }
        effect
    }

    pub(super) fn enter_manager(
        &mut self,
        page: ManagerPage,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> SettingsSideEffect {
        let keyboard = crate::accessibility::focused_key(self.hwnd).is_some();
        self.manager_parent_scroll = self.center_scroll_y;
        self.manager_page = Some(page);
        self.center_scroll_y = 0.0;
        self.center_content_h = 0.0;
        self.hovered = None;
        self.pressed = None;
        self.open_combo = None;
        self.search_focused = false;
        self.search_jump_banner = None;
        self.pending_scroll_bottom = false;
        let effect = match page {
            ManagerPage::Profiles => {
                self.profile_page.open(cfg);
                SettingsSideEffect::None
            }
            ManagerPage::Components => {
                self.component_page.set_error(None);
                unsafe {
                    SetTimer(self.hwnd, COMPONENT_TIMER, 2000, None);
                }
                SettingsSideEffect::RefreshComponents
            }
        };
        self.render_and_present(engine, cfg);
        if keyboard {
            self.focus_manager_action(SettingAct::BackFromManager, cfg);
        }
        effect
    }

    pub(super) fn leave_manager(&mut self) {
        match self.manager_page.take() {
            Some(ManagerPage::Profiles) => {
                self.profile_page.leave();
                self.profile_confirmation_origin = None;
            }
            Some(ManagerPage::Components) => unsafe {
                let _ = KillTimer(self.hwnd, COMPONENT_TIMER);
            },
            None => return,
        }
        self.center_scroll_y = self.manager_parent_scroll;
        self.center_content_h = 0.0;
        self.hovered = None;
        self.pressed = None;
    }

    pub(super) fn back_from_manager(&mut self, engine: &RenderEngine, cfg: &Config) {
        let keyboard = crate::accessibility::focused_key(self.hwnd).is_some();
        let entry = match self.manager_page {
            Some(ManagerPage::Profiles) => SettingAct::ManageProfiles,
            Some(ManagerPage::Components) => SettingAct::ManageComponents,
            None => return,
        };
        self.leave_manager();
        self.render_and_present(engine, cfg);
        if keyboard {
            self.focus_manager_action(entry, cfg);
        }
    }

    pub fn viewing_components(&self) -> bool {
        self.visible && self.manager_page == Some(ManagerPage::Components)
    }

    pub fn set_component_inventory(
        &mut self,
        rows: Vec<ComponentInfo>,
        save_result: Option<Result<(), String>>,
        engine: &RenderEngine,
        cfg: &Config,
    ) {
        let mut changed = self.component_page.update(rows);
        if let Some(result) = save_result {
            changed |= self.component_page.set_error(result.err());
        }
        if changed && self.viewing_components() {
            self.render_and_present(engine, cfg);
        }
    }

    pub fn profile_applied(&mut self, success: bool, engine: &RenderEngine, cfg: &Config) {
        self.profile_page
            .report_apply_result(success, Lang::resolve(cfg.language));
        if self.visible && self.manager_page == Some(ManagerPage::Profiles) {
            self.render_and_present(engine, cfg);
        }
    }

    pub fn refresh_profile_displays(&mut self, engine: &RenderEngine, cfg: &Config) {
        if self.visible && self.manager_page == Some(ManagerPage::Profiles) {
            self.profile_page.refresh_displays();
            self.render_and_present(engine, cfg);
        }
    }
}
