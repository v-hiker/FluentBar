use super::*;
use crate::accessibility::{self, Action, Control, Request, Role};

impl QuickSettingsFlyout {
    pub(super) fn publish_controls(&self, cfg: &Config, sys: &SystemState) {
        let lang = Lang::resolve(cfg.language);
        let s = strings(lang);
        let tr = |zh, en| if lang == Lang::ZhCn { zh } else { en };
        let mut controls = Vec::with_capacity(self.ui.hits.len());
        for hit in &self.ui.hits {
            use QsControlId::*;
            let mut role = Role::Button;
            let mut enabled = hit.action.is_some();
            let name: String = match &hit.id {
                MediaPrev => tr("上一首", "Previous track").into(),
                MediaNext => tr("下一首", "Next track").into(),
                MediaPlayPause => if sys.media.playing {
                    tr("暂停", "Pause")
                } else {
                    tr("播放", "Play")
                }
                .into(),
                MediaActivateSource => {
                    let src = sys.media.source_name.trim();
                    if src.is_empty() {
                        tr("跳转到播放应用", "Open media source").into()
                    } else {
                        format!("{} {src}", tr("切换到", "Switch to"))
                    }
                }
                MediaPrevSession => tr("上一个媒体源", "Previous media session").into(),
                MediaNextSession => tr("下一个媒体源", "Next media session").into(),
                MediaSeekSlider => {
                    let fallback = sys
                        .media
                        .timeline
                        .as_ref()
                        .filter(|t| t.duration_ms > 0)
                        .map(|t| t.position_ms(Instant::now()) as f32 / t.duration_ms as f32)
                        .unwrap_or(0.0);
                    role = self.percent_role(hit, fallback);
                    tr("播放进度", "Playback position").into()
                }
                TileMain(k) | TileChevron(k) | TileRemove(k) | AddCatalogTile(k) => {
                    let (_, label, active, _, _) = Self::tile_meta(*k, s, cfg, sys);
                    let base = match k {
                        QuickTileKind::Wifi => s.wifi,
                        QuickTileKind::Bluetooth => s.bluetooth,
                        _ => label.as_ref(),
                    };
                    match hit.id {
                        TileMain(_) => {
                            match k {
                                QuickTileKind::Wifi => {
                                    enabled &= sys.wifi_available && !sys.wifi_toggling;
                                    role = Role::Toggle(active);
                                }
                                QuickTileKind::Bluetooth => {
                                    enabled &= sys.bt_available && !sys.bt_toggling;
                                    role = Role::Toggle(active);
                                }
                                QuickTileKind::Dnd => role = Role::Toggle(active),
                                _ => {}
                            }
                            if base == label {
                                base.into()
                            } else {
                                format!("{base} · {label}")
                            }
                        }
                        TileChevron(_) => format!("{base} · {}", tr("详细信息", "Details")),
                        TileRemove(_) => format!("{} {base}", tr("移除", "Remove")),
                        _ => format!("{} {base}", tr("添加", "Add")),
                    }
                }
                TileDrag(i) => {
                    let Some(kind) = cfg.quick_tiles.get(*i) else {
                        continue;
                    };
                    enabled = true;
                    role = Role::Slider {
                        value: (*i + 1) as f64,
                        min: 1.0,
                        max: cfg.quick_tiles.len() as f64,
                        step: 1.0,
                    };
                    format!(
                        "{} · {}",
                        Self::tile_meta(*kind, s, cfg, sys).1,
                        tr("顺序", "Position")
                    )
                }
                BrightnessSlider(id) => {
                    let Some(d) = sys.displays.iter().find(|d| &d.id == id) else {
                        continue;
                    };
                    enabled &= d.supported;
                    role = self.percent_role(hit, d.current as f32 / 100.0);
                    format!("{} · {}", d.label, tr("亮度", "Brightness"))
                }
                MasterMute | AudioSubMasterMute => {
                    enabled &= sys.audio_available;
                    role = Role::Toggle(sys.master_muted);
                    tr("主音量静音", "Mute master volume").into()
                }
                MasterVolSlider | AudioSubMasterVolSlider => {
                    enabled &= sys.audio_available;
                    role = self.percent_role(hit, sys.master_volume);
                    s.audio_master_volume.into()
                }
                AppVolSlider(id) | AppMute(id) => {
                    let Some(a) = sys.app_sessions.iter().find(|a| &a.id == id) else {
                        continue;
                    };
                    let label = if hit.is_slider {
                        role = self.percent_role(hit, a.volume);
                        tr("音量", "Volume")
                    } else {
                        role = Role::Toggle(a.muted);
                        tr("静音", "Mute")
                    };
                    format!("{} · {label}", a.name)
                }
                SavedAppAudioToggle => {
                    role = Role::Toggle(self.saved_audio_expanded);
                    tr("已调整应用（未占用）", "Adjusted apps (inactive)").into()
                }
                SavedAppVolSlider(key) | SavedAppMute(key) => {
                    let Some(a) = sys.saved_app_audio.iter().find(|a| &a.app_key == key) else {
                        continue;
                    };
                    let label = if hit.is_slider {
                        role = self.percent_role(hit, a.volume);
                        tr("预设音量", "Preset volume")
                    } else {
                        role = Role::Toggle(a.muted);
                        tr("静音", "Mute")
                    };
                    format!("{} · {label}", a.name)
                }
                SavedAppRemove(key) => {
                    let Some(a) = sys.saved_app_audio.iter().find(|a| &a.app_key == key) else {
                        continue;
                    };
                    format!("{} {}", tr("移除", "Remove"), a.name)
                }
                AudioOutput(id) | AudioInput(id) => {
                    let Some(d) = sys
                        .audio_outputs
                        .iter()
                        .chain(&sys.audio_inputs)
                        .find(|d| &d.id == id)
                    else {
                        continue;
                    };
                    role = Role::Toggle(d.is_default);
                    d.name.clone()
                }
                InputMute => {
                    enabled &= sys.input_available;
                    role = Role::Toggle(sys.input_muted);
                    tr("麦克风静音", "Mute microphone").into()
                }
                InputVolSlider => {
                    enabled &= sys.input_available;
                    role = self.percent_role(hit, sys.input_volume);
                    tr("麦克风音量", "Microphone volume").into()
                }
                BtRadioToggle => {
                    role = Role::Toggle(sys.bt_enabled);
                    enabled &= sys.bt_available && !sys.bt_toggling;
                    s.bluetooth.into()
                }
                WifiRadioToggle => {
                    role = Role::Toggle(sys.wifi_enabled);
                    enabled &= sys.wifi_available && !sys.wifi_toggling;
                    s.wifi.into()
                }
                BtDeviceRow(id) | BtDeviceAction(id) | BtDeviceDrop(id) => {
                    let Some(d) = sys.bt_devices.iter().find(|d| d.address == *id) else {
                        continue;
                    };
                    if !enabled {
                        continue;
                    }
                    let verb = if matches!(hit.action, Some(QsAction::ToggleBtDevice(_, false))) {
                        s.disconnect
                    } else {
                        s.connect
                    };
                    format!("{verb} {}", d.name)
                }
                WifiConnectedCard | WifiInfo | WifiDisconnect => {
                    if !enabled {
                        continue;
                    }
                    format!(
                        "{} {}",
                        if matches!(hit.id, WifiDisconnect) {
                            s.disconnect
                        } else {
                            tr("网络详情", "Network details")
                        },
                        sys.wifi_ssid
                    )
                }
                WifiPortalLogin => tr("打开浏览器登录网络", "Open browser to sign in").into(),
                WifiConnectedAutoConnect => {
                    let auto = sys
                        .wifi_networks
                        .iter()
                        .find(|n| n.connected)
                        .map(|n| n.auto_connect)
                        .unwrap_or(true);
                    role = Role::Toggle(auto);
                    tr("自动连接", "Connect automatically").into()
                }
                WifiConnectedForget => format!("{} {}", tr("忘记", "Forget"), sys.wifi_ssid),
                WifiNetworkRow(ssid) | WifiSavedRow(ssid) => {
                    if !enabled {
                        continue;
                    }
                    format!("{} {ssid}", tr("展开选项", "Options for"))
                }
                WifiConnect(ssid) | WifiSavedConnect(ssid) => {
                    if !enabled {
                        continue;
                    }
                    format!("{} {ssid}", s.connect)
                }
                WifiNetAutoConnect(ssid) | WifiSavedAutoConnect(ssid) => {
                    let auto = sys
                        .wifi_networks
                        .iter()
                        .find(|n| &n.ssid == ssid)
                        .map(|n| n.auto_connect)
                        .or_else(|| {
                            sys.wifi_saved_profiles
                                .iter()
                                .find(|p| &p.name == ssid)
                                .map(|p| p.auto_connect)
                        })
                        .unwrap_or(true);
                    role = Role::Toggle(auto);
                    format!("{} · {ssid}", tr("自动连接", "Connect automatically"))
                }
                WifiNetForget(ssid) | WifiSavedForget(ssid) => {
                    format!("{} {ssid}", tr("忘记", "Forget"))
                }
                WifiPwInput | WifiHiddenPassInput => {
                    enabled = true;
                    role = Role::Password;
                    tr("网络密码", "Network password").into()
                }
                WifiEntUserInput => {
                    enabled = true;
                    role = Role::Text(self.wifi_user_text.clone());
                    tr("用户名", "Username").into()
                }
                WifiEntSettings => tr("网络设置", "Network settings").into(),
                WifiHiddenRow => tr("隐藏的网络", "Hidden network").into(),
                WifiHiddenSsidInput => {
                    enabled = true;
                    role = Role::Text(self.wifi_hidden_ssid.clone());
                    tr("网络名称 SSID", "Network name SSID").into()
                }
                WifiHiddenSec(i) => {
                    let sec = match i {
                        0 => WifiHiddenSecurity::Wpa2Psk,
                        1 => WifiHiddenSecurity::Wpa3Sae,
                        _ => WifiHiddenSecurity::Open,
                    };
                    role = Role::Toggle(self.wifi_hidden_sec == sec);
                    match i {
                        0 => "WPA2/WPA3",
                        1 => "WPA3",
                        _ => tr("开放", "Open"),
                    }
                    .into()
                }
                WifiPwReveal => {
                    role = Role::Toggle(self.wifi_pw_reveal);
                    tr("显示密码", "Show password").into()
                }
                WifiPwAutoConnect => {
                    role = Role::Toggle(self.wifi_pw_auto_connect);
                    tr("自动连接", "Connect automatically").into()
                }
                WifiPwSubmit | WifiHiddenSubmit => s.connect.into(),
                WifiPwCancel | WifiHiddenCancel => s.cancel_btn.into(),
                AudioSubChevron => s.audio_outputs_title.into(),
                AddTileBtn => s.qs_add_tile.into(),
                FooterFluentSettings => s.open_fluent_settings.into(),
                FooterPeripherals => tr("外设与电量", "Devices & Battery").into(),
                FooterResetTiles => s.qs_reset_tiles.into(),
                FooterDoneEdit => s.qs_done.into(),
                FooterEditMode => tr("编辑快捷设置", "Edit quick settings").into(),
                FooterWinSettings => tr("Windows 设置", "Windows Settings").into(),
                SubBack => tr("返回", "Back").into(),
                WifiTab(i) => {
                    let tab = if *i == 0 { WifiSubTab::Available } else { WifiSubTab::Known };
                    role = Role::Toggle(self.wifi_tab == tab);
                    match i {
                        0 => tr("可用网络", "Available").into(),
                        _ => tr("已知网络", "Known").into(),
                    }
                }
                AudioTab(i) => {
                    let tab = match i {
                        0 => AudioSubTab::Output,
                        1 => AudioSubTab::Input,
                        _ => AudioSubTab::Apps,
                    };
                    role = Role::Toggle(self.audio_tab == tab);
                    match i {
                        0 => tr("输出", "Output").into(),
                        1 => tr("输入", "Input").into(),
                        _ => tr("应用混音", "Apps").into(),
                    }
                }
                BtRefresh | AudioRefresh | PeripheralsRefresh => s.refresh.into(),
                WifiScan => s.wifi_scan.into(),
                WifiMoreSettings => s.open_wifi_settings.into(),
                AudioMoreSettings => s.audio_more_settings.into(),
                BtMoreSettings | PeripheralsMoreSettings => s.open_bt_settings.into(),
                A11yMoreSettings => s.a11y_more.into(),
                ProjMoreSettings => s.proj_more_display.into(),
                ProjOption(i) => {
                    if let Some(QsAction::SetProjection(t)) = hit.action {
                        role = Role::Toggle(self.proj_topology == Some(t));
                    }
                    [
                        s.proj_internal,
                        s.proj_clone,
                        s.proj_extend,
                        s.proj_external,
                    ][*i as usize]
                        .into()
                }
                A11yItem(i) => [
                    s.a11y_magnifier,
                    s.a11y_osk,
                    s.a11y_narrator,
                    s.a11y_live_captions,
                ][*i as usize]
                    .into(),
            };
            let key = match &hit.id {
                TileDrag(i) => format!("tile-position-{:?}", cfg.quick_tiles[*i]),
                id => format!("{id:?}"),
            };
            controls.push(Control {
                key,
                name,
                rect: hit.rect,
                role,
                enabled,
            });
        }
        accessibility::publish_if_changed(
            self.host.hwnd,
            s.quick_settings_title,
            self.host.scale,
            controls,
        );
    }

