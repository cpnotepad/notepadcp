# Port a Notepad++ command plugin to NotepadCP

The [Notepad++ plugin developer guide](https://npp-user-manual.org/docs/plugins/#how-to-develop-a-plugin)
and [communication reference](https://npp-user-manual.org/docs/plugin-communication/)
describe a Windows DLL, a function array and window-message callbacks. NotepadCP
offers a portable, capability-scoped alternative, not the DLL ABI. See the
[verified capability and gap matrix](plugin-capability-matrix.md). Keep the original license and port the algorithm rather than carrying over
the HWND, Scintilla and Win32 glue.

| Notepad++ concept | NotepadCP equivalent |
|---|---|
| DLL name / getName | Manifest id and name. Use a stable lowercase prefix. |
| getFuncsArray / FuncItem | commands array: stable command id, display name and guest export. |
| GetCurrentScintilla / SCI_GETSELTEXT | The current selection is passed as UTF-8 on explicit invocation. Request [document_context](plugin-document-context.md) for a bounded current line or path-free caret metadata; no window handle is granted. |
| SCI_REPLACESEL | Return UTF-8 replacement bytes. Application applies them as one undoable edit. |
| ShortcutKey | Declare default suggestions and keep command IDs stable; the host lets users override, clear and restore them. A guest cannot claim or intercept system hotkeys. |
| setInfo, beNotified, messageProc, NPPN_READY | Explicit session grants allow on-demand [metadata-only counts and bounded category history](plugin-events.md), not callbacks. A new guest is created for each invocation. There is no initialization callback, persistent guest state or background execution. |
| Docking windows and general native APIs | Use [bounded declarative sidebars](plugin-panels.md). Arbitrary child windows, COM / Win32, global preferences, background file/network access are not portable SDK APIs. |
| Plugin configuration | [plugin_settings](plugin-settings.md) is reviewed, bounded and package-specific; settings are not shared arbitrary files. |
| SCI replacement tasks | [document_replace](plugin-document-replace.md) previews reviewed literal replacements against bounded source matches and requires a separate confirmation. [document_edit](plugin-document-edit.md) separately accepts reviewed literal or import-free Wasm JSON byte-range plans within one source scope; host previews, rechecks and applies one undo transaction. No direct guest mutation or implicit file writes. |
| SCI search/selection tasks | [document_search](plugin-document-search.md) lets a host-executed, explicitly requested literal or regex scan set safe next/all selections. It does not return editor buffers or selection offsets to guests. |
| Explicit export of selected text | Request [file_export](plugin-file-export.md). Only a user-chosen new local TXT file is allowed; the plugin cannot choose the path or replace a file. |
| Lexilla lexer provider | Use declarative lexical rules for supported keywords, comments and strings. Native lexers are not loaded. |
| Plugins Admin | Reviewed JSON marketplace plus local install, enable, disable, explicit updates and uninstall. No DLL loading or automatic install/update. |

Use data for themes, syntax rules and fixed text transformations. Wasm is
optional for a custom transformation. Compatible contributions can live in one manifest with exact corresponding permissions; sensitive capabilities have explicit exclusions. If a popular theme or
highlighter should also work without Wasm review, publish it as a separate
data-only plugin from the [template](https://github.com/cpnotepad/plugin-template).

## Build and install the Rust sample

From the editor workspace, install the `wasm32-unknown-unknown` Rust target.
Use POSIX shell, or set the equivalent variables in PowerShell.

```sh
rustup target add wasm32-unknown-unknown
RUSTFLAGS='-C panic=abort -C link-arg=-zstack-size=65536' \
  cargo build --locked --release -p notepadcp-plugin-sdk \
  --target wasm32-unknown-unknown --example sample_upper
python3 crates/plugin-sdk/package.py \
  target/wasm32-unknown-unknown/release/examples/sample_upper.wasm sample-wasm.json
```

A known-good copy is at `crates/plugin-sdk/examples/sample-wasm.json`. In
NotepadCP, open Plugins Admin, choose **Install JSON manifest**, and select that
file. Select `hello 世界 🙂`, then invoke **Uppercase ASCII** from Plugins.
Expected output: `HELLO 世界 🙂`. Undo restores the original text in a single
step. Disable the plugin and check the command disappears. Restart, enable, and
verify again. Local JSON replacements of installed non-built-in plugins and marketplace updates require an explicit review of the exact bytes and old version. Local downgrade and same-version differences require separately labeled confirmation. Identical bytes are not reinstalled; stale or failed review keeps the previous manifest and compatible settings.

## Submit to the plugin marketplace

Publish a stable GitHub Release containing the JSON manifest, with a tagged
public source repository and its license. Prefix the plugin ID with your
lowercase GitHub login and a hyphen. Include a companion
`<plugin-id>.marketplace.json` release asset (or root
`notepadcp-marketplace.json` at the tagged commit) declaring verified SDK,
minimum editor version and supported platforms. See the
[registry documentation](https://github.com/cpnotepad/plugin-registry#submit-or-update-a-plugin)
for the small metadata schema. Do not add a self-claimed verified badge.
Submit the repository URL via its Submit a plugin Issue Form; select a tag or
filename only when necessary. The bot reads the release and prepares the
review; registry owner approval is required before the version can enter the catalog.

## ABI and manifest

Package a binary Wasm version 1 module as hex in the JSON field `wasm_hex`.
Export `memory`, `ncp_buffer() -> i32` and `ncp_capacity() -> i32`. A command
export takes the input byte count (i32) and returns the output byte count (i32).
The host calls the buffer accessors, copies UTF-8 bytes into that buffer, calls
the command and validates the new UTF-8 bytes in the same buffer. Negative
return values decline the change; return zero to delete the selection. Empty
selection passes length zero, so an explicitly invoked command may insert text.

Use the checked-in SDK sample to get the exported names and signatures correct.
For C or C++, use a freestanding wasm32 compiler configuration without WASI or
the native Windows headers; implement the same memory and typed exports. No
additional ABI or runtime is granted to another source language.

Use `format: "notepadcp-plugin"` and include `"commands"` in `permissions`.
The manifest may have up to 32 commands. At least one declared Wasm action must name a valid export to include a module; use `{"op":"wasm","export":"upper_ascii"}` for ordinary text transforms or the separate reviewed `wasm_edit_ranges` action for edit plans. See the
[plugin format](plugins.md) for allowable combinations, IDs and file limits.
No guest resolves external files, archives or URLs itself. Explicit host-owned I/O is available only through its reviewed capability. The market client separately downloads only approved single-file manifests.

The host accepts only import-free modules without a start function. Limits:
64 KiB binary, 256 KiB manifest, 2 MiB guest linear memory, 1,024 table entries,
8 million interpreter fuel units, 256 KiB input, 1 MiB output. Fuel counts
interpreter work, not milliseconds. The module receives no filesystem, network,
clock, other buffers, system APIs, host calls or persistent storage. Malformed
manifests, imports, start functions, and invalid export types are rejected
at install. Loading a file from the plugin folder does not authorize its code.
Approval is for the exact BLAKE3 fingerprint, not merely a plugin ID or version.
Changed bytes, including formatting, disable all its contributions pending a
new review. A trap, exhausted budget, invalid memory range or invalid UTF-8
cannot replace the selection. Only explicit invocation runs a command.

Run `cargo test --locked -p notepadcp-plugins --test portable` for the Rust
sample and boundary tests. If an existing plugin depends on unsupported host
features, document that gap instead of adding hidden privileges.
