; SPDX-License-Identifier: MIT
; Compiled only by disposable Windows QA. Does not install or change anything.
Unicode true
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!ifdef NSIS_WIN32_MAKENSIS
  !include "${__FILEDIR__}\setup-path-guard.nsh"
!else
  !include "${__FILEDIR__}/setup-path-guard.nsh"
!endif
Name "NotepadCP path guard QA"
OutFile "${OUTPUT}"
RequestExecutionLevel user
SilentInstall silent
Function .onInit
  ReadEnvStr $INSTDIR NOTEPADCP_QA_TARGET
  !insertmacro ValidateTargetPath invalid
  SetErrorLevel 0
  Quit
  invalid:
  SetErrorLevel 2
  Quit
FunctionEnd
Section
SectionEnd
