; SPDX-License-Identifier: MIT
; One visual shell hosts the native controls for all three installer phases.
; Compile-time pages still belong to NSIS, never the install transaction UI.

!include "${__FILEDIR__}${NCP_SOURCE_SEP}setup-style.nsh"

Function SetupNextClick
  Pop $0
  StrCmp $SetupMode "home" 0 setup_send_next
  StrCmp $SetupHomeBusy 1 0 setup_send_next
  StrCpy $EditorConsent 1
  setup_send_next:
  GetDlgItem $0 $HWNDPARENT 1
  System::Call 'user32::PostMessageW(p $HWNDPARENT, i ${WM_COMMAND}, p 1, p r0) i'
FunctionEnd

Function SetupCloseClick
  Pop $0
  StrCmp $SetupMode "done" 0 closing_home
  ; Closing an already installed setup is not confirmation to create a link.
  StrCpy $SetupCompleteClosed 1
  GetDlgItem $0 $HWNDPARENT 1
  System::Call 'user32::PostMessageW(p $HWNDPARENT, i ${WM_COMMAND}, p 1, p r0) i'
  Return
  closing_home:
    GetDlgItem $0 $HWNDPARENT 2
    System::Call 'user32::PostMessageW(p $HWNDPARENT, i ${WM_COMMAND}, p 2, p r0) i'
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
  ; The CTA never moves: options occupy their own reserved space, not the
  ; CTA or subtitle bounds. Paint the whole canvas including revealed areas.
  ${If} $SetupOptionsOpen == 1
    ShowWindow $SetupSubtitle ${SW_HIDE}
    ShowWindow $SetupPathLabelHwnd ${SW_SHOW}
    ShowWindow $SetupPath ${SW_SHOW}
    ShowWindow $SetupBrowseButton ${SW_SHOW}
    ShowWindow $SetupPathHintHwnd ${SW_SHOW}
    ${NSD_SetText} $SetupOptionsButton "$(SetupOptionsHide)"
  ${Else}
    ShowWindow $SetupSubtitle ${SW_SHOW}
    ShowWindow $SetupPathLabelHwnd ${SW_HIDE}
    ShowWindow $SetupPath ${SW_HIDE}
    ShowWindow $SetupBrowseButton ${SW_HIDE}
    ShowWindow $SetupPathHintHwnd ${SW_HIDE}
    ${NSD_SetText} $SetupOptionsButton "$(SetupOptionsLabel)"
  ${EndIf}
  Call SetupRepaint
FunctionEnd

Function SetupBrowseClick
  Pop $0
  ${If} $ExistingInstall == 1
    ; Updates are pinned. This button is explicitly labelled "Open folder".
    Call CheckInstallTarget
    StrCmp $R9 1 0 browse_end
    ExecShell "open" "$INSTDIR"
    Return
  ${EndIf}
  ; The Windows shell chooser cannot preselect a not-yet-created directory.
  ; Walk to the nearest existing parent without modifying the edit control.
  ${NSD_GetText} $SetupPath $R6
  ; An unfinished manual draft may be UNC/relative. Do not probe a network
  ; share merely because Browse was clicked; start at the safe default.
  StrCpy $R7 $R6 2 1
  StrCmp $R7 ":\" 0 browse_fallback
  StrCpy $R7 $R6 3
  System::Call 'kernel32::GetDriveTypeW(w R7) i.r0'
  StrCmp $0 3 browse_seed
  browse_fallback:
    StrCpy $R6 "$LOCALAPPDATA"
    Goto browse_choose
  browse_seed:
  ${Do}
    IfFileExists "$R6\." browse_choose
    ${GetParent} "$R6" $R7
    ${If} $R7 == ""
    ${OrIf} $R7 == $R6
      StrCpy $R6 "$LOCALAPPDATA"
      ${ExitDo}
    ${EndIf}
    StrCpy $R6 "$R7"
    StrLen $R7 $R6
    ${If} $R7 == 2
      StrCpy $R6 "$R6\"
    ${EndIf}
  ${Loop}
  browse_choose:
  nsDialogs::SelectFolderDialog "$(SetupPickFolder)" "$R6"
  Pop $R6
  StrCmp $R6 error browse_end
  StrCmp $R6 "" browse_end
  ; The picker returns a real folder. Normalize the ending once and validate
  ; it before showing the result. Cancel/error leave even a manual draft alone.
  ${GetFileName} "$R6" $R7
  ${If} $R7 != "NotepadCP"
    StrCpy $R7 $R6 1 -1
    ${If} $R7 != "\"
      StrCpy $R6 "$R6\"
    ${EndIf}
    StrCpy $R6 "$R6NotepadCP"
  ${EndIf}
  StrCpy $R5 "$INSTDIR"
  StrCpy $INSTDIR "$R6"
  Call CheckInstallTarget
  ${If} $R9 != 1
    StrCpy $INSTDIR "$R5"
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(SetupInvalidFolder)"
    Return
  ${EndIf}
  ${NSD_SetText} $SetupPath "$INSTDIR"
  browse_end:
