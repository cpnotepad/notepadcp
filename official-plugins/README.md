# First-party compatibility plugin candidates

These are independently written MIT implementations. Upstream plugin names identify behavioral references; their binaries, source, artwork and branding are not shipped. A package can declare shortcut suggestions. The editor alone resolves conflicts and saves user changes; suggestions cannot override system or reserved editor shortcuts.

| Tool | Offline/installation | Implemented commands and surfaces | Boundaries |
|---|---|---|---|
| [JSON Tools](https://github.com/molsonkiko/JsonToolsNppPlugin) | Removable market package (local candidate 1.1.0; published 1.0.0 remains unchanged) | Selection or document pretty/compact/key sort; syntax, opt-in 800 ms idle validation for active JSON documents up to 128 KiB, tree and cursor path, read-only path/filter queries and selected subtree CSV (comma/tab/semicolon); JSON fragment selection, array sorts, JSONL, JSON→YAML, quoting, INI tree, regex result extraction, schema validation/association/inference/sampling, local file and explicit public HTTPS imports, error history/settings/self-tests | Strict by default; an opt-in JSONC read mode understands comments and trailing commas without changing original bytes. Formatting stays strict so comments are not erased. Bounded resources. Not a drop-in RemesPath/JSON5 plugin; schema retrieval is local, sampling only returns validated results. Historical 1.0.0 does not gain the new host commands until the matching candidate is chosen. |
| [MIME Tools](https://github.com/npp-plugins/mimetools) | Built-in | Base64 including padded, LF, per-line and strict variants; quoted-printable; RFC1738/extended/full URL transforms with per-line variants; bounded SAML decode; About | Results must be UTF-8 editor text. Never runs or interprets decoded XML. |
| [Converter](https://github.com/npp-plugins/converter) | Built-in | Text/hex round trip, integer base conversions, live conversion panel, edit/store local config, About | Modal rather than docked. Preserves source on error; not a binary-document editor. |
| [Text Export Tools](https://github.com/chcg/NPP_ExportPlugin) | Built-in | Highlighted HTML/RTF file export plus HTML, RTF, or all clipboard formats alongside plain text; original new-document exports remain | Selection or whole document. Existing targets need explicit overwrite confirmation; stale targets and source aliases are refused. Platform clipboard support depends on the desktop's advertised capability; unsupported formats fail visibly rather than claiming successful rich copy. |

Host-native contributions are pinned to the exact first-party package bytes: neither an ID, matching display name nor an arbitrary downloaded manifest conveys file, network or clipboard access. Network import is a user-invoked HTTPS GET; no free-form headers, credentials, redirects or private destinations. Tree/schema/regex/encoding tools never run third-party plugin scripts.

Build locally with Rust 1.89+ and the installed `wasm32-unknown-unknown`
target:

```sh
python3 official-plugins/build.py
cargo test --locked -p notepadcp-plugins --test official_candidates
```

The MIME Tools, Text Converter, and Text Export Tools manifests in
`crates/plugins/bundled/` are embedded into the application on every target.
They can be disabled, but cannot be removed or shadowed by downloaded
packages; upgrading the editor upgrades these three tools. They need no
runtime network access or registry metadata.

JSON Tools stays independently installable and removable. Its local candidate
under `packages/` is not a change to the published 1.0.0 release. Do not
publish or register a new package without explicit maintainer approval.
