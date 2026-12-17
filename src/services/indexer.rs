use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Globalization::WideCharToMultiByte;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::native::{to_wide, WM_APP_INDEX_UPDATED};

static APPS_REFRESH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static APPS_REFRESH_PENDING: AtomicBool = AtomicBool::new(false);
static LAST_APPS_SCAN_SECS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    App,
    File,
    Folder,
    Setting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchEntry {
    pub name: String,
    pub subtitle: String,
    pub path: PathBuf,
    pub kind: EntryKind,
    pub initial: char,
    pub installed_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentEntry {
    pub name: String,
    pub subtitle: String,
    pub path: PathBuf,
    pub is_app: bool,
    pub modified_secs: u64,
}

#[derive(Debug, Clone, Default)]
pub struct IndexStore {
    pub apps: Arc<[SearchEntry]>,
    pub files: Arc<[SearchEntry]>,
    pub settings: Arc<[SearchEntry]>,
    pub recent: Arc<[RecentEntry]>,
    pub generation: u64,
}

impl IndexStore {
    #[allow(dead_code)]
    pub fn with_builtin_settings() -> Self {
        Self {
            settings: builtin_windows_settings().into(),
            ..Default::default()
        }
    }
}

/// Maps a single character to its uppercase A–Z Pinyin/ASCII initial, if alphabetic or CJK.
pub fn pinyin_char_initial(ch: char) -> Option<char> {
    if ch.is_ascii_alphabetic() {
        return Some(ch.to_ascii_uppercase());
    }
    if !('\u{4E00}'..='\u{9FFF}').contains(&ch) {
        return None;
    }

    // Convert single UTF-16 char to CP936 (GBK/GB2312) using Windows kernel32
    let utf16 = [ch as u16];
    let mut mb = [0u8; 4];
    let len = unsafe { WideCharToMultiByte(936, 0, &utf16, Some(&mut mb), None, None) };
    if len == 2 && mb[0] >= 0xB0 && mb[1] >= 0xA1 {
        let code = ((mb[0] as u16) << 8) | (mb[1] as u16);
        // Standard 23 GB2312 Level-1 Pinyin boundary codes (note: no I/U/V initials in Pinyin)
        const BOUNDARIES: [(u16, char); 23] = [
            (0xB0A1, 'A'),
            (0xB0C5, 'B'),
            (0xB2C1, 'C'),
            (0xB4EE, 'D'),
            (0xB6EA, 'E'),
            (0xB7A2, 'F'),
            (0xB8C1, 'G'),
            (0xB9FE, 'H'),
            (0xBBF7, 'J'),
            (0xBFA6, 'K'),
            (0xC0AC, 'L'),
            (0xC2E8, 'M'),
            (0xC4C3, 'N'),
            (0xC5B6, 'O'),
            (0xC5BE, 'P'),
            (0xC6DA, 'Q'),
            (0xC8BB, 'R'),
            (0xC8F6, 'S'),
            (0xCBFA, 'T'),
            (0xCDDA, 'W'),
            (0xCEF4, 'X'),
            (0xD1B9, 'Y'),
            (0xD4D1, 'Z'),
        ];
        if code <= 0xD7F9 {
            let mut matched = 'A';
            for &(bound, letter) in &BOUNDARIES {
                if code >= bound {
                    matched = letter;
                } else {
                    break;
                }
            }
            return Some(matched);
        }
    }
    None
}

/// Maps the first character of an application name to an A–Z / # index letter,
/// supporting full GB2312 Level-1 Chinese Pinyin initials via Windows CP936.
pub fn pinyin_initial(name: &str) -> char {
    let Some(ch) = name.trim().chars().next() else {
        return '#';
    };
    pinyin_char_initial(ch).unwrap_or('#')
}

/// Produces lowercase `(acronyms_only, mixed_cjk_initials_and_ascii)` representations
/// so queries like `"wx"`, `"txqq"`, `"vsc"`, or `"wyyyy"` match CJK and multi-word targets.
pub fn pinyin_initials_variants(text: &str) -> (String, String) {
    let mut acronyms = String::new();
    let mut mixed = String::new();
    let mut prev_sep = true;
    let mut prev_lower = false;
    for ch in text.chars() {
        if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
            if let Some(init) = pinyin_char_initial(ch) {
                let lo = init.to_ascii_lowercase();
                acronyms.push(lo);
                mixed.push(lo);
            }
            prev_sep = true;
            prev_lower = false;
        } else if ch.is_ascii_alphanumeric() {
            let lo = ch.to_ascii_lowercase();
            let is_boundary = prev_sep || (prev_lower && ch.is_ascii_uppercase());
            if is_boundary {
                acronyms.push(lo);
            }
            mixed.push(lo);
            prev_sep = false;
            prev_lower = ch.is_ascii_lowercase();
        } else {
            prev_sep = true;
            prev_lower = false;
        }
    }
    (acronyms, mixed)
}

pub fn current_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn filetime_to_unix_secs(ft: FILETIME) -> u64 {
    const WINDOWS_TO_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;
    let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    if ticks > WINDOWS_TO_UNIX_EPOCH_TICKS {
        (ticks - WINDOWS_TO_UNIX_EPOCH_TICKS) / 10_000_000
    } else {
        0
    }
}

pub fn package_full_name_to_family_lower(full_name: &str) -> Option<String> {
    let mut it = full_name.rsplitn(5, '_');
    let publisher_id = it.next()?;
    let _res = it.next()?;
    let _arch = it.next()?;
    let _ver = it.next()?;
    let pkg_name = it.next()?;
    if pkg_name.is_empty() || publisher_id.is_empty() {
        return None;
    }
    Some(format!("{pkg_name}_{publisher_id}").to_ascii_lowercase())
}

pub fn is_recently_added_app(installed_secs: u64, now_secs: u64, within_days: u32) -> bool {
    installed_secs > 0
        && installed_secs <= now_secs.saturating_add(300)
        && now_secs.saturating_sub(installed_secs) <= (within_days.clamp(1, 30) as u64) * 86_400
}

pub fn format_installed_age(installed_secs: u64, now_secs: u64, is_zh: bool) -> String {
    let age = now_secs.saturating_sub(installed_secs);
    if age < 86_400 {
        if is_zh { "今天安装".to_string() } else { "Installed today".to_string() }
    } else if age < 172_800 {
        if is_zh { "昨天安装".to_string() } else { "Installed yesterday".to_string() }
    } else {
        let days = age / 86_400;
        if is_zh {
            format!("{days} 天前安装")
        } else {
            format!("Installed {days}d ago")
        }
    }
}

fn collect_uwp_install_timestamps() -> HashMap<String, u64> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY_CURRENT_USER, KEY_READ,
    };

    let mut out = HashMap::new();
    let sub_w = to_wide(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
    );
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_ok() {
            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 260];
                let mut name_len = name_buf.len() as u32;
                let mut last_write = FILETIME::default();
                let res = RegEnumKeyExW(
                    hkey,
                    idx,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    PWSTR::null(),
                    None,
                    Some(&mut last_write),
                );
                if res.is_err() {
                    break;
                }
                idx += 1;
                let sub = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let secs = filetime_to_unix_secs(last_write);
                if secs > 0 {
                    if let Some(pfn_lower) = package_full_name_to_family_lower(&sub) {
                        out.entry(pfn_lower)
                            .and_modify(|cur| {
                                if secs > *cur {
                                    *cur = secs;
                                }
                            })
                            .or_insert(secs);
                    }
                }
            }
            let _ = RegCloseKey(hkey);
        }
    }
    out
}

