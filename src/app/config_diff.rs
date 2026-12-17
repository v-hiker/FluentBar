use super::*;

pub(crate) fn taskbar_config_changed(
    cur: &Config,
    prev: &Config,
    custom_start_changed: bool,
    hide_native_changed: bool,
) -> bool {
    cur.language != prev.language
        || custom_start_changed
        || cur.ime_order != prev.ime_order
        || cur.ime_hidden_in_win_space != prev.ime_hidden_in_win_space
        || cur.show_clock_seconds != prev.show_clock_seconds
        || cur.bar_style != prev.bar_style
        || cur.bar_edge != prev.bar_edge
        || cur.icon_align != prev.icon_align
        || cur.theme_mode != prev.theme_mode
        || cur.material != prev.material
        || (cur.glass_opacity - prev.glass_opacity).abs() > 0.001
        || (cur.glass_blur - prev.glass_blur).abs() > 0.005
        || cur.flyout_material_independent != prev.flyout_material_independent
        || cur.flyout_material != prev.flyout_material
        || (cur.flyout_glass_opacity - prev.flyout_glass_opacity).abs() > 0.001
        || (cur.flyout_glass_blur - prev.flyout_glass_blur).abs() > 0.005
        || (cur.glass_refraction - prev.glass_refraction).abs() > 0.005
        || cur.glass_tint != prev.glass_tint
        || cur.liquid_specular != prev.liquid_specular
        || (cur.mica_tint_strength - prev.mica_tint_strength).abs() > 0.001
        || cur.solid_color_preset != prev.solid_color_preset
        || cur.bar_height != prev.bar_height
        || (cur.icon_size - prev.icon_size).abs() > 0.01
        || (cur.icon_gap - prev.icon_gap).abs() > 0.01
        || (cur.tray_outer_gap - prev.tray_outer_gap).abs() > 0.01
        || (cur.tray_inner_gap - prev.tray_inner_gap).abs() > 0.01
        || cur.dock_auto_width != prev.dock_auto_width
        || (cur.dock_corner_radius - prev.dock_corner_radius).abs() > 0.01
        || (cur.dock_margin - prev.dock_margin).abs() > 0.01
        || (cur.dock_padding - prev.dock_padding).abs() > 0.01
        || (cur.dock_shadow_strength - prev.dock_shadow_strength).abs() > 0.005
        || (cur.dock_highlight_strength - prev.dock_highlight_strength).abs() > 0.005
        || cur.magnification_enabled != prev.magnification_enabled
        || cur.secondary_magnification_enabled != prev.secondary_magnification_enabled
        || cur.dock_anim_preset != prev.dock_anim_preset
        || (cur.max_zoom_scale - prev.max_zoom_scale).abs() > 0.005
        || (cur.zoom_radius - prev.zoom_radius).abs() > 0.1
        || (cur.spring_response - prev.spring_response).abs() > 0.002
        || (cur.spring_bounce - prev.spring_bounce).abs() > 0.002
        || cur.hover_bounce_enabled != prev.hover_bounce_enabled
        || cur.hover_bounce_delay_ms != prev.hover_bounce_delay_ms
        || (cur.hover_bounce_height - prev.hover_bounce_height).abs() > 0.05
        || cur.window_anim_style != prev.window_anim_style
        || cur.animations_enabled != prev.animations_enabled
        || cur.notification_icon_effect != prev.notification_icon_effect
        || cur.taskbar_alert_style != prev.taskbar_alert_style
        || cur.tray_notification_effect != prev.tray_notification_effect
        || cur.launch_bounce != prev.launch_bounce
        || cur.show_thumbnails != prev.show_thumbnails
        || cur.aero_peek_enabled != prev.aero_peek_enabled
        || cur.thumb_hover_delay_ms != prev.thumb_hover_delay_ms
        || cur.taskbar_middle_click != prev.taskbar_middle_click
        || cur.taskbar_multi_window_click != prev.taskbar_multi_window_click
        || cur.middle_click_thumb_close != prev.middle_click_thumb_close
        || cur.middle_click_qs_mute != prev.middle_click_qs_mute
        || cur.scroll_volume_enabled != prev.scroll_volume_enabled
        || cur.fullscreen_avoidance != prev.fullscreen_avoidance
        || cur.auto_hide != prev.auto_hide
        || cur.auto_hide_mode != prev.auto_hide_mode
        || cur.maximized_bar_style != prev.maximized_bar_style
        || cur.remote_compat_mode != prev.remote_compat_mode
        || cur.game_mode_suspend_hooks != prev.game_mode_suspend_hooks
        || cur.auto_hide_wake_on_win_key != prev.auto_hide_wake_on_win_key
        || cur.auto_hide_trigger_px != prev.auto_hide_trigger_px
        || cur.auto_hide_show_delay_ms != prev.auto_hide_show_delay_ms
        || cur.auto_hide_hide_delay_ms != prev.auto_hide_hide_delay_ms
        || cur.auto_hide_excluded_apps != prev.auto_hide_excluded_apps
        || hide_native_changed
        || cur.clock_time_format != prev.clock_time_format
        || cur.clock_date_format != prev.clock_date_format
        || cur.clock_show_date != prev.clock_show_date
        || cur.clock_single_line != prev.clock_single_line
        || cur.calendar_panel_layout != prev.calendar_panel_layout
        || cur.calendar_show_clock_header != prev.calendar_show_clock_header
        || cur.calendar_show_analog_clock != prev.calendar_show_analog_clock
        || cur.calendar_week_start != prev.calendar_week_start
        || cur.calendar_month_mode != prev.calendar_month_mode
        || cur.calendar_show_week_numbers != prev.calendar_show_week_numbers
        || cur.calendar_highlight_weekends != prev.calendar_highlight_weekends
        || cur.calendar_show_holidays != prev.calendar_show_holidays
        || cur.calendar_show_lunar != prev.calendar_show_lunar
        || cur.notif_badge_style != prev.notif_badge_style
        || cur.notif_panel_width != prev.notif_panel_width
        || cur.notif_group_by_app != prev.notif_group_by_app
        || cur.notif_expand_groups_default != prev.notif_expand_groups_default
        || cur.notif_show_images != prev.notif_show_images
        || cur.notif_takeover_enabled != prev.notif_takeover_enabled
        || cur.notif_takeover_mode != prev.notif_takeover_mode
        || cur.notif_takeover_play_sound != prev.notif_takeover_play_sound
        || cur.notif_takeover_sound_preset != prev.notif_takeover_sound_preset
        || cur.notif_takeover_custom_sound_path != prev.notif_takeover_custom_sound_path
        || cur.notif_takeover_im_flash != prev.notif_takeover_im_flash
        || cur.notif_banner_preset != prev.notif_banner_preset
        || cur.notif_banner_position != prev.notif_banner_position
        || cur.notif_banner_screen != prev.notif_banner_screen
        || cur.notif_banner_margin_x != prev.notif_banner_margin_x
        || cur.notif_banner_margin_y != prev.notif_banner_margin_y
        || cur.notif_banner_width != prev.notif_banner_width
        || (cur.notif_banner_radius - prev.notif_banner_radius).abs() > 0.1
        || cur.notif_banner_squircle != prev.notif_banner_squircle
        || cur.notif_banner_material != prev.notif_banner_material
        || cur.notif_banner_color_mode != prev.notif_banner_color_mode
        || cur.notif_banner_custom_bg_rgb != prev.notif_banner_custom_bg_rgb
        || cur.notif_banner_custom_accent_rgb != prev.notif_banner_custom_accent_rgb
        || cur.notif_banner_custom_text_rgb != prev.notif_banner_custom_text_rgb
        || (cur.notif_banner_opacity - prev.notif_banner_opacity).abs() > 0.005
        || cur.notif_banner_motion != prev.notif_banner_motion
        || cur.notif_banner_duration_ms != prev.notif_banner_duration_ms
        || cur.notif_banner_otp_duration_ms != prev.notif_banner_otp_duration_ms
        || cur.notif_banner_max_visible != prev.notif_banner_max_visible
        || cur.notif_banner_show_actions != prev.notif_banner_show_actions
        || cur.notif_banner_show_images != prev.notif_banner_show_images
        || cur.notif_banner_otp_detect != prev.notif_banner_otp_detect
        || cur.notif_banner_fullscreen != prev.notif_banner_fullscreen
        || cur.notif_banner_blocked_apps != prev.notif_banner_blocked_apps
        || cur.start_all_apps_grid != prev.start_all_apps_grid
        || cur.start_menu_layout != prev.start_menu_layout
        || cur.start_pinned_cols != prev.start_pinned_cols
        || cur.start_pinned_rows != prev.start_pinned_rows
        || cur.start_show_recent != prev.start_show_recent
        || cur.start_show_footer_folders != prev.start_show_footer_folders
        || cur.start_highlight_new_apps != prev.start_highlight_new_apps
        || cur.start_new_app_days != prev.start_new_app_days
        || cur.start_show_recent_files != prev.start_show_recent_files
        || cur.start_default_all_apps != prev.start_default_all_apps
        || cur.start_show_search_bar != prev.start_show_search_bar
        || cur.start_show_account_name != prev.start_show_account_name
        || cur.show_bar_search != prev.show_bar_search
        || cur.show_bar_task_view != prev.show_bar_task_view
        || cur.task_view_scope != prev.task_view_scope
        || cur.tray_overflow_layout != prev.tray_overflow_layout
        || cur.tray_overflow_fixed_count != prev.tray_overflow_fixed_count
        || cur.tray_overflow_scrollable != prev.tray_overflow_scrollable
        || cur.show_bar_wifi != prev.show_bar_wifi
        || cur.show_bar_bluetooth != prev.show_bar_bluetooth
        || cur.show_bar_volume != prev.show_bar_volume
        || cur.show_bar_battery != prev.show_bar_battery
        || cur.show_bar_ime != prev.show_bar_ime
        || cur.show_disabled_imes != prev.show_disabled_imes
        || cur.show_bar_notifications != prev.show_bar_notifications
        || cur.show_sys_monitor != prev.show_sys_monitor
        || cur.sys_monitor_metrics != prev.sys_monitor_metrics
        || cur.sys_monitor_layout != prev.sys_monitor_layout
        || cur.sys_monitor_colored != prev.sys_monitor_colored
        || cur.sys_monitor_high_alert != prev.sys_monitor_high_alert
        || cur.sys_monitor_high_threshold != prev.sys_monitor_high_threshold
        || cur.sys_monitor_net_bits != prev.sys_monitor_net_bits
        || cur.sys_monitor_interval_ms != prev.sys_monitor_interval_ms
        || cur.dnd_enabled != prev.dnd_enabled
        || cur.multi_monitor_mode != prev.multi_monitor_mode
        || cur.window_scope != prev.window_scope
        || cur.overflow_mode != prev.overflow_mode
        || cur.search_scope != prev.search_scope
        || cur.task_view_scope != prev.task_view_scope
        || cur.tray_scope != prev.tray_scope
        || cur.sys_monitor_scope != prev.sys_monitor_scope
        || cur.ime_scope != prev.ime_scope
        || cur.qs_scope != prev.qs_scope
        || cur.clock_scope != prev.clock_scope
        || cur.notif_scope != prev.notif_scope
        || cur.show_desktop_scope != prev.show_desktop_scope
}

