mod blur;
pub mod motion;

pub use blur::blur_bgra_box;

use windows::core::Interface;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, GENERIC_READ, HINSTANCE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Bitmap1, ID2D1BitmapBrush1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1, ID2D1GradientStopCollection,
    ID2D1LinearGradientBrush, ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush,
    ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_BRUSH_PROPERTIES1,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES,
    D2D1_BITMAP_PROPERTIES1, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_CAP_STYLE_ROUND,
    D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED, D2D1_COLOR_SPACE_SRGB, D2D1_COMBINE_MODE_EXCLUDE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_WRAP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_UNIT_MODE_DIPS,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionDevice2, IDCompositionTarget,
    IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
    IDWriteTextLayout, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, GetDIBits,
    GetObjectW, ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, DrawIconEx, GetIconInfo, LoadImageW, DI_NORMAL, HICON, ICONINFO, IMAGE_ICON,
    LR_DEFAULTCOLOR,
};

use crate::config::{BackdropMaterial, BarEdge, Config, GlassTintPreset, SolidColorPreset};
use crate::native::to_wide;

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

    /// Optical palette tailored for multi-line flyouts and popup cards.
    /// When following the taskbar material, applies an automatic readability veil
    /// so bright/high-contrast desktop text behind large glass panels stays muted.
    pub fn for_flyout(cfg: &Config) -> Self {
        let dark = cfg.is_dark();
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
            let base_alpha = if !cfg.flyout_material_independent {
                match (mat, dark) {
                    (BackdropMaterial::LiquidGlass, true) => (0.48 + op * 0.40).clamp(0.48, 0.88),
                    (BackdropMaterial::LiquidGlass, false) => (0.56 + op * 0.34).clamp(0.56, 0.90),
                    (BackdropMaterial::Acrylic, true) => (0.56 + op * 0.34).clamp(0.56, 0.90),
                    (BackdropMaterial::Acrylic, false) => (0.64 + op * 0.28).clamp(0.64, 0.92),
                    _ => pal.flyout_tint.a,
                }
            } else {
                match mat {
                    BackdropMaterial::LiquidGlass => (0.20 + op * 0.72).clamp(0.20, 0.92),
                    BackdropMaterial::Acrylic => (0.28 + op * 0.66).clamp(0.28, 0.94),
                    _ => pal.flyout_tint.a,
                }
            };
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
        pal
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

pub struct FontBank {
    pub title_xl: IDWriteTextFormat,
    pub title_lg: IDWriteTextFormat,
    pub title_md: IDWriteTextFormat,
    pub title_md_center: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub body_bold: IDWriteTextFormat,
    pub body_left: IDWriteTextFormat,
    pub body_bold_left: IDWriteTextFormat,
    pub body_center: IDWriteTextFormat,
    pub body_bold_center: IDWriteTextFormat,
    pub body_wrap: IDWriteTextFormat,
    pub caption: IDWriteTextFormat,
    pub caption_left: IDWriteTextFormat,
    pub caption_center: IDWriteTextFormat,
    pub caption_wrap: IDWriteTextFormat,
    pub caption_center_wrap: IDWriteTextFormat,
    pub start_pinned_label: IDWriteTextFormat,
    pub caption_bold_wrap: IDWriteTextFormat,
    pub caption_bold: IDWriteTextFormat,
    pub caption_bold_left: IDWriteTextFormat,
    pub caption_bold_center: IDWriteTextFormat,
    pub tooltip_wrap: IDWriteTextFormat,
    pub clock_big: IDWriteTextFormat,
    pub clock_bar: IDWriteTextFormat,
    pub clock_date: IDWriteTextFormat,
    pub value_right: IDWriteTextFormat,
    pub mon_label_sm: IDWriteTextFormat,
    pub mon_val_sm: IDWriteTextFormat,
    pub mon_val_md: IDWriteTextFormat,
    pub mon_val_lg: IDWriteTextFormat,
    pub icon_xs: IDWriteTextFormat,
    pub icon_sm: IDWriteTextFormat,
    pub icon_md: IDWriteTextFormat,
    pub icon_lg: IDWriteTextFormat,
    pub icon_family: &'static str,
}

fn pick_icon_font_family(dw: &IDWriteFactory) -> &'static str {
    let preferred = "Segoe Fluent Icons";
    let fam_w = to_wide(preferred);
    unsafe {
        let mut col: Option<IDWriteFontCollection> = None;
        if dw.GetSystemFontCollection(&mut col, false).is_ok() {
            if let Some(c) = col {
                let mut idx = 0u32;
                let mut exists = BOOL::from(false);
                if c.FindFamilyName(windows::core::PCWSTR(fam_w.as_ptr()), &mut idx, &mut exists)
                    .is_ok()
                    && exists.as_bool()
                {
                    if let Ok(family) = c.GetFontFamily(idx) {
                        if let Ok(font) = family.GetFirstMatchingFont(
                            DWRITE_FONT_WEIGHT_NORMAL,
                            DWRITE_FONT_STRETCH_NORMAL,
                            DWRITE_FONT_STYLE_NORMAL,
                        ) {
                            if font.HasCharacter(0xE713).map(|b| b.as_bool()).unwrap_or(false) {
                                return preferred;
                            }
                        }
                    }
                }
            }
        }
    }
    "Segoe MDL2 Assets"
}

impl FontBank {
    fn new(dw: &IDWriteFactory) -> windows::core::Result<Self> {
        let icon_family = pick_icon_font_family(dw);
        let start_pinned_label = make_fmt(dw, "Microsoft YaHei UI", 11.0, false, true, false, true)?;
        unsafe {
            start_pinned_label.SetWordWrapping(
                windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_EMERGENCY_BREAK,
            )?;
            let ellipsis = dw.CreateEllipsisTrimmingSign(&start_pinned_label)?;
            start_pinned_label.SetTrimming(&DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            }, &ellipsis)?;
        }
        Ok(Self {
            title_xl: make_fmt(dw, "Microsoft YaHei UI", 26.0, true, false, true, false)?,
            title_lg: make_fmt(dw, "Microsoft YaHei UI", 22.0, true, false, true, false)?,
            title_md: make_fmt(dw, "Microsoft YaHei UI", 15.0, true, false, true, false)?,
            title_md_center: make_fmt(dw, "Microsoft YaHei UI", 15.0, true, true, true, false)?,
            body: make_fmt(dw, "Microsoft YaHei UI", 13.0, false, false, true, false)?,
            body_bold: make_fmt(dw, "Microsoft YaHei UI", 13.0, true, false, true, false)?,
            body_left: make_fmt(dw, "Microsoft YaHei UI", 13.5, false, false, true, false)?,
            body_bold_left: make_fmt(dw, "Microsoft YaHei UI", 13.5, true, false, true, false)?,
            body_center: make_fmt(dw, "Microsoft YaHei UI", 12.5, true, true, true, false)?,
            body_bold_center: make_fmt(dw, "Microsoft YaHei UI", 13.0, true, true, true, false)?,
            body_wrap: make_fmt(dw, "Microsoft YaHei UI", 12.0, false, false, false, true)?,
            caption: make_fmt(dw, "Microsoft YaHei UI", 11.5, false, false, true, false)?,
            caption_left: make_fmt(dw, "Microsoft YaHei UI", 12.0, false, false, true, false)?,
            caption_center: make_fmt(dw, "Microsoft YaHei UI", 12.5, false, true, true, false)?,
            caption_wrap: make_fmt(dw, "Microsoft YaHei UI", 11.5, false, false, false, true)?,
            caption_center_wrap: make_fmt(dw, "Microsoft YaHei UI", 11.5, false, true, false, true)?,
            start_pinned_label,
            caption_bold_wrap: make_fmt(dw, "Microsoft YaHei UI", 12.0, true, false, false, true)?,
            caption_bold: make_fmt(dw, "Microsoft YaHei UI", 11.5, true, true, true, false)?,
            caption_bold_left: make_fmt(dw, "Microsoft YaHei UI", 12.0, true, false, true, false)?,
            caption_bold_center: make_fmt(dw, "Microsoft YaHei UI", 12.5, true, true, true, false)?,
            tooltip_wrap: make_fmt(dw, "Microsoft YaHei UI", 12.5, false, false, false, true)?,
            clock_big: make_fmt(dw, "Microsoft YaHei UI", 26.0, true, false, true, false)?,
            clock_bar: make_fmt(dw, "Microsoft YaHei UI", 12.0, true, true, true, false)?,
            clock_date: make_fmt(dw, "Microsoft YaHei UI", 10.5, false, true, true, false)?,
            value_right: make_fmt_right(dw, "Microsoft YaHei UI", 12.5, true)?,
            mon_label_sm: make_fmt_weight(dw, "Segoe UI Variable Text", 10.75, DWRITE_FONT_WEIGHT_NORMAL)?,
            mon_val_sm: make_fmt_weight(dw, "Segoe UI Variable Text", 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            mon_val_md: make_fmt_weight(dw, "Segoe UI Variable Text", 13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            mon_val_lg: make_fmt_weight(dw, "Segoe UI Variable Text", 19.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            icon_xs: make_fmt(dw, icon_family, 9.5, false, true, true, false)?,
            icon_sm: make_fmt(dw, icon_family, 11.5, false, true, true, false)?,
            icon_md: make_fmt(dw, icon_family, 15.0, false, true, true, false)?,
            icon_lg: make_fmt(dw, icon_family, 22.0, false, true, true, false)?,
            icon_family,
        })
    }
}

fn make_fmt(
    dw: &IDWriteFactory,
    family: &str,
    size: f32,
    bold: bool,
    center_h: bool,
    center_v: bool,
    wrap: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
        let fam = to_wide(family);
        let locale = to_wide("zh-CN");
        let fmt = dw.CreateTextFormat(
            windows::core::PCWSTR(fam.as_ptr()),
            None,
            if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            windows::core::PCWSTR(locale.as_ptr()),
        )?;
        fmt.SetTextAlignment(if center_h {
            DWRITE_TEXT_ALIGNMENT_CENTER
        } else {
            DWRITE_TEXT_ALIGNMENT_LEADING
        })?;
        fmt.SetParagraphAlignment(if center_v {
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER
        } else {
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR
        })?;
        fmt.SetWordWrapping(if wrap {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        })?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        if !wrap {
            if let Ok(ellipsis) = dw.CreateEllipsisTrimmingSign(&fmt) {
                let _ = fmt.SetTrimming(&trimming, &ellipsis);
            } else {
                let _ = fmt.SetTrimming(&trimming, None);
            }
        } else {
            let _ = fmt.SetTrimming(&trimming, None);
        }
        Ok(fmt)
    }
}

fn make_fmt_right(dw: &IDWriteFactory, family: &str, size: f32, bold: bool) -> windows::core::Result<IDWriteTextFormat> {
    let fmt = make_fmt(dw, family, size, bold, false, true, false)?;
    unsafe {
        fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
    }
    Ok(fmt)
}

fn make_fmt_weight(
    dw: &IDWriteFactory,
    family: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
        let fam = to_wide(family);
        let locale = to_wide("zh-CN");
        let fmt = dw.CreateTextFormat(
            windows::core::PCWSTR(fam.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            windows::core::PCWSTR(locale.as_ptr()),
        )?;
        fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        if let Ok(ellipsis) = dw.CreateEllipsisTrimmingSign(&fmt) {
            let _ = fmt.SetTrimming(&trimming, &ellipsis);
        } else {
            let _ = fmt.SetTrimming(&trimming, None);
        }
        Ok(fmt)
    }
}

pub fn make_scaled_center_text_format(dw: &IDWriteFactory, size: f32) -> Option<IDWriteTextFormat> {
    make_fmt(dw, "Microsoft YaHei UI", size.clamp(4.0, 13.0), false, true, true, false).ok()
}

pub struct RenderEngine {
    pub d3d_device: ID3D11Device,
    pub dxgi_device: IDXGIDevice,
    pub dxgi_factory: IDXGIFactory2,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dcomp_device: IDCompositionDevice,
    pub dwrite_factory: IDWriteFactory,
    pub fonts: FontBank,
    pub is_warp: bool,
}

impl RenderEngine {
    pub fn new() -> windows::core::Result<Self> {
        Self::new_inner(true)
    }

    pub fn new_hardware_only() -> windows::core::Result<Self> {
        Self::new_inner(false)
    }

    fn new_inner(allow_warp: bool) -> windows::core::Result<Self> {
        unsafe {
            let mut d3d_dev: Option<ID3D11Device> = None;
            let levels = [D3D_FEATURE_LEVEL_11_0];
            let res = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_dev),
                None,
                None,
            );
            let mut is_warp = false;
            if let Err(hw_err) = res {
                if !allow_warp {
                    return Err(hw_err);
                }
                is_warp = true;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_dev),
                    None,
                    None,
                )?;
            }
            let d3d_device = d3d_dev.ok_or_else(|| {
                windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)
            })?;
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let adapter = dxgi_device.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = adapter.GetParent()?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fonts = FontBank::new(&dwrite_factory)?;

            Ok(Self {
                d3d_device,
                dxgi_device,
                dxgi_factory,
                d2d_factory,
                d2d_device,
                dcomp_device,
                dwrite_factory,
                fonts,
                is_warp,
            })
        }
    }

    pub fn is_device_lost(&self) -> bool {
        unsafe {
            self.dxgi_device
                .cast::<ID3D11Device>()
                .map(|d| d.GetDeviceRemovedReason().is_err())
                .unwrap_or(true)
        }
    }

    pub fn measure_text_width(&self, text: &str, fmt: &IDWriteTextFormat, max_w: f32, max_h: f32) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = self.dwrite_factory.CreateTextLayout(&wide, fmt, max_w, max_h) {
                let mut metrics = Default::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return metrics.widthIncludingTrailingWhitespace;
                }
            }
        }
        0.0
    }

    pub fn measure_text_height(&self, text: &str, fmt: &IDWriteTextFormat, max_w: f32, max_h: f32) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = self.dwrite_factory.CreateTextLayout(&wide, fmt, max_w, max_h) {
                let mut metrics = Default::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return metrics.height;
                }
            }
        }
        0.0
    }

    pub fn measure_text_layout_bounds(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        max_w: f32,
        max_h: f32,
    ) -> Option<(f32, f32, IDWriteTextLayout)> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self
                .dwrite_factory
                .CreateTextLayout(&wide, fmt, max_w.max(16.0), max_h.max(16.0))
                .ok()?;
            let mut metrics = Default::default();
            layout.GetMetrics(&mut metrics).ok()?;
            Some((
                metrics.widthIncludingTrailingWhitespace.min(max_w.max(16.0)),
                metrics.height.min(max_h.max(16.0)),
                layout,
            ))
        }
    }
}

#[inline]
pub fn draw_text_layout(
    dc: &ID2D1DeviceContext,
    layout: &IDWriteTextLayout,
    x: f32,
    y: f32,
    color: Rgba,
) {
    if let Some(b) = brush(dc, color) {
        unsafe {
            dc.DrawTextLayout(
                D2D_POINT_2F { x, y },
                layout,
                &b,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }
}

#[inline]
fn with_utf16_stack<R>(text: &str, f: impl FnOnce(&[u16]) -> R) -> R {
    let mut stack = [0u16; 128];
    let mut len = 0usize;
    for unit in text.encode_utf16() {
        if len < stack.len() {
            stack[len] = unit;
            len += 1;
        } else {
            let wide: Vec<u16> = text.encode_utf16().collect();
            return f(&wide);
        }
    }
    f(&stack[..len])
}

fn create_acrylic_noise_brush(dc: &ID2D1DeviceContext) -> Option<ID2D1BitmapBrush1> {
    const N: u32 = 64;
    let mut px = [0u8; (N * N * 4) as usize];
    let mut seed: u32 = 0x6C8E_9CF5;
    for chunk in px.chunks_exact_mut(4) {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let lum = (seed & 0xFF) as u8;
        let alpha = ((seed >> 8) % 15) as u8;
        let v = ((lum as u16 * alpha as u16) / 255) as u8;
        chunk[0] = v;
        chunk[1] = v;
        chunk[2] = v;
        chunk[3] = alpha;
    }
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe {
        let bmp = ID2D1RenderTarget::CreateBitmap(
            dc,
            D2D_SIZE_U { width: N, height: N },
            Some(px.as_ptr() as *const _),
            N * 4,
            &props,
        )
        .ok()?;
        let bprops = D2D1_BITMAP_BRUSH_PROPERTIES1 {
            extendModeX: D2D1_EXTEND_MODE_WRAP,
            extendModeY: D2D1_EXTEND_MODE_WRAP,
            interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
        };
        dc.CreateBitmapBrush(&bmp, Some(&bprops), None).ok()
    }
}

pub struct DCompSurface {
    pub hwnd: HWND,
    pub width: i32,
    pub height: i32,
    pub swap_chain: IDXGISwapChain1,
    pub dc: ID2D1DeviceContext,
    pub brush: ID2D1SolidColorBrush,
    pub acrylic_noise_brush: Option<ID2D1BitmapBrush1>,
    pub dcomp_target: Option<IDCompositionTarget>,
    pub visual: IDCompositionVisual,
    pub target_bmp: Option<ID2D1Bitmap1>,
    pub needs_recover_redraw: bool,
    pub device_generation: u64,
    pub is_warp: bool,
    pub in_draw: std::cell::Cell<bool>,
    topmost_over_children: bool,
    buffer_count: u32,
    d2d_factory: ID2D1Factory1,
    dxgi_device: IDXGIDevice,
    dxgi_factory: IDXGIFactory2,
    dcomp_device: IDCompositionDevice,
}

unsafe fn create_composition_swap_chain(
    factory: &IDXGIFactory2,
    device: &IDXGIDevice,
    width: u32,
    height: u32,
    buffer_count: u32,
) -> windows::core::Result<IDXGISwapChain1> {
    let mut desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: width.max(1),
        Height: height.max(1),
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        Stereo: false.into(),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: buffer_count.clamp(2, 3),
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
        Flags: 0,
    };
    if let Ok(sc) = factory.CreateSwapChainForComposition(device, &desc, None) {
        return Ok(sc);
    }
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
    factory.CreateSwapChainForComposition(device, &desc, None)
}

impl DCompSurface {
    pub fn new(engine: &RenderEngine, hwnd: HWND, width: i32, height: i32) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, true, 3)
    }

    pub fn new_popup(engine: &RenderEngine, hwnd: HWND, width: i32, height: i32) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, true, 2)
    }

    pub fn new_popup_buffered(
        engine: &RenderEngine,
        hwnd: HWND,
        width: i32,
        height: i32,
        buffer_count: u32,
    ) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, true, buffer_count)
    }

    pub fn new_with_z(
        engine: &RenderEngine,
        hwnd: HWND,
        width: i32,
        height: i32,
        topmost_over_children: bool,
    ) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, topmost_over_children, 2)
    }

    fn new_with_opts(
        engine: &RenderEngine,
        hwnd: HWND,
        width: i32,
        height: i32,
        topmost_over_children: bool,
        buffer_count: u32,
    ) -> windows::core::Result<Self> {
        let w = width.max(1) as u32;
        let h = height.max(1) as u32;
        let buffer_count = buffer_count.clamp(2, 3);
        unsafe {
            let swap_chain = create_composition_swap_chain(
                &engine.dxgi_factory,
                &engine.dxgi_device,
                w,
                h,
                buffer_count,
            )?;
            let dc = engine.d2d_device.CreateDeviceContext(Default::default())?;
            let brush = dc.CreateSolidColorBrush(&Rgba::new(255, 255, 255, 1.0).to_d2d(), None)?;
            let acrylic_noise_brush = create_acrylic_noise_brush(&dc);
            let visual = engine.dcomp_device.CreateVisual()?;
            visual.SetContent(&swap_chain)?;
            let dcomp_target = engine.dcomp_device.CreateTargetForHwnd(hwnd, topmost_over_children)?;
            dcomp_target.SetRoot(&visual)?;
            engine.dcomp_device.Commit()?;

            let mut surf = Self {
                hwnd,
                width: w as i32,
                height: h as i32,
                swap_chain,
                dc,
                brush,
                acrylic_noise_brush,
                dcomp_target: Some(dcomp_target),
                visual,
                target_bmp: None,
                needs_recover_redraw: false,
                device_generation: 0,
                is_warp: engine.is_warp,
                in_draw: std::cell::Cell::new(false),
                topmost_over_children,
                buffer_count,
                d2d_factory: engine.d2d_factory.clone(),
                dxgi_device: engine.dxgi_device.clone(),
                dxgi_factory: engine.dxgi_factory.clone(),
                dcomp_device: engine.dcomp_device.clone(),
            };
            surf.bind_backbuffer()?;
            Ok(surf)
        }
    }

    pub fn recover(&mut self) -> windows::core::Result<()> {
        self.recover_for_hr(None)
    }

    pub fn recover_for_hr(&mut self, cause: Option<windows::core::HRESULT>) -> windows::core::Result<()> {
        clear_active_dc_brush(&self.dc);
        clear_dc_render_caches(&self.dc);
        unsafe {
            if self.in_draw.replace(false) {
                let _ = self.dc.EndDraw(None, None);
            }
            self.dc.SetTarget(None);
            self.target_bmp = None;

            let device_lost = cause.map(is_device_lost_hr).unwrap_or(false)
                || self
                    .dxgi_device
                    .cast::<ID3D11Device>()
                    .map(|d| d.GetDeviceRemovedReason().is_err())
                    .unwrap_or(true);

            let swap_res = if device_lost {
                Err(windows::core::Error::from_hresult(
                    cause.unwrap_or(windows::core::HRESULT(-2005270523)),
                ))
            } else {
                create_composition_swap_chain(
                    &self.dxgi_factory,
                    &self.dxgi_device,
                    self.width.max(1) as u32,
                    self.height.max(1) as u32,
                    self.buffer_count,
                )
            };

            match swap_res {
                Ok(swap_chain) => {
                    self.swap_chain = swap_chain;
                    self.visual.SetContent(&self.swap_chain)?;
                    if self.dcomp_target.is_none() {
                        self.dcomp_target = Some(
                            self.dcomp_device
                                .CreateTargetForHwnd(self.hwnd, self.topmost_over_children)?,
                        );
                    }
                    if let Some(ref tgt) = self.dcomp_target {
                        tgt.SetRoot(&self.visual)?;
                    }
                    self.bind_backbuffer()?;
                    self.dcomp_device.Commit()?;
                }
                Err(_) => {
                    // Underlying DXGI/D3D device was removed/reset (driver reset or TDR): rebuild per-surface devices
                    let mut d3d_dev: Option<ID3D11Device> = None;
                    let levels = [D3D_FEATURE_LEVEL_11_0];
                    let mut next_is_warp = false;
                    if D3D11CreateDevice(
                        None,
                        D3D_DRIVER_TYPE_HARDWARE,
                        None,
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        Some(&levels),
                        D3D11_SDK_VERSION,
                        Some(&mut d3d_dev),
                        None,
                        None,
                    )
                    .is_err()
                    {
                        next_is_warp = true;
                        D3D11CreateDevice(
                            None,
                            D3D_DRIVER_TYPE_WARP,
                            None,
                            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                            Some(&levels),
                            D3D11_SDK_VERSION,
                            Some(&mut d3d_dev),
                            None,
                            None,
                        )?;
                    }
                    let d3d_device = d3d_dev.ok_or_else(|| {
                windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)
            })?;
                    let dxgi_device: IDXGIDevice = d3d_device.cast()?;
                    let adapter = dxgi_device.GetAdapter()?;
                    let dxgi_factory: IDXGIFactory2 = adapter.GetParent()?;
                    let d2d_device = self.d2d_factory.CreateDevice(&dxgi_device)?;
                    let dc = d2d_device.CreateDeviceContext(Default::default())?;
                    let brush = dc.CreateSolidColorBrush(&Rgba::new(255, 255, 255, 1.0).to_d2d(), None)?;
                    let acrylic_noise_brush = create_acrylic_noise_brush(&dc);
                    let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
                    let swap_chain = create_composition_swap_chain(
                        &dxgi_factory,
                        &dxgi_device,
                        self.width.max(1) as u32,
                        self.height.max(1) as u32,
                        self.buffer_count,
                    )?;
                    let visual = dcomp_device.CreateVisual()?;
                    visual.SetContent(&swap_chain)?;
                    // Release old same-HWND same-layer DirectComposition target before binding the new device target
                    let old_device_lost = self.is_device_lost();
                    if let Some(old_tgt) = self.dcomp_target.take() {
                        let _ = old_tgt.SetRoot(None);
                        drop(old_tgt);
                    }
                    let _ = self.visual.SetContent(None);
                    if !old_device_lost {
                        let _ = self.dcomp_device.Commit();
                    }
                    let dcomp_target = dcomp_device.CreateTargetForHwnd(self.hwnd, self.topmost_over_children)?;
                    dcomp_target.SetRoot(&visual)?;
                    dcomp_device.Commit()?;

                    self.dxgi_device = dxgi_device;
                    self.dxgi_factory = dxgi_factory;
                    self.dc = dc;
                    self.brush = brush;
                    self.acrylic_noise_brush = acrylic_noise_brush;
                    self.dcomp_device = dcomp_device;
                    self.visual = visual;
                    self.dcomp_target = Some(dcomp_target);
                    self.swap_chain = swap_chain;
                    self.device_generation = self.device_generation.wrapping_add(1);
                    self.is_warp = next_is_warp;
                    self.bind_backbuffer()?;
                }
            }
            self.needs_recover_redraw = true;
            Ok(())
        }
    }

    #[inline]
    pub fn ctx(&self) -> DrawCtx<'_> {
        DrawCtx {
            dc: &self.dc,
            brush: &self.brush,
        }
    }

    #[inline]
    pub fn fast_fill_round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.FillRoundedRectangle(&rr, &self.brush);
        }
    }

    #[inline]
    pub fn fast_stroke_round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, stroke: f32, color: Rgba) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.DrawRoundedRectangle(&rr, &self.brush, stroke, None);
        }
    }

    #[inline]
    pub fn fast_fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        let rc = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.FillRectangle(&rc, &self.brush);
        }
    }

    #[inline]
    pub fn fast_draw_glass(&self, x: f32, y: f32, w: f32, h: f32, r: f32, tint: Rgba, pal: &ThemePalette, material: BackdropMaterial) {
        draw_bar_material_surface(
            &self.dc,
            x,
            y,
            w,
            h,
            r,
            tint,
            pal,
            material,
            None,
            None,
            self.acrylic_noise_brush.as_ref(),
        );
    }

    #[inline]
    pub fn draw_bar_material(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    ) {
        self.draw_bar_material_ex(x, y, w, h, r, tint, pal, material, mica_wp, mica_crop_in_mon, None);
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn draw_bar_material_ex(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
        docked_edge: Option<crate::config::BarEdge>,
    ) {
        draw_bar_material_surface_ex(
            &self.dc,
            x,
            y,
            w,
            h,
            r,
            tint,
            pal,
            material,
            mica_wp,
            mica_crop_in_mon,
            self.acrylic_noise_brush.as_ref(),
            docked_edge,
        );
    }

    #[inline]
    pub fn fast_draw_text(&self, text: &str, fmt: &IDWriteTextFormat, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        if text.is_empty() {
            return;
        }
        let rc = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        with_utf16_stack(text, |wide| unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.DrawText(
                wide,
                fmt,
                &rc,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        });
    }

    pub fn fast_draw_chevron(&self, cx: f32, cy: f32, size: f32, stroke_w: f32, angle_deg: f32, color: Rgba) {
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            draw_chevron_with_brush(&self.dc, &self.brush, cx, cy, size, stroke_w, angle_deg);
        }
    }

    pub fn fast_draw_tooltip(
        &self,
        engine: &RenderEngine,
        text: &str,
        anchor_cx: f32,
        anchor_y: f32,
        point_down: bool,
        min_x: f32,
        max_x: f32,
        pal: &ThemePalette,
    ) -> D2D_RECT_F {
        draw_tooltip_bubble(engine, &self.dc, text, anchor_cx, anchor_y, point_down, min_x, max_x, pal)
    }

    fn bind_backbuffer(&mut self) -> windows::core::Result<()> {
        unsafe {
            self.dc.SetTarget(None);
            self.target_bmp = None;
            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bmp = self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.dc.SetTarget(&bmp);
            self.target_bmp = Some(bmp);
            Ok(())
        }
    }

    pub fn resize(&mut self, width: i32, height: i32) -> windows::core::Result<()> {
        let w = width.max(1);
        let h = height.max(1);
        if w == self.width && h == self.height {
            return Ok(());
        }
        clear_active_dc_brush(&self.dc);
        unsafe {
            if self.in_draw.replace(false) {
                let _ = self.dc.EndDraw(None, None);
            }
            self.dc.SetTarget(None);
            self.target_bmp = None;
            if self.swap_chain
                .ResizeBuffers(self.buffer_count, w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0))
                .is_err()
            {
                self.width = w;
                self.height = h;
                return self.recover();
            }
            self.width = w;
            self.height = h;
            self.needs_recover_redraw = true;
            self.bind_backbuffer()
        }
    }

    /// Ensures the swapchain backs at least `min_width x min_height` without shrinking,
    /// avoiding DXGI `ResizeBuffers` reallocations during width/height animations.
    pub fn ensure_capacity(&mut self, min_width: i32, min_height: i32) -> windows::core::Result<()> {
        let w = min_width.max(1);
        let h = min_height.max(1);
        if self.width >= w && self.height >= h {
            return Ok(());
        }
        self.resize(self.width.max(w), self.height.max(h))
    }

    /// Shrinks dormant hidden popup swap-chains down to 1×1 to release GPU/shared memory while hidden.
    pub fn shrink_for_hide(&mut self) {
        if self.width > 1 || self.height > 1 {
            let _ = self.resize(1, 1);
        }
    }

    pub fn begin_draw(&self, dpi_scale: f32) {
        set_active_dc_brush(&self.dc, &self.brush);
        unsafe {
            if self.in_draw.replace(true) {
                let _ = self.dc.EndDraw(None, None);
            }
            let dpi = 96.0 * dpi_scale.max(1.0);
            self.dc.SetUnitMode(D2D1_UNIT_MODE_DIPS);
            self.dc.SetDpi(dpi, dpi);
            self.dc.SetTransform(&Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: 0.0,
                M32: 0.0,
            });
            self.dc.BeginDraw();
            self.dc.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    pub fn set_visual_transform(&self, scale: f32, dx_px: f32, dy_px: f32, opacity: f32) {
        self.set_visual_transform_anchored(scale, 0.5, 0.5, dx_px, dy_px);
        let _ = opacity;
    }

    pub fn set_visual_transform_anchored(
        &self,
        scale: f32,
        pivot_x_frac: f32,
        pivot_y_frac: f32,
        dx_px: f32,
        dy_px: f32,
    ) {
        unsafe {
            let px = self.width as f32 * pivot_x_frac.clamp(0.0, 1.0);
            let py = self.height as f32 * pivot_y_frac.clamp(0.0, 1.0);
            let tx = px * (1.0 - scale) + dx_px;
            let ty = py * (1.0 - scale) + dy_px;
            let mat = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: tx,
                M32: ty,
            };
            let _ = self.visual.SetTransform2(&mat);
        }
    }

    pub fn commit_transform(&self) -> windows::core::Result<()> {
        unsafe {
            self.dcomp_device.Commit()?;
            Ok(())
        }
    }

    pub fn end_and_present(&mut self) -> windows::core::Result<()> {
        clear_active_dc_brush(&self.dc);
        unsafe {
            self.in_draw.set(false);
            if let Err(e) = self.dc.EndDraw(None, None) {
                self.recover_for_hr(Some(e.code()))?;
                return Ok(());
            }
            let hr = self.swap_chain.Present(0, DXGI_PRESENT(0));
            if hr.is_err() {
                self.recover_for_hr(Some(hr))?;
                return Ok(());
            }
            if let Err(e) = self.dcomp_device.Commit() {
                self.recover_for_hr(Some(e.code()))?;
                return Ok(());
            }
            self.needs_recover_redraw = false;
            Ok(())
        }
    }

    /// Presents the rendered frame and returns `true` only if presentation succeeded cleanly
    /// without needing a device-lost recovery redraw.
    pub fn present_clean(&mut self) -> bool {
        let res = self.end_and_present();
        let ok = res.is_ok() && !self.needs_recover_redraw;
        ok
    }

    pub fn is_device_lost(&self) -> bool {
        unsafe {
            self.dxgi_device
                .cast::<ID3D11Device>()
                .map(|d| d.GetDeviceRemovedReason().is_err())
                .unwrap_or(true)
        }
    }

    /// Idempotently detaches DirectComposition targets and D2D surface references BEFORE
    /// `DestroyWindow(self.hwnd)` runs, avoiding dead-device commits on lost adapters.
    pub fn detach_for_destroy(&mut self) {
        clear_active_dc_brush(&self.dc);
        clear_dc_render_caches(&self.dc);
        let lost = self.is_device_lost();
        unsafe {
            if self.in_draw.replace(false) {
                let _ = self.dc.EndDraw(None, None);
            }
            self.dc.SetTarget(None);
            self.target_bmp = None;
            let had_target = if let Some(old_tgt) = self.dcomp_target.take() {
                let _ = old_tgt.SetRoot(None);
                drop(old_tgt);
                true
            } else {
                false
            };
            let _ = self.visual.SetContent(None);
            if had_target && !lost {
                let _ = self.dcomp_device.Commit();
            }
        }
    }
}

