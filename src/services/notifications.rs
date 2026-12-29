use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, FILETIME, HMODULE, HWND, LPARAM, RECT, SYSTEMTIME,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_DWORD,
    REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::Shell::{
    FOLDERID_AppsFolder, IShellItem, KF_FLAG_DEFAULT, SHCreateItemInKnownFolder, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::i18n::{strings, Lang};
use crate::native::to_wide;
use crate::services::{NotificationItem, ServiceCmd, SystemState, ToastAction};

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;

type FnSqliteOpenV2 = unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type FnSqliteCloseV2 = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnSqlitePrepareV2 = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int;
type FnSqliteStep = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnSqliteFinalize = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnSqliteColInt64 = unsafe extern "C" fn(*mut c_void, c_int) -> i64;
type FnSqliteColText = unsafe extern "C" fn(*mut c_void, c_int) -> *const u8;
type FnSqliteColBlob = unsafe extern "C" fn(*mut c_void, c_int) -> *const u8;
type FnSqliteColBytes = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

struct WinSqlite {
    open_v2: FnSqliteOpenV2,
    close_v2: FnSqliteCloseV2,
    prepare_v2: FnSqlitePrepareV2,
    step: FnSqliteStep,
    finalize: FnSqliteFinalize,
    col_int64: FnSqliteColInt64,
    col_text: FnSqliteColText,
    col_blob: FnSqliteColBlob,
    col_bytes: FnSqliteColBytes,
}

fn winsqlite() -> Option<&'static WinSqlite> {
    static API: OnceLock<Option<WinSqlite>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod: HMODULE = LoadLibraryExW(
            windows::core::w!("winsqlite3.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok()?;
        macro_rules! load {
            ($sym:expr, $ty:ty) => {{
                let p = GetProcAddress(hmod, windows::core::PCSTR(concat!($sym, "\0").as_ptr()));
                p.map(|f| std::mem::transmute::<_, $ty>(f))
            }};
        }
        Some(WinSqlite {
            open_v2: load!("sqlite3_open_v2", FnSqliteOpenV2)?,
            close_v2: load!("sqlite3_close_v2", FnSqliteCloseV2)?,
            prepare_v2: load!("sqlite3_prepare_v2", FnSqlitePrepareV2)?,
            step: load!("sqlite3_step", FnSqliteStep)?,
            finalize: load!("sqlite3_finalize", FnSqliteFinalize)?,
            col_int64: load!("sqlite3_column_int64", FnSqliteColInt64)?,
            col_text: load!("sqlite3_column_text", FnSqliteColText)?,
            col_blob: load!("sqlite3_column_blob", FnSqliteColBlob)?,
            col_bytes: load!("sqlite3_column_bytes", FnSqliteColBytes)?,
        })
    })
    .as_ref()
}

// Each reader owns its copy. Notification refresh and click handlers may overlap,
// including during a handoff to another process.
struct SqliteSnapshot {
    dir: PathBuf,
    db: *mut c_void,
    sql: &'static WinSqlite,
}

impl SqliteSnapshot {
    fn open(src: &Path, sql: &'static WinSqlite) -> Option<Self> {
        let id = windows::core::GUID::new().ok()?;
        let dir = std::env::temp_dir().join(format!("Batten-{id:?}"));
        fs::create_dir(&dir).ok()?;
        let mut snapshot = Self {
            dir,
            db: std::ptr::null_mut(),
            sql,
        };
        let dest = snapshot.dir.join("snapshot.db");
        fs::copy(src, &dest).ok()?;
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = src.as_os_str().to_owned();
            sidecar.push(suffix);
            match fs::copy(sidecar, snapshot.dir.join(format!("snapshot.db{suffix}"))) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return None,
            }
        }
        let path = CString::new(dest.to_str()?).ok()?;
        let rc = unsafe {
            (sql.open_v2)(path.as_ptr(), &mut snapshot.db, SQLITE_OPEN_READONLY, std::ptr::null())
        };
        (rc == SQLITE_OK && !snapshot.db.is_null()).then_some(snapshot)
    }
}

impl Drop for SqliteSnapshot {
    fn drop(&mut self) {
        if !self.db.is_null() {
            unsafe { (self.sql.close_v2)(self.db) };
        }
        for name in ["snapshot.db", "snapshot.db-wal", "snapshot.db-shm", "snapshot.db-journal"] {
            let _ = fs::remove_file(self.dir.join(name));
        }
        let _ = fs::remove_dir(&self.dir);
    }
}

pub const DEFAULT_HISTORY_LIMIT: usize = crate::config::DEFAULT_NOTIF_HISTORY_LIMIT;
static NOTIF_HISTORY_LIMIT: AtomicUsize = AtomicUsize::new(DEFAULT_HISTORY_LIMIT);

fn sanitize_history_limit(limit: usize) -> usize {
    if limit == 0 {
        0
    } else {
        limit.clamp(
            crate::config::MIN_NOTIF_HISTORY_LIMIT,
            crate::config::MAX_NOTIF_HISTORY_LIMIT,
        )
    }
}

pub fn history_limit() -> usize {
    NOTIF_HISTORY_LIMIT.load(Ordering::Acquire)
}

pub fn set_history_limit(limit: usize) {
    NOTIF_HISTORY_LIMIT.store(sanitize_history_limit(limit), Ordering::Release);
}
const MAX_STORED_DISMISSED_IDS: usize = 2048;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClearWatermark {
    pub max_id: i64,
    pub max_arrival_time: i64,
}

impl ClearWatermark {
    pub fn advance(&mut self, id: i64, arrival_time: i64) {
        if id > self.max_id {
            self.max_id = id;
        }
        if arrival_time > self.max_arrival_time {
            self.max_arrival_time = arrival_time;
        }
    }

    pub fn advance_from_items<'a>(&mut self, items: impl IntoIterator<Item = &'a NotificationItem>) {
        for item in items {
            self.advance(item.id, item.arrival_time);
        }
    }

    pub fn covers(&self, item: &NotificationItem) -> bool {
        if self.max_id <= 0 && self.max_arrival_time <= 0 {
            return false;
        }
        if item.id > 0 && self.max_id > 0 {
            if item.id > self.max_id {
                return false;
            }
            if self.max_arrival_time > 0 && item.arrival_time > self.max_arrival_time {
                return false;
            }
            return true;
        }
        self.max_arrival_time > 0
            && item.arrival_time > 0
            && item.arrival_time <= self.max_arrival_time
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DismissedState {
    pub ids: HashSet<i64>,
    pub clear_all_watermark: ClearWatermark,
    pub history_clear_watermark: ClearWatermark,
    pub deleted_history_ids: HashSet<i64>,
}

#[derive(Debug, Default)]
pub struct NotificationRuntime {
    pub dismissed: DismissedState,
    pub history: Vec<NotificationItem>,
}

static NOTIF_RUNTIME: OnceLock<Mutex<NotificationRuntime>> = OnceLock::new();
static NOTIF_MUTATION_GEN: AtomicU64 = AtomicU64::new(0);
static WPN_DB_CACHE: OnceLock<Mutex<Option<(WpnDbMetaKey, Vec<NotificationItem>)>>> =
    OnceLock::new();
static LAST_APPLIED_REFRESH: Mutex<Option<(WpnDbMetaKey, u64, usize)>> = Mutex::new(None);
// Keep the allocation reserved while its address identifies an applied refresh.
static LAST_APPLIED_STATE: Mutex<Weak<Mutex<SystemState>>> = Mutex::new(Weak::new());

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct NotificationHistoryFile {
    #[serde(default)]
    items: Vec<NotificationItem>,
}

fn history_store_path() -> PathBuf {
    crate::config::Config::config_dir().join("notification_history.toml")
}

fn unwrap_full_cdata_segment(seg: &str) -> Option<String> {
    let t = seg.trim();
    if !t.starts_with("<![CDATA[") || !t.ends_with("]]>") {
        return None;
    }
    let mut out = String::new();
    let mut pos = 0usize;
    while pos < t.len() {
        let rest = &t[pos..];
        let body = rest.strip_prefix("<![CDATA[")?;
        let end = body.find("]]>")?;
        out.push_str(&body[..end]);
        pos += 9 + end + 3;
    }
    Some(out.trim().to_string())
}

fn split_legacy_body_outside_cdata(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut parts = Vec::new();
    let mut seg_start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<![CDATA[") {
            if let Some(end_rel) = s[i + 9..].find("]]>") {
                i += 9 + end_rel + 3;
                continue;
            }
            break;
        }
        if s[i..].starts_with(" · ") {
            parts.push(&s[seg_start..i]);
            i += " · ".len();
            seg_start = i;
            continue;
        }
        let ch_len = s[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }
    parts.push(&s[seg_start..]);
    parts
}

fn sanitize_legacy_cdata_field(s: &str, split_body: bool) -> Option<String> {
    if !s.contains("<![CDATA[") {
        return None;
    }
    if !split_body {
        return unwrap_full_cdata_segment(s);
    }
    let mut changed = false;
    let mut parts = Vec::new();
    for seg in split_legacy_body_outside_cdata(s) {
        if let Some(unwrapped) = unwrap_full_cdata_segment(seg) {
            changed = true;
            if !unwrapped.is_empty() {
                parts.push(unwrapped);
            }
        } else if !seg.trim().is_empty() {
            parts.push(seg.to_string());
        }
    }
    changed.then(|| parts.join(" · "))
}

pub(crate) fn sanitize_legacy_cdata_history(items: &mut [NotificationItem]) -> bool {
    let mut changed = false;
    for item in items {
        if let Some(clean_title) = sanitize_legacy_cdata_field(&item.title, false) {
            item.title = clean_title;
            changed = true;
        }
        if let Some(clean_body) = sanitize_legacy_cdata_field(&item.body, true) {
            item.body = clean_body;
            changed = true;
        }
    }
    changed
}

pub fn sort_notification_history(items: &mut [NotificationItem]) {
    items.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.arrival_time.cmp(&a.arrival_time))
            .then_with(|| b.id.cmp(&a.id))
    });
}

fn collect_read_history_by_id(items: &[NotificationItem]) -> HashMap<i64, i64> {
    let mut map = HashMap::new();
    for cur in items {
        if cur.read && cur.id != 0 {
            map.entry(cur.id)
                .and_modify(|prev: &mut i64| {
                    if cur.arrival_time > *prev {
                        *prev = cur.arrival_time;
                    }
                })
                .or_insert(cur.arrival_time);
        }
    }
    map
}

fn is_item_dismissed(
    item: &NotificationItem,
    dismissed: &DismissedState,
    read_history_by_id: &HashMap<i64, i64>,
) -> bool {
    if dismissed.ids.contains(&item.id) || dismissed.clear_all_watermark.covers(item) {
        return true;
    }
    read_history_by_id
        .get(&item.id)
        .is_some_and(|&hist_arr| hist_arr <= 0 || item.arrival_time <= 0 || item.arrival_time <= hist_arr)
}

fn trim_notification_history(items: &mut Vec<NotificationItem>, max_items: usize) {
    if max_items > 0 && items.len() > max_items {
        let mut pinned_count = 0usize;
        let mut trimmed = Vec::with_capacity(max_items);
        for item in items.iter() {
            if item.pinned && pinned_count < max_items {
                trimmed.push(item.clone());
                pinned_count += 1;
            }
        }
        for item in items.drain(..) {
            if trimmed.len() >= max_items {
                break;
            }
            if !item.pinned {
                trimmed.push(item);
            }
        }
        sort_notification_history(&mut trimmed);
        *items = trimmed;
    }
}

pub fn merge_notification_history_with_state(
    existing: &[NotificationItem],
    live: &[NotificationItem],
    dismissed: &DismissedState,
    max_items: usize,
) -> Vec<NotificationItem> {
    let mut out = existing.to_vec();
    let read_history_by_id = collect_read_history_by_id(existing);
    let mut live_ids = HashSet::with_capacity(live.len());
    for item in live {
        live_ids.insert(item.id);
        let is_read = is_item_dismissed(item, dismissed, &read_history_by_id);
        let found = out.iter_mut().find(|cur| {
            if item.id != 0 && cur.id != 0 {
                cur.id == item.id
                    && (cur.arrival_time == 0
                        || item.arrival_time == 0
                        || cur.arrival_time == item.arrival_time)
            } else {
                cur.raw_app_id == item.raw_app_id
                    && cur.arrival_time == item.arrival_time
                    && cur.title == item.title
                    && cur.body == item.body
            }
        });
        if let Some(cur) = found {
            cur.app_name = item.app_name.clone();
            cur.title = item.title.clone();
            cur.body = item.body.clone();
            cur.launch = item.launch.clone();
            cur.activation_type = item.activation_type.clone();
            cur.action_uri = item.action_uri.clone();
            cur.handler_type = item.handler_type.clone();
            cur.tag = item.tag.clone();
            cur.group = item.group.clone();
            cur.logo_image = item.logo_image.clone();
            cur.logo_circle = item.logo_circle;
            cur.hero_image = item.hero_image.clone();
            cur.inline_image = item.inline_image.clone();
            cur.actions = item.actions.clone();
            cur.otp_code = item.otp_code.clone();
            cur.read = is_read || cur.read;
        } else {
            if (item.id != 0 && dismissed.deleted_history_ids.contains(&item.id))
                || dismissed.history_clear_watermark.covers(item)
            {
                continue;
            }
            let mut inserted = item.clone();
            inserted.read = is_read;
            inserted.pinned = false;
            out.push(inserted);
        }
    }
    for cur in &mut out {
        if !live_ids.contains(&cur.id) {
            cur.read = true;
        }
    }
    sort_notification_history(&mut out);
    trim_notification_history(&mut out, max_items);
    out
}

pub fn merge_notification_history(
    existing: &[NotificationItem],
    live: &[NotificationItem],
    dismissed: &HashSet<i64>,
    max_items: usize,
) -> Vec<NotificationItem> {
    let state = DismissedState {
        ids: dismissed.clone(),
        ..Default::default()
    };
    merge_notification_history_with_state(existing, live, &state, max_items)
}

pub fn notification_matches_query(item: &NotificationItem, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    item.app_name.to_ascii_lowercase().contains(&q)
        || item.title.to_ascii_lowercase().contains(&q)
        || item.body.to_ascii_lowercase().contains(&q)
}

fn save_notification_history(items: &[NotificationItem]) {
    let path = history_store_path();
    let payload = NotificationHistoryFile {
        items: items.to_vec(),
    };
    let Ok(body) = toml::to_string_pretty(&payload) else {
        return;
    };
    let _ = crate::config::Config::write_toml_atomically(&path, &body, None);
}

fn dismissed_store_path() -> PathBuf {
    crate::config::Config::config_dir().join("dismissed_notifications.txt")
}

pub fn parse_dismissed_ids(text: &str) -> HashSet<i64> {
    parse_dismissed_state(text).ids
}

pub fn format_dismissed_ids(ids: &HashSet<i64>) -> String {
    let mut sorted: Vec<i64> = ids.iter().copied().collect();
    sorted.sort_unstable();
    let mut out = String::new();
    for id in sorted {
        out.push_str(&format!("{id}\n"));
    }
    out
}

pub fn parse_dismissed_state(text: &str) -> DismissedState {
    let mut state = DismissedState::default();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(v) = line.strip_prefix("clear_all_max_id=") {
            if let Ok(id) = v.trim().parse::<i64>() {
                state.clear_all_watermark.max_id = id;
            }
        } else if let Some(v) = line.strip_prefix("clear_all_max_arrival=") {
            if let Ok(ts) = v.trim().parse::<i64>() {
                state.clear_all_watermark.max_arrival_time = ts;
            }
        } else if let Some(v) = line.strip_prefix("history_clear_max_id=") {
            if let Ok(id) = v.trim().parse::<i64>() {
                state.history_clear_watermark.max_id = id;
            }
        } else if let Some(v) = line.strip_prefix("history_clear_max_arrival=") {
            if let Ok(ts) = v.trim().parse::<i64>() {
                state.history_clear_watermark.max_arrival_time = ts;
            }
        } else if let Some(v) = line.strip_prefix("deleted_history=") {
            if let Ok(id) = v.trim().parse::<i64>() {
                state.deleted_history_ids.insert(id);
            }
        } else if let Ok(id) = line.parse::<i64>() {
            state.ids.insert(id);
        }
    }
    state
}

pub fn format_dismissed_state(state: &DismissedState) -> String {
    let mut out = String::new();
    if state.clear_all_watermark.max_id > 0 {
        out.push_str(&format!(
            "clear_all_max_id={}\n",
            state.clear_all_watermark.max_id
        ));
    }
    if state.clear_all_watermark.max_arrival_time > 0 {
        out.push_str(&format!(
            "clear_all_max_arrival={}\n",
            state.clear_all_watermark.max_arrival_time
        ));
    }
    if state.history_clear_watermark.max_id > 0 {
        out.push_str(&format!(
            "history_clear_max_id={}\n",
            state.history_clear_watermark.max_id
        ));
    }
    if state.history_clear_watermark.max_arrival_time > 0 {
        out.push_str(&format!(
            "history_clear_max_arrival={}\n",
            state.history_clear_watermark.max_arrival_time
        ));
    }
    let mut deleted: Vec<i64> = state.deleted_history_ids.iter().copied().collect();
    deleted.sort_unstable();
    for id in deleted {
        out.push_str(&format!("deleted_history={id}\n"));
    }
    out.push_str(&format_dismissed_ids(&state.ids));
    out
}

fn cap_id_set_to_largest(set: &mut HashSet<i64>, max_len: usize) {
    if set.len() > max_len {
        let mut sorted: Vec<i64> = set.iter().copied().collect();
        sorted.sort_unstable();
        let keep_from = sorted.len() - max_len;
        *set = sorted[keep_from..].iter().copied().collect();
    }
}

pub fn prune_dismissed_state(state: &mut DismissedState) -> bool {
    let before_ids = state.ids.len();
    let before_deleted = state.deleted_history_ids.len();
    if state.clear_all_watermark.max_id > 0 {
        let wm = state.clear_all_watermark.max_id;
        state.ids.retain(|id| *id > wm);
    }
    if state.history_clear_watermark.max_id > 0 {
        let wm = state.history_clear_watermark.max_id;
        state.deleted_history_ids.retain(|id| *id > wm);
    }
    cap_id_set_to_largest(&mut state.ids, MAX_STORED_DISMISSED_IDS);
    cap_id_set_to_largest(&mut state.deleted_history_ids, MAX_STORED_DISMISSED_IDS);
    state.ids.len() != before_ids || state.deleted_history_ids.len() != before_deleted
}

pub fn prune_dismissed_ids(dismissed: &mut HashSet<i64>, live_ids: &HashSet<i64>) -> bool {
    if dismissed.is_empty() {
        return false;
    }
    let before = dismissed.len();
    if live_ids.is_empty() {
        if dismissed.len() > 256 {
            let mut sorted: Vec<i64> = dismissed.iter().copied().collect();
            sorted.sort_unstable();
            let keep_from = sorted.len() - 256;
            *dismissed = sorted[keep_from..].iter().copied().collect();
        }
        return dismissed.len() != before;
    }
    let min_live = live_ids.iter().copied().min().unwrap_or(i64::MIN);
    dismissed.retain(|id| live_ids.contains(id) || *id > min_live);
    if dismissed.len() > 512 {
        let mut sorted: Vec<i64> = dismissed.iter().copied().collect();
        sorted.sort_unstable();
        let keep_from = sorted.len() - 512;
        *dismissed = sorted[keep_from..].iter().copied().collect();
    }
    dismissed.len() != before
}

fn save_dismissed_state(state: &DismissedState) {
    let path = dismissed_store_path();
    let body = format_dismissed_state(state);
    let _ = crate::config::Config::write_toml_atomically(&path, &body, None);
}

fn notif_runtime() -> &'static Mutex<NotificationRuntime> {
    NOTIF_RUNTIME.get_or_init(|| {
        let dismissed = fs::read_to_string(dismissed_store_path())
            .map(|s| parse_dismissed_state(&s))
            .unwrap_or_default();
        let mut history = fs::read_to_string(history_store_path())
            .ok()
            .and_then(|s| toml::from_str::<NotificationHistoryFile>(&s).ok())
            .map(|f| f.items)
            .unwrap_or_default();
        let mut migrated = sanitize_legacy_cdata_history(&mut history);
        for item in &mut history {
            if item.app_name.trim().is_empty() || looks_like_guid(&item.app_name) {
                let resolved = resolve_app_display_name(&item.raw_app_id);
                if !resolved.is_empty() && resolved != item.app_name {
                    item.app_name = resolved;
                    migrated = true;
                }
            }
        }
        sort_notification_history(&mut history);
        if migrated {
            save_notification_history(&history);
        }
        Mutex::new(NotificationRuntime { dismissed, history })
    })
}

impl NotificationRuntime {
    pub fn apply_refresh(
        &mut self,
        raw: &[NotificationItem],
    ) -> (Vec<NotificationItem>, Vec<NotificationItem>, bool, bool) {
        self.apply_refresh_with_limit(raw, DEFAULT_HISTORY_LIMIT)
    }

    pub fn apply_refresh_with_limit(
        &mut self,
        raw: &[NotificationItem],
        max_items: usize,
    ) -> (Vec<NotificationItem>, Vec<NotificationItem>, bool, bool) {
        let dismissed_changed = prune_dismissed_state(&mut self.dismissed);
        let read_history_by_id = collect_read_history_by_id(&self.history);
        let merged =
            merge_notification_history_with_state(&self.history, raw, &self.dismissed, max_items);
        let history_changed = merged != self.history;
        self.history = merged;

        let pinned_ids: HashSet<i64> = self
            .history
            .iter()
            .filter(|n| n.pinned)
            .map(|n| n.id)
            .collect();
        let filtered: Vec<NotificationItem> = raw
            .iter()
            .filter(|n| !is_item_dismissed(n, &self.dismissed, &read_history_by_id))
            .cloned()
            .map(|mut n| {
                n.read = false;
                n.pinned = pinned_ids.contains(&n.id);
                n
            })
            .collect();
        (filtered, self.history.clone(), dismissed_changed, history_changed)
    }

    pub fn apply_history_limit(&mut self, max_items: usize) -> bool {
        let before = self.history.clone();
        trim_notification_history(&mut self.history, max_items);
        self.history != before
    }

    pub fn apply_dismiss(&mut self, id: i64) {
        self.dismissed.ids.insert(id);
        let _ = prune_dismissed_state(&mut self.dismissed);
        for n in &mut self.history {
            if n.id == id {
                n.read = true;
            }
        }
    }

    pub fn apply_dismiss_app(&mut self, raw_app_id: &str, current_unread: &[NotificationItem]) {
        for n in current_unread.iter().filter(|n| n.raw_app_id == raw_app_id) {
            self.dismissed.ids.insert(n.id);
        }
        for n in &mut self.history {
            if n.raw_app_id == raw_app_id {
                self.dismissed.ids.insert(n.id);
                n.read = true;
            }
        }
        let _ = prune_dismissed_state(&mut self.dismissed);
    }

    pub fn apply_clear_all(&mut self, current_unread: &[NotificationItem]) {
        self.dismissed
            .clear_all_watermark
            .advance_from_items(current_unread.iter());
        self.dismissed
            .clear_all_watermark
            .advance_from_items(self.history.iter());
        for n in current_unread {
            if !self.dismissed.clear_all_watermark.covers(n) {
                self.dismissed.ids.insert(n.id);
            }
        }
        let _ = prune_dismissed_state(&mut self.dismissed);
        for n in &mut self.history {
            n.read = true;
        }
    }

    pub fn apply_delete_history(&mut self, id: i64) {
        if id != 0 {
            self.dismissed.deleted_history_ids.insert(id);
            let _ = prune_dismissed_state(&mut self.dismissed);
        }
        self.history.retain(|n| n.id != id);
    }

    pub fn apply_clear_history(&mut self, current_unread: &[NotificationItem]) {
        self.dismissed
            .history_clear_watermark
            .advance_from_items(current_unread.iter());
        self.dismissed
            .history_clear_watermark
            .advance_from_items(self.history.iter());
        let _ = prune_dismissed_state(&mut self.dismissed);
        self.history.retain(|n| n.pinned);
    }

    pub fn apply_toggle_pin(&mut self, id: i64) -> Option<bool> {
        let mut new_pin = None;
        if let Some(item) = self.history.iter_mut().find(|n| n.id == id) {
            item.pinned = !item.pinned;
            new_pin = Some(item.pinned);
        }
        sort_notification_history(&mut self.history);
        new_pin
    }

    pub fn apply_set_pin(&mut self, id: i64, pinned: bool) -> bool {
        let mut exists = false;
        if let Some(item) = self.history.iter_mut().find(|n| n.id == id) {
            item.pinned = pinned;
            exists = true;
        }
        sort_notification_history(&mut self.history);
        exists
    }
}

fn wpn_db_path() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let p = local
        .join("Microsoft")
        .join("Windows")
        .join("Notifications")
        .join("wpndatabase.db");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WpnDbMetaKey {
    db_len: u64,
    db_mtime: Option<std::time::SystemTime>,
    wal_len: u64,
    wal_mtime: Option<std::time::SystemTime>,
}

fn build_wpn_meta_key(
    db_len: u64,
    db_mtime: Option<std::time::SystemTime>,
    wal_len: u64,
    wal_mtime: Option<std::time::SystemTime>,
) -> WpnDbMetaKey {
    WpnDbMetaKey {
        db_len,
        db_mtime,
        wal_len,
        wal_mtime,
    }
}

fn read_wpn_meta_key(db_src: &Path) -> Option<WpnDbMetaKey> {
    let db_meta = fs::metadata(db_src).ok()?;
    let wal_path = PathBuf::from(format!("{}-wal", db_src.display()));
    let wal_meta = fs::metadata(&wal_path).ok();
    Some(build_wpn_meta_key(
        db_meta.len(),
        db_meta.modified().ok(),
        wal_meta.as_ref().map(|m| m.len()).unwrap_or(0),
        wal_meta.as_ref().and_then(|m| m.modified().ok()),
    ))
}

fn refresh_cache_is_current(meta_key: &WpnDbMetaKey, gen: u64, state_ptr: usize) -> bool {
    let Some(cache) = WPN_DB_CACHE.get() else {
        return false;
    };
    let Ok(cached) = cache.lock() else {
        return false;
    };
    cached.as_ref().is_some_and(|(key, _)| key == meta_key)
        && LAST_APPLIED_REFRESH.lock().is_ok_and(|last| {
            last.as_ref().is_some_and(|(key, applied_gen, applied_ptr)| {
                key == meta_key && *applied_gen == gen && *applied_ptr == state_ptr
            })
        })
        && NOTIF_MUTATION_GEN.load(Ordering::Acquire) == gen
}

