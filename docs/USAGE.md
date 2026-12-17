# Using NotepadCP

English · [简体中文](USAGE.zh-CN.md)

## Open and edit

On Windows x64, fully unzip the portable package, then run `NotepadCP.exe`. The installer uses the current user's application directory and leaves system file associations unchanged. Preview binaries are unsigned; verify their source and the accompanying SHA-256. Start with a copy of a small document.

Open or drop files into the window; drop a directory to open a folder workspace. Opening the first file replaces the one untouched, unnamed placeholder tab without removing other or modified tabs. Click the pin beside a tab title, or right-click a tab to Pin/Unpin. Close All also closes pinned tabs; choose Close All but Pinned to keep them. The toolbar window-pin button toggles Always on Top, independently of tab pins. File → Load/Save Session keeps file paths and editor positions, not the unsaved contents. Check the listed paths before loading a session.

| Action | Windows / Linux |
|---|---|
| Switch documents | Ctrl+Tab / Ctrl+Shift+Tab |
| Find, replace or jump to a line | Ctrl+F / Ctrl+H / Ctrl+G |
| Find next or previous | F3 / Shift+F3 |
| Bookmark and navigate | Ctrl+F2, F2 / Shift+F2 |
| Column editor | Alt+C (macOS: Control+Option+C) |
| Rectangular selection | Alt+Shift+arrows or Ctrl+Shift+click |
| Add a caret | Ctrl+click (Command+click on macOS) |
| Word completion | Ctrl+Space (Command+Space on macOS if the OS does not reserve it) |
| Restore default font size | Ctrl+0 |
| Native second view | F8 switches between the displayed documents |

Use Settings → Shortcut Mapper for the current bindings. Keyboard shortcuts adapt to platform conventions and can be reassigned except for reserved editing/OS keys.

## Appearance and new documents

Open **Settings → Preferences** for theme, interface language, tab bar, typing, fonts, margins, new-file defaults, folders, recent files, backup and more. **Themes** provides a fixed light/dark choice or follows the system, with independent light and dark families. The editor defaults to a compact 13 px monospace font; Windows prefers Consolas. A missing named font falls back to the platform monospace stack. You can set font size and line spacing independently.

When opening an old document, NotepadCP recognizes Unicode BOMs, then tries UTF-8, then Windows-1252. If text looks wrong, first use **Encoding** to reopen with the source encoding. Changing the destination encoding instead cannot repair incorrectly decoded characters.

## Local extensions and settings

Use **Plugins → Plugins Admin → Install JSON manifest**. Review the capabilities before installing. Portable Wasm commands receive selected text only when you invoke them; changed manifest bytes require review again. See [plugin API](plugins.md) and [porting guide](plugin-porting.md).

Preferences, installed plugins and local recovery data live under `%APPDATA%\NotepadCP` (Windows), `~/Library/Application Support/NotepadCP` (macOS) or `$XDG_CONFIG_HOME/NotepadCP` (Linux default: `~/.config/NotepadCP`). Set `NOTEPADCP_CONFIG_DIR` to an absolute directory to isolate a test profile. Uninstalling leaves the profile in place. Recovery snapshots are unencrypted and are not a substitute for saving.
