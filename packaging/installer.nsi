; SPDX-License-Identifier: MIT
Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "nsDialogs.nsh"
!include "Sections.nsh"

!ifndef PAYLOAD
  !error "Define PAYLOAD as an absolute path to the staged portable files."
!endif
!ifndef OUTPUT
  !error "Define OUTPUT as an absolute path for the installer."
!endif
!ifndef VERSION
  !define VERSION "0.3.4"
!endif
!ifndef ICON
  !define ICON "../assets/NotepadCP.ico"
!endif

; File accepts a compiler-host path, unlike SetOutPath/Delete which describe
; the Windows install target. Native MakeNSIS does not split mixed separators.
!ifdef NSIS_WIN32_MAKENSIS
  !define NCP_SOURCE_SEP "\"
!else
  !define NCP_SOURCE_SEP "/"
!endif

Name "NotepadCP ${VERSION}"
Caption "$(SetupCaption)"
BrandingText " "
SetFont "Segoe UI" 9
OutFile "${OUTPUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\NotepadCP"
SetCompressor /SOLID lzma
ShowInstDetails nevershow
ShowUninstDetails show

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_CUSTOMFUNCTION_GUIINIT SetupGuiInit
Page custom SetupHome SetupHomeLeave
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowSetupProgress
!insertmacro MUI_PAGE_INSTFILES
Page custom SetupComplete SetupCompleteLeave
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

LangString CoreName ${LANG_ENGLISH} "NotepadCP (required)"
LangString CoreName ${LANG_SIMPCHINESE} "NotepadCP（必选）"
LangString ShortcutName ${LANG_ENGLISH} "Create a desktop shortcut"
LangString ShortcutName ${LANG_SIMPCHINESE} "创建桌面快捷方式"
LangString RunName ${LANG_ENGLISH} "Run NotepadCP now"
LangString RunName ${LANG_SIMPCHINESE} "立即运行 NotepadCP"

LangString EditorBusyPrompt ${LANG_ENGLISH} "The installed NotepadCP is still running or its files are in use.$\r$\n$\r$\nChoose Yes to ask NotepadCP to close normally and continue. Unsaved changes can still be saved or cancelled in the editor. Choose No to cancel setup."
LangString EditorBusyPrompt ${LANG_SIMPCHINESE} "已安装的 NotepadCP 仍在运行，或程序文件正在使用。$\r$\n$\r$\n选「是」可请求编辑器正常退出并继续安装。未保存的内容仍会在编辑器内提示处理。选「否」取消安装。"
LangString EditorCheckPrompt ${LANG_ENGLISH} "Setup could not verify that the installed NotepadCP is closed. Check the editor for unsaved changes and run setup again. No files were changed."
LangString EditorCheckPrompt ${LANG_SIMPCHINESE} "安装器未能确认已安装的 NotepadCP 已关闭。请检查编辑器是否有未保存的内容，再运行安装器。未修改安装文件。"
LangString SetupWaitTimeout ${LANG_ENGLISH} "NotepadCP did not exit within 60 seconds. Save any open changes and close the editor normally, then rerun setup. No installed files were changed."
LangString SetupWaitTimeout ${LANG_SIMPCHINESE} "60 秒内未能确认编辑器退出。请保存内容并正常关闭编辑器后重新运行安装器。未修改安装文件。"
LangString SetupWaitIdentity ${LANG_ENGLISH} "Setup could not verify the update process. Save any open changes, close NotepadCP, and rerun setup. No installed files were changed."
LangString SetupWaitIdentity ${LANG_SIMPCHINESE} "无法验证更新进程。请保存内容并正常关闭 NotepadCP 后重新运行安装器。未修改安装文件。"
LangString SetupEditorHint ${LANG_ENGLISH} "NotepadCP is open. Setup can close it before installing."
LangString SetupEditorHint ${LANG_SIMPCHINESE} "NotepadCP 正在运行，可以先关闭再安装。"
LangString SetupCloseAndInstall ${LANG_ENGLISH} "Close and install"
LangString SetupCloseAndInstall ${LANG_SIMPCHINESE} "关闭并安装"

LangString SetupCaption ${LANG_ENGLISH} "NotepadCP Setup"
LangString SetupCaption ${LANG_SIMPCHINESE} "安装 NotepadCP"
LangString SetupSubtitleText ${LANG_ENGLISH} "Version ${VERSION}  ·  Windows x64"
LangString SetupSubtitleText ${LANG_SIMPCHINESE} "版本 ${VERSION}  ·  Windows x64"
LangString SetupInstallLabel ${LANG_ENGLISH} "Install now"
LangString SetupInstallLabel ${LANG_SIMPCHINESE} "立即安装"
LangString SetupOptionsLabel ${LANG_ENGLISH} "Options  +"
LangString SetupOptionsLabel ${LANG_SIMPCHINESE} "自定义选项  +"
LangString SetupOptionsHide ${LANG_ENGLISH} "Options  −"
LangString SetupOptionsHide ${LANG_SIMPCHINESE} "收起选项  −"
LangString SetupPathLabel ${LANG_ENGLISH} "Installation folder (current Windows user)"
LangString SetupPathLabel ${LANG_SIMPCHINESE} "安装位置（当前 Windows 用户）"
LangString SetupBrowse ${LANG_ENGLISH} "Browse…"
LangString SetupBrowse ${LANG_SIMPCHINESE} "浏览…"
LangString SetupOpenFolder ${LANG_ENGLISH} "Open folder"
LangString SetupOpenFolder ${LANG_SIMPCHINESE} "打开目录"
LangString SetupPickFolder ${LANG_ENGLISH} "Choose where to install NotepadCP."
LangString SetupPickFolder ${LANG_SIMPCHINESE} "请选择 NotepadCP 的安装位置。"
LangString SetupPathHint ${LANG_ENGLISH} "A NotepadCP subfolder is used unless already selected."
LangString SetupPathHint ${LANG_SIMPCHINESE} "将使用所选目录下的 NotepadCP 子目录；若已选中则直接使用。"
LangString SetupLockedHint ${LANG_ENGLISH} "Updates use the existing folder. To move it, uninstall first."
LangString SetupLockedHint ${LANG_SIMPCHINESE} "覆盖安装沿用当前目录；如需更换位置，请先卸载。"
LangString SetupInvalidFolder ${LANG_ENGLISH} "Choose an empty NotepadCP folder on a local fixed drive. Network paths and linked folders are not supported. No files were changed."
LangString SetupInvalidFolder ${LANG_SIMPCHINESE} "请选择本地固定磁盘上的空 NotepadCP 目录，不支持网络路径或链接目录。未修改任何文件。"
LangString SetupProgressTitle ${LANG_ENGLISH} "Installing…"
LangString SetupProgressTitle ${LANG_SIMPCHINESE} "正在安装…"
LangString SetupCloseLabel ${LANG_ENGLISH} "Close setup"
LangString SetupCloseLabel ${LANG_SIMPCHINESE} "关闭安装器"
LangString SetupSuccessTitle ${LANG_ENGLISH} "Installation complete"
LangString SetupSuccessTitle ${LANG_SIMPCHINESE} "安装完成"
LangString SetupDoneLabel ${LANG_ENGLISH} "Done"
LangString SetupDoneLabel ${LANG_SIMPCHINESE} "完成"
LangString SetupShortcutFailed ${LANG_ENGLISH} "NotepadCP was installed, but the desktop shortcut could not be created."
LangString SetupShortcutFailed ${LANG_SIMPCHINESE} "NotepadCP 已安装，但未能创建桌面快捷方式。"

