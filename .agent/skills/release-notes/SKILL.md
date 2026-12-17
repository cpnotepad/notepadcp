---
name: release-notes
description: Draft concise bilingual release notes and a stable local version from Git history. Use for release preparation, unchanged-candidate retries, and reviewing security or compatibility changes; never publishes.
---

# Release notes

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

Validate the generator with `python3 .agent/skills/release-notes/scripts/test_release_notes.py`.
