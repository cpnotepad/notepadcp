# Save a Copy As and Rename

The [Notepad++ Files manual](https://npp-user-manual.org/docs/files/) distinguishes
making a copy while continuing to edit the old document from renaming the file
itself. Both commands are available in **File**.

- **Save a Copy As** writes the current buffer in its selected encoding with its
  current line endings (including Unicode BOMs where selected). It preserves
  the original path, savepoint, undo history, open tabs, and recent files.
  Existing files require explicit confirmation. The confirmation belongs to
  that file and byte snapshot; if the target changes, ask again by rerunning
  the command. Files open in another tab, source aliases, and symlinks are
  refused. The original filename and its captured filesystem identity remain
  protected when an open source is externally renamed or deleted; hard links
  are compared by identity, not content. On Windows the ordinary and
  extended-length spelling of a path are treated as the same filename. If an
  existing destination cannot be proven unrelated to a recovered document,
  choose a new name or resolve the recovery first. The Notepad++
  Shift-click-to-open-copy gesture is not implemented.
- **Rename** moves the existing saved file without saving in-memory edits.
  Tab identity, read-only mode and undo history remain; title and saved
  sessions use the new path. It refuses unnamed tabs, preexisting targets,
  identical paths and source files whose disk content or file identity changed.
  Never use Rename to replace an existing file. On case-insensitive filesystems
  a case-only change can be done via an intermediate unused name. For an
  unnamed tab, Rename only sets its display name and never chooses a save
  destination.
- Rename uses the operating system's atomic no-overwrite operation: Linux
  `renameat2(RENAME_NOREPLACE)`, Apple `renameatx_np(RENAME_EXCL)` via
  rustix, and Windows `MoveFileExW` with neither replace nor copy allowed.
  Cross-filesystem moves and filesystems lacking the primitive fail without
  falling back to remove/copy. The app checks source bytes and identity immediately before
  renaming; unrelated programs can still edit that file concurrently, as with
  other editors. Windows may refuse rename when another process locks the file.