LangString SetupRunFailed ${LANG_ENGLISH} "NotepadCP was installed, but could not be started safely. Open NotepadCP from the Start menu."
LangString SetupRunFailed ${LANG_SIMPCHINESE} "NotepadCP 已安装，但未能安全启动。请从开始菜单打开 NotepadCP。"

Var SetupDialog
Var SetupLogo
Var SetupFont
Var SetupButtonFont
Var SetupSubtitle
Var SetupInstall
Var SetupOptionsButton
Var SetupOptionsOpen
Var SetupPathLabelHwnd
Var SetupPath
Var SetupBrowseButton
Var SetupPathHintHwnd
Var LockedTarget
Var SetupShortcut
Var SetupRun
Var SetupCompleteApplied
Var SetupSucceeded
Var SetupCompleteClosed

!define UninstallKey "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotepadCP"
!define OpenWithKey "Software\Classes\Applications\NotepadCP.exe"
!define OpenWithCommand '"$INSTDIR\NotepadCP.exe" -- "%1"'
!define OpenWithOwner "NotepadCPInstaller"


!define PackageMarker "NotepadCP-Installer-v1"
Var StageDir
Var Committed
Var PendingRestore
Var InstallMutex
Var WaitPid
Var PidHandle
Var ExistingInstall
Var FreshDestination
Var EditorIssue
Var EditorConsent
Var EditorWindow
Var EditorWindowLimit
Var EditorProcess
Var EditorProcessId
Var EditorCloseResult
Var SetupHomeBusy

; Candidate only. Never touch a file class, default application or UserChoice.
!macro WriteSupported EXT
  WriteRegStr HKCU "${OpenWithKey}\SupportedTypes" "${EXT}" ""
!macroend
!macro DeleteSupported EXT
  DeleteRegValue HKCU "${OpenWithKey}\SupportedTypes" "${EXT}"
!macroend
!macro SupportedTextTypes OP
  !insertmacro ${OP} ".txt"
  !insertmacro ${OP} ".log"
  !insertmacro ${OP} ".md"
  !insertmacro ${OP} ".markdown"
  !insertmacro ${OP} ".mdx"
  !insertmacro ${OP} ".json"
  !insertmacro ${OP} ".jsonl"
  !insertmacro ${OP} ".yaml"
  !insertmacro ${OP} ".yml"
  !insertmacro ${OP} ".toml"
  !insertmacro ${OP} ".ini"
  !insertmacro ${OP} ".conf"
  !insertmacro ${OP} ".cfg"
  !insertmacro ${OP} ".xml"
  !insertmacro ${OP} ".html"
  !insertmacro ${OP} ".css"
  !insertmacro ${OP} ".csv"
  !insertmacro ${OP} ".tsv"
  !insertmacro ${OP} ".rs"
  !insertmacro ${OP} ".py"
  !insertmacro ${OP} ".js"
  !insertmacro ${OP} ".jsx"
  !insertmacro ${OP} ".ts"
  !insertmacro ${OP} ".tsx"
  !insertmacro ${OP} ".go"
  !insertmacro ${OP} ".lua"
  !insertmacro ${OP} ".sh"
  !insertmacro ${OP} ".ps1"
  !insertmacro ${OP} ".c"
  !insertmacro ${OP} ".h"
  !insertmacro ${OP} ".cpp"
  !insertmacro ${OP} ".hpp"
  !insertmacro ${OP} ".cs"
  !insertmacro ${OP} ".java"
  !insertmacro ${OP} ".sql"
!macroend

Function RegisterOpenWith
  ; An unowned self-registration by Explorer can be refreshed only if it
  ; already points at this installation. Leave different app paths alone.
  ReadRegStr $0 HKCU "${OpenWithKey}\shell\open\command" ""
  ReadRegStr $1 HKCU "${OpenWithKey}" "${OpenWithOwner}"
  StrCmp $0 "" register_open_with
  StrCmp $0 '${OpenWithCommand}' register_open_with
  StrCmp $0 '"$INSTDIR\NotepadCP.exe" "%1"' register_open_with
  StrCmp $1 "$INSTDIR" 0 open_with_in_use
  register_open_with:
    ClearErrors
    WriteRegStr HKCU "${OpenWithKey}" "FriendlyAppName" "NotepadCP"
    WriteRegStr HKCU "${OpenWithKey}\DefaultIcon" "" '"$INSTDIR\NotepadCP.exe",0'
    WriteRegStr HKCU "${OpenWithKey}\shell\open\command" "" '${OpenWithCommand}'
    !insertmacro SupportedTextTypes WriteSupported
    WriteRegStr HKCU "${OpenWithKey}" "${OpenWithOwner}" "$INSTDIR"
    IfErrors open_with_failed
    ; SHCNE_ASSOCCHANGED | SHCNF_IDLIST, refresh Explorer's handlers.
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
    Return
  open_with_in_use:
    DetailPrint "Open with already points to another copy of NotepadCP. Leaving it unchanged."
    Return
  open_with_failed:
    DetailPrint "NotepadCP was installed, but Windows Open with registration may be incomplete."
FunctionEnd

