# Preview-confirmed active-document replacement

Install [the sample](../crates/plugin-sdk/examples/sample-document-replace.json)
via Plugins Admin and review its exact manifest bytes. Permission
`document_replace` is separate from `document_search`, `document_context` and
`file_export`. It requires a new explicit approval, even for declarative
plugins copied into the profile.

```json
{
  "id":"document-replace-demo.todo","name":"Preview TODO to DONE",
  "output":"preview_replace",
  "action":{"op":"replace_matches","pattern":"TODO","replacement":"DONE",
            "mode":"literal","scope":"document"}
}
```

This action always finds all nonoverlapping matches in the reviewed scope
(`document`, a single nonempty `selection`, or `from_caret` suffix). It uses
the same bounded literal or Rust-regex search engine as `find_matches`:
256 KiB input, 1024-byte query, 2048 matches, no zero-width matches. A fixed
literal UTF-8 replacement can be empty (deletion) or at most 16 KiB; no
NUL, interpolation, regex captures, scripting, or Wasm-provided offsets.
The changed scope after replacement is capped at 1 MiB.

An explicit command only opens a preview: match and actual change count,
the first few before/after snippets with visible control escapes, and the
Apply/Cancel buttons. Apply is separate user confirmation. Source tab,
revision, content epoch, caret/selection, read-only state and reviewed
authorization are all checked again, including revocation and reapproval
during preview. Cancel, stale state, permission loss, limits or no change
leave the source untouched. Existing multi-selections are refused.

A successful Apply edits the active buffer in one undo/redo transaction.
It does not save, rename, export or read any disk file, contact a network,
or invoke background code. Only the editor sees match positions. Search,
context and file-export outputs cannot substitute for the dedicated
`preview_replace` action.
