pub mod motion;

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
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_BRUSH_PROPERTIES1,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES,
    D2D1_BITMAP_PROPERTIES1, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_CAP_STYLE_ROUND,
    D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED, D2D1_COLOR_SPACE_SRGB, D2D1_COMBINE_MODE_EXCLUDE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_WRAP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_UNIT_MODE_DIPS,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
    IDWriteTextLayout, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_MEDIUM,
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
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, GetDIBits,
    GetObjectW, ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, HBITMAP, HDC, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, DrawIconEx, GetIconInfo, LoadImageW, DI_NORMAL, HICON, ICONINFO, IMAGE_ICON,
    LR_DEFAULTCOLOR,
};

use crate::config::{BackdropMaterial, Config, GlassTintPreset, SolidColorPreset};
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
            raw_flyout_alpha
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
        Ok(Self {
            title_xl: make_fmt(dw, "Microsoft YaHei UI", 26.0, true, false, true, false)?,
            title_lg: make_fmt(dw, "Microsoft YaHei UI", 22.0, true, false, true, false)?,
            title_md: make_fmt(dw, "Microsoft YaHei UI", 15.0, true, false, true, false)?,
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
            caption_bold_wrap: make_fmt(dw, "Microsoft YaHei UI", 12.0, true, false, false, true)?,
            caption_bold: make_fmt(dw, "Microsoft YaHei UI", 11.5, true, true, true, false)?,
            caption_bold_left: make_fmt(dw, "Microsoft YaHei UI", 12.0, true, false, true, false)?,
            caption_bold_center: make_fmt(dw, "Microsoft YaHei UI", 12.5, true, true, true, false)?,
            tooltip_wrap: make_fmt(dw, "Microsoft YaHei UI", 12.5, false, false, false, true)?,
            clock_big: make_fmt(dw, "Microsoft YaHei UI", 26.0, true, false, true, false)?,
            clock_bar: make_fmt(dw, "Microsoft YaHei UI", 12.0, true, true, true, false)?,
            clock_date: make_fmt(dw, "Microsoft YaHei UI", 10.5, false, true, true, false)?,
            value_right: make_fmt_right(dw, "Microsoft YaHei UI", 12.5, true)?,
            mon_label_sm: make_fmt_weight(dw, "Segoe UI Variable Text", 11.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            mon_val_sm: make_fmt_weight(dw, "Segoe UI Variable Text", 11.5, DWRITE_FONT_WEIGHT_MEDIUM)?,
            mon_val_md: make_fmt_weight(dw, "Segoe UI Variable Text", 13.0, DWRITE_FONT_WEIGHT_MEDIUM)?,
            mon_val_lg: make_fmt_weight(dw, "Segoe UI Variable Text", 18.5, DWRITE_FONT_WEIGHT_MEDIUM)?,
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
        let _ = fmt.SetTrimming(&trimming, None);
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
        let _ = fmt.SetTrimming(&trimming, None);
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
}

impl RenderEngine {
    pub fn new() -> windows::core::Result<Self> {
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
            if res.is_err() {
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
    pub in_draw: std::cell::Cell<bool>,
    topmost_over_children: bool,
    buffer_count: u32,
    d2d_factory: ID2D1Factory1,
    dxgi_device: IDXGIDevice,
    dxgi_factory: IDXGIFactory2,
    dcomp_device: IDCompositionDevice,
}

impl DCompSurface {
    pub fn new(engine: &RenderEngine, hwnd: HWND, width: i32, height: i32) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, true, 3)
    }

    pub fn new_popup(engine: &RenderEngine, hwnd: HWND, width: i32, height: i32) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, true, 2)
    }

    pub fn new_with_z(
        engine: &RenderEngine,
        hwnd: HWND,
        width: i32,
        height: i32,
        topmost_over_children: bool,
    ) -> windows::core::Result<Self> {
        Self::new_with_opts(engine, hwnd, width, height, topmost_over_children, 3)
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
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: buffer_count,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap_chain = engine.dxgi_factory.CreateSwapChainForComposition(
                &engine.dxgi_device,
                &desc,
                None,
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

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: self.width.max(1) as u32,
                Height: self.height.max(1) as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: self.buffer_count,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };

            let swap_res = if device_lost {
                Err(windows::core::Error::from_hresult(
                    cause.unwrap_or(windows::core::HRESULT(-2005270523)),
                ))
            } else {
                self.dxgi_factory
                    .CreateSwapChainForComposition(&self.dxgi_device, &desc, None)
            };

            match swap_res {
                Ok(swap_chain) => {
                    self.swap_chain = swap_chain;
                    self.visual.SetContent(&self.swap_chain)?;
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
                    self.acrylic_noise_brush = None;
                    let dc = d2d_device.CreateDeviceContext(Default::default())?;
                    let brush = dc.CreateSolidColorBrush(&Rgba::new(255, 255, 255, 1.0).to_d2d(), None)?;
                    let acrylic_noise_brush = create_acrylic_noise_brush(&dc);
                    let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
                    let swap_chain = dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &desc, None)?;
                    let visual = dcomp_device.CreateVisual()?;
                    visual.SetContent(&swap_chain)?;
                    // Release old same-HWND same-layer DirectComposition target before binding the new device target
                    if let Some(old_tgt) = self.dcomp_target.take() {
                        let _ = old_tgt.SetRoot(None);
                        drop(old_tgt);
                    }
                    let _ = self.visual.SetContent(None);
                    let _ = self.dcomp_device.Commit();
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
            mica_wp,
            mica_crop_in_mon,
            self.acrylic_noise_brush.as_ref(),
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
    ) {
        let fmt = &engine.fonts.caption_bold;
        let tw = (engine.measure_text_width(text, fmt, 240.0, 24.0) + 22.0).clamp(48.0, 220.0);
        let th = 26.0;
        let tx = (anchor_cx - tw * 0.5).clamp(min_x, (max_x - tw).max(min_x));
        let ty = if point_down { anchor_y - th - 6.0 } else { anchor_y + 6.0 };

        self.fast_fill_round_rect(tx, ty, tw, th, 8.0, pal.tooltip_bg);
        self.fast_stroke_round_rect(tx + 0.5, ty + 0.5, tw - 1.0, th - 1.0, 8.0, 1.0, pal.border);
        self.fast_draw_text(text, fmt, tx, ty, tw, th, pal.text_primary);

        if let Ok(geo) = unsafe { engine.d2d_factory.CreatePathGeometry() } {
            let px = anchor_cx.clamp(tx + 10.0, tx + tw - 10.0);
            unsafe {
                self.brush.SetColor(&pal.tooltip_bg.to_d2d());
                if let Ok(sink) = geo.Open() {
                    if point_down {
                        sink.BeginFigure(D2D_POINT_2F { x: px - 5.0, y: ty + th - 0.5 }, D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(D2D_POINT_2F { x: px + 5.0, y: ty + th - 0.5 });
                        sink.AddLine(D2D_POINT_2F { x: px, y: ty + th + 4.5 });
                    } else {
                        sink.BeginFigure(D2D_POINT_2F { x: px - 5.0, y: ty + 0.5 }, D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(D2D_POINT_2F { x: px + 5.0, y: ty + 0.5 });
                        sink.AddLine(D2D_POINT_2F { x: px, y: ty - 4.5 });
                    }
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    self.dc.FillGeometry(&geo, &self.brush, None);
                }
            }
        }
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
}

impl Drop for DCompSurface {
    fn drop(&mut self) {
        clear_active_dc_brush(&self.dc);
        clear_dc_render_caches(&self.dc);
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
        self.stroke_round_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, rim);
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
        let f = fraction.clamp(0.0, 1.0);
        let cy = y + h * 0.5;
        let track_h = 4.0f32;
        let track_col = match state {
            ControlVisualState::Hover
            | ControlVisualState::Dragging
            | ControlVisualState::Pressed => {
                pal.switch_off.with_alpha((pal.switch_off.a * 1.45).min(0.45))
            }
            _ => pal.pill_bg,
        };
        self.fill_round_rect(x, cy - track_h * 0.5, w, track_h, 2.0, track_col);
        let fill_w = (w * f).max(track_h);
        let active_col = match state {
            ControlVisualState::Hover => Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.08),
            ControlVisualState::Pressed | ControlVisualState::Dragging => {
                Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.08)
            }
            _ => pal.accent,
        };
        self.fill_round_rect(x, cy - track_h * 0.5, fill_w, track_h, 2.0, active_col);

        let outer_r = match state {
            ControlVisualState::Pressed | ControlVisualState::Dragging => 10.5,
            _ => 10.0,
        };
        let tx = (x + w * f).clamp(x + outer_r * 0.25, x + w - outer_r * 0.25);
        let dark = pal.text_primary.r > 0.7;
        let outer_fill = if dark {
            Rgba::new(68, 68, 72, 1.0)
        } else {
            Rgba::new(255, 255, 255, 1.0)
        };
        let outer_stroke = match state {
            ControlVisualState::Pressed | ControlVisualState::Dragging => {
                pal.accent.with_alpha(0.85)
            }
            ControlVisualState::Hover => pal.border.with_alpha((pal.border.a * 1.5).min(0.45)),
            _ => pal.border.with_alpha((pal.border.a * 1.1).min(0.32)),
        };
        let stroke_w =
            if matches!(state, ControlVisualState::Pressed | ControlVisualState::Dragging) {
                1.5
            } else {
                1.0
            };
        self.fill_round_rect(
            tx - outer_r,
            cy - outer_r,
            outer_r * 2.0,
            outer_r * 2.0,
            outer_r,
            outer_fill,
        );
        self.stroke_round_rect(
            tx - outer_r + 0.5,
            cy - outer_r + 0.5,
            outer_r * 2.0 - 1.0,
            outer_r * 2.0 - 1.0,
            outer_r,
            stroke_w,
            outer_stroke,
        );
        let inner_r = match state {
            ControlVisualState::Rest | ControlVisualState::Disabled => 5.0,
            ControlVisualState::Hover => 6.6,
            ControlVisualState::Pressed | ControlVisualState::Dragging => 4.2,
        };
        self.fill_round_rect(
            tx - inner_r,
            cy - inner_r,
            inner_r * 2.0,
            inner_r * 2.0,
            inner_r,
            active_col,
        );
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
            self.stroke_round_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, h * 0.5, 1.0, bd);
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
            let style_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                ..Default::default()
            };
            let stroke_style = unsafe {
                ID2D1Factory::CreateStrokeStyle(&engine.d2d_factory, &style_props, None).ok()
            };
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
                M31: rot.M31 * prev.M11 + rot.M32 * prev.M21 + rot.M31,
                M32: rot.M31 * prev.M12 + rot.M32 * prev.M22 + rot.M32,
            };
            self.dc.SetTransform(&combined);
            self.draw_text(text, fmt, x, y, w, h, color);
            self.dc.SetTransform(&prev);
        }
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
    static START_EMBLEM_GRAD_CACHE: std::cell::RefCell<Vec<((usize, [u32; 8]), ID2D1LinearGradientBrush)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static LINEAR_GRAD_CACHE: std::cell::RefCell<Vec<(LinearGradKey, ID2D1LinearGradientBrush)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone, PartialEq, Eq)]