Function un.RemoveOpenWith
  ; A registry entry edited to point at another copy no longer belongs to
  ; this installation. Only remove our explicit values, not whole subtrees.
  ReadRegStr $0 HKCU "${OpenWithKey}" "${OpenWithOwner}"
  StrCmp $0 "$INSTDIR" 0 open_with_not_owned
  ReadRegStr $0 HKCU "${OpenWithKey}\shell\open\command" ""
  StrCmp $0 '${OpenWithCommand}' 0 open_with_not_owned
  DeleteRegValue HKCU "${OpenWithKey}\shell\open\command" ""
  DeleteRegValue HKCU "${OpenWithKey}\DefaultIcon" ""
  DeleteRegValue HKCU "${OpenWithKey}" "FriendlyAppName"
  DeleteRegValue HKCU "${OpenWithKey}" "${OpenWithOwner}"
  !insertmacro SupportedTextTypes DeleteSupported
  DeleteRegKey /ifempty HKCU "${OpenWithKey}\SupportedTypes"
  DeleteRegKey /ifempty HKCU "${OpenWithKey}\DefaultIcon"
  DeleteRegKey /ifempty HKCU "${OpenWithKey}\shell\open\command"
  DeleteRegKey /ifempty HKCU "${OpenWithKey}\shell\open"
  DeleteRegKey /ifempty HKCU "${OpenWithKey}\shell"
  DeleteRegKey /ifempty HKCU "${OpenWithKey}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  open_with_not_owned:
FunctionEnd

!include "${__FILEDIR__}${NCP_SOURCE_SEP}setup-path-guard.nsh"
!macro BackupItem DIR NAME
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\${DIR}${NAME}") i.r0 ?e'
  Pop $1
  ${If} $0 == -1
    ${If} $1 != 2
    ${AndIf} $1 != 3
      Goto transaction_failed
    ${EndIf}
  ${Else}
    IntOp $0 $0 & 0x411
    StrCmp $0 0 +2
    Goto transaction_failed
    System::Call 'kernel32::CopyFileW(w "$INSTDIR\${DIR}${NAME}", w "$StageDir\old\${DIR}${NAME}", i 1) i.r0'
    StrCmp $0 0 transaction_failed
  ${EndIf}
!macroend
!macro PromoteItem N DIR NAME SRC
  System::Call 'kernel32::MoveFileExW(w "$StageDir\new\${DIR}${SRC}", w "$INSTDIR\${DIR}${NAME}", i 9) i.r0'
  StrCmp $0 0 transaction_failed
  StrCpy $Committed ${N}
!macroend
!macro UndoItem N DIR NAME
  ${If} $Committed >= ${N}
    ${If} ${FileExists} "$StageDir\old\${DIR}${NAME}"
      System::Call 'kernel32::MoveFileExW(w "$StageDir\old\${DIR}${NAME}", w "$INSTDIR\${DIR}${NAME}", i 9) i.r0'
      ${If} $0 == 0
        StrCpy $PendingRestore 1
      ${EndIf}
    ${Else}
      ClearErrors
      Delete "$INSTDIR\${DIR}${NAME}"
      ${If} ${Errors}
        StrCpy $PendingRestore 1
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
!macro ClearItem DIR NAME SRC
  Delete "$StageDir\new\${DIR}${SRC}"
  Delete "$StageDir\old\${DIR}${NAME}"
!macroend

Function ClearTransaction
  StrCmp $StageDir "" cleanup_done
  !insertmacro ClearItem "" "NotepadCP.exe" "NotepadCP.new.exe"
  !insertmacro ClearItem "" "LICENSE" "LICENSE"
  !insertmacro ClearItem "" "README.md" "README.md"
  !insertmacro ClearItem "" "README.zh-CN.md" "README.zh-CN.md"
  !insertmacro ClearItem "licenses\" "Apache-2.0.txt" "Apache-2.0.txt"
  !insertmacro ClearItem "licenses\" "CPUI-NOTICE" "CPUI-NOTICE"
  !insertmacro ClearItem "licenses\" "THIRD-PARTY-NOTICES.txt" "THIRD-PARTY-NOTICES.txt"
  !insertmacro ClearItem "plugins\" "notepadcp-core-themes.json" "notepadcp-core-themes.json"
  !insertmacro ClearItem "plugins\" "notepadcp-syntax.json" "notepadcp-syntax.json"
  !insertmacro ClearItem "plugins\" "notepadcp-themes.json" "notepadcp-themes.json"
  !insertmacro ClearItem "plugins\" "notepadcp-text-tools.json" "notepadcp-text-tools.json"
  !insertmacro ClearItem "docs\" "plugins.md" "plugins.md"
  !insertmacro ClearItem "docs\" "compatibility.md" "compatibility.md"
  !insertmacro ClearItem "docs\" "BUILD.md" "BUILD.md"
  !insertmacro ClearItem "docs\" "USAGE.md" "USAGE.md"
  !insertmacro ClearItem "docs\" "USAGE.zh-CN.md" "USAGE.zh-CN.md"
  !insertmacro ClearItem "docs\" "plugin-porting.md" "plugin-porting.md"
  !insertmacro ClearItem "docs\" "preferences-matrix.md" "preferences-matrix.md"
  !insertmacro ClearItem "docs\" "windows-updates.md" "windows-updates.md"
  !insertmacro ClearItem "docs\" "licensing.md" "licensing.md"
  !insertmacro ClearItem "" "Uninstall.exe" "Uninstall.exe"
  !insertmacro ClearItem "" ".notepadcp-package" ".notepadcp-package"
  RMDir "$StageDir\new\docs"
  RMDir "$StageDir\new\licenses"
  RMDir "$StageDir\new\plugins"
  RMDir "$StageDir\old\docs"
  RMDir "$StageDir\old\licenses"
  RMDir "$StageDir\old\plugins"
  RMDir "$StageDir\new"
  RMDir "$StageDir\old"
  RMDir "$StageDir"
  cleanup_done:
FunctionEnd

