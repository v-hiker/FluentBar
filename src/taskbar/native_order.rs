use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    AutomationElementMode_None, CUIAutomation, IUIAutomation, IUIAutomation2, TreeScope_Descendants,
    UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId,
    UIA_NamePropertyId,
};
use windows::Win32::UI::Shell::{
    FOLDERID_AppsFolder, IShellItem, SHCreateItemInKnownFolder, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW};
use windows_core::{Interface, PCWSTR, VARIANT};

use crate::config::AppOrderMove;
use crate::native::{find_explorer_shell_tray, to_wide};

use super::{base_exe_of_key, exe_key, TaskbarEntry};

const READ_TIMEOUT: Duration = Duration::from_millis(350);
const BRIDGE_CLASS: &str = "Windows.UI.Composition.DesktopWindowContentBridge";
const BUTTON_CLASS: &str = "Taskbar.TaskListButtonAutomationPeer";
static READ_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, Default)]
pub(crate) struct NativeAppOrder {
    buttons: Vec<NativeButton>,
}

#[derive(Clone, Debug)]
struct NativeButton {
    app_id: String,
    name: String,
    left: i32,
}

/// Reads Explorer's accessibility metadata without showing or activating either taskbar.
pub(crate) fn read() -> NativeAppOrder {
    let deadline = Instant::now() + READ_TIMEOUT;
    request()
        .and_then(|result| result.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok())
        .unwrap_or_default()
}

struct NativeOrderWorkerState {
    automation: IUIAutomation,
    condition: windows::Win32::UI::Accessibility::IUIAutomationCondition,
    cache: windows::Win32::UI::Accessibility::IUIAutomationCacheRequest,
}

unsafe fn init_native_order_worker_state() -> Option<NativeOrderWorkerState> {
    let automation =
        CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
    if let Ok(automation2) = automation.cast::<IUIAutomation2>() {
        let _ = automation2.SetConnectionTimeout(120);
        let _ = automation2.SetTransactionTimeout(180);
    }
    let condition = automation
        .CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from(BUTTON_CLASS))
        .ok()?;
    let cache = automation.CreateCacheRequest().ok()?;
    if cache.SetAutomationElementMode(AutomationElementMode_None).is_err()
        || [
            UIA_AutomationIdPropertyId,
            UIA_NamePropertyId,
            UIA_BoundingRectanglePropertyId,
        ]
        .into_iter()
        .any(|property| cache.AddProperty(property).is_err())
    {
        return None;
    }
    Some(NativeOrderWorkerState {
        automation,
        condition,
        cache,
    })
}

pub(super) fn request() -> Option<mpsc::Receiver<NativeAppOrder>> {
    use std::sync::OnceLock;
    if READ_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        return None;
    }
    static WORKER_TX: OnceLock<Option<mpsc::Sender<mpsc::SyncSender<NativeAppOrder>>>> =
        OnceLock::new();
    let worker_opt = WORKER_TX.get_or_init(|| {
        let (req_tx, req_rx) = mpsc::channel::<mpsc::SyncSender<NativeAppOrder>>();
        std::thread::Builder::new()
            .name("fluentbar-native-taskbar-order".into())
            .spawn(move || unsafe {
                let com_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                let mut uia_state: Option<NativeOrderWorkerState> = if com_ok {
                    init_native_order_worker_state()
                } else {
                    None
                };
                while let Ok(reply_tx) = req_rx.recv() {
                    struct ReadGuard;
                    impl Drop for ReadGuard {
                        fn drop(&mut self) {
                            READ_IN_FLIGHT.store(false, Ordering::Release);
                        }
                    }
                    let _guard = ReadGuard;
                    let deadline = Instant::now() + READ_TIMEOUT;
                    if com_ok && uia_state.is_none() {
                        uia_state = init_native_order_worker_state();
                    }
                    let order = if let Some(st) = uia_state.as_ref() {
                        read_explorer_order_with(st, deadline)
                    } else {
                        NativeAppOrder::default()
                    };
                    let _ = reply_tx.send(order);
                }
                drop(uia_state);
                if com_ok {
                    CoUninitialize();
                }
            })
            .ok()
            .map(|_| req_tx)
    });
    let Some(worker_tx) = worker_opt.as_ref() else {
        READ_IN_FLIGHT.store(false, Ordering::Release);
        return None;
    };
    let (tx, rx) = mpsc::sync_channel(1);
    if worker_tx.send(tx).is_err() {
        READ_IN_FLIGHT.store(false, Ordering::Release);
        return None;
    }
    Some(rx)
}

