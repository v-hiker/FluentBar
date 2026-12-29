use super::*;

impl TaskbarManager {
    pub fn new(
        engine: Arc<RenderEngine>,
        cfg: &Config,
        sys_state: impl Into<Arc<SystemState>>,
        keep_native_preview: bool,
    ) -> windows::core::Result<Box<Self>> {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let hinst = unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default() };
        unsafe {
            let bd_cls = to_wide("BattenBackdrop");
            // Older update helpers discover our overlay and controller by these class names.
            let ov_cls = to_wide("FluentBarOverlay");
            let wc_bd = WNDCLASSW {
                lpfnWndProc: Some(backdrop_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(bd_cls.as_ptr()),
                ..Default::default()
            };
            let wc_ov = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(overlay_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(ov_cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_bd);
            let _ = RegisterClassW(&wc_ov);
        }

        let pinned = scan_pinned_apps(&cfg.pinned_order);
        let mut live_windows = enumerate_live_windows(&HashSet::new());
        let mut window_order_seq = HashMap::new();
        let mut next_window_order_seq = 0u64;
        let mut window_mru_seq = HashMap::new();
        let mut next_window_mru_seq = 0u64;
        stabilize_live_window_order(
            &mut live_windows,
            &mut window_order_seq,
            &mut next_window_order_seq,
            &mut window_mru_seq,
            &mut next_window_mru_seq,
        );
        let native_app_order = NativeAppOrder::default();
        let native_order_refresh = native_order::request();
        let initial_remote_compat = Config::resolve_remote_compat_active(
            cfg.remote_compat_mode,
            crate::native::is_remote_control_session_active(),
        );
        let win_anim = WindowAnimator::new(Arc::clone(&engine));

        let mut mgr = Box::new(Self {
            main_hwnd: HWND::default(),
            engine,
            bars: Vec::new(),
            pinned,
            start_pin_snapshot: None,
            running_order: Vec::new(),
            taskbar_order: cfg.taskbar_order.clone(),
            native_app_order,
            native_order_refresh,
            native_order_requested_at: Instant::now(),
            native_order_dirty: false,
            live_windows,
            window_order_seq,
            next_window_order_seq,
            window_mru_seq,
            next_window_mru_seq,
            multi_window_cycle_state: None,
            flashing: HashMap::new(),
            app_attention: AttentionPulses::default(),
            tray_attention: AttentionPulses::default(),
            last_tray_attention_seen: HashMap::new(),
            last_tray_balloon_seen: HashMap::new(),
            toast_attention_since: toast_clock(),
            icon_attention_since: Instant::now(),
            pending_launch_target: None,
            last_app_context_menu_target: None,
            tray_proxy: None,
            tray_promoted: Vec::new(),
            tray_overflow_list: Vec::new(),
            tray_reg_sync_at: Instant::now(),
            tray_overflow: None,
            app_overflow: None,
            thumbnails: None,
            win_anim,
            plugins: PluginHostManager::new(&cfg.disabled_taskbar_components),
            plugin_width_px: 0,
            icons: IconCache::default(),
            tray_bitmaps: HashMap::new(),
            last_proxy_icon_rects: Vec::new(),
            last_proxy_geom: None,
            last_proxy_placement: None,
            proxy_rebroadcast_after_geom: false,
            last_plugin_slot: None,
            pending_elev_fallback: None,
            pending_toggle_verify: None,
            last_tray_click: None,
            last_tray_mclick: None,
            last_tray_rclick: None,
            native_modal_control: None,
            ime_status: query_ime_status(),
            shell_hook_msg: 0,
            taskbar_created_msg: 0,
            last_explorer_recovery_at: None,
            wts_registered: false,
            pending_cmds: Vec::new(),
            hover_thumb_since: None,
            thumb_grace_until: None,
            thumb_source_bar: None,
            thumb_source_key: None,
            thumb_aim_anchor: None,
            thumb_aim_until: None,
            thumb_aim_last_dist: None,
            thumb_neighbor_dwell: None,
            pending_workarea_refit_at: None,
            dock_auto_w_log: HashMap::new(),
            in_dock_resize: false,
            interact_timer_ms: 0,
            last_fs_check_at: Instant::now(),
            last_screenshot_check_at: Instant::now(),
            last_screenshot_active: false,
            last_host_anchor_check_at: Instant::now(),
            last_fg_exe_check_at: Instant::now(),
            last_native_enforce_check_at: Instant::now(),
            last_occupancy_check_at: Instant::now(),
            last_remote_check_at: Instant::now(),
            remote_compat_active: initial_remote_compat,
            last_any_fullscreen_hidden: false,
            cached_fg_exe: HashMap::new(),
            last_sys_state: sys_state.into(),
            deferred_rebuild_pending: false,
            deferred_rebuild_invalidate_wallpaper: false,
            deferred_rebuild_timer_armed: false,
            deferred_rebuild_first_queued_at: None,
            device_recovery_retries: 0,
            device_recovery_timer_armed: false,
            pending_prebuilt_engine: None,
            open_flyouts: OpenFlyoutFlags::default(),
            vol_osd_until: None,
            is_animating: false,
            attention_wake_armed: false,
            overflow_drag_promote_active: false,
            incoming_promote_drag: None,
            incoming_promote_btn_up_since: None,
            fg_hook: 0,
            fs_loc_hook: 0,
            fs_min_hook: 0,
            last_effective_dark: cfg.is_dark(),
            keep_native_preview,
            edge_preview: EdgeTriggerPreviewOverlay { hwnds: Vec::new() },
            last_takeover_error: None,
            tray_tooltip: None,
            tray_hover: None,
            tray_neighbor_dwell: None,
            tray_tooltip_hot_until: None,
            suppressed_tray_hover_key: None,
            fg_before_bar_click: None,
            last_external_fg: None,
            app_overflow_prev_fg: None,
            native_hide_enforce_until: None,
            fullscreen_transition_grace_until: None,
            last_explicit_activate: None,
            known_fullscreen_monitors: HashMap::new(),
            ime_refresh_stage: 0,
            window_list_refresh_queued: false,
            last_app_switch_at: None,
            last_clock_second_key: (0, 0, 0, 0, 0, 99),
            last_im_flash_at: HashMap::new(),
            pending_native_takeover_since: None,
            pending_takeover_for_explorer_restart: false,
            live_backdrop_luma_rx: None,
            shell_notify_id: 0,
            pinned_dir_stop: None,
            seen_process_starts: HashMap::new(),
            window_icon_handles: HashMap::new(),
            last_icon_sig_sweep_at: Instant::now(),
            icon_refresh_coalesce_armed: false,
            cfg: cfg.clone(),
        });

        let raw_ptr: *mut TaskbarManager = &mut *mgr;
        MANAGER_PTR.store(raw_ptr as isize, std::sync::atomic::Ordering::SeqCst);
        if let Some(wa) = &mut mgr.win_anim {
            wa.bind_ptr();
        }

        // Create a dedicated persistent hidden controller window so main_hwnd, shell hooks,
        // timers, and emergency restore survive monitor rebuilds intact.
        let ctrl_hwnd = unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls = to_wide("FluentBarController");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(overlay_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                hinst,
                None,
            )?;
            let _ = ShowWindow(h, SW_HIDE);
            let _ = ChangeWindowMessageFilterEx(h, WM_APP_EMERGENCY_RESTORE, MSGFLT_ALLOW, None);
            let _ = ChangeWindowMessageFilterEx(h, WM_APP_OPEN_SETTINGS, MSGFLT_ALLOW, None);
            let _ = allow_uipi_window_message(h, WM_APP_HANDOFF_QUIT);
            h
        };
        mgr.main_hwnd = ctrl_hwnd;
        MAIN_OVERLAY_HWND.store(ctrl_hwnd.0 as isize, Ordering::Relaxed);
        mgr.icons = IconCache::new_async(mgr.main_hwnd, crate::taskbar::WM_APP_ICON_CACHE_READY);
        FG_NOTIFY_HWND.store(mgr.main_hwnd.0 as isize, std::sync::atomic::Ordering::SeqCst);
        let tc_name = to_wide("TaskbarCreated");
        mgr.taskbar_created_msg = unsafe { RegisterWindowMessageW(PCWSTR(tc_name.as_ptr())) };
        if mgr.taskbar_created_msg != 0 {
            let _ = allow_uipi_window_message(mgr.main_hwnd, mgr.taskbar_created_msg);
        }
        mgr.wts_registered = register_wts_session_notification(mgr.main_hwnd);

        mgr.rebuild_monitors(cfg)?;

        if mgr.bars.first().is_some() && !mgr.main_hwnd.0.is_null() {
            unsafe {
                let hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(fg_win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                mgr.fg_hook = hook.0 as isize;
                let loc_hook = SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    None,
                    Some(fs_state_win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                mgr.fs_loc_hook = loc_hook.0 as isize;
                let min_hook = SetWinEventHook(
                    EVENT_SYSTEM_MINIMIZESTART,
                    EVENT_SYSTEM_MINIMIZEEND,
                    None,
                    Some(fs_state_win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                mgr.fs_min_hook = min_hook.0 as isize;
                let _ = RegisterShellHookWindow(mgr.main_hwnd);
                let sh_name = to_wide("SHELLHOOK");
                mgr.shell_hook_msg = RegisterWindowMessageW(PCWSTR(sh_name.as_ptr()));
                SetTimer(mgr.main_hwnd, SLOW_TIMER_ID, 1200, None);
                mgr.schedule_next_clock_timer();
            }
            mgr.register_shell_icon_notify();
            mgr.start_pinned_dir_watcher();
            mgr.sync_interact_timer();
        }
        start_ime_watcher(mgr.main_hwnd);
        mgr.sync_ime_watcher_flags();
        mgr.tray_overflow = TrayOverflowPopup::new(Arc::clone(&mgr.engine), mgr.main_hwnd);
        mgr.app_overflow = AppOverflowPopup::new(Arc::clone(&mgr.engine), mgr.main_hwnd);
        mgr.thumbnails = ThumbnailPopup::new(Arc::clone(&mgr.engine), mgr.main_hwnd);
        let tray_overflow_hwnd = mgr
            .tray_overflow
            .as_ref()
            .map(|popup| popup.hwnd)
            .unwrap_or_default();
        mgr.tray_tooltip = TrayTooltipPopup::new(Arc::clone(&mgr.engine), tray_overflow_hwnd);

        mgr.sync_tray_partition();
        mgr.refresh_entries();
        mgr.render_all();
        Ok(mgr)
    }

    pub fn engine_arc(&self) -> Arc<RenderEngine> {
        Arc::clone(&self.engine)
    }

    pub fn bars_active(&self) -> bool {
        self.cfg.hide_native_taskbar || self.keep_native_preview
    }

    pub fn any_fullscreen_hidden(&self) -> bool {
        self.bars.iter().any(|b| b.hidden_for_fullscreen)
    }

    pub fn control_anchor_on_monitor(&self, mon: &MonitorDesc, kind: BarControlKind) -> POINT {
        let bar = self
            .bars
            .iter()
            .find(|b| b.mon.handle == mon.handle)
            .or_else(|| self.bars.iter().find(|b| b.mon.is_primary))
            .or_else(|| self.bars.first());
        if let Some(bar) = bar {
            let sc = bar.scale.max(1.0);
            let mut rect = bar.control_rect(kind);
            if rect.w <= 0.0 {
                rect = match kind {
                    BarControlKind::Search | BarControlKind::TaskView => bar.start_rect,
                    BarControlKind::QuickSettings => bar.clock_rect,
                    _ => rect,
                };
            }
            if self.cfg.bar_edge.is_vertical() {
                let bar_edge_x = if self.cfg.bar_edge == BarEdge::Left {
                    bar.bar_x + bar.bar_w
                } else {
                    bar.bar_x
                };
                if rect.w > 0.0 {
                    return POINT {
                        x: bar_edge_x,
                        y: bar.ov_y + ((rect.y + rect.h * 0.5) * sc).round() as i32,
                    };
                }
                return POINT {
                    x: bar_edge_x,
                    y: match kind {
                        BarControlKind::QuickSettings
                        | BarControlKind::Clock
                        | BarControlKind::Notifications => bar.bar_y + bar.bar_h,
                        _ => bar.bar_y + (28.0 * sc).round() as i32,
                    },
                };
            }
            let bar_edge_y = if self.cfg.bar_edge == BarEdge::Top {
                bar.bar_y + bar.bar_h
            } else {
                bar.bar_y
            };
            if rect.w > 0.0 {
                return POINT {
                    x: bar.ov_x + ((rect.x + rect.w * 0.5) * sc).round() as i32,
                    y: bar_edge_y,
                };
            }
        }
        if self.cfg.bar_edge.is_vertical() {
            let wa = mon.work_area();
            let ax = if self.cfg.bar_edge == BarEdge::Left {
                mon.bounds.left + self.cfg.bar_height
            } else {
                mon.bounds.right - self.cfg.bar_height
            };
            let ay = match kind {
                BarControlKind::QuickSettings | BarControlKind::Clock | BarControlKind::Notifications => {
                    mon.bounds.bottom - 24
                }
                _ => match self.cfg.icon_align {
                    IconAlign::Left => wa.top + 26,
                    IconAlign::Right => (mon.bounds.bottom - 260).max(wa.top + 26),
                    IconAlign::Center => (mon.bounds.top + mon.bounds.bottom) / 2,
                },
            };
            return POINT { x: ax, y: ay };
        }
        let ay = if self.cfg.bar_edge == BarEdge::Top {
            mon.bounds.top + self.cfg.bar_height
        } else {
            mon.bounds.bottom - self.cfg.bar_height
        };
        let wa = mon.work_area();
        let ax = match kind {
            BarControlKind::QuickSettings | BarControlKind::Clock | BarControlKind::Notifications => {
                mon.bounds.right - 24
            }
            _ => match self.cfg.icon_align {
                IconAlign::Left => wa.left + 26,
                IconAlign::Right => (mon.bounds.right - 260).max(wa.left + 26),
                IconAlign::Center => (mon.bounds.left + mon.bounds.right) / 2,
            },
        };
        POINT { x: ax, y: ay }
    }

    pub fn set_edge_trigger_preview(&mut self, thickness_px: Option<i32>) {
        let mons: Vec<MonitorDesc> = self.bars.iter().map(|b| b.mon.clone()).collect();
        let accent = ThemePalette::from_config(&self.cfg).accent;
        self.edge_preview
            .sync(&mons, self.cfg.bar_edge, thickness_px, accent);
    }

    pub fn has_presented_bar(&self) -> bool {
        self.all_bars_presented()
    }

    pub fn all_bars_presented(&self) -> bool {
        !self.bars.is_empty()
            && self.bars.iter().all(|b| {
                b.first_frame_presented
                    && b.present_gen == b.surface.device_generation
                    && !b.surface.needs_recover_redraw
            })
    }

    pub fn last_external_fg_hwnd(&self) -> Option<HWND> {
        self.last_external_fg.map(|(h, _)| HWND(h as *mut _))
    }

    pub fn sync_ime_watcher_flags(&self) {
        let show_ime = self
            .bars
            .iter()
            .any(|b| self.cfg.effective_show_ime(b.mon.is_primary));
        let kb_hook_active = crate::native::is_global_hotkey_hook_active();
        set_ime_watcher_flags(show_ime, kb_hook_active);
    }

    #[allow(dead_code)]
    pub(super) fn query_current_ime_status(&self) -> ImeStatus {
        crate::taskbar::ime::query_ime_status_for(self.last_external_fg_hwnd())
    }

    #[allow(dead_code)]
    pub(super) fn schedule_ime_refresh(&mut self) {
        if self.main_hwnd.0.is_null() {
            return;
        }
        self.ime_refresh_stage = 0;
        if let Some(delay) = next_ime_refresh_delay_ms(0) {
            unsafe {
                let _ = SetTimer(self.main_hwnd, IME_REFRESH_TIMER_ID, delay, None);
            }
        }
    }

    pub fn refresh_ime_status(&mut self) {
        request_ime_refresh_async(self.last_external_fg_hwnd());
    }

    pub(super) fn sync_interact_timer(&mut self) {
        if self.main_hwnd.0.is_null() {
            return;
        }
        let active_interaction = self.tray_hover.is_some()
            || self.tray_neighbor_dwell.is_some()
            || self.hover_thumb_since.is_some()
            || self.thumb_grace_until.is_some()
            || self.thumb_neighbor_dwell.is_some()
            || self.thumb_aim_until.is_some()
            || self.incoming_promote_drag.is_some()
            || self.thumbnails.as_ref().is_some_and(|t| t.visible)
            || self.tray_tooltip.as_ref().is_some_and(|t| t.visible)
            || self.bars.iter().any(|b| {
                b.cursor_local.is_some()
                    || b.hovered_slot.is_some()
                    || b.hovered_control.is_some()
                    || b.drag_from.is_some()
                    || b.tray_drag_id.is_some()
                    || (!b.hidden_for_fullscreen
                        && !b.auto_hidden
                        && b.pre_hidden_for_fullscreen_until.is_none()
                        && bar_has_unsettled_dock_motion(b))
            });
        let pending_fs_confirm = self.bars.iter().any(|b| {
            b.fullscreen_detected_since.is_some() || b.pre_hidden_for_fullscreen_until.is_some()
        });
        let desired = compute_interact_timer_ms(
            active_interaction,
            self.cfg.is_auto_hide_active()
                || self.cfg.maximized_bar_style != MaximizedBarStyle::Keep,
            self.pending_workarea_refit_at.is_some(),
            pending_fs_confirm,
            self.native_hide_enforce_until.is_some(),
        );
        if desired != self.interact_timer_ms {
            unsafe {
                if desired == 0 {
                    let _ = KillTimer(self.main_hwnd, INTERACT_TIMER_ID);
                } else {
                    let _ = SetTimer(self.main_hwnd, INTERACT_TIMER_ID, desired, None);
                }
            }
            self.interact_timer_ms = desired;
        }
    }

    pub fn is_native_taken_over(&self) -> bool {
        self.cfg.hide_native_taskbar && self.tray_proxy.is_some()
    }

    pub fn is_native_takeover_pending(&self) -> bool {
        self.pending_native_takeover_since.is_some()
    }

    pub fn cancel_pending_native_takeover(&mut self) {
        self.pending_native_takeover_since = None;
        self.pending_takeover_for_explorer_restart = false;
        if !self.main_hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.main_hwnd, TAKEOVER_READY_TIMER_ID);
            }
        }
    }

    fn pause_takeover_while_explorer_restarts(&mut self) {
        self.native_hide_enforce_until = None;
        self.pending_workarea_refit_at = None;
        self.clear_tray_hover_immediately();
        self.tray_proxy = None;
        self.last_proxy_geom = None;
        self.last_proxy_placement = None;
        self.last_proxy_icon_rects.clear();
        self.proxy_rebroadcast_after_geom = false;
        crate::native::pause_native_takeover_for_explorer_restart();
        for b in &mut self.bars {
            b.fullscreen_seam.hide();
            unsafe {
                enforce_bar_z_order(b, &self.cfg, false, None);
            }
        }
    }

    pub fn begin_or_defer_native_takeover(&mut self, for_explorer_restart: bool) -> TakeoverAttempt {
        let now = Instant::now();
        let waited_ms = self
            .pending_native_takeover_since
            .map(|since| now.saturating_duration_since(since).as_millis() as u64)
            .unwrap_or(0);
        match crate::native::probe_explorer_takeover_readiness(waited_ms) {
            crate::native::ExplorerTakeoverReadiness::WaitingForShellTray => {
                if self.pending_native_takeover_since.is_none() {
                    self.pending_native_takeover_since = Some(now);
                    self.pending_takeover_for_explorer_restart = for_explorer_restart;
                    crate::native::crash_diag::log_takeover_event(&format!(
                        "deferred reason=waiting_shell_tray for_explorer_restart={for_explorer_restart}"
                    ));
                } else {
                    self.pending_takeover_for_explorer_restart |= for_explorer_restart;
                }
                if for_explorer_restart {
                    self.pause_takeover_while_explorer_restarts();
                }
                if !self.main_hwnd.0.is_null() {
                    unsafe {
                        let _ = SetTimer(
                            self.main_hwnd,
                            TAKEOVER_READY_TIMER_ID,
                            TAKEOVER_READY_POLL_MS,
                            None,
                        );
                    }
                }
                TakeoverAttempt::Deferred
            }
            crate::native::ExplorerTakeoverReadiness::WaitingForXamlBridge {
                explorer_pid,
                explorer_age_ms,
            } => {
                if self.pending_native_takeover_since.is_none() {
                    self.pending_native_takeover_since = Some(now);
                    self.pending_takeover_for_explorer_restart = for_explorer_restart;
                    crate::native::crash_diag::log_takeover_event(&format!(
                        "deferred reason=waiting_xaml_bridge explorer_pid={explorer_pid} age_ms={explorer_age_ms:?} for_explorer_restart={for_explorer_restart}"
                    ));
                } else {
                    self.pending_takeover_for_explorer_restart |= for_explorer_restart;
                }
                if for_explorer_restart {
                    self.pause_takeover_while_explorer_restarts();
                }
                if !self.main_hwnd.0.is_null() {
                    unsafe {
                        let _ = SetTimer(
                            self.main_hwnd,
                            TAKEOVER_READY_TIMER_ID,
                            TAKEOVER_READY_POLL_MS,
                            None,
                        );
                    }
                }
                TakeoverAttempt::Deferred
            }
            crate::native::ExplorerTakeoverReadiness::Ready => {
                if self.pending_native_takeover_since.is_some() {
                    crate::native::crash_diag::log_takeover_event(&format!(
                        "ready waited_ms={waited_ms} for_explorer_restart={for_explorer_restart}"
                    ));
                }
                self.cancel_pending_native_takeover();
                if self.commit_native_takeover(true) {
                    TakeoverAttempt::Committed
                } else {
                    TakeoverAttempt::Failed
                }
            }
            crate::native::ExplorerTakeoverReadiness::ReadyAfterTimeout {
                explorer_pid,
                explorer_age_ms,
            } => {
                crate::native::crash_diag::log_takeover_event(&format!(
                    "proceed_after_timeout waited_ms={waited_ms} explorer_pid={explorer_pid} age_ms={explorer_age_ms:?} for_explorer_restart={for_explorer_restart}"
                ));
                self.cancel_pending_native_takeover();
                if self.commit_native_takeover(true) {
                    TakeoverAttempt::Committed
                } else {
                    TakeoverAttempt::Failed
                }
            }
        }
    }

    pub(super) fn register_shell_icon_notify(&mut self) {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::UI::Shell::{
            FOLDERID_Desktop, ILFree, SHChangeNotifyDeregister, SHChangeNotifyEntry,
            SHChangeNotifyRegister, SHGetKnownFolderIDList, SHCNE_ASSOCCHANGED, SHCNE_UPDATEIMAGE,
            SHCNE_UPDATEITEM, SHCNRF_NewDelivery, SHCNRF_ShellLevel,
        };
        if self.main_hwnd.0.is_null() {
            return;
        }
        if self.shell_notify_id != 0 {
            unsafe {
                let _ = SHChangeNotifyDeregister(self.shell_notify_id);
            }
            self.shell_notify_id = 0;
        }
        let _ = allow_uipi_window_message(self.main_hwnd, WM_APP_SHELL_NOTIFY);
        unsafe {
            let pidl = SHGetKnownFolderIDList(&FOLDERID_Desktop, 0, HANDLE::default())
                .unwrap_or(std::ptr::null_mut());
            let entry = SHChangeNotifyEntry {
                pidl,
                fRecursive: BOOL(1),
            };
            let events = (SHCNE_ASSOCCHANGED.0 | SHCNE_UPDATEIMAGE.0 | SHCNE_UPDATEITEM.0) as i32;
            let id = SHChangeNotifyRegister(
                self.main_hwnd,
                SHCNRF_ShellLevel | SHCNRF_NewDelivery,
                events,
                WM_APP_SHELL_NOTIFY,
                1,
                &entry,
            );
            if !pidl.is_null() {
                ILFree(Some(pidl));
            }
            self.shell_notify_id = id;
        }
    }

    pub(super) fn start_pinned_dir_watcher(&mut self) {
        use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::Storage::FileSystem::{
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
        };
        use windows::Win32::System::Threading::{WaitForMultipleObjects, WaitForSingleObject, INFINITE};

        if self.main_hwnd.0.is_null() || self.pinned_dir_stop.is_some() {
            return;
        }
        let Some(ad) = std::env::var_os("APPDATA").map(std::path::PathBuf::from) else {
            return;
        };
        let dir = ad
            .join("Microsoft")
            .join("Internet Explorer")
            .join("Quick Launch")
            .join("User Pinned")
            .join("TaskBar");
        if !dir.is_dir() {
            return;
        }
        let Some(stop) = StopEventGuard::new().map(Arc::new) else {
            return;
        };
        let stop_thread = Arc::clone(&stop);
        let notify_raw = self.main_hwnd.0 as isize;
        let spawned = std::thread::Builder::new()
            .name("batten-pinned-watch".into())
            .spawn(move || {
                let wide = to_wide(&dir.to_string_lossy());
                let flags = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
                let dir_handle = unsafe {
                    FindFirstChangeNotificationW(PCWSTR(wide.as_ptr()), false, flags)
                };
                let Ok(dir_handle) = dir_handle else {
                    return;
                };
                if dir_handle.is_invalid() {
                    return;
                }
                let stop_handle = stop_thread.handle();
                loop {
                    let wait = unsafe {
                        WaitForMultipleObjects(&[stop_handle, dir_handle], false, INFINITE)
                    };
                    if wait == WAIT_OBJECT_0 {
                        break;
                    }
                    if wait.0 == WAIT_OBJECT_0.0 + 1 {
                        // Coalesce rapid installer shortcut writes while staying responsive to stop.
                        if unsafe { WaitForSingleObject(stop_handle, 200) } != WAIT_TIMEOUT {
                            break;
                        }
                        if unsafe { FindNextChangeNotification(dir_handle) }.is_err() {
                            break;
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(notify_raw as *mut _),
                                WM_APP_PINNED_DIR_CHANGED,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    } else {
                        break;
                    }
                }
                unsafe {
                    let _ = FindCloseChangeNotification(dir_handle);
                }
            });
        if spawned.is_ok() {
            self.pinned_dir_stop = Some(stop);
        }
    }

    pub(super) fn finish_explorer_restart_recovery(&mut self) {
        self.register_shell_icon_notify();
        self.queue_global_icon_refresh_coalesced();
        self.sync_workarea_for_config(&self.cfg);
        if let Some(proxy) = &self.tray_proxy {
            proxy.reset_harvest_for_explorer_restart();
        }
        let cfg = self.cfg.clone();
        self.device_recovery_retries = 0;
        if self.engine.is_device_lost()
            || self.engine.is_warp
            || self.bars.is_empty()
            || self.monitors_layout_changed(&cfg)
        {
            self.queue_deferred_rebuild(false);
        } else {
            self.refresh_in_place_after_system_event();
        }
        self.pending_cmds.push(BarCommand::ExplorerRestarted);
    }

    pub(super) fn poll_pending_native_takeover(&mut self) {
        if !self.is_native_takeover_pending() {
            if !self.main_hwnd.0.is_null() {
                unsafe {
                    let _ = KillTimer(self.main_hwnd, TAKEOVER_READY_TIMER_ID);
                }
            }
            return;
        }
        let for_restart = self.pending_takeover_for_explorer_restart;
        match self.begin_or_defer_native_takeover(for_restart) {
            TakeoverAttempt::Deferred => {}
            TakeoverAttempt::Committed => {
                if for_restart {
                    self.finish_explorer_restart_recovery();
                }
                self.pending_cmds
                    .push(BarCommand::DeferredTakeoverCompleted(true));
            }
            TakeoverAttempt::Failed => {
                self.pending_cmds
                    .push(BarCommand::DeferredTakeoverCompleted(false));
            }
        }
    }

    pub(super) fn host_overlay_above_anchor(&self) -> Option<HWND> {
        self.tray_proxy
            .as_ref()
            .map(|p| p.hwnd)
            .filter(|&h| unsafe { IsWindow(h).as_bool() && IsWindowVisible(h).as_bool() })
            .or_else(|| self.plugins.primary_overlay_anchor())
    }

    pub fn sync_host_z_anchor_atomics(&self) {
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let ov_raw = self
            .bars
            .get(host_idx)
            .map(|b| b.overlay_hwnd.0 as isize)
            .unwrap_or(0);
        let bd_raw = self
            .bars
            .get(host_idx)
            .filter(|b| {
                matches!(
                    self.cfg.material,
                    BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
                ) && b.rounded_backdrop.is_some()
            })
            .map(|b| b.backdrop_hwnd.0 as isize)
            .unwrap_or(0);
        let anchor_raw = self.host_overlay_above_anchor().map(|h| h.0 as isize).unwrap_or(0);
        HOST_OVERLAY_HWND_ATOMIC.store(ov_raw, std::sync::atomic::Ordering::Relaxed);
        HOST_BACKDROP_HWND_ATOMIC.store(bd_raw, std::sync::atomic::Ordering::Relaxed);
        HOST_ABOVE_ANCHOR_ATOMIC.store(anchor_raw, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn ensure_host_overlay_below_anchor(&self) {
        let screenshot_active = if self.bars_active() {
            crate::native::is_screenshot_overlay_active()
        } else {
            false
        };
        self.ensure_host_overlay_below_anchor_with_screenshot(screenshot_active);
    }

    pub fn ensure_host_overlay_below_anchor_with_screenshot(&self, screenshot_active: bool) {
        self.sync_host_z_anchor_atomics();
        if !self.bars_active() || screenshot_active {
            return;
        }
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let Some(hb) = self.bars.get(host_idx) else {
            return;
        };
        if hb.hidden_for_fullscreen || hb.auto_hidden || hb.pre_hidden_for_fullscreen_until.is_some() {
            return;
        }
        let Some(anchor) = self.host_overlay_above_anchor() else {
            return;
        };
        unsafe {
            if !IsWindow(hb.overlay_hwnd).as_bool()
                || !IsWindowVisible(hb.overlay_hwnd).as_bool()
                || !IsWindow(anchor).as_bool()
                || !IsWindowVisible(anchor).as_bool()
                || (GetWindowLongPtrW(anchor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) == 0
            {
                return;
            }
            if crate::native::pick_lower_in_z_order(anchor, hb.overlay_hwnd) == anchor {
                let _ = SetWindowPos(
                    hb.overlay_hwnd,
                    anchor,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
                if matches!(
                    self.cfg.material,
                    BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic
                ) && hb.rounded_backdrop.is_some()
                    && IsWindowVisible(hb.backdrop_hwnd).as_bool()
                {
                    let _ = SetWindowPos(
                        hb.backdrop_hwnd,
                        hb.overlay_hwnd,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
        }
    }

    pub(super) fn queue_self_tray_sync_if_missing(&mut self) {
        if !self
            .pending_cmds
            .iter()
            .any(|c| matches!(c, BarCommand::SyncSelfTray))
        {
            self.pending_cmds.push(BarCommand::SyncSelfTray);
        }
    }

    pub fn rescan_tray_icons(&mut self) -> bool {
        if !self.cfg.hide_native_taskbar {
            return false;
        }
        enforce_native_taskbar_hidden();
        let sent = self
            .tray_proxy
            .as_ref()
            .is_some_and(|proxy| proxy.rescan_tray_icons());
        if sent {
            self.proxy_rebroadcast_after_geom = true;
        }
        self.sync_tray_partition();
        self.queue_self_tray_sync_if_missing();
        for bar in &mut self.bars {
            bar.needs_render = true;
        }
        self.render_dirty_bars();
        sent
    }

    pub fn last_takeover_error(&self) -> Option<&str> {
        self.last_takeover_error.as_deref()
    }

    pub fn release_hosted_windows(&mut self) -> bool {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        if !self.plugins.restore_all() {
            self.record_takeover_failure("plugin_restore_pending".to_owned());
            return false;
        }
        self.plugin_width_px = 0;
        self.last_plugin_slot = None;
        if let Some(proxy) = &self.tray_proxy {
            proxy.sync_plugin_clip();
        }
        true
    }

    pub(super) fn record_takeover_failure(&mut self, msg: String) {
        eprintln!("[Batten] native takeover failed: {msg}");
        self.last_takeover_error = Some(msg.clone());
        let dir = crate::config::Config::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("takeover_diag.log"), format!("{msg}\n"));
    }

    pub fn max_refresh_hz(&self) -> u32 {
        self.bars
            .iter()
            .map(|b| b.mon.refresh_hz.max(60))
            .max()
            .unwrap_or_else(crate::native::max_display_refresh_hz)
    }

    /// Commits native Explorer taskbar takeover ONLY after confirming all replacement bars exist
    /// and cleanly presented a frame on their current device generation (`EndDraw -> Present -> Commit`).
    pub fn commit_native_takeover(&mut self, want_hide: bool) -> bool {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        self.last_takeover_error = None;
        if !want_hide {
            self.cancel_pending_native_takeover();
            if !self.release_hosted_windows() {
                return false;
            }
            let had_takeover = self.is_native_taken_over()
                || crate::native::has_active_native_takeover_state();
            let shield_hwnd = self
                .bars
                .first()
                .filter(|b| unsafe { IsWindowVisible(b.overlay_hwnd).as_bool() })
                .map(|b| bar_bottom_visible_hwnd(b, &self.cfg));
            self.native_hide_enforce_until = None;
            self.pending_workarea_refit_at = None;
            self.clear_tray_hover_immediately();
            self.tray_proxy = None;
            self.last_proxy_geom = None;
            self.last_proxy_placement = None;
            self.last_proxy_icon_rects.clear();
            self.proxy_rebroadcast_after_geom = false;
            let mut restore_ok = if had_takeover {
                restore_native_taskbar_shielded(shield_hwnd)
            } else {
                true
            };
            self.cfg.hide_native_taskbar = false;
            if !self.bars_active() {
                for b in &mut self.bars {
                    b.fullscreen_seam.hide();
                    unsafe {
                        enforce_bar_z_order(b, &self.cfg, false, None);
                    }
                }
                unsafe {
                    let _ = DwmFlush();
                }
            }
            if had_takeover && !restore_ok {
                restore_ok = crate::native::restore_native_taskbar_now_verified();
                if !restore_ok {
                    self.record_takeover_failure("restore_native_taskbar_failed".to_string());
                    crate::native::crash_diag::log_restore_event(
                        "commit_native_takeover(false) unshielded retry still unverified",
                    );
                }
            }
            promote_native_taskbars_topmost();
            if had_takeover {
                let _ = TrayProxy::repopulate_native_tray();
            }
            self.sync_tray_partition();
            self.sync_host_z_anchor_atomics();
            self.render_all();
            return true;
        }
        if self.bars.is_empty() {
            if crate::native::has_active_native_takeover_state() {
                let _ = unregister_appbar();
            }
            self.record_takeover_failure("no_bars".to_string());
            return false;
        }
        if !self.all_bars_presented() {
            for idx in 0..self.bars.len() {
                self.render_bar_for_takeover(idx);
            }
        }
        if !self.all_bars_presented() {
            if crate::native::has_active_native_takeover_state() {
                let _ = unregister_appbar();
            }
            self.record_takeover_failure("first_frame_not_presented".to_string());
            return false;
        }

        // Cover-first: reveal pre-rendered Batten surfaces over the taskbar strip and flush DWM
        // BEFORE hiding Explorer's native taskbar underneath so no black uncomposited gap is exposed.
        unsafe {
            let _ = DwmFlush();
        }
        for idx in 0..self.bars.len() {
            let active_fs = if self.cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor(&self.bars[idx].mon)
            } else {
                None
            };
            let hide_fs = active_fs.is_some();
            self.bars[idx].last_fullscreen_hwnd = active_fs.map(|h| h.0 as isize);
            self.bars[idx].fullscreen_summoned_for = None;
            self.bars[idx].fullscreen_detected_since = None;
            self.bars[idx].pre_hidden_for_fullscreen_until = None;
            self.bars[idx].hidden_for_fullscreen = hide_fs;
            let vis = !hide_fs && !self.cfg.is_auto_hide_active();
            unsafe {
                enforce_bar_z_order(&self.bars[idx], &self.cfg, vis, None);
            }
        }
        unsafe {
            let _ = DwmFlush();
        }

        let preserve_native = self.bars.first().is_some_and(|b0| {
            let thickness = if self.cfg.bar_edge.is_vertical() {
                b0.bar_w
            } else {
                b0.bar_h
            };
            should_preserve_native_workarea(
                self.cfg.bar_style,
                self.cfg.is_auto_hide_active(),
                self.cfg.bar_edge,
                thickness,
            )
        });

        // Step A: Hide Explorer's native taskbars underneath the Batten cover BEFORE creating TrayProxy.
        if !set_native_taskbar_visible_ex(false, !preserve_native) {
            for b in &self.bars {
                unsafe {
                    enforce_bar_z_order(b, &self.cfg, false, None);
                }
            }
            let detail = crate::native::last_takeover_error()
                .unwrap_or_else(|| "set_native_taskbar_visible_failed".to_string());
            self.record_takeover_failure(detail);
            return false;
        }

        // Step B: Register persistent AppBar ONLY when not preserving Explorer's matching 48px band.
        if !preserve_native
            && self.cfg.bar_style == BarStyle::Windows11
            && !self.cfg.is_auto_hide_active()
        {
            if let Some(b0) = self.bars.first() {
                let registered_appbar = register_appbar(
                    self.main_hwnd,
                    self.cfg.bar_edge,
                    RECT {
                        left: b0.bar_x,
                        top: b0.bar_y,
                        right: b0.bar_x + b0.bar_w,
                        bottom: b0.bar_y + b0.bar_h,
                    },
                );
                if !registered_appbar {
                    for b in &self.bars {
                        unsafe {
                            enforce_bar_z_order(b, &self.cfg, false, None);
                        }
                    }
                    crate::native::restore_native_taskbar_if_taken_over();
                    self.record_takeover_failure("register_appbar_failed".to_string());
                    return false;
                }
            }
        } else {
            let _ = unregister_appbar();
        }

        // Step C: Start TrayProxy host after native bars are hidden cleanly
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let init_rc = self
            .bars
            .get(host_idx)
            .or_else(|| self.bars.first())
            .map(|b| RECT {
                left: b.bar_x,
                top: b.bar_y,
                right: b.bar_x + b.bar_w,
                bottom: b.bar_y + b.bar_h,
            })
            .unwrap_or(RECT {
                left: 0,
                top: 1032,
                right: 1920,
                bottom: 1080,
            });
        let host_initial_vis = self
            .bars
            .get(host_idx)
            .or_else(|| self.bars.first())
            .is_some_and(|b| {
                !b.hidden_for_fullscreen && !b.auto_hidden && !self.cfg.is_auto_hide_active()
            });
        if self.tray_proxy.is_none() {
            self.tray_proxy = TrayProxy::start(
                self.main_hwnd,
                &self.engine,
                init_rc,
                self.cfg.bar_edge,
                host_initial_vis,
            );
            self.sync_tray_blink_replacement();
            self.last_proxy_geom = None;
            self.last_proxy_placement = None;
            self.last_proxy_icon_rects.clear();
            self.proxy_rebroadcast_after_geom = false;
            if let Some(pop) = &mut self.tray_overflow {
                if let Some(p) = &self.tray_proxy {
                    pop.set_placement_store(p.placement_arc());
                }
            }
        }
        if self.tray_proxy.is_none() {
            for b in &self.bars {
                unsafe {
                    enforce_bar_z_order(b, &self.cfg, false, None);
                }
            }
            self.cfg.hide_native_taskbar = false;
            crate::native::restore_native_taskbar_if_taken_over();
            self.record_takeover_failure("tray_proxy_start_failed".to_string());
            return false;
        }

        // Step D: Commit active takeover state, adopt plugins, and reveal ALL monitor bars
        self.cfg.hide_native_taskbar = true;
        if let (Some(pop), Some(proxy)) = (&mut self.tray_overflow, &self.tray_proxy) {
            pop.set_placement_store(proxy.placement_arc());
        }
        let proxy_hwnd = self.tray_proxy.as_ref().map(|p| p.hwnd);
        let host_mon = self
            .bars
            .get(host_idx)
            .or_else(|| self.bars.first())
            .map(|b| b.mon.clone());
        self.plugins.set_diag_tray_count(self.tray_proxy.as_ref().map(|p| p.icon_count()).unwrap_or(0));
        self.plugin_width_px = self.plugins.scan_and_adopt(
            self.main_hwnd,
            proxy_hwnd,
            host_mon.as_ref(),
            self.cfg.bar_edge,
        );

        for idx in 0..self.bars.len() {
            let active_fs = if self.cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor(&self.bars[idx].mon)
            } else {
                None
            };
            let hide_fs = active_fs.is_some();
            self.bars[idx].last_fullscreen_hwnd = active_fs.map(|h| h.0 as isize);
            self.bars[idx].fullscreen_summoned_for = None;
            self.bars[idx].fullscreen_detected_since = None;
            self.bars[idx].pre_hidden_for_fullscreen_until = None;
            self.bars[idx].hidden_for_fullscreen = hide_fs;
            if !self.cfg.is_auto_hide_active() {
                self.bars[idx].auto_hidden = false;
                self.bars[idx].auto_hide_hover_since = None;
                self.bars[idx].auto_hide_leave_since = None;
                self.bars[idx].auto_hide_slide.snap(0.0);
                self.bars[idx].surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
                let _ = self.bars[idx].surface.commit_transform();
            }
            let vis = !self.bars[idx].hidden_for_fullscreen && !self.bars[idx].auto_hidden;
            if idx == host_idx {
                if let Some(p) = &self.tray_proxy {
                    p.set_visible(vis);
                    if vis {
                        p.keep_topmost(
                            true,
                            bar_bottom_visible_hwnd(&self.bars[idx], &self.cfg),
                        );
                    }
                }
            }
            let above_anchor = if idx == host_idx {
                self.host_overlay_above_anchor()
            } else {
                None
            };
            unsafe {
                enforce_bar_z_order(&self.bars[idx], &self.cfg, vis, above_anchor);
            }
        }
        self.native_hide_enforce_until = Some(Instant::now() + Duration::from_secs(2));
        self.sync_interact_timer();
        self.sync_tray_partition();
        self.sync_host_z_anchor_atomics();
        self.render_all();
        true
    }

    /// Renders and reveals replacement bars using `real_cfg` BEFORE signaling an existing instance
    /// to hand off via `WM_APP_HANDOFF_QUIT`, ensuring zero visual flash across restarts.
    pub fn prepare_and_reveal_for_handoff(&mut self, real_cfg: &Config) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let mut handoff_cfg = real_cfg.clone();
        handoff_cfg.hide_native_taskbar = false;
        self.update_config(&handoff_cfg);
        for idx in 0..self.bars.len() {
            self.render_bar_for_takeover(idx);
        }
        unsafe {
            let _ = DwmFlush();
        }
        for idx in 0..self.bars.len() {
            let active_fs = if handoff_cfg.fullscreen_avoidance {
                crate::native::active_fullscreen_hwnd_on_monitor(&self.bars[idx].mon)
            } else {
                None
            };
            let hide_fs = active_fs.is_some();
            self.bars[idx].last_fullscreen_hwnd = active_fs.map(|h| h.0 as isize);
            self.bars[idx].fullscreen_summoned_for = None;
            self.bars[idx].fullscreen_detected_since = None;
            self.bars[idx].pre_hidden_for_fullscreen_until = None;
            self.bars[idx].hidden_for_fullscreen = hide_fs;
            let vis = !hide_fs && !handoff_cfg.is_auto_hide_active();
            unsafe {
                enforce_bar_z_order(&self.bars[idx], &handoff_cfg, vis, None);
            }
        }
        unsafe {
            let _ = DwmFlush();
        }
    }

    pub fn rebuild_monitors(&mut self, cfg: &Config) -> windows::core::Result<()> {
        self.rebuild_monitors_with_engine(cfg, None)
    }

    pub(super) fn rebuild_monitors_with_engine(
        &mut self,
        cfg: &Config,
        prebuilt_engine: Option<RenderEngine>,
    ) -> windows::core::Result<()> {
        self.rebuild_monitors_with_engine_ex(cfg, prebuilt_engine, true)
    }

    pub(super) fn rebuild_monitors_with_engine_ex(
        &mut self,
        cfg: &Config,
        prebuilt_engine: Option<RenderEngine>,
        preserve_wallpaper: bool,
    ) -> windows::core::Result<()> {
        let t_total = Instant::now();
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let _diag = crate::native::crash_diag::enter_diag_op(
            crate::native::crash_diag::DiagOp::RebuildMonitors,
            self.bars.len() as u64,
        );
        struct HwndGuard(HWND);
        impl Drop for HwndGuard {
            fn drop(&mut self) {
                if !self.0.0.is_null() {
                    unsafe {
                        let _ = DestroyWindow(self.0);
                    }
                }
            }
        }
        struct PartialBarsGuard(Vec<BarViewState>);
        impl Drop for PartialBarsGuard {
            fn drop(&mut self) {
                for b in self.0.drain(..) {
                    let (ov, bd) = (b.overlay_hwnd, b.backdrop_hwnd);
                    drop(b);
                    unsafe {
                        let _ = DestroyWindow(ov);
                        let _ = DestroyWindow(bd);
                    }
                }
            }
        }

        let monitors = crate::native::enumerate_monitors();
        let filtered: Vec<MonitorDesc> = match cfg.multi_monitor_mode {
            MultiMonitorMode::PrimaryOnly => monitors.into_iter().filter(|m| m.is_primary).collect(),
            MultiMonitorMode::AllMonitors => monitors,
        };
        if filtered.is_empty() {
            return Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL,
            ));
        }

        let replacement_engine = if let Some(fresh) = prebuilt_engine {
            Some(fresh)
        } else if self.engine.is_device_lost() {
            Some(RenderEngine::new()?)
        } else if self.engine.is_warp {
            RenderEngine::new_hardware_only().ok()
        } else {
            None
        };
        if let Some(fresh) = replacement_engine {
            crate::render::reset_shared_winrt_compositor();
            self.engine = Arc::new(fresh);
            self.icons.clear();
            self.tray_bitmaps.clear();
            self.tray_overflow = None;
            self.app_overflow = None;
            self.thumbnails = None;
            self.tray_tooltip = None;
            self.win_anim = None;
            if let Some(proxy) = &mut self.tray_proxy {
                proxy.rebind_dcomp(&self.engine);
            }
            if !self.main_hwnd.0.is_null() {
                self.tray_overflow =
                    TrayOverflowPopup::new(Arc::clone(&self.engine), self.main_hwnd);
                self.app_overflow =
                    AppOverflowPopup::new(Arc::clone(&self.engine), self.main_hwnd);
                self.thumbnails =
                    ThumbnailPopup::new(Arc::clone(&self.engine), self.main_hwnd);
                let tray_overflow_hwnd = self
                    .tray_overflow
                    .as_ref()
                    .map(|popup| popup.hwnd)
                    .unwrap_or_default();
                self.tray_tooltip =
                    TrayTooltipPopup::new(Arc::clone(&self.engine), tray_overflow_hwnd);
                self.win_anim = WindowAnimator::new(Arc::clone(&self.engine));
                if let Some(wa) = &mut self.win_anim {
                    wa.bind_ptr();
                }
            }
        }

        sync_running_order(&self.pinned, &self.live_windows, &mut self.running_order);

        let hinst = unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default() };
        let bd_cls = to_wide("BattenBackdrop");
        let ov_cls = to_wide("FluentBarOverlay");

        let mut new_bars = PartialBarsGuard(Vec::with_capacity(filtered.len()));
        let mut pending_appbar: Option<(HWND, BarEdge, RECT)> = None;

        for (idx, mon) in filtered.into_iter().enumerate() {
            let geom = compute_bar_geometry(&mon, cfg, None, self.keep_native_preview);
            let bd_title = to_wide(&format!("BattenBackdrop_{idx}"));
            let ov_title = to_wide(&format!("BattenOverlay_{idx}"));

            unsafe {
                let backdrop_hwnd = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST
                        | WS_EX_NOACTIVATE
                        | WS_EX_TRANSPARENT,
                    PCWSTR(bd_cls.as_ptr()),
                    PCWSTR(bd_title.as_ptr()),
                    WS_POPUP,
                    geom.bar_x,
                    geom.bar_y,
                    geom.bar_w,
                    geom.bar_h,
                    None,
                    None,
                    hinst,
                    None,
                )?;
                let mut bd_guard = HwndGuard(backdrop_hwnd);
                let use_blur_bd = !self.remote_compat_active && bar_needs_backdrop_host(cfg);
                let mut rounded_backdrop = None;
                if use_blur_bd {
                    let r_px = if cfg.bar_style == BarStyle::FloatingDock {
                        (cfg.dock_corner_radius.min(cfg.bar_height as f32 * 0.5)) * geom.scale
                    } else {
                        0.0
                    };
                    let sigma = crate::render::compute_bar_glass_blur_sigma(
                        cfg.material,
                        cfg.glass_blur,
                        geom.scale,
                    );
                    let sat = crate::render::compute_glass_vibrancy_saturation(
                        cfg.material,
                        cfg.dock_highlight_strength,
                        cfg.liquid_specular,
                    );
                    let bd_op = crate::render::compute_glass_backdrop_opacity(cfg.material, cfg.glass_blur);
                    rounded_backdrop = crate::render::RoundedBackdropHost::new_with_options(
                        backdrop_hwnd,
                        geom.bar_w as f32,
                        geom.bar_h as f32,
                        r_px,
                        sigma,
                        sat,
                        bd_op,
                    );
                }
                let excl_peek: BOOL = BOOL::from(true);
                let _ = DwmSetWindowAttribute(
                    backdrop_hwnd,
                    DWMWA_EXCLUDED_FROM_PEEK,
                    &excl_peek as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
                let overlay_hwnd = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    PCWSTR(ov_cls.as_ptr()),
                    PCWSTR(ov_title.as_ptr()),
                    WS_POPUP,
                    geom.ov_x,
                    geom.ov_y,
                    geom.ov_w,
                    geom.ov_h,
                    None,
                    None,
                    hinst,
                    None,
                )?;
                let mut ov_guard = HwndGuard(overlay_hwnd);
                let _ = DwmSetWindowAttribute(
                    overlay_hwnd,
                    DWMWA_EXCLUDED_FROM_PEEK,
                    &excl_peek as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
                let surface = DCompSurface::new(&self.engine, overlay_hwnd, geom.ov_w, geom.ov_h)?;

                let _ = SetWindowPos(
                    overlay_hwnd,
                    HWND_TOPMOST,
                    geom.ov_x,
                    geom.ov_y,
                    geom.ov_w,
                    geom.ov_h,
                    SWP_NOACTIVATE,
                );
                if idx == 0
                    && cfg.hide_native_taskbar
                    && cfg.bar_style == BarStyle::Windows11
                    && !cfg.is_auto_hide_active()
                    && !should_preserve_native_workarea(
                        cfg.bar_style,
                        cfg.is_auto_hide_active(),
                        cfg.bar_edge,
                        if cfg.bar_edge.is_vertical() { geom.bar_w } else { geom.bar_h },
                    )
                {
                    pending_appbar = Some((
                        self.main_hwnd,
                        cfg.bar_edge,
                        RECT {
                            left: geom.bar_x,
                            top: geom.bar_y,
                            right: geom.bar_x + geom.bar_w,
                            bottom: geom.bar_y + geom.bar_h,
                        },
                    ));
                }

                ov_guard.0 = HWND::default();
                bd_guard.0 = HWND::default();
                let prev_bar = self.bars.iter().find(|b| b.mon.handle == mon.handle);
                let wall_src = prev_bar
                    .or_else(|| self.bars.iter().find(|b| b.mon.device_name == mon.device_name))
                    .or_else(|| {
                        self.bars
                            .iter()
                            .find(|b| b.mon.is_primary == mon.is_primary)
                    })
                    .or_else(|| self.bars.first());
                let inherited_wall_luma = if preserve_wallpaper {
                    wall_src.and_then(|b| b.wallpaper_luma.clone())
                } else {
                    None
                };
                let inherited_live_luma = if preserve_wallpaper {
                    wall_src.and_then(|b| b.live_backdrop_luma.clone())
                } else {
                    None
                };
                let inherited_seg_dark = if preserve_wallpaper {
                    wall_src.map_or([cfg.is_dark(); crate::render::LIVE_BAR_LUMA_COLS], |b| {
                        b.segment_dark_backdrop
                    })
                } else {
                    [cfg.is_dark(); crate::render::LIVE_BAR_LUMA_COLS]
                };
                let preserved_fs_hwnd = prev_bar.and_then(|b| b.last_fullscreen_hwnd);
                let preserved_fs_summoned = prev_bar.and_then(|b| b.fullscreen_summoned_for);
                let preserved_fs_since = prev_bar.and_then(|b| b.fullscreen_detected_since);
                let mut preserved_fs = prev_bar.is_some_and(|b| b.hidden_for_fullscreen);
                if !preserved_fs
                    && cfg.fullscreen_avoidance
                    && !self.keep_native_preview
                    && crate::native::is_fullscreen_active_on_monitor(&mon)
                {
                    preserved_fs = true;
                }
                let preserved_auto_hidden =
                    cfg.is_auto_hide_active() && prev_bar.is_some_and(|b| b.auto_hidden);
                let mut auto_hide_slide = Spring::new(if preserved_auto_hidden { 1.0 } else { 0.0 }, 0.14, 0.02);
                auto_hide_slide.snap(if preserved_auto_hidden { 1.0 } else { 0.0 });
                let mut bar = BarViewState {
                    mon,
                    backdrop_hwnd,
                    rounded_backdrop,
                    mica_wallpaper: None,
                    wallpaper_luma: inherited_wall_luma,
                    live_backdrop_luma: inherited_live_luma,
                    segment_dark_backdrop: inherited_seg_dark,
                    last_drawn_tint: (if cfg.is_dark() { 0.1 } else { 0.95 }, 0.05),
                    last_backdrop_sample_at: None,
                    backdrop_resample_requested: true,
                    overlay_rgn_rects: None,
                    overlay_rgn_hover_envelope: false,
                    apps_lane_clip_px: None,
                    icon_protrusions: Vec::new(),
                    tooltip_protrusions: Vec::new(),
                    overlay_hwnd,
                    surface,
                    surface_gen: 0,
                    dock_surface_cache: crate::render::DockSurfaceCache::new(),
                    ime_icons: ImeIconCache::new(),
                    recovered_icons: None,
                    recovered_tray_bitmaps: HashMap::new(),
                    entries: Vec::new(),
                    slots: Vec::new(),
                    anim: DockAnimState::new(),
                    cursor_local: None,
                    mouse_leave_tracked: false,
                    thumb_click_suppressed: None,
                    thumb_open_on_lbutton_down: None,
                    hovered_slot: None,
                    pressed_slot: None,
                    hovered_control: None,
                    pressed_control: None,
                    control_anim: BarControlAnimState::default(),
                    ctx_locked_control: None,
                    ctx_locked_cursor_x: None,
                    ctx_locked_slot_key: None,
                    ctx_locked_since: None,
                    drag_from: None,
                    drag_start_pt: None,
                    drag_active: false,
                    drag_grab_offset_x: 0.0,
                    drag_cursor_lx: 0.0,
                    drag_lift: Spring::new(0.0, 0.16, 0.12),
                    drag_visual_x: Spring::new(0.0, 0.11, 0.0),
                    tray_drag_id: None,
                    tray_drag_key: None,
                    tray_drag_start: None,
                    tray_drag_active: false,
                    tray_drag_swapped: false,
                    tray_drag_lx: 0.0,
                    tray_drag_ly: 0.0,
                    tray_drag_over_overflow: false,
                    tray_drag_in_overflow_popup: false,
                    tray_drag_lift: Spring::new(0.0, 0.14, 0.12),
                    tray_x_offsets: Vec::new(),
                    last_drag_poll_pt: None,
                    pre_drag_btn_up_since: None,
                    suppress_lbutton_up_until: None,
                    suppress_mbutton_up_until: None,
                    last_frame: Instant::now(),
                    dt_carry_sec: 0.0,
                    needs_render: true,
                    attention_animating: false,
                    first_frame_presented: false,
                    present_gen: 0,
                    visible_promoted_count: 0,
                    cached_clock_key: (0, 0, 0, 0, 0, 99),
                    cached_clock_sig: (Lang::resolve(cfg.language), false, false, false, 0, 0),
                    cached_time_str: String::new(),
                    cached_date_str: String::new(),
                    cached_clock_time_meas: (String::new(), 0.0),
                    cached_clock_date_meas: (String::new(), 0.0),
                    cached_clock_w: 60.0,
                    hidden_for_fullscreen: preserved_fs,
                    last_fullscreen_hwnd: preserved_fs_hwnd,
                    fullscreen_summoned_for: preserved_fs_summoned,
                    fullscreen_detected_since: preserved_fs_since,
                    pre_hidden_for_fullscreen_until: None,
                    fullscreen_seam: FullscreenSeamCover::default(),
                    auto_hidden: preserved_auto_hidden,
                    auto_hide_hover_since: None,
                    auto_hide_leave_since: None,
                    auto_hide_slide,
                    auto_hiding_out: preserved_auto_hidden,
                    backdrop_slide_dx_px: 0,
                    backdrop_slide_dy_px: 0,
                    cached_fs_active: false,
                    window_overlaps_bar: prev_bar.is_some_and(|b| b.window_overlaps_bar),
                    has_maximized_window: prev_bar.is_some_and(|b| b.has_maximized_window),
                    dynamic_maximized_snapped: false,
                    remote_compat_active: self.remote_compat_active,
                    layout_bounds: geom.layout_bounds,
                    start_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    search_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    task_view_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    app_overflow_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    tray_overflow_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    tray_rects: Vec::new(),
                    sys_monitor_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    ime_mode_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    ime_brand_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    qs_capsule_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    clock_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    notif_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    show_desktop_rect: HitRect::new(0.0, 0.0, 0.0, 0.0),
                    visible_app_count: 0,
                    eff_icon_size: cfg.icon_size,
                    eff_icon_gap: cfg.icon_gap,
                    bar_x: geom.bar_x,
                    bar_y: geom.bar_y,
                    bar_w: geom.bar_w,
                    bar_h: geom.bar_h,
                    ov_x: geom.ov_x,
                    ov_y: geom.ov_y,
                    ov_w: geom.ov_w,
                    ov_h: geom.ov_h,
                    scale: geom.scale,
                    right_reserve_x: (geom.ov_w as f32 / geom.scale) - 180.0,
                };
                bar.entries = build_taskbar_entries(
                    &self.pinned,
                    &self.live_windows,
                    bar.mon.handle,
                    bar.mon.is_primary,
                    cfg.window_scope,
                    &self.running_order,
                    &self.taskbar_order,
                );
                self.native_app_order.apply_with_moves(&mut bar.entries, &cfg.app_order_moves);
                bar.anim.sync_len_params(
                    bar.entries.len(),
                    cfg.dock_anim_preset,
                    cfg.spring_response,
                    cfg.spring_bounce,
                );
                sync_overlay_clip_region_for_bar(&mut bar, cfg);
                new_bars.0.push(bar);
            }
        }

        // All new monitor surfaces succeeded; render first frame BEFORE showing new bars or tearing
        // down old bars, and defer blocking cross-process AppBar sync until after new bars present.
        let build_ms = t_total.elapsed().as_millis() as u64;
        self.cfg = cfg.clone();
        self.dock_auto_w_log.clear();
        let old_bars = std::mem::take(&mut self.bars);
        self.live_backdrop_luma_rx = None;
        self.bars = std::mem::take(&mut new_bars.0);

        let t_render = Instant::now();
        self.render_all();
        let render_ms = t_render.elapsed().as_millis() as u64;

        let t_show = Instant::now();
        self.last_proxy_geom = None;
        self.last_proxy_placement = None;
        self.last_proxy_icon_rects.clear();
        self.last_plugin_slot = None;
        let bars_active = self.bars_active();
        let host_idx = self.tray_host_bar_idx().unwrap_or(0);
        if bars_active {
            for idx in 0..self.bars.len() {
                let show_bar = !self.bars[idx].hidden_for_fullscreen && !self.bars[idx].auto_hidden;
                if idx == host_idx {
                    if let Some(proxy) = &self.tray_proxy {
                        proxy.set_visible(show_bar);
                        if show_bar {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(&self.bars[idx], cfg));
                        }
                    }
                }
                let anchor = if idx == host_idx {
                    self.host_overlay_above_anchor()
                } else {
                    None
                };
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], cfg, show_bar, anchor);
                }
            }
            if self.tray_proxy.is_none() {
                self.plugins.keep_above_bar();
            }
        } else {
            for b in &mut self.bars {
                b.fullscreen_seam.hide();
                unsafe {
                    enforce_bar_z_order(b, cfg, false, None);
                }
            }
        }
        if bars_active && cfg.hide_native_taskbar && !self.is_native_takeover_pending() {
            enforce_native_taskbar_hidden();
        }
        let show_ms = t_show.elapsed().as_millis() as u64;

        let t_teardown = Instant::now();
        if !old_bars.is_empty() {
            unsafe {
                let _ = DwmFlush();
            }
            for b in old_bars {
                let (ov, bd) = (b.overlay_hwnd, b.backdrop_hwnd);
                drop(b);
                unsafe {
                    let _ = DestroyWindow(ov);
                    let _ = DestroyWindow(bd);
                }
            }
        }
        let teardown_ms = t_teardown.elapsed().as_millis() as u64;

        let t_appbar = Instant::now();
        if let Some((appbar_hwnd, edge, rc)) = pending_appbar {
            register_appbar(appbar_hwnd, edge, rc);
        } else {
            let _ = unregister_appbar();
        }
        let appbar_ms = t_appbar.elapsed().as_millis() as u64;

        self.sync_host_z_anchor_atomics();
        crate::native::crash_diag::log_slow_rebuild_event(
            "full_rebuild",
            self.bars.len(),
            t_total.elapsed().as_millis() as u64,
            build_ms,
            render_ms,
            show_ms,
            appbar_ms,
            teardown_ms,
        );
        Ok(())
    }

    pub(super) fn reposition_bars_in_place(&mut self, cfg: &Config) {
        self.reposition_bars_in_place_ex(cfg, true);
    }

    pub(super) fn reposition_bars_in_place_ex(&mut self, cfg: &Config, allow_workarea_sync: bool) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let mut geom_changed_any = false;
        let mut bd_toggled = Vec::new();
        let bars_active = self.bars_active();
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        for (idx, bar) in self.bars.iter_mut().enumerate() {
            let geom = compute_bar_geometry(
                &bar.mon,
                cfg,
                self.dock_auto_w_log.get(&idx).copied(),
                self.keep_native_preview,
            );
            bar.layout_bounds = geom.layout_bounds;
            let scale_changed = (geom.scale - bar.scale).abs() > 0.001;
            let geom_changed = geom.bar_x != bar.bar_x
                || geom.bar_y != bar.bar_y
                || geom.bar_w != bar.bar_w
                || geom.bar_h != bar.bar_h
                || geom.ov_x != bar.ov_x
                || geom.ov_y != bar.ov_y
                || geom.ov_w != bar.ov_w
                || geom.ov_h != bar.ov_h
                || scale_changed;

            if geom_changed {
                geom_changed_any = true;
                bar.dock_surface_cache.invalidate();
                bar.backdrop_slide_dx_px = 0;
                bar.backdrop_slide_dy_px = 0;
                bar.bar_x = geom.bar_x;
                bar.bar_y = geom.bar_y;
                bar.bar_w = geom.bar_w;
                bar.bar_h = geom.bar_h;
                bar.ov_x = geom.ov_x;
                bar.ov_y = geom.ov_y;
                bar.ov_w = geom.ov_w;
                bar.ov_h = geom.ov_h;
                bar.scale = geom.scale;
                if scale_changed {
                    bar.cached_clock_key = (0, 0, 0, 0, 0, 99);
                }
                let _ = bar.surface.resize(geom.ov_w, geom.ov_h);
                bar.overlay_rgn_rects = None;
                bar.overlay_rgn_hover_envelope = false;
                bar.apps_lane_clip_px = None;
                bar.icon_protrusions.clear();
                bar.tooltip_protrusions.clear();
                bar.first_frame_presented = false;
                bar.present_gen = 0;
                unsafe {
                    let _ = SetWindowPos(
                        bar.backdrop_hwnd,
                        HWND_TOPMOST,
                        geom.bar_x,
                        geom.bar_y,
                        geom.bar_w,
                        geom.bar_h,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                    let _ = SetWindowPos(
                        bar.overlay_hwnd,
                        HWND_TOPMOST,
                        geom.ov_x,
                        geom.ov_y,
                        geom.ov_w,
                        geom.ov_h,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                sync_overlay_clip_region_for_bar(bar, cfg);
            }

            let was_bd_vis = unsafe { IsWindowVisible(bar.backdrop_hwnd).as_bool() };
            sync_bar_backdrop(bar, &geom, cfg);
            if geom_changed && cfg.is_auto_hide_active() && !bar.auto_hidden && !bar.hidden_for_fullscreen {
                sync_bar_auto_hide_transform(bar, cfg, true);
            }
            let bar_vis = bars_active && bar_is_effectively_visible(bar);
            let want_bd_vis = bar_vis && bar_needs_backdrop_host_for_bar(bar, cfg) && bar.rounded_backdrop.is_some();
            if was_bd_vis != want_bd_vis {
                bd_toggled.push(idx);
            }
            bar.needs_render = true;
        }

        // Present resized swapchain frames IMMEDIATELY before cross-process workarea/Z-order calls.
        self.render_dirty_bars();

        if geom_changed_any || !bd_toggled.is_empty() {
            for idx in 0..self.bars.len() {
                if !geom_changed_any && !bd_toggled.contains(&idx) {
                    continue;
                }
                let ext_attached = self.plugins.attached_drawing_rects().next().is_some();
                let above_anchor = if idx == proxy_host_idx {
                    self.tray_proxy
                        .as_ref()
                        .filter(|_| ext_attached)
                        .map(|p| p.hwnd)
                        .or_else(|| self.plugins.primary_overlay_anchor())
                } else {
                    None
                };
                unsafe {
                    let vis = bars_active && bar_is_effectively_visible(&self.bars[idx]);
                    enforce_bar_z_order(&self.bars[idx], cfg, vis, above_anchor);
                }
            }
        }

        if geom_changed_any {
            self.last_proxy_geom = None;
            self.last_proxy_placement = None;
            self.last_proxy_icon_rects.clear();
            self.last_plugin_slot = None;
        }
        if (geom_changed_any || !bd_toggled.is_empty()) && !crate::native::is_screenshot_overlay_active() {
            let host_anchor = self.host_overlay_above_anchor();
            if let Some(host_bar) = self.bars.get(proxy_host_idx).or_else(|| self.bars.first()) {
                let host_vis = bars_active && bar_is_effectively_visible(host_bar);
                if host_vis {
                    self.plugins.keep_above_bar();
                }
                if let Some(proxy) = &self.tray_proxy {
                    proxy.set_visible(host_vis);
                    if host_vis {
                        proxy.keep_topmost(true, bar_bottom_visible_hwnd(host_bar, cfg));
                        unsafe {
                            enforce_bar_z_order(
                                host_bar,
                                cfg,
                                true,
                                host_anchor,
                            );
                        }
                    }
                } else if host_vis {
                    if let Some(ah) = self.plugins.primary_overlay_anchor() {
                        unsafe {
                            enforce_bar_z_order(host_bar, cfg, true, Some(ah));
                        }
                    }
                }
            }
        }
        if allow_workarea_sync && geom_changed_any && cfg.hide_native_taskbar {
            self.sync_workarea_for_config(cfg);
        }
    }

    pub(super) fn sync_tray_blink_replacement(&self) {
        if let Some(proxy) = &self.tray_proxy {
            proxy.set_replace_native_blink(self.cfg.tray_replaces_native_blink());
        }
    }

    pub fn update_config(&mut self, cfg: &Config) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        if !cfg.hide_native_taskbar && self.cfg.hide_native_taskbar && !self.release_hosted_windows() {
            return;
        }
        if self.cfg.disabled_taskbar_components != cfg.disabled_taskbar_components {
            self.plugins.set_disabled(&cfg.disabled_taskbar_components);
        }
        if self.cfg.taskbar_multi_window_click != cfg.taskbar_multi_window_click {
            self.multi_window_cycle_state = None;
        }
        for bar in &mut self.bars {
            bar.dock_surface_cache.invalidate();
        }
        let clock_changed = self.cfg.show_clock_seconds != cfg.show_clock_seconds
            || self.cfg.clock_time_format != cfg.clock_time_format
            || self.cfg.clock_date_format != cfg.clock_date_format;
        if !self.bars.is_empty() && is_pure_visual_config_change(&self.cfg, cfg) {
            let reset_luma = cfg.theme_mode != self.cfg.theme_mode || cfg.material != self.cfg.material;
            self.last_effective_dark = cfg.is_dark();
            self.cfg = cfg.clone();
            if clock_changed {
                self.schedule_next_clock_timer();
            }
            self.sync_tray_blink_replacement();
            let bars_active = self.bars_active();
            let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
            let mut z_toggle_bars = Vec::new();
            for (idx, bar) in self.bars.iter_mut().enumerate() {
                if reset_luma {
                    bar.live_backdrop_luma = None;
                    bar.segment_dark_backdrop = [cfg.is_dark(); crate::render::LIVE_BAR_LUMA_COLS];
                }
                bar.backdrop_resample_requested = true;
                let geom = BarGeom {
                    layout_bounds: bar.layout_bounds,
                    bar_x: bar.bar_x,
                    bar_y: bar.bar_y,
                    bar_w: bar.bar_w,
                    bar_h: bar.bar_h,
                    ov_x: bar.ov_x,
                    ov_y: bar.ov_y,
                    ov_w: bar.ov_w,
                    ov_h: bar.ov_h,
                    scale: bar.scale,
                };
                let was_bd_vis = unsafe { IsWindowVisible(bar.backdrop_hwnd).as_bool() };
                sync_bar_backdrop(bar, &geom, cfg);
                let bar_vis = bars_active && bar_is_effectively_visible(bar);
                let want_bd = bar_vis && bar_needs_backdrop_host_for_bar(bar, cfg) && bar.rounded_backdrop.is_some();
                if want_bd != was_bd_vis {
                    z_toggle_bars.push((idx, bar_vis));
                }
                bar.needs_render = true;
            }
            self.render_dirty_bars();
        self.sync_ime_watcher_flags();
            if !z_toggle_bars.is_empty() && !crate::native::is_screenshot_overlay_active() {
                let host_anchor = self.host_overlay_above_anchor();
                let ext_attached = self.plugins.attached_drawing_rects().next().is_some();
                for (idx, bar_vis) in z_toggle_bars {
                    if idx == proxy_host_idx {
                        if let Some(proxy) = &self.tray_proxy {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(&self.bars[idx], cfg));
                        }
                    }
                    let above_anchor = if idx == proxy_host_idx {
                        if ext_attached {
                            host_anchor
                        } else {
                            self.plugins.primary_overlay_anchor()
                        }
                    } else {
                        None
                    };
                    unsafe {
                        enforce_bar_z_order(&self.bars[idx], cfg, bar_vis, above_anchor);
                    }
                }
            }
            self.sync_interact_timer();
            return;
        }
        let prev_auto_hide = self.cfg.is_auto_hide_active();
        let prev_auto_hide_mode = self.cfg.effective_auto_hide_mode();
        let prev_bar_style = self.cfg.bar_style;
        let prev_bar_edge = self.cfg.bar_edge;
        let prev_bar_height = self.cfg.bar_height;
        let prev_remote_compat_mode = self.cfg.remote_compat_mode;
        let prev_maximized_bar_style = self.cfg.maximized_bar_style;

        let prev_theme_mode = self.cfg.theme_mode;
        let prev_material = self.cfg.material;
        let dark_changed = cfg.is_dark() != self.last_effective_dark;
        self.last_effective_dark = cfg.is_dark();

        let need_rebuild = cfg.bar_style != self.cfg.bar_style
            || cfg.bar_edge != self.cfg.bar_edge
            || cfg.multi_monitor_mode != self.cfg.multi_monitor_mode
            || cfg.hide_native_taskbar != self.cfg.hide_native_taskbar;

        let need_in_place = !need_rebuild
            && (overflow_pad_for_bar(cfg, true) != overflow_pad_for_bar(&self.cfg, true)
                || overflow_pad_for_bar(cfg, false) != overflow_pad_for_bar(&self.cfg, false)
                || cfg.bar_height != self.cfg.bar_height
                || (cfg.dock_margin - self.cfg.dock_margin).abs() > 0.2
                || (cfg.dock_corner_radius - self.cfg.dock_corner_radius).abs() > 0.2
                || cfg.dock_auto_width != self.cfg.dock_auto_width
                || cfg.tray_scope != self.cfg.tray_scope
                || cfg.theme_mode != self.cfg.theme_mode
                || dark_changed
                || cfg.material != self.cfg.material
                || (cfg.glass_blur - self.cfg.glass_blur).abs() > 0.01
                || (cfg.dock_highlight_strength - self.cfg.dock_highlight_strength).abs() > 0.02
                || cfg.liquid_specular != self.cfg.liquid_specular);

        if !cfg.dock_auto_width || cfg.bar_style != BarStyle::FloatingDock {
            self.dock_auto_w_log.clear();
        }

        let spring_changed = (cfg.spring_response - self.cfg.spring_response).abs() > 1e-4
            || (cfg.spring_bounce - self.cfg.spring_bounce).abs() > 1e-4
            || cfg.dock_anim_preset != self.cfg.dock_anim_preset;

        if cfg.pinned_order != self.cfg.pinned_order {
            self.pinned = scan_pinned_apps(&cfg.pinned_order);
        }
        if cfg.taskbar_order != self.cfg.taskbar_order && !cfg.taskbar_order.is_empty() {
            self.taskbar_order = cfg.taskbar_order.clone();
        }
        let prev_app_attention = self.cfg.effective_notification_icon_effect();
        let next_app_attention = cfg.effective_notification_icon_effect();
        let prev_tray_attention = self.cfg.effective_tray_notification_effect();
        let next_tray_attention = cfg.effective_tray_notification_effect();
        let prev_tray_synthetic = self.cfg.tray_replaces_native_blink();
        let next_tray_synthetic = cfg.tray_replaces_native_blink();
        if next_app_attention != prev_app_attention || next_tray_attention != prev_tray_attention {
            if next_app_attention == NotificationIconEffect::Off {
                self.app_attention.clear();
            }
            if !next_tray_synthetic {
                self.tray_attention.clear();
            }
            if (prev_app_attention == NotificationIconEffect::Off && next_app_attention != NotificationIconEffect::Off)
                || (!prev_tray_synthetic && next_tray_synthetic)
            {
                self.icon_attention_since = Instant::now();
                self.toast_attention_since = toast_clock();
                self.last_tray_attention_seen.clear();
                self.last_tray_balloon_seen.clear();
            } else if !self.app_attention.is_empty() || !self.tray_attention.is_empty() {
                self.wake_vsync();
            }
        }
        let zoom_changed = cfg.magnification_enabled != self.cfg.magnification_enabled
            || cfg.secondary_magnification_enabled != self.cfg.secondary_magnification_enabled;
        let alert_style_changed = cfg.taskbar_alert_style != self.cfg.taskbar_alert_style;
        let attention_effect_changed =
            prev_app_attention != next_app_attention || prev_tray_attention != next_tray_attention;
        let tray_blink_mode_changed = prev_tray_synthetic != next_tray_synthetic;
        self.cfg = cfg.clone();
        if alert_style_changed {
            if let Some(p) = self.app_overflow.as_mut() {
                p.refresh_theme_if_visible(cfg);
            }
        }
        if tray_blink_mode_changed {
            self.sync_tray_blink_replacement();
            self.render_all();
        } else if alert_style_changed || attention_effect_changed {
            self.render_all();
        }
        if zoom_changed {
            for bar in &mut self.bars {
                bar.needs_render = true;
            }
            self.wake_vsync();
        }
        if need_rebuild {
            let _ = self.rebuild_monitors(cfg);
            if cfg.hide_native_taskbar && self.tray_proxy.is_none() {
                let host_idx = self.tray_host_bar_idx().unwrap_or(0);
                let init_rc = self
                    .bars
                    .get(host_idx)
                    .or_else(|| self.bars.first())
                    .map(|b| RECT {
                        left: b.bar_x,
                        top: b.bar_y,
                        right: b.bar_x + b.bar_w,
                        bottom: b.bar_y + b.bar_h,
                    })
                    .unwrap_or(RECT {
                        left: 0,
                        top: 1032,
                        right: 1920,
                        bottom: 1080,
                    });
                let host_initial_vis = self.bars_active()
                    && self
                        .bars
                        .get(host_idx)
                        .or_else(|| self.bars.first())
                        .is_some_and(|b| bar_is_effectively_visible(b) && !cfg.is_auto_hide_active());
                self.tray_proxy = TrayProxy::start(
                    self.main_hwnd,
                    &self.engine,
                    init_rc,
                    cfg.bar_edge,
                    host_initial_vis,
                );
                if let Some((p, host_bar)) = self
                    .tray_proxy
                    .as_ref()
                    .zip(self.bars.get(host_idx).or_else(|| self.bars.first()))
                {
                    let host_vis = self.bars_active() && bar_is_effectively_visible(host_bar);
                    p.set_visible(host_vis);
                    if host_vis {
                        p.keep_topmost(true, bar_bottom_visible_hwnd(host_bar, cfg));
                    }
                    unsafe {
                        enforce_bar_z_order(
                            host_bar,
                            cfg,
                            host_vis,
                            self.host_overlay_above_anchor(),
                        );
                    }
                }
                self.last_proxy_geom = None;
                self.last_proxy_placement = None;
                self.last_proxy_icon_rects.clear();
                self.proxy_rebroadcast_after_geom = false;
                if let Some(pop) = &mut self.tray_overflow {
                    if let Some(p) = &self.tray_proxy {
                        pop.set_placement_store(p.placement_arc());
                    }
                }
                self.queue_self_tray_sync_if_missing();
            } else if !cfg.hide_native_taskbar {
                self.tray_proxy = None;
                self.last_proxy_geom = None;
                self.last_proxy_placement = None;
                self.last_proxy_icon_rects.clear();
                self.proxy_rebroadcast_after_geom = false;
                self.known_fullscreen_monitors.clear();
            }
        } else {
            if need_in_place {
                self.reposition_bars_in_place_ex(cfg, false);
            }
            self.refresh_entries();
        }
        self.sync_tray_blink_replacement();
        if prev_app_attention != next_app_attention || prev_tray_attention != next_tray_attention {
            self.sync_tray_partition();
        }
        if spring_changed {
            for bar in &mut self.bars {
                bar.anim.sync_len_params(
                    bar.entries.len(),
                    cfg.dock_anim_preset,
                    cfg.spring_response,
                    cfg.spring_bounce,
                );
                bar.needs_render = true;
            }
            self.wake_vsync();
        }
        if need_in_place {
            for bar in &mut self.bars {
                if cfg.theme_mode != prev_theme_mode || cfg.material != prev_material {
                    bar.live_backdrop_luma = None;
                    bar.segment_dark_backdrop = [cfg.is_dark(); crate::render::LIVE_BAR_LUMA_COLS];
                }
                bar.backdrop_resample_requested = true;
            }
        }
        self.plugin_width_px = if cfg.hide_native_taskbar {
            let host_idx = self.tray_host_bar_idx().unwrap_or(0);
            let pmon = self.bars.get(host_idx).or_else(|| self.bars.first()).map(|b| b.mon.clone());
            let proxy_hwnd = self.tray_proxy.as_ref().map(|p| p.hwnd);
            self.plugins
                .scan_and_adopt(self.main_hwnd, proxy_hwnd, pmon.as_ref(), cfg.bar_edge)
        } else {
            0
        };
        if !self.bars_active() {
            for b in &mut self.bars {
                b.fullscreen_seam.hide();
                unsafe {
                    enforce_bar_z_order(b, cfg, false, None);
                }
            }
        } else if !cfg.is_auto_hide_active() {
            let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
            for b_idx in 0..self.bars.len() {
                let was_hidden = self.bars[b_idx].auto_hidden;
                let slide_off = self.bars[b_idx].auto_hide_slide.value.abs() > 0.001
                    || self.bars[b_idx].auto_hiding_out
                    || self.bars[b_idx].backdrop_slide_dx_px != 0
                    || self.bars[b_idx].backdrop_slide_dy_px != 0;
                let b = &mut self.bars[b_idx];
                b.auto_hidden = false;
                b.auto_hide_hover_since = None;
                b.auto_hide_leave_since = None;
                if was_hidden || prev_auto_hide || slide_off {
                    reset_bar_auto_hide_transform(b, true);
                }
                if (was_hidden || unsafe { !IsWindowVisible(b.overlay_hwnd).as_bool() })
                    && !b.hidden_for_fullscreen
                    && b.pre_hidden_for_fullscreen_until.is_none()
                {
                    if b_idx == proxy_host_idx {
                        if let Some(proxy) = &self.tray_proxy {
                            proxy.set_visible(true);
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(b, cfg));
                        }
                    }
                    let anchor_for_bar = if b_idx == proxy_host_idx {
                        self.tray_proxy
                            .as_ref()
                            .map(|p| p.hwnd)
                            .filter(|&h| unsafe { IsWindow(h).as_bool() && IsWindowVisible(h).as_bool() })
                            .or_else(|| self.plugins.primary_overlay_anchor())
                    } else {
                        None
                    };
                    unsafe {
                        enforce_bar_z_order(&self.bars[b_idx], cfg, true, anchor_for_bar);
                    }
                    self.bars[b_idx].needs_render = true;
                }
            }
        } else if !cfg.animations_enabled {
            for b in &mut self.bars {
                reset_bar_auto_hide_transform(b, true);
            }
        }

        self.sync_tray_partition();
        self.sync_host_z_anchor_atomics();
        if !need_in_place {
            for b in &mut self.bars {
                b.needs_render = true;
            }
        }
        self.render_dirty_bars();
        self.sync_ime_watcher_flags();

        if !cfg.hide_native_taskbar {
            let _ = unregister_appbar();
            self.pending_workarea_refit_at = None;
        } else if cfg.is_auto_hide_active() != prev_auto_hide
            || cfg.effective_auto_hide_mode() != prev_auto_hide_mode
            || cfg.bar_style != prev_bar_style
            || cfg.bar_edge != prev_bar_edge
            || cfg.bar_height != prev_bar_height
        {
            self.sync_workarea_for_config(cfg);
            let preserve_native = self.bars.first().is_some_and(|b0| {
                let thickness = if cfg.bar_edge.is_vertical() { b0.bar_w } else { b0.bar_h };
                should_preserve_native_workarea(
                    cfg.bar_style,
                    cfg.is_auto_hide_active(),
                    cfg.bar_edge,
                    thickness,
                )
            });
            if !preserve_native
                && (cfg.is_auto_hide_active() != prev_auto_hide
                    || cfg.effective_auto_hide_mode() != prev_auto_hide_mode
                    || cfg.bar_style != prev_bar_style
                    || (cfg.bar_height != prev_bar_height
                        && cfg.bar_style == BarStyle::Windows11
                        && !cfg.is_auto_hide_active()))
            {
                self.pending_workarea_refit_at = Some(Instant::now() + Duration::from_millis(250));
            }
        }
        if cfg.remote_compat_mode != prev_remote_compat_mode {
            let _ = self.sync_remote_compat_state(true);
            self.render_dirty_bars();
        }
        if cfg.maximized_bar_style != prev_maximized_bar_style {
            for idx in 0..self.bars.len() {
                let want_snap = cfg.maximized_bar_style == MaximizedBarStyle::SnapToEdge
                    && cfg.bar_style == BarStyle::FloatingDock
                    && self.bars[idx].has_maximized_window;
                if self.bars[idx].dynamic_maximized_snapped != want_snap {
                    self.bars[idx].dynamic_maximized_snapped = want_snap;
                    self.apply_single_bar_dynamic_style(idx);
                } else {
                    self.bars[idx].dock_surface_cache.invalidate();
                    self.bars[idx].needs_render = true;
                }
            }
            self.render_dirty_bars();
        }
        if clock_changed {
            self.schedule_next_clock_timer();
        }
        self.sync_interact_timer();
    }

    pub fn refresh_remote_compat_now(&mut self) {
        if self.sync_remote_compat_state(true) && !self.is_animating {
            self.render_dirty_bars();
        }
    }

    pub(super) fn sync_remote_compat_state(&mut self, force: bool) -> bool {
        let now = Instant::now();
        if !force && now.duration_since(self.last_remote_check_at) < Duration::from_secs(3) {
            return false;
        }
        self.last_remote_check_at = now;
        let detected = match self.cfg.remote_compat_mode {
            crate::config::RemoteCompatMode::Auto => {
                crate::native::is_remote_control_session_active()
            }
            _ => false,
        };
        let next = Config::resolve_remote_compat_active(self.cfg.remote_compat_mode, detected);
        if next == self.remote_compat_active {
            return false;
        }
        self.remote_compat_active = next;
        let bars_active = self.bars_active();
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let host_above_anchor = self.host_overlay_above_anchor();
        for idx in 0..self.bars.len() {
            let bar = &mut self.bars[idx];
            bar.remote_compat_active = next;
            bar.dock_surface_cache.invalidate();
            bar.needs_render = true;
            let geom = BarGeom {
                layout_bounds: bar.layout_bounds,
                bar_x: bar.bar_x,
                bar_y: bar.bar_y,
                bar_w: bar.bar_w,
                bar_h: bar.bar_h,
                ov_x: bar.ov_x,
                ov_y: bar.ov_y,
                ov_w: bar.ov_w,
                ov_h: bar.ov_h,
                scale: bar.scale,
            };
            sync_bar_backdrop(bar, &geom, &self.cfg);
            let bar_vis = bars_active && bar_is_effectively_visible(bar);
            let above_anchor = if idx == proxy_host_idx {
                host_above_anchor
            } else {
                None
            };
            unsafe {
                enforce_bar_z_order(bar, &self.cfg, bar_vis, above_anchor);
            }
        }
        true
    }

    pub(super) fn apply_single_bar_dynamic_style(&mut self, idx: usize) {
        if idx >= self.bars.len() {
            return;
        }
        let bars_active = self.bars_active();
        let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
        let host_above_anchor = self.host_overlay_above_anchor();
        let auto_w_entry = self.dock_auto_w_log.get(&idx).copied();
        let (geom_changed, vis) = {
            let bar = &mut self.bars[idx];
            let mut eff_cfg = self.cfg.clone();
            eff_cfg.bar_style = effective_bar_style_for_bar(bar, &self.cfg);
            let auto_w = if eff_cfg.bar_style == BarStyle::FloatingDock {
                auto_w_entry
            } else {
                None
            };
            let geom = compute_bar_geometry(&bar.mon, &eff_cfg, auto_w, self.keep_native_preview);
            bar.layout_bounds = geom.layout_bounds;
            let geom_changed = geom.bar_x != bar.bar_x
                || geom.bar_y != bar.bar_y
                || geom.bar_w != bar.bar_w
                || geom.bar_h != bar.bar_h
                || geom.ov_x != bar.ov_x
                || geom.ov_y != bar.ov_y
                || geom.ov_w != bar.ov_w
                || geom.ov_h != bar.ov_h;
            bar.dock_surface_cache.invalidate();
            bar.needs_render = true;
            if geom_changed {
                bar.bar_x = geom.bar_x;
                bar.bar_y = geom.bar_y;
                bar.bar_w = geom.bar_w;
                bar.bar_h = geom.bar_h;
                bar.ov_x = geom.ov_x;
                bar.ov_y = geom.ov_y;
                bar.ov_w = geom.ov_w;
                bar.ov_h = geom.ov_h;
                bar.scale = geom.scale;
                let _ = bar.surface.resize(geom.ov_w, geom.ov_h);
                bar.overlay_rgn_rects = None;
                bar.overlay_rgn_hover_envelope = false;
                bar.apps_lane_clip_px = None;
                bar.icon_protrusions.clear();
                bar.tooltip_protrusions.clear();
                unsafe {
                    let _ = SetWindowPos(
                        bar.backdrop_hwnd,
                        HWND_TOPMOST,
                        geom.bar_x,
                        geom.bar_y,
                        geom.bar_w,
                        geom.bar_h,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                    let _ = SetWindowPos(
                        bar.overlay_hwnd,
                        HWND_TOPMOST,
                        geom.ov_x,
                        geom.ov_y,
                        geom.ov_w,
                        geom.ov_h,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                sync_overlay_clip_region_for_bar(bar, &self.cfg);
            }
            sync_bar_backdrop(bar, &geom, &self.cfg);
            let vis = bars_active && bar_is_effectively_visible(bar);
            (geom_changed, vis)
        };
        if geom_changed && idx == proxy_host_idx {
            self.last_proxy_geom = None;
            self.last_proxy_placement = None;
            self.last_proxy_icon_rects.clear();
            self.last_plugin_slot = None;
        }
        let above_anchor = if idx == proxy_host_idx {
            host_above_anchor
        } else {
            None
        };
        unsafe {
            enforce_bar_z_order(&self.bars[idx], &self.cfg, vis, above_anchor);
        }
    }

    pub(super) fn sync_workarea_for_config(&self, cfg: &Config) {
        if !cfg.hide_native_taskbar {
            let _ = unregister_appbar();
            return;
        }
        let Some(b0) = self.bars.first() else {
            return;
        };
        let auto_active = cfg.is_auto_hide_active();
        let b0_thickness = if cfg.bar_edge.is_vertical() { b0.bar_w } else { b0.bar_h };
        if should_preserve_native_workarea(cfg.bar_style, auto_active, cfg.bar_edge, b0_thickness) {
            let _ = unregister_appbar();
            let _ = crate::native::set_native_taskbar_autohide(false);
            enforce_native_taskbar_hidden();
        } else if cfg.bar_style == BarStyle::Windows11 && !auto_active {
            let _ = crate::native::set_native_taskbar_autohide(true);
            let _ = register_appbar(
                self.main_hwnd,
                cfg.bar_edge,
                RECT {
                    left: b0.bar_x,
                    top: b0.bar_y,
                    right: b0.bar_x + b0.bar_w,
                    bottom: b0.bar_y + b0.bar_h,
                },
            );
        } else {
            let _ = crate::native::set_native_taskbar_autohide(true);
            let _ = unregister_appbar();
        }
    }

    pub(super) fn monitors_layout_changed(&self, cfg: &Config) -> bool {
        let monitors = crate::native::enumerate_monitors();
        let filtered: Vec<MonitorDesc> = match cfg.multi_monitor_mode {
            MultiMonitorMode::PrimaryOnly => monitors.into_iter().filter(|m| m.is_primary).collect(),
            MultiMonitorMode::AllMonitors => monitors,
        };
        let current: Vec<MonitorDesc> = self.bars.iter().map(|b| b.mon.clone()).collect();
        monitors_layout_differs(&filtered, &current)
    }

    pub fn is_monitor_fullscreen_cached(&self, mon_handle: isize) -> bool {
        self.bars.iter().any(|b| {
            b.mon.handle == mon_handle
                && (b.hidden_for_fullscreen || b.pre_hidden_for_fullscreen_until.is_some())
        })
    }

    pub fn is_monitor_desc_fullscreen(&self, mon: &MonitorDesc) -> bool {
        self.is_monitor_fullscreen_cached(mon.handle)
            || crate::native::is_fullscreen_active_on_monitor(mon)
    }

    /// Reconciles taskbar surfaces if display topology, DPI, or pending lock-contended
    /// topology notifications indicate a mismatch. Returns `true` if a rebuild was queued.
    #[allow(dead_code)]
    pub fn is_monitor_fullscreen(&self, mon_handle: isize) -> bool {
        if self.is_monitor_fullscreen_cached(mon_handle) {
            return true;
        }
        let mon = self
            .bars
            .iter()
            .find(|b| b.mon.handle == mon_handle)
            .map(|b| b.mon.clone())
            .or_else(|| {
                crate::native::enumerate_monitors()
                    .into_iter()
                    .find(|m| m.handle == mon_handle)
            });
        mon.as_ref()
            .is_some_and(crate::native::is_fullscreen_active_on_monitor)
    }

    pub fn resolve_banner_delivery(
        &self,
        screen: crate::config::NotifBannerScreen,
        policy: crate::config::NotifFullscreenBehavior,
    ) -> crate::flyouts::notif_banner::BannerTargetPlan {
        let preferred = self.resolve_banner_monitor(screen);
        if !self.is_monitor_desc_fullscreen(&preferred) {
            return crate::flyouts::notif_banner::BannerTargetPlan::Show {
                monitor: preferred,
                is_fullscreen: false,
                redirected: false,
            };
        }
        if policy != crate::config::NotifFullscreenBehavior::RedirectToOtherScreen {
            return crate::flyouts::notif_banner::resolve_fullscreen_banner_target(
                &preferred,
                &[],
                &[],
                None,
                policy,
                |_| true,
            );
        }
        let all_monitors = crate::native::enumerate_monitors();
        let bar_handles: Vec<isize> = self.bars.iter().map(|b| b.mon.handle).collect();
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let cursor_mon_handle = all_monitors
            .iter()
            .find(|m| {
                pt.x >= m.bounds.left
                    && pt.x < m.bounds.right
                    && pt.y >= m.bounds.top
                    && pt.y < m.bounds.bottom
            })
            .map(|m| m.handle);
        crate::flyouts::notif_banner::resolve_fullscreen_banner_target(
            &preferred,
            &all_monitors,
            &bar_handles,
            cursor_mon_handle,
            policy,
            |m| {
                if m.handle == preferred.handle {
                    true
                } else {
                    self.is_monitor_desc_fullscreen(m)
                }
            },
        )
    }

    pub fn resolve_banner_monitor(&self, screen: crate::config::NotifBannerScreen) -> MonitorDesc {
        match screen {
            crate::config::NotifBannerScreen::Cursor => {
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                self.bars
                    .iter()
                    .find(|b| {
                        pt.x >= b.mon.bounds.left
                            && pt.x < b.mon.bounds.right
                            && pt.y >= b.mon.bounds.top
                            && pt.y < b.mon.bounds.bottom
                    })
                    .map(|b| b.mon.clone())
                    .or_else(|| self.bars.iter().find(|b| b.mon.is_primary).map(|b| b.mon.clone()))
                    .or_else(|| self.bars.first().map(|b| b.mon.clone()))
                    .unwrap_or_else(|| crate::native::enumerate_monitors().into_iter().next().unwrap_or_default())
            }
            crate::config::NotifBannerScreen::FollowTaskbar => self
                .bars
                .get(self.tray_host_bar_idx().unwrap_or(0))
                .or_else(|| self.bars.first())
                .map(|b| b.mon.clone())
                .unwrap_or_else(|| crate::native::enumerate_monitors().into_iter().next().unwrap_or_default()),
            crate::config::NotifBannerScreen::Primary => self
                .bars
                .iter()
                .find(|b| b.mon.is_primary)
                .or_else(|| self.bars.first())
                .map(|b| b.mon.clone())
                .unwrap_or_else(|| crate::native::enumerate_monitors().into_iter().next().unwrap_or_default()),
        }
    }

    pub fn reconcile_monitors_if_changed(&mut self) -> bool {
        let invalid_bar = self
            .bars
            .iter()
            .any(|b| unsafe { !IsWindow(b.overlay_hwnd).as_bool() });
        let urgent = invalid_bar || self.engine.is_device_lost() || self.bars.is_empty();
        if !urgent && (self.deferred_rebuild_pending || self.deferred_rebuild_timer_armed) {
            return false;
        }
        let pending = PENDING_TOPOLOGY_RECONCILE.swap(false, Ordering::AcqRel);
        if urgent || pending || self.monitors_layout_changed(&self.cfg) {
            self.reset_window_transition_geometry();
            self.queue_deferred_rebuild(false);
            return true;
        }
        false
    }

    pub(super) fn invalidate_popup_backdrops(&mut self) {
        if let Some(ov) = &mut self.app_overflow {
            ov.invalidate_backdrop();
        }
        if let Some(to) = &mut self.tray_overflow {
            to.invalidate_backdrop();
        }
        if let Some(th) = &mut self.thumbnails {
            th.invalidate_backdrop();
        }
    }

    pub(super) fn recover_after_dwm_composition_changed(&mut self) {
        for bar in &mut self.bars {
            bar.rounded_backdrop = None;
            bar.overlay_rgn_rects = None;
            bar.overlay_rgn_hover_envelope = false;
            bar.dock_surface_cache.invalidate();
            bar.needs_render = true;
        }
        self.invalidate_popup_backdrops();
        crate::render::reset_shared_winrt_compositor();

        let cfg = self.cfg.clone();
        self.device_recovery_retries = 0;
        if self.engine.is_device_lost()
            || self.engine.is_warp
            || self.bars.is_empty()
            || self.monitors_layout_changed(&cfg)
        {
            self.reset_window_transition_geometry();
            self.queue_deferred_rebuild(true);
        } else {
            for bar in &mut self.bars {
                let geom = BarGeom {
                    layout_bounds: bar.layout_bounds,
                    bar_x: bar.bar_x,
                    bar_y: bar.bar_y,
                    bar_w: bar.bar_w,
                    bar_h: bar.bar_h,
                    ov_x: bar.ov_x,
                    ov_y: bar.ov_y,
                    ov_w: bar.ov_w,
                    ov_h: bar.ov_h,
                    scale: bar.scale,
                };
                sync_bar_backdrop(bar, &geom, &cfg);
            }
            self.refresh_in_place_after_system_event();
            self.refresh_popups_theme();
        }
        self.pending_cmds.push(BarCommand::DwmCompositionChanged);
    }

    pub(super) fn refresh_in_place_after_system_event(&mut self) {
        self.invalidate_wallpaper_cache();
        if self.is_native_taken_over() {
            enforce_native_taskbar_hidden();
            if is_appbar_registered() {
                if let Some(b0) = self.bars.first() {
                    let rc = RECT {
                        left: b0.bar_x,
                        top: b0.bar_y,
                        right: b0.bar_x + b0.bar_w,
                        bottom: b0.bar_y + b0.bar_h,
                    };
                    if !appbar_workarea_intact(self.cfg.bar_edge, rc) {
                        let _ = register_appbar(self.main_hwnd, self.cfg.bar_edge, rc);
                    }
                }
            }
        }
        self.render_all();
        if self.bars_active() {
            let proxy_host_idx = self.tray_host_bar_idx().unwrap_or(0);
            for idx in 0..self.bars.len() {
                let show_bar = bar_is_effectively_visible(&self.bars[idx]);
                if idx == proxy_host_idx {
                    if let Some(proxy) = &self.tray_proxy {
                        proxy.set_visible(show_bar);
                        if show_bar {
                            proxy.keep_topmost(true, bar_bottom_visible_hwnd(&self.bars[idx], &self.cfg));
                        }
                    }
                }
                let anchor = if idx == proxy_host_idx {
                    self.host_overlay_above_anchor()
                } else {
                    None
                };
                unsafe {
                    enforce_bar_z_order(&self.bars[idx], &self.cfg, show_bar, anchor);
                }
            }
            if !crate::native::is_screenshot_overlay_active()
                && self
                    .bars
                    .get(proxy_host_idx)
                    .or_else(|| self.bars.first())
                    .is_some_and(bar_is_effectively_visible)
            {
                self.plugins.keep_above_bar();
            }
        }
    }

    pub fn schedule_workarea_release_refit(&mut self) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        if self.cfg.hide_native_taskbar
            && (self.cfg.bar_style == BarStyle::FloatingDock || self.cfg.is_auto_hide_active())
        {
            unregister_appbar();
            self.pending_workarea_refit_at = Some(Instant::now() + Duration::from_millis(300));
            self.sync_interact_timer();
        }
    }

    pub fn native_drawing_counts(&self) -> (usize, usize) {
        let native = native_attached_drawings().len();
        let hosted = self.tray_proxy.as_ref().map_or(0, |proxy| attached_drawings(proxy.hwnd).len());
        (native, hosted)
    }

    pub fn native_drawing_status(&self) -> crate::taskbar::plugins::TaskbarDrawingStatus {
        let proxy_hwnd = self.tray_proxy.as_ref().map(|p| p.hwnd);
        self.plugins.drawing_status(proxy_hwnd)
    }

    pub fn component_inventory(&self) -> Vec<crate::taskbar::plugins::ComponentInfo> {
        self.plugins.inventory(self.tray_proxy.as_ref().map(|p| p.hwnd), self.cfg.bar_edge)
    }

    pub fn sync_disabled_components(&mut self, ids: &[String]) {
        self.cfg.disabled_taskbar_components = ids.to_vec();
        self.plugins.set_disabled(ids);
        if let Some(proxy) = &self.tray_proxy {
            let monitor = self.bars.get(self.tray_host_bar_idx().unwrap_or(0)).map(|bar| &bar.mon);
            self.plugin_width_px = self.plugins.scan_and_adopt(self.main_hwnd, Some(proxy.hwnd), monitor, self.cfg.bar_edge);
            self.last_plugin_slot = None;
            proxy.sync_plugin_clip();
            self.render_all();
        }
    }

    pub fn tray_snapshot(&self) -> Vec<TrayIconEntry> {
        self.tray_proxy
            .as_ref()
            .map(|p| p.snapshot())
            .unwrap_or_default()
    }

    pub fn write_native_tray_promotion_for_id(&self, id: &str, promoted: bool) -> NativeTrayWriteResult {
        let Some(proxy) = &self.tray_proxy else {
            return NativeTrayWriteResult::SkippedUnsupported;
        };
        let all = proxy.snapshot();
        let mut combined = NativeTrayWriteResult::SkippedUnsupported;
        for ic in all {
            if ic.stable_id == id || ic.exe_name == id || ic.guid_str == id || ic.key == id {
                combined = combined.combine(write_native_tray_promotion(&ic, promoted));
            }
        }
        combined
    }

    pub fn write_native_tray_order_for_ids(&self, ordered_ids: &[String]) -> NativeTrayWriteResult {
        if ordered_ids.is_empty() {
            return NativeTrayWriteResult::SkippedUnsupported;
        }
        let Some(proxy) = &self.tray_proxy else {
            return NativeTrayWriteResult::SkippedUnsupported;
        };
        let all = proxy.snapshot();
        let mut ordered_entries = Vec::new();
        let mut used = vec![false; all.len()];
        for k in ordered_ids {
            if let Some((idx, ic)) = all.iter().enumerate().find(|(i, ic)| {
                !used[*i]
                    && (ic.stable_id == *k || ic.exe_name == *k || ic.guid_str == *k || ic.key == *k)
            }) {
                used[idx] = true;
                ordered_entries.push(ic.clone());
            }
        }
        for (i, ic) in all.into_iter().enumerate() {
            if !used[i] {
                ordered_entries.push(ic);
            }
        }
        write_native_tray_order(&ordered_entries)
    }

    pub fn snapshot_native_tray_reg_for_ids(&self, ids: &[String]) -> NativeTrayRegBackup {
        let Some(proxy) = &self.tray_proxy else {
            return NativeTrayRegBackup::empty_complete();
        };
        let all = proxy.snapshot();
        let matched: Vec<TrayIconEntry> = if ids.is_empty() {
            all
        } else {
            all.into_iter()
                .filter(|ic| {
                    ids.iter()
                        .any(|id| ic.stable_id == *id || ic.exe_name == *id || ic.guid_str == *id || ic.key == *id)
                })
                .collect()
        };
        snapshot_native_tray_reg(&matched)
    }

    pub fn restore_native_tray_reg(&self, backup: &NativeTrayRegBackup) -> bool {
        restore_native_tray_reg(backup)
    }

    pub fn resync_native_tray_from_registry(&mut self) {
        if let Some(proxy) = &mut self.tray_proxy {
            proxy.refresh_native_registry();
        }
        self.tray_reg_sync_at = Instant::now();
        self.sync_tray_partition();
        self.sync_host_z_anchor_atomics();
        self.render_all();
    }

    pub(super) fn overflow_list_for_bar(&self, bar_idx: usize) -> Vec<TrayIconEntry> {
        let vis = self
            .bars
            .get(bar_idx)
            .map(|b| b.visible_promoted_count)
            .unwrap_or(self.tray_promoted.len())
            .min(self.tray_promoted.len());
        let empty_reg = NativeTrayRegistryState::default();
        let native_reg = self
            .tray_proxy
            .as_ref()
            .map(|p| &p.native_registry)
            .unwrap_or(&empty_reg);
        combine_tray_overflow(
            &self.tray_promoted,
            vis,
            &self.tray_overflow_list,
            native_reg,
            &self.cfg.tray_order,
        )
    }

    pub fn sync_dnd_enabled(&mut self, enabled: bool) {
        self.cfg.dnd_enabled = enabled;
        self.render_all();
    }

    pub fn sync_tray_partition(&mut self) {
        let _lock = crate::native::compat::enter_wndproc_lock(&OVERLAY_LOCK);
        let mut attention_changed = false;
        if let Some(proxy) = &mut self.tray_proxy {
            if self.tray_reg_sync_at.elapsed() >= Duration::from_secs(2)
                && !self.bars.iter().any(|b| b.tray_drag_active)
                && self.incoming_promote_drag.is_none()
            {
                proxy.refresh_native_registry_if_changed();
                self.tray_reg_sync_at = Instant::now();
            }
            let all = proxy.snapshot();
            let (prom, over) = partition_tray_icons_with_registry(
                &all,
                &proxy.native_registry,
                &self.cfg.pinned_tray_apps,
                &self.cfg.hidden_tray_apps,
                &self.cfg.tray_order,
            );
            let visual_eq = |old: &[TrayIconEntry], new: &[TrayIconEntry]| {
                old.len() == new.len() && old.iter().zip(new).all(|(a, b)| a.visual_eq(b))
            };
            let tray_changed = !visual_eq(&self.tray_promoted, &prom)
                || !visual_eq(&self.tray_overflow_list, &over);
            if tray_changed {
                proxy.retain_live_icon_rects(&all);
            }
            if self.tray_promoted.len() != prom.len()
                || self.tray_promoted.iter().zip(&prom).any(|(old, new)| old.key != new.key)
            {
                let new_indices: HashMap<_, _> = prom.iter().enumerate()
                    .map(|(index, icon)| (icon.key.as_str(), index))
                    .collect();
                for bar in &mut self.bars {
                    bar.tray_rects.retain_mut(|(_, index)| {
                        let Some(&new_index) = self.tray_promoted.get(*index)
                            .and_then(|icon| new_indices.get(icon.key.as_str()))
                        else {
                            return false;
                        };
                        *index = new_index;
                        true
                    });
                }
            }
            self.tray_promoted = prom;
            self.tray_overflow_list = over;
            let live_keys: HashSet<&str> = self
                .tray_promoted
                .iter()
                .chain(self.tray_overflow_list.iter())
                .map(|ic| ic.key.as_str())
                .collect();
            let app_enabled = self.cfg.effective_notification_icon_effect() != NotificationIconEffect::Off;
            let tray_synthetic = self.cfg.tray_replaces_native_blink();
            if !tray_synthetic && !self.tray_attention.is_empty() {
                self.tray_attention.clear();
                attention_changed = true;
            }
            if !self.cfg.dnd_enabled && (app_enabled || tray_synthetic) {
                let fg = self.external_foreground();
                let mut fg_pid = 0u32;
                if !fg.0.is_null() {
                    unsafe {
                        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                    }
                }
                let mut active_blink_keys: HashSet<&str> = HashSet::new();
                let mut active_blink_app_keys: HashSet<String> = HashSet::new();
                for icon in self.tray_promoted.iter().chain(&self.tray_overflow_list) {
                    let is_fg_owner = fg_pid != 0 && icon.owner_pid == fg_pid;
                    if !is_fg_owner {
                        if let Some(balloon_at) = icon.attention.balloon_at.filter(|&at| at >= self.icon_attention_since) {
                            if self.last_tray_balloon_seen.get(&icon.key).is_none_or(|&seen| balloon_at > seen) {
                                self.last_tray_balloon_seen.insert(icon.key.clone(), balloon_at);
                                if tray_synthetic {
                                    attention_changed |= self.tray_attention.record_persistent(&icon.key, balloon_at);
                                }
                                if app_enabled {
                                    for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
                                        if !entry.any_active && entry_matches_tray_icon(entry, icon) {
                                            attention_changed |= self.app_attention.record_persistent(&entry.key, balloon_at);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if icon.attention.active_blink && !is_fg_owner {
                        if tray_synthetic {
                            active_blink_keys.insert(icon.key.as_str());
                        }
                        if app_enabled && icon.attention.blank_blink {
                            for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
                                if !entry.any_active && entry_matches_tray_icon(entry, icon) {
                                    active_blink_app_keys.insert(entry.key.clone());
                                }
                            }
                        }
                        if let Some(started) = icon.attention.started.filter(|&at| at >= self.icon_attention_since) {
                            if self.last_tray_attention_seen.get(&icon.key).is_none_or(|&seen| started > seen) {
                                self.last_tray_attention_seen.insert(icon.key.clone(), started);
                                if tray_synthetic {
                                    attention_changed |= self.tray_attention.record_tray_blink(&icon.key, started);
                                }
                                if app_enabled && icon.attention.blank_blink {
                                    for entry in self.bars.iter().flat_map(|bar| &bar.entries) {
                                        if !entry.any_active && entry_matches_tray_icon(entry, icon) {
                                            attention_changed |= self.app_attention.record_tray_blink(&entry.key, started);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                attention_changed |= self.tray_attention.retain_keys(|k| live_keys.contains(k));
                attention_changed |= self.tray_attention.retain_tray_blinks(|k| active_blink_keys.contains(k));
                attention_changed |= self.app_attention.retain_tray_blinks(|k| active_blink_app_keys.contains(k));
            } else {
                attention_changed |= self.tray_attention.retain_tray_blinks(|_| false);
                attention_changed |= self.app_attention.retain_tray_blinks(|_| false);
            }
            let n = self.tray_promoted.len();
            self.last_tray_attention_seen.retain(|key, _| live_keys.contains(key.as_str()));
            self.last_tray_balloon_seen.retain(|key, _| live_keys.contains(key.as_str()));
            if let Some(ref inc) = self.incoming_promote_drag {
                if !live_keys.contains(inc.key.as_str()) {
                    self.incoming_promote_drag = None;
                    self.overflow_drag_promote_active = false;
                }
            }
            for bar in &mut self.bars {
                bar.recovered_tray_bitmaps.retain(|(k, _), _| live_keys.contains(k.as_str()));
                if tray_changed && self.cfg.tray_scope.visible_on(bar.mon.is_primary) {
                    bar.needs_render = true;
                }
                while bar.tray_x_offsets.len() < n {
                    bar.tray_x_offsets.push(Spring::new(0.0, 0.16, 0.10));
                }
                bar.tray_x_offsets.truncate(n);
            }
            self.tray_bitmaps.retain(|(k, _), _| live_keys.contains(k.as_str()));
            let over_idx = self
                .tray_overflow
                .as_ref()
                .and_then(|p| p.owner_bar_idx)
                .unwrap_or_else(|| self.tray_host_bar_idx().unwrap_or(0));
            let combined_over = self.overflow_list_for_bar(over_idx);
            if let Some(pop) = &mut self.tray_overflow {
                pop.update_icons_if_visible(&combined_over, &live_keys, self.cfg.tray_inner_gap);
            }
            self.validate_active_tray_drags(false);
        } else {
            self.tray_promoted.clear();
            self.tray_overflow_list.clear();
            self.last_tray_attention_seen.clear();
            self.last_tray_balloon_seen.clear();
            if self.tray_attention.retain_keys(|_| false) {
                attention_changed = true;
            }
            self.incoming_promote_drag = None;
            self.overflow_drag_promote_active = false;
            if let Some(pop) = &mut self.tray_overflow {
                let empty = HashSet::new();
                pop.update_icons_if_visible(&[], &empty, self.cfg.tray_inner_gap);
            }
            self.tray_bitmaps.clear();
            for bar in &mut self.bars {
                bar.recovered_tray_bitmaps.clear();
                bar.tray_x_offsets.clear();
                bar.tray_rects.clear();
            }
            self.validate_active_tray_drags(false);
        }
        self.refresh_active_tray_hover_tooltip();
        if attention_changed {
            self.wake_vsync();
        }
    }

    pub(super) fn cancel_bar_tray_drag(&mut self, idx: usize) {
        let ov_hwnd = self.bars[idx].overlay_hwnd;
        let bar = &mut self.bars[idx];
        bar.tray_drag_id = None;
        bar.tray_drag_key = None;
        bar.tray_drag_start = None;
        bar.tray_drag_active = false;
        bar.tray_drag_swapped = false;
        bar.tray_drag_over_overflow = false;
        bar.tray_drag_in_overflow_popup = false;
        bar.tray_drag_lift.snap(0.0);
        bar.tray_drag_lift.set_target(0.0);
        bar.needs_render = true;
        if let Some(pop) = &mut self.tray_overflow {
            pop.finish_incoming_drag(false);
        }
        unsafe {
            if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == ov_hwnd {
                let _ = ReleaseCapture();
            }
        }
    }

    pub fn validate_active_tray_drags(&mut self, check_bar_rects: bool) {
        for idx in 0..self.bars.len() {
            let Some(drag_key) = self.bars[idx].tray_drag_key.clone() else {
                continue;
            };
            let popup_active = self
                .tray_overflow
                .as_ref()
                .is_some_and(|p| p.is_active_incoming_drag_for(&drag_key));
            let in_promoted = self.tray_promoted.iter().any(|ic| ic.key == drag_key);
            let in_rects = !check_bar_rects
                || self.bars[idx]
                    .tray_rects
                    .iter()
                    .any(|(_, ti)| self.tray_promoted.get(*ti).is_some_and(|ic| ic.key == drag_key));
            let still_valid = ((self.bars[idx].tray_drag_in_overflow_popup
                || self.bars[idx].tray_drag_over_overflow)
                && popup_active)
                || (in_promoted && in_rects);
            if !still_valid {
                self.cancel_bar_tray_drag(idx);
            }
        }
    }

    pub fn sync_tray_config(&mut self, cfg: &Config) {
        self.cfg.pinned_tray_apps = cfg.pinned_tray_apps.clone();
        self.cfg.hidden_tray_apps = cfg.hidden_tray_apps.clone();
        self.cfg.tray_order = cfg.tray_order.clone();
        if let Some(proxy) = &mut self.tray_proxy {
            proxy.refresh_native_registry();
        }
        self.tray_reg_sync_at = Instant::now();
        self.sync_tray_partition();
        self.sync_host_z_anchor_atomics();
        self.render_all();
    }
}
