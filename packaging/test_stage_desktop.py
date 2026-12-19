#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Dependency-free checks for the common staging code."""
import plistlib
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
STAGE = ROOT / "packaging/stage-desktop.py"

class DesktopStageTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)
        self.binary = self.dir / "NotepadCP"
        self.binary.write_bytes(b"#!/bin/sh\nprintf '%s\\n' \"$1\"\n")

    def stage(self, kind, name):
        out = self.dir / name
        subprocess.run([sys.executable, str(STAGE), kind, str(self.binary), str(out)], check=True)
        return out

    def test_macos(self):
        app = self.stage("macos", "NotepadCP.app") / "Contents"
        info = plistlib.loads((app / "Info.plist").read_bytes())
        self.assertEqual(info["CFBundleExecutable"], "NotepadCP")
        self.assertEqual(info["CFBundleIconFile"], "NotepadCP.icns")
        self.assertTrue((app / "Resources/NotepadCP.icns").read_bytes().startswith(b"icns"))
        self.assertEqual((app / "MacOS/NotepadCP").read_bytes(), self.binary.read_bytes())
        self.assertEqual((app / "Resources/LICENSE").read_bytes(), (ROOT / "LICENSE").read_bytes())

    def test_linux(self):
        root = self.stage("linux", "NotepadCP.AppDir")
        self.assertTrue((root / ".DirIcon").read_bytes().startswith(b"\x89PNG"))
        self.assertIn("Exec=NotepadCP %F", (root / "notepadcp.desktop").read_text())
        self.assertEqual((root / "usr/share/notepadcp/LICENSE").read_bytes(), (ROOT / "LICENSE").read_bytes())
        if sys.platform != "win32":
            result = subprocess.check_output([str(root / "AppRun"), "path with spaces"], text=True)
            self.assertEqual(result, "path with spaces\n")

    def test_refuses_existing_output(self):
        root = self.stage("linux", "NotepadCP.AppDir")
        result = subprocess.run([sys.executable, str(STAGE), "linux", str(self.binary), str(root)],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.assertNotEqual(result.returncode, 0)

if __name__ == "__main__":
    unittest.main()
