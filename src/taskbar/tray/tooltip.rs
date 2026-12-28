use super::*;

pub(crate) fn normalize_tooltip_text(raw: &str) -> String {
    raw.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_end()
        .to_string()
}

pub(crate) fn compute_tooltip_card_size(
    text_w: f32,
    text_h: f32,
    max_card_w: f32,
    max_card_h: f32,
) -> (f32, f32) {
    let cw = (text_w + 24.0).clamp(36.0, max_card_w.max(36.0));
    let ch = (text_h + 18.0).clamp(30.0, max_card_h.max(30.0));
    (cw, ch)
}

pub(crate) fn compute_tooltip_window_pos(
    anchor_rc: RECT,
    card_w_px: i32,
    card_h_px: i32,
    shadow_pad_px: i32,
    prefer_above: bool,
    mon_bounds: RECT,
    gap_px: i32,
) -> (i32, i32) {
    let margin = 8;
    let cx = (anchor_rc.left + anchor_rc.right) / 2;
    let min_x = mon_bounds.left + margin;
    let max_x = (mon_bounds.right - card_w_px - margin).max(min_x);
    let card_x = (cx - card_w_px / 2).clamp(min_x, max_x);

    let above_y = anchor_rc.top - gap_px - card_h_px;
    let below_y = anchor_rc.bottom + gap_px;
    let min_y = mon_bounds.top + margin;
    let max_y = (mon_bounds.bottom - card_h_px - margin).max(min_y);
    let fits_above = above_y >= min_y;
    let fits_below = below_y <= max_y;
    let raw_y = if prefer_above {
        if fits_above || !fits_below {
            above_y
        } else {
            below_y
        }
    } else if fits_below || !fits_above {
        below_y
    } else {
        above_y
    };
    let card_y = raw_y.clamp(min_y, max_y);
    (card_x - shadow_pad_px, card_y - shadow_pad_px)
}

pub(super) unsafe fn hwnd_is_behind_any_visible(
    hwnd: HWND,
    is_layer: &impl Fn(HWND) -> bool,
) -> bool {
    let mut preceding = hwnd;
    for _ in 0..128 {
        preceding = GetWindow(preceding, GW_HWNDPREV).unwrap_or_default();
        if preceding.0.is_null() {
            break;
        }
        if is_layer(preceding) && IsWindowVisible(preceding).as_bool() {
            return true;
        }
    }
    false
}

pub struct TrayTooltipPopup {
    pub hwnd: HWND,
    overflow_hwnd: HWND,
    engine: Arc<RenderEngine>,
    surface: DCompSurface,
    surface_gen: u64,
    pub visible: bool,
    last_key: Option<(String, i32, i32, i32, i32, bool, bool, u32, (u16, u16, bool))>,
}