fn read_windows_notifications_with_meta() -> Option<(Vec<NotificationItem>, Option<WpnDbMetaKey>)> {
    read_windows_notifications_with_meta_inner(false)
}

fn read_windows_notifications_with_meta_inner(
    force_read: bool,
) -> Option<(Vec<NotificationItem>, Option<WpnDbMetaKey>)> {
    let Some(db_src) = wpn_db_path() else {
        return Some((Vec::new(), None));
    };
    let meta_now = read_wpn_meta_key(&db_src);
    if !force_read {
        if let Some(ref k) = meta_now {
            let cache = WPN_DB_CACHE.get_or_init(|| Mutex::new(None));
            if let Ok(guard) = cache.lock() {
                if let Some((ref prev_k, ref cached_items)) = *guard {
                    if prev_k == k {
                        return Some((cached_items.clone(), Some(k.clone())));
                    }
                }
            }
        }
    }
    let Some(sql) = winsqlite() else {
        return Some((Vec::new(), None));
    };

    let snapshot = SqliteSnapshot::open(&db_src, sql)?;
    if read_wpn_meta_key(&db_src) != meta_now {
        return None;
    }

    let mut items = Vec::new();
    let mut query_ok = false;
    unsafe {
        const TOAST_QUERY: &CStr = c"SELECT n.Id, COALESCE(h.PrimaryId, 'Windows'), n.Payload, n.ArrivalTime, COALESCE(h.HandlerType, ''), COALESCE(n.Tag, ''), COALESCE(n.\"Group\", '') \
             FROM Notification n \
             LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
             WHERE n.Type = 'toast' \
             ORDER BY n.ArrivalTime DESC, n.Id DESC LIMIT 128";

        let mut stmt: *mut c_void = std::ptr::null_mut();
        if (sql.prepare_v2)(snapshot.db, TOAST_QUERY.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) == SQLITE_OK
            && !stmt.is_null()
        {
            let col_str = |stmt: *mut c_void, col: c_int, default: &str| -> String {
                let p = (sql.col_text)(stmt, col);
                if !p.is_null() {
                    CStr::from_ptr(p as *const c_char)
                        .to_string_lossy()
                        .to_string()
                } else {
                    default.to_string()
                }
            };
            loop {
                match (sql.step)(stmt) {
                    SQLITE_ROW => {}
                    SQLITE_DONE => {
                        query_ok = true;
                        break;
                    }
                    _ => break,
                }
                let id = (sql.col_int64)(stmt, 0);
                let app_raw = col_str(stmt, 1, "Windows");
                let blob_ptr = (sql.col_blob)(stmt, 2);
                let blob_len = (sql.col_bytes)(stmt, 2).max(0) as usize;
                let arrival = (sql.col_int64)(stmt, 3);
                let handler_type = col_str(stmt, 4, "");
                let tag = col_str(stmt, 5, "");
                let group = col_str(stmt, 6, "");

                if !blob_ptr.is_null() && blob_len > 0 {
                    let bytes = std::slice::from_raw_parts(blob_ptr, blob_len);
                    let xml = String::from_utf8_lossy(bytes);
                    let parsed = parse_toast_payload(&xml);
                    if !parsed.title.is_empty() || !parsed.body.is_empty() {
                        let otp_code = extract_otp_code(&parsed.title, &parsed.body);
                        items.push(NotificationItem {
                            id,
                            raw_app_id: app_raw.clone(),
                            app_name: resolve_app_display_name(&app_raw),
                            title: parsed.title,
                            body: parsed.body,
                            arrival_time: arrival,
                            launch: parsed.launch,
                            activation_type: parsed.activation_type,
                            action_uri: parsed.action_uri,
                            handler_type,
                            tag,
                            group,
                            read: false,
                            pinned: false,
                            logo_image: parsed.logo_image,
                            logo_circle: parsed.logo_circle,
                            hero_image: parsed.hero_image,
                            inline_image: parsed.inline_image,
                            actions: parsed.actions,
                            otp_code,
                        });
                    }
                }
            }
            (sql.finalize)(stmt);
        }
    }
    if !query_ok {
        return None;
    }
    if let Some(ref k) = meta_now {
        let cache = WPN_DB_CACHE.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = cache.lock() {
            *guard = Some((k.clone(), items.clone()));
        }
    }
    Some((items, meta_now))
}

pub fn read_windows_notifications_checked() -> Option<Vec<NotificationItem>> {
    read_windows_notifications_with_meta().map(|(items, _)| items)
}

pub fn read_windows_notifications() -> Vec<NotificationItem> {
    read_windows_notifications_checked().unwrap_or_default()
}

pub fn refresh(state: &Arc<Mutex<SystemState>>) {
    refresh_changed(state);
}

pub(super) fn refresh_changed(state: &Arc<Mutex<SystemState>>) -> bool {
    refresh_changed_inner(state, false)
}

pub(super) fn refresh_changed_forced(state: &Arc<Mutex<SystemState>>) -> bool {
    refresh_changed_inner(state, true)
}

fn refresh_changed_inner(state: &Arc<Mutex<SystemState>>, force_read: bool) -> bool {
    let state_ptr = Arc::as_ptr(state) as usize;
    let gen_before = NOTIF_MUTATION_GEN.load(Ordering::Acquire);
    if !force_read {
        if let Some(meta_now) = wpn_db_path().and_then(|db_src| read_wpn_meta_key(&db_src)) {
            if refresh_cache_is_current(&meta_now, gen_before, state_ptr) {
                return false;
            }
        }
    }
    let Some((raw, loaded_meta_key)) = read_windows_notifications_with_meta_inner(force_read) else {
        return false;
    };
    let (filtered, hist_snapshot, dismissed_snapshot, history_changed) =
        if let Ok(mut rt) = notif_runtime().lock() {
            let (filtered, hist, dis_changed, hist_changed) =
                rt.apply_refresh_with_limit(&raw, history_limit());
            let dis_snap = if dis_changed {
                Some(rt.dismissed.clone())
            } else {
                None
            };
            (filtered, hist, dis_snap, hist_changed)
        } else {
            return false;
        };
    let mut changed = false;
    let mut locked_state = if NOTIF_MUTATION_GEN.load(Ordering::Acquire) == gen_before {
        state.lock().ok()
    } else {
        None
    };
    let applied = locked_state.as_mut().is_some_and(|g| {
        if NOTIF_MUTATION_GEN.load(Ordering::Acquire) != gen_before {
            return false;
        }
        changed = g.unread_notifications != filtered.len()
            || g.notifications != filtered
            || g.notification_history != hist_snapshot;
        g.unread_notifications = filtered.len();
        g.notifications = filtered;
        g.notification_history = hist_snapshot.clone();
        g.notifications_ready = true;
        true
    });
    if applied {
        if let (Ok(mut last), Ok(mut allocation)) =
            (LAST_APPLIED_REFRESH.lock(), LAST_APPLIED_STATE.lock())
        {
            if let Some(key) = loaded_meta_key {
                *allocation = Arc::downgrade(state);
                *last = Some((key, gen_before, state_ptr));
            } else if last.as_ref().is_some_and(|(_, _, ptr)| *ptr == state_ptr) {
                *last = None;
                *allocation = Weak::new();
            }
        }
    }
    drop(locked_state);
    if let Some(dis) = dismissed_snapshot {
        save_dismissed_state(&dis);
    }
    if history_changed {
        save_notification_history(&hist_snapshot);
    }
    changed
}

pub fn dismiss_in_memory(state: &Arc<Mutex<SystemState>>, id: i64) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let hist_snap = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_dismiss(id);
        Some(rt.history.clone())
    } else {
        None
    };
    if let Ok(mut g) = state.lock() {
        g.notifications.retain(|n| n.id != id);
        g.unread_notifications = g.notifications.len();
        if let Some(hist) = hist_snap {
            g.notification_history = hist;
        } else {
            for n in &mut g.notification_history {
                if n.id == id {
                    n.read = true;
                }
            }
        }
    }
}

pub fn dismiss(state: &Arc<Mutex<SystemState>>, id: i64) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let (dis_snap, hist_snap) = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_dismiss(id);
        (rt.dismissed.clone(), rt.history.clone())
    } else {
        return;
    };
    if let Ok(mut g) = state.lock() {
        g.notifications.retain(|n| n.id != id);
        g.unread_notifications = g.notifications.len();
        g.notification_history = hist_snap.clone();
    }
    save_dismissed_state(&dis_snap);
    save_notification_history(&hist_snap);
}

pub fn dismiss_app_in_memory(state: &Arc<Mutex<SystemState>>, raw_app_id: &str) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let current_unread = state
        .lock()
        .map(|g| g.notifications.clone())
        .unwrap_or_default();
    let hist_snap = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_dismiss_app(raw_app_id, &current_unread);
        Some(rt.history.clone())
    } else {
        None
    };
    if let Ok(mut g) = state.lock() {
        g.notifications.retain(|n| n.raw_app_id != raw_app_id);
        g.unread_notifications = g.notifications.len();
        if let Some(hist) = hist_snap {
            g.notification_history = hist;
        } else {
            for n in &mut g.notification_history {
                if n.raw_app_id == raw_app_id {
                    n.read = true;
                }
            }
        }
    }
}

pub fn dismiss_app(state: &Arc<Mutex<SystemState>>, raw_app_id: &str) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let current_unread = state
        .lock()
        .map(|g| g.notifications.clone())
        .unwrap_or_default();
    let (dis_snap, hist_snap) = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_dismiss_app(raw_app_id, &current_unread);
        (rt.dismissed.clone(), rt.history.clone())
    } else {
        return;
    };
    if let Ok(mut g) = state.lock() {
        g.notifications.retain(|n| n.raw_app_id != raw_app_id);
        g.unread_notifications = g.notifications.len();
        g.notification_history = hist_snap.clone();
    }
    save_dismissed_state(&dis_snap);
    save_notification_history(&hist_snap);
}

pub fn clear_all_in_memory(state: &Arc<Mutex<SystemState>>) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let current_unread = state
        .lock()
        .map(|g| g.notifications.clone())
        .unwrap_or_default();
    let hist_snap = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_clear_all(&current_unread);
        Some(rt.history.clone())
    } else {
        None
    };
    if let Ok(mut g) = state.lock() {
        g.notifications.clear();
        g.unread_notifications = 0;
        if let Some(hist) = hist_snap {
            g.notification_history = hist;
        } else {
            for n in &mut g.notification_history {
                n.read = true;
            }
        }
    }
}

pub fn clear_all(state: &Arc<Mutex<SystemState>>) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let current_unread = state
        .lock()
        .map(|g| g.notifications.clone())
        .unwrap_or_default();
    let (dis_snap, hist_snap) = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_clear_all(&current_unread);
        (rt.dismissed.clone(), rt.history.clone())
    } else {
        return;
    };
    if let Ok(mut g) = state.lock() {
        g.notifications.clear();
        g.unread_notifications = 0;
        g.notification_history = hist_snap.clone();
    }
    save_dismissed_state(&dis_snap);
    save_notification_history(&hist_snap);
}

pub fn delete_history_in_memory(state: &Arc<Mutex<SystemState>>, id: i64) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let hist_snap = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_delete_history(id);
        Some(rt.history.clone())
    } else {
        None
    };
    if let Ok(mut g) = state.lock() {
        if let Some(hist) = hist_snap {
            g.notification_history = hist;
        } else {
            g.notification_history.retain(|n| n.id != id);
        }
    }
}

pub fn delete_history_item(state: &Arc<Mutex<SystemState>>, id: i64) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let (dis_snap, hist_snap) = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_delete_history(id);
        (rt.dismissed.clone(), rt.history.clone())
    } else {
        return;
    };
    if let Ok(mut g) = state.lock() {
        g.notification_history = hist_snap.clone();
    }
    save_dismissed_state(&dis_snap);
    save_notification_history(&hist_snap);
}

pub fn clear_history_in_memory(state: &Arc<Mutex<SystemState>>) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let current_unread = state
        .lock()
        .map(|g| g.notifications.clone())
        .unwrap_or_default();
    let hist_snap = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_clear_history(&current_unread);
        Some(rt.history.clone())
    } else {
        None
    };
    if let Ok(mut g) = state.lock() {
        if let Some(hist) = hist_snap {
            g.notification_history = hist;
        } else {
            g.notification_history.retain(|n| n.pinned);
        }
    }
}

pub fn clear_history(state: &Arc<Mutex<SystemState>>) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let current_unread = state
        .lock()
        .map(|g| g.notifications.clone())
        .unwrap_or_default();
    let (dis_snap, hist_snap) = if let Ok(mut rt) = notif_runtime().lock() {
        rt.apply_clear_history(&current_unread);
        (rt.dismissed.clone(), rt.history.clone())
    } else {
        return;
    };
    if let Ok(mut g) = state.lock() {
        g.notification_history = hist_snap.clone();
    }
    save_dismissed_state(&dis_snap);
    save_notification_history(&hist_snap);
}

pub fn toggle_pin_in_memory(state: &Arc<Mutex<SystemState>>, id: i64) -> Option<bool> {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let (new_pin, hist_snap) = if let Ok(mut rt) = notif_runtime().lock() {
        let p = rt.apply_toggle_pin(id);
        (p, rt.history.clone())
    } else {
        return None;
    };
    if let Ok(mut g) = state.lock() {
        g.notification_history = hist_snap;
        if let Some(p) = new_pin {
            for n in &mut g.notifications {
                if n.id == id {
                    n.pinned = p;
                }
            }
        }
    }
    new_pin
}

pub fn set_pin(state: &Arc<Mutex<SystemState>>, id: i64, pinned: bool) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let (exists, hist_snap) = if let Ok(mut rt) = notif_runtime().lock() {
        let ex = rt.apply_set_pin(id, pinned);
        (ex, rt.history.clone())
    } else {
        return;
    };
    if exists {
        if let Ok(mut g) = state.lock() {
            g.notification_history = hist_snap.clone();
            for n in &mut g.notifications {
                if n.id == id {
                    n.pinned = pinned;
                }
            }
        }
        save_notification_history(&hist_snap);
    }
}

pub fn toggle_pin(state: &Arc<Mutex<SystemState>>, id: i64) {
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    let (new_pin, hist_snap) = if let Ok(mut rt) = notif_runtime().lock() {
        let p = rt.apply_toggle_pin(id);
        (p, rt.history.clone())
    } else {
        return;
    };
    if let Some(p) = new_pin {
        if let Ok(mut g) = state.lock() {
            g.notification_history = hist_snap.clone();
            for n in &mut g.notifications {
                if n.id == id {
                    n.pinned = p;
                }
            }
        }
        save_notification_history(&hist_snap);
    }
}

pub fn apply_history_limit(state: &Arc<Mutex<SystemState>>, limit: usize) -> bool {
    let sanitized = sanitize_history_limit(limit);
    set_history_limit(sanitized);
    let trimmed_snapshot = if let Ok(mut rt) = notif_runtime().lock() {
        if rt.apply_history_limit(sanitized) {
            Some(rt.history.clone())
        } else {
            None
        }
    } else {
        None
    };
    let Some(hist_snap) = trimmed_snapshot else {
        return false;
    };
    NOTIF_MUTATION_GEN.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut g) = state.lock() {
        g.notification_history = hist_snap.clone();
    }
    save_notification_history(&hist_snap);
    true
}

pub fn disable_app_notifications(raw_app_id: &str) {
    if raw_app_id.is_empty() {
        return;
    }
    let reg_id = raw_app_id.replace('\\', "/");
    let sub = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings\\{reg_id}");
    let sub_w = to_wide(&sub);
    unsafe {
        let mut hkey = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            let k = to_wide("Enabled");
            let val: u32 = 0;
            let _ = RegSetValueExW(
                hkey,
                PCWSTR(k.as_ptr()),
                0,
                REG_DWORD,
                Some(&val.to_le_bytes()),
            );
            let _ = RegCloseKey(hkey);
        }
    }
}

pub fn set_app_high_priority(raw_app_id: &str) {
    if raw_app_id.is_empty() {
        return;
    }
    let reg_id = raw_app_id.replace('\\', "/");
    let sub = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings\\{reg_id}");
    let sub_w = to_wide(&sub);
    unsafe {
        let mut hkey = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            let k1 = to_wide("Rank");
            let rank: u32 = 1;
            let _ = RegSetValueExW(hkey, PCWSTR(k1.as_ptr()), 0, REG_DWORD, Some(&rank.to_le_bytes()));
            let k2 = to_wide("ShowInActionCenter");
            let show: u32 = 1;
            let _ = RegSetValueExW(hkey, PCWSTR(k2.as_ptr()), 0, REG_DWORD, Some(&show.to_le_bytes()));
            let _ = RegCloseKey(hkey);
        }
    }
}

pub fn format_filetime_label(filetime: i64, lang: Lang) -> String {
    if filetime <= 0 {
        return String::new();
    }
    unsafe {
        let ft = FILETIME {
            dwLowDateTime: (filetime as u64 & 0xFFFF_FFFF) as u32,
            dwHighDateTime: ((filetime as u64 >> 32) & 0xFFFF_FFFF) as u32,
        };
        let mut utc_st = SYSTEMTIME::default();
        let mut st = SYSTEMTIME::default();
        if FileTimeToSystemTime(&ft, &mut utc_st).is_err()
            || SystemTimeToTzSpecificLocalTime(None, &utc_st, &mut st).is_err()
        {
            return String::new();
        }
        let now = GetLocalTime();
        if st.wYear == now.wYear && st.wMonth == now.wMonth && st.wDay == now.wDay {
            format!("{:02}:{:02}", st.wHour, st.wMinute)
        } else {
            let s = strings(lang);
            let wd = (st.wDayOfWeek as usize).min(6);
            s.weekdays_full[wd].to_string()
        }
    }
}

pub fn format_history_timestamp(filetime: i64, lang: Lang) -> String {
    if filetime <= 0 {
        return String::new();
    }
    unsafe {
        let ft = FILETIME {
            dwLowDateTime: (filetime as u64 & 0xFFFF_FFFF) as u32,
            dwHighDateTime: ((filetime as u64 >> 32) & 0xFFFF_FFFF) as u32,
        };
        let mut utc_st = SYSTEMTIME::default();
        let mut st = SYSTEMTIME::default();
        if FileTimeToSystemTime(&ft, &mut utc_st).is_err()
            || SystemTimeToTzSpecificLocalTime(None, &utc_st, &mut st).is_err()
        {
            return format_filetime_label(filetime, lang);
        }
        let now = GetLocalTime();
        if st.wYear == now.wYear && st.wMonth == now.wMonth && st.wDay == now.wDay {
            format!("{:02}:{:02}", st.wHour, st.wMinute)
        } else if st.wYear == now.wYear {
            format!("{:02}/{:02} {:02}:{:02}", st.wMonth, st.wDay, st.wHour, st.wMinute)
        } else {
            format!(
                "{:04}/{:02}/{:02} {:02}:{:02}",
                st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute
            )
        }
    }
}

