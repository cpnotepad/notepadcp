#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Verify release notes and exact multi-platform CI artifacts before GitHub Release publication."""
import argparse
import hashlib
import io
from pathlib import Path
import re
import shutil
import tarfile
import tempfile
import tomllib
import zipfile

STABLE_TAG = re.compile(r"^v((0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*))$")
SHA_LINE = re.compile(r"^([a-f0-9]{64})  ([A-Za-z0-9._-]+)$")
PLACEHOLDER = re.compile(r"\b(?:TODO|TBD)\b|待核对|·\s*(?:Draft|草稿)", re.IGNORECASE)
MAX_ASSET_BYTES = 256 * 1024 * 1024


def sha256_file(path: Path) -> str:
    if not path.is_file() or path.is_symlink():
        raise ValueError(f"Expected regular non-symlink file: {path}")
    size = path.stat().st_size
    if not 0 < size <= MAX_ASSET_BYTES:
        raise ValueError(f"Unexpected file size ({size} bytes): {path}")
    with path.open("rb") as src:
        return hashlib.file_digest(src, "sha256").hexdigest()


def parse_checksums(path: Path, expected_names: set[str]) -> dict[str, str]:
    if not path.is_file() or path.is_symlink() or path.stat().st_size > 8192:
        raise ValueError(f"Invalid checksum file: {path}")
    rows: dict[str, str] = {}
    for line in path.read_text(encoding="ascii").splitlines():
        if not line:
            continue
        match = SHA_LINE.fullmatch(line)
        if not match or match[2] in rows:
            raise ValueError(f"Malformed or duplicate checksum line in {path}: {line!r}")
        rows[match[2]] = match[1]
    if set(rows) != expected_names:
        raise ValueError(
            f"Checksum file {path} names mismatch: got {sorted(rows)}, expected {sorted(expected_names)}"
        )
    for name, expected_hash in rows.items():
        actual = sha256_file(path.parent / name)
        if actual != expected_hash:
            raise ValueError(f"Checksum mismatch for {name}: expected {expected_hash}, got {actual}")
    return rows


def check_header(path: Path, magic: bytes) -> None:
    with path.open("rb") as src:
        actual = src.read(len(magic))
    if actual != magic:
        raise ValueError(f"Unexpected binary header for {path.name}: {actual!r} != {magic!r}")


def check_zip_entries(path: Path, required_entries: set[str], exe_entry: str | None = None) -> None:
    check_header(path, b"PK")
    with zipfile.ZipFile(path) as archive:
        bad = archive.testzip()
        if bad is not None:
            raise ValueError(f"Corrupt ZIP entry {bad} in {path.name}")
        names = set(archive.namelist())
        missing = required_entries - names
        if missing:
            raise ValueError(f"Missing required ZIP entries in {path.name}: {sorted(missing)}")
        if exe_entry is not None:
            header = archive.read(exe_entry)[:4]
            if exe_entry.endswith(".exe") and not header.startswith(b"MZ"):
                raise ValueError(f"Unexpected PE header in {path.name}:{exe_entry}")


def check_tar_gz_entries(
    path: Path,
    required_entries: set[str],
    elf_entry: str,
    symlink_entries: dict[str, str],
) -> None:
    check_header(path, b"\x1f\x8b")
    with tarfile.open(path, "r:gz") as archive:
        members = {member.name.lstrip("./"): member for member in archive.getmembers()}
        missing = required_entries - set(members)
        if missing:
            raise ValueError(f"Missing required tar.gz entries in {path.name}: {sorted(missing)}")
        elf_member = members.get(elf_entry)
        if elf_member is None or not elf_member.isfile():
            raise ValueError(f"Missing regular executable {elf_entry} in {path.name}")
        extracted = archive.extractfile(elf_member)
        if extracted is None or extracted.read(4) != b"\x7fELF":
            raise ValueError(f"Unexpected ELF header in {path.name}:{elf_entry}")
        for link_name, target in symlink_entries.items():
            link_member = members.get(link_name)
            if link_member is None or not link_member.issym() or link_member.linkname != target:
                raise ValueError(f"Expected symlink {link_name} -> {target} in {path.name}")


def check_release_notes(repo_root: Path, tag: str) -> Path:
    notes = repo_root / "docs" / "releases" / f"{tag}.md"
    if not notes.is_file() or notes.is_symlink():
        raise ValueError(f"Missing release notes file: {notes}")
    content = notes.read_text(encoding="utf-8")
    if len(content.strip()) < 80:
        raise ValueError(f"Release notes file is empty or too short: {notes}")
    if PLACEHOLDER.search(content):
        raise ValueError(f"Release notes file still contains draft/placeholder text: {notes}")
    version = tag.removeprefix("v")
    if version not in content:
        raise ValueError(f"Release notes file {notes} does not reference version {version}")
    return notes


