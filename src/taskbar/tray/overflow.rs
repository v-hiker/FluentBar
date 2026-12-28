use super::*;

// ---------- GPU DirectComposition DPI-Aware Tray Overflow Popup with Drag/Drop & Right-Click ----------

pub(super) const OVERFLOW_ANIM_TIMER: usize = 1;
pub(super) const OVERFLOW_MENU_TIMER: usize = 2;
pub(super) const OVERFLOW_CLICK_CLOSE_TIMER: usize = 3;
pub(super) const OVERFLOW_RECLAIM_FOCUS_TIMER: usize = 4;
pub(super) const OVERFLOW_OUTSIDE_CLICK_TIMER: usize = 5;
pub(super) const TRAY_DRAG_THRESHOLD_DIP: f32 = 8.0;
pub(super) const OVERFLOW_GRID_X: f32 = 14.0;
pub(super) const OVERFLOW_GRID_Y: f32 = 12.0;
pub(super) const OVERFLOW_TILE_SIZE: f32 = 40.0;
pub(super) const OVERFLOW_COLS: usize = 5;
pub(super) const OVERFLOW_ROWS_VIS: usize = 5;

pub(super) fn overflow_grid_span(cells: usize, pitch: f32) -> f32 {
    OVERFLOW_TILE_SIZE + cells.saturating_sub(1) as f32 * pitch
}

pub(super) fn overflow_cell_rect(index: usize, cols: usize, cw: f32, ch: f32) -> HitRect {
    HitRect::new(
        OVERFLOW_GRID_X + (index % cols) as f32 * cw,
        OVERFLOW_GRID_Y + (index / cols) as f32 * ch,
        OVERFLOW_TILE_SIZE,
        OVERFLOW_TILE_SIZE,
    )
}

