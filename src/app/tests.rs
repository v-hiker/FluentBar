use super::*;

#[test]
fn launches_the_replacement_by_default_and_preserves_preview() {
    assert!(TaskbarSession::from_args(&[]) == TaskbarSession::Replacement);
    assert!(TaskbarSession::from_args(&["--background".into()]) == TaskbarSession::Replacement);
    assert!(TaskbarSession::from_args(&["--replace-native".into()]) == TaskbarSession::Replacement);
    assert!(TaskbarSession::from_args(&["--keep-native".into()]) == TaskbarSession::Preview);
}

#[test]
fn hands_off_owned_popup_focus_but_preserves_another_flyout() {
    let fg = HWND(std::ptr::dangling_mut());

    for allow_external in [false, true] {
        let can_handoff = |matches_popup| {
            should_handoff_focus_to_bar(fg, matches_popup, allow_external, |_| true)
        };
        assert!(can_handoff(true));
        assert!(!can_handoff(false));
    }
}

#[test]
fn notification_icon_effect_change_updates_taskbar_config() {
    use config::{NotificationIconEffect, TaskbarAlertStyle, TrayNotificationEffect};

    let prev = Config {
        notification_icon_effect: NotificationIconEffect::Off,
        tray_notification_effect: TrayNotificationEffect::NativeBlink,
        ..Config::default()
    };
    let cur = Config { notification_icon_effect: NotificationIconEffect::Bounce, ..prev.clone() };
    let cur_style = Config { taskbar_alert_style: TaskbarAlertStyle::Badge, ..prev.clone() };
    let cur_tray = Config { tray_notification_effect: TrayNotificationEffect::Flash, ..prev.clone() };
    assert!(!taskbar_config_changed(&prev, &prev, false, false));
    assert!(taskbar_config_changed(&cur, &prev, false, false));
    assert!(taskbar_config_changed(&cur_style, &prev, false, false));
    assert!(taskbar_config_changed(&cur_tray, &prev, false, false));
}

#[test]
fn live_preview_trigger_matches_only_active_tab_panel_settings() {
    use config::{CalendarPanelLayout, StartMenuLayout, SysMonitorLayout};

    let base = Config::default();
    assert_eq!(detect_live_preview_trigger(None, &base, &base), None);
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::StartMenu), &base, &base),
        None
    );

    let mut cur_start = base.clone();
    cur_start.start_menu_layout = StartMenuLayout::Compact;
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::StartMenu), &cur_start, &base),
        Some(SettingsLivePreview::StartMenu)
    );
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::Calendar), &cur_start, &base),
        None
    );

    let mut cur_cal = base.clone();
    cur_cal.calendar_panel_layout = CalendarPanelLayout::Expanded;
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::Calendar), &cur_cal, &base),
        Some(SettingsLivePreview::Calendar)
    );

    let mut cur_notif = base.clone();
    cur_notif.notif_panel_width = 432;
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::Notifications), &cur_notif, &base),
        Some(SettingsLivePreview::Notifications)
    );

    let mut cur_qs = base.clone();
    cur_qs.quick_tiles.pop();
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::QuickSettings), &cur_qs, &base),
        Some(SettingsLivePreview::QuickSettings)
    );

    let mut cur_mon = base.clone();
    cur_mon.sys_monitor_layout = SysMonitorLayout::Curves;
    assert_eq!(
        detect_live_preview_trigger(Some(SettingsLivePreview::MonitorPanel), &cur_mon, &base),
        Some(SettingsLivePreview::MonitorPanel)
    );

    assert!(live_preview_matches_tag(SettingsLivePreview::StartMenu, TAG_START));
    assert!(live_preview_matches_tag(SettingsLivePreview::QuickSettings, TAG_QS));
    assert!(live_preview_matches_tag(SettingsLivePreview::Calendar, TAG_CAL));
    assert!(live_preview_matches_tag(SettingsLivePreview::Notifications, TAG_NOTIF));
    assert!(live_preview_matches_tag(SettingsLivePreview::MonitorPanel, TAG_MON_PANEL));
    assert!(!live_preview_matches_tag(SettingsLivePreview::StartMenu, TAG_QS));
}

