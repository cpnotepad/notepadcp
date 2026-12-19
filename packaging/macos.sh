#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail

repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
[[ $# -eq 3 ]] || { echo "usage: $0 <NotepadCP executable> <x86_64|arm64> <output directory>" >&2; exit 2; }
case "$2" in x86_64|arm64) ;; *) exit 2;; esac
arch="$2"
binary=$(cd -- "$(dirname -- "$1")" && pwd)/$(basename -- "$1")
out=$(mkdir -p -- "$3" && cd -- "$3" && pwd)
version=$(python3 -c 'import sys,tomllib; print(tomllib.load(open(sys.argv[1],"rb"))["package"]["version"])' "$repo/Cargo.toml")
test "$(lipo -archs "$binary")" = "$arch"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
app="$work/NotepadCP.app"
python3 "$repo/packaging/stage-desktop.py" macos "$binary" "$app"
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict "$app"
name="NotepadCP-$version-macos-$arch.zip"
ditto -c -k --sequesterRsrc --keepParent "$app" "$out/$name"
mkdir "$work/check"
ditto -x -k "$out/$name" "$work/check"
codesign --verify --strict "$work/check/NotepadCP.app"
test "$(lipo -archs "$work/check/NotepadCP.app/Contents/MacOS/NotepadCP")" = "$arch"
cmp "$repo/licenses/THIRD-PARTY-NOTICES.txt" "$work/check/NotepadCP.app/Contents/Resources/licenses/THIRD-PARTY-NOTICES.txt"
(cd "$out" && shasum -a 256 "$name" > SHA256SUMS)
