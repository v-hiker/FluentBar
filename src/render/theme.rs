use super::*;

#[derive(Clone, Copy, Debug)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: a.r + (b.r - a.r) * t,
            g: a.g + (b.g - a.g) * t,
            b: a.b + (b.b - a.b) * t,
            a: a.a + (b.a - a.a) * t,
        }
    }

    pub fn with_alpha(mut self, a: f32) -> Self {
        self.a = a;
        self
    }

    pub fn to_d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub bar_tint: Rgba,
    pub flyout_tint: Rgba,
    pub card_bg: Rgba,
    pub card_hover: Rgba,
    pub card_active: Rgba,
    pub border: Rgba,
    pub specular: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub danger: Rgba,
    pub tooltip_bg: Rgba,
    pub pill_bg: Rgba,
    pub switch_off: Rgba,
    pub liquid_specular: bool,
    pub glass_blur: f32,
    pub glass_refraction: f32,
    pub glass_highlight: f32,
    pub glass_tint_preset: GlassTintPreset,
}

impl ThemePalette {
    #[inline]
    pub fn is_dark(&self) -> bool {
        self.text_primary.r > 0.5
    }

    pub fn from_config(cfg: &Config) -> Self {
        Self::with_glass_options(
            cfg.is_dark(),
            cfg.glass_opacity,
            cfg.material,
            cfg.mica_tint_strength,
            cfg.solid_color_preset,
            cfg.liquid_specular,
            cfg.glass_blur,
            cfg.glass_refraction,
            cfg.glass_tint,
            cfg.dock_highlight_strength,
        )
    }

    fn compute_flyout_glass_veil_alpha(cfg: &Config, dark: bool) -> f32 {
        let mat = cfg.effective_flyout_material();
        let op = cfg.effective_flyout_glass_opacity().clamp(0.0, 1.0);
        if !cfg.flyout_material_independent {
            match (mat, dark) {
                (BackdropMaterial::LiquidGlass, true) => (0.34 + op * 0.48).clamp(0.34, 0.84),
                (BackdropMaterial::LiquidGlass, false) => (0.30 + op * 0.54).clamp(0.30, 0.86),
                (BackdropMaterial::Acrylic, true) => (0.36 + op * 0.52).clamp(0.36, 0.88),
                (BackdropMaterial::Acrylic, false) => (0.40 + op * 0.50).clamp(0.40, 0.90),
                _ => Self::with_glass_options(
                    dark,
                    op,
                    mat,
                    cfg.mica_tint_strength,
                    cfg.solid_color_preset,
                    cfg.liquid_specular,
                    cfg.effective_flyout_glass_blur().clamp(0.0, 1.0),
                    cfg.glass_refraction,
                    cfg.glass_tint,
                    cfg.dock_highlight_strength,
                )
                .flyout_tint
                .a,
            }
        } else {
            match mat {
                BackdropMaterial::LiquidGlass => (0.20 + op * 0.72).clamp(0.20, 0.92),
                BackdropMaterial::Acrylic => (0.28 + op * 0.66).clamp(0.28, 0.94),
                _ => Self::with_glass_options(
                    dark,
                    op,
                    mat,
                    cfg.mica_tint_strength,
                    cfg.solid_color_preset,
                    cfg.liquid_specular,
                    cfg.effective_flyout_glass_blur().clamp(0.0, 1.0),
                    cfg.glass_refraction,
                    cfg.glass_tint,
                    cfg.dock_highlight_strength,
                )
                .flyout_tint
                .a,
            }
        }
    }

    /// Optical palette tailored for multi-line flyouts and popup cards.
    /// When following the taskbar material, applies an automatic readability veil
    /// so bright/high-contrast desktop text behind large glass panels stays muted.
    pub fn for_flyout(cfg: &Config) -> Self {
        Self::for_flyout_with_dark(cfg, cfg.is_dark())
    }

