# Plugin marketplace architecture

## Registry and review boundary

The independent [plugin-registry](https://github.com/cpnotepad/plugin-registry)
owns the reviewed index and immutable artifact versions. Its native Issue Form
requires only a public GitHub repository URL; a stable release tag and JSON
asset filename are optional. Normal blank issues are unrelated. GitHub Actions
discovers the exact public release, asset, manifest fields, tagged commit and
license, and computes the actual SHA-256. A companion
`<plugin-id>.marketplace.json` release asset or `notepadcp-marketplace.json` in
the tagged repository supplies declared SDK and compatibility bounds, not
guessed defaults. Missing or ambiguous information produces a bot comment.
A repository-owner-only `/approve <SHA-256>` binds the exact issue, author,
source, reviewed metadata and current bot report. The approval job re-reads
the live issue/comment and publication, validates public ownership, version,
license, hash, JSON identity and declared capabilities, mirrors immutable
reviewed bytes, license and provenance without executing third-party code,
and makes a normal fast-forward commit. It verifies the remote result before
commenting the commit link and closing the submission. The index's `official`
boolean is derived by the registry, never accepted from an Issue or plugin
manifest. Third parties can't claim a verified-publisher badge.
The registry supports revocation without reusing versions. No DLL ABI, native
binary extraction, untrusted shell commands or third-party workflow execution.

## Editor

The only runtime market origin is the fixed GitHub raw HTTPS endpoint for this
registry. The client checks schema, IDs, ownership, exact version/platform/SDK
bounds, size, status and SHA-256. Artifacts are single JSON files, not archives,
so there are no extraction paths. TLS uses the platform's normal certificate
trust and configured HTTPS proxy; redirects are disallowed. A refresh occurs
on opening the market / when its in-memory catalog is stale (five minutes),
or user Refresh, never as a background installer. No credentials or document
contents go to the registry. Downloads run on a bounded worker; dismissal
discards results before any review or installation.

Available, Installed, and Incompatible are disjoint tabs; installed items
always remain manageable even if not in the latest registry. Search covers
name, id, publisher, version and description. The detail pane shows source,
license, compatibility, permissions and update version. Plugin names align
left and truncate as needed, while each updatable installed row has a direct
review/update button. Installed detail headers show a switch and an icon-only
uninstall control; embedded built-ins have no uninstall action and the
manager independently protects them from removal. A small theme-native
shield-check icon marks embedded built-ins, the exact first-party candidate pinned into this editor, or the registry's owner-verified
packages; installed local lookalikes must also match the current approved
SHA-256 exactly. The icon is not a guarantee of safety or notarization.

The existing manifest validator (including import-free Wasm, no start
function, memory/fuel limits) runs before presenting review. Only explicit
confirmation installs the exact reviewed bytes. For a requested update,
the existing file's BLAKE3 identity is checked again under the per-profile
write lock, the new manifest is staged and synced beside it, and an atomic
replacement occurs only after validation. No automatic updates/downgrades,
and a failed replacement leaves the prior bytes and live registry intact.
Existing enabled state and surviving shortcut IDs are retained. The local
JSON install, enable/review, disable and uninstall flows remain supported.
Revoked/latest-incompatible offers block new install/update, while installed
copies remain visible with a warning and manual disable/uninstall. The current
index does not certify older installed byte versions; an unmatched local copy
does not show the verified badge.

A new optional command output `new_document` reads the explicitly selected
text (or current document if nothing is selected) and opens results in a new
unsaved tab. It grants no host file/clipboard access. Other commands still
replace only the selection in a single undoable edit. See the original
portable candidate packages in `official-plugins/`.

## Reproduction and boundaries

`cargo test --locked --workspace` covers the existing workspace, registry
parsing/download pin, safe update, actual sandboxed candidate command behavior,
and software-rendered CPUI interaction, including the light/dark UI and small
window. The explicit ignored `live_registry_https` test contacts the public
reviewed index when permitted. The public catalog contains separately approved artifacts only. A locally tested candidate is not a marketplace update. Native
Windows/macOS display, real third-party approval publication and actual
platform-specific certificate/proxy behavior require later end-to-end testing.

## Manual local replacements

Importing a local JSON manifest with an existing non-built-in ID opens a review of both versions, SHA-256 digests, permission changes and the local source. A labeled upgrade, downgrade or same-version replacement requires another explicit click; identical installed bytes need no reinstall. Cancel, stale approval, identity conflict and write failure preserve the old managed file. An arbitrary local package cannot claim a registry verified badge or privileged first-party commands. Installation and retrieval feedback stays inside Plugins Admin.

## SDK 2: editor background (NotepadCP 0.3.7)

The manifest and registry both declare the required SDK. Missing manifest SDK means
SDK 1. SDK 2 hosts continue to run SDK 1 packages. The optional **Background Image**
package declares `"sdk": 2, "editor_background": true` and only the
`editor_background` permission. SDK 1 hosts list it as incompatible and reject
the local package; SDK 2 also rejects mismatched catalog metadata. The editor owns
the native PNG/JPEG picker and a single private cached image. No plugin code
receives a path, pixels, network access, or document data. Either split pane
uses the image, behind text and selections; other UI surfaces are unchanged.
