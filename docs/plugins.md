# Plugin API v1

A plugin is one UTF-8 JSON file. No executable code, network access, remote URLs, external resources or additional files are supported. The host loads a local file; manifests cannot access the filesystem or other host capabilities. Plugins do not update automatically.

- **Core Themes**: protected Classic and Modern palettes.
- **NotepadCP Themes**: Solarized Dusk.
- **NotepadCP Syntax**: C/C++, Rust, Python, JavaScript/TypeScript, Java, C#, HTML/XML, Markdown, JSON/JSONC, SQL, CSS, Go, shell, PowerShell, YAML, TOML and INI.
- **NotepadCP Text Tools**: local selection transforms and snippets.
- Official manifests are embedded in the binary. JSON copies in the distribution are reference examples; byte-identical copies are skipped.

Install a local JSON file from the editor's Plugins pane. Enable/disable there, or uninstall a user plugin. Select an active palette or use automatic/manual language selection. To update a user plugin, uninstall the previous version and install the new file; installation never overwrites a file.

## Manifest fields

Required: api_version (integer 1), id, name, version, and permissions (array containing only "themes", "syntax" and/or "commands" for nonempty contributions). Name and version are display strings up to 100 bytes. Plugin, theme and language IDs are at most 64 ASCII bytes starting with a lowercase letter and containing lowercase letters, digits, periods, underscores and hyphens. Theme/language IDs must be globally unique; use a project prefix. Extensions are lowercase and without dots. Overlaps in extensions resolve by lexicographic plugin ID; manual language selection can override autodetection.

The optional themes array contains objects with id and name plus these required fields: background, foreground, selection, gutter_background, gutter_foreground, caret, keyword, comment, string, number, markup, accent. Colors are decimal integers between 0 and 16777215 (RGB 0xRRGGBB; hex literals are not valid JSON). Provide legible contrast against the editor background and selection.

The optional languages array contains objects with id and extensions. Optional keys: keywords (array), case_insensitive (boolean, ASCII folding), line_comments (array of delimiters), block_comments (array of [open, close] pairs), quotes (array of delimiters), markup (angle tag coloring), markdown (heading/fence markers). Nonempty delimiters contain no whitespace and are limited to 16 bytes. The lexer does not handle language injection, nested comments, interpolation, full Markdown parsing or arbitrary regexes. Quoted spans understand backslash escaping. Highlight ranges are sorted, nonoverlapping UTF-8 byte ranges.

The engine rejects unknown fields, unsupported permissions, malformed/oversized files, symlink manifests and duplicate IDs. Limits: 256 KiB per manifest, 64 registered manifests including protected defaults, 32 palettes and 64 language definitions per file, inspection of up to 256 directory entries, and up to 100,000 highlight ranges per document. A document over 2 MiB gets no highlighting (not an editor document-size limit). No archives are extracted.

## Rust integration

Construct PluginManager::new() and call load_dir(&Path) for the user installation directory (process/report its recoverable errors). Use themes() / theme(id) for palettes, languages() / detect_language(path) for syntax selection, and highlight(path, text) or highlight_language(id, text) for spans. install(source, dir) copies one validated manifest, and uninstall(id) removes a loaded user manifest. Apply any persisted disabled IDs with set_enabled() after loading; the registry is in-memory. Fall back to Classic or Modern when a selected theme is disabled.

## Text commands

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