Section "$(CoreName)" SEC_MAIN
  SectionIn RO
  Call CheckInstallTarget
  StrCmp $R9 1 +4
    MessageBox MB_ICONSTOP|MB_OK "$(SetupInvalidFolder)" /SD IDOK
    SetErrorLevel 1
    Quit
  ; The welcome-page check may be stale if the editor was reopened.
  Call EnsureEditorClosed
  StrCpy $Committed 0
  StrCpy $PendingRestore 0
  StrCpy $StageDir ""
  StrCpy $FreshDestination 0
  ClearErrors
  CreateDirectory "$INSTDIR"
  IfErrors transaction_failed
  !insertmacro SafeDirectory "$INSTDIR" transaction_failed
  !insertmacro SafeDirectory "$INSTDIR\licenses" transaction_failed
  !insertmacro SafeDirectory "$INSTDIR\plugins" transaction_failed
  !insertmacro SafeDirectory "$INSTDIR\docs" transaction_failed
  GetTempFileName $1 "$INSTDIR"
  IfErrors transaction_failed
  Delete "$1"
  IfErrors transaction_failed
  System::Call 'kernel32::CreateDirectoryW(w r1, p 0) i.r0'
  StrCmp $0 0 transaction_failed
  StrCpy $StageDir $1
  CreateDirectory "$StageDir\old\licenses"
  CreateDirectory "$StageDir\old\plugins"
  CreateDirectory "$StageDir\old\docs"
  IfErrors transaction_failed
  SetOutPath "$StageDir\new"
  File /oname=NotepadCP.new.exe "${PAYLOAD}${NCP_SOURCE_SEP}NotepadCP.exe"
  File "${PAYLOAD}${NCP_SOURCE_SEP}LICENSE"
  File "${PAYLOAD}${NCP_SOURCE_SEP}README.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}README.zh-CN.md"
  SetOutPath "$StageDir\new\licenses"
  File "${PAYLOAD}${NCP_SOURCE_SEP}licenses${NCP_SOURCE_SEP}Apache-2.0.txt"
  File "${PAYLOAD}${NCP_SOURCE_SEP}licenses${NCP_SOURCE_SEP}CPUI-NOTICE"
  File "${PAYLOAD}${NCP_SOURCE_SEP}licenses${NCP_SOURCE_SEP}THIRD-PARTY-NOTICES.txt"
  SetOutPath "$StageDir\new\plugins"
  File "${PAYLOAD}${NCP_SOURCE_SEP}plugins${NCP_SOURCE_SEP}notepadcp-core-themes.json"
  File "${PAYLOAD}${NCP_SOURCE_SEP}plugins${NCP_SOURCE_SEP}notepadcp-syntax.json"
  File "${PAYLOAD}${NCP_SOURCE_SEP}plugins${NCP_SOURCE_SEP}notepadcp-themes.json"
  File "${PAYLOAD}${NCP_SOURCE_SEP}plugins${NCP_SOURCE_SEP}notepadcp-text-tools.json"
  SetOutPath "$StageDir\new\docs"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}plugins.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}compatibility.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}BUILD.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}USAGE.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}USAGE.zh-CN.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}plugin-porting.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}preferences-matrix.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}windows-updates.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}licensing.md"

  SetOutPath "$StageDir\new"
  WriteUninstaller "$StageDir\new\Uninstall.exe"
  IfErrors transaction_failed
  FileOpen $0 "$StageDir\new\.notepadcp-package" w
  IfErrors transaction_failed
  FileWrite $0 "${PackageMarker}"
  FileClose $0
  IfErrors transaction_failed
  !insertmacro BackupItem "" "NotepadCP.exe"
  !insertmacro BackupItem "" "LICENSE"
  !insertmacro BackupItem "" "README.md"
  !insertmacro BackupItem "" "README.zh-CN.md"
  !insertmacro BackupItem "licenses\" "Apache-2.0.txt"
  !insertmacro BackupItem "licenses\" "CPUI-NOTICE"
  !insertmacro BackupItem "licenses\" "THIRD-PARTY-NOTICES.txt"
  !insertmacro BackupItem "plugins\" "notepadcp-core-themes.json"
  !insertmacro BackupItem "plugins\" "notepadcp-syntax.json"
  !insertmacro BackupItem "plugins\" "notepadcp-themes.json"
  !insertmacro BackupItem "plugins\" "notepadcp-text-tools.json"
  !insertmacro BackupItem "docs\" "plugins.md"
  !insertmacro BackupItem "docs\" "compatibility.md"
  !insertmacro BackupItem "docs\" "BUILD.md"
  !insertmacro BackupItem "docs\" "USAGE.md"
  !insertmacro BackupItem "docs\" "USAGE.zh-CN.md"
  !insertmacro BackupItem "docs\" "plugin-porting.md"
  !insertmacro BackupItem "docs\" "preferences-matrix.md"
  !insertmacro BackupItem "docs\" "windows-updates.md"
  !insertmacro BackupItem "docs\" "licensing.md"
  !insertmacro BackupItem "" "Uninstall.exe"
  !insertmacro BackupItem "" ".notepadcp-package"
  StrCmp $ExistingInstall 1 +2
  StrCpy $FreshDestination 1
  CreateDirectory "$INSTDIR\licenses"
  CreateDirectory "$INSTDIR\plugins"
  CreateDirectory "$INSTDIR\docs"
  IfErrors transaction_failed
  ; Locked running executable fails before any file is replaced.
  !insertmacro PromoteItem 1 "" "NotepadCP.exe" "NotepadCP.new.exe"
  !insertmacro PromoteItem 2 "" "LICENSE" "LICENSE"
  !insertmacro PromoteItem 3 "" "README.md" "README.md"
  !insertmacro PromoteItem 4 "" "README.zh-CN.md" "README.zh-CN.md"
  !insertmacro PromoteItem 5 "licenses\" "Apache-2.0.txt" "Apache-2.0.txt"
  !insertmacro PromoteItem 6 "licenses\" "CPUI-NOTICE" "CPUI-NOTICE"
  !insertmacro PromoteItem 7 "licenses\" "THIRD-PARTY-NOTICES.txt" "THIRD-PARTY-NOTICES.txt"
  !insertmacro PromoteItem 8 "plugins\" "notepadcp-core-themes.json" "notepadcp-core-themes.json"
  !insertmacro PromoteItem 9 "plugins\" "notepadcp-syntax.json" "notepadcp-syntax.json"
  !insertmacro PromoteItem 10 "plugins\" "notepadcp-themes.json" "notepadcp-themes.json"
  !insertmacro PromoteItem 11 "plugins\" "notepadcp-text-tools.json" "notepadcp-text-tools.json"
  !insertmacro PromoteItem 12 "docs\" "plugins.md" "plugins.md"
  !insertmacro PromoteItem 13 "docs\" "compatibility.md" "compatibility.md"
  !insertmacro PromoteItem 14 "docs\" "BUILD.md" "BUILD.md"
  !insertmacro PromoteItem 15 "docs\" "USAGE.md" "USAGE.md"
  !insertmacro PromoteItem 16 "docs\" "USAGE.zh-CN.md" "USAGE.zh-CN.md"
  !insertmacro PromoteItem 17 "docs\" "plugin-porting.md" "plugin-porting.md"
  !insertmacro PromoteItem 18 "docs\" "preferences-matrix.md" "preferences-matrix.md"
  !insertmacro PromoteItem 19 "docs\" "windows-updates.md" "windows-updates.md"
  !insertmacro PromoteItem 20 "docs\" "licensing.md" "licensing.md"
  !insertmacro PromoteItem 21 "" "Uninstall.exe" "Uninstall.exe"
  !insertmacro PromoteItem 22 "" ".notepadcp-package" ".notepadcp-package"
  SetOutPath "$INSTDIR"
  Call ClearTransaction
  ClearErrors
  CreateDirectory "$SMPROGRAMS\NotepadCP"
  CreateShortcut "$SMPROGRAMS\NotepadCP\NotepadCP.lnk" "$INSTDIR\NotepadCP.exe" "--" "$INSTDIR\NotepadCP.exe" 0
  CreateShortcut "$SMPROGRAMS\NotepadCP\Uninstall NotepadCP.lnk" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${UninstallKey}" "DisplayName" "NotepadCP"
  WriteRegStr HKCU "${UninstallKey}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UninstallKey}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UninstallKey}" "DisplayIcon" "$INSTDIR\NotepadCP.exe,0"
  WriteRegStr HKCU "${UninstallKey}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UninstallKey}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UninstallKey}" "NoModify" 1
  WriteRegDWORD HKCU "${UninstallKey}" "NoRepair" 1
  IfErrors integration_warning main_done
  integration_warning:
    DetailPrint "Payload installed; Windows shortcut or registration may be incomplete."
    Goto main_done

  transaction_failed:
    SetOutPath "$LOCALAPPDATA"
  !insertmacro UndoItem 22 "" ".notepadcp-package"
  !insertmacro UndoItem 21 "" "Uninstall.exe"
  !insertmacro UndoItem 20 "docs\" "licensing.md"
  !insertmacro UndoItem 19 "docs\" "windows-updates.md"
  !insertmacro UndoItem 18 "docs\" "preferences-matrix.md"
  !insertmacro UndoItem 17 "docs\" "plugin-porting.md"
  !insertmacro UndoItem 16 "docs\" "USAGE.zh-CN.md"
  !insertmacro UndoItem 15 "docs\" "USAGE.md"
  !insertmacro UndoItem 14 "docs\" "BUILD.md"
  !insertmacro UndoItem 13 "docs\" "compatibility.md"
  !insertmacro UndoItem 12 "docs\" "plugins.md"
  !insertmacro UndoItem 11 "plugins\" "notepadcp-text-tools.json"
  !insertmacro UndoItem 10 "plugins\" "notepadcp-themes.json"
  !insertmacro UndoItem 9 "plugins\" "notepadcp-syntax.json"
  !insertmacro UndoItem 8 "plugins\" "notepadcp-core-themes.json"
  !insertmacro UndoItem 7 "licenses\" "THIRD-PARTY-NOTICES.txt"
  !insertmacro UndoItem 6 "licenses\" "CPUI-NOTICE"
  !insertmacro UndoItem 5 "licenses\" "Apache-2.0.txt"
  !insertmacro UndoItem 4 "" "README.zh-CN.md"
  !insertmacro UndoItem 3 "" "README.md"
  !insertmacro UndoItem 2 "" "LICENSE"
  !insertmacro UndoItem 1 "" "NotepadCP.exe"
    StrCmp $PendingRestore 1 restoration_pending
    Call ClearTransaction
    StrCmp $FreshDestination 1 0 +4
    RMDir "$INSTDIR\licenses"
    RMDir "$INSTDIR\plugins"
    RMDir "$INSTDIR\docs"
    RMDir "$INSTDIR"
    MessageBox MB_ICONSTOP|MB_OK "NotepadCP was not updated. Close it and check that the installation folder is writable before retrying." /SD IDOK
    SetErrorLevel 1
    Quit
  restoration_pending:
    DetailPrint "Rollback files kept in $StageDir\old"
    MessageBox MB_ICONSTOP|MB_OK "Could not restore all files. Previous files were preserved in $StageDir\old for recovery." /SD IDOK
    SetErrorLevel 2
    Quit
  main_done:
    Call RegisterOpenWith
    StrCpy $SetupSucceeded 1
