use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

use crate::config::{Config, SysMonitorLayout, SysMonitorMetric};
use crate::flyouts::{PopupCursor, PopupEvent, PopupHost};
use crate::i18n::{strings, Lang};
use crate::native::MonitorDesc;
use crate::render::{
    draw_text, fill_circle, fill_rect, fill_round_rect, stroke_circle, stroke_round_rect,
    HitRect, RenderEngine, Rgba,
};
use crate::services::SystemState;
use crate::taskbar::monitor::{
    draw_monitor_strip_fitted, metric_chip_label, preview_sample_state, ui_group_title,
    MonitorColors, MonitorUiGroup,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorPanelAction {
    SelectStyle(SysMonitorLayout),
    ToggleMetric(SysMonitorMetric),
    OpenSettings,
    OpenTaskManager,
    HideMonitor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorPanelSideEffect {
    None,
    SetLayout(SysMonitorLayout),
    ToggleMetric(SysMonitorMetric),
    OpenSettings,
    OpenTaskManager,
    HideMonitor,
}

pub struct MonitorPanelFlyout {
    pub host: PopupHost,
    surface_gen: u64,
    hits: Vec<(HitRect, MonitorPanelAction)>,
    hovered: Option<usize>,
    pressed: Option<usize>,
    last_mon: Option<MonitorDesc>,
}

const PANEL_W: i32 = 416;
const PANEL_PAD: f32 = 14.0;
const CARD_H: f32 = 70.0;
const CARD_GAP: f32 = 8.0;
const LABEL_COL_W: f32 = 60.0;
const CHIP_H: f32 = 26.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_ROW_WRAP_GAP: f32 = 5.0;
const GROUP_ROW_GAP: f32 = 7.0;
const FOOTER_H: f32 = 32.0;

impl MonitorPanelFlyout {
    pub fn new(
        engine: &RenderEngine,
        tag: usize,
        cb: unsafe fn(usize, PopupEvent),
    ) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "BattenMonitorPanelV1", PANEL_W, 444, tag, cb)?;
        Ok(Self {
            host,
            surface_gen: 0,
            hits: Vec::new(),
            hovered: None,
            pressed: None,
            last_mon: None,
        })
    }

    pub fn is_animating(&self) -> bool {
        self.host.is_animating()
    }

    pub fn tick_vsync(&mut self) -> bool {
        self.host.tick_vsync()
    }

    fn compute_panel_height(engine: &RenderEngine, lang: Lang) -> i32 {
        let inner_w = (PANEL_W as f32 - PANEL_PAD * 2.0).max(160.0);
        let chips_avail_w = (inner_w - LABEL_COL_W).max(100.0);
        let mut y = 12.0 + 20.0 + CARD_H * 2.0 + CARD_GAP + 10.0 + 8.0 + 20.0;
        for group in MonitorUiGroup::ALL {
            let mut gx = 0.0f32;
            let mut gy = 0.0f32;
            for &mk in group.metrics() {
                let lbl = metric_chip_label(mk, lang);
                let cw = (engine.measure_text_width(lbl, &engine.fonts.caption_left, 120.0, CHIP_H)
                    + 20.0)
                    .clamp(44.0, 96.0);
                if gx + cw > chips_avail_w && gx > 0.0 {
                    gx = 0.0;
                    gy += CHIP_H + CHIP_ROW_WRAP_GAP;
                }
                gx += cw + CHIP_GAP;
            }
            y += gy + CHIP_H + GROUP_ROW_GAP;
        }
        // Divider + top gap + footer + bottom padding
        let total = y + 10.0 + FOOTER_H + 12.0;
        (total.ceil() as i32).max(430)
    }

    pub fn show(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        anchor: POINT,
        mon: &MonitorDesc,
    ) {
        self.show_inner(engine, cfg, sys, anchor, mon, true, cfg.animations_enabled);
    }

    pub fn show_preview(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        anchor: POINT,
        mon: &MonitorDesc,
    ) {
        let was_visible = self.host.visible;
        self.show_inner(
            engine,
            cfg,
            sys,
            anchor,
            mon,
            false,
            !was_visible && cfg.animations_enabled,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn show_inner(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        anchor: POINT,
        mon: &MonitorDesc,
        activate: bool,
        animate_open: bool,
    ) {
        if !self.host.visible {
            self.host.begin_show_round();
            self.hovered = None;
            self.pressed = None;
        }
        self.last_mon = Some(mon.clone());
        let lang = Lang::resolve(cfg.language);
        let panel_h = Self::compute_panel_height(engine, lang);
        let (vw, vh) = PopupHost::compute_clamped_viewport(PANEL_W, panel_h, mon);
        self.host.set_size_and_place(vw, vh, anchor, mon, true, cfg);
        self.render(engine, cfg, sys);
        if !self.host.try_present_and_show(activate, animate_open) {
            self.render(engine, cfg, sys);
            if !self.host.try_present_and_show(activate, animate_open) {
                self.host.schedule_recover_retry();
            }
        }
    }

    pub fn redraw_if_visible(&mut self, engine: &RenderEngine, cfg: &Config, sys: &SystemState) {
        if !self.host.visible {
            return;
        }
        self.render(engine, cfg, sys);
        if !self.host.try_present_and_show(false, false) {
            self.render(engine, cfg, sys);
            if !self.host.try_present_and_show(false, false) {
                self.host.schedule_recover_retry();
            }
        }
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config, sys: &SystemState) {
        if self.surface_gen != self.host.surface.device_generation {
            self.surface_gen = self.host.surface.device_generation;
        }
        self.hits.clear();

        let pal = self.host.flyout_palette(cfg);
        let dark = self.host.effective_dark(cfg);
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        let zh = lang == Lang::ZhCn;

        let wf = (self.host.width as f32 / self.host.scale.max(1.0)).max(240.0);
        let hf = (self.host.height as f32 / self.host.scale.max(1.0)).max(200.0);

        self.host.surface.begin_draw(self.host.scale);
        self.host.draw_surface(
            wf,
            hf,
            pal.flyout_tint,
            &pal,
            cfg.effective_flyout_material(),
        );
        let dc = &self.host.surface.dc;

        let pad = PANEL_PAD;
        let inner_w = (wf - pad * 2.0).max(160.0);
        let mut y = 12.0f32;

        // 1. Visual Style Header + 2x2 Style Preview Cards
        draw_text(
            dc,
            s.mon_layout,
            &engine.fonts.caption_bold_left,
            pad,
            y,
            inner_w,
            16.0,
            pal.text_secondary,
        );
        y += 20.0;

        let preview_sys = preview_sample_state(sys);
        let styles = [
            (SysMonitorLayout::Labels, s.mon_layout_labels),
            (SysMonitorLayout::Curves, s.mon_layout_curves),
            (SysMonitorLayout::Capsules, s.mon_layout_capsules),
            (SysMonitorLayout::Figures, s.mon_layout_figures),
        ];
        let card_gap = CARD_GAP;
        let card_w = (inner_w - card_gap) * 0.5;
        let card_h = CARD_H;
        let mut preview_cfg = cfg.clone();
        preview_cfg.sys_monitor_metrics = vec![
            SysMonitorMetric::Cpu,
            SysMonitorMetric::CpuPower,
            SysMonitorMetric::Network,
        ];

        for (i, (style, name)) in styles.iter().enumerate() {
            let col = (i % 2) as f32;
            let row = (i / 2) as f32;
            let cx = pad + col * (card_w + card_gap);
            let cy = y + row * (card_h + card_gap);
            let rect = HitRect::new(cx, cy, card_w, card_h);
            let hit_idx = self.hits.len();
            let hov = self.hovered == Some(hit_idx);
            let prs = self.pressed == Some(hit_idx);
            let active = cfg.sys_monitor_layout == *style;

            let (bg, border) = if active {
                crate::flyouts::ui::selection_surface(&pal, dark, hov || prs)
            } else {
                (
                    crate::flyouts::ui::card_fill(&pal, dark, hov, prs),
                    crate::flyouts::ui::card_border(&pal, dark, hov),
                )
            };
            fill_round_rect(dc, cx, cy, card_w, card_h, crate::flyouts::ui::RADIUS_CARD, bg);
            stroke_round_rect(
                dc,
                cx + 0.5,
                cy + 0.5,
                card_w - 1.0,
                card_h - 1.0,
                crate::flyouts::ui::RADIUS_CARD,
                if active { 1.25 } else { 1.0 },
                border,
            );

            // Fitted & centered mini strip preview inside card
            let pv_x = cx + 6.0;
            let pv_y = cy + 5.0;
            let pv_w = card_w - 12.0;
            let pv_h = 40.0;
            let pv_bg = if dark {
                Rgba::new(16, 18, 24, 0.70)
            } else {
                Rgba::new(236, 241, 248, 0.85)
            };
            let pv_border = if dark {
                Rgba::new(255, 255, 255, 0.06)
            } else {
                Rgba::new(0, 0, 0, 0.05)
            };
            fill_round_rect(dc, pv_x, pv_y, pv_w, pv_h, crate::flyouts::ui::RADIUS_INNER, pv_bg);
            stroke_round_rect(dc, pv_x + 0.5, pv_y + 0.5, pv_w - 1.0, pv_h - 1.0, crate::flyouts::ui::RADIUS_INNER, 1.0, pv_border);
            preview_cfg.sys_monitor_layout = *style;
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
                dark,
            );

            // Radio indicator + style label on bottom row
            let bot_y = cy + card_h - 20.0;
            let dot_x = cx + 14.0;
            let dot_y = bot_y + 8.0;
            if active {
                fill_circle(dc, dot_x, dot_y, 4.8, pal.accent);
                fill_circle(dc, dot_x, dot_y, 2.0, pal.accent_text);
            } else {
                stroke_circle(
                    dc,
                    dot_x,
                    dot_y,
                    4.5,
                    1.25,
                    if dark {
                        Rgba::new(255, 255, 255, 0.40)
                    } else {
                        Rgba::new(0, 0, 0, 0.34)
                    },
                );
            }
            draw_text(
                dc,
                name,
                if active {
                    &engine.fonts.caption_bold_left
                } else {
                    &engine.fonts.caption_left
                },
                cx + 24.0,
                bot_y - 1.0,
                card_w - 30.0,
                18.0,
                if active { pal.text_primary } else { pal.text_secondary },
            );

            self.hits.push((rect, MonitorPanelAction::SelectStyle(*style)));
        }

        let divider_col = if dark {
            Rgba::new(255, 255, 255, 0.08)
        } else {
            Rgba::new(0, 0, 0, 0.075)
        };
        y += card_h * 2.0 + card_gap + 10.0;
        fill_rect(dc, pad, y, inner_w, 1.0, divider_col);
        y += 8.0;

        // 2. Quick Toggle Device Matrix (keeps panel open on click!)
        draw_text(
            dc,
            if zh { "监控指标（点击即刻开关）" } else { "Metrics (click to toggle)" },
            &engine.fonts.caption_bold_left,
            pad,
            y,
            inner_w,
            16.0,
            pal.text_secondary,
        );
        y += 20.0;

        let colors = MonitorColors::for_backdrop(dark, true);
        let label_col_w = LABEL_COL_W;
        let chips_x = pad + label_col_w;
        let chips_avail_w = (inner_w - label_col_w).max(100.0);
        let chip_h = CHIP_H;
        let chip_gap = CHIP_GAP;

        for group in MonitorUiGroup::ALL {
            let group_metrics = group.metrics();
            let tone_col = colors.tone_rgb(group.tone());
            let mut gx = chips_x;
            let mut gy = y;
            let row_start_y = y;

            for &mk in group_metrics {
                let lbl = metric_chip_label(mk, lang);
                let cw = (engine.measure_text_width(lbl, &engine.fonts.caption_left, 120.0, chip_h) + 20.0)
                    .clamp(44.0, 96.0);
                if gx + cw > chips_x + chips_avail_w && gx > chips_x {
                    gx = chips_x;
                    gy += chip_h + CHIP_ROW_WRAP_GAP;
                }
                let rect = HitRect::new(gx, gy, cw, chip_h);
                let hit_idx = self.hits.len();
                let hov = self.hovered == Some(hit_idx);
                let prs = self.pressed == Some(hit_idx);
                let on = cfg.sys_monitor_metrics.contains(&mk);

                let c_bg = if on {
                    tone_col.with_alpha(if dark {
                        if prs { 0.35 } else if hov { 0.29 } else { 0.22 }
                    } else if prs {
                        0.24
                    } else if hov {
                        0.18
                    } else {
                        0.12
                    })
                } else if dark {
                    if prs {
                        Rgba::new(255, 255, 255, 0.04)
                    } else if hov {
                        Rgba::new(255, 255, 255, 0.11)
                    } else {
                        Rgba::new(255, 255, 255, 0.055)
                    }
                } else if prs {
                    Rgba::new(0, 0, 0, 0.05)
                } else if hov {
                    Rgba::new(255, 255, 255, 0.98)
                } else {
                    Rgba::new(255, 255, 255, 0.70)
                };
                let c_border = if on {
                    tone_col.with_alpha(if dark { 0.68 } else { 0.52 })
                } else if dark {
                    if hov {
                        Rgba::new(255, 255, 255, 0.18)
                    } else {
                        Rgba::new(255, 255, 255, 0.10)
                    }
                } else if hov {
                    Rgba::new(0, 0, 0, 0.17)
                } else {
                    Rgba::new(0, 0, 0, 0.09)
                };
                fill_round_rect(dc, rect.x, rect.y, rect.w, rect.h, 6.0, c_bg);
                stroke_round_rect(
                    dc,
                    rect.x + 0.5,
                    rect.y + 0.5,
                    rect.w - 1.0,
                    rect.h - 1.0,
                    6.0,
                    1.0,
                    c_border,
                );
                draw_text(
                    dc,
                    lbl,
                    if on {
                        &engine.fonts.caption_bold_center
                    } else {
                        &engine.fonts.caption_center
                    },
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    if on { pal.text_primary } else { pal.text_secondary },
                );
                self.hits.push((rect, MonitorPanelAction::ToggleMetric(mk)));
                gx += cw + chip_gap;
            }

            let row_bottom = gy + chip_h;
            let row_mid = (row_start_y + row_bottom) * 0.5;
            fill_circle(dc, pad + 5.0, row_mid, 3.2, tone_col);
            draw_text(
                dc,
                ui_group_title(group, lang),
                &engine.fonts.caption_bold_left,
                pad + 13.0,
                row_start_y,
                label_col_w - 14.0,
                chip_h,
                pal.text_primary,
            );
            y = row_bottom + GROUP_ROW_GAP;
        }

        // 3. Footer Quick Actions
        let footer_y = (hf - (FOOTER_H + 10.0)).max(y + 10.0);
        fill_rect(dc, pad, footer_y - 7.0, inner_w, 1.0, divider_col);
        let btns = [
            (s.mon_ctx_settings, "\u{E713}", MonitorPanelAction::OpenSettings),
            (s.ctx_task_manager, "\u{E9D9}", MonitorPanelAction::OpenTaskManager),
            (
                if zh { "隐藏监控" } else { "Hide" },
                "\u{ED1A}",
                MonitorPanelAction::HideMonitor,
            ),
        ];
        let bw = (inner_w - 12.0) / 3.0;
        let bh = FOOTER_H;
        for (i, (lbl, glyph, act)) in btns.into_iter().enumerate() {
            let bx = pad + i as f32 * (bw + 6.0);
            let rect = HitRect::new(bx, footer_y, bw, bh);
            let hit_idx = self.hits.len();
            let hov = self.hovered == Some(hit_idx);
            let prs = self.pressed == Some(hit_idx);
            let is_hide = act == MonitorPanelAction::HideMonitor;
            if hov || prs {
                let btn_bg = if is_hide {
                    Rgba::new(210, 50, 50, if dark { if prs { 0.22 } else { 0.16 } } else if prs { 0.14 } else { 0.09 })
                } else if dark {
                    if prs {
                        Rgba::new(255, 255, 255, 0.11)
                    } else {
                        Rgba::new(255, 255, 255, 0.07)
                    }
                } else if prs {
                    Rgba::new(0, 0, 0, 0.085)
                } else {
                    Rgba::new(0, 0, 0, 0.05)
                };
                fill_round_rect(dc, bx, footer_y, bw, bh, 6.0, btn_bg);
            }
            let text_w = engine.measure_text_width(lbl, &engine.fonts.caption_left, (bw - 24.0).max(16.0), bh);
            let icon_w = 14.0f32;
            let content_w = (icon_w + 5.0 + text_w).min(bw - 8.0);
            let start_x = bx + ((bw - content_w) * 0.5).max(4.0);
            let fg_icon = if is_hide && (hov || prs) {
                Rgba::new(210, 62, 62, 1.0)
            } else {
                pal.text_secondary
            };
            let fg_lbl = if is_hide && (hov || prs) {
                Rgba::new(210, 62, 62, 1.0)
            } else {
                pal.text_primary
            };
            draw_text(
                dc,
                glyph,
                &engine.fonts.icon_sm,
                start_x,
                footer_y,
                icon_w,
                bh,
                fg_icon,
            );
            draw_text(
                dc,
                lbl,
                &engine.fonts.caption_left,
                start_x + icon_w + 5.0,
                footer_y,
                (bx + bw - (start_x + icon_w + 5.0)).max(16.0),
                bh,
                fg_lbl,
            );
            self.hits.push((rect, act));
        }

        self.host.set_cursor(if self.hovered.is_some() {
            PopupCursor::Hand
        } else {
            PopupCursor::Arrow
        });
    }

    pub fn handle_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
    ) -> MonitorPanelSideEffect {
        match ev {
            PopupEvent::Move(x, y) => {
                let next = self.hits.iter().rposition(|(r, _)| r.contains(x, y));
                if next != self.hovered {
                    self.hovered = next;
                    self.redraw_if_visible(engine, cfg, sys);
                }
                MonitorPanelSideEffect::None
            }
            PopupEvent::Leave => {
                if self.hovered.is_some() || self.pressed.is_some() {
                    self.hovered = None;
                    self.pressed = None;
                    self.redraw_if_visible(engine, cfg, sys);
                }
                MonitorPanelSideEffect::None
            }
            PopupEvent::Down(x, y) => {
                let next = self.hits.iter().rposition(|(r, _)| r.contains(x, y));
                if next != self.pressed {
                    self.pressed = next;
                    self.redraw_if_visible(engine, cfg, sys);
                }
                MonitorPanelSideEffect::None
            }
            PopupEvent::Up(x, y) => {
                let was_pressed = self.pressed.take();
                let up_hit = self.hits.iter().rposition(|(r, _)| r.contains(x, y));
                self.redraw_if_visible(engine, cfg, sys);
                if let (Some(pi), Some(ui)) = (was_pressed, up_hit) {
                    if pi == ui {
                        return match self.hits[ui].1 {
                            MonitorPanelAction::SelectStyle(st) => {
                                MonitorPanelSideEffect::SetLayout(st)
                            }
                            MonitorPanelAction::ToggleMetric(mk) => {
                                MonitorPanelSideEffect::ToggleMetric(mk)
                            }
                            MonitorPanelAction::OpenSettings => {
                                MonitorPanelSideEffect::OpenSettings
                            }
                            MonitorPanelAction::OpenTaskManager => {
                                MonitorPanelSideEffect::OpenTaskManager
                            }
                            MonitorPanelAction::HideMonitor => MonitorPanelSideEffect::HideMonitor,
                        };
                    }
                }
                MonitorPanelSideEffect::None
            }
            PopupEvent::Cancel => {
                self.pressed = None;
                self.redraw_if_visible(engine, cfg, sys);
                MonitorPanelSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_ESCAPE.0 => {
                self.host.hide();
                MonitorPanelSideEffect::None
            }
            PopupEvent::Deactivate => {
                self.hovered = None;
                self.pressed = None;
                self.host.hide();
                MonitorPanelSideEffect::None
            }
            PopupEvent::AnimTick => {
                self.host.tick_anim();
                MonitorPanelSideEffect::None
            }
            PopupEvent::RecoverRedraw => {
                if self.host.visible || self.host.pending_show.is_some() {
                    self.render(engine, cfg, sys);
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    if !self.host.try_present_and_show(act, anim) {
                        self.host.schedule_recover_retry();
                    }
                }
                MonitorPanelSideEffect::None
            }
            _ => MonitorPanelSideEffect::None,
        }
    }
}
