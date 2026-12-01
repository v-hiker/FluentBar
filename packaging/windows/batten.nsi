; Batten Windows NSIS Installer
Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2

SetCompressor /SOLID lzma
RequestExecutionLevel admin

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!insertmacro GetParameters
!insertmacro GetOptions
!insertmacro GetSize
!insertmacro un.GetParameters
!insertmacro un.GetOptions
!include "x64.nsh"
!include "nsDialogs.nsh"

!ifndef PRODUCT_VERSION
  !error "Pass PRODUCT_VERSION using scripts/build-installer.ps1"
!endif
!ifndef VI_PRODUCT_VERSION
  !error "Pass VI_PRODUCT_VERSION using scripts/build-installer.ps1"
!endif
!ifndef MAIN_EXE
  !define MAIN_EXE "..\..\target\x86_64-pc-windows-gnu\release\batten.exe"
!endif
!ifndef APP_ICON
  !define APP_ICON "..\..\assets\batten.ico"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "..\..\dist\Batten-x64-setup.exe"
!endif

!define PRODUCT_NAME "Batten"
!define PRODUCT_PUBLISHER "Batten"
!define PRODUCT_HOMEPAGE "https://github.com/v-hiker/FluentBar"
; Keep the Windows product identity when upgrading existing installations.
!define INSTALL_REG_KEY "Software\FluentBar"
!define UNINST_REG_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FluentBar"
!define PLACEHOLDER_INSTALL_DIR "placeholder\${PRODUCT_NAME}"

Name "${PRODUCT_NAME}"
OutFile "${OUT_FILE}"
InstallDir "${PLACEHOLDER_INSTALL_DIR}"
BrandingText "${PRODUCT_NAME} ${PRODUCT_VERSION}"

VIProductVersion "${VI_PRODUCT_VERSION}"
VIAddVersionKey "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey "FileDescription" "${PRODUCT_NAME} Installer"
VIAddVersionKey "CompanyName" "${PRODUCT_PUBLISHER}"
VIAddVersionKey "LegalCopyright" "MIT License"
VIAddVersionKey "FileVersion" "${PRODUCT_VERSION}"
VIAddVersionKey "ProductVersion" "${PRODUCT_VERSION}"

!define MUI_ICON "${APP_ICON}"
!define MUI_UNICON "${APP_ICON}"
!define MUI_ABORTWARNING

Var PassiveMode
Var UpdateMode
Var RelaunchMode
Var NoShortcutMode
Var LaunchArgs
Var DeleteAppData
Var UninstDialog
Var UninstDeleteCheckbox
Var LegacyInstallDir
Var RegisteredInstallDir

; Pages
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassiveOrUpdate
!insertmacro MUI_PAGE_WELCOME

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassiveOrUpdate
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE VerifyDirectorySecurity
!insertmacro MUI_PAGE_DIRECTORY

!define MUI_PAGE_CUSTOMFUNCTION_SHOW OnInstFilesShow
!insertmacro MUI_PAGE_INSTFILES

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchInstalledApp
!insertmacro MUI_PAGE_FINISH

UninstPage custom un.ConfirmPageCreate un.ConfirmPageLeave
!insertmacro MUI_UNPAGE_INSTFILES

; Languages
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

LangString MsgWrongArch ${LANG_SIMPCHINESE} "Batten 仅支持 64 位 (x64) Windows。"
LangString MsgWrongArch ${LANG_ENGLISH} "Batten requires 64-bit (x64) Windows."

LangString MsgDowngrade ${LANG_SIMPCHINESE} "当前已安装更新版本的 Batten ($0)。如需安装旧版本 (${PRODUCT_VERSION})，请先卸载现有版本。"
LangString MsgDowngrade ${LANG_ENGLISH} "A newer version of Batten ($0) is already installed. Uninstall it first before installing ${PRODUCT_VERSION}."

LangString MsgUnsafeDir ${LANG_SIMPCHINESE} "所选目录不受管理员权限保护（其他本地账户或普通进程可能修改其中文件，将无法启用免 UAC 管理员开机自启）。$\r$\n$\r$\n建议安装到 Program Files。仍要继续安装到该位置吗？"
LangString MsgUnsafeDir ${LANG_ENGLISH} "The selected folder is not protected by administrator permissions (standard processes could modify files there, and seamless admin autostart will be disabled).$\r$\n$\r$\nInstalling to Program Files is recommended. Continue with this folder anyway?"