SectionEnd

Function CreateDesktopShortcut
  ; This is post-commit, interactive completion only. A silent or cancelled
  ; install must not create a desktop shortcut. Do not replace same-name
  ; user shortcuts (including customized links from previous installations).
  StrCmp $SetupSucceeded 1 0 desktop_done
  SetShellVarContext current
  IfFileExists "$INSTDIR\NotepadCP.exe" 0 desktop_failed
  IfFileExists "$DESKTOP\NotepadCP.lnk" desktop_exists
  InitPluginsDir
  SetOutPath "$INSTDIR"
  ClearErrors
  CreateShortcut "$PLUGINSDIR\notepadcp-desktop.lnk" "$INSTDIR\NotepadCP.exe" "--" "$INSTDIR\NotepadCP.exe" 0
  IfErrors desktop_failed
  ; CopyFile's fail-if-exists flag protects against another process creating
  ; a same-name shortcut between our existence check and the final write.
  System::Call 'kernel32::CopyFileW(w "$PLUGINSDIR\notepadcp-desktop.lnk", w "$DESKTOP\NotepadCP.lnk", i 1) i.r0'
  Delete "$PLUGINSDIR\notepadcp-desktop.lnk"
  StrCmp $0 0 0 desktop_created
  IfFileExists "$DESKTOP\NotepadCP.lnk" desktop_exists
  Goto desktop_failed
  desktop_created:
    WriteRegDWORD HKCU "${UninstallKey}" "DesktopShortcut" 1
    Goto desktop_done
  desktop_exists:
    DetailPrint "Existing NotepadCP desktop shortcut preserved."
    Goto desktop_done
  desktop_failed:
    DetailPrint "Payload installed; desktop shortcut creation failed."
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(SetupShortcutFailed)" /SD IDOK
  desktop_done:
FunctionEnd

