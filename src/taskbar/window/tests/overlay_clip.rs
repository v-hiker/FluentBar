use super::*;

#[test]
fn overlay_clip_region_clips_bar_when_resting_even_with_magnification() {
    // 4K 200% DPI Bottom Windows11 48 DIP bar (96px bar + 112px overflow = 208px overlay)
    let resting = compute_overlay_clip_rect(
        BarStyle::Windows11,
        BarEdge::Bottom,
        0,
        2064,
        3840,
        96,
        0,
        1952,
        3840,
        208,
        2.0,
        false,
    );
    assert_eq!(
        resting,
        Some(RECT {
            left: 0,
            top: 112,
            right: 3840,
            bottom: 208,
        })
    );
    assert_eq!(
        compute_overlay_clip_rect(
            BarStyle::Windows11,
            BarEdge::Bottom,
            0,
            2064,
            3840,
            96,
            0,
            1952,
            3840,
            208,
            2.0,
            true,
        ),
        None
    );
    // FloatingDock retains shadow padding (14*2=28px) while clipping the 112px overflow headroom
    let dock_resting = compute_overlay_clip_rect(
        BarStyle::FloatingDock,
        BarEdge::Bottom,
        100,
        2048,
        1200,
        96,
        72,
        1936,
        1256,
        236,
        2.0,
        false,
    );
    assert_eq!(
        dock_resting,
        Some(RECT {
            left: 0,
            top: 84,
            right: 1256,
            bottom: 236,
        })
    );
}

#[test]
fn overlay_z_order_clamp_keeps_host_below_proxy_anchor() {
    let anchor = 0x2000isize;
    let overlay = 0x1000isize;
    assert!(should_clamp_overlay_insert_after(0, 0, anchor, overlay, false, true));
    assert!(should_clamp_overlay_insert_after(
        HWND_TOP.0 as isize,
        0,
        anchor,
        overlay,
        false,
        true
    ));
    assert!(should_clamp_overlay_insert_after(
        HWND_TOPMOST.0 as isize,
        0,
        anchor,
        overlay,
        false,
        true
    ));
    assert!(should_clamp_overlay_insert_after(
        0x3000,
        0,
        anchor,
        overlay,
        true,
        true
    ));
    assert!(!should_clamp_overlay_insert_after(
        0x3000,
        0,
        anchor,
        overlay,
        false,
        true
    ));
    assert!(!should_clamp_overlay_insert_after(
        HWND_BOTTOM.0 as isize,
        0,
        anchor,
        overlay,
        false,
        true
    ));
    assert!(!should_clamp_overlay_insert_after(
        HWND_NOTOPMOST.0 as isize,
        0,
        anchor,
        overlay,
        false,
        true
    ));
    assert!(!should_clamp_overlay_insert_after(
        HWND_TOPMOST.0 as isize,
        SWP_NOZORDER.0,
        anchor,
        overlay,
        false,
        true
    ));
    assert!(!should_clamp_overlay_insert_after(
        HWND_TOPMOST.0 as isize,
        SWP_HIDEWINDOW.0,
        anchor,
        overlay,
        false,
        true
    ));
    assert!(!should_clamp_overlay_insert_after(
        anchor,
        0,
        anchor,
        overlay,
        true,
        true
    ));
    // When overlay lost WS_EX_TOPMOST, allow HWND_TOPMOST promotion while still clamping others.
    assert!(!should_clamp_overlay_insert_after(
        HWND_TOPMOST.0 as isize,
        0,
        anchor,
        overlay,
        false,
        false
    ));
    assert!(should_clamp_overlay_insert_after(
        0,
        0,
        anchor,
        overlay,
        false,
        false
    ));
    assert!(should_clamp_overlay_insert_after(
        HWND_TOP.0 as isize,
        0,
        anchor,
        overlay,
        false,
        false
    ));
    assert!(should_clamp_overlay_insert_after(
        0x3000,
        0,
        anchor,
        overlay,
        true,
        false
    ));
}

#[test]
fn pure_visual_config_change_filter_is_exact() {
    let base = Config::default();
    let mut visual = base.clone();
    visual.material = BackdropMaterial::LiquidGlass;
    visual.glass_opacity = 0.0;
    visual.glass_blur = 0.92;
    visual.glass_refraction = 0.15;
    visual.glass_tint = crate::config::GlassTintPreset::CoolBlue;
    visual.liquid_specular = !base.liquid_specular;
    visual.mica_tint_strength = 0.62;
    visual.solid_color_preset = crate::config::SolidColorPreset::Midnight;
    visual.dock_shadow_strength = 0.85;
    visual.dock_highlight_strength = 0.25;
    assert!(super::is_pure_visual_config_change(&base, &visual));

    let mut geo = base.clone();
    geo.bar_height = base.bar_height + 4;
    assert!(!super::is_pure_visual_config_change(&base, &geo));

    let mut style = base.clone();
    style.bar_style = BarStyle::FloatingDock;
    assert!(!super::is_pure_visual_config_change(&base, &style));

    let mut align = base.clone();
    align.icon_align = IconAlign::Left;
    assert!(!super::is_pure_visual_config_change(&base, &align));
}

