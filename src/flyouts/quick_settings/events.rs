use super::*;

impl QuickSettingsFlyout {
    pub fn handle_event(
        &mut self,
        ev: PopupEvent,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        hub: &ServiceHub,
    ) -> QsSideEffect {
        match ev {
            PopupEvent::Access(request) => self.handle_access(request, engine, cfg, sys, hub),
            PopupEvent::KeyDown(vk) if crate::accessibility::key_down(self.host.hwnd, vk) => QsSideEffect::None,
            PopupEvent::KeyDown(0x21 | 0x22) => {
                let up = matches!(ev, PopupEvent::KeyDown(0x21));
                self.handle_event(PopupEvent::Wheel(if up { 480 } else { -480 }), engine, cfg, sys, hub)
            }
            PopupEvent::AnimTick => {
                let host_moving = self.host.tick_anim_keep_timer();
                let internal_moving = self.step_internal_anim(engine, cfg, sys);
                if !(host_moving || internal_moving) || self.host.is_vsync_driven() {
                    self.host.cancel_anim_timer();
                } else {
                    self.host.ensure_anim_timer();
                }
                QsSideEffect::None
            }
            PopupEvent::RefreshTick => {
                if self.page == QsPage::Main && !self.edit_mode {
                    self.redraw_if_visible(engine, cfg, sys);
                }
                QsSideEffect::None
            }
            PopupEvent::RecoverRedraw => {
                if self.host.visible || self.host.pending_show.is_some() {
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    self.render(engine, cfg, sys);
                    self.present_after_render(engine, cfg, sys, act, anim);
                }
                QsSideEffect::None
            }
            PopupEvent::Deactivate => {
                self.hide();
                QsSideEffect::None
            }
            PopupEvent::CaretTick => {
                if self.page == QsPage::Wifi && self.wifi_has_text_input(sys) {
                    self.wifi_caret_on = !self.wifi_caret_on;
                    self.redraw_if_visible(engine, cfg, sys);
                } else {
                    self.host.stop_caret_blink();
                }
                QsSideEffect::None
            }
            PopupEvent::Char(ch) => {
                if self.page == QsPage::Wifi && self.wifi_has_text_input(sys) {
                    let active_key = self.wifi_active_input_key();
                    let a11y_ok = crate::accessibility::focused_key(self.host.hwnd)
                        .is_none_or(|key| active_key == Some(key.as_str()));
                    if a11y_ok {
                        if ch == '\u{0016}' {
                            // Ctrl+V paste
                            if let Some(clip) = read_text_from_clipboard(self.host.hwnd) {
                                let clean: String = clip.chars().filter(|c| !c.is_control()).collect();
                                if !clean.is_empty() {
                                    if let Some((buf, cap)) = self.wifi_active_text_mut() {
                                        let room = cap.saturating_sub(buf.chars().count());
                                        let piece: String = clean.chars().take(room).collect();
                                        if !piece.is_empty() {
                                            buf.push_str(&piece);
                                            self.wifi_pw_local_err = None;
                                            self.wifi_caret_on = true;
                                            self.host.start_caret_blink();
                                            self.redraw_if_visible(engine, cfg, sys);
                                        }
                                    }
                                }
                            }
                        } else if !ch.is_control() {
                            if let Some((buf, cap)) = self.wifi_active_text_mut() {
                                if buf.chars().count() < cap {
                                    buf.push(ch);
                                    self.wifi_pw_local_err = None;
                                    self.wifi_caret_on = true;
                                    self.host.start_caret_blink();
                                    self.redraw_if_visible(engine, cfg, sys);
                                }
                            }
                        }
                    }
                }
                QsSideEffect::None
            }
            PopupEvent::Leave => {
                self.ui.last_cursor = None;
                self.host.set_cursor(PopupCursor::Arrow);
                if self.tile_drag.is_none()
                    && self.ui.dragging_slider_id.is_none()
                    && self.ui.hovered_id.take().is_some()
                {
                    self.redraw_if_visible(engine, cfg, sys);
                }
                QsSideEffect::None
            }
            PopupEvent::Cancel => {
                if self.ui.dragging_slider_id.is_some() || self.tile_drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                self.ui.clear_pointer();
                self.redraw_if_visible(engine, cfg, sys);
                QsSideEffect::None
            }
            PopupEvent::KeyDown(vk) if self.page == QsPage::Wifi && self.wifi_expanded.is_some() => {
                if vk == VK_ESCAPE.0 {
                    self.close_wifi_pw_prompt();
                    self.redraw_if_visible(engine, cfg, sys);
                } else if vk == VK_TAB.0 && self.cycle_wifi_input_focus(sys) {
                    self.redraw_if_visible(engine, cfg, sys);
                } else if vk == VK_BACK.0 && self.wifi_has_text_input(sys) {
                    let active_key = self.wifi_active_input_key();
                    if crate::accessibility::focused_key(self.host.hwnd)
                        .is_none_or(|key| active_key == Some(key.as_str()))
                    {
                        if let Some((buf, _)) = self.wifi_active_text_mut() {
                            if buf.pop().is_some() {
                                self.wifi_pw_local_err = None;
                            }
                        }
                        self.wifi_caret_on = true;
                        self.host.start_caret_blink();
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                } else if vk == VK_RETURN.0 {
                    match self.wifi_expanded.clone() {
                        Some(WifiExpandedTarget::Hidden) => {
                            return self.trigger_action(
                                QsAction::SubmitWifiHidden,
                                engine,
                                cfg,
                                sys,
                                hub,
                            );
                        }
                        Some(WifiExpandedTarget::Network(ssid)) => {
                            let net = sys.wifi_networks.iter().find(|n| n.ssid == ssid);
                            let act = if net.is_some_and(|n| n.is_enterprise() && !n.is_saved) {
                                QsAction::SubmitWifiEnterprise
                            } else if net.is_some_and(crate::services::WifiNetworkInfo::needs_password) {
                                QsAction::SubmitWifiPassword
                            } else if net.is_some_and(|n| !n.is_saved) {
                                QsAction::ConnectWifiWithAuto(ssid)
                            } else {
                                QsAction::ConnectWifi(ssid)
                            };
                            return self.trigger_action(act, engine, cfg, sys, hub);
                        }
                        _ => {}
                    }
                }
                QsSideEffect::None
            }
            PopupEvent::RightUp(x, y) => {
                if self.page == QsPage::Wifi {
                    if let Some(hit) = self
                        .ui
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.rect.contains(x, y))
                        .cloned()
                    {
                        let expand_target = match hit.id {
                            QsControlId::WifiConnectedCard => Some(WifiExpandedTarget::Connected),
                            QsControlId::WifiNetworkRow(ssid) => Some(WifiExpandedTarget::Network(ssid)),
                            QsControlId::WifiSavedRow(name) => Some(WifiExpandedTarget::Saved(name)),
                            QsControlId::WifiHiddenRow => Some(WifiExpandedTarget::Hidden),
                            _ => None,
                        };
                        if let Some(t) = expand_target {
                            self.open_wifi_expand(t, sys, true);
                            self.redraw_if_visible(engine, cfg, sys);
                        }
                    }
                }
                QsSideEffect::None
            }
            PopupEvent::KeyDown(vk) if vk == VK_ESCAPE.0 => {
                if self.ui.dragging_slider_id.is_some() || self.tile_drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                self.ui.clear_pointer();
                self.active_slider = None;
                self.drag_settle_until = None;
                if self.edit_mode {
                    self.exit_edit_mode();
                    self.redraw_if_visible(engine, cfg, sys);
                    return QsSideEffect::None;
                }
                self.hide();
                QsSideEffect::None
            }
            PopupEvent::Wheel(delta) => {
                if self.page == QsPage::Main {
                    let max_s = (self.main_content_h - self.main_view_h).max(0.0);
                    let step = -(delta as f32 / 120.0) * 44.0;
                    let next = (self.main_scroll_y + step).clamp(0.0, max_s);
                    if (next - self.main_scroll_y).abs() > 0.1 {
                        self.main_scroll_y = next;
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                } else {
                    let max_s = (self.content_h - self.view_h).max(0.0);
                    let step = -(delta as f32 / 120.0) * 44.0;
                    let next = (self.scroll_y + step).clamp(0.0, max_s);
                    if (next - self.scroll_y).abs() > 0.1 {
                        self.scroll_y = next;
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                }
                QsSideEffect::None
            }
            PopupEvent::Move(x, y) => {
                self.ui.last_cursor = Some((x, y));
                if let Some(drag) = self.tile_drag.as_mut() {
                    drag.cursor_x = x;
                    drag.cursor_y = y;
                    let cx = x - drag.grab_dx + drag.tile_w * 0.5;
                    let cy = y - drag.grab_dy + drag.pill_h * 0.5;
                    drag.target_idx = compute_qs_grid_drop_index(
                        cx,
                        cy,
                        drag.grid_x,
                        drag.grid_y,
                        drag.tile_w,
                        drag.col_gap,
                        drag.row_h,
                        drag.count,
                    );
                    self.host.set_cursor(PopupCursor::SizeAll);
                    self.redraw_if_visible(engine, cfg, sys);
                    return QsSideEffect::None;
                }
                if let Some(drag_id) = self.ui.dragging_slider_id.clone() {
                    if let Some(item) = self.ui.find_by_id(&drag_id).cloned() {
                        if let Some(act) = item.action.clone() {
                            let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                            self.active_slider = Some((act.clone(), frac));
                            self.drag_settle_until = None;
                            self.render(engine, cfg, sys);
                            self.end_and_present_with_recover(engine, cfg, sys);
                            self.apply_slider_action_throttled(&act, frac, hub, false);
                        }
                    }
                    return QsSideEffect::None;
                }
                if self.ui.recompute_hover() {
                    self.redraw_if_visible(engine, cfg, sys);
                }
                let cursor = if matches!(self.ui.hovered_id, Some(QsControlId::TileDrag(_))) {
                    PopupCursor::SizeAll
                } else if matches!(self.ui.hovered_id, Some(QsControlId::WifiPwInput)) {
                    PopupCursor::IBeam
                } else if self.ui.hovered_id.is_some() || self.ui.dragging_slider_id.is_some() {
                    PopupCursor::Hand
                } else {
                    PopupCursor::Arrow
                };
                self.host.set_cursor(cursor);
                QsSideEffect::None
            }
            PopupEvent::Down(x, y) => {
                self.ui.last_cursor = Some((x, y));
                if self.edit_mode {
                    if let Some(hit) = self
                        .ui
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.rect.contains(x, y))
                        .cloned()
                    {
                        if let QsControlId::TileDrag(idx) = hit.id {
                            if let Some((gx, gy, tw, gap, rh, ph, cnt)) = self.tile_grid_meta {
                                if cnt > 1 && idx < cnt {
                                    let tx = gx + (idx % 3) as f32 * (tw + gap);
                                    let ty = gy + (idx / 3) as f32 * rh;
                                    self.tile_drag = Some(QsTileDragState {
                                        from_idx: idx,
                                        target_idx: idx,
                                        count: cnt,
                                        grid_x: gx,
                                        grid_y: gy,
                                        tile_w: tw,
                                        col_gap: gap,
                                        row_h: rh,
                                        pill_h: ph,
                                        grab_dx: (x - tx).clamp(0.0, tw),
                                        grab_dy: (y - ty).clamp(0.0, ph),
                                        cursor_x: x,
                                        cursor_y: y,
                                    });
                                    self.ui.pressed_id = None;
                                    self.ui.hovered_id = None;
                                    unsafe {
                                        SetCapture(self.host.hwnd);
                                    }
                                    self.host.set_cursor(PopupCursor::SizeAll);
                                    self.redraw_if_visible(engine, cfg, sys);
                                    return QsSideEffect::None;
                                }
                            }
                        }
                    }
                }
                if let Some(item) = self
                    .ui
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.is_slider && h.rect.contains(x, y))
                    .cloned()
                {
                    self.ui.dragging_slider_id = Some(item.id.clone());
                    self.ui.pressed_id = Some(item.id.clone());
                    self.ui.hovered_id = Some(item.id.clone());
                    unsafe {
                        SetCapture(self.host.hwnd);
                    }
                    if let Some(act) = item.action.clone() {
                        let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                        self.active_slider = Some((act.clone(), frac));
                        self.drag_settle_until = None;
                        self.render(engine, cfg, sys);
                        self.end_and_present_with_recover(engine, cfg, sys);
                        self.apply_slider_action_throttled(&act, frac, hub, true);
                    }
                } else if let Some(item) = self.ui.hit_test_actionable(x, y).cloned() {
                    self.ui.pressed_id = Some(item.id.clone());
                    self.ui.hovered_id = Some(item.id);
                    self.redraw_if_visible(engine, cfg, sys);
                }
                QsSideEffect::None
            }
            PopupEvent::Up(x, y) => {
                self.ui.last_cursor = Some((x, y));
                if let Some(drag) = self.tile_drag.take() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    let cx = x - drag.grab_dx + drag.tile_w * 0.5;
                    let cy = y - drag.grab_dy + drag.pill_h * 0.5;
                    let target_idx = compute_qs_grid_drop_index(
                        cx,
                        cy,
                        drag.grid_x,
                        drag.grid_y,
                        drag.tile_w,
                        drag.col_gap,
                        drag.row_h,
                        drag.count,
                    );
                    self.host.set_cursor(PopupCursor::Arrow);
                    if target_idx != drag.from_idx {
                        return QsSideEffect::TileOp(QsTileOp::Reorder(drag.from_idx, target_idx));
                    }
                    self.ui.recompute_hover();
                    self.redraw_if_visible(engine, cfg, sys);
                    return QsSideEffect::None;
                }
                if let Some(drag_id) = self.ui.dragging_slider_id.take() {
                    self.ui.pressed_id = None;
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    if let Some(item) = self.ui.find_by_id(&drag_id).cloned() {
                        if let Some(act) = item.action.clone() {
                            let frac = ((x - item.rect.x) / item.rect.w.max(1.0)).clamp(0.0, 1.0);
                            self.active_slider = Some((act.clone(), frac));
                            self.drag_settle_until =
                                Some(Instant::now() + std::time::Duration::from_millis(350));
                            self.ui.recompute_hover();
                            self.render(engine, cfg, sys);
                            self.end_and_present_with_recover(engine, cfg, sys);
                            self.apply_slider_action_throttled(&act, frac, hub, true);
                        }
                    } else {
                        self.ui.recompute_hover();
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                    return QsSideEffect::None;
                }
                let pressed = self.ui.pressed_id.take();
                let released = self.ui.hit_test_actionable(x, y).cloned();
                self.ui.recompute_hover();
                if let (Some(pid), Some(item)) = (pressed, released) {
                    if pid == item.id {
                        if let Some(act) = item.action {
                            return self.trigger_action(act, engine, cfg, sys, hub);
                        }
                    }
                }
                self.redraw_if_visible(engine, cfg, sys);
                QsSideEffect::None
            }
            _ => QsSideEffect::None,
        }
    }

