#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check the immutable macOS ZIP layout used by both the release and Homebrew."""
import io
import plistlib
import re
import stat
import struct
import zipfile
from pathlib import PurePosixPath

MAX_ASSET_BYTES = 256 * 1024 * 1024
CPU = {"arm64": 0x0100000C, "x86_64": 0x01000007}
APP = "NotepadCP.app/"
PLIST = APP + "Contents/Info.plist"
EXEC = APP + "Contents/MacOS/NotepadCP"


def verify_macos_zip(data: bytes, version: str, arch: str) -> None:
    if not 0 < len(data) <= MAX_ASSET_BYTES:
        raise ValueError("Invalid macOS ZIP size")
    if arch not in CPU or not re.fullmatch(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", version):
        raise ValueError("Invalid architecture or version")
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        entries = archive.infolist()
        if len(entries) > 10000 or sum(i.file_size for i in entries) > 2 * MAX_ASSET_BYTES:
            raise ValueError("Unexpected expanded ZIP size")
        names = set()
        for entry in entries:
            name = entry.filename
            parts = PurePosixPath(name).parts
            if (
                name in names
                or not parts
                or parts[0] not in ("NotepadCP.app", "__MACOSX")
                or name.startswith("/")
                or "\\" in name
                or ".." in parts
                or stat.S_ISLNK(entry.external_attr >> 16)
            ):
                raise ValueError("Unexpected ZIP path or symlink")
            names.add(name)
        if archive.testzip() is not None or not {PLIST, EXEC}.issubset(names):
            raise ValueError("Corrupt ZIP or missing NotepadCP.app")
        if archive.getinfo(PLIST).file_size > 1024 * 1024:
            raise ValueError("Info.plist too large")
        plist = plistlib.loads(archive.read(PLIST))
        expected = {
            "CFBundleIdentifier": "app.notepadcp.editor",
            "CFBundleExecutable": "NotepadCP",
            "CFBundleVersion": version,
            "CFBundleShortVersionString": version,
        }
        if any(plist.get(field) != value for field, value in expected.items()):
            raise ValueError("Unexpected app identifier, executable or version")
        with archive.open(EXEC) as binary:
            header = binary.read(32)
        if len(header) != 32 or header[:4] != b"\xcf\xfa\xed\xfe":
            raise ValueError("Not a thin little-endian Mach-O 64-bit executable")
        cpu, _, filetype = struct.unpack_from("<III", header, 4)
        if cpu != CPU[arch] or filetype != 2:
            raise ValueError(f"Wrong Mach-O architecture or filetype for {arch}")
