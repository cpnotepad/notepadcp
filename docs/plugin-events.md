# Plugin lifecycle metadata API (session-only)

A plugin may declare a bounded set of document lifecycle event categories. It must
request the exact `events` permission and use the additional `commands`
permission for a report command. Example:

```json
{
  "format": "notepadcp-plugin",
  "id": "lifecycle-counter",
  "name": "Lifecycle counter",
  "version": "1.0.0",
  "permissions": ["commands", "events"],
  "events": ["document_new", "document_opened", "document_activated",
             "document_saved", "document_changed", "document_closed"],
  "commands": [
    {"id": "lifecycle-counter.report", "name": "Show event counts",
     "output": "new_document", "action": {"op": "report_event_summary"}}
  ]
}
```

Install/review and enable the manifest in the normal plugin manager. Under
Plugins, open **Lifecycle metadata permission (session only)** and explicitly
allow event counts for that plugin. A declared history action changes the consent label to include its bounded recent sequence. Selecting **Show event counts** creates a
separate report tab; the source remains unchanged. The original report shows only the
plugin's subscribed category counts (saturating 32-bit counters) and latest
subscribed category. No paths, file names, IDs, content, timestamps, selection
or clipboard state are delivered. Existing report tabs are exempt from event
observation, including when saved.

- Consent is off by default, including after restart, and is tied to the
  exact enabled and approved manifest bytes. Disable, uninstall, update or
  revoke clears the grant and its counters. Re-enable does not re-grant.
- Notifications never invoke plugin code, access the filesystem, send network
  requests or write documents. The report command is host-rendered and
  available only through explicit command execution; no event callback or
  arbitrary Wasm input ABI is provided in this first stage.
- New/open/activate/close are observed from tab membership and active-tab
  transitions at UI frame boundaries. Content changes use a monotonic patch
  marker, including undo/redo and actual reload changes, coalesced per
  document per frame. Encoding-only changes are not edits. Save events
  originate from successful normal Save/Save As completion. Save Copy, backup
  and exports are not saves of the source document.
- This is deliberately *not* a lossless audit log. Multiple tab transitions
  within a frame may coalesce; restored/open tabs already present at consent
  are baseline, not historical events. The original count-only report has no time ordering beyond the latest
  category; the optional history is bounded and still has no per-document sequence, no process-persistent subscription or
  background listeners. The design is independent from native Notepad++
  callback structures and is not a binary compatibility promise.

## Additional event categories and ordered snapshots

An independently reviewed manifest may additionally subscribe to
`document_selection_changed`, `document_language_changed`, `document_dirty_changed`,
or `document_read_only_changed`. The selection event means the active document's
caret, selection or multi-selection geometry changed between consecutive observed
frames. A tab switch by itself does not imply another selection event. The other
three signal a changed effective language, dirty state, or read-only flag for
an already observed document. Only the category is passed, never the caret
positions, actual language, flags or document identity. Internal host comparison
state is discarded when all subscriptions are revoked.

A new command action `report_event_history` additionally allows a bounded
ordered list of **up to 64 subscribed event categories**, with saturating counts
and a saturating number of discarded older entries. The exact manifest must
declare both the relevant events and this action. Consent is explicitly
labeled for recent history; an old count-only plugin never accumulates event
history. The report opens one unsaved result tab containing JSON with
`format`, `counts`, `recent` and `discarded`. It includes neither timestamps
nor per-document identifiers, and never runs a guest script or callback.

See [a complete history example](../crates/plugin-sdk/examples/sample-event-history.json).