    pub(super) fn apply_slider_action_throttled(
        &mut self,
        act: &QsAction,
        frac: f32,
        hub: &ServiceHub,
        force: bool,
    ) {
        let now = Instant::now();
        let min_interval_ms = match act {
            QsAction::SetBrightness(_) => 70u64,
            QsAction::MediaSeek(_) => 120u64,
            _ => 25u64,
        };
        if !force {
            if now.duration_since(self.last_slider_send).as_millis() < min_interval_ms as u128 {
                return;
            }
            if (frac - self.last_sent_val).abs() < 0.008 {
                return;
            }
        }
        self.last_slider_send = now;
        self.last_sent_val = frac;
        match act {
            QsAction::SetMasterVol => hub.send(ServiceCmd::SetMasterVolume(frac)),
            QsAction::SetInputVol => hub.send(ServiceCmd::SetInputVolume(frac)),
            QsAction::SetAppVol(id) => hub.send(ServiceCmd::SetAppVolume(id.clone(), frac)),
            QsAction::SetSavedAppVol(key) => {
                hub.send(ServiceCmd::SetSavedAppVolume(key.clone(), frac));
            }
            QsAction::SetBrightness(id) => {
                hub.send(ServiceCmd::SetBrightness(
                    id.clone(),
                    (frac * 100.0).round() as u32,
                ));
            }
            QsAction::MediaSeek(dur_ms) => {
                let target_ms = ((frac.clamp(0.0, 1.0) * (*dur_ms as f32)).round() as u64).min(*dur_ms);
                hub.send(ServiceCmd::MediaSeek(target_ms));
            }
            _ => {}
        }
    }