pub(crate) fn overflow_reposition_swp_flags(
    already_visible: bool,
    activate: bool,
) -> SET_WINDOW_POS_FLAGS {
    let mut flags = SWP_SHOWWINDOW
        | if activate {
            SET_WINDOW_POS_FLAGS(0)
        } else {
            SWP_NOACTIVATE
        };
    if already_visible && !activate {
        flags |= SWP_NOZORDER;
    }
    flags
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncomingDragZone {
    InsidePanel,
    BridgeOrChevron,
    Outside,
}

pub(crate) fn classify_incoming_drag_zone(
    screen_pt: POINT,
    pop_rc: RECT,
    chev_rc: RECT,
    bar_edge_y: i32,
    edge: BarEdge,
    scale: f32,
) -> IncomingDragZone {
    let sc = scale.max(1.0);
    let pad = (14.0 * sc).round() as i32;
    let gap_pad = (4.0 * sc).round() as i32;
    let chev_pad = (12.0 * sc).round() as i32;
    let corridor_pad = (12.0 * sc).round() as i32;

    if edge.is_vertical() {
        let chev_bot_limit = chev_rc.bottom + (2.0 * sc).round() as i32;
        let in_taskbar_band = match edge {
            BarEdge::Left => screen_pt.x <= bar_edge_y,
            BarEdge::Right => screen_pt.x >= bar_edge_y,
            _ => unreachable!(),
        };
        if in_taskbar_band && screen_pt.y > chev_bot_limit {
            return IncomingDragZone::Outside;
        }
        let (in_left, in_right) = match edge {
            BarEdge::Left => ((pop_rc.left - gap_pad).max(bar_edge_y + 1), pop_rc.right + pad),
            BarEdge::Right => (pop_rc.left - pad, (pop_rc.right + gap_pad).min(bar_edge_y - 1)),
            _ => unreachable!(),
        };
        if screen_pt.y >= pop_rc.top - pad
            && screen_pt.y <= pop_rc.bottom + pad
            && screen_pt.x >= in_left
            && screen_pt.x <= in_right
        {
            return IncomingDragZone::InsidePanel;
        }
        if screen_pt.x >= chev_rc.left - chev_pad
            && screen_pt.x <= chev_rc.right + chev_pad
            && screen_pt.y >= chev_rc.top - chev_pad
            && screen_pt.y <= chev_bot_limit
        {
            return IncomingDragZone::BridgeOrChevron;
        }
        let corr_top = pop_rc.top.min(chev_rc.top) - corridor_pad;
        let corr_bot = pop_rc.bottom.max(chev_rc.bottom) + corridor_pad;
        let (corr_left, corr_right) = if screen_pt.y <= chev_bot_limit {
            match edge {
                BarEdge::Left => (chev_rc.left - chev_pad, pop_rc.left + pad),
                BarEdge::Right => (pop_rc.right - pad, chev_rc.right + chev_pad),
                _ => unreachable!(),
            }
        } else {
            match edge {
                BarEdge::Left => (bar_edge_y + 1, pop_rc.left + pad),
                BarEdge::Right => (pop_rc.right - pad, bar_edge_y - 1),
                _ => unreachable!(),
            }
        };
        if screen_pt.x >= corr_left
            && screen_pt.x <= corr_right
            && screen_pt.y >= corr_top
            && screen_pt.y <= corr_bot
        {
            return IncomingDragZone::BridgeOrChevron;
        }
        return IncomingDragZone::Outside;
    }

    let chev_right_limit = chev_rc.right + (2.0 * sc).round() as i32;
    let in_taskbar_band = match edge {
        BarEdge::Bottom => screen_pt.y >= bar_edge_y,
        BarEdge::Top => screen_pt.y <= bar_edge_y,
        _ => unreachable!(),
    };
    if in_taskbar_band && screen_pt.x > chev_right_limit {
        return IncomingDragZone::Outside;
    }

    let (in_top, in_bot) = match edge {
        BarEdge::Bottom => (pop_rc.top - pad, (pop_rc.bottom + gap_pad).min(bar_edge_y - 1)),
        BarEdge::Top => ((pop_rc.top - gap_pad).max(bar_edge_y + 1), pop_rc.bottom + pad),
        _ => unreachable!(),
    };
    if screen_pt.x >= pop_rc.left - pad
        && screen_pt.x <= pop_rc.right + pad
        && screen_pt.y >= in_top
        && screen_pt.y <= in_bot
    {
        return IncomingDragZone::InsidePanel;
    }

    if screen_pt.x >= chev_rc.left - chev_pad
        && screen_pt.x <= chev_right_limit
        && screen_pt.y >= chev_rc.top - chev_pad
        && screen_pt.y <= chev_rc.bottom + chev_pad
    {
        return IncomingDragZone::BridgeOrChevron;
    }

    let corr_left = pop_rc.left.min(chev_rc.left) - corridor_pad;
    let corr_right = pop_rc.right.max(chev_rc.right) + corridor_pad;
    let (corr_top, corr_bot) = if screen_pt.x <= chev_right_limit {
        match edge {
            BarEdge::Bottom => (pop_rc.bottom - pad, chev_rc.bottom + chev_pad),
            BarEdge::Top => (chev_rc.top - chev_pad, pop_rc.top + pad),
            _ => unreachable!(),
        }
    } else {
        match edge {
            BarEdge::Bottom => (pop_rc.bottom - pad, bar_edge_y - 1),
            BarEdge::Top => (bar_edge_y + 1, pop_rc.top + pad),
            _ => unreachable!(),
        }
    };
    if screen_pt.x >= corr_left
        && screen_pt.x <= corr_right
        && screen_pt.y >= corr_top
        && screen_pt.y <= corr_bot
    {
        return IncomingDragZone::BridgeOrChevron;
    }
    IncomingDragZone::Outside
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_tray_overflow_grid(
    icon_count: usize,
    layout: TrayOverflowLayout,
    fixed_count: u8,
    scrollable: bool,
    max_w: f32,
    max_h: f32,
    cw: f32,
    ch: f32,
) -> (i32, i32, usize, usize) {
    let cw_eff = cw.max(1.0);
    let ch_eff = ch.max(1.0);
    let fitting_cells = |extent: f32, pad: f32, pitch: f32| {
        (((extent - pad * 2.0 - OVERFLOW_TILE_SIZE) / pitch).floor() as isize).max(0) as usize + 1
    };
    let max_fit_cols = fitting_cells(max_w, OVERFLOW_GRID_X, cw_eff);
    let max_fit_rows = fitting_cells(max_h, OVERFLOW_GRID_Y, ch_eff);
    let target = fixed_count.clamp(2, 10) as usize;

    let (cols, vis_rows) = match layout {
        TrayOverflowLayout::FixedColumns => {
            let cols = target.min(max_fit_cols).max(1);
            let total_rows = if icon_count == 0 {
                1
            } else {
                icon_count.div_ceil(cols)
            };
            let vis_rows = if scrollable {
                total_rows.min(OVERFLOW_ROWS_VIS).min(max_fit_rows)
            } else {
                total_rows.min(max_fit_rows)
            };
            (cols, vis_rows.max(1))
        }
        TrayOverflowLayout::FixedRows => {
            let rows_target = target.min(max_fit_rows).max(1);
            if icon_count == 0 {
                (OVERFLOW_COLS.min(max_fit_cols).max(1), 1)
            } else {
                let cols = icon_count.div_ceil(rows_target).clamp(1, max_fit_cols);
                let total_rows = icon_count.div_ceil(cols);
                let vis_rows = if scrollable {
                    total_rows.min(rows_target).min(max_fit_rows)
                } else {
                    total_rows.min(max_fit_rows)
                };
                (cols, vis_rows.max(1))
            }
        }
    };

    let grid_w = OVERFLOW_GRID_X * 2.0 + overflow_grid_span(cols, cw_eff);
    let w_log = if icon_count == 0 {
        (grid_w.max(200.0).ceil() as i32).min((max_w.floor() as i32).max(1))
    } else {
        (grid_w.ceil() as i32)
            .max(96)
            .min((max_w.floor() as i32).max(1))
    };
    let grid_h = OVERFLOW_GRID_Y * 2.0 + overflow_grid_span(vis_rows, ch_eff);
    let h_log = (grid_h.ceil() as i32).min((max_h.floor() as i32).max(1));
    (w_log, h_log, cols, vis_rows)
}

thread_local! {
    pub(super) static TRAY_BITMAP_KEY_SCRATCH: RefCell<String> = const { RefCell::new(String::new()) };
}

pub(super) fn with_tray_bitmap_key<T>(key: &str, dark: bool, use_key: impl FnOnce(&(String, bool)) -> T) -> T {
    TRAY_BITMAP_KEY_SCRATCH.with(|cell| {
        let Ok(mut scratch) = cell.try_borrow_mut() else {
            return use_key(&(key.to_owned(), dark));
        };
        scratch.clear();
        scratch.push_str(key);
        let probe = (std::mem::take(&mut *scratch), dark);
        let result = use_key(&probe);
        *scratch = probe.0;
        result
    })
}

pub fn resolve_tray_bitmap_cached(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    cache: &mut HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    ic: &TrayIconEntry,
    dark: bool,
) -> Option<ID2D1Bitmap> {
    if ic.attention.native_blank {
        return None;
    }
    let (revision, hicon, pixels) = ic.attention.steady_art.as_ref().map_or(
        (ic.icon_rev, ic.hicon, &ic.icon_pixels),
        |art| (art.revision, art.hicon, &art.pixels),
    );
    let cached = with_tray_bitmap_key(&ic.key, dark, |probe| {
        cache.get(probe).filter(|(rev, _)| *rev == revision).map(|(_, hit)| hit.clone())
    });
    if let Some(hit) = cached {
        return hit;
    }
    let mut bmp = None;
    if let Some((w, h, px)) = pixels {
        bmp = bgra_to_d2d_bitmap(dc, *w, *h, px, Some(dark));
    }
    if bmp.is_none() && hicon != 0 {
        if let Some((w, h, px)) = extract_hicon_premul_bgra(HICON(hicon as *mut _)) {
            bmp = bgra_to_d2d_bitmap(dc, w, h, &px, Some(dark));
        }
    }
    if bmp.is_none() && (!ic.exe_path.is_empty() || ic.owner_hwnd != 0) {
        bmp = extract_d2d_icon_adapted(dc, &ic.exe_path, ic.owner_hwnd, dark);
    }
    with_tray_bitmap_key(&ic.key, dark, |probe| {
        if let Some(slot) = cache.get_mut(probe) {
            *slot = (revision, bmp.clone());
        } else {
            cache.insert((ic.key.clone(), dark), (revision, bmp.clone()));
        }
    });
    bmp
}

pub fn draw_tray_icon_or_fallback(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    engine: &RenderEngine,
    cache: &mut HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    ic: &TrayIconEntry,
    dark: bool,
    pal: &ThemePalette,
    dst: D2D_RECT_F,
) {
    draw_tray_icon_or_fallback_alpha(dc, engine, cache, ic, dark, pal, dst, 1.0);
}

pub fn draw_tray_icon_or_fallback_alpha(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    engine: &RenderEngine,
    cache: &mut HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    ic: &TrayIconEntry,
    dark: bool,
    pal: &ThemePalette,
    dst: D2D_RECT_F,
    opacity: f32,
) {
    if ic.attention.native_blank {
        return;
    }
    let op = opacity.clamp(0.0, 1.0);
    if let Some(bmp) = resolve_tray_bitmap_cached(dc, cache, ic, dark) {
        draw_bitmap_alpha(dc, &bmp, dst, op);
        return;
    }
    let w = (dst.right - dst.left).max(12.0);
    let h = (dst.bottom - dst.top).max(12.0);
    fill_round_rect(
        dc,
        dst.left,
        dst.top,
        w,
        h,
        4.0,
        pal.pill_bg.with_alpha(pal.pill_bg.a * op),
    );
    stroke_round_rect(
        dc,
        dst.left + 0.5,
        dst.top + 0.5,
        w - 1.0,
        h - 1.0,
        4.0,
        1.0,
        pal.accent.with_alpha(0.55 * op),
    );
    let source = if !ic.tooltip.trim().is_empty() {
        ic.tooltip.trim()
    } else if !ic.exe_name.trim().is_empty() {
        ic.exe_name.trim()
    } else {
        "?"
    };
    let badge: String = source
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "\u{E74C}".to_string());
    let fmt = if badge.starts_with('\u{E74C}') {
        &engine.fonts.icon_xs
    } else {
        &engine.fonts.caption_bold
    };
    draw_text(
        dc,
        &badge,
        fmt,
        dst.left,
        dst.top,
        w,
        h,
        pal.accent.with_alpha(pal.accent.a * op),
    );
}

pub struct TrayOverflowPopup {
    pub hwnd: HWND,
    engine: Arc<RenderEngine>,
    surface: DCompSurface,
    surface_gen: u64,
    notify_hwnd: HWND,
    pub visible: bool,
    pub owner_bar_idx: Option<usize>,
    pub escape_focus_hwnd: HWND,
    pub last_deactivated_at: Option<Instant>,
    backdrop: PopupBackdrop,
    last_w_px: i32,
    last_h_px: i32,
    hit_items: Vec<(HitRect, TrayIconEntry)>,
    icon_bitmaps: HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    hovered: Option<usize>,
    drag_id: Option<String>,
    drag_key: Option<String>,
    drag_start_scr: POINT,
    drag_active: bool,
    drag_cursor_log: (f32, f32),
    drag_grab_off: (f32, f32),
    drag_outside: bool,
    incoming_drag: bool,
    drag_lift: Spring,
    pop_spring: Spring,
    offset_x: Vec<Spring>,
    offset_y: Vec<Spring>,
    last_frame: Instant,
    anim_timer_running: bool,
    pub(super) menu_guard_until: Option<Instant>,
    attached_context_menu: Option<HWND>,
    pub(super) menu_owner_pid: u32,
    menu_owner_tid: u32,
    menu_owner_hwnd: isize,
    menu_pre_existing_popups: HashSet<isize>,
    menu_anchor_rc: RECT,
    pub(super) menu_seen_popup: bool,
    menu_repositioned: bool,
    menu_absent_ticks: u8,
    menu_started_at: Option<Instant>,
    pub(crate) pending_click_close: bool,
    shown_at: Option<Instant>,
    show_focus_reclaims: u8,
    outside_prev_btn_down: bool,
    last_click: Option<(String, Instant)>,
    last_mclick: Option<(String, Instant)>,
    suppress_mbutton_up_until: Option<Instant>,
    scroll_row: usize,
    last_icons: Vec<TrayIconEntry>,
    attention_pulses: AttentionPulses,
    attention_effect: TrayNotificationEffect,
    attention_animations_enabled: bool,
    attention_animating: bool,
    last_anchor_x: i32,
    last_anchor_y: i32,
    last_mon: Option<MonitorDesc>,
    placement_store: Option<Arc<Mutex<TrayPlacementState>>>,
    scale: f32,
    edge: BarEdge,
    dark: bool,
    opacity: f32,
    material: BackdropMaterial,
    glass_blur: f32,
    liquid_specular: bool,
    glass_highlight: f32,
    lang: Lang,
    pal: ThemePalette,
    sampled_backdrop_luma: Option<f32>,
    inner_gap: f32,
    layout_mode: TrayOverflowLayout,
    fixed_count: u8,
    scrollable: bool,
    pub pending_actions: Vec<OverflowAction>,
}

pub(super) static OVERFLOW_ACTIVE_PTR: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

impl TrayOverflowPopup {
    pub fn new(engine: Arc<RenderEngine>, notify_hwnd: HWND) -> Option<Self> {
        let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
        unsafe {
            let cls = to_wide("BattenTrayOverflow");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(overflow_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let title = to_wide("TrayOverflow");
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                260,
                200,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;
            let hwnd_guard = HwndGuard::new(hwnd);
            let no_trans = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
                &no_trans as *const _ as *const _,
                std::mem::size_of_val(&no_trans) as u32,
            );
            let surface = DCompSurface::new_popup(&engine, hwnd, 1, 1).ok()?;
            let _ = ShowWindow(hwnd, SW_HIDE);
            Some(Self {
                hwnd: hwnd_guard.disarm(),
                engine,
                surface,
                surface_gen: 0,
                notify_hwnd,
                visible: false,
                owner_bar_idx: None,
                escape_focus_hwnd: HWND::default(),
                last_deactivated_at: None,
                backdrop: PopupBackdrop::new(),
                last_w_px: 220,
                last_h_px: 72,
                hit_items: Vec::new(),
                icon_bitmaps: HashMap::new(),
                hovered: None,
                drag_id: None,
                drag_key: None,
                drag_start_scr: POINT::default(),
                drag_active: false,
                drag_cursor_log: (0.0, 0.0),
                drag_grab_off: (0.0, 0.0),
                drag_outside: false,
                incoming_drag: false,
                drag_lift: Spring::new(0.0, 0.14, 0.12),
                pop_spring: Spring::new(1.0, 0.19, 0.0),
                offset_x: Vec::new(),
                offset_y: Vec::new(),
                last_frame: Instant::now(),
                anim_timer_running: false,
                menu_guard_until: None,
                attached_context_menu: None,
                menu_owner_pid: 0,
                menu_owner_tid: 0,
                menu_owner_hwnd: 0,
                menu_pre_existing_popups: HashSet::new(),
                menu_anchor_rc: RECT::default(),
                menu_seen_popup: false,
                menu_repositioned: false,
                menu_absent_ticks: 0,
                menu_started_at: None,
                pending_click_close: false,
                shown_at: None,
                show_focus_reclaims: 0,
                outside_prev_btn_down: false,
                last_click: None,
                last_mclick: None,
                suppress_mbutton_up_until: None,
                scroll_row: 0,
                last_icons: Vec::new(),
                attention_pulses: AttentionPulses::default(),
                attention_effect: TrayNotificationEffect::default(),
                attention_animations_enabled: true,
                attention_animating: false,
                last_anchor_x: 0,
                last_anchor_y: 0,
                last_mon: None,
                placement_store: None,
                scale: 1.0,
                edge: BarEdge::Bottom,
                dark: true,
                opacity: 0.78,
                material: BackdropMaterial::Mica,
                glass_blur: 0.65,
                liquid_specular: true,
                glass_highlight: 0.80,
                lang: Lang::ZhCn,
                pal: ThemePalette::for_mode(true, 0.78, BackdropMaterial::Mica),
                sampled_backdrop_luma: None,
                inner_gap: 6.0,
                layout_mode: TrayOverflowLayout::FixedColumns,
                fixed_count: 5,
                scrollable: false,
                pending_actions: Vec::new(),
            })
        }
    }

    pub fn bind_ptr(&mut self) {
        OVERFLOW_ACTIVE_PTR.store(self as *mut Self as isize, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn set_placement_store(&mut self, store: Arc<Mutex<TrayPlacementState>>) {
        self.placement_store = Some(store);
    }

    pub fn was_just_deactivated(&self, window: Duration) -> bool {
        self.last_deactivated_at
            .map(|t| t.elapsed() <= window)
            .unwrap_or(false)
    }

    pub fn clear_deactivated(&mut self) {
        self.last_deactivated_at = None;
    }

    fn apply_pop_transform(&self) {
        if (self.pop_spring.value - 1.0).abs() <= 1e-4 && self.pop_spring.velocity.abs() <= 1e-4 {
            self.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
            self.backdrop
                .set_visual_transform_anchored(1.0, 0.5, 0.5, 0.0, 0.0);
            return;
        }
        let s = self.pop_spring.value.clamp(0.97, 1.0);
        let prog = ((1.0 - s) / 0.03).clamp(0.0, 1.0);
        let dir = match self.edge {
            BarEdge::Top => -1.0,
            BarEdge::Bottom => 1.0,
            BarEdge::Left | BarEdge::Right => 0.0,
        };
        let py = match self.edge {
            BarEdge::Top => 0.0,
            BarEdge::Bottom => 1.0,
            BarEdge::Left | BarEdge::Right => 0.5,
        };
        let dy = prog * 5.0 * self.scale * dir;
        self.surface
            .set_visual_transform_anchored(s, 0.5, py, 0.0, dy);
        self.backdrop
            .set_visual_transform_anchored(s, 0.5, py, 0.0, dy);
    }

    fn sync_springs(&mut self) {
        let n = self.last_icons.len();
        while self.offset_x.len() < n {
            self.offset_x.push(Spring::new(0.0, 0.16, 0.08));
        }
        self.offset_x.truncate(n);
        while self.offset_y.len() < n {
            self.offset_y.push(Spring::new(0.0, 0.16, 0.08));
        }
        self.offset_y.truncate(n);
    }

    fn ensure_anim_timer(&mut self) {
        if !self.anim_timer_running {
            if self.last_frame.elapsed() > Duration::from_millis(50) {
                self.last_frame = Instant::now();
            }
            let hz = self.last_mon.as_ref().map(|m| m.refresh_hz).unwrap_or(60);
            let interval = crate::native::frame_interval_ms(hz);
            unsafe {
                let _ = SetTimer(self.hwnd, OVERFLOW_ANIM_TIMER, interval, None);
            }
            self.anim_timer_running = true;
        }
    }

    fn stop_anim_timer(&mut self) {
        if self.anim_timer_running {
            unsafe {
                let _ = KillTimer(self.hwnd, OVERFLOW_ANIM_TIMER);
            }
            self.anim_timer_running = false;
        }
    }

    fn spring_is_active(sp: &Spring) -> bool {
        (sp.value - sp.target).abs() > 0.0 || sp.velocity.abs() > 0.0
    }

    pub fn is_animating(&self) -> bool {
        self.visible
            && (self.drag_active
                || Self::spring_is_active(&self.pop_spring)
                || Self::spring_is_active(&self.drag_lift)
                || self.offset_x.iter().any(Self::spring_is_active)
                || self.offset_y.iter().any(Self::spring_is_active))
    }

    pub fn tick_vsync(&mut self) -> bool {
        self.stop_anim_timer();
        if !self.is_animating() {
            return false;
        }
        self.step_animation();
        self.is_animating()
    }

    fn step_animation(&mut self) -> bool {
        let mut grid_moving = false;
        if self.drag_active && !self.incoming_drag && !crate::native::is_primary_mouse_button_down() {
            let drag_id = self.drag_id.take();
            let drag_key = self.drag_key.take();
            let was_outside = self.drag_outside;
            self.drag_active = false;
            self.drag_outside = false;
            self.drag_lift.set_target(0.0);
            unsafe {
                if GetCapture() == self.hwnd {
                    let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
                    let _ = ReleaseCapture();
                }
            }
            self.emit_action(OverflowAction::DragPromoteCancel);
            self.emit_action(OverflowAction::DragOutsideState(false));
            if was_outside {
                if let (Some(id), Some(key)) = (drag_id, drag_key) {
                    let mut cursor = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut cursor);
                    }
                    self.emit_action(OverflowAction::PromoteAt {
                        id,
                        key,
                        screen_x: cursor.x,
                        screen_y: cursor.y,
                        source_bar_idx: self.owner_bar_idx,
                    });
                }
                self.hide();
                return false;
            }
            grid_moving = true;
        }

        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.033);
        self.last_frame = now;
        let mut moving = self.drag_lift.step(dt);
        let pop_was_active = Self::spring_is_active(&self.pop_spring);
        let pop_moving = self.pop_spring.step(dt);
        if pop_moving || pop_was_active {
            if !pop_moving {
                self.pop_spring.snap(self.pop_spring.target);
            }
            self.apply_pop_transform();
            moving |= pop_moving;
        }

        for sp in self.offset_x.iter_mut().chain(&mut self.offset_y) {
            let was_active = Self::spring_is_active(sp);
            sp.set_target(0.0);
            sp.step(dt);
            if sp.value.abs() < 0.05 && sp.velocity.abs() < 0.2 {
                sp.snap(0.0);
            }
            let active = Self::spring_is_active(sp);
            grid_moving |= active || was_active;
            moving |= active;
        }
        if self.visible {
            if grid_moving || self.drag_active {
                self.redraw(false);
                if pop_moving || pop_was_active {
                    self.backdrop.commit_sync();
                }
            } else if pop_moving || pop_was_active {
                let _ = self.surface.commit_transform();
                self.backdrop.commit_sync();
            }
        }
        if !moving && !self.drag_active {
            self.stop_anim_timer();
        }
        moving || self.drag_active
    }

    fn clear_menu_guard(&mut self) {
        self.menu_guard_until = None;
        self.attached_context_menu = None;
        self.menu_owner_pid = 0;
        self.menu_owner_tid = 0;
        self.menu_owner_hwnd = 0;
        self.menu_pre_existing_popups.clear();
        self.menu_anchor_rc = RECT::default();
        self.menu_seen_popup = false;
        self.menu_repositioned = false;
        self.menu_absent_ticks = 0;
        self.menu_started_at = None;
        unsafe {
            let _ = KillTimer(self.hwnd, OVERFLOW_MENU_TIMER);
        }
    }

    pub(crate) fn attach_context_menu(&mut self, menu: HWND, anchor: POINT) -> bool {
        if !self.visible
            || self.menu_guard_until.is_none()
            || self.menu_owner_pid != std::process::id()
        {
            return false;
        }
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut rect).is_err() } {
            return false;
        }
        if !unsafe { PtInRect(&rect, anchor).as_bool() } {
            return false;
        }
        self.attached_context_menu = Some(menu);
        self.menu_seen_popup = true;
        true
    }

    pub(crate) fn owns_context_menu(&self, menu: HWND) -> bool {
        self.attached_context_menu == Some(menu)
    }

    pub fn finish_context_menu(&mut self, menu_hwnd: HWND, return_focus: bool) {
        if !self.owns_context_menu(menu_hwnd) {
            return;
        }
        self.clear_menu_guard();
        if !self.visible {
            return;
        }
        if return_focus {
            let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
            }
        } else {
            let mut cursor = POINT::default();
            let mut rect = RECT::default();
            let cursor_outside = unsafe {
                GetCursorPos(&mut cursor).is_ok()
                    && GetWindowRect(self.hwnd, &mut rect).is_ok()
                    && !PtInRect(&rect, cursor).as_bool()
            };
            if cursor_outside {
                self.hide();
            }
        }
    }

    #[inline]
    fn cell_w(&self) -> f32 {
        40.0 + self.inner_gap.clamp(0.0, 24.0)
    }

    #[inline]
    fn cell_h(&self) -> f32 {
        38.0 + self.inner_gap.clamp(0.0, 24.0)
    }

    fn grid_dims(&self) -> (i32, i32, usize, usize) {
        let cw = self.cell_w();
        let ch = self.cell_h();
        let (max_w, max_h) = self
            .last_mon
            .as_ref()
            .map(|m| {
                let wa = m.work_area();
                let sc = m.scale().max(1.0);
                let wa_w = ((wa.right - wa.left) as f32 / sc).max(1.0);
                let wa_h = ((wa.bottom - wa.top) as f32 / sc).max(1.0);
                let mx = (wa_w / 6.0).clamp(0.0, 8.0) * 2.0;
                let my = (wa_h / 6.0).clamp(0.0, 8.0) * 2.0;
                ((wa_w - mx).max(1.0), (wa_h - my).max(1.0))
            })
            .unwrap_or((1920.0, 1080.0));
        compute_tray_overflow_grid(
            self.last_icons.len(),
            self.layout_mode,
            self.fixed_count,
            self.scrollable,
            max_w,
            max_h,
            cw,
            ch,
        )
    }

    fn compute_popup_pos(&self, w_px: i32, h_px: i32, sc: f32) -> (i32, i32) {
        let mon_bounds = self.last_mon.as_ref().map(|m| m.work_area()).unwrap_or(RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        });
        let pad = (8.0 * sc).round() as i32;
        match self.edge {
            BarEdge::Top => (
                (self.last_anchor_x - w_px / 2)
                    .clamp(mon_bounds.left + pad, (mon_bounds.right - w_px - pad).max(mon_bounds.left + pad)),
                (self.last_anchor_y + pad)
                    .clamp(mon_bounds.top + pad, (mon_bounds.bottom - h_px - pad).max(mon_bounds.top + pad)),
            ),
            BarEdge::Bottom => (
                (self.last_anchor_x - w_px / 2)
                    .clamp(mon_bounds.left + pad, (mon_bounds.right - w_px - pad).max(mon_bounds.left + pad)),
                (self.last_anchor_y - h_px - pad)
                    .clamp(mon_bounds.top + pad, (mon_bounds.bottom - h_px - pad).max(mon_bounds.top + pad)),
            ),
            BarEdge::Left => (
                (self.last_anchor_x + pad)
                    .clamp(mon_bounds.left + pad, (mon_bounds.right - w_px - pad).max(mon_bounds.left + pad)),
                (self.last_anchor_y - h_px / 2)
                    .clamp(mon_bounds.top + pad, (mon_bounds.bottom - h_px - pad).max(mon_bounds.top + pad)),
            ),
            BarEdge::Right => (
                (self.last_anchor_x - w_px - pad)
                    .clamp(mon_bounds.left + pad, (mon_bounds.right - w_px - pad).max(mon_bounds.left + pad)),
                (self.last_anchor_y - h_px / 2)
                    .clamp(mon_bounds.top + pad, (mon_bounds.bottom - h_px - pad).max(mon_bounds.top + pad)),
            ),
        }
    }

    fn apply_adaptive_theme(&mut self, cfg: &Config, sample_if_hidden: bool) {
        if sample_if_hidden && !self.visible {
            if matches!(
                self.material,
                BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
            ) {
                let (w_log, h_log, _, _) = self.grid_dims();
                let sc = self.scale;
                let w_px = (w_log as f32 * sc).round() as i32;
                let h_px = (h_log as f32 * sc).round() as i32;
                let (px, py) = self.compute_popup_pos(w_px, h_px, sc);
                self.sampled_backdrop_luma =
                    crate::render::sample_live_rect_luma(px, py, w_px, h_px);
            } else {
                self.sampled_backdrop_luma = None;
            }
        }
        self.dark = crate::render::resolve_flyout_dark_mode(cfg, self.sampled_backdrop_luma);
        self.pal = ThemePalette::for_flyout_with_dark(cfg, self.dark);
    }

    pub fn invalidate_backdrop(&mut self) {
        let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
        self.backdrop.invalidate();
    }

    pub fn refresh_theme_if_visible(&mut self, cfg: &Config) {
        let layout_changed = self.layout_mode != cfg.tray_overflow_layout
            || self.fixed_count != cfg.tray_overflow_fixed_count.clamp(2, 10)
            || self.scrollable != cfg.tray_overflow_scrollable
            || (self.inner_gap - cfg.tray_inner_gap.clamp(0.0, 24.0)).abs() > 0.1;
        self.opacity = cfg.effective_flyout_glass_opacity();
        self.material = cfg.effective_flyout_material();
        self.glass_blur = cfg.effective_flyout_glass_blur();
        self.liquid_specular = cfg.liquid_specular;
        self.glass_highlight = cfg.dock_highlight_strength;
        self.lang = Lang::resolve(cfg.language);
        self.inner_gap = cfg.tray_inner_gap.clamp(0.0, 24.0);
        self.layout_mode = cfg.tray_overflow_layout;
        self.fixed_count = cfg.tray_overflow_fixed_count.clamp(2, 10);
        self.scrollable = cfg.tray_overflow_scrollable;
        self.apply_adaptive_theme(cfg, false);
        if self.visible {
            {
                let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
                self.backdrop.sync_from_params(
                    self.hwnd,
                    self.dark,
                    self.material,
                    self.glass_blur,
                    self.opacity,
                    self.glass_highlight,
                    self.liquid_specular,
                    self.scale,
                    self.last_w_px,
                    self.last_h_px,
                    true,
                );
            }
            self.redraw(layout_changed);
        }
    }

    fn screen_rect_for_hit(&self, r: HitRect) -> RECT {
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut wr);
        }
        let sc = self.scale.max(1.0);
        RECT {
            left: wr.left + (r.x * sc).round() as i32,
            top: wr.top + (r.y * sc).round() as i32,
            right: wr.left + ((r.x + r.w) * sc).round() as i32,
            bottom: wr.top + ((r.y + r.h) * sc).round() as i32,
        }
    }

    fn hovered_icon_key(&self) -> Option<&str> {
        self.hovered
            .and_then(|index| self.hit_items.get(index))
            .map(|(_, icon)| icon.key.as_str())
    }

    fn emit_hover_changed(&mut self) {
        let hovered = self.hovered
            .and_then(|index| self.hit_items.get(index))
            .map(|(rect, icon)| (icon.clone(), self.screen_rect_for_hit(*rect)));
        self.emit_action(OverflowAction::HoverChanged(hovered));
    }

    fn hit_screen_rect(&self, x_log: f32, y_log: f32) -> Option<(TrayIconEntry, RECT)> {
        let (r, ic) = self.hit_items.iter().find(|(r, _)| r.contains(x_log, y_log))?;
        let rc = self.screen_rect_for_hit(*r);
        self.record_icon_placement(ic, rc);
        Some((ic.clone(), rc))
    }

    pub fn update_icons_if_visible(
        &mut self,
        icons: &[TrayIconEntry],
        all_live_keys: &HashSet<&str>,
        inner_gap: f32,
    ) {
        let inner_gap = inner_gap.clamp(0.0, 24.0);
        let gap_changed = self.inner_gap != inner_gap;
        if self.visible
            && !self.drag_active
            && self.drag_key.is_none()
            && !gap_changed
            && self.last_icons.len() == icons.len()
            && self.last_icons.iter().zip(icons).all(|(old, new)| old.visual_eq(new))
        {
            return;
        }
        let prev_len = self.last_icons.len();
        let was_drag_active = self.drag_active;
        if self.drag_active {
            if let Some(dk) = self.drag_key.clone() {
                let incoming_map: HashMap<&str, &TrayIconEntry> =
                    icons.iter().map(|ic| (ic.key.as_str(), ic)).collect();
                let mut placed: HashSet<String> = HashSet::with_capacity(icons.len() + 1);
                let mut merged = Vec::with_capacity(icons.len() + 1);
                for old in &self.last_icons {
                    if let Some(&fresh) = incoming_map.get(old.key.as_str()) {
                        merged.push(fresh.clone());
                        placed.insert(old.key.clone());
                    } else if self.incoming_drag
                        && old.key == dk
                        && all_live_keys.contains(dk.as_str())
                    {
                        merged.push(old.clone());
                        placed.insert(old.key.clone());
                    }
                }
                for ic in icons {
                    if placed.insert(ic.key.clone()) {
                        merged.push(ic.clone());
                    }
                }
                self.last_icons = merged;
            } else {
                self.last_icons = icons.to_vec();
            }
        } else {
            self.last_icons = icons.to_vec();
        }
        let icon_keys: HashSet<&str> = self.last_icons.iter().map(|ic| ic.key.as_str()).collect();
        self.icon_bitmaps
            .retain(|(k, _), _| icon_keys.contains(k.as_str()));
        if let Some(ref dkey) = self.drag_key {
            let drag_still_present = all_live_keys.contains(dkey.as_str())
                && self.last_icons.iter().any(|ic| &ic.key == dkey);
            if !drag_still_present {
                self.drag_id = None;
                self.drag_key = None;
                self.drag_active = false;
                self.drag_outside = false;
                self.incoming_drag = false;
                self.drag_lift.snap(0.0);
                self.drag_lift.set_target(0.0);
                unsafe {
                    if GetCapture() == self.hwnd {
                        let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
                        let _ = ReleaseCapture();
                    }
                }
                self.emit_action(OverflowAction::DragPromoteCancel);
                self.emit_action(OverflowAction::DragOutsideState(false));
            }
        }
        if self.visible && !self.drag_active {
            let previous_hover = self.hovered_icon_key().map(str::to_owned);
            self.inner_gap = inner_gap;
            self.sync_springs();
            self.redraw_positioned(was_drag_active || gap_changed || prev_len != self.last_icons.len(), false);
            let current_hover = self.hovered_icon_key();
            if current_hover != previous_hover.as_deref() {
                if current_hover.is_none() {
                    self.hovered = None;
                }
                self.emit_hover_changed();
            }
        }
    }

    pub fn render_and_show(
        &mut self,
        icons: &[TrayIconEntry],
        anchor_x: i32,
        anchor_y: i32,
        mon: &MonitorDesc,
        cfg: &Config,
    ) {
        clear_pending_tray_click_layer();
        self.clear_menu_guard();
        self.stop_anim_timer();
        self.incoming_drag = false;
        self.last_icons = icons.to_vec();
        self.last_anchor_x = anchor_x;
        self.last_anchor_y = anchor_y;
        self.last_mon = Some(mon.clone());
        self.scale = mon.scale();
        self.edge = cfg.bar_edge;
        self.opacity = cfg.effective_flyout_glass_opacity();
        self.material = cfg.effective_flyout_material();
        self.glass_blur = cfg.effective_flyout_glass_blur();
        self.liquid_specular = cfg.liquid_specular;
        self.glass_highlight = cfg.dock_highlight_strength;
        self.lang = Lang::resolve(cfg.language);
        self.inner_gap = cfg.tray_inner_gap.clamp(0.0, 24.0);
        self.layout_mode = cfg.tray_overflow_layout;
        self.fixed_count = cfg.tray_overflow_fixed_count.clamp(2, 10);
        self.scrollable = cfg.tray_overflow_scrollable;
        self.apply_adaptive_theme(cfg, true);
        self.scroll_row = 0;
        if self.hovered.take().is_some() {
            self.emit_action(OverflowAction::HoverChanged(None));
        }
        self.drag_id = None;
        self.drag_key = None;
        self.drag_active = false;
        self.drag_outside = false;
        self.last_deactivated_at = None;
        self.pending_click_close = false;
        self.shown_at = None;
        self.show_focus_reclaims = 0;
        self.last_click = None;
        self.last_mclick = None;
        self.suppress_mbutton_up_until = None;
        unsafe {
            let _ = KillTimer(self.hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_OUTSIDE_CLICK_TIMER);
        }
        self.drag_lift.snap(0.0);
        self.pop_spring.snap(if cfg.animations_enabled { 0.97 } else { 1.0 });
        self.pop_spring.set_target(1.0);
        self.offset_x.clear();
        self.offset_y.clear();
        self.sync_springs();
        if !self.redraw_positioned(true, true) && !self.visible {
            return;
        }
        self.visible = true;
        self.shown_at = Some(Instant::now());
        self.show_focus_reclaims = 0;
        self.outside_prev_btn_down = unsafe { any_mouse_button_down_tray() };
        unsafe {
            let _ = SetTimer(self.hwnd, OVERFLOW_OUTSIDE_CLICK_TIMER, 30, None);
        }
        if cfg.animations_enabled {
            self.last_frame = Instant::now()
                .checked_sub(Duration::from_millis(4))
                .unwrap_or_else(Instant::now);
            self.ensure_anim_timer();
        }
        self.emit_action(OverflowAction::VisibilityChanged);
    }

    /// Auto-opens overflow popup without activating it when dragging a taskbar tray icon onto `^`,
    /// letting the user continue moving seamlessly into any grid cell inside the overflow panel.
    pub fn open_for_incoming_drag(
        &mut self,
        existing_overflow: &[TrayIconEntry],
        incoming: TrayIconEntry,
        anchor_x: i32,
        anchor_y: i32,
        mon: &MonitorDesc,
        cfg: &Config,
    ) {
        self.clear_menu_guard();
        self.stop_anim_timer();
        self.last_icons = existing_overflow
            .iter()
            .filter(|e| e.key != incoming.key)
            .cloned()
            .collect();
        self.drag_id = Some(incoming.stable_id.clone());
        self.drag_key = Some(incoming.key.clone());
        self.last_icons.push(incoming);
        self.last_anchor_x = anchor_x;
        self.last_anchor_y = anchor_y;
        self.last_mon = Some(mon.clone());
        self.scale = mon.scale();
        self.edge = cfg.bar_edge;
        self.opacity = cfg.effective_flyout_glass_opacity();
        self.material = cfg.effective_flyout_material();
        self.glass_blur = cfg.effective_flyout_glass_blur();
        self.liquid_specular = cfg.liquid_specular;
        self.glass_highlight = cfg.dock_highlight_strength;
        self.lang = Lang::resolve(cfg.language);
        self.inner_gap = cfg.tray_inner_gap.clamp(0.0, 24.0);
        self.layout_mode = cfg.tray_overflow_layout;
        self.fixed_count = cfg.tray_overflow_fixed_count.clamp(2, 10);
        self.scrollable = cfg.tray_overflow_scrollable;
        self.apply_adaptive_theme(cfg, true);
        self.scroll_row = 0;
        if self.hovered.take().is_some() {
            self.emit_action(OverflowAction::HoverChanged(None));
        }
        self.incoming_drag = true;
        self.drag_active = true;
        self.drag_outside = true;
        self.last_deactivated_at = None;
        self.pop_spring.snap(1.0);
        self.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
        self.backdrop
            .set_visual_transform_anchored(1.0, 0.5, 0.5, 0.0, 0.0);
        self.drag_lift.snap(0.0);
        self.drag_lift.set_target(1.0);
        self.offset_x.clear();
        self.offset_y.clear();
        self.sync_springs();
        let (w_log, h_log, _cols, _vis_rows) = self.grid_dims();
        self.drag_cursor_log = (w_log as f32 * 0.5, (h_log as f32 - 36.0).max(20.0));
        if !self.redraw_positioned(true, false) && !self.visible {
            self.incoming_drag = false;
            self.drag_id = None;
            self.drag_key = None;
            self.drag_active = false;
            self.drag_outside = false;
            return;
        }
        self.visible = true;
        self.ensure_anim_timer();
        self.emit_action(OverflowAction::VisibilityChanged);
    }

    pub fn is_point_in_or_near(&self, screen_x: i32, screen_y: i32, pad_dip: f32) -> bool {
        if !self.visible {
            return false;
        }
        let mut wr = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &mut wr).is_err() {
                return false;
            }
        }
        let pad = (pad_dip * self.scale.max(1.0)).round() as i32;
        screen_x >= wr.left - pad
            && screen_x <= wr.right + pad
            && screen_y >= wr.top - pad
            && screen_y <= wr.bottom + pad
    }

    /// Updates continuous incoming drag position & 2D grid reordering from taskbar cursor capture.
    pub fn update_incoming_drag(
        &mut self,
        screen_x: i32,
        screen_y: i32,
        chev_rc: RECT,
    ) -> IncomingDragZone {
        if !self.visible || !self.incoming_drag {
            return IncomingDragZone::Outside;
        }
        let mut wr = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &mut wr).is_err() {
                return IncomingDragZone::Outside;
            }
        }
        let sc = self.scale.max(1.0);
        let zone = classify_incoming_drag_zone(
            POINT { x: screen_x, y: screen_y },
            wr,
            chev_rc,
            self.last_anchor_y,
            self.edge,
            sc,
        );
        match zone {
            IncomingDragZone::Outside => return IncomingDragZone::Outside,
            IncomingDragZone::BridgeOrChevron => {
                if !self.drag_outside {
                    self.drag_outside = true;
                    self.redraw(false);
                }
                return IncomingDragZone::BridgeOrChevron;
            }
            IncomingDragZone::InsidePanel => {}
        }

        self.drag_outside = false;
        let lx = (screen_x - wr.left) as f32 / sc;
        let ly = (screen_y - wr.top) as f32 / sc;
        let (w_log, h_log, cols, vis_rows) = self.grid_dims();

        self.drag_cursor_log = (
            lx.clamp(14.0, (w_log as f32 - 14.0).max(14.0)),
            ly.clamp(18.0, (h_log as f32 - 20.0).max(18.0)),
        );

        let cw = self.cell_w();
        let ch = self.cell_h();
        if let Some(drag_key) = self.drag_key.clone() {
            let base = self.scroll_row * cols;
            let vis_count = self.last_icons.len().saturating_sub(base).min(cols * vis_rows);
            if vis_count > 0 {
                let col = (((self.drag_cursor_log.0 - OVERFLOW_GRID_X) / cw).floor() as isize)
                    .clamp(0, cols.saturating_sub(1) as isize) as usize;
                let max_r = (vis_count - 1) / cols;
                let row = (((self.drag_cursor_log.1 - OVERFLOW_GRID_Y) / ch).floor() as isize)
                    .clamp(0, max_r as isize) as usize;
                let to_vis = (row * cols + col).min(vis_count - 1);
                let ti = base + to_vis;
                if let Some(gi) = self.last_icons.iter().position(|ic| ic.key == drag_key) {
                    if gi != ti && ti < self.last_icons.len() && gi >= base {
                        self.sync_springs();
                        let g_vis = gi - base;
                        let gx = OVERFLOW_GRID_X + (g_vis % cols) as f32 * cw;
                        let gy = OVERFLOW_GRID_Y + (g_vis / cols) as f32 * ch;
                        let tx = OVERFLOW_GRID_X + (to_vis % cols) as f32 * cw;
                        let ty = OVERFLOW_GRID_Y + (to_vis / cols) as f32 * ch;
                        self.last_icons.swap(gi, ti);
                        self.offset_x.swap(gi, ti);
                        self.offset_y.swap(gi, ti);
                        self.offset_x[gi].value += tx - gx;
                        self.offset_x[gi].target = 0.0;
                        self.offset_y[gi].value += ty - gy;
                        self.offset_y[gi].target = 0.0;
                        self.ensure_anim_timer();
                    }
                }
            }
        }
        self.redraw(false);
        IncomingDragZone::InsidePanel
    }

    pub fn finish_incoming_drag(&mut self, commit: bool) -> Option<Vec<(String, String)>> {
        if !self.incoming_drag {
            return None;
        }
        self.incoming_drag = false;
        self.drag_active = false;
        self.drag_outside = false;
        self.drag_lift.set_target(0.0);
        let id = self.drag_id.take();
        let dkey = self.drag_key.take();
        let _ = id;
        if !commit {
            if let Some(ref k) = dkey {
                self.last_icons.retain(|e| &e.key != k);
            }
            self.hide();
            return None;
        }
        self.sync_springs();
        let (_w_log, _h_log, cols, vis_rows) = self.grid_dims();
        let cw = self.cell_w();
        let ch = self.cell_h();
        if let Some(ref k) = dkey {
            let base = self.scroll_row * cols;
            if let Some(gi) = self.last_icons.iter().position(|ic| &ic.key == k) {
                if gi >= base && gi < base + cols * vis_rows && gi < self.offset_x.len() {
                    let vis = gi - base;
                    let target_cx = OVERFLOW_GRID_X + (vis % cols) as f32 * cw + 20.0;
                    let target_cy = OVERFLOW_GRID_Y + (vis / cols) as f32 * ch + 20.0;
                    self.offset_x[gi].value += self.drag_cursor_log.0 - target_cx;
                    self.offset_x[gi].target = 0.0;
                    self.offset_y[gi].value += self.drag_cursor_log.1 - target_cy;
                    self.offset_y[gi].target = 0.0;
                }
            }
        }
        self.ensure_anim_timer();
        self.redraw(false);
        {
            let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
            crate::native::force_activate_window(self.hwnd);
        }
        Some(
            self.last_icons
                .iter()
                .map(|i| (i.key.clone(), i.stable_id.clone()))
                .collect(),
        )
    }

    pub(in crate::taskbar) fn tick_attention(
        &mut self,
        pulses: &AttentionPulses,
        effect: TrayNotificationEffect,
        animations_enabled: bool,
    ) -> bool {
        let was_animating = self.attention_animating;
        let needs_reset = !self.attention_pulses.is_empty();
        if !self.visible {
            self.attention_pulses.clear();
            self.attention_animating = false;
            return false;
        }
        if !needs_reset && pulses.is_empty() {
            self.attention_animating = false;
            return false;
        }
        self.attention_effect = effect;
        self.attention_animations_enabled = animations_enabled;
        self.attention_pulses = pulses.for_keys(self.last_icons.iter().map(|icon| icon.key.as_str()));
        let active = !matches!(effect, TrayNotificationEffect::NativeBlink | TrayNotificationEffect::Off)
            && !self.attention_pulses.is_empty();
        let now = Instant::now();
        let wave_active = active
            && self.last_icons.iter().any(|icon| {
                self.attention_pulses
                    .is_animating_for_tray(&icon.key, effect, animations_enabled, now)
            });
        let vsync_needed = active
            && self.last_icons.iter().any(|icon| {
                self.attention_pulses
                    .needs_vsync_for_tray(&icon.key, effect, animations_enabled, now)
            });
        self.attention_animating = wave_active;
        if wave_active || was_animating || (needs_reset && !active) {
            let _ = self.redraw_positioned(false, false);
        }
        vsync_needed
    }

    fn redraw(&mut self, reposition: bool) {
        let _ = self.redraw_positioned(reposition, true);
    }

    fn redraw_positioned(&mut self, reposition: bool, activate: bool) -> bool {
        self.redraw_positioned_inner(reposition, activate, true)
    }

    fn redraw_positioned_inner(&mut self, reposition: bool, activate: bool, allow_recover_retry: bool) -> bool {
        let now = Instant::now();
        self.sync_springs();
        let (w_log, h_log, cols, vis_rows) = self.grid_dims();
        let total_rows = ((self.last_icons.len() + cols - 1) / cols).max(1);
        let max_scroll = total_rows.saturating_sub(vis_rows);
        self.scroll_row = self.scroll_row.min(max_scroll);

        let sc = self.scale;
        let w_px = (w_log as f32 * sc).round() as i32;
        let h_px = (h_log as f32 * sc).round() as i32;
        self.last_w_px = w_px;
        self.last_h_px = h_px;

        let _ = self.surface.resize(w_px, h_px);
        if self.surface.device_generation != self.surface_gen {
            self.surface_gen = self.surface.device_generation;
            self.icon_bitmaps.clear();
        }

        let pal = self.pal;
        let s = strings(self.lang);
        let engine = &self.engine;
        self.hit_items.clear();

        self.surface.begin_draw(sc);
        let dc = &self.surface.dc;
        draw_flyout_surface_ex(
            dc,
            w_log as f32,
            h_log as f32,
            pal.flyout_tint,
            &pal,
            self.material,
            self.surface.acrylic_noise_brush.as_ref(),
        );

        let cw = self.cell_w();
        let ch = self.cell_h();
        let mut floating_icon: Option<TrayIconEntry> = None;

        if self.last_icons.is_empty() {
            draw_text(
                dc,
                s.tray_empty,
                &engine.fonts.body_center,
                14.0,
                18.0,
                (w_log - 28) as f32,
                32.0,
                pal.text_secondary,
            );
        } else {
            let start = self.scroll_row * cols;
            for (idx, ic) in self
                .last_icons
                .iter()
                .skip(start)
                .take(cols * vis_rows)
                .enumerate()
            {
                let base_rect = overflow_cell_rect(idx, cols, cw, ch);
                let ix = base_rect.x;
                let iy = base_rect.y;
                let global_idx = start + idx;
                let is_dragged = self.drag_active
                    && self.drag_key.as_deref() == Some(ic.key.as_str());
                let is_pre_drag = !self.drag_active
                    && self.drag_key.as_deref() == Some(ic.key.as_str());
                let is_hov = !self.drag_active && self.hovered == Some(self.hit_items.len());

                if is_dragged {
                    // Single-owner invariant: show translucent drop-slot preview with ghosted original icon when inside panel,
                    // or faint recess only when dragged outside.
                    if !self.drag_outside {
                        let slot_fill = if self.dark {
                            Rgba::new(255, 255, 255, 0.08)
                        } else {
                            Rgba::new(0, 0, 0, 0.05)
                        };
                        fill_round_rect(dc, ix, iy, 40.0, 40.0, 8.0, slot_fill);
                        stroke_round_rect(
                            dc,
                            ix + 0.5,
                            iy + 0.5,
                            39.0,
                            39.0,
                            8.0,
                            1.0,
                            pal.accent.with_alpha(0.32),
                        );
                        let dst = D2D_RECT_F {
                            left: ix + 10.0,
                            top: iy + 10.0,
                            right: ix + 30.0,
                            bottom: iy + 30.0,
                        };
                        draw_tray_icon_or_fallback_alpha(
                            dc,
                            engine,
                            &mut self.icon_bitmaps,
                            ic,
                            self.dark,
                            &pal,
                            dst,
                            0.42,
                        );
                        floating_icon = Some(ic.clone());
                    } else {
                        fill_round_rect(
                            dc,
                            ix + 2.0,
                            iy + 2.0,
                            36.0,
                            36.0,
                            8.0,
                            pal.card_bg.with_alpha(0.32),
                        );
                    }
                } else {
                    let ox = self.offset_x.get(global_idx).map(|sp| sp.value).unwrap_or(0.0);
                    let oy = self.offset_y.get(global_idx).map(|sp| sp.value).unwrap_or(0.0);
                    let dx = ix + ox;
                    let dy = iy + oy;
                    let feedback = if is_pre_drag {
                        Some(pal.card_active)
                    } else if is_hov {
                        Some(pal.card_hover)
                    } else {
                        None
                    };
                    if let Some(color) = feedback {
                        fill_round_rect(dc, dx, dy, base_rect.w, base_rect.h, 8.0, color);
                    }
                    let motion = if is_pre_drag { Default::default() } else { self.attention_pulses.motion(&ic.key, now) };
                    let attention = AttentionFrame::for_tray(
                        self.attention_effect,
                        motion,
                        self.dark,
                        self.attention_animations_enabled,
                    );
                    if attention.plate_fill.a > 0.0 {
                        fill_round_rect(dc, dx, dy, base_rect.w, base_rect.h, 8.0, attention.plate_fill);
                    }
                    if attention.plate_border.a > 0.0 {
                        stroke_round_rect(
                            dc,
                            dx + 0.5,
                            dy + 0.5,
                            base_rect.w - 1.0,
                            base_rect.h - 1.0,
                            8.0,
                            1.0,
                            attention.plate_border,
                        );
                    }
                    let tw_ico = 20.0 * attention.scale_x;
                    let th_ico = 20.0 * attention.scale_y;
                    let lift = 5.5 * attention.lift;
                    let cx_ico = dx + 20.0;
                    let cy_ico = dy + 20.0 - lift + (20.0 - th_ico) * 0.5;
                    let dst = D2D_RECT_F {
                        left: cx_ico - tw_ico * 0.5,
                        top: cy_ico - th_ico * 0.5,
                        right: cx_ico + tw_ico * 0.5,
                        bottom: cy_ico + th_ico * 0.5,
                    };
                    draw_tray_icon_or_fallback_alpha(
                        dc,
                        engine,
                        &mut self.icon_bitmaps,
                        ic,
                        self.dark,
                        &pal,
                        dst,
                        attention.opacity,
                    );
                }
                self.hit_items.push((base_rect, ic.clone()));
            }
        }

        // Scrollbar indicator when overflow icons exceed visible rows
        if total_rows > vis_rows {
            let track_h = overflow_grid_span(vis_rows, ch)
                .min((h_log as f32 - OVERFLOW_GRID_Y * 2.0).max(0.0));
            if track_h >= 6.0 {
                let min_thumb_h = track_h.min(18.0);
                let thumb_h = (track_h * (vis_rows as f32 / total_rows as f32)).clamp(min_thumb_h, track_h);
                let frac = if max_scroll > 0 {
                    self.scroll_row as f32 / max_scroll as f32
                } else {
                    0.0
                };
                let ty = OVERFLOW_GRID_Y + frac * (track_h - thumb_h);
                fill_round_rect(dc, w_log as f32 - 6.0, ty, 3.0, thumb_h, 1.5, pal.text_secondary.with_alpha(0.55));
            }
        }

        // Only render floating icon inside the overflow popup when the cursor is inside it (`!self.drag_outside`).
        if let Some(ic) = floating_icon.filter(|_| !self.drag_outside) {
            let lift = self.drag_lift.value.clamp(0.0, 1.3);
            let scale = 1.0 + 0.16 * lift;
            let max_icon = ((w_log as f32 - 8.0).min(h_log as f32 - 8.0)).clamp(12.0, 28.0);
            let icon_sz = (20.0 * scale).min(max_icon);
            let bx = 10.0f32.min((w_log as f32) * 0.5);
            let by = 10.0f32.min((h_log as f32) * 0.5);
            let cx = self.drag_cursor_log.0.clamp(bx, ((w_log as f32) - bx).max(bx));
            let cy = self.drag_cursor_log.1.clamp(by, ((h_log as f32) - by).max(by));
            let dst = D2D_RECT_F {
                left: cx - icon_sz * 0.5,
                top: cy - icon_sz * 0.5,
                right: cx + icon_sz * 0.5,
                bottom: cy + icon_sz * 0.5,
            };
            draw_tray_icon_or_fallback(
                dc,
                engine,
                &mut self.icon_bitmaps,
                &ic,
                self.dark,
                &pal,
                dst,
            );
        }

        let present_ok = self.surface.end_and_present().is_ok();
        if self.surface.device_generation != self.surface_gen {
            self.surface_gen = self.surface.device_generation;
            self.icon_bitmaps.clear();
        }
        let need_redraw = !present_ok || self.surface.needs_recover_redraw;
        if need_redraw && allow_recover_retry {
            self.surface.needs_recover_redraw = false;
            return self.redraw_positioned_inner(reposition, activate, false);
        }
        self.surface.needs_recover_redraw = false;
        if need_redraw && !self.visible {
            return false;
        }
        {
            let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
            self.backdrop.sync_from_params(
                self.hwnd,
                self.dark,
                self.material,
                self.glass_blur,
                self.opacity,
                self.glass_highlight,
                self.liquid_specular,
                sc,
                w_px,
                h_px,
                true,
            );
        }

        if reposition {
            self.apply_pop_transform();
            let _ = self.surface.commit_transform();
            self.backdrop.commit_sync();
            let (px, py) = self.compute_popup_pos(w_px, h_px, sc);
            let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    px,
                    py,
                    w_px,
                    h_px,
                    overflow_reposition_swp_flags(self.visible, activate),
                );
            }
            if activate && unsafe { GetForegroundWindow() != self.hwnd } {
                crate::native::force_activate_window(self.hwnd);
            }
        }
        if self.visible || reposition {
            if let Some(store) = &self.placement_store {
                if let Ok(mut p) = store.lock() {
                    let mut wr = RECT::default();
                    if unsafe { GetWindowRect(self.hwnd, &mut wr).is_ok() } {
                        let sc_eff = sc.max(1.0);
                        for (r, ic) in &self.hit_items {
                            let rc = RECT {
                                left: wr.left + (r.x * sc_eff).round() as i32,
                                top: wr.top + (r.y * sc_eff).round() as i32,
                                right: wr.left + ((r.x + r.w) * sc_eff).round() as i32,
                                bottom: wr.top + ((r.y + r.h) * sc_eff).round() as i32,
                            };
                            TrayProxy::upsert_icon_rect_in_place(&mut p.icon_rects, &ic.key, rc);
                            TrayProxy::upsert_icon_rect_in_place(&mut p.icon_rects, &ic.guid_str, rc);
                        }
                    }
                }
            }
        }
        !need_redraw
    }

    fn record_icon_placement(&self, entry: &TrayIconEntry, rc: RECT) {
        if let Some(store) = &self.placement_store {
            if let Ok(mut p) = store.lock() {
                TrayProxy::upsert_icon_rect_in_place(&mut p.icon_rects, &entry.key, rc);
                TrayProxy::upsert_icon_rect_in_place(&mut p.icon_rects, &entry.guid_str, rc);
            }
        }
    }

    pub fn hide(&mut self) {
        let was_outside = self.drag_outside;
        self.clear_menu_guard();
        self.stop_anim_timer();
        self.pending_click_close = false;
        self.shown_at = None;
        self.show_focus_reclaims = 0;
        self.last_click = None;
        self.last_mclick = None;
        self.suppress_mbutton_up_until = None;
        unsafe {
            let _ = KillTimer(self.hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_OUTSIDE_CLICK_TIMER);
        }
        if self.hovered.take().is_some() {
            self.emit_action(OverflowAction::HoverChanged(None));
        }
        self.incoming_drag = false;
        self.drag_id = None;
        self.drag_key = None;
        self.drag_active = false;
        self.drag_outside = false;
        self.drag_lift.snap(0.0);
        self.sampled_backdrop_luma = None;
        if was_outside {
            self.emit_action(OverflowAction::DragPromoteCancel);
            self.emit_action(OverflowAction::DragOutsideState(false));
        }
        if self.visible {
            self.visible = false;
            self.owner_bar_idx = None;
            self.backdrop
                .set_visual_transform_anchored(1.0, 0.5, 0.5, 0.0, 0.0);
            let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
            unsafe {
                if GetCapture() == self.hwnd {
                    let _ = ReleaseCapture();
                }
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            drop(_guard);
            self.emit_action(OverflowAction::VisibilityChanged);
        }
    }

    pub fn cancel_stuck_drag_if_any(&mut self) {
        if self.incoming_drag
            || (self.drag_key.is_none()
                && self.drag_id.is_none()
                && !self.drag_active
                && !self.drag_outside)
        {
            return;
        }
        let was_out = self.drag_outside;
        self.drag_id = None;
        self.drag_key = None;
        self.drag_active = false;
        self.drag_outside = false;
        self.drag_lift.snap(0.0);
        unsafe {
            if GetCapture() == self.hwnd {
                let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
                let _ = ReleaseCapture();
            }
        }
        if was_out {
            self.emit_action(OverflowAction::DragPromoteCancel);
            self.emit_action(OverflowAction::DragOutsideState(false));
        }
        if self.visible {
            self.redraw(false);
        }
    }

    pub fn owner_monitor_bounds_and_scale(&self) -> (RECT, f32) {
        let bounds = self
            .last_mon
            .as_ref()
            .map(|m| m.bounds)
            .unwrap_or(RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            });
        (bounds, self.scale.max(1.0))
    }

    pub fn is_active_incoming_drag_for(&self, drag_key: &str) -> bool {
        self.visible
            && self.incoming_drag
            && self.drag_key.as_deref() == Some(drag_key)
            && self.last_icons.iter().any(|ic| ic.key == drag_key)
    }

    fn emit_action(&mut self, act: OverflowAction) {
        self.pending_actions.push(act);
        if !self.notify_hwnd.0.is_null() {
            unsafe {
                let _ = PostMessageW(self.notify_hwnd, WM_APP_OVERFLOW_ACTION, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for TrayOverflowPopup {
    fn drop(&mut self) {
        self.clear_menu_guard();
        self.stop_anim_timer();
        unsafe {
            let _ = KillTimer(self.hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_OUTSIDE_CLICK_TIMER);
        }
        let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
        OVERFLOW_ACTIVE_PTR.store(0, std::sync::atomic::Ordering::SeqCst);
        self.backdrop.invalidate();
        self.surface.detach_for_destroy();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}


thread_local! {
    pub(super) static OVERFLOW_LOCK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub(super) unsafe extern "system" fn overflow_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    if msg == WM_ERASEBKGND {
        return windows::Win32::Foundation::LRESULT(1);
    }
    if msg == WM_PAINT {
        let _ = ValidateRect(hwnd, None);
        return windows::Win32::Foundation::LRESULT(0);
    }
    let Some(_guard) = try_enter_wndproc_lock(&OVERFLOW_LOCK) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    let raw = OVERFLOW_ACTIVE_PTR.load(std::sync::atomic::Ordering::Relaxed);
    if raw != 0 {
        let pop = &mut *(raw as *mut TrayOverflowPopup);
        let sc = pop.scale.max(1.0);
        match msg {
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    if !pop.visible {
                        return windows::Win32::Foundation::LRESULT(0);
                    }
                    if pop.drag_key.is_none()
                        && pop.drag_id.is_none()
                        && pop.menu_guard_until.is_none()
                    {
                        if should_ignore_overflow_deactivate_bounce(
                            pop.visible,
                            pop.shown_at.map(|t| t.elapsed()),
                            pop.show_focus_reclaims,
                            pop.pending_click_close,
                            any_mouse_button_down_tray(),
                            any_nav_switch_key_down_tray(),
                        ) {
                            pop.show_focus_reclaims = pop.show_focus_reclaims.saturating_add(1);
                            let _ = SetTimer(hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER, 25, None);
                            return windows::Win32::Foundation::LRESULT(0);
                        }
                        if lparam.0 == 0
                            && !pop.escape_focus_hwnd.0.is_null()
                            && IsWindow(pop.escape_focus_hwnd).as_bool()
                            && IsWindowVisible(pop.escape_focus_hwnd).as_bool()
                        {
                            let mut pt = POINT::default();
                            let mut rc = RECT::default();
                            if GetCursorPos(&mut pt).is_ok()
                                && GetWindowRect(pop.escape_focus_hwnd, &mut rc).is_ok()
                                && pt.x >= rc.left
                                && pt.x < rc.right
                                && pt.y >= rc.top
                                && pt.y < rc.bottom
                            {
                                let _ = SetForegroundWindow(pop.escape_focus_hwnd);
                            }
                        }
                        pop.last_deactivated_at = Some(Instant::now());
                        pop.hide();
                    }
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_KEYDOWN => {
                if wparam.0 == VK_ESCAPE.0 as usize {
                    pop.clear_menu_guard();
                    if !pop.escape_focus_hwnd.0.is_null()
                        && IsWindow(pop.escape_focus_hwnd).as_bool()
                        && IsWindowVisible(pop.escape_focus_hwnd).as_bool()
                    {
                        let _ = SetForegroundWindow(pop.escape_focus_hwnd);
                    }
                    pop.hide();
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_TIMER => {
                if wparam.0 == OVERFLOW_ANIM_TIMER {
                    if pop.anim_timer_running {
                        pop.step_animation();
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                } else if wparam.0 == OVERFLOW_MENU_TIMER {
                    if pop.menu_guard_until.is_none() {
                        return LRESULT(0);
                    }
                    let menu_hwnd_opt = if let Some(menu) = pop.attached_context_menu {
                        IsWindowVisible(menu).as_bool().then_some(menu)
                    } else {
                        find_external_tray_popup(
                            hwnd,
                            pop.menu_owner_pid,
                            pop.menu_owner_tid,
                            pop.menu_owner_hwnd,
                            &pop.menu_pre_existing_popups,
                        )
                    };
                    if let Some(menu_hwnd) = menu_hwnd_opt {
                        pop.menu_seen_popup = true;
                        if !pop.menu_repositioned && is_classic_tray_menu(menu_hwnd) {
                            let mut mr = RECT::default();
                            if GetWindowRect(menu_hwnd, &mut mr).is_ok() {
                                let ar = pop.menu_anchor_rc;
                                let dx = if mr.right < ar.left {
                                    ar.left - mr.right
                                } else if mr.left > ar.right {
                                    mr.left - ar.right
                                } else {
                                    0
                                };
                                let dy = if mr.bottom < ar.top {
                                    ar.top - mr.bottom
                                } else if mr.top > ar.bottom {
                                    mr.top - ar.bottom
                                } else {
                                    0
                                };
                                if dx > 140 || dy > 140 {
                                    let hmon = MonitorFromRect(&ar, MONITOR_DEFAULTTONEAREST);
                                    let mut mi = MONITORINFO {
                                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                                        ..Default::default()
                                    };
                                    let _ = GetMonitorInfoW(hmon, &mut mi);
                                    let work = mi.rcWork;
                                    let mw = (mr.right - mr.left).max(1);
                                    let mh = (mr.bottom - mr.top).max(1);
                                    let mut nx = if ar.right + mw + 4 <= work.right {
                                        ar.right + 4
                                    } else {
                                        ar.left - mw - 4
                                    };
                                    let mut ny = match pop.edge {
                                        BarEdge::Top => {
                                            if ar.top + mh <= work.bottom {
                                                ar.top
                                            } else {
                                                ar.bottom - mh
                                            }
                                        }
                                        BarEdge::Bottom | BarEdge::Left | BarEdge::Right => {
                                            if ar.bottom - mh >= work.top {
                                                ar.bottom - mh
                                            } else {
                                                ar.top
                                            }
                                        }
                                    };
                                    nx = nx.clamp(work.left + 4, (work.right - mw - 4).max(work.left + 4));
                                    ny = ny.clamp(work.top + 4, (work.bottom - mh - 4).max(work.top + 4));
                                    let _ = SetWindowPos(
                                        menu_hwnd,
                                        None,
                                        nx,
                                        ny,
                                        0,
                                        0,
                                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
                                    );
                                }
                            }
                            pop.menu_repositioned = true;
                        }
                    }

                    let mut cur = POINT::default();
                    let _ = GetCursorPos(&mut cur);
                    let pt_win = WindowFromPoint(cur);
                    let fg_win = GetForegroundWindow();
                    let mut fg_pid = 0u32;
                    if !fg_win.0.is_null() {
                        GetWindowThreadProcessId(fg_win, Some(&mut fg_pid));
                    }
                    let fg_is_owner = pop.menu_owner_pid != 0 && fg_win != hwnd && fg_pid == pop.menu_owner_pid;
                    let gui_menu_open = is_owner_classic_menu(pop.menu_owner_tid, pop.menu_owner_hwnd);
                    let menu_open = menu_hwnd_opt.is_some()
                        || (pop.attached_context_menu.is_none() && (fg_is_owner || gui_menu_open));
                    let now = Instant::now();
                    if menu_open {
                        pop.menu_seen_popup = true;
                        pop.menu_absent_ticks = 0;
                        // Slide-extend menu guard while the user interacts with or hovers on the menu.
                        pop.menu_guard_until = Some(now + Duration::from_secs(10));
                    } else {
                        pop.menu_absent_ticks = pop.menu_absent_ticks.saturating_add(1);
                    }

                    let closed_after_seen = pop.menu_seen_popup && !menu_open && pop.menu_absent_ticks >= 4;
                    let cursor_over_other_window = !pt_win.0.is_null() && pt_win != hwnd;
                    let no_menu_timeout = !pop.menu_seen_popup
                        && pop
                            .menu_started_at
                            .map(|t| {
                                let el = now.duration_since(t);
                                el >= if cursor_over_other_window {
                                    Duration::from_millis(8000)
                                } else {
                                    Duration::from_millis(3000)
                                }
                            })
                            .unwrap_or(true);
                    let expired = !menu_open
                        && pop.menu_guard_until.map(|u| now >= u).unwrap_or(true);
                    if closed_after_seen || no_menu_timeout || expired {
                        pop.clear_menu_guard();
                        let mut pop_rc = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut pop_rc);
                        let over_self = WindowFromPoint(cur) == hwnd && PtInRect(&pop_rc, cur).as_bool();
                        if !over_self {
                            pop.hide();
                        }
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                } else if wparam.0 == OVERFLOW_CLICK_CLOSE_TIMER {
                    let _ = KillTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
                    if pop.pending_click_close && pop.menu_guard_until.is_none() {
                        if prepare_tray_click_before_overflow_hide(hwnd) {
                            let _ = SetTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER, 240, None);
                        } else {
                            pop.pending_click_close = false;
                            pop.hide();
                        }
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                } else if wparam.0 == OVERFLOW_RECLAIM_FOCUS_TIMER {
                    let _ = KillTimer(hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER);
                    if pop.visible
                        && !pop.pending_click_close
                        && pop.menu_guard_until.is_none()
                        && !any_mouse_button_down_tray()
                        && !any_nav_switch_key_down_tray()
                        && GetForegroundWindow() != hwnd
                    {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                        let _ = SetForegroundWindow(hwnd);
                        if GetForegroundWindow() != hwnd && pop.show_focus_reclaims <= 1 {
                            let _ = crate::native::force_activate_window(hwnd);
                        }
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                } else if wparam.0 == OVERFLOW_OUTSIDE_CLICK_TIMER {
                    let down = any_mouse_button_down_tray();
                    let pressed_edge = down && !pop.outside_prev_btn_down;
                    pop.outside_prev_btn_down = down;
                    if pop.visible
                        && !pop.drag_active
                        && !pop.pending_click_close
                        && pop.menu_guard_until.is_none()
                        && GetForegroundWindow() != hwnd
                        && pressed_edge
                    {
                        let mut pt = POINT::default();
                        let mut rc = RECT::default();
                        if GetCursorPos(&mut pt).is_ok()
                            && GetWindowRect(hwnd, &mut rc).is_ok()
                            && !PtInRect(&rc, pt).as_bool()
                        {
                            pop.last_deactivated_at = Some(Instant::now());
                            pop.hide();
                        }
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                if pop.drag_key.is_some() || pop.drag_id.is_some() || pop.drag_active || pop.drag_outside {
                    pop.drag_id = None;
                    pop.drag_key = None;
                    pop.drag_active = false;
                    let was_out = pop.drag_outside;
                    pop.drag_outside = false;
                    pop.drag_lift.set_target(0.0);
                    if was_out {
                        pop.emit_action(OverflowAction::DragPromoteCancel);
                        pop.emit_action(OverflowAction::DragOutsideState(false));
                    }
                    pop.ensure_anim_timer();
                    pop.redraw(false);
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                if pop.pending_click_close {
                    pop.pending_click_close = false;
                    let _ = KillTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
                }
                if pop.hovered.take().is_some() {
                    pop.emit_action(OverflowAction::HoverChanged(None));
                }
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some((rect, ic)) = pop.hit_items.iter().find(|(r, _)| r.contains(x, y)).cloned() {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    pop.drag_id = Some(ic.stable_id);
                    pop.drag_key = Some(ic.key);
                    pop.drag_start_scr = pt;
                    pop.drag_active = false;
                    pop.drag_outside = false;
                    pop.drag_grab_off = (x - (rect.x + rect.w * 0.5), y - (rect.y + rect.h * 0.5));
                    pop.drag_cursor_log = (x - pop.drag_grab_off.0, y - pop.drag_grab_off.1);
                    pop.drag_lift.snap(0.0);
                    pop.last_frame = Instant::now();
                    let _ = SetCapture(hwnd);
                    pop.redraw(false);
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some(drag_key) = pop.drag_key.clone() {
                    let _ = &pop.drag_id;
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let dist_dip = ((pt.x - pop.drag_start_scr.x) as f32 / sc)
                        .hypot((pt.y - pop.drag_start_scr.y) as f32 / sc);
                    if !pop.drag_active && dist_dip >= TRAY_DRAG_THRESHOLD_DIP {
                        pop.drag_active = true;
                        pop.drag_lift.set_target(1.0);
                        pop.ensure_anim_timer();
                    }
                    if pop.drag_active {
                        pop.drag_cursor_log = (x - pop.drag_grab_off.0, y - pop.drag_grab_off.1);
                        let (w_log, h_log, cols, vis_rows) = pop.grid_dims();
                        let outside = x < 4.0
                            || y < 4.0
                            || x > (w_log as f32 - 4.0)
                            || y > (h_log as f32 - 4.0);
                        let prev_outside = pop.drag_outside;
                        if outside != prev_outside {
                            pop.drag_outside = outside;
                            pop.emit_action(OverflowAction::DragOutsideState(outside));
                            if !outside {
                                pop.emit_action(OverflowAction::DragPromoteCancel);
                            }
                        }
                        if outside {
                            if let Some(entry) = pop.last_icons.iter().find(|ic| ic.key == drag_key).cloned() {
                                pop.emit_action(OverflowAction::DragPromoteMove {
                                    id: entry.stable_id,
                                    key: entry.key,
                                    hicon: entry.hicon,
                                    screen_x: pt.x,
                                    screen_y: pt.y,
                                    source_bar_idx: pop.owner_bar_idx,
                                });
                            }
                        } else if !pop.last_icons.is_empty() {
                            let cw = pop.cell_w();
                            let ch = pop.cell_h();
                            let base = pop.scroll_row * cols;
                            let vis_count = pop.last_icons.len().saturating_sub(base).min(cols * vis_rows);
                            if vis_count > 0 {
                                let col = (((x - OVERFLOW_GRID_X) / cw).floor() as isize)
                                    .clamp(0, cols.saturating_sub(1) as isize) as usize;
                                let max_r = (vis_count - 1) / cols;
                                let row = (((y - OVERFLOW_GRID_Y) / ch).floor() as isize)
                                    .clamp(0, max_r as isize) as usize;
                                let to_vis = (row * cols + col).min(vis_count - 1);
                                let ti = base + to_vis;
                                if let Some(gi) = pop.last_icons.iter().position(|ic| ic.key == drag_key) {
                                    if gi != ti && ti < pop.last_icons.len() && gi >= base {
                                        pop.sync_springs();
                                        let g_vis = gi - base;
                                        let gx = OVERFLOW_GRID_X + (g_vis % cols) as f32 * cw;
                                        let gy = OVERFLOW_GRID_Y + (g_vis / cols) as f32 * ch;
                                        let tx = OVERFLOW_GRID_X + (to_vis % cols) as f32 * cw;
                                        let ty = OVERFLOW_GRID_Y + (to_vis / cols) as f32 * ch;

                                        pop.last_icons.swap(gi, ti);
                                        pop.offset_x.swap(gi, ti);
                                        pop.offset_y.swap(gi, ti);
                                        pop.offset_x[gi].value += tx - gx;
                                        pop.offset_x[gi].target = 0.0;
                                        pop.offset_y[gi].value += ty - gy;
                                        pop.offset_y[gi].target = 0.0;

                                        let items: Vec<(String, String)> = pop
                                            .last_icons
                                            .iter()
                                            .map(|i| (i.key.clone(), i.stable_id.clone()))
                                            .collect();
                                        pop.emit_action(OverflowAction::ReorderOverflow(items));
                                        pop.ensure_anim_timer();
                                    }
                                }
                            }
                        }
                        pop.redraw(false);
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                }

                if !pop.drag_active {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                let nh = pop.hit_items.iter().position(|(r, _)| r.contains(x, y));
                if nh != pop.hovered {
                    pop.hovered = nh;
                    pop.emit_hover_changed();
                    pop.redraw(false);
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_MOUSELEAVE => {
                if !pop.drag_active && pop.hovered.take().is_some() {
                    pop.emit_action(OverflowAction::HoverChanged(None));
                    pop.redraw(false);
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                let _ = ReleaseCapture();

                let drag_id = pop.drag_id.take();
                let drag_key = pop.drag_key.take();
                let was_active = pop.drag_active;
                let was_outside = pop.drag_outside;
                pop.drag_active = false;
                pop.drag_outside = false;
                pop.drag_lift.set_target(0.0);
                if was_active || was_outside {
                    pop.emit_action(OverflowAction::DragPromoteCancel);
                    pop.emit_action(OverflowAction::DragOutsideState(false));
                }

                if let (Some(id), Some(dkey)) = (drag_id, drag_key) {
                    if was_active && was_outside {
                        let mut cur = POINT::default();
                        let _ = GetCursorPos(&mut cur);
                        let src_bar = pop.owner_bar_idx;
                        pop.emit_action(OverflowAction::PromoteAt {
                            id,
                            key: dkey,
                            screen_x: cur.x,
                            screen_y: cur.y,
                            source_bar_idx: src_bar,
                        });
                        pop.hide();
                        return windows::Win32::Foundation::LRESULT(0);
                    }
                    if was_active {
                        pop.sync_springs();
                        let cw = pop.cell_w();
                        let ch = pop.cell_h();
                        let (_, _, cols, vis_rows) = pop.grid_dims();
                        let base = pop.scroll_row * cols;
                        if let Some(gi) = pop.last_icons.iter().position(|ic| ic.key == dkey) {
                            if gi >= base && gi < base + cols * vis_rows && gi < pop.offset_x.len() {
                                let vis = gi - base;
                                let target_cx = OVERFLOW_GRID_X + (vis % cols) as f32 * cw + 20.0;
                                let target_cy = OVERFLOW_GRID_Y + (vis / cols) as f32 * ch + 20.0;
                                pop.offset_x[gi].value += pop.drag_cursor_log.0 - target_cx;
                                pop.offset_x[gi].target = 0.0;
                                pop.offset_y[gi].value += pop.drag_cursor_log.1 - target_cy;
                                pop.offset_y[gi].target = 0.0;
                            }
                        }
                        pop.ensure_anim_timer();
                        pop.redraw(false);
                        return windows::Win32::Foundation::LRESULT(0);
                    }
                    let resolved = pop
                        .hit_screen_rect(x, y)
                        .filter(|(entry, _)| entry.key == dkey)
                        .or_else(|| {
                            pop.hit_items
                                .iter()
                                .find(|(_, ic)| ic.key == dkey)
                                .map(|(r, ic)| {
                                    let rc = pop.screen_rect_for_hit(*r);
                                    pop.record_icon_placement(ic, rc);
                                    (ic.clone(), rc)
                                })
                        });
                    if let Some((entry, rc)) = resolved {
                        if pop.last_icons.iter().any(|ic| ic.key == dkey) {
                            let forward_pt = POINT {
                                x: (rc.left + rc.right) / 2,
                                y: (rc.top + rc.bottom) / 2,
                            };
                            let now = Instant::now();
                            let sys_dbl = GetDoubleClickTime().clamp(250, 1000);
                            let is_dbl = pop
                                .last_click
                                .as_ref()
                                .is_some_and(|(k, at)| {
                                    k == &entry.key
                                        && now.duration_since(*at)
                                            <= Duration::from_millis(sys_dbl as u64)
                                });
                            let forward_msg = if is_dbl {
                                pop.last_click = None;
                                WM_LBUTTONDBLCLK
                            } else {
                                pop.last_click = Some((entry.key.clone(), now));
                                WM_LBUTTONUP
                            };
                            pop.clear_menu_guard();
                            pop.record_icon_placement(&entry, rc);
                            pop.emit_action(OverflowAction::IconClicked {
                                key: entry.key.clone(),
                                owner_pid: entry.owner_pid,
                            });
                            forward_tray_mouse(&entry, forward_msg, forward_pt);
                            pop.pending_click_close = true;
                            let close_ms = overflow_click_close_delay_ms(is_dbl, sys_dbl);
                            let _ = SetTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER, close_ms, None);
                            return windows::Win32::Foundation::LRESULT(0);
                        }
                    }
                }
            }
            WM_LBUTTONDBLCLK => {
                if pop.pending_click_close {
                    pop.pending_click_close = false;
                    let _ = KillTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
                }
                pop.drag_id = None;
                pop.drag_key = None;
                pop.drag_active = false;
                pop.drag_outside = false;
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some((entry, rc)) = pop.hit_screen_rect(x, y) {
                    let forward_pt = POINT {
                        x: (rc.left + rc.right) / 2,
                        y: (rc.top + rc.bottom) / 2,
                    };
                    pop.last_click = None;
                    pop.clear_menu_guard();
                    pop.record_icon_placement(&entry, rc);
                    pop.emit_action(OverflowAction::IconClicked {
                        key: entry.key.clone(),
                        owner_pid: entry.owner_pid,
                    });
                    forward_tray_mouse(&entry, WM_LBUTTONDBLCLK, forward_pt);
                    pop.pending_click_close = true;
                    let close_ms = overflow_click_close_delay_ms(true, GetDoubleClickTime());
                    let _ = SetTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER, close_ms, None);
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_MBUTTONDOWN => {
                pop.suppress_mbutton_up_until = None;
                if pop.pending_click_close {
                    pop.pending_click_close = false;
                    let _ = KillTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
                }
                if pop.hovered.take().is_some() {
                    pop.emit_action(OverflowAction::HoverChanged(None));
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_MBUTTONUP => {
                if pop
                    .suppress_mbutton_up_until
                    .take()
                    .is_some_and(|u| Instant::now() < u)
                {
                    return windows::Win32::Foundation::LRESULT(0);
                }
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some((entry, rc)) = pop.hit_screen_rect(x, y) {
                    if pop.hovered.take().is_some() {
                        pop.emit_action(OverflowAction::HoverChanged(None));
                    }
                    let forward_pt = POINT {
                        x: (rc.left + rc.right) / 2,
                        y: (rc.top + rc.bottom) / 2,
                    };
                    let now = Instant::now();
                    let sys_dbl = GetDoubleClickTime().clamp(250, 1000);
                    let is_dbl = pop.last_mclick.as_ref().is_some_and(|(k, at)| {
                        k == &entry.key
                            && now.duration_since(*at) <= Duration::from_millis(sys_dbl as u64)
                    });
                    let forward_msg = if is_dbl {
                        pop.last_mclick = None;
                        WM_MBUTTONDBLCLK
                    } else {
                        pop.last_mclick = Some((entry.key.clone(), now));
                        WM_MBUTTONUP
                    };
                    pop.clear_menu_guard();
                    pop.shown_at = None;
                    pop.record_icon_placement(&entry, rc);
                    pop.emit_action(OverflowAction::IconClicked {
                        key: entry.key.clone(),
                        owner_pid: entry.owner_pid,
                    });
                    forward_tray_mouse(&entry, forward_msg, forward_pt);
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_MBUTTONDBLCLK => {
                if pop.pending_click_close {
                    pop.pending_click_close = false;
                    let _ = KillTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
                }
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some((entry, rc)) = pop.hit_screen_rect(x, y) {
                    if pop.hovered.take().is_some() {
                        pop.emit_action(OverflowAction::HoverChanged(None));
                    }
                    let forward_pt = POINT {
                        x: (rc.left + rc.right) / 2,
                        y: (rc.top + rc.bottom) / 2,
                    };
                    pop.last_mclick = None;
                    pop.suppress_mbutton_up_until =
                        Some(Instant::now() + Duration::from_millis(300));
                    pop.clear_menu_guard();
                    pop.shown_at = None;
                    pop.record_icon_placement(&entry, rc);
                    pop.emit_action(OverflowAction::IconClicked {
                        key: entry.key.clone(),
                        owner_pid: entry.owner_pid,
                    });
                    forward_tray_mouse(&entry, WM_MBUTTONDBLCLK, forward_pt);
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_RBUTTONUP => {
                if pop.hovered.take().is_some() {
                    pop.emit_action(OverflowAction::HoverChanged(None));
                }
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let shift = (GetKeyState(0x10) as u16 & 0x8000) != 0;
                if let Some((entry, rc)) = pop.hit_screen_rect(x, y) {
                    if shift {
                        pop.emit_action(OverflowAction::RequestPinMenu {
                            id: entry.stable_id.clone(),
                            anchor: pt,
                        });
                    } else {
                        pop.pending_click_close = false;
                        let _ = KillTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
                        let _ = KillTimer(hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER);
                        pop.clear_menu_guard();
                        let mut owner_pid = 0u32;
                        let mut owner_tid = 0u32;
                        if entry.owner_hwnd != 0 {
                            owner_tid = GetWindowThreadProcessId(
                                HWND(entry.owner_hwnd as *mut _),
                                Some(&mut owner_pid),
                            );
                        }
                        pop.menu_guard_until = Some(Instant::now() + Duration::from_secs(10));
                        pop.menu_owner_pid = owner_pid;
                        pop.menu_owner_tid = owner_tid;
                        pop.menu_owner_hwnd = entry.owner_hwnd;
                        pop.menu_pre_existing_popups = snapshot_process_popups(hwnd, owner_pid);
                        pop.menu_anchor_rc = rc;
                        pop.menu_seen_popup = false;
                        pop.menu_repositioned = false;
                        pop.menu_absent_ticks = 0;
                        pop.menu_started_at = Some(Instant::now());
                        let _ = SetTimer(hwnd, OVERFLOW_MENU_TIMER, 80, None);
                        pop.record_icon_placement(&entry, rc);
                        pop.emit_action(OverflowAction::OpenIconMenu { entry, point: pt });
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let (_, _, cols, vis_rows) = pop.grid_dims();
                let max_scroll = pop.last_icons.len().div_ceil(cols).saturating_sub(vis_rows);
                let next_row = if delta < 0 {
                    (pop.scroll_row + 1).min(max_scroll)
                } else if delta > 0 {
                    pop.scroll_row.saturating_sub(1)
                } else {
                    pop.scroll_row
                };
                if next_row != pop.scroll_row {
                    let previous_hover = pop.hovered_icon_key().map(str::to_owned);
                    pop.scroll_row = next_row;
                    let mut window_rect = RECT::default();
                    pop.hovered = if !pop.drag_active
                        && pop.drag_key.is_none()
                        && pop.menu_guard_until.is_none()
                        && GetWindowRect(hwnd, &mut window_rect).is_ok()
                    {
                        let x = ((lparam.0 & 0xFFFF) as i16 as i32 - window_rect.left) as f32 / sc;
                        let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as i32 - window_rect.top) as f32 / sc;
                        let count = pop.last_icons.len().saturating_sub(next_row * cols).min(cols * vis_rows);
                        let cw = pop.cell_w();
                        let ch = pop.cell_h();
                        (0..count).find(|&index| overflow_cell_rect(index, cols, cw, ch).contains(x, y))
                    } else {
                        None
                    };
                    pop.redraw(false);
                    if pop.hovered_icon_key() != previous_hover.as_deref() {
                        pop.emit_hover_changed();
                    }
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            _ => {}
        }
    }
    let _ = (WM_RBUTTONDOWN, WM_MOUSELEAVE);
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