fn resolve_uwp_install_secs(
    aumid: &str,
    uwp_ts: &HashMap<String, u64>,
    local_packages_dir: Option<&Path>,
) -> u64 {
    let Some((pfn, _)) = aumid.split_once('!') else {
        return 0;
    };
    let pfn_trimmed = pfn.trim();
    if pfn_trimmed.is_empty() {
        return 0;
    }
    let reg_secs = uwp_ts.get(&pfn_trimmed.to_ascii_lowercase()).copied().unwrap_or(0);
    let dir_created_secs = local_packages_dir
        .and_then(|base| {
            let p = base.join(pfn_trimmed);
            fs::metadata(&p).ok()?.created().ok()
        })
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match (reg_secs, dir_created_secs) {
        (0, d) => d,
        (r, 0) => r,
        (r, d) => r.min(d),
    }
}

impl IndexStore {
    pub(crate) fn update_apps_and_recent(
        &mut self,
        apps: Vec<SearchEntry>,
        recent: Vec<RecentEntry>,
    ) -> bool {
        let mut changed = false;
        if self.apps.as_ref() != apps.as_slice() {
            self.apps = apps.into();
            changed = true;
        }
        if self.recent.as_ref() != recent.as_slice() {
            self.recent = recent.into();
            changed = true;
        }
        if changed {
            self.generation = self.generation.wrapping_add(1);
        }
        changed
    }

    pub(crate) fn update_files(&mut self, files: Vec<SearchEntry>) -> bool {
        if self.files.as_ref() == files.as_slice() {
            return false;
        }
        self.files = files.into();
        self.generation = self.generation.wrapping_add(1);
        true
    }

    pub fn start_background(notify_hwnd: Option<HWND>) -> Arc<Mutex<Self>> {
        let store = Arc::new(Mutex::new(Self::with_builtin_settings()));
        let bg = Arc::clone(&store);
        let watcher_store = Arc::clone(&store);
        let raw = notify_hwnd.map(|h| h.0 as isize).unwrap_or(0);

        std::thread::Builder::new()
            .name("batten-indexer".into())
            .spawn(move || {
                let apps = scan_start_menu_apps();
                let recent = scan_recent_items(12);
                LAST_APPS_SCAN_SECS.store(current_unix_secs(), Ordering::Relaxed);
                let changed = bg
                    .lock()
                    .map(|mut g| g.update_apps_and_recent(apps, recent))
                    .unwrap_or(false);
                if changed && raw != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(raw as *mut _), WM_APP_INDEX_UPDATED, WPARAM(0), LPARAM(0));
                    }
                }
                let files = scan_user_files();
                let files_changed = bg
                    .lock()
                    .map(|mut g| g.update_files(files))
                    .unwrap_or(false);
                if files_changed && raw != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(raw as *mut _), WM_APP_INDEX_UPDATED, WPARAM(0), LPARAM(0));
                    }
                }
                start_apps_change_watcher(watcher_store, raw);
            })
            .ok();

        store
    }

    pub fn trigger_apps_refresh(store: &Arc<Mutex<Self>>, notify_hwnd: Option<HWND>) {
        APPS_REFRESH_PENDING.store(true, Ordering::Release);
        if APPS_REFRESH_IN_FLIGHT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let bg = Arc::clone(store);
        let raw = notify_hwnd.map(|h| h.0 as isize).unwrap_or(0);
        if std::thread::Builder::new()
            .name("batten-index-refresh".into())
            .spawn(move || {
                loop {
                    APPS_REFRESH_PENDING.store(false, Ordering::Release);
                    let apps = scan_start_menu_apps();
                    let recent = scan_recent_items(12);
                    LAST_APPS_SCAN_SECS.store(current_unix_secs(), Ordering::Relaxed);
                    let changed = bg
                        .lock()
                        .map(|mut g| g.update_apps_and_recent(apps, recent))
                        .unwrap_or(false);
                    if changed && raw != 0 {
                        unsafe {
                            let _ = PostMessageW(HWND(raw as *mut _), WM_APP_INDEX_UPDATED, WPARAM(0), LPARAM(0));
                        }
                    }
                    if !APPS_REFRESH_PENDING.load(Ordering::Acquire) {
                        APPS_REFRESH_IN_FLIGHT.store(false, Ordering::Release);
                        if APPS_REFRESH_PENDING.load(Ordering::Acquire)
                            && APPS_REFRESH_IN_FLIGHT
                                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                                .is_ok()
                        {
                            continue;
                        }
                        break;
                    }
                }
            })
            .is_err()
        {
            APPS_REFRESH_PENDING.store(false, Ordering::Release);
            APPS_REFRESH_IN_FLIGHT.store(false, Ordering::Release);
        }
    }

    pub fn maybe_refresh_if_stale(
        store: &Arc<Mutex<Self>>,
        notify_hwnd: Option<HWND>,
        min_interval_secs: u64,
    ) {
        let last = LAST_APPS_SCAN_SECS.load(Ordering::Relaxed);
        if last == 0 {
            return;
        }
        if current_unix_secs().saturating_sub(last) >= min_interval_secs {
            Self::trigger_apps_refresh(store, notify_hwnd);
        }
    }

    pub fn recently_added_apps(&self, now_secs: u64, within_days: u32, limit: usize) -> Vec<SearchEntry> {
        let mut recent: Vec<SearchEntry> = self
            .apps
            .iter()
            .filter(|a| is_recently_added_app(a.installed_secs, now_secs, within_days))
            .cloned()
            .collect();
        recent.sort_by(|a, b| {
            b.installed_secs
                .cmp(&a.installed_secs)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        recent.truncate(limit);
        recent
    }

    pub fn search(&self, query: &str, max_results: usize) -> Vec<SearchEntry> {
        if max_results == 0 {
            return Vec::new();
        }
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.apps.iter().take(max_results).cloned().collect();
        }
        let mut scored = Vec::new();
        for (position, entry) in self
            .apps
            .iter()
            .chain(self.settings.iter())
            .chain(self.files.iter())
            .enumerate()
        {
            let name_score = fuzzy_score(&entry.name, &q);
            let sub_score = if entry.kind == EntryKind::Setting {
                score_setting_keywords(&entry.subtitle, &q).map(|s| s - 20)
            } else {
                None
            };
            if let Some(s) = match (name_score, sub_score) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            } {
                let bonus = match entry.kind {
                    EntryKind::App => 25,
                    EntryKind::Setting => 15,
                    EntryKind::File | EntryKind::Folder => 0,
                };
                scored.push((s + bonus, entry.name.len(), position, entry));
            }
        }
        let rank = |a: &(i32, usize, usize, &SearchEntry), b: &(i32, usize, usize, &SearchEntry)| {
            b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2))
        };
        if scored.len() > max_results {
            scored.select_nth_unstable_by(max_results, rank);
            scored.truncate(max_results);
        }
        scored.sort_unstable_by(rank);
        scored.into_iter().map(|(_, _, _, entry)| entry.clone()).collect()
    }

    pub fn search_with_live_sources(&self, query: &str, max_results: usize) -> Vec<SearchEntry> {
        if max_results == 0 {
            return Vec::new();
        }
        let q = query.trim();
        let mut results = self.search(q, max_results);
        if cfg!(test) || q.chars().count() < 2 {
            return results;
        }
        let live_files = query_everything_ipc(q, max_results);
        if live_files.is_empty() {
            return results;
        }
        let mut seen: HashSet<String> = results
            .iter()
            .map(|e| e.path.to_string_lossy().to_ascii_lowercase())
            .collect();
        // Keep high-priority Apps and Settings first, then interleave Everything files ahead of deep shallow misses.
        let mut merged: Vec<SearchEntry> = results
            .drain(..)
            .filter(|e| matches!(e.kind, EntryKind::App | EntryKind::Setting))
            .collect();
        for item in live_files {
            if merged.len() >= max_results {
                break;
            }
            let key = item.path.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                merged.push(item);
            }
        }
        if merged.len() < max_results {
            // Re-run local search to append shallow files if Everything returned fewer than remaining budget.
            for item in self.search(q, max_results) {
                if merged.len() >= max_results {
                    break;
                }
                if matches!(item.kind, EntryKind::File | EntryKind::Folder) {
                    let key = item.path.to_string_lossy().to_ascii_lowercase();
                    if seen.insert(key) {
                        merged.push(item);
                    }
                }
            }
        }
        merged.truncate(max_results);
        merged
    }
}

