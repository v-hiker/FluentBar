use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};

use crate::config::{BarEdge, Config};
use super::app_icons::AppIcons;
use crate::flyouts::{CachedSearch, PopupCursor, PopupEvent, PopupHost};
use crate::i18n::{strings, Lang};
use crate::native::{
    copy_text_to_clipboard, launch_app_or_shortcut, shell_reveal_in_file_manager, MonitorDesc,
};
use crate::render::{
    draw_bitmap, draw_text, draw_text_clipped, draw_win11_search_icon, fill_round_rect,
    stroke_round_rect, HitRect, RenderEngine,
};
use crate::services::indexer::{EntryKind, IndexStore};

const LAUNCHER_HEIGHT: i32 = 450;

pub struct LauncherFlyout {
    pub host: PopupHost,
    icons: AppIcons,
    surface_gen: u64,
    index_gen: Option<u64>,
    query: String,
    search: CachedSearch<7>,
    calc_rect: Option<HitRect>,
    selected: usize,
    scroll: usize,
    sync_scroll_to_selected: bool,
    row_rects: Vec<(usize, HitRect)>,
    results_presented_ok: bool,
    copy_failed: bool,
    search_rect: HitRect,
    clear_rect: Option<HitRect>,
    search_hovered: bool,
    clear_hovered: bool,
    hovered_row: Option<usize>,
    last_anchor: Option<POINT>,
    last_mon: Option<MonitorDesc>,
}

impl LauncherFlyout {
    pub fn new(engine: &RenderEngine, tag: usize, cb: unsafe fn(usize, PopupEvent)) -> windows::core::Result<Self> {
        let host = PopupHost::new_with_search(engine, "BattenLauncher", 560, 440, tag, cb)?;
        let surface_gen = host.surface.device_generation;
        let mut icons = AppIcons::new();
        icons.sync_device_generation(surface_gen);
        Ok(Self {
            host,
            icons,
            surface_gen,
            index_gen: None,
            query: String::new(),
            search: CachedSearch::default(),
            calc_rect: None,
            selected: 0,
            scroll: 0,
            sync_scroll_to_selected: true,
            row_rects: Vec::new(),
            results_presented_ok: false,
            copy_failed: false,
            search_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
            clear_rect: None,
            search_hovered: false,
            clear_hovered: false,
            hovered_row: None,
            last_anchor: None,
            last_mon: None,
        })
    }