impl Drop for DCompSurface {
    fn drop(&mut self) {
        self.detach_for_destroy();
    }
}

#[inline]
fn is_device_lost_hr(hr: windows::core::HRESULT) -> bool {
    matches!(
        hr.0 as u32,
        0x887A_0005 // DXGI_ERROR_DEVICE_REMOVED
            | 0x887A_0006 // DXGI_ERROR_DEVICE_HUNG
            | 0x887A_0007 // DXGI_ERROR_DEVICE_RESET
            | 0x887A_0020 // DXGI_ERROR_DRIVER_INTERNAL_ERROR
            | 0x8899_000C // D2DERR_RECREATE_TARGET
    )
}

#[derive(Clone, Copy)]
pub struct DrawCtx<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub brush: &'a ID2D1SolidColorBrush,
}

impl<'a> DrawCtx<'a> {
    #[inline]
    pub fn set_color(&self, color: Rgba) {
        unsafe {
            self.brush.SetColor(&color.to_d2d());
        }
    }

    #[inline]
    pub fn fill_round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
        if w <= 0.1 || h <= 0.1 {
            return;
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.FillRoundedRectangle(&rr, self.brush);
        }
    }

    #[inline]
    pub fn stroke_round_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        stroke: f32,
        color: Rgba,
    ) {
        if w <= 0.1 || h <= 0.1 {
            return;
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.DrawRoundedRectangle(&rr, self.brush, stroke, None);
        }
    }

    #[inline]
    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        if w <= 0.1 || h <= 0.1 {
            return;
        }
        let rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.FillRectangle(&rc, self.brush);
        }
    }

    #[inline]
    pub fn draw_glass_surface(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
    ) {
        self.fill_round_rect(x, y, w, h, r, tint);
        let rim = if material == BackdropMaterial::LiquidGlass && pal.liquid_specular {
            pal.specular
        } else {
            pal.border
        };
        self.stroke_round_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, (r - 0.5).max(0.0), 1.0, rim);
    }

    #[inline]
    pub fn draw_flyout_surface(
        &self,
        w: f32,
        h: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
    ) {
        draw_flyout_surface(self.dc, w, h, tint, pal, material);
    }

    #[inline]
    pub fn draw_flyout_surface_with_noise(
        &self,
        w: f32,
        h: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        noise_brush: Option<&ID2D1BitmapBrush1>,
    ) {
        draw_flyout_surface_ex(self.dc, w, h, tint, pal, material, noise_brush);
    }

    #[inline]
    pub fn draw_text(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Rgba,
    ) {
        if text.is_empty() || w <= 0.5 || h <= 0.5 {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.dc.DrawText(
                &wide,
                fmt,
                &rc,
                self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_fluent_slider(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fraction: f32,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        draw_fluent_slider(self.dc, x, y, w, h, fraction, pal, state);
    }

    pub fn draw_fluent_focus_ring(&self, r: HitRect, outer_r: f32, pal: &ThemePalette) {
        draw_fluent_focus_ring(self.dc, r, outer_r, pal);
    }

    pub fn draw_fluent_toggle(
        &self,
        x: f32,
        y: f32,
        on_progress: f32,
        pal: &ThemePalette,
        state: ControlVisualState,
    ) {
        let w = 40.0;
        let h = 20.0;
        let p = on_progress.clamp(0.0, 1.0);
        let track_off = if state == ControlVisualState::Hover {
            pal.card_hover
        } else if state == ControlVisualState::Pressed {
            pal.card_active
        } else {
            pal.switch_off.with_alpha(0.08)
        };
        let track_on = match state {
            ControlVisualState::Hover => Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.10),
            ControlVisualState::Pressed => Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.10),
            _ => pal.accent,
        };
        let track_col = Rgba::lerp(track_off, track_on, p);
        self.fill_round_rect(x, y, w, h, h * 0.5, track_col);
        if p < 0.85 {
            let bd = pal
                .border
                .with_alpha(((1.0 - p) * (pal.border.a * 2.6)).clamp(0.0, 0.55));
            self.stroke_round_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, (h - 1.0) * 0.5, 1.0, bd);
        }
        let knob_h = match state {
            ControlVisualState::Hover => 14.0,
            ControlVisualState::Pressed => 13.0,
            _ => 12.0,
        };
        let knob_w = match state {
            ControlVisualState::Pressed => 16.0,
            _ => knob_h,
        };
        let pad = (h - knob_h) * 0.5;
        let kx = x + pad + (w - pad * 2.0 - knob_w) * p;
        let ky = y + pad;
        let knob_col = if p > 0.5 {
            pal.accent_text
        } else {
            pal.text_secondary
        };
        self.fill_round_rect(kx, ky, knob_w, knob_h, knob_h * 0.5, knob_col);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_indeterminate_bar(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        phase_sec: f32,
        accent: Rgba,
        track: Rgba,
    ) {
        if w <= 1.0 || h <= 0.1 {
            return;
        }
        let rad = h * 0.5;
        self.fill_round_rect(x, y, w, h, rad, track);
        for (s, e) in indeterminate_bar_segments(phase_sec) {
            if e - s > 0.01 {
                let sx = x + w * s;
                let sw = (w * (e - s)).max(h);
                self.fill_round_rect(sx, y, sw.min((x + w - sx).max(0.0)), h, rad, accent);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_spinner_ring(
        &self,
        engine: &RenderEngine,
        cx: f32,
        cy: f32,
        radius: f32,
        stroke: f32,
        phase_sec: f32,
        color: Rgba,
    ) {
        let r = radius.max(2.0);
        self.stroke_round_rect(
            cx - r,
            cy - r,
            r * 2.0,
            r * 2.0,
            r,
            stroke,
            color.with_alpha(color.a * 0.22),
        );
        let rot_rad = phase_sec * 1.25 * std::f32::consts::TAU;
        let breath = (phase_sec * 2.6).sin() * 0.5 + 0.5;
        let sweep_deg = 85.0 + breath * 170.0;
        let sweep_rad = sweep_deg.to_radians();
        let start_rad = rot_rad;
        let end_rad = start_rad + sweep_rad;

        let p0 = D2D_POINT_2F {
            x: cx + r * start_rad.cos(),
            y: cy + r * start_rad.sin(),
        };
        let p1 = D2D_POINT_2F {
            x: cx + r * end_rad.cos(),
            y: cy + r * end_rad.sin(),
        };

        if let Ok(geo) = unsafe { engine.d2d_factory.CreatePathGeometry() } {
            let stroke_style = engine
                .d2d_factory
                .cast::<ID2D1Factory>()
                .ok()
                .and_then(|f| cached_round_cap_stroke_style(&f));
            self.set_color(color);
            unsafe {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: p1,
                        size: D2D_SIZE_F { width: r, height: r },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: if sweep_deg >= 180.0 {
                            D2D1_ARC_SIZE_LARGE
                        } else {
                            D2D1_ARC_SIZE_SMALL
                        },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    self.dc.DrawGeometry(&geo, self.brush, stroke, stroke_style.as_ref());
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_win11_wifi_icon(
        &self,
        engine: &RenderEngine,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        signal_pct: u32,
        secured: bool,
        enabled: bool,
        color: Rgba,
        cutout_bg: Rgba,
    ) {
        draw_win11_wifi_icon(
            self.dc, engine, x, y, w, h, signal_pct, secured, enabled, color, cutout_bg,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_rotating_text(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        angle_deg: f32,
        color: Rgba,
    ) {
        if angle_deg.abs() < 0.05 {
            self.draw_text(text, fmt, x, y, w, h, color);
            return;
        }
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let rad = angle_deg.to_radians();
        let cos = rad.cos();
        let sin = rad.sin();
        let rot = Matrix3x2 {
            M11: cos,
            M12: sin,
            M21: -sin,
            M22: cos,
            M31: cx - cx * cos + cy * sin,
            M32: cy - cx * sin - cy * cos,
        };
        unsafe {
            let mut prev = Matrix3x2::default();
            self.dc.GetTransform(&mut prev);
            let combined = Matrix3x2 {
                M11: rot.M11 * prev.M11 + rot.M12 * prev.M21,
                M12: rot.M11 * prev.M12 + rot.M12 * prev.M22,
                M21: rot.M21 * prev.M11 + rot.M22 * prev.M21,
                M22: rot.M21 * prev.M12 + rot.M22 * prev.M22,
                M31: rot.M31 * prev.M11 + rot.M32 * prev.M21 + prev.M31,
                M32: rot.M31 * prev.M12 + rot.M32 * prev.M22 + prev.M32,
            };
            self.dc.SetTransform(&combined);
            self.draw_text(text, fmt, x, y, w, h, color);
            self.dc.SetTransform(&prev);
        }
    }

    pub fn draw_animated_chevron(
        &self,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        angle_deg: f32,
        color: Rgba,
    ) {
        self.set_color(color);
        draw_chevron_with_brush(self.dc, self.brush, cx, cy, size, stroke_w, angle_deg);
    }
}

#[inline]
pub fn draw_bitmap(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap, dst: D2D_RECT_F) {
    draw_bitmap_alpha(dc, bmp, dst, 1.0);
}

#[inline]
pub fn draw_bitmap_alpha(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap, dst: D2D_RECT_F, opacity: f32) {
    unsafe {
        dc.DrawBitmap(
            bmp,
            Some(&dst),
            opacity.clamp(0.0, 1.0),
            D2D1_INTERPOLATION_MODE_LINEAR,
            None,
            None,
        );
    }
}

/// Draws a bitmap into `dst` with optional rounded/circular clipping and aspect-ratio preservation.
pub fn draw_bitmap_rounded(
    dc: &ID2D1DeviceContext,
    bmp: &ID2D1Bitmap,
    dst: D2D_RECT_F,
    radius: f32,
    cover: bool,
) {
    let dw = (dst.right - dst.left).max(1.0);
    let dh = (dst.bottom - dst.top).max(1.0);
    let sz = unsafe { bmp.GetSize() };
    let sw = sz.width.max(1.0);
    let sh = sz.height.max(1.0);

    let (actual_dst, src_crop) = if cover {
        let scale = (dw / sw).max(dh / sh);
        let vis_w = (dw / scale).min(sw);
        let vis_h = (dh / scale).min(sh);
        let sx = ((sw - vis_w) * 0.5).max(0.0);
        let sy = ((sh - vis_h) * 0.5).max(0.0);
        (
            dst,
            Some(D2D_RECT_F {
                left: sx,
                top: sy,
                right: (sx + vis_w).max(sx + 1.0),
                bottom: (sy + vis_h).max(sy + 1.0),
            }),
        )
    } else {
        let scale = (dw / sw).min(dh / sh);
        let tw = sw * scale;
        let th = sh * scale;
        let x0 = dst.left + (dw - tw) * 0.5;
        let y0 = dst.top + (dh - th) * 0.5;
        (
            D2D_RECT_F {
                left: x0,
                top: y0,
                right: x0 + tw,
                bottom: y0 + th,
            },
            None,
        )
    };

    let clip_rect = if cover { dst } else { actual_dst };
    let r = radius
        .min((clip_rect.right - clip_rect.left) * 0.5)
        .min((clip_rect.bottom - clip_rect.top) * 0.5);
    let mut layer_pushed = false;
    unsafe {
        if r > 0.5 {
            if let Ok(factory) = dc.GetFactory() {
                if let Ok(geo) = factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                    rect: clip_rect,
                    radiusX: r,
                    radiusY: r,
                }) {
                    let mut params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: clip_rect,
                        geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    dc.PushLayer(&params, None);
                    std::mem::ManuallyDrop::drop(&mut params.geometricMask);
                    layer_pushed = true;
                }
            }
        }
        dc.DrawBitmap(
            bmp,
            Some(&actual_dst),
            1.0,
            D2D1_INTERPOLATION_MODE_LINEAR,
            src_crop.as_ref().map(|r| r as *const D2D_RECT_F),
            None,
        );
        if layer_pushed {
            dc.PopLayer();
        }
    }
}

thread_local! {
    static ACTIVE_DC_BRUSH: std::cell::RefCell<Option<(usize, ID2D1SolidColorBrush)>> =
        const { std::cell::RefCell::new(None) };
    static APP_LOGO_BITMAP: std::cell::RefCell<Option<(usize, ID2D1Bitmap)>> =
        const { std::cell::RefCell::new(None) };
    static START_EMBLEM_UNIT_GEO: std::cell::RefCell<Option<(usize, ID2D1PathGeometry)>> =
        const { std::cell::RefCell::new(None) };
    static ROUND_CAP_STROKE_STYLE: std::cell::RefCell<Option<(usize, ID2D1StrokeStyle)>> =
        const { std::cell::RefCell::new(None) };
    static ROUND_JOIN_STROKE_STYLE: std::cell::RefCell<Option<(usize, ID2D1StrokeStyle)>> =
        const { std::cell::RefCell::new(None) };
    static UNIT_CHEVRON_GEO: std::cell::RefCell<Option<(usize, ID2D1PathGeometry)>> =
        const { std::cell::RefCell::new(None) };
    static WIC_FACTORY_CACHE: std::cell::RefCell<Option<windows::Win32::Graphics::Imaging::IWICImagingFactory>> =
        const { std::cell::RefCell::new(None) };
    static START_EMBLEM_GRAD_CACHE: std::cell::RefCell<Vec<((usize, [u32; 8]), ID2D1LinearGradientBrush)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static LINEAR_GRAD_CACHE: std::cell::RefCell<[Option<(LinearGradKey, ID2D1LinearGradientBrush)>; 24]> =
        const { std::cell::RefCell::new([const { None }; 24]) };
    static MICA_BITMAP_BRUSH_CACHE: std::cell::RefCell<Vec<((usize, usize), ID2D1BitmapBrush1)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

const MAX_CACHED_GRAD_STOPS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
struct LinearGradKey {
    dc_raw: usize,
    coords: [i32; 4],
    stop_count: u8,
    stops: [[u32; 5]; MAX_CACHED_GRAD_STOPS],
}

impl LinearGradKey {
    fn new(dc_raw: usize, p0: D2D_POINT_2F, p1: D2D_POINT_2F, stops: &[(f32, Rgba)]) -> Self {
        debug_assert!(stops.len() <= MAX_CACHED_GRAD_STOPS);
        let q = |v: f32| (v * 10.0).round() as i32;
        let mut key = Self {
            dc_raw,
            coords: [q(p0.x), q(p0.y), q(p1.x), q(p1.y)],
            stop_count: stops.len() as u8,
            stops: [[0; 5]; MAX_CACHED_GRAD_STOPS],
        };
        for (encoded, &(pos, color)) in key.stops.iter_mut().zip(stops) {
            let [r, g, b, a] = rgba_bits(color);
            *encoded = [pos.to_bits(), r, g, b, a];
        }
        key
    }
}

#[inline]
fn rgba_bits(c: Rgba) -> [u32; 4] {
    [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]
}

#[inline]
pub fn clear_render_thread_caches() {
    WIC_FACTORY_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    ROUND_CAP_STROKE_STYLE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    ROUND_JOIN_STROKE_STYLE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    UNIT_CHEVRON_GEO.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    ACTIVE_DC_BRUSH.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    APP_LOGO_BITMAP.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    START_EMBLEM_UNIT_GEO.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
    START_EMBLEM_GRAD_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            g.clear();
        }
    });
    LINEAR_GRAD_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            for e in g.iter_mut() {
                *e = None;
            }
        }
    });
    MICA_BITMAP_BRUSH_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            g.clear();
        }
    });
    shutdown_shared_winrt_compositor();
}

fn cached_wic_factory() -> Option<windows::Win32::Graphics::Imaging::IWICImagingFactory> {
    use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    WIC_FACTORY_CACHE.with(|cell| {
        if let Ok(g) = cell.try_borrow() {
            if let Some(f) = g.as_ref() {
                return Some(f.clone());
            }
        }
        let f: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
                .ok()?;
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some(f.clone());
        }
        Some(f)
    })
}

#[inline]
fn clear_dc_render_caches(dc: &ID2D1DeviceContext) {
    let raw = dc.as_raw() as usize;
    APP_LOGO_BITMAP.with_borrow_mut(|cache| {
        if cache.as_ref().is_some_and(|(context, _)| *context == raw) {
            *cache = None;
        }
    });
    START_EMBLEM_GRAD_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            g.retain(|((r, _), _)| *r != raw);
        }
    });
    LINEAR_GRAD_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            for entry in g.iter_mut() {
                if entry.as_ref().is_some_and(|(k, _)| k.dc_raw == raw) {
                    *entry = None;
                }
            }
        }
    });
    MICA_BITMAP_BRUSH_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            g.retain(|((context, _), _)| *context != raw);
        }
    });
}

#[inline]
fn set_active_dc_brush(dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush) {
    let raw = dc.as_raw() as usize;
    ACTIVE_DC_BRUSH.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((raw, brush.clone()));
        }
    });
}

#[inline]
fn clear_active_dc_brush(dc: &ID2D1DeviceContext) {
    let raw = dc.as_raw() as usize;
    ACTIVE_DC_BRUSH.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if matches!(&*g, Some((r, _)) if *r == raw) {
                *g = None;
            }
        }
    });
}

#[inline]
pub fn brush(dc: &ID2D1DeviceContext, color: Rgba) -> Option<ID2D1SolidColorBrush> {
    let raw = dc.as_raw() as usize;
    let cached = ACTIVE_DC_BRUSH.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().and_then(|(r, b)| (*r == raw).then(|| b.clone())))
    });
    if let Some(b) = cached {
        unsafe {
            b.SetColor(&color.to_d2d());
        }
        return Some(b);
    }
    unsafe { dc.CreateSolidColorBrush(&color.to_d2d(), None).ok() }
}

pub fn fill_round_rect(dc: &ID2D1DeviceContext, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
    if let Some(b) = brush(dc, color) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.FillRoundedRectangle(&rr, &b) };
    }
}

pub fn fill_circle(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, color: Rgba) {
    if r <= 0.0 {
        return;
    }
    if let Some(b) = brush(dc, color) {
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.FillEllipse(&ell, &b) };
    }
}

pub fn stroke_circle(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    r: f32,
    stroke_w: f32,
    color: Rgba,
) {
    if r <= 0.0 || stroke_w <= 0.0 {
        return;
    }
    if let Some(b) = brush(dc, color) {
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.DrawEllipse(&ell, &b, stroke_w, None) };
    }
}

/// Draws a crisp 2×3 six-dot drag grip centered at `(cx, cy)`.
pub fn draw_drag_grip(dc: &ID2D1DeviceContext, cx: f32, cy: f32, color: Rgba) {
    let dot = 2.6f32;
    let r = 1.3f32;
    for &ox in &[-2.5f32, 2.5f32] {
        for &oy in &[-5.0f32, 0.0f32, 5.0f32] {
            fill_round_rect(dc, cx + ox - dot * 0.5, cy + oy - dot * 0.5, dot, dot, r, color);
        }
    }
}

pub fn stroke_round_rect(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke: f32,
    color: Rgba,
) {
    if let Some(b) = brush(dc, color) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.DrawRoundedRectangle(&rr, &b, stroke, None) };
    }
}

pub fn fill_rect(dc: &ID2D1DeviceContext, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
    if let Some(b) = brush(dc, color) {
        let rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe { dc.FillRectangle(&rc, &b) };
    }
}

/// Subtle ambient drop shadow strictly for large elevated cards and floating surfaces.
pub fn draw_soft_shadow(dc: &ID2D1DeviceContext, x: f32, y: f32, w: f32, h: f32, r: f32, intensity: f32) {
    let alpha = intensity.clamp(0.0, 1.0);
    if alpha <= 0.01 {
        return;
    }
    fill_round_rect(
        dc,
        x - 1.0,
        y + 2.0,
        w + 2.0,
        h + 2.0,
        r + 1.0,
        Rgba::new(0, 0, 0, 0.11 * alpha),
    );
}

#[derive(Clone)]
pub struct MicaWallpaperCache {
    pub key: String,
    pub bmp: Option<ID2D1Bitmap>,
    pub fit: WallpaperFit,
    pub fallback: Rgba,
}

pub const LIVE_BAR_LUMA_COLS: usize = 32;

/// Recovers the underlying backdrop luminance behind a translucent glass tint overlay:
/// `measured ≈ backdrop * (1 - a) + tint * a` -> `backdrop = (measured - tint * a) / (1 - a)`.
#[inline]
pub fn invert_glass_strip_luma(measured_luma: f32, tint_luma: f32, tint_a: f32) -> f32 {
    let a = tint_a.clamp(0.0, 1.0);
    if a < 0.85 {
        ((measured_luma - tint_luma.clamp(0.0, 1.0) * a) / (1.0 - a).max(0.15)).clamp(0.0, 1.0)
    } else {
        measured_luma.clamp(0.0, 1.0)
    }
}

