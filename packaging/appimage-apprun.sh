#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
if [ -z "${APPDIR:-}" ]; then
    APPDIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
fi

# The binary launches normally until the user explicitly requests integration.
case "${1:-}" in
    --install-desktop-entry|--remove-desktop-entry) ;;
    *) exec "$APPDIR/usr/bin/NotepadCP" "$@" ;;
esac
if [ "$#" -ne 1 ]; then
    printf '%s\n' 'Pass the desktop-entry option without other arguments.' >&2
    exit 2
fi
case "${XDG_DATA_HOME:-}" in
    /*) data_home=$XDG_DATA_HOME ;;
    *) data_home="${HOME:?HOME is not set}/.local/share" ;;
esac
applications="$data_home/applications"
desktop="$applications/org.notepadcp.editor.desktop"
icons="$data_home/icons/hicolor/256x256/apps"
icon="$icons/org.notepadcp.editor.png"
marker='X-NotepadCP-AppImage=true'

if [ -L "$desktop" ] || { [ -e "$desktop" ] && ! { [ -f "$desktop" ] && grep -Fqx -- "$marker" "$desktop"; }; }; then
    printf '%s\n' 'An unrelated NotepadCP launcher already exists. Leaving it unchanged.' >&2
    exit 1
fi
refresh_mime() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$applications" || true
    fi
}
if [ "$1" = --remove-desktop-entry ]; then
    if [ -f "$desktop" ]; then
        rm -- "$desktop"
        if [ ! -L "$icon" ] && cmp -s -- "$icon" "$APPDIR/notepadcp.png"; then
            rm -- "$icon"
        fi
        refresh_mime
    fi
    exit 0
fi

case "${APPIMAGE:-}" in
    /*) ;;
    *) printf '%s\n' 'Run this option from the AppImage itself.' >&2; exit 2 ;;
esac
if [ ! -f "$APPIMAGE" ] || [ ! -x "$APPIMAGE" ]; then
    printf '%s\n' 'The AppImage must be an executable file at its permanent location.' >&2
    exit 2
fi
# A generated entry is line-based. Reject control bytes rather than embedding
# another key or an unavailable target. The image path is never evaluated as shell code.
if printf '%s' "$APPIMAGE" | LC_ALL=C grep -q '[[:cntrl:]]' || [ "$(printf '%s' "$APPIMAGE" | wc -l)" -ne 0 ]; then
    printf '%s\n' 'Move the AppImage to a path without control characters first.' >&2
    exit 2
fi
if [ -L "$icon" ] || { [ -e "$icon" ] && [ ! -f "$desktop" ] && ! cmp -s -- "$icon" "$APPDIR/notepadcp.png"; }; then
    printf '%s\n' 'An unrelated NotepadCP icon already exists. Leaving it unchanged.' >&2
    exit 1
fi

mkdir -p -- "$applications" "$icons"
tmp=$(mktemp "$applications/.notepadcp-XXXXXX")
tmp_icon=
trap 'rm -f -- "$tmp"; if [ -n "$tmp_icon" ]; then rm -f -- "$tmp_icon"; fi' EXIT
tmp_icon=$(mktemp "$icons/.notepadcp-XXXXXX")
# The first command must resolve before field codes are expanded (GLib).
# Use a constant shell command and pass the AppImage path as data, never as
# script source. Quote both the constant script and the path as Exec arguments.
NCP_LAUNCHER="$APPIMAGE" awk '
    function quoted(arg, i, c) {
        printf "\""
        for (i = 1; i <= length(arg); i++) {
            c = substr(arg, i, 1)
            if (c == "\\") printf "%s", "\\\\\\\\"
            else if (c == "\"" || c == "$" || c == "`") printf "%s%s", "\\\\", c
            else if (c == "%") printf "%s", "%%"
            else printf "%s", c
        }
        printf "\""
    }
    /^Exec=/ {
        printf "Exec=/bin/sh -c "
        quoted("exec \"$0\" \"$@\"")
        printf " "
        quoted(ENVIRON["NCP_LAUNCHER"])
        print " -- %F"
        next
    }
    /^Icon=/ { print "Icon=org.notepadcp.editor"; next }
    { print }
    END { print "X-NotepadCP-AppImage=true" }
' "$APPDIR/notepadcp.desktop" > "$tmp"
cp -- "$APPDIR/notepadcp.png" "$tmp_icon"
chmod 0644 "$tmp" "$tmp_icon"
mv -f -- "$tmp_icon" "$icon"
mv -f -- "$tmp" "$desktop"
refresh_mime
printf '%s\n' 'NotepadCP launcher registered for this user. Existing defaults were not changed.'
