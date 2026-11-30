use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::context_menu::{ContextMenuAction, ContextMenuEntry, ContextMenuRequest, MenuIcon};
use crate::i18n::{strings, Lang};
use crate::native::power::PowerAction;
use crate::native::{
    is_current_process_elevated, shell_exec_via_explorer, shell_open_deelevated, to_wide,
    try_shell_open,
};

#[derive(Debug, Clone, Copy)]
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
    let Some(windows) = std::env::var_os("SystemRoot").map(PathBuf::from) else {
        return false;
    };
    let system = windows.join("System32");
    let explorer = windows.join("explorer.exe");
    match tool {
        SystemTool::Open(exe) => shell_open_deelevated(&system.join(exe).to_string_lossy(), None),
        SystemTool::Terminal { administrator } => launch_terminal(&system, administrator),
        // These are the shell destinations of Windows' own Win+X shortcuts.
        SystemTool::Search => shell_open_deelevated(
            &explorer.to_string_lossy(),
            Some("shell:::{2559a1f8-21d7-11d4-bdaf-00c04f60b9f0}"),
        ),
        SystemTool::Run => shell_open_deelevated(
            &explorer.to_string_lossy(),
            Some("shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}"),
        ),
    }
}

fn launch_terminal(system: &Path, administrator: bool) -> bool {
    let (terminal, is_windows_terminal) = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|dir| dir.join(r"Microsoft\WindowsApps\wt.exe"))
        .filter(|alias| alias.exists())
        .map(|alias| (alias, true))
        .unwrap_or_else(|| (
            system.join(r"WindowsPowerShell\v1.0\powershell.exe"),
            false,
        ));
    if administrator {
        let path = to_wide(&terminal.to_string_lossy());
        let result = unsafe {
            ShellExecuteW(
                HWND::default(),
                w!("runas"),
                PCWSTR(path.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        return result.0 as isize > 32;
    }

    let elevated = is_current_process_elevated();
    let open = |path: &Path| {
        let target = path.to_string_lossy();
        if elevated {
            shell_exec_via_explorer(&target, None, None, None)
        } else {
            try_shell_open(&target, None)
        }
    };
    open(&terminal)
        || (is_windows_terminal && open(&system.join(r"WindowsPowerShell\v1.0\powershell.exe")))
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
}
