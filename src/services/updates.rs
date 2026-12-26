use std::cmp::Ordering;
use std::ffi::{c_int, c_void};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::config::{Config, UpdateChannel, UpdateRoute};
use crate::i18n::Lang;
use crate::native::{to_wide, WM_APP_UPDATE_READY};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const OFFICIAL_GITHUB_REPO: &str = "v-hiker/FluentBar";

pub const PROXY_PRESETS: [&str; 3] = [
    "https://gh-proxy.com/",
    "https://gh-proxy.org/",
    "https://ghfast.top/",
];

const MIN_UPDATE_EXE_BYTES: usize = 256 * 1024;
const MAX_UPDATE_EXE_BYTES: usize = 128 * 1024 * 1024;
const UPDATES_SUBDIR: &str = "updates";
const PENDING_META_FILE: &str = "pending.toml";

static UPDATE_GEN: AtomicU64 = AtomicU64::new(1);
static DOWNLOAD_CANCEL: AtomicBool = AtomicBool::new(false);
static APPLY_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub name: String,
    pub html_url: String,
    pub published_at: String,
    pub prerelease: bool,
    pub body: String,
    pub asset_name: String,
    pub asset_download_url: String,
    #[serde(default)]
    pub asset_size: u64,
    #[serde(default)]
    pub checksum_asset_url: String,
    #[serde(default)]
    pub expected_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateStatus {
    #[default]
    NotConfigured,
    Idle,
    Checking,
    UpToDate {
        checked_at: String,
        latest_tag: String,
        html_url: String,
        source: String,
    },
    Available {
        info: ReleaseInfo,
        checked_at: String,
        source: String,
    },
    Downloading {
        info: ReleaseInfo,
        received: u64,
        total: u64,
        source: String,
    },
    Ready {
        info: ReleaseInfo,
        staged_path: PathBuf,
        sha256: String,
        size: u64,
        source: String,
    },
    Installing {
        version: String,
    },
    Error {
        message: String,
        checked_at: String,
    },
}

fn is_valid_repo_segment(seg: &str) -> bool {
    if seg.is_empty() || seg.len() > 100 || seg == "." || seg == ".." {
        return false;
    }
    seg.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Normalizes user input such as `owner/repo` or `https://github.com/owner/repo.git`
/// into strict `owner/repo` form, rejecting path traversal or invalid URLs.
pub fn normalize_github_repo(input: &str) -> Option<String> {
    let mut s = input.trim();
    if s.is_empty() {
        return None;
    }
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "github.com/",
        "https://www.github.com/",
        "http://www.github.com/",
        "www.github.com/",
    ] {
        if s.get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(prefix)) {
            s = &s[prefix.len()..];
            break;
        }
    }
    s = s.trim_start_matches('/').trim_end_matches('/');
    let s = s.split(['?', '#']).next().unwrap_or(s);
    let mut parts = s.split('/').filter(|p| !p.is_empty());
    let owner = parts.next()?.trim();
    let repo_raw = parts.next()?.trim();
    let repo = repo_raw.strip_suffix(".git").unwrap_or(repo_raw);
    if !is_valid_repo_segment(owner) || !is_valid_repo_segment(repo) {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

/// Resolves configured repository slug or falls back to `OFFICIAL_GITHUB_REPO`.
pub fn resolve_update_repo(configured: &str) -> String {
    normalize_github_repo(configured).unwrap_or_else(|| OFFICIAL_GITHUB_REPO.to_string())
}

/// Returns `(repo_url, releases_url, issues_url)` for a normalized or raw GitHub repository slug.
pub fn github_repo_urls(repo: &str) -> Option<(String, String, String)> {
    let norm = normalize_github_repo(repo)?;
    let base = format!("https://github.com/{norm}");
    let releases = format!("{base}/releases");
    let issues = format!("{base}/issues");
    Some((base, releases, issues))
}

/// Returns `(base_url, issues_url, discussions_url, releases_url)` using backend fallback when empty.
pub fn github_repo_urls_full(repo: &str) -> (String, String, String, String) {
    let norm = resolve_update_repo(repo);
    let base = format!("https://github.com/{norm}");
    let issues = format!("{base}/issues");
    let discussions = format!("{base}/discussions");
    let releases = format!("{base}/releases");
    (base, issues, discussions, releases)
}

pub fn proxy_display_name(proxy: &str) -> &str {
    proxy
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
}

pub fn build_download_url(raw_url: &str, route: UpdateRoute, preferred_proxy: &str) -> String {
    let clean = raw_url.trim();
    if route == UpdateRoute::Direct || !is_safe_github_web_url(clean) {
        return clean.to_string();
    }
    if route == UpdateRoute::ProxyOnly {
        let pref = preferred_proxy.trim();
        let proxy = PROXY_PRESETS
            .iter()
            .copied()
            .find(|p| p.eq_ignore_ascii_case(pref))
            .unwrap_or(PROXY_PRESETS[0]);
        return format!("{proxy}{clean}");
    }
    clean.to_string()
}

pub fn is_allowed_external_url(url: &str) -> bool {
    let trimmed = url.trim();
    if is_safe_github_web_url(trimmed) {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    PROXY_PRESETS.iter().any(|p| {
        low.starts_with(p)
            && is_safe_github_web_url(&trimmed[p.len()..])
    })
}

pub fn current_version_changelog(lang: Lang) -> (&'static str, &'static [&'static str]) {
    if lang == Lang::ZhCn {
        (
            concat!("Batten v", env!("CARGO_PKG_VERSION"), " · 稳定版"),
            &[
                "• 参考 MIUI 的立体声通知提示音引擎：内置 11 套共 54 段动态不重复轮播预设（含经典默认、宿鸟流萤及雨林/草原/澳洲/极地动物音效），并重做为分组直点可视化音色画廊卡片（一点即播、连点换变体、实时显示试听物种）。",
                "• 新增任务栏右键「结束任务」Fluent 确认浮窗，展示待结束目标计数并提供可关闭的 confirm_end_task 设置项。",
                "• 强化 Explorer 启动接管就绪探测（Shell_TrayWnd 与 Win11 XAML Bridge 监测及看门狗安全守卫）以及托盘代理 UIPI 与 SHQueryUserNotificationState 跨权限安全转发。",
                "• 修复 InputSwitch 输入法模式检测与点击几何误差、补齐竖排任务栏输入法渲染，并改进 Win+X 系统工具与降权启动链路。",
            ],
        )
    } else {
        (
            concat!("Batten v", env!("CARGO_PKG_VERSION"), " · Stable"),
            &[
                "• MIUI-inspired 44.1 kHz stereo notification sound engine with 11 dynamic multi-variant presets (FadeIn, Droplets, Crystal, Pebble, Marimba, Wind Chime, Birds & Fireflies, Rainforest, Savanna, Australia, Arctic) plus a direct-click visual Sound Gallery Card with live variant auditioning.",
                "• Added a Fluent confirmation popover for taskbar End Task showing live target counts, paired with a configurable confirm_end_task toggle.",
                "• Hardened Explorer startup takeover readiness probing (Shell_TrayWnd / Win11 XAML bridge monitoring and watchdog safety) and tray proxy UIPI / SHQueryUserNotificationState forwarding.",
                "• Fixed InputSwitch IME mode detection & click geometry, added vertical taskbar IME rendering, and improved Win+X system tools and de-elevated launch handling.",
            ],
        )
    }
}

pub fn mit_license_text() -> &'static str {
    include_str!("../../LICENSE")
}

pub fn third_party_notices_text(lang: Lang) -> &'static str {
    if lang == Lang::ZhCn {
        "Batten 开源组件许可声明（依据 Cargo.toml 直接依赖）：\n\n\
         1. windows / windows-core (0.58)\n\
            Microsoft Windows API bindings for Rust\n\
            License: MIT OR Apache-2.0\n\
            https://github.com/microsoft/windows-rs\n\n\
         2. serde (1.x)\n\
            Serialization / deserialization framework for Rust\n\
            License: MIT OR Apache-2.0\n\
            https://github.com/serde-rs/serde\n\n\
         3. toml (0.8)\n\
            TOML configuration parser and serializer for Rust\n\
            License: MIT OR Apache-2.0\n\
            https://github.com/toml-rs/toml\n\n\
         4. serde_json (1.x)\n\
            JSON serialization / deserialization for Rust\n\
            License: MIT OR Apache-2.0\n\
            https://github.com/serde-rs/serde-json"
    } else {
        "Batten Third-Party Open Source Notices (direct Cargo.toml dependencies):\n\n\
         1. windows / windows-core (0.58)\n\
            Microsoft Windows API bindings for Rust\n\
            License: MIT OR Apache-2.0\n\
            https://github.com/microsoft/windows-rs\n\n\
         2. serde (1.x)\n\
            Serialization / deserialization framework for Rust\n\
            License: MIT OR Apache-2.0\n\
            https://github.com/serde-rs/serde\n\n\
         3. toml (0.8)\n\
            TOML configuration parser and serializer for Rust\n\
            License: MIT OR Apache-2.0\n\
            https://github.com/toml-rs/toml\n\n\
         4. serde_json (1.x)\n\
            JSON serialization / deserialization for Rust\n\
            License: MIT OR Apache-2.0\n\
            https://github.com/serde-rs/serde-json"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSemver {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

fn parse_semver(raw: &str) -> Option<ParsedSemver> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    if s.is_empty() {
        return None;
    }
    let no_build = s.split('+').next().unwrap_or(s);
    let (core, pre) = match no_build.split_once('-') {
        Some((c, p)) => (c, (!p.trim().is_empty()).then(|| p.trim().to_string())),
        None => (no_build, None),
    };
    let mut nums = core.split('.');
    let major = nums.next()?.parse::<u64>().ok()?;
    let minor = nums.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = nums.next().unwrap_or("0").parse::<u64>().ok()?;
    Some(ParsedSemver {
        major,
        minor,
        patch,
        pre,
    })
}

fn cmp_prerelease(a: &str, b: &str) -> Ordering {
    let pa: Vec<&str> = a.split('.').collect();
    let pb: Vec<&str> = b.split('.').collect();
    for i in 0..pa.len().max(pb.len()) {
        match (pa.get(i), pb.get(i)) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ia), Some(&ib)) => {
                let ord = match (ia.parse::<u64>(), ib.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => ia.cmp(ib),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
    Ordering::Equal
}

pub fn compare_semver(current: &str, candidate: &str) -> Ordering {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(a), Some(b)) => a
            .major
            .cmp(&b.major)
            .then_with(|| a.minor.cmp(&b.minor))
            .then_with(|| a.patch.cmp(&b.patch))
            .then_with(|| match (&a.pre, &b.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(pa), Some(pb)) => cmp_prerelease(pa, pb),
            }),
        _ => current.trim().cmp(candidate.trim()),
    }
}

fn skip_json_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn parse_json_string_at(src: &str, quote_pos: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(quote_pos).copied() != Some(b'"') {
        return None;
    }
    let mut i = quote_pos + 1;
    let mut out = String::new();
    while i < bytes.len() {
        if bytes[i] == b'"' {
            return Some((out, i + 1));
        }
        if bytes[i] == b'\\' {
            i += 1;
            if i >= bytes.len() {
                break;
            }
            match bytes[i] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'b' => out.push('\u{0008}'),
                b'f' => out.push('\u{000C}'),
                b'u' if i + 4 < bytes.len() => {
                    let hex = &src[i + 1..i + 5];
                    if let Ok(code) = u16::from_str_radix(hex, 16) {
                        // Handle surrogate pairs cleanly if present
                        if (0xD800..=0xDBFF).contains(&code)
                            && i + 10 < bytes.len()
                            && bytes[i + 5] == b'\\'
                            && bytes[i + 6] == b'u'
                        {
                            if let Ok(low) = u16::from_str_radix(&src[i + 7..i + 11], 16) {
                                if (0xDC00..=0xDFFF).contains(&low) {
                                    let combined = 0x10000
                                        + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                    if let Some(ch) = char::from_u32(combined) {
                                        out.push(ch);
                                    }
                                    i += 11;
                                    continue;
                                }
                            }
                        }
                        if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        }
                        i += 4;
                    }
                }
                other => out.push(other as char),
            }
            i += 1;
        } else {
            let rest = &src[i..];
            let ch = rest.chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

fn find_matching_delim(src: &str, start: usize, open: u8, close: u8) -> Option<usize> {
    let bytes = src.as_bytes();
    if bytes.get(start).copied() != Some(open) {
        return None;
    }
    let mut depth = 0usize;
    let mut in_str = false;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
        } else {
            if b == b'"' {
                in_str = true;
            } else if b == open {
                depth += 1;
            } else if b == close {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
        }
        i += 1;
    }
    None
}

fn extract_top_level_json_slices(obj_src: &str) -> Vec<(String, &str)> {
    let mut out = Vec::new();
    let bytes = obj_src.as_bytes();
    let mut i = skip_json_ws(bytes, 0);
    if bytes.get(i).copied() != Some(b'{') {
        return out;
    }
    i += 1;
    while i < bytes.len() {
        i = skip_json_ws(bytes, i);
        if i >= bytes.len() || bytes[i] == b'}' {
            break;
        }
        if bytes[i] == b',' {
            i += 1;
            continue;
        }
        if bytes[i] != b'"' {
            break;
        }
        let Some((key, after_key)) = parse_json_string_at(obj_src, i) else {
            break;
        };
        i = skip_json_ws(bytes, after_key);
        if bytes.get(i).copied() != Some(b':') {
            break;
        }
        i = skip_json_ws(bytes, i + 1);
        if i >= bytes.len() {
            break;
        }
        let val_start = i;
        let val_end = match bytes[i] {
            b'"' => {
                let Some((_, end)) = parse_json_string_at(obj_src, i) else {
                    break;
                };
                end
            }
            b'{' => {
                let Some(end) = find_matching_delim(obj_src, i, b'{', b'}') else {
                    break;
                };
                end
            }
            b'[' => {
                let Some(end) = find_matching_delim(obj_src, i, b'[', b']') else {
                    break;
                };
                end
            }
            _ => {
                let mut e = i;
                while e < bytes.len() && !matches!(bytes[e], b',' | b'}' | b']') {
                    e += 1;
                }
                e
            }
        };
        out.push((key, obj_src[val_start..val_end].trim()));
        i = val_end;
    }
    out
}

fn json_str_val(raw: &str) -> Option<String> {
    parse_json_string_at(raw.trim(), 0).map(|(s, _)| s)
}

fn is_safe_github_web_url(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    u.starts_with("https://github.com/") || u.starts_with("https://objects.githubusercontent.com/")
}

pub fn is_installer_asset_name(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low.ends_with(".exe") && (low.contains("setup") || low.contains("installer"))
}

fn is_checksum_asset_name(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low.ends_with(".sha256")
        || low.contains("sha256sums")
        || low == "checksums.txt"
        || low.ends_with(".sha256.txt")
}

fn asset_arch_matches_current(low: &str) -> i8 {
    let has_x64 = low.contains("x86_64") || low.contains("x64") || low.contains("amd64") || low.contains("win64");
    let has_arm64 = low.contains("arm64") || low.contains("aarch64");
    if cfg!(target_arch = "aarch64") {
        if has_arm64 { 1 } else if has_x64 { -1 } else { 0 }
    } else if has_x64 {
        1
    } else if has_arm64 {
        -1
    } else {
        0
    }
}

fn line_mentions_asset_name(line: &str, target_name_low: &str) -> bool {
    if target_name_low.is_empty() {
        return false;
    }
    line.split(|c: char| c.is_whitespace() || matches!(c, '`' | ':' | '=' | '(' | ')' | '*' | ',' | '[' | ']'))
        .any(|tok| {
            let clean = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | '`'));
            let file_part = clean.rsplit(['/', '\\']).next().unwrap_or(clean);
            file_part.eq_ignore_ascii_case(target_name_low)
        })
}

