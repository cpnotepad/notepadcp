---
name: release-notes
description: Prepare bilingual release notes, a stable version and a documentation freshness audit for NotepadCP. Use before every release or retry; never publishes.
---

# Release notes

## Required documentation check before every release

Review the **exact intended release tree**, even on an unchanged retry. Use
`git ls-files` to inventory all first-party documentation; do not stop at
the files touched by the latest change:

- The English and Chinese repository READMEs, badges, and screenshots.
- All first-party `docs/` and `packaging/` documentation, including both
  user guides, the compatibility and preference matrices, build and Windows
  updater instructions, and plugin/SDK/theme/syntax docs and templates.
- The site sources and instructions under `site/`, related official site
  downloads or update pages, and both languages of the release notes.

Check the version against `Cargo.toml` and the planned release tag. Review
feature defaults, limits, supported platforms, known gaps, screenshots,
and both languages against the actual UI and code. Verify every affected
document link and image, the exact artifact names, version, architecture,
format, and intended access, and what the signed metadata or platform
signatures actually verify. Keep private CI artifacts, previews, and live
official releases distinct; a CI target or build alone is not a distributed
package or a native-use test.

Check the live website, Releases and update endpoints that the documentation
represents as available, from the intended audience's access. Before a new
release becomes live, verify the existing live state and the staged
candidate separately; do not mark a planned URL or platform as released.
Check every first-party document, but edit only stale or affected material.
Preserve historical information and all third-party LICENSE/NOTICE text
exactly; do not rewrite or duplicate it as part of a freshness pass.

Record in the release review which docs were checked (changed or still
current), the exact commit, key facts verified and any remaining gap. A stale
claim, broken expected link/image, mismatch between languages, wrong
version/platform/artifact, or missing required verification blocks the
release. Fix and recheck before approval. If fixing docs changes the
candidate commit, rebuild and verify against the new exact commit; do not
reuse a previous SHA's checksums or signatures, or bump a version just
because an unchanged release attempt is retried.

## Run the local preflight before pushing a version tag

Run these checks in the exact intended tree. Record the commit, tool
versions, command results, and any platform checks that could not run on the
available computer. A syntax check is not evidence that an installer or
native integration works.

```sh
git diff --check
cargo fetch --locked
cargo metadata --offline --locked --format-version 1 >/dev/null
cargo fmt --all -- --check
cargo test --offline --locked --workspace
python3 scripts/check_project_licensing.py --self-test
python3 packaging/test_stage_desktop.py
python3 .agent/skills/release-notes/scripts/test_release_notes.py
actionlint .github/workflows/*.yml
for script in packaging/*.sh; do bash -n "$script" || exit 1; done
pwsh -NoProfile -NonInteractive -File packaging/test_windows_smoke.ps1
```

- Keep the checked-in Cargo.lock unchanged by dependency discovery. Check
  that desktop build workflows respond only to the approved stable tag
  pattern, not ordinary branch pushes, pull requests or manual runs.
  The protected manual signing workflow is not a build trigger: it must
  verify the stable tag and successful exact-commit desktop run.
- The portable PowerShell test parses both Windows packaging scripts and
  exercises the actual title-wait predicate: a fresh profile uses the
  complete path, including Unicode and spaces; an untitled window, a
  basename or the same filename in another directory must not count;
  the window must belong to the expected process.
- On a matching Windows host, run `./packaging/windows.ps1 -SmokeInstaller`
  with PowerShell and NSIS; validate the normal GUI launch, Unicode
  file-open, non-destructive close and setup/uninstall smoke. Run
  `./packaging/windows-pe.ps1` to check the standalone static-runtime
  package. On the available native Linux and macOS hosts, run the matching
  packaging commands in [BUILD.md](../../../docs/BUILD.md); open a
  fixture with spaces/Unicode through the packaged entry point and confirm
  `--version` and the package architecture.
- If a platform is unavailable locally, list the exact unrun native
  checks. Do not skip the corresponding exact-tag native CI jobs,
  artifact readback or checksums. Mark physical WinPE boot, Finder/Dock,
  and file-manager integration as unverified unless actually exercised.
  A local or CI failure blocks publishing; never pass off a package from
  a different tree as the existing version tag.

## Determine the release range

1. Use the exact intended target commit. Prefer the latest preceding stable
   tag on its first-parent history; default tag prefix is `v`, configurable
   for other repositories. Without a tag, include initial history, or use
   `--from SHA_OR_REF` and, when known, `--base-version x.y.z`.
2. Unless the owner specifies otherwise, increment the smallest component
   once and carry at 9: `0.2.9 → 0.3.0`, `0.9.9 → 1.0.0`.
   `--version x.y.z` honors an explicit stable version after checking
   monotonicity and collisions. A retry of the same target keeps the same
   version; reuse the saved intent, or the stable tag when already present.
   Never bump again merely because a preview or CI run failed.
3. Run from the project root, pointing to the skill wherever installed:

```sh
python3 .agent/skills/release-notes/scripts/release_notes.py \
  --target HEAD --output release-draft
```

The stdlib tool only reads local Git and writes to a new directory. It never
commits, tags, pushes, modifies a host service or publishes. Restrict stable tags
to the intended series using `--tag-prefix`. Initial untagged version defaults to
`0.0.1` unless the project already has a chosen version.

## Review and localize

- Open `CHANGELOG.en.md`, `CHANGELOG.zh-CN.md` and `REVIEW.md`.
  Review the actual diff for every included user-facing behavior and compare
  exact source/range. Translate accurately and write the change's effect,
  not the implementation churn. Group related commits; check duplicate/reverted
  work against the final source. Do not invent results, impact or translations.
- The tool uses final changed paths and individual diffs, not commit prefix
  alone. It filters clear docs/test/CI-only changes, a standalone added SPDX
  header, narrowly recognized formatting and exactly matched revert pairs.
  Pure documentation about security or compatibility stays in REVIEW unless
  the commit supplies a user-facing note or review adds one. Heuristics may retain doubtful
  edits and may miss whitespace semantics, merge resolutions or config changes.
  Review excluded changes if scopes differ. Retain material security,
  migration and compatibility information, even if one change also reformatted code.
- Prefer `Release-note-en:` and `Release-note-zh-CN:` single-line trailers.
  Alternatively pass `--notes reviewed.json`, e.g. a JSON object keyed by a full
  in-range commit SHA, each with `"en"` and `"zh-CN"` single-line summaries.
  Use identical reviewed wording to collapse a group. Missing Chinese is
  marked for review, not silently treated as a finished translation.
- Record the version, target SHA, comparison base, and final English and
  Chinese notes in the authorized release record. Independently confirm the
  CI run used this exact SHA, required jobs passed, output versions/platforms
  match, assets and source archive checksums verify, and the applicable
  signatures verify before anyone publishes. This tool does not perform these
  release gates, create secrets, or grant publishing authority.

## Read back after an authorized publication

Verify the published version and tag resolve to the approved commit, that
both notes and the intended README/website links show current information,
and that the actual published assets, checksums, applicable signatures,
platforms, and access match the release review. If an update feed is part of
the authorized release, read it back using the intended client/channel and
verify it targets those exact artifacts. Record anything missing or
different; do not report the release as verified while a required check
fails. This skill never publishes, deletes, or replaces tags, releases,
artifacts, or signed metadata.

Validate the generator with `python3 .agent/skills/release-notes/scripts/test_release_notes.py`.
