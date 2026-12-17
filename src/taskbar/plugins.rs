use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, COLORREF, E_FAIL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    MonitorFromWindow, ScreenToClient, ValidateRect, HMONITOR, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AreDpiAwarenessContextsEqual, GetWindowDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumChildWindows, EnumWindows, FindWindowW,
    GetClassNameW, GetLayeredWindowAttributes,
    GetParent, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, RegisterClassW, SetParent, SetWindowPos, GWL_EXSTYLE, GWL_STYLE,
    HTTRANSPARENT, HWND_TOP, HWND_TOPMOST, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_ERASEBKGND, WM_NCHITTEST,
    WM_PAINT, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_LAYERED, WS_EX_NOPARENTNOTIFY,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_VISIBLE,
};

use crate::config::BarEdge;
use crate::native::{find_explorer_shell_tray, find_native_taskbars, to_wide, window_exe_name, MonitorDesc};

use super::argus_popup::MonitorFlyoutWatch;
mod components;
pub use components::{ComponentInfo, ComponentStatus};
use components::{FloatPlacement, ReleasedChild};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskbarDrawing {
    pub hwnd: isize,
    pub rect: RECT,
    owner_pid: u32,
}

pub(crate) fn rects_overlap(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Foreign child windows own their pixels and mouse input even when their taskbar parent is hidden.
pub(crate) fn attached_drawings(root: HWND) -> Vec<TaskbarDrawing> {
    struct Scan {
        root_pid: u32,
        own_pid: u32,
        band: RECT,
        results: Vec<TaskbarDrawing>,
    }

    unsafe extern "system" fn scan_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let scan = &mut *(lparam.0 as *mut Scan);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == scan.root_pid || pid == scan.own_pid {
            return BOOL(1);
        }
        let mut parent_pid = 0;
        if let Ok(parent) = GetParent(hwnd) {
            GetWindowThreadProcessId(parent, Some(&mut parent_pid));
        }
        if parent_pid == pid {
            return BOOL(1);
        }
        if let Some(rect) = drawing_rect(hwnd, true) {
            if rect.right - rect.left >= 6 && rect.bottom - rect.top >= 6 && rects_overlap(rect, scan.band) {
                scan.results.push(TaskbarDrawing {
                    hwnd: hwnd.0 as isize,
                    rect,
                    owner_pid: pid,
                });
            }
        }
        BOOL(1)
    }

    unsafe {
        let mut band = RECT::default();
        if GetWindowRect(root, &mut band).is_err() {
            return Vec::new();
        }
        let mut root_pid = 0;
        GetWindowThreadProcessId(root, Some(&mut root_pid));
        let mut scan = Scan {
            root_pid,
            own_pid: windows::Win32::System::Threading::GetCurrentProcessId(),
            band,
            results: Vec::new(),
        };
        let _ = EnumChildWindows(root, Some(scan_child), LPARAM((&mut scan as *mut Scan) as isize));
        scan.results
    }
}

pub(crate) fn is_adoptable_top_level_monitor(
    class_name: &str,
    exe_name: &str,
    ex_style: u32,
    rc: RECT,
    mon_bounds: RECT,
    edge: BarEdge,
) -> bool {
    if (ex_style & WS_EX_TRANSPARENT.0) != 0 {
        return false;
    }
    let class_l = class_name.to_ascii_lowercase();
    let exe_l = exe_name.to_ascii_lowercase();
    if class_l == "argustaskbarmonitor"
        || class_l.contains("argustaskbar")
        || exe_l.contains("argus")
    {
        return false;
    }
    if class_l.contains("shell_")
        || class_l.contains("tooltips")
        || class_l.contains("tooltip")
        || class_l.contains("ime")
        || class_l.contains("batten")
        || class_l.contains("cicero")
        || class_l.contains("progman")
        || class_l.contains("workerw")
        || class_l.contains("popup")
        || class_l.contains("xaml")
        || class_l.contains("chrome_widgetwin")
        || class_l.starts_with("qt")
        || class_l.starts_with("hwndwrapper")
        || class_name == "#32768"
    {
        return false;
    }

    let is_known = class_l.contains("trafficmonitor")
        || class_l.contains("litemonitor")
        || class_l.contains("taskbarmonitor")
        || class_l.contains("xmeters")
        || class_l.contains("sysgauge")
        || exe_l.contains("trafficmonitor")
        || exe_l.contains("litemonitor")
        || exe_l.contains("xmeters")
        || exe_l.contains("sysgauge")
        || ((class_l.contains("mspcmanager") || exe_l.contains("mspcmanager"))
            && (class_l.contains("toolbar")
                || class_l.contains("taskbar")
                || class_l.contains("floatbar")));
    if !is_known {
        return false;
    }

    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if !(24..=1200).contains(&w) || !(14..=120).contains(&h) {
        return false;
    }
    if rc.left < mon_bounds.left || rc.right > mon_bounds.right {
        return false;
    }
    match edge {
        BarEdge::Bottom => {
            rc.bottom >= mon_bounds.bottom - 12
                && rc.bottom <= mon_bounds.bottom + 8
                && rc.top >= mon_bounds.bottom - 140
        }
        BarEdge::Top => {
            rc.top <= mon_bounds.top + 12
                && rc.top >= mon_bounds.top - 8
                && rc.bottom <= mon_bounds.top + 140
        }
        BarEdge::Left => {
            rc.left <= mon_bounds.left + 12
                && rc.left >= mon_bounds.left - 8
                && rc.right <= mon_bounds.left + 160
        }
        BarEdge::Right => {
            rc.right >= mon_bounds.right - 12
                && rc.right <= mon_bounds.right + 8
                && rc.left >= mon_bounds.right - 160
        }
    }
}

