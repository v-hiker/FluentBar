#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accessibility;
mod config;
mod flyouts;
mod i18n;
mod native;
mod profiles;
#[cfg(test)]
mod readme_screenshots;
mod render;
mod services;
mod settings_ui;
mod taskbar;

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HANDLE, HWND, LPARAM,
    POINT, WAIT_FAILED, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenMutexW, OpenProcess, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DispatchMessageW, FindWindowW, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, MessageBoxW, MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW,
    PostQuitMessage, SendMessageTimeoutW, SendMessageW, TranslateMessage, MB_ICONERROR,
    MB_ICONWARNING, MB_OK, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, SMTO_ABORTIFHUNG,
    SMTO_NORMAL, WM_APP, WM_KEYDOWN, WM_QUIT,
};

use config::{BarEdge, BarStyle, Config};
use flyouts::calendar::CalendarFlyout;
use flyouts::context_menu::{
    ContextMenuAction, ContextMenuEntry, ContextMenuRequest, ContextMenuSideEffect, FluentPanel,
    MenuIcon, ModernContextMenu,
};
use flyouts::ime_switcher::ImeSwitcherFlyout;
use flyouts::launcher::LauncherFlyout;
use flyouts::monitor_panel::{MonitorPanelFlyout, MonitorPanelSideEffect};
use flyouts::notifications::{NotifAction, NotificationFlyout};
use flyouts::quick_settings::{QsSideEffect, QsTileOp, QuickSettingsFlyout};
use flyouts::start_menu::{StartMenuFlyout, StartSideEffect};
use flyouts::task_view::{TaskViewContextRequest, TaskViewFlyout, WM_APP_TASK_VIEW_SYNC};
use flyouts::PopupEvent;
use i18n::{strings, Lang};
use native::{
    enumerate_monitors, force_activate_window, init_dpi_awareness, install_panic_restore_hook,
    open_default_file_manager, restore_native_taskbar_if_taken_over, restore_native_taskbar_now,
    set_win_key_wake_enabled, shell_open, shell_reveal_in_file_manager, stop_global_hotkey_hook,
    sync_global_hotkey_hook, to_wide, trigger_show_desktop, try_is_autostart_enabled,
    uninstall_native_taskbar_watcher, AppTrayIcon, MonitorDesc, NativeTaskbarGuard,
    WM_APP_CONFIG_CHANGED, WM_APP_EMERGENCY_RESTORE, WM_APP_HANDOFF_QUIT, WM_APP_IME_SWITCH_CANCEL,
    WM_APP_IME_SWITCH_COMMIT, WM_APP_IME_SWITCH_STEP, WM_APP_INDEX_UPDATED, WM_APP_OPEN_SETTINGS,
    WM_APP_SELF_TRAY_MENU, WM_APP_STATE_UPDATED, WM_APP_TOGGLE_LAUNCHER,
    WM_APP_TOGGLE_NOTIFICATIONS, WM_APP_TOGGLE_QS, WM_APP_TOGGLE_SEARCH, WM_APP_TOGGLE_START,
    WM_APP_TOGGLE_TASK_VIEW, WM_APP_TRAY_UPDATED, WM_APP_UNHOOK_NATIVE, WM_APP_WIN_KEY_WAKE,
};
use render::RenderEngine;
use services::indexer::{scan_start_menu_apps, IndexStore};
use services::{ServiceCmd, ServiceHub};
use settings_ui::{SettingsEv, SettingsSideEffect, SettingsTab, SettingsWindow};
use taskbar::ime::{
    activate_ime_profile_by_ref, query_ime_status, request_ime_toggle_async,
    set_ime_profile_enabled, TsfLangBarButton,
};
use taskbar::tray::{load_native_promoted_exes, NativeTrayWriteResult};
use taskbar::window::{BarCommand, OpenFlyoutFlags, TaskbarManager};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskbarSession {
    Preview,
    Replacement,
}

impl TaskbarSession {
    fn from_args(args: &[String]) -> Self {
        if args.iter().any(|arg| arg == "--keep-native") {
            Self::Preview
        } else {
            Self::Replacement
        }
    }

    fn restart_flags(self) -> &'static str {
        match self {
            Self::Preview => "--no-elevate-sync --keep-native",
            Self::Replacement => "--no-elevate-sync --replace-native",
        }
    }
}

#[cfg(test)]
mod taskbar_session_tests {
    use super::TaskbarSession;

    #[test]
    fn launches_the_replacement_by_default_and_preserves_preview() {
        assert!(TaskbarSession::from_args(&[]) == TaskbarSession::Replacement);
        assert!(TaskbarSession::from_args(&["--background".into()]) == TaskbarSession::Replacement);
        assert!(TaskbarSession::from_args(&["--replace-native".into()]) == TaskbarSession::Replacement);
        assert!(TaskbarSession::from_args(&["--keep-native".into()]) == TaskbarSession::Preview);
    }
}

struct AppRuntime {
    display_topology: Option<String>,
    cfg: Config,
    persisted_cfg: Config,
    last_applied_cfg: Config,
    session: TaskbarSession,
    engine: Arc<RenderEngine>,
    hub: ServiceHub,
    telemetry_active: bool,
    telemetry_demand: services::telemetry::TelemetryDemand,
    index: Arc<Mutex<IndexStore>>,
    taskbar: Box<TaskbarManager>,
    self_tray: Option<AppTrayIcon>,
    qs: QuickSettingsFlyout,
    calendar: CalendarFlyout,
    notifications: NotificationFlyout,
    start_menu: StartMenuFlyout,
    launcher: LauncherFlyout,
    task_view: Option<Box<TaskViewFlyout>>,
    context_menu: ModernContextMenu,
    ime_switcher: ImeSwitcherFlyout,
    monitor_panel: MonitorPanelFlyout,
    active_tsf_menu_btn: Option<TsfLangBarButton>,
    last_qs_open_sent: bool,
    settings_win: SettingsWindow,
    shutting_down_for_restart: bool,
}

impl AppRuntime {
    fn apply_layout(&mut self, layout: &profiles::Layout) -> bool {
        if profiles::Layout::capture(&self.persisted_cfg) != *layout {
            let mut saved = self.persisted_cfg.clone();
            layout.apply_to(&mut saved);
            if !self.apply_persisted_snapshot(saved) {
                return false;
            }
        }
        layout.apply_to(&mut self.cfg);
        self.settings_win.sync_layout_baseline(layout);
        self.finish_persisted_commit();
        unsafe { apply_settings_side_effect(self, SettingsSideEffect::ConfigPreview) };
        self.settings_win.sync_theme(&self.cfg);
        if self.settings_win.visible && !self.settings_win.is_minimized() {
            self.settings_win.render_and_present(&self.engine, &self.cfg);
        }
        self.sync_telemetry_sampling();
        true
    }

    fn sync_display_layout(&mut self) {
        let Some(key) = profiles::topology_key(&enumerate_monitors()) else { return };
        if self.display_topology.as_ref() == Some(&key) { return; }
        self.settings_win.refresh_profile_displays(&self.engine, &self.cfg);
        match profiles::automatic_layout(&key) {
            Ok(Some(layout)) if !self.apply_layout(&layout) => return,
            Err(err) => {
                self.settings_win.set_save_error_and_redraw(Some(err), &self.engine, &self.cfg);
                return;
            }
            _ => {}
        }
        self.display_topology = Some(key);
    }

    fn effective_hide_native(&self) -> bool {
        self.session == TaskbarSession::Replacement && self.cfg.hide_native_taskbar
    }

    fn effective_hotkeys(&self) -> config::HotkeyConfig {
        if self.session != TaskbarSession::Replacement {
            return config::HotkeyConfig::default();
        }
        let mut hk = self.cfg.hotkeys.clone();
        hk.intercept_win_key = hk.intercept_win_key && self.cfg.custom_start_menu;
        hk.intercept_win_s = hk.intercept_win_s && self.cfg.custom_search;
        hk.intercept_win_tab = hk.intercept_win_tab && self.cfg.custom_task_view;
        hk
    }

    fn effective_taskbar_cfg(&self) -> Config {
        let mut c = self.cfg.clone();
        c.hide_native_taskbar = self.effective_hide_native();
        c
    }

    fn wants_win_key_wake(&self) -> bool {
        self.session == TaskbarSession::Replacement
            && ((self.cfg.auto_hide && self.cfg.auto_hide_wake_on_win_key)
                || self.cfg.fullscreen_avoidance)
            && self.taskbar.bars_active()
    }

    fn hotkey_target_monitor(&self) -> MonitorDesc {
        self.taskbar
            .active_fullscreen_monitor()
            .unwrap_or_else(Self::cursor_monitor)
    }

    fn handoff_focus_to_summoned_bar_if_needed(&mut self, from_hwnd: HWND, prefer_pt: Option<POINT>) {
        if let Some(bar_ov) = self.taskbar.fullscreen_summoned_overlay_hwnd(prefer_pt) {
            let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            if fg == from_hwnd
                || fg.0.is_null()
                || (!self.taskbar.is_bar_chrome_hwnd(fg) && from_hwnd.0.is_null())
            {
                let _ = self.taskbar.activate_bar_overlay(bar_ov);
            }
        }
    }

    fn handoff_focus_to_bar_under_cursor(&mut self, from_hwnd: HWND) -> bool {
        let mut pt = POINT::default();
        if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() } {
            if let Some(bar_ov) = self.taskbar.bar_overlay_hwnd_at_screen_point(pt) {
                self.taskbar.extend_fullscreen_transition_grace(Duration::from_millis(350));
                let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                if fg != bar_ov
                    && (fg == from_hwnd || fg.0.is_null() || !self.taskbar.is_bar_chrome_hwnd(fg))
                {
                    let _ = self.taskbar.activate_bar_overlay(bar_ov);
                }
                return true;
            }
        }
        false
    }

    fn sync_win_key_wake(&self) {
        let want = self.wants_win_key_wake();
        let prev = set_win_key_wake_enabled(want);
        if prev != want {
            sync_global_hotkey_hook(self.taskbar.main_hwnd, &self.effective_hotkeys());
            self.taskbar.sync_ime_watcher_flags();
        }
    }

    fn update_taskbar_config(&mut self) {
        let eff = self.effective_taskbar_cfg();
        self.taskbar.update_config(&eff);
        self.sync_win_key_wake();
        self.sync_telemetry_sampling();
    }

    fn sync_telemetry_sampling(&mut self) {
        let settings_mon_open = self.settings_win.visible
            && self.settings_win.active_tab() == SettingsTab::Monitor
            && !self.settings_win.is_minimized();
        let panel_open = self.monitor_panel.host.visible;
        let demand =
            services::telemetry::TelemetryDemand::from_config(&self.cfg, settings_mon_open, panel_open);
        if demand != self.telemetry_demand {
            self.telemetry_demand = demand;
            self.hub.send(ServiceCmd::SetTelemetryDemand(demand));
        }
        let active = (!self.cfg.sys_monitor_metrics.is_empty()
            && self.cfg.show_sys_monitor
            && self.taskbar.bars_active())
            || settings_mon_open
            || panel_open;
        if active != self.telemetry_active {
            self.telemetry_active = active;
            self.hub.send(ServiceCmd::SetTelemetryActive(active));
        }
    }

    fn self_tray_tooltip(&self) -> &'static str {
        let s = strings(Lang::resolve(self.cfg.language));
        if self.taskbar.is_native_taken_over() {
            s.tray_tip_active
        } else {
            s.tray_tip_standby
        }
    }

    fn sync_self_tray(&mut self) {
        let tip = self.self_tray_tooltip();
        if let Some(st) = &mut self.self_tray {
            let _ = st.sync(tip);
        } else {
            self.self_tray = AppTrayIcon::new(self.taskbar.main_hwnd, tip);
        }
    }

    fn refresh_taskbar_drawing_counts(&mut self) -> bool {
        let status = self.taskbar.native_drawing_status();
        self.settings_win.set_taskbar_drawing_status(status)
    }

    fn open_settings_window(&mut self, tab: SettingsTab) {
        self.hide_all_flyouts_except(0);
        self.taskbar.hide_tray_overflow();
        self.taskbar.clear_hover_and_tooltips();
        self.refresh_taskbar_drawing_counts();
        self.settings_win.set_preview_apps(self.taskbar.preview_icon_sources());
        self.settings_win.show_tab(&self.engine, &self.cfg, tab);
        self.taskbar
            .set_edge_trigger_preview(self.settings_win.active_edge_trigger_preview(&self.cfg));
        self.sync_telemetry_sampling();
    }

    fn show_self_tray_menu(&mut self) {
        let mut pt = POINT::default();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
        }
        self.hide_all_flyouts_except(0);
        self.taskbar.hide_tray_overflow();
        let mon = Self::monitor_for_point(pt);
        let align_bottom = pt.y >= (mon.bounds.top + mon.bounds.bottom) / 2;
        let s = strings(Lang::resolve(self.cfg.language));
        let panel_items = [
            (s.search_tooltip, "\u{E721}", FluentPanel::Search),
            (s.quick_settings_title, "\u{E713}", FluentPanel::QuickSettings),
            (s.menu_calendar, "\u{E787}", FluentPanel::Calendar),
            (s.tab_start_menu, "\u{E80F}", FluentPanel::Start),
            (s.notifications_title, "\u{EA8F}", FluentPanel::Notifications),
        ];
        let mut items = Vec::new();
        for (label, glyph, panel) in panel_items {
            items.push(ContextMenuEntry::Item {
                label: label.to_string(),
                icon: MenuIcon::Glyph(glyph),
                danger: false,
                checked: false,
                action: ContextMenuAction::OpenFluentPanel(panel, pt),
            });
        }
        items.push(ContextMenuEntry::Separator);
        items.push(ContextMenuEntry::Item {
            label: s.ctx_settings.to_string(),
            icon: MenuIcon::Glyph("\u{E713}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::OpenFluentSettings(self.settings_win.active_tab()),
        });
        if self.session == TaskbarSession::Replacement {
            items.push(ContextMenuEntry::Item {
                label: s.ctx_toggle_takeover.to_string(),
                icon: MenuIcon::Glyph("\u{E75C}"),
                danger: false,
                checked: self.taskbar.is_native_taken_over(),
                action: ContextMenuAction::ToggleNativeTakeover,
            });
        }
        items.push(ContextMenuEntry::Separator);
        items.push(ContextMenuEntry::Item {
            label: s.ctx_restart_batten.to_string(),
            icon: MenuIcon::Glyph("\u{E777}"),
            danger: false,
            checked: false,
            action: ContextMenuAction::RestartApp,
        });
        items.push(ContextMenuEntry::Item {
            label: s.ctx_exit_batten.to_string(),
            icon: MenuIcon::Glyph("\u{E7E8}"),
            danger: true,
            checked: false,
            action: ContextMenuAction::RestoreNativeAndExit,
        });
        self.show_context_menu(ContextMenuRequest {
            anchor: pt,
            align_bottom,
            items,
        });
    }

    fn cursor_monitor() -> MonitorDesc {
        let mut pt = POINT::default();
        let ok = unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() };
        if ok {
            Self::monitor_for_point(pt)
        } else {
            enumerate_monitors()
                .into_iter()
                .next()
                .unwrap_or_else(|| Self::monitor_for_point(POINT { x: 0, y: 0 }))
        }
    }

    fn request_restore_and_exit(&mut self) {
        if !self.taskbar.commit_native_takeover(false) {
            return;
        }
        services::stop_all_service_delivery();
        unsafe { PostQuitMessage(0) };
    }

    fn request_restart_app(&mut self) {
        if !self.taskbar.release_hosted_windows() {
            return;
        }
        if !native::restart_same_privilege_for_hwnd_with_flags(
            self.taskbar.main_hwnd,
            self.session.restart_flags(),
        ) {
            return;
        }
        // Keep current bars rendered & alive until the new instance sends WM_APP_HANDOFF_QUIT after warmup.
    }

    fn handle_handoff_quit(&mut self) {
        let _ = self.taskbar.release_hosted_windows();
        self.shutting_down_for_restart = true;
        services::stop_all_service_delivery();
        unsafe { PostQuitMessage(0) };
    }

    fn apply_update_package(
        &mut self,
        source_path: &std::path::Path,
        expected_sha256: Option<&str>,
        version_label: &str,
        is_installer: bool,
    ) {
        let Some(apply_guard) = services::updates::try_begin_apply_update() else {
            return;
        };
        let lang = Lang::resolve(self.cfg.language);
        let prev_status = self.settings_win.snapshot_update_status();
        self.settings_win.set_update_status_and_redraw(
            services::updates::UpdateStatus::Installing {
                version: version_label.to_string(),
            },
            &self.engine,
            &self.cfg,
        );

        let report_failure = |this: &mut AppRuntime, err_msg: String| {
            let next_status = if matches!(prev_status, services::updates::UpdateStatus::Ready { .. }) {
                prev_status
            } else {
                services::updates::UpdateStatus::Error {
                    message: err_msg.clone(),
                    checked_at: services::updates::local_md_hm_now(),
                }
            };
            this.settings_win
                .set_update_status_and_redraw(next_status, &this.engine, &this.cfg);
            this.settings_win
                .set_save_error_and_redraw(Some(err_msg), &this.engine, &this.cfg);
        };

        if is_installer {
            let check = std::fs::read(source_path)
                .map_err(|e| {
                    if lang == Lang::ZhCn {
                        format!("无法读取安装包：{e}")
                    } else {
                        format!("Could not read installer: {e}")
                    }
                })
                .and_then(|bytes| {
                    services::updates::validate_update_payload_bytes(&bytes, true)?;
                    if let Some(exp) = expected_sha256 {
                        if !services::updates::sha256_hex(&bytes).eq_ignore_ascii_case(exp) {
                            return Err(if lang == Lang::ZhCn {
                                "安装包校验和不匹配，请重新下载".to_string()
                            } else {
                                "Installer checksum mismatch; please download again".to_string()
                            });
                        }
                    }
                    Ok(())
                });
            if let Err(err) = check {
                report_failure(self, err);
                return;
            }
            if !self.taskbar.release_hosted_windows() {
                report_failure(
                    self,
                    if lang == Lang::ZhCn {
                        "无法释放当前托管的任务栏窗口，已取消安装".to_string()
                    } else {
                        "Could not release hosted taskbar windows".to_string()
                    },
                );
                return;
            }
            let mode_flag = if self.session == TaskbarSession::Preview {
                "--keep-native"
            } else {
                "--replace-native"
            };
            let priv_flag = if native::is_current_process_elevated() {
                ""
            } else {
                " --standard-user"
            };
            let installer_args = format!(
                "/P /UPDATE /R /ARGS=\"--updated --background {mode_flag}{priv_flag}\""
            );
            if native::launch_installer_same_privilege(source_path, &installer_args) {
                std::mem::forget(apply_guard);
                self.request_restore_and_exit();
            } else {
                report_failure(
                    self,
                    if lang == Lang::ZhCn {
                        "启动更新安装程序失败".to_string()
                    } else {
                        "Failed to launch update installer".to_string()
                    },
                );
            }
            return;
        }

        let target_exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                report_failure(self, format!("current_exe: {e}"));
                return;
            }
        };
        let swapped = match services::updates::prepare_and_swap_executable(
            source_path,
            expected_sha256,
            &target_exe,
            lang,
        ) {
            Ok(s) => s,
            Err(err) => {
                report_failure(self, err);
                return;
            }
        };

        if !self.taskbar.release_hosted_windows() {
            let _ = swapped.rollback();
            report_failure(
                self,
                if lang == Lang::ZhCn {
                    "无法释放任务栏窗口，已回滚到原版本".to_string()
                } else {
                    "Could not release taskbar windows; rolled back".to_string()
                },
            );
            return;
        }

        let flags = format!("{} --updated", self.session.restart_flags());
        if native::launch_exe_same_privilege_for_hwnd_with_flags(
            &swapped.target_exe,
            self.taskbar.main_hwnd,
            &flags,
        ) {
            // Inheriting the current token spawns the replacement seamlessly with zero extra UAC;
            // keep current bars alive until the new instance sends WM_APP_HANDOFF_QUIT after warmup.
            std::mem::forget(apply_guard);
        } else {
            let _ = swapped.rollback();
            report_failure(
                self,
                if lang == Lang::ZhCn {
                    "启动新版本进程失败，已自动回滚到当前版本".to_string()
                } else {
                    "Failed to start new version; rolled back to previous executable".to_string()
                },
            );
        }
    }

    fn apply_persisted_snapshot(&mut self, next: Config) -> bool {
        if let Err(e) = next.save() {
            eprintln!("[Batten] persist config field failed: {e}");
            self.settings_win
                .set_save_error_and_redraw(Some(e.to_string()), &self.engine, &self.cfg);
            return false;
        }
        self.persisted_cfg = next;
        true
    }

    fn finish_persisted_commit(&mut self) {
        self.settings_win.sync_external_saved(&self.persisted_cfg);
        self.settings_win
            .set_save_error_and_redraw(None, &self.engine, &self.cfg);
    }

    fn format_takeover_error_msg(&self, detail: Option<&str>) -> String {
        let lang = Lang::resolve(self.cfg.language);
        let reason = detail.filter(|s| !s.is_empty()).unwrap_or("unknown");
        if lang == Lang::ZhCn {
            format!("无法接管并隐藏 Windows 原生任务栏（{reason}），已自动恢复原生状态。")
        } else {
            format!("Failed to take over and hide the Windows taskbar ({reason}); native taskbar restored.")
        }
    }

    fn commit_persisted_field(&mut self, mut mutate: impl FnMut(&mut Config)) -> bool {
        let mut next = self.persisted_cfg.clone();
        mutate(&mut next);
        if !self.apply_persisted_snapshot(next) {
            return false;
        }
        mutate(&mut self.cfg);
        mutate(&mut self.last_applied_cfg);
        self.finish_persisted_commit();
        true
    }

    fn commit_persisted_field_and_sync(
        &mut self,
        mutate_saved: impl FnOnce(&mut Config),
        mut sync_target: impl FnMut(&Config, &mut Config),
    ) -> bool {
        let mut next = self.persisted_cfg.clone();
        mutate_saved(&mut next);
        if !self.apply_persisted_snapshot(next) {
            return false;
        }
        sync_target(&self.persisted_cfg, &mut self.cfg);
        sync_target(&self.persisted_cfg, &mut self.last_applied_cfg);
        self.finish_persisted_commit();
        true
    }

    fn commit_tray_mutation(
        &mut self,
        reg_ids: Vec<String>,
        mutate_saved: impl FnOnce(&mut Config),
        write_native: impl FnOnce(&TaskbarManager) -> NativeTrayWriteResult,
    ) -> bool {
        let prev_saved = self.persisted_cfg.clone();
        let sync_tray = |src: &Config, dst: &mut Config| {
            dst.pinned_tray_apps = src.pinned_tray_apps.clone();
            dst.hidden_tray_apps = src.hidden_tray_apps.clone();
            dst.tray_order = src.tray_order.clone();
        };
        if !self.commit_persisted_field_and_sync(mutate_saved, sync_tray) {
            self.taskbar.sync_tray_config(&self.persisted_cfg);
            return false;
        }
        let reg_backup = self.taskbar.snapshot_native_tray_reg_for_ids(&reg_ids);
        let write_res = if reg_backup.is_complete() {
            write_native(&self.taskbar)
        } else {
            NativeTrayWriteResult::WriteFailed
        };
        if !reg_backup.is_complete() || write_res.is_failure() {
            let reg_restored = reg_backup.is_complete() && self.taskbar.restore_native_tray_reg(&reg_backup);
            sync_tray(&prev_saved, &mut self.persisted_cfg);
            let reason = if !reg_backup.is_complete() {
                "原生托盘注册表快照读取不完整，已撤销本次托盘更改"
            } else if reg_restored {
                "原生托盘注册表写入失败，已回滚注册表并撤销本次托盘更改"
            } else {
                "原生托盘注册表写入失败，且注册表回滚未完全确认"
            };
            let err_msg = match self.persisted_cfg.save() {
                Ok(()) => reason.to_string(),
                Err(e) => format!("{reason}；配置回滚保存失败: {e}"),
            };
            sync_tray(&self.persisted_cfg, &mut self.cfg);
            sync_tray(&self.persisted_cfg, &mut self.last_applied_cfg);
            self.settings_win.sync_external_saved(&self.persisted_cfg);
            self.settings_win
                .set_save_error_and_redraw(Some(err_msg), &self.engine, &self.cfg);
            if !reg_restored {
                self.taskbar.resync_native_tray_from_registry();
            } else {
                self.taskbar.sync_tray_config(&self.persisted_cfg);
            }
            return false;
        }
        self.taskbar.sync_tray_config(&self.cfg);
        true
    }
}