/// Applies a mild [0.2, 0.6, 0.2] 3-tap horizontal filter to dampen single-pixel edge jitter.
pub fn smooth_luma_strip_3tap(raw: &[f32]) -> Vec<f32> {
    if raw.len() <= 2 {
        return raw.to_vec();
    }
    let last = raw.len() - 1;
    (0..raw.len())
        .map(|i| {
            let l = raw[i.saturating_sub(1)];
            let c = raw[i];
            let r = raw[(i + 1).min(last)];
            (0.2 * l + 0.6 * c + 0.2 * r).clamp(0.0, 1.0)
        })
        .collect()
}

/// Samples mean luminance across normalized horizontal range `[u0, u1]` within a 1D strip.
pub fn sample_luma_strip_range(strip: &[f32], u0: f32, u1: f32) -> f32 {
    if strip.is_empty() {
        return 0.5;
    }
    let a = u0.clamp(0.0, 1.0);
    let b = u1.clamp(0.0, 1.0);
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let n = strip.len();
    let c0 = ((lo * n as f32).floor() as usize).min(n - 1);
    let c1 = ((hi * n as f32).ceil() as usize).saturating_sub(1).clamp(c0, n - 1);
    let mut sum = 0.0f32;
    for &v in &strip[c0..=c1] {
        sum += v;
    }
    (sum / (c1 - c0 + 1) as f32).clamp(0.0, 1.0)
}

fn create_top_down_dib(mem_dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u8)> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits_ptr = std::ptr::null_mut();
    unsafe {
        let hdib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()?;
        if hdib.is_invalid() {
            return None;
        }
        if bits_ptr.is_null() {
            let _ = DeleteObject(hdib);
            return None;
        }
        Some((hdib, bits_ptr.cast()))
    }
}

struct LiveLumaScratch {
    mem_dc: HDC,
    hdib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits_ptr: *mut u8,
}

impl LiveLumaScratch {
    fn new() -> Option<Self> {
        unsafe {
            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.is_invalid() {
                return None;
            }
            let Some((hdib, bits_ptr)) = create_top_down_dib(mem_dc, LIVE_BAR_LUMA_COLS as i32, 1) else {
                let _ = DeleteDC(mem_dc);
                return None;
            };
            let old_bmp = SelectObject(mem_dc, hdib);
            if old_bmp.is_invalid() {
                let _ = DeleteObject(hdib);
                let _ = DeleteDC(mem_dc);
                return None;
            }
            let _ = SetStretchBltMode(mem_dc, HALFTONE);
            let _ = SetBrushOrgEx(mem_dc, 0, 0, None);
            Some(Self { mem_dc, hdib, old_bmp, bits_ptr })
        }
    }
}

impl Drop for LiveLumaScratch {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.mem_dc, self.old_bmp);
            let _ = DeleteObject(self.hdib);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

thread_local! {
    static LIVE_LUMA_SCRATCH: std::cell::RefCell<Option<LiveLumaScratch>> =
        const { std::cell::RefCell::new(None) };
}

/// Samples a thin live screen strip directly behind the translucent glass bar using `StretchBlt`
/// into a 32x1 DIB, recovering per-column backdrop luminance with tint compensation.
pub fn sample_live_bar_strip_luma(
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    tint_luma: f32,
    tint_a: f32,
) -> Option<Vec<f32>> {
    if w_px < 16 || h_px < 1 {
        return None;
    }
    LIVE_LUMA_SCRATCH.with(|cell| {
        let mut cached = cell.try_borrow_mut().ok()?;
        if cached.is_none() {
            *cached = Some(LiveLumaScratch::new()?);
        }
        let scratch = cached.as_ref()?;
        unsafe {
            let screen_dc = GetDC(HWND::default());
            if screen_dc.is_invalid() {
                return None;
            }
            let copied = StretchBlt(
                scratch.mem_dc, 0, 0, LIVE_BAR_LUMA_COLS as i32, 1,
                screen_dc, x_px, y_px, w_px, h_px, SRCCOPY,
            ).as_bool();
            let _ = ReleaseDC(HWND::default(), screen_dc);
            let _ = GdiFlush();
            if !copied {
                return None;
            }
            let px = std::slice::from_raw_parts(scratch.bits_ptr, LIVE_BAR_LUMA_COLS * 4);
            let mut raw = [0.0; LIVE_BAR_LUMA_COLS];
            for (luma, bgra) in raw.iter_mut().zip(px.chunks_exact(4)) {
                let b = bgra[0] as f32 / 255.0;
                let g = bgra[1] as f32 / 255.0;
                let r = bgra[2] as f32 / 255.0;
                let measured = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
                *luma = invert_glass_strip_luma(measured, tint_luma, tint_a);
            }
            Some(smooth_luma_strip_3tap(&raw))
        }
    })
}

#[derive(Clone, Debug)]
pub struct WallpaperLumaGrid {
    pub width: usize,
    pub height: usize,
    pub lumas: Vec<f32>,
}

impl WallpaperLumaGrid {
    pub fn uniform(luma: f32) -> Self {
        Self {
            width: 1,
            height: 1,
            lumas: vec![luma.clamp(0.0, 1.0)],
        }
    }

    pub fn from_bgra_with_fit(
        pixels: &[u8],
        src_w: usize,
        src_h: usize,
        mon_w: usize,
        mon_h: usize,
        fit: WallpaperFit,
        fallback: Rgba,
    ) -> Self {
        let fb_luma = (0.2126 * fallback.r + 0.7152 * fallback.g + 0.0722 * fallback.b).clamp(0.0, 1.0);
        if src_w == 0 || src_h == 0 || pixels.len() < src_w * src_h * 4 {
            return Self::uniform(fb_luma);
        }
        const GRID_W: usize = 32;
        const GRID_H: usize = 18;
        let dw = mon_w.max(1) as f32;
        let dh = mon_h.max(1) as f32;
        let sw = src_w as f32;
        let sh = src_h as f32;
        let dst_aspect = dw / dh;
        let src_aspect = sw / sh;
        let mut lumas = Vec::with_capacity(GRID_W * GRID_H);

        for gy in 0..GRID_H {
            let ny = (gy as f32 + 0.5) / GRID_H as f32;
            for gx in 0..GRID_W {
                let nx = (gx as f32 + 0.5) / GRID_W as f32;
                let uv = match fit {
                    WallpaperFit::Stretch => Some((nx, ny)),
                    WallpaperFit::Fit => {
                        let sc = (dw / sw).min(dh / sh);
                        let rw = (sw * sc) / dw;
                        let rh = (sh * sc) / dh;
                        let lx = (1.0 - rw) * 0.5;
                        let ty = (1.0 - rh) * 0.5;
                        if nx >= lx && nx <= lx + rw && ny >= ty && ny <= ty + rh {
                            Some(((nx - lx) / rw.max(1e-4), (ny - ty) / rh.max(1e-4)))
                        } else {
                            None
                        }
                    }
                    WallpaperFit::Fill
                    | WallpaperFit::Span
                    | WallpaperFit::Center
                    | WallpaperFit::Tile => {
                        if src_aspect > dst_aspect {
                            let crop_u = (dst_aspect / src_aspect).clamp(0.01, 1.0);
                            let u0 = (1.0 - crop_u) * 0.5;
                            Some((u0 + nx * crop_u, ny))
                        } else {
                            let crop_v = (src_aspect / dst_aspect).clamp(0.01, 1.0);
                            let v0 = (1.0 - crop_v) * 0.5;
                            Some((nx, v0 + ny * crop_v))
                        }
                    }
                };
                let luma = if let Some((u, v)) = uv {
                    let sx = ((u.clamp(0.0, 1.0)) * (src_w - 1) as f32).round() as usize;
                    let sy = ((v.clamp(0.0, 1.0)) * (src_h - 1) as f32).round() as usize;
                    let idx = (sy * src_w + sx) * 4;
                    let b = pixels[idx] as f32;
                    let g = pixels[idx + 1] as f32;
                    let r = pixels[idx + 2] as f32;
                    ((0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0).clamp(0.0, 1.0)
                } else {
                    fb_luma
                };
                lumas.push(luma);
            }
        }
        Self {
            width: GRID_W,
            height: GRID_H,
            lumas,
        }
    }

    pub fn sample_norm_rect(&self, u0: f32, u1: f32, v0: f32, v1: f32) -> f32 {
        if self.width == 0 || self.height == 0 || self.lumas.is_empty() {
            return 0.5;
        }
        let ua = u0.min(u1).clamp(0.0, 1.0);
        let ub = u0.max(u1).clamp(0.0, 1.0);
        let va = v0.min(v1).clamp(0.0, 1.0);
        let vb = v0.max(v1).clamp(0.0, 1.0);
        let x0 = ((ua * self.width as f32).floor() as usize).min(self.width - 1);
        let x1 = (((ub * self.width as f32).ceil() as usize).saturating_sub(1))
            .max(x0)
            .min(self.width - 1);
        let y0 = ((va * self.height as f32).floor() as usize).min(self.height - 1);
        let y1 = (((vb * self.height as f32).ceil() as usize).saturating_sub(1))
            .max(y0)
            .min(self.height - 1);
        let mut sum = 0.0f32;
        let mut cnt = 0usize;
        for y in y0..=y1 {
            for x in x0..=x1 {
                sum += self.lumas[y * self.width + x];
                cnt += 1;
            }
        }
        if cnt > 0 { (sum / cnt as f32).clamp(0.0, 1.0) } else { 0.5 }
    }
}

pub fn blur_mica_bgra(pixels: &mut [u8], width: usize, height: usize, radius: usize, passes: usize) {
    blur_bgra_box(pixels, width, height, radius, passes, 0.80);
}

pub fn build_mica_wallpaper_cache(
    dc: &ID2D1DeviceContext,
    mon: &crate::native::MonitorDesc,
    gen: u64,
) -> MicaWallpaperCache {
    let (src, fit, fallback) = query_monitor_wallpaper_info(mon);
    let bmp = match &src {
        WallpaperSource::Image(p) => load_mica_blurred_d2d_bitmap(dc, p, 64, 36),
        _ => None,
    };
    let key = match src {
        WallpaperSource::Image(p) => format!("{gen}:{p}"),
        WallpaperSource::SolidColor => format!("{gen}:solid"),
        WallpaperSource::Unavailable => format!("{gen}:none"),
    };
    MicaWallpaperCache { key, bmp, fit, fallback }
}

/// Returns authentic Windows 11 4-level + muted volume glyph from Segoe Fluent Icons.
pub fn volume_level_glyph(vol: f32, muted: bool) -> &'static str {
    if muted || vol < 0.01 {
        "\u{E74F}"
    } else if vol < 0.25 {
        "\u{E992}"
    } else if vol < 0.55 {
        "\u{E993}"
    } else if vol < 0.85 {
        "\u{E994}"
    } else {
        "\u{E767}"
    }
}

/// Returns authentic Windows 11 11-step horizontal battery glyph (`EBA0..=EBB5`).
pub fn battery_level_glyph(percent: u8, charging: bool) -> &'static str {
    const DISCHARGING: [&str; 11] = [
        "\u{EBA0}", "\u{EBA1}", "\u{EBA2}", "\u{EBA3}", "\u{EBA4}", "\u{EBA5}",
        "\u{EBA6}", "\u{EBA7}", "\u{EBA8}", "\u{EBA9}", "\u{EBAA}",
    ];
    const CHARGING: [&str; 11] = [
        "\u{EBAB}", "\u{EBAC}", "\u{EBAD}", "\u{EBAE}", "\u{EBAF}", "\u{EBB0}",
        "\u{EBB1}", "\u{EBB2}", "\u{EBB3}", "\u{EBB4}", "\u{EBB5}",
    ];
    let idx = ((percent.min(100) as usize + 5) / 10).min(10);
    if charging { CHARGING[idx] } else { DISCHARGING[idx] }
}

fn cached_start_emblem_geometry(factory: &windows::Win32::Graphics::Direct2D::ID2D1Factory) -> Option<ID2D1PathGeometry> {
    let fraw = factory.as_raw() as usize;
    if let Some(hit) = START_EMBLEM_UNIT_GEO.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().and_then(|(r, geo)| (*r == fraw).then(|| geo.clone())))
    }) {
        return Some(hit);
    }
    let pt = |vx: f32, vy: f32| D2D_POINT_2F { x: vx, y: vy };
    let arc_cw = |r: f32, target: D2D_POINT_2F| D2D1_ARC_SEGMENT {
        point: target,
        size: D2D_SIZE_F { width: r, height: r },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    };
    unsafe {
        let geo = factory.CreatePathGeometry().ok()?;
        let sink = geo.Open().ok()?;
        let r = 0.5f32;
        // Bottom-left pane (outer corner BL rounded)
        sink.BeginFigure(pt(5.5, 11.5), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(pt(0.5, 11.5));
        sink.AddArc(&arc_cw(r, pt(0.0, 11.0)));
        sink.AddLine(pt(0.0, 6.0));
        sink.AddLine(pt(5.5, 6.0));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);

        // Bottom-right pane (outer corner BR rounded)
        sink.BeginFigure(pt(11.5, 11.0), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddArc(&arc_cw(r, pt(11.0, 11.5)));
        sink.AddLine(pt(6.0, 11.5));
        sink.AddLine(pt(6.0, 6.0));
        sink.AddLine(pt(11.5, 6.0));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);

        // Top-left pane (outer corner TL rounded)
        sink.BeginFigure(pt(5.5, 5.5), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(pt(0.0, 5.5));
        sink.AddLine(pt(0.0, 0.5));
        sink.AddArc(&arc_cw(r, pt(0.5, 0.0)));
        sink.AddLine(pt(5.5, 0.0));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);

        // Top-right pane (outer corner TR rounded)
        sink.BeginFigure(pt(11.0, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddArc(&arc_cw(r, pt(11.5, 0.5)));
        sink.AddLine(pt(11.5, 5.5));
        sink.AddLine(pt(6.0, 5.5));
        sink.AddLine(pt(6.0, 0.0));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);

        let _ = sink.Close();
        START_EMBLEM_UNIT_GEO.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                *g = Some((fraw, geo.clone()));
            }
        });
        Some(geo)
    }
}

fn cached_start_emblem_brush(
    dc: &ID2D1DeviceContext,
    c_start: Rgba,
    c_end: Rgba,
) -> Option<ID2D1LinearGradientBrush> {
    let dc_raw = dc.as_raw() as usize;
    let s_bits = rgba_bits(c_start);
    let e_bits = rgba_bits(c_end);
    let key = (
        dc_raw,
        [
            s_bits[0], s_bits[1], s_bits[2], s_bits[3],
            e_bits[0], e_bits[1], e_bits[2], e_bits[3],
        ],
    );
    if let Some(hit) = START_EMBLEM_GRAD_CACHE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.iter().find(|(k, _)| *k == key).map(|(_, b)| b.clone()))
    }) {
        return Some(hit);
    }
    let stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: c_start.to_d2d() },
        D2D1_GRADIENT_STOP { position: 0.75, color: c_end.to_d2d() },
        D2D1_GRADIENT_STOP { position: 1.0, color: c_end.to_d2d() },
    ];
    unsafe {
        let col1 = dc
            .CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            )
            .ok()?;
        let col: ID2D1GradientStopCollection = col1.cast().ok()?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: 1.74259, y: 0.0 },
            endPoint: D2D_POINT_2F { x: 9.23502, y: 11.5 },
        };
        let lgb = dc.CreateLinearGradientBrush(&props, None, &col).ok()?;
        START_EMBLEM_GRAD_CACHE.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                if g.len() >= 8 {
                    g.remove(0);
                }
                g.push((key, lgb.clone()));
            }
        });
        Some(lgb)
    }
}

/// Draws the authentic Windows 11 4-pane Start emblem matching WindowsLogo.svg
/// (outer corners rounded, inner cross sharp 90°, continuous diagonal cyan-to-azure linear gradient).
pub fn draw_win11_start_emblem(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    dark: bool,
    hovered: bool,
    pressed: bool,
) {
    let sc = if pressed { 0.86 } else if hovered { 1.04 } else { 1.0 };
    let hover_t = if hovered && !pressed { 1.0 } else { 0.0 };
    draw_win11_start_emblem_animated(dc, cx, cy, size, dark, sc, hover_t);
}

/// Smoothly interpolated Windows 11 Start emblem driven by continuous spring scale & hover factors.
pub fn draw_win11_start_emblem_animated(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    dark: bool,
    scale_mul: f32,
    hover_t: f32,
) {
    let total = size * scale_mul.clamp(0.75, 1.35);
    let u = total / 11.5;
    let x0 = cx - total * 0.5;
    let y0 = cy - total * 0.5;
    let r = (0.5 * u).max(0.4);
    let boost = 0.06 * hover_t.clamp(0.0, 1.0);
    let lerp_white = |c: Rgba, t: f32| -> Rgba {
        if t <= 0.001 { c } else { Rgba::lerp(c, Rgba::new(255, 255, 255, 1.0), t) }
    };
    let (c_start, c_end) = if dark {
        (
            lerp_white(Rgba::new(100, 218, 255, 1.0), boost),
            lerp_white(Rgba::new(15, 134, 228, 1.0), boost),
        )
    } else {
        (
            lerp_white(Rgba::new(77, 210, 255, 1.0), boost),
            lerp_white(Rgba::new(0, 120, 212, 1.0), boost),
        )
    };

    unsafe {
        if let Ok(factory) = dc.GetFactory() {
            if let Some(geo) = cached_start_emblem_geometry(&factory) {
                let mut prev = Matrix3x2::default();
                dc.GetTransform(&mut prev);
                let combined = Matrix3x2 {
                    M11: u * prev.M11,
                    M12: u * prev.M12,
                    M21: u * prev.M21,
                    M22: u * prev.M22,
                    M31: x0 * prev.M11 + y0 * prev.M21 + prev.M31,
                    M32: x0 * prev.M12 + y0 * prev.M22 + prev.M32,
                };
                dc.SetTransform(&combined);
                if let Some(lgb) = cached_start_emblem_brush(dc, c_start, c_end) {
                    if let Ok(b) = lgb.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>() {
                        dc.FillGeometry(&geo, &b, None);
                        dc.SetTransform(&prev);
                        return;
                    }
                }
                if let Some(b) = brush(dc, c_end) {
                    dc.FillGeometry(&geo, &b, None);
                    dc.SetTransform(&prev);
                    return;
                }
                dc.SetTransform(&prev);
            }
        }
    }

    let q = 5.5 * u;
    let gap = 0.5 * u;
    fill_round_rect(dc, x0, y0, q, q, r, c_start);
    fill_round_rect(dc, x0 + q + gap, y0, q, q, r, Rgba::lerp(c_start, c_end, 0.5));
    fill_round_rect(dc, x0, y0 + q + gap, q, q, r, Rgba::lerp(c_start, c_end, 0.65));
    fill_round_rect(dc, x0 + q + gap, y0 + q + gap, q, q, r, c_end);
}

/// Draws a crisp anti-aliased Windows 11 magnifying glass search icon centered at `(cx, cy)`.
fn cached_round_cap_stroke_style(factory: &ID2D1Factory) -> Option<ID2D1StrokeStyle> {
    let fraw = factory.as_raw() as usize;
    if let Some(hit) = ROUND_CAP_STROKE_STYLE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|(f, _)| *f == fraw).map(|(_, s)| s.clone()))
    }) {
        return Some(hit);
    }
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        ..Default::default()
    };
    let style = unsafe { factory.CreateStrokeStyle(&props, None).ok()? };
    ROUND_CAP_STROKE_STYLE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((fraw, style.clone()));
        }
    });
    Some(style)
}

fn cached_round_join_stroke_style(factory: &ID2D1Factory) -> Option<ID2D1StrokeStyle> {
    let fraw = factory.as_raw() as usize;
    if let Some(hit) = ROUND_JOIN_STROKE_STYLE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|(f, _)| *f == fraw).map(|(_, s)| s.clone()))
    }) {
        return Some(hit);
    }
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        ..Default::default()
    };
    let style = unsafe { factory.CreateStrokeStyle(&props, None).ok()? };
    ROUND_JOIN_STROKE_STYLE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((fraw, style.clone()));
        }
    });
    Some(style)
}

/// Computes the 3 polyline vertices of a centroid-locked chevron at `(cx, cy)`.
/// `0°` points down (`v`), `180°` points up (`^`), `-90°` points right (`>`), `+90°` points left (`<`).
pub(crate) fn chevron_points(cx: f32, cy: f32, size: f32, angle_deg: f32) -> [(f32, f32); 3] {
    let hw = size * 0.44;
    let hh = size * 0.22;
    let rad = angle_deg.to_radians();
    let (sin, cos) = rad.sin_cos();
    let rot = |lx: f32, ly: f32| -> (f32, f32) { (cx + lx * cos - ly * sin, cy + lx * sin + ly * cos) };
    [rot(-hw, -hh), rot(0.0, hh), rot(hw, -hh)]
}

fn cached_unit_chevron_geo(factory: &ID2D1Factory) -> Option<ID2D1PathGeometry> {
    let fraw = factory.as_raw() as usize;
    if let Some(hit) = UNIT_CHEVRON_GEO.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|(f, _)| *f == fraw).map(|(_, geo)| geo.clone()))
    }) {
        return Some(hit);
    }
    let geo = unsafe { factory.CreatePathGeometry().ok()? };
    unsafe {
        let sink = geo.Open().ok()?;
        sink.BeginFigure(D2D_POINT_2F { x: -0.44, y: -0.22 }, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLine(D2D_POINT_2F { x: 0.0, y: 0.22 });
        sink.AddLine(D2D_POINT_2F { x: 0.44, y: -0.22 });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close().ok()?;
    }
    UNIT_CHEVRON_GEO.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((fraw, geo.clone()));
        }
    });
    Some(geo)
}

fn draw_chevron_with_brush(
    dc: &ID2D1DeviceContext,
    b: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    size: f32,
    stroke_w: f32,
    angle_deg: f32,
) {
    let eff_size = size.max(1e-3);
    unsafe {
        if let Ok(factory) = dc.GetFactory() {
            if let Some(geo) = cached_unit_chevron_geo(&factory) {
                let (sin, cos) = angle_deg.to_radians().sin_cos();
                let local_to_world = Matrix3x2 {
                    M11: eff_size * cos,
                    M12: eff_size * sin,
                    M21: -eff_size * sin,
                    M22: eff_size * cos,
                    M31: cx,
                    M32: cy,
                };
                let mut prev = Matrix3x2::default();
                dc.GetTransform(&mut prev);
                let combined = Matrix3x2 {
                    M11: local_to_world.M11 * prev.M11 + local_to_world.M12 * prev.M21,
                    M12: local_to_world.M11 * prev.M12 + local_to_world.M12 * prev.M22,
                    M21: local_to_world.M21 * prev.M11 + local_to_world.M22 * prev.M21,
                    M22: local_to_world.M21 * prev.M12 + local_to_world.M22 * prev.M22,
                    M31: local_to_world.M31 * prev.M11 + local_to_world.M32 * prev.M21 + prev.M31,
                    M32: local_to_world.M31 * prev.M12 + local_to_world.M32 * prev.M22 + prev.M32,
                };
                let style = cached_round_join_stroke_style(&factory);
                dc.SetTransform(&combined);
                dc.DrawGeometry(&geo, b, stroke_w / eff_size, style.as_ref());
                dc.SetTransform(&prev);
                return;
            }
            let [p0, p1, p2] = chevron_points(cx, cy, size, angle_deg);
            let style = cached_round_cap_stroke_style(&factory);
            let dp0 = D2D_POINT_2F { x: p0.0, y: p0.1 };
            let dp1 = D2D_POINT_2F { x: p1.0, y: p1.1 };
            let dp2 = D2D_POINT_2F { x: p2.0, y: p2.1 };
            dc.DrawLine(dp0, dp1, b, stroke_w, style.as_ref());
            dc.DrawLine(dp1, dp2, b, stroke_w, style.as_ref());
        }
    }
}

/// Draws a crisp centroid-locked vector chevron rotated smoothly by `angle_deg` (`0°` = down, `180°` = up).
pub fn draw_animated_chevron(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    stroke_w: f32,
    angle_deg: f32,
    color: Rgba,
) {
    if let Some(b) = brush(dc, color) {
        draw_chevron_with_brush(dc, &b, cx, cy, size, stroke_w, angle_deg);
    }
}

pub fn draw_win11_search_icon(dc: &ID2D1DeviceContext, cx: f32, cy: f32, size: f32, color: Rgba) {
    draw_win11_search_icon_animated(dc, cx, cy, size, color, 0.0, 0.0);
}

pub fn draw_win11_search_icon_animated(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    color: Rgba,
    hover_t: f32,
    press_t: f32,
) {
    let ht = hover_t.clamp(0.0, 1.0);
    let pt = press_t.clamp(0.0, 1.0);
    let eff_size = size * (1.0 + 0.05 * ht - 0.12 * pt);
    let angle_deg = -7.0 * ht;
    let draw_inner = || {
        let lens_d = eff_size * 0.66;
        let lens_r = lens_d * 0.5;
        let lens_cx = cx - eff_size * 0.12;
        let lens_cy = cy - eff_size * 0.12;
        let stroke = (eff_size * 0.11).clamp(1.3, 2.2);

        stroke_round_rect(
            dc,
            lens_cx - lens_r,
            lens_cy - lens_r,
            lens_d,
            lens_d,
            lens_r,
            stroke,
            color,
        );

        if let Some(b) = brush(dc, color) {
            let diag = std::f32::consts::FRAC_1_SQRT_2;
            let p0 = D2D_POINT_2F {
                x: lens_cx + lens_r * diag + stroke * 0.18,
                y: lens_cy + lens_r * diag + stroke * 0.18,
            };
            let p1 = D2D_POINT_2F {
                x: cx + eff_size * 0.42,
                y: cy + eff_size * 0.42,
            };
            unsafe {
                if let Ok(factory) = dc.GetFactory() {
                    if let Some(style) = cached_round_cap_stroke_style(&factory) {
                        dc.DrawLine(p0, p1, &b, stroke, &style);
                        return;
                    }
                }
                dc.DrawLine(p0, p1, &b, stroke, None);
            }
        }
    };

    if angle_deg.abs() < 0.05 {
        draw_inner();
        return;
    }
    let rad = angle_deg.to_radians();
    let (sin, cos) = rad.sin_cos();
    let rot = Matrix3x2 {
        M11: cos,
        M12: sin,
        M21: -sin,
        M22: cos,
        M31: cx - cx * cos + cy * sin,
        M32: cy - cx * sin - cy * cos,
    };
    unsafe {
        let mut prev = Matrix3x2::default();
        dc.GetTransform(&mut prev);
        let combined = Matrix3x2 {
            M11: rot.M11 * prev.M11 + rot.M12 * prev.M21,
            M12: rot.M11 * prev.M12 + rot.M12 * prev.M22,
            M21: rot.M21 * prev.M11 + rot.M22 * prev.M21,
            M22: rot.M21 * prev.M12 + rot.M22 * prev.M22,
            M31: rot.M31 * prev.M11 + rot.M32 * prev.M21 + prev.M31,
            M32: rot.M31 * prev.M12 + rot.M32 * prev.M22 + prev.M32,
        };
        dc.SetTransform(&combined);
        draw_inner();
        dc.SetTransform(&prev);
    }
}

