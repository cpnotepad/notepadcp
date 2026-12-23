#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail

repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
[[ $# -eq 2 ]] || { echo "usage: $0 <NotepadCP executable> <output directory>" >&2; exit 2; }
binary=$(realpath -- "$1")
out=$(mkdir -p -- "$2" && realpath -- "$2")
version=$(python3 -c 'import sys,tomllib; print(tomllib.load(open(sys.argv[1],"rb"))["package"]["version"])' "$repo/Cargo.toml")
stem="NotepadCP-$version-linux-x86_64"
name="$stem.tar.gz"

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

python3 "$repo/packaging/stage-desktop.py" linux-native "$binary" "$work/$stem"
if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "$work/$stem/share/applications/org.notepadcp.editor.desktop"
fi

tar --sort=name --owner=0 --group=0 --numeric-owner \
  --mtime='UTC 1970-01-01' -C "$work" -cf - "$stem" | gzip -n -9 > "$work/$name"

mkdir "$work/check"
tar -xzf "$work/$name" -C "$work/check"
cmp "$binary" "$work/check/$stem/bin/NotepadCP"
test -x "$work/check/$stem/bin/NotepadCP"
test -L "$work/check/$stem/bin/notepadcp"
test "$(readlink "$work/check/$stem/bin/notepadcp")" = "NotepadCP"
cmp "$repo/LICENSE" "$work/check/$stem/share/notepadcp/LICENSE"
cmp "$repo/licenses/THIRD-PARTY-NOTICES.txt" "$work/check/$stem/share/notepadcp/licenses/THIRD-PARTY-NOTICES.txt"
test -f "$work/check/$stem/share/applications/org.notepadcp.editor.desktop"
for size in 16 24 32 48 64 128 256; do
  test -f "$work/check/$stem/share/icons/hicolor/${size}x${size}/apps/org.notepadcp.editor.png"
done

install -m 0644 "$work/$name" "$out/$name"
(cd "$out" && sha256sum "$name" > SHA256SUMS)
