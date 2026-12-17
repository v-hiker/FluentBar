use super::*;

thread_local! {
    pub(super) static RENDER_LANGUAGE: std::cell::Cell<Lang> = const { std::cell::Cell::new(Lang::ZhCn) };
    pub(super) static RENDER_DENSITY: std::cell::Cell<crate::config::SettingsLayoutDensity> =
        const { std::cell::Cell::new(crate::config::SettingsLayoutDensity::Comfortable) };
    pub(super) static ACTIVE_UI_ANIM: std::cell::RefCell<Option<(UiAnimState, bool)>> =
        const { std::cell::RefCell::new(None) };
}

#[derive(Clone, Copy)]
pub(super) struct DensityMetrics {
    pub nav_item_h: f32,
    pub nav_sub_h: f32,
    pub nav_item_gap: f32,
    pub nav_hdr_h: f32,
    pub nav_div_h: f32,
    pub page_top_pad: f32,
    pub stage_pad_add: f32,
    pub card_gap: f32,
    pub card_row_extra: f32,
    pub card_seg_h: f32,
    pub card_btn_h: f32,
    pub card_combo_h: f32,
    pub section_pad_top: f32,
    pub swatch_gap: f32,
    pub insp_pad_x: f32,
    pub insp_card_gap: f32,
    pub insp_toggle_h: f32,
    pub insp_slider_h: f32,
    pub insp_slider_top: f32,
    pub insp_label_top: f32,
    pub insp_label_h: f32,
    pub insp_seg_h: f32,
    pub insp_combo_h: f32,
    pub insp_acc_h: f32,
}

pub(super) fn ui_density() -> DensityMetrics {
    match RENDER_DENSITY.with(|c| c.get()) {
        crate::config::SettingsLayoutDensity::Compact => DensityMetrics {
            nav_item_h: 28.0,
            nav_sub_h: 27.0,
            nav_item_gap: 2.0,
            nav_hdr_h: 19.0,
            nav_div_h: 5.0,
            page_top_pad: 18.0,
            stage_pad_add: 0.0,
            card_gap: 7.0,
            card_row_extra: 0.0,
            card_seg_h: 34.0,
            card_btn_h: 30.0,
            card_combo_h: 32.0,
            section_pad_top: 4.0,
            swatch_gap: 8.0,
            insp_pad_x: 14.0,
            insp_card_gap: 6.0,
            insp_toggle_h: 38.0,
            insp_slider_h: 54.0,
            insp_slider_top: 7.0,
            insp_label_top: 5.0,
            insp_label_h: 20.0,
            insp_seg_h: 32.0,
            insp_combo_h: 32.0,
            insp_acc_h: 34.0,
        },
        crate::config::SettingsLayoutDensity::Comfortable => DensityMetrics {
            nav_item_h: 33.0,
            nav_sub_h: 31.0,
            nav_item_gap: 3.0,
            nav_hdr_h: 23.0,
            nav_div_h: 8.0,
            page_top_pad: 26.0,
            stage_pad_add: 12.0,
            card_gap: 12.0,
            card_row_extra: 6.0,
            card_seg_h: 38.0,
            card_btn_h: 34.0,
            card_combo_h: 36.0,
            section_pad_top: 12.0,
            swatch_gap: 12.0,
            insp_pad_x: 20.0,
            insp_card_gap: 10.0,
            insp_toggle_h: 44.0,
            insp_slider_h: 62.0,
            insp_slider_top: 10.0,
            insp_label_top: 12.0,
            insp_label_h: 24.0,
            insp_seg_h: 36.0,
            insp_combo_h: 36.0,
            insp_acc_h: 38.0,
        },
        crate::config::SettingsLayoutDensity::Spacious => DensityMetrics {
            nav_item_h: 37.0,
            nav_sub_h: 35.0,
            nav_item_gap: 5.0,
            nav_hdr_h: 26.0,
            nav_div_h: 12.0,
            page_top_pad: 34.0,
            stage_pad_add: 20.0,
            card_gap: 16.0,
            card_row_extra: 12.0,
            card_seg_h: 42.0,
            card_btn_h: 38.0,
            card_combo_h: 40.0,
            section_pad_top: 18.0,
            swatch_gap: 14.0,
            insp_pad_x: 24.0,
            insp_card_gap: 14.0,
            insp_toggle_h: 48.0,
            insp_slider_h: 68.0,
            insp_slider_top: 13.0,
            insp_label_top: 16.0,
            insp_label_h: 28.0,
            insp_seg_h: 40.0,
            insp_combo_h: 40.0,
            insp_acc_h: 42.0,
        },
    }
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
    pub(super) accordions: HashMap<u64, Spring>,
    pub(super) hover_tints: HashMap<u64, Spring>,
    pub(super) page_enter: Spring,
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
            accordions: HashMap::new(),
            hover_tints: HashMap::new(),
            page_enter: Spring::new(1.0, 0.20, 0.02),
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

    pub(super) fn accordion_progress(&mut self, key: u64, open: bool, animate: bool) -> f32 {
        let target = if open { 1.0 } else { 0.0 };
        let sp = self
            .accordions
            .entry(key)
            .or_insert_with(|| Spring::new(target, 0.22, 0.04));
        if animate {
            sp.set_target(target);
        } else {
            sp.snap(target);
        }
        sp.value.clamp(0.0, 1.0)
    }

    pub(super) fn hover_weight(&mut self, key: u64, active: bool, animate: bool) -> f32 {
        let target = if active { 1.0 } else { 0.0 };
        let sp = self
            .hover_tints
            .entry(key)
            .or_insert_with(|| Spring::new(target, 0.14, 0.0));
        if animate {
            sp.set_target(target);
        } else {
            sp.snap(target);
        }
        sp.value.clamp(0.0, 1.0)
    }

    pub(super) fn trigger_page_enter(&mut self, animate: bool) {
        if animate {
            self.page_enter.snap(0.0);
            self.page_enter.set_target(1.0);
        } else {
            self.page_enter.snap(1.0);
        }
    }

    pub(super) fn page_enter_progress(&self) -> f32 {
        self.page_enter.value.clamp(0.0, 1.0)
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
            for sp in self.accordions.values_mut() {
                snap_sp(sp, false);
            }
            for sp in self.hover_tints.values_mut() {
                snap_sp(sp, false);
            }
            snap_sp(&mut self.page_enter, false);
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
        for sp in self.accordions.values_mut() {
            moving |= sp.step(dt);
        }
        for sp in self.hover_tints.values_mut() {
            moving |= sp.step(dt);
        }
        moving |= self.page_enter.step(dt);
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
            || self.accordions.values().any(unit)
            || self.hover_tints.values().any(unit)
            || unit(&self.page_enter)
            || self.seg_pills.values().any(|(x, w)| px(x) || px(w))
            || self.slider_hover.values().any(unit)
            || self.slider_press.values().any(unit)
    }

    pub(super) fn clear_page_controls(&mut self) {
        self.combo_chevrons.clear();
        self.toggles.clear();
        self.accordions.clear();
        self.hover_tints.clear();
        self.page_enter.snap(1.0);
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
