use super::*;

#[derive(Clone, Copy)]
pub(super) struct SettingsSearchEntry {
    pub(super) tab: SettingsTab,
    pub(super) icon: &'static str,
    pub(super) title_zh: &'static str,
    pub(super) title_en: &'static str,
    pub(super) desc_zh: &'static str,
    pub(super) desc_en: &'static str,
    pub(super) keywords: &'static str,
    pub(super) scroll_bottom: bool,
}

pub(super) const SETTINGS_SEARCH_INDEX: &[SettingsSearchEntry] = &[
    SettingsSearchEntry {
        tab: SettingsTab::MultiMonitor,
        icon: "\u{E7F4}",
        title_zh: "布局预设与显示器绑定",
        title_en: "Layout presets and display bindings",
        desc_zh: "保存、应用、导入或导出布局，指定当前屏幕组合的预设",
        desc_en: "Save, apply, import or export layouts and assign them to displays",
        keywords: "布局预设 屏幕组合 自动切换 导入 导出 layout preset profile display binding import export",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Tray,
        icon: "\u{E74C}",
        title_zh: "第三方任务栏组件管理",
        title_en: "Third-party taskbar components",
        desc_zh: "查看组件所在的屏幕、挂载状态与失败原因，逐项启用或禁用",
        desc_en: "View each component's display and hosting status or enable and disable management",
        keywords: "第三方 任务栏组件 扩展 管理 Argus 插件 component plugin extension hosting",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Material,
        icon: "\u{E790}",
        title_zh: "背景材质（液态玻璃 / 磨砂 / 云母）",
        title_en: "Backdrop Material (Liquid Glass / Frosted / Mica)",
        desc_zh: "切换液态玻璃、磨砂玻璃、Mica、Mica Alt 与纯色材质",
        desc_en: "Switch Liquid Glass, Frosted Glass, Mica, Mica Alt or Solid",
        keywords: "material liquid glass acrylic frosted mica solid 材质 玻璃 磨砂 云母",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Material,
        icon: "\u{E790}",
        title_zh: "明暗主题（跟随系统 / 深色 / 浅色）",
        title_en: "Color Theme (System / Dark / Light)",
        desc_zh: "调整任务栏、菜单和设置的浅色与深色模式",
        desc_en: "Switch System, Dark, or Light theme",
        keywords: "theme dark light system 主题 深色 浅色 夜间",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Material,
        icon: "\u{E790}",
        title_zh: "透明度与背景模糊强度",
        title_en: "Opacity & Backdrop Blur",
        desc_zh: "调节玻璃通透度、模糊度、着色偏色与边缘高光描边",
        desc_en: "Adjust transparency, blur, glass tint and edge highlight",
        keywords: "opacity blur tint highlight specular 透明 模糊 高光 描边 着色",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Material,
        icon: "\u{E790}",
        title_zh: "浮层面板独立材质设置",
        title_en: "Independent Flyout Material",
        desc_zh: "默认跟随任务栏并增强可读性；开启后可单独调节开始菜单与托盘弹窗材质、透明度及模糊",
        desc_en: "Follows taskbar by default with optical legibility veil; enable to override Start & flyout backdrop",
        keywords: "flyout start menu tray popup backdrop material opacity blur 浮层 弹窗 开始菜单 托盘 独立 透字",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Shape,
        icon: "\u{E8A1}",
        title_zh: "任务栏形态（Win11 全宽 / 悬浮 Dock）",
        title_en: "Bar Style (Win11 Bar / Floating Dock)",
        desc_zh: "切换贴边通栏或 macOS 风格悬浮胶囊 Dock 形态",
        desc_en: "Choose full-width Win11 bar or floating Dock capsule",
        keywords: "dock win11 bar style floating 形态 悬浮 胶囊",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Shape,
        icon: "\u{E8A1}",
        title_zh: "屏幕位置与图标对齐（左 / 中 / 右）",
        title_en: "Screen Edge & Icon Alignment",
        desc_zh: "设置底部或顶部停靠，以及应用图标居中/靠左/靠右排列",
        desc_en: "Bottom or Top edge and Left/Center/Right icon alignment",
        keywords: "edge top bottom align center left right 顶部 底部 对齐 居中",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Shape,
        icon: "\u{E8A1}",
        title_zh: "任务栏高度、图标大小与圆角外边距",
        title_en: "Bar Height, Icon Size & Dock Geometry",
        desc_zh: "调节任务栏高度、图标尺寸、间距、圆角与悬浮边距",
        desc_en: "Configure height, icon size, gap, corner radius and margin",
        keywords: "height size gap radius margin padding 高度 大小 间距 圆角 边距",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Taskbar,
        icon: "\u{E945}",
        title_zh: "悬停波浪放大与弹簧动效",
        title_en: "Dock Magnification & Spring Motion",
        desc_zh: "开启主屏与副屏 Dock 鱼眼放大、弹簧响应速度、回弹幅度与悬停弹跳",
        desc_en: "Primary/secondary Dock magnification, spring response, bounce and hover jump",
        keywords: "zoom magnification spring wave bounce preset secondary 放大 副屏 弹簧 波浪 弹跳",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Taskbar,
        icon: "\u{E945}",
        title_zh: "窗口最小化动画（macOS 神奇效果 / 缩放）",
        title_en: "Window Minimize Animation (Genie / Scale / Suck)",
        desc_zh: "选择系统原生、macOS 神奇 / 缩放 / 吸入效果或极速无动画",
        desc_en: "Pick Native, MacGenie, MacScale, MacSuck or Instant",
        keywords: "genie suck scale window anim minimize 动画 神奇 缩放 吸入 最小化",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Taskbar,
        icon: "\u{E945}",
        title_zh: "任务栏与托盘消息提醒",
        title_en: "Taskbar & Tray Message Alerts",
        desc_zh: "分别设置任务栏消息提醒动效与风格（底光泛晕 / 柔和底板 / 角标红点）及托盘图标提醒",
        desc_en: "Configure taskbar alert motion, visual style (Bottom Glow / Soft Plate / Corner Badge), and tray alerts",
        keywords: "notification attention tray highlight blink breathe breathing bounce glow soft plate badge style 消息 提醒 托盘 底色 高亮 闪烁 呼吸 柔和 跳动 底光 泛晕 底板 角标 红点 风格",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Interaction,
        icon: "\u{E7C4}",
        title_zh: "多窗口应用图标左键行为",
        title_en: "Multi-Window App Left-Click Behavior",
        desc_zh: "设置点击含多个窗口的应用图标时的操作（智能切回+缩略图 / 展开缩略图 / 顺序循环）与 Ctrl 循环",
        desc_en: "Configure grouped multi-window left-click action (smart switch, thumbnails, or cycle)",
        keywords: "multi window left click lbutton group cycle smart toggle thumbnails ctrl 多窗口 应用 左键 分组 智能切回 循环",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Interaction,
        icon: "\u{E962}",
        title_zh: "缩略图悬停延迟",
        title_en: "Thumbnail Hover Delay",
        desc_zh: "调整窗口缩略图弹出前的等待时间，设置悬停预览和 Aero Peek",
        desc_en: "Adjust when window thumbnails appear, and configure hover preview and Aero Peek",
        keywords: "thumbnail preview peek hover delay interaction 缩略图 预览 延迟 交互",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Interaction,
        icon: "\u{E962}",
        title_zh: "鼠标中键行为（任务栏 / 缩略图 / 音量）",
        title_en: "Middle-Click Behavior (Bar / Thumbnails / Volume)",
        desc_zh: "设置中键应用图标（新开/关闭/最小化还原）、中键关缩略图与中键静音",
        desc_en: "Configure middle-click on app icons, thumbnail close and mute",
        keywords: "middle click mbutton close launch mute interaction 鼠标中键 中键 新建 关闭 静音 交互",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Interaction,
        icon: "\u{E25B}",
        title_zh: "结束任务确认提示",
        title_en: "End Task Confirmation Prompt",
        desc_zh: "设置右键点击「结束任务」强制终止进程前是否弹出确认提示",
        desc_en: "Choose whether right-clicking End task asks for confirmation before terminating processes",
        keywords: "end task kill terminate process confirm prompt dialog right click 结束任务 强制结束 进程 确认 提示 弹窗 右键",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::StartMenu,
        icon: "\u{E71D}",
        title_zh: "开始菜单排版、最近使用、固定网格与底栏入口",
        title_en: "Start Menu Layout, Recent Items & Pinned Grid",
        desc_zh: "切换紧凑/标准/大屏排版、最近使用区、底栏文件夹以及固定列数行数",
        desc_en: "Configure Start menu size, Recent items, footer shortcuts and grid",
        keywords: "start menu layout compact standard spacious recent grid cols rows 开始 排版 最近使用 网格 行数 列数 底栏",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::StartMenu,
        icon: "\u{E71D}",
        title_zh: "显示搜索按钮与任务视图按钮",
        title_en: "Search & Task View Bar Buttons",
        desc_zh: "控制任务栏上是否显示搜索与多桌面任务视图入口图标",
        desc_en: "Show or hide Search and Task View buttons on taskbar",
        keywords: "search task view button bar 搜索 任务视图 按钮",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Tray,
        icon: "\u{E70E}",
        title_zh: "托盘溢出面板布局、列数与滚动",
        title_en: "Tray Overflow Layout, Count & Scroll",
        desc_zh: "配置系统托盘图标间距、溢出面板行列数与滚轮滚动",
        desc_en: "Configure tray icon spacing, overflow grid count and scroll",
        keywords: "tray overflow icon gap scroll 托盘 溢出 图标 间距 滚动",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::QuickSettings,
        icon: "\u{E767}",
        title_zh: "状态栏显示项与滚轮调节音量",
        title_en: "Status Bar Icons & Scroll-Wheel Volume",
        desc_zh: "控制右下角状态胶囊中的 WLAN、蓝牙、音量、电池显示及滚轮调音量开关",
        desc_en: "Toggle WLAN, Bluetooth, volume, battery status icons and wheel volume control",
        keywords: "status bar capsule wifi bluetooth volume battery scroll wheel quick settings 状态栏 胶囊 显示项 网络 蓝牙 音量 电池 滚轮 滚动 调节音量 快捷控制",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::QuickSettings,
        icon: "\u{E713}",
        title_zh: "快捷控制中心磁贴排序与显示",
        title_en: "Quick Settings Tiles",
        desc_zh: "自定义 WLAN、蓝牙、夜间模式、投屏、电源模式等快捷开关",
        desc_en: "Toggle tiles in Quick Settings flyout and DDC/CI brightness",
        keywords: "quick settings wifi bluetooth brightness tiles 快捷控制 磁贴 亮度 夜间模式",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Clock,
        icon: "\u{E823}",
        title_zh: "时钟单行排版、日期格式、日历尺寸与表盘农历",
        title_en: "Clock Layout, Calendar Size, Analog Dial & Lunar",
        desc_zh: "自定义时间日期是否显示与单行排版、日历面板尺寸与表盘",
        desc_en: "Customize single-line clock, date toggle, calendar size and analog dial",
        keywords: "clock date time single line calendar layout compact expanded header analog lunar 时间 日期 单行 表盘 日历 排版 紧凑 农历",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Notifications,
        icon: "\u{EA8F}",
        title_zh: "悬浮弹窗主题样式、灵动岛与验证码复制",
        title_en: "Banner Theme, Dynamic Island & Custom Style",
        desc_zh: "切换 Fluent 液态玻璃 / 灵动岛 / 极简药丸预设、弹出位置与屏幕、莫奈取色、OTP 验证码复制及桌面试看",
        desc_en: "Customize Fluent Glass, Dynamic Island or Compact Pill banners, position, Monet colors, OTP copy & live desktop preview",
        keywords: "notification toast island dynamic banner theme monet color otp copy squircle preview 通知 弹窗 灵动岛 主题 自定义 莫奈 取色 验证码 样式 桌面试看",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Notifications,
        icon: "\u{E708}",
        title_zh: "系统通知接管、拦截方式、提示音预设与通知中心",
        title_en: "Takeover Interception, Sound Presets, DND & Notification Center",
        desc_zh: "配置系统弹窗接管、专注助手/高DPI隐藏、全屏副屏避让、内置提示音与自定义 WAV、勿扰、角标及历史条数",
        desc_en: "Configure toast takeover, Focus Assist / high-DPI hide, fullscreen redirect, sound presets or custom WAV, DND, badge & history",
        keywords: "notification takeover dnd center badge width group image history sound chime wav custom preset fullscreen redirect other screen hdr miui animal nature bird droplet pebble rainforest savanna australia arctic 通知 接管 拦截 专注助手 勿扰 角标 提示音 音效 自定义 试听 全屏 副屏 避让 面板 宽度 分组 历史 动物 自然 宿鸟流萤 水滴 卵石 雨林 草原 澳洲 极地 树蛙 白鲸 笑翠鸟",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Monitor,
        icon: "\u{E9D9}",
        title_zh: "任务栏性能监控（样式 / 指标排序 / 功耗与曲线）",
        title_en: "Performance Monitor (Styles, Order & Curves)",
        desc_zh: "支持两行并列 / 实时曲线 / 圆角胶囊 / 大字数值与 17 项硬件指标拖拽排序",
        desc_en: "Labels, Curves, Capsules & Figures styles with drag-reordered metrics and amber alerts",
        keywords: "monitor cpu gpu power temp vram fan mem ram disk net uptime curve figure capsule alert 监控 性能 硬件 功耗 温度 频率 显存 风扇 网速 内存 磁盘 曲线 胶囊 大字 预警",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Ime,
        icon: "\u{E775}",
        title_zh: "输入法管理、重启输入法与语言栏",
        title_en: "IME Manager, Restart IME & Language Bar",
        desc_zh: "独立控制启用状态与 Win+Space 显示、重启卡死的输入法/系统输入服务、设置默认输入法",
        desc_en: "Separate enable vs Win+Space visibility, restart stuck IMEs or ctfmon, and set default IME",
        keywords: "ime input method default override langbar restart ctfmon win+space hide 默认 输入法 语言栏 启用 禁用 重启 隐藏",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Ime,
        icon: "\u{E8AB}",
        title_zh: "Win+Space 输入法切换顺序与显示",
        title_en: "Win+Space Input Method Order & Visibility",
        desc_zh: "固定输入法切换顺序，单独控制是否在 Win+Space 切换面板中显示",
        desc_en: "Keep a fixed Win+Space order and toggle per-IME visibility in Win+Space",
        keywords: "ime order win space sort sequence drag hide show 输入法 顺序 排序 固定 切换 拖动 隐藏 显示",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::AutoHide,
        icon: "\u{E740}",
        title_zh: "全屏避让、智能避让、游戏模式与远控兼容",
        title_en: "Auto-Hide, Smart Dodge, Game Mode & Remote Compat",
        desc_zh: "配置窗口遮挡智能避让、最大化外观切换、全屏暂停键盘钩子与 RDP/RustDesk/UU 远控兼容",
        desc_en: "Smart window dodge, maximized bar appearance, fullscreen game hook suspension and remote session fallback",
        keywords: "autohide auto hide dodge maximized fullscreen game hook remote rdp rustdesk uuremote todesk edge trigger delay exclude 自动隐藏 智能避让 遮挡 最大化 全屏 游戏 钩子 远控 远程",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::MultiMonitor,
        icon: "\u{E7F4}",
        title_zh: "多显示器模式与组件分布规则",
        title_en: "Multi-Monitor & Component Scopes",
        desc_zh: "设置所有屏幕/仅主屏、窗口归属策略与各组件显示屏幕",
        desc_en: "Per-monitor bar mode, window scope and per-component display rules",
        keywords: "monitor display multi screen scope overflow 多显示器 主屏 副屏 组件分布",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Hotkeys,
        icon: "\u{E765}",
        title_zh: "原生面板替换与系统快捷键接管",
        title_en: "Native Replacement & Hotkeys",
        desc_zh: "管理 Win / Win+S / Win+Tab / Win+A / Win+N / Win+Space 及自定义热键",
        desc_en: "Manage Win, Win+S, Win+Tab, Win+A, Win+N, Win+Space & custom keys",
        keywords: "hotkey shortcut win+a win+s win+n win+tab win+space replace 快捷键 热键 接管 替换 输入法切换",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Hotkeys,
        icon: "\u{E7BA}",
        title_zh: "紧急恢复原生任务栏快捷键 (Ctrl+Alt+Shift+R)",
        title_en: "Emergency Native Restore Hotkey",
        desc_zh: "开关随时一键退出 Batten 并还原原生任务栏的安全热键",
        desc_en: "Toggle Ctrl+Alt+Shift+R safety hotkey",
        keywords: "emergency restore ctrl alt shift r 紧急 恢复 原生",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::System,
        icon: "\u{E770}",
        title_zh: "界面语言、管理员权限与开机自启",
        title_en: "Language, Admin Privilege & Autostart",
        desc_zh: "切换中文/English、提权、隐藏原生任务栏与开机启动",
        desc_en: "Switch UI language, elevation, hide native bar and autostart",
        keywords: "language chinese english admin uipi autostart hide native 语言 管理员 开机自启 隐藏原生",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::System,
        icon: "\u{E8A1}",
        title_zh: "界面排布密度与留白",
        title_en: "Layout Density & Spacing",
        desc_zh: "切换紧凑、舒适或宽松的设置界面导航与卡片间距",
        desc_en: "Adjust compact, comfortable or spacious navigation and card spacing",
        keywords: "layout density spacing compact comfortable spacious 界面排布密度 间距 宽松 紧凑 舒适 布局",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::System,
        icon: "\u{E777}",
        title_zh: "恢复默认设置、重启与退出 Batten",
        title_en: "Reset Defaults, Restart & Exit",
        desc_zh: "重置配置默认值、热重启应用或退出并恢复原生任务栏",
        desc_en: "Reset to defaults, hot-restart app or restore native taskbar",
        keywords: "reset defaults restart exit restore 恢复默认 重启 退出",
        scroll_bottom: true,
    },
    SettingsSearchEntry {
        tab: SettingsTab::Updates,
        icon: "\u{E895}",
        title_zh: "检查更新、应用内自更新与加速代理",
        title_en: "In-App Self-Update, Channel & Proxy",
        desc_zh: "自动检查、在线下载替换、本地安装包自更新、通道与加速代理",
        desc_en: "Auto-check, in-app self-update, local .exe update, channel and proxy",
        keywords: "update check release channel beta stable route proxy gh-proxy self-update local 更新 检查 自更新 本地更新 替换 安装包 通道 代理 线路",
        scroll_bottom: false,
    },
    SettingsSearchEntry {
        tab: SettingsTab::About,
        icon: "\u{E946}",
        title_zh: "关于、诊断信息、许可证与日志目录",
        title_en: "About, Diagnostics, License & Logs",
        desc_zh: "复制环境诊断信息、查看更新内容/MIT 许可证与打开配置日志文件夹",
        desc_en: "Copy diagnostics, view changelog/MIT license and open config logs",
        keywords: "about github diagnostics license thirdparty logs config 关于 诊断 许可证 日志 目录",
        scroll_bottom: false,
    },
];

