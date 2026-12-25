# SPDX-License-Identifier: MIT
"""Completion page policy and layout; Windows GUI checks live in windows.ps1."""
import re
import unittest
from test_installer_shortcut import INSTALLER, UI, body

class CompletionRun(unittest.TestCase):
    def test_independent_default_checked_controls(self):
        page = body(UI, "SetupComplete")
        checks = re.findall(r'\$\{NSD_CreateCheckbox\} (\d+)% (\d+)% (\d+)% (\d+)% "\$\((\w+)\)"', page)
        self.assertEqual([c[-1] for c in checks], ["ShortcutName", "RunName"])
        for var in ("Shortcut", "Run"):
            self.assertIn(f"${{NSD_SetState}} $Setup{var} ${{BST_CHECKED}}", page)
        self.assertLessEqual(58, int(checks[0][1]))
        self.assertLessEqual(int(checks[0][1])+int(checks[0][3]), int(checks[1][1]))
        self.assertLessEqual(int(checks[1][1])+int(checks[1][3]), 78)
        self.assertIn('LangString RunName ${LANG_ENGLISH} "Run NotepadCP now"', INSTALLER)
        self.assertIn('LangString RunName ${LANG_SIMPCHINESE} "立即运行 NotepadCP"', INSTALLER)

    def test_completion_guard(self):
        leave = body(UI, "SetupCompleteLeave")
        sequence = [
            "StrCmp $SetupSucceeded 1 0 setup_complete_leave_done",
            "StrCmp $SetupCompleteClosed 1 setup_complete_leave_done",
            "IfSilent setup_complete_leave_done",
            "StrCmp $SetupCompleteApplied 1 setup_complete_leave_done",
            "StrCpy $SetupCompleteApplied 1",
            "Call CreateDesktopShortcut", "setup_complete_leave_run:",
            "Call LaunchInstalledEditor"]
        self.assertEqual(sorted(map(leave.index, sequence)), list(map(leave.index, sequence)))
        self.assertEqual((UI + INSTALLER).count("Call LaunchInstalledEditor"), 1)
        self.assertIn("StrCpy $SetupCompleteApplied 0", body(UI, "SetupComplete"))

    def test_safe_non_elevated_launch(self):
        launch = body(INSTALLER, "LaunchInstalledEditor")
        for phrase in ("ValidateTargetPath run_failed", "CheckOwnership", "InstallLocation",
                       "GetFileAttributesW", "IntOp $0 $0 & 0x410", "OpenProcessToken",
                       "GetTokenInformation(p r1, i 20", "StrCmp $3 0 0 run_failed",
                       'SetOutPath "$INSTDIR"', 'Exec \'"$INSTDIR\\NotepadCP.exe"\'',
                       "IfErrors run_failed run_done", "$(SetupRunFailed)", "ClearErrors"):
            self.assertIn(phrase, launch)
        self.assertNotIn("ExecShell", launch)
        self.assertNotIn("SetErrorLevel", launch)
        self.assertNotIn("Quit", launch)

if __name__ == "__main__":
    unittest.main()
