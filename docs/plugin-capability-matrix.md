# Plugin capability map: Notepad++ and NotepadCP

This is a feature comparison, not an ABI compatibility promise. An existing DLL
cannot be copied into NotepadCP. A feature the editor implements itself is not
automatically an API available to every plugin.

For all 62 declared first-party package commands, see the [per-command upstream and acceptance matrix](../official-plugins/upstream-command-matrix.md).

Upstream references: the [Notepad++ plugin development manual](https://github.com/notepad-plus-plus/npp-usermanual/blob/master/content/docs/plugins.md),
[plugin communication and notifications](https://github.com/notepad-plus-plus/npp-usermanual/blob/master/content/docs/plugin-communication.md),
[public message identifiers and parameters](https://github.com/notepad-plus-plus/notepad-plus-plus/blob/master/PowerEditor/src/MISC/PluginsManager/Notepad_plus_msgs.h),
[plugin interface](https://github.com/notepad-plus-plus/notepad-plus-plus/blob/master/PowerEditor/src/MISC/PluginsManager/PluginInterface.h),
[Shortcut Mapper](https://github.com/notepad-plus-plus/npp-usermanual/blob/master/content/docs/preferences.md)
and [Scintilla's editor API](https://www.scintilla.org/ScintillaDoc.html). These
describe the comparison targets; their source, native API headers and DLLs are
not linked or distributed.

**Status key:** **Implemented** = callable in this preview; **Partial** =
there is a useful equivalent, but a nontrivial capability is missing;
**Missing** = no general plugin API; **Excluded** = a raw operating-system
mechanism is intentionally not a portable or safe contract. Native display,
clipboard and install smoke tests are distinct from unit/offscreen tests.

| Upstream use case | SDK surface available to independent authors | Status / limits |
|---|---|---|
| Register plugin commands (FuncItem/getFuncsArray); group by plugin | JSON commands under Plugins → publisher-chosen plugin name; stable command IDs and enable/disable lifecycle. An opt-in editor/selection context contribution goes into the dedicated Plugin actions submenu. | **Implemented** for these placements. Arbitrary mutation of another menu, separator or checked host toolbar slot is **excluded**. |
| Supply suggested shortcuts; user remaps them | Per-command default_shortcut; the host resolves conflicts and reserves native chords. The mapper can override, clear, restore and persist; menu hints reflect the effective chord. | **Implemented** for editor-local chords. Not an OS-wide hook; users can deliberately leave a suggested key unbound. |
| Toolbar registration including dark-mode icons | A command may supply one/two self-contained 16×16 masks. A single asset is used for both appearances. Host-tinted keyboard-accessible buttons with overflow run exactly the registered command; no external image reads. | **Implemented**; classic/modern in light/dark and narrow overflow tested through CPUI. Bitmap ink/placement are host controlled, not arbitrary native widgets. |
| Docked/modeless plugin UI, configuration widgets | [Declarative docked panels](plugin-panels.md) provide up to two non-modal sidebars per plugin with a host-owned header, text, up to eight typed fields, and up to six buttons mapped to that same plugin’s declared commands. A declared panel_state command receives only its own validated field snapshot. Users can resize, switch or close the sidebar and keep editing. The JSON tree has a nonmodal dock; source locations are invalidated after document changes. The built-in Converter now has its own nonmodal dock with five synchronized representations; switching documents does not close it. | **Partial**. Tested show/switch, button dispatch, Undo, revocation and removal. No arbitrary widget trees, embedded webpages, floating windows, cross-widget callbacks or panel-layout persistence. |
| Read/edit current document, selection, caret, line/column; transactions | User-invoked pure transforms or import-free Wasm return an undoable selection replacement or a new document. [Scoped context](plugin-document-context.md) separately grants a bounded current line, selection/active document, or path-free metadata for read-only status/new-document output. Changes preserve the editor's undo history. Built-in/first-party JSON tools can use multiple selections and byte locations. | **Partial**. Host internals are not a public arbitrary-range editor. A third party cannot enumerate unrelated open buffers or silently modify read-only files. [Reviewed batch edit plans](plugin-document-edit.md) accept fixed byte ranges or an import-free Wasm plan within one approved source scope, then explicitly preview and apply in one undoable transaction. |
| Find/replace, selections, indications, bookmarks, folds, styling, multiple views | [Reviewed search](plugin-document-search.md) finds/selects bounded literal or regex matches. [Reviewed replacement](plugin-document-replace.md) previews fixed literal replacements and applies one undoable transaction only after foreground confirmation; stale results never apply. Both support current document, selection or from-caret scopes. | **Partial**. No native indicators, arbitrary styling, folds, marker handles, or cross-document search/replace API. |
| Styles, syntax and lexer registration | Themes plus declarative syntax (keywords, line/block comments, quoted strings, simple markup), user language rule import. | **Partial**. No native Lexilla/lexer DLL, injected parser or unrestricted styling callback. |
| Notifications for open, new, activation, save, edit, close | [Lifecycle metadata](plugin-events.md): exact enabled package + explicit session-specific grant, ten category counters and latest category, queried on demand. A separately declared history report includes up to 64 recent subscribed category labels and discarded count. No names, paths, contents or guest execution. | **Partial**. Deterministically coalesced per frame; not lossless, no event veto, per-keystroke callback, per-document identity, arbitrary callback execution, inter-plugin messages or background scripts. |
| Status line, validation/error lists, per-plugin settings | Editor owns display, theme, bindings, approvals and local configuration. Third-party commands can return bounded status. [Typed settings](plugin-settings.md) allow up to eight booleans/enums/small integers per plugin under exact review; the host supplies editing, reset, persistence and upgrade/uninstall handling. First-party tools also have error lists. | **Partial**. Showing first-party statuses is not a general writable status bar or arbitrary config filesystem. |
| Open/save dialog; clipboard; network inputs | [Third-party text export](plugin-file-export.md) can explicitly request a native Save dialog for one new local TXT file from a nonempty selection. A plugin cannot see the chosen path, overwrite files or write by itself. Reviewed JSON import and rich export additionally use user-triggered bounded file/HTTPS and clipboard operations. | **Partial**. [Third-party UTF-8 import](plugin-file-import.md) uses a foreground single-file native picker, explicit exact approval and unlinked local regular TXT, then status or unsaved tab only. [Third-party clipboard text](plugin-clipboard-write.md) is selection-only, shows exactly which plugin requests to write, and requires a second foreground confirmation. Rich clipboard and HTTPS remain first-party only. A plugin ID or checkbox cannot grant native code, background fetching, clipboard read, arbitrary directory traversal, secrets or a process handle. |
| Packages, install/update/uninstall, compatibility | Separate registry + issue review, immutable SHA-pinned versioned JSON, SDK/OS/app compatibility, explicit approval, no auto-update. Embedded plugins can be disabled but neither removed nor shadowed. | **Implemented** for NotepadCP package format; not a Notepad++ Plugins Admin mirror. Online catalog and locally reviewed candidates are different. |
| DLL entry points, window handles, SendMessage, arbitrary native code/process/IPC | No direct ABI. Pure algorithms can be re-implemented in bounded Wasm or data; richer features need explicit safe host contracts. | **Excluded**. Compatibility means a user can accomplish a task, not that arbitrary Win32 calls acquire access on all platforms. |

## Verification entry points

- Full suite: `cargo test --workspace --locked`. Real application tests use
  CPUI's offscreen input/paint/accessibility entry points. No stored customer
  data or live network is necessary.
- Toolbar SDK, rejection and exact approval: `cargo test -p notepadcp-plugins --test toolbar`.
  UI tests in `src/plugin_toolbar.rs` drive mouse, keyboard, skin changes,
  overflow and deactivation.
- Actual context-menu example:
  [context-selection.json](../crates/plugin-sdk/examples/context-selection.json).
  Right-click selected Unicode text and invoke the plugin command, then Undo.
- Four reference plugins: see [command and limits matrix](../official-plugins/README.md).
  For rich clipboard testing on actual desktops use [native smoke checklist](rich-export-smoke.md).

## Next interfaces (not claims of support)

Next gaps include multi-document reviewed edit plans, richer structured panel bindings and layout persistence, optional diagnostic annotations, and additional safe per-invocation I/O. Single-document range edit batches and typed panel inputs are implemented above. Typed plugin settings and reviewed text pickers/clipboard output are already covered above. Each capability needs an
install review, revocation behavior, failure/no-change test and a working
author-facing example. A menu title, successful cross-build or first-party
exception is not completion of a third-party SDK capability.
