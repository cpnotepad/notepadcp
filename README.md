<p align="center">
  <img src="assets/app.png" width="128" height="128" alt="NotepadCP app logo">
</p>

<h1 align="center">NotepadCP</h1>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/cpnotepad/notepadcp?style=flat&label=License" alt="License: MIT"></a>
  <a href="https://github.com/cpnotepad/notepadcp/releases"><img src="https://img.shields.io/github/v/release/cpnotepad/notepadcp?style=flat&display_name=tag&label=Release" alt="Release on GitHub"></a>
  <a href="https://linux.do/"><img src="https://img.shields.io/badge/Linux_DO-Community-0a7?style=flat&logo=linux&logoColor=white" alt="Linux DO community"></a>
</p>

<p align="center">English · <a href="README.zh-CN.md" lang="zh-CN">简体中文</a></p>

A native text and code editor with familiar Notepad++ workflows. Built with Rust and [CPUI](https://github.com/DEEIX-AI/cpui), without a browser engine.

[User guide](docs/USAGE.md) · [Platform support](docs/compatibility.md) · [Plugin template](https://github.com/cpnotepad/plugin-template) · [Plugin registry](https://github.com/cpnotepad/plugin-registry)

![Classic light theme in NotepadCP (English UI), showing the folder tree, tabs, and highlighted Rust](docs/screenshots/editor-classic-light-en.png)

*Classic · Light. Rendered by NotepadCP in English from the sample workspace.*

## Core features

- **Edit your way.** Pin and reorder tabs, split the editor, or open the same file in two panes. Use multiple carets, column selections, code folding, and bookmarks.
- **Find and revise.** Match regular expressions, search across open tabs or a folder, and record macros for repeated edits.
- **Keep your drafts.** Unsaved changes are restored on the next launch by default, without changing the original files.
- **Make it yours.** Choose Classic or Modern in light or dark, follow the system, customize shortcuts and syntax rules in the tabbed rules editor. Markdown uses a built-in light or dark preset based on the system appearance by default; override it for a single document.

- **Extend safely.** Browse the reviewed plugin marketplace; use bundled MIME, Converter and Text Export Tools offline. Install the separate JSON Tools package for the structured-data workbench. The SDK supports reviewed command shortcuts, toolbar/context contributions, typed panels, explicit text I/O, previewed range edits and opt-in session metadata. See [plugin capabilities](docs/plugin-capability-matrix.md) and [tool coverage](official-plugins/README.md).

## Modern theme

![Modern dark theme in NotepadCP (English UI) with the same sample workspace and Rust file](docs/screenshots/editor-modern-dark-en.png)

*Modern · Dark. Both English screenshots are rendered by NotepadCP with the same verified workspace fixture.*

## Downloads

See [GitHub Releases](https://github.com/cpnotepad/notepadcp/releases) for available
packages: Windows x64 installer and portable ZIP, standalone WinPE x64 EXE,
separate macOS Intel and Apple Silicon ZIPs, and Linux x86-64 AppImage.

### Homebrew (macOS)

Install the appropriate native package (Apple Silicon or Intel) through the official
[NotepadCP tap](https://github.com/cpnotepad/homebrew-tap):

```sh
brew install --cask cpnotepad/tap/notepadcp
```

Upgrade with `brew upgrade --cask cpnotepad/tap/notepadcp`. The tap tracks verified
stable GitHub Releases automatically. Current macOS packages are ad-hoc signed,
not Apple Developer ID signed or notarized; Homebrew does not change macOS security
protections.

## Project

[Website source](https://github.com/cpnotepad/cpnotepad.github.io) · [Packaging and build documentation](docs/BUILD.md) · [Windows update documentation](docs/windows-updates.md)

NotepadCP's own work uses the [MIT](LICENSE) license. [Third-party components](licenses/THIRD-PARTY-NOTICES.txt) retain their licenses. NotepadCP is independent and does not load Notepad++ DLLs.
