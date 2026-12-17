use super::*;

impl TaskbarManager {
    pub(crate) fn sync_start_pins(&mut self, cfg: &Config) {
        self.cfg.sync_start_pins_from(cfg);
    }

    pub(super) fn is_entry_pinned_to_start(&self, entry: &TaskbarEntry) -> bool {
        use crate::flyouts::start_menu::{matching_taskbar_pin, merge_start_pins};
        let cache = self.start_pin_snapshot.as_ref().and_then(|source| source.lock().ok());
        let pins = merge_start_pins(&self.cfg, cache.as_deref().and_then(Option::as_deref));
        matching_taskbar_pin(&pins, entry).is_some()
    }

    pub(super) fn best_entry_file_path(entry: &TaskbarEntry) -> Option<String> {
        if let Some(p) = entry.pinned.as_ref().filter(|p| !p.target_exe.is_empty()) {
            return Some(p.target_exe.clone());
        }
        if let Some(w) = entry.windows.iter().find(|w| !w.exe_path.is_empty()) {
            return Some(w.exe_path.clone());
        }
        if !entry.icon_source.is_empty() && !entry.icon_source.starts_with("appsfolder:") {
            return Some(entry.icon_source.clone());
        }
        entry
            .pinned
            .as_ref()
            .filter(|p| p.lnk_path.exists())
            .map(|p| p.lnk_path.to_string_lossy().to_string())
    }

    pub(super) fn build_app_context_menu(
        &self,
        entry: &TaskbarEntry,
        anchor: POINT,
        is_top: bool,
    ) -> ContextMenuRequest {
        let lang = Lang::resolve(self.cfg.language);
        let jump_sections = crate::taskbar::jumplist::load_jumplist_sections(entry, lang);
        let is_pinned_to_start = self.is_entry_pinned_to_start(entry);
        Self::build_app_context_menu_from_sections(
            entry,
            jump_sections,
            anchor,
            is_top,
            lang,
            is_pinned_to_start,
        )
    }

