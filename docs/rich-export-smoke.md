# Rich source export: manual desktop smoke test

Use a disposable local UTF-8 Rust file; select only the middle line.

```rust
// before
let value = "中文😀<&";
// after
```

1. Enable the built-in Text Export Tools if disabled. On the editor's Plugins menu, try Save as HTML and Save as RTF, then cancel each native Save dialog once. No file should be created.
2. Save the selection to new disposable paths. Open HTML in a browser and RTF in a rich-text editor. Both show the middle line only, syntax color and intact Unicode. Repeat with no selection for the whole source. Read-only documents export too.
3. Choose an existing disposable destination: cancel the separate editor overwrite confirmation, then retry and confirm. Only the confirmed destination changes. If another app changes it while confirmation is displayed, the export refuses to replace it. Selecting the original source or an open tab (including hard-link aliases) must fail. Source contents, saved/dirty state and selection remain unchanged.
4. Run Copy HTML, Copy RTF and Copy All separately. Paste into a rich-text destination, then into a plain-text editor: the requested rich type should preserve colors when supported, and plain text always contains the unformatted source. Disable the built-in plugin and confirm commands disappear. Clipboard reads are not performed by these export operations.

| Actual desktop | Verification |
| --- | --- |
| Windows | In a disposable document, paste into a rich-text app that accepts HTML/RTF and then Notepad. Confirm each copy exposes Unicode text plus the selected rich types (`HTML Format` and/or `Rich Text Format`). |
| macOS | Paste into a rich-text document in TextEdit (not plain-text mode), then its plain-text document; check that formatted and fallback data are separate flavors and that copying new text replaces the old selection. |
| Linux X11 | Use a rich-text app and a plain-text editor. Test a larger selection as well: INCR transfers stream large formats in bounded chunks. After copying new text, the previous source no longer serves clipboard requests. |
| Linux Wayland | Run within a native Wayland session exposing ext-data-control-v1 or wlr-data-control-v1 and one seat. Repeat rich and plain pastes. If the protocol is unavailable, XWayland is tried when available; a native-only unsupported compositor should report an error rather than report a successful copy. |

On Linux the source serves the clipboard while the editor process lives and until another selection replaces it; do not assume persistence after exit without a clipboard manager. The Wayland implementation does not read other clipboard offers. This checklist requires real targets; headless unit and offscreen editor tests, or cross-compilation, are not real desktop sign-off.

Optional independent file reader (Pandoc): `cargo test --workspace exported_files_round_trip_in_independent_pandoc_reader -- --ignored`. This invokes the built-in save commands + CPUI native picker response for synthetic read-only text, then parses the actual HTML and RTF files. HTML covers non-BMP text and markup escaping; RTF covers BMP text and style boundaries. Pandoc 3.1.11.1 can render supplementary RTF surrogate units as two replacement characters. Our raw signed UTF-16 RTF controls are separately tested; this is not real Word/TextEdit/clipboard acceptance.

For a second independent reader, run `cargo test --workspace actual_rtf_export_picker_round_trips_supplementary_text_in_writer -- --ignored` with local LibreOffice installed. This optional check uses a fresh temporary Writer profile in headless file-conversion mode (no native clipboard) and passes the actual RTF written through the editor's save dialog. A separate direct render-fixture check with LibreOfficeDev 26.8 confirmed Unicode including supplementary CJK, tabs/line breaks, foreground/background and bold/normal weights after importing as ODT. CF_HTML header offsets are measured in UTF-8 bytes, not Unicode characters ([Microsoft CF_HTML](https://learn.microsoft.com/windows/win32/dataxchg/html-clipboard-format)); RTF Unicode escapes follow [Microsoft RTF 1.9.1](https://officeprotocoldoc.z19.web.core.windows.net/files/Archive_References/%5BMSFT-RTF%5D.pdf).
