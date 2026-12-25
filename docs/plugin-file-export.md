# Explicit text file export

A pure selection command may declare `"output":"save_text_file"` and the exact
additional permission `"file_export"`. It uses the same checked transform
operations (including sandboxed WebAssembly) as ordinary selection commands:

```json
{
  "format": "notepadcp-plugin",
  "id": "example-export",
  "name": "Example export",
  "version": "1.0.0",
  "permissions": ["commands", "file_export"],
  "commands": [
    {
      "id": "example-export.uppercase",
      "name": "Save uppercase selection",
      "input": "selection",
      "output": "save_text_file",
      "action": {"op": "uppercase"}
    }
  ]
}
```

NotepadCP requires explicit review of the exact manifest fingerprint even
for data-only plugins. A manually copied or changed manifest is inactive
until reviewed again. File export cannot coexist with `document_context`;
it cannot execute host tools or event-report actions. Approving this
permission does not grant the separate, session-only event counters.

The user explicitly invokes the command from an ordinary menu, registered
toolbar button, panel button or assigned shortcut. A single nonempty,
contiguous selection is required; there is no implicit whole-document
or multi-caret input. The selection is limited to 256 KiB. The result must
be UTF-8 text, without NUL, and no larger than 1 MiB. The original document
and its undo/save state are unchanged, including in read-only mode.

The editor freezes the transformed text before displaying the native Save
As picker. Only the user chooses the local destination; the suggested
name is `plugin-output.txt`. Other extensions, reserved device names,
hidden filenames or VCS metadata folders and nonlocal target directories are rejected.
If no extension is supplied, `.txt` is appended. If the native picker
is unavailable, the command cancels instead of accepting a manually entered
path. This capability creates new files only. It never overwrites a file, even if a native dialog offers
an overwrite prompt. A cancelled or stale dialog never writes. The
host also verifies that the exact approved command is still active when the
picker returns.

The plugin receives neither the path nor filesystem or clipboard APIs,
directory listing, file bytes, clipboard contents, network or subprocess
access. Results are not sent back to plugin code. There is no automatic or
background file output. The save is an atomic no-clobber operation in the
chosen folder; external concurrent directory changes remain subject to
operating-system filesystem semantics. The built-in rich export command's
separate explicit overwrite workflow remains available only to that tool.

Both export paths protect the original and open documents' names and captured
file identities, including hard links and sources renamed during a picker.
The selected target's parent is normalized even if the final file no longer
exists. On Windows ordinary and extended-length path spellings are compared
consistently; an unverified recovery source never authorizes overwriting an
existing destination. A new unrelated path remains available.

A pending picker is invalidated if the host is recreated or a package is disabled, removed, replaced or revoked, even if the same bytes are immediately reapproved. Invoke the export command again to open a fresh picker.
