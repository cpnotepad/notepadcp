# SPDX-License-Identifier: MIT
"""Portable guards for desktop shortcut timing and ownership.

The Windows hosted-runner smoke exercises the real UI and .lnk file;
these checks protect the NSIS callback wiring without requiring Windows.
"""
import re
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
INSTALLER = (HERE / "installer.nsi").read_text(encoding="utf-8")
UI = (HERE / "setup-ui.nsh").read_text(encoding="utf-8")


def body(text, name):
    match = re.search(r"^Function " + re.escape(name) + r"\n(.*?)^FunctionEnd$", text, re.MULTILINE | re.DOTALL)
    if not match:
        raise AssertionError(f"Missing function {name}")
    return match.group(1)


class CompletionShortcutTests(unittest.TestCase):
    def test_only_completed_page_can_request_desktop_link(self):
        self.assertIn("Page custom SetupComplete SetupCompleteLeave", INSTALLER)
        self.assertNotIn("SEC_DESKTOP", INSTALLER + UI)
        self.assertNotIn('CreateShortcut "$DESKTOP', INSTALLER + UI)
        self.assertEqual((INSTALLER + UI).count("Call CreateDesktopShortcut"), 1)
        leave = body(UI, "SetupCompleteLeave")
        checks = [
            "StrCmp $SetupSucceeded 1 0 setup_complete_leave_done",
            "StrCmp $SetupCompleteClosed 1 setup_complete_leave_done",
            "${NSD_GetState} $SetupShortcut $0",
            "StrCmp $0 ${BST_CHECKED} 0 setup_complete_leave_run",
            "Call CreateDesktopShortcut",
            "setup_complete_leave_run:",
            "${NSD_GetState} $SetupRun $0",
            "StrCmp $0 ${BST_CHECKED} 0 setup_complete_leave_done",
            "Call LaunchInstalledEditor",
            "setup_complete_leave_done:",
        ]
        positions = [leave.index(text) for text in checks]
        self.assertEqual(positions, sorted(positions))

    def test_default_and_cancel(self):
        self.assertNotIn("ShortcutName", body(UI, "SetupHome"))
        self.assertNotIn("Shortcut", body(UI, "SetupHomeLeave"))
        page = body(UI, "SetupComplete")
        self.assertIn('StrCpy $SetupCompleteClosed 0', page)
        self.assertRegex(page, r'(?m)^  \$\{NSD_CreateCheckbox\}.*"\$\(ShortcutName\)"$')
        self.assertIn("${NSD_SetState} $SetupShortcut ${BST_CHECKED}", page)
        self.assertIn('"$(SetupDoneLabel)"', page)
        close = body(UI, "SetupCloseClick")
        self.assertLess(close.index("StrCpy $SetupCompleteClosed 1"), close.index("PostMessageW"))
        self.assertNotIn("CreateDesktopShortcut", close)

    def test_current_user_and_no_overwrite(self):
        create = body(INSTALLER, "CreateDesktopShortcut")
        self.assertIn("StrCmp $SetupSucceeded 1 0 desktop_done", create)
        self.assertLess(create.index("SetShellVarContext current"), create.index('"$DESKTOP'))
        self.assertIn('IfFileExists "$DESKTOP\\NotepadCP.lnk" desktop_exists', create)
        self.assertIn('SetOutPath "$INSTDIR"', create)
        self.assertIn('CreateShortcut "$PLUGINSDIR\\notepadcp-desktop.lnk" "$INSTDIR\\NotepadCP.exe" "--" "$INSTDIR\\NotepadCP.exe" 0', create)
        self.assertIn('CopyFileW(w "$PLUGINSDIR\\notepadcp-desktop.lnk", w "$DESKTOP\\NotepadCP.lnk", i 1)', create)
        self.assertIn('desktop_created:\n    WriteRegDWORD HKCU "${UninstallKey}" "DesktopShortcut" 1', create)
        self.assertNotIn('Delete "$DESKTOP', create)
        # Preserve the existing ownership-aware uninstaller.
        self.assertIn('ReadRegDWORD $0 HKCU "${UninstallKey}" "DesktopShortcut"\n  StrCmp $0 1 0 skip_desktop\n  Delete "$DESKTOP\\NotepadCP.lnk"', INSTALLER)


if __name__ == "__main__":
    unittest.main()
