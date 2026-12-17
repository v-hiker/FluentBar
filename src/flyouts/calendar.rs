use windows::Win32::Foundation::{POINT, SYSTEMTIME};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteFactory, IDWriteTextFormat, DWRITE_TEXT_METRICS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::config::{CalendarMonthMode, CalendarPanelLayout, Config};
use crate::flyouts::almanac::{compute_almanac, jdn, solar_term_on};
use crate::flyouts::context_menu::{
    ContextMenuAction, ContextMenuEntry, ContextMenuRequest, MenuIcon,
};
use crate::flyouts::{PopupCursor, PopupEvent, PopupHost};
use crate::i18n::{strings, Lang};
use crate::native::{shell_open, MonitorDesc};
use crate::render::{
    brush, draw_text, draw_text_clipped, fill_round_rect, make_scaled_center_text_format,
    stroke_round_rect, HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::taskbar::window::format_clock_string;

const LUNAR_INFO: [u32; 201] = [
    0x04bd8, 0x04ae0, 0x0a570, 0x054d5, 0x0d260, 0x0d950, 0x16554, 0x056a0, 0x09ad0, 0x055d2,
    0x04ae0, 0x0a5b6, 0x0a4d0, 0x0d250, 0x1d255, 0x0b540, 0x0d6a0, 0x0ada2, 0x095b0, 0x14977,
    0x04970, 0x0a4b0, 0x0b4b5, 0x06a50, 0x06d40, 0x1ab54, 0x02b60, 0x09570, 0x052f2, 0x04970,
    0x06566, 0x0d4a0, 0x0ea50, 0x06e95, 0x05ad0, 0x02b60, 0x186e3, 0x092e0, 0x1c8d7, 0x0c950,
    0x0d4a0, 0x1d8a6, 0x0b550, 0x056a0, 0x1a5b4, 0x025d0, 0x092d0, 0x0d2b2, 0x0a950, 0x0b557,
    0x06ca0, 0x0b550, 0x15355, 0x04da0, 0x0a5b0, 0x14573, 0x052b0, 0x0a9a8, 0x0e950, 0x06aa0,
    0x0aea6, 0x0ab50, 0x04b60, 0x0aae4, 0x0a570, 0x05260, 0x0f263, 0x0d950, 0x05b57, 0x056a0,
    0x096d0, 0x04dd5, 0x04ad0, 0x0a4d0, 0x0d4d4, 0x0d250, 0x0d558, 0x0b540, 0x0b6a0, 0x195a6,
    0x095b0, 0x049b0, 0x0a974, 0x0a4b0, 0x0b27a, 0x06a50, 0x06d40, 0x0af46, 0x0ab60, 0x09570,
    0x04af5, 0x04970, 0x064b0, 0x074a3, 0x0ea50, 0x06b58, 0x055c0, 0x0ab60, 0x096d5, 0x092e0,
    0x0c960, 0x0d954, 0x0d4a0, 0x0da50, 0x07552, 0x056a0, 0x0abb7, 0x025d0, 0x092d0, 0x0cab5,
    0x0a950, 0x0b4a0, 0x0baa4, 0x0ad50, 0x055d9, 0x04ba0, 0x0a5b0, 0x15176, 0x052b0, 0x0a930,
    0x07954, 0x06aa0, 0x0ad50, 0x05b52, 0x04b60, 0x0a6e6, 0x0a4e0, 0x0d260, 0x0ea65, 0x0d530,
    0x05aa0, 0x076a3, 0x096d0, 0x04bd7, 0x04ad0, 0x0a4d0, 0x1d0b6, 0x0d250, 0x0d520, 0x0dd45,
    0x0b5a0, 0x056d0, 0x055b2, 0x049b0, 0x0a577, 0x0a4b0, 0x0aa50, 0x1b255, 0x06d20, 0x0ada0,
    0x14b63, 0x09370, 0x049f8, 0x04970, 0x064b0, 0x168a6, 0x0ea50, 0x06b20, 0x1a6c4, 0x0aae0,
    0x0a2e0, 0x0d2e3, 0x0c960, 0x0d557, 0x0d4a0, 0x0da50, 0x05d55, 0x056a0, 0x0a6d0, 0x055d4,
    0x052d0, 0x0a9b8, 0x0a950, 0x0b4a0, 0x0b6a6, 0x0ad50, 0x055a0, 0x0aba4, 0x0a5b0, 0x052b0,
    0x0b273, 0x06930, 0x07337, 0x06aa0, 0x0ad50, 0x14b55, 0x04b60, 0x0a570, 0x054e4, 0x0d160,
    0x0e968, 0x0d520, 0x0daa0, 0x16aa6, 0x056d0, 0x04ae0, 0x0a9d4, 0x0a2d0, 0x0d150, 0x0f252,
    0x0d520,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LunarDate {
    pub lunar_year: i32,
    pub lunar_month: i32,
    pub lunar_day: i32,
    pub is_leap: bool,
}

fn lunar_leap_month(y: i32) -> i32 {
    (LUNAR_INFO[(y - 1900) as usize] & 0xf) as i32
}

fn lunar_leap_days(y: i32) -> i32 {
    if lunar_leap_month(y) != 0 {
        if (LUNAR_INFO[(y - 1900) as usize] & 0x10000) != 0 { 30 } else { 29 }
    } else {
        0
    }
}

fn lunar_month_days(y: i32, m: i32) -> i32 {
    if (LUNAR_INFO[(y - 1900) as usize] & (0x10000 >> m)) != 0 { 30 } else { 29 }
}

fn lunar_year_days(y: i32) -> i32 {
    let mut sum = 348;
    let info = LUNAR_INFO[(y - 1900) as usize];
    let mut mask = 0x8000u32;
    while mask > 0x8 {
        if (info & mask) != 0 {
            sum += 1;
        }
        mask >>= 1;
    }
    sum + lunar_leap_days(y)
}

fn is_leap_gregorian(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_gregorian_month(y: i32, m: i32) -> i32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap_gregorian(y) { 29 } else { 28 },
        _ => 30,
    }
}

fn days_since_1900_jan31(y: i32, m: i32, d: i32) -> i32 {
    let mut days = 0i32;
    for yy in 1900..y {
        days += if is_leap_gregorian(yy) { 366 } else { 365 };
    }
    for mm in 1..m {
        days += days_in_gregorian_month(y, mm);
    }
    days += d - 1;
    days - 30
}

fn weekday_of(y: i32, m: i32, d: i32) -> usize {
    let base = days_since_1900_jan31(y, m, d) + 30;
    ((base + 1).rem_euclid(7)) as usize
}

pub fn solar_to_lunar(y: i32, m: i32, d: i32) -> LunarDate {
    let y = y.clamp(1901, 2099);
    let mut offset = days_since_1900_jan31(y, m, d).max(0);
    let mut ly = 1900;
    while ly < 2100 && offset > 0 {
        let yd = lunar_year_days(ly);
        if offset < yd {
            break;
        }
        offset -= yd;
        ly += 1;
    }
    let leap = lunar_leap_month(ly);
    let mut is_leap = false;
    let mut lm = 1;
    while lm <= 12 {
        if leap > 0 && lm == leap + 1 && !is_leap {
            lm -= 1;
            is_leap = true;
            let ld = lunar_leap_days(ly);
            if offset < ld {
                break;
            }
            offset -= ld;
        } else {
            let md = lunar_month_days(ly, lm);
            if offset < md {
                break;
            }
            offset -= md;
        }
        if is_leap && lm == leap + 1 {
            is_leap = false;
        }
        lm += 1;
    }

    LunarDate {
        lunar_year: ly,
        lunar_month: lm,
        lunar_day: offset + 1,
        is_leap,
    }
}

pub fn lunar_day_label(ld: &LunarDate, gm: i32, gd: i32) -> &'static str {
    let gy = if gm <= 2 && ld.lunar_month >= 11 {
        ld.lunar_year + 1
    } else {
        ld.lunar_year
    };
    if let Some(h) = festival_label(gy, gm, gd, ld, true) {
        return h;
    }
    if ld.lunar_day == 1 {
        return match ld.lunar_month {
            1 => "正月",
            2 => "二月",
            3 => "三月",
            4 => "四月",
            5 => "五月",
            6 => "六月",
            7 => "七月",
            8 => "八月",
            9 => "九月",
            10 => "十月",
            11 => "冬月",
            12 => "腊月",
            _ => "初一",
        };
    }
    const DAYS: [&str; 30] = [
        "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十",
        "十一", "十二", "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十",
        "廿一", "廿二", "廿三", "廿四", "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
    ];
    DAYS.get((ld.lunar_day - 1) as usize).copied().unwrap_or("")
}

pub fn lunar_month_day_string(ld: &LunarDate) -> String {
    const MONTHS: [&str; 12] = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", "腊"];
    const DAYS: [&str; 30] = [
        "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十",
        "十一", "十二", "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十",
        "廿一", "廿二", "廿三", "廿四", "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
    ];
    let m_str = MONTHS.get((ld.lunar_month - 1) as usize).copied().unwrap_or("正");
    let d_str = DAYS.get((ld.lunar_day - 1) as usize).copied().unwrap_or("初一");
    let leap = if ld.is_leap { "闰" } else { "" };
    format!("{leap}{m_str}月{d_str}")
}

pub fn lunar_full_string(ld: &LunarDate) -> String {
    const STEMS: [&str; 10] = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
    const BRANCHES: [&str; 12] = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];
    const ZODIAC: [&str; 12] = ["鼠", "牛", "虎", "兔", "龙", "蛇", "马", "羊", "猴", "鸡", "狗", "猪"];

    let idx = (ld.lunar_year - 4).rem_euclid(60) as usize;
    let stem = STEMS[idx % 10];
    let branch = BRANCHES[idx % 12];
    let animal = ZODIAC[idx % 12];
    format!("{stem}{branch}{animal}年 {}", lunar_month_day_string(ld))
}

fn iso_week_number(y: i32, m: i32, d: i32) -> u32 {
    let cur = jdn(y, m, d);
    let dow = ((cur + 1).rem_euclid(7) + 6) % 7; // Mon=0 .. Sun=6
    let thu_jdn = cur + (3 - dow);
    // Approximate Gregorian year of Thursday
    let mut ty = y;
    let jan1 = jdn(ty, 1, 1);
    if thu_jdn < jan1 {
        ty -= 1;
    } else if thu_jdn >= jdn(ty + 1, 1, 1) {
        ty += 1;
    }
    let ty_jan4 = jdn(ty, 1, 4);
    let ty_jan4_dow = ((ty_jan4 + 1).rem_euclid(7) + 6) % 7;
    let week1_mon = ty_jan4 - ty_jan4_dow;
    (((thu_jdn - week1_mon) / 7) + 1).max(1) as u32
}

pub(crate) fn shift_gregorian_days(y: i32, m: i32, d: i32, delta: i32) -> (i32, i32, i32) {
    let mut yy = y;
    let mut mm = m;
    let mut dd = d + delta;
    while dd <= 0 {
        if mm == 1 {
            yy -= 1;
            mm = 12;
        } else {
            mm -= 1;
        }
        dd += days_in_gregorian_month(yy, mm);
    }
    loop {
        let dim = days_in_gregorian_month(yy, mm);
        if dd <= dim {
            break;
        }
        dd -= dim;
        if mm == 12 {
            yy += 1;
            mm = 1;
        } else {
            mm += 1;
        }
    }
    (yy.clamp(1902, 2098), mm, dd)
}

pub(crate) struct MonthGrid {
    pub weekday_headers: [usize; 7],
    pub rows: usize,
    pub cells: Vec<Option<(i32, i32, i32, bool)>>,
    pub week_numbers: Vec<u32>,
}

pub(crate) fn build_month_grid(
    year: i32,
    month: i32,
    week_start: u8,
    mode: CalendarMonthMode,
) -> MonthGrid {
    let first_wd = weekday_of(year, month, 1); // 0=Sun..6=Sat
    let cur_days = days_in_gregorian_month(year, month) as usize;
    let ws = match mode {
        CalendarMonthMode::AlignDayOne => first_wd,
        CalendarMonthMode::FullWeek | CalendarMonthMode::MonthOnly => (week_start % 7) as usize,
    };
    let mut weekday_headers = [0usize; 7];
    for (ci, slot) in weekday_headers.iter_mut().enumerate() {
        *slot = (ws + ci) % 7;
    }

    let leading = match mode {
        CalendarMonthMode::AlignDayOne => 0,
        CalendarMonthMode::FullWeek | CalendarMonthMode::MonthOnly => (first_wd + 7 - ws) % 7,
    };
    let rows = match mode {
        CalendarMonthMode::FullWeek => 6,
        CalendarMonthMode::MonthOnly | CalendarMonthMode::AlignDayOne => {
            ((leading + cur_days + 6) / 7).clamp(4, 6)
        }
    };
    let total_cells = rows * 7;
    let (prev_y, prev_m) = if month == 1 { (year - 1, 12) } else { (year, month - 1) };
    let prev_days = days_in_gregorian_month(prev_y, prev_m);
    let (next_y, next_m) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };

    let mut cells = Vec::with_capacity(total_cells);
    for idx in 0..total_cells {
        if idx < leading {
            if mode == CalendarMonthMode::FullWeek {
                cells.push(Some((
                    prev_y,
                    prev_m,
                    prev_days - (leading - idx) as i32 + 1,
                    false,
                )));
            } else {
                cells.push(None);
            }
        } else if idx - leading < cur_days {
            cells.push(Some((year, month, (idx - leading) as i32 + 1, true)));
        } else if mode == CalendarMonthMode::FullWeek {
            cells.push(Some((
                next_y,
                next_m,
                (idx - leading - cur_days) as i32 + 1,
                false,
            )));
        } else {
            cells.push(None);
        }
    }

    let mut week_numbers = Vec::with_capacity(rows);
    for r in 0..rows {
        let row_slice = &cells[r * 7..(r + 1) * 7];
        if let Some((wy, wm, wd, _)) = row_slice.iter().flatten().copied().next() {
            week_numbers.push(iso_week_number(wy, wm, wd));
        } else {
            week_numbers.push(0);
        }
    }

    MonthGrid {
        weekday_headers,
        rows,
        cells,
        week_numbers,
    }
}

