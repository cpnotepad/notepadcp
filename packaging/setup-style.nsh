; SPDX-License-Identifier: MIT
; No native dependency is added: the installed Windows controls remain
; keyboard-accessible buttons; only their visible surfaces are customized.

Var SetupCanvasW
Var SetupCanvasH
Var SetupMode
Var SetupClose
Var SetupCloseFont
Var SetupPaintMainBmp
Var SetupPaintCloseBmp
Var SetupPaintState
Var SetupInstallFace
Var SetupCloseFace
Var SetupPaintButton
Var SetupPaintOverlay
Var SetupPaintPrior
Var SetupPaintText
Var SetupPaintFont
Var SetupPaintInk
Var SetupPaintFill
Var SetupPaintFocus

!macro SetupPlace CONTROL X Y WIDTH HEIGHT
  IntOp $0 $SetupCanvasW * "${X}"
  IntOp $0 $0 / 100
  IntOp $1 $SetupCanvasH * "${Y}"
  IntOp $1 $1 / 100
  IntOp $2 $SetupCanvasW * "${WIDTH}"
  IntOp $2 $2 / 100
  IntOp $3 $SetupCanvasH * "${HEIGHT}"
  IntOp $3 $3 / 100
  System::Call 'user32::MoveWindow(p ${CONTROL}, i r0, i r1, i r2, i r3, i 0) i'
!macroend

Function SetupGuiInit
  ; The custom-dialog placement was already measured in system dialog units.
  ; Reuse it as the whole client area, instead of the old header/footer slot.
  GetDlgItem $0 $HWNDPARENT 1044
  System::Call '*(i 0,i 0,i 0,i 0) p.r1'
  System::Call 'user32::GetClientRect(p r0, p r1) i.r2'
  System::Call '*$1(i, i, i.r3, i.r4)'
  System::Free $1
  IntCmp $3 300 0 setup_shell_fallback 0
  IntCmp $4 200 setup_shell_measured setup_shell_fallback setup_shell_measured
  setup_shell_fallback:
    StrCpy $3 540
    StrCpy $4 340
  setup_shell_measured:
  StrCpy $SetupCanvasW $3
  StrCpy $SetupCanvasH $4

  System::Call 'user32::GetWindowLongW(p $HWNDPARENT, i -16) i.r0'
  IntOp $0 $0 & 0xFF30FFFF ; remove caption, sizing frame and caption buttons
  System::Call 'user32::SetWindowLongW(p $HWNDPARENT, i -16, i r0) i'
  System::Call 'user32::GetWindowLongW(p $HWNDPARENT, i -20) i.r0'
  IntOp $0 $0 & 0xFFFFFCFE ; remove modal, client and window edge
  System::Call 'user32::SetWindowLongW(p $HWNDPARENT, i -20, i r0) i'
  System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i 0, i 0, i r3, i r4, i 0x36) i'
  ; Windows 11 rounds this shell when the compositor supports the option.
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 33, *i 2, i 4) i'
  SetCtlColors $HWNDPARENT "" FFFFFF
  Call SetupHideLegacyChrome
FunctionEnd

!macro SetupHideLegacy ID
  GetDlgItem $0 $HWNDPARENT ${ID}
  ShowWindow $0 ${SW_HIDE}
!macroend

Function SetupHideLegacyChrome
  ; Keep the hidden routing buttons and full-window placeholder alive.
  !insertmacro SetupHideLegacy 1
  !insertmacro SetupHideLegacy 2
  !insertmacro SetupHideLegacy 3
  ; Outer MUI controls: branding, header background/text/logo, separators.
  !insertmacro SetupHideLegacy 1028
  !insertmacro SetupHideLegacy 1034
  !insertmacro SetupHideLegacy 1035
  !insertmacro SetupHideLegacy 1036
  !insertmacro SetupHideLegacy 1037
  !insertmacro SetupHideLegacy 1038
  !insertmacro SetupHideLegacy 1039
  !insertmacro SetupHideLegacy 1045
  !insertmacro SetupHideLegacy 1046
  !insertmacro SetupHideLegacy 1256
FunctionEnd

Function SetupFitCanvas
  Call SetupHideLegacyChrome
  System::Call 'user32::SetWindowPos(p $SetupDialog, p 0, i 0, i 0, i $SetupCanvasW, i $SetupCanvasH, i 0x10) i'
  SetCtlColors $SetupDialog "" FFFFFF
FunctionEnd

Function SetupCreateButtonFace
  ; Non-interactive static image: no SS_NOTIFY, so hit-testing passes
  ; through to the native button directly underneath it. Keeping the
  ; paint surface separate also avoids the classic 1px pushbutton frame.
  System::Call 'user32::CreateWindowExW(i 0x20, w "STATIC", w "", i 0x4400020E, i 0, i 0, i 0, i 0, p $SetupDialog, p 0, p 0, p 0) p.r0'
  Push $0
