# Windows x64 update channel

NotepadCP discovers only authenticated, newer Windows x64 releases. This
mechanism checks and stages downloads, not installs them. Portable bundles are
ZIPs staged next to, not over, the running app; setup packages are EXEs that
the user can elect to run. The engine never opens an executable or archive.
The app should choose the default kind only from its own installer marker or
allow the user to choose portable. Check and download on workers; normal
editing must not depend on network availability.

## App integration

Use build-provided `NOTEPADCP_UPDATE_PUBLIC_KEY` (32 raw Ed25519 public bytes
encoded as 64 lowercase hex characters), `NOTEPADCP_UPDATE_FEED_URL` and
`NOTEPADCP_UPDATE_ARTIFACT_ORIGIN`. Never accept a key from the feed itself.
Without a configured trusted channel, skip networking. A custom channel can
be supported by explicit trust setup with its own matching key and state.

`UpdateChannel::new` requires direct HTTPS URLs with a DNS name and an exact
artifact origin. The `network` feature supplies `HttpsTransport` using
operating-system certificate verification and no redirects, proxy credentials,
cookies or auth headers. Both installer and portable URLs must resolve
directly without redirect; GitHub release download redirect URLs are **not**
usable as this feed's direct origin. Use a trusted direct hosting origin.
The public metadata endpoint and binaries are anonymous; private CI artifacts
do not become updater-visible unless the owner separately authorizes hosting.

Call `check` using UTC Unix seconds and a persisted per-channel `Checkpoint`;
persist the returned checkpoint after every valid check, even if no update is
offered. Reject rollback and equal-sequence substitution. Repeated checks of
the same bytes at the same sequence are permitted. Expired metadata fails
closed. A fresh installation has only the signed validity window until its
first successful checkpoint; retain that checkpoint on upgrades. Protect
preferences from modification by another local user. Never reset an existing
channel's checkpoint merely because a fetch failed.

A successful metadata check does not download an installer. After a user
chooses to download, `stage` streams into a new temporary file in an
app-owned, private staging directory, validates signed bytes and size, and
atomically moves it to the expected versioned filename without overwrite.
Before offering activation, use `verify_staged` with that exact path, kind
and previous authenticated offer. Show version, type and identity to the
user; require a separate explicit choice to run an installer. Prefer handing
off the verified download location over launching from code. A mutable file
cannot be guaranteed unchanged after a check; do not use a directory another
user can modify. Ed25519 manifests do not replace Windows Authenticode.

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
renewing timestamps requires a new sequence. Artifacts should be immutable.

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
required reviewers and restricted deployment branches/tags for authorized
`main` and stable version tags. Only reviewed commits should be permitted.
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
