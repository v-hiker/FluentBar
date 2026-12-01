use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_BACK, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};

use crate::config::Config;
use crate::flyouts::{PopupCursor, PopupEvent, PopupHost};
use crate::i18n::{strings, Lang};
use crate::native::{
    copy_text_to_clipboard, shell_open_deelevated, shell_reveal_in_file_manager, MonitorDesc,
};
use crate::render::{
    draw_bitmap, draw_flyout_surface, draw_text, draw_text_clipped, draw_win11_search_icon,
    fill_round_rect, stroke_round_rect, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::services::indexer::{eval_math, EntryKind, IndexStore, SearchEntry};
use crate::taskbar::IconCache;

pub struct LauncherFlyout {
    pub host: PopupHost,
    icons: IconCache,
    surface_gen: u64,
    index_gen: u64,
    query: String,
    results: Vec<SearchEntry>,
    calc_value: Option<String>,
    calc_rect: Option<HitRect>,
    selected: usize,
    scroll: usize,
    row_rects: Vec<(usize, HitRect)>,
    results_presented_ok: bool,
    presented_results: Vec<SearchEntry>,
    presented_calc_value: Option<String>,
    presented_calc_rect: Option<HitRect>,
    presented_row_rects: Vec<(usize, HitRect)>,
    copy_failed: bool,
    search_rect: HitRect,
    clear_rect: Option<HitRect>,
    search_hovered: bool,
    search_focused: bool,
    caret_visible: bool,
    clear_hovered: bool,
    hovered_row: Option<usize>,
    last_anchor: Option<POINT>,
    last_mon: Option<MonitorDesc>,
}

impl LauncherFlyout {
    pub fn new(engine: &RenderEngine, tag: usize, cb: unsafe fn(usize, PopupEvent)) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "FluentBarLauncher", 560, 440, tag, cb)?;
        Ok(Self {
            host,
            icons: IconCache::new(),
            surface_gen: 0,
            index_gen: 0,
            query: String::new(),
            results: Vec::new(),
            calc_value: None,
            calc_rect: None,
            selected: 0,
            scroll: 0,
            row_rects: Vec::new(),
            results_presented_ok: false,
            presented_results: Vec::new(),
            presented_calc_value: None,
            presented_calc_rect: None,
            presented_row_rects: Vec::new(),
            copy_failed: false,
            search_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
            clear_rect: None,
            search_hovered: false,
            search_focused: true,
            caret_visible: true,
            clear_hovered: false,
            hovered_row: None,
            last_anchor: None,
            last_mon: None,
        })
    }

    pub fn show(&mut self, engine: &RenderEngine, cfg: &Config, index: &IndexStore, anchor: Option<POINT>, mon: &MonitorDesc) {
        self.host.begin_show_round();
        self.query.clear();
        self.selected = 0;
        self.scroll = 0;
        self.copy_failed = false;
        self.search_hovered = false;
        self.search_focused = true;
        self.caret_visible = true;
        self.clear_hovered = false;
        self.hovered_row = None;
        self.clear_rect = None;
        self.results_presented_ok = false;
        self.presented_results.clear();
        self.presented_calc_value = None;
        self.presented_calc_rect = None;
        self.presented_row_rects.clear();
        self.results = index.search("", 6);
        self.last_anchor = anchor;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg, index);
        self.present_after_render(engine, cfg, index, true, cfg.animations_enabled);
        self.host.start_caret_blink();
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
            self.presented_results = self.results.clone();
            self.presented_calc_value = self.calc_value.clone();
            self.presented_calc_rect = self.calc_rect;
            self.presented_row_rects = self.row_rects.clone();
            self.results_presented_ok = true;
            return;
        }
        self.render(engine, cfg, index);
        if self.host.try_present_and_show(activate, animate_open) {
            self.presented_results = self.results.clone();
            self.presented_calc_value = self.calc_value.clone();
            self.presented_calc_rect = self.calc_rect;
            self.presented_row_rects = self.row_rects.clone();
            self.results_presented_ok = true;
        } else {
            self.results_presented_ok = false;
            self.host.schedule_recover_retry();
        }
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config, index: &IndexStore) {
        let calc = eval_math(&self.query);
        self.calc_value = calc.map(|v| v.to_string());
        self.calc_rect = None;
        self.results = index.search(&self.query, 7);
        let rows = self.results.len() + usize::from(calc.is_some());
        let pref_h = (88 + rows.max(1) * 48 + 26).min(490) as i32;
        let (w, h) = if let Some(mon) = &self.last_mon {
            let (cw, ch) = PopupHost::compute_clamped_viewport(560, pref_h, mon);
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
                let mut tmp_cfg = cfg.clone();
                tmp_cfg.bar_edge = crate::config::BarEdge::Bottom;
                self.host.set_size_and_place(cw, ch, center_anchor, mon, true, &tmp_cfg);
            }
            (cw, ch)
        } else {
            (560, pref_h)
        };

        let pal = ThemePalette::from_config(cfg);
        let s = strings(Lang::resolve(cfg.language));
        self.row_rects.clear();
        let has_calc = calc.is_some();
        let total_selectable = usize::from(has_calc) + self.results.len();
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
            } else if self.selected < self.scroll {
                self.scroll = self.selected;
            } else if self.selected >= self.scroll + est_vis {
                self.scroll = self.selected + 1 - est_vis;
            }
        }

        if self.host.surface.device_generation != self.surface_gen {
            self.surface_gen = self.host.surface.device_generation;
            self.icons.clear();
        }
        if index.generation != self.index_gen {
            self.index_gen = index.generation;
            self.icons.clear();
        }
        self.host.begin_draw();
        let dc = &self.host.surface.dc;
        let wf = w as f32;
        let hf = h as f32;

        draw_flyout_surface(dc, wf, hf, pal.flyout_tint, &pal, cfg.material);
        let dark = cfg.is_dark();
        let sr = HitRect::new(16.0, 12.0, wf - 32.0, 40.0);
        self.search_rect = sr;
        self.clear_rect = None;
        let sr_bg = if self.search_focused {
            if dark {
                Rgba::new(30, 35, 44, 0.96)
            } else {
                Rgba::new(255, 255, 255, 0.96)
            }
        } else if self.search_hovered {
            pal.card_hover
        } else {
            pal.card_bg
        };
        let sr_border = if self.search_focused {
            Rgba::new(
                ((pal.accent.r as f32 * 0.65) + if dark { 255.0 } else { 0.0 } * 0.35) as u8,
                ((pal.accent.g as f32 * 0.65) + if dark { 255.0 } else { 0.0 } * 0.35) as u8,
                ((pal.accent.b as f32 * 0.65) + if dark { 255.0 } else { 0.0 } * 0.35) as u8,
                if self.search_hovered { 0.72 } else { 0.56 },
            )
        } else if self.search_hovered {
            if dark { Rgba::new(255, 255, 255, 0.32) } else { Rgba::new(0, 0, 0, 0.24) }
        } else {
            pal.border
        };
        fill_round_rect(dc, sr.x, sr.y, sr.w, sr.h, 20.0, sr_bg);
        stroke_round_rect(
            dc,
            sr.x + 0.5,
            sr.y + 0.5,
            sr.w - 1.0,
            sr.h - 1.0,
            20.0,
            if self.search_focused { 1.15 } else { 1.0 },
            sr_border,
        );
        if self.search_focused {
            fill_round_rect(dc, sr.x + 18.0, sr.y + sr.h - 2.0, sr.w - 36.0, 2.0, 1.0, pal.accent);
        } else if self.search_hovered {
            let subtle_accent = Rgba {
                a: (pal.accent.a * 0.45).clamp(0.1, 1.0),
                ..pal.accent
            };
            fill_round_rect(dc, sr.x + 18.0, sr.y + sr.h - 2.0, sr.w - 36.0, 2.0, 1.0, subtle_accent);
        }
        let icon_col = if !self.query.is_empty() || self.search_hovered || self.search_focused {
            pal.accent
        } else {
            pal.text_secondary
        };
        draw_win11_search_icon(dc, sr.x + 21.0, sr.y + sr.h * 0.5, 15.0, icon_col);

        let text_x = sr.x + 42.0;
        let text_max_w = (sr.w - if self.query.is_empty() { 58.0 } else { 82.0 }).max(24.0);
        if self.query.is_empty() {
            draw_text_clipped(
                dc,
                s.launcher_placeholder,
                &engine.fonts.title_md,
                text_x + 2.0,
                sr.y,
                text_max_w - 2.0,
                sr.h,
                if self.search_hovered || self.search_focused {
                    pal.text_primary.with_alpha(0.68)
                } else {
                    pal.text_secondary
                },
            );
        } else {
            draw_text_clipped(
                dc,
                &self.query,
                &engine.fonts.title_md,
                text_x,
                sr.y,
                text_max_w,
                sr.h,
                pal.text_primary,
            );
            let r_clr = HitRect::new(sr.x + sr.w - 34.0, sr.y + 7.0, 26.0, 26.0);
            if self.clear_hovered {
                fill_round_rect(dc, r_clr.x, r_clr.y, r_clr.w, r_clr.h, 13.0, pal.card_active);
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
        if self.search_focused && self.caret_visible {
            let tw = if self.query.is_empty() {
                0.0
            } else {
                engine.measure_text_width(&self.query, &engine.fonts.title_md, text_max_w, sr.h)
            };
            let caret_x = (text_x + tw + 1.0).min(text_x + text_max_w - 2.0);
            let caret_h = (sr.h - 18.0).clamp(14.0, 22.0);
            fill_round_rect(
                dc,
                caret_x,
                sr.y + (sr.h - caret_h) * 0.5,
                2.0,
                caret_h,
                1.0,
                pal.accent,
            );
        }

        let mut y = 66.0;
        let body_bottom = (hf - 30.0).max(y);
        if self.scroll == 0 {
            if let Some(val) = calc {
                if y + 44.0 <= body_bottom {
                    let r = HitRect::new(16.0, y, wf - 32.0, 44.0);
                    let sel = self.selected == 0;
                    fill_round_rect(dc, r.x, r.y, r.w, r.h, 9.0, pal.card_active);
                    if sel {
                        stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 9.0, 1.2, pal.accent);
                    }
                    draw_text(dc, &format!("{} = {}", s.launcher_calc_label, val), &engine.fonts.body_bold, r.x + 14.0, r.y, r.w - 28.0, r.h, pal.accent);
                    self.calc_rect = Some(r);
                    y += 50.0;
                }
            }
        }

        if self.results.is_empty() && !has_calc {
            draw_text(dc, s.launcher_empty, &engine.fonts.caption, 20.0, y + 6.0, wf - 40.0, 26.0, pal.text_secondary);
        } else {
            let offset = usize::from(has_calc);
            let res_skip = self.scroll.saturating_sub(offset);
            for (i, item) in self.results.iter().enumerate().skip(res_skip) {
                if y + 44.0 > body_bottom {
                    break;
                }
                let r = HitRect::new(16.0, y, wf - 32.0, 44.0);
                let sel = offset + i == self.selected;
                let hov = self.hovered_row == Some(offset + i);
                let row_bg = if sel {
                    pal.card_active
                } else if hov {
                    pal.card_hover
                } else {
                    pal.card_bg
                };
                fill_round_rect(dc, r.x, r.y, r.w, r.h, 9.0, row_bg);
                if sel {
                    stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 9.0, 1.0, pal.accent);
                } else if hov {
                    stroke_round_rect(dc, r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 9.0, 1.0, pal.border);
                }

                let p_str = item.path.to_string_lossy().to_string();
                if item.kind == EntryKind::App {
                    if let Some(bmp) = self.icons.get_or_extract(dc, &p_str, &p_str, 0) {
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
                    let g = if item.kind == EntryKind::Folder { "\u{E8B7}" } else { "\u{E8A5}" };
                    draw_text(dc, g, &engine.fonts.icon_md, r.x + 8.0, r.y, 28.0, r.h, if sel { pal.accent } else { pal.text_secondary });
                }
                draw_text(dc, &item.name, &engine.fonts.body_bold, r.x + 44.0, r.y + 4.0, r.w - 58.0, 18.0, pal.text_primary);
                draw_text(dc, &item.subtitle, &engine.fonts.caption, r.x + 44.0, r.y + 22.0, r.w - 58.0, 16.0, pal.text_secondary);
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
    }

    pub fn handle_event(&mut self, ev: PopupEvent, engine: &RenderEngine, cfg: &Config, index: &IndexStore) {
        let total = usize::from(self.calc_value.is_some()) + self.results.len();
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
            PopupEvent::CaretTick => {
                if self.host.visible && self.search_focused {
                    self.caret_visible = !self.caret_visible;
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                } else {
                    self.host.stop_caret_blink();
                }
            }
            PopupEvent::Deactivate => {
                self.results_presented_ok = false;
                self.presented_results.clear();
                self.presented_calc_value = None;
                self.presented_calc_rect = None;
                self.presented_row_rects.clear();
                self.host.stop_caret_blink();
                self.host.hide();
            }
            PopupEvent::KeyDown(vk) => {
                if vk == VK_ESCAPE.0 {
                    self.host.stop_caret_blink();
                    self.host.hide();
                } else if vk == VK_BACK.0 {
                    self.query.pop();
                    self.selected = 0;
                    self.scroll = 0;
                    self.copy_failed = false;
                    self.search_focused = true;
                    self.caret_visible = true;
                    self.host.start_caret_blink();
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                } else if vk == VK_DOWN.0 && total > 0 {
                    self.selected = (self.selected + 1) % total;
                    self.copy_failed = false;
                    self.search_focused = true;
                    self.caret_visible = true;
                    self.host.start_caret_blink();
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                } else if vk == VK_UP.0 && total > 0 {
                    self.selected = if self.selected == 0 { total - 1 } else { self.selected - 1 };
                    self.copy_failed = false;
                    self.search_focused = true;
                    self.caret_visible = true;
                    self.host.start_caret_blink();
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                } else if vk == VK_RETURN.0 {
                    if self.results_presented_ok {
                        let has_calc = self.presented_calc_value.is_some();
                        if has_calc && self.selected == 0 && self.presented_calc_rect.is_some() {
                            if let Some(val) = self.presented_calc_value.clone() {
                                if copy_text_to_clipboard(self.host.hwnd, &val) {
                                    self.copy_failed = false;
                                    self.host.hide();
                                } else {
                                    self.copy_failed = true;
                                    self.render(engine, cfg, index);
                                    self.present_after_render(engine, cfg, index, false, false);
                                }
                            }
                        } else if let Some((vis_i, _)) = self
                            .presented_row_rects
                            .iter()
                            .find(|(idx, _)| usize::from(has_calc) + *idx == self.selected)
                            .copied()
                        {
                            if let Some(entry) = self.presented_results.get(vis_i).cloned() {
                                let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                                self.host.hide();
                                if ctrl {
                                    shell_reveal_in_file_manager(&entry.path);
                                } else {
                                    let _ = shell_open_deelevated(&entry.path.to_string_lossy(), None);
                                }
                            }
                        }
                    }
                }
            }
            PopupEvent::Char(ch) => {
                if !ch.is_control() {
                    self.query.push(ch);
                    self.selected = 0;
                    self.scroll = 0;
                    self.copy_failed = false;
                    self.search_focused = true;
                    self.caret_visible = true;
                    self.host.start_caret_blink();
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                }
            }
            PopupEvent::Move(x, y) => {
                let ch = self.clear_rect.map(|r| r.contains(x, y)).unwrap_or(false);
                let sh = !ch && self.search_rect.contains(x, y);
                let has_calc = self.calc_value.is_some();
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
                if self.clear_rect.map(|r| r.contains(x, y)).unwrap_or(false) {
                    self.query.clear();
                    self.selected = 0;
                    self.scroll = 0;
                    self.copy_failed = false;
                    self.clear_hovered = false;
                    self.search_focused = true;
                    self.caret_visible = true;
                    self.host.start_caret_blink();
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                    return;
                }
                if self.calc_rect.map(|r| r.contains(x, y)).unwrap_or(false) {
                    if let Some(val) = self.calc_value.clone() {
                        if copy_text_to_clipboard(self.host.hwnd, &val) {
                            self.copy_failed = false;
                            self.host.stop_caret_blink();
                            self.host.hide();
                        } else {
                            self.copy_failed = true;
                            self.render(engine, cfg, index);
                            self.present_after_render(engine, cfg, index, false, false);
                        }
                        return;
                    }
                }
                if let Some((idx, _)) = self.row_rects.iter().find(|(_, r)| r.contains(x, y)) {
                    if let Some(entry) = self.results.get(*idx).cloned() {
                        self.host.stop_caret_blink();
                        self.host.hide();
                        let _ = shell_open_deelevated(&entry.path.to_string_lossy(), None);
                    }
                } else if self.search_rect.contains(x, y) {
                    self.search_focused = true;
                    self.caret_visible = true;
                    self.host.start_caret_blink();
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                } else if self.search_focused {
                    self.search_focused = false;
                    self.caret_visible = false;
                    self.host.stop_caret_blink();
                    self.render(engine, cfg, index);
                    self.present_after_render(engine, cfg, index, false, false);
                }
            }
            _ => {}
        }
    }
}