#[test]
fn overlay_wndproc_forwards_ime_updated_and_fg_messages() {
    assert!(should_forward_overlay_wndproc_message(WM_APP_IME_UPDATED, 0, 0));
    assert!(should_forward_overlay_wndproc_message(WM_APP_FG_CHANGED, 0, 0));
    assert!(should_forward_overlay_wndproc_message(WM_APP_FS_STATE_HINT, 0, 0));
    assert!(should_forward_overlay_wndproc_message(WM_APP_DEFERRED_REBUILD, 0, 0));
    assert!(should_forward_overlay_wndproc_message(WM_APP_BACKDROP_LUMA_READY, 0, 0));
    assert!(should_forward_overlay_wndproc_message(WM_APP_SHELL_NOTIFY, 0, 0));
    assert!(should_forward_overlay_wndproc_message(WM_APP_PINNED_DIR_CHANGED, 0, 0));
    assert!(should_forward_overlay_wndproc_message(crate::taskbar::WM_APP_ICON_CACHE_READY, 0, 0));
    assert!(!should_forward_overlay_wndproc_message(WM_APP + 99, 0, 0));
}

#[test]
fn control_plate_style_adapts_by_material_theme_and_segment_luminance() {
    let dark_seg = compute_control_plate_style(
        BarStyle::Windows11,
        BackdropMaterial::LiquidGlass,
        false,
        Some(0.15),
    );
    let light_seg = compute_control_plate_style(
        BarStyle::Windows11,
        BackdropMaterial::LiquidGlass,
        false,
        Some(0.85),
    );
    // Dark wallpaper segment uses luminous white specular rim; light segment uses frosted card + dark rim.
    assert!(dark_seg.hover_border.r > 0.9 && dark_seg.hover_fill.a < 0.2);
    assert!(light_seg.hover_fill.a > 0.45 && light_seg.hover_border.r < 0.1);

    // Solid material follows light/dark theme cleanly, unaffected by wallpaper segment luma.
    let solid_light = compute_control_plate_style(
        BarStyle::Windows11,
        BackdropMaterial::Solid,
        false,
        Some(0.10),
    );
    let solid_dark = compute_control_plate_style(
        BarStyle::Windows11,
        BackdropMaterial::Solid,
        true,
        Some(0.90),
    );
    assert!(solid_light.hover_fill.r < 0.1);
    assert!(solid_dark.hover_fill.r > 0.9);

    // Mica light mode elevates with crisp light card + dark hairline border.
    let mica_light = compute_control_plate_style(
        BarStyle::Windows11,
        BackdropMaterial::Mica,
        false,
        None,
    );
    assert!(mica_light.hover_fill.r > 0.9 && mica_light.hover_fill.a > 0.6);
    assert!(mica_light.hover_border.r < 0.1 && mica_light.hover_border.a > 0.05);
}

#[test]
fn bar_ink_palette_adapts_to_dark_glass_and_respects_hysteresis() {
    // Light theme + LiquidGlass over black or mid-dark gray backdrop -> light ink (dark_backdrop=true)
    let dark_bg_ink = compute_bar_ink_palette(
        BackdropMaterial::LiquidGlass,
        false,
        Some(0.08),
        false,
    );
    assert!(dark_bg_ink.dark_backdrop);
    assert!(dark_bg_ink.text_primary.r > 0.9);
    assert!(dark_bg_ink.border.r > 0.9);

    let gray_bg_ink = compute_bar_ink_palette(
        BackdropMaterial::LiquidGlass,
        false,
        Some(0.45),
        false,
    );
    assert!(gray_bg_ink.dark_backdrop);
    assert!(gray_bg_ink.text_primary.r > 0.9);

    // Light theme + LiquidGlass over bright backdrop -> dark ink (dark_backdrop=false)
    let light_bg_ink = compute_bar_ink_palette(
        BackdropMaterial::LiquidGlass,
        false,
        Some(0.88),
        true,
    );
    assert!(!light_bg_ink.dark_backdrop);
    assert!(light_bg_ink.text_primary.r < 0.2);

    // Deadband hysteresis (0.50..=0.58) preserves previous polarity
    assert!(resolve_bar_dark_backdrop(BackdropMaterial::LiquidGlass, false, Some(0.54), true));
    assert!(!resolve_bar_dark_backdrop(BackdropMaterial::LiquidGlass, false, Some(0.54), false));

    // Solid material strictly follows theme_dark regardless of sampled luminance
    assert!(!resolve_bar_dark_backdrop(BackdropMaterial::Solid, false, Some(0.05), true));
    assert!(resolve_bar_dark_backdrop(BackdropMaterial::Solid, true, Some(0.95), false));
}

