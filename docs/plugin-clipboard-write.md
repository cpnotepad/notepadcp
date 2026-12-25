# Explicit plugin clipboard text output

The clipboard_write permission lets a pure selection command propose text for
the system clipboard. It does not expose clipboard reading, monitoring, a
clipboard object, filesystem access or other host APIs.

    {
      "format": "notepadcp-plugin",
      "id": "clipboard-example",
      "name": "Clipboard example",
      "version": "1.0.0",
      "permissions": ["commands", "clipboard_write"],
      "commands": [{
        "id": "clipboard-example.copy",
        "name": "Copy uppercase selection",
        "output": "copy_text",
        "action": {"op": "uppercase"}
      }]
    }

The host requires separate approval of the exact manifest fingerprint,
including pure declarative commands. Only an explicitly invoked foreground
command receiving one nonempty contiguous selection (up to 256 KiB, no NUL)
can prepare a preview; read-only documents are allowed. The output must be
nonempty UTF-8, no NUL, and at most 1 MiB. The review dialog shows the plugin
name/ID, character/byte counts, escaped short result preview and a warning
that system clipboard history can sync across devices. Nothing is written
until a separate **Copy to system clipboard** confirmation.

Changing the source selection, tab, revision, content epoch, approval or
plugin enablement invalidates the pending confirmation. Cancelling or
invalidating it does not modify the source or issue a clipboard request.
Copy commands cannot run while recording macros. The clipboard write is
queued via the existing native CPUI adapter; the editor reports a request,
not guaranteed OS delivery.

The capability cannot coexist in a package with file import/export,
document context/search/replace, plugin settings, events or panels.
All commands within a clipboard-writing package must be selection-only
copy_text commands. This prevents the generic whole-document JSON and
new-document command paths from bypassing the same selection boundary.
Inert syntax/theme data may coexist.
No clipboard read, listener, automatic event output or arbitrary code
execution is granted. Isolated Wasm is subject to the same constraints.