fn apps_display_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn aumid_icon_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn looks_like_guid(s: &str) -> bool {
    let t = s.trim();
    let b = t.as_bytes();
    if b.len() != 38 || b[0] != b'{' || b[37] != b'}' {
        return false;
    }
    for (idx, &ch) in b[1..37].iter().enumerate() {
        let is_dash = matches!(idx, 8 | 13 | 18 | 23);
        if is_dash {
            if ch != b'-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn expand_env_percent_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            if !var.is_empty() {
                if let Ok(val) = std::env::var(var) {
                    out.push_str(&val);
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        out.push('%');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn extract_exe_from_command(cmd: &str) -> Option<String> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if let Some(after_q) = trimmed.strip_prefix('"') {
        after_q.split('"').next().unwrap_or("").trim()
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(pos) = lower.find(".exe") {
            let end = pos + 4;
            let rest_ok = trimmed[end..]
                .chars()
                .next()
                .map(|c| c.is_whitespace() || c == ',' || c == '"')
                .unwrap_or(true);
            if rest_ok {
                trimmed[..end].trim()
            } else {
                trimmed.split_whitespace().next().unwrap_or("")
            }
        } else {
            trimmed.split_whitespace().next().unwrap_or("")
        }
    };
    let expanded = expand_env_percent_vars(candidate).trim().to_string();
    if expanded.is_empty() {
        None
    } else {
        Some(expanded)
    }
}

fn normalize_icon_file_path(raw: &str) -> Option<String> {
    let cleaned = expand_env_percent_vars(raw.trim().trim_matches('"'));
    if cleaned.is_empty() {
        return None;
    }
    let path_candidate = if Path::new(&cleaned).exists() {
        cleaned
    } else if let Some((head, _)) = cleaned.rsplit_once(',') {
        let head = head.trim().trim_matches('"').to_string();
        if Path::new(&head).exists() {
            head
        } else {
            return extract_exe_from_command(&cleaned).filter(|p| Path::new(p).exists());
        }
    } else {
        return extract_exe_from_command(&cleaned).filter(|p| Path::new(p).exists());
    };
    Some(path_candidate)
}

fn read_reg_string(root: HKEY, subkey: &str, value_name: Option<&str>) -> Option<String> {
    unsafe {
        let sub_w = to_wide(subkey);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let val_w = value_name.map(to_wide);
        let val_ptr = val_w
            .as_ref()
            .map(|w| PCWSTR(w.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let mut ty = REG_VALUE_TYPE::default();
        let mut bytes: u32 = 0;
        let query_ok =
            RegQueryValueExW(hkey, val_ptr, None, Some(&mut ty), None, Some(&mut bytes)).is_ok();
        if !query_ok || bytes == 0 || (ty != REG_SZ && ty != REG_EXPAND_SZ) {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let cap_u16 = ((bytes as usize) / 2).clamp(1, 2048);
        let mut buf = vec![0u16; cap_u16 + 1];
        let mut actual = (cap_u16 * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            val_ptr,
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut actual),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok || actual < 2 {
            return None;
        }
        let n = (actual as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..n])
            .trim_end_matches('\0')
            .trim()
            .to_string();
        if s.is_empty() {
            None
        } else if ty == REG_EXPAND_SZ {
            Some(expand_env_percent_vars(&s))
        } else {
            Some(s)
        }
    }
}

fn load_indirect_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.starts_with('@') {
        return Some(trimmed.to_string());
    }
    type FnShLoadIndirectString =
        unsafe extern "system" fn(PCWSTR, *mut u16, u32, *mut *mut c_void) -> windows::core::HRESULT;
    static FN: OnceLock<Option<FnShLoadIndirectString>> = OnceLock::new();
    let func = (*FN.get_or_init(|| unsafe {
        let hmod: HMODULE = LoadLibraryExW(
            windows::core::w!("shlwapi.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok()?;
        let p = GetProcAddress(hmod, windows::core::s!("SHLoadIndirectString"))?;
        Some(std::mem::transmute::<_, FnShLoadIndirectString>(p))
    }))?;
    unsafe {
        let src = to_wide(trimmed);
        let mut out = [0u16; 512];
        let hr = func(
            PCWSTR(src.as_ptr()),
            out.as_mut_ptr(),
            out.len() as u32,
            std::ptr::null_mut(),
        );
        if hr.is_ok() {
            let end = out.iter().position(|&c| c == 0).unwrap_or(out.len());
            let resolved = String::from_utf16_lossy(&out[..end]).trim().to_string();
            if !resolved.is_empty() {
                return Some(resolved);
            }
        }
    }
    None
}

fn stem_display_name_from_path(path: &str) -> Option<String> {
    let stem = Path::new(path).file_stem()?.to_string_lossy().trim().to_string();
    if stem.is_empty() || looks_like_guid(&stem) {
        return None;
    }
    let mut chars = stem.chars();
    Some(match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => stem,
    })
}

fn resolve_aumid_registry_info(raw: &str) -> (Option<String>, Option<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (None, None);
    }
    let mut name: Option<String> = None;
    let mut icon_or_exe: Option<String> = None;

    for (root, prefix) in [
        (HKEY_CURRENT_USER, "Software\\Classes\\AppUserModelId\\"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Classes\\AppUserModelId\\"),
        (HKEY_CLASSES_ROOT, "AppUserModelId\\"),
    ] {
        let sub = format!("{prefix}{trimmed}");
        if name.is_none() {
            if let Some(dn) = read_reg_string(root, &sub, Some("DisplayName")) {
                let resolved = load_indirect_string(&dn).unwrap_or(dn);
                if !resolved.is_empty() && !looks_like_guid(&resolved) {
                    name = Some(resolved);
                }
            }
        }
        if icon_or_exe.is_none() {
            if let Some(icon) = read_reg_string(root, &sub, Some("IconUri")) {
                if let Some(norm) = normalize_icon_file_path(&icon) {
                    icon_or_exe = Some(norm);
                }
            }
        }
        if name.is_some() && icon_or_exe.is_some() {
            break;
        }
    }

    let first_seg = trimmed.split(['\\', '/', '!']).next().unwrap_or("").trim();
    if looks_like_guid(first_seg) {
        for (root, prefix) in [
            (HKEY_CURRENT_USER, "Software\\Classes\\CLSID\\"),
            (HKEY_LOCAL_MACHINE, "SOFTWARE\\Classes\\CLSID\\"),
            (HKEY_CLASSES_ROOT, "CLSID\\"),
        ] {
            let sub = format!("{prefix}{first_seg}");
            if icon_or_exe.is_none() {
                for server in ["LocalServer32", "InprocServer32"] {
                    let srv_sub = format!("{sub}\\{server}");
                    if let Some(cmd) = read_reg_string(root, &srv_sub, None) {
                        if let Some(exe) = extract_exe_from_command(&cmd) {
                            if Path::new(&exe).exists() {
                                icon_or_exe = Some(exe);
                                break;
                            } else if icon_or_exe.is_none() {
                                icon_or_exe = Some(exe);
                            }
                        }
                    }
                }
            }
            if name.is_none() {
                if let Some(def_val) = read_reg_string(root, &sub, None) {
                    let low = def_val.to_ascii_lowercase();
                    if !looks_like_guid(&def_val)
                        && !low.contains("toastactivator")
                        && !low.contains("notificationactivator")
                    {
                        name = Some(def_val);
                    }
                }
            }
            if name.is_some() && icon_or_exe.is_some() {
                break;
            }
        }
    }

    if name.is_none() {
        if let Some(ref path) = icon_or_exe {
            name = stem_display_name_from_path(path);
        }
    }
    (name, icon_or_exe)
}

pub fn resolve_aumid_icon_source(raw: &str) -> Option<String> {
    if raw.trim().is_empty() {
        return None;
    }
    if let Ok(g) = aumid_icon_cache().lock() {
        if let Some(hit) = g.get(raw) {
            return hit.clone();
        }
    }
    let (_, icon) = resolve_aumid_registry_info(raw);
    let usable = icon.filter(|p| Path::new(p).exists());
    if let Ok(mut g) = aumid_icon_cache().lock() {
        if g.len() > 256 {
            g.clear();
        }
        g.insert(raw.to_string(), usable.clone());
    }
    usable
}

pub fn resolve_app_display_name(raw: &str) -> String {
    if raw.is_empty() {
        return "Windows".to_string();
    }
    if let Ok(g) = apps_display_cache().lock() {
        if let Some(cached) = g.get(raw) {
            return cached.clone();
        }
    }
    let mut resolved = None;
    if !raw.contains('\\') && !raw.contains('/') {
        unsafe {
            let wide = to_wide(raw);
            if let Ok(item) = SHCreateItemInKnownFolder::<_, IShellItem>(
                &FOLDERID_AppsFolder,
                KF_FLAG_DEFAULT,
                PCWSTR(wide.as_ptr()),
            ) {
                if let Ok(pw) = item.GetDisplayName(SIGDN_NORMALDISPLAY) {
                    let s = pw.to_string().unwrap_or_default().trim().to_string();
                    CoTaskMemFree(Some(pw.0 as *const _));
                    if !s.is_empty() && !looks_like_guid(&s) {
                        resolved = Some(s);
                    }
                }
            }
        }
    }
    if resolved.is_none() {
        let (reg_name, _) = resolve_aumid_registry_info(raw);
        resolved = reg_name;
    }
    let final_name = resolved.unwrap_or_else(|| clean_app_id(raw));
    if let Ok(mut g) = apps_display_cache().lock() {
        if g.len() > 256 {
            g.clear();
        }
        g.insert(raw.to_string(), final_name.clone());
    }
    final_name
}

fn read_system_settings_aumid() -> String {
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, RegQueryValueExW, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
    };
    const FALLBACK: &str =
        "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
    unsafe {
        let sub = to_wide("SOFTWARE\\Microsoft\\SystemSettings");
        let val = to_wide("SystemSettingsAUMID");
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return FALLBACK.to_string();
        }
        let mut buf = [0u16; 260];
        let mut sz = (buf.len() * 2) as u32;
        let mut ty = REG_SZ;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && sz >= 2 {
            let n = (sz as usize / 2).min(buf.len());
            let s = String::from_utf16_lossy(&buf[..n])
                .trim_end_matches('\0')
                .trim()
                .to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    FALLBACK.to_string()
}

fn norm_match_token(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub fn open_app_notification_settings(raw_app_id: &str, app_name: &str) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NOTIF_NAV_GEN: AtomicU64 = AtomicU64::new(0);

    let gen = NOTIF_NAV_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let raw_id = raw_app_id.trim().to_string();
    let display_resolved = resolve_app_display_name(&raw_id);
    let clean_fallback = clean_app_id(&raw_id);

    let mut exact_candidates: Vec<String> = Vec::new();
    for cand in [app_name.trim(), display_resolved.trim(), clean_fallback.trim()] {
        let n = norm_match_token(cand);
        if !n.is_empty() && n != "windows" && !exact_candidates.contains(&n) {
            exact_candidates.push(n);
        }
    }

    if raw_id.is_empty() && exact_candidates.is_empty() {
        crate::native::shell_open("ms-settings:notifications", None);
        return;
    }

    std::thread::Builder::new()
        .name("batten-uia-notif".into())
        .spawn(move || unsafe {
            use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
            use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
            use windows::Win32::System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED,
            };
            use windows::Win32::UI::Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
                IUIAutomationItemContainerPattern, IUIAutomationScrollItemPattern,
                IUIAutomationScrollPattern, IUIAutomationVirtualizedItemPattern,
                ScrollAmount_LargeIncrement, ScrollAmount_NoAmount, TreeScope_Children,
                TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_CheckBoxControlTypeId,
                UIA_InvokePatternId, UIA_NamePropertyId, UIA_ScrollItemPatternId,
                UIA_ScrollPatternId, UIA_TogglePatternId, UIA_VirtualizedItemPatternId,
            };
            use windows::Win32::UI::Shell::{
                ApplicationActivationManager, IApplicationActivationManager, AO_NONE,
            };
            use windows::Win32::UI::WindowsAndMessaging::{
                EnumWindows, GetClassNameW, IsWindowVisible,
            };

            struct ComGuard(bool);
            impl Drop for ComGuard {
                fn drop(&mut self) {
                    if self.0 {
                        unsafe { CoUninitialize() };
                    }
                }
            }
            let _com = ComGuard(CoInitializeEx(None, COINIT_MULTITHREADED).is_ok());

            // 1. Try Windows 11 native COM direct activation (verified against NotificationController.dll):
            //    page=SettingsPageAppsNotifications&target=SystemSettings_Notifications_AppList&selectpath=<app_id>
            let mut com_activated = false;
            if !raw_id.is_empty() {
                let aumid = to_wide(&read_system_settings_aumid());
                let args = to_wide(&format!(
                    "page=SettingsPageAppsNotifications&target=SystemSettings_Notifications_AppList&selectpath={}",
                    raw_id
                ));
                if let Ok(aam) = CoCreateInstance::<_, IApplicationActivationManager>(
                    &ApplicationActivationManager,
                    None,
                    CLSCTX_LOCAL_SERVER,
                ) {
                    if aam
                        .ActivateApplication(PCWSTR(aumid.as_ptr()), PCWSTR(args.as_ptr()), AO_NONE)
                        .is_ok()
                    {
                        com_activated = true;
                    }
                }
            }
            if !com_activated {
                crate::native::shell_open("ms-settings:notifications", None);
            }

            let find_settings_hwnd = || -> Option<HWND> {
                let mut found: Vec<HWND> = Vec::new();
                unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
                    if !IsWindowVisible(hwnd).as_bool() {
                        return BOOL(1);
                    }
                    let mut cloaked = 0u32;
                    if DwmGetWindowAttribute(
                        hwnd,
                        DWMWA_CLOAKED,
                        &mut cloaked as *mut _ as *mut _,
                        std::mem::size_of::<u32>() as u32,
                    )
                    .is_ok()
                        && cloaked != 0
                    {
                        return BOOL(1);
                    }
                    let mut cls = [0u16; 96];
                    let len = GetClassNameW(hwnd, &mut cls);
                    let cname = String::from_utf16_lossy(&cls[..len as usize]);
                    if cname == "ApplicationFrameWindow" || cname.contains("SystemSettings") {
                        let out = &mut *(lparam.0 as *mut Vec<HWND>);
                        out.push(hwnd);
                    }
                    BOOL(1)
                }
                let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut Vec<HWND> as isize));
                for h in found {
                    if let Some(exe) = crate::native::window_exe_name(h) {
                        if exe.eq_ignore_ascii_case("systemsettings.exe") {
                            return Some(h);
                        }
                        if exe.eq_ignore_ascii_case("applicationframehost.exe") {
                            let mut tb = [0u16; 128];
                            let tl = windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(h, &mut tb);
                            let title = String::from_utf16_lossy(&tb[..tl as usize]).to_ascii_lowercase();
                            if title.contains("设置") || title.contains("settings") {
                                return Some(h);
                            }
                        }
                    }
                }
                None
            };

            let uia = match CoCreateInstance::<_, IUIAutomation>(
                &CUIAutomation,
                None,
                CLSCTX_INPROC_SERVER,
            ) {
                Ok(u) => u,
                Err(_) => return,
            };

            let mut settings_hwnd = HWND::default();
            for _ in 0..16 {
                if NOTIF_NAV_GEN.load(Ordering::SeqCst) != gen {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(160));
                if let Some(h) = find_settings_hwnd() {
                    settings_hwnd = h;
                    break;
                }
            }
            if settings_hwnd.0.is_null() {
                return;
            }

            let find_by_aid = |root: &IUIAutomationElement, aid: &str| -> Option<IUIAutomationElement> {
                let v = windows_core::VARIANT::from(aid);
                let cond = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &v).ok()?;
                root.FindFirst(TreeScope_Descendants, &cond).ok()
            };

            // Give COM navigation a moment to settle into either the detail page or sender list
            std::thread::sleep(std::time::Duration::from_millis(320));
            if NOTIF_NAV_GEN.load(Ordering::SeqCst) != gen {
                return;
            }

            let Ok(root) = uia.ElementFromHandle(settings_hwnd) else {
                return;
            };

            // Verify whether COM fast-path already landed directly inside the target app's detail page
            let list_el = find_by_aid(&root, "SystemSettings_Notifications_AppList");
            if list_el.is_none() && com_activated {
                // If detail page already shows a matching heading/title and app list is absent, done!
                let mut already_there = false;
                if let Ok(tcond) = uia.CreateTrueCondition() {
                    if let Ok(arr) = root.FindAll(TreeScope_Descendants, &tcond) {
                        let cnt = arr.Length().unwrap_or(0).min(160);
                        for i in 0..cnt {
                            let Ok(el) = arr.GetElement(i) else { continue };
                            let nm = el
                                .CurrentName()
                                .map(|b| norm_match_token(&b.to_string()))
                                .unwrap_or_default();
                            if !nm.is_empty() && exact_candidates.iter().any(|c| c == &nm) {
                                already_there = true;
                                break;
                            }
                        }
                    }
                }
                if already_there {
                    return;
                }
            }

            // Locate or wait briefly for the sender list container in Notifications settings
            let mut app_list = list_el;
            if app_list.is_none() {
                if com_activated {
                    crate::native::shell_open("ms-settings:notifications", None);
                }
                for _ in 0..10 {
                    if NOTIF_NAV_GEN.load(Ordering::SeqCst) != gen {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    if let Some(el) = find_by_aid(&root, "SystemSettings_Notifications_AppList") {
                        app_list = Some(el);
                        break;
                    }
                }
            }

            let is_matching_row = |el: &IUIAutomationElement| -> bool {
                let nm = el
                    .CurrentName()
                    .map(|b| norm_match_token(&b.to_string()))
                    .unwrap_or_default();
                let aid = el
                    .CurrentAutomationId()
                    .map(|b| norm_match_token(&b.to_string()))
                    .unwrap_or_default();
                if !raw_id.is_empty() && aid.contains(&norm_match_token(&raw_id)) {
                    return true;
                }
                if !nm.is_empty() && exact_candidates.iter().any(|c| nm == *c) {
                    return true;
                }
                // Check direct text children if row container name is empty/composite
                if let Ok(cond) = uia.CreateTrueCondition() {
                    if let Ok(children) = el.FindAll(TreeScope_Children, &cond) {
                        let cc = children.Length().unwrap_or(0).min(12);
                        for ci in 0..cc {
                            if let Ok(ch) = children.GetElement(ci) {
                                let cnm = ch
                                    .CurrentName()
                                    .map(|b| norm_match_token(&b.to_string()))
                                    .unwrap_or_default();
                                if !cnm.is_empty() && exact_candidates.iter().any(|c| cnm == *c) {
                                    return true;
                                }
                            }
                        }
                    }
                }
                false
            };

            let invoke_safe_nav_in_row = |row: &IUIAutomationElement| -> bool {
                // Realize & scroll row into view before inspecting descendants
                if let Ok(vp) = row
                    .GetCurrentPattern(UIA_VirtualizedItemPatternId)
                    .and_then(|u| u.cast::<IUIAutomationVirtualizedItemPattern>())
                {
                    let _ = vp.Realize();
                }
                if let Ok(sp) = row
                    .GetCurrentPattern(UIA_ScrollItemPatternId)
                    .and_then(|u| u.cast::<IUIAutomationScrollItemPattern>())
                {
                    let _ = sp.ScrollIntoView();
                }
                // Never invoke anything carrying TogglePattern or CheckBox ControlType
                let is_toggle_or_checkbox = |el: &IUIAutomationElement| -> bool {
                    if el.GetCurrentPattern(UIA_TogglePatternId).is_ok() {
                        return true;
                    }
                    if let Ok(ct) = el.CurrentControlType() {
                        if ct == UIA_CheckBoxControlTypeId {
                            return true;
                        }
                    }
                    let cls = el
                        .CurrentClassName()
                        .map(|b| b.to_string().to_ascii_lowercase())
                        .unwrap_or_default();
                    cls.contains("toggleswitch")
                };

                if let Ok(cond) = uia.CreateTrueCondition() {
                    if let Ok(desc) = row.FindAll(TreeScope_Descendants, &cond) {
                        let dc = desc.Length().unwrap_or(0).min(32);
                        for di in 0..dc {
                            let Ok(el) = desc.GetElement(di) else { continue };
                            if is_toggle_or_checkbox(&el) {
                                continue;
                            }
                            if let Ok(inv) = el
                                .GetCurrentPattern(UIA_InvokePatternId)
                                .and_then(|u| u.cast::<IUIAutomationInvokePattern>())
                            {
                                return inv.Invoke().is_ok();
                            }
                        }
                    }
                }
                if !is_toggle_or_checkbox(row) {
                    if let Ok(inv) = row
                        .GetCurrentPattern(UIA_InvokePatternId)
                        .and_then(|u| u.cast::<IUIAutomationInvokePattern>())
                    {
                        return inv.Invoke().is_ok();
                    }
                }
                false
            };

            if let Some(list) = app_list {
                // Fast virtualized lookup via ItemContainerPattern first
                if let Ok(icp) = list
                    .GetCurrentPattern(windows::Win32::UI::Accessibility::UIA_ItemContainerPatternId)
                    .and_then(|u| u.cast::<IUIAutomationItemContainerPattern>())
                {
                    for cand in &exact_candidates {
                        let var = windows_core::VARIANT::from(cand.as_str());
                        if let Ok(item) = icp.FindItemByProperty(None, UIA_NamePropertyId, &var) {
                            if invoke_safe_nav_in_row(&item) {
                                return;
                            }
                        }
                    }
                }

                // Bounded scroll fallback inside the sender list / enclosing scroll viewer
                let scroll_pat = list
                    .GetCurrentPattern(UIA_ScrollPatternId)
                    .and_then(|u| u.cast::<IUIAutomationScrollPattern>())
                    .ok()
                    .or_else(|| {
                        let walker = uia.ControlViewWalker().ok()?;
                        let mut cur = list.clone();
                        for _ in 0..5 {
                            cur = walker.GetParentElement(&cur).ok()?;
                            if let Ok(sp) = cur
                                .GetCurrentPattern(UIA_ScrollPatternId)
                                .and_then(|u| u.cast::<IUIAutomationScrollPattern>())
                            {
                                return Some(sp);
                            }
                        }
                        None
                    });

                let mut last_pct = -1.0f64;
                for _step in 0..18 {
                    if NOTIF_NAV_GEN.load(Ordering::SeqCst) != gen {
                        break;
                    }
                    if let Ok(cond) = uia.CreateTrueCondition() {
                        if let Ok(items) = list.FindAll(TreeScope_Children, &cond) {
                            let count = items.Length().unwrap_or(0).min(120);
                            for idx in 0..count {
                                if let Ok(row) = items.GetElement(idx) {
                                    if is_matching_row(&row) && invoke_safe_nav_in_row(&row) {
                                        return;
                                    }
                                }
                            }
                        }
                    }
                    let Some(ref sp) = scroll_pat else { break };
                    let pct = sp.CurrentVerticalScrollPercent().unwrap_or(100.0);
                    if pct >= 99.5 || (pct - last_pct).abs() < 0.05 && last_pct >= 0.0 {
                        break;
                    }
                    last_pct = pct;
                    if sp.Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeIncrement).is_err() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(120));
                }
            }
        })
        .ok();
}

pub fn clean_app_id(raw: &str) -> String {
    let s = raw.split('!').next().unwrap_or(raw);
    let s = s.split('_').next().unwrap_or(s);
    let last = s.rsplit(['\\', '/']).next().unwrap_or(s);
    let last = last.strip_suffix(".exe").or_else(|| last.strip_suffix(".EXE")).unwrap_or(last);
    let last = if last.starts_with("com.") && last.contains('.') {
        last.rsplit('.').next().unwrap_or(last)
    } else {
        last
    };
    if last.is_empty() || looks_like_guid(last) {
        "Windows".to_string()
    } else {
        let mut chars = last.chars();
        match chars.next() {
            Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
            None => last.to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedToast {
    pub title: String,
    pub body: String,
    pub launch: String,
    pub activation_type: String,
    pub action_uri: String,
    pub logo_image: String,
    pub logo_circle: bool,
    pub hero_image: String,
    pub inline_image: String,
    pub actions: Vec<ToastAction>,
}

pub fn normalize_toast_image_src(raw: &str) -> String {
    let trimmed = unescape_xml(raw).trim().to_string();
    if trimmed.is_empty() {
        return String::new();
    }
    let no_frag = trimmed
        .split('#')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("")
        .trim();
    if no_frag.is_empty() {
        return String::new();
    }
    let lower = no_frag.to_ascii_lowercase();
    let local = if lower.starts_with("file:///") {
        percent_decode_uri_value(&no_frag[8..])
    } else if lower.starts_with("file://localhost/") {
        percent_decode_uri_value(&no_frag["file://localhost/".len()..])
    } else if lower.contains("://") && !lower.starts_with("file://") {
        // Remote URLs / ms-appx / ms-appdata / data URIs are not direct filesystem files.
        return String::new();
    } else {
        no_frag.to_string()
    };
    let norm = local.trim().trim_matches('"').replace('/', "\\");
    let bytes = norm.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        norm
    } else {
        String::new()
    }
}

fn find_xml_tag_end(bytes: &[u8], mut i: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

fn match_closing_text_tag(bytes: &[u8], lt: usize) -> Option<usize> {
    let rest = bytes.get(lt..)?;
    if rest.len() < 7 || !rest[..6].eq_ignore_ascii_case(b"</text") {
        return None;
    }
    let mut j = lt + 6;
    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
        j += 1;
    }
    (j < bytes.len() && bytes[j] == b'>').then_some(j + 1)
}

fn extract_toast_text_elements(xml: &str) -> Vec<String> {
    let bytes = xml.as_bytes();
    let mut texts = Vec::new();
    let mut i = 0usize;
    while let Some(lt_rel) = xml[i..].find('<') {
        let lt = i + lt_rel;
        let after = &bytes[lt..];
        if after.starts_with(b"<![CDATA[") {
            if let Some(end_rel) = xml[lt + 9..].find("]]>") {
                i = lt + 9 + end_rel + 3;
                continue;
            }
            break;
        }
        if after.starts_with(b"<!--") {
            if let Some(end_rel) = xml[lt + 4..].find("-->") {
                i = lt + 4 + end_rel + 3;
                continue;
            }
            break;
        }
        if after.len() >= 6
            && after[..5].eq_ignore_ascii_case(b"<text")
            && matches!(after[5], b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n')
        {
            let Some(gt) = find_xml_tag_end(bytes, lt + 5) else {
                break;
            };
            let mut k = gt;
            while k > lt + 5 && bytes[k - 1].is_ascii_whitespace() {
                k -= 1;
            }
            if k > lt + 5 && bytes[k - 1] == b'/' {
                i = gt + 1;
                continue;
            }

            let mut buf = String::new();
            let mut seg_start = gt + 1;
            let mut pos = seg_start;
            let mut closed = false;
            while let Some(inner_lt_rel) = xml[pos..].find('<') {
                let inner_lt = pos + inner_lt_rel;
                let inner_after = &bytes[inner_lt..];
                if inner_after.starts_with(b"<![CDATA[") {
                    if inner_lt > seg_start {
                        buf.push_str(&unescape_xml(&xml[seg_start..inner_lt]));
                    }
                    let cdata_start = inner_lt + 9;
                    if let Some(end_rel) = xml[cdata_start..].find("]]>") {
                        let cdata_end = cdata_start + end_rel;
                        buf.push_str(&xml[cdata_start..cdata_end]);
                        pos = cdata_end + 3;
                        seg_start = pos;
                    } else {
                        break;
                    }
                } else if inner_after.starts_with(b"<!--") {
                    if inner_lt > seg_start {
                        buf.push_str(&unescape_xml(&xml[seg_start..inner_lt]));
                    }
                    let comment_start = inner_lt + 4;
                    if let Some(end_rel) = xml[comment_start..].find("-->") {
                        pos = comment_start + end_rel + 3;
                        seg_start = pos;
                    } else {
                        break;
                    }
                } else if let Some(close_end) = match_closing_text_tag(bytes, inner_lt) {
                    if inner_lt > seg_start {
                        buf.push_str(&unescape_xml(&xml[seg_start..inner_lt]));
                    }
                    closed = true;
                    i = close_end;
                    break;
                } else {
                    pos = inner_lt + 1;
                }
            }
            if !closed {
                break;
            }
            let trimmed = buf.trim();
            if !trimmed.is_empty() {
                texts.push(trimmed.to_string());
            }
            continue;
        }
        i = lt + 1;
    }
    texts
}

fn find_opening_tag_attrs<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let bytes = xml.as_bytes();
    let tag_bytes = tag.as_bytes();
    let mut i = 0usize;
    while let Some(lt_rel) = xml[i..].find('<') {
        let lt = i + lt_rel;
        let after = &bytes[lt..];
        if after.starts_with(b"<![CDATA[") {
            if let Some(end_rel) = xml[lt + 9..].find("]]>") {
                i = lt + 9 + end_rel + 3;
                continue;
            }
            break;
        }
        if after.starts_with(b"<!--") {
            if let Some(end_rel) = xml[lt + 4..].find("-->") {
                i = lt + 4 + end_rel + 3;
                continue;
            }
            break;
        }
        let name_start = lt + 1;
        let name_end = name_start + tag_bytes.len();
        if name_end < bytes.len()
            && bytes[name_start..name_end].eq_ignore_ascii_case(tag_bytes)
            && matches!(bytes[name_end], b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n')
        {
            let Some(gt) = find_xml_tag_end(bytes, name_end) else {
                break;
            };
            out.push(&xml[name_end..gt]);
            i = gt + 1;
        } else {
            i = lt + 1;
        }
    }
    out
}

fn find_opening_toast_tag_attrs(xml: &str) -> Option<&str> {
    find_opening_tag_attrs(xml, "toast").into_iter().next()
}

fn is_dismiss_toast_action(content: &str, args: &str) -> bool {
    let cl = content.trim().to_ascii_lowercase();
    let al = args.trim().to_ascii_lowercase();
    [
        "dismiss", "cancel", "close", "snooze", "ignore", "关闭", "取消", "忽略", "稍后",
    ]
    .iter()
    .any(|kw| cl.contains(kw) || al.contains(kw))
}

fn extract_toast_primary_action_uri(xml: &str) -> String {
    let mut proto_hit = None;
    let mut fallback_hit = None;
    for attrs in find_opening_tag_attrs(xml, "action") {
        let Some(args) = extract_xml_attr(attrs, "arguments") else {
            continue;
        };
        let trimmed = args.trim();
        if trimmed.is_empty() || !is_safe_protocol_uri(trimmed) {
            continue;
        }
        let content = extract_xml_attr(attrs, "content").unwrap_or_default();
        if is_dismiss_toast_action(&content, trimmed) {
            continue;
        }
        let act_ty = extract_xml_attr(attrs, "activationType")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if act_ty == "protocol" {
            proto_hit = Some(trimmed.to_string());
            break;
        }
        if fallback_hit.is_none() && trimmed.contains("://") {
            fallback_hit = Some(trimmed.to_string());
        }
    }
    proto_hit.or(fallback_hit).unwrap_or_default()
}

fn extract_xml_attr(attrs: &str, name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'>' {
            i += 1;
        }
        let key = &attrs[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote == b'"' || quote == b'\'' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let raw_val = &attrs[val_start..i];
            if i < bytes.len() {
                i += 1;
            }
            if key.eq_ignore_ascii_case(name) {
                return Some(unescape_xml(raw_val.trim()));
            }
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if key.eq_ignore_ascii_case(name) {
                return Some(unescape_xml(attrs[val_start..i].trim()));
            }
        }
    }
    None
}

fn extract_toast_actions(xml: &str) -> Vec<ToastAction> {
    let mut actions = Vec::new();
    for attrs in find_opening_tag_attrs(xml, "action") {
        let content = extract_xml_attr(attrs, "content")
            .unwrap_or_default()
            .trim()
            .to_string();
        if content.is_empty() {
            continue;
        }
        let arguments = extract_xml_attr(attrs, "arguments")
            .unwrap_or_default()
            .trim()
            .to_string();
        if is_dismiss_toast_action(&content, &arguments) {
            continue;
        }
        let activation_type = extract_xml_attr(attrs, "activationType")
            .unwrap_or_else(|| "foreground".to_string())
            .trim()
            .to_ascii_lowercase();
        if activation_type == "system" && arguments.eq_ignore_ascii_case("dismiss") {
            continue;
        }
        actions.push(ToastAction {
            content,
            arguments,
            activation_type,
        });
        if actions.len() >= 3 {
            break;
        }
    }
    actions
}

#[derive(Clone, Copy, Debug)]
struct OtpKeywordSpan {
    start: usize,
    end: usize,
    strong: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OtpCandKind {
    PrefixedGoogle,
    GroupedNumeric,
    Numeric,
    AlnumUpper,
    AlnumMixed,
}

#[derive(Clone, Debug)]
struct OtpCandidate {
    start: usize,
    end: usize,
    code: String,
    kind: OtpCandKind,
}

fn normalize_otp_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\u{FF10}'..='\u{FF19}' => {
                out.push((b'0' + (ch as u32 - 0xFF10) as u8) as char);
            }
            '\u{FF21}'..='\u{FF3A}' => {
                out.push((b'A' + (ch as u32 - 0xFF21) as u8) as char);
            }
            '\u{FF41}'..='\u{FF5A}' => {
                out.push((b'a' + (ch as u32 - 0xFF41) as u8) as char);
            }
            '\u{FF0D}' | '\u{2013}' | '\u{2014}' | '\u{2212}' => out.push('-'),
            '\u{00A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => {
                out.push(' ');
            }
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' => {}
            _ => out.push(ch),
        }
    }
    out
}

fn is_ascii_word_boundary_before(s: &str, idx: usize) -> bool {
    s[..idx]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_ascii_alphanumeric())
}

fn is_ascii_word_boundary_after(s: &str, idx: usize) -> bool {
    s[idx..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric())
}

