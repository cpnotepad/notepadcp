# SPDX-License-Identifier: MIT
"""Host-side layout and policy checks. Native behavior is covered in windows.ps1."""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).parent
UI = (ROOT / "setup-ui.nsh").read_text()
NSI = (ROOT / "installer.nsi").read_text()
GUARD = (ROOT / "setup-directory.nsh").read_text()


class InstallerDirectory(unittest.TestCase):
    def test_layout(self):
        controls = {control: tuple(map(int, re.findall(r"\d+", dims)))
                    for control, dims in re.findall(r"\$\{NSD_Create(Label|Text|Button)\} (\d+% \d+% \d+% \d+%) ", UI.split("Function SetupHome\n")[1].split("FunctionEnd")[0])
                    if control in {"Text", "Button"}}
        x,y,w,h = controls["Text"]; bx,by,bw,bh = controls["Button"]
        self.assertLess(x+w,bx); self.assertLessEqual(bx+bw,92)
        self.assertEqual(2*y+h,2*by+bh)
        self.assertLessEqual(by+bh,67)
        for win in ("$SetupBrowseButton", "$SetupPathHintHwnd", "$SetupPath"):
            for state in ("SW_SHOW","SW_HIDE"):
                self.assertIn(f"ShowWindow {win} ${{{state}}}",UI)

    def test_target_checks_preserve_existing_names_and_do_not_require_fresh_leaf(self):
        path_guard = (ROOT / "setup-path-guard.nsh").read_text()
        self.assertIn("kernel32::GetFullPathNameW", path_guard)
        self.assertNotIn('GetFullPathName $R0 "$INSTDIR"', path_guard)
        for required in ("ntdll::RtlIsDosDeviceName_U", 'SafeDirectory "$R0"',
                         '${If} $0 != -1', 'GetFullPathName $R4 "$R0"', 'GetParent} "$R0" $R0'):
            self.assertIn(required, path_guard)
        self.assertLess(path_guard.index('SafeDirectory "$R0"'), path_guard.index('GetFullPathName $R4 "$R0"'))
        self.assertIn("setup-path-guard.nsh", NSI)
        self.assertIn("setup-path-guard.nsh", (ROOT / "test-target-guard.nsi").read_text())

    def test_entrypoints(self):
        pick = UI.split("Function SetupBrowseClick\n")[1].split("FunctionEnd")[0]
        self.assertLess(pick.index("nsDialogs::SelectFolderDialog"),pick.index("StrCmp $R6 error browse_end"))
        self.assertLess(pick.index("StrCmp $R6 error browse_end"),pick.index("${NSD_SetText} $SetupPath"))
        self.assertIn("Call CheckInstallTarget",pick)
        self.assertIn('ReadRegStr $LockedTarget HKCU "${UninstallKey}" "InstallLocation"',NSI)
        self.assertIn("!insertmacro CheckOwnership",GUARD)
        self.assertIn("PathIsDirectoryEmptyW",GUARD)
        self.assertGreaterEqual(NSI.count("!insertmacro VerifyUninstallLocation"),2)
        self.assertIn("Call CheckInstallTarget",NSI.split('Section "$(CoreName)"')[1].split("SectionEnd")[0])

if __name__ == "__main__":
    unittest.main()