    /// Optical palette tailored for flyouts with an explicit (e.g. backdrop-adaptive) polarity.
    pub fn for_flyout_with_dark(cfg: &Config, dark: bool) -> Self {
        let mat = cfg.effective_flyout_material();
        let op = cfg.effective_flyout_glass_opacity().clamp(0.0, 1.0);
        let blur = cfg.effective_flyout_glass_blur().clamp(0.0, 1.0);
        let mut pal = Self::with_glass_options(
            dark,
            op,
            mat,
            cfg.mica_tint_strength,
            cfg.solid_color_preset,
            cfg.liquid_specular,
            blur,
            cfg.glass_refraction,
            cfg.glass_tint,
            cfg.dock_highlight_strength,
        );
        if matches!(mat, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic)
            && crate::native::is_dwm_composition_enabled()
        {
            let caps = crate::native::os_capabilities();
            let base_alpha = Self::compute_flyout_glass_veil_alpha(cfg, dark);
            let min_floor = if !caps.supports_dwm_system_backdrop {
                match mat {
                    BackdropMaterial::LiquidGlass => 0.68,
                    BackdropMaterial::Acrylic => 0.76,
                    _ => 0.0,
                }
            } else {
                0.0
            };
            pal.flyout_tint = pal.flyout_tint.with_alpha(base_alpha.max(min_floor));
        }
        if dark && matches!(mat, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
            if mat == BackdropMaterial::LiquidGlass && cfg.glass_tint == GlassTintPreset::Auto {
                pal.flyout_tint = Rgba::new(16, 20, 28, pal.flyout_tint.a);
            }
            pal.card_bg = Rgba::new(255, 255, 255, 0.085);
            pal.card_hover = Rgba::new(255, 255, 255, 0.145);
            pal.card_active = Rgba::new(96, 205, 255, 0.24);
            pal.border = Rgba::new(255, 255, 255, 0.16);
            pal.pill_bg = Rgba::new(255, 255, 255, 0.13);
            pal.text_primary = Rgba::new(250, 252, 255, 0.97);
            pal.text_secondary = Rgba::new(210, 218, 232, 0.86);
            if cfg.liquid_specular {
                pal.specular = Rgba::new(
                    255,
                    255,
                    255,
                    (0.42 + 0.36 * pal.glass_highlight).clamp(0.36, 0.82),
                );
            }
        }
        if !dark {
            pal.card_bg = match mat {
                BackdropMaterial::Solid if cfg.solid_color_preset == SolidColorPreset::Pearl => {
                    Rgba::new(255, 255, 255, 0.90)
                }
                BackdropMaterial::Solid => Rgba::new(255, 255, 255, 0.78),
                _ => Rgba::new(255, 255, 255, 0.72),
            };
            pal.card_hover = Rgba::new(255, 255, 255, 0.86);
            pal.border = Rgba::new(15, 23, 42, 0.085);
            pal.pill_bg = Rgba::new(15, 23, 42, 0.075);
            pal.text_secondary = Rgba::new(34, 42, 56, 0.84);
        }
        pal
    }

    pub fn resolve_flyout_dark_mode(cfg: &Config, sampled_backdrop_luma: Option<f32>) -> bool {
        let theme_dark = cfg.is_dark();
        if theme_dark {
            return true;
        }
        let mat = cfg.effective_flyout_material();
        if !matches!(mat, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic) {
            return false;
        }
        let Some(bg_luma) = sampled_backdrop_luma else {
            return false;
        };
        let caps = crate::native::os_capabilities();
        if !crate::native::is_dwm_composition_enabled() || !caps.supports_dwm_system_backdrop {
            return false;
        }
        let light_veil_a = Self::compute_flyout_glass_veil_alpha(cfg, false);
        let light_surface_luma = bg_luma * (1.0 - light_veil_a) + 0.985 * light_veil_a;
        bg_luma < 0.46 && light_surface_luma < 0.60
    }

    pub fn for_mode(dark: bool, glass_opacity: f32, material: BackdropMaterial) -> Self {
        Self::with_options(dark, glass_opacity, material, 0.35, SolidColorPreset::Slate, true)
    }