!macro CheckOwnership
  StrCpy $0 0
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\.notepadcp-package") i.r1'
  IntCmp $1 -1 owner_done 0 0
  IntOp $1 $1 & 0x410
  IntCmp $1 0 0 owner_done owner_done
  ClearErrors
  FileOpen $1 "$INSTDIR\.notepadcp-package" r
  IfErrors owner_done
  FileSeek $1 0 END $2
  FileSeek $1 0 SET
  FileRead $1 $3 96
  FileClose $1
  StrLen $4 $3
  IntCmp $2 $4 0 owner_done owner_done
  StrCmpS $3 "${PackageMarker}" 0 owner_done
    StrCpy $0 1
  owner_done:
!macroend

!include "${__FILEDIR__}${NCP_SOURCE_SEP}setup-directory.nsh"

Function LaunchInstalledEditor
  StrCmp $SetupSucceeded 1 0 run_done
  IfSilent run_done
  ; Confirm the committed target is still the recorded, canonical package.
  !insertmacro ValidateTargetPath run_failed
  !insertmacro CheckOwnership
  StrCmp $0 1 0 run_failed
  ReadRegStr $0 HKCU "${UninstallKey}" "InstallLocation"
  StrCmp $0 "$INSTDIR" 0 run_failed
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\NotepadCP.exe") i.r0'
  IntCmp $0 -1 run_failed
  IntOp $0 $0 & 0x410 ; no directory or reparse point
  StrCmp $0 0 0 run_failed
  ; RequestExecutionLevel user is not enough when setup was explicitly run
  ; elevated. Fail closed rather than start an elevated editor.
  System::Call 'kernel32::GetCurrentProcess() p.r0'
  System::Call 'advapi32::OpenProcessToken(p r0, i 8, *p.r1) i.r2'
  StrCmp $2 0 run_failed
  System::Call 'advapi32::GetTokenInformation(p r1, i 20, *i.r3, i 4, *i.r4) i.r2'
  System::Call 'kernel32::CloseHandle(p r1) i'
  StrCmp $2 0 run_failed
  StrCmp $3 0 0 run_failed
  SetOutPath "$INSTDIR"
  ClearErrors
  Exec '"$INSTDIR\NotepadCP.exe"'
  IfErrors run_failed run_done
  run_failed:
    DetailPrint "Payload installed; editor launch failed or unsafe."
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(SetupRunFailed)" /SD IDOK
    ClearErrors
  run_done:
FunctionEnd

Function .onInit
  SetShellVarContext current
  SetRegView 64
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\NotepadCP"
  StrCpy $ExistingInstall 0
  StrCpy $SetupSucceeded 0
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\NotepadCP.InstallTransaction") p.r0 ?e'
  Pop $1
  StrCpy $InstallMutex $0
  StrCmp $InstallMutex 0 setup_busy
  StrCmp $1 183 setup_busy
  ; Ignore /D. Only the interactive chooser may set a fresh destination.
  ReadRegStr $LockedTarget HKCU "${UninstallKey}" "InstallLocation"
  StrCmp $LockedTarget "" probe_legacy
  StrCpy $INSTDIR "$LockedTarget"
  StrCpy $ExistingInstall 1
  Goto check_initial
  probe_legacy:
    !insertmacro ValidateTargetPath unrelated
    !insertmacro CheckOwnership
    StrCmp $0 1 0 check_initial
    StrCpy $LockedTarget "$INSTDIR"
    StrCpy $ExistingInstall 1
  check_initial:
    Call CheckInstallTarget
    StrCmp $R9 1 ready unrelated
  ready:
    Call WaitForEditor
    ; Silent setup must never request an interactive editor shutdown.
    IfSilent 0 +2
    Call EnsureEditorClosed
    Return
  unrelated:
    MessageBox MB_ICONSTOP|MB_OK "The target folder is not a recognized NotepadCP installation. Existing files were not changed." /SD IDOK
    SetErrorLevel 1
    Abort
  setup_busy:
    MessageBox MB_ICONSTOP|MB_OK "Another NotepadCP setup is running. Try again when it finishes." /SD IDOK
    SetErrorLevel 1
    Abort
FunctionEnd

; Ask Restart Manager only about the binary at the validated installation path.
; This does not enumerate by process name, so portable/other copies are not
; mistaken for the editor we are replacing. Restart Manager is queried only;
; it never performs shutdown, force-close or restart operations.
Function ProbeEditorUse
  StrCpy $EditorIssue ""
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\NotepadCP.exe") i.r0 ?e'
  Pop $1
  ${If} $0 == -1
    StrCmp $1 2 probe_done
    StrCmp $1 3 probe_done probe_unknown
  ${EndIf}
  IntOp $0 $0 & 0x410
  StrCmp $0 0 0 probe_unknown
  ; RmStartSession writes CCH_RM_SESSION_KEY + 1 WCHARs.
  System::Alloc 66
  Pop $0
  StrCmp $0 0 probe_unknown
  System::Call '"$SYSDIR\Rstrtmgr.dll"::RmStartSession(*i .r1, i 0, p r0) i.r2'
  System::Free $0
  StrCmp $2 0 0 probe_unknown
  ; RmRegisterResources expects LPCWSTR[]. Keep both allocations alive across
  ; calls, rather than borrowing a System::Call string's temporary address.
  System::Call '*(&w${NSIS_MAX_STRLEN} "$INSTDIR\NotepadCP.exe") p.r3'
  StrCmp $3 0 probe_end_unknown
  System::Call '*(p r3) p.r4'
  StrCmp $4 0 probe_free_string
  System::Call '"$SYSDIR\Rstrtmgr.dll"::RmRegisterResources(i r1, i 1, p r4, i 0, p 0, i 0, p 0) i.r2'
  System::Free $4
  System::Free $3
  StrCmp $2 0 0 probe_end_unknown
  ; A zero-capacity query returns ERROR_MORE_DATA (234) if any process uses it.
  System::Call '"$SYSDIR\Rstrtmgr.dll"::RmGetList(i r1, *i .r4, *i 0, p 0, *i .r5) i.r2'
  System::Call '"$SYSDIR\Rstrtmgr.dll"::RmEndSession(i r1) i'
  StrCmp $2 234 probe_busy
  StrCmp $2 0 0 probe_unknown
  StrCmp $4 0 probe_done probe_busy
  probe_free_string:
    System::Free $3
  probe_end_unknown:
    System::Call '"$SYSDIR\Rstrtmgr.dll"::RmEndSession(i r1) i'
  probe_unknown:
    StrCpy $EditorIssue "unknown"
    Return
  probe_busy:
    StrCpy $EditorIssue "busy"
  probe_done:
FunctionEnd

