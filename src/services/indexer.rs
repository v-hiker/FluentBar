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
    pub recent: Arc<[RecentEntry]>,
    pub generation: u64,
}

/// Maps the first character of an application name to an A–Z / # index letter,
/// supporting full GB2312 Level-1 Chinese Pinyin initials via Windows CP936.
pub fn pinyin_initial(name: &str) -> char {
    let Some(ch) = name.trim().chars().next() else {
        return '#';
    };
    if ch.is_ascii_alphabetic() {
        return ch.to_ascii_uppercase();
    }
    if ch.is_ascii_digit() {
        return '#';
    }
    if !('\u{4E00}'..='\u{9FFF}').contains(&ch) {
        return '#';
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
            return matched;
        }
    }
    '#'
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
        let store = Arc::new(Mutex::new(Self::default()));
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
        for (position, entry) in self.apps.iter().chain(self.files.iter()).enumerate() {
            if let Some(s) = fuzzy_score(&entry.name, &q) {
                let bonus = if entry.kind == EntryKind::App { 25 } else { 0 };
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

pub fn fuzzy_score(target: &str, query_lower: &str) -> Option<i32> {
    let t = target.to_lowercase();
    if t == query_lower {
        return Some(200);
    }
    if t.starts_with(query_lower) {
        return Some(150);
    }
    if let Some(pos) = t.find(query_lower) {
        return Some(110 - (pos as i32).min(40));
    }
    let mut qi = query_lower.chars().peekable();
    let mut matched = 0i32;
    for ch in t.chars() {
        if let Some(&qch) = qi.peek() {
            if ch == qch {
                qi.next();
                matched += 1;
            }
        }
    }
    if qi.peek().is_none() && matched > 0 {
        Some(40 + matched)
    } else {
        None
    }
}

pub fn eval_math(expr: &str) -> Option<f64> {
    let clean: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.is_empty()
        || !clean.chars().any(|c| matches!(c, '+' | '-' | '*' | '/'))
        || !clean
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | '*' | '/' | '(' | ')'))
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
    let mut left = parse_factor(b, pos)?;
    while *pos < b.len() {
        match b[*pos] {
            b'*' => {
                *pos += 1;
                left *= parse_factor(b, pos)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_factor(b, pos)?;
                if rhs.abs() < f64::EPSILON {
                    return None;
                }
                left /= rhs;
            }
            _ => break,
        }
    }
    Some(left)
}

fn parse_factor(b: &[u8], pos: &mut usize) -> Option<f64> {
    if *pos >= b.len() {
        return None;
    }
    if b[*pos] == b'-' {
        *pos += 1;
        return Some(-parse_factor(b, pos)?);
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
}
