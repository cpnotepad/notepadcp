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
