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
  !define VERSION "0.3.2"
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
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${__FILEDIR__}${NCP_SOURCE_SEP}setup-progress-header.bmp"
Page custom SetupHome SetupHomeLeave
!define MUI_PAGE_HEADER_TEXT "$(SetupProgressTitle)"
!define MUI_PAGE_HEADER_SUBTEXT "$(SetupProgressSubtitle)"
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowSetupProgress
!insertmacro MUI_PAGE_INSTFILES
Page custom SetupComplete
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

LangString CoreName ${LANG_ENGLISH} "NotepadCP (required)"
LangString CoreName ${LANG_SIMPCHINESE} "NotepadCP（必选）"
LangString ShortcutName ${LANG_ENGLISH} "Create a desktop shortcut"
LangString ShortcutName ${LANG_SIMPCHINESE} "创建桌面快捷方式"

LangString EditorBusyPrompt ${LANG_ENGLISH} "The installed NotepadCP is still open or its program file is in use.$\r$\n$\r$\nSave your work and close all windows of that copy. Then choose Retry, or choose Cancel to stop setup. Setup will not close the editor for you."
LangString EditorBusyPrompt ${LANG_SIMPCHINESE} "已安装的 NotepadCP 仍在运行，或程序文件正被占用。$\r$\n$\r$\n请先保存工作并关闭该副本的所有窗口，然后点击「重试」，或点击「取消」退出安装。安装器不会替你关闭编辑器。"
LangString EditorCheckPrompt ${LANG_ENGLISH} "Setup could not verify that the installed NotepadCP is closed. No files were changed.$\r$\n$\r$\nClose the editor and retry, or cancel setup."
LangString EditorCheckPrompt ${LANG_SIMPCHINESE} "安装器无法确认已安装的 NotepadCP 已关闭。未修改任何安装文件。$\r$\n$\r$\n请关闭编辑器后重试，或取消安装。"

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
LangString SetupFooterText ${LANG_ENGLISH} "MIT licensed · No admin rights required"
LangString SetupFooterText ${LANG_SIMPCHINESE} "MIT 许可 · 无需管理员权限"
LangString SetupProgressTitle ${LANG_ENGLISH} "Installing NotepadCP"
LangString SetupProgressTitle ${LANG_SIMPCHINESE} "正在安装 NotepadCP"
LangString SetupProgressSubtitle ${LANG_ENGLISH} "Preparing the application for this Windows user."
LangString SetupProgressSubtitle ${LANG_SIMPCHINESE} "正在为当前 Windows 用户安装程序。"
LangString SetupSuccessTitle ${LANG_ENGLISH} "NotepadCP is ready"
LangString SetupSuccessTitle ${LANG_SIMPCHINESE} "NotepadCP 安装完成"
LangString SetupDoneLabel ${LANG_ENGLISH} "Done"
LangString SetupDoneLabel ${LANG_SIMPCHINESE} "完成"

Var SetupDialog
Var SetupLogo
Var SetupFont
Var SetupButtonFont
Var SetupSubtitle
Var SetupInstall
Var SetupInstallCompact
Var SetupOptionsButton
Var SetupOptionsOpen
Var SetupPathLabelHwnd
Var SetupPath
Var SetupShortcut
Var SetupFooter
Var SetupSucceeded

!define UninstallKey "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotepadCP"
Var IconSectionFlags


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

!macro SafeDirectory PATH FAILURE
  System::Call 'kernel32::GetFileAttributesW(w "${PATH}") i.r0 ?e'
  Pop $1
  ${If} $0 == -1
    ${If} $1 != 2
    ${AndIf} $1 != 3
      Goto ${FAILURE}
    ${EndIf}
  ${Else}
    IntOp $0 $0 & 0x410
    StrCmp $0 16 +2
    Goto ${FAILURE}
  ${EndIf}
!macroend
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
  CreateShortcut "$SMPROGRAMS\NotepadCP\NotepadCP.lnk" "$INSTDIR\NotepadCP.exe" "" "$INSTDIR\NotepadCP.exe" 0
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
    Abort
  restoration_pending:
    DetailPrint "Rollback files kept in $StageDir\old"
    MessageBox MB_ICONSTOP|MB_OK "Could not restore all files. Previous files were preserved in $StageDir\old for recovery." /SD IDOK
    SetErrorLevel 2
    Abort
  main_done:
    StrCpy $SetupSucceeded 1
SectionEnd

