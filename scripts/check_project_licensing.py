#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check first-party MIT metadata and the notices shipped with Windows builds.

No network, dependency downloads, builds, distribution, or archive extraction.
This checks the specified project, not the legal suitability of future inputs.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
PROJECT_CRATES = {
    "notepadcp", "notepadcp-core", "notepadcp-platform",
    "notepadcp-plugins", "notepadcp-plugin-sdk", "notepadcp-updater",
}
SOURCE_HEADERS = (
    "src/main.rs", "crates/core/src/lib.rs", "crates/platform/src/lib.rs",
    "crates/plugins/src/lib.rs", "crates/updater/src/lib.rs",
)
PACKAGE_FILES = (
    "LICENSE", "README.md", "README.zh-CN.md", "docs/licensing.md",
    "licenses/Apache-2.0.txt", "licenses/CPUI-NOTICE",
    "licenses/THIRD-PARTY-NOTICES.txt",
)
NOTICE_BODIES = re.compile(
    r"(?ms)^BEGIN TEXT ([a-f0-9]{64})\n(.+?)\nEND TEXT \1$"
)

def require(condition, error):
    if not condition:
        raise ValueError(error)

def text(root, name):
    return (root / name).read_text(encoding="utf-8")

def verify_notices(root):
    notice = text(root, "licenses/THIRD-PARTY-NOTICES.txt")
    first, separator, _ = notice.partition("\nBEGIN TEXT ")
    require(separator and "NotepadCP's own code and assets use the MIT License" in first,
            "third-party notice must describe the current first-party license")
    require("Third-party components retain their respective licenses" in first,
            "first-party MIT must not imply that third-party terms have been changed")
    bodies = NOTICE_BODIES.findall(notice)
    require(len(bodies) == notice.count("\nBEGIN TEXT "), "broken license text delimiters")
    by_hash = dict(bodies)
    require(len(by_hash) == len(bodies), "duplicate license text key")
    for advertised, body in by_hash.items():
        require(hashlib.sha256(body.encode("utf-8")).hexdigest() == advertised,
                f"changed third-party text: {advertised}")
    microsoft = text(root, "scripts/palette-notices/VSCODE-LICENSE-MIT.txt").strip()
    key = hashlib.sha256(microsoft.encode("utf-8")).hexdigest()
    require("Visual Studio Code 1.151.0" in first and key in first and by_hash.get(key) == microsoft,
            "Microsoft's VS Code palette notice must be retained exactly")
    cpui = text(root, "licenses/CPUI-NOTICE")
    require(all(word in cpui for word in ("CPUI", "Winc", "Apache License")), "missing CPUI/Winc notice")
    require("Apache License" in text(root, "licenses/Apache-2.0.txt"), "missing Apache-2.0 text")

def verify_source(root):
    license_text = text(root, "LICENSE")
    require(license_text.startswith("MIT License\n") and "Copyright (c) 2026 NotepadCP contributors" in license_text
            and "The above copyright notice and this permission notice" in license_text,
            "root LICENSE must be the project MIT text")
    require(license_text == text(root, "crates/plugin-sdk/LICENSE"),
            "the original SDK MIT text must remain present and match the project grant")
    raw = subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--offline", "--no-deps"],
        cwd=root,
    )
    workspace = json.loads(raw)
    own = {p["name"]: p["license"] for p in workspace["packages"]
           if p["id"] in workspace["workspace_members"]}
    require(set(own) == PROJECT_CRATES, "review first-party crate list after workspace changes")
    require(all(value == "MIT" for value in own.values()), f"non-MIT first-party metadata: {own}")
    for file in SOURCE_HEADERS:
        require(text(root, file).startswith("// SPDX-License-Identifier: MIT\n"),
                f"missing first-party SPDX notice: {file}")
    for file, badge in (("README.md", "[MIT](LICENSE)"), ("README.zh-CN.md", "[MIT 许可](LICENSE)")):
        require(badge in text(root, file), f"stale readme license: {file}")
    require('ui.text(tr("MIT 许可", "MIT License"));' in text(root, "src/dialogs.rs"),
            "stale About license")
    installer = text(root, "packaging/installer.nsi")
    # The single-page installer intentionally has no legacy MUI license
    # page. Check the staged bytes and the transaction's promotion path;
    # Windows installer smoke also compares the actual installed files.
    for path in ("LICENSE", "licenses/Apache-2.0.txt", "licenses/CPUI-NOTICE",
                 "licenses/THIRD-PARTY-NOTICES.txt", "docs/licensing.md"):
        relative = "${NCP_SOURCE_SEP}".join(path.split("/"))
        stage = 'File "${PAYLOAD}${NCP_SOURCE_SEP}' + relative + '"'
        parent, _, filename = path.rpartition("/")
        directory = parent + chr(92) if parent else ""
        names = f'"{directory}" "{filename}" "{filename}"'
        require(stage in installer and re.search(r"(?m)^\s*!insertmacro PromoteItem \d+ " + re.escape(names) + r"\s*$", installer),
                f"NSIS transaction no longer installs {path}")
    history = " ".join(text(root, "docs/licensing.md").split())
    require("does not revoke" in history and "GPL-3.0-only" in history and "CC0" in history,
            "historical GPL/CC0 grant preservation is not documented")
    verify_notices(root)

def verify_portable(root, path):
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        for name in PACKAGE_FILES:
            require(names.count(name) == 1, f"missing or duplicate Windows portable entry: {name}")
            expected = (root / name).read_bytes()
            entry = archive.getinfo(name)
            require(not entry.is_dir() and entry.file_size == len(expected),
                    f"unexpected Windows portable notice size: {name}")
            require(archive.read(entry) == expected, f"stale Windows portable license entry: {name}")

def fixture_test(root):
    with tempfile.TemporaryDirectory(prefix="notepadcp-license-fixture-") as d:
        output = Path(d) / "portable.zip"
        for replaced in (None, "LICENSE", "licenses/THIRD-PARTY-NOTICES.txt"):
            with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED) as archive:
                for name in PACKAGE_FILES:
                    if name == replaced:
                        archive.writestr(name, "deliberately inconsistent test data")
                    else:
                        archive.write(root / name, name)
            try:
                verify_portable(root, output)
            except ValueError:
                require(replaced is not None, "positive portable fixture rejected")
            else:
                require(replaced is None, f"negative portable fixture passed: {replaced}")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--portable", type=Path, help="also verify the Windows portable ZIP's license files")
    parser.add_argument("--self-test", action="store_true", help="exercise valid and invalid synthetic ZIPs")
    args = parser.parse_args()
    verify_source(ROOT)
    if args.portable:
        verify_portable(ROOT, args.portable)
    if args.self_test:
        fixture_test(ROOT)
    print("First-party MIT and preserved third-party notices verified.")
