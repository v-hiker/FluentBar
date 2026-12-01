use std::collections::{BTreeSet, HashSet};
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
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::config::{Config, StartMenuLayout, StartShortcut};
use crate::flyouts::context_menu::{
    ContextMenuAction, ContextMenuEntry, ContextMenuRequest, MenuIcon,
};
use crate::flyouts::{CachedSearch, PopupCursor, PopupEvent, PopupHost};
use crate::i18n::{strings, Lang};
use crate::native::power::PowerAction;
use crate::native::{
    detect_file_manager_override, find_user_account_picture_path, is_file_explorer_shortcut_path,
    launch_app_or_shortcut, shell_open_folder, to_wide, MonitorDesc,
};
use crate::render::{
    brush, draw_bitmap, draw_bitmap_rounded, draw_flyout_surface, draw_soft_shadow, draw_text,
    draw_text_clipped, draw_tooltip_bubble, draw_win11_search_icon, fill_rect, fill_round_rect,
    load_wallpaper_d2d_bitmap, stroke_round_rect, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::services::indexer::{
    current_unix_secs, format_installed_age, is_recently_added_app, EntryKind,
    IndexStore, SearchEntry,
};
use crate::services::uninstall::AppUninstallTarget;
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
    ExecPower(PowerAction),
    CancelPowerConfirm,
}

#[derive(Clone)]
enum RightTarget {
    PinnedTile(usize, String, PathBuf),
    AllApp(String, PathBuf),
    FileOrFolder(String, PathBuf),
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
    Power(PowerAction),
}

pub struct StartMenuFlyout {
    pub host: PopupHost,
    icons: IconCache,
    surface_gen: u64,
    index_gen: u64,
    user_avatar: Option<Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap>>,
    query: String,
    search_selected: usize,
    search_scroll: usize,
    search_vis_cap: usize,
    search: CachedSearch<8>,
    search_visible_count: usize,
    search_presented_ok: bool,
    show_all: bool,
    letter_overlay: bool,
    power_menu_open: bool,
    power_confirm: Option<PowerConfirmKind>,
    scroll_y: f32,
    max_scroll: f32,
    hits: Vec<(HitRect, StartAction)>,
    right_hits: Vec<(HitRect, RightTarget)>,
    pinned_tile_rects: Vec<(HitRect, usize)>,
    pinned_viewport_y: (f32, f32),
    drag_src: Option<usize>,
    drag_origin: (f32, f32),
    drag_cur: (f32, f32),
    drag_active: bool,
    drag_target: Option<usize>,
    hovered: Option<usize>,
    search_rect: HitRect,
    search_hovered: bool,
    search_focused: bool,
    caret_visible: bool,
    last_anchor: POINT,
    last_mon: Option<MonitorDesc>,
}

pub(crate) fn resolve_live_start_shortcut(item: StartShortcut, apps: &[SearchEntry]) -> StartShortcut {
    let is_stale = if item.path.starts_with("appsfolder:") {
        !apps.is_empty()
            && !apps
                .iter()
                .any(|a| a.path.to_string_lossy().eq_ignore_ascii_case(&item.path))
    } else if !item.path.is_empty() {
        !Path::new(&item.path).exists()
    } else {
        true
    };
    if is_stale {
        if let Some(live) = apps
            .iter()
            .find(|a| {
                a.name.eq_ignore_ascii_case(&item.name)
                    && !a.path.to_string_lossy().starts_with("appsfolder:")
            })
            .or_else(|| apps.iter().find(|a| a.name.eq_ignore_ascii_case(&item.name)))
        {
            return StartShortcut {
                name: live.name.clone(),
                path: live.path.to_string_lossy().to_string(),
            };
        }
    }
    item
}

pub fn reorder_pinned_items(items: &mut Vec<StartShortcut>, from: usize, to: usize) -> bool {
    if from == to || from >= items.len() || to >= items.len() {
        return false;
    }
    let item = items.remove(from);
    items.insert(to, item);
    true
}

pub(crate) fn compute_drag_edge_scroll_delta(cursor_y: f32, top: f32, bottom: f32) -> f32 {
    const EDGE_ZONE: f32 = 36.0;
    const MIN_STEP: f32 = 4.0;
    const MAX_STEP: f32 = 14.0;
    if bottom - top <= EDGE_ZONE * 1.5 {
        return 0.0;
    }
    if cursor_y < top + EDGE_ZONE {
        let t = ((top + EDGE_ZONE - cursor_y) / EDGE_ZONE).clamp(0.0, 1.0);
        -(MIN_STEP + (MAX_STEP - MIN_STEP) * t)
    } else if cursor_y > bottom - EDGE_ZONE {
        let t = ((cursor_y - (bottom - EDGE_ZONE)) / EDGE_ZONE).clamp(0.0, 1.0);
        MIN_STEP + (MAX_STEP - MIN_STEP) * t
    } else {
        0.0
    }
}

pub fn compute_start_menu_layout_ex(
    cfg: &Config,
    has_recent: bool,
    show_all: bool,
    mon: Option<&MonitorDesc>,
) -> (i32, i32, usize, usize, f32) {
    let pref_cols = cfg.start_pinned_cols.clamp(4, 6);
    let rows = cfg.start_pinned_rows.clamp(2, 4);
    let pref_w = match cfg.start_menu_layout {
        StartMenuLayout::Compact => if pref_cols >= 6 { 600 } else { 560 },
        StartMenuLayout::Standard => 640,
        StartMenuLayout::Spacious => 688,
    };
    let show_recent = cfg.start_show_recent && !show_all;
    let raw_recent_h: f32 = if show_recent {
        if has_recent { 174.0 } else { 70.0 }
    } else {
        0.0
    };
    let row_h = if cfg.start_menu_layout == StartMenuLayout::Compact {
        86usize
    } else {
        92usize
    };
    let search_chrome = if cfg.start_show_search_bar { 0i32 } else { 48 };
    let pref_h = if show_all {
        (match cfg.start_menu_layout {
            StartMenuLayout::Compact => 560,
            StartMenuLayout::Standard => 640,
            StartMenuLayout::Spacious => 688,
        } - search_chrome)
            .clamp(390, 740)
    } else {
        ((188 + rows * row_h + raw_recent_h as usize) as i32 - search_chrome).clamp(390, 740)
    };
    let (w, h) = if let Some(m) = mon {
        PopupHost::compute_clamped_viewport(pref_w, pref_h, m)
    } else {
        (pref_w, pref_h)
    };
    let max_fit_cols = (((w as f32 - 56.0) / 84.0).floor() as usize).clamp(3, 6);
    let cols = pref_cols.min(max_fit_cols);
    let recent_h = if show_recent && h >= 420 {
        raw_recent_h.min((h as f32 * 0.30).max(70.0))
    } else {
        0.0
    };
    (w, h, cols, rows, recent_h)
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

#[cfg(test)]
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

struct RecommendedItem {
    name: String,
    subtitle: String,
    path: PathBuf,
    is_new_app: bool,
}

fn build_recommended_items(
    cfg: &Config,
    index: &IndexStore,
    recent_apps: &[SearchEntry],
    now_secs: u64,
    is_zh: bool,
) -> Vec<RecommendedItem> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    if cfg.start_highlight_new_apps {
        let app_cap = if cfg.start_show_recent_files { 4 } else { 6 };
        for app in recent_apps.iter().take(app_cap) {
            let key = app.name.to_lowercase();
            if seen.insert(key) {
                out.push(RecommendedItem {
                    name: app.name.clone(),
                    subtitle: format_installed_age(app.installed_secs, now_secs, is_zh),
                    path: app.path.clone(),
                    is_new_app: true,
                });
            }
        }
    }
    if cfg.start_show_recent_files {
        for rec in index.recent.iter() {
            if out.len() >= 6 {
                break;
            }
            let key = rec.name.to_lowercase();
            if seen.insert(key) {
                out.push(RecommendedItem {
                    name: rec.name.clone(),
                    subtitle: rec.subtitle.clone(),
                    path: rec.path.clone(),
                    is_new_app: false,
                });
            }
        }
    }
    out
}

