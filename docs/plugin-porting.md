# Port a Notepad++ command plugin to NotepadCP

The [Notepad++ plugin developer guide](https://npp-user-manual.org/docs/plugins/#how-to-develop-a-plugin)
and [communication reference](https://npp-user-manual.org/docs/plugin-communication/)
describe a Windows DLL, a function array and window-message callbacks. NotepadCP
API v2 provides a portable replacement for **selection commands**, not the DLL
ABI. Keep the original license and port the algorithm rather than carrying over
the HWND, Scintilla and Win32 glue.

| Notepad++ concept | NotepadCP equivalent |
|---|---|
| DLL name / getName | Manifest id and name. Use a stable lowercase prefix. |
| getFuncsArray / FuncItem | commands array: stable command id, display name and guest export. |
| GetCurrentScintilla / SCI_GETSELTEXT | The current selection is passed as UTF-8 bytes when the user invokes a command. No window handle is granted. |
| SCI_REPLACESEL | Return UTF-8 replacement bytes. Application applies them as one undoable edit. |
| ShortcutKey | Users choose shortcuts in the host; keep command IDs stable between versions. A guest cannot claim or intercept system hotkeys. |
| setInfo, beNotified, messageProc, NPPN_READY | No callbacks in v2. A new guest is created for each invocation. There is no initialization callback, persistent guest state or background execution. |
| Docking windows, settings, COM / Win32, file and network APIs | No portable equivalent in v2. Port the pure transformation first. |
| Lexilla lexer provider | Prefer API v1 declarative lexical rules for supported keywords, comments and strings. API v2 does not load native lexers. |
| Plugins Admin | Install, enable, disable and uninstall a local JSON. No online marketplace, DLL installation or automatic updating. |

Do not use API v2 for a theme or simple text transform that works with API v1.
Modules in v2 cannot compose multiple capabilities; ship a separate v1 manifest
with a distinct id for theme or highlighting contributions.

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
verify again. To update an installed plugin, uninstall it before installing a
new revision with the same stable IDs.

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

API version is integer 2. Keep `permissions: ["commands"]`, at least one
command and at most 32. Each command's action is
`{"op":"wasm","export":"upper_ascii"}`. A Wasm manifest is a single file; external
paths, archives and URLs are not resolved. IDs use v1's lowercase ASCII rules.
Names and version strings are nonempty and limited to 100 UTF-8 bytes.

The host accepts only import-free modules without a start function. Limits:
64 KiB binary, 256 KiB manifest, 2 MiB guest linear memory, 1,024 table entries,
8 million interpreter fuel units, 256 KiB input, 1 MiB output. Fuel counts
interpreter work, not milliseconds. The module receives no filesystem, network,
clock, other buffers, system APIs, host calls or persistent storage. Malformed
manifests, imports, start functions, and invalid export types are rejected
at install. Loading a file from the plugin folder does not authorize its code.
A stored review authorizes the exact BLAKE3 fingerprint, not merely a plugin
ID or version. Changed bytes, including changed formatting, require a new
review before that version can run. Traps, exhaustion, invalid memory ranges
and invalid UTF-8 result
in an error without replacement. A user must explicitly invoke each command.

Run `cargo test --locked -p notepadcp-plugins --test portable` for the Rust
sample and boundary tests. If an existing plugin depends on unsupported host
features, document that gap instead of adding hidden privileges.
