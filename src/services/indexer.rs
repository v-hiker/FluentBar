use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::WideCharToMultiByte;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::native::WM_APP_INDEX_UPDATED;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    App,
    File,
    Folder,
}

#[derive(Debug, Clone)]
pub struct SearchEntry {
    pub name: String,
    pub subtitle: String,
    pub path: PathBuf,
    pub kind: EntryKind,
    pub initial: char,
}

#[derive(Debug, Clone)]
pub struct RecentEntry {
    pub name: String,
    pub subtitle: String,
    pub path: PathBuf,
    pub is_app: bool,
    pub modified_secs: u64,
}

#[derive(Debug, Clone, Default)]
pub struct IndexStore {
    pub apps: Vec<SearchEntry>,
    pub files: Vec<SearchEntry>,
    pub recent: Vec<RecentEntry>,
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

impl IndexStore {
    pub fn start_background(notify_hwnd: Option<HWND>) -> Arc<Mutex<Self>> {
        let store = Arc::new(Mutex::new(Self::default()));
        let bg = Arc::clone(&store);
        let raw = notify_hwnd.map(|h| h.0 as isize).unwrap_or(0);

        std::thread::Builder::new()
            .name("fluentbar-indexer".into())
            .spawn(move || {
                let apps = scan_start_menu_apps();
                let recent = scan_recent_items(12);
                if let Ok(mut g) = bg.lock() {
                    g.apps = apps;
                    g.recent = recent;
                }
                if raw != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(raw as *mut _), WM_APP_INDEX_UPDATED, WPARAM(0), LPARAM(0));
                    }
                }
                let files = scan_user_files();
                if let Ok(mut g) = bg.lock() {
                    g.files = files;
                }
                if raw != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(raw as *mut _), WM_APP_INDEX_UPDATED, WPARAM(0), LPARAM(0));
                    }
                }
            })
            .ok();

        store
    }

    pub fn search(&self, query: &str, max_results: usize) -> Vec<SearchEntry> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.apps.iter().take(max_results).cloned().collect();
        }
        let mut scored: Vec<(i32, &SearchEntry)> = Vec::new();
        for entry in self.apps.iter().chain(self.files.iter()) {
            if let Some(s) = fuzzy_score(&entry.name, &q) {
                let bonus = if entry.kind == EntryKind::App { 25 } else { 0 };
                scored.push((s + bonus, entry));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.len().cmp(&b.1.name.len())));
        scored.into_iter().take(max_results).map(|(_, e)| e.clone()).collect()
    }
}

pub fn scan_start_menu_apps() -> Vec<SearchEntry> {
    let mut roots = Vec::new();
    if let Some(pd) = std::env::var_os("ProgramData").map(PathBuf::from) {
        roots.push(pd.join("Microsoft").join("Windows").join("Start Menu").join("Programs"));
    }
    if let Some(ad) = std::env::var_os("APPDATA").map(PathBuf::from) {
        roots.push(ad.join("Microsoft").join("Windows").join("Start Menu").join("Programs"));
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        collect_apps_recursive(&root, &mut out, &mut seen, 0);
    }
    collect_appsfolder_uwp_apps(&mut out, &mut seen);
    out.sort_by(|a, b| {
        let key_a = if a.initial == '#' { '~' } else { a.initial };
        let key_b = if b.initial == '#' { '~' } else { b.initial };
        key_a.cmp(&key_b).then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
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
        out.push(SearchEntry {
            name,
            subtitle,
            path: p,
            kind: EntryKind::App,
            initial,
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
}