unsafe fn read_explorer_order_with(
    state: &NativeOrderWorkerState,
    deadline: Instant,
) -> NativeAppOrder {
    let Some(taskbar) = find_explorer_shell_tray() else {
        return NativeAppOrder::default();
    };
    let automation = &state.automation;
    let condition = &state.condition;
    let cache = &state.cache;

    unsafe extern "system" fn find_bridge(hwnd: HWND, data: LPARAM) -> BOOL {
        let mut name = [0u16; 96];
        let size = GetClassNameW(hwnd, &mut name);
        if size > 0 && name[..size as usize].iter().copied().eq(BRIDGE_CLASS.encode_utf16()) {
            let bridges = &mut *(data.0 as *mut Vec<HWND>);
            bridges.push(hwnd);
        }
        BOOL(1)
    }
    let mut bridges = Vec::<HWND>::new();
    let _ = EnumChildWindows(taskbar, Some(find_bridge), LPARAM(&mut bridges as *mut _ as isize));
    // Older taskbars may expose the same peer tree on the root instead of the XAML bridge.
    bridges.push(taskbar);
    for hwnd in bridges {
        if Instant::now() >= deadline {
            break;
        }
        let Ok(root) = automation.ElementFromHandle(hwnd) else { continue };
        let Ok(elements) = root.FindAllBuildCache(TreeScope_Descendants, condition, cache) else { continue };
        let len = elements.Length().unwrap_or(0).clamp(0, 256);
        let mut buttons = Vec::with_capacity(len as usize);
        for i in 0..len {
            let Ok(el) = elements.GetElement(i) else { continue };
            let Ok(bounds) = el.CachedBoundingRectangle() else { continue };
            if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
                continue;
            }
            let id = el.CachedAutomationId().map(|s| s.to_string()).unwrap_or_default();
            let app_id = id.strip_prefix("Appid:").unwrap_or(&id).trim().to_owned();
            let mut name = el.CachedName().map(|s| s.to_string()).unwrap_or_default();
            if name.is_empty() && !app_id.is_empty() && Instant::now() < deadline {
                name = apps_folder_name(&app_id).unwrap_or_default();
            }
            if !app_id.is_empty() || !name.is_empty() {
                buttons.push(NativeButton { app_id, name, left: bounds.left });
            }
        }
        if !buttons.is_empty() {
            buttons.sort_by_key(|button| button.left);
            return NativeAppOrder { buttons };
        }
    }
    NativeAppOrder::default()
}

unsafe fn apps_folder_name(app_id: &str) -> Option<String> {
    if app_id.contains(['\\', '/']) {
        return None;
    }
    let wide = to_wide(app_id);
    let item: IShellItem = SHCreateItemInKnownFolder(
        &FOLDERID_AppsFolder,
        KF_FLAG_DEFAULT,
        PCWSTR(wide.as_ptr()),
    ).ok()?;
    let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
    let value = name.to_string().ok();
    CoTaskMemFree(Some(name.0.cast()));
    value
}

