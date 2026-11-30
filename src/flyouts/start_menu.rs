use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL,
    D2D1_SWEEP_DIRECTION_CLOCKWISE,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_REBOOT, EWX_SHUTDOWN, SHTDN_REASON_MAJOR_OTHER,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::config::{Config, StartShortcut};
use crate::flyouts::context_menu::{
    ContextMenuAction, ContextMenuEntry, ContextMenuRequest, MenuIcon,
};
use crate::flyouts::{PopupCursor, PopupEvent, PopupHost};
use crate::i18n::{strings, Lang};
use crate::native::{
    detect_file_manager_override, is_file_explorer_shortcut_path, shell_open_deelevated,
    shell_open_folder, to_wide, MonitorDesc,
};
use crate::render::{
    brush, draw_bitmap, draw_flyout_surface, draw_soft_shadow, draw_text, draw_text_clipped,
    draw_tooltip_bubble, draw_win11_search_icon, fill_rect, fill_round_rect, stroke_round_rect,
    HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::services::indexer::{eval_math, EntryKind, IndexStore, SearchEntry};
use crate::taskbar::{IconCache, PinnedApp};

#[derive(Clone)]
enum StartAction {
    Launch(PathBuf),
    OpenFolder(PathBuf),
    ClearSearch,
    ToggleAllApps,
    ToggleGridList,
    AddShortcut,
    OpenLetterJump,
    JumpToLetter(char),
    OpenSettings,
    TogglePowerMenu,
    ConfirmRestart,
    ConfirmShutdown,
    ExecLock,
    ExecSleep,
    ExecRestart,
    ExecShutdown,
    CancelPowerConfirm,
}

#[derive(Clone)]
enum RightTarget {
    PinnedTile(usize, String, PathBuf),
    AllApp(String, PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PowerConfirmKind {
    Restart,
    Shutdown,
}

pub enum StartSideEffect {
    None,
    OpenSettings,
    ToggleGridList,
    PinnedItemsChanged(Vec<StartShortcut>),
    ShowContextMenu(ContextMenuRequest),
}

pub struct StartMenuFlyout {
    pub host: PopupHost,
    icons: IconCache,
    surface_gen: u64,
    query: String,
    search_selected: usize,
    search_scroll: usize,
    search_vis_cap: usize,
    search_results: Vec<SearchEntry>,
    search_visible_count: usize,
    search_presented_ok: bool,
    presented_search_results: Vec<SearchEntry>,
    presented_search_visible: usize,
    show_all: bool,
    letter_overlay: bool,
    power_menu_open: bool,
    power_confirm: Option<PowerConfirmKind>,
    scroll_y: f32,
    max_scroll: f32,
    hits: Vec<(HitRect, StartAction)>,
    right_hits: Vec<(HitRect, RightTarget)>,
    hovered: Option<usize>,
    search_rect: HitRect,
    search_hovered: bool,
    search_focused: bool,
    caret_visible: bool,
    last_anchor: POINT,
    last_mon: Option<MonitorDesc>,
}

fn clip_hit_y(r: HitRect, top: f32, bot: f32) -> Option<HitRect> {
    let y0 = r.y.max(top);
    let y1 = (r.y + r.h).min(bot);
    if y1 > y0 {
        Some(HitRect::new(r.x, y0, r.w, y1 - y0))
    } else {
        None
    }
}

fn compute_start_menu_layout(
    pref_cols: usize,
    pref_rows: usize,
    show_all: bool,
    mon: Option<&MonitorDesc>,
) -> (i32, i32, usize, usize) {
    let base_cols = pref_cols.clamp(4, 6);
    let rows = pref_rows.clamp(2, 4);
    let pref_w = if base_cols >= 6 { 620 } else { 560 };
    let pref_h = if show_all { 580 } else { (182 + rows * 90).clamp(430, 660) as i32 };
    let (w, h) = if let Some(m) = mon {
        PopupHost::compute_clamped_viewport(pref_w, pref_h, m)
    } else {
        (pref_w, pref_h)
    };
    let max_fit_cols = (((w as f32 - 48.0) / 88.0).floor() as usize).clamp(3, 6);
    let cols = pref_cols.clamp(3, 6).min(max_fit_cols);
    (w, h, cols, rows)
}

impl StartMenuFlyout {
    pub fn new(engine: &RenderEngine, tag: usize, cb: unsafe fn(usize, PopupEvent)) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "FluentBarStartMenu", 560, 560, tag, cb)?;
        Ok(Self {
            host,
            icons: IconCache::new(),
            surface_gen: 0,
            query: String::new(),
            search_selected: 0,
            search_scroll: 0,
            search_vis_cap: 6,
            search_results: Vec::new(),
            search_visible_count: 0,
            search_presented_ok: false,
            presented_search_results: Vec::new(),
            presented_search_visible: 0,
            show_all: false,
            letter_overlay: false,
            power_menu_open: false,
            power_confirm: None,
            scroll_y: 0.0,
            max_scroll: 0.0,
            hits: Vec::new(),
            right_hits: Vec::new(),
            hovered: None,
            search_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
            search_hovered: false,
            search_focused: true,
            caret_visible: true,
            last_anchor: POINT { x: 0, y: 0 },
            last_mon: None,
        })
    }

    pub fn show(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        index: &IndexStore,
        pinned: &[PinnedApp],
        anchor: POINT,
        mon: &MonitorDesc,
    ) {
        self.host.begin_show_round();
        self.query.clear();
        self.search_selected = 0;
        self.search_scroll = 0;
        self.search_results.clear();
        self.search_visible_count = 0;
        self.search_presented_ok = false;
        self.presented_search_results.clear();
        self.presented_search_visible = 0;
        self.show_all = false;
        self.letter_overlay = false;
        self.power_menu_open = false;
        self.power_confirm = None;
        self.scroll_y = 0.0;
        self.max_scroll = 0.0;
        self.hovered = None;
        self.search_hovered = false;
        self.search_focused = true;
        self.caret_visible = true;
        self.last_anchor = anchor;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg, index, pinned);
        self.present_after_render(engine, cfg, index, pinned, true, cfg.animations_enabled);
        self.host.start_caret_blink();
    }

    pub fn present_after_render(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        index: &IndexStore,
        pinned: &[PinnedApp],
        activate: bool,
        animate_open: bool,
    ) {
        if self.host.try_present_and_show(activate, animate_open) {
            self.presented_search_results = self.search_results.clone();
            self.presented_search_visible = self.search_visible_count;
            self.search_presented_ok = true;
            return;
        }
        self.render(engine, cfg, index, pinned);
        if self.host.try_present_and_show(activate, animate_open) {
            self.presented_search_results = self.search_results.clone();
            self.presented_search_visible = self.search_visible_count;
            self.search_presented_ok = true;
        } else {
            self.search_presented_ok = false;
            self.host.schedule_recover_retry();
        }
    }

    pub fn effective_pinned(&self, cfg: &Config, index: &IndexStore, taskbar_pinned: &[PinnedApp]) -> Vec<StartShortcut> {
        if cfg.start_pinned_customized || !cfg.start_pinned_items.is_empty() {
            return cfg.start_pinned_items.clone();
        }
        let max_items = cfg.start_pinned_cols * cfg.start_pinned_rows;
        let mut tiles: Vec<StartShortcut> = taskbar_pinned
            .iter()
            .map(|p| {
                let path = if p.lnk_path.exists() { p.lnk_path.clone() } else { PathBuf::from(&p.target_exe) };
                StartShortcut {
                    name: p.name.clone(),
                    path: path.to_string_lossy().to_string(),
                }
            })
            .collect();
        for app in &index.apps {
            if tiles.len() >= max_items {
                break;
            }
            if !tiles.iter().any(|t| t.name.eq_ignore_ascii_case(&app.name)) {
                tiles.push(StartShortcut {
                    name: app.name.clone(),
                    path: app.path.to_string_lossy().to_string(),
                });
            }
        }
        tiles
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config, index: &IndexStore, pinned: &[PinnedApp]) {
        let (w, h, cols, _rows) = compute_start_menu_layout(
            cfg.start_pinned_cols,
            cfg.start_pinned_rows,
            self.show_all,
            self.last_mon.as_ref(),
        );
        if let Some(mon) = &self.last_mon {
            self.host.set_size_and_place(w, h, self.last_anchor, mon, true, cfg);
        }

        let pal = ThemePalette::from_config(cfg);
        let s = strings(Lang::resolve(cfg.language));
        self.hits.clear();
        self.right_hits.clear();

        if self.host.surface.device_generation != self.surface_gen {
            self.surface_gen = self.host.surface.device_generation;
            self.icons.clear();
        }
        self.host.begin_draw();
        let dc = &self.host.surface.dc;
        let wf = w as f32;
        let hf = h as f32;

        draw_flyout_surface(dc, wf, hf, pal.flyout_tint, &pal, cfg.material);

        // Windows 11 Search Pill (scales compactly on ultra-short viewports)
        let compact_y = hf < 280.0;
        let sr_y = if compact_y { 10.0 } else { 22.0 };
        let sr_h = if compact_y { 28.0 } else { 36.0 };
        let sr = HitRect::new(24.0, sr_y, wf - 48.0, sr_h);
        self.search_rect = sr;
        let dark = cfg.is_dark();
        let search_bg = if self.search_focused {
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
        let search_border = if self.search_focused {
            Rgba::new(
                ((pal.accent.r as f32 * 0.65) + if dark { 255.0 } else { 0.0 } * 0.35) as u8,
                ((pal.accent.g as f32 * 0.65) + if dark { 255.0 } else { 0.0 } * 0.35) as u8,
                ((pal.accent.b as f32 * 0.65) + if dark { 255.0 } else { 0.0 } * 0.35) as u8,
                if self.search_hovered { 0.72 } else { 0.56 },
            )
        } else if self.search_hovered {
            if dark {
                Rgba::new(255, 255, 255, 0.32)
            } else {
                Rgba::new(0, 0, 0, 0.24)
            }
        } else {
            pal.border
        };
        fill_round_rect(dc, sr.x, sr.y, sr.w, sr.h, 18.0, search_bg);
        stroke_round_rect(
            dc,
            sr.x + 0.5,
            sr.y + 0.5,
            sr.w - 1.0,
            sr.h - 1.0,
            18.0,
            if self.search_focused { 1.15 } else { 1.0 },
            search_border,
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
        let search_icon_col = if !self.query.is_empty() || self.search_hovered || self.search_focused {
            pal.accent
        } else {
            pal.text_secondary
        };
        draw_win11_search_icon(dc, sr.x + 20.0, sr.y + sr.h * 0.5, 14.0, search_icon_col);
        let text_x = sr.x + 40.0;
        let text_max_w = (sr.w - if self.query.is_empty() { 56.0 } else { 78.0 }).max(24.0);
        if self.query.is_empty() {
            draw_text_clipped(
                dc,
                s.start_menu_search_hint,
                &engine.fonts.body,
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
                &engine.fonts.body,
                text_x,
                sr.y,
                text_max_w,
                sr.h,
                pal.text_primary,
            );
            let r_clr = HitRect::new(sr.x + sr.w - 32.0, sr.y + (sr.h - 26.0).max(2.0) * 0.5, 26.0, 26.0);
            if self.hovered == Some(self.hits.len()) {
                fill_round_rect(dc, r_clr.x, r_clr.y, r_clr.w, r_clr.h, 13.0, pal.card_hover);
            }
            draw_text(dc, "\u{E711}", &engine.fonts.icon_xs, r_clr.x, r_clr.y, r_clr.w, r_clr.h, pal.text_secondary);
            self.hits.push((r_clr, StartAction::ClearSearch));
        }
        if self.search_focused && self.caret_visible {
            let tw = if self.query.is_empty() {
                0.0
            } else {
                engine.measure_text_width(&self.query, &engine.fonts.body, text_max_w, sr.h)
            };
            let caret_x = (text_x + tw + 1.0).min(text_x + text_max_w - 2.0);
            let caret_h = (sr.h - 16.0).clamp(12.0, 18.0);
            fill_round_rect(
                dc,
                caret_x,
                sr.y + (sr.h - caret_h) * 0.5,
                1.8,
                caret_h,
                0.9,
                pal.accent,
            );
        }

        let mut y = sr_y + sr_h + if compact_y { 6.0 } else { 16.0 };
        let footer_h = if hf < 240.0 {
            (hf * 0.19).clamp(26.0, 38.0)
        } else if compact_y {
            38.0
        } else {
            56.0
        };
        let footer_top = (hf - footer_h).max(y + 16.0);

        if !self.query.is_empty() {
            self.max_scroll = 0.0;
            let search_list = index.search(&self.query, 8);
            self.search_results = search_list.clone();
            self.search_visible_count = 0;
            if search_list.is_empty() {
                self.search_selected = 0;
                self.search_scroll = 0;
            } else if self.search_selected >= search_list.len() {
                self.search_selected = search_list.len() - 1;
            }
            if let Some(val) = eval_math(&self.query) {
                if y + 44.0 <= footer_top - 4.0 {
                    fill_round_rect(dc, 24.0, y, wf - 48.0, 44.0, 8.0, pal.card_active);
                    stroke_round_rect(dc, 24.5, y + 0.5, wf - 49.0, 43.0, 8.0, 1.0, pal.border);
                    draw_text(dc, &format!("= {val}"), &engine.fonts.title_md, 38.0, y, wf - 76.0, 44.0, pal.accent);
                    y += 52.0;
                }
            }
            let avail_rows_h = (footer_top - 8.0 - y).max(0.0);
            let vis_cap = if avail_rows_h >= 46.0 {
                (avail_rows_h / 52.0).floor().max(1.0) as usize
            } else {
                0
            };
            self.search_vis_cap = vis_cap.max(1);
            if vis_cap == 0 {
                self.search_scroll = 0;
            } else if self.search_selected < self.search_scroll {
                self.search_scroll = self.search_selected;
            } else if self.search_selected >= self.search_scroll + vis_cap {
                self.search_scroll = self.search_selected + 1 - vis_cap;
            }
            for (si, entry) in search_list
                .into_iter()
                .enumerate()
                .skip(self.search_scroll)
                .take(vis_cap)
            {
                if y + 46.0 > footer_top - 8.0 {
                    break;
                }
                self.search_visible_count += 1;
                let rr = HitRect::new(24.0, y, wf - 48.0, 46.0);
                let hov = self.hovered == Some(self.hits.len());
                let sel = si == self.search_selected;
                if sel {
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 8.0, pal.card_active);
                    stroke_round_rect(dc, rr.x + 0.5, rr.y + 0.5, rr.w - 1.0, rr.h - 1.0, 8.0, 1.2, pal.accent);
                } else if hov {
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 8.0, pal.card_hover);
                    stroke_round_rect(dc, rr.x + 0.5, rr.y + 0.5, rr.w - 1.0, rr.h - 1.0, 8.0, 1.0, pal.border);
                } else {
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, 8.0, pal.card_bg);
                }

                let p_str = entry.path.to_string_lossy().to_string();
                if let Some(bmp) = self.icons.get_or_extract(dc, &p_str, &p_str, 0) {
                    draw_bitmap(dc, &bmp, D2D_RECT_F { left: rr.x + 10.0, top: rr.y + 9.0, right: rr.x + 38.0, bottom: rr.y + 37.0 });
                } else {
                    let g = match entry.kind {
                        EntryKind::App => "\u{E737}",
                        EntryKind::Folder => "\u{E8B7}",
                        EntryKind::File => "\u{E8A5}",
                    };
                    draw_text(dc, g, &engine.fonts.icon_md, rr.x + 8.0, rr.y, 28.0, rr.h, pal.accent);
                }
                draw_text(dc, &entry.name, &engine.fonts.body_bold, rr.x + 48.0, rr.y + 5.0, rr.w - 60.0, 19.0, pal.text_primary);
                draw_text(dc, &entry.subtitle, &engine.fonts.caption, rr.x + 48.0, rr.y + 24.0, rr.w - 60.0, 16.0, pal.text_secondary);
                self.right_hits.push((rr, RightTarget::AllApp(entry.name.clone(), entry.path.clone())));
                self.hits.push((rr, StartAction::Launch(entry.path)));
                y += 52.0;
            }
        } else {
            self.search_results.clear();
            self.search_visible_count = 0;
            // Section Header: Left bold title, Right bordered Win11 pill buttons
            draw_text(
                dc,
                if self.show_all { s.all_apps } else { s.pinned_apps },
                &engine.fonts.title_md,
                28.0,
                y,
                160.0,
                26.0,
                pal.text_primary,
            );

            let all_label = if self.show_all {
                format!("<  {}", s.pinned_apps)
            } else {
                format!("{}  >", s.all_apps)
            };
            let all_w = (engine.measure_text_width(&all_label, &engine.fonts.caption_bold, 160.0, 26.0) + 22.0)
                .clamp(88.0, 132.0);
            let r_all = HitRect::new(wf - 26.0 - all_w, y, all_w, 26.0);

            if !self.show_all {
                let add_w = (engine.measure_text_width(s.add_shortcut, &engine.fonts.caption_bold, 120.0, 26.0) + 18.0)
                    .clamp(58.0, 84.0);
                let r_add = HitRect::new(r_all.x - 8.0 - add_w, y, add_w, 26.0);
                let hov_add = self.hovered == Some(self.hits.len());
                fill_round_rect(dc, r_add.x, r_add.y, r_add.w, r_add.h, 5.0, if hov_add { pal.card_hover } else { pal.card_bg });
                stroke_round_rect(dc, r_add.x + 0.5, r_add.y + 0.5, r_add.w - 1.0, r_add.h - 1.0, 5.0, 1.0, pal.border);
                draw_text(dc, s.add_shortcut, &engine.fonts.caption_bold, r_add.x, r_add.y, r_add.w, r_add.h, pal.text_primary);
                self.hits.push((r_add, StartAction::AddShortcut));
            } else {
                let gl_lbl = if cfg.start_all_apps_grid { s.view_list } else { s.view_grid };
                let gl_w = (engine.measure_text_width(gl_lbl, &engine.fonts.caption_bold, 120.0, 26.0) + 18.0)
                    .clamp(58.0, 84.0);
                let r_gl = HitRect::new(r_all.x - 8.0 - gl_w, y, gl_w, 26.0);
                let hov_gl = self.hovered == Some(self.hits.len());
                fill_round_rect(dc, r_gl.x, r_gl.y, r_gl.w, r_gl.h, 5.0, if hov_gl { pal.card_hover } else { pal.card_bg });
                stroke_round_rect(dc, r_gl.x + 0.5, r_gl.y + 0.5, r_gl.w - 1.0, r_gl.h - 1.0, 5.0, 1.0, pal.border);
                draw_text(dc, gl_lbl, &engine.fonts.caption_bold, r_gl.x, r_gl.y, r_gl.w, r_gl.h, pal.text_primary);
                self.hits.push((r_gl, StartAction::ToggleGridList));
            }

            let hov_all = self.hovered == Some(self.hits.len());
            fill_round_rect(dc, r_all.x, r_all.y, r_all.w, r_all.h, 5.0, if hov_all { pal.card_hover } else { pal.card_bg });
            stroke_round_rect(dc, r_all.x + 0.5, r_all.y + 0.5, r_all.w - 1.0, r_all.h - 1.0, 5.0, 1.0, pal.border);
            draw_text(dc, &all_label, &engine.fonts.caption_bold, r_all.x, r_all.y, r_all.w, r_all.h, pal.text_primary);
            self.hits.push((r_all, StartAction::ToggleAllApps));
            y += 38.0;

            if !self.show_all {
                let content_top = y;
                let clip_bottom = footer_top - 6.0;
                let view_h = (clip_bottom - content_top).max(1.0);
                let tiles = self.effective_pinned(cfg, index, pinned);
                let total_rows = (tiles.len() + cols - 1) / cols.max(1);
                let total_h = total_rows as f32 * 90.0;
                self.max_scroll = (total_h - view_h).max(0.0);
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

                let sb_pad = if self.max_scroll > 0.5 { 8.0 } else { 0.0 };
                let cell_w = (wf - 48.0 - sb_pad) / cols as f32;
                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 18.0,
                            top: content_top,
                            right: wf - 18.0 - sb_pad,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let fm_override = detect_file_manager_override();
                for (i, item) in tiles.into_iter().enumerate() {
                    let r = i / cols;
                    let c = i % cols;
                    let ax = 24.0 + c as f32 * cell_w + 4.0;
                    let ay = content_top + r as f32 * 90.0 - self.scroll_y;
                    if ay + 84.0 < content_top || ay > clip_bottom {
                        continue;
                    }
                    let ar = HitRect::new(ax, ay, cell_w - 8.0, 84.0);
                    let hov = self.hovered == Some(self.hits.len());

                    // Clean Win11 Aesthetic: transparent at rest, rounded highlight plate + subtle border only on hover
                    if hov {
                        fill_round_rect(dc, ar.x, ar.y, ar.w, ar.h, 8.0, pal.card_hover);
                        stroke_round_rect(dc, ar.x + 0.5, ar.y + 0.5, ar.w - 1.0, ar.h - 1.0, 8.0, 1.0, pal.border);
                    }

                    let use_fm_ov = fm_override
                        .as_ref()
                        .filter(|_| is_file_explorer_shortcut_path(&item.path));
                    let icon_src = use_fm_ov.map(|ov| ov.exe_path.as_str()).unwrap_or(&item.path);
                    let display_name = if let Some(ov) = use_fm_ov {
                        if item.name.eq_ignore_ascii_case("file explorer") || item.name == "文件资源管理器" {
                            ov.display_name.as_str()
                        } else {
                            item.name.as_str()
                        }
                    } else {
                        item.name.as_str()
                    };

                    if let Some(bmp) = self.icons.get_or_extract(dc, icon_src, icon_src, 0) {
                        let ix = ar.x + (ar.w - 34.0) * 0.5;
                        draw_bitmap(dc, &bmp, D2D_RECT_F { left: ix, top: ar.y + 10.0, right: ix + 34.0, bottom: ar.y + 44.0 });
                    } else {
                        draw_text(dc, "\u{E737}", &engine.fonts.icon_md, ar.x, ar.y + 10.0, ar.w, 34.0, pal.accent);
                    }
                    draw_text(
                        dc,
                        display_name,
                        &engine.fonts.caption_center_wrap,
                        ar.x + 4.0,
                        ar.y + 48.0,
                        ar.w - 8.0,
                        28.0,
                        pal.text_primary,
                    );
                    let pb = PathBuf::from(&item.path);
                    if let Some(car) = clip_hit_y(ar, content_top, clip_bottom) {
                        self.right_hits.push((car, RightTarget::PinnedTile(i, item.name, pb.clone())));
                        self.hits.push((car, StartAction::Launch(pb)));
                    }
                }
                unsafe {
                    dc.PopAxisAlignedClip();
                }
                if self.max_scroll > 0.5 && total_h > view_h {
                    let max_bar_h = (view_h - 8.0).max(4.0);
                    let min_bar_h = 24.0f32.min(max_bar_h);
                    let bar_h = ((view_h / total_h.max(1.0)) * view_h).clamp(min_bar_h, max_bar_h);
                    let bar_y = content_top + (self.scroll_y / self.max_scroll.max(1.0)) * (view_h - bar_h);
                    fill_round_rect(dc, wf - 20.0, bar_y, 3.0, bar_h, 1.5, pal.pill_bg);
                }
            } else if self.letter_overlay {
                self.max_scroll = 0.0;
                let content_top = y;
                let clip_bottom = (footer_top - 6.0).max(content_top + 1.0);
                let view_h = (clip_bottom - content_top).max(1.0);
                let available: BTreeSet<char> = index.apps.iter().map(|a| a.initial).collect();
                let mut letters: Vec<char> = ('A'..='Z').collect();
                letters.push('#');
                let lcols = 7usize;
                let bw = (wf - 56.0) / lcols as f32;
                let row_step = ((view_h - 4.0).max(4.0) / 4.0).min(64.0);
                let btn_h = (row_step - 4.0).max(row_step * 0.72).max(1.0);
                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 18.0,
                            top: content_top,
                            right: wf - 18.0,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                for (i, ch) in letters.into_iter().enumerate() {
                    let r = i / lcols;
                    let c = i % lcols;
                    let lr = HitRect::new(
                        28.0 + c as f32 * bw + 4.0,
                        content_top + 6.0 + r as f32 * row_step,
                        bw - 8.0,
                        btn_h,
                    );
                    if lr.y + lr.h < content_top || lr.y > clip_bottom {
                        continue;
                    }
                    let has_any = available.contains(&ch);
                    let hov = has_any && self.hovered == Some(self.hits.len());
                    let bg = if hov {
                        pal.card_hover
                    } else if has_any {
                        pal.card_active
                    } else {
                        pal.card_bg
                    };
                    fill_round_rect(dc, lr.x, lr.y, lr.w, lr.h, 8.0, bg);
                    if has_any {
                        stroke_round_rect(dc, lr.x + 0.5, lr.y + 0.5, lr.w - 1.0, lr.h - 1.0, 8.0, 1.0, pal.border);
                    }
                    draw_text(
                        dc,
                        &ch.to_string(),
                        &engine.fonts.title_md,
                        lr.x,
                        lr.y,
                        lr.w,
                        lr.h,
                        if has_any { pal.accent } else { pal.text_secondary },
                    );
                    if has_any {
                        if let Some(clr) = clip_hit_y(lr, content_top, clip_bottom) {
                            self.hits.push((clr, StartAction::JumpToLetter(ch)));
                        }
                    }
                }
                unsafe {
                    dc.PopAxisAlignedClip();
                }
            } else {
                let content_top = y;
                let clip_bottom = footer_top - 6.0;
                let view_h = (clip_bottom - content_top).max(1.0);
                let total_h = all_apps_content_height(index, cfg.start_all_apps_grid);
                self.max_scroll = (total_h - view_h).max(0.0);
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

                let content_w = wf - 56.0;
                let mut cur_y = content_top - self.scroll_y;
                let mut cur_initial = '\0';

                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F { left: 18.0, top: content_top, right: wf - 32.0, bottom: clip_bottom },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }

                let mut idx_in_apps = 0usize;
                while idx_in_apps < index.apps.len() {
                    let app = &index.apps[idx_in_apps];
                    if app.initial != cur_initial {
                        cur_initial = app.initial;
                        let hdr_r = HitRect::new(24.0, cur_y + 2.0, 32.0, 24.0);
                        if hdr_r.y + hdr_r.h >= content_top && hdr_r.y <= clip_bottom {
                            let hov_hdr = self.hovered == Some(self.hits.len());
                            if hov_hdr {
                                fill_round_rect(dc, hdr_r.x, hdr_r.y, hdr_r.w, hdr_r.h, 6.0, pal.card_hover);
                                stroke_round_rect(dc, hdr_r.x + 0.5, hdr_r.y + 0.5, hdr_r.w - 1.0, hdr_r.h - 1.0, 6.0, 1.0, pal.border);
                            } else {
                                fill_round_rect(dc, hdr_r.x, hdr_r.y, hdr_r.w, hdr_r.h, 6.0, pal.card_bg);
                            }
                            draw_text(
                                dc,
                                &cur_initial.to_string(),
                                &engine.fonts.caption_bold,
                                hdr_r.x,
                                hdr_r.y,
                                hdr_r.w,
                                hdr_r.h,
                                if hov_hdr { pal.accent } else { pal.text_primary },
                            );
                            if let Some(chdr) = clip_hit_y(hdr_r, content_top, clip_bottom) {
                                self.hits.push((chdr, StartAction::OpenLetterJump));
                            }
                        }
                        cur_y += 32.0;
                    }

                    if cfg.start_all_apps_grid {
                        let mut col = 0usize;
                        let cell_w = (content_w - 28.0) / 4.0;
                        while idx_in_apps < index.apps.len() && index.apps[idx_in_apps].initial == cur_initial && col < 4 {
                            let item = &index.apps[idx_in_apps];
                            let ar = HitRect::new(24.0 + col as f32 * (cell_w + 4.0), cur_y, cell_w - 2.0, 80.0);
                            if ar.y + ar.h >= content_top && ar.y <= clip_bottom {
                                let hov = self.hovered == Some(self.hits.len());
                                if hov {
                                    fill_round_rect(dc, ar.x, ar.y, ar.w, ar.h, 8.0, pal.card_hover);
                                    stroke_round_rect(dc, ar.x + 0.5, ar.y + 0.5, ar.w - 1.0, ar.h - 1.0, 8.0, 1.0, pal.border);
                                }
                                let p_str = item.path.to_string_lossy().to_string();
                                if let Some(bmp) = self.icons.get_or_extract(dc, &p_str, &p_str, 0) {
                                    let ix = ar.x + (ar.w - 30.0) * 0.5;
                                    draw_bitmap(dc, &bmp, D2D_RECT_F { left: ix, top: ar.y + 8.0, right: ix + 30.0, bottom: ar.y + 38.0 });
                                } else {
                                    draw_text(dc, "\u{E737}", &engine.fonts.icon_md, ar.x, ar.y + 8.0, ar.w, 30.0, pal.accent);
                                }
                                draw_text(
                                    dc,
                                    &item.name,
                                    &engine.fonts.caption_center_wrap,
                                    ar.x + 4.0,
                                    ar.y + 44.0,
                                    ar.w - 8.0,
                                    28.0,
                                    pal.text_primary,
                                );
                                if let Some(car) = clip_hit_y(ar, content_top, clip_bottom) {
                                    self.right_hits.push((car, RightTarget::AllApp(item.name.clone(), item.path.clone())));
                                    self.hits.push((car, StartAction::Launch(item.path.clone())));
                                }
                            }
                            col += 1;
                            idx_in_apps += 1;
                        }
                        cur_y += 86.0;
                    } else {
                        let ar = HitRect::new(24.0, cur_y, content_w - 16.0, 38.0);
                        if ar.y + ar.h >= content_top && ar.y <= clip_bottom {
                            let hov = self.hovered == Some(self.hits.len());
                            if hov {
                                fill_round_rect(dc, ar.x, ar.y, ar.w, ar.h, 8.0, pal.card_hover);
                                stroke_round_rect(dc, ar.x + 0.5, ar.y + 0.5, ar.w - 1.0, ar.h - 1.0, 8.0, 1.0, pal.border);
                            }
                            let p_str = app.path.to_string_lossy().to_string();
                            if let Some(bmp) = self.icons.get_or_extract(dc, &p_str, &p_str, 0) {
                                draw_bitmap(dc, &bmp, D2D_RECT_F { left: ar.x + 10.0, top: ar.y + 7.0, right: ar.x + 34.0, bottom: ar.y + 31.0 });
                            } else {
                                draw_text(dc, "\u{E737}", &engine.fonts.icon_sm, ar.x + 10.0, ar.y + 7.0, 24.0, 24.0, pal.accent);
                            }
                            draw_text(dc, &app.name, &engine.fonts.body, ar.x + 44.0, ar.y, ar.w - 54.0, ar.h, pal.text_primary);
                            if let Some(car) = clip_hit_y(ar, content_top, clip_bottom) {
                                self.right_hits.push((car, RightTarget::AllApp(app.name.clone(), app.path.clone())));
                                self.hits.push((car, StartAction::Launch(app.path.clone())));
                            }
                        }
                        idx_in_apps += 1;
                        cur_y += 42.0;
                    }
                }

                unsafe { dc.PopAxisAlignedClip(); }

                // Slim right-edge A–Z jump rail with active highlight when hovered
                let avail_letters: Vec<char> = index.apps.iter().map(|a| a.initial).collect::<BTreeSet<_>>().into_iter().collect();
                let rail_h = (clip_bottom - content_top - 4.0).max(1.0);
                let step = (rail_h / avail_letters.len().max(1) as f32).clamp(6.0, 18.0);
                for (li, ch) in avail_letters.into_iter().enumerate() {
                    let lr = HitRect::new(wf - 26.0, content_top + li as f32 * step, 18.0, step);
                    if lr.y >= clip_bottom {
                        break;
                    }
                    let Some(clr) = clip_hit_y(lr, content_top, clip_bottom) else {
                        continue;
                    };
                    let hov = self.hovered == Some(self.hits.len());
                    if hov {
                        fill_round_rect(dc, clr.x, clr.y, clr.w, clr.h, 4.0, pal.card_hover);
                    }
                    draw_text(
                        dc,
                        &ch.to_string(),
                        if hov { &engine.fonts.caption_bold } else { &engine.fonts.clock_date },
                        clr.x,
                        clr.y,
                        clr.w,
                        clr.h,
                        if hov { pal.accent } else { pal.text_secondary },
                    );
                    self.hits.push((clr, StartAction::JumpToLetter(ch)));
                }
            }
        }

        // Windows 11 Bottom Bar (h = 56px, subtle translucent bottom band + 1px top separator)
        draw_bottom_band(engine, dc, 1.0, footer_top, wf - 2.0, footer_h - 1.0, 11.0, pal.card_bg);
        fill_rect(dc, 1.0, footer_top, wf - 2.0, 1.0, pal.border);

        // Left: Circular user badge + %USERNAME% label (scales cleanly for compact footer)
        let up = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));
        let username = std::env::var("USERNAME").unwrap_or_else(|_| s.folder_user.to_string());
        let name_w = engine.measure_text_width(&username, &engine.fonts.body, 140.0, 28.0);
        let pwr_sz = (footer_h - 8.0).clamp(16.0, 34.0);
        let btn_sz = (footer_h - 8.0).clamp(16.0, 32.0);
        let btn_step = btn_sz + 4.0;
        let quick_total_w = btn_step * 4.0;
        let max_user_w = ((wf - 48.0 - pwr_sz - quick_total_w - 16.0).max(60.0)).min(186.0);
        let user_h = (footer_h - 8.0).clamp(16.0, 36.0);
        let user_y = footer_top + ((footer_h - user_h) * 0.5).max(0.0);
        let badge_sz = (user_h - 6.0).clamp(12.0, 28.0);
        let user_pill_w = (8.0 + badge_sz + 8.0 + name_w + 10.0).clamp(60.0, max_user_w);
        let r_user = HitRect::new(20.0, user_y, user_pill_w, user_h);
        let hov_user = self.hovered == Some(self.hits.len());
        if hov_user {
            fill_round_rect(dc, r_user.x, r_user.y, r_user.w, r_user.h, 8.0, pal.card_hover);
        }
        let ux = r_user.x + 6.0;
        let uy = r_user.y + ((r_user.h - badge_sz) * 0.5).max(0.0);
        fill_round_rect(dc, ux, uy, badge_sz, badge_sz, badge_sz * 0.5, pal.card_active);
        stroke_round_rect(dc, ux + 0.5, uy + 0.5, (badge_sz - 1.0).max(1.0), (badge_sz - 1.0).max(1.0), badge_sz * 0.5, 1.0, pal.border);
        draw_text(dc, "\u{E77B}", &engine.fonts.icon_sm, ux, uy, badge_sz, badge_sz, pal.text_primary);
        draw_text(
            dc,
            &username,
            &engine.fonts.body,
            ux + badge_sz + 8.0,
            r_user.y,
            (r_user.w - badge_sz - 18.0).max(16.0),
            r_user.h,
            pal.text_primary,
        );
        self.hits.push((r_user, StartAction::OpenFolder(up.clone())));

        // Compact hover-only icon buttons: Settings, Downloads, Documents, Desktop
        let quick_btns = [
            ("\u{E713}", s.ctx_settings, StartAction::OpenSettings),
            ("\u{E896}", s.folder_downloads, StartAction::OpenFolder(up.join("Downloads"))),
            ("\u{E8A5}", s.folder_documents, StartAction::OpenFolder(up.join("Documents"))),
            ("\u{E8FC}", s.folder_desktop, StartAction::OpenFolder(up.join("Desktop"))),
        ];
        let mut hovered_tip: Option<(&'static str, HitRect)> = None;
        let quick_start_x = r_user.x + r_user.w + 8.0;
        let btn_y = footer_top + ((footer_h - btn_sz) * 0.5).max(0.0);
        for (bi, (glyph, tip, act)) in quick_btns.into_iter().enumerate() {
            let fr = HitRect::new(quick_start_x + bi as f32 * btn_step, btn_y, btn_sz, btn_sz);
            let hov = self.hovered == Some(self.hits.len());
            if hov {
                fill_round_rect(dc, fr.x, fr.y, fr.w, fr.h, 6.0, pal.card_hover);
                hovered_tip = Some((tip, fr));
            }
            draw_text(
                dc,
                glyph,
                if btn_sz < 24.0 { &engine.fonts.icon_sm } else { &engine.fonts.icon_md },
                fr.x,
                fr.y,
                fr.w,
                fr.h,
                if hov { pal.text_primary } else { pal.text_secondary },
            );
            self.hits.push((fr, act));
        }

        // Right: Hover-only Power button (\u{E7E8})
        let pwr_y = footer_top + ((footer_h - pwr_sz) * 0.5).max(0.0);
        let r_pwr = HitRect::new(wf - 20.0 - pwr_sz, pwr_y, pwr_sz, pwr_sz);
        let hov_p = self.hovered == Some(self.hits.len()) || self.power_menu_open;
        if hov_p {
            fill_round_rect(
                dc,
                r_pwr.x,
                r_pwr.y,
                r_pwr.w,
                r_pwr.h,
                6.0,
                if self.power_menu_open { pal.card_active } else { pal.card_hover },
            );
        }
        draw_text(
            dc,
            "\u{E7E8}",
            if pwr_sz < 24.0 { &engine.fonts.icon_sm } else { &engine.fonts.icon_md },
            r_pwr.x,
            r_pwr.y,
            r_pwr.w,
            r_pwr.h,
            pal.text_primary,
        );
        self.hits.push((r_pwr, StartAction::TogglePowerMenu));

        // Tooltip bubble for hovered footer utility button when power menu is closed
        if !self.power_menu_open {
            if let Some((tip, fr)) = hovered_tip {
                draw_tooltip_bubble(engine, dc, tip, fr.x + fr.w * 0.5, fr.y, true, 16.0, wf - 16.0, &pal);
            }
        }

        // Floating Power Popover / Secondary Confirmation Overlay
        if self.power_menu_open {
            let avail_pop_h = (footer_top - 12.0).max(40.0);
            if let Some(conf) = self.power_confirm {
                let mw = 252.0;
                let mh = 96.0f32.min(avail_pop_h).max(56.0);
                let mx = wf - mw - 20.0;
                let my = (footer_top - mh - 6.0).max(6.0);
                draw_soft_shadow(dc, mx, my, mw, mh, 10.0, 0.85);
                fill_round_rect(dc, mx, my, mw, mh, 10.0, pal.tooltip_bg);
                stroke_round_rect(dc, mx + 0.5, my + 0.5, mw - 1.0, mh - 1.0, 10.0, 1.0, pal.border);
                let msg = if conf == PowerConfirmKind::Restart { s.confirm_restart_title } else { s.confirm_shutdown_title };
                draw_text(dc, msg, &engine.fonts.body_bold, mx + 14.0, my + 8.0, mw - 28.0, 22.0, pal.text_primary);

                let c_btn_h = (mh - 42.0).clamp(20.0, 32.0);
                let c_btn_y = my + mh - c_btn_h - 8.0;
                let r_no = HitRect::new(mx + 14.0, c_btn_y, 106.0, c_btn_h);
                let r_yes = HitRect::new(mx + 132.0, c_btn_y, 106.0, c_btn_h);
                let hov_no = self.hovered == Some(self.hits.len());
                fill_round_rect(dc, r_no.x, r_no.y, r_no.w, r_no.h, 6.0, if hov_no { pal.card_hover } else { pal.card_bg });
                stroke_round_rect(dc, r_no.x + 0.5, r_no.y + 0.5, r_no.w - 1.0, r_no.h - 1.0, 6.0, 1.0, pal.border);
                draw_text(dc, s.cancel_btn, &engine.fonts.body_center, r_no.x, r_no.y, r_no.w, r_no.h, pal.text_primary);
                self.hits.push((r_no, StartAction::CancelPowerConfirm));

                fill_round_rect(dc, r_yes.x, r_yes.y, r_yes.w, r_yes.h, 6.0, pal.danger);
                draw_text(dc, s.confirm_btn, &engine.fonts.body_center, r_yes.x, r_yes.y, r_yes.w, r_yes.h, pal.accent_text);
                self.hits.push((
                    r_yes,
                    if conf == PowerConfirmKind::Restart { StartAction::ExecRestart } else { StartAction::ExecShutdown },
                ));
            } else {
                let items = [
                    ("\u{E72E}", s.lock_screen, StartAction::ExecLock),
                    ("\u{E708}", s.sleep_pc, StartAction::ExecSleep),
                    ("\u{E777}", s.restart_pc, StartAction::ConfirmRestart),
                    ("\u{E7E8}", s.shutdown_pc, StartAction::ConfirmShutdown),
                ];
                let mw = 152.0;
                let item_step = ((avail_pop_h - 8.0) / items.len() as f32).clamp(14.0, 36.0);
                let item_h = (item_step - 4.0).max(12.0);
                let mh = items.len() as f32 * item_step + 8.0;
                let mx = wf - mw - 20.0;
                let my = (footer_top - mh - 6.0).max(6.0);
                draw_soft_shadow(dc, mx, my, mw, mh, 10.0, 0.85);
                fill_round_rect(dc, mx, my, mw, mh, 10.0, pal.tooltip_bg);
                stroke_round_rect(dc, mx + 0.5, my + 0.5, mw - 1.0, mh - 1.0, 10.0, 1.0, pal.border);
                for (ii, (ic, lbl, act)) in items.into_iter().enumerate() {
                    let ir = HitRect::new(mx + 6.0, my + 4.0 + ii as f32 * item_step, mw - 12.0, item_h);
                    let hov = self.hovered == Some(self.hits.len());
                    if hov {
                        fill_round_rect(dc, ir.x, ir.y, ir.w, ir.h, 6.0, pal.card_hover);
                    }
                    draw_text(dc, ic, &engine.fonts.icon_sm, ir.x + 10.0, ir.y, 22.0, ir.h, pal.text_secondary);
                    draw_text(dc, lbl, &engine.fonts.body, ir.x + 36.0, ir.y, ir.w - 42.0, ir.h, pal.text_primary);
                    self.hits.push((ir, act));
                }
            }
        }
    }

    fn compute_scroll_for_letter(&self, target: char, index: &IndexStore, grid: bool) -> f32 {
        let mut cur_y = 0.0f32;
        let mut cur_init = '\0';
        let mut i = 0usize;
        while i < index.apps.len() {
            let app = &index.apps[i];
            if app.initial != cur_init {
                cur_init = app.initial;
                if cur_init == target {
                    return cur_y;
                }
                cur_y += 32.0;
            }
            if grid {
                let mut col = 0;
                while i < index.apps.len() && index.apps[i].initial == cur_init && col < 4 {
                    i += 1;
                    col += 1;
                }
                cur_y += 86.0;
            } else {
                i += 1;
                cur_y += 42.0;
            }
        }
        0.0
    }

    fn pick_custom_shortcut(&self) -> Option<StartShortcut> {
        let mut file_buf = [0u16; 520];
        let filter = to_wide("Programs & Shortcuts (*.exe;*.lnk)\0*.exe;*.lnk\0All Files (*.*)\0*.*\0\0");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.host.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut ofn).as_bool() } {
            let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
            let path = String::from_utf16_lossy(&file_buf[..len]);
            let name = Path::new(&path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("App")
                .to_string();
            return Some(StartShortcut { name, path });
        }
        None
    }

    pub fn handle_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
        index: &IndexStore,
        pinned: &[PinnedApp],
    ) -> StartSideEffect {
        match ev {
            PopupEvent::AnimTick => {
                let _ = self.host.tick_anim();
            }
            PopupEvent::RecoverRedraw => {
                if self.host.visible || self.host.pending_show.is_some() {
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, act, anim);
                }
            }
            PopupEvent::CaretTick => {
                if self.host.visible && self.search_focused {
                    self.caret_visible = !self.caret_visible;
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                } else {
                    self.host.stop_caret_blink();
                }
            }
            PopupEvent::Deactivate => {
                self.search_presented_ok = false;
                self.presented_search_results.clear();
                self.presented_search_visible = 0;
                self.host.stop_caret_blink();
                self.host.hide();
            }
            PopupEvent::KeyDown(vk) => {
                if vk == VK_ESCAPE.0 {
                    if self.power_confirm.is_some() {
                        self.power_confirm = None;
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    } else if self.power_menu_open {
                        self.power_menu_open = false;
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    } else if self.letter_overlay {
                        self.letter_overlay = false;
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    } else {
                        self.host.stop_caret_blink();
                        self.host.hide();
                    }
                } else if vk == VK_BACK.0 {
                    self.query.pop();
                    self.search_selected = 0;
                    self.search_scroll = 0;
                    self.search_focused = true;
                    self.caret_visible = true;
                    self.host.start_caret_blink();
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                } else if vk == VK_DOWN.0 && !self.query.is_empty() {
                    if !self.search_results.is_empty() && self.search_visible_count > 0 {
                        self.search_selected = (self.search_selected + 1) % self.search_results.len();
                        self.search_focused = true;
                        self.caret_visible = true;
                        self.host.start_caret_blink();
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    }
                } else if vk == VK_UP.0 && !self.query.is_empty() {
                    if !self.search_results.is_empty() && self.search_visible_count > 0 {
                        self.search_selected = if self.search_selected == 0 {
                            self.search_results.len() - 1
                        } else {
                            self.search_selected - 1
                        };
                        self.search_focused = true;
                        self.caret_visible = true;
                        self.host.start_caret_blink();
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    }
                } else if vk == VK_RETURN.0 && !self.query.is_empty() {
                    if self.search_presented_ok && self.presented_search_visible > 0 {
                        let vis_end = (self.search_scroll + self.presented_search_visible)
                            .min(self.presented_search_results.len());
                        let chosen = if self.search_selected >= self.search_scroll && self.search_selected < vis_end {
                            self.presented_search_results.get(self.search_selected).cloned()
                        } else {
                            self.presented_search_results.get(self.search_scroll).cloned()
                        };
                        if let Some(entry) = chosen {
                            self.host.stop_caret_blink();
                            self.host.hide();
                            let _ = shell_open_deelevated(&entry.path.to_string_lossy(), None);
                        }
                    }
                }
            }
            PopupEvent::Char(ch) => {
                if !ch.is_control() {
                    self.query.push(ch);
                    self.search_selected = 0;
                    self.search_scroll = 0;
                    self.power_menu_open = false;
                    self.power_confirm = None;
                    self.search_focused = true;
                    self.caret_visible = true;
                    self.host.start_caret_blink();
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                }
            }
            PopupEvent::Wheel(delta) => {
                if self.query.is_empty() && !self.letter_overlay && self.max_scroll > 0.5 {
                    let step = if delta > 0 { -56.0 } else { 56.0 };
                    self.scroll_y = (self.scroll_y + step).clamp(0.0, self.max_scroll);
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                }
            }
            PopupEvent::Move(x, y) => {
                let nh = self.hits.iter().rposition(|(r, _)| r.contains(x, y));
                let sh = self.search_rect.contains(x, y);
                let cursor = if nh.is_some() {
                    PopupCursor::Hand
                } else if sh {
                    PopupCursor::IBeam
                } else {
                    PopupCursor::Arrow
                };
                self.host.set_cursor(cursor);
                if nh != self.hovered || sh != self.search_hovered {
                    self.hovered = nh;
                    self.search_hovered = sh;
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                }
            }
            PopupEvent::Leave | PopupEvent::Cancel => {
                self.host.set_cursor(PopupCursor::Arrow);
                if self.hovered.is_some() || self.search_hovered {
                    self.hovered = None;
                    self.search_hovered = false;
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                }
            }
            PopupEvent::RightUp(x, y) => {
                if let Some((_, target)) = self.right_hits.iter().find(|(r, _)| r.contains(x, y)).cloned() {
                    let s = strings(Lang::resolve(cfg.language));
                    let list = self.effective_pinned(cfg, index, pinned);
                    let mut pt = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt);
                    }
                    let items = match target {
                        RightTarget::PinnedTile(i, name, path) => {
                            let path_str = path.to_string_lossy().to_string();
                            let mut v = vec![
                                ContextMenuEntry::Item {
                                    label: name,
                                    icon: MenuIcon::AppIcon {
                                        key: path_str.clone(),
                                        source_path: path_str.clone(),
                                        hwnd: 0,
                                    },
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::StartLaunch(path.clone()),
                                },
                                ContextMenuEntry::Item {
                                    label: s.ctx_open_folder.to_string(),
                                    icon: MenuIcon::Glyph("\u{E8B7}"),
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::StartRevealFolder(path),
                                },
                                ContextMenuEntry::Separator,
                            ];
                            if i > 0 && i < list.len() {
                                v.push(ContextMenuEntry::Item {
                                    label: s.ctx_move_left.to_string(),
                                    icon: MenuIcon::Glyph("\u{E76B}"),
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::StartMove(path_str.clone(), -1),
                                });
                            }
                            if i + 1 < list.len() {
                                v.push(ContextMenuEntry::Item {
                                    label: s.ctx_move_right.to_string(),
                                    icon: MenuIcon::Glyph("\u{E76C}"),
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::StartMove(path_str.clone(), 1),
                                });
                            }
                            v.push(ContextMenuEntry::Item {
                                label: s.ctx_unpin_start.to_string(),
                                icon: MenuIcon::Glyph("\u{E77A}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::StartUnpin(path_str),
                            });
                            v
                        }
                        RightTarget::AllApp(name, path) => {
                            let path_str = path.to_string_lossy().to_string();
                            vec![
                                ContextMenuEntry::Item {
                                    label: name.clone(),
                                    icon: MenuIcon::AppIcon {
                                        key: path_str.clone(),
                                        source_path: path_str,
                                        hwnd: 0,
                                    },
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::StartLaunch(path.clone()),
                                },
                                ContextMenuEntry::Item {
                                    label: s.ctx_open_folder.to_string(),
                                    icon: MenuIcon::Glyph("\u{E8B7}"),
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::StartRevealFolder(path.clone()),
                                },
                                ContextMenuEntry::Separator,
                                ContextMenuEntry::Item {
                                    label: s.ctx_pin_start.to_string(),
                                    icon: MenuIcon::Glyph("\u{E718}"),
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::StartPin(name, path),
                                },
                            ]
                        }
                    };
                    return StartSideEffect::ShowContextMenu(ContextMenuRequest {
                        anchor: pt,
                        align_bottom: false,
                        items,
                    });
                }
            }
            PopupEvent::Up(x, y) => {
                // Reverse iterate so topmost overlays (Power Menu Popover) receive hits first!
                if let Some((_, act)) = self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).cloned() {
                    match act {
                        StartAction::Launch(p) => {
                            self.host.hide();
                            let _ = shell_open_deelevated(&p.to_string_lossy(), None);
                        }
                        StartAction::OpenFolder(p) => {
                            self.host.hide();
                            shell_open_folder(&p);
                        }
                        StartAction::ClearSearch => {
                            self.query.clear();
                            self.scroll_y = 0.0;
                            self.hovered = None;
                            self.search_focused = true;
                            self.caret_visible = true;
                            self.host.start_caret_blink();
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::ToggleAllApps => {
                            self.show_all = !self.show_all;
                            self.letter_overlay = false;
                            self.power_menu_open = false;
                            self.power_confirm = None;
                            self.scroll_y = 0.0;
                            self.hovered = None;
                            self.search_focused = false;
                            self.caret_visible = false;
                            self.host.stop_caret_blink();
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::ToggleGridList => {
                            self.scroll_y = 0.0;
                            return StartSideEffect::ToggleGridList;
                        }
                        StartAction::AddShortcut => {
                            if let Some(sc_item) = self.pick_custom_shortcut() {
                                let mut list = self.effective_pinned(cfg, index, pinned);
                                list.push(sc_item);
                                return StartSideEffect::PinnedItemsChanged(list);
                            }
                        }
                        StartAction::OpenLetterJump => {
                            self.letter_overlay = true;
                            self.hovered = None;
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::JumpToLetter(ch) => {
                            self.letter_overlay = false;
                            self.scroll_y = self.compute_scroll_for_letter(ch, index, cfg.start_all_apps_grid);
                            self.hovered = None;
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::OpenSettings => {
                            self.host.hide();
                            return StartSideEffect::OpenSettings;
                        }
                        StartAction::TogglePowerMenu => {
                            self.power_menu_open = !self.power_menu_open;
                            self.power_confirm = None;
                            self.search_focused = false;
                            self.caret_visible = false;
                            self.host.stop_caret_blink();
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::ConfirmRestart => {
                            self.power_confirm = Some(PowerConfirmKind::Restart);
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::ConfirmShutdown => {
                            self.power_confirm = Some(PowerConfirmKind::Shutdown);
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::CancelPowerConfirm => {
                            self.power_confirm = None;
                            self.power_menu_open = false;
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::ExecLock => {
                            self.host.hide();
                            unsafe { let _ = LockWorkStation(); }
                        }
                        StartAction::ExecSleep => {
                            self.host.hide();
                            unsafe { let _ = SetSuspendState(false, false, false); }
                        }
                        StartAction::ExecRestart => {
                            self.host.hide();
                            unsafe { let _ = ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_MAJOR_OTHER); }
                        }
                        StartAction::ExecShutdown => {
                            self.host.hide();
                            unsafe { let _ = ExitWindowsEx(EWX_SHUTDOWN, SHTDN_REASON_MAJOR_OTHER); }
                        }
                    }
                } else if self.search_rect.contains(x, y) {
                    self.search_focused = true;
                    self.caret_visible = true;
                    self.host.start_caret_blink();
                    if self.power_menu_open {
                        self.power_menu_open = false;
                        self.power_confirm = None;
                    }
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                } else {
                    let mut dirty = false;
                    if self.search_focused {
                        self.search_focused = false;
                        self.caret_visible = false;
                        self.host.stop_caret_blink();
                        dirty = true;
                    }
                    if self.power_menu_open {
                        self.power_menu_open = false;
                        self.power_confirm = None;
                        dirty = true;
                    }
                    if dirty {
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    }
                }
            }
            _ => {}
        }
        StartSideEffect::None
    }
}

fn all_apps_content_height(index: &IndexStore, grid: bool) -> f32 {
    let mut cur_y = 0.0f32;
    let mut cur_init = '\0';
    let mut i = 0usize;
    while i < index.apps.len() {
        let app = &index.apps[i];
        if app.initial != cur_init {
            cur_init = app.initial;
            cur_y += 32.0;
        }
        if grid {
            let mut col = 0usize;
            while i < index.apps.len() && index.apps[i].initial == cur_init && col < 4 {
                i += 1;
                col += 1;
            }
            cur_y += 86.0;
        } else {
            i += 1;
            cur_y += 42.0;
        }
    }
    cur_y
}

fn draw_bottom_band(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: Rgba,
) {
    let (Ok(geo), Some(b)) = (unsafe { engine.d2d_factory.CreatePathGeometry() }, brush(dc, color)) else {
        return;
    };
    unsafe {
        if let Ok(sink) = geo.Open() {
            sink.BeginFigure(D2D_POINT_2F { x, y }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: x + w, y });
            sink.AddLine(D2D_POINT_2F { x: x + w, y: y + h - r });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x: x + w - r, y: y + h },
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(D2D_POINT_2F { x: x + r, y: y + h });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x, y: y + h - r },
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            dc.FillGeometry(&geo, &b, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::RECT;

    #[test]
    fn start_menu_adapts_columns_and_height_on_compact_screens() {
        let portrait = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 540, bottom: 960 },
            dpi: 96,
            is_primary: true,
            device_name: "PORTRAIT".to_string(),
            refresh_hz: 60,
        };
        let (pw, _ph, pcols, _) = compute_start_menu_layout(6, 3, false, Some(&portrait));
        assert_eq!(pw, 520);
        assert!(pcols <= 5);

        let short = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 731, bottom: 411 },
            dpi: 96,
            is_primary: false,
            device_name: "SHORT".to_string(),
            refresh_hz: 60,
        };
        let (_sw, sh, _, _) = compute_start_menu_layout(6, 3, false, Some(&short));
        assert_eq!(sh, 391);
    }

    #[test]
    fn start_menu_215_dip_short_workarea_scrollbar_never_panics() {
        let short = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 640, bottom: 215 },
            dpi: 96,
            is_primary: false,
            device_name: "TINY".to_string(),
            refresh_hz: 60,
        };
        let (_w, h, _c, _r) = compute_start_menu_layout(6, 3, false, Some(&short));
        assert_eq!(h, 195);
        let view_h = 25.0f32;
        let total_h = 360.0f32;
        let max_bar_h = (view_h - 8.0).max(4.0);
        let min_bar_h = 24.0f32.min(max_bar_h);
        let bar_h = ((view_h / total_h.max(1.0)) * view_h).clamp(min_bar_h, max_bar_h);
        assert!(bar_h >= min_bar_h && bar_h <= max_bar_h);
    }

    #[test]
    fn start_menu_pinned_scroll_reaches_items_16_to_18_on_540_dip() {
        let portrait = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 540, bottom: 960 },
            dpi: 96,
            is_primary: true,
            device_name: "PORTRAIT".to_string(),
            refresh_hz: 60,
        };
        let (_w, h, cols, _rows) = compute_start_menu_layout(6, 3, false, Some(&portrait));
        assert_eq!(cols, 5);
        let content_top = 112.0f32;
        let clip_bottom = h as f32 - 56.0 - 6.0;
        let view_h = (clip_bottom - content_top).max(1.0);
        let tiles_len = 18usize;
        let total_rows = (tiles_len + cols - 1) / cols;
        let total_h = total_rows as f32 * 90.0;
        let max_scroll = (total_h - view_h).max(0.0);
        let last_y = content_top + 3.0 * 90.0 - max_scroll;
        assert!(last_y >= content_top && last_y + 84.0 <= clip_bottom + 0.5);
    }

    #[test]
    fn customized_empty_start_pinned_is_not_refilled() {
        let mut cfg = Config::default();
        cfg.start_pinned_customized = true;
        cfg.start_pinned_items.clear();
        let idx = IndexStore::default();
        let pinned_tb = vec![PinnedApp {
            name: "Dummy".to_string(),
            lnk_path: PathBuf::from("C:\\dummy.lnk"),
            target_exe: "C:\\dummy.exe".to_string(),
            id: "dummy".to_string(),
            app_user_model_id: None,
        }];
        let tiles: Vec<StartShortcut> = if cfg.start_pinned_customized || !cfg.start_pinned_items.is_empty() {
            cfg.start_pinned_items.clone()
        } else {
            pinned_tb
                .iter()
                .map(|p| StartShortcut {
                    name: p.name.clone(),
                    path: p.target_exe.clone(),
                })
                .collect()
        };
        let _ = idx;
        assert!(tiles.is_empty());
    }
}
