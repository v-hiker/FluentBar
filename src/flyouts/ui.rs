use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;

use crate::render::{
    draw_animated_chevron, draw_text, draw_text_clipped, fill_round_rect, stroke_round_rect,
    HitRect, RenderEngine, Rgba, ThemePalette,
};

pub const RADIUS_CARD: f32 = 10.0;
pub const RADIUS_CONTROL: f32 = 8.0;
pub const RADIUS_PILL: f32 = 7.0;
pub const RADIUS_INNER: f32 = 6.0;

#[inline]
pub fn card_fill(pal: &ThemePalette, _dark: bool, hovered: bool, pressed: bool) -> Rgba {
    let dark = pal.is_dark();
    if dark {
        if pressed {
            pal.card_active
        } else if hovered {
            pal.card_hover
        } else {
            pal.card_bg
        }
    } else if pressed {
        Rgba::new(255, 255, 255, 0.94)
    } else if hovered {
        Rgba::new(255, 255, 255, 0.86)
    } else {
        pal.card_bg
    }
}

#[inline]
pub fn card_border(pal: &ThemePalette, _dark: bool, hovered: bool) -> Rgba {
    let dark = pal.is_dark();
    if hovered {
        if dark {
            Rgba::new(255, 255, 255, 0.18)
        } else {
            Rgba::new(15, 23, 42, 0.16)
        }
    } else {
        pal.border
    }
}

#[inline]
pub fn selection_surface(pal: &ThemePalette, _dark: bool, hovered: bool) -> (Rgba, Rgba) {
    let dark = pal.is_dark();
    let bg = if dark {
        Rgba::lerp(pal.card_active, pal.accent, if hovered { 0.14 } else { 0.08 })
    } else {
        let base = Rgba::new(255, 255, 255, if hovered { 0.92 } else { 0.86 });
        Rgba::lerp(base, pal.accent, 0.055)
    };
    let border = pal.accent.with_alpha(match (dark, hovered) {
        (true, true) => 0.44,
        (true, false) => 0.30,
        (false, true) => 0.34,
        (false, false) => 0.22,
    });
    (bg, border)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_ghost_btn_bg(
    dc: &ID2D1DeviceContext,
    rect: HitRect,
    radius: f32,
    active: bool,
    hovered: bool,
    pressed: bool,
    pal: &ThemePalette,
    _dark: bool,
) {
    let dark = pal.is_dark();
    if active {
        let bg = if pressed {
            Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.14)
        } else if hovered {
            Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.12)
        } else {
            pal.accent
        };
        fill_round_rect(dc, rect.x, rect.y, rect.w, rect.h, radius, bg);
        stroke_round_rect(
            dc,
            rect.x + 0.5,
            rect.y + 0.5,
            (rect.w - 1.0).max(1.0),
            (rect.h - 1.0).max(1.0),
            (radius - 0.5).max(0.0),
            1.0,
            pal.accent_text.with_alpha(0.16),
        );
    } else if pressed {
        fill_round_rect(
            dc,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            card_fill(pal, dark, false, true),
        );
        stroke_round_rect(
            dc,
            rect.x + 0.5,
            rect.y + 0.5,
            (rect.w - 1.0).max(1.0),
            (rect.h - 1.0).max(1.0),
            (radius - 0.5).max(0.0),
            1.0,
            card_border(pal, dark, true),
        );
    } else if hovered {
        let bg = if dark {
            pal.card_hover
        } else {
            Rgba::new(255, 255, 255, 0.74)
        };
        let border = if dark {
            Rgba::new(255, 255, 255, 0.12)
        } else {
            Rgba::new(15, 23, 42, 0.10)
        };
        fill_round_rect(dc, rect.x, rect.y, rect.w, rect.h, radius, bg);
        stroke_round_rect(
            dc,
            rect.x + 0.5,
            rect.y + 0.5,
            (rect.w - 1.0).max(1.0),
            (rect.h - 1.0).max(1.0),
            (radius - 0.5).max(0.0),
            1.0,
            border,
        );
    }
}

