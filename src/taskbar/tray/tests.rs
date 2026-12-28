use super::*;


    #[test]
    fn tray_right_click_reaches_hidden_callback_and_detects_the_new_menu() {
        // Isolate private-desktop window/foreground/DComp state from UIA and sibling GUI tests.
        const CHILD: &str = "BATTEN_TRAY_MENU_DESKTOP_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    concat!(
                        module_path!(),
                        "::tray_right_click_reaches_hidden_callback_and_detects_the_new_menu"
                    )
                    .strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::"))
                    .unwrap(),
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                "isolated tray menu test failed: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        use windows::core::HSTRING;
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        use windows::Win32::System::StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, GetThreadDesktop, SetThreadDesktop,
            DESKTOP_CONTROL_FLAGS, DESKTOP_CREATEWINDOW, DESKTOP_READOBJECTS,
            DESKTOP_WRITEOBJECTS, HDESK,
        };
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA;

        const CALLBACK: u32 = 0x8001;
        struct Receiver {
            menu: HWND,
            release_at: Option<POINT>,
        }
        unsafe extern "system" fn callback(
            hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            if msg == CALLBACK && (lparam.0 as u32 & 0xffff) == WM_RBUTTONUP {
                let data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Receiver;
                if let Some(receiver) = data.as_mut() {
                    receiver.release_at = Some(POINT {
                        x: wparam.0 as i16 as i32,
                        y: (wparam.0 >> 16) as i16 as i32,
                    });
                    let _ = ShowWindow(receiver.menu, SW_SHOWNOACTIVATE);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        let desktop = unsafe {
            CreateDesktopW(
                &HSTRING::from(format!("BattenTrayMenuTest-{}", std::process::id())),
                PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0),
                DESKTOP_READOBJECTS.0 | DESKTOP_CREATEWINDOW.0 | DESKTOP_WRITEOBJECTS.0,
                None,
            )
        }.unwrap();
        let desktop_handle = desktop.0 as usize;
        let result = std::thread::spawn(move || unsafe {
            let original = GetThreadDesktop(GetCurrentThreadId()).unwrap();
            SetThreadDesktop(HDESK(desktop_handle as *mut _)).unwrap();
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let instance = GetModuleHandleW(PCWSTR::null()).unwrap();
            let owner_class = windows::core::w!("BattenTrayCallbackTest");
            let class = WNDCLASSW {
                lpfnWndProc: Some(callback),
                hInstance: instance.into(),
                lpszClassName: owner_class,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&class), 0);
            let create = |class| {
                CreateWindowExW(
                    Default::default(), class, PCWSTR::null(), WS_POPUP,
                    25, 25, 200, 120, None, None, instance, None,
                ).unwrap()
            };
            let owner = create(owner_class);
            let existing = create(windows::core::w!("STATIC"));
            let menu = create(windows::core::w!("STATIC"));
            let mut receiver = Receiver { menu, release_at: None };
            SetWindowLongPtrW(owner, GWLP_USERDATA, (&mut receiver as *mut Receiver) as isize);
            let _ = ShowWindow(existing, SW_SHOWNOACTIVATE);
            let pid = std::process::id();
            let tid = GetWindowThreadProcessId(owner, None);
            let before = snapshot_process_popups(HWND::default(), pid);
            let mut entry = mk_tray("test-menu", "fixture.exe");
            entry.owner_hwnd = owner.0 as isize;
            let click = POINT { x: -170, y: 208 };
            forward_tray_mouse(&entry, WM_RBUTTONUP, click);
            assert_eq!(receiver.release_at, Some(click));
            assert!(!IsWindowVisible(owner).as_bool());
            assert!(IsWindowVisible(menu).as_bool());
            assert_eq!(find_external_tray_popup(HWND::default(), pid, tid, entry.owner_hwnd, &before), Some(menu));

            let engine = Arc::new(RenderEngine::new().unwrap());
            let mut overflow = TrayOverflowPopup::new(engine, HWND::default()).unwrap();
            SetWindowPos(
                overflow.hwnd, None, 50, 50, 300, 200, SWP_NOACTIVATE | SWP_NOZORDER,
            ).unwrap();
            overflow.visible = true;
            overflow.menu_guard_until = Some(Instant::now() + Duration::from_secs(10));
            overflow.menu_owner_pid = pid;
            assert!(!overflow.attach_context_menu(menu, POINT { x: 0, y: 0 }));
            assert!(overflow.attach_context_menu(menu, POINT { x: 100, y: 150 }));
            assert!(overflow.owns_context_menu(menu));
            assert!(overflow.menu_seen_popup);
            overflow.finish_context_menu(existing, false);
            assert!(overflow.owns_context_menu(menu));
            overflow.finish_context_menu(menu, true);
            assert!(overflow.visible);
            assert!(!overflow.owns_context_menu(menu));
            assert!(overflow.menu_guard_until.is_none());
            assert!(!overflow.menu_seen_popup);
            drop(overflow);
            for hwnd in [owner, existing, menu] {
                DestroyWindow(hwnd).unwrap();
            }
            CoUninitialize();
            let _ = SetThreadDesktop(original);
        }).join();
        let mut close = unsafe { CloseDesktop(desktop) };
        for _ in 1..40 {
            if !matches!(&close, Err(error) if error.code().0 as u32 == 0x800700aa) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
            close = unsafe { CloseDesktop(desktop) };
        }
        result.unwrap();
        close.unwrap();
    }

    fn mk_tray(stable_id: &str, exe_name: &str) -> TrayIconEntry {
        let mut entry = crate::test_support::tray_entry(&format!("100:{stable_id}"), exe_name);
        entry.stable_id = stable_id.to_string();
        entry.owner_pid = 0;
        entry.callback_msg = 0x8001;
        entry.exe_path.clear();
        entry.version = 4;
        entry.show_standard_tip = true;
        entry
    }

    #[test]
    fn tray_rect_batch_upserts_and_keeps_existing_keys_in_place() {
        let proxy = TrayProxy {
            hwnd: HWND::default(),
            start_hwnd: HWND::default(),
            tray_notify_hwnd: HWND::default(),
            rebar_hwnd: HWND::default(),
            mstask_sw_hwnd: HWND::default(),
            mstask_list_hwnd: HWND::default(),
            _dcomp_target: None,
            _dcomp_visual: None,
            _dcomp_device: None,
            icons: Default::default(),
            native_promoted: Default::default(),
            native_registry: Default::default(),
            placement: Default::default(),
            replace_native_blink: Default::default(),
            startup_broadcast_done: Default::default(),
            initial_harvest_until: Default::default(),
            harvest_retries: Default::default(),
            last_harvest_at: Default::default(),
            plugin_clip: Default::default(),
            registry_watch: None,
            last_registry_poll_at: None,
        };
        let mut entry = mk_tray("1", "fixture.exe");
        entry.guid_str = "tray-guid".to_owned();
        let first = RECT { left: 2, top: 4, right: 18, bottom: 20 };
        let moved = RECT { left: 4, right: 20, ..first };
        proxy.update_icon_rects_batch(&[]);
        proxy.update_icon_rects_batch(&[(&entry.key, first), (&entry.guid_str, first), ("", first)]);
        let key_buffer = proxy.placement.lock().unwrap().icon_rects
            .get_key_value(entry.key.as_str()).unwrap().0.as_ptr();
        proxy.update_icon_rects_batch(&[(&entry.key, first), (&entry.key, moved)]);
        assert_eq!(proxy.placement.lock().unwrap().icon_rects[entry.key.as_str()], moved);

        // The iterator runs under one placement lock for both entries.
        proxy.update_entry_rects_batch([(&entry, first), (&entry, moved)].into_iter().inspect(|_| {
            assert!(matches!(proxy.placement.try_lock(), Err(std::sync::TryLockError::WouldBlock)));
        }));
        proxy.update_icon_rects_batch(&[(&entry.key, moved), (&entry.guid_str, moved)]);

        let placement = proxy.placement.lock().unwrap();
        assert_eq!(placement.icon_rects.len(), 2);
        let (key, rect) = placement.icon_rects.get_key_value(entry.key.as_str()).unwrap();
        assert_eq!(key.as_ptr(), key_buffer);
        assert_eq!(*rect, moved);
        assert_eq!(placement.icon_rects[entry.guid_str.as_str()], moved);
    }

    #[test]
    fn tray_attention_rejects_slow_telemetry_and_detects_fast_reversals() {
        let start = Instant::now();
        let mut slow_telemetry = TrayAttention::default();
        for (index, art) in [67, 68, 67, 68, 67, 68].into_iter().enumerate() {
            let at = start + Duration::from_millis(1000 * index as u64);
            assert!(!slow_telemetry.observe(Some(TrayVisual::Pixels(art)), None, index != 0, at));
            assert!(!slow_telemetry.active_blink);
            assert!(!slow_telemetry.blank_blink);
        }

        let mut tracker = TrayAttention::default();
        for (index, art) in [1, 2, 1, 2, 1, 2].into_iter().enumerate() {
            let at = start + Duration::from_millis(350 * index as u64);
            let freeze = tracker.observe(Some(TrayVisual::Pixels(art)), None, index != 0, at);
            assert_eq!(freeze, index >= 5);
            assert_eq!(tracker.active_blink, index >= 5);
            assert!(!tracker.blank_blink);
        }
        let first_alert = tracker.started;
        tracker.observe(Some(TrayVisual::Pixels(1)), None, true, start + Duration::from_millis(2100));
        assert_eq!(tracker.started, first_alert);
        assert!(tracker.active_blink);
        tracker.observe(Some(TrayVisual::Pixels(3)), None, true, start + Duration::from_millis(2500));
        assert_eq!(tracker.alternating_changes, 0);
    }

    #[test]
    fn tray_attention_requires_repeated_blank_transitions_and_coalesces_slow_flashes() {
        let start = Instant::now();
        let lit = Some(TrayVisual::Pixels(1));
        let blank = Some(TrayVisual::Blank);

        // Single stray blank frame must not trigger false attention
        let mut single = TrayAttention::default();
        single.observe(lit, None, false, start);
        assert!(!single.observe(blank, None, true, start + Duration::from_millis(500)));
        assert!(!single.active_blink);
        assert!(!single.blank_blink);

        for half_period in [Duration::from_millis(900), Duration::from_millis(650)] {
            let mut tracker = TrayAttention::default();
            tracker.observe(lit, None, false, start);
            let first_alert = start + half_period * 2;
            let mut at = start;
            for (step, frame) in [blank, lit].into_iter().cycle().take(12).enumerate() {
                at += half_period;
                assert!(!tracker.observe(frame, None, true, at));
                if step == 0 {
                    assert!(!tracker.active_blink);
                } else {
                    assert_eq!(tracker.started, Some(first_alert));
                    assert_eq!(tracker.last_blink_at, Some(at));
                    assert!(tracker.active_blink);
                    assert!(tracker.blank_blink);
                }
            }
            let next_gap = at + TRAY_BLINK_GAP;
            tracker.observe(blank, None, true, next_gap);
            assert_eq!(tracker.started, Some(first_alert));
            let next_alert = next_gap + half_period;
            tracker.observe(lit, None, true, next_alert);
            assert_eq!(tracker.started, Some(next_alert));
            assert!(tracker.active_blink);
        }
    }

    #[test]
    fn tray_visual_eq_compares_displayed_art_and_ignores_blink_tracking() {
        let mut before = mk_tray("1", "QQ.exe");
        let mut after = before.clone();
        let now = Instant::now();
        after.attention.started = Some(now);
        after.attention.last_blink_at = Some(now);
        after.attention.changed_at = Some(now);
        after.attention.visual = Some(TrayVisual::Blank);
        after.attention.previous_visual = Some(TrayVisual::Pixels(1));
        after.attention.alternating_changes = 3;
        assert!(before.visual_eq(&after));

        let art = TrayArtwork {
            revision: before.icon_rev,
            hicon: 0,
            _hicon_owner: None,
            pixels: None,
        };
        after.attention.steady_art = Some(art.clone());
        assert!(!before.visual_eq(&after));
        before.attention.steady_art = Some(art);
        after.icon_rev += 1;
        assert!(before.visual_eq(&after));
        after.attention.steady_art.as_mut().unwrap().revision += 1;
        assert!(!before.visual_eq(&after));
    }

    #[test]
    fn native_blink_keeps_blank_and_alternating_frames_when_replacement_is_off() {
        let mut icon = mk_tray("1", "QQ.exe");
        icon.attention.visual = Some(TrayVisual::Pixels(1));
        icon.icon_pixels = Some((1, 1, Arc::new(vec![1, 0, 0, 255])));
        icon.attention.steady_art = Some(TrayArtwork {
            revision: icon.icon_rev,
            hicon: 0,
            _hicon_owner: None,
            pixels: icon.icon_pixels.clone(),
        });
        let mut icons = vec![icon.clone()];
        let update = |icons: &mut Vec<TrayIconEntry>, visual, pixels| {
            assert!(apply_notify_icon_state_transition(
                icons,
                NotifyIconWireInput {
                    dw_message: NIM_MODIFY,
                    owner_hwnd: 100,
                    owner_pid: 0,
                    u_id: 1,
                    u_flags: NIF_ICON,
                    u_callback_message: 0,
                    raw_guid: String::new(),
                    tip: String::new(),
                    hidden_update: None,
                    u_timeout_or_version: 0,
                    raw_hicon: 0,
                    copied_icon: 0,
                    copied_owner: None,
                    extracted_pixels: pixels,
                    attention: TrayAttentionUpdate { visual: Some(visual), balloon_hash: None },
                },
                false,
                |_| (String::new(), String::new()),
            ));
        };
        update(&mut icons, TrayVisual::Blank, None);
        assert!(icons[0].attention.native_blank);
        assert!(icons[0].attention.steady_art.is_none());
        assert!(icons[0].icon_pixels.is_none());
        assert!(!icons[0].visual_eq(&icon));

        for art in [1u8, 2, 1, 2, 1, 2] {
            let previous = icons[0].clone();
            let pixels = Some((1, 1, Arc::new(vec![art, 0, 0, 255])));
            update(&mut icons, TrayVisual::Pixels(u64::from(art)), pixels.clone());
            assert!(!icons[0].attention.native_blank);
            assert!(icons[0].attention.steady_art.is_none());
            assert_eq!(icons[0].icon_pixels, pixels);
            assert!(!icons[0].visual_eq(&previous));
        }
        assert!(icons[0].attention.alternating_changes >= 4);
    }

    #[test]
    fn tray_message_wire_distinguishes_balloon_and_blank_icon_from_empty_balloon() {
        let mut icon = mk_tray("1", "QQ.exe");
        icon.exe_path = r"C:\QQ.exe".into();
        icon.icon_pixels = Some((1, 1, Arc::new(vec![0, 0, 255, 255])));
        icon.attention.visual = Some(TrayVisual::Pixels(1));
        let icons = Arc::new(Mutex::new(vec![icon]));
        let mut hdr: ShellTrayDataHeader = unsafe { std::mem::zeroed() };
        hdr.dw_message = NIM_MODIFY;
        hdr.nid.hwnd = 100;
        hdr.nid.u_id = 1;
        hdr.nid.u_flags = NIF_INFO;
        let replace_native_blink = AtomicBool::new(true);

        assert!(unsafe { handle_notify_icon(&icons, &hdr, &replace_native_blink) });
        assert!(icons.lock().unwrap()[0].attention.started.is_none());
        hdr.nid.sz_info[0] = u16::from(b'M');
        assert!(unsafe { handle_notify_icon(&icons, &hdr, &replace_native_blink) });
        let first_balloon = icons.lock().unwrap()[0].attention.balloon_at;
        assert!(first_balloon.is_some());
        // Duplicate dirty NIF_INFO within 60s must not refresh balloon_at
        std::thread::sleep(Duration::from_millis(5));
        assert!(unsafe { handle_notify_icon(&icons, &hdr, &replace_native_blink) });
        assert_eq!(icons.lock().unwrap()[0].attention.balloon_at, first_balloon);

        hdr.nid.u_flags = NIF_ICON;
        assert!(unsafe { handle_notify_icon(&icons, &hdr, &replace_native_blink) });
        let icons = icons.lock().unwrap();
        assert!(icons[0].icon_pixels.is_some());
        assert!(icons[0].attention.visual == Some(TrayVisual::Blank));
    }

    fn stock_icon_wire_handle() -> u32 {
        use windows::Win32::UI::WindowsAndMessaging::{LoadIconW, IDI_APPLICATION};

        let stock_icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap();
        let raw = stock_icon.0 as usize as u32;
        assert_ne!(raw, 0);
        raw
    }

    #[test]
    fn hidden_notify_modify_preserves_pixels_and_invalidates_changed_handle() {
        let mut icon = mk_tray("1", "fixture.exe");
        icon.exe_path = r"C:\fixture.exe".into();
        icon.icon_pixels = Some((1, 1, Arc::new(vec![0, 0, 255, 255])));
        icon.attention.visual = Some(TrayVisual::Pixels(1));
        let stock = stock_icon_wire_handle();
        let prior = stock ^ 2;
        icon.attention.raw_hicon = prior;
        let icons = Arc::new(Mutex::new(vec![icon.clone()]));
        let mut hdr: ShellTrayDataHeader = unsafe { std::mem::zeroed() };
        hdr.dw_message = NIM_MODIFY;
        hdr.nid.hwnd = icon.owner_hwnd as u32;
        hdr.nid.u_id = icon.u_id;
        hdr.nid.u_flags = NIF_ICON | NIF_STATE;
        hdr.nid.dw_state = NIS_HIDDEN;
        hdr.nid.dw_state_mask = NIS_HIDDEN;
        let replace_native_blink = AtomicBool::new(false);

        for (hicon, expected_raw) in [(prior, prior), (stock, 0), (0, 0)] {
            hdr.nid.h_icon = hicon;
            assert!(unsafe { handle_notify_icon(&icons, &hdr, &replace_native_blink) });
            let list = icons.lock().unwrap();
            let entry = &list[0];
            assert!(entry.hidden);
            assert_eq!(entry.icon_pixels, icon.icon_pixels);
            assert_eq!(entry.icon_rev, icon.icon_rev);
            assert_eq!(entry.attention.raw_hicon, expected_raw);
            assert!(entry.attention.visual == Some(TrayVisual::Pixels(1)));
            assert!(!entry.attention.native_blank);
            assert!(entry.attention.started.is_none());
        }
    }

    #[test]
    fn reused_handle_notify_modify_extracts_new_pixels_and_zero_handle_is_blank() {
        // An app may recycle an HICON handle (DestroyIcon + CreateIconIndirect) while
        // still delivering fresh pixel artwork; NIF_ICON must still extract when visible.
        let mut icon = mk_tray("1", "fixture.exe");
        icon.exe_path = r"C:\fixture.exe".into();
        icon.icon_pixels = Some((1, 1, Arc::new(vec![0, 0, 255, 255])));
        icon.attention.visual = Some(TrayVisual::Pixels(1));
        icon.attention.raw_hicon = stock_icon_wire_handle();
        let icons = Arc::new(Mutex::new(vec![icon.clone()]));
        let mut hdr: ShellTrayDataHeader = unsafe { std::mem::zeroed() };
        hdr.dw_message = NIM_MODIFY;
        hdr.nid.hwnd = icon.owner_hwnd as u32;
        hdr.nid.u_id = icon.u_id;
        hdr.nid.u_flags = NIF_ICON;
        hdr.nid.h_icon = icon.attention.raw_hicon;
        let replace_native_blink = AtomicBool::new(false);

        assert!(unsafe { handle_notify_icon(&icons, &hdr, &replace_native_blink) });
        {
            let list = icons.lock().unwrap();
            assert!(list[0].icon_rev > icon.icon_rev);
            assert!(!list[0].visual_eq(&icon));
            assert!(!list[0].attention.native_blank);
            assert!(matches!(list[0].attention.visual, Some(TrayVisual::Pixels(_))));
        }

        hdr.nid.h_icon = 0;
        assert!(unsafe { handle_notify_icon(&icons, &hdr, &replace_native_blink) });
        let list = icons.lock().unwrap();
        assert!(list[0].attention.visual == Some(TrayVisual::Blank));
        assert!(list[0].attention.native_blank);
        assert_eq!(list[0].attention.raw_hicon, 0);
        assert!(list[0].icon_pixels.is_none());
    }

    #[test]
    fn notification_title_selects_the_mail_icon_of_the_same_process() {
        let mut qq = mk_tray("1", "QQ.exe");
        qq.owner_pid = 12;
        qq.tooltip = "QQ".into();
        let mut mail = mk_tray("2", "QQ.exe");
        mail.owner_pid = qq.owner_pid;
        mail.tooltip = "QQ邮箱提醒".into();
        let item = crate::services::NotificationItem {
            raw_app_id: "QQ".into(),
            app_name: "QQ".into(),
            title: "QQ邮箱提醒".into(),
            ..Default::default()
        };
        let icons = [qq, mail];
        let target = super::super::attention::ToastAppMatch::new(&item).best_tray(&icons).unwrap();
        assert_eq!(target.stable_id, "2");
    }

    #[test]
    fn tray_wire_structs_and_lparam_match_windows_abi() {
        assert_eq!(std::mem::size_of::<WinNotifyIconIdentifier>(), 40);
        assert_eq!(std::mem::size_of::<AppBarDataV2>(), 40);
        assert_eq!(std::mem::size_of::<AppBarMsgDataV3>(), 64);
        let lp = make_lparam(3200, 2112);
        let x = (lp & 0xFFFF) as i16 as i32;
        let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
        assert_eq!((x, y), (3200, 2112));
    }

    #[test]
    fn partition_tray_icons_supports_bidirectional_promote_and_demote() {
        let all = vec![
            mk_tray("wechat.exe:1", "wechat.exe"),
            mk_tray("steam.exe:2", "steam.exe"),
            mk_tray("discord.exe:3", "discord.exe"),
        ];
        let mut native = NativePromotedMatch::default();
        native.exes.insert("wechat.exe".to_string());

        let mut pinned = Vec::new();
        let mut hidden = Vec::new();

        // Initial: wechat promoted via native, steam & discord in overflow
        let (prom0, over0) = partition_tray_icons(&all, &native, &pinned, &hidden, &[]);
        assert_eq!(prom0.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(), vec!["wechat.exe:1"]);
        assert_eq!(
            over0.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["steam.exe:2", "discord.exe:3"]
        );

        // Promote steam.exe:2 (add to pinned_tray_apps, remove from hidden_tray_apps)
        hidden.retain(|id| id != "steam.exe:2");
        pinned.push("steam.exe:2".to_string());
        let (prom1, over1) = partition_tray_icons(&all, &native, &pinned, &hidden, &[]);
        assert_eq!(
            prom1.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["wechat.exe:1", "steam.exe:2"]
        );
        assert_eq!(over1.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(), vec!["discord.exe:3"]);

        // Demote native-promoted wechat.exe:1 (add to hidden_tray_apps, remove from pinned_tray_apps)
        pinned.retain(|id| id != "wechat.exe:1");
        hidden.push("wechat.exe:1".to_string());
        let (prom2, over2) = partition_tray_icons(&all, &native, &pinned, &hidden, &[]);
        assert_eq!(prom2.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(), vec!["steam.exe:2"]);
        assert_eq!(
            over2.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["wechat.exe:1", "discord.exe:3"]
        );

        // Re-promote wechat.exe:1 (remove from hidden_tray_apps, add to pinned_tray_apps)
        hidden.retain(|id| id != "wechat.exe:1");
        pinned.push("wechat.exe:1".to_string());
        let (prom3, over3) = partition_tray_icons(&all, &native, &pinned, &hidden, &[]);
        assert_eq!(
            prom3.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["wechat.exe:1", "steam.exe:2"]
        );
        assert_eq!(over3.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(), vec!["discord.exe:3"]);
    }

    #[test]
    fn a_shared_record_preserves_unrelated_native_ranks() {
        let native_reg = NativeTrayRegistryState {
            records: [
                ("first.exe", true),
                ("second.exe", true),
                ("shared.exe", false),
                ("hidden-first.exe", false),
                ("hidden-second.exe", false),
            ].into_iter().enumerate().map(|(rank, (exe, promoted))| NativeTrayRecord {
                subkey: rank.to_string(),
                subkey_u64: Some(rank as u64),
                exe_name_lower: exe.into(),
                is_promoted: Some(promoted),
                order_idx: Some(rank),
                ..Default::default()
            }).collect(),
            ui_order_list: vec![0, 1, 2, 3, 4],
        };
        let mut shared_second = mk_tray("shared.exe:2", "shared.exe");
        shared_second.u_id = 2;
        let all = [
            mk_tray("second.exe:1", "second.exe"),
            mk_tray("hidden-second.exe:1", "hidden-second.exe"),
            mk_tray("shared.exe:1", "shared.exe"),
            shared_second,
            mk_tray("first.exe:1", "first.exe"),
            mk_tray("hidden-first.exe:1", "hidden-first.exe"),
        ];
        let stale_order = [
            "second.exe:1", "first.exe:1", "hidden-second.exe:1", "hidden-first.exe:1",
            "shared.exe:2", "shared.exe:1",
        ].map(str::to_owned);
        let (promoted, overflow) = partition_tray_icons_with_registry(
            &all, &native_reg, &[], &[], &stale_order,
        );
        assert_eq!(
            promoted.iter().map(|entry| entry.stable_id.as_str()).collect::<Vec<_>>(),
            ["first.exe:1", "second.exe:1"],
        );
        assert_eq!(
            overflow.iter().map(|entry| entry.stable_id.as_str()).collect::<Vec<_>>(),
            ["shared.exe:2", "shared.exe:1", "hidden-first.exe:1", "hidden-second.exe:1"],
        );
    }

    #[test]
    fn win11_legacy_speaker_guid_filtered_and_registry_state_precedence() {
        let mut hidden_speaker = mk_tray("7820ae73-23e3-4229-82c1-e41cb67d5b9c", "explorer.exe");
        hidden_speaker.guid_str = "7820ae73-23e3-4229-82c1-e41cb67d5b9c".to_string();
        assert!(is_hidden_win11_shell_tray_guid(&hidden_speaker.guid_str, "", ""));
        assert!(!is_hidden_win11_shell_tray_guid("7820ae78-23e3-4229-82c1-e41cb67d5b9c", "", "Safely Remove"));

        let qq = mk_tray("qq.exe:1", "qq.exe");
        let steam = mk_tray("steam.exe:2", "steam.exe");
        let wechat = mk_tray("wechat.exe:3", "wechat.exe");
        let reg = NativeTrayRegistryState {
            records: vec![
                NativeTrayRecord {
                    subkey: "300".into(),
                    subkey_u64: Some(300),
                    exe_path_lower: String::new(),
                    exe_name_lower: "wechat.exe".into(),
                    guid_norm: None,
                    uid: None,
                    is_promoted: Some(true),
                    order_idx: Some(0),
                },
                NativeTrayRecord {
                    subkey: "100".into(),
                    subkey_u64: Some(100),
                    exe_path_lower: String::new(),
                    exe_name_lower: "qq.exe".into(),
                    guid_norm: None,
                    uid: None,
                    is_promoted: Some(true),
                    order_idx: Some(1),
                },
                NativeTrayRecord {
                    subkey: "200".into(),
                    subkey_u64: Some(200),
                    exe_path_lower: String::new(),
                    exe_name_lower: "steam.exe".into(),
                    guid_norm: None,
                    uid: None,
                    is_promoted: Some(false),
                    order_idx: Some(2),
                },
            ],
            ui_order_list: vec![300, 100, 200],
        };
        let stale_user_order = vec!["qq.exe:1".to_string(), "wechat.exe:3".to_string()];
        let (prom, over) = partition_tray_icons_with_registry(
            &[hidden_speaker, steam, qq, wechat],
            &reg,
            &[],
            &[],
            &stale_user_order,
        );
        assert_eq!(prom.iter().map(|i| i.exe_name.as_str()).collect::<Vec<_>>(), vec!["wechat.exe", "qq.exe"]);
        assert_eq!(over.iter().map(|i| i.exe_name.as_str()).collect::<Vec<_>>(), vec!["steam.exe"]);
    }

    #[test]
    fn tray_tooltip_text_layout_pos_and_showtip_rules_work() {
        let clash_tip = "Clash Verge 2.5.10\r\n系统代理: on\r\nTUN: off\r\n订阅: 狗子云 🐾\n\n";
        let norm = normalize_tooltip_text(clash_tip);
        assert_eq!(
            norm,
            "Clash Verge 2.5.10\n系统代理: on\nTUN: off\n订阅: 狗子云 🐾"
        );
        assert_eq!(compute_tooltip_card_size(140.0, 72.0, 360.0, 380.0), (164.0, 90.0));
        assert_eq!(compute_tooltip_card_size(500.0, 500.0, 360.0, 380.0), (360.0, 380.0));

        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let anchor_bottom = RECT {
            left: 1860,
            top: 1040,
            right: 1888,
            bottom: 1072,
        };
        let (x_clamped, y_above) =
            compute_tooltip_window_pos(anchor_bottom, 200, 90, 10, true, mon, 8);
        assert_eq!(x_clamped, 1920 - 8 - 200 - 10);
        assert_eq!(y_above, 1040 - 8 - 90 - 10);

        let anchor_top = RECT {
            left: 400,
            top: 8,
            right: 428,
            bottom: 40,
        };
        let (x_top, y_flipped_below) =
            compute_tooltip_window_pos(anchor_top, 160, 90, 10, true, mon, 8);
        assert_eq!(x_top, 414 - 80 - 10);
        assert_eq!(y_flipped_below, 40 + 8 - 10);

        let mut ic = mk_tray("clash.exe:1", "clash.exe");
        ic.version = 0;
        ic.show_standard_tip = false;
        assert!(should_show_standard_tooltip(&ic));
        ic.version = 4;
        assert!(!should_show_standard_tooltip(&ic));
        ic.show_standard_tip = true;
        assert!(should_show_standard_tooltip(&ic));
    }

    #[test]
    fn tray_overflow_grid_supports_fixed_cols_rows_and_optional_scroll() {
        // 32 icons, FixedColumns=5: non-scrollable expands all 7 rows; scrollable caps to 5 rows.
        let (_, height_all, cols_all, rows_all) = compute_tray_overflow_grid(
            32,
            TrayOverflowLayout::FixedColumns,
            5,
            false,
            1920.0,
            1080.0,
            46.0,
            44.0,
        );
        assert_eq!(cols_all, 5);
        assert_eq!(rows_all, 7);
        assert_eq!(height_all, 328);

        let (_, height_scr, cols_scr, rows_scr) = compute_tray_overflow_grid(
            32,
            TrayOverflowLayout::FixedColumns,
            5,
            true,
            1920.0,
            1080.0,
            46.0,
            44.0,
        );
        assert_eq!(cols_scr, 5);
        assert_eq!(rows_scr, 5);
        assert_eq!(height_scr, 240);

        // FixedRows=4 with 18 icons => 5 columns x 4 rows.
        let (_, _, cols_fr, rows_fr) = compute_tray_overflow_grid(
            18,
            TrayOverflowLayout::FixedRows,
            4,
            false,
            1920.0,
            1080.0,
            46.0,
            44.0,
        );
        assert_eq!(cols_fr, 5);
        assert_eq!(rows_fr, 4);
    }

    #[test]
    fn tray_overflow_grid_fits_hit_rects_and_padding_without_a_footer() {
        let (width, height, cols, rows) = compute_tray_overflow_grid(
            4, TrayOverflowLayout::FixedColumns, 2, false, 108.0, 102.0, 40.0, 38.0,
        );
        assert_eq!((width, height, cols, rows), (108, 102, 2, 2));
        let last = overflow_cell_rect(3, cols, 40.0, 38.0);
        assert_eq!(last.x + last.w + OVERFLOW_GRID_X, width as f32);
        assert_eq!(last.y + last.h + OVERFLOW_GRID_Y, height as f32);

        let (_, height, _, rows) = compute_tray_overflow_grid(
            4, TrayOverflowLayout::FixedColumns, 2, false, 108.0, 101.0, 40.0, 38.0,
        );
        assert_eq!((height, rows), (64, 1));
    }

    #[test]
    fn classify_incoming_drag_zone_handles_chevron_corridor_and_panel() {
        let pop_rc = RECT {
            left: 1400,
            top: 760,
            right: 1740,
            bottom: 1020,
        };
        let chev_rc = RECT {
            left: 1560,
            top: 1040,
            right: 1584,
            bottom: 1072,
        };
        let bar_edge_y = 1032;
        // Inside panel grid
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1520, y: 900 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::InsidePanel
        );
        // Hovering on `^` chevron button stays in BridgeOrChevron so panel remains open
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1572, y: 1056 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::BridgeOrChevron
        );
        // Diagonal corridor between chevron and overflow panel bottom
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1540, y: 1028 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::BridgeOrChevron
        );
        // Air gap right above outer tray icons still bridges into the panel
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1620, y: 1028 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::BridgeOrChevron
        );
        // Returning back onto outer tray icons right next to `^` AND underneath `pop_rc` cancels overflow immediately
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1600, y: 1056 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::Outside
        );
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1650, y: 1033 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::Outside
        );

        // Equivalent check for Top-edge taskbar
        let top_pop_rc = RECT {
            left: 1400,
            top: 56,
            right: 1740,
            bottom: 316,
        };
        let top_chev_rc = RECT {
            left: 1560,
            top: 8,
            right: 1584,
            bottom: 40,
        };
        let top_edge_y = 48;
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1650, y: 24 },
                top_pop_rc,
                top_chev_rc,
                top_edge_y,
                BarEdge::Top,
                1.0,
            ),
            IncomingDragZone::Outside
        );
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1650, y: 50 },
                top_pop_rc,
                top_chev_rc,
                top_edge_y,
                BarEdge::Top,
                1.0,
            ),
            IncomingDragZone::BridgeOrChevron
        );
    }

    #[test]
    fn native_tray_write_result_combine_preserves_failure_and_sync() {
        use NativeTrayWriteResult::*;
        assert_eq!(SkippedUnsupported.combine(SkippedUnsupported), SkippedUnsupported);
        assert_eq!(SkippedUnsupported.combine(Synced), Synced);
        assert_eq!(Synced.combine(SkippedUnsupported), Synced);
        assert_eq!(Synced.combine(WriteFailed), WriteFailed);
        assert_eq!(SkippedUnsupported.combine(WriteFailed), WriteFailed);
        assert!(!SkippedUnsupported.is_failure());
        assert!(!Synced.is_failure());
        assert!(WriteFailed.is_failure());
    }

    #[test]
    fn tray_click_messages_and_owner_fg_match_native_win32_rules() {
        assert_eq!(tray_click_messages(WM_LBUTTONUP, 0), vec![WM_LBUTTONDOWN, WM_LBUTTONUP]);
        assert_eq!(
            tray_click_messages(WM_LBUTTONUP, 3),
            vec![WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT as u32]
        );
        assert_eq!(
            tray_click_messages(WM_LBUTTONUP, 4),
            vec![WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT as u32]
        );
        // Double-click within system dblclk window must preserve WM_LBUTTONUP before NIN_SELECT
        assert_eq!(
            tray_click_messages(WM_LBUTTONDBLCLK, 0),
            vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP]
        );
        assert_eq!(
            tray_click_messages(WM_LBUTTONDBLCLK, 3),
            vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT as u32]
        );
        assert_eq!(
            tray_click_messages(WM_LBUTTONDBLCLK, 4),
            vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT as u32]
        );
        assert_eq!(
            tray_click_messages(WM_RBUTTONUP, 4),
            vec![WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU]
        );
        assert_eq!(
            tray_click_messages(WM_MBUTTONUP, 0),
            vec![WM_MBUTTONDOWN, WM_MBUTTONUP]
        );
        assert_eq!(
            tray_click_messages(WM_MBUTTONUP, 4),
            vec![WM_MBUTTONDOWN, WM_MBUTTONUP]
        );
        assert_eq!(
            tray_click_messages(WM_MBUTTONDBLCLK, 0),
            vec![WM_MBUTTONDBLCLK, WM_MBUTTONUP]
        );
        assert_eq!(
            tray_click_messages(WM_MBUTTONDBLCLK, 4),
            vec![WM_MBUTTONDBLCLK, WM_MBUTTONUP]
        );
        assert!(tray_click_allows_dblclk_escalation(WM_LBUTTONUP));
        assert!(!tray_click_allows_dblclk_escalation(WM_LBUTTONDBLCLK));
        assert!(!tray_click_allows_dblclk_escalation(WM_RBUTTONUP));
        assert!(!tray_click_allows_dblclk_escalation(WM_MBUTTONUP));
        assert!(!tray_click_allows_dblclk_escalation(WM_MBUTTONDBLCLK));
    }

    #[test]
    fn notify_icon_state_transition_prevents_zombie_modify_and_refreshes_guid_owner() {
        let mut list = Vec::new();
        let resolve = |h: isize| (format!("app_{h}.exe"), format!(r"C:\Apps\app_{h}.exe"));

        // 1. Unknown NIM_MODIFY without NIF_MESSAGE must return false and not insert a callback_msg=0 zombie
        let ok_zombie = apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_MODIFY,
                owner_hwnd: 1001,
                owner_pid: 10,
                u_id: 1,
                u_flags: NIF_ICON | NIF_TIP,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: "Argus".to_string(),
                hidden_update: None,
                u_timeout_or_version: 0,
                raw_hicon: 0,
                copied_icon: 123,
                copied_owner: None,
                extracted_pixels: None,
                attention: Default::default(),
            },
            true,
            resolve,
        );
        assert!(!ok_zombie);
        assert!(list.is_empty());

        // 2. Unknown NIM_MODIFY with NIF_MESSAGE registers clickable entry AND returns false (ManagedShell parity)
        let ok_mod_cb = apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_MODIFY,
                owner_hwnd: 1002,
                owner_pid: 20,
                u_id: 1,
                u_flags: NIF_MESSAGE | NIF_TIP | NIF_GUID,
                u_callback_message: 0x8001,
                raw_guid: "{AAAA}".to_string(),
                tip: "App2".to_string(),
                hidden_update: None,
                u_timeout_or_version: 4,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
                attention: Default::default(),
            },
            true,
            resolve,
        );
        assert!(!ok_mod_cb);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].callback_msg, 0x8001);

        // 3. Re-registering by GUID (e.g. without NIF_GUID on NIM_ADD) refreshes recreated owner_hwnd/u_id,
        // and NIM_ADD/NIM_MODIFY uTimeout (e.g. 4) MUST NOT overwrite version from 0 on legacy v0 icons!
        let ok_guid_refresh = apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_ADD,
                owner_hwnd: 2002,
                owner_pid: 20,
                u_id: 7,
                u_flags: NIF_MESSAGE | NIF_TIP,
                u_callback_message: 0x8002,
                raw_guid: "{AAAA}".to_string(),
                tip: "App2 v2".to_string(),
                hidden_update: None,
                u_timeout_or_version: 4,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
                attention: Default::default(),
            },
            true,
            resolve,
        );
        assert!(ok_guid_refresh);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].owner_hwnd, 2002);
        assert_eq!(list[0].u_id, 7);
        assert_eq!(list[0].key, "2002:7");
        assert_eq!(list[0].callback_msg, 0x8002);
        assert_eq!(list[0].version, 0);

        // Fresh v0 legacy entry with balloon timeout=4 also stays version=0 until explicit NIM_SETVERSION
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_ADD,
                owner_hwnd: 3003,
                owner_pid: 30,
                u_id: 1,
                u_flags: NIF_MESSAGE | NIF_TIP,
                u_callback_message: 0x0922,
                raw_guid: String::new(),
                tip: "WeGame".to_string(),
                hidden_update: None,
                u_timeout_or_version: 4,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
                attention: Default::default(),
            },
            true,
            resolve,
        ));
        assert_eq!(list[1].version, 0);
        let _ = list.pop();

        // 4. NIM_SETVERSION updates by single-owner fallback and rejects > 4
        assert!(!apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_SETVERSION,
                owner_hwnd: 2002,
                owner_pid: 20,
                u_id: 99,
                u_flags: 0,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: String::new(),
                hidden_update: None,
                u_timeout_or_version: 5,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
                attention: Default::default(),
            },
            true,
            resolve,
        ));
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_SETVERSION,
                owner_hwnd: 2002,
                owner_pid: 20,
                u_id: 99,
                u_flags: 0,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: String::new(),
                hidden_update: None,
                u_timeout_or_version: 3,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
                attention: Default::default(),
            },
            true,
            resolve,
        ));
        assert_eq!(list[0].version, 3);
    }

    #[test]
    fn tray_click_foreground_nudge_handles_overflow_close_revert_safely() {
        assert!(should_nudge_tray_click_foreground(false, true, false, false));
        assert!(should_nudge_tray_click_foreground(false, false, true, false));
        // When overflow hides and OS returns focus to prior Chrome window, left-click still nudges newly opened app
        assert!(should_nudge_tray_click_foreground(false, false, false, true));
        // A right-click menu claims its own foreground from any of these starting states.
        assert!(!should_nudge_tray_click_foreground(true, true, false, false));
        assert!(!should_nudge_tray_click_foreground(true, false, true, false));
        assert!(!should_nudge_tray_click_foreground(true, false, false, true));
        // If user actively switched to a 3rd window, do not steal focus away
        assert!(!should_nudge_tray_click_foreground(false, false, false, false));
    }

    #[test]
    fn native_tray_scan_flags_forwarding_and_overflow_delays_match_win11() {
        assert_eq!(parse_notify_icon_hidden(0, 1, 1), None);
        assert_eq!(parse_notify_icon_hidden(NIF_STATE, 1, 0), None);
        assert_eq!(parse_notify_icon_hidden(NIF_STATE, 1, 1), Some(true));
        assert_eq!(parse_notify_icon_hidden(NIF_STATE, 0, 1), Some(false));

        assert!(!should_forward_notify_to_explorer(NIM_DELETE, false, true));
        assert!(should_forward_notify_to_explorer(NIM_DELETE, false, false));
        assert!(should_forward_notify_to_explorer(NIM_ADD, false, true));
        assert!(should_forward_notify_to_explorer(NIM_MODIFY, false, true));
        assert!(should_forward_notify_to_explorer(NIM_DELETE, true, true));
        assert!(should_forward_notify_to_explorer(NIM_ADD, true, true));

        assert!(should_skip_explorer_harvest_class("Shell_TrayWnd"));
        assert!(should_skip_explorer_harvest_class("Progman"));
        assert!(should_skip_explorer_harvest_class("CabinetWClass"));
        assert!(!should_skip_explorer_harvest_class("SystemTray_Main"));
        assert!(!should_skip_explorer_harvest_class("BluetoothNotificationAreaIconWindowClass"));

        assert!(!is_foreign_third_party_tray_winner(0, 100, 200));
        assert!(!is_foreign_third_party_tray_winner(100, 100, 200));
        assert!(!is_foreign_third_party_tray_winner(200, 100, 200));
        assert!(is_foreign_third_party_tray_winner(300, 100, 200));
        assert!(is_foreign_third_party_tray_winner(300, 100, 0));

        assert_eq!(overflow_click_close_delay_ms(true, 500), 220);
        assert_eq!(overflow_click_close_delay_ms(false, 200), 400);
        assert_eq!(overflow_click_close_delay_ms(false, 500), 500);
        assert_eq!(overflow_click_close_delay_ms(false, 900), 580);
    }

    #[test]
    fn v0_hidden_single_click_without_response_escalates_once_to_dblclk() {
        assert!(should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, false, false, false, true
        ));
        // Only v0 hidden single-clicks without prior response escalate
        assert!(!should_escalate_tray_single_click_to_dblclk(
            3, false, false, false, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            4, false, false, false, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, true, false, false, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, true, false, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, true, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, true, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, true, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, false, true, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, false, false, true, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, false, false, false, false
        ));

        // Helper / 0x0 / toolwindows must not suppress WeGame v0 single-click -> dblclk escalation
        assert!(!is_activatable_tray_window_geometry(0, 0, 0, "WeGameHelper"));
        assert!(!is_activatable_tray_window_geometry(0, 1, 1, "Qt5QWindowIcon"));
        assert!(!is_activatable_tray_window_geometry(
            WS_EX_TOOLWINDOW.0,
            400,
            300,
            "Chrome_WidgetWin_1"
        ));
        assert!(!is_activatable_tray_window_geometry(
            WS_EX_NOACTIVATE.0,
            800,
            600,
            "TWINCONTROL"
        ));
        assert!(!is_activatable_tray_window_geometry(
            0,
            120,
            50,
            "tooltips_class32"
        ));
        assert!(is_activatable_tray_window_geometry(
            0,
            960,
            640,
            "Chrome_WidgetWin_1"
        ));
        assert!(is_activatable_tray_window_geometry(
            WS_EX_TOOLWINDOW.0 | WS_EX_APPWINDOW.0,
            960,
            640,
            "WeGame"
        ));
    }

    #[test]
    fn overflow_deactivate_bounce_guard_suppresses_spurious_startup_inactive_only() {
        assert!(should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            0,
            false,
            false,
            false,
        ));
        assert!(should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(280)),
            1,
            false,
            false,
            false,
        ));

        // Any explicit user action, hidden popup, exhausted reclaims, or expired grace closes normally
        assert!(!should_ignore_overflow_deactivate_bounce(
            false,
            Some(Duration::from_millis(20)),
            0,
            false,
            false,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            0,
            true,
            false,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            0,
            false,
            true,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            0,
            false,
            false,
            true,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            2,
            false,
            false,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(281)),
            0,
            false,
            false,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            None,
            0,
            false,
            false,
            false,
        ));
    }

    #[test]
    fn same_pid_multi_hwnd_re_registration_deduplicates_without_breaking_multi_instance_or_sensors() {
        let mut list = Vec::new();
        let resolve = |_: isize| ("wallpaper64.exe".to_string(), r"E:\Apps\wallpaper64.exe".to_string());
        let px_wp = Some((2, 2, Arc::new(vec![1u8, 2, 3, 4])));

        // 10 different hwnds from the same PID & u_id=1000 collapse into 1 entry
        for i in 0..10isize {
            let hwnd = 9000 + i;
            assert!(apply_notify_icon_state_transition(
                &mut list,
                NotifyIconWireInput {
                    dw_message: NIM_ADD,
                    owner_hwnd: hwnd,
                    owner_pid: 27088,
                    u_id: 1000,
                    u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
                    u_callback_message: 0x8001,
                    raw_guid: String::new(),
                    tip: "Wallpaper Engine".to_string(),
                    hidden_update: None,
                    u_timeout_or_version: 0,
                    raw_hicon: 0,
                    copied_icon: 0,
                    copied_owner: None,
                    extracted_pixels: px_wp.clone(),
                    attention: Default::default(),
                },
                true,
                resolve,
            ));
        }
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].owner_hwnd, 9009);

        // Dummy sibling window with callback_msg == 0 MUST NOT hijack clickable owner_hwnd
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_ADD,
                owner_hwnd: 9999,
                owner_pid: 27088,
                u_id: 1000,
                u_flags: NIF_TIP,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: "Wallpaper Engine".to_string(),
                hidden_update: None,
                u_timeout_or_version: 0,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: px_wp.clone(),
                attention: Default::default(),
            },
            true,
            resolve,
        ));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].owner_hwnd, 9009);
        assert_eq!(list[0].callback_msg, 0x8001);

        // Stale older hwnd sending NIM_DELETE MUST NOT delete the active icon
        assert!(!apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_DELETE,
                owner_hwnd: 9000,
                owner_pid: 27088,
                u_id: 1000,
                u_flags: 0,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: String::new(),
                hidden_update: None,
                u_timeout_or_version: 0,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
                attention: Default::default(),
            },
            true,
            resolve,
        ));
        assert_eq!(list.len(), 1);

        // Same PID, different u_id, identical non-empty tooltip & identical pixels -> still deduplicated
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_ADD,
                owner_hwnd: 9010,
                owner_pid: 27088,
                u_id: 1001,
                u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
                u_callback_message: 0x8001,
                raw_guid: String::new(),
                tip: "Wallpaper Engine".to_string(),
                hidden_update: None,
                u_timeout_or_version: 0,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: px_wp.clone(),
                attention: Default::default(),
            },
            true,
            resolve,
        ));
        assert_eq!(list.len(), 1);

        // Multi-instance app (different PIDs with same exe_name and u_id=1) MUST stay separate
        let mut ahk_list = Vec::new();
        let resolve_ahk = |_: isize| ("autohotkey64.exe".to_string(), r"C:\AHK\AutoHotkey64.exe".to_string());
        for pid in [5001u32, 5002u32] {
            assert!(apply_notify_icon_state_transition(
                &mut ahk_list,
                NotifyIconWireInput {
                    dw_message: NIM_ADD,
                    owner_hwnd: pid as isize,
                    owner_pid: pid,
                    u_id: 1,
                    u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
                    u_callback_message: 0x0404,
                    raw_guid: String::new(),
                    tip: "script.ahk".to_string(),
                    hidden_update: None,
                    u_timeout_or_version: 0,
                    raw_hicon: 0,
                    copied_icon: 0,
                    copied_owner: None,
                    extracted_pixels: px_wp.clone(),
                    attention: Default::default(),
                },
                true,
                resolve_ahk,
            ));
        }
        assert_eq!(ahk_list.len(), 2);

        // Single PID with distinct sensor icons (different u_ids, different tooltips/pixels) MUST stay separate
        let mut fan_list = Vec::new();
        let resolve_fan = |_: isize| ("fancontrol.exe".to_string(), r"D:\FanControl\FanControl.exe".to_string());
        let px_cpu = Some((2, 2, Arc::new(vec![10u8, 20, 30, 40])));
        let px_gpu = Some((2, 2, Arc::new(vec![50u8, 60, 70, 80])));
        for (uid, tip, px) in [(1u32, "CPU 50C", px_cpu), (2u32, "GPU 45C", px_gpu)] {
            assert!(apply_notify_icon_state_transition(
                &mut fan_list,
                NotifyIconWireInput {
                    dw_message: NIM_ADD,
                    owner_hwnd: 60010,
                    owner_pid: 6001,
                    u_id: uid,
                    u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
                    u_callback_message: 0x8001,
                    raw_guid: String::new(),
                    tip: tip.to_string(),
                    hidden_update: None,
                    u_timeout_or_version: 0,
                    raw_hicon: 0,
                    copied_icon: 0,
                    copied_owner: None,
                    extracted_pixels: px,
                    attention: Default::default(),
                },
                true,
                resolve_fan,
            ));
        }
        assert_eq!(fan_list.len(), 2);
    }

    #[test]
    fn batten_self_tray_survives_add_setversion_and_modify() {
        let mut list = Vec::new();
        let resolve_batten = |_: isize| ("batten.exe".to_string(), r"E:\Batten\batten.exe".to_string());
        let px = Some((2, 2, Arc::new(vec![1u8, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255])));
        const SELF_TRAY_CB: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 28;
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_ADD,
                owner_hwnd: 90001,
                owner_pid: 4242,
                u_id: 1,
                u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON | NIF_SHOWTIP,
                u_callback_message: SELF_TRAY_CB,
                raw_guid: String::new(),
                tip: "Batten — 已接管".to_string(),
                hidden_update: None,
                u_timeout_or_version: 0,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: px.clone(),
                attention: Default::default(),
            },
            true,
            resolve_batten,
        ));
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_SETVERSION,
                owner_hwnd: 90001,
                owner_pid: 4242,
                u_id: 1,
                u_flags: 0,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: String::new(),
                hidden_update: None,
                u_timeout_or_version: 4,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
                attention: Default::default(),
            },
            true,
            resolve_batten,
        ));
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_MODIFY,
                owner_hwnd: 90001,
                owner_pid: 4242,
                u_id: 1,
                u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON | NIF_SHOWTIP,
                u_callback_message: SELF_TRAY_CB,
                raw_guid: String::new(),
                tip: "Batten — Active".to_string(),
                hidden_update: None,
                u_timeout_or_version: 0,
                raw_hicon: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: px,
                attention: Default::default(),
            },
            true,
            resolve_batten,
        ));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].owner_pid, 4242);
        assert_eq!(list[0].version, 4);
        assert_eq!(list[0].tooltip, "Batten — Active");
        assert!(!list[0].hidden);
    }

    #[test]
    fn missing_harvest_exes_includes_running_overflow_apps_and_skips_captured_or_stopped() {
        let mut reg = NativeTrayRegistryState::default();
        reg.records.push(NativeTrayRecord {
            exe_path_lower: r"d:\programs\doubao\doubao.exe".to_string(),
            exe_name_lower: "doubao.exe".to_string(),
            is_promoted: None,
            ..Default::default()
        });
        reg.records.push(NativeTrayRecord {
            exe_path_lower: r"c:\tools\ditto\ditto.exe".to_string(),
            exe_name_lower: "ditto.exe".to_string(),
            is_promoted: None,
            ..Default::default()
        });
        reg.records.push(NativeTrayRecord {
            exe_path_lower: r"c:\tools\stopped\stopped.exe".to_string(),
            exe_name_lower: "stopped.exe".to_string(),
            is_promoted: None,
            ..Default::default()
        });
        reg.records.push(NativeTrayRecord {
            exe_path_lower: r"c:\windows\system32\sndvolsso.dll".to_string(),
            exe_name_lower: "sndvolsso.dll".to_string(),
            is_promoted: None,
            ..Default::default()
        });

        let mut promoted = NativePromotedMatch::default();
        promoted.exes.insert("qq.exe".to_string());
        promoted.exes.insert("memreduct.exe".to_string());

        let running: HashSet<String> = [
            "qq.exe",
            "doubao.exe",
            "ditto.exe",
            "sndvolsso.dll",
            "batten.exe",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let captured: HashSet<String> = ["qq.exe".to_string()].into_iter().collect();

        let missing = compute_missing_harvest_exes(
            &reg,
            &promoted,
            &running,
            &captured,
            "batten.exe",
        );
        assert!(missing.contains("doubao.exe"));
        assert!(missing.contains("ditto.exe"));
        assert!(missing.contains("explorer.exe"));
        assert!(!missing.contains("qq.exe"));
        assert!(!missing.contains("memreduct.exe"));
        assert!(!missing.contains("stopped.exe"));
        assert!(!missing.contains("sndvolsso.dll"));
        assert!(!missing.contains("batten.exe"));
    }

    #[test]
    fn harvest_retry_schedule_escalates_and_caps_at_three_attempts() {
        assert_eq!(harvest_retry_delay_secs(0), Some(4));
        assert_eq!(harvest_retry_delay_secs(1), Some(5));
        assert_eq!(harvest_retry_delay_secs(2), Some(6));
        assert_eq!(harvest_retry_delay_secs(3), None);
    }

    #[test]
    fn harvest_retry_decision_finishes_when_complete_and_backs_off_when_blocked() {
        assert_eq!(
            decide_harvest_retry_action(true, true, false, false),
            HarvestRetryDecision::FinishComplete
        );
        assert_eq!(
            decide_harvest_retry_action(true, true, true, true),
            HarvestRetryDecision::FinishComplete
        );
        assert_eq!(
            decide_harvest_retry_action(false, true, false, true),
            HarvestRetryDecision::ProceedBroadcast
        );
        assert_eq!(
            decide_harvest_retry_action(true, false, true, false),
            HarvestRetryDecision::DeferBackoff
        );
        assert_eq!(
            decide_harvest_retry_action(true, false, false, false),
            HarvestRetryDecision::ConsumeBackoff
        );
        assert_eq!(
            decide_harvest_retry_action(true, false, false, true),
            HarvestRetryDecision::ProceedBroadcast
        );

        let t0 = Instant::now();
        let retries = AtomicU32::new(0);
        let last_at = Mutex::new(None);
        assert!(!apply_harvest_retry_decision(
            &retries,
            &last_at,
            HarvestRetryDecision::DeferBackoff,
            t0,
        ));
        assert_eq!(retries.load(Ordering::SeqCst), 0);
        assert_eq!(*last_at.lock().unwrap(), Some(t0));

        let t1 = t0 + Duration::from_secs(4);
        assert!(!apply_harvest_retry_decision(
            &retries,
            &last_at,
            HarvestRetryDecision::ConsumeBackoff,
            t1,
        ));
        assert_eq!(retries.load(Ordering::SeqCst), 1);
        assert_eq!(*last_at.lock().unwrap(), Some(t1));

        assert!(apply_harvest_retry_decision(
            &retries,
            &last_at,
            HarvestRetryDecision::ProceedBroadcast,
            t1,
        ));
        assert_eq!(retries.load(Ordering::SeqCst), 2);
        assert!(apply_harvest_retry_decision(
            &retries,
            &last_at,
            HarvestRetryDecision::ProceedBroadcast,
            t1,
        ));
        assert_eq!(retries.load(Ordering::SeqCst), 3);
        assert!(!apply_harvest_retry_decision(
            &retries,
            &last_at,
            HarvestRetryDecision::ProceedBroadcast,
            t1,
        ));
        assert_eq!(retries.load(Ordering::SeqCst), 3);

        let complete_retries = AtomicU32::new(0);
        let complete_last_at = Mutex::new(Some(t0));
        assert_eq!(
            apply_harvest_retry_decision(
                &complete_retries,
                &complete_last_at,
                HarvestRetryDecision::FinishComplete,
                t1,
            ),
            false
        );
        assert_eq!(complete_retries.load(Ordering::SeqCst), MAX_HARVEST_RETRIES);
        assert_eq!(harvest_retry_delay_secs(complete_retries.load(Ordering::SeqCst)), None);
    }

    #[test]
    fn tray_popup_candidate_rejects_qt_app_windows_and_accepts_real_popups() {
        let work = Some(RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2064,
        });

        // Maximized AyuGram / Qt5 main window (WS_POPUP + WS_CAPTION + WS_THICKFRAME + WS_MAXIMIZE, no WS_EX_APPWINDOW)
        let ayu_max_rc = RECT {
            left: -13,
            top: -13,
            right: 3853,
            bottom: 2077,
        };
        assert!(!is_tray_popup_window_style_and_bounds(
            0x97CF_0000,
            0x0000_0100,
            true,
            ayu_max_rc,
            work,
            "Qt51519QWindowIcon",
            true,
        ));
        assert!(!is_tray_popup_window_style_and_bounds(
            0x97CF_0000,
            0x0000_0100,
            true,
            ayu_max_rc,
            work,
            "Qt51519QWindowIcon",
            false,
        ));

        // Unmaximized AyuGram / Qt5 main window (framed WS_POPUP without WS_EX_APPWINDOW)
        assert!(!is_tray_popup_window_style_and_bounds(
            0x96CF_0000,
            0x0000_0100,
            false,
            RECT {
                left: 200,
                top: 100,
                right: 1400,
                bottom: 1000,
            },
            work,
            "Qt51519QWindowIcon",
            true,
        ));

        // Pure borderless WS_POPUP covering >=75% of work area or maximized
        assert!(!is_tray_popup_window_style_and_bounds(
            WS_POPUP.0,
            0,
            false,
            RECT {
                left: 0,
                top: 0,
                right: 3200,
                bottom: 1800,
            },
            work,
            "BorderlessApp",
            true,
        ));
        assert!(!is_tray_popup_window_style_and_bounds(
            WS_POPUP.0,
            0,
            true,
            RECT {
                left: 100,
                top: 100,
                right: 500,
                bottom: 400,
            },
            work,
            "BorderlessApp",
            true,
        ));

        // Real Qt tray context menu
        assert!(is_tray_popup_window_style_and_bounds(
            WS_POPUP.0 | windows::Win32::UI::WindowsAndMessaging::WS_CLIPSIBLINGS.0 | WS_CLIPCHILDREN.0,
            WS_EX_TOOLWINDOW.0,
            false,
            RECT {
                left: 3400,
                top: 1680,
                right: 3660,
                bottom: 2020,
            },
            work,
            "Qt51519QWindowPopupDropShadowSaveBits",
            true,
        ));

        // Custom tray flyout & test STATIC popup
        assert!(is_tray_popup_window_style_and_bounds(
            WS_POPUP.0,
            0,
            false,
            RECT {
                left: 3200,
                top: 1400,
                right: 3620,
                bottom: 2000,
            },
            work,
            "CustomTrayFlyout",
            true,
        ));
        assert!(is_tray_popup_window_style_and_bounds(
            WS_POPUP.0,
            0,
            false,
            RECT {
                left: 25,
                top: 25,
                right: 225,
                bottom: 145,
            },
            work,
            "STATIC",
            true,
        ));

        // tooltips_class32 excluded only when exclude_tooltips is true
        let tip_rc = RECT {
            left: 3200,
            top: 1980,
            right: 3380,
            bottom: 2020,
        };
        assert!(!is_tray_popup_window_style_and_bounds(
            WS_POPUP.0,
            WS_EX_TOOLWINDOW.0,
            false,
            tip_rc,
            work,
            "tooltips_class32",
            true,
        ));
        assert!(is_tray_popup_window_style_and_bounds(
            WS_POPUP.0,
            WS_EX_TOOLWINDOW.0,
            false,
            tip_rc,
            work,
            "tooltips_class32",
            false,
        ));
    }

    #[test]
    fn explorer_forward_backoff_window_blocks_during_grace_and_recovers_after_expiry() {
        let base = EXPLORER_FWD_BACKOFF_UNTIL_MS.load(Ordering::Acquire);
        let t0 = base.saturating_add(100);
        assert!(explorer_forward_allowed_at(t0));
        extend_explorer_forward_backoff_at(t0, 1200);
        assert!(!explorer_forward_allowed_at(t0));
        assert!(!explorer_forward_allowed_at(t0 + 1199));
        assert!(explorer_forward_allowed_at(t0 + 1200));
    }

    #[test]
    fn taskband_prop_selection_and_window_prop_roundtrip_work() {
        assert_eq!(choose_taskband_prop_hwnd(Some(0x1234), 0x5678), Some(0x1234));
        assert_eq!(choose_taskband_prop_hwnd(Some(0), 0x5678), Some(0x5678));
        assert_eq!(choose_taskband_prop_hwnd(None, 0x5678), Some(0x5678));
        assert_eq!(choose_taskband_prop_hwnd(None, 0), None);

        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls = to_wide("STATIC");
            let hwnd = CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                windows::Win32::UI::WindowsAndMessaging::HWND_MESSAGE,
                None,
                hinst,
                None,
            )
            .expect("create temporary message window");
            let prop_name = to_wide(TASKBAND_HWND_PROP);
            let prop_ptr = PCWSTR(prop_name.as_ptr());
            let target = HANDLE(0x1035Ausize as *mut _);
            assert!(SetPropW(hwnd, prop_ptr, target).is_ok());
            assert_eq!(GetPropW(hwnd, prop_ptr), target);
            let removed = RemovePropW(hwnd, prop_ptr).expect("remove prop");
            assert_eq!(removed, target);
            assert!(GetPropW(hwnd, prop_ptr).0.is_null());
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn user_notification_state_result_maps_valid_states_and_falls_back_to_busy() {
        assert_eq!(resolve_user_notification_state_result(Some(5)), 5);
        assert_eq!(resolve_user_notification_state_result(Some(3)), 3);
        assert_eq!(resolve_user_notification_state_result(Some(1)), 1);
        assert_eq!(resolve_user_notification_state_result(None), QUNS_BUSY.0 as isize);
        assert_eq!(resolve_user_notification_state_result(Some(0)), QUNS_BUSY.0 as isize);
        if usize::BITS > 32 {
            assert_eq!(
                resolve_user_notification_state_result(Some((u32::MAX as usize) + 1)),
                QUNS_BUSY.0 as isize
            );
        }
    }

    #[test]
    fn quns_forward_backoff_is_independent_of_display_transition_grace() {
        let local_quns_slot = AtomicU64::new(0);
        assert!(deadline_allows_at(&local_quns_slot, 100));

        // Extending the display-transition grace backoff for WM_COPYDATA must not block QUNS queries.
        let fwd_base = EXPLORER_FWD_BACKOFF_UNTIL_MS.load(Ordering::Acquire);
        let t0 = fwd_base.saturating_add(100);
        extend_explorer_forward_backoff_at(t0, 1200);
        assert!(!explorer_forward_allowed_at(t0));
        assert!(deadline_allows_at(&local_quns_slot, t0));
        let quns_now = EXPLORER_QUNS_BACKOFF_UNTIL_MS.load(Ordering::Acquire);
        assert!(quns_forward_allowed_at(quns_now));

        extend_atomic_deadline(&local_quns_slot, t0, 1500);
        assert!(!deadline_allows_at(&local_quns_slot, t0));
        assert!(!deadline_allows_at(&local_quns_slot, t0 + 1499));
        assert!(deadline_allows_at(&local_quns_slot, t0 + 1500));
    }

    #[test]
    fn proxy_uipi_filters_allow_copydata_and_quns_and_forward_quns_safely() {
        use windows::Win32::UI::WindowsAndMessaging::{
            UnregisterClassW, CHANGEFILTERSTRUCT, HWND_MESSAGE, MSGFLTINFO_ALREADYALLOWED_FORWND,
        };

        struct MockState {
            calls: u32,
            nested_result: Option<Option<usize>>,
            bad_params: bool,
            backoff_slot: AtomicU64,
        }

        unsafe extern "system" fn mock_explorer_wndproc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_TRAY_QUERY_USER_NOTIFICATION_STATE {
                let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MockState;
                if let Some(st) = state.as_mut() {
                    if wparam.0 != 0 || lparam.0 != 0 {
                        st.bad_params = true;
                    }
                    st.calls += 1;
                    if st.calls == 1 {
                        return LRESULT(5);
                    }
                    let nested = forward_user_notification_state_to_explorer_with_backoff(
                        hwnd,
                        120,
                        1500,
                        &st.backoff_slot,
                    );
                    st.nested_result = Some(nested);
                    return LRESULT(resolve_user_notification_state_result(nested));
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let static_cls = to_wide("STATIC");
            let filter_hwnd = CreateWindowExW(
                Default::default(),
                PCWSTR(static_cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                hinst,
                None,
            )
            .expect("create temporary filter test window");
            let filter_guard = HwndGuard::new(filter_hwnd);

            configure_proxy_uipi_filters(filter_hwnd);
            for &msg in &PROXY_UIPI_ALLOWED_MESSAGES {
                let mut cfs = CHANGEFILTERSTRUCT {
                    cbSize: std::mem::size_of::<CHANGEFILTERSTRUCT>() as u32,
                    ExtStatus: Default::default(),
                };
                assert!(ChangeWindowMessageFilterEx(filter_hwnd, msg, MSGFLT_ALLOW, Some(&mut cfs)).is_ok());
                assert_eq!(
                    cfs.ExtStatus, MSGFLTINFO_ALREADYALLOWED_FORWND,
                    "expected message 0x{msg:X} to be allowed for proxy hwnd"
                );
            }
            drop(filter_guard);

            let cls_name = to_wide(&format!("BattenQunsMockExplorer-{}", std::process::id()));
            let wc = WNDCLASSW {
                lpfnWndProc: Some(mock_explorer_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_name.as_ptr()),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&wc), 0);

            let mock_hwnd = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_name.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                hinst,
                None,
            )
            .expect("create mock explorer message window");

            let mut state = MockState {
                calls: 0,
                nested_result: None,
                bad_params: false,
                backoff_slot: AtomicU64::new(0),
            };
            SetWindowLongPtrW(mock_hwnd, GWLP_USERDATA, (&mut state as *mut MockState) as isize);

            // First call forwards fixed (0, 0) and receives QUNS_ACCEPTS_NOTIFICATIONS (5).
            let first = forward_user_notification_state_to_explorer_with_backoff(
                mock_hwnd,
                120,
                1500,
                &state.backoff_slot,
            );
            assert_eq!(first, Some(5));
            assert_eq!(resolve_user_notification_state_result(first), 5);
            assert!(!state.bad_params);

            // Second call triggers re-entrant loopback inside WndProc; guard must return None -> QUNS_BUSY.
            let second = forward_user_notification_state_to_explorer_with_backoff(
                mock_hwnd,
                120,
                1500,
                &state.backoff_slot,
            );
            assert_eq!(state.calls, 2);
            assert_eq!(state.nested_result, Some(None));
            assert_eq!(second, Some(QUNS_BUSY.0 as usize));
            assert_eq!(resolve_user_notification_state_result(second), QUNS_BUSY.0 as isize);

            let destroyed = mock_hwnd;
            let _ = DestroyWindow(mock_hwnd);
            let _ = UnregisterClassW(PCWSTR(cls_name.as_ptr()), hinst);

            // Destroyed / invalid HWND falls back to None -> QUNS_BUSY.
            let invalid = forward_user_notification_state_to_explorer_with_backoff(
                destroyed,
                120,
                1500,
                &state.backoff_slot,
            );
            assert_eq!(invalid, None);
            assert_eq!(resolve_user_notification_state_result(invalid), QUNS_BUSY.0 as isize);
        }
    }

    #[test]
    fn overflow_reposition_swp_flags_preserves_z_order_when_already_visible_without_activate() {
        assert_eq!(
            overflow_reposition_swp_flags(false, true),
            SWP_SHOWWINDOW
        );
        assert_eq!(
            overflow_reposition_swp_flags(true, true),
            SWP_SHOWWINDOW
        );
        assert_eq!(
            overflow_reposition_swp_flags(false, false),
            SWP_SHOWWINDOW | SWP_NOACTIVATE
        );
        assert_eq!(
            overflow_reposition_swp_flags(true, false),
            SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER
        );
    }

    #[test]
    fn tooltip_z_order_check_detects_visible_layer_above_and_clears_after_retop() {
        struct TempHwndGuard(HWND);
        impl Drop for TempHwndGuard {
            fn drop(&mut self) {
                if !self.0.0.is_null() {
                    unsafe {
                        let _ = DestroyWindow(self.0);
                    }
                }
            }
        }

        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls = to_wide("STATIC");
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
            let anchor = TempHwndGuard(
                CreateWindowExW(
                    ex,
                    PCWSTR(cls.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    -32000,
                    -32000,
                    1,
                    1,
                    None,
                    None,
                    hinst,
                    None,
                )
                .expect("create offscreen anchor test window"),
            );
            let tooltip = TempHwndGuard(
                CreateWindowExW(
                    ex,
                    PCWSTR(cls.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    -32000,
                    -32000,
                    1,
                    1,
                    None,
                    None,
                    hinst,
                    None,
                )
                .expect("create offscreen tooltip test window"),
            );

            let swp_flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER;
            let _ = SetWindowPos(tooltip.0, HWND_TOPMOST, 0, 0, 0, 0, swp_flags);
            let _ = SetWindowPos(anchor.0, HWND_TOPMOST, 0, 0, 0, 0, swp_flags);

            assert!(hwnd_is_behind_any_visible(tooltip.0, &|h| h == anchor.0));

            let _ = SetWindowPos(tooltip.0, HWND_TOPMOST, 0, 0, 0, 0, swp_flags);

            assert!(!hwnd_is_behind_any_visible(tooltip.0, &|h| h == anchor.0));
        }
    }
