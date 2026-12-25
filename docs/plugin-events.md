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
allow event counts for that plugin. Selecting **Show event counts** creates a
separate report tab; the source remains unchanged. The report shows only the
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
  are baseline, not historical events. No time ordering beyond the latest
  category, no per-document history, no process-persistent subscription or
  background listeners. The design is independent from native Notepad++
  callback structures and is not a binary compatibility promise.