impl SettingsWindow {
    pub(super) fn tab_display_name(tab: SettingsTab, s: &Strings) -> &'static str {
        match tab {
            SettingsTab::Material => s.tab_material,
            SettingsTab::Shape => s.tab_shape,
            SettingsTab::Taskbar => s.tab_taskbar,
            SettingsTab::StartMenu => s.tab_start_menu,
            SettingsTab::Tray => s.tab_tray_nav,
            SettingsTab::QuickSettings => s.tab_quick_settings,
            SettingsTab::Clock => s.tab_clock,
            SettingsTab::Notifications => s.tab_notifications,
            SettingsTab::Monitor => s.tab_monitor,
            SettingsTab::Ime => s.tab_ime,
            SettingsTab::Interaction => s.tab_interaction,
            SettingsTab::AutoHide => s.tab_autohide,
            SettingsTab::MultiMonitor => s.tab_displays,
            SettingsTab::Hotkeys => s.tab_hotkeys,
            SettingsTab::System => s.tab_system,
            SettingsTab::Updates => s.tab_updates,
            SettingsTab::About => s.tab_about,
        }
    }

    pub(super) fn pinyin_initials_str(text: &str) -> String {
        let mut out = String::new();
        for ch in text.chars() {
            if ch.is_ascii_alphanumeric() {
                out.push(ch.to_ascii_lowercase());
            } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
                let mut buf = [0u8; 4];
                let s_ch = ch.encode_utf8(&mut buf);
                let ini = pinyin_initial(s_ch).to_ascii_lowercase();
                if ini.is_ascii_alphabetic() {
                    out.push(ini);
                }
            }
        }
        out
    }

    pub(super) fn search_settings_entries(query: &str, lang: Lang) -> Vec<usize> {
        let trimmed = query.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.is_empty() {
            return Vec::new();
        }
        struct PreparedSearchEntry {
            pri_zh: String,
            pri_en: String,
            desc_zh: String,
            desc_en: String,
            kw: String,
            tab_zh: String,
            tab_en: String,
            py_title: String,
            py_desc: String,
            py_tab: String,
        }
        static PREPARED: std::sync::OnceLock<Vec<PreparedSearchEntry>> = std::sync::OnceLock::new();
        let prepared = PREPARED.get_or_init(|| {
            let s_zh = strings(Lang::ZhCn);
            let s_en = strings(Lang::EnUs);
            SETTINGS_SEARCH_INDEX
                .iter()
                .map(|entry| {
                    let tab_zh_raw = Self::tab_display_name(entry.tab, s_zh);
                    PreparedSearchEntry {
                        pri_zh: entry.title_zh.to_ascii_lowercase(),
                        pri_en: entry.title_en.to_ascii_lowercase(),
                        desc_zh: entry.desc_zh.to_ascii_lowercase(),
                        desc_en: entry.desc_en.to_ascii_lowercase(),
                        kw: entry.keywords.to_ascii_lowercase(),
                        tab_zh: tab_zh_raw.to_ascii_lowercase(),
                        tab_en: Self::tab_display_name(entry.tab, s_en).to_ascii_lowercase(),
                        py_title: Self::pinyin_initials_str(entry.title_zh),
                        py_desc: Self::pinyin_initials_str(entry.desc_zh),
                        py_tab: Self::pinyin_initials_str(tab_zh_raw),
                    }
                })
                .collect()
        });
        thread_local! {
            static LAST_QUERY: std::cell::RefCell<Option<(String, u8, Vec<usize>)>> =
                const { std::cell::RefCell::new(None) };
        }
        let lang_key = lang as u8;
        if let Some(hit) = LAST_QUERY.with(|cell| {
            cell.borrow()
                .as_ref()
                .filter(|(q, l, _)| *l == lang_key && *q == trimmed)
                .map(|(_, _, res)| res.clone())
        }) {
            return hit;
        }
        let mut scored: Vec<(i32, usize)> = Vec::new();
        for (idx, p) in prepared.iter().enumerate() {
            let (pri, sec, tab_loc) = if lang == Lang::ZhCn {
                (p.pri_zh.as_str(), p.pri_en.as_str(), p.tab_zh.as_str())
            } else {
                (p.pri_en.as_str(), p.pri_zh.as_str(), p.tab_en.as_str())
            };
            let desc_zh = p.desc_zh.as_str();
            let desc_en = p.desc_en.as_str();
            let kw = p.kw.as_str();
            let tab_zh = p.tab_zh.as_str();
            let tab_en = p.tab_en.as_str();
            let py_title = p.py_title.as_str();
            let py_desc = p.py_desc.as_str();
            let py_tab = p.py_tab.as_str();

            let mut total_score = 0i32;
            let mut all_matched = true;
            for tok in &tokens {
                let mut ts = 0i32;
                if pri == *tok {
                    ts = ts.max(120);
                } else if pri.starts_with(tok) {
                    ts = ts.max(95);
                } else if pri.contains(tok) {
                    ts = ts.max(80);
                }
                if sec == *tok {
                    ts = ts.max(100);
                } else if sec.starts_with(tok) {
                    ts = ts.max(75);
                } else if sec.contains(tok) {
                    ts = ts.max(60);
                }
                if tab_loc.contains(tok) || tab_zh.contains(tok) || tab_en.contains(tok) {
                    ts = ts.max(55);
                }
                if py_title.starts_with(tok) {
                    ts = ts.max(70);
                } else if py_title.contains(tok) {
                    ts = ts.max(55);
                }
                if py_tab.contains(tok) {
                    ts = ts.max(45);
                }
                if kw.contains(tok) {
                    ts = ts.max(50);
                }
                if desc_zh.contains(tok) || desc_en.contains(tok) {
                    ts = ts.max(35);
                }
                if py_desc.contains(tok) {
                    ts = ts.max(25);
                }
                if ts == 0 {
                    all_matched = false;
                    break;
                }
                total_score += ts;
            }
            if all_matched {
                scored.push((total_score, idx));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.truncate(8);
        let result: Vec<usize> = scored.into_iter().map(|(_, idx)| idx).collect();
        LAST_QUERY.with(|cell| {
            *cell.borrow_mut() = Some((trimmed, lang_key, result.clone()));
        });
        result
    }

    pub(super) fn apply_search_jump(
        &mut self,
        tab: SettingsTab,
        title: String,
        scroll_bottom: bool,
        engine: &RenderEngine,
        cfg: &Config,
    ) {
        self.leave_manager();
        self.tab = tab;
        self.open_combo = None;
        self.info_modal = None;
        self.reorder_drag = None;
        self.modal_scroll_y = 0.0;
        self.search_focused = false;
        self.hovered = None;
        self.detail_zoom = None;
        self.preview_cursor_x = None;
        self.preview_hover_slot = None;
        self.center_scroll_y = 0.0;
        self.inspector_scroll_y = 0.0;
        if tab == SettingsTab::AutoHide {
            self.running_exes = crate::native::list_running_app_exes();
        } else if tab == SettingsTab::MultiMonitor || tab == SettingsTab::Shape || tab == SettingsTab::About {
            self.monitors_cache = enumerate_monitors();
        } else if tab == SettingsTab::Ime {
            self.refresh_ime_profiles_cache(cfg);
            self.ime_feedback = None;
        }
        if tab == SettingsTab::Notifications {
            self.notif_sub_tab = if scroll_bottom {
                NotifSubTab::Center
            } else {
                NotifSubTab::Banner
            };
        }
        if self.live_panel_preview != self.live_preview_kind_for() {
            self.live_panel_preview = None;
        }
        self.ui_anim.trigger_page_enter(cfg.animations_enabled);
        if cfg.animations_enabled {
            self.ensure_anim_timer();
        }
        if tab == SettingsTab::Updates {
            self.maybe_auto_check_updates(cfg);
        }
        self.search_jump_banner = Some((title, Instant::now() + std::time::Duration::from_secs(3)));
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_FLASH, 3100, None);
            }
        }
        self.pending_scroll_bottom = scroll_bottom && tab != SettingsTab::Notifications;
        if self.visible {
            self.render_and_present(engine, cfg);
            if self.pending_scroll_bottom {
                self.pending_scroll_bottom = false;
                self.center_scroll_y = self.center_content_h;
                self.inspector_scroll_y = self.inspector_content_h;
                if self.center_scroll_y > 0.5 || self.inspector_scroll_y > 0.5 {
                    self.render_and_present(engine, cfg);
                }
            }
        } else {
            self.pending_scroll_bottom = false;
        }
    }
}
