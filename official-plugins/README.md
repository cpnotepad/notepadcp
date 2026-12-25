# First-party compatibility plugin candidates

These independently written MIT packages use NotepadCP's portable JSON and
import-free Wasm ABI. They contain no upstream Notepad++ code, DLLs, icons,
or user data. They are not official ports of the upstream projects; the
following public feature descriptions served only as requirements:

| Candidate | Feature reference | Implemented | Not implemented |
|---|---|---|---|
| JSON Tools | [JsonTools](https://github.com/molsonkiko/JsonToolsNppPlugin) (Apache-2.0 upstream) | JSON pretty, compact, recursive stable key sort preserving duplicate keys and exact numeric/escape spellings | JSON tree viewer, path tools, schema, conversion and advanced query features |
| MIME Tools | [Mime tools](https://github.com/npp-plugins/mimetools) (GPL upstream) | UTF-8 Base64, quoted-printable and URL percent encode/decode | SAML decoding, arbitrary binary-file writes, form-specific '+' conversion |
| Text Converter | [Npp Converter](https://github.com/npp-plugins/converter) (GPL upstream) | UTF-8 byte ↔ hexadecimal and unsigned 64-bit decimal/hex/binary/octal conversion | Native conversion panel, INI settings, binary-file writes |
| Text Export Tools | [NppExport](https://github.com/chcg/NPP_ExportPlugin) (upstream license not confirmed; no source reused) | Escaped UTF-8 HTML and Unicode RTF to a **new unsaved document**; source unchanged, use Save As | Syntax-colored WYSIWYG export, native rich clipboard, direct file access |

No license is borrowed from the upstream reference implementations. All
candidate source and generated assets are distributed under this folder's
[MIT license](LICENSE). The Wasm guests are import-free, bounded by the host's
existing memory/fuel/input/output limits, and invoked manually. Invalid input
or exhausted budgets leave the source unchanged.

Build locally with Rust 1.89+ and the installed `wasm32-unknown-unknown`
target:

```sh
python3 official-plugins/build.py
cargo test --locked -p notepadcp-plugins --test official_candidates
```

The generated files in `packages/` can be installed via the editor's local
JSON review action. They are not built-ins, and this folder is not included in
desktop distribution packaging. These **1.0.0 candidates are unpublished**:
publish exact separately-reviewed plugin releases and register their hashes
only after the owner authorizes publication. The companion JSON files in
`metadata/` are generated alongside the packages and may be included with each
tagged public plugin release. They declare candidate compatibility with SDK 1
and the anticipated minimum version 0.3.6. Confirm that minimum against the
first actual compatible editor release before publishing. They do not claim
the old 0.3.5 public binary supports the marketplace/new-document features.
The tagged plugin source must include its MIT license; submit just its public
repository URL to the registry bot.