pub fn builtin_windows_settings() -> Vec<SearchEntry> {
    const ITEMS: &[(&str, &str, &str)] = &[
        ("显示设置 · Display", "屏幕 分辨率 缩放 刷新率 HDR 亮度 resolution scale", "ms-settings:display"),
        ("蓝牙与设备 · Bluetooth & Devices", "蓝牙 鼠标 键盘 手柄 外设 bluetooth mouse keyboard", "ms-settings:bluetooth"),
        ("声音 · Sound", "音频 音量 扬声器 麦克风 混音器 audio speaker mic", "ms-settings:sound"),
        ("网络与 Internet · Network & Wi-Fi", "网络 wifi wlan 以太网 ethernet internet", "ms-settings:network-wifi"),
        ("代理 · Proxy", "代理 服务器 proxy vpn", "ms-settings:network-proxy"),
        ("电源与电池 · Power & Battery", "电源 电池 睡眠 性能 模式 power battery sleep", "ms-settings:powersleep"),
        ("存储 · Storage", "磁盘 空间 清理 存储 disk cleanup", "ms-settings:storage"),
        ("已安装的应用 · Installed Apps", "卸载 应用 程序 列表 uninstall apps programs", "ms-settings:appsfeatures"),
        ("默认应用 · Default Apps", "默认 浏览器 打开方式 default browser", "ms-settings:defaultapps"),
        ("启动应用 · Startup Apps", "开机 自启 启动项 startup autostart", "ms-settings:startupapps"),
        ("个性化 · Personalization", "壁纸 主题 背景 wallpaper theme", "ms-settings:personalization"),
        ("颜色与深浅模式 · Colors", "深色 浅色 透明 强调色 dark light accent", "ms-settings:colors"),
        ("任务栏 · Taskbar", "系统 任务栏 设置 win taskbar", "ms-settings:taskbar"),
        ("日期和时间 · Date & Time", "时钟 时区 同步 时间 clock timezone", "ms-settings:dateandtime"),
        ("语言与输入法 · Language & IME", "输入法 键盘 地区 中文 language keyboard ime", "ms-settings:regionlanguage"),
        ("通知 · Notifications", "通知 勿扰 提醒 notifications dnd focus", "ms-settings:notifications"),
        ("辅助功能 · Accessibility", "无障碍 放大镜 讲述人 字幕 magnifier narrator", "ms-settings:easeofaccess"),
        ("Windows 更新 · Windows Update", "系统 更新 检查 补丁 windows update", "ms-settings:windowsupdate"),
        ("Windows 安全中心 · Security", "杀毒 防火墙 Defender 安全 defender firewall", "ms-settings:windowsdefender"),
        ("系统信息 · About", "关于 电脑 配置 规格 序列号 about system specs", "ms-settings:about"),
        ("剪贴板 · Clipboard", "剪贴板 历史 同步 clipboard history", "ms-settings:clipboard"),
        ("多任务 · Multitasking", "贴靠 虚拟桌面 alt tab snap desktop", "ms-settings:multitasking"),
        ("游戏模式 · Game Mode", "游戏 优化 录制 game mode", "ms-settings:gaming-gamemode"),
        ("鼠标与光标 · Mouse", "鼠标 灵敏度 滚轮 指针 mouse pointer", "ms-settings:mousetouchpad"),
        ("打印机和扫描仪 · Printers", "打印机 扫描仪 printer scanner", "ms-settings:printers"),
        ("账户 · Account", "微软 账户 登录 用户 account user", "ms-settings:yourinfo"),
        ("远程桌面 · Remote Desktop", "远程桌面 rdp remote desktop", "ms-settings:remotedesktop"),
        ("开发者选项 · Developers", "开发者 调试 模式 developer mode", "ms-settings:developers"),
        ("隐私和安全性 · Privacy", "权限 相机 麦克风 位置 隐私 privacy permissions", "ms-settings:privacy"),
    ];
    ITEMS
        .iter()
        .map(|&(name, keywords, uri)| SearchEntry {
            name: name.to_string(),
            subtitle: format!("Windows 设置 · {keywords}"),
            path: PathBuf::from(uri),
            kind: EntryKind::Setting,
            initial: pinyin_initial(name),
            installed_secs: 0,
        })
        .collect()
}

pub fn scan_start_menu_apps() -> Vec<SearchEntry> {
    let mut roots = Vec::new();
    let mut top_roots = Vec::new();
    if let Some(pd) = std::env::var_os("ProgramData").map(PathBuf::from) {
        let sm = pd.join("Microsoft").join("Windows").join("Start Menu");
        roots.push(sm.join("Programs"));
        top_roots.push(sm);
    }
    if let Some(ad) = std::env::var_os("APPDATA").map(PathBuf::from) {
        let sm = ad.join("Microsoft").join("Windows").join("Start Menu");
        roots.push(sm.join("Programs"));
        top_roots.push(sm);
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        collect_apps_recursive(&root, &mut out, &mut seen, 0);
    }
    for top in top_roots {
        collect_apps_recursive(&top, &mut out, &mut seen, 4);
    }
    collect_appsfolder_uwp_apps(&mut out, &mut seen);
    out.sort_by(|a, b| {
        let key_a = if a.initial == '#' { '~' } else { a.initial };
        let key_b = if b.initial == '#' { '~' } else { b.initial };
        key_a.cmp(&key_b).then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn start_apps_change_watcher(store: Arc<Mutex<IndexStore>>, notify_raw: isize) {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY,
        REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, INFINITE};

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum WatchKind {
        Dir,
        Reg,
    }

    let _ = std::thread::Builder::new()
        .name("batten-apps-watch".into())
        .spawn(move || {
            let mut handles: Vec<HANDLE> = Vec::new();
            let mut kinds: Vec<WatchKind> = Vec::new();
            let mut reg_hkey = HKEY::default();

            let dir_flags = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
            for env_var in ["ProgramData", "APPDATA"] {
                if let Some(base) = std::env::var_os(env_var).map(PathBuf::from) {
                    let sm = base.join("Microsoft").join("Windows").join("Start Menu");
                    if sm.is_dir() {
                        let w = to_wide(&sm.to_string_lossy());
                        if let Ok(h) = unsafe { FindFirstChangeNotificationW(PCWSTR(w.as_ptr()), true, dir_flags) } {
                            if !h.is_invalid() {
                                handles.push(h);
                                kinds.push(WatchKind::Dir);
                            }
                        }
                    }
                }
            }

            let reg_sub = to_wide(
                r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
            );
            unsafe {
                if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(reg_sub.as_ptr()), 0, KEY_NOTIFY, &mut reg_hkey).is_ok() {
                    if let Ok(ev) = CreateEventW(None, false, false, PCWSTR::null()) {
                        if !ev.is_invalid()
                            && RegNotifyChangeKeyValue(
                                reg_hkey,
                                true,
                                REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                                ev,
                                true,
                            )
                            .is_ok()
                        {
                            handles.push(ev);
                            kinds.push(WatchKind::Reg);
                        } else if !ev.is_invalid() {
                            let _ = CloseHandle(ev);
                            let _ = RegCloseKey(reg_hkey);
                            reg_hkey = HKEY::default();
                        } else {
                            let _ = RegCloseKey(reg_hkey);
                            reg_hkey = HKEY::default();
                        }
                    } else {
                        let _ = RegCloseKey(reg_hkey);
                        reg_hkey = HKEY::default();
                    }
                }
            }

            if handles.is_empty() {
                return;
            }

            let rearm = |idx: usize,
                         handles: &mut Vec<HANDLE>,
                         kinds: &mut Vec<WatchKind>,
                         reg_hkey: &mut HKEY| unsafe {
                match kinds[idx] {
                    WatchKind::Dir => {
                        if FindNextChangeNotification(handles[idx]).is_err() {
                            let h = handles.remove(idx);
                            kinds.remove(idx);
                            let _ = FindCloseChangeNotification(h);
                        }
                    }
                    WatchKind::Reg => {
                        if reg_hkey.0.is_null()
                            || RegNotifyChangeKeyValue(
                                *reg_hkey,
                                true,
                                REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                                handles[idx],
                                true,
                            )
                            .is_err()
                        {
                            let h = handles.remove(idx);
                            kinds.remove(idx);
                            let _ = CloseHandle(h);
                            if !reg_hkey.0.is_null() {
                                let _ = RegCloseKey(*reg_hkey);
                                *reg_hkey = HKEY::default();
                            }
                        }
                    }
                }
            };

            while !handles.is_empty() {
                let wait_res = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                let idx = wait_res.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
                if idx >= handles.len() {
                    break;
                }
                rearm(idx, &mut handles, &mut kinds, &mut reg_hkey);
                if handles.is_empty() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(800));
                while !handles.is_empty() {
                    let drain = unsafe { WaitForMultipleObjects(&handles, false, 0) };
                    let didx = drain.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
                    if didx >= handles.len() {
                        break;
                    }
                    rearm(didx, &mut handles, &mut kinds, &mut reg_hkey);
                }
                let notify = (notify_raw != 0).then_some(HWND(notify_raw as *mut _));
                IndexStore::trigger_apps_refresh(&store, notify);
            }

            unsafe {
                for (h, k) in handles.drain(..).zip(kinds.drain(..)) {
                    match k {
                        WatchKind::Dir => {
                            let _ = FindCloseChangeNotification(h);
                        }
                        WatchKind::Reg => {
                            let _ = CloseHandle(h);
                        }
                    }
                }
                if !reg_hkey.0.is_null() {
                    let _ = RegCloseKey(reg_hkey);
                }
            }
        });
}

