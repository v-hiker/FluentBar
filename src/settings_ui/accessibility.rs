use super::*;
use crate::accessibility::{Action, Control, Request, Role};

impl SettingsWindow {
    pub(super) fn slider_role(act: &SettingAct, frac: f32) -> Role {
        use SettingAct::*;
        let (min, max, step) = match act {
            BarHeight => (40., 72., 1.),
            IconSize => (20., 44., 1.),
            IconGap => (2., 20., 1.),
            TrayOuterGap => (0., 16., 1.),
            TrayInnerGap => (2., 16., 1.),
            TrayOverflowCount => (2., 10., 1.),
            NotifPanelWidth => (340., 520., 1.),
            NotifBannerWidth => (280., 520., 1.),
            NotifBannerRadius => (4., 32., 1.),
            NotifBannerOpacity => (35., 100., 1.),
            NotifBannerDuration => (2., 15., 0.5),
            NotifBannerOtpDuration => (3., 20., 0.5),
            NotifBannerMaxVisible => (1., 5., 1.),
            NotifBannerMarginX => (0., 160., 1.),
            NotifBannerMarginY => (0., 160., 1.),
            DockRadius => (6., 36., 1.),
            DockMargin => (4., 40., 1.),
            DockPadding => (6., 28., 1.),
            ZoomRadius => (60., 240., 1.),
            ZoomScale => (1.05, 2.2, 0.01),
            SpringResponse => (0.10, 0.45, 0.01),
            SpringBounce => (0., 0.45, 0.01),
            MicaTint => (5., 85., 1.),
            ThumbDelay => (50., 1500., 50.),
            HoverBounceDelay => (100., 1500., 50.),
            HoverBounceHeight => (1., 10., 0.5),
            AutoHideTriggerPx => (1., 12., 1.),
            AutoHideShowDelay => (0., 500., 25.),
            AutoHideHideDelay => (150., 1500., 50.),
            _ => (0., 100., 1.),
        };
        let v = min + f64::from(frac.clamp(0.0, 1.0)) * (max - min);
        Role::Slider {
            value: (v * 100.).round() / 100.,
            min,
            max,
            step,
        }
    }

