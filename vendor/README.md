# Pinned UI lifecycle dependencies

NotepadCP's Windows/macOS/Linux memory optimization requires window lifecycle signals and an event-loop deadline that CPUI 0.3.0 and winit 0.30.13 do not expose to the application. Cargo builds the pinned sources below, with narrow downstream changes marked in the modified files. Preserve the upstream notices when updating.

| Package | crates.io SHA-256 |
| --- | --- |
| cpui 0.3.0 | 9e9b1ca18f8f4061d38b85621f4f344f917de4a046268ca49b2148c61ec75e0a |
| winit 0.30.13 | a6755fa58a9f8350bd1e472d4c3fcc25f824ec358933bba33306d0b63df5978d |

- CPUI adds a default-inactive application hook and a one-shot, all-window deadline. No OS working-set or allocator trim is used.
- winit relays macOS miniaturization, X11 EWMH minimized-state changes and Wayland xdg-shell suspended-state changes. On older Wayland compositors that do not send the state, no unsupported minimized-state inference is made.
