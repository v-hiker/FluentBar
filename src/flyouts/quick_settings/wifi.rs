use super::*;
use crate::services::{WifiConnectivity, WifiHiddenSecurity, WifiNetworkInfo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WifiExpandedTarget {
    Connected,
    Network(String),
    Saved(String),
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum WifiInputField {
    #[default]
    Password,
    EnterpriseUser,
    EnterprisePass,
    HiddenSsid,
    HiddenPass,
}

pub(super) struct WifiPageState<'a> {
    pub(super) active_tab: WifiSubTab,
    pub(super) expanded: &'a Option<WifiExpandedTarget>,
    pub(super) input_focus: WifiInputField,
    pub(super) user_text: &'a str,
    pub(super) pw_text: &'a str,
    pub(super) hidden_ssid: &'a str,
    pub(super) hidden_sec: WifiHiddenSecurity,
    pub(super) pw_reveal: bool,
    pub(super) pw_auto_connect: bool,
    pub(super) pw_local_err: &'a Option<String>,
    pub(super) caret_on: bool,
    pub(super) wifi_toggle_val: f32,
}

pub(super) fn draw_checkbox_row(
    dc: DrawCtx<'_>,
    engine: &RenderEngine,
    r: HitRect,
    checked: bool,
    label: &str,
    pal: &ThemePalette,
    dark: bool,
) {
    let box_r = HitRect::new(r.x, r.y + (r.h - 15.0) * 0.5, 15.0, 15.0);
    if checked {
        fill_round_rect(dc, box_r.x, box_r.y, box_r.w, box_r.h, 3.5, pal.accent);
        draw_text(
            dc,
            "\u{E73E}",
            &engine.fonts.icon_sm,
            box_r.x - 1.0,
            box_r.y - 1.0,
            box_r.w + 2.0,
            box_r.h + 2.0,
            pal.accent_text,
        );
    } else {
        let in_bg = if dark {
            Rgba::new(20, 22, 28, 0.72)
        } else {
            Rgba::new(255, 255, 255, 0.92)
        };
        fill_round_rect(dc, box_r.x, box_r.y, box_r.w, box_r.h, 3.5, in_bg);
        stroke_round_rect(
            dc,
            box_r.x + 0.5,
            box_r.y + 0.5,
            box_r.w - 1.0,
            box_r.h - 1.0,
            3.5,
            1.0,
            pal.text_secondary.with_alpha(0.55),
        );
    }
    draw_text(
        dc,
        label,
        &engine.fonts.caption,
        r.x + 22.0,
        r.y,
        (r.w - 24.0).max(20.0),
        r.h,
        pal.text_primary,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_input_field(
    dc: DrawCtx<'_>,
    engine: &RenderEngine,
    r: HitRect,
    value: &str,
    placeholder: &str,
    is_password: bool,
    reveal: bool,
    focused: bool,
    caret_on: bool,
    dark: bool,
    pal: &ThemePalette,
) {
    let in_bg = if dark {
        Rgba::new(28, 32, 40, if focused { 0.88 } else { 0.64 })
    } else {
        Rgba::new(255, 255, 255, if focused { 0.96 } else { 0.82 })
    };
    fill_round_rect(dc, r.x, r.y, r.w, r.h, crate::flyouts::ui::RADIUS_CONTROL, in_bg);
    stroke_round_rect(
        dc,
        r.x + 0.5,
        r.y + 0.5,
        r.w - 1.0,
        r.h - 1.0,
        crate::flyouts::ui::RADIUS_CONTROL - 0.5,
        if focused { 1.35 } else { 1.0 },
        if focused {
            pal.accent.with_alpha(0.68)
        } else {
            pal.border
        },
    );

    let disp: String = if value.is_empty() {
        String::new()
    } else if !is_password || reveal {
        value.to_string()
    } else {
        "\u{2022}".repeat(value.chars().count())
    };
    let right_pad = if is_password { 42.0 } else { 18.0 };
    let text_avail_w = (r.w - right_pad).max(40.0);
    if disp.is_empty() {
        draw_text(
            dc,
            placeholder,
            &engine.fonts.caption,
            r.x + 9.0,
            r.y,
            text_avail_w,
            r.h,
            pal.text_secondary.with_alpha(0.75),
        );
        if focused && caret_on {
            fill_round_rect(
                dc,
                r.x + 9.0,
                r.y + 7.0,
                2.2,
                r.h - 14.0,
                1.1,
                pal.text_primary,
            );
        }
    } else {
        draw_text(
            dc,
            &disp,
            &engine.fonts.caption,
            r.x + 9.0,
            r.y,
            text_avail_w,
            r.h,
            pal.text_primary,
        );
        if focused && caret_on {
            let tw = engine.measure_text_width(&disp, &engine.fonts.caption, text_avail_w, r.h);
            let max_cx = r.x + r.w - if is_password { 33.0 } else { 9.0 };
            let cx = (r.x + 9.0 + tw).min(max_cx);
            fill_round_rect(
                dc,
                cx,
                r.y + 7.0,
                2.2,
                r.h - 14.0,
                1.1,
                pal.text_primary,
            );
        }
    }
}

impl QuickSettingsFlyout {
    pub(super) fn wifi_active_input_key(&self) -> Option<&'static str> {
        match (&self.wifi_expanded, self.wifi_input_focus) {
            (Some(WifiExpandedTarget::Network(_)), WifiInputField::Password) => Some("WifiPwInput"),
            (Some(WifiExpandedTarget::Network(_)), WifiInputField::EnterpriseUser) => {
                Some("WifiEntUserInput")
            }
            (Some(WifiExpandedTarget::Network(_)), WifiInputField::EnterprisePass) => {
                Some("WifiPwInput")
            }
            (Some(WifiExpandedTarget::Hidden), WifiInputField::HiddenSsid) => {
                Some("WifiHiddenSsidInput")
            }
            (Some(WifiExpandedTarget::Hidden), WifiInputField::HiddenPass) => {
                Some("WifiHiddenPassInput")
            }
            _ => None,
        }
    }

    pub(super) fn wifi_has_text_input(&self, sys: &SystemState) -> bool {
        match &self.wifi_expanded {
            Some(WifiExpandedTarget::Hidden) => true,
            Some(WifiExpandedTarget::Network(ssid)) => sys
                .wifi_networks
                .iter()
                .find(|n| &n.ssid == ssid)
                .is_some_and(|n| n.needs_password() || (n.is_enterprise() && !n.is_saved)),
            _ => false,
        }
    }

    pub(super) fn wifi_active_text_mut(&mut self) -> Option<(&mut String, usize)> {
        match (&self.wifi_expanded, self.wifi_input_focus) {
            (Some(WifiExpandedTarget::Network(_)), WifiInputField::EnterpriseUser) => {
                Some((&mut self.wifi_user_text, 96))
            }
            (Some(WifiExpandedTarget::Network(_)), _) => Some((&mut self.wifi_pw_text, 64)),
            (Some(WifiExpandedTarget::Hidden), WifiInputField::HiddenSsid) => {
                Some((&mut self.wifi_hidden_ssid, 32))
            }
            (Some(WifiExpandedTarget::Hidden), WifiInputField::HiddenPass) => {
                Some((&mut self.wifi_pw_text, 64))
            }
            _ => None,
        }
    }

    pub(super) fn cycle_wifi_input_focus(&mut self, sys: &SystemState) -> bool {
        let next = match &self.wifi_expanded {
            Some(WifiExpandedTarget::Network(ssid)) => {
                let is_ent = sys
                    .wifi_networks
                    .iter()
                    .find(|n| &n.ssid == ssid)
                    .is_some_and(|n| n.is_enterprise() && !n.is_saved);
                if !is_ent {
                    return false;
                }
                if self.wifi_input_focus == WifiInputField::EnterpriseUser {
                    WifiInputField::EnterprisePass
                } else {
                    WifiInputField::EnterpriseUser
                }
            }
            Some(WifiExpandedTarget::Hidden) => {
                if self.wifi_hidden_sec == WifiHiddenSecurity::Open {
                    self.wifi_input_focus = WifiInputField::HiddenSsid;
                    return false;
                }
                if self.wifi_input_focus == WifiInputField::HiddenSsid {
                    WifiInputField::HiddenPass
                } else {
                    WifiInputField::HiddenSsid
                }
            }
            _ => return false,
        };
        self.wifi_input_focus = next;
        self.wifi_caret_on = true;
        self.host.start_caret_blink();
        true
    }

    pub(super) fn open_wifi_expand(
        &mut self,
        target: WifiExpandedTarget,
        sys: &SystemState,
        toggle: bool,
    ) {
        if toggle && self.wifi_expanded.as_ref() == Some(&target) {
            self.close_wifi_pw_prompt();
            return;
        }
        self.wifi_pw_text.clear();
        self.wifi_user_text.clear();
        self.wifi_pw_reveal = false;
        self.wifi_pw_local_err = None;
        let mut need_caret = false;
        match &target {
            WifiExpandedTarget::Connected | WifiExpandedTarget::Saved(_) => {
                self.host.stop_caret_blink();
                self.wifi_caret_on = false;
            }
            WifiExpandedTarget::Hidden => {
                self.wifi_pw_auto_connect = true;
                self.wifi_input_focus = WifiInputField::HiddenSsid;
                need_caret = true;
            }
            WifiExpandedTarget::Network(ssid) => {
                let net = sys.wifi_networks.iter().find(|n| &n.ssid == ssid);
                let is_saved = net.is_some_and(|n| n.is_saved);
                let is_open = net.is_some_and(|n| !n.secured || n.auth_algo == 10);
                let is_ent = net.is_some_and(|n| n.is_enterprise() && !n.is_saved);
                self.wifi_pw_auto_connect = if is_saved {
                    net.map(|n| n.auto_connect).unwrap_or(true)
                } else {
                    !is_open
                };
                if is_ent {
                    self.wifi_input_focus = WifiInputField::EnterpriseUser;
                    need_caret = true;
                } else if net.is_some_and(WifiNetworkInfo::needs_password) {
                    self.wifi_input_focus = WifiInputField::Password;
                    need_caret = true;
                } else {
                    self.host.stop_caret_blink();
                    self.wifi_caret_on = false;
                }
            }
        }
        self.wifi_expanded = Some(target);
        if need_caret {
            self.wifi_caret_on = true;
            self.host.start_caret_blink();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_wifi_page(
        dc: DrawCtx<'_>,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        pal: &ThemePalette,
        lang: Lang,
        s: &crate::i18n::Strings,
        wf: f32,
        hf: f32,
        mut y: f32,
        slide_dx: f32,
        anim_phase: f32,
        wst: &WifiPageState<'_>,
        ui: &mut QsInteraction,
        scroll_y: &mut f32,
        content_h: &mut f32,
        view_h_out: &mut f32,
    ) {
        let dark = cfg.is_dark();
        let zh = lang == Lang::ZhCn;

        let id_back = QsControlId::SubBack;
        let st_back = ui.ctrl_state(&id_back);
        let r_back = HitRect::new(14.0, y - 2.0, 32.0, 30.0);
        Self::draw_subtle_btn(dc, r_back, 4.0, pal, st_back);
        draw_text(
            dc,
            "\u{E72B}",
            &engine.fonts.icon_md,
            r_back.x,
            r_back.y,
            r_back.w,
            r_back.h,
            pal.text_primary,
        );
        ui.push_hit(id_back, r_back, Some(QsAction::BackMain), false);

        let header_clipped = slide_dx.abs() > 0.01;
        if header_clipped {
            unsafe {
                dc.dc.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: 48.0,
                        top: (y - 6.0).max(0.0),
                        right: wf - 8.0,
                        bottom: y + 34.0,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }
        }
        draw_text(
            dc,
            s.wifi,
            &engine.fonts.title_md,
            52.0 + slide_dx,
            y - 2.0,
            140.0,
            30.0,
            pal.text_primary,
        );

        let id_tog = QsControlId::WifiRadioToggle;
        let st_tog = ui.ctrl_state(&id_tog);
        let r_toggle = HitRect::new(wf - 56.0 + slide_dx, y + 3.0, 40.0, 20.0);
        draw_fluent_toggle(
            dc,
            r_toggle.x,
            r_toggle.y,
            wst.wifi_toggle_val,
            pal,
            st_tog,
        );
        ui.push_hit(
            id_tog,
            HitRect::new(r_toggle.x - 4.0, r_toggle.y - 4.0, 48.0, 28.0),
            Some(QsAction::ToggleWifiRadio),
            false,
        );
        if header_clipped {
            unsafe {
                dc.dc.PopAxisAlignedClip();
            }
        }
        y += 38.0;

        if sys.wifi_scanning
            || sys.wifi_toggling
            || sys.wifi_busy_ssid.is_some()
            || sys.wifi_disconnecting
        {
            draw_indeterminate_bar(
                dc,
                14.0,
                y - 4.0,
                wf - 28.0,
                2.5,
                anim_phase,
                pal.accent,
                pal.pill_bg,
            );
        }

        if sys.wifi_enabled {
            let avail_cnt = sys.wifi_networks.len();
            let known_cnt = sys.wifi_saved_profiles.len();
            let tab_outer = HitRect::new(14.0 + slide_dx, y + 2.0, wf - 28.0, 32.0);
            let tab_pad = 3.0f32;
            let tab_w = (tab_outer.w - tab_pad * 2.0) / 2.0;
            let active_idx = match wst.active_tab {
                WifiSubTab::Available => 0usize,
                WifiSubTab::Known => 1usize,
            };
            let tab_defs = [
                (
                    WifiSubTab::Available,
                    if avail_cnt > 0 {
                        if zh {
                            format!("可用网络 ({avail_cnt})")
                        } else {
                            format!("Available ({avail_cnt})")
                        }
                    } else if zh {
                        "可用网络".to_string()
                    } else {
                        "Available".to_string()
                    },
                ),
                (
                    WifiSubTab::Known,
                    if known_cnt > 0 {
                        if zh {
                            format!("已知网络 ({known_cnt})")
                        } else {
                            format!("Known ({known_cnt})")
                        }
                    } else if zh {
                        "已知网络".to_string()
                    } else {
                        "Known".to_string()
                    },
                ),
            ];
            let hovered_seg = (0..2).find_map(|ti| {
                let st = ui.ctrl_state(&QsControlId::WifiTab(ti as u8));
                (ti != active_idx && st != ControlVisualState::Rest).then(|| {
                    HitRect::new(
                        tab_outer.x + tab_pad + ti as f32 * tab_w,
                        tab_outer.y + tab_pad,
                        tab_w,
                        tab_outer.h - tab_pad * 2.0,
                    )
                })
            });
            crate::flyouts::ui::draw_segmented_track(
                dc.dc,
                tab_outer,
                tab_outer.x + tab_pad + active_idx as f32 * tab_w,
                tab_w,
                hovered_seg,
                pal,
                dark,
            );
            for (ti, (tab_val, tab_lbl)) in tab_defs.into_iter().enumerate() {
                let seg_r = HitRect::new(
                    tab_outer.x + tab_pad + ti as f32 * tab_w,
                    tab_outer.y + tab_pad,
                    tab_w,
                    tab_outer.h - tab_pad * 2.0,
                );
                let active = ti == active_idx;
                crate::flyouts::ui::draw_segmented_tab_label(
                    dc.dc,
                    engine,
                    seg_r,
                    &tab_lbl,
                    active,
                    pal,
                );
                ui.push_hit(
                    QsControlId::WifiTab(ti as u8),
                    seg_r,
                    Some(QsAction::SetWifiTab(tab_val)),
                    false,
                );
            }
            y += 38.0;
        }

        let clip_top = y + 2.0;
        let clip_bottom = hf - 46.0;
        let view_h = (clip_bottom - clip_top).max(1.0);
        *view_h_out = view_h;

        let others: Vec<_> = sys.wifi_networks.iter().filter(|n| !n.connected).collect();
        let card_err_msg = |ssid: &str| -> Option<String> {
            let expanded_this = matches!(wst.expanded, Some(WifiExpandedTarget::Network(s)) if s == ssid)
                || (ssid == "__hidden__" && matches!(wst.expanded, Some(WifiExpandedTarget::Hidden)));
            if expanded_this {
                if let Some(local) = wst.pw_local_err {
                    return Some(local.clone());
                }
            }
            if let Some((err_ssid, err_kind)) = &sys.wifi_error {
                if err_ssid == ssid && !matches!(err_kind, WifiConnectError::PasswordRequired) {
                    return Some(wifi_error_text(err_kind, lang));
                }
            }
            None
        };

        let hidden_err_msg = if matches!(wst.expanded, Some(WifiExpandedTarget::Hidden)) {
            wst.pw_local_err.clone().or_else(|| {
                let target = wst.hidden_ssid.trim();
                if target.is_empty() {
                    return None;
                }
                sys.wifi_error
                    .as_ref()
                    .filter(|(s, _)| s == target)
                    .map(|(_, k)| wifi_error_text(k, lang))
            })
        } else {
            None
        };

        let connected_opt = sys.wifi_networks.iter().find(|n| n.connected);
        let conn_expanded = matches!(wst.expanded, Some(WifiExpandedTarget::Connected));
        let is_portal = sys.wifi_connectivity == WifiConnectivity::CaptivePortal;
        let conn_card_h = if connected_opt.is_some() {
            let base = if conn_expanded { 116.0 } else { 84.0 };
            if is_portal { base + 34.0 } else { base }
        } else {
            0.0
        };

        let net_card_height = |net: &WifiNetworkInfo| -> f32 {
            let is_exp = matches!(wst.expanded, Some(WifiExpandedTarget::Network(s)) if s == &net.ssid);
            let has_err = card_err_msg(&net.ssid).is_some();
            if !is_exp {
                return if has_err { 66.0 } else { 48.0 };
            }
            if net.is_saved {
                if has_err { 132.0 } else { 114.0 }
            } else if net.is_enterprise() {
                if has_err { 210.0 } else { 192.0 }
            } else if net.needs_password() {
                if has_err { 174.0 } else { 156.0 }
            } else {
                // Open / OWE
                if has_err { 132.0 } else { 114.0 }
            }
        };

        let hidden_card_h = if matches!(wst.expanded, Some(WifiExpandedTarget::Hidden)) {
            let pass_extra = if wst.hidden_sec == WifiHiddenSecurity::Open {
                0.0
            } else {
                38.0
            };
            let err_extra = if hidden_err_msg.is_some() { 18.0 } else { 0.0 };
            148.0 + pass_extra + err_extra
        } else {
            42.0
        };

        let saved_card_height = |name: &str| -> f32 {
            if matches!(wst.expanded, Some(WifiExpandedTarget::Saved(s)) if s == name) {
                108.0
            } else {
                44.0
            }
        };

        let pre_wifi_h = if !sys.wifi_enabled {
            36.0
        } else if wst.active_tab == WifiSubTab::Available {
            let conn_h = if connected_opt.is_some() {
                conn_card_h + 8.0
            } else {
                0.0
            };
            let others_h: f32 = if others.is_empty() && connected_opt.is_none() {
                44.0
            } else {
                others.iter().map(|n| net_card_height(n) + 6.0).sum()
            };
            conn_h + others_h + (hidden_card_h + 6.0)
        } else if sys.wifi_saved_profiles.is_empty() {
            40.0
        } else {
            sys.wifi_saved_profiles
                .iter()
                .map(|p| saved_card_height(&p.name) + 6.0)
                .sum()
        };
        *content_h = pre_wifi_h;
        *scroll_y = (*scroll_y).clamp(0.0, (*content_h - view_h).max(0.0));

        unsafe {
            dc.dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 8.0,
                    top: clip_top,
                    right: wf - 8.0,
                    bottom: clip_bottom,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let mut cy = clip_top - *scroll_y;
        let start_y = cy;

        if !sys.wifi_enabled {
            if cy + 28.0 >= clip_top && cy <= clip_bottom {
                draw_win11_wifi_icon(
                    dc,
                    engine,
                    18.0 + slide_dx,
                    cy + 4.0,
                    24.0,
                    24.0,
                    0,
                    false,
                    false,
                    pal.text_secondary,
                    pal.card_bg,
                );
                draw_text(
                    dc,
                    s.wifi_off,
                    &engine.fonts.body,
                    48.0 + slide_dx,
                    cy + 2.0,
                    wf - 64.0,
                    26.0,
                    pal.text_secondary,
                );
            }
            cy += 36.0;
        } else if wst.active_tab == WifiSubTab::Available {
            if let Some(conn) = connected_opt {
                let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, conn_card_h);
                if card.y + card.h >= clip_top && card.y <= clip_bottom {
                    let id_card = QsControlId::WifiConnectedCard;
                    let id_info = QsControlId::WifiInfo;
                    let id_disc = QsControlId::WifiDisconnect;
                    let card_hov = ui.ctrl_state(&id_card) != ControlVisualState::Rest
                        || ui.ctrl_state(&id_info) != ControlVisualState::Rest
                        || ui.ctrl_state(&id_disc) != ControlVisualState::Rest;

                    let (conn_bg, conn_bd) = crate::flyouts::ui::selection_surface(pal, dark, card_hov);
                    fill_round_rect(dc, card.x, card.y, card.w, card.h, crate::flyouts::ui::RADIUS_CARD, conn_bg);
                    stroke_round_rect(
                        dc,
                        card.x + 0.5,
                        card.y + 0.5,
                        card.w - 1.0,
                        card.h - 1.0,
                        crate::flyouts::ui::RADIUS_CARD,
                        1.0,
                        conn_bd,
                    );
                    fill_round_rect(
                        dc,
                        card.x + 3.0,
                        card.y + 13.0,
                        3.0,
                        22.0,
                        1.5,
                        pal.accent,
                    );
                    Self::push_clipped_hit(
                        &mut ui.hits,
                        clip_top,
                        clip_bottom,
                        id_card,
                        card,
                        Some(QsAction::ToggleWifiExpand(WifiExpandedTarget::Connected)),
                        false,
                    );

                    draw_win11_wifi_icon(
                        dc,
                        engine,
                        card.x + 12.0,
                        card.y + 10.0,
                        28.0,
                        28.0,
                        conn.signal,
                        conn.secured,
                        true,
                        pal.text_primary,
                        pal.card_active,
                    );
                    draw_text(
                        dc,
                        &conn.ssid,
                        &engine.fonts.body_bold,
                        card.x + 48.0,
                        card.y + 8.0,
                        card.w - 92.0,
                        20.0,
                        pal.text_primary,
                    );

                    let sec_str = if conn.secured {
                        s.wifi_connected_secured
                    } else {
                        s.wifi_connected_open
                    };
                    let (sub, sub_col) = match sys.wifi_connectivity {
                        WifiConnectivity::CaptivePortal => (
                            if zh {
                                format!("需要操作 · 网页登录 · {}%", conn.signal)
                            } else {
                                format!("Action needed · Sign in · {}%", conn.signal)
                            },
                            pal.accent,
                        ),
                        WifiConnectivity::NoInternet => (
                            if zh {
                                format!("无 Internet · {}%", conn.signal)
                            } else {
                                format!("No internet · {}%", conn.signal)
                            },
                            pal.text_secondary,
                        ),
                        _ => (format!("{sec_str} · {}%", conn.signal), pal.text_secondary),
                    };
                    draw_text(
                        dc,
                        &sub,
                        &engine.fonts.caption,
                        card.x + 48.0,
                        card.y + 28.0,
                        card.w - 92.0,
                        16.0,
                        sub_col,
                    );

                    let r_info = HitRect::new(card.x + card.w - 34.0, card.y + 10.0, 24.0, 24.0);
                    let st_info = ui.ctrl_state(&id_info);
                    Self::draw_subtle_btn(dc, r_info, 12.0, pal, st_info);
                    draw_text(
                        dc,
                        "\u{E946}",
                        &engine.fonts.icon_sm,
                        r_info.x,
                        r_info.y,
                        r_info.w,
                        r_info.h,
                        if st_info != ControlVisualState::Rest {
                            pal.accent
                        } else {
                            pal.text_primary.with_alpha(0.74)
                        },
                    );
                    Self::push_clipped_hit(
                        &mut ui.hits,
                        clip_top,
                        clip_bottom,
                        id_info,
                        r_info,
                        Some(QsAction::OpenWinUri("ms-settings:network-wifi")),
                        false,
                    );

                    let mut action_y = card.y + 48.0;
                    if is_portal {
                        let r_portal = HitRect::new(card.x + 12.0, action_y, card.w - 24.0, 28.0);
                        let st_portal = ui.ctrl_state(&QsControlId::WifiPortalLogin);
                        let p_bg = match st_portal {
                            ControlVisualState::Pressed => pal.accent.with_alpha(0.84),
                            ControlVisualState::Hover => pal.accent.with_alpha(0.92),
                            _ => pal.accent,
                        };
                        fill_round_rect(dc, r_portal.x, r_portal.y, r_portal.w, r_portal.h, 5.0, p_bg);
                        draw_text(
                            dc,
                            if zh {
                                "打开浏览器登录网络"
                            } else {
                                "Open browser to sign in"
                            },
                            &engine.fonts.caption_bold,
                            r_portal.x,
                            r_portal.y,
                            r_portal.w,
                            r_portal.h,
                            pal.accent_text,
                        );
                        Self::push_clipped_hit(
                            &mut ui.hits,
                            clip_top,
                            clip_bottom,
                            QsControlId::WifiPortalLogin,
                            r_portal,
                            Some(QsAction::OpenWifiPortal),
                            false,
                        );
                        action_y += 34.0;
                    }

                    let prof_key = if !conn.profile_name.is_empty() {
                        conn.profile_name.clone()
                    } else {
                        conn.ssid.clone()
                    };

                    if conn_expanded {
                        let r_auto = HitRect::new(card.x + 48.0, action_y, card.w - 60.0, 22.0);
                        draw_checkbox_row(
                            dc,
                            engine,
                            r_auto,
                            conn.auto_connect,
                            if zh { "自动连接" } else { "Connect automatically" },
                            pal,
                            dark,
                        );
                        Self::push_clipped_hit(
                            &mut ui.hits,
                            clip_top,
                            clip_bottom,
                            QsControlId::WifiConnectedAutoConnect,
                            r_auto,
                            Some(QsAction::SetWifiAutoConnect {
                                profile_name: prof_key.clone(),
                                auto_connect: !conn.auto_connect,
                            }),
                            false,
                        );
                        action_y += 28.0;

                        let half_w = ((card.w - 30.0) * 0.5).max(70.0);
                        let r_forget = HitRect::new(card.x + 12.0, action_y, half_w, 28.0);
                        let st_f = ui.ctrl_state(&QsControlId::WifiConnectedForget);
                        Self::draw_btn(dc, r_forget, 4.0, pal, st_f);
                        draw_text(
                            dc,
                            if zh { "忘记" } else { "Forget" },
                            &engine.fonts.caption_center,
                            r_forget.x,
                            r_forget.y,
                            r_forget.w,
                            r_forget.h,
                            pal.text_primary,
                        );
                        Self::push_clipped_hit(
                            &mut ui.hits,
                            clip_top,
                            clip_bottom,
                            QsControlId::WifiConnectedForget,
                            r_forget,
                            Some(QsAction::ForgetWifi(prof_key)),
                            false,
                        );

                        let r_disc = HitRect::new(card.x + 12.0 + half_w + 6.0, action_y, half_w, 28.0);
                        Self::draw_disconnect_button(
                            ui,
                            dc,
                            engine,
                            pal,
                            s,
                            sys.wifi_disconnecting,
                            anim_phase,
                            clip_top,
                            clip_bottom,
                            id_disc,
                            r_disc,
                        );
                    } else {
                        let r_disc = HitRect::new(
                            card.x + card.w - 118.0,
                            action_y,
                            106.0,
                            28.0,
                        );
                        Self::draw_disconnect_button(
                            ui,
                            dc,
                            engine,
                            pal,
                            s,
                            sys.wifi_disconnecting,
                            anim_phase,
                            clip_top,
                            clip_bottom,
                            id_disc,
                            r_disc,
                        );
                    }
                }
                cy += conn_card_h + 8.0;
            }

            if others.is_empty() && connected_opt.is_none() {
                if cy + 40.0 >= clip_top && cy <= clip_bottom {
                    crate::render::draw_text_clipped(
                        dc.dc,
                        s.wifi_no_nearby,
                        &engine.fonts.caption_wrap,
                        18.0 + slide_dx,
                        cy + 4.0,
                        wf - 36.0,
                        38.0,
                        pal.text_secondary,
                    );
                }
                cy += 44.0;
            } else {
                for net in &others {
                    let is_exp = matches!(wst.expanded, Some(WifiExpandedTarget::Network(ss)) if ss == &net.ssid);
                    let err_msg = card_err_msg(&net.ssid);
                    let card_h = net_card_height(net);
                    let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, card_h);
                    if card.y + card.h >= clip_top && card.y <= clip_bottom {
                        let is_conn_busy = sys.wifi_busy_ssid.as_deref() == Some(net.ssid.as_str());
                        let id_row = QsControlId::WifiNetworkRow(net.ssid.clone());
                        let row_hov = ui.ctrl_state(&id_row) != ControlVisualState::Rest;
                        let (row_bg, row_bd, stroke_w) = if is_conn_busy || is_exp {
                            let (bg, bd) = crate::flyouts::ui::selection_surface(pal, dark, row_hov);
                            (bg, bd, if is_exp { 1.2 } else { 1.0 })
                        } else {
                            (
                                crate::flyouts::ui::card_fill(pal, dark, row_hov, false),
                                crate::flyouts::ui::card_border(pal, dark, row_hov),
                                1.0,
                            )
                        };
                        fill_round_rect(dc, card.x, card.y, card.w, card.h, crate::flyouts::ui::RADIUS_CARD, row_bg);
                        stroke_round_rect(
                            dc,
                            card.x + 0.5,
                            card.y + 0.5,
                            card.w - 1.0,
                            card.h - 1.0,
                            crate::flyouts::ui::RADIUS_CARD,
                            stroke_w,
                            row_bd,
                        );

                        Self::push_clipped_hit(
                            &mut ui.hits,
                            clip_top,
                            clip_bottom,
                            id_row,
                            card,
                            if is_conn_busy {
                                None
                            } else {
                                Some(QsAction::ToggleWifiExpand(WifiExpandedTarget::Network(
                                    net.ssid.clone(),
                                )))
                            },
                            false,
                        );

                        draw_win11_wifi_icon(
                            dc,
                            engine,
                            card.x + 12.0,
                            card.y + 10.0,
                            28.0,
                            28.0,
                            net.signal,
                            net.secured,
                            true,
                            if is_conn_busy || is_exp {
                                pal.accent
                            } else {
                                pal.text_primary
                            },
                            row_bg,
                        );

                        draw_text(
                            dc,
                            &net.ssid,
                            &engine.fonts.body_bold,
                            card.x + 48.0,
                            card.y + 6.0,
                            card.w - (if is_exp || is_conn_busy { 72.0 } else { 100.0 }),
                            18.0,
                            pal.text_primary,
                        );
                        let sub = if is_conn_busy {
                            s.wifi_connecting.to_string()
                        } else if is_exp && net.needs_password() {
                            if zh {
                                "输入网络安全密钥".to_string()
                            } else {
                                "Enter network security key".to_string()
                            }
                        } else if is_exp && net.is_enterprise() && !net.is_saved {
                            if zh {
                                "输入 802.1X 企业凭据".to_string()
                            } else {
                                "Enter 802.1X credentials".to_string()
                            }
                        } else if net.is_enterprise() {
                            if zh {
                                format!("{}% · 企业", net.signal)
                            } else {
                                format!("{}% · Enterprise", net.signal)
                            }
                        } else if !net.secured {
                            if zh {
                                format!("{}% · 开放", net.signal)
                            } else {
                                format!("{}% · Open", net.signal)
                            }
                        } else {
                            format!("{}%", net.signal)
                        };
                        draw_text(
                            dc,
                            &sub,
                            &engine.fonts.caption,
                            card.x + 48.0,
                            card.y + 25.0,
                            card.w - (if is_exp { 72.0 } else { 100.0 }),
                            16.0,
                            if is_conn_busy || is_exp {
                                pal.accent
                            } else {
                                pal.text_secondary
                            },
                        );

                        if !is_exp {
                            if net.is_saved && !is_conn_busy && !net.is_enterprise() {
                                let sig_w = engine.measure_text_width(
                                    &sub,
                                    &engine.fonts.caption,
                                    140.0,
                                    16.0,
                                );
                                let bx = card.x + 48.0 + sig_w + 8.0;
                                let bw = (engine.measure_text_width(
                                    s.wifi_saved_badge,
                                    &engine.fonts.clock_date,
                                    70.0,
                                    16.0,
                                ) + 12.0)
                                    .clamp(42.0, 66.0);
                                if bx + bw < card.x + card.w - 42.0 {
                                    fill_round_rect(
                                        dc,
                                        bx,
                                        card.y + 25.0,
                                        bw,
                                        16.0,
                                        4.0,
                                        pal.accent.with_alpha(if dark { 0.18 } else { 0.11 }),
                                    );
                                    draw_text(
                                        dc,
                                        s.wifi_saved_badge,
                                        &engine.fonts.clock_date,
                                        bx,
                                        card.y + 25.0,
                                        bw,
                                        16.0,
                                        pal.accent,
                                    );
                                }
                            }
                            if is_conn_busy {
                                draw_spinner_ring(
                                    engine,
                                    dc,
                                    card.x + card.w - 24.0,
                                    card.y + 24.0,
                                    6.5,
                                    1.8,
                                    anim_phase,
                                    pal.accent,
                                );
                            } else {
                                draw_text(
                                    dc,
                                    "\u{E70D}",
                                    &engine.fonts.icon_xs,
                                    card.x + card.w - 30.0,
                                    card.y + 14.0,
                                    20.0,
                                    20.0,
                                    pal.text_secondary,
                                );
                            }
                            if let Some(err) = err_msg {
                                draw_text(
                                    dc,
                                    &err,
                                    &engine.fonts.clock_date,
                                    card.x + 14.0,
                                    card.y + 45.0,
                                    card.w - 28.0,
                                    16.0,
                                    Rgba::new(220, 68, 68, 1.0),
                                );
                            }
                        } else {
                            draw_text(
                                dc,
                                "\u{E70E}",
                                &engine.fonts.icon_xs,
                                card.x + card.w - 30.0,
                                card.y + 14.0,
                                20.0,
                                20.0,
                                pal.accent,
                            );

                            if net.is_saved {
                                let prof_key = if !net.profile_name.is_empty() {
                                    net.profile_name.clone()
                                } else {
                                    net.ssid.clone()
                                };
                                let r_auto = HitRect::new(card.x + 48.0, card.y + 46.0, card.w - 60.0, 22.0);
                                draw_checkbox_row(
                                    dc,
                                    engine,
                                    r_auto,
                                    net.auto_connect,
                                    if zh { "自动连接" } else { "Connect automatically" },
                                    pal,
                                    dark,
                                );
                                Self::push_clipped_hit(
                                    &mut ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    QsControlId::WifiNetAutoConnect(net.ssid.clone()),
                                    r_auto,
                                    Some(QsAction::SetWifiAutoConnect {
                                        profile_name: prof_key.clone(),
                                        auto_connect: !net.auto_connect,
                                    }),
                                    false,
                                );
                                let mut btn_y = card.y + 76.0;
                                if let Some(err) = err_msg {
                                    draw_text(
                                        dc,
                                        &err,
                                        &engine.fonts.clock_date,
                                        card.x + 12.0,
                                        card.y + 72.0,
                                        card.w - 24.0,
                                        16.0,
                                        Rgba::new(220, 68, 68, 1.0),
                                    );
                                    btn_y = card.y + 92.0;
                                }
                                Self::draw_two_action_buttons(
                                    ui,
                                    dc,
                                    engine,
                                    pal,
                                    clip_top,
                                    clip_bottom,
                                    card,
                                    btn_y,
                                    is_conn_busy,
                                    anim_phase,
                                    QsControlId::WifiConnect(net.ssid.clone()),
                                    s.connect,
                                    Some(QsAction::ConnectWifi(net.ssid.clone())),
                                    QsControlId::WifiNetForget(net.ssid.clone()),
                                    if zh { "忘记" } else { "Forget" },
                                    Some(QsAction::ForgetWifi(prof_key)),
                                );
                            } else if net.is_enterprise() {
                                let r_user = HitRect::new(card.x + 12.0, card.y + 48.0, card.w - 24.0, 30.0);
                                draw_input_field(
                                    dc,
                                    engine,
                                    r_user,
                                    wst.user_text,
                                    if zh {
                                        "用户名（或 域\\用户名）"
                                    } else {
                                        "Username (or DOMAIN\\user)"
                                    },
                                    false,
                                    true,
                                    wst.input_focus == WifiInputField::EnterpriseUser,
                                    wst.caret_on,
                                    dark,
                                    pal,
                                );
                                Self::push_clipped_hit(
                                    &mut ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    QsControlId::WifiEntUserInput,
                                    r_user,
                                    Some(QsAction::FocusWifiInput(WifiInputField::EnterpriseUser)),
                                    false,
                                );

                                let r_pass = HitRect::new(card.x + 12.0, card.y + 84.0, card.w - 24.0, 30.0);
                                draw_input_field(
                                    dc,
                                    engine,
                                    r_pass,
                                    wst.pw_text,
                                    if zh { "输入密码" } else { "Enter password" },
                                    true,
                                    wst.pw_reveal,
                                    wst.input_focus == WifiInputField::EnterprisePass,
                                    wst.caret_on,
                                    dark,
                                    pal,
                                );
                                Self::push_clipped_hit(
                                    &mut ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    QsControlId::WifiPwInput,
                                    HitRect::new(r_pass.x, r_pass.y, r_pass.w - 30.0, r_pass.h),
                                    Some(QsAction::FocusWifiInput(WifiInputField::EnterprisePass)),
                                    false,
                                );
                                Self::draw_pw_reveal_eye(
                                    ui,
                                    dc,
                                    engine,
                                    pal,
                                    clip_top,
                                    clip_bottom,
                                    r_pass,
                                    wst.pw_reveal,
                                );

                                let r_auto = HitRect::new(card.x + 12.0, card.y + 120.0, card.w - 24.0, 22.0);
                                draw_checkbox_row(
                                    dc,
                                    engine,
                                    r_auto,
                                    wst.pw_auto_connect,
                                    if zh { "自动连接" } else { "Connect automatically" },
                                    pal,
                                    dark,
                                );
                                Self::push_clipped_hit(
                                    &mut ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    QsControlId::WifiPwAutoConnect,
                                    r_auto,
                                    Some(QsAction::ToggleWifiPwAutoConnect),
                                    false,
                                );

                                let mut btn_y = card.y + 150.0;
                                if let Some(err) = err_msg {
                                    draw_text(
                                        dc,
                                        &err,
                                        &engine.fonts.clock_date,
                                        card.x + 12.0,
                                        card.y + 145.0,
                                        card.w - 24.0,
                                        16.0,
                                        Rgba::new(220, 68, 68, 1.0),
                                    );
                                    btn_y = card.y + 168.0;
                                }

                                let third_w = ((card.w - 36.0) / 3.0).max(56.0);
                                let r_sub = HitRect::new(card.x + 12.0, btn_y, third_w, 28.0);
                                Self::draw_primary_submit_btn(
                                    ui,
                                    dc,
                                    engine,
                                    pal,
                                    clip_top,
                                    clip_bottom,
                                    r_sub,
                                    is_conn_busy,
                                    anim_phase,
                                    QsControlId::WifiPwSubmit,
                                    s.connect,
                                    QsAction::SubmitWifiEnterprise,
                                );
                                let r_sys = HitRect::new(card.x + 18.0 + third_w, btn_y, third_w, 28.0);
                                let st_sys = ui.ctrl_state(&QsControlId::WifiEntSettings);
                                Self::draw_btn(dc, r_sys, 5.0, pal, st_sys);
                                draw_text(
                                    dc,
                                    if zh { "设置" } else { "Settings" },
                                    &engine.fonts.caption_center,
                                    r_sys.x,
                                    r_sys.y,
                                    r_sys.w,
                                    r_sys.h,
                                    pal.text_primary,
                                );
                                Self::push_clipped_hit(
                                    &mut ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    QsControlId::WifiEntSettings,
                                    r_sys,
                                    Some(QsAction::OpenWinUri("ms-settings:network-wifi")),
                                    false,
                                );
                                let r_can = HitRect::new(card.x + 24.0 + third_w * 2.0, btn_y, third_w, 28.0);
                                Self::draw_cancel_btn(
                                    ui,
                                    dc,
                                    engine,
                                    pal,
                                    clip_top,
                                    clip_bottom,
                                    r_can,
                                    zh,
                                );
                            } else if net.needs_password() {
                                let r_input = HitRect::new(card.x + 12.0, card.y + 48.0, card.w - 24.0, 30.0);
                                draw_input_field(
                                    dc,
                                    engine,
                                    r_input,
                                    wst.pw_text,
                                    if zh { "输入网络密码" } else { "Enter security key" },
                                    true,
                                    wst.pw_reveal,
                                    true,
                                    wst.caret_on,
                                    dark,
                                    pal,
                                );
                                Self::push_clipped_hit(
                                    &mut ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    QsControlId::WifiPwInput,
                                    HitRect::new(r_input.x, r_input.y, r_input.w - 30.0, r_input.h),
                                    Some(QsAction::FocusWifiInput(WifiInputField::Password)),
                                    false,
                                );
                                Self::draw_pw_reveal_eye(
                                    ui,
                                    dc,
                                    engine,
                                    pal,
                                    clip_top,
                                    clip_bottom,
                                    r_input,
                                    wst.pw_reveal,
                                );

                                let r_auto = HitRect::new(card.x + 12.0, card.y + 84.0, card.w - 24.0, 22.0);
                                draw_checkbox_row(
                                    dc,
                                    engine,
                                    r_auto,
                                    wst.pw_auto_connect,
                                    if zh { "自动连接" } else { "Connect automatically" },
                                    pal,
                                    dark,
                                );
                                Self::push_clipped_hit(
                                    &mut ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    QsControlId::WifiPwAutoConnect,
                                    r_auto,
                                    Some(QsAction::ToggleWifiPwAutoConnect),
                                    false,
                                );

                                let mut btn_row_y = card.y + 114.0;
                                if let Some(err) = err_msg {
                                    draw_text(
                                        dc,
                                        &err,
                                        &engine.fonts.clock_date,
                                        card.x + 12.0,
                                        card.y + 109.0,
                                        card.w - 24.0,
                                        16.0,
                                        Rgba::new(220, 68, 68, 1.0),
                                    );
                                    btn_row_y = card.y + 132.0;
                                }
                                Self::draw_two_action_buttons(
                                    ui,
                                    dc,
                                    engine,
                                    pal,
                                    clip_top,
                                    clip_bottom,
                                    card,
                                    btn_row_y,
                                    is_conn_busy,
                                    anim_phase,
                                    QsControlId::WifiPwSubmit,
                                    s.connect,
                                    Some(QsAction::SubmitWifiPassword),
                                    QsControlId::WifiPwCancel,
                                    if zh { "取消" } else { "Cancel" },
                                    Some(QsAction::CancelWifiPassword),
                                );
                            } else {
                                // Unsaved open / OWE network
                                let r_auto = HitRect::new(card.x + 48.0, card.y + 46.0, card.w - 60.0, 22.0);
                                draw_checkbox_row(
                                    dc,
                                    engine,
                                    r_auto,
                                    wst.pw_auto_connect,
                                    if zh { "自动连接" } else { "Connect automatically" },
                                    pal,
                                    dark,
                                );
                                Self::push_clipped_hit(
                                    &mut ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    QsControlId::WifiPwAutoConnect,
                                    r_auto,
                                    Some(QsAction::ToggleWifiPwAutoConnect),
                                    false,
                                );
                                let mut btn_y = card.y + 76.0;
                                if let Some(err) = err_msg {
                                    draw_text(
                                        dc,
                                        &err,
                                        &engine.fonts.clock_date,
                                        card.x + 12.0,
                                        card.y + 72.0,
                                        card.w - 24.0,
                                        16.0,
                                        Rgba::new(220, 68, 68, 1.0),
                                    );
                                    btn_y = card.y + 92.0;
                                }
                                Self::draw_two_action_buttons(
                                    ui,
                                    dc,
                                    engine,
                                    pal,
                                    clip_top,
                                    clip_bottom,
                                    card,
                                    btn_y,
                                    is_conn_busy,
                                    anim_phase,
                                    QsControlId::WifiConnect(net.ssid.clone()),
                                    s.connect,
                                    Some(QsAction::ConnectWifiWithAuto(net.ssid.clone())),
                                    QsControlId::WifiPwCancel,
                                    if zh { "取消" } else { "Cancel" },
                                    Some(QsAction::CancelWifiPassword),
                                );
                            }
                        }
                    }
                    cy += card_h + 6.0;
                }
            }

            // Hidden network entry
            {
                let is_hidden_exp = matches!(wst.expanded, Some(WifiExpandedTarget::Hidden));
                let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, hidden_card_h);
                if card.y + card.h >= clip_top && card.y <= clip_bottom {
                    let id_row = QsControlId::WifiHiddenRow;
                    let row_hov = ui.ctrl_state(&id_row) != ControlVisualState::Rest;
                    let (bg, bd, stroke_w) = if is_hidden_exp {
                        let (sbg, sbd) = crate::flyouts::ui::selection_surface(pal, dark, row_hov);
                        (sbg, sbd, 1.2)
                    } else {
                        (
                            crate::flyouts::ui::card_fill(pal, dark, row_hov, false),
                            crate::flyouts::ui::card_border(pal, dark, row_hov),
                            1.0,
                        )
                    };
                    fill_round_rect(dc, card.x, card.y, card.w, card.h, crate::flyouts::ui::RADIUS_CARD, bg);
                    stroke_round_rect(
                        dc,
                        card.x + 0.5,
                        card.y + 0.5,
                        card.w - 1.0,
                        card.h - 1.0,
                        crate::flyouts::ui::RADIUS_CARD,
                        stroke_w,
                        bd,
                    );
                    Self::push_clipped_hit(
                        &mut ui.hits,
                        clip_top,
                        clip_bottom,
                        id_row,
                        card,
                        Some(QsAction::ToggleWifiExpand(WifiExpandedTarget::Hidden)),
                        false,
                    );
                    draw_text(
                        dc,
                        "\u{E701}",
                        &engine.fonts.icon_md,
                        card.x + 12.0,
                        card.y + 7.0,
                        28.0,
                        28.0,
                        if is_hidden_exp { pal.accent } else { pal.text_secondary },
                    );
                    draw_text(
                        dc,
                        if zh { "隐藏的网络" } else { "Hidden network" },
                        &engine.fonts.body_bold,
                        card.x + 48.0,
                        card.y + 10.0,
                        card.w - 86.0,
                        20.0,
                        pal.text_primary,
                    );
                    draw_text(
                        dc,
                        if is_hidden_exp { "\u{E70E}" } else { "\u{E70D}" },
                        &engine.fonts.icon_xs,
                        card.x + card.w - 30.0,
                        card.y + 11.0,
                        20.0,
                        20.0,
                        if is_hidden_exp { pal.accent } else { pal.text_secondary },
                    );

                    if is_hidden_exp {
                        let r_ssid = HitRect::new(card.x + 12.0, card.y + 42.0, card.w - 24.0, 30.0);
                        draw_input_field(
                            dc,
                            engine,
                            r_ssid,
                            wst.hidden_ssid,
                            if zh { "输入网络名称 (SSID)" } else { "Enter network name (SSID)" },
                            false,
                            true,
                            wst.input_focus == WifiInputField::HiddenSsid,
                            wst.caret_on,
                            dark,
                            pal,
                        );
                        Self::push_clipped_hit(
                            &mut ui.hits,
                            clip_top,
                            clip_bottom,
                            QsControlId::WifiHiddenSsidInput,
                            r_ssid,
                            Some(QsAction::FocusWifiInput(WifiInputField::HiddenSsid)),
                            false,
                        );

                        let seg_w = ((card.w - 32.0) / 3.0).max(60.0);
                        let secs = [
                            (WifiHiddenSecurity::Wpa2Psk, if zh { "WPA2/WPA3" } else { "WPA2/3" }),
                            (WifiHiddenSecurity::Wpa3Sae, "WPA3"),
                            (WifiHiddenSecurity::Open, if zh { "开放" } else { "Open" }),
                        ];
                        for (si, (sec, lbl)) in secs.into_iter().enumerate() {
                            let sr = HitRect::new(
                                card.x + 12.0 + si as f32 * (seg_w + 4.0),
                                card.y + 78.0,
                                seg_w,
                                24.0,
                            );
                            let selected = wst.hidden_sec == sec;
                            let id_s = QsControlId::WifiHiddenSec(si as u8);
                            let st_s = ui.ctrl_state(&id_s);
                            if selected {
                                fill_round_rect(dc, sr.x, sr.y, sr.w, sr.h, crate::flyouts::ui::RADIUS_PILL, pal.accent);
                            } else {
                                Self::draw_btn(dc, sr, crate::flyouts::ui::RADIUS_PILL, pal, st_s);
                            }
                            draw_text(
                                dc,
                                lbl,
                                &engine.fonts.caption_center,
                                sr.x,
                                sr.y,
                                sr.w,
                                sr.h,
                                if selected { pal.accent_text } else { pal.text_primary },
                            );
                            Self::push_clipped_hit(
                                &mut ui.hits,
                                clip_top,
                                clip_bottom,
                                id_s,
                                sr,
                                Some(QsAction::SetWifiHiddenSec(sec)),
                                false,
                            );
                        }

                        let mut next_y = card.y + 108.0;
                        if wst.hidden_sec != WifiHiddenSecurity::Open {
                            let r_pass = HitRect::new(card.x + 12.0, next_y, card.w - 24.0, 30.0);
                            draw_input_field(
                                dc,
                                engine,
                                r_pass,
                                wst.pw_text,
                                if zh { "输入安全密钥" } else { "Enter security key" },
                                true,
                                wst.pw_reveal,
                                wst.input_focus == WifiInputField::HiddenPass,
                                wst.caret_on,
                                dark,
                                pal,
                            );
                            Self::push_clipped_hit(
                                &mut ui.hits,
                                clip_top,
                                clip_bottom,
                                QsControlId::WifiHiddenPassInput,
                                HitRect::new(r_pass.x, r_pass.y, r_pass.w - 30.0, r_pass.h),
                                Some(QsAction::FocusWifiInput(WifiInputField::HiddenPass)),
                                false,
                            );
                            Self::draw_pw_reveal_eye(
                                ui,
                                dc,
                                engine,
                                pal,
                                clip_top,
                                clip_bottom,
                                r_pass,
                                wst.pw_reveal,
                            );
                            next_y += 36.0;
                        }

                        let mut btn_y = next_y + 4.0;
                        if let Some(err) = hidden_err_msg.as_ref() {
                            draw_text(
                                dc,
                                err,
                                &engine.fonts.clock_date,
                                card.x + 12.0,
                                next_y,
                                card.w - 24.0,
                                16.0,
                                Rgba::new(220, 68, 68, 1.0),
                            );
                            btn_y += 18.0;
                        }
                        let hidden_busy = !wst.hidden_ssid.trim().is_empty()
                            && sys.wifi_busy_ssid.as_deref() == Some(wst.hidden_ssid.trim());
                        Self::draw_two_action_buttons(
                            ui,
                            dc,
                            engine,
                            pal,
                            clip_top,
                            clip_bottom,
                            card,
                            btn_y,
                            hidden_busy,
                            anim_phase,
                            QsControlId::WifiHiddenSubmit,
                            s.connect,
                            Some(QsAction::SubmitWifiHidden),
                            QsControlId::WifiHiddenCancel,
                            if zh { "取消" } else { "Cancel" },
                            Some(QsAction::CancelWifiPassword),
                        );
                    }
                }
                cy += hidden_card_h + 6.0;
            }
        } else {
            if sys.wifi_saved_profiles.is_empty() {
                if cy + 24.0 >= clip_top && cy <= clip_bottom {
                    draw_text(
                        dc,
                        s.wifi_no_saved,
                        &engine.fonts.caption_left,
                        18.0 + slide_dx,
                        cy + 8.0,
                        wf - 36.0,
                        22.0,
                        pal.text_secondary,
                    );
                }
                cy += 40.0;
            } else {
                for prof in &sys.wifi_saved_profiles {
                    let is_saved_exp = matches!(wst.expanded, Some(WifiExpandedTarget::Saved(n)) if n == &prof.name);
                    let card_h = saved_card_height(&prof.name);
                    let card = HitRect::new(14.0 + slide_dx, cy, wf - 28.0, card_h);
                    if card.y + card.h >= clip_top && card.y <= clip_bottom {
                        let id_row = QsControlId::WifiSavedRow(prof.name.clone());
                        let row_hov = ui.ctrl_state(&id_row) != ControlVisualState::Rest;
                        let (row_bg, row_bd, stroke_w) = if prof.connected || is_saved_exp {
                            let (bg, bd) = crate::flyouts::ui::selection_surface(pal, dark, row_hov);
                            (bg, bd, if is_saved_exp { 1.2 } else { 1.0 })
                        } else {
                            (
                                crate::flyouts::ui::card_fill(pal, dark, row_hov, false),
                                crate::flyouts::ui::card_border(pal, dark, row_hov),
                                1.0,
                            )
                        };
                        fill_round_rect(dc, card.x, card.y, card.w, card.h, crate::flyouts::ui::RADIUS_CARD, row_bg);
                        stroke_round_rect(
                            dc,
                            card.x + 0.5,
                            card.y + 0.5,
                            card.w - 1.0,
                            card.h - 1.0,
                            crate::flyouts::ui::RADIUS_CARD,
                            stroke_w,
                            row_bd,
                        );
                        Self::push_clipped_hit(
                            &mut ui.hits,
                            clip_top,
                            clip_bottom,
                            id_row,
                            card,
                            Some(QsAction::ToggleWifiExpand(WifiExpandedTarget::Saved(
                                prof.name.clone(),
                            ))),
                            false,
                        );

                        draw_win11_wifi_icon(
                            dc,
                            engine,
                            card.x + 12.0,
                            card.y + 8.0,
                            28.0,
                            28.0,
                            if prof.in_range { 100 } else { 50 },
                            false,
                            true,
                            if prof.connected || is_saved_exp {
                                pal.accent
                            } else {
                                pal.text_secondary
                            },
                            row_bg,
                        );
                        draw_text(
                            dc,
                            &prof.name,
                            &engine.fonts.body_bold,
                            card.x + 48.0,
                            card.y + 4.0,
                            card.w - 86.0,
                            18.0,
                            pal.text_primary,
                        );

                        let badge_txt = if prof.connected {
                            s.connected
                        } else if prof.in_range {
                            s.wifi_in_range_badge
                        } else {
                            s.wifi_saved_badge
                        };
                        let badge_col = if prof.connected {
                            pal.accent
                        } else {
                            pal.text_secondary
                        };
                        draw_text(
                            dc,
                            badge_txt,
                            &engine.fonts.caption,
                            card.x + 48.0,
                            card.y + 23.0,
                            card.w - 86.0,
                            16.0,
                            badge_col,
                        );
                        draw_text(
                            dc,
                            if is_saved_exp { "\u{E70E}" } else { "\u{E70D}" },
                            &engine.fonts.icon_xs,
                            card.x + card.w - 30.0,
                            card.y + 12.0,
                            20.0,
                            20.0,
                            if is_saved_exp { pal.accent } else { pal.text_secondary },
                        );

                        if is_saved_exp {
                            let r_auto = HitRect::new(card.x + 48.0, card.y + 44.0, card.w - 60.0, 22.0);
                            draw_checkbox_row(
                                dc,
                                engine,
                                r_auto,
                                prof.auto_connect,
                                if zh { "自动连接" } else { "Connect automatically" },
                                pal,
                                dark,
                            );
                            Self::push_clipped_hit(
                                &mut ui.hits,
                                clip_top,
                                clip_bottom,
                                QsControlId::WifiSavedAutoConnect(prof.name.clone()),
                                r_auto,
                                Some(QsAction::SetWifiAutoConnect {
                                    profile_name: prof.name.clone(),
                                    auto_connect: !prof.auto_connect,
                                }),
                                false,
                            );

                            let btn_y = card.y + 72.0;
                            if prof.in_range && !prof.connected {
                                let is_conn_busy =
                                    sys.wifi_busy_ssid.as_deref() == Some(prof.name.as_str());
                                Self::draw_two_action_buttons(
                                    ui,
                                    dc,
                                    engine,
                                    pal,
                                    clip_top,
                                    clip_bottom,
                                    card,
                                    btn_y,
                                    is_conn_busy,
                                    anim_phase,
                                    QsControlId::WifiSavedConnect(prof.name.clone()),
                                    s.connect,
                                    Some(QsAction::ConnectWifi(prof.name.clone())),
                                    QsControlId::WifiSavedForget(prof.name.clone()),
                                    if zh { "忘记" } else { "Forget" },
                                    Some(QsAction::ForgetWifi(prof.name.clone())),
                                );
                            } else {
                                let r_forget = HitRect::new(card.x + 12.0, btn_y, card.w - 24.0, 28.0);
                                let st_f = ui.ctrl_state(&QsControlId::WifiSavedForget(prof.name.clone()));
                                Self::draw_btn(dc, r_forget, 5.0, pal, st_f);
                                draw_text(
                                    dc,
                                    if zh { "忘记" } else { "Forget" },
                                    &engine.fonts.caption_center,
                                    r_forget.x,
                                    r_forget.y,
                                    r_forget.w,
                                    r_forget.h,
                                    pal.text_primary,
                                );
                                Self::push_clipped_hit(
                                    &mut ui.hits,
                                    clip_top,
                                    clip_bottom,
                                    QsControlId::WifiSavedForget(prof.name.clone()),
                                    r_forget,
                                    Some(QsAction::ForgetWifi(prof.name.clone())),
                                    false,
                                );
                            }
                        }
                    }
                    cy += card_h + 6.0;
                }
            }
        }

        *content_h = (cy - start_y).max(0.0);
        *scroll_y = (*scroll_y).clamp(0.0, (*content_h - view_h).max(0.0));
        unsafe {
            dc.dc.PopAxisAlignedClip();
        }
        Self::draw_scrollbar(dc, wf, clip_top, view_h, *scroll_y, *content_h, pal);

        let fy = hf - 42.0;
        fill_round_rect(dc, 0.0, fy, wf, 1.0, 0.0, pal.border);
        let id_more = QsControlId::WifiMoreSettings;
        let st_more = ui.ctrl_state(&id_more);
        let r_more = HitRect::new(14.0 + slide_dx, fy + 6.0, wf - 64.0, 30.0);
        Self::draw_subtle_btn(dc, r_more, 4.0, pal, st_more);
        draw_text(
            dc,
            s.open_wifi_settings,
            &engine.fonts.body,
            r_more.x + 8.0,
            r_more.y,
            r_more.w - 12.0,
            r_more.h,
            pal.text_primary.with_alpha(0.88),
        );
        ui.push_hit(
            id_more,
            r_more,
            Some(QsAction::OpenWinUri("ms-settings:network-wifi")),
            false,
        );

        let id_scan = QsControlId::WifiScan;
        let st_scan = ui.ctrl_state(&id_scan);
        let r_scan = HitRect::new(wf - 44.0 + slide_dx, fy + 6.0, 30.0, 30.0);
        Self::draw_subtle_btn(dc, r_scan, 4.0, pal, st_scan);
        let rot_deg = if sys.wifi_scanning {
            (anim_phase * 390.0) % 360.0
        } else {
            0.0
        };
        draw_rotating_text(
            dc,
            "\u{E72C}",
            &engine.fonts.icon_md,
            r_scan.x,
            r_scan.y,
            r_scan.w,
            r_scan.h,
            rot_deg,
            if sys.wifi_scanning {
                pal.accent
            } else {
                pal.text_primary
            },
        );
        ui.push_hit(id_scan, r_scan, Some(QsAction::ScanWifi), false);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_disconnect_button(
        ui: &mut QsInteraction,
        dc: DrawCtx<'_>,
        engine: &RenderEngine,
        pal: &ThemePalette,
        s: &crate::i18n::Strings,
        disconnecting: bool,
        anim_phase: f32,
        clip_top: f32,
        clip_bottom: f32,
        id_disc: QsControlId,
        r_disc: HitRect,
    ) {
        let st_disc = ui.ctrl_state(&id_disc);
        if disconnecting {
            fill_round_rect(dc, r_disc.x, r_disc.y, r_disc.w, r_disc.h, 4.0, pal.pill_bg);
            draw_spinner_ring(
                engine,
                dc,
                r_disc.x + 15.0,
                r_disc.y + r_disc.h * 0.5,
                6.0,
                1.8,
                anim_phase,
                pal.accent,
            );
            draw_text(
                dc,
                s.wifi_disconnecting,
                &engine.fonts.caption,
                r_disc.x + 26.0,
                r_disc.y,
                r_disc.w - 30.0,
                r_disc.h,
                pal.accent,
            );
        } else {
            Self::draw_btn(dc, r_disc, 4.0, pal, st_disc);
            draw_text(
                dc,
                s.wifi_disconnect_full,
                &engine.fonts.caption_center,
                r_disc.x,
                r_disc.y,
                r_disc.w,
                r_disc.h,
                pal.text_primary,
            );
            Self::push_clipped_hit(
                &mut ui.hits,
                clip_top,
                clip_bottom,
                id_disc,
                r_disc,
                Some(QsAction::DisconnectWifi),
                false,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pw_reveal_eye(
        ui: &mut QsInteraction,
        dc: DrawCtx<'_>,
        engine: &RenderEngine,
        pal: &ThemePalette,
        clip_top: f32,
        clip_bottom: f32,
        r_input: HitRect,
        reveal: bool,
    ) {
        let r_eye = HitRect::new(r_input.x + r_input.w - 28.0, r_input.y + 2.0, 26.0, 26.0);
        let st_eye = ui.ctrl_state(&QsControlId::WifiPwReveal);
        Self::draw_subtle_btn(dc, r_eye, 4.0, pal, st_eye);
        draw_text(
            dc,
            if reveal { "\u{ED1A}" } else { "\u{E7B3}" },
            &engine.fonts.icon_sm,
            r_eye.x,
            r_eye.y,
            r_eye.w,
            r_eye.h,
            pal.text_secondary,
        );
        Self::push_clipped_hit(
            &mut ui.hits,
            clip_top,
            clip_bottom,
            QsControlId::WifiPwReveal,
            r_eye,
            Some(QsAction::ToggleWifiPwReveal),
            false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_primary_submit_btn(
        ui: &mut QsInteraction,
        dc: DrawCtx<'_>,
        engine: &RenderEngine,
        pal: &ThemePalette,
        clip_top: f32,
        clip_bottom: f32,
        r_sub: HitRect,
        busy: bool,
        anim_phase: f32,
        id_sub: QsControlId,
        label: &str,
        act: QsAction,
    ) {
        if busy {
            fill_round_rect(dc, r_sub.x, r_sub.y, r_sub.w, r_sub.h, crate::flyouts::ui::RADIUS_PILL, pal.accent);
            draw_spinner_ring(
                engine,
                dc,
                r_sub.x + r_sub.w * 0.5,
                r_sub.y + r_sub.h * 0.5,
                6.5,
                1.8,
                anim_phase,
                pal.accent_text,
            );
        } else {
            let st_sub = ui.ctrl_state(&id_sub);
            let sub_bg = match st_sub {
                ControlVisualState::Pressed => pal.accent.with_alpha(0.84),
                ControlVisualState::Hover => pal.accent.with_alpha(0.92),
                _ => pal.accent,
            };
            fill_round_rect(dc, r_sub.x, r_sub.y, r_sub.w, r_sub.h, crate::flyouts::ui::RADIUS_PILL, sub_bg);
            draw_text(
                dc,
                label,
                &engine.fonts.caption_bold,
                r_sub.x,
                r_sub.y,
                r_sub.w,
                r_sub.h,
                pal.accent_text,
            );
            Self::push_clipped_hit(
                &mut ui.hits,
                clip_top,
                clip_bottom,
                id_sub,
                r_sub,
                Some(act),
                false,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cancel_btn(
        ui: &mut QsInteraction,
        dc: DrawCtx<'_>,
        engine: &RenderEngine,
        pal: &ThemePalette,
        clip_top: f32,
        clip_bottom: f32,
        r_can: HitRect,
        zh: bool,
    ) {
        let st_can = ui.ctrl_state(&QsControlId::WifiPwCancel);
        Self::draw_btn(dc, r_can, 5.0, pal, st_can);
        draw_text(
            dc,
            if zh { "取消" } else { "Cancel" },
            &engine.fonts.caption_center,
            r_can.x,
            r_can.y,
            r_can.w,
            r_can.h,
            pal.text_primary,
        );
        Self::push_clipped_hit(
            &mut ui.hits,
            clip_top,
            clip_bottom,
            QsControlId::WifiPwCancel,
            r_can,
            Some(QsAction::CancelWifiPassword),
            false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_two_action_buttons(
        ui: &mut QsInteraction,
        dc: DrawCtx<'_>,
        engine: &RenderEngine,
        pal: &ThemePalette,
        clip_top: f32,
        clip_bottom: f32,
        card: HitRect,
        btn_y: f32,
        busy: bool,
        anim_phase: f32,
        id_left: QsControlId,
        left_label: &str,
        left_act: Option<QsAction>,
        id_right: QsControlId,
        right_label: &str,
        right_act: Option<QsAction>,
    ) {
        let half_w = ((card.w - 30.0) * 0.5).max(70.0);
        let r_left = HitRect::new(card.x + 12.0, btn_y, half_w, 28.0);
        if let Some(act) = left_act {
            Self::draw_primary_submit_btn(
                ui,
                dc,
                engine,
                pal,
                clip_top,
                clip_bottom,
                r_left,
                busy,
                anim_phase,
                id_left,
                left_label,
                act,
            );
        }
        let r_right = HitRect::new(card.x + 12.0 + half_w + 6.0, btn_y, half_w, 28.0);
        let st_r = ui.ctrl_state(&id_right);
        Self::draw_btn(dc, r_right, 5.0, pal, st_r);
        draw_text(
            dc,
            right_label,
            &engine.fonts.caption_center,
            r_right.x,
            r_right.y,
            r_right.w,
            r_right.h,
            pal.text_primary,
        );
        Self::push_clipped_hit(
            &mut ui.hits,
            clip_top,
            clip_bottom,
            id_right,
            r_right,
            right_act,
            false,
        );
    }
}