    pub(super) fn access_controls(&self, s: &Strings, cfg: &Config) -> Vec<(usize, Control)> {
        let zh = Lang::resolve(cfg.language) == Lang::ZhCn;
        let tr = |a, b| if zh { a } else { b };
        let mut seen = std::collections::HashMap::new();
        let mut items = Vec::new();
        let start = self
            .modal_hit_start
            .or(self.popup_hit_start)
            .unwrap_or(0)
            .min(self.hits.len());
        for (i, h) in self.hits.iter().enumerate().skip(start) {
            use SettingAct::*;
            if self.pending_close_confirm
                && !matches!(h.act, SaveAndClose | DiscardAndClose | CancelCloseConfirm)
            {
                continue;
            }
            if self.search_popup_rect.is_some()
                && i < self.search_hit_start.unwrap_or(0)
                && !matches!(h.act, FocusSettingsSearch | ClearSettingsSearch)
            {
                continue;
            }
            let (name, role) = if let Some(m) = &h.semantics {
                m.clone()
            } else {
                let mut role = Role::Button;
                let name = match &h.act {
                    Tab(tab) => {
                        role = Role::Toggle(*tab == self.tab);
                        Self::tab_display_name(*tab, s).to_owned()
                    }
                    FocusSettingsSearch => {
                        role = Role::Text(self.search_query.clone());
                        tr("搜索设置", "Find a setting").into()
                    }
                    ClearSettingsSearch => tr("清除搜索", "Clear search").into(),
                    JumpToSearchResult(_, t, _) => t.clone(),
                    SaveDraft => s.btn_retry_save.into(),
                    Undo => s.btn_undo.into(),
                    NotifSubTab(sub) => {
                        role = Role::Toggle(self.notif_sub_tab == *sub);
                        match sub {
                            super::NotifSubTab::Banner => s.notif_subtab_banner.into(),
                            super::NotifSubTab::Center => s.notif_subtab_center.into(),
                        }
                    }
                    NotifPreviewSample(sample) => {
                        role = Role::Toggle(self.notif_preview_sample == *sample);
                        match sample {
                            super::NotifPreviewSample::Standard => s.notif_sample_standard.into(),
                            super::NotifPreviewSample::Otp => s.notif_sample_otp.into(),
                            super::NotifPreviewSample::Stacked => s.notif_sample_stacked.into(),
                            super::NotifPreviewSample::Hovered => s.notif_sample_hovered.into(),
                        }
                    }
                    TogglePinNotifPreview => {
                        role = Role::Toggle(self.notif_preview_pinned);
                        s.notif_pin_desktop.into()
                    }
                    ToggleAccordion(id) => {
                        role = Role::Toggle(self.expanded_accordions.contains(id));
                        match id {
                            AccordionId::NotifGeometry => s.acc_notif_geometry.into(),
                            AccordionId::NotifBehavior => s.acc_notif_behavior.into(),
                            AccordionId::AutoHideDelays => s.acc_autohide_delays.into(),
                        }
                    }
                    RevertDraft => s.draft_revert.into(),
                    Close | CloseInfoModal => s.modal_close.into(),
                    Minimize => tr("最小化", "Minimize").into(),
                    ToggleMaximize => tr("最大化或还原", "Maximize or restore").into(),
                    SaveAndClose => s.draft_save_close.into(),
                    DiscardAndClose => s.draft_discard_close.into(),
                    CancelCloseConfirm => s.cancel_btn.into(),
                    ToggleNavCollapse => s.nav_toggle_tip.into(),
                    ResetPage(_) => s.btn_reset_page.into(),
                    OpenSystemUri("ms-settings:regionlanguage") => s.ime_settings_lang.into(),
                    OpenSystemUri("ms-settings:typing") => s.ime_settings_typing.into(),
                    OpenSystemUri(uri) => (*uri).to_owned(),
                    OpenExternalUrl(url) | OpenUpdateDownload(url) => url.clone(),
                    RestoreAndExit => s.about_btn_exit.into(),
                    RefreshImeProfiles => s.btn_refresh_ime.into(),
                    RestartTextInputService => s.ime_btn_restart_service.into(),
                    RemoveExcludedApp(exe) => format!("{} {exe}", tr("移除", "Remove")),
                    AddExcludedApp(exe) => format!("{} {exe}", tr("添加", "Add")),
                    RemoveNotifBlockedApp(app) => format!("{} {app}", tr("取消静默", "Unmute")),
                    TestNotifBanner { otp: false } => s.btn_notif_test_normal.into(),
                    TestNotifBanner { otp: true } => s.btn_notif_test_otp.into(),
                    ToggleNotifTakeover => {
                        role = Role::Toggle(cfg.notif_takeover_enabled);
                        s.sec_notif_takeover_enable.into()
                    }
                    ToggleNotifTakeoverSound => {
                        role = Role::Toggle(cfg.notif_takeover_play_sound);
                        s.sec_notif_takeover_sound.into()
                    }
                    NotifSoundPreset(p) => {
                        role = Role::Toggle(cfg.notif_takeover_sound_preset == *p);
                        match p {
                            crate::config::NotifSoundPreset::SoftChime => s.sound_preset_soft_chime.into(),
                            crate::config::NotifSoundPreset::WaterDrop => s.sound_preset_water_drop.into(),
                            crate::config::NotifSoundPreset::Crystal => s.sound_preset_crystal.into(),
                            crate::config::NotifSoundPreset::Pebble => s.sound_preset_pebble.into(),
                            crate::config::NotifSoundPreset::Marimba => s.sound_preset_marimba.into(),
                            crate::config::NotifSoundPreset::DoubleBell => s.sound_preset_double_bell.into(),
                            crate::config::NotifSoundPreset::NatureBirds => s.sound_preset_nature_birds.into(),
                            crate::config::NotifSoundPreset::AnimalRainforest => s.sound_preset_animal_rainforest.into(),
                            crate::config::NotifSoundPreset::AnimalSavanna => s.sound_preset_animal_savanna.into(),
                            crate::config::NotifSoundPreset::AnimalAustralia => s.sound_preset_animal_australia.into(),
                            crate::config::NotifSoundPreset::AnimalArctic => s.sound_preset_animal_arctic.into(),
                            crate::config::NotifSoundPreset::SystemDefault => s.sound_preset_system_default.into(),
                            crate::config::NotifSoundPreset::Custom => s.sound_preset_custom.into(),
                        }
                    }
                    PreviewNotifSound => s.btn_preview_sound.into(),
                    PickCustomNotifSound => s.btn_pick_custom_sound.into(),
                    ToggleNotifTakeoverImFlash => {
                        role = Role::Toggle(cfg.notif_takeover_im_flash);
                        s.sec_notif_takeover_im_flash.into()
                    }
                    ToggleNotifBannerSquircle => {
                        role = Role::Toggle(cfg.notif_banner_squircle);
                        s.sec_notif_banner_squircle.into()
                    }
                    ToggleNotifBannerOtpDetect => {
                        role = Role::Toggle(cfg.notif_banner_otp_detect);
                        s.sec_notif_banner_otp.into()
                    }
                    ToggleNotifBannerShowActions => {
                        role = Role::Toggle(cfg.notif_banner_show_actions);
                        s.sec_notif_banner_actions.into()
                    }
                    ToggleNotifBannerShowImages => {
                        role = Role::Toggle(cfg.notif_banner_show_images);
                        s.sec_notif_banner_images.into()
                    }
                    NotifBannerPreset(p) => {
                        role = Role::Toggle(cfg.notif_banner_preset == *p);
                        match p {
                            crate::config::NotifBannerPreset::FluentGlass => s.preset_fluent_glass.into(),
                            crate::config::NotifBannerPreset::DynamicIsland => s.preset_dynamic_island.into(),
                            crate::config::NotifBannerPreset::CompactPill => s.preset_compact_pill.into(),
                        }
                    }
                    OpenInfoModal(InfoModalKind::Changelog) => s.about_btn_changelog.into(),
                    ToggleUpdateShowNotesAfter => {
                        role = Role::Toggle(cfg.update_show_notes_after);
                        tr("更新后显示版本说明", "Show release notes after updating").into()
                    }
                    InstallLocalUpdate => s.upd_local_btn.into(),
                    ToggleRunAsAdmin => s.sys_admin_toggle_title.into(),
                    RefreshRunningExes => s.refresh.into(),
                    DemoPopup => s.motion_popup_btn.into(),
                    ReplayCurve => s.motion_replay_btn.into(),
                    ReplayAlertDemo => tr("试看提醒", "Test alert").into(),
                    PreviewIcon(i) => format!("{} {}", tr("预览图标", "Preview icon"), i + 1),
                    ClearHotkey(t) | RecordHotkey(t) => {
                        let target = match t {
                            RecordTarget::Launcher => s.search_tooltip,
                            RecordTarget::QuickSettings => s.quick_settings_title,
                        };
                        let verb = if matches!(h.act, ClearHotkey(_)) {
                            tr("清除快捷键", "Clear shortcut")
                        } else {
                            tr("录制快捷键", "Record shortcut")
                        };
                        format!("{target} · {verb}")
                    }
                    ActivateImeProfile(idx)
                    | ToggleImeProfileDefault(idx)
                    | ToggleImeProfileWinSpace(idx)
                    | ToggleImeProfileEnabled(idx)
                    | RestartImeProfile(idx) => {
                        let Some(prof) = self.ime_profiles_cache.get(*idx) else {
                            continue;
                        };
                        let label = match h.act {
                            ActivateImeProfile(_) => s.ime_switch_to,
                            ToggleImeProfileDefault(_) => {
                                role = Role::Toggle(prof.is_default);
                                s.ime_set_default
                            }
                            ToggleImeProfileWinSpace(_) => {
                                let shown = !is_ime_hidden_in_win_space(
                                    prof,
                                    &cfg.ime_hidden_in_win_space,
                                );
                                role = Role::Toggle(shown);
                                s.ime_win_space_shown
                            }
                            RestartImeProfile(_) => s.ime_btn_restart,
                            _ => {
                                role = Role::Toggle(prof.enabled);
                                s.ime_enable_label
                            }
                        };
                        format!("{} · {label}", prof.description)
                    }
                    DragReorder(kind, idx) => {
                        let Some(meta) = self
                            .reorder_list_meta
                            .filter(|m| m.kind == *kind && *idx < m.count)
                        else {
                            continue;
                        };
                        role = Role::Slider {
                            value: (idx + 1) as f64,
                            min: 1.,
                            max: meta.count as f64,
                            step: 1.,
                        };
                        let label = match kind {
                            ReorderListKind::QuickTiles => {
                                cfg.quick_tiles.get(*idx).map(|t| Self::tile_label(*t, s))
                            }
                            ReorderListKind::Ime => self
                                .ime_profiles_cache
                                .get(*idx)
                                .map(|p| p.description.as_str()),
                            ReorderListKind::MonitorMetrics => {
                                ordered_ui_groups(&cfg.sys_monitor_metrics)
                                    .get(*idx)
                                    .map(|g| ui_group_title(*g, Lang::resolve(cfg.language)))
                            }
                        };
                        format!("{} · {}", label.unwrap_or(""), tr("顺序", "Position"))
                    }
                    _ => continue,
                };
                (name, role)
            };
            let base = if let SettingAct::DragReorder(kind, _) = h.act {
                format!("Reorder-{kind:?}-{name}")
            } else {
                format!("{:?}", h.act)
            };
            let n = seen.entry(base.clone()).or_insert(0usize);
            let key = format!("{base}#{n}");
            *n += 1;
            items.push((
                i,
                Control {
                    key,
                    name,
                    role,
                    rect: h.rect,
                    enabled: true,
                },
            ));
        }
        items
    }

