#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Stage the native platform tree; no credentials, network or publication."""
import argparse
import plistlib
from pathlib import Path
import shutil
import struct
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PNG = b"\x89PNG\r\n\x1a\n"

def version():
    return tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]

def icons():
    ico = (ROOT / "assets/NotepadCP.ico").read_bytes()
    zero, kind, count = struct.unpack_from("<HHH", ico)
    if zero != 0 or kind != 1:
        raise ValueError("Invalid NotepadCP icon")
    out = {}
    for i in range(count):
        w, h, _, _, _, _, size, offset = struct.unpack_from("<BBBBHHII", ico, 6 + i * 16)
        data = ico[offset:offset + size]
        if (w == h and len(data) == size and data.startswith(PNG)):
            out[w or 256] = data
    return out

LINUX_MIME_TYPES = (
    "text/plain;text/markdown;text/x-log;text/x-python;text/x-csrc;"
    "text/x-chdr;text/x-c++src;text/x-c++hdr;text/x-java;text/x-go;text/rust;"
    "text/javascript;text/html;text/css;text/csv;application/xml;application/json;"
    "application/yaml;application/toml;application/x-shellscript;"
)

LINUX_NATIVE_ICON_SIZES = (16, 24, 32, 48, 64, 128, 256)

def support(dst, normalize_modes=False):
    for name in ("LICENSE", "README.md", "README.zh-CN.md"):
        target = dst / name
        shutil.copy2(ROOT / name, target)
        if normalize_modes:
            target.chmod(0o644)
    for name in ("licenses", "plugins", "docs"):
        target = dst / name
        shutil.copytree(ROOT / name, target)
        if normalize_modes:
            for item in [target, *target.rglob("*")]:
                if item.is_symlink():
                    continue
                item.chmod(0o755 if item.is_dir() else 0o644)

def executable(src, dst):
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dst)
    dst.chmod(0o755)

def make_icns(imgs):
    parts = []
    for px, kind in ((16, b"icp4"), (32, b"icp5"), (64, b"icp6"), (128, b"ic07"), (256, b"ic08")):
        data = imgs[px]
        parts.append(struct.pack(">4sI", kind, len(data) + 8) + data)
    data = b"".join(parts)
    return struct.pack(">4sI", b"icns", len(data) + 8) + data

def stage(kind, binary, out):
    if binary.name != "NotepadCP" or not binary.is_file():
        raise ValueError("Expected a native NotepadCP executable")
    out.mkdir()
    imgs = icons()
    if kind == "macos":
        contents = out / "Contents"
        executable(binary, contents / "MacOS/NotepadCP")
        resources = contents / "Resources"
        resources.mkdir()
        support(resources)
        (resources / "NotepadCP.icns").write_bytes(make_icns(imgs))
        (contents / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleDevelopmentRegion": "en",
            "CFBundleDocumentTypes": [{
                "CFBundleTypeName": "Text and source files",
                "CFBundleTypeRole": "Editor",
                "LSHandlerRank": "Alternate",
                "LSItemContentTypes": [
                    "public.plain-text", "public.source-code", "public.json", "public.xml",
                    "public.yaml", "net.daringfireball.markdown",
                ],
            }],
            "CFBundleDisplayName": "NotepadCP",
            "CFBundleExecutable": "NotepadCP",
            "CFBundleIconFile": "NotepadCP.icns",
            "CFBundleIdentifier": "app.notepadcp.editor",
            "CFBundleInfoDictionaryVersion": "6.0",
            "CFBundleName": "NotepadCP",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version(),
            "CFBundleVersion": version(),
            "NSHighResolutionCapable": True,
            # Older macOS releases have no built-in declaration for Markdown. Import the
            # canonical type rather than claiming to own it or declaring every extension.
            "UTImportedTypeDeclarations": [{
                "UTTypeIdentifier": "net.daringfireball.markdown",
                "UTTypeDescription": "Markdown",
                "UTTypeConformsTo": ["public.plain-text"],
                "UTTypeTagSpecification": {"public.filename-extension": ["md", "markdown"]},
            }],
        }))
    elif kind == "linux":
        executable(binary, out / "usr/bin/NotepadCP")
        share = out / "usr/share/notepadcp"
        share.mkdir(parents=True)
        support(share)
        desktop = (
            "[Desktop Entry]\nType=Application\nName=NotepadCP\n"
            "Exec=NotepadCP -- %F\nIcon=notepadcp\nTerminal=false\n"
            "Categories=Utility;TextEditor;\nStartupWMClass=notepadcp\n"
            f"MimeType={LINUX_MIME_TYPES}\n"
        )
        (out / "notepadcp.desktop").write_text(desktop, encoding="utf-8")
        (out / "notepadcp.png").write_bytes(imgs[256])
        (out / ".DirIcon").write_bytes(imgs[256])
        for relative, source in (("usr/share/applications/notepadcp.desktop", "notepadcp.desktop"),
                                 ("usr/share/icons/hicolor/256x256/apps/notepadcp.png", "notepadcp.png")):
            target = out / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(out / source, target)
        executable(ROOT / "packaging/appimage-apprun.sh", out / "AppRun")
    elif kind == "linux-native":
        executable(binary, out / "bin/NotepadCP")
        (out / "bin/notepadcp").symlink_to("NotepadCP")
        share = out / "share/notepadcp"
        share.mkdir(parents=True)
        share.chmod(0o755)
        support(share, normalize_modes=True)
        desktop = (
            "[Desktop Entry]\n"
            "Type=Application\n"
            "Name=NotepadCP\n"
            "GenericName=Text Editor\n"
            "Comment=Native cross-platform text and code editor built with Rust and CPUI\n"
            "Exec=NotepadCP -- %F\n"
            "Icon=org.notepadcp.editor\n"
            "Terminal=false\n"
            "Categories=Utility;TextEditor;\n"
            "StartupWMClass=org.notepadcp.editor\n"
            f"MimeType={LINUX_MIME_TYPES}\n"
        )
        desktop_path = out / "share/applications/org.notepadcp.editor.desktop"
        desktop_path.parent.mkdir(parents=True, exist_ok=True)
        desktop_path.write_text(desktop, encoding="utf-8")
        desktop_path.chmod(0o644)
        for px in LINUX_NATIVE_ICON_SIZES:
            icon_path = out / f"share/icons/hicolor/{px}x{px}/apps/org.notepadcp.editor.png"
            icon_path.parent.mkdir(parents=True, exist_ok=True)
            icon_path.write_bytes(imgs[px])
            icon_path.chmod(0o644)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("kind", choices=("macos", "linux", "linux-native"))
    p.add_argument("binary", type=Path)
    p.add_argument("out", type=Path)
    args = p.parse_args()
    stage(args.kind, args.binary, args.out)
