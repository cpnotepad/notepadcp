# Explicit active-document context commands

A plugin may request `document_context` in addition to `commands`. At least
one command must declare a context input other than the legacy default
`selection`. Explicit review of exact manifest bytes is required even for
pure declarative actions; copying a package into the profile is not consent.

```json
{
  "format": "notepadcp-plugin",
  "id": "context-demo",
  "name": "Context demo",
  "version": "1.0.0",
  "permissions": ["commands", "document_context"],
  "commands": [
    {"id":"context-demo.line","name":"Uppercase current line",
     "input":"current_line","output":"status","action":{"op":"uppercase"}},
    {"id":"context-demo.meta","name":"Show document metadata",
     "input":"document_metadata","output":"new_document",
     "action":{"op":"wrap","before":"","after":""}}
  ]
}
```

- `selection`: existing default; old selection commands and legacy
  export-to-new-tab semantics are unchanged. New `status` selection commands
  receive only the selected text, even when empty.
- `current_line`: the caret's current logical line, excluding CR/LF.
- `selection_or_document`: selected text, or active document only when no
  selection. No disk reads. A nonempty selection never silently expands.
- `document_metadata`: fixed JSON schema, no title/path/text/history or
  clipboard data: `utf8_bytes`, `line_count`, `caret.byte`, `caret.line`,
  `caret.column`, `selection.start_byte`, `selection.end_byte`, `eol`,
  `encoding`, `read_only`. All positions are zero-based, byte bounds use
  UTF-8, line count includes the final empty line, and column counts Unicode
  scalar values in the current logical line, not display cells.

Input is bounded to 256 KiB, output to 1 MiB. All context commands require
`status` (prefixed with the plugin ID, plain text with controls and bidi formatting replaced, and at most 512 result scalars plus an ellipsis) or `new_document` (new
unsaved tab). No replacement of the source is supported in this version.
A read-only document may be inspected. Multiple disjoint selections require
the user to select a single contiguous range first.

Both built-in pure text actions and the existing import-free Wasm ABI can
consume these inputs only after explicit invocation. No global buffer access,
asynchronous monitoring, process, network or filesystem access, and no
native host-tool privileges are granted. An update changes the exact reviewed
fingerprint and requires a new review.
