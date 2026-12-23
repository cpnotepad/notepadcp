---
name: release-notes
description: Prepare bilingual release notes, a stable version, pre-tag checks, and post-release verification for NotepadCP. Use before every release or retry.
---

# Release notes and release gate

## Required documentation and visual check before every release

Review the **exact intended release tree**, even on an unchanged retry. Use
`git ls-files` to inventory all first-party documentation; do not stop at
the files touched by the latest change:

- Both `README.md` (English) and `README.zh-CN.md` (Simplified Chinese):
  - Verify top cross-links switch cleanly between languages.
  - Verify English and Chinese READMEs use **separate, locale-matched screenshots**
    rendered from the current version of NotepadCP (never sharing wrong-language
    screenshots), ordered **Classic · Light first, Modern · Dark second**, using
    the same sample workspace and layout for comparison.
  - Verify badges, download lists, and project links.
- All first-party `docs/` and `packaging/` documentation:
  - `docs/compatibility.md` (feature matrix and platform verification boundaries)
  - `docs/USAGE.md` and `docs/USAGE.zh-CN.md`
  - `docs/BUILD.md` and `packaging/README.md`
  - `docs/preferences-matrix.md`, `docs/windows-updates.md`, `docs/winpe-font-fallback.md`,
    `docs/macos-file-open.md`, `docs/installer-transaction.md`, `docs/licensing.md`,
    and plugin/SDK/theme/syntax docs.
- The versioned release notes file `docs/releases/v<version>.md`:
  - Must be committed in the release tree before pushing the tag; `.github/workflows/desktop.yml`
    reads `docs/releases/<tag>.md` and fails if it is missing, empty, or still contains
    draft/placeholder markers.
  - Must accurately match the version in `Cargo.toml`, the seven official release assets
    plus `SHA256SUMS`, code-signing boundaries, updater configuration status, and
    unverified platform items.
- The in-repo `site/` preview and the independent official website repository
  (`https://github.com/cpnotepad/cpnotepad.github.io`):
  - Do **not** modify the standalone website's Pages deployment configuration unless
    explicitly requested.
  - Verify English (`index.html`) and Simplified Chinese (`zh-cn.html`) pages load
    matching-language screenshots, switch copy, screenshots, and `alt` text together
    via the top-right language switcher, show **Classic · Light in the hero** and
    **Modern · Dark in the workspace section**, and omit screenshot `<figcaption>` labels.

Check the version against `Cargo.toml` and the planned release tag. Never introduce
private or internal Git host URLs into public repositories or documentation.
Never claim automatic updates are enabled unless a trusted signing key, Actions
variables/secret, and direct-HTTPS update feed have been verified end-to-end.
Keep CI artifacts, tags, source archives, and published GitHub Releases distinct:
neither a passing CI run nor a tag nor a source tarball counts as a published Release.
Preserve historical information and all third-party `LICENSE`/`NOTICE` text exactly.

Record in the release review which docs were checked (changed or still current),
the exact commit SHA, key facts verified, and any remaining gaps. If fixing docs
changes the candidate commit, rebuild and re-verify against the new exact commit;
never bump a version merely because a release attempt is retried.

## Run the local preflight before pushing a version tag

Run these checks in the exact intended tree. Record the commit SHA, tool versions,
command results, and explicitly separate **(1) local real tests**, **(2) per-platform CI**,
and **(3) items with no physical-device coverage**. A syntax check is not evidence
that an installer or native desktop integration works.

```sh
git diff --check
cargo fetch --locked
cargo metadata --offline --locked --format-version 1 >/dev/null
cargo fmt --all -- --check
cargo test --offline --locked --workspace
python3 scripts/check_project_licensing.py --self-test
python3 scripts/verify_release_assets.py --self-test
python3 -m unittest scripts/test_update_metadata.py
python3 packaging/test_stage_desktop.py
python3 packaging/aur/test_aur.py
python3 .agent/skills/release-notes/scripts/test_release_notes.py
actionlint .github/workflows/*.yml
for script in packaging/*.sh; do bash -n "$script" || exit 1; done
pwsh -NoProfile -NonInteractive -File packaging/test_windows_smoke.ps1
```

