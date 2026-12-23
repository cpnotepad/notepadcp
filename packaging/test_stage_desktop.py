#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Dependency-free checks for the common staging code."""
import os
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
        self.binary.write_bytes(b"#!/bin/sh\nprintf '%s\\n' \"$@\"\n")

    def stage(self, kind, name):
        out = self.dir / name
        subprocess.run([sys.executable, str(STAGE), kind, str(self.binary), str(out)], check=True)
        return out

    def test_macos(self):
        app = self.stage("macos", "NotepadCP.app") / "Contents"
        info = plistlib.loads((app / "Info.plist").read_bytes())
        self.assertEqual(info["CFBundleExecutable"], "NotepadCP")
        self.assertEqual(info["CFBundleIconFile"], "NotepadCP.icns")
        (text_documents,) = info["CFBundleDocumentTypes"]
        self.assertEqual(text_documents["CFBundleTypeRole"], "Editor")
        self.assertEqual(text_documents["LSHandlerRank"], "Alternate")
        content_types = set(text_documents["LSItemContentTypes"])
        self.assertTrue({"public.plain-text", "public.source-code", "net.daringfireball.markdown"}
                        <= content_types)
        self.assertTrue(content_types.isdisjoint({"public.item", "public.data", "public.content"}))
        (markdown,) = info["UTImportedTypeDeclarations"]
        self.assertEqual(markdown["UTTypeIdentifier"], "net.daringfireball.markdown")
        self.assertIn("public.plain-text", markdown["UTTypeConformsTo"])
        self.assertEqual(markdown["UTTypeTagSpecification"]["public.filename-extension"],
                         ["md", "markdown"])
        self.assertTrue((app / "Resources/NotepadCP.icns").read_bytes().startswith(b"icns"))
        self.assertEqual((app / "MacOS/NotepadCP").read_bytes(), self.binary.read_bytes())
        self.assertEqual((app / "Resources/LICENSE").read_bytes(), (ROOT / "LICENSE").read_bytes())

    def test_linux(self):
        root = self.stage("linux", "NotepadCP.AppDir")
        self.assertTrue((root / ".DirIcon").read_bytes().startswith(b"\x89PNG"))
        desktop = (root / "notepadcp.desktop").read_text()
        self.assertIn("Exec=NotepadCP -- %F", desktop)
        self.assertIn("MimeType=text/plain;text/markdown;text/x-log;", desktop)
        self.assertEqual((root / "usr/share/applications/notepadcp.desktop").read_text(), desktop)
        self.assertEqual((root / "usr/share/notepadcp/LICENSE").read_bytes(), (ROOT / "LICENSE").read_bytes())
        if sys.platform != "win32":
            result = subprocess.check_output(
                [str(root / "AppRun"), "--", "中文 工作稿.md", "path with spaces.txt"], text=True)
            self.assertEqual(result, "--\n中文 工作稿.md\npath with spaces.txt\n")

    @unittest.skipIf(sys.platform == "win32", "POSIX AppImage runtime")
    def test_linux_install_and_remove_desktop_entry_without_setting_defaults(self):
        root = self.stage("linux", "NotepadCP.AppDir")
        appimage = self.dir / "目录 100% with $dollar.AppImage"
        appimage.touch(mode=0o755)
        data = self.dir / "xdg"
        config = self.dir / "config"
        config.mkdir()
        defaults = config / "mimeapps.list"
        defaults.write_text("[Default Applications]\ntext/plain=original.desktop;\n")
        env = dict(os.environ, APPIMAGE=str(appimage), APPDIR=str(root),
                   XDG_DATA_HOME=str(data), XDG_CONFIG_HOME=str(config))
        desktop = data / "applications/org.notepadcp.editor.desktop"
        icon = data / "icons/hicolor/256x256/apps/org.notepadcp.editor.png"
        app_run = str(root / "AppRun")
        subprocess.run([app_run], env=env, stdout=subprocess.DEVNULL, check=True)
        self.assertFalse(desktop.exists())  # Normal AppImage startup never registers itself.
        subprocess.run([app_run, "--install-desktop-entry"], env=env, capture_output=True, check=True)
        contents = desktop.read_text()
        expected = str(appimage).replace("%", "%%").replace("$", r"\\$")
        self.assertIn("Exec=/bin/sh -c ", contents)
        self.assertIn(f' "{expected}" -- %F\n', contents)
        self.assertIn("MimeType=text/plain;text/markdown;text/x-log;", contents)
        self.assertIn("Icon=org.notepadcp.editor", contents)
        self.assertTrue(icon.is_file())
        subprocess.run([app_run, "--remove-desktop-entry"], env=env, check=True)
        self.assertFalse(desktop.exists())
        self.assertFalse(icon.exists())
        self.assertEqual(defaults.read_text(), "[Default Applications]\ntext/plain=original.desktop;\n")
        desktop.write_text("not my launcher\n")
        result = subprocess.run([app_run, "--install-desktop-entry"], env=env, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(desktop.read_text(), "not my launcher\n")

    def test_linux_native(self):
        root = self.stage("linux-native", "NotepadCP-native")
        binary = root / "bin/NotepadCP"
        self.assertEqual(binary.read_bytes(), self.binary.read_bytes())
        if sys.platform != "win32":
            self.assertEqual(binary.stat().st_mode & 0o777, 0o755)
            symlink = root / "bin/notepadcp"
            self.assertTrue(symlink.is_symlink())
            self.assertEqual(os.readlink(symlink), "NotepadCP")
            result = subprocess.check_output([str(symlink), "--", "sample.txt"], text=True)
            self.assertEqual(result, "--\nsample.txt\n")
        desktop = (root / "share/applications/org.notepadcp.editor.desktop").read_text(encoding="utf-8")
        self.assertIn("Exec=NotepadCP -- %F\n", desktop)
        self.assertIn("Icon=org.notepadcp.editor\n", desktop)
        self.assertIn("StartupWMClass=org.notepadcp.editor\n", desktop)
        self.assertIn("MimeType=text/plain;text/markdown;text/x-log;", desktop)
        for px in (16, 24, 32, 48, 64, 128, 256):
            icon = root / f"share/icons/hicolor/{px}x{px}/apps/org.notepadcp.editor.png"
            self.assertTrue(icon.read_bytes().startswith(b"\x89PNG"), f"Missing {px}px icon")
        self.assertEqual((root / "share/notepadcp/LICENSE").read_bytes(), (ROOT / "LICENSE").read_bytes())
        self.assertEqual(
            (root / "share/notepadcp/licenses/THIRD-PARTY-NOTICES.txt").read_bytes(),
            (ROOT / "licenses/THIRD-PARTY-NOTICES.txt").read_bytes(),
        )
        if sys.platform != "win32":
            self.assertEqual((root / "share/notepadcp/LICENSE").stat().st_mode & 0o777, 0o644)
        self.assertFalse((root / "AppRun").exists())

    def test_refuses_existing_output(self):
        root = self.stage("linux", "NotepadCP.AppDir")
        result = subprocess.run([sys.executable, str(STAGE), "linux", str(self.binary), str(root)],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.assertNotEqual(result.returncode, 0)

if __name__ == "__main__":
    unittest.main()