enum DeferredUiEvent {
    Popup(usize, PopupEvent),
    Settings(SettingsEv),
}

thread_local! {
    static RUNTIME: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
    static DEFERRED_EVENTS: RefCell<VecDeque<DeferredUiEvent>> = const { RefCell::new(VecDeque::new()) };
}

const TAG_QS: usize = 1;
const TAG_CAL: usize = 2;
const TAG_NOTIF: usize = 3;
const TAG_START: usize = 4;
const TAG_LAUNCH: usize = 5;
const TAG_CTX: usize = 6;
const TAG_IME_SWITCHER: usize = 7;
const TAG_MON_PANEL: usize = 8;
const TAG_CTX_SUB: usize = 9;

unsafe fn handle_popup_event_inner(app: &mut AppRuntime, tag: usize, ev: PopupEvent) {
    let is_deact = matches!(ev, PopupEvent::Deactivate);
    let is_escape = matches!(
        ev,
        PopupEvent::KeyDown(vk)
            if vk == windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0
    );
    let popup_hwnd = match tag {
        TAG_QS => app.qs.host.hwnd,
        TAG_CAL => app.calendar.host.hwnd,
        TAG_NOTIF => app.notifications.host.hwnd,
        TAG_START => app.start_menu.host.hwnd,
        TAG_LAUNCH => app.launcher.host.hwnd,
        TAG_CTX => app.context_menu.host.hwnd,
        TAG_CTX_SUB => app.context_menu.sub_host.hwnd,
        TAG_IME_SWITCHER => app.ime_switcher.host.hwnd,
        TAG_MON_PANEL => app.monitor_panel.host.hwnd,
        _ => HWND::default(),
    };
    let switching_ctx_sibling = (tag == TAG_CTX
        && app.context_menu.sub_host.visible
        && cursor_inside_hwnd(app.context_menu.sub_host.hwnd))
        || (tag == TAG_CTX_SUB
            && app.context_menu.host.visible
            && cursor_inside_hwnd(app.context_menu.host.hwnd));
    if is_deact && !popup_hwnd.0.is_null() && !switching_ctx_sibling {
        let _ = app.handoff_focus_to_bar_under_cursor(popup_hwnd);
    } else if is_escape && !popup_hwnd.0.is_null() {
        app.handoff_focus_to_summoned_bar_if_needed(popup_hwnd, None);
    }

    match tag {
        TAG_QS => {
            let sys = app.hub.snapshot();
            let eff = app.qs.handle_event(ev, &app.engine, &app.cfg, &sys, &app.hub);
            if is_deact && !app.qs.host.visible {
                app.qs.host.mark_deactivated();
            }
            match eff {
                QsSideEffect::None => {}
                QsSideEffect::OpenFluentSettings => {
                    app.refresh_taskbar_drawing_counts();
                    app.settings_win.set_preview_apps(app.taskbar.preview_icon_sources());
                    app.settings_win.show(&app.engine, &app.cfg);
                }
                QsSideEffect::ToggleDnd => {
                    let target = !app.persisted_cfg.dnd_enabled;
                    if app.commit_persisted_field(|c| c.dnd_enabled = target) {
                        app.taskbar.sync_dnd_enabled(app.cfg.dnd_enabled);
                        app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
                    }
                }
                QsSideEffect::TileOp(op) => {
                    let apply_tile_op = |tiles: &mut Vec<config::QuickTileKind>| match &op {
                        QsTileOp::Add(k) => {
                            if !tiles.contains(k) {
                                tiles.push(*k);
                            }
                        }
                        QsTileOp::Remove(k) => {
                            if tiles.len() > 1 {
                                tiles.retain(|t| t != k);
                            }
                        }
                        QsTileOp::Move(k, dir) => {
                            if let Some(pos) = tiles.iter().position(|t| t == k) {
                                let dst = pos as i32 + dir;
                                if dst >= 0 && (dst as usize) < tiles.len() {
                                    tiles.swap(pos, dst as usize);
                                }
                            }
                        }
                        QsTileOp::Reorder(from, to) => {
                            if *from < tiles.len() && *to < tiles.len() && from != to {
                                let moved = tiles.remove(*from);
                                tiles.insert(*to, moved);
                            }
                        }
                        QsTileOp::Reset => {
                            *tiles = Config::default().quick_tiles;
                        }
                    };
                    let _ = app.commit_persisted_field_and_sync(
                        |c| apply_tile_op(&mut c.quick_tiles),
                        |src, dst| dst.quick_tiles = src.quick_tiles.clone(),
                    );
                    app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
                }
            }
        }
        TAG_CAL => {
            if is_deact {
                let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                if app.context_menu.is_visible() || app.context_menu.owns_hwnd(fg) {
                    return;
                }
            }
            let eff = app.calendar.handle_event(ev, &app.engine, &app.cfg);
            if is_deact && !app.calendar.host.visible {
                app.calendar.host.mark_deactivated();
            }
            match eff {
                flyouts::calendar::CalendarSideEffect::None => {}
                flyouts::calendar::CalendarSideEffect::ShowContextMenu(req) => {
                    app.show_context_menu(req);
                }
            }
        }
        TAG_NOTIF => {
            if is_deact {
                let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                if app.context_menu.is_visible() || app.context_menu.owns_hwnd(fg) {
                    return;
                }
            }
            let sys = app.hub.snapshot();
            let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
            let eff = app.notifications.handle_event(ev, &app.engine, &app.cfg, &sys, &idx, &app.hub);
            if is_deact && !app.notifications.host.visible {
                app.notifications.host.mark_deactivated();
            }
            match eff {
                NotifAction::None => {}
                NotifAction::ToggleDnd => {
                    let target = !app.persisted_cfg.dnd_enabled;
                    if app.commit_persisted_field(|c| c.dnd_enabled = target) {
                        app.taskbar.sync_dnd_enabled(app.cfg.dnd_enabled);
                        app.notifications.redraw_if_visible(&app.engine, &app.cfg, &sys, &idx);
                        app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
                    }
                }
                NotifAction::ActivateApp { item, from_history } => {
                    let tray_icons = app.taskbar.tray_snapshot();
                    services::notifications::allow_foreground_for_notification_app(&item, &tray_icons);
                    if !from_history {
                        app.hub.dismiss_notification_now(item.id);
                        let updated_sys = app.hub.snapshot();
                        app.taskbar.update_system_state(updated_sys);
                    }
                    app.notifications.host.hide();
                    services::notifications::activate_notification_item(&item, tray_icons, idx);
                }
                NotifAction::ShowContextMenu(req) => app.show_context_menu(req),
            }
        }
        TAG_START => {
            if is_deact {
                let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                if app.context_menu.is_visible() || app.context_menu.owns_hwnd(fg) {
                    return;
                }
            }
            let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
            let eff = app.start_menu.handle_event(ev, &app.engine, &app.cfg, &idx, &app.taskbar.pinned);
            if is_deact && !app.start_menu.host.visible {
                app.start_menu.host.mark_deactivated();
            }
            match eff {
                StartSideEffect::None => {}
                StartSideEffect::OpenSettings => {
                    app.refresh_taskbar_drawing_counts();
                    app.settings_win.set_preview_apps(app.taskbar.preview_icon_sources());
                    app.settings_win.show(&app.engine, &app.cfg);
                }
                StartSideEffect::ToggleGridList => {
                    let target = !app.persisted_cfg.start_all_apps_grid;
                    let _ = app.commit_persisted_field(|c| c.start_all_apps_grid = target);
                    app.start_menu.render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned);
                    app.start_menu.present_after_render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned, false, false);
                }
                StartSideEffect::PinnedItemsChanged(items) => {
                    let _ = app.commit_persisted_field(|c| {
                        c.start_pinned_items = items.clone();
                        c.start_pinned_customized = true;
                    });
                    app.start_menu.render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned);
                    app.start_menu.present_after_render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned, false, false);
                }
                StartSideEffect::ShowContextMenu(req) => app.show_context_menu(req),
                StartSideEffect::Power(action) => {
                    native::power::request(action, Lang::resolve(app.cfg.language));
                }
            }
        }
        TAG_LAUNCH => {
            let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
            app.launcher.handle_event(ev, &app.engine, &app.cfg, &idx);
            if is_deact && !app.launcher.host.visible {
                app.launcher.host.mark_deactivated();
            }
        }
        TAG_CTX | TAG_CTX_SUB => {
            let eff = if tag == TAG_CTX_SUB {
                app.context_menu.handle_sub_event(ev, &app.engine, &app.cfg)
            } else {
                app.context_menu.handle_event(ev, &app.engine, &app.cfg)
            };
            if is_deact && !app.context_menu.is_visible() {
                app.context_menu.host.mark_deactivated();
            }
            match eff {
                ContextMenuSideEffect::None => {}
                ContextMenuSideEffect::Execute(act) => app.execute_context_action(act),
                ContextMenuSideEffect::Dismissed => {
                    app.active_tsf_menu_btn = None;
                    let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                    let in_start = cursor_inside_hwnd(app.start_menu.host.hwnd);
                    if app.start_menu.host.visible && fg != app.start_menu.host.hwnd && !in_start {
                        app.start_menu.host.hide();
                    }
                    let in_notif = cursor_inside_hwnd(app.notifications.host.hwnd);
                    if app.notifications.host.visible && fg != app.notifications.host.hwnd && !in_notif {
                        app.notifications.host.hide();
                    }
                    let in_cal = cursor_inside_hwnd(app.calendar.host.hwnd);
                    if app.calendar.host.visible && fg != app.calendar.host.hwnd && !in_cal {
                        app.calendar.host.hide();
                    }
                    if let Some(ref mut tv) = app.task_view {
                        if tv.visible && !tv.owns_hwnd(fg) && !tv.cursor_inside_any_pane() {
                            tv.hide();
                        }
                    }
                }
            }
        }
        TAG_IME_SWITCHER => {
            if let Some(prof) = app.ime_switcher.handle_event(ev, &app.engine, &app.cfg) {
                activate_ime_profile_by_ref(&prof);
                app.taskbar.refresh_ime_status();
            }
        }
        TAG_MON_PANEL => {
            let sys = app.hub.snapshot();
            let eff = app.monitor_panel.handle_event(ev, &app.engine, &app.cfg, &sys);
            if is_deact && !app.monitor_panel.host.visible {
                app.monitor_panel.host.mark_deactivated();
            }
            match eff {
                MonitorPanelSideEffect::None => {}
                MonitorPanelSideEffect::SetLayout(layout) => {
                    if app.commit_persisted_field(|c| c.sys_monitor_layout = layout) {
                        app.update_taskbar_config();
                        app.monitor_panel.redraw_if_visible(&app.engine, &app.cfg, &sys);
                        if app.settings_win.visible && !app.settings_win.is_minimized() {
                            app.settings_win.render_and_present(&app.engine, &app.cfg);
                        }
                    }
                }
                MonitorPanelSideEffect::ToggleMetric(mk) => {
                    if app.commit_persisted_field(|c| {
                        taskbar::monitor::toggle_metric_grouped(&mut c.sys_monitor_metrics, mk);
                    }) {
                        app.update_taskbar_config();
                        app.monitor_panel.redraw_if_visible(&app.engine, &app.cfg, &sys);
                        if app.settings_win.visible && !app.settings_win.is_minimized() {
                            app.settings_win.render_and_present(&app.engine, &app.cfg);
                        }
                    }
                }
                MonitorPanelSideEffect::OpenSettings => {
                    app.monitor_panel.host.hide();
                    app.open_settings_window(SettingsTab::Monitor);
                }
                MonitorPanelSideEffect::OpenTaskManager => {
                    app.monitor_panel.host.hide();
                    shell_open("taskmgr.exe", None);
                }
                MonitorPanelSideEffect::HideMonitor => {
                    app.monitor_panel.host.hide();
                    if app.commit_persisted_field(|c| c.show_sys_monitor = false) {
                        app.update_taskbar_config();
                        if app.settings_win.visible && !app.settings_win.is_minimized() {
                            app.settings_win.render_and_present(&app.engine, &app.cfg);
                        }
                    }
                }
            }
            app.sync_telemetry_sampling();
        }
        _ => {}
    }

    app.sync_open_flyouts_to_taskbar();
}

