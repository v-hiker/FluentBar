mod about;
mod behavior;
pub(super) mod profiles;
mod shell;
mod system_panels;
mod updates;

use super::*;

impl SettingsWindow {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_fullpage_settings_cards(
        hits: &mut Vec<HitItem>,
        clip: (f32, f32),
        engine: &RenderEngine,
        dc: &ID2D1DeviceContext,
        pal: &ThemePalette,
        fc: &FluentColors,
        cfg: &Config,
        def_cfg: &Config,
        s: &Strings,
        lang: Lang,
        monitors: &[MonitorDesc],
        running_exes: &[String],
        taskbar_drawings: &TaskbarDrawingStatus,
        allows_replacement: bool,
        live_sys: &SystemState,
        update_status: &UpdateStatus,
        copied_diag_flash: bool,
        ime_profiles: &[ImeProfileInfo],
        ime_icons: &mut ImeIconCache,
        ime_feedback: Option<&(String, bool)>,
        ime_restarting: bool,
        reorder_drag: Option<&ReorderDragState>,
        reorder_list_meta: &mut Option<ReorderListMeta>,
        expanded_accordions: &std::collections::HashSet<AccordionId>,
        hovered: Option<usize>,
        pressed: Option<usize>,
        dragging_slider: Option<&SettingAct>,
        recording: Option<RecordTarget>,
        open_combo: Option<ComboId>,
        pending_combo: &mut Option<OpenComboMenu>,
        tab: SettingsTab,
        x: f32,
        y: &mut f32,
        w: f32,
        scale: f32,
    ) {
        match tab {
            SettingsTab::StartMenu => Self::draw_start_menu_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::Tray => Self::draw_tray_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::QuickSettings => Self::draw_quick_settings_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::Clock => Self::draw_clock_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::Monitor => Self::draw_monitor_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::Ime => Self::draw_ime_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, ime_restarting,
                    reorder_drag, reorder_list_meta, hovered, pressed, dragging_slider, recording,
                    open_combo, pending_combo, x, y, w, scale,
            ),
            SettingsTab::Notifications => Self::draw_notifications_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::Interaction => Self::draw_interaction_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, expanded_accordions, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::AutoHide => Self::draw_auto_hide_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, expanded_accordions, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::MultiMonitor => Self::draw_multi_monitor_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, expanded_accordions, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::Hotkeys => Self::draw_hotkeys_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, expanded_accordions, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::System => Self::draw_system_page(
                    hits, clip, engine, dc, pal, fc, cfg, def_cfg, s, lang, monitors,
                    running_exes, taskbar_drawings, allows_replacement, live_sys, update_status,
                    copied_diag_flash, ime_profiles, ime_icons, ime_feedback, reorder_drag,
                    reorder_list_meta, expanded_accordions, hovered, pressed, dragging_slider, recording, open_combo,
                    pending_combo, x, y, w, scale,
            ),
            SettingsTab::Updates => {
                Self::draw_updates_page(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    cfg,
                    s,
                    lang,
                    update_status,
                    hovered,
                    pressed,
                    open_combo,
                    pending_combo,
                    x,
                    y,
                    w,
                );
            }
            SettingsTab::About => {
                Self::draw_about_page(
                    hits,
                    clip,
                    engine,
                    dc,
                    pal,
                    fc,
                    cfg,
                    s,
                    lang,
                    monitors,
                    copied_diag_flash,
                    hovered,
                    pressed,
                    x,
                    y,
                    w,
                );
            }
            _ => {}
        }
    }
}