fn line_mentions_other_artifact(line: &str, target_name_low: &str) -> bool {
    line.split(|c: char| c.is_whitespace() || matches!(c, '`' | ':' | '=' | '(' | ')' | '*' | ',' | '[' | ']'))
        .any(|tok| {
            let clean = tok
                .trim_matches(|c: char| matches!(c, '"' | '\'' | '`'))
                .to_ascii_lowercase();
            let file_part = clean.rsplit(['/', '\\']).next().unwrap_or(&clean);
            (file_part.ends_with(".exe")
                || file_part.ends_with(".msi")
                || file_part.ends_with(".zip"))
                && (target_name_low.is_empty() || file_part != target_name_low)
        })
}

fn find_first_sha256_token(line: &str) -> Option<String> {
    for part in line.split(|c: char| c.is_whitespace() || matches!(c, '`' | ':' | '=' | '(' | ')' | ',')) {
        let clean = part.trim_matches(|c: char| matches!(c, '"' | '\'' | '`'));
        if clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(clean.to_ascii_lowercase());
        }
    }
    None
}

pub fn parse_sha256_from_text(text: &str, asset_name: &str) -> Option<String> {
    let target_name = asset_name.trim().to_ascii_lowercase();
    let extract_hex = |s: &str| -> Option<String> {
        let trimmed = s.trim();
        let tok: String = trimmed
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        if tok.len() == 64 && trimmed[tok.len()..].chars().next().is_none_or(|c| !c.is_ascii_hexdigit()) {
            Some(tok.to_ascii_lowercase())
        } else {
            None
        }
    };

    let mut unnamed_hash: Option<String> = None;
    let mut unnamed_count = 0usize;
    let mut saw_named_artifact = false;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !target_name.is_empty() && line_mentions_asset_name(line, &target_name) {
            if let Some(h) = find_first_sha256_token(line) {
                return Some(h);
            }
        }
        if line_mentions_other_artifact(line, &target_name) {
            saw_named_artifact = true;
            continue;
        }

        if let Some(h) = extract_hex(line) {
            let rest = line[64..].trim().trim_start_matches('*').trim();
            if rest.is_empty() {
                unnamed_hash = Some(h);
                unnamed_count += 1;
            } else {
                saw_named_artifact = true;
                if !target_name.is_empty() {
                    let file_part = rest.rsplit(['/', '\\']).next().unwrap_or(rest).to_ascii_lowercase();
                    if file_part == target_name {
                        return Some(h);
                    }
                }
            }
            continue;
        }

        let low = line.to_ascii_lowercase();
        if low.contains("sha256") || low.contains("sha-256") {
            if let Some(h) = find_first_sha256_token(line) {
                unnamed_hash = Some(h);
                unnamed_count += 1;
            }
        }
    }

    if !saw_named_artifact && unnamed_count == 1 {
        return unnamed_hash;
    }
    None
}

fn parse_single_release_object(obj_src: &str, prefer_installer: bool) -> Option<(ReleaseInfo, bool)> {
    let fields = extract_top_level_json_slices(obj_src);
    if fields.is_empty() {
        return None;
    }
    let find_raw = |k: &str| fields.iter().find(|(fk, _)| fk == k).map(|(_, v)| *v);
    let draft = find_raw("draft") == Some("true");
    let prerelease = find_raw("prerelease") == Some("true");
    let tag_name = find_raw("tag_name").and_then(json_str_val)?;
    if tag_name.trim().is_empty() {
        return None;
    }
    let name = find_raw("name")
        .and_then(json_str_val)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| tag_name.clone());
    let html_url = find_raw("html_url")
        .and_then(json_str_val)
        .filter(|u| is_safe_github_web_url(u))
        .unwrap_or_default();
    let published_raw = find_raw("published_at")
        .and_then(json_str_val)
        .unwrap_or_default();
    let published_at = published_raw
        .split('T')
        .next()
        .unwrap_or(&published_raw)
        .trim()
        .to_string();
    let body = find_raw("body")
        .and_then(json_str_val)
        .unwrap_or_default()
        .replace("\r\n", "\n");

    let mut asset_name = String::new();
    let mut asset_download_url = String::new();
    let mut asset_size = 0u64;
    let mut checksum_asset_url = String::new();
    let mut asset_digest = None;
    if let Some(assets_raw) = find_raw("assets") {
        let ab = assets_raw.as_bytes();
        let mut idx = skip_json_ws(ab, 0);
        if ab.get(idx).copied() == Some(b'[') {
            idx += 1;
            let mut best_rank = 0u8;
            let mut checksum_candidates: Vec<(String, String)> = Vec::new();
            while idx < ab.len() {
                idx = skip_json_ws(ab, idx);
                if idx >= ab.len() || ab[idx] == b']' {
                    break;
                }
                if ab[idx] == b',' {
                    idx += 1;
                    continue;
                }
                if ab[idx] != b'{' {
                    break;
                }
                let Some(end) = find_matching_delim(assets_raw, idx, b'{', b'}') else {
                    break;
                };
                let item = &assets_raw[idx..end];
                let af = extract_top_level_json_slices(item);
                let aname = af
                    .iter()
                    .find(|(k, _)| k == "name")
                    .and_then(|(_, v)| json_str_val(v))
                    .unwrap_or_default();
                let aurl = af
                    .iter()
                    .find(|(k, _)| k == "browser_download_url")
                    .and_then(|(_, v)| json_str_val(v))
                    .unwrap_or_default();
                let asize = af
                    .iter()
                    .find(|(k, _)| k == "size")
                    .and_then(|(_, v)| v.trim().parse::<u64>().ok())
                    .unwrap_or(0);
                if is_safe_github_web_url(&aurl) {
                    if is_checksum_asset_name(&aname) {
                        checksum_candidates.push((aname.clone(), aurl.clone()));
                    } else {
                        let low = aname.to_ascii_lowercase();
                        let arch = asset_arch_matches_current(&low);
                        let rank = if arch < 0 {
                            0
                        } else if low.ends_with(".exe") {
                            if prefer_installer {
                                if is_installer_asset_name(&low) {
                                    if arch > 0 { 6 } else { 5 }
                                } else if arch > 0 {
                                    4
                                } else {
                                    3
                                }
                            } else if is_installer_asset_name(&low) {
                                3
                            } else if arch > 0 {
                                5
                            } else {
                                4
                            }
                        } else if low.ends_with(".msi") {
                            2
                        } else if low.ends_with(".zip") {
                            1
                        } else {
                            0
                        };
                        if rank > best_rank {
                            best_rank = rank;
                            asset_name = aname;
                            asset_download_url = aurl;
                            asset_size = asize;
                            asset_digest = af.iter().find(|(k, _)| k == "digest")
                                .and_then(|(_, v)| json_str_val(v))
                                .and_then(|digest| {
                                    let hash = digest.strip_prefix("sha256:")?;
                                    (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
                                        .then(|| hash.to_ascii_lowercase())
                                });
                        }
                    }
                }
                idx = end;
            }
            let asset_low = asset_name.to_ascii_lowercase();
            for (cname, curl) in checksum_candidates {
                let clow = cname.to_ascii_lowercase();
                if clow == format!("{asset_low}.sha256") || clow == format!("{asset_low}.sha256.txt") {
                    checksum_asset_url = curl;
                    break;
                } else if checksum_asset_url.is_empty() && (clow == "checksums.txt" || clow.contains("sha256sums")) {
                    checksum_asset_url = curl;
                }
            }
        }
    }
    let expected_sha256 = asset_digest.or_else(|| parse_sha256_from_text(&body, &asset_name));

    Some((
        ReleaseInfo {
            tag_name,
            name,
            html_url,
            published_at,
            prerelease,
            body,
            asset_name,
            asset_download_url,
            asset_size,
            checksum_asset_url,
            expected_sha256,
        },
        draft,
    ))
}

/// Parses either a single GitHub release JSON object (`/releases/latest`)
/// or an array of releases (`/releases`), skipping drafts and (when `!include_prerelease`) prereleases.
pub fn parse_github_release_json_for_install(
    body: &str,
    include_prerelease: bool,
    prefer_installer: bool,
) -> Option<ReleaseInfo> {
    let trimmed = body.trim();
    if trimmed.starts_with('{') {
        let (info, draft) = parse_single_release_object(trimmed, prefer_installer)?;
        if draft || (!include_prerelease && info.prerelease) {
            return None;
        }
        return Some(info);
    }
    if trimmed.starts_with('[') {
        let bytes = trimmed.as_bytes();
        let mut idx = 1usize;
        while idx < bytes.len() {
            idx = skip_json_ws(bytes, idx);
            if idx >= bytes.len() || bytes[idx] == b']' {
                break;
            }
            if bytes[idx] == b',' {
                idx += 1;
                continue;
            }
            if bytes[idx] != b'{' {
                break;
            }
            let end = find_matching_delim(trimmed, idx, b'{', b'}')?;
            if let Some((info, draft)) = parse_single_release_object(&trimmed[idx..end], prefer_installer) {
                if !draft && (include_prerelease || !info.prerelease) {
                    return Some(info);
                }
            }
            idx = end;
        }
    }
    None
}

/// Parses GitHub release JSON preferring portable executables (legacy default).
pub fn parse_github_release_json(body: &str, include_prerelease: bool) -> Option<ReleaseInfo> {
    parse_github_release_json_for_install(body, include_prerelease, false)
}

fn strip_markdown_inline(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(close_br) = chars[i + 1..].iter().position(|&c| c == ']') {
                let br_end = i + 1 + close_br;
                if br_end + 1 < chars.len() && chars[br_end + 1] == '(' {
                    if let Some(close_par) = chars[br_end + 2..].iter().position(|&c| c == ')') {
                        let par_end = br_end + 2 + close_par;
                        for &c in &chars[i + 1..br_end] {
                            if c != '`' {
                                out.push(c);
                            }
                        }
                        i = par_end + 1;
                        continue;
                    }
                }
            }
        }
        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    let cleaned = out.trim();
    if let Some(stripped) = cleaned.strip_suffix(" ()") {
        stripped.trim().to_string()
    } else {
        cleaned.to_string()
    }
}

pub fn format_release_notes_preview(body: &str, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in body.lines() {
        if lines.len() >= max_lines {
            break;
        }
        let t = raw.trim();
        if t.is_empty()
            || t.starts_with("```")
            || t == "---"
            || t == "***"
            || t == "___"
        {
            continue;
        }
        let plain = strip_markdown_inline(
            t.trim_start_matches('#')
                .trim()
                .trim_start_matches(['-', '*', '•'])
                .trim(),
        );
        if plain.is_empty()
            || plain.starts_with("Full Changelog:")
            || plain.starts_with("完整变更对比：")
        {
            continue;
        }
        lines.push(format!("• {plain}"));
    }
    lines
}