    pub(super) fn handle_access(
        &mut self,
        r: Request,
        engine: &RenderEngine,
        cfg: &mut Config,
    ) -> SettingsSideEffect {
        if !self.visible {
            return SettingsSideEffect::None;
        }
        let s = strings(Lang::resolve(cfg.language));
        let Some((idx, c)) = self
            .access_controls(s, cfg)
            .into_iter()
            .find(|(_, c)| c.key == r.key)
        else {
            return SettingsSideEffect::None;
        };
        match r.action {
            Action::Focus => {
                if self.manager_page == Some(ManagerPage::Profiles) {
                    self.profile_page.sync_focus(self.hits[idx].act == SettingAct::Profile(pages::profiles::Act::EditName));
                }
                self.search_focused = matches!(self.hits[idx].act, SettingAct::FocusSettingsSearch)
                    || (self.search_focused
                        && matches!(
                            self.hits[idx].act,
                            SettingAct::JumpToSearchResult(..) | SettingAct::ClearSettingsSearch
                        ));
                let cur = self.cursor_in_window.then_some(self.last_cursor);
                self.refresh_undo_toast_pause(cur, cfg.animations_enabled);
                self.render_and_present(engine, cfg);
            }
            Action::SetText(text) => {
                match self.hits[idx].act {
                    SettingAct::Profile(pages::profiles::Act::EditName) => {
                        self.profile_page.set_name(&text);
                    }
                    SettingAct::FocusSettingsSearch => {
                        self.search_query = text.chars().filter(|ch| !ch.is_control()).take(48).collect();
                        self.search_sel_idx = 0;
                    }
                    _ => return SettingsSideEffect::None,
                }
                self.render_and_present(engine, cfg);
            }
            Action::SetValue(value) if matches!(c.role, Role::Slider { .. }) => {
                let act = self.hits[idx].act.clone();
                let before = cfg.clone();
                if let SettingAct::DragReorder(kind, from) = act {
                    return self.reorder_setting(
                        kind,
                        from,
                        (value.round() as usize).saturating_sub(1),
                        engine,
                        cfg,
                    );
                }
                let Role::Slider { min, max, .. } = c.role else {
                    return SettingsSideEffect::None;
                };
                self.apply_slider(
                    &act,
                    ((value - min) / (max - min)).clamp(0.0, 1.0) as f32,
                    cfg,
                );
                if !before.approx_eq(cfg) {
                    self.push_undo_snapshot(&before);
                    self.schedule_autosave();
                }
                self.render_and_present(engine, cfg);
                return SettingsSideEffect::ConfigPreview;
            }
            Action::Invoke => {
                return self.handle_event_inner(SettingsEv::ActivateHit(idx), engine, cfg)
            }
            _ => {}
        }
        SettingsSideEffect::None
    }
}
