#!/usr/bin/env bash
# Optional Linux -> Windows GNU build. Does not claim to run the native Windows GUI.
# Requirements: rustup target add x86_64-pc-windows-gnu, MinGW x64, NSIS,
# Bash, Python 3 and Git. Override MAKENSIS, NSISDIR or CARGO_TARGET_DIR as needed.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-"$PWD/target"}"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-x86_64-w64-mingw32-gcc}"
export CC_x86_64_pc_windows_gnu="${CC_x86_64_pc_windows_gnu:-$CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER}"
export MAKENSIS="${MAKENSIS:-makensis}"
target=x86_64-pc-windows-gnu
# A separate host test cache avoids accidental reuse of local crates from other
# worktrees sharing a cross target directory. The default remains unchanged.
CARGO_TARGET_DIR="${NOTEPADCP_TEST_TARGET_DIR:-$CARGO_TARGET_DIR}" cargo test --workspace --locked
cargo build --release --locked --bin NotepadCP --target "$target"
# A matching source archive is required. Never label a dirty build as a particular revision.
if [[ -n "$(git status --porcelain --untracked-files=normal)" ]]; then
  echo 'Commit pending changes before packaging matching source and binaries.' >&2
  exit 1
fi
python3 - <<'PY'
import hashlib, json, os, pathlib, shutil, subprocess, tempfile, zipfile
from pathlib import Path
root = Path.cwd()
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"]))
version, = [p["version"] for p in meta["packages"] if p["name"] == "notepadcp"]
name = f"NotepadCP-{version}-windows-x64"
binary = Path(meta["target_directory"]) / "x86_64-pc-windows-gnu" / "release" / "NotepadCP.exe"
if binary.read_bytes()[:2] != b"MZ":
    raise ValueError("Expected a Windows PE image")
dist = root / "dist"
dist.mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(prefix="ncp-") as temp:
    work = Path(temp)
    payload = work / "NotepadCP"
    payload.mkdir()
    shutil.copy2(binary, payload)
    for item in ["LICENSE", "README.md", "README.zh-CN.md",
                 "docs/BUILD.md","docs/USAGE.md","docs/USAGE.zh-CN.md",
                 "docs/plugins.md", "docs/plugin-porting.md",
                 "docs/compatibility.md","docs/preferences-matrix.md","docs/windows-updates.md","docs/licensing.md"]:
        (payload / item).parent.mkdir(exist_ok=True)
        shutil.copy2(item, payload / item)
    for directory in ("licenses", "plugins"):
        for p in sorted(Path(directory).glob("*")):
            if not p.is_file() or p.is_symlink() or p.name.startswith("."):
                raise ValueError(f"Unexpected package entry {p}")
            (payload / directory).mkdir(exist_ok=True)
            shutil.copy2(p, payload / p)
    archive = work / (name + ".zip")
    setup = work / (name + "-setup.exe")
    source = work / f"NotepadCP-{version}-source.zip"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for p in sorted(payload.rglob("*")):
            if p.is_file():
                z.write(p, p.relative_to(payload))
    with zipfile.ZipFile(archive) as z:
        if z.testzip() or z.read(binary.name) != binary.read_bytes():
            raise ValueError("Verification of portable payload failed")
    # NSIS rebases its working directory to the script's directory. An
    # absolute script path keeps its nested __FILEDIR__ includes resolvable.
    subprocess.run([os.environ["MAKENSIS"], "-WX", "-V3", "-INPUTCHARSET", "UTF8",
                    f"-DPAYLOAD={payload}", f"-DOUTPUT={setup}", f"-DVERSION={version}",
                    f"-DICON={root/'assets'/'NotepadCP.ico'}", str(root/'packaging'/'installer.nsi')], check=True)
    subprocess.run(["git", "archive", "--format=zip", "--prefix=NotepadCP/", "-o", source, "HEAD"], check=True)
    lines = []
    for p in [archive, setup, source]:
        lines.append(hashlib.sha256(p.read_bytes()).hexdigest() + "  " + p.name)
        shutil.copy2(p, dist)
    (dist / "SHA256SUMS").write_text("\n".join(lines) + "\n", encoding="ascii")
    print("\n".join(lines))
PY
