# Windows x64 update channel

NotepadCP checks for authenticated, newer Windows x64 releases when the build
has a trusted channel. Open **Help → Check for Updates** or **About** to
check manually. **Preferences → General** can turn off automatic checks.
Background checks run shortly after startup and then no more often than once
per day on success (ten-minute retry on errors). A session-free start skips
automatic network work. Offline or unconfigured editors remain fully usable. To download a release manually, use [GitHub Releases](https://github.com/cpnotepad/notepadcp/releases); this page is not an automatic update feed.

Nothing is downloaded or installed from a metadata check alone. The download panel reports actual staged bytes, a percentage when Content-Length is present, an indeterminate bar while connecting or when the response length is unknown, and a separate integrity-verification stage. Cancel Download discards the temporary artifact (a blocked connection may take its normal network timeout to unwind); no installer becomes available if cancellation races completion. Retry remains explicit. A verified
portable ZIP is offered in its own folder; extract it into a new folder next
to the older copy. Its existing files are not touched. The per-user installer
is recognized only at the fixed application path with a compatible NotepadCP
receipt. For this installation, **Install and Quit** requests a normal editor
exit. By default the editor keeps unsaved drafts locally for the next launch.
If draft preservation is off or fails, the editor asks what to do with
unsaved changes. Cancel keeps the editor and prepared download open. The
installer waits for the identified editor process before it writes any files.

If you open setup manually while the installed editor is running, choose
**Close and install** to request a normal close. The editor still decides
how to handle unsaved changes. If it does not exit, setup leaves the current
installation intact. Silent setup never closes the editor, and other portable
or independently installed copies are not affected.

## App integration

Set build-provided `NOTEPADCP_UPDATE_PUBLIC_KEY` (32 raw Ed25519 public bytes
encoded as 64 lowercase hex characters), `NOTEPADCP_UPDATE_FEED_URL` and
`NOTEPADCP_UPDATE_ARTIFACT_ORIGIN`. Never accept a key from the feed itself.
Put the public values in repository Actions variables for the authorized
build. The protected signing environment must use the same public key.
Fork/PR builds do not receive these variables. Absent one or more values,
the app skips networking; it does not ask for nor bundle a GitHub token.

`UpdateChannel::new` requires direct HTTPS URLs with a DNS name and an exact
artifact origin. The `network` feature supplies `HttpsTransport` using
operating-system certificate verification and no redirects, proxy credentials,
cookies or auth headers. Both installer and portable URLs must resolve
directly without redirect; GitHub release download redirect URLs are **not**
usable as this feed's direct origin. Use a trusted direct hosting origin.
The public metadata endpoint and binaries are anonymous; private CI artifacts
do not become updater-visible unless the owner separately authorizes hosting.

Call `check` using UTC Unix seconds and a persisted per-channel `Checkpoint`;
persist the returned checkpoint after a valid check, even if nothing newer is
offered. Reject both sequence and release-version rollback, and equal-sequence
substitution. A channel-specific lock serializes checkpoint writes from multiple
instances. If it cannot be read or saved, no new offer is authorized. Repeated checks of
the same bytes at the same sequence are permitted. Expired metadata fails
closed. A fresh installation has only the signed validity window until its
first successful checkpoint; retain that checkpoint on upgrades. Protect
preferences from modification by another local user. Never reset an existing
channel's checkpoint merely because a fetch failed.

A successful metadata check does not download an installer. After a user
chooses to download, `stage` streams into a new temporary file in an
app-owned, private staging directory, validates signed bytes and size, and
atomically moves it to the expected versioned filename without overwrite.
The app re-checks metadata age, the current checkpoint, and the exact file
before invoking verified setup by full path without a shell. It holds a
Windows read handle denying write and deletion during handoff. The portable
file is verified again before its folder is opened. Failed staging or launch
does not change installed files. The source archive includes
`docs/installer-transaction.md` for staged replacement and rollback scope. Ed25519 manifests do not replace
Windows Authenticode.

## Signing, renewal, and recovery

The signed payload is exact UTF-8 JSON bytes prefixed for Ed25519 by
`NotepadCP Windows update manifest v1\0`. The envelope has
`payload_hex` and `signature_hex`. The signer uses OpenSSL, produces
deterministically serialized JSON for given inputs, and signs it without
rewriting the message. Timestamps are issued at signing time; keep `sequence`
strictly increasing for every new payload. Each payload binds platform,
version, validity, and both direct HTTPS URLs with lengths and SHA-256 hashes.
Current metadata validity is seven days (`7 * 86400` seconds) from signing,
with a 14-day verifier maximum. Republishing identical signed bytes before
expiry is permitted; renewing timestamps requires a strictly higher `sequence`
and must not replace artifacts for an existing version or move existing tags.

### Key custody and least-privilege environments

The release owner generates Ed25519 keys on a trusted offline machine.
Use OpenSSL to export the public key as SubjectPublicKeyInfo DER; for Ed25519
the DER prefix is `302a300506032b6570032100`, followed by the 32 raw key
bytes to encode as lowercase hex. Verify that encoding against a known
secured local public key. Keep a separately encrypted backup under the owner's
control. Do not place the private PEM, deploy key, or backup password in source,
logs, chat, a workflow artifact, plaintext transfer, or a command-line argument.
Do not send a backup password through the same channel as the encrypted backup.
Losing the signing key requires a new trusted channel/key in a newly
authenticated app distribution; existing clients cannot safely learn an
untrusted replacement key from the network.

Keep repository-level Actions secrets empty and isolate signing from publishing:

- **Repository Actions variables (public only)**:
  - `NOTEPADCP_UPDATE_PUBLIC_KEY` (64 lowercase hex characters)
  - `NOTEPADCP_UPDATE_FEED_URL` (`https://cpnotepad.github.io/updates/latest-windows-x64.json`)
  - `NOTEPADCP_UPDATE_ARTIFACT_ORIGIN` (`https://cpnotepad.github.io`)
- **`release-signing` environment** (custom deployment branch policy restricted to `main`):
  - Secret: `NOTEPADCP_UPDATE_SIGNING_PEM` (Ed25519 private PEM only).
  - Variables: `NOTEPADCP_UPDATE_PUBLIC_KEY`, `NOTEPADCP_UPDATE_ARTIFACT_ORIGIN`.
  - Jobs using `release-signing` run with `contents: read` and `actions: read` only;
    they have no write token for `cpnotepad/notepadcp` or `cpnotepad/cpnotepad.github.io`.
- **`website-publish` environment** (custom deployment branch policy restricted to `main`):
  - Secret: `WEBSITE_DEPLOY_KEY` (write-enabled SSH Deploy Key registered solely on
    `cpnotepad/cpnotepad.github.io`, with zero access to `cpnotepad/notepadcp` or any other repository).
  - Jobs using `website-publish` have no access to `NOTEPADCP_UPDATE_SIGNING_PEM` and cannot
    sign metadata.
- **Optional environment reviewers**:
  - `release-signing` and `website-publish` can run unattended for scheduled renewal when
    restricted by the `main` branch policy without required reviewers. If the owner enables
    required reviewers on either environment, scheduled renewal runs pause at that environment
    gate until a reviewer approves the deployment.

### Initial version signing vs. published-version renewal

First-time release signing and ongoing metadata renewal are separated into two
protected workflows; ordinary branch pushes never trigger builds or releases,
and `.github/workflows/desktop.yml` remains triggered solely by stable version
tags (`v[0-9]+.[0-9]+.[0-9]+`):

1. **Initial release signing (`.github/workflows/sign-update.yml`, manual `workflow_dispatch` only)**:
   - Used once per **new** stable release (`X.Y.Z`, strictly newer than the live feed).
   - Runs on `main` in `release-signing` with read-only permissions.
   - Verifies `default_branch == "main"`, resolves `refs/tags/v<version>` to `<release_sha>`
     on `main`'s lineage (`compare/main...<release_sha>`), verifies `Cargo.toml` at `<release_sha>`
     (allowing `main` to advance without blocking signing), validates the `desktop.yml` tag-push
     `run_id`, downloads and verifies the unexpired `NotepadCP-windows-x64-<release_sha>` CI bundle
     (`SHA256SUMS`, `NotepadCP-source.zip` commit comment, PE/ZIP structure), checks `sequence`
     monotonicity and strictly newer semver against any existing feed, signs with `scripts/sign-update.py`,
     and uploads `latest-windows-x64.json` as an artifact without publishing.
   - Refuses to sign an already-published version or reset `sequence`.

2. **Published-version renewal and auto-maintenance (`.github/workflows/renew-update-metadata.yml`)**:
   - Triggers daily via `schedule` (`17 3 * * *`, 03:17 UTC / 11:17 UTC+8) and supports manual
     `workflow_dispatch` (`version`, `force`, `min_remaining_hours`, `dry_run`).
   - Serialized by `concurrency: { group: windows-update-metadata-renewal, cancel-in-progress: false }`.
   - Renews automatically when remaining validity is `<= 72` hours (3 days), skipping cleanly
     when remaining validity exceeds the threshold or when `cpnotepad.github.io` already holds a
     fresh higher-sequence manifest awaiting Pages CDN propagation.
   - Does **not** require `main` HEAD to equal the historical release SHA and does **not** depend
     on 30-day ephemeral CI artifacts as its sole long-term source. Instead, it cross-checks:
     1. Live feed (`https://cpnotepad.github.io/updates/latest-windows-x64.json`, zero redirects)
        and `cpnotepad/cpnotepad.github.io` `main:updates/latest-windows-x64.json` under the pinned
        Ed25519 public key (allowing an expired existing feed during recovery).
     2. Stable Git tag `v<version>` → `<release_sha>` on `main`'s lineage and `Cargo.toml` at `<release_sha>`.
     3. Official published non-draft `github-actions[bot]` GitHub Release `v<version>`
        (`target_commitish == <release_sha>`, `SHA256SUMS`, installer/portable SHA-256 and API digests,
        PE `MZ` and portable ZIP structure).
     4. Matching successful `.github/workflows/desktop.yml` tag-push run (confirming both the Windows
        build job and GitHub Release job succeeded); when `NotepadCP-windows-x64-<release_sha>` is
        still unexpired (< 30 days), it is additionally downloaded and cross-checked, and once expired,
        renewal continues using the permanent verified GitHub Release + build record.
     5. Direct zero-redirect HTTPS verification of both hosted binaries at `installer.url` and
        `portable.url`, matching the existing signed manifest and Release byte-for-byte.
   - Splits execution across three isolated jobs:
     - `check` (no environment, no secrets): checks expiry and provenance; skips downstream jobs
       when renewal is unnecessary or `dry_run=true`.
     - `sign` (`release-signing` environment): independently re-verifies provenance and assets,
       computes `sequence = max(live_seq, repo_seq) + 1`, keeps original version, URLs, sizes,
       and SHA-256 unchanged, signs a new 7-day manifest, self-verifies it, and uploads the
       signed JSON + non-secret receipt artifact.
     - `publish` (`website-publish` environment): independently verifies the downloaded signed
       manifest, receipt digest, compare-and-swap `previous_sequence`, monotonic sequence increment,
       and local website binary files on disk (`updates/v<version>/...`); atomically replaces ONLY
       `updates/latest-windows-x64.json`; pushes non-force (`git push origin HEAD:main`); and waits
       for `cpnotepad/cpnotepad.github.io` GitHub Pages deployment plus live CDN readback verification
       of the JSON signature and both direct HTTPS binaries.

### Failure alerting and recovery

- **Alerting**:
  - Enable GitHub notifications / watch `cpnotepad/notepadcp` (including Actions workflow failures).
  - Daily scheduled runs fail fast (and notify watchers) if the live feed signature is invalid,
    live and repo feeds diverge, provenance or hosted binary hashes fail verification, signing fails,
    or Pages deployment fails—even before the 3-day renewal window expires.
  - Because renewal triggers at 3 days remaining with a daily schedule, operators have up to three
    automatic retry windows (72 hours) to resolve transient infrastructure issues before expiry.
  - Every run writes diagnostic details (current sequence, expiry timestamps, verified tag SHA,
    build run URL, CI artifact status, and Pages run URL) to the workflow job summary.
- **Recovery procedures**:
  1. **Already-expired feed**: Trigger `Renew Windows update metadata` via `workflow_dispatch`
     (`force: false` or `true`). Renewal validates the expired feed's Ed25519 signature as the
     immutable anchor, cross-checks Release + tag + build record + hosted binaries, and publishes
     a fresh 7-day manifest at `sequence = max + 1`. Never reset `sequence`.
  2. **Publish failure after successful signing (e.g., revoked deploy key or concurrent push)**:
     Confirm the live feed was untouched (all publish checks fail closed before writing, and git
     pushes are strictly non-force). Fix/rotate the `cpnotepad.github.io` SSH deploy key in
     `website-publish` (`WEBSITE_DEPLOY_KEY`) if needed, then re-run `Renew Windows update metadata`
     manually so a clean `check → sign → publish` cycle completes with monotonic sequence.
  3. **GitHub Pages build failure or CDN lag**: Inspect the `pages build and deployment` run in
     `cpnotepad/cpnotepad.github.io`. Once Pages completes, verify the live endpoint with the
     post-publish check command below.
  4. **Signing key compromise or loss**: Existing installations pin `NOTEPADCP_UPDATE_PUBLIC_KEY`
     at build time and refuse untrusted keys. Generate a new offline Ed25519 keypair, update the
     repository/environment variables and `NOTEPADCP_UPDATE_SIGNING_PEM`, and ship a new release
     carrying the new public key.

### Post-publish verification

After either an initial release publish or a metadata renewal completes, run:

```sh
python3 scripts/update_metadata.py verify-envelope \
  --url https://cpnotepad.github.io/updates/latest-windows-x64.json \
  --public-key 67f49b23d382fba77668958f396119568c0abceda3641a72147c7337fd7e4523 \
  --origin https://cpnotepad.github.io \
  --expected-version 0.3.5 \
  --min-sequence 2 \
  --check-live-assets
```

Confirm all of the following:
1. The `pages build and deployment` workflow on `cpnotepad/cpnotepad.github.io` succeeded for the
   exact pushed commit SHA.
2. Live `https://cpnotepad.github.io/updates/latest-windows-x64.json` verifies under the original
   pinned Ed25519 public key, has `sequence` strictly greater than the previous feed, and has a
   fresh 7-day validity window (`issued_unix <= now < expires_unix`).
3. Both direct HTTPS binaries (`-setup.exe` and `.zip`) return HTTP 200 without redirect and match
   the official GitHub Release `SHA256SUMS` sizes and SHA-256 digests.
4. When a Windows x64 test environment running that version is available, open
   **Help → Check for Updates** or **About** and confirm it reports **You're up to date.**
   (`你已使用最新版本。`). When no physical Windows host is available, record that explicitly.

## Local tests

`cargo test --locked -p notepadcp-updater --features network` uses ephemeral
fixture keys and synthetic responses. `python3 -m unittest -v scripts/test_update_metadata.py`
exercises renewal (including after 30-day CI artifact expiry and after `main` advances),
monotonic sequence enforcement, concurrency locks/CAS/non-force push races, expired feed
recovery vs. expired candidate rejection, signature/domain-separator errors, asset tampering,
and build provenance mismatches, verifying that no failing path overwrites a valid update feed.
No public endpoint or production key is needed. Local signer verification may use a temporary
one-off fixture key and CI-shaped fixture bundle; never place them in the repository.
