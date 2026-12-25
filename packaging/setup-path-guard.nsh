; SPDX-License-Identifier: MIT
; Shared by the installer, uninstaller, and read-only native path acceptance test.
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
  ; The NSIS instruction expands the final component using FindFirstFile and
  ; returns empty if it does not exist. Use Win32 only for lexical identity;
  ; inspect the actual filesystem separately below, including every ancestor.
  StrCpy $8 0
  System::Call 'kernel32::GetFullPathNameW(w "$INSTDIR", i ${NSIS_MAX_STRLEN}, w .r9, p 0) i.r8'
  ${If} $8 == 0
  ${OrIf} $8 >= ${NSIS_MAX_STRLEN}
    Goto ${FAIL}
  ${EndIf}
  StrCmp $9 "$INSTDIR" +2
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
    ; Check the final component of each prefix for DOS device names even
    ; when that directory does not yet exist. Never pass a device to I/O.
    StrCpy $0 -1
    System::Call 'ntdll::RtlIsDosDeviceName_U(w "$R0") i.r0'
    StrCmp $0 0 +2
      Goto ${FAIL}
    !insertmacro SafeDirectory "$R0" ${FAIL}
    ${If} $0 != -1
      ; This component exists: retain the NSIS long-name check to reject an
      ; 8.3 alias. SafeDirectory independently rejects reparse points/files.
      GetFullPathName $R4 "$R0"
      StrCmp $R4 "$R0" +2
        Goto ${FAIL}
    ${EndIf}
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
