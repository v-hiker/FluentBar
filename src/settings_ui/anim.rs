use super::*;

thread_local! {
    pub(super) static RENDER_LANGUAGE: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::ZhCn) };
    pub(super) static ACTIVE_UI_ANIM: std::cell::RefCell<Option<(UiAnimState, bool)>> =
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

pub(super) struct UiAnimGuard<'a>(&'a mut UiAnimState);

impl<'a> UiAnimGuard<'a> {
    pub(super) fn enter(state: &'a mut UiAnimState, animations_enabled: bool) -> Self {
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

#[derive(Clone)]
pub(super) struct ComboOption {
    pub(super) label: String,
    pub(super) selected: bool,
    pub(super) act: SettingAct,
}

#[derive(Clone)]
pub(super) struct OpenComboMenu {
    pub(super) id: ComboId,
    pub(super) trigger_rect: HitRect,
    pub(super) options: Vec<ComboOption>,
}

pub(in crate::settings_ui) struct UiAnimState {
    pub(super) nav_width: Spring,
    pub(super) nav_width_inited: bool,
    pub(super) nav_indicator_y: Spring,
    pub(super) nav_indicator_h: Spring,
    pub(super) nav_indicator_inited: bool,
    pub(super) last_nav_scroll_y: f32,
    pub(super) combo_chevrons: HashMap<ComboId, Spring>,
    pub(super) combo_popup_open: Spring,
    pub(super) closing_combo: Option<OpenComboMenu>,
    pub(super) toggles: HashMap<u64, Spring>,
    pub(super) seg_pills: HashMap<u64, (Spring, Spring)>,
    pub(super) slider_hover: HashMap<u64, Spring>,
    pub(super) slider_press: HashMap<u64, Spring>,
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

    pub(super) fn combo_open_progress(&mut self, id: ComboId, is_open: bool, animate: bool) -> f32 {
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

    pub(super) fn slider_visual_weights(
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

    pub(super) fn seg_pill_bounds(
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

    pub(super) fn step(&mut self, dt: f32, animate: bool) -> bool {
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

    pub(super) fn is_animating(&self) -> bool {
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

    pub(super) fn clear_page_controls(&mut self) {
        self.combo_chevrons.clear();
        self.toggles.clear();
        self.seg_pills.clear();
        self.slider_hover.clear();
        self.slider_press.clear();
        self.cancel_closing_combo();
    }

    pub(super) fn cancel_closing_combo(&mut self) {
        self.closing_combo = None;
        self.combo_popup_open.snap(0.0);
    }
}
