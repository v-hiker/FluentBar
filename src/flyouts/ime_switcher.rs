use std::time::Instant;

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE;

use crate::config::{BarEdge, Config};
use crate::flyouts::{PopupCursor, PopupEvent, PopupHost};
use crate::i18n::Lang;
use crate::native::MonitorDesc;
use crate::render::motion::Spring;
use crate::render::{
    draw_bitmap, draw_text, fill_rect, fill_round_rect, stroke_round_rect, HitRect, RenderEngine,
};
use crate::taskbar::ime::{
    enumerate_all_installed_ime_profiles_ordered, enumerate_win_space_ime_profiles_ordered,
    ime_lang_badge, ime_lang_label, ImeIconCache, ImeProfileInfo,
};

pub fn step_ime_switcher_index(current: usize, len: usize, backward: bool) -> usize {
    if len == 0 {
        return 0;
    }
    let cur = current % len;
    if backward {
        (cur + len - 1) % len
    } else {
        (cur + 1) % len
    }
}

pub fn initial_ime_switcher_index(active_idx: Option<usize>, len: usize, backward: bool) -> usize {
    if len == 0 {
        return 0;
    }
    match active_idx {
        Some(cur) => step_ime_switcher_index(cur, len, backward),
        None => {
            if backward {
                len - 1
            } else {
                0
            }
        }
    }
}

pub struct ImeSwitcherFlyout {
    pub host: PopupHost,
    profiles: Vec<ImeProfileInfo>,
    selected_idx: usize,
    hovered_idx: Option<usize>,
    sel_spring: Spring,
    last_sel_tick: Instant,
    ime_icons: ImeIconCache,
    row_rects: Vec<(usize, HitRect)>,
    scroll_y: f32,
    max_scroll: f32,
    surface_gen: u64,
    last_mon: Option<MonitorDesc>,
}

