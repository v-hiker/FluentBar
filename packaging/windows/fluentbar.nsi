; FluentBar Windows NSIS Installer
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
  !define PRODUCT_VERSION "0.0.4"
!endif
!ifndef VI_PRODUCT_VERSION
  !define VI_PRODUCT_VERSION "0.0.4.0"
!endif
!ifndef MAIN_EXE
  !define MAIN_EXE "..\..\target\x86_64-pc-windows-gnu\release\fluentbar.exe"
!endif
!ifndef APP_ICON
  !define APP_ICON "..\..\assets\fluentbar.ico"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "..\..\dist\FluentBar-x64-setup.exe"
!endif

!define PRODUCT_NAME "FluentBar"
!define PRODUCT_PUBLISHER "FluentBar"
!define PRODUCT_HOMEPAGE "https://github.com/v-hiker/FluentBar"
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

LangString MsgWrongArch ${LANG_SIMPCHINESE} "FluentBar 仅支持 64 位 (x64) Windows。"
LangString MsgWrongArch ${LANG_ENGLISH} "FluentBar requires 64-bit (x64) Windows."

LangString MsgDowngrade ${LANG_SIMPCHINESE} "当前已安装更新版本的 FluentBar ($0)。如需安装旧版本 (${PRODUCT_VERSION})，请先卸载现有版本。"
LangString MsgDowngrade ${LANG_ENGLISH} "A newer version of FluentBar ($0) is already installed. Uninstall it first before installing ${PRODUCT_VERSION}."

LangString MsgUnsafeDir ${LANG_SIMPCHINESE} "所选目录不受管理员权限保护（其他本地账户或普通进程可能修改其中文件，将无法启用免 UAC 管理员开机自启）。$\r$\n$\r$\n建议安装到 Program Files。仍要继续安装到该位置吗？"
LangString MsgUnsafeDir ${LANG_ENGLISH} "The selected folder is not protected by administrator permissions (standard processes could modify files there, and seamless admin autostart will be disabled).$\r$\n$\r$\nInstalling to Program Files is recommended. Continue with this folder anyway?"

LangString MsgRestoreFailed ${LANG_SIMPCHINESE} "无法停止正在运行的 FluentBar 或恢复 Windows 任务栏。请先手动退出 FluentBar 后重试。"
LangString MsgRestoreFailed ${LANG_ENGLISH} "Could not stop the running FluentBar instance or restore the Windows taskbar. Please exit FluentBar and retry."

LangString MsgCopyRetry ${LANG_SIMPCHINESE} "无法写入 $INSTDIR\FluentBar.exe（可能正被安全软件或其它程序占用）。$\r$\n$\r$\n关闭占用程序后点击“重试”，或点击“取消”中止安装。"
LangString MsgCopyRetry ${LANG_ENGLISH} "Could not write $INSTDIR\FluentBar.exe (it may be locked by antivirus or another process).$\r$\n$\r$\nClose the locking process and click Retry, or Cancel to abort."

LangString MsgPrepareDirFailed ${LANG_SIMPCHINESE} "无法创建或加固安装目录：$INSTDIR。请检查路径权限或更换到 Program Files。"
LangString MsgPrepareDirFailed ${LANG_ENGLISH} "Could not create or harden installation directory: $INSTDIR. Check permissions or choose Program Files."

LangString MsgUninstTitle ${LANG_SIMPCHINESE} "卸载 FluentBar"
LangString MsgUninstTitle ${LANG_ENGLISH} "Uninstall FluentBar"

LangString MsgUninstSubtitle ${LANG_SIMPCHINESE} "将从系统移除 FluentBar、恢复 Windows 原生任务栏并清理开机自启项。"
LangString MsgUninstSubtitle ${LANG_ENGLISH} "Remove FluentBar, restore the native Windows taskbar, and clean up autostart entries."

LangString MsgUninstBody ${LANG_SIMPCHINESE} "将从以下位置卸载 FluentBar：$\r$\n$INSTDIR"
LangString MsgUninstBody ${LANG_ENGLISH} "FluentBar will be uninstalled from:$\r$\n$INSTDIR"