impl NativeAppOrder {
    pub(super) fn apply_with_moves(&self, entries: &mut [TaskbarEntry], moves: &[AppOrderMove]) {
        self.apply(entries);
        for movement in moves {
            apply_move(entries, movement);
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.buttons.is_empty()
    }

    pub(crate) fn len(&self) -> usize {
        self.buttons.len()
    }

    /// Applies known native ranks, preserving the relative position of unmatched entries.
    pub(crate) fn apply(&self, entries: &mut [TaskbarEntry]) -> usize {
        if self.buttons.is_empty() {
            return 0;
        }
        let mut used_entries = vec![false; entries.len()];
        let mut matches = vec![None; self.buttons.len()];
        let strategies: [fn(&NativeButton, &TaskbarEntry) -> bool; 4] = [
            identity_match,
            basic_executable_match,
            hosted_window_title_match,
            display_name_match,
        ];
        for strategy in strategies {
            for (index, button) in self.buttons.iter().enumerate() {
                if matches[index].is_some() {
                    continue;
                }
                let mut candidates = entries.iter().enumerate().filter_map(|(i, entry)| {
                    (!used_entries[i] && strategy(button, entry)).then_some(i)
                });
                let match_pair = (candidates.next(), candidates.next());
                if let (Some(candidate), None) = match_pair {
                    used_entries[candidate] = true;
                    matches[index] = Some(candidate);
                }
            }
        }
        let ranks: HashMap<String, usize> = matches.into_iter().enumerate().filter_map(|(rank, candidate)| {
            candidate.map(|i| (entries[i].key.clone(), rank))
        }).collect();
        entries.sort_by_key(|entry| ranks.get(&entry.key).copied().unwrap_or(usize::MAX));
        ranks.len()
    }
}

fn apply_move(entries: &mut [TaskbarEntry], movement: &AppOrderMove) {
    let find = |key: &str| entries.iter().position(|entry| entry.key == key);
    let Some(from) = find(&movement.key) else { return };
    let destination = find(&movement.anchor)
        .map(|index| (index, movement.after_anchor))
        .or_else(|| {
            let index = find(movement.fallback_anchor.as_deref()?)?;
            Some((index, !movement.after_anchor))
        });
    let Some((anchor, after)) = destination else { return };
    if anchor == from {
        return;
    }
    let to = anchor + usize::from(after) - usize::from(from < anchor);
    if from < to {
        entries[from..=to].rotate_left(1);
    } else if to < from {
        entries[to..=from].rotate_right(1);
    }
}

fn identity_match(button: &NativeButton, entry: &TaskbarEntry) -> bool {
    let id = button.app_id.as_str();
    if id.is_empty() {
        return false;
    }
    let pin = entry.pinned.as_ref();
    if pin.and_then(|p| p.app_user_model_id.as_deref()).is_some_and(|app_id| app_id.eq_ignore_ascii_case(id))
        || entry.windows.iter().any(|w| w.app_user_model_id.as_deref().is_some_and(|app_id| app_id.eq_ignore_ascii_case(id)))
        || entry.key.split_once("::aumid::").is_some_and(|(_, app_id)| app_id.eq_ignore_ascii_case(id))
    {
        return true;
    }
    if id.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        return pin.is_some_and(|p| p.id == "file explorer") || entry.key == "explorer.exe";
    }
    if id.eq_ignore_ascii_case("Chrome") && entry.key == "chrome.exe::profile::default" {
        return true;
    }
    if !id.contains(['\\', '/']) {
        return false;
    }
    let path = id.replace('/', "\\");
    let same_path = |candidate: &str| candidate.replace('/', "\\").eq_ignore_ascii_case(&path);
    pin.is_some_and(|p| same_path(&p.target_exe))
        || entry.windows.iter().any(|w| same_path(&w.exe_path))
}

fn basic_executable_match(button: &NativeButton, entry: &TaskbarEntry) -> bool {
    let id = button.app_id.as_str();
    let base = base_exe_of_key(&entry.key);
    if id.ends_with(".exe") || id.to_ascii_lowercase().ends_with(".exe") {
        return exe_key(id) == base;
    }
    if id.split_once('.').is_some_and(|(family, _)| family.eq_ignore_ascii_case("Chrome")) {
        return base == "chrome.exe";
    }
    if id.contains(['.', '!', ':', '\\', '/']) {
        return false;
    }
    Path::new(base).file_stem().and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(id))
}

fn hosted_window_title_match(button: &NativeButton, entry: &TaskbarEntry) -> bool {
    let native_exe = Path::new(&button.app_id);
    if !native_exe.is_absolute()
        || !native_exe.extension().and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return false;
    }
    let Some(parent) = native_exe.parent().filter(|dir| dir.file_name().is_some()) else {
        return false;
    };
    let directory = parent.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    let native_title = normalized_name(&button.name);
    if native_title.is_empty() {
        return false;
    }
    entry.windows.iter().any(|window| {
        let path = window.exe_path.replace('/', "\\").to_ascii_lowercase();
        let same_installation = path.strip_prefix(&directory)
            .is_some_and(|remainder| remainder.starts_with('\\'));
        let title = normalized_name(&window.title);
        let title_prefix = window.title.split_once(" - ").map(|(prefix, _)| normalized_name(prefix));
        same_installation && (title == native_title || title_prefix.as_deref() == Some(native_title.as_str()))
    })
}

fn display_name_match(button: &NativeButton, entry: &TaskbarEntry) -> bool {
    let native_name = normalized_name(&button.name);
    !native_name.is_empty() && (native_name == normalized_name(&entry.label)
        || native_name == normalized_name(base_exe_of_key(&entry.key).trim_end_matches(".exe"))
        || entry.windows.iter().any(|window| native_name == normalized_name(&window.exe_name)))
}

