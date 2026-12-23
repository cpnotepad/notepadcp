#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Dependency-free checks for AUR PKGBUILD and .SRCINFO rendering."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

AUR_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(AUR_DIR))

import render  # noqa: E402

SAMPLE_SOURCE_SHA = "1" * 64
SAMPLE_BIN_SHA = "2" * 64


def parse_srcinfo(text: str) -> dict[str, list[str]]:
    fields: dict[str, list[str]] = {}
    for line in text.splitlines():
        if not line:
            continue
        stripped = line.lstrip("\t")
        key, sep, value = stripped.partition(" = ")
        if not sep:
            raise AssertionError(f"Malformed .SRCINFO line: {line!r}")
        fields.setdefault(key, []).append(value)
    return fields


def eval_pkgbuild_metadata(pkgbuild_path: Path) -> dict[str, list[str]]:
    script = r"""
set -euo pipefail
source "$1"
python3 - <<'PY' \
  "${pkgname}" "${pkgver}" "${pkgrel}" "${pkgdesc}" "${url}" \
  --arch "${arch[@]}" \
  --license "${license[@]}" \
  --makedepends "${makedepends[@]:-}" \
  --depends "${depends[@]:-}" \
  --optdepends "${optdepends[@]:-}" \
  --provides "${provides[@]:-}" \
  --conflicts "${conflicts[@]:-}" \
  --options "${options[@]:-}" \
  --source "${source[@]:-}" \
  --sha256sums "${sha256sums[@]:-}" \
  --source_x86_64 "${source_x86_64[@]:-}" \
  --sha256sums_x86_64 "${sha256sums_x86_64[@]:-}"
import json, sys
args = sys.argv[1:]
out = {
    "pkgname": [args[0]],
    "pkgver": [args[1]],
    "pkgrel": [args[2]],
    "pkgdesc": [args[3]],
    "url": [args[4]],
}
current = None
for token in args[5:]:
    if token.startswith("--"):
        current = token[2:]
        out[current] = []
    elif token != "":
        out[current].append(token)
print(json.dumps(out))
PY
"""
    raw = subprocess.check_output(["bash", "-c", script, "bash", str(pkgbuild_path)], text=True)
    return json.loads(raw)


class AurRenderTests(unittest.TestCase):
    def test_render_both_packages_and_match_bash_metadata(self):
        with tempfile.TemporaryDirectory(prefix="notepadcp-aur-test-") as tmp:
            out = Path(tmp)
            subprocess.run(
                [
                    sys.executable,
                    str(AUR_DIR / "render.py"),
                    "--package",
                    "all",
                    "--version",
                    "0.3.6",
                    "--pkgrel",
                    "2",
                    "--source-sha256",
                    SAMPLE_SOURCE_SHA,
                    "--bin-sha256",
                    SAMPLE_BIN_SHA,
                    "--output",
                    str(out),
                ],
                check=True,
                capture_output=True,
                text=True,
            )

            for pkg in ("notepadcp", "notepadcp-bin"):
                pkgbuild = out / pkg / "PKGBUILD"
                srcinfo = out / pkg / ".SRCINFO"
                self.assertTrue(pkgbuild.is_file())
                self.assertTrue(srcinfo.is_file())

                subprocess.run(["bash", "-n", str(pkgbuild)], check=True)
                srcinfo_text = srcinfo.read_text(encoding="utf-8")
                parsed_srcinfo = parse_srcinfo(srcinfo_text)
                self.assertEqual(parsed_srcinfo["pkgbase"], [pkg])
                self.assertEqual(parsed_srcinfo["pkgname"], [pkg])
                self.assertLessEqual(len(parsed_srcinfo["pkgdesc"][0]), 80)

                if sys.platform != "win32":
                    bash_meta = eval_pkgbuild_metadata(pkgbuild)
                    for key, values in bash_meta.items():
                        if values:
                            self.assertEqual(
                                parsed_srcinfo.get(key),
                                values,
                                f"Mismatch between PKGBUILD and .SRCINFO for {pkg}:{key}",
                            )
                        else:
                            self.assertNotIn(key, parsed_srcinfo, f"Unexpected empty field {pkg}:{key}")

            bin_srcinfo = (out / "notepadcp-bin" / ".SRCINFO").read_text(encoding="utf-8")
            self.assertIn(
                "source_x86_64 = https://github.com/cpnotepad/notepadcp/releases/download/v0.3.6/"
                "NotepadCP-0.3.6-linux-x86_64.tar.gz",
                bin_srcinfo,
            )
            self.assertNotIn("AppImage", bin_srcinfo)
            self.assertIn("\tprovides = notepadcp\n", bin_srcinfo)
            self.assertIn("\tconflicts = notepadcp\n", bin_srcinfo)
            self.assertIn("\toptions = !strip\n\toptions = !debug\n", bin_srcinfo)

            src_srcinfo = (out / "notepadcp" / ".SRCINFO").read_text(encoding="utf-8")
            self.assertIn(
                "source = notepadcp-0.3.6.tar.gz::https://github.com/cpnotepad/notepadcp/archive/refs/tags/v0.3.6.tar.gz",
                src_srcinfo,
            )
            self.assertIn("\tmakedepends = cargo\n\tmakedepends = python\n", src_srcinfo)
            self.assertIn("\toptions = !lto\n", src_srcinfo)

    def test_validation_rejects_bad_inputs(self):
        for bad_version in ("v0.3.6", "0.3", "0.3.6-rc1", "01.2.3"):
            with self.assertRaises(ValueError):
                render.render_pkgbuild("notepadcp", bad_version, "1", SAMPLE_SOURCE_SHA)

        for bad_pkgrel in ("0", "-1", "1.5", "abc"):
            with self.assertRaises(ValueError):
                render.render_pkgbuild("notepadcp", "0.3.6", bad_pkgrel, SAMPLE_SOURCE_SHA)

        for bad_sha in ("1" * 63, "G" * 64, "A" * 64):
            with self.assertRaises(ValueError):
                render.render_pkgbuild("notepadcp-bin", "0.3.6", "1", bad_sha)

        with self.assertRaises(ValueError):
            render.render_pkgbuild("notepadcp", "0.3.6", "1", SAMPLE_SOURCE_SHA, maintainer_name="Bad\nName")

        with self.assertRaises(ValueError):
            render.render_pkgbuild("notepadcp", "0.3.6", "1", SAMPLE_SOURCE_SHA, maintainer_email="not-an-email")


if __name__ == "__main__":
    unittest.main()