pub(crate) fn native_attached_drawings() -> Vec<TaskbarDrawing> {
    find_native_taskbars().into_iter().flat_map(attached_drawings).collect()
}

unsafe fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut _ as *mut _,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
}

unsafe fn drawing_rect(hwnd: HWND, allow_hidden_parent: bool) -> Option<RECT> {
    if !IsWindow(hwnd).as_bool() || is_window_cloaked(hwnd) {
        return None;
    }
    if allow_hidden_parent {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if (style & WS_VISIBLE.0) == 0 {
            return None;
        }
    } else if !IsWindowVisible(hwnd).as_bool() {
        return None;
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if (ex & WS_EX_LAYERED.0) != 0 {
        let mut key = COLORREF(0);
        let mut alpha = 255u8;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        if GetLayeredWindowAttributes(hwnd, Some(&mut key), Some(&mut alpha), Some(&mut flags)).is_ok()
            && (flags.0 & LWA_ALPHA.0) != 0
            && alpha == 0
        {
            return None;
        }
    }
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        return None;
    }
    (rc.left < rc.right && rc.top < rc.bottom).then_some(rc)
}

unsafe fn is_effectively_visible(hwnd: HWND, allow_hidden_parent: bool) -> Option<RECT> {
    drawing_rect(hwnd, allow_hidden_parent)
        .filter(|rc| (24..=1600).contains(&(rc.right - rc.left)) && (14..=180).contains(&(rc.bottom - rc.top)))
}

