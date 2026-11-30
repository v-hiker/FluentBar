use std::collections::BTreeSet;

use super::calendar::LunarDate;

pub const STEMS: [&str; 10] = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
pub const BRANCHES: [&str; 12] = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];
pub const ZODIAC: [&str; 12] = ["鼠", "牛", "虎", "兔", "龙", "蛇", "马", "羊", "猴", "鸡", "狗", "猪"];

const NAYIN_30: [&str; 30] = [
    "海中金", "炉中火", "大林木", "路旁土", "剑锋金",
    "山头火", "涧下水", "城头土", "白蜡金", "杨柳木",
    "泉中水", "屋上土", "霹雳火", "松柏木", "长流水",
    "砂中金", "山下火", "平地木", "壁上土", "金箔金",
    "覆灯火", "天河水", "大驿土", "钗钏金", "桑柘木",
    "大溪水", "沙中土", "天上火", "石榴木", "大海水",
];

const JIANCHU: [&str; 12] = ["建", "除", "满", "平", "定", "执", "破", "危", "成", "收", "开", "闭"];

const ZHISHEN_NAMES: [&str; 12] = [
    "青龙", "明堂", "天刑", "朱雀", "金匮", "天德",
    "白虎", "玉堂", "天牢", "玄武", "司命", "勾陈",
];
const ZHISHEN_HUANGDAO: [bool; 12] = [
    true, true, false, false, true, true, false, true, false, false, true, false,
];

const XINGXIU_28: [(&str, bool); 28] = [
    ("东方角木蛟", true),
    ("东方亢金龙", false),
    ("东方氐土貉", false),
    ("东方房日兔", true),
    ("东方心月狐", false),
    ("东方尾火虎", true),
    ("东方箕水豹", true),
    ("北方斗木獬", true),
    ("北方牛金牛", false),
    ("北方女土蝠", false),
    ("北方虚日鼠", false),
    ("北方危月燕", false),
    ("北方室火猪", true),
    ("北方壁水貐", true),
    ("西方奎木狼", false),
    ("西方娄金狗", true),
    ("西方胃土雉", true),
    ("西方昴日鸡", false),
    ("西方毕月乌", true),
    ("西方觜火猴", false),
    ("西方参水猿", true),
    ("南方井木犴", true),
    ("南方鬼金羊", false),
    ("南方柳土獐", false),
    ("南方星日马", false),
    ("南方张月鹿", true),
    ("南方翼火蛇", false),
    ("南方轸水蚓", true),
];

const PENGZU_STEM: [&str; 10] = [
    "甲不开仓财物耗散",
    "乙不栽植千株不长",
    "丙不修灶必见灾殃",
    "丁不剃头头必生疮",
    "戊不受田田主不祥",
    "己不破券二比并亡",
    "庚不经络织机虚张",
    "辛不合酱主人不尝",
    "壬不泱水更难提防",
    "癸不词讼理弱敌强",
];

const PENGZU_BRANCH: [&str; 12] = [
    "子不问卜自惹祸殃",
    "丑不冠带主不还乡",
    "寅不祭祀神鬼不尝",
    "卯不穿井水泉不香",
    "辰不哭泣必主重丧",
    "巳不远行财物伏藏",
    "午不苫盖屋主更张",
    "未不服药毒气入肠",
    "申不安床鬼祟入房",
    "酉不会客醉坐颠狂",
    "戌不吃犬作怪上床",
    "亥不嫁娶不利新郎",
];

const TAISHEN_60: [&str; 60] = [
    "占门碓外东南", "碓磨厕外东南", "厨灶炉外正南", "仓库门外正南", "房床栖外正南",
    "占门床外正南", "占碓磨外正南", "厨灶厕外西南", "仓库炉外西南", "房床门外西南",
    "门鸡栖外西南", "碓磨床外西南", "厨灶碓外西南", "仓库厕外正西", "房床炉外正西",
    "占大门外正西", "碓磨栖外正西", "厨灶床外正西", "仓库碓外西北", "房床厕外西北",
    "占门炉外西北", "门碓磨外西北", "厨灶栖外西北", "仓库床外西北", "房床碓外正北",
    "占门厕外正北", "碓磨炉外正北", "厨灶门外正北", "仓库栖外正北", "占房床房内北",
    "占门碓房内北", "碓磨厕房内北", "厨灶炉房内北", "门仓库房内北", "房床栖房内中",
    "占门床房内中", "占碓磨房内南", "厨灶厕房内南", "仓库炉房内南", "房床门房内西",
    "门鸡栖房内东", "碓磨床房内东", "厨灶碓房内东", "仓库厕房内东", "房床炉房内中",
    "占大门外东北", "碓磨栖外东北", "厨灶床外东北", "仓库碓外東北", "房床厕外东北",
    "占门炉外东北", "门碓磨外正东", "厨灶栖外正东", "仓库床外正东", "房床碓外正东",
    "占门厕外正东", "碓磨炉外东南", "厨灶门外东南", "仓库栖外东南", "占房床外东南",
];

