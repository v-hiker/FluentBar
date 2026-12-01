use super::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFOEXW};
use windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentInfo {
    pub id: String,
    pub name: String,
    pub monitor: String,
    pub enabled: bool,
    pub status: ComponentStatus,
    pub instances: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentStatus {
    Hosted,
    Positioned,
    Explorer,
    Independent,
    Disabled,
    Offline,
    OtherDisplay,
    Waiting,
    NoRecipient,
    ReattachIgnored,
    AccessDenied,
    DpiMismatch,
    ParentMismatch,
    OwnerUnavailable,
    Failed(&'static str, i32),
}

impl ComponentStatus {
    fn priority(&self) -> u8 {
        use ComponentStatus::*;
        match self {
            Failed(..) | AccessDenied | DpiMismatch | ParentMismatch | OwnerUnavailable => 3,
            ReattachIgnored | OtherDisplay | NoRecipient | Waiting => 2,
            _ => 1,
        }
    }
    pub fn label(&self, zh: bool) -> String {
        use ComponentStatus::*;
        let (cn, en) = match self {
            Hosted => ("已挂载到 Batten", "Hosted by Batten"),
            Positioned => ("由 Batten 排列", "Positioned by Batten"),
            Explorer => ("挂载到 Windows 任务栏", "Hosted by the Windows taskbar"),
            Independent => ("独立窗口", "Independent window"),
            Disabled => ("Batten 管理已禁用", "Management disabled"),
            Offline => ("当前未检测到窗口", "Window not detected"),
            OtherDisplay => (
                "当前显示器没有组件宿主",
                "No component host on this display",
            ),
            Waiting => (
                "等待组件切换到 Batten",
                "Waiting for the component to attach",
            ),
            NoRecipient => (
                "该进程没有收到重新挂载通知的窗口",
                "No window received the reattach notification",
            ),
            ReattachIgnored => (
                "已发送重新挂载通知，组件仍在 Windows 任务栏",
                "Reattach notification sent; the component remains on the Windows taskbar",
            ),
            AccessDenied => (
                "Windows 拒绝发送重新挂载通知",
                "Windows denied the reattach notification",
            ),
            DpiMismatch => (
                "组件与目标宿主的 DPI 感知模式不同",
                "The component and host have different DPI awareness modes",
            ),
            ParentMismatch => ("未找到匹配的原生父窗口", "No matching native parent window"),
            OwnerUnavailable => (
                "无法确认窗口所属的应用",
                "Window owner could not be identified",
            ),
            Failed(op, hr) => {
                let message = windows::core::HRESULT(*hr).message();
                return format!("{op} · 0x{:08X} · {}", *hr as u32, message.trim());
            }
        };
        if zh { cn } else { en }.to_owned()
    }
}

pub(super) fn monitor_info(hwnd: HWND) -> (String, RECT) {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of_val(&info) as u32;
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
            return (String::new(), RECT::default());
        }
    }
    let end = info
        .szDevice
        .iter()
        .position(|&v| v == 0)
        .unwrap_or(info.szDevice.len());
    (
        String::from_utf16_lossy(&info.szDevice[..end]),
        info.monitorInfo.rcMonitor,
    )
}

// The monitor, executable and window class survive restarts. Windows filenames and
// display device names cannot contain '|'. The class is the unrestricted final field.
fn make_id(display: &str, exe: &str, class: &str) -> String {
    format!("{display}|{exe}|{class}").to_ascii_lowercase()
}

pub(super) fn identity(hwnd: HWND) -> String {
    let class = unsafe { window_class_name(hwnd) };
    let exe = window_exe_name(hwnd).unwrap_or_default();
    make_id(&monitor_info(hwnd).0, &exe, &class)
}