fn extract_webotp_code(text: &str) -> Option<String> {
    for seg in text.split(['\n', '·']) {
        let bytes = seg.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'@'
                && (i == 0 || seg[..i].chars().next_back().is_some_and(|c| c.is_whitespace()))
            {
                let dom_start = i + 1;
                let mut d = dom_start;
                while d < bytes.len()
                    && (bytes[d].is_ascii_alphanumeric() || matches!(bytes[d], b'.' | b'-'))
                {
                    d += 1;
                }
                let domain = &seg[dom_start..d];
                let valid_domain = domain.contains('.')
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
                    && domain
                        .rsplit('.')
                        .next()
                        .is_some_and(|tld| !tld.is_empty() && tld.bytes().any(|b| b.is_ascii_alphabetic()));
                if valid_domain {
                    let mut k = d;
                    let mut saw_ws = false;
                    while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                        saw_ws = true;
                        k += 1;
                    }
                    if saw_ws && k < bytes.len() && bytes[k] == b'#' {
                        let c_start = k + 1;
                        let mut c_end = c_start;
                        while c_end < bytes.len()
                            && (bytes[c_end].is_ascii_alphanumeric() || bytes[c_end] == b'-')
                        {
                            c_end += 1;
                        }
                        if c_end < bytes.len() && bytes[c_end].is_ascii_alphanumeric() {
                            i += 1;
                            continue;
                        }
                        let raw = &seg[c_start..c_end];
                        let code: String = raw.chars().filter(|&c| c != '-').collect();
                        if (4..=8).contains(&code.len())
                            && code.bytes().all(|b| b.is_ascii_alphanumeric())
                            && code.bytes().any(|b| b.is_ascii_digit())
                        {
                            return Some(code);
                        }
                    }
                }
            }
            let ch = seg[i..].chars().next().unwrap_or('\0');
            i += ch.len_utf8().max(1);
        }
    }
    None
}

fn preceding_ascii_word(lower: &str, before_idx: usize) -> Option<&str> {
    let slice = &lower[..before_idx];
    let trimmed = slice.trim_end_matches(|c: char| c.is_whitespace() || c == '-');
    let start = trimmed
        .rfind(|c: char| !c.is_ascii_alphanumeric())
        .map(|pos| {
            let ch = trimmed[pos..].chars().next().unwrap_or('\0');
            pos + ch.len_utf8()
        })
        .unwrap_or(0);
    let word = &trimmed[start..];
    (!word.is_empty() && before_idx - trimmed.len() <= 24).then_some(word)
}

fn is_negative_code_context(lower: &str, start: usize) -> bool {
    const NEG_BEFORE_CODE: &[&str] = &[
        "error", "err", "exit", "status", "http", "return", "response", "zip", "postal", "area",
        "country", "promo", "coupon", "discount", "referral", "invite", "qr", "bar", "source",
        "vs", "studio", "claude", "color", "hex", "product", "item", "tracking", "flight",
        "airport", "currency", "swift", "sort", "routing",
    ];
    let prefix = lower[..start]
        .chars()
        .rev()
        .take(24)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>();
    if let Some(word) = preceding_ascii_word(lower, start) {
        if NEG_BEFORE_CODE.contains(&word) {
            return true;
        }
    }
    // Check two-word negative prefixes like "vs code", "error code", "promo code"
    let p_trim = prefix.trim_end_matches(|c: char| c.is_whitespace() || c == '-');
    NEG_BEFORE_CODE.iter().any(|&neg| {
        p_trim.ends_with(neg)
            && is_ascii_word_boundary_before(p_trim, p_trim.len() - neg.len())
    })
}

fn is_negative_pin_context(lower: &str, start: usize, end: usize) -> bool {
    const NEG_BEFORE_PIN: &[&str] = &[
        "map", "drop", "bowling", "safety", "hair", "rolling", "push",
    ];
    if let Some(word) = preceding_ascii_word(lower, start) {
        if NEG_BEFORE_PIN.contains(&word) {
            return true;
        }
    }
    let after = &lower[end..];
    after.starts_with(" to ") || after.starts_with(" this ") || after.starts_with(" message")
}

fn find_otp_keyword_spans(combined: &str) -> Vec<OtpKeywordSpan> {
    const STRONG_CJK: &[&str] = &[
        "验证码", "校验码", "动态码", "动态密码", "动态口令", "安全码", "登录码", "短信码",
        "确认码", "认证码", "随机码", "激活码", "授权码", "一次性密码", "一次性口令",
        "安全口令", "验证口令", "交易码", "支付码", "取件码", "提货码", "提现码", "绑定码",
        "注册码", "找回码", "重置码", "解锁码", "身份码", "登录凭证", "验证代码", "校验代码",
        "安全代码", "登录代码", "apple id 代码", "apple 账户代码",
    ];
    const STRONG_EN_PHRASES: &[&str] = &[
        "verification code", "security code", "login code", "log-in code", "sign-in code",
        "sign in code", "signin code", "one-time code", "one time code", "one-time password",
        "one time password", "one-time passcode", "one time passcode", "confirmation code",
        "authentication code", "auth code", "access code", "reset code", "recovery code",
        "2fa code", "mfa code", "sms code", "steam guard code", "verification pin",
        "security pin", "login pin", "otp code",
    ];
    const STRONG_EN_WORDS: &[&str] = &["otp", "passcode", "totp", "2fa"];
    const WEAK_EN_WORDS: &[&str] = &["verify", "verification", "authenticate", "authentication"];

    let lower = combined.to_ascii_lowercase();
    let mut spans = Vec::new();

    let push_if_uncovered = |spans: &mut Vec<OtpKeywordSpan>, start: usize, end: usize, strong: bool| {
        if spans
            .iter()
            .any(|s| s.start <= start && s.end >= end && (s.strong || !strong))
        {
            return;
        }
        spans.push(OtpKeywordSpan { start, end, strong });
    };

    for &kw in STRONG_CJK {
        let mut off = 0usize;
        while let Some(pos) = lower[off..].find(kw) {
            let start = off + pos;
            let end = start + kw.len();
            push_if_uncovered(&mut spans, start, end, true);
            off = end;
        }
    }

    for &phrase in STRONG_EN_PHRASES {
        let mut off = 0usize;
        while let Some(pos) = lower[off..].find(phrase) {
            let start = off + pos;
            let end = start + phrase.len();
            if is_ascii_word_boundary_before(&lower, start)
                && is_ascii_word_boundary_after(&lower, end)
            {
                push_if_uncovered(&mut spans, start, end, true);
            }
            off = end;
        }
    }

    for &word in STRONG_EN_WORDS {
        let mut off = 0usize;
        while let Some(pos) = lower[off..].find(word) {
            let start = off + pos;
            let end = start + word.len();
            if is_ascii_word_boundary_before(&lower, start)
                && is_ascii_word_boundary_after(&lower, end)
            {
                push_if_uncovered(&mut spans, start, end, true);
            }
            off = end;
        }
    }

    // Guarded single-word "code"
    {
        let word = "code";
        let mut off = 0usize;
        while let Some(pos) = lower[off..].find(word) {
            let start = off + pos;
            let end = start + word.len();
            if is_ascii_word_boundary_before(&lower, start)
                && is_ascii_word_boundary_after(&lower, end)
                && !is_negative_code_context(&lower, start)
            {
                push_if_uncovered(&mut spans, start, end, false);
            }
            off = end;
        }
    }

    // Guarded single-word "pin"
    {
        let word = "pin";
        let mut off = 0usize;
        while let Some(pos) = lower[off..].find(word) {
            let start = off + pos;
            let end = start + word.len();
            if is_ascii_word_boundary_before(&lower, start)
                && is_ascii_word_boundary_after(&lower, end)
                && !is_negative_pin_context(&lower, start, end)
            {
                push_if_uncovered(&mut spans, start, end, false);
            }
            off = end;
        }
    }

    for &word in WEAK_EN_WORDS {
        let mut off = 0usize;
        while let Some(pos) = lower[off..].find(word) {
            let start = off + pos;
            let end = start + word.len();
            if is_ascii_word_boundary_before(&lower, start)
                && is_ascii_word_boundary_after(&lower, end)
            {
                push_if_uncovered(&mut spans, start, end, false);
            }
            off = end;
        }
    }

    spans
}

fn find_explicit_digit_hint(combined: &str, keywords: &[OtpKeywordSpan]) -> Option<usize> {
    let lower = combined.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for i in 0..bytes.len() {
        let d = bytes[i];
        if !(b'4'..=b'8').contains(&d) {
            continue;
        }
        if i > 0 && bytes[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        let n = (d - b'0') as usize;
        let rest = &lower[i + 1..];
        if let Some(after) = rest.strip_prefix("位") {
            let after_trim = after.trim_start();
            if after_trim.starts_with("数字")
                || after_trim.starts_with("字符")
                || after_trim.starts_with("字母")
                || keywords.iter().any(|kw| {
                    kw.start >= i + 1 + "位".len()
                        && kw.start - (i + 1 + "位".len()) <= 12
                })
            {
                return Some(n);
            }
        }
        if rest.starts_with("-digit") || rest.starts_with(" digit") {
            return Some(n);
        }
    }
    None
}

fn is_url_terminator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '，' | '。' | '！' | '？' | '；' | '：' | '（' | '）' | '【' | '】' | '<' | '>' | '"' | '\'' | '“' | '”' | '·'
        )
}

fn has_otp_keyword_inside(text: &str) -> bool {
    const KWS: &[&str] = &[
        "验证码", "校验码", "动态码", "安全码", "登录码", "确认码", "otp", "code", "pin",
        "passcode", "verify",
    ];
    let lower = text.to_ascii_lowercase();
    KWS.iter().any(|k| lower.contains(k))
}

fn collect_noise_spans(combined: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let lower = combined.to_ascii_lowercase();
    let bytes = combined.as_bytes();

    // 1. Sender signature tags at start or end of a segment (e.g. 【招商银行】 or 【12306】)
    let mut seg_start = 0usize;
    for raw_seg in combined.split(['\n', '·']) {
        let seg_end = seg_start + raw_seg.len();
        let lead_ws = raw_seg.len() - raw_seg.trim_start().len();
        let s = raw_seg.trim_start();
        for (open, close) in [('【', '】'), ('[', ']')] {
            if let Some(after_open) = s.strip_prefix(open) {
                if let Some(close_rel) = after_open.find(close) {
                    let inner = &after_open[..close_rel];
                    let tag_start = seg_start + lead_ws;
                    let tag_end = tag_start + open.len_utf8() + close_rel + close.len_utf8();
                    let trailing = after_open[close_rel + close.len_utf8()..].trim();
                    let has_more_content = !trailing.is_empty();
                    if has_more_content && !has_otp_keyword_inside(inner) {
                        spans.push((tag_start, tag_end));
                    }
                }
            }
            let r_trim = raw_seg.trim_end_matches(|c: char| {
                c.is_whitespace() || matches!(c, '。' | '!' | '！' | '.' | '，' | ',')
            });
            if let Some(before_close) = r_trim.strip_suffix(close) {
                if let Some(open_rel) = before_close.rfind(open) {
                    let inner = &before_close[open_rel + open.len_utf8()..];
                    let tag_start = seg_start + open_rel;
                    let tag_end = seg_start + r_trim.len();
                    let before_tag = raw_seg[..open_rel].trim_end();
                    let preceded_by_connector = before_tag.ends_with(':')
                        || before_tag.ends_with('：')
                        || before_tag.ends_with('为')
                        || before_tag.ends_with('是')
                        || before_tag.to_ascii_lowercase().ends_with("is")
                        || before_tag.is_empty();
                    if !preceded_by_connector && !has_otp_keyword_inside(inner) {
                        spans.push((tag_start, tag_end));
                    }
                }
            }
        }
        seg_start = seg_end;
        if seg_start < bytes.len() {
            let sep = combined[seg_start..].chars().next().unwrap_or('\n');
            seg_start += sep.len_utf8();
        }
    }

    // 2. URLs
    for prefix in ["https://", "http://", "www."] {
        let mut off = 0usize;
        while let Some(pos) = lower[off..].find(prefix) {
            let start = off + pos;
            let mut end = start + prefix.len();
            while end < bytes.len() {
                let ch = combined[end..].chars().next().unwrap_or(' ');
                if is_url_terminator(ch) {
                    break;
                }
                end += ch.len_utf8();
            }
            spans.push((start, end));
            off = end;
        }
    }

    // 3. Email addresses
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let mut l = i;
            while l > 0
                && (bytes[l - 1].is_ascii_alphanumeric()
                    || matches!(bytes[l - 1], b'.' | b'_' | b'-' | b'+'))
            {
                l -= 1;
            }
            let mut r = i + 1;
            while r < bytes.len()
                && (bytes[r].is_ascii_alphanumeric() || matches!(bytes[r], b'.' | b'-'))
            {
                r += 1;
            }
            if l < i && r > i + 3 && combined[i + 1..r].contains('.') {
                spans.push((l, r));
            }
        }
        i += 1;
    }

    // 4. Masked phones / accounts (e.g. 138****5678, ****1234)
    i = 0;
    while i < bytes.len() {
        if bytes[i] == b'*' {
            let mut star_end = i;
            while star_end < bytes.len() && bytes[star_end] == b'*' {
                star_end += 1;
            }
            if star_end - i >= 2 {
                let mut l = i;
                while l > 0 && bytes[l - 1].is_ascii_digit() {
                    l -= 1;
                }
                let mut r = star_end;
                while r < bytes.len() && bytes[r].is_ascii_digit() {
                    r += 1;
                }
                if r > star_end || l < i {
                    spans.push((l, r));
                }
            }
            i = star_end;
            continue;
        }
        i += 1;
    }

    // 5. Dates (YYYY-MM-DD / YYYY/MM/DD / YYYY.MM.DD / YYYYMMDD / MM/DD/YYYY), Times (HH:MM[:SS]),
    //    IPv4, SemVer, and hyphenated phone numbers (400-xxx-xxxx / 0xx-xxxxxxxx).
    i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            // Scan dash/slash/dot/colon chained numeric run
            let start = i;
            let mut j = i;
            let mut seps = Vec::new();
            let mut seg_lens = Vec::new();
            let mut cur_len = 0usize;
            while j < bytes.len() {
                if bytes[j].is_ascii_digit() {
                    cur_len += 1;
                    j += 1;
                } else if matches!(bytes[j], b'-' | b'/' | b'.' | b':')
                    && j + 1 < bytes.len()
                    && bytes[j + 1].is_ascii_digit()
                {
                    seg_lens.push(cur_len);
                    seps.push(bytes[j]);
                    cur_len = 0;
                    j += 1;
                } else {
                    break;
                }
            }
            seg_lens.push(cur_len);

            if seps.len() == 1 && seps[0] == b':' && seg_lens[0] <= 2 && seg_lens[1] == 2 {
                spans.push((start, j)); // HH:MM
            } else if seps.len() == 2
                && seps[0] == b':'
                && seps[1] == b':'
                && seg_lens[0] <= 2
                && seg_lens[1] == 2
                && seg_lens[2] == 2
            {
                spans.push((start, j)); // HH:MM:SS
            } else if seps.len() == 2 && (seps[0] == seps[1]) {
                let is_date = matches!(seps[0], b'-' | b'/' | b'.')
                    && ((seg_lens[0] == 4
                        && (1..=2).contains(&seg_lens[1])
                        && (1..=2).contains(&seg_lens[2])
                        && (combined[start..start + 4].starts_with("19")
                            || combined[start..start + 4].starts_with("20")))
                        || ((1..=2).contains(&seg_lens[0])
                            && (1..=2).contains(&seg_lens[1])
                            && seg_lens[2] == 4));
                let is_hyphen_phone = seps[0] == b'-'
                    && ((combined[start..].starts_with("400-")
                        || combined[start..].starts_with("800-"))
                        || (seg_lens[0] >= 2 && seg_lens[1] >= 3 && seg_lens[2] >= 4));
                if is_date || is_hyphen_phone {
                    spans.push((start, j));
                }
            } else if seps.len() == 1
                && seps[0] == b'-'
                && seg_lens[0] >= 3
                && seg_lens[0] <= 4
                && combined[start..].starts_with('0')
                && seg_lens[1] >= 7
            {
                spans.push((start, j)); // Landline 0xx-xxxxxxx
            } else if seps.len() == 3 && seps.iter().all(|&s| s == b'.') {
                spans.push((start, j)); // IPv4
            } else if seps.len() == 2 && seps.iter().all(|&s| s == b'.') {
                spans.push((start, j)); // SemVer x.y.z
            } else if seps.is_empty() && seg_lens[0] == 8 {
                let tok = &combined[start..j];
                if let (Ok(y), Ok(m), Ok(d)) = (
                    tok[0..4].parse::<u32>(),
                    tok[4..6].parse::<u32>(),
                    tok[6..8].parse::<u32>(),
                ) {
                    if (1900..=2099).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)
                    {
                        spans.push((start, j)); // YYYYMMDD
                    }
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }

    spans
}

fn overlaps_any(start: usize, end: usize, spans: &[(usize, usize)]) -> bool {
    spans.iter().any(|&(s, e)| start < e && end > s)
}

fn is_disallowed_alnum_token(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    if lower.starts_with("0x") {
        return true;
    }
    if (lower.starts_with('v') || lower.starts_with('q'))
        && lower.len() >= 2
        && lower[1..].bytes().all(|b| b.is_ascii_digit())
    {
        return true;
    }
    const KNOWN_TECH: &[&str] = &[
        "utf8", "utf16", "utf32", "sha1", "sha256", "sha512", "md5", "base64", "base32", "http2",
        "http3", "ipv4", "ipv6", "tls12", "tls13", "h264", "h265", "x264", "x265", "mp4", "mp3",
        "win10", "win11", "x86_64", "arm64", "aarch64", "oauth2", "es2020", "es2021", "es2022",
        "es2023", "es2024", "es2025", "es2026",
    ];
    if KNOWN_TECH.contains(&lower.as_str()) {
        return true;
    }
    const UNIT_SUFFIXES: &[&str] = &[
        "px", "kb", "mb", "gb", "tb", "ms", "hz", "ghz", "mhz", "min", "mins", "sec", "secs",
        "hr", "hrs", "am", "pm", "fps", "dpi", "p", "k",
    ];
    for &suf in UNIT_SUFFIXES {
        if let Some(num) = lower.strip_suffix(suf) {
            if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
                return true;
            }
        }
    }
    // e.g. 2026q4
    if lower.len() == 6
        && lower[..4].bytes().all(|b| b.is_ascii_digit())
        && lower.as_bytes()[4] == b'q'
        && (b'1'..=b'4').contains(&lower.as_bytes()[5])
    {
        return true;
    }
    false
}

fn extract_otp_candidates(combined: &str, noise: &[(usize, usize)]) -> Vec<OtpCandidate> {
    let bytes = combined.as_bytes();
    let mut cands: Vec<OtpCandidate> = Vec::new();
    let mut occupied: Vec<(usize, usize)> = Vec::new();

    // 1. Google-style G-xxxxxx / G-xxx-xxx / G-xxx xxx
    let mut i = 0usize;
    while i + 8 <= bytes.len() {
        if matches!(bytes[i], b'G' | b'g')
            && bytes[i + 1] == b'-'
            && is_ascii_word_boundary_before(combined, i)
        {
            let mut k = i + 2;
            if k < bytes.len() && bytes[k] == b' ' {
                k += 1;
            }
            let mut digits = String::new();
            let mut end = k;
            let mut valid = false;
            if k + 6 <= bytes.len() && bytes[k..k + 6].iter().all(|b| b.is_ascii_digit()) {
                digits.push_str(&combined[k..k + 6]);
                end = k + 6;
                valid = is_ascii_word_boundary_after(combined, end);
            } else if k + 7 <= bytes.len()
                && bytes[k..k + 3].iter().all(|b| b.is_ascii_digit())
                && matches!(bytes[k + 3], b'-' | b' ')
                && bytes[k + 4..k + 7].iter().all(|b| b.is_ascii_digit())
            {
                digits.push_str(&combined[k..k + 3]);
                digits.push_str(&combined[k + 4..k + 7]);
                end = k + 7;
                valid = is_ascii_word_boundary_after(combined, end);
            }
            if valid && !overlaps_any(i, end, noise) {
                cands.push(OtpCandidate {
                    start: i,
                    end,
                    code: digits,
                    kind: OtpCandKind::PrefixedGoogle,
                });
                occupied.push((i, end));
                i = end;
                continue;
            }
        }
        i += 1;
    }

    // 2. Grouped numeric codes: DDD-DDD, DDDD-DDDD, DD-DD-DD, DDD-DDDD, DDD DDD, DDDD DDDD
    i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && is_ascii_word_boundary_before(combined, i) {
            let prev_ch = combined[..i].chars().next_back();
            if matches!(prev_ch, Some('-' | '.' | '/' | ':' | '$' | '¥' | '￥' | '€' | '£' | '*')) {
                i += 1;
                continue;
            }
            let mut matched_end: Option<(usize, String)> = None;
            let seg = &bytes[i..];
            let check_group = |lens: &[usize], sep: u8| -> Option<(usize, String)> {
                let mut pos = 0usize;
                let mut code = String::new();
                for (gi, &len) in lens.iter().enumerate() {
                    if gi > 0 {
                        if pos >= seg.len() || seg[pos] != sep {
                            return None;
                        }
                        pos += 1;
                    }
                    if pos + len > seg.len() || !seg[pos..pos + len].iter().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    code.push_str(std::str::from_utf8(&seg[pos..pos + len]).ok()?);
                    pos += len;
                }
                let abs_end = i + pos;
                if !is_ascii_word_boundary_after(combined, abs_end) {
                    return None;
                }
                let next_ch = combined[abs_end..].chars().next();
                if matches!(next_ch, Some('-' | '.'))
                    && combined[abs_end + 1..].chars().next().is_some_and(|c| c.is_ascii_digit())
                {
                    return None;
                }
                if sep == b' ' {
                    // Reject 3-group space-separated numbers such as "138 1234 5678".
                    if combined[abs_end..]
                        .strip_prefix(' ')
                        .and_then(|r| r.chars().next())
                        .is_some_and(|c| c.is_ascii_digit())
                    {
                        return None;
                    }
                    if combined[..i]
                        .strip_suffix(' ')
                        .and_then(|l| l.chars().next_back())
                        .is_some_and(|c| c.is_ascii_digit())
                    {
                        return None;
                    }
                }
                Some((abs_end, code))
            };
            for &(lens, sep) in &[
                (&[4usize, 4][..], b'-'),
                (&[3, 4][..], b'-'),
                (&[3, 3][..], b'-'),
                (&[2, 2, 2][..], b'-'),
                (&[4, 4][..], b' '),
                (&[3, 3][..], b' '),
            ] {
                if let Some(m) = check_group(lens, sep) {
                    matched_end = Some(m);
                    break;
                }
            }
            if let Some((end, code)) = matched_end {
                if !overlaps_any(i, end, noise) && !overlaps_any(i, end, &occupied) {
                    cands.push(OtpCandidate {
                        start: i,
                        end,
                        code,
                        kind: OtpCandKind::GroupedNumeric,
                    });
                    occupied.push((i, end));
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }

    // 3. Standard contiguous 4–8 char ASCII alphanumeric tokens
    i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
                i += 1;
            }
            let end = i;
            if overlaps_any(start, end, noise) || overlaps_any(start, end, &occupied) {
                continue;
            }
            let token = &combined[start..end];
            let len = token.len();
            if !(4..=8).contains(&len) {
                continue;
            }
            let prev_ch = combined[..start].chars().next_back();
            let next_ch = combined[end..].chars().next();
            if matches!(
                prev_ch,
                Some('.' | '/' | '$' | '¥' | '￥' | '€' | '£' | '@' | '*' | '_')
            ) {
                continue;
            }
            if prev_ch == Some(':') {
                let before_colon = combined[..start - 1].chars().next_back();
                if before_colon.is_some_and(|c| c.is_ascii_alphanumeric() || c == '.') {
                    continue;
                }
            }
            if prev_ch == Some('-') {
                let before_dash = combined[..start - 1].chars().next_back();
                if before_dash.is_some_and(|c| !c.is_whitespace()) {
                    continue;
                }
            }
            if matches!(next_ch, Some('%' | '°' | '/' | '_')) {
                continue;
            }
            if next_ch == Some('.')
                && combined[end + 1..].chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                continue;
            }

            let digit_count = token.bytes().filter(|b| b.is_ascii_digit()).count();
            let alpha_count = token.bytes().filter(|b| b.is_ascii_alphabetic()).count();
            let kind = if digit_count == len {
                OtpCandKind::Numeric
            } else if digit_count >= 1 && alpha_count >= 1 {
                if is_disallowed_alnum_token(token) {
                    continue;
                }
                if token.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
                    OtpCandKind::AlnumUpper
                } else {
                    OtpCandKind::AlnumMixed
                }
            } else {
                continue;
            };
            cands.push(OtpCandidate {
                start,
                end,
                code: token.to_string(),
                kind,
            });
        } else {
            let ch = combined[i..].chars().next().unwrap_or('\0');
            i += ch.len_utf8().max(1);
        }
    }

    cands
}

fn contains_ascii_word(haystack: &str, needle: &str) -> bool {
    let mut off = 0usize;
    while let Some(pos) = haystack[off..].find(needle) {
        let start = off + pos;
        let end = start + needle.len();
        if is_ascii_word_boundary_before(haystack, start)
            && is_ascii_word_boundary_after(haystack, end)
        {
            return true;
        }
        off = end;
    }
    false
}

fn is_hotline_pattern(code: &str) -> bool {
    if !code.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    (code.len() == 5
        && (code.starts_with("95")
            || code.starts_with("96")
            || code.starts_with("100")
            || code.starts_with("123")))
        || ((code.len() == 7 || code.len() == 8)
            && (code.starts_with("400") || code.starts_with("800")))
}

fn has_local_negative_left(combined: &str, cand_start: usize, keywords: &[OtpKeywordSpan]) -> bool {
    // Walk backwards up to 16 chars, stopping at clause separators or a prior digit.
    let mut slice_start = cand_start;
    let mut taken = 0usize;
    for (idx, ch) in combined[..cand_start].char_indices().rev() {
        if taken >= 16
            || matches!(ch, '\n' | '·' | '。' | '！' | '？' | '，' | ',' | '；' | ';')
            || ch.is_ascii_digit()
        {
            break;
        }
        slice_start = idx;
        taken += 1;
    }
    // If an OTP keyword appears strictly inside [slice_start..cand_start], only inspect text AFTER it.
    if let Some(last_kw_end) = keywords
        .iter()
        .filter(|kw| kw.start >= slice_start && kw.end <= cand_start)
        .map(|kw| kw.end)
        .max()
    {
        slice_start = last_kw_end;
    }
    let left_raw = &combined[slice_start..cand_start];
    let left = left_raw.to_ascii_lowercase();
    if left_raw.trim_end().ends_with('#') {
        return true;
    }
    const NEG_LEFT_CJK: &[&str] = &[
        "尾号", "尾数", "末四位", "后四位", "后六位", "卡号", "账号", "账户", "订单", "单号",
        "运单", "流水", "交易号", "工单", "编号", "序号", "房间", "会议室", "座位", "车次",
        "航班", "客服", "热线", "电话", "致电", "拨打", "咨询", "投诉", "手机", "号码",
        "余额", "消费", "支出", "入账", "转入", "转出", "转账", "付款", "金额", "合计",
        "总计", "实付", "应付", "欠费", "话费", "充值", "扣款", "退款", "积分", "里程",
        "电量", "端口", "版本", "错误码", "状态码", "返回码", "邮编", "区号", "身份证",
    ];
    if NEG_LEFT_CJK.iter().any(|&neg| left_raw.contains(neg)) {
        return true;
    }
    const NEG_LEFT_EN: &[&str] = &[
        "ending in", "last 4", "card", "acct", "account", "order", "invoice", "receipt",
        "ticket", "tracking", "ref", "reference", "tel", "phone", "call", "dial", "ext",
        "port", "error", "exit", "status", "http", "zip", "postal", "amount", "total",
        "balance", "paid", "price", "cost", "room", "flight", "issue", "pr",
    ];
    NEG_LEFT_EN.iter().any(|&neg| contains_ascii_word(&left, neg))
}