FunctionEnd

; Create the common art and title on any of the engine's underlying dialogs.
; Because this uses identical coordinates it never looks like a new window.
Function SetupCommonArtwork
  StrCmp $SetupLogo "" 0 setup_logo_cached
    InitPluginsDir
    File /oname=$PLUGINSDIR\notepadcp-brand.ico "${ICON}"
    System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i.r0'
    IntCmp $0 96 +2 0 +2
    StrCpy $0 96
    IntOp $0 $0 * 64
    IntOp $0 $0 / 96
    System::Call 'user32::LoadImageW(p 0, w "$PLUGINSDIR\notepadcp-brand.ico", i 1, i r0, i r0, i 0x10) p.r1'
    StrCpy $SetupLogo $1
    CreateFont $SetupFont "Segoe UI" 24 600
    CreateFont $SetupButtonFont "Segoe UI" 11 600
    CreateFont $SetupCloseFont "Segoe UI" 15 400
  setup_logo_cached:
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "", i 0x50000203, i 0, i 0, i 0, i 0, p $SetupDialog, p 0, p 0, p 0) p.r5'
  !insertmacro SetupPlace $5 40 7 20 26
  SendMessage $5 ${STM_SETIMAGE} ${IMAGE_ICON} $SetupLogo
  SetCtlColors $5 "" FFFFFF
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "NotepadCP", i 0x50000001, i 0, i 0, i 0, i 0, p $SetupDialog, p 0, p 0, p 0) p.r5'
  !insertmacro SetupPlace $5 3 34 94 15
  SendMessage $5 ${WM_SETFONT} $SetupFont 1
  SetCtlColors $5 171D2B FFFFFF
FunctionEnd

Function SetupHome
  nsDialogs::Create 1044
  Pop $SetupDialog
  StrCmp $SetupDialog error 0 +2
  Abort
  StrCpy $SetupMode "home"
  ShowWindow $SetupDialog ${SW_HIDE}
  Call SetupFitCanvas
  Call SetupCommonArtwork

  Call ProbeEditorUse
  StrCpy $SetupHomeBusy 0
  StrCpy $4 "$(SetupSubtitleText)"
  StrCpy $5 "$(SetupInstallLabel)"
  ${If} $EditorIssue == "busy"
    StrCpy $SetupHomeBusy 1
    StrCpy $4 "$(SetupEditorHint)"
    StrCpy $5 "$(SetupCloseAndInstall)"
  ${EndIf}
  nsDialogs::CreateControl STATIC "${WS_CHILD}|${WS_VISIBLE}|${SS_CENTER}" 0 4% 51% 92% 10% "$4"
  Pop $SetupSubtitle
  SetCtlColors $SetupSubtitle 52647B FFFFFF

  nsDialogs::CreateControl BUTTON "${WS_CHILD}|${WS_TABSTOP}|0x04008080" 0 30% 78% 40% 14% "$5"
  Pop $SetupInstall
  ${NSD_OnClick} $SetupInstall SetupNextClick

  ; Use a single left/grid edge and a complete input+button row. Heights
  ; follow the measured dialogue canvas, including system DPI/font scaling.
  ${NSD_CreateLabel} 9% 49% 82% 7% "$(SetupPathLabel)"
  Pop $SetupPathLabelHwnd
  SetCtlColors $SetupPathLabelHwnd 33445B FFFFFF
  ${NSD_CreateText} 9% 57% 62% 8% "$INSTDIR"
  Pop $SetupPath
  SetCtlColors $SetupPath 273248 FFFFFF
  SendMessage $SetupPath 0xD3 3 0xFFFFFFFF ; EC_USEFONTINFO
  ${NSD_CreateButton} 73% 56% 18% 10% "$(SetupBrowse)"
  Pop $SetupBrowseButton
  ${NSD_OnClick} $SetupBrowseButton SetupBrowseClick
  ${NSD_CreateLabel} 9% 67% 82% 9% "$(SetupPathHint)"
  Pop $SetupPathHintHwnd
  SetCtlColors $SetupPathHintHwnd 52647B FFFFFF
  ${If} $ExistingInstall == 1
    SendMessage $SetupPath ${EM_SETREADONLY} 1 0
    ${NSD_SetText} $SetupBrowseButton "$(SetupOpenFolder)"
    ${NSD_SetText} $SetupPathHintHwnd "$(SetupLockedHint)"
  ${EndIf}
  ${NSD_CreateLink} 75% 81% 22% 12% "$(SetupOptionsLabel)"
  Pop $SetupOptionsButton
  SetCtlColors $SetupOptionsButton 52647B FFFFFF
  ${NSD_OnClick} $SetupOptionsButton SetupOptionsClick

  Call SetupCreateClose
  Call SetupOptionsLayout
  ; The native button becomes visible only after its branded face exists.
  ShowWindow $SetupInstall ${SW_SHOW}
  ${NSD_SetFocus} $SetupInstall
  Call SetupRepaint
  ${NSD_CreateTimer} SetupVisiblePaint 20
  ${NSD_CreateTimer} SetupButtonTick 50
  nsDialogs::Show