#[test]
fn backdrop_strip_redraws_on_visible_drift_or_contrast_threshold_crossings() {
    assert!(!backdrop_strip_changed(&[0.10, 0.90], &[0.10, 0.90], 0.0, 0.0));
    assert!(!backdrop_strip_changed(&[0.52], &[0.54], 0.0, 0.0));
    assert!(backdrop_strip_changed(&[0.52], &[0.57], 0.0, 0.0));
    assert!(backdrop_strip_changed(&[0.51], &[0.49], 0.0, 0.0));
    assert!(backdrop_strip_changed(&[0.57], &[0.59], 0.0, 0.0));
    assert!(!backdrop_strip_changed(&[0.57], &[0.59], 0.0, 0.5));
}

#[test]
fn bar_segment_dark_strip_keeps_mid_dark_glass_coherent_and_preserves_true_splits() {
    const N: usize = crate::render::LIVE_BAR_LUMA_COLS;

    // 1. Screenshot reproduction: Light theme (prev=false) over mid-dark gray glass [0.42..0.48]
    // must keep all right-side controls (monitor, chevron, IME, QS, clock, bell) white.
    let mut gray_strip = [0.43f32; N];
    for (i, v) in gray_strip.iter_mut().enumerate().skip(20) {
        *v = match i {
            25 => 0.46,
            26 => 0.48,
            27 => 0.45,
            30 | 31 => 0.44,
            _ => 0.43,
        };
    }
    let prev_light = [false; N];
    let resolved_gray = resolve_bar_segment_dark_strip(
        BackdropMaterial::LiquidGlass,
        false,
        Some(&gray_strip),
        &prev_light,
    );
    assert!(resolved_gray.iter().all(|&d| d), "expected all columns dark_backdrop=true: {resolved_gray:?}");

    // 2. Boundary propagation: dark-leaning glass (0.48) next to deadband (0.51..0.52)
    // must propagate white ink across adjacent controls instead of splitting white + black.
    let mut boundary_strip = [0.48f32; N];
    for v in boundary_strip.iter_mut().skip(25) {
        *v = 0.52;
    }
    let resolved_boundary = resolve_bar_segment_dark_strip(
        BackdropMaterial::LiquidGlass,
        false,
        Some(&boundary_strip),
        &prev_light,
    );
    assert!(resolved_boundary[20..].iter().all(|&d| d), "expected coherent propagation across deadband: {resolved_boundary:?}");

    // 3. Stale split prev_dark history over a uniform deadband strip (0.53) must unify.
    let uniform_mid = [0.53f32; N];
    let mut stale_split = [false; N];
    stale_split[..20].fill(true);
    let resolved_unified = resolve_bar_segment_dark_strip(
        BackdropMaterial::LiquidGlass,
        false,
        Some(&uniform_mid),
        &stale_split,
    );
    assert!(
        resolved_unified.iter().all(|&d| d == resolved_unified[0]),
        "expected uniform mid-gray strip to unify polarity: {resolved_unified:?}"
    );

    // 4. Genuine split (dark left half 0.08, bright right half 0.90) must stay split.
    let mut split_strip = [0.08f32; N];
    split_strip[16..].fill(0.90);
    let resolved_split = resolve_bar_segment_dark_strip(
        BackdropMaterial::LiquidGlass,
        false,
        Some(&split_strip),
        &prev_light,
    );
    assert!(sample_segment_dark_backdrop(&resolved_split, Some(&split_strip), BackdropMaterial::LiquidGlass, false, 0.05, 0.35));
    assert!(!sample_segment_dark_backdrop(&resolved_split, Some(&split_strip), BackdropMaterial::LiquidGlass, false, 0.65, 0.95));

    // 5. Isolated 1-column spike inside a uniform dark-gray strip must not flip that column.
    let mut spike_strip = [0.45f32; N];
    spike_strip[26] = 0.85;
    let resolved_spike = resolve_bar_segment_dark_strip(
        BackdropMaterial::LiquidGlass,
        false,
        Some(&spike_strip),
        &prev_light,
    );
    assert!(resolved_spike[26], "expected isolated 1-column spike to be smoothed out: {resolved_spike:?}");
}

