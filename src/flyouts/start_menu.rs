use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use windows::core::{PCWSTR, PWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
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
use crate::render::motion::{ease_out_cubic, Spring};
use crate::render::{
    draw_bitmap, draw_bitmap_rounded, draw_soft_shadow, draw_text, draw_text_clipped,
    draw_tooltip_bubble, draw_win11_search_icon, fill_rect, fill_round_rect,
    load_wallpaper_d2d_bitmap, stroke_round_rect, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::services::indexer::{
    current_unix_secs, format_installed_age, EntryKind, IndexStore, SearchEntry,
};
use crate::services::uninstall::AppUninstallTarget;
use crate::taskbar::{compute_target_scales, PinnedApp, TaskbarEntry};

mod native_pins;
mod app_list;
use super::app_icons::AppIcons;
use app_list::{AppLayout, DrawApps, Rows, Viewport};
pub(crate) use native_pins::pin_path_key;
use native_pins::NativeStartPins;

#[derive(Clone)]
enum StartAction {
    Launch(PathBuf),
    OpenFolder(PathBuf),
    ClearSearch,
    CloseLetterJump,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PowerConfirmKind {
    Restart,
    Shutdown,
}

fn resolve_start_context_target(
    power_menu_open: bool,
    power_confirm: Option<PowerConfirmKind>,
    hit_test: impl FnOnce() -> Option<RightTarget>,
) -> Option<RightTarget> {
    if power_menu_open || power_confirm.is_some() {
        return None;
    }
    hit_test()
}

pub enum StartSideEffect {
    None,
    OpenSettings,
    ToggleGridList,
    PickCustomShortcut,
    PinnedItemsChanged(Vec<StartShortcut>),
    ShowContextMenu(ContextMenuRequest),
    Power(PowerAction),
}

pub struct StartMenuFlyout {
    // Stop native pin notifications before PopupHost destroys the HWND.
    native_pin_source: NativeStartPins,
    pub host: PopupHost,
    native_pins: RefCell<Option<Vec<StartShortcut>>>,
    pending_pin_sync: bool,
    fallback_pins: RefCell<Option<FallbackPins>>,
    file_manager_override: OnceCell<Option<(String, String)>>,
    app_icons: AppIcons,
    app_layout: Option<Arc<AppLayout>>,
    recent_apps: Option<RecentApps>,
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
    letter_overlay: bool,
    letter_rail: Option<LetterRail>,
    letter_hovered: Option<char>,
    letter_hover_y: Option<f32>,
    letter_drag: Option<char>,
    letter_feedback: Option<LetterDragFeedback>,
    browse_scroll: Option<BrowseScroll>,
    browse_frame_pending: bool,
    home_scrollbar: Option<HomeScrollbar>,
    scrollbar_grab: Option<f32>,
    power_menu_open: bool,
    power_confirm: Option<PowerConfirmKind>,
    power_overlay_hits_start: Option<usize>,
    scroll_y: f32,
    apps_top_offset: f32,
    pending_scroll_to_all_apps: bool,
    max_scroll: f32,
    hits: Vec<(HitRect, StartAction)>,
    right_hits: Vec<(HitRect, RightTarget)>,
    pinned_tile_rects: Vec<(HitRect, usize)>,
    pinned_viewport_y: (f32, f32),
    pinned_scroll_limit: f32,
    drag_src: Option<usize>,
    drag_origin: (f32, f32),
    drag_cur: (f32, f32),
    drag_active: bool,
    drag_target: Option<usize>,
    hovered: Option<usize>,
    search_rect: HitRect,
    search_hovered: bool,
    last_anchor: POINT,
    last_mon: Option<MonitorDesc>,
}

pub(crate) struct StartPinEdit {
    fallback_items: Vec<StartShortcut>,
    local_only: Vec<StartShortcut>,
    order_base: Option<Vec<String>>,
    hidden_native: BTreeSet<String>,
}

impl StartPinEdit {
    pub(crate) fn apply(self, cfg: &mut Config) {
        cfg.start_pinned_customized = true;
        cfg.start_pinned_items = self.fallback_items;
        cfg.start_local_only_pins = self.local_only;
        cfg.start_pin_order_base = self.order_base;
        cfg.start_hidden_native_pins = self.hidden_native;
    }
}

pub(crate) type StartPinSnapshot = std::sync::Arc<std::sync::Mutex<Option<Vec<StartShortcut>>>>;

pub(crate) fn merge_start_pins(cfg: &Config, native: Option<&[StartShortcut]>) -> Vec<StartShortcut> {
    let Some(native) = native else {
        return cfg.start_pinned_items.clone();
    };
    let mut result: Vec<_> = native.iter()
        .filter(|item| !cfg.start_hidden_native_pins.contains(&pin_path_key(&item.path)))
        .cloned()
        .collect();
    let mut seen: HashSet<_> = result.iter().map(|item| pin_path_key(&item.path)).collect();
    result.extend(cfg.start_local_only_pins.iter().filter(|item| seen.insert(pin_path_key(&item.path))).cloned());
    if cfg.start_pin_order_base.as_ref().is_some_and(|base| {
        base.iter().cloned().eq(native.iter().map(|item| pin_path_key(&item.path)))
    }) {
        let order: std::collections::HashMap<_, _> = cfg.start_pinned_items.iter().enumerate()
            .map(|(i, item)| (pin_path_key(&item.path), i)).collect();
        result.sort_by_key(|item| order.get(&pin_path_key(&item.path)).copied().unwrap_or(usize::MAX));
    }
    result
}

fn edit_start_pins(
    cfg: &Config,
    native: Option<&[StartShortcut]>,
    desired: Vec<StartShortcut>,
    fallback: Option<&FallbackPins>,
) -> StartPinEdit {
    let order_base = native
        .map(|pins| pins.iter().map(|item| pin_path_key(&item.path)).collect())
        .or_else(|| cfg.start_pin_order_base.clone());
    let wanted: HashSet<_> = desired.iter().map(|item| pin_path_key(&item.path)).collect();
    let mut previously_local: HashSet<_> = cfg.start_local_only_pins.iter()
        .map(|item| pin_path_key(&item.path))
        .collect();
    let mut hidden_native = cfg.start_hidden_native_pins.clone();
    let mut baseline = HashSet::new();
    if let Some(base) = &order_base {
        hidden_native.extend(base.iter().cloned());
        hidden_native.retain(|key| !wanted.contains(key));
        baseline.extend(base.iter().cloned());
    } else {
        // Before the first native export, existing fallback entries have unknown ownership.
        baseline.extend(cfg.start_pinned_items.iter().map(|item| pin_path_key(&item.path)));
        if let Some(fallback) = fallback.filter(|cache| cache.source == cfg.start_pinned_items) {
            for (source, resolved) in fallback.source.iter().zip(&fallback.resolved) {
                let resolved_key = pin_path_key(&resolved.path);
                if previously_local.contains(&pin_path_key(&source.path)) {
                    previously_local.insert(resolved_key.clone());
                }
                baseline.insert(resolved_key);
            }
        }
    }
    let local_only = desired.iter()
        .filter(|item| {
            let key = pin_path_key(&item.path);
            previously_local.contains(&key) || !baseline.contains(&key)
        })
        .cloned()
        .collect();
    StartPinEdit { fallback_items: desired, local_only, order_base, hidden_native }
}

struct FallbackPins {
    index_gen: u64,
    apps: Arc<[SearchEntry]>,
    source: Vec<StartShortcut>,
    resolved: Vec<StartShortcut>,
}

pub(crate) fn matching_taskbar_pin(pins: &[StartShortcut], entry: &TaskbarEntry) -> Option<usize> {
    let mut paths = vec![pin_path_key(&entry.icon_source)];
    if let Some(pin) = &entry.pinned {
        paths.push(pin_path_key(&pin.target_exe));
        paths.push(pin_path_key(&pin.lnk_path.to_string_lossy()));
        if let Some(id) = &pin.app_user_model_id {
            paths.push(pin_path_key(&format!("appsfolder:{id}")));
        }
    }
    for window in &entry.windows {
        paths.push(pin_path_key(&window.exe_path));
        if let Some(id) = &window.app_user_model_id {
            paths.push(pin_path_key(&format!("appsfolder:{id}")));
        }
    }
    pins.iter().position(|pin| !pin.path.is_empty() && paths.contains(&pin_path_key(&pin.path))).or_else(|| {
        let mut matching = pins.iter().enumerate().filter(|(_, pin)| pin.name.eq_ignore_ascii_case(&entry.label));
        let (index, _) = matching.next()?;
        matching.next().is_none().then_some(index)
    })
}

#[derive(Clone, Copy)]
struct LetterSection {
    initial: char,
    offset: f32,
}

const BROWSE_HEADER_HEIGHT: f32 = 38.0;
const HOME_SECTION_GAP: f32 = 18.0;
const HOME_RECENT_STEP: f32 = 50.0;

struct HomeLayout {
    pinned_end: f32,
    recent_columns: usize,
    apps_heading: f32,
}

impl HomeLayout {
    fn new(width: f32, pinned_rows: usize, pinned_step: f32, recent: Option<usize>) -> Self {
        let pinned_end = BROWSE_HEADER_HEIGHT + (pinned_rows as f32 * pinned_step).max(52.0);
        let recent_columns = if width >= 680.0 { 3 } else { 2 };
        let recent_height = match recent {
            None => 0.0,
            Some(0) => 28.0 + 38.0,
            Some(count) => 28.0 + count.div_ceil(recent_columns) as f32 * HOME_RECENT_STEP + 20.0,
        };
        Self { pinned_end, recent_columns, apps_heading: pinned_end + HOME_SECTION_GAP + recent_height }
    }

    fn apps_top(&self) -> f32 { self.apps_heading + app_list::HEADER_HEIGHT }

    fn pinned_scroll_limit(&self, viewport: Viewport) -> f32 {
        (self.pinned_end - viewport.height()).max(0.0)
    }

    fn max_scroll(&self, viewport: Viewport, apps: &AppLayout, rows: Rows) -> f32 {
        let end = if apps.height(rows) > 0.0 { self.apps_top() + apps.height(rows) } else { self.apps_heading };
        (end - viewport.height()).max(0.0)
    }
}

#[derive(Clone, Copy)]
struct HomeScrollbar {
    track: HitRect,
    thumb: HitRect,
}

impl HomeScrollbar {
    fn new(x: f32, view: Viewport, offset: f32, max: f32) -> Self {
        let height = view.height();
        let thumb_h = (height * height / (height + max)).clamp(18.0f32.min(height * 0.75), height * 0.95);
        let thumb_top = view.top + (height - thumb_h) * (offset / max);
        Self {
            track: HitRect::new(x - 5.0, view.top, 13.0, height),
            thumb: HitRect::new(x, thumb_top, 3.0, thumb_h),
        }
    }

    fn offset(self, pointer_y: f32, grab: f32, max: f32) -> f32 {
        let travel = (self.track.h - self.thumb.h).max(0.01);
        ((pointer_y - grab - self.track.y) / travel).clamp(0.0, 1.0) * max
    }
}

struct LetterRail {
    rect: HitRect,
    hit_rect: HitRect,
    sections: Vec<LetterSection>,
}

impl LetterRail {
    fn new(x: f32, y: f32, height: f32, sections: Vec<LetterSection>) -> Option<Self> {
        if sections.is_empty() || height <= 0.0 {
            return None;
        }
        let rect = HitRect::new(x, y, 18.0, height.min(18.0 * sections.len() as f32));
        Some(Self {
            rect,
            hit_rect: rect,
            sections,
        })
    }

    fn with_hit_x(mut self, left: f32, right: f32) -> Self {
        self.hit_rect = HitRect::new(left, self.rect.y, (right - left).max(1.0), self.rect.h);
        self
    }

    fn row_height(&self) -> f32 {
        self.rect.h / self.sections.len() as f32
    }

    fn section_at(&self, y: f32) -> LetterSection {
        let row = ((y - self.rect.y) / self.row_height()).floor() as usize;
        self.sections[row.min(self.sections.len() - 1)]
    }

    fn clamp_pointer(&self, y: f32) -> f32 {
        let margin = self.row_height() * 0.5;
        y.clamp(self.rect.y + margin, self.rect.y + self.rect.h - margin)
    }
}

struct LetterDragFeedback {
    letter: char,
    position: Spring,
    opened: Instant,
    released: Option<Instant>,
    last_frame: Instant,
}

impl LetterDragFeedback {
    const ENTER_SECS: f32 = 0.16;
    const EXIT_SECS: f32 = 0.24;

    fn new(letter: char, y: f32) -> Self {
        let now = Instant::now();
        Self {
            letter,
            position: Spring::new(y, 0.17, 0.05),
            opened: now,
            released: None,
            last_frame: now,
        }
    }

    fn release(&mut self) {
        self.released.get_or_insert_with(Instant::now);
    }

    fn is_released(&self) -> bool {
        self.released.is_some()
    }

    fn step(&mut self, now: Instant) -> (bool, bool) {
        let entering = self.last_frame.duration_since(self.opened).as_secs_f32() < Self::ENTER_SECS;
        let previous = self.position.value;
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        let spring_moving = self.position.step(dt);
        if let Some(released_at) = self.released {
            let fading = now.duration_since(released_at).as_secs_f32() < Self::EXIT_SECS;
            return (true, fading);
        }
        let moving = spring_moving || now.duration_since(self.opened).as_secs_f32() < Self::ENTER_SECS;
        (entering || (self.position.value - previous).abs() > 0.001, moving)
    }

    fn entrance(&self, animations: bool) -> f32 {
        if animations { ease_out_cubic(self.opened.elapsed().as_secs_f32() / Self::ENTER_SECS) } else { 1.0 }
    }

    fn opacity(&self, animations: bool) -> f32 {
        match self.released {
            None => 1.0,
            Some(_) if !animations => 0.0,
            Some(released_at) => {
                1.0 - ease_out_cubic((released_at.elapsed().as_secs_f32() / Self::EXIT_SECS).clamp(0.0, 1.0))
            }
        }
    }
}

fn draw_scaled_letter(
    dc: &ID2D1DeviceContext,
    initial: char,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    rect: HitRect,
    color: Rgba,
    scale: f32,
) {
    let letter = initial.to_string();
    if (scale - 1.0).abs() < 0.002 {
        draw_text_clipped(dc, &letter, font, rect.x, rect.y, rect.w, rect.h, color);
        return;
    }
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    unsafe {
        let mut prev = Matrix3x2::default();
        dc.GetTransform(&mut prev);
        dc.SetTransform(&Matrix3x2 {
            M11: scale,
            M12: 0.0,
            M21: 0.0,
            M22: scale,
            M31: cx * (1.0 - scale),
            M32: cy * (1.0 - scale),
        });
        draw_text_clipped(dc, &letter, font, rect.x, rect.y, rect.w, rect.h, color);
        dc.SetTransform(&prev);
    }
}

#[derive(Clone, Copy)]
enum ScrollTarget {
    Offset(f32),
    Letter(char),
}

#[derive(Clone, Copy)]
struct BrowseScroll {
    target: ScrollTarget,
    last_frame: Instant,
}

impl BrowseScroll {
    fn step(&mut self, from: f32, to: f32, now: Instant) -> (f32, bool) {
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        let remaining = (to - from) * (-38.0 * dt).exp();
        if remaining.abs() <= 0.55 { (to, false) } else { (to - remaining, true) }
    }

    fn letter(self) -> Option<char> {
        match self.target { ScrollTarget::Letter(ch) => Some(ch), ScrollTarget::Offset(_) => None }
    }
}

struct RecentApps {
    source: Arc<[SearchEntry]>,
    minute: u64,
    days: u32,
    items: Vec<SearchEntry>,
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

fn dragged_pin(tiles: &[StartShortcut], source_slot: Option<usize>, active: bool) -> Option<&StartShortcut> {
    tiles.get(source_slot.filter(|_| active)?)
}

fn pinned_tile_content<'a>(
    item: &'a StartShortcut,
    file_manager: Option<&'a (String, String)>,
    native_explorer_name: Option<&'a str>,
) -> (&'a str, &'a str) {
    if !is_file_explorer_shortcut_path(&item.path) {
        return (&item.path, &item.name);
    }
    let is_default_name = item.name.eq_ignore_ascii_case("file explorer") || item.name == "文件资源管理器";
    let (icon, explorer_name) = match file_manager {
        Some((exe_path, display_name)) => (exe_path.as_str(), Some(display_name.as_str())),
        None => (item.path.as_str(), native_explorer_name),
    };
    let name = explorer_name.filter(|_| is_default_name).unwrap_or(&item.name);
    (icon, name)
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

fn pinned_tile_row_height(layout: StartMenuLayout) -> f32 {
    match layout {
        StartMenuLayout::Compact => 76.0,
        StartMenuLayout::Standard => 82.0,
        StartMenuLayout::Spacious => 86.0,
    }
}

fn start_menu_side_padding(layout: StartMenuLayout, width: f32) -> f32 {
    let preferred: f32 = match layout {
        StartMenuLayout::Compact => 24.0,
        StartMenuLayout::Standard => 42.0,
        StartMenuLayout::Spacious => 48.0,
    };
    preferred.min((width * 0.07).max(12.0))
}

pub fn compute_start_menu_layout_ex(
    cfg: &Config,
    has_recent: bool,
    _show_all: bool,
    mon: Option<&MonitorDesc>,
) -> (i32, i32, usize, usize, f32) {
    let pref_cols = cfg.start_pinned_cols.clamp(4, 8);
    let rows = cfg.start_pinned_rows.clamp(2, 4);
    let pref_w = match cfg.start_menu_layout {
        StartMenuLayout::Compact => match pref_cols {
            7 => 660,
            8 => 720,
            6 => 600,
            _ => 560,
        },
        StartMenuLayout::Standard => 784,
        StartMenuLayout::Spacious => 848,
    };
    let show_recent = cfg.start_show_recent;
    let raw_recent_h: f32 = if show_recent {
        if has_recent { 154.0 } else { 82.0 }
    } else {
        0.0
    };
    let row_h = pinned_tile_row_height(cfg.start_menu_layout) as usize;
    let search_chrome = if cfg.start_show_search_bar { 0i32 } else { 48 };
    let base_h = match cfg.start_menu_layout {
        StartMenuLayout::Compact => 272,
        StartMenuLayout::Standard => 434,
        StartMenuLayout::Spacious => 486,
    };
    let min_h = base_h + rows * row_h;
    let content_h = 208 + rows * row_h + raw_recent_h as usize;
    let pref_h = ((min_h.max(content_h).min(780) as i32) - search_chrome).max(390);
    let (w, h) = if let Some(m) = mon {
        PopupHost::compute_clamped_viewport(pref_w, pref_h, m)
    } else {
        (pref_w, pref_h)
    };
    let side_pad = start_menu_side_padding(cfg.start_menu_layout, w as f32);
    let min_cell = if cfg.start_menu_layout == StartMenuLayout::Compact { 82.0 } else { 87.0 };
    let max_fit_cols = (((w as f32 - 2.0 * side_pad) / min_cell).floor() as usize).clamp(3, 8);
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
        let host = PopupHost::new_with_search(engine, "BattenStartMenu", 640, 640, tag, cb)?;
        let surface_gen = host.surface.device_generation;
        let mut app_icons = AppIcons::new();
        app_icons.sync_device_generation(surface_gen);
        let native_pin_source = NativeStartPins::new(host.hwnd);
        native_pin_source.refresh();
        Ok(Self {
            native_pin_source,
            host,
            native_pins: RefCell::new(None),
            pending_pin_sync: false,
            fallback_pins: RefCell::new(None),
            file_manager_override: OnceCell::new(),
            app_icons,
            app_layout: None,
            recent_apps: None,
            surface_gen,
            index_gen: 0,
            user_avatar: None,
            query: String::new(),
            search_selected: 0,
            search_scroll: 0,
            search_vis_cap: 6,
            search: CachedSearch::default(),
            search_visible_count: 0,
            search_presented_ok: false,
            letter_overlay: false,
            letter_rail: None,
            letter_hovered: None,
            letter_hover_y: None,
            letter_drag: None,
            letter_feedback: None,
            browse_scroll: None,
            browse_frame_pending: false,
            home_scrollbar: None,
            scrollbar_grab: None,
            power_menu_open: false,
            power_confirm: None,
            power_overlay_hits_start: None,
            scroll_y: 0.0,
            apps_top_offset: 0.0,
            pending_scroll_to_all_apps: false,
            max_scroll: 0.0,
            hits: Vec::new(),
            right_hits: Vec::new(),
            pinned_tile_rects: Vec::new(),
            pinned_viewport_y: (0.0, 0.0),
            pinned_scroll_limit: 0.0,
            drag_src: None,
            drag_origin: (0.0, 0.0),
            drag_cur: (0.0, 0.0),
            drag_active: false,
            drag_target: None,
            hovered: None,
            search_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
            search_hovered: false,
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
        self.show_inner(engine, cfg, index, pinned, anchor, mon, true);
    }

    pub fn show_preview(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        index: &IndexStore,
        pinned: &[PinnedApp],
        anchor: POINT,
        mon: &MonitorDesc,
    ) {
        if self.host.visible {
            self.last_anchor = anchor;
            self.last_mon = Some(mon.clone());
            self.render(engine, cfg, index, pinned);
            self.present_after_render(engine, cfg, index, pinned, false, false);
        } else {
            self.show_inner(engine, cfg, index, pinned, anchor, mon, false);
        }
    }

    pub fn sync_preview_default_view(&mut self, default_all_apps: bool) {
        if default_all_apps {
            self.pending_scroll_to_all_apps = true;
        } else {
            self.pending_scroll_to_all_apps = false;
            self.scroll_y = 0.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn show_inner(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        index: &IndexStore,
        pinned: &[PinnedApp],
        anchor: POINT,
        mon: &MonitorDesc,
        activate: bool,
    ) {
        self.host.begin_show_round();
        self.end_pin_drag();
        self.fallback_pins.get_mut().take();
        self.file_manager_override.take();
        self.native_pin_source.refresh();
        self.query.clear();
        self.host.clear_search_edit();
        self.search_selected = 0;
        self.search_scroll = 0;
        self.search_visible_count = 0;
        self.search_presented_ok = false;
        self.pending_scroll_to_all_apps = cfg.start_default_all_apps;
        self.letter_overlay = false;
        self.end_letter_drag();
        self.end_scrollbar_drag();
        self.letter_hovered = None;
        self.letter_hover_y = None;
        self.browse_scroll = None;
        self.browse_frame_pending = false;
        self.power_menu_open = false;
        self.power_confirm = None;
        self.power_overlay_hits_start = None;
        self.scroll_y = 0.0;
        self.apps_top_offset = 0.0;
        self.max_scroll = 0.0;
        self.hovered = None;
        self.pinned_viewport_y = (0.0, 0.0);
        self.host.set_refresh_timer_interval(None);
        self.search_hovered = false;
        self.last_anchor = anchor;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg, index, pinned);
        self.present_after_render(engine, cfg, index, pinned, activate, cfg.animations_enabled);
    }

    pub fn warm_backdrop(&mut self, cfg: &Config, mon: &MonitorDesc) {
        let (w, h, _, _, _) = compute_start_menu_layout_ex(cfg, cfg.start_show_recent, false, Some(mon));
        self.host.warm_backdrop(w, h, mon, cfg);
    }

    pub fn prefetch_pinned_icons(&mut self, cfg: &Config, index: &IndexStore) {
        if self.host.visible {
            return;
        }
        let tiles = self.pins_for_current_snapshot(cfg, index);
        let has_native = self.native_pins.borrow().is_some();
        let file_manager = if !has_native
            && tiles.iter().any(|item| is_file_explorer_shortcut_path(&item.path))
        {
            self.file_manager_override
                .get_or_init(|| detect_file_manager_override().map(|ov| (ov.exe_path, ov.display_name)))
                .as_ref()
        } else {
            None
        };
        let mut paths: Vec<PathBuf> = tiles
            .iter()
            .take(24)
            .map(|item| {
                let (icon_src, _) = pinned_tile_content(item, file_manager, None);
                PathBuf::from(icon_src)
            })
            .collect();
        if cfg.start_show_recent {
            let now_secs = current_unix_secs();
            let is_zh = Lang::resolve(cfg.language) == Lang::ZhCn;
            let recent_apps = self.recent_apps(cfg, index, now_secs);
            for rec in build_recommended_items(cfg, index, &recent_apps, now_secs, is_zh)
                .into_iter()
                .take(6)
            {
                paths.push(rec.path);
            }
        }
        self.app_icons.prefetch(paths);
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

    fn sync_native_pins(&self) -> bool {
        if self.drag_src.is_some() {
            return false;
        }
        let pins = self.native_pin_source.snapshot();
        let mut current = self.native_pins.borrow_mut();
        if *current == pins {
            return false;
        }
        *current = pins;
        true
    }

    pub fn effective_pinned(&self, cfg: &Config, index: &IndexStore) -> Vec<StartShortcut> {
        self.sync_native_pins();
        self.pins_for_current_snapshot(cfg, index)
    }

    fn pins_for_current_snapshot(&self, cfg: &Config, index: &IndexStore) -> Vec<StartShortcut> {
        let native = self.native_pins.borrow();
        if native.is_some() {
            return merge_start_pins(cfg, native.as_deref());
        }
        let mut fallback = self.fallback_pins.borrow_mut();
        if let Some(cache) = fallback.as_ref() {
            if cache.index_gen == index.generation
                && Arc::ptr_eq(&cache.apps, &index.apps)
                && cache.source == cfg.start_pinned_items
            {
                return cache.resolved.clone();
            }
        }
        let source = merge_start_pins(cfg, None);
        let resolved = source.iter().cloned()
            .map(|item| resolve_live_start_shortcut(item, &index.apps))
            .collect::<Vec<_>>();
        *fallback = Some(FallbackPins {
            index_gen: index.generation,
            apps: Arc::clone(&index.apps),
            source,
            resolved: resolved.clone(),
        });
        resolved
    }

    pub(crate) fn native_pin_snapshot(&self) -> StartPinSnapshot {
        self.native_pin_source.shared_snapshot()
    }

    pub(crate) fn edit_pins(&self, cfg: &Config, desired: Vec<StartShortcut>) -> StartPinEdit {
        self.sync_native_pins();
        edit_start_pins(cfg, self.native_pins.borrow().as_deref(), desired, self.fallback_pins.borrow().as_ref())
    }

    fn reset_surface_resources(&mut self) -> bool {
        let generation = self.host.surface.device_generation;
        if generation == self.surface_gen {
            return false;
        }
        self.surface_gen = generation;
        self.app_icons.sync_device_generation(generation);
        self.user_avatar = None;
        true
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config, index: &IndexStore, _pinned: &[PinnedApp]) {
        self.search_presented_ok = false;
        if self.sync_native_pins() {
            self.hovered = None;
        }
        let now_secs = current_unix_secs();
        let lang = Lang::resolve(cfg.language);
        let is_zh = lang == Lang::ZhCn;
        let s = strings(lang);
        let recent_apps = self.recent_apps(cfg, index, now_secs);
        let recommended_items = if cfg.start_show_recent {
            build_recommended_items(cfg, index, &recent_apps, now_secs, is_zh)
        } else {
            Vec::new()
        };
        let (w, h, cols, _rows, _recent_h) = compute_start_menu_layout_ex(
            cfg,
            !recommended_items.is_empty(),
            false,
            self.last_mon.as_ref(),
        );
        if let Some(mon) = &self.last_mon {
            self.host.set_size_and_place(w, h, self.last_anchor, mon, true, cfg);
        }

        let pal = self.host.flyout_palette(cfg);
        self.hits.clear();
        self.power_overlay_hits_start = None;
        self.right_hits.clear();
        self.pinned_tile_rects.clear();
        self.letter_rail = None;
        self.home_scrollbar = None;

        self.reset_surface_resources();
        if index.generation != self.index_gen || self.app_layout.is_none() {
            self.index_gen = index.generation;
            self.file_manager_override.take();
            let prev_apps = self.app_layout.as_ref().map(|layout| Arc::clone(&layout.apps));
            let apps_changed = prev_apps
                .as_ref()
                .is_some_and(|apps| !Arc::ptr_eq(apps, &index.apps));
            if let Some(old_apps) = prev_apps.filter(|_| apps_changed) {
                let mut current_installed: std::collections::HashMap<&Path, u64> =
                    std::collections::HashMap::with_capacity(index.apps.len());
                for app in index.apps.iter() {
                    current_installed.insert(app.path.as_path(), app.installed_secs);
                }
                let changed_paths: Vec<PathBuf> = old_apps
                    .iter()
                    .filter(|old| {
                        current_installed.get(old.path.as_path()).copied() != Some(old.installed_secs)
                    })
                    .map(|old| old.path.clone())
                    .collect();
                if !changed_paths.is_empty() {
                    self.app_icons.evict_paths(&changed_paths);
                }
            }
            self.app_icons.sync_index_generation(index.generation, apps_changed);
        }
        if self.app_layout.as_ref().is_none_or(|layout| !Arc::ptr_eq(&layout.apps, &index.apps)) {
            self.app_layout = Some(Arc::new(AppLayout::new(Arc::clone(&index.apps))));
        }
        let layout = Arc::clone(self.app_layout.as_ref().expect("app layout initialized"));
        self.app_icons.collect(&self.host.surface.dc);
        self.app_icons.begin_frame();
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
        let dc = &self.host.surface.dc.clone();
        let side_pad = start_menu_side_padding(cfg.start_menu_layout, wf);

        let compact_y = hf < 280.0;
        let dark = self.host.effective_dark(cfg);
        let search_focused = !self.host.visible || self.host.search_has_focus();
        let mut y = if cfg.start_show_search_bar || !self.query.is_empty() || self.host.search_is_composing() {
            let sr_y = if compact_y { 10.0 } else { 24.0 };
            let sr_h = if compact_y { 28.0 } else { 36.0 };
            let sr = HitRect::new(side_pad, sr_y, wf - side_pad * 2.0, sr_h);
            self.search_rect = sr;
            let search_bg = crate::flyouts::draw_fluent_search_box(
                dc,
                sr,
                sr.h * 0.5,
                dark,
                search_focused,
                self.search_hovered,
                &pal,
            );
            let search_icon_col = if !self.query.is_empty() || self.search_hovered || search_focused {
                pal.accent
            } else {
                pal.text_secondary
            };
            draw_win11_search_icon(dc, sr.x + 20.0, sr.y + sr.h * 0.5, 14.0, search_icon_col);
            let text_x = sr.x + 40.0;
            let text_max_w = (sr.w - 78.0).max(24.0);
            self.host.configure_search(
                Some(HitRect::new(text_x, sr.y, text_max_w, sr.h)),
                lang, pal.text_primary, search_bg, s.start_menu_search_hint,
            );
            if !self.query.is_empty() {
                let r_clr = HitRect::new(sr.x + sr.w - 32.0, sr.y + (sr.h - 26.0).max(2.0) * 0.5, 26.0, 26.0);
                if self.hovered == Some(self.hits.len()) {
                    fill_round_rect(dc, r_clr.x, r_clr.y, r_clr.w, r_clr.h, 13.0, pal.card_hover);
                }
                draw_text(dc, "\u{E711}", &engine.fonts.icon_xs, r_clr.x, r_clr.y, r_clr.w, r_clr.h, pal.text_secondary);
                self.hits.push((r_clr, StartAction::ClearSearch));
            }
            sr_y + sr_h + if compact_y { 6.0 } else { 26.0 }
        } else {
            self.search_rect = HitRect::new(0.0, 0.0, 0.0, 0.0);
            self.host.configure_search(
                None, lang, pal.text_primary, pal.flyout_tint, s.start_menu_search_hint,
            );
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
                    let cw = (wf - side_pad * 2.0).max(1.0);
                    fill_round_rect(dc, side_pad, y, cw, 44.0, 8.0, pal.card_active);
                    stroke_round_rect(dc, side_pad + 0.5, y + 0.5, cw - 1.0, 43.0, 8.0, 1.0, pal.border);
                    draw_text_clipped(
                        dc,
                        &format!("= {val}"),
                        &engine.fonts.title_md,
                        side_pad + 14.0,
                        y,
                        (cw - 28.0).max(1.0),
                        44.0,
                        pal.accent,
                    );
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
                let rr = HitRect::new(side_pad, y, (wf - side_pad * 2.0).max(1.0), 46.0);
                let hov = self.hovered == Some(self.hits.len());
                let sel = si == self.search_selected;
                if sel {
                    let (bg, bd) = crate::flyouts::ui::selection_surface(&pal, dark, hov);
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, crate::flyouts::ui::RADIUS_CONTROL, bg);
                    stroke_round_rect(dc, rr.x + 0.5, rr.y + 0.5, rr.w - 1.0, rr.h - 1.0, crate::flyouts::ui::RADIUS_CONTROL, 1.0, bd);
                } else if hov {
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, crate::flyouts::ui::RADIUS_CONTROL, crate::flyouts::ui::card_fill(&pal, dark, true, false));
                    stroke_round_rect(dc, rr.x + 0.5, rr.y + 0.5, rr.w - 1.0, rr.h - 1.0, crate::flyouts::ui::RADIUS_CONTROL, 1.0, crate::flyouts::ui::card_border(&pal, dark, true));
                } else {
                    fill_round_rect(dc, rr.x, rr.y, rr.w, rr.h, crate::flyouts::ui::RADIUS_CONTROL, pal.card_bg);
                }

                if entry.kind != EntryKind::Setting {
                    if let Some(bmp) = self.app_icons.get(&entry.path) {
                        draw_bitmap(dc, &bmp, D2D_RECT_F { left: rr.x + 10.0, top: rr.y + 9.0, right: rr.x + 38.0, bottom: rr.y + 37.0 });
                    } else {
                        let g = match entry.kind {
                            EntryKind::App => "\u{E737}",
                            EntryKind::Folder => "\u{E8B7}",
                            EntryKind::File => "\u{E8A5}",
                            EntryKind::Setting => "\u{E713}",
                        };
                        draw_text(dc, g, &engine.fonts.icon_md, rr.x + 8.0, rr.y, 28.0, rr.h, pal.accent);
                    }
                } else {
                    draw_text(dc, "\u{E713}", &engine.fonts.icon_md, rr.x + 8.0, rr.y, 28.0, rr.h, pal.accent);
                }
                draw_text_clipped(dc, &entry.name, &engine.fonts.body_bold, rr.x + 48.0, rr.y + 5.0, rr.w - 60.0, 19.0, pal.text_primary);
                draw_text_clipped(dc, &entry.subtitle, &engine.fonts.caption, rr.x + 48.0, rr.y + 24.0, rr.w - 60.0, 16.0, pal.text_secondary);
                if entry.kind != EntryKind::Setting {
                    let target = if entry.kind == EntryKind::App {
                        RightTarget::AllApp(entry.name.clone(), entry.path.clone())
                    } else {
                        RightTarget::FileOrFolder(entry.name.clone(), entry.path.clone())
                    };
                    self.right_hits.push((rr, target));
                }
                self.hits.push((rr, StartAction::Launch(entry.path.clone())));
                y += 52.0;
            }
        } else {
            self.search_visible_count = 0;
            let body = Viewport { top: y, bottom: (footer_top - 6.0).max(y + 1.0) };
            self.pinned_viewport_y = (body.top, body.bottom);
            if self.letter_overlay {
                draw_text(
                    dc,
                    s.all_apps,
                    &engine.fonts.title_md,
                    side_pad + 4.0,
                    y,
                    180.0,
                    26.0,
                    pal.text_primary,
                );
                let back_w = (engine.measure_text_width(s.start_back_to_pinned, &engine.fonts.caption_bold, 120.0, 26.0) + 34.0)
                    .clamp(68.0, 124.0);
                let r_back = HitRect::new(wf - side_pad - back_w, y, back_w, 26.0);
                let hov_back = self.hovered == Some(self.hits.len());
                fill_round_rect(dc, r_back.x, r_back.y, r_back.w, r_back.h, crate::flyouts::ui::RADIUS_CONTROL, crate::flyouts::ui::card_fill(&pal, dark, hov_back, false));
                stroke_round_rect(dc, r_back.x + 0.5, r_back.y + 0.5, r_back.w - 1.0, r_back.h - 1.0, crate::flyouts::ui::RADIUS_CONTROL, 1.0, crate::flyouts::ui::card_border(&pal, dark, hov_back));
                draw_text(dc, "\u{E76B}", &engine.fonts.icon_xs, r_back.x + 8.0, r_back.y, 12.0, r_back.h, pal.text_primary);
                draw_text(dc, s.start_back_to_pinned, &engine.fonts.caption_bold, r_back.x + 18.0, r_back.y, r_back.w - 24.0, r_back.h, pal.text_primary);
                if let Some(hit) = body.clip(r_back) { self.hits.push((hit, StartAction::CloseLetterJump)); }

                y += BROWSE_HEADER_HEIGHT;
                self.max_scroll = 0.0;
                let content_top = y;
                let clip_bottom = (footer_top - 6.0).max(content_top + 1.0);
                let view_h = (clip_bottom - content_top).max(1.0);
                let available: BTreeSet<char> = index.apps.iter().map(|a| a.initial).collect();
                let mut letters: Vec<char> = ('A'..='Z').collect();
                letters.push('#');
                let lcols = 7usize;
                let bw = (wf - side_pad * 2.0) / lcols as f32;
                let row_step = ((view_h - 6.0).max(0.0) / 4.0).min(64.0);
                let btn_h = (row_step - 4.0).max(row_step * 0.72);
                unsafe {
                    dc.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: (side_pad - 4.0).max(0.0),
                            top: content_top,
                            right: (wf - side_pad + 4.0).min(wf),
                            bottom: clip_bottom,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                }
                for (i, ch) in letters.into_iter().enumerate() {
                    let r = i / lcols;
                    let c = i % lcols;
                    let lr = HitRect::new(
                        side_pad + c as f32 * bw + 4.0,
                        content_top + 6.0 + r as f32 * row_step,
                        bw - 8.0,
                        btn_h,
                    );
                    let Some(hit) = clip_hit_y(lr, content_top, clip_bottom) else {
                        continue;
                    };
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
                    if has_any && lr.h > 1.0 {
                        stroke_round_rect(dc, lr.x + 0.5, lr.y + 0.5, lr.w - 1.0, lr.h - 1.0, 8.0, 1.0, pal.border);
                    }
                    draw_text_clipped(
                        dc,
                        &ch.to_string(),
                        &engine.fonts.title_md_center,
                        lr.x,
                        lr.y,
                        lr.w,
                        lr.h,
                        if has_any { pal.accent } else { pal.text_secondary },
                    );
                    if has_any {
                        self.hits.push((hit, StartAction::JumpToLetter(ch)));
                    }
                }
                unsafe {
                    dc.PopAxisAlignedClip();
                }
            } else {
                let tile_step = pinned_tile_row_height(cfg.start_menu_layout);
                let app_rows = if cfg.start_all_apps_grid { Rows::Grid } else { Rows::List };
                let has_rail = !layout.apps.is_empty();
                let home_right_pad = if has_rail { side_pad.max(38.0) } else { side_pad };
                let home_content_w = (wf - side_pad - home_right_pad).max(1.0);
                let tiles = self.pins_for_current_snapshot(cfg, index);
                let home = HomeLayout::new(wf, tiles.len().div_ceil(cols), tile_step,
                    cfg.start_show_recent.then_some(recommended_items.len()));
                self.apps_top_offset = home.apps_top();
                self.max_scroll = home.max_scroll(body, &layout, app_rows);
                if std::mem::take(&mut self.pending_scroll_to_all_apps) && !layout.apps.is_empty() {
                    self.scroll_y = home.apps_heading.clamp(0.0, self.max_scroll);
                }
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
                y -= self.scroll_y;
                body.push_clip(dc, 0.0, if has_rail { (wf - 34.0).max(side_pad) } else { wf });
                let home_origin = y;
                if y + 26.0 > body.top {
                    draw_text(
                        dc,
                        s.pinned_apps,
                        &engine.fonts.title_md,
                        side_pad + 4.0,
                        y,
                        180.0,
                        26.0,
                        pal.text_primary,
                    );
                    let r_add = HitRect::new(wf - home_right_pad - 28.0, y, 28.0, 26.0);
                    let hov_add = self.hovered == Some(self.hits.len());
                    fill_round_rect(dc, r_add.x, r_add.y, r_add.w, r_add.h, 6.0, if hov_add { pal.card_hover } else { pal.card_bg });
                    stroke_round_rect(dc, r_add.x + 0.5, r_add.y + 0.5, r_add.w - 1.0, r_add.h - 1.0, 6.0, 1.0, pal.border);
                    draw_text(dc, "\u{E710}", &engine.fonts.icon_xs, r_add.x, r_add.y, r_add.w, r_add.h, pal.text_primary);
                    if let Some(hit) = body.clip(r_add) { self.hits.push((hit, StartAction::AddShortcut)); }
                }
                y += BROWSE_HEADER_HEIGHT;

                let content_top = y;
                let tile_row_h = tile_step;
                let tile_box_h = tile_row_h - 6.0;
                let pinned_end = home_origin + home.pinned_end;
                self.pinned_scroll_limit = home.pinned_scroll_limit(body);

                let cell_w = home_content_w / cols as f32;
                self.pinned_tile_rects.extend((0..tiles.len()).filter_map(|i| {
                    let r = i / cols;
                    let c = i % cols;
                    let rect = HitRect::new(side_pad + c as f32 * cell_w + 4.0, content_top + r as f32 * tile_row_h, cell_w - 8.0, tile_box_h);
                    body.clip(rect).map(|visible| (visible, i))
                }));
                if self.drag_active { self.update_drag_target_for_point(self.drag_cur.0, self.drag_cur.1); }
                let has_native = self.native_pins.borrow().is_some();
                let file_manager = if !has_native && tiles.iter().any(|item| is_file_explorer_shortcut_path(&item.path)) {
                    self.file_manager_override
                        .get_or_init(|| detect_file_manager_override().map(|ov| (ov.exe_path, ov.display_name)))
                        .as_ref()
                } else {
                    None
                };
                let explorer_name = has_native.then_some(s.ctx_file_explorer);
                let dragged_preview = dragged_pin(&tiles, self.drag_src, self.drag_active)
                    .map(|item| pinned_tile_content(item, file_manager, explorer_name))
                    .map(|(src, name)| (src.to_owned(), name.to_owned()));
                if tiles.is_empty() {
                    let label = if is_zh {
                        "暂无固定应用。点击 + 添加快捷方式。"
                    } else {
                        "No pinned apps. Select + to add a shortcut."
                    };
                    draw_text_clipped(
                        dc, label, &engine.fonts.caption, side_pad + 4.0, content_top,
                        (home_content_w - 8.0).max(1.0), 36.0, pal.text_secondary,
                    );
                }
                let recent_name_set: HashSet<String> =
                    recent_apps.iter().map(|a| a.name.to_lowercase()).collect();
                let recent_path_set: HashSet<String> = recent_apps
                    .iter()
                    .map(|a| a.path.to_string_lossy().replace('/', "\\").to_lowercase())
                    .collect();
                for (i, item) in tiles.iter().enumerate() {
                    let r = i / cols;
                    let c = i % cols;
                    let ax = side_pad + c as f32 * cell_w + 4.0;
                    let ay = content_top + r as f32 * tile_row_h;
                    let ar = HitRect::new(ax, ay, cell_w - 8.0, tile_box_h);
                    let Some(car) = body.clip(ar) else { continue };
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

                    if !is_drag_src {
                        let (icon_src, display_name) = pinned_tile_content(item, file_manager, explorer_name);
                        let ico_sz = if cfg.start_menu_layout == StartMenuLayout::Spacious { 34.0 } else { 30.0 };
                        if let Some(bmp) = self.app_icons.get(Path::new(icon_src)) {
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
                        draw_text_clipped(
                            dc,
                            display_name,
                            &engine.fonts.start_pinned_label,
                            ar.x + 1.0,
                            ar.y + 12.0 + ico_sz,
                            ar.w - 2.0,
                            (ar.h - 12.0 - ico_sz).max(20.0),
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
                    self.right_hits.push((car, RightTarget::PinnedTile(i, item.name.clone(), pb.clone())));
                    self.hits.push((car, StartAction::Launch(pb)));
                }
                if cfg.start_show_recent {
                    let rec_hdr_y = pinned_end + HOME_SECTION_GAP;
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
                    if recommended_items.is_empty() {
                        draw_text(
                            dc,
                            s.start_recent_empty,
                            &engine.fonts.caption,
                            side_pad + 4.0,
                            rec_list_top,
                            (home_content_w - 8.0).max(1.0),
                            30.0,
                            pal.text_secondary,
                        );
                    } else {
                        let rec_cols = home.recent_columns;
                        let col_gap = 16.0;
                        let rec_col_w = ((home_content_w - col_gap * (rec_cols - 1) as f32) / rec_cols as f32).max(80.0);
                        let rec_row_h = 44.0;
                        for (ri, rec) in recommended_items.iter().enumerate() {
                            let rc = ri % rec_cols;
                            let rr = ri / rec_cols;
                            let rx = side_pad + rc as f32 * (rec_col_w + col_gap);
                            let ry = rec_list_top + rr as f32 * HOME_RECENT_STEP;
                            let rect = HitRect::new(rx, ry, rec_col_w, rec_row_h);
                            let Some(hit) = body.clip(rect) else { continue };
                            let hov = self.hovered == Some(self.hits.len());
                            if hov {
                                fill_round_rect(dc, rect.x, rect.y, rect.w, rect.h, 8.0, pal.card_hover);
                            }
                            if let Some(bmp) = self.app_icons.get(&rec.path) {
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
                            draw_text_clipped(
                                dc,
                                &rec.name,
                                &engine.fonts.body,
                                rect.x + 40.0,
                                rect.y + 4.0,
                                (rect.w - 48.0).max(20.0),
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
                            let rt = if rec.is_new_app {
                                    RightTarget::AllApp(rec.name.clone(), rec.path.clone())
                                } else {
                                    RightTarget::FileOrFolder(rec.name.clone(), rec.path.clone())
                                };
                            self.right_hits.push((hit, rt));
                            self.hits.push((hit, StartAction::Launch(rec.path.clone())));
                        }
                    }
                }

                if !layout.apps.is_empty() {
                    let heading = home_origin + home.apps_heading;
                    if heading + 26.0 > body.top && heading < body.bottom {
                        draw_text(dc, s.all_apps, &engine.fonts.title_md, side_pad + 4.0, heading, 180.0, 26.0, pal.text_primary);
                        let gl_lbl = if cfg.start_all_apps_grid { s.view_list } else { s.view_grid };
                        let gl_w = (engine.measure_text_width(gl_lbl, &engine.fonts.caption_bold, 120.0, 26.0) + 18.0)
                            .clamp(58.0, 84.0);
                        let r_gl = HitRect::new(wf - home_right_pad - gl_w, heading, gl_w, 26.0);
                        let hov_gl = self.hovered == Some(self.hits.len());
                        fill_round_rect(dc, r_gl.x, r_gl.y, r_gl.w, r_gl.h, 6.0, if hov_gl { pal.card_hover } else { pal.card_bg });
                        stroke_round_rect(dc, r_gl.x + 0.5, r_gl.y + 0.5, r_gl.w - 1.0, r_gl.h - 1.0, 6.0, 1.0, pal.border);
                        draw_text(dc, gl_lbl, &engine.fonts.caption_bold, r_gl.x, r_gl.y, r_gl.w, r_gl.h, pal.text_primary);
                        if let Some(hit) = body.clip(r_gl) { self.hits.push((hit, StartAction::ToggleGridList)); }
                    }
                    DrawApps {
                        dc, engine, palette: &pal, strings: s, cfg, now_secs, viewport: body,
                        x: side_pad, width: home_content_w, rows: app_rows,
                        hovered: self.hovered, icons: &mut self.app_icons, hits: &mut self.hits,
                        right_hits: &mut self.right_hits,
                    }.groups(&layout, home_origin + home.apps_top());
                }
                unsafe { dc.PopAxisAlignedClip(); }
                if has_rail {
                    let sections = layout.letter_sections(app_rows, home.apps_top());
                    if let Some(rail) = LetterRail::new(wf - 26.0, body.top, body.height() - 4.0, sections)
                        .map(|rail| rail.with_hit_x(wf - 34.0, wf))
                    {
                        self.render_letter_rail(dc, engine, cfg, &pal, rail, body.top, body.bottom, body.height());
                    }
                } else if self.max_scroll > 0.5 {
                    let bar = HomeScrollbar::new(wf - 15.0, body, self.scroll_y, self.max_scroll);
                    let alpha = if self.scrollbar_grab.is_some() { 0.7 } else { 0.35 };
                    let thumb = bar.thumb;
                    fill_round_rect(dc, thumb.x, thumb.y, thumb.w, thumb.h, 1.5, pal.text_secondary.with_alpha(alpha));
                    self.home_scrollbar = Some(bar);
                }

                if let Some((icon_src, title)) = dragged_preview {
                    let gw = (cell_w - 8.0).max(76.0);
                    let gh = 78.0;
                    let gx = (self.drag_cur.0 - gw * 0.5).clamp(8.0, wf - gw - 8.0);
                    let gy = (self.drag_cur.1 - gh * 0.5).clamp(8.0, hf - gh - 8.0);
                    draw_soft_shadow(dc, gx, gy + 2.0, gw, gh, crate::flyouts::ui::RADIUS_CARD, 0.25);
                    let (drag_bg, drag_bd) = crate::flyouts::ui::selection_surface(&pal, dark, false);
                    fill_round_rect(dc, gx, gy, gw, gh, crate::flyouts::ui::RADIUS_CARD, drag_bg);
                    stroke_round_rect(dc, gx + 0.5, gy + 0.5, gw - 1.0, gh - 1.0, crate::flyouts::ui::RADIUS_CARD, 1.0, drag_bd);
                    let ix = gx + (gw - 34.0) * 0.5;
                    if let Some(bmp) = self.app_icons.get(Path::new(&icon_src)) {
                        draw_bitmap(dc, &bmp, D2D_RECT_F { left: ix, top: gy + 10.0, right: ix + 34.0, bottom: gy + 44.0 });
                    } else {
                        draw_text(
                            dc, "\u{E737}", &engine.fonts.icon_md, ix, gy + 10.0, 34.0, 34.0,
                            pal.accent,
                        );
                    }
                    draw_text_clipped(dc, &title, &engine.fonts.caption_center_wrap, gx + 4.0, gy + 46.0, gw - 8.0, 26.0, pal.text_primary);
                }
            }
        }

        fill_rect(dc, 0.0, footer_top, wf, footer_h, pal.card_bg);
        fill_rect(dc, 0.0, footer_top, wf, 1.0, pal.border.with_alpha(0.65));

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
            crate::flyouts::ui::draw_ghost_btn_bg(dc, fr, crate::flyouts::ui::RADIUS_CONTROL, false, hov, false, &pal, dark);
            if hov {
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
        crate::flyouts::ui::draw_ghost_btn_bg(
            dc,
            r_pwr,
            crate::flyouts::ui::RADIUS_CONTROL,
            self.power_menu_open,
            hov_p,
            false,
            &pal,
            dark,
        );
        draw_text(
            dc,
            "\u{E7E8}",
            if pwr_sz < 24.0 { &engine.fonts.icon_sm } else { &engine.fonts.icon_md },
            r_pwr.x,
            r_pwr.y,
            r_pwr.w,
            r_pwr.h,
            if self.power_menu_open { pal.accent_text } else { pal.text_primary },
        );
        self.hits.push((r_pwr, StartAction::TogglePowerMenu));

        // Tooltip bubble for hovered footer utility button when power menu is closed
        if !self.power_menu_open {
            if let Some((tip, fr)) = hovered_tip {
                draw_tooltip_bubble(engine, dc, tip, fr.x + fr.w * 0.5, fr.y, true, 16.0, wf - 16.0, &pal);
            }
        }

        // Floating Power Popover / Secondary Confirmation Overlay
        if self.power_menu_open || self.power_confirm.is_some() {
            self.power_overlay_hits_start = Some(self.hits.len());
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
        self.app_icons.finish_frame();
        if self.app_icons.waiting() {
            self.schedule_browse_frame();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_letter_rail(
        &mut self,
        dc: &ID2D1DeviceContext,
        engine: &RenderEngine,
        cfg: &Config,
        pal: &ThemePalette,
        rail: LetterRail,
        content_top: f32,
        clip_bottom: f32,
        view_h: f32,
    ) {
        let step = rail.row_height();
        let feedback = self.letter_feedback.as_ref();
        let (wave_y, wave_max_scale, wave_shift) = if let Some(motion) = feedback {
            let entrance = motion.entrance(cfg.animations_enabled);
            let alpha = motion.opacity(cfg.animations_enabled);
            (Some(motion.position.value), 1.0 + 0.55 * entrance * alpha, 19.0)
        } else if let Some(hover_y) = self.letter_hover_y {
            (Some(hover_y), 1.34, 14.0)
        } else {
            (None, 1.0, 0.0)
        };
        let scales = compute_target_scales(
            rail.sections.len(),
            step,
            rail.rect.y,
            wave_y,
            cfg.animations_enabled,
            wave_max_scale,
            step * 2.4,
            cfg.dock_anim_preset,
        );
        let highlighted = self
            .letter_drag
            .or_else(|| {
                feedback
                    .filter(|motion| motion.opacity(cfg.animations_enabled) > 0.01)
                    .map(|motion| motion.letter)
            })
            .or(self.letter_hovered)
            .or(self.browse_scroll.and_then(BrowseScroll::letter));
        for (row, section) in rail.sections.iter().enumerate() {
            let y = rail.rect.y + row as f32 * step;
            let active = highlighted == Some(section.initial);
            let scale = scales[row];
            let x = rail.rect.x - (scale - 1.0) * wave_shift;
            if active {
                fill_round_rect(dc, x, y, rail.rect.w, step, 5.0, pal.card_hover);
            }
            draw_scaled_letter(
                dc,
                section.initial,
                if active {
                    &engine.fonts.caption_bold
                } else {
                    &engine.fonts.clock_date
                },
                HitRect::new(x, y, rail.rect.w, step),
                if active { pal.accent } else { pal.text_secondary },
                scale,
            );
        }
        if let Some(motion) = feedback {
            let alpha = motion.opacity(cfg.animations_enabled);
            if alpha > 0.01 {
                let entrance = motion.entrance(cfg.animations_enabled);
                let release_scale = if motion.is_released() { 0.88 + 0.12 * alpha } else { 1.0 };
                let size = ((38.0 + entrance * 14.0) * release_scale).min(view_h);
                let x = (rail.rect.x - size - 23.0).max(6.0);
                let y = (motion.position.value - size * 0.5)
                    .clamp(content_top, (clip_bottom - size).max(content_top));
                let round = size * 0.37;
                draw_soft_shadow(dc, x, y + 2.0, size, size, round, 0.18 * alpha);
                fill_round_rect(dc, x, y, size, size, round, pal.accent.with_alpha(pal.accent.a * alpha));
                draw_scaled_letter(
                    dc,
                    motion.letter,
                    &engine.fonts.title_md_center,
                    HitRect::new(
                        x + 6.0,
                        y + 6.0,
                        (size - 12.0).max(1.0),
                        (size - 12.0).max(1.0),
                    ),
                    pal.accent_text.with_alpha(pal.accent_text.a * alpha),
                    1.30 + 0.22 * entrance,
                );
            }
        }
        self.letter_rail = Some(rail);
    }

    fn rail_section_at(&self, x: f32, y: f32) -> Option<LetterSection> {
        if self.drag_active {
            return None;
        }
        self.letter_rail
            .as_ref()
            .filter(|rail| rail.hit_rect.contains(x, y))
            .map(|rail| rail.section_at(y))
    }

    fn end_letter_drag(&mut self) -> bool {
        let had_feedback = self.letter_feedback.take().is_some();
        let had_drag = self.letter_drag.take().is_some();
        if had_drag {
            unsafe {
                if GetCapture() == self.host.hwnd {
                    let _ = ReleaseCapture();
                }
            }
        }
        had_drag || had_feedback
    }

    fn finish_letter_drag(&mut self, animate: bool) {
        if self.letter_drag.take().is_some() {
            unsafe {
                if GetCapture() == self.host.hwnd {
                    let _ = ReleaseCapture();
                }
            }
        }
        if animate {
            if let Some(motion) = &mut self.letter_feedback {
                motion.release();
                self.schedule_browse_frame();
            }
        } else {
            self.letter_feedback = None;
        }
    }

    fn end_scrollbar_drag(&mut self) -> bool {
        if self.scrollbar_grab.take().is_none() { return false; }
        unsafe {
            if GetCapture() == self.host.hwnd { let _ = ReleaseCapture(); }
        }
        true
    }

    fn update_scrollbar_drag(&mut self, y: f32) {
        if let (Some(bar), Some(grab)) = (self.home_scrollbar, self.scrollbar_grab) {
            let offset = bar.offset(y, grab, self.max_scroll);
            self.set_scroll_target(ScrollTarget::Offset(offset), offset, false);
        }
    }

    fn recent_apps(&mut self, cfg: &Config, index: &IndexStore, now_secs: u64) -> Vec<SearchEntry> {
        if !cfg.start_highlight_new_apps { return Vec::new(); }
        let minute = now_secs / 60;
        let days = cfg.start_new_app_days;
        let cache = self.recent_apps.get_or_insert_with(|| RecentApps {
            source: Arc::clone(&index.apps), minute, days,
            items: index.recently_added_apps(now_secs, days, 8),
        });
        if !Arc::ptr_eq(&cache.source, &index.apps) || cache.minute != minute || cache.days != days {
            cache.source = Arc::clone(&index.apps);
            cache.minute = minute;
            cache.days = days;
            cache.items = index.recently_added_apps(now_secs, days, 8);
        }
        cache.items.clone()
    }

    fn schedule_browse_frame(&mut self) {
        self.host.set_refresh_timer_interval(Some(crate::native::frame_interval_ms(self.host.refresh_hz)));
    }

    fn queue_browse_frame(&mut self) {
        self.browse_frame_pending = true;
        self.schedule_browse_frame();
    }

    fn set_scroll_target(&mut self, target: ScrollTarget, offset: f32, animate: bool) {
        let offset = offset.clamp(0.0, self.max_scroll);
        self.browse_frame_pending = true;
        if animate && (offset - self.scroll_y).abs() > 0.5 {
            let scroll = self.browse_scroll.get_or_insert_with(|| BrowseScroll { target, last_frame: Instant::now() });
            scroll.target = target;
        } else {
            self.browse_scroll = None;
            self.scroll_y = offset;
        }
        self.schedule_browse_frame();
    }

    fn update_letter_drag(&mut self, y: f32, animate: bool) {
        let Some(rail) = self.letter_rail.as_ref() else {
            return;
        };
        let section = rail.section_at(y);
        if let Some(motion) = &mut self.letter_feedback {
            let y = rail.clamp_pointer(y);
            motion.letter = section.initial;
            motion.released = None;
            if animate { motion.position.set_target(y); } else { motion.position.snap(y); }
        }
        if self.letter_drag != Some(section.initial) {
            self.letter_drag = Some(section.initial);
            self.set_scroll_target(ScrollTarget::Letter(section.initial), section.offset, animate);
        } else {
            self.queue_browse_frame();
        }
    }

    fn redraw_browse_frame(&mut self, engine: &RenderEngine, cfg: &Config, index: &IndexStore, pinned: &[PinnedApp]) {
        self.browse_frame_pending = false;
        self.render(engine, cfg, index, pinned);
        if self.host.placement_is_current() {
            self.search_presented_ok = self.host.try_end_and_present();
            if !self.search_presented_ok { self.host.schedule_recover_retry(); }
        } else {
            self.present_after_render(engine, cfg, index, pinned, false, false);
        }
    }

    pub fn pick_custom_shortcut(owner_hwnd: windows::Win32::Foundation::HWND) -> Option<StartShortcut> {
        let mut file_buf = [0u16; 520];
        let filter = to_wide("Programs & Shortcuts (*.exe;*.lnk)\0*.exe;*.lnk\0All Files (*.*)\0*.*\0\0");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner_hwnd,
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

    fn end_pin_drag(&mut self) -> bool {
        let had_source = self.drag_src.take().is_some();
        let was_active = std::mem::take(&mut self.drag_active);
        self.drag_target = None;
        let pending_sync = std::mem::take(&mut self.pending_pin_sync);
        let updated = (had_source || pending_sync) && self.sync_native_pins();
        if updated {
            self.hovered = None;
        }
        if was_active {
            unsafe {
                if GetCapture() == self.host.hwnd {
                    let _ = ReleaseCapture();
                }
            }
        }
        updated
    }

    pub fn hide(&mut self) {
        self.search_presented_ok = false;
        self.pending_scroll_to_all_apps = false;
        self.end_letter_drag();
        self.end_scrollbar_drag();
        self.end_pin_drag();
        self.letter_overlay = false;
        self.letter_hovered = None;
        self.letter_hover_y = None;
        self.browse_scroll = None;
        self.browse_frame_pending = false;
        self.power_menu_open = false;
        self.power_confirm = None;
        self.power_overlay_hits_start = None;
        self.app_icons.pause();
        self.host.set_refresh_timer_interval(None);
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
            self.app_icons.trim_if_idle(max_idle)
        }
    }

    pub fn handle_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
        index: &IndexStore,
        pinned: &[PinnedApp],
    ) -> StartSideEffect {
        if !self.host.visible && !matches!(ev, PopupEvent::RecoverRedraw | PopupEvent::Deactivate | PopupEvent::Cancel) {
            if matches!(ev, PopupEvent::Up(_, _)) {
                self.end_pin_drag();
            }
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
                let pins_updated = if self.drag_src.is_some() {
                    self.pending_pin_sync = true;
                    false
                } else {
                    self.sync_native_pins()
                };
                if pins_updated {
                    self.hovered = None;
                }
                if self.host.visible || self.host.pending_show.is_some() {
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, act, anim);
                } else if pins_updated {
                    self.prefetch_pinned_icons(cfg, index);
                }
            }
            PopupEvent::Deactivate => self.hide(),
            PopupEvent::RefreshTick => {
                let now = Instant::now();
                let mut redraw = std::mem::take(&mut self.browse_frame_pending);
                redraw |= self.reset_surface_resources();
                redraw |= self.app_icons.collect(&self.host.surface.dc);
                let (feedback_changed, feedback_moving) = if cfg.animations_enabled {
                    self.letter_feedback.as_mut().map_or((false, false), |motion| motion.step(now))
                } else { (false, false) };
                if self.letter_feedback.as_ref().is_some_and(|motion| {
                    motion.is_released() && (!feedback_moving || !cfg.animations_enabled)
                }) {
                    self.letter_feedback = None;
                    redraw = true;
                } else {
                    redraw |= feedback_changed;
                }
                if let Some(mut scroll) = self.browse_scroll {
                    let target = match scroll.target {
                        ScrollTarget::Offset(offset) => Some(offset),
                        ScrollTarget::Letter(ch) => self.letter_rail.as_ref().and_then(|rail| {
                            rail.sections.iter().find(|section| section.initial == ch).map(|section| section.offset)
                        }),
                    };
                    if let Some(target) = target {
                        let target = target.clamp(0.0, self.max_scroll);
                        let (next, moving) = if cfg.animations_enabled {
                            scroll.step(self.scroll_y, target, now)
                        } else {
                            (target, false)
                        };
                        self.scroll_y = next;
                        self.hovered = None;
                        self.browse_scroll = moving.then_some(scroll);
                        redraw = true;
                    } else {
                        self.browse_scroll = None;
                    }
                }
                let mut drag_scrolling = false;
                if self.drag_active && self.query.is_empty() && !self.letter_overlay {
                    let (top, bottom) = self.pinned_viewport_y;
                    let delta = compute_drag_edge_scroll_delta(self.drag_cur.1, top, bottom);
                    let next = (self.scroll_y + delta).clamp(0.0, self.pinned_scroll_limit.max(self.scroll_y));
                    drag_scrolling = (next - self.scroll_y).abs() > 0.01;
                    self.scroll_y = next;
                    redraw |= drag_scrolling;
                }
                if redraw {
                    self.redraw_browse_frame(engine, cfg, index, pinned);
                }
                if !feedback_moving && self.browse_scroll.is_none() && !drag_scrolling && !self.app_icons.waiting() {
                    self.host.set_refresh_timer_interval(None);
                }
            }
            PopupEvent::KeyDown(vk) => {
                if vk == VK_ESCAPE.0 {
                    self.end_letter_drag();
                    self.end_scrollbar_drag();
                    self.browse_scroll = None;
                    if self.drag_src.is_some() {
                        self.end_pin_drag();
                        self.redraw_browse_frame(engine, cfg, index, pinned);
                    } else if self.power_confirm.is_some() {
                        self.power_confirm = None;
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    } else if self.power_menu_open {
                        self.power_menu_open = false;
                        self.power_confirm = None;
                        self.power_overlay_hits_start = None;
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    } else if self.letter_overlay {
                        self.letter_overlay = false;
                        self.render(engine, cfg, index, pinned);
                        self.present_after_render(engine, cfg, index, pinned, false, false);
                    } else {
                        self.hide();
                    }
                } else if vk == VK_DOWN.0 && !self.query.is_empty() {
                    if !self.search.entries.is_empty() && self.search_visible_count > 0 {
                        self.search_selected = (self.search_selected + 1) % self.search.entries.len();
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
                            self.hide();
                            let _ = launch_app_or_shortcut(&entry.path.to_string_lossy());
                        }
                    }
                }
            }
            PopupEvent::SearchActivated => {
                self.power_menu_open = false;
                self.power_confirm = None;
                self.power_overlay_hits_start = None;
                self.redraw_browse_frame(engine, cfg, index, pinned);
            }
            PopupEvent::SearchChanged(query) => {
                if self.query != query {
                    self.end_letter_drag();
                    self.end_scrollbar_drag();
                    self.end_pin_drag();
                    self.browse_scroll = None;
                    self.letter_hovered = None;
                    self.letter_hover_y = None;
                    self.query = query;
                    self.search_selected = 0;
                    self.search_scroll = 0;
                    self.hovered = None;
                    self.power_menu_open = false;
                    self.power_confirm = None;
                    self.power_overlay_hits_start = None;
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                } else if !cfg.start_show_search_bar
                    && self.query.is_empty()
                    && self.search_rect.w > 0.0
                    && !self.host.search_is_composing()
                {
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                }
            }
            PopupEvent::Char(ch)
                if !cfg.start_show_search_bar
                    && !ch.is_control()
                    && !self.host.search_is_composing()
                    && self.drag_src.is_none()
                    && self.letter_drag.is_none()
                    && self.scrollbar_grab.is_none()
                    && !self.letter_overlay
                    && !self.power_menu_open
                    && self.power_confirm.is_none() =>
            {
                self.query.push(ch);
                self.host.queue_search_text_and_focus(&self.query);
                self.browse_scroll = None;
                self.letter_hovered = None;
                self.letter_hover_y = None;
                self.search_selected = 0;
                self.search_scroll = 0;
                self.hovered = None;
                self.redraw_browse_frame(engine, cfg, index, pinned);
            }
            PopupEvent::Char(_) | PopupEvent::CaretTick => {}
            PopupEvent::Wheel(delta) => {
                if delta != 0 && self.letter_drag.is_none() && self.scrollbar_grab.is_none() && self.query.is_empty() && !self.letter_overlay && self.max_scroll > 0.5 {
                    let base = match self.browse_scroll.map(|scroll| scroll.target) {
                        Some(ScrollTarget::Offset(offset)) => offset,
                        _ => self.scroll_y,
                    };
                    let max = if self.drag_active { self.pinned_scroll_limit.max(self.scroll_y) } else { self.max_scroll };
                    let target = (base - f32::from(delta) * (56.0 / 120.0)).clamp(0.0, max);
                    self.hovered = None;
                    self.set_scroll_target(ScrollTarget::Offset(target), target, cfg.animations_enabled && !self.drag_active);
                }
            }
            PopupEvent::Down(x, y) => {
                self.browse_scroll = None;
                let mut pins_changed = self.end_pin_drag();
                pins_changed |= self.sync_native_pins();
                if self.browse_frame_pending || pins_changed {
                    if pins_changed {
                        self.hovered = None;
                    }
                    self.redraw_browse_frame(engine, cfg, index, pinned);
                    if !self.search_presented_ok {
                        return StartSideEffect::None;
                    }
                }
                if !self.power_menu_open && self.power_confirm.is_none() {
                    if let Some(bar) = self.home_scrollbar.filter(|bar| bar.track.contains(x, y)) {
                        let grab = if (bar.thumb.y..=bar.thumb.y + bar.thumb.h).contains(&y) {
                            y - bar.thumb.y
                        } else { bar.thumb.h * 0.5 };
                        self.scrollbar_grab = Some(grab);
                        self.hovered = None;
                        unsafe { let _ = SetCapture(self.host.hwnd); }
                        self.host.set_cursor(PopupCursor::Hand);
                        self.update_scrollbar_drag(y);
                        return StartSideEffect::None;
                    }
                    if let Some(section) = self.rail_section_at(x, y) {
                        self.letter_drag = Some(section.initial);
                        let rail = self.letter_rail.as_ref().expect("letter gesture requires a rail");
                        self.letter_feedback = Some(LetterDragFeedback::new(section.initial, rail.clamp_pointer(y)));
                        self.letter_hovered = None;
                        self.letter_hover_y = None;
                        self.hovered = None;
                        self.search_hovered = false;
                        unsafe {
                            let _ = SetCapture(self.host.hwnd);
                        }
                        self.host.set_cursor(PopupCursor::Hand);
                        self.set_scroll_target(ScrollTarget::Letter(section.initial), section.offset, cfg.animations_enabled);
                        self.redraw_browse_frame(engine, cfg, index, pinned);
                        return StartSideEffect::None;
                    }
                }
                if self.query.is_empty() && !self.letter_overlay && !self.power_menu_open && self.power_confirm.is_none() {
                    if let Some((_, idx)) = self.pinned_tile_rects.iter().find(|(r, _)| r.contains(x, y)) {
                        self.drag_src = Some(*idx);
                        self.drag_origin = (x, y);
                        self.drag_cur = (x, y);
                    }
                }
            }
            PopupEvent::Move(x, y) => {
                if self.scrollbar_grab.is_some() {
                    self.update_scrollbar_drag(y);
                    return StartSideEffect::None;
                }
                if self.letter_drag.is_some() {
                    self.host.set_cursor(PopupCursor::Hand);
                    self.update_letter_drag(y, cfg.animations_enabled);
                    return StartSideEffect::None;
                }
                if self.drag_src.is_some() {
                    self.drag_cur = (x, y);
                    let dx = x - self.drag_origin.0;
                    let dy = y - self.drag_origin.1;
                    if !self.drag_active && (dx * dx + dy * dy) >= 64.0 {
                        self.drag_active = true;
                        self.hovered = None;
                        unsafe { let _ = SetCapture(self.host.hwnd); }
                    }
                    if self.drag_active {
                        self.host.set_cursor(PopupCursor::Hand);
                        self.queue_browse_frame();
                        return StartSideEffect::None;
                    }
                }
                let overlay_open = self.power_menu_open || self.power_confirm.is_some();
                let nh = if overlay_open {
                    self.power_overlay_hits_start.and_then(|start| {
                        self.hits
                            .get(start..)?
                            .iter()
                            .rposition(|(r, _)| r.contains(x, y))
                            .map(|i| start + i)
                    })
                } else {
                    self.hits.iter().rposition(|(r, _)| r.contains(x, y))
                };
                let sh = !overlay_open && self.search_rect.contains(x, y);
                let lh = if overlay_open {
                    None
                } else {
                    self.rail_section_at(x, y).map(|section| section.initial)
                };
                let lhy = lh.and_then(|_| self.letter_rail.as_ref().map(|rail| rail.clamp_pointer(y)));
                let hover_y_changed = match (self.letter_hover_y, lhy) {
                    (Some(a), Some(b)) => (a - b).abs() >= 1.5,
                    (None, None) => false,
                    _ => true,
                };
                let scrollbar_hover = !overlay_open && self.home_scrollbar.is_some_and(|bar| bar.track.contains(x, y));
                let cursor = if nh.is_some() || lh.is_some() || scrollbar_hover {
                    PopupCursor::Hand
                } else if sh {
                    PopupCursor::IBeam
                } else {
                    PopupCursor::Arrow
                };
                self.host.set_cursor(cursor);
                if nh != self.hovered || sh != self.search_hovered || lh != self.letter_hovered || hover_y_changed {
                    self.hovered = nh;
                    self.search_hovered = sh;
                    self.letter_hovered = lh;
                    self.letter_hover_y = lhy;
                    self.queue_browse_frame();
                }
            }
            PopupEvent::Leave | PopupEvent::Cancel => {
                if matches!(ev, PopupEvent::Leave)
                    && (self.drag_active || self.letter_drag.is_some() || self.scrollbar_grab.is_some())
                    && unsafe { GetCapture() == self.host.hwnd }
                {
                    return StartSideEffect::None;
                }
                self.host.set_cursor(PopupCursor::Arrow);
                let letter_drag_was = self.end_letter_drag();
                let scrollbar_drag_was = self.end_scrollbar_drag();
                let drag_was = self.drag_src.is_some();
                let pins_changed = self.end_pin_drag();
                if self.hovered.is_some()
                    || self.search_hovered
                    || self.letter_hovered.is_some()
                    || self.letter_hover_y.is_some()
                    || drag_was
                    || pins_changed
                    || letter_drag_was
                    || scrollbar_drag_was
                {
                    self.hovered = None;
                    self.search_hovered = false;
                    self.letter_hovered = None;
                    self.letter_hover_y = None;
                    if self.host.visible {
                        self.queue_browse_frame();
                    }
                }
            }
            PopupEvent::RightUp(x, y) => {
                let target = resolve_start_context_target(self.power_menu_open, self.power_confirm, || {
                    if self.letter_drag.is_some() || self.scrollbar_grab.is_some() || self.drag_src.is_some() {
                        return None;
                    }
                    self.browse_scroll = None;
                    let pins_changed = self.sync_native_pins();
                    if self.browse_frame_pending || pins_changed {
                        if pins_changed {
                            self.hovered = None;
                        }
                        self.redraw_browse_frame(engine, cfg, index, pinned);
                        if !self.search_presented_ok {
                            return None;
                        }
                    }
                    self.right_hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, hit)| hit.clone())
                });
                if let Some(target) = target {
                    let s = strings(Lang::resolve(cfg.language));
                    let list = self.pins_for_current_snapshot(cfg, index);
                    let mut pt = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt);
                    }
                    let build_app_menu = |pin_index: Option<usize>, name: String, path: PathBuf| -> Vec<ContextMenuEntry> {
                        let path_str = path.to_string_lossy().to_string();
                        let is_appsfolder = path_str.starts_with("appsfolder:");
                        let start_pin = pin_index.and_then(|i| list.get(i)).or_else(|| {
                            list.iter().find(|it| pin_path_key(&it.path) == pin_path_key(&path_str))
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
                        if let Some(start_pin) = start_pin {
                            v.push(ContextMenuEntry::Item {
                                label: s.ctx_unpin_start.to_string(),
                                icon: MenuIcon::Glyph("\u{E77A}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::StartUnpin(start_pin.path.clone()),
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
                if self.scrollbar_grab.is_some() {
                    self.update_scrollbar_drag(y);
                    self.end_scrollbar_drag();
                    self.redraw_browse_frame(engine, cfg, index, pinned);
                    return StartSideEffect::None;
                }
                if self.letter_drag.is_some() {
                    self.update_letter_drag(y, cfg.animations_enabled);
                    self.finish_letter_drag(cfg.animations_enabled);
                    self.redraw_browse_frame(engine, cfg, index, pinned);
                    return StartSideEffect::None;
                }
                if !self.search_presented_ok {
                    self.end_pin_drag();
                    return StartSideEffect::None;
                }
                if self.drag_active {
                    self.update_drag_target_for_point(x, y);
                    let mut slots = self.drag_src.zip(self.drag_target);
                    let mut list = self.pins_for_current_snapshot(cfg, index);
                    if self.end_pin_drag() {
                        let latest = self.pins_for_current_snapshot(cfg, index);
                        let find_slot = |old_slot: usize| {
                            let key = pin_path_key(&list.get(old_slot)?.path);
                            latest.iter().position(|item| pin_path_key(&item.path) == key)
                        };
                        slots = slots.and_then(|(from, to)| find_slot(from).zip(find_slot(to)));
                        list = latest;
                    }
                    if let Some((from, to)) = slots {
                        if reorder_pinned_items(&mut list, from, to) {
                            return StartSideEffect::PinnedItemsChanged(list);
                        }
                    }
                    self.redraw_browse_frame(engine, cfg, index, pinned);
                    return StartSideEffect::None;
                }
                if self.end_pin_drag() {
                    self.queue_browse_frame();
                }
                let overlay_open = self.power_menu_open || self.power_confirm.is_some();
                let hit_act = if overlay_open {
                    self.power_overlay_hits_start.and_then(|start| {
                        self.hits
                            .get(start..)?
                            .iter()
                            .rev()
                            .find(|(r, _)| r.contains(x, y))
                            .map(|(_, act)| act.clone())
                    })
                } else {
                    self.hits
                        .iter()
                        .rev()
                        .find(|(r, _)| r.contains(x, y))
                        .map(|(_, act)| act.clone())
                };
                // Reverse iterate so topmost overlays (Power Menu Popover) receive hits first!
                if let Some(act) = hit_act {
                    match act {
                        StartAction::Launch(p) => {
                            self.hide();
                            let _ = launch_app_or_shortcut(&p.to_string_lossy());
                        }
                        StartAction::OpenFolder(p) => {
                            self.hide();
                            shell_open_folder(&p);
                        }
                        StartAction::ClearSearch => {
                            self.query.clear();
                            self.host.clear_search_edit();
                            self.host.focus_search();
                            self.scroll_y = 0.0;
                            self.hovered = None;
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::CloseLetterJump => {
                            self.letter_overlay = false;
                            self.hovered = None;
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::ToggleGridList => {
                            return StartSideEffect::ToggleGridList;
                        }
                        StartAction::AddShortcut => {
                            return StartSideEffect::PickCustomShortcut;
                        }
                        StartAction::OpenLetterJump => {
                            self.end_letter_drag();
                            self.letter_hovered = None;
                            self.letter_hover_y = None;
                            self.browse_scroll = None;
                            self.letter_overlay = true;
                            self.hovered = None;
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::JumpToLetter(ch) => {
                            self.letter_overlay = false;
                            let rows = if cfg.start_all_apps_grid { Rows::Grid } else { Rows::List };
                            if let Some(layout) = &self.app_layout {
                                if let Some(section) = layout.letter_sections(rows, self.apps_top_offset).iter().find(|section| section.initial == ch) {
                                    self.scroll_y = section.offset;
                                }
                            }
                            self.hovered = None;
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::OpenSettings => {
                            self.hide();
                            return StartSideEffect::OpenSettings;
                        }
                        StartAction::TogglePowerMenu => {
                            self.power_menu_open = !self.power_menu_open;
                            self.power_confirm = None;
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
                            self.power_overlay_hits_start = None;
                            self.render(engine, cfg, index, pinned);
                            self.present_after_render(engine, cfg, index, pinned, false, false);
                        }
                        StartAction::ExecPower(action) => {
                            self.power_confirm = None;
                            self.power_menu_open = false;
                            self.power_overlay_hits_start = None;
                            self.hide();
                            return StartSideEffect::Power(action);
                        }
                    }
                } else if overlay_open {
                    self.power_menu_open = false;
                    self.power_confirm = None;
                    self.power_overlay_hits_start = None;
                    self.redraw_browse_frame(engine, cfg, index, pinned);
                } else if self.search_rect.contains(x, y) {
                    self.host.focus_search();
                    self.render(engine, cfg, index, pinned);
                    self.present_after_render(engine, cfg, index, pinned, false, false);
                }
            }
        }
        StartSideEffect::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::RECT;

    #[test]
    fn start_menu_adapts_columns_and_height_on_compact_screens() {
        let mut cfg = Config::default();
        cfg.start_menu_layout = StartMenuLayout::Standard;
        cfg.start_pinned_cols = 6;
        cfg.start_pinned_rows = 3;
        let portrait = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 540, bottom: 960 },
            dpi: 96,
            is_primary: true,
            device_name: "PORTRAIT".to_string(),
            refresh_hz: 60,
        };
        let (pw, _ph, pcols, rows, _) = compute_start_menu_layout_ex(&cfg, false, false, Some(&portrait));
        assert_eq!(pw, 520);
        assert_eq!((pcols, rows), (5, 3));

        let short = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 731, bottom: 411 },
            dpi: 96,
            is_primary: false,
            device_name: "SHORT".to_string(),
            refresh_hz: 60,
        };
        let (_sw, sh, _, _, _) = compute_start_menu_layout_ex(&cfg, false, false, Some(&short));
        assert_eq!(sh, 391);
    }

    #[test]
    fn start_menu_215_dip_short_workarea_scrollbar_never_panics() {
        let cfg = Config::default();
        let short = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 640, bottom: 215 },
            dpi: 96,
            is_primary: false,
            device_name: "TINY".to_string(),
            refresh_hz: 60,
        };
        let (w, h, _, rows, _) = compute_start_menu_layout_ex(&cfg, false, false, Some(&short));
        assert_eq!(h, 195);
        let view = Viewport { top: 44.0, bottom: h as f32 - 44.0 };
        let home = HomeLayout::new(w as f32, rows, pinned_tile_row_height(cfg.start_menu_layout), None);
        let apps = AppLayout::new(Vec::new().into());
        let max_scroll = home.max_scroll(view, &apps, Rows::List);
        assert!(max_scroll > 0.0);
        let bar = HomeScrollbar::new(w as f32 - 15.0, view, max_scroll, max_scroll);
        assert!(bar.thumb.h > 0.0 && bar.thumb.h < view.height());
        assert!((bar.thumb.y + bar.thumb.h - view.bottom).abs() < 0.01);
    }

    #[test]
    fn start_menu_pinned_scroll_reaches_items_16_to_18_on_540_dip() {
        let mut cfg = Config::default();
        cfg.start_menu_layout = StartMenuLayout::Standard;
        cfg.start_pinned_cols = 6;
        cfg.start_show_recent = false;
        let portrait = MonitorDesc {
            handle: 0,
            bounds: RECT { left: 0, top: 0, right: 540, bottom: 411 },
            dpi: 96,
            is_primary: true,
            device_name: "PORTRAIT".to_string(),
            refresh_hz: 60,
        };
        let (w, h, cols, _, _) = compute_start_menu_layout_ex(&cfg, false, false, Some(&portrait));
        assert_eq!(cols, 5);
        let view = Viewport { top: 86.0, bottom: h as f32 - 56.0 - 6.0 };
        let tiles_len = 18usize;
        let tile_step = pinned_tile_row_height(cfg.start_menu_layout);
        let home = HomeLayout::new(w as f32, tiles_len.div_ceil(cols), tile_step, None);
        let max_scroll = home.pinned_scroll_limit(view);
        assert!(max_scroll > 0.0);
        for index in 15..tiles_len {
            let y = view.top + BROWSE_HEADER_HEIGHT + (index / cols) as f32 * tile_step;
            let tile = HitRect::new(0.0, y - max_scroll, 80.0, tile_step - 6.0);
            assert_eq!(view.clip(tile).unwrap().h, tile.h);
        }
    }

    #[test]
    fn native_order_wins_when_windows_pins_change() {
        let mut cfg = Config::default();
        let shortcut = |name: &str| StartShortcut { name: name.into(), path: format!("{name}.lnk") };
        let a = shortcut("A");
        let b = shortcut("B");
        let local = shortcut("Local");
        assert!(merge_start_pins(&cfg, None).is_empty());
        cfg.start_pinned_items = vec![b.clone(), a.clone(), local.clone()];
        assert!(merge_start_pins(&cfg, Some(&[])).is_empty());
        assert_eq!(merge_start_pins(&cfg, None), cfg.start_pinned_items);
        cfg.start_local_only_pins = vec![local.clone()];
        cfg.start_pin_order_base = Some(vec!["a.lnk".into(), "b.lnk".into()]);
        assert_eq!(merge_start_pins(&cfg, Some(&[a.clone(), b.clone()])), cfg.start_pinned_items);
        assert_eq!(merge_start_pins(&cfg, Some(&[a.clone()])), vec![a, local]);
    }

    #[test]
    fn local_pin_edits_survive_config_reload_and_windows_refresh() {
        let shortcut = |path: &str| StartShortcut { name: path.into(), path: path.into() };
        let native_a = shortcut("C:/Menu/A.lnk");
        let native_b = shortcut("appsfolder:Example.B");
        let local = shortcut("C:/Menu/Local.lnk");
        let native = [native_a.clone(), native_b.clone()];
        let mut cfg = Config::default();

        edit_start_pins(&cfg, Some(&native), vec![local.clone(), native_b.clone()], None).apply(&mut cfg);
        let mut cfg: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(merge_start_pins(&cfg, Some(&native)), vec![local.clone(), native_b.clone()]);
        assert_eq!(merge_start_pins(&cfg, None), vec![local.clone(), native_b.clone()]);

        let added_in_windows = shortcut("appsfolder:Example.C");
        let refreshed = [native_b.clone(), native_a.clone(), added_in_windows.clone()];
        assert_eq!(merge_start_pins(&cfg, Some(&refreshed)), vec![native_b.clone(), added_in_windows, local.clone()]);

        let re_pinned = shortcut(r"c:\menu\a.lnk");
        edit_start_pins(&cfg, Some(&native), vec![re_pinned, native_b.clone(), local.clone()], None).apply(&mut cfg);
        assert!(cfg.start_hidden_native_pins.is_empty());
        assert_eq!(merge_start_pins(&cfg, Some(&native)), vec![native_a, native_b.clone(), local.clone()]);

        edit_start_pins(&cfg, None, vec![local.clone()], None).apply(&mut cfg);
        assert_eq!(merge_start_pins(&cfg, Some(&native)), vec![local]);
    }

    #[test]
    fn editing_fallback_pins_before_first_export_keeps_only_explicit_local_additions() {
        let shortcut = |name: &str, path: &str| StartShortcut { name: name.into(), path: path.into() };
        let native_a = shortcut("A", "C:/Menu/A.lnk");
        let native_b = shortcut("B", "appsfolder:Example!App");
        let rebound = shortcut("B", r"C:\Menu\B.lnk");
        let local = shortcut("Local", r"C:\Menu\Local.lnk");
        let new_local = shortcut("New", r"C:\Menu\New.lnk");
        let mut cfg = Config::default();
        cfg.start_pinned_items = vec![native_a.clone(), native_b.clone(), local.clone()];
        cfg.start_local_only_pins = vec![local.clone()];
        assert!(cfg.start_pin_order_base.is_none());
        let fallback = FallbackPins {
            index_gen: 0,
            apps: Vec::new().into(),
            source: cfg.start_pinned_items.clone(),
            resolved: vec![native_a.clone(), rebound.clone(), local.clone()],
        };
        let a_with_different_slashes_and_case = shortcut("A", r"c:\menu\a.LNK");
        let desired = vec![rebound, local.clone(), a_with_different_slashes_and_case, new_local.clone()];
        edit_start_pins(&cfg, None, desired.clone(), Some(&fallback)).apply(&mut cfg);

        assert_eq!(cfg.start_pinned_items, desired);
        assert_eq!(cfg.start_local_only_pins, vec![local.clone(), new_local.clone()]);
        assert!(cfg.start_pin_order_base.is_none());
        assert!(cfg.start_hidden_native_pins.is_empty());
        assert_eq!(
            merge_start_pins(&cfg, Some(&[native_b.clone(), native_a.clone()])),
            vec![native_b.clone(), native_a, local.clone(), new_local.clone()],
        );
        assert_eq!(merge_start_pins(&cfg, Some(&[native_b.clone()])), vec![native_b, local, new_local]);
    }

    #[test]
    fn start_menu_layout_ex_and_pinned_drag_reorder_work() {
        let mut cfg = Config::default();
        let (w_std, h_std, cols, _r, rec_h) = compute_start_menu_layout_ex(&cfg, true, false, None);
        assert_eq!(w_std, 784);
        assert_eq!(cols, 6);
        assert!(rec_h > 100.0);
        cfg.start_menu_layout = StartMenuLayout::Compact;
        cfg.start_show_recent = false;
        for cols in [7, 8] {
            cfg.start_pinned_cols = cols;
            let (_, h_cmp, actual_cols, _, rec_off) = compute_start_menu_layout_ex(&cfg, true, false, None);
            assert_eq!(actual_cols, cols);
            assert_eq!(rec_off, 0.0);
            assert!(h_cmp < h_std);
        }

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
    fn home_height_increases_with_each_configured_pinned_row() {
        let mut cfg = Config::default();
        for layout in [StartMenuLayout::Compact, StartMenuLayout::Standard, StartMenuLayout::Spacious] {
            cfg.start_menu_layout = layout;
            for show_recent in [false, true] {
                cfg.start_show_recent = show_recent;
                let [two, three, four] = [2, 3, 4].map(|rows| {
                    cfg.start_pinned_rows = rows;
                    let (_, height, _, actual_rows, _) = compute_start_menu_layout_ex(&cfg, true, false, None);
                    assert_eq!(actual_rows, rows);
                    height
                });
                assert!(two < three && three < four);
            }
        }
    }

    #[test]
    fn dragged_preview_uses_source_slot_even_after_it_scrolls_out_of_view() {
        let tiles = [StartShortcut { name: "A".into(), path: "a.exe".into() }];
        let view = Viewport { top: 100.0, bottom: 400.0 };
        assert!(view.clip(HitRect::new(24.0, 8.0, 80.0, 76.0)).is_none());
        let preview = dragged_pin(&tiles, Some(0), true)
            .map(|item| pinned_tile_content(item, None, None));
        assert_eq!(preview, Some(("a.exe", "A")));
        assert!(dragged_pin(&tiles, Some(0), false).is_none());
    }

    #[test]
    fn right_up_does_not_hit_apps_behind_the_power_overlay() {
        let hit_app = || Some(RightTarget::AllApp("A".into(), PathBuf::from("a.exe")));
        assert!(matches!(resolve_start_context_target(false, None, hit_app), Some(RightTarget::AllApp(..))));
        assert!(resolve_start_context_target(true, None, || panic!("power menu blocks hit testing")).is_none());
        assert!(resolve_start_context_target(false, Some(PowerConfirmKind::Restart), || {
            panic!("power confirmation blocks hit testing");
        }).is_none());
    }

    #[test]
    fn drag_edge_scroll_delta_triggers_near_viewport_edges_only() {
        assert!(compute_drag_edge_scroll_delta(124.0, 120.0, 420.0) < 0.0);
        assert_eq!(compute_drag_edge_scroll_delta(260.0, 120.0, 420.0), 0.0);
        assert!(compute_drag_edge_scroll_delta(412.0, 120.0, 420.0) > 0.0);
        assert_eq!(compute_drag_edge_scroll_delta(125.0, 120.0, 150.0), 0.0);
    }

    #[test]
    fn all_apps_height_and_letter_scroll_sync_with_home_sections() {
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
        let layout = AppLayout::new(store.apps);
        assert_eq!(layout.height(Rows::List), 148.0);
        assert_eq!(layout.height(Rows::Grid), 236.0);
        let home = HomeLayout::new(784.0, 3, 82.0, Some(4));
        let view = Viewport { top: 86.0, bottom: 618.0 };
        let list_sections = layout.letter_sections(Rows::List, home.apps_top());
        let grid_sections = layout.letter_sections(Rows::Grid, home.apps_top());
        assert_eq!(list_sections[0].offset, home.apps_top());
        assert_eq!(list_sections[1].offset, home.apps_top() + 74.0);
        assert_eq!(grid_sections[0].offset, home.apps_top());
        assert_eq!(grid_sections[1].offset, home.apps_top() + 118.0);

        let max_list = home.max_scroll(view, &layout, Rows::List);
        let max_grid = home.max_scroll(view, &layout, Rows::Grid);
        assert!(list_sections[1].offset > view.height());
        assert_eq!(home.apps_top() + layout.height(Rows::List) - max_list, view.height());
        assert_eq!(home.apps_top() + layout.height(Rows::Grid) - max_grid, view.height());
    }

    #[test]
    fn short_letter_rail_reaches_every_group_and_clamps_captured_drags() {
        let initials = || ('A'..='Z').chain(std::iter::once('#'));
        let sections = initials()
            .map(|initial| LetterSection { initial, offset: 0.0 })
            .collect();
        let rail = LetterRail::new(0.0, 50.0, 120.0, sections).unwrap();
        for (row, initial) in initials().enumerate() {
            let y = rail.rect.y + (row as f32 + 0.5) * rail.row_height();
            assert!(rail.rect.contains(9.0, y));
            assert_eq!(rail.section_at(y).initial, initial);
        }
        assert_eq!(rail.section_at(10.0).initial, 'A');
        assert_eq!(rail.section_at(220.0).initial, '#');
    }

    #[test]
    fn letter_scroll_can_reverse_from_the_displayed_offset() {
        use std::time::Duration;

        let started = Instant::now();
        let mut scroll = BrowseScroll { target: ScrollTarget::Letter('Z'), last_frame: started };
        let now = started + Duration::from_millis(48);
        let (mid, moving) = scroll.step(0.0, 600.0, now);
        assert!(moving && (0.0..600.0).contains(&mid));

        scroll.target = ScrollTarget::Letter('A');
        assert_eq!(scroll.step(mid, 0.0, now), (mid, true));
        let (next, moving) = scroll.step(mid, 0.0, now + Duration::from_millis(48));
        assert!(moving && (0.0..mid).contains(&next));
        let (next, _) = scroll.step(next, 0.0, now + Duration::from_millis(98));
        let (next, _) = scroll.step(next, 0.0, now + Duration::from_millis(148));
        assert_eq!(scroll.step(next, 0.0, now + Duration::from_millis(198)), (0.0, false));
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
    fn typing_opens_the_hidden_start_search_bar() {
        use crate::flyouts::search_edit::windows_tests::on_private_desktop;
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::Controls::EM_GETSEL;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetActiveWindow};
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextW, SendMessageW};

        unsafe fn exercise() {
            let engine = RenderEngine::new().unwrap();
            let cfg = Config {
                start_show_search_bar: false,
                ..Default::default()
            };
            let index = IndexStore::default();
            let mut menu = StartMenuFlyout::new(&engine, 0, |_, _| {}).unwrap();
            menu.render(&engine, &cfg, &index, &[]);
            menu.present_after_render(&engine, &cfg, &index, &[], false, false);
            assert!(menu.search_presented_ok);
            let _ = SetActiveWindow(menu.host.hwnd);
            assert_eq!(GetFocus(), menu.host.hwnd);
            assert_eq!(menu.search_rect.w, 0.0);

            menu.handle_event(PopupEvent::Char('a'), &engine, &cfg, &index, &[]);

            assert_eq!(menu.query, "a");
            assert!(menu.search_rect.w > 0.0);
            assert!(menu.search_presented_ok);
            assert!(menu.host.search_has_focus());
            let edit = GetFocus();
            let mut text = [0; 2];
            assert_eq!(GetWindowTextW(edit, &mut text), 1);
            assert_eq!(text[0], u16::from(b'a'));
            assert_eq!(
                SendMessageW(edit, EM_GETSEL, WPARAM(0), LPARAM(0)).0,
                0x10001
            );
        }

        on_private_desktop(
            concat!(module_path!(), "::typing_opens_the_hidden_start_search_bar"),
            exercise,
        );
    }

    #[test]
    fn home_scrollbar_keeps_the_grab_position_and_reaches_both_ends() {
        let view = Viewport { top: 100.0, bottom: 600.0 };
        let bar = HomeScrollbar::new(400.0, view, 2000.0, 4000.0);
        let grab = 8.0;
        assert_eq!(bar.offset(bar.thumb.y + grab, grab, 4000.0), 2000.0);
        assert_eq!(bar.offset(view.top - 20.0, grab, 4000.0), 0.0);
        assert_eq!(bar.offset(view.bottom + 20.0, grab, 4000.0), 4000.0);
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

    #[test]
    fn home_letter_rail_owns_right_edge_and_aligns_with_apps_top() {
        let layout = AppLayout::new(
            ['A', 'M', 'Z']
                .into_iter()
                .map(|initial| SearchEntry {
                    initial,
                    kind: EntryKind::App,
                    name: initial.to_string(),
                    path: PathBuf::from(format!("C:\\{initial}.lnk")),
                    subtitle: initial.to_string(),
                    installed_secs: 0,
                })
                .collect::<Vec<_>>()
                .into(),
        );
        let wf = 784.0f32;
        let view = Viewport { top: 86.0, bottom: 618.0 };
        let home = HomeLayout::new(wf, 3, 82.0, Some(4));
        for rows in [Rows::List, Rows::Grid] {
            let sections = layout.letter_sections(rows, home.apps_top());
            assert_eq!(sections.len(), 3);
            assert_eq!(sections[0].offset, home.apps_top());
            assert!(sections[2].offset > sections[0].offset);

            let rail = LetterRail::new(wf - 26.0, view.top, view.height() - 4.0, sections)
                .unwrap()
                .with_hit_x(wf - 34.0, wf);
            assert!(rail.hit_rect.contains(wf - 33.0, rail.rect.y + 5.0));
            assert!(rail.hit_rect.contains(wf - 1.0, rail.rect.y + 5.0));
        }
    }

    #[test]
    fn letter_rail_drag_shows_bubble_on_home_and_all_apps_with_search_focused() {
        use crate::flyouts::search_edit::windows_tests::on_private_desktop;
        use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
        use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MA_NOACTIVATE, MSG, PeekMessageW, PM_REMOVE, SendMessageW,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_TIMER,
        };

        struct Harness {
            menu: StartMenuFlyout,
            engine: Arc<RenderEngine>,
            cfg: Config,
            index: IndexStore,
        }

        thread_local! {
            static HARNESS: RefCell<Option<Harness>> = const { RefCell::new(None) };
        }

        unsafe fn dispatch_cb(_tag: usize, ev: PopupEvent) {
            HARNESS.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(h) = guard.as_mut() {
                        let _ = h.menu.handle_event(ev, &h.engine, &h.cfg, &h.index, &[]);
                    }
                }
            });
        }

        unsafe fn pump(hwnd: windows::Win32::Foundation::HWND) {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&msg);
            }
        }

        fn pack_pt(x_log: f32, y_log: f32, scale: f32) -> LPARAM {
            let x = (x_log * scale).round() as i16 as u16 as usize;
            let y = (y_log * scale).round() as i16 as u16 as usize;
            LPARAM(((y << 16) | x) as isize)
        }

        unsafe fn exercise() {
            let engine = Arc::new(RenderEngine::new().unwrap());
            let mut cfg = Config::default();
            cfg.start_default_all_apps = false;
            cfg.start_all_apps_grid = false;
            cfg.start_show_search_bar = true;
            cfg.animations_enabled = true;

            let apps: Arc<[SearchEntry]> = ('A'..='Z')
                .flat_map(|ch| {
                    (0..3).map(move |n| SearchEntry {
                        initial: ch,
                        kind: EntryKind::App,
                        name: format!("{ch} App {n}"),
                        subtitle: ch.to_string(),
                        path: PathBuf::from(format!("C:\\{ch}_{n}.lnk")),
                        installed_secs: 0,
                    })
                })
                .collect::<Vec<_>>()
                .into();
            let index = IndexStore { apps, ..Default::default() };
            let mon = MonitorDesc {
                handle: 0,
                bounds: RECT { left: 0, top: 0, right: 3840, bottom: 2160 },
                dpi: 192,
                is_primary: true,
                device_name: "PRIMARY".to_string(),
                refresh_hz: 60,
            };
            let scale = mon.scale();
            assert!((scale - 2.0).abs() < 0.01);

            let mut menu = StartMenuFlyout::new(&engine, 0, dispatch_cb).unwrap();
            menu.show(&engine, &cfg, &index, &[], POINT { x: 800, y: 2064 }, &mon);
            assert!(menu.search_presented_ok);
            assert!(menu.home_scrollbar.is_none());
            assert!(!menu.hits.iter().any(|(_, a)| matches!(a, StartAction::CloseLetterJump)));
            assert!(menu.hits.iter().any(|(_, a)| matches!(a, StartAction::ToggleGridList)));
            assert!(menu.host.search_has_focus());

            let rail = menu.letter_rail.as_ref().expect("unified page renders letter rail");
            let j_idx = rail.sections.iter().position(|s| s.initial == 'J').unwrap();
            let rail_x = rail.rect.x + rail.rect.w * 0.5;
            let j_y = rail.rect.y + (j_idx as f32 + 0.5) * rail.row_height();
            let z_y = rail.rect.y + rail.rect.h - rail.row_height() * 0.5;
            let hwnd = menu.host.hwnd;

            HARNESS.with(|cell| {
                *cell.borrow_mut() = Some(Harness { menu, engine, cfg, index });
            });

            // Clicking the popup body while owned SearchEdit has focus must not bounce activation.
            let ma = SendMessageW(hwnd, WM_MOUSEACTIVATE, WPARAM(hwnd.0 as usize), LPARAM(((WM_LBUTTONDOWN as isize) << 16) | 1));
            assert_eq!(ma.0, MA_NOACTIVATE as isize);

            // Hover over 'J' updates hover highlight & wave center through popup_wndproc.
            SendMessageW(hwnd, WM_MOUSEMOVE, WPARAM(0), pack_pt(rail_x, j_y, scale));
            pump(hwnd);
            HARNESS.with(|cell| {
                let g = cell.borrow();
                let h = g.as_ref().unwrap();
                assert_eq!(h.menu.letter_hovered, Some('J'));
                assert!(h.menu.letter_hover_y.is_some());
                assert!(h.menu.host.search_has_focus());
            });

            // Press on 'J' via real WM_LBUTTONDOWN starts bubble + capture + scroll.
            SendMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(1), pack_pt(rail_x, j_y, scale));
            pump(hwnd);
            HARNESS.with(|cell| {
                let g = cell.borrow();
                let h = g.as_ref().unwrap();
                assert_eq!(h.menu.letter_drag, Some('J'));
                assert!(h.menu.letter_feedback.is_some());
                assert_eq!(GetCapture(), hwnd);
                assert!(h.menu.host.search_has_focus());
            });

            // Drag to 'Z' and advance POP_REFRESH_TIMER.
            SendMessageW(hwnd, WM_MOUSEMOVE, WPARAM(1), pack_pt(rail_x, z_y, scale));
            std::thread::sleep(std::time::Duration::from_millis(25));
            SendMessageW(hwnd, WM_TIMER, WPARAM(crate::flyouts::POP_REFRESH_TIMER), LPARAM(0));
            pump(hwnd);
            HARNESS.with(|cell| {
                let g = cell.borrow();
                let h = g.as_ref().unwrap();
                assert_eq!(h.menu.letter_drag, Some('Z'));
                assert!(h.menu.scroll_y > 0.0);
                let motion = h.menu.letter_feedback.as_ref().unwrap();
                assert_eq!(motion.letter, 'Z');
                assert!(motion.position.value > j_y, "expected bubble to move down toward Z, got {}", motion.position.value);
            });

            // Release starts smooth bubble fade-out tail instead of dropping in 0ms.
            SendMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), pack_pt(rail_x, z_y, scale));
            pump(hwnd);
            HARNESS.with(|cell| {
                let g = cell.borrow();
                let h = g.as_ref().unwrap();
                assert!(h.menu.letter_drag.is_none());
                assert_ne!(GetCapture(), hwnd);
                let motion = h.menu.letter_feedback.as_ref().expect("fade-out feedback stays briefly");
                assert!(motion.is_released());
                assert!(motion.opacity(true) > 0.1);
            });

            std::thread::sleep(std::time::Duration::from_millis(270));
            SendMessageW(hwnd, WM_TIMER, WPARAM(crate::flyouts::POP_REFRESH_TIMER), LPARAM(0));
            pump(hwnd);
            HARNESS.with(|cell| {
                let mut g = cell.borrow_mut();
                let h = g.as_mut().unwrap();
                assert!(h.menu.letter_feedback.is_none());

                // Verify start_default_all_apps pre-scrolls unified page to All Apps with rail present.
                h.cfg.start_default_all_apps = true;
                h.menu.show(&h.engine, &h.cfg, &h.index, &[], POINT { x: 800, y: 2064 }, &mon);
                assert!(h.menu.scroll_y > 0.0);
                assert!(h.menu.letter_rail.is_some());
                assert!(h.menu.hits.iter().any(|(_, a)| matches!(a, StartAction::ToggleGridList)));
                *g = None;
            });
        }

        on_private_desktop(
            concat!(
                module_path!(),
                "::letter_rail_drag_shows_bubble_on_home_and_all_apps_with_search_focused"
            ),
            exercise,
        );
    }

    #[test]
    fn power_overlay_blocks_background_clicks_and_dismisses_cleanly() {
        let engine = RenderEngine::new().expect("render engine");
        let cfg = Config::default();
        let index = IndexStore::default();
        let mon = MonitorDesc {
            handle: 1,
            bounds: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
            dpi: 96,
            is_primary: true,
            device_name: "DISPLAY1".to_string(),
            refresh_hz: 60,
        };
        unsafe fn dummy_cb(_tag: usize, _ev: PopupEvent) {}
        let mut menu = StartMenuFlyout::new(&engine, 99, dummy_cb).expect("start menu");
        menu.last_mon = Some(mon.clone());
        menu.last_anchor = POINT { x: 960, y: 1020 };
        menu.host.set_size_and_place(784, 580, menu.last_anchor, &mon, true, &cfg);
        menu.host.visible = true;
        menu.search_presented_ok = true;
        menu.power_menu_open = true;
        menu.hits = vec![
            (HitRect::new(40.0, 120.0, 80.0, 80.0), StartAction::Launch(PathBuf::from("C:\\nonexistent\\app.exe"))),
            (HitRect::new(500.0, 420.0, 152.0, 32.0), StartAction::ConfirmRestart),
        ];
        menu.power_overlay_hits_start = Some(1);

        // Hover over background tile behind open power menu must not highlight background tile.
        let _ = menu.handle_event(PopupEvent::Move(60.0, 140.0), &engine, &cfg, &index, &[]);
        assert_eq!(menu.hovered, None);

        // Hover over overlay button inside slice must highlight index 1.
        let _ = menu.handle_event(PopupEvent::Move(520.0, 430.0), &engine, &cfg, &index, &[]);
        assert_eq!(menu.hovered, Some(1));

        // Clicking overlay button triggers ConfirmRestart -> sets power_confirm without closing overlay.
        let _ = menu.handle_event(PopupEvent::Up(520.0, 430.0), &engine, &cfg, &index, &[]);
        assert_eq!(menu.power_confirm, Some(PowerConfirmKind::Restart));

        // Clicking background hit outside overlay dismisses overlay instead of launching background tile.
        menu.search_presented_ok = true;
        let _ = menu.handle_event(PopupEvent::Up(60.0, 140.0), &engine, &cfg, &index, &[]);
        assert!(!menu.power_menu_open);
        assert_eq!(menu.power_confirm, None);
        menu.host.visible = false;
    }
}