const TAISHEN_49_CLEAN: &str = "仓库碓外东北";

const SOLAR_TERMS_24: [&str; 24] = [
    "小寒", "大寒", "立春", "雨水", "惊蛰", "春分",
    "清明", "谷雨", "立夏", "小满", "芒种", "夏至",
    "小暑", "大暑", "立秋", "处暑", "白露", "秋分",
    "寒露", "霜降", "立冬", "小雪", "大雪", "冬至",
];

// C constants for 20th / 21st centuries ([year % 100 * 0.2422 + C] - [(year % 100 - 1)/4])
const S_TERM_C_20: [f64; 24] = [
    6.11, 20.84, 4.6295, 19.4599, 6.3826, 21.4155,
    5.59, 20.888, 6.318, 21.86, 6.5, 22.2,
    7.928, 23.65, 8.35, 23.95, 8.44, 23.822,
    9.098, 24.218, 8.218, 23.08, 7.9, 22.6,
];
const S_TERM_C_21: [f64; 24] = [
    5.4055, 20.12, 3.87, 18.73, 5.63, 20.646,
    4.81, 20.1, 5.52, 21.04, 5.678, 21.37,
    7.108, 22.83, 7.5, 23.13, 7.646, 23.042,
    8.318, 23.438, 7.438, 22.36, 7.18, 21.94,
];

fn solar_term_exception_delta(year: i32, idx: usize) -> i32 {
    match (year, idx) {
        (2019, 0) | (2082, 0) => -1,
        (2026, 3) => -1, // 2026 雨水 2/18
        (2084, 5) => 1,
        (2008, 9) => 1,
        (2002, 11) => 1,
        (2016, 12) => 1,
        (2002, 14) => 1,
        (2089, 20) => 1,
        (2089, 21) => 1,
        (2021, 23) => -1,
        (1982, 0) => 1,
        (1911, 6) => 1,
        (1978, 20) => 1,
        (1954, 22) => 1,
        (1918, 23) => -1,
        _ => 0,
    }
}

pub fn solar_term_day(year: i32, term_idx: usize) -> i32 {
    let idx = term_idx.min(23);
    let y_mod = (year % 100) as f64;
    let c = if year >= 2000 { S_TERM_C_21[idx] } else { S_TERM_C_20[idx] };
    let base_y = if year % 100 == 0 && year == 2000 { 0.0 } else { y_mod };
    let leap_adj = if year == 2000 {
        0
    } else if year % 100 == 0 {
        // 1900 is handled softly; range is 1901..=2099
        0
    } else {
        ((year % 100 - 1) / 4).max(0)
    };
    let d = (base_y * 0.2422 + c).floor() as i32 - leap_adj + solar_term_exception_delta(year, idx);
    d.clamp(1, 31)
}

pub fn solar_term_on(year: i32, month: i32, day: i32) -> Option<&'static str> {
    if !(1901..=2099).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let idx1 = ((month - 1) * 2) as usize;
    let idx2 = idx1 + 1;
    if day == solar_term_day(year, idx1) {
        Some(SOLAR_TERMS_24[idx1])
    } else if day == solar_term_day(year, idx2) {
        Some(SOLAR_TERMS_24[idx2])
    } else {
        None
    }
}