#[inline]
pub(crate) fn segmented_thumb_surface(pal: &ThemePalette, _dark: bool) -> (Rgba, Rgba) {
    let dark = pal.is_dark();
    let thumb_bg = if dark {
        Rgba::new(255, 255, 255, 0.19)
    } else {
        Rgba::new(255, 255, 255, 0.95)
    };
    let thumb_border = if dark {
        Rgba::new(255, 255, 255, 0.24)
    } else {
        Rgba::new(15, 23, 42, 0.11)
    };
    (thumb_bg, thumb_border)
}

pub fn draw_segmented_track(
    dc: &ID2D1DeviceContext,
    outer: HitRect,
    thumb_x: f32,
    thumb_w: f32,
    hovered_seg: Option<HitRect>,
    pal: &ThemePalette,
    _dark: bool,
) {
    let dark = pal.is_dark();
    let track_bg = if dark {
        Rgba::new(255, 255, 255, 0.08)
    } else {
        Rgba::new(15, 23, 42, 0.062)
    };
    let track_border = if dark {
        Rgba::new(255, 255, 255, 0.13)
    } else {
        Rgba::new(15, 23, 42, 0.08)
    };
    let outer_r = (outer.h * 0.25).clamp(8.0, 10.0);
    fill_round_rect(dc, outer.x, outer.y, outer.w, outer.h, outer_r, track_bg);
    stroke_round_rect(
        dc,
        outer.x + 0.5,
        outer.y + 0.5,
        (outer.w - 1.0).max(1.0),
        (outer.h - 1.0).max(1.0),
        (outer_r - 0.5).max(1.0),
        1.0,
        track_border,
    );

    if let Some(hr) = hovered_seg {
        let hov_bg = if dark {
            Rgba::new(255, 255, 255, 0.06)
        } else {
            Rgba::new(15, 23, 42, 0.045)
        };
        fill_round_rect(dc, hr.x, hr.y, hr.w, hr.h, 6.5, hov_bg);
    }

    let pad = 3.0;
    let ty = outer.y + pad;
    let th = (outer.h - pad * 2.0).max(12.0);
    let thumb_r = (th * 0.22).clamp(6.0, 7.5);
    let (thumb_bg, thumb_border) = segmented_thumb_surface(pal, dark);
    fill_round_rect(dc, thumb_x, ty, thumb_w, th, thumb_r, thumb_bg);
    stroke_round_rect(
        dc,
        thumb_x + 0.5,
        ty + 0.5,
        (thumb_w - 1.0).max(1.0),
        (th - 1.0).max(1.0),
        (thumb_r - 0.5).max(1.0),
        1.0,
        thumb_border,
    );
}

pub fn draw_segmented_tab_label(
    dc: &ID2D1DeviceContext,
    engine: &RenderEngine,
    rect: HitRect,
    label: &str,
    active: bool,
    pal: &ThemePalette,
) {
    draw_text_clipped(
        dc,
        label,
        if active {
            &engine.fonts.caption_bold_center
        } else {
            &engine.fonts.caption_center
        },
        rect.x + 4.0,
        rect.y,
        (rect.w - 8.0).max(8.0),
        rect.h,
        if active {
            pal.text_primary
        } else {
            pal.text_primary.with_alpha(0.76)
        },
    );
}

pub fn draw_search_box(
    dc: &ID2D1DeviceContext,
    rect: HitRect,
    radius: f32,
    _dark: bool,
    focused: bool,
    hovered: bool,
    pal: &ThemePalette,
) -> Rgba {
    let dark = pal.is_dark();
    let raw_bg = match (focused, hovered, dark) {
        (true, _, true) => Rgba::new(16, 20, 28, 0.72),
        (true, _, false) => Rgba::new(255, 255, 255, 0.97),
        (false, true, true) => Rgba::new(255, 255, 255, 0.125),
        (false, true, false) => Rgba::new(255, 255, 255, 0.84),
        (false, false, true) => Rgba::new(255, 255, 255, 0.085),
        (false, false, false) => Rgba::new(255, 255, 255, 0.72),
    };
    // Match native SearchEdit HWND background by compositing to opaque against flyout_tint.
    let bg = Rgba::lerp(pal.flyout_tint, raw_bg, raw_bg.a).with_alpha(1.0);
    fill_round_rect(dc, rect.x, rect.y, rect.w, rect.h, radius, bg);

    let (border, stroke_w) = if focused {
        (
            pal.accent.with_alpha(if hovered { 0.80 } else { 0.68 }),
            1.35,
        )
    } else {
        (card_border(pal, dark, hovered), 1.0)
    };
    stroke_round_rect(
        dc,
        rect.x + 0.5,
        rect.y + 0.5,
        (rect.w - 1.0).max(1.0),
        (rect.h - 1.0).max(1.0),
        (radius - 0.5).max(0.0),
        stroke_w,
        border,
    );
    bg
}