unsafe fn window_class_name(hwnd: HWND) -> String {
    let mut cls = [0u16; 96];
    let len = GetClassNameW(hwnd, &mut cls);
    String::from_utf16_lossy(&cls[..len as usize])
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskbarDrawingStatus {
    pub native: usize,
    pub hosted: usize,
    pub blocked_uipi: bool,
    pub names: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct HostedPlugin {
    pub hwnd: isize,
    pub width_px: i32,
    pub height_px: i32,
    pub observed_rect: RECT,
    pub self_positioned: bool,
    pub attached_to_proxy: bool,
    pub last_applied_rect: Option<(i32, i32, i32, i32)>,
}

struct DockedArgus {
    window: HWND,
    owner_pid: u32,
    original_parent: HWND,
    original_parent_pid: u32,
    original_monitor: HMONITOR,
    original_offset: POINT,
    holder: HWND,
    proxy: HWND,
}

impl DockedArgus {
    fn attach(drawing: TaskbarDrawing, original_parent: HWND, proxy: HWND) -> windows::core::Result<Self> {
        unsafe extern "system" fn holder_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            if msg == WM_ERASEBKGND {
                return LRESULT(1);
            }
            if msg == WM_PAINT {
                let _ = ValidateRect(hwnd, None);
                return LRESULT(0);
            }
            if msg == WM_NCHITTEST {
                return LRESULT(HTTRANSPARENT as isize);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        let window = HWND(drawing.hwnd as *mut _);
        unsafe {
            let mut original_parent_pid = 0;
            GetWindowThreadProcessId(original_parent, Some(&mut original_parent_pid));
            let original_monitor = MonitorFromWindow(original_parent, MONITOR_DEFAULTTONEAREST);
            let mut original_offset = POINT { x: drawing.rect.left, y: drawing.rect.top };
            if !ScreenToClient(original_parent, &mut original_offset).as_bool() {
                return Err(windows::core::Error::from_win32());
            }
            let mut proxy_rect = RECT::default();
            GetWindowRect(proxy, &mut proxy_rect)?;
            let class = to_wide("BattenMonitorHost");
            let instance = GetModuleHandleW(None)?;
            let _ = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(holder_proc),
                hInstance: instance.into(),
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            });
            let holder = CreateWindowExW(
                WS_EX_NOPARENTNOTIFY, PCWSTR(class.as_ptr()), PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                0, 0, proxy_rect.right - proxy_rect.left, proxy_rect.bottom - proxy_rect.top,
                proxy, None, instance, None,
            )?;
            let result = SetParent(window, holder);
            if GetParent(window).ok() != Some(holder) {
                let error = result.err().unwrap_or_else(|| {
                    windows::core::Error::new(E_FAIL, "Argus parent verification failed")
                });
                let _ = DestroyWindow(holder);
                return Err(error);
            }
            let _ = SetWindowPos(window, HWND_TOP, original_offset.x, original_offset.y, 0, 0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            Ok(Self {
                window, owner_pid: drawing.owner_pid, original_parent, original_parent_pid,
                original_monitor, original_offset, holder, proxy,
            })
        }
    }

    fn is_attached(&self) -> bool {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(self.window, Some(&mut pid));
            pid == self.owner_pid
                && self.child_still_in_holder()
                && window_class_name(self.window) == "ArgusTaskbarMonitor"
        }
    }

    fn child_still_in_holder(&self) -> bool {
        unsafe { GetParent(self.window).ok() == Some(self.holder) }
    }

    fn restore(&self) -> bool { self.restore_detailed().is_ok() }

    fn restore_detailed(&self) -> Result<(), ComponentStatus> {
        if !self.is_attached() {
            return if self.child_still_in_holder() { Err(ComponentStatus::OwnerUnavailable) } else { Ok(()) };
        }
        let native_bars = find_native_taskbars();
        let mut reason = ComponentStatus::ParentMismatch;
        unsafe {
            let original = native_bars.iter().copied().find(|&candidate| {
                let mut pid = 0;
                candidate == self.original_parent
                    && GetWindowThreadProcessId(candidate, Some(&mut pid)) != 0
                    && pid == self.original_parent_pid
            });
            let replacement = native_bars.iter().copied().find(|&candidate| {
                Some(candidate) != original
                    && MonitorFromWindow(candidate, MONITOR_DEFAULTTONEAREST) == self.original_monitor
            });
            let child_dpi = GetWindowDpiAwarenessContext(self.window);
            for target in original.into_iter().chain(replacement) {
                if !AreDpiAwarenessContextsEqual(child_dpi, GetWindowDpiAwarenessContext(target))
                    .as_bool()
                {
                    reason = ComponentStatus::DpiMismatch;
                    continue;
                }
                if !self.is_attached() {
                    return if self.child_still_in_holder() { Err(ComponentStatus::OwnerUnavailable) } else { Ok(()) };
                }
                let result = SetParent(self.window, target);
                if GetParent(self.window).ok() == Some(target) {
                    let _ = SetWindowPos(self.window, HWND_TOP, self.original_offset.x, self.original_offset.y, 0, 0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                    return Ok(());
                }
                reason = ComponentStatus::Failed("SetParent", result.err().map_or(E_FAIL.0, |e| e.code().0));
            }
        }
        if self.child_still_in_holder() { Err(reason) } else { Ok(()) }
    }

    fn position(&self, right: i32, top: i32, bar_height: i32) -> bool {
        if !self.is_attached() {
            return false;
        }
        unsafe {
            let mut child = RECT::default();
            let mut holder = RECT::default();
            let mut proxy = RECT::default();
            if GetWindowRect(self.window, &mut child).is_err()
                || GetWindowRect(self.holder, &mut holder).is_err()
                || GetWindowRect(self.proxy, &mut proxy).is_err()
            {
                return false;
            }
            let width = child.right - child.left;
            let height = child.bottom - child.top;
            let left = right - width;
            let child_top = top + (bar_height - height) / 2;
            let local = (child.left - holder.left, child.top - holder.top);
            if child.left == left && child.top == child_top {
                return false;
            }
            // Argus sizes and positions its child against the cached shell geometry.
            // Shift the holder so that its original client coordinates map to our slot.
            let x = left - proxy.left - local.0;
            let y = child_top - proxy.top - local.1;
            let holder_width = (proxy.right - proxy.left).max(child.right - holder.left);
            let holder_height = (proxy.bottom - proxy.top).max(child.bottom - holder.top);
            SetWindowPos(
                self.holder,
                HWND_TOP,
                x,
                y,
                holder_width,
                holder_height,
                SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            )
            .is_ok()
        }
    }
}

impl Drop for DockedArgus {
    fn drop(&mut self) {
        if self.restore() {
            unsafe { let _ = DestroyWindow(self.holder); }
        } else {
            eprintln!("[Batten] Could not restore the docked Argus window to Explorer");
        }
    }
}

/// Tracks widgets already attached to the proxy and independent monitors along its edge.
pub struct PluginHostManager {
    adopted: HashMap<isize, HostedPlugin>,
    disabled: BTreeSet<String>,
    placements: HashMap<isize, FloatPlacement>,
    released: HashMap<(isize, u32), ReleasedChild>,
    issues: HashMap<(isize, u32), ComponentStatus>,
    delivery: HashMap<u32, ComponentStatus>,
    explorer_tray: isize,
    explorer_pid: u32,
    stuck_pids: BTreeSet<u32>,
    reattach_attempts: HashMap<u32, (u32, Instant)>,
    last_proxy: isize,
    docked_argus: Option<DockedArgus>,
    argus_flyout: MonitorFlyoutWatch,
    attempted_docks: BTreeSet<(isize, u32)>,
    dock_diag: String,
    diag_tray_count: usize,
    last_reattach_diag: String,
    last_diag_sig: String,
    last_top_level_scan: Option<Instant>,
}

impl PluginHostManager {
    pub fn new(disabled: &[String]) -> Self {
        let explorer_tray = find_explorer_shell_tray().map(|h| h.0 as isize).unwrap_or(0);
        let explorer_pid = if explorer_tray != 0 {
            let mut p = 0u32;
            unsafe { GetWindowThreadProcessId(HWND(explorer_tray as *mut _), Some(&mut p)) };
            p
        } else {
            0
        };
        Self {
            adopted: HashMap::new(),
            disabled: disabled.iter().cloned().collect(),
            placements: HashMap::new(),
            released: HashMap::new(),
            issues: HashMap::new(),
            delivery: HashMap::new(),
            explorer_tray,
            explorer_pid,
            stuck_pids: BTreeSet::new(),
            reattach_attempts: HashMap::new(),
            last_proxy: 0,
            docked_argus: None,
            argus_flyout: MonitorFlyoutWatch::default(),
            attempted_docks: BTreeSet::new(),
            dock_diag: String::new(),
            diag_tray_count: 0,
            last_reattach_diag: String::new(),
            last_diag_sig: String::new(),
            last_top_level_scan: None,
        }
    }

    pub fn set_diag_tray_count(&mut self, count: usize) {
        self.diag_tray_count = count;
    }

    pub fn inventory(&self, proxy: Option<HWND>, edge: BarEdge) -> Vec<ComponentInfo> {
        components::inventory(self, proxy, edge)
    }

    pub fn set_disabled(&mut self, disabled: &[String]) {
        let next = disabled.iter().cloned().collect();
        if self.disabled != next {
            self.disabled = next;
            self.attempted_docks.clear();
            self.issues.clear();
            self.delivery.clear();
            self.reattach_attempts.clear();
            self.last_top_level_scan = None;
        }
    }

    pub fn scan_and_adopt(
        &mut self,
        _target_parent: HWND,
        proxy_hwnd: Option<HWND>,
        primary_mon: Option<&MonitorDesc>,
        edge: BarEdge,
    ) -> i32 {
        let exp_alive = self.explorer_tray != 0
            && unsafe { IsWindow(HWND(self.explorer_tray as *mut _)).as_bool() };
        if !exp_alive {
            let explorer_tray = find_explorer_shell_tray().map(|h| h.0 as isize).unwrap_or(0);
            if self.explorer_tray != explorer_tray {
                self.reattach_attempts.clear();
                self.last_reattach_diag.clear();
                self.explorer_tray = explorer_tray;
            }
            if self.explorer_tray != 0 {
                let mut p = 0u32;
                unsafe { GetWindowThreadProcessId(HWND(self.explorer_tray as *mut _), Some(&mut p)) };
                self.explorer_pid = p;
            } else {
                self.explorer_pid = 0;
            }
        }
        let proxy_raw = proxy_hwnd.map(|h| h.0 as isize).unwrap_or(0);
        if proxy_raw != self.last_proxy {
            if self.docked_argus.as_ref().is_none_or(DockedArgus::restore) {
                self.docked_argus = None;
                self.attempted_docks.clear();
                self.dock_diag.clear();
            } else {
                self.dock_diag = "dock=restore_pending".to_owned();
            }
            self.reattach_attempts.clear();
            self.last_reattach_diag.clear();
            self.last_proxy = proxy_raw;
            self.released.clear();
        }

        // Release windows Batten actually positioned before excluding their slots.
        self.placements.retain(|&raw, original| {
            let hwnd = HWND(raw as *mut _);
            if !unsafe { IsWindow(hwnd).as_bool() } { return false; }
            if !self.disabled.contains(&original.id) { return true; }
            self.adopted.remove(&raw);
            match original.restore(hwnd) {
                Ok(()) => {
                    self.issues.remove(&(raw, original.pid));
                    false
                }
                Err(e) => {
                    let mut pid = 0;
                    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)); }
                    self.issues.insert((raw, pid), e);
                    true
                }
            }
        });
        if let Some(dock) = &self.docked_argus {
            if self.disabled.contains(&components::identity(dock.window)) {
                match dock.restore_detailed() {
                    Ok(()) => {
                        self.issues.remove(&(dock.window.0 as isize, dock.owner_pid));
                        self.docked_argus = None;
                    }
                    Err(e) => { self.issues.insert((dock.window.0 as isize, dock.owner_pid), e); }
                }
            }
        }
        if let Some(proxy) = proxy_hwnd {
            self.released.retain(|key, child| match child.resume_if_enabled(&self.disabled, proxy) {
                Ok(done) => {
                    if done { self.issues.remove(key); }
                    !done
                }
                Err(e) => { self.issues.insert(*key, e); true }
            });
        }
        // The proxy scan below supplies all attached windows and their latest geometry.
        let primary_bounds = primary_mon
            .map(|m| m.bounds)
            .unwrap_or(RECT { left: 0, top: 0, right: 3840, bottom: 2160 });
        self.adopted.retain(|&raw, p| unsafe {
            if p.attached_to_proxy {
                return false;
            }
            let hwnd = HWND(raw as *mut _);
            if let Some(rc) = drawing_rect(hwnd, false) {
                let cname = window_class_name(hwnd);
                let exe = window_exe_name(hwnd).unwrap_or_default();
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                if !is_adoptable_top_level_monitor(&cname, &exe, ex, rc, primary_bounds, edge) {
                    return false;
                }
                p.width_px = rc.right - rc.left;
                p.height_px = rc.bottom - rc.top;
                p.observed_rect = rc;
                true
            } else {
                false
            }
        });

        let native_drawings: Vec<_> = find_native_taskbars()
            .into_iter()
            .map(|root| (root, attached_drawings(root)))
            .collect();
        if let Some(proxy) = proxy_hwnd {
            self.dock_existing_argus(&native_drawings, proxy);
        }
        let docked_window = self.docked_argus.as_ref().map(|argus| argus.window.0 as isize);
        let proxy_drawings = proxy_hwnd.map(|proxy| (proxy, attached_drawings(proxy)));
        let native_roots: Vec<_> = native_drawings.iter().map(|(root, _)| *root).collect();
        let roots = proxy_drawings.into_iter().chain(native_drawings);

        let mut diag_attach_line = String::from("attach=none");
        let mut argus_pids = BTreeSet::new();
        let mut hosted_argus = None;
        self.stuck_pids.clear();

        for (root, drawings) in roots {
            let root_hwnd = root.0 as isize;
            let is_proxy_root = root_hwnd == proxy_raw;
            for TaskbarDrawing { hwnd: h_raw, rect: rc, owner_pid } in drawings {
                if !is_proxy_root && docked_window == Some(h_raw) {
                    continue;
                }
                let hwnd = HWND(h_raw as *mut _);
                if !self.disabled.is_empty() {
                    let id = components::identity(hwnd);
                    if self.disabled.contains(&id) {
                        if is_proxy_root && docked_window != Some(h_raw) {
                            let key = (h_raw, owner_pid);
                            match ReleasedChild::release(TaskbarDrawing { hwnd: h_raw, rect: rc, owner_pid }, root, &native_roots, id) {
                                Ok(child) => {
                                    self.issues.remove(&key);
                                    self.released.insert(key, child);
                                }
                                Err(e) => { self.issues.insert(key, e); }
                            }
                        }
                        continue;
                    }
                }
                let cname = unsafe { window_class_name(hwnd) };
                if cname == "ArgusTaskbarMonitor" {
                    argus_pids.insert(owner_pid);
                    if is_proxy_root {
                        hosted_argus = Some((hwnd, owner_pid));
                    }
                    let host = if is_proxy_root { "proxy" } else { "explorer" };
                    let chain_vis = unsafe { IsWindowVisible(hwnd).as_bool() };
                    diag_attach_line = format!(
                        "attach={host} child=0x{h_raw:X}({cname}) parent=0x{root_hwnd:X} rect=({},{},{},{}) chain_vis={chain_vis}",
                        rc.left, rc.top, rc.right, rc.bottom,
                    );
                }
                let w = rc.right - rc.left;
                let h = rc.bottom - rc.top;
                if is_proxy_root {
                    self.adopted.insert(
                        h_raw,
                        HostedPlugin {
                            hwnd: h_raw,
                            width_px: w,
                            height_px: h,
                            observed_rect: rc,
                            self_positioned: true,
                            attached_to_proxy: true,
                            last_applied_rect: None,
                        },
                    );
                } else {
                    self.stuck_pids.insert(owner_pid);
                }
            }
        }
        self.argus_flyout.track(hosted_argus);

        // Argus 0.7.0 keeps its live Explorer host when it receives TaskbarCreated.
        self.stuck_pids.retain(|pid| !argus_pids.contains(pid));
        self.reattach_attempts.retain(|pid, _| self.stuck_pids.contains(pid));
        self.delivery.retain(|pid, _| self.stuck_pids.contains(pid));
        self.issues.retain(|&(raw, pid), _| unsafe {
            let mut current = 0;
            GetWindowThreadProcessId(HWND(raw as *mut _), Some(&mut current));
            current == pid
        });
        let now = Instant::now();
        for &pid in &self.stuck_pids {
            self.reattach_attempts.entry(pid).or_insert((0, now));
        }
        if self.stuck_pids.is_empty() {
            self.last_reattach_diag.clear();
        }

        // Also detect floating/taskbar-docked monitor windows (TrafficMonitor, LiteMonitor, MSPCManager toolbar, etc.)
        if self
            .last_top_level_scan
            .map_or(true, |t| t.elapsed() >= std::time::Duration::from_secs(5))
        {
            self.scan_top_level_monitors(primary_mon, edge);
            self.last_top_level_scan = Some(now);
        }

        let bar_w_px = primary_mon.map(|m| m.width_px()).unwrap_or(1920);
        let max_res = (bar_w_px / 2).clamp(240, 1200);
        let total = self.total_width_px().min(max_res);
        self.write_diag_if_changed(proxy_raw, primary_mon, &diag_attach_line, total);
        total
    }

    fn dock_existing_argus(&mut self, native_drawings: &[(HWND, Vec<TaskbarDrawing>)], proxy: HWND) {
        self.attempted_docks.retain(|key| {
            native_drawings.iter().any(|(_, drawings)| {
                drawings.iter().any(|drawing| (drawing.hwnd, drawing.owner_pid) == *key)
            })
        });
        if self.docked_argus.as_ref().is_some_and(DockedArgus::child_still_in_holder) {
            return;
        }
        self.docked_argus = None;
        unsafe {
            if !IsWindowVisible(proxy).as_bool() {
                return;
            }
            let proxy_monitor = MonitorFromWindow(proxy, MONITOR_DEFAULTTONEAREST);
            for (root, drawings) in native_drawings {
                let root = *root;
                if IsWindowVisible(root).as_bool() || MonitorFromWindow(root, MONITOR_DEFAULTTONEAREST) != proxy_monitor {
                    continue;
                }
                for &drawing in drawings {
                    let hwnd = HWND(drawing.hwnd as *mut _);
                    let candidate = (drawing.hwnd, drawing.owner_pid);
                    if window_class_name(hwnd) != "ArgusTaskbarMonitor" || (!self.disabled.is_empty() && self.disabled.contains(&components::identity(hwnd))) {
                        continue;
                    }
                    if GetParent(hwnd).ok() != Some(root) {
                        self.issues.insert(candidate, ComponentStatus::ParentMismatch);
                        continue;
                    }
                    if !self.attempted_docks.insert(candidate) { continue; }
                    let Some(exe) = window_exe_name(hwnd) else {
                        self.issues.insert(candidate, ComponentStatus::OwnerUnavailable);
                        self.dock_diag = "dock=owner_unavailable".to_owned();
                        continue;
                    };
                    if !matches!(exe.as_str(), "argus.exe" | "argus-admin.exe") {
                        continue;
                    }
                    if !AreDpiAwarenessContextsEqual(GetWindowDpiAwarenessContext(proxy), GetWindowDpiAwarenessContext(hwnd)).as_bool() {
                        self.issues.insert(candidate, ComponentStatus::DpiMismatch);
                        self.dock_diag = "dock=skipped_dpi".to_owned();
                        continue;
                    }
                    match DockedArgus::attach(drawing, root, proxy) {
                        Ok(docked) => {
                            self.issues.remove(&candidate);
                            self.docked_argus = Some(docked);
                            self.dock_diag = "dock=hosted".to_owned();
                            return;
                        }
                        Err(err) => {
                            self.issues.insert(candidate, ComponentStatus::Failed("Argus", err.code().0));
                            self.dock_diag = format!("dock=failed({})", err.code());
                        }
                    }
                }
            }
        }
    }

    pub fn retryable_stuck_pids(&self, now: Instant) -> Vec<u32> {
        self.stuck_pids
            .iter()
            .copied()
            .filter(|pid| {
                self.reattach_attempts.get(pid).is_some_and(|&(attempts, last)| {
                    attempts < 6 && now.saturating_duration_since(last) >= Duration::from_secs(3)
                })
            })
            .collect()
    }

    pub fn record_reattach_delivery(&mut self, pids: &[u32], now: Instant, sent: usize, access_denied: usize) {
        for pid in pids {
            if let Some((attempts, last)) = self.reattach_attempts.get_mut(pid) {
                *attempts += 1;
                *last = now;
                let status = if access_denied > 0 { ComponentStatus::AccessDenied }
                    else if sent == 0 { ComponentStatus::NoRecipient }
                    else { ComponentStatus::ReattachIgnored };
                self.delivery.insert(*pid, status);
            }
        }
        self.last_reattach_diag = format!(
            "reattach pids={pids:?} notified_windows={sent} access_denied={access_denied}",
        );
    }

    pub fn attached_drawing_rects(&self) -> impl Iterator<Item = RECT> + '_ {
        self.adopted
            .values()
            .filter(|p| p.attached_to_proxy && p.width_px > 0 && p.height_px > 0)
            .map(|p| p.observed_rect)
    }

    pub fn proxy_attached_plugin_pids(&self) -> Vec<u32> {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let mut pids = Vec::new();
        for p in self.adopted.values() {
            if p.attached_to_proxy {
                let mut pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(HWND(p.hwnd as *mut _), Some(&mut pid));
                }
                if pid != 0 && !pids.contains(&pid) {
                    pids.push(pid);
                }
            }
        }
        pids
    }

    pub fn drawing_status(&self, proxy_hwnd: Option<HWND>) -> TaskbarDrawingStatus {
        let native_list = native_attached_drawings();
        let hosted_list = proxy_hwnd.map(attached_drawings).unwrap_or_default();
        let mut names: Vec<String> = Vec::new();
        for d in hosted_list.iter().chain(native_list.iter()) {
            let hwnd = HWND(d.hwnd as *mut _);
            let cname = unsafe { window_class_name(hwnd) };
            let exe = window_exe_name(hwnd);
            let label = match (cname.is_empty(), exe.as_deref()) {
                (false, Some(e)) => format!("{e} ({cname})"),
                (false, None) => cname,
                (true, Some(e)) => e.to_string(),
                (true, None) => continue,
            };
            if !names.contains(&label) {
                names.push(label);
                if names.len() >= 3 {
                    break;
                }
            }
        }
        let native = native_list.len();
        let hosted = hosted_list.len();
        let blocked_uipi = self.delivery.values().any(|s| *s == ComponentStatus::AccessDenied)
            || self.issues.values().any(|s| matches!(s, ComponentStatus::Failed(_, hr) if *hr as u32 == 0x80070005));
        TaskbarDrawingStatus {
            native,
            hosted,
            blocked_uipi,
            names,
        }
    }

    fn write_diag_if_changed(
        &mut self,
        proxy_raw: isize,
        primary_mon: Option<&MonitorDesc>,
        attach_line: &str,
        total_w: i32,
    ) {
        let exp_vis = if self.explorer_tray != 0 {
            unsafe { IsWindowVisible(HWND(self.explorer_tray as *mut _)).as_bool() }
        } else {
            false
        };
        let prx_vis = if proxy_raw != 0 {
            unsafe { IsWindowVisible(HWND(proxy_raw as *mut _)).as_bool() }
        } else {
            false
        };
        let find_now = unsafe {
            let cls = to_wide("Shell_TrayWnd");
            FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
                .map(|h| h.0 as isize)
                .unwrap_or(0)
        };
        let dpi = primary_mon.map(|m| m.dpi).unwrap_or(96);
        let extra_adopted_diag: Vec<String> = self
            .adopted
            .values()
            .filter(|p| !p.attached_to_proxy)
            .map(|p| {
                let cname = unsafe { window_class_name(HWND(p.hwnd as *mut _)) };
                format!("{cname}:{}px", p.width_px)
            })
            .collect();
        let extra_adopted_struct: Vec<String> = self
            .adopted
            .values()
            .filter(|p| !p.attached_to_proxy)
            .map(|p| {
                let cname = unsafe { window_class_name(HWND(p.hwnd as *mut _)) };
                format!("{cname}@0x{:X}", p.hwnd)
            })
            .collect();
        let attach_struct = attach_line
            .split(" rect=")
            .next()
            .unwrap_or(attach_line);
        let struct_sig = format!(
            "exp=0x{:X}:{}:proxy=0x{:X}:{}:fs=0x{:X}:dpi={}:{}:{:?}:{:?}:{}:{}",
            self.explorer_tray,
            exp_vis,
            proxy_raw,
            prx_vis,
            find_now,
            dpi,
            attach_struct,
            extra_adopted_struct,
            self.stuck_pids,
            self.last_reattach_diag,
            self.dock_diag,
        );
        if struct_sig != self.last_diag_sig {
            self.last_diag_sig = struct_sig;
            let sig = format!(
                "host explorer=0x{:X}(vis={}) proxy=0x{:X}(vis={}) find_shell=0x{:X} dpi={} tray_icons={}\n{}\nlayout reserve_px={} adopted={} extra_adopted={:?}\nstuck explorer pids={:?}\n{}\n{}",
                self.explorer_tray,
                exp_vis,
                proxy_raw,
                prx_vis,
                find_now,
                dpi,
                self.diag_tray_count,
                attach_line,
                total_w,
                self.adopted.len(),
                extra_adopted_diag,
                self.stuck_pids,
                self.last_reattach_diag,
                self.dock_diag,
            );
            let path = crate::config::Config::config_dir().join("argus_diag.log");
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, format!("{sig}\n"));
        }
    }

    fn scan_top_level_monitors(&mut self, monitor: Option<&MonitorDesc>, edge: BarEdge) {
        let Some(mon) = monitor else { return };
        for (hwnd, rect) in components::floating_candidates(edge, self.explorer_pid) {
            if unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }.0 as isize != mon.handle { continue; }
            let raw = hwnd.0 as isize;
            if self.adopted.contains_key(&raw) { continue; }
            let original = FloatPlacement::capture(hwnd, rect);
            if self.disabled.contains(&original.id) { continue; }
            self.placements.entry(raw).or_insert(original);
            self.adopted.insert(raw, HostedPlugin {
                hwnd: raw, width_px: rect.right - rect.left, height_px: rect.bottom - rect.top,
                observed_rect: rect, self_positioned: false, attached_to_proxy: false,
                last_applied_rect: None,
            });
        }
    }

    pub fn primary_overlay_anchor(&self) -> Option<HWND> {
        unsafe {
            for p in self.adopted.values() {
                if p.self_positioned && !p.attached_to_proxy {
                    let hw = HWND(p.hwnd as *mut _);
                    if IsWindow(hw).as_bool() && IsWindowVisible(hw).as_bool() {
                        let ex = GetWindowLongPtrW(hw, GWL_EXSTYLE) as u32;
                        if (ex & WS_EX_TOPMOST.0) != 0 {
                            return Some(hw);
                        }
                    }
                }
            }
        }
        None
    }

    pub fn total_width_px(&self) -> i32 {
        let sum: i32 = self.adopted.values().map(|p| p.width_px + 8).sum();
        sum.min(1200)
    }

    pub fn layout_in_slot(&mut self, slot_right_screen_x: i32, bar_top_screen_y: i32, bar_h_px: i32, _overlay_hwnd: HWND) {
        let mut keys: Vec<isize> = self
            .adopted
            .iter()
            .filter(|(_, p)| !p.self_positioned)
            .map(|(k, _)| *k)
            .collect();
        keys.sort_unstable_by_key(|k| {
            self.adopted
                .get(k)
                .map_or((0, *k), |p| (-p.observed_rect.right, *k))
        });
        let mut rx = slot_right_screen_x - 4;
        for key in keys {
            let Some(p) = self.adopted.get_mut(&key) else {
                continue;
            };
            rx -= p.width_px;
            let h = p.height_px.min((bar_h_px - 4).max(1)).max(1);
            let y_off = (bar_h_px - h) / 2;
            let target_rect = (rx, bar_top_screen_y + y_off, p.width_px.max(1), h);
            if p.last_applied_rect != Some(target_rect) {
                unsafe {
                    let hwnd = HWND(p.hwnd as *mut _);
                    let result = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        target_rect.0,
                        target_rect.1,
                        target_rect.2,
                        target_rect.3,
                        SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                    );
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    if let Err(e) = result {
                        self.issues.insert((p.hwnd, pid), ComponentStatus::Failed("SetWindowPos", e.code().0));
                    } else {
                        self.issues.remove(&(p.hwnd, pid));
                        p.last_applied_rect = Some(target_rect);
                    }
                }
            }
            rx -= 8;
        }
        self.position_docked(rx, bar_top_screen_y, bar_h_px);
    }

    pub fn sync_docked_position(&mut self, slot_right_screen_x: i32, bar_top_screen_y: i32, bar_h_px: i32) -> bool {
        let used: i32 = self.adopted.values()
            .filter(|p| !p.self_positioned)
            .map(|p| p.width_px + 8)
            .sum();
        self.position_docked(slot_right_screen_x - 4 - used, bar_top_screen_y, bar_h_px)
    }

    fn position_docked(&mut self, right: i32, top: i32, height: i32) -> bool {
        let Some(docked) = &self.docked_argus else {
            return false;
        };
        if !docked.position(right, top, height) {
            return false;
        }
        if let Some(rect) = unsafe { drawing_rect(docked.window, true) } {
            if let Some(entry) = self.adopted.get_mut(&(docked.window.0 as isize)) {
                entry.observed_rect = rect;
            }
        }
        true
    }

    pub fn keep_above_bar(&self) {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindow, GW_HWNDPREV};
        unsafe {
            for p in self.adopted.values() {
                if !p.self_positioned {
                    let hw = HWND(p.hwnd as *mut _);
                    if !IsWindow(hw).as_bool() {
                        continue;
                    }
                    let ex = GetWindowLongPtrW(hw, GWL_EXSTYLE) as u32;
                    let mut needs_raise = (ex & WS_EX_TOPMOST.0) == 0;
                    if !needs_raise {
                        let mut cur = GetWindow(hw, GW_HWNDPREV).unwrap_or_default();
                        let mut hops = 0u32;
                        while !cur.0.is_null() && hops < 64 {
                            hops += 1;
                            if IsWindowVisible(cur).as_bool()
                                && window_class_name(cur) == "FluentBarOverlay"
                            {
                                needs_raise = true;
                                break;
                            }
                            cur = GetWindow(cur, GW_HWNDPREV).unwrap_or_default();
                        }
                    }
                    if needs_raise {
                        let _ = SetWindowPos(
                            hw,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                        );
                    }
                }
            }
        }
    }

    pub fn restore_all(&mut self) -> bool {
        // Keep the proxy and holder alive until the foreign window has left them.
        if self.docked_argus.as_ref().is_some_and(|argus| !argus.restore()) {
            self.dock_diag = "dock=restore_pending".to_owned();
            return false;
        }
        self.docked_argus = None;
        self.issues.clear();
        if self.last_proxy != 0 {
            let proxy = HWND(self.last_proxy as *mut _);
            let mut owner = 0;
            unsafe { GetWindowThreadProcessId(proxy, Some(&mut owner)); }
            if owner == std::process::id() && unsafe { window_class_name(proxy) } == "Shell_TrayWnd" {
                let roots = find_native_taskbars();
                for drawing in attached_drawings(proxy) {
                    let id = components::identity(HWND(drawing.hwnd as *mut _));
                    let key = (drawing.hwnd, drawing.owner_pid);
                    match ReleasedChild::release(drawing, proxy, &roots, id) {
                        Ok(released) => { self.released.insert(key, released); }
                        Err(issue) => { self.issues.insert(key, issue); }
                    }
                }
                if !self.issues.is_empty() { return false; }
            }
        }
        for (raw, original) in self.placements.drain() {
            let hwnd = HWND(raw as *mut _);
            if let Err(e) = original.restore(hwnd) {
                let mut pid = 0;
                unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)); }
                self.issues.insert((raw, pid), e);
            }
        }
        self.released.clear();
        self.delivery.clear();
        self.argus_flyout.track(None);
        self.attempted_docks.clear();
        self.dock_diag.clear();
        self.adopted.clear();
        self.stuck_pids.clear();
        self.reattach_attempts.clear();
        self.last_proxy = 0;
        self.last_reattach_diag.clear();
        self.last_top_level_scan = None;
        true
    }
}

