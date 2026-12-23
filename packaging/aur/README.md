# Arch Linux AUR packaging

This directory maintains the upstream Arch User Repository (AUR) templates and
renderer for both official NotepadCP Arch packages:

| Package | Upstream input | Description |
| --- | --- | --- |
| `notepadcp` | GitHub tag archive `v<version>.tar.gz` | Builds from locked Rust source with `cargo build --frozen --release` and stages files via `packaging/stage-desktop.py linux-native`. |
| `notepadcp-bin` | GitHub Release asset `NotepadCP-<version>-linux-x86_64.tar.gz` | Installs the native Linux x86_64 release tarball directly (without AppImage/FUSE). |

Both packages install `/usr/bin/NotepadCP`, a lowercase `/usr/bin/notepadcp`
symlink, `/usr/share/applications/org.notepadcp.editor.desktop`, hicolor icons
(`16x16` through `256x256`), support files under `/usr/share/notepadcp/`, and
first-party plus third-party license notices under `/usr/share/licenses/<pkgname>/`.

## One-time AUR account and GitHub Actions setup

Publishing to AUR uses Git over SSH against `ssh://aur@aur.archlinux.org/<pkgname>.git`
on branch `master`.

1. **Create an AUR account** at <https://aur.archlinux.org/register> (the PGP
   key fingerprint field is optional).
2. **Generate a dedicated passwordless Ed25519 SSH keypair** for GitHub Actions:
   ```bash
   ssh-keygen -t ed25519 -C "notepadcp-aur-ci" -f ~/.ssh/notepadcp_aur -N ""
   ```
3. **Register the public key on AUR**: log in to AUR, open **My Account**, paste
   the full single-line contents of `~/.ssh/notepadcp_aur.pub` into **SSH Public
   Key**, and save.
   - AUR always uses the fixed SSH username `aur` and identifies the maintainer
     account by the registered public key.
   - You do not need to pre-create empty packages in the AUR web UI; the first
     `git push origin HEAD:master` creates `notepadcp` and `notepadcp-bin`
     automatically if the names are unclaimed.
4. **Configure the GitHub Environment `aur-publish`** under **Settings →
   Environments** in `cpnotepad/notepadcp` (recommended: restrict deployment
   branches to `main`):
   - **Environment secret** `AUR_SSH_PRIVATE_KEY`: full contents of
     `~/.ssh/notepadcp_aur`.
5. **(Optional) Configure Repository Variables** under **Settings → Secrets and
   variables → Actions → Variables** (so both `prepare`/`dry_run` and `publish`
   can read them):
   - `AUR_MAINTAINER_NAME`: maintainer display name (defaults to `Bang Liu`).
   - `AUR_MAINTAINER_EMAIL`: maintainer email (defaults to
     `xuedang666@hotmail.com`).
   - `AUR_SSH_HOST_KEY_FINGERPRINT`: expected Ed25519 host key SHA-256
     fingerprint for `aur.archlinux.org` (defaults to AUR's published
     `SHA256:RFzBCUItH9LZS0cKB5UE6ceAYhBD5C8GeOBip8Z11+4`).

## Automated and manual publishing

`.github/workflows/aur.yml` separates preparation, Arch container verification,
and SSH publication:

- **Automatic trigger**: runs automatically via `workflow_run` after
  `.github/workflows/desktop.yml` succeeds on a stable version tag `vX.Y.Z` and
  publishes the GitHub Release (including `NotepadCP-<ver>-linux-x86_64.tar.gz`
  and `SHA256SUMS`).
- **Manual trigger (`workflow_dispatch`)**:
  - Leave `tag` empty to target the latest published stable release, or pass an
    explicit tag such as `v0.3.6`.
  - Increment `pkgrel` (for example `2`) to ship a PKGBUILD-only fix without
    cutting a new upstream tag.
  - Set `packages` to `all`, `notepadcp`, or `notepadcp-bin`.
  - Set `dry_run: true` to render both packages and run full `archlinux:base-devel`
    `makepkg` + `namcap` + binary verification without touching AUR or requiring
    `AUR_SSH_PRIVATE_KEY`.

Before pushing, the `verify` job builds each selected package inside
`archlinux:base-devel`, confirms `makepkg --printsrcinfo` matches the rendered
`.SRCINFO` byte-for-byte, runs `namcap`, and verifies the built `.pkg.tar.zst`
contains a working `NotepadCP` binary, symlink, validated desktop entry, icons,
and license notices. The `publish` job performs a non-force push to `master`
only when `PKGBUILD` or `.SRCINFO` changed, and verifies the remote commit SHA
afterwards.

## Local checks

```bash
python3 packaging/aur/test_aur.py
python3 packaging/aur/render.py \
  --package all \
  --version 0.3.6 \
  --pkgrel 1 \
  --source-sha256 <64-hex> \
  --bin-sha256 <64-hex> \
  --output /tmp/aur-preview
```