struct LinearGradKey {
    dc_raw: usize,
    coords: [i32; 4],
    stops: Vec<[u32; 5]>,
}

#[inline]
fn rgba_bits(c: Rgba) -> [u32; 4] {
    [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]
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
            g.retain(|(k, _)| k.dc_raw != raw);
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
    unsafe {
        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(HWND::default(), screen_dc);
            return None;
        }
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: LIVE_BAR_LUMA_COLS as i32,
            biHeight: -1,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let hdib = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) {
            Ok(h) if !h.is_invalid() && !bits_ptr.is_null() => h,
            _ => {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(HWND::default(), screen_dc);
                return None;
            }
        };
        let old = SelectObject(mem_dc, hdib);
        let _ = SetStretchBltMode(mem_dc, HALFTONE);
        let _ = SetBrushOrgEx(mem_dc, 0, 0, None);
        let copied = StretchBlt(
            mem_dc,
            0,
            0,
            LIVE_BAR_LUMA_COLS as i32,
            1,
            screen_dc,
            x_px,
            y_px,
            w_px,
            h_px,
            SRCCOPY,
        )
        .as_bool();
        let out = if copied {
            let _ = GdiFlush();
            let px = std::slice::from_raw_parts(
                bits_ptr as *const u8,
                LIVE_BAR_LUMA_COLS * 4,
            );
            let mut raw = Vec::with_capacity(LIVE_BAR_LUMA_COLS);
            for c in 0..LIVE_BAR_LUMA_COLS {
                let i = c * 4;
                let b = px[i] as f32 / 255.0;
                let g = px[i + 1] as f32 / 255.0;
                let r = px[i + 2] as f32 / 255.0;
                let measured = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
                raw.push(invert_glass_strip_luma(measured, tint_luma, tint_a));
            }
            Some(smooth_luma_strip_3tap(&raw))
        } else {
            None
        };
        SelectObject(mem_dc, old);
        let _ = DeleteObject(hdib);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);
        out
    }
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