- **Workflow trigger & permissions gate**: Verify `.github/workflows/desktop.yml`
  triggers **only** on stable version tags (`v[0-9]+.[0-9]+.[0-9]+`), never on
  ordinary branch pushes, pull requests, or manual runs. Verify top-level
  `permissions` stays `contents: read`, only the final `release` job sets
  `permissions: contents: write` using `GITHUB_TOKEN`, `release` depends on all
  platform build jobs (`native`, `windows`, `windows-pe`), reads `docs/releases/<tag>.md`,
  verifies all seven assets + `SHA256SUMS`, stages as draft and reads back uploaded
  assets before publishing, and refuses to silently overwrite differing already-published
  assets. Verify `.github/workflows/aur.yml` keeps `prepare` and `verify` (`archlinux:base-devel`
  `makepkg` + `namcap`) secret-free and isolates `AUR_SSH_PRIVATE_KEY` to the
  `aur-publish` environment (`publish` job, non-force push to `master` with pinned
  AUR host key fingerprint). Verify `.github/workflows/sign-update.yml` remains a
  protected manual workflow for initial new-version signing (using `release-signing`,
  read-only permissions, never publishing directly), and verify
  `.github/workflows/renew-update-metadata.yml` keeps `check` (no secrets), `sign`
  (`release-signing` only, read-only permissions), and `publish` (`website-publish`
  deploy key only, no signing key, non-force push) isolated, with
  `cancel-in-progress: false`, monotonic sequence checks, permanent GitHub Release +
  `desktop.yml` provenance verification, and post-push Pages deployment readback.
- **Window title verification**: The default clean profile displays the **complete
  file path** (`<full_path> - NotepadCP`, `show_full_title: true`). Both the portable
  PowerShell test (`packaging/test_windows_smoke.ps1`) and runnable GUI smoke checks
  must verify the complete path (including Unicode and spaces); an untitled title,
  basename-only title, or same filename in another directory must fail.
- **Packaging scripts and runnable launch smoke**:
  - On a native Linux host: build release binary, verify `--version`, run
    `packaging/linux-appimage.sh` and `packaging/linux-tarball.sh` (or
    `packaging/stage-desktop.py` when offline), and run a launch smoke opening a
    Unicode/space fixture when a GUI display is available; record headless
    limitations explicitly when no display is present.
  - On a native Windows host: run `./packaging/windows.ps1 -SmokeInstaller` (with
    PowerShell and Unicode NSIS) to validate normal GUI launch, full-path Unicode
    window title, clean `WM_CLOSE` exit, and install/upgrade/uninstall smoke; run
    `./packaging/windows-pe.ps1 -OutputDirectory dist/winpe` to validate the single
    static-CRT WinPE EXE and DLL import check.
  - On a native macOS host: run `packaging/macos.sh` for the host architecture,
    verify `--version`, `lipo -archs`, `codesign --verify --strict`, and follow
    `docs/macos-file-open.md` for Finder/Dock testing.
- **Unrun / no-physical-device items**: List every check that could not run locally
  and every item lacking physical-device verification (such as physical WinPE boot,
  real macOS Finder/Dock/Gatekeeper, physical Windows Explorer Open With/shortcut
  drop/IME/printing, and Linux desktop file-manager drag-and-drop/FUSE). Never write
  unverified items as supported or verified.

## Determine the release range

1. Use the exact intended target commit. Prefer the latest preceding stable
   tag on its first-parent history; default tag prefix is `v`, configurable
   for other repositories. Without a tag, include initial history, or use
   `--from SHA_OR_REF` and, when known, `--base-version x.y.z`.
2. Unless the owner specifies otherwise, increment the smallest component
   once and carry at 9: `0.2.9 → 0.3.0`, `0.9.9 → 1.0.0`.
   `--version x.y.z` honors an explicit stable version after checking
   monotonicity and collisions. A retry of the same target keeps the same
   version; never bump merely because a CI run failed. Before moving an existing
   remote tag or replacing any published asset, list old SHA, new SHA, and impact
   and obtain explicit owner confirmation.