    fn percent_role(&self, hit: &HitItem, fallback: f32) -> Role {
        let value = hit
            .action
            .as_ref()
            .map(|a| {
                Self::resolve_slider_frac(
                    &self.active_slider,
                    &self.ui.dragging_slider_id,
                    self.drag_settle_until,
                    a,
                    fallback,
                )
            })
            .unwrap_or(fallback);
        Role::Slider {
            value: (value * 100.0).round() as f64,
            min: 0.0,
            max: 100.0,
            step: 1.0,
        }
    }

    pub(super) fn handle_access(
        &mut self,
        r: Request,
        engine: &RenderEngine,
        cfg: &Config,
        sys: &SystemState,
        hub: &ServiceHub,
    ) -> QsSideEffect {
        if !self.host.visible {
            return QsSideEffect::None;
        }
        if let Action::Focus = r.action {
            self.redraw_if_visible(engine, cfg, sys);
            return QsSideEffect::None;
        }
        let hit = self
            .ui
            .hits
            .iter()
            .find(|h| match h.id {
                QsControlId::TileDrag(i) => cfg
                    .quick_tiles
                    .get(i)
                    .is_some_and(|k| format!("tile-position-{k:?}") == r.key),
                _ => format!("{:?}", h.id) == r.key,
            })
            .cloned();
        if let Some(h) = hit {
            if let (QsControlId::TileDrag(i), Action::SetValue(v)) = (&h.id, &r.action) {
                return QsSideEffect::TileOp(QsTileOp::Reorder(
                    *i,
                    (v.round() as usize).saturating_sub(1),
                ));
            }
            if let Some(act) = h.action {
                match r.action {
                    Action::Invoke if !h.is_slider => {
                        return self.trigger_action(act, engine, cfg, sys, hub)
                    }
                    Action::SetValue(value) if h.is_slider => {
                        let frac = (value as f32 / 100.0).clamp(0.0, 1.0);
                        self.apply_slider_action_throttled(&act, frac, hub, true);
                        self.active_slider = Some((act, frac));
                        self.drag_settle_until =
                            Some(Instant::now() + std::time::Duration::from_millis(500));
                        self.redraw_if_visible(engine, cfg, sys);
                    }
                    _ => {}
                }
            }
        }
        QsSideEffect::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::{Interface, VARIANT};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Accessibility::{
        AccessibleObjectFromWindow, IAccessible, ROLE_SYSTEM_CHECKBUTTON, ROLE_SYSTEM_SLIDER,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, IsWindowVisible, PeekMessageW, MSG, OBJID_CLIENT, PM_REMOVE,
        STATE_SYSTEM_CHECKED,
    };

    thread_local! { static ACTIONS: std::cell::RefCell<Vec<Request>> = const { std::cell::RefCell::new(Vec::new()) }; }

    #[test]
    fn real_quick_settings_window_exposes_rendered_toggles_and_slider_value() {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        }
        {
            use crate::config::LanguagePref;
            let engine = RenderEngine::new().unwrap();
            unsafe fn callback(_: usize, event: PopupEvent) {
                if let PopupEvent::Access(request) = event {
                    ACTIONS.with(|requests| requests.borrow_mut().push(request));
                }
            }
            let mut qs = QuickSettingsFlyout::new(&engine, 0, callback).unwrap();
            let cfg = Config {
                language: LanguagePref::EnUs,
                quick_tiles: vec![QuickTileKind::Wifi],
                ..Default::default()
            };
            let sys = SystemState {
                wifi_available: true,
                wifi_enabled: true,
                master_volume: 0.43,
                audio_available: true,
                ..Default::default()
            };
            qs.render(&engine, &cfg, &sys);
            let hwnd = qs.host.hwnd;
            assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
            unsafe {
                let mut obj = std::ptr::null_mut();
                AccessibleObjectFromWindow(
                    hwnd,
                    OBJID_CLIENT.0 as u32,
                    &IAccessible::IID,
                    &mut obj,
                )
                .unwrap();
                let acc = IAccessible::from_raw(obj);
                let mut found = (false, false);
                for i in 1..=acc.accChildCount().unwrap() {
                    let id = VARIANT::from(i);
                    let role = i32::try_from(&acc.get_accRole(&id).unwrap()).unwrap() as u32;
                    let name = acc.get_accName(&id).unwrap().to_string();
                    assert!(!name.trim().is_empty());
                    let s = strings(Lang::EnUs);
                    if name == s.wifi && role == ROLE_SYSTEM_CHECKBUTTON {
                        assert_ne!(
                            i32::try_from(&acc.get_accState(&id).unwrap()).unwrap() as u32
                                & STATE_SYSTEM_CHECKED,
                            0
                        );
                        acc.accDoDefaultAction(&id).unwrap();
                        found.0 = true;
                    }
                    if name == s.audio_master_volume && role == ROLE_SYSTEM_SLIDER {
                        assert_eq!(acc.get_accValue(&id).unwrap().to_string(), "43");
                        acc.put_accValue(&id, &"55".into()).unwrap();
                        found.1 = true;
                    }
                }
                assert_eq!(found, (true, true));
                let mut msg = MSG::default();
                while PeekMessageW(
                    &mut msg,
                    hwnd,
                    accessibility::WM_ACCESS_ACTION,
                    accessibility::WM_ACCESS_ACTION,
                    PM_REMOVE,
                )
                .as_bool()
                {
                    DispatchMessageW(&msg);
                }
                let requests = ACTIONS.with(|r| r.take());
                assert!(requests
                    .iter()
                    .any(|r| r.key == "TileMain(Wifi)" && r.action == Action::Invoke));
                assert!(requests
                    .iter()
                    .any(|r| r.key == "MasterVolSlider" && r.action == Action::SetValue(55.)));
            }
        }
        unsafe {
            CoUninitialize();
        }
    }

