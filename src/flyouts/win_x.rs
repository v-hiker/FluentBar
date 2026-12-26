use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL};

use super::context_menu::{ContextMenuAction, ContextMenuEntry, ContextMenuRequest, MenuIcon};
use crate::i18n::{strings, Lang};
use crate::native::power::PowerAction;
use crate::native::{
    shell_open_deelevated, shell_open_deelevated_in_dir, shell_open_run_dialog, to_wide,
    trigger_native_search,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SystemTool {
    Open(&'static str),
    Terminal { administrator: bool },
    Search,
    Run,
}

pub(crate) fn build_start_context_menu(
    anchor: POINT,
    align_bottom: bool,
    lang: Lang,
    has_battery: bool,
) -> ContextMenuRequest {
    let (sleep, hibernate) = power_menu_availability();
    ContextMenuRequest {
        anchor,
        align_bottom,
        items: menu_items(lang, has_battery, sleep, hibernate),
    }
}

fn menu_items(
    lang: Lang,
    has_battery: bool,
    sleep: bool,
    hibernate: bool,
) -> Vec<ContextMenuEntry> {
    use ContextMenuAction::{OpenCmd, OpenSubmenu, OpenSystemTool, OpenUri, Power, ShowDesktop};
    use ContextMenuEntry::Separator;

    let s = strings(lang);
    let t = |zh, en| if lang == Lang::ZhCn { zh } else { en };
    let cmd = |exe| OpenSystemTool(SystemTool::Open(exe));

    let mut items = vec![item(s.ctx_apps_features, "\u{E71D}", OpenUri("ms-settings:appsfeatures"))];
    if has_battery {
        items.push(item(t("移动中心", "Mobility Center"), "\u{E770}", cmd("mblctr.exe")));
    }
    items.extend([
        item(t("电源选项", "Power Options"), "\u{E7E8}", OpenUri("ms-settings:powersleep")),
        item(t("事件查看器", "Event Viewer"), "\u{E9F9}", cmd("eventvwr.exe")),
        item(t("系统", "System"), "\u{E946}", OpenUri("ms-settings:about")),
        item(t("设备管理器", "Device Manager"), "\u{E772}", cmd("devmgmt.msc")),
        item(t("网络连接", "Network Connections"), "\u{E968}", OpenUri("ms-settings:network-status")),
        item(t("磁盘管理", "Disk Management"), "\u{EDA2}", cmd("diskmgmt.msc")),
        item(t("计算机管理", "Computer Management"), "\u{E7F4}", cmd("compmgmt.msc")),
        item(
            s.ctx_terminal,
            "\u{E756}",
            OpenSystemTool(SystemTool::Terminal { administrator: false }),
        ),
        item(
            t("终端（管理员）", "Terminal (Admin)"),
            "\u{E83D}",
            OpenSystemTool(SystemTool::Terminal { administrator: true }),
        ),
        Separator,
        item(s.ctx_task_manager, "\u{E9D9}", cmd("taskmgr.exe")),
        item(t("设置", "Settings"), "\u{E713}", OpenUri("ms-settings:")),
        item(s.ctx_file_explorer, "\u{E8B7}", OpenCmd("explorer.exe")),
        item(t("搜索", "Search"), "\u{E721}", OpenSystemTool(SystemTool::Search)),
        item(t("运行", "Run"), "\u{E768}", OpenSystemTool(SystemTool::Run)),
        Separator,
    ]);

    let mut power_items = vec![
        item(t("返回", "Back"), "\u{E72B}", ContextMenuAction::SubmenuBack),
        Separator,
        item(t("注销", "Sign out"), "\u{F3B1}", Power(PowerAction::SignOut)),
    ];
    if sleep {
        power_items.push(item(s.sleep_pc, "\u{E708}", Power(PowerAction::Sleep)));
    }
    if hibernate {
        power_items.push(item(t("休眠", "Hibernate"), "\u{E708}", Power(PowerAction::Hibernate)));
    }
    power_items.extend([
        item(s.shutdown_pc, "\u{E7E8}", Power(PowerAction::Shutdown)),
        item(s.restart_pc, "\u{E777}", Power(PowerAction::Restart)),
        Separator,
        item(s.lock_screen, "\u{E72E}", Power(PowerAction::Lock)),
    ]);
    items.extend([
        item(t("关机或注销", "Shut down or sign out"), "\u{E7E8}", OpenSubmenu(power_items)),
        item(s.ctx_show_desktop, "\u{E7F4}", ShowDesktop),
    ]);
    items
}

fn item(label: &str, glyph: &'static str, action: ContextMenuAction) -> ContextMenuEntry {
    let danger = matches!(
        action,
        ContextMenuAction::Power(PowerAction::SignOut | PowerAction::Shutdown | PowerAction::Restart)
    );
    ContextMenuEntry::Item {
        label: label.to_string(),
        icon: MenuIcon::Glyph(glyph),
        danger,
        checked: false,
        action,
    }
}

fn power_menu_availability() -> (bool, bool) {
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    let known = unsafe { GetPwrCapabilities(&mut caps) }.0 != 0;
    let sleep = !known
        || caps.SystemS1.0 != 0
        || caps.SystemS2.0 != 0
        || caps.SystemS3.0 != 0
        || caps.AoAc.0 != 0;
    let hibernate = known && caps.SystemS4.0 != 0 && caps.HiberFilePresent.0 != 0;
    (
        sleep && power_menu_option(w!("ShowSleepOption"), true),
        hibernate && power_menu_option(w!("ShowHibernateOption"), false),
    )
}

fn power_menu_option(name: PCWSTR, default: bool) -> bool {
    for key in [
        w!(r"Software\Policies\Microsoft\Windows\Explorer"),
        w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FlyoutMenuSettings"),
    ] {
        let mut value = 0u32;
        let mut len = std::mem::size_of_val(&value) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key,
                name,
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut len),
            )
        };
        if status.is_ok() {
            return value != 0;
        }
    }
    default
}