Section /o "$(ShortcutName)" SEC_DESKTOP
  SetOutPath "$INSTDIR"
  IfFileExists "$DESKTOP\NotepadCP.lnk" 0 add_desktop
  ReadRegDWORD $0 HKCU "${UninstallKey}" "DesktopShortcut"
  StrCmp $0 1 add_desktop
  DetailPrint "An unrelated NotepadCP desktop shortcut exists; leaving it alone."
  Goto desktop_done
  add_desktop:
    ClearErrors
    CreateShortcut "$DESKTOP\NotepadCP.lnk" "$INSTDIR\NotepadCP.exe" "" "$INSTDIR\NotepadCP.exe" 0
    IfErrors desktop_done
    WriteRegDWORD HKCU "${UninstallKey}" "DesktopShortcut" 1
  desktop_done:
SectionEnd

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

Function .onInit
  SetShellVarContext current
  SetRegView 64
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\NotepadCP"
  StrCpy $ExistingInstall 0
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\NotepadCP.InstallTransaction") p.r0 ?e'
  Pop $1
  StrCpy $InstallMutex $0
  StrCmp $InstallMutex 0 setup_busy
  StrCmp $1 183 setup_busy
  !insertmacro SafeDirectory "$LOCALAPPDATA\Programs" unrelated
  !insertmacro SafeDirectory "$INSTDIR" unrelated
  !insertmacro CheckOwnership
  StrCmp $0 1 owned
  IfFileExists "$INSTDIR\*.*" unrelated
  Goto ready
  owned:
    StrCpy $ExistingInstall 1
    ReadRegDWORD $0 HKCU "${UninstallKey}" "DesktopShortcut"
    StrCmp $0 1 0 ready
    IfFileExists "$DESKTOP\NotepadCP.lnk" 0 ready
    SectionGetFlags ${SEC_DESKTOP} $IconSectionFlags
    IntOp $IconSectionFlags $IconSectionFlags | 1
    SectionSetFlags ${SEC_DESKTOP} $IconSectionFlags
  ready:
    Call WaitForEditor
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

; Ask Restart Manager only about the binary at the fixed installation path.
; This does not enumerate by process name, so portable/other copies are not
; mistaken for the editor we are replacing. Never shut down or restart anything.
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
    StrCpy $EditorIssue "$(EditorCheckPrompt)"
    Return
  probe_busy:
    StrCpy $EditorIssue "$(EditorBusyPrompt)"
  probe_done:
FunctionEnd

Function EnsureEditorClosed
  editor_retry:
    Call ProbeEditorUse
    StrCmp $EditorIssue "" editor_ready
    IfSilent editor_cancel
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "$EditorIssue" IDRETRY editor_retry
  editor_cancel:
    ; No install state exists yet. Quit the installer immediately on Cancel.
    SetErrorLevel 1
    Quit
  editor_ready:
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
    StrCpy $0 $WaitPid
    System::Call 'kernel32::OpenProcess(i 0x101000, i 0, i r0) p.r1 ?e'
    Pop $2
    StrCpy $PidHandle $1
    StrCmp $PidHandle 0 0 identify
    StrCmp $2 87 wait_done wait_failed
  identify:
    StrCpy $0 $PidHandle
    StrCpy $2 ${NSIS_MAX_STRLEN}
    System::Call 'kernel32::QueryFullProcessImageNameW(p r0, i 0, w .r1, *i r2) i.r3'
    StrCmp $3 0 close_failed
    StrCmp $1 "$INSTDIR\NotepadCP.exe" 0 close_failed
    System::Call 'kernel32::WaitForSingleObject(p r0, i 15000) i.r2'
    System::Call 'kernel32::CloseHandle(p r0)'
    StrCmp $2 0 wait_done wait_failed
  close_failed:
    System::Call 'kernel32::CloseHandle(p r0)'
  wait_failed:
    MessageBox MB_ICONSTOP|MB_OK "Could not confirm that the specified NotepadCP process exited. Close the editor and rerun setup." /SD IDOK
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
  StrCmp "$INSTDIR" "$LOCALAPPDATA\Programs\NotepadCP" 0 wrong_folder
  !insertmacro SafeDirectory "$LOCALAPPDATA\Programs" wrong_folder
  !insertmacro SafeDirectory "$INSTDIR" wrong_folder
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
  StrCmp "$INSTDIR" "$LOCALAPPDATA\Programs\NotepadCP" 0 uninstall_failed
  !insertmacro SafeDirectory "$LOCALAPPDATA\Programs" uninstall_failed
  !insertmacro SafeDirectory "$INSTDIR" uninstall_failed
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
