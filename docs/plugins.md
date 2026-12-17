# Local plugin API

Each plugin is one UTF-8 JSON file. **API v1** is declarative only: palettes, lexical definitions and fixed text actions. **API v2** supports explicitly launched, import-free Wasm selection commands; see the [v2 SDK and porting guide](plugin-porting.md). Neither API grants file, network, process or remote resource access. Plugins do not update automatically.

- **Core Themes**: protected Classic and Modern families, each with light and dark variants.
- **NotepadCP Themes**: Solarized, with both appearances.
- **NotepadCP Syntax**: C/C++, Rust, Python, JavaScript/TypeScript, Java, C#, HTML/XML, Markdown, JSON/JSONC, SQL, CSS, Go, shell, PowerShell, YAML, TOML and INI.
- **NotepadCP Text Tools**: local selection transforms and snippets.
- Official manifests are embedded in the binary. JSON copies in the distribution are reference examples; byte-identical copies are skipped.

Install a local JSON file from the editor's Plugins pane and confirm the capability review. API v2 is linked to the exact BLAKE3 digest; a module copied into the plugin directory or changed after approval remains inactive until reviewed. Enable/disable there, or uninstall a user plugin. Select an active palette or use automatic/manual language selection. To update a user plugin, uninstall the previous version and install the new file; installation never overwrites a file.

## Declarative v1 manifest fields

Required: api_version (integer 1), id, name, version, and permissions (array containing only "themes", "syntax" and/or "commands" for nonempty contributions). Name and version are display strings up to 100 bytes. Plugin, theme and language IDs are at most 64 ASCII bytes starting with a lowercase letter and containing lowercase letters, digits, periods, underscores and hyphens. Theme/language IDs must be globally unique; use a project prefix. Extensions are lowercase and without dots. Overlaps in extensions resolve by lexicographic plugin ID; manual language selection can override autodetection.

A v1 theme may contain id and name and one palette (the original flat format) or id, name, and two nested palettes called light and dark. The 0.2.0 editor understands both; the 0.1.0 editor accepts only the original flat format. Each palette requires these twelve fields: background, foreground, selection, gutter_background, gutter_foreground, caret, keyword, comment, string, number, markup, accent. Colors are decimal integers between 0 and 16777215 (RGB 0xRRGGBB; hex literals are not valid JSON). Provide legible contrast against the editor background and selection. A flat palette is available only in its native appearance; a paired theme is available in both. Paired light and dark backgrounds must match their appearance.

The optional languages array contains objects with id and extensions. Optional keys: keywords (array), case_insensitive (boolean, ASCII folding), line_comments (array of delimiters), block_comments (array of [open, close] pairs), quotes (array of delimiters), markup (angle tag coloring), markdown (heading/fence markers). Nonempty delimiters contain no whitespace and are limited to 16 bytes. The lexer does not handle language injection, nested comments, interpolation, full Markdown parsing or arbitrary regexes. Quoted spans understand backslash escaping. Highlight ranges are sorted, nonoverlapping UTF-8 byte ranges.

The engine rejects unknown fields, unsupported permissions, malformed/oversized files, symlink manifests and duplicate IDs. Limits: 256 KiB per manifest, 64 registered manifests including protected defaults, 32 palettes and 64 language definitions per file, inspection of up to 256 directory entries, and up to 100,000 highlight ranges per document. A document over 2 MiB gets no highlighting (not an editor document-size limit). No archives are extracted.

## Rust integration

Construct PluginManager::new() and call load_dir(&Path) for the user installation directory (process/report its recoverable errors). Use themes() / theme(id) for palettes, languages() / detect_language(path) for syntax selection, and highlight(path, text) or highlight_language(id, text) for spans. Call prepare_install(source) and present its PluginInfo; call install_prepared only after the user approves to commit the reviewed bytes. On startup, call approve_existing for exact v2 fingerprints and then set_enabled for approved plugins not explicitly disabled. uninstall(id) removes an installed manifest. Fall back to Classic or Modern when a selected theme is disabled.

## Declarative v1 text commands

The optional `commands` array requires the `commands` permission. As with themes and syntax, permissions must match the nonempty contributions exactly. The permission means “may transform the current selection when explicitly invoked,” not general access to the open document or the OS. NotepadCP Text Tools is a bundled, disableable demonstration plugin.

Each command contains an `id` (globally unique with the same format as language IDs), a `name`, and an `action` object. Up to 32 commands may appear in one manifest. The action `op` must be one of:

- `wrap`: literal `before` and `after` strings (16 KiB combined), e.g. `{"op":"wrap","before":"**","after":"**"}`.
- `insert_snippet`: literal `text` up to 16 KiB. The result replaces a selection or inserts at the caret if nothing is selected.
- `uppercase`, `lowercase`, `title_case`: Unicode letter case transformations; title case is a simple text transformation, not language-specific typography.
- `number_lines`: an optional integer `start` from 0 to 999999 (default 1).
- `sort_lines`: bytewise lexical ordering with optional `descending` (default false).
- `dedupe_lines`: keeps the first instance of each identical line.
- `json_pretty`, `json_compact`: validate a single strict JSON value and change only whitespace outside strings, keeping keys, numeric literals and string escapes unchanged.

Selections are limited to 256 KiB, results to 1 MiB and line transforms to 32,768 lines. Commands cannot execute arbitrary code, evaluate templates, access other documents, run external programs, follow links, or perform filesystem/network I/O. `PluginManager::commands()` lists IDs and names of enabled commands. Call `run_command(id, selection)` with only the selected text and apply the returned string as a single undoable edit; on error leave the document unchanged. Disabled commands are neither listed nor runnable.