#[test]
fn live_bar_sample_rect_avoids_borders_controls_and_dock_corners() {
    let win11 = compute_live_bar_sample_rect(0, 2064, 3840, 96, 2.0, BarEdge::Bottom, BarStyle::Windows11, 24.0)
        .expect("valid win11 sample rect");
    assert!(win11.0 >= 4 && win11.2 <= 3832);
    // Strip sits on bottom screen-edge glass margin (2064 + 92..95), below running dots and away from top window blur bleed
    assert!(win11.1 >= 2064 + 92 && win11.1 + win11.3 <= 2064 + 95);

    let dock_top = compute_live_bar_sample_rect(400, 12, 1000, 96, 2.0, BarEdge::Top, BarStyle::FloatingDock, 24.0)
        .expect("valid dock sample rect");
    assert!(dock_top.0 > 420 && dock_top.2 < 960);
    // On top edge, strip sits on top screen-edge glass margin (12 + 1..4), above top running dots and away from bottom blur bleed
    assert!(dock_top.1 >= 12 + 1 && dock_top.1 + dock_top.3 <= 12 + 4);
}

#[test]
fn overlay_clip_rects_ignores_in_bar_bounce_and_tightly_bounds_protrusions() {
    let base_rc = compute_overlay_clip_rect(
        BarStyle::Windows11,
        BarEdge::Bottom,
        0,
        2064,
        3840,
        96,
        0,
        1936,
        3840,
        224,
        2.0,
        false,
    )
    .expect("base clip rect");
    assert_eq!(
        base_rc,
        RECT {
            left: 0,
            top: 128,
            right: 3840,
            bottom: 224,
        }
    );

    // A notification icon bounce staying inside the 48 DIP bar (bar_top = 64 DIP) adds zero protrusions
    let in_bar_bounce = D2D_RECT_F {
        left: 300.0,
        top: 66.0,
        right: 328.0,
        bottom: 94.0,
    };
    assert_eq!(
        collect_protruding_rect(base_rc, in_bar_bounce, 2.0, 2.0, 3840, 224),
        None
    );
    let idle_only = compute_overlay_clip_rects(Some(base_rc), &[], &[], 3840, 224).unwrap();
    assert_eq!(idle_only, vec![base_rc]);

    // Magnified icon around x=400 DIP + tooltip around x=1800 DIP yield tight rects, leaving x=1200 y=40 click-through
    let mag_icon = collect_protruding_rect(
        base_rc,
        D2D_RECT_F {
            left: 380.0,
            top: 40.0,
            right: 440.0,
            bottom: 100.0,
        },
        2.0,
        2.0,
        3840,
        224,
    )
    .expect("magnified icon protrudes");
    let tip = collect_protruding_rect(
        base_rc,
        D2D_RECT_F {
            left: 1740.0,
            top: 32.0,
            right: 1860.0,
            bottom: 63.0,
        },
        2.0,
        2.0,
        3840,
        224,
    )
    .expect("tooltip protrudes");
    let region = compute_overlay_clip_rects(Some(base_rc), &[mag_icon], &[tip], 3840, 224)
        .expect("multi-rect clip region");
    assert_eq!(region.len(), 3);
    let point_in_region = |x: i32, y: i32| {
        region
            .iter()
            .any(|rc| x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom)
    };
    assert!(!point_in_region(1200, 40));
    assert!(point_in_region(820, 100));
    assert!(point_in_region(3550, 90));
}