/// Draws the authentic Windows 11 Task View icon: dark matte charcoal card bottom-left behind,
/// frosted translucent white card top-right in front.
pub fn draw_win11_task_view_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    dark: bool,
    hovered: bool,
    pressed: bool,
) {
    let sc = if pressed { 0.90 } else if hovered { 1.04 } else { 1.0 };
    let spread_t = if hovered && !pressed { 1.0 } else { 0.0 };
    draw_win11_task_view_icon_animated(dc, cx, cy, size, dark, spread_t, sc);
}

pub fn draw_win11_task_view_icon_animated(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    dark: bool,
    spread_t: f32,
    scale_mul: f32,
) {
    let spread = spread_t.clamp(0.0, 1.0);
    let s = size * scale_mul.clamp(0.75, 1.35);
    let card_w = s * 0.65;
    let card_h = s * 0.62;
    let r = (s * 0.11).clamp(1.6, 2.8);
    let dx = s * (0.14 + 0.055 * spread);
    let dy = s * (0.13 + 0.045 * spread);

    let bx = cx - card_w * 0.5 - dx;
    let by = cy - card_h * 0.5 + dy;
    let (back_top, back_bot, back_rim) = if dark {
        (
            Rgba::new(82, 86, 96, 0.94),
            Rgba::new(48, 52, 60, 0.96),
            Rgba::new(255, 255, 255, 0.14),
        )
    } else {
        (
            Rgba::new(62, 66, 72, 0.96),
            Rgba::new(26, 28, 32, 0.98),
            Rgba::new(0, 0, 0, 0.25),
        )
    };
    fill_vertical_gradient_round_rect(
        dc,
        bx,
        by,
        card_w,
        card_h,
        r,
        back_top,
        Rgba::lerp(back_top, back_bot, 0.5),
        back_bot,
    );
    stroke_round_rect(dc, bx + 0.5, by + 0.5, card_w - 1.0, card_h - 1.0, (r - 0.5).max(0.0), 0.7, back_rim);

    let fx = cx - card_w * 0.5 + dx;
    let fy = cy - card_h * 0.5 - dy;
    fill_round_rect(dc, fx - 0.5, fy + 1.2, card_w, card_h, r, Rgba::new(0, 0, 0, 0.16));
    let (front_top, front_bot, front_rim) = if dark {
        (
            Rgba::new(252, 253, 255, 0.90),
            Rgba::new(220, 226, 236, 0.80),
            Rgba::new(255, 255, 255, 0.85),
        )
    } else {
        (
            Rgba::new(255, 255, 255, 0.92),
            Rgba::new(230, 234, 240, 0.80),
            Rgba::new(255, 255, 255, 0.92),
        )
    };
    fill_vertical_gradient_round_rect(
        dc,
        fx,
        fy,
        card_w,
        card_h,
        r,
        front_top,
        Rgba::lerp(front_top, front_bot, 0.5),
        front_bot,
    );
    stroke_round_rect(dc, fx + 0.5, fy + 0.5, card_w - 1.0, card_h - 1.0, (r - 0.5).max(0.0), 0.8, front_rim);
}

/// Draws a crisp anti-aliased polyline chart.
pub fn draw_polyline(dc: &ID2D1DeviceContext, pts: &[(f32, f32)], stroke_w: f32, color: Rgba) {
    if pts.len() < 2 {
        return;
    }
    if let Some(b) = brush(dc, color) {
        unsafe {
            for win in pts.windows(2) {
                dc.DrawLine(
                    D2D_POINT_2F { x: win[0].0, y: win[0].1 },
                    D2D_POINT_2F { x: win[1].0, y: win[1].1 },
                    &b,
                    stroke_w,
                    None,
                );
            }
        }
    }
}

/// Draws a filled sparkline area + crisp top polyline inside `[x, y, w, h]`.
#[allow(clippy::too_many_arguments)]
pub fn draw_sparkline_area(
    dc: &ID2D1DeviceContext,
    d2d_factory: &ID2D1Factory1,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    values: &[f32],
    fill_color: Rgba,
    line_color: Rgba,
    stroke_w: f32,
) {
    if w < 3.0 || h < 3.0 {
        return;
    }
    if values.len() < 2 {
        let by = y + h - 1.5;
        draw_polyline(dc, &[(x, by), (x + w, by)], stroke_w.max(1.0), line_color);
        return;
    }
    let usable_h = (h - 2.0).max(1.0);
    let bottom = y + h;
    let count = values.len();
    let step = w / (count - 1) as f32;
    let mut pts = Vec::with_capacity(count);
    for (i, &val) in values.iter().enumerate() {
        let px = x + i as f32 * step;
        let py = bottom - usable_h * val.clamp(0.0, 1.0);
        pts.push((px, py));
    }

    unsafe {
        if let Ok(path) = d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F { x: x, y: bottom },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                for &(px, py) in &pts {
                    sink.AddLine(D2D_POINT_2F { x: px, y: py });
                }
                sink.AddLine(D2D_POINT_2F {
                    x: pts.last().map(|p| p.0).unwrap_or(x + w),
                    y: bottom,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    if let Some(fb) = brush(dc, fill_color) {
                        dc.FillGeometry(&path, &fb, None);
                    }
                }
            }
        }
    }
    draw_polyline(dc, &pts, stroke_w, line_color);
}

fn cached_linear_gradient_brush(
    dc: &ID2D1DeviceContext,
    p0: D2D_POINT_2F,
    p1: D2D_POINT_2F,
    stops: &[(f32, Rgba)],
) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Brush> {
    if stops.is_empty() {
        return None;
    }
    let to_d2d_stop = |&(position, color): &(f32, Rgba)| D2D1_GRADIENT_STOP {
        position,
        color: color.to_d2d(),
    };
    if stops.len() > MAX_CACHED_GRAD_STOPS {
        let d2d_stops: Vec<_> = stops.iter().map(to_d2d_stop).collect();
        return create_linear_gradient_brush(dc, p0, p1, &d2d_stops)?.cast().ok();
    }
    let key = LinearGradKey::new(dc.as_raw() as usize, p0, p1, stops);
    if let Some(hit) = LINEAR_GRAD_CACHE.with(|cell| {
        let mut cache = cell.try_borrow_mut().ok()?;
        let idx = cache.iter().position(|entry| entry.as_ref().is_some_and(|(k, _)| *k == key))?;
        cache[..=idx].rotate_right(1);
        cache[0].as_ref()?.1.cast().ok()
    }) {
        return Some(hit);
    }
    let mut d2d_stops = [D2D1_GRADIENT_STOP::default(); MAX_CACHED_GRAD_STOPS];
    for (slot, stop) in d2d_stops.iter_mut().zip(stops) {
        *slot = to_d2d_stop(stop);
    }
    let lgb = create_linear_gradient_brush(dc, p0, p1, &d2d_stops[..stops.len()])?;
    let result = lgb.cast().ok()?;
    LINEAR_GRAD_CACHE.with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            let slot = cache.iter().position(Option::is_none).unwrap_or(cache.len() - 1);
            cache[..=slot].rotate_right(1);
            cache[0] = Some((key, lgb));
        }
    });
    Some(result)
}

fn create_linear_gradient_brush(
    dc: &ID2D1DeviceContext,
    p0: D2D_POINT_2F,
    p1: D2D_POINT_2F,
    stops: &[D2D1_GRADIENT_STOP],
) -> Option<ID2D1LinearGradientBrush> {
    unsafe {
        let col1 = dc
            .CreateGradientStopCollection(
                stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            )
            .ok()?;
        let col: ID2D1GradientStopCollection = col1.cast().ok()?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: p0,
            endPoint: p1,
        };
        dc.CreateLinearGradientBrush(&props, None, &col).ok()
    }
}

pub fn fill_vertical_gradient_round_rect(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    top_col: Rgba,
    mid_col: Rgba,
    bot_col: Rgba,
) {
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let stops = [(0.0f32, top_col), (0.45f32, mid_col), (1.0f32, bot_col)];
    if let Some(b) = cached_linear_gradient_brush(
        dc,
        D2D_POINT_2F { x: 0.0, y },
        D2D_POINT_2F { x: 0.0, y: y + h },
        &stops,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.FillRoundedRectangle(&rr, &b) };
        return;
    }
    fill_round_rect(dc, x, y, w, h, r, mid_col);
}

fn draw_mica_wallpaper_crop(
    dc: &ID2D1DeviceContext,
    cache: &MicaWallpaperCache,
    dst: D2D_RECT_F,
    r: f32,
    crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    _alt: bool,
) {
    fill_round_rect(
        dc,
        dst.left,
        dst.top,
        dst.right - dst.left,
        dst.bottom - dst.top,
        r,
        cache.fallback.with_alpha(1.0),
    );
    let Some(ref bmp) = cache.bmp else {
        return;
    };
    let sz = unsafe { bmp.GetSize() };
    let sw = sz.width.max(1.0);
    let sh = sz.height.max(1.0);
    let (rel_l, rel_t, rel_r, rel_b) = if let Some((bar_rc, mw, mh)) = crop_in_mon {
        let mw = mw.max(1.0);
        let mh = mh.max(1.0);
        (
            (bar_rc.left / mw).clamp(0.0, 1.0),
            (bar_rc.top / mh).clamp(0.0, 1.0),
            (bar_rc.right / mw).clamp(0.0, 1.0),
            (bar_rc.bottom / mh).clamp(0.0, 1.0),
        )
    } else {
        (0.0, 0.88, 1.0, 1.0)
    };
    let src = D2D_RECT_F {
        left: rel_l * sw,
        top: rel_t * sh,
        right: (rel_r * sw).max(rel_l * sw + 1.0),
        bottom: (rel_b * sh).max(rel_t * sh + 1.0),
    };
    let sx = (dst.right - dst.left) / (src.right - src.left).max(1e-3);
    let sy = (dst.bottom - dst.top) / (src.bottom - src.top).max(1e-3);
    let transform = Matrix3x2 {
        M11: sx,
        M12: 0.0,
        M21: 0.0,
        M22: sy,
        M31: dst.left - src.left * sx,
        M32: dst.top - src.top * sy,
    };
    if let Some(b) = cached_mica_bitmap_brush(dc, bmp) {
        let rr = D2D1_ROUNDED_RECT { rect: dst, radiusX: r.max(0.0), radiusY: r.max(0.0) };
        unsafe {
            b.SetTransform(&transform);
            dc.FillRoundedRectangle(&rr, &b);
        }
    }
}

fn cached_mica_bitmap_brush(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap) -> Option<ID2D1BitmapBrush1> {
    let key = (dc.as_raw() as usize, bmp.as_raw() as usize);
    if let Some(b) = MICA_BITMAP_BRUSH_CACHE.with(|cell| {
        let mut cache = cell.try_borrow_mut().ok()?;
        let index = cache.iter().position(|(k, _)| *k == key)?;
        let entry = cache.remove(index);
        let b = entry.1.clone();
        cache.push(entry);
        Some(b)
    }) {
        return Some(b);
    }
    let props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
        extendModeX: D2D1_EXTEND_MODE_CLAMP,
        extendModeY: D2D1_EXTEND_MODE_CLAMP,
        interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
    };
    let b = unsafe { dc.CreateBitmapBrush(bmp, Some(&props), None) }.ok()?;
    MICA_BITMAP_BRUSH_CACHE.with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            if cache.len() >= 8 {
                cache.remove(0);
            }
            cache.push((key, b.clone()));
        }
    });
    Some(b)
}

pub fn stroke_linear_gradient_round_rect(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke_w: f32,
    stops: &[(f32, Rgba)],
    p0: D2D_POINT_2F,
    p1: D2D_POINT_2F,
) {
    if w <= 1.0 || h <= 1.0 || stops.is_empty() {
        return;
    }
    if let Some(b) = cached_linear_gradient_brush(dc, p0, p1, stops) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.DrawRoundedRectangle(&rr, &b, stroke_w, None) };
        return;
    }
    let fallback_col = stops[0].1;
    stroke_round_rect(dc, x, y, w, h, r, stroke_w, fallback_col);
}

fn push_rounded_rect_exclusion(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory,
    bounds: D2D_RECT_F,
    cutout: D2D1_ROUNDED_RECT,
) -> windows::core::Result<()> {
    unsafe {
        let outer = factory.CreateRectangleGeometry(&bounds)?;
        let inner = factory.CreateRoundedRectangleGeometry(&cutout)?;
        let mask = factory.CreatePathGeometry()?;
        let sink = mask.Open()?;
        outer.CombineWithGeometry(&inner, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)?;
        sink.Close()?;
        let mut params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: bounds,
            geometricMask: std::mem::ManuallyDrop::new(Some(mask.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&params, None);
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
    }
    Ok(())
}

fn fill_atrium_dock_shadow(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    shadow_strength: f32,
) {
    let sh = shadow_strength.clamp(0.0, 1.0);
    if sh <= 0.01 {
        return;
    }
    // Build an exterior-only mask (outer bounds minus the bar's rounded interior) so all 8
    // feathered shadow rings render strictly outside the Dock without muddying transparent glass.
    let max_spread = 11.5f32;
    let outer_bounds = D2D_RECT_F {
        left: x - max_spread - 2.0,
        top: y - max_spread - 2.0,
        right: x + w + max_spread + 2.0,
        bottom: y + h + max_spread + 8.0,
    };
    let interior = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
        radiusX: r,
        radiusY: r,
    };
    let layer_pushed = unsafe { dc.GetFactory() }
        .and_then(|factory| push_rounded_rect_exclusion(dc, &factory, outer_bounds, interior))
        .is_ok();

    let steps = 8usize;
    let min_spread = 1.0f32;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let spread = max_spread + (min_spread - max_spread) * t;
        let dist = 1.0 - t;
        let exp_w = (-dist * (0.95 + 0.45 * dist)).exp();
        let dy = 0.7 + spread * 0.22;
        let alpha = (0.072 * exp_w * sh).clamp(0.0, 0.22);
        if alpha > 0.002 {
            if layer_pushed {
                fill_round_rect(
                    dc,
                    x - spread,
                    y - spread * 0.45 + dy,
                    w + spread * 2.0,
                    h + spread * 1.15,
                    r + spread,
                    Rgba::new(0, 0, 0, alpha),
                );
            } else {
                // Safe exterior ring fallback if geometry combination wasn't created
                stroke_round_rect(
                    dc,
                    x - spread * 0.5,
                    y - spread * 0.25 + dy * 0.6,
                    w + spread,
                    h + spread * 0.7,
                    r + spread * 0.5,
                    1.6,
                    Rgba::new(0, 0, 0, alpha * 0.7),
                );
            }
        }
    }
    if layer_pushed {
        unsafe {
            dc.PopLayer();
        }
    }
}

/// Renders all 5 backdrop materials with distinct optical & textural treatments.
#[allow(clippy::too_many_arguments)]
pub fn draw_bar_material_surface(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    mica_wp: Option<&MicaWallpaperCache>,
    mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    noise_brush: Option<&ID2D1BitmapBrush1>,
) {
    draw_bar_material_surface_ex(
        dc, x, y, w, h, r, tint, pal, material, mica_wp, mica_crop_in_mon, noise_brush, None,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_bar_material_surface_ex(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    mica_wp: Option<&MicaWallpaperCache>,
    mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    noise_brush: Option<&ID2D1BitmapBrush1>,
    docked_edge: Option<crate::config::BarEdge>,
) {
    draw_bar_material_surface_inner(
        dc, x, y, w, h, r, tint, pal, material, mica_wp, mica_crop_in_mon, noise_brush, docked_edge, 0.0,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_bar_material_surface_inner(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    mica_wp: Option<&MicaWallpaperCache>,
    mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    noise_brush: Option<&ID2D1BitmapBrush1>,
    docked_edge: Option<BarEdge>,
    mica_hi_boost: f32,
) {
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let dst = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
    let p_tl = D2D_POINT_2F { x, y };
    let p_br = D2D_POINT_2F { x: x + w, y: y + h };
    let rim_radius = (r - 0.5).max(0.0);
    let dark_tint = (tint.r + tint.g + tint.b) < 1.3;
    let hi = if pal.liquid_specular { pal.glass_highlight.clamp(0.0, 1.0) } else { 0.15 };
    let rim = match material {
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt => {
            let alt = material == BackdropMaterial::MicaAlt;
            if let Some(wp) = mica_wp {
                draw_mica_wallpaper_crop(dc, wp, dst, r, mica_crop_in_mon, alt);
            } else {
                fill_vertical_gradient_round_rect(
                    dc,
                    x,
                    y,
                    w,
                    h,
                    r,
                    tint.with_alpha((tint.a + 0.08).min(0.98)),
                    tint.with_alpha(tint.a.max(0.84)),
                    tint.with_alpha((tint.a + 0.10).min(0.99)),
                );
            }
            fill_round_rect(dc, x, y, w, h, r, tint);
            let base_rim = if alt {
                pal.border.with_alpha((pal.border.a * 1.15).min(0.45))
            } else {
                pal.border
            };
            if mica_hi_boost > 0.10 {
                base_rim.with_alpha((base_rim.a + 0.16 * mica_hi_boost).min(0.65))
            } else {
                base_rim
            }
        }
        BackdropMaterial::Acrylic => {
            // Frosted Glass (Atrium preset): frosted tint & grain proportional to opacity + clean single outer rim
            if tint.a > 0.002 {
                fill_round_rect(dc, x, y, w, h, r, tint);
            }
            let tint_presence = (tint.a / 0.18).clamp(0.0, 1.0);
            let top_a = (0.028 * hi + 0.055 * tint_presence).min(0.095);
            let mid_a = 0.018 * tint_presence;
            let bot_a = (if dark_tint { 0.032 } else { 0.016 }) * tint_presence;
            if top_a > 0.002 || mid_a > 0.002 || bot_a > 0.002 {
                fill_vertical_gradient_round_rect(
                    dc,
                    x,
                    y,
                    w,
                    h,
                    r,
                    Rgba::new(255, 255, 255, top_a),
                    Rgba::new(255, 255, 255, mid_a),
                    Rgba::new(0, 0, 0, bot_a),
                );
            }
            let noise_op = (tint.a / 0.12).clamp(0.0, 1.0);
            if noise_op > 0.02 {
                if let Some(nb) = noise_brush {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: dst,
                        radiusX: r,
                        radiusY: r,
                    };
                    unsafe {
                        if let Ok(b) = nb.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>() {
                            b.SetOpacity(noise_op);
                            dc.FillRoundedRectangle(&rr, &b);
                            b.SetOpacity(1.0);
                        }
                    }
                }
            }
            if docked_edge.is_none() {
                let rim_tl = (0.20 + 0.28 * hi).clamp(0.14, 0.56);
                let rim_mid = (0.08 + 0.08 * hi).clamp(0.06, 0.20);
                let rim_br = (0.12 + 0.16 * hi).clamp(0.08, 0.36);
                stroke_linear_gradient_round_rect(
                    dc,
                    x + 0.5,
                    y + 0.5,
                    (w - 1.0).max(1.0),
                    (h - 1.0).max(1.0),
                    rim_radius,
                    1.0,
                    &[
                        (0.0, Rgba::new(255, 255, 255, rim_tl)),
                        (0.45, Rgba::new(255, 255, 255, rim_mid)),
                        (1.0, Rgba::new(255, 255, 255, rim_br)),
                    ],
                    p_tl,
                    p_br,
                );
                return;
            }
            if dark_tint {
                Rgba::new(255, 255, 255, (0.14 + 0.16 * hi).clamp(0.10, 0.32))
            } else {
                pal.border
            }
        }
        BackdropMaterial::LiquidGlass => {
            // Liquid Glass (Atrium glass.hlsl optical stack): clear core + flush top sheen + subtle bottom bevel + clean single outer rim
            if tint.a > 0.002 {
                fill_round_rect(dc, x, y, w, h, r, tint);
            }

            // Atrium glass.hlsl: Highlight * 0.045 * sheen^2 curved top sheen flush to outer glass edge
            let sheen_h = (h * 0.42).clamp(6.0, 22.0);
            let sheen_a = (0.045 * hi).clamp(0.0, 0.055);
            if sheen_a > 0.002 {
                fill_vertical_gradient_round_rect(
                    dc,
                    x,
                    y,
                    w,
                    sheen_h,
                    r,
                    Rgba::new(255, 255, 255, sheen_a),
                    Rgba::new(255, 255, 255, sheen_a * 0.22),
                    Rgba::new(255, 255, 255, 0.0),
                );
            }
            let bevel_a = (if dark_tint { 0.032 } else { 0.014 }) * (1.0 - 0.65 * tint.a).clamp(0.25, 1.0);
            if h >= 18.0 && bevel_a > 0.002 {
                let bot_h = (h * 0.28).clamp(5.0, 14.0);
                fill_vertical_gradient_round_rect(
                    dc,
                    x,
                    y + h - bot_h,
                    w,
                    bot_h,
                    r,
                    Rgba::new(0, 0, 0, 0.0),
                    Rgba::new(0, 0, 0, bevel_a * 0.35),
                    Rgba::new(0, 0, 0, bevel_a),
                );
            }

            if pal.liquid_specular && docked_edge.is_none() {
                let rim_tl = (0.34 + 0.50 * hi).clamp(0.26, 0.90);
                let rim_mid = (0.08 + 0.10 * hi).clamp(0.06, 0.22);
                let rim_br = (0.16 + 0.22 * hi).clamp(0.12, 0.44);
                stroke_linear_gradient_round_rect(
                    dc,
                    x + 0.5,
                    y + 0.5,
                    (w - 1.0).max(1.0),
                    (h - 1.0).max(1.0),
                    rim_radius,
                    1.0,
                    &[
                        (0.0, Rgba::new(255, 255, 255, rim_tl)),
                        (0.42, Rgba::new(255, 255, 255, rim_mid)),
                        (1.0, Rgba::new(255, 255, 255, rim_br)),
                    ],
                    p_tl,
                    p_br,
                );
                return;
            }
            if !pal.liquid_specular {
                pal.border
            } else if dark_tint {
                Rgba::new(255, 255, 255, (0.20 + 0.24 * hi).clamp(0.14, 0.48))
            } else {
                pal.border.with_alpha((pal.border.a + 0.08 * hi).min(0.28))
            }
        }
        BackdropMaterial::Solid => {
            fill_round_rect(dc, x, y, w, h, r, tint);
            pal.border
        }
    };
    match docked_edge {
        Some(BarEdge::Bottom) => fill_rect(dc, x, y, w, 1.0, rim),
        Some(BarEdge::Top) => fill_rect(dc, x, y + h - 1.0, w, 1.0, rim),
        None => {
            stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, rim_radius, 1.0, rim);
        }
    }
}

pub fn draw_glass_surface(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
) {
    draw_bar_material_surface(dc, x, y, w, h, r, tint, pal, material, None, None, None);
}

/// Renders the outer surface of a DWM-rounded flyout (`DWMWCP_ROUND`) seamlessly to the
/// client edges without drawing a mismatched inner rounded corner or concentric border.
pub fn draw_flyout_surface(
    dc: &ID2D1DeviceContext,
    w: f32,
    h: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
) {
    draw_flyout_surface_ex(dc, w, h, tint, pal, material, None);
}

/// Renders a flyout/popup surface with Liquid Glass specular inner rim, bottom depth bevel,
/// and Acrylic micro-grain noise overlay when available.
pub fn draw_flyout_surface_ex(
    dc: &ID2D1DeviceContext,
    w: f32,
    h: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    noise_brush: Option<&ID2D1BitmapBrush1>,
) {
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let caps = crate::native::os_capabilities();
    let r_card = if caps.supports_dwm_round_corners { 8.0 } else { 0.0 };
    fill_round_rect(dc, 0.0, 0.0, w, h, r_card, tint);
    let hi = if pal.liquid_specular { pal.glass_highlight.clamp(0.0, 1.0) } else { 0.0 };
    let top_a = match material {
        BackdropMaterial::LiquidGlass if pal.liquid_specular => (0.018 + 0.082 * hi).clamp(0.0, 0.10),
        BackdropMaterial::Acrylic => (0.012 + 0.038 * hi).clamp(0.0, 0.055),
        _ => 0.0,
    };
    if top_a > 0.002 {
        let sheen_h = (h * 0.28).clamp(16.0, 96.0);
        fill_vertical_gradient_round_rect(
            dc,
            0.0,
            0.0,
            w,
            sheen_h,
            r_card,
            Rgba::new(255, 255, 255, top_a),
            Rgba::new(255, 255, 255, top_a * 0.25),
            Rgba::new(255, 255, 255, 0.0),
        );
    }
    if matches!(material, BackdropMaterial::Acrylic | BackdropMaterial::LiquidGlass) {
        if let Some(nb) = noise_brush {
            let noise_op = if material == BackdropMaterial::Acrylic {
                (tint.a / 0.14).clamp(0.15, 0.85)
            } else {
                0.20
            };
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: w,
                    bottom: h,
                },
                radiusX: r_card,
                radiusY: r_card,
            };
            unsafe {
                if let Ok(b) = nb.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>() {
                    b.SetOpacity(noise_op);
                    dc.FillRoundedRectangle(&rr, &b);
                    b.SetOpacity(1.0);
                }
            }
        }
    }
    if material == BackdropMaterial::LiquidGlass && pal.liquid_specular {
        let bevel_a = (0.045 * (0.40 + 0.60 * hi)).clamp(0.016, 0.045);
        if h >= 24.0 {
            let bot_h = (h * 0.14).clamp(6.0, 16.0);
            fill_vertical_gradient_round_rect(
                dc,
                0.0,
                h - bot_h,
                w,
                bot_h,
                r_card,
                Rgba::new(0, 0, 0, 0.0),
                Rgba::new(0, 0, 0, bevel_a * 0.35),
                Rgba::new(0, 0, 0, bevel_a),
            );
        }
        let r_rim = if caps.supports_dwm_round_corners { 7.5 } else { 0.0 };
        let rim_tl = pal.specular.with_alpha((0.22 + 0.36 * hi).clamp(0.18, 0.58));
        let rim_mid = pal.border.with_alpha((0.16 + 0.14 * hi).clamp(0.12, 0.34));
        let rim_br = pal.specular.with_alpha((0.08 + 0.12 * hi).clamp(0.06, 0.22));
        stroke_linear_gradient_round_rect(
            dc,
            0.5,
            0.5,
            (w - 1.0).max(1.0),
            (h - 1.0).max(1.0),
            r_rim,
            1.0,
            &[(0.0, rim_tl), (0.45, rim_mid), (1.0, rim_br)],
            D2D_POINT_2F { x: 0.0, y: 0.0 },
            D2D_POINT_2F { x: w, y: h },
        );
        return;
    }
    if !caps.supports_dwm_round_corners {
        stroke_round_rect(dc, 0.5, 0.5, w - 1.0, h - 1.0, 0.0, 1.0, pal.border);
    }
}