FunctionEnd

Function SetupHomeLeave
  ${If} $ExistingInstall != 1
    StrCpy $R5 "$INSTDIR"
    ${NSD_GetText} $SetupPath $R6
    StrCpy $INSTDIR "$R6"
    Call CheckInstallTarget
    ${If} $R9 != 1
      StrCpy $INSTDIR "$R5"
      StrCpy $SetupOptionsOpen 1
      Call SetupOptionsLayout
      MessageBox MB_ICONEXCLAMATION|MB_OK "$(SetupInvalidFolder)"
      ${NSD_SetFocus} $SetupPath
      Abort
    ${EndIf}
  ${EndIf}
  Call EnsureEditorClosed
  Call SetupStopButtons
FunctionEnd

Function ShowSetupProgress
  ; NSIS calls this after creating but before showing the native progress
  ; dialog. Reflow the actual IDC_PROGRESS control before any paint.
  SetAutoClose true
  StrCpy $SetupMode "progress"
  FindWindow $SetupDialog "#32770" "" $HWNDPARENT
  Call SetupFitCanvas
  GetDlgItem $0 $SetupDialog 1006
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $SetupDialog 1016
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $SetupDialog 1027
  ShowWindow $0 ${SW_HIDE}
  Call SetupCommonArtwork
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "$(SetupProgressTitle)", i 0x50000001, i 0, i 0, i 0, i 0, p $SetupDialog, p 0, p 0, p 0) p.r5'
  !insertmacro SetupPlace $5 4 53 92 11
  SendMessage $HWNDPARENT ${WM_GETFONT} 0 0 $0
  SendMessage $5 ${WM_SETFONT} $0 1
  SetCtlColors $5 52647B FFFFFF
  GetDlgItem $5 $SetupDialog 1004
  !insertmacro SetupPlace $5 21 70 58 3
  System::Call 'uxtheme::SetWindowTheme(p r5, w " ", w " ") i'
  SendMessage $5 0x409 0 0x00C1B900 ; #00B9C1, logo ribbon
  SendMessage $5 0x2001 0 0x00F2ECE7 ; PBM_SETBKCOLOR
  ; An inactive X in this phase prevents an interruption during commit.
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w "×", i 0x58000201, i 0, i 0, i 0, i 0, p $SetupDialog, p 0, p 0, p 0) p.r5'
  !insertmacro SetupPlace $5 91 3 7 11
  SendMessage $5 ${WM_SETFONT} $SetupCloseFont 1
  SetCtlColors $5 BABFC8 FFFFFF
FunctionEnd

