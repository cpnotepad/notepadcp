# Using NotepadCP

English · [简体中文](USAGE.zh-CN.md)

## Open and edit

On Windows x64, fully unzip the portable package, then run `NotepadCP.exe`. The installer uses the current user's application directory and leaves your default editor unchanged. See [GitHub Releases](https://github.com/cpnotepad/notepadcp/releases) for available downloads. The Windows packages do not carry Authenticode signatures; verify the source and accompanying SHA-256. Start with a copy of a small document.

Drag the dotted grip at the bottom right of the status bar to resize the window. It hides when maximized or in full screen. Press **F1** to view the app icon and version.

Open or drop files into the window; drop a directory to open a folder workspace. Opening the first file replaces the one untouched, unnamed placeholder tab without removing other or modified tabs. Click the pin beside a tab title, or right-click a tab to Pin/Unpin. Close All also closes pinned tabs; choose Close All but Pinned to keep them. The toolbar window-pin button toggles Always on Top, independently of tab pins. File → Load/Save Session keeps file paths and editor positions, not the unsaved contents. Check the listed paths before loading a session.

Use **View → Move/Clone to Other View**, or drag a tab to the other bar. A clone shares edits and Undo with its source, but the two views have separate selections and scrolling. **File → Save a Copy As** leaves your current document and save point in place. Rename moves the existing file and leaves unsaved edits in the editor.

To switch from Notepad++, save a session there, choose it in **File → Load Session**, and review the listed paths. NotepadCP opens named local files and recreates supported tabs and split views. It doesn't read Notepad++ backup files, load network paths or replace your current tabs. Saving from NotepadCP still writes JSON.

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

### Switch documents

Hold **Ctrl** and press **Tab** to preview the next document; add **Shift** to
go backwards. Release Ctrl, press Enter, or choose a visible row to activate it.
**Ctrl+W** while the popup is open cancels without closing a tab; Escape also
works when the OS passes it to the editor. In **Preferences → Miscellaneous**
you can use tab order instead of most-recently-used order or turn the popup off.
With MRU enabled, closing the active tab selects the next recently used document.

### Tab bar

**Settings → Preferences → Toolbar & Tab Bar** supports horizontal tabs above
or below the editor and rotated tabs along its left edge. Wrap tabs to see up to
four horizontal rows or up to three vertical columns where space permits. Each
split view has its own tab order and scroll controls. Click the arrows or roll
the wheel on the bar to scroll without changing documents. Drag a tab to reorder
it, or use **Ctrl+Shift+Page Up / Page Down** even with mouse dragging locked.
Pinned and ordinary tabs stay in separate groups.

You can restrict pins to pinned tabs, replace colors with alternate status
symbols, or limit the displayed label length without renaming a file. Turning
off pin controls doesn't remove existing pins. Closing the last real document
can exit if enabled, but closing never creates a new tab when only the original
untouched placeholder remains.

### Menu and appearance profiles

**Settings → Preferences → General** controls menu visibility and the
**New / List Open Documents / Close** shortcuts at its right. Use **F10** to
temporarily reveal a hidden menu. Escape dismisses that temporary menu without
changing your saved setting. The document list follows the active split,
and the close shortcut still protects the sole blank tab and unsaved changes.
All three controls use scalable icon strokes, including at fractional DPI.

In **Toolbar & Tab Bar → Appearance per mode**, independently choose icon
style, icon size, extra toolbar commands, tab density, status symbols and
tab colors for light and dark. Extra commands include Save As, Restore Recent
File, previous/next search, document/function lists and user-defined languages.
Narrow windows keep the remaining commands under **More commands**. Editing
the other mode doesn't switch the current window. Toolbar and
tab behavior is shared. Theme defaults remain intact unless you override them,
and you can reset either profile on its own.

### Window manager

**Window → Windows…** shows the open documents in the active split. Click a
column heading to sort the list. **Sort Tabs** applies that order to the tab
bar, keeping the pinned group first. **Ctrl-click** (**Command-click** on
macOS) toggles individual rows; **Shift-click** selects a range. Double-click
or press **Activate** to switch to the selected document.

**Save Selected** saves changed, writable selections only. **Close Selected**
uses the usual save confirmation; canceling leaves the selected documents
open. A selected clone closes only on the current side when it still exists
in the other view. Modification time is the last known disk time in UTC.

