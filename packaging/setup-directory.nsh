; SPDX-License-Identifier: MIT


Function CheckInstallTarget
  StrCpy $R9 0
  !insertmacro ValidateTargetPath target_invalid
  ${If} $ExistingInstall == 1
    StrCmp "$INSTDIR" "$LockedTarget" 0 target_invalid
    !insertmacro CheckOwnership
    StrCmp $0 1 target_ok target_invalid
  ${EndIf}
  ; A fresh selection never adopts another installation or any existing file.
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i.r0 ?e'
  Pop $1
  ${If} $0 == -1
    StrCmp $1 2 target_ok
    StrCmp $1 3 target_ok target_invalid
  ${EndIf}
  System::Call 'shlwapi::PathIsDirectoryEmptyW(w "$INSTDIR") i.r0'
  StrCmp $0 0 target_invalid
  target_ok:
    StrCpy $R9 1
  target_invalid:
FunctionEnd

!macro VerifyUninstallLocation FAIL
  ReadRegStr $R8 HKCU "${UninstallKey}" "InstallLocation"
  ${If} $R8 == ""
    ; Legacy default only; a copied custom uninstaller has no authority.
    StrCpy $R8 "$LOCALAPPDATA\Programs\NotepadCP"
  ${EndIf}
  StrCmp "$INSTDIR" "$R8" +2
    Goto ${FAIL}
  !insertmacro ValidateTargetPath ${FAIL}
!macroend