pub(crate) fn launch_system_tool(tool: SystemTool) -> bool {
    match tool {
        SystemTool::Run => return shell_open_run_dialog(),
        SystemTool::Search => {
            trigger_native_search();
            return true;
        }
        SystemTool::Open(_) | SystemTool::Terminal { .. } => {}
    }

    let Some(windows) = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
    else {
        return false;
    };
    let system = windows.join("System32");
    match tool {
        SystemTool::Open(exe) => launch_open_tool(&system, exe),
        SystemTool::Terminal { administrator } => launch_terminal(&system, administrator),
        SystemTool::Search | SystemTool::Run => unreachable!(),
    }
}

fn resolve_system_tool_path(system: &Path, exe: &str) -> PathBuf {
    system.join(exe)
}

fn is_mmc_snapin(exe: &str) -> bool {
    exe.trim().to_ascii_lowercase().ends_with(".msc")
}

fn format_mmc_snapin_args(snapin_path: &Path) -> String {
    format!("\"{}\"", snapin_path.to_string_lossy())
}

fn launch_open_tool(system: &Path, exe: &str) -> bool {
    let path = resolve_system_tool_path(system, exe);
    if shell_open_deelevated(&path.to_string_lossy(), None) {
        return true;
    }
    if is_mmc_snapin(exe) {
        let mmc = system.join("mmc.exe");
        let args = format_mmc_snapin_args(&path);
        return shell_open_deelevated(&mmc.to_string_lossy(), Some(&args));
    }
    false
}

fn should_fallback_elevated_terminal(shell_execute_code: isize) -> bool {
    // 5 = SE_ERR_ACCESSDENIED (user cancelled UAC prompt); do not prompt a second time.
    shell_execute_code <= 32 && shell_execute_code != 5
}

