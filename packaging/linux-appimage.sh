#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail

repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
[[ $# -eq 2 ]] || { echo "usage: $0 <NotepadCP executable> <output directory>" >&2; exit 2; }
binary=$(realpath -- "$1")
out=$(mkdir -p -- "$2" && realpath -- "$2")
version=$(python3 -c 'import sys,tomllib; print(tomllib.load(open(sys.argv[1],"rb"))["package"]["version"])' "$repo/Cargo.toml")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
curl --fail --silent --show-error --location --retry 2 --max-time 120 \
  https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
  -o appimagetool.AppImage
curl --fail --silent --show-error --location --retry 2 --max-time 120 \
  https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
  -o runtime-x86_64
sha256sum --strict --check <<'SUMS'
ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  appimagetool.AppImage
2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime-x86_64
SUMS
chmod +x appimagetool.AppImage
python3 "$repo/packaging/stage-desktop.py" linux "$binary" "$work/NotepadCP.AppDir"
desktop-file-validate "$work/NotepadCP.AppDir/notepadcp.desktop"
cp -R "$repo/packaging/appimage-notices" "$work/NotepadCP.AppDir/usr/share/notepadcp/licenses/"
name="NotepadCP-$version-linux-x86_64.AppImage"
ARCH=x86_64 ./appimagetool.AppImage --appimage-extract-and-run \
  --runtime-file "$work/runtime-x86_64" --no-appstream "$work/NotepadCP.AppDir" "$work/$name"
chmod +x "$work/$name"
"$work/$name" --appimage-extract > /dev/null
cmp "$binary" squashfs-root/usr/bin/NotepadCP
cmp "$repo/LICENSE" squashfs-root/usr/share/notepadcp/LICENSE
cmp "$repo/licenses/THIRD-PARTY-NOTICES.txt" squashfs-root/usr/share/notepadcp/licenses/THIRD-PARTY-NOTICES.txt
cmp "$repo/packaging/appimage-notices/TYPE2-RUNTIME-LICENSE" squashfs-root/usr/share/notepadcp/licenses/appimage-notices/TYPE2-RUNTIME-LICENSE
test -x squashfs-root/AppRun
install -m 0755 "$work/$name" "$out/$name"
(cd "$out" && sha256sum "$name" > SHA256SUMS)