Function SetupComplete
  StrCmp $SetupSucceeded 1 +2
  Abort
  nsDialogs::Create 1044
  Pop $SetupDialog
  StrCmp $SetupDialog error 0 +2
  Abort
  StrCpy $SetupMode "done"
  StrCpy $SetupCompleteClosed 0
  StrCpy $SetupCompleteApplied 0
  ShowWindow $SetupDialog ${SW_HIDE}
  Call SetupFitCanvas
  Call SetupCommonArtwork
  ; Independent native checkboxes, scaled with the measured dialog canvas.
  ${NSD_CreateCheckbox} 25% 59% 70% 8% "$(ShortcutName)"
  Pop $SetupShortcut
  SetCtlColors $SetupShortcut 33445B FFFFFF
  ${NSD_SetState} $SetupShortcut ${BST_CHECKED}
  ${NSD_CreateCheckbox} 25% 68% 70% 8% "$(RunName)"
  Pop $SetupRun
  SetCtlColors $SetupRun 33445B FFFFFF
  ${NSD_SetState} $SetupRun ${BST_CHECKED}
  nsDialogs::CreateControl BUTTON "${WS_CHILD}|${WS_TABSTOP}|0x04008080" 0 30% 78% 40% 14% "$(SetupDoneLabel)"
  Pop $SetupInstall
  ${NSD_OnClick} $SetupInstall SetupNextClick
  Call SetupCreateClose
  Call SetupRepaint
  ShowWindow $SetupInstall ${SW_SHOW}
  ${NSD_SetFocus} $SetupInstall
  Call SetupRepaint
  ; Reveal the completion status only after its button surfaces are ready.
  nsDialogs::CreateControl STATIC "${WS_CHILD}|${WS_VISIBLE}|${SS_CENTER}" 0 4% 50% 92% 8% "$(SetupSuccessTitle)"
  Pop $SetupSubtitle
  SetCtlColors $SetupSubtitle 52647B FFFFFF
  ; Invalidate once more after the new dialog is visible; activation is
  ; not needed to paint the completion button.
  ${NSD_CreateTimer} SetupVisiblePaint 20
  ${NSD_CreateTimer} SetupButtonTick 50
  nsDialogs::Show
FunctionEnd

Function SetupCompleteLeave
  ; The native page-leave callback runs only when moving forward. It covers
  ; both the custom Done button and keyboard completion. The custom X also
  ; advances the finished page, but explicitly suppresses this side effect.
  StrCmp $SetupSucceeded 1 0 setup_complete_leave_done
  StrCmp $SetupCompleteClosed 1 setup_complete_leave_done
  IfSilent setup_complete_leave_done
  StrCmp $SetupCompleteApplied 1 setup_complete_leave_done
  StrCpy $SetupCompleteApplied 1
  ${NSD_GetState} $SetupShortcut $0
  StrCmp $0 ${BST_CHECKED} 0 setup_complete_leave_run
  Call CreateDesktopShortcut
  setup_complete_leave_run:
  ${NSD_GetState} $SetupRun $0
  StrCmp $0 ${BST_CHECKED} 0 setup_complete_leave_done
  Call LaunchInstalledEditor
  setup_complete_leave_done:
  Call SetupStopButtons
FunctionEnd

Function SetupCreateClose
  ${NSD_CreateLink} 91% 3% 7% 11% "$(SetupCloseLabel)"
  Pop $SetupClose
  ${NSD_OnClick} $SetupClose SetupCloseClick
  Call SetupCreateButtonFace
  Pop $SetupInstallFace
  !insertmacro SetupPlace $SetupInstall 30 78 40 14
  !insertmacro SetupPlace $SetupInstallFace 30 78 40 14
  Call SetupCreateButtonFace
  Pop $SetupCloseFace
  !insertmacro SetupPlace $SetupCloseFace 90 2 9 13
  System::Call 'user32::SetWindowPos(p $SetupInstallFace, p 0, i 0, i 0, i 0, i 0, i 0x13) i'
  System::Call 'user32::SetWindowPos(p $SetupCloseFace, p 0, i 0, i 0, i 0, i 0, i 0x13) i'
FunctionEnd

Function SetupStopButtons
  ${NSD_KillTimer} SetupVisiblePaint
  ${NSD_KillTimer} SetupButtonTick
  Call SetupFreeButtonImages
FunctionEnd

Function .onGUIEnd
  Call SetupFreeButtonImages
  StrCmp $SetupLogo "" +2
  System::Call 'user32::DestroyIcon(p $SetupLogo) i'
  StrCmp $SetupFont "" +2
  System::Call 'gdi32::DeleteObject(p $SetupFont) i'
  StrCmp $SetupButtonFont "" +2
  System::Call 'gdi32::DeleteObject(p $SetupButtonFont) i'
  StrCmp $SetupCloseFont "" +2
  System::Call 'gdi32::DeleteObject(p $SetupCloseFont) i'
FunctionEnd