fn has_local_negative_right(combined: &str, cand_end: usize) -> bool {
    let rest_raw = combined[cand_end..].strip_prefix(' ').unwrap_or(&combined[cand_end..]);
    let rest = rest_raw.to_ascii_lowercase();
    const NEG_RIGHT_CJK: &[&str] = &[
        "年", "月", "日", "时", "分钟", "分", "秒", "小时", "天", "周", "元", "块", "角", "圆",
        "万", "千", "百", "亿", "个", "条", "次", "件", "份", "人", "折", "倍", "积分", "币",
        "点", "度", "公里", "米", "千克", "克", "斤", "楼", "层", "室", "栋", "单元", "座",
        "路", "街",
    ];
    if NEG_RIGHT_CJK.iter().any(|&u| rest_raw.starts_with(u)) {
        return true;
    }
    if let Some(after_wei) = rest_raw.strip_prefix("位") {
        let after_trim = after_wei.trim_start();
        if !has_otp_keyword_inside(after_trim.chars().take(6).collect::<String>().as_str()) {
            return true;
        }
    }
    const NEG_RIGHT_EN: &[&str] = &[
        "minutes", "minute", "mins", "min", "seconds", "second", "secs", "sec", "hours", "hour",
        "hrs", "hr", "days", "day", "kb", "mb", "gb", "tb", "ms", "ghz", "mhz", "hz", "px",
        "dpi", "usd", "cny", "rmb", "eur", "gbp", "am", "pm",
    ];
    NEG_RIGHT_EN.iter().any(|&u| {
        rest.starts_with(u) && is_ascii_word_boundary_after(&rest, u.len())
    })
}

fn is_wrapped_in_brackets_or_quotes(combined: &str, start: usize, end: usize) -> bool {
    let prev = combined[..start].chars().next_back();
    let next = combined[end..].chars().next();
    matches!(
        (prev, next),
        (Some('【'), Some('】'))
            | (Some('['), Some(']'))
            | (Some('「'), Some('」'))
            | (Some('“'), Some('”'))
            | (Some('"'), Some('"'))
            | (Some('\''), Some('\''))
            | (Some('`'), Some('`'))
    )
}

fn is_standalone_segment(combined: &str, start: usize, end: usize) -> bool {
    let seg_start = combined[..start]
        .rfind(['\n', '·'])
        .map(|p| p + combined[p..].chars().next().unwrap_or('\n').len_utf8())
        .unwrap_or(0);
    let seg_end = combined[end..]
        .find(['\n', '·'])
        .map(|p| end + p)
        .unwrap_or(combined.len());
    let seg = combined[seg_start..seg_end].trim();
    let trimmed = seg.trim_matches(|c: char| {
        matches!(c, '【' | '】' | '[' | ']' | '「' | '」' | '“' | '”' | '"' | '\'' | '`')
    });
    trimmed == &combined[start..end]
}

fn score_otp_candidate(
    combined: &str,
    title_byte_end: usize,
    cand: &OtpCandidate,
    keywords: &[OtpKeywordSpan],
    explicit_len_hint: Option<usize>,
) -> Option<i32> {
    if has_local_negative_left(combined, cand.start, keywords)
        || has_local_negative_right(combined, cand.end)
    {
        return None;
    }

    let mut best_kw_score = i32::MIN;
    let mut directly_bound = false;
    let mut has_explicit_connector = false;
    for kw in keywords {
        if kw.end <= cand.start {
            let between = &combined[kw.end..cand.start];
            let dist_chars = between.chars().count() as i32;
            let has_hard_break = between.chars().any(|c| matches!(c, '。' | '！' | '？' | ';' | '；'));
            let has_intervening_digits = between.bytes().any(|b| b.is_ascii_digit());
            let between_lower = between.to_ascii_lowercase();
            let has_connector = between.contains(':')
                || between.contains('：')
                || between.contains('=')
                || between.contains('是')
                || between.contains('为')
                || contains_ascii_word(&between_lower, "is");
            let title_to_body = kw.end <= title_byte_end && cand.start > title_byte_end;
            let s = if !has_hard_break && !has_intervening_digits && dist_chars <= 14 {
                if dist_chars <= 10 || has_connector {
                    directly_bound = true;
                }
                if has_connector {
                    has_explicit_connector = true;
                }
                120 - dist_chars * 3
                    + if has_connector { 20 } else { 0 }
                    + if kw.strong { 15 } else { 0 }
            } else if title_to_body && !has_intervening_digits {
                let body_offset = combined[title_byte_end + 1..cand.start].chars().count() as i32;
                if body_offset <= 6 {
                    directly_bound = true;
                }
                (85 - body_offset.min(50)) + if kw.strong { 15 } else { 0 }
            } else if !has_hard_break && dist_chars <= 42 {
                72 - dist_chars
                    - if has_intervening_digits { 25 } else { 0 }
                    + if kw.strong { 10 } else { 0 }
            } else {
                (30 - (dist_chars / 4).min(25)).max(5)
            };
            if s > best_kw_score {
                best_kw_score = s;
            }
        } else if cand.end <= kw.start {
            let between = &combined[cand.end..kw.start];
            let dist_chars = between.chars().count() as i32;
            let has_hard_break = between.chars().any(|c| matches!(c, '。' | '！' | '？' | ';' | '；'));
            let has_intervening_digits = between.bytes().any(|b| b.is_ascii_digit());
            let between_lower = between.to_ascii_lowercase();
            let has_connector = between.contains('是')
                || between.contains('为')
                || between.contains('（')
                || between.contains('(')
                || contains_ascii_word(&between_lower, "is");
            let s = if !has_hard_break && !has_intervening_digits && dist_chars <= 22 {
                if dist_chars <= 16 {
                    directly_bound = true;
                }
                if has_connector {
                    has_explicit_connector = true;
                }
                110 - dist_chars * 3
                    + if has_connector { 15 } else { 0 }
                    + if kw.strong { 15 } else { 0 }
            } else if !has_hard_break && dist_chars <= 42 {
                64 - dist_chars
                    - if has_intervening_digits { 25 } else { 0 }
                    + if kw.strong { 10 } else { 0 }
            } else {
                (25 - (dist_chars / 4).min(20)).max(5)
            };
            if s > best_kw_score {
                best_kw_score = s;
            }
        }
    }
    if best_kw_score == i32::MIN {
        return None;
    }

    if cand.kind == OtpCandKind::AlnumMixed && !directly_bound {
        return None;
    }
    let digit_count = cand.code.bytes().filter(|b| b.is_ascii_digit()).count();
    if cand.kind == OtpCandKind::AlnumUpper && digit_count == 1 && !directly_bound {
        return None;
    }

    let mut score = best_kw_score;
    if directly_bound && is_wrapped_in_brackets_or_quotes(combined, cand.start, cand.end) {
        score += 15;
    }
    if is_standalone_segment(combined, cand.start, cand.end) {
        score += 35;
    }
    if let Some(hint) = explicit_len_hint {
        score += if cand.code.len() == hint { 45 } else { -15 };
    }

    score += match cand.kind {
        OtpCandKind::PrefixedGoogle => 90,
        OtpCandKind::GroupedNumeric => 26,
        OtpCandKind::Numeric => match cand.code.len() {
            6 => 22,
            4 => 18,
            8 => 15,
            5 => 14,
            7 => 12,
            _ => 10,
        },
        OtpCandKind::AlnumUpper => 14,
        OtpCandKind::AlnumMixed => 6,
    };

    if !(directly_bound && has_explicit_connector) {
        if is_hotline_pattern(&cand.code) {
            score -= 85;
        }
        if cand.code.len() == 4
            && cand.code.bytes().all(|b| b.is_ascii_digit())
            && (cand.code.starts_with("19") || cand.code.starts_with("20"))
        {
            score -= 40;
        }
    }
    let first_b = cand.code.as_bytes()[0];
    if cand.code.len() >= 4 && cand.code.bytes().all(|b| b == first_b) {
        score -= 20;
    }

    (score >= 55).then_some(score)
}

/// Extracts a 4–8 character verification/OTP code using keyword proximity, format normalization,
/// and clause-scoped false-positive filtering.
pub fn extract_otp_code(title: &str, body: &str) -> Option<String> {
    let norm_title = normalize_otp_text(title);
    let norm_body = normalize_otp_text(body);
    let title_byte_end = norm_title.len();
    let combined = format!("{norm_title}\n{norm_body}");

    if let Some(code) = extract_webotp_code(&combined) {
        return Some(code);
    }

    let keywords = find_otp_keyword_spans(&combined);
    if keywords.is_empty() {
        return None;
    }
    let explicit_len_hint = find_explicit_digit_hint(&combined, &keywords);
    let noise = collect_noise_spans(&combined);
    let candidates = extract_otp_candidates(&combined, &noise);

    candidates
        .iter()
        .filter_map(|cand| {
            score_otp_candidate(&combined, title_byte_end, cand, &keywords, explicit_len_hint)
                .map(|score| (score, cand.code.clone()))
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, code)| code)
}

pub fn parse_toast_payload(xml: &str) -> ParsedToast {
    let mut launch = String::new();
    let mut activation_type = String::new();
    if let Some(attrs) = find_opening_toast_tag_attrs(xml) {
        if let Some(l) = extract_xml_attr(attrs, "launch") {
            launch = l;
        }
        if let Some(at) = extract_xml_attr(attrs, "activationType") {
            activation_type = at.trim().to_ascii_lowercase();
        }
    }

    let texts = extract_toast_text_elements(xml);

    let title = texts.first().cloned().unwrap_or_default();
    let body = if texts.len() > 1 {
        texts[1..].join(" · ")
    } else {
        String::new()
    };
    let action_uri = extract_toast_primary_action_uri(xml);
    let actions = extract_toast_actions(xml);
    let mut logo_image = String::new();
    let mut logo_circle = false;
    let mut hero_image = String::new();
    let mut inline_image = String::new();
    for attrs in find_opening_tag_attrs(xml, "image") {
        let Some(src_raw) = extract_xml_attr(attrs, "src") else {
            continue;
        };
        let path = normalize_toast_image_src(&src_raw);
        if path.is_empty() {
            continue;
        }
        let placement = extract_xml_attr(attrs, "placement").unwrap_or_default();
        let hint_crop = extract_xml_attr(attrs, "hint-crop").unwrap_or_default();
        if placement.eq_ignore_ascii_case("appLogoOverride") {
            if logo_image.is_empty() {
                logo_image = path;
                logo_circle = hint_crop.eq_ignore_ascii_case("circle");
            }
        } else if placement.eq_ignore_ascii_case("hero") {
            if hero_image.is_empty() {
                hero_image = path;
            }
        } else if inline_image.is_empty() {
            inline_image = path;
        }
    }
    ParsedToast {
        title,
        body,
        launch,
        activation_type,
        action_uri,
        logo_image,
        logo_circle,
        hero_image,
        inline_image,
        actions,
    }
}

pub fn parse_toast_xml(xml: &str) -> (String, String) {
    let p = parse_toast_payload(xml);
    (p.title, p.body)
}

fn percent_decode_uri_value(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn decode_base64_str(s: &str) -> Option<String> {
    let cleaned: Vec<u8> = s
        .trim()
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if cleaned.len() < 4 {
        return None;
    }
    let mut out = Vec::with_capacity((cleaned.len() / 4 + 1) * 3);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for &b in &cleaned {
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    String::from_utf8(out).ok()
}

fn unescape_json_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some('/') => out.push('/'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('b') => out.push('\u{0008}'),
            Some('f') => out.push('\u{000C}'),
            Some('u') => {
                let mut hex = String::with_capacity(4);
                for _ in 0..4 {
                    if let Some(hc) = chars.peek().copied() {
                        if hc.is_ascii_hexdigit() {
                            hex.push(hc);
                            chars.next();
                            continue;
                        }
                    }
                    break;
                }
                if hex.len() == 4 {
                    if let Ok(code) = u32::from_str_radix(&hex, 16) {
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn extract_json_string_field(json: &str, key: &str) -> Option<String> {
    let bytes = json.as_bytes();
    let needle = format!("\"{key}\"");
    let mut search_from = 0usize;
    while let Some(pos) = json[search_from..].find(&needle) {
        let abs = search_from + pos;
        let prev_ok = abs == 0
            || matches!(bytes[abs - 1], b'{' | b',' | b' ' | b'\t' | b'\r' | b'\n');
        let mut i = abs + needle.len();
        search_from = abs + needle.len();
        if !prev_ok {
            continue;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b':' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'"' {
            continue;
        }
        i += 1;
        let val_start = i;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                let raw = &json[val_start..i];
                let unescaped = unescape_json_str(raw).trim().to_string();
                if !unescaped.is_empty() {
                    return Some(unescaped);
                }
                break;
            }
            i += 1;
        }
    }
    None
}

fn is_openable_deep_link_target(uri: &str) -> bool {
    let t = uri.trim();
    if !is_safe_protocol_uri(t) {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    t.contains("://") || lower.starts_with("mailto:") || lower.starts_with("ms-settings:")
}

pub fn extract_embedded_deep_link_uri(launch: &str, action_uri: &str) -> Option<String> {
    let trimmed_act = action_uri.trim();
    if !trimmed_act.is_empty() && is_openable_deep_link_target(trimmed_act) {
        return Some(trimmed_act.to_string());
    }

    let trimmed = launch.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Query-string / semicolon-delimited launch parameters (with optional URI ?query prefix)
    let mut query_slices = vec![trimmed];
    if let Some((_, after_q)) = trimmed.split_once('?') {
        query_slices.insert(0, after_q);
    }
    const QUERY_KEYS: &[&str] = &[
        "deeplink",
        "deep_link",
        "uri",
        "url",
        "href",
        "link",
        "target_url",
        "redirect",
        "open_url",
    ];
    for slice in query_slices {
        for key in QUERY_KEYS {
            for part in slice.split(['&', ';']) {
                let Some((k, v)) = part.split_once('=') else {
                    continue;
                };
                if k.trim().eq_ignore_ascii_case(key) {
                    let decoded = percent_decode_uri_value(v.trim());
                    let cand = decoded.trim();
                    if cand != trimmed && is_openable_deep_link_target(cand) {
                        return Some(cand.to_string());
                    }
                }
            }
        }
    }

    // 2. Raw JSON or Base64-JSON payload (e.g., {"action":"...","payload":{"url":"..."}})
    let json_text = if trimmed.starts_with('{') {
        Some(trimmed.to_string())
    } else {
        decode_base64_str(trimmed).filter(|s| s.trim_start().starts_with('{'))
    };
    if let Some(json) = json_text {
        const JSON_KEYS: &[&str] = &[
            "deeplink",
            "deepLink",
            "deep_link",
            "uri",
            "url",
            "href",
            "link",
            "targetUrl",
            "openUrl",
        ];
        for key in JSON_KEYS {
            if let Some(cand) = extract_json_string_field(&json, key) {
                if is_openable_deep_link_target(&cand) {
                    return Some(cand);
                }
            }
        }
    }

    None
}

pub fn extract_inline_http_url(title: &str, body: &str) -> Option<String> {
    for src in [body, title] {
        let lower = src.to_ascii_lowercase();
        for pat in ["https://", "http://"] {
            let mut off = 0usize;
            while let Some(pos) = lower[off..].find(pat) {
                let abs = off + pos;
                let rest = &src[abs..];
                let end = rest
                    .char_indices()
                    .find(|(_, c)| {
                        !c.is_ascii()
                            || c.is_ascii_whitespace()
                            || c.is_ascii_control()
                            || matches!(c, '<' | '>' | '"' | '\'')
                    })
                    .map(|(i, _)| i)
                    .unwrap_or(rest.len());
                let raw = &rest[..end];
                let cleaned = raw.trim_end_matches(|c: char| {
                    matches!(c, '.' | ',' | ';' | ':' | ')' | ']' | '}' | '!' | '?')
                });
                if cleaned.len() >= 11 && is_safe_protocol_uri(cleaned) {
                    return Some(cleaned.to_string());
                }
                off = abs + pat.len();
            }
        }
    }
    None
}

pub fn resolve_notification_openable_url(item: &NotificationItem) -> Option<String> {
    let launch_t = item.launch.trim();
    if !launch_t.is_empty()
        && is_safe_protocol_uri(launch_t)
        && (item.activation_type == "protocol" || launch_t.contains("://"))
    {
        return Some(launch_t.to_string());
    }
    extract_embedded_deep_link_uri(&item.launch, &item.action_uri)
        .or_else(|| extract_inline_http_url(&item.title, &item.body))
}

fn unescape_xml(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => entity.strip_prefix('#').and_then(|num| {
                    if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                        (!hex.is_empty())
                            .then(|| u32::from_str_radix(hex, 16).ok().and_then(char::from_u32))
                            .flatten()
                    } else if !num.is_empty() {
                        num.parse::<u32>().ok().and_then(char::from_u32)
                    } else {
                        None
                    }
                }),
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn is_safe_protocol_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    let Some(colon) = trimmed.find(':') else {
        return false;
    };
    if colon < 2 {
        return false;
    }
    let scheme = &trimmed[..colon];
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic()
        || !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return false;
    }
    let lower_scheme = scheme.to_ascii_lowercase();
    !matches!(lower_scheme.as_str(), "file" | "javascript" | "vbscript")
}

pub fn parse_guid_str(s: &str) -> Option<windows::core::GUID> {
    let cleaned = s.trim().trim_start_matches('{').trim_end_matches('}');
    let hex: String = cleaned.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let d1 = u32::from_str_radix(&hex[0..8], 16).ok()?;
    let d2 = u16::from_str_radix(&hex[8..12], 16).ok()?;
    let d3 = u16::from_str_radix(&hex[12..16], 16).ok()?;
    let mut d4 = [0u8; 8];
    for (idx, slot) in d4.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[16 + idx * 2..18 + idx * 2], 16).ok()?;
    }
    Some(windows::core::GUID::from_values(d1, d2, d3, d4))
}

fn read_reg_sz_for_aumid(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value_name: &str,
) -> Option<String> {
    use windows::Win32::System::Registry::{RegOpenKeyExW, RegQueryValueExW, KEY_READ, REG_SZ};
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut buf = [0u16; 520];
        let mut sz = (buf.len() * 2) as u32;
        let mut ty = REG_SZ;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && sz >= 2 {
            let n = (sz as usize / 2).min(buf.len());
            let s = String::from_utf16_lossy(&buf[..n])
                .trim_end_matches('\0')
                .trim()
                .to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

fn lookup_aumid_reg_value(raw_app_id: &str, value_name: &str) -> Option<String> {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let trimmed = raw_app_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let slash_fwd = trimmed.replace('\\', "/");
    let slash_back = trimmed.replace('/', "\\");
    let mut variants = Vec::with_capacity(3);
    variants.push(trimmed.to_string());
    if !variants.contains(&slash_fwd) {
        variants.push(slash_fwd);
    }
    if !variants.contains(&slash_back) {
        variants.push(slash_back);
    }
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for cand in &variants {
            let sub = format!("Software\\Classes\\AppUserModelId\\{cand}");
            if let Some(v) = read_reg_sz_for_aumid(root, &sub, value_name) {
                return Some(v);
            }
        }
    }
    None
}

#[repr(C)]
struct INotificationActivationCallbackVtbl {
    query_interface: unsafe extern "system" fn(
        *mut c_void,
        *const windows::core::GUID,
        *mut *mut c_void,
    ) -> windows::core::HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    activate: unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        PCWSTR,
        *const c_void,
        u32,
    ) -> windows::core::HRESULT,
}

#[repr(C)]
struct INotificationActivationCallbackRaw {
    vtbl: *const INotificationActivationCallbackVtbl,
}

const IID_INOTIFICATION_ACTIVATION_CALLBACK: windows::core::GUID =
    windows::core::GUID::from_u128(0x53e31837_6600_4a81_9395_75cffe746f94);

#[derive(Debug, Clone, Default)]
struct LnkToastProps {
    aumid: String,
    clsid: Option<windows::core::GUID>,
}

pub fn extract_manifest_toast_activator_clsid(manifest_xml: &str) -> Option<String> {
    let lower = manifest_xml.to_ascii_lowercase();
    let key = "toastactivatorclsid";
    let mut offset = 0usize;
    while let Some(pos) = lower[offset..].find(key) {
        let abs = offset + pos + key.len();
        let rest = &manifest_xml[abs..];
        let trimmed = rest.trim_start();
        if let Some(after_eq) = trimmed.strip_prefix('=') {
            let val_part = after_eq.trim_start();
            if let Some(quote) = val_part.as_bytes().first().copied().filter(|&b| b == b'"' || b == b'\'') {
                let inner = &val_part[1..];
                if let Some(end) = inner.find(quote as char) {
                    let cand = inner[..end].trim();
                    if parse_guid_str(cand).is_some() {
                        return Some(cand.to_string());
                    }
                }
            }
        }
        offset = abs;
    }
    None
}

unsafe fn read_lnk_toast_props(lnk_path: &std::path::Path) -> Option<LnkToastProps> {
    use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    let path_w = to_wide(&lnk_path.to_string_lossy());
    persist.Load(PCWSTR(path_w.as_ptr()), STGM_READ).ok()?;
    let store: IPropertyStore = link.cast().ok()?;
    let fmtid_app = windows::core::GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3);

    let read_prop_str = |pid: u32| -> Option<String> {
        let pk = PROPERTYKEY { fmtid: fmtid_app, pid };
        let mut pv = store.GetValue(&pk).ok()?;
        let s = PropVariantToStringAlloc(&pv)
            .ok()
            .map(|pw| {
                let txt = pw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pw.0 as *const _));
                txt
            })
            .unwrap_or_default();
        let _ = PropVariantClear(&mut pv);
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    };

    let aumid = read_prop_str(5).unwrap_or_default();
    let clsid = read_prop_str(26).and_then(|s| parse_guid_str(&s));
    if aumid.is_empty() && clsid.is_none() {
        None
    } else {
        Some(LnkToastProps { aumid, clsid })
    }
}

fn collect_start_menu_lnks(index: &crate::services::indexer::IndexStore) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for app in index.apps.iter() {
        if app
            .path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            let k = app.path.to_string_lossy().to_ascii_lowercase();
            if seen.insert(k) {
                paths.push(app.path.clone());
            }
        }
    }
    if paths.is_empty() {
        fn walk_lnks(dir: &std::path::Path, out: &mut Vec<PathBuf>, seen: &mut HashSet<String>, depth: u8) {
            if depth > 4 {
                return;
            }
            let Ok(rd) = fs::read_dir(dir) else {
                return;
            };
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    walk_lnks(&p, out, seen, depth + 1);
                } else if p
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                {
                    let k = p.to_string_lossy().to_ascii_lowercase();
                    if seen.insert(k) {
                        out.push(p);
                    }
                }
            }
        }
        for root in [
            std::env::var_os("APPDATA")
                .map(|b| PathBuf::from(b).join(r"Microsoft\Windows\Start Menu\Programs")),
            std::env::var_os("PROGRAMDATA")
                .map(|b| PathBuf::from(b).join(r"Microsoft\Windows\Start Menu\Programs")),
        ]
        .into_iter()
        .flatten()
        {
            walk_lnks(&root, &mut paths, &mut seen, 0);
        }
    }
    paths
}

fn lookup_msix_manifest_toast_clsid(raw_app_id: &str) -> Option<windows::core::GUID> {
    use windows::Win32::System::Registry::{RegEnumKeyExW, RegOpenKeyExW, KEY_READ};
    let (family, _) = raw_app_id.split_once('!')?;
    let (pkg_name, publisher_id) = family.rsplit_once('_')?;
    let prefix = format!("{pkg_name}_").to_ascii_lowercase();
    let suffix = format!("__{publisher_id}").to_ascii_lowercase();
    let repo_sub =
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let repo_w = to_wide(repo_sub);
    let mut matched_root = None;
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(repo_w.as_ptr()), 0, KEY_READ, &mut hkey).is_ok() {
            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 260];
                let mut name_len = name_buf.len() as u32;
                let res = RegEnumKeyExW(
                    hkey,
                    idx,
                    windows::core::PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    windows::core::PWSTR::null(),
                    None,
                    None,
                );
                if res.is_err() {
                    break;
                }
                idx += 1;
                let sub = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let sub_l = sub.to_ascii_lowercase();
                if sub_l.starts_with(&prefix) && sub_l.ends_with(&suffix) {
                    let full_sub = format!("{repo_sub}\\{sub}");
                    if let Some(folder) = read_reg_sz_for_aumid(HKEY_CURRENT_USER, &full_sub, "PackageRootFolder") {
                        matched_root = Some(folder);
                        break;
                    }
                }
            }
            let _ = RegCloseKey(hkey);
        }
    }
    let root = matched_root?;
    let manifest = fs::read_to_string(PathBuf::from(root).join("AppxManifest.xml")).ok()?;
    let guid_str = extract_manifest_toast_activator_clsid(&manifest)?;
    parse_guid_str(&guid_str)
}

fn lookup_toast_activator_clsid(
    raw_app_id: &str,
    index: &crate::services::indexer::IndexStore,
) -> Option<windows::core::GUID> {
    static CLSID_CACHE: OnceLock<Mutex<HashMap<String, Option<windows::core::GUID>>>> =
        OnceLock::new();
    let key = raw_app_id.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    let cache = CLSID_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(g) = cache.lock() {
        if let Some(hit) = g.get(&key) {
            if hit.is_some() {
                return *hit;
            }
        }
    }

    let found = lookup_aumid_reg_value(raw_app_id, "CustomActivator")
        .and_then(|s| parse_guid_str(&s))
        .or_else(|| {
            if raw_app_id.contains('!') {
                lookup_msix_manifest_toast_clsid(raw_app_id)
            } else {
                None
            }
        })
        .or_else(|| {
            let trimmed = raw_app_id.trim();
            for lnk in collect_start_menu_lnks(index) {
                if let Some(props) = unsafe { read_lnk_toast_props(&lnk) } {
                    if props.clsid.is_some() && props.aumid.eq_ignore_ascii_case(trimmed) {
                        return props.clsid;
                    }
                }
            }
            None
        });

    if let Ok(mut g) = cache.lock() {
        if g.len() >= 128 {
            g.clear();
        }
        g.insert(key, found);
    }
    found
}