; Request the same normal close as the editor’s X, for an exact installed
; process on this desktop. Keep the verified process handle through the wait.
; Never close by executable name, use RmShutdown, or terminate any process.
Function RequestInstalledEditorClose
  StrCpy $EditorCloseResult 0
  StrCmp $ExistingInstall 1 0 request_close_done
  StrCmp "$INSTDIR" "$LockedTarget" 0 request_close_done
  !insertmacro ValidateTargetPath request_close_done
  !insertmacro SafeDirectory "$INSTDIR" request_close_done
  !insertmacro CheckOwnership
  StrCmp $0 1 0 request_close_done
  System::Call 'user32::GetTopWindow(p 0) p.r0'
  StrCpy $EditorWindow $0
  StrCpy $EditorWindowLimit 4096
  request_close_loop:
    StrCmp $EditorWindow 0 request_close_done
    IntOp $EditorWindowLimit $EditorWindowLimit - 1
    StrCmp $EditorWindowLimit 0 request_close_done
    ; Ignore tool windows owned by the same process (IME/OLE/Winit helpers
    ; can also be visible). Require the actual NotepadCP document window.
    System::Call 'user32::GetClassNameW(p $EditorWindow, w .r1, i 80) i.r0'
    StrCmp $1 "Window Class" 0 request_close_next
    System::Call 'user32::GetWindowTextW(p $EditorWindow, w .r1, i ${NSIS_MAX_STRLEN}) i.r0'
    StrCmp $1 "NotepadCP" request_close_visible
    StrCpy $2 $1 12 -12
    StrCmp $2 " - NotepadCP" 0 request_close_next
  request_close_visible:
    System::Call 'user32::IsWindowVisible(p $EditorWindow) i.r0'
    StrCmp $0 0 request_close_next
    System::Call 'user32::GetWindow(p $EditorWindow, i 4) p.r0' ; GW_OWNER
    StrCmp $0 0 0 request_close_next
    System::Call 'user32::IsWindowEnabled(p $EditorWindow) i.r0'
    StrCmp $0 0 request_close_next
    System::Call 'user32::GetWindowThreadProcessId(p $EditorWindow, *i .r1) i.r0'
    StrCmp $0 0 request_close_next
    StrCmp $1 0 request_close_next
    StrCpy $EditorProcessId $1
    System::Call 'kernel32::OpenProcess(i 0x101000, i 0, i r1) p.r0'
    StrCmp $0 0 request_close_next
    StrCpy $EditorProcess $0
    StrCpy $2 ${NSIS_MAX_STRLEN}
    System::Call 'kernel32::QueryFullProcessImageNameW(p $EditorProcess, i 0, w .r1, *i r2) i.r3'
    StrCmp $3 0 request_close_release
    StrCmp $1 "$INSTDIR\NotepadCP.exe" 0 request_close_release
    System::Call 'kernel32::WaitForSingleObject(p $EditorProcess, i 0) i.r0'
    StrCmp $0 258 0 request_close_release
    ; Recheck the window-to-process binding immediately before the post.
    System::Call 'user32::GetWindowThreadProcessId(p $EditorWindow, *i .r1) i.r0'
    StrCmp $0 0 request_close_release
    StrCmp $1 $EditorProcessId 0 request_close_release
    System::Call 'user32::IsIconic(p $EditorWindow) i.r0'
    StrCmp $0 0 +2
    System::Call 'user32::ShowWindowAsync(p $EditorWindow, i 9) i'
    System::Call 'user32::SetForegroundWindow(p $EditorWindow) i'
    System::Call 'user32::PostMessageW(p $EditorWindow, i ${WM_CLOSE}, p 0, p 0) i.r0'
    StrCmp $0 0 request_close_release
    ; The editor may display its save/discard/cancel dialog. A non-exit is
    ; a veto or timeout, not permission to overwrite or force the process.
    System::Call 'kernel32::WaitForSingleObject(p $EditorProcess, i 15000) i.r0'
    System::Call 'kernel32::CloseHandle(p $EditorProcess)'
    StrCmp $0 0 0 request_close_done
    StrCpy $EditorCloseResult 1
    Return
  request_close_release:
    System::Call 'kernel32::CloseHandle(p $EditorProcess)'
  request_close_next:
    System::Call 'user32::GetWindow(p $EditorWindow, i 2) p.r0' ; GW_HWNDNEXT
    StrCpy $EditorWindow $0
    Goto request_close_loop
  request_close_done:
FunctionEnd

Function EnsureEditorClosed
  editor_retry:
    Call ProbeEditorUse
    StrCmp $EditorIssue "" editor_ready
    IfSilent editor_cancel
    StrCmp $EditorIssue "busy" 0 editor_failed
    StrCmp $EditorConsent 1 editor_request
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "$(EditorBusyPrompt)" IDYES editor_request
    Goto editor_cancel
  editor_request:
    StrCpy $EditorConsent 1
    Call RequestInstalledEditorClose
    StrCmp $EditorCloseResult 1 editor_retry
    ; A racing normal exit may already have removed the lock.
    Call ProbeEditorUse
    StrCmp $EditorIssue "" editor_ready
  editor_failed:
    MessageBox MB_OK|MB_ICONEXCLAMATION "$(EditorCheckPrompt)" /SD IDOK
  editor_cancel:
    SetErrorLevel 1
    Quit
  editor_ready:
    StrCpy $EditorConsent 0
    ClearErrors
FunctionEnd