unsafe fn handle_settings_event_inner(app: &mut AppRuntime, ev: SettingsEv) {
    let eff = app.settings_win.handle_event(ev, &app.engine, &mut app.cfg);
    app.taskbar
        .set_edge_trigger_preview(app.settings_win.active_edge_trigger_preview(&app.cfg));
    apply_settings_side_effect(app, eff);
}

unsafe fn apply_settings_side_effect(app: &mut AppRuntime, eff: SettingsSideEffect) {
    match eff {
        SettingsSideEffect::ApplyProfile(layout) => {
            let ok = app.apply_layout(&layout);
            app.settings_win.profile_applied(ok, &app.engine, &app.cfg);
        }
        SettingsSideEffect::RefreshComponents => {
            let rows = app.taskbar.component_inventory();
            app.settings_win.set_component_inventory(rows, None, &app.engine, &app.cfg);
        }
        SettingsSideEffect::ToggleComponent(key, enabled) => {
            let saved = app.commit_persisted_field(|cfg| {
                cfg.disabled_taskbar_components.retain(|k| k != &key);
                if !enabled { cfg.disabled_taskbar_components.push(key.clone()); }
            });
            let result = if saved {
                app.taskbar.sync_disabled_components(&app.cfg.disabled_taskbar_components);
                Ok(())
            } else {
                Err(if Lang::resolve(app.cfg.language) == Lang::ZhCn {
                    "组件管理设置保存失败".to_owned()
                } else {
                    "Could not save component preferences".to_owned()
                })
            };
            let rows = app.taskbar.component_inventory();
            app.settings_win.set_component_inventory(rows, Some(result), &app.engine, &app.cfg);
        }
        SettingsSideEffect::None => {}
        SettingsSideEffect::ConfigPreview
        | SettingsSideEffect::ConfigSaved
        | SettingsSideEffect::PartialSaved(_) => {
            match eff {
                SettingsSideEffect::ConfigSaved => {
                    app.persisted_cfg = app.cfg.clone();
                }
                SettingsSideEffect::PartialSaved(committed) => {
                    app.persisted_cfg = committed;
                }
                _ => {}
            }
            let prev = &app.last_applied_cfg;
            let hotkeys_changed = app.cfg.hotkeys != prev.hotkeys;
            let custom_start_changed = app.cfg.custom_start_menu != prev.custom_start_menu
                || app.cfg.custom_search != prev.custom_search
                || app.cfg.custom_task_view != prev.custom_task_view;
            let hide_native_changed = app.cfg.hide_native_taskbar != prev.hide_native_taskbar;
            let theme_mode_changed = app.cfg.theme_mode != prev.theme_mode;
            let dnd_changed = app.cfg.dnd_enabled != prev.dnd_enabled;
            let components_changed = app.cfg.disabled_taskbar_components != prev.disabled_taskbar_components;
            let lang_changed = app.cfg.language != prev.language;
            let taskbar_changed = lang_changed
                || custom_start_changed
                || app.cfg.ime_order != prev.ime_order
                || app.cfg.show_clock_seconds != prev.show_clock_seconds
                || app.cfg.bar_style != prev.bar_style
                || app.cfg.bar_edge != prev.bar_edge
                || app.cfg.icon_align != prev.icon_align
                || app.cfg.theme_mode != prev.theme_mode
                || app.cfg.material != prev.material
                || (app.cfg.glass_opacity - prev.glass_opacity).abs() > 0.001
                || (app.cfg.glass_blur - prev.glass_blur).abs() > 0.005
                || (app.cfg.glass_refraction - prev.glass_refraction).abs() > 0.005
                || app.cfg.glass_tint != prev.glass_tint
                || app.cfg.liquid_specular != prev.liquid_specular
                || (app.cfg.mica_tint_strength - prev.mica_tint_strength).abs() > 0.001
                || app.cfg.solid_color_preset != prev.solid_color_preset
                || app.cfg.bar_height != prev.bar_height
                || (app.cfg.icon_size - prev.icon_size).abs() > 0.01
                || (app.cfg.icon_gap - prev.icon_gap).abs() > 0.01
                || (app.cfg.tray_outer_gap - prev.tray_outer_gap).abs() > 0.01
                || (app.cfg.tray_inner_gap - prev.tray_inner_gap).abs() > 0.01
                || app.cfg.dock_auto_width != prev.dock_auto_width
                || (app.cfg.dock_corner_radius - prev.dock_corner_radius).abs() > 0.01
                || (app.cfg.dock_margin - prev.dock_margin).abs() > 0.01
                || (app.cfg.dock_padding - prev.dock_padding).abs() > 0.01
                || (app.cfg.dock_shadow_strength - prev.dock_shadow_strength).abs() > 0.005
                || (app.cfg.dock_highlight_strength - prev.dock_highlight_strength).abs() > 0.005
                || app.cfg.magnification_enabled != prev.magnification_enabled
                || app.cfg.dock_anim_preset != prev.dock_anim_preset
                || (app.cfg.max_zoom_scale - prev.max_zoom_scale).abs() > 0.005
                || (app.cfg.zoom_radius - prev.zoom_radius).abs() > 0.1
                || (app.cfg.spring_response - prev.spring_response).abs() > 0.002
                || (app.cfg.spring_bounce - prev.spring_bounce).abs() > 0.002
                || app.cfg.hover_bounce_enabled != prev.hover_bounce_enabled
                || app.cfg.hover_bounce_delay_ms != prev.hover_bounce_delay_ms
                || (app.cfg.hover_bounce_height - prev.hover_bounce_height).abs() > 0.05
                || app.cfg.window_anim_style != prev.window_anim_style
                || app.cfg.animations_enabled != prev.animations_enabled
                || app.cfg.launch_bounce != prev.launch_bounce
                || app.cfg.show_thumbnails != prev.show_thumbnails
                || app.cfg.aero_peek_enabled != prev.aero_peek_enabled
                || app.cfg.thumb_hover_delay_ms != prev.thumb_hover_delay_ms
                || app.cfg.taskbar_middle_click != prev.taskbar_middle_click
                || app.cfg.middle_click_thumb_close != prev.middle_click_thumb_close
                || app.cfg.middle_click_qs_mute != prev.middle_click_qs_mute
                || app.cfg.scroll_volume_enabled != prev.scroll_volume_enabled
                || app.cfg.fullscreen_avoidance != prev.fullscreen_avoidance
                || app.cfg.auto_hide != prev.auto_hide
                || app.cfg.auto_hide_wake_on_win_key != prev.auto_hide_wake_on_win_key
                || app.cfg.auto_hide_trigger_px != prev.auto_hide_trigger_px
                || app.cfg.auto_hide_show_delay_ms != prev.auto_hide_show_delay_ms
                || app.cfg.auto_hide_hide_delay_ms != prev.auto_hide_hide_delay_ms
                || app.cfg.auto_hide_excluded_apps != prev.auto_hide_excluded_apps
                || hide_native_changed
                || app.cfg.clock_time_format != prev.clock_time_format
                || app.cfg.clock_date_format != prev.clock_date_format
                || app.cfg.clock_show_date != prev.clock_show_date
                || app.cfg.clock_single_line != prev.clock_single_line
                || app.cfg.calendar_panel_layout != prev.calendar_panel_layout
                || app.cfg.calendar_show_clock_header != prev.calendar_show_clock_header
                || app.cfg.calendar_show_analog_clock != prev.calendar_show_analog_clock
                || app.cfg.calendar_week_start != prev.calendar_week_start
                || app.cfg.calendar_month_mode != prev.calendar_month_mode
                || app.cfg.calendar_show_week_numbers != prev.calendar_show_week_numbers
                || app.cfg.calendar_highlight_weekends != prev.calendar_highlight_weekends
                || app.cfg.calendar_show_holidays != prev.calendar_show_holidays
                || app.cfg.calendar_show_lunar != prev.calendar_show_lunar
                || app.cfg.notif_badge_style != prev.notif_badge_style
                || app.cfg.notif_panel_width != prev.notif_panel_width
                || app.cfg.notif_group_by_app != prev.notif_group_by_app
                || app.cfg.notif_expand_groups_default != prev.notif_expand_groups_default
                || app.cfg.notif_show_images != prev.notif_show_images
                || app.cfg.start_all_apps_grid != prev.start_all_apps_grid
                || app.cfg.start_menu_layout != prev.start_menu_layout
                || app.cfg.start_pinned_cols != prev.start_pinned_cols
                || app.cfg.start_pinned_rows != prev.start_pinned_rows
                || app.cfg.start_show_recent != prev.start_show_recent
                || app.cfg.start_show_footer_folders != prev.start_show_footer_folders
                || app.cfg.start_highlight_new_apps != prev.start_highlight_new_apps
                || app.cfg.start_new_app_days != prev.start_new_app_days
                || app.cfg.start_show_recent_files != prev.start_show_recent_files
                || app.cfg.start_default_all_apps != prev.start_default_all_apps
                || app.cfg.start_show_search_bar != prev.start_show_search_bar
                || app.cfg.start_show_account_name != prev.start_show_account_name
                || app.cfg.show_bar_search != prev.show_bar_search
                || app.cfg.show_bar_task_view != prev.show_bar_task_view
                || app.cfg.task_view_scope != prev.task_view_scope
                || app.cfg.tray_overflow_layout != prev.tray_overflow_layout
                || app.cfg.tray_overflow_fixed_count != prev.tray_overflow_fixed_count
                || app.cfg.tray_overflow_scrollable != prev.tray_overflow_scrollable
                || app.cfg.show_bar_wifi != prev.show_bar_wifi
                || app.cfg.show_bar_bluetooth != prev.show_bar_bluetooth
                || app.cfg.show_bar_volume != prev.show_bar_volume
                || app.cfg.show_bar_battery != prev.show_bar_battery
                || app.cfg.show_bar_ime != prev.show_bar_ime
                || app.cfg.show_disabled_imes != prev.show_disabled_imes
                || app.cfg.show_bar_notifications != prev.show_bar_notifications
                || app.cfg.show_sys_monitor != prev.show_sys_monitor
                || app.cfg.sys_monitor_metrics != prev.sys_monitor_metrics
                || app.cfg.sys_monitor_layout != prev.sys_monitor_layout
                || app.cfg.sys_monitor_colored != prev.sys_monitor_colored
                || app.cfg.sys_monitor_high_alert != prev.sys_monitor_high_alert
                || app.cfg.sys_monitor_high_threshold != prev.sys_monitor_high_threshold
                || app.cfg.sys_monitor_net_bits != prev.sys_monitor_net_bits
                || app.cfg.sys_monitor_interval_ms != prev.sys_monitor_interval_ms
                || app.cfg.dnd_enabled != prev.dnd_enabled
                || app.cfg.multi_monitor_mode != prev.multi_monitor_mode
                || app.cfg.window_scope != prev.window_scope
                || app.cfg.overflow_mode != prev.overflow_mode
                || app.cfg.search_scope != prev.search_scope
                || app.cfg.task_view_scope != prev.task_view_scope
                || app.cfg.tray_scope != prev.tray_scope
                || app.cfg.sys_monitor_scope != prev.sys_monitor_scope
                || app.cfg.ime_scope != prev.ime_scope
                || app.cfg.qs_scope != prev.qs_scope
                || app.cfg.clock_scope != prev.clock_scope
                || app.cfg.notif_scope != prev.notif_scope
                || app.cfg.show_desktop_scope != prev.show_desktop_scope;

            if theme_mode_changed {
                native::refresh_system_dark_mode();
            }
            if hide_native_changed {
                let want = app.effective_hide_native();
                if want != app.taskbar.is_native_taken_over() {
                    if !app.taskbar.commit_native_takeover(want) {
                        app.cfg.hide_native_taskbar = app.taskbar.is_native_taken_over();
                        let detail = app.taskbar.last_takeover_error().map(str::to_string);
                        let msg = app.format_takeover_error_msg(detail.as_deref());
                        app.settings_win
                            .set_save_error_and_redraw(Some(msg), &app.engine, &app.cfg);
                    } else {
                        app.settings_win
                            .set_save_error_and_redraw(None, &app.engine, &app.cfg);
                        if want && (app.cfg.bar_style == BarStyle::FloatingDock || app.cfg.auto_hide) {
                            app.taskbar.schedule_workarea_release_refit();
                        }
                    }
                }
            }
            if app.cfg.sys_monitor_interval_ms != prev.sys_monitor_interval_ms {
                app.hub.send(ServiceCmd::SetTelemetryInterval(app.cfg.sys_monitor_interval_ms));
            }
            if components_changed {
                app.taskbar.sync_disabled_components(&app.cfg.disabled_taskbar_components);
            }
            if taskbar_changed {
                app.update_taskbar_config();
                app.taskbar.refresh_popups_theme();
                app.context_menu.refresh_theme_if_visible(&app.engine, &app.cfg);
            }
            if hotkeys_changed || custom_start_changed || hide_native_changed {
                let _ = set_win_key_wake_enabled(app.wants_win_key_wake());
                let effective_hk = app.effective_hotkeys();
                sync_global_hotkey_hook(app.taskbar.main_hwnd, &effective_hk);
                app.taskbar.sync_ime_watcher_flags();
            } else {
                app.sync_win_key_wake();
            }
            if hide_native_changed || lang_changed {
                app.sync_self_tray();
            }
            let sys = app.hub.snapshot();
            if dnd_changed {
                app.taskbar.sync_dnd_enabled(app.cfg.dnd_enabled);
            }
            if app.settings_win.visible && app.settings_win.active_tab() == SettingsTab::Monitor {
                app.settings_win.set_live_system_state(sys.clone());
            }
            app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
            app.calendar.tick_clock(&app.engine, &app.cfg);
            if app.calendar.host.visible {
                app.calendar.render(&app.engine, &app.cfg);
                let _ = app.calendar.host.try_present_and_show(false, false);
            }
            if app.notifications.host.visible {
                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                app.notifications.redraw_if_visible(&app.engine, &app.cfg, &sys, &idx);
            }
            if app.start_menu.host.visible {
                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                app.start_menu.render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned);
                app.start_menu.present_after_render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned, false, false);
            }
            app.last_applied_cfg = app.cfg.clone();
        }
        SettingsSideEffect::ResyncNativeTray => {
            if app.commit_persisted_field(|c| {
                c.pinned_tray_apps.clear();
                c.hidden_tray_apps.clear();
                c.tray_order.clear();
            }) {
                app.taskbar.sync_tray_config(&app.cfg);
                app.taskbar.resync_native_tray_from_registry();
            } else {
                app.taskbar.sync_tray_config(&app.persisted_cfg);
            }
        }
        SettingsSideEffect::SetRunAsAdmin(want_admin) => {
            if !app.taskbar.release_hosted_windows() {
                return;
            }
            let prev_pref = app.persisted_cfg.run_as_admin;
            if !app.commit_persisted_field(|c| c.run_as_admin = want_admin) {
                return;
            }
            let extra_flags = app.session.restart_flags();
            let ok = if want_admin {
                crate::native::restart_as_admin_for_hwnd_with_flags(app.taskbar.main_hwnd, extra_flags)
            } else {
                crate::native::restart_as_standard_user_for_hwnd_with_flags(
                    app.taskbar.main_hwnd,
                    extra_flags,
                )
            };
            if ok {
                // Keep current bars visible until the new process sends WM_APP_HANDOFF_QUIT after warmup.
            } else {
                let rollback_ok = app.commit_persisted_field(|c| c.run_as_admin = prev_pref);
                let lang = Lang::resolve(app.cfg.language);
                let base_msg = if lang == Lang::ZhCn {
                    if want_admin {
                        "管理员权限重启已取消或提权失败，当前仍以标准权限运行".to_string()
                    } else {
                        "以标准权限重启失败，当前仍以管理员权限运行".to_string()
                    }
                } else if want_admin {
                    "Elevated restart was cancelled or failed; continuing with standard privileges".to_string()
                } else {
                    "Failed to restart as standard user; continuing elevated".to_string()
                };
                let msg = if !rollback_ok {
                    if let Some(save_err) = app.settings_win.save_error_msg().filter(|s| !s.is_empty()) {
                        format!("{base_msg} ({save_err})")
                    } else {
                        base_msg
                    }
                } else {
                    base_msg
                };
                app.settings_win
                    .set_save_error_and_redraw(Some(msg), &app.engine, &app.cfg);
            }
        }
        SettingsSideEffect::ImeProfilesChanged => {
            app.taskbar.refresh_ime_status();
        }
        SettingsSideEffect::InstallStagedUpdate => {
            if let services::updates::UpdateStatus::Ready {
                info,
                staged_path,
                sha256,
                ..
            } = app.settings_win.snapshot_update_status()
            {
                let is_inst = services::updates::is_installer_asset_name(&info.asset_name);
                app.apply_update_package(&staged_path, Some(&sha256), &info.tag_name, is_inst);
            }
        }
        SettingsSideEffect::PickAndInstallLocalUpdate => {
            let zh = Lang::resolve(app.cfg.language) == Lang::ZhCn;
            if let Some(path) = native::pick_update_exe_file(app.settings_win.hwnd, zh) {
                let file_name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("batten.exe")
                    .to_string();
                let is_inst = services::updates::is_installer_asset_name(&file_name);
                app.apply_update_package(&path, None, &file_name, is_inst);
            }
        }
        SettingsSideEffect::RestartApp => {
            app.request_restart_app();
        }
        SettingsSideEffect::RestoreAndExit => {
            app.request_restore_and_exit();
        }
    }
}

