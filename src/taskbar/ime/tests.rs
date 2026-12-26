use super::*;


    #[test]
    fn ime_watcher_done_wait_returns_immediately_after_completion() {
        let state = Arc::new(ImeWatcherRunState::new());
        drop(WatcherDoneGuard(Arc::clone(&state)));
        let started = std::time::Instant::now();
        assert!(state.wait_done_timeout(IME_WATCHER_STOP_TIMEOUT));
        assert!(started.elapsed() < Duration::from_millis(50));
    }

    #[test]
    fn ime_watcher_done_wait_times_out_without_resetting_the_old_stop_flag() {
        let old = ImeWatcherRunState::new();
        old.request_stop();
        let timeout = Duration::from_millis(40);
        let started = std::time::Instant::now();
        assert!(!old.wait_done_timeout(timeout));
        let elapsed = started.elapsed();
        assert!(elapsed >= timeout && elapsed < IME_WATCHER_STOP_TIMEOUT);
        assert!(!ImeWatcherRunState::new().is_stopped());
        assert!(old.is_stopped());
    }

    #[test]
    fn format_tip_profile_string_and_language_helpers_work() {
        let tip = ImeProfileInfo {
            description: "青简".to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
            lang_id: 0x0804,
            clsid: GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB),
            guid_profile: GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3),
            hkl: 0,
            is_active: true,
            enabled: true,
            is_default: false,
        };
        assert_eq!(
            format_tip_profile_string(&tip).as_deref(),
            Some("0804:{4FDCA82D-E923-49BF-9E75-BB906B93B8BB}{8119F8E0-CF81-423B-9189-C0D7374324B3}")
        );
        assert_eq!(ime_lang_badge(0x0804), "中");
        assert_eq!(ime_lang_badge(0x0409), "EN");
        assert_eq!(ime_lang_label(0x0804, true), "简体中文");
        assert_eq!(ime_lang_label(0x0409, false), "English (US)");

        let kbd = ImeProfileInfo {
            description: "US".to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
            lang_id: 0x0409,
            clsid: GUID::zeroed(),
            guid_profile: GUID::zeroed(),
            hkl: 0x0409_0409,
            is_active: false,
            enabled: true,
            is_default: false,
        };
        assert_eq!(
            format_tip_profile_string(&kbd).as_deref(),
            Some("0409:00000409")
        );
        assert_eq!(hkl_to_klid(0x0409_0409, 0x0409), "00000409");
        assert_eq!(hkl_to_klid(0x0409_0804, 0x0804), "00000409");
        assert_eq!(hkl_to_klid(0x0804_0804, 0x0804), "00000804");
        let zh_us_kbd = ImeProfileInfo {
            hkl: 0x0409_0804,
            lang_id: 0x0804,
            ..kbd.clone()
        };
        assert_eq!(
            format_tip_profile_string(&zh_us_kbd).as_deref(),
            Some("0804:00000409")
        );
    }

    #[test]
    fn sort_and_dedup_ime_profiles_merges_flags_and_orders_enabled_by_rank() {
        let c1 = GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB);
        let p1 = GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3);
        let c2 = GUID::from_u128(0x9D2B2E2B_3C93_4D2F_9D35_6EEB85F0D2B0);
        let p2 = GUID::from_u128(0x2B4D4B3A_4D4F_4C0A_8E66_7F771A2B9C10);
        let c3 = GUID::from_u128(0xE3062E9A_D834_4637_8958_ED8CFA427D01);
        let p3 = GUID::from_u128(0x4D59B1B4_D503_44AE_9259_BAD9BB2778AB);

        let out = sort_and_dedup_ime_profiles(vec![
            (
                ImeProfileInfo {
                    description: "水杉".to_string(),
                    icon_file: String::new(),
                    icon_index: 0,
                    dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                    lang_id: 0x0804,
                    clsid: c3,
                    guid_profile: p3,
                    hkl: 0,
                    is_active: false,
                    enabled: false,
                    is_default: false,
                },
                None,
            ),
            (
                ImeProfileInfo {
                    description: "豆包".to_string(),
                    icon_file: "db.ico".to_string(),
                    icon_index: 0,
                    dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                    lang_id: 0x0804,
                    clsid: c2,
                    guid_profile: p2,
                    hkl: 0,
                    is_active: false,
                    enabled: true,
                    is_default: false,
                },
                Some(2),
            ),
            (
                ImeProfileInfo {
                    description: "青简".to_string(),
                    icon_file: String::new(),
                    icon_index: 0,
                    dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                    lang_id: 0x0804,
                    clsid: c1,
                    guid_profile: p1,
                    hkl: 0,
                    is_active: false,
                    enabled: false,
                    is_default: false,
                },
                None,
            ),
            (
                ImeProfileInfo {
                    description: "青简".to_string(),
                    icon_file: "qj.ico".to_string(),
                    icon_index: 0,
                    dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                    lang_id: 0x0804,
                    clsid: c1,
                    guid_profile: p1,
                    hkl: 0,
                    is_active: true,
                    enabled: true,
                    is_default: true,
                },
                Some(1),
            ),
        ]);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].description, "青简");
        assert!(out[0].enabled && out[0].is_active);
        assert_eq!(out[0].icon_file, "qj.ico");
        assert_eq!(out[1].description, "豆包");
        assert_eq!(out[2].description, "水杉");
        assert!(!out[2].enabled);
    }

    #[test]
    fn filter_ime_profiles_restricts_disabled_to_user_languages() {
        let mut allowed = HashSet::new();
        allowed.insert(0x0804);

        assert!(!should_include_ime_profile(0, false, &allowed));
        assert!(!should_include_ime_profile(0, true, &allowed));
        assert!(!should_include_ime_profile(0x045E, false, &allowed));
        assert!(!should_include_ime_profile(0x0439, false, &allowed));
        assert!(!should_include_ime_profile(0x0404, false, &allowed));

        assert!(should_include_ime_profile(0x0804, false, &allowed));
        assert!(should_include_ime_profile(0x0409, true, &allowed));
    }

    #[test]
    fn ime_mode_button_visibility_hides_pure_keyboards_and_shows_imes() {
        // Pure keyboard layouts (English US 0x0409 or Chinese US Keyboard 0x0804) never force a left mode icon.
        assert!(!should_show_ime_mode_button(false, false, 0x0409, TsfModeProbe::Unavailable));
        assert!(!should_show_ime_mode_button(false, false, 0x0409, TsfModeProbe::Absent));
        assert!(!should_show_ime_mode_button(false, false, 0x0804, TsfModeProbe::Unavailable));

        // CJK TSF IMEs (e.g. QingJian / Doubao / MS Pinyin) keep the mode button when Present or when TSF probe is Unavailable.
        assert!(should_show_ime_mode_button(true, true, 0x0804, TsfModeProbe::Present));
        assert!(should_show_ime_mode_button(true, true, 0x0804, TsfModeProbe::Unavailable));
        assert!(should_show_ime_mode_button(true, true, 0x0411, TsfModeProbe::Unavailable));
        assert!(should_show_ime_mode_button(true, true, 0x0412, TsfModeProbe::Unavailable));

        // Non-CJK TIP without GUID_LBI_INPUTMODE hides left mode button; explicit Present shows it.
        assert!(!should_show_ime_mode_button(true, false, 0x0409, TsfModeProbe::Absent));
        assert!(!should_show_ime_mode_button(true, false, 0x0409, TsfModeProbe::Unavailable));
        assert!(should_show_ime_mode_button(true, false, 0x0409, TsfModeProbe::Present));

        assert_eq!(ime_lang_short_code(0x0409), "EN");
        assert_eq!(ime_lang_short_code(0x0804), "ZH");
        assert_eq!(ime_lang_short_code(0x0411), "JP");
        assert_eq!(ime_lang_short_code(0x0412), "KO");
        assert_eq!(fallback_mode_label(0x0804, true), "中");
        assert_eq!(fallback_mode_label(0x0804, false), "英");
        assert_eq!(fallback_mode_label(0x0411, true), "あ");
        assert_eq!(fallback_mode_label(0x0412, true), "한");
    }

    #[test]
    fn ime_profile_order_stays_fixed_across_active_switches_and_supports_reordering() {
        let c_qj = GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB);
        let p_qj = GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3);
        let c_db = GUID::from_u128(0x9D2B2E2B_3C93_4D2F_9D35_6EEB85F0D2B0);
        let p_db = GUID::from_u128(0x2B4D4B3A_4D4F_4C0A_8E66_7F771A2B9C10);

        let mk_items = |active_idx: usize| {
            vec![
                (
                    ImeProfileInfo {
                        description: "青简".to_string(),
                        icon_file: String::new(),
                        icon_index: 0,
                        dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                        lang_id: 0x0804,
                        clsid: c_qj,
                        guid_profile: p_qj,
                        hkl: 0,
                        is_active: active_idx == 0,
                        enabled: true,
                        is_default: false,
                    },
                    Some(1u32),
                ),
                (
                    ImeProfileInfo {
                        description: "豆包".to_string(),
                        icon_file: String::new(),
                        icon_index: 0,
                        dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                        lang_id: 0x0804,
                        clsid: c_db,
                        guid_profile: p_db,
                        hkl: 0,
                        is_active: active_idx == 1,
                        enabled: true,
                        is_default: false,
                    },
                    Some(2u32),
                ),
                (
                    ImeProfileInfo {
                        description: "English (US Keyboard)".to_string(),
                        icon_file: String::new(),
                        icon_index: 0,
                        dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                        lang_id: 0x0409,
                        clsid: GUID::zeroed(),
                        guid_profile: GUID::zeroed(),
                        hkl: 0x0409_0409,
                        is_active: active_idx == 2,
                        enabled: true,
                        is_default: false,
                    },
                    Some((1u32 << 16) | 1u32),
                ),
                (
                    ImeProfileInfo {
                        description: "微软拼音".to_string(),
                        icon_file: String::new(),
                        icon_index: 0,
                        dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                        lang_id: 0x0804,
                        clsid: GUID::from_u128(0x81D4E9C9_1D3B_41BC_9E6C_4B40BF79E35E),
                        guid_profile: GUID::from_u128(0xFA550B04_5AD7_411F_A5AC_CA038EC515D7),
                        hkl: 0,
                        is_active: false,
                        enabled: false,
                        is_default: false,
                    },
                    None,
                ),
            ]
        };

        let o0 = sort_and_dedup_ime_profiles(mk_items(0));
        let o1 = sort_and_dedup_ime_profiles(mk_items(1));
        let o2 = sort_and_dedup_ime_profiles(mk_items(2));
        let keys0: Vec<String> = o0.iter().map(ime_profile_order_key).collect();
        let keys1: Vec<String> = o1.iter().map(ime_profile_order_key).collect();
        let keys2: Vec<String> = o2.iter().map(ime_profile_order_key).collect();
        assert_eq!(keys0, keys1);
        assert_eq!(keys1, keys2);
        assert_eq!(o0[0].description, "青简");
        assert_eq!(o0[1].description, "豆包");
        assert_eq!(o0[2].description, "English (US Keyboard)");
        assert_eq!(o0[3].description, "微软拼音");

        // Move English (US Keyboard) up from index 2 -> 1
        assert!(move_ime_profile_in_order(&o0, &[], 0, -1).is_none());
        assert!(move_ime_profile_in_order(&o0, &[], 2, 1).is_none());
        assert!(move_ime_profile_in_order(&o0, &[], 3, -1).is_none());
        let saved_extra = vec!["kbd:0809:00000809".to_string()];
        let custom = move_ime_profile_in_order(&o0, &saved_extra, 2, -1).unwrap();
        assert!(custom.contains(&"kbd:0809:00000809".to_string()));

        let mut reordered = o2.clone();
        apply_custom_ime_order(&mut reordered, &custom);
        assert_eq!(reordered[0].description, "青简");
        assert_eq!(reordered[1].description, "English (US Keyboard)");
        assert_eq!(reordered[2].description, "豆包");
        assert_eq!(reordered[3].description, "微软拼音");
        assert!(!reordered[3].enabled);

        // Drag-reorder directly from index 2 -> 0 and 0 -> 2
        let drag_up = reorder_ime_profile_in_order(&reordered, &saved_extra, 2, 0).unwrap();
        assert!(drag_up.contains(&"kbd:0809:00000809".to_string()));
        let mut dragged = reordered.clone();
        apply_custom_ime_order(&mut dragged, &drag_up);
        assert_eq!(dragged[0].description, "豆包");
        assert_eq!(dragged[1].description, "青简");
        assert_eq!(dragged[2].description, "English (US Keyboard)");
        assert_eq!(dragged[3].description, "微软拼音");

        let drag_dn = reorder_ime_profile_in_order(&dragged, &drag_up, 0, 2).unwrap();
        apply_custom_ime_order(&mut dragged, &drag_dn);
        assert_eq!(dragged[0].description, "青简");
        assert_eq!(dragged[1].description, "English (US Keyboard)");
        assert_eq!(dragged[2].description, "豆包");
        assert!(reorder_ime_profile_in_order(&dragged, &drag_dn, 1, 1).is_none());
        assert!(reorder_ime_profile_in_order(&dragged, &drag_dn, 0, 3).is_none());
    }

    #[test]
    fn tsf_right_click_prefers_onclick_for_buttons_and_init_menu_for_pure_menus() {
        const TF_LBI_STYLE_SHOWNINTRAY: u32 = 0x0002;
        // Doubao uses TF_LBI_STYLE_BTN_MENU | TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_SHOWNINTRAY (0x30002)
        // on GUID_LBI_INPUTMODE to show its custom Acrylic icon menu in OnClick(TF_LBI_CLK_RIGHT).
        assert!(should_try_tsf_right_onclick_first(
            TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_BTN_MENU | TF_LBI_STYLE_SHOWNINTRAY,
            true
        ));
        assert!(should_try_tsf_right_onclick_first(TF_LBI_STYLE_BTN_BUTTON, true));
        // Pure dropdown menu items (even GUID_LBI_INPUTMODE) go straight to InitMenu first
        // so a no-op OnClick returning S_OK cannot swallow their context menu.
        assert!(!should_try_tsf_right_onclick_first(TF_LBI_STYLE_BTN_MENU, true));
        assert!(!should_try_tsf_right_onclick_first(TF_LBI_STYLE_BTN_MENU, false));
    }

    #[test]
    fn default_ime_override_normalization_and_matching_work() {
        assert_eq!(
            normalize_tip_profile_string(" 0x0409:0x00000409 ").as_deref(),
            Some("0409:00000409")
        );
        assert_eq!(
            normalize_tip_profile_string(
                "0804:{4fdca82d-e923-49bf-9e75-bb906b93b8bb}{8119f8e0-cf81-423b-9189-c0d7374324b3}"
            )
            .as_deref(),
            Some("0804:{4FDCA82D-E923-49BF-9E75-BB906B93B8BB}{8119F8E0-CF81-423B-9189-C0D7374324B3}")
        );
        assert!(normalize_tip_profile_string("invalid").is_none());

        let qj = ImeProfileInfo {
            description: "青简".to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
            lang_id: 0x0804,
            clsid: GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB),
            guid_profile: GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3),
            hkl: 0,
            is_active: false,
            enabled: true,
            is_default: false,
        };
        assert!(tip_profile_matches_override(
            &qj,
            "0804:{4fdca82d-e923-49bf-9e75-bb906b93b8bb}{8119f8e0-cf81-423b-9189-c0d7374324b3}"
        ));
        assert!(!tip_profile_matches_override(&qj, "0409:00000409"));

        let en_kbd = ImeProfileInfo {
            description: "English (US Keyboard)".to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
            lang_id: 0x0409,
            clsid: GUID::zeroed(),
            guid_profile: GUID::zeroed(),
            hkl: 0x0409_0409,
            is_active: false,
            enabled: true,
            is_default: false,
        };
        assert!(tip_profile_matches_override(&en_kbd, "0x0409:0x00000409"));
        assert!(!tip_profile_matches_override(&en_kbd, "0804:00000409"));
    }

    #[test]
    fn ime_watcher_wait_schedule_avoids_polling_when_hook_active() {
        assert_eq!(compute_ime_watcher_wait_ms(false, 0, false), INFINITE);
        assert_eq!(compute_ime_watcher_wait_ms(false, 1, true), INFINITE);
        assert_eq!(compute_ime_watcher_wait_ms(true, 1, true), 45);
        assert_eq!(compute_ime_watcher_wait_ms(true, 2, true), 120);
        // Zero periodic polling when keyboard hook is active and no follow-up pending
        assert_eq!(compute_ime_watcher_wait_ms(true, 0, true), INFINITE);
        // Gentle fallback poll only when keyboard hook is off
        assert_eq!(compute_ime_watcher_wait_ms(true, 0, false), 1200);
    }

    #[test]
    fn compute_toggled_ime_conversion_mode_keeps_ime_open_and_preserves_flags() {
        // Switching Zh -> En must keep IME open (need_open = false) and only clear IME_CMODE_NATIVE (0x1).
        assert_eq!(compute_toggled_ime_conversion_mode(true, 0x0409), (false, 0x0408));
        // Switching En -> Zh while open sets bit 0x1 without extra reopen.
        assert_eq!(compute_toggled_ime_conversion_mode(true, 0x0408), (false, 0x0409));
        // Switching Closed -> Zh requests open = true and sets bit 0x1.
        assert_eq!(compute_toggled_ime_conversion_mode(false, 0x0000), (true, 0x0001));
    }

    #[test]
    fn ime_watcher_freezes_on_tray_menus_and_chrome_but_allows_text_inputs() {
        assert!(should_freeze_ime_for_foreground(true, true, 320, 400, 0, "BattenTrayOverflow"));
        assert!(should_freeze_ime_for_foreground(true, true, 220, 320, 0, "BattenContextMenu"));
        assert!(!should_freeze_ime_for_foreground(true, true, 400, 40, 0, "BattenSearchEditHost"));
        assert!(!should_freeze_ime_for_foreground(true, true, 720, 640, 0, "BattenStartMenu"));
        assert!(!should_freeze_ime_for_foreground(true, true, 960, 700, 0, "FluentBarSettingsV3"));

        assert!(should_freeze_ime_for_foreground(false, true, 240, 300, 0, "#32768"));
        assert!(should_freeze_ime_for_foreground(false, false, 400, 300, 0, "TrayHostWindow"));
        assert!(should_freeze_ime_for_foreground(false, true, 0, 0, 0, "HiddenHelper"));
        assert!(should_freeze_ime_for_foreground(
            false,
            true,
            240,
            300,
            WS_EX_TOOLWINDOW.0,
            "Popup"
        ));
        assert!(!should_freeze_ime_for_foreground(
            false,
            true,
            1280,
            800,
            WS_EX_APPWINDOW.0,
            "Chrome_WidgetWin_1"
        ));
    }

    #[test]
    fn input_switch_abi_layout_matches_windows_contracts() {
        assert!(!input_switch_uses_sv2_abi(10, 19045));
        assert!(!input_switch_uses_sv2_abi(10, 22000));
        assert!(input_switch_uses_sv2_abi(10, 22621));
        assert!(input_switch_uses_sv2_abi(10, 26200));

        assert_eq!(std::mem::size_of::<InputSwitchProfileDataSv2>(), 0x70);
        assert_eq!(std::mem::size_of::<InputSwitchProfileDataLegacy>(), 0x68);
        assert_eq!(std::mem::size_of::<InputSwitchImeModeData>(), 0x28);
        assert_eq!(std::mem::size_of::<POINT>(), 8);
        assert_eq!(std::mem::offset_of!(POINT, x), 0);
        assert_eq!(std::mem::offset_of!(POINT, y), 4);

        assert_eq!(std::mem::offset_of!(InputSwitchProfileDataSv2, layout_name), 0x20);
        assert_eq!(std::mem::offset_of!(InputSwitchProfileDataSv2, is_ime), 0x2C);
        assert_eq!(
            std::mem::offset_of!(InputSwitchProfileDataSv2, font_size_adjustment),
            0x50
        );
        assert_eq!(
            std::mem::offset_of!(InputSwitchProfileDataSv2, ime_icon_file_name),
            0x60
        );
        assert_eq!(
            std::mem::offset_of!(InputSwitchProfileDataSv2, ime_icon_index),
            0x68
        );
    }

    #[test]
    fn input_switch_snapshot_matches_same_language_tips_accurately() {
        let mut profiles = vec![
            ImeProfileInfo {
                description: "青简".to_string(),
                icon_file: r"C:\ProgramData\Qingjian\qingjian.ico".to_string(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                lang_id: 0x0804,
                clsid: GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB),
                guid_profile: GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3),
                hkl: 0,
                is_active: true,
                enabled: true,
                is_default: true,
            },
            ImeProfileInfo {
                description: "豆包输入法".to_string(),
                icon_file: r"C:\Windows\System32\tsf-oime.dll".to_string(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                lang_id: 0x0804,
                clsid: GUID::from_u128(0x9D2B2E2B_3C93_4D2F_9D35_6EEB85F0D2B0),
                guid_profile: GUID::from_u128(0x2B4D4B3A_4D4F_4C0A_8E66_7F771A2B9C10),
                hkl: 0,
                is_active: false,
                enabled: true,
                is_default: false,
            },
            ImeProfileInfo {
                description: "微软拼音".to_string(),
                icon_file: r"%SystemRoot%\System32\ime\imesc\imsc.ico".to_string(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                lang_id: 0x0804,
                clsid: GUID::from_u128(0x81D4E9C9_1D3B_41BC_9E6C_4B40BF79E35E),
                guid_profile: GUID::from_u128(0xFA550B04_5AD7_411F_A5AC_CA038EC515D7),
                hkl: 0,
                is_active: false,
                enabled: true,
                is_default: false,
            },
            ImeProfileInfo {
                description: "English (US Keyboard)".to_string(),
                icon_file: String::new(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                lang_id: 0x0409,
                clsid: GUID::zeroed(),
                guid_profile: GUID::zeroed(),
                hkl: 0x0409_0409,
                is_active: false,
                enabled: true,
                is_default: false,
            },
        ];

        let doubao_snap = InputSwitchSnapshot {
            hkl: 0,
            lang_id: bcp47_to_lang_id("zh-Hans-CN"),
            short_lang: "中文".to_string(),
            layout_name: "豆包输入法".to_string(),
            is_ime: true,
            bcp47: "zh-Hans-CN".to_string(),
            icon_file: r"C:\Windows\System32\tsf-oime.dll".to_string(),
            icon_index: 99,
        };
        assert!(doubao_snap.is_meaningful());
        assert!(apply_input_switch_active_profile(&mut profiles, &doubao_snap));
        assert!(!profiles[0].is_active);
        assert!(profiles[1].is_active);
        assert!(!profiles[2].is_active);
        assert!(!profiles[3].is_active);

        let qingjian_snap = InputSwitchSnapshot {
            hkl: 0,
            lang_id: bcp47_to_lang_id("zh-Hans-CN"),
            short_lang: "中文".to_string(),
            layout_name: "青简".to_string(),
            is_ime: true,
            bcp47: "zh-Hans-CN".to_string(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(qingjian_snap.is_meaningful());
        assert!(apply_input_switch_active_profile(&mut profiles, &qingjian_snap));
        assert!(profiles[0].is_active);
        assert!(!profiles[1].is_active);

        let mspy_localized_snap = InputSwitchSnapshot {
            hkl: 0,
            lang_id: bcp47_to_lang_id("zh-CN"),
            short_lang: "中文".to_string(),
            layout_name: "Microsoft Pinyin".to_string(),
            is_ime: true,
            bcp47: "zh-CN".to_string(),
            icon_file: format!(
                r"{}\System32\ime\imesc\imsc.ico",
                std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string())
            ),
            icon_index: 0,
        };
        assert!(apply_input_switch_active_profile(
            &mut profiles,
            &mspy_localized_snap
        ));
        assert!(profiles[2].is_active);

        let en_snap = InputSwitchSnapshot {
            hkl: 0x0409_0409,
            lang_id: 0x0409,
            short_lang: "ENG".to_string(),
            layout_name: "US".to_string(),
            is_ime: false,
            bcp47: "en-US".to_string(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(apply_input_switch_active_profile(&mut profiles, &en_snap));
        assert!(profiles[3].is_active);
    }

    #[test]
    fn input_switch_snapshot_ignores_empty_uninitialized_data() {
        let empty = InputSwitchSnapshot {
            hkl: 0x0409_0409,
            lang_id: 0x0409,
            short_lang: String::new(),
            layout_name: String::new(),
            is_ime: false,
            bcp47: String::new(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(!empty.is_meaningful());

        let zero_empty = InputSwitchSnapshot {
            hkl: 0,
            lang_id: 0,
            short_lang: String::new(),
            layout_name: String::new(),
            is_ime: false,
            bcp47: String::new(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(!zero_empty.is_meaningful());

        let tsf_zero_hkl = InputSwitchSnapshot {
            hkl: 0,
            lang_id: 0x0804,
            short_lang: "中文".to_string(),
            layout_name: "青简".to_string(),
            is_ime: true,
            bcp47: "zh-Hans-CN".to_string(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(tsf_zero_hkl.is_meaningful());
    }

    #[test]
    fn bcp47_to_lang_id_and_env_path_expansion_work() {
        assert_eq!(bcp47_to_lang_id("zh-Hans-CN"), 0x0804);
        assert_eq!(bcp47_to_lang_id("en-US"), 0x0409);
        assert_eq!(bcp47_to_lang_id("ja-JP"), 0x0411);
        assert_eq!(bcp47_to_lang_id(""), 0);

        let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        assert_eq!(
            expand_env_vars_in_path(r"%SystemRoot%\System32\imsc.ico"),
            format!(r"{sysroot}\System32\imsc.ico")
        );
        assert_eq!(
            expand_env_vars_in_path(r"C:\ProgramData\Qingjian\qingjian.ico"),
            r"C:\ProgramData\Qingjian\qingjian.ico"
        );
    }

    #[test]
    fn input_switch_mode_glyph_and_tooltip_fallback_infers_native_mode() {
        let en_glyph = InputSwitchModeSnapshot {
            tooltip: String::new(),
            disabled: false,
            hidden: false,
            glyph: "\u{E97E}".to_string(),
            has_icon: false,
            icon: None,
        };
        assert_eq!(infer_native_mode_from_input_switch_mode(&en_glyph), Some(false));

        let full_en_glyph = InputSwitchModeSnapshot {
            glyph: "\u{E97F}".to_string(),
            ..en_glyph.clone()
        };
        assert_eq!(infer_native_mode_from_input_switch_mode(&full_en_glyph), Some(false));

        let ja_glyph = InputSwitchModeSnapshot {
            tooltip: String::new(),
            disabled: false,
            hidden: false,
            glyph: "\u{E986}".to_string(),
            has_icon: false,
            icon: None,
        };
        assert_eq!(infer_native_mode_from_input_switch_mode(&ja_glyph), Some(true));

        for ch in ['\u{E97D}', '\u{E981}', '\u{E984}', '\u{E985}', '\u{E98A}'] {
            let native_glyph = InputSwitchModeSnapshot {
                glyph: ch.to_string(),
                ..ja_glyph.clone()
            };
            assert_eq!(infer_native_mode_from_input_switch_mode(&native_glyph), Some(true));
        }

        let zh_tooltip = InputSwitchModeSnapshot {
            tooltip: "中文模式".to_string(),
            disabled: false,
            hidden: false,
            glyph: String::new(),
            has_icon: true,
            icon: None,
        };
        assert_eq!(infer_native_mode_from_input_switch_mode(&zh_tooltip), Some(true));

        let ambiguous_tooltip = InputSwitchModeSnapshot {
            tooltip: "中/英文切换".to_string(),
            disabled: false,
            hidden: false,
            glyph: String::new(),
            has_icon: true,
            icon: None,
        };
        assert_eq!(
            infer_native_mode_from_input_switch_mode(&ambiguous_tooltip),
            None
        );
    }

    #[test]
    fn ime_click_geometry_uses_inside_point_or_rect_center_and_fallback_box() {
        let icon_rc = RECT {
            left: 1800,
            top: 1030,
            right: 1824,
            bottom: 1066,
        };
        let outside_anchor = POINT { x: 1812, y: 1026 };
        let (pt, rc) = resolve_ime_click_geometry(icon_rc, outside_anchor, POINT { x: 500, y: 500 });
        assert_eq!((pt.x, pt.y), (1812, 1048));
        assert_eq!((rc.left, rc.top, rc.right, rc.bottom), (1800, 1030, 1824, 1066));

        let inside_anchor = POINT { x: 1810, y: 1040 };
        let (pt2, _) = resolve_ime_click_geometry(icon_rc, inside_anchor, POINT { x: 500, y: 500 });
        assert_eq!((pt2.x, pt2.y), (1810, 1040));

        let (pt3, rc3) =
            resolve_ime_click_geometry(RECT::default(), POINT::default(), POINT { x: 900, y: 600 });
        assert_eq!((pt3.x, pt3.y), (900, 600));
        assert_eq!((rc3.left, rc3.top, rc3.right, rc3.bottom), (888, 588, 912, 612));
    }

    #[test]
    fn ime_toggle_change_detection_and_imm_false_positive_guard() {
        let mode_en = InputSwitchModeSnapshot {
            tooltip: "IME".to_string(),
            disabled: false,
            hidden: false,
            glyph: "\u{E97E}".to_string(),
            has_icon: false,
            icon: None,
        };
        let mode_zh = InputSwitchModeSnapshot {
            glyph: "\u{E98A}".to_string(),
            ..mode_en.clone()
        };
        let sig_en = ime_mode_change_signature(&mode_en);
        let sig_zh = ime_mode_change_signature(&mode_zh);
        assert!(sig_en.is_some());
        assert_ne!(sig_en, sig_zh);

        assert!(did_ime_mode_change(10, 11, sig_en.as_ref(), sig_en.as_ref(), None, None));
        assert!(did_ime_mode_change(10, 10, sig_en.as_ref(), sig_zh.as_ref(), None, None));
        assert!(!did_ime_mode_change(10, 10, sig_en.as_ref(), sig_en.as_ref(), None, None));
        assert!(did_ime_mode_change(10, 10, None, None, Some(true), Some(false)));

        // Block legacy IMM false positive when InputSwitch mode signature exists and stayed unchanged.
        assert!(!should_accept_imm_toggle_result(
            true,
            10,
            10,
            sig_en.as_ref(),
            sig_en.as_ref(),
        ));
        assert!(should_accept_imm_toggle_result(
            true,
            10,
            11,
            sig_en.as_ref(),
            sig_en.as_ref(),
        ));
        assert!(should_accept_imm_toggle_result(
            true,
            10,
            10,
            sig_en.as_ref(),
            sig_zh.as_ref(),
        ));
        assert!(should_accept_imm_toggle_result(true, 10, 10, None, None));
    }

    #[test]
    fn resolve_ime_is_chinese_mode_prefers_input_switch_hint_over_stale_imm() {
        assert!(!resolve_ime_is_chinese_mode(false, Some(true), Some(true), Some(true), 0x0804));
        assert!(!resolve_ime_is_chinese_mode(true, Some(false), Some(true), Some(true), 0x0804));
        assert!(resolve_ime_is_chinese_mode(true, Some(true), Some(false), Some(false), 0x0804));
        assert!(!resolve_ime_is_chinese_mode(true, None, Some(false), Some(true), 0x0804));
        assert!(resolve_ime_is_chinese_mode(true, None, None, Some(true), 0x0804));
        assert!(resolve_ime_is_chinese_mode(true, None, None, None, 0x0804));
    }

    fn mk_test_tip(desc: &str, clsid_u128: u128, prof_u128: u128) -> ImeProfileInfo {
        ImeProfileInfo {
            description: desc.to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
            lang_id: 0x0804,
            clsid: GUID::from_u128(clsid_u128),
            guid_profile: GUID::from_u128(prof_u128),
            hkl: 0,
            is_active: false,
            enabled: true,
            is_default: false,
        }
    }

    #[test]
    fn win_space_hidden_filter_and_toggle_preserve_fallback() {
        let qj = mk_test_tip(
            "青简",
            0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB,
            0x8119F8E0_CF81_423B_9189_C0D7374324B3,
        );
        let db = mk_test_tip(
            "豆包输入法",
            0x9D2B2E2B_3C93_4D2F_9D35_6EEB85F0D2B0,
            0x2B4D4B3A_4D4F_4C0A_8E66_7F771A2B9C10,
        );
        let mut hidden = Vec::new();
        assert!(!is_ime_hidden_in_win_space(&db, &hidden));
        assert!(set_ime_hidden_in_win_space(&mut hidden, &db, true));
        assert!(!set_ime_hidden_in_win_space(&mut hidden, &db, true));
        assert!(is_ime_hidden_in_win_space(&db, &hidden));
        assert!(!is_ime_hidden_in_win_space(&qj, &hidden));

        let filtered = filter_win_space_ime_profiles(vec![qj.clone(), db.clone()], &hidden);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].description, "青简");

        // Fallback when all profiles are marked hidden: never return empty list.
        let mut hidden_all = hidden.clone();
        assert!(set_ime_hidden_in_win_space(&mut hidden_all, &qj, true));
        let fallback = filter_win_space_ime_profiles(vec![qj.clone(), db.clone()], &hidden_all);
        assert_eq!(fallback.len(), 2);

        assert!(set_ime_hidden_in_win_space(&mut hidden, &db, false));
        assert!(hidden.is_empty());
    }

    #[test]
    fn ime_restart_path_and_uninstall_matching_guards_false_positives() {
        // Critical: "豆包输入法" must NOT match the "豆包" desktop app, and must match "豆包输入法".
        assert!(!uninstall_display_name_matches_ime("豆包输入法", "豆包"));
        assert!(uninstall_display_name_matches_ime("豆包输入法", "豆包输入法"));
        assert!(uninstall_display_name_matches_ime("青简", "青简 0.4.1"));
        assert!(uninstall_display_name_matches_ime(
            "Metasequoia 水杉输入法",
            "Metasequoia IME 水杉输入法"
        ));
        assert!(!uninstall_display_name_matches_ime("中文输入法", "中文输入法"));

        // Boundary check: C:\Program Files\Doubao must not match DoubaoIME.
        assert!(!is_path_under_dir(
            r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe",
            r"C:\Program Files\Doubao"
        ));
        assert!(is_path_under_dir(
            r"C:/Program Files/DoubaoIME/bootstrap/ImeWatchdog.exe",
            r"C:\Program Files\DoubaoIME\"
        ));

        // Safe root guards.
        assert!(!is_safe_ime_install_root(r"C:\Windows\System32"));
        assert!(!is_safe_ime_install_root(r"C:\Windows\System32\IME"));
        assert!(!is_safe_ime_install_root(r"C:\Program Files"));
        assert!(is_safe_ime_install_root(r"C:\Program Files\Qingjian"));
        assert!(is_safe_ime_install_root(r"C:\Program Files\DoubaoIME"));

        assert_eq!(
            extract_path_from_registry_command(r#""C:\Program Files\DoubaoIME\unins000.exe" /VERYSILENT"#).as_deref(),
            Some(r"C:\Program Files\DoubaoIME\unins000.exe")
        );
        assert_eq!(
            extract_path_from_registry_command(r#"C:\Program Files\Qingjian\qingjian.ico,0"#).as_deref(),
            Some(r"C:\Program Files\Qingjian\qingjian.ico")
        );

        // Kill priority and relaunch selection.
        assert_eq!(classify_ime_exe_kill_priority("ImeWatchdog.exe"), 0);
        assert_eq!(classify_ime_exe_kill_priority("qingjian-server.exe"), 1);
        assert_eq!(classify_ime_exe_kill_priority("parfait_crash_handler.exe"), 2);
        assert!(is_excluded_ime_relaunch_exe("unins000.exe"));
        assert!(is_excluded_ime_relaunch_exe("parfait_crash_handler.exe"));
        assert!(is_excluded_ime_relaunch_exe("qingjian-settings.exe"));

        // Watchdog preferred over service.
        let picked_db = select_ime_relaunch_target(
            &[
                r"C:\Program Files\DoubaoIME\versions\v1.1.3.7\ImeService.exe".to_string(),
                r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe".to_string(),
            ],
            &[],
            &[],
        );
        assert_eq!(
            picked_db.as_deref(),
            Some(r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe")
        );

        // Crashed server fallback from discovered exes.
        let picked_qj = select_ime_relaunch_target(
            &[],
            &[
                r"C:\Program Files\Qingjian\qingjian-settings.exe".to_string(),
                r"C:\Program Files\Qingjian\qingjian-server.exe".to_string(),
            ],
            &[],
        );
        assert_eq!(
            picked_qj.as_deref(),
            Some(r"C:\Program Files\Qingjian\qingjian-server.exe")
        );
    }

    #[test]
    fn ime_restart_feedback_flags_partial_access_denied() {
        let clean = ImeRestartOutcome {
            success: true,
            killed_count: 2,
            launched_exe: Some(r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe".to_string()),
            ..Default::default()
        };
        let (msg_zh, err_zh) = format_ime_restart_feedback("豆包输入法", &clean, true);
        assert!(!err_zh);
        assert!(msg_zh.contains("ImeWatchdog.exe"));

        let partial = ImeRestartOutcome {
            success: true,
            killed_count: 1,
            launched_exe: Some(r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe".to_string()),
            access_denied_count: 1,
            ..Default::default()
        };
        let (p_zh, p_err_zh) = format_ime_restart_feedback("豆包输入法", &partial, true);
        assert!(p_err_zh);
        assert!(p_zh.contains("UIAccess"));

        let (svc_msg, svc_err) = format_text_input_service_restart_feedback(&partial, false);
        assert!(svc_err);
        assert!(svc_msg.contains("UIAccess"));
    }