#[allow(clippy::too_many_arguments)]
pub fn draw_count_pill(
    dc: &ID2D1DeviceContext,
    engine: &RenderEngine,
    rect: HitRect,
    label: &str,
    hovered: bool,
    pal: &ThemePalette,
    _dark: bool,
    chevron_deg: Option<f32>,
) {
    let dark = pal.is_dark();
    let r = (rect.h * 0.5).min(12.0);
    fill_round_rect(dc, rect.x, rect.y, rect.w, rect.h, r, card_fill(pal, dark, hovered, false));
    stroke_round_rect(
        dc,
        rect.x + 0.5,
        rect.y + 0.5,
        (rect.w - 1.0).max(1.0),
        (rect.h - 1.0).max(1.0),
        (r - 0.5).max(1.0),
        1.0,
        card_border(pal, dark, hovered),
    );
    if let Some(deg) = chevron_deg {
        let txt_w = (rect.w - 18.0).max(10.0);
        draw_text(
            dc,
            label,
            &engine.fonts.caption_bold,
            rect.x + 3.0,
            rect.y,
            txt_w,
            rect.h,
            pal.text_primary,
        );
        draw_animated_chevron(
            dc,
            rect.x + rect.w - 11.0,
            rect.y + rect.h * 0.5,
            8.5,
            1.3,
            deg,
            if hovered {
                pal.text_primary
            } else {
                pal.text_secondary
            },
        );
    } else {
        draw_text(
            dc,
            label,
            &engine.fonts.caption_bold,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            pal.text_primary,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn flyout_ui_tokens_keep_light_hover_brighter_and_selection_restrained() {
        let light_cfg = Config::default();
        let pal_light = ThemePalette::for_flyout(&light_cfg);
        let rest = card_fill(&pal_light, false, false, false);
        let hov = card_fill(&pal_light, false, true, false);
        assert!(hov.a > rest.a, "light hover porcelain card must lift above rest");

        let (_, sel_border_l) = selection_surface(&pal_light, false, false);
        assert!(sel_border_l.a <= 0.5);

        let mut dark_cfg = Config::default();
        dark_cfg.theme_mode = crate::config::ThemeMode::Dark;
        let pal_dark = ThemePalette::for_flyout(&dark_cfg);
        let (_, sel_border_d) = selection_surface(&pal_dark, true, false);
        assert!(sel_border_d.a <= 0.5);
    }

    #[test]
    fn adapted_dark_flyout_palette_never_produces_white_selection_hover_or_tab_thumb() {
        let cfg = Config {
            theme_mode: crate::config::ThemeMode::Light,
            material: crate::config::BackdropMaterial::LiquidGlass,
            glass_opacity: 0.05,
            ..Config::default()
        };

        let pal_adapted = ThemePalette::for_flyout_with_dark(&cfg, true);
        assert!(pal_adapted.is_dark());
        assert!(selection_surface(&pal_adapted, false, false).0.a < 0.5);
        assert!(card_fill(&pal_adapted, false, true, false).a < 0.3);
        assert!(segmented_thumb_surface(&pal_adapted, false).0.a < 0.35);

        let pal_light = ThemePalette::for_flyout_with_dark(&cfg, false);
        assert!(!pal_light.is_dark());
        assert!(selection_surface(&pal_light, true, false).0.a > 0.8);
        assert!(segmented_thumb_surface(&pal_light, true).0.a > 0.9);
    }
}