unsafe fn drain_deferred_events() {
    loop {
        let mut deferred = DEFERRED_EVENTS.with(|q| q.borrow_mut().pop_front());
        if deferred.is_none() {
            break;
        }
        RUNTIME.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    if let Some(ev) = deferred.take() {
                        match ev {
                            DeferredUiEvent::Popup(tag, pev) => handle_popup_event_inner(app, tag, pev),
                            DeferredUiEvent::Settings(sev) => handle_settings_event_inner(app, sev),
                        }
                    }
                }
            }
        });
        if let Some(ev) = deferred {
            DEFERRED_EVENTS.with(|q| q.borrow_mut().push_front(ev));
            break;
        }
    }
}

unsafe fn on_popup_event(tag: usize, ev: PopupEvent) {
    let mut deferred = Some(ev);
    RUNTIME.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(app) = guard.as_mut() {
                if let Some(e) = deferred.take() {
                    handle_popup_event_inner(app, tag, e);
                }
            }
        }
    });
    if let Some(e) = deferred {
        DEFERRED_EVENTS.with(|q| q.borrow_mut().push_back(DeferredUiEvent::Popup(tag, e)));
    } else {
        drain_deferred_events();
    }
}

unsafe fn on_settings_event(_tag: usize, ev: SettingsEv) {
    let mut deferred = Some(ev);
    RUNTIME.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(app) = guard.as_mut() {
                if let Some(e) = deferred.take() {
                    handle_settings_event_inner(app, e);
                }
            }
        }
    });
    if let Some(e) = deferred {
        DEFERRED_EVENTS.with(|q| q.borrow_mut().push_back(DeferredUiEvent::Settings(e)));
    } else {
        drain_deferred_events();
    }
}

unsafe fn cursor_inside_hwnd(hwnd: windows::Win32::Foundation::HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut pt = POINT::default();
    let mut rc = windows::Win32::Foundation::RECT::default();
    windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok()
        && windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rc).is_ok()
        && pt.x >= rc.left
        && pt.x < rc.right
        && pt.y >= rc.top
        && pt.y < rc.bottom
}

impl AppRuntime {
    fn sync_open_flyouts_to_taskbar(&mut self) {
        let qs_open = self.qs.host.visible;
        if qs_open != self.last_qs_open_sent {
            self.last_qs_open_sent = qs_open;
            self.hub.send(ServiceCmd::SetQuickSettingsOpen(qs_open));
        }
        if !self.notifications.host.visible {
            self.notifications.prune_images_on_hide();
        }
        self.taskbar.set_open_flyouts(OpenFlyoutFlags {
            start: self.start_menu.host.visible,
            search: self.launcher.host.visible,
            task_view: self.task_view.as_ref().is_some_and(|t| t.visible),
            qs: qs_open,
            cal: self.calendar.host.visible,
            notif: self.notifications.host.visible,
            ctx: self.context_menu.is_visible(),
            ime_switcher: self.ime_switcher.host.visible,
            monitor_panel: self.monitor_panel.host.visible,
        });
    }

