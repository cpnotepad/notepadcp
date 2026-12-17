; SPDX-License-Identifier: MIT
; Native Win32 controls keep tab order, scaling and accessibility. The
; install transaction, unattended switches and destination stay in installer.nsi.

; Hide legacy navigation only on the custom screens. Use NSIS's existing
; Next command to validate/leave the page; never run a section from a click.
Function HideSetupNav
  GetDlgItem $0 $HWNDPARENT 1
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $HWNDPARENT 2
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $HWNDPARENT 3
  ShowWindow $0 ${SW_HIDE}
FunctionEnd

Function ShowSetupProgress
  SetAutoClose true ; advances to our branded finish page only on success
  GetDlgItem $0 $HWNDPARENT 1
  ShowWindow $0 ${SW_SHOW}
  GetDlgItem $0 $HWNDPARENT 2
  ShowWindow $0 ${SW_SHOW}
FunctionEnd

Function SetupNextClick
  Pop $0
  GetDlgItem $0 $HWNDPARENT 1
  ; Post instead of SendMessage: nsDialogs still owns the current callback.
  System::Call 'user32::PostMessageW(p $HWNDPARENT, i ${WM_COMMAND}, p 1, p r0) i'
FunctionEnd

Function SetupBranding
  StrCmp $SetupLogo "" 0 brand_loaded
  InitPluginsDir
  File /oname=$PLUGINSDIR\notepadcp-brand.ico "${ICON}"
  ; Pick a real icon image at the current window's DPI. The .ico has 7 sizes.
  StrCpy $0 0
  System::Call 'user32::GetDpiForWindow(p $SetupDialog) i.r0'
  IntCmp $0 96 +2 0 +2
  StrCpy $0 96
  IntOp $0 $0 * 48
  IntOp $0 $0 / 96
  System::Call 'user32::LoadImageW(p 0, w "$PLUGINSDIR\notepadcp-brand.ico", i 1, i r0, i r0, i 0x10) p.r1'
  StrCpy $SetupLogo $1
  CreateFont $SetupFont "Segoe UI" 23 600
  CreateFont $SetupButtonFont "Segoe UI" 11 600
  brand_loaded:
  nsDialogs::CreateControl STATIC "${WS_CHILD}|${WS_VISIBLE}|${SS_ICON}|${SS_CENTERIMAGE}" 0 40% 5% 20% 25% ""
  Pop $0
  SendMessage $0 ${STM_SETIMAGE} ${IMAGE_ICON} $SetupLogo
  SetCtlColors $0 "" FFFFFF
FunctionEnd

Function SetupOptionsClick
  Pop $0
  StrCmp $SetupOptionsOpen 1 0 setup_expand
  StrCpy $SetupOptionsOpen 0
  Goto setup_update_controls
  setup_expand:
    StrCpy $SetupOptionsOpen 1
  setup_update_controls:
    Call SetupOptionsLayout
FunctionEnd

Function SetupOptionsLayout
  ${If} $SetupOptionsOpen == 1
    ShowWindow $SetupSubtitle ${SW_HIDE}
    ShowWindow $SetupInstall ${SW_HIDE}
    ShowWindow $SetupFooter ${SW_HIDE}
    ShowWindow $SetupPathLabelHwnd ${SW_SHOW}
    ShowWindow $SetupPath ${SW_SHOW}
    ShowWindow $SetupShortcut ${SW_SHOW}
    ShowWindow $SetupInstallCompact ${SW_SHOW}
    ${NSD_SetText} $SetupOptionsButton "$(SetupOptionsHide)"
  ${Else}
    ShowWindow $SetupSubtitle ${SW_SHOW}
    ShowWindow $SetupInstall ${SW_SHOW}
    ShowWindow $SetupFooter ${SW_SHOW}
    ShowWindow $SetupPathLabelHwnd ${SW_HIDE}
    ShowWindow $SetupPath ${SW_HIDE}
    ShowWindow $SetupShortcut ${SW_HIDE}
    ShowWindow $SetupInstallCompact ${SW_HIDE}
    ${NSD_SetText} $SetupOptionsButton "$(SetupOptionsLabel)"
  ${EndIf}
FunctionEnd

