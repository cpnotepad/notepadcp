# Windows x64 update channel

NotepadCP checks for authenticated, newer Windows x64 releases when the build
has a trusted channel. Open **Help → Check for Updates** or **About** to
check manually. **Preferences → General** can turn off automatic checks.
Background checks run shortly after startup and then no more often than once
per day on success (ten-minute retry on errors). A session-free start skips
automatic network work. Offline or unconfigured editors remain fully usable. To download a release manually, use [GitHub Releases](https://github.com/cpnotepad/notepadcp/releases); this page is not an automatic update feed.

Nothing is downloaded or installed from a metadata check alone. A verified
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

## Signing and recovery

The signed payload is exact UTF-8 JSON bytes prefixed for Ed25519 by
`NotepadCP Windows update manifest v1\0`. The envelope has
`payload_hex` and `signature_hex`. The signer uses OpenSSL 3, produces
deterministically serialized JSON for given inputs and signs it without
rewriting the message. Timestamps are issued at signing time; keep sequence
strictly increasing for every new payload. Each payload binds platform,
version, validity and both direct HTTPS URLs with lengths and SHA-256 hashes.
Current metadata validity is seven days from signing, with a 14-day verifier
maximum. Republishing identical signed bytes before expiry is permitted;
renewing timestamps requires a new sequence and must not replace artifacts for an existing version.
A live distribution must renew its signed metadata before expiry, even if
no new binary was published. This repository does not deploy such a feed.

The release owner generates Ed25519 keys on a trusted offline machine.
Use OpenSSL to export the public key as SubjectPublicKeyInfo DER; for Ed25519
the DER prefix is `302a300506032b6570032100`, followed by the 32 raw key
bytes to encode as lowercase hex. Verify that encoding against a known
secured local public key. The matching **private PEM** goes only into the
protected GitHub Actions environment secret `NOTEPADCP_UPDATE_SIGNING_PEM`.
Store `NOTEPADCP_UPDATE_PUBLIC_KEY` (public only) as an environment variable
setting. Keep a separately encrypted backup under the owner's control.
Do not place the PEM or backup password in source, logs, chat, a workflow
artifact, plaintext transfer, or a command-line argument containing the
key bytes. Do not send a backup password through the same channel as the
encrypted backup. Losing the signing key requires a new trusted channel/key
in a newly authenticated app distribution; existing clients cannot safely
learn an untrusted replacement key from the network.

Before setting the secret, create the `release-signing` environment with
required reviewers and restrict deployment to `main`. Only reviewed commits
should be permitted; the signer only accepts current `main` and a successful
desktop workflow for that exact SHA on that branch.
The manual `Sign private Windows update metadata` workflow checks a
successful desktop workflow of the same repository and exact ref commit,
downloads the matching immutable private CI artifact, verifies the desktop
checksum file, source archive commit and expected artifact types, then signs
only metadata. Set any public feed/publish job up separately after explicit
authorization. The signing workflow has no write permission and never
publishes, sets secrets, creates a release, or runs downloaded binaries.
Missing/mismatched key fails rather than emitting metadata.

## Local tests

`cargo test --locked -p notepadcp-updater --features network` uses ephemeral
fixture keys and synthetic responses. No public endpoint or production key
is needed. Local signer verification may use a temporary one-off fixture key
and CI-shaped fixture bundle; never place them in the repository.