Use **Ctrl+Page Up** and **Ctrl+Page Down** to switch to the next and previous
tabs in the active pane's order, respectively. Unlike Ctrl+Tab, this does
not use the recently-used order.

## Search and replace

Choose Normal, Extended or Regular Expression in the search bar. Extended recognizes typed escapes such as literal line breaks; in regular-expression mode you can let a dot match newlines. **Replace All in All Opened Documents** previews matches across writable open tabs and asks before editing. It changes open buffers only, applies once to a cloned file, and can be undone per document. It doesn't save files for you.

## Appearance and new documents

Open **Settings → Preferences** for appearance, editor and file options. Type a setting name or keyword to filter the sidebar, then choose a category or press Enter for the first match. **Back** or **Esc** returns to the current document without changing its text. **Themes** provides a fixed light/dark choice or follows the system, with independent light and dark families. The editor defaults to a compact 13 px monospace font; Windows prefers Consolas. A missing named font falls back to the platform monospace stack. You can set font size and line spacing independently. In **Editing 2**, choose a bar or block caret, a current-line fill or frame, and whether right-clicking outside a selection keeps it. The IME still uses a position marker during composition.

When opening an old document, NotepadCP recognizes Unicode BOMs, then tries UTF-8, then Windows-1252. If text looks wrong, first use **Encoding** to reopen with the source encoding. Changing the destination encoding instead cannot repair incorrectly decoded characters.

**Auto-Completion → Auto-insert matching pairs** can insert chosen bracket or quote pairs, three custom one-character pairs, or closing HTML/XML tags as you type. These options start disabled. Pairing works at a single insertion caret, checks the surrounding text, and is undone in one step. Paste and IME composition stay literal.

Use **New Document** preferences to add one separate blank tab at startup or
derive untitled labels from the first line. **Rename…** on an untitled tab
changes just its display name and overrides the first-line label. Leave it
blank to restore automatic naming. Neither setting chooses a save path.
**Editing 2** can disable line copy/cut when there is no selection. For
wrapped lines, **Default** starts continuations at the left, **Align** keeps
the line's leading indentation, and **Indent** adds one more tab stop. On
narrow views, the continuation is capped so there is still room for text.
**View → Show Symbol** can display spaces/tabs and line endings separately.
Choose a badge or plain label for line endings. These options only change
the display, never the text or line endings on disk.
**Recent Files** can appear inline or in a submenu; shortening its labels
doesn't change the underlying paths.

## When an open file changes elsewhere

In **Settings → Preferences → Miscellaneous**, choose whether to check the active file, all open files, or none. When a local file changes, keep your open copy or reload from disk. Silent reload is optional and never replaces unsaved edits. You can also move the visible caret to the end on reload. Large, remote or unsupported files still use manual **File → Reload**.

## Keep unsaved drafts when exiting

By default, quitting NotepadCP keeps unsaved changes locally and restores them on the next normal launch without writing to the original files. If the original file can be verified unchanged, the restored edits stay linked to it and **Save** works as usual. If the file has changed, gone missing, or cannot be verified, the edits reopen as a separate recovered draft.

When a recovered draft cannot be reattached to its original, choose a new filename for **Save a Copy** or export. The editor cannot safely distinguish the original from another location with the same filename. This restriction does not apply to a document opened from disk whose file identity is known.

Turn off **Settings → Preferences → Session & backup → Keep unsaved drafts on exit** to get the Save / Discard / Cancel prompt again. Closing a tab still asks, and the editor also falls back to asking if it cannot keep every draft. Periodic crash recovery is a separate setting. `--no-session` skips draft recovery and uses the usual prompts.

## User-defined syntax highlighting

Open **Language → User Defined Language → Manage User Defined Languages…**.
Create a named rule with filename extensions, then optionally add keywords,
line and block comments, number highlighting, operators, string quotes, or
same-line pairs in the rule editor's four tabs. With the tab strip focused, use
Left/Right to change tabs or Home/End to jump to the first/last one. Separate entries with spaces
or newlines, and pair each start with its corresponding end. Select the
rule from the Language menu or use **Apply to This Tab**. Unclaimed extensions
are auto-detected; a built-in or installed plugin match still wins unless you
select the user-defined rule manually.

Rules are local, editable and removable without touching any document. Notepad++
UDL XML cannot be imported, and user-defined rules use the active theme's colors.