fn terminal_candidates_with(
    system: &Path,
    wt_path: Option<PathBuf>,
    wt_available: bool,
) -> Vec<PathBuf> {
    let mut list = Vec::with_capacity(2);
    if wt_available {
        if let Some(wt) = wt_path {
            list.push(wt);
        }
    }
    list.push(system.join(r"WindowsPowerShell\v1.0\powershell.exe"));
    list
}

fn resolve_terminal_candidates(system: &Path) -> Vec<PathBuf> {
    let wt = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|dir| dir.join(r"Microsoft\WindowsApps\wt.exe"));
    let wt_available = wt.as_ref().is_some_and(|p| p.exists());
    terminal_candidates_with(system, wt, wt_available)
}

fn launch_terminal(system: &Path, administrator: bool) -> bool {
    let candidates = resolve_terminal_candidates(system);
    let user_profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned());

    if administrator {
        let dir_wide = user_profile.as_deref().map(to_wide);
        let dir_ptr = dir_wide.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
        for candidate in &candidates {
            let path = to_wide(&candidate.to_string_lossy());
            let code = unsafe {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                ShellExecuteW(
                    HWND::default(),
                    w!("runas"),
                    PCWSTR(path.as_ptr()),
                    PCWSTR::null(),
                    dir_ptr,
                    SW_SHOWNORMAL,
                )
                .0 as isize
            };
            if code > 32 {
                return true;
            }
            if !should_fallback_elevated_terminal(code) {
                return false;
            }
        }
        return false;
    }

    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    for candidate in &candidates {
        if shell_open_deelevated_in_dir(
            &candidate.to_string_lossy(),
            None,
            user_profile.as_deref(),
        ) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_x_retains_native_groups_and_contextual_power_actions() {
        let desktop = menu_items(Lang::EnUs, false, false, false);
        let count_groups = desktop
            .iter()
            .filter(|item| matches!(item, ContextMenuEntry::Separator))
            .count();
        assert_eq!(count_groups, 2);
        assert!(matches!(
            desktop.last(),
            Some(ContextMenuEntry::Item { action: ContextMenuAction::ShowDesktop, .. })
        ));
        assert!(desktop.iter().all(|item| !matches!(
            item, ContextMenuEntry::Item { label, .. } if label == "Mobility Center"
        )));
        let laptop = menu_items(Lang::EnUs, true, true, true);
        assert!(matches!(
            laptop.get(1), Some(ContextMenuEntry::Item { label, .. }) if label == "Mobility Center"
        ));
        let power = |items: Vec<ContextMenuEntry>| {
            items
                .into_iter()
                .find_map(|item| match item {
                    ContextMenuEntry::Item { action: ContextMenuAction::OpenSubmenu(items), .. } => {
                        Some(items)
                    }
                    _ => None,
                })
                .expect("Win+X power submenu")
        };
        let laptop_power = power(laptop);
        assert!(matches!(
            laptop_power.first(),
            Some(ContextMenuEntry::Item { action: ContextMenuAction::SubmenuBack, .. })
        ));
        let actions = |items: Vec<ContextMenuEntry>| {
            items
                .into_iter()
                .filter_map(|item| match item {
                    ContextMenuEntry::Item { action: ContextMenuAction::Power(action), .. } => {
                        Some(action)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            actions(power(desktop)),
            [PowerAction::SignOut, PowerAction::Shutdown, PowerAction::Restart, PowerAction::Lock],
        );
        assert_eq!(
            actions(laptop_power),
            [
                PowerAction::SignOut, PowerAction::Sleep, PowerAction::Hibernate,
                PowerAction::Shutdown, PowerAction::Restart, PowerAction::Lock,
            ],
        );
    }

    #[test]
    fn win_x_menu_entries_have_valid_targets_and_both_locales() {
        let collect_actions = |items: Vec<ContextMenuEntry>| -> Vec<ContextMenuAction> {
            items
                .into_iter()
                .filter_map(|entry| match entry {
                    ContextMenuEntry::Item { action, .. } => Some(action),
                    ContextMenuEntry::Separator
                    | ContextMenuEntry::ToggleItem { .. }
                    | ContextMenuEntry::Header(_) => None,
                })
                .collect()
        };

        for lang in [Lang::ZhCn, Lang::EnUs] {
            let items = menu_items(lang, true, true, true);
            assert!(!items.is_empty());
            let actions = collect_actions(items);

            assert!(actions.iter().any(|a| matches!(a, ContextMenuAction::OpenSystemTool(SystemTool::Run))));
            assert!(actions.iter().any(|a| matches!(a, ContextMenuAction::OpenSystemTool(SystemTool::Search))));
            assert!(actions.iter().any(|a| matches!(
                a,
                ContextMenuAction::OpenSystemTool(SystemTool::Terminal { administrator: false })
            )));
            assert!(actions.iter().any(|a| matches!(
                a,
                ContextMenuAction::OpenSystemTool(SystemTool::Terminal { administrator: true })
            )));
            assert!(actions.iter().any(|a| matches!(a, ContextMenuAction::OpenCmd("explorer.exe"))));
            assert!(actions.iter().any(|a| matches!(a, ContextMenuAction::ShowDesktop)));

            for action in &actions {
                match action {
                    ContextMenuAction::OpenUri(uri) => {
                        assert!(uri.starts_with("ms-settings:"), "unexpected URI: {uri}");
                        assert!(action.grants_external_foreground());
                    }
                    ContextMenuAction::OpenSystemTool(_) | ContextMenuAction::OpenCmd(_) => {
                        assert!(action.grants_external_foreground());
                    }
                    _ => {}
                }
            }

            if let Some(sys_root) = std::env::var_os("SystemRoot").map(PathBuf::from) {
                let sys32 = sys_root.join("System32");
                if sys32.is_dir() {
                    for action in &actions {
                        if let ContextMenuAction::OpenSystemTool(SystemTool::Open(exe)) = action {
                            let target = resolve_system_tool_path(&sys32, exe);
                            assert!(target.is_file(), "missing System32 tool: {}", target.display());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn system_tool_path_and_mmc_fallback_resolution_works() {
        let sys = Path::new(r"C:\Windows\System32");
        assert_eq!(
            resolve_system_tool_path(sys, "devmgmt.msc"),
            PathBuf::from(r"C:\Windows\System32\devmgmt.msc")
        );
        assert!(is_mmc_snapin("devmgmt.msc"));
        assert!(is_mmc_snapin("DiskMgmt.MSC"));
        assert!(!is_mmc_snapin("taskmgr.exe"));

        let spaced = Path::new(r"C:\Program Files\Custom\snapin.msc");
        assert_eq!(
            format_mmc_snapin_args(spaced),
            "\"C:\\Program Files\\Custom\\snapin.msc\""
        );
    }

    #[test]
    fn terminal_candidates_and_uac_cancel_fallback_policy_work() {
        let sys = Path::new(r"C:\Windows\System32");
        let wt = PathBuf::from(r"C:\Users\demo\AppData\Local\Microsoft\WindowsApps\wt.exe");
        let ps = sys.join(r"WindowsPowerShell\v1.0\powershell.exe");

        assert_eq!(
            terminal_candidates_with(sys, Some(wt.clone()), true),
            vec![wt.clone(), ps.clone()]
        );
        assert_eq!(
            terminal_candidates_with(sys, Some(wt), false),
            vec![ps.clone()]
        );
        assert_eq!(terminal_candidates_with(sys, None, true), vec![ps]);

        assert!(!should_fallback_elevated_terminal(5)); // UAC cancel
        assert!(should_fallback_elevated_terminal(2)); // ERROR_FILE_NOT_FOUND
        assert!(should_fallback_elevated_terminal(31)); // SE_ERR_NOASSOC
        assert!(!should_fallback_elevated_terminal(33)); // success (> 32)
    }
}