pub fn blur_bgra_box(
    pixels: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    passes: usize,
    sat_factor: f32,
) {
    if width == 0 || height == 0 || pixels.len() < width * height * 4 {
        return;
    }
    if radius > 0 && passes > 0 {
        let mut tmp = vec![0u8; width * height * 4];
        let win = (radius * 2 + 1) as f32;
        for _ in 0..passes {
            for y in 0..height {
                let row = y * width * 4;
                for x in 0..width {
                    let (mut sb, mut sg, mut sr, mut sa) = (0u32, 0u32, 0u32, 0u32);
                    for dx in -(radius as isize)..=(radius as isize) {
                        let sx = (x as isize + dx).clamp(0, width as isize - 1) as usize;
                        let idx = row + sx * 4;
                        sb += pixels[idx] as u32;
                        sg += pixels[idx + 1] as u32;
                        sr += pixels[idx + 2] as u32;
                        sa += pixels[idx + 3] as u32;
                    }
                    let out = row + x * 4;
                    tmp[out] = (sb as f32 / win).round().clamp(0.0, 255.0) as u8;
                    tmp[out + 1] = (sg as f32 / win).round().clamp(0.0, 255.0) as u8;
                    tmp[out + 2] = (sr as f32 / win).round().clamp(0.0, 255.0) as u8;
                    tmp[out + 3] = (sa as f32 / win).round().clamp(0.0, 255.0) as u8;
                }
            }
            for y in 0..height {
                for x in 0..width {
                    let (mut sb, mut sg, mut sr, mut sa) = (0u32, 0u32, 0u32, 0u32);
                    for dy in -(radius as isize)..=(radius as isize) {
                        let sy = (y as isize + dy).clamp(0, height as isize - 1) as usize;
                        let idx = (sy * width + x) * 4;
                        sb += tmp[idx] as u32;
                        sg += tmp[idx + 1] as u32;
                        sr += tmp[idx + 2] as u32;
                        sa += tmp[idx + 3] as u32;
                    }
                    let out = (y * width + x) * 4;
                    pixels[out] = (sb as f32 / win).round().clamp(0.0, 255.0) as u8;
                    pixels[out + 1] = (sg as f32 / win).round().clamp(0.0, 255.0) as u8;
                    pixels[out + 2] = (sr as f32 / win).round().clamp(0.0, 255.0) as u8;
                    pixels[out + 3] = (sa as f32 / win).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    if (sat_factor - 1.0).abs() > 0.01 {
        for px in pixels.chunks_exact_mut(4) {
            let b = px[0] as f32;
            let g = px[1] as f32;
            let r = px[2] as f32;
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            px[0] = (luma + (b - luma) * sat_factor).round().clamp(0.0, 255.0) as u8;
            px[1] = (luma + (g - luma) * sat_factor).round().clamp(0.0, 255.0) as u8;
            px[2] = (luma + (r - luma) * sat_factor).round().clamp(0.0, 255.0) as u8;
        }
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
    let total = size * sc;
    let u = total / 11.5;
    let x0 = cx - total * 0.5;
    let y0 = cy - total * 0.5;
    let r = (0.5 * u).max(0.4);
    let boost = if hovered { 0.06 } else { 0.0 };
    let lerp_white = |c: Rgba, t: f32| -> Rgba {
        if t <= 0.0 { c } else { Rgba::lerp(c, Rgba::new(255, 255, 255, 1.0), t) }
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
pub fn draw_win11_search_icon(dc: &ID2D1DeviceContext, cx: f32, cy: f32, size: f32, color: Rgba) {
    let lens_d = size * 0.66;
    let lens_r = lens_d * 0.5;
    let lens_cx = cx - size * 0.12;
    let lens_cy = cy - size * 0.12;
    let stroke = (size * 0.11).clamp(1.3, 2.2);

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
            x: cx + size * 0.42,
            y: cy + size * 0.42,
        };
        unsafe {
            let s_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                ..Default::default()
            };
            if let Ok(factory) = dc.GetFactory() {
                if let Ok(style) = factory.CreateStrokeStyle(&s_props, None) {
                    dc.DrawLine(p0, p1, &b, stroke, &style);
                    return;
                }
            }
            dc.DrawLine(p0, p1, &b, stroke, None);
        }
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
    let s = size * sc;
    let card_w = s * 0.65;
    let card_h = s * 0.62;
    let r = (s * 0.11).clamp(1.6, 2.8);
    let dx = s * 0.15;
    let dy = s * 0.14;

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
    stroke_round_rect(dc, bx + 0.5, by + 0.5, card_w - 1.0, card_h - 1.0, r, 0.7, back_rim);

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
    stroke_round_rect(dc, fx + 0.5, fy + 0.5, card_w - 1.0, card_h - 1.0, r, 0.8, front_rim);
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
    let q = |v: f32| (v * 10.0).round() as i32;
    let key = LinearGradKey {
        dc_raw: dc.as_raw() as usize,
        coords: [q(p0.x), q(p0.y), q(p1.x), q(p1.y)],
        stops: stops
            .iter()
            .map(|(pos, c)| {
                let b = rgba_bits(*c);
                [pos.to_bits(), b[0], b[1], b[2], b[3]]
            })
            .collect(),
    };
    if let Some(hit) = LINEAR_GRAD_CACHE.with(|cell| {
        cell.try_borrow_mut().ok().and_then(|mut g| {
            let idx = g.iter().position(|(k, _)| *k == key)?;
            let item = g.remove(idx);
            let b = item.1.clone();
            g.push(item);
            b.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>().ok()
        })
    }) {
        return Some(hit);
    }
    let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|(pos, col)| D2D1_GRADIENT_STOP {
            position: *pos,
            color: col.to_d2d(),
        })
        .collect();
    unsafe {
        let col1 = dc
            .CreateGradientStopCollection(
                &d2d_stops,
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
        let lgb = dc.CreateLinearGradientBrush(&props, None, &col).ok()?;
        let b: windows::Win32::Graphics::Direct2D::ID2D1Brush = lgb.cast().ok()?;
        LINEAR_GRAD_CACHE.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                if g.len() >= 24 {
                    g.remove(0);
                }
                g.push((key, lgb));
            }
        });
        Some(b)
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
        D2D_POINT_2F { x, y },
        D2D_POINT_2F { x, y: y + h },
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
    let bmp_opacity = 1.0;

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
            bmp_opacity,
            D2D1_INTERPOLATION_MODE_LINEAR,
            Some(&src),
            None,
        );
        if layer_pushed {
            dc.PopLayer();
        }
    }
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
    let mut layer_pushed = false;
    let max_spread = 11.5f32;
    let outer_bounds = D2D_RECT_F {
        left: x - max_spread - 2.0,
        top: y - max_spread - 2.0,
        right: x + w + max_spread + 2.0,
        bottom: y + h + max_spread + 8.0,
    };
    unsafe {
        if let Ok(factory) = dc.GetFactory() {
            if let (Ok(outer_rect_geo), Ok(inner_rr_geo), Ok(mask_path)) = (
                factory.CreateRectangleGeometry(&outer_bounds),
                factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    radiusX: r,
                    radiusY: r,
                }),
                factory.CreatePathGeometry(),
            ) {
                if let Ok(sink) = mask_path.Open() {
                    if outer_rect_geo
                        .CombineWithGeometry(&inner_rr_geo, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)
                        .is_ok()
                        && sink.Close().is_ok()
                    {
                        let mut params = D2D1_LAYER_PARAMETERS1 {
                            contentBounds: outer_bounds,
                            geometricMask: std::mem::ManuallyDrop::new(Some(mask_path.into())),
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
        }
    }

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
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let dst = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
    let p_tl = D2D_POINT_2F { x, y };
    let p_br = D2D_POINT_2F { x: x + w, y: y + h };
    match material {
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
            let rim = if alt {
                pal.border.with_alpha((pal.border.a * 1.15).min(0.45))
            } else {
                pal.border
            };
            stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, rim);
        }
        BackdropMaterial::Acrylic => {
            // Frosted Glass (Atrium preset): frosted tint & grain proportional to opacity + clean single outer rim
            let dark_tint = (tint.r + tint.g + tint.b) < 1.3;
            let hi = if pal.liquid_specular { pal.glass_highlight.clamp(0.0, 1.0) } else { 0.15 };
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
            let rim_tl = (0.20 + 0.28 * hi).clamp(0.14, 0.56);
            let rim_mid = (0.08 + 0.08 * hi).clamp(0.06, 0.20);
            let rim_br = (0.12 + 0.16 * hi).clamp(0.08, 0.36);
            stroke_linear_gradient_round_rect(
                dc,
                x + 0.5,
                y + 0.5,
                (w - 1.0).max(1.0),
                (h - 1.0).max(1.0),
                r,
                1.0,
                &[
                    (0.0, Rgba::new(255, 255, 255, rim_tl)),
                    (0.45, Rgba::new(255, 255, 255, rim_mid)),
                    (1.0, Rgba::new(255, 255, 255, rim_br)),
                ],
                p_tl,
                p_br,
            );
        }
        BackdropMaterial::LiquidGlass => {
            // Liquid Glass (Atrium glass.hlsl optical stack): clear core + flush top sheen + subtle bottom bevel + clean single outer rim
            let dark_tint = (tint.r + tint.g + tint.b) < 1.3;
            let hi = if pal.liquid_specular { pal.glass_highlight.clamp(0.0, 1.0) } else { 0.15 };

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

            // Single crisp diagonal specular outer rim (no double inset border)
            if pal.liquid_specular {
                let rim_tl = (0.34 + 0.50 * hi).clamp(0.26, 0.90);
                let rim_mid = (0.08 + 0.10 * hi).clamp(0.06, 0.22);
                let rim_br = (0.16 + 0.22 * hi).clamp(0.12, 0.44);
                stroke_linear_gradient_round_rect(
                    dc,
                    x + 0.5,
                    y + 0.5,
                    (w - 1.0).max(1.0),
                    (h - 1.0).max(1.0),
                    r,
                    1.05,
                    &[
                        (0.0, Rgba::new(255, 255, 255, rim_tl)),
                        (0.42, Rgba::new(255, 255, 255, rim_mid)),
                        (1.0, Rgba::new(255, 255, 255, rim_br)),
                    ],
                    p_tl,
                    p_br,
                );
            } else {
                stroke_round_rect(dc, x + 0.5, y + 0.5, (w - 1.0).max(1.0), (h - 1.0).max(1.0), r, 1.0, pal.border);
            }
        }
        BackdropMaterial::Solid => {
            fill_round_rect(dc, x, y, w, h, r, tint);
            stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, pal.border);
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
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    fill_rect(dc, 0.0, 0.0, w, h, tint);
    if matches!(material, BackdropMaterial::Acrylic | BackdropMaterial::LiquidGlass) {
        let top_a = if material == BackdropMaterial::LiquidGlass && pal.liquid_specular {
            0.08
        } else {
            0.035
        };
        let sheen_h = (h * 0.28).clamp(16.0, 96.0);
        fill_vertical_gradient_round_rect(
            dc,
            0.0,
            0.0,
            w,
            sheen_h,
            0.0,
            Rgba::new(255, 255, 255, top_a),
            Rgba::new(255, 255, 255, top_a * 0.25),
            Rgba::new(255, 255, 255, 0.0),
        );
    }
    if !crate::native::os_capabilities().supports_dwm_round_corners {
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

    draw_bar_material_surface(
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
    );

    if hi > 0.10 && matches!(material, BackdropMaterial::Mica | BackdropMaterial::MicaAlt) {
        let rim = dock_pal.border.with_alpha((dock_pal.border.a + 0.16 * hi).min(0.65));
        stroke_round_rect(dc, x + 0.5, y + 0.5, (w - 1.0).max(1.0), (h - 1.0).max(1.0), r, 1.0, rim);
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
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
        WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    let wide = to_wide(path);
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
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
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
        WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    let wide = to_wide(path);
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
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
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
        IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    let wide = to_wide(path);
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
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
    let f = fraction.clamp(0.0, 1.0);
    let cy = y + h * 0.5;
    let track_h = 4.0f32;
    let track_col = match state {
        ControlVisualState::Hover | ControlVisualState::Dragging | ControlVisualState::Pressed => {
            pal.switch_off.with_alpha((pal.switch_off.a * 1.45).min(0.45))
        }
        _ => pal.pill_bg,
    };
    fill_round_rect(dc, x, cy - track_h * 0.5, w, track_h, 2.0, track_col);
    let fill_w = (w * f).max(track_h);
    let active_col = match state {
        ControlVisualState::Hover => Rgba::lerp(pal.accent, Rgba::new(255, 255, 255, 1.0), 0.08),
        ControlVisualState::Pressed | ControlVisualState::Dragging => {
            Rgba::lerp(pal.accent, Rgba::new(0, 0, 0, 1.0), 0.08)
        }
        _ => pal.accent,
    };
    fill_round_rect(dc, x, cy - track_h * 0.5, fill_w, track_h, 2.0, active_col);

    let outer_r = match state {
        ControlVisualState::Pressed | ControlVisualState::Dragging => 10.5,
        _ => 10.0,
    };
    let tx = (x + w * f).clamp(x + outer_r * 0.25, x + w - outer_r * 0.25);
    let dark = pal.text_primary.r > 0.7;
    let outer_fill = if dark {
        Rgba::new(68, 68, 72, 1.0)
    } else {
        Rgba::new(255, 255, 255, 1.0)
    };
    let outer_stroke = match state {
        ControlVisualState::Pressed | ControlVisualState::Dragging => pal.accent.with_alpha(0.85),
        ControlVisualState::Hover => pal.border.with_alpha((pal.border.a * 1.5).min(0.45)),
        _ => pal.border.with_alpha((pal.border.a * 1.1).min(0.32)),
    };
    let stroke_w = if matches!(state, ControlVisualState::Pressed | ControlVisualState::Dragging) {
        1.5
    } else {
        1.0
    };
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
        outer_r,
        stroke_w,
        outer_stroke,
    );

    let inner_r = match state {
        ControlVisualState::Rest | ControlVisualState::Disabled => 5.0,
        ControlVisualState::Hover => 6.6,
        ControlVisualState::Pressed | ControlVisualState::Dragging => 4.2,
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
        stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, h * 0.5, 1.0, bd);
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
        stroke_round_rect(dc, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 11.0, 1.0, pal.border);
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
) {
    let fmt = &engine.fonts.caption_bold;
    let tw = (engine.measure_text_width(text, fmt, 240.0, 24.0) + 22.0).clamp(48.0, 220.0);
    let th = 26.0;
    let tx = (anchor_cx - tw * 0.5).clamp(min_x, (max_x - tw).max(min_x));
    let ty = if point_down { anchor_y - th - 6.0 } else { anchor_y + 6.0 };

    fill_round_rect(dc, tx, ty, tw, th, 8.0, pal.tooltip_bg);
    stroke_round_rect(dc, tx + 0.5, ty + 0.5, tw - 1.0, th - 1.0, 8.0, 1.0, pal.border);
    draw_text(dc, text, fmt, tx, ty, tw, th, pal.text_primary);

    // Small pointer triangle
    if let (Ok(geo), Some(b)) = (
        unsafe { engine.d2d_factory.CreatePathGeometry() },
        brush(dc, pal.tooltip_bg),
    ) {
        let px = anchor_cx.clamp(tx + 10.0, tx + tw - 10.0);
        unsafe {
            if let Ok(sink) = geo.Open() {
                if point_down {
                    sink.BeginFigure(D2D_POINT_2F { x: px - 5.0, y: ty + th - 0.5 }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(D2D_POINT_2F { x: px + 5.0, y: ty + th - 0.5 });
                    sink.AddLine(D2D_POINT_2F { x: px, y: ty + th + 4.5 });
                } else {
                    sink.BeginFigure(D2D_POINT_2F { x: px - 5.0, y: ty + 0.5 }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(D2D_POINT_2F { x: px + 5.0, y: ty + 0.5 });
                    sink.AddLine(D2D_POINT_2F { x: px, y: ty - 4.5 });
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = sink.Close();
                dc.FillGeometry(&geo, &b, None);
            }
        }
    }
}

pub fn hbitmap_to_d2d_bitmap(dc: &ID2D1DeviceContext, hbmp: HBITMAP) -> Option<ID2D1Bitmap> {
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
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        ID2D1RenderTarget::CreateBitmap(
            dc,
            D2D_SIZE_U {
                width: w as u32,
                height: h as u32,
            },
            Some(pixels.as_ptr() as *const _),
            (w * 4) as u32,
            &props,
        )
        .ok()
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

fn extract_hicon_premul_bgra_with_limit(
    hicon: HICON,
    limit: i32,
) -> Option<(u32, u32, Vec<u8>)> {
    if hicon.0.is_null() {
        return None;
    }
    unsafe {
        let mut dim = 32i32;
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

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dim,
                biHeight: -dim,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(hdib) = CreateDIBSection(HDC::default(), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) else {
            return None;
        };
        if hdib.0.is_null() || bits_ptr.is_null() {
            return None;
        }

        let byte_len = (dim * dim * 4) as usize;
        let mem_dc = CreateCompatibleDC(HDC::default());
        let old_bmp = SelectObject(mem_dc, hdib);
        let slice = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, byte_len);

        // Pass 1: Black matte
        slice.fill(0x00);
        let _ = DrawIconEx(mem_dc, 0, 0, hicon, dim, dim, 0, None, DI_NORMAL);
        let black_px = slice.to_vec();

        // Pass 2: White matte
        slice.fill(0xFF);
        let _ = DrawIconEx(mem_dc, 0, 0, hicon, dim, dim, 0, None, DI_NORMAL);
        let white_px = slice.to_vec();

        let _ = SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(hdib);
        let _ = DeleteDC(mem_dc);

        let premul = recover_premul_bgra_from_dual_matte(&black_px, &white_px);
        if !premul.chunks_exact(4).any(|p| p[3] >= 12) {
            return None;
        }
        Some((dim as u32, dim as u32, premul))
    }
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
    if secured && enabled {
        fill_round_rect(dc, x + w - 12.5, y + h - 13.5, 11.5, 11.5, 3.0, cutout_bg);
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
        let style_props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            ..Default::default()
        };
        let stroke_style = unsafe {
            ID2D1Factory::CreateStrokeStyle(&engine.d2d_factory, &style_props, None).ok()
        };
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
pub fn draw_fluentbar_logo(dc: &ID2D1DeviceContext, x: f32, y: f32, size: f32) {
    APP_LOGO_BITMAP.with_borrow_mut(|cache| {
        let raw = dc.as_raw() as usize;
        if cache.as_ref().is_none_or(|(context, _)| *context != raw) {
            *cache = create_fluentbar_app_bitmap(dc).map(|bitmap| (raw, bitmap));
        }
        if let Some((_, bitmap)) = cache {
            draw_bitmap(dc, bitmap, D2D_RECT_F { left: x, top: y, right: x + size, bottom: y + size });
        }
    });
}

const APP_ICON_BITMAP_SIZE: i32 = 128;

/// Keep the full embedded frame for high DPI and for taskbar magnification.
pub(crate) fn create_fluentbar_app_bitmap(dc: &ID2D1DeviceContext) -> Option<ID2D1Bitmap> {
    hicon_to_d2d_bitmap_with_limit(
        dc,
        create_fluentbar_app_hicon(APP_ICON_BITMAP_SIZE),
        true,
        APP_ICON_BITMAP_SIZE,
    )
}

/// Returns an owned icon handle for the requested size.
pub fn create_fluentbar_app_hicon(size: i32) -> HICON {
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

/// Exact-radius WinRT Composition host backdrop blur for FloatingDock HWNDs (eliminates 8px DWM corners).
pub struct RoundedBackdropHost {
    hwnd: HWND,
    compositor: windows::UI::Composition::Compositor,
    _target: windows::UI::Composition::Desktop::DesktopWindowTarget,
    visual: windows::UI::Composition::SpriteVisual,
    round_geom: windows::UI::Composition::CompositionRoundedRectangleGeometry,
    host_brush: windows::UI::Composition::CompositionBrush,
    sigma: f32,
    saturation: f32,
    opacity: f32,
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

fn ensure_thread_dispatcher_queue() {
    use std::cell::RefCell;
    use windows::System::DispatcherQueueController;
    use windows::Win32::System::WinRT::{
        CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE,
        DQTYPE_THREAD_CURRENT,
    };
    thread_local! {
        static DQ_GUARD: RefCell<Option<DispatcherQueueController>> = const { RefCell::new(None) };
    }
    DQ_GUARD.with(|cell| {
        if cell.borrow().is_none() {
            let opts = DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            };
            if let Ok(ctrl) = unsafe { CreateDispatcherQueueController(opts) } {
                *cell.borrow_mut() = Some(ctrl);
            }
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
) -> Result<(windows::UI::Composition::CompositionBrush, f32), String> {
    use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
    use windows::UI::Composition::{CompositionBrush, CompositionEffectSourceParameter};

    let eff_sat = saturation.clamp(0.5, 1.5);
    if sigma < 0.05 {
        if (eff_sat - 1.0).abs() > 0.01 {
            let sat_only = (|| -> Result<CompositionBrush, String> {
                let src_param = CompositionEffectSourceParameter::Create(&windows_core::HSTRING::from("Source"))
                    .map_err(|e| format!("CompositionEffectSourceParameter::Create: {e}"))?;
                let src_iface: IGraphicsEffectSource = src_param
                    .cast()
                    .map_err(|e| format!("cast IGraphicsEffectSource: {e}"))?;
                let sat_obj = CompSaturationEffect {
                    name: std::sync::Mutex::new(windows_core::HSTRING::from("FluentBarDockVibrancy")),
                    saturation: eff_sat,
                    source: src_iface,
                };
                let sat_iface: IGraphicsEffect = sat_obj.into();
                let sat_factory = compositor
                    .CreateEffectFactory(&sat_iface)
                    .map_err(|e| format!("CreateEffectFactory(VibrancyOnly): {e}"))?;
                if !effect_factory_load_ok(&sat_factory) {
                    return Err("CreateEffectFactory(VibrancyOnly) load status failed".into());
                }
                let effect_brush = sat_factory
                    .CreateBrush()
                    .map_err(|e| format!("CreateBrush(VibrancyOnly): {e}"))?;
                effect_brush
                    .SetSourceParameter(&windows_core::HSTRING::from("Source"), host_brush)
                    .map_err(|e| format!("SetSourceParameter(VibrancyOnly): {e}"))?;
                effect_brush
                    .cast::<CompositionBrush>()
                    .map_err(|e| format!("cast effect CompositionBrush: {e}"))
            })();
            return match sat_only {
                Ok(b) => Ok((b, eff_sat)),
                Err(_) => Ok((host_brush.clone(), 1.0)),
            };
        }
        return Ok((host_brush.clone(), 1.0));
    }

    let build_blur_only_factory = || -> Result<windows::UI::Composition::CompositionEffectFactory, String> {
        let src_param = CompositionEffectSourceParameter::Create(&windows_core::HSTRING::from("Source"))
            .map_err(|e| format!("CompositionEffectSourceParameter::Create: {e}"))?;
        let src_iface: IGraphicsEffectSource = src_param
            .cast()
            .map_err(|e| format!("cast IGraphicsEffectSource: {e}"))?;
        let blur_obj = CompBlurEffect {
            name: std::sync::Mutex::new(windows_core::HSTRING::from("FluentBarDockBlur")),
            sigma,
            source: src_iface,
        };
        let effect_iface: IGraphicsEffect = blur_obj.into();
        let factory = compositor
            .CreateEffectFactory(&effect_iface)
            .map_err(|e| format!("CreateEffectFactory: {e}"))?;
        if !effect_factory_load_ok(&factory) {
            return Err("CreateEffectFactory(Blur) load status failed".into());
        }
        Ok(factory)
    };
    let (factory, act_s) = if (eff_sat - 1.0).abs() > 0.01 {
        let chained = (|| -> Result<windows::UI::Composition::CompositionEffectFactory, String> {
            let src_param = CompositionEffectSourceParameter::Create(&windows_core::HSTRING::from("Source"))
                .map_err(|e| format!("CompositionEffectSourceParameter::Create: {e}"))?;
            let src_iface: IGraphicsEffectSource = src_param
                .cast()
                .map_err(|e| format!("cast IGraphicsEffectSource: {e}"))?;
            let blur_obj = CompBlurEffect {
                name: std::sync::Mutex::new(windows_core::HSTRING::from("FluentBarDockBlur")),
                sigma,
                source: src_iface,
            };
            let blur_src: IGraphicsEffectSource = blur_obj.into();
            let sat_obj = CompSaturationEffect {
                name: std::sync::Mutex::new(windows_core::HSTRING::from("FluentBarDockVibrancy")),
                saturation: eff_sat,
                source: blur_src,
            };
            let sat_iface: IGraphicsEffect = sat_obj.into();
            let f = compositor
                .CreateEffectFactory(&sat_iface)
                .map_err(|e| format!("CreateEffectFactory(Vibrancy): {e}"))?;
            if !effect_factory_load_ok(&f) {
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
    let effect_brush = factory
        .CreateBrush()
        .map_err(|e| format!("CreateBrush: {e}"))?;
    effect_brush
        .SetSourceParameter(&windows_core::HSTRING::from("Source"), host_brush)
        .map_err(|e| format!("SetSourceParameter: {e}"))?;
    let b: CompositionBrush = effect_brush
        .cast()
        .map_err(|e| format!("cast effect CompositionBrush: {e}"))?;
    Ok((b, act_s))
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
                eprintln!("[FluentBar] RoundedBackdropHost init failed: {err}");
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

    pub fn new_checked_with_options(
        hwnd: HWND,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        sigma: f32,
        saturation: f32,
        opacity: f32,
    ) -> Result<Self, String> {
        use windows::Foundation::Numerics::Vector2;
        use windows::UI::Composition::{CompositionBrush, CompositionClip, Compositor};
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
            DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        };
        use windows::Win32::Graphics::Gdi::SetWindowRgn;
        use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;

        let caps = crate::native::os_capabilities();
        if !caps.supports_winrt_host_backdrop {
            return Err("HostBackdropBrush unsupported on this Windows build".into());
        }
        ensure_thread_dispatcher_queue();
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
            let _ = SetWindowRgn(hwnd, None, true);
        }

        let compositor = Compositor::new().map_err(|e| format!("Compositor::new: {e}"))?;
        let interop: ICompositorDesktopInterop = compositor
            .cast()
            .map_err(|e| format!("cast ICompositorDesktopInterop: {e}"))?;
        let target = unsafe {
            interop
                .CreateDesktopWindowTarget(hwnd, false)
                .map_err(|e| format!("CreateDesktopWindowTarget: {e}"))?
        };
        let host_brush: CompositionBrush = compositor
            .CreateHostBackdropBrush()
            .map_err(|e| format!("CreateHostBackdropBrush: {e}"))?
            .cast()
            .map_err(|e| format!("cast HostBackdropBrush: {e}"))?;
        let (comp_brush, active_sat) = build_backdrop_brush(&compositor, &host_brush, sigma, saturation)?;

        let visual = compositor
            .CreateSpriteVisual()
            .map_err(|e| format!("CreateSpriteVisual: {e}"))?;
        let sz = Vector2 {
            X: w_px.max(1.0),
            Y: h_px.max(1.0),
        };
        let eff_op = opacity.clamp(0.0, 1.0);
        visual
            .SetBrush(&comp_brush)
            .map_err(|e| format!("SetBrush: {e}"))?;
        visual
            .SetOpacity(eff_op)
            .map_err(|e| format!("SetOpacity: {e}"))?;
        visual.SetSize(sz).map_err(|e| format!("SetSize: {e}"))?;

        let round_geom = compositor
            .CreateRoundedRectangleGeometry()
            .map_err(|e| format!("CreateRoundedRectangleGeometry: {e}"))?;
        round_geom
            .SetSize(sz)
            .map_err(|e| format!("round_geom SetSize: {e}"))?;
        let rr = radius_px.max(0.0).min(sz.X * 0.5).min(sz.Y * 0.5);
        round_geom
            .SetCornerRadius(Vector2 { X: rr, Y: rr })
            .map_err(|e| format!("SetCornerRadius: {e}"))?;
        let clip_obj = compositor
            .CreateGeometricClipWithGeometry(&round_geom)
            .map_err(|e| format!("CreateGeometricClipWithGeometry: {e}"))?;
        let clip_iface: CompositionClip = clip_obj
            .cast()
            .map_err(|e| format!("cast CompositionClip: {e}"))?;
        visual.SetClip(&clip_iface).map_err(|e| format!("SetClip: {e}"))?;

        let root_visual: windows::UI::Composition::Visual = visual
            .cast()
            .map_err(|e| format!("cast Visual: {e}"))?;
        target
            .SetRoot(&root_visual)
            .map_err(|e| format!("target.SetRoot: {e}"))?;

        Ok(Self {
            hwnd,
            compositor,
            _target: target,
            visual,
            round_geom,
            host_brush,
            sigma,
            saturation: active_sat,
            opacity: eff_op,
        })
    }

    pub fn update(&self, w_px: f32, h_px: f32, radius_px: f32) -> windows::core::Result<()> {
        use windows::Foundation::Numerics::Vector2;
        let sz = Vector2 {
            X: w_px.max(1.0),
            Y: h_px.max(1.0),
        };
        let rr = radius_px.max(0.0).min(sz.X * 0.5).min(sz.Y * 0.5);
        self.visual.SetSize(sz)?;
        self.round_geom.SetSize(sz)?;
        self.round_geom.SetCornerRadius(Vector2 { X: rr, Y: rr })?;
        Ok(())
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
        self.update(w_px, h_px, radius_px)
            .map_err(|e| format!("RoundedBackdropHost::update: {e}"))?;
        let eff_op = opacity.clamp(0.0, 1.0);
        if (self.opacity - eff_op).abs() >= 0.005 {
            self.visual
                .SetOpacity(eff_op)
                .map_err(|e| format!("RoundedBackdropHost::SetOpacity: {e}"))?;
            self.opacity = eff_op;
        }
        let eff_sat = saturation.clamp(0.5, 1.5);
        if (self.sigma - sigma).abs() >= 0.25
            || ((self.sigma >= 0.05) != (sigma >= 0.05))
            || (self.saturation - eff_sat).abs() >= 0.02
        {
            let (new_brush, active_sat) =
                build_backdrop_brush(&self.compositor, &self.host_brush, sigma, eff_sat)?;
            self.visual
                .SetBrush(&new_brush)
                .map_err(|e| format!("RoundedBackdropHost::SetBrush: {e}"))?;
            self.sigma = sigma;
            self.saturation = active_sat;
        }
        Ok(())
    }

    pub fn sigma(&self) -> f32 {
        self.sigma
    }

    pub fn saturation(&self) -> f32 {
        self.saturation
    }
}

impl Drop for RoundedBackdropHost {
    fn drop(&mut self) {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
        let _ = self._target.SetRoot(None);
        let _ = self._target.Close();
        unsafe {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executable_icon_can_be_loaded_at_tray_and_window_sizes() {
        for size in [16, 24, 48, 128] {
            let icon = create_fluentbar_app_hicon(size);
            assert!(!icon.0.is_null(), "could not load {size}px executable icon");
            unsafe { DestroyIcon(icon).unwrap() };
        }
    }

    #[test]
    fn brand_icon_conversion_preserves_the_high_dpi_frame() {
        let icon = create_fluentbar_app_hicon(APP_ICON_BITMAP_SIZE);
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
}