#[test]
fn deferred_events_coalesce_per_source_and_evict_coalescible_first() {
    let mut q = VecDeque::new();
    push_deferred_event(&mut q, DeferredUiEvent::Popup(1, PopupEvent::Move(1.0, 1.0)));
    push_deferred_event(&mut q, DeferredUiEvent::Popup(2, PopupEvent::Move(2.0, 2.0)));
    push_deferred_event(&mut q, DeferredUiEvent::Popup(1, PopupEvent::Move(3.0, 3.0)));
    for text in ["before", "after"] {
        push_deferred_event(&mut q, DeferredUiEvent::Popup(1, PopupEvent::SearchChanged(text.into())));
        push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::Paint));
        push_deferred_event(&mut q, DeferredUiEvent::Popup(1, PopupEvent::RefreshTick));
        push_deferred_event(&mut q, DeferredUiEvent::Popup(2, PopupEvent::RefreshTick));
    }
    push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::Moved(10, 20)));
    push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::Moved(20, 30)));
    assert_eq!(q.len(), 7);
    assert!(matches!(q[0], DeferredUiEvent::Popup(1, PopupEvent::Move(3.0, 3.0))));
    assert!(matches!(q[1], DeferredUiEvent::Popup(2, PopupEvent::Move(2.0, 2.0))));
    assert!(matches!(&q[2], DeferredUiEvent::Popup(1, PopupEvent::SearchChanged(text)) if text == "after"));
    assert!(matches!(q[6], DeferredUiEvent::Settings(SettingsEv::Moved(20, 30))));
    for i in 0..MAX_DEFERRED_EVENTS {
        push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::ActivateHit(i)));
    }
    assert_eq!(q.len(), MAX_DEFERRED_EVENTS);
    assert!(matches!(q[0], DeferredUiEvent::Settings(SettingsEv::ActivateHit(0))));
    push_deferred_event(&mut q, DeferredUiEvent::Settings(SettingsEv::Close));
    assert_eq!(q.len(), MAX_DEFERRED_EVENTS);
    assert!(matches!(q[0], DeferredUiEvent::Settings(SettingsEv::ActivateHit(1))));
}

#[test]
fn single_fast_dwm_flush_does_not_sleep_at_common_refresh_rates() {
    for hz in [60.0, 240.0, 360.0] {
        let interval = Duration::from_secs_f64(1.0 / hz);
        let mut streak = 0;
        assert!(!should_sleep_after_dwm_flush(true, Duration::from_micros(100), None, interval, &mut streak));
        assert!(!should_sleep_after_dwm_flush(true, Duration::from_micros(100), Some(interval / 4), interval, &mut streak));
        assert_eq!(streak, 1);
        assert!(!should_sleep_after_dwm_flush(true, Duration::from_micros(100), Some(interval), interval, &mut streak));
        assert_eq!(streak, 0);
    }
}

#[test]
fn repeated_broken_dwm_flush_and_dwm_error_use_fallback() {
    let interval = Duration::from_secs_f64(1.0 / 240.0);
    let fast = Duration::from_micros(250);
    let mut streak = 0;
    for attempt in 1..=3 {
        assert_eq!(should_sleep_after_dwm_flush(true, fast, Some(interval / 4), interval, &mut streak), attempt == 3);
    }
    assert!(should_sleep_after_dwm_flush(false, fast, Some(interval), interval, &mut streak));
    assert_eq!(streak, 0);
}

#[test]
fn batten_exe_basename_matches_case_insensitively() {
    assert!(is_batten_exe_basename("Batten.exe"));
    assert!(is_batten_exe_basename("batten.exe"));
    assert!(is_batten_exe_basename("  FluentBar.exe "));
    assert!(!is_batten_exe_basename("explorer.exe"));
    assert!(!is_batten_exe_basename("BattenSetup.exe"));
}