fn format_guid_braced(g: &windows::core::GUID) -> String {
    format!(
        "{{{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}}}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7],
    )
}

unsafe fn invoke_custom_toast_activator_direct(
    clsid: windows::core::GUID,
    aumid: &str,
    invoked_args: &str,
) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
    extern "system" {
        fn CoCreateInstance(
            rclsid: *const windows::core::GUID,
            punkouter: *mut c_void,
            dwclscontext: u32,
            riid: *const windows::core::GUID,
            ppv: *mut *mut c_void,
        ) -> windows::core::HRESULT;
    }
    const CLSCTX_LOCAL_SERVER_U32: u32 = 0x4;
    const CLSCTX_INPROC_OR_LOCAL: u32 = 0x5;
    const CLSCTX_ALLOW_LOWER_TRUST_REGISTRATION: u32 = 0x0400_0000;
    let contexts: &[u32] = if crate::native::is_current_process_elevated() {
        &[
            CLSCTX_LOCAL_SERVER_U32 | CLSCTX_ALLOW_LOWER_TRUST_REGISTRATION,
            CLSCTX_INPROC_OR_LOCAL | CLSCTX_ALLOW_LOWER_TRUST_REGISTRATION,
            CLSCTX_INPROC_OR_LOCAL,
        ]
    } else {
        &[CLSCTX_LOCAL_SERVER_U32, CLSCTX_INPROC_OR_LOCAL]
    };
    let mut raw: *mut c_void = std::ptr::null_mut();
    for &ctx in contexts {
        let mut cand: *mut c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &clsid,
            std::ptr::null_mut(),
            ctx,
            &IID_INOTIFICATION_ACTIVATION_CALLBACK,
            &mut cand,
        );
        if hr.is_ok() && !cand.is_null() {
            raw = cand;
            break;
        }
    }
    if !raw.is_null() {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let iface = &*(raw as *const INotificationActivationCallbackRaw);
        let aumid_w = to_wide(aumid);
        let args_w = to_wide(invoked_args);
        let empty_w = [0u16; 1];
        let invoked_ptr = if invoked_args.is_empty() {
            PCWSTR(empty_w.as_ptr())
        } else {
            PCWSTR(args_w.as_ptr())
        };
        let act_hr = ((*iface.vtbl).activate)(
            raw,
            PCWSTR(aumid_w.as_ptr()),
            invoked_ptr,
            std::ptr::null(),
            0,
        );
        let _ = ((*iface.vtbl).release)(raw);
        return act_hr.is_ok();
    }
    false
}

fn encode_hex_utf8(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex_utf8(hex: &str) -> Option<String> {
    if hex.len() % 2 != 0 {
        return None;
    }
    let mut bytes = Vec::with_capacity(hex.len() / 2);
    let raw = hex.as_bytes();
    for pair in raw.chunks_exact(2) {
        let hi = (pair[0] as char).to_digit(16)? as u8;
        let lo = (pair[1] as char).to_digit(16)? as u8;
        bytes.push((hi << 4) | lo);
    }
    String::from_utf8(bytes).ok()
}

fn toast_status_dir() -> PathBuf {
    std::env::temp_dir().join("Batten")
}

fn is_safe_toast_status_path(path: &Path) -> bool {
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return false;
    }
    let expected_dir = toast_status_dir();
    if path.parent() != Some(expected_dir.as_path()) {
        return false;
    }
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.starts_with("toast_act_") && name.ends_with(".res"))
}

fn parse_toast_activator_cli_args(
    args: &[String],
) -> Option<(windows::core::GUID, String, String, PathBuf)> {
    if args.len() < 6 || args[1] != "--activate-toast-com" {
        return None;
    }
    let clsid_str = decode_hex_utf8(&args[2])?;
    let clsid = parse_guid_str(&clsid_str)?;
    let aumid = decode_hex_utf8(&args[3])?;
    let invoked_args = decode_hex_utf8(&args[4])?;
    let status_str = decode_hex_utf8(&args[5])?;
    let status_path = PathBuf::from(status_str);
    if !is_safe_toast_status_path(&status_path) {
        return None;
    }
    Some((clsid, aumid, invoked_args, status_path))
}

fn invoke_custom_toast_activator_via_medium_helper(
    clsid: windows::core::GUID,
    aumid: &str,
    invoked_args: &str,
) -> Option<bool> {
    static TOAST_HELPER_SEQ: AtomicU64 = AtomicU64::new(1);
    let exe = std::env::current_exe().ok()?;
    let dir = toast_status_dir();
    let _ = fs::create_dir_all(&dir);
    let seq = TOAST_HELPER_SEQ.fetch_add(1, Ordering::Relaxed);
    let status_path = dir.join(format!("toast_act_{}_{}.res", std::process::id(), seq));
    if !is_safe_toast_status_path(&status_path) {
        return None;
    }
    let _ = fs::remove_file(&status_path);

    let cli_args = format!(
        "--activate-toast-com {} {} {} {}",
        encode_hex_utf8(&format_guid_braced(&clsid)),
        encode_hex_utf8(aumid),
        encode_hex_utf8(invoked_args),
        encode_hex_utf8(&status_path.to_string_lossy())
    );
    let exe_str = exe.to_string_lossy().to_string();
    if !crate::native::shell_exec_via_explorer_hidden(
        &exe_str,
        Some(&cli_args),
        None,
        Some("open"),
    ) {
        let _ = fs::remove_file(&status_path);
        return None;
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1400);
    while std::time::Instant::now() < deadline {
        if let Ok(raw) = fs::read_to_string(&status_path) {
            let trimmed = raw.trim();
            if trimmed == "1" || trimmed == "0" {
                let _ = fs::remove_file(&status_path);
                return Some(trimmed == "1");
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = fs::remove_file(&status_path);
    None
}

pub fn maybe_run_toast_activator_cli(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some("--activate-toast-com") {
        return None;
    }
    let _ = std::thread::Builder::new()
        .name("batten-toast-wd".into())
        .spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(4));
            std::process::exit(2);
        });

    let Some((clsid, aumid, invoked_args, status_path)) = parse_toast_activator_cli_args(args) else {
        return Some(1);
    };

    let ok = unsafe {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = invoke_custom_toast_activator_direct(clsid, &aumid, &invoked_args);
        if hr.is_ok() {
            CoUninitialize();
        }
        res
    };

    if let Some(parent) = status_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body = if ok { b"1" } else { b"0" };
    let tmp = status_path.with_extension("res.tmp");
    if fs::write(&tmp, body).is_ok() {
        if fs::rename(&tmp, &status_path).is_err() {
            let _ = fs::remove_file(&status_path);
            if fs::rename(&tmp, &status_path).is_err() {
                let _ = fs::write(&status_path, body);
                let _ = fs::remove_file(&tmp);
            }
        }
    } else {
        let _ = fs::write(&status_path, body);
    }
    Some(if ok { 0 } else { 1 })
}

unsafe fn invoke_custom_toast_activator(
    clsid: windows::core::GUID,
    aumid: &str,
    invoked_args: &str,
) -> bool {
    if crate::native::is_current_process_elevated() {
        if invoke_custom_toast_activator_via_medium_helper(clsid, aumid, invoked_args) == Some(true)
        {
            return true;
        }
        if invoke_custom_toast_activator_direct(clsid, aumid, invoked_args) {
            return true;
        }
    } else if invoke_custom_toast_activator_direct(clsid, aumid, invoked_args) {
        return true;
    }

    // Fallback: explicit toast-aware LocalServer32 registered under HKCU\Software\Classes\CLSID
    let guid_s = format_guid_braced(&clsid);
    let sub = format!("Software\\Classes\\CLSID\\{guid_s}\\LocalServer32");
    if let Some(cmd_line) = read_reg_sz_for_aumid(HKEY_CURRENT_USER, &sub, "") {
        let lower = cmd_line.to_ascii_lowercase();
        let is_toast_cli = lower.contains("-toastactivated")
            || lower.contains("appnotificationactivated")
            || lower.contains("%1");
        if is_toast_cli {
            if let Some((exe, args_opt)) = crate::native::parse_registry_command_line(&cmd_line) {
                let args_built = args_opt.and_then(|a| substitute_toast_launch_args(&a, invoked_args));
                let args_final = if is_toast_cli && invoked_args.is_empty() {
                    args_built
                } else if args_built.is_some() {
                    args_built
                } else {
                    None
                };
                if !invoked_args.is_empty() && args_final.is_none() {
                    return false;
                }
                let dir = std::path::Path::new(&exe)
                    .parent()
                    .filter(|p| p.is_dir())
                    .map(|p| p.to_string_lossy().to_string());
                if crate::native::shell_exec_via_explorer(
                    &exe,
                    args_final.as_deref(),
                    dir.as_deref(),
                    None,
                ) {
                    return true;
                }
            }
        }
    }
    false
}

unsafe fn activate_packaged_aumid(raw_app_id: &str, launch: &str) -> bool {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_LOCAL_SERVER};
    use windows::Win32::UI::Shell::{
        ApplicationActivationManager, IApplicationActivationManager, AO_NONE,
    };
    let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(
        &ApplicationActivationManager,
        None,
        CLSCTX_LOCAL_SERVER,
    ) else {
        return false;
    };
    let aumid_w = to_wide(raw_app_id);
    let launch_w = to_wide(launch);
    let args = if launch.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR(launch_w.as_ptr())
    };
    mgr.ActivateApplication(PCWSTR(aumid_w.as_ptr()), args, AO_NONE)
        .is_ok()
}

pub(crate) fn allow_foreground_for_notification_app(
    item: &NotificationItem,
    tray_icons: &[crate::taskbar::tray::TrayIconEntry],
) {
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let explorer_pid = crate::native::explorer_shell_pid();
        if explorer_pid != 0 {
            let _ = AllowSetForegroundWindow(explorer_pid);
        }
        let tokens = crate::taskbar::collect_app_match_tokens(&item.raw_app_id, &item.app_name);
        let app_l = item.app_name.to_ascii_lowercase();
        let raw_l = item.raw_app_id.to_ascii_lowercase();
        let mut allowed_pids: HashSet<u32> = HashSet::new();
        for ic in tray_icons {
            if ic.owner_hwnd == 0 {
                continue;
            }
            let exe_stem = ic.exe_name.strip_suffix(".exe").unwrap_or(&ic.exe_name).to_ascii_lowercase();
            let tip_l = ic.tooltip.to_ascii_lowercase();
            if (!exe_stem.is_empty()
                && (raw_l.contains(&exe_stem)
                    || app_l.contains(&exe_stem)
                    || tokens.iter().any(|t| exe_stem == *t)))
                || (!app_l.is_empty() && tip_l.contains(&app_l))
            {
                let mut pid = 0u32;
                GetWindowThreadProcessId(
                    HWND(ic.owner_hwnd as *mut _),
                    Some(&mut pid),
                );
                if pid != 0 && allowed_pids.insert(pid) {
                    let _ = AllowSetForegroundWindow(pid);
                }
            }
        }
        for w in crate::taskbar::enumerate_live_windows(&HashSet::new()) {
            let stem = std::path::Path::new(&w.exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches_activation_target_exe(&stem, &tokens, true) && w.pid != 0 && allowed_pids.insert(w.pid) {
                let _ = AllowSetForegroundWindow(w.pid);
            }
        }
    }
}

pub(crate) fn build_custom_toast_invoked_args(launch: &str) -> Option<String> {
    let trimmed_launch = launch.trim();
    if !trimmed_launch.is_empty() && !trimmed_launch.chars().any(|c| c.is_control()) {
        Some(trimmed_launch.to_string())
    } else {
        None
    }
}

fn escape_windows_argv_inner(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 4);
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                if backslashes > 0 {
                    out.extend(std::iter::repeat_n('\\', backslashes));
                    backslashes = 0;
                }
                out.push(ch);
            }
        }
    }
    if backslashes > 0 {
        out.extend(std::iter::repeat_n('\\', backslashes * 2));
    }
    out
}

pub(crate) fn sanitize_toast_launch_arg(arg: &str) -> Option<String> {
    if arg.chars().any(|c| (c as u32) < 0x20 || c == '\x7f') {
        return None;
    }
    Some(escape_windows_argv_inner(arg))
}

pub(crate) fn substitute_toast_launch_args(template: &str, invoked_args: &str) -> Option<String> {
    if invoked_args.is_empty() {
        return Some(template.to_string());
    }
    let escaped = sanitize_toast_launch_arg(invoked_args)?;
    if template.contains("\"%1\"") {
        return Some(template.replace("\"%1\"", &format!("\"{escaped}\"")));
    }
    if template.contains("%1") {
        return Some(template.replace("%1", &format!("\"{escaped}\"")));
    }
    if template.ends_with(':') {
        let needs_quote = invoked_args.chars().any(|c| c.is_whitespace() || c == '"');
        if needs_quote {
            return Some(format!("{template}\"{escaped}\""));
        }
        return Some(format!("{template}{escaped}"));
    }
    Some(template.to_string())
}

pub(crate) fn is_dead_electron_toast_stub_values(
    display_name: Option<&str>,
    local_server_cmd: Option<&str>,
) -> bool {
    let is_electron_name = display_name
        .is_some_and(|s| s.to_ascii_lowercase().contains("electron notification activator"));
    if !is_electron_name {
        return false;
    }
    let has_toast_cli_flag = local_server_cmd.is_some_and(|cmd| {
        let lower = cmd.to_ascii_lowercase();
        lower.contains("-toastactivated")
            || lower.contains("appnotificationactivated")
            || lower.contains("--toast")
            || lower.contains("/toast")
            || lower.contains("%1")
    });
    !has_toast_cli_flag
}

fn is_dead_electron_toast_stub(clsid: windows::core::GUID) -> bool {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let guid_s = format_guid_braced(&clsid);
    let base_sub = format!("Software\\Classes\\CLSID\\{guid_s}");
    let ls_sub = format!("{base_sub}\\LocalServer32");
    let display = read_reg_sz_for_aumid(HKEY_CURRENT_USER, &base_sub, "")
        .or_else(|| read_reg_sz_for_aumid(HKEY_LOCAL_MACHINE, &base_sub, ""));
    let local_cmd = read_reg_sz_for_aumid(HKEY_CURRENT_USER, &ls_sub, "")
        .or_else(|| read_reg_sz_for_aumid(HKEY_LOCAL_MACHINE, &ls_sub, ""));
    is_dead_electron_toast_stub_values(display.as_deref(), local_cmd.as_deref())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CodexThreadCandidate {
    pub id: String,
    pub name: String,
    pub title: String,
    pub cwd: String,
    pub created_at: i64,
    pub updated_at: i64,
}

pub(crate) fn filetime_to_unix_secs(filetime: i64) -> Option<i64> {
    if filetime <= 0 {
        return None;
    }
    let unix = (filetime / 10_000_000) - 11_644_473_600;
    (unix > 0).then_some(unix)
}

fn is_generic_codex_notif_title(title_lower: &str) -> bool {
    matches!(
        title_lower.trim(),
        "" | "codex" | "command approval" | "approval required" | "turn complete" | "task finished" | "notification"
    )
}

fn collect_significant_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_tok = |t: &str| {
        let tl = t.trim().to_ascii_lowercase();
        if tl.is_empty()
            || matches!(
                tl.as_str(),
                "command"
                    | "approval"
                    | "codex"
                    | "允许"
                    | "是否"
                    | "继续"
                    | "使用"
                    | "本机"
                    | "当前"
                    | "完成"
                    | "任务"
                    | "agent"
                    | "finished"
            )
        {
            return;
        }
        if !out.contains(&tl) {
            out.push(tl);
        }
    };
    let mut ascii_buf = String::new();
    let mut cjk_buf = String::new();
    let flush_ascii = |buf: &mut String, push: &mut dyn FnMut(&str)| {
        if buf.len() >= 3 {
            push(buf);
        }
        buf.clear();
    };
    let flush_cjk = |buf: &mut String, push: &mut dyn FnMut(&str)| {
        let chars: Vec<char> = buf.chars().collect();
        if chars.len() >= 2 {
            if chars.len() <= 6 {
                push(buf);
            } else {
                for w in chars.windows(2).take(10) {
                    let s: String = w.iter().collect();
                    push(&s);
                }
            }
        }
        buf.clear();
    };
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            if !cjk_buf.is_empty() {
                flush_cjk(&mut cjk_buf, &mut push_tok);
            }
            ascii_buf.push(ch.to_ascii_lowercase());
        } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
            if !ascii_buf.is_empty() {
                flush_ascii(&mut ascii_buf, &mut push_tok);
            }
            cjk_buf.push(ch);
        } else {
            if !ascii_buf.is_empty() {
                flush_ascii(&mut ascii_buf, &mut push_tok);
            }
            if !cjk_buf.is_empty() {
                flush_cjk(&mut cjk_buf, &mut push_tok);
            }
        }
    }
    if !ascii_buf.is_empty() {
        flush_ascii(&mut ascii_buf, &mut push_tok);
    }
    if !cjk_buf.is_empty() {
        flush_cjk(&mut cjk_buf, &mut push_tok);
    }
    out
}

