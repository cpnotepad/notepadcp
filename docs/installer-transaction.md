# Windows per-user installer update transaction

The install destination is fixed at %LOCALAPPDATA%\Programs\NotepadCP. It is neither selected by the caller nor redirected by /D. The installer refuses an unowned populated directory or Windows reparse-point destination. Only the exact ASCII marker NotepadCP-Installer-v1 is accepted and written, without a BOM or newline. A folder with an older preview marker is not modified, even if registered. To replace that build, save your work and use its original uninstaller or try the new portable build in a separate folder. Uninstall rechecks the recognized directory and marker, and removes only the owned payload, known shortcuts and this marker. A portable copy without that installed marker is not handled by the updater.

The app may pass /WAITPID=1234 after it has safely prepared a verified installer and confirmed that all documents may close. Setup accepts a positive decimal PID of at most nine digits. It opens the process for synchronization and image-name query, verifies the full image path against the exact installed EXE, and waits at most 15 seconds. An already-stopped PID (Windows ERROR_INVALID_PARAMETER) is safe to continue, because the transactional update still checks actual file operations. A live unrelated PID, denied image query, or timeout fails without touching the payload. Setup does not terminate or restart the editor.

For a setup started directly, the installer checks whether the target executable is in use before showing the welcome page and again before staging any files. Restart Manager is queried only for the installed executable, never called to close or restart applications. If the executable is in use, save your work and close that copy of NotepadCP, then choose Retry, or Cancel to stop without changing any install files. An uncertain check also stops safely rather than proceeding. Silent setup returns exit code 1 without showing a prompt. An unrelated portable copy is unaffected. Transactional replacement and rollback remain the last line of defense against a lock arising after the check.

The graphical setup has a single start screen with expandable options, the native NSIS installation progress, and a completion screen. The install location is displayed read-only; current-user ownership and unattended invocation rules are unchanged. The full MIT license is shipped with the installed program, with no external links or terms in setup.

The installer stages all incoming files under a freshly created private name in the target before copying any existing files to rollback storage. An existing executable sharing violation is detected before any payload replacement. After all old files are safely backed up, it promotes only the enumerated signed-package files, one write-through same-volume rename at a time; the marker is last. If a later rename fails, it restores the previous files in reverse order and removes newly written package files that previously did not exist. It never recursively deletes an installation or its temporary directories. If a concurrent lock prevents complete restoration, setup returns exit code 2 and retains the old files under the reported rollback directory. Handled failures with a complete rollback return 1; completed installation returns 0. Shortcut and registry registration are post-commit, best-effort Windows integration.

This is a recoverable in-process transaction, not a journaled power-loss recovery mechanism. Locking serializes installer/uninstaller within the Windows logon session; arbitrary same-user concurrent writes and filesystem or power failures are not supported. Redistributed binaries are still governed by the license; package signature verification is done by the app before it launches setup, not by NSIS itself.

The hosted Windows-VM smoke exercises clean install, identical reinstall, preservation of unrelated data, direct setup refusal while the installed editor is running, refusal of bad or unrelated wait PID, EXE lock failure, rollback after a later payload lock, valid wait-for-exit upgrade, GUI launch and close, refusal of a foreign marker, and ordinary uninstall. The Linux MakeNSIS fixture verifies the compiler and packaged payload, not Windows API behavior.

The Windows smoke checks both the normal uninstaller entry point and the
exit code of an identical temporary copy running directly with NSIS's
`_?=` option. NSIS's normal launcher starts a separate process; the
launcher status is not proof that the actual uninstall succeeded or refused.
A refusal must leave all installed files, registration values and shortcuts
unchanged. A successful ordinary uninstall must remove only owned payload,
registration and shortcuts and preserve synthetic custom files and the
separate editor profile.
