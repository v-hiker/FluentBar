use super::*;

pub(crate) fn run_self_test() -> i32 {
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

    services::notifications::set_history_limit(Config::load().notif_history_limit);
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

pub(crate) fn should_sleep_after_dwm_flush(
    dwm_ok: bool,
    flush_elapsed: Duration,
    frame_elapsed: Option<Duration>,
    frame_interval: Duration,
    consecutive_fast: &mut u32,
) -> bool {
    if !dwm_ok {
        *consecutive_fast = 0;
        return true;
    }
    if flush_elapsed < Duration::from_micros(500)
        && frame_elapsed.is_some_and(|elapsed| elapsed < frame_interval / 2)
    {
        *consecutive_fast = consecutive_fast.saturating_add(1);
        return *consecutive_fast >= 3;
    }
    *consecutive_fast = 0;
    false
}

pub(crate) fn is_batten_exe_basename(name: &str) -> bool {
    let base = name.trim();
    base.eq_ignore_ascii_case("batten.exe") || base.eq_ignore_ascii_case("fluentbar.exe")
}
