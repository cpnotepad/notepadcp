# Build and verify NotepadCP

This project is Rust and CPUI, not Scintilla or a WebView. The current build and native verification status is listed in [compatibility.md](compatibility.md) and the exact GitHub Actions run. Do not treat a cross-compiled package as a Windows runtime test.

## Workspace

Use current stable Rust and the native desktop linker. CPUI is pinned; keep the lockfile in sync.

```sh
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo run --locked --bin NotepadCP -- --no-session
```

The Rust suite drives real CPUI layout, input and software rendering offscreen. Set `NCP_TEST_OUTPUT` to an absolute path for illustrative PNG output. Offscreen tests do not verify a physical IME, native file picker, printer, package upgrade or OS window manager. Pushing a stable version tag (such as `v0.3.5`) runs `.github/workflows/desktop.yml` across Linux, macOS and Windows; after all five build jobs succeed, the `release` job verifies all seven packages, `SHA256SUMS` and `docs/releases/<tag>.md`, stages a draft GitHub Release, verifies the uploaded assets and publishes it using `GITHUB_TOKEN`. Once that workflow completes, `.github/workflows/aur.yml` verifies and updates the `notepadcp` and `notepadcp-bin` AUR packages when `aur-publish` credentials are configured. Ordinary branch pushes and pull requests do not start packaging or publishing.

## Windows x64

On Windows install current Rust with the x64 MSVC target, the Visual Studio C++ Build Tools/Windows SDK and Unicode NSIS 3. From PowerShell run `./packaging/windows.ps1`. Tests and the native release build run before the visible-window/clean-close smoke test. The script builds a portable ZIP; NSIS adds the installation EXE. The CI job also archives matching source and SHA-256 checksums for verification and optional signed update metadata.

Linux can cross-build for Windows GNU using the x64 target, MinGW-w64 (including windres), NSIS 3, Bash, Python 3 and Git. Commit any changes and run `./packaging/windows-cross.sh`; it verifies the payload and includes matching source. This route does not launch a Windows window. The Windows manifest includes user-level execution, long paths and per-monitor DPI metadata.

Before release, compare the extracted installer and portable executable, verify source against the exact Git revision, run native Windows install/upgrade/uninstall smoke against a new profile and manually check drag-and-drop, Unicode filenames, IME, clipboard, multi-monitor DPI and printing. Test user settings preservation and existing file conflict handling with disposable fixtures.

## macOS, Linux, AUR and WinPE packages

The workflow builds macOS Intel and Apple Silicon separately, checks the
native architecture and wraps each app in a ZIP. The Linux x86_64 job builds
both an AppImage and a native `tar.gz` archive (consumed by `notepadcp-bin` on
AUR). WinPE x64 remains a separate single-file build with embedded fonts and a
static VC runtime. See [packaging](../packaging/README.md) and
[AUR packaging](../packaging/aur/README.md) for runner inputs, local commands,
and release verification boundaries.

## Source and dependencies

- `src/`: CPUI window, editing surface, dialogs, preferences, actions and app tests.
- `crates/core/`: document transactions, encodings, search and file I/O.
- `crates/plugins/`: bounded manifests, lexical highlighters and sandboxed selection commands.
- `crates/plugin-sdk/`: independent Rust SDK for selection commands. See [plugin-porting.md](plugin-porting.md).
- `crates/platform/`: native printing and explicitly requested process launches.
- `assets/` and `packaging/`: original icons and reproducible installer/packaging scripts.

Run `python3 scripts/check_project_licensing.py` to check workspace metadata, source notices and packaging. Verify the generated notice inventory with `python3 scripts/notices.py --mingw-copyright /path/to/mingw-w64-common-copyright --nsis-copyright /path/to/nsis-copyright --check` after dependency or toolchain changes.

NotepadCP's own code, artwork, SDK and bundled original examples are [MIT](../LICENSE). CPUI and Winc retain Apache-2.0, and the VS Code palette data retains Microsoft's MIT attribution. Keep the [dependency notices](../licenses/THIRD-PARTY-NOTICES.txt), [CPUI notice](../licenses/CPUI-NOTICE) and [license scope](licensing.md) with the app. The exact source archive remains part of the verified artifacts; historical GPL releases keep their original terms. NotepadCP is not affiliated with Notepad++ and does not implement its DLL ABI.