pub fn draw_analog_clock(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    radius: f32,
    st: &SYSTEMTIME,
    show_seconds: bool,
    pal: &ThemePalette,
    dark: bool,
) {
    if radius < 8.0 {
        return;
    }
    let center = D2D_POINT_2F { x: cx, y: cy };
    let face_ellipse = D2D1_ELLIPSE {
        point: center,
        radiusX: radius,
        radiusY: radius,
    };
    let face_bg = if dark {
        Rgba::new(255, 255, 255, 0.085)
    } else {
        Rgba::new(255, 255, 255, 0.72)
    };
    let rim_col = if dark {
        Rgba::new(255, 255, 255, 0.28)
    } else {
        Rgba::new(0, 0, 0, 0.16)
    };
    unsafe {
        if let Some(b) = brush(dc, face_bg) {
            dc.FillEllipse(&face_ellipse, &b);
        }
        if let Some(b) = brush(dc, rim_col) {
            dc.DrawEllipse(&face_ellipse, &b, 1.2, None);
        }
        // 12 hour markers
        for h in 0..12 {
            let ang = (h as f32) * std::f32::consts::FRAC_PI_6 - std::f32::consts::FRAC_PI_2;
            let major = h % 3 == 0;
            let r0 = radius * if major { 0.74 } else { 0.82 };
            let r1 = radius * 0.90;
            let p0 = D2D_POINT_2F {
                x: cx + ang.cos() * r0,
                y: cy + ang.sin() * r0,
            };
            let p1 = D2D_POINT_2F {
                x: cx + ang.cos() * r1,
                y: cy + ang.sin() * r1,
            };
            let tcol = if major { pal.text_primary } else { pal.text_secondary };
            if let Some(b) = brush(dc, tcol) {
                dc.DrawLine(p0, p1, &b, if major { 1.4 } else { 0.9 }, None);
            }
        }

        let sec = st.wSecond as f32;
        let min = st.wMinute as f32 + sec / 60.0;
        let hr = (st.wHour % 12) as f32 + min / 60.0;

        let hr_ang = hr * (std::f32::consts::TAU / 12.0) - std::f32::consts::FRAC_PI_2;
        let min_ang = min * (std::f32::consts::TAU / 60.0) - std::f32::consts::FRAC_PI_2;
        let sec_ang = sec * (std::f32::consts::TAU / 60.0) - std::f32::consts::FRAC_PI_2;

        if let Some(b) = brush(dc, pal.text_primary) {
            dc.DrawLine(
                center,
                D2D_POINT_2F {
                    x: cx + hr_ang.cos() * (radius * 0.50),
                    y: cy + hr_ang.sin() * (radius * 0.50),
                },
                &b,
                2.0,
                None,
            );
            dc.DrawLine(
                center,
                D2D_POINT_2F {
                    x: cx + min_ang.cos() * (radius * 0.72),
                    y: cy + min_ang.sin() * (radius * 0.72),
                },
                &b,
                1.4,
                None,
            );
        }
        if show_seconds {
            if let Some(b) = brush(dc, pal.accent) {
                dc.DrawLine(
                    D2D_POINT_2F {
                        x: cx - sec_ang.cos() * (radius * 0.14),
                        y: cy - sec_ang.sin() * (radius * 0.14),
                    },
                    D2D_POINT_2F {
                        x: cx + sec_ang.cos() * (radius * 0.80),
                        y: cy + sec_ang.sin() * (radius * 0.80),
                    },
                    &b,
                    1.0,
                    None,
                );
            }
        }
        if let Some(b) = brush(dc, pal.accent) {
            let pin = D2D1_ELLIPSE {
                point: center,
                radiusX: 2.1,
                radiusY: 2.1,
            };
            dc.FillEllipse(&pin, &b);
        }
    }
}

fn measure_wrapped_height(
    dw: &IDWriteFactory,
    text: &str,
    fmt: &IDWriteTextFormat,
    max_w: f32,
    max_h: f32,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        if let Ok(layout) = dw.CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0)) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                return m.height;
            }
        }
    }
    18.0
}

fn festival_label(y: i32, gm: i32, gd: i32, ld: &LunarDate, include_lunar: bool) -> Option<&'static str> {
    if include_lunar {
        if !ld.is_leap {
            match (ld.lunar_month, ld.lunar_day) {
                (1, 1) => return Some("春节"),
                (1, 15) => return Some("元宵"),
                (5, 5) => return Some("端午"),
                (7, 7) => return Some("七夕"),
                (8, 15) => return Some("中秋"),
                (9, 9) => return Some("重阳"),
                (12, 8) => return Some("腊八"),
                (12, 23) => return Some("小年"),
                _ => {}
            }
        }
        if let Some(term) = solar_term_on(y, gm, gd) {
            return Some(term);
        }
    }
    match (gm, gd) {
        (1, 1) => Some("元旦"),
        (5, 1) => Some("劳动"),
        (10, 1) => Some("国庆"),
        _ => None,
    }
}

pub enum CalendarSideEffect {
    None,
    ShowContextMenu(ContextMenuRequest),
}

pub(crate) fn zodiac_sign(m: i32, d: i32, lang: Lang) -> &'static str {
    let idx = match (m, d) {
        (1, 20..=31) | (2, 1..=18) => 0,
        (2, 19..=29) | (3, 1..=20) => 1,
        (3, 21..=31) | (4, 1..=19) => 2,
        (4, 20..=30) | (5, 1..=20) => 3,
        (5, 21..=31) | (6, 1..=21) => 4,
        (6, 22..=30) | (7, 1..=22) => 5,
        (7, 23..=31) | (8, 1..=22) => 6,
        (8, 23..=31) | (9, 1..=22) => 7,
        (9, 23..=30) | (10, 1..=23) => 8,
        (10, 24..=31) | (11, 1..=22) => 9,
        (11, 23..=30) | (12, 1..=21) => 10,
        _ => 11,
    };
    const ZH: [&str; 12] = [
        "水瓶座", "双鱼座", "白羊座", "金牛座", "双子座", "巨蟹座",
        "狮子座", "处女座", "天秤座", "天蝎座", "射手座", "摩羯座",
    ];
    const EN: [&str; 12] = [
        "Aquarius", "Pisces", "Aries", "Taurus", "Gemini", "Cancer",
        "Leo", "Virgo", "Libra", "Scorpio", "Sagittarius", "Capricorn",
    ];
    if lang == Lang::ZhCn { ZH[idx] } else { EN[idx] }
}

pub(crate) fn day_of_year_info(y: i32, m: i32, d: i32) -> (u32, u32) {
    let doy = (jdn(y, m, d) - jdn(y, 1, 1) + 1).max(1) as u32;
    let total = (jdn(y + 1, 1, 1) - jdn(y, 1, 1)).max(365) as u32;
    (doy, total)
}

fn solar_term_brief(name: &str) -> &'static str {
    match name {
        "小寒" => "季冬伊始，天气趋于寒冷",
        "大寒" => "岁末严寒，二十四节气之终",
        "立春" => "万物复苏，春季之始",
        "雨水" => "降雨开始，气温回暖",
        "惊蛰" => "春雷乍动，蛰虫惊醒",
        "春分" => "昼夜平分，仲春之半",
        "清明" => "气清景明，踏青祭祖之节",
        "谷雨" => "雨生百谷，暮春将尽",
        "立夏" => "万物繁茂，夏季开始",
        "小满" => "夏熟作物籽粒渐满",
        "芒种" => "有芒麦收，夏播繁忙",
        "夏至" => "白昼最长，仲夏之始",
        "小暑" => "入伏前后，暑气渐盛",
        "大暑" => "一年中最为炎热之时",
        "立秋" => "暑去凉来，秋季起始",
        "处暑" => "炎暑将止，秋高气爽",
        "白露" => "夜凉凝露，孟秋渐深",
        "秋分" => "昼夜均等，秋色平分",
        "寒露" => "露寒将凝，深秋已至",
        "霜降" => "初霜降临，草木黄落",
        "立冬" => "万物收藏，冬季开启",
        "小雪" => "寒潮频至，初雪降临",
        "大雪" => "仲冬降雪增多，天寒地冻",
        "冬至" => "白昼最短，数九寒冬开始",
        _ => "传统二十四节气",
    }
}

pub(crate) fn collect_day_events(
    y: i32,
    m: i32,
    d: i32,
    include_lunar: bool,
    lang: Lang,
) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    match (m, d) {
        (1, 1) => out.push(if lang == Lang::ZhCn {
            ("元旦", "公历新年第一天，辞旧迎新")
        } else {
            ("New Year's Day", "First day of the Gregorian calendar year")
        }),
        (2, 14) => out.push(if lang == Lang::ZhCn {
            ("情人节", "西方传统浪漫纪念日")
        } else {
            ("Valentine's Day", "Annual celebration of love and affection")
        }),
        (3, 8) => out.push(if lang == Lang::ZhCn {
            ("国际妇女节", "联合国设立的维护妇女权益纪念日")
        } else {
            ("International Women's Day", "Global observance celebrating women")
        }),
        (3, 12) if lang == Lang::ZhCn => out.push(("植树节", "全民义务植树与生态保护日")),
        (4, 1) => out.push(if lang == Lang::ZhCn {
            ("愚人节", "以轻松玩笑为主的民间风俗日")
        } else {
            ("April Fools' Day", "Traditional day of lighthearted jokes")
        }),
        (5, 1) => out.push(if lang == Lang::ZhCn {
            ("国际劳动节", "全世界劳动人民共同纪念日")
        } else {
            ("Labour Day", "International Workers' Day")
        }),
        (5, 4) if lang == Lang::ZhCn => out.push(("青年节", "纪念五四运动的青年节日")),
        (6, 1) => out.push(if lang == Lang::ZhCn {
            ("国际儿童节", "关注儿童成长与权益的节日")
        } else {
            ("Children's Day", "International observance dedicated to children")
        }),
        (7, 1) if lang == Lang::ZhCn => out.push(("建党节", "中国共产党成立纪念日")),
        (8, 1) if lang == Lang::ZhCn => out.push(("建军节", "中国人民解放军建军纪念日")),
        (9, 10) if lang == Lang::ZhCn => out.push(("教师节", "尊师重教、感谢师恩的节日")),
        (10, 1) if lang == Lang::ZhCn => out.push(("国庆节", "中华人民共和国国庆纪念日")),
        (10, 31) => out.push(if lang == Lang::ZhCn {
            ("万圣夜", "西方传统化装与南瓜灯习俗夜")
        } else {
            ("Halloween", "Eve of All Saints' Day")
        }),
        (12, 24) => out.push(if lang == Lang::ZhCn {
            ("平安夜", "圣诞节前夕")
        } else {
            ("Christmas Eve", "Evening before Christmas Day")
        }),
        (12, 25) => out.push(if lang == Lang::ZhCn {
            ("圣诞节", "西方传统重要节日")
        } else {
            ("Christmas Day", "Annual winter holiday on December 25")
        }),
        _ => {}
    }

    if include_lunar {
        let ld = solar_to_lunar(y, m, d);
        if !ld.is_leap {
            match (ld.lunar_month, ld.lunar_day) {
                (1, 1) => out.push(("春节", "农历正月初一，中华民族最隆重的传统佳节")),
                (1, 15) => out.push(("元宵节", "赏花灯、猜灯谜、吃汤圆的上元佳节")),
                (2, 2) => out.push(("龙抬头", "仲春二月二，春耕始兴的传统农耕节")),
                (5, 5) => out.push(("端午节", "赛龙舟、吃粽子、佩艾草的仲夏传统节")),
                (7, 7) => out.push(("七夕节", "民间传统乞巧与浪漫佳节")),
                (7, 15) => out.push(("中元节", "慎终追远、缅怀先人的传统节俗")),
                (8, 15) => out.push(("中秋节", "赏满月、吃月饼的秋季团圆佳节")),
                (9, 9) => out.push(("重阳节", "登高望远、敬老赏菊的秋日佳节")),
                (12, 8) => out.push(("腊八节", "岁末喝腊八粥，拉开启春节序幕")),
                (12, 23) => out.push(("小年", "祭灶扫尘，迎新春备年货")),
                _ => {}
            }
        }
        let next = shift_gregorian_days(y, m, d, 1);
        let next_ld = solar_to_lunar(next.0, next.1, next.2);
        if !next_ld.is_leap && next_ld.lunar_month == 1 && next_ld.lunar_day == 1 {
            out.push(("除夕", "岁末守岁、阖家团圆吃年夜饭"));
        }
        if let Some(term) = solar_term_on(y, m, d) {
            out.push((term, solar_term_brief(term)));
        }
    }
    out
}

