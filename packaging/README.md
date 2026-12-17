# Private Windows x64 packaging

Run from a Windows session with the Rust x64 MSVC toolchain, the corresponding Visual Studio Build Tools/Windows SDK, and [NSIS 3](https://nsis.sourceforge.io/Download):

```powershell
.\packaging\windows.ps1 -OutputDirectory .\dist
```

The script tests the locked workspace, builds the release binary, stages the portable payload and checks that this exact staged executable opens a window titled NotepadCP and exits normally after receiving a close request. It tries only its own child process, uses a synthetic text file and isolates the configuration under a temporary directory. CI agents without an interactive desktop can pass `-SkipGuiSmoke`; this explicitly skips live validation and does not replace a real GUI test. `-Target x86_64-pc-windows-gnu` selects GNU on a machine with that Rust target and linker available. `-MakeNsis 'C:\Program Files (x86)\NSIS\makensis.exe'` overrides discovery. Without NSIS the script emits only the portable ZIP and logs a warning.

For 0.1.0, the artifacts are `NotepadCP-0.1.0-windows-x64.zip`, `NotepadCP-0.1.0-windows-x64-setup.exe` and `SHA256SUMS`. The installer is per-user, does not request elevation or claim file associations, and does not remove configuration, custom plugins or arbitrary install-directory files. Its payload/uninstall paths are deliberately explicit; update both lists if packaged files change.

## Linux cross-compiled NSIS assembly

Install the x86_64-pc-windows-gnu Rust target, MinGW-w64 GCC and windres, Git, Python 3 and NSIS 3. From a clean committed tree run ./packaging/windows-cross.sh. Override MAKENSIS and NSISDIR only for a custom NSIS installation. The script tests the workspace, cross-compiles, checks the ZIP payload, invokes makensis with warnings treated as errors and produces matching source plus SHA-256 hashes. Archive the matching source with any distribution.

Cross-assembling the installer does not run a Windows GUI, upgrade or uninstall test. On an isolated Windows test profile, validate portable launch, setup without elevation, upgrade while closed, installer refusal while the app runs, and uninstall retaining a marker file or custom plugin deliberately added to the installed folder.
