use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT, RECT};

fn cursor_in_hwnd(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut pt = POINT::default();
    let mut rc = RECT::default();
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok()
            && windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rc).is_ok()
            && pt.x >= rc.left
            && pt.x < rc.right
            && pt.y >= rc.top
            && pt.y < rc.bottom
    }
}

pub(crate) fn point_in_submenu_aim_triangle(
    pt: (f32, f32),
    anchor: (f32, f32),
    edge_x: f32,
    edge_y0: f32,
    edge_y1: f32,
) -> bool {
    let dx_edge = edge_x - anchor.0;
    if dx_edge.abs() < 1.0 || (edge_y1 - edge_y0).abs() < 1.0 {
        return false;
    }
    if dx_edge * (pt.0 - anchor.0) < -4.0 {
        return false;
    }
    let sign = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| -> f32 {
        (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1)
    };
    let v2 = (edge_x, edge_y0.min(edge_y1));
    let v3 = (edge_x, edge_y0.max(edge_y1));
    let d1 = sign(pt, anchor, v2);
    let d2 = sign(pt, v2, v3);
    let d3 = sign(pt, v3, anchor);
    let has_neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
    let has_pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
    !(has_neg && has_pos)
}
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_EMERGENCY_BREAK,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};

use crate::config::Config;
use crate::flyouts::{PopupCursor, PopupEvent, PopupHost};
use crate::native::MonitorDesc;
use crate::render::{
    draw_bitmap, draw_text, draw_text_layout, fill_rect, fill_round_rect, stroke_round_rect,
    FontBank, HitRect, RenderEngine, Rgba,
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
    QuickSettingsAudio,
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
    OpenSystemTool(crate::flyouts::win_x::SystemTool),
    OpenSubmenu(Vec<ContextMenuEntry>),
    SubmenuBack,
    Power(crate::native::power::PowerAction),
    ShowDesktop,
    OpenFluentSettings(SettingsTab),
    OpenFluentPanel(FluentPanel, POINT),
    ToggleNativeTakeover,
    ToggleBarStyle,
    SetMonitorLayout(crate::config::SysMonitorLayout),
    RestartApp,
    RescanTrayIcons,
    RestoreNativeAndExit,
    ToggleDnd,
    ToggleImeZhEn,
    SelectTsfMenuItem(u32),
    Noop,
    ActivateImeProfile(crate::taskbar::ime::ImeProfileInfo),
    RestartImeProfile(crate::taskbar::ime::ImeProfileInfo),
    RestartTextInputService,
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
    RunAsAdmin(String),
    ShowProperties(PathBuf),
    StartMoveToTop(String),
    StartPinToTaskbar(String, PathBuf),
    StartUnpinFromTaskbar(String, PathBuf),
    TaskbarPinToStart(TaskbarEntry),
    TaskbarUnpinFromStart(TaskbarEntry),
    WindowMinimize(isize),
    WindowMaximizeOrRestore(isize),
    UninstallApp(crate::services::uninstall::AppUninstallTarget),
}

