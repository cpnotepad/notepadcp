# Modern palettes: VS Code Stable 1.151.0

NotepadCP's Modern light and dark themes use the corresponding color data from
Microsoft's [VS Code Stable 1.151.0](https://github.com/microsoft/vscode/releases/tag/1.151.0),
pinned to commit [b0a88f1ae0e77a6c2f8c67a67ff4f514ab307a97](https://github.com/microsoft/vscode/commit/b0a88f1ae0e77a6c2f8c67a67ff4f514ab307a97).
The upstream [workbench defaults](https://github.com/microsoft/vscode/blob/b0a88f1ae0e77a6c2f8c67a67ff4f514ab307a97/src/vs/workbench/services/themes/common/workbenchThemeService.ts)
select Light 2026 and Dark 2026. The exact upstream theme files and their inheritance chains are:

- [Light 2026](https://github.com/microsoft/vscode/blob/b0a88f1ae0e77a6c2f8c67a67ff4f514ab307a97/extensions/theme-defaults/themes/2026-light.json)
  → Light Modern → Light+ → Light (Visual Studio).
- [Dark 2026](https://github.com/microsoft/vscode/blob/b0a88f1ae0e77a6c2f8c67a67ff4f514ab307a97/extensions/theme-defaults/themes/2026-dark.json)
  → Dark Modern → Dark+ → Dark (Visual Studio).

| Role | Light 2026 | Dark 2026 |
| --- | --- | --- |
| Editor background | `#FFFFFF` | `#121314` |
| Editor foreground | `#202020` | `#BBBEBF` |
| Side bar background | `#FAFAFD` | `#191A1B` |
| Primary button background | `#0069CC` | `#297AA0` |

The application maps the original color keys to existing NotepadCP surfaces in
[`src/vscode_palette.rs`](../src/vscode_palette.rs): window chrome, tabs, sidebars,
search/results, inputs, buttons, selection, gutters, guides, and status. The
syntax palette uses matching TextMate role colors for keywords, strings,
comments, numbers and markup; coloring granularity still depends on
NotepadCP's language plugin. The native skin preserves alpha for applicable
colors (e.g., editor selection); the RGB-only data plugin representation
composites those roles against the upstream background. Features not present
in NotepadCP do not acquire any new UI or token types. This changes colors,
not layout, icons, fonts, theme IDs, OS appearance logic or other themes.

Palette tests check actual color values, system appearance changes, Classic,
and a bundled plugin theme. The measured editor foreground/background
contrast is 16.29:1 (light) and 9.95:1 (dark); comment text is 4.55:1 and 6.05:1.
The upstream colors are copyright Microsoft Corporation, MIT licensed; the
full notice is in [THIRD-PARTY-NOTICES.txt](../licenses/THIRD-PARTY-NOTICES.txt).