fn info_from_id(id: &str, enabled: bool, status: ComponentStatus) -> ComponentInfo {
    let mut parts = id.splitn(3, '|');
    let monitor = parts.next().unwrap_or_default().to_ascii_uppercase();
    let exe = parts.next().unwrap_or_default();
    let class = parts.next().unwrap_or_default();
    let name = match (exe, class) {
        ("argus.exe" | "argus-admin.exe", "argustaskbarmonitor") => "Argus".to_owned(),
        ("trafficmonitor.exe", _) => "TrafficMonitor".to_owned(),
        ("litemonitor.exe", _) => "LiteMonitor".to_owned(),
        ("xmeters.exe", _) => "XMeters".to_owned(),
        ("sysgauge.exe", _) => "SysGauge".to_owned(),
        ("mspcmanager.exe", _) => "Microsoft PC Manager".to_owned(),
        ("", _) => class.to_owned(),
        (_, "") => exe.to_owned(),
        _ => format!("{exe} ({class})"),
    };
    ComponentInfo {
        id: id.to_owned(),
        name,
        monitor,
        enabled,
        status,
        instances: 0,
    }
}

#[derive(Clone)]
pub(super) struct FloatPlacement {
    pub id: String,
    pub pid: u32,
    rect: RECT,
    topmost: bool,
}

pub(super) struct ReleasedChild {
    child: HWND,
    pid: u32,
    proxy_parent: HWND,
    native_parent: HWND,
    id: String,
}

fn move_child(hwnd: HWND, from: HWND, to: HWND) -> Result<(), ComponentStatus> {
    unsafe {
        if GetParent(hwnd).ok() != Some(from) {
            return Err(ComponentStatus::ParentMismatch);
        }
        if !AreDpiAwarenessContextsEqual(
            GetWindowDpiAwarenessContext(hwnd),
            GetWindowDpiAwarenessContext(to),
        )
        .as_bool()
        {
            return Err(ComponentStatus::DpiMismatch);
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect)
            .map_err(|e| ComponentStatus::Failed("GetWindowRect", e.code().0))?;
        let mut point = POINT {
            x: rect.left,
            y: rect.top,
        };
        if !ScreenToClient(from, &mut point).as_bool() {
            return Err(ComponentStatus::Failed(
                "ScreenToClient",
                windows::core::Error::from_win32().code().0,
            ));
        }
        let result = SetParent(hwnd, to);
        if GetParent(hwnd).ok() != Some(to) {
            return Err(ComponentStatus::Failed(
                "SetParent",
                result.err().map_or(E_FAIL.0, |e| e.code().0),
            ));
        }
        let _ = SetWindowPos(
            hwnd,
            HWND_TOP,
            point.x,
            point.y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS,
        );
        Ok(())
    }
}

impl ReleasedChild {
    pub fn release(
        d: TaskbarDrawing,
        proxy: HWND,
        native_roots: &[HWND],
        id: String,
    ) -> Result<Self, ComponentStatus> {
        let child = HWND(d.hwnd as *mut _);
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(child, Some(&mut pid));
        }
        if pid == 0
            || pid != d.owner_pid
            || !unsafe { windows::Win32::UI::WindowsAndMessaging::IsChild(proxy, child).as_bool() }
        {
            return Err(ComponentStatus::OwnerUnavailable);
        }
        let parent = unsafe { GetParent(child) }.map_err(|_| ComponentStatus::ParentMismatch)?;
        let monitor = unsafe { MonitorFromWindow(proxy, MONITOR_DEFAULTTONEAREST) };
        let root = native_roots
            .iter()
            .copied()
            .find(|h| unsafe { MonitorFromWindow(*h, MONITOR_DEFAULTTONEAREST) == monitor })
            .ok_or(ComponentStatus::ParentMismatch)?;
        // A child of a nested shell container must return to its equivalent container.
        let native_parent = if parent == proxy {
            root
        } else {
            let class = to_wide(&unsafe { window_class_name(parent) });
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::FindWindowExW(
                    root,
                    None,
                    PCWSTR(class.as_ptr()),
                    PCWSTR::null(),
                )
            }
            .map_err(|_| ComponentStatus::ParentMismatch)?
        };
        move_child(child, parent, native_parent)?;
        Ok(Self {
            child,
            pid: d.owner_pid,
            proxy_parent: parent,
            native_parent,
            id,
        })
    }

    pub fn resume_if_enabled(
        &self,
        disabled: &BTreeSet<String>,
        proxy: HWND,
    ) -> Result<bool, ComponentStatus> {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(self.child, Some(&mut pid));
            if pid != self.pid
                || GetParent(self.child).ok() != Some(self.native_parent)
                || identity(self.child) != self.id
            {
                return Ok(true);
            }
            if disabled.contains(&self.id) {
                return Ok(false);
            }
            if self.proxy_parent != proxy
                && !windows::Win32::UI::WindowsAndMessaging::IsChild(proxy, self.proxy_parent)
                    .as_bool()
            {
                return Ok(true);
            }
            move_child(self.child, self.native_parent, self.proxy_parent)?;
        }
        Ok(true)
    }
}

