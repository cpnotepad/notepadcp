# Explicit active-document search and selection

Install the [document-search demo manifest](../crates/plugin-sdk/examples/sample-document-search.json)
through normal plugin review. Search commands require the exact reviewed
`document_search` permission and `commands` contribution, even with no Wasm.
A file copied into the profile cannot automatically activate search. Disable or
uninstall the plugin to revoke execution; changed manifest bytes need review.

```json
{"id":"document-search-demo.all-todo","name":"Select all TODO",
 "output":"select_matches","action":{"op":"find_matches","pattern":"TODO",
 "mode":"literal","scope":"document","select":"all","case_sensitive":true}}
```

- `pattern`: 1–1024 UTF-8 bytes, fixed by reviewed manifest. `mode`: literal
  (escaped) or Rust regex (non-backtracking; bounded compiled automata).
- `scope`: `document`, `selection` (requires a single nonempty contiguous
  selection), or `from_caret` (the remaining suffix).
- `select`: `next` or `all`. Document next starts at the caret or the
  selection end, wrapping inside the document. Selection and suffix next
  start at the scope beginning. Selection matches use real UTF-8 byte
  offsets, including Unicode and CRLF.
- The maximum scanned scope is 256 KiB. More than 2048 nonoverlapping matches,
  zero-width matches, invalid regex, timeout, empty scope, or no match cause
  an explicit error, preserving the previous selection. Results are never
  silently truncated. Repeating select-all on the document preserves the
  same full multi-selection. A contiguous-selection command refuses an
  existing multi-selection.
- The host applies results only to the same tab and document revision.
  Supports read-only buffers and normal declared plugin keyboard shortcuts.
  No edit/undo operation, guest byte/offset callback, file access,
  clipboard use, background callback, or global search is granted.