3. Run from the project root:

```sh
python3 .agent/skills/release-notes/scripts/release_notes.py \
  --target HEAD --output release-draft
```

The stdlib tool only reads local Git and writes to a new directory. It never
commits, tags, pushes, modifies a host service, or publishes.

## Review and localize

- Open `CHANGELOG.en.md`, `CHANGELOG.zh-CN.md`, and `REVIEW.md`. Review the actual
  diff for every user-facing behavior against the final tree, write clear English
  and Simplified Chinese summaries, and commit the finalized notes to
  `docs/releases/v<version>.md`.
- Prefer `Release-note-en:` and `Release-note-zh-CN:` single-line trailers or
  `--notes reviewed.json`. Missing Chinese stays flagged for review.

## Post-release readback and verification

After pushing the verified tag and confirming the workflow succeeds:

1. **Tag & CI check**: Confirm the remote tag resolves to the approved commit SHA
   and that every job in `.github/workflows/desktop.yml` (all five platform builds
   plus `release`) succeeded on that exact SHA.
2. **GitHub Release readback**: Open the published GitHub Release page and verify:
   - Release is public (`draft: false`) and displays the real release notes from
     `docs/releases/v<version>.md`.
   - All 8 expected files are attached:
     `NotepadCP-<v>-windows-x64-setup.exe`, `NotepadCP-<v>-windows-x64.zip`,
     `NotepadCP-<v>-winpe-x64.exe`, `NotepadCP-<v>-linux-x86_64.AppImage`,
     `NotepadCP-<v>-linux-x86_64.tar.gz`, `NotepadCP-<v>-macos-x86_64.zip`,
     `NotepadCP-<v>-macos-arm64.zip`, and `SHA256SUMS`.
   - Download the assets (or verify via API download) and confirm `sha256sum --strict -c SHA256SUMS`
     passes cleanly.
3. **Bilingual README & deployed website check**: Open all four live pages and
   confirm matching language, **Classic · Light first → Modern · Dark second**
   ordering, working language switcher, and zero broken or stale screenshots:
   - GitHub `README.md` (English copy + English screenshots)
   - GitHub `README.zh-CN.md` (Chinese copy + Chinese screenshots)
   - Deployed website English homepage (`https://cpnotepad.github.io/`)
   - Deployed website Simplified Chinese page (`https://cpnotepad.github.io/zh-cn.html`)
4. **Update feed (initial publish & ongoing renewal)**:
   - **New stable release**: Upload the verified Windows x64 installer and portable ZIP to
     `cpnotepad/cpnotepad.github.io/updates/v<version>/`, run `.github/workflows/sign-update.yml`
     with a strictly incremented `sequence` (`> previous`), publish the signed
     `updates/latest-windows-x64.json`, and wait for GitHub Pages deployment to succeed.
   - **Metadata renewal (existing published version)**: Use `.github/workflows/renew-update-metadata.yml`
     (runs daily at `17 3 * * *` UTC and renews automatically at `<= 72` hours remaining, or
     trigger manually via `workflow_dispatch`). Never reset `sequence`, never re-release or swap
     same-version binaries, and never move published tags.
   - **Mandatory post-publish readback**: Run
     `python3 scripts/update_metadata.py verify-envelope --url https://cpnotepad.github.io/updates/latest-windows-x64.json --public-key <pubkey> --origin https://cpnotepad.github.io --expected-version <version> --min-sequence <seq> --check-live-assets`
     to confirm live Ed25519 signature verification under the pinned public key, strictly
     incremented `sequence`, fresh 7-day validity window, and zero-redirect direct HTTPS SHA-256
     match for both Windows x64 binaries against the official GitHub Release `SHA256SUMS`.
     Confirm in-app check behavior on Windows x64 when a real Windows environment is available;
     if not, record the physical-Windows gap explicitly. Never report the release or renewal as
     verified while any required check fails.

Validate the generator, release verifier, and update metadata tests with:
`python3 .agent/skills/release-notes/scripts/test_release_notes.py`,
`python3 scripts/verify_release_assets.py --self-test`, and
`python3 -m unittest scripts/test_update_metadata.py`.