/// Atrium-inspired layered floating dock glass with soft outer shadow, top sheen and directional specular rim.
#[allow(clippy::too_many_arguments)]
pub fn draw_atrium_dock_glass(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    shadow_strength: f32,
    highlight_strength: f32,
) {
    draw_atrium_dock_glass_ex(
        dc,
        x,
        y,
        w,
        h,
        r,
        tint,
        pal,
        material,
        shadow_strength,
        highlight_strength,
        None,
        None,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_atrium_dock_glass_ex(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    tint: Rgba,
    pal: &ThemePalette,
    material: BackdropMaterial,
    shadow_strength: f32,
    highlight_strength: f32,
    mica_wp: Option<&MicaWallpaperCache>,
    mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
    noise_brush: Option<&ID2D1BitmapBrush1>,
) {
    fill_atrium_dock_shadow(dc, x, y, w, h, r, shadow_strength);

    let hi = if pal.liquid_specular {
        highlight_strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut dock_pal = *pal;
    dock_pal.glass_highlight = hi;

    draw_bar_material_surface_inner(
        dc,
        x,
        y,
        w,
        h,
        r,
        tint,
        &dock_pal,
        material,
        mica_wp,
        mica_crop_in_mon,
        noise_brush,
        None,
        hi,
    );
}

#[derive(Debug, PartialEq, Eq)]
struct DockSurfaceCacheKey {
    bar_w_px: u32,
    bar_h_px: u32,
    scale_bits: u32,
    r_bits: u32,
    material: BackdropMaterial,
    tint: [u32; 4],
    border: [u32; 4],
    liquid_specular: bool,
    shadow_strength_bits: u32,
    highlight_bits: u32,
    dark: bool,
    docked_edge: Option<BarEdge>,
    mica_key: Option<String>,
    mica_crop_bits: Option<[u32; 6]>,
    device_gen: u64,
}

/// Caches a floating dock or docked taskbar's glass plate (and dock shadow) for its surface's device generation.
#[derive(Default)]
pub struct DockSurfaceCache {
    key: Option<DockSurfaceCacheKey>,
    bitmap: Option<ID2D1Bitmap1>,
    pad_l_dip: f32,
    pad_t_dip: f32,
    tex_w_dip: f32,
    tex_h_dip: f32,
}

impl DockSurfaceCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn invalidate(&mut self) {
        self.key = None;
        self.bitmap = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        dc: &ID2D1DeviceContext,
        dpi_scale: f32,
        device_gen: u64,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        shadow_strength: f32,
        highlight_strength: f32,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
        noise_brush: Option<&ID2D1BitmapBrush1>,
    ) {
        self.draw_inner(
            dc,
            dpi_scale,
            device_gen,
            x,
            y,
            w,
            h,
            r,
            tint,
            pal,
            material,
            shadow_strength,
            highlight_strength,
            mica_wp,
            mica_crop_in_mon,
            noise_brush,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_docked(
        &mut self,
        dc: &ID2D1DeviceContext,
        dpi_scale: f32,
        device_gen: u64,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
        noise_brush: Option<&ID2D1BitmapBrush1>,
        docked_edge: BarEdge,
    ) {
        self.draw_inner(
            dc,
            dpi_scale,
            device_gen,
            x,
            y,
            w,
            h,
            0.0,
            tint,
            pal,
            material,
            0.0,
            pal.glass_highlight,
            mica_wp,
            mica_crop_in_mon,
            noise_brush,
            Some(docked_edge),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_inner(
        &mut self,
        dc: &ID2D1DeviceContext,
        dpi_scale: f32,
        device_gen: u64,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Rgba,
        pal: &ThemePalette,
        material: BackdropMaterial,
        shadow_strength: f32,
        highlight_strength: f32,
        mica_wp: Option<&MicaWallpaperCache>,
        mica_crop_in_mon: Option<(D2D_RECT_F, f32, f32)>,
        noise_brush: Option<&ID2D1BitmapBrush1>,
        docked_edge: Option<BarEdge>,
    ) {
        let (pad_l, pad_t, pad_r, pad_b) = if docked_edge.is_some() {
            (0.0f32, 0.0f32, 0.0f32, 0.0f32)
        } else {
            (14.0f32, 14.0f32, 14.0f32, 20.0f32)
        };

        let scale = dpi_scale.max(1.0);
        let bar_w_px = (w * scale).round().max(1.0) as u32;
        let bar_h_px = (h * scale).round().max(1.0) as u32;
        let (mica_key, mica_crop_bits) = if matches!(material, BackdropMaterial::Mica | BackdropMaterial::MicaAlt) {
            let crop_bits = mica_crop_in_mon.map(|(rc, mw, mh)| {
                [rc.left, rc.top, rc.right, rc.bottom, mw, mh].map(f32::to_bits)
            });
            (mica_wp.map(|wp| wp.key.clone()), crop_bits)
        } else {
            (None, None)
        };
        let key = DockSurfaceCacheKey {
            bar_w_px,
            bar_h_px,
            scale_bits: scale.to_bits(),
            r_bits: r.to_bits(),
            material,
            tint: rgba_bits(tint),
            border: rgba_bits(pal.border),
            liquid_specular: pal.liquid_specular,
            shadow_strength_bits: shadow_strength.to_bits(),
            highlight_bits: highlight_strength.to_bits(),
            dark: pal.text_primary.r > 0.5,
            docked_edge,
            mica_key,
            mica_crop_bits,
            device_gen,
        };

        if self.key.as_ref() != Some(&key) || self.bitmap.is_none() {
            self.invalidate();
            let pad_l_px = (pad_l * scale).ceil() as u32;
            let pad_t_px = (pad_t * scale).ceil() as u32;
            let pad_r_px = (pad_r * scale).ceil() as u32;
            let pad_b_px = (pad_b * scale).ceil() as u32;
            let tex_w = bar_w_px.saturating_add(pad_l_px).saturating_add(pad_r_px).max(1);
            let tex_h = bar_h_px.saturating_add(pad_t_px).saturating_add(pad_b_px).max(1);
            let pad_l_dip = pad_l_px as f32 / scale;
            let pad_t_dip = pad_t_px as f32 / scale;
            let dpi = 96.0 * scale;

            let bitmap = (|| unsafe {
                // The main context is already drawing. Use another context on the same device.
                let d2d_dev = dc.GetDevice().ok()?;
                let off_dc = d2d_dev.CreateDeviceContext(Default::default()).ok()?;
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: dpi,
                    dpiY: dpi,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                    ..Default::default()
                };
                let bmp = off_dc.CreateBitmap(D2D_SIZE_U { width: tex_w, height: tex_h }, None, 0, &props).ok()?;
                off_dc.SetTarget(&bmp);
                off_dc.SetUnitMode(D2D1_UNIT_MODE_DIPS);
                off_dc.SetDpi(dpi, dpi);
                off_dc.BeginDraw();
                off_dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                if let Some(edge) = docked_edge {
                    draw_bar_material_surface_ex(
                        &off_dc,
                        pad_l_dip,
                        pad_t_dip,
                        w,
                        h,
                        r,
                        tint,
                        pal,
                        material,
                        mica_wp,
                        mica_crop_in_mon,
                        noise_brush,
                        Some(edge),
                    );
                } else {
                    draw_atrium_dock_glass_ex(
                        &off_dc,
                        pad_l_dip,
                        pad_t_dip,
                        w,
                        h,
                        r,
                        tint,
                        pal,
                        material,
                        shadow_strength,
                        highlight_strength,
                        mica_wp,
                        mica_crop_in_mon,
                        noise_brush,
                    );
                }
                let end_ok = off_dc.EndDraw(None, None).is_ok();
                off_dc.SetTarget(None);
                clear_dc_render_caches(&off_dc);
                end_ok.then_some(bmp)
            })();
            if let Some(bmp) = bitmap {
                self.bitmap = Some(bmp);
                self.key = Some(key);
                self.pad_l_dip = pad_l_dip;
                self.pad_t_dip = pad_t_dip;
                self.tex_w_dip = tex_w as f32 / scale;
                self.tex_h_dip = tex_h as f32 / scale;
            }
        }

        if let Some(bmp) = self.bitmap.as_ref() {
            let left = x - self.pad_l_dip;
            let top = y - self.pad_t_dip;
            let dst = D2D_RECT_F { left, top, right: left + self.tex_w_dip, bottom: top + self.tex_h_dip };
            unsafe { dc.DrawBitmap(bmp, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None) };
        } else if let Some(edge) = docked_edge {
            draw_bar_material_surface_ex(
                dc,
                x,
                y,
                w,
                h,
                r,
                tint,
                pal,
                material,
                mica_wp,
                mica_crop_in_mon,
                noise_brush,
                Some(edge),
            );
        } else {
            draw_atrium_dock_glass_ex(
                dc, x, y, w, h, r, tint, pal, material, shadow_strength, highlight_strength,
                mica_wp, mica_crop_in_mon, noise_brush,
            );
        }
    }
}

/// Draws a clear Windows 11 style Do-Not-Disturb bell + "zZ" badge icon.
pub fn draw_dnd_bell_zz(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fg: Rgba,
    active: bool,
) {
    draw_text(dc, "\u{EA8F}", &engine.fonts.icon_sm, x + 1.0, y + 1.5, w - 8.0, h - 2.0, fg);
    let z_col = if active { fg } else { fg.with_alpha((fg.a * 0.85).max(0.5)) };
    draw_text(
        dc,
        "zZ",
        &engine.fonts.clock_date,
        x + w - 16.0,
        y + 2.0,
        14.0,
        13.0,
        z_col,
    );
}

fn draw_text_with_options(
    dc: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Rgba,
    opts: windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS,
) {
    if text.is_empty() || w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(b) = brush(dc, color) {
        let rc = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        with_utf16_stack(text, |wide| unsafe {
            dc.DrawText(
                wide,
                fmt,
                &rc,
                &b,
                opts,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        });
    }
}

pub fn draw_text(
    dc: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Rgba,
) {
    draw_text_with_options(
        dc,
        text,
        fmt,
        x,
        y,
        w,
        h,
        color,
        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    );
}

pub fn draw_text_clipped(
    dc: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Rgba,
) {
    draw_text_with_options(
        dc,
        text,
        fmt,
        x,
        y,
        w,
        h,
        color,
        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlVisualState {
    Rest,
    Hover,
    Pressed,
    Dragging,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperFit {
    Fill,
    Fit,
    Stretch,
    Tile,
    Center,
    Span,
}

#[derive(Clone)]
pub struct WallpaperSnapshot {
    pub bmp: Option<ID2D1Bitmap>,
    pub bmp_blur_light: Option<ID2D1Bitmap>,
    pub bmp_blur_heavy: Option<ID2D1Bitmap>,
    pub fallback_color: Rgba,
    pub fit: WallpaperFit,
    pub key: String,
}

/// Queries the active Windows 11 desktop wallpaper image path, fit mode, and fallback desktop color for a monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WallpaperSource {
    Image(String),
    SolidColor,
    Unavailable,
}

pub fn query_monitor_wallpaper_info(mon: &crate::native::MonitorDesc) -> (WallpaperSource, WallpaperFit, Rgba) {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{GetSysColor, COLOR_DESKTOP};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_LOCAL_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        DesktopWallpaper, IDesktopWallpaper, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN,
        DWPOS_STRETCH, DWPOS_TILE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_UPDATEINIFILE, SPI_GETDESKWALLPAPER,
    };

    let sys_rgb = unsafe { GetSysColor(COLOR_DESKTOP) };
    let mut fallback_col = Rgba::new((sys_rgb & 0xFF) as u8, ((sys_rgb >> 8) & 0xFF) as u8, ((sys_rgb >> 16) & 0xFF) as u8, 1.0);
    let mut found_path: Option<String> = None;
    let mut target_mon_outcome: Option<WallpaperSource> = None;
    let mut saw_configured_missing = false;
    let mut confirmed_solid = false;
    let mut fit = WallpaperFit::Fill;

    unsafe {
        let co_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Ok(dw) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_LOCAL_SERVER) {
            if let Ok(cr) = dw.GetBackgroundColor() {
                fallback_col = Rgba::new(
                    (cr.0 & 0xFF) as u8,
                    ((cr.0 >> 8) & 0xFF) as u8,
                    ((cr.0 >> 16) & 0xFF) as u8,
                    1.0,
                );
            }
            if let Ok(pos) = dw.GetPosition() {
                fit = match pos {
                    x if x == DWPOS_CENTER => WallpaperFit::Center,
                    x if x == DWPOS_TILE => WallpaperFit::Tile,
                    x if x == DWPOS_STRETCH => WallpaperFit::Stretch,
                    x if x == DWPOS_FIT => WallpaperFit::Fit,
                    x if x == DWPOS_SPAN => WallpaperFit::Span,
                    x if x == DWPOS_FILL => WallpaperFit::Fill,
                    _ => WallpaperFit::Fill,
                };
            }
            if let Ok(cnt) = dw.GetMonitorDevicePathCount() {
                let mut first_valid: Option<String> = None;
                for i in 0..cnt {
                    let Ok(mon_id) = dw.GetMonitorDevicePathAt(i) else { continue };
                    let rect_matches = dw
                        .GetMonitorRECT(PCWSTR(mon_id.0))
                        .map(|rc| {
                            rc.left == mon.bounds.left
                                && rc.top == mon.bounds.top
                                && rc.right == mon.bounds.right
                                && rc.bottom == mon.bounds.bottom
                        })
                        .unwrap_or(false);
                    if let Ok(wp) = dw.GetWallpaper(PCWSTR(mon_id.0)) {
                        let s = wp.to_string().unwrap_or_default().trim().to_string();
                        CoTaskMemFree(Some(wp.0 as *const _));
                        if rect_matches {
                            target_mon_outcome = Some(if s.is_empty() {
                                confirmed_solid = true;
                                WallpaperSource::SolidColor
                            } else if std::path::Path::new(&s).exists() {
                                WallpaperSource::Image(s)
                            } else {
                                saw_configured_missing = true;
                                WallpaperSource::Unavailable
                            });
                            CoTaskMemFree(Some(mon_id.0 as *const _));
                            break;
                        } else if s.is_empty() {
                            // Other monitor is solid; leave target monitor status undecided.
                        } else if std::path::Path::new(&s).exists() {
                            if first_valid.is_none() {
                                first_valid = Some(s);
                            }
                        } else if first_valid.is_none() {
                            saw_configured_missing = true;
                        }
                    }
                    CoTaskMemFree(Some(mon_id.0 as *const _));
                }
                if target_mon_outcome.is_none() && found_path.is_none() {
                    found_path = first_valid;
                }
            }
            if target_mon_outcome.is_none() && found_path.is_none() {
                if let Ok(wp) = dw.GetWallpaper(PCWSTR::null()) {
                    let s = wp.to_string().unwrap_or_default().trim().to_string();
                    CoTaskMemFree(Some(wp.0 as *const _));
                    if s.is_empty() {
                        confirmed_solid = true;
                    } else if std::path::Path::new(&s).exists() {
                        found_path = Some(s);
                    } else {
                        saw_configured_missing = true;
                    }
                }
            }
        }
        if co_ok {
            CoUninitialize();
        }
    }

    if target_mon_outcome.is_none() && found_path.is_none() {
        let mut buf = [0u16; 520];
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETDESKWALLPAPER,
                buf.len() as u32,
                Some(buf.as_mut_ptr() as *mut _),
                SPIF_UPDATEINIFILE,
            )
            .is_ok()
        };
        if ok {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..len]).trim().to_string();
            if s.is_empty() {
                confirmed_solid = true;
            } else if std::path::Path::new(&s).exists() {
                found_path = Some(s);
            } else {
                saw_configured_missing = true;
            }
        }
    }

    if target_mon_outcome.is_none() && found_path.is_none() && !confirmed_solid && !saw_configured_missing {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let p = std::path::PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Themes")
                .join("TranscodedWallpaper");
            if p.exists() {
                found_path = Some(p.to_string_lossy().into_owned());
            }
        }
    }

    let source = target_mon_outcome.unwrap_or_else(|| {
        if let Some(p) = found_path {
            WallpaperSource::Image(p)
        } else if saw_configured_missing || !confirmed_solid {
            WallpaperSource::Unavailable
        } else {
            WallpaperSource::SolidColor
        }
    });

    (source, fit, fallback_col)
}

/// Decodes and scales an image file via WIC into a Direct2D bitmap capped at `max_w x max_h`.
pub fn load_wallpaper_d2d_bitmap(
    dc: &ID2D1DeviceContext,
    path: &str,
    max_w: u32,
    max_h: u32,
) -> Option<ID2D1Bitmap> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };

    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    let wide = to_wide(path);
    unsafe {
        let wic = cached_wic_factory()?;
        let dec = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&mut sw, &mut sh).ok()?;
        if sw == 0 || sh == 0 {
            return None;
        }
        let scale = (max_w.max(64) as f32 / sw as f32)
            .min(max_h.max(64) as f32 / sh as f32)
            .min(1.0);
        let tw = ((sw as f32 * scale).round() as u32).max(1);
        let th = ((sh as f32 * scale).round() as u32).max(1);

        let conv = wic.CreateFormatConverter().ok()?;
        if tw != sw || th != sh {
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
            conv.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        } else {
            conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        }

        let stride = tw * 4;
        let mut pixels = vec![0u8; (stride * th) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut pixels).ok()?;
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
            dc,
            D2D_SIZE_U { width: tw, height: th },
            Some(pixels.as_ptr() as *const _),
            stride,
            &props,
        )
        .ok()
    }
}

pub fn decode_wallpaper_scaled_bgra(
    path: &str,
    max_w: u32,
    max_h: u32,
) -> Option<(Vec<u8>, u32, u32)> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };

    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    let wide = to_wide(path);
    unsafe {
        let wic = cached_wic_factory()?;
        let dec = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&mut sw, &mut sh).ok()?;
        if sw == 0 || sh == 0 {
            return None;
        }
        let scale = (max_w.max(32) as f32 / sw as f32)
            .min(max_h.max(18) as f32 / sh as f32)
            .min(1.0);
        let tw = ((sw as f32 * scale).round() as u32).max(1);
        let th = ((sh as f32 * scale).round() as u32).max(1);

        let conv = wic.CreateFormatConverter().ok()?;
        if tw != sw || th != sh {
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
            conv.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        } else {
            conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        }

        let stride = tw * 4;
        let mut pixels = vec![0u8; (stride * th) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut pixels).ok()?;
        Some((pixels, tw, th))
    }
}

/// Decodes a wallpaper once to produce a luminance grid and a blurred premultiplied BGRA buffer.
pub fn decode_wallpaper_for_luma_and_mica(
    path: &str,
    mon_w: usize,
    mon_h: usize,
    fit: WallpaperFit,
    fallback: Rgba,
    max_w: u32,
    max_h: u32,
) -> Option<(WallpaperLumaGrid, Vec<u8>, u32, u32)> {
    let (mut pixels, tw, th) = decode_wallpaper_scaled_bgra(path, max_w.max(32), max_h.max(18))?;
    let grid = WallpaperLumaGrid::from_bgra_with_fit(
        &pixels, tw as usize, th as usize, mon_w, mon_h, fit, fallback,
    );
    blur_mica_bgra(&mut pixels, tw as usize, th as usize, 5, 3);
    Some((grid, pixels, tw, th))
}

/// Queries a monitor's wallpaper once and prepares its luminance and Mica resources together.
pub fn build_monitor_wallpaper_luma_and_mica(
    dc: &ID2D1DeviceContext,
    mon: &crate::native::MonitorDesc,
    gen: u64,
) -> (Option<WallpaperLumaGrid>, MicaWallpaperCache) {
    let (source, fit, fallback) = query_monitor_wallpaper_info(mon);
    let (key, grid, bmp) = match source {
        WallpaperSource::Image(path) => {
            let decoded = decode_wallpaper_for_luma_and_mica(
                &path, mon.width_px().max(1) as usize, mon.height_px().max(1) as usize,
                fit, fallback, 64, 36,
            );
            let (grid, bmp) = if let Some((grid, pixels, w, h)) = decoded {
                (Some(grid), bgra_to_d2d_bitmap(dc, w, h, &pixels, None))
            } else {
                (None, None)
            };
            (format!("{gen}:{path}"), grid, bmp)
        }
        WallpaperSource::SolidColor => {
            let grid = WallpaperLumaGrid::uniform(0.2126 * fallback.r + 0.7152 * fallback.g + 0.0722 * fallback.b);
            (format!("{gen}:solid"), Some(grid), None)
        }
        WallpaperSource::Unavailable => (format!("{gen}:none"), None, None),
    };
    (grid, MicaWallpaperCache { key, bmp, fit, fallback })
}

pub fn sample_monitor_wallpaper_luma_grid(
    mon: &crate::native::MonitorDesc,
) -> Option<WallpaperLumaGrid> {
    let (src, fit, fallback) = query_monitor_wallpaper_info(mon);
    match src {
        WallpaperSource::Image(p) => {
            let (pixels, tw, th) = decode_wallpaper_scaled_bgra(&p, 64, 36)?;
            Some(WallpaperLumaGrid::from_bgra_with_fit(
                &pixels,
                tw as usize,
                th as usize,
                mon.width_px().max(1) as usize,
                mon.height_px().max(1) as usize,
                fit,
                fallback,
            ))
        }
        WallpaperSource::SolidColor => Some(WallpaperLumaGrid::uniform(
            0.2126 * fallback.r + 0.7152 * fallback.g + 0.0722 * fallback.b,
        )),
        WallpaperSource::Unavailable => None,
    }
}

/// Decodes and softens a wallpaper image into a blurred ambient Mica bitmap.
pub fn load_mica_blurred_d2d_bitmap(
    dc: &ID2D1DeviceContext,
    path: &str,
    max_w: u32,
    max_h: u32,
) -> Option<ID2D1Bitmap> {
    let (mut pixels, tw, th) = decode_wallpaper_scaled_bgra(path, max_w.max(32), max_h.max(18))?;
    blur_mica_bgra(&mut pixels, tw as usize, th as usize, 5, 3);
    let stride = tw * 4;
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
            dc,
            D2D_SIZE_U { width: tw, height: th },
            Some(pixels.as_ptr() as *const _),
            stride,
            &props,
        )
        .ok()
    }
}

/// Decodes a wallpaper image once into sharp + light-blur (Liquid Glass) + heavy-blur (Frosted/Mica) bitmaps.
pub fn load_wallpaper_preview_triple(
    dc: &ID2D1DeviceContext,
    path: &str,
    max_w: u32,
    max_h: u32,
) -> Option<(ID2D1Bitmap, ID2D1Bitmap, ID2D1Bitmap)> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, WICBitmapDitherTypeNone,
        WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };

    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    let wide = to_wide(path);
    unsafe {
        let wic = cached_wic_factory()?;
        let dec = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&mut sw, &mut sh).ok()?;
        if sw == 0 || sh == 0 {
            return None;
        }
        let make_scaled = |cap_w: u32, cap_h: u32| -> Option<(u32, u32, Vec<u8>)> {
            let scale = (cap_w.max(32) as f32 / sw as f32)
                .min(cap_h.max(18) as f32 / sh as f32)
                .min(1.0);
            let tw = ((sw as f32 * scale).round() as u32).max(16);
            let th = ((sh as f32 * scale).round() as u32).max(9);
            let conv = wic.CreateFormatConverter().ok()?;
            if tw != sw || th != sh {
                let scaler = wic.CreateBitmapScaler().ok()?;
                scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
                conv.Initialize(
                    &scaler,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            } else {
                let src_base: IWICBitmapSource = frame.cast().ok()?;
                conv.Initialize(
                    &src_base,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            }
            let stride = tw * 4;
            let mut px = vec![0u8; (stride * th) as usize];
            conv.CopyPixels(std::ptr::null(), stride, &mut px).ok()?;
            Some((tw, th, px))
        };

        let (tw0, th0, px_sharp) = make_scaled(max_w.max(64), max_h.max(64))?;
        let (tw1, th1, mut px_light) = make_scaled(320, 180)?;
        blur_bgra_box(&mut px_light, tw1 as usize, th1 as usize, 3, 2, 1.08);
        let (tw2, th2, mut px_heavy) = make_scaled(160, 90)?;
        blur_bgra_box(&mut px_heavy, tw2 as usize, th2 as usize, 6, 3, 0.94);

        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let to_bmp = |w: u32, h: u32, data: &[u8]| -> Option<ID2D1Bitmap> {
            windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
                dc,
                D2D_SIZE_U { width: w, height: h },
                Some(data.as_ptr() as *const _),
                w * 4,
                &props,
            )
            .ok()
        };
        let b_sharp = to_bmp(tw0, th0, &px_sharp)?;
        let b_light = to_bmp(tw1, th1, &px_light)?;
        let b_heavy = to_bmp(tw2, th2, &px_heavy)?;
        Some((b_sharp, b_light, b_heavy))
    }
}

/// Draws a region of a wallpaper bitmap clipped cleanly to a rounded bar rectangle.
pub fn draw_wallpaper_crop_rounded(
    dc: &ID2D1DeviceContext,
    bmp: &ID2D1Bitmap,
    fit: WallpaperFit,
    dst: D2D_RECT_F,
    r: f32,
    crop_in_stage: (D2D_RECT_F, f32, f32),
    opacity: f32,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.005 || dst.right <= dst.left || dst.bottom <= dst.top {
        return;
    }
    let (crop_rc, stage_w, stage_h) = crop_in_stage;
    let st_w = stage_w.max(1.0);
    let st_h = stage_h.max(1.0);
    let sz = unsafe { bmp.GetSize() };
    let sw = sz.width.max(1.0);
    let sh = sz.height.max(1.0);

    let full_src = match fit {
        WallpaperFit::Stretch | WallpaperFit::Fit => D2D_RECT_F { left: 0.0, top: 0.0, right: sw, bottom: sh },
        WallpaperFit::Fill | WallpaperFit::Span | WallpaperFit::Center | WallpaperFit::Tile => {
            let dst_aspect = st_w / st_h;
            let src_aspect = sw / sh;
            if src_aspect > dst_aspect {
                let cw = sh * dst_aspect;
                let lx = (sw - cw) * 0.5;
                D2D_RECT_F { left: lx, top: 0.0, right: lx + cw, bottom: sh }
            } else {
                let ch = sw / dst_aspect;
                let ty = (sh - ch) * 0.5;
                D2D_RECT_F { left: 0.0, top: ty, right: sw, bottom: ty + ch }
            }
        }
    };
    let fx_w = (full_src.right - full_src.left).max(1.0);
    let fx_h = (full_src.bottom - full_src.top).max(1.0);
    let u0 = (crop_rc.left / st_w).clamp(0.0, 1.0);
    let v0 = (crop_rc.top / st_h).clamp(0.0, 1.0);
    let u1 = (crop_rc.right / st_w).clamp(u0, 1.0);
    let v1 = (crop_rc.bottom / st_h).clamp(v0, 1.0);
    let src = D2D_RECT_F {
        left: full_src.left + u0 * fx_w,
        top: full_src.top + v0 * fx_h,
        right: (full_src.left + u1 * fx_w).max(full_src.left + u0 * fx_w + 1.0),
        bottom: (full_src.top + v1 * fx_h).max(full_src.top + v0 * fx_h + 1.0),
    };

    let mut layer_pushed = false;
    unsafe {
        if r > 0.5 {
            if let Ok(factory) = dc.GetFactory() {
                if let Ok(geo) = factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                    rect: dst,
                    radiusX: r,
                    radiusY: r,
                }) {
                    let mut params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: dst,
                        geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    dc.PushLayer(&params, None);
                    std::mem::ManuallyDrop::drop(&mut params.geometricMask);
                    layer_pushed = true;
                }
            }
        }
        dc.DrawBitmap(
            bmp,
            Some(&dst),
            op,
            D2D1_INTERPOLATION_MODE_LINEAR,
            Some(&src),
            None,
        );
        if layer_pushed {
            dc.PopLayer();
        }
    }
}

