use super::*;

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
    pub cal_clock: IDWriteTextFormat,
    pub cal_day_regular: IDWriteTextFormat,
    pub cal_day_medium: IDWriteTextFormat,
    pub cal_day_bold: IDWriteTextFormat,
    pub cal_weekday: IDWriteTextFormat,
    pub cal_sub: IDWriteTextFormat,
    pub cal_sub_bold: IDWriteTextFormat,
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

pub(super) fn pick_icon_font_family(dw: &IDWriteFactory) -> &'static str {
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
    pub(super) fn new(dw: &IDWriteFactory) -> windows::core::Result<Self> {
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
            cal_clock: make_fmt_weight(dw, "Segoe UI Variable Display", 26.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            cal_day_regular: make_fmt_center_weight(dw, "Segoe UI Variable Text", 13.5, DWRITE_FONT_WEIGHT_NORMAL)?,
            cal_day_medium: make_fmt_center_weight(dw, "Segoe UI Variable Text", 13.5, DWRITE_FONT_WEIGHT_MEDIUM)?,
            cal_day_bold: make_fmt_center_weight(dw, "Segoe UI Variable Text", 13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            cal_weekday: make_fmt_center_weight(dw, "Microsoft YaHei UI", 11.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            cal_sub: make_fmt_center_weight(dw, "Microsoft YaHei UI", 9.5, DWRITE_FONT_WEIGHT_NORMAL)?,
            cal_sub_bold: make_fmt_center_weight(dw, "Microsoft YaHei UI", 9.5, DWRITE_FONT_WEIGHT_MEDIUM)?,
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

fn make_fmt_center_weight(
    dw: &IDWriteFactory,
    family: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
) -> windows::core::Result<IDWriteTextFormat> {
    let fmt = make_fmt_weight(dw, family, size, weight)?;
    unsafe {
        fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
    }
    Ok(fmt)
}

pub fn make_scaled_center_text_format(dw: &IDWriteFactory, size: f32) -> Option<IDWriteTextFormat> {
    make_fmt(dw, "Microsoft YaHei UI", size.clamp(4.0, 13.0), false, true, true, false).ok()
}

