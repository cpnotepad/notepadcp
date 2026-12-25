; SPDX-License-Identifier: MIT
; Called only on an exact app-specific destination. Never install directly in
; a chosen parent, drive root, UNC/device namespace, or through a junction.
!macro ValidateTargetPath FAIL
  StrLen $R0 $INSTDIR
  ${If} $R0 > 210
    Goto ${FAIL}
  ${EndIf}
  StrCpy $R0 $INSTDIR 2 1
  StrCmp $R0 ":\" +2
    Goto ${FAIL}
  StrCpy $R0 $INSTDIR 3
  System::Call 'kernel32::GetDriveTypeW(w R0) i.r0'
  StrCmp $0 3 +2 ; DRIVE_FIXED
    Goto ${FAIL}
  ${GetFileName} "$INSTDIR" $R0
  StrCmp $R0 "NotepadCP" +2
    Goto ${FAIL}
  GetFullPathName $R0 "$INSTDIR"
  StrCmp $R0 "$INSTDIR" +2
    Goto ${FAIL}
  ; Each component is a plain filesystem directory or does not yet exist.
  ; Rooted local paths only. Reject aliases and Win32 special syntax too.
  StrCpy $R1 3
  StrCpy $R3 ""
  ${Do}
    StrCpy $R0 $INSTDIR 1 $R1
    ${If} $R0 == ""
      ${ExitDo}
    ${EndIf}
    ${If} $R0 == ":"
    ${OrIf} $R0 == "/"
    ${OrIf} $R0 == "*"
    ${OrIf} $R0 == "?"
    ${OrIf} $R0 == "|"
    ${OrIf} $R0 == "<"
    ${OrIf} $R0 == ">"
    ${OrIf} $R0 == '$\"'
      Goto ${FAIL}
    ${EndIf}
    ${If} $R0 == "\"
      ${If} $R3 == "."
      ${OrIf} $R3 == " "
      ${OrIf} $R3 == "\"
      ${OrIf} $R3 == ""
        Goto ${FAIL}
      ${EndIf}
    ${EndIf}
    StrCpy $R3 $R0
    IntOp $R1 $R1 + 1
  ${Loop}
  StrCpy $R0 "$INSTDIR"
  ${Do}
    !insertmacro SafeDirectory "$R0" ${FAIL}
    StrLen $R1 "$R0"
    ${If} $R1 <= 3
      ${ExitDo}
    ${EndIf}
    ${GetParent} "$R0" $R0
    ; FileFunc GetParent of C:\first-component is C: (not C:\).
    ${If} $R0 == ""
      Goto ${FAIL}
    ${EndIf}
    StrLen $R1 "$R0"
    ${If} $R1 == 2
      StrCpy $R0 "$R0\"
    ${EndIf}
  ${Loop}
!macroend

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