fn normalized_name(value: &str) -> String {
    let label = value.trim();
    let title = match label.rsplit_once(" - ") {
        Some((title, status)) if status.to_ascii_lowercase().contains("running window")
            || status.contains("运行窗口") => title,
        _ => label.trim_end_matches(" 已固定").trim_end_matches(" Pinned"),
    };
    let title = title.trim();
    let title = if title.ends_with([')', '）']) {
        title.split_once(['(', '（']).map_or(title, |(base, _)| base).trim()
    } else {
        title
    };
    title.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, label: &str) -> TaskbarEntry {
        TaskbarEntry {
            key: key.to_owned(),
            label: label.to_owned(),
            pinned: None,
            windows: Vec::new(),
            icon_source: String::new(),
            icon_hwnd: 0,
            any_active: false,
            any_flashing: false,
        }
    }

    fn button(app_id: &str, name: &str, left: i32) -> NativeButton {
        NativeButton { app_id: app_id.to_owned(), name: name.to_owned(), left }
    }

    #[test]
    fn native_order_uses_stable_ids_and_then_unique_names() {
        let mut entries = vec![
            entry("extra.exe", "Unmatched"),
            entry("qq.exe", "QQ"),
            entry("chrome.exe::userdata::custom", "Google Chrome"),
            entry("chrome.exe::profile::default", "Google Chrome"),
            entry("extra2.exe", "Other unmatched"),
        ];
        let order = NativeAppOrder { buttons: vec![
            button("Chrome", "Google Chrome - 1 个运行窗口 已固定", 0),
            button("QQ", "QQ - 1 个运行窗口", 100),
            button("Chrome.galt06.Default", "Google Chrome - 1 个运行窗口", 200),
        ] };
        order.apply(&mut entries);
        assert_eq!(entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), [
            "chrome.exe::profile::default", "qq.exe", "chrome.exe::userdata::custom", "extra.exe", "extra2.exe",
        ]);
    }

    #[test]
    fn native_order_does_not_guess_which_duplicate_browser_to_rank() {
        let mut entries = vec![
            entry("qq.exe", "QQ"),
            entry("chrome.exe::userdata::one", "Google Chrome"),
            entry("chrome.exe::userdata::two", "Google Chrome"),
        ];
        let order = NativeAppOrder { buttons: vec![
            button("Chrome.galt06.Default", "Google Chrome - 1 个运行窗口", 0),
            button("QQ", "QQ - 1 个运行窗口", 100),
        ] };
        order.apply(&mut entries);
        assert_eq!(entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), [
            "qq.exe", "chrome.exe::userdata::one", "chrome.exe::userdata::two",
        ]);
    }

    #[test]
    fn a_completed_drag_survives_a_native_refresh_and_a_missing_anchor() {
        let order = NativeAppOrder { buttons: vec![
            button("a.exe", "A", 0),
            button("new.exe", "New", 100),
            button("b.exe", "B", 200),
            button("c.exe", "C", 300),
        ] };
        let movement = AppOrderMove {
            key: "a.exe".into(),
            anchor: "b.exe".into(),
            fallback_anchor: Some("c.exe".into()),
            after_anchor: true,
        };
        let mut entries = vec![entry("c.exe", "C"), entry("a.exe", "A"), entry("b.exe", "B"), entry("new.exe", "New")];
        order.apply_with_moves(&mut entries, std::slice::from_ref(&movement));
        assert_eq!(entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), [
            "new.exe", "b.exe", "a.exe", "c.exe",
        ]);

        entries.retain(|entry| entry.key != "b.exe");
        order.apply_with_moves(&mut entries, &[movement]);
        assert_eq!(entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), [
            "new.exe", "a.exe", "c.exe",
        ]);
    }

    #[test]
    fn native_order_matches_a_hosted_window_with_the_same_installation_and_title() {
        let hosted = |key, label, exe_path: &str, title: &str| {
            let mut entry = entry(key, label);
            entry.windows.push(super::super::LiveWindow {
                hwnd: 0,
                pid: 0,
                process_image: exe_path.to_owned(),
                process_creation_time: 0,
                title: title.to_owned(),
                exe_path: exe_path.to_owned(),
                exe_name: label.to_owned(),
                app_user_model_id: None,
                monitor_handle: 0,
                is_active: false,
                is_flashing: false,
            });
            entry
        };
        let mut entries = vec![
            hosted("unrelated.exe", "Unrelated", r"D:\Programs\WeGameOther\unrelated.exe", "WeGame"),
            hosted("updater.exe", "Updater", r"D:\Programs\WeGame\helpers\updater.exe", "Updater"),
            entry("qq.exe", "QQ"),
            hosted("browser.exe", "WeGame WebHelper", r"D:\Programs\WeGame\qbblinktrial\browser.exe", "WeGame"),
        ];
        let order = NativeAppOrder { buttons: vec![
            button(r"D:\Programs\WeGame\wegame.exe", "WeGame - 1 个运行窗口", 0),
            button("QQ", "QQ - 1 个运行窗口", 100),
        ] };
        assert_eq!(order.apply(&mut entries), 2);
        assert_eq!(entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), [
            "browser.exe", "qq.exe", "unrelated.exe", "updater.exe",
        ]);
    }
}
