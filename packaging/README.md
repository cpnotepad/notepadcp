# Private Windows x64 packaging

Run from a Windows session with the Rust x64 MSVC toolchain, the corresponding Visual Studio Build Tools/Windows SDK, and [NSIS 3](https://nsis.sourceforge.io/Download):

```powershell
.\packaging\windows.ps1 -OutputDirectory .\dist
```

The script tests the locked workspace, builds the release binary, stages the portable payload and checks that this exact staged executable opens a window titled NotepadCP and exits normally after receiving a close request. It tries only its own child process, uses a synthetic text file and isolates the configuration under a temporary directory. CI agents without an interactive desktop can pass `-SkipGuiSmoke`; this explicitly skips live validation and does not replace a real GUI test. `-Target x86_64-pc-windows-gnu` selects GNU on a machine with that Rust target and linker available. `-MakeNsis 'C:\Program Files (x86)\NSIS\makensis.exe'` overrides discovery. Without NSIS the script emits only the portable ZIP and logs a warning.

The artifacts use the version from `Cargo.toml`: `NotepadCP-<version>-windows-x64.zip`, `NotepadCP-<version>-windows-x64-setup.exe` and `SHA256SUMS`. The installer is per-user, does not request elevation or change the default text editor. It registers NotepadCP as a current-user **Open with** candidate for common text and source types, and supplies file arguments to its shortcuts. Uninstall removes its own registration and does not remove configuration, custom plugins or arbitrary install-directory files. Its payload/uninstall paths are deliberately explicit; update both lists if packaged files change.

## Linux cross-compiled NSIS assembly

Install the x86_64-pc-windows-gnu Rust target, MinGW-w64 GCC and windres, Git, Python 3 and NSIS 3. From a clean committed tree run ./packaging/windows-cross.sh. Override MAKENSIS and NSISDIR only for a custom NSIS installation. The script tests the workspace, cross-compiles, checks the ZIP payload, invokes makensis with warnings treated as errors and produces matching source plus SHA-256 hashes. Archive the matching source with any distribution.

Cross-assembling the installer does not run a Windows GUI, upgrade or uninstall test. On an isolated Windows test profile, validate portable launch, setup without elevation, upgrade while closed, safe close or refusal while the app runs, and uninstall retaining a marker file or custom plugin deliberately added to the installed folder.

## Explicit Linux file-manager integration

The AppImage can start without registering anything. Move it to a permanent
location, then run `./NotepadCP.AppImage --install-desktop-entry` once to add a
launcher and **Open With** candidate for the current user. Run the same command
with `--remove-desktop-entry` to remove the launcher. It leaves existing default
applications untouched; re-register after moving the AppImage. File-manager
drag-and-drop onto a launcher depends on the desktop environment.

## Three-platform Actions packages and automated Release

`.github/workflows/desktop.yml` checks the workspace on native runners and
runs only when a stable version tag such as `v0.3.5` is pushed. Ordinary branch
pushes and pull requests do not start it. Only after all five platform build
jobs succeed does the final `release` job (the sole job with `contents: write`,
using `GITHUB_TOKEN`) download all CI packages, verify `docs/releases/<tag>.md`
and every SHA-256 checksum, stage a draft GitHub Release with the seven official
packages plus combined `SHA256SUMS`, read back and verify the uploaded draft
assets, and then publish. Reruns refuse to silently overwrite differing
already-published assets. The workflow does not publish an automatic update feed.

| Platform | Artifact |
| --- | --- |
| macOS Intel | ZIP containing `NotepadCP.app` (x86_64) |
| macOS Apple Silicon | ZIP containing `NotepadCP.app` (arm64) |
| Linux x86_64 | AppImage and native `tar.gz`, built on Ubuntu 22.04 |
| Windows x64 | Existing portable ZIP and per-user NSIS setup |
| Windows PE x64 | Separate single executable with static VC runtime and embedded font fallback |

The macOS Intel job runs native tests and packages `x86_64`; the macOS Apple Silicon job cross-compiles `aarch64-apple-darwin` on `macos-15-intel` with Xcode SDK (`--no-run` test compilation plus `lipo`, `plutil`, and `codesign` verification, without executing arm64 binaries on CI).
Its local ad-hoc signature is not Developer ID signing or notarization. The
Linux job pins both official AppImage packaging tools by SHA-256, checks
the extracted files and runs the AppImage in extract-and-run mode, and also
builds a deterministic native `NotepadCP-<version>-linux-x86_64.tar.gz` archive
(containing `bin/NotepadCP`, `bin/notepadcp`, desktop entry, hicolor icons,
plugins, docs, and licenses). A GUI desktop with system graphics/input libraries
and fonts is still required.
The WinPE job builds in an isolated Cargo directory, rejects direct dynamic
VC-runtime imports, and emits one EXE plus a separate SHA-256 checksum.
A Windows-hosted build is not a WinPE boot test.

For native packaging outside CI, build a release binary first and pass it
to `packaging/macos.sh` (binary, architecture, output directory),
`packaging/linux-appimage.sh` (binary and output directory), or
`packaging/linux-tarball.sh` (binary and output directory); use
`packaging/windows-pe.ps1 -OutputDirectory dist/winpe` from an x64 MSVC
Windows setup. The Unix staging scripts use Python 3.11 or newer.

Arch Linux AUR automation (`notepadcp` from source and `notepadcp-bin` from the
native `tar.gz`) lives in `packaging/aur/` and `.github/workflows/aur.yml`; see
[packaging/aur/README.md](aur/README.md) for the one-time AUR account, SSH key,
and `aur-publish` GitHub Environment setup.

Windows x64 update signing is still a separate, protected manual workflow.
The other packages do not enroll in that update feed and work without the
production signing secret.