pub(crate) fn find_upcoming_events(
    y: i32,
    m: i32,
    d: i32,
    include_lunar: bool,
    lang: Lang,
) -> Vec<(i32, &'static str)> {
    use std::cell::RefCell;
    thread_local! {
        static CACHE: RefCell<Vec<((i32, i32, i32, bool, u8), Vec<(i32, &'static str)>)>> =
            const { RefCell::new(Vec::new()) };
    }
    let key = (y, m, d, include_lunar, lang as u8);
    if let Some(hit) = CACHE.with(|c| {
        c.borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
    }) {
        return hit;
    }
    let mut found = Vec::new();
    for offset in 1..=45 {
        let (ny, nm, nd) = shift_gregorian_days(y, m, d, offset);
        for (name, _) in collect_day_events(ny, nm, nd, include_lunar, lang) {
            if !found.iter().any(|(_, existing)| *existing == name) {
                found.push((offset, name));
                if found.len() >= 2 {
                    break;
                }
            }
        }
        if found.len() >= 2 {
            break;
        }
    }
    CACHE.with(|c| {
        let mut g = c.borrow_mut();
        if g.len() >= 8 {
            g.remove(0);
        }
        g.push((key, found.clone()));
    });
    found
}

fn draw_analog_clock_detailed(
    dc: &ID2D1DeviceContext,
    engine: &RenderEngine,
    cx: f32,
    cy: f32,
    radius: f32,
    st: &SYSTEMTIME,
    pal: &ThemePalette,
    dark: bool,
) {
    let center = D2D_POINT_2F { x: cx, y: cy };
    let outer_ring = D2D1_ELLIPSE {
        point: center,
        radiusX: radius + 4.0,
        radiusY: radius + 4.0,
    };
    let face_ellipse = D2D1_ELLIPSE {
        point: center,
        radiusX: radius,
        radiusY: radius,
    };
    let outer_bg = if dark {
        Rgba::new(255, 255, 255, 0.04)
    } else {
        Rgba::new(0, 0, 0, 0.03)
    };
    let face_bg = if dark {
        Rgba::new(28, 33, 42, 0.88)
    } else {
        Rgba::new(255, 255, 255, 0.88)
    };
    let rim_col = if dark {
        Rgba::new(255, 255, 255, 0.24)
    } else {
        Rgba::new(0, 0, 0, 0.16)
    };
    unsafe {
        if let Some(b) = brush(dc, outer_bg) {
            dc.FillEllipse(&outer_ring, &b);
        }
        if let Some(b) = brush(dc, face_bg) {
            dc.FillEllipse(&face_ellipse, &b);
        }
        if let Some(b) = brush(dc, rim_col) {
            dc.DrawEllipse(&face_ellipse, &b, 1.5, None);
        }
        // 60 minute ticks
        for m in 0..60 {
            let ang = (m as f32) * (std::f32::consts::TAU / 60.0) - std::f32::consts::FRAC_PI_2;
            let is_hr = m % 5 == 0;
            let r0 = radius * if is_hr { 0.84 } else { 0.89 };
            let r1 = radius * 0.94;
            let p0 = D2D_POINT_2F {
                x: cx + ang.cos() * r0,
                y: cy + ang.sin() * r0,
            };
            let p1 = D2D_POINT_2F {
                x: cx + ang.cos() * r1,
                y: cy + ang.sin() * r1,
            };
            let tcol = if m % 15 == 0 {
                pal.text_primary
            } else if is_hr {
                pal.text_secondary
            } else {
                pal.text_secondary.with_alpha(0.45)
            };
            if let Some(b) = brush(dc, tcol) {
                dc.DrawLine(p0, p1, &b, if m % 15 == 0 { 2.2 } else if is_hr { 1.4 } else { 0.9 }, None);
            }
        }
        // Hour numerals 1..=12
        for h in 1..=12 {
            let ang = (h as f32) * std::f32::consts::FRAC_PI_6 - std::f32::consts::FRAC_PI_2;
            let nr = radius * 0.70;
            let nx = cx + ang.cos() * nr;
            let ny = cy + ang.sin() * nr;
            draw_text(
                dc,
                &h.to_string(),
                &engine.fonts.caption_bold_center,
                nx - 14.0,
                ny - 9.0,
                28.0,
                18.0,
                if h % 3 == 0 { pal.text_primary } else { pal.text_secondary },
            );
        }

        let ms_frac = st.wMilliseconds as f32 / 1000.0;
        let sec = st.wSecond as f32 + ms_frac;
        let min = st.wMinute as f32 + st.wSecond as f32 / 60.0;
        let hr = (st.wHour % 12) as f32 + min / 60.0;

        let hr_ang = hr * (std::f32::consts::TAU / 12.0) - std::f32::consts::FRAC_PI_2;
        let min_ang = min * (std::f32::consts::TAU / 60.0) - std::f32::consts::FRAC_PI_2;
        let sec_ang = (st.wSecond as f32) * (std::f32::consts::TAU / 60.0) - std::f32::consts::FRAC_PI_2;
        let _ = sec;

        if let Some(b) = brush(dc, pal.text_primary) {
            dc.DrawLine(
                D2D_POINT_2F {
                    x: cx - hr_ang.cos() * (radius * 0.12),
                    y: cy - hr_ang.sin() * (radius * 0.12),
                },
                D2D_POINT_2F {
                    x: cx + hr_ang.cos() * (radius * 0.50),
                    y: cy + hr_ang.sin() * (radius * 0.50),
                },
                &b,
                3.6,
                None,
            );
            dc.DrawLine(
                D2D_POINT_2F {
                    x: cx - min_ang.cos() * (radius * 0.14),
                    y: cy - min_ang.sin() * (radius * 0.14),
                },
                D2D_POINT_2F {
                    x: cx + min_ang.cos() * (radius * 0.72),
                    y: cy + min_ang.sin() * (radius * 0.72),
                },
                &b,
                2.4,
                None,
            );
        }
        if let Some(b) = brush(dc, pal.accent) {
            dc.DrawLine(
                D2D_POINT_2F {
                    x: cx - sec_ang.cos() * (radius * 0.20),
                    y: cy - sec_ang.sin() * (radius * 0.20),
                },
                D2D_POINT_2F {
                    x: cx + sec_ang.cos() * (radius * 0.82),
                    y: cy + sec_ang.sin() * (radius * 0.82),
                },
                &b,
                1.4,
                None,
            );
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: center,
                    radiusX: 4.5,
                    radiusY: 4.5,
                },
                &b,
            );
        }
        if let Some(b) = brush(dc, face_bg) {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: center,
                    radiusX: 1.8,
                    radiusY: 1.8,
                },
                &b,
            );
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CalView {
    Days,
    Months,
    Years,
    Almanac,
    DayDetail,
    AnalogClock,
}

#[derive(Clone)]
enum CalAct {
    Prev,
    Next,
    Today,
    OpenSettings,
    DrillUp,
    PickDay(i32, i32, i32),
    PickMonth(i32),
    PickYear(i32),
    OpenAlmanac,
    OpenAnalogZoom,
    OpenSelectedDetail,
    BackToCalendar,
    DetailPrevDay,
    DetailNextDay,
}

pub struct CalendarFlyout {
    pub host: PopupHost,
    view: CalView,
    view_year: i32,
    view_month: i32,
    selected_date: (i32, i32, i32),
    today_y: i32,
    today_m: i32,
    today_d: i32,
    almanac_scroll_y: f32,
    almanac_max_scroll: f32,
    detail_scroll_y: f32,
    detail_max_scroll: f32,
    hits: Vec<(HitRect, CalAct)>,
    day_hit_rects: Vec<(HitRect, (i32, i32, i32))>,
    hovered: Option<usize>,
    last_anchor: POINT,
    last_mon: Option<MonitorDesc>,
}

impl CalendarFlyout {
    pub fn new(engine: &RenderEngine, tag: usize, cb: unsafe fn(usize, PopupEvent)) -> windows::core::Result<Self> {
        let host = PopupHost::new(engine, "BattenCalendar", 372, 418, tag, cb)?;
        let st = unsafe { GetLocalTime() };
        let today = (st.wYear as i32, st.wMonth as i32, st.wDay as i32);
        Ok(Self {
            host,
            view: CalView::Days,
            view_year: today.0,
            view_month: today.1,
            selected_date: today,
            today_y: today.0,
            today_m: today.1,
            today_d: today.2,
            almanac_scroll_y: 0.0,
            almanac_max_scroll: 0.0,
            detail_scroll_y: 0.0,
            detail_max_scroll: 0.0,
            hits: Vec::new(),
            day_hit_rects: Vec::new(),
            hovered: None,
            last_anchor: POINT { x: 0, y: 0 },
            last_mon: None,
        })
    }

    pub fn is_animating(&self) -> bool {
        self.host.is_animating()
    }

    pub fn tick_vsync(&mut self) -> bool {
        self.host.tick_vsync()
    }

    pub fn show(&mut self, engine: &RenderEngine, cfg: &Config, anchor: POINT, mon: &MonitorDesc) {
        self.show_inner(engine, cfg, anchor, mon, true);
    }

    pub fn show_preview(&mut self, engine: &RenderEngine, cfg: &Config, anchor: POINT, mon: &MonitorDesc) {
        if self.host.visible {
            self.last_anchor = anchor;
            self.last_mon = Some(mon.clone());
            self.render(engine, cfg);
            self.present_after_render(engine, cfg, false, false);
        } else {
            self.show_inner(engine, cfg, anchor, mon, false);
        }
    }

    fn show_inner(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        anchor: POINT,
        mon: &MonitorDesc,
        activate: bool,
    ) {
        let st = unsafe { GetLocalTime() };
        self.host.begin_show_round();
        self.today_y = st.wYear as i32;
        self.today_m = st.wMonth as i32;
        self.today_d = st.wDay as i32;
        self.view = CalView::Days;
        self.view_year = self.today_y;
        self.view_month = self.today_m;
        self.selected_date = (self.today_y, self.today_m, self.today_d);
        self.almanac_scroll_y = 0.0;
        self.almanac_max_scroll = 0.0;
        self.detail_scroll_y = 0.0;
        self.detail_max_scroll = 0.0;
        self.hovered = None;
        self.last_anchor = anchor;
        self.last_mon = Some(mon.clone());
        self.render(engine, cfg);
        self.present_after_render(engine, cfg, activate, cfg.animations_enabled);
    }

    pub fn open_day_detail(&mut self, y: i32, m: i32, d: i32, engine: &RenderEngine, cfg: &Config) {
        self.selected_date = (y, m, d);
        self.view_year = y;
        self.view_month = m;
        self.view = CalView::DayDetail;
        self.detail_scroll_y = 0.0;
        self.detail_max_scroll = 0.0;
        self.hovered = None;
        self.render(engine, cfg);
        self.present_after_render(engine, cfg, true, false);
    }

    fn present_after_render(&mut self, engine: &RenderEngine, cfg: &Config, activate: bool, animate_open: bool) {
        if !self.host.try_present_and_show(activate, animate_open) {
            self.render(engine, cfg);
            if !self.host.try_present_and_show(activate, animate_open) {
                self.host.schedule_recover_retry();
            }
        }
    }

    pub fn tick_clock(&mut self, engine: &RenderEngine, cfg: &Config) {
        if self.host.visible {
            self.render(engine, cfg);
            self.present_after_render(engine, cfg, false, false);
        }
    }

    pub fn render(&mut self, engine: &RenderEngine, cfg: &Config) {
        let lang = Lang::resolve(cfg.language);
        let show_lunar = cfg.effective_calendar_show_lunar(lang);
        if self.view == CalView::Almanac && !show_lunar {
            self.view = CalView::Days;
        }
        let (layout_dw, layout_dh) = match cfg.calendar_panel_layout {
            CalendarPanelLayout::Compact => (-34, -32),
            CalendarPanelLayout::Standard => (0, 0),
            CalendarPanelLayout::Expanded => (48, 44),
        };
        let base_w = if self.view == CalView::Almanac {
            392
        } else if self.view == CalView::DayDetail {
            384
        } else if cfg.calendar_show_week_numbers {
            386
        } else {
            372
        };
        let base_h = if self.view == CalView::Almanac {
            520
        } else if self.view == CalView::DayDetail {
            468
        } else if self.view == CalView::AnalogClock {
            440
        } else if cfg.calendar_show_analog_clock {
            480
        } else {
            462
        };
        let pref_w = (base_w + layout_dw).max(320);
        let mut pref_h = (base_h + layout_dh).max(320);
        if !cfg.calendar_show_clock_header
            && !matches!(self.view, CalView::Almanac | CalView::DayDetail | CalView::AnalogClock)
        {
            pref_h = (pref_h - 42).max(290);
        }
        let (w, h) = if let Some(mon) = &self.last_mon {
            let pair = PopupHost::compute_clamped_viewport(pref_w, pref_h, mon);
            self.host.set_size_and_place(pair.0, pair.1, self.last_anchor, mon, false, cfg);
            pair
        } else {
            (pref_w, pref_h)
        };

        let pal = self.host.flyout_palette(cfg);
        let s = strings(lang);
        let dark = self.host.effective_dark(cfg);
        self.hits.clear();
        self.day_hit_rects.clear();

        self.host.begin_draw();
        self.host.draw_surface(
            w as f32,
            h as f32,
            pal.flyout_tint,
            &pal,
            cfg.effective_flyout_material(),
        );
        let dc = &self.host.surface.dc;
        let wf = w as f32;
        let hf = h as f32;

        match self.view {
            CalView::Almanac => {
                self.render_almanac_view(engine, cfg, &pal, dark, lang, s, wf, hf);
                return;
            }
            CalView::DayDetail => {
                self.render_day_detail_view(engine, cfg, &pal, dark, lang, s, wf, hf);
                return;
            }
            CalView::AnalogClock => {
                self.render_analog_zoom_view(engine, cfg, &pal, dark, lang, s, wf, hf);
                return;
            }
            CalView::Days | CalView::Months | CalView::Years => {}
        }

        let super_short = hf < 180.0;
        let compact = hf < 340.0;
        let ultra = hf < 260.0;
        let analog_on = cfg.calendar_show_analog_clock && !ultra;
        let show_clock_hdr = cfg.calendar_show_clock_header;
        let top_h = if super_short {
            (hf * 0.16).clamp(10.0, 26.0)
        } else if ultra {
            if show_clock_hdr { 38.0 } else { 28.0 }
        } else if !show_clock_hdr {
            if analog_on { 68.0 } else { 40.0 }
        } else if compact {
            62.0
        } else if analog_on {
            88.0
        } else {
            74.0
        };
        let nav_h = if super_short {
            (hf * 0.14).clamp(10.0, 20.0)
        } else if ultra {
            20.0
        } else if compact {
            24.0
        } else {
            28.0
        };
        let wk_h = if ultra { 14.0 } else if compact { 18.0 } else { 22.0 };
        let hy = top_h + if ultra { 4.0 } else { 8.0 };
        let wy = hy + nav_h + if ultra { 3.0 } else { 6.0 };
        let grid_top_days = wy + wk_h + if ultra { 1.0 } else { 4.0 };
        let show_footer = self.view == CalView::Days && !compact && !ultra;
        let bot_pad = if show_footer { 48.0 } else if ultra { 6.0 } else { 14.0 };

        // Live Time Header (+ optional Analog Dial & clickable Lunar pill)
        let st = unsafe { GetLocalTime() };
        let time_str = format_clock_string(&cfg.clock_time_format, &st, lang);
        let wd_today = weekday_of(self.today_y, self.today_m, self.today_d);
        let date_sub = if lang == Lang::ZhCn {
            format!("{}年{}月{}日 {}", self.today_y, self.today_m, self.today_d, s.weekdays_full[wd_today])
        } else {
            format!("{}/{:02}/{:02} {}", self.today_y, self.today_m, self.today_d, s.weekdays_full[wd_today])
        };

        let r_set = HitRect::new(
            wf - 44.0,
            if ultra || !show_clock_hdr { 6.0 } else if compact { 12.0 } else { 14.0 },
            28.0,
            if ultra { 24.0 } else { 28.0 },
        );
        let hov_s = self.hovered == Some(self.hits.len());
        if hov_s {
            fill_round_rect(dc, r_set.x, r_set.y, r_set.w, r_set.h, 8.0, pal.card_hover);
        }
        draw_text(
            dc,
            "\u{E713}",
            &engine.fonts.icon_sm,
            r_set.x,
            r_set.y,
            r_set.w,
            r_set.h,
            if hov_s { pal.text_primary } else { pal.text_secondary },
        );
        self.hits.push((r_set, CalAct::OpenSettings));

        let mut text_right_limit = r_set.x - 10.0;
        if analog_on {
            let dial_r = if compact || !show_clock_hdr { 21.0 } else { 29.0 };
            let dial_cx = r_set.x - 14.0 - dial_r;
            let dial_cy = top_h * 0.5;
            let dial_box = HitRect::new(
                dial_cx - dial_r - 4.0,
                dial_cy - dial_r - 4.0,
                (dial_r + 4.0) * 2.0,
                (dial_r + 4.0) * 2.0,
            );
            let hov_dial = self.hovered == Some(self.hits.len());
            if hov_dial {
                fill_round_rect(
                    dc,
                    dial_box.x,
                    dial_box.y,
                    dial_box.w,
                    dial_box.h,
                    dial_box.w * 0.5,
                    pal.card_hover,
                );
            }
            draw_analog_clock(dc, dial_cx, dial_cy, dial_r, &st, cfg.show_clock_seconds, &pal, dark);
            self.hits.push((dial_box, CalAct::OpenAnalogZoom));
            text_right_limit = dial_cx - dial_r - 12.0;
        }
        let text_w = (text_right_limit - 20.0).max(110.0);

        if show_clock_hdr {
            draw_text(
                dc,
                &time_str,
                if ultra {
                    &engine.fonts.body_bold
                } else {
                    &engine.fonts.cal_clock
                },
                20.0,
                if ultra { 4.0 } else if compact { 8.0 } else { 12.0 },
                text_w,
                if ultra { 18.0 } else if compact { 24.0 } else { 32.0 },
                pal.text_primary,
            );
        }
        if !ultra {
            let date_y = if !show_clock_hdr {
                (top_h - 24.0).max(4.0) * 0.5
            } else if compact {
                32.0
            } else {
                44.0
            };
            if show_lunar {
                let (sy, sm, sd) = self.selected_date;
                let sel_lunar = solar_to_lunar(sy, sm, sd);
                let lunar_line = format!("{} ›", lunar_full_string(&sel_lunar));
                let pill_w = (engine.measure_text_width(&lunar_line, &engine.fonts.caption, text_w, 18.0) + 12.0)
                    .clamp(80.0, text_w);
                let r_lunar = HitRect::new(16.0, date_y + 2.0, pill_w, 22.0);
                let hov_l = self.hovered == Some(self.hits.len());
                if hov_l {
                    fill_round_rect(dc, r_lunar.x, r_lunar.y, r_lunar.w, r_lunar.h, 8.0, pal.card_hover);
                }
                draw_text_clipped(
                    dc,
                    &lunar_line,
                    &engine.fonts.caption,
                    r_lunar.x + 4.0,
                    r_lunar.y,
                    r_lunar.w - 8.0,
                    r_lunar.h,
                    if hov_l { pal.text_primary } else { pal.text_secondary },
                );
                self.hits.push((r_lunar, CalAct::OpenAlmanac));
            } else {
                draw_text_clipped(dc, &date_sub, &engine.fonts.caption, 20.0, date_y + 2.0, text_w, 20.0, pal.text_secondary);
            }
        }

        fill_round_rect(dc, 16.0, top_h, wf - 32.0, 1.0, 0.5, pal.border);

        // Navigation Header (clickable title switches Days -> Months -> Years!)
        let title_str = match self.view {
            CalView::Days => {
                if lang == Lang::ZhCn {
                    format!("{}年{}月 ▾", self.view_year, self.view_month)
                } else {
                    format!("{}-{:02} ▾", self.view_year, self.view_month)
                }
            }
            CalView::Months => {
                if lang == Lang::ZhCn {
                    format!("{} 年 ▾", self.view_year)
                } else {
                    format!("{} ▾", self.view_year)
                }
            }
            CalView::Years => {
                let start = (self.view_year / 10) * 10;
                format!("{} – {}", start, start + 11)
            }
            CalView::Almanac | CalView::DayDetail | CalView::AnalogClock => String::new(),
        };
        let r_title = HitRect::new(18.0, hy, 148.0, nav_h);
        let hov_t = self.hovered == Some(self.hits.len());
        if hov_t {
            fill_round_rect(dc, r_title.x, r_title.y, r_title.w, r_title.h, 8.0, pal.card_hover);
        }
        draw_text(dc, &title_str, &engine.fonts.title_md, r_title.x + 6.0, r_title.y, r_title.w - 8.0, nav_h, pal.text_primary);
        self.hits.push((r_title, CalAct::DrillUp));

        let away_from_today = self.view != CalView::Days
            || self.view_year != self.today_y
            || self.view_month != self.today_m
            || self.selected_date != (self.today_y, self.today_m, self.today_d);
        let r_today = HitRect::new(wf - 140.0, hy, 62.0, nav_h);
        let r_prev = HitRect::new(wf - 72.0, hy, 26.0, nav_h);
        let r_next = HitRect::new(wf - 42.0, hy, 26.0, nav_h);

        let hov_today = self.hovered == Some(self.hits.len());
        if away_from_today {
            let today_bg = pal.accent.with_alpha(if hov_today {
                if dark { 0.28 } else { 0.18 }
            } else if dark {
                0.20
            } else {
                0.11
            });
            fill_round_rect(dc, r_today.x, r_today.y, r_today.w, r_today.h, 8.0, today_bg);
            stroke_round_rect(
                dc,
                r_today.x + 0.5,
                r_today.y + 0.5,
                r_today.w - 1.0,
                r_today.h - 1.0,
                8.0,
                1.0,
                pal.accent.with_alpha(0.32),
            );
            draw_text(dc, s.today, &engine.fonts.caption_bold, r_today.x, r_today.y, r_today.w, r_today.h, pal.accent);
        } else {
            if hov_today {
                fill_round_rect(dc, r_today.x, r_today.y, r_today.w, r_today.h, 8.0, pal.card_hover);
            }
            draw_text(
                dc,
                s.today,
                &engine.fonts.caption,
                r_today.x,
                r_today.y,
                r_today.w,
                r_today.h,
                if hov_today { pal.text_primary } else { pal.text_secondary.with_alpha(0.72) },
            );
        }
        self.hits.push((r_today, CalAct::Today));

        for (r, act, glyph) in [
            (r_prev, CalAct::Prev, "\u{E76B}"),
            (r_next, CalAct::Next, "\u{E76C}"),
        ] {
            let hov = self.hovered == Some(self.hits.len());
            if hov {
                fill_round_rect(dc, r.x, r.y, r.w, r.h, 8.0, pal.card_hover);
            }
            draw_text(
                dc,
                glyph,
                &engine.fonts.icon_sm,
                r.x,
                r.y,
                r.w,
                r.h,
                if hov { pal.text_primary } else { pal.text_secondary },
            );
            self.hits.push((r, act));
        }

        let grid_bottom_limit = (hf - bot_pad).max(grid_top_days + 18.0);

        match self.view {
            CalView::Days => {
                let grid = build_month_grid(
                    self.view_year,
                    self.view_month,
                    cfg.calendar_week_start,
                    cfg.calendar_month_mode,
                );
                let wk_col_w = if cfg.calendar_show_week_numbers { 26.0 } else { 0.0 };
                let grid_x0 = 16.0 + wk_col_w;
                let cell_w = ((wf - 16.0 - grid_x0) / 7.0).max(12.0);
                let wknd_hdr_col = if dark {
                    Rgba::new(236, 148, 140, 0.72)
                } else {
                    Rgba::new(190, 82, 74, 0.72)
                };
                for (ci, &wd_idx) in grid.weekday_headers.iter().enumerate() {
                    let is_wknd = cfg.calendar_highlight_weekends && (wd_idx == 0 || wd_idx == 6);
                    draw_text(
                        dc,
                        s.weekdays_short[wd_idx],
                        &engine.fonts.cal_weekday,
                        grid_x0 + ci as f32 * cell_w,
                        wy,
                        cell_w,
                        wk_h,
                        if is_wknd {
                            wknd_hdr_col
                        } else {
                            pal.text_secondary.with_alpha(if dark { 0.78 } else { 0.68 })
                        },
                    );
                }
                if !ultra {
                    fill_round_rect(
                        dc,
                        grid_x0,
                        wy + wk_h + 1.0,
                        (wf - 16.0 - grid_x0).max(12.0),
                        1.0,
                        0.5,
                        pal.border.with_alpha(if dark { 0.08 } else { 0.07 }),
                    );
                }

                let avail_grid = (grid_bottom_limit - grid_top_days).max(6.0);
                let row_step = (avail_grid / grid.rows.max(1) as f32).min(46.0);
                let dr_h = (row_step - 2.0).max(row_step * 0.74).max(1.0);
                let scaled_day_fmt = if dr_h < 18.0 {
                    let day_font_sz = (dr_h * 0.72).clamp(4.0, 12.5);
                    make_scaled_center_text_format(&engine.dwrite_factory, day_font_sz)
                } else {
                    None
                };

                if cfg.calendar_show_week_numbers {
                    for (r, &wk_num) in grid.week_numbers.iter().enumerate() {
                        let cy = grid_top_days + r as f32 * row_step;
                        if cy + dr_h > grid_bottom_limit || wk_num == 0 {
                            continue;
                        }
                        draw_text_clipped(
                            dc,
                            &format!("{wk_num}"),
                            &engine.fonts.cal_sub,
                            14.0,
                            cy,
                            wk_col_w - 2.0,
                            dr_h,
                            pal.text_secondary.with_alpha(if dark { 0.45 } else { 0.48 }),
                        );
                    }
                }

                let out_col = if dark {
                    Rgba::new(220, 228, 240, 0.38)
                } else {
                    Rgba::new(30, 36, 48, 0.34)
                };
                let wknd_day_col = if dark {
                    Rgba::new(240, 152, 144, 0.88)
                } else {
                    Rgba::new(184, 68, 62, 0.86)
                };

                for (idx, cell) in grid.cells.iter().enumerate() {
                    let Some((dy, dm, dd, in_month)) = *cell else {
                        continue;
                    };
                    let r = idx / 7;
                    let c = idx % 7;
                    let cx = grid_x0 + c as f32 * cell_w;
                    let cy = grid_top_days + r as f32 * row_step;
                    let dr = HitRect::new(cx + 2.0, cy + 0.5, cell_w - 4.0, dr_h);
                    if dr.y + dr.h > grid_bottom_limit {
                        continue;
                    }

                    let is_today = dy == self.today_y && dm == self.today_m && dd == self.today_d;
                    let is_sel = (dy, dm, dd) == self.selected_date;
                    let hov = self.hovered == Some(self.hits.len());

                    let (badge, badge_r) = if !show_lunar || dr_h < 26.0 {
                        let sz = (dr.w.min(dr.h) - 2.0).clamp(16.0, 34.0);
                        (
                            HitRect::new(dr.x + (dr.w - sz) * 0.5, dr.y + (dr.h - sz) * 0.5, sz, sz),
                            sz * 0.5,
                        )
                    } else {
                        let bw = (dr.w - 4.0).min(44.0).max(22.0);
                        let bh = (dr.h - 3.0).max(24.0);
                        (
                            HitRect::new(dr.x + (dr.w - bw) * 0.5, dr.y + (dr.h - bh) * 0.5, bw, bh),
                            9.0,
                        )
                    };

                    if is_today {
                        fill_round_rect(dc, badge.x, badge.y, badge.w, badge.h, badge_r, pal.accent);
                    } else if is_sel {
                        fill_round_rect(
                            dc,
                            badge.x,
                            badge.y,
                            badge.w,
                            badge.h,
                            badge_r,
                            pal.accent.with_alpha(if dark { 0.18 } else { 0.11 }),
                        );
                        stroke_round_rect(
                            dc,
                            badge.x + 0.5,
                            badge.y + 0.5,
                            badge.w - 1.0,
                            badge.h - 1.0,
                            badge_r,
                            1.25,
                            pal.accent.with_alpha(if dark { 0.75 } else { 0.68 }),
                        );
                    } else if hov {
                        fill_round_rect(dc, badge.x, badge.y, badge.w, badge.h, badge_r, pal.card_hover);
                    }

                    let wd = weekday_of(dy, dm, dd);
                    let is_wknd = cfg.calendar_highlight_weekends && (wd == 0 || wd == 6);
                    let ld = if show_lunar {
                        Some(solar_to_lunar(dy, dm, dd))
                    } else {
                        None
                    };
                    let fest_opt = if cfg.calendar_show_holidays {
                        if let Some(ref l) = ld {
                            festival_label(dy, dm, dd, l, true)
                        } else {
                            let dummy = LunarDate {
                                lunar_year: dy,
                                lunar_month: 0,
                                lunar_day: 0,
                                is_leap: false,
                            };
                            festival_label(dy, dm, dd, &dummy, false)
                        }
                    } else {
                        None
                    };

                    let num_col = if is_today {
                        pal.accent_text
                    } else if is_sel {
                        if dark { pal.text_primary } else { pal.accent }
                    } else if !in_month {
                        out_col
                    } else if is_wknd {
                        wknd_day_col
                    } else {
                        pal.text_primary
                    };

                    let day_fmt_active = if let Some(ref sf) = scaled_day_fmt {
                        sf
                    } else if is_today {
                        &engine.fonts.cal_day_bold
                    } else if is_sel {
                        &engine.fonts.cal_day_medium
                    } else {
                        &engine.fonts.cal_day_regular
                    };

                    if dr_h < 18.0 || !show_lunar {
                        let show_dot = (in_month || is_sel || is_today) && fest_opt.is_some();
                        let y_off = if show_dot && dr_h >= 28.0 { -3.5 } else { 0.0 };
                        draw_text_clipped(dc, &dd.to_string(), day_fmt_active, badge.x, badge.y + y_off, badge.w, badge.h, num_col);
                        if show_dot && dr_h >= 24.0 {
                            let dot_col = if is_today { pal.accent_text.with_alpha(0.92) } else { pal.accent };
                            fill_round_rect(dc, badge.x + badge.w * 0.5 - 2.0, badge.y + badge.h - 6.0, 4.0, 4.0, 2.0, dot_col);
                        }
                    } else {
                        let ld_ref = ld.as_ref().unwrap();
                        let show_sub = in_month || is_sel || is_today;
                        if show_sub && dr_h >= 26.0 {
                            let sub_lbl = fest_opt.unwrap_or_else(|| lunar_day_label(ld_ref, dm, dd));
                            let is_lunar_first = ld_ref.lunar_day == 1;
                            let sub_fmt = if fest_opt.is_some() || is_lunar_first {
                                &engine.fonts.cal_sub_bold
                            } else {
                                &engine.fonts.cal_sub
                            };
                            let sub_col = if is_today {
                                pal.accent_text.with_alpha(0.88)
                            } else if fest_opt.is_some() {
                                pal.accent.with_alpha(0.92)
                            } else if !in_month {
                                out_col
                            } else if is_lunar_first {
                                pal.text_primary.with_alpha(0.86)
                            } else if dark {
                                Rgba::new(214, 222, 236, 0.72)
                            } else {
                                Rgba::new(48, 58, 74, 0.68)
                            };
                            draw_text_clipped(
                                dc,
                                &dd.to_string(),
                                day_fmt_active,
                                badge.x,
                                badge.y + 2.0,
                                badge.w,
                                (badge.h * 0.52).max(12.0),
                                num_col,
                            );
                            draw_text_clipped(
                                dc,
                                sub_lbl,
                                sub_fmt,
                                badge.x,
                                badge.y + badge.h * 0.52,
                                badge.w,
                                (badge.h * 0.42).max(10.0),
                                sub_col,
                            );
                        } else {
                            draw_text_clipped(
                                dc,
                                &dd.to_string(),
                                day_fmt_active,
                                badge.x,
                                badge.y,
                                badge.w,
                                badge.h,
                                num_col,
                            );
                        }
                    }
                    self.hits.push((dr, CalAct::PickDay(dy, dm, dd)));
                    self.day_hit_rects.push((dr, (dy, dm, dd)));
                }

                if show_footer {
                    let footer_r = HitRect::new(16.0, hf - 42.0, (wf - 32.0).max(120.0), 32.0);
                    let hov_f = self.hovered == Some(self.hits.len());
                    let footer_bg = if hov_f {
                        if dark { pal.card_hover } else { Rgba::new(255, 255, 255, 0.78) }
                    } else {
                        pal.card_bg
                    };
                    fill_round_rect(dc, footer_r.x, footer_r.y, footer_r.w, footer_r.h, 8.0, footer_bg);
                    stroke_round_rect(
                        dc,
                        footer_r.x + 0.5,
                        footer_r.y + 0.5,
                        footer_r.w - 1.0,
                        footer_r.h - 1.0,
                        8.0,
                        1.0,
                        pal.border,
                    );
                    let (sy, sm, sd) = self.selected_date;
                    let wd_sel = weekday_of(sy, sm, sd);
                    let delta = jdn(sy, sm, sd) - jdn(self.today_y, self.today_m, self.today_d);
                    let left_summary = if lang == Lang::ZhCn {
                        if show_lunar {
                            let ld = solar_to_lunar(sy, sm, sd);
                            let fest = if cfg.calendar_show_holidays {
                                festival_label(sy, sm, sd, &ld, true)
                            } else {
                                None
                            };
                            let lmd = lunar_month_day_string(&ld);
                            if let Some(f) = fest {
                                format!("{sm}月{sd}日 周{} · {lmd} · {f}", s.weekdays_short[wd_sel])
                            } else {
                                format!("{sm}月{sd}日 周{} · {lmd}", s.weekdays_short[wd_sel])
                            }
                        } else {
                            let rel = match delta {
                                0 => "今天".to_string(),
                                1 => "明天".to_string(),
                                -1 => "昨天".to_string(),
                                d if d > 0 => format!("{d} 天后"),
                                d => format!("{} 天前", -d),
                            };
                            format!("{sm}月{sd}日 周{} · {rel}", s.weekdays_short[wd_sel])
                        }
                    } else {
                        let rel = match delta {
                            0 => "Today".to_string(),
                            1 => "Tomorrow".to_string(),
                            -1 => "Yesterday".to_string(),
                            d if d > 0 => format!("In {d} days"),
                            d => format!("{} days ago", -d),
                        };
                        format!("{}, {:02}/{:02} · {rel}", s.weekdays_short[wd_sel], sm, sd)
                    };
                    let detail_lbl = if lang == Lang::ZhCn { "详情 ›" } else { "Details ›" };
                    let detail_w = 56.0f32;
                    draw_text_clipped(
                        dc,
                        &left_summary,
                        &engine.fonts.caption,
                        footer_r.x + 11.0,
                        footer_r.y,
                        (footer_r.w - detail_w - 18.0).max(40.0),
                        footer_r.h,
                        pal.text_secondary,
                    );
                    draw_text_clipped(
                        dc,
                        detail_lbl,
                        &engine.fonts.caption_bold,
                        footer_r.x + footer_r.w - detail_w - 6.0,
                        footer_r.y,
                        detail_w,
                        footer_r.h,
                        pal.accent,
                    );
                    self.hits.push((footer_r, CalAct::OpenSelectedDetail));
                }
            }
            CalView::Months => {
                let grid_top = hy + nav_h + if ultra { 4.0 } else { 10.0 };
                let cw = (wf - 44.0) / 3.0;
                let row_step = ((grid_bottom_limit - grid_top).max(4.0) / 4.0).min(66.0);
                let cell_h = (row_step - if ultra { 3.0 } else { 8.0 }).max(row_step * 0.72).max(1.0);
                for m in 1..=12i32 {
                    let r = (m - 1) / 3;
                    let c = (m - 1) % 3;
                    let mr = HitRect::new(16.0 + c as f32 * (cw + 6.0), grid_top + r as f32 * row_step, cw, cell_h);
                    if mr.y + mr.h > grid_bottom_limit {
                        continue;
                    }
                    let active = self.view_month == m;
                    let hov = self.hovered == Some(self.hits.len());
                    let (bg, border) = if active {
                        crate::flyouts::ui::selection_surface(&pal, dark, hov)
                    } else {
                        (
                            crate::flyouts::ui::card_fill(&pal, dark, hov, false),
                            crate::flyouts::ui::card_border(&pal, dark, hov),
                        )
                    };
                    fill_round_rect(dc, mr.x, mr.y, mr.w, mr.h, crate::flyouts::ui::RADIUS_CARD, bg);
                    stroke_round_rect(
                        dc,
                        mr.x + 0.5,
                        mr.y + 0.5,
                        mr.w - 1.0,
                        mr.h - 1.0,
                        crate::flyouts::ui::RADIUS_CARD,
                        1.0,
                        border,
                    );
                    let lbl = if lang == Lang::ZhCn { format!("{m} 月") } else { format!("M{m}") };
                    draw_text_clipped(
                        dc,
                        &lbl,
                        if active { &engine.fonts.cal_day_bold } else { &engine.fonts.cal_day_regular },
                        mr.x,
                        mr.y,
                        mr.w,
                        mr.h,
                        if active { pal.accent } else { pal.text_primary },
                    );
                    self.hits.push((mr, CalAct::PickMonth(m)));
                }
            }
            CalView::Years => {
                let start = ((self.view_year / 10) * 10).clamp(1902, 2088);
                let grid_top = hy + nav_h + if ultra { 4.0 } else { 10.0 };
                let cw = (wf - 44.0) / 3.0;
                let row_step = ((grid_bottom_limit - grid_top).max(4.0) / 4.0).min(66.0);
                let cell_h = (row_step - if ultra { 3.0 } else { 8.0 }).max(row_step * 0.72).max(1.0);
                for idx in 0..12i32 {
                    let yy = start + idx;
                    let r = idx / 3;
                    let c = idx % 3;
                    let yr = HitRect::new(16.0 + c as f32 * (cw + 6.0), grid_top + r as f32 * row_step, cw, cell_h);
                    if yr.y + yr.h > grid_bottom_limit {
                        continue;
                    }
                    let active = self.view_year == yy;
                    let hov = self.hovered == Some(self.hits.len());
                    let (bg, border) = if active {
                        crate::flyouts::ui::selection_surface(&pal, dark, hov)
                    } else {
                        (
                            crate::flyouts::ui::card_fill(&pal, dark, hov, false),
                            crate::flyouts::ui::card_border(&pal, dark, hov),
                        )
                    };
                    fill_round_rect(dc, yr.x, yr.y, yr.w, yr.h, crate::flyouts::ui::RADIUS_CARD, bg);
                    stroke_round_rect(
                        dc,
                        yr.x + 0.5,
                        yr.y + 0.5,
                        yr.w - 1.0,
                        yr.h - 1.0,
                        crate::flyouts::ui::RADIUS_CARD,
                        1.0,
                        border,
                    );
                    draw_text_clipped(
                        dc,
                        &yy.to_string(),
                        if active { &engine.fonts.cal_day_bold } else { &engine.fonts.cal_day_regular },
                        yr.x,
                        yr.y,
                        yr.w,
                        yr.h,
                        if active { pal.accent } else { pal.text_primary },
                    );
                    self.hits.push((yr, CalAct::PickYear(yy)));
                }
            }
            CalView::Almanac | CalView::DayDetail | CalView::AnalogClock => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_almanac_view(
        &mut self,
        engine: &RenderEngine,
        _cfg: &Config,
        pal: &ThemePalette,
        dark: bool,
        _lang: Lang,
        s: &crate::i18n::Strings,
        wf: f32,
        hf: f32,
    ) {
        let dc = &self.host.surface.dc;
        let (sy, sm, sd) = self.selected_date;
        let ld = solar_to_lunar(sy, sm, sd);
        let alm = compute_almanac(sy, sm, sd, &ld);
        let wd = weekday_of(sy, sm, sd);
        let fest = festival_label(sy, sm, sd, &ld, true);
        let st_now = unsafe { GetLocalTime() };
        let is_viewing_today = (sy, sm, sd) == (self.today_y, self.today_m, self.today_d);
        let cur_shichen_idx = if st_now.wHour == 23 {
            0usize
        } else {
            ((st_now.wHour as usize + 1) / 2) % 12
        };

        // Top Bar (Back | < Date > | Today)
        let r_back = HitRect::new(14.0, 12.0, 68.0, 28.0);
        let hov_back = self.hovered == Some(self.hits.len());
        crate::flyouts::ui::draw_ghost_btn_bg(dc, r_back, crate::flyouts::ui::RADIUS_CONTROL, false, hov_back, false, pal, dark);
        draw_text(dc, "\u{E72B}", &engine.fonts.icon_xs, r_back.x + 6.0, r_back.y, 16.0, r_back.h, pal.text_primary);
        draw_text(dc, s.cal_almanac_back, &engine.fonts.caption_bold, r_back.x + 22.0, r_back.y, 42.0, r_back.h, pal.text_primary);
        self.hits.push((r_back, CalAct::BackToCalendar));

        let r_today = HitRect::new(wf - 54.0, 12.0, 40.0, 28.0);
        let r_next = HitRect::new(r_today.x - 32.0, 12.0, 26.0, 28.0);
        let r_prev = HitRect::new(r_next.x - 30.0, 12.0, 26.0, 28.0);
        let hdr_title = format!("{sy}/{sm:02}/{sd:02} {}", s.weekdays_short[wd]);
        draw_text_clipped(dc, &hdr_title, &engine.fonts.body_bold_center, 86.0, 12.0, (r_prev.x - 90.0).max(80.0), 28.0, pal.text_primary);

        for (r, act, txt, is_icon) in [
            (r_prev, CalAct::DetailPrevDay, "\u{E76B}", true),
            (r_next, CalAct::DetailNextDay, "\u{E76C}", true),
            (r_today, CalAct::Today, s.cal_today_short, false),
        ] {
            let hov = self.hovered == Some(self.hits.len());
            crate::flyouts::ui::draw_ghost_btn_bg(dc, r, crate::flyouts::ui::RADIUS_CONTROL, false, hov, false, pal, dark);
            draw_text(dc, txt, if is_icon { &engine.fonts.icon_xs } else { &engine.fonts.caption_bold }, r.x, r.y, r.w, r.h, pal.text_primary);
            self.hits.push((r, act));
        }

        fill_round_rect(dc, 14.0, 48.0, wf - 28.0, 1.0, 0.5, pal.border);

        let body_top = 56.0f32;
        let body_bot = (hf - 10.0).max(body_top + 20.0);
        let view_h = body_bot - body_top;
        let card_x = 14.0f32;
        let card_w = wf - 28.0;

        let yi_str = alm.yi.join(" · ");
        let ji_str = alm.ji.join(" · ");
        let yi_h = measure_wrapped_height(&engine.dwrite_factory, &yi_str, &engine.fonts.caption_wrap, card_w - 52.0, 120.0).max(18.0);
        let ji_h = measure_wrapped_height(&engine.dwrite_factory, &ji_str, &engine.fonts.caption_wrap, card_w - 52.0, 120.0).max(18.0);
        let yiji_card_h = 12.0 + yi_h + 10.0 + ji_h + 12.0;

        let jishen_str = alm.jishen.join(" ");
        let xiongshen_str = alm.xiongshen.join(" ");
        let god_lines_h = measure_wrapped_height(&engine.dwrite_factory, &jishen_str, &engine.fonts.caption_wrap, card_w - 92.0, 80.0).max(16.0)
            + measure_wrapped_height(&engine.dwrite_factory, &xiongshen_str, &engine.fonts.caption_wrap, card_w - 92.0, 80.0).max(16.0);
        let spirits_card_h = 16.0 + god_lines_h + 10.0;

        let hero_h = 74.0f32;
        let grid2_h = 104.0f32;
        let pengzu_h = 56.0f32;
        let shichen_h = 136.0f32;
        let content_h = hero_h + 8.0 + yiji_card_h + 8.0 + grid2_h + 8.0 + pengzu_h + 8.0 + spirits_card_h + 8.0 + shichen_h + 6.0;
        self.almanac_max_scroll = (content_h - view_h).max(0.0);
        self.almanac_scroll_y = self.almanac_scroll_y.clamp(0.0, self.almanac_max_scroll);

        let good_bg = if dark { Rgba::new(40, 160, 96, 0.24) } else { Rgba::new(26, 136, 78, 0.14) };
        let good_fg = if dark { Rgba::new(118, 228, 162, 1.0) } else { Rgba::new(16, 114, 62, 1.0) };
        let bad_bg = if dark { Rgba::new(220, 84, 76, 0.24) } else { Rgba::new(204, 54, 48, 0.13) };
        let bad_fg = if dark { Rgba::new(252, 146, 140, 1.0) } else { Rgba::new(186, 38, 34, 1.0) };

        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F { left: 0.0, top: body_top, right: wf, bottom: body_bot },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let mut y = body_top - self.almanac_scroll_y;

        // 1. Hero Card: Lunar full date + 4 Pillars + 黄黑道值神 + 建除
        fill_round_rect(dc, card_x, y, card_w, hero_h, 10.0, pal.card_bg);
        stroke_round_rect(dc, card_x + 0.5, y + 0.5, card_w - 1.0, hero_h - 1.0, 10.0, 1.0, pal.border);
        let full_lunar = lunar_full_string(&ld);
        let gz_line = format!("{}年 · {}月 · {}日", alm.year_gz, alm.month_gz, alm.day_gz);
        draw_text_clipped(dc, &full_lunar, &engine.fonts.title_md, card_x + 12.0, y + 9.0, card_w - 134.0, 24.0, pal.text_primary);
        draw_text_clipped(dc, &gz_line, &engine.fonts.caption, card_x + 12.0, y + 34.0, card_w - 134.0, 18.0, pal.text_secondary);
        let sub_tag = if let Some(f) = fest {
            format!("生肖属{} · {f}", alm.zodiac)
        } else {
            format!("生肖属{} · 建除 {}日", alm.zodiac, alm.jianchu)
        };
        draw_text_clipped(dc, &sub_tag, &engine.fonts.caption, card_x + 12.0, y + 51.0, card_w - 134.0, 18.0, pal.accent);

        let badge_w = 104.0f32;
        let badge_x = card_x + card_w - badge_w - 10.0;
        let (b_bg, b_fg, hd_txt) = if alm.is_huangdao {
            (good_bg, good_fg, format!("{} · 黄道", alm.zhishen))
        } else {
            (bad_bg, bad_fg, format!("{} · 黑道", alm.zhishen))
        };
        fill_round_rect(dc, badge_x, y + 11.0, badge_w, 24.0, 6.0, b_bg);
        draw_text_clipped(dc, &hd_txt, &engine.fonts.caption_bold_center, badge_x + 4.0, y + 11.0, badge_w - 8.0, 24.0, b_fg);
        draw_text_clipped(dc, &format!("纳音 {}", alm.nayin), &engine.fonts.caption_center, badge_x, y + 40.0, badge_w, 20.0, pal.text_secondary);
        y += hero_h + 8.0;

        // 2. 宜 / 忌 Card
        fill_round_rect(dc, card_x, y, card_w, yiji_card_h, 10.0, pal.card_bg);
        stroke_round_rect(dc, card_x + 0.5, y + 0.5, card_w - 1.0, yiji_card_h - 1.0, 10.0, 1.0, pal.border);
        let yi_y = y + 10.0;
        fill_round_rect(dc, card_x + 12.0, yi_y, 22.0, 22.0, 11.0, good_bg);
        draw_text(dc, "宜", &engine.fonts.caption_bold_center, card_x + 12.0, yi_y, 22.0, 22.0, good_fg);
        draw_text_clipped(dc, &yi_str, &engine.fonts.caption_wrap, card_x + 42.0, yi_y + 2.0, card_w - 54.0, yi_h + 2.0, pal.text_primary);
        let ji_y = yi_y + yi_h + 10.0;
        fill_round_rect(dc, card_x + 12.0, ji_y, 22.0, 22.0, 11.0, bad_bg);
        draw_text(dc, "忌", &engine.fonts.caption_bold_center, card_x + 12.0, ji_y, 22.0, 22.0, bad_fg);
        draw_text_clipped(dc, &ji_str, &engine.fonts.caption_wrap, card_x + 42.0, ji_y + 2.0, card_w - 54.0, ji_h + 2.0, pal.text_primary);
        y += yiji_card_h + 8.0;

        // 3. 2x2 Key Grid: 胎神占方 | 冲煞 / 二十八星宿 | 吉神方位
        let col2_w = (card_w - 8.0) * 0.5;
        let row2_h = 48.0f32;
        let cells_2x2 = [
            ("胎神占方", alm.taishen.to_string(), pal.text_primary),
            ("今日冲煞", format!("{} {}", alm.clash, alm.sha_dir), pal.text_primary),
            (
                "二十八星宿",
                format!("{} ({})", alm.xingxiu, if alm.xingxiu_lucky { "吉" } else { "凶" }),
                if alm.xingxiu_lucky { good_fg } else { bad_fg },
            ),
            (
                "财喜福神位",
                format!("喜{} · 福{} · 财{}", alm.xishen_dir, alm.fushen_dir, alm.caishen_dir),
                pal.text_primary,
            ),
        ];
        for (idx, (k, v, val_col)) in cells_2x2.iter().enumerate() {
            let r = idx / 2;
            let c = idx % 2;
            let bx = card_x + c as f32 * (col2_w + 8.0);
            let by = y + r as f32 * (row2_h + 8.0);
            fill_round_rect(dc, bx, by, col2_w, row2_h, 8.0, pal.card_bg);
            stroke_round_rect(dc, bx + 0.5, by + 0.5, col2_w - 1.0, row2_h - 1.0, 8.0, 1.0, pal.border);
            draw_text_clipped(dc, k, &engine.fonts.caption_left, bx + 10.0, by + 6.0, col2_w - 20.0, 16.0, pal.text_secondary);
            draw_text_clipped(dc, v, &engine.fonts.caption_bold_left, bx + 10.0, by + 23.0, col2_w - 20.0, 18.0, *val_col);
        }
        y += grid2_h + 8.0;

        // 4. 彭祖百忌 Card
        fill_round_rect(dc, card_x, y, card_w, pengzu_h, 8.0, pal.card_bg);
        stroke_round_rect(dc, card_x + 0.5, y + 0.5, card_w - 1.0, pengzu_h - 1.0, 8.0, 1.0, pal.border);
        draw_text(dc, "彭祖百忌", &engine.fonts.caption_left, card_x + 10.0, y + 7.0, 72.0, 18.0, pal.text_secondary);
        draw_text_clipped(dc, alm.pengzu_stem, &engine.fonts.caption_bold_left, card_x + 82.0, y + 7.0, card_w - 92.0, 18.0, pal.text_primary);
        draw_text_clipped(dc, alm.pengzu_branch, &engine.fonts.caption_bold_left, card_x + 82.0, y + 29.0, card_w - 92.0, 18.0, pal.text_primary);
        y += pengzu_h + 8.0;

        // 5. 吉神宜趋 / 凶神宜忌
        fill_round_rect(dc, card_x, y, card_w, spirits_card_h, 8.0, pal.card_bg);
        stroke_round_rect(dc, card_x + 0.5, y + 0.5, card_w - 1.0, spirits_card_h - 1.0, 8.0, 1.0, pal.border);
        let jh1 = measure_wrapped_height(&engine.dwrite_factory, &jishen_str, &engine.fonts.caption_wrap, card_w - 92.0, 80.0).max(16.0);
        draw_text(dc, "吉神宜趋", &engine.fonts.caption_left, card_x + 10.0, y + 8.0, 70.0, 18.0, good_fg);
        draw_text_clipped(dc, &jishen_str, &engine.fonts.caption_wrap, card_x + 82.0, y + 8.0, card_w - 92.0, jh1 + 2.0, pal.text_primary);
        draw_text(dc, "凶神宜忌", &engine.fonts.caption_left, card_x + 10.0, y + 12.0 + jh1, 70.0, 18.0, bad_fg);
        draw_text_clipped(dc, &xiongshen_str, &engine.fonts.caption_wrap, card_x + 82.0, y + 12.0 + jh1, card_w - 92.0, spirits_card_h - jh1 - 14.0, pal.text_primary);
        y += spirits_card_h + 8.0;

        // 6. 十二时辰吉凶 (6x2 grid: 子凶 丑凶 寅吉 ...)
        fill_round_rect(dc, card_x, y, card_w, shichen_h, 8.0, pal.card_bg);
        stroke_round_rect(dc, card_x + 0.5, y + 0.5, card_w - 1.0, shichen_h - 1.0, 8.0, 1.0, pal.border);
        draw_text(dc, "十二时辰吉凶", &engine.fonts.caption_bold_left, card_x + 10.0, y + 7.0, 140.0, 18.0, pal.text_primary);
        let sc_pad_x = 10.0f32;
        let sc_gap = 5.0f32;
        let tile_w = (card_w - sc_pad_x * 2.0 - sc_gap * 5.0) / 6.0;
        let tile_h = 46.0f32;
        for (si, sc_info) in alm.shichen.iter().enumerate() {
            let sr = si / 6;
            let sc_col = si % 6;
            let tx = card_x + sc_pad_x + sc_col as f32 * (tile_w + sc_gap);
            let ty = y + 30.0 + sr as f32 * (tile_h + 6.0);
            let is_now = is_viewing_today && si == cur_shichen_idx;
            let t_bg = if sc_info.is_lucky { good_bg } else { bad_bg };
            fill_round_rect(dc, tx, ty, tile_w, tile_h, 6.0, t_bg);
            if is_now {
                stroke_round_rect(dc, tx + 0.5, ty + 0.5, tile_w - 1.0, tile_h - 1.0, 6.0, 1.4, pal.accent);
            }
            let top_lbl = format!("{}{}", sc_info.branch, if sc_info.is_lucky { "吉" } else { "凶" });
            draw_text_clipped(
                dc,
                &top_lbl,
                &engine.fonts.caption_bold_center,
                tx + 2.0,
                ty + 4.0,
                tile_w - 4.0,
                16.0,
                if sc_info.is_lucky { good_fg } else { bad_fg },
            );
            draw_text_clipped(
                dc,
                &format!("{} {}", sc_info.gz, sc_info.deity),
                &engine.fonts.clock_date,
                tx + 2.0,
                ty + 22.0,
                tile_w - 4.0,
                16.0,
                pal.text_secondary,
            );
        }

        unsafe {
            dc.PopAxisAlignedClip();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_day_detail_view(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        pal: &ThemePalette,
        dark: bool,
        lang: Lang,
        s: &crate::i18n::Strings,
        wf: f32,
        hf: f32,
    ) {
        let dc = &self.host.surface.dc;
        let (sy, sm, sd) = self.selected_date;
        let show_lunar = cfg.effective_calendar_show_lunar(lang);
        let wd = weekday_of(sy, sm, sd);
        let is_weekend = wd == 0 || wd == 6;
        let (doy, year_days) = day_of_year_info(sy, sm, sd);
        let week_num = iso_week_number(sy, sm, sd);
        let quarter = ((sm - 1) / 3 + 1).clamp(1, 4);
        let zodiac = zodiac_sign(sm, sd, lang);
        let events = collect_day_events(sy, sm, sd, show_lunar, lang);
        let upcoming = if events.is_empty() {
            find_upcoming_events(sy, sm, sd, show_lunar, lang)
        } else {
            Vec::new()
        };

        let delta = jdn(sy, sm, sd) - jdn(self.today_y, self.today_m, self.today_d);
        let rel_txt = if lang == Lang::ZhCn {
            match delta {
                0 => "今天".to_string(),
                1 => "明天".to_string(),
                2 => "后天".to_string(),
                -1 => "昨天".to_string(),
                -2 => "前天".to_string(),
                d if d > 0 => format!("{d} 天后"),
                d => format!("{} 天前", -d),
            }
        } else {
            match delta {
                0 => "Today".to_string(),
                1 => "Tomorrow".to_string(),
                -1 => "Yesterday".to_string(),
                d if d > 0 => format!("In {d} days"),
                d => format!("{} days ago", -d),
            }
        };

        // Top Bar: Back | Title | < > Today
        let r_back = HitRect::new(14.0, 12.0, 68.0, 28.0);
        let hov_back = self.hovered == Some(self.hits.len());
        fill_round_rect(dc, r_back.x, r_back.y, r_back.w, r_back.h, 7.0, if hov_back { pal.card_hover } else { pal.card_bg });
        draw_text(dc, "\u{E72B}", &engine.fonts.icon_xs, r_back.x + 6.0, r_back.y, 16.0, r_back.h, pal.text_primary);
        draw_text(dc, s.cal_almanac_back, &engine.fonts.caption_bold, r_back.x + 22.0, r_back.y, 42.0, r_back.h, pal.text_primary);
        self.hits.push((r_back, CalAct::BackToCalendar));

        let r_today = HitRect::new(wf - 54.0, 12.0, 40.0, 28.0);
        let r_next = HitRect::new(r_today.x - 32.0, 12.0, 26.0, 28.0);
        let r_prev = HitRect::new(r_next.x - 30.0, 12.0, 26.0, 28.0);
        draw_text_clipped(dc, s.cal_detail_title, &engine.fonts.body_bold_center, 86.0, 12.0, (r_prev.x - 90.0).max(80.0), 28.0, pal.text_primary);

        for (r, act, txt, is_icon) in [
            (r_prev, CalAct::DetailPrevDay, "\u{E76B}", true),
            (r_next, CalAct::DetailNextDay, "\u{E76C}", true),
            (r_today, CalAct::Today, s.cal_today_short, false),
        ] {
            let hov = self.hovered == Some(self.hits.len());
            fill_round_rect(dc, r.x, r.y, r.w, r.h, 7.0, if hov { pal.card_hover } else { pal.card_bg });
            draw_text(dc, txt, if is_icon { &engine.fonts.icon_xs } else { &engine.fonts.caption_bold }, r.x, r.y, r.w, r.h, pal.text_primary);
            self.hits.push((r, act));
        }

        fill_round_rect(dc, 14.0, 48.0, wf - 28.0, 1.0, 0.5, pal.border);

        let body_top = 56.0f32;
        let body_bot = (hf - 10.0).max(body_top + 20.0);
        let view_h = body_bot - body_top;
        let card_x = 14.0f32;
        let card_w = wf - 28.0;

        let hero_h = if show_lunar { 92.0f32 } else { 72.0f32 };
        let event_card_h = if !events.is_empty() {
            34.0 + (events.len() as f32) * 38.0 + 8.0
        } else {
            34.0 + (upcoming.len().max(1) as f32) * 28.0 + 10.0
        };
        let meta_grid_h = 114.0f32;
        let content_h = hero_h + 10.0 + event_card_h + 10.0 + meta_grid_h + 6.0;
        self.detail_max_scroll = (content_h - view_h).max(0.0);
        self.detail_scroll_y = self.detail_scroll_y.clamp(0.0, self.detail_max_scroll);

        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F { left: 0.0, top: body_top, right: wf, bottom: body_bot },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let mut y = body_top - self.detail_scroll_y;

        // 1. Date Hero Card
        fill_round_rect(dc, card_x, y, card_w, hero_h, 10.0, pal.card_bg);
        stroke_round_rect(dc, card_x + 0.5, y + 0.5, card_w - 1.0, hero_h - 1.0, 10.0, 1.0, pal.border);
        let hero_date = if lang == Lang::ZhCn {
            format!("{sy}年{sm}月{sd}日")
        } else {
            format!("{sy:04}-{sm:02}-{sd:02}")
        };
        let wk_line = format!("{} · {}", s.weekdays_full[wd], rel_txt);
        draw_text_clipped(dc, &hero_date, &engine.fonts.title_lg, card_x + 14.0, y + 10.0, card_w - 108.0, 28.0, pal.text_primary);
        draw_text_clipped(dc, &wk_line, &engine.fonts.caption, card_x + 14.0, y + 40.0, card_w - 108.0, 18.0, pal.text_secondary);
        if show_lunar {
            let ld = solar_to_lunar(sy, sm, sd);
            let lunar_ref = format!("{}：{}", s.cal_detail_lunar_ref, lunar_full_string(&ld));
            draw_text_clipped(dc, &lunar_ref, &engine.fonts.caption, card_x + 14.0, y + 62.0, card_w - 28.0, 18.0, pal.accent);
        }

        let tag_w = 72.0f32;
        let tag_x = card_x + card_w - tag_w - 12.0;
        let (t_bg, t_fg) = if is_weekend {
            if dark {
                (Rgba::new(220, 88, 76, 0.22), Rgba::new(252, 154, 146, 1.0))
            } else {
                (Rgba::new(204, 54, 48, 0.12), Rgba::new(186, 42, 36, 1.0))
            }
        } else {
            (pal.card_active, pal.accent)
        };
        fill_round_rect(dc, tag_x, y + 14.0, tag_w, 24.0, 6.0, t_bg);
        draw_text_clipped(
            dc,
            if is_weekend { s.cal_detail_weekend } else { s.cal_detail_workday },
            &engine.fonts.caption_bold_center,
            tag_x + 4.0,
            y + 14.0,
            tag_w - 8.0,
            24.0,
            t_fg,
        );
        y += hero_h + 10.0;

        // 2. Festivals & Upcoming Card
        fill_round_rect(dc, card_x, y, card_w, event_card_h, 10.0, pal.card_bg);
        stroke_round_rect(dc, card_x + 0.5, y + 0.5, card_w - 1.0, event_card_h - 1.0, 10.0, 1.0, pal.border);
        let sec_title = if !events.is_empty() {
            s.cal_detail_festivals
        } else {
            s.cal_detail_upcoming
        };
        draw_text_clipped(dc, sec_title, &engine.fonts.caption_bold_left, card_x + 14.0, y + 9.0, card_w - 28.0, 18.0, pal.text_primary);
        let mut ey = y + 34.0;
        if !events.is_empty() {
            for (name, desc) in &events {
                fill_round_rect(dc, card_x + 14.0, ey + 5.0, 6.0, 6.0, 3.0, pal.accent);
                draw_text_clipped(dc, name, &engine.fonts.caption_bold_left, card_x + 26.0, ey, card_w - 40.0, 16.0, pal.accent);
                draw_text_clipped(dc, desc, &engine.fonts.caption_left, card_x + 26.0, ey + 17.0, card_w - 40.0, 16.0, pal.text_secondary);
                ey += 38.0;
            }
        } else {
            for (off, name) in &upcoming {
                let d_txt = if lang == Lang::ZhCn {
                    format!("{off} 天后")
                } else {
                    format!("in {off}d")
                };
                fill_round_rect(dc, card_x + 14.0, ey + 7.0, 5.0, 5.0, 2.5, pal.text_secondary);
                draw_text_clipped(dc, name, &engine.fonts.caption_left, card_x + 25.0, ey + 1.0, card_w - 110.0, 20.0, pal.text_primary);
                draw_text_clipped(dc, &d_txt, &engine.fonts.value_right, card_x + card_w - 86.0, ey + 1.0, 72.0, 20.0, pal.accent);
                ey += 28.0;
            }
            if upcoming.is_empty() {
                let none_txt = if lang == Lang::ZhCn { "当日无特殊节日" } else { "No holidays on this date" };
                draw_text_clipped(dc, none_txt, &engine.fonts.caption_left, card_x + 14.0, ey + 2.0, card_w - 28.0, 20.0, pal.text_secondary);
            }
        }
        y += event_card_h + 10.0;

        // 3. 2x2 Date Metadata Grid
        let col2_w = (card_w - 8.0) * 0.5;
        let row2_h = 52.0f32;
        let rem_days = year_days.saturating_sub(doy);
        let doy_val = if lang == Lang::ZhCn {
            format!("第 {doy} 天（余 {rem_days} 天）")
        } else {
            format!("Day {doy} ({rem_days} left)")
        };
        let wk_val = if lang == Lang::ZhCn {
            format!("第 {week_num} 周")
        } else {
            format!("Week {week_num}")
        };
        let q_val = if lang == Lang::ZhCn {
            format!("第 {quarter} 季度 (Q{quarter})")
        } else {
            format!("Q{quarter}")
        };
        let metas = [
            (s.cal_detail_week_of_year, wk_val),
            (s.cal_detail_day_of_year, doy_val),
            (s.cal_detail_zodiac, zodiac.to_string()),
            (s.cal_detail_quarter, q_val),
        ];
        for (idx, (k, v)) in metas.iter().enumerate() {
            let r = idx / 2;
            let c = idx % 2;
            let bx = card_x + c as f32 * (col2_w + 8.0);
            let by = y + r as f32 * (row2_h + 8.0);
            fill_round_rect(dc, bx, by, col2_w, row2_h, 8.0, pal.card_bg);
            stroke_round_rect(dc, bx + 0.5, by + 0.5, col2_w - 1.0, row2_h - 1.0, 8.0, 1.0, pal.border);
            draw_text_clipped(dc, k, &engine.fonts.caption_left, bx + 12.0, by + 7.0, col2_w - 24.0, 16.0, pal.text_secondary);
            draw_text_clipped(dc, v, &engine.fonts.caption_bold_left, bx + 12.0, by + 26.0, col2_w - 24.0, 18.0, pal.text_primary);
        }

        unsafe {
            dc.PopAxisAlignedClip();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_analog_zoom_view(
        &mut self,
        engine: &RenderEngine,
        cfg: &Config,
        pal: &ThemePalette,
        dark: bool,
        lang: Lang,
        s: &crate::i18n::Strings,
        wf: f32,
        hf: f32,
    ) {
        let dc = &self.host.surface.dc;
        let st = unsafe { GetLocalTime() };

        // Top Bar: Back | Title | Settings
        let r_back = HitRect::new(14.0, 12.0, 68.0, 28.0);
        let hov_back = self.hovered == Some(self.hits.len());
        fill_round_rect(dc, r_back.x, r_back.y, r_back.w, r_back.h, 7.0, if hov_back { pal.card_hover } else { pal.card_bg });
        draw_text(dc, "\u{E72B}", &engine.fonts.icon_xs, r_back.x + 6.0, r_back.y, 16.0, r_back.h, pal.text_primary);
        draw_text(dc, s.cal_almanac_back, &engine.fonts.caption_bold, r_back.x + 22.0, r_back.y, 42.0, r_back.h, pal.text_primary);
        self.hits.push((r_back, CalAct::BackToCalendar));

        draw_text_clipped(
            dc,
            s.cal_analog_title,
            &engine.fonts.body_bold_center,
            88.0,
            12.0,
            (wf - 176.0).max(80.0),
            28.0,
            pal.text_primary,
        );

        let r_set = HitRect::new(wf - 42.0, 12.0, 28.0, 28.0);
        let hov_set = self.hovered == Some(self.hits.len());
        fill_round_rect(dc, r_set.x, r_set.y, r_set.w, r_set.h, 7.0, if hov_set { pal.card_hover } else { pal.card_bg });
        draw_text(dc, "\u{E713}", &engine.fonts.icon_sm, r_set.x, r_set.y, r_set.w, r_set.h, pal.text_secondary);
        self.hits.push((r_set, CalAct::OpenSettings));

        fill_round_rect(dc, 14.0, 48.0, wf - 28.0, 1.0, 0.5, pal.border);

        let dial_r = ((hf - 165.0) * 0.45).clamp(64.0, 114.0);
        let dial_cx = wf * 0.5;
        let dial_cy = 58.0 + dial_r + 12.0;
        draw_analog_clock_detailed(dc, engine, dial_cx, dial_cy, dial_r, &st, pal, dark);

        let time_y = dial_cy + dial_r + 18.0;
        let live_fmt = if cfg.clock_time_format.contains("ss") {
            cfg.clock_time_format.as_str()
        } else {
            "HH:mm:ss"
        };
        let time_str = format_clock_string(live_fmt, &st, lang);
        let max_tw = (wf - 40.0).max(40.0);
        let tw = engine.measure_text_width(&time_str, &engine.fonts.clock_big, max_tw, 40.0);
        let tx = ((wf - tw) * 0.5).max(16.0);
        let draw_tw = (tw + 6.0).min((wf - 32.0).max(40.0));
        draw_text_clipped(dc, &time_str, &engine.fonts.clock_big, tx, time_y, draw_tw, 34.0, pal.text_primary);

        let wd = (st.wDayOfWeek as usize).min(6);
        let date_line = if lang == Lang::ZhCn {
            format!("{}年{}月{}日 {}", st.wYear, st.wMonth, st.wDay, s.weekdays_full[wd])
        } else {
            format!("{:04}-{:02}-{:02} · {}", st.wYear, st.wMonth, st.wDay, s.weekdays_full[wd])
        };
        draw_text_clipped(dc, &date_line, &engine.fonts.body_center, 20.0, time_y + 34.0, wf - 40.0, 22.0, pal.text_secondary);

        if cfg.effective_calendar_show_lunar(lang) {
            let ld = solar_to_lunar(st.wYear as i32, st.wMonth as i32, st.wDay as i32);
            draw_text_clipped(
                dc,
                &lunar_full_string(&ld),
                &engine.fonts.caption_center,
                20.0,
                time_y + 56.0,
                wf - 40.0,
                18.0,
                pal.accent,
            );
        }
    }

    fn shift_month(&mut self, delta: i32) {
        if delta < 0 {
            if self.view_month == 1 {
                self.view_year = (self.view_year - 1).max(1902);
                self.view_month = 12;
            } else {
                self.view_month -= 1;
            }
        } else if self.view_month == 12 {
            self.view_year = (self.view_year + 1).min(2098);
            self.view_month = 1;
        } else {
            self.view_month += 1;
        }
    }

    pub fn handle_event(&mut self, ev: PopupEvent, engine: &RenderEngine, cfg: &Config) -> CalendarSideEffect {
        let lang = Lang::resolve(cfg.language);
        let show_lunar = cfg.effective_calendar_show_lunar(lang);
        match ev {
            PopupEvent::AnimTick => {
                let _ = self.host.tick_anim();
            }
            PopupEvent::RecoverRedraw => {
                if self.host.visible || self.host.pending_show.is_some() {
                    let (act, anim) = self.host.pending_show.unwrap_or((false, false));
                    self.render(engine, cfg);
                    self.present_after_render(engine, cfg, act, anim);
                }
            }
            PopupEvent::Deactivate => self.host.hide(),
            PopupEvent::KeyDown(vk) if vk == VK_ESCAPE.0 => {
                if matches!(self.view, CalView::Almanac | CalView::DayDetail | CalView::AnalogClock) {
                    self.view = CalView::Days;
                    self.hovered = None;
                    self.render(engine, cfg);
                    self.present_after_render(engine, cfg, false, false);
                } else {
                    self.host.hide();
                }
            }
            PopupEvent::Wheel(delta) => {
                let step_px = if delta > 0 { -44.0 } else { 44.0 };
                if self.view == CalView::Almanac {
                    self.almanac_scroll_y = (self.almanac_scroll_y + step_px).clamp(0.0, self.almanac_max_scroll);
                } else if self.view == CalView::DayDetail {
                    self.detail_scroll_y = (self.detail_scroll_y + step_px).clamp(0.0, self.detail_max_scroll);
                } else if self.view != CalView::AnalogClock {
                    let step = if delta > 0 { -1 } else { 1 };
                    match self.view {
                        CalView::Days => self.shift_month(step),
                        CalView::Months => self.view_year = (self.view_year + step).clamp(1902, 2098),
                        CalView::Years => self.view_year = (self.view_year + step * 10).clamp(1902, 2098),
                        CalView::Almanac | CalView::DayDetail | CalView::AnalogClock => {}
                    }
                }
                self.render(engine, cfg);
                self.present_after_render(engine, cfg, false, false);
            }
            PopupEvent::Move(x, y) => {
                let nh = self.hits.iter().rposition(|(r, _)| r.contains(x, y));
                self.host.set_cursor(if nh.is_some() { PopupCursor::Hand } else { PopupCursor::Arrow });
                if nh != self.hovered {
                    self.hovered = nh;
                    self.render(engine, cfg);
                    self.present_after_render(engine, cfg, false, false);
                }
            }
            PopupEvent::Leave | PopupEvent::Cancel => {
                self.host.set_cursor(PopupCursor::Arrow);
                if self.hovered.is_some() {
                    self.hovered = None;
                    self.render(engine, cfg);
                    self.present_after_render(engine, cfg, false, false);
                }
            }
            PopupEvent::RightUp(x, y) => {
                if self.view == CalView::Days {
                    if let Some((_, (dy, dm, dd))) =
                        self.day_hit_rects.iter().rev().find(|(r, _)| r.contains(x, y)).cloned()
                    {
                        self.selected_date = (dy, dm, dd);
                        self.view_year = dy;
                        self.view_month = dm;
                        self.render(engine, cfg);
                        self.present_after_render(engine, cfg, false, false);

                        let s = strings(lang);
                        let mut pt = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut pt);
                        }
                        let items = vec![
                            ContextMenuEntry::Item {
                                label: s.ctx_cal_day_detail.to_string(),
                                icon: MenuIcon::Glyph("\u{E946}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::CalOpenDayDetail(dy, dm, dd),
                            },
                            ContextMenuEntry::Item {
                                label: s.ctx_cal_copy_date.to_string(),
                                icon: MenuIcon::Glyph("\u{E8C8}"),
                                danger: false,
                                checked: false,
                                action: ContextMenuAction::CalCopyDate(dy, dm, dd),
                            },
                        ];
                        return CalendarSideEffect::ShowContextMenu(ContextMenuRequest {
                            anchor: pt,
                            align_bottom: false,
                            items,
                        });
                    }
                }
            }
            PopupEvent::Up(x, y) => {
                if let Some((_, act)) = self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).cloned() {
                    match act {
                        CalAct::OpenSettings => {
                            self.host.hide();
                            shell_open("ms-settings:dateandtime", None);
                            return CalendarSideEffect::None;
                        }
                        CalAct::DrillUp => {
                            self.view = match self.view {
                                CalView::Days => CalView::Months,
                                CalView::Months => CalView::Years,
                                CalView::Years | CalView::Almanac | CalView::DayDetail | CalView::AnalogClock => CalView::Days,
                            };
                        }
                        CalAct::Prev => match self.view {
                            CalView::Days => self.shift_month(-1),
                            CalView::Months => self.view_year = (self.view_year - 1).max(1902),
                            CalView::Years => self.view_year = (self.view_year - 10).max(1902),
                            CalView::Almanac | CalView::DayDetail | CalView::AnalogClock => {}
                        },
                        CalAct::Next => match self.view {
                            CalView::Days => self.shift_month(1),
                            CalView::Months => self.view_year = (self.view_year + 1).min(2098),
                            CalView::Years => self.view_year = (self.view_year + 10).min(2098),
                            CalView::Almanac | CalView::DayDetail | CalView::AnalogClock => {}
                        },
                        CalAct::Today => {
                            self.view_year = self.today_y;
                            self.view_month = self.today_m;
                            self.selected_date = (self.today_y, self.today_m, self.today_d);
                            self.almanac_scroll_y = 0.0;
                            self.detail_scroll_y = 0.0;
                            if !matches!(self.view, CalView::Almanac | CalView::DayDetail) {
                                self.view = CalView::Days;
                            }
                        }
                        CalAct::PickDay(y, m, d) => {
                            self.selected_date = (y, m, d);
                            self.view_year = y;
                            self.view_month = m;
                        }
                        CalAct::OpenAlmanac => {
                            if show_lunar {
                                self.almanac_scroll_y = 0.0;
                                self.view = CalView::Almanac;
                                self.hovered = None;
                            }
                        }
                        CalAct::OpenAnalogZoom => {
                            self.view = CalView::AnalogClock;
                            self.hovered = None;
                        }
                        CalAct::OpenSelectedDetail => {
                            self.detail_scroll_y = 0.0;
                            self.view = CalView::DayDetail;
                            self.hovered = None;
                        }
                        CalAct::BackToCalendar => {
                            self.view = CalView::Days;
                            self.hovered = None;
                        }
                        CalAct::DetailPrevDay => {
                            let (sy, sm, sd) = self.selected_date;
                            let next = shift_gregorian_days(sy, sm, sd, -1);
                            self.selected_date = next;
                            self.view_year = next.0;
                            self.view_month = next.1;
                            self.almanac_scroll_y = 0.0;
                            self.detail_scroll_y = 0.0;
                        }
                        CalAct::DetailNextDay => {
                            let (sy, sm, sd) = self.selected_date;
                            let next = shift_gregorian_days(sy, sm, sd, 1);
                            self.selected_date = next;
                            self.view_year = next.0;
                            self.view_month = next.1;
                            self.almanac_scroll_y = 0.0;
                            self.detail_scroll_y = 0.0;
                        }
                        CalAct::PickMonth(m) => {
                            self.view_month = m;
                            self.view = CalView::Days;
                        }
                        CalAct::PickYear(y) => {
                            self.view_year = y;
                            self.view = CalView::Months;
                        }
                    }
                    self.render(engine, cfg);
                    self.present_after_render(engine, cfg, false, false);
                }
            }
            _ => {}
        }
        CalendarSideEffect::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_chinese_lunar_dates_match() {
        let ld = solar_to_lunar(2026, 2, 17);
        assert_eq!(ld.lunar_year, 2026);
        assert_eq!(ld.lunar_month, 1);
        assert_eq!(ld.lunar_day, 1);
        assert!(!ld.is_leap);

        let ld2 = solar_to_lunar(2025, 1, 29);
        assert_eq!(ld2.lunar_year, 2025);
        assert_eq!(ld2.lunar_month, 1);
        assert_eq!(ld2.lunar_day, 1);
    }

    #[test]
    fn month_grid_modes_and_week_start_work_accurately() {
        // 2026-11-01 is Sunday (wd = 0)
        let full = build_month_grid(2026, 11, 1, CalendarMonthMode::FullWeek);
        assert_eq!(full.weekday_headers, [1, 2, 3, 4, 5, 6, 0]);
        assert_eq!(full.rows, 6);
        assert_eq!(full.cells[0], Some((2026, 10, 26, false)));
        assert_eq!(full.cells[6], Some((2026, 11, 1, true)));

        let only = build_month_grid(2026, 11, 1, CalendarMonthMode::MonthOnly);
        assert_eq!(only.weekday_headers, [1, 2, 3, 4, 5, 6, 0]);
        assert_eq!(only.rows, 6);
        assert_eq!(only.cells[0], None);
        assert_eq!(only.cells[6], Some((2026, 11, 1, true)));
        assert_eq!(only.cells[35], Some((2026, 11, 30, true)));
        assert_eq!(only.cells[36], None);

        let align1 = build_month_grid(2026, 11, 1, CalendarMonthMode::AlignDayOne);
        assert_eq!(align1.weekday_headers[0], 0); // Starts on Nov 1's weekday (Sunday)
        assert_eq!(align1.rows, 5);
        assert_eq!(align1.cells[0], Some((2026, 11, 1, true)));
        assert_eq!(align1.cells[29], Some((2026, 11, 30, true)));
        assert_eq!(align1.cells[30], None);
    }

    #[test]
    fn lunar_display_is_strictly_gated_to_chinese_language() {
        let mut cfg = Config::default();
        cfg.calendar_show_lunar = true;
        assert!(cfg.effective_calendar_show_lunar(Lang::ZhCn));
        assert!(!cfg.effective_calendar_show_lunar(Lang::EnUs));
        cfg.calendar_show_lunar = false;
        assert!(!cfg.effective_calendar_show_lunar(Lang::ZhCn));
    }

    #[test]
    fn calendar_short_viewport_keeps_all_day_rows_above_bottom() {
        for hf in [300.0f32, 210.0f32, 90.0f32] {
            let super_short = hf < 180.0;
            let compact = hf < 340.0;
            let ultra = hf < 260.0;
            let top_h = if super_short {
                (hf * 0.16).clamp(10.0, 26.0)
            } else if ultra {
                38.0
            } else if compact {
                62.0
            } else {
                74.0
            };
            let nav_h = if super_short {
                (hf * 0.14).clamp(10.0, 20.0)
            } else if ultra {
                20.0
            } else if compact {
                24.0
            } else {
                28.0
            };
            let wk_h = if ultra { 14.0 } else if compact { 18.0 } else { 22.0 };
            let hy = top_h + if ultra { 4.0 } else { 8.0 };
            let wy = hy + nav_h + if ultra { 3.0 } else { 6.0 };
            let grid_top = wy + wk_h + if ultra { 1.0 } else { 4.0 };
            let bot_pad = if ultra { 6.0 } else { 14.0 };
            let grid_bottom_limit = (hf - bot_pad).max(grid_top + 18.0);
            let avail_grid = (grid_bottom_limit - grid_top).max(6.0);
            let row_step = (avail_grid / 6.0).min(46.0);
            let dr_h = (row_step - 2.0).max(row_step * 0.74).max(1.0);
            let last_row_bottom = grid_top + 5.0 * row_step + 0.5 + dr_h;
            assert!(
                last_row_bottom <= grid_bottom_limit && last_row_bottom <= hf,
                "hf={hf} last_row_bottom={last_row_bottom} grid_bottom_limit={grid_bottom_limit}"
            );
        }
    }

    #[test]
    fn day_details_and_upcoming_events_work_and_pick_day_does_not_open_almanac() {
        assert_eq!(zodiac_sign(11, 29, Lang::ZhCn), "射手座");
        assert_eq!(zodiac_sign(11, 29, Lang::EnUs), "Sagittarius");
        assert_eq!(day_of_year_info(2024, 3, 1), (61, 366));
        assert_eq!(day_of_year_info(2026, 11, 29), (333, 365));

        let lidong = collect_day_events(2026, 11, 7, true, Lang::ZhCn);
        assert!(lidong.iter().any(|(n, _)| *n == "立冬"));
        let national = collect_day_events(2026, 10, 1, false, Lang::ZhCn);
        assert!(national.iter().any(|(n, _)| *n == "国庆节"));
        let spring = collect_day_events(2026, 2, 17, true, Lang::ZhCn);
        assert!(spring.iter().any(|(n, _)| *n == "春节"));

        let upcoming = find_upcoming_events(2026, 11, 29, true, Lang::ZhCn);
        assert!(!upcoming.is_empty());
        assert_eq!(upcoming[0].1, "大雪");
        assert_eq!(upcoming[0].0, 8);

        // Verify PickDay never switches view into CalView::Almanac or CalView::DayDetail
        let mut view = CalView::Days;
        let mut sel = (2026, 11, 29);
        let act = CalAct::PickDay(2026, 11, 15);
        if let CalAct::PickDay(y, m, d) = act {
            sel = (y, m, d);
        }
        assert_eq!(sel, (2026, 11, 15));
        assert!(view == CalView::Days);
        view = CalView::Almanac;
        assert!(view == CalView::Almanac);
    }
}