impl Drop for PluginHostManager {
    fn drop(&mut self) {
        self.restore_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW;

    #[test]
    fn adoptable_top_level_monitor_rejects_arbitrary_toolwindows_and_accepts_known_edge_monitors() {
        let mon = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };
        let on_bottom = RECT { left: 2600, top: 2068, right: 2760, bottom: 2158 };
        let floating_mid = RECT { left: 2600, top: 1980, right: 2760, bottom: 2020 };

        // Arbitrary WS_EX_TOOLWINDOW popup/overlay on edge is rejected
        assert!(!is_adoptable_top_level_monitor(
            "SomePopupClass",
            "unknown_helper.exe",
            WS_EX_TOOLWINDOW.0,
            on_bottom,
            mon,
            BarEdge::Bottom,
        ));
        // Generic MSPCManager helper window is rejected while its toolbar window is accepted
        assert!(!is_adoptable_top_level_monitor(
            "MSPCManagerToast",
            "mspcmanager.exe",
            WS_EX_TOOLWINDOW.0,
            on_bottom,
            mon,
            BarEdge::Bottom,
        ));
        assert!(is_adoptable_top_level_monitor(
            "MSPCManagerToolbar",
            "mspcmanager.exe",
            WS_EX_TOOLWINDOW.0,
            on_bottom,
            mon,
            BarEdge::Bottom,
        ));
        // Argus is hosted solely via DockedArgus child path
        assert!(!is_adoptable_top_level_monitor(
            "ArgusTaskbarMonitor",
            "argus-admin.exe",
            WS_EX_TOOLWINDOW.0,
            on_bottom,
            mon,
            BarEdge::Bottom,
        ));
        // Transparent click-through overlay rejected even if class looks similar
        assert!(!is_adoptable_top_level_monitor(
            "TrafficMonitor",
            "trafficmonitor.exe",
            WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0,
            on_bottom,
            mon,
            BarEdge::Bottom,
        ));
        // Off-edge floating monitor rejected; on-edge accepted
        assert!(!is_adoptable_top_level_monitor(
            "TrafficMonitor",
            "trafficmonitor.exe",
            WS_EX_TOOLWINDOW.0,
            floating_mid,
            mon,
            BarEdge::Bottom,
        ));
        assert!(is_adoptable_top_level_monitor(
            "TrafficMonitor",
            "trafficmonitor.exe",
            WS_EX_TOOLWINDOW.0,
            on_bottom,
            mon,
            BarEdge::Bottom,
        ));
        assert!(is_adoptable_top_level_monitor(
            "LiteMonitor",
            "litemonitor.exe",
            WS_EX_TOOLWINDOW.0,
            RECT { left: 2600, top: 2, right: 2760, bottom: 92 },
            mon,
            BarEdge::Top,
        ));
    }
}