pub fn local_md_hm_now() -> String {
    let st = unsafe { GetLocalTime() };
    format!("{:02}-{:02} {:02}:{:02}", st.wMonth, st.wDay, st.wHour, st.wMinute)
}

type HInternet = *mut c_void;
type FnWinHttpOpen = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, u32) -> HInternet;
type FnWinHttpSetTimeouts =
    unsafe extern "system" fn(HInternet, c_int, c_int, c_int, c_int) -> c_int;
type FnWinHttpConnect = unsafe extern "system" fn(HInternet, PCWSTR, u16, u32) -> HInternet;
type FnWinHttpOpenRequest =
    unsafe extern "system" fn(HInternet, PCWSTR, PCWSTR, PCWSTR, PCWSTR, *const PCWSTR, u32) -> HInternet;
type FnWinHttpSendRequest =
    unsafe extern "system" fn(HInternet, PCWSTR, u32, *const c_void, u32, u32, usize) -> c_int;
type FnWinHttpReceiveResponse = unsafe extern "system" fn(HInternet, *mut c_void) -> c_int;
type FnWinHttpQueryHeaders =
    unsafe extern "system" fn(HInternet, u32, PCWSTR, *mut c_void, *mut u32, *mut u32) -> c_int;
type FnWinHttpQueryDataAvailable = unsafe extern "system" fn(HInternet, *mut u32) -> c_int;
type FnWinHttpReadData =
    unsafe extern "system" fn(HInternet, *mut c_void, u32, *mut u32) -> c_int;
type FnWinHttpCloseHandle = unsafe extern "system" fn(HInternet) -> c_int;

struct WinHttpApi {
    open: FnWinHttpOpen,
    set_timeouts: FnWinHttpSetTimeouts,
    connect: FnWinHttpConnect,
    open_request: FnWinHttpOpenRequest,
    send_request: FnWinHttpSendRequest,
    receive_response: FnWinHttpReceiveResponse,
    query_headers: FnWinHttpQueryHeaders,
    query_data_available: FnWinHttpQueryDataAvailable,
    read_data: FnWinHttpReadData,
    close_handle: FnWinHttpCloseHandle,
}

fn winhttp() -> Option<&'static WinHttpApi> {
    static API: OnceLock<Option<WinHttpApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod =
            LoadLibraryExW(windows::core::w!("winhttp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                .ok()?;
        macro_rules! load {
            ($sym:expr, $ty:ty) => {{
                let p = GetProcAddress(hmod, PCSTR(concat!($sym, "\0").as_ptr()));
                p.map(|f| std::mem::transmute::<_, $ty>(f))
            }};
        }
        Some(WinHttpApi {
            open: load!("WinHttpOpen", FnWinHttpOpen)?,
            set_timeouts: load!("WinHttpSetTimeouts", FnWinHttpSetTimeouts)?,
            connect: load!("WinHttpConnect", FnWinHttpConnect)?,
            open_request: load!("WinHttpOpenRequest", FnWinHttpOpenRequest)?,
            send_request: load!("WinHttpSendRequest", FnWinHttpSendRequest)?,
            receive_response: load!("WinHttpReceiveResponse", FnWinHttpReceiveResponse)?,
            query_headers: load!("WinHttpQueryHeaders", FnWinHttpQueryHeaders)?,
            query_data_available: load!("WinHttpQueryDataAvailable", FnWinHttpQueryDataAvailable)?,
            read_data: load!("WinHttpReadData", FnWinHttpReadData)?,
            close_handle: load!("WinHttpCloseHandle", FnWinHttpCloseHandle)?,
        })
    })
    .as_ref()
}

fn fetch_github_json(path: &str) -> Result<(u32, String), String> {
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const MAX_BODY_BYTES: usize = 256 * 1024;

    let api = winhttp().ok_or_else(|| "winhttp.dll unavailable".to_string())?;
    unsafe {
        let ua = to_wide(&format!("Batten/{CURRENT_VERSION}"));
        let mut h_sess = (api.open)(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_sess.is_null() {
            h_sess = (api.open)(
                PCWSTR(ua.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
        }
        if h_sess.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        struct HandleGuard(*const WinHttpApi, HInternet);
        impl Drop for HandleGuard {
            fn drop(&mut self) {
                if !self.1.is_null() {
                    unsafe {
                        let _ = ((*self.0).close_handle)(self.1);
                    }
                }
            }
        }
        let _g_sess = HandleGuard(api, h_sess);
        let _ = (api.set_timeouts)(h_sess, 6000, 6000, 10000, 10000);

        let host = to_wide("api.github.com");
        let h_conn = (api.connect)(h_sess, PCWSTR(host.as_ptr()), 443, 0);
        if h_conn.is_null() {
            return Err("WinHttpConnect failed".to_string());
        }
        let _g_conn = HandleGuard(api, h_conn);

        let verb = to_wide("GET");
        let path_w = to_wide(path);
        let h_req = (api.open_request)(
            h_conn,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            return Err("WinHttpOpenRequest failed".to_string());
        }
        let _g_req = HandleGuard(api, h_req);

        let headers = to_wide("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n");
        let headers_len = (headers.len().saturating_sub(1)) as u32;
        if (api.send_request)(
            h_req,
            PCWSTR(headers.as_ptr()),
            headers_len,
            std::ptr::null(),
            0,
            0,
            0,
        ) == 0
        {
            return Err("Network request failed".to_string());
        }
        if (api.receive_response)(h_req, std::ptr::null_mut()) == 0 {
            return Err("No HTTP response".to_string());
        }

        let mut status_code: u32 = 0;
        let mut status_sz = std::mem::size_of::<u32>() as u32;
        let _ = (api.query_headers)(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            &mut status_code as *mut u32 as *mut c_void,
            &mut status_sz,
            std::ptr::null_mut(),
        );

        let mut buf: Vec<u8> = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if (api.query_data_available)(h_req, &mut avail) == 0 || avail == 0 {
                break;
            }
            let remaining = MAX_BODY_BYTES.saturating_sub(buf.len());
            if remaining == 0 {
                break;
            }
            let chunk_cap = (avail as usize).min(remaining).min(16384);
            let mut tmp = vec![0u8; chunk_cap];
            let mut read_n: u32 = 0;
            if (api.read_data)(
                h_req,
                tmp.as_mut_ptr() as *mut c_void,
                chunk_cap as u32,
                &mut read_n,
            ) == 0
                || read_n == 0
            {
                break;
            }
            buf.extend_from_slice(&tmp[..read_n as usize]);
        }

        Ok((status_code, String::from_utf8_lossy(&buf).to_string()))
    }
}

pub fn format_byte_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub fn parse_https_url(url: &str) -> Option<(String, u16, String)> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
        || trimmed.len() < 8
    {
        return None;
    }
    if !trimmed.get(..8)?.eq_ignore_ascii_case("https://") {
        return None;
    }
    let rest = &trimmed[8..];
    let slash_pos = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..slash_pos];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str.parse::<u16>().ok().filter(|&p| p > 0)?;
        (h, port)
    } else {
        (authority, 443)
    };
    if host.is_empty() || host.contains(':') {
        return None;
    }
    let path = if slash_pos < rest.len() {
        &rest[slash_pos..]
    } else {
        "/"
    };
    Some((host.to_string(), port, path.to_string()))
}

pub fn build_download_candidates(
    raw_url: &str,
    route: UpdateRoute,
    preferred_proxy: &str,
) -> Vec<(String, String)> {
    let clean = raw_url.trim();
    if clean.is_empty() {
        return Vec::new();
    }
    if route == UpdateRoute::Direct || !is_safe_github_web_url(clean) {
        let label = parse_https_url(clean)
            .map(|(h, _, _)| if h.eq_ignore_ascii_case("github.com") { "GitHub".to_string() } else { h })
            .unwrap_or_else(|| "GitHub".to_string());
        return vec![(clean.to_string(), label)];
    }

    let mut proxy_list: Vec<&'static str> = Vec::new();
    let pref = preferred_proxy.trim();
    if let Some(&first) = PROXY_PRESETS.iter().find(|p| p.eq_ignore_ascii_case(pref)) {
        proxy_list.push(first);
    }
    for &p in &PROXY_PRESETS {
        if !proxy_list.iter().any(|x| x.eq_ignore_ascii_case(p)) {
            proxy_list.push(p);
        }
    }

    let mut out = Vec::new();
    match route {
        UpdateRoute::Direct => {
            out.push((clean.to_string(), "GitHub".to_string()));
        }
        UpdateRoute::Auto => {
            out.push((clean.to_string(), "GitHub".to_string()));
            for p in proxy_list {
                out.push((format!("{p}{clean}"), proxy_display_name(p).to_string()));
            }
        }
        UpdateRoute::ProxyOnly => {
            for p in proxy_list {
                out.push((format!("{p}{clean}"), proxy_display_name(p).to_string()));
            }
        }
    }
    out
}

#[derive(Clone)]
pub struct Sha256Hasher {
    state: [u32; 8],
    len_bits: u64,
    buf: [u8; 64],
    buf_len: usize,
}

impl Sha256Hasher {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            len_bits: 0,
            buf: [0u8; 64],
            buf_len: 0,
        }
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
            0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
            0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
            0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
            0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
            0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
            0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(delta);
        }
    }

    pub fn update(&mut self, mut input: &[u8]) {
        self.len_bits = self.len_bits.wrapping_add((input.len() as u64).wrapping_mul(8));
        if self.buf_len > 0 {
            let need = (64 - self.buf_len).min(input.len());
            self.buf[self.buf_len..self.buf_len + need].copy_from_slice(&input[..need]);
            self.buf_len += need;
            input = &input[need..];
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.state, &block);
                self.buf_len = 0;
            }
        }
        while input.len() >= 64 {
            let block: &[u8; 64] = input[..64].try_into().expect("64-byte slice");
            Self::compress(&mut self.state, block);
            input = &input[64..];
        }
        if !input.is_empty() {
            self.buf[..input.len()].copy_from_slice(input);
            self.buf_len = input.len();
        }
    }

    pub fn finalize_hex(mut self) -> String {
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            Self::compress(&mut self.state, &block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&self.len_bits.to_be_bytes());
        let final_block = self.buf;
        Self::compress(&mut self.state, &final_block);
        let mut out = String::with_capacity(64);
        for word in self.state {
            use std::fmt::Write as _;
            let _ = write!(out, "{word:08x}");
        }
        out
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256Hasher::new();
    hasher.update(data);
    hasher.finalize_hex()
}

fn validate_pe_header_inner(bytes: &[u8], allow_x86_installer: bool) -> Result<(), String> {
    if bytes.len() < 0x100 {
        return Err("File is too small to be a valid Windows executable".to_string());
    }
    if &bytes[0..2] != b"MZ" {
        return Err("Invalid executable header (missing MZ signature)".to_string());
    }
    let e_lfanew = u32::from_le_bytes([bytes[0x3C], bytes[0x3D], bytes[0x3E], bytes[0x3F]]) as usize;
    if e_lfanew < 0x40 || e_lfanew.saturating_add(26) > bytes.len() {
        return Err("Corrupt PE header offset".to_string());
    }
    if &bytes[e_lfanew..e_lfanew + 4] != b"PE\0\0" {
        return Err("Invalid PE signature".to_string());
    }
    let coff = e_lfanew + 4;
    let machine = u16::from_le_bytes([bytes[coff], bytes[coff + 1]]);
    let expected_machine = if cfg!(target_arch = "aarch64") {
        0xAA64u16
    } else {
        0x8664u16
    };
    let characteristics = u16::from_le_bytes([bytes[coff + 18], bytes[coff + 19]]);
    if (characteristics & 0x0002) == 0 || (characteristics & 0x2000) != 0 {
        return Err("File is a DLL or non-executable PE image".to_string());
    }
    let opt = coff + 20;
    let opt_magic = u16::from_le_bytes([bytes[opt], bytes[opt + 1]]);
    if machine == expected_machine && opt_magic == 0x020B {
        return Ok(());
    }
    if allow_x86_installer && machine == 0x014C && opt_magic == 0x010B {
        return Ok(());
    }
    if machine != expected_machine {
        return Err(format!(
            "Architecture mismatch (expected {expected_machine:#06x}, got {machine:#06x})"
        ));
    }
    Err("Expected 64-bit PE32+ executable".to_string())
}

pub fn validate_pe_header_bytes(bytes: &[u8]) -> Result<(), String> {
    validate_pe_header_inner(bytes, false)
}

pub fn validate_pe_installer_header_bytes(bytes: &[u8]) -> Result<(), String> {
    validate_pe_header_inner(bytes, true)
}

pub fn validate_update_payload_bytes(bytes: &[u8], is_installer: bool) -> Result<(), String> {
    if bytes.len() < MIN_UPDATE_EXE_BYTES {
        return Err(format!(
            "Update package is unexpectedly small ({} bytes)",
            bytes.len()
        ));
    }
    if bytes.len() > MAX_UPDATE_EXE_BYTES {
        return Err(format!(
            "Update package exceeds maximum size ({} bytes)",
            bytes.len()
        ));
    }
    validate_pe_header_inner(bytes, is_installer)
}

pub fn validate_pe_executable_bytes(bytes: &[u8]) -> Result<(), String> {
    validate_update_payload_bytes(bytes, false)
}