    fn hide_all_flyouts_except(&mut self, keep_tag: usize) {
        if self.taskbar.has_fullscreen_summoned_bar() {
            self.taskbar.extend_fullscreen_transition_grace(Duration::from_millis(350));
        }
        if keep_tag == 0 {
            let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            let fg_is_flyout_or_popup = !fg.0.is_null()
                && (fg == self.start_menu.host.hwnd
                    || fg == self.launcher.host.hwnd
                    || fg == self.qs.host.hwnd
                    || fg == self.calendar.host.hwnd
                    || fg == self.notifications.host.hwnd
                    || self.context_menu.owns_hwnd(fg)
                    || fg == self.monitor_panel.host.hwnd
                    || self.task_view.as_ref().is_some_and(|tv| tv.owns_hwnd(fg))
                    || self.taskbar.is_bar_chrome_hwnd(fg));
            let mut pt = POINT::default();
            let bar_under_cursor = unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok()
            }
            .then(|| self.taskbar.bar_overlay_hwnd_at_screen_point(pt))
            .flatten();
            if let Some(target_bar) = bar_under_cursor {
                if fg_is_flyout_or_popup || self.taskbar.has_fullscreen_summoned_bar() {
                    let _ = self.taskbar.activate_bar_overlay(target_bar);
                }
            } else if fg_is_flyout_or_popup && self.taskbar.has_fullscreen_summoned_bar() {
                if let Some(target_bar) = self.taskbar.fullscreen_summoned_overlay_hwnd(None) {
                    let _ = self.taskbar.activate_bar_overlay(target_bar);
                }
            }
        }
        self.taskbar.hide_bar_popups();
        if let Some(tv) = &mut self.task_view {
            tv.hide();
        }
        if keep_tag != TAG_QS {
            self.qs.host.hide();
        }
        if keep_tag != TAG_CAL {
            self.calendar.host.hide();
        }
        if keep_tag != TAG_NOTIF {
            self.notifications.host.hide();
        }
        if keep_tag != TAG_START {
            self.start_menu.host.hide();
        }
        if keep_tag != TAG_LAUNCH {
            self.launcher.host.hide();
        }
        if keep_tag != TAG_CTX && keep_tag != TAG_CTX_SUB {
            self.context_menu.hide_all();
            self.active_tsf_menu_btn = None;
        }
        if keep_tag != TAG_IME_SWITCHER {
            self.ime_switcher.cancel_and_hide();
        }
        if keep_tag != TAG_MON_PANEL {
            self.monitor_panel.host.hide();
        }
        self.taskbar.ensure_host_overlay_below_anchor();
    }

    fn hide_other_flyouts_keep_overflow(&mut self) {
        if let Some(tv) = &mut self.task_view {
            tv.hide();
        }
        self.qs.host.hide();
        self.calendar.host.hide();
        self.notifications.host.hide();
        self.start_menu.host.hide();
        self.launcher.host.hide();
        self.ime_switcher.cancel_and_hide();
        self.monitor_panel.host.hide();
        self.active_tsf_menu_btn = None;
        self.context_menu.hide_all();
        self.sync_open_flyouts_to_taskbar();
    }

    fn show_context_menu(&mut self, req: ContextMenuRequest) {
        self.taskbar.hide_thumbnails_immediately();
        let mon = Self::monitor_for_point(req.anchor);
        self.context_menu.show(&self.engine, &self.cfg, req, &mon);
        self.sync_open_flyouts_to_taskbar();
    }

    fn execute_context_action(&mut self, act: ContextMenuAction) {
        match act {
            ContextMenuAction::LaunchApp(entry) => {
                taskbar::launch_new_instance(&entry);
            }
            ContextMenuAction::LaunchJumpListItem(launch) => {
                self.hide_all_flyouts_except(0);
                taskbar::jumplist::launch_jumplist_item(&launch);
            }
            ContextMenuAction::PinTaskbarApp(entry) => {
                let raw_exe = entry
                    .windows
                    .first()
                    .map(|w| w.exe_path.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(entry.icon_source.clone());
                let exe = taskbar::resolve_pin_exe_path(&entry.label, &raw_exe);
                if taskbar::pin_app_to_taskbar(&entry.label, &exe) {
                    if !self.cfg.pinned_order.contains(&entry.key) {
                        let key = entry.key.clone();
                        self.commit_persisted_field(|c| {
                            if !c.pinned_order.contains(&key) {
                                c.pinned_order.push(key.clone());
                            }
                        });
                    }
                    self.update_taskbar_config();
                }
            }
            ContextMenuAction::UnpinTaskbarApp(lnk) => {
                if taskbar::unpin_app_from_taskbar(&lnk) {
                    self.taskbar.pinned = taskbar::scan_pinned_apps(&self.cfg.pinned_order);
                    self.taskbar.refresh_entries();
                    self.taskbar.render_all();
                }
            }
            ContextMenuAction::CloseAppWindows(hwnds) => {
                for h in hwnds {
                    taskbar::close_hwnd(h);
                }
                self.taskbar.refresh_entries();
                self.taskbar.render_all();
            }
            ContextMenuAction::EndAppTask(target) => {
                taskbar::terminate_entry_processes(&target);
                self.taskbar.refresh_entries();
                self.taskbar.render_all();
            }
            ContextMenuAction::OpenUri(uri) => {
                self.hide_all_flyouts_except(0);
                shell_open(uri, None);
            }
            ContextMenuAction::OpenCmd(cmd) => {
                self.hide_all_flyouts_except(0);
                if cmd.eq_ignore_ascii_case("explorer.exe") {
                    let _ = open_default_file_manager();
                } else {
                    shell_open(cmd, None);
                }
            }
            ContextMenuAction::ShowDesktop => {
                self.hide_all_flyouts_except(0);
                trigger_show_desktop();
            }
            ContextMenuAction::OpenSystemTool(tool) => {
                self.hide_all_flyouts_except(0);
                let _ = flyouts::win_x::launch_system_tool(tool);
            }
            ContextMenuAction::Power(action) => {
                self.hide_all_flyouts_except(0);
                native::power::request(action, Lang::resolve(self.cfg.language));
            }
            ContextMenuAction::OpenSubmenu(_) | ContextMenuAction::SubmenuBack => {}
            ContextMenuAction::OpenFluentSettings(tab) => {
                self.open_settings_window(tab);
            }
            ContextMenuAction::OpenFluentPanel(panel, anchor) => {
                self.open_fluent_panel(panel, anchor);
            }
            ContextMenuAction::ToggleNativeTakeover => {
                if self.session == TaskbarSession::Replacement {
                    let prev = self.persisted_cfg.hide_native_taskbar;
                    let want = !prev;
                    if self.commit_persisted_field(|c| c.hide_native_taskbar = want) {
                        if !self.taskbar.commit_native_takeover(want) {
                            let detail = self.taskbar.last_takeover_error().map(str::to_string);
                            let _ = self.commit_persisted_field(|c| c.hide_native_taskbar = prev);
                            let msg = self.format_takeover_error_msg(detail.as_deref());
                            if !self.settings_win.visible {
                                self.open_settings_window(SettingsTab::System);
                            }
                            self.settings_win
                                .set_save_error_and_redraw(Some(msg), &self.engine, &self.cfg);
                        } else {
                            self.settings_win
                                .set_save_error_and_redraw(None, &self.engine, &self.cfg);
                            if want && (self.cfg.bar_style == BarStyle::FloatingDock || self.cfg.auto_hide) {
                                self.taskbar.schedule_workarea_release_refit();
                            }
                        }
                        self.update_taskbar_config();
                        let effective_hk = self.effective_hotkeys();
                        sync_global_hotkey_hook(self.taskbar.main_hwnd, &effective_hk);
                        self.taskbar.sync_ime_watcher_flags();
                        self.sync_self_tray();
                    }
                }
            }
            ContextMenuAction::ToggleBarStyle => {
                let next_style = if self.persisted_cfg.bar_style == BarStyle::FloatingDock {
                    BarStyle::Windows11
                } else {
                    BarStyle::FloatingDock
                };
                if self.commit_persisted_field(|c| c.bar_style = next_style) {
                    let eff_cfg = self.effective_taskbar_cfg();
                    self.taskbar.update_config(&eff_cfg);
                }
            }
            ContextMenuAction::SetMonitorLayout(layout) => {
                if self.commit_persisted_field(|c| c.sys_monitor_layout = layout) {
                    self.update_taskbar_config();
                    if self.settings_win.visible && !self.settings_win.is_minimized() {
                        self.settings_win.render_and_present(&self.engine, &self.cfg);
                    }
                }
            }
            ContextMenuAction::RestartApp => {
                self.request_restart_app();
            }
            ContextMenuAction::RestoreNativeAndExit => {
                self.request_restore_and_exit();
            }
            ContextMenuAction::ToggleDnd => {
                let target = !self.persisted_cfg.dnd_enabled;
                if self.commit_persisted_field(|c| c.dnd_enabled = target) {
                    self.taskbar.sync_dnd_enabled(self.cfg.dnd_enabled);
                    let sys = self.hub.snapshot();
                    self.qs.redraw_if_visible(&self.engine, &self.cfg, &sys);
                    if self.notifications.host.visible {
                        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                        self.notifications.redraw_if_visible(&self.engine, &self.cfg, &sys, &idx);
                    }
                }
            }
            ContextMenuAction::ToggleImeZhEn => {
                let prev_fg = self.taskbar.last_external_fg_hwnd();
                let prev_tid = prev_fg
                    .map(|h| unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(h, None)
                    })
                    .unwrap_or(0);
                request_ime_toggle_async(
                    windows::Win32::Foundation::RECT::default(),
                    POINT::default(),
                    prev_fg,
                    prev_tid,
                );
            }
            ContextMenuAction::SelectTsfMenuItem(uid) => {
                if let Some(btn) = self.active_tsf_menu_btn.take() {
                    let _ = btn.on_menu_select(uid);
                }
                self.taskbar.refresh_ime_status();
            }
            ContextMenuAction::Noop => {}
            ContextMenuAction::ActivateImeProfile(prof) => {
                activate_ime_profile_by_ref(&prof);
                self.taskbar.refresh_ime_status();
                self.update_taskbar_config();
            }
            ContextMenuAction::ToggleImeProfile {
                profile,
                enable,
                anchor,
                align_bottom,
            } => {
                let _ = set_ime_profile_enabled(&profile, enable);
                self.update_taskbar_config();
                if let Some(req) = self.taskbar.build_ime_menu_request(anchor, align_bottom) {
                    if self.context_menu.is_visible() {
                        self.context_menu.update_items_in_place(&self.engine, &self.cfg, req);
                    } else {
                        self.show_context_menu(req);
                    }
                }
            }
            ContextMenuAction::PinTrayIcon(id) => {
                let id_for_reg = id.clone();
                self.commit_tray_mutation(
                    vec![id.clone()],
                    move |c| {
                        c.hidden_tray_apps.retain(|k| k != &id);
                        if !c.pinned_tray_apps.contains(&id) {
                            c.pinned_tray_apps.push(id.clone());
                        }
                    },
                    move |tb| tb.write_native_tray_promotion_for_id(&id_for_reg, true),
                );
            }
            ContextMenuAction::UnpinTrayIcon(id) => {
                let id_for_reg = id.clone();
                self.commit_tray_mutation(
                    vec![id.clone()],
                    move |c| {
                        c.pinned_tray_apps.retain(|k| k != &id);
                        if !c.hidden_tray_apps.contains(&id) {
                            c.hidden_tray_apps.push(id.clone());
                        }
                    },
                    move |tb| tb.write_native_tray_promotion_for_id(&id_for_reg, false),
                );
            }
            ContextMenuAction::StartLaunch(path) => {
                self.hide_all_flyouts_except(0);
                let _ = native::launch_app_or_shortcut(&path.to_string_lossy());
            }
            ContextMenuAction::StartRevealFolder(path) => {
                self.hide_all_flyouts_except(0);
                shell_reveal_in_file_manager(&path);
            }
            ContextMenuAction::StartPin(name, path) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx, &self.taskbar.pinned);
                let pstr = path.to_string_lossy().to_string();
                if !list.iter().any(|x| x.path.eq_ignore_ascii_case(&pstr)) {
                    list.push(config::StartShortcut { name, path: pstr });
                    self.commit_persisted_field_and_sync(
                        |c| {
                            c.start_pinned_customized = true;
                            c.start_pinned_items = list;
                        },
                        |src, dst| {
                            dst.start_pinned_customized = src.start_pinned_customized;
                            dst.start_pinned_items = src.start_pinned_items.clone();
                        },
                    );
                    if self.start_menu.host.visible {
                        self.start_menu.render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned);
                        self.start_menu.present_after_render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, false, false);
                    }
                }
            }
            ContextMenuAction::StartUnpin(path) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx, &self.taskbar.pinned);
                if let Some(i) = list.iter().position(|x| x.path.eq_ignore_ascii_case(&path)) {
                    list.remove(i);
                    self.commit_persisted_field_and_sync(
                        |c| {
                            c.start_pinned_customized = true;
                            c.start_pinned_items = list;
                        },
                        |src, dst| {
                            dst.start_pinned_customized = src.start_pinned_customized;
                            dst.start_pinned_items = src.start_pinned_items.clone();
                        },
                    );
                    if self.start_menu.host.visible {
                        self.start_menu.render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned);
                        self.start_menu.present_after_render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, false, false);
                    }
                }
            }
            ContextMenuAction::NotifDisableApp(app_id) => {
                self.hub.send(ServiceCmd::DisableAppNotifications(app_id));
            }
            ContextMenuAction::NotifHighPriority(app_id) => {
                self.hub.send(ServiceCmd::SetAppHighPriority(app_id));
            }
            ContextMenuAction::OpenAppNotifSettings(app_id, app_name) => {
                self.notifications.host.hide();
                crate::services::notifications::open_app_notification_settings(&app_id, &app_name);
            }
            ContextMenuAction::NotifOpenUrl(url) => {
                self.notifications.host.hide();
                if services::notifications::is_safe_protocol_uri(&url) {
                    native::shell_open_uri_deelevated(&url);
                }
            }
            ContextMenuAction::NotifCopyText(txt) => {
                let _ = native::copy_text_to_clipboard(self.notifications.host.hwnd, &txt);
            }
            ContextMenuAction::NotifTogglePin(id) => {
                self.hub.toggle_pin_notification_now(id);
                let sys = self.hub.snapshot();
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                self.notifications.redraw_if_visible(&self.engine, &self.cfg, &sys, &idx);
            }
            ContextMenuAction::NotifDeleteHistory(id) => {
                self.hub.delete_history_notification_now(id);
                let sys = self.hub.snapshot();
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                self.notifications.redraw_if_visible(&self.engine, &self.cfg, &sys, &idx);
            }
            ContextMenuAction::TaskViewSnap {
                hwnd,
                mon_handle,
                left_half,
            } => {
                if let Some(tv) = &mut self.task_view {
                    tv.hide();
                }
                self.sync_open_flyouts_to_taskbar();
                let mons = enumerate_monitors();
                if let Some(mon) = mons.iter().find(|m| m.handle == mon_handle).or_else(|| mons.first()) {
                    let _ = native::snap_window_to_monitor_half(
                        windows::Win32::Foundation::HWND(hwnd as *mut _),
                        mon,
                        left_half,
                    );
                }
            }
            ContextMenuAction::TaskViewMoveMonitor { hwnd, mon_handle } => {
                let mons = enumerate_monitors();
                if let Some(dst) = mons.iter().find(|m| m.handle == mon_handle) {
                    let _ = native::move_window_to_monitor(
                        windows::Win32::Foundation::HWND(hwnd as *mut _),
                        dst,
                    );
                }
                if let Some(tv) = &mut self.task_view {
                    tv.refresh_if_visible();
                }
            }
            ContextMenuAction::TaskViewMoveDesktop { hwnd, desktop_guid } => {
                let _ = native::move_window_to_virtual_desktop(
                    windows::Win32::Foundation::HWND(hwnd as *mut _),
                    desktop_guid,
                );
                if let Some(tv) = &mut self.task_view {
                    tv.refresh_if_visible();
                }
            }
            ContextMenuAction::TaskViewClose(hwnd) => {
                taskbar::close_hwnd(hwnd);
                if let Some(tv) = &mut self.task_view {
                    tv.refresh_if_visible();
                }
            }
            ContextMenuAction::CalOpenDayDetail(y, m, d) => {
                self.calendar.open_day_detail(y, m, d, &self.engine, &self.cfg);
            }
            ContextMenuAction::CalCopyDate(y, m, d) => {
                let txt = format!("{y:04}-{m:02}-{d:02}");
                let _ = native::copy_text_to_clipboard(self.calendar.host.hwnd, &txt);
                if self.calendar.host.visible {
                    native::force_activate_window(self.calendar.host.hwnd);
                }
            }
            ContextMenuAction::RunAsAdmin(target) => {
                self.hide_all_flyouts_except(0);
                let _ = native::shell_run_as_admin(&target);
            }
            ContextMenuAction::ShowProperties(path) => {
                self.hide_all_flyouts_except(0);
                let _ = native::shell_show_properties(&path);
            }
            ContextMenuAction::StartMoveToTop(path) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx, &self.taskbar.pinned);
                if let Some(i) = list.iter().position(|x| x.path.eq_ignore_ascii_case(&path)) {
                    if flyouts::start_menu::reorder_pinned_items(&mut list, i, 0) {
                        self.persist_and_refresh_start_pinned(list, &idx);
                    }
                }
            }
            ContextMenuAction::StartPinToTaskbar(name, path) => {
                let exe = taskbar::resolve_pin_exe_path(&name, &path.to_string_lossy());
                if taskbar::pin_app_to_taskbar(&name, &exe) {
                    self.taskbar.pinned = taskbar::scan_pinned_apps(&self.cfg.pinned_order);
                    self.taskbar.refresh_entries();
                    self.taskbar.render_all();
                    let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                    if self.start_menu.host.visible {
                        self.start_menu.render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned);
                        self.start_menu.present_after_render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, false, false);
                    }
                }
            }
            ContextMenuAction::StartUnpinFromTaskbar(_name, lnk_path) => {
                if taskbar::unpin_app_from_taskbar(&lnk_path) {
                    self.taskbar.pinned = taskbar::scan_pinned_apps(&self.cfg.pinned_order);
                    self.taskbar.refresh_entries();
                    self.taskbar.render_all();
                    let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                    if self.start_menu.host.visible {
                        self.start_menu.render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned);
                        self.start_menu.present_after_render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, false, false);
                    }
                }
            }
            ContextMenuAction::TaskbarPinToStart(entry) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx, &self.taskbar.pinned);
                let raw_path = entry
                    .pinned
                    .as_ref()
                    .filter(|p| p.lnk_path.exists())
                    .map(|p| p.lnk_path.to_string_lossy().to_string())
                    .or_else(|| {
                        entry
                            .pinned
                            .as_ref()
                            .filter(|p| !p.target_exe.is_empty())
                            .map(|p| p.target_exe.clone())
                    })
                    .or_else(|| {
                        entry
                            .windows
                            .iter()
                            .find(|w| !w.exe_path.is_empty())
                            .map(|w| w.exe_path.clone())
                    })
                    .unwrap_or_else(|| entry.icon_source.clone());
                if !raw_path.is_empty()
                    && !list.iter().any(|x| {
                        x.path.replace('/', "\\").eq_ignore_ascii_case(&raw_path.replace('/', "\\"))
                            || x.name.eq_ignore_ascii_case(&entry.label)
                    })
                {
                    list.push(config::StartShortcut {
                        name: entry.label,
                        path: raw_path,
                    });
                    self.persist_and_refresh_start_pinned(list, &idx);
                }
            }
            ContextMenuAction::TaskbarUnpinFromStart(entry) => {
                let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                let mut list = self
                    .start_menu
                    .effective_pinned(&self.persisted_cfg, &idx, &self.taskbar.pinned);
                let exe = entry
                    .pinned
                    .as_ref()
                    .map(|p| p.target_exe.replace('/', "\\"))
                    .or_else(|| {
                        entry
                            .windows
                            .iter()
                            .find(|w| !w.exe_path.is_empty())
                            .map(|w| w.exe_path.replace('/', "\\"))
                    })
                    .unwrap_or_default();
                let before = list.len();
                list.retain(|item| {
                    let ip = item.path.replace('/', "\\");
                    !((!exe.is_empty() && ip.eq_ignore_ascii_case(&exe))
                        || (!entry.icon_source.is_empty()
                            && ip.eq_ignore_ascii_case(&entry.icon_source))
                        || item.name.eq_ignore_ascii_case(&entry.label))
                });
                if list.len() != before {
                    self.persist_and_refresh_start_pinned(list, &idx);
                }
            }
            ContextMenuAction::WindowMinimize(hwnd) => {
                taskbar::minimize_hwnd(hwnd);
            }
            ContextMenuAction::WindowMaximizeOrRestore(hwnd) => {
                taskbar::maximize_or_restore_hwnd(hwnd);
            }
            ContextMenuAction::UninstallApp(target) => {
                self.hide_all_flyouts_except(0);
                let lang = i18n::Lang::resolve(self.cfg.language);
                services::uninstall::launch_app_uninstall(
                    target,
                    lang,
                    Arc::clone(&self.index),
                    self.taskbar.main_hwnd,
                );
            }
        }
    }

    fn persist_and_refresh_start_pinned(
        &mut self,
        list: Vec<config::StartShortcut>,
        idx: &services::indexer::IndexStore,
    ) {
        self.commit_persisted_field_and_sync(
            |c| {
                c.start_pinned_customized = true;
                c.start_pinned_items = list;
            },
            |src, dst| {
                dst.start_pinned_customized = src.start_pinned_customized;
                dst.start_pinned_items = src.start_pinned_items.clone();
            },
        );
        if self.start_menu.host.visible {
            self.start_menu.render(&self.engine, &self.cfg, idx, &self.taskbar.pinned);
            self.start_menu.present_after_render(
                &self.engine,
                &self.cfg,
                idx,
                &self.taskbar.pinned,
                false,
                false,
            );
        }
    }

    fn show_task_view_context_menu(&mut self, req: TaskViewContextRequest) {
        let lang = Lang::resolve(self.cfg.language);
        let is_zh = lang == Lang::ZhCn;
        let mut items = vec![
            ContextMenuEntry::Item {
                label: if is_zh { "贴靠到屏幕左侧" } else { "Snap Left" }.to_string(),
                icon: MenuIcon::Glyph("\u{E76B}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::TaskViewSnap {
                    hwnd: req.hwnd,
                    mon_handle: req.mon.handle,
                    left_half: true,
                },
            },
            ContextMenuEntry::Item {
                label: if is_zh { "贴靠到屏幕右侧" } else { "Snap Right" }.to_string(),
                icon: MenuIcon::Glyph("\u{E76C}"),
                danger: false,
                checked: false,
                action: ContextMenuAction::TaskViewSnap {
                    hwnd: req.hwnd,
                    mon_handle: req.mon.handle,
                    left_half: false,
                },
            },
        ];
        if req.monitors.len() > 1 {
            items.push(ContextMenuEntry::Separator);
            for (idx, m) in req.monitors.iter().enumerate() {
                if m.handle == req.mon.handle {
                    continue;
                }
                items.push(ContextMenuEntry::Item {
                    label: if is_zh {
                        format!("移动到显示器 {} ({})", idx + 1, m.device_name)
                    } else {
                        format!("Move to Display {} ({})", idx + 1, m.device_name)
                    },
                    icon: MenuIcon::Glyph("\u{E7F4}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::TaskViewMoveMonitor {
                        hwnd: req.hwnd,
                        mon_handle: m.handle,
                    },
                });
            }
        }
        let other_desktops: Vec<&native::VirtualDesktopInfo> = req
            .desktops
            .iter()
            .filter(|d| !d.is_current && d.guid != [0u8; 16])
            .collect();
        if !other_desktops.is_empty() {
            items.push(ContextMenuEntry::Separator);
            for d in other_desktops {
                items.push(ContextMenuEntry::Item {
                    label: if is_zh {
                        format!("移动到 {}", d.name)
                    } else {
                        format!("Move to {}", d.name)
                    },
                    icon: MenuIcon::Glyph("\u{E8A7}"),
                    danger: false,
                    checked: false,
                    action: ContextMenuAction::TaskViewMoveDesktop {
                        hwnd: req.hwnd,
                        desktop_guid: d.guid,
                    },
                });
            }
        }
        items.push(ContextMenuEntry::Separator);
        items.push(ContextMenuEntry::Item {
            label: strings(lang).ctx_close_window.to_string(),
            icon: MenuIcon::Glyph("\u{E8BB}"),
            danger: true,
            checked: false,
            action: ContextMenuAction::TaskViewClose(req.hwnd),
        });
        let _ = (req.title, req.exe_path);
        self.show_context_menu(ContextMenuRequest {
            anchor: req.anchor,
            align_bottom: false,
            items,
        });
    }

    fn monitor_for_point(pt: POINT) -> MonitorDesc {
        let mons = enumerate_monitors();
        mons.iter()
            .find(|m| {
                pt.x >= m.bounds.left
                    && pt.x < m.bounds.right
                    && pt.y >= m.bounds.top
                    && pt.y < m.bounds.bottom
            })
            .cloned()
            .or_else(|| mons.into_iter().next())
            .unwrap_or_else(|| MonitorDesc {
                handle: 0,
                bounds: windows::Win32::Foundation::RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                dpi: 96,
                is_primary: true,
                device_name: String::new(),
                refresh_hz: 60,
            })
    }

    fn toggle_monitor_panel(&mut self, anchor: POINT) {
        let debounce = Duration::from_millis(350);
        if self.monitor_panel.host.visible {
            self.handoff_focus_to_summoned_bar_if_needed(self.monitor_panel.host.hwnd, Some(anchor));
            self.monitor_panel.host.hide();
            self.sync_open_flyouts_to_taskbar();
            self.sync_telemetry_sampling();
            return;
        }
        if self.monitor_panel.host.was_just_deactivated(debounce) {
            self.monitor_panel.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_MON_PANEL);
        let mon = Self::monitor_for_point(POINT {
            x: anchor.x,
            y: if self.cfg.bar_edge == BarEdge::Top {
                anchor.y + 10
            } else {
                anchor.y - 10
            },
        });
        let sys = self.hub.snapshot();
        self.monitor_panel.show(&self.engine, &self.cfg, &sys, anchor, &mon);
        self.sync_open_flyouts_to_taskbar();
        self.sync_telemetry_sampling();
    }

    fn toggle_qs(&mut self, anchor: POINT) {
        let debounce = Duration::from_millis(350);
        if self.qs.host.visible {
            self.handoff_focus_to_summoned_bar_if_needed(self.qs.host.hwnd, Some(anchor));
            self.qs.host.hide();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if self.qs.host.was_just_deactivated(debounce) {
            self.qs.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_QS);
        let mon = Self::monitor_for_point(POINT {
            x: anchor.x - 10,
            y: if self.cfg.bar_edge == BarEdge::Top { anchor.y + 10 } else { anchor.y - 10 },
        });
        let sys = self.hub.snapshot();
        self.qs.show(&self.engine, &self.cfg, &sys, anchor, &mon);
        self.sync_open_flyouts_to_taskbar();
        self.hub.send(ServiceCmd::RefreshAll);
    }

    fn open_fluent_panel(&mut self, panel: FluentPanel, anchor: POINT) {
        match panel {
            FluentPanel::Search => self.toggle_launcher(Some(anchor)),
            FluentPanel::QuickSettings => self.toggle_qs(anchor),
            FluentPanel::Calendar => self.toggle_cal(anchor),
            FluentPanel::Start => self.toggle_start(anchor),
            FluentPanel::Notifications => self.toggle_notif(anchor),
        }
    }

    fn toggle_cal(&mut self, anchor: POINT) {
        let debounce = Duration::from_millis(350);
        if self.calendar.host.visible {
            self.handoff_focus_to_summoned_bar_if_needed(self.calendar.host.hwnd, Some(anchor));
            self.calendar.host.hide();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if self.calendar.host.was_just_deactivated(debounce) {
            self.calendar.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_CAL);
        let mon = Self::monitor_for_point(POINT {
            x: anchor.x - 10,
            y: if self.cfg.bar_edge == BarEdge::Top { anchor.y + 10 } else { anchor.y - 10 },
        });
        self.calendar.show(&self.engine, &self.cfg, anchor, &mon);
        self.sync_open_flyouts_to_taskbar();
    }

    fn toggle_notif(&mut self, anchor: POINT) {
        let debounce = Duration::from_millis(350);
        if self.notifications.host.visible {
            self.handoff_focus_to_summoned_bar_if_needed(self.notifications.host.hwnd, Some(anchor));
            self.notifications.host.hide();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if self.notifications.host.was_just_deactivated(debounce) {
            self.notifications.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_NOTIF);
        let mon = Self::monitor_for_point(POINT {
            x: anchor.x - 10,
            y: if self.cfg.bar_edge == BarEdge::Top { anchor.y + 10 } else { anchor.y - 10 },
        });
        self.hub.send(ServiceCmd::RefreshNotifications);
        let sys = self.hub.snapshot();
        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
        self.notifications.show(&self.engine, &self.cfg, &sys, &idx, anchor, &mon);
        self.sync_open_flyouts_to_taskbar();
    }

    fn toggle_start(&mut self, anchor: POINT) {
        let debounce = Duration::from_millis(350);
        if self.start_menu.host.visible {
            self.handoff_focus_to_summoned_bar_if_needed(self.start_menu.host.hwnd, Some(anchor));
            self.start_menu.host.hide();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if self.start_menu.host.was_just_deactivated(debounce) {
            self.start_menu.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_START);
        services::indexer::IndexStore::maybe_refresh_if_stale(
            &self.index,
            Some(self.taskbar.main_hwnd),
            5,
        );
        let mon = Self::monitor_for_point(anchor);
        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
        self.start_menu.show(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, anchor, &mon);
        self.sync_open_flyouts_to_taskbar();
    }

    fn toggle_launcher(&mut self, anchor_point: Option<POINT>) {
        let debounce = Duration::from_millis(350);
        if self.launcher.host.visible {
            self.handoff_focus_to_summoned_bar_if_needed(self.launcher.host.hwnd, anchor_point);
            self.launcher.host.hide();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        if self.launcher.host.was_just_deactivated(debounce) {
            self.launcher.host.clear_deactivated();
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(TAG_LAUNCH);
        services::indexer::IndexStore::maybe_refresh_if_stale(
            &self.index,
            Some(self.taskbar.main_hwnd),
            5,
        );
        let mon = anchor_point
            .map(Self::monitor_for_point)
            .unwrap_or_else(Self::cursor_monitor);
        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
        self.launcher.show(&self.engine, &self.cfg, &idx, anchor_point, &mon);
        self.sync_open_flyouts_to_taskbar();
    }

    fn toggle_task_view(&mut self, mon: MonitorDesc) {
        if !self.cfg.custom_task_view {
            self.hide_all_flyouts_except(0);
            native::trigger_native_task_view();
            return;
        }
        if self.task_view.as_ref().is_some_and(|tv| tv.visible) {
            let fg_tv = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            if self.task_view.as_ref().is_some_and(|tv| tv.owns_hwnd(fg_tv)) {
                self.handoff_focus_to_summoned_bar_if_needed(fg_tv, None);
            }
            if let Some(tv) = &mut self.task_view {
                tv.hide();
            }
            self.sync_open_flyouts_to_taskbar();
            return;
        }
        self.hide_all_flyouts_except(0);
        if let Some(tv) = &mut self.task_view {
            tv.toggle(&self.cfg, &mon);
        }
        self.sync_open_flyouts_to_taskbar();
    }

    fn process_bar_commands(&mut self) {
        for cmd in self.taskbar.drain_commands() {
            match cmd {
                BarCommand::ToggleStart(pt) => self.toggle_start(pt),
                BarCommand::ToggleSearch(pt) => self.toggle_launcher(Some(pt)),
                BarCommand::OpenTaskView(mon) => self.toggle_task_view(mon),
                BarCommand::ToggleQuickSettings(pt) => self.toggle_qs(pt),
                BarCommand::ToggleMonitorPanel(pt) => self.toggle_monitor_panel(pt),
                BarCommand::ToggleCalendar(pt) => self.toggle_cal(pt),
                BarCommand::ToggleNotifications(pt) => self.toggle_notif(pt),
                BarCommand::OpenSettingsWindow => {
                    self.refresh_taskbar_drawing_counts();
                    let sys = self.hub.snapshot();
                    self.settings_win.set_live_system_state(sys);
                    self.settings_win.set_preview_apps(self.taskbar.preview_icon_sources());
                    self.settings_win.show(&self.engine, &self.cfg);
                }
                BarCommand::ToggleBarStyle => {
                    let next_style = if self.persisted_cfg.bar_style == BarStyle::FloatingDock {
                        BarStyle::Windows11
                    } else {
                        BarStyle::FloatingDock
                    };
                    if self.commit_persisted_field(|c| c.bar_style = next_style) {
                        let eff_cfg = self.effective_taskbar_cfg();
                        self.taskbar.update_config(&eff_cfg);
                    }
                }
                BarCommand::RestoreNativeAndExit => {
                    self.request_restore_and_exit();
                }
                BarCommand::VolumeDelta(d) => {
                    let cur = self.hub.snapshot().master_volume;
                    self.hub.send(ServiceCmd::SetMasterVolume((cur + d).clamp(0.0, 1.0)));
                }
                BarCommand::ToggleMute => self.hub.send(ServiceCmd::ToggleMute),
                BarCommand::AppOrderChanged(movement) => {
                    if !self.commit_persisted_field(|cfg| cfg.app_order_moves.push(movement.clone())) {
                        self.update_taskbar_config();
                    }
                }
                BarCommand::ToggleTrayPin(key) => {
                    let promote = !self.persisted_cfg.pinned_tray_apps.contains(&key);
                    let key_for_reg = key.clone();
                    self.commit_tray_mutation(
                        vec![key.clone()],
                        move |c| {
                            if promote {
                                c.hidden_tray_apps.retain(|k| k != &key);
                                if !c.pinned_tray_apps.contains(&key) {
                                    c.pinned_tray_apps.push(key.clone());
                                }
                            } else {
                                c.pinned_tray_apps.retain(|k| k != &key);
                                if !c.hidden_tray_apps.contains(&key) {
                                    c.hidden_tray_apps.push(key.clone());
                                }
                            }
                        },
                        move |tb| tb.write_native_tray_promotion_for_id(&key_for_reg, promote),
                    );
                }
                BarCommand::PromoteTrayIcon(id) => {
                    let id_for_reg = id.clone();
                    self.commit_tray_mutation(
                        vec![id.clone()],
                        move |c| {
                            c.hidden_tray_apps.retain(|k| k != &id);
                            if !c.pinned_tray_apps.contains(&id) {
                                c.pinned_tray_apps.push(id.clone());
                            }
                        },
                        move |tb| tb.write_native_tray_promotion_for_id(&id_for_reg, true),
                    );
                }
                BarCommand::PromoteTrayIconAt { id, tray_order } => {
                    let id_for_reg = id.clone();
                    let order_for_reg = tray_order.clone();
                    let mut reg_ids = tray_order.clone();
                    if !reg_ids.contains(&id) {
                        reg_ids.push(id.clone());
                    }
                    self.commit_tray_mutation(
                        reg_ids,
                        move |c| {
                            c.hidden_tray_apps.retain(|k| k != &id);
                            if !c.pinned_tray_apps.contains(&id) {
                                c.pinned_tray_apps.push(id.clone());
                            }
                            c.tray_order = tray_order;
                        },
                        move |tb| {
                            tb.write_native_tray_promotion_for_id(&id_for_reg, true)
                                .combine(tb.write_native_tray_order_for_ids(&order_for_reg))
                        },
                    );
                }
                BarCommand::DemoteTrayIcon(id) => {
                    let id_for_reg = id.clone();
                    self.commit_tray_mutation(
                        vec![id.clone()],
                        move |c| {
                            c.pinned_tray_apps.retain(|k| k != &id);
                            if !c.hidden_tray_apps.contains(&id) {
                                c.hidden_tray_apps.push(id.clone());
                            }
                        },
                        move |tb| tb.write_native_tray_promotion_for_id(&id_for_reg, false),
                    );
                }
                BarCommand::DemoteTrayIconWithOrder { id, tray_order } => {
                    let id_for_reg = id.clone();
                    let order_for_reg = tray_order.clone();
                    let mut reg_ids = tray_order.clone();
                    if !reg_ids.contains(&id) {
                        reg_ids.push(id.clone());
                    }
                    self.commit_tray_mutation(
                        reg_ids,
                        move |c| {
                            c.pinned_tray_apps.retain(|k| k != &id);
                            if !c.hidden_tray_apps.contains(&id) {
                                c.hidden_tray_apps.push(id.clone());
                            }
                            c.tray_order = tray_order;
                        },
                        move |tb| {
                            tb.write_native_tray_promotion_for_id(&id_for_reg, false)
                                .combine(tb.write_native_tray_order_for_ids(&order_for_reg))
                        },
                    );
                }
                BarCommand::TrayOrderChanged(order) => {
                    let order_for_reg = order.clone();
                    self.commit_tray_mutation(
                        order.clone(),
                        move |c| c.tray_order = order,
                        move |tb| tb.write_native_tray_order_for_ids(&order_for_reg),
                    );
                }
                BarCommand::OverflowDragHighlight(active) => {
                    self.taskbar.set_overflow_drag_highlight(active);
                }
                BarCommand::CloseOtherFlyouts => {
                    self.hide_other_flyouts_keep_overflow();
                }
                BarCommand::CloseAllFlyouts => {
                    self.hide_all_flyouts_except(0);
                    self.sync_open_flyouts_to_taskbar();
                }
                BarCommand::RefitMaximizedWorkarea => {
                    if self.effective_hide_native() && self.taskbar.is_native_taken_over() {
                        if self.cfg.bar_style == BarStyle::FloatingDock || self.cfg.auto_hide {
                            crate::native::ensure_workarea_released_and_refit();
                        } else {
                            crate::native::refit_maximized_windows();
                        }
                    }
                }
                BarCommand::OpenTaskManager => {
                    shell_open("taskmgr.exe", None);
                }
                BarCommand::ClockSecondTick => {
                    self.calendar.tick_clock(&self.engine, &self.cfg);
                    if self.settings_win.visible {
                        if self.settings_win.active_tab() == SettingsTab::Tray && !self.settings_win.viewing_components()
                            && self.refresh_taskbar_drawing_counts()
                        {
                            self.settings_win.render_and_present(&self.engine, &self.cfg);
                        } else if self.settings_win.active_tab() == SettingsTab::Clock
                            && (self.cfg.show_clock_seconds || self.cfg.calendar_show_analog_clock)
                        {
                            self.settings_win.render_and_present(&self.engine, &self.cfg);
                        }
                    }
                }
                BarCommand::ShowContextMenu(req) => {
                    self.hide_all_flyouts_except(TAG_CTX);
                    self.show_context_menu(req);
                }
                BarCommand::ShowTsfImeMenu {
                    anchor,
                    align_bottom,
                    items,
                    button,
                } => {
                    self.hide_all_flyouts_except(TAG_CTX);
                    self.active_tsf_menu_btn = Some(button);
                    let entries = items
                        .into_iter()
                        .map(|it| {
                            if it.separator {
                                ContextMenuEntry::Separator
                            } else {
                                ContextMenuEntry::Item {
                                    label: it.label,
                                    icon: MenuIcon::None,
                                    danger: false,
                                    checked: it.checked,
                                    action: if it.grayed {
                                        ContextMenuAction::Noop
                                    } else {
                                        ContextMenuAction::SelectTsfMenuItem(it.uid)
                                    },
                                }
                            }
                        })
                        .collect();
                    self.show_context_menu(ContextMenuRequest {
                        anchor,
                        align_bottom,
                        items: entries,
                    });
                }
                BarCommand::ThemeChanged => {
                    native::refresh_system_dark_mode();
                    self.settings_win.invalidate_wallpaper_cache();
                    self.taskbar.invalidate_wallpaper_cache();
                    self.update_taskbar_config();
                    self.taskbar.refresh_popups_theme();
                    self.context_menu.refresh_theme_if_visible(&self.engine, &self.cfg);
                    let sys = self.hub.snapshot();
                    self.qs.redraw_if_visible(&self.engine, &self.cfg, &sys);
                    self.calendar.tick_clock(&self.engine, &self.cfg);
                    if self.start_menu.host.visible {
                        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                        self.start_menu.render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned);
                        self.start_menu.present_after_render(&self.engine, &self.cfg, &idx, &self.taskbar.pinned, false, false);
                    }
                    if self.launcher.host.visible {
                        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                        self.launcher.render(&self.engine, &self.cfg, &idx);
                        self.launcher.present_after_render(&self.engine, &self.cfg, &idx, false, false);
                    }
                    if self.notifications.host.visible {
                        let idx = self.index.lock().map(|g| g.clone()).unwrap_or_default();
                        self.notifications.redraw_if_visible(&self.engine, &self.cfg, &sys, &idx);
                    }
                    if self.settings_win.visible && !self.settings_win.is_minimized() {
                        self.settings_win.sync_theme(&self.cfg);
                        self.settings_win.render_and_present(&self.engine, &self.cfg);
                    }
                }
                BarCommand::ExplorerRestarted => {
                    let tip = self.self_tray_tooltip();
                    if let Some(st) = &mut self.self_tray {
                        st.ensure_present(tip);
                    } else {
                        self.sync_self_tray();
                    }
                    sync_global_hotkey_hook(self.taskbar.main_hwnd, &self.effective_hotkeys());
                    self.taskbar.sync_ime_watcher_flags();
                    self.update_taskbar_config();
                }
                BarCommand::DisplayTopologyChanged => self.sync_display_layout(),
                BarCommand::SystemResumed => {
                    self.sync_display_layout();
                    let prev_dark = self.cfg.is_dark();
                    native::refresh_system_dark_mode();
                    self.settings_win.invalidate_wallpaper_cache();
                    if self.cfg.is_dark() != prev_dark {
                        self.update_taskbar_config();
                    }
                    self.taskbar.refresh_popups_theme();
                    self.context_menu.refresh_theme_if_visible(&self.engine, &self.cfg);
                    let sys = self.hub.snapshot();
                    self.qs.redraw_if_visible(&self.engine, &self.cfg, &sys);
                    self.calendar.tick_clock(&self.engine, &self.cfg);
                    if self.settings_win.visible && !self.settings_win.is_minimized() {
                        self.settings_win.sync_theme(&self.cfg);
                        self.settings_win.render_and_present(&self.engine, &self.cfg);
                    }
                }
            }
        }
        self.sync_telemetry_sampling();
    }
}

fn run_self_test() -> i32 {
    println!(
        "=== Batten v{} Self-Test (GPU DirectComposition & Live Hardware Probe) ===",
        env!("CARGO_PKG_VERSION")
    );
    native::refresh_system_dark_mode();
    let cfg = Config::load();
    let lang = Lang::resolve(cfg.language);
    println!(
        "1. Config & Hotkeys: lang={}, style={:?}, edge={:?}, theme={:?}, material={:?}, active_hotkeys={}",
        lang.code(),
        cfg.bar_style,
        cfg.bar_edge,
        cfg.theme_mode,
        cfg.material,
        cfg.hotkeys.any_active()
    );

    let engine = RenderEngine::new();
    println!("2. GPU Direct3D11 + Direct2D + DirectComposition init: ok={}", engine.is_ok());
    let Ok(eng_val) = engine else {
        eprintln!("2. GPU Direct3D11 + Direct2D + DirectComposition init FAILED");
        return 1;
    };
    let eng_arc = std::sync::Arc::new(eng_val);
    let eng: &RenderEngine = &eng_arc;

    let monitors = enumerate_monitors();
    println!("3. Monitors detected: {}", monitors.len());
    let physical_displays = native::displays::monitor_device_paths();
    let identified = monitors.iter().filter(|m| physical_displays.contains_key(&m.device_name.to_lowercase())).count();
    println!("3b. Display sources with physical identifiers for layout presets: {identified}/{}", monitors.len());
    for (i, m) in monitors.iter().enumerate() {
        println!(
            "   - [{}] {} {}x{} @ {}Hz dpi={} primary={}",
            i, m.device_name, m.width_px(), m.height_px(), m.refresh_hz, m.dpi, m.is_primary
        );
    }

    let pinned = taskbar::scan_pinned_apps(&cfg.pinned_order);
    let live = taskbar::enumerate_live_windows(&HashSet::new());
    let promoted = load_native_promoted_exes();
    println!(
        "4. Taskbar & Tray: pinned_apps={}, visible_windows={}, native_promoted_tray_exes={}",
        pinned.len(),
        live.len(),
        promoted.len()
    );
    println!(
        "4b. Windows-hosted taskbar drawings: {}",
        taskbar::plugins::native_attached_drawings().len(),
    );
    if let Some(primary) = monitors.iter().find(|mon| mon.is_primary) {
        let native_order = taskbar::native_order::read();
        let mut ordered = taskbar::build_taskbar_entries(
            &pinned, &live, primary.handle, true, cfg.window_scope, &[], &cfg.taskbar_order,
        );
        let matched = native_order.apply(&mut ordered);
        println!("4c. Windows app order: buttons={}, matched={matched}", native_order.len());
        if cfg!(debug_assertions) {
            let keys: Vec<_> = ordered.iter().map(|entry| entry.key.as_str()).collect();
            println!("   - {keys:?}");
        }
    }
    for p in &promoted {
        println!("   - promoted tray exe: {}", p);
    }

    let ime = query_ime_status();
    println!(
        "5. IME Language Bar: profile='{}', zh_mode={}, icon='{}'",
        ime.profile_name, ime.is_chinese_mode, ime.icon_file
    );

    let apps = scan_start_menu_apps();
    println!("6. Start Menu apps indexed (with Pinyin initials): {}", apps.len());

    let mut hub = ServiceHub::start(None, true);
    hub.wait_initial_ready(std::time::Duration::from_secs(6));
    let sys = hub.snapshot();
    println!(
        "7. Audio: available={}, master_vol={:.0}%, muted={}, outputs={}, inputs={}, app_sessions={}",
        sys.audio_available,
        sys.master_volume * 100.0,
        sys.master_muted,
        sys.audio_outputs.len(),
        sys.audio_inputs.len(),
        sys.app_sessions.len()
    );
    for ep in sys.audio_outputs.iter().take(6) {
        println!("   - out [default={}]: {}", ep.is_default, ep.name);
    }
    for sess in sys.app_sessions.iter().take(8) {
        println!(
            "   - app session: '{}' | active={} | vol={:.0}% | muted={} | default={} | dev='{}'",
            sess.name,
            sess.is_active,
            sess.volume * 100.0,
            sess.muted,
            sess.is_default_device,
            sess.device_name
        );
    }
    println!("8. Bluetooth: available={}, enabled={}, paired={}", sys.bt_available, sys.bt_enabled, sys.bt_devices.len());
    for d in sys.bt_devices.iter().take(5) {
        println!(
            "   - {} | connected={} | audio={} | audio_connected={} | music={} | voice={} | battery={:?}",
            d.name, d.connected, d.is_audio, d.audio_connected, d.has_music, d.has_voice, d.battery
        );
    }
    println!(
        "9. Wi-Fi: available={}, enabled={}, ssid='{}', nearby={}, saved_profiles={}",
        sys.wifi_available,
        sys.wifi_enabled,
        sys.wifi_ssid,
        sys.wifi_networks.len(),
        sys.wifi_saved_profiles.len()
    );
    for p in sys.wifi_saved_profiles.iter().take(5) {
        println!("   - saved wifi: '{}' | in_range={} | connected={}", p.name, p.in_range, p.connected);
    }
    println!("10. Brightness Displays ({}):", sys.displays.len());
    for d in &sys.displays {
        println!("   - {} | primary={} | supported={} | {}%", d.label, d.is_primary, d.supported, d.current);
    }
    println!("11. Notifications cached={}", sys.notifications.len());

    let mut test_settings = SettingsWindow::new(eng, 99, on_settings_event).expect("Settings UI init");
    let sample_apps = vec![
        ("explorer.exe".to_string(), "C:\\Windows\\explorer.exe".to_string(), 0isize),
    ];
    test_settings.set_preview_apps(sample_apps);
    test_settings.set_taskbar_drawings(1, 0);
    if !test_settings.self_test_render_all_tabs(eng, &cfg) {
        eprintln!("12. Settings UI render FAILED");
        hub.shutdown();
        return 1;
    }
    println!("12. Settings UI render (all 17 Fluent tabs): ok=true");

    let mon0 = monitors
        .first()
        .cloned()
        .unwrap_or_else(|| AppRuntime::monitor_for_point(POINT { x: 0, y: 0 }));
    let mut test_menu =
        ModernContextMenu::new(eng, TAG_CTX, TAG_CTX_SUB, on_popup_event).expect("Context menu init");
    if !test_menu.self_test_exercise(eng, &cfg, &mon0) {
        eprintln!("13. Context menu & re-entrancy safety FAILED");
        hub.shutdown();
        return 1;
    }
    if !test_menu.self_test_stage_hidden(eng, &cfg, &mon0)
        || unsafe { IsWindowVisible(test_menu.host.hwnd).as_bool() }
    {
        test_menu.self_test_finish_hidden();
        eprintln!("13. Context menu hidden stage FAILED");
        hub.shutdown();
        return 1;
    }
    DEFERRED_EVENTS.with(|q| q.borrow_mut().clear());
    RUNTIME.with(|cell| {
        let _guard = cell.borrow_mut();
        unsafe {
            let _ = SendMessageW(
                test_menu.host.hwnd,
                WM_KEYDOWN,
                WPARAM(VK_DOWN.0 as usize),
                LPARAM(0),
            );
        }
    });
    let popped = DEFERRED_EVENTS.with(|q| {
        let mut q = q.borrow_mut();
        let ev = q.pop_front();
        let empty = q.is_empty();
        (ev, empty)
    });
    let reentrant_ok = match popped {
        (Some(DeferredUiEvent::Popup(TAG_CTX, PopupEvent::KeyDown(vk))), true)
            if vk == VK_DOWN.0 =>
        {
            let _ = test_menu.handle_event(PopupEvent::KeyDown(vk), eng, &cfg);
            let still_hidden = !unsafe { IsWindowVisible(test_menu.host.hwnd).as_bool() };
            let eff = test_menu.handle_event(PopupEvent::KeyDown(VK_RETURN.0), eng, &cfg);
            let exec_ok = matches!(
                eff,
                ContextMenuSideEffect::Execute(ContextMenuAction::OpenFluentSettings(
                    SettingsTab::Material
                ))
            );
            still_hidden && exec_ok
        }
        _ => false,
    };
    test_menu.self_test_finish_hidden();
    if !reentrant_ok {
        eprintln!("13. Deferred UI re-entrancy queue FAILED");
        hub.shutdown();
        return 1;
    }
    println!("13. Context menu & re-entrancy safety: ok=true");

    {
        let mut test_notif =
            NotificationFlyout::new(eng, TAG_NOTIF, on_popup_event).expect("Notif self-test init");
        let mut sim_sys = services::SystemState::default();
        sim_sys.notifications.push(services::NotificationItem {
            id: 9001,
            raw_app_id: "Batten.SelfTest".into(),
            app_name: "Batten SelfTest".into(),
            title: "Simulated Alert".into(),
            body: "Verifying notification layout and render path.".into(),
            arrival_time: 1_700_000_000,
            ..Default::default()
        });
        if !test_notif.self_test_render_simulated(eng, &cfg, &sim_sys, &mon0) {
            eprintln!("13b. Notification flyout simulated render FAILED");
            hub.shutdown();
            return 1;
        }
        println!(
            "13b. Notification flyout (simulated snapshot): count={} ok=true",
            sim_sys.notifications.len()
        );
    }

    {
        let mut test_ime_sw = ImeSwitcherFlyout::new(eng, TAG_IME_SWITCHER, on_popup_event)
            .expect("ImeSwitcher self-test init");
        if !test_ime_sw.self_test_render(eng, &cfg, &mon0) {
            eprintln!("13c. ImeSwitcher flyout render FAILED");
            hub.shutdown();
            return 1;
        }
        println!("13c. ImeSwitcher flyout (Win+Space): ok=true");
    }

    {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_POPUP,
        };
        let cls = to_wide("STATIC");
        let ttl = to_wide("BattenSelfTestRoundedBackdrop");
        let hinst = unsafe { GetModuleHandleW(windows::core::PCWSTR::null()).unwrap_or_default() };
        let tmp_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows::core::PCWSTR(cls.as_ptr()),
                windows::core::PCWSTR(ttl.as_ptr()),
                WS_POPUP,
                -32000,
                -32000,
                600,
                56,
                None,
                None,
                hinst,
                None,
            )
        };
        match tmp_hwnd {
            Ok(h) => {
                let rb_res = crate::render::RoundedBackdropHost::new_checked(h, 600.0, 56.0, 20.0, 15.0);
                match rb_res {
                    Ok(mut rb) => {
                        let upd_res = rb
                            .update(640.0, 56.0, 22.0)
                            .map_err(|e| format!("update: {e}"))
                            .and_then(|_| rb.update_effect(640.0, 56.0, 22.0, 0.0, 1.19, 0.08))
                            .and_then(|_| rb.update_effect(640.0, 56.0, 24.0, 14.0, 1.08, 1.0))
                            .and_then(|_| rb.update_effect(640.0, 56.0, 20.0, 5.2, 1.19, 0.55));
                        drop(rb);
                        unsafe {
                            let _ = DestroyWindow(h);
                        }
                        if let Err(err) = upd_res {
                            eprintln!("14. RoundedBackdropHost update FAILED: {err}");
                            hub.shutdown();
                            return 1;
                        }
                        println!("14. RoundedBackdropHost (WinRT Composition blur clip): ok=true");
                    }
                    Err(err) => {
                        unsafe {
                            let _ = DestroyWindow(h);
                        }
                        eprintln!("14. RoundedBackdropHost FAILED: {err}");
                        hub.shutdown();
                        return 1;
                    }
                }
            }
            Err(err) => {
                eprintln!("14. RoundedBackdropHost temp window FAILED: {err}");
                hub.shutdown();
                return 1;
            }
        }
    }

    if !crate::taskbar::win_anim::WindowAnimator::self_test_render_styles(&eng_arc) {
        eprintln!("15. WindowAnimator GPU render FAILED");
        hub.shutdown();
        return 1;
    }
    println!("15. WindowAnimator GPU render (Genie/Suck trapezoid + Scale bicubic): ok=true");

    hub.shutdown();
    println!("=== Self-Test PASSED ===");
    0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = services::notifications::maybe_run_toast_activator_cli(&args) {
        std::process::exit(code);
    }

    init_dpi_awareness();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    if args.iter().any(|a| a == "--restore") {
        let ctrl_cls = to_wide("FluentBarController");
        let ov_cls = to_wide("FluentBarOverlay");
        let ev_name = to_wide("Local\\FluentBar_EmergencyRestore");
        let mtx_name = to_wide("Local\\FluentBar_SingleInstance");
        let mut restore_confirmed = true;
        unsafe {
            let restore_ev_h = CreateEventW(None, true, true, PCWSTR(ev_name.as_ptr())).ok();
            if let Some(ev) = restore_ev_h {
                let _ = SetEvent(ev);
            }
            let mtx_exists = || -> bool {
                match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(mtx_name.as_ptr())) {
                    Ok(h) => {
                        let _ = CloseHandle(h);
                        true
                    }
                    Err(_) => GetLastError() != ERROR_FILE_NOT_FOUND,
                }
            };
            let mut target = FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
            if target.0.is_null() {
                target = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
            }
            let active_at_start = !target.0.is_null() || mtx_exists();
            if active_at_start {
                let mut sent_restore = false;
                let mut old_proc: Option<HANDLE> = None;
                let deadline = Instant::now() + Duration::from_millis(3200);
                let mut confirmed_exit = false;

                while Instant::now() < deadline {
                    if target.0.is_null() {
                        target = FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
                        if target.0.is_null() {
                            target = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
                        }
                    }
                    if !target.0.is_null() && !sent_restore {
                        let mut old_pid = 0u32;
                        GetWindowThreadProcessId(target, Some(&mut old_pid));
                        if old_pid != 0 {
                            old_proc = OpenProcess(PROCESS_SYNCHRONIZE, false, old_pid).ok();
                        }
                        let mut ack = 0usize;
                        let sent_sync = SendMessageTimeoutW(
                            target,
                            WM_APP_EMERGENCY_RESTORE,
                            WPARAM(0),
                            LPARAM(0),
                            SMTO_ABORTIFHUNG | SMTO_NORMAL,
                            1200,
                            Some(&mut ack),
                        )
                        .0 != 0;
                        let ack_ok = sent_sync && ack == 1;
                        let posted_ok = if !ack_ok {
                            PostMessageW(target, WM_APP_EMERGENCY_RESTORE, WPARAM(0), LPARAM(0)).is_ok()
                        } else {
                            true
                        };
                        sent_restore = ack_ok || posted_ok;
                    }
                    let mut exit_pending = false;
                    if let Some(hp) = old_proc {
                        if WaitForSingleObject(hp, 50) == WAIT_OBJECT_0 {
                            let _ = CloseHandle(hp);
                            old_proc = None;
                            target = windows::Win32::Foundation::HWND::default();
                            sent_restore = false;
                        } else {
                            exit_pending = true;
                        }
                    }
                    if !exit_pending {
                        let ctrl_up = FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null())
                            .map(|h| !h.0.is_null())
                            .unwrap_or(false);
                        let ov_up = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null())
                            .map(|h| !h.0.is_null())
                            .unwrap_or(false);
                        if !ctrl_up && !ov_up && !mtx_exists() {
                            confirmed_exit = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(40));
                    }
                }
                if let Some(hp) = old_proc {
                    let _ = CloseHandle(hp);
                }
                restore_confirmed = confirmed_exit;
            }
            if let Some(ev) = restore_ev_h {
                let _ = CloseHandle(ev);
            }
        }
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        unsafe { CoUninitialize() };
        if !restore_confirmed {
            let dir = config::Config::config_dir();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(
                dir.join("restore.log"),
                "--restore could not confirm previous Batten instance exit within timeout.\n",
            );
            eprintln!("[Batten] --restore: previous instance did not exit within timeout.");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--self-test") {
        let code = run_self_test();
        unsafe { CoUninitialize() };
        std::process::exit(code);
    }
    if let Some(pos) = args.iter().position(|a| a == "--compare-version") {
        let installed = args.get(pos + 1).map(|s| s.trim()).unwrap_or("");
        let code = if installed.is_empty() {
            3
        } else {
            match services::updates::compare_semver(services::updates::CURRENT_VERSION, installed) {
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
                std::cmp::Ordering::Less => 2,
            }
        };
        unsafe { CoUninitialize() };
        std::process::exit(code);
    }
    if let Some(pos) = args.iter().position(|a| a == "--check-install-dir") {
        let dir = args.get(pos + 1).map(|s| s.trim()).unwrap_or("");
        let code = if dir.is_empty() {
            1
        } else {
            match services::install::inspect_dir_security(std::path::Path::new(dir)) {
                services::install::PathSecurity::Protected => 0,
                services::install::PathSecurity::Unprotected(reason) => {
                    eprintln!("[Batten] Unprotected install directory ({dir}): {reason}");
                    2
                }
            }
        };
        unsafe { CoUninitialize() };
        std::process::exit(code);
    }
    if let Some(pos) = args.iter().position(|a| a == "--prepare-install-dir") {
        let dir = args.get(pos + 1).map(|s| s.trim()).unwrap_or("");
        let code = if dir.is_empty() {
            1
        } else if let Err(err) = services::install::prepare_protected_install_dir(std::path::Path::new(dir)) {
            eprintln!("[Batten] Failed to prepare install directory ({dir}): {err}");
            1
        } else {
            0
        };
        unsafe { CoUninitialize() };
        std::process::exit(code);
    }
    let autostart_result = if args.iter().any(|a| a == "--refresh-autostart") {
        Some(native::refresh_autostart_target_if_enabled().map(|_| ()))
    } else if args.iter().any(|a| a == "--remove-autostart") {
        Some(native::set_autostart_registry(false))
    } else {
        None
    };
    if let Some(result) = autostart_result {
        unsafe { CoUninitialize() };
        if let Err(error) = result {
            eprintln!("[Batten] Could not update autostart: {error}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--launch-installed") {
        let forwarded: Vec<String> = args.iter().skip(pos + 1).cloned().collect();
        let cfg = Config::load();
        let wants_standard = forwarded.iter().any(|a| a == "--standard-user") || !cfg.run_as_admin;
        let ok = if wants_standard {
            let mut flags = forwarded.clone();
            if !flags.iter().any(|a| a == "--no-elevate-sync") {
                flags.push("--no-elevate-sync".to_string());
            }
            if !flags.iter().any(|a| a == "--standard-user") {
                flags.push("--standard-user".to_string());
            }
            native::restart_as_standard_user_with_flags(&flags.join(" "))
        } else if let Ok(exe) = std::env::current_exe() {
            std::process::Command::new(exe).args(&forwarded).spawn().is_ok()
        } else {
            false
        };
        unsafe { CoUninitialize() };
        std::process::exit(if ok { 0 } else { 1 });
    }

    struct SingleInstanceMutex(HANDLE);
    impl Drop for SingleInstanceMutex {
        fn drop(&mut self) {
            if !self.0.0.is_null() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    struct EventGuard(Option<HANDLE>);
    impl Drop for EventGuard {
        fn drop(&mut self) {
            if let Some(h) = self.0.take() {
                native::close_handle_safe(h);
            }
        }
    }
    let restore_ev = EventGuard(native::init_emergency_restore_event());
    if native::is_emergency_restore_signaled(restore_ev.0) {
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        unsafe { CoUninitialize() };
        return;
    }

    let replace_existing = args.iter().any(|a| a == "--replace-existing");
    let downloaded_update_retry = args.get(1).is_some_and(|arg| {
        arg == services::updates::DOWNLOADED_UPDATE_RETRY
    });
    let downloaded_update_pid = args.get(2).and_then(|arg| arg.parse::<u32>().ok());
    let downloaded_update_launch = args.len() == 1
        || (downloaded_update_retry && args.len() == 3 && downloaded_update_pid.is_some());
    let mut handoff_hwnd = args
        .windows(2)
        .find(|w| w[0] == "--handoff-hwnd")
        .and_then(|w| w[1].parse::<isize>().ok())
        .filter(|&v| v != 0)
        .map(|v| windows::Win32::Foundation::HWND(v as *mut _));
    let mut wait_pid = args
        .windows(2)
        .find(|w| w[0] == "--wait-pid")
        .and_then(|w| w[1].parse::<u32>().ok());
    if replace_existing && handoff_hwnd.is_none() {
        let ctrl_cls = to_wide("FluentBarController");
        let existing = unsafe { FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null()).unwrap_or_default() };
        if !existing.0.is_null() {
            handoff_hwnd = Some(existing);
            if wait_pid.is_none() {
                let mut pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(existing, Some(&mut pid));
                }
                if pid != 0 && pid != std::process::id() {
                    wait_pid = Some(pid);
                }
            }
        }
    }
    let downloaded_update_child = replace_existing
        && handoff_hwnd.is_some()
        && wait_pid.is_some()
        && args.iter().any(|arg| arg == services::updates::DOWNLOADED_UPDATE_CHILD);

    let acquire_single_instance_mutex = |wait_pid_opt: Option<u32>, max_attempts: usize| -> Option<SingleInstanceMutex> {
        if let Some(pid) = wait_pid_opt {
            unsafe {
                if let Ok(hp) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                    let wait_deadline = Instant::now() + Duration::from_millis(8_000);
                    while Instant::now() < wait_deadline {
                        if native::is_emergency_restore_signaled(restore_ev.0) {
                            let _ = CloseHandle(hp);
                            return None;
                        }
                        if WaitForSingleObject(hp, 25) == WAIT_OBJECT_0 {
                            break;
                        }
                    }
                    let _ = CloseHandle(hp);
                }
            }
        }
        let mtx_name = to_wide("Local\\FluentBar_SingleInstance");
        let mut attempts = max_attempts.max(1);
        loop {
            if native::is_emergency_restore_signaled(restore_ev.0) {
                return None;
            }
            let h = unsafe { CreateMutexW(None, true, PCWSTR(mtx_name.as_ptr())).unwrap_or_default() };
            let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            if !h.0.is_null() && !already {
                return Some(SingleInstanceMutex(h));
            }
            if !h.0.is_null() {
                unsafe {
                    let _ = CloseHandle(h);
                }
            }
            attempts -= 1;
            if attempts == 0 {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };

    // For normal launches (or fallback when no handoff window exists), enforce single-instance before creating windows.
    let mut _mtx_guard: Option<SingleInstanceMutex> = if replace_existing && handoff_hwnd.is_some() {
        None
    } else if let Some(m) = acquire_single_instance_mutex(if replace_existing { wait_pid } else { None }, if replace_existing { 200 } else { 1 }) {
        Some(m)
    } else {
        if native::is_emergency_restore_signaled(restore_ev.0) {
            restore_native_taskbar_now();
            unsafe { CoUninitialize() };
            return;
        }
        if replace_existing {
            let dir = config::Config::config_dir();
            let _ = std::fs::create_dir_all(&dir);
            let log_path = dir.join("handoff.log");
            let _ = std::fs::write(
                log_path,
                "Elevated replacement timed out waiting for previous instance mutex release.\n",
            );
            let title = to_wide("Batten");
            let msg = to_wide("Batten elevated handoff timed out waiting for the previous instance to exit.\n提权重启交接超时：未能等到旧实例退出。");
            unsafe {
                let _ = MessageBoxW(None, PCWSTR(msg.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONWARNING);
            }
        } else {
            let ctrl_cls = to_wide("FluentBarController");
            let ov_cls = to_wide("FluentBarOverlay");
            let settings_cls = to_wide("FluentBarSettingsV3");
            let controller = unsafe {
                FindWindowW(PCWSTR(ctrl_cls.as_ptr()), PCWSTR::null()).unwrap_or_default()
            };
            if downloaded_update_launch && !controller.0.is_null() {
                match services::updates::try_install_downloaded_update(controller, downloaded_update_pid) {
                    Ok(false) => {}
                    Ok(true) => {
                        unsafe { CoUninitialize() };
                        return;
                    }
                    Err(error) => {
                        let dir = Config::config_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::fs::write(dir.join("downloaded-update.log"), error);
                        unsafe { CoUninitialize() };
                        return;
                    }
                }
            }
            if downloaded_update_retry {
                unsafe { CoUninitialize() };
                return;
            }
            unsafe {
                let mut target = controller;
                if target.0.is_null() {
                    target = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
                }
                if !target.0.is_null() {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(target, Some(&mut pid));
                    if pid != 0 {
                        let _ = AllowSetForegroundWindow(pid);
                    }
                    let mut ack = 0usize;
                    let sent = SendMessageTimeoutW(
                        target,
                        WM_APP_OPEN_SETTINGS,
                        WPARAM(1),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG | SMTO_NORMAL,
                        1000,
                        Some(&mut ack),
                    )
                    .0 != 0;
                    if !(sent && ack == 1) {
                        let _ = PostMessageW(target, WM_APP_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
                    }
                } else if let Ok(sh) = FindWindowW(PCWSTR(settings_cls.as_ptr()), PCWSTR::null()) {
                    if !sh.0.is_null() {
                        force_activate_window(sh);
                    }
                }
            }
        }
        unsafe { CoUninitialize() };
        return;
    };
    if downloaded_update_retry {
        unsafe { CoUninitialize() };
        return;
    }

    if native::is_emergency_restore_signaled(restore_ev.0) {
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        unsafe { CoUninitialize() };
        return;
    }

    let fatal_startup_error = |detail: &str| -> ! {
        if downloaded_update_child {
            unsafe { CoUninitialize() };
            std::process::exit(1);
        }
        restore_native_taskbar_now();
        let title_w = to_wide("Batten Startup Error");
        let msg_w = to_wide(&format!(
            "Batten failed to initialize and restored the Windows taskbar.\n\nDetails: {detail}"
        ));
        unsafe {
            let _ = MessageBoxW(
                HWND::default(),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
            CoUninitialize();
        }
        std::process::exit(1);
    };

    let mut _guard = NativeTaskbarGuard::new();
    if downloaded_update_child {
        _guard.disarm();
    } else {
        install_panic_restore_hook();
    }

    native::refresh_system_dark_mode();
    let no_elevate_sync = args.iter().any(|a| a == "--no-elevate-sync");
    let force_standard = args.iter().any(|a| a == "--standard-user");
    let session = TaskbarSession::from_args(&args);
    let mut cfg = Config::load();
    if let Ok(actual) = try_is_autostart_enabled() {
        cfg.autostart = actual;
    }
    if native::is_current_process_elevated() && !downloaded_update_child {
        services::install::sync_installed_registry_version_if_needed();
        if cfg.autostart && cfg.run_as_admin {
            native::migrate_autostart_to_scheduled_task_if_needed();
        }
    } else if cfg.run_as_admin && !force_standard && !no_elevate_sync {
        if native::restart_as_admin_for_handoff(handoff_hwnd, wait_pid, session.restart_flags()) {
            drop(_mtx_guard);
            unsafe { CoUninitialize() };
            return;
        }
    }
    let engine = Arc::new(match RenderEngine::new() {
        Ok(e) => e,
        Err(err) => fatal_startup_error(&format!("DirectComposition GPU initialization failed: {err}")),
    });

    if native::is_emergency_restore_signaled(restore_ev.0) {
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        unsafe { CoUninitialize() };
        return;
    }

    let mut startup_cfg = cfg.clone();
    startup_cfg.hide_native_taskbar = false;

    let taskbar = match TaskbarManager::new(
        Arc::clone(&engine),
        &startup_cfg,
        services::SystemState::default(),
        session == TaskbarSession::Preview,
    ) {
        Ok(tb) => tb,
        Err(err) => fatal_startup_error(&format!("Failed to create Batten taskbar: {err}")),
    };
    if native::is_emergency_restore_signaled(restore_ev.0) {
        drop(taskbar);
        restore_native_taskbar_now();
        let _ = taskbar::tray::TrayProxy::repopulate_native_tray();
        unsafe { CoUninitialize() };
        return;
    }
    let main_hwnd = taskbar.main_hwnd;

    let hub = ServiceHub::start(Some(main_hwnd), false);
    hub.send(ServiceCmd::SetTelemetryInterval(cfg.sys_monitor_interval_ms));
    let index = IndexStore::start_background(Some(main_hwnd));

    let qs = QuickSettingsFlyout::new(&engine, TAG_QS, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create QuickSettings flyout: {e}")));
    let calendar = CalendarFlyout::new(&engine, TAG_CAL, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create Calendar flyout: {e}")));
    let notifications = NotificationFlyout::new(&engine, TAG_NOTIF, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create Notification flyout: {e}")));
    let start_menu = StartMenuFlyout::new(&engine, TAG_START, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create Start Menu flyout: {e}")));
    let launcher = LauncherFlyout::new(&engine, TAG_LAUNCH, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create Launcher flyout: {e}")));
    // The window procedure retains the flyout's address while its panes exist.
    let mut task_view = TaskViewFlyout::new(Arc::clone(&engine), main_hwnd).map(Box::new);
    let context_menu = ModernContextMenu::new(&engine, TAG_CTX, TAG_CTX_SUB, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create Context Menu: {e}")));
    let ime_switcher = ImeSwitcherFlyout::new(&engine, TAG_IME_SWITCHER, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create IME Switcher: {e}")));
    let monitor_panel = MonitorPanelFlyout::new(&engine, TAG_MON_PANEL, on_popup_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create Monitor Panel: {e}")));
    if let Some(tv) = &mut task_view {
        tv.set_allowed_menu_hwnd(context_menu.host.hwnd);
    }
    let mut settings_win = SettingsWindow::new(&engine, 1, on_settings_event)
        .unwrap_or_else(|e| fatal_startup_error(&format!("Failed to create Settings Window: {e}")));
    settings_win.set_session(session == TaskbarSession::Replacement);
    let init_tip = strings(Lang::resolve(cfg.language)).tray_tip_standby;
    let self_tray = AppTrayIcon::new(main_hwnd, init_tip);
    let is_autostart = args.iter().any(|a| a == "--autostart" || a == "--background");
    let force_settings = args.iter().any(|a| a == "--settings");
    let was_updated = args.iter().any(|a| a == "--updated");

    let app = AppRuntime {
        display_topology: None,
        cfg: cfg.clone(),
        persisted_cfg: cfg.clone(),
        last_applied_cfg: cfg.clone(),
        session,
        engine,
        hub,
        telemetry_active: false,
        telemetry_demand: services::telemetry::TelemetryDemand::default(),
        index,
        taskbar,
        self_tray,
        qs,
        calendar,
        notifications,
        start_menu,
        launcher,
        task_view,
        context_menu,
        ime_switcher,
        monitor_panel,
        active_tsf_menu_btn: None,
        last_qs_open_sent: false,
        settings_win,
        shutting_down_for_restart: false,
    };
    RUNTIME.with(|cell| {
        *cell.borrow_mut() = Some(app);
    });
    // Now that the new engine & replacement bar swapchains are warmed up, cover the taskbar strip FIRST
    // and then signal the old instance to quit seamlessly underneath the cover.
    if _mtx_guard.is_none() {
        if handoff_hwnd.is_some() {
            RUNTIME.with(|cell| {
                let mut guard = cell.borrow_mut();
                if let Some(app) = guard.as_mut() {
                    if app.effective_hide_native() {
                        app.taskbar.prepare_and_reveal_for_handoff(&app.cfg);
                    }
                }
            });
        }
        if let Some(old_hwnd) = handoff_hwnd {
            unsafe {
                let _ = PostMessageW(old_hwnd, WM_APP_HANDOFF_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        _mtx_guard = acquire_single_instance_mutex(wait_pid, 200);
        if _mtx_guard.is_none() {
            RUNTIME.with(|cell| {
                *cell.borrow_mut() = None;
            });
            if !downloaded_update_child {
                restore_native_taskbar_now();
            }
            unsafe { CoUninitialize() };
            return;
        }
    }
    if downloaded_update_child {
        _guard = NativeTaskbarGuard::new();
        install_panic_restore_hook();
    }
    services::updates::publish_taskbar_session(main_hwnd, session == TaskbarSession::Preview);
    services::updates::spawn_post_update_cleanup();
    let init_hk = RUNTIME.with(|cell| {
        let mut guard = cell.borrow_mut();
        if let Some(app) = guard.as_mut() {
            app.taskbar.render_all();
            if app.effective_hide_native() {
                if !app.taskbar.commit_native_takeover(true) {
                    app.cfg.hide_native_taskbar = false;
                    app.last_applied_cfg.hide_native_taskbar = false;
                } else if app.cfg.bar_style == BarStyle::FloatingDock || app.cfg.auto_hide {
                    app.taskbar.schedule_workarea_release_refit();
                }
            }
            app.sync_display_layout();
            app.sync_self_tray();
            if was_updated && app.cfg.update_show_notes_after {
                app.settings_win.set_session(app.session == TaskbarSession::Replacement);
                app.settings_win.open_updates_changelog(&app.engine, &app.cfg);
            } else if force_settings || (!is_autostart && !app.taskbar.bars_active()) {
                app.open_settings_window(SettingsTab::Material);
            }
            app.sync_telemetry_sampling();
            let _ = set_win_key_wake_enabled(app.wants_win_key_wake());
            Some(app.effective_hotkeys())
        } else {
            None
        }
    });
    if let Some(hk) = init_hk {
        sync_global_hotkey_hook(main_hwnd, &hk);
        RUNTIME.with(|cell| {
            if let Ok(guard) = cell.try_borrow() {
                if let Some(app) = guard.as_ref() {
                    app.taskbar.sync_ime_watcher_flags();
                }
            }
        });
    }

    let restore_watch_stop = unsafe { CreateEventW(None, true, false, None).ok() };
    let restore_watch_join = if let (Some(rh), Some(sh)) = (restore_ev.0, restore_watch_stop) {
        let rh_raw = rh.0 as isize;
        let sh_raw = sh.0 as isize;
        let hwnd_raw = main_hwnd.0 as isize;
        std::thread::Builder::new()
            .name("batten-restore-watch".into())
            .spawn(move || unsafe {
                let hs = [HANDLE(rh_raw as *mut _), HANDLE(sh_raw as *mut _)];
                let wr = WaitForMultipleObjects(&hs, false, INFINITE);
                if wr == WAIT_OBJECT_0 {
                    services::stop_all_service_delivery();
                    let hwnd = windows::Win32::Foundation::HWND(hwnd_raw as *mut _);
                    let mut delivered = false;
                    for _ in 0..50 {
                        if !IsWindow(hwnd).as_bool() {
                            break;
                        }
                        if PostMessageW(hwnd, WM_APP_EMERGENCY_RESTORE, WPARAM(0), LPARAM(0)).is_ok() {
                            delivered = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    if !delivered {
                        restore_native_taskbar_now();
                    }
                }
            })
            .ok()
    } else {
        None
    };

    let dispatch_win_msg = |msg: &MSG| unsafe {
        match msg.message {
            WM_APP_STATE_UPDATED => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let sys = app.hub.snapshot();
                            app.taskbar.update_system_state(sys.clone());
                            if app.settings_win.visible {
                                app.settings_win.set_live_system_state(sys.clone());
                                if app.settings_win.active_tab() == SettingsTab::Monitor
                                    && !app.settings_win.is_minimized()
                                {
                                    app.settings_win.render_and_present(&app.engine, &app.cfg);
                                }
                            }
                            app.qs.redraw_if_visible(&app.engine, &app.cfg, &sys);
                            app.monitor_panel.redraw_if_visible(&app.engine, &app.cfg, &sys);
                            if app.notifications.host.visible {
                                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                                app.notifications.redraw_if_visible(&app.engine, &app.cfg, &sys, &idx);
                            }
                            app.calendar.tick_clock(&app.engine, &app.cfg);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TRAY_UPDATED => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.taskbar.sync_tray_partition();
                            if !app.taskbar.is_animating() {
                                app.taskbar.render_dirty_bars();
                            }
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_INDEX_UPDATED => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            if app.start_menu.host.visible {
                                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                                app.start_menu.render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned);
                                app.start_menu.present_after_render(&app.engine, &app.cfg, &idx, &app.taskbar.pinned, false, false);
                            }
                            if app.launcher.host.visible {
                                let idx = app.index.lock().map(|g| g.clone()).unwrap_or_default();
                                app.launcher.render(&app.engine, &app.cfg, &idx);
                                app.launcher.present_after_render(&app.engine, &app.cfg, &idx, false, false);
                            }
                        }
                    }
                });
                drain_deferred_events();
            }
            native::WM_APP_FOCUS_TASKBAR if msg.hwnd == main_hwnd => {
                RUNTIME.with_borrow_mut(|slot| {
                    if let Some(app) = slot.as_mut().filter(|app| app.taskbar.is_native_taken_over()) {
                        let mon = app.hotkey_target_monitor();
                        app.taskbar.focus_keyboard_on_monitor(&mon, msg.wParam.0 != 0);
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_QS => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            let anchor = app.taskbar.control_anchor_on_monitor(
                                &mon,
                                taskbar::window::BarControlKind::QuickSettings,
                            );
                            app.toggle_qs(anchor);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_NOTIFICATIONS => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            let anchor = app.taskbar.control_anchor_on_monitor(
                                &mon,
                                taskbar::window::BarControlKind::Notifications,
                            );
                            app.toggle_notif(anchor);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_IME_SWITCH_STEP => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.hide_all_flyouts_except(TAG_IME_SWITCHER);
                            let mon = app.hotkey_target_monitor();
                            app.ime_switcher.open_or_step(
                                &app.engine,
                                &app.cfg,
                                &mon,
                                msg.wParam.0 != 0,
                            );
                            app.sync_open_flyouts_to_taskbar();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_IME_SWITCH_COMMIT => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            if let Some(prof) = app.ime_switcher.commit_and_hide() {
                                activate_ime_profile_by_ref(&prof);
                                app.taskbar.refresh_ime_status();
                            }
                            app.sync_open_flyouts_to_taskbar();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_IME_SWITCH_CANCEL => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.ime_switcher.cancel_and_hide();
                            app.sync_open_flyouts_to_taskbar();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_START => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            if !app.cfg.custom_start_menu {
                                app.hide_all_flyouts_except(0);
                                native::trigger_native_start_menu();
                                return;
                            }
                            let anchor = app.taskbar.control_anchor_on_monitor(
                                &mon,
                                taskbar::window::BarControlKind::Start,
                            );
                            app.toggle_start(anchor);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_SEARCH => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            if !app.cfg.custom_search {
                                app.hide_all_flyouts_except(0);
                                native::trigger_native_search();
                                return;
                            }
                            let anchor = app.taskbar.control_anchor_on_monitor(
                                &mon,
                                taskbar::window::BarControlKind::Search,
                            );
                            app.toggle_launcher(Some(anchor));
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_TASK_VIEW => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            app.toggle_task_view(mon);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TASK_VIEW_SYNC => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            if let Some(req) = app.task_view.as_mut().and_then(|tv| tv.take_pending_menu()) {
                                app.show_task_view_context_menu(req);
                            }
                            app.sync_open_flyouts_to_taskbar();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_TOGGLE_LAUNCHER => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                            app.toggle_launcher(None);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_EMERGENCY_RESTORE => {
                services::stop_all_service_delivery();
                restore_native_taskbar_now();
                PostQuitMessage(0);
            }
            WM_APP_HANDOFF_QUIT => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.handle_handoff_quit();
                        }
                    }
                });
            }
            WM_APP_UNHOOK_NATIVE => {
                uninstall_native_taskbar_watcher();
            }
            WM_APP_WIN_KEY_WAKE => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let mon = app.hotkey_target_monitor();
                            app.taskbar.wake_for_shell_hotkey(Some(&mon));
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_OPEN_SETTINGS => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            let tab = app.settings_win.active_tab();
                            app.open_settings_window(tab);
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_SELF_TRAY_MENU => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.show_self_tray_menu();
                        }
                    }
                });
                drain_deferred_events();
            }
            WM_APP_CONFIG_CHANGED => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.update_taskbar_config();
                        }
                    }
                });
                drain_deferred_events();
            }
            m if m == WM_APP + 99 => {
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.process_bar_commands();
                        }
                    }
                });
                drain_deferred_events();
            }
            _ => {
                let _ = TranslateMessage(msg);
                DispatchMessageW(msg);
                drain_deferred_events();
                RUNTIME.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.process_bar_commands();
                        }
                    }
                });
                drain_deferred_events();
            }
        }
    };

    let mut exit_code: i32 = 0;
    unsafe {
        let mut msg = MSG::default();
        'main_loop: loop {
            if native::is_emergency_restore_signaled(restore_ev.0) {
                break 'main_loop;
            }
            let is_anim = RUNTIME.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|a| a.taskbar.is_animating()))
                    .unwrap_or(false)
            });
            if is_anim {
                let mut processed = 0u32;
                while processed < 64 && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    processed += 1;
                    if msg.message == WM_QUIT {
                        break 'main_loop;
                    }
                    dispatch_win_msg(&msg);
                    if native::is_emergency_restore_signaled(restore_ev.0) {
                        break 'main_loop;
                    }
                }
                let ticked = RUNTIME.with(|cell| {
                    cell.try_borrow_mut()
                        .ok()
                        .and_then(|mut g| {
                            g.as_mut().map(|a| {
                                let t = a.taskbar.tick_vsync_frame();
                                a.process_bar_commands();
                                t
                            })
                        })
                        .unwrap_or(false)
                });
                if ticked {
                    let hz = RUNTIME.with(|cell| {
                        cell.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|a| a.taskbar.max_refresh_hz()))
                            .unwrap_or(60)
                    });
                    let vsync_fallback_ms = crate::native::frame_interval_ms(hz).min(8) as u64;
                    let t0 = Instant::now();
                    if DwmFlush().is_err() || t0.elapsed().as_micros() < 1500 {
                        std::thread::sleep(std::time::Duration::from_millis(vsync_fallback_ms));
                    }
                }
            } else {
                let mut wait_handles = [HANDLE::default(); 1];
                let has_restore = restore_ev.0.map(|h| !h.0.is_null()).unwrap_or(false);
                let wait_slice: Option<&[HANDLE]> = if let Some(h) = restore_ev.0.filter(|h| !h.0.is_null()) {
                    wait_handles[0] = h;
                    Some(&wait_handles)
                } else {
                    None
                };
                let wr = MsgWaitForMultipleObjectsEx(
                    wait_slice,
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
                if wr == WAIT_FAILED {
                    eprintln!("[Batten] MsgWaitForMultipleObjectsEx failed: {:?}", GetLastError());
                    exit_code = 1;
                    break 'main_loop;
                }
                if has_restore && wr == WAIT_OBJECT_0 {
                    break 'main_loop;
                }
                let mut processed = 0u32;
                while processed < 64 && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    processed += 1;
                    if msg.message == WM_QUIT {
                        break 'main_loop;
                    }
                    dispatch_win_msg(&msg);
                    if native::is_emergency_restore_signaled(restore_ev.0) {
                        break 'main_loop;
                    }
                }
            }
        }
    }

    stop_global_hotkey_hook();
    if let Some(sh) = restore_watch_stop {
        unsafe {
            let _ = SetEvent(sh);
        }
        if let Some(h) = restore_watch_join {
            let _ = h.join();
        }
        unsafe {
            let _ = CloseHandle(sh);
        }
    }
    let emergency_exit = native::is_emergency_restore_signaled(restore_ev.0);
    let clean_handoff_restart = !emergency_exit
        && RUNTIME.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|a| a.shutting_down_for_restart))
                .unwrap_or(false)
        });
    if clean_handoff_restart {
        _guard.disarm();
    }
    services::stop_all_service_delivery();
    DEFERRED_EVENTS.with(|q| q.borrow_mut().clear());
    if emergency_exit {
        restore_native_taskbar_now();
    } else if !clean_handoff_restart {
        restore_native_taskbar_if_taken_over();
    }
    RUNTIME.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(app) = guard.as_mut() {
                app.hub.shutdown();
                if !clean_handoff_restart && app.taskbar.is_native_taken_over() {
                    let _ = app.taskbar.commit_native_takeover(false);
                }
                if let Some(mut st) = app.self_tray.take() {
                    st.remove();
                }
            }
        }
        *cell.borrow_mut() = None;
    });
    if emergency_exit {
        restore_native_taskbar_now();
    } else if !clean_handoff_restart {
        restore_native_taskbar_if_taken_over();
    }
    unsafe { CoUninitialize() };
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}
