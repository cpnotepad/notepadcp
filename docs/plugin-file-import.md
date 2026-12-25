# Explicit native-picked UTF-8 text input

Install and review the [Text Import Demo](../crates/plugin-sdk/examples/sample-text-import.json).
The `file_import` permission requires explicit approval of the exact manifest
bytes, including for declarative plugins. It cannot be combined with file
export, document context, plugin settings, document search or replacement.

```json
{"id":"text-import-demo.upper","name":"Open text and uppercase",
 "input":"picked_text","output":"new_document","action":{"op":"uppercase"}}
```

A command opens a native, single-file Open dialog only when the user
explicitly invokes it. Its title names the reviewed local plugin and says
the selected file's contents are supplied to it. Only a local regular
`.txt` file, UTF-8, up to 256 KiB **including** an optional UTF-8 BOM, is
accepted. One BOM is removed. Invalid UTF-8, NUL, nonlocal files, special
devices, links and protected/hidden/system/profile/credential locations
are rejected. No native dialog means no manual-path fallback. This is a
conservative file-location guard, not inspection of secret-looking content;
choose only a file you intend the named plugin to process.

The host reads the single explicit file once and supplies only text to the
pure command or existing import-free Wasm ABI; no path, metadata, extra
files or persistent permission. Exact current approval, command, source
tab/revision/content epoch and picker generation are checked before read
and result. Cancel, stale response or approval loss (including reapproval)
never becomes a new authorization.

Only plain bounded status output or a new unsaved tab is supported. Source
and original editor tabs are untouched; no file save, upload, directory
traversal, background read, or external process access. No direct guest
filesystem calls are introduced.
