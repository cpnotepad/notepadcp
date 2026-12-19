# Preferences alignment

Reference: [official Notepad++ Preferences manual](https://npp-user-manual.org/docs/preferences/) and its [source](https://github.com/notepad-plus-plus/npp-usermanual/blob/master/content/docs/preferences.md). Controls shown in NotepadCP are implemented, not placeholders. Option names below describe behavior independently rather than duplicating the upstream documentation.

| Official section | Implemented | Deferred or distinct |
|---|---|---|
| General | Interface language, status bar, full path in title, menu visibility with F10 temporary reveal, optional menu-bar quick actions | More translations, bare Alt menu reveal, document list options and Windows-specific options |
| Toolbar | Visibility, independent light/dark size and classic/outline icons, an optional extra command set and accessible overflow | Custom color, per-button ordering and arbitrary layouts |
| Tab Bar | Top, bottom and rotated left rails; wrapping; independent split-view bars; small tabs; alternate status symbols; active indicator and inactive tint; pin and close visibility; drag lock, keyboard reordering, label limits, and optional last-document exit | Wrapping is capped to retain an editor viewport. Appearance controls are independently saved per light/dark mode; placement and behavior are shared |
| Editing / Editing 1 | Font size and spacing, editor already supports multi-editing | General virtual space |
| Editing 2 | Wrapping with default, aligned, or indented continuation; current-line background or adjustable frame; 0–3 px carets or grapheme-width blocks; steady/blinking caret; optional keep selection on right-click, scroll beyond the last visual row, and line copy/cut without a selection | Selected-text drag settings |
| Dark Mode | System-following or explicit mode; independent light/dark theme families and toolbar/tab appearance | Notepad++ color presets and Win32 rendering options are not exact equivalents |
| Margins/Border/Edge | Line numbers, whitespace and indentation guides, optional bookmark/fold margins and a visual-column ruler | Multiple rulers and policy-based edge shading |
| New Document | Default line endings, encoding and syntax mode; optional blank startup tab and first-line untitled labels | Opened ANSI-to-UTF-8 policy and fallback language for unknown opened files |
| Default Directory | Current document/workspace, last successful open/save folder or existing configured absolute path | No working-directory side effects |
| Recent Files History | Bounded size, 0 disables, filename/full path, inline or submenu placement, label length and clear history | History tracks open/save actions, rather than exclusively closed files |
| File Association | Not changed by the app or installer | OS settings integration; Windows and Linux/macOS associations differ |
| Language | New-document syntax, file detection, per-document selection, editable local syntax rules and keywords | Hiding/reordering built-ins and direct Notepad++ UDL XML import |
| Indentation | Global defaults and per-language inheritance/overrides (including Plain Text and installed syntax plugins) for tab size, literal tabs/spaces, and basic auto-indent | Advanced syntax-sensitive auto-indent; indentation-specific Backspace |
| Highlighting | Selected-word and current-line highlighting | Additional search styles and highlight-across-both-views behavior |
| Print | Choice of initial selected-text scope; existing confirmation can override | Print colors, headers/footers, margins and platform-specific controls |
| Searching | Initial case, whole words, wrapping and recursion; current search flags remain independently editable | Search history lists and all upstream selection-fill switches |
| Backup | Restore session, configurable periodic snapshot interval, and default-on recovery of unsaved drafts on app exit | Ordinary tab close still confirms; no save-time copy/version policy or arbitrary backup paths |
| Auto-Completion | Toggle automatic suggestions and minimum prefix; explicit completion, syntax terms and document words; five matching pairs, three Unicode custom pairs, and optional basic HTML/XML tag closure | Function signatures, separate source modes, and auto-pairing at multiple carets |
| Multi-Instance and Date | Existing standalone processes; explicit session mode; UTC timestamp command | Instance policies and date format customization |
| Delimiter | Existing normal word selection | Custom delimiters and custom word-character rules |
| Performance | Fixed bounds on highlights/search, CPU renderer, and default-on minimized-window cache trimming without discarding documents or undo | No configurable large-file threshold; old Wayland compositors can lack minimize/suspend notification |
| Cloud & Link | None | No cloud configuration sync or live-URL hotlink options |
| Search Engine | None | No automatic external browser search |
| MISC. | File Status Auto-Detection for the active file/all open files/off, prompt or silent reload for clean documents, optional move to end | Change history, tray and platform-specific settings |
| Style Configurator | Existing theme and lexer palette selection; JSON theme authoring | Full per-language/per-token live style editor and XML compatibility |
| Shortcut Mapper | Existing command keyboard mapper with conflict detection | Additional key-per-command, legacy XML, macro/plugin-specific remapping unless implemented separately |
| Other toggles and settings | View commands for independent spaces/tabs and end-of-line symbols (badge or plain text), guides, wrapping, zoom, panels, toolbar/status and line numbers | Custom symbol colors, context menu XML and advanced configuration-file compatibility |

Document Switcher (Miscellaneous) supports Ctrl+Tab preview and release-to-activate, optional MRU sorting/close selection, and two views. Right-click plus wheel remains unsupported.

Preferences use the application profile. When no new-document line ending is chosen, Windows uses CRLF and macOS/Linux use LF. Recent histories are trimmed to the configured limit. An invalid configured folder falls back to the active document/workspace without creating directories.