pub(crate) fn live_preview_matches_tag(preview: SettingsLivePreview, tag: usize) -> bool {
    match preview {
        SettingsLivePreview::StartMenu => tag == TAG_START,
        SettingsLivePreview::QuickSettings => tag == TAG_QS,
        SettingsLivePreview::Calendar => tag == TAG_CAL,
        SettingsLivePreview::Notifications => tag == TAG_NOTIF,
        SettingsLivePreview::MonitorPanel => tag == TAG_MON_PANEL,
    }
}

pub(crate) fn detect_live_preview_trigger(
    tab_preview: Option<SettingsLivePreview>,
    cur: &Config,
    prev: &Config,
) -> Option<SettingsLivePreview> {
    let kind = tab_preview?;
    let changed = match kind {
        SettingsLivePreview::StartMenu => {
            cur.start_menu_layout != prev.start_menu_layout
                || cur.start_pinned_cols != prev.start_pinned_cols
                || cur.start_pinned_rows != prev.start_pinned_rows
                || cur.start_default_all_apps != prev.start_default_all_apps
                || cur.start_all_apps_grid != prev.start_all_apps_grid
                || cur.start_show_recent != prev.start_show_recent
                || cur.start_show_recent_files != prev.start_show_recent_files
                || cur.start_show_footer_folders != prev.start_show_footer_folders
                || cur.start_show_search_bar != prev.start_show_search_bar
                || cur.start_show_account_name != prev.start_show_account_name
                || cur.start_highlight_new_apps != prev.start_highlight_new_apps
                || cur.start_new_app_days != prev.start_new_app_days
        }
        SettingsLivePreview::QuickSettings => {
            cur.quick_tiles != prev.quick_tiles
                || cur.show_unsupported_brightness != prev.show_unsupported_brightness
        }
        SettingsLivePreview::Calendar => {
            cur.calendar_panel_layout != prev.calendar_panel_layout
                || cur.calendar_show_clock_header != prev.calendar_show_clock_header
                || cur.calendar_show_analog_clock != prev.calendar_show_analog_clock
                || cur.calendar_week_start != prev.calendar_week_start
                || cur.calendar_month_mode != prev.calendar_month_mode
                || cur.calendar_show_week_numbers != prev.calendar_show_week_numbers
                || cur.calendar_highlight_weekends != prev.calendar_highlight_weekends
                || cur.calendar_show_holidays != prev.calendar_show_holidays
                || cur.calendar_show_lunar != prev.calendar_show_lunar
        }
        SettingsLivePreview::Notifications => {
            cur.notif_panel_width != prev.notif_panel_width
                || cur.notif_group_by_app != prev.notif_group_by_app
                || cur.notif_expand_groups_default != prev.notif_expand_groups_default
                || cur.notif_show_images != prev.notif_show_images
        }
        SettingsLivePreview::MonitorPanel => {
            cur.sys_monitor_metrics != prev.sys_monitor_metrics
                || cur.sys_monitor_layout != prev.sys_monitor_layout
                || cur.sys_monitor_colored != prev.sys_monitor_colored
                || cur.sys_monitor_high_alert != prev.sys_monitor_high_alert
                || cur.sys_monitor_high_threshold != prev.sys_monitor_high_threshold
                || cur.sys_monitor_net_bits != prev.sys_monitor_net_bits
        }
    };
    changed.then_some(kind)
}
