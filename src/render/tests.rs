use super::*;

    #[test]
    fn docked_liquid_glass_skips_bottom_bevel_while_floating_dock_keeps_it() {
        for edge in [BarEdge::Bottom, BarEdge::Top, BarEdge::Left, BarEdge::Right] {
            for dark_tint in [false, true] {
                assert_eq!(liquid_glass_bottom_bevel_alpha(Some(edge), dark_tint, 0.03, 48.0), 0.0);
            }
        }
        assert!(liquid_glass_bottom_bevel_alpha(None, false, 0.03, 48.0) > 0.002);
        assert!(liquid_glass_bottom_bevel_alpha(None, true, 0.03, 48.0) > 0.002);
        assert_eq!(liquid_glass_bottom_bevel_alpha(None, true, 0.03, 16.0), 0.0);
    }

    #[test]
    fn linear_gradient_key_encodes_stops_and_count() {
        let start = D2D_POINT_2F { x: 2.0, y: 4.0 };
        let end = D2D_POINT_2F { x: 10.0, y: 20.0 };
        let red = Rgba::new(255, 0, 0, 0.5);
        let transparent = (0.0, Rgba::new(0, 0, 0, 0.0));
        let key = LinearGradKey::new(1, start, end, &[(0.25, red)]);
        assert_eq!(key.coords, [20, 40, 100, 200]);
        assert_eq!(key.stop_count, 1);
        assert_eq!(key.stops[0], [0.25f32.to_bits(), 1.0f32.to_bits(), 0, 0, 0.5f32.to_bits()]);
        assert_eq!(key.stops[1..], [[0; 5]; MAX_CACHED_GRAD_STOPS - 1]);
        assert!(key == LinearGradKey::new(1, start, end, &[(0.25, red)]));
        assert!(key != LinearGradKey::new(2, start, end, &[(0.25, red)]));
        assert!(key != LinearGradKey::new(1, start, end, &[(0.25, red.with_alpha(0.25))]));
        assert!(key != LinearGradKey::new(1, start, end, &[(0.25, red), transparent]));
    }

    #[test]
    fn mica_flyout_tint_matches_backdrop_support() {
        let tint = 0.35;
        let caps = crate::native::os_capabilities();
        let dwm_on = crate::native::is_dwm_composition_enabled();
        for (material, native_alpha, fallback_floor) in [
            (BackdropMaterial::Mica, 0.04 + tint * 0.14, 0.84),
            (BackdropMaterial::MicaAlt, 0.08 + tint * 0.16, 0.88),
        ] {
            let pal = ThemePalette::with_options(true, 0.0, material, tint, SolidColorPreset::Slate, true);
            if !dwm_on {
                assert!(pal.flyout_tint.a >= 0.96);
            } else if caps.supports_dwm_system_backdrop {
                assert!((pal.flyout_tint.a - native_alpha).abs() < 1e-6);
            } else {
                assert!(pal.flyout_tint.a >= fallback_floor);
            }
        }
    }

    #[test]
    fn dock_surface_cache_defaults_to_empty() {
        let cache = DockSurfaceCache::default();
        assert!(cache.key.is_none());
        assert!(cache.bitmap.is_none());
        assert_eq!((cache.pad_l_dip, cache.pad_t_dip, cache.tex_w_dip, cache.tex_h_dip), (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn executable_icon_can_be_loaded_at_tray_and_window_sizes() {
        for size in [16, 24, 48, 128] {
            let icon = create_batten_app_hicon(size);
            assert!(!icon.0.is_null(), "could not load {size}px executable icon");
            unsafe { DestroyIcon(icon).unwrap() };
        }
    }

    #[test]
    fn brand_icon_conversion_preserves_the_high_dpi_frame() {
        let icon = create_batten_app_hicon(APP_ICON_BITMAP_SIZE);
        let bitmap = extract_hicon_premul_bgra_with_limit(icon, APP_ICON_BITMAP_SIZE);
        if !icon.0.is_null() {
            unsafe { DestroyIcon(icon).unwrap() };
        }
        let (width, height, _) = bitmap.unwrap();
        assert_eq!((width, height), (128, 128));
    }

    #[test]
    fn indeterminate_bar_intervals_always_valid() {
        for step in 0..80 {
            let phase = step as f32 * 0.05;
            for (s, e) in indeterminate_bar_segments(phase) {
                assert!(s >= 0.0 && s <= 1.0);
                assert!(e >= 0.0 && e <= 1.0);
                assert!(s <= e);
            }
        }
    }

    #[test]
    fn bluetooth_device_glyphs_match_cod() {
        assert_eq!(bluetooth_device_glyph(0x240404, true), "\u{E7F6}");
        assert_eq!(bluetooth_device_glyph(0x002580, false), "\u{E962}");
        assert_eq!(bluetooth_device_glyph(0x002540, false), "\u{E765}");
        assert_eq!(bluetooth_device_glyph(0x000200, false), "\u{E8EA}");
    }

    #[test]
    fn dual_matte_recovers_all_pixel_classes() {
        // [transparent, opaque black, opaque white, ~50% red]
        let black = vec![
            0, 0, 0, 0, // transparent on black -> 0
            0, 0, 0, 0, // opaque black on black -> 0
            255, 255, 255, 0, // opaque white on black -> 255
            0, 0, 128, 0, // 50% red on black -> (0,0,128)
        ];
        let white = vec![
            255, 255, 255, 0, // transparent on white -> 255 (diff 255 -> alpha 0)
            0, 0, 0, 0, // opaque black on white -> 0 (diff 0 -> alpha 255)
            255, 255, 255, 0, // opaque white on white -> 255 (diff 0 -> alpha 255)
            127, 127, 255, 0, // 50% red on white -> diff ~127 -> alpha ~128
        ];
        let rec = recover_premul_bgra_from_dual_matte(&black, &white);
        assert_eq!(&rec[0..4], &[0, 0, 0, 0]);
        assert_eq!(&rec[4..8], &[0, 0, 0, 255]);
        assert_eq!(&rec[8..12], &[255, 255, 255, 255]);
        assert!(rec[15] >= 125 && rec[15] <= 130);
        assert!(rec[14] >= 125 && rec[14] <= 130);
    }

    #[test]
    fn monochrome_contrast_adapts_only_low_chroma_icons() {
        let mut white_mono = [250u8, 250, 250, 255].repeat(8);
        adapt_monochrome_contrast_for_theme(&mut white_mono, false);
        assert!(white_mono[0] < 70);

        let mut black_mono = [10u8, 10, 10, 255].repeat(8);
        adapt_monochrome_contrast_for_theme(&mut black_mono, true);
        assert!(black_mono[0] > 200);

        let mut colorful = [240u8, 40, 30, 255].repeat(8);
        let orig = colorful.clone();
        adapt_monochrome_contrast_for_theme(&mut colorful, false);
        assert_eq!(colorful, orig);

        // Two-tone badge (e.g. white glyph inside dark square or black glyph inside light square)
        let mut magpie_badge = Vec::with_capacity(20 * 4);
        for _ in 0..16 {
            magpie_badge.extend_from_slice(&[245, 245, 245, 255]);
        }
        for _ in 0..4 {
            magpie_badge.extend_from_slice(&[24, 24, 24, 255]);
        }
        let badge_orig = magpie_badge.clone();
        adapt_monochrome_contrast_for_theme(&mut magpie_badge, false);
        assert_eq!(magpie_badge, badge_orig);
        adapt_monochrome_contrast_for_theme(&mut magpie_badge, true);
        assert_eq!(magpie_badge, badge_orig);
    }

    #[test]
    fn palette_respects_liquid_specular_flag_and_icon_font_fallback_resolves() {
        let pal_off = ThemePalette::with_options(
            true,
            0.78,
            BackdropMaterial::LiquidGlass,
            0.35,
            SolidColorPreset::Slate,
            false,
        );
        let pal_on = ThemePalette::with_options(
            true,
            0.78,
            BackdropMaterial::LiquidGlass,
            0.35,
            SolidColorPreset::Slate,
            true,
        );
        assert!(!pal_off.liquid_specular);
        assert!(pal_on.liquid_specular);
        assert!(pal_on.specular.a > pal_off.specular.a);
        if let Ok(factory) = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) } {
            let fam = pick_icon_font_family(&factory);
            assert!(fam == "Segoe Fluent Icons" || fam == "Segoe MDL2 Assets");
        }
    }

    #[test]
    fn volume_and_battery_level_glyphs_cover_all_steps() {
        assert_eq!(volume_level_glyph(0.9, true), "\u{E74F}");
        assert_eq!(volume_level_glyph(0.0, false), "\u{E74F}");
        assert_eq!(volume_level_glyph(0.10, false), "\u{E992}");
        assert_eq!(volume_level_glyph(0.40, false), "\u{E993}");
        assert_eq!(volume_level_glyph(0.70, false), "\u{E994}");
        assert_eq!(volume_level_glyph(0.95, false), "\u{E767}");

        assert_eq!(battery_level_glyph(0, false), "\u{EBA0}");
        assert_eq!(battery_level_glyph(50, false), "\u{EBA5}");
        assert_eq!(battery_level_glyph(100, false), "\u{EBAA}");
        assert_eq!(battery_level_glyph(0, true), "\u{EBAB}");
        assert_eq!(battery_level_glyph(50, true), "\u{EBB0}");
        assert_eq!(battery_level_glyph(100, true), "\u{EBB5}");
    }

    #[test]
    fn five_backdrop_materials_have_distinct_tint_profiles() {
        let mk = |mat| ThemePalette::with_options(true, 0.78, mat, 0.35, SolidColorPreset::Slate, true);
        let liq = mk(BackdropMaterial::LiquidGlass);
        let acr = mk(BackdropMaterial::Acrylic);
        let mic = mk(BackdropMaterial::Mica);
        let mal = mk(BackdropMaterial::MicaAlt);
        let sol = mk(BackdropMaterial::Solid);
        assert!(liq.bar_tint.a < acr.bar_tint.a);
        assert!(acr.bar_tint.a < mic.bar_tint.a || mic.bar_tint.r != acr.bar_tint.r);
        assert!(mic.bar_tint.a < mal.bar_tint.a);
        assert!(mal.bar_tint.a < sol.bar_tint.a);
        assert_ne!(
            (
                (mic.bar_tint.r * 255.0).round() as u8,
                (mic.bar_tint.g * 255.0).round() as u8,
                (mic.bar_tint.b * 255.0).round() as u8,
            ),
            (
                (mal.bar_tint.r * 255.0).round() as u8,
                (mal.bar_tint.g * 255.0).round() as u8,
                (mal.bar_tint.b * 255.0).round() as u8,
            )
        );
    }

    #[test]
    fn blur_mica_bgra_smooths_sharp_edge_and_wifi_glyph_tiers_work() {
        let w = 16usize;
        let h = 8usize;
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let v = if x < w / 2 { 10u8 } else { 230u8 };
                px[i] = v;
                px[i + 1] = v;
                px[i + 2] = v;
                px[i + 3] = 255;
            }
        }
        blur_mica_bgra(&mut px, w, h, 3, 2);
        let left_edge = px[((4 * w) + (w / 2 - 1)) * 4];
        let right_edge = px[((4 * w) + (w / 2)) * 4];
        assert!(left_edge > 20 && right_edge < 220);

        assert_eq!(wifi_signal_glyph(95, true), "\u{E701}");
        assert_eq!(wifi_signal_glyph(65, true), "\u{E874}");
        assert_eq!(wifi_signal_glyph(40, true), "\u{E873}");
        assert_eq!(wifi_signal_glyph(15, true), "\u{E872}");
        assert_eq!(wifi_signal_glyph(90, false), "\u{F384}");
    }

    #[test]
    fn glass_blur_sigma_and_vibrancy_distinguish_liquid_and_frosted_glass() {
        let liq_sigma = compute_glass_blur_sigma(BackdropMaterial::LiquidGlass, 0.45);
        let fro_sigma = compute_glass_blur_sigma(BackdropMaterial::Acrylic, 0.90);
        assert!(fro_sigma > liq_sigma * 2.0);
        assert_eq!(compute_glass_blur_sigma(BackdropMaterial::LiquidGlass, 0.0), 0.0);
        assert_eq!(compute_glass_blur_sigma(BackdropMaterial::Acrylic, 0.0), 0.0);
        assert_eq!(compute_glass_blur_sigma(BackdropMaterial::Solid, 1.0), 0.0);
        assert_eq!(compute_glass_backdrop_opacity(BackdropMaterial::LiquidGlass, 0.0), 0.0);
        assert!(compute_glass_backdrop_opacity(BackdropMaterial::LiquidGlass, 0.05) < 0.12);
        assert!((compute_glass_backdrop_opacity(BackdropMaterial::Acrylic, 0.90) - 1.0).abs() < 1e-4);
        assert!(!needs_glass_backdrop_host(BackdropMaterial::LiquidGlass, 0.0, 0.80, true));
        assert!(needs_glass_backdrop_host(BackdropMaterial::LiquidGlass, 0.05, 0.80, true));

        let clear_liq = ThemePalette::with_options(true, 0.0, BackdropMaterial::LiquidGlass, 0.35, SolidColorPreset::Slate, true);
        let clear_fro = ThemePalette::with_options(false, 0.0, BackdropMaterial::Acrylic, 0.35, SolidColorPreset::Slate, true);
        assert_eq!(clear_liq.bar_tint.a, 0.0);
        assert_eq!(clear_fro.bar_tint.a, 0.0);
        assert!(clear_liq.flyout_tint.a >= 0.14);
        assert!(clear_fro.flyout_tint.a >= 0.26);

        let liq_sat = compute_glass_vibrancy_saturation(BackdropMaterial::LiquidGlass, 0.80, true);
        let fro_sat = compute_glass_vibrancy_saturation(BackdropMaterial::Acrylic, 0.45, true);
        assert!(liq_sat > fro_sat && fro_sat > 1.0);
        assert_eq!(
            compute_glass_vibrancy_saturation(BackdropMaterial::LiquidGlass, 0.80, false),
            1.0
        );

        let mut cfg = Config::default();
        cfg.apply_material_preset(BackdropMaterial::LiquidGlass);
        cfg.glass_tint = GlassTintPreset::CoolBlue;
        let pal = ThemePalette::from_config(&cfg);
        assert!((pal.glass_blur - 0.45).abs() < 1e-4);
        assert!((pal.glass_refraction - 0.68).abs() < 1e-4);
        assert_eq!(pal.glass_tint_preset, GlassTintPreset::CoolBlue);
    }

    #[test]
    fn wallpaper_luma_grid_distinguishes_left_dark_and_right_light_segments() {
        let w = 16usize;
        let h = 9usize;
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let v = if x < w / 2 { 15u8 } else { 242u8 };
                px[i] = v;
                px[i + 1] = v;
                px[i + 2] = v;
                px[i + 3] = 255;
            }
        }
        let grid = WallpaperLumaGrid::from_bgra_with_fit(
            &px,
            w,
            h,
            1920,
            1080,
            WallpaperFit::Fill,
            Rgba::new(0, 0, 0, 1.0),
        );
        let left_luma = grid.sample_norm_rect(0.0, 0.25, 0.90, 1.0);
        let right_luma = grid.sample_norm_rect(0.75, 1.0, 0.90, 1.0);
        assert!(left_luma < 0.12, "expected dark left segment, got {left_luma}");
        assert!(right_luma > 0.88, "expected light right segment, got {right_luma}");
    }

    #[test]
    fn invert_glass_strip_luma_recovers_true_backdrop_without_feedback() {
        // Pure black wallpaper under light glass tint (tint_luma=0.98, alpha=0.05) -> measured ≈ 0.049
        let rec_black = invert_glass_strip_luma(0.05, 0.98, 0.05);
        assert!(rec_black < 0.02, "expected recovered black backdrop, got {rec_black}");

        // Pure white wallpaper under dark glass tint (tint_luma=0.09, alpha=0.25) -> measured ≈ 0.7725
        let rec_white = invert_glass_strip_luma(0.7725, 0.09, 0.25);
        assert!((rec_white - 1.0).abs() < 0.02, "expected recovered white backdrop, got {rec_white}");
    }

    #[test]
    fn luma_strip_smoothing_and_range_sampling_distinguish_dark_and_light_halves() {
        let mut raw = vec![0.05f32; 16];
        raw.extend(vec![0.92f32; 16]);
        let smoothed = smooth_luma_strip_3tap(&raw);
        assert_eq!(smoothed.len(), 32);
        let left = sample_luma_strip_range(&smoothed, 0.05, 0.35);
        let right = sample_luma_strip_range(&smoothed, 0.65, 0.95);
        assert!(left < 0.10, "expected dark left strip, got {left}");
        assert!(right > 0.88, "expected light right strip, got {right}");
    }

    #[test]
    fn bounded_inflight_request_returns_fast_times_out_slow_and_recovers() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{mpsc, Arc};
        use std::time::{Duration, Instant};

        let in_flight = Arc::new(AtomicBool::new(false));
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let (tx, rx) = mpsc::channel::<(u32, mpsc::SyncSender<Option<u32>>)>();
        let worker_flag = Arc::clone(&in_flight);
        let handle = std::thread::spawn(move || {
            while let Ok((val, reply)) = rx.recv() {
                if val == 2 {
                    let _ = release_rx.recv();
                }
                worker_flag.store(false, Ordering::Release);
                let _ = reply.send(Some(val));
            }
        });

        let fast = run_bounded_inflight_request(
            &in_flight,
            &tx,
            1,
            Duration::from_millis(200),
            || panic!("send should succeed"),
        );
        assert_eq!(fast, Some(Some(1)));
        assert!(!in_flight.load(Ordering::Acquire));

        let slow_started = Instant::now();
        let slow = run_bounded_inflight_request(
            &in_flight,
            &tx,
            2,
            Duration::from_millis(30),
            || panic!("send should succeed"),
        );
        assert_eq!(slow, None);
        assert!(slow_started.elapsed() < Duration::from_millis(180));
        assert!(in_flight.load(Ordering::Acquire));

        let skipped_started = Instant::now();
        let skipped = run_bounded_inflight_request(
            &in_flight,
            &tx,
            3,
            Duration::from_millis(200),
            || panic!("send should not run while in flight"),
        );
        assert_eq!(skipped, None);
        assert!(skipped_started.elapsed() < Duration::from_millis(20));

        let _ = release_tx.send(());
        let deadline = Instant::now() + Duration::from_secs(1);
        while in_flight.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(!in_flight.load(Ordering::Acquire));

        let recovered = run_bounded_inflight_request(
            &in_flight,
            &tx,
            4,
            Duration::from_millis(200),
            || panic!("send should succeed"),
        );
        assert_eq!(recovered, Some(Some(4)));

        drop(tx);
        let _ = handle.join();
    }

    #[test]
    fn popup_backdrop_coexists_with_dcomp_surface_and_dwm_thumbnail() {
        use windows::core::PCWSTR;
        use windows::Win32::Graphics::Dwm::{DwmRegisterThumbnail, DwmUnregisterThumbnail};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GetShellWindow, RegisterClassW,
            WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        let engine = RenderEngine::new().expect("RenderEngine");
        let cls = to_wide("BattenTestPopupBackdrop");
        let hinst = unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default() };
        unsafe extern "system" fn test_wndproc(
            hwnd: HWND,
            msg: u32,
            wparam: windows::Win32::Foundation::WPARAM,
            lparam: windows::Win32::Foundation::LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        let wc = WNDCLASSW {
            lpfnWndProc: Some(test_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wc);
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                240,
                160,
                None,
                None,
                hinst,
                None,
            )
        }
        .expect("CreateWindowExW");
        struct DestroyGuard(HWND);
        impl Drop for DestroyGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
        let _guard = DestroyGuard(hwnd);

        let mut surface = DCompSurface::new_popup(&engine, hwnd, 240, 160).expect("DCompSurface::new_popup");
        let mut cfg = Config::default();
        cfg.material = BackdropMaterial::LiquidGlass;
        cfg.glass_blur = 0.70;
        cfg.glass_opacity = 0.44;
        cfg.dock_highlight_strength = 0.80;
        cfg.liquid_specular = true;

        let mut backdrop = PopupBackdrop::new();
        backdrop.sync(hwnd, &cfg, 240, 160, 2.0, true);
        backdrop.commit_sync();
        if crate::native::os_capabilities().supports_winrt_host_backdrop
            && crate::native::is_dwm_composition_enabled()
        {
            assert!(
                backdrop.is_winrt_active(),
                "PopupBackdrop should attach WinRT HostBackdropBrush alongside DCompSurface"
            );
        }

        let pal = ThemePalette::from_config(&cfg);
        surface.begin_draw(2.0);
        draw_flyout_surface_ex(
            &surface.dc,
            120.0,
            80.0,
            pal.flyout_tint,
            &pal,
            cfg.material,
            surface.acrylic_noise_brush.as_ref(),
        );
        surface.end_and_present().expect("LiquidGlass present");
        backdrop.set_visual_transform_anchored(0.98, 0.5, 1.0, 0.0, 4.0);
        backdrop.set_visual_transform_anchored(1.0, 0.5, 0.5, 0.0, 0.0);

        let shell = unsafe { GetShellWindow() };
        if !shell.0.is_null() {
            if let Ok(th) = unsafe { DwmRegisterThumbnail(hwnd, shell) } {
                let _ = unsafe { DwmUnregisterThumbnail(th) };
            }
        }

        cfg.material = BackdropMaterial::Mica;
        backdrop.sync(hwnd, &cfg, 240, 160, 2.0, true);
        assert!(!backdrop.is_winrt_active());

        cfg.material = BackdropMaterial::Acrylic;
        backdrop.sync(hwnd, &cfg, 280, 180, 2.0, true);
        if crate::native::os_capabilities().supports_winrt_host_backdrop
            && crate::native::is_dwm_composition_enabled()
        {
            assert!(backdrop.is_winrt_active());
        }
        let pal_ac = ThemePalette::from_config(&cfg);
        surface.resize(280, 180).expect("resize");
        surface.begin_draw(2.0);
        draw_flyout_surface_ex(
            &surface.dc,
            140.0,
            90.0,
            pal_ac.flyout_tint,
            &pal_ac,
            cfg.material,
            surface.acrylic_noise_brush.as_ref(),
        );
        surface.end_and_present().expect("Acrylic present");
    }

    #[test]
    fn popup_glass_optics_prevent_sharp_bleed_and_scale_blur_with_dpi() {
        let op_zero = compute_popup_glass_backdrop_opacity(BackdropMaterial::LiquidGlass, 0.0);
        let op_active = compute_popup_glass_backdrop_opacity(BackdropMaterial::LiquidGlass, 0.6934);
        assert!(op_zero < 0.01);
        assert!(
            (op_active - 1.0).abs() < 1e-4,
            "popup blur >= 8% must lock backdrop opacity to 1.0, got {op_active}"
        );

        let sigma_1x = compute_popup_glass_blur_sigma(BackdropMaterial::LiquidGlass, 0.6934, 1.0);
        let sigma_2x = compute_popup_glass_blur_sigma(BackdropMaterial::LiquidGlass, 0.6934, 2.0);
        assert!(sigma_2x > sigma_1x * 1.5, "sigma_1x={sigma_1x}, sigma_2x={sigma_2x}");
        assert!(
            compute_popup_glass_blur_sigma(BackdropMaterial::Mica, 0.6934, 2.0) == 0.0
        );
    }

    #[test]
    fn bar_glass_blur_sigma_scales_with_dpi() {
        let base_liq = compute_glass_blur_sigma(BackdropMaterial::LiquidGlass, 0.5);
        let liq_1x = compute_bar_glass_blur_sigma(BackdropMaterial::LiquidGlass, 0.5, 1.0);
        let liq_15x = compute_bar_glass_blur_sigma(BackdropMaterial::LiquidGlass, 0.5, 1.5);
        let liq_2x = compute_bar_glass_blur_sigma(BackdropMaterial::LiquidGlass, 0.5, 2.0);
        assert!((liq_1x - base_liq).abs() < 1e-5);
        assert!(liq_15x > liq_1x && liq_2x > liq_15x);

        let acr_1x = compute_bar_glass_blur_sigma(BackdropMaterial::Acrylic, 0.6, 1.0);
        let acr_15x = compute_bar_glass_blur_sigma(BackdropMaterial::Acrylic, 0.6, 1.5);
        let acr_2x = compute_bar_glass_blur_sigma(BackdropMaterial::Acrylic, 0.6, 2.0);
        assert!(acr_15x > acr_1x && acr_2x > acr_15x);

        assert_eq!(compute_bar_glass_blur_sigma(BackdropMaterial::Solid, 0.8, 2.0), 0.0);
        assert_eq!(compute_bar_glass_blur_sigma(BackdropMaterial::Mica, 0.8, 2.0), 0.0);
        assert_eq!(compute_bar_glass_blur_sigma(BackdropMaterial::LiquidGlass, 0.0, 2.0), 0.0);
    }

    #[test]
    fn shared_winrt_compositor_reuses_session_and_survives_peer_drop() {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WNDCLASSW,
            WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        if !crate::native::os_capabilities().supports_winrt_host_backdrop
            || !crate::native::is_dwm_composition_enabled()
        {
            return;
        }
        let _engine = RenderEngine::new().expect("RenderEngine");

        unsafe extern "system" fn dummy_proc(
            hwnd: HWND,
            msg: u32,
            wparam: windows::Win32::Foundation::WPARAM,
            lparam: windows::Win32::Foundation::LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        let cls = crate::native::to_wide("BattenSharedCompTest");
        let hinst = unsafe { GetModuleHandleW(windows_core::PCWSTR::null()).unwrap_or_default() };
        let wc = WNDCLASSW {
            lpfnWndProc: Some(dummy_proc),
            hInstance: hinst.into(),
            lpszClassName: windows_core::PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wc);
        }
        let make_hwnd = || unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_core::PCWSTR(cls.as_ptr()),
                windows_core::PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                240,
                48,
                None,
                None,
                hinst,
                None,
            )
            .expect("CreateWindowExW")
        };
        struct DestroyGuard(HWND);
        impl Drop for DestroyGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
        let _g1 = DestroyGuard(make_hwnd());
        let _g2 = DestroyGuard(make_hwnd());

        let host1 = RoundedBackdropHost::new_checked(_g1.0, 240.0, 48.0, 12.0, 14.0)
            .expect("host1");
        let host2 = RoundedBackdropHost::new_checked(_g2.0, 240.0, 48.0, 12.0, 14.0)
            .expect("host2");
        assert_eq!(host1.compositor_ptr(), host2.compositor_ptr());
        assert_eq!(host1.host_brush_ptr(), host2.host_brush_ptr());

        let mut host2 = host2;
        drop(host1);
        assert!(
            host2.update_effect(260.0, 52.0, 14.0, 16.0, 1.15, 0.95).is_ok(),
            "dropping peer host must not tear down shared compositor"
        );
        host2.commit_sync();
        drop(host2);

        clear_render_thread_caches();
        let host3 = RoundedBackdropHost::new_checked(_g1.0, 240.0, 48.0, 12.0, 14.0)
            .expect("host3 after cache reset");
        host3.commit_sync();
        drop(host3);
        clear_render_thread_caches();
    }

    #[test]
    fn rounded_backdrop_closes_replaced_brushes_and_recovers_after_compositor_reset() {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WNDCLASSW,
            WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        if !crate::native::os_capabilities().supports_winrt_host_backdrop
            || !crate::native::is_dwm_composition_enabled()
        {
            return;
        }
        let engine = RenderEngine::new().expect("RenderEngine");

        unsafe extern "system" fn dummy_proc(
            hwnd: HWND,
            msg: u32,
            wparam: windows::Win32::Foundation::WPARAM,
            lparam: windows::Win32::Foundation::LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        let cls = crate::native::to_wide("BattenBackdropCleanupTest");
        let hinst = unsafe { GetModuleHandleW(windows_core::PCWSTR::null()).unwrap_or_default() };
        let wc = WNDCLASSW {
            lpfnWndProc: Some(dummy_proc),
            hInstance: hinst.into(),
            lpszClassName: windows_core::PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wc);
        }
        let make_hwnd = || unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_core::PCWSTR(cls.as_ptr()),
                windows_core::PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                240,
                48,
                None,
                None,
                hinst,
                None,
            )
            .expect("CreateWindowExW")
        };
        struct DestroyGuard(HWND);
        impl Drop for DestroyGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
        let _g1 = DestroyGuard(make_hwnd());
        let _g2 = DestroyGuard(make_hwnd());

        let mut host1 = RoundedBackdropHost::new_checked_with_options(
            _g1.0, 240.0, 48.0, 12.0, 16.0, 1.15, 0.9,
        )
        .expect("host1");
        let mut host2 = RoundedBackdropHost::new_checked_with_options(
            _g2.0, 240.0, 48.0, 12.0, 16.0, 1.0, 0.9,
        )
        .expect("host2");
        let prev_compositor_ptr = host1.compositor_ptr();
        assert_eq!(prev_compositor_ptr, host2.compositor_ptr());

        // Exercise transitions across blur+vibrancy -> vibrancy-only -> shared host_brush -> blur-only -> blur+vibrancy
        assert!(host1.update_effect(240.0, 48.0, 12.0, 0.0, 1.15, 0.9).is_ok());
        assert!(host1.update_effect(240.0, 48.0, 12.0, 0.0, 1.0, 0.9).is_ok());
        assert!(host1.update_effect(240.0, 48.0, 12.0, 12.0, 1.0, 0.9).is_ok());
        assert!(host1.update_effect(240.0, 48.0, 12.0, 18.0, 1.20, 0.95).is_ok());

        drop(host1);
        assert!(
            host2.update_effect(260.0, 52.0, 14.0, 14.0, 1.10, 0.92).is_ok(),
            "closing owned effect brushes must keep shared host_brush alive for sibling hosts"
        );
        drop(host2);

        // Simulate DWM restart recovery via shared compositor reset
        reset_shared_winrt_compositor();
        assert!(
            retired_winrt_compositor_count() >= 1,
            "reset_shared_winrt_compositor should defer retirement until outer drain"
        );
        let mut host_recovered = RoundedBackdropHost::new_checked_with_options(
            _g1.0, 240.0, 48.0, 12.0, 14.0, 1.05, 0.9,
        )
        .expect("host_recovered after compositor reset");
        let recovered_compositor_ptr = host_recovered.compositor_ptr();
        assert_ne!(recovered_compositor_ptr, prev_compositor_ptr);
        assert!(host_recovered.update_effect(256.0, 50.0, 12.0, 15.0, 1.1, 0.95).is_ok());

        // Same-HWND immediate reattachment after reset + drop must succeed without dead-compositor conflicts
        drop(host_recovered);
        reset_shared_winrt_compositor();
        let host_reattached = RoundedBackdropHost::new_checked_with_options(
            _g1.0, 240.0, 48.0, 12.0, 14.0, 1.05, 0.9,
        )
        .expect("reattaching same HWND immediately after reset + drop");
        drop(host_reattached);
        assert!(drain_retired_winrt_compositors(true) >= 1);
        assert_eq!(retired_winrt_compositor_count(), 0);

        // Verify DCompSurface::drop cleanly detaches visual/target so the same HWND can immediately host a new surface
        let mut s1 = DCompSurface::new_popup(&engine, _g1.0, 240, 48).expect("s1");
        s1.begin_draw(1.0);
        s1.fast_fill_rect(0.0, 0.0, 100.0, 20.0, Rgba::new(20, 30, 40, 0.8));
        s1.end_and_present().expect("s1 present");
        s1.detach_for_destroy();
        s1.detach_for_destroy();
        drop(s1);

        let mut s2 = DCompSurface::new_popup(&engine, _g1.0, 240, 48).expect("s2 after s1 drop");
        assert!(s2.ensure_capacity(120, 40).is_ok());
        assert_eq!((s2.width, s2.height), (240, 48));
        assert!(!s2.needs_recover_redraw);
        s2.begin_draw(1.0);
        s2.fast_fill_rect(0.0, 0.0, 100.0, 20.0, Rgba::new(40, 50, 60, 0.8));
        s2.end_and_present().expect("s2 present");
        drop(s2);

        clear_render_thread_caches();
    }

    #[test]
    fn dock_surface_cache_key_distinguishes_docked_edges_and_floating() {
        let pal = ThemePalette::for_mode(true, 0.4, BackdropMaterial::LiquidGlass);
        let mk = |edge: Option<BarEdge>| DockSurfaceCacheKey {
            bar_w_px: 3840,
            bar_h_px: 96,
            scale_bits: 2.0f32.to_bits(),
            r_bits: 0.0f32.to_bits(),
            material: BackdropMaterial::LiquidGlass,
            tint: rgba_bits(pal.bar_tint),
            border: rgba_bits(pal.border),
            liquid_specular: pal.liquid_specular,
            shadow_strength_bits: 0.0f32.to_bits(),
            highlight_bits: pal.glass_highlight.to_bits(),
            dark: true,
            docked_edge: edge,
            mica_key: None,
            mica_crop_bits: None,
            device_gen: 0,
        };
        assert_ne!(mk(None), mk(Some(BarEdge::Bottom)));
        assert_ne!(mk(Some(BarEdge::Bottom)), mk(Some(BarEdge::Top)));
    }

    #[test]
    fn flyout_palette_adds_readability_veil_in_follow_mode_and_honors_independent_override() {
        let mut cfg = Config {
            theme_mode: crate::config::ThemeMode::Light,
            material: BackdropMaterial::LiquidGlass,
            glass_opacity: 0.4368,
            glass_blur: 0.6934,
            flyout_material_independent: false,
            ..Config::default()
        };

        let bar_pal = ThemePalette::from_config(&cfg);
        let follow_light = ThemePalette::for_flyout(&cfg);
        assert!(
            follow_light.flyout_tint.a > bar_pal.flyout_tint.a,
            "light follow mode should strengthen flyout veil: bar={}, follow={}",
            bar_pal.flyout_tint.a,
            follow_light.flyout_tint.a
        );
        assert!(
            follow_light.flyout_tint.a < 0.62,
            "light follow mode flyout should stay close to taskbar transparency, got {}",
            follow_light.flyout_tint.a
        );
        assert!(
            follow_light.card_bg.r > 0.95
                && follow_light.card_bg.g > 0.95
                && follow_light.card_bg.b > 0.95,
            "light flyout cards should use frosted porcelain white, got {:?}",
            follow_light.card_bg
        );

        cfg.theme_mode = crate::config::ThemeMode::Dark;
        let bar_dark = ThemePalette::from_config(&cfg);
        let follow_pal = ThemePalette::for_flyout(&cfg);
        assert!(
            follow_pal.flyout_tint.a > bar_dark.flyout_tint.a && follow_pal.flyout_tint.a < 0.62,
            "dark follow mode should gently lift over taskbar ({}) and stay below 0.62 ({})",
            bar_dark.flyout_tint.a,
            follow_pal.flyout_tint.a
        );

        cfg.flyout_material_independent = true;
        cfg.flyout_material = BackdropMaterial::Acrylic;
        cfg.flyout_glass_opacity = 0.85;
        let custom_pal = ThemePalette::for_flyout(&cfg);
        assert!(
            custom_pal.flyout_tint.a > follow_pal.flyout_tint.a,
            "independent flyout opacity 0.85 ({}) should exceed follow ({})",
            custom_pal.flyout_tint.a,
            follow_pal.flyout_tint.a
        );
    }

    #[test]
    fn animated_chevron_preserves_symmetry_and_centroid_across_orientations() {
        let (cx, cy, size) = (50.0, 24.0, 10.0);
        // 0° points down: top-left, bottom-center, top-right
        let down = chevron_points(cx, cy, size, 0.0);
        assert!((down[0].1 - down[2].1).abs() < 1e-5);
        assert!(down[1].1 > down[0].1);
        assert!((down[1].0 - cx).abs() < 1e-5);

        // 180° points up: bottom-left, top-center, bottom-right
        let up = chevron_points(cx, cy, size, 180.0);
        assert!((up[0].1 - up[2].1).abs() < 1e-5);
        assert!(up[1].1 < up[0].1);
        assert!((up[1].0 - cx).abs() < 1e-5);

        // -90° points right: tip on the right
        let right = chevron_points(cx, cy, size, -90.0);
        assert!((right[0].0 - right[2].0).abs() < 1e-5);
        assert!(right[1].0 > right[0].0);
        assert!((right[1].1 - cy).abs() < 1e-5);

        // +90° points left: tip on the left
        let left = chevron_points(cx, cy, size, 90.0);
        assert!((left[0].0 - left[2].0).abs() < 1e-5);
        assert!(left[1].0 < left[0].0);
        assert!((left[1].1 - cy).abs() < 1e-5);

        // Orthogonal orientations (0°, 180°, ±90°) keep bounding-box center locked to (cx, cy),
        // while arbitrary angles preserve arm lengths, apex angle, and radial distances from (cx, cy).
        for deg in [0.0f32, 90.0, 180.0, -90.0] {
            let pts = chevron_points(cx, cy, size, deg);
            let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
            let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
            let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
            let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
            assert!((((min_x + max_x) * 0.5) - cx).abs() < 1e-4, "deg={deg}");
            assert!((((min_y + max_y) * 0.5) - cy).abs() < 1e-4, "deg={deg}");
        }
        for deg in [0.0f32, 37.5, 90.0, 135.0, 180.0, -45.0, -90.0] {
            let [p0, p1, p2] = chevron_points(cx, cy, size, deg);
            let d = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
            assert!((d(p0, p1) - d(p2, p1)).abs() < 1e-4, "arm symmetry deg={deg}");
            assert!((d(p0, (cx, cy)) - d(p2, (cx, cy))).abs() < 1e-4, "pivot radius deg={deg}");
            assert!((d(p1, (cx, cy)) - size * 0.22).abs() < 1e-4, "apex radius deg={deg}");
        }
    }

    #[test]
    fn extract_dominant_accent_rgb_picks_vivid_hue_and_skips_neutral_background() {
        // 4x4 image: 12 neutral dark gray pixels + 4 vivid cyan-blue pixels
        let mut bgra = vec![0u8; 16 * 4];
        for i in 0..12 {
            let o = i * 4;
            bgra[o] = 28;
            bgra[o + 1] = 28;
            bgra[o + 2] = 30;
            bgra[o + 3] = 255;
        }
        for i in 12..16 {
            let o = i * 4;
            bgra[o] = 240; // B
            bgra[o + 1] = 150; // G
            bgra[o + 2] = 40; // R
            bgra[o + 3] = 255;
        }
        let acc = extract_dominant_accent_rgb(&bgra, 4, 4).expect("should extract vivid accent");
        assert!(acc.b > acc.r, "expected blue-dominant accent, got {acc:?}");
        assert!(extract_dominant_accent_rgb(&[20, 20, 20, 255], 1, 1).is_none());
    }

    #[test]
    fn squircle_3seg_geometry_handles_standard_pills_and_tiny_rects() {
        let engine = RenderEngine::new().unwrap();
        assert!(create_squircle_geometry(&engine.d2d_factory, 0.0, 0.0, 360.0, 110.0, 18.0).is_some());
        assert!(create_squircle_geometry(&engine.d2d_factory, 10.0, 12.0, 200.0, 30.0, 15.0).is_some());
        assert!(create_squircle_geometry(&engine.d2d_factory, 4.0, 4.0, 64.0, 28.0, 10.0).is_some());
        assert!(create_squircle_geometry(&engine.d2d_factory, 0.0, 0.0, 0.5, 20.0, 4.0).is_none());
        assert!(create_squircle_geometry(&engine.d2d_factory, 0.0, 0.0, 20.0, 20.0, 0.1).is_none());
    }

    #[test]
    fn decode_wallpaper_scaled_bgra_caches_by_file_signature_and_invalidates_on_change() {
        let _com = crate::test_support::ComStaTestGuard::new();
        let dir = crate::test_support::TempTestDir::new("batten_wp_cache");
        let path = dir.path().join("wall.bmp");

        let make_bmp = |b: u8, g: u8, r: u8| -> Vec<u8> {
            let mut bmp = Vec::with_capacity(54 + 16);
            // 2x2 32-bit BGRA BMP
            bmp.extend_from_slice(b"BM");
            bmp.extend_from_slice(&(70u32).to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&(54u32).to_le_bytes());
            bmp.extend_from_slice(&(40u32).to_le_bytes());
            bmp.extend_from_slice(&(2i32).to_le_bytes());
            bmp.extend_from_slice(&(2i32).to_le_bytes());
            bmp.extend_from_slice(&(1u16).to_le_bytes());
            bmp.extend_from_slice(&(32u16).to_le_bytes());
            bmp.extend_from_slice(&[0u8; 24]);
            for _ in 0..4 {
                bmp.extend_from_slice(&[b, g, r, 255]);
            }
            bmp
        };

        std::fs::write(&path, make_bmp(10, 20, 220)).unwrap();
        let path_str = path.to_string_lossy().into_owned();
        let (px1, w1, h1) = decode_wallpaper_scaled_bgra(&path_str, 64, 36).expect("decode first");
        assert_eq!((w1, h1), (2, 2));
        assert_eq!(px1[2], 220);

        let (px2, w2, h2) = decode_wallpaper_scaled_bgra(&path_str, 64, 36).expect("cache hit");
        assert_eq!((w2, h2), (2, 2));
        assert_eq!(px2, px1);

        // Append trailing padding byte + change pixel color so file_len differs immediately
        let mut updated = make_bmp(240, 15, 5);
        updated.push(0);
        std::fs::write(&path, updated).unwrap();
        let (px3, _, _) = decode_wallpaper_scaled_bgra(&path_str, 64, 36).expect("decode after update");
        assert_eq!(px3[0], 240);
        assert_eq!(px3[2], 5);

        clear_render_thread_caches();
    }

    fn make_pixels(specs: &[(usize, [u8; 4])]) -> Vec<u8> {
        let total: usize = specs.iter().map(|&(cnt, _)| cnt * 4).sum();
        let mut out = Vec::with_capacity(total);
        for &(cnt, px) in specs {
            for _ in 0..cnt {
                out.extend_from_slice(&px);
            }
        }
        out
    }

    fn make_rounded_tile_32x32(
        tile_bgra: [u8; 4],
        logo_range: std::ops::Range<u32>,
        logo_bgra: [u8; 4],
    ) -> Vec<u8> {
        let mut px = vec![0u8; 32 * 32 * 4];
        for y in 2..30 {
            for x in 2..30 {
                if (x <= 3 || x >= 28) && (y <= 3 || y >= 28) {
                    continue;
                }
                let logo = logo_range.contains(&x) && logo_range.contains(&y);
                let i = ((y * 32 + x) as usize) * 4;
                px[i..i + 4].copy_from_slice(&if logo { logo_bgra } else { tile_bgra });
            }
        }
        px
    }

    #[test]
    fn adapt_monochrome_contrast_preserves_badges_and_adapts_mid_grays() {
        // Pure white on light -> dark; on dark -> untouched
        let mut white_light = make_pixels(&[(16, [255, 255, 255, 255])]);
        adapt_monochrome_contrast_for_theme(&mut white_light, false);
        assert!(white_light[0] < 60 && white_light[2] < 60);
        let mut white_dark = make_pixels(&[(16, [255, 255, 255, 255])]);
        adapt_monochrome_contrast_for_theme(&mut white_dark, true);
        assert_eq!(&white_dark[..4], &[255, 255, 255, 255]);

        // Pure black on dark -> light; on light -> untouched
        let mut black_dark = make_pixels(&[(16, [0, 0, 0, 255])]);
        adapt_monochrome_contrast_for_theme(&mut black_dark, true);
        assert!(black_dark[0] > 210 && black_dark[2] > 210);
        let mut black_light = make_pixels(&[(16, [0, 0, 0, 255])]);
        adapt_monochrome_contrast_for_theme(&mut black_light, false);
        assert_eq!(&black_light[..4], &[0, 0, 0, 255]);

        // Mid-light gray (#C0C0C0) on light -> dark; mid-dark gray (#3C3C3C) on dark -> light
        let mut gray_light = make_pixels(&[(16, [0xC0, 0xC0, 0xC0, 255])]);
        adapt_monochrome_contrast_for_theme(&mut gray_light, false);
        assert!(gray_light[2] < 100);
        let mut gray_dark = make_pixels(&[(16, [0x3C, 0x3C, 0x3C, 255])]);
        adapt_monochrome_contrast_for_theme(&mut gray_dark, true);
        assert!(gray_dark[2] > 180);

        // Monochrome white icon with ~18% red badge (#FF2020) on light: body inverts, badge stays red
        let mut white_badge = make_pixels(&[
            (82, [250, 250, 250, 255]),
            (18, [0x20, 0x20, 0xFF, 255]),
        ]);
        adapt_monochrome_contrast_for_theme(&mut white_badge, false);
        assert!(white_badge[2] < 90, "white body should invert to dark");
        let badge_off = 82 * 4;
        assert!(
            white_badge[badge_off + 2] > 200 && white_badge[badge_off + 1] < 60 && white_badge[badge_off] < 60,
            "red badge must stay strongly red"
        );

        // Monochrome black icon with ~15% green badge (#20E040) on dark: body inverts, badge stays green
        let mut black_badge = make_pixels(&[
            (85, [15, 15, 15, 255]),
            (15, [0x40, 0xE0, 0x20, 255]),
        ]);
        adapt_monochrome_contrast_for_theme(&mut black_badge, true);
        assert!(black_badge[2] > 180, "black body should invert to light");
        let g_off = 85 * 4;
        assert!(
            black_badge[g_off + 1] > 200 && black_badge[g_off + 2] < 60,
            "green badge must stay green"
        );

        // Two-tone neutral badge (white box + black silhouette) stays untouched in both modes
        let two_tone = make_pixels(&[(12, [255, 255, 255, 255]), (12, [0, 0, 0, 255])]);
        let mut tt_l = two_tone.clone();
        adapt_monochrome_contrast_for_theme(&mut tt_l, false);
        assert_eq!(tt_l, two_tone);
        let mut tt_d = two_tone.clone();
        adapt_monochrome_contrast_for_theme(&mut tt_d, true);
        assert_eq!(tt_d, two_tone);

        // Multicolor icon (50% blue + 50% orange) stays untouched
        let multi = make_pixels(&[(12, [240, 120, 20, 255]), (12, [20, 140, 250, 255])]);
        let mut multi_l = multi.clone();
        adapt_monochrome_contrast_for_theme(&mut multi_l, false);
        assert_eq!(multi_l, multi);
    }

    #[test]
    fn adapt_monochrome_contrast_handles_soft_drop_shadows_and_light_gray_icons() {
        let mut out = make_pixels(&[(80, [250, 250, 250, 255]), (20, [0, 0, 0, 90])]);
        adapt_monochrome_contrast_for_theme(&mut out, false);
        assert!(out[2] < 70, "white body with soft shadow should invert to dark on light bg, got {}", out[2]);
        let shadow_off = 80 * 4;
        assert!(
            out[shadow_off + 2] < 120,
            "soft dark shadow must not invert to bright white halo, got {}",
            out[shadow_off + 2]
        );

        let mut light_gray = make_pixels(&[(24, [180, 180, 180, 255])]);
        adapt_monochrome_contrast_for_theme(&mut light_gray, false);
        assert!(light_gray[2] < 110, "light gray icon should darken on light bg, got {}", light_gray[2]);

        let mut dark_gray = make_pixels(&[(24, [76, 76, 76, 255])]);
        adapt_monochrome_contrast_for_theme(&mut dark_gray, true);
        assert!(dark_gray[2] > 175, "dark gray icon should lighten on dark bg, got {}", dark_gray[2]);

        let outlined = make_pixels(&[(80, [255, 255, 255, 255]), (20, [0, 0, 0, 255])]);
        for dark in [false, true] {
            let mut buf = outlined.clone();
            adapt_monochrome_contrast_for_theme(&mut buf, dark);
            assert_eq!(buf, outlined);
        }
    }

    #[test]
    fn liquid_glass_blur_ramp_and_adaptive_dark_flyout_polarity_work() {
        assert_eq!(compute_glass_backdrop_opacity(BackdropMaterial::LiquidGlass, 0.0), 0.0);
        assert!(compute_glass_backdrop_opacity(BackdropMaterial::LiquidGlass, 0.05) < 0.12);
        assert!(compute_glass_backdrop_opacity(BackdropMaterial::LiquidGlass, 0.05) > 0.01);
        assert!((compute_glass_backdrop_opacity(BackdropMaterial::LiquidGlass, 0.30) - 1.0).abs() < 1e-4);
        assert!((compute_glass_backdrop_opacity(BackdropMaterial::LiquidGlass, 0.45) - 1.0).abs() < 1e-4);

        let dark_sat = compute_popup_glass_vibrancy_saturation(BackdropMaterial::LiquidGlass, 0.80, true, true);
        let light_sat = compute_popup_glass_vibrancy_saturation(BackdropMaterial::LiquidGlass, 0.80, true, false);
        assert!(dark_sat > 1.25 && dark_sat > light_sat);

        let mut cfg = Config {
            theme_mode: crate::config::ThemeMode::Light,
            material: BackdropMaterial::LiquidGlass,
            glass_opacity: 0.05,
            glass_blur: 0.45,
            flyout_material_independent: false,
            ..Config::default()
        };

        let adapt_dark = resolve_flyout_dark_mode(&cfg, Some(0.22));
        assert!(adapt_dark, "light low-opacity liquid glass over dark backdrop must adapt to dark polarity");
        let pal_adapted = ThemePalette::for_flyout_with_dark(&cfg, adapt_dark);
        assert!(pal_adapted.flyout_tint.r < 0.15 && pal_adapted.flyout_tint.b < 0.20);
        assert!(pal_adapted.text_primary.r > 0.90);
        assert!(pal_adapted.card_bg.a < 0.15, "dark glass cards must stay translucent frosted glass");

        // Over bright window in light mode: stays light
        assert!(!resolve_flyout_dark_mode(&cfg, Some(0.92)));

        // High glass opacity in light mode over dark wallpaper: stays light frosted glass
        cfg.glass_opacity = 0.70;
        assert!(!resolve_flyout_dark_mode(&cfg, Some(0.15)));

        // Non-glass materials never flip polarity automatically
        cfg.glass_opacity = 0.05;
        cfg.material = BackdropMaterial::Solid;
        assert!(!resolve_flyout_dark_mode(&cfg, Some(0.10)));
        cfg.material = BackdropMaterial::Mica;
        assert!(!resolve_flyout_dark_mode(&cfg, Some(0.10)));

        // Explicit dark theme stays dark even over bright backdrop
        cfg.theme_mode = crate::config::ThemeMode::Dark;
        cfg.material = BackdropMaterial::LiquidGlass;
        assert!(resolve_flyout_dark_mode(&cfg, Some(0.95)));
    }

    #[test]
    fn adapt_monochrome_contrast_preserves_filled_app_tiles_with_colored_logos() {
        for (tile_bgra, logo_range, logo_bgra, dark, msg) in [
            ([255, 255, 255, 255], 10..21, [210, 120, 30, 255], false, "white rounded tile with blue logo must not invert on light"),
            ([246, 242, 238, 255], 8..22, [220, 130, 35, 255], false, "ice-white tile with blue artwork must not invert on light"),
            ([29, 19, 15, 255], 8..23, [144, 224, 80, 255], true, "dark navy rounded tile with green glyph must not invert on dark"),
        ] {
            let orig = make_rounded_tile_32x32(tile_bgra, logo_range, logo_bgra);
            let mut px = orig.clone();
            adapt_monochrome_contrast_for_theme_sized(&mut px, 32, 32, dark);
            assert_eq!(px, orig, "{msg}");
        }

        let mut px = vec![0u8; 32 * 32 * 4];
        let set_px = |buf: &mut [u8], x: u32, y: u32, bgra: [u8; 4]| {
            let i = ((y * 32 + x) as usize) * 4;
            buf[i..i + 4].copy_from_slice(&bgra);
        };

        // 4. Sparse white cross glyph (~30% bbox fill) + ~12% red corner badge on light -> still inverts glyph!
        for y in 4..28 {
            for x in 4..28 {
                if (14..18).contains(&x) || (14..18).contains(&y) {
                    set_px(&mut px, x, y, [252, 252, 252, 255]);
                }
            }
        }
        for y in 22..27 {
            for x in 22..27 {
                set_px(&mut px, x, y, [32, 32, 240, 255]);
            }
        }
        adapt_monochrome_contrast_for_theme_sized(&mut px, 32, 32, false);
        let glyph_off = ((16 * 32 + 6) as usize) * 4;
        let badge_off = ((24 * 32 + 24) as usize) * 4;
        assert!(px[glyph_off + 2] < 70, "sparse white glyph with red dot should invert to dark");
        assert!(
            px[badge_off + 2] > 200 && px[badge_off] < 60,
            "red corner badge must remain red"
        );

        // 5. Pure solid white square (0% colored) on light -> still inverts to dark!
        px.fill(0);
        for y in 4..28 {
            for x in 4..28 {
                set_px(&mut px, x, y, [255, 255, 255, 255]);
            }
        }
        adapt_monochrome_contrast_for_theme_sized(&mut px, 32, 32, false);
        let solid_off = ((16 * 32 + 16) as usize) * 4;
        assert!(px[solid_off + 2] < 70, "pure monochrome white square should still invert on light");
    }