    pub fn show(&mut self, engine: &RenderEngine, cfg: &Config, index: &IndexStore, anchor: Option<POINT>, mon: &MonitorDesc) {
        self.host.begin_show_round();
        self.query.clear();
        self.host.clear_search_edit();
        self.selected = 0;
        self.scroll = 0;
        self.copy_failed = false;
        self.search_hovered = false;
        self.clear_hovered = false;
        self.hovered_row = None;
        self.clear_rect = None;
        self.results_presented_ok = false;
        self.last_anchor = anchor;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg, index);
        self.present_after_render(engine, cfg, index, true, cfg.animations_enabled);
    }

    pub fn present_after_render(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        index: &IndexStore,
        activate: bool,
        animate_open: bool,
    ) {
        if self.host.try_present_and_show(activate, animate_open) {
            self.results_presented_ok = true;
            return;
        }
        self.render(engine, cfg, index);
        if self.host.try_present_and_show(activate, animate_open) {
            self.results_presented_ok = true;
        } else {
            self.results_presented_ok = false;
            self.host.schedule_recover_retry();
        }
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config, index: &IndexStore) {
        self.results_presented_ok = false;
        self.search.refresh(index, &self.query);
        let calc = self.search.calculation.as_deref();
        self.calc_rect = None;
        let (w, h) = if let Some(mon) = &self.last_mon {
            let (cw, ch) = PopupHost::compute_clamped_viewport(560, LAUNCHER_HEIGHT, mon);
            if let Some(anchor) = self.last_anchor {
                self.host.set_size_and_place(cw, ch, anchor, mon, true, cfg);
            } else {
                let wa = mon.work_area();
                let wa_h = (wa.bottom - wa.top).max(1);
                let ch_px = ((ch as f32) * mon.scale()).round() as i32;
                let center_anchor = POINT {
                    x: (wa.left + wa.right) / 2,
                    y: wa.top + ((wa_h as f32 * 0.24) as i32) + ch_px,
                };
                self.host.set_size_and_place_at_edge(cw, ch, center_anchor, mon, true, cfg, BarEdge::Bottom);
            }
            (cw, ch)
        } else {
            (560, LAUNCHER_HEIGHT)
        };

        let pal = self.host.flyout_palette(cfg);
        let language = Lang::resolve(cfg.language);
        let s = strings(language);
        self.row_rects.clear();
        let has_calc = calc.is_some();
        let total_selectable = usize::from(has_calc) + self.search.entries.len();
        if total_selectable == 0 {
            self.selected = 0;
            self.scroll = 0;
        } else {
            if self.selected >= total_selectable {
                self.selected = total_selectable - 1;
            }
            let est_vis = if h as f32 - 30.0 >= 66.0 + 44.0 {
                (((h as f32 - 30.0 - 66.0) / 48.0).floor().max(1.0)) as usize
            } else {
                0
            };
            if est_vis == 0 {
                self.scroll = 0;
            } else if self.sync_scroll_to_selected {
                if self.selected < self.scroll {
                    self.scroll = self.selected;
                } else if self.selected >= self.scroll + est_vis {
                    self.scroll = self.selected + 1 - est_vis;
                }
            } else {
                let max_scroll = total_selectable.saturating_sub(est_vis);
                if self.scroll > max_scroll {
                    self.scroll = max_scroll;
                }
            }
            self.sync_scroll_to_selected = false;
        }

        if self.host.surface.device_generation != self.surface_gen {
            self.surface_gen = self.host.surface.device_generation;
            self.icons.sync_device_generation(self.surface_gen);
        }
        if self.index_gen != Some(index.generation) {
            self.index_gen = Some(index.generation);
            self.icons.sync_index_generation(index.generation, true);
        }
        self.icons.collect(&self.host.surface.dc);
        self.icons.begin_frame();
        self.host.begin_draw();
        let wf = w as f32;
        let hf = h as f32;
        self.host.draw_surface(
            wf,
            hf,
            pal.flyout_tint,
            &pal,
            cfg.effective_flyout_material(),
        );
        let dc = &self.host.surface.dc;
        let dark = self.host.effective_dark(cfg);
        let search_focused = !self.host.visible || self.host.search_has_focus();
        let sr = HitRect::new(16.0, 12.0, wf - 32.0, 40.0);
        self.search_rect = sr;
        self.clear_rect = None;
        let sr_bg = crate::flyouts::draw_fluent_search_box(
            dc,
            sr,
            20.0,
            dark,
            search_focused,
            self.search_hovered,
            &pal,
        );
        let icon_col = if !self.query.is_empty() || self.search_hovered || search_focused {
            pal.accent
        } else {
            pal.text_secondary
        };
        draw_win11_search_icon(dc, sr.x + 21.0, sr.y + sr.h * 0.5, 15.0, icon_col);

        let text_x = sr.x + 42.0;
        let text_max_w = (sr.w - 82.0).max(24.0);
        self.host.configure_search(
            Some(HitRect::new(text_x, sr.y, text_max_w, sr.h)),
            language, pal.text_primary, sr_bg, s.launcher_placeholder,
        );
        if !self.query.is_empty() {
            let r_clr = HitRect::new(sr.x + sr.w - 34.0, sr.y + 7.0, 26.0, 26.0);
            if self.clear_hovered {
                crate::flyouts::ui::draw_ghost_btn_bg(dc, r_clr, 13.0, false, true, false, &pal, dark);
            }
            draw_text(
                dc,
                "\u{E711}",
                &engine.fonts.icon_xs,
                r_clr.x,
                r_clr.y,
                r_clr.w,
                r_clr.h,
                if self.clear_hovered { pal.text_primary } else { pal.text_secondary },
            );
            self.clear_rect = Some(r_clr);
        }
        let mut y = 66.0;
        let body_bottom = (hf - 30.0).max(y);
        if self.scroll == 0 {
            if let Some(val) = calc {
                if y + 44.0 <= body_bottom {
                    let r = HitRect::new(16.0, y, wf - 32.0, 44.0);
                    let sel = self.selected == 0;
                    if sel {
                        let (bg, bd) = crate::flyouts::ui::selection_surface(&pal, dark, false);
                        fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_CONTROL, bg);
                        stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, crate::flyouts::ui::RADIUS_CONTROL, 1.0, bd);
                    } else {
                        fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_CONTROL, pal.card_bg);
                        stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, crate::flyouts::ui::RADIUS_CONTROL, 1.0, pal.border);
                    }
                    draw_text(dc, &format!("{} = {}", s.launcher_calc_label, val), &engine.fonts.body_bold, r.x + 14.0, r.y, r.w - 28.0, r.h, pal.accent);
                    self.calc_rect = Some(r);
                    y += 50.0;
                }
            }
        }

        if self.search.entries.is_empty() && !has_calc {
            let empty_label = if self.query.trim().is_empty() { s.launcher_empty } else { s.search_no_matches };
            draw_text(dc, empty_label, &engine.fonts.caption, 20.0, y + 6.0, wf - 40.0, 26.0, pal.text_secondary);
        } else {
            let offset = usize::from(has_calc);
            let res_skip = self.scroll.saturating_sub(offset);
            for (i, item) in self.search.entries.iter().enumerate().skip(res_skip) {
                if y + 44.0 > body_bottom {
                    break;
                }
                let r = HitRect::new(16.0, y, wf - 32.0, 44.0);
                let sel = offset + i == self.selected;
                let hov = self.hovered_row == Some(offset + i);
                if sel {
                    let (bg, bd) = crate::flyouts::ui::selection_surface(&pal, dark, hov);
                    fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_CONTROL, bg);
                    stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, crate::flyouts::ui::RADIUS_CONTROL, 1.0, bd);
                } else if hov {
                    fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_CONTROL, crate::flyouts::ui::card_fill(&pal, dark, true, false));
                    stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, crate::flyouts::ui::RADIUS_CONTROL, 1.0, crate::flyouts::ui::card_border(&pal, dark, true));
                }

                if item.kind == EntryKind::App {
                    if let Some(bmp) = self.icons.get(&item.path) {
                        let dst = D2D_RECT_F {
                            left: r.x + 10.0,
                            top: r.y + 9.0,
                            right: r.x + 36.0,
                            bottom: r.y + 35.0,
                        };
                        draw_bitmap(dc, &bmp, dst);
                    } else {
                        draw_text(dc, "\u{E737}", &engine.fonts.icon_md, r.x + 8.0, r.y, 28.0, r.h, if sel { pal.accent } else { pal.text_secondary });
                    }
                } else {
                    let g = match item.kind {
                        EntryKind::Folder => "\u{E8B7}",
                        EntryKind::Setting => "\u{E713}",
                        _ => "\u{E8A5}",
                    };
                    draw_text(dc, g, &engine.fonts.icon_md, r.x + 8.0, r.y, 28.0, r.h, if sel { pal.accent } else { pal.text_secondary });
                }
                draw_text_clipped(dc, &item.name, &engine.fonts.body_bold, r.x + 44.0, r.y + 4.0, r.w - 58.0, 18.0, pal.text_primary);
                draw_text_clipped(dc, &item.subtitle, &engine.fonts.caption, r.x + 44.0, r.y + 22.0, r.w - 58.0, 16.0, pal.text_secondary);
                self.row_rects.push((i, r));
                y += 48.0;
            }
        }

        let hint_txt = if self.copy_failed {
            if Lang::resolve(cfg.language) == Lang::ZhCn {
                "剪贴板忙碌，请重试"
            } else {
                "Clipboard busy — please retry"
            }
        } else {
            s.launcher_open_folder_hint
        };
        let hint_col = if self.copy_failed { pal.danger } else { pal.text_secondary };
        draw_text(dc, hint_txt, &engine.fonts.caption, 18.0, hf - 26.0, wf - 36.0, 20.0, hint_col);
        self.icons.finish_frame();
        let interval = self.icons.waiting().then(|| crate::native::frame_interval_ms(self.host.refresh_hz));
        self.host.set_refresh_timer_interval(interval);
    }

    pub fn hide(&mut self) {
        self.results_presented_ok = false;
        self.icons.pause();
        self.host.hide();
    }

    #[allow(dead_code, reason = "entry point for the application VSync driver")]
    pub fn is_animating(&self) -> bool {
        self.host.is_animating()
    }

    #[allow(dead_code, reason = "entry point for the application VSync driver")]
    pub fn tick_vsync(&mut self) -> bool {
        self.host.tick_vsync()
    }

    #[allow(dead_code, reason = "entry point for application idle maintenance")]
    pub fn trim_icons_if_idle(&mut self, max_idle: std::time::Duration) -> usize {
        if self.host.visible {
            0
        } else {
            self.icons.trim_if_idle(max_idle)
        }
    }

    pub fn handle_event(&mut self, ev: PopupEvent, engine: &RenderEngine, cfg: &Config, index: &IndexStore) {
        if !self.host.visible && !matches!(ev, PopupEvent::RecoverRedraw | PopupEvent::Deactivate) {
            return;
        }
        let total = usize::from(self.search.calculation.is_some()) + self.search.entries.len();
        match ev {
            PopupEvent::AnimTick => {
                let _ = self.host.tick_anim();
            }
            PopupEvent::RecoverRedraw => {
                if self.host.visible || self.host.pending_show.is_some() {
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, act, anim);
                }
            }
            PopupEvent::RefreshTick => {
                if self.host.surface.device_generation != self.surface_gen
                    || self.icons.collect(&self.host.surface.dc)
                {
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                } else if !self.icons.waiting() {
                    self.host.set_refresh_timer_interval(None);
                }
            }
            PopupEvent::Deactivate => self.hide(),
            PopupEvent::KeyDown(vk) => {
                if vk == VK_ESCAPE.0 {
                    self.hide();
                } else if vk == VK_DOWN.0 && total > 0 {
                    self.selected = (self.selected + 1) % total;
                    self.sync_scroll_to_selected = true;
                    self.copy_failed = false;
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                } else if vk == VK_UP.0 && total > 0 {
                    self.selected = if self.selected == 0 { total - 1 } else { self.selected - 1 };
                    self.sync_scroll_to_selected = true;
                    self.copy_failed = false;
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                } else if vk == VK_RETURN.0 {
                    if self.results_presented_ok {
                        let has_calc = self.search.calculation.is_some();
                        if has_calc && self.selected == 0 && self.calc_rect.is_some() {
                            if let Some(val) = self.search.calculation.clone() {
                                if copy_text_to_clipboard(self.host.hwnd, &val) {
                                    self.copy_failed = false;
                                    self.hide();
                                } else {
                                    self.copy_failed = true;
                                    self.render(engine, cfg, index);
                                    self.present_after_render(engine, cfg, index, false, false);
                                }
                            }
                        } else if let Some((vis_i, _)) = self
                            .row_rects
                            .iter()
                            .find(|(idx, _)| usize::from(has_calc) + *idx == self.selected)
                            .copied()
                        {
                            if let Some(entry) = self.search.entries.get(vis_i).cloned() {
                                let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                                self.hide();
                                if ctrl && entry.kind != EntryKind::Setting {
                                    shell_reveal_in_file_manager(&entry.path);
                                } else {
                                    let _ = launch_app_or_shortcut(&entry.path.to_string_lossy());
                                }
                            }
                        }
                    }
                }
            }
            PopupEvent::SearchChanged(query) => {
                if self.query != query {
                    self.query = query;
                    self.selected = 0;
                    self.scroll = 0;
                    self.sync_scroll_to_selected = true;
                    self.hovered_row = None;
                    self.copy_failed = false;
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                }
            }
            PopupEvent::Wheel(delta) => {
                if delta != 0 && total > 0 {
                    let hf = (self.host.height as f32 / self.host.scale.max(1.0)).max(120.0);
                    let est_vis = if hf - 30.0 >= 66.0 + 44.0 {
                        (((hf - 30.0 - 66.0) / 48.0).floor().max(1.0)) as usize
                    } else {
                        1
                    };
                    let max_scroll = total.saturating_sub(est_vis);
                    let steps = (delta.abs() / 120).max(1) as usize;
                    let next = if delta > 0 {
                        self.scroll.saturating_sub(steps)
                    } else {
                        (self.scroll + steps).min(max_scroll)
                    };
                    if next != self.scroll {
                        self.scroll = next;
                        self.sync_scroll_to_selected = false;
                        self.hovered_row = None;
                        self.render(engine, cfg, index);
                        self.present_after_render(engine, cfg, index, false, false);
                    }
                }
            }
            PopupEvent::Move(x, y) => {
                let ch = self.clear_rect.map(|r| r.contains(x, y)).unwrap_or(false);
                let sh = !ch && self.search_rect.contains(x, y);
                let has_calc = self.search.calculation.is_some();
                let hr = if self.calc_rect.map(|r| r.contains(x, y)).unwrap_or(false) {
                    Some(0)
                } else {
                    self.row_rects
                        .iter()
                        .find(|(_, r)| r.contains(x, y))
                        .map(|(idx, _)| usize::from(has_calc) + *idx)
                };
                let cursor = if ch || hr.is_some() {
                    PopupCursor::Hand
                } else if sh {
                    PopupCursor::IBeam
                } else {
                    PopupCursor::Arrow
                };
                self.host.set_cursor(cursor);
                let next_sel = hr.unwrap_or(self.selected);
                let changed = ch != self.clear_hovered
                    || sh != self.search_hovered
                    || hr != self.hovered_row
                    || next_sel != self.selected;
                if changed {
                    self.clear_hovered = ch;
                    self.search_hovered = sh;
                    self.hovered_row = hr;
                    self.selected = next_sel;
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                }
            }
            PopupEvent::Leave | PopupEvent::Cancel => {
                self.host.set_cursor(PopupCursor::Arrow);
                if self.clear_hovered || self.search_hovered || self.hovered_row.is_some() {
                    self.clear_hovered = false;
                    self.search_hovered = false;
                    self.hovered_row = None;
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                }
            }
            PopupEvent::Up(x, y) => {
                if !self.results_presented_ok {
                    return;
                }
                if self.clear_rect.map(|r| r.contains(x, y)).unwrap_or(false) {
                    self.query.clear();
                    self.host.clear_search_edit();
                    self.host.focus_search();
                    self.selected = 0;
                    self.scroll = 0;
                    self.copy_failed = false;
                    self.clear_hovered = false;
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                    return;
                }
                if self.calc_rect.map(|r| r.contains(x, y)).unwrap_or(false) {
                    if let Some(val) = self.search.calculation.clone() {
                        if copy_text_to_clipboard(self.host.hwnd, &val) {
                            self.copy_failed = false;
                            self.hide();
                        } else {
                            self.copy_failed = true;
                            self.render(engine, cfg, index);
                            self.present_after_render(engine, cfg, index, false, false);
                        }
                        return;
                    }
                }
                if let Some((idx, _)) = self.row_rects.iter().find(|(_, r)| r.contains(x, y)) {
                    if let Some(entry) = self.search.entries.get(*idx).cloned() {
                        self.hide();
                        let _ = launch_app_or_shortcut(&entry.path.to_string_lossy());
                    }
                } else if self.search_rect.contains(x, y) {
                    self.host.focus_search();
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                }
            }
            _ => {}
        }
    }
}