impl FloatPlacement {
    pub fn capture(hwnd: HWND, rect: RECT) -> Self {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            Self {
                id: identity(hwnd),
                pid,
                rect,
                topmost: GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0,
            }
        }
    }

    pub fn restore(&self, hwnd: HWND) -> Result<(), ComponentStatus> {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid != self.pid || identity(hwnd) != self.id {
                return Ok(());
            }
            let rc = self.rect;
            SetWindowPos(
                hwnd,
                if self.topmost {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                },
                rc.left,
                rc.top,
                rc.right - rc.left,
                rc.bottom - rc.top,
                SWP_NOACTIVATE,
            )
            .map_err(|e| ComponentStatus::Failed("SetWindowPos", e.code().0))
        }
    }
}

pub(super) fn floating_candidates(edge: BarEdge, explorer_pid: u32) -> Vec<(HWND, RECT)> {
    struct Scan {
        own_pid: u32,
        explorer_pid: u32,
        edge: BarEdge,
        found: Vec<(HWND, RECT)>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let scan = &mut *(lp.0 as *mut Scan);
        let Some(rc) = is_effectively_visible(hwnd, false) else {
            return BOOL(1);
        };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == scan.own_pid || pid == scan.explorer_pid || GetParent(hwnd).is_ok() {
            return BOOL(1);
        }
        let class = window_class_name(hwnd);
        let exe = window_exe_name(hwnd).unwrap_or_default();
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if is_adoptable_top_level_monitor(&class, &exe, style, rc, monitor_info(hwnd).1, scan.edge)
        {
            scan.found.push((hwnd, rc));
        }
        BOOL(1)
    }
    let mut scan = Scan {
        own_pid: std::process::id(),
        explorer_pid,
        edge,
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut scan as *mut _ as isize));
    }
    scan.found
}