/// Draws a decoded wallpaper bitmap cleanly into `dst` according to its desktop fit mode.
pub fn draw_wallpaper_cover(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap, dst: D2D_RECT_F, fit: WallpaperFit) {
    let dw = (dst.right - dst.left).max(1.0);
    let dh = (dst.bottom - dst.top).max(1.0);
    let sz = unsafe { bmp.GetSize() };
    let sw = sz.width.max(1.0);
    let sh = sz.height.max(1.0);

    let (eff_dst, src) = match fit {
        WallpaperFit::Stretch => (dst, D2D_RECT_F { left: 0.0, top: 0.0, right: sw, bottom: sh }),
        WallpaperFit::Fit => {
            let sc = (dw / sw).min(dh / sh);
            let rw = sw * sc;
            let rh = sh * sc;
            let lx = dst.left + (dw - rw) * 0.5;
            let ty = dst.top + (dh - rh) * 0.5;
            (
                D2D_RECT_F { left: lx, top: ty, right: lx + rw, bottom: ty + rh },
                D2D_RECT_F { left: 0.0, top: 0.0, right: sw, bottom: sh },
            )
        }
        WallpaperFit::Fill | WallpaperFit::Span | WallpaperFit::Center | WallpaperFit::Tile => {
            let dst_aspect = dw / dh;
            let src_aspect = sw / sh;
            let src_rc = if src_aspect > dst_aspect {
                let crop_w = sh * dst_aspect;
                let lx = (sw - crop_w) * 0.5;
                D2D_RECT_F { left: lx, top: 0.0, right: lx + crop_w, bottom: sh }
            } else {
                let crop_h = sw / dst_aspect;
                let ty = (sh - crop_h) * 0.5;
                D2D_RECT_F { left: 0.0, top: ty, right: sw, bottom: ty + crop_h }
            };
            (dst, src_rc)
        }
    };
    unsafe {
        dc.DrawBitmap(
            bmp,
            Some(&eff_dst),
            1.0,
            D2D1_INTERPOLATION_MODE_LINEAR,
            Some(&src),
            None,
        );
    }
}

/// Draws a thin WinUI 3 vertical accent indicator pill for NavigationView selected items.
pub fn draw_fluent_nav_indicator(dc: &ID2D1DeviceContext, x: f32, row_y: f32, row_h: f32, accent: Rgba) {
    let ih = 16.0f32.min((row_h - 8.0).max(10.0));
    let iy = row_y + (row_h - ih) * 0.5;
    fill_round_rect(dc, x, iy, 3.0, ih, 1.5, accent);
}

/// Authentic WinUI 3 Fluent slider with dynamic inner thumb expansion (hover) & contraction / thick ring (press/drag).
pub fn draw_fluent_slider(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fraction: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
) {
    let hover_t = if state == ControlVisualState::Hover { 1.0 } else { 0.0 };
    let press_t = if matches!(state, ControlVisualState::Pressed | ControlVisualState::Dragging) {
        1.0
    } else {
        0.0
    };
    draw_fluent_slider_animated(dc, x, y, w, h, fraction, pal, state, hover_t, press_t);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_fluent_slider_animated(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fraction: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
    hover_t: f32,
    press_t: f32,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let f = fraction.clamp(0.0, 1.0);
    let ht = if state == ControlVisualState::Disabled { 0.0 } else { hover_t.clamp(0.0, 1.0) };
    let pt = if state == ControlVisualState::Disabled { 0.0 } else { press_t.clamp(0.0, 1.0) };
    let interact_t = ht.max(pt);
    let cy = y + h * 0.5;
    let track_h = 4.0f32;
    let track_rest = pal.pill_bg;
    let track_active_bg = pal.switch_off.with_alpha((pal.switch_off.a * 1.45).min(0.45));
    let track_col = if state == ControlVisualState::Disabled {
        pal.text_secondary.with_alpha(0.16)
    } else {
        Rgba::lerp(track_rest, track_active_bg, interact_t)
    };
    fill_round_rect(dc, x, cy - track_h * 0.5, w, track_h, 2.0, track_col);

    let accent_hover = Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.08);
    let accent_press = Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.08);
    let active_col = if state == ControlVisualState::Disabled {
        pal.text_secondary.with_alpha(0.30)
    } else {
        Rgba::lerp(Rgba::lerp(pal.accent, accent_hover, ht), accent_press, pt)
    };
    if state != ControlVisualState::Disabled || f > 0.001 {
        let fill_w = (w * f).max(track_h).min(w);
        fill_round_rect(dc, x, cy - track_h * 0.5, fill_w, track_h, 2.0, active_col);
    }

    let outer_r: f32 = 10.0 + 0.5 * pt;
    let thumb_pad = (outer_r * 0.25).min(w * 0.5);
    let tx = x + (w * f).clamp(thumb_pad, w - thumb_pad);
    let dark = pal.text_primary.r > 0.7;
    let outer_fill = match (state, dark) {
        (ControlVisualState::Disabled, true) => Rgba::new(68, 68, 72, 0.78),
        (ControlVisualState::Disabled, false) => Rgba::new(244, 245, 248, 0.88),
        (_, true) => Rgba::new(68, 68, 72, 1.0),
        (_, false) => Rgba::new(255, 255, 255, 1.0),
    };
    let rest_stroke = pal.border.with_alpha((pal.border.a * 1.1).min(0.32));
    let hover_stroke = pal.border.with_alpha((pal.border.a * 1.5).min(0.45));
    let press_stroke = pal.accent.with_alpha(0.85);
    let outer_stroke = if state == ControlVisualState::Disabled {
        pal.border.with_alpha((pal.border.a * 0.7).min(0.20))
    } else {
        Rgba::lerp(Rgba::lerp(rest_stroke, hover_stroke, ht), press_stroke, pt)
    };
    let stroke_w = 1.0 + 0.5 * pt;
    fill_round_rect(
        dc,
        tx - outer_r,
        cy - outer_r,
        outer_r * 2.0,
        outer_r * 2.0,
        outer_r,
        outer_fill,
    );
    stroke_round_rect(
        dc,
        tx - outer_r + 0.5,
        cy - outer_r + 0.5,
        outer_r * 2.0 - 1.0,
        outer_r * 2.0 - 1.0,
        (outer_r - 0.5).max(0.0),
        stroke_w,
        outer_stroke,
    );

    let inner_r = if state == ControlVisualState::Disabled {
        5.0
    } else {
        (5.0 + 1.6 * ht) * (1.0 - pt) + 4.2 * pt
    };
    fill_round_rect(
        dc,
        tx - inner_r,
        cy - inner_r,
        inner_r * 2.0,
        inner_r * 2.0,
        inner_r,
        active_col,
    );
}

pub fn draw_fluent_focus_ring(dc: &ID2D1DeviceContext, r: HitRect, outer_r: f32, pal: &ThemePalette) {
    if r.w <= 2.0 || r.h <= 2.0 {
        return;
    }
    let dark = pal.text_primary.r > 0.5;
    let rad = (outer_r - 1.5).max(3.0);
    let ow = (r.w - 2.5).max(1.0);
    let oh = (r.h - 2.5).max(1.0);
    let outer_color = if dark { Rgba::new(12, 14, 18, 0.88) } else { Rgba::new(18, 20, 26, 0.92) };
    stroke_round_rect(
        dc, r.x + 1.25, r.y + 1.25, ow, oh, rad.min(ow * 0.5).min(oh * 0.5), 1.5, outer_color,
    );

    let iw = (r.w - 5.0).max(1.0);
    let ih = (r.h - 5.0).max(1.0);
    let inner_rad = (rad - 1.25).max(2.0).min(iw * 0.5).min(ih * 0.5);
    stroke_round_rect(dc, r.x + 2.5, r.y + 2.5, iw, ih, inner_rad, 1.5, Rgba::new(255, 255, 255, 0.96));
}

pub fn draw_slider(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fraction: f32,
    pal: &ThemePalette,
    hovered: bool,
) {
    draw_fluent_slider(
        dc,
        x,
        y,
        w,
        h,
        fraction,
        pal,
        if hovered {
            ControlVisualState::Hover
        } else {
            ControlVisualState::Rest
        },
    );
}

/// Authentic WinUI 3 40x20 toggle switch without blurry multi-ring shadows.
pub fn draw_fluent_toggle(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    on_progress: f32,
    pal: &ThemePalette,
    state: ControlVisualState,
) {
    let w = 40.0;
    let h = 20.0;
    let p = on_progress.clamp(0.0, 1.0);
    let track_off = if state == ControlVisualState::Hover {
        pal.card_hover
    } else if state == ControlVisualState::Pressed {
        pal.card_active
    } else {
        pal.switch_off.with_alpha(0.08)
    };
    let track_on = match state {
        ControlVisualState::Hover => Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.10),
        ControlVisualState::Pressed => Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.10),
        _ => pal.accent,
    };
    let track_col = Rgba::lerp(track_off, track_on, p);
    fill_round_rect(dc, x, y, w, h, h * 0.5, track_col);
    if p < 0.85 {
        let bd = pal.border.with_alpha(((1.0 - p) * (pal.border.a * 2.6)).clamp(0.0, 0.55));
        stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, (h - 1.0) * 0.5, 1.0, bd);
    }

    let knob_h = match state {
        ControlVisualState::Hover => 14.0,
        ControlVisualState::Pressed => 13.0,
        _ => 12.0,
    };
    let base_knob_w = match state {
        ControlVisualState::Pressed => 16.0,
        _ => knob_h,
    };
    let travel_stretch = 4.0 * p * (1.0 - p);
    let knob_w = base_knob_w + travel_stretch * 3.0;
    let pad = (h - knob_h) * 0.5;
    let kx = x + pad + (w - pad * 2.0 - knob_w) * p;
    let ky = y + pad;
    let knob_col = Rgba::lerp(pal.text_secondary, pal.accent_text, p);
    fill_round_rect(dc, kx, ky, knob_w, knob_h, knob_h * 0.5, knob_col);
}

pub fn draw_toggle_switch(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    on_progress: f32,
    pal: &ThemePalette,
) {
    let w = 44.0;
    let h = 22.0;
    let p = on_progress.clamp(0.0, 1.0);
    let track_col = Rgba::lerp(pal.switch_off, pal.accent, p);
    fill_round_rect(dc, x, y, w, h, 11.0, track_col);
    if p < 0.5 {
        stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 10.5, 1.0, pal.border);
    }
    let knob_d = 16.0;
    let kx = x + 3.0 + (w - 6.0 - knob_d) * p;
    let ky = y + (h - knob_d) * 0.5;
    let knob_col = if p > 0.5 { pal.accent_text } else { pal.text_primary };
    fill_round_rect(dc, kx, ky, knob_d, knob_d, knob_d * 0.5, knob_col);
}

pub fn draw_tooltip_bubble(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    text: &str,
    anchor_cx: f32,
    anchor_y: f32,
    point_down: bool,
    min_x: f32,
    max_x: f32,
    pal: &ThemePalette,
) -> D2D_RECT_F {
    let fmt = &engine.fonts.caption_bold;
    let max_w = (max_x - min_x).max(24.0).min(320.0);
    let min_w = 48.0f32.min(max_w);
    let measured = engine.measure_text_width(text, fmt, (max_w - 20.0).max(8.0), 24.0);
    let tw = (measured + 22.0).clamp(min_w, max_w);
    let th = 26.0;
    let tx = (anchor_cx - tw * 0.5).clamp(min_x, (max_x - tw).max(min_x));
    let ty = if point_down { anchor_y - th - 6.0 } else { anchor_y + 6.0 };
    let rad = 8.0f32.min(tw * 0.5).min(th * 0.5);
    let (hw, ph) = (5.0f32, 5.0f32);
    let margin = rad + hw + 1.0;
    let (px, hw) = if tw >= 2.0 * margin {
        (anchor_cx.clamp(tx + margin, (tx + tw - margin).max(tx + margin)), hw)
    } else {
        (tx + tw * 0.5, (tw * 0.5 - rad - 1.0).max(0.0))
    };
    let rect = D2D_RECT_F { left: tx, top: ty, right: tx + tw, bottom: ty + th };
    let inset = D2D_RECT_F {
        left: rect.left + 0.5,
        top: rect.top + 0.5,
        right: rect.right - 0.5,
        bottom: rect.bottom - 0.5,
    };
    let inner_rad = (rad - 0.5).max(0.0);
    if let (Ok(fill), Ok(outline)) = (
        tooltip_path(&engine.d2d_factory, rect, rad, px, hw, ph, point_down),
        tooltip_path(&engine.d2d_factory, inset, inner_rad, px, hw - 0.25, ph - 0.25, point_down),
    ) {
        if let Some(b) = brush(dc, pal.tooltip_bg) {
            unsafe { dc.FillGeometry(&fill, &b, None) };
        }
        if let Some(b) = brush(dc, pal.border) {
            unsafe { dc.DrawGeometry(&outline, &b, 1.0, None) };
        }
    } else {
        fill_round_rect(dc, tx, ty, tw, th, rad, pal.tooltip_bg);
        stroke_round_rect(dc, inset.left, inset.top, tw - 1.0, th - 1.0, inner_rad, 1.0, pal.border);
    }
    draw_text_clipped(dc, text, fmt, tx + 10.0, ty, (tw - 20.0).max(1.0), th, pal.text_primary);
    if point_down {
        D2D_RECT_F { left: tx, top: ty, right: tx + tw, bottom: ty + th + ph }
    } else {
        D2D_RECT_F { left: tx, top: ty - ph, right: tx + tw, bottom: ty + th }
    }
}

fn tooltip_path(
    factory: &ID2D1Factory,
    bounds: D2D_RECT_F,
    radius: f32,
    px: f32,
    hw: f32,
    ph: f32,
    point_down: bool,
) -> windows::core::Result<ID2D1PathGeometry> {
    let D2D_RECT_F { left, top, right, bottom } = bounds;
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let line_to = |x, y| sink.AddLine(D2D_POINT_2F { x, y });
        let arc_to = |x, y| {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x, y },
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        };
        sink.BeginFigure(D2D_POINT_2F { x: left + radius, y: top }, D2D1_FIGURE_BEGIN_FILLED);
        if !point_down {
            line_to(px - hw, top);
            line_to(px, top - ph);
            line_to(px + hw, top);
        }
        line_to(right - radius, top);
        arc_to(right, top + radius);
        line_to(right, bottom - radius);
        arc_to(right - radius, bottom);
        if point_down {
            line_to(px + hw, bottom);
            line_to(px, bottom + ph);
            line_to(px - hw, bottom);
        }
        line_to(left + radius, bottom);
        arc_to(left, bottom - radius);
        line_to(left, top + radius);
        arc_to(left + radius, top);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(path)
    }
}

pub fn hbitmap_to_d2d_bitmap(dc: &ID2D1DeviceContext, hbmp: HBITMAP) -> Option<ID2D1Bitmap> {
    let (width, height, pixels) = hbitmap_to_premul_bgra(hbmp)?;
    bgra_to_d2d_bitmap(dc, width, height, &pixels, None)
}

pub(crate) fn hbitmap_to_premul_bgra(hbmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if hbmp.0.is_null() {
        return None;
    }
    unsafe {
        let mut bm = windows::Win32::Graphics::Gdi::BITMAP::default();
        if windows::Win32::Graphics::Gdi::GetObjectW(
            hbmp,
            std::mem::size_of::<windows::Win32::Graphics::Gdi::BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }
        let w = bm.bmWidth.max(1);
        let h = bm.bmHeight.abs().max(1);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let mem_dc = CreateCompatibleDC(HDC::default());
        let rows = GetDIBits(
            mem_dc,
            hbmp,
            0,
            h as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(mem_dc);
        if rows == 0 {
            return None;
        }
        let any_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
        for px in pixels.chunks_exact_mut(4) {
            if !any_alpha {
                px[3] = 255;
            } else {
                let a = px[3] as u16;
                px[0] = ((px[0] as u16 * a) / 255) as u8;
                px[1] = ((px[1] as u16 * a) / 255) as u8;
                px[2] = ((px[2] as u16 * a) / 255) as u8;
            }
        }
        Some((w as u32, h as u32, pixels))
    }
}

/// Recovers true premultiplied BGRA pixels from two GDI `DrawIconEx` passes:
/// one over a solid black matte and one over a solid white matte.
/// Handles 32bpp alpha icons, legacy 24bpp/1bpp AND+XOR masked icons (such as Electron/Qt/G HUB tray icons),
/// and monochrome icons cleanly without dropping transparency or turning backgrounds black.
pub fn recover_premul_bgra_from_dual_matte(black_px: &[u8], white_px: &[u8]) -> Vec<u8> {
    let len = black_px.len().min(white_px.len());
    let mut out = vec![0u8; len];
    for i in (0..len).step_by(4) {
        if i + 3 >= len {
            break;
        }
        let b0 = black_px[i] as i32;
        let b1 = black_px[i + 1] as i32;
        let b2 = black_px[i + 2] as i32;
        let w0 = white_px[i] as i32;
        let w1 = white_px[i + 1] as i32;
        let w2 = white_px[i + 2] as i32;
        let diff = ((w0 - b0) + (w1 - b1) + (w2 - b2)) / 3;
        let a = (255 - diff).clamp(0, 255);
        out[i] = b0.clamp(0, a) as u8;
        out[i + 1] = b1.clamp(0, a) as u8;
        out[i + 2] = b2.clamp(0, a) as u8;
        out[i + 3] = a as u8;
    }
    out
}

/// Enhances visibility of pure monochrome white icons on light tiles (or pure black on dark tiles)
/// while leaving multi-color icons completely untouched.
pub fn adapt_monochrome_contrast_for_theme(pixels: &mut [u8], dark: bool) {
    let mut opaque_cnt = 0usize;
    let mut low_chroma_cnt = 0usize;
    let mut bright_cnt = 0usize;
    let mut dark_cnt = 0usize;
    let mut lum_sum = 0.0f32;

    for px in pixels.chunks_exact(4) {
        let a = px[3];
        if a < 64 {
            continue;
        }
        let af = a as f32 / 255.0;
        let b = (px[0] as f32 / af).min(255.0);
        let g = (px[1] as f32 / af).min(255.0);
        let r = (px[2] as f32 / af).min(255.0);
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
        opaque_cnt += 1;
        if (max_c - min_c) <= 28.0 {
            low_chroma_cnt += 1;
        }
        if lum >= 180.0 {
            bright_cnt += 1;
        } else if lum <= 85.0 {
            dark_cnt += 1;
        }
        lum_sum += lum;
    }

    if opaque_cnt < 6 || low_chroma_cnt * 10 < opaque_cnt * 9 {
        return;
    }

    // Two-tone monochrome badges (e.g. light rounded tile + dark silhouette like Magpie)
    // already carry their own backdrop contrast and must never be color-inverted.
    if bright_cnt * 100 >= opaque_cnt * 8 && dark_cnt * 100 >= opaque_cnt * 8 {
        return;
    }

    let avg_lum = lum_sum / opaque_cnt as f32;
    let invert_white_on_light = !dark && avg_lum >= 205.0 && dark_cnt * 100 < opaque_cnt * 8;
    let invert_black_on_dark = dark && avg_lum <= 45.0 && bright_cnt * 100 < opaque_cnt * 8;
    if !invert_white_on_light && !invert_black_on_dark {
        return;
    }

    for px in pixels.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            continue;
        }
        let af = a as f32 / 255.0;
        for ch in px[..3].iter_mut() {
            let unpremul = (*ch as f32 / af).clamp(0.0, 255.0);
            let mapped = if invert_white_on_light {
                (255.0 - unpremul) * 0.84 + 28.0
            } else {
                (255.0 - unpremul) * 0.88 + 24.0
            };
            *ch = (mapped * af).clamp(0.0, a as f32).round() as u8;
        }
    }
}

/// Extracts premultiplied 32bpp BGRA pixel data from an HICON using dual-matte `DrawIconEx`.
pub fn extract_hicon_premul_bgra(hicon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    extract_hicon_premul_bgra_with_limit(hicon, 64)
}

struct HiconExtractScratch {
    mem_dc: HDC,
    hdib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits_ptr: *mut u8,
    dim: i32,
    black_buf: Vec<u8>,
}

impl HiconExtractScratch {
    fn new() -> Option<Self> {
        let mem_dc = unsafe { CreateCompatibleDC(HDC::default()) };
        if mem_dc.is_invalid() {
            return None;
        }
        Some(Self {
            mem_dc,
            hdib: HBITMAP::default(),
            old_bmp: HGDIOBJ::default(),
            bits_ptr: std::ptr::null_mut(),
            dim: 0,
            black_buf: Vec::new(),
        })
    }

