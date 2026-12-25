# First-party compatibility plugin candidates

These are independently written MIT implementations. Upstream plugin names identify behavioral references; their binaries, source, artwork and branding are not shipped. A package can declare shortcut suggestions. The editor alone resolves conflicts and saves user changes; suggestions cannot override system or reserved editor shortcuts.

See the [per-command upstream and acceptance matrix](upstream-command-matrix.md) for default shortcuts, actual coverage and remaining gaps.

| Tool | Offline/installation | Implemented commands and surfaces | Boundaries |
|---|---|---|---|
| [JSON Tools](https://github.com/molsonkiko/JsonToolsNppPlugin) | Removable JSON package, version 1.1.0 for compatible NotepadCP 0.3.6; registry publication is separate from the editor release | Selection or document pretty/compact/key sort; syntax, opt-in 800 ms idle validation for active JSON documents up to 128 KiB, nonmodal docked tree, cursor path, explicit snapshot-bound single-node value editing, read-only path/filter queries and selected subtree CSV (comma/tab/semicolon); JSON fragment selection, array sorts, JSONL, JSON→YAML, quoting, INI tree, regex result extraction, schema validation/association/inference/sampling, local file and explicit public HTTPS imports, error history/settings/self-tests | Strict by default; JSONC and bounded JSON5 read modes support nonstandard inputs without changing source bytes; see the parser details below. Formatting and tree-node replacement stay strict so comments are not erased; comment-bearing subtrees must be edited in the text editor. Tree edits validate the replacement, affect only the chosen original byte range, and are one undo step. Bounded resources. Not a drop-in RemesPath/JSON5 plugin; schema retrieval is local, sampling only returns validated results. Historical 1.0.0 does not gain these commands until the reviewed 1.1.0 package is chosen. |
| [MIME Tools](https://github.com/npp-plugins/mimetools) | Built-in | Base64 including padded, LF, per-line and strict variants; quoted-printable; RFC1738/extended/full URL transforms with per-line variants; bounded SAML decode; About | Results must be UTF-8 editor text. Never runs or interprets decoded XML. |
| [Converter](https://github.com/npp-plugins/converter) | Built-in | Text/hex round trip, integer base conversions, nonmodal docked conversion panel, edit/store local config, About | A live, resizable sidebar remains open as you edit or switch documents. Importing the selection is explicit; changing a field never changes the source. Preserves source on error; not a binary-document editor. |
| [Text Export Tools](https://github.com/chcg/NPP_ExportPlugin) | Built-in | Highlighted HTML/RTF file export plus HTML, RTF, or all clipboard formats alongside plain text; original new-document exports remain | Selection or whole document. Existing targets need explicit overwrite confirmation; stale targets and source aliases are refused. Platform clipboard support depends on the desktop's advertised capability; unsupported formats fail visibly rather than claiming successful rich copy. |

### Read-only JSON tree query subset

The native source-selector is RemesPath-inspired, not its full interpreter. It
returns existing source nodes (including duplicate JSON keys). A separate bounded aggregate mode produces JSON without source offsets or edit handles. Examples use the [published syntax reference](https://github.com/molsonkiko/JsonToolsNppPlugin/blob/main/docs/RemesPath.md):

- `@.items[-1]`, `@.items[1:5:2]`, `@.items[::-1]` and `@.items[0,2:4,-1]` select
  signed indices, Python-style slices and combined index selectors.
- ``@[id,`display name`]`` selects multiple object fields. `@.*`, `@[*]` select
  immediate children; `@..id` selects descendant keys and `@..*` descendant
  scalar values. `@![a,b]` excludes named keys or array selectors.
- `@[@.active & @.score >= 10].name` filters existing items.
  Scalar comparisons support `== != < <= > >=` with JSON values and
  backtick strings. Boolean-only references match explicit booleans;
  single `&` (and) and `|` (or) combine up to eight conditions.
  Rust-regex string matching is available as ``@[@.name =~ g`^A`]``.
  Duplicate field occurrences are individually evaluated; a matching
  occurrence satisfies that clause.
- `@[:]{@.id,@.name}` projects only references to existing values; no new
  record or array is produced. Overlapping selectors deduplicate the same
  node index while retaining distinct duplicate-key occurrences. The viewer
  displays source-order tree locations, not a synthesized query result.

A single-argument aggregate accepts one original container addressed by `@` or a direct key/index path: `len`, `keys`, `items`, `enumerate`, one-level `flatten`, `min`, `max`, or `sum`. Try `sum(@.prices)` and **Open result in new tab**. Computed values cannot be located or edited as source nodes. Duplicate written pairs count individually. Item values preserve source token spellings. Min/max compare exact decimal magnitudes; sum supports up to 1024 significant digits per term and scales −1024 through 1024. No implicit data source. Five more read-only operations handle bounded sorting and grouping: `sorted(@.scores,true)`, `sort_by(@.rows,name)`, `min_by(@.rows,price)`, `max_by(@.rows,price)` and `group_by(@.rows,category)`. Literal fields or integer indexes are supported, and grouping accepts at most four keys. Sorting is stable; duplicate selector names, ambiguous records, mixed incomparable types and excessive work are rejected. No user-supplied callback runs.

A separate read-only expression subset composes these functions, exact scalar
arithmetic/comparison, boolean or signed-64-bit bitwise operators, grouping
parentheses, quoted/backtick strings, JSON literals (the upstream j-backtick
notation), and nested bracket arrays / brace objects. For example:
`sum(@.prices) / 2`, `@.price * (1 + 0.2)`,
`{"count":len(@.rows),"values":[1,2]}` and `len(flatten([[1,2],3]))`.
An expression path must resolve to exactly one existing node; missing and
duplicate paths fail explicitly. Direct source selectors still locate
original nodes instead of creating expression results. Computed values never
inherit source locations. Nested grouping functions take literal quoted field names or indexes, not callbacks.
Arithmetic is exact within 256 significant digits and decimal scales ±256;
division requires an exactly representable decimal, powers have nonnegative
integer exponents up to 64, and unsupported types, excessive work and
non-finite results fail explicitly. This subset does not implement automatic
vectorization, string multiplication, regex-valued expressions, arbitrary
projection expressions, variable declarations, or the full upstream function
catalog. It accepts bounded JSON-style array/object construction as a local
extension. Nested aggregates share a 32 MiB accounted work budget; direct legacy call failures are terminal and duplicate ancestors are rejected.
Expressions permit at most 4 KiB, 256 expression parse calls, depth 48,
1 MiB output and 4 MiB cumulative output/lookup work.

Queries are limited to 4 KiB, 16 steps, 32 combined selectors, eight filter
clauses and 2,048 result nodes, with up to 250,000 accounted traversal steps,
8 MiB source/path comparison bytes, and 8 MiB combined regex-pattern/input
work units (1 KiB maximum pattern). Zero-step slices, arbitrary functions, computed/renamed
projections, assignment and generic script execution are not
supported. JSONC source byte positions stay mapped to the original text;
node editing separately requires a strict replacement and refuses a
comment-bearing subtree.

### JSON5 read mode

The default remains strict JSON; the Settings reader selector also offers the
existing JSONC mode and an explicit JSON5 read mode. This independent bounded
reader follows the [JSON5 1.0 specification](https://spec.json5.org/) for
single/double-quoted strings and escapes, identifier keys (including Unicode
categories and Unicode escapes), line/block comments, trailing commas, signed
decimal/hex numbers and leading/trailing decimal points. Original byte offsets,
duplicate keys and non-finite tokens such as Infinity and NaN are preserved.
The parser reports source-positioned errors rather than attempting recovery.

This is not a claim of every upstream JsonTools permissive parser behavior
or official full-suite JSON5 conformance. Identifier categories follow current
Unicode tables rather than historical ES5.1 tables; raw NUL and lone UTF-16
surrogates are explicitly rejected by this UTF-8 reader. Tree size, depth and
total expanded path/label text are bounded. There is no parsing of Python
literals, missing delimiters or executable JavaScript.

Finite JSON5 inputs may be queried through an internal strict representation
only if every value fits the existing strict parser and every original source
node maps one-to-one. Non-finite values are shown in the tree but explicitly
block that semantic query view; nothing is silently substituted with zero or
null. Formatting, sort, conversion/export and schema operations require strict
JSON instead of deleting comments or silently converting JSON5. Single-node
replacement still requires a strict original target and strict replacement;
a strict leaf within a JSON5 document can be changed, but non-strict or
comment-bearing subtrees must be edited explicitly in the text editor.
Automatic syntax checking remains opt-in and restricted to active JSON-family
syntax modes, with the selected reader setting; no source bytes change.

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

Array sorting and JSON Lines conversions preserve original value lexemes: duplicate members, string escapes and high-precision numbers are not round-tripped through a map or float. Sorting by a duplicated sort-key field is ambiguous and is refused before editing.

JSON Tools stays independently installable and removable. Its local candidate
under `packages/` is not a change to the published 1.0.0 release. Do not
publish or register a new package without explicit maintainer approval.