def verify_and_stage(repo_root: Path, tag: str, commit: str, artifacts_dir: Path, output_dir: Path) -> list[str]:
    match = STABLE_TAG.fullmatch(tag)
    if not match:
        raise ValueError(f"Expected stable release tag vX.Y.Z, got {tag!r}")
    version = match.group(1)
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError(f"Expected 40-char lowercase commit SHA, got {commit!r}")
    cargo_version = tomllib.loads((repo_root / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    if cargo_version != version:
        raise ValueError(f"Tag {tag} does not match Cargo.toml version {cargo_version}")
    check_release_notes(repo_root, tag)

    win_setup = f"NotepadCP-{version}-windows-x64-setup.exe"
    win_zip = f"NotepadCP-{version}-windows-x64.zip"
    winpe_exe = f"NotepadCP-{version}-winpe-x64.exe"
    linux_appimage = f"NotepadCP-{version}-linux-x86_64.AppImage"
    linux_stem = f"NotepadCP-{version}-linux-x86_64"
    linux_tarball = f"{linux_stem}.tar.gz"
    macos_x64 = f"NotepadCP-{version}-macos-x86_64.zip"
    macos_arm64 = f"NotepadCP-{version}-macos-arm64.zip"

    win_dir = artifacts_dir / "windows-x64"
    win_hashes = parse_checksums(win_dir / "SHA256SUMS", {win_setup, win_zip, "NotepadCP-source.zip"})
    check_header(win_dir / win_setup, b"MZ")
    check_zip_entries(
        win_dir / win_zip,
        {"NotepadCP.exe", "LICENSE", "licenses/THIRD-PARTY-NOTICES.txt"},
        exe_entry="NotepadCP.exe",
    )
    with zipfile.ZipFile(win_dir / "NotepadCP-source.zip") as src_zip:
        if src_zip.testzip() is not None:
            raise ValueError("Corrupt NotepadCP-source.zip")
        if src_zip.comment.decode("ascii", errors="replace") != commit:
            raise ValueError("NotepadCP-source.zip commit does not match exact workflow SHA")

    winpe_dir = artifacts_dir / "winpe-x64"
    winpe_hashes = parse_checksums(winpe_dir / "SHA256SUMS", {winpe_exe})
    check_header(winpe_dir / winpe_exe, b"MZ")

    linux_dir = artifacts_dir / "linux-x86_64"
    linux_hashes = parse_checksums(linux_dir / "SHA256SUMS", {linux_appimage, linux_tarball})
    check_header(linux_dir / linux_appimage, b"\x7fELF")
    check_tar_gz_entries(
        linux_dir / linux_tarball,
        {
            f"{linux_stem}/bin/NotepadCP",
            f"{linux_stem}/bin/notepadcp",
            f"{linux_stem}/share/applications/org.notepadcp.editor.desktop",
            f"{linux_stem}/share/icons/hicolor/256x256/apps/org.notepadcp.editor.png",
            f"{linux_stem}/share/notepadcp/LICENSE",
            f"{linux_stem}/share/notepadcp/licenses/THIRD-PARTY-NOTICES.txt",
        },
        elf_entry=f"{linux_stem}/bin/NotepadCP",
        symlink_entries={f"{linux_stem}/bin/notepadcp": "NotepadCP"},
    )

    macos_x64_dir = artifacts_dir / "macos-x86_64"
    macos_x64_hashes = parse_checksums(macos_x64_dir / "SHA256SUMS", {macos_x64})
    check_zip_entries(
        macos_x64_dir / macos_x64,
        {"NotepadCP.app/Contents/MacOS/NotepadCP", "NotepadCP.app/Contents/Info.plist"},
    )

    macos_arm64_dir = artifacts_dir / "macos-arm64"
    macos_arm64_hashes = parse_checksums(macos_arm64_dir / "SHA256SUMS", {macos_arm64})
    check_zip_entries(
        macos_arm64_dir / macos_arm64,
        {"NotepadCP.app/Contents/MacOS/NotepadCP", "NotepadCP.app/Contents/Info.plist"},
    )

    staged = [
        (linux_dir / linux_appimage, linux_hashes[linux_appimage]),
        (linux_dir / linux_tarball, linux_hashes[linux_tarball]),
        (macos_arm64_dir / macos_arm64, macos_arm64_hashes[macos_arm64]),
        (macos_x64_dir / macos_x64, macos_x64_hashes[macos_x64]),
        (win_dir / win_setup, win_hashes[win_setup]),
        (win_dir / win_zip, win_hashes[win_zip]),
        (winpe_dir / winpe_exe, winpe_hashes[winpe_exe]),
    ]

    if output_dir.exists():
        raise ValueError(f"Output directory already exists: {output_dir}")
    output_dir.mkdir(parents=True)

    lines = []
    for src, expected_hash in sorted(staged, key=lambda pair: pair[0].name):
        dst = output_dir / src.name
        shutil.copy2(src, dst)
        copied_hash = sha256_file(dst)
        if copied_hash != expected_hash:
            raise ValueError(f"Copied asset hash mismatch for {src.name}")
        lines.append(f"{copied_hash}  {src.name}")

    sums_path = output_dir / "SHA256SUMS"
    sums_path.write_text("\n".join(lines) + "\n", encoding="ascii", newline="\n")
    parse_checksums(sums_path, {src.name for src, _ in staged})
    return lines


def _write_test_tar_gz(path: Path, stem: str, include_symlink: bool = True) -> None:
    with tarfile.open(path, "w:gz") as archive:
        files = {
            f"{stem}/bin/NotepadCP": b"\x7fELFnative",
            f"{stem}/share/applications/org.notepadcp.editor.desktop": b"[Desktop Entry]\n",
            f"{stem}/share/icons/hicolor/256x256/apps/org.notepadcp.editor.png": b"\x89PNG\r\n\x1a\n",
            f"{stem}/share/notepadcp/LICENSE": b"MIT",
            f"{stem}/share/notepadcp/licenses/THIRD-PARTY-NOTICES.txt": b"notices",
        }
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            info.mode = 0o755 if name.endswith("NotepadCP") else 0o644
            archive.addfile(info, io.BytesIO(data))
        if include_symlink:
            sym = tarfile.TarInfo(f"{stem}/bin/notepadcp")
            sym.type = tarfile.SYMTYPE
            sym.linkname = "NotepadCP"
            archive.addfile(sym)


def self_test() -> None:
    commit = "a" * 40
    with tempfile.TemporaryDirectory(prefix="notepadcp-release-verify-") as tmp:
        root = Path(tmp)
        repo = root / "repo"
        (repo / "docs" / "releases").mkdir(parents=True)
        (repo / "Cargo.toml").write_text('[package]\nname = "notepadcp"\nversion = "0.3.5"\n', encoding="utf-8")
        notes = repo / "docs" / "releases" / "v0.3.5.md"
        notes.write_text(
            "# NotepadCP v0.3.5\n\nReal release notes for NotepadCP 0.3.5 covering all platforms and verification.\n",
            encoding="utf-8",
        )

        artifacts = root / "artifacts"
        for sub in ("windows-x64", "winpe-x64", "linux-x86_64", "macos-x86_64", "macos-arm64"):
            (artifacts / sub).mkdir(parents=True)

        def write_sums(directory: Path, names: list[str]) -> None:
            entries = [f"{sha256_file(directory / name)}  {name}" for name in names]
            (directory / "SHA256SUMS").write_text("\n".join(entries) + "\n", encoding="ascii")

        win = artifacts / "windows-x64"
        (win / "NotepadCP-0.3.5-windows-x64-setup.exe").write_bytes(b"MZsetup")
        with zipfile.ZipFile(win / "NotepadCP-0.3.5-windows-x64.zip", "w") as z:
            z.writestr("NotepadCP.exe", b"MZapp")
            z.writestr("LICENSE", b"MIT")
            z.writestr("licenses/THIRD-PARTY-NOTICES.txt", b"notices")
        with zipfile.ZipFile(win / "NotepadCP-source.zip", "w") as z:
            z.comment = commit.encode("ascii")
            z.writestr("NotepadCP/Cargo.toml", b"version")
        write_sums(
            win,
            ["NotepadCP-0.3.5-windows-x64-setup.exe", "NotepadCP-0.3.5-windows-x64.zip", "NotepadCP-source.zip"],
        )

        winpe = artifacts / "winpe-x64"
        (winpe / "NotepadCP-0.3.5-winpe-x64.exe").write_bytes(b"MZpe")
        write_sums(winpe, ["NotepadCP-0.3.5-winpe-x64.exe"])

        linux = artifacts / "linux-x86_64"
        (linux / "NotepadCP-0.3.5-linux-x86_64.AppImage").write_bytes(b"\x7fELFappimage")
        _write_test_tar_gz(linux / "NotepadCP-0.3.5-linux-x86_64.tar.gz", "NotepadCP-0.3.5-linux-x86_64")
        write_sums(
            linux,
            ["NotepadCP-0.3.5-linux-x86_64.AppImage", "NotepadCP-0.3.5-linux-x86_64.tar.gz"],
        )

        for arch in ("x86_64", "arm64"):
            mac = artifacts / f"macos-{arch}"
            name = f"NotepadCP-0.3.5-macos-{arch}.zip"
            with zipfile.ZipFile(mac / name, "w") as z:
                z.writestr("NotepadCP.app/Contents/MacOS/NotepadCP", b"\xcf\xfa\xed\xfe")
                z.writestr("NotepadCP.app/Contents/Info.plist", b"<plist/>")
            write_sums(mac, [name])

        out = root / "release-assets"
        lines = verify_and_stage(repo, "v0.3.5", commit, artifacts, out)
        assert len(lines) == 7
        assert len(list(out.iterdir())) == 8

        # Negative checks: missing release notes, draft placeholder, corrupt checksum, wrong commit, bad tar.gz.
        notes.write_text("# v0.3.5 · Draft\n\nTODO fill in notes for 0.3.5 release assets.\n", encoding="utf-8")
        try:
            verify_and_stage(repo, "v0.3.5", commit, artifacts, root / "bad-draft")
        except ValueError:
            pass
        else:
            raise AssertionError("Draft release notes should fail")

        notes.unlink()
        try:
            verify_and_stage(repo, "v0.3.5", commit, artifacts, root / "bad-missing-notes")
        except ValueError:
            pass
        else:
            raise AssertionError("Missing release notes should fail")

        notes.write_text(
            "# NotepadCP v0.3.5\n\nReal release notes for NotepadCP 0.3.5 covering all platforms and verification.\n",
            encoding="utf-8",
        )
        try:
            verify_and_stage(repo, "v0.3.5", "b" * 40, artifacts, root / "bad-commit")
        except ValueError:
            pass
        else:
            raise AssertionError("Mismatched source commit should fail")

        _write_test_tar_gz(
            linux / "NotepadCP-0.3.5-linux-x86_64.tar.gz",
            "NotepadCP-0.3.5-linux-x86_64",
            include_symlink=False,
        )
        write_sums(
            linux,
            ["NotepadCP-0.3.5-linux-x86_64.AppImage", "NotepadCP-0.3.5-linux-x86_64.tar.gz"],
        )
        try:
            verify_and_stage(repo, "v0.3.5", commit, artifacts, root / "bad-tarball")
        except ValueError:
            pass
        else:
            raise AssertionError("Incomplete Linux tar.gz should fail")

        _write_test_tar_gz(linux / "NotepadCP-0.3.5-linux-x86_64.tar.gz", "NotepadCP-0.3.5-linux-x86_64")
        write_sums(
            linux,
            ["NotepadCP-0.3.5-linux-x86_64.AppImage", "NotepadCP-0.3.5-linux-x86_64.tar.gz"],
        )

        (winpe / "NotepadCP-0.3.5-winpe-x64.exe").write_bytes(b"MZtampered")
        try:
            verify_and_stage(repo, "v0.3.5", commit, artifacts, root / "bad-checksum")
        except ValueError:
            pass
        else:
            raise AssertionError("Corrupted asset should fail checksum check")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", help="run built-in positive and negative fixture checks")
    parser.add_argument("--repo", type=Path, default=Path.cwd())
    parser.add_argument("--tag", help="release tag (vX.Y.Z)")
    parser.add_argument("--commit", help="exact 40-char commit SHA")
    parser.add_argument("--artifacts", type=Path, help="directory containing per-platform downloaded artifacts")
    parser.add_argument("--output", type=Path, help="new output directory for verified release assets and SHA256SUMS")
    args = parser.parse_args()

    if args.self_test:
        self_test()
        print("Release asset verification self-test passed.")
        return 0

    if not all((args.tag, args.commit, args.artifacts, args.output)):
        parser.error("--tag, --commit, --artifacts, and --output are required unless --self-test is used")

    lines = verify_and_stage(args.repo, args.tag, args.commit, args.artifacts, args.output)
    print(f"Verified {len(lines)} release assets and SHA256SUMS for {args.tag}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