fn sanitize_tag_for_filename(tag: &str) -> String {
    let cleaned: String = tag
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "release".to_string()
    } else {
        cleaned
    }
}

pub fn updates_cache_dir() -> PathBuf {
    Config::config_dir().join(UPDATES_SUBDIR)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PendingUpdateMeta {
    channel: UpdateChannel,
    source: String,
    staged_file: String,
    sha256: String,
    size: u64,
    info: ReleaseInfo,
}

fn clear_pending_files_in(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(PENDING_META_FILE));
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name.starts_with("staged-") && (name.ends_with(".exe") || name.ends_with(".part")) {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
    }
}

pub fn restore_pending_update(channel: UpdateChannel) -> Option<UpdateStatus> {
    let dir = updates_cache_dir();
    let meta_path = dir.join(PENDING_META_FILE);
    let raw = std::fs::read_to_string(&meta_path).ok()?;
    let pending: PendingUpdateMeta = match toml::from_str(&raw) {
        Ok(p) => p,
        Err(_) => {
            clear_pending_files_in(&dir);
            return None;
        }
    };
    if compare_semver(CURRENT_VERSION, &pending.info.tag_name) != Ordering::Less {
        clear_pending_files_in(&dir);
        return None;
    }
    if pending.channel != channel {
        return None;
    }
    let staged_name = Path::new(&pending.staged_file).file_name()?.to_str()?;
    let staged_path = dir.join(staged_name);
    let bytes = match std::fs::read(&staged_path) {
        Ok(b) => b,
        Err(_) => {
            clear_pending_files_in(&dir);
            return None;
        }
    };
    let is_installer = is_installer_asset_name(&pending.info.asset_name);
    if bytes.len() as u64 != pending.size
        || validate_update_payload_bytes(&bytes, is_installer).is_err()
        || !sha256_hex(&bytes).eq_ignore_ascii_case(&pending.sha256)
    {
        clear_pending_files_in(&dir);
        return None;
    }
    Some(UpdateStatus::Ready {
        info: pending.info,
        staged_path,
        sha256: pending.sha256,
        size: pending.size,
        source: pending.source,
    })
}

fn restore_pending_update_for_tag(tag: &str, channel: UpdateChannel) -> Option<UpdateStatus> {
    let status = restore_pending_update(channel)?;
    if let UpdateStatus::Ready { ref info, .. } = status {
        if compare_semver(&info.tag_name, tag) == Ordering::Equal {
            return Some(status);
        }
    }
    None
}

enum DownloadOutcome {
    Cancelled,
    HttpStatus(u32),
    Err(String),
}