fn collect_appsfolder_uwp_apps(out: &mut Vec<SearchEntry>, seen: &mut HashSet<String>) {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
        SHCreateItemInKnownFolder, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    };

    let uwp_ts = collect_uwp_install_timestamps();
    let local_packages_dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("Packages"));

    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let folder: windows::core::Result<IShellItem> =
            SHCreateItemInKnownFolder(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, PCWSTR::null());
        if let Ok(folder_item) = folder {
            if let Ok(enum_items) = folder_item.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) {
                let mut batch: [Option<IShellItem>; 16] = Default::default();
                let mut fetched = 0u32;
                while enum_items.Next(&mut batch, Some(&mut fetched)).is_ok() && fetched > 0 {
                    for slot in batch.iter_mut().take(fetched as usize) {
                        let Some(item) = slot.take() else { continue };
                        let disp = item
                            .GetDisplayName(SIGDN_NORMALDISPLAY)
                            .ok()
                            .and_then(|pw| {
                                let s = pw.to_string().ok();
                                CoTaskMemFree(Some(pw.0.cast()));
                                s
                            });
                        let parsing = item
                            .GetDisplayName(SIGDN_PARENTRELATIVEPARSING)
                            .ok()
                            .and_then(|pw| {
                                let s = pw.to_string().ok();
                                CoTaskMemFree(Some(pw.0.cast()));
                                s
                            });
                        let (Some(name_raw), Some(aumid_raw)) = (disp, parsing) else {
                            continue;
                        };
                        let name = name_raw.trim().to_string();
                        let aumid = aumid_raw.trim().to_string();
                        if name.is_empty()
                            || aumid.is_empty()
                            || name.to_ascii_lowercase().contains("uninstall")
                            || name.contains("卸载")
                        {
                            continue;
                        }
                        // Only add packaged UWP/MSIX entries (`!`) or missing Start entries not already seen
                        let is_uwp = aumid.contains('!');
                        let key = name.to_lowercase();
                        if !is_uwp && seen.contains(&key) {
                            continue;
                        }
                        if !seen.insert(key) {
                            continue;
                        }
                        let installed_secs = if is_uwp {
                            resolve_uwp_install_secs(&aumid, &uwp_ts, local_packages_dir.as_deref())
                        } else {
                            0
                        };
                        let initial = pinyin_initial(&name);
                        out.push(SearchEntry {
                            name,
                            subtitle: if is_uwp {
                                "Windows App".to_string()
                            } else {
                                aumid.clone()
                            },
                            path: PathBuf::from(format!("appsfolder:{aumid}")),
                            kind: EntryKind::App,
                            initial,
                            installed_secs,
                        });
                    }
                    fetched = 0;
                }
            }
        }
        if com_ok {
            CoUninitialize();
        }
    }
}

pub fn scan_recent_items(limit: usize) -> Vec<RecentEntry> {
    let Some(ad) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let recent_dir = ad.join("Microsoft").join("Windows").join("Recent");
    let Ok(entries) = fs::read_dir(&recent_dir) else {
        return Vec::new();
    };
    let mut items: Vec<RecentEntry> = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    for ent in entries.flatten() {
        let p = ent.path();
        if p.is_dir() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "lnk" {
            continue;
        }
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if stem.is_empty() || stem.starts_with('.') {
            continue;
        }
        let key = stem.to_lowercase();
        if !seen_names.insert(key) {
            continue;
        }
        let modified_secs = ent
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let subtitle = if let Some((_, file_ext)) = stem.rsplit_once('.') {
            format!("{} · {}", file_ext.to_ascii_uppercase(), "最近打开")
        } else {
            "最近打开的文件夹或项目".to_string()
        };
        items.push(RecentEntry {
            name: stem,
            subtitle,
            path: p,
            is_app: false,
            modified_secs,
        });
    }
    items.sort_by(|a, b| b.modified_secs.cmp(&a.modified_secs));
    items.truncate(limit);
    items
}