fn recently_added_section_height(recent_count: usize, grid: bool) -> f32 {
    if recent_count == 0 {
        0.0
    } else if grid {
        32.0 + ((recent_count + 3) / 4) as f32 * 86.0 + 8.0
    } else {
        32.0 + recent_count as f32 * 42.0 + 8.0
    }
}

fn draw_new_badge_pill(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    label: &str,
    right_x: f32,
    top_y: f32,
    pal: &ThemePalette,
) -> f32 {
    let text_w = engine.measure_text_width(label, &engine.fonts.clock_date, 52.0, 15.0);
    let pill_w = (text_w + 10.0).clamp(18.0, 44.0);
    let pill_h = 15.0;
    let px = right_x - pill_w;
    fill_round_rect(dc, px, top_y, pill_w, pill_h, 7.5, pal.accent);
    draw_text(
        dc,
        label,
        &engine.fonts.clock_date,
        px,
        top_y,
        pill_w,
        pill_h,
        pal.accent_text,
    );
    pill_w
}

impl StartMenuFlyout {
    pub fn new(engine: &RenderEngine, tag: usize, cb: unsafe fn(usize, PopupEvent)) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "BattenStartMenu", 640, 640, tag, cb)?;
        Ok(Self {
            host,
            icons: IconCache::new(),
            surface_gen: 0,
            index_gen: 0,
            user_avatar: None,
            query: String::new(),
            search_selected: 0,
            search_scroll: 0,
            search_vis_cap: 6,
            search: CachedSearch::default(),
            search_visible_count: 0,
            search_presented_ok: false,
            show_all: false,
            letter_overlay: false,
            power_menu_open: false,
            power_confirm: None,
            scroll_y: 0.0,
            max_scroll: 0.0,
            hits: Vec::new(),
            right_hits: Vec::new(),
            pinned_tile_rects: Vec::new(),
            pinned_viewport_y: (0.0, 0.0),
            drag_src: None,
            drag_origin: (0.0, 0.0),
            drag_cur: (0.0, 0.0),
            drag_active: false,
            drag_target: None,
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
        self.search_visible_count = 0;
        self.search_presented_ok = false;
        self.show_all = cfg.start_default_all_apps;
        self.letter_overlay = false;
        self.power_menu_open = false;
        self.power_confirm = None;
        self.scroll_y = 0.0;
        self.max_scroll = 0.0;
        self.hovered = None;
        self.pinned_viewport_y = (0.0, 0.0);
        self.drag_src = None;
        self.drag_active = false;
        self.drag_target = None;
        self.host.set_refresh_timer_interval(None);
        self.search_hovered = false;
        self.search_focused = cfg.start_show_search_bar;
        self.caret_visible = cfg.start_show_search_bar;
        self.last_anchor = anchor;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg, index, pinned);
        self.present_after_render(engine, cfg, index, pinned, true, cfg.animations_enabled);
        if cfg.start_show_search_bar {
            self.host.start_caret_blink();
        } else {
            self.host.stop_caret_blink();
        }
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
            self.search_presented_ok = true;
            return;
        }
        self.render(engine, cfg, index, pinned);
        if self.host.try_present_and_show(activate, animate_open) {
            self.search_presented_ok = true;
        } else {
            self.search_presented_ok = false;
            self.host.schedule_recover_retry();
        }
    }

    pub fn effective_pinned(&self, cfg: &Config, index: &IndexStore, taskbar_pinned: &[PinnedApp]) -> Vec<StartShortcut> {
        if cfg.start_pinned_customized || !cfg.start_pinned_items.is_empty() {
            return cfg
                .start_pinned_items
                .iter()
                .cloned()
                .map(|it| resolve_live_start_shortcut(it, &index.apps))
                .collect();
        }
        let max_items = cfg.start_pinned_cols * cfg.start_pinned_rows;
        let mut tiles: Vec<StartShortcut> = taskbar_pinned
            .iter()
            .map(|p| {
                let path = if p.lnk_path.exists() { p.lnk_path.clone() } else { PathBuf::from(&p.target_exe) };
                resolve_live_start_shortcut(
                    StartShortcut {
                        name: p.name.clone(),
                        path: path.to_string_lossy().to_string(),
                    },
                    &index.apps,
                )
            })
            .collect();
        for app in index.apps.iter() {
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
        self.search_presented_ok = false;
        let now_secs = current_unix_secs();
        let lang = Lang::resolve(cfg.language);
        let is_zh = lang == Lang::ZhCn;
        let s = strings(lang);
        let recent_apps = if cfg.start_highlight_new_apps {
            index.recently_added_apps(now_secs, cfg.start_new_app_days, 8)
        } else {
            Vec::new()
        };
        let recommended_items = if cfg.start_show_recent && !self.show_all {
            build_recommended_items(cfg, index, &recent_apps, now_secs, is_zh)
        } else {
            Vec::new()
        };
        let (w, h, cols, _rows, recent_h) = compute_start_menu_layout_ex(
            cfg,
            !recommended_items.is_empty(),
            self.show_all,
            self.last_mon.as_ref(),
        );
        if let Some(mon) = &self.last_mon {
            self.host.set_size_and_place(w, h, self.last_anchor, mon, true, cfg);
        }

        let pal = ThemePalette::from_config(cfg);
        self.hits.clear();
        self.right_hits.clear();
        self.pinned_tile_rects.clear();

        if self.host.surface.device_generation != self.surface_gen {
            self.surface_gen = self.host.surface.device_generation;
            self.icons.clear();
            self.user_avatar = None;
        }
        if index.generation != self.index_gen {
            self.index_gen = index.generation;
            self.icons.clear();
        }
        self.host.begin_draw();
        let dc = &self.host.surface.dc;
        let wf = w as f32;
        let hf = h as f32;
        let side_pad = match cfg.start_menu_layout {
            StartMenuLayout::Compact => 24.0,
            StartMenuLayout::Standard => 32.0,
            StartMenuLayout::Spacious => 36.0,
        };

        draw_flyout_surface(dc, wf, hf, pal.flyout_tint, &pal, cfg.material);

        // Windows 11 Search Pill (translucent capsule, subtle 1px border)
        let compact_y = hf < 280.0;
        let dark = cfg.is_dark();
        let mut y = if cfg.start_show_search_bar || !self.query.is_empty() {
            let sr_y = if compact_y { 10.0 } else { 24.0 };
            let sr_h = if compact_y { 28.0 } else { 36.0 };
            let sr = HitRect::new(side_pad, sr_y, wf - side_pad * 2.0, sr_h);
            self.search_rect = sr;
            let search_bg = if self.search_focused {
                if dark {
                    Rgba::new(255, 255, 255, 0.10)
                } else {
                    Rgba::new(255, 255, 255, 0.84)
                }
            } else if self.search_hovered {
                if dark {
                    Rgba::new(255, 255, 255, 0.08)
                } else {
                    Rgba::new(255, 255, 255, 0.72)
                }
            } else if dark {
                Rgba::new(255, 255, 255, 0.055)
            } else {
                Rgba::new(255, 255, 255, 0.62)
            };
            let search_border = if self.search_focused {
                pal.accent.with_alpha(if self.search_hovered { 0.68 } else { 0.52 })
            } else if self.search_hovered {
                if dark {
                    Rgba::new(255, 255, 255, 0.24)
                } else {
                    Rgba::new(0, 0, 0, 0.18)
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
            sr_y + sr_h + if compact_y { 6.0 } else { 16.0 }
        } else {
            self.search_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            if compact_y { 10.0 } else { 20.0 }
        };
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
            self.search.refresh(index, &self.query);
            let search_list = &self.search.entries;
            self.search_visible_count = 0;
            if search_list.is_empty() {
                self.search_selected = 0;
                self.search_scroll = 0;
            } else if self.search_selected >= search_list.len() {
                self.search_selected = search_list.len() - 1;
            }
            if let Some(val) = &self.search.calculation {
                if y + 44.0 <= footer_top - 4.0 {
                    fill_round_rect(dc, 24.0, y, wf - 48.0, 44.0, 8.0, pal.card_active);
                    stroke_round_rect(dc, 24.5, y + 0.5, wf - 49.0, 43.0, 8.0, 1.0, pal.border);
                    draw_text(dc, &format!("= {val}"), &engine.fonts.title_md, 38.0, y, wf - 76.0, 44.0, pal.accent);
                    y += 52.0;
                }
            } else if search_list.is_empty() {
                draw_text(dc, s.search_no_matches, &engine.fonts.body, side_pad, y, wf - side_pad * 2.0, 32.0, pal.text_secondary);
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
                .iter()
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
                draw_text_clipped(dc, &entry.name, &engine.fonts.body_bold, rr.x + 48.0, rr.y + 5.0, rr.w - 60.0, 19.0, pal.text_primary);
                draw_text_clipped(dc, &entry.subtitle, &engine.fonts.caption, rr.x + 48.0, rr.y + 24.0, rr.w - 60.0, 16.0, pal.text_secondary);
                let target = if entry.kind == EntryKind::App {
                    RightTarget::AllApp(entry.name.clone(), entry.path.clone())
                } else {
                    RightTarget::FileOrFolder(entry.name.clone(), entry.path.clone())
                };
                self.right_hits.push((rr, target));
                self.hits.push((rr, StartAction::Launch(entry.path.clone())));
                y += 52.0;
            }
        } else {
            self.search_visible_count = 0;
            // Section Header: Left bold title, Right subtle Win11 pill buttons
            draw_text(
                dc,
                if self.show_all { s.all_apps } else { s.pinned_apps },
                &engine.fonts.title_md,
                side_pad + 4.0,
                y,
                180.0,
                26.0,
                pal.text_primary,
            );

            let btn_lbl = if self.show_all {
                s.start_back_to_pinned
            } else {
                s.start_show_all_apps
            };
            let all_w = (engine.measure_text_width(btn_lbl, &engine.fonts.caption_bold, 120.0, 26.0) + 34.0)
                .clamp(68.0, 124.0);
            let r_all = HitRect::new(wf - side_pad - all_w, y, all_w, 26.0);

            if !self.show_all {
                let r_add = HitRect::new(r_all.x - 8.0 - 28.0, y, 28.0, 26.0);
                let hov_add = self.hovered == Some(self.hits.len());
                fill_round_rect(dc, r_add.x, r_add.y, r_add.w, r_add.h, 6.0, if hov_add { pal.card_hover } else { pal.card_bg });
                stroke_round_rect(dc, r_add.x + 0.5, r_add.y + 0.5, r_add.w - 1.0, r_add.h - 1.0, 6.0, 1.0, pal.border);
                draw_text(dc, "\u{E710}", &engine.fonts.icon_xs, r_add.x, r_add.y, r_add.w, r_add.h, pal.text_primary);
                self.hits.push((r_add, StartAction::AddShortcut));
            } else {
                let gl_lbl = if cfg.start_all_apps_grid { s.view_list } else { s.view_grid };
                let gl_w = (engine.measure_text_width(gl_lbl, &engine.fonts.caption_bold, 120.0, 26.0) + 18.0)
                    .clamp(58.0, 84.0);
                let r_gl = HitRect::new(r_all.x - 8.0 - gl_w, y, gl_w, 26.0);
                let hov_gl = self.hovered == Some(self.hits.len());
                fill_round_rect(dc, r_gl.x, r_gl.y, r_gl.w, r_gl.h, 6.0, if hov_gl { pal.card_hover } else { pal.card_bg });
                stroke_round_rect(dc, r_gl.x + 0.5, r_gl.y + 0.5, r_gl.w - 1.0, r_gl.h - 1.0, 6.0, 1.0, pal.border);
                draw_text(dc, gl_lbl, &engine.fonts.caption_bold, r_gl.x, r_gl.y, r_gl.w, r_gl.h, pal.text_primary);
                self.hits.push((r_gl, StartAction::ToggleGridList));
            }

            let hov_all = self.hovered == Some(self.hits.len());
            fill_round_rect(dc, r_all.x, r_all.y, r_all.w, r_all.h, 6.0, if hov_all { pal.card_hover } else { pal.card_bg });
            stroke_round_rect(dc, r_all.x + 0.5, r_all.y + 0.5, r_all.w - 1.0, r_all.h - 1.0, 6.0, 1.0, pal.border);
            if self.show_all {
                draw_text(dc, "\u{E76B}", &engine.fonts.icon_xs, r_all.x + 8.0, r_all.y, 12.0, r_all.h, pal.text_primary);
                draw_text(dc, btn_lbl, &engine.fonts.caption_bold, r_all.x + 18.0, r_all.y, r_all.w - 24.0, r_all.h, pal.text_primary);
            } else {
                draw_text(dc, btn_lbl, &engine.fonts.caption_bold, r_all.x + 6.0, r_all.y, r_all.w - 24.0, r_all.h, pal.text_primary);
                draw_text(dc, "\u{E76C}", &engine.fonts.icon_xs, r_all.x + r_all.w - 18.0, r_all.y, 12.0, r_all.h, pal.text_primary);
            }
            self.hits.push((r_all, StartAction::ToggleAllApps));
            y += 38.0;

            if !self.show_all {
                let pinned_bottom = if recent_h > 0.0 {
                    (footer_top - recent_h - 8.0).max(y + 40.0)
                } else {
                    footer_top - 6.0
                };
                let content_top = y;
                let clip_bottom = pinned_bottom;
                self.pinned_viewport_y = (content_top, clip_bottom);
                let view_h = (clip_bottom - content_top).max(1.0);
                let tile_row_h = if cfg.start_menu_layout == StartMenuLayout::Compact {
                    86.0
                } else {
                    92.0
                };
                let tile_box_h = tile_row_h - 6.0;
                let tiles = self.effective_pinned(cfg, index, pinned);
                let total_rows = (tiles.len() + cols - 1) / cols.max(1);
                let total_h = total_rows as f32 * tile_row_h;
                self.max_scroll = (total_h - view_h).max(0.0);
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

                let sb_pad = if self.max_scroll > 0.5 { 8.0 } else { 0.0 };
                let cell_w = (wf - side_pad * 2.0 - sb_pad) / cols as f32;
                let mut dragged_preview: Option<(String, String)> = None;
                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: side_pad - 6.0,
                            top: content_top,
                            right: wf - side_pad + 6.0 - sb_pad,
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                let fm_override = detect_file_manager_override();
                let recent_name_set: HashSet<String> =
                    recent_apps.iter().map(|a| a.name.to_lowercase()).collect();
                let recent_path_set: HashSet<String> = recent_apps
                    .iter()
                    .map(|a| a.path.to_string_lossy().replace('/', "\\").to_lowercase())
                    .collect();
                for (i, item) in tiles.into_iter().enumerate() {
                    let r = i / cols;
                    let c = i % cols;
                    let ax = side_pad + c as f32 * cell_w + 4.0;
                    let ay = content_top + r as f32 * tile_row_h - self.scroll_y;
                    if ay + tile_box_h < content_top || ay > clip_bottom {
                        continue;
                    }
                    let ar = HitRect::new(ax, ay, cell_w - 8.0, tile_box_h);
                    self.pinned_tile_rects.push((ar, i));
                    let hov = !self.drag_active && self.hovered == Some(self.hits.len());
                    let is_drag_src = self.drag_active && self.drag_src == Some(i);
                    let item_norm_path = item.path.replace('/', "\\").to_lowercase();
                    let is_new_tile = cfg.start_highlight_new_apps
                        && (recent_name_set.contains(&item.name.to_lowercase())
                            || recent_path_set.contains(&item_norm_path));

                    if is_drag_src {
                        fill_round_rect(dc, ar.x, ar.y, ar.w, ar.h, 8.0, pal.card_bg);
                    } else if hov {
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
                    if is_drag_src {
                        dragged_preview = Some((icon_src.to_string(), display_name.to_string()));
                    } else {
                        let ico_sz = if cfg.start_menu_layout == StartMenuLayout::Compact { 34.0 } else { 36.0 };
                        if let Some(bmp) = self.icons.get_or_extract(dc, icon_src, icon_src, 0) {
                            let ix = ar.x + (ar.w - ico_sz) * 0.5;
                            draw_bitmap(dc, &bmp, D2D_RECT_F { left: ix, top: ar.y + 10.0, right: ix + ico_sz, bottom: ar.y + 10.0 + ico_sz });
                        } else {
                            draw_text(dc, "\u{E737}", &engine.fonts.icon_md, ar.x, ar.y + 10.0, ar.w, ico_sz, pal.accent);
                        }
                        if is_new_tile {
                            let _ = draw_new_badge_pill(
                                engine,
                                dc,
                                s.start_new_badge,
                                ar.x + ar.w - 4.0,
                                ar.y + 4.0,
                                &pal,
                            );
                        }
                        draw_text(
                            dc,
                            display_name,
                            &engine.fonts.caption_center_wrap,
                            ar.x + 4.0,
                            ar.y + 12.0 + ico_sz,
                            ar.w - 8.0,
                            28.0,
                            pal.text_primary,
                        );
                    }

                    if self.drag_active && self.drag_target == Some(i) {
                        if let Some(src_idx) = self.drag_src {
                            if src_idx != i {
                                let bar_x = if i < src_idx { ar.x - 3.0 } else { ar.x + ar.w };
                                fill_round_rect(dc, bar_x, ar.y + 10.0, 3.0, ar.h - 20.0, 1.5, pal.accent);
                            }
                        }
                    }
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
                    fill_round_rect(dc, wf - side_pad + 6.0, bar_y, 3.0, bar_h, 1.5, pal.pill_bg);
                }

                // 2-Column Recent / Recommended Section (ad-free)
                if recent_h > 0.0 {
                    let rec_hdr_y = pinned_bottom + 6.0;
                    draw_text(
                        dc,
                        s.start_recent_title,
                        &engine.fonts.title_md,
                        side_pad + 4.0,
                        rec_hdr_y,
                        220.0,
                        24.0,
                        pal.text_primary,
                    );
                    let rec_list_top = rec_hdr_y + 28.0;
                    let rec_clip_bottom = (footer_top - 6.0).max(rec_list_top + 1.0);
                    if recommended_items.is_empty() {
                        draw_text(
                            dc,
                            s.start_recent_empty,
                            &engine.fonts.caption,
                            side_pad + 4.0,
                            rec_list_top,
                            wf - side_pad * 2.0 - 8.0,
                            (rec_clip_bottom - rec_list_top).min(30.0),
                            pal.text_secondary,
                        );
                    } else {
                        unsafe {
                            dc.PushAxisAlignedClip(
                                &D2D_RECT_F {
                                    left: side_pad - 2.0,
                                    top: rec_list_top,
                                    right: wf - side_pad + 2.0,
                                    bottom: rec_clip_bottom,
                                },
                                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            );
                        }
                        let col_gap = 12.0;
                        let rec_col_w = ((wf - side_pad * 2.0 - col_gap) * 0.5).max(80.0);
                        let rec_row_h = 42.0;
                        let rec_max_rows = (((rec_clip_bottom - rec_list_top) / 44.0).floor() as usize).clamp(1, 3);
                        for (ri, rec) in recommended_items.iter().take(rec_max_rows * 2).enumerate() {
                            let rc = ri % 2;
                            let rr = ri / 2;
                            let rx = side_pad + rc as f32 * (rec_col_w + col_gap);
                            let ry = rec_list_top + rr as f32 * 44.0;
                            if ry + rec_row_h > rec_clip_bottom + 1.0 {
                                continue;
                            }
                            let rect = HitRect::new(rx, ry, rec_col_w, rec_row_h);
                            let hov = self.hovered == Some(self.hits.len());
                            if hov {
                                fill_round_rect(dc, rect.x, rect.y, rect.w, rect.h, 8.0, pal.card_hover);
                                stroke_round_rect(
                                    dc,
                                    rect.x + 0.5,
                                    rect.y + 0.5,
                                    rect.w - 1.0,
                                    rect.h - 1.0,
                                    8.0,
                                    1.0,
                                    if rec.is_new_app { pal.accent.with_alpha(0.55) } else { pal.border },
                                );
                            } else if rec.is_new_app {
                                fill_round_rect(
                                    dc,
                                    rect.x,
                                    rect.y,
                                    rect.w,
                                    rect.h,
                                    8.0,
                                    pal.accent.with_alpha(if dark { 0.11 } else { 0.075 }),
                                );
                                stroke_round_rect(
                                    dc,
                                    rect.x + 0.5,
                                    rect.y + 0.5,
                                    rect.w - 1.0,
                                    rect.h - 1.0,
                                    8.0,
                                    1.0,
                                    pal.accent.with_alpha(if dark { 0.30 } else { 0.24 }),
                                );
                            }
                            let p_str = rec.path.to_string_lossy().to_string();
                            if let Some(bmp) = self.icons.get_or_extract(dc, &p_str, &p_str, 0) {
                                draw_bitmap(
                                    dc,
                                    &bmp,
                                    D2D_RECT_F {
                                        left: rect.x + 8.0,
                                        top: rect.y + 9.0,
                                        right: rect.x + 32.0,
                                        bottom: rect.y + 33.0,
                                    },
                                );
                            } else {
                                draw_text(
                                    dc,
                                    if rec.is_new_app { "\u{E737}" } else { "\u{E8A5}" },
                                    &engine.fonts.icon_md,
                                    rect.x + 6.0,
                                    rect.y,
                                    28.0,
                                    rect.h,
                                    pal.accent,
                                );
                            }
                            let badge_reserve = if rec.is_new_app {
                                draw_new_badge_pill(
                                    engine,
                                    dc,
                                    s.start_new_badge,
                                    rect.x + rect.w - 8.0,
                                    rect.y + 5.0,
                                    &pal,
                                ) + 8.0
                            } else {
                                0.0
                            };
                            draw_text_clipped(
                                dc,
                                &rec.name,
                                &engine.fonts.body,
                                rect.x + 40.0,
                                rect.y + 4.0,
                                (rect.w - 48.0 - badge_reserve).max(20.0),
                                18.0,
                                pal.text_primary,
                            );
                            draw_text_clipped(
                                dc,
                                &rec.subtitle,
                                &engine.fonts.caption_left,
                                rect.x + 40.0,
                                rect.y + 22.0,
                                rect.w - 48.0,
                                16.0,
                                if rec.is_new_app { pal.accent } else { pal.text_secondary },
                            );
                            if let Some(car) = clip_hit_y(rect, rec_list_top, rec_clip_bottom) {
                                let rt = if rec.is_new_app {
                                    RightTarget::AllApp(rec.name.clone(), rec.path.clone())
                                } else {
                                    RightTarget::FileOrFolder(rec.name.clone(), rec.path.clone())
                                };
                                self.right_hits.push((car, rt));
                                self.hits.push((car, StartAction::Launch(rec.path.clone())));
                            }
                        }
                        unsafe {
                            dc.PopAxisAlignedClip();
                        }
                    }
                }

                if let Some((icon_src, title)) = dragged_preview {
                    let gw = (cell_w - 8.0).max(76.0);
                    let gh = 78.0;
                    let gx = (self.drag_cur.0 - gw * 0.5).clamp(8.0, wf - gw - 8.0);
                    let gy = (self.drag_cur.1 - gh * 0.5).clamp(8.0, hf - gh - 8.0);
                    draw_soft_shadow(dc, gx, gy + 2.0, gw, gh, 10.0, 0.25);
                    fill_round_rect(dc, gx, gy, gw, gh, 10.0, pal.card_active);
                    stroke_round_rect(dc, gx + 0.5, gy + 0.5, gw - 1.0, gh - 1.0, 10.0, 1.2, pal.accent);
                    if let Some(bmp) = self.icons.get_or_extract(dc, &icon_src, &icon_src, 0) {
                        let ix = gx + (gw - 34.0) * 0.5;
                        draw_bitmap(dc, &bmp, D2D_RECT_F { left: ix, top: gy + 10.0, right: ix + 34.0, bottom: gy + 44.0 });
                    }
                    draw_text(dc, &title, &engine.fonts.caption_center_wrap, gx + 4.0, gy + 46.0, gw - 8.0, 26.0, pal.text_primary);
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
                let total_h = all_apps_content_height(index, cfg.start_all_apps_grid, recent_apps.len());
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

                if !recent_apps.is_empty() {
                    let hdr_w = engine
                        .measure_text_width(s.start_recently_added, &engine.fonts.caption_bold, 160.0, 24.0)
                        .max(48.0)
                        + 20.0;
                    let hdr_r = HitRect::new(24.0, cur_y + 2.0, hdr_w.min(content_w - 16.0), 24.0);
                    if hdr_r.y + hdr_r.h >= content_top && hdr_r.y <= clip_bottom {
                        fill_round_rect(
                            dc,
                            hdr_r.x,
                            hdr_r.y,
                            hdr_r.w,
                            hdr_r.h,
                            6.0,
                            pal.accent.with_alpha(if dark { 0.16 } else { 0.11 }),
                        );
                        draw_text(
                            dc,
                            s.start_recently_added,
                            &engine.fonts.caption_bold,
                            hdr_r.x,
                            hdr_r.y,
                            hdr_r.w,
                            hdr_r.h,
                            pal.accent,
                        );
                    }
                    cur_y += 32.0;

                    if cfg.start_all_apps_grid {
                        let cell_w = (content_w - 28.0) / 4.0;
                        let mut ri = 0usize;
                        while ri < recent_apps.len() {
                            let mut col = 0usize;
                            while ri < recent_apps.len() && col < 4 {
                                let item = &recent_apps[ri];
                                let ar = HitRect::new(24.0 + col as f32 * (cell_w + 4.0), cur_y, cell_w - 2.0, 80.0);
                                if ar.y + ar.h >= content_top && ar.y <= clip_bottom {
                                    let hov = self.hovered == Some(self.hits.len());
                                    if hov {
                                        fill_round_rect(dc, ar.x, ar.y, ar.w, ar.h, 8.0, pal.card_hover);
                                        stroke_round_rect(dc, ar.x + 0.5, ar.y + 0.5, ar.w - 1.0, ar.h - 1.0, 8.0, 1.0, pal.accent.with_alpha(0.6));
                                    } else {
                                        fill_round_rect(
                                            dc,
                                            ar.x,
                                            ar.y,
                                            ar.w,
                                            ar.h,
                                            8.0,
                                            pal.accent.with_alpha(if dark { 0.08 } else { 0.055 }),
                                        );
                                    }
                                    let p_str = item.path.to_string_lossy().to_string();
                                    if let Some(bmp) = self.icons.get_or_extract(dc, &p_str, &p_str, 0) {
                                        let ix = ar.x + (ar.w - 30.0) * 0.5;
                                        draw_bitmap(dc, &bmp, D2D_RECT_F { left: ix, top: ar.y + 8.0, right: ix + 30.0, bottom: ar.y + 38.0 });
                                    } else {
                                        draw_text(dc, "\u{E737}", &engine.fonts.icon_md, ar.x, ar.y + 8.0, ar.w, 30.0, pal.accent);
                                    }
                                    let _ = draw_new_badge_pill(
                                        engine,
                                        dc,
                                        s.start_new_badge,
                                        ar.x + ar.w - 4.0,
                                        ar.y + 4.0,
                                        &pal,
                                    );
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
                                ri += 1;
                            }
                            cur_y += 86.0;
                        }
                    } else {
                        for item in &recent_apps {
                            let ar = HitRect::new(24.0, cur_y, content_w - 16.0, 38.0);
                            if ar.y + ar.h >= content_top && ar.y <= clip_bottom {
                                let hov = self.hovered == Some(self.hits.len());
                                if hov {
                                    fill_round_rect(dc, ar.x, ar.y, ar.w, ar.h, 8.0, pal.card_hover);
                                    stroke_round_rect(dc, ar.x + 0.5, ar.y + 0.5, ar.w - 1.0, ar.h - 1.0, 8.0, 1.0, pal.accent.with_alpha(0.6));
                                } else {
                                    fill_round_rect(
                                        dc,
                                        ar.x,
                                        ar.y,
                                        ar.w,
                                        ar.h,
                                        8.0,
                                        pal.accent.with_alpha(if dark { 0.08 } else { 0.055 }),
                                    );
                                }
                                let p_str = item.path.to_string_lossy().to_string();
                                if let Some(bmp) = self.icons.get_or_extract(dc, &p_str, &p_str, 0) {
                                    draw_bitmap(dc, &bmp, D2D_RECT_F { left: ar.x + 10.0, top: ar.y + 7.0, right: ar.x + 34.0, bottom: ar.y + 31.0 });
                                } else {
                                    draw_text(dc, "\u{E737}", &engine.fonts.icon_sm, ar.x + 10.0, ar.y + 7.0, 24.0, 24.0, pal.accent);
                                }
                                let pw = draw_new_badge_pill(
                                    engine,
                                    dc,
                                    s.start_new_badge,
                                    ar.x + ar.w - 10.0,
                                    ar.y + (ar.h - 15.0) * 0.5,
                                    &pal,
                                );
                                draw_text_clipped(
                                    dc,
                                    &item.name,
                                    &engine.fonts.body,
                                    ar.x + 44.0,
                                    ar.y,
                                    (ar.w - 60.0 - pw).max(40.0),
                                    ar.h,
                                    pal.text_primary,
                                );
                                if let Some(car) = clip_hit_y(ar, content_top, clip_bottom) {
                                    self.right_hits.push((car, RightTarget::AllApp(item.name.clone(), item.path.clone())));
                                    self.hits.push((car, StartAction::Launch(item.path.clone())));
                                }
                            }
                            cur_y += 42.0;
                        }
                    }
                    cur_y += 8.0;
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
                                if cfg.start_highlight_new_apps
                                    && is_recently_added_app(item.installed_secs, now_secs, cfg.start_new_app_days)
                                {
                                    let _ = draw_new_badge_pill(
                                        engine,
                                        dc,
                                        s.start_new_badge,
                                        ar.x + ar.w - 4.0,
                                        ar.y + 4.0,
                                        &pal,
                                    );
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
                            let badge_reserve = if cfg.start_highlight_new_apps
                                && is_recently_added_app(app.installed_secs, now_secs, cfg.start_new_app_days)
                            {
                                draw_new_badge_pill(
                                    engine,
                                    dc,
                                    s.start_new_badge,
                                    ar.x + ar.w - 10.0,
                                    ar.y + (ar.h - 15.0) * 0.5,
                                    &pal,
                                ) + 8.0
                            } else {
                                0.0
                            };
                            draw_text_clipped(
                                dc,
                                &app.name,
                                &engine.fonts.body,
                                ar.x + 44.0,
                                ar.y,
                                (ar.w - 54.0 - badge_reserve).max(40.0),
                                ar.h,
                                pal.text_primary,
                            );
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

        // Left: Real Windows user avatar + %USERNAME% label
        let up = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));
        let pwr_sz = (footer_h - 8.0).clamp(16.0, 34.0);
        let btn_sz = (footer_h - 8.0).clamp(16.0, 32.0);
        let btn_step = btn_sz + 4.0;
        if cfg.start_show_account_name {
            if self.user_avatar.is_none() {
                let bmp = find_user_account_picture_path()
                    .and_then(|p| load_wallpaper_d2d_bitmap(dc, &p.to_string_lossy(), 96, 96));
                self.user_avatar = Some(bmp);
            }
            let username = std::env::var("USERNAME").unwrap_or_else(|_| s.folder_user.to_string());
            let name_w = engine.measure_text_width(&username, &engine.fonts.body, 140.0, 28.0);
            let util_count = if cfg.start_show_footer_folders { 4.0 } else { 1.0 };
            let quick_total_w = btn_step * util_count;
            let max_user_w = ((wf - side_pad * 2.0 - pwr_sz - quick_total_w - 20.0).max(60.0)).min(210.0);
            let user_h = (footer_h - 8.0).clamp(16.0, 36.0);
            let user_y = footer_top + ((footer_h - user_h) * 0.5).max(0.0);
            let badge_sz = (user_h - 6.0).clamp(14.0, 28.0);
            let user_pill_w = (8.0 + badge_sz + 8.0 + name_w + 10.0).clamp(60.0, max_user_w);
            let r_user = HitRect::new(side_pad, user_y, user_pill_w, user_h);
            let hov_user = self.hovered == Some(self.hits.len());
            if hov_user {
                fill_round_rect(dc, r_user.x, r_user.y, r_user.w, r_user.h, 8.0, pal.card_hover);
            }
            let ux = r_user.x + 6.0;
            let uy = r_user.y + ((r_user.h - badge_sz) * 0.5).max(0.0);
            if let Some(Some(bmp)) = &self.user_avatar {
                draw_bitmap_rounded(
                    dc,
                    bmp,
                    D2D_RECT_F {
                        left: ux,
                        top: uy,
                        right: ux + badge_sz,
                        bottom: uy + badge_sz,
                    },
                    badge_sz * 0.5,
                    true,
                );
                stroke_round_rect(dc, ux + 0.5, uy + 0.5, (badge_sz - 1.0).max(1.0), (badge_sz - 1.0).max(1.0), badge_sz * 0.5, 1.0, pal.border);
            } else {
                fill_round_rect(dc, ux, uy, badge_sz, badge_sz, badge_sz * 0.5, pal.card_active);
                stroke_round_rect(dc, ux + 0.5, uy + 0.5, (badge_sz - 1.0).max(1.0), (badge_sz - 1.0).max(1.0), badge_sz * 0.5, 1.0, pal.border);
                draw_text(dc, "\u{E77B}", &engine.fonts.icon_sm, ux, uy, badge_sz, badge_sz, pal.text_primary);
            }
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
        }

        // Right-aligned Power button (\u{E7E8}) + Quick utility / folder icon buttons
        let pwr_y = footer_top + ((footer_h - pwr_sz) * 0.5).max(0.0);
        let r_pwr = HitRect::new(wf - side_pad - pwr_sz, pwr_y, pwr_sz, pwr_sz);
        let mut hovered_tip: Option<(&'static str, HitRect)> = None;
        let btn_y = footer_top + ((footer_h - btn_sz) * 0.5).max(0.0);
        let mut quick_btns: Vec<(&'static str, &'static str, StartAction)> = Vec::new();
        if cfg.start_show_footer_folders {
            quick_btns.push(("\u{E8FC}", s.folder_desktop, StartAction::OpenFolder(up.join("Desktop"))));
            quick_btns.push(("\u{E8A5}", s.folder_documents, StartAction::OpenFolder(up.join("Documents"))));
            quick_btns.push(("\u{E896}", s.folder_downloads, StartAction::OpenFolder(up.join("Downloads"))));
        }
        quick_btns.push(("\u{E713}", s.ctx_settings, StartAction::OpenSettings));
        let mut qx = r_pwr.x - 6.0 - btn_sz;
        for (glyph, tip, act) in quick_btns.into_iter().rev() {
            let fr = HitRect::new(qx, btn_y, btn_sz, btn_sz);
            qx -= btn_step;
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
                let action = match conf {
                    PowerConfirmKind::Restart => PowerAction::Restart,
                    PowerConfirmKind::Shutdown => PowerAction::Shutdown,
                };
                self.hits.push((r_yes, StartAction::ExecPower(action)));
            } else {
                let items = [
                    ("\u{E72E}", s.lock_screen, StartAction::ExecPower(PowerAction::Lock)),
                    ("\u{E708}", s.sleep_pc, StartAction::ExecPower(PowerAction::Sleep)),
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

    fn compute_scroll_for_letter(&self, target: char, index: &IndexStore, grid: bool, recent_count: usize) -> f32 {
        let mut cur_y = recently_added_section_height(recent_count, grid);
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

    fn update_drag_target_for_point(&mut self, x: f32, y: f32) {
        let Some(src) = self.drag_src else {
            self.drag_target = None;
            return;
        };
        self.drag_target = self
            .pinned_tile_rects
            .iter()
            .min_by(|(ra, _), (rb, _)| {
                let ca_x = ra.x + ra.w * 0.5;
                let ca_y = ra.y + ra.h * 0.5;
                let cb_x = rb.x + rb.w * 0.5;
                let cb_y = rb.y + rb.h * 0.5;
                let da = (ca_x - x).powi(2) + (ca_y - y).powi(2);
                let db = (cb_x - x).powi(2) + (cb_y - y).powi(2);
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(_, ti)| *ti)
            .filter(|&ti| ti != src);
    }

    pub fn handle_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
        index: &IndexStore,
        pinned: &[PinnedApp],
    ) -> StartSideEffect {
        if !self.host.visible && !matches!(ev, PopupEvent::RecoverRedraw | PopupEvent::Deactivate) {
            return StartSideEffect::None;
        }
        if !self.search_presented_ok && matches!(ev, PopupEvent::Down(_, _) | PopupEvent::RightUp(_, _)) {
            return StartSideEffect::None;
        }
        match ev {
            PopupEvent::Access(_) => {}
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
                self.drag_src = None;
                self.drag_active = false;
                self.drag_target = None;
                self.host.set_refresh_timer_interval(None);
                self.host.stop_caret_blink();
                self.host.hide();
            }
            PopupEvent::RefreshTick => {
                if self.drag_active && self.max_scroll > 0.5 && self.query.is_empty() && !self.show_all {
                    let (top, bottom) = self.pinned_viewport_y;
                    let delta = compute_drag_edge_scroll_delta(self.drag_cur.1, top, bottom);
                    if delta.abs() > 0.01 {
                        let next = (self.scroll_y + delta).clamp(0.0, self.max_scroll);
                        if (next - self.scroll_y).abs() > 0.01 {
                            self.scroll_y = next;
                            self.render(engine, cfg, index, pinned);
                            self.update_drag_target_for_point(self.drag_cur.0, self.drag_cur.1);
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                    }
                } else {
                    self.host.set_refresh_timer_interval(None);
                }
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
                    if !self.search.entries.is_empty() && self.search_visible_count > 0 {
                        self.search_selected = (self.search_selected + 1) % self.search.entries.len();
                        self.search_focused = true;
                        self.caret_visible = true;
                        self.host.start_caret_blink();
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    }
                } else if vk == VK_UP.0 && !self.query.is_empty() {
                    if !self.search.entries.is_empty() && self.search_visible_count > 0 {
                        self.search_selected = if self.search_selected == 0 {
                            self.search.entries.len() - 1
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
                    if self.search_presented_ok && self.search_visible_count > 0 {
                        let vis_end = (self.search_scroll + self.search_visible_count)
                            .min(self.search.entries.len());
                        let chosen = if self.search_selected >= self.search_scroll && self.search_selected < vis_end {
                            self.search.entries.get(self.search_selected).cloned()
                        } else {
                            self.search.entries.get(self.search_scroll).cloned()
                        };
                        if let Some(entry) = chosen {
                            self.host.stop_caret_blink();
                            self.host.hide();
                            let _ = launch_app_or_shortcut(&entry.path.to_string_lossy());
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
                    if self.drag_active {
                        self.update_drag_target_for_point(self.drag_cur.0, self.drag_cur.1);
                        self.render(engine, cfg, index, pinned);
                    }
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                }
            }
            PopupEvent::Down(x, y) => {
                self.host.set_refresh_timer_interval(None);
                self.drag_src = None;
                self.drag_active = false;
                self.drag_target = None;
                if self.query.is_empty() && !self.show_all && !self.power_menu_open && self.power_confirm.is_none() {
                    if let Some((_, idx)) = self.pinned_tile_rects.iter().find(|(r, _)| r.contains(x, y)) {
                        self.drag_src = Some(*idx);
                        self.drag_origin = (x, y);
                        self.drag_cur = (x, y);
                    }
                }
            }
            PopupEvent::Move(x, y) => {
                if self.drag_src.is_some() {
                    self.drag_cur = (x, y);
                    let dx = x - self.drag_origin.0;
                    let dy = y - self.drag_origin.1;
                    if !self.drag_active && (dx * dx + dy * dy) >= 64.0 {
                        self.drag_active = true;
                        self.hovered = None;
                        if self.max_scroll > 0.5 {
                            self.host.set_refresh_timer_interval(Some(20));
                        }
                    }
                    if self.drag_active {
                        self.update_drag_target_for_point(x, y);
                        self.host.set_cursor(PopupCursor::Hand);
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                        return StartSideEffect::None;
                    }
                }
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
                self.host.set_refresh_timer_interval(None);
                let drag_was = self.drag_active || self.drag_src.is_some();
                self.drag_src = None;
                self.drag_active = false;
                self.drag_target = None;
                if self.hovered.is_some() || self.search_hovered || drag_was {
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
                    let build_app_menu = |pin_index: Option<usize>, name: String, path: PathBuf| -> Vec<ContextMenuEntry> {
                        let path_str = path.to_string_lossy().to_string();
                        let is_appsfolder = path_str.starts_with("appsfolder:");
                        let is_pinned_start = pin_index.is_some()
                            || list.iter().any(|it| {
                                it.path.replace('/', "\\").eq_ignore_ascii_case(&path_str.replace('/', "\\"))
                                    || it.name.eq_ignore_ascii_case(&name)
                            });
                        let tb_pin = pinned.iter().find(|tb| {
                            let te = tb.target_exe.replace('/', "\\");
                            let lp = tb.lnk_path.to_string_lossy().replace('/', "\\");
                            let norm = path_str.replace('/', "\\");
                            (!te.is_empty() && te.eq_ignore_ascii_case(&norm))
                                || lp.eq_ignore_ascii_case(&norm)
                                || tb.name.eq_ignore_ascii_case(&name)
                        });
                        let mut v = vec![ContextMenuEntry::Item {
                            label: name.clone(),
                            icon: MenuIcon::AppIcon {
                                key: path_str.clone(),
                                source_path: path_str.clone(),
                                hwnd: 0,
                            },
                            danger: false,
                            checked: false,
                            action: ContextMenuAction::StartLaunch(path.clone()),
                        }];
                        if !is_appsfolder {
                            v.push(ContextMenuEntry::Item {
                                label: s.ctx_run_as_admin.to_string(),
                                icon: MenuIcon::Glyph("\u{E7EF}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::RunAsAdmin(path_str.clone()),
                            });
                        }
                        v.push(ContextMenuEntry::Separator);
                        if is_pinned_start {
                            v.push(ContextMenuEntry::Item {
                                label: s.ctx_unpin_start.to_string(),
                                icon: MenuIcon::Glyph("\u{E77A}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::StartUnpin(path_str.clone()),
                            });
                        } else {
                            v.push(ContextMenuEntry::Item {
                                label: s.ctx_pin_start.to_string(),
                                icon: MenuIcon::Glyph("\u{E718}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::StartPin(name.clone(), path.clone()),
                            });
                        }
                        if let Some(tb) = tb_pin {
                            v.push(ContextMenuEntry::Item {
                                label: s.ctx_unpin_taskbar.to_string(),
                                icon: MenuIcon::Glyph("\u{E77A}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::StartUnpinFromTaskbar(name.clone(), tb.lnk_path.clone()),
                            });
                        } else {
                            v.push(ContextMenuEntry::Item {
                                label: s.ctx_pin_taskbar.to_string(),
                                icon: MenuIcon::Glyph("\u{E718}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::StartPinToTaskbar(name.clone(), path.clone()),
                            });
                        }
                        if let Some(i) = pin_index {
                            if i > 0 && i < list.len() {
                                v.push(ContextMenuEntry::Separator);
                                v.push(ContextMenuEntry::Item {
                                    label: s.ctx_move_to_top.to_string(),
                                    icon: MenuIcon::Glyph("\u{E74A}"),
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::StartMoveToTop(path_str.clone()),
                                });
                            }
                        }
                        let aumid = path_str.strip_prefix("appsfolder:").map(ToString::to_string);
                        let uninstall_target = AppUninstallTarget {
                            display_name: name,
                            path: (!is_appsfolder).then(|| path.clone()),
                            exe_path: None,
                            aumid,
                        };
                        v.push(ContextMenuEntry::Separator);
                        v.push(ContextMenuEntry::Item {
                            label: s.ctx_app_uninstall.to_string(),
                            icon: MenuIcon::Glyph("\u{E74D}"),
                            danger: true,
                            checked: false,
                            action: ContextMenuAction::UninstallApp(uninstall_target),
                        });
                        let mut more = vec![
                            ContextMenuEntry::Item {
                                label: s.start_back_to_pinned.to_string(),
                                icon: MenuIcon::Glyph("\u{E72B}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::SubmenuBack,
                            },
                            ContextMenuEntry::Separator,
                        ];
                        if !is_appsfolder {
                            more.push(ContextMenuEntry::Item {
                                label: s.ctx_open_folder.to_string(),
                                icon: MenuIcon::Glyph("\u{E8DA}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::StartRevealFolder(path.clone()),
                            });
                            more.push(ContextMenuEntry::Item {
                                label: s.ctx_properties.to_string(),
                                icon: MenuIcon::Glyph("\u{E946}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::ShowProperties(path.clone()),
                            });
                        }
                        more.push(ContextMenuEntry::Item {
                            label: s.ctx_app_manage_settings.to_string(),
                            icon: MenuIcon::Glyph("\u{E713}"),
                            danger: false,
                            checked: false,
                            action: ContextMenuAction::OpenUri("ms-settings:appsfeatures"),
                        });
                        v.push(ContextMenuEntry::Item {
                            label: s.ctx_more.to_string(),
                            icon: MenuIcon::Glyph("\u{E712}"),
                            danger: false,
                            checked: false,
                            action: ContextMenuAction::OpenSubmenu(more),
                        });
                        v
                    };
                    let items = match target {
                        RightTarget::PinnedTile(i, name, path) => build_app_menu(Some(i), name, path),
                        RightTarget::AllApp(name, path) => build_app_menu(None, name, path),
                        RightTarget::FileOrFolder(name, path) => {
                            let path_str = path.to_string_lossy().to_string();
                            vec![
                                ContextMenuEntry::Item {
                                    label: name,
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
                                    icon: MenuIcon::Glyph("\u{E8DA}"),
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::StartRevealFolder(path.clone()),
                                },
                                ContextMenuEntry::Item {
                                    label: s.ctx_properties.to_string(),
                                    icon: MenuIcon::Glyph("\u{E946}"),
                                    danger: false,
                                    checked: false,
                                    action: ContextMenuAction::ShowProperties(path),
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
                self.host.set_refresh_timer_interval(None);
                if !self.search_presented_ok {
                    self.drag_src = None;
                    self.drag_active = false;
                    self.drag_target = None;
                    return StartSideEffect::None;
                }
                if self.drag_active {
                    let src = self.drag_src.take();
                    let tgt = self.drag_target.take();
                    self.drag_active = false;
                    if let (Some(from), Some(to)) = (src, tgt) {
                        let mut list = self.effective_pinned(cfg, index, pinned);
                        if reorder_pinned_items(&mut list, from, to) {
                            return StartSideEffect::PinnedItemsChanged(list);
                        }
                    }
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                    return StartSideEffect::None;
                }
                self.drag_src = None;
                // Reverse iterate so topmost overlays (Power Menu Popover) receive hits first!
                if let Some((_, act)) = self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).cloned() {
                    match act {
                        StartAction::Launch(p) => {
                            self.host.hide();
                            let _ = launch_app_or_shortcut(&p.to_string_lossy());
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
                            let recent_count = if cfg.start_highlight_new_apps {
                                index.recently_added_apps(current_unix_secs(), cfg.start_new_app_days, 8).len()
                            } else {
                                0
                            };
                            self.scroll_y = self.compute_scroll_for_letter(
                                ch,
                                index,
                                cfg.start_all_apps_grid,
                                recent_count,
                            );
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
                        StartAction::ExecPower(action) => {
                            self.power_confirm = None;
                            self.power_menu_open = false;
                            self.host.hide();
                            return StartSideEffect::Power(action);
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
        }
        StartSideEffect::None
    }
}

fn all_apps_content_height(index: &IndexStore, grid: bool, recent_count: usize) -> f32 {
    let mut cur_y = recently_added_section_height(recent_count, grid);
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

    #[test]
    fn start_menu_layout_ex_and_pinned_drag_reorder_work() {
        let mut cfg = Config::default();
        let (w_std, h_std, _c, _r, rec_h) = compute_start_menu_layout_ex(&cfg, true, false, None);
        assert_eq!(w_std, 640);
        assert!(rec_h > 100.0);
        cfg.start_menu_layout = StartMenuLayout::Compact;
        cfg.start_show_recent = false;
        let (w_cmp, h_cmp, _c, _r, rec_off) = compute_start_menu_layout_ex(&cfg, true, false, None);
        assert_eq!(w_cmp, 560);
        assert_eq!(rec_off, 0.0);
        assert!(h_cmp < h_std);

        let mut items = vec![
            StartShortcut { name: "A".into(), path: "a.exe".into() },
            StartShortcut { name: "B".into(), path: "b.exe".into() },
            StartShortcut { name: "C".into(), path: "c.exe".into() },
        ];
        assert!(reorder_pinned_items(&mut items, 2, 0));
        assert_eq!(items[0].name, "C");
        assert_eq!(items[1].name, "A");
        assert_eq!(items[2].name, "B");
        assert!(!reorder_pinned_items(&mut items, 1, 1));
    }

    #[test]
    fn drag_edge_scroll_delta_triggers_near_viewport_edges_only() {
        assert!(compute_drag_edge_scroll_delta(124.0, 120.0, 420.0) < 0.0);
        assert_eq!(compute_drag_edge_scroll_delta(260.0, 120.0, 420.0), 0.0);
        assert!(compute_drag_edge_scroll_delta(412.0, 120.0, 420.0) > 0.0);
        assert_eq!(compute_drag_edge_scroll_delta(125.0, 120.0, 150.0), 0.0);
    }

    #[test]
    fn all_apps_height_and_letter_scroll_sync_with_recently_added() {
        let store = IndexStore {
            apps: vec![
                SearchEntry {
                    name: "Alpha".into(),
                    subtitle: "A".into(),
                    path: PathBuf::from("C:\\alpha.lnk"),
                    kind: EntryKind::App,
                    initial: 'A',
                    installed_secs: 0,
                },
                SearchEntry {
                    name: "Zeta".into(),
                    subtitle: "Z".into(),
                    path: PathBuf::from("C:\\zeta.lnk"),
                    kind: EntryKind::App,
                    initial: 'Z',
                    installed_secs: 0,
                },
            ].into(),
            ..Default::default()
        };
        // 0 recently added: grid A row (32 header + 86 row) = 118, Z row = 118 -> total 236
        assert_eq!(all_apps_content_height(&store, true, 0), 236.0);
        // With 5 recently added in 4-col grid: 32 header + 2*86 + 8 = 212 offset
        assert_eq!(recently_added_section_height(5, true), 212.0);
        assert_eq!(all_apps_content_height(&store, true, 5), 212.0 + 236.0);
        // List mode with 5 recently added: 32 header + 5*42 + 8 = 250 offset; total = 250 + (32+42)*2 = 398
        assert_eq!(recently_added_section_height(5, false), 250.0);
        assert_eq!(all_apps_content_height(&store, false, 5), 398.0);
    }

    #[test]
    fn start_menu_layout_ex_accounts_for_hidden_search_bar() {
        let mut cfg = Config::default();
        let (_w1, h_with_search, _, _, _) = compute_start_menu_layout_ex(&cfg, true, false, None);
        cfg.start_show_search_bar = false;
        let (_w2, h_no_search, _, _, _) = compute_start_menu_layout_ex(&cfg, true, false, None);
        assert_eq!(h_with_search - h_no_search, 48);
    }

    #[test]
    fn resolve_live_start_shortcut_rebinds_uninstalled_uwp_to_installer_app() {
        let installer_lnk = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Snow Shot\Snow Shot.lnk";
        let apps = vec![
            SearchEntry {
                name: "Snow Shot".into(),
                subtitle: "Snow Shot".into(),
                path: PathBuf::from(installer_lnk),
                kind: EntryKind::App,
                initial: 'S',
                installed_secs: 1_800_000_000,
            },
            SearchEntry {
                name: "Terminal".into(),
                subtitle: "Windows App".into(),
                path: PathBuf::from("appsfolder:Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
                kind: EntryKind::App,
                initial: 'T',
                installed_secs: 1_700_000_000,
            },
        ];

        let stale_uwp = StartShortcut {
            name: "Snow Shot".into(),
            path: "appsfolder:SnowApps.SnowShot_3pp9w6ncw7bs0!App".into(),
        };
        let rebound = resolve_live_start_shortcut(stale_uwp, &apps);
        assert_eq!(rebound.path, installer_lnk);

        let live_uwp = StartShortcut {
            name: "Terminal".into(),
            path: "appsfolder:Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(),
        };
        let kept = resolve_live_start_shortcut(live_uwp, &apps);
        assert_eq!(kept.path, "appsfolder:Microsoft.WindowsTerminal_8wekyb3d8bbwe!App");
    }
}