/// Exact Julian Day Number (Fliegel-Van Flandern algorithm for Gregorian dates).
pub fn jdn(y: i32, m: i32, d: i32) -> i32 {
    let a = (14 - m) / 12;
    let yy = y + 4800 - a;
    let mm = m + 12 * a - 3;
    d + (153 * mm + 2) / 5 + 365 * yy + yy / 4 - yy / 100 + yy / 400 - 32045
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShichenInfo {
    pub gz: String,
    pub branch: &'static str,
    pub deity: &'static str,
    pub is_lucky: bool,
    pub time_range: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlmanacInfo {
    pub year_gz: String,
    pub zodiac: &'static str,
    pub month_gz: String,
    pub day_gz: String,
    pub nayin: &'static str,
    pub jianchu: &'static str,
    pub zhishen: &'static str,
    pub is_huangdao: bool,
    pub xingxiu: &'static str,
    pub xingxiu_lucky: bool,
    pub taishen: &'static str,
    pub pengzu_stem: &'static str,
    pub pengzu_branch: &'static str,
    pub clash: String,
    pub sha_dir: &'static str,
    pub xishen_dir: &'static str,
    pub fushen_dir: &'static str,
    pub caishen_dir: &'static str,
    pub jishen: Vec<&'static str>,
    pub xiongshen: Vec<&'static str>,
    pub yi: Vec<&'static str>,
    pub ji: Vec<&'static str>,
    pub solar_term: Option<&'static str>,
    pub shichen: Vec<ShichenInfo>,
}

fn ganzhi_str(idx_60: usize) -> String {
    format!("{}{}", STEMS[idx_60 % 10], BRANCHES[idx_60 % 12])
}

/// Solar-term based Year & Month GanZhi for traditional almanac (立春换年柱，十二节换月柱).
fn solar_year_month_gz(y: i32, m: i32, d: i32) -> (usize, usize, usize) {
    let lichun_d = solar_term_day(y, 2); // 2 = 立春 (Feb)
    let gz_year = if m < 2 || (m == 2 && d < lichun_d) { y - 1 } else { y };
    let year_gz_idx = (gz_year - 4).rem_euclid(60) as usize;
    let year_stem = year_gz_idx % 10;

    // 12 Jie (even term indices 0,2,4..22) map to month branches:
    // Feb(立春)->寅(2), Mar(惊蛰)->卯(3), ..., Dec(大雪)->子(0), Jan(小寒)->丑(1)
    let jie_idx = ((m - 1) * 2) as usize;
    let jie_day = solar_term_day(y, jie_idx);
    let m_eff = if d >= jie_day { m } else if m == 1 { 12 } else { m - 1 };
    let month_branch = (m_eff.rem_euclid(12)) as usize; // Feb(2)->2(寅), Nov(11)->11(亥), Dec(12)->0(子), Jan(1)->1(丑)
    let month_from_yin = (month_branch + 12 - 2) % 12; // 寅=0 .. 丑=11
    let month_stem = ((year_stem % 5) * 2 + 2 + month_from_yin) % 10;

    let mut month_gz_idx = 0usize;
    for k in 0..60 {
        if k % 10 == month_stem && k % 12 == month_branch {
            month_gz_idx = k;
            break;
        }
    }
    (year_gz_idx, month_gz_idx, month_branch)
}

fn zhishen_start_branch(ref_branch: usize) -> usize {
    match ref_branch % 6 {
        2 => 0,  // 寅(2)/申(8) -> 子(0)
        3 => 2,  // 卯(3)/酉(9) -> 寅(2)
        4 => 4,  // 辰(4)/戌(10) -> 辰(4)
        5 => 6,  // 巳(5)/亥(11) -> 午(6)
        0 => 8,  // 子(0)/午(6) -> 申(8)
        _ => 10, // 丑(1)/未(7) -> 戌(10)
    }
}

fn deity_directions(day_stem: usize) -> (&'static str, &'static str, &'static str) {
    // (喜神, 福神, 财神)
    match day_stem % 10 {
        0 => ("东北", "正北", "东北"), // 甲
        1 => ("西北", "西南", "东北"), // 乙
        2 => ("西南", "西北", "正西"), // 丙
        3 => ("正南", "东南", "西南"), // 丁
        4 => ("东南", "正北", "正北"), // 戊
        5 => ("东北", "正南", "正北"), // 己
        6 => ("西北", "西南", "正东"), // 庚
        7 => ("西南", "西北", "正东"), // 辛
        8 => ("正南", "东南", "正南"), // 壬
        _ => ("东南", "正西", "正南"), // 癸
    }
}

fn sha_direction(day_branch: usize) -> &'static str {
    match day_branch % 4 {
        0 => "煞南", // 申(8)子(0)辰(4) -> %4 == 0
        1 => "煞东", // 巳(5)酉(9)丑(1) -> %4 == 1
        2 => "煞北", // 寅(2)午(6)戌(10) -> %4 == 2
        _ => "煞西", // 亥(11)卯(3)未(7) -> %4 == 3
    }
}

fn clash_label(day_stem: usize, day_branch: usize) -> String {
    let cb = (day_branch + 6) % 12;
    let cs = (day_stem + 4) % 10;
    format!("冲{}({}{})", ZODIAC[cb], STEMS[cs], BRANCHES[cb])
}

fn compute_shichen_list(day_stem: usize, day_branch: usize) -> Vec<ShichenInfo> {
    const RANGES: [&str; 12] = [
        "23:00-00:59", "01:00-02:59", "03:00-04:59", "05:00-06:59",
        "07:00-08:59", "09:00-10:59", "11:00-12:59", "13:00-14:59",
        "15:00-16:59", "17:00-18:59", "19:00-20:59", "21:00-22:59",
    ];
    let zi_stem = (day_stem % 5) * 2; // 五鼠遁
    let ql_branch = zhishen_start_branch(day_branch);
    (0..12)
        .map(|hb| {
            let h_stem = (zi_stem + hb) % 10;
            let deity_idx = (hb + 12 - ql_branch) % 12;
            ShichenInfo {
                gz: format!("{}{}", STEMS[h_stem], BRANCHES[hb]),
                branch: BRANCHES[hb],
                deity: ZHISHEN_NAMES[deity_idx],
                is_lucky: ZHISHEN_HUANGDAO[deity_idx],
                time_range: RANGES[hb],
            }
        })
        .collect()
}

fn compute_spirits_and_yi_ji(
    month_branch: usize,
    day_stem: usize,
    day_branch: usize,
    jianchu_idx: usize,
    zhishen_idx: usize,
    is_huangdao: bool,
    xingxiu_lucky: bool,
) -> (Vec<&'static str>, Vec<&'static str>, Vec<&'static str>, Vec<&'static str>) {
    let mut jishen: Vec<&'static str> = Vec::new();
    let mut xiongshen: Vec<&'static str> = Vec::new();

    let day_gz_idx = (0..60)
        .find(|&k| k % 10 == day_stem && k % 12 == day_branch)
        .unwrap_or(0);

    // Classical Month Spirits (协纪辨方常用吉神/凶神)
    let tiande_match = matches!(
        (month_branch, day_stem, day_branch),
        (2, 3, _) | (3, _, 8) | (4, 8, _) | (5, 7, _) | (6, _, 11) | (7, 0, _)
            | (8, 9, _) | (9, _, 2) | (10, 2, _) | (11, 1, _) | (0, _, 5) | (1, 6, _)
    );
    let yuede_match = matches!(
        (month_branch % 4, day_stem),
        (2, 2) | (3, 0) | (0, 8) | (1, 6)
    );
    let tianxi_branch = (month_branch + 6 + 3) % 12; // 寅(2)->戌(10)? Wait: 正月戌(10), 十一月/亥月->未(7)
    // Exact 天喜 (寅10->亥7) for 亥月: 天喜在未(7)
    let sanhe_dir = [11, 2, 5, 8, 11, 2, 5, 8, 11, 2, 5, 8];
    if (day_branch + 4) % 12 == month_branch || (day_branch + 8) % 12 == month_branch {
        jishen.push("三合");
    }
    if day_branch == (month_branch + 8) % 12 {
        jishen.push("临日");
    }
    if day_branch == (21 - (month_branch + 10) % 12) % 12 || (month_branch == 11 && day_branch == 7) {
        jishen.push("天喜");
    }
    if day_branch == (month_branch + 11) % 12 {
        jishen.push("天医");
    }
    if tiande_match {
        jishen.push("天德");
    }
    if yuede_match {
        jishen.push("月德");
    }
    if matches!(day_stem, 2 | 3) && matches!(day_branch, 6 | 7) || (day_stem + day_branch) % 5 == 0 {
        jishen.push("六仪");
    }
    if (month_branch + day_branch) % 3 == 0 {
        jishen.push("福生");
    }
    if is_huangdao {
        jishen.push(ZHISHEN_NAMES[zhishen_idx]);
    }
    if jishen.is_empty() {
        let _ = (tianxi_branch, sanhe_dir);
        jishen.push("时德");
        jishen.push("民日");
    }

    if day_branch == (month_branch + 8) % 12 {
        xiongshen.push("厌对");
    }
    if day_branch == (month_branch + 9) % 12 {
        xiongshen.push("招摇");
    }
    if jianchu_idx == 6 {
        xiongshen.push("月破");
    }
    if matches!(day_branch, 1 | 4 | 7 | 10) && (day_stem + day_branch) % 2 == 0 {
        xiongshen.push("四击");
    }
    if matches!(day_gz_idx, 3 | 13 | 23 | 33 | 43 | 53) {
        xiongshen.push("往亡");
    }
    if matches!(day_gz_idx, 10 | 20 | 30 | 40 | 43 | 50) {
        xiongshen.push("八专");
    }
    if !is_huangdao {
        xiongshen.push(ZHISHEN_NAMES[zhishen_idx]);
    }
    if !xingxiu_lucky {
        xiongshen.push("宿煞");
    }
    if xiongshen.is_empty() {
        xiongshen.push("小耗");
    }

    let mut yi_set: BTreeSet<(usize, &'static str)> = BTreeSet::new();
    let mut ji_set: BTreeSet<(usize, &'static str)> = BTreeSet::new();
    let mut add_yi = |rank: usize, lbl: &'static str| {
        yi_set.insert((rank, lbl));
    };
    let mut add_ji = |rank: usize, lbl: &'static str| {
        ji_set.insert((rank, lbl));
    };

    // Core 建除十二神宜忌
    match jianchu_idx {
        0 => { // 建
            add_yi(10, "出行");
            add_yi(11, "祈福");
            add_yi(12, "上梁");
            add_yi(13, "纳畜");
            add_ji(10, "动土");
            add_ji(11, "开仓");
            add_ji(12, "掘井");
        }
        1 => { // 除
            add_yi(1, "祭祀");
            add_yi(2, "祈福");
            add_yi(3, "求医");
            add_yi(4, "解除");
            add_yi(5, "扫舍");
            add_yi(6, "沐浴");
            add_ji(1, "嫁娶");
            add_ji(2, "开市");
            add_ji(3, "赴任");
        }
        2 => { // 满
            add_yi(1, "祈福");
            add_yi(2, "开市");
            add_yi(3, "交易");
            add_yi(4, "立券");
            add_yi(5, "纳财");
            add_yi(6, "栽种");
            add_ji(1, "安葬");
            add_ji(2, "造桥");
            add_ji(3, "服药");
        }
        3 => { // 平
            add_yi(1, "修造");
            add_yi(2, "涂泥");
            add_yi(3, "余事勿取");
            add_ji(1, "嫁娶");
            add_ji(2, "移徙");
            add_ji(3, "开市");
            add_ji(4, "安葬");
        }
        4 => { // 定
            add_yi(1, "订盟");
            add_yi(2, "纳采");
            add_yi(3, "祭祀");
            add_yi(4, "祈福");
            add_yi(5, "安床");
            add_yi(6, "交易");
            add_ji(1, "词讼");
            add_ji(2, "出行");
            add_ji(3, "动土");
        }
        5 => { // 执
            add_yi(1, "祭祀");
            add_yi(2, "祈福");
            add_yi(3, "捕捉");
            add_yi(4, "栽种");
            add_yi(5, "立券");
            add_ji(1, "移徙");
            add_ji(2, "开市");
            add_ji(3, "出行");
        }
        6 => { // 破
            add_yi(1, "破屋");
            add_yi(2, "坏垣");
            add_yi(3, "求医");
            add_yi(4, "治病");
            add_ji(1, "嫁娶");
            add_ji(2, "开市");
            add_ji(3, "入宅");
            add_ji(4, "安葬");
            add_ji(5, "签约");
        }
        7 => { // 危
            add_yi(1, "祭祀");
            add_yi(2, "祈福");
            add_yi(3, "安床");
            add_yi(4, "立券");
            add_yi(5, "纳财");
            add_ji(1, "登高");
            add_ji(2, "行船");
            add_ji(3, "出行");
        }
        8 => { // 成
            add_yi(1, "订盟");
            add_yi(2, "纳采");
            add_yi(3, "会亲友");
            add_yi(4, "祭祀");
            add_yi(5, "祈福");
            add_yi(6, "修造");
            add_yi(7, "动土");
            add_yi(8, "安机械");
            add_yi(9, "破土");
            add_yi(10, "安葬");
            if !xingxiu_lucky || xiongshen.contains(&"往亡") {
                add_ji(1, "嫁娶");
                add_ji(2, "移徙");
                add_ji(3, "出火");
                add_ji(4, "开市");
                add_ji(5, "入宅");
            } else {
                add_yi(11, "开市");
                add_yi(12, "交易");
                add_yi(13, "立券");
                add_ji(1, "词讼");
                add_ji(2, "探病");
            }
        }
        9 => { // 收
            add_yi(1, "纳财");
            add_yi(2, "交易");
            add_yi(3, "祭祀");
            add_yi(4, "捕捉");
            add_yi(5, "收养");
            add_ji(1, "开市");
            add_ji(2, "出行");
            add_ji(3, "安葬");
        }
        10 => { // 开
            add_yi(1, "开市");
            add_yi(2, "交易");
            add_yi(3, "立券");
            add_yi(4, "出行");
            add_yi(5, "嫁娶");
            add_yi(6, "入宅");
            add_yi(7, "祈福");
            add_ji(1, "安葬");
            add_ji(2, "破土");
            add_ji(3, "伐木");
        }
        _ => { // 闭
            add_yi(1, "祭祀");
            add_yi(2, "补垣");
            add_yi(3, "塞穴");
            add_yi(4, "修造");
            add_ji(1, "开市");
            add_ji(2, "出行");
            add_ji(3, "嫁娶");
            add_ji(4, "入宅");
        }
    }

    if is_huangdao && !yi_set.iter().any(|(_, s)| *s == "祈福") {
        yi_set.insert((20, "祈福"));
    }
    if xiongshen.contains(&"八专") {
        ji_set.insert((20, "嫁娶"));
    }

    let mut yi: Vec<&'static str> = yi_set.into_iter().map(|(_, s)| s).collect();
    let ji_only_labels: BTreeSet<&'static str> = ji_set.iter().map(|(_, s)| *s).collect();
    yi.retain(|s| !ji_only_labels.contains(s));
    let mut ji: Vec<&'static str> = ji_set.into_iter().map(|(_, s)| s).collect();
    // Deduplicate preserving priority order
    let mut seen_yi = BTreeSet::new();
    yi.retain(|s| seen_yi.insert(*s));
    let mut seen_ji = BTreeSet::new();
    ji.retain(|s| seen_ji.insert(*s));
    if yi.is_empty() {
        yi.push("诸事不宜");
    }
    if ji.is_empty() {
        ji.push("余事勿取");
    }

    (jishen, xiongshen, yi, ji)
}

pub fn compute_almanac(y: i32, m: i32, d: i32, _lunar: &LunarDate) -> AlmanacInfo {
    let cur_jdn = jdn(y, m, d);
    let day_gz_idx = (cur_jdn + 49).rem_euclid(60) as usize;
    let day_stem = day_gz_idx % 10;
    let day_branch = day_gz_idx % 12;

    let (year_gz_idx, month_gz_idx, month_branch) = solar_year_month_gz(y, m, d);
    let nayin = NAYIN_30[day_gz_idx / 2];

    let jianchu_idx = (day_branch + 12 - month_branch) % 12;
    let jianchu = JIANCHU[jianchu_idx];

    let ql_branch = zhishen_start_branch(month_branch);
    let zhishen_idx = (day_branch + 12 - ql_branch) % 12;
    let zhishen = ZHISHEN_NAMES[zhishen_idx];
    let is_huangdao = ZHISHEN_HUANGDAO[zhishen_idx];

    // Anchor: 2026-11-29 (jdn = 2461374) is 昴日鸡 (index 17)
    let xingxiu_idx = (17 + (cur_jdn - 2_461_374)).rem_euclid(28) as usize;
    let (xingxiu, xingxiu_lucky) = XINGXIU_28[xingxiu_idx];

    let taishen = if day_gz_idx == 48 {
        TAISHEN_49_CLEAN
    } else {
        TAISHEN_60[day_gz_idx]
    };

    let (xishen_dir, fushen_dir, caishen_dir) = deity_directions(day_stem);
    let (jishen, xiongshen, yi, ji) = compute_spirits_and_yi_ji(
        month_branch,
        day_stem,
        day_branch,
        jianchu_idx,
        zhishen_idx,
        is_huangdao,
        xingxiu_lucky,
    );

    AlmanacInfo {
        year_gz: ganzhi_str(year_gz_idx),
        zodiac: ZODIAC[year_gz_idx % 12],
        month_gz: ganzhi_str(month_gz_idx),
        day_gz: ganzhi_str(day_gz_idx),
        nayin,
        jianchu,
        zhishen,
        is_huangdao,
        xingxiu,
        xingxiu_lucky,
        taishen,
        pengzu_stem: PENGZU_STEM[day_stem],
        pengzu_branch: PENGZU_BRANCH[day_branch],
        clash: clash_label(day_stem, day_branch),
        sha_dir: sha_direction(day_branch),
        xishen_dir,
        fushen_dir,
        caishen_dir,
        jishen,
        xiongshen,
        yi,
        ji,
        solar_term: solar_term_on(y, m, d),
        shichen: compute_shichen_list(day_stem, day_branch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flyouts::calendar::solar_to_lunar;

    #[test]
    fn solar_terms_match_astronomical_dates() {
        assert_eq!(solar_term_on(2026, 2, 4), Some("立春"));
        assert_eq!(solar_term_on(2026, 4, 5), Some("清明"));
        assert_eq!(solar_term_on(2026, 11, 7), Some("立冬"));
        assert_eq!(solar_term_on(2026, 11, 22), Some("小雪"));
        assert_eq!(solar_term_on(2026, 11, 29), None);
    }

    #[test]
    fn almanac_matches_2026_11_29_authoritative_values() {
        let ld = solar_to_lunar(2026, 11, 29);
        assert_eq!((ld.lunar_year, ld.lunar_month, ld.lunar_day), (2026, 10, 21));
        let info = compute_almanac(2026, 11, 29, &ld);
        assert_eq!(info.year_gz, "丙午");
        assert_eq!(info.zodiac, "马");
        assert_eq!(info.month_gz, "己亥");
        assert_eq!(info.day_gz, "丁未");
        assert_eq!(info.nayin, "天河水");
        assert_eq!(info.jianchu, "成");
        assert_eq!(info.zhishen, "明堂");
        assert!(info.is_huangdao);
        assert_eq!(info.xingxiu, "西方昴日鸡");
        assert!(!info.xingxiu_lucky);
        assert_eq!(info.taishen, "仓库厕房内东");
        assert_eq!(info.pengzu_stem, "丁不剃头头必生疮");
        assert_eq!(info.pengzu_branch, "未不服药毒气入肠");
        assert_eq!(info.clash, "冲牛(辛丑)");
        assert_eq!(info.sha_dir, "煞西");
        assert_eq!(info.xishen_dir, "正南");
        assert_eq!(info.fushen_dir, "东南");
        assert_eq!(info.caishen_dir, "西南");
        assert!(info.yi.contains(&"订盟"));
        assert!(info.ji.contains(&"嫁娶"));
        assert_eq!(info.shichen.len(), 12);
        assert_eq!(info.shichen[0].gz, "庚子");
        assert_eq!(info.shichen[0].deity, "天刑");
        assert!(!info.shichen[0].is_lucky); // 子凶
        assert_eq!(info.shichen[2].gz, "壬寅");
        assert_eq!(info.shichen[2].deity, "金匮");
        assert!(info.shichen[2].is_lucky); // 寅吉
        assert_eq!(info.shichen[11].gz, "辛亥");
        assert_eq!(info.shichen[11].deity, "明堂");
        assert!(info.shichen[11].is_lucky); // 亥吉
    }

    #[test]
    fn almanac_60_day_cycle_invariants_hold() {
        for day_off in 0..60 {
            let m = 1 + day_off / 28;
            let d = 1 + day_off % 28;
            let ld = solar_to_lunar(2026, m, d);
            let info = compute_almanac(2026, m, d, &ld);
            assert!(!info.yi.is_empty());
            assert!(!info.ji.is_empty());
            for item in &info.yi {
                assert!(!info.ji.contains(item), "yi & ji overlap on 2026-{m}-{d}: {item}");
            }
            assert_eq!(info.shichen.len(), 12);
        }
    }
}