pub(super) fn inventory(
    host: &PluginHostManager,
    proxy: Option<HWND>,
    edge: BarEdge,
) -> Vec<ComponentInfo> {
    let mut rows = std::collections::BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut observe = |hwnd: HWND, inferred: ComponentStatus| {
        if !seen.insert(hwnd.0 as isize) {
            return;
        }
        let id = identity(hwnd);
        let enabled = !host.disabled.contains(&id);
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        let status = host
            .issues
            .get(&(hwnd.0 as isize, pid))
            .cloned()
            .unwrap_or_else(|| {
                if !enabled {
                    ComponentStatus::Disabled
                } else {
                    inferred
                }
            });
        let row = rows
            .entry(id.clone())
            .or_insert_with(|| info_from_id(&id, enabled, status.clone()));
        if status.priority() > row.status.priority() {
            row.status = status;
        }
        row.instances += 1;
    };
    if let Some(root) = proxy {
        for d in attached_drawings(root) {
            observe(HWND(d.hwnd as *mut _), ComponentStatus::Hosted);
        }
    }
    for root in find_native_taskbars() {
        let other_monitor = proxy.is_some_and(|p| unsafe {
            MonitorFromWindow(p, MONITOR_DEFAULTTONEAREST)
                != MonitorFromWindow(root, MONITOR_DEFAULTTONEAREST)
        });
        for d in attached_drawings(root) {
            let status = if proxy.is_none() {
                ComponentStatus::Explorer
            } else if other_monitor {
                ComponentStatus::OtherDisplay
            } else {
                host.delivery
                    .get(&d.owner_pid)
                    .cloned()
                    .unwrap_or(ComponentStatus::Waiting)
            };
            observe(HWND(d.hwnd as *mut _), status);
        }
    }
    for p in host.adopted.values().filter(|p| !p.attached_to_proxy) {
        let hwnd = HWND(p.hwnd as *mut _);
        if unsafe { IsWindow(hwnd).as_bool() } {
            observe(hwnd, ComponentStatus::Positioned);
        }
    }
    for (hwnd, _) in floating_candidates(edge, host.explorer_pid) {
        let status = if proxy.is_some_and(|p| unsafe {
            MonitorFromWindow(p, MONITOR_DEFAULTTONEAREST)
                != MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
        }) {
            ComponentStatus::OtherDisplay
        } else {
            ComponentStatus::Independent
        };
        observe(hwnd, status);
    }
    for id in &host.disabled {
        rows.entry(id.clone())
            .or_insert_with(|| info_from_id(id, false, ComponentStatus::Offline));
    }
    rows.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn component_identity_separates_monitors_and_survives_process_restarts() {
        let id = make_id(r"\\.\DISPLAY2", "Argus.exe", "ArgusTaskbarMonitor");
        assert_eq!(
            id,
            make_id(r"\\.\display2", "argus.EXE", "ARGUSTASKBARMONITOR")
        );
        assert_ne!(
            id,
            make_id(r"\\.\DISPLAY1", "Argus.exe", "ArgusTaskbarMonitor")
        );
        let offline = info_from_id(&id, false, ComponentStatus::Offline);
        assert_eq!(offline.name, "Argus");
        assert_eq!(offline.monitor, r"\\.\DISPLAY2");
        assert!(!offline.enabled);
    }

    #[test]
    fn disabling_and_enabling_a_proxy_child_restores_the_verified_parent() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{WINDOW_EX_STYLE, WS_POPUP};
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
        unsafe {
            let create = |parent: Option<HWND>| {
                TestWindow(
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        w!("STATIC"),
                        PCWSTR::null(),
                        if parent.is_some() { WS_CHILD } else { WS_POPUP },
                        10,
                        10,
                        40,
                        25,
                        parent.unwrap_or_default(),
                        None,
                        None,
                        None,
                    )
                    .unwrap(),
                )
            };
            let explorer = create(None);
            let proxy = create(None);
            let child = create(Some(proxy.0));
            let id = identity(child.0);
            let d = TaskbarDrawing {
                hwnd: child.0 .0 as isize,
                rect: RECT::default(),
                owner_pid: std::process::id(),
            };
            assert!(matches!(
                ReleasedChild::release(d, proxy.0, &[], id.clone()),
                Err(ComponentStatus::ParentMismatch)
            ));
            assert_eq!(GetParent(child.0).unwrap(), proxy.0);
            let detached = ReleasedChild::release(d, proxy.0, &[explorer.0], id.clone()).unwrap();
            assert_eq!(GetParent(child.0).unwrap(), explorer.0);
            assert!(!detached
                .resume_if_enabled(&BTreeSet::from([id]), proxy.0)
                .unwrap());
            assert!(detached
                .resume_if_enabled(&BTreeSet::new(), proxy.0)
                .unwrap());
            assert_eq!(GetParent(child.0).unwrap(), proxy.0);
        }
    }
}