LangString MsgRestoreFailed ${LANG_SIMPCHINESE} "无法停止正在运行的 Batten 或恢复 Windows 任务栏。请先手动退出 Batten 后重试。"
LangString MsgRestoreFailed ${LANG_ENGLISH} "Could not stop the running Batten instance or restore the Windows taskbar. Please exit Batten and retry."

LangString MsgCopyRetry ${LANG_SIMPCHINESE} "无法写入 $INSTDIR\Batten.exe（可能正被安全软件或其它程序占用）。$\r$\n$\r$\n关闭占用程序后点击“重试”，或点击“取消”中止安装。"
LangString MsgCopyRetry ${LANG_ENGLISH} "Could not write $INSTDIR\Batten.exe (it may be locked by antivirus or another process).$\r$\n$\r$\nClose the locking process and click Retry, or Cancel to abort."

LangString MsgPrepareDirFailed ${LANG_SIMPCHINESE} "无法创建或加固安装目录：$INSTDIR。请检查路径权限或更换到 Program Files。"
LangString MsgPrepareDirFailed ${LANG_ENGLISH} "Could not create or harden installation directory: $INSTDIR. Check permissions or choose Program Files."
LangString MsgExistingDir ${LANG_SIMPCHINESE} "Batten 将在现有位置升级：$RegisteredInstallDir。如需更换安装位置，请先卸载现有版本并保留用户配置。"
LangString MsgExistingDir ${LANG_ENGLISH} "Batten upgrades the existing installation at $RegisteredInstallDir. To move it, first uninstall the existing version and keep your user settings."
LangString MsgAutostartFailed ${LANG_SIMPCHINESE} "无法更新开机自启项。请检查相关计划任务或注册表项的权限后重试。"
LangString MsgAutostartFailed ${LANG_ENGLISH} "Could not update the autostart entry. Check permissions on its scheduled task or registry entry, then retry."

LangString MsgUninstTitle ${LANG_SIMPCHINESE} "卸载 Batten"
LangString MsgUninstTitle ${LANG_ENGLISH} "Uninstall Batten"

LangString MsgUninstSubtitle ${LANG_SIMPCHINESE} "将从系统移除 Batten、恢复 Windows 原生任务栏并清理开机自启项。"
LangString MsgUninstSubtitle ${LANG_ENGLISH} "Remove Batten, restore the native Windows taskbar, and clean up autostart entries."

LangString MsgUninstBody ${LANG_SIMPCHINESE} "将从以下位置卸载 Batten：$\r$\n$INSTDIR"
LangString MsgUninstBody ${LANG_ENGLISH} "Batten will be uninstalled from:$\r$\n$INSTDIR"

LangString MsgDeleteAppData ${LANG_SIMPCHINESE} "同时删除当前用户的配置文件和更新缓存"
LangString MsgDeleteAppData ${LANG_ENGLISH} "Also delete the current user's configuration and update cache"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(MsgWrongArch)"
    SetErrorLevel 216
    Abort
  ${EndIf}

  SetShellVarContext all
  SetRegView 64
  StrCpy $LegacyInstallDir ""
  ReadRegStr $RegisteredInstallDir HKLM "${INSTALL_REG_KEY}" "InstallLocation"
  ${If} $RegisteredInstallDir == ""
    ReadRegStr $RegisteredInstallDir HKLM "${UNINST_REG_KEY}" "InstallLocation"
  ${EndIf}
  ${If} $RegisteredInstallDir != ""
  ${AndIf} ${FileExists} "$RegisteredInstallDir\uninstall.exe"
    GetFullPathName $RegisteredInstallDir "$RegisteredInstallDir\."
    ReadRegStr $0 HKLM "${UNINST_REG_KEY}" "DisplayName"
    ${If} $0 == "FluentBar"
      StrCpy $LegacyInstallDir $RegisteredInstallDir
    ${EndIf}
    ${If} $INSTDIR != "${PLACEHOLDER_INSTALL_DIR}"
      GetFullPathName $0 "$INSTDIR\."
      ${If} $0 != $RegisteredInstallDir
        MessageBox MB_OK|MB_ICONSTOP "$(MsgExistingDir)" /SD IDOK
        SetErrorLevel 4
        Quit
      ${EndIf}
    ${EndIf}
    StrCpy $INSTDIR $RegisteredInstallDir
  ${Else}
    StrCpy $RegisteredInstallDir ""
    ${If} $INSTDIR == "${PLACEHOLDER_INSTALL_DIR}"
      StrCpy $INSTDIR "$PROGRAMFILES64\${PRODUCT_NAME}"
    ${EndIf}
  ${EndIf}

  StrCpy $PassiveMode 0
  StrCpy $UpdateMode 0
  StrCpy $RelaunchMode 0
  StrCpy $NoShortcutMode 0
  StrCpy $LaunchArgs ""

  ${GetParameters} $R0

  ClearErrors
  ${GetOptions} $R0 "/P" $0
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}

  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $0
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}

  ClearErrors
  ${GetOptions} $R0 "/R" $0
  ${IfNot} ${Errors}
    StrCpy $RelaunchMode 1
  ${EndIf}

  ClearErrors
  ${GetOptions} $R0 "/NS" $0
  ${IfNot} ${Errors}
    StrCpy $NoShortcutMode 1
  ${EndIf}

  ClearErrors
  ${GetOptions} $R0 "/ARGS=" $LaunchArgs
  ${If} ${Errors}
    StrCpy $LaunchArgs ""
  ${EndIf}

  InitPluginsDir
  File "/oname=$PLUGINSDIR\Batten.exe" "${MAIN_EXE}"

  ; Check downgrade when an existing installation is present in passive/silent/update modes
  ReadRegStr $0 HKLM "${UNINST_REG_KEY}" "DisplayVersion"
  ${If} $0 != ""
    ExecWait '"$PLUGINSDIR\Batten.exe" --compare-version "$0"' $1
    ${If} $1 = 2
      ${If} ${Silent}
        SetErrorLevel 2
        Quit
      ${Else}
        MessageBox MB_OK|MB_ICONSTOP "$(MsgDowngrade)"
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