    pub fn with_options(
        dark: bool,
        glass_opacity: f32,
        material: BackdropMaterial,
        mica_tint_strength: f32,
        solid_preset: SolidColorPreset,
        liquid_specular: bool,
    ) -> Self {
        let def_blur = match material {
            BackdropMaterial::LiquidGlass => 0.42,
            BackdropMaterial::Acrylic => 0.88,
            _ => 0.48,
        };
        let def_refr = match material {
            BackdropMaterial::LiquidGlass => 0.68,
            BackdropMaterial::Acrylic => 0.22,
            _ => 0.40,
        };
        let def_hi = if material == BackdropMaterial::LiquidGlass {
            0.80
        } else {
            0.48
        };
        Self::with_glass_options(
            dark,
            glass_opacity,
            material,
            mica_tint_strength,
            solid_preset,
            liquid_specular,
            def_blur,
            def_refr,
            GlassTintPreset::Auto,
            def_hi,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_glass_options(
        dark: bool,
        glass_opacity: f32,
        material: BackdropMaterial,
        mica_tint_strength: f32,
        solid_preset: SolidColorPreset,
        liquid_specular: bool,
        glass_blur: f32,
        glass_refraction: f32,
        glass_tint_preset: GlassTintPreset,
        glass_highlight: f32,
    ) -> Self {
        let g_op = glass_opacity.clamp(0.0, 1.0);
        let g_blur = glass_blur.clamp(0.0, 1.0);
        let g_refr = glass_refraction.clamp(0.0, 1.0);
        let g_hi = if liquid_specular { glass_highlight.clamp(0.0, 1.0) } else { 0.0 };
        let tint_alpha = match material {
            BackdropMaterial::Solid => 0.98,
            BackdropMaterial::Mica => (0.70 + mica_tint_strength.clamp(0.05, 0.85) * 0.22).clamp(0.66, 0.90),
            BackdropMaterial::MicaAlt => (0.76 + mica_tint_strength.clamp(0.05, 0.85) * 0.18).clamp(0.72, 0.93),
            BackdropMaterial::Acrylic => (g_op * 0.96).clamp(0.0, 0.96),
            BackdropMaterial::LiquidGlass => (g_op.powf(1.15) * 0.92).clamp(0.0, 0.92),
        };
        let raw_flyout_alpha = match material {
            BackdropMaterial::Solid => 0.98,
            BackdropMaterial::Mica => (0.20 + mica_tint_strength.clamp(0.05, 0.85) * 0.26).clamp(0.18, 0.44),
            BackdropMaterial::MicaAlt => (0.28 + mica_tint_strength.clamp(0.05, 0.85) * 0.26).clamp(0.24, 0.52),
            BackdropMaterial::Acrylic => (0.26 + g_op * 0.60).clamp(0.26, 0.88),
            BackdropMaterial::LiquidGlass => (0.14 + g_op * 0.66).clamp(0.14, 0.86),
        };
        let caps = crate::native::os_capabilities();
        let dwm_on = crate::native::is_dwm_composition_enabled();
        let flyout_alpha = if !dwm_on {
            raw_flyout_alpha.max(0.96)
        } else if !caps.supports_dwm_system_backdrop {
            let floor = match material {
                BackdropMaterial::Solid => 0.98,
                BackdropMaterial::Mica => 0.84,
                BackdropMaterial::MicaAlt => 0.88,
                BackdropMaterial::Acrylic => 0.76,
                BackdropMaterial::LiquidGlass => 0.68,
            };
            raw_flyout_alpha.max(floor)
        } else {
            let mica = mica_tint_strength.clamp(0.05, 0.85);
            match material {
                BackdropMaterial::Mica => (0.04 + mica * 0.14).clamp(0.04, 0.16),
                BackdropMaterial::MicaAlt => (0.08 + mica * 0.16).clamp(0.08, 0.22),
                _ => raw_flyout_alpha,
            }
        };

        let (solid_dark, solid_light) = match solid_preset {
            SolidColorPreset::Slate => ((24, 27, 34), (242, 244, 248)),
            SolidColorPreset::Charcoal => ((18, 19, 22), (235, 236, 240)),
            SolidColorPreset::Midnight => ((16, 22, 36), (236, 241, 250)),
            SolidColorPreset::Pearl => ((30, 30, 34), (250, 250, 252)),
            SolidColorPreset::Mist => ((26, 32, 34), (238, 245, 245)),
        };

        let glass_manual_rgb = glass_tint_preset.rgb();
        let mix_rgb = |base: (u8, u8, u8), tint_rgb: (u8, u8, u8), amt: f32| -> (u8, u8, u8) {
            let t = amt.clamp(0.0, 1.0);
            (
                (base.0 as f32 + (tint_rgb.0 as f32 - base.0 as f32) * t).round() as u8,
                (base.1 as f32 + (tint_rgb.1 as f32 - base.1 as f32) * t).round() as u8,
                (base.2 as f32 + (tint_rgb.2 as f32 - base.2 as f32) * t).round() as u8,
            )
        };

        if dark {
            let (r, g, b) = match material {
                BackdropMaterial::Solid => solid_dark,
                BackdropMaterial::Mica => (30, 33, 41),
                BackdropMaterial::MicaAlt => (12, 15, 22),
                BackdropMaterial::Acrylic => match glass_manual_rgb {
                    Some((tr, tg, tb)) => {
                        if glass_tint_preset == GlassTintPreset::Graphite {
                            (tr, tg, tb)
                        } else {
                            mix_rgb((26, 30, 38), (tr, tg, tb), 0.34)
                        }
                    }
                    None => (26, 30, 38),
                },
                BackdropMaterial::LiquidGlass => match glass_manual_rgb {
                    Some((tr, tg, tb)) => {
                        if glass_tint_preset == GlassTintPreset::Graphite {
                            (tr, tg, tb)
                        } else {
                            mix_rgb((18, 22, 30), (tr, tg, tb), 0.42)
                        }
                    }
                    None => (18, 22, 30),
                },
            };
            let spec_a = if liquid_specular {
                if material == BackdropMaterial::LiquidGlass {
                    (0.32 + 0.36 * g_hi).clamp(0.28, 0.72)
                } else {
                    (0.18 + 0.24 * g_hi).clamp(0.16, 0.48)
                }
            } else {
                0.12
            };
            Self {
                bar_tint: Rgba::new(r, g, b, tint_alpha),
                flyout_tint: Rgba::new(r, g, b, flyout_alpha),
                card_bg: Rgba::new(255, 255, 255, 0.065),
                card_hover: Rgba::new(255, 255, 255, 0.125),
                card_active: Rgba::new(96, 205, 255, 0.22),
                border: Rgba::new(255, 255, 255, 0.14),
                specular: Rgba::new(255, 255, 255, spec_a),
                text_primary: Rgba::new(248, 250, 252, 0.96),
                text_secondary: Rgba::new(188, 196, 208, 0.84),
                accent: Rgba::new(96, 205, 255, 1.0),
                accent_text: Rgba::new(12, 16, 24, 0.98),
                danger: Rgba::new(248, 113, 113, 0.95),
                tooltip_bg: Rgba::new(26, 29, 38, 0.94),
                pill_bg: Rgba::new(255, 255, 255, 0.12),
                switch_off: Rgba::new(255, 255, 255, 0.18),
                liquid_specular,
                glass_blur: g_blur,
                glass_refraction: g_refr,
                glass_highlight: g_hi,
                glass_tint_preset,
            }
        } else {
            let (r, g, b) = match material {
                BackdropMaterial::Solid => solid_light,
                BackdropMaterial::Mica => (245, 247, 251),
                BackdropMaterial::MicaAlt => (216, 224, 238),
                BackdropMaterial::Acrylic => match glass_manual_rgb {
                    Some((tr, tg, tb)) => {
                        if glass_tint_preset == GlassTintPreset::Graphite {
                            mix_rgb((245, 245, 250), (tr, tg, tb), 0.35)
                        } else {
                            (tr, tg, tb)
                        }
                    }
                    None => (245, 245, 250),
                },
                BackdropMaterial::LiquidGlass => match glass_manual_rgb {
                    Some((tr, tg, tb)) => {
                        if glass_tint_preset == GlassTintPreset::Graphite {
                            mix_rgb((250, 252, 255), (tr, tg, tb), 0.32)
                        } else {
                            (tr, tg, tb)
                        }
                    }
                    None => (250, 252, 255),
                },
            };
            let spec_a = if liquid_specular {
                if material == BackdropMaterial::LiquidGlass {
                    (0.50 + 0.38 * g_hi).clamp(0.42, 0.90)
                } else {
                    (0.36 + 0.30 * g_hi).clamp(0.30, 0.68)
                }
            } else {
                0.14
            };
            Self {
                bar_tint: Rgba::new(r, g, b, tint_alpha),
                flyout_tint: Rgba::new(r, g, b, flyout_alpha),
                card_bg: Rgba::new(0, 0, 0, 0.045),
                card_hover: Rgba::new(0, 0, 0, 0.085),
                card_active: Rgba::new(0, 109, 210, 0.16),
                border: Rgba::new(0, 0, 0, 0.10),
                specular: Rgba::new(255, 255, 255, spec_a),
                text_primary: Rgba::new(22, 24, 29, 0.96),
                text_secondary: Rgba::new(78, 88, 104, 0.86),
                accent: Rgba::new(0, 109, 210, 1.0),
                accent_text: Rgba::new(255, 255, 255, 0.98),
                danger: Rgba::new(220, 38, 38, 0.95),
                tooltip_bg: Rgba::new(252, 253, 255, 0.95),
                pill_bg: Rgba::new(0, 0, 0, 0.075),
                switch_off: Rgba::new(0, 0, 0, 0.20),
                liquid_specular,
                glass_blur: g_blur,
                glass_refraction: g_refr,
                glass_highlight: g_hi,
                glass_tint_preset,
            }
        }
    }
}

/// Resolves whether a glass flyout should adapt to dark glass polarity given the sampled backdrop luminance.
#[inline]
pub fn resolve_flyout_dark_mode(cfg: &Config, sampled_backdrop_luma: Option<f32>) -> bool {
    ThemePalette::resolve_flyout_dark_mode(cfg, sampled_backdrop_luma)
}