    pub(super) fn trigger_action(
        &mut self,
        act: QsAction,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        hub: &ServiceHub,
    ) -> QsSideEffect {
        match act {
            QsAction::OpenFluentSettings => {
                self.host.hide();
                return QsSideEffect::OpenFluentSettings;
            }
            QsAction::OpenWinSettings => {
                self.host.hide();
                shell_open("ms-settings:", None);
            }
            QsAction::OpenWinUri(uri) => {
                self.host.hide();
                shell_open(uri, None);
            }
            QsAction::BackMain => {
                self.page = QsPage::Main;
                self.scroll_y = 0.0;
                self.content_h = 0.0;
                self.ui.pressed_id = None;
                self.saved_audio_expanded = false;
                self.saved_audio_spring.snap(0.0);
                self.close_wifi_pw_prompt();
                self.page_slide_dir = -1.0;
                self.page_anim_start = if cfg.animations_enabled {
                    Some(Instant::now())
                } else {
                    None
                };
                self.redraw_if_visible(engine, cfg, sys);
                if let Some(key) = self.return_focus.take() { crate::accessibility::focus_control(self.host.hwnd, &key); }
                if self.page_anim_start.is_some() && !self.host.is_vsync_driven() {
                    self.host.ensure_anim_timer();
                }
            }
            QsAction::OpenPage(p) => {
                self.return_focus = crate::accessibility::focused_key(self.host.hwnd);
                self.page = p;
                self.scroll_y = 0.0;
                self.content_h = 0.0;
                self.ui.pressed_id = None;
                self.close_wifi_pw_prompt();
                self.page_slide_dir = 1.0;
                self.page_anim_start = if cfg.animations_enabled {
                    Some(Instant::now())
                } else {
                    None
                };
                match p {
                    QsPage::Bluetooth => {
                        if sys.bt_enabled {
                            hub.send(ServiceCmd::ScanBluetooth);
                        } else {
                            hub.send(ServiceCmd::RefreshBluetooth);
                        }
                    }
                    QsPage::Audio => {
                        self.saved_audio_expanded = false;
                        self.saved_audio_spring.snap(0.0);
                        hub.send(ServiceCmd::RefreshAudio);
                    }
                    QsPage::Wifi => {
                        if sys.wifi_enabled {
                            hub.send(ServiceCmd::ScanWifi);
                        } else {
                            hub.send(ServiceCmd::RefreshWifi);
                        }
                    }
                    QsPage::Projection => {
                        self.proj_topology = query_display_topology();
                    }
                    QsPage::Peripherals => {
                        hub.send(ServiceCmd::RefreshPeripherals);
                    }
                    QsPage::Accessibility | QsPage::Main => {}
                }
                self.redraw_if_visible(engine, cfg, sys);
                if self.return_focus.is_some() { crate::accessibility::focus_control(self.host.hwnd, "SubBack"); }
                if self.needs_continuous_anim(cfg, sys) && !self.host.is_vsync_driven() {
                    self.host.ensure_anim_timer();
                }
            }
            QsAction::SetProjection(topo) => {
                let _ = set_display_topology(topo);
                self.proj_topology = query_display_topology().or(Some(topo));
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::LaunchA11y(exe) => {
                self.host.hide();
                shell_open(exe, None);
            }
            QsAction::SetWifiTab(tab) => {
                if self.wifi_tab != tab {
                    self.wifi_tab = tab;
                    self.scroll_y = 0.0;
                    self.close_wifi_pw_prompt();
                    self.redraw_if_visible(engine, cfg, sys);
                }
            }
            QsAction::SetAudioTab(tab) => {
                if self.audio_tab != tab {
                    self.audio_tab = tab;
                    self.scroll_y = 0.0;
                    self.redraw_if_visible(engine, cfg, sys);
                }
            }
            QsAction::ToggleBtRadio => hub.send(ServiceCmd::ToggleBluetoothRadio(!sys.bt_enabled)),
            QsAction::ToggleBtDevice(addr, conn) => {
                hub.send(ServiceCmd::ToggleBluetoothAudioDevice(addr, conn))
            }
            QsAction::RefreshBt => hub.send(ServiceCmd::ScanBluetooth),
            QsAction::RefreshAudio => hub.send(ServiceCmd::RefreshAudio),
            QsAction::RefreshPeripherals => {
                if !sys.peripherals_scanning {
                    hub.send(ServiceCmd::RefreshPeripherals);
                }
            }
            QsAction::OpenWinBtSettings => {
                self.host.hide();
                shell_open("ms-settings:bluetooth", None);
            }
            QsAction::ToggleWifiRadio => hub.send(ServiceCmd::ToggleWifiRadio(!sys.wifi_enabled)),
            QsAction::ScanWifi => {
                if !sys.wifi_scanning {
                    hub.send(ServiceCmd::ScanWifi);
                }
            }
            QsAction::ToggleWifiExpand(target) => {
                let from_keyboard = crate::accessibility::focused_key(self.host.hwnd).is_some();
                self.open_wifi_expand(target, sys, true);
                self.redraw_if_visible(engine, cfg, sys);
                if from_keyboard {
                    if let Some(key) = self.wifi_active_input_key() {
                        crate::accessibility::focus_control(self.host.hwnd, key);
                    }
                }
            }
            QsAction::OpenWifiPortal => {
                self.host.hide();
                shell_open("http://www.msftconnecttest.com/redirect", None);
            }
            QsAction::ConnectWifi(ssid) => {
                self.close_wifi_pw_prompt();
                hub.send(ServiceCmd::ConnectWifi(ssid));
            }
            QsAction::ConnectWifiWithAuto(ssid) => {
                let auto = self.wifi_pw_auto_connect;
                self.close_wifi_pw_prompt();
                hub.send(ServiceCmd::ConnectWifiWithOptions {
                    ssid,
                    auto_connect: auto,
                });
            }
            QsAction::SetWifiAutoConnect {
                profile_name,
                auto_connect,
            } => {
                hub.send(ServiceCmd::SetWifiAutoConnect {
                    profile_name,
                    auto_connect,
                });
            }
            QsAction::ForgetWifi(profile_name) => {
                self.close_wifi_pw_prompt();
                hub.send(ServiceCmd::ForgetWifi(profile_name));
            }
            QsAction::FocusWifiInput(field) => {
                self.wifi_input_focus = field;
                self.wifi_caret_on = true;
                self.host.start_caret_blink();
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::ToggleWifiPwReveal => {
                self.wifi_pw_reveal = !self.wifi_pw_reveal;
                self.wifi_caret_on = true;
                self.host.start_caret_blink();
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::ToggleWifiPwAutoConnect => {
                self.wifi_pw_auto_connect = !self.wifi_pw_auto_connect;
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::SubmitWifiPassword => {
                if let Some(WifiExpandedTarget::Network(ssid)) = self.wifi_expanded.clone() {
                    let net = sys.wifi_networks.iter().find(|n| n.ssid == ssid);
                    let auth = net.map(|n| n.auth_algo).unwrap_or(7);
                    let cipher = net.map(|n| n.cipher_algo).unwrap_or(4);
                    if !validate_wifi_passphrase(auth, cipher, &self.wifi_pw_text) {
                        self.wifi_pw_local_err = Some(wifi_error_text(
                            &WifiConnectError::InvalidPasswordLength,
                            Lang::resolve(cfg.language),
                        ));
                        self.redraw_if_visible(engine, cfg, sys);
                    } else {
                        self.wifi_pw_local_err = None;
                        hub.send(ServiceCmd::ConnectWifiWithPassword {
                            ssid,
                            password: self.wifi_pw_text.clone(),
                            auto_connect: self.wifi_pw_auto_connect,
                        });
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                }
            }
            QsAction::SubmitWifiEnterprise => {
                if let Some(WifiExpandedTarget::Network(ssid)) = self.wifi_expanded.clone() {
                    if self.wifi_user_text.trim().is_empty() || self.wifi_pw_text.is_empty() {
                        self.wifi_pw_local_err = Some(wifi_error_text(
                            &WifiConnectError::CredentialsRequired,
                            Lang::resolve(cfg.language),
                        ));
                        self.redraw_if_visible(engine, cfg, sys);
                    } else {
                        let auth_algo = sys
                            .wifi_networks
                            .iter()
                            .find(|n| n.ssid == ssid)
                            .map(|n| n.auth_algo)
                            .unwrap_or(6);
                        self.wifi_pw_local_err = None;
                        hub.send(ServiceCmd::ConnectWifiEnterprise {
                            ssid,
                            auth_algo,
                            username: self.wifi_user_text.trim().to_string(),
                            password: self.wifi_pw_text.clone(),
                            auto_connect: self.wifi_pw_auto_connect,
                        });
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                }
            }
            QsAction::SetWifiHiddenSec(sec) => {
                self.wifi_hidden_sec = sec;
                self.wifi_pw_local_err = None;
                if sec == WifiHiddenSecurity::Open {
                    self.wifi_input_focus = WifiInputField::HiddenSsid;
                }
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::SubmitWifiHidden => {
                let ssid = self.wifi_hidden_ssid.trim().to_string();
                if ssid.is_empty() || ssid.len() > 32 {
                    self.wifi_pw_local_err = Some(wifi_error_text(
                        &WifiConnectError::InvalidSsid,
                        Lang::resolve(cfg.language),
                    ));
                    self.redraw_if_visible(engine, cfg, sys);
                } else {
                    let (auth, pass_opt) = match self.wifi_hidden_sec {
                        WifiHiddenSecurity::Open => (1, None),
                        WifiHiddenSecurity::Wpa2Psk => (7, Some(self.wifi_pw_text.clone())),
                        WifiHiddenSecurity::Wpa3Sae => (9, Some(self.wifi_pw_text.clone())),
                    };
                    if let Some(p) = pass_opt.as_deref() {
                        if !validate_wifi_passphrase(auth, 4, p) {
                            self.wifi_pw_local_err = Some(wifi_error_text(
                                &WifiConnectError::InvalidPasswordLength,
                                Lang::resolve(cfg.language),
                            ));
                            self.redraw_if_visible(engine, cfg, sys);
                            return QsSideEffect::None;
                        }
                    }
                    self.wifi_pw_local_err = None;
                    hub.send(ServiceCmd::ConnectHiddenWifi {
                        ssid,
                        security: self.wifi_hidden_sec,
                        password: pass_opt,
                        auto_connect: self.wifi_pw_auto_connect,
                    });
                    self.redraw_if_visible(engine, cfg, sys);
                }
            }
            QsAction::CancelWifiPassword => {
                self.close_wifi_pw_prompt();
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::DisconnectWifi => hub.send(ServiceCmd::DisconnectWifi),
            QsAction::CyclePowerMode => hub.send(ServiceCmd::CyclePowerMode),
            QsAction::OpenNightLight => {
                self.host.hide();
                if !try_shell_open("ms-settings:nightlight", None) {
                    let _ = try_shell_open("ms-settings:display", None);
                }
            }
            QsAction::ToggleDnd => return QsSideEffect::ToggleDnd,
            QsAction::RunScreenshot => {
                self.host.hide();
                shell_open("ms-screenclip:", None);
            }
            QsAction::LockScreen => {
                self.host.hide();
                unsafe {
                    let _ = LockWorkStation();
                }
            }
            QsAction::ToggleMute => hub.send(ServiceCmd::ToggleMute),
            QsAction::ToggleInputMute => hub.send(ServiceCmd::ToggleInputMute),
            QsAction::SetDefaultAudio(id, inp) => hub.send(ServiceCmd::SetDefaultAudio(id, inp)),
            QsAction::ToggleAppMute(id) => hub.send(ServiceCmd::ToggleAppMute(id)),
            QsAction::ToggleSavedAppAudio => {
                self.saved_audio_expanded = !self.saved_audio_expanded;
                let target = if self.saved_audio_expanded { 1.0 } else { 0.0 };
                if cfg.animations_enabled {
                    self.saved_audio_spring.set_target(target);
                } else {
                    self.saved_audio_spring.snap(target);
                }
                self.redraw_if_visible(engine, cfg, sys);
                if self.needs_continuous_anim(cfg, sys) && !self.host.is_vsync_driven() {
                    self.host.ensure_anim_timer();
                }
                return QsSideEffect::None;
            }
            QsAction::ToggleSavedAppMute(key) => hub.send(ServiceCmd::ToggleSavedAppMute(key)),
            QsAction::RemoveSavedAppAudio(key) => hub.send(ServiceCmd::RemoveSavedAppAudio(key)),
            QsAction::MediaActivateSource => {
                let side_effect = QsSideEffect::ActivateMediaSource {
                    aumid: sys.media.source_aumid.clone(),
                    app_name: sys.media.source_name.clone(),
                    title: sys.media.title.clone(),
                    artist: sys.media.artist.clone(),
                };
                self.hide();
                return side_effect;
            }
            QsAction::MediaPrev => hub.send(ServiceCmd::MediaPrev),
            QsAction::MediaPlayPause => hub.send(ServiceCmd::MediaPlayPause),
            QsAction::MediaNext => hub.send(ServiceCmd::MediaNext),
            QsAction::MediaCycleSession(delta) => {
                if matches!(self.active_slider, Some((QsAction::MediaSeek(_), _))) {
                    self.active_slider = None;
                }
                hub.send(ServiceCmd::MediaCycleSession(delta));
            }
            QsAction::ToggleEditMode => {
                if self.edit_mode {
                    self.exit_edit_mode();
                } else {
                    self.edit_mode = true;
                    self.add_picker_open = false;
                    self.main_scroll_y = 0.0;
                }
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::ToggleAddPicker => {
                self.add_picker_open = !self.add_picker_open;
                self.redraw_if_visible(engine, cfg, sys);
            }
            QsAction::RemoveTile(kind) => {
                return QsSideEffect::TileOp(QsTileOp::Remove(kind));
            }
            QsAction::AddTile(kind) => {
                return QsSideEffect::TileOp(QsTileOp::Add(kind));
            }
            QsAction::ResetDefaultTiles => {
                return QsSideEffect::TileOp(QsTileOp::Reset);
            }
            QsAction::SetMasterVol
            | QsAction::SetInputVol
            | QsAction::SetAppVol(_)
            | QsAction::SetSavedAppVol(_)
            | QsAction::SetBrightness(_)
            | QsAction::MediaSeek(_) => {}
        }
        self.redraw_if_visible(engine, cfg, sys);
        QsSideEffect::None
    }
}