Function SkipIfPassive
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
FunctionEnd

Function SkipIfPassiveOrUpdate
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    Abort
  ${EndIf}
FunctionEnd

Function VerifyDirectorySecurity
  ${If} $RegisteredInstallDir != ""
    GetFullPathName $0 "$INSTDIR\."
    ${If} $0 != $RegisteredInstallDir
      MessageBox MB_OK|MB_ICONSTOP "$(MsgExistingDir)"
      Abort
    ${EndIf}
    StrCpy $INSTDIR $RegisteredInstallDir
  ${EndIf}
  ${If} ${Silent}
  ${OrIf} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    Return
  ${EndIf}
  ExecWait '"$PLUGINSDIR\Batten.exe" --check-install-dir "$INSTDIR"' $0
  ${If} $0 != 0
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "$(MsgUnsafeDir)" IDYES dir_security_ok
    Abort
    dir_security_ok:
  ${EndIf}
FunctionEnd

Function OnInstFilesShow
  ${If} $PassiveMode = 1
    SetAutoClose true
  ${EndIf}
FunctionEnd

Function LaunchInstalledApp
  ExecWait '"$INSTDIR\Batten.exe" --launch-installed'
FunctionEnd

!macro UpdateAutostart Argument
  autostart_retry:
    ClearErrors
    ExecWait '"$INSTDIR\Batten.exe" ${Argument}' $0
    ${If} ${Errors}
      StrCpy $0 5
    ${EndIf}
    ${If} $0 != 0
      ${IfNot} ${Silent}
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(MsgAutostartFailed)" IDRETRY autostart_retry
      ${EndIf}
      SetErrorLevel $0
      Quit
    ${EndIf}
!macroend