fn collect_apps_recursive(dir: &Path, out: &mut Vec<SearchEntry>, seen: &mut HashSet<String>, depth: usize) {
    if depth > 4 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for ent in entries.flatten() {
        let p = ent.path();
        if p.is_dir() {
            collect_apps_recursive(&p, out, seen, depth + 1);
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "lnk" && ext != "exe" && ext != "url" {
            continue;
        }
        let name = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let lower = name.to_lowercase();
        if lower.contains("uninstall") || lower.contains("卸载") || !seen.insert(lower) {
            continue;
        }
        let subtitle = p
            .parent()
            .and_then(|par| par.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_string();
        let initial = pinyin_initial(&name);
        let installed_secs = ent
            .metadata()
            .ok()
            .and_then(|m| m.created().or_else(|_| m.modified()).ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(SearchEntry {
            name,
            subtitle,
            path: p,
            kind: EntryKind::App,
            initial,
            installed_secs,
        });
    }
}

pub fn scan_user_files() -> Vec<SearchEntry> {
    let mut roots = Vec::new();
    if let Some(up) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for sub in ["Desktop", "Documents", "Downloads"] {
            let p = up.join(sub);
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    let mut out = Vec::new();
    for root in roots {
        collect_files_recursive(&root, &mut out, 0, 2500);
    }
    out
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<SearchEntry>, depth: usize, limit: usize) {
    if depth > 3 || out.len() >= limit {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for ent in entries.flatten() {
        if out.len() >= limit {
            break;
        }
        let p = ent.path();
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        let is_dir = p.is_dir();
        let initial = pinyin_initial(&name);
        out.push(SearchEntry {
            name,
            subtitle: p.parent().map(|par| par.display().to_string()).unwrap_or_default(),
            path: p.clone(),
            kind: if is_dir { EntryKind::Folder } else { EntryKind::File },
            initial,
            installed_secs: 0,
        });
        if is_dir {
            collect_files_recursive(&p, out, depth + 1, limit);
        }
    }
}

fn score_candidate(candidate_lower: &str, query_lower: &str, exact: i32, prefix: i32, sub_base: i32, subseq_base: i32) -> Option<i32> {
    if candidate_lower.is_empty() || query_lower.is_empty() {
        return None;
    }
    if candidate_lower == query_lower {
        return Some(exact);
    }
    if candidate_lower.starts_with(query_lower) {
        return Some(prefix);
    }
    if let Some(pos) = candidate_lower.find(query_lower) {
        return Some(sub_base - (pos as i32).min(40));
    }
    let mut qi = query_lower.chars().peekable();
    let mut matched = 0i32;
    for ch in candidate_lower.chars() {
        if let Some(&qch) = qi.peek() {
            if ch == qch {
                qi.next();
                matched += 1;
            }
        }
    }
    if qi.peek().is_none() && matched > 0 {
        Some(subseq_base + matched)
    } else {
        None
    }
}

fn score_setting_keywords(subtitle: &str, query_lower: &str) -> Option<i32> {
    if query_lower.is_empty() {
        return None;
    }
    let mut best: Option<i32> = None;
    for tok in subtitle
        .split(|c: char| c.is_whitespace() || c == '·')
        .filter(|t| !t.is_empty())
    {
        if let Some(s) = fuzzy_score(tok, query_lower) {
            best = Some(best.map_or(s, |cur| cur.max(s)));
        }
    }
    best
}

pub fn fuzzy_score(target: &str, query_lower: &str) -> Option<i32> {
    let t = target.to_lowercase();
    let mut best = score_candidate(&t, query_lower, 200, 150, 110, 40);
    if query_lower.is_ascii()
        && !query_lower.is_empty()
        && query_lower.chars().all(|c| c.is_ascii_alphanumeric())
    {
        let (acronyms, mixed) = pinyin_initials_variants(target);
        if let Some(s) = score_candidate(&acronyms, query_lower, 165, 135, 105, 55) {
            best = Some(best.map_or(s, |cur| cur.max(s)));
        }
        if mixed != acronyms {
            if let Some(s) = score_candidate(&mixed, query_lower, 165, 135, 105, 55) {
                best = Some(best.map_or(s, |cur| cur.max(s)));
            }
        }
    }
    best
}

pub fn format_calc_number(val: f64) -> String {
    if !val.is_finite() {
        return String::new();
    }
    if val.abs() < 1e-10 {
        return "0".to_string();
    }
    let rounded = (val * 1_000_000.0).round() / 1_000_000.0;
    if (rounded - rounded.round()).abs() < 1e-9 && rounded.abs() < 1e15 {
        return format!("{:.0}", rounded.round());
    }
    let mut s = format!("{rounded:.6}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

pub fn eval_math(expr: &str) -> Option<f64> {
    let clean: String = expr
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '×' => '*',
            '÷' => '/',
            '（' => '(',
            '）' => ')',
            '－' => '-',
            _ => c,
        })
        .collect();
    if clean.is_empty()
        || !clean.chars().any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^'))
        || !clean
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | '*' | '/' | '%' | '^' | '(' | ')'))
    {
        return None;
    }
    let bytes = clean.as_bytes();
    let mut pos = 0usize;
    let val = parse_expr(bytes, &mut pos)?;
    if pos == bytes.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn parse_expr(b: &[u8], pos: &mut usize) -> Option<f64> {
    let mut left = parse_term(b, pos)?;
    while *pos < b.len() {
        match b[*pos] {
            b'+' => {
                *pos += 1;
                left += parse_term(b, pos)?;
            }
            b'-' => {
                *pos += 1;
                left -= parse_term(b, pos)?;
            }
            _ => break,
        }
    }
    Some(left)
}

fn parse_term(b: &[u8], pos: &mut usize) -> Option<f64> {
    let mut left = parse_power(b, pos)?;
    while *pos < b.len() {
        match b[*pos] {
            b'*' => {
                *pos += 1;
                left *= parse_power(b, pos)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_power(b, pos)?;
                if rhs.abs() < f64::EPSILON {
                    return None;
                }
                left /= rhs;
            }
            b'%' => {
                *pos += 1;
                let rhs = parse_power(b, pos)?;
                if rhs.abs() < f64::EPSILON {
                    return None;
                }
                left %= rhs;
            }
            _ => break,
        }
    }
    Some(left)
}

fn parse_power(b: &[u8], pos: &mut usize) -> Option<f64> {
    let base = parse_factor(b, pos)?;
    if *pos < b.len() && b[*pos] == b'^' {
        *pos += 1;
        let exp = parse_power(b, pos)?;
        let out = base.powf(exp);
        if out.is_finite() {
            return Some(out);
        }
        return None;
    }
    Some(base)
}

fn parse_factor(b: &[u8], pos: &mut usize) -> Option<f64> {
    if *pos >= b.len() {
        return None;
    }
    if b[*pos] == b'-' {
        *pos += 1;
        return Some(-parse_factor(b, pos)?);
    }
    if b[*pos] == b'+' {
        *pos += 1;
        return parse_factor(b, pos);
    }
    if b[*pos] == b'(' {
        *pos += 1;
        let v = parse_expr(b, pos)?;
        if *pos < b.len() && b[*pos] == b')' {
            *pos += 1;
            return Some(v);
        }
        return None;
    }
    let start = *pos;
    while *pos < b.len() && (b[*pos].is_ascii_digit() || b[*pos] == b'.') {
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    std::str::from_utf8(&b[start..*pos]).ok()?.parse::<f64>().ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnitFamily {
    Length,
    Mass,
    Data,
    Temp,
    Area,
    Volume,
    Time,
    Speed,
}

#[derive(Clone, Copy)]
struct UnitSpec {
    family: UnitFamily,
    factor_to_base: f64,
    label: &'static str,
}

fn lookup_unit(raw: &str) -> Option<UnitSpec> {
    let u = raw.trim().to_ascii_lowercase();
    let spec = match u.as_str() {
        // Length (base: meter)
        "mm" | "毫米" => (UnitFamily::Length, 0.001, "mm"),
        "cm" | "厘米" => (UnitFamily::Length, 0.01, "cm"),
        "dm" | "分米" => (UnitFamily::Length, 0.1, "dm"),
        "m" | "meter" | "meters" | "米" => (UnitFamily::Length, 1.0, "m"),
        "km" | "公里" | "千米" => (UnitFamily::Length, 1000.0, "km"),
        "in" | "inch" | "inches" | "英寸" => (UnitFamily::Length, 0.0254, "in"),
        "ft" | "foot" | "feet" | "英尺" => (UnitFamily::Length, 0.3048, "ft"),
        "yd" | "yard" | "yards" | "码" => (UnitFamily::Length, 0.9144, "yd"),
        "mi" | "mile" | "miles" | "英里" => (UnitFamily::Length, 1609.344, "mi"),
        // Mass (base: kilogram)
        "mg" | "毫克" => (UnitFamily::Mass, 0.000001, "mg"),
        "g" | "gram" | "grams" | "克" => (UnitFamily::Mass, 0.001, "g"),
        "kg" | "千克" | "公斤" => (UnitFamily::Mass, 1.0, "kg"),
        "jin" | "斤" | "市斤" => (UnitFamily::Mass, 0.5, "斤"),
        "liang" | "两" => (UnitFamily::Mass, 0.05, "两"),
        "t" | "ton" | "tons" | "tonne" | "吨" => (UnitFamily::Mass, 1000.0, "t"),
        "oz" | "ounce" | "ounces" | "盎司" => (UnitFamily::Mass, 0.028349523125, "oz"),
        "lb" | "lbs" | "pound" | "pounds" | "磅" => (UnitFamily::Mass, 0.45359237, "lb"),
        // Data (base: Byte, 1024 steps standard on Windows)
        "b" | "byte" | "bytes" | "字节" => (UnitFamily::Data, 1.0, "B"),
        "kb" | "kib" => (UnitFamily::Data, 1024.0, "KB"),
        "mb" | "mib" => (UnitFamily::Data, 1024.0 * 1024.0, "MB"),
        "gb" | "gib" => (UnitFamily::Data, 1024.0 * 1024.0 * 1024.0, "GB"),
        "tb" | "tib" => (UnitFamily::Data, 1024.0 * 1024.0 * 1024.0 * 1024.0, "TB"),
        "pb" | "pib" => (UnitFamily::Data, 1024.0_f64.powi(5), "PB"),
        // Temperature
        "c" | "°c" | "℃" | "celsius" | "摄氏度" => (UnitFamily::Temp, 0.0, "°C"),
        "f" | "°f" | "℉" | "fahrenheit" | "华氏度" => (UnitFamily::Temp, 1.0, "°F"),
        "k" | "kelvin" | "开尔文" => (UnitFamily::Temp, 2.0, "K"),
        // Area (base: m^2)
        "m2" | "sqm" | "㎡" | "平米" | "平方米" => (UnitFamily::Area, 1.0, "m²"),
        "km2" | "sqkm" | "平方公里" | "平方千米" => (UnitFamily::Area, 1_000_000.0, "km²"),
        "ft2" | "sqft" | "平方英尺" => (UnitFamily::Area, 0.09290304, "ft²"),
        "ha" | "公顷" => (UnitFamily::Area, 10_000.0, "ha"),
        "mu" | "亩" => (UnitFamily::Area, 2000.0 / 3.0, "亩"),
        "acre" | "acres" | "英亩" => (UnitFamily::Area, 4046.8564224, "acre"),
        // Volume (base: liter)
        "ml" | "毫升" => (UnitFamily::Volume, 0.001, "mL"),
        "l" | "liter" | "liters" | "升" => (UnitFamily::Volume, 1.0, "L"),
        "gal" | "gallon" | "gallons" | "加仑" => (UnitFamily::Volume, 3.785411784, "gal"),
        // Time (base: second)
        "ms" | "毫秒" => (UnitFamily::Time, 0.001, "ms"),
        "s" | "sec" | "secs" | "second" | "seconds" | "秒" => (UnitFamily::Time, 1.0, "s"),
        "min" | "mins" | "minute" | "minutes" | "分" | "分钟" => (UnitFamily::Time, 60.0, "min"),
        "h" | "hr" | "hrs" | "hour" | "hours" | "小时" => (UnitFamily::Time, 3600.0, "h"),
        "d" | "day" | "days" | "天" => (UnitFamily::Time, 86400.0, "d"),
        "w" | "week" | "weeks" | "周" => (UnitFamily::Time, 604800.0, "w"),
        // Speed (base: m/s)
        "m/s" | "mps" => (UnitFamily::Speed, 1.0, "m/s"),
        "km/h" | "kmh" | "kph" => (UnitFamily::Speed, 1.0 / 3.6, "km/h"),
        "mph" => (UnitFamily::Speed, 0.44704, "mph"),
        "knot" | "knots" | "kt" | "节" => (UnitFamily::Speed, 0.5144444444, "kt"),
        _ => return None,
    };
    Some(UnitSpec {
        family: spec.0,
        factor_to_base: spec.1,
        label: spec.2,
    })
}

pub fn eval_unit_conversion(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut num_end = 0usize;
    if num_end < bytes.len() && matches!(bytes[num_end], b'+' | b'-') {
        num_end += 1;
    }
    let mut seen_digit = false;
    while num_end < bytes.len() && (bytes[num_end].is_ascii_digit() || bytes[num_end] == b'.') {
        if bytes[num_end].is_ascii_digit() {
            seen_digit = true;
        }
        num_end += 1;
    }
    if !seen_digit {
        return None;
    }
    let val: f64 = trimmed[..num_end].parse().ok()?;
    let rest = trimmed[num_end..].trim();
    if rest.is_empty() {
        return None;
    }

    let (from_raw, to_raw) = if let Some((a, b)) = ["->", "=>", "换算成", "换算为", "换算", "转换成", "转换为", "等于", "转", "换", "="]
        .iter()
        .find_map(|sep| rest.split_once(sep))
    {
        (a.trim(), b.trim())
    } else {
        let lower = rest.to_ascii_lowercase();
        if let Some((idx, sep_len)) = [" to ", " in ", " as "]
            .iter()
            .filter_map(|sep| lower.find(sep).map(|i| (i, sep.len())))
            .min_by_key(|&(i, _)| i)
        {
            (rest[..idx].trim(), rest[idx + sep_len..].trim())
        } else if let Some((a, b)) = rest.split_once(char::is_whitespace) {
            (a.trim(), b.trim())
        } else {
            return None;
        }
    };

    let from = lookup_unit(from_raw)?;
    let to = lookup_unit(to_raw)?;
    if from.family != to.family {
        return None;
    }
    let converted = if from.family == UnitFamily::Temp {
        let celsius = match from.factor_to_base as u8 {
            0 => val,
            1 => (val - 32.0) * 5.0 / 9.0,
            _ => val - 273.15,
        };
        match to.factor_to_base as u8 {
            0 => celsius,
            1 => celsius * 9.0 / 5.0 + 32.0,
            _ => celsius + 273.15,
        }
    } else {
        (val * from.factor_to_base) / to.factor_to_base
    };
    if !converted.is_finite() {
        return None;
    }
    Some(format!("{} {}", format_calc_number(converted), to.label))
}

pub fn eval_calc_or_unit(query: &str) -> Option<String> {
    eval_unit_conversion(query).or_else(|| eval_math(query).map(format_calc_number))
}

const EVERYTHING_IPC_COPYDATA_QUERY2W: usize = 18;
const EVERYTHING_IPC_QUERY2_REQUEST_FULL_PATH_AND_NAME: u32 = 0x0000_0004;
const EVERYTHING_IPC_SORT_NAME_ASCENDING: u32 = 1;
const EVERYTHING_IPC_FOLDER: u32 = 0x0000_0001;
const EVERYTHING_IPC_REPLY_MSG_ID: usize = 0x4254_4556;

thread_local! {
    static EVERYTHING_REPLY_PAYLOAD: std::cell::RefCell<Option<(usize, Vec<u8>)>> =
        const { std::cell::RefCell::new(None) };
    static EVERYTHING_REPLY_HWND: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

unsafe extern "system" fn everything_ipc_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_COPYDATA};
    if msg == WM_COPYDATA && lparam.0 != 0 {
        let cds = &*(lparam.0 as *const COPYDATASTRUCT);
        if !cds.lpData.is_null() && cds.cbData > 0 && cds.cbData <= 4 * 1024 * 1024 {
            let slice = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
            EVERYTHING_REPLY_PAYLOAD.with(|slot| {
                *slot.borrow_mut() = Some((cds.dwData, slice.to_vec()));
            });
            return windows::Win32::Foundation::LRESULT(1);
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn ensure_everything_reply_hwnd() -> Option<HWND> {
    use windows::core::PCWSTR;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        ChangeWindowMessageFilterEx, CreateWindowExW, RegisterClassW, HWND_MESSAGE,
        MSGFLT_ALLOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WNDCLASSW,
    };
    let existing = EVERYTHING_REPLY_HWND.with(|c| c.get());
    if existing != 0 {
        return Some(HWND(existing as *mut _));
    }
    let cls_w = to_wide("BattenEverythingIpcReply");
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(everything_ipc_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(cls_w.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinst,
            None,
        )
        .ok()?;
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        EVERYTHING_REPLY_HWND.with(|c| c.set(hwnd.0 as isize));
        Some(hwnd)
    }
}

pub fn parse_everything_list2_payload(bytes: &[u8]) -> Vec<SearchEntry> {
    if bytes.len() < 20 {
        return Vec::new();
    }
    let num_items = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let request_flags = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    if (request_flags & EVERYTHING_IPC_QUERY2_REQUEST_FULL_PATH_AND_NAME) == 0 || num_items == 0 {
        return Vec::new();
    }
    let items_end = match 20usize.checked_add(num_items.saturating_mul(8)) {
        Some(end) if end <= bytes.len() => end,
        _ => return Vec::new(),
    };
    let mut out = Vec::with_capacity(num_items.min(64));
    for i in 0..num_items {
        let off = 20 + i * 8;
        let flags = u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
        let data_offset = u32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap()) as usize;
        if data_offset < items_end || data_offset + 4 > bytes.len() {
            continue;
        }
        let char_len = u32::from_le_bytes(bytes[data_offset..data_offset + 4].try_into().unwrap()) as usize;
        let str_start = data_offset + 4;
        let Some(byte_len) = char_len.checked_mul(2) else {
            continue;
        };
        let Some(str_end) = str_start.checked_add(byte_len) else {
            continue;
        };
        if str_end > bytes.len() || char_len == 0 {
            continue;
        }
        let utf16: Vec<u16> = bytes[str_start..str_end]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let full = String::from_utf16_lossy(&utf16);
        let p = PathBuf::from(&full);
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| full.clone());
        let parent = p
            .parent()
            .map(|par| par.display().to_string())
            .unwrap_or_default();
        let is_dir = (flags & EVERYTHING_IPC_FOLDER) != 0;
        let initial = pinyin_initial(&name);
        out.push(SearchEntry {
            name,
            subtitle: if parent.is_empty() {
                "Everything".to_string()
            } else {
                format!("Everything · {parent}")
            },
            path: p,
            kind: if is_dir { EntryKind::Folder } else { EntryKind::File },
            initial,
            installed_secs: 0,
        });
    }
    out
}

pub fn query_everything_ipc(query: &str, max_results: usize) -> Vec<SearchEntry> {
    use windows::core::PCWSTR;
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, FindWindowW, PeekMessageW, SendMessageTimeoutW, TranslateMessage,
        MSG, PM_REMOVE, SMTO_ABORTIFHUNG, SMTO_NORMAL, WM_COPYDATA,
    };
    let trimmed = query.trim();
    if trimmed.is_empty() || max_results == 0 {
        return Vec::new();
    }
    let everything_hwnd = unsafe {
        let cls1 = to_wide("EVERYTHING_TASKBAR_NOTIFICATION");
        let h = FindWindowW(PCWSTR(cls1.as_ptr()), PCWSTR::null()).unwrap_or_default();
        if !h.0.is_null() {
            h
        } else {
            let cls2 = to_wide("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)");
            FindWindowW(PCWSTR(cls2.as_ptr()), PCWSTR::null()).unwrap_or_default()
        }
    };
    if everything_hwnd.0.is_null() {
        return Vec::new();
    }
    let Some(reply_hwnd) = ensure_everything_reply_hwnd() else {
        return Vec::new();
    };
    EVERYTHING_REPLY_PAYLOAD.with(|slot| *slot.borrow_mut() = None);

    let mut payload = Vec::with_capacity(28 + (trimmed.len() + 1) * 2);
    let fields: [u32; 7] = [
        reply_hwnd.0 as usize as u32,
        EVERYTHING_IPC_REPLY_MSG_ID as u32,
        0,
        0,
        (max_results.clamp(1, 32)) as u32,
        EVERYTHING_IPC_QUERY2_REQUEST_FULL_PATH_AND_NAME,
        EVERYTHING_IPC_SORT_NAME_ASCENDING,
    ];
    for f in fields {
        payload.extend_from_slice(&f.to_le_bytes());
    }
    for u in trimmed.encode_utf16().chain(std::iter::once(0u16)) {
        payload.extend_from_slice(&u.to_le_bytes());
    }
    let cds = COPYDATASTRUCT {
        dwData: EVERYTHING_IPC_COPYDATA_QUERY2W,
        cbData: payload.len() as u32,
        lpData: payload.as_mut_ptr().cast(),
    };
    let mut send_res = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            everything_hwnd,
            WM_COPYDATA,
            WPARAM(reply_hwnd.0 as usize),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG | SMTO_NORMAL,
            90,
            Some(&mut send_res),
        )
    };
    if sent.0 == 0 || send_res == 0 {
        return Vec::new();
    }
    let mut raw_reply = EVERYTHING_REPLY_PAYLOAD.with(|slot| {
        slot.borrow_mut()
            .take()
            .filter(|(tag, _)| *tag == EVERYTHING_IPC_REPLY_MSG_ID)
            .map(|(_, data)| data)
    });
    if raw_reply.is_none() {
        let deadline = std::time::Instant::now() + Duration::from_millis(45);
        while std::time::Instant::now() < deadline {
            let mut msg = MSG::default();
            unsafe {
                while PeekMessageW(&mut msg, reply_hwnd, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            raw_reply = EVERYTHING_REPLY_PAYLOAD.with(|slot| {
                slot.borrow_mut()
                    .take()
                    .filter(|(tag, _)| *tag == EVERYTHING_IPC_REPLY_MSG_ID)
                    .map(|(_, data)| data)
            });
            if raw_reply.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    raw_reply
        .map(|bytes| parse_everything_list2_payload(&bytes))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_top_results_preserve_original_tie_order() {
        let entry = |path: &str, kind| SearchEntry {
            name: "Note".into(), subtitle: String::new(), path: PathBuf::from(path),
            kind, initial: 'N', installed_secs: 0,
        };
        let index = IndexStore {
            apps: vec![entry("second.lnk", EntryKind::App), entry("first.lnk", EntryKind::App)].into(),
            files: vec![entry("note.txt", EntryKind::File)].into(),
            ..Default::default()
        };
        assert_eq!(index.search("note", 1)[0].path, Path::new("second.lnk"));
        assert_eq!(index.search("note", 2)[1].path, Path::new("first.lnk"));
        assert_eq!(index.search("note", 8)[2].path, Path::new("note.txt"));
        assert!(index.search("note", 0).is_empty());
    }

    #[test]
    fn math_fuzzy_and_pinyin_work() {
        assert!((eval_math("128 * 1.15").unwrap() - 147.2).abs() < 1e-6);
        assert!((eval_math("(100 + 20) / 4").unwrap() - 30.0).abs() < 1e-6);
        assert!(eval_math("notepad").is_none());
        assert!(fuzzy_score("Visual Studio Code", "vscode").unwrap() > 0);
        assert!(fuzzy_score("WeChat", "wechat").unwrap() >= 150);

        assert_eq!(pinyin_initial("微信"), 'W');
        assert_eq!(pinyin_initial("腾讯QQ"), 'T');
        assert_eq!(pinyin_initial("网易云音乐"), 'W');
        assert_eq!(pinyin_initial("阿里云盘"), 'A');
        assert_eq!(pinyin_initial("桌面"), 'Z');
        assert_eq!(pinyin_initial("Chrome"), 'C');
        assert_eq!(pinyin_initial("7-Zip"), '#');
    }

    #[test]
    fn install_timestamps_and_recent_apps_work() {
        // 2024-01-01T00:00:00Z = 1704067200 Unix secs -> ticks = 133485408000000000
        let ticks: u64 = 133_485_408_000_000_000;
        let ft = FILETIME {
            dwLowDateTime: (ticks & 0xFFFF_FFFF) as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        assert_eq!(filetime_to_unix_secs(ft), 1_704_067_200);
        assert_eq!(
            filetime_to_unix_secs(FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }),
            0
        );

        assert_eq!(
            package_full_name_to_family_lower("Microsoft.WindowsTerminal_1.21.10351.0_x64__8wekyb3d8bbwe"),
            Some("microsoft.windowsterminal_8wekyb3d8bbwe".to_string())
        );
        assert!(package_full_name_to_family_lower("MalformedName").is_none());

        let now = 2_000_000_000u64;
        assert!(is_recently_added_app(now - 3600, now, 7));
        assert!(is_recently_added_app(now + 100, now, 7));
        assert!(!is_recently_added_app(now + 900, now, 7));
        assert!(!is_recently_added_app(now - 8 * 86_400, now, 7));
        assert!(!is_recently_added_app(0, now, 7));
        assert!(is_recently_added_app(now - 29 * 86_400, now, 99));

        assert_eq!(format_installed_age(now - 1000, now, true), "今天安装");
        assert_eq!(format_installed_age(now - 90_000, now, false), "Installed yesterday");
        assert_eq!(format_installed_age(now - 3 * 86_400, now, true), "3 天前安装");

        let store = IndexStore {
            apps: vec![
                SearchEntry {
                    name: "OldApp".into(),
                    subtitle: "Old".into(),
                    path: PathBuf::from("C:\\old.lnk"),
                    kind: EntryKind::App,
                    initial: 'O',
                    installed_secs: now - 40 * 86_400,
                },
                SearchEntry {
                    name: "MidApp".into(),
                    subtitle: "Mid".into(),
                    path: PathBuf::from("C:\\mid.lnk"),
                    kind: EntryKind::App,
                    initial: 'M',
                    installed_secs: now - 3 * 86_400,
                },
                SearchEntry {
                    name: "NewApp".into(),
                    subtitle: "New".into(),
                    path: PathBuf::from("C:\\new.lnk"),
                    kind: EntryKind::App,
                    initial: 'N',
                    installed_secs: now - 1200,
                },
            ].into(),
            ..Default::default()
        };
        let recent = store.recently_added_apps(now, 7, 6);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].name, "NewApp");
        assert_eq!(recent[1].name, "MidApp");
    }

    #[test]
    fn unchanged_index_refresh_keeps_generation_and_arc_pointers() {
        let make_app = |name: &str, secs: u64| SearchEntry {
            name: name.into(),
            subtitle: "App".into(),
            path: PathBuf::from(format!("C:\\{name}.lnk")),
            kind: EntryKind::App,
            initial: 'A',
            installed_secs: secs,
        };
        let make_recent = |name: &str| RecentEntry {
            name: name.into(),
            subtitle: "Doc".into(),
            path: PathBuf::from(format!("C:\\{name}.txt")),
            is_app: false,
            modified_secs: 100,
        };
        let mut store = IndexStore::default();
        assert!(store.update_apps_and_recent(vec![make_app("Alpha", 10)], vec![make_recent("Notes")]));
        let gen_after_init = store.generation;
        let apps_ptr = Arc::as_ptr(&store.apps);
        let recent_ptr = Arc::as_ptr(&store.recent);

        assert!(!store.update_apps_and_recent(vec![make_app("Alpha", 10)], vec![make_recent("Notes")]));
        assert_eq!(store.generation, gen_after_init);
        assert_eq!(Arc::as_ptr(&store.apps), apps_ptr);
        assert_eq!(Arc::as_ptr(&store.recent), recent_ptr);

        assert!(store.update_files(vec![make_app("Readme", 0)]));
        let files_ptr = Arc::as_ptr(&store.files);
        let gen_after_files = store.generation;
        assert!(!store.update_files(vec![make_app("Readme", 0)]));
        assert_eq!(store.generation, gen_after_files);
        assert_eq!(Arc::as_ptr(&store.files), files_ptr);

        assert!(store.update_apps_and_recent(vec![make_app("Alpha", 20)], vec![make_recent("Notes")]));
        assert_eq!(store.generation, gen_after_files + 1);
        assert_ne!(Arc::as_ptr(&store.apps), apps_ptr);
    }

    #[test]
    fn pinyin_initials_and_word_acronyms_match_queries() {
        let app = |name: &str| SearchEntry {
            name: name.into(),
            subtitle: "App".into(),
            path: PathBuf::from(format!("{name}.lnk")),
            kind: EntryKind::App,
            initial: pinyin_initial(name),
            installed_secs: 0,
        };
        let index = IndexStore {
            apps: vec![
                app("微信"),
                app("网易云音乐"),
                app("腾讯QQ"),
                app("Visual Studio Code"),
            ]
            .into(),
            ..IndexStore::with_builtin_settings()
        };
        assert_eq!(index.search("wx", 5)[0].name, "微信");
        assert_eq!(index.search("wyyyl", 5)[0].name, "网易云音乐");
        assert_eq!(index.search("wyy", 5)[0].name, "网易云音乐");
        assert_eq!(index.search("txqq", 5)[0].name, "腾讯QQ");
        assert_eq!(index.search("vsc", 5)[0].name, "Visual Studio Code");
    }

    #[test]
    fn builtin_windows_settings_and_keyword_lookup_work() {
        let index = IndexStore::with_builtin_settings();
        assert!(index.settings.len() >= 25);
        let disp = index.search("fbl", 5);
        assert!(disp.iter().any(|e| e.kind == EntryKind::Setting && e.path == Path::new("ms-settings:display")));
        let bt = index.search("蓝牙", 5);
        assert!(bt.iter().any(|e| e.path == Path::new("ms-settings:bluetooth")));
        let proxy = index.search("proxy", 5);
        assert!(proxy.iter().any(|e| e.path == Path::new("ms-settings:network-proxy")));
    }

    #[test]
    fn calc_formatting_and_unit_conversions_work() {
        assert_eq!(eval_calc_or_unit("0.1 + 0.2").as_deref(), Some("0.3"));
        assert_eq!(eval_calc_or_unit("128 × 1.15").as_deref(), Some("147.2"));
        assert_eq!(eval_calc_or_unit("2^10").as_deref(), Some("1024"));
        assert_eq!(eval_calc_or_unit("3斤转kg").as_deref(), Some("1.5 kg"));
        assert_eq!(eval_calc_or_unit("2.5GB to MB").as_deref(), Some("2560 MB"));
        assert_eq!(eval_calc_or_unit("37c to f").as_deref(), Some("98.6 °F"));
        assert_eq!(eval_calc_or_unit("100 km -> mi").as_deref(), Some("62.137119 mi"));
        assert_eq!(eval_calc_or_unit("120分钟 换 小时").as_deref(), Some("2 h"));
        assert!(eval_calc_or_unit("10 kg to mb").is_none());
    }

    #[test]
    fn everything_list2_payload_parser_handles_valid_and_truncated_buffers() {
        let mut buf = Vec::new();
        let file_u16: Vec<u16> = r"D:\Work\report.pdf".encode_utf16().collect();
        let dir_u16: Vec<u16> = r"D:\Projects".encode_utf16().collect();
        let header_size = 20 + 2 * 8;
        let off0 = header_size as u32;
        let off1 = off0 + 4 + (file_u16.len() as u32) * 2;
        for w in [2u32, 2, 0, EVERYTHING_IPC_QUERY2_REQUEST_FULL_PATH_AND_NAME, EVERYTHING_IPC_SORT_NAME_ASCENDING] {
            buf.extend_from_slice(&w.to_le_bytes());
        }
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&off0.to_le_bytes());
        buf.extend_from_slice(&EVERYTHING_IPC_FOLDER.to_le_bytes());
        buf.extend_from_slice(&off1.to_le_bytes());

        buf.extend_from_slice(&(file_u16.len() as u32).to_le_bytes());
        for u in &file_u16 {
            buf.extend_from_slice(&u.to_le_bytes());
        }
        buf.extend_from_slice(&(dir_u16.len() as u32).to_le_bytes());
        for u in &dir_u16 {
            buf.extend_from_slice(&u.to_le_bytes());
        }

        let parsed = parse_everything_list2_payload(&buf);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "report.pdf");
        assert_eq!(parsed[0].kind, EntryKind::File);
        assert_eq!(parsed[1].name, "Projects");
        assert_eq!(parsed[1].kind, EntryKind::Folder);

        assert!(parse_everything_list2_payload(&buf[..10]).is_empty());
        assert!(parse_everything_list2_payload(&buf[..buf.len() - 4]).len() <= 1);
    }
}