LangString MsgDeleteAppData ${LANG_SIMPCHINESE} "同时删除用户配置文件和更新缓存 (%APPDATA%\FluentBar)"
LangString MsgDeleteAppData ${LANG_ENGLISH} "Also delete user configuration and update cache (%APPDATA%\FluentBar)"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(MsgWrongArch)"
    SetErrorLevel 216
    Abort
  ${EndIf}

  SetShellVarContext all
  SetRegView 64

  ${If} $INSTDIR == "${PLACEHOLDER_INSTALL_DIR}"
    StrCpy $INSTDIR "$PROGRAMFILES64\${PRODUCT_NAME}"
    ReadRegStr $0 HKLM "${INSTALL_REG_KEY}" "InstallLocation"
    ${If} $0 != ""
      StrCpy $INSTDIR $0
    ${Else}
      ReadRegStr $0 HKLM "${UNINST_REG_KEY}" "InstallLocation"
      ${If} $0 != ""
        StrCpy $INSTDIR $0
      ${EndIf}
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
  File "/oname=$PLUGINSDIR\FluentBar.exe" "${MAIN_EXE}"

  ; Check downgrade when an existing installation is present in passive/silent/update modes
  ReadRegStr $0 HKLM "${UNINST_REG_KEY}" "DisplayVersion"
  ${If} $0 != ""
    ExecWait '"$PLUGINSDIR\FluentBar.exe" --compare-version "$0"' $1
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
  ${If} ${Silent}
  ${OrIf} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    Return
  ${EndIf}
  ExecWait '"$PLUGINSDIR\FluentBar.exe" --check-install-dir "$INSTDIR"' $0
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
  ExecWait '"$INSTDIR\FluentBar.exe" --launch-installed'
FunctionEnd

Section "Install" SecInstall
  SetOutPath "$PLUGINSDIR"

  ; Gracefully stop any running FluentBar and restore native taskbar first.
  ExecWait '"$PLUGINSDIR\FluentBar.exe" --restore' $0
  ${If} $0 != 0
    ${If} ${Silent}
      SetErrorLevel $0
      Quit
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "$(MsgRestoreFailed)"
      Abort
    ${EndIf}
  ${EndIf}

  ; Create or harden the target directory when safe/owned by FluentBar.
  ExecWait '"$PLUGINSDIR\FluentBar.exe" --prepare-install-dir "$INSTDIR"' $0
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

  ; Retry copying FluentBar.exe briefly in case AV or Windows delays handle release.
  StrCpy $R1 0
  copy_retry:
    ClearErrors
    File "/oname=$INSTDIR\FluentBar.exe" "${MAIN_EXE}"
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

  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Register 64-bit installation & uninstall metadata
  WriteRegStr HKLM "${INSTALL_REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${INSTALL_REG_KEY}" "Version" "${PRODUCT_VERSION}"

  WriteRegStr HKLM "${UNINST_REG_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "Publisher" "${PRODUCT_PUBLISHER}"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINST_REG_KEY}" "DisplayIcon" "$\"$INSTDIR\FluentBar.exe$\""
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
    CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}.lnk" "$INSTDIR\FluentBar.exe" "" "$INSTDIR\FluentBar.exe" 0
  ${EndIf}

  ; Migrate any enabled autostart entry to the installed path (and protected task if elevated).
  ExecWait '"$INSTDIR\FluentBar.exe" --refresh-autostart'
SectionEnd

Function .onInstSuccess
  ${If} $RelaunchMode = 1
    ${If} $PassiveMode = 1
    ${OrIf} ${Silent}
      ExecWait '"$INSTDIR\FluentBar.exe" --launch-installed $LaunchArgs'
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
  ${If} ${FileExists} "$INSTDIR\FluentBar.exe"
    ExecWait '"$INSTDIR\FluentBar.exe" --restore' $0
    ${If} $0 != 0
      ${If} ${Silent}
        SetErrorLevel $0
        Quit
      ${Else}
        MessageBox MB_OK|MB_ICONSTOP "$(MsgRestoreFailed)"
        Abort
      ${EndIf}
    ${EndIf}
    ExecWait '"$INSTDIR\FluentBar.exe" --remove-autostart'
  ${EndIf}

  Delete "$INSTDIR\FluentBar.exe"
  Delete "$INSTDIR\fluentbar.old.exe"
  Delete "$INSTDIR\fluentbar.old.*.exe"
  Delete "$INSTDIR\fluentbar.*.tmp"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${PRODUCT_NAME}.lnk"
  Delete "$DESKTOP\${PRODUCT_NAME}.lnk"

  DeleteRegKey HKLM "${UNINST_REG_KEY}"
  DeleteRegKey HKLM "${INSTALL_REG_KEY}"

  ${If} $DeleteAppData = 1
    SetShellVarContext current
    RMDir /r "$APPDATA\FluentBar"
  ${EndIf}
SectionEnd
