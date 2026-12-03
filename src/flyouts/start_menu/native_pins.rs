use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    FOLDERID_AppsFolder, IShellItem, SHCreateItemFromParsingName, SHCreateItemInKnownFolder,
    KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::config::StartShortcut;
use crate::native::{to_wide, WM_APP_START_PINS_UPDATED};

const EXPORT_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$path = $env:BATTEN_START_LAYOUT_EXPORT
try {
    Export-StartLayout -Path $path
    [IO.File]::WriteAllText($env:BATTEN_START_LAYOUT_RESULT, [IO.File]::ReadAllText($path))
} finally {
    [IO.File]::Delete($path)
}
"#;

const REFRESH_COOLDOWN: Duration = Duration::from_secs(30);
const EXPORT_BACKOFF: Duration = Duration::from_secs(300);
const EXPORT_TIMEOUT: Duration = Duration::from_secs(7);

pub(super) struct NativeStartPins {
    request: mpsc::SyncSender<()>,
    snapshot: Arc<Mutex<Option<Vec<StartShortcut>>>>,
    alive: Arc<AtomicBool>,
}

impl NativeStartPins {
    pub fn new(hwnd: HWND) -> Self {
        let (request, pending) = mpsc::sync_channel(1);
        let snapshot = Arc::new(Mutex::new(None));
        let shared = Arc::clone(&snapshot);
        let alive = Arc::new(AtomicBool::new(true));
        let worker_alive = Arc::clone(&alive);
        let window = hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("start-pins".into())
            .spawn(move || {
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                let mut exported_mtime = None;
                let mut retry_after = Instant::now();
                while worker_alive.load(Ordering::Acquire) && pending.recv().is_ok() {
                    if !worker_alive.load(Ordering::Acquire) || Instant::now() < retry_after {
                        continue;
                    }
                    let mtime = start_layout_mtime();
                    if mtime.is_some() && mtime == exported_mtime {
                        continue;
                    }
                    let pins = export_pins(&worker_alive);
                    if pins.is_some() {
                        exported_mtime = mtime;
                    }
                    let cooldown = if pins.is_none() || mtime.is_none() {
                        EXPORT_BACKOFF
                    } else {
                        REFRESH_COOLDOWN
                    };
                    retry_after = Instant::now() + cooldown;
                    let (Some(pins), Ok(mut latest)) = (pins, shared.lock()) else {
                        continue;
                    };
                    if !worker_alive.load(Ordering::Acquire) || latest.as_ref() == Some(&pins) {
                        continue;
                    }
                    *latest = Some(pins);
                    unsafe {
                        let _ = PostMessageW(
                            HWND(window as *mut _),
                            WM_APP_START_PINS_UPDATED,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                if com {
                    unsafe { CoUninitialize() };
                }
            });
        Self { request, snapshot, alive }
    }

    pub fn refresh(&self) {
        let _ = self.request.try_send(());
    }

    pub fn snapshot(&self) -> Option<Vec<StartShortcut>> {
        self.snapshot.lock().ok()?.clone()
    }

    pub fn shared_snapshot(&self) -> super::StartPinSnapshot {
        Arc::clone(&self.snapshot)
    }
}

impl Drop for NativeStartPins {
    fn drop(&mut self) {
        // Serialize teardown with the worker's final liveness check and post.
        let _snapshot = self.snapshot.lock();
        self.alive.store(false, Ordering::Release);
    }
}

fn start_layout_mtime() -> Option<SystemTime> {
    let packages = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages");
    fs::read_dir(packages)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("Microsoft.Windows.StartMenuExperienceHost_")
        })
        .filter_map(|entry| {
            fs::metadata(entry.path().join("LocalState/start2.bin"))
                .ok()?
                .modified()
                .ok()
        })
        .max()
}

struct ExportDirectory(PathBuf);

impl ExportDirectory {
    fn new() -> Option<Self> {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        let temp = std::env::temp_dir();
        for _ in 0..16 {
            let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
            let path = temp.join(format!("batten-start-{}-{serial}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Some(Self(path)),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return None,
            }
        }
        None
    }
}

impl Drop for ExportDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("layout.json"));
        let _ = fs::remove_file(self.0.join("result.json"));
        let _ = fs::remove_dir(&self.0);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartLayout {
    pinned_list: Vec<StartPin>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartPin {
    desktop_app_link: Option<String>,
    #[serde(alias = "packagedAppID")]
    packaged_app_id: Option<String>,
    #[serde(alias = "desktopAppID")]
    desktop_app_id: Option<String>,
}

fn pin_paths(json: &str) -> Option<Vec<String>> {
    let layout: StartLayout = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    Some(
        layout
            .pinned_list
            .into_iter()
            .filter_map(|pin| {
                if let Some(link) = pin.desktop_app_link.filter(|s| !s.is_empty()) {
                    return Some(crate::taskbar::expand_env_vars(&link));
                }
                let id = pin
                    .packaged_app_id
                    .or(pin.desktop_app_id)
                    .filter(|s| !s.is_empty())?;
                Some(format!("appsfolder:{id}"))
            })
            .collect(),
    )
}

fn export_layout_json(alive: &AtomicBool) -> Option<String> {
    let powershell = PathBuf::from(std::env::var_os("SystemRoot")?)
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let temp = ExportDirectory::new()?;
    let result = temp.0.join("result.json");
    let mut child = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", EXPORT_SCRIPT])
        .env("BATTEN_START_LAYOUT_EXPORT", temp.0.join("layout.json"))
        .env("BATTEN_START_LAYOUT_RESULT", &result)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if alive.load(Ordering::Acquire) && started.elapsed() < EXPORT_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    fs::read_to_string(result).ok()
}

fn export_pins(alive: &AtomicBool) -> Option<Vec<StartShortcut>> {
    let json = export_layout_json(alive)?;
    Some(
        pin_paths(&json)?
            .into_iter()
            .map(|path| {
                let name = shell_item(&path)
                    .and_then(|item| unsafe {
                        let raw = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
                        let name = raw.to_string().ok();
                        CoTaskMemFree(Some(raw.0.cast()));
                        name
                    })
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| {
                        let tail = path.strip_prefix("appsfolder:").unwrap_or(&path);
                        Path::new(tail)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(tail)
                            .to_owned()
                    });
                StartShortcut { name, path }
            })
            .collect(),
    )
}

fn shell_item(path: &str) -> Option<IShellItem> {
    unsafe {
        if let Some(id) = path.strip_prefix("appsfolder:") {
            let wide = to_wide(id);
            SHCreateItemInKnownFolder(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, PCWSTR(wide.as_ptr()))
                .ok()
        } else {
            let wide = to_wide(path);
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()
        }
    }
}

pub(crate) fn pin_path_key(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_pins_keep_export_order_and_distinguish_empty_from_errors() {
        let json = r#"{"pinnedList":[{"packagedAppId":"Example!App"},{"desktopAppLink":"C:\\Menu\\Example.lnk"},{"desktopAppID":"Example.Desktop"},{"secondaryTile":{"tileId":"unknown"}}]}"#;
        assert_eq!(
            pin_paths(json).unwrap(),
            [
                "appsfolder:Example!App",
                r"C:\Menu\Example.lnk",
                "appsfolder:Example.Desktop"
            ]
        );
        assert_eq!(pin_paths(r#"{"pinnedList":[]}"#), Some(vec![]));
        assert_eq!(pin_paths("{}"), None);
        assert_eq!(pin_paths("<LayoutModificationTemplate/>"), None);
    }
}