fn download_https_to_memory(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    let (host_s, port, path_s) =
        parse_https_url(url).ok_or_else(|| "Invalid HTTPS URL".to_string())?;
    let api = winhttp().ok_or_else(|| "winhttp.dll unavailable".to_string())?;
    unsafe {
        let ua = to_wide(&format!("Batten/{CURRENT_VERSION}"));
        let mut h_sess = (api.open)(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_sess.is_null() {
            h_sess = (api.open)(
                PCWSTR(ua.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
        }
        if h_sess.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        struct HandleGuard(*const WinHttpApi, HInternet);
        impl Drop for HandleGuard {
            fn drop(&mut self) {
                if !self.1.is_null() {
                    unsafe {
                        let _ = ((*self.0).close_handle)(self.1);
                    }
                }
            }
        }
        let _g_sess = HandleGuard(api, h_sess);
        let _ = (api.set_timeouts)(h_sess, 6000, 6000, 10000, 15000);
        let host = to_wide(&host_s);
        let h_conn = (api.connect)(h_sess, PCWSTR(host.as_ptr()), port, 0);
        if h_conn.is_null() {
            return Err("WinHttpConnect failed".to_string());
        }
        let _g_conn = HandleGuard(api, h_conn);
        let verb = to_wide("GET");
        let path_w = to_wide(&path_s);
        let h_req = (api.open_request)(
            h_conn,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            return Err("WinHttpOpenRequest failed".to_string());
        }
        let _g_req = HandleGuard(api, h_req);
        if (api.send_request)(h_req, PCWSTR::null(), 0, std::ptr::null(), 0, 0, 0) == 0 {
            return Err("Network request failed".to_string());
        }
        if (api.receive_response)(h_req, std::ptr::null_mut()) == 0 {
            return Err("No HTTP response".to_string());
        }
        let mut status_code: u32 = 0;
        let mut status_sz = std::mem::size_of::<u32>() as u32;
        let _ = (api.query_headers)(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            &mut status_code as *mut u32 as *mut c_void,
            &mut status_sz,
            std::ptr::null_mut(),
        );
        if !(200..300).contains(&status_code) {
            return Err(format!("HTTP {status_code}"));
        }
        let mut buf: Vec<u8> = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if (api.query_data_available)(h_req, &mut avail) == 0 || avail == 0 {
                break;
            }
            let remaining = max_bytes.saturating_sub(buf.len());
            if remaining == 0 {
                break;
            }
            let chunk_cap = (avail as usize).min(remaining).min(16384);
            let mut tmp = vec![0u8; chunk_cap];
            let mut read_n: u32 = 0;
            if (api.read_data)(
                h_req,
                tmp.as_mut_ptr() as *mut c_void,
                chunk_cap as u32,
                &mut read_n,
            ) == 0
                || read_n == 0
            {
                break;
            }
            buf.extend_from_slice(&tmp[..read_n as usize]);
        }
        Ok(buf)
    }
}

fn download_https_to_file(
    url: &str,
    dest_part: &Path,
    expected_total_hint: u64,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<(u64, String), DownloadOutcome> {
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    if cancel.load(AtomicOrdering::Acquire) {
        return Err(DownloadOutcome::Cancelled);
    }
    let (host_s, port, path_s) =
        parse_https_url(url).ok_or_else(|| DownloadOutcome::Err("Invalid HTTPS URL".to_string()))?;
    let api = winhttp().ok_or_else(|| DownloadOutcome::Err("winhttp.dll unavailable".to_string()))?;
    unsafe {
        let ua = to_wide(&format!("Batten/{CURRENT_VERSION}"));
        let mut h_sess = (api.open)(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_sess.is_null() {
            h_sess = (api.open)(
                PCWSTR(ua.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
        }
        if h_sess.is_null() {
            return Err(DownloadOutcome::Err("WinHttpOpen failed".to_string()));
        }
        struct HandleGuard(*const WinHttpApi, HInternet);
        impl Drop for HandleGuard {
            fn drop(&mut self) {
                if !self.1.is_null() {
                    unsafe {
                        let _ = ((*self.0).close_handle)(self.1);
                    }
                }
            }
        }
        let _g_sess = HandleGuard(api, h_sess);
        let _ = (api.set_timeouts)(h_sess, 8000, 10000, 15000, 60000);

        let host = to_wide(&host_s);
        let h_conn = (api.connect)(h_sess, PCWSTR(host.as_ptr()), port, 0);
        if h_conn.is_null() {
            return Err(DownloadOutcome::Err("WinHttpConnect failed".to_string()));
        }
        let _g_conn = HandleGuard(api, h_conn);

        let verb = to_wide("GET");
        let path_w = to_wide(&path_s);
        let h_req = (api.open_request)(
            h_conn,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            return Err(DownloadOutcome::Err("WinHttpOpenRequest failed".to_string()));
        }
        let _g_req = HandleGuard(api, h_req);

        let headers = to_wide("Accept: application/octet-stream\r\n");
        let headers_len = (headers.len().saturating_sub(1)) as u32;
        if (api.send_request)(
            h_req,
            PCWSTR(headers.as_ptr()),
            headers_len,
            std::ptr::null(),
            0,
            0,
            0,
        ) == 0
        {
            return Err(DownloadOutcome::Err("Network request failed".to_string()));
        }
        if (api.receive_response)(h_req, std::ptr::null_mut()) == 0 {
            return Err(DownloadOutcome::Err("No HTTP response".to_string()));
        }

        let mut status_code: u32 = 0;
        let mut status_sz = std::mem::size_of::<u32>() as u32;
        let _ = (api.query_headers)(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            &mut status_code as *mut u32 as *mut c_void,
            &mut status_sz,
            std::ptr::null_mut(),
        );
        if !(200..300).contains(&status_code) {
            return Err(DownloadOutcome::HttpStatus(status_code));
        }

        let mut content_len_u32: u32 = 0;
        let mut cl_sz = std::mem::size_of::<u32>() as u32;
        let total = if (api.query_headers)(
            h_req,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            &mut content_len_u32 as *mut u32 as *mut c_void,
            &mut cl_sz,
            std::ptr::null_mut(),
        ) != 0
            && content_len_u32 > 0
        {
            content_len_u32 as u64
        } else {
            expected_total_hint
        };

        if let Some(parent) = dest_part.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(dest_part)
            .map_err(|e| DownloadOutcome::Err(format!("Create temp file failed: {e}")))?;

        let mut hasher = Sha256Hasher::new();
        let mut received: u64 = 0;
        let mut tmp = vec![0u8; 64 * 1024];
        loop {
            if cancel.load(AtomicOrdering::Acquire) {
                return Err(DownloadOutcome::Cancelled);
            }
            let mut avail: u32 = 0;
            if (api.query_data_available)(h_req, &mut avail) == 0 {
                return Err(DownloadOutcome::Err("WinHttpQueryDataAvailable failed".to_string()));
            }
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(tmp.len());
            let mut read_n: u32 = 0;
            if (api.read_data)(
                h_req,
                tmp.as_mut_ptr() as *mut c_void,
                to_read as u32,
                &mut read_n,
            ) == 0
            {
                return Err(DownloadOutcome::Err("WinHttpReadData failed".to_string()));
            }
            if read_n == 0 {
                break;
            }
            let next_total = received.saturating_add(read_n as u64);
            if next_total > MAX_UPDATE_EXE_BYTES as u64 {
                return Err(DownloadOutcome::Err("Update payload exceeded 128 MiB limit".to_string()));
            }
            let chunk = &tmp[..read_n as usize];
            file.write_all(chunk)
                .map_err(|e| DownloadOutcome::Err(format!("Write temp file failed: {e}")))?;
            hasher.update(chunk);
            received = next_total;
            on_progress(received, total);
        }
        file.flush()
            .and_then(|_| file.sync_all())
            .map_err(|e| DownloadOutcome::Err(format!("Flush temp file failed: {e}")))?;
        Ok((received, hasher.finalize_hex()))
    }
}

pub fn cancel_update_download() {
    DOWNLOAD_CANCEL.store(true, AtomicOrdering::SeqCst);
}

pub fn start_in_app_update_download(
    info: ReleaseInfo,
    route: UpdateRoute,
    preferred_proxy: String,
    channel: UpdateChannel,
    lang: Lang,
    target_hwnd: HWND,
    shared: Arc<Mutex<UpdateStatus>>,
) {
    if info.asset_download_url.trim().is_empty() {
        return;
    }
    if let Ok(g) = shared.lock() {
        if matches!(*g, UpdateStatus::Downloading { .. } | UpdateStatus::Installing { .. }) {
            return;
        }
    }
    let gen = UPDATE_GEN.fetch_add(1, AtomicOrdering::SeqCst) + 1;
    DOWNLOAD_CANCEL.store(false, AtomicOrdering::SeqCst);
    let candidates = build_download_candidates(&info.asset_download_url, route, &preferred_proxy);
    let initial_source = candidates
        .first()
        .map(|(_, s)| s.clone())
        .unwrap_or_else(|| "GitHub".to_string());
    if let Ok(mut g) = shared.lock() {
        *g = UpdateStatus::Downloading {
            info: info.clone(),
            received: 0,
            total: info.asset_size,
            source: initial_source,
        };
    }
    let hwnd_raw = target_hwnd.0 as isize;
    let post_ready = move || unsafe {
        let _ = PostMessageW(
            HWND(hwnd_raw as *mut _),
            WM_APP_UPDATE_READY,
            WPARAM(0),
            LPARAM(0),
        );
    };
    post_ready();

    let _ = std::thread::Builder::new()
        .name("batten-update-download".into())
        .spawn(move || {
            let dir = updates_cache_dir();
            let _ = std::fs::create_dir_all(&dir);
            let staged_name = format!("staged-{}.exe", sanitize_tag_for_filename(&info.tag_name));
            let staged_path = dir.join(&staged_name);
            let part_path = dir.join(format!("{staged_name}.part"));

            if candidates.is_empty() {
                if UPDATE_GEN.load(AtomicOrdering::Acquire) == gen {
                    if let Ok(mut g) = shared.lock() {
                        *g = UpdateStatus::Error {
                            message: if lang == Lang::ZhCn {
                                "未找到有效的下载地址".to_string()
                            } else {
                                "No valid download URL found".to_string()
                            },
                            checked_at: local_md_hm_now(),
                        };
                    }
                    post_ready();
                }
                return;
            }

            let is_installer = is_installer_asset_name(&info.asset_name);
            let mut expected_sha = info.expected_sha256.clone();
            if expected_sha.is_none() && !info.checksum_asset_url.is_empty() {
                // Prefer direct GitHub checksums before falling back to configured proxy routes.
                let mut cs_urls = build_download_candidates(
                    &info.checksum_asset_url,
                    UpdateRoute::Direct,
                    &preferred_proxy,
                );
                if route != UpdateRoute::Direct {
                    for (u, s) in build_download_candidates(&info.checksum_asset_url, route, &preferred_proxy) {
                        if !cs_urls.iter().any(|(eu, _)| eu == &u) {
                            cs_urls.push((u, s));
                        }
                    }
                }
                for (cs_url, _) in cs_urls {
                    if DOWNLOAD_CANCEL.load(AtomicOrdering::Acquire) {
                        break;
                    }
                    if let Ok(bytes) = download_https_to_memory(&cs_url, 128 * 1024) {
                        if let Some(h) = parse_sha256_from_text(&String::from_utf8_lossy(&bytes), &info.asset_name) {
                            expected_sha = Some(h);
                            break;
                        }
                    }
                }
            }

            let Some(expected_sha) = expected_sha else {
                if UPDATE_GEN.load(AtomicOrdering::Acquire) == gen {
                    if let Ok(mut g) = shared.lock() {
                        *g = UpdateStatus::Error {
                            message: if lang == Lang::ZhCn {
                                "无法获取该版本的 SHA-256 校验值，已拒绝下载安装以保障安全".to_string()
                            } else {
                                "Could not obtain SHA-256 checksum for this release; update aborted for safety".to_string()
                            },
                            checked_at: local_md_hm_now(),
                        };
                    }
                    post_ready();
                }
                return;
            };

            let mut succeeded: Option<(u64, String, String)> = None;
            let mut last_err = String::new();
            let mut cancelled = false;
            for (url, src) in &candidates {
                if UPDATE_GEN.load(AtomicOrdering::Acquire) != gen {
                    let _ = std::fs::remove_file(&part_path);
                    return;
                }
                let _ = std::fs::remove_file(&part_path);
                let mut last_ui = Instant::now() - Duration::from_secs(1);
                if let Ok(mut g) = shared.lock() {
                    if UPDATE_GEN.load(AtomicOrdering::Acquire) != gen {
                        return;
                    }
                    *g = UpdateStatus::Downloading {
                        info: info.clone(),
                        received: 0,
                        total: info.asset_size,
                        source: src.clone(),
                    };
                }
                post_ready();
                match download_https_to_file(
                    url,
                    &part_path,
                    info.asset_size,
                    &DOWNLOAD_CANCEL,
                    |received, total| {
                        if last_ui.elapsed() >= Duration::from_millis(120) {
                            last_ui = Instant::now();
                            if UPDATE_GEN.load(AtomicOrdering::Acquire) == gen {
                                if let Ok(mut g) = shared.lock() {
                                    *g = UpdateStatus::Downloading {
                                        info: info.clone(),
                                        received,
                                        total,
                                        source: src.clone(),
                                    };
                                }
                                post_ready();
                            }
                        }
                    },
                ) {
                    Ok((size, actual_sha)) => {
                        if info.asset_size > 0 && size != info.asset_size {
                            last_err = if lang == Lang::ZhCn {
                                format!("下载大小不完整（{size} / {} 字节）", info.asset_size)
                            } else {
                                format!("Incomplete download ({size} / {} bytes)", info.asset_size)
                            };
                            continue;
                        }
                        match std::fs::read(&part_path).map_err(|e| e.to_string()).and_then(|b| {
                            validate_update_payload_bytes(&b, is_installer)?;
                            Ok(b)
                        }) {
                            Ok(_) => {
                                if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
                                    last_err = if lang == Lang::ZhCn {
                                        "更新包 SHA-256 校验不匹配，已丢弃".to_string()
                                    } else {
                                        "Update package SHA-256 verification failed".to_string()
                                    };
                                    continue;
                                }
                                succeeded = Some((size, actual_sha, src.clone()));
                                break;
                            }
                            Err(e) => {
                                last_err = if lang == Lang::ZhCn {
                                    format!("下载文件不是有效的可执行程序（{e}）")
                                } else {
                                    format!("Downloaded payload is not a valid Windows executable ({e})")
                                };
                            }
                        }
                    }
                    Err(DownloadOutcome::Cancelled) => {
                        cancelled = true;
                        break;
                    }
                    Err(DownloadOutcome::HttpStatus(code)) => {
                        last_err = if lang == Lang::ZhCn {
                            format!("{src} 下载失败（HTTP {code}）")
                        } else {
                            format!("{src} failed (HTTP {code})")
                        };
                    }
                    Err(DownloadOutcome::Err(e)) => {
                        last_err = format!("{src}: {e}");
                    }
                }
            }

            if UPDATE_GEN.load(AtomicOrdering::Acquire) != gen {
                let _ = std::fs::remove_file(&part_path);
                return;
            }

            if cancelled {
                let _ = std::fs::remove_file(&part_path);
                if let Ok(mut g) = shared.lock() {
                    *g = UpdateStatus::Available {
                        info,
                        checked_at: local_md_hm_now(),
                        source: "GitHub".to_string(),
                    };
                }
                post_ready();
                return;
            }

            if let Some((size, sha256, source)) = succeeded {
                let _ = std::fs::remove_file(&staged_path);
                if let Err(e) = std::fs::rename(&part_path, &staged_path) {
                    let _ = std::fs::remove_file(&part_path);
                    if let Ok(mut g) = shared.lock() {
                        *g = UpdateStatus::Error {
                            message: if lang == Lang::ZhCn {
                                format!("写入暂存更新包失败：{e}")
                            } else {
                                format!("Failed to stage downloaded update: {e}")
                            },
                            checked_at: local_md_hm_now(),
                        };
                    }
                    post_ready();
                    return;
                }
                let mut stored_info = info;
                stored_info.expected_sha256 = Some(sha256.clone());
                let meta = PendingUpdateMeta {
                    channel,
                    source: source.clone(),
                    staged_file: staged_name,
                    sha256: sha256.clone(),
                    size,
                    info: stored_info.clone(),
                };
                if let Ok(toml_txt) = toml::to_string_pretty(&meta) {
                    let _ = crate::config::Config::write_toml_atomically(
                        &dir.join(PENDING_META_FILE),
                        &toml_txt,
                        None,
                    );
                }
                if let Ok(mut g) = shared.lock() {
                    *g = UpdateStatus::Ready {
                        info: stored_info,
                        staged_path,
                        sha256,
                        size,
                        source,
                    };
                }
                post_ready();
                return;
            }

            let _ = std::fs::remove_file(&part_path);
            if let Ok(mut g) = shared.lock() {
                *g = UpdateStatus::Error {
                    message: if last_err.is_empty() {
                        if lang == Lang::ZhCn {
                            "下载更新失败，请检查网络或代理设置".to_string()
                        } else {
                            "Failed to download update; check network or proxy".to_string()
                        }
                    } else {
                        last_err
                    },
                    checked_at: local_md_hm_now(),
                };
            }
            post_ready();
        });
}

#[derive(Debug, Clone)]
pub struct SwappedExecutable {
    pub target_exe: PathBuf,
    pub backup_path: PathBuf,
}

impl SwappedExecutable {
    pub fn rollback(&self) -> Result<(), String> {
        if !self.backup_path.exists() {
            return Err("Backup executable is missing".to_string());
        }
        let temp_bad = self
            .target_exe
            .with_file_name(format!("batten.failed.{}.tmp", std::process::id()));
        if self.target_exe.exists() {
            let _ = std::fs::remove_file(&temp_bad);
            if std::fs::rename(&self.target_exe, &temp_bad).is_err() {
                std::fs::remove_file(&self.target_exe)
                    .map_err(|e| format!("Failed to remove replaced executable: {e}"))?;
            }
        }
        let res = std::fs::rename(&self.backup_path, &self.target_exe)
            .map_err(|e| format!("Failed to restore backup executable: {e}"));
        if res.is_ok() {
            let _ = std::fs::remove_file(&temp_bad);
        }
        res
    }
}

struct UpdateHandle(HANDLE);

impl Drop for UpdateHandle {
    fn drop(&mut self) {
        unsafe { let _ = CloseHandle(self.0); }
    }
}

pub struct ApplyGuard {
    lock: UpdateHandle,
}

impl Drop for ApplyGuard {
    fn drop(&mut self) {
        unsafe { let _ = ReleaseMutex(self.lock.0); }
        APPLY_IN_PROGRESS.store(false, AtomicOrdering::SeqCst);
    }
}

pub fn try_begin_apply_update() -> Option<ApplyGuard> {
    if APPLY_IN_PROGRESS
        .compare_exchange(false, true, AtomicOrdering::SeqCst, AtomicOrdering::Acquire)
        .is_err()
    {
        return None;
    }
    let name = to_wide("Local\\FluentBar_ApplyUpdate");
    let lock = unsafe {
        CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok().and_then(|handle| {
            let already_exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let handle = UpdateHandle(handle);
            (!already_exists).then_some(handle)
        })
    };
    if let Some(lock) = lock {
        return Some(ApplyGuard { lock });
    }
    APPLY_IN_PROGRESS.store(false, AtomicOrdering::SeqCst);
    None
}

fn normalize_path_cmp(p: &Path) -> String {
    let resolved = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = resolved.to_string_lossy().to_ascii_lowercase();
    s.strip_prefix("\\\\?\\").unwrap_or(&s).to_string()
}

pub(crate) const DOWNLOADED_UPDATE_RETRY: &str = "--apply-downloaded-update";
pub(crate) const DOWNLOADED_UPDATE_CHILD: &str = "--downloaded-update-child";

fn strict_release_version(version: &str) -> Option<(u16, u16, u16)> {
    let mut components = version.split('.');
    let number = |part: &str| {
        if part.is_empty() || (part.starts_with('0') && part.len() != 1)
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            None
        } else {
            part.parse().ok()
        }
    };
    let version = (
        number(components.next()?)?,
        number(components.next()?)?,
        number(components.next()?)?,
    );
    components.next().is_none().then_some(version)
}

fn downloaded_version_can_replace(source_version: &str, installed_version: &str, running_source_version: &str) -> bool {
    match (
        strict_release_version(source_version),
        strict_release_version(installed_version),
        strict_release_version(running_source_version),
    ) {
        (Some(source), Some(installed), Some(running_source)) => {
            source == running_source && source > installed
        }
        _ => false,
    }
}

fn batten_product_version(path: &Path) -> Option<String> {
    let exe = path.to_str()?;
    let name = crate::taskbar::read_pe_version_string(exe, "ProductName")?;
    if !name.eq_ignore_ascii_case("Batten") && !name.eq_ignore_ascii_case("FluentBar") {
        return None;
    }
    crate::taskbar::read_pe_version_string(exe, "ProductVersion")
}

fn process_image_path(process: HANDLE) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PWSTR;
    use windows::Win32::System::Threading::{QueryFullProcessImageNameW, PROCESS_NAME_WIN32};
    let mut buffer = vec![0u16; 32_768];
    let mut len = buffer.len() as u32;
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len) }.ok()?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len as usize])))
}

fn open_process_query_token(process: HANDLE) -> Option<UpdateHandle> {
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::System::Threading::OpenProcessToken;
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
    Some(UpdateHandle(token))
}

fn tokens_belong_to_same_user(current: &UpdateHandle, previous: &UpdateHandle) -> bool {
    use std::mem::{size_of, size_of_val};
    use windows::Win32::Security::{EqualSid, GetTokenInformation, TokenUser, SECURITY_MAX_SID_SIZE, TOKEN_USER};
    const WORDS: usize = (size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize)
        .div_ceil(size_of::<usize>());
    let mut users = [[0usize; WORDS]; 2];
    for (token, buffer) in [current, previous].into_iter().zip(users.iter_mut()) {
        let mut returned = 0;
        let read = unsafe {
            GetTokenInformation(token.0, TokenUser, Some(buffer.as_mut_ptr().cast()),
                size_of_val(buffer) as u32, &mut returned)
        };
        if read.is_err() || returned < size_of::<TOKEN_USER>() as u32 {
            return false;
        }
    }
    let [current_sid, previous_sid] = users.each_ref().map(|buffer| unsafe {
        (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid
    });
    unsafe { EqualSid(current_sid, previous_sid) }.is_ok()
}

fn process_token_elevated(token: &UpdateHandle) -> Option<bool> {
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION};
    unsafe {
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0;
        GetTokenInformation(
            token.0, TokenElevation, Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut returned,
        ).ok()?;
        Some(elevation.TokenIsElevated != 0)
    }
}

fn request_downloaded_update_elevation(source: &Path, old_pid: u32) -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let source: Vec<u16> = source.as_os_str().encode_wide().chain([0]).collect();
    let args = to_wide(&format!("{DOWNLOADED_UPDATE_RETRY} {old_pid}"));
    let result = unsafe {
        ShellExecuteW(HWND::default(), windows::core::w!("runas"), PCWSTR(source.as_ptr()),
            PCWSTR(args.as_ptr()), PCWSTR::null(), SW_SHOWNORMAL)
    };
    if result.0 as isize > 32 {
        Ok(true)
    } else {
        Err("Windows did not authorize the downloaded update".to_string())
    }
}