FunctionEnd

Function SetupRepaint
  StrCpy $SetupPaintState ""
  Call SetupButtonTick
  System::Call 'user32::RedrawWindow(p $SetupDialog,p 0,p 0,i 0x185) i'
FunctionEnd

Function SetupVisiblePaint
  ${NSD_KillTimer} SetupVisiblePaint
  Call SetupRepaint
FunctionEnd

Function SetupButtonTick
  StrCmp $SetupInstall "" tick_end
  System::Call '*(i 0,i 0) p.r0'
  StrCmp $0 0 tick_end
  System::Call 'user32::GetCursorPos(p r0) i'
  System::Call '*$0(l.r1)'
  System::Free $0
  System::Call 'user32::WindowFromPoint(l r1) p.r2'
  System::Call 'user32::GetFocus() p.r3'
  SendMessage $SetupInstall ${BM_GETSTATE} 0 0 $4
  IntOp $4 $4 & 4
  SendMessage $SetupClose ${BM_GETSTATE} 0 0 $5
  IntOp $5 $5 & 4

  ; Key the paint cache on the semantic state, not on raw mouse coordinates.
  StrCpy $6 "n"
  StrCpy $7 "n"
  StrCpy $8 "n"
  StrCmp $SetupInstall $2 0 +2
  StrCpy $6 "h"
  StrCmp $SetupClose $2 0 +2
  StrCpy $7 "h"
  StrCmp $4 4 0 +2
  StrCpy $6 "p"
  StrCmp $5 4 0 +2
  StrCpy $7 "p"
  StrCmp $SetupInstall $3 0 +2
  StrCpy $8 "i"
  StrCmp $SetupClose $3 0 +2
  StrCpy $8 "c"
  StrCpy $9 "$6$7$8"
  StrCmp $SetupPaintState $9 tick_end
  StrCpy $SetupPaintState $9
  Push $7
  Push $8

  StrCpy $SetupPaintButton $SetupInstall
  StrCpy $SetupPaintOverlay $SetupInstallFace
  StrCpy $SetupPaintPrior $SetupPaintMainBmp
  StrCpy $SetupPaintFill 0x002B1D17 ; #171D2B, logo tile
  StrCmp $6 "h" 0 +2
  StrCpy $SetupPaintFill 0x00473730 ; #303747, logo highlight
  StrCmp $6 "p" 0 +2
  StrCpy $SetupPaintFill 0x001A0F0B ; #0B0F1A, logo shadow
  StrCpy $SetupPaintInk 0x00FFFFFF
  StrCpy $SetupPaintFont $SetupButtonFont
  StrCpy $SetupPaintFocus 0
  StrCmp $8 "i" 0 +2
  StrCpy $SetupPaintFocus 1
  ${NSD_GetText} $SetupInstall $SetupPaintText
  Call SetupPaintButtonSurface
  Pop $SetupPaintMainBmp

  Pop $8
  Pop $7
  StrCpy $SetupPaintButton $SetupClose
  StrCpy $SetupPaintOverlay $SetupCloseFace
  StrCpy $SetupPaintPrior $SetupPaintCloseBmp
  StrCpy $SetupPaintFill 0x00FFFFFF
  StrCpy $SetupPaintInk 0x00665645
  ${If} $7 == "h"
    StrCpy $SetupPaintFill 0x00ECE8FA
    StrCpy $SetupPaintInk 0x00312CB0
  ${ElseIf} $7 == "p"
    StrCpy $SetupPaintFill 0x00D6D0F4
    StrCpy $SetupPaintInk 0x00312CB0
  ${EndIf}
  StrCpy $SetupPaintFont $SetupCloseFont
  StrCpy $SetupPaintText "×"
  StrCpy $SetupPaintFocus 0
  StrCmp $8 "c" 0 +2
  StrCpy $SetupPaintFocus 1
  Call SetupPaintButtonSurface
  Pop $SetupPaintCloseBmp
  tick_end:
FunctionEnd