impl ContextMenuAction {
    pub(crate) fn grants_external_foreground(&self) -> bool {
        matches!(
            self,
            Self::LaunchApp(_)
                | Self::LaunchJumpListItem(_)
                | Self::OpenUri(_)
                | Self::OpenCmd(_)
                | Self::OpenSystemTool(_)
                | Self::StartLaunch(_)
                | Self::StartRevealFolder(_)
                | Self::OpenAppNotifSettings(_, _)
                | Self::NotifOpenUrl(_)
                | Self::RunAsAdmin(_)
                | Self::ShowProperties(_)
        )
    }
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
const MENU_MAX_MAIN_WIDTH: i32 = 360;
const MENU_MAX_SUB_WIDTH: i32 = 320;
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
                let right = if trailing_check || matches!(action, ContextMenuAction::OpenSubmenu(_)) {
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

const CONFIRM_WIDTH: i32 = 304;
const CONFIRM_PAD_X: f32 = 16.0;
const CONFIRM_PAD_TOP: f32 = 14.0;
const CONFIRM_PAD_BOTTOM: f32 = 14.0;
const CONFIRM_HEADER_H: f32 = 28.0;
const CONFIRM_BODY_GAP: f32 = 10.0;
const CONFIRM_BTN_GAP_Y: f32 = 14.0;
const CONFIRM_BTN_H: f32 = 32.0;
const CONFIRM_BTN_GAP_X: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfirmButton {
    Confirm,
    Cancel,
}

struct ConfirmPromptState {
    anchor: POINT,
    align_bottom: bool,
    target: crate::taskbar::EndTaskTarget,
    live_count: usize,
    focused: ConfirmButton,
    hovered: Option<ConfirmButton>,
    pressed: Option<ConfirmButton>,
    confirm_rect: HitRect,
    cancel_rect: HitRect,
}

impl ConfirmPromptState {
    fn hit_test(&self, x: f32, y: f32) -> Option<ConfirmButton> {
        if self.confirm_rect.contains(x, y) {
            Some(ConfirmButton::Confirm)
        } else if self.cancel_rect.contains(x, y) {
            Some(ConfirmButton::Cancel)
        } else {
            None
        }
    }
}

pub struct ModernContextMenu {
    pub host: PopupHost,
    pub sub_host: PopupHost,
    req: Option<ContextMenuRequest>,
    parent_menu: Option<(ContextMenuRequest, f32)>,
    confirm: Option<ConfirmPromptState>,
    sub_items: Vec<ContextMenuEntry>,
    sub_parent_hit_idx: Option<usize>,
    sub_hits: Vec<(HitRect, usize, bool)>,
    sub_hovered: Option<usize>,
    sub_pressed: Option<usize>,
    sub_selected_idx: Option<usize>,
    sub_scroll_y: f32,
    sub_max_scroll: f32,
    sub_content_h: f32,
    sub_viewport_w: i32,
    sub_viewport_h: i32,
    sub_aim_anchor: Option<(f32, f32)>,
    sub_aim_until: Option<Instant>,
    sub_pending_hover_hit: Option<usize>,
    sub_pending_close_at: Option<Instant>,
    icons: IconCache,
    surface_gen: u64,
    sub_surface_gen: u64,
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
        sub_tag: usize,
        cb: unsafe fn(usize, PopupEvent),
    ) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "BattenContextMenu", 240, 200, tag, cb)?;
        let sub_host = PopupHost::new(engine, "BattenContextSubMenu", 220, 160, sub_tag, cb)?;
        Ok(Self {
            host,
            sub_host,
            req: None,
            parent_menu: None,
            confirm: None,
            sub_items: Vec::new(),
            sub_parent_hit_idx: None,
            sub_hits: Vec::new(),
            sub_hovered: None,
            sub_pressed: None,
            sub_selected_idx: None,
            sub_scroll_y: 0.0,
            sub_max_scroll: 0.0,
            sub_content_h: 0.0,
            sub_viewport_w: 220,
            sub_viewport_h: 160,
            sub_aim_anchor: None,
            sub_aim_until: None,
            sub_pending_hover_hit: None,
            sub_pending_close_at: None,
            icons: IconCache::new(),
            surface_gen: 0,
            sub_surface_gen: 0,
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

    pub fn is_visible(&self) -> bool {
        self.host.visible || self.sub_host.visible
    }

    pub fn is_animating(&self) -> bool {
        self.host.is_animating() || self.sub_host.is_animating()
    }

    pub fn tick_vsync(&mut self) -> bool {
        let main_anim = self.host.tick_vsync();
        let sub_anim = self.sub_host.tick_vsync();
        main_anim || sub_anim
    }

    pub fn owns_hwnd(&self, hwnd: HWND) -> bool {
        self.host.hwnd == hwnd || self.sub_host.hwnd == hwnd
    }

    pub fn hide_all(&mut self) {
        self.close_menu();
    }

    pub fn strip_inline_back_entries(items: &[ContextMenuEntry]) -> Vec<ContextMenuEntry> {
        let mut slice = items;
        if matches!(
            slice.first(),
            Some(ContextMenuEntry::Item {
                action: ContextMenuAction::SubmenuBack,
                ..
            })
        ) {
            slice = &slice[1..];
            if matches!(slice.first(), Some(ContextMenuEntry::Separator)) {
                slice = &slice[1..];
            }
        }
        slice.to_vec()
    }

    pub fn show(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        req: ContextMenuRequest,
        mon: &MonitorDesc,
        animate_open: bool,
    ) {
        self.close_submenu();
        self.host.begin_show_round();
        self.confirm = None;
        self.req = Some(req);
        self.parent_menu = None;
        self.hovered = None;
        self.pressed = None;
        self.selected_idx = None;
        self.scroll_y = 0.0;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg, mon);
        if !self.host.try_present_and_show(true, animate_open) {
            self.render(engine, cfg, mon);
            if !self.host.try_present_and_show(true, animate_open) {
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
        self.close_submenu();
        self.confirm = None;
        self.req = Some(req);
        self.parent_menu = None;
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
        self.host.sync_material(cfg);
        self.redraw(engine, cfg);
        self.present_after_redraw(engine, cfg);
        if self.sub_host.visible {
            self.sub_host.sync_material(cfg);
            self.redraw_submenu(engine, cfg);
            self.present_submenu_after_redraw(engine, cfg);
        }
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
        self.parent_menu = None;
        self.confirm = None;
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

    fn present_submenu_after_redraw(&mut self, engine: &RenderEngine, cfg: &Config) {
        if self.self_test_hidden {
            let _ = self.sub_host.surface.present_clean();
            return;
        }
        if !self.sub_host.try_present_and_show(false, false) {
            self.redraw_submenu(engine, cfg);
            if !self.sub_host.try_present_and_show(false, false) {
                self.sub_host.schedule_recover_retry();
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
        let (w, h, content_height) = Self::compute_dimensions(
            engine,
            &req.items,
            max_width.min(MENU_MAX_MAIN_WIDTH),
            max_height,
        );
        self.viewport_w = w;
        self.viewport_h = h;
        self.content_h = content_height as f32;
        self.last_mon = Some(mon.clone());
        self.host
            .set_size_and_place_menu(w, h, req.anchor, req.align_bottom, mon, cfg);
        self.redraw(engine, cfg);
    }

    fn redraw(&mut self, engine: &RenderEngine, cfg: &Config) {
        if self.confirm.is_some() {
            self.redraw_confirm(engine, cfg);
            return;
        }
        let Some(req) = self.req.as_ref() else {
            return;
        };
        let submenu_parent_hit = if self.sub_host.visible {
            self.sub_parent_hit_idx
        } else {
            None
        };
        let active_hit = self.selected_idx.or(self.hovered).or(submenu_parent_hit);
        Self::draw_menu_surface(
            &mut self.host,
            &mut self.icons,
            &mut self.surface_gen,
            &req.items,
            self.viewport_w,
            self.viewport_h,
            self.content_h,
            &mut self.scroll_y,
            &mut self.max_scroll,
            &mut self.hits,
            active_hit,
            self.pressed,
            submenu_parent_hit,
            engine,
            cfg,
        );
    }

    fn redraw_submenu(&mut self, engine: &RenderEngine, cfg: &Config) {
        if self.sub_items.is_empty() {
            return;
        }
        let active_hit = self.sub_selected_idx.or(self.sub_hovered);
        Self::draw_menu_surface(
            &mut self.sub_host,
            &mut self.icons,
            &mut self.sub_surface_gen,
            &self.sub_items,
            self.sub_viewport_w,
            self.sub_viewport_h,
            self.sub_content_h,
            &mut self.sub_scroll_y,
            &mut self.sub_max_scroll,
            &mut self.sub_hits,
            active_hit,
            self.sub_pressed,
            None,
            engine,
            cfg,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_menu_surface(
        host: &mut PopupHost,
        icons: &mut IconCache,
        surface_gen: &mut u64,
        items: &[ContextMenuEntry],
        viewport_w: i32,
        viewport_h: i32,
        content_h: f32,
        scroll_y: &mut f32,
        max_scroll: &mut f32,
        hits: &mut Vec<(HitRect, usize, bool)>,
        active_hit: Option<usize>,
        pressed_hit: Option<usize>,
        submenu_parent_hit: Option<usize>,
        engine: &RenderEngine,
        cfg: &Config,
    ) {
        let wf = viewport_w as f32;
        let hf = viewport_h as f32;
        let pal = host.flyout_palette(cfg);
        let dark = host.effective_dark(cfg);

        let clip_top = 4.0f32;
        let clip_bottom = (hf - 4.0).max(clip_top + 1.0);
        let view_h = (clip_bottom - clip_top).max(1.0);
        *max_scroll = (content_h - hf).max(0.0);
        *scroll_y = (*scroll_y).clamp(0.0, *max_scroll);

        hits.clear();
        if host.surface.device_generation != *surface_gen {
            *surface_gen = host.surface.device_generation;
            icons.clear();
        }
        host.begin_draw();
        host.draw_surface(wf, hf, pal.flyout_tint, &pal, cfg.effective_flyout_material());
        let dc = &host.surface.dc;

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

        let mut y = 6.0f32 - *scroll_y;
        let right_sb_pad = menu_scrollbar_gutter(content_h, hf);
        let row_width = (wf - 2.0 * MENU_ROW_MARGIN - right_sb_pad).max(0.0);

        for (idx, entry) in items.iter().enumerate() {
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
                        let row_hit_idx = hits.len();
                        let sw_w = MENU_SWITCH_WIDTH;
                        let sw_h = 18.0f32;
                        let sw_x = r.x + r.w - sw_w - MENU_SWITCH_INSET;
                        let sw_y = r.y + (r.h - sw_h) * 0.5;
                        let sw_hot = active_hit == Some(row_hit_idx + 1);
                        let row_hot = active_hit == Some(row_hit_idx);
                        if *checked {
                            let (bg, border) =
                                checked_row_colors(pal.accent, dark, false, row_hot || sw_hot);
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_PILL, bg);
                            stroke_round_rect(
                                dc,
                                r.x + 0.5,
                                r.y + 0.5,
                                r.w - 1.0,
                                r.h - 1.0,
                                crate::flyouts::ui::RADIUS_PILL,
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
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_PILL, pal.card_hover);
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
                            hits.push((HitRect::new(r.x, cy0, body_w, cy1 - cy0), idx, false));
                            hits.push((HitRect::new(sw_x - 4.0, cy0, r.x + r.w - (sw_x - 4.0), cy1 - cy0), idx, true));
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
                        let hit_idx = hits.len();
                        let is_hot = !disabled && active_hit == Some(hit_idx);
                        let is_pressed = !disabled && pressed_hit == Some(hit_idx);
                        if *checked && !disabled && !*danger {
                            let (bg, border) =
                                checked_row_colors(pal.accent, dark, is_pressed, is_hot);
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_PILL, bg);
                            stroke_round_rect(
                                dc,
                                r.x + 0.5,
                                r.y + 0.5,
                                r.w - 1.0,
                                r.h - 1.0,
                                crate::flyouts::ui::RADIUS_PILL,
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
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_PILL, bg);
                        } else if is_hot || (!disabled && submenu_parent_hit == Some(hit_idx)) {
                            let bg = if *danger {
                                pal.danger.with_alpha(0.16)
                            } else {
                                pal.card_hover
                            };
                            fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_PILL, bg);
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
                                if let Some(bmp) = icons.get_or_extract(dc, key, source_path, *hwnd) {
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
                                if let Some(bmp) = icons.get_or_extract_resource(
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

                        let opens_submenu = matches!(action, ContextMenuAction::OpenSubmenu(_));
                        if show_right_check || opens_submenu {
                            draw_text(
                                dc,
                                if opens_submenu { "\u{E76C}" } else { "\u{E73E}" },
                                &engine.fonts.icon_sm,
                                r.x + r.w - MENU_CHECK_WIDTH - MENU_CHECK_INSET,
                                r.y,
                                MENU_CHECK_WIDTH,
                                r.h,
                                if opens_submenu { fg } else { pal.accent },
                            );
                        }

                        let cy0 = r.y.max(clip_top);
                        let cy1 = (r.y + r.h).min(clip_bottom);
                        if cy1 > cy0 && !disabled {
                            hits.push((HitRect::new(r.x, cy0, r.w, cy1 - cy0), idx, false));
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
        if *max_scroll > 0.5 && content_h > view_h && track_h >= 6.0 {
            let max_s = (*max_scroll).max(1.0);
            let min_bar_h = 18.0f32.min(track_h);
            let bar_h = ((view_h / content_h) * view_h).clamp(min_bar_h, track_h);
            let bar_y = clip_top + (*scroll_y / max_s).clamp(0.0, 1.0) * (view_h - bar_h).max(0.0);
            fill_round_rect(dc, wf - 6.0, bar_y, 3.0, bar_h, 1.5, pal.pill_bg);
        }
    }

    fn build_confirm_body_layout(
        engine: &RenderEngine,
        body: &str,
        content_w: f32,
        max_body_h: f32,
    ) -> Option<(IDWriteTextLayout, f32)> {
        let wide: Vec<u16> = body.encode_utf16().collect();
        unsafe {
            let layout = engine
                .dwrite_factory
                .CreateTextLayout(&wide, &engine.fonts.body_wrap, content_w.max(1.0), max_body_h.max(1.0))
                .ok()?;
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK);
            if let Ok(sign) = engine.dwrite_factory.CreateEllipsisTrimmingSign(&engine.fonts.body_wrap) {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                let _ = layout.SetTrimming(&trimming, &sign);
            }
            let mut metrics = Default::default();
            let h = if layout.GetMetrics(&mut metrics).is_ok() {
                metrics.height.ceil().clamp(18.0, max_body_h.max(18.0))
            } else {
                36.0
            };
            Some((layout, h))
        }
    }

    fn render_confirm(&mut self, engine: &RenderEngine, cfg: &Config) {
        let (anchor, align_bottom, label, live_count) = {
            let Some(confirm) = self.confirm.as_ref() else {
                return;
            };
            (
                confirm.anchor,
                confirm.align_bottom,
                confirm.target.label.clone(),
                confirm.live_count,
            )
        };
        let Some(mon) = self.last_mon.clone() else {
            return;
        };
        let (max_w, max_h) = PopupHost::compute_clamped_viewport(i32::MAX, i32::MAX, &mon);
        let w = CONFIRM_WIDTH.min(max_w).max(220.min(max_w));
        let content_w = (w as f32 - 2.0 * CONFIRM_PAD_X).max(1.0);
        let fixed_h = CONFIRM_PAD_TOP
            + CONFIRM_HEADER_H
            + CONFIRM_BODY_GAP
            + CONFIRM_BTN_GAP_Y
            + CONFIRM_BTN_H
            + CONFIRM_PAD_BOTTOM;
        let max_body_h = (max_h as f32 - fixed_h).max(36.0);
        let lang = crate::i18n::Lang::resolve(cfg.language);
        let body = crate::i18n::format_end_task_confirm_body(lang, &label, live_count);
        let body_h = Self::build_confirm_body_layout(engine, &body, content_w, max_body_h)
            .map_or(36.0, |(_, h)| h);
        let h = ((fixed_h + body_h).ceil() as i32).min(max_h);
        self.viewport_w = w;
        self.viewport_h = h;
        self.content_h = h as f32;
        self.max_scroll = 0.0;
        self.scroll_y = 0.0;
        self.host
            .set_size_and_place_menu(w, h, anchor, align_bottom, &mon, cfg);
        self.redraw_confirm(engine, cfg);
    }

    fn redraw_confirm(&mut self, engine: &RenderEngine, cfg: &Config) {
        let Some(confirm) = self.confirm.as_ref() else {
            return;
        };
        let wf = self.viewport_w as f32;
        let hf = self.viewport_h as f32;
        let content_w = (wf - 2.0 * CONFIRM_PAD_X).max(1.0);
        let fixed_h = CONFIRM_PAD_TOP
            + CONFIRM_HEADER_H
            + CONFIRM_BODY_GAP
            + CONFIRM_BTN_GAP_Y
            + CONFIRM_BTN_H
            + CONFIRM_PAD_BOTTOM;
        let max_body_h = (hf - fixed_h).max(18.0);
        let lang = crate::i18n::Lang::resolve(cfg.language);
        let s = crate::i18n::strings(lang);
        let body = crate::i18n::format_end_task_confirm_body(
            lang,
            &confirm.target.label,
            confirm.live_count,
        );
        let body_layout = Self::build_confirm_body_layout(engine, &body, content_w, max_body_h);
        let body_h = body_layout.as_ref().map_or(max_body_h, |(_, h)| *h);
        let body_y = CONFIRM_PAD_TOP + CONFIRM_HEADER_H + CONFIRM_BODY_GAP;
        let btn_y = (body_y + body_h + CONFIRM_BTN_GAP_Y)
            .min((hf - CONFIRM_PAD_BOTTOM - CONFIRM_BTN_H).max(body_y));
        let left_w = ((content_w - CONFIRM_BTN_GAP_X) * 0.5).floor().max(1.0);
        let right_w = (content_w - left_w - CONFIRM_BTN_GAP_X).max(1.0);
        let confirm_rect = HitRect::new(CONFIRM_PAD_X, btn_y, left_w, CONFIRM_BTN_H);
        let cancel_rect = HitRect::new(
            CONFIRM_PAD_X + left_w + CONFIRM_BTN_GAP_X,
            btn_y,
            right_w,
            CONFIRM_BTN_H,
        );
        let focused = confirm.focused;
        let hovered = confirm.hovered;
        let pressed = confirm.pressed;
        if let Some(c) = self.confirm.as_mut() {
            c.confirm_rect = confirm_rect;
            c.cancel_rect = cancel_rect;
        }

        let pal = self.host.flyout_palette(cfg);
        let dark = self.host.effective_dark(cfg);
        self.host.begin_draw();
        self.host
            .draw_surface(wf, hf, pal.flyout_tint, &pal, cfg.effective_flyout_material());
        let dc = &self.host.surface.dc;

        // Warning icon badge
        fill_round_rect(
            dc,
            CONFIRM_PAD_X,
            CONFIRM_PAD_TOP,
            28.0,
            28.0,
            7.0,
            pal.danger.with_alpha(if dark { 0.18 } else { 0.12 }),
        );
        draw_text(
            dc,
            "\u{E7BA}",
            &engine.fonts.icon_md,
            CONFIRM_PAD_X,
            CONFIRM_PAD_TOP,
            28.0,
            28.0,
            pal.danger,
        );
        draw_text(
            dc,
            s.end_task_confirm_title,
            &engine.fonts.body_bold_left,
            CONFIRM_PAD_X + 38.0,
            CONFIRM_PAD_TOP,
            (content_w - 38.0).max(1.0),
            CONFIRM_HEADER_H,
            pal.text_primary,
        );

        if let Some((layout, _)) = body_layout.as_ref() {
            draw_text_layout(dc, layout, CONFIRM_PAD_X, body_y, pal.text_secondary);
        }

        // Confirm (critical red) button
        let confirm_hov = hovered == Some(ConfirmButton::Confirm);
        let confirm_press = pressed == Some(ConfirmButton::Confirm);
        let red_base = Rgba::new(209, 52, 56, 1.0);
        let confirm_bg = if confirm_press {
            Rgba::lerp(red_base, Rgba::new(0, 0, 0, 1.0), 0.16)
        } else if confirm_hov {
            Rgba::lerp(red_base, Rgba::new(255, 255, 255, 1.0), 0.10)
        } else {
            red_base
        };
        fill_round_rect(
            dc,
            confirm_rect.x,
            confirm_rect.y,
            confirm_rect.w,
            confirm_rect.h,
            crate::flyouts::ui::RADIUS_PILL,
            confirm_bg,
        );
        if focused == ConfirmButton::Confirm {
            stroke_round_rect(
                dc,
                confirm_rect.x + 0.75,
                confirm_rect.y + 0.75,
                (confirm_rect.w - 1.5).max(1.0),
                (confirm_rect.h - 1.5).max(1.0),
                (crate::flyouts::ui::RADIUS_PILL - 0.75).max(0.0),
                1.5,
                pal.text_primary.with_alpha(if dark { 0.85 } else { 0.65 }),
            );
        }
        draw_text(
            dc,
            s.end_task_confirm_ok,
            &engine.fonts.body_bold_center,
            confirm_rect.x,
            confirm_rect.y,
            confirm_rect.w,
            confirm_rect.h,
            Rgba::new(255, 255, 255, 0.98),
        );

        // Cancel button (default safe focus)
        let cancel_hov = hovered == Some(ConfirmButton::Cancel);
        let cancel_press = pressed == Some(ConfirmButton::Cancel);
        let cancel_bg = crate::flyouts::ui::card_fill(&pal, dark, cancel_hov, cancel_press);
        let cancel_focused = focused == ConfirmButton::Cancel;
        let cancel_border = if cancel_focused {
            pal.accent.with_alpha(0.85)
        } else {
            crate::flyouts::ui::card_border(&pal, dark, cancel_hov)
        };
        let cancel_bw = if cancel_focused { 1.5 } else { 1.0 };
        fill_round_rect(
            dc,
            cancel_rect.x,
            cancel_rect.y,
            cancel_rect.w,
            cancel_rect.h,
            crate::flyouts::ui::RADIUS_PILL,
            cancel_bg,
        );
        stroke_round_rect(
            dc,
            cancel_rect.x + cancel_bw * 0.5,
            cancel_rect.y + cancel_bw * 0.5,
            (cancel_rect.w - cancel_bw).max(1.0),
            (cancel_rect.h - cancel_bw).max(1.0),
            (crate::flyouts::ui::RADIUS_PILL - cancel_bw * 0.5).max(0.0),
            cancel_bw,
            cancel_border,
        );
        draw_text(
            dc,
            s.end_task_confirm_cancel,
            &engine.fonts.body_center,
            cancel_rect.x,
            cancel_rect.y,
            cancel_rect.w,
            cancel_rect.h,
            pal.text_primary,
        );
    }

    fn try_begin_end_task_confirm(
        &mut self,
        target: crate::taskbar::EndTaskTarget,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> Option<ContextMenuSideEffect> {
        if !cfg.confirm_end_task {
            return None;
        }
        let live_count = if self.self_test_hidden {
            target.windows.len()
        } else {
            crate::taskbar::count_live_end_task_targets(&target)
        };
        if live_count == 0 {
            return None;
        }
        let (anchor, align_bottom) = self
            .req
            .as_ref()
            .map(|r| (r.anchor, r.align_bottom))
            .or_else(|| self.parent_menu.as_ref().map(|(p, _)| (p.anchor, p.align_bottom)))
            .unwrap_or((POINT { x: self.host.x, y: self.host.y }, true));
        self.close_submenu();
        self.req = None;
        self.parent_menu = None;
        self.hits.clear();
        self.hovered = None;
        self.pressed = None;
        self.selected_idx = None;
        self.confirm = Some(ConfirmPromptState {
            anchor,
            align_bottom,
            target,
            live_count,
            focused: ConfirmButton::Cancel,
            hovered: None,
            pressed: None,
            confirm_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
            cancel_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
        });
        self.render_confirm(engine, cfg);
        self.present_after_redraw(engine, cfg);
        Some(ContextMenuSideEffect::None)
    }

    fn handle_confirm_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> ContextMenuSideEffect {
        match ev {
            PopupEvent::KeyDown(vk) if vk == VK_ESCAPE.0 => {
                self.close_menu();
                ContextMenuSideEffect::Dismissed
            }
            PopupEvent::KeyDown(vk)
                if vk == VK_LEFT.0
                    || vk == VK_RIGHT.0
                    || vk == VK_UP.0
                    || vk == VK_DOWN.0
                    || vk == VK_TAB.0 =>
            {
                if let Some(c) = self.confirm.as_mut() {
                    c.focused = match c.focused {
                        ConfirmButton::Confirm => ConfirmButton::Cancel,
                        ConfirmButton::Cancel => ConfirmButton::Confirm,
                    };
                    c.hovered = None;
                }
                self.redraw_confirm(engine, cfg);
                self.present_after_redraw(engine, cfg);
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_RETURN.0 || vk == VK_SPACE.0 => {
                let focused = self.confirm.as_ref().map(|c| c.focused);
                match focused {
                    Some(ConfirmButton::Confirm) => {
                        let target = self.confirm.take().map(|c| c.target);
                        self.close_menu();
                        if let Some(t) = target {
                            ContextMenuSideEffect::Execute(ContextMenuAction::EndAppTask(t))
                        } else {
                            ContextMenuSideEffect::Dismissed
                        }
                    }
                    _ => {
                        self.close_menu();
                        ContextMenuSideEffect::Dismissed
                    }
                }
            }
            PopupEvent::Move(x, y) => {
                let (nh, changed) = {
                    let Some(c) = self.confirm.as_mut() else {
                        return ContextMenuSideEffect::None;
                    };
                    let nh = c.hit_test(x, y);
                    let changed = nh != c.hovered;
                    if changed {
                        c.hovered = nh;
                    }
                    (nh, changed)
                };
                self.host
                    .set_cursor(if nh.is_some() { PopupCursor::Hand } else { PopupCursor::Arrow });
                if changed {
                    self.redraw_confirm(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Down(x, y) => {
                let changed = {
                    let Some(c) = self.confirm.as_mut() else {
                        return ContextMenuSideEffect::None;
                    };
                    let np = c.hit_test(x, y);
                    let changed = np != c.pressed;
                    if changed {
                        c.pressed = np;
                    }
                    changed
                };
                if changed {
                    self.redraw_confirm(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Up(x, y) => {
                let (pressed, hit) = {
                    let Some(c) = self.confirm.as_mut() else {
                        return ContextMenuSideEffect::None;
                    };
                    let pressed = c.pressed.take();
                    let hit = c.hit_test(x, y);
                    (pressed, hit)
                };
                if pressed.is_some() && pressed == hit {
                    match pressed {
                        Some(ConfirmButton::Confirm) => {
                            let target = self.confirm.take().map(|c| c.target);
                            self.close_menu();
                            if let Some(t) = target {
                                ContextMenuSideEffect::Execute(ContextMenuAction::EndAppTask(t))
                            } else {
                                ContextMenuSideEffect::Dismissed
                            }
                        }
                        Some(ConfirmButton::Cancel) => {
                            self.close_menu();
                            ContextMenuSideEffect::Dismissed
                        }
                        None => ContextMenuSideEffect::None,
                    }
                } else {
                    if pressed.is_some() {
                        self.redraw_confirm(engine, cfg);
                        self.present_after_redraw(engine, cfg);
                    }
                    ContextMenuSideEffect::None
                }
            }
            PopupEvent::Leave => {
                self.host.set_cursor(PopupCursor::Arrow);
                let changed = self
                    .confirm
                    .as_mut()
                    .is_some_and(|c| c.hovered.take().is_some() || c.pressed.take().is_some());
                if changed {
                    self.redraw_confirm(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            _ => ContextMenuSideEffect::None,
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
                let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                if self.sub_host.visible && (fg == self.sub_host.hwnd || cursor_in_hwnd(self.sub_host.hwnd)) {
                    return ContextMenuSideEffect::None;
                }
                self.close_menu();
                ContextMenuSideEffect::Dismissed
            }
            other if self.confirm.is_some() => self.handle_confirm_event(other, engine, cfg),
            PopupEvent::KeyDown(vk) if vk == VK_ESCAPE.0 => {
                self.close_menu();
                ContextMenuSideEffect::Dismissed
            }
            PopupEvent::KeyDown(vk) if vk == VK_LEFT.0 => {
                self.return_to_parent(engine, cfg);
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_DOWN.0 => {
                self.step_selection(engine, cfg, true);
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_UP.0 => {
                self.step_selection(engine, cfg, false);
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_RETURN.0 => {
                if let Some(hi) = self.selected_idx {
                    return self.activate_hit(hi, engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_RIGHT.0 => {
                if let Some(hi) = self.selected_idx.or(self.hovered) {
                    if let Some(ContextMenuEntry::Item {
                        action: ContextMenuAction::OpenSubmenu(items),
                        ..
                    }) = self.entry_at_hit(hi).cloned()
                    {
                        if !self.self_test_hidden && self.open_floating_submenu(hi, &items, engine, cfg) {
                            self.sub_selected_idx = (!self.sub_hits.is_empty()).then_some(0);
                            self.redraw_submenu(engine, cfg);
                            self.present_submenu_after_redraw(engine, cfg);
                            self.redraw(engine, cfg);
                            self.present_after_redraw(engine, cfg);
                            unsafe {
                                let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(
                                    self.sub_host.hwnd,
                                );
                            }
                            return ContextMenuSideEffect::None;
                        }
                        return self.activate_hit(hi, engine, cfg);
                    }
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Wheel(delta) => {
                if self.sub_host.visible {
                    self.close_submenu();
                    if self.max_scroll <= 0.5 {
                        self.redraw(engine, cfg);
                        self.present_after_redraw(engine, cfg);
                    }
                }
                if self.max_scroll > 0.5 {
                    let step = -(delta as f32 / 120.0) * 36.0;
                    let next = (self.scroll_y + step).clamp(0.0, self.max_scroll);
                    if (next - self.scroll_y).abs() > 0.1 {
                        self.scroll_y = next;
                        self.hovered = None;
                        self.selected_idx = None;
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
                if self.sub_host.visible && nh == self.sub_parent_hit_idx {
                    self.sub_aim_anchor = Some((x, y));
                    self.sub_aim_until = Some(Instant::now() + Duration::from_millis(360));
                    self.sub_pending_hover_hit = None;
                    self.sub_pending_close_at = None;
                    self.host.set_refresh_timer_interval(None);
                }
                if nh != self.hovered {
                    if let Some(hi) = nh {
                        if let Some(ContextMenuEntry::Item {
                            action: ContextMenuAction::OpenSubmenu(items),
                            ..
                        }) = self.entry_at_hit(hi).cloned()
                        {
                            self.sub_pending_hover_hit = None;
                            self.sub_pending_close_at = None;
                            self.host.set_refresh_timer_interval(None);
                            if !self.self_test_hidden && self.sub_parent_hit_idx != Some(hi) {
                                let _ = self.open_floating_submenu(hi, &items, engine, cfg);
                            }
                            if self.sub_host.visible {
                                self.sub_aim_anchor = Some((x, y));
                                self.sub_aim_until = Some(Instant::now() + Duration::from_millis(360));
                            }
                        } else if self.sub_host.visible {
                            let scale = self.host.scale.max(1.0);
                            let edge_x = if self.sub_host.x >= self.host.x {
                                (self.sub_host.x - self.host.x) as f32 / scale
                            } else {
                                (self.sub_host.x + self.sub_host.width - self.host.x) as f32 / scale
                            };
                            let edge_y0 = (self.sub_host.y - self.host.y) as f32 / scale - 8.0;
                            let edge_y1 = (self.sub_host.y + self.sub_host.height - self.host.y) as f32 / scale + 8.0;
                            let in_aim = self.sub_aim_anchor.is_some_and(|a| {
                                point_in_submenu_aim_triangle((x, y), a, edge_x, edge_y0, edge_y1)
                            }) && self.sub_aim_until.is_some_and(|u| Instant::now() <= u);
                            if in_aim {
                                if self.sub_pending_hover_hit != Some(hi) {
                                    self.sub_pending_hover_hit = Some(hi);
                                    self.sub_pending_close_at =
                                        Some(Instant::now() + Duration::from_millis(300));
                                    self.host.set_refresh_timer_interval(Some(50));
                                }
                                return ContextMenuSideEffect::None;
                            }
                            self.close_submenu();
                        }
                    }
                    // When nh is None (e.g. cursor in the outer margin heading toward sub_host),
                    // preserve sub_host so crossing the border never dismisses it.
                    self.hovered = nh;
                    self.selected_idx = None;
                    self.redraw(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::RefreshTick => {
                if !self.sub_items.is_empty() && (self.sub_host.visible || self.self_test_hidden) {
                    if let Some(deadline) = self.sub_pending_close_at {
                        if Instant::now() >= deadline {
                            if cursor_in_hwnd(self.sub_host.hwnd) {
                                self.sub_pending_hover_hit = None;
                                self.sub_pending_close_at = None;
                                self.host.set_refresh_timer_interval(None);
                            } else {
                                let next_hit = self.sub_pending_hover_hit.take();
                                self.close_submenu();
                                self.hovered = next_hit;
                                self.selected_idx = None;
                                self.redraw(engine, cfg);
                                if !self.self_test_hidden {
                                    self.present_after_redraw(engine, cfg);
                                }
                            }
                        }
                    } else {
                        self.host.set_refresh_timer_interval(None);
                    }
                } else {
                    self.sub_pending_hover_hit = None;
                    self.sub_pending_close_at = None;
                    self.host.set_refresh_timer_interval(None);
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
                let pressed = self.pressed.take();
                if let Some(hi) = self.hits.iter().position(|(r, _, _)| r.contains(x, y)) {
                    if pressed != Some(hi) && matches!(
                        self.entry_at_hit(hi),
                        Some(ContextMenuEntry::Item { action: ContextMenuAction::Power(_), .. })
                    ) {
                        self.redraw(engine, cfg);
                        self.present_after_redraw(engine, cfg);
                        return ContextMenuSideEffect::None;
                    }
                    return self.activate_hit(hi, engine, cfg);
                } else if pressed.is_some() {
                    self.redraw(engine, cfg);
                    self.present_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            _ => ContextMenuSideEffect::None,
        }
    }

    fn entry_at_hit(&self, hit: usize) -> Option<&ContextMenuEntry> {
        let (_, item, _) = self.hits.get(hit)?;
        self.req.as_ref()?.items.get(*item)
    }

    fn compute_step_target(
        items: &[ContextMenuEntry],
        hits: &[(HitRect, usize, bool)],
        selected_idx: Option<usize>,
        forward: bool,
        viewport_h: i32,
        scroll_y: f32,
        max_scroll: f32,
    ) -> Option<(usize, bool, f32)> {
        let mut targets = Vec::new();
        let mut top = 6.0;
        for (item, entry) in items.iter().enumerate() {
            let bottom = top + entry.height() as f32;
            match entry {
                ContextMenuEntry::Item { action, .. } if !matches!(action, ContextMenuAction::Noop) => {
                    targets.push((item, false, top, bottom));
                }
                ContextMenuEntry::ToggleItem { .. } => {
                    targets.push((item, false, top, bottom));
                    targets.push((item, true, top, bottom));
                }
                _ => {}
            }
            top = bottom;
        }
        if targets.is_empty() {
            return None;
        }
        let current = selected_idx
            .and_then(|hit| hits.get(hit))
            .and_then(|&(_, item, toggle)| {
                targets.iter().position(|&(row, switch, _, _)| row == item && switch == toggle)
            });
        let next = match (current, forward) {
            (Some(i), true) => (i + 1) % targets.len(),
            (Some(i), false) if i > 0 => i - 1,
            (_, true) => 0,
            (_, false) => targets.len() - 1,
        };
        let (item, toggle, top, bottom) = targets[next];
        let viewport_bottom = viewport_h as f32 - 4.0;
        let visible_scroll = if top < scroll_y + 4.0 {
            top - 4.0
        } else if bottom > scroll_y + viewport_bottom {
            bottom - viewport_bottom
        } else {
            scroll_y
        }
        .clamp(0.0, max_scroll);
        Some((item, toggle, visible_scroll))
    }

    fn step_selection(&mut self, engine: &RenderEngine, cfg: &Config, forward: bool) {
        let Some((item, toggle, visible_scroll)) = self.req.as_ref().and_then(|req| {
            Self::compute_step_target(
                &req.items,
                &self.hits,
                self.selected_idx,
                forward,
                self.viewport_h,
                self.scroll_y,
                self.max_scroll,
            )
        }) else {
            return;
        };
        if visible_scroll != self.scroll_y {
            self.scroll_y = visible_scroll;
            self.hovered = None;
            self.selected_idx = None;
            self.redraw(engine, cfg);
        }
        self.selected_idx = self.hits.iter().position(|&(_, row, switch)| row == item && switch == toggle);
        self.redraw(engine, cfg);
        self.present_after_redraw(engine, cfg);
    }

    fn close_submenu(&mut self) {
        self.sub_items.clear();
        self.sub_parent_hit_idx = None;
        self.sub_aim_anchor = None;
        self.sub_aim_until = None;
        self.sub_pending_hover_hit = None;
        self.sub_pending_close_at = None;
        self.host.set_refresh_timer_interval(None);
        self.sub_hits.clear();
        self.sub_hovered = None;
        self.sub_pressed = None;
        self.sub_selected_idx = None;
        self.sub_scroll_y = 0.0;
        self.sub_max_scroll = 0.0;
        self.sub_host.hide();
    }

    fn open_floating_submenu(
        &mut self,
        parent_hit_idx: usize,
        items: &[ContextMenuEntry],
        engine: &RenderEngine,
        cfg: &Config,
    ) -> bool {
        let Some(mon) = self.last_mon.clone() else {
            return false;
        };
        let Some((parent_rect, _, _)) = self.hits.get(parent_hit_idx).copied() else {
            return false;
        };
        let stripped = Self::strip_inline_back_entries(items);
        if stripped.is_empty() {
            return false;
        }
        let (max_w, max_h) = PopupHost::compute_clamped_viewport(i32::MAX, i32::MAX, &mon);
        let (w, h, content_h) = Self::compute_dimensions(
            engine,
            &stripped,
            max_w.min(MENU_MAX_SUB_WIDTH),
            max_h,
        );
        if !self.sub_host.set_size_and_place_submenu(
            w,
            h,
            &self.host,
            parent_rect.y,
            &mon,
            cfg,
        ) {
            self.close_submenu();
            return false;
        }
        self.sub_items = stripped;
        self.sub_parent_hit_idx = Some(parent_hit_idx);
        self.sub_viewport_w = w;
        self.sub_viewport_h = h;
        self.sub_content_h = content_h as f32;
        self.sub_scroll_y = 0.0;
        self.sub_hovered = None;
        self.sub_pressed = None;
        self.sub_selected_idx = None;
        self.sub_host.begin_show_round();
        self.redraw_submenu(engine, cfg);
        if self.self_test_hidden {
            let _ = self.sub_host.surface.present_clean();
            return true;
        }
        if !self.sub_host.try_present_and_show(false, cfg.animations_enabled) {
            self.redraw_submenu(engine, cfg);
            if !self.sub_host.try_present_and_show(false, cfg.animations_enabled) {
                self.sub_host.schedule_recover_retry();
            }
        }
        true
    }

    pub fn handle_sub_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> ContextMenuSideEffect {
        match ev {
            PopupEvent::AnimTick => {
                let _ = self.sub_host.tick_anim();
                ContextMenuSideEffect::None
            }
            PopupEvent::RecoverRedraw => {
                if self.sub_host.visible || self.sub_host.pending_show.is_some() {
                    let (act, anim) = self.sub_host.pending_show.unwrap_or((false, false));
                    self.redraw_submenu(engine, cfg);
                    let _ = self.sub_host.present_and_show(act, anim);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Deactivate => {
                let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                if self.host.visible && (fg == self.host.hwnd || cursor_in_hwnd(self.host.hwnd)) {
                    return ContextMenuSideEffect::None;
                }
                self.close_menu();
                ContextMenuSideEffect::Dismissed
            }
            PopupEvent::KeyDown(vk) if vk == VK_ESCAPE.0 || vk == VK_LEFT.0 => {
                self.close_submenu();
                self.redraw(engine, cfg);
                self.present_after_redraw(engine, cfg);
                if !self.self_test_hidden {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(
                            self.host.hwnd,
                        );
                    }
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_DOWN.0 => {
                self.step_sub_selection(engine, cfg, true);
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_UP.0 => {
                self.step_sub_selection(engine, cfg, false);
                ContextMenuSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_RETURN.0 => {
                if let Some(hi) = self.sub_selected_idx {
                    return self.activate_sub_hit(hi, engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Wheel(delta) => {
                if self.sub_max_scroll > 0.5 {
                    let step = -(delta as f32 / 120.0) * 36.0;
                    let next = (self.sub_scroll_y + step).clamp(0.0, self.sub_max_scroll);
                    if (next - self.sub_scroll_y).abs() > 0.1 {
                        self.sub_scroll_y = next;
                        self.sub_hovered = None;
                        self.sub_selected_idx = None;
                        self.redraw_submenu(engine, cfg);
                        self.present_submenu_after_redraw(engine, cfg);
                    }
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Down(x, y) => {
                let np = self
                    .sub_hits
                    .iter()
                    .position(|(r, _, _)| r.contains(x, y))
                    .filter(|&hi| {
                        let Some((_, item_idx, _)) = self.sub_hits.get(hi) else {
                            return false;
                        };
                        !matches!(
                            self.sub_items.get(*item_idx),
                            Some(ContextMenuEntry::Item {
                                action: ContextMenuAction::Noop,
                                ..
                            })
                        )
                    });
                if np != self.sub_pressed {
                    self.sub_pressed = np;
                    self.redraw_submenu(engine, cfg);
                    self.present_submenu_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Move(x, y) => {
                self.sub_aim_anchor = None;
                self.sub_aim_until = None;
                self.sub_pending_hover_hit = None;
                self.sub_pending_close_at = None;
                self.host.set_refresh_timer_interval(None);
                let nh = self.sub_hits.iter().position(|(r, _, _)| r.contains(x, y));
                let clickable = nh.is_some_and(|hi| {
                    let Some((_, item_idx, _)) = self.sub_hits.get(hi) else {
                        return false;
                    };
                    !matches!(
                        self.sub_items.get(*item_idx),
                        Some(ContextMenuEntry::Item {
                            action: ContextMenuAction::Noop,
                            ..
                        })
                    )
                });
                self.sub_host
                    .set_cursor(if clickable { PopupCursor::Hand } else { PopupCursor::Arrow });
                if nh != self.sub_hovered {
                    self.sub_hovered = nh;
                    self.sub_selected_idx = None;
                    self.redraw_submenu(engine, cfg);
                    self.present_submenu_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Leave => {
                self.sub_host.set_cursor(PopupCursor::Arrow);
                if self.sub_hovered.take().is_some() || self.sub_pressed.take().is_some() {
                    self.redraw_submenu(engine, cfg);
                    self.present_submenu_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            PopupEvent::Up(x, y) => {
                let pressed = self.sub_pressed.take();
                if let Some(hi) = self.sub_hits.iter().position(|(r, _, _)| r.contains(x, y)) {
                    if pressed != Some(hi)
                        && self
                            .sub_hits
                            .get(hi)
                            .and_then(|&(_, item_idx, _)| self.sub_items.get(item_idx))
                            .is_some_and(|entry| {
                                matches!(
                                    entry,
                                    ContextMenuEntry::Item {
                                        action: ContextMenuAction::Power(_),
                                        ..
                                    }
                                )
                            })
                    {
                        self.redraw_submenu(engine, cfg);
                        self.present_submenu_after_redraw(engine, cfg);
                        return ContextMenuSideEffect::None;
                    }
                    return self.activate_sub_hit(hi, engine, cfg);
                } else if pressed.is_some() {
                    self.redraw_submenu(engine, cfg);
                    self.present_submenu_after_redraw(engine, cfg);
                }
                ContextMenuSideEffect::None
            }
            _ => ContextMenuSideEffect::None,
        }
    }

    fn step_sub_selection(&mut self, engine: &RenderEngine, cfg: &Config, forward: bool) {
        let Some((item, toggle, visible_scroll)) = Self::compute_step_target(
            &self.sub_items,
            &self.sub_hits,
            self.sub_selected_idx,
            forward,
            self.sub_viewport_h,
            self.sub_scroll_y,
            self.sub_max_scroll,
        ) else {
            return;
        };
        if visible_scroll != self.sub_scroll_y {
            self.sub_scroll_y = visible_scroll;
            self.sub_hovered = None;
            self.sub_selected_idx = None;
            self.redraw_submenu(engine, cfg);
        }
        self.sub_selected_idx = self
            .sub_hits
            .iter()
            .position(|&(_, row, switch)| row == item && switch == toggle);
        self.redraw_submenu(engine, cfg);
        self.present_submenu_after_redraw(engine, cfg);
    }

    fn activate_sub_hit(
        &mut self,
        hit_idx: usize,
        engine: &RenderEngine,
        cfg: &Config,
    ) -> ContextMenuSideEffect {
        let Some((_, item_idx, is_toggle)) = self.sub_hits.get(hit_idx).copied() else {
            return ContextMenuSideEffect::None;
        };
        let action = match self.sub_items.get(item_idx) {
            Some(ContextMenuEntry::Item { action, .. }) => Some(action.clone()),
            Some(ContextMenuEntry::ToggleItem {
                primary_action,
                toggle_action,
                ..
            }) => Some(if is_toggle {
                toggle_action.clone()
            } else {
                primary_action.clone()
            }),
            _ => None,
        };
        match action {
            Some(ContextMenuAction::SubmenuBack) => {
                self.close_submenu();
                self.redraw(engine, cfg);
                self.present_after_redraw(engine, cfg);
                ContextMenuSideEffect::None
            }
            Some(act @ ContextMenuAction::ToggleImeProfile { .. }) => {
                ContextMenuSideEffect::Execute(act)
            }
            Some(ContextMenuAction::EndAppTask(target)) => {
                if let Some(eff) = self.try_begin_end_task_confirm(target.clone(), engine, cfg) {
                    return eff;
                }
                self.close_menu();
                ContextMenuSideEffect::Execute(ContextMenuAction::EndAppTask(target))
            }
            Some(act) => {
                if act.grants_external_foreground() {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                            windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                        );
                    }
                }
                self.close_menu();
                ContextMenuSideEffect::Execute(act)
            }
            None => ContextMenuSideEffect::None,
        }
    }

    fn close_menu(&mut self) {
        self.close_submenu();
        self.pressed = None;
        self.req = None;
        self.parent_menu = None;
        self.confirm = None;
        self.host.hide();
    }

    fn render_menu_page(&mut self, engine: &RenderEngine, cfg: &Config, scroll_y: f32) {
        self.hovered = None;
        self.pressed = None;
        self.selected_idx = None;
        self.scroll_y = scroll_y;
        if let Some(mon) = self.last_mon.clone() {
            self.render(engine, cfg, &mon);
            self.present_after_redraw(engine, cfg);
        }
    }

    fn return_to_parent(&mut self, engine: &RenderEngine, cfg: &Config) {
        if let Some((parent, scroll_y)) = self.parent_menu.take() {
            self.req = Some(parent);
            self.render_menu_page(engine, cfg, scroll_y);
        }
    }

    fn activate_hit(&mut self, hit_idx: usize, engine: &RenderEngine, cfg: &Config) -> ContextMenuSideEffect {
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
        match action {
            Some(ContextMenuAction::OpenSubmenu(items)) => {
                if self.sub_host.visible && self.sub_parent_hit_idx == Some(hit_idx) {
                    return ContextMenuSideEffect::None;
                }
                self.close_submenu();
                if let Some(parent) = self.req.take() {
                    self.req = Some(ContextMenuRequest {
                        anchor: parent.anchor,
                        align_bottom: parent.align_bottom,
                        items,
                    });
                    self.parent_menu = Some((parent, self.scroll_y));
                    self.render_menu_page(engine, cfg, 0.0);
                }
                ContextMenuSideEffect::None
            }
            Some(ContextMenuAction::SubmenuBack) => {
                self.return_to_parent(engine, cfg);
                ContextMenuSideEffect::None
            }
            Some(act @ ContextMenuAction::ToggleImeProfile { .. }) => ContextMenuSideEffect::Execute(act),
            Some(ContextMenuAction::EndAppTask(target)) => {
                if let Some(eff) = self.try_begin_end_task_confirm(target.clone(), engine, cfg) {
                    return eff;
                }
                self.close_menu();
                ContextMenuSideEffect::Execute(ContextMenuAction::EndAppTask(target))
            }
            Some(act) => {
                if act.grants_external_foreground() {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                            windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                        );
                    }
                }
                self.close_menu();
                ContextMenuSideEffect::Execute(act)
            }
            None => {
                self.close_menu();
                ContextMenuSideEffect::Dismissed
            }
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
        let mut menu = ModernContextMenu::new(&engine, 999, 9990, noop).expect("menu init");
        menu.req = Some(ContextMenuRequest {
            anchor: POINT { x: 100, y: 100 },
            align_bottom: true,
            items: vec![ContextMenuEntry::Item {
                label: "Batten Settings".to_string(),
                icon: MenuIcon::Glyph("\u{E713}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenFluentSettings(SettingsTab::Material),
            }],
        });
        menu.hits.push((HitRect::new(6.0, 6.0, 200.0, 36.0), 0, false));

        let eff = menu.activate_hit(0, &engine, &Config::default());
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
    fn win_x_power_submenu_is_reachable_on_a_short_display_and_requires_intent() {
        let engine = RenderEngine::new().expect("Win+X test renderer");
        let cfg = Config::default();
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 997, 9970, noop).expect("menu init");
        let mon = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 550, bottom: 300 },
            dpi: 96,
            is_primary: true,
            device_name: "TEST".into(),
            refresh_hz: 60,
        };
        let req = crate::flyouts::win_x::build_start_context_menu(
            POINT { x: 16, y: 280 },
            true,
            crate::i18n::Lang::EnUs,
            false,
        );
        menu.self_test_hidden = true;
        menu.last_mon = Some(mon.clone());
        menu.req = Some(req);
        menu.render(&engine, &cfg, &mon);

        for _ in 0..2 {
            menu.handle_event(PopupEvent::KeyDown(VK_UP.0), &engine, &cfg);
        }
        let parent_scroll = menu.scroll_y;
        assert!(parent_scroll > 0.0);
        assert!(matches!(
            menu.handle_event(PopupEvent::KeyDown(VK_RIGHT.0), &engine, &cfg),
            ContextMenuSideEffect::None
        ));
        assert!(menu.parent_menu.is_some());
        menu.handle_event(PopupEvent::KeyDown(VK_LEFT.0), &engine, &cfg);
        assert!(menu.parent_menu.is_none());
        assert_eq!(menu.scroll_y, parent_scroll);

        for vk in [VK_UP.0, VK_UP.0, VK_RIGHT.0, VK_UP.0, VK_UP.0] {
            menu.handle_event(PopupEvent::KeyDown(vk), &engine, &cfg);
        }
        let restart = menu.selected_idx.expect("restart is selected");
        let (rect, _, _) = menu.hits[restart];
        assert!(matches!(
            menu.handle_event(
                PopupEvent::Up(rect.x + 1.0, rect.y + 1.0), &engine, &cfg,
            ),
            ContextMenuSideEffect::None
        ));
        assert!(matches!(
            menu.handle_event(PopupEvent::KeyDown(VK_RETURN.0), &engine, &cfg),
            ContextMenuSideEffect::Execute(ContextMenuAction::Power(
                crate::native::power::PowerAction::Restart
            ))
        ));
        assert!(menu.req.is_none() && menu.parent_menu.is_none());
    }

    #[test]
    fn win_x_run_and_search_items_are_clickable_even_when_menu_scrolls() {
        let Ok(engine) = RenderEngine::new() else {
            return;
        };
        let cfg = Config::default();
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 996, 9960, noop).expect("menu init");
        let mon = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 550, bottom: 300 },
            dpi: 96,
            is_primary: true,
            device_name: "TEST".into(),
            refresh_hz: 60,
        };

        let find_hit_rect = |menu: &ModernContextMenu, target: crate::flyouts::win_x::SystemTool| {
            (0..menu.hits.len()).find_map(|hi| {
                match menu.entry_at_hit(hi) {
                    Some(ContextMenuEntry::Item {
                        action: ContextMenuAction::OpenSystemTool(tool),
                        ..
                    }) if *tool == target => Some(menu.hits[hi].0),
                    _ => None,
                }
            })
        };

        // 1. Scroll to bottom on a short screen and click Run.
        menu.self_test_hidden = true;
        menu.last_mon = Some(mon.clone());
        menu.req = Some(crate::flyouts::win_x::build_start_context_menu(
            POINT { x: 16, y: 280 },
            true,
            crate::i18n::Lang::EnUs,
            false,
        ));
        menu.render(&engine, &cfg, &mon);
        for _ in 0..4 {
            menu.handle_event(PopupEvent::KeyDown(VK_UP.0), &engine, &cfg);
        }
        assert!(menu.scroll_y > 0.0);
        let run_rect = find_hit_rect(&menu, crate::flyouts::win_x::SystemTool::Run)
            .expect("Run item should appear in visible hits when scrolled");
        menu.handle_event(PopupEvent::Down(run_rect.x + 2.0, run_rect.y + 2.0), &engine, &cfg);
        assert!(matches!(
            menu.handle_event(PopupEvent::Up(run_rect.x + 2.0, run_rect.y + 2.0), &engine, &cfg),
            ContextMenuSideEffect::Execute(ContextMenuAction::OpenSystemTool(
                crate::flyouts::win_x::SystemTool::Run
            ))
        ));
        assert!(menu.req.is_none());

        // 2. Reopen in ZhCn with battery tools present, scroll, and click Search.
        menu.last_mon = Some(mon.clone());
        menu.req = Some(crate::flyouts::win_x::build_start_context_menu(
            POINT { x: 16, y: 280 },
            true,
            crate::i18n::Lang::ZhCn,
            true,
        ));
        menu.render(&engine, &cfg, &mon);
        for _ in 0..5 {
            menu.handle_event(PopupEvent::KeyDown(VK_UP.0), &engine, &cfg);
        }
        let search_rect = find_hit_rect(&menu, crate::flyouts::win_x::SystemTool::Search)
            .expect("Search item should appear in visible hits when scrolled");
        menu.handle_event(PopupEvent::Down(search_rect.x + 2.0, search_rect.y + 2.0), &engine, &cfg);
        assert!(matches!(
            menu.handle_event(
                PopupEvent::Up(search_rect.x + 2.0, search_rect.y + 2.0),
                &engine,
                &cfg,
            ),
            ContextMenuSideEffect::Execute(ContextMenuAction::OpenSystemTool(
                crate::flyouts::win_x::SystemTool::Search
            ))
        ));
        assert!(menu.req.is_none());
    }

    #[test]
    fn toggle_ime_profile_keeps_menu_open_and_in_place_update_preserves_scroll() {
        let Ok(engine) = RenderEngine::new() else {
            return;
        };
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 998, 9980, noop).expect("menu init");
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
        let eff = menu.activate_hit(toggle_hit, &engine, &Config::default());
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
        let mut menu = ModernContextMenu::new(&engine, 999, 9990, noop).expect("menu init");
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

    #[test]
    fn strip_inline_back_entries_removes_back_and_separator_only() {
        let items = vec![
            ContextMenuEntry::Item {
                label: "Back".into(),
                icon: MenuIcon::Glyph("\u{E72B}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::SubmenuBack,
            },
            ContextMenuEntry::Separator,
            ContextMenuEntry::Item {
                label: "Properties".into(),
                icon: MenuIcon::Glyph("\u{E946}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::Noop,
            },
        ];
        let stripped = ModernContextMenu::strip_inline_back_entries(&items);
        assert_eq!(stripped.len(), 1);
        assert!(matches!(
            &stripped[0],
            ContextMenuEntry::Item { label, .. } if label == "Properties"
        ));
    }

    #[test]
    fn floating_submenu_pos_prefers_right_then_left_then_none() {
        let wa = RECT {
            left: 0,
            top: 0,
            right: 1200,
            bottom: 800,
        };
        let right = PopupHost::compute_floating_submenu_pos(100, 240, 300, 220, 180, 4, 4, wa)
            .expect("fits on right");
        assert_eq!(right.x, 344);
        assert_eq!(right.y, 300);

        let left = PopupHost::compute_floating_submenu_pos(920, 240, 700, 220, 180, 4, 4, wa)
            .expect("falls back to left");
        assert_eq!(left.x, 696);
        assert_eq!(left.y, 616);

        let narrow_wa = RECT {
            left: 0,
            top: 0,
            right: 360,
            bottom: 400,
        };
        assert!(PopupHost::compute_floating_submenu_pos(60, 240, 100, 220, 140, 4, 4, narrow_wa).is_none());
    }

    #[test]
    fn submenu_aim_triangle_protects_diagonal_sweep_and_rejects_vertical_move() {
        // Parent row hovered at (140, 260), floating submenu on right starting at x = 242, y = 240..360
        assert!(point_in_submenu_aim_triangle((185.0, 275.0), (140.0, 260.0), 242.0, 240.0, 360.0));
        assert!(point_in_submenu_aim_triangle((225.0, 330.0), (140.0, 260.0), 242.0, 240.0, 360.0));
        // Straight vertical move up/down onto neighboring items is NOT protected
        assert!(!point_in_submenu_aim_triangle((142.0, 225.0), (140.0, 260.0), 242.0, 240.0, 360.0));
        assert!(!point_in_submenu_aim_triangle((142.0, 310.0), (140.0, 260.0), 242.0, 240.0, 360.0));
        // Left-side submenu also works symmetrically
        assert!(point_in_submenu_aim_triangle((45.0, 290.0), (100.0, 260.0), -2.0, 240.0, 360.0));
    }

    #[test]
    fn moving_into_main_menu_edge_margin_keeps_submenu_alive() {
        let Ok(engine) = RenderEngine::new() else {
            return;
        };
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 996, 9960, noop).expect("menu init");
        menu.self_test_hidden = true;
        let mon = MonitorDesc {
            handle: 1,
            bounds: RECT { left: 0, top: 0, right: 1280, bottom: 720 },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 60,
        };
        let cfg = Config::default();
        menu.last_mon = Some(mon.clone());
        menu.req = Some(ContextMenuRequest {
            anchor: POINT { x: 200, y: 200 },
            align_bottom: false,
            items: vec![
                ContextMenuEntry::Item {
                    label: "Open".into(),
                    icon: MenuIcon::Glyph("\u{E737}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::Noop,
                },
                ContextMenuEntry::Item {
                    label: "More".into(),
                    icon: MenuIcon::Glyph("\u{E712}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenSubmenu(vec![ContextMenuEntry::Item {
                        label: "Properties".into(),
                        icon: MenuIcon::Glyph("\u{E946}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::ShowProperties(PathBuf::from("C:\\Windows\\notepad.exe")),
                    }]),
                },
            ],
        });
        menu.render(&engine, &cfg, &mon);
        assert!(menu.open_floating_submenu(0, &[ContextMenuEntry::Item {
            label: "Properties".into(),
            icon: MenuIcon::Glyph("\u{E946}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::ShowProperties(PathBuf::from("C:\\Windows\\notepad.exe")),
        }], &engine, &cfg));
        menu.hovered = Some(0);
        // Move cursor into the right 6px margin (outside hit rect, nh == None)
        let row_y = menu.hits[0].0.y + 10.0;
        let _ = menu.handle_event(PopupEvent::Move(menu.viewport_w as f32 - 2.0, row_y), &engine, &cfg);
        assert_eq!(menu.sub_parent_hit_idx, Some(0));
        assert!(!menu.sub_items.is_empty());
    }

    #[test]
    fn stalled_hover_on_other_row_closes_submenu_on_refresh_tick() {
        let Ok(engine) = crate::render::RenderEngine::new() else {
            return;
        };
        let engine = std::sync::Arc::new(engine);
        let cfg = Config::default();
        unsafe fn nop_cb(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 1, 2, nop_cb).expect("menu");
        menu.self_test_hidden = true;
        let mon = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 60,
        };
        menu.last_mon = Some(mon.clone());
        menu.req = Some(ContextMenuRequest {
            anchor: POINT { x: 200, y: 200 },
            align_bottom: false,
            items: vec![
                ContextMenuEntry::Item {
                    label: "More".into(),
                    icon: MenuIcon::Glyph("\u{E712}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::OpenSubmenu(vec![ContextMenuEntry::Item {
                        label: "Properties".into(),
                        icon: MenuIcon::Glyph("\u{E946}"),
                        danger: false,
                        checked: false,
                        action: ContextMenuAction::ShowProperties(PathBuf::from("C:\\Windows\\notepad.exe")),
                    }]),
                },
                ContextMenuEntry::Item {
                    label: "Other".into(),
                    icon: MenuIcon::Glyph("\u{E737}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::Noop,
                },
            ],
        });
        menu.render(&engine, &cfg, &mon);
        assert!(menu.open_floating_submenu(0, &[ContextMenuEntry::Item {
            label: "Properties".into(),
            icon: MenuIcon::Glyph("\u{E946}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::ShowProperties(PathBuf::from("C:\\Windows\\notepad.exe")),
        }], &engine, &cfg));
        menu.sub_pending_hover_hit = Some(1);
        menu.sub_pending_close_at = Some(Instant::now() - Duration::from_millis(10));
        let _ = menu.handle_event(PopupEvent::RefreshTick, &engine, &cfg);
        assert!(menu.sub_items.is_empty());
        assert_eq!(menu.hovered, Some(1));
    }

    #[test]
    fn grants_external_foreground_matches_launch_actions_only() {
        let jl = ContextMenuAction::LaunchJumpListItem(crate::taskbar::jumplist::JumpListLaunch {
            program: r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
            args: "--incognito".into(),
            working_dir: String::new(),
            target: String::new(),
            is_folder: false,
            aumid: None,
        });
        assert!(jl.grants_external_foreground());
        let entry = TaskbarEntry {
            key: "chrome.exe".into(),
            label: "Google Chrome".into(),
            pinned: None,
            windows: Vec::new(),
            icon_source: String::new(),
            icon_hwnd: 0,
            any_active: false,
            any_flashing: false,
        };
        assert!(ContextMenuAction::LaunchApp(entry).grants_external_foreground());
        assert!(ContextMenuAction::StartLaunch(PathBuf::from(r"C:\app.lnk")).grants_external_foreground());
        assert!(!ContextMenuAction::ToggleDnd.grants_external_foreground());
        assert!(!ContextMenuAction::OpenFluentSettings(SettingsTab::Material).grants_external_foreground());
        assert!(!ContextMenuAction::CloseAppWindows(vec![123]).grants_external_foreground());
    }

    fn sample_end_task_target(label: &str, count: usize) -> crate::taskbar::EndTaskTarget {
        crate::taskbar::EndTaskTarget {
            label: label.to_string(),
            windows: (0..count)
                .map(|i| crate::taskbar::EndTaskWindowIdentity {
                    hwnd: 1000 + i as isize,
                    pid: 2000 + i as u32,
                    image: r"c:\test\app.exe".to_string(),
                    creation_time: 123456 + i as u64,
                })
                .collect(),
        }
    }

    fn stage_end_task_menu(
        menu: &mut ModernContextMenu,
        engine: &RenderEngine,
        cfg: &Config,
        mon: &MonitorDesc,
        target: crate::taskbar::EndTaskTarget,
    ) -> HitRect {
        menu.last_mon = Some(mon.clone());
        menu.req = Some(ContextMenuRequest {
            anchor: POINT { x: 180, y: 500 },
            align_bottom: true,
            items: vec![ContextMenuEntry::Item {
                label: "结束任务".to_string(),
                icon: MenuIcon::Glyph("\u{E25B}"),
                danger: true,
                checked: false,
                action: ContextMenuAction::EndAppTask(target),
            }],
        });
        menu.render(engine, cfg, mon);
        menu.hits[0].0
    }

    #[test]
    fn end_task_confirm_defaults_to_cancel_and_dismisses_on_deactivate_escape_or_enter() {
        let Ok(engine) = RenderEngine::new() else {
            return;
        };
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 995, 9950, noop).expect("menu init");
        menu.self_test_hidden = true;
        let mon = MonitorDesc {
            handle: 1,
            bounds: RECT { left: 0, top: 0, right: 1280, bottom: 720 },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 60,
        };
        let cfg = Config {
            language: crate::config::LanguagePref::ZhCn,
            confirm_end_task: true,
            ..Config::default()
        };

        // 1. Clicking End Task enters confirmation card with Cancel focused; Enter cancels.
        let r = stage_end_task_menu(&mut menu, &engine, &cfg, &mon, sample_end_task_target("奇游电竞加速器", 1));
        assert!(matches!(menu.handle_event(PopupEvent::Down(r.x + 4.0, r.y + 4.0), &engine, &cfg), ContextMenuSideEffect::None));
        assert!(matches!(menu.handle_event(PopupEvent::Up(r.x + 4.0, r.y + 4.0), &engine, &cfg), ContextMenuSideEffect::None));
        let confirm = menu.confirm.as_ref().expect("confirm card should be open");
        assert_eq!(confirm.focused, ConfirmButton::Cancel);
        assert!(confirm.pressed.is_none(), "opening Up must not leave button pressed");
        assert!(matches!(menu.handle_event(PopupEvent::KeyDown(VK_RETURN.0), &engine, &cfg), ContextMenuSideEffect::Dismissed));
        assert!(menu.confirm.is_none());

        // 2. Deactivate auto-closes confirmation card.
        let r = stage_end_task_menu(&mut menu, &engine, &cfg, &mon, sample_end_task_target("奇游电竞加速器", 1));
        menu.handle_event(PopupEvent::Down(r.x + 4.0, r.y + 4.0), &engine, &cfg);
        menu.handle_event(PopupEvent::Up(r.x + 4.0, r.y + 4.0), &engine, &cfg);
        assert!(menu.confirm.is_some());
        assert!(matches!(menu.handle_event(PopupEvent::Deactivate, &engine, &cfg), ContextMenuSideEffect::Dismissed));
        assert!(menu.confirm.is_none());

        // 3. Escape auto-closes confirmation card.
        let r = stage_end_task_menu(&mut menu, &engine, &cfg, &mon, sample_end_task_target("奇游电竞加速器", 1));
        menu.handle_event(PopupEvent::Down(r.x + 4.0, r.y + 4.0), &engine, &cfg);
        menu.handle_event(PopupEvent::Up(r.x + 4.0, r.y + 4.0), &engine, &cfg);
        assert!(matches!(menu.handle_event(PopupEvent::KeyDown(VK_ESCAPE.0), &engine, &cfg), ContextMenuSideEffect::Dismissed));
        assert!(menu.confirm.is_none());
    }

    #[test]
    fn end_task_confirm_executes_only_on_explicit_confirm_and_skips_when_disabled() {
        let Ok(engine) = RenderEngine::new() else {
            return;
        };
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 994, 9940, noop).expect("menu init");
        menu.self_test_hidden = true;
        let mon = MonitorDesc {
            handle: 1,
            bounds: RECT { left: 0, top: 0, right: 1280, bottom: 720 },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 60,
        };
        let cfg = Config {
            language: crate::config::LanguagePref::ZhCn,
            confirm_end_task: true,
            ..Config::default()
        };

        // 1. Keyboard toggle focus to Confirm then Enter executes EndAppTask.
        let r = stage_end_task_menu(&mut menu, &engine, &cfg, &mon, sample_end_task_target("TestApp", 2));
        menu.handle_event(PopupEvent::Down(r.x + 4.0, r.y + 4.0), &engine, &cfg);
        menu.handle_event(PopupEvent::Up(r.x + 4.0, r.y + 4.0), &engine, &cfg);
        menu.handle_event(PopupEvent::KeyDown(VK_TAB.0), &engine, &cfg);
        assert_eq!(menu.confirm.as_ref().unwrap().focused, ConfirmButton::Confirm);
        assert!(matches!(
            menu.handle_event(PopupEvent::KeyDown(VK_RETURN.0), &engine, &cfg),
            ContextMenuSideEffect::Execute(ContextMenuAction::EndAppTask(t)) if t.windows.len() == 2
        ));
        assert!(menu.confirm.is_none());

        // 2. Up without prior Down inside confirm button must NOT execute.
        let r = stage_end_task_menu(&mut menu, &engine, &cfg, &mon, sample_end_task_target("TestApp", 1));
        menu.handle_event(PopupEvent::Down(r.x + 4.0, r.y + 4.0), &engine, &cfg);
        menu.handle_event(PopupEvent::Up(r.x + 4.0, r.y + 4.0), &engine, &cfg);
        let confirm_rect = menu.confirm.as_ref().unwrap().confirm_rect;
        assert!(matches!(
            menu.handle_event(
                PopupEvent::Up(confirm_rect.x + 4.0, confirm_rect.y + 4.0),
                &engine,
                &cfg,
            ),
            ContextMenuSideEffect::None
        ));
        assert!(menu.confirm.is_some());

        // 3. Explicit Down + Up inside confirm button executes EndAppTask.
        menu.handle_event(PopupEvent::Down(confirm_rect.x + 4.0, confirm_rect.y + 4.0), &engine, &cfg);
        assert!(matches!(
            menu.handle_event(
                PopupEvent::Up(confirm_rect.x + 4.0, confirm_rect.y + 4.0),
                &engine,
                &cfg,
            ),
            ContextMenuSideEffect::Execute(ContextMenuAction::EndAppTask(t)) if t.label == "TestApp"
        ));
        assert!(menu.confirm.is_none());

        // 4. confirm_end_task = false skips confirmation and executes immediately.
        let no_prompt_cfg = Config {
            confirm_end_task: false,
            ..cfg
        };
        let r = stage_end_task_menu(&mut menu, &engine, &no_prompt_cfg, &mon, sample_end_task_target("FastKill", 1));
        menu.handle_event(PopupEvent::Down(r.x + 4.0, r.y + 4.0), &engine, &no_prompt_cfg);
        assert!(matches!(
            menu.handle_event(PopupEvent::Up(r.x + 4.0, r.y + 4.0), &engine, &no_prompt_cfg),
            ContextMenuSideEffect::Execute(ContextMenuAction::EndAppTask(t)) if t.label == "FastKill"
        ));
        assert!(menu.confirm.is_none());
    }

    #[test]
    fn end_task_confirm_layout_is_valid_in_zh_and_en_for_long_names() {
        let Ok(engine) = RenderEngine::new() else {
            return;
        };
        unsafe fn noop(_: usize, _: PopupEvent) {}
        let mut menu = ModernContextMenu::new(&engine, 993, 9930, noop).expect("menu init");
        menu.self_test_hidden = true;
        let mon = MonitorDesc {
            handle: 1,
            bounds: RECT { left: 0, top: 0, right: 640, bottom: 360 },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".into(),
            refresh_hz: 60,
        };
        for lang in [crate::config::LanguagePref::ZhCn, crate::config::LanguagePref::EnUs] {
            for (name, count) in [
                ("奇游电竞加速器", 1),
                ("A Very Long Application Name That Should Wrap Gracefully Without Overflowing Controls", 5),
            ] {
                let cfg = Config {
                    language: lang,
                    confirm_end_task: true,
                    ..Config::default()
                };
                let r = stage_end_task_menu(&mut menu, &engine, &cfg, &mon, sample_end_task_target(name, count));
                menu.handle_event(PopupEvent::Down(r.x + 4.0, r.y + 4.0), &engine, &cfg);
                menu.handle_event(PopupEvent::Up(r.x + 4.0, r.y + 4.0), &engine, &cfg);
                let c = menu.confirm.as_ref().expect("confirm visible");
                let wf = menu.viewport_w as f32;
                let hf = menu.viewport_h as f32;
                assert!(c.confirm_rect.x >= 0.0 && c.confirm_rect.y >= 0.0);
                assert!(c.cancel_rect.x + c.cancel_rect.w <= wf + 0.5);
                assert!(c.confirm_rect.y + c.confirm_rect.h <= hf + 0.5);
                assert!(c.cancel_rect.y + c.cancel_rect.h <= hf + 0.5);
                assert!(c.confirm_rect.x + c.confirm_rect.w <= c.cancel_rect.x);
                menu.close_menu();
            }
        }
    }
}