fn duplicate_standard_process_token(process: HANDLE) -> Result<UpdateHandle, String> {
    use windows::Win32::Security::{
        DuplicateTokenEx, SecurityImpersonation, TokenPrimary, TOKEN_ASSIGN_PRIMARY,
        TOKEN_DUPLICATE, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::OpenProcessToken;
    unsafe {
        let mut source_token = HANDLE::default();
        OpenProcessToken(process, TOKEN_DUPLICATE | TOKEN_QUERY, &mut source_token)
            .map_err(|e| format!("Could not read the existing standard-user token: {e}"))?;
        let source_token = UpdateHandle(source_token);
        let mut primary = HANDLE::default();
        DuplicateTokenEx(
            source_token.0, TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_QUERY,
            None, SecurityImpersonation, TokenPrimary, &mut primary,
        ).map_err(|e| format!("Could not preserve the existing standard-user token: {e}"))?;
        Ok(UpdateHandle(primary))
    }
}

fn spawn_downloaded_update_process(
    executable: &Path,
    args: &[String],
    standard_token: Option<&UpdateHandle>,
) -> Result<(u32, UpdateHandle), String> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::IntoRawHandle;
    let Some(primary) = standard_token else {
        let child = std::process::Command::new(executable).args(args).spawn()
            .map_err(|error| format!("Could not launch {}: {error}", executable.display()))?;
        let pid = child.id();
        return Ok((pid, UpdateHandle(HANDLE(child.into_raw_handle()))));
    };
    use windows::core::PWSTR;
    use windows::Win32::System::Threading::{
        CreateProcessWithTokenW, LOGON_WITH_PROFILE, PROCESS_INFORMATION, STARTUPINFOW,
    };
    unsafe {
        // Arguments here are generated internally: flags and decimal HWND/PID values.
        let mut exe: Vec<u16> = executable.as_os_str().encode_wide().collect();
        let mut command_line = vec![b'"' as u16];
        command_line.extend_from_slice(&exe);
        command_line.extend_from_slice(&to_wide(&format!("\" {}", args.join(" "))));
        exe.push(0);
        let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessWithTokenW(
            primary.0, LOGON_WITH_PROFILE, PCWSTR(exe.as_ptr()), PWSTR(command_line.as_mut_ptr()),
            Default::default(), None, PCWSTR::null(), &si, &mut pi,
        ).map_err(|e| format!("Could not launch Batten as the existing standard user: {e}"))?;
        let _ = CloseHandle(pi.hThread);
        Ok((pi.dwProcessId, UpdateHandle(pi.hProcess)))
    }
}

fn update_window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

const TASKBAR_SESSION_PROPERTY: PCWSTR = windows::core::w!("FluentBarTaskbarSession");

pub(crate) fn publish_taskbar_session(hwnd: HWND, preview: bool) {
    use windows::Win32::UI::WindowsAndMessaging::SetPropW;
    let mode = if preview { 1 } else { 2 };
    let _ = unsafe { SetPropW(hwnd, TASKBAR_SESSION_PROPERTY, HANDLE(mode as *mut c_void)) };
}

fn previous_taskbar_session_is_preview(old_hwnd: HWND, old_pid: u32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetPropW, IsWindowVisible};
    match unsafe { GetPropW(old_hwnd, TASKBAR_SESSION_PROPERTY) }.0 as usize {
        1 => true,
        2 => false,
        // Older releases only expose their bars. Preview is visible alongside Explorer.
        _ => unsafe { FindWindowW(windows::core::w!("FluentBarOverlay"), PCWSTR::null()) }
            .is_ok_and(|hwnd| update_window_pid(hwnd) == old_pid && unsafe { IsWindowVisible(hwnd) }.as_bool())
            && crate::native::find_native_taskbars().into_iter()
                .any(|hwnd| unsafe { IsWindowVisible(hwnd) }.as_bool()),
    }
}

fn wait_for_downloaded_update(
    previous: HANDLE,
    replacement: HANDLE,
    replacement_pid: u32,
) -> bool {
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::WaitForSingleObject;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_NULL};
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if unsafe { WaitForSingleObject(replacement, 50) } == WAIT_OBJECT_0 {
            return false;
        }
        if unsafe { WaitForSingleObject(previous, 0) } != WAIT_OBJECT_0 {
            continue;
        }
        if let Ok(hwnd) = unsafe { FindWindowW(windows::core::w!("FluentBarController"), PCWSTR::null()) } {
            if update_window_pid(hwnd) == replacement_pid
                && unsafe {
                    SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 100, None)
                }.0 != 0
            {
                return true;
            }
        }
    }
    false
}

/// True means this launch was handled as an update. False preserves duplicate-launch behavior.
pub(crate) fn try_install_downloaded_update(old_hwnd: HWND, expected_pid: Option<u32>) -> Result<bool, String> {
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE,
    };
    let old_pid = update_window_pid(old_hwnd);
    if old_pid == 0 || old_pid == std::process::id() || expected_pid.is_some_and(|pid| pid != old_pid) {
        return Ok(false);
    }
    let Ok(previous) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, old_pid) }) else {
        return Ok(false);
    };
    let previous = UpdateHandle(previous);
    let source = std::env::current_exe().map_err(|error| error.to_string())?;
    let Some(target) = process_image_path(previous.0) else { return Ok(false) };
    if normalize_path_cmp(&source) == normalize_path_cmp(&target) {
        return Ok(false);
    }
    let (Some(new_version), Some(old_version)) = (
        batten_product_version(&source), batten_product_version(&target),
    ) else { return Ok(false) };
    if !downloaded_version_can_replace(&new_version, &old_version, CURRENT_VERSION) {
        return Ok(false);
    }

    let identity_error = "Could not verify that both Batten instances belong to the same Windows account";
    let current_token = open_process_query_token(unsafe { GetCurrentProcess() }).ok_or(identity_error)?;
    let previous_token = open_process_query_token(previous.0).ok_or(identity_error)?;
    if !tokens_belong_to_same_user(&current_token, &previous_token) {
        return Err(identity_error.into());
    }
    let old_elevated = process_token_elevated(&previous_token).ok_or("Could not identify the previous Batten privilege mode")?;
    let elevated = process_token_elevated(&current_token).ok_or("Could not identify the downloaded Batten privilege mode")?;
    if old_elevated && !elevated {
        return request_downloaded_update_elevation(&source, old_pid);
    }
    let Some(guard) = try_begin_apply_update() else { return Ok(true) };
    if update_window_pid(old_hwnd) != old_pid
        || batten_product_version(&target).as_deref() != Some(old_version.as_str())
    {
        return Ok(false);
    }
    let preview = previous_taskbar_session_is_preview(old_hwnd, old_pid);
    let standard_token = if elevated && !old_elevated {
        Some(duplicate_standard_process_token(previous.0)?)
    } else {
        None
    };
    let lang = Lang::resolve(crate::config::LanguagePref::Auto);
    let bytes = read_checked_executable(&source, None, lang)?;
    let swapped = match swap_executable_bytes(&bytes, &target, lang, true) {
        Ok(swapped) => swapped,
        Err(error) if error.needs_directory_access && !elevated => {
            drop(guard);
            return request_downloaded_update_elevation(&source, old_pid);
        }
        Err(error) => return Err(error.message),
    };

    let mode = if preview { "--keep-native" } else { "--replace-native" };
    let launch_args = [
        "--replace-existing".into(), "--handoff-hwnd".into(), (old_hwnd.0 as isize).to_string(),
        "--wait-pid".into(), old_pid.to_string(), "--background".into(),
        "--no-elevate-sync".into(), mode.into(), DOWNLOADED_UPDATE_CHILD.into(),
    ];
    let launch_error = match spawn_downloaded_update_process(&target, &launch_args, standard_token.as_ref()) {
        Ok((pid, replacement)) => {
            if wait_for_downloaded_update(previous.0, replacement.0, pid) {
                let _ = std::fs::remove_file(&swapped.backup_path);
                return Ok(true);
            }
            if unsafe { WaitForSingleObject(replacement.0, 0) } != WAIT_OBJECT_0 {
                unsafe {
                    let _ = TerminateProcess(replacement.0, 1);
                    if WaitForSingleObject(replacement.0, 3000) != WAIT_OBJECT_0 {
                        return Err(format!("New Batten did not finish starting; backup retained at {}", swapped.backup_path.display()));
                    }
                }
            }
            "New Batten did not finish starting".to_string()
        }
        Err(error) => error,
    };
    swapped.rollback()?;
    if unsafe { WaitForSingleObject(previous.0, 1000) } == WAIT_OBJECT_0 {
        let fallback_args = ["--background".into(), "--no-elevate-sync".into(), mode.into()];
        let _ = spawn_downloaded_update_process(&target, &fallback_args, standard_token.as_ref())?;
    }
    Err(launch_error)
}

pub fn prepare_and_swap_executable(
    source_path: &Path,
    expected_sha256: Option<&str>,
    target_exe: &Path,
    lang: Lang,
) -> Result<SwappedExecutable, String> {
    if normalize_path_cmp(source_path) == normalize_path_cmp(target_exe) {
        return Err(if lang == Lang::ZhCn {
            "所选文件与当前正在运行的程序路径相同，请选择新的版本文件".to_string()
        } else {
            "Selected file is identical to the currently running executable".to_string()
        });
    }
    let bytes = read_checked_executable(source_path, expected_sha256, lang)?;
    swap_executable_bytes(&bytes, target_exe, lang, false).map_err(|error| error.message)
}

fn read_checked_executable(
    source_path: &Path,
    expected_sha256: Option<&str>,
    lang: Lang,
) -> Result<Vec<u8>, String> {
    let file_size = std::fs::metadata(source_path)
        .map_err(|error| error.to_string())?
        .len();
    if file_size > MAX_UPDATE_EXE_BYTES as u64 {
        return Err(format!("Update package exceeds maximum size ({file_size} bytes)"));
    }
    let bytes = std::fs::read(source_path).map_err(|e| {
        if lang == Lang::ZhCn {
            format!("无法读取更新文件：{e}")
        } else {
            format!("Could not read update file: {e}")
        }
    })?;
    validate_pe_executable_bytes(&bytes).map_err(|e| {
        if lang == Lang::ZhCn {
            format!("更新包校验失败：{e}")
        } else {
            format!("Invalid update executable: {e}")
        }
    })?;
    if let Some(exp) = expected_sha256 {
        if !sha256_hex(&bytes).eq_ignore_ascii_case(exp) {
            return Err(if lang == Lang::ZhCn {
                "更新包在应用前已发生变化或校验和不匹配，请重新下载".to_string()
            } else {
                "Staged update changed on disk before install; please download again".to_string()
            });
        }
    }
    Ok(bytes)
}

struct SwapFailure {
    message: String,
    needs_directory_access: bool,
}

fn swap_executable_bytes(
    bytes: &[u8],
    target_exe: &Path,
    lang: Lang,
    downloaded: bool,
) -> Result<SwappedExecutable, SwapFailure> {
    let target_dir = target_exe.parent().ok_or_else(|| SwapFailure {
        message: if lang == Lang::ZhCn {
            "无法确定当前程序所在目录".to_string()
        } else {
            "Could not determine application directory".to_string()
        },
        needs_directory_access: false,
    })?;
    let pid = std::process::id();
    let new_tmp = target_dir.join(if downloaded {
        format!("batten.downloaded.{pid}.tmp")
    } else {
        format!("batten.new.{pid}.tmp")
    });
    let _ = std::fs::remove_file(&new_tmp);
    {
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&new_tmp)
            .map_err(|e| SwapFailure {
                message: if lang == Lang::ZhCn {
                    format!("无法在目标目录写入更新文件（可能需要写入权限或目录受保护）：{e}")
                } else {
                    format!("Cannot write into target folder: {e}")
                },
                needs_directory_access: e.kind() == std::io::ErrorKind::PermissionDenied,
            })?;
        f.write_all(bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| {
                let _ = std::fs::remove_file(&new_tmp);
                SwapFailure {
                    message: format!("Failed to write staged binary: {e}"),
                    needs_directory_access: false,
                }
            })?;
    }

    let default_old = target_dir.join("batten.old.exe");
    if !downloaded {
        let _ = std::fs::remove_file(&default_old);
    }
    let backup_path = if downloaded {
        target_dir.join(format!("batten.downloaded-backup.{pid}.exe"))
    } else if !default_old.exists() {
        default_old
    } else {
        target_dir.join(format!("batten.old.{pid}.exe"))
    };
    let _ = std::fs::remove_file(&backup_path);

    if let Err(e) = std::fs::rename(target_exe, &backup_path) {
        let _ = std::fs::remove_file(&new_tmp);
        return Err(SwapFailure {
            message: if lang == Lang::ZhCn {
                format!("无法替换当前程序文件：{e}")
            } else {
                format!("Could not move current executable out of the way: {e}")
            },
            needs_directory_access: e.kind() == std::io::ErrorKind::PermissionDenied,
        });
    }
    if let Err(e) = std::fs::rename(&new_tmp, target_exe) {
        let restored = std::fs::rename(&backup_path, target_exe);
        let _ = std::fs::remove_file(&new_tmp);
        let message = if let Err(restore_error) = &restored {
            format!("Could not install executable ({e}) or restore backup {}: {restore_error}", backup_path.display())
        } else if lang == Lang::ZhCn {
            format!("无法重命名新版本程序，已回滚原文件：{e}")
        } else {
            format!("Could not install new executable (rolled back): {e}")
        };
        return Err(SwapFailure {
            message,
            needs_directory_access: restored.is_ok() && e.kind() == std::io::ErrorKind::PermissionDenied,
        });
    }
    Ok(SwappedExecutable {
        target_exe: target_exe.to_path_buf(),
        backup_path,
    })
}

