# Verify document opening from macOS Finder and Dock

Use the packaged `NotepadCP.app`, not the bare executable. The bundle is an **alternate** editor for macOS-recognized plain text, source, Markdown, JSON, YAML, and XML types. It does not set a user's default app or promise to appear for every extension. Verify on a Mac running Finder. No code signing or update credentials are needed for this test with a locally built app.

1. Use a test Mac profile and the freshly staged app. Create `示例 Café 📝.txt` and `work notes.md` with distinct content. With NotepadCP quit, use Finder **Open With → NotepadCP** on the text file. Verify the file content and filename in the editor.
2. With NotepadCP already running, select both files in Finder and drag them onto the NotepadCP Dock icon. The existing window should show both files once each. Repeat while the window is minimized, and repeat by dropping onto `NotepadCP.app` in Finder.
3. Quit the app and repeat the multi-file drop onto its bundle, or keep it in the Dock and drop onto its icon when not running. Verify both files opened on cold launch.
4. With an unsaved second tab open and its Save As dialog up, send a document to NotepadCP again. Dismiss the dialog; the incoming file should open, and the unsaved tab must be intact. Reopening a tab that is already open should activate it, not duplicate it.
5. For a Launch Services smoke check without clicking Finder, run `open -a /path/to/NotepadCP.app "/path/to/示例 Café 📝.txt" "/path/to/work notes.md"` once while the app is quit and once while running. Watch tabs and content; exit status alone only checks submission to Launch Services.

The desktop staging test inspects the bundle registration; the offscreen editor test checks the file-open callback, multiple paths including Unicode, and a busy dialog. Neither replaces native Finder/Dock verification.
