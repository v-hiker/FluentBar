use std::fmt::Display;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Mutex;

use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_BUSY, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT,
    SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND,
};

use crate::i18n::{strings, Lang};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PowerAction {
    Lock,
    SignOut,
    Sleep,
    Hibernate,
    Restart,
    Shutdown,
}

struct ShutdownPrivilege {
    token: OwnedHandle,
    previous: TOKEN_PRIVILEGES,
}

impl ShutdownPrivilege {
    fn enable() -> Result<Self> {
        unsafe {
            let mut luid = LUID::default();
            LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut luid)?;
            let mut token = HANDLE::default();
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            )?;
            let mut guard = Self {
                token: OwnedHandle::from_raw_handle(token.0),
                previous: TOKEN_PRIVILEGES::default(),
            };
            let requested = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            let mut returned = 0;
            AdjustTokenPrivileges(
                token,
                false,
                Some(&requested),
                size_of::<TOKEN_PRIVILEGES>() as u32,
                Some(&mut guard.previous),
                Some(&mut returned),
            )?;
            // AdjustTokenPrivileges can succeed without assigning the requested privilege.
            GetLastError().ok()?;
            Ok(guard)
        }
    }
}

impl Drop for ShutdownPrivilege {
    fn drop(&mut self) {
        if self.previous.PrivilegeCount != 0 {
            unsafe {
                let restored = AdjustTokenPrivileges(
                    HANDLE(self.token.as_raw_handle()),
                    false,
                    Some(&self.previous),
                    0,
                    None,
                    None,
                )
                .and_then(|_| GetLastError().ok());
                if let Err(error) = restored {
                    eprintln!("FluentBar could not restore the shutdown privilege: {error}");
                }
            }
        }
    }
}

pub fn execute(action: PowerAction) -> Result<()> {
    static ACTIVE_POWER_REQUEST: Mutex<()> = Mutex::new(());
    let _guard = ACTIVE_POWER_REQUEST.try_lock().map_err(|_| ERROR_BUSY)?;
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    match action {
        PowerAction::Lock => unsafe { LockWorkStation() },
        PowerAction::SignOut => unsafe { ExitWindowsEx(EWX_LOGOFF, reason) },
        PowerAction::Sleep | PowerAction::Hibernate => {
            let _privilege = ShutdownPrivilege::enable()?;
            unsafe { SetSuspendState(action == PowerAction::Hibernate, false, false).ok() }
        }
        PowerAction::Restart | PowerAction::Shutdown => {
            let _privilege = ShutdownPrivilege::enable()?;
            let flags = if action == PowerAction::Restart {
                EWX_REBOOT
            } else {
                EWX_POWEROFF
            };
            unsafe { ExitWindowsEx(flags, reason) }
        }
    }
}

pub fn request(action: PowerAction, lang: Lang) {
    let worker = std::thread::Builder::new()
        .name("fluentbar-power".into())
        .spawn(move || {
            if let Err(error) = execute(action) {
                show_error(action, lang, &error);
            }
        });
    if let Err(error) = worker {
        show_error(action, lang, &error);
    }
}

fn show_error(action: PowerAction, lang: Lang, error: &impl Display) {
    let zh = lang == Lang::ZhCn;
    let s = strings(lang);
    let label = match action {
        PowerAction::Lock => s.lock_screen,
        PowerAction::SignOut if zh => "注销",
        PowerAction::SignOut => "Sign out",
        PowerAction::Sleep => s.sleep_pc,
        PowerAction::Hibernate if zh => "休眠",
        PowerAction::Hibernate => "Hibernate",
        PowerAction::Restart => s.restart_pc,
        PowerAction::Shutdown => s.shutdown_pc,
    };
    let message = if zh {
        format!("无法执行“{label}”。\n\n{error}")
    } else {
        format!("Could not complete the power action \"{label}\".\n\n{error}")
    };
    let message = super::to_wide(&message);
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            windows::core::w!("FluentBar"),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        );
    }
}