Function SetupHome
  nsDialogs::Create 1044
  Pop $SetupDialog
  StrCmp $SetupDialog error 0 +2
  Abort
  Call HideSetupNav
  SetCtlColors $SetupDialog "" FFFFFF
  Call SetupBranding

  nsDialogs::CreateControl STATIC "${WS_CHILD}|${WS_VISIBLE}|${SS_CENTER}" 0 3% 32% 94% 19% "NotepadCP"
  Pop $0
  SendMessage $0 ${WM_SETFONT} $SetupFont 1
  SetCtlColors $0 14243D FFFFFF

  nsDialogs::CreateControl STATIC "${WS_CHILD}|${WS_VISIBLE}|${SS_CENTER}" 0 4% 52% 92% 13% "$(SetupSubtitleText)"
  Pop $SetupSubtitle
  SetCtlColors $SetupSubtitle 53647A FFFFFF

  nsDialogs::CreateControl BUTTON "${WS_CHILD}|${WS_VISIBLE}|${WS_TABSTOP}|${BS_DEFPUSHBUTTON}" 0 32% 66% 36% 15% "$(SetupInstallLabel)"
  Pop $SetupInstall
  SendMessage $SetupInstall ${WM_SETFONT} $SetupButtonFont 1
  ${NSD_OnClick} $SetupInstall SetupNextClick

  ${NSD_CreateLabel} 13% 50% 74% 10% "$(SetupPathLabel)"
  Pop $SetupPathLabelHwnd
  SetCtlColors $SetupPathLabelHwnd 33445B FFFFFF
  nsDialogs::CreateControl EDIT "${WS_CHILD}|${WS_VISIBLE}|${WS_TABSTOP}|${ES_READONLY}|${ES_AUTOHSCROLL}" ${WS_EX_CLIENTEDGE} 13% 60% 74% 8% "$INSTDIR"
  Pop $SetupPath
  ${NSD_CreateCheckbox} 13% 72% 74% 10% "$(ShortcutName)"
  Pop $SetupShortcut
  SetCtlColors $SetupShortcut 33445B FFFFFF
  SectionGetFlags ${SEC_DESKTOP} $0
  IntOp $0 $0 & ${SF_SELECTED}
  ${NSD_SetState} $SetupShortcut $0
  ${NSD_CreateButton} 30% 86% 40% 12% "$(SetupInstallLabel)"
  Pop $SetupInstallCompact
  SendMessage $SetupInstallCompact ${WM_SETFONT} $SetupButtonFont 1
  ${NSD_OnClick} $SetupInstallCompact SetupNextClick

  ${NSD_CreateLabel} 4% 91% 65% 9% "$(SetupFooterText)"
  Pop $SetupFooter
  SetCtlColors $SetupFooter 53647A FFFFFF
  ${NSD_CreateButton} 73% 86% 23% 12% "$(SetupOptionsLabel)"
  Pop $SetupOptionsButton
  ${NSD_OnClick} $SetupOptionsButton SetupOptionsClick

  Call SetupOptionsLayout
  System::Call 'user32::SetFocus(p $SetupInstall) p'
  nsDialogs::Show
FunctionEnd

Function SetupHomeLeave
  ${NSD_GetState} $SetupShortcut $0
  SectionGetFlags ${SEC_DESKTOP} $1
  IntOp $1 $1 & ~${SF_SELECTED}
  IntOp $1 $1 | $0
  SectionSetFlags ${SEC_DESKTOP} $1
FunctionEnd

Function SetupComplete
  StrCmp $SetupSucceeded 1 +2
  Abort
  nsDialogs::Create 1044
  Pop $SetupDialog
  StrCmp $SetupDialog error 0 +2
  Abort
  Call HideSetupNav
  SetCtlColors $SetupDialog "" FFFFFF
  Call SetupBranding
  nsDialogs::CreateControl STATIC "${WS_CHILD}|${WS_VISIBLE}|${SS_CENTER}" 0 3% 32% 94% 21% "$(SetupSuccessTitle)"
  Pop $0
  SendMessage $0 ${WM_SETFONT} $SetupFont 1
  SetCtlColors $0 14243D FFFFFF
  nsDialogs::CreateControl STATIC "${WS_CHILD}|${WS_VISIBLE}|${SS_CENTER}" 0 4% 54% 92% 13% "$(SetupSubtitleText)"
  Pop $0
  SetCtlColors $0 53647A FFFFFF
  nsDialogs::CreateControl BUTTON "${WS_CHILD}|${WS_VISIBLE}|${WS_TABSTOP}|${BS_DEFPUSHBUTTON}" 0 32% 69% 36% 15% "$(SetupDoneLabel)"
  Pop $0
  SendMessage $0 ${WM_SETFONT} $SetupButtonFont 1
  ${NSD_OnClick} $0 SetupNextClick
  System::Call 'user32::SetFocus(p r0) p'
  nsDialogs::Show
FunctionEnd

Function .onGUIEnd
  StrCmp $SetupLogo "" +2
  System::Call 'user32::DestroyIcon(p $SetupLogo) i'
  StrCmp $SetupFont "" +2
  System::Call 'gdi32::DeleteObject(p $SetupFont) i'
  StrCmp $SetupButtonFont "" +2
  System::Call 'gdi32::DeleteObject(p $SetupButtonFont) i'
FunctionEnd