#[test]
fn plan_overlay_clip_region_avoids_churn_during_hover_and_tightens_on_leave() {
    let base_rc = RECT {
        left: 0,
        top: 128,
        right: 3840,
        bottom: 224,
    };
    let lane_px = Some((600, 2600));
    let mag1 = RECT {
        left: 900,
        top: 48,
        right: 1020,
        bottom: 132,
    };
    let mag2 = RECT {
        left: 1120,
        top: 32,
        right: 1260,
        bottom: 132,
    };

    // 1. Entering hover with a protruding icon expands once to the app-lane headroom envelope.
    let (applied, was_env) = plan_overlay_clip_region(
        Some(&Some(vec![base_rc])),
        false,
        Some(base_rc),
        &[mag1],
        &[],
        lane_px,
        BarEdge::Bottom,
        3840,
        224,
        true,
    )
    .expect("hover entry should expand once");
    assert!(was_env);
    let applied_opt = Some(applied);

    // 2. Subsequent hover frames with growing/moving icons inside the app lane require zero SetWindowRgn calls.
    assert!(
        plan_overlay_clip_region(
            applied_opt.as_ref(),
            was_env,
            Some(base_rc),
            &[mag2],
            &[],
            lane_px,
            BarEdge::Bottom,
            3840,
            224,
            true,
        )
        .is_none()
    );

    // 3. Leaving hover while icons are still shrinking back tightens immediately to leave unrelated headroom click-through.
    let (tightened, tight_env) = plan_overlay_clip_region(
        applied_opt.as_ref(),
        was_env,
        Some(base_rc),
        &[mag2],
        &[],
        lane_px,
        BarEdge::Bottom,
        3840,
        224,
        false,
    )
    .expect("mouse leave should tighten immediately");
    assert!(!tight_env);
    let tight_rects = tightened.as_ref().unwrap();
    assert!(!tight_rects.iter().any(|r| 700 >= r.left && 700 < r.right && 40 >= r.top && 40 < r.bottom));

    // 4. Shrinking inside the tightened padded rect requires zero further SetWindowRgn calls.
    let smaller = RECT {
        left: 1130,
        top: 72,
        right: 1250,
        bottom: 132,
    };
    assert!(
        plan_overlay_clip_region(
            Some(&tightened),
            tight_env,
            Some(base_rc),
            &[smaller],
            &[],
            lane_px,
            BarEdge::Bottom,
            3840,
            224,
            false,
        )
        .is_none()
    );

    // 5. Settled idle tightens to [base_rc] once and then stays quiet.
    let (idle, idle_env) = plan_overlay_clip_region(
        Some(&tightened),
        tight_env,
        Some(base_rc),
        &[],
        &[],
        lane_px,
        BarEdge::Bottom,
        3840,
        224,
        false,
    )
    .expect("settle should restore base clip rect");
    assert!(!idle_env);
    assert_eq!(idle.as_deref(), Some(&[base_rc][..]));
    assert!(
        plan_overlay_clip_region(
            Some(&idle),
            idle_env,
            Some(base_rc),
            &[],
            &[],
            lane_px,
            BarEdge::Bottom,
            3840,
            224,
            false,
        )
        .is_none()
    );
}

#[test]
fn overlay_clip_region_expands_before_present_and_tightens_after() {
    let base_rc = RECT {
        left: 0,
        top: 128,
        right: 3840,
        bottom: 224,
    };
    let env_rc = RECT {
        left: 600,
        top: 0,
        right: 2600,
        bottom: 224,
    };
    let icon_inside_env = RECT {
        left: 900,
        top: 40,
        right: 1020,
        bottom: 132,
    };
    let tip_outside_env = RECT {
        left: 3000,
        top: 32,
        right: 3260,
        bottom: 84,
    };

    assert!(overlay_clip_region_needs_expand_before_present(
        None,
        Some(base_rc),
        &[],
        &[],
        3840,
        224,
    ));
    assert!(!overlay_clip_region_needs_expand_before_present(
        Some(&None),
        Some(base_rc),
        &[icon_inside_env],
        &[],
        3840,
        224,
    ));
    assert!(!overlay_clip_region_needs_expand_before_present(
        Some(&Some(vec![base_rc])),
        Some(base_rc),
        &[],
        &[],
        3840,
        224,
    ));
    assert!(overlay_clip_region_needs_expand_before_present(
        Some(&Some(vec![base_rc])),
        Some(base_rc),
        &[icon_inside_env],
        &[],
        3840,
        224,
    ));
    assert!(!overlay_clip_region_needs_expand_before_present(
        Some(&Some(vec![base_rc, env_rc])),
        Some(base_rc),
        &[icon_inside_env],
        &[],
        3840,
        224,
    ));
    assert!(overlay_clip_region_needs_expand_before_present(
        Some(&Some(vec![base_rc, env_rc])),
        Some(base_rc),
        &[icon_inside_env],
        &[tip_outside_env],
        3840,
        224,
    ));
    assert!(!overlay_clip_region_needs_expand_before_present(
        Some(&Some(vec![base_rc, env_rc])),
        Some(base_rc),
        &[],
        &[],
        3840,
        224,
    ));
}

#[test]
fn overlay_wndproc_forwards_dwm_composition_changed() {
    assert!(should_forward_overlay_wndproc_message(
        WM_DWMCOMPOSITIONCHANGED_MSG,
        0,
        0,
    ));
}