## Markdown light and dark presets

Markdown files (`.md`, `.markdown`, `.mdx`) are detected automatically and their
editor uses built-in Markdown highlighting. The system's light/dark appearance
selects the preset, independently of a fixed app theme. In **Language** or the status
bar language picker, choose **Markdown · Light (Built-in)** or **Markdown ·
Dark (Built-in)** to set this tab's editor colors only. Both presets use the
same Markdown rules for headings, links and images, HTML tags, emphasis, lists,
quotes, comments and code. Choose **Markdown · System Light/Dark** to keep
Markdown without a fixed palette, or **Autodetect** to go back to detecting the
language by extension. The choice is kept with the tab in saved sessions and
recovered drafts, not written into the Markdown file.

## Open files from the system file manager

On Windows, install NotepadCP to add it under **Open with** for common text and
source files. On the successful setup completion page, leave **Create a desktop shortcut**
checked (the default) and choose **Done** to create the shortcut. You can drop files onto
that shortcut; clear the checkbox to skip creating it. On macOS, use the packaged
`NotepadCP.app`. For recognized text and source types, use Finder **Open With**
or drop the documents onto the app icon in Finder or the Dock. On Linux, move
the AppImage to a permanent location and run it with `--install-desktop-entry`
once to add it under **Open With**. Remove that entry with
`--remove-desktop-entry`. Linux icon drop support varies by file manager.
These registrations don't change your default editor.

## Local extensions and settings

Open **? → About NotepadCP** for the GitHub source and plugin template links. The links open in your default browser only when selected.

Open **Plugins → Plugins Admin**. Available, Installed (update hints) and Incompatible tabs let you search, inspect, and explicitly install or update a reviewed plugin. Use **Install JSON manifest** for a local file. One plugin can provide themes, syntax rules and text commands. A plugin with Wasm activates only after review of its exact bytes; a command receives the selection only when you invoke it. Earlier preview manifests need to be rebuilt using the current template. They are not modified. See [plugin format](plugins.md) and [porting guide](plugin-porting.md).

MIME Tools, Converter and Text Export Tools are bundled: they work offline, can be disabled, and cannot be removed. JSON Tools is installed separately. With JSON Tools 1.1.0 on the matching host use **Plugins → JSON Tools → Format JSON** without selecting anything to format the document, or select one JSON range to format it instead. In **Settings → Shortcut Mapper**, change a plugin shortcut, clear it, or restore its default. The editor protects existing core bindings. The JSON tree, schema tools and explicit imports are host-supported and need the matching editor build.

**Use the JSON tree.** Open **Plugins → JSON Tools → JSON tree viewer** for a nonmodal sidebar. You can keep typing in the editor. If you edit, change the selected range, switch tabs or change parser mode, click **Refresh tree** before acting on the new source. A path such as `@.items[0]` selects an original node. A function such as `sum(@.prices)` instead shows **Open result in new tab** and cannot overwrite the source. JSON Tools settings default to strict JSON; opt into JSONC or JSON5 to inspect supported extensions. Non-finite values are never rewritten as zero or null. Formatting remains strict.

Preferences, installed plugins and local recovery data live under `%APPDATA%\NotepadCP` (Windows), `~/Library/Application Support/NotepadCP` (macOS) or `$XDG_CONFIG_HOME/NotepadCP` (Linux default: `~/.config/NotepadCP`). Set `NOTEPADCP_CONFIG_DIR` to an absolute directory to isolate a test profile. Uninstalling leaves the profile in place. Recovery snapshots are unencrypted and are not a substitute for saving.

Plugins may also add toolbar buttons, right-click actions, and docked sidebars. Use **Plugins → [plugin name] → Show panel** to keep a supported panel beside the document; close it with the panel ×. The host supplies the current theme and shortcut hints. Revoke an external package’s permissions from its details in Plugins Admin to stop it without deleting your documents.

**Reviewed extension commands.** The SDK includes typed panel inputs, bounded document search and explicit preview/apply of replacement or single-document range edit plans (fixed or import-free Wasm JSON). Review the whole change before Apply; Cancel or stale authorization leaves text unchanged. Native picked TXT imports and new-file TXT exports are separately scoped; clipboard text needs a separate foreground confirmation. Session lifecycle reports require explicit session permission and contain category metadata only. See the [capability matrix](plugin-capability-matrix.md).