    fn extract(&mut self, hicon: HICON, dim: i32) -> Option<(u32, u32, Vec<u8>)> {
        if self.dim != dim {
            let (hdib, bits_ptr) = create_top_down_dib(self.mem_dc, dim, dim)?;
            unsafe {
                let previous = SelectObject(self.mem_dc, hdib);
                if previous.is_invalid() {
                    let _ = DeleteObject(hdib);
                    return None;
                }
                if self.hdib.is_invalid() {
                    self.old_bmp = previous;
                } else {
                    let _ = DeleteObject(self.hdib);
                }
            }
            self.hdib = hdib;
            self.bits_ptr = bits_ptr;
            self.dim = dim;
        }

        unsafe {
            let len = (dim * dim * 4) as usize;
            std::slice::from_raw_parts_mut(self.bits_ptr, len).fill(0x00);
            let black = DrawIconEx(self.mem_dc, 0, 0, hicon, dim, dim, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            black.ok()?;
            self.black_buf.clear();
            self.black_buf.extend_from_slice(std::slice::from_raw_parts(self.bits_ptr, len));

            std::slice::from_raw_parts_mut(self.bits_ptr, len).fill(0xFF);
            let white = DrawIconEx(self.mem_dc, 0, 0, hicon, dim, dim, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            white.ok()?;

            let slice = std::slice::from_raw_parts(self.bits_ptr, len);
            let premul = recover_premul_bgra_from_dual_matte(&self.black_buf, slice);
            if !premul.chunks_exact(4).any(|p| p[3] >= 12) {
                return None;
            }
            Some((dim as u32, dim as u32, premul))
        }
    }
}

impl Drop for HiconExtractScratch {
    fn drop(&mut self) {
        unsafe {
            if !self.hdib.is_invalid() {
                let _ = SelectObject(self.mem_dc, self.old_bmp);
                let _ = DeleteObject(self.hdib);
            }
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

thread_local! {
    static HICON_EXTRACT_SCRATCH: std::cell::RefCell<Option<HiconExtractScratch>> =
        const { std::cell::RefCell::new(None) };
}

fn extract_hicon_premul_bgra_with_limit(
    hicon: HICON,
    limit: i32,
) -> Option<(u32, u32, Vec<u8>)> {
    if hicon.0.is_null() {
        return None;
    }
    let mut dim = 32i32;
    unsafe {
        let mut ii = ICONINFO::default();
        if GetIconInfo(hicon, &mut ii).is_ok() {
            if !ii.hbmColor.0.is_null() {
                let mut bm = BITMAP::default();
                if GetObjectW(
                    ii.hbmColor,
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bm as *mut _ as *mut _),
                ) > 0
                {
                    let native_dim = bm.bmWidth.max(bm.bmHeight.abs());
                    if native_dim >= 40 {
                        dim = native_dim.clamp(32, limit);
                    }
                }
                let _ = DeleteObject(ii.hbmColor);
            }
            if !ii.hbmMask.0.is_null() {
                let _ = DeleteObject(ii.hbmMask);
            }
        }
    }
    HICON_EXTRACT_SCRATCH.with(|cell| {
        let Ok(mut cached) = cell.try_borrow_mut() else {
            return HiconExtractScratch::new()?.extract(hicon, dim);
        };
        if cached.is_none() {
            *cached = Some(HiconExtractScratch::new()?);
        }
        cached.as_mut()?.extract(hicon, dim)
    })
}

pub fn bgra_to_d2d_bitmap(
    dc: &ID2D1DeviceContext,
    w: u32,
    h: u32,
    pixels: &[u8],
    adapt_theme_dark: Option<bool>,
) -> Option<ID2D1Bitmap> {
    if w == 0 || h == 0 || pixels.len() < (w * h * 4) as usize {
        return None;
    }
    let adapted;
    let src: &[u8] = if let Some(dark) = adapt_theme_dark {
        adapted = {
            let mut v = pixels.to_vec();
            adapt_monochrome_contrast_for_theme(&mut v, dark);
            v
        };
        &adapted
    } else {
        pixels
    };
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe {
        ID2D1RenderTarget::CreateBitmap(
            dc,
            D2D_SIZE_U { width: w, height: h },
            Some(src.as_ptr() as *const _),
            w * 4,
            &props,
        )
        .ok()
    }
}

pub fn hicon_to_d2d_bitmap(dc: &ID2D1DeviceContext, hicon: HICON, destroy_after: bool) -> Option<ID2D1Bitmap> {
    hicon_to_d2d_bitmap_with_limit(dc, hicon, destroy_after, 64)
}

fn hicon_to_d2d_bitmap_with_limit(
    dc: &ID2D1DeviceContext,
    hicon: HICON,
    destroy_after: bool,
    limit: i32,
) -> Option<ID2D1Bitmap> {
    if hicon.0.is_null() {
        return None;
    }
    let res = if let Some((w, h, px)) = extract_hicon_premul_bgra_with_limit(hicon, limit) {
        bgra_to_d2d_bitmap(dc, w, h, &px, None)
    } else {
        unsafe {
            let mut ii = ICONINFO::default();
            if GetIconInfo(hicon, &mut ii).is_ok() {
                let bmp = if !ii.hbmColor.0.is_null() {
                    hbitmap_to_d2d_bitmap(dc, ii.hbmColor)
                } else {
                    hbitmap_to_d2d_bitmap(dc, ii.hbmMask)
                };
                if !ii.hbmColor.0.is_null() {
                    let _ = DeleteObject(ii.hbmColor);
                }
                if !ii.hbmMask.0.is_null() {
                    let _ = DeleteObject(ii.hbmMask);
                }
                bmp
            } else {
                None
            }
        }
    };
    if destroy_after {
        unsafe {
            let _ = DestroyIcon(hicon);
        }
    }
    res
}

#[derive(Clone, Copy, Debug)]
pub struct HitRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl HitRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub fn wifi_signal_glyph(signal_pct: u32, enabled: bool) -> &'static str {
    if !enabled {
        "\u{F384}"
    } else if signal_pct <= 25 {
        "\u{E872}"
    } else if signal_pct <= 50 {
        "\u{E873}"
    } else if signal_pct <= 75 {
        "\u{E874}"
    } else {
        "\u{E701}"
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_win11_wifi_icon(
    dc: &ID2D1DeviceContext,
    engine: &RenderEngine,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    signal_pct: u32,
    secured: bool,
    enabled: bool,
    color: Rgba,
    cutout_bg: Rgba,
) {
    let show_lock = secured && enabled;
    let badge_x = x + w - 12.5;
    let badge_y = y + h - 13.5;
    let clip_pushed = show_lock && push_rounded_rect_exclusion(
        dc,
        &engine.d2d_factory,
        D2D_RECT_F { left: x - 4.0, top: y - 4.0, right: x + w + 4.0, bottom: y + h + 4.0 },
        D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: badge_x, top: badge_y, right: badge_x + 11.5, bottom: badge_y + 11.5 },
            radiusX: 3.0,
            radiusY: 3.0,
        },
    ).is_ok();

    if enabled {
        // Full 4-arc hollow silhouette underneath active signal bars for instant Win11 clarity.
        draw_text(
            dc,
            "\u{E701}",
            &engine.fonts.icon_md,
            x,
            y,
            w,
            h,
            color.with_alpha((color.a * 0.24).clamp(0.10, 0.36)),
        );
    }
    let g = wifi_signal_glyph(signal_pct, enabled);
    draw_text(dc, g, &engine.fonts.icon_md, x, y, w, h, color);
    if clip_pushed {
        unsafe { dc.PopLayer() };
    }
    if show_lock {
        if !clip_pushed {
            fill_round_rect(dc, badge_x, badge_y, 11.5, 11.5, 3.0, cutout_bg.with_alpha(1.0));
        }
        draw_text(dc, "\u{E72E}", &engine.fonts.icon_xs, x + w - 13.0, y + h - 14.0, 12.5, 12.5, color);
    }
}

pub fn audio_device_glyph(name: &str) -> &'static str {
    let low = name.to_ascii_lowercase();
    if low.contains("headphone")
        || low.contains("headset")
        || low.contains("earbud")
        || low.contains("freeclip")
        || low.contains("enco")
        || low.contains("airpods")
        || low.contains("buds")
        || name.contains("耳机")
        || name.contains("耳麦")
    {
        "\u{E7F6}"
    } else if low.contains("monitor")
        || low.contains("display")
        || low.contains("hdmi")
        || low.contains("nvidia")
        || low.contains("amd")
        || name.contains("显示器")
    {
        "\u{E7F4}"
    } else {
        "\u{E7F5}"
    }
}

pub fn indeterminate_bar_segments(phase_sec: f32) -> [(f32, f32); 2] {
    let p = (phase_sec.rem_euclid(2.0)) / 2.0;
    let calc = |u: f32| -> (f32, f32) {
        if u <= 0.0 || u >= 1.0 {
            return (0.0, 0.0);
        }
        let head = (1.35 * u * (2.0 - u)).clamp(0.0, 1.0);
        let tail = (1.35 * ((u - 0.16).max(0.0)).powf(1.45)).clamp(0.0, 1.0);
        if head > tail {
            (tail, head)
        } else {
            (0.0, 0.0)
        }
    };
    let s1 = calc((p / 0.65).clamp(0.0, 1.0));
    let u2 = ((p - 0.42).rem_euclid(1.0) / 0.65).clamp(0.0, 1.0);
    let s2 = if p >= 0.42 { calc(u2) } else { (0.0, 0.0) };
    [s1, s2]
}

pub fn draw_indeterminate_bar(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    phase_sec: f32,
    accent: Rgba,
    track: Rgba,
) {
    if w <= 1.0 || h <= 0.1 {
        return;
    }
    let rad = h * 0.5;
    fill_round_rect(dc, x, y, w, h, rad, track);
    for (s, e) in indeterminate_bar_segments(phase_sec) {
        if e - s > 0.01 {
            let sx = x + w * s;
            let sw = (w * (e - s)).max(h);
            fill_round_rect(dc, sx, y, sw.min((x + w - sx).max(0.0)), h, rad, accent);
        }
    }
}

pub fn draw_spinner_ring(
    engine: &RenderEngine,
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    radius: f32,
    stroke: f32,
    phase_sec: f32,
    color: Rgba,
) {
    let r = radius.max(2.0);
    stroke_round_rect(
        dc,
        cx - r,
        cy - r,
        r * 2.0,
        r * 2.0,
        r,
        stroke,
        color.with_alpha(color.a * 0.22),
    );
    let rot_rad = phase_sec * 1.25 * std::f32::consts::TAU;
    let breath = (phase_sec * 2.6).sin() * 0.5 + 0.5;
    let sweep_deg = 85.0 + breath * 170.0;
    let sweep_rad = sweep_deg.to_radians();
    let start_rad = rot_rad;
    let end_rad = start_rad + sweep_rad;

    let p0 = D2D_POINT_2F {
        x: cx + r * start_rad.cos(),
        y: cy + r * start_rad.sin(),
    };
    let p1 = D2D_POINT_2F {
        x: cx + r * end_rad.cos(),
        y: cy + r * end_rad.sin(),
    };

    if let (Ok(geo), Some(b)) = (
        unsafe { engine.d2d_factory.CreatePathGeometry() },
        brush(dc, color),
    ) {
        let stroke_style = engine
            .d2d_factory
            .cast::<ID2D1Factory>()
            .ok()
            .and_then(|f| cached_round_cap_stroke_style(&f));
        unsafe {
            if let Ok(sink) = geo.Open() {
                sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: p1,
                    size: D2D_SIZE_F { width: r, height: r },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: if sweep_deg >= 180.0 {
                        D2D1_ARC_SIZE_LARGE
                    } else {
                        D2D1_ARC_SIZE_SMALL
                    },
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();
                dc.DrawGeometry(&geo, &b, stroke, stroke_style.as_ref());
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_rotating_text(
    dc: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    angle_deg: f32,
    color: Rgba,
) {
    if angle_deg.abs() < 0.05 {
        draw_text(dc, text, fmt, x, y, w, h, color);
        return;
    }
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let rad = angle_deg.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();
    let rot = Matrix3x2 {
        M11: cos,
        M12: sin,
        M21: -sin,
        M22: cos,
        M31: cx - cx * cos + cy * sin,
        M32: cy - cx * sin - cy * cos,
    };
    unsafe {
        let mut prev = Matrix3x2::default();
        dc.GetTransform(&mut prev);
        let combined = Matrix3x2 {
            M11: rot.M11 * prev.M11 + rot.M12 * prev.M21,
            M12: rot.M11 * prev.M12 + rot.M12 * prev.M22,
            M21: rot.M21 * prev.M11 + rot.M22 * prev.M21,
            M22: rot.M21 * prev.M12 + rot.M22 * prev.M22,
            M31: rot.M31 * prev.M11 + rot.M32 * prev.M21 + prev.M31,
            M32: rot.M31 * prev.M12 + rot.M32 * prev.M22 + prev.M32,
        };
        dc.SetTransform(&combined);
        draw_text(dc, text, fmt, x, y, w, h, color);
        dc.SetTransform(&prev);
    }
}

pub fn bluetooth_device_glyph(device_class: u32, is_audio: bool) -> &'static str {
    let major = (device_class >> 8) & 0x1F;
    let minor = (device_class >> 2) & 0x3F;
    if is_audio || major == 0x04 {
        return match minor {
            0x05..=0x0A => "\u{E7F5}", // Speaker / HiFi
            _ => "\u{E7F6}",           // Headphones / Headset
        };
    }
    match major {
        0x05 => {
            // Peripheral major class
            if (minor & 0x30) == 0x20 || minor == 0x20 {
                "\u{E962}" // Mouse
            } else if (minor & 0x10) != 0 {
                "\u{E765}" // Keyboard
            } else if (minor & 0x0F) == 0x01 || (minor & 0x0F) == 0x02 {
                "\u{E7FC}" // Gamepad
            } else {
                "\u{E702}"
            }
        }
        0x02 => "\u{E8EA}", // Phone
        _ => "\u{E702}",
    }
}

/// Uses the executable's icon resource in the settings header and about page.
pub fn draw_batten_logo(dc: &ID2D1DeviceContext, x: f32, y: f32, size: f32) {
    APP_LOGO_BITMAP.with_borrow_mut(|cache| {
        let raw = dc.as_raw() as usize;
        if cache.as_ref().is_none_or(|(context, _)| *context != raw) {
            *cache = create_batten_app_bitmap(dc).map(|bitmap| (raw, bitmap));
        }
        if let Some((_, bitmap)) = cache {
            draw_bitmap(dc, bitmap, D2D_RECT_F { left: x, top: y, right: x + size, bottom: y + size });
        }
    });
}

const APP_ICON_BITMAP_SIZE: i32 = 128;

/// Keep the full embedded frame for high DPI and for taskbar magnification.
pub(crate) fn create_batten_app_bitmap(dc: &ID2D1DeviceContext) -> Option<ID2D1Bitmap> {
    hicon_to_d2d_bitmap_with_limit(
        dc,
        create_batten_app_hicon(APP_ICON_BITMAP_SIZE),
        true,
        APP_ICON_BITMAP_SIZE,
    )
}

/// Returns an owned icon handle for the requested size.
pub fn create_batten_app_hicon(size: i32) -> HICON {
    let size = size.clamp(16, 128);
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return HICON::default() };
        let module: HINSTANCE = module.into();
        let resource_id = windows::core::PCWSTR(1usize as *const u16);
        LoadImageW(module, resource_id, IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|handle| HICON(handle.0))
            .unwrap_or_default()
    }
}

/// Maps `(material, glass_blur)` to a WinRT Composition Gaussian blur sigma in DIPs.
pub fn compute_glass_blur_sigma(material: BackdropMaterial, glass_blur: f32) -> f32 {
    let b = glass_blur.clamp(0.0, 1.0);
    match material {
        BackdropMaterial::LiquidGlass => b.powf(1.25) * 14.0,
        BackdropMaterial::Acrylic => b.powf(1.15) * 28.0,
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 0.0,
    }
}

/// Computes DPI-aware Gaussian blur sigma (in physical pixels) for the taskbar / floating dock backdrop.
pub fn compute_bar_glass_blur_sigma(
    material: BackdropMaterial,
    glass_blur: f32,
    dpi_scale: f32,
) -> f32 {
    let base = compute_glass_blur_sigma(material, glass_blur);
    if base <= 0.0 {
        return 0.0;
    }
    (base * dpi_scale.clamp(1.0, 2.5)).clamp(0.0, 56.0)
}

/// Computes DPI-aware blur radius (in physical pixels) for multi-line flyouts and popups.
/// Stronger baseline diffusion prevents background text from bleeding through large surfaces.
pub fn compute_popup_glass_blur_sigma(
    material: BackdropMaterial,
    glass_blur: f32,
    dpi_scale: f32,
) -> f32 {
    let b = glass_blur.clamp(0.0, 1.0);
    if b <= 0.01 {
        return 0.0;
    }
    let sc = dpi_scale.clamp(1.0, 2.5);
    match material {
        BackdropMaterial::LiquidGlass => ((6.0 + b.powf(1.05) * 18.0) * sc).clamp(0.0, 48.0),
        BackdropMaterial::Acrylic => ((10.0 + b * 20.0) * sc).clamp(0.0, 56.0),
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 0.0,
    }
}

/// Maps `(material, glass_blur)` to the WinRT `HostBackdropBrush` visual opacity (`0.0..=1.0`).
/// Because Windows 11 `HostBackdropBrush` carries a built-in DWM baseline blur, blending the
/// backdrop visual opacity smoothly from `0.0` (razor-sharp desktop pixels) to `1.0` (full blur)
/// keeps low blur values genuinely clear like Atrium's `BlurMix`.
pub fn compute_glass_backdrop_opacity(material: BackdropMaterial, glass_blur: f32) -> f32 {
    let b = glass_blur.clamp(0.0, 1.0);
    if b <= 0.01 {
        return 0.0;
    }
    match material {
        BackdropMaterial::LiquidGlass => b.powf(0.85).clamp(0.0, 1.0),
        BackdropMaterial::Acrylic => (b * 1.55).clamp(0.0, 1.0),
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 0.0,
    }
}

/// Popup backdrop visual opacity (`0.0..=1.0`): locks to `1.0` once blur >= 8% so unblurred
/// sharp background strokes never bleed directly behind foreground popup text.
pub fn compute_popup_glass_backdrop_opacity(material: BackdropMaterial, glass_blur: f32) -> f32 {
    let b = glass_blur.clamp(0.0, 1.0);
    if b <= 0.01 {
        return 0.0;
    }
    match material {
        BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic => {
            if b >= 0.08 {
                1.0
            } else {
                (b / 0.08).clamp(0.0, 1.0)
            }
        }
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 0.0,
    }
}

/// Returns true when the live desktop bar requires a WinRT backdrop host (non-zero blur opacity).
pub fn needs_glass_backdrop_host(
    material: BackdropMaterial,
    glass_blur: f32,
    _highlight: f32,
    _liquid_specular: bool,
) -> bool {
    matches!(material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic)
        && compute_glass_backdrop_opacity(material, glass_blur) > 0.01
}

/// Maps `(material, highlight, liquid_specular)` to a D2D1 Saturation vibrancy factor (>= 1.0).
pub fn compute_glass_vibrancy_saturation(
    material: BackdropMaterial,
    highlight: f32,
    liquid_specular: bool,
) -> f32 {
    if !liquid_specular {
        return 1.0;
    }
    let hi = highlight.clamp(0.0, 1.0);
    match material {
        BackdropMaterial::LiquidGlass => 1.0 + 0.24 * hi,
        BackdropMaterial::Acrylic => 1.0 + 0.08 * hi,
        BackdropMaterial::Mica | BackdropMaterial::MicaAlt | BackdropMaterial::Solid => 1.0,
    }
}

/// Exact-radius WinRT Composition host backdrop blur for FloatingDock HWNDs and popups.
pub struct RoundedBackdropHost {
    hwnd: HWND,
    _target: Option<windows::UI::Composition::Desktop::DesktopWindowTarget>,
    visual: Option<windows::UI::Composition::SpriteVisual>,
    round_clip: Option<windows::UI::Composition::CompositionGeometricClip>,
    round_geom: Option<windows::UI::Composition::CompositionRoundedRectangleGeometry>,
    owned_brush: Option<windows::UI::Composition::CompositionBrush>,
    owned_factory: Option<windows::UI::Composition::CompositionEffectFactory>,
    // Declared LAST so every child WinRT object drops before the shared Compositor session.
    session: std::rc::Rc<WinrtCompositorSession>,
    w_px: f32,
    h_px: f32,
    radius_px: f32,
    sigma: f32,
    saturation: f32,
    opacity: f32,
}

struct BuiltBackdropBrush {
    brush: windows::UI::Composition::CompositionBrush,
    owned_brush: Option<windows::UI::Composition::CompositionBrush>,
    owned_factory: Option<windows::UI::Composition::CompositionEffectFactory>,
    active_sat: f32,
}

#[windows::core::implement(
    windows::Graphics::Effects::IGraphicsEffect,
    windows::Graphics::Effects::IGraphicsEffectSource,
    windows::Win32::System::WinRT::Graphics::Direct2D::IGraphicsEffectD2D1Interop
)]
struct CompSaturationEffect {
    name: std::sync::Mutex<windows::core::HSTRING>,
    saturation: f32,
    source: windows::Graphics::Effects::IGraphicsEffectSource,
}

impl windows::Graphics::Effects::IGraphicsEffectSource_Impl for CompSaturationEffect_Impl {}

impl windows::Graphics::Effects::IGraphicsEffect_Impl for CompSaturationEffect_Impl {
    fn Name(&self) -> windows_core::Result<windows_core::HSTRING> {
        Ok(self.name.lock().map(|g| g.clone()).unwrap_or_default())
    }

    fn SetName(&self, name: &windows_core::HSTRING) -> windows_core::Result<()> {
        if let Ok(mut g) = self.name.lock() {
            *g = name.clone();
        }
        Ok(())
    }
}

impl windows::Win32::System::WinRT::Graphics::Direct2D::IGraphicsEffectD2D1Interop_Impl
    for CompSaturationEffect_Impl
{
    fn GetEffectId(&self) -> windows_core::Result<windows_core::GUID> {
        Ok(windows::Win32::Graphics::Direct2D::CLSID_D2D1Saturation)
    }

    fn GetNamedPropertyMapping(
        &self,
        _name: &windows_core::PCWSTR,
        _index: *mut u32,
        _mapping: *mut windows::Win32::System::WinRT::Graphics::Direct2D::GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows_core::Result<()> {
        Err(windows::Win32::Foundation::E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> windows_core::Result<u32> {
        Ok(1)
    }

    fn GetProperty(
        &self,
        index: u32,
    ) -> windows_core::Result<windows::Foundation::IPropertyValue> {
        use windows::Foundation::{IPropertyValue, PropertyValue};
        if index == 0 {
            PropertyValue::CreateSingle(self.saturation)?.cast::<IPropertyValue>()
        } else {
            Err(windows::Win32::Foundation::E_INVALIDARG.into())
        }
    }

    fn GetSource(
        &self,
        index: u32,
    ) -> windows_core::Result<windows::Graphics::Effects::IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(windows::Win32::Foundation::E_INVALIDARG.into())
        }
    }

    fn GetSourceCount(&self) -> windows_core::Result<u32> {
        Ok(1)
    }
}

#[windows::core::implement(
    windows::Graphics::Effects::IGraphicsEffect,
    windows::Graphics::Effects::IGraphicsEffectSource,
    windows::Win32::System::WinRT::Graphics::Direct2D::IGraphicsEffectD2D1Interop
)]
struct CompBlurEffect {
    name: std::sync::Mutex<windows::core::HSTRING>,
    sigma: f32,
    source: windows::Graphics::Effects::IGraphicsEffectSource,
}

impl windows::Graphics::Effects::IGraphicsEffectSource_Impl for CompBlurEffect_Impl {}

impl windows::Graphics::Effects::IGraphicsEffect_Impl for CompBlurEffect_Impl {
    fn Name(&self) -> windows_core::Result<windows_core::HSTRING> {
        Ok(self.name.lock().map(|g| g.clone()).unwrap_or_default())
    }

    fn SetName(&self, name: &windows_core::HSTRING) -> windows_core::Result<()> {
        if let Ok(mut g) = self.name.lock() {
            *g = name.clone();
        }
        Ok(())
    }
}

impl windows::Win32::System::WinRT::Graphics::Direct2D::IGraphicsEffectD2D1Interop_Impl
    for CompBlurEffect_Impl
{
    fn GetEffectId(&self) -> windows_core::Result<windows_core::GUID> {
        Ok(windows::Win32::Graphics::Direct2D::CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        _name: &windows_core::PCWSTR,
        _index: *mut u32,
        _mapping: *mut windows::Win32::System::WinRT::Graphics::Direct2D::GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows_core::Result<()> {
        Err(windows::Win32::Foundation::E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> windows_core::Result<u32> {
        Ok(3)
    }

    fn GetProperty(
        &self,
        index: u32,
    ) -> windows_core::Result<windows::Foundation::IPropertyValue> {
        use windows::Foundation::{IPropertyValue, PropertyValue};
        let insp = match index {
            0 => PropertyValue::CreateSingle(self.sigma)?,
            1 => PropertyValue::CreateUInt32(1)?,
            2 => PropertyValue::CreateUInt32(1)?,
            _ => return Err(windows::Win32::Foundation::E_INVALIDARG.into()),
        };
        insp.cast::<IPropertyValue>()
    }

    fn GetSource(
        &self,
        index: u32,
    ) -> windows_core::Result<windows::Graphics::Effects::IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(windows::Win32::Foundation::E_INVALIDARG.into())
        }
    }

    fn GetSourceCount(&self) -> windows_core::Result<u32> {
        Ok(1)
    }
}

struct WinrtCompositorSession {
    // Child brush declared BEFORE compositor so child drops first even on fallback drop.
    host_brush: Option<windows::UI::Composition::CompositionBrush>,
    compositor: Option<windows::UI::Composition::Compositor>,
    retired: std::cell::Cell<bool>,
}

impl WinrtCompositorSession {
    fn new(
        compositor: windows::UI::Composition::Compositor,
        host_brush: windows::UI::Composition::CompositionBrush,
    ) -> Self {
        Self {
            host_brush: Some(host_brush),
            compositor: Some(compositor),
            retired: std::cell::Cell::new(false),
        }
    }

    #[inline]
    fn compositor(&self) -> Option<&windows::UI::Composition::Compositor> {
        self.compositor.as_ref()
    }

    #[inline]
    fn host_brush(&self) -> Option<&windows::UI::Composition::CompositionBrush> {
        self.host_brush.as_ref()
    }

    #[inline]
    fn is_retired(&self) -> bool {
        self.retired.get()
    }

    fn close_and_clear(&mut self) {
        if let Some(brush) = self.host_brush.take() {
            let _ = brush.Close();
            drop(brush);
        }
        if let Some(comp) = self.compositor.take() {
            let _ = comp.Close();
            drop(comp);
        }
    }
}

impl Drop for WinrtCompositorSession {
    fn drop(&mut self) {
        self.close_and_clear();
    }
}

const RETIRED_WINRT_COMPOSITOR_GRACE: std::time::Duration = std::time::Duration::from_millis(1500);

thread_local! {
    static DQ_GUARD: std::cell::RefCell<Option<windows::System::DispatcherQueueController>> =
        const { std::cell::RefCell::new(None) };
    static SHARED_WINRT_COMP: std::cell::RefCell<Option<std::rc::Rc<WinrtCompositorSession>>> =
        const { std::cell::RefCell::new(None) };
    static RETIRED_WINRT_COMPS: std::cell::RefCell<Vec<(std::rc::Rc<WinrtCompositorSession>, std::time::Instant)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn ensure_thread_dispatcher_queue() {
    use windows::Win32::System::WinRT::{
        CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE,
        DQTYPE_THREAD_CURRENT,
    };
    DQ_GUARD.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if g.is_none() {
                let opts = DispatcherQueueOptions {
                    dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_NONE,
                };
                if let Ok(ctrl) = unsafe { CreateDispatcherQueueController(opts) } {
                    *g = Some(ctrl);
                }
            }
        }
    });
}

fn acquire_shared_winrt_composition() -> Result<(std::rc::Rc<WinrtCompositorSession>, bool), String> {
    use windows::UI::Composition::{CompositionBrush, Compositor};
    ensure_thread_dispatcher_queue();
    if let Some(session) = SHARED_WINRT_COMP.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|s| !s.is_retired()).cloned())
    }) {
        return Ok((session, true));
    }
    let compositor = Compositor::new().map_err(|e| format!("Compositor::new: {e}"))?;
    let host_brush: CompositionBrush = compositor
        .CreateHostBackdropBrush()
        .map_err(|e| format!("CreateHostBackdropBrush: {e}"))?
        .cast()
        .map_err(|e| format!("cast HostBackdropBrush: {e}"))?;
    let session = std::rc::Rc::new(WinrtCompositorSession::new(compositor, host_brush));
    SHARED_WINRT_COMP.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some(std::rc::Rc::clone(&session));
        }
    });
    Ok((session, false))
}

/// Retires the cached thread-local WinRT `Compositor` session so newly created backdrop hosts
/// build a fresh compositor after DWM restarts or DXGI device resets, while keeping the retired
/// `Compositor` alive until sibling hosts detach and top-level message dispatch drains it safely.
pub fn reset_shared_winrt_compositor() {
    let taken = SHARED_WINRT_COMP.with(|cell| {
        cell.try_borrow_mut().ok().and_then(|mut g| g.take())
    });
    if let Some(session) = taken {
        session.retired.set(true);
        RETIRED_WINRT_COMPS.with(|cell| {
            if let Ok(mut queue) = cell.try_borrow_mut() {
                queue.push((session, std::time::Instant::now()));
            }
        });
    }
}

/// Closes and releases retired WinRT `Compositor` sessions whose child hosts have all dropped
/// and whose grace window has elapsed (or immediately when `force` is true).
/// Must be called outside any `WndProc` / DirectComposition callback so `dcomp.dll` never hits
/// re-entrant `FinalRelease session critsec` (`0xc0000602`).
pub fn drain_retired_winrt_compositors(force: bool) -> usize {
    let to_close = RETIRED_WINRT_COMPS.with(|cell| {
        let Ok(mut queue) = cell.try_borrow_mut() else {
            return Vec::new();
        };
        let mut ready = Vec::new();
        let mut idx = 0usize;
        while idx < queue.len() {
            let unreferenced = std::rc::Rc::strong_count(&queue[idx].0) == 1;
            let expired = force || queue[idx].1.elapsed() >= RETIRED_WINRT_COMPOSITOR_GRACE;
            if unreferenced && expired {
                ready.push(queue.swap_remove(idx).0);
            } else {
                idx += 1;
            }
        }
        ready
    });
    let drained = to_close.len();
    for session in to_close {
        if let Ok(mut owned) = std::rc::Rc::try_unwrap(session) {
            owned.close_and_clear();
        }
    }
    drained
}

#[cfg(test)]
fn retired_winrt_compositor_count() -> usize {
    RETIRED_WINRT_COMPS.with(|cell| cell.try_borrow().map(|q| q.len()).unwrap_or(0))
}

fn shutdown_shared_winrt_compositor() {
    reset_shared_winrt_compositor();
    let _ = drain_retired_winrt_compositors(true);
    DQ_GUARD.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
}

fn effect_factory_load_ok(f: &windows::UI::Composition::CompositionEffectFactory) -> bool {
    use windows::UI::Composition::CompositionEffectFactoryLoadStatus;
    f.LoadStatus()
        .map(|st| {
            st == CompositionEffectFactoryLoadStatus::Success
                || st == CompositionEffectFactoryLoadStatus::Pending
        })
        .unwrap_or(false)
}