    pub(super) fn build_app_context_menu_from_sections(
        entry: &TaskbarEntry,
        jump_sections: Vec<crate::taskbar::jumplist::JumpListSection>,
        anchor: POINT,
        is_top: bool,
        lang: Lang,
        is_pinned_to_start: bool,
    ) -> ContextMenuRequest {
        let s = strings(lang);
        let mut items = Vec::new();
        for section in jump_sections {
            if section.items.is_empty() {
                continue;
            }
            if !section.title.is_empty() {
                items.push(ContextMenuEntry::Header(section.title));
            }
            for ji in section.items {
                let fallback_path = if !ji.fallback_icon_path.is_empty() {
                    ji.fallback_icon_path
                } else if !ji.launch.is_folder {
                    entry.icon_source.clone()
                } else {
                    String::new()
                };
                let is_folder = ji.launch.is_folder;
                let fallback_hwnd = if is_folder { 0 } else { entry.icon_hwnd };
                items.push(ContextMenuEntry::Item {
                    label: ji.title,
                    icon: MenuIcon::ResourceIcon {
                        key: format!("jl|{}|{}|{}", entry.key, ji.icon_path, ji.icon_index),
                        icon_path: ji.icon_path,
                        icon_index: ji.icon_index,
                        fallback_path,
                        fallback_hwnd,
                        is_folder,
                        fallback_glyph: if is_folder { "\u{E8B7}" } else { "\u{E8A5}" },
                    },
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::LaunchJumpListItem(ji.launch),
                });
            }
            items.push(ContextMenuEntry::Separator);
        }
        items.push(ContextMenuEntry::Item {
            label: entry.label.clone(),
            icon: MenuIcon::AppIcon {
                key: entry.key.clone(),
                source_path: entry.icon_source.clone(),
                hwnd: entry.icon_hwnd,
            },
            danger: false,
            checked: false,
            action: ContextMenuAction::LaunchApp(entry.clone()),
        });
        let real_file_path = Self::best_entry_file_path(entry);
        if let Some(ref admin_target) = real_file_path {
            if !admin_target.starts_with("appsfolder:") {
                items.push(ContextMenuEntry::Item {
                    label: s.ctx_run_as_admin.to_string(),
                    icon: MenuIcon::Glyph("\u{E7EF}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::RunAsAdmin(admin_target.clone()),
                });
            }
        }
        if let Some(pin) = &entry.pinned {
            items.push(ContextMenuEntry::Item {
                label: s.ctx_unpin_taskbar.to_string(),
                icon: MenuIcon::Glyph("\u{E77A}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::UnpinTaskbarApp(pin.lnk_path.clone()),
            });
        } else {
            items.push(ContextMenuEntry::Item {
                label: s.ctx_pin_taskbar.to_string(),
                icon: MenuIcon::Glyph("\u{E718}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::PinTaskbarApp(entry.clone()),
            });
        }

        let mut more_items = vec![
            ContextMenuEntry::Item {
                label: s.start_back_to_pinned.to_string(),
                icon: MenuIcon::Glyph("\u{E72B}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::SubmenuBack,
            },
            ContextMenuEntry::Separator,
            if is_pinned_to_start {
                ContextMenuEntry::Item {
                    label: s.ctx_unpin_start.to_string(),
                    icon: MenuIcon::Glyph("\u{E77A}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::TaskbarUnpinFromStart(entry.clone()),
                }
            } else {
                ContextMenuEntry::Item {
                    label: s.ctx_pin_start.to_string(),
                    icon: MenuIcon::Glyph("\u{E718}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::TaskbarPinToStart(entry.clone()),
                }
            },
        ];
        if let Some(ref p) = real_file_path {
            more_items.push(ContextMenuEntry::Item {
                label: s.ctx_open_folder.to_string(),
                icon: MenuIcon::Glyph("\u{E8DA}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::StartRevealFolder(std::path::PathBuf::from(p)),
            });
            more_items.push(ContextMenuEntry::Item {
                label: s.ctx_properties.to_string(),
                icon: MenuIcon::Glyph("\u{E946}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::ShowProperties(std::path::PathBuf::from(p)),
            });
        }
        if !entry.windows.is_empty() {
            let primary_hwnd = entry
                .windows
                .iter()
                .find(|w| w.is_active)
                .map(|w| w.hwnd)
                .unwrap_or(entry.windows[0].hwnd);
            more_items.push(ContextMenuEntry::Separator);
            if !crate::taskbar::is_hwnd_minimized(primary_hwnd) {
                more_items.push(ContextMenuEntry::Item {
                    label: s.ctx_minimize_window.to_string(),
                    icon: MenuIcon::Glyph("\u{E921}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::WindowMinimize(primary_hwnd),
                });
            }
            let can_restore = crate::taskbar::is_hwnd_maximized(primary_hwnd)
                || crate::taskbar::is_hwnd_minimized(primary_hwnd);
            more_items.push(ContextMenuEntry::Item {
                label: if can_restore {
                    s.ctx_restore_window.to_string()
                } else {
                    s.ctx_maximize_window.to_string()
                },
                icon: MenuIcon::Glyph(if can_restore { "\u{E923}" } else { "\u{E922}" }),
                danger: false,
                checked: false,
                action: ContextMenuAction::WindowMaximizeOrRestore(primary_hwnd),
            });
        }
        more_items.push(ContextMenuEntry::Separator);
        let uninstall_target = crate::services::uninstall::AppUninstallTarget {
            display_name: entry.label.clone(),
            path: real_file_path
                .as_ref()
                .map(std::path::PathBuf::from)
                .or_else(|| entry.pinned.as_ref().map(|p| p.lnk_path.clone())),
            exe_path: entry
                .windows
                .iter()
                .find(|w| !w.exe_path.is_empty())
                .map(|w| std::path::PathBuf::from(&w.exe_path))
                .or_else(|| {
                    entry
                        .pinned
                        .as_ref()
                        .filter(|p| !p.target_exe.is_empty())
                        .map(|p| std::path::PathBuf::from(&p.target_exe))
                }),
            aumid: entry
                .icon_source
                .strip_prefix("appsfolder:")
                .map(ToString::to_string)
                .or_else(|| {
                    entry
                        .pinned
                        .as_ref()
                        .and_then(|p| p.app_user_model_id.clone())
                }),
        };
        more_items.push(ContextMenuEntry::Item {
            label: s.ctx_app_uninstall.to_string(),
            icon: MenuIcon::Glyph("\u{E74D}"),
            danger: true,
            checked: false,
            action: ContextMenuAction::UninstallApp(uninstall_target),
        });
        items.push(ContextMenuEntry::Item {
            label: s.ctx_more.to_string(),
            icon: MenuIcon::Glyph("\u{E712}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenSubmenu(more_items),
        });

        if !entry.windows.is_empty() {
            items.push(ContextMenuEntry::Separator);
            items.push(ContextMenuEntry::Item {
                label: s.ctx_end_task.to_string(),
                icon: MenuIcon::Glyph("\u{E25B}"),
                danger: true,
                checked: false,
                action: ContextMenuAction::EndAppTask(crate::taskbar::capture_end_task_target(entry)),
            });
            let close_lbl = if entry.windows.len() > 1 {
                s.ctx_close_all
            } else {
                s.ctx_close_window
            };
            items.push(ContextMenuEntry::Item {
                label: close_lbl.to_string(),
                icon: MenuIcon::Glyph("\u{F78A}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::CloseAppWindows(entry.windows.iter().map(|w| w.hwnd).collect()),
            });
        }
        ContextMenuRequest {
            anchor,
            align_bottom: !is_top,
            items,
        }
    }

    pub(super) fn build_tray_overflow_menu_items(s: &crate::i18n::Strings) -> Vec<ContextMenuEntry> {
        vec![
            ContextMenuEntry::Item {
                label: s.ctx_rescan_tray.to_string(),
                icon: MenuIcon::Glyph("\u{E72C}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::RescanTrayIcons,
            },
            ContextMenuEntry::Item {
                label: s.ctx_tray_settings.to_string(),
                icon: MenuIcon::Glyph("\u{E713}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenFluentSettings(SettingsTab::Tray),
            },
        ]
    }

    pub(super) fn build_taskbar_blank_menu_items(s: &crate::i18n::Strings) -> Vec<ContextMenuEntry> {
        vec![
            ContextMenuEntry::Item {
                label: s.ctx_task_manager.to_string(),
                icon: MenuIcon::Glyph("\u{E9D9}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenCmd("taskmgr.exe"),
            },
            ContextMenuEntry::Separator,
            ContextMenuEntry::Item {
                label: s.ctx_settings.to_string(),
                icon: MenuIcon::Glyph("\u{E713}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenFluentSettings(SettingsTab::Material),
            },
            ContextMenuEntry::Item {
                label: s.ctx_restart_batten.to_string(),
                icon: MenuIcon::Glyph("\u{E777}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::RestartApp,
            },
            ContextMenuEntry::Item {
                label: s.ctx_restore_native.to_string(),
                icon: MenuIcon::Glyph("\u{E7E8}"),
                danger: true,
                checked: false,
                action: ContextMenuAction::RestoreNativeAndExit,
            },
        ]
    }

    pub fn on_tsf_native_menu_handled(&mut self) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        self.ime_status = self.query_current_ime_status();
        self.render_all();
        self.schedule_ime_refresh();
    }

    fn build_ime_restart_submenu_items(
        &self,
        profiles: &[crate::taskbar::ime::ImeProfileInfo],
        s: &crate::i18n::Strings,
    ) -> Vec<ContextMenuEntry> {
        let mut items = vec![
            ContextMenuEntry::Item {
                label: s.start_back_to_pinned.to_string(),
                icon: MenuIcon::Glyph("\u{E72B}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::SubmenuBack,
            },
            ContextMenuEntry::Separator,
        ];
        let mut tip_count = 0usize;
        for prof in profiles {
            if prof.dw_profile_type != 1 {
                continue;
            }
            tip_count += 1;
            items.push(ContextMenuEntry::Item {
                label: prof.description.clone(),
                icon: MenuIcon::Glyph("\u{E72C}"),
                danger: false,
                checked: prof.is_active,
                action: ContextMenuAction::RestartImeProfile(prof.clone()),
            });
        }
        if tip_count > 0 {
            items.push(ContextMenuEntry::Separator);
        }
        items.push(ContextMenuEntry::Item {
            label: s.ime_menu_restart_service.to_string(),
            icon: MenuIcon::Glyph("\u{E777}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::RestartTextInputService,
        });
        items
    }

    pub fn build_ime_fallback_context_menu(&self, anchor: POINT, is_top: bool) -> ContextMenuRequest {
        let s = strings(Lang::resolve(self.cfg.language));
        let profiles = list_ime_profiles_for_menu_ordered(false, &self.cfg.ime_order);
        let restart_items = self.build_ime_restart_submenu_items(&profiles, s);
        let mut items = Vec::new();
        if self.ime_status.has_mode_button {
            items.push(ContextMenuEntry::Item {
                label: s.ime_switch_mode.to_string(),
                icon: MenuIcon::Glyph("\u{E765}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::ToggleImeZhEn,
            });
        }
        items.extend([
            ContextMenuEntry::Item {
                label: s.ime_menu_restart.to_string(),
                icon: MenuIcon::Glyph("\u{E72C}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenSubmenu(restart_items),
            },
            ContextMenuEntry::Item {
                label: s.ime_menu_manage.to_string(),
                icon: MenuIcon::Glyph("\u{E713}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenFluentSettings(SettingsTab::Ime),
            },
            ContextMenuEntry::Separator,
            ContextMenuEntry::Item {
                label: s.ime_settings_lang.to_string(),
                icon: MenuIcon::Glyph("\u{E774}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenUri("ms-settings:regionlanguage"),
            },
            ContextMenuEntry::Item {
                label: s.ime_settings_typing.to_string(),
                icon: MenuIcon::Glyph("\u{E713}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenUri("ms-settings:typing"),
            },
        ]);
        ContextMenuRequest { anchor, align_bottom: !is_top, items }
    }

    pub fn build_ime_menu_request(&self, anchor: POINT, align_bottom: bool) -> Option<ContextMenuRequest> {
        let lang = Lang::resolve(self.cfg.language);
        let s = strings(lang);
        let profiles = list_ime_profiles_for_menu_ordered(false, &self.cfg.ime_order);
        if profiles.is_empty() {
            return None;
        }
        let restart_items = self.build_ime_restart_submenu_items(&profiles, s);
        let mut items: Vec<ContextMenuEntry> = profiles
            .into_iter()
            .map(|prof| {
                let active = prof.is_active;
                let desc = prof.description.clone();
                ContextMenuEntry::Item {
                    label: desc,
                    icon: MenuIcon::Glyph("\u{E765}"),
                    danger: false,
                    checked: active,
                    action: ContextMenuAction::ActivateImeProfile(prof),
                }
            })
            .collect();
        items.push(ContextMenuEntry::Separator);
        items.push(ContextMenuEntry::Item {
            label: s.ime_menu_restart.to_string(),
            icon: MenuIcon::Glyph("\u{E72C}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenSubmenu(restart_items),
        });
        items.push(ContextMenuEntry::Item {
            label: s.ime_menu_manage.to_string(),
            icon: MenuIcon::Glyph("\u{E713}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenFluentSettings(SettingsTab::Ime),
        });
        items.push(ContextMenuEntry::Item {
            label: s.ime_settings_lang.to_string(),
            icon: MenuIcon::Glyph("\u{E774}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenUri("ms-settings:regionlanguage"),
        });
        Some(ContextMenuRequest {
            anchor,
            align_bottom,
            items,
        })
    }
}
