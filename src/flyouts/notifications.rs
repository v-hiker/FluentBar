use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};
use windows::Win32::Graphics::DirectWrite::{IDWriteFactory, IDWriteTextFormat, DWRITE_TEXT_METRICS};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::config::Config;
use crate::flyouts::context_menu::{
    ContextMenuAction, ContextMenuEntry, ContextMenuRequest, MenuIcon,
};
use crate::flyouts::{PopupCursor, PopupEvent, PopupHost};
use crate::i18n::{strings, Lang};
use crate::native::{copy_text_to_clipboard, shell_open, MonitorDesc};
use crate::render::{
    draw_bitmap, draw_bitmap_rounded, draw_dnd_bell_zz, draw_flyout_surface, draw_text,
    draw_text_clipped, draw_tooltip_bubble, draw_win11_search_icon, fill_round_rect,
    load_wallpaper_d2d_bitmap, stroke_round_rect, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::services::indexer::IndexStore;
use crate::services::notifications::{
    format_filetime_label, format_history_timestamp, notification_matches_query,
};
use crate::services::{NotificationItem, ServiceHub, SystemState};
use crate::taskbar::IconCache;

pub enum NotifAction {
    None,
    ToggleDnd,
    ActivateApp {
        item: NotificationItem,
        from_history: bool,
    },
    ShowContextMenu(ContextMenuRequest),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NotifTab {
    Unread,
    History,
}

#[derive(Clone)]
enum NotifHitAct {
    Dnd,
    ClearAll,
    ClearHistory,
    OpenSystemSettings,
    SwitchTab(NotifTab),
    SearchBox,
    ClearSearch,
    AppMenu(String, String),
    DismissGroup(String),
    DismissItem(i64),
    DeleteHistoryItem(i64),
    CopyItem(i64, String),
    TogglePin(i64),
    ToggleExpand(String),
}

pub struct NotificationFlyout {
    pub host: PopupHost,
    icons: IconCache,
    notif_images: HashMap<String, Option<(ID2D1Bitmap, f32, f32)>>,
    surface_gen: u64,
    expanded_apps: HashSet<String>,
    collapsed_apps: HashSet<String>,
    tab: NotifTab,
    search_query: String,
    search_focused: bool,
    search_hovered: bool,
    search_rect: HitRect,
    caret_on: bool,
    copied_feedback: Option<(i64, Instant)>,
    scroll_y: f32,
    content_h: f32,
    last_view_h: f32,
    hits: Vec<(HitRect, NotifHitAct)>,
    card_rects: Vec<(HitRect, NotificationItem, bool)>,
    group_hdr_rects: Vec<(HitRect, String, String)>,
    hovered: Option<usize>,
    hovered_card: Option<i64>,
    last_anchor: POINT,
    last_mon: Option<MonitorDesc>,
}

impl NotificationFlyout {
    pub fn new(engine: &RenderEngine, tag: usize, cb: unsafe fn(usize, PopupEvent)) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "BattenNotif", 396, 520, tag, cb)?;
        Ok(Self {
            host,
            icons: IconCache::new(),
            notif_images: HashMap::new(),
            surface_gen: 0,
            expanded_apps: HashSet::new(),
            collapsed_apps: HashSet::new(),
            tab: NotifTab::Unread,
            search_query: String::new(),
            search_focused: false,
            search_hovered: false,
            search_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
            caret_on: false,
            copied_feedback: None,
            scroll_y: 0.0,
            content_h: 0.0,
            last_view_h: 410.0,
            hits: Vec::new(),
            card_rects: Vec::new(),
            group_hdr_rects: Vec::new(),
            hovered: None,
            hovered_card: None,
            last_anchor: POINT { x: 0, y: 0 },
            last_mon: None,
        })
    }

    pub fn prune_images_on_hide(&mut self) {
        if self.notif_images.len() > 16 {
            self.notif_images.clear();
        }
    }

    pub fn show(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        index: &IndexStore,
        anchor: POINT,
        mon: &MonitorDesc,
    ) {
        self.host.begin_show_round();
        self.last_anchor = anchor;
        self.last_mon = Some(mon.clone());
        self.tab = NotifTab::Unread;
        self.search_query.clear();
        self.search_focused = false;
        self.search_hovered = false;
        self.caret_on = false;
        self.host.stop_caret_blink();
        self.scroll_y = 0.0;
        self.hovered = None;
        self.hovered_card = None;
        self.render(engine, cfg, sys, index);
        if !self.host.try_present_and_show(true, cfg.animations_enabled) {
            self.render(engine, cfg, sys, index);
            if !self.host.try_present_and_show(true, cfg.animations_enabled) {
                self.host.schedule_recover_retry();
            }
        }
    }

    pub fn redraw_if_visible(&mut self, engine: &RenderEngine, cfg: &Config, sys: &SystemState, index: &IndexStore) {
        if self.host.visible {
            self.render(engine, cfg, sys, index);
            if !self.host.try_present_and_show(false, false) {
                self.render(engine, cfg, sys, index);
                if !self.host.try_present_and_show(false, false) {
                    self.host.schedule_recover_retry();
                }
            }
        }
    }

    pub fn self_test_render_simulated(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        mon: &MonitorDesc,
    ) -> bool {
        let wa = mon.work_area();
        self.last_mon = Some(mon.clone());
        self.last_anchor = POINT {
            x: wa.right - 12,
            y: wa.bottom - 56,
        };
        self.tab = NotifTab::Unread;
        self.search_query.clear();
        self.search_focused = false;
        self.scroll_y = 0.0;
        self.render(engine, cfg, sys, &IndexStore::default());
        let has_sim = self
            .card_rects
            .iter()
            .any(|(_, item, _)| item.id == 9001 && item.raw_app_id == "Batten.SelfTest");
        let ok = has_sim && self.host.surface.present_clean();
        self.host.hide();
        ok
    }

    fn copyable_text(item: &NotificationItem) -> String {
        match (item.title.trim().is_empty(), item.body.trim().is_empty()) {
            (false, false) => format!("{}\n{}", item.title.trim(), item.body.trim()),
            (false, true) => item.title.trim().to_string(),
            (true, false) => item.body.trim().to_string(),
            (true, true) => item.app_name.trim().to_string(),
        }
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config, sys: &SystemState, index: &IndexStore) {
        let w = cfg.notif_panel_width.clamp(340, 520);
        if let Some((_, ts)) = self.copied_feedback {
            if ts.elapsed() >= Duration::from_millis(1400) {
                self.copied_feedback = None;
            }
        }

        let unread_filtered: Vec<&NotificationItem> = sys
            .notifications
            .iter()
            .filter(|n| notification_matches_query(n, &self.search_query))
            .collect();
        let history_filtered: Vec<&NotificationItem> = sys
            .notification_history
            .iter()
            .filter(|n| notification_matches_query(n, &self.search_query))
            .collect();

        // Group unread notifications by raw_app_id preserving recency order
        let mut group_order: Vec<String> = Vec::new();
        let mut groups: HashMap<String, Vec<&NotificationItem>> = HashMap::new();
        for n in &unread_filtered {
            if !groups.contains_key(&n.raw_app_id) {
                group_order.push(n.raw_app_id.clone());
            }
            groups.entry(n.raw_app_id.clone()).or_default().push(*n);
        }

        let active_is_empty = match self.tab {
            NotifTab::Unread => group_order.is_empty(),
            NotifTab::History => history_filtered.is_empty(),
        };
        let desired_h = if active_is_empty && self.search_query.trim().is_empty() && sys.notification_history.is_empty() {
            300
        } else {
            540
        };
        let (w, h) = if let Some(mon) = &self.last_mon {
            let pair = PopupHost::compute_clamped_viewport(w, desired_h, mon);
            self.host.set_size_and_place(pair.0, pair.1, self.last_anchor, mon, false, cfg);
            pair
        } else {
            (w, desired_h)
        };

        let pal = ThemePalette::from_config(cfg);
        let dark = cfg.is_dark();
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        self.hits.clear();
        self.card_rects.clear();
        self.group_hdr_rects.clear();
        let mut hover_tooltip: Option<(f32, f32, String)> = None;

        if self.host.surface.device_generation != self.surface_gen {
            self.surface_gen = self.host.surface.device_generation;
            self.icons.clear();
            self.notif_images.clear();
        }
        self.host.begin_draw();
        let dc = &self.host.surface.dc;
        let notif_images_cache = &mut self.notif_images;
        let wf = w as f32;
        let hf = h as f32;

        draw_flyout_surface(dc, wf, hf, pal.flyout_tint, &pal, cfg.material);

        // Row 1: Title + Top-right Pills (y=12..42)
        draw_text(dc, s.notifications_title, &engine.fonts.title_md, 18.0, 12.0, 140.0, 28.0, pal.text_primary);

        let r_set = HitRect::new(wf - 44.0, 12.0, 28.0, 28.0);
        let r_clr = HitRect::new(r_set.x - 6.0 - 76.0, 12.0, 76.0, 28.0);
        let r_dnd = HitRect::new(r_clr.x - 6.0 - 32.0, 12.0, 32.0, 28.0);

        let hov_dnd = self.hovered == Some(self.hits.len());
        let dnd_bg = if cfg.dnd_enabled {
            pal.accent
        } else if hov_dnd {
            pal.card_hover
        } else {
            pal.card_bg
        };
        fill_round_rect(dc, r_dnd.x, r_dnd.y, r_dnd.w, r_dnd.h, 5.0, dnd_bg);
        stroke_round_rect(dc, r_dnd.x + 0.5, r_dnd.y + 0.5, r_dnd.w - 1.0, r_dnd.h - 1.0, 5.0, 1.0, pal.border);
        draw_dnd_bell_zz(
            engine,
            dc,
            r_dnd.x,
            r_dnd.y,
            r_dnd.w,
            r_dnd.h,
            if cfg.dnd_enabled { pal.accent_text } else { pal.text_primary },
            cfg.dnd_enabled,
        );
        if hov_dnd {
            let tip = if cfg.dnd_enabled { s.notif_dnd_on_tip } else { s.notif_dnd_off_tip };
            hover_tooltip = Some((r_dnd.x + r_dnd.w * 0.5, r_dnd.y + r_dnd.h, tip.to_string()));
        }
        self.hits.push((r_dnd, NotifHitAct::Dnd));

        let hov_clr = self.hovered == Some(self.hits.len());
        let clr_lbl = if self.tab == NotifTab::Unread {
            s.clear_all
        } else {
            s.notif_clear_history
        };
        let clr_tip = if self.tab == NotifTab::Unread {
            s.notif_clear_all_tip
        } else {
            s.notif_clear_history_tip
        };
        fill_round_rect(dc, r_clr.x, r_clr.y, r_clr.w, r_clr.h, 5.0, if hov_clr { pal.card_hover } else { pal.card_bg });
        stroke_round_rect(dc, r_clr.x + 0.5, r_clr.y + 0.5, r_clr.w - 1.0, r_clr.h - 1.0, 5.0, 1.0, pal.border);
        draw_text(dc, clr_lbl, &engine.fonts.caption_bold, r_clr.x, r_clr.y, r_clr.w, r_clr.h, pal.text_primary);
        if hov_clr {
            hover_tooltip = Some((r_clr.x + r_clr.w * 0.5, r_clr.y + r_clr.h, clr_tip.to_string()));
        }
        self.hits.push((
            r_clr,
            if self.tab == NotifTab::Unread {
                NotifHitAct::ClearAll
            } else {
                NotifHitAct::ClearHistory
            },
        ));

        let hov_set = self.hovered == Some(self.hits.len());
        fill_round_rect(dc, r_set.x, r_set.y, r_set.w, r_set.h, 5.0, if hov_set { pal.card_hover } else { pal.card_bg });
        stroke_round_rect(dc, r_set.x + 0.5, r_set.y + 0.5, r_set.w - 1.0, r_set.h - 1.0, 5.0, 1.0, pal.border);
        draw_text(
            dc,
            "\u{E713}",
            &engine.fonts.icon_sm,
            r_set.x,
            r_set.y,
            r_set.w,
            r_set.h,
            if hov_set { pal.text_primary } else { pal.text_secondary },
        );
        if hov_set {
            hover_tooltip = Some((r_set.x + r_set.w * 0.5, r_set.y + r_set.h, s.notif_settings_tip.to_string()));
        }
        self.hits.push((r_set, NotifHitAct::OpenSystemSettings));

        // Row 2: Unread / History segmented switch (y=46..74)
        let tab_outer = HitRect::new(16.0, 46.0, wf - 32.0, 28.0);
        fill_round_rect(dc, tab_outer.x, tab_outer.y, tab_outer.w, tab_outer.h, 6.0, pal.pill_bg);
        stroke_round_rect(dc, tab_outer.x + 0.5, tab_outer.y + 0.5, tab_outer.w - 1.0, tab_outer.h - 1.0, 6.0, 1.0, pal.border);
        let half_w = (tab_outer.w - 6.0) * 0.5;
        let r_tab_u = HitRect::new(tab_outer.x + 2.0, tab_outer.y + 2.0, half_w, 24.0);
        let r_tab_h = HitRect::new(r_tab_u.x + half_w + 2.0, tab_outer.y + 2.0, half_w, 24.0);

        for (rt, tab_kind, lbl) in [
            (r_tab_u, NotifTab::Unread, format!("{} ({})", s.notif_tab_unread, sys.notifications.len())),
            (r_tab_h, NotifTab::History, format!("{} ({})", s.notif_tab_history, sys.notification_history.len())),
        ] {
            let active = self.tab == tab_kind;
            let hov = self.hovered == Some(self.hits.len());
            if active {
                fill_round_rect(dc, rt.x, rt.y, rt.w, rt.h, 5.0, pal.card_active);
                stroke_round_rect(dc, rt.x + 0.5, rt.y + 0.5, rt.w - 1.0, rt.h - 1.0, 5.0, 1.0, pal.border);
                fill_round_rect(dc, rt.x + 14.0, rt.y + rt.h - 2.0, (rt.w - 28.0).max(16.0), 2.0, 1.0, pal.accent);
            } else if hov {
                fill_round_rect(dc, rt.x, rt.y, rt.w, rt.h, 5.0, pal.card_hover);
            }
            draw_text(
                dc,
                &lbl,
                &engine.fonts.caption_bold,
                rt.x,
                rt.y,
                rt.w,
                rt.h,
                if active { pal.text_primary } else { pal.text_secondary },
            );
            self.hits.push((rt, NotifHitAct::SwitchTab(tab_kind)));
        }

        // Row 3: Search bar (y=80..110)
        let sr = HitRect::new(16.0, 80.0, wf - 32.0, 30.0);
        self.search_rect = sr;
        let search_bg = if self.search_focused {
            if dark { Rgba::new(30, 35, 44, 0.96) } else { Rgba::new(255, 255, 255, 0.96) }
        } else if self.search_hovered {
            pal.card_hover
        } else {
            pal.card_bg
        };
        fill_round_rect(dc, sr.x, sr.y, sr.w, sr.h, 6.0, search_bg);
        stroke_round_rect(dc, sr.x + 0.5, sr.y + 0.5, sr.w - 1.0, sr.h - 1.0, 6.0, 1.0, pal.border);
        if self.search_focused {
            fill_round_rect(dc, sr.x + 10.0, sr.y + sr.h - 2.0, sr.w - 20.0, 2.0, 1.0, pal.accent);
        }
        draw_win11_search_icon(
            dc,
            sr.x + 16.0,
            sr.y + sr.h * 0.5,
            12.0,
            if self.search_focused || !self.search_query.is_empty() { pal.accent } else { pal.text_secondary },
        );
        let q_x = sr.x + 32.0;
        let q_max_w = (sr.w - if self.search_query.is_empty() { 44.0 } else { 66.0 }).max(24.0);
        if self.search_query.is_empty() {
            draw_text_clipped(
                dc,
                s.notif_search_hint,
                &engine.fonts.caption,
                q_x,
                sr.y,
                q_max_w,
                sr.h,
                pal.text_secondary,
            );
            if self.search_focused && self.caret_on {
                fill_round_rect(dc, q_x, sr.y + 7.0, 1.5, sr.h - 14.0, 0.75, pal.accent);
            }
        } else {
            draw_text_clipped(
                dc,
                &self.search_query,
                &engine.fonts.caption,
                q_x,
                sr.y,
                q_max_w,
                sr.h,
                pal.text_primary,
            );
            if self.search_focused && self.caret_on {
                let qw = engine
                    .measure_text_width(&self.search_query, &engine.fonts.caption, q_max_w, sr.h)
                    .clamp(0.0, q_max_w);
                fill_round_rect(dc, q_x + qw + 1.0, sr.y + 7.0, 1.5, sr.h - 14.0, 0.75, pal.accent);
            }
        }
        self.hits.push((sr, NotifHitAct::SearchBox));
        if !self.search_query.is_empty() {
            let r_qclr = HitRect::new(sr.x + sr.w - 26.0, sr.y + 3.0, 22.0, 24.0);
            let hov_q = self.hovered == Some(self.hits.len());
            if hov_q {
                fill_round_rect(dc, r_qclr.x, r_qclr.y, r_qclr.w, r_qclr.h, 5.0, pal.card_hover);
            }
            draw_text(
                dc,
                "\u{E711}",
                &engine.fonts.icon_xs,
                r_qclr.x,
                r_qclr.y,
                r_qclr.w,
                r_qclr.h,
                if hov_q { pal.text_primary } else { pal.text_secondary },
            );
            self.hits.push((r_qclr, NotifHitAct::ClearSearch));
        }

        let body_top = 118.0f32;
        self.last_view_h = (hf - body_top - 10.0).max(1.0);

        if active_is_empty {
            let empty_msg = if !self.search_query.trim().is_empty() {
                s.notif_search_empty
            } else if self.tab == NotifTab::Unread {
                s.notifications_empty
            } else {
                s.notif_history_empty
            };
            draw_text(dc, "\u{EA8F}", &engine.fonts.icon_lg, 0.0, body_top + 38.0, wf, 40.0, pal.text_secondary);
            draw_text(dc, empty_msg, &engine.fonts.body_center, 16.0, body_top + 84.0, wf - 32.0, 28.0, pal.text_secondary);
            self.content_h = 0.0;
            self.scroll_y = 0.0;
            if let Some((tcx, tby, ref txt)) = hover_tooltip {
                draw_tooltip_bubble(engine, dc, txt, tcx, tby, false, 8.0, wf - 8.0, &pal);
            }
            return;
        }

        let card_x = 16.0f32;
        let card_w = wf - 32.0;
        let body_w = card_w - 24.0;
        let clip_bottom = hf - 10.0;
        let clip_hit_y = |r: HitRect| -> Option<HitRect> {
            let y0 = r.y.max(body_top);
            let y1 = (r.y + r.h).min(clip_bottom);
            if y1 > y0 {
                Some(HitRect::new(r.x, y0, r.w, y1 - y0))
            } else {
                None
            }
        };

        struct CardMetrics {
            has_title: bool,
            has_body: bool,
            body_h: f32,
            hero: Option<(ID2D1Bitmap, f32)>,
            logo: Option<ID2D1Bitmap>,
            inline: Option<(ID2D1Bitmap, f32)>,
            text_w: f32,
            card_h: f32,
        }
        let get_notif_img = |cache: &mut HashMap<String, Option<(ID2D1Bitmap, f32, f32)>>,
                             path: &str,
                             max_w: u32,
                             max_h: u32|
         -> Option<(ID2D1Bitmap, f32, f32)> {
            if path.is_empty() {
                return None;
            }
            let key = format!("{path}|{max_w}x{max_h}");
            if let Some(hit) = cache.get(&key) {
                return hit.clone();
            }
            if cache.len() >= 64 {
                cache.clear();
            }
            let loaded = load_wallpaper_d2d_bitmap(dc, path, max_w, max_h).map(|bmp| {
                let sz = unsafe { bmp.GetSize() };
                (bmp, sz.width.max(1.0), sz.height.max(1.0))
            });
            cache.insert(key, loaded.clone());
            loaded
        };
        let measure_card = |cache: &mut HashMap<String, Option<(ID2D1Bitmap, f32, f32)>>,
                            item: &NotificationItem|
         -> CardMetrics {
            let hero = if cfg.notif_show_images {
                get_notif_img(cache, &item.hero_image, 720, 360).map(|(bmp, bw, bh)| {
                    let hh = (body_w * (bh / bw)).clamp(78.0, 132.0);
                    (bmp, hh)
                })
            } else {
                None
            };
            let logo = get_notif_img(cache, &item.logo_image, 128, 128).map(|(bmp, _, _)| bmp);
            let inline = if cfg.notif_show_images {
                get_notif_img(cache, &item.inline_image, 720, 360).map(|(bmp, bw, bh)| {
                    let ih = (body_w * (bh / bw)).clamp(60.0, 128.0);
                    (bmp, ih)
                })
            } else {
                None
            };
            let text_w = if logo.is_some() {
                (body_w - 56.0).max(80.0)
            } else {
                body_w
            };
            let has_title = !item.title.is_empty();
            let has_body = !item.body.is_empty();
            let body_h = if has_body {
                measure_wrapped_height(&engine.dwrite_factory, &item.body, &engine.fonts.body_wrap, text_w, 80.0)
                    .ceil()
                    .clamp(18.0, 58.0)
            } else {
                0.0
            };
            let mut text_block_h = 0.0f32;
            if has_title {
                text_block_h += 22.0;
            }
            if has_body {
                text_block_h += 4.0 + body_h;
            }
            if logo.is_some() {
                text_block_h = text_block_h.max(46.0);
            }
            let mut card_h = 28.0;
            if let Some((_, hh)) = &hero {
                card_h += *hh + 8.0;
            }
            card_h += text_block_h;
            if let Some((_, ih)) = &inline {
                card_h += 8.0 + *ih;
            }
            card_h += 10.0;
            CardMetrics {
                has_title,
                has_body,
                body_h,
                hero,
                logo,
                inline,
                text_w,
                card_h,
            }
        };
        let draw_card_body = |item: &NotificationItem, cm: &CardMetrics, card: HitRect, title_col: Rgba| {
            let mut cur_cy = card.y + 28.0;
            if let Some((ref bmp, hh)) = cm.hero {
                let hr = D2D_RECT_F {
                    left: card.x + 12.0,
                    top: cur_cy,
                    right: card.x + 12.0 + body_w,
                    bottom: cur_cy + hh,
                };
                draw_bitmap_rounded(dc, bmp, hr, 6.0, true);
                stroke_round_rect(dc, hr.left + 0.5, hr.top + 0.5, body_w - 1.0, hh - 1.0, 6.0, 1.0, pal.border);
                cur_cy += hh + 8.0;
            }
            let row_start_y = cur_cy;
            let text_x = if let Some(ref bmp) = cm.logo {
                let lr = D2D_RECT_F {
                    left: card.x + 12.0,
                    top: row_start_y,
                    right: card.x + 12.0 + 46.0,
                    bottom: row_start_y + 46.0,
                };
                draw_bitmap_rounded(dc, bmp, lr, if item.logo_circle { 23.0 } else { 6.0 }, item.logo_circle);
                card.x + 12.0 + 56.0
            } else {
                card.x + 12.0
            };
            if cm.has_title {
                draw_text(dc, &item.title, &engine.fonts.body_bold, text_x, cur_cy, cm.text_w, 20.0, title_col);
                cur_cy += 22.0;
            }
            if cm.has_body {
                draw_text(dc, &item.body, &engine.fonts.body_wrap, text_x, cur_cy + 2.0, cm.text_w, cm.body_h + 2.0, pal.text_secondary);
                cur_cy += 4.0 + cm.body_h;
            }
            if cm.logo.is_some() {
                cur_cy = cur_cy.max(row_start_y + 46.0);
            }
            if let Some((ref bmp, ih)) = cm.inline {
                let ir = D2D_RECT_F {
                    left: card.x + 12.0,
                    top: cur_cy + 8.0,
                    right: card.x + 12.0 + body_w,
                    bottom: cur_cy + 8.0 + ih,
                };
                draw_bitmap_rounded(dc, bmp, ir, 6.0, false);
                stroke_round_rect(dc, ir.left + 0.5, ir.top + 0.5, body_w - 1.0, ih - 1.0, 6.0, 1.0, pal.border);
            }
        };

        let draw_card_actions = |hits: &mut Vec<(HitRect, NotifHitAct)>,
                                 hover_tooltip: &mut Option<(f32, f32, String)>,
                                 item: &NotificationItem,
                                 card: HitRect,
                                 is_history: bool,
                                 show_extra: bool| {
            let mut right_edge = card.x + card.w - 6.0;
            let r_ix = HitRect::new(right_edge - 22.0, card.y + 6.0, 22.0, 20.0);
            right_edge = r_ix.x - 2.0;

            let hov_ix = self.hovered == Some(hits.len());
            if hov_ix {
                fill_round_rect(dc, r_ix.x, r_ix.y, r_ix.w, r_ix.h, 5.0, pal.card_active);
                if is_history {
                    *hover_tooltip = Some((r_ix.x + r_ix.w * 0.5, r_ix.y + r_ix.h, s.notif_delete_history.to_string()));
                }
            }
            draw_text(
                dc,
                "\u{E711}",
                &engine.fonts.icon_sm,
                r_ix.x,
                r_ix.y,
                r_ix.w,
                r_ix.h,
                if hov_ix { pal.text_primary } else { pal.text_secondary },
            );
            if let Some(rix) = clip_hit_y(r_ix) {
                hits.push((
                    rix,
                    if is_history {
                        NotifHitAct::DeleteHistoryItem(item.id)
                    } else {
                        NotifHitAct::DismissItem(item.id)
                    },
                ));
            }

            if show_extra || item.pinned {
                let r_pin = HitRect::new(right_edge - 22.0, card.y + 6.0, 22.0, 20.0);
                right_edge = r_pin.x - 2.0;
                let hov_p = self.hovered == Some(hits.len());
                if hov_p {
                    fill_round_rect(dc, r_pin.x, r_pin.y, r_pin.w, r_pin.h, 5.0, pal.card_active);
                    let tip = if item.pinned { s.notif_unpin } else { s.notif_pin };
                    *hover_tooltip = Some((r_pin.x + r_pin.w * 0.5, r_pin.y + r_pin.h, tip.to_string()));
                }
                draw_text(
                    dc,
                    "\u{E718}",
                    &engine.fonts.icon_xs,
                    r_pin.x,
                    r_pin.y,
                    r_pin.w,
                    r_pin.h,
                    if item.pinned {
                        pal.accent
                    } else if hov_p {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    },
                );
                if let Some(rp) = clip_hit_y(r_pin) {
                    hits.push((rp, NotifHitAct::TogglePin(item.id)));
                }
            }

            let just_copied = self.copied_feedback.is_some_and(|(id, _)| id == item.id);
            if show_extra || just_copied {
                let r_cp = HitRect::new(right_edge - 22.0, card.y + 6.0, 22.0, 20.0);
                let hov_c = self.hovered == Some(hits.len());
                if hov_c {
                    fill_round_rect(dc, r_cp.x, r_cp.y, r_cp.w, r_cp.h, 5.0, pal.card_active);
                    let tip = if just_copied { s.notif_copied_tip } else { s.notif_copy_tip };
                    *hover_tooltip = Some((r_cp.x + r_cp.w * 0.5, r_cp.y + r_cp.h, tip.to_string()));
                }
                draw_text(
                    dc,
                    if just_copied { "\u{E73E}" } else { "\u{E8C8}" },
                    &engine.fonts.icon_xs,
                    r_cp.x,
                    r_cp.y,
                    r_cp.w,
                    r_cp.h,
                    if just_copied {
                        pal.accent
                    } else if hov_c {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    },
                );
                if let Some(rcp) = clip_hit_y(r_cp) {
                    hits.push((rcp, NotifHitAct::CopyItem(item.id, Self::copyable_text(item))));
                }
            }
        };

        if self.tab == NotifTab::Unread && !cfg.notif_group_by_app {
            let mut fcards: Vec<(&NotificationItem, CardMetrics)> = Vec::with_capacity(unread_filtered.len());
            let mut total_h = 0.0f32;
            for item in unread_filtered {
                let cm = measure_card(notif_images_cache, item);
                total_h += cm.card_h + 6.0;
                fcards.push((item, cm));
            }
            self.content_h = total_h.max(0.0);
            let max_s = (self.content_h - self.last_view_h).max(0.0);
            self.scroll_y = self.scroll_y.clamp(0.0, max_s);

            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F { left: 10.0, top: body_top, right: wf - 10.0, bottom: clip_bottom },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }

            let mut y = body_top - self.scroll_y;
            for (item, cm) in fcards {
                let card = HitRect::new(card_x, y, card_w, cm.card_h);
                if card.y + card.h >= body_top && card.y <= clip_bottom {
                    let hov_card = self.hovered_card == Some(item.id);
                    fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, if hov_card { pal.card_hover } else { pal.card_bg });
                    stroke_round_rect(dc, card.x + 0.5, card.y + 0.5, card.w - 1.0, card.h - 1.0, 8.0, 1.0, pal.border);
                    if let Some(rcard) = clip_hit_y(card) {
                        self.card_rects.push((rcard, item.clone(), false));
                    }
                    if let Some(p) = resolve_notif_icon_path(item, index) {
                        let cache_k = format!("notif:{p}");
                        if let Some(bmp) = self.icons.get_or_extract(dc, &cache_k, &p, 0) {
                            draw_bitmap(
                                dc,
                                &bmp,
                                D2D_RECT_F {
                                    left: card.x + 12.0,
                                    top: card.y + 8.0,
                                    right: card.x + 28.0,
                                    bottom: card.y + 24.0,
                                },
                            );
                        } else {
                            draw_text(dc, "\u{E737}", &engine.fonts.icon_xs, card.x + 11.0, card.y + 7.0, 18.0, 18.0, pal.accent);
                        }
                    } else {
                        draw_text(dc, "\u{E737}", &engine.fonts.icon_xs, card.x + 11.0, card.y + 7.0, 18.0, 18.0, pal.accent);
                    }
                    let ts_lbl = format_filetime_label(item.arrival_time, lang);
                    let meta = format!("{} · {}", item.app_name, ts_lbl);
                    draw_text_clipped(
                        dc,
                        &meta,
                        &engine.fonts.caption,
                        card.x + 33.0,
                        card.y + 7.0,
                        (card.w - 116.0).max(60.0),
                        18.0,
                        pal.text_secondary,
                    );
                    draw_card_actions(&mut self.hits, &mut hover_tooltip, item, card, false, hov_card);
                    draw_card_body(item, &cm, card, pal.text_primary);
                }
                y += cm.card_h + 6.0;
            }
        } else if self.tab == NotifTab::Unread {
            struct GroupLayout<'a> {
                app_id: String,
                list: Vec<&'a NotificationItem>,
                expanded: bool,
                cards: Vec<CardMetrics>,
            }
            let force_expand = !self.search_query.trim().is_empty();
            let mut layouts: Vec<GroupLayout<'_>> = Vec::with_capacity(group_order.len());
            let mut total_h = 0.0f32;
            for app_id in group_order {
                let Some(list) = groups.remove(&app_id) else {
                    continue;
                };
                let expanded = force_expand
                    || if cfg.notif_expand_groups_default {
                        !self.collapsed_apps.contains(&app_id)
                    } else {
                        self.expanded_apps.contains(&app_id)
                    };
                let show_count = visible_group_card_count(list.len(), expanded);
                let mut cards = Vec::with_capacity(show_count);
                total_h += 30.0;
                for item in list.iter().take(show_count) {
                    let cm = measure_card(notif_images_cache, item);
                    total_h += cm.card_h + 6.0;
                    cards.push(cm);
                }
                total_h += 6.0;
                layouts.push(GroupLayout {
                    app_id,
                    list,
                    expanded,
                    cards,
                });
            }

            self.content_h = total_h.max(0.0);
            let max_s = (self.content_h - self.last_view_h).max(0.0);
            self.scroll_y = self.scroll_y.clamp(0.0, max_s);

            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F { left: 10.0, top: body_top, right: wf - 10.0, bottom: clip_bottom },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }

            let mut y = body_top - self.scroll_y;
            for grp in &layouts {
                let first = grp.list[0];
                let hdr_y = y;
                if hdr_y + 28.0 >= body_top && hdr_y <= clip_bottom {
                    let has_group_toggle = grp.list.len() > 1 && !force_expand;
                    let r_hdr = HitRect::new(14.0, hdr_y, (wf - 72.0) - 14.0, 28.0);
                    let hov_hdr = has_group_toggle && self.hovered == Some(self.hits.len());
                    if hov_hdr {
                        fill_round_rect(dc, r_hdr.x, r_hdr.y, r_hdr.w, r_hdr.h, 6.0, pal.card_hover);
                        let tip = if grp.expanded { s.notif_group_collapse_tip } else { s.notif_group_expand_tip };
                        hover_tooltip = Some((r_hdr.x + r_hdr.w * 0.5, r_hdr.y + r_hdr.h, tip.to_string()));
                    }

                    let icon_path = resolve_notif_icon_path(first, index);
                    if let Some(p) = icon_path {
                        let cache_k = format!("notif:{p}");
                        if let Some(bmp) = self.icons.get_or_extract(dc, &cache_k, &p, 0) {
                            draw_bitmap(
                                dc,
                                &bmp,
                                D2D_RECT_F {
                                    left: 18.0,
                                    top: hdr_y + 5.0,
                                    right: 36.0,
                                    bottom: hdr_y + 23.0,
                                },
                            );
                        } else {
                            draw_text(dc, "\u{E737}", &engine.fonts.icon_sm, 16.0, hdr_y, 20.0, 28.0, pal.accent);
                        }
                    } else {
                        draw_text(dc, "\u{E737}", &engine.fonts.icon_sm, 16.0, hdr_y, 20.0, 28.0, pal.accent);
                    }

                    let name_w = if has_group_toggle {
                        let cnt_lbl = grp.list.len().to_string();
                        let cnt_w = engine
                            .measure_text_width(&cnt_lbl, &engine.fonts.caption_bold, 42.0, 20.0)
                            .clamp(12.0, 42.0);
                        let pill_w = (cnt_w + 24.0).clamp(38.0, 66.0);
                        let pill_x = wf - 74.0 - pill_w;
                        let pill_y = hdr_y + 3.0;
                        let pill_h = 22.0;
                        fill_round_rect(
                            dc,
                            pill_x,
                            pill_y,
                            pill_w,
                            pill_h,
                            5.0,
                            if hov_hdr { pal.card_active } else { pal.pill_bg },
                        );
                        stroke_round_rect(
                            dc,
                            pill_x + 0.5,
                            pill_y + 0.5,
                            pill_w - 1.0,
                            pill_h - 1.0,
                            5.0,
                            1.0,
                            pal.border,
                        );
                        draw_text(dc, &cnt_lbl, &engine.fonts.caption_bold, pill_x + 5.0, pill_y, cnt_w + 4.0, pill_h, pal.text_primary);
                        draw_text(
                            dc,
                            if grp.expanded { "\u{E70E}" } else { "\u{E70D}" },
                            &engine.fonts.icon_sm,
                            pill_x + pill_w - 19.0,
                            pill_y,
                            16.0,
                            pill_h,
                            if hov_hdr { pal.text_primary } else { pal.text_secondary },
                        );
                        (pill_x - 42.0 - 6.0).max(40.0)
                    } else {
                        wf - 114.0
                    };
                    draw_text(dc, &first.app_name, &engine.fonts.body_bold, 42.0, hdr_y, name_w, 28.0, pal.text_primary);

                    if has_group_toggle {
                        if let Some(rh) = clip_hit_y(r_hdr) {
                            self.hits.push((rh, NotifHitAct::ToggleExpand(grp.app_id.clone())));
                            self.group_hdr_rects.push((rh, grp.app_id.clone(), first.app_name.clone()));
                        }
                    } else if let Some(rh) = clip_hit_y(HitRect::new(14.0, hdr_y, wf - 84.0, 28.0)) {
                        self.group_hdr_rects.push((rh, grp.app_id.clone(), first.app_name.clone()));
                    }

                    let r_more = HitRect::new(wf - 68.0, hdr_y + 3.0, 24.0, 22.0);
                    let r_grp_x = HitRect::new(wf - 40.0, hdr_y + 3.0, 24.0, 22.0);
                    let hov_m = self.hovered == Some(self.hits.len());
                    if hov_m {
                        fill_round_rect(dc, r_more.x, r_more.y, r_more.w, r_more.h, 5.0, pal.card_hover);
                        hover_tooltip = Some((r_more.x + r_more.w * 0.5, r_more.y + r_more.h, s.notif_group_more_tip.to_string()));
                    }
                    draw_text(dc, "\u{E712}", &engine.fonts.icon_sm, r_more.x, r_more.y, r_more.w, r_more.h, if hov_m { pal.text_primary } else { pal.text_secondary });
                    if let Some(rm) = clip_hit_y(r_more) {
                        self.hits.push((rm, NotifHitAct::AppMenu(grp.app_id.clone(), first.app_name.clone())));
                    }

                    let hov_x = self.hovered == Some(self.hits.len());
                    if hov_x {
                        fill_round_rect(dc, r_grp_x.x, r_grp_x.y, r_grp_x.w, r_grp_x.h, 5.0, pal.card_hover);
                        hover_tooltip = Some((r_grp_x.x + r_grp_x.w * 0.5, r_grp_x.y + r_grp_x.h, s.notif_group_dismiss_tip.to_string()));
                    }
                    draw_text(dc, "\u{E711}", &engine.fonts.icon_sm, r_grp_x.x, r_grp_x.y, r_grp_x.w, r_grp_x.h, if hov_x { pal.text_primary } else { pal.text_secondary });
                    if let Some(rx) = clip_hit_y(r_grp_x) {
                        self.hits.push((rx, NotifHitAct::DismissGroup(grp.app_id.clone())));
                    }
                }
                y += 30.0;

                for (item, cm) in grp.list.iter().zip(grp.cards.iter()) {
                    let card = HitRect::new(card_x, y, card_w, cm.card_h);
                    if card.y + card.h >= body_top && card.y <= clip_bottom {
                        let hov_card = self.hovered_card == Some(item.id);
                        fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, if hov_card { pal.card_hover } else { pal.card_bg });
                        stroke_round_rect(dc, card.x + 0.5, card.y + 0.5, card.w - 1.0, card.h - 1.0, 8.0, 1.0, pal.border);
                        if let Some(rcard) = clip_hit_y(card) {
                            self.card_rects.push((rcard, (*item).clone(), false));
                        }

                        let time_lbl = format_filetime_label(item.arrival_time, lang);
                        let time_w = engine.measure_text_width(&time_lbl, &engine.fonts.caption, 140.0, 18.0).clamp(24.0, 140.0);
                        draw_text(dc, &time_lbl, &engine.fonts.caption, card.x + 12.0, card.y + 8.0, time_w + 4.0, 18.0, pal.text_secondary);

                        draw_card_actions(&mut self.hits, &mut hover_tooltip, item, card, false, hov_card);

                        draw_card_body(item, cm, card, pal.text_primary);
                    }
                    y += cm.card_h + 6.0;
                }
                y += 6.0;
            }
        } else {
            // History tab: chronological list (pinned first) with app icon, timestamp, read/pinned pill & inline Copy/Pin/Delete
            let mut hcards: Vec<(&NotificationItem, CardMetrics)> = Vec::with_capacity(history_filtered.len());
            let mut total_h = 0.0f32;
            for item in history_filtered {
                let cm = measure_card(notif_images_cache, item);
                total_h += cm.card_h + 6.0;
                hcards.push((item, cm));
            }
            self.content_h = total_h.max(0.0);
            let max_s = (self.content_h - self.last_view_h).max(0.0);
            self.scroll_y = self.scroll_y.clamp(0.0, max_s);

            unsafe {
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F { left: 10.0, top: body_top, right: wf - 10.0, bottom: clip_bottom },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }

            let mut y = body_top - self.scroll_y;
            for (item, cm) in hcards {
                let card = HitRect::new(card_x, y, card_w, cm.card_h);
                if card.y + card.h >= body_top && card.y <= clip_bottom {
                    let hov_card = self.hovered_card == Some(item.id);
                    fill_round_rect(dc, card.x, card.y, card.w, card.h, 8.0, if hov_card { pal.card_hover } else { pal.card_bg });
                    stroke_round_rect(dc, card.x + 0.5, card.y + 0.5, card.w - 1.0, card.h - 1.0, 8.0, 1.0, pal.border);
                    if item.pinned {
                        fill_round_rect(dc, card.x + 2.0, card.y + 10.0, 3.0, (card.h - 20.0).max(14.0), 1.5, pal.accent);
                    }
                    if let Some(rcard) = clip_hit_y(card) {
                        self.card_rects.push((rcard, item.clone(), true));
                    }

                    if let Some(p) = resolve_notif_icon_path(item, index) {
                        let cache_k = format!("notif:{p}");
                        if let Some(bmp) = self.icons.get_or_extract(dc, &cache_k, &p, 0) {
                            draw_bitmap(
                                dc,
                                &bmp,
                                D2D_RECT_F {
                                    left: card.x + 12.0,
                                    top: card.y + 8.0,
                                    right: card.x + 28.0,
                                    bottom: card.y + 24.0,
                                },
                            );
                        } else {
                            draw_text(dc, "\u{E737}", &engine.fonts.icon_xs, card.x + 11.0, card.y + 7.0, 18.0, 18.0, pal.accent);
                        }
                    } else {
                        draw_text(dc, "\u{E737}", &engine.fonts.icon_xs, card.x + 11.0, card.y + 7.0, 18.0, 18.0, pal.accent);
                    }

                    let ts_lbl = format_history_timestamp(item.arrival_time, lang);
                    let meta_text = if item.pinned {
                        format!("{} · {} · {}", item.app_name, ts_lbl, s.notif_pinned_badge)
                    } else if item.read {
                        format!("{} · {} · {}", item.app_name, ts_lbl, s.notif_read_badge)
                    } else {
                        format!("{} · {}", item.app_name, ts_lbl)
                    };
                    let meta_max_w = (card.w - 116.0).max(60.0);
                    draw_text_clipped(
                        dc,
                        &meta_text,
                        &engine.fonts.caption,
                        card.x + 33.0,
                        card.y + 7.0,
                        meta_max_w,
                        18.0,
                        if item.pinned { pal.accent } else { pal.text_secondary },
                    );

                    draw_card_actions(&mut self.hits, &mut hover_tooltip, item, card, true, hov_card);

                    let title_col = if item.read && !item.pinned {
                        pal.text_secondary
                    } else {
                        pal.text_primary
                    };
                    draw_card_body(item, &cm, card, title_col);
                }
                y += cm.card_h + 6.0;
            }
        }

        unsafe { dc.PopAxisAlignedClip(); }

        let view_h = self.last_view_h;
        let track_h = (view_h - 10.0).max(0.0);
        if self.content_h > view_h && track_h >= 6.0 {
            let max_s = (self.content_h - view_h).max(1.0);
            let min_bar_h = 24.0f32.min(track_h);
            let bar_h = ((view_h / self.content_h) * view_h).clamp(min_bar_h, track_h);
            let bar_y = body_top + (self.scroll_y / max_s).clamp(0.0, 1.0) * (view_h - bar_h).max(0.0);
            fill_round_rect(dc, wf - 6.0, bar_y, 3.0, bar_h, 1.5, pal.pill_bg);
        }

        if let Some((tcx, tby, ref txt)) = hover_tooltip {
            draw_tooltip_bubble(engine, dc, txt, tcx, tby, false, 8.0, wf - 8.0, &pal);
        }
    }

    fn build_app_menu_req(cfg: &Config, app_id: String, app_name: String) -> ContextMenuRequest {
        let s = strings(Lang::resolve(cfg.language));
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let go_label = if app_name.is_empty() {
            s.notif_go_settings.to_string()
        } else {
            s.notif_go_app_settings_fmt.replace("{}", &app_name)
        };
        ContextMenuRequest {
            anchor: pt,
            align_bottom: false,
            items: vec![
                ContextMenuEntry::Item {
                    label: s.notif_disable_app.to_string(),
                    icon: MenuIcon::Glyph("\u{EA8F}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::NotifDisableApp(app_id.clone()),
                },
                ContextMenuEntry::Item {
                    label: s.notif_high_prio.to_string(),
                    icon: MenuIcon::Glyph("\u{E734}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::NotifHighPriority(app_id.clone()),
                },
                ContextMenuEntry::Separator,
                ContextMenuEntry::Item {
                    label: go_label,
                    icon: MenuIcon::Glyph("\u{E713}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenAppNotifSettings(app_id, app_name),
                },
            ],
        }
    }

    fn build_card_menu_req(cfg: &Config, item: &NotificationItem, from_history: bool) -> ContextMenuRequest {
        let s = strings(Lang::resolve(cfg.language));
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let go_label = if item.app_name.is_empty() {
            s.notif_go_settings.to_string()
        } else {
            s.notif_go_app_settings_fmt.replace("{}", &item.app_name)
        };
        let mut items = Vec::new();
        if let Some(url) = crate::services::notifications::resolve_notification_openable_url(item) {
            items.push(ContextMenuEntry::Item {
                label: s.notif_open_link.to_string(),
                icon: MenuIcon::Glyph("\u{E71B}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::NotifOpenUrl(url),
            });
        }
        items.extend([
            ContextMenuEntry::Item {
                label: s.notif_copy_text.to_string(),
                icon: MenuIcon::Glyph("\u{E8C8}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::NotifCopyText(Self::copyable_text(item)),
            },
            ContextMenuEntry::Item {
                label: if item.pinned { s.notif_unpin.to_string() } else { s.notif_pin.to_string() },
                icon: MenuIcon::Glyph("\u{E718}"),
                danger: false,
                checked: item.pinned,
                action: ContextMenuAction::NotifTogglePin(item.id),
            },
        ]);
        if from_history {
            items.push(ContextMenuEntry::Item {
                label: s.notif_delete_history.to_string(),
                icon: MenuIcon::Glyph("\u{E74D}"),
                danger: true,
                checked: false,
                action: ContextMenuAction::NotifDeleteHistory(item.id),
            });
        }
        items.extend([
            ContextMenuEntry::Separator,
            ContextMenuEntry::Item {
                label: s.notif_disable_app.to_string(),
                icon: MenuIcon::Glyph("\u{EA8F}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::NotifDisableApp(item.raw_app_id.clone()),
            },
            ContextMenuEntry::Item {
                label: s.notif_high_prio.to_string(),
                icon: MenuIcon::Glyph("\u{E734}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::NotifHighPriority(item.raw_app_id.clone()),
            },
            ContextMenuEntry::Item {
                label: go_label,
                icon: MenuIcon::Glyph("\u{E713}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenAppNotifSettings(item.raw_app_id.clone(), item.app_name.clone()),
            },
        ]);
        ContextMenuRequest {
            anchor: pt,
            align_bottom: false,
            items,
        }
    }

    pub fn handle_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        index: &IndexStore,
        hub: &ServiceHub,
    ) -> NotifAction {
        match ev {
            PopupEvent::AnimTick => {
                let _ = self.host.tick_anim();
            }
            PopupEvent::CaretTick => {
                if self.search_focused && self.host.visible {
                    self.caret_on = !self.caret_on;
                    self.redraw_if_visible(engine, cfg, sys, index);
                }
            }
            PopupEvent::RecoverRedraw => {
                if self.host.visible || self.host.pending_show.is_some() {
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    self.render(engine, cfg, sys, index);
                    let _ = self.host.present_and_show(act, anim);
                }
            }
            PopupEvent::Deactivate => {
                self.search_focused = false;
                self.caret_on = false;
                self.host.stop_caret_blink();
                self.host.hide();
            }
            PopupEvent::KeyDown(vk) if vk == VK_ESCAPE.0 => {
                if !self.search_query.is_empty() {
                    self.search_query.clear();
                    self.scroll_y = 0.0;
                    self.redraw_if_visible(engine, cfg, sys, index);
                } else {
                    self.search_focused = false;
                    self.caret_on = false;
                    self.host.stop_caret_blink();
                    self.host.hide();
                }
            }
            PopupEvent::KeyDown(vk) if vk == VK_BACK.0 => {
                if self.search_query.pop().is_some() {
                    self.search_focused = true;
                    self.caret_on = true;
                    self.host.start_caret_blink();
                    self.scroll_y = 0.0;
                    self.redraw_if_visible(engine, cfg, sys, index);
                }
            }
            PopupEvent::Char(ch) => {
                if ch >= ' ' && ch != '\u{7f}' && self.search_query.chars().count() < 64 {
                    self.search_focused = true;
                    self.caret_on = true;
                    self.host.start_caret_blink();
                    self.search_query.push(ch);
                    self.scroll_y = 0.0;
                    self.redraw_if_visible(engine, cfg, sys, index);
                }
            }
            PopupEvent::Wheel(delta) => {
                let max_s = (self.content_h - self.last_view_h).max(0.0);
                let step = if delta > 0 { -48.0 } else { 48.0 };
                self.scroll_y = (self.scroll_y + step).clamp(0.0, max_s);
                self.redraw_if_visible(engine, cfg, sys, index);
            }
            PopupEvent::Move(x, y) => {
                let nh = self.hits.iter().rposition(|(r, _)| r.contains(x, y));
                let nc = self
                    .card_rects
                    .iter()
                    .find(|(r, _, _)| r.contains(x, y))
                    .map(|(_, item, _)| item.id);
                let sh = self.search_rect.contains(x, y);
                let over_search_input = nh.is_some_and(|i| matches!(self.hits[i].1, NotifHitAct::SearchBox));
                self.host.set_cursor(if over_search_input {
                    PopupCursor::IBeam
                } else if nh.is_some() || nc.is_some() {
                    PopupCursor::Hand
                } else {
                    PopupCursor::Arrow
                });
                if nh != self.hovered || nc != self.hovered_card || sh != self.search_hovered {
                    self.hovered = nh;
                    self.hovered_card = nc;
                    self.search_hovered = sh;
                    self.redraw_if_visible(engine, cfg, sys, index);
                }
            }
            PopupEvent::Leave | PopupEvent::Cancel => {
                self.host.set_cursor(PopupCursor::Arrow);
                if self.hovered.is_some() || self.hovered_card.is_some() || self.search_hovered {
                    self.hovered = None;
                    self.hovered_card = None;
                    self.search_hovered = false;
                    self.redraw_if_visible(engine, cfg, sys, index);
                }
            }
            PopupEvent::Up(x, y) => {
                if let Some((_, act)) = self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).cloned() {
                    match act {
                        NotifHitAct::SearchBox => {
                            self.search_focused = true;
                            self.caret_on = true;
                            self.host.start_caret_blink();
                            self.redraw_if_visible(engine, cfg, sys, index);
                        }
                        NotifHitAct::ClearSearch => {
                            self.search_query.clear();
                            self.search_focused = true;
                            self.caret_on = true;
                            self.host.start_caret_blink();
                            self.scroll_y = 0.0;
                            self.redraw_if_visible(engine, cfg, sys, index);
                        }
                        NotifHitAct::SwitchTab(t) => {
                            if self.tab != t {
                                self.tab = t;
                                self.scroll_y = 0.0;
                                self.hovered = None;
                                self.hovered_card = None;
                                self.redraw_if_visible(engine, cfg, sys, index);
                            }
                        }
                        NotifHitAct::Dnd => return NotifAction::ToggleDnd,
                        NotifHitAct::ClearAll => {
                            hub.clear_notifications_now();
                            self.scroll_y = 0.0;
                            self.hovered = None;
                            self.hovered_card = None;
                            let fresh = hub.snapshot();
                            self.redraw_if_visible(engine, cfg, &fresh, index);
                        }
                        NotifHitAct::ClearHistory => {
                            hub.clear_notification_history_now();
                            self.scroll_y = 0.0;
                            self.hovered = None;
                            self.hovered_card = None;
                            let fresh = hub.snapshot();
                            self.redraw_if_visible(engine, cfg, &fresh, index);
                        }
                        NotifHitAct::OpenSystemSettings => {
                            self.host.hide();
                            shell_open("ms-settings:notifications", None);
                        }
                        NotifHitAct::DismissItem(id) => {
                            hub.dismiss_notification_now(id);
                            let fresh = hub.snapshot();
                            self.redraw_if_visible(engine, cfg, &fresh, index);
                        }
                        NotifHitAct::DeleteHistoryItem(id) => {
                            hub.delete_history_notification_now(id);
                            let fresh = hub.snapshot();
                            self.redraw_if_visible(engine, cfg, &fresh, index);
                        }
                        NotifHitAct::CopyItem(id, txt) => {
                            if copy_text_to_clipboard(self.host.hwnd, &txt) {
                                self.copied_feedback = Some((id, Instant::now()));
                                self.redraw_if_visible(engine, cfg, sys, index);
                            }
                        }
                        NotifHitAct::TogglePin(id) => {
                            hub.toggle_pin_notification_now(id);
                            let fresh = hub.snapshot();
                            self.redraw_if_visible(engine, cfg, &fresh, index);
                        }
                        NotifHitAct::DismissGroup(app_id) => {
                            hub.dismiss_app_notifications_now(app_id);
                            self.hovered = None;
                            self.hovered_card = None;
                            let fresh = hub.snapshot();
                            self.redraw_if_visible(engine, cfg, &fresh, index);
                        }
                        NotifHitAct::ToggleExpand(app_id) => {
                            if cfg.notif_expand_groups_default {
                                if !self.collapsed_apps.remove(&app_id) {
                                    self.collapsed_apps.insert(app_id);
                                }
                            } else if !self.expanded_apps.remove(&app_id) {
                                self.expanded_apps.insert(app_id);
                            }
                            self.redraw_if_visible(engine, cfg, sys, index);
                        }
                        NotifHitAct::AppMenu(app_id, app_name) => {
                            return NotifAction::ShowContextMenu(Self::build_app_menu_req(cfg, app_id, app_name));
                        }
                    }
                } else {
                    if self.search_focused {
                        self.search_focused = false;
                        self.caret_on = false;
                        self.host.stop_caret_blink();
                    }
                    if let Some((_, item, from_history)) =
                        self.card_rects.iter().find(|(r, _, _)| r.contains(x, y)).cloned()
                    {
                        return NotifAction::ActivateApp { item, from_history };
                    }
                }
            }
            PopupEvent::RightUp(x, y) => {
                if let Some((_, item, from_history)) =
                    self.card_rects.iter().find(|(r, _, _)| r.contains(x, y)).cloned()
                {
                    return NotifAction::ShowContextMenu(Self::build_card_menu_req(cfg, &item, from_history));
                }
                if let Some((_, app_id, app_name)) =
                    self.group_hdr_rects.iter().find(|(r, _, _)| r.contains(x, y)).cloned()
                {
                    return NotifAction::ShowContextMenu(Self::build_app_menu_req(cfg, app_id, app_name));
                }
            }
            _ => {}
        }
        NotifAction::None
    }
}

fn visible_group_card_count(total: usize, expanded: bool) -> usize {
    if total == 0 {
        0
    } else if expanded {
        total
    } else {
        1
    }
}

fn measure_wrapped_height(
    dw: &IDWriteFactory,
    text: &str,
    fmt: &IDWriteTextFormat,
    max_w: f32,
    max_h: f32,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        if let Ok(layout) = dw.CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0)) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                return m.height;
            }
        }
    }
    18.0
}

fn resolve_notif_icon_path(item: &NotificationItem, index: &IndexStore) -> Option<String> {
    let norm = item.raw_app_id.replace('/', "\\");
    if norm.contains('\\') || norm.contains(':') {
        let p = std::path::PathBuf::from(&norm);
        if p.exists() {
            return Some(norm);
        }
    }
    if !item.raw_app_id.is_empty() && !item.raw_app_id.contains('\\') && !item.raw_app_id.contains('/') {
        return Some(format!("appsfolder:{}", item.raw_app_id));
    }
    let key = item.app_name.to_ascii_lowercase();
    for app in index.apps.iter() {
        if app.name.to_ascii_lowercase().contains(&key) {
            return Some(app.path.to_string_lossy().to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::visible_group_card_count;

    #[test]
    fn app_group_header_toggle_shows_one_or_all_cards() {
        assert_eq!(visible_group_card_count(0, false), 0);
        assert_eq!(visible_group_card_count(1, false), 1);
        assert_eq!(visible_group_card_count(5, false), 1);
        assert_eq!(visible_group_card_count(5, true), 5);
        assert_eq!(visible_group_card_count(12, true), 12);
    }
}