impl ImeSwitcherFlyout {
    pub fn new(
        engine: &RenderEngine,
        tag: usize,
        cb: unsafe fn(usize, PopupEvent),
    ) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "BattenImeSwitcher", 304, 240, tag, cb)?;
        let mut sel_spring = Spring::new(0.0, 0.16, 0.08);
        sel_spring.snap(0.0);
        Ok(Self {
            host,
            profiles: Vec::new(),
            selected_idx: 0,
            hovered_idx: None,
            sel_spring,
            last_sel_tick: Instant::now(),
            ime_icons: ImeIconCache::new(),
            row_rects: Vec::new(),
            scroll_y: 0.0,
            max_scroll: 0.0,
            surface_gen: 0,
            last_mon: None,
        })
    }

    fn compute_dims(count: usize, mon: &MonitorDesc) -> (i32, i32) {
        let rows = count.clamp(1, 7) as i32;
        let pref_w = 304;
        let pref_h = 40 + rows * 54 + 28 + 12;
        PopupHost::compute_clamped_viewport(pref_w, pref_h, mon)
    }

    fn anchor_for_monitor(cfg: &Config, mon: &MonitorDesc) -> POINT {
        let wa = mon.work_area();
        let sc = mon.scale().max(1.0);
        let pad_x = (12.0 * sc).round() as i32;
        let (x, y) = match cfg.bar_edge {
            BarEdge::Top => (wa.right - pad_x, wa.top + (6.0 * sc).round() as i32),
            BarEdge::Bottom => (wa.right - pad_x, wa.bottom - (6.0 * sc).round() as i32),
            BarEdge::Left => (wa.left + pad_x, wa.bottom - (6.0 * sc).round() as i32),
            BarEdge::Right => (wa.right - pad_x, wa.bottom - (6.0 * sc).round() as i32),
        };
        POINT { x, y }
    }

    fn ensure_selected_visible(&mut self, list_h: f32) {
        let row_h = 54.0f32;
        let top = self.selected_idx as f32 * row_h;
        let bot = top + row_h;
        if top < self.scroll_y {
            self.scroll_y = top;
        } else if bot > self.scroll_y + list_h {
            self.scroll_y = (bot - list_h).max(0.0);
        }
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
    }

    fn sel_spring_active(&self) -> bool {
        (self.sel_spring.value - self.sel_spring.target).abs() > 0.0
            || self.sel_spring.velocity.abs() > 0.0
    }

    fn step_sel_spring(&mut self) -> (bool, bool) {
        let was_active = self.sel_spring_active();
        let now = Instant::now();
        let dt = (now - self.last_sel_tick).as_secs_f32().clamp(0.001, 0.033);
        self.last_sel_tick = now;
        let moving = if was_active {
            self.sel_spring.step(dt)
        } else {
            false
        };
        (was_active, moving)
    }

    #[allow(dead_code, reason = "entry point for the application VSync driver")]
    pub fn is_animating(&self) -> bool {
        self.host.is_animating() || (self.host.visible && self.sel_spring_active())
    }

    #[allow(dead_code, reason = "entry point for the application VSync driver")]
    pub fn tick_vsync(&mut self, engine: &RenderEngine, cfg: &Config) -> bool {
        if !self.host.visible {
            return false;
        }
        self.host.cancel_anim_timer();
        let host_moving = self.host.tick_vsync();
        let (sel_was_active, sel_moving) = self.step_sel_spring();
        if sel_moving || sel_was_active {
            self.render(engine, cfg);
            let _ = self.host.surface.end_and_present();
        }
        host_moving || sel_moving
    }

    pub fn open_or_step(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        mon: &MonitorDesc,
        backward: bool,
    ) {
        self.last_mon = Some(mon.clone());
        if !self.host.visible {
            self.host.begin_show_round();
            let mut list = enumerate_win_space_ime_profiles_ordered(
                &cfg.ime_order,
                &cfg.ime_hidden_in_win_space,
            );
            if list.is_empty() {
                list = enumerate_all_installed_ime_profiles_ordered(&cfg.ime_order);
                if list.len() > 1 {
                    list.truncate(1);
                }
            }
            self.profiles = list;
            let active_idx = self.profiles.iter().position(|p| p.is_active);
            self.selected_idx =
                initial_ime_switcher_index(active_idx, self.profiles.len(), backward);
            self.hovered_idx = None;
            self.scroll_y = 0.0;
            self.sel_spring
                .snap(active_idx.unwrap_or(self.selected_idx) as f32);
            self.sel_spring.set_target(self.selected_idx as f32);
            self.last_sel_tick = Instant::now();

            let (w_log, h_log) = Self::compute_dims(self.profiles.len(), mon);
            let anchor = Self::anchor_for_monitor(cfg, mon);
            self.host
                .set_size_and_place(w_log, h_log, anchor, mon, false, cfg);
            let list_h = (h_log as f32 - 40.0 - 28.0 - 6.0).max(54.0);
            self.max_scroll = (self.profiles.len() as f32 * 54.0 - list_h).max(0.0);
            if !cfg.animations_enabled {
                self.sel_spring.snap(self.selected_idx as f32);
            }
            self.ensure_selected_visible(list_h);
            self.render(engine, cfg);
            if !self.host.try_present_and_show(false, cfg.animations_enabled) {
                self.render(engine, cfg);
                if !self.host.try_present_and_show(false, cfg.animations_enabled) {
                    self.host.schedule_recover_retry();
                }
            }
        } else {
            self.selected_idx =
                step_ime_switcher_index(self.selected_idx, self.profiles.len(), backward);
            if cfg.animations_enabled {
                self.sel_spring.set_target(self.selected_idx as f32);
            } else {
                self.sel_spring.snap(self.selected_idx as f32);
            }
            self.last_sel_tick = Instant::now();
            let hf = (self.host.height as f32 / self.host.scale.max(1.0)).max(120.0);
            let list_h = (hf - 40.0 - 28.0 - 6.0).max(54.0);
            self.max_scroll = (self.profiles.len() as f32 * 54.0 - list_h).max(0.0);
            self.ensure_selected_visible(list_h);
            self.render(engine, cfg);
            let _ = self.host.try_present_and_show(false, false);
        }
        if !self.host.is_vsync_driven() && self.sel_spring_active() {
            self.host.ensure_anim_timer();
        }
    }

    pub fn commit_and_hide(&mut self) -> Option<ImeProfileInfo> {
        crate::native::clear_win_space_session();
        self.sel_spring.snap(self.selected_idx as f32);
        if !self.host.visible {
            return None;
        }
        let chosen = self.profiles.get(self.selected_idx).cloned();
        self.host.hide();
        chosen
    }

    pub fn cancel_and_hide(&mut self) {
        crate::native::clear_win_space_session();
        self.hovered_idx = None;
        self.sel_spring.snap(self.selected_idx as f32);
        self.host.hide();
    }

    pub fn handle_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> Option<ImeProfileInfo> {
        match ev {
            PopupEvent::Access(_) => {}
            PopupEvent::Move(lx, ly) => {
                let next_hov = self
                    .row_rects
                    .iter()
                    .find(|(_, r)| r.contains(lx, ly))
                    .map(|(i, _)| *i);
                self.host.set_cursor(if next_hov.is_some() {
                    PopupCursor::Hand
                } else {
                    PopupCursor::Arrow
                });
                if next_hov != self.hovered_idx {
                    self.hovered_idx = next_hov;
                    self.render(engine, cfg);
                    let _ = self.host.surface.end_and_present();
                }
            }
            PopupEvent::Leave => {
                self.host.set_cursor(PopupCursor::Arrow);
                if self.hovered_idx.take().is_some() {
                    self.render(engine, cfg);
                    let _ = self.host.surface.end_and_present();
                }
            }
            PopupEvent::Up(lx, ly) => {
                if let Some((idx, _)) = self
                    .row_rects
                    .iter()
                    .find(|(_, r)| r.contains(lx, ly))
                    .copied()
                {
                    self.selected_idx = idx;
                    return self.commit_and_hide();
                }
            }
            PopupEvent::Wheel(delta) => {
                if self.max_scroll > 0.5 {
                    self.scroll_y = (self.scroll_y - (delta as f32 / 120.0) * 42.0)
                        .clamp(0.0, self.max_scroll);
                    self.render(engine, cfg);
                    let _ = self.host.surface.end_and_present();
                }
            }
            PopupEvent::Cancel | PopupEvent::Deactivate => {
                self.cancel_and_hide();
            }
            PopupEvent::AnimTick => {
                let host_moving = self.host.tick_anim_keep_timer();
                let (sel_was_active, sel_moving) = self.step_sel_spring();
                if !(host_moving || sel_moving) || self.host.is_vsync_driven() {
                    self.host.cancel_anim_timer();
                } else {
                    self.host.ensure_anim_timer();
                }
                if self.host.visible && (sel_moving || sel_was_active) {
                    self.render(engine, cfg);
                    let _ = self.host.surface.end_and_present();
                }
            }
            PopupEvent::RecoverRedraw => {
                if self.host.visible || self.host.pending_show.is_some() {
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    self.render(engine, cfg);
                    if !self.host.try_present_and_show(act, anim) {
                        self.host.schedule_recover_retry();
                    }
                }
            }
            PopupEvent::Down(_, _)
            | PopupEvent::RightUp(_, _)
            | PopupEvent::Char(_)
            | PopupEvent::KeyDown(_)
            | PopupEvent::SearchChanged(_)
            | PopupEvent::SearchActivated
            | PopupEvent::CaretTick
            | PopupEvent::RefreshTick => {}
        }
        None
    }

    pub fn self_test_render(&mut self, engine: &RenderEngine, cfg: &Config, mon: &MonitorDesc) -> bool {
        self.profiles = enumerate_all_installed_ime_profiles_ordered(&cfg.ime_order);
        if self.profiles.is_empty() {
            self.profiles.push(ImeProfileInfo {
                description: "中文输入法".to_string(),
                icon_file: String::new(),
                icon_index: 0,
                dw_profile_type: 1,
                lang_id: 0x0804,
                clsid: Default::default(),
                guid_profile: Default::default(),
                hkl: 0,
                is_active: true,
                enabled: true,
                is_default: false,
            });
        }
        self.selected_idx = 0;
        self.sel_spring.snap(0.0);
        let (w_log, h_log) = Self::compute_dims(self.profiles.len(), mon);
        let anchor = Self::anchor_for_monitor(cfg, mon);
        self.host
            .set_size_and_place(w_log, h_log, anchor, mon, false, cfg);
        self.render(engine, cfg);
        let ok = self.host.surface.present_clean();
        self.host.hide();
        ok
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config) {
        let gen = self.host.surface.device_generation;
        if gen != self.surface_gen {
            self.surface_gen = gen;
            self.ime_icons.clear();
        }
        let wf = (self.host.width as f32 / self.host.scale.max(1.0)).max(200.0);
        let hf = (self.host.height as f32 / self.host.scale.max(1.0)).max(120.0);
        let pal = self.host.flyout_palette(cfg);
        let lang = Lang::resolve(cfg.language);
        let zh_ui = lang == Lang::ZhCn;

        let list_top = 40.0f32;
        let foot_h = 28.0f32;
        let list_h = (hf - list_top - foot_h - 6.0).max(54.0);
        let total_rows_h = self.profiles.len() as f32 * 54.0;
        self.max_scroll = (total_rows_h - list_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        self.host.begin_draw();
        self.host.draw_surface(
            wf,
            hf,
            pal.flyout_tint,
            &pal,
            cfg.effective_flyout_material(),
        );
        let dc = &self.host.surface.dc;

        // Header
        draw_text(
            dc,
            if zh_ui { "切换输入法" } else { "Input Method" },
            &engine.fonts.body_bold_left,
            14.0,
            10.0,
            wf - 108.0,
            22.0,
            pal.text_primary,
        );
        let pill_w = 78.0f32;
        let pill_x = wf - pill_w - 12.0;
        fill_round_rect(dc, pill_x, 11.0, pill_w, 20.0, 6.5, pal.card_bg);
        stroke_round_rect(dc, pill_x + 0.5, 11.5, pill_w - 1.0, 19.0, 6.5, 1.0, pal.border);
        draw_text(
            dc,
            "Win+Space",
            &engine.fonts.clock_date,
            pill_x,
            11.0,
            pill_w,
            20.0,
            pal.text_secondary,
        );
        fill_rect(dc, 12.0, 36.0, wf - 24.0, 1.0, pal.border.with_alpha(0.65));

        self.row_rects.clear();
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 6.0,
                    top: list_top,
                    right: wf - 6.0,
                    bottom: list_top + list_h,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        // Animated selection highlight
        if !self.profiles.is_empty() {
            let hl_y = list_top + self.sel_spring.value * 54.0 + 3.0 - self.scroll_y;
            let hl_r = HitRect::new(10.0, hl_y, wf - 20.0, 48.0);
            let (hl_bg, hl_bd) = crate::flyouts::ui::selection_surface(&pal, self.host.effective_dark(cfg), false);
            fill_round_rect(dc, hl_r.x, hl_r.y, hl_r.w, hl_r.h, crate::flyouts::ui::RADIUS_CONTROL, hl_bg);
            stroke_round_rect(
                dc,
                hl_r.x + 0.5,
                hl_r.y + 0.5,
                hl_r.w - 1.0,
                hl_r.h - 1.0,
                crate::flyouts::ui::RADIUS_CONTROL,
                1.0,
                hl_bd,
            );
            fill_round_rect(dc, hl_r.x + 4.0, hl_r.y + 12.0, 3.0, 24.0, 1.5, pal.accent);
        }

        for (i, prof) in self.profiles.iter().enumerate() {
            let ry = list_top + i as f32 * 54.0 + 3.0 - self.scroll_y;
            let rr = HitRect::new(10.0, ry, wf - 20.0, 48.0);
            if ry + 48.0 <= list_top || ry >= list_top + list_h {
                continue;
            }
            let vis_y0 = ry.max(list_top);
            let vis_y1 = (ry + 48.0).min(list_top + list_h);
            if vis_y1 > vis_y0 {
                self.row_rects
                    .push((i, HitRect::new(rr.x, vis_y0, rr.w, vis_y1 - vis_y0)));
            }
            if self.hovered_idx == Some(i) && i != self.selected_idx {
                fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 8.0, pal.card_hover);
            }

            // Icon plate
            let ix = rr.x + 12.0;
            let iy = rr.y + 7.0;
            fill_round_rect(dc, ix, iy, 34.0, 34.0, 7.0, pal.pill_bg);
            if let Some(bmp) = self.ime_icons.get(dc, &prof.icon_file, prof.icon_index) {
                draw_bitmap(
                    dc,
                    &bmp,
                    D2D_RECT_F {
                        left: ix + 6.0,
                        top: iy + 6.0,
                        right: ix + 28.0,
                        bottom: iy + 28.0,
                    },
                );
            } else {
                draw_text(
                    dc,
                    ime_lang_badge(prof.lang_id),
                    &engine.fonts.body_bold_center,
                    ix,
                    iy,
                    34.0,
                    34.0,
                    if i == self.selected_idx { pal.accent } else { pal.text_primary },
                );
            }

            let tx = ix + 44.0;
            let tw = (rr.w - 64.0).max(60.0);
            draw_text(
                dc,
                &prof.description,
                &engine.fonts.body_bold_left,
                tx,
                rr.y + 6.0,
                tw,
                20.0,
                pal.text_primary,
            );
            let mut sub = ime_lang_label(prof.lang_id, zh_ui);
            if prof.is_active {
                sub.push_str(if zh_ui { " · 当前使用" } else { " · Active" });
            }
            draw_text(
                dc,
                &sub,
                &engine.fonts.caption_left,
                tx,
                rr.y + 25.0,
                tw,
                16.0,
                pal.text_secondary,
            );
        }

        unsafe {
            dc.PopAxisAlignedClip();
        }

        fill_rect(dc, 12.0, hf - foot_h - 2.0, wf - 24.0, 1.0, pal.border.with_alpha(0.65));
        draw_text(
            dc,
            if zh_ui {
                "松开 Win 确认 · Shift+Space 反向 · Esc 取消"
            } else {
                "Release Win to switch · Shift+Space prev · Esc cancel"
            },
            &engine.fonts.caption_center,
            10.0,
            hf - foot_h,
            wf - 20.0,
            24.0,
            pal.text_secondary,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{initial_ime_switcher_index, step_ime_switcher_index};

    #[test]
    fn step_ime_switcher_wraps_forward_and_backward() {
        assert_eq!(step_ime_switcher_index(0, 0, false), 0);
        assert_eq!(step_ime_switcher_index(0, 1, false), 0);
        assert_eq!(step_ime_switcher_index(0, 1, true), 0);
        assert_eq!(step_ime_switcher_index(0, 3, false), 1);
        assert_eq!(step_ime_switcher_index(2, 3, false), 0);
        assert_eq!(step_ime_switcher_index(0, 3, true), 2);
        assert_eq!(step_ime_switcher_index(1, 3, true), 0);
    }

    #[test]
    fn initial_ime_switcher_index_handles_hidden_active_profile() {
        assert_eq!(initial_ime_switcher_index(None, 0, false), 0);
        assert_eq!(initial_ime_switcher_index(None, 3, false), 0);
        assert_eq!(initial_ime_switcher_index(None, 3, true), 2);
        assert_eq!(initial_ime_switcher_index(Some(0), 3, false), 1);
        assert_eq!(initial_ime_switcher_index(Some(0), 3, true), 2);
    }
}