fn build_backdrop_brush(
    compositor: &windows::UI::Composition::Compositor,
    host_brush: &windows::UI::Composition::CompositionBrush,
    sigma: f32,
    saturation: f32,
) -> Result<BuiltBackdropBrush, String> {
    use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
    use windows::UI::Composition::{
        CompositionBrush, CompositionEffectFactory, CompositionEffectSourceParameter,
    };

    let eff_sat = saturation.clamp(0.5, 1.5);
    if sigma < 0.05 {
        if (eff_sat - 1.0).abs() > 0.01 {
            let sat_only = (|| -> Result<(CompositionBrush, CompositionEffectFactory), String> {
                let src_param = CompositionEffectSourceParameter::Create(&windows_core::HSTRING::from("Source"))
                    .map_err(|e| format!("CompositionEffectSourceParameter::Create: {e}"))?;
                let src_iface: IGraphicsEffectSource = src_param
                    .cast()
                    .map_err(|e| format!("cast IGraphicsEffectSource: {e}"))?;
                let sat_obj = CompSaturationEffect {
                    name: std::sync::Mutex::new(windows_core::HSTRING::from("BattenDockVibrancy")),
                    saturation: eff_sat,
                    source: src_iface,
                };
                let sat_iface: IGraphicsEffect = sat_obj.into();
                let sat_factory = compositor
                    .CreateEffectFactory(&sat_iface)
                    .map_err(|e| format!("CreateEffectFactory(VibrancyOnly): {e}"))?;
                if !effect_factory_load_ok(&sat_factory) {
                    let _ = sat_factory.Close();
                    return Err("CreateEffectFactory(VibrancyOnly) load status failed".into());
                }
                let effect_brush = match sat_factory.CreateBrush() {
                    Ok(eb) => eb,
                    Err(e) => {
                        let _ = sat_factory.Close();
                        return Err(format!("CreateBrush(VibrancyOnly): {e}"));
                    }
                };
                if let Err(e) = effect_brush.SetSourceParameter(&windows_core::HSTRING::from("Source"), host_brush) {
                    let _ = effect_brush.Close();
                    let _ = sat_factory.Close();
                    return Err(format!("SetSourceParameter(VibrancyOnly): {e}"));
                }
                let brush = match effect_brush.cast::<CompositionBrush>() {
                    Ok(b) => b,
                    Err(e) => {
                        let _ = effect_brush.Close();
                        let _ = sat_factory.Close();
                        return Err(format!("cast effect CompositionBrush: {e}"));
                    }
                };
                Ok((brush, sat_factory))
            })();
            return match sat_only {
                Ok((b, f)) => Ok(BuiltBackdropBrush {
                    brush: b.clone(),
                    owned_brush: Some(b),
                    owned_factory: Some(f),
                    active_sat: eff_sat,
                }),
                Err(_) => Ok(BuiltBackdropBrush {
                    brush: host_brush.clone(),
                    owned_brush: None,
                    owned_factory: None,
                    active_sat: 1.0,
                }),
            };
        }
        return Ok(BuiltBackdropBrush {
            brush: host_brush.clone(),
            owned_brush: None,
            owned_factory: None,
            active_sat: 1.0,
        });
    }

    let build_blur_only_factory = || -> Result<CompositionEffectFactory, String> {
        let src_param = CompositionEffectSourceParameter::Create(&windows_core::HSTRING::from("Source"))
            .map_err(|e| format!("CompositionEffectSourceParameter::Create: {e}"))?;
        let src_iface: IGraphicsEffectSource = src_param
            .cast()
            .map_err(|e| format!("cast IGraphicsEffectSource: {e}"))?;
        let blur_obj = CompBlurEffect {
            name: std::sync::Mutex::new(windows_core::HSTRING::from("BattenDockBlur")),
            sigma,
            source: src_iface,
        };
        let effect_iface: IGraphicsEffect = blur_obj.into();
        let factory = compositor
            .CreateEffectFactory(&effect_iface)
            .map_err(|e| format!("CreateEffectFactory: {e}"))?;
        if !effect_factory_load_ok(&factory) {
            let _ = factory.Close();
            return Err("CreateEffectFactory(Blur) load status failed".into());
        }
        Ok(factory)
    };
    let (factory, act_s) = if (eff_sat - 1.0).abs() > 0.01 {
        let chained = (|| -> Result<CompositionEffectFactory, String> {
            let src_param = CompositionEffectSourceParameter::Create(&windows_core::HSTRING::from("Source"))
                .map_err(|e| format!("CompositionEffectSourceParameter::Create: {e}"))?;
            let src_iface: IGraphicsEffectSource = src_param
                .cast()
                .map_err(|e| format!("cast IGraphicsEffectSource: {e}"))?;
            let blur_obj = CompBlurEffect {
                name: std::sync::Mutex::new(windows_core::HSTRING::from("BattenDockBlur")),
                sigma,
                source: src_iface,
            };
            let blur_src: IGraphicsEffectSource = blur_obj.into();
            let sat_obj = CompSaturationEffect {
                name: std::sync::Mutex::new(windows_core::HSTRING::from("BattenDockVibrancy")),
                saturation: eff_sat,
                source: blur_src,
            };
            let sat_iface: IGraphicsEffect = sat_obj.into();
            let f = compositor
                .CreateEffectFactory(&sat_iface)
                .map_err(|e| format!("CreateEffectFactory(Vibrancy): {e}"))?;
            if !effect_factory_load_ok(&f) {
                let _ = f.Close();
                return Err("CreateEffectFactory(Vibrancy) load status failed".into());
            }
            Ok(f)
        })();
        match chained {
            Ok(f) => (f, eff_sat),
            Err(_) => (build_blur_only_factory()?, 1.0),
        }
    } else {
        (build_blur_only_factory()?, 1.0)
    };
    let effect_brush = match factory.CreateBrush() {
        Ok(eb) => eb,
        Err(e) => {
            let _ = factory.Close();
            return Err(format!("CreateBrush: {e}"));
        }
    };
    if let Err(e) = effect_brush.SetSourceParameter(&windows_core::HSTRING::from("Source"), host_brush) {
        let _ = effect_brush.Close();
        let _ = factory.Close();
        return Err(format!("SetSourceParameter: {e}"));
    }
    let b: CompositionBrush = match effect_brush.cast() {
        Ok(b) => b,
        Err(e) => {
            let _ = effect_brush.Close();
            let _ = factory.Close();
            return Err(format!("cast effect CompositionBrush: {e}"));
        }
    };
    Ok(BuiltBackdropBrush {
        brush: b.clone(),
        owned_brush: Some(b),
        owned_factory: Some(factory),
        active_sat: act_s,
    })
}

impl RoundedBackdropHost {
    pub fn new(hwnd: HWND, w_px: f32, h_px: f32, radius_px: f32, sigma: f32) -> Option<Self> {
        Self::new_with_options(hwnd, w_px, h_px, radius_px, sigma, 1.0, 1.0)
    }

    pub fn new_with_vibrancy(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
    ) -> Option<Self> {
        Self::new_with_options(hwnd, w_px, h_px, radius_px, sigma, saturation, 1.0)
    }

    pub fn new_with_options(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
    ) -> Option<Self> {
        match Self::new_checked_with_options(hwnd, w_px, h_px, radius_px, sigma, saturation, opacity) {
            Ok(host) => Some(host),
            Err(err) => {
                eprintln!("[Batten] RoundedBackdropHost init failed: {err}");
                None
            }
        }
    }

    pub fn new_checked(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
    ) -> Result<Self, String> {
        Self::new_checked_with_options(hwnd, w_px, h_px, radius_px, sigma, 1.0, 1.0)
    }

    pub fn new_checked_with_vibrancy(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
    ) -> Result<Self, String> {
        Self::new_checked_with_options(hwnd, w_px, h_px, radius_px, sigma, saturation, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_on_shared_compositor(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
        use_round_clip: bool,
    ) -> Result<Self, String> {
        use windows::Foundation::Numerics::Vector2;
        use windows::UI::Composition::CompositionClip;
        use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;

        let try_attach = |session: &std::rc::Rc<WinrtCompositorSession>| -> Result<Self, String> {
            let compositor = session
                .compositor()
                .ok_or_else(|| "WinRT Compositor session already closed".to_string())?;
            let host_brush = session
                .host_brush()
                .ok_or_else(|| "WinRT HostBackdropBrush already closed".to_string())?;
            let interop: ICompositorDesktopInterop = compositor
                .cast()
                .map_err(|e| format!("cast ICompositorDesktopInterop: {e}"))?;
            let target = unsafe {
                interop
                    .CreateDesktopWindowTarget(hwnd, false)
                    .map_err(|e| format!("CreateDesktopWindowTarget: {e}"))?
            };
            let built = build_backdrop_brush(compositor, host_brush, sigma, saturation)?;

            let visual = compositor
                .CreateSpriteVisual()
                .map_err(|e| format!("CreateSpriteVisual: {e}"))?;
            let sz = Vector2 {
                X: w_px.max(1.0),
                Y: h_px.max(1.0),
            };
            let eff_op = opacity.clamp(0.0, 1.0);
            visual
                .SetBrush(&built.brush)
                .map_err(|e| format!("SetBrush: {e}"))?;
            visual
                .SetOpacity(eff_op)
                .map_err(|e| format!("SetOpacity: {e}"))?;
            visual.SetSize(sz).map_err(|e| format!("SetSize: {e}"))?;

            let (round_clip, round_geom) = if use_round_clip {
                let geom = compositor
                    .CreateRoundedRectangleGeometry()
                    .map_err(|e| format!("CreateRoundedRectangleGeometry: {e}"))?;
                geom.SetSize(sz)
                    .map_err(|e| format!("round_geom SetSize: {e}"))?;
                let rr = radius_px.max(0.0).min(sz.X * 0.5).min(sz.Y * 0.5);
                geom.SetCornerRadius(Vector2 { X: rr, Y: rr })
                    .map_err(|e| format!("SetCornerRadius: {e}"))?;
                let clip_obj = compositor
                    .CreateGeometricClipWithGeometry(&geom)
                    .map_err(|e| format!("CreateGeometricClipWithGeometry: {e}"))?;
                let clip_iface: CompositionClip = clip_obj
                    .cast()
                    .map_err(|e| format!("cast CompositionClip: {e}"))?;
                visual.SetClip(&clip_iface).map_err(|e| format!("SetClip: {e}"))?;
                (Some(clip_obj), Some(geom))
            } else {
                (None, None)
            };

            let root_visual: windows::UI::Composition::Visual = visual
                .cast()
                .map_err(|e| format!("cast Visual: {e}"))?;
            target
                .SetRoot(&root_visual)
                .map_err(|e| format!("target.SetRoot: {e}"))?;

            let rr = if round_geom.is_some() {
                radius_px.max(0.0).min(sz.X * 0.5).min(sz.Y * 0.5)
            } else {
                0.0
            };
            let host = Self {
                hwnd,
                _target: Some(target),
                visual: Some(visual),
                round_clip,
                round_geom,
                owned_brush: built.owned_brush,
                owned_factory: built.owned_factory,
                session: std::rc::Rc::clone(session),
                w_px: sz.X,
                h_px: sz.Y,
                radius_px: rr,
                sigma,
                saturation: built.active_sat,
                opacity: eff_op,
            };
            host.commit_sync();
            Ok(host)
        };

        let (session, reused) = acquire_shared_winrt_composition()?;
        match try_attach(&session) {
            Ok(host) => Ok(host),
            Err(first_err) if reused => {
                reset_shared_winrt_compositor();
                let (fresh_session, _) = acquire_shared_winrt_composition()
                    .map_err(|_| first_err.clone())?;
                try_attach(&fresh_session)
            }
            Err(err) => Err(err),
        }
    }

    pub fn new_checked_with_options(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
    ) -> Result<Self, String> {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
            DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        };
        use windows::Win32::Graphics::Gdi::SetWindowRgn;

        let caps = crate::native::os_capabilities();
        if !caps.supports_winrt_host_backdrop {
            return Err("HostBackdropBrush unsupported on this Windows build".into());
        }
        unsafe {
            if caps.supports_dwm_system_backdrop {
                let none_sb = DWMSBT_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &none_sb as *const _ as *const _,
                    std::mem::size_of_val(&none_sb) as u32,
                );
            }
            if caps.supports_dwm_round_corners {
                let corner = DWMWCP_DONOTROUND;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &corner as *const _ as *const _,
                    std::mem::size_of_val(&corner) as u32,
                );
            }
            let host_bd = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &host_bd as *const _ as *const _,
                std::mem::size_of_val(&host_bd) as u32,
            );
            let no_trans = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
                &no_trans as *const _ as *const _,
                std::mem::size_of_val(&no_trans) as u32,
            );
            let _ = SetWindowRgn(hwnd, None, true);
        }

        Self::build_on_shared_compositor(
            hwnd,
            w_px,
            h_px,
            radius_px,
            sigma,
            saturation,
            opacity,
            true,
        )
    }

    /// Creates a WinRT `HostBackdropBrush` host on a DWM-rounded popup HWND (`DWMWCP_ROUND` + `DWMSBT_NONE`),
    /// sharing the thread-wide WinRT `Compositor` while `DCompSurface::new_popup` owns the UI layer.
    #[allow(clippy::too_many_arguments)]
    pub fn new_for_popup(
        hwnd: HWND,
        dark: bool,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
    ) -> Result<Self, String> {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{
            DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE,
            DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        };
        use windows::Win32::Graphics::Gdi::SetWindowRgn;
        use windows::Win32::UI::Controls::MARGINS;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        };

        let caps = crate::native::os_capabilities();
        if !caps.supports_winrt_host_backdrop || !crate::native::is_dwm_composition_enabled() {
            return Err("HostBackdropBrush unsupported or DWM composition disabled".into());
        }
        unsafe {
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            let dark_val = BOOL::from(dark);
            if caps.supports_immersive_dark_v20 {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &dark_val as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
            } else if caps.supports_immersive_dark_v19 {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(19),
                    &dark_val as *const _ as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
            }
            if caps.supports_dwm_system_backdrop {
                let none_sb = DWMSBT_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &none_sb as *const _ as *const _,
                    std::mem::size_of_val(&none_sb) as u32,
                );
            }
            if caps.supports_dwm_round_corners {
                let corner = DWMWCP_ROUND;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &corner as *const _ as *const _,
                    std::mem::size_of_val(&corner) as u32,
                );
            }
            let host_bd = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &host_bd as *const _ as *const _,
                std::mem::size_of_val(&host_bd) as u32,
            );
            let no_trans = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
                &no_trans as *const _ as *const _,
                std::mem::size_of_val(&no_trans) as u32,
            );
            let _ = SetWindowRgn(hwnd, None, true);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }

        let use_round_clip = caps.supports_dwm_round_corners && radius_px > 0.5;
        Self::build_on_shared_compositor(
            hwnd,
            w_px,
            h_px,
            radius_px,
            sigma,
            saturation,
            opacity,
            use_round_clip,
        )
    }

    fn apply_geometry_changes(&mut self, w_px: f32, h_px: f32, radius_px: f32) -> windows::core::Result<bool> {
        use windows::Foundation::Numerics::Vector2;
        let sz = Vector2 {
            X: w_px.max(1.0),
            Y: h_px.max(1.0),
        };
        let rr = radius_px.max(0.0).min(sz.X * 0.5).min(sz.Y * 0.5);
        let size_changed = (self.w_px - sz.X).abs() > 0.25 || (self.h_px - sz.Y).abs() > 0.25;
        let radius_changed = (self.radius_px - rr).abs() > 0.25;
        if !size_changed && !radius_changed {
            return Ok(false);
        }
        if size_changed {
            self.w_px = sz.X;
            self.h_px = sz.Y;
            if let Some(ref visual) = self.visual {
                visual.SetSize(sz)?;
            }
        }
        if let Some(ref round_geom) = self.round_geom {
            if size_changed {
                round_geom.SetSize(sz)?;
            }
            if radius_changed {
                round_geom.SetCornerRadius(Vector2 { X: rr, Y: rr })?;
                self.radius_px = rr;
            }
        }
        Ok(true)
    }

    pub fn update(&mut self, w_px: f32, h_px: f32, radius_px: f32) -> windows::core::Result<()> {
        if self.apply_geometry_changes(w_px, h_px, radius_px)? {
            self.commit_sync();
        }
        Ok(())
    }

    pub fn set_visual_transform_anchored(
        &self,
        scale: f32,
        pivot_x_frac: f32,
        pivot_y_frac: f32,
        dx_px: f32,
        dy_px: f32,
    ) {
        use windows::Foundation::Numerics::Vector3;
        let Some(ref visual) = self.visual else {
            return;
        };
        let px = self.w_px * pivot_x_frac.clamp(0.0, 1.0);
        let py = self.h_px * pivot_y_frac.clamp(0.0, 1.0);
        let tx = px * (1.0 - scale) + dx_px;
        let ty = py * (1.0 - scale) + dy_px;
        let _ = visual.SetScale(Vector3 {
            X: scale,
            Y: scale,
            Z: 1.0,
        });
        let _ = visual.SetOffset(Vector3 {
            X: tx,
            Y: ty,
            Z: 0.0,
        });
    }

    pub fn update_effect(
        &mut self,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
    ) -> Result<(), String> {
        if self.session.is_retired() {
            return Err("WinRT Compositor session retired".into());
        }
        let mut dirty = self
            .apply_geometry_changes(w_px, h_px, radius_px)
            .map_err(|e| format!("RoundedBackdropHost::update: {e}"))?;
        let eff_op = opacity.clamp(0.0, 1.0);
        if (self.opacity - eff_op).abs() >= 0.005 {
            if let Some(ref visual) = self.visual {
                visual
                    .SetOpacity(eff_op)
                    .map_err(|e| format!("RoundedBackdropHost::SetOpacity: {e}"))?;
            }
            self.opacity = eff_op;
            dirty = true;
        }
        let eff_sat = saturation.clamp(0.5, 1.5);
        if (self.sigma - sigma).abs() >= 0.25
            || ((self.sigma >= 0.05) != (sigma >= 0.05))
            || (self.saturation - eff_sat).abs() >= 0.02
        {
            let compositor = self
                .session
                .compositor()
                .ok_or_else(|| "WinRT Compositor closed".to_string())?;
            let host_brush = self
                .session
                .host_brush()
                .ok_or_else(|| "WinRT HostBackdropBrush closed".to_string())?;
            let built = build_backdrop_brush(compositor, host_brush, sigma, eff_sat)?;
            if let Some(ref visual) = self.visual {
                visual
                    .SetBrush(&built.brush)
                    .map_err(|e| format!("RoundedBackdropHost::SetBrush: {e}"))?;
            }
            let prev_brush = self.owned_brush.take();
            let prev_factory = self.owned_factory.take();
            if let Some(b) = prev_brush {
                let _ = b.Close();
            }
            if let Some(f) = prev_factory {
                let _ = f.Close();
            }
            self.owned_brush = built.owned_brush;
            self.owned_factory = built.owned_factory;
            self.sigma = sigma;
            self.saturation = built.active_sat;
            dirty = true;
        }
        if dirty {
            self.commit_sync();
        }
        Ok(())
    }

    pub fn commit_sync(&self) {
        let Some(compositor) = self.session.compositor() else {
            return;
        };
        if let Ok(dev2) = compositor.cast::<IDCompositionDevice2>() {
            unsafe {
                let _ = dev2.Commit();
            }
        } else if let Ok(dev) = compositor.cast::<IDCompositionDevice>() {
            unsafe {
                let _ = dev.Commit();
            }
        } else {
            let _ = compositor.RequestCommitAsync();
        }
    }

    pub fn sigma(&self) -> f32 {
        self.sigma
    }

    pub fn saturation(&self) -> f32 {
        self.saturation
    }

    #[cfg(test)]
    fn compositor_ptr(&self) -> usize {
        self.session
            .compositor()
            .map_or(0, |c| windows::core::Interface::as_raw(c) as usize)
    }

    #[cfg(test)]
    fn host_brush_ptr(&self) -> usize {
        self.session
            .host_brush()
            .map_or(0, |b| windows::core::Interface::as_raw(b) as usize)
    }
}

impl Drop for RoundedBackdropHost {
    fn drop(&mut self) {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        if let Some(target) = self._target.take() {
            let _ = target.SetRoot(None);
            let _ = target.Close();
            drop(target);
        }
        if let Some(visual) = self.visual.take() {
            let _ = visual.SetClip(None);
            let _ = visual.SetBrush(None);
            let _ = visual.Close();
            drop(visual);
        }
        if let Some(clip) = self.round_clip.take() {
            let _ = clip.Close();
            drop(clip);
        }
        if let Some(geom) = self.round_geom.take() {
            let _ = geom.Close();
            drop(geom);
        }
        if let Some(brush) = self.owned_brush.take() {
            let _ = brush.Close();
            drop(brush);
        }
        if let Some(factory) = self.owned_factory.take() {
            let _ = factory.Close();
            drop(factory);
        }
        let hwnd_alive = unsafe { IsWindow(self.hwnd).as_bool() };
        if hwnd_alive && crate::native::is_dwm_composition_enabled() {
            self.commit_sync();
        }
        unsafe {
            if hwnd_alive {
                let off = BOOL::from(false);
                let _ = DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    &off as *const _ as *const _,
                    std::mem::size_of_val(&off) as u32,
                );
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PopupMaterialSig {
    dark: bool,
    material: BackdropMaterial,
    round: bool,
    blur_q: u16,
    opacity_q: u16,
    highlight_q: u16,
    liquid_specular: bool,
    w_px: i32,
    h_px: i32,
    scale_q: i32,
}

/// Manages WinRT HostBackdropBrush material synchronization for rounded flyouts and popups,
/// falling back cleanly to `apply_window_material` for Mica/MicaAlt/Solid or unsupported OS builds.
#[derive(Default)]
pub struct PopupBackdrop {
    host: Option<RoundedBackdropHost>,
    last_sig: Option<PopupMaterialSig>,
    needs_sync_flush: bool,
}

impl PopupBackdrop {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn invalidate(&mut self) {
        self.host = None;
        self.last_sig = None;
        self.needs_sync_flush = false;
    }

    pub fn sync(
        &mut self,
        hwnd: HWND,
        cfg: &Config,
        w_px: i32,
        h_px: i32,
        dpi_scale: f32,
        round: bool,
    ) {
        self.sync_from_params(
            hwnd,
            cfg.is_dark(),
            cfg.effective_flyout_material(),
            cfg.effective_flyout_glass_blur(),
            cfg.effective_flyout_glass_opacity(),
            cfg.dock_highlight_strength,
            cfg.liquid_specular,
            dpi_scale,
            w_px,
            h_px,
            round,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_from_params(
        &mut self,
        hwnd: HWND,
        dark: bool,
        material: BackdropMaterial,
        glass_blur: f32,
        glass_opacity: f32,
        highlight_strength: f32,
        liquid_specular: bool,
        dpi_scale: f32,
        w_px: i32,
        h_px: i32,
        round: bool,
    ) {
        let w_clamped = w_px.max(1);
        let h_clamped = h_px.max(1);
        let sig = PopupMaterialSig {
            dark,
            material,
            round,
            blur_q: (glass_blur.clamp(0.0, 1.0) * 1000.0).round() as u16,
            opacity_q: (glass_opacity.clamp(0.0, 1.0) * 1000.0).round() as u16,
            highlight_q: (highlight_strength.clamp(0.0, 1.0) * 1000.0).round() as u16,
            liquid_specular,
            w_px: w_clamped,
            h_px: h_clamped,
            scale_q: (dpi_scale.max(0.5) * 100.0).round() as i32,
        };
        if self.last_sig == Some(sig) {
            return;
        }
        let prev_dark = self.last_sig.map(|s| s.dark);
        let prev_fallback_sig = self.last_sig.map(|s| (s.dark, s.material, s.round));

        let caps = crate::native::os_capabilities();
        let want_winrt = matches!(material, BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic)
            && round
            && caps.supports_winrt_host_backdrop
            && crate::native::is_dwm_composition_enabled();

        if want_winrt {
            let sigma = compute_popup_glass_blur_sigma(material, glass_blur, dpi_scale);
            let sat = compute_glass_vibrancy_saturation(material, highlight_strength, liquid_specular);
            let op = compute_popup_glass_backdrop_opacity(material, glass_blur);
            let radius_px = if round { 8.0 * dpi_scale.max(1.0) } else { 0.0 };

            let mut winrt_ok = false;
            if let Some(ref mut h) = self.host {
                if prev_dark != Some(dark) {
                    apply_popup_immersive_dark_mode(hwnd, dark, caps);
                }
                if h.update_effect(w_clamped as f32, h_clamped as f32, radius_px, sigma, sat, op)
                    .is_ok()
                {
                    winrt_ok = true;
                    self.needs_sync_flush = true;
                } else {
                    self.host = None;
                }
            }
            if !winrt_ok {
                match RoundedBackdropHost::new_for_popup(
                    hwnd,
                    dark,
                    w_clamped as f32,
                    h_clamped as f32,
                    radius_px,
                    sigma,
                    sat,
                    op,
                ) {
                    Ok(h) => {
                        self.host = Some(h);
                        winrt_ok = true;
                        self.needs_sync_flush = true;
                    }
                    Err(_) => {
                        self.host = None;
                    }
                }
            }
            if !winrt_ok {
                crate::native::apply_window_material(hwnd, dark, material, round);
            }
        } else {
            let was_winrt = self.host.take().is_some();
            if was_winrt || prev_fallback_sig != Some((dark, material, round)) {
                crate::native::apply_window_material(hwnd, dark, material, round);
            }
        }

        self.last_sig = Some(sig);
    }

    pub fn set_visual_transform_anchored(
        &self,
        scale: f32,
        pivot_x_frac: f32,
        pivot_y_frac: f32,
        dx_px: f32,
        dy_px: f32,
    ) {
        if let Some(ref h) = self.host {
            h.set_visual_transform_anchored(scale, pivot_x_frac, pivot_y_frac, dx_px, dy_px);
        }
    }

    pub fn is_winrt_active(&self) -> bool {
        self.host.is_some()
    }

    pub fn commit_sync(&self) {
        if let Some(ref h) = self.host {
            h.commit_sync();
        }
    }

    pub fn take_needs_sync_flush(&mut self) -> bool {
        std::mem::take(&mut self.needs_sync_flush)
    }
}

fn apply_popup_immersive_dark_mode(
    hwnd: HWND,
    dark: bool,
    caps: &crate::native::compat::OsCapabilities,
) {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    let dark_val = BOOL::from(dark);
    unsafe {
        if caps.supports_immersive_dark_v20 {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        } else if caps.supports_immersive_dark_v19 {
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(19),
                &dark_val as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            material: BackdropMaterial::LiquidGlass,
            glass_opacity: 0.4368,
            glass_blur: 0.6934,
            flyout_material_independent: false,
            ..Config::default()
        };

        let bar_pal = ThemePalette::from_config(&cfg);
        let follow_pal = ThemePalette::for_flyout(&cfg);
        assert!(
            follow_pal.flyout_tint.a > bar_pal.flyout_tint.a,
            "follow mode should strengthen flyout veil: bar={}, follow={}",
            bar_pal.flyout_tint.a,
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
}