; Render a simple high-contrast surface at the control's actual pixel size.
; Its HWND, text name, input and activation stay those of a real Win32 button.
; Returns the owned bitmap and disposes the previously installed bitmap.
Function SetupPaintButtonSurface
  System::Call '*(i 0,i 0,i 0,i 0) p.r0'
  System::Call 'user32::GetClientRect(p $SetupPaintOverlay, p r0) i'
  System::Call '*$0(i, i, i.r1, i.r2)'
  System::Call '*$0(i 0,i 0,i r1,i r2)'
  System::Call 'user32::GetDC(p $SetupPaintButton) p.r3'
  System::Call 'gdi32::CreateCompatibleDC(p r3) p.r4'
  System::Call 'gdi32::CreateCompatibleBitmap(p r3,i r1,i r2) p.r5'
  System::Call 'gdi32::SelectObject(p r4,p r5) p.r6'
  System::Call 'gdi32::GetStockObject(i 0) p.r7' ; WHITE_BRUSH
  System::Call 'user32::FillRect(p r4,p r0,p r7) i'
  StrCmp $SetupPaintFocus 1 0 surface_fill
    System::Call 'gdi32::CreateSolidBrush(i 0x00C1B900) p.r7'
    System::Call 'gdi32::SelectObject(p r4,p r7) p.r8'
    System::Call 'gdi32::GetStockObject(i 8) p.r9' ; NULL_PEN
    System::Call 'gdi32::SelectObject(p r4,p r9) p.r9'
    System::Call 'gdi32::RoundRect(p r4,i 0,i 0,i r1,i r2,i 14,i 14) i'
    System::Call 'gdi32::SelectObject(p r4,p r9) p'
    System::Call 'gdi32::SelectObject(p r4,p r8) p'
    System::Call 'gdi32::DeleteObject(p r7) i'
  surface_fill:
  System::Call 'gdi32::CreateSolidBrush(i $SetupPaintFill) p.r7'
  System::Call 'gdi32::SelectObject(p r4,p r7) p.r8'
  System::Call 'gdi32::GetStockObject(i 8) p.r9'
  System::Call 'gdi32::SelectObject(p r4,p r9) p.r9'
  IntOp $1 $1 - 2
  IntOp $2 $2 - 2
  System::Call 'gdi32::RoundRect(p r4,i 2,i 2,i r1,i r2,i 12,i 12) i'
  System::Call 'gdi32::SelectObject(p r4,p r9) p'
  System::Call 'gdi32::SelectObject(p r4,p r8) p'
  System::Call 'gdi32::DeleteObject(p r7) i'
  System::Call 'gdi32::SelectObject(p r4,p $SetupPaintFont) p.r7'
  System::Call 'gdi32::SetBkMode(p r4,i 1) i'
  System::Call 'gdi32::SetTextColor(p r4,i $SetupPaintInk) i'
  System::Call 'user32::DrawTextW(p r4,w "$SetupPaintText",i -1,p r0,i 0x825) i' ; center, single line, no prefix
  System::Call 'gdi32::SelectObject(p r4,p r7) p'
  System::Call 'gdi32::SelectObject(p r4,p r6) p'
  System::Call 'gdi32::DeleteDC(p r4) i'
  System::Call 'user32::ReleaseDC(p $SetupPaintButton,p r3) i'
  System::Free $0
  ; Use the same bitmap on the actual button. A native focus repaint or
  ; accessibility redraw can no longer show an unstyled face underneath.
  StrCmp $SetupPaintButton $SetupInstall 0 +2
  SendMessage $SetupInstall 0xF7 ${IMAGE_BITMAP} $5 ; BM_SETIMAGE
  SendMessage $SetupPaintOverlay ${STM_SETIMAGE} ${IMAGE_BITMAP} $5 $6
  ShowWindow $SetupPaintOverlay ${SW_SHOW}
  System::Call 'user32::RedrawWindow(p $SetupPaintOverlay,p 0,p 0,i 0x101) i'
  StrCmp $6 0 +3
  StrCmp $6 $SetupPaintPrior +2
  System::Call 'gdi32::DeleteObject(p r6) i'
  StrCmp $SetupPaintPrior "" +2
  System::Call 'gdi32::DeleteObject(p $SetupPaintPrior) i'
  Push $5
FunctionEnd

Function SetupFreeButtonImages
  StrCmp $SetupPaintMainBmp "" free_close
  SendMessage $SetupInstall 0xF7 ${IMAGE_BITMAP} 0 ; BM_SETIMAGE
  SendMessage $SetupInstallFace ${STM_SETIMAGE} ${IMAGE_BITMAP} 0 $0
  StrCmp $0 0 +3
  StrCmp $0 $SetupPaintMainBmp +2
  System::Call 'gdi32::DeleteObject(p r0) i'
  System::Call 'gdi32::DeleteObject(p $SetupPaintMainBmp) i'
  StrCpy $SetupPaintMainBmp ""
  free_close:
  StrCmp $SetupPaintCloseBmp "" free_done
  SendMessage $SetupCloseFace ${STM_SETIMAGE} ${IMAGE_BITMAP} 0 $0
  StrCmp $0 0 +3
  StrCmp $0 $SetupPaintCloseBmp +2
  System::Call 'gdi32::DeleteObject(p r0) i'
  System::Call 'gdi32::DeleteObject(p $SetupPaintCloseBmp) i'
  StrCpy $SetupPaintCloseBmp ""
  free_done:
  StrCpy $SetupPaintState ""
FunctionEnd