Section "Install" SecInstall
  SetOutPath "$PLUGINSDIR"

  ; Gracefully stop any running Batten and restore native taskbar first.
  ExecWait '"$PLUGINSDIR\Batten.exe" --restore' $0
  ${If} $0 != 0
    ${If} ${Silent}
      SetErrorLevel $0
      Quit
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "$(MsgRestoreFailed)"
      Abort
    ${EndIf}
  ${EndIf}

  ; Create or harden the target directory when safe/owned by Batten.
  ExecWait '"$PLUGINSDIR\Batten.exe" --prepare-install-dir "$INSTDIR"' $0
  ${If} $0 != 0
    ${If} ${Silent}
      SetErrorLevel $0
      Quit
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "$(MsgPrepareDirFailed)"
      Abort
    ${EndIf}
  ${EndIf}

  SetOutPath "$INSTDIR"

  ; Retry copying Batten.exe briefly in case AV or Windows delays handle release.
  StrCpy $R1 0
  copy_retry:
    ClearErrors
    File "/oname=$INSTDIR\Batten.exe" "${MAIN_EXE}"
    ${If} ${Errors}
      IntOp $R1 $R1 + 1
      ${If} $R1 <= 10
        Sleep 300
        Goto copy_retry
      ${EndIf}
      ${If} ${Silent}
        SetErrorLevel 5
        Quit
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(MsgCopyRetry)" IDRETRY copy_retry
      Abort
    ${EndIf}

  ; Keep the previous installation and its registration available until autostart can follow Batten.
  !insertmacro UpdateAutostart "--refresh-autostart"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Register 64-bit installation & uninstall metadata
  WriteRegStr HKLM "${INSTALL_REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${INSTALL_REG_KEY}" "Version" "${PRODUCT_VERSION}"

  WriteRegStr HKLM "${UNINST_REG_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "Publisher" "${PRODUCT_PUBLISHER}"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "DisplayIcon" "$\"$INSTDIR\Batten.exe$\""
  WriteRegStr HKLM "${UNINST_REG_KEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegStr HKLM "${UNINST_REG_KEY}" "QuietUninstallString" "$\"$INSTDIR\uninstall.exe$\" /S"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "URLInfoAbout" "${PRODUCT_HOMEPAGE}"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "URLUpdateInfo" "${PRODUCT_HOMEPAGE}/releases"
  WriteRegDWORD HKLM "${UNINST_REG_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINST_REG_KEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKLM "${UNINST_REG_KEY}" "EstimatedSize" $0

  ${If} $NoShortcutMode <> 1
    CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}.lnk" "$INSTDIR\Batten.exe" "" "$INSTDIR\Batten.exe" 0
  ${EndIf}

  ${If} $LegacyInstallDir != ""
  ${AndIf} $LegacyInstallDir == $INSTDIR
    Delete "$INSTDIR\FluentBar.exe"
    Delete "$SMPROGRAMS\FluentBar.lnk"
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ${If} $RelaunchMode = 1
    ${If} $PassiveMode = 1
    ${OrIf} ${Silent}
      ExecWait '"$INSTDIR\Batten.exe" --launch-installed $LaunchArgs'
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.onInit
  SetShellVarContext all
  SetRegView 64
  StrCpy $DeleteAppData 0
  ${un.GetParameters} $R0
  ClearErrors
  ${un.GetOptions} $R0 "/DELETEDATA" $0
  ${IfNot} ${Errors}
    StrCpy $DeleteAppData 1
  ${EndIf}
FunctionEnd

Function un.ConfirmPageCreate
  !insertmacro MUI_HEADER_TEXT "$(MsgUninstTitle)" "$(MsgUninstSubtitle)"
  nsDialogs::Create 1018
  Pop $UninstDialog
  ${If} $UninstDialog == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 36u "$(MsgUninstBody)"
  Pop $0

  ${NSD_CreateCheckbox} 0 46u 100% 14u "$(MsgDeleteAppData)"
  Pop $UninstDeleteCheckbox
  ${If} $DeleteAppData = 1
    ${NSD_Check} $UninstDeleteCheckbox
  ${EndIf}

  nsDialogs::Show
FunctionEnd

Function un.ConfirmPageLeave
  ${NSD_GetState} $UninstDeleteCheckbox $DeleteAppData
FunctionEnd

Section "Uninstall"
  ${If} ${FileExists} "$INSTDIR\Batten.exe"
    ExecWait '"$INSTDIR\Batten.exe" --restore' $0
    ${If} $0 != 0
      ${If} ${Silent}
        SetErrorLevel $0
        Quit
      ${Else}
        MessageBox MB_OK|MB_ICONSTOP "$(MsgRestoreFailed)"
        Abort
      ${EndIf}
    ${EndIf}
    !insertmacro UpdateAutostart "--remove-autostart"
  ${EndIf}

  Delete "$INSTDIR\Batten.exe"
  Delete "$INSTDIR\batten.old.exe"
  Delete "$INSTDIR\batten.old.*.exe"
  Delete "$INSTDIR\batten.*.tmp"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${PRODUCT_NAME}.lnk"
  Delete "$DESKTOP\${PRODUCT_NAME}.lnk"

  DeleteRegKey HKLM "${UNINST_REG_KEY}"
  DeleteRegKey HKLM "${INSTALL_REG_KEY}"

  ${If} $DeleteAppData = 1
    SetShellVarContext current
    ${If} ${FileExists} "$APPDATA\Batten"
      RMDir /r "$APPDATA\Batten"
    ${ElseIf} ${FileExists} "$APPDATA\FluentBar\*.*"
      RMDir /r "$APPDATA\FluentBar"
    ${EndIf}
  ${EndIf}
SectionEnd