impl TrayTooltipPopup {
    pub fn new(engine: Arc<RenderEngine>, overflow_hwnd: HWND) -> Option<Self> {
        unsafe extern "system" fn tooltip_wndproc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_NCHITTEST {
                return LRESULT(HTTRANSPARENT as isize);
            }
            if msg == WM_ERASEBKGND {
                return LRESULT(1);
            }
            if msg == WM_PAINT {
                let _ = ValidateRect(hwnd, None);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        unsafe {
            let cls = to_wide("BattenTooltip");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tooltip_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let title = to_wide("TrayTooltip");
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                220,
                64,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;
            let hwnd_guard = HwndGuard::new(hwnd);
            let excl_peek: BOOL = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_EXCLUDED_FROM_PEEK,
                &excl_peek as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            let surface = DCompSurface::new_popup(&engine, hwnd, 1, 1).ok()?;
            let _ = ShowWindow(hwnd, SW_HIDE);
            Some(Self {
                hwnd: hwnd_guard.disarm(),
                overflow_hwnd,
                engine,
                surface,
                surface_gen: 0,
                visible: false,
                last_key: None,
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_or_update(
        &mut self,
        raw_text: &str,
        anchor_rc: RECT,
        mon_bounds: RECT,
        scale: f32,
        prefer_above: bool,
        pal: &ThemePalette,
        dark: bool,
    ) {
        let norm = normalize_tooltip_text(raw_text);
        if norm.is_empty() {
            self.hide();
            return;
        }
        let sc = scale.max(1.0);
        let dpi_q = (sc * 100.0).round() as u32;
        let hi = if pal.liquid_specular { pal.glass_highlight.clamp(0.0, 1.0) } else { 0.0 };
        let glass_sig = (
            (pal.flyout_tint.a * 100.0).round() as u16,
            (hi * 100.0).round() as u16,
            pal.liquid_specular,
        );
        let cache_key = (
            norm.clone(),
            anchor_rc.left,
            anchor_rc.top,
            anchor_rc.right,
            anchor_rc.bottom,
            prefer_above,
            dark,
            dpi_q,
            glass_sig,
        );
        if self.visible
            && self.last_key.as_ref() == Some(&cache_key)
            && self.surface.device_generation == self.surface_gen
        {
            self.ensure_above_layers(|h| !self.overflow_hwnd.0.is_null() && h == self.overflow_hwnd);
            return;
        }

        let mon_w_log = (mon_bounds.right - mon_bounds.left) as f32 / sc;
        let mon_h_log = (mon_bounds.bottom - mon_bounds.top) as f32 / sc;
        let max_card_w = (mon_w_log - 32.0).clamp(160.0, 360.0);
        let max_card_h = (mon_h_log - 48.0).clamp(80.0, 380.0);
        let max_text_w = (max_card_w - 24.0).max(80.0);
        let max_text_h = (max_card_h - 18.0).max(32.0);
        let Some((tw, th, layout)) = self.engine.measure_text_layout_bounds(
            &norm,
            &self.engine.fonts.tooltip_wrap,
            max_text_w,
            max_text_h,
        ) else {
            return;
        };
        let (card_w, card_h) = compute_tooltip_card_size(tw, th, max_card_w, max_card_h);
        let shadow_pad = 10.0f32;
        let win_w_px = ((card_w + shadow_pad * 2.0) * sc).ceil() as i32;
        let win_h_px = ((card_h + shadow_pad * 2.0) * sc).ceil() as i32;
        let card_w_px = (card_w * sc).round() as i32;
        let card_h_px = (card_h * sc).round() as i32;
        let shadow_pad_px = (shadow_pad * sc).round() as i32;
        let gap_px = (8.0 * sc).round() as i32;

        if self.surface.resize(win_w_px, win_h_px).is_err() {
            return;
        }
        self.surface.begin_draw(sc);
        {
            let dc = &self.surface.dc;
            draw_soft_shadow(
                dc,
                shadow_pad,
                shadow_pad,
                card_w,
                card_h,
                8.0,
                if dark { 0.42 } else { 0.18 },
            );
            fill_round_rect(dc, shadow_pad, shadow_pad, card_w, card_h, 8.0, pal.tooltip_bg);
            if pal.liquid_specular {
                let top_a = (0.02 + 0.07 * hi).clamp(0.0, 0.09);
                let sheen_h = (card_h * 0.45).clamp(12.0, 32.0);
                fill_vertical_gradient_round_rect(
                    dc,
                    shadow_pad,
                    shadow_pad,
                    card_w,
                    sheen_h,
                    8.0,
                    Rgba::new(255, 255, 255, top_a),
                    Rgba::new(255, 255, 255, top_a * 0.25),
                    Rgba::new(255, 255, 255, 0.0),
                );
                let rim_tl = pal.specular.with_alpha((0.22 + 0.34 * hi).clamp(0.16, 0.56));
                let rim_mid = pal.border.with_alpha((0.16 + 0.14 * hi).clamp(0.12, 0.32));
                let rim_br = pal.specular.with_alpha((0.08 + 0.10 * hi).clamp(0.06, 0.20));
                stroke_linear_gradient_round_rect(
                    dc,
                    shadow_pad + 0.5,
                    shadow_pad + 0.5,
                    card_w - 1.0,
                    card_h - 1.0,
                    7.5,
                    1.0,
                    &[(0.0, rim_tl), (0.45, rim_mid), (1.0, rim_br)],
                    windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F {
                        x: shadow_pad,
                        y: shadow_pad,
                    },
                    windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F {
                        x: shadow_pad + card_w,
                        y: shadow_pad + card_h,
                    },
                );
            } else {
                stroke_round_rect(
                    dc,
                    shadow_pad + 0.5,
                    shadow_pad + 0.5,
                    card_w - 1.0,
                    card_h - 1.0,
                    8.0,
                    1.0,
                    pal.border,
                );
            }
            draw_text_layout(
                dc,
                &layout,
                shadow_pad + 12.0,
                shadow_pad + 9.0,
                pal.text_primary,
            );
        }
        if self.surface.end_and_present().is_err() {
            self.surface_gen = 0;
            self.last_key = None;
            return;
        }
        self.surface_gen = self.surface.device_generation;
        self.last_key = Some(cache_key);

        let (wx, wy) = compute_tooltip_window_pos(
            anchor_rc,
            card_w_px,
            card_h_px,
            shadow_pad_px,
            prefer_above,
            mon_bounds,
            gap_px,
        );
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                wx,
                wy,
                win_w_px,
                win_h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
            );
        }
        self.visible = true;
    }

    pub fn ensure_above_layers(&self, is_anchor_layer: impl Fn(HWND) -> bool) {
        if !self.visible || self.hwnd.0.is_null() {
            return;
        }
        unsafe {
            if !is_topmost(self.hwnd) || hwnd_is_behind_any_visible(self.hwnd, &is_anchor_layer) {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }

    pub fn hide(&mut self) {
        self.last_key = None;
        if self.visible {
            self.visible = false;
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.surface.shrink_for_hide();
    }
}

impl Drop for TrayTooltipPopup {
    fn drop(&mut self) {
        self.surface.detach_for_destroy();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