Function WaitForEditor
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} "$0" "/WAITPID=" $WaitPid
  IfErrors wait_done
  StrLen $0 $WaitPid
  IntCmp $0 1 0 wait_failed 0
  IntCmp $0 9 0 0 wait_failed
  StrCpy $1 $WaitPid 1
  StrCmp $1 "0" wait_failed
  StrCpy $2 0
  digits:
    StrCpy $1 $WaitPid 1 $2
    StrCmp $1 "" open_wait
    StrCmp $1 "0" next_digit
    StrCmp $1 "1" next_digit
    StrCmp $1 "2" next_digit
    StrCmp $1 "3" next_digit
    StrCmp $1 "4" next_digit
    StrCmp $1 "5" next_digit
    StrCmp $1 "6" next_digit
    StrCmp $1 "7" next_digit
    StrCmp $1 "8" next_digit
    StrCmp $1 "9" next_digit
    Goto wait_failed
  next_digit:
    IntOp $2 $2 + 1
    Goto digits
  open_wait:
    ; A self-update is only valid for an already recognized installation.
    StrCmp $ExistingInstall 1 0 wait_failed
    StrCmp "$INSTDIR" "$LockedTarget" 0 wait_failed
    StrCpy $0 $WaitPid
    System::Call 'kernel32::OpenProcess(i 0x101000, i 0, i r0) p.r1 ?e'
    Pop $2
    StrCpy $PidHandle $1
    StrCmp $PidHandle 0 0 identify
    ; ERROR_INVALID_PARAMETER: a normal exit may have removed the PID.
    ; Recheck the owned installation before proceeding instead of assuming
    ; an absent PID proves that its executable is no longer in use.
    StrCmp $2 87 verify_exited wait_failed
  identify:
    StrCpy $2 ${NSIS_MAX_STRLEN}
    System::Call 'kernel32::QueryFullProcessImageNameW(p $PidHandle, i 0, w .r1, *i r2) i.r3'
    StrCmp $3 0 query_race
    ; Never accept a different live executable or an unexpected image path.
    StrCmp $1 "$INSTDIR\NotepadCP.exe" 0 close_failed
    System::Call 'kernel32::WaitForSingleObject(p $PidHandle, i 60000) i.r2'
    System::Call 'kernel32::CloseHandle(p $PidHandle)'
    StrCpy $PidHandle 0
    StrCmp $2 0 verify_exited
    StrCmp $2 258 wait_timeout wait_failed
  query_race:
    ; The editor can quit between OpenProcess and QueryFullProcessImageName.
    ; In that narrow race no pathname could be obtained. Accept only the
    ; SAME held kernel object positively signaled as exited AND the exact
    ; owned installation independently confirmed unused. Do not request any
    ; exit or act on a live unidentified / reused PID.
    System::Call 'kernel32::WaitForSingleObject(p $PidHandle, i 0) i.r2'
    System::Call 'kernel32::CloseHandle(p $PidHandle)'
    StrCpy $PidHandle 0
    StrCmp $2 0 verify_exited wait_failed
  close_failed:
    System::Call 'kernel32::CloseHandle(p $PidHandle)'
    StrCpy $PidHandle 0
    Goto wait_failed
  verify_exited:
    Call CheckInstallTarget
    StrCmp $R9 1 0 wait_failed
    Call ProbeEditorUse
    StrCmp $EditorIssue "" wait_done wait_failed
  wait_timeout:
    MessageBox MB_ICONSTOP|MB_OK "$(SetupWaitTimeout)" /SD IDOK
    SetErrorLevel 1
    Abort
  wait_failed:
    MessageBox MB_ICONSTOP|MB_OK "$(SetupWaitIdentity)" /SD IDOK
    SetErrorLevel 1
    Abort
  wait_done:
FunctionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\NotepadCP.InstallTransaction") p.r0 ?e'
  Pop $1
  StrCpy $InstallMutex $0
  StrCmp $InstallMutex 0 wrong_folder
  StrCmp $1 183 wrong_folder
  !insertmacro VerifyUninstallLocation wrong_folder
  !insertmacro SafeDirectory "$INSTDIR\docs" wrong_folder
  !insertmacro SafeDirectory "$INSTDIR\licenses" wrong_folder
  !insertmacro SafeDirectory "$INSTDIR\plugins" wrong_folder
  !insertmacro CheckOwnership
  StrCmp $0 1 owned
  wrong_folder:
    MessageBox MB_ICONSTOP|MB_OK "This uninstaller isn't in a recognized NotepadCP installation folder." /SD IDOK
    SetErrorLevel 1
    Abort
  owned:
FunctionEnd

Section "Uninstall"
  !insertmacro VerifyUninstallLocation uninstall_failed
  !insertmacro SafeDirectory "$INSTDIR\docs" uninstall_failed
  !insertmacro SafeDirectory "$INSTDIR\licenses" uninstall_failed
  !insertmacro SafeDirectory "$INSTDIR\plugins" uninstall_failed
  !insertmacro CheckOwnership
  StrCmp $0 1 0 uninstall_failed
  ClearErrors
  IfFileExists "$INSTDIR\NotepadCP.exe" 0 remove_payload
  Delete "$INSTDIR\NotepadCP.exe"
  IfErrors uninstall_failed
  remove_payload:
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\README.zh-CN.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\licenses\Apache-2.0.txt"
  Delete "$INSTDIR\licenses\CPUI-NOTICE"
  Delete "$INSTDIR\licenses\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\plugins\notepadcp-core-themes.json"
  Delete "$INSTDIR\plugins\notepadcp-syntax.json"
  Delete "$INSTDIR\plugins\notepadcp-themes.json"
  Delete "$INSTDIR\plugins\notepadcp-text-tools.json"
  Delete "$INSTDIR\docs\plugins.md"
  Delete "$INSTDIR\docs\compatibility.md"
  Delete "$INSTDIR\docs\BUILD.md"
  Delete "$INSTDIR\docs\USAGE.md"
  Delete "$INSTDIR\docs\USAGE.zh-CN.md"
  Delete "$INSTDIR\docs\plugin-porting.md"
  Delete "$INSTDIR\docs\preferences-matrix.md"
  Delete "$INSTDIR\docs\windows-updates.md"
  Delete "$INSTDIR\docs\licensing.md"
  ; Deliberately nonrecursive: custom plugins, settings and unrelated files survive.
  RMDir "$INSTDIR\licenses"
  RMDir "$INSTDIR\plugins"
  RMDir "$INSTDIR\docs"
  Delete "$SMPROGRAMS\NotepadCP\NotepadCP.lnk"
  Delete "$SMPROGRAMS\NotepadCP\Uninstall NotepadCP.lnk"
  RMDir "$SMPROGRAMS\NotepadCP"
  ReadRegDWORD $0 HKCU "${UninstallKey}" "DesktopShortcut"
  StrCmp $0 1 0 skip_desktop
  Delete "$DESKTOP\NotepadCP.lnk"
  skip_desktop:
  Call un.RemoveOpenWith
  DeleteRegKey HKCU "${UninstallKey}"
  Delete "$INSTDIR\.notepadcp-package"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Goto uninstall_done
  uninstall_failed:
    MessageBox MB_ICONSTOP|MB_OK "Close all NotepadCP windows, then try uninstalling again." /SD IDOK
    SetErrorLevel 1
    Abort
  uninstall_done:
SectionEnd

!include "${__FILEDIR__}${NCP_SOURCE_SEP}setup-ui.nsh"