pub(crate) fn pick_best_codex_thread_id(
    candidates: &[CodexThreadCandidate],
    notif_title: &str,
    notif_body: &str,
    arrival_unix: Option<i64>,
) -> Option<String> {
    let nt_l = notif_title.trim().to_ascii_lowercase();
    let generic_title = is_generic_codex_notif_title(&nt_l);
    let combined_notif = format!("{notif_title} {notif_body}");
    let notif_kws = collect_significant_tokens(&combined_notif);

    let mut best: Option<(i32, &str)> = None;
    for cand in candidates {
        let id = cand.id.trim();
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            continue;
        }
        let name_l = cand.name.trim().to_ascii_lowercase();
        let title_l = cand.title.trim().to_ascii_lowercase();
        let cwd_base = Path::new(cand.cwd.trim_start_matches(r"\\?\"))
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let mut score = 0i32;
        if !generic_title {
            if (!name_l.is_empty() && name_l == nt_l) || (!title_l.is_empty() && title_l == nt_l) {
                score += 1000;
            } else if nt_l.chars().count() >= 3
                && ((!name_l.is_empty() && (name_l.contains(&nt_l) || nt_l.contains(&name_l)))
                    || (!title_l.is_empty() && (title_l.contains(&nt_l) || nt_l.contains(&title_l))))
            {
                score += 600;
            }
        }

        let cand_text = format!("{name_l} {title_l} {cwd_base}");
        let mut kw_hits = 0i32;
        for kw in &notif_kws {
            if cand_text.contains(kw.as_str()) {
                kw_hits += 1;
                if kw_hits >= 5 {
                    break;
                }
            }
        }
        score += kw_hits * 80;

        if let Some(arr) = arrival_unix {
            if cand.created_at > 0 && cand.updated_at >= cand.created_at {
                if arr >= cand.created_at - 120 && arr <= cand.updated_at + 300 {
                    score += 220;
                }
                let diff = (cand.updated_at - arr).abs();
                if diff <= 300 {
                    score += 180;
                } else if diff <= 3600 {
                    score += 100;
                } else if diff <= 21600 {
                    score += 40;
                }
            }
        }

        if score >= 180 && best.is_none_or(|(bscore, _)| score > bscore) {
            best = Some((score, id));
        }
    }
    best.map(|(_, id)| id.to_string())
}

fn find_latest_codex_state_db(codex_dir: &Path) -> Option<PathBuf> {
    let rd = fs::read_dir(codex_dir).ok()?;
    let mut best: Option<(u32, PathBuf)> = None;
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Some(mid) = fname
            .strip_prefix("state_")
            .and_then(|s| s.strip_suffix(".sqlite"))
        {
            if let Ok(ver) = mid.parse::<u32>() {
                if best.as_ref().is_none_or(|(bver, _)| ver > *bver) {
                    best = Some((ver, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn resolve_codex_thread_deep_link(item: &NotificationItem) -> Option<String> {
    let raw_l = item.raw_app_id.to_ascii_lowercase();
    if !raw_l.contains("openai.codex") && !item.app_name.eq_ignore_ascii_case("codex") {
        return None;
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    let codex_dir = home.join(".codex");
    if !codex_dir.is_dir() {
        return None;
    }

    let mut candidates: Vec<CodexThreadCandidate> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    if let (Some(src_db), Some(sql)) = (find_latest_codex_state_db(&codex_dir), winsqlite()) {
        if let Some(snapshot) = SqliteSnapshot::open(&src_db, sql) {
            unsafe {
                const THREAD_Q: &CStr = c"SELECT COALESCE(id, ''), COALESCE(name, ''), COALESCE(title, ''), COALESCE(cwd, ''), COALESCE(created_at, 0), COALESCE(updated_at, 0) FROM threads WHERE COALESCE(archived, 0) = 0 AND COALESCE(source, '') NOT LIKE '%subagent%' ORDER BY updated_at DESC LIMIT 80";
                let mut stmt: *mut c_void = std::ptr::null_mut();
                if (sql.prepare_v2)(snapshot.db, THREAD_Q.as_ptr(), -1, &mut stmt, std::ptr::null_mut())
                    == SQLITE_OK
                    && !stmt.is_null()
                {
                    let col_str = |stmt: *mut c_void, col: c_int| -> String {
                        let p = (sql.col_text)(stmt, col);
                        if p.is_null() {
                            String::new()
                        } else {
                            CStr::from_ptr(p as *const c_char)
                                .to_string_lossy()
                                .to_string()
                        }
                    };
                    while (sql.step)(stmt) == SQLITE_ROW {
                        let id = col_str(stmt, 0);
                        if id.is_empty() || !seen_ids.insert(id.clone()) {
                            continue;
                        }
                        candidates.push(CodexThreadCandidate {
                            id,
                            name: col_str(stmt, 1),
                            title: col_str(stmt, 2),
                            cwd: col_str(stmt, 3),
                            created_at: (sql.col_int64)(stmt, 4),
                            updated_at: (sql.col_int64)(stmt, 5),
                        });
                    }
                    (sql.finalize)(stmt);
                }
            }
        }
    }

    let si_path = codex_dir.join("session_index.jsonl");
    if let Ok(text) = fs::read_to_string(si_path) {
        let lines: Vec<&str> = text.lines().collect();
        let start = lines.len().saturating_sub(120);
        for line in lines[start..].iter().rev() {
            let Some(id) = extract_json_string_field(line, "id") else {
                continue;
            };
            if !seen_ids.insert(id.clone()) {
                continue;
            }
            let thread_name = extract_json_string_field(line, "thread_name").unwrap_or_default();
            candidates.push(CodexThreadCandidate {
                id,
                name: thread_name,
                title: String::new(),
                cwd: String::new(),
                created_at: 0,
                updated_at: 0,
            });
        }
    }

    let arrival_unix = filetime_to_unix_secs(item.arrival_time);
    let best_id = pick_best_codex_thread_id(&candidates, &item.title, &item.body, arrival_unix)?;
    let uri = format!("codex://threads/{best_id}");
    is_safe_protocol_uri(&uri).then_some(uri)
}

fn strip_ag_notif_prefix(s: &str) -> &str {
    let trimmed = s.trim();
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["agent finished:", "agent needs input:", "agent waiting:"] {
        if lower.starts_with(prefix) && trimmed.is_char_boundary(prefix.len()) {
            return trimmed[prefix.len()..].trim();
        }
    }
    trimmed
}

fn extract_workspace_basenames(workspace_uris: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = workspace_uris;
    while let Some(pos) = rest.find('"') {
        let after = &rest[pos + 1..];
        let Some(end) = after.find('"') else {
            break;
        };
        let uri = &after[..end];
        rest = &after[end + 1..];
        if uri.starts_with("file://") || uri.contains('/') || uri.contains('\\') {
            let decoded = percent_decode_uri_value(uri);
            let seg = decoded
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("")
                .trim();
            if !seg.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(seg)) {
                out.push(seg.to_string());
            }
        }
    }
    out
}

fn resolve_antigravity_window_hints(item: &NotificationItem) -> Vec<String> {
    let raw_l = item.raw_app_id.to_ascii_lowercase();
    if !raw_l.contains("antigravity") && !item.app_name.eq_ignore_ascii_case("antigravity") {
        return Vec::new();
    }
    let mut hints: Vec<String> = Vec::new();
    let mut conv_titles: Vec<String> = Vec::new();
    for src in [&item.body, &item.title] {
        let cleaned = strip_ag_notif_prefix(src);
        if !cleaned.is_empty() && !cleaned.eq_ignore_ascii_case(&item.app_name) {
            if !conv_titles.iter().any(|t| t.eq_ignore_ascii_case(cleaned)) {
                conv_titles.push(cleaned.to_string());
            }
            if !hints.iter().any(|h| h.eq_ignore_ascii_case(cleaned)) {
                hints.push(cleaned.to_string());
            }
        }
    }
    if conv_titles.is_empty() {
        return hints;
    }

    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return hints;
    };
    let db_src = home
        .join(".gemini")
        .join("antigravity")
        .join("conversation_summaries.db");
    let Some(sql) = winsqlite() else {
        return hints;
    };
    if !db_src.is_file() {
        return hints;
    }
    let Some(snapshot) = SqliteSnapshot::open(&db_src, sql) else {
        return hints;
    };

    unsafe {
        const AG_Q: &CStr = c"SELECT COALESCE(title, ''), COALESCE(workspace_uris, '') FROM conversation_summaries WHERE title != '' ORDER BY last_modified_time DESC LIMIT 80";
        let mut stmt: *mut c_void = std::ptr::null_mut();
        if (sql.prepare_v2)(snapshot.db, AG_Q.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) == SQLITE_OK
            && !stmt.is_null()
        {
            let col_str = |stmt: *mut c_void, col: c_int| -> String {
                let p = (sql.col_text)(stmt, col);
                if p.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(p as *const c_char)
                        .to_string_lossy()
                        .to_string()
                }
            };
            while (sql.step)(stmt) == SQLITE_ROW {
                let title = col_str(stmt, 0);
                let title_l = title.trim().to_ascii_lowercase();
                let matched = conv_titles.iter().any(|ct| {
                    let ctl = ct.to_ascii_lowercase();
                    title_l == ctl
                        || (ctl.chars().count() >= 4
                            && (title_l.contains(&ctl) || ctl.contains(&title_l)))
                });
                if matched {
                    let ws_uris = col_str(stmt, 1);
                    for base in extract_workspace_basenames(&ws_uris) {
                        if !hints.iter().any(|h| h.eq_ignore_ascii_case(&base)) {
                            hints.push(base);
                        }
                    }
                    break;
                }
            }
            (sql.finalize)(stmt);
        }
    }
    hints
}

pub(crate) fn matches_activation_target_exe(
    exe_stem_lower: &str,
    tokens: &[String],
    allow_browser: bool,
) -> bool {
    if exe_stem_lower.is_empty() {
        return false;
    }
    if tokens.iter().any(|t| {
        !t.is_empty()
            && (exe_stem_lower == t.as_str()
                || exe_stem_lower.contains(t.as_str())
                || (exe_stem_lower.len() >= 2 && t.contains(exe_stem_lower)))
    }) {
        return true;
    }
    allow_browser
        && matches!(
            exe_stem_lower,
            "chrome"
                | "msedge"
                | "firefox"
                | "brave"
                | "opera"
                | "vivaldi"
                | "arc"
                | "waterfox"
                | "qqbrowser"
                | "360chrome"
        )
}

unsafe fn query_process_exe_stem_lower(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    let Ok(proc_handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return String::new();
    };
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        proc_handle,
        PROCESS_NAME_WIN32,
        windows::core::PWSTR(buf.as_mut_ptr()),
        &mut len,
    )
    .is_ok();
    let _ = CloseHandle(proc_handle);
    if !ok || len == 0 {
        return String::new();
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    std::path::Path::new(&full)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

unsafe fn snapshot_activation_windows(own_pid: u32) -> HashMap<isize, (u32, String, String)> {
    struct Ctx {
        own_pid: u32,
        pid_stems: HashMap<u32, String>,
        windows: HashMap<isize, (u32, String, String)>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        if w.0.is_null() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == 0 || pid == ctx.own_pid {
            return BOOL(1);
        }
        if !IsWindowVisible(w).as_bool()
            || IsIconic(w).as_bool()
            || crate::native::is_window_cloaked_native(w)
        {
            return BOOL(1);
        }
        let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_NOACTIVATE.0) != 0
            || ((ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0)
        {
            return BOOL(1);
        }
        let mut cls = [0u16; 64];
        let clen = GetClassNameW(w, &mut cls);
        let cname = if clen > 0 {
            String::from_utf16_lossy(&cls[..clen as usize])
        } else {
            String::new()
        };
        if matches!(
            cname.as_str(),
            "#32768"
                | "tooltips_class32"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Progman"
                | "WorkerW"
        ) || cname.starts_with("Batten") || cname.starts_with("FluentBar")
        {
            return BOOL(1);
        }
        let mut rc = RECT::default();
        if GetWindowRect(w, &mut rc).is_err() || (rc.right - rc.left) < 60 || (rc.bottom - rc.top) < 40 {
            return BOOL(1);
        }
        let mut tbuf = [0u16; 256];
        let tlen = GetWindowTextW(w, &mut tbuf);
        let title = if tlen > 0 {
            String::from_utf16_lossy(&tbuf[..tlen as usize])
        } else {
            String::new()
        };
        let stem = ctx
            .pid_stems
            .entry(pid)
            .or_insert_with(|| query_process_exe_stem_lower(pid))
            .clone();
        ctx.windows.insert(w.0 as isize, (pid, stem, title));
        BOOL(1)
    }
    let mut ctx = Ctx {
        own_pid,
        pid_stems: HashMap::new(),
        windows: HashMap::new(),
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    ctx.windows
}

struct ActivationBaseline {
    own_pid: u32,
    before_windows: HashMap<isize, (u32, String, String)>,
    before_fg: isize,
    tokens: Vec<String>,
    allow_browser_response: bool,
}

impl ActivationBaseline {
    fn capture(item: &NotificationItem, allow_browser_response: bool) -> Self {
        let own_pid = std::process::id();
        let before_windows = unsafe { snapshot_activation_windows(own_pid) };
        let fg = unsafe { GetForegroundWindow() };
        let before_fg = if fg.0.is_null() {
            0
        } else {
            let mut fg_pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            }
            if fg_pid != 0 && fg_pid != own_pid {
                fg.0 as isize
            } else {
                0
            }
        };
        let tokens = crate::taskbar::collect_app_match_tokens(&item.raw_app_id, &item.app_name);
        Self {
            own_pid,
            before_windows,
            before_fg,
            tokens,
            allow_browser_response,
        }
    }
}

fn wait_for_activation_response(
    baseline: &ActivationBaseline,
    max_wait: std::time::Duration,
) -> bool {
    let start = std::time::Instant::now();
    loop {
        let now_windows = unsafe { snapshot_activation_windows(baseline.own_pid) };
        let fg = unsafe { GetForegroundWindow() };
        let fg_raw = fg.0 as isize;

        // 1. Newly appeared or restored target/browser window
        if let Some((&new_hwnd, _)) = now_windows.iter().find(|(&hwnd, (_, stem, _))| {
            !baseline.before_windows.contains_key(&hwnd)
                && matches_activation_target_exe(stem, &baseline.tokens, baseline.allow_browser_response)
        }) {
            if fg_raw != new_hwnd {
                crate::native::force_activate_window(HWND(new_hwnd as *mut _));
            }
            return true;
        }

        // 2. Foreground switched to a matching window
        if !fg.0.is_null() && fg_raw != baseline.before_fg {
            if let Some((_, stem, _)) = now_windows.get(&fg_raw) {
                if matches_activation_target_exe(stem, &baseline.tokens, baseline.allow_browser_response) {
                    return true;
                }
            } else {
                let mut fg_pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                }
                if fg_pid != 0 && fg_pid != baseline.own_pid {
                    let stem = unsafe { query_process_exe_stem_lower(fg_pid) };
                    if matches_activation_target_exe(&stem, &baseline.tokens, baseline.allow_browser_response) {
                        return true;
                    }
                }
            }
        }

        // 3. Existing matching window changed title (e.g., new QQ Mail browser tab or QQ chat switch)
        if let Some((&changed_hwnd, _)) = now_windows.iter().find(|(&hwnd, (_, stem, title))| {
            matches_activation_target_exe(stem, &baseline.tokens, baseline.allow_browser_response)
                && baseline
                    .before_windows
                    .get(&hwnd)
                    .is_some_and(|(_, _, old_title)| old_title != title)
        }) {
            if fg_raw != changed_hwnd {
                crate::native::force_activate_window(HWND(changed_hwnd as *mut _));
            }
            return true;
        }

        if start.elapsed() >= max_wait {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

pub fn activate_notification_item(
    item: &NotificationItem,
    tray_icons: Vec<crate::taskbar::tray::TrayIconEntry>,
    index: crate::services::indexer::IndexStore,
) {
    allow_foreground_for_notification_app(item, &tray_icons);

    let is_protocol_toast = item.activation_type == "protocol"
        || (item.activation_type.is_empty() && item.launch.contains("://"));
    let embedded_uri = extract_embedded_deep_link_uri(&item.launch, &item.action_uri);
    let allow_browser = is_protocol_toast || embedded_uri.is_some();
    let baseline = ActivationBaseline::capture(item, allow_browser);

    let item_owned = item.clone();
    let _ = std::thread::Builder::new()
        .name("batten-toast-act".into())
        .spawn(move || unsafe {
            use windows::Win32::System::Com::{
                CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
            };
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            allow_foreground_for_notification_app(&item_owned, &tray_icons);

            // Tier 1: Zero-flash direct protocol URI activation (e.g., QQ Mail ntqq-notification://)
            if is_protocol_toast && is_safe_protocol_uri(&item_owned.launch) {
                if crate::native::shell_open_uri_deelevated(&item_owned.launch)
                    && wait_for_activation_response(
                        &baseline,
                        std::time::Duration::from_millis(800),
                    )
                {
                    CoUninitialize();
                    return;
                }
            }

            // Tier 2: Structured embedded URI from <actions>, query string, JSON, or Base64-JSON
            if let Some(ref uri) = embedded_uri {
                if uri.trim() != item_owned.launch.trim()
                    && crate::native::shell_open_uri_deelevated(uri)
                    && wait_for_activation_response(
                        &baseline,
                        std::time::Duration::from_millis(750),
                    )
                {
                    CoUninitialize();
                    return;
                }
            }

            // Tier 3: Verified local protocol deep-links (e.g., OpenAI Codex codex://threads/<id>)
            if let Some(codex_uri) = resolve_codex_thread_deep_link(&item_owned) {
                if crate::native::shell_open_uri_deelevated(&codex_uri)
                    && wait_for_activation_response(
                        &baseline,
                        std::time::Duration::from_millis(900),
                    )
                {
                    CoUninitialize();
                    return;
                }
            }

            // Tier 4: Real COM INotificationActivationCallback (skipping dead Electron stubs)
            if let Some(invoked_args) = build_custom_toast_invoked_args(&item_owned.launch) {
                if let Some(clsid) = lookup_toast_activator_clsid(&item_owned.raw_app_id, &index) {
                    if !is_dead_electron_toast_stub(clsid)
                        && invoke_custom_toast_activator(
                            clsid,
                            &item_owned.raw_app_id,
                            &invoked_args,
                        )
                        && wait_for_activation_response(
                            &baseline,
                            std::time::Duration::from_millis(650),
                        )
                    {
                        CoUninitialize();
                        return;
                    }
                }
            }

            // Tier 5: MSIX / Packaged ActivateApplication(launch) + AUMID LaunchUri
            let trimmed_launch = item_owned.launch.trim();
            let is_immersive = item_owned.handler_type == "app:immersive"
                || item_owned.raw_app_id.contains('!');
            if is_immersive
                && !trimmed_launch.is_empty()
                && activate_packaged_aumid(&item_owned.raw_app_id, trimmed_launch)
                && wait_for_activation_response(&baseline, std::time::Duration::from_millis(500))
            {
                CoUninitialize();
                return;
            }

            if let Some(uri) = lookup_aumid_reg_value(&item_owned.raw_app_id, "LaunchUri") {
                if is_safe_protocol_uri(&uri)
                    && crate::native::shell_open_uri_deelevated(&uri)
                    && wait_for_activation_response(
                        &baseline,
                        std::time::Duration::from_millis(600),
                    )
                {
                    CoUninitialize();
                    return;
                }
            }

            // Tier 6: Smart multi-window match (using title + body + Antigravity workspace hints) & app activation
            let extra_hints = resolve_antigravity_window_hints(&item_owned);
            if crate::taskbar::activate_notification_app(
                &item_owned.raw_app_id,
                &item_owned.app_name,
                &item_owned.title,
                &item_owned.body,
                &extra_hints,
                &tray_icons,
                &index,
            ) {
                CoUninitialize();
                return;
            }

            // Tier 7: Inline HTTP/HTTPS URL fallback & packaged cold launch
            if let Some(inline_url) = extract_inline_http_url(&item_owned.title, &item_owned.body) {
                if crate::native::shell_open_uri_deelevated(&inline_url) {
                    CoUninitialize();
                    return;
                }
            }

            if is_immersive {
                let _ = activate_packaged_aumid(&item_owned.raw_app_id, "");
            }

            CoUninitialize();
        });
}

/// Invokes a specific `<action>` button from a toast notification.
pub fn activate_toast_action(
    item: &NotificationItem,
    action: &ToastAction,
    tray_icons: Vec<crate::taskbar::tray::TrayIconEntry>,
    index: crate::services::indexer::IndexStore,
) {
    if action.activation_type == "protocol" && is_safe_protocol_uri(&action.arguments) {
        allow_foreground_for_notification_app(item, &tray_icons);
        let uri = action.arguments.clone();
        let _ = std::thread::Builder::new()
            .name("batten-toast-btn".into())
            .spawn(move || {
                let _ = crate::native::shell_open_uri_deelevated(&uri);
            });
        return;
    }

    if !action.arguments.trim().is_empty() {
        let mut custom = item.clone();
        custom.launch = action.arguments.clone();
        if action.activation_type == "protocol" {
            custom.activation_type = "protocol".to_string();
        }
        activate_notification_item(&custom, tray_icons, index);
    } else {
        activate_notification_item(item, tray_icons, index);
    }
}

pub(super) struct WpnDbWatcher {
    shutdown_ev: usize,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for WpnDbWatcher {
    fn drop(&mut self) {
        if self.shutdown_ev != 0 {
            unsafe {
                let _ = windows::Win32::System::Threading::SetEvent(
                    windows::Win32::Foundation::HANDLE(self.shutdown_ev as *mut _),
                );
            }
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
        if self.shutdown_ev != 0 {
            unsafe {
                let _ = CloseHandle(windows::Win32::Foundation::HANDLE(
                    self.shutdown_ev as *mut _,
                ));
            }
            self.shutdown_ev = 0;
        }
    }
}

pub(super) fn start_wpndb_watcher(
    tx: std::sync::mpsc::Sender<ServiceCmd>,
    shutdown: Arc<std::sync::atomic::AtomicBool>,
) -> Option<WpnDbWatcher> {
    use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED,
        FILE_ATTRIBUTE_NORMAL, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
        FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
        FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForMultipleObjects};
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

    let db_path = wpn_db_path()?;
    let dir = db_path.parent()?.to_path_buf();
    let dir_w = to_wide(&dir.to_string_lossy());
    let shutdown_ev = unsafe { CreateEventW(None, true, false, None).ok()? };
    let shutdown_raw = shutdown_ev.0 as usize;

    let thread = std::thread::Builder::new()
        .name("batten-wpndb-watch".into())
        .spawn(move || unsafe {
            let dir_handle = match CreateFileW(
                PCWSTR(dir_w.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED | FILE_ATTRIBUTE_NORMAL,
                None,
            ) {
                Ok(h) => h,
                Err(_) => return,
            };
            let Ok(io_ev) = CreateEventW(None, true, false, None) else {
                let _ = CloseHandle(dir_handle);
                return;
            };
            let mut buf = [0u8; 4096];
            let sh_handle = windows::Win32::Foundation::HANDLE(shutdown_raw as *mut _);
            let mut pending_debounce = false;

            while !shutdown.load(Ordering::Acquire) {
                let _ = ResetEvent(io_ev);
                let mut ov = OVERLAPPED {
                    hEvent: io_ev,
                    ..Default::default()
                };
                let issued = ReadDirectoryChangesW(
                    dir_handle,
                    buf.as_mut_ptr() as *mut _,
                    buf.len() as u32,
                    false,
                    FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE,
                    None,
                    Some(&mut ov),
                    None,
                )
                .is_ok();
                if !issued {
                    break;
                }

                loop {
                    let wait_ms = if pending_debounce { 65 } else { u32::MAX };
                    let handles = [sh_handle, io_ev];
                    let res = WaitForMultipleObjects(&handles, false, wait_ms);
                    if res == WAIT_OBJECT_0 || shutdown.load(Ordering::Acquire) {
                        let _ = CancelIoEx(dir_handle, Some(&ov));
                        let _ = CloseHandle(io_ev);
                        let _ = CloseHandle(dir_handle);
                        return;
                    }
                    if res == WAIT_TIMEOUT {
                        if pending_debounce {
                            pending_debounce = false;
                            let _ = tx.send(ServiceCmd::RefreshNotifications);
                        }
                        continue;
                    }
                    if res.0 == WAIT_OBJECT_0.0 + 1 {
                        let mut bytes_tx = 0u32;
                        if GetOverlappedResult(dir_handle, &ov, &mut bytes_tx, false).is_ok()
                            && bytes_tx > 0
                        {
                            let mut off = 0usize;
                            let mut wpn_hit = false;
                            while off + std::mem::size_of::<FILE_NOTIFY_INFORMATION>()
                                <= bytes_tx as usize
                            {
                                let info = &*(buf.as_ptr().add(off)
                                    as *const FILE_NOTIFY_INFORMATION);
                                let name_len = (info.FileNameLength as usize) / 2;
                                let name_slice = std::slice::from_raw_parts(
                                    info.FileName.as_ptr(),
                                    name_len,
                                );
                                let name = String::from_utf16_lossy(name_slice)
                                    .to_ascii_lowercase();
                                if (info.Action == FILE_ACTION_MODIFIED
                                    || info.Action == FILE_ACTION_ADDED)
                                    && name.starts_with("wpndatabase.db")
                                {
                                    wpn_hit = true;
                                }
                                if info.NextEntryOffset == 0 {
                                    break;
                                }
                                off += info.NextEntryOffset as usize;
                            }
                            if wpn_hit {
                                pending_debounce = true;
                            }
                        }
                        break;
                    }
                    break;
                }
            }
            let _ = CloseHandle(io_ev);
            let _ = CloseHandle(dir_handle);
        })
        .ok();

    Some(WpnDbWatcher {
        shutdown_ev: shutdown_raw,
        thread,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_cache_requires_matching_db_generation_and_state() {
        let key = build_wpn_meta_key(101, None, 202, None);
        let other_key = build_wpn_meta_key(101, None, 303, None);
        let state = Arc::new(Mutex::new(SystemState::default()));
        let other_state = Arc::new(Mutex::new(SystemState::default()));
        let ptr = Arc::as_ptr(&state) as usize;
        let other_ptr = Arc::as_ptr(&other_state) as usize;
        let gen = NOTIF_MUTATION_GEN.load(Ordering::Acquire);
        let cache = WPN_DB_CACHE.get_or_init(|| Mutex::new(None));
        let old_cache = cache.lock().unwrap().replace((key.clone(), Vec::new()));
        let old_applied = LAST_APPLIED_REFRESH.lock().unwrap().take();

        assert!(!refresh_cache_is_current(&key, gen, ptr));
        *LAST_APPLIED_REFRESH.lock().unwrap() = Some((key.clone(), gen, ptr));
        assert!(refresh_cache_is_current(&key, gen, ptr));
        assert!(!refresh_cache_is_current(&key, gen.wrapping_add(1), ptr));
        assert!(!refresh_cache_is_current(&key, gen, other_ptr));
        assert!(!refresh_cache_is_current(&other_key, gen, ptr));
        *cache.lock().unwrap() = Some((other_key.clone(), Vec::new()));
        assert!(!refresh_cache_is_current(&other_key, gen, ptr));

        *LAST_APPLIED_REFRESH.lock().unwrap() = old_applied;
        *cache.lock().unwrap() = old_cache;
    }

    #[test]
    fn overlapping_sqlite_reads_own_and_release_only_their_copies() {
        let sql = winsqlite().expect("Windows SQLite");
        let src = std::env::temp_dir().join(format!("batten-source-{:?}.db", windows::core::GUID::new().unwrap()));
        fs::write(&src, []).unwrap();
        let first = SqliteSnapshot::open(&src, sql).unwrap();
        let second = SqliteSnapshot::open(&src, sql).unwrap();
        let first_dir = first.dir.clone();
        let second_dir = second.dir.clone();
        assert_ne!(first_dir, second_dir);
        drop(first);
        assert!(!first_dir.exists());
        assert!(second_dir.join("snapshot.db").is_file());
        drop(second);
        assert!(!second_dir.exists());
        assert!(src.is_file());
        fs::remove_file(src).unwrap();
    }

    #[test]
    fn toast_xml_parsing_works() {
        let xml = r#"<toast><visual><binding template="ToastGeneric"><text>WeChat</text><text>Hello &amp; world</text></binding></visual></toast>"#;
        let (t, b) = parse_toast_xml(xml);
        assert_eq!(t, "WeChat");
        assert_eq!(b, "Hello & world");
    }

    #[test]
    fn toast_payload_extracts_qq_protocol_actions_and_codex_launch_attrs() {
        let qq_xml = r#"<toast launch="ntqq-notification://externalCommand?subcmd=openEmail;url=https%3A%2F%2Fwx.mail.qq.com;fuin=123;" activationType="protocol"><visual><binding template="ToastGeneric"><text>新邮件来自 平安人寿</text><text>保单服务通知函</text></binding></visual></toast>"#;
        let p = parse_toast_payload(qq_xml);
        assert_eq!(p.activation_type, "protocol");
        assert_eq!(
            p.launch,
            "ntqq-notification://externalCommand?subcmd=openEmail;url=https%3A%2F%2Fwx.mail.qq.com;fuin=123;"
        );
        assert!(is_safe_protocol_uri(&p.launch));

        let codex_xml = r#"<toast launch="type=click&amp;tag=6758029216154832970" scenario="reminder"><visual><binding template="ToastGeneric"><text>检查</text><text>内容</text></binding></visual></toast>"#;
        let p2 = parse_toast_payload(codex_xml);
        assert_eq!(p2.launch, "type=click&tag=6758029216154832970");
        assert_eq!(p2.activation_type, "");
        assert!(!is_safe_protocol_uri(&p2.launch));

        let action_xml = r#"<toast><visual><binding template="ToastGeneric"><text>Update</text><text>Ready</text></binding></visual><actions><action activationType="system" arguments="dismiss" content="Dismiss"/><action activationType="protocol" arguments="ms-settings:windowsupdate" content="Open"/></actions></toast>"#;
        let p3 = parse_toast_payload(action_xml);
        assert_eq!(p3.action_uri, "ms-settings:windowsupdate");
    }

    #[test]
    fn embedded_and_inline_deep_link_extractors_handle_all_formats() {
        // Query-string embedded URL (e.g. QQ Mail ntqq-notification://...;url=https%3A%2F%2Fwx.mail.qq.com%2Fread;...)
        let qq_launch = "ntqq-notification://externalCommand?subcmd=openEmail;url=https%3A%2F%2Fwx.mail.qq.com%2Flogin%3Fmailid%3D123;fuin=1;";
        assert_eq!(
            extract_embedded_deep_link_uri(qq_launch, "").as_deref(),
            Some("https://wx.mail.qq.com/login?mailid=123")
        );

        // Base64-JSON payload (e.g. Magpie / web toast wrappers)
        // {"action":"DEFAULT_ACTION","payload":{"deeplink":"vscode://file/d:/demo"}}
        let b64 = "eyJhY3Rpb24iOiJERUZBVUxUX0FDVElPTiIsInBheWxvYWQiOnsiZGVlcGxpbmsiOiJ2c2NvZGU6Ly9maWxlL2Q6L2RlbW8ifX0=";
        assert_eq!(
            extract_embedded_deep_link_uri(b64, "").as_deref(),
            Some("vscode://file/d:/demo")
        );

        // Unsafe embedded URI must be rejected
        let evil_json = r#"{"url":"javascript:alert(1)"}"#;
        assert_eq!(extract_embedded_deep_link_uri(evil_json, ""), None);

        // Inline HTTP URL in notification body strips CJK/ASCII trailing punctuation
        assert_eq!(
            extract_inline_http_url("Alert", "请查看详情 https://example.com/issue/42）。谢谢")
                .as_deref(),
            Some("https://example.com/issue/42")
        );
    }

    #[test]
    fn codex_thread_resolver_matches_keyword_or_title_with_timestamp() {
        let candidates = vec![
            CodexThreadCandidate {
                id: "01901234-0000-7000-8000-000000000001".into(),
                name: "评审日志与角色权限改动".into(),
                title: "检查日志和权限".into(),
                cwd: r"C:\Test\PermissionsDemo".into(),
                created_at: 1_795_870_000,
                updated_at: 1_795_875_152,
            },
            CodexThreadCandidate {
                id: "01901234-0000-7000-8000-000000000002".into(),
                name: "检查 Batten 任务栏体验".into(),
                title: "检查 Batten 任务栏体验".into(),
                cwd: r"C:\Test\Batten".into(),
                created_at: 1_795_860_974,
                updated_at: 1_795_884_923,
            },
        ];

        // Command approval notification matched by body keyword + arrival time window
        assert_eq!(
            pick_best_codex_thread_id(
                &candidates,
                "Command approval",
                "是否允许运行 Batten 回归测试？",
                Some(1_795_882_798),
            )
            .as_deref(),
            Some("01901234-0000-7000-8000-000000000002")
        );

        // Exact thread title match
        assert_eq!(
            pick_best_codex_thread_id(&candidates, "评审日志与角色权限改动", "已完成", None)
                .as_deref(),
            Some("01901234-0000-7000-8000-000000000001")
        );

        // Unrelated notification returns None
        assert_eq!(
            pick_best_codex_thread_id(&candidates, "Command approval", "完全无关的内容", None),
            None
        );
    }

    #[test]
    fn dead_electron_com_stub_detection_distinguishes_real_activators() {
        assert!(is_dead_electron_toast_stub_values(
            Some("Electron Notification Activator"),
            Some(r#""C:\Users\u\AppData\Local\Programs\antigravity\Antigravity.exe""#),
        ));
        assert!(!is_dead_electron_toast_stub_values(
            Some("Electron Notification Activator"),
            Some(r#""C:\Apps\MyApp.exe" -ToastActivated"#),
        ));
        assert!(!is_dead_electron_toast_stub_values(
            Some("PowerToys Notification Activator"),
            Some(r#""C:\Program Files\PowerToys\PowerToys.exe""#),
        ));
    }

    #[test]
    fn protocol_uri_filter_and_guid_parser_reject_unsafe_or_paths() {
        assert!(is_safe_protocol_uri("ntqq-notification://openEmail"));
        assert!(is_safe_protocol_uri("codex://threads/01a221a7-ca33-7803-84fd-2a5d97538ad8"));
        assert!(is_safe_protocol_uri("ms-settings:notifications"));
        assert!(!is_safe_protocol_uri(r"C:\Program Files\QQ\QQ.exe"));
        assert!(!is_safe_protocol_uri("file:///C:/test.txt"));
        assert!(!is_safe_protocol_uri("javascript:alert(1)"));

        let g = parse_guid_str("{53E31837-6600-4A81-9395-75CFFE746F94}").unwrap();
        assert_eq!(
            g,
            windows::core::GUID::from_u128(0x53e31837_6600_4a81_9395_75cffe746f94)
        );
        assert!(parse_guid_str("not-a-guid").is_none());
    }

    #[test]
    fn manifest_toast_activator_and_dismissed_store_round_trip() {
        let manifest = r#"
<desktop:Extension Category="windows.toastNotificationActivation">
  <desktop:ToastNotificationActivation ToastActivatorCLSID="98f5004b-59f4-4c78-8157-1431eb0bb850" />
</desktop:Extension>"#;
        assert_eq!(
            extract_manifest_toast_activator_clsid(manifest).as_deref(),
            Some("98f5004b-59f4-4c78-8157-1431eb0bb850")
        );
        assert_eq!(extract_manifest_toast_activator_clsid("<Application/>"), None);

        let mut ids: HashSet<i64> = [5132, 5114, 5125].into_iter().collect();
        let text = format_dismissed_ids(&ids);
        assert_eq!(text, "5114\n5125\n5132\n");
        let parsed = parse_dismissed_ids(&format!("\n{text}bad_line\n"));
        assert_eq!(parsed, ids);

        // Pruning drops expired IDs below live range while keeping live IDs & transient empty protection
        let empty = HashSet::new();
        assert!(!prune_dismissed_ids(&mut ids, &empty));
        let live: HashSet<i64> = [5125, 5170].into_iter().collect();
        assert!(prune_dismissed_ids(&mut ids, &live));
        assert!(ids.contains(&5125));
        assert!(ids.contains(&5132));
        assert!(!ids.contains(&5114));
    }

    #[test]
    fn custom_toast_activator_skips_empty_launch_and_matches_target_or_browser() {
        assert_eq!(build_custom_toast_invoked_args(""), None);
        assert_eq!(build_custom_toast_invoked_args("   "), None);
        assert_eq!(build_custom_toast_invoked_args("bad\ntag"), None);
        assert_eq!(
            build_custom_toast_invoked_args("type=click&tag=123").as_deref(),
            Some("type=click&tag=123")
        );

        let tokens = vec!["qq".to_string(), "qqnt".to_string()];
        assert!(matches_activation_target_exe("qq", &tokens, false));
        assert!(!matches_activation_target_exe("chrome", &tokens, false));
        assert!(matches_activation_target_exe("chrome", &tokens, true));
        assert!(matches_activation_target_exe("msedge", &tokens, true));
        assert!(!matches_activation_target_exe("notepad", &tokens, true));

        let ag_tokens = vec!["antigravity".to_string()];
        assert!(matches_activation_target_exe("antigravity", &ag_tokens, false));
    }

    #[test]
    fn toast_activator_cli_hex_roundtrip_and_status_path_guard() {
        let sample = "type=click&tag=对话\"测试\"=eecb07fc-a454-444d-b71c-32d3d1c7c721";
        let hex = encode_hex_utf8(sample);
        assert_eq!(decode_hex_utf8(&hex).as_deref(), Some(sample));
        assert!(decode_hex_utf8("xyz").is_none());

        let valid_status = toast_status_dir().join("toast_act_42_7.res");
        let valid_args = vec![
            "batten.exe".to_string(),
            "--activate-toast-com".to_string(),
            encode_hex_utf8("{e6c6b502-4270-49b1-8c2f-c5ce63c2846e}"),
            encode_hex_utf8("electron.app.Antigravity"),
            encode_hex_utf8("type=click&tag=eecb07fc-a454-444d-b71c-32d3d1c7c721"),
            encode_hex_utf8(&valid_status.to_string_lossy()),
        ];
        let parsed = parse_toast_activator_cli_args(&valid_args).expect("valid args");
        assert_eq!(parsed.1, "electron.app.Antigravity");
        assert_eq!(
            parsed.2,
            "type=click&tag=eecb07fc-a454-444d-b71c-32d3d1c7c721"
        );
        assert_eq!(parsed.3, valid_status);

        // Reject path traversal or outside directories
        let evil_parent = toast_status_dir().join("..").join("toast_act_1_1.res");
        let mut bad_args = valid_args.clone();
        bad_args[5] = encode_hex_utf8(&evil_parent.to_string_lossy());
        assert!(parse_toast_activator_cli_args(&bad_args).is_none());

        bad_args[5] = encode_hex_utf8(r"C:\Windows\System32\toast_act_1_1.res");
        assert!(parse_toast_activator_cli_args(&bad_args).is_none());
    }

    #[test]
    fn notification_history_merge_pin_and_search_preserve_read_and_pinned_items() {
        let mut live1 = NotificationItem {
            id: 101,
            raw_app_id: "electron.app.Antigravity".into(),
            app_name: "Antigravity".into(),
            title: "Antigravity".into(),
            body: "Agent finished: Task Alpha".into(),
            arrival_time: 1000,
            ..Default::default()
        };
        live1.pinned = false;
        let live2 = NotificationItem {
            id: 102,
            raw_app_id: "OpenAI.Codex_2p2nqsd0c76g0!App".into(),
            app_name: "Codex".into(),
            title: "Build done".into(),
            body: "All checks green".into(),
            arrival_time: 2000,
            ..Default::default()
        };
        let mut old_pinned = NotificationItem {
            id: 50,
            raw_app_id: "QQ".into(),
            app_name: "QQ".into(),
            title: "验证码".into(),
            body: "重要通知".into(),
            arrival_time: 500,
            read: true,
            pinned: true,
            ..Default::default()
        };
        old_pinned.pinned = true;

        let mut dismissed = HashSet::new();
        dismissed.insert(101);

        let merged = merge_notification_history(&[old_pinned], &[live1, live2], &dismissed, 2);
        // Cap = 2 keeps pinned item id=50 and newest non-pinned id=102, sorted pinned-first
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].id, 50);
        assert!(merged[0].pinned);
        assert_eq!(merged[1].id, 102);
        assert!(!merged[1].read);

        assert!(notification_matches_query(&merged[0], "验证码"));
        assert!(notification_matches_query(&merged[1], "codex"));
        assert!(!notification_matches_query(&merged[1], "微信"));
    }

    #[test]
    fn parse_toast_payload_extracts_logo_hero_and_inline_images() {
        let xml = r#"<toast launch="foo">
            <visual>
                <binding template="ToastGeneric">
                    <image placement="hero" src="file:///C:/Users/Test%20User/banner.png?v=1"/>
                    <image placement="appLogoOverride" hint-crop="circle" src="D:\IM\QQ\avatar\s_abc123"/>
                    <image id="2" src="https://example.com/ignored.png"/>
                    <image id="3" src="C:\Temp\inline_preview.jpg"/>
                    <text>osaka</text>
                    <text>Google 消息内容</text>
                </binding>
            </visual>
        </toast>"#;
        let parsed = parse_toast_payload(xml);
        assert_eq!(parsed.title, "osaka");
        assert_eq!(parsed.body, "Google 消息内容");
        assert_eq!(parsed.hero_image, r"C:\Users\Test User\banner.png");
        assert_eq!(parsed.logo_image, r"D:\IM\QQ\avatar\s_abc123");
        assert!(parsed.logo_circle);
        assert_eq!(parsed.inline_image, r"C:\Temp\inline_preview.jpg");
    }

    #[test]
    fn wpn_meta_key_changes_when_wal_len_or_mtime_changes() {
        let t0 = Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000));
        let t1 = Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_005));
        let k_base = build_wpn_meta_key(1024, t0, 4096, t0);
        assert_eq!(k_base, build_wpn_meta_key(1024, t0, 4096, t0));
        assert_ne!(k_base, build_wpn_meta_key(1024, t0, 8192, t0));
        assert_ne!(k_base, build_wpn_meta_key(1024, t0, 4096, t1));
        assert_ne!(k_base, build_wpn_meta_key(2048, t0, 4096, t0));
    }

    fn make_test_notif(id: i64, arrival_time: i64, app_id: &str) -> NotificationItem {
        NotificationItem {
            id,
            raw_app_id: app_id.to_string(),
            app_name: app_id.to_string(),
            title: format!("Title {id}"),
            body: format!("Body {id}"),
            arrival_time,
            ..Default::default()
        }
    }

    #[test]
    fn clear_all_watermark_prevents_resurrection_when_new_notification_arrives_and_window_shifts() {
        let mut rt = NotificationRuntime::default();
        // 60 live rows in WPN; top-48 slice is 5013..=5060
        let all_toasts: Vec<NotificationItem> = (5001..=5060)
            .rev()
            .map(|id| make_test_notif(id, 1_000_000 + id * 100, "electron.app.Antigravity"))
            .collect();
        let initial_window = all_toasts[..48].to_vec();
        let (unread, hist, _, _) = rt.apply_refresh(&initial_window);
        assert_eq!(unread.len(), 48);
        assert_eq!(hist.len(), 48);

        rt.apply_clear_all(&unread);
        assert_eq!(rt.dismissed.clear_all_watermark.max_id, 5060);
        assert!(rt.history.iter().all(|n| n.read));

        // Newer toasts (5055..=5060) expire/get removed while 5061 arrives,
        // shifting older rows (5001..=5012) into the live window.
        let mut next_window = vec![make_test_notif(5061, 1_000_000 + 5061 * 100, "QQ")];
        next_window.extend(
            (5001..=5054)
                .rev()
                .map(|id| make_test_notif(id, 1_000_000 + id * 100, "electron.app.Antigravity")),
        );

        let (next_unread, next_hist, _, _) = rt.apply_refresh(&next_window);
        assert_eq!(next_unread.len(), 1);
        assert_eq!(next_unread[0].id, 5061);
        for old_id in 5001..=5060 {
            if let Some(h) = next_hist.iter().find(|n| n.id == old_id) {
                assert!(h.read, "previously cleared notification {old_id} must remain read");
            }
        }
    }

    #[test]
    fn dismissed_state_round_trip_and_legacy_file_compatibility() {
        let legacy = "5114\n5125\n";
        let parsed_legacy = parse_dismissed_state(legacy);
        assert_eq!(
            parsed_legacy.ids,
            [5114, 5125].into_iter().collect::<HashSet<i64>>()
        );
        assert_eq!(parsed_legacy.clear_all_watermark, ClearWatermark::default());

        let mut rt = NotificationRuntime::default();
        let initial = vec![
            make_test_notif(5441, 2_000_441, "Antigravity"),
            make_test_notif(5440, 2_000_440, "QQ"),
        ];
        let (unread, _, _, _) = rt.apply_refresh(&initial);
        assert_eq!(unread.len(), 2);

        rt.apply_clear_all(&unread);
        rt.apply_dismiss(5443);
        rt.dismissed.history_clear_watermark.advance(5430, 2_000_430);
        rt.apply_delete_history(5441);

        let serialized = format_dismissed_state(&rt.dismissed);
        let legacy_ids = parse_dismissed_ids(&serialized);
        assert!(legacy_ids.contains(&5443));
        assert!(!legacy_ids.contains(&5441));

        // Simulate app restart loading serialized dismissed_notifications.txt + persisted history
        let mut restarted = NotificationRuntime {
            dismissed: parse_dismissed_state(&serialized),
            history: rt.history.clone(),
        };
        let after_restart_live = vec![
            make_test_notif(5444, 2_000_444, "Codex"),
            make_test_notif(5443, 2_000_443, "QQ"),
            make_test_notif(5441, 2_000_441, "Antigravity"),
            make_test_notif(5440, 2_000_440, "QQ"),
        ];
        let (restarted_unread, _, _, _) = restarted.apply_refresh(&after_restart_live);
        assert_eq!(restarted_unread.len(), 1);
        assert_eq!(restarted_unread[0].id, 5444);
    }

    #[test]
    fn clear_all_watermark_allows_new_toasts_after_db_reset_or_clock_rollback() {
        let mut rt = NotificationRuntime::default();
        let initial = vec![make_test_notif(5441, 2_000_500, "Antigravity")];
        let (unread, _, _, _) = rt.apply_refresh(&initial);
        rt.apply_clear_all(&unread);

        // 1) Clock rollback: higher ID (5442) with earlier timestamp -> NOT covered (unread)
        // 2) WPN DB recreated or toast replaced: lower/same ID with strictly newer arrival -> NOT covered (unread)
        let edge_live = vec![
            make_test_notif(5442, 1_999_000, "QQ"),
            make_test_notif(12, 2_000_900, "Codex"),
            make_test_notif(5441, 2_000_500, "Antigravity"),
        ];
        let (next_unread, _, _, _) = rt.apply_refresh(&edge_live);
        let unread_ids: HashSet<i64> = next_unread.iter().map(|n| n.id).collect();
        assert_eq!(unread_ids, [5442, 12].into_iter().collect());
    }

    #[test]
    fn read_history_heals_missing_dismissed_id_without_resurrection() {
        let mut rt = NotificationRuntime {
            dismissed: DismissedState::default(),
            history: vec![NotificationItem {
                read: true,
                ..make_test_notif(5122, 1_500_000, "OpenAI.Codex")
            }],
        };
        let live = vec![
            make_test_notif(5442, 2_000_000, "Antigravity"),
            make_test_notif(5122, 1_500_000, "OpenAI.Codex"),
        ];
        let (unread, hist, _, _) = rt.apply_refresh(&live);
        assert_eq!(unread.len(), 1);
        assert_eq!(unread[0].id, 5442);
        let h5122 = hist.iter().find(|n| n.id == 5122).unwrap();
        assert!(h5122.read);
    }

    #[test]
    fn clear_history_and_delete_history_do_not_repopulate_from_live_db() {
        let mut rt = NotificationRuntime::default();
        let live = vec![
            make_test_notif(6003, 3_000_003, "Antigravity"),
            make_test_notif(6002, 3_000_002, "QQ"),
            make_test_notif(6001, 3_000_001, "Codex"),
        ];
        let (unread, _, _, _) = rt.apply_refresh(&live);
        assert!(rt.apply_toggle_pin(6002).unwrap());

        rt.apply_delete_history(6003);
        let (_, hist_after_del, _, _) = rt.apply_refresh(&live);
        assert!(hist_after_del.iter().all(|n| n.id != 6003));

        rt.apply_clear_history(&unread);
        assert_eq!(rt.history.len(), 1);
        assert_eq!(rt.history[0].id, 6002);

        let mut next_live = live.clone();
        next_live.insert(0, make_test_notif(6004, 3_000_004, "QQ"));
        let (_, hist_after_clear, _, _) = rt.apply_refresh(&next_live);
        let hist_ids: HashSet<i64> = hist_after_clear.iter().map(|n| n.id).collect();
        assert_eq!(hist_ids, [6002, 6004].into_iter().collect());
    }

    #[test]
    fn toggle_pin_and_set_pin_preserve_pinned_state() {
        let mut rt = NotificationRuntime::default();
        let live = vec![make_test_notif(7001, 4_000_001, "Codex")];
        rt.apply_refresh(&live);
        let pinned = rt.apply_toggle_pin(7001).expect("item exists");
        assert!(pinned);
        assert!(rt.apply_set_pin(7001, pinned));
        assert!(rt.history[0].pinned);
    }

    #[test]
    fn custom_and_unlimited_history_limits_preserve_pinned_items() {
        let mut rt = NotificationRuntime::default();
        let batch1: Vec<NotificationItem> = (1..=8)
            .map(|id| make_test_notif(id, 5_000_000 + id * 100, "Codex"))
            .collect();
        let (_, hist_unlimited, _, _) = rt.apply_refresh_with_limit(&batch1, 0);
        assert_eq!(hist_unlimited.len(), 8);

        assert_eq!(rt.apply_toggle_pin(2), Some(true));
        assert_eq!(rt.apply_toggle_pin(3), Some(true));

        let batch2 = vec![
            make_test_notif(9, 5_000_900, "Codex"),
            make_test_notif(10, 5_001_000, "Codex"),
        ];
        let (_, hist_five, _, _) = rt.apply_refresh_with_limit(&batch2, 5);
        assert_eq!(hist_five.len(), 5);
        let ids: HashSet<i64> = hist_five.iter().map(|n| n.id).collect();
        assert_eq!(ids, [2, 3, 8, 9, 10].into_iter().collect());

        assert!(rt.apply_history_limit(3));
        let trimmed_ids: HashSet<i64> = rt.history.iter().map(|n| n.id).collect();
        assert_eq!(trimmed_ids, [2, 3, 10].into_iter().collect());
        assert!(!rt.apply_history_limit(0));
        assert!(!rt.apply_history_limit(100));
    }

    #[test]
    fn substitute_toast_launch_args_escapes_quotes_and_rejects_control_chars() {
        assert_eq!(
            super::substitute_toast_launch_args("-ToastActivated \"%1\"", "thread=42"),
            Some("-ToastActivated \"thread=42\"".to_string())
        );
        assert_eq!(
            super::substitute_toast_launch_args("-ToastActivated %1", "a b\\"),
            Some("-ToastActivated \"a b\\\\\"".to_string())
        );
        assert_eq!(
            super::substitute_toast_launch_args(
                "-ToastActivated \"%1\"",
                "foo\" --remote-debugging-port=9222 \""
            ),
            Some("-ToastActivated \"foo\\\" --remote-debugging-port=9222 \\\"\"".to_string())
        );
        assert_eq!(
            super::substitute_toast_launch_args("-AppNotificationActivated:", "foo\" --evil"),
            Some("-AppNotificationActivated:\"foo\\\" --evil\"".to_string())
        );
        assert_eq!(
            super::substitute_toast_launch_args("-ToastActivated \"%1\"", "bad\narg"),
            None
        );
        assert_eq!(
            super::substitute_toast_launch_args("-ToastActivated \"%1\"", "bad\0arg"),
            None
        );
    }

    #[test]
    fn toast_cdata_and_xml_edge_cases_parse_cleanly() {
        let onedrive_xml = r#"<toast><visual><binding template="ToastGeneric"><text><![CDATA[回顾记忆]]></text><text><![CDATA[十二月 9]]></text></binding></visual></toast>"#;
        let parsed = parse_toast_payload(onedrive_xml);
        assert_eq!(parsed.title, "回顾记忆");
        assert_eq!(parsed.body, "十二月 9");

        // CDATA preserves literal XML/entities; entities outside CDATA are unescaped once.
        let mixed_xml = r#"<toast><visual><binding template="ToastGeneric">
            <!-- <text>ignored comment</text> -->
            <textBox id="reply" placeholderContent="ignored"/>
            <text/>
            <Text id="1">Hi &amp; <![CDATA[A &amp; B <1>]]><!-- inner comment --> &amp;lt; &amp;#65;</Text>
            <text><![CDATA[split ]]]]><![CDATA[> ok & </text> <image src="C:\fake.png"/>]]></text>
        </binding></visual></toast>"#;
        let mixed = parse_toast_payload(mixed_xml);
        assert_eq!(mixed.title, "Hi & A &amp; B <1> &lt; &#65;");
        assert_eq!(mixed.body, r#"split ]]> ok & </text> <image src="C:\fake.png"/>"#);
        assert_eq!(mixed.inline_image, "");
    }

    #[test]
    fn unescape_xml_is_single_pass() {
        assert_eq!(super::unescape_xml("&amp;lt;&amp;#65;&amp;amp;"), "&lt;&#65;&amp;");
        assert_eq!(super::unescape_xml("&#65;&#x42;&#X43;"), "ABC");
        assert_eq!(super::unescape_xml("a & b &unknown; c"), "a & b &unknown; c");
    }

    #[test]
    fn apply_refresh_marks_history_changed_when_text_updates() {
        let mut rt = NotificationRuntime::default();
        let mut legacy = make_test_notif(9001, 6_000_001, "OneDrive");
        legacy.title = "<![CDATA[回顾记忆]]>".to_string();
        legacy.body = "<![CDATA[十二月 9]]>".to_string();
        let (_, _, _, first_changed) = rt.apply_refresh(&[legacy]);
        assert!(first_changed);
        rt.apply_dismiss(9001);

        let mut clean = make_test_notif(9001, 6_000_001, "OneDrive");
        clean.title = "回顾记忆".to_string();
        clean.body = "十二月 9".to_string();
        let (_, hist, _, second_changed) = rt.apply_refresh(&[clean]);
        assert!(second_changed);
        assert_eq!(hist[0].title, "回顾记忆");
        assert_eq!(hist[0].body, "十二月 9");
        assert!(hist[0].read);
    }

    #[test]
    fn sanitize_legacy_cdata_history_unwraps_only_full_cdata_segments() {
        let mut items = vec![
            NotificationItem {
                id: 1,
                title: "<![CDATA[回顾记忆]]>".to_string(),
                body: "<![CDATA[十二月 9]]> · <![CDATA[split ]]]]><![CDATA[> ok]]>".to_string(),
                ..Default::default()
            },
            NotificationItem {
                id: 2,
                title: "fix <![CDATA[foo]]> bug".to_string(),
                body: "<![CDATA[a · b]]> · plain".to_string(),
                ..Default::default()
            },
        ];
        assert!(super::sanitize_legacy_cdata_history(&mut items));
        assert_eq!(items[0].title, "回顾记忆");
        assert_eq!(items[0].body, "十二月 9 · split ]]> ok");
        assert_eq!(items[1].title, "fix <![CDATA[foo]]> bug");
        assert_eq!(items[1].body, "a · b · plain");
        assert!(!super::sanitize_legacy_cdata_history(&mut items));
    }

    #[test]
    fn extract_otp_code_detects_codes_with_context_and_rejects_noise() {
        // Basic 4–8 digit numeric & alphanumeric codes
        assert_eq!(
            extract_otp_code("安全登录", "您的验证码是 482916，5分钟内有效"),
            Some("482916".to_string())
        );
        assert_eq!(
            extract_otp_code("GitHub", "Your verification code: 739104"),
            Some("739104".to_string())
        );
        assert_eq!(
            extract_otp_code("登录提醒", "动态码 A7B92C 请勿泄露"),
            Some("A7B92C".to_string())
        );
        assert_eq!(
            extract_otp_code("校验码", "您的5位校验码为 83921，10分钟内有效"),
            Some("83921".to_string())
        );
        assert_eq!(
            extract_otp_code("验证", "您的7位安全码是 4829107"),
            Some("4829107".to_string())
        );

        // Bank SMS with card tail + 4-digit OTP + 5-digit hotline
        assert_eq!(
            extract_otp_code(
                "招商银行",
                "【招商银行】您尾号8824的信用卡验证码：4921，客服热线95555"
            ),
            Some("4921".to_string())
        );
        // Leading numeric sender tag + explicit length hint + order number
        assert_eq!(
            extract_otp_code(
                "顺丰",
                "【12306】您的4位验证码：7382，订单号 684920"
            ),
            Some("7382".to_string())
        );
        // 8-digit OTP competing with 5-digit hotline
        assert_eq!(
            extract_otp_code(
                "中国工商银行",
                "您的动态验证码为18492034，如有疑问致电95588"
            ),
            Some("18492034".to_string())
        );
        // Google G- prefix, hyphenated, spaced, and WebOTP formats
        assert_eq!(
            extract_otp_code("Google", "G-482916 是您的 Google 验证码。"),
            Some("482916".to_string())
        );
        assert_eq!(
            extract_otp_code("OpenAI", "Your ChatGPT verification code is 482-916"),
            Some("482916".to_string())
        );
        assert_eq!(
            extract_otp_code("Apple", "Apple ID 代码：123 456"),
            Some("123456".to_string())
        );
        assert_eq!(
            extract_otp_code("Enterprise", "Your login code is 4829-1638"),
            Some("48291638".to_string())
        );
        assert_eq!(
            extract_otp_code("GitHub", "Your code is 918273.\n@github.com #918273"),
            Some("918273".to_string())
        );
        // Steam 5-char single-digit alphanumeric & alphanumeric vs hotline
        assert_eq!(
            extract_otp_code("Steam", "Your Steam Guard code is: K7M2P"),
            Some("K7M2P".to_string())
        );
        assert_eq!(
            extract_otp_code("登录提醒", "动态码 A7B92C，客服 95588"),
            Some("A7B92C".to_string())
        );
        // Code before keyword
        assert_eq!(
            extract_otp_code("微信", "【微信】5821（登录验证码，5分钟内有效）"),
            Some("5821".to_string())
        );
        assert_eq!(
            extract_otp_code("Microsoft", "48291638 is your Microsoft security code"),
            Some("48291638".to_string())
        );
        // Full-width digits, Toast " · " separator, and bracketed OTP
        assert_eq!(
            extract_otp_code("安全中心", "验证码：４８２９１６"),
            Some("482916".to_string())
        );
        assert_eq!(
            extract_otp_code("登录验证", "您的验证码为 · 【6391】"),
            Some("6391".to_string())
        );

        // False-positive rejections
        assert_eq!(extract_otp_code("VS Code", "Build exited with error code 1024"), None);
        assert_eq!(extract_otp_code("Amazon", "Your shipping order #849201 arrives in 2026"), None);
        assert_eq!(extract_otp_code("GitHub", "Pinned issue #4829 in repo"), None);
        assert_eq!(extract_otp_code("Promo", "Use promo code SAVE2026 for 20% off"), None);
        assert_eq!(extract_otp_code("账单通知", "2026年12月消费 1280 元"), None);
        assert_eq!(extract_otp_code("会议提醒", "会议室 402 将在 15:30 开始"), None);
        assert_eq!(
            extract_otp_code("银行提醒", "您尾号 8824 账户收到转账 5000 元，客服电话 95588"),
            None
        );
        assert_eq!(
            extract_otp_code("系统告警", "服务返回错误码 5003，端口 8080 异常"),
            None
        );
        assert_eq!(
            extract_otp_code("验证码通知", "请点击链接 https://example.com/verify/482916 完成验证"),
            None
        );
        assert_eq!(
            extract_otp_code("安全验证", "请核对您的手机号 138****5678 后点击确认"),
            None
        );
    }

    #[test]
    fn parse_toast_payload_extracts_non_dismiss_actions() {
        let xml = r#"<toast><visual><binding template="ToastGeneric"><text>Mail</text><text>Your OTP code is 918273</text></binding></visual><actions><action content="复制" activationType="foreground" arguments="copy:918273"/><action content="标为已读" activationType="background" arguments="mark_read"/><action content="忽略" activationType="system" arguments="dismiss"/></actions></toast>"#;
        let parsed = parse_toast_payload(xml);
        assert_eq!(parsed.actions.len(), 2);
        assert_eq!(parsed.actions[0].content, "复制");
        assert_eq!(parsed.actions[1].content, "标为已读");
        assert_eq!(extract_otp_code(&parsed.title, &parsed.body), Some("918273".to_string()));
    }

    #[test]
    fn guid_detection_and_command_exe_extraction_clean_raw_aumids() {
        assert!(looks_like_guid("{4A4C582C-CABC-4774-AD57-644E12345678}"));
        assert!(!looks_like_guid("Microsoft.Windows.Explorer"));
        assert!(!looks_like_guid("{not-a-valid-guid}"));

        assert_eq!(
            clean_app_id("{4A4C582C-CABC-4774-AD57-644E12345678}"),
            "Windows"
        );
        assert_eq!(
            clean_app_id("{6D809377-6AF0-444B-8957-A3773F02200E}\\Vendor\\HIDMaestro.exe"),
            "HIDMaestro"
        );

        assert_eq!(
            extract_exe_from_command(r#""C:\Program Files\HIDMaestro\HIDMaestro.exe" --toast"#),
            Some(r"C:\Program Files\HIDMaestro\HIDMaestro.exe".to_string())
        );
        assert_eq!(
            extract_exe_from_command(r"C:\Tools\Agent.exe /background"),
            Some(r"C:\Tools\Agent.exe".to_string())
        );
    }
}