    #[test]
    fn audio_subpage_collapses_saved_app_audio_by_default_and_exposes_controls_when_expanded() {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        }
        {
            use crate::config::LanguagePref;
            use crate::services::SavedAppAudio;

            let engine = RenderEngine::new().unwrap();
            unsafe fn callback(_: usize, _event: PopupEvent) {}
            let mut qs = QuickSettingsFlyout::new(&engine, 0, callback).unwrap();
            qs.page = QsPage::Audio;
            qs.audio_tab = AudioSubTab::Apps;
            let cfg = Config {
                language: LanguagePref::ZhCn,
                ..Default::default()
            };
            let sys = SystemState {
                audio_available: true,
                saved_app_audio: vec![SavedAppAudio {
                    app_key: r"c:\apps\player.exe".to_string(),
                    name: "Player".to_string(),
                    exe_path: r"C:\Apps\Player.exe".to_string(),
                    volume: 0.35,
                    muted: false,
                    pending_apply: true,
                    updated_at: 100,
                }],
                ..Default::default()
            };

            assert!(!qs.saved_audio_expanded);
            qs.render(&engine, &cfg, &sys);
            assert!(qs
                .ui
                .hits
                .iter()
                .any(|h| matches!(h.id, QsControlId::SavedAppAudioToggle)));
            assert!(!qs
                .ui
                .hits
                .iter()
                .any(|h| matches!(h.id, QsControlId::SavedAppVolSlider(_))));

            qs.saved_audio_expanded = true;
            qs.saved_audio_spring.snap(1.0);
            qs.render(&engine, &cfg, &sys);
            assert!(qs
                .ui
                .hits
                .iter()
                .any(|h| matches!(h.id, QsControlId::SavedAppVolSlider(_))));
            assert!(qs
                .ui
                .hits
                .iter()
                .any(|h| matches!(h.id, QsControlId::SavedAppMute(_))));
            assert!(qs
                .ui
                .hits
                .iter()
                .any(|h| matches!(h.id, QsControlId::AudioTab(0))));
            assert!(qs
                .ui
                .hits
                .iter()
                .any(|h| matches!(h.id, QsControlId::SavedAppRemove(_))));
        }
        unsafe {
            CoUninitialize();
        }
    }

    #[test]
    fn bluetooth_scan_and_busy_states_do_not_shift_rows_and_wifi_auto_connect_aligns_with_text() {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        }
        {
            use crate::services::{BluetoothDeviceInfo, WifiNetworkInfo};

            let engine = RenderEngine::new().unwrap();
            unsafe fn callback(_: usize, _event: PopupEvent) {}
            let mut qs = QuickSettingsFlyout::new(&engine, 0, callback).unwrap();
            let cfg = Config::default();

            // 1. Bluetooth scan & busy states must keep device row Y and content_h invariant
            qs.page = QsPage::Bluetooth;
            let mut sys_bt = SystemState {
                bt_enabled: true,
                bt_scanning: false,
                bt_devices: vec![
                    BluetoothDeviceInfo {
                        address: 1,
                        name: "Headphones".into(),
                        connected: false,
                        is_audio: true,
                        device_class: 0,
                        battery: Some(80),
                        busy: false,
                        container_id: String::new(),
                        audio_connected: false,
                        has_music: false,
                        has_voice: false,
                        busy_connecting: false,
                    },
                    BluetoothDeviceInfo {
                        address: 2,
                        name: "Mouse".into(),
                        connected: true,
                        is_audio: false,
                        device_class: 0,
                        battery: Some(60),
                        busy: false,
                        container_id: String::new(),
                        audio_connected: false,
                        has_music: false,
                        has_voice: false,
                        busy_connecting: false,
                    },
                ],
                ..Default::default()
            };
            qs.render(&engine, &cfg, &sys_bt);
            let y_idle = qs
                .ui
                .hits
                .iter()
                .find(|h| matches!(h.id, QsControlId::BtDeviceRow(2)))
                .unwrap()
                .rect
                .y;
            let h_idle = qs.content_h;

            sys_bt.bt_scanning = true;
            sys_bt.bt_devices[0].busy = true;
            sys_bt.bt_devices[0].busy_connecting = true;
            qs.render(&engine, &cfg, &sys_bt);
            let y_scan = qs
                .ui
                .hits
                .iter()
                .find(|h| matches!(h.id, QsControlId::BtDeviceRow(2)))
                .unwrap()
                .rect
                .y;
            let h_scan = qs.content_h;

            assert_eq!(y_idle, y_scan);
            assert_eq!(h_idle, h_scan);

            // 2. Wi-Fi expanded card's AutoConnect checkbox aligns flush with text column (card.x + 48)
            qs.page = QsPage::Wifi;
            qs.wifi_tab = WifiSubTab::Available;
            qs.wifi_expanded = Some(WifiExpandedTarget::Network("HomeWiFi".into()));
            let sys_wifi = SystemState {
                wifi_enabled: true,
                wifi_networks: vec![WifiNetworkInfo {
                    ssid: "HomeWiFi".into(),
                    signal: 90,
                    secured: true,
                    connected: false,
                    is_saved: true,
                    auto_connect: true,
                    profile_name: "HomeWiFi".into(),
                    auth_algo: 0,
                    cipher_algo: 0,
                }],
                ..Default::default()
            };
            qs.render(&engine, &cfg, &sys_wifi);
            let card_rect = qs
                .ui
                .hits
                .iter()
                .find(|h| matches!(h.id, QsControlId::WifiNetworkRow(ref s) if s == "HomeWiFi"))
                .unwrap()
                .rect;
            let auto_rect = qs
                .ui
                .hits
                .iter()
                .find(|h| matches!(h.id, QsControlId::WifiNetAutoConnect(ref s) if s == "HomeWiFi"))
                .unwrap()
                .rect;
            assert!((auto_rect.x - (card_rect.x + 48.0)).abs() < 0.01);
            assert!(((auto_rect.x + auto_rect.w) - (card_rect.x + card_rect.w - 12.0)).abs() < 0.01);
        }
        unsafe {
            CoUninitialize();
        }
    }
}
