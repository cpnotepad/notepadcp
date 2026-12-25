# Plugin capability map: Notepad++ and NotepadCP

This is a feature comparison, not an ABI compatibility promise. An existing DLL
cannot be copied into NotepadCP. A feature the editor implements itself is not
automatically an API available to every plugin.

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
| Docked/modeless plugin UI, configuration widgets | The JSON tree, converter, schema dialogs and rich export are host-owned tools. | **Partial**. Host-native tools can present forms; this alone is not a general-purpose panel layout or arbitrary window/message API for third parties. |
| Read/edit current document, selection, caret, line/column; transactions | User-invoked pure transformations or import-free Wasm receive UTF-8 and return one bounded replacement or new document. Changes preserve the editor's undo history. Built-in/first-party JSON tools can use multiple selections and byte locations. | **Partial**. Host internals are not a public arbitrary-range editor. A third party cannot enumerate unrelated open buffers or silently modify read-only files. |
| Find/replace, selections, indications, bookmarks, folds, styling, multiple views | Editor exposes these to people; packages can contribute basic declarative syntax and paired palettes. | **Partial** for syntax/theme; **missing** for general programmatic search, arbitrary selection/range batches, indicators, folding, bookmarks or split-view/window management. |
| Styles, syntax and lexer registration | Themes plus declarative syntax (keywords, line/block comments, quoted strings, simple markup), user language rule import. | **Partial**. No native Lexilla/lexer DLL, injected parser or unrestricted styling callback. |
| Notifications for open, new, activation, save, edit, close | [Lifecycle metadata](plugin-events.md): exact enabled package + explicit session-specific grant, six category counters and latest category, queried on demand. No names, paths, contents or guest execution. | **Partial**. Deterministically coalesced per frame; not lossless, no event veto, per-keystroke callback, ordering history, inter-plugin messages or background scripts. |
| Status line, validation/error lists, per-plugin settings | Editor owns display, theme, bindings, approvals and local configuration. First-party tools have scoped settings and bounded error lists. | **Partial**. Showing first-party statuses is not a general writable status bar or arbitrary config filesystem. |
| Open/save dialog; clipboard; network inputs | Reviewed JSON import and rich export use user-triggered bounded file/HTTPS, content-type and clipboard operations. | **Partial, first-party only**. A plugin ID or checkbox cannot grant native code, background fetching, clipboard read, arbitrary directory traversal, secrets or a process handle. |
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

Prioritize scoped document/line/selection metadata and verified transactional
edits, host-owned dockable panel descriptors and settings, optional diagnostic
annotations, then safe per-invocation I/O mediation. Each capability needs an
install review, revocation behavior, failure/no-change test and a working
author-facing example. A menu title, successful cross-build or first-party
exception is not completion of a third-party SDK capability.
