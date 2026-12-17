Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!ifndef PAYLOAD
  !error "Define PAYLOAD as an absolute path to the staged portable files."
!endif
!ifndef OUTPUT
  !error "Define OUTPUT as an absolute path for the installer."
!endif
!ifndef VERSION
  !define VERSION "0.2.0"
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
OutFile "${OUTPUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\NotepadCP"
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${PAYLOAD}${NCP_SOURCE_SEP}LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

LangString CoreName ${LANG_ENGLISH} "NotepadCP (required)"
LangString CoreName ${LANG_SIMPCHINESE} "NotepadCP（必选）"
LangString ShortcutName ${LANG_ENGLISH} "Create a desktop shortcut"
LangString ShortcutName ${LANG_SIMPCHINESE} "创建桌面快捷方式"

!define UninstallKey "Software\Microsoft\Windows\CurrentVersion\Uninstall\NotepadCP"
Var IconSectionFlags

Section "$(CoreName)" SEC_MAIN
  SectionIn RO
  SetOutPath "$INSTDIR"
  ; Stage to a sibling and atomically replace the old EXE without killing it.
  ClearErrors
  File /oname=NotepadCP.new.exe "${PAYLOAD}${NCP_SOURCE_SEP}NotepadCP.exe"
  IfErrors replace_failed
  System::Call 'kernel32::MoveFileExW(w "$INSTDIR\NotepadCP.new.exe", w "$INSTDIR\NotepadCP.exe", i 9) i .r0'
  StrCmp $0 0 replace_failed
  ClearErrors
  FileOpen $0 "$INSTDIR\.notepadcp-package" w
  IfErrors write_failed
  FileWrite $0 "NotepadCP ${VERSION}"
  FileClose $0
  File "${PAYLOAD}${NCP_SOURCE_SEP}LICENSE"
  File "${PAYLOAD}${NCP_SOURCE_SEP}README.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}README.zh-CN.md"
  SetOutPath "$INSTDIR\licenses"
  File "${PAYLOAD}${NCP_SOURCE_SEP}licenses${NCP_SOURCE_SEP}Apache-2.0.txt"
  File "${PAYLOAD}${NCP_SOURCE_SEP}licenses${NCP_SOURCE_SEP}CPUI-NOTICE"
  File "${PAYLOAD}${NCP_SOURCE_SEP}licenses${NCP_SOURCE_SEP}THIRD-PARTY-NOTICES.txt"
  SetOutPath "$INSTDIR\plugins"
  File "${PAYLOAD}${NCP_SOURCE_SEP}plugins${NCP_SOURCE_SEP}notepadcp-core-themes.json"
  File "${PAYLOAD}${NCP_SOURCE_SEP}plugins${NCP_SOURCE_SEP}notepadcp-syntax.json"
  File "${PAYLOAD}${NCP_SOURCE_SEP}plugins${NCP_SOURCE_SEP}notepadcp-themes.json"
  File "${PAYLOAD}${NCP_SOURCE_SEP}plugins${NCP_SOURCE_SEP}notepadcp-text-tools.json"
  SetOutPath "$INSTDIR\docs"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}plugins.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}compatibility.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}BUILD.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}USAGE.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}USAGE.zh-CN.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}plugin-porting.md"
  File "${PAYLOAD}${NCP_SOURCE_SEP}docs${NCP_SOURCE_SEP}preferences-matrix.md"
  IfErrors write_failed

  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors write_failed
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
  Goto main_done

  replace_failed:
    Delete "$INSTDIR\NotepadCP.new.exe"
    MessageBox MB_ICONSTOP|MB_OK "Couldn't replace NotepadCP.exe. Close all NotepadCP windows and try again." /SD IDOK
    SetErrorLevel 1
    Abort
  write_failed:
    MessageBox MB_ICONSTOP|MB_OK "Couldn't finish writing the installed files. Verify that the folder is writable and try again." /SD IDOK
    SetErrorLevel 1
    Abort
  main_done:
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

Function .onInit
  SetShellVarContext current
  SetRegView 64
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\NotepadCP"
  ; Never install over an unrelated directory (even if /D= was supplied).
  IfFileExists "$INSTDIR\.notepadcp-package" owned
  IfFileExists "$INSTDIR\*.*" 0 clean
  MessageBox MB_ICONSTOP|MB_OK "The target folder already exists and isn't a NotepadCP installer folder. Move it aside before continuing." /SD IDOK
  Abort
  owned:
    ReadRegDWORD $0 HKCU "${UninstallKey}" "DesktopShortcut"
    StrCmp $0 1 0 clean
    IfFileExists "$DESKTOP\NotepadCP.lnk" 0 clean
    SectionGetFlags ${SEC_DESKTOP} $IconSectionFlags
    IntOp $IconSectionFlags $IconSectionFlags | 1
    SectionSetFlags ${SEC_DESKTOP} $IconSectionFlags
  clean:
FunctionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  StrCmp "$INSTDIR" "$LOCALAPPDATA\Programs\NotepadCP" 0 wrong_folder
  IfFileExists "$INSTDIR\.notepadcp-package" owned
  wrong_folder:
    MessageBox MB_ICONSTOP|MB_OK "This uninstaller isn't in a recognized NotepadCP installation folder." /SD IDOK
    SetErrorLevel 1
    Abort
  owned:
FunctionEnd

Section "Uninstall"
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