pub fn cleanup_old_update_artifacts_in(exe_dir: &Path, cache_dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(exe_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                let low = name.to_ascii_lowercase();
                if ["batten.", "fluentbar."].iter().any(|prefix| {
                    low.strip_prefix(prefix).is_some_and(|rest| {
                        (rest.starts_with("old.") && rest.ends_with(".exe"))
                            || ((rest.starts_with("new.") || rest.starts_with("failed.")) && rest.ends_with(".tmp"))
                    })
                }) {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
    if let Ok(raw) = std::fs::read_to_string(cache_dir.join(PENDING_META_FILE)) {
        let stale = toml::from_str::<PendingUpdateMeta>(&raw)
            .map(|m| compare_semver(CURRENT_VERSION, &m.info.tag_name) != Ordering::Less)
            .unwrap_or(true);
        if stale {
            clear_pending_files_in(cache_dir);
        }
    } else if let Ok(entries) = std::fs::read_dir(cache_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name.starts_with("staged-") && name.ends_with(".part") {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
    }
}

pub fn spawn_post_update_cleanup() {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let cache_dir = updates_cache_dir();
    let Some(dir) = exe_dir else {
        cleanup_old_update_artifacts_in(&cache_dir, &cache_dir);
        return;
    };
    let _ = std::thread::Builder::new()
        .name("batten-update-cleanup".into())
        .spawn(move || {
            for delay_ms in [0u64, 450, 1500] {
                if delay_ms > 0 {
                    std::thread::sleep(Duration::from_millis(delay_ms));
                }
                cleanup_old_update_artifacts_in(&dir, &cache_dir);
            }
        });
}

pub fn start_github_update_check(
    repo: String,
    channel: UpdateChannel,
    lang: Lang,
    target_hwnd: HWND,
    shared: Arc<Mutex<UpdateStatus>>,
) {
    let norm_repo = resolve_update_repo(&repo);

    if let Ok(mut g) = shared.lock() {
        if matches!(
            *g,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. } | UpdateStatus::Installing { .. }
        ) {
            return;
        }
        *g = UpdateStatus::Checking;
    }
    let gen = UPDATE_GEN.fetch_add(1, AtomicOrdering::SeqCst) + 1;

    let hwnd_raw = target_hwnd.0 as isize;
    let _ = std::thread::Builder::new()
        .name("batten-update-check".into())
        .spawn(move || {
            let include_pre = channel == UpdateChannel::Beta;
            let api_path = if include_pre {
                format!("/repos/{norm_repo}/releases?per_page=8")
            } else {
                format!("/repos/{norm_repo}/releases/latest")
            };
            let checked_at = local_md_hm_now();
            let fallback_releases = format!("https://github.com/{norm_repo}/releases");

            let prefer_installer = crate::services::install::is_installed_build();
            let new_status = match fetch_github_json(&api_path) {
                Ok((200, body)) => match parse_github_release_json_for_install(&body, include_pre, prefer_installer) {
                    Some(info) => {
                        if compare_semver(CURRENT_VERSION, &info.tag_name) == Ordering::Less {
                            if let Some(ready) = restore_pending_update_for_tag(&info.tag_name, channel) {
                                ready
                            } else {
                                UpdateStatus::Available {
                                    info,
                                    checked_at,
                                    source: "GitHub".to_string(),
                                }
                            }
                        } else {
                            let url = if info.html_url.is_empty() {
                                fallback_releases
                            } else {
                                info.html_url
                            };
                            UpdateStatus::UpToDate {
                                checked_at,
                                latest_tag: info.tag_name,
                                html_url: url,
                                source: "GitHub".to_string(),
                            }
                        }
                    }
                    None => UpdateStatus::UpToDate {
                        checked_at,
                        latest_tag: format!("v{CURRENT_VERSION}"),
                        html_url: fallback_releases,
                        source: "GitHub".to_string(),
                    },
                },
                Ok((404, _)) => UpdateStatus::Error {
                    message: if lang == Lang::ZhCn {
                        format!("仓库 {norm_repo} 尚未创建或暂无已发布的 Release（404）")
                    } else {
                        format!("Repository {norm_repo} not found or no releases published yet (404)")
                    },
                    checked_at,
                },
                Ok((403 | 429, _)) => UpdateStatus::Error {
                    message: if lang == Lang::ZhCn {
                        "GitHub API 访问受限，请稍后再试或直接前往 Releases 页面".to_string()
                    } else {
                        "GitHub API rate limit reached; try again later or open Releases".to_string()
                    },
                    checked_at,
                },
                Ok((code, _)) => UpdateStatus::Error {
                    message: if lang == Lang::ZhCn {
                        format!("检查更新失败（HTTP {code}）")
                    } else {
                        format!("Update check failed (HTTP {code})")
                    },
                    checked_at,
                },
                Err(_) => UpdateStatus::Error {
                    message: if lang == Lang::ZhCn {
                        "无法连接到 GitHub（api.github.com），请检查网络或代理设置".to_string()
                    } else {
                        "Could not connect to api.github.com; check network or proxy".to_string()
                    },
                    checked_at,
                },
            };

            if UPDATE_GEN.load(AtomicOrdering::Acquire) != gen {
                return;
            }
            if let Ok(mut g) = shared.lock() {
                if !matches!(
                    *g,
                    UpdateStatus::Downloading { .. } | UpdateStatus::Installing { .. }
                ) {
                    *g = new_status;
                }
            }
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_UPDATE_READY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloaded_update_requires_a_newer_release_matching_the_executed_version() {
        assert!(downloaded_version_can_replace("0.0.2", "0.0.1", "0.0.2"));
        assert!(downloaded_version_can_replace("0.0.10", "0.0.9", "0.0.10"));
        assert!(!downloaded_version_can_replace("0.0.2", "0.0.2", "0.0.2"));
        assert!(!downloaded_version_can_replace("0.0.1", "0.0.2", "0.0.1"));
        assert!(!downloaded_version_can_replace("0.0.3", "0.0.1", "0.0.2"));
        for invalid in ["", "0.1", "0.0.01", "0.0.2.0", "0.0.2-dev", "0.0.65536"] {
            assert!(!downloaded_version_can_replace(invalid, "0.0.1", "0.0.2"));
            assert!(!downloaded_version_can_replace("0.0.2", invalid, "0.0.2"));
        }
    }

    #[test]
    fn normalize_github_repo_accepts_valid_and_rejects_bad_inputs() {
        assert_eq!(
            normalize_github_repo("  owner/Batten "),
            Some("owner/Batten".to_string())
        );
        assert_eq!(
            normalize_github_repo("https://github.com/Ray-lea/Batten.git"),
            Some("Ray-lea/Batten".to_string())
        );
        assert_eq!(
            normalize_github_repo("github.com/org_1/my.bar/releases/latest"),
            Some("org_1/my.bar".to_string())
        );
        assert_eq!(normalize_github_repo(""), None);
        assert_eq!(normalize_github_repo("onlyone"), None);
        assert_eq!(normalize_github_repo("https://evil.com/a/b"), None);
        assert_eq!(normalize_github_repo("../bad"), None);
        assert_eq!(normalize_github_repo("owner/bad repo"), None);
        assert_eq!(normalize_github_repo("123456789012345678丰/bar"), None);

        let urls = github_repo_urls("https://github.com/demo/Batten").unwrap();
        assert_eq!(urls.0, "https://github.com/demo/Batten");
        assert_eq!(urls.1, "https://github.com/demo/Batten/releases");
        assert_eq!(urls.2, "https://github.com/demo/Batten/issues");
    }

    #[test]
    fn compare_semver_orders_releases_and_prereleases_accurately() {
        assert_eq!(compare_semver("0.0.1", "v0.0.2"), Ordering::Less);
        assert_eq!(compare_semver("0.0.1", "v0.0.1"), Ordering::Equal);
        assert_eq!(compare_semver("0.1.0", "v0.0.99"), Ordering::Greater);
        assert_eq!(compare_semver("0.1.0", "v0.2.0"), Ordering::Less);
        assert_eq!(compare_semver("0.1.0", "v0.1.0"), Ordering::Equal);
        assert_eq!(compare_semver("0.2.0", "v0.1.9"), Ordering::Greater);
        assert_eq!(compare_semver("1.0.0-beta.2", "v1.0.0-beta.10"), Ordering::Less);
        assert_eq!(compare_semver("1.0.0-beta.1", "v1.0.0"), Ordering::Less);
        assert_eq!(compare_semver("1.0.0", "v1.0.0-rc.1"), Ordering::Greater);
    }

    #[test]
    fn parse_github_release_json_handles_single_array_and_assets() {
        let single = r###"{
          "tag_name": "v0.2.0",
          "name": "Batten 0.2.0",
          "html_url": "https://github.com/demo/Batten/releases/tag/v0.2.0",
          "published_at": "2026-11-30T12:00:00Z",
          "draft": false,
          "prerelease": false,
          "body": "## Highlights\r\n- Adaptive settings UI\r\n- GitHub release updater",
          "assets": [
            {
              "name": "batten-0.2.0-x64.zip",
              "browser_download_url": "https://github.com/demo/Batten/releases/download/v0.2.0/batten-0.2.0-x64.zip"
            },
            {
              "name": "batten-setup.exe",
              "browser_download_url": "https://github.com/demo/Batten/releases/download/v0.2.0/batten-setup.exe"
            }
          ]
        }"###;
        let parsed = parse_github_release_json(single, false).expect("valid single release");
        assert_eq!(parsed.tag_name, "v0.2.0");
        assert_eq!(parsed.published_at, "2026-11-30");
        assert_eq!(parsed.asset_name, "batten-setup.exe");
        assert!(parsed.asset_download_url.ends_with("batten-setup.exe"));
        let preview = format_release_notes_preview(&parsed.body, 4);
        assert_eq!(preview.len(), 3);
        assert_eq!(preview[1], "• Adaptive settings UI");

        // Array: skips draft and prerelease when include_prerelease=false
        let list = r#"[
          {"tag_name":"v0.3.0-draft","draft":true,"prerelease":false,"html_url":"https://github.com/demo/Batten/releases/tag/v0.3.0-draft"},
          {"tag_name":"v0.3.0-beta.1","draft":false,"prerelease":true,"html_url":"https://github.com/demo/Batten/releases/tag/v0.3.0-beta.1"},
          {"tag_name":"v0.2.1","draft":false,"prerelease":false,"html_url":"https://github.com/demo/Batten/releases/tag/v0.2.1"}
        ]"#;
        assert_eq!(
            parse_github_release_json(list, false).unwrap().tag_name,
            "v0.2.1"
        );
        assert_eq!(
            parse_github_release_json(list, true).unwrap().tag_name,
            "v0.3.0-beta.1"
        );
    }

    #[test]
    fn parse_release_selects_portable_executable_and_its_checksum() {
        let release = r#"{
            "tag_name": "v0.0.2",
            "assets": [
                {"name":"checksums.txt","browser_download_url":"https://github.com/v-hiker/FluentBar/releases/download/v0.0.2/checksums.txt"},
                {"name":"Batten-setup.exe","browser_download_url":"https://github.com/v-hiker/FluentBar/releases/download/v0.0.2/Batten-setup.exe"},
                {"name":"Batten.exe","size":4000000,"browser_download_url":"https://github.com/v-hiker/FluentBar/releases/download/v0.0.2/Batten.exe"},
                {"name":"Batten.exe.sha256","browser_download_url":"https://github.com/v-hiker/FluentBar/releases/download/v0.0.2/Batten.exe.sha256"}
            ]
        }"#;
        let parsed = parse_github_release_json(release, false).expect("valid release");
        assert_eq!(parsed.tag_name, "v0.0.2");
        assert_eq!(parsed.asset_name, "Batten.exe");
        assert_eq!(parsed.asset_size, 4_000_000);
        assert!(parsed.asset_download_url.ends_with("/Batten.exe"));
        assert!(parsed.checksum_asset_url.ends_with("/Batten.exe.sha256"));
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(
            parse_sha256_from_text(&format!("{hash}  Batten.exe\n"), &parsed.asset_name)
                .as_deref(),
            Some(hash),
        );
    }

    #[test]
    fn backend_repo_proxy_routes_and_builtin_docs_work() {
        assert_eq!(resolve_update_repo(&Config::default().github_repo), "v-hiker/FluentBar");
        assert_eq!(resolve_update_repo("invalid"), "v-hiker/FluentBar");
        assert_eq!(resolve_update_repo("https://github.com/custom/bar"), "custom/bar");

        let (base, iss, disc, rel) = github_repo_urls_full("");
        assert_eq!(base, format!("https://github.com/{OFFICIAL_GITHUB_REPO}"));
        assert_eq!(iss, format!("{base}/issues"));
        assert_eq!(disc, format!("{base}/discussions"));
        assert_eq!(rel, format!("{base}/releases"));

        assert_eq!(proxy_display_name("https://gh-proxy.com/"), "gh-proxy.com");
        let raw_dl = "https://github.com/Batten/Batten/releases/download/v0.2.0/batten.exe";
        assert_eq!(
            build_download_url(raw_dl, UpdateRoute::Direct, PROXY_PRESETS[0]),
            raw_dl
        );
        assert_eq!(
            build_download_url(raw_dl, UpdateRoute::ProxyOnly, PROXY_PRESETS[2]),
            format!("{}{}", PROXY_PRESETS[2], raw_dl)
        );
        assert!(is_allowed_external_url(raw_dl));
        assert!(is_allowed_external_url(&format!("{}{}", PROXY_PRESETS[0], raw_dl)));
        assert!(!is_allowed_external_url("https://evil.example/foo.exe"));

        let (hdr, bullets) = current_version_changelog(Lang::ZhCn);
        assert!(hdr.contains(CURRENT_VERSION));
        assert!(bullets.len() >= 4);
        assert!(current_version_changelog(Lang::EnUs).0.contains(CURRENT_VERSION));
        assert!(mit_license_text().contains("MIT License"));
        assert!(third_party_notices_text(Lang::EnUs).contains("windows"));
    }

    #[test]
    fn release_digest_belongs_to_selected_asset_and_wrong_arch_is_skipped() {
        let other_arch = if cfg!(target_arch = "aarch64") { "x64" } else { "arm64" };
        let hash = "a".repeat(64);
        let release = format!(r#"{{
            "tag_name":"v1.0.0","assets":[
            {{"name":"Batten-{other_arch}.exe","browser_download_url":"https://github.com/o/r/wrong.exe"}},
            {{"name":"Batten.exe","browser_download_url":"https://github.com/o/r/Batten.exe","digest":"sha256:{hash}"}},
            {{"name":"other.exe.sha256","browser_download_url":"https://github.com/o/r/other.exe.sha256"}}
            ]}}"#);
        let info = parse_github_release_json(&release, false).unwrap();
        assert_eq!(info.asset_name, "Batten.exe");
        assert_eq!(info.expected_sha256.as_deref(), Some(hash.as_str()));
        assert!(info.checksum_asset_url.is_empty());
        let only_wrong_arch = format!(r#"{{"tag_name":"v1.0.0","assets":[
            {{"name":"Batten-{other_arch}.exe","browser_download_url":"https://github.com/o/r/wrong.exe"}}
        ]}}"#);
        assert!(parse_github_release_json(&only_wrong_arch, false).unwrap().asset_download_url.is_empty());
    }

    fn make_synthetic_pe(size: usize, machine: u16, dll: bool) -> Vec<u8> {
        let mut buf = vec![0u8; size.max(0x200)];
        buf[0] = b'M';
        buf[1] = b'Z';
        let e_lfanew: u32 = 0x80;
        buf[0x3C..0x40].copy_from_slice(&e_lfanew.to_le_bytes());
        let off = e_lfanew as usize;
        buf[off..off + 4].copy_from_slice(b"PE\0\0");
        let coff = off + 4;
        buf[coff..coff + 2].copy_from_slice(&machine.to_le_bytes());
        let chars: u16 = if dll { 0x2002 } else { 0x0002 };
        buf[coff + 18..coff + 20].copy_from_slice(&chars.to_le_bytes());
        let opt = coff + 20;
        buf[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        buf
    }

    #[test]
    fn sha256_matches_fips_test_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn parse_https_url_and_download_candidates_validate_strictly() {
        assert_eq!(
            parse_https_url("https://github.com/Batten/Batten/releases/download/v0.2.0/batten.exe"),
            Some((
                "github.com".to_string(),
                443,
                "/Batten/Batten/releases/download/v0.2.0/batten.exe".to_string()
            ))
        );
        assert_eq!(
            parse_https_url("https://gh-proxy.com:8443/path?a=1"),
            Some(("gh-proxy.com".to_string(), 8443, "/path?a=1".to_string()))
        );
        assert_eq!(parse_https_url("http://github.com/a/b"), None);
        assert_eq!(parse_https_url("https://user@github.com/a/b"), None);
        assert_eq!(parse_https_url("https://github.com/bad path"), None);
        assert_eq!(parse_https_url("七七七.invalid"), None);

        let raw_dl = "https://github.com/Batten/Batten/releases/download/v0.2.0/batten.exe";
        let auto_cands = build_download_candidates(raw_dl, UpdateRoute::Auto, PROXY_PRESETS[1]);
        assert_eq!(auto_cands.len(), 4);
        assert_eq!(auto_cands[0], (raw_dl.to_string(), "GitHub".to_string()));
        assert_eq!(auto_cands[1].1, "gh-proxy.org");

        let proxy_cands = build_download_candidates(raw_dl, UpdateRoute::ProxyOnly, PROXY_PRESETS[2]);
        assert_eq!(proxy_cands.len(), 3);
        assert_eq!(proxy_cands[0].1, "ghfast.top");
    }

    #[test]
    fn pe_header_validator_and_checksum_parser_work() {
        let cur_machine = if cfg!(target_arch = "aarch64") { 0xAA64u16 } else { 0x8664u16 };
        let other_machine = if cfg!(target_arch = "aarch64") { 0x8664u16 } else { 0xAA64u16 };

        let good = make_synthetic_pe(MIN_UPDATE_EXE_BYTES + 128, cur_machine, false);
        assert!(validate_pe_executable_bytes(&good).is_ok());
        assert!(validate_pe_executable_bytes(b"<html>404 Not Found</html>").is_err());

        let wrong_arch = make_synthetic_pe(MIN_UPDATE_EXE_BYTES + 128, other_machine, false);
        assert!(validate_pe_executable_bytes(&wrong_arch).is_err());

        let dll_pe = make_synthetic_pe(MIN_UPDATE_EXE_BYTES + 128, cur_machine, true);
        assert!(validate_pe_executable_bytes(&dll_pe).is_err());

        let h1 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let sums = format!("fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210  other.zip\n{h1} *batten-x64.exe\n");
        assert_eq!(parse_sha256_from_text(&sums, "batten-x64.exe"), Some(h1.to_string()));
        assert_eq!(parse_sha256_from_text(&format!("SHA256: `{}`", h1.to_ascii_uppercase()), "any.exe"), Some(h1.to_string()));
        assert_eq!(parse_sha256_from_text(h1, "any.exe"), Some(h1.to_string()));
    }

    #[test]
    fn prepare_and_swap_executable_swaps_rolls_back_and_cleans_up() {
        let machine = if cfg!(target_arch = "aarch64") { 0xAA64u16 } else { 0x8664u16 };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(1);
        let root = std::env::temp_dir().join(format!("batten-upd-test-{}-{stamp}", std::process::id()));
        let cache = root.join("cache");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&cache).unwrap();

        let target = root.join("batten.exe");
        let src = root.join("staged-v0.2.0.exe");
        let mut old_bytes = make_synthetic_pe(MIN_UPDATE_EXE_BYTES + 512, machine, false);
        old_bytes[0x200] = 0x11;
        let mut new_bytes = make_synthetic_pe(MIN_UPDATE_EXE_BYTES + 1024, machine, false);
        new_bytes[0x200] = 0x22;
        std::fs::write(&target, &old_bytes).unwrap();
        std::fs::write(&src, &new_bytes).unwrap();
        let new_sha = sha256_hex(&new_bytes);

        // Same-path rejection
        assert!(prepare_and_swap_executable(&target, None, &target, Lang::EnUs).is_err());

        // Checksum mismatch rejection
        assert!(prepare_and_swap_executable(
            &src,
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
            &target,
            Lang::EnUs
        ).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), old_bytes);

        // Successful swap
        let swapped = prepare_and_swap_executable(&src, Some(&new_sha), &target, Lang::EnUs).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), new_bytes);
        assert_eq!(std::fs::read(&swapped.backup_path).unwrap(), old_bytes);

        // Rollback restores original
        swapped.rollback().unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), old_bytes);
        assert!(!swapped.backup_path.exists());

        // Cleanup removes old/tmp artifacts
        std::fs::write(root.join("batten.old.exe"), b"old").unwrap();
        std::fs::write(root.join("batten.new.999.tmp"), b"tmp").unwrap();
        cleanup_old_update_artifacts_in(&root, &cache);
        assert!(!root.join("batten.old.exe").exists());
        assert!(!root.join("batten.new.999.tmp").exists());

        let downloaded = swap_executable_bytes(&new_bytes, &target, Lang::EnUs, true)
            .unwrap_or_else(|failure| panic!("{}", failure.message));
        cleanup_old_update_artifacts_in(&root, &cache);
        assert_eq!(std::fs::read(&downloaded.backup_path).unwrap(), old_bytes);
        downloaded.rollback().unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), old_bytes);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn release_notes_preview_cleans_conventional_markdown_and_skips_footer() {
        let body = "\
### ✨ Features
- **wifi**: inline password input box ([`288e4e0`](https://github.com/v-hiker/FluentBar/commit/288e4e0))

---
### 🐛 Bug Fixes
- **monitor**: fix light theme chip contrast

**Full Changelog**: https://github.com/v-hiker/FluentBar/compare/v0.0.2...v0.0.3";
        let preview = format_release_notes_preview(body, 6);
        assert_eq!(
            preview,
            vec![
                "• ✨ Features",
                "• wifi: inline password input box (288e4e0)",
                "• 🐛 Bug Fixes",
                "• monitor: fix light theme chip contrast",
            ]
        );
    }

    #[test]
    fn parse_release_prefers_installer_when_installed_and_portable_when_portable() {
        let release = r#"{
            "tag_name": "v0.0.4",
            "assets": [
                {"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/v-hiker/FluentBar/releases/download/v0.0.4/SHA256SUMS.txt"},
                {"name":"Batten-x64-setup.exe","size":4200000,"browser_download_url":"https://github.com/v-hiker/FluentBar/releases/download/v0.0.4/Batten-x64-setup.exe"},
                {"name":"Batten-x64-setup.exe.sha256","browser_download_url":"https://github.com/v-hiker/FluentBar/releases/download/v0.0.4/Batten-x64-setup.exe.sha256"},
                {"name":"Batten.exe","size":4000000,"browser_download_url":"https://github.com/v-hiker/FluentBar/releases/download/v0.0.4/Batten.exe"},
                {"name":"Batten.exe.sha256","browser_download_url":"https://github.com/v-hiker/FluentBar/releases/download/v0.0.4/Batten.exe.sha256"}
            ]
        }"#;

        let installed = parse_github_release_json_for_install(release, false, true).expect("installed release");
        assert_eq!(installed.asset_name, "Batten-x64-setup.exe");
        assert!(installed.checksum_asset_url.ends_with("/Batten-x64-setup.exe.sha256"));

        let portable = parse_github_release_json_for_install(release, false, false).expect("portable release");
        assert_eq!(portable.asset_name, "Batten.exe");
        assert!(portable.checksum_asset_url.ends_with("/Batten.exe.sha256"));
    }

    #[test]
    fn parse_sha256_matches_exact_asset_in_markdown_and_sums_without_cross_match() {
        let h_setup = "1111111111111111111111111111111111111111111111111111111111111111";
        let h_exe = "2222222222222222222222222222222222222222222222222222222222222222";
        let md = format!(
            "### Checksums\n- `Batten-x64-setup.exe` SHA-256: `{h_setup}`\n- `Batten.exe` SHA-256: `{h_exe}`\n"
        );
        assert_eq!(
            parse_sha256_from_text(&md, "Batten-x64-setup.exe").as_deref(),
            Some(h_setup)
        );
        assert_eq!(
            parse_sha256_from_text(&md, "Batten.exe").as_deref(),
            Some(h_exe)
        );
        assert_eq!(parse_sha256_from_text(&md, "Missing.exe"), None);

        let sums = format!("{h_setup}  Batten-x64-setup.exe\n{h_exe}  Batten.exe\n");
        assert_eq!(
            parse_sha256_from_text(&sums, "Batten-x64-setup.exe").as_deref(),
            Some(h_setup)
        );
        assert_eq!(
            parse_sha256_from_text(&sums, "Batten.exe").as_deref(),
            Some(h_exe)
        );
        assert_eq!(parse_sha256_from_text(&sums, "Other.exe"), None);
    }

    #[test]
    fn pe_installer_validator_accepts_32bit_nsis_and_rejects_dll_or_portable_32bit() {
        let mut x86_nsis = vec![0u8; MIN_UPDATE_EXE_BYTES + 128];
        x86_nsis[0] = b'M';
        x86_nsis[1] = b'Z';
        let e_lfanew: u32 = 0x80;
        x86_nsis[0x3C..0x40].copy_from_slice(&e_lfanew.to_le_bytes());
        let off = e_lfanew as usize;
        x86_nsis[off..off + 4].copy_from_slice(b"PE\0\0");
        let coff = off + 4;
        x86_nsis[coff..coff + 2].copy_from_slice(&0x014Cu16.to_le_bytes());
        x86_nsis[coff + 18..coff + 20].copy_from_slice(&0x0002u16.to_le_bytes());
        let opt = coff + 20;
        x86_nsis[opt..opt + 2].copy_from_slice(&0x010Bu16.to_le_bytes());

        assert!(validate_update_payload_bytes(&x86_nsis, true).is_ok());
        assert!(validate_update_payload_bytes(&x86_nsis, false).is_err());

        x86_nsis[coff + 18..coff + 20].copy_from_slice(&0x2002u16.to_le_bytes());
        assert!(validate_update_payload_bytes(&x86_nsis, true).is_err());
    }
}
