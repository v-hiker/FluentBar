use std::path::PathBuf;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};

use crate::config::Config;
use crate::flyouts::{PopupCursor, PopupEvent, PopupHost};
use crate::native::{apply_window_material, MonitorDesc};
use crate::render::{
    draw_bitmap, draw_flyout_surface, draw_text, draw_text_layout, fill_rect, fill_round_rect,
    stroke_round_rect, FontBank, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::settings_ui::SettingsTab;
use crate::taskbar::{IconCache, TaskbarEntry};

#[derive(Debug, Clone)]
pub enum MenuIcon {
    None,
    Glyph(&'static str),
    AppIcon {
        key: String,
        source_path: String,
        hwnd: isize,
    },
    ResourceIcon {
        key: String,
        icon_path: String,
        icon_index: i32,
        fallback_path: String,
        fallback_hwnd: isize,
        is_folder: bool,
        fallback_glyph: &'static str,
    },
}

#[derive(Debug, Clone)]
pub enum FluentPanel {
    Search,
    QuickSettings,
    Calendar,
    Start,
    Notifications,
}

#[derive(Debug, Clone)]
pub enum ContextMenuAction {
    LaunchApp(TaskbarEntry),
    PinTaskbarApp(TaskbarEntry),
    UnpinTaskbarApp(PathBuf),
    CloseAppWindows(Vec<isize>),
    EndAppTask(crate::taskbar::EndTaskTarget),
    LaunchJumpListItem(crate::taskbar::jumplist::JumpListLaunch),
    OpenUri(&'static str),
    OpenCmd(&'static str),
    ShowDesktop,
    LockScreen,
    OpenFluentSettings(SettingsTab),
    OpenFluentPanel(FluentPanel, POINT),
    ToggleNativeTakeover,
    ToggleBarStyle,
    RestartApp,
    RestoreNativeAndExit,
    ToggleDnd,
    ToggleImeZhEn,
    SelectTsfMenuItem(u32),
    Noop,
    ActivateImeProfile(crate::taskbar::ime::ImeProfileInfo),
    ToggleImeProfile {
        profile: crate::taskbar::ime::ImeProfileInfo,
        enable: bool,
        anchor: POINT,
        align_bottom: bool,
    },
    PinTrayIcon(String),
    UnpinTrayIcon(String),
    StartLaunch(PathBuf),
    StartRevealFolder(PathBuf),
    StartPin(String, PathBuf),
    StartUnpin(String),
    StartMove(String, i32),
    NotifDisableApp(String),
    NotifHighPriority(String),
    OpenAppNotifSettings(String, String),
    NotifOpenUrl(String),
    NotifCopyText(String),
    NotifTogglePin(i64),
    NotifDeleteHistory(i64),
    TaskViewSnap {
        hwnd: isize,
        mon_handle: isize,
        left_half: bool,
    },
    TaskViewMoveMonitor {
        hwnd: isize,
        mon_handle: isize,
    },
    TaskViewMoveDesktop {
        hwnd: isize,
        desktop_guid: [u8; 16],
    },
    TaskViewClose(isize),
    CalOpenDayDetail(i32, i32, i32),
    CalCopyDate(i32, i32, i32),
}

#[derive(Debug, Clone)]
pub enum ContextMenuEntry {
    Item {
        label: String,
        icon: MenuIcon,
        danger: bool,
        checked: bool,
        action: ContextMenuAction,
    },
    ToggleItem {
        label: String,
        icon: MenuIcon,
        checked: bool,
        toggle_on: bool,
        primary_action: ContextMenuAction,
        toggle_action: ContextMenuAction,
    },
    Header(String),
    Separator,
}

const MENU_MIN_WIDTH: i32 = 192;
const MENU_ROW_MARGIN: f32 = 6.0;
const MENU_SCROLL_GUTTER: f32 = 6.0;
const MENU_ITEM_HEIGHT: i32 = 36;
const MENU_HEADER_HEIGHT: i32 = 26;
const MENU_SEPARATOR_HEIGHT: i32 = 9;
const MENU_CHECK_WIDTH: f32 = 20.0;
const MENU_CHECK_INSET: f32 = 6.0;
const MENU_SWITCH_WIDTH: f32 = 34.0;
const MENU_SWITCH_INSET: f32 = 8.0;
const MENU_LABEL_CONTROL_GAP: f32 = 6.0;

struct MenuLabel<'a> {
    text: &'a str,
    format: &'a IDWriteTextFormat,
    left: f32,
    right: f32,
    height: f32,
}

impl ContextMenuEntry {
    fn height(&self) -> i32 {
        match self {
            Self::Item { .. } | Self::ToggleItem { .. } => MENU_ITEM_HEIGHT,
            Self::Header(_) => MENU_HEADER_HEIGHT,
            Self::Separator => MENU_SEPARATOR_HEIGHT,
        }
    }

    fn label<'a>(&'a self, fonts: &'a FontBank) -> Option<MenuLabel<'a>> {
        let (text, format, left, right, height) = match self {
            Self::Item { label, icon, checked, action, .. } => {
                let bold = *checked && !matches!(action, ContextMenuAction::Noop);
                let trailing_check = *checked && !matches!(icon, MenuIcon::None);
                let right = if trailing_check {
                    MENU_CHECK_WIDTH + MENU_CHECK_INSET + MENU_LABEL_CONTROL_GAP
                } else {
                    12.0
                };
                (
                    label,
                    if bold { &fonts.body_bold_left } else { &fonts.body },
                    MENU_ROW_MARGIN + 40.0,
                    MENU_ROW_MARGIN + right,
                    MENU_ITEM_HEIGHT as f32,
                )
            }
            Self::ToggleItem { label, checked, .. } => (
                label,
                if *checked { &fonts.body_bold_left } else { &fonts.body },
                MENU_ROW_MARGIN + 38.0,
                MENU_ROW_MARGIN + MENU_SWITCH_WIDTH + MENU_SWITCH_INSET + MENU_LABEL_CONTROL_GAP,
                MENU_ITEM_HEIGHT as f32,
            ),
            Self::Header(label) => (label, &fonts.caption_left, 14.0, 14.0, 22.0),
            Self::Separator => return None,
        };
        Some(MenuLabel { text, format, left, right, height })
    }
}

impl MenuLabel<'_> {
    fn available_width(&self, menu_width: f32, scrollbar: f32) -> f32 {
        (menu_width - self.left - self.right - scrollbar).max(0.0)
    }

    fn layout(&self, factory: &IDWriteFactory, width: f32) -> Option<IDWriteTextLayout> {
        if self.text.is_empty() || width <= 0.0 {
            return None;
        }
        let wide: Vec<u16> = self.text.encode_utf16().collect();
        unsafe {
            let layout = factory.CreateTextLayout(&wide, self.format, width, self.height).ok()?;
            if let Ok(sign) = factory.CreateEllipsisTrimmingSign(self.format) {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                let _ = layout.SetTrimming(&trimming, &sign);
            }
            Some(layout)
        }
    }
}

fn menu_scrollbar_gutter(content_height: f32, viewport_height: f32) -> f32 {
    if content_height > viewport_height { MENU_SCROLL_GUTTER } else { 0.0 }
}

fn draw_menu_label(
    entry: &ContextMenuEntry,
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    y: f32,
    menu_width: f32,
    scrollbar: f32,
    color: Rgba,
) {
    if let Some(label) = entry.label(&engine.fonts) {
        if let Some(layout) = label.layout(&engine.dwrite_factory, label.available_width(menu_width, scrollbar)) {
            draw_text_layout(dc, &layout, label.left, y, color);
        }
    }
}

#[derive(Debug, Clone)]
pub struct ContextMenuRequest {
    pub anchor: POINT,
    pub align_bottom: bool,
    pub items: Vec<ContextMenuEntry>,
}

pub enum ContextMenuSideEffect {
    None,
    Execute(ContextMenuAction),
    Dismissed,
}

fn checked_row_colors(accent: Rgba, dark: bool, is_pressed: bool, is_hot: bool) -> (Rgba, Rgba) {
    let fill_alpha = if is_pressed {
        if dark { 0.36 } else { 0.26 }
    } else if is_hot {
        if dark { 0.30 } else { 0.22 }
    } else if dark {
        0.24
    } else {
        0.16
    };
    let border_alpha = if is_pressed {
        if dark { 0.65 } else { 0.55 }
    } else if is_hot {
        if dark { 0.55 } else { 0.45 }
    } else if dark {
        0.48
    } else {
        0.38
    };
    (accent.with_alpha(fill_alpha), accent.with_alpha(border_alpha))
}

pub struct ModernContextMenu {
    pub host: PopupHost,
    req: Option<ContextMenuRequest>,
    icons: IconCache,
    surface_gen: u64,
    hits: Vec<(HitRect, usize, bool)>, // (hit rect, index in req.items, is_toggle_switch)
    hovered: Option<usize>,      // index in hits
    pressed: Option<usize>,      // index in hits
    selected_idx: Option<usize>, // keyboard selection index in hits
    scroll_y: f32,
    max_scroll: f32,
    content_h: f32,
    viewport_w: i32,
    viewport_h: i32,
    last_mon: Option<MonitorDesc>,
    self_test_hidden: bool,
}

impl ModernContextMenu {
    pub fn new(
        engine: &RenderEngine,
        tag: usize,
        cb: unsafe fn(usize, PopupEvent),
    ) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "FluentBarContextMenu", 240, 200, tag, cb)?;
        Ok(Self {
            host,
            req: None,
            icons: IconCache::new(),
            surface_gen: 0,
            hits: Vec::new(),
            hovered: None,
            pressed: None,
            selected_idx: None,
            scroll_y: 0.0,
            max_scroll: 0.0,
            content_h: 0.0,
            viewport_w: 240,
            viewport_h: 200,
            last_mon: None,
            self_test_hidden: false,
        })
    }

    pub fn show(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        req: ContextMenuRequest,
        mon: &MonitorDesc,
    ) {
        self.host.begin_show_round();
        self.req = Some(req);
        self.hovered = None;
        self.pressed = None;
        self.selected_idx = None;
        self.scroll_y = 0.0;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg, mon);
        if !self.host.try_present_and_show(true, cfg.animations_enabled) {
            self.render(engine, cfg, mon);
            if !self.host.try_present_and_show(true, cfg.animations_enabled) {
                self.host.schedule_recover_retry();
            }
        }
    }

    pub fn update_items_in_place(&mut self, engine: &RenderEngine, cfg: &Config, req: ContextMenuRequest) {
        let Some(mon) = self.last_mon.clone() else {
            return;
        };
        let prev_scroll = self.scroll_y;
        let prev_hov = self.hovered;
        let prev_sel = self.selected_idx;
        self.req = Some(req);
        self.scroll_y = prev_scroll;
        self.hovered = prev_hov;
        self.selected_idx = prev_sel;
        self.render(engine, cfg, &mon);
        let mut need_rehighlight = false;
        if self.hovered.is_some_and(|i| i >= self.hits.len()) {
            self.hovered = None;
            need_rehighlight = true;
        }
        if self.selected_idx.is_some_and(|i| i >= self.hits.len()) {
            self.selected_idx = self.hits.len().checked_sub(1);
            need_rehighlight = true;
        }
        if need_rehighlight {
            self.redraw(engine, cfg);
        }
        self.present_after_redraw(engine, cfg);
    }

    pub fn refresh_theme_if_visible(&mut self, engine: &RenderEngine, cfg: &Config) {
        if !self.host.visible {
            return;
        }
        apply_window_material(self.host.hwnd, cfg.is_dark(), cfg.material, true);
        self.redraw(engine, cfg);
        self.present_after_redraw(engine, cfg);
    }

    pub fn self_test_stage_hidden(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        mon: &MonitorDesc,
    ) -> bool {
        let req = ContextMenuRequest {
            anchor: POINT { x: 100, y: 100 },
            align_bottom: true,
            items: vec![
                ContextMenuEntry::Header("SelfTest Section".to_string()),
                ContextMenuEntry::Item {
                    label: "SelfTest Settings".to_string(),
                    icon: MenuIcon::Glyph("\u{E713}"),
                    danger: false,
                    checked: true,
                    action: ContextMenuAction::OpenFluentSettings(SettingsTab::Material),
                },
                ContextMenuEntry::Separator,
                ContextMenuEntry::Item {
                    label: "SelfTest Close".to_string(),
                    icon: MenuIcon::Glyph("\u{F78A}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::CloseAppWindows(Vec::new()),
                },
            ],
        };
        self.self_test_hidden = true;
        self.req = Some(req);
        self.hovered = None;
        self.selected_idx = None;
        self.scroll_y = 0.0;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg, mon);
        self.host.surface.present_clean()
    }

    pub fn self_test_finish_hidden(&mut self) {
        self.req = None;
        self.self_test_hidden = false;
    }

    pub fn self_test_exercise(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        mon: &MonitorDesc,
    ) -> bool {
        if !self.self_test_stage_hidden(engine, cfg, mon) {
            self.self_test_finish_hidden();
            return false;
        }
        let vis_before = unsafe {
            windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.host.hwnd).as_bool()
        };
        let _ = self.handle_event(PopupEvent::KeyDown(VK_DOWN.0), engine, cfg);
        let vis_after = unsafe {
            windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.host.hwnd).as_bool()
        };
        let eff = self.handle_event(PopupEvent::KeyDown(VK_RETURN.0), engine, cfg);
        let ok_exec = matches!(
            eff,
            ContextMenuSideEffect::Execute(ContextMenuAction::OpenFluentSettings(
                SettingsTab::Material
            ))
        );
        let deact = self.handle_event(PopupEvent::Deactivate, engine, cfg);
        self.self_test_finish_hidden();
        !vis_before && !vis_after && ok_exec && matches!(deact, ContextMenuSideEffect::Dismissed) && self.req.is_none()
    }

    fn present_after_redraw(&mut self, engine: &RenderEngine, cfg: &Config) {
        if self.self_test_hidden {
            let _ = self.host.surface.present_clean();
            return;
        }
        if !self.host.try_present_and_show(false, false) {
            self.redraw(engine, cfg);
            if !self.host.try_present_and_show(false, false) {
                self.host.schedule_recover_retry();
            }
        }
    }

    fn compute_dimensions(
        engine: &RenderEngine,
        items: &[ContextMenuEntry],
        max_width: i32,
        max_height: i32,
    ) -> (i32, i32, i32) {
        let content_height = (12 + items.iter().map(ContextMenuEntry::height).sum::<i32>()).max(48);
        let height = content_height.min(max_height);
        let scrollbar = menu_scrollbar_gutter(content_height as f32, height as f32);
        let width = items
            .iter()
            .filter_map(|entry| entry.label(&engine.fonts))
            .map(|label| {
                // Measure with room to spare so DirectWrite does not trim at the viewport edge.
                let text_width = engine.measure_text_width(
                    label.text, label.format, 32768.0, label.height,
                );
                text_width + label.left + label.right + scrollbar
            })
            .fold(MENU_MIN_WIDTH as f32, f32::max);
        (width.ceil().min(max_width as f32) as i32, height, content_height)
    }

    fn render(&mut self, engine: &RenderEngine, cfg: &Config, mon: &MonitorDesc) {
        let Some(req) = self.req.as_ref() else {
            return;
        };
        let (max_width, max_height) = PopupHost::compute_clamped_viewport(i32::MAX, i32::MAX, mon);
        let (w, h, content_height) = Self::compute_dimensions(engine, &req.items, max_width, max_height);
        self.viewport_w = w;
        self.viewport_h = h;
        self.content_h = content_height as f32;
        self.last_mon = Some(mon.clone());
        self.host
            .set_size_and_place_menu(w, h, req.anchor, req.align_bottom, mon, cfg);
        self.redraw(engine, cfg);
    }

    fn redraw(&mut self, engine: &RenderEngine, cfg: &Config) {
        let Some(req) = self.req.as_ref() else {
            return;
        };
        let wf = self.viewport_w as f32;
        let hf = self.viewport_h as f32;
        let pal = ThemePalette::from_config(cfg);
        let dark = cfg.is_dark();

        let clip_top = 4.0f32;
        let clip_bottom = (hf - 4.0).max(clip_top + 1.0);
        let view_h = (clip_bottom - clip_top).max(1.0);
        self.max_scroll = (self.content_h - hf).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        self.hits.clear();
        if self.host.surface.device_generation != self.surface_gen {
            self.surface_gen = self.host.surface.device_generation;
            self.icons.clear();
        }
        self.host.begin_draw();
        let dc = &self.host.surface.dc;

        draw_flyout_surface(dc, wf, hf, pal.flyout_tint, &pal, cfg.material);

        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 0.0,
                    top: clip_top,
                    right: wf,
                    bottom: clip_bottom,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let mut y = 6.0f32 - self.scroll_y;
        let active_hit = self.selected_idx.or(self.hovered);
        let right_sb_pad = menu_scrollbar_gutter(self.content_h, hf);
        let row_width = (wf - 2.0 * MENU_ROW_MARGIN - right_sb_pad).max(0.0);

        for (idx, entry) in req.items.iter().enumerate() {
            let row_height = entry.height() as f32;
            match entry {
                ContextMenuEntry::Header(_) => {
                    if y + row_height >= clip_top && y <= clip_bottom {
                        draw_menu_label(entry, engine, dc, y + 2.0, wf, right_sb_pad, pal.text_secondary);
                    }
                }
                ContextMenuEntry::Separator => {
                    if y + row_height >= clip_top && y <= clip_bottom {
                        fill_rect(dc, 12.0, y + 4.0, (wf - 24.0 - right_sb_pad).max(16.0), 1.0, pal.border);
                    }
                }
                ContextMenuEntry::ToggleItem {
                    icon,
                    checked,
                    toggle_on,
                    ..
                } => {
                    let r = HitRect::new(MENU_ROW_MARGIN, y, row_width, row_height);
                    if r.y + r.h >= clip_top && r.y <= clip_bottom {
                        let row_hit_idx = self.hits.len();
                        let sw_w = MENU_SWITCH_WIDTH;
                        let sw_h = 18.0f32;
                        let sw_x = r.x + r.w - sw_w - MENU_SWITCH_INSET;
                        let sw_y = r.y + (r.h - sw_h) * 0.5;
                        let sw_hot = active_hit.is_some_and(|h| self.hits.get(h).is_some_and(|(_, i, t)| *i == idx && *t));
                        let row_hot = active_hit.is_some_and(|h| h == row_hit_idx);
                        if *checked {
                            let (bg, border) =
                                checked_row_colors(pal.accent, dark, false, row_hot || sw_hot);
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
                            stroke_round_rect(
                                dc,
                                r.x + 0.5,
                                r.y + 0.5,
                                r.w - 1.0,
                                r.h - 1.0,
                                6.0,
                                1.0,
                                border,
                            );
                            fill_round_rect(
                                dc,
                                r.x + 2.0,
                                r.y + (r.h - 16.0) * 0.5,
                                3.0,
                                16.0,
                                1.5,
                                pal.accent,
                            );
                        } else if row_hot || sw_hot {
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, pal.card_hover);
                        }
                        if let MenuIcon::Glyph(g) = icon {
                            draw_text(
                                dc,
                                g,
                                &engine.fonts.icon_md,
                                r.x + 8.0,
                                r.y,
                                24.0,
                                r.h,
                                if *checked { pal.accent } else { pal.text_primary },
                            );
                        }
                        let lbl_col = if *checked { pal.accent } else { pal.text_primary };
                        draw_menu_label(entry, engine, dc, r.y, wf, right_sb_pad, lbl_col);
                        let sw_track = if *toggle_on {
                            if sw_hot { pal.accent.with_alpha(0.92) } else { pal.accent }
                        } else if sw_hot {
                            pal.card_active
                        } else {
                            pal.card_bg
                        };
                        fill_round_rect(dc, sw_x, sw_y, sw_w, sw_h, sw_h * 0.5, sw_track);
                        if !*toggle_on {
                            stroke_round_rect(dc, sw_x + 0.5, sw_y + 0.5, sw_w - 1.0, sw_h - 1.0, sw_h * 0.5, 1.0, pal.border);
                        }
                        let knob_sz = 12.0f32;
                        let kx = if *toggle_on { sw_x + sw_w - knob_sz - 3.0 } else { sw_x + 3.0 };
                        let ky = sw_y + (sw_h - knob_sz) * 0.5;
                        fill_round_rect(
                            dc,
                            kx,
                            ky,
                            knob_sz,
                            knob_sz,
                            knob_sz * 0.5,
                            if *toggle_on { pal.accent_text } else { pal.text_secondary },
                        );

                        let cy0 = r.y.max(clip_top);
                        let cy1 = (r.y + r.h).min(clip_bottom);
                        if cy1 > cy0 {
                            let body_w = (sw_x - 4.0 - r.x).max(20.0);
                            self.hits.push((HitRect::new(r.x, cy0, body_w, cy1 - cy0), idx, false));
                            self.hits.push((HitRect::new(sw_x - 4.0, cy0, r.x + r.w - (sw_x - 4.0), cy1 - cy0), idx, true));
                        }
                    }
                }
                ContextMenuEntry::Item {
                    icon,
                    danger,
                    checked,
                    action,
                    ..
                } => {
                    let disabled = matches!(action, ContextMenuAction::Noop);
                    let r = HitRect::new(MENU_ROW_MARGIN, y, row_width, row_height);
                    if r.y + r.h >= clip_top && r.y <= clip_bottom {
                        let hit_idx = self.hits.len();
                        let is_hot = !disabled && active_hit == Some(hit_idx);
                        let is_pressed = !disabled && self.pressed == Some(hit_idx);
                        if *checked && !disabled && !*danger {
                            let (bg, border) =
                                checked_row_colors(pal.accent, dark, is_pressed, is_hot);
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
                            stroke_round_rect(
                                dc,
                                r.x + 0.5,
                                r.y + 0.5,
                                r.w - 1.0,
                                r.h - 1.0,
                                6.0,
                                1.0,
                                border,
                            );
                            fill_round_rect(
                                dc,
                                r.x + 2.0,
                                r.y + (r.h - 16.0) * 0.5,
                                3.0,
                                16.0,
                                1.5,
                                pal.accent,
                            );
                        } else if is_pressed {
                            let bg = if *danger {
                                pal.danger.with_alpha(0.24)
                            } else {
                                pal.card_active.with_alpha(0.55)
                            };
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
                        } else if is_hot {
                            let bg = if *danger {
                                pal.danger.with_alpha(0.16)
                            } else {
                                pal.card_hover
                            };
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, 6.0, bg);
                        }

                        let fg = if disabled {
                            pal.text_secondary
                        } else if *danger && is_hot {
                            pal.danger
                        } else if *checked {
                            pal.accent
                        } else {
                            pal.text_primary
                        };

                        match icon {
                            MenuIcon::None => {
                                if *checked {
                                    draw_text(
                                        dc,
                                        "\u{E73E}",
                                        &engine.fonts.icon_sm,
                                        r.x + 8.0,
                                        r.y,
                                        24.0,
                                        r.h,
                                        pal.accent,
                                    );
                                }
                            }
                            MenuIcon::Glyph(g) => {
                                draw_text(
                                    dc,
                                    g,
                                    &engine.fonts.icon_md,
                                    r.x + 8.0,
                                    r.y,
                                    24.0,
                                    r.h,
                                    if *danger && is_hot {
                                        pal.danger
                                    } else if *checked && !disabled {
                                        pal.accent
                                    } else {
                                        pal.text_primary
                                    },
                                );
                            }
                            MenuIcon::AppIcon {
                                key,
                                source_path,
                                hwnd,
                            } => {
                                if let Some(bmp) = self.icons.get_or_extract(dc, key, source_path, *hwnd) {
                                    let iy = r.y + (r.h - 16.0) * 0.5;
                                    draw_bitmap(
                                        dc,
                                        &bmp,
                                        D2D_RECT_F {
                                            left: r.x + 12.0,
                                            top: iy,
                                            right: r.x + 28.0,
                                            bottom: iy + 16.0,
                                        },
                                    );
                                } else {
                                    draw_text(
                                        dc,
                                        "\u{E737}",
                                        &engine.fonts.icon_md,
                                        r.x + 8.0,
                                        r.y,
                                        24.0,
                                        r.h,
                                        pal.accent,
                                    );
                                }
                            }
                            MenuIcon::ResourceIcon {
                                key,
                                icon_path,
                                icon_index,
                                fallback_path,
                                fallback_hwnd,
                                is_folder,
                                fallback_glyph,
                            } => {
                                if let Some(bmp) = self.icons.get_or_extract_resource(
                                    dc,
                                    key,
                                    icon_path,
                                    *icon_index,
                                    fallback_path,
                                    *fallback_hwnd,
                                    *is_folder,
                                ) {
                                    let iy = r.y + (r.h - 16.0) * 0.5;
                                    draw_bitmap(
                                        dc,
                                        &bmp,
                                        D2D_RECT_F {
                                            left: r.x + 12.0,
                                            top: iy,
                                            right: r.x + 28.0,
                                            bottom: iy + 16.0,
                                        },
                                    );
                                } else {
                                    draw_text(
                                        dc,
                                        fallback_glyph,
                                        &engine.fonts.icon_md,
                                        r.x + 8.0,
                                        r.y,
                                        24.0,
                                        r.h,
                                        pal.text_primary,
                                    );
                                }
                            }
                        }

                        let show_right_check = *checked && !matches!(icon, MenuIcon::None);
                        draw_menu_label(entry, engine, dc, r.y, wf, right_sb_pad, fg);

                        if show_right_check {
                            draw_text(
                                dc,
                                "\u{E73E}",
                                &engine.fonts.icon_sm,
                                r.x + r.w - MENU_CHECK_WIDTH - MENU_CHECK_INSET,
                                r.y,
                                MENU_CHECK_WIDTH,
                                r.h,
                                pal.accent,
                            );
                        }

                        let cy0 = r.y.max(clip_top);
                        let cy1 = (r.y + r.h).min(clip_bottom);
                        if cy1 > cy0 && !disabled {
                            self.hits.push((HitRect::new(r.x, cy0, r.w, cy1 - cy0), idx, false));
                        }
                    }
                }
            }
            y += row_height;
        }

        unsafe {
            dc.PopAxisAlignedClip();
        }
        let track_h = (view_h - 6.0).max(0.0);
        if self.max_scroll > 0.5 && self.content_h > view_h && track_h >= 6.0 {
            let max_s = self.max_scroll.max(1.0);
            let min_bar_h = 18.0f32.min(track_h);
            let bar_h = ((view_h / self.content_h) * view_h).clamp(min_bar_h, track_h);
            let bar_y = clip_top + (self.scroll_y / max_s).clamp(0.0, 1.0) * (view_h - bar_h).max(0.0);
            fill_round_rect(dc, wf - 6.0, bar_y, 3.0, bar_h, 1.5, pal.pill_bg);
        }
    }

    pub fn handle_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> ContextMenuSideEffect {
        match ev {
            PopupEvent::AnimTick => {
                let _ = self.host.tick_anim();
                ContextMenuSideEffect::None
            }
            PopupEvent::RecoverRedraw => {
                if self.host.visible || self.host.pending_show.is_some() {
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    self.redraw(engine, cfg);
                    let _ = self.host.present_and_show(act, anim);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Deactivate => {
                self.pressed = None;
                self.req = None;
                self.host.hide();
                ContextMenuSideEffect::Dismissed
            }
            PopupEvent::KeyDown(vk) if vk == VK_ESCAPE.0 => {
                self.pressed = None;
                self.req = None;
                self.host.hide();
                ContextMenuSideEffect::Dismissed
            }
            PopupEvent::KeyDown(vk) if vk == VK_DOWN.0 => {
                if !self.hits.is_empty() {
                    let next = match self.selected_idx {
                        Some(i) => (i + 1) % self.hits.len(),
                        None => 0,
                    };
                    self.selected_idx = Some(next);
                    self.redraw(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_UP.0 => {
                if !self.hits.is_empty() {
                    let next = match self.selected_idx {
                        Some(0) | None => self.hits.len() - 1,
                        Some(i) => i - 1,
                    };
                    self.selected_idx = Some(next);
                    self.redraw(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_RETURN.0 => {
                if let Some(hi) = self.selected_idx {
                    return self.activate_hit(hi);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Wheel(delta) => {
                if self.max_scroll > 0.5 {
                    let step = -(delta as f32 / 120.0) * 36.0;
                    let next = (self.scroll_y + step).clamp(0.0, self.max_scroll);
                    if (next - self.scroll_y).abs() > 0.1 {
                        self.scroll_y = next;
                        self.hovered = None;
                        self.redraw(engine, cfg);
                        self.present_after_redraw(engine, cfg);
                    }
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Down(x, y) => {
                let np = self.hits.iter().position(|(r, _, _)| r.contains(x, y)).filter(|&hi| {
                    let Some((_, item_idx, _)) = self.hits.get(hi) else { return false };
                    self.req.as_ref().is_some_and(|req| !matches!(
                        req.items.get(*item_idx),
                        Some(ContextMenuEntry::Item { action: ContextMenuAction::Noop, .. })
                    ))
                });
                if np != self.pressed {
                    self.pressed = np;
                    self.redraw(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Move(x, y) => {
                let nh = self.hits.iter().position(|(r, _, _)| r.contains(x, y));
                let clickable = nh.is_some_and(|hi| {
                    let Some((_, item_idx, _)) = self.hits.get(hi) else { return false };
                    self.req.as_ref().is_some_and(|req| !matches!(
                        req.items.get(*item_idx),
                        Some(ContextMenuEntry::Item { action: ContextMenuAction::Noop, .. })
                    ))
                });
                self.host.set_cursor(if clickable { PopupCursor::Hand } else { PopupCursor::Arrow });
                if nh != self.hovered {
                    self.hovered = nh;
                    self.selected_idx = None;
                    self.redraw(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Leave => {
                self.host.set_cursor(PopupCursor::Arrow);
                if self.hovered.take().is_some() || self.pressed.take().is_some() {
                    self.redraw(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Up(x, y) => {
                self.pressed = None;
                if let Some(hi) = self.hits.iter().position(|(r, _, _)| r.contains(x, y)) {
                    return self.activate_hit(hi);
                }
                ContextMenuSideEffect::None
            }
            _ => ContextMenuSideEffect::None,
        }
    }

    pub fn activate_hit(&mut self, hit_idx: usize) -> ContextMenuSideEffect {
        let Some((_, item_idx, is_toggle)) = self.hits.get(hit_idx).copied() else {
            return ContextMenuSideEffect::None;
        };
        let action = self.req.as_ref().and_then(|req| match req.items.get(item_idx) {
            Some(ContextMenuEntry::Item { action, .. }) => Some(action.clone()),
            Some(ContextMenuEntry::ToggleItem { primary_action, toggle_action, .. }) => {
                Some(if is_toggle { toggle_action.clone() } else { primary_action.clone() })
            }
            _ => None,
        });
        if let Some(act) = action {
            if matches!(act, ContextMenuAction::ToggleImeProfile { .. }) {
                return ContextMenuSideEffect::Execute(act);
            }
            self.req = None;
            self.host.hide();
            ContextMenuSideEffect::Execute(act)
        } else {
            self.req = None;
            self.host.hide();
            ContextMenuSideEffect::Dismissed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::DirectWrite::DWRITE_LINE_METRICS;

    #[test]
    fn menu_fits_chinese_check_and_english_switch_then_ellipsizes_on_a_narrow_monitor() {
        let engine = RenderEngine::new().expect("DirectWrite menu test renderer");
        let items = [
            ContextMenuEntry::Header("Keyboard and input settings".into()),
            ContextMenuEntry::Item {
                label: "采用 Windows 应用顺序".into(),
                icon: MenuIcon::Glyph("\u{E8FD}"),
                danger: false,
                checked: true,
                action: ContextMenuAction::ToggleBarStyle,
            },
            ContextMenuEntry::Separator,
            ContextMenuEntry::ToggleItem {
                label: "Keep this keyboard profile available in the taskbar input menu".into(),
                icon: MenuIcon::Glyph("\u{E775}"),
                checked: false,
                toggle_on: true,
                primary_action: ContextMenuAction::ToggleBarStyle,
                toggle_action: ContextMenuAction::ToggleDnd,
            },
        ];
        let mut monitor = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 560, bottom: 240 },
            dpi: 96,
            is_primary: true,
            device_name: "TEST".into(),
            refresh_hz: 60,
        };
        let (max_w, max_h) = PopupHost::compute_clamped_viewport(i32::MAX, i32::MAX, &monitor);
        let (full_width, full_height, content_height) =
            ModernContextMenu::compute_dimensions(&engine, &items, max_w, max_h);
        assert!(full_width > 320 && full_width < max_w);
        assert_eq!(full_height, content_height);

        let (scroll_width, _, _) =
            ModernContextMenu::compute_dimensions(&engine, &items, max_w, content_height - 1);
        assert_eq!(scroll_width - full_width, MENU_SCROLL_GUTTER as i32);

        monitor.dpi = 192;
        let (max_w, max_h) = PopupHost::compute_clamped_viewport(i32::MAX, i32::MAX, &monitor);
        let (narrow_width, narrow_height, _) =
            ModernContextMenu::compute_dimensions(&engine, &items, max_w, max_h);
        assert_eq!((narrow_width, narrow_height), (max_w, max_h));

        for (entry, expect_narrow_trimmed) in [(&items[1], false), (&items[3], true)] {
            let (single_width, _, _) = ModernContextMenu::compute_dimensions(
                &engine,
                std::slice::from_ref(entry),
                full_width,
                full_height,
            );
            let label = entry.label(&engine.fonts).unwrap();
            for (width, gutter, expect_trimmed) in [
                (single_width, 0.0, false),
                (narrow_width, MENU_SCROLL_GUTTER, expect_narrow_trimmed),
                (140, MENU_SCROLL_GUTTER, true),
            ] {
                let layout = label
                    .layout(&engine.dwrite_factory, label.available_width(width as f32, gutter))
                    .unwrap();
                let mut lines = [DWRITE_LINE_METRICS::default()];
                let mut line_count = 0;
                let mut trimming = DWRITE_TRIMMING::default();
                let mut sign = None;
                unsafe {
                    layout.GetLineMetrics(Some(&mut lines), &mut line_count).unwrap();
                    layout.GetTrimming(&mut trimming, &mut sign).unwrap();
                }
                assert_eq!(line_count, 1);
                assert_eq!(lines[0].isTrimmed.as_bool(), expect_trimmed, "{}", label.text);
                assert!(sign.is_some());
            }
        }
    }

    #[test]
    fn activate_hit_clears_req_before_hide_and_handles_reentrant_deactivate() {
        let Ok(engine) = RenderEngine::new() else {
            return;
        };
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 999, noop).expect("menu init");
        menu.req = Some(ContextMenuRequest {
            anchor: POINT { x: 100, y: 100 },
            align_bottom: true,
            items: vec![ContextMenuEntry::Item {
                label: "FluentBar Settings".to_string(),
                icon: MenuIcon::Glyph("\u{E713}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenFluentSettings(SettingsTab::Material),
            }],
        });
        menu.hits.push((HitRect::new(6.0, 6.0, 200.0, 36.0), 0, false));

        let eff = menu.activate_hit(0);
        assert!(matches!(
            eff,
            ContextMenuSideEffect::Execute(ContextMenuAction::OpenFluentSettings(SettingsTab::Material))
        ));
        assert!(menu.req.is_none());

        let deact = menu.handle_event(PopupEvent::Deactivate, &engine, &Config::default());
        assert!(matches!(deact, ContextMenuSideEffect::Dismissed));
        assert!(menu.req.is_none());
    }

    #[test]
    fn toggle_ime_profile_keeps_menu_open_and_in_place_update_preserves_scroll() {
        let Ok(engine) = RenderEngine::new() else {
            return;
        };
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 998, noop).expect("menu init");
        menu.self_test_hidden = true;
        let prof = crate::taskbar::ime::ImeProfileInfo {
            description: "Test IME".into(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: 1,
            lang_id: 0x0804,
            clsid: windows::core::GUID::zeroed(),
            guid_profile: windows::core::GUID::zeroed(),
            hkl: 0,
            is_active: false,
            enabled: true,
            is_default: false,
        };
        let make_req = |checked: bool| ContextMenuRequest {
            anchor: POINT { x: 100, y: 100 },
            align_bottom: true,
            items: (0..12)
                .map(|i| ContextMenuEntry::ToggleItem {
                    label: format!("IME Profile {i}"),
                    icon: MenuIcon::Glyph("\u{E775}"),
                    toggle_on: if i == 5 { checked } else { false },
                    checked: i == 0,
                    primary_action: ContextMenuAction::ActivateImeProfile(prof.clone()),
                    toggle_action: ContextMenuAction::ToggleImeProfile {
                        profile: prof.clone(),
                        enable: !checked,
                        anchor: POINT { x: 100, y: 100 },
                        align_bottom: true,
                    },
                })
                .collect(),
        };
        let mon = MonitorDesc {
            handle: 1,
            bounds: windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: 320,
                bottom: 240,
            },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 60,
        };
        menu.last_mon = Some(mon.clone());
        menu.req = Some(make_req(false));
        menu.render(&engine, &Config::default(), &mon);
        menu.scroll_y = 48.0;
        menu.selected_idx = Some(5);
        let toggle_hit = menu
            .hits
            .iter()
            .position(|(_, item_idx, is_toggle)| *item_idx == 5 && *is_toggle)
            .expect("toggle hit");
        let eff = menu.activate_hit(toggle_hit);
        assert!(matches!(
            eff,
            ContextMenuSideEffect::Execute(ContextMenuAction::ToggleImeProfile { enable: true, .. })
        ));
        assert!(menu.req.is_some());
        menu.update_items_in_place(&engine, &Config::default(), make_req(true));
        assert!((menu.scroll_y - 48.0).abs() < 0.1);
        assert_eq!(menu.selected_idx, Some(5));
    }

    #[test]
    fn in_place_update_with_empty_hits_clears_selection_without_panic() {
        let Ok(engine) = RenderEngine::new() else {
            return;
        };
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 999, noop).expect("menu init");
        menu.self_test_hidden = true;
        let mon = MonitorDesc {
            handle: 1,
            bounds: windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: 320,
                bottom: 240,
            },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 60,
        };
        let prof = crate::taskbar::ime::ImeProfileInfo {
            description: "Dummy".into(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: 1,
            lang_id: 0x0804,
            clsid: windows::core::GUID::zeroed(),
            guid_profile: windows::core::GUID::zeroed(),
            hkl: 0,
            is_active: true,
            enabled: true,
            is_default: false,
        };
        menu.last_mon = Some(mon.clone());
        menu.req = Some(ContextMenuRequest {
            anchor: POINT { x: 100, y: 100 },
            align_bottom: true,
            items: vec![ContextMenuEntry::ToggleItem {
                label: "Dummy".into(),
                icon: MenuIcon::Glyph("\u{E775}"),
                toggle_on: true,
                checked: true,
                primary_action: ContextMenuAction::ActivateImeProfile(prof.clone()),
                toggle_action: ContextMenuAction::ToggleImeProfile {
                    profile: prof,
                    enable: false,
                    anchor: POINT { x: 100, y: 100 },
                    align_bottom: true,
                },
            }],
        });
        menu.render(&engine, &Config::default(), &mon);
        menu.hovered = Some(0);
        menu.selected_idx = Some(0);
        menu.update_items_in_place(
            &engine,
            &Config::default(),
            ContextMenuRequest {
                anchor: POINT { x: 100, y: 100 },
                align_bottom: true,
                items: vec![ContextMenuEntry::Separator],
            },
        );
        assert!(menu.hits.is_empty());
        assert_eq!(menu.hovered, None);
        assert_eq!(menu.selected_idx, None);
    }

    #[test]
    fn checked_row_colors_provides_visible_full_row_highlight_for_light_and_dark() {
        let accent = Rgba::new(0, 103, 192, 1.0);
        for dark in [false, true] {
            let (bg_rest, bd_rest) = checked_row_colors(accent, dark, false, false);
            let (bg_hot, bd_hot) = checked_row_colors(accent, dark, false, true);
            let (bg_press, bd_press) = checked_row_colors(accent, dark, true, true);
            assert!(bg_rest.a >= 0.15 && bg_rest.a < bg_hot.a && bg_hot.a < bg_press.a);
            assert!(bd_rest.a >= 0.35 && bd_rest.a < bd_hot.a && bd_hot.a < bd_press.a);
            assert_eq!(bg_rest.r, accent.r);
            assert_eq!(bd_rest.b, accent.b);
        }
    }
}
