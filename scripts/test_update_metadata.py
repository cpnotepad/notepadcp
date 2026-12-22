#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Regression tests for Windows x64 update metadata signing, renewal, and safe publishing."""
from __future__ import annotations

import base64
import copy
import fcntl
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import update_metadata as um  # noqa: E402

REPO = "cpnotepad/notepadcp"
WEBSITE_REPO = "cpnotepad/cpnotepad.github.io"
ORIGIN = "https://cpnotepad.github.io"
FEED_URL = f"{ORIGIN}/updates/latest-windows-x64.json"
RELEASE_SHA = "3752eddb3fe4e9bc486bff7472f20342a063df2e"
MAIN_SHA = "000cf4070957b845100a48129191ef9e832aa70a"
VERSION = "0.3.5"
RUN_ID = 50815965363


def generate_ed25519_keypair(folder: Path, name: str = "key.pem") -> tuple[Path, str, str]:
    folder.mkdir(parents=True, exist_ok=True)
    key_path = folder / name
    subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", str(key_path)], check=True, stderr=subprocess.DEVNULL)
    der = subprocess.check_output(["openssl", "pkey", "-in", str(key_path), "-pubout", "-outform", "DER"], stderr=subprocess.DEVNULL)
    assert der.startswith(um.ED25519_SPKI_PREFIX)
    pub_hex = der[len(um.ED25519_SPKI_PREFIX):].hex()
    return key_path, key_path.read_text(encoding="ascii"), pub_hex


def make_portable_zip_bytes(exe_bytes: bytes = b"MZportable-notepadcp") -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("NotepadCP.exe", exe_bytes)
        zf.writestr("LICENSE", b"MIT License\n")
        zf.writestr("licenses/THIRD-PARTY-NOTICES.txt", b"notices\n")
    return buf.getvalue()


def make_source_zip_bytes(commit: str) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.comment = commit.encode("ascii")
        zf.writestr("NotepadCP/Cargo.toml", b'[package]\nname = "notepadcp"\nversion = "0.3.5"\n')
    return buf.getvalue()


def make_ci_artifact_zip_bytes(version: str, commit: str, setup_bytes: bytes, portable_bytes: bytes) -> bytes:
    src_bytes = make_source_zip_bytes(commit)
    setup_name = f"NotepadCP-{version}-windows-x64-setup.exe"
    portable_name = f"NotepadCP-{version}-windows-x64.zip"
    sums = "\n".join([
        f"{hashlib.sha256(setup_bytes).hexdigest()}  {setup_name}",
        f"{hashlib.sha256(portable_bytes).hexdigest()}  {portable_name}",
        f"{hashlib.sha256(src_bytes).hexdigest()}  NotepadCP-source.zip",
    ]) + "\n"
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("SHA256SUMS", sums.encode("ascii"))
        zf.writestr(setup_name, setup_bytes)
        zf.writestr(portable_name, portable_bytes)
        zf.writestr("NotepadCP-source.zip", src_bytes)
    return buf.getvalue()


class FakeGitHubClient(um.GitHubClient):
    def __init__(self, json_map: dict[str, object], bin_map: dict[str, bytes]) -> None:
        super().__init__(token="test-token")
        self.json_map = json_map
        self.bin_map = bin_map

    def api_json(self, path: str):
        key = path.lstrip("/")
        if key not in self.json_map:
            raise um.NotFoundError(f"404 {key}")
        val = self.json_map[key]
        if callable(val):
            return val()
        return copy.deepcopy(val)

    def download_binary(self, path: str, dest: Path, max_bytes: int, accept: str = "application/octet-stream") -> int:
        key = path.lstrip("/")
        if key not in self.bin_map:
            raise um.NotFoundError(f"404 {key}")
        data = self.bin_map[key]
        if len(data) > max_bytes:
            raise um.UpdateError("oversized binary")
        dest.write_bytes(data)
        return len(data)


class FakeDirectHttpsClient(um.DirectHttpsClient):
    def __init__(self, url_map: dict[str, object]) -> None:
        super().__init__()
        self.url_map = url_map

    def _resolve(self, url: str) -> bytes:
        if url not in self.url_map:
            raise um.NotFoundError(f"404 {url}")
        val = self.url_map[url]
        if isinstance(val, Exception):
            raise val
        if callable(val):
            val = val()
            if isinstance(val, Exception):
                raise val
        assert isinstance(val, bytes)
        return val

    def fetch_bytes(self, url: str, max_bytes: int, *, no_cache: bool = True) -> bytes:
        um.split_direct_https_url(url)
        data = self._resolve(url)
        if len(data) > max_bytes:
            raise um.UpdateError("oversized response")
        return data

    def verify_asset_stream(self, url: str, expected_size: int, expected_sha256: str, expected_magic: bytes) -> None:
        um.split_direct_https_url(url)
        data = self._resolve(url)
        if len(data) != expected_size:
            raise um.UpdateError("live asset size mismatch")
        if data[:len(expected_magic)] != expected_magic:
            raise um.UpdateError("live asset header mismatch")
        if hashlib.sha256(data).hexdigest() != expected_sha256:
            raise um.UpdateError("live asset SHA-256 mismatch")


class UpdateMetadataFixture:
    def __init__(self, tmp: Path, *, now: int = 1_800_000_000, issued_offset: int = -5 * 86400,
                 seq: int = 1, ci_expired: bool = False, annotated_tag: bool = False) -> None:
        self.tmp = tmp
        self.now = now
        self.key_path, self.pem, self.pub_hex = generate_ed25519_keypair(tmp, "signing.pem")
        self.setup_bytes = b"MZfake-windows-installer-binary-v0.3.5"
        self.portable_bytes = make_portable_zip_bytes()
        self.setup_name = f"NotepadCP-{VERSION}-windows-x64-setup.exe"
        self.portable_name = f"NotepadCP-{VERSION}-windows-x64.zip"
        self.setup_url = f"{ORIGIN}/updates/v{VERSION}/{self.setup_name}"
        self.portable_url = f"{ORIGIN}/updates/v{VERSION}/{self.portable_name}"

        issued = now + issued_offset
        self.initial_manifest = {
            "schema": 1,
            "platform": "windows-x64",
            "sequence": seq,
            "issued_unix": issued,
            "expires_unix": issued + um.VALIDITY_SECONDS,
            "version": VERSION,
            "installer": {
                "url": self.setup_url,
                "size": len(self.setup_bytes),
                "sha256": hashlib.sha256(self.setup_bytes).hexdigest(),
            },
            "portable": {
                "url": self.portable_url,
                "size": len(self.portable_bytes),
                "sha256": hashlib.sha256(self.portable_bytes).hexdigest(),
            },
        }
        self.initial_env = um.sign_manifest(
            self.initial_manifest,
            self.pub_hex,
            ORIGIN,
            signing_pem=self.pem,
            now_unix=issued + 1,
        )

        # Build a realistic website directory on disk.
        self.website_dir = tmp / "website"
        (self.website_dir / "updates" / f"v{VERSION}").mkdir(parents=True)
        (self.website_dir / "updates" / f"v{VERSION}" / self.setup_name).write_bytes(self.setup_bytes)
        (self.website_dir / "updates" / f"v{VERSION}" / self.portable_name).write_bytes(self.portable_bytes)
        self.website_feed_path = self.website_dir / "updates" / "latest-windows-x64.json"
        self.website_feed_path.write_bytes(self.initial_env.raw_bytes)

        # Build release SHA256SUMS covering all 6 release assets.
        extra_assets = {
            f"NotepadCP-{VERSION}-winpe-x64.exe": b"MZwinpe",
            f"NotepadCP-{VERSION}-linux-x86_64.AppImage": b"\x7fELFappimage",
            f"NotepadCP-{VERSION}-macos-x86_64.zip": b"PKmacx64",
            f"NotepadCP-{VERSION}-macos-arm64.zip": b"PKmacarm64",
        }
        all_bins = {
            self.setup_name: self.setup_bytes,
            self.portable_name: self.portable_bytes,
            **extra_assets,
        }
        sums_bytes = (
            "\n".join(f"{hashlib.sha256(data).hexdigest()}  {name}" for name, data in sorted(all_bins.items()))
            + "\n"
        ).encode("ascii")

        rel_assets = []
        bin_map: dict[str, bytes] = {}
        asset_id = 1000
        for name, data in sorted({**all_bins, "SHA256SUMS": sums_bytes}.items()):
            asset_id += 1
            rel_assets.append({
                "id": asset_id,
                "name": name,
                "size": len(data),
                "state": "uploaded",
                "digest": f"sha256:{hashlib.sha256(data).hexdigest()}",
                "uploader": {"login": um.EXPECTED_RELEASE_ACTOR},
            })
            bin_map[f"repos/{REPO}/releases/assets/{asset_id}"] = data

        ci_zip = make_ci_artifact_zip_bytes(VERSION, RELEASE_SHA, self.setup_bytes, self.portable_bytes)
        bin_map[f"repos/{REPO}/actions/artifacts/9001/zip"] = ci_zip

        tag_ref = (
            {"ref": f"refs/tags/v{VERSION}", "object": {"type": "tag", "sha": "f" * 40}}
            if annotated_tag
            else {"ref": f"refs/tags/v{VERSION}", "object": {"type": "commit", "sha": RELEASE_SHA}}
        )
        cargo_at_tag = base64.b64encode(
            f'[package]\nname = "notepadcp"\nversion = "{VERSION}"\n'.encode("utf-8")
        ).decode("ascii")
        cargo_at_main = base64.b64encode(
            b'[package]\nname = "notepadcp"\nversion = "0.4.0"\n'
        ).decode("ascii")

        self.json_map: dict[str, object] = {
            f"repos/{REPO}": {"default_branch": "main"},
            f"repos/{REPO}/git/ref/heads/main": {
                "ref": "refs/heads/main",
                "object": {"type": "commit", "sha": MAIN_SHA},
            },
            f"repos/{REPO}/git/ref/tags/v{VERSION}": tag_ref,
            f"repos/{REPO}/git/tags/{'f' * 40}": {
                "tag": f"v{VERSION}",
                "object": {"type": "commit", "sha": RELEASE_SHA},
            },
            f"repos/{REPO}/compare/main...{RELEASE_SHA}": {"status": "behind", "ahead_by": 0, "behind_by": 3},
            f"repos/{REPO}/contents/Cargo.toml?ref={RELEASE_SHA}": {"encoding": "base64", "content": cargo_at_tag},
            f"repos/{REPO}/contents/Cargo.toml?ref={MAIN_SHA}": {"encoding": "base64", "content": cargo_at_main},
            f"repos/{REPO}/releases/tags/v{VERSION}": {
                "id": 491305664,
                "tag_name": f"v{VERSION}",
                "target_commitish": RELEASE_SHA,
                "draft": False,
                "prerelease": False,
                "author": {"login": um.EXPECTED_RELEASE_ACTOR},
                "assets": rel_assets,
            },
            f"repos/{REPO}/releases/latest": {"tag_name": f"v{VERSION}"},
            f"repos/{REPO}/actions/workflows/desktop.yml/runs?branch=v{VERSION}&event=push&status=completed&per_page=100&page=1": {
                "workflow_runs": [{
                    "id": RUN_ID,
                    "head_sha": RELEASE_SHA,
                    "head_branch": f"v{VERSION}",
                    "path": um.DESKTOP_WORKFLOW_PATH,
                    "event": "push",
                    "status": "completed",
                    "conclusion": "success",
                    "html_url": f"https://github.com/{REPO}/actions/runs/{RUN_ID}",
                    "repository": {"full_name": REPO},
                    "head_repository": {"full_name": REPO},
                }]
            },
            f"repos/{REPO}/actions/runs/{RUN_ID}": {
                "id": RUN_ID,
                "head_sha": RELEASE_SHA,
                "head_branch": f"v{VERSION}",
                "path": um.DESKTOP_WORKFLOW_PATH,
                "event": "push",
                "status": "completed",
                "conclusion": "success",
                "html_url": f"https://github.com/{REPO}/actions/runs/{RUN_ID}",
                "repository": {"full_name": REPO},
                "head_repository": {"full_name": REPO},
            },
            f"repos/{REPO}/actions/runs/{RUN_ID}/jobs?per_page=100&page=1": {
                "jobs": [
                    {"name": um.WINDOWS_BUILD_JOB_NAME, "status": "completed", "conclusion": "success"},
                    {"name": um.RELEASE_PUBLISH_JOB_NAME, "status": "completed", "conclusion": "success"},
                ]
            },
            f"repos/{REPO}/actions/runs/{RUN_ID}/artifacts?per_page=100": {
                "artifacts": [{
                    "id": 9001,
                    "name": f"NotepadCP-windows-x64-{RELEASE_SHA}",
                    "expired": ci_expired,
                    "size_in_bytes": len(ci_zip),
                }]
            },
            f"repos/{WEBSITE_REPO}/contents/{um.UPDATE_FEED_RELPATH}?ref=main": {
                "encoding": "base64",
                "content": base64.b64encode(self.initial_env.raw_bytes).decode("ascii"),
            },
        }
        self.bin_map = bin_map
        self.url_map: dict[str, object] = {
            FEED_URL: self.initial_env.raw_bytes,
            self.setup_url: self.setup_bytes,
            self.portable_url: self.portable_bytes,
        }

    def api(self) -> FakeGitHubClient:
        return FakeGitHubClient(self.json_map, self.bin_map)

    def https(self) -> FakeDirectHttpsClient:
        return FakeDirectHttpsClient(self.url_map)


class UpdateMetadataTests(unittest.TestCase):
    def test_renewal_succeeds_when_main_moved_ahead_and_increments_sequence(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fx = UpdateMetadataFixture(Path(td), issued_offset=-5 * 86400, seq=1, ci_expired=False)
            out = Path(td) / "renewed.json"
            receipt = Path(td) / "receipt.json"
            ev, signed = um.renew_and_sign(
                api=fx.api(),
                https=fx.https(),
                repo=REPO,
                main_sha=MAIN_SHA,
                website_repo=WEBSITE_REPO,
                feed_url=FEED_URL,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                output_path=out,
                receipt_path=receipt,
                signing_pem=fx.pem,
                now_unix=fx.now,
            )
            self.assertTrue(ev.should_renew)
            self.assertTrue(ev.ci_artifact_checked)
            self.assertEqual(ev.release_sha, RELEASE_SHA)
            self.assertEqual(ev.build_run_id, RUN_ID)
            self.assertEqual(signed.manifest["sequence"], 2)
            self.assertEqual(signed.manifest["version"], VERSION)
            self.assertEqual(signed.manifest["issued_unix"], fx.now)
            self.assertEqual(signed.manifest["expires_unix"], fx.now + um.VALIDITY_SECONDS)
            self.assertEqual(signed.manifest["installer"], fx.initial_manifest["installer"])
            self.assertEqual(signed.manifest["portable"], fx.initial_manifest["portable"])

            published = um.prepare_website_publish(
                website_dir=fx.website_dir,
                candidate_path=out,
                receipt_path=receipt,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                mode="renewal",
                now_unix=fx.now,
            )
            self.assertEqual(published.manifest["sequence"], 2)
            self.assertEqual(fx.website_feed_path.read_bytes(), out.read_bytes())

    def test_renewal_succeeds_after_ci_artifact_expires_and_with_annotated_tag(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fx = UpdateMetadataFixture(Path(td), issued_offset=-6 * 86400, seq=3, ci_expired=True, annotated_tag=True)
            out = Path(td) / "renewed.json"
            ev, signed = um.renew_and_sign(
                api=fx.api(),
                https=fx.https(),
                repo=REPO,
                main_sha=MAIN_SHA,
                website_repo=WEBSITE_REPO,
                feed_url=FEED_URL,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                output_path=out,
                signing_pem=fx.pem,
                now_unix=fx.now,
            )
            self.assertFalse(ev.ci_artifact_checked)
            self.assertEqual(signed.manifest["sequence"], 4)
            self.assertEqual(signed.manifest["version"], VERSION)

    def test_skips_when_validity_above_threshold_and_avoids_duplicate_during_pages_lag(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            # Remaining = 5 days (> 72h threshold): must skip cleanly.
            fx = UpdateMetadataFixture(Path(td), issued_offset=-2 * 86400, seq=1)
            ev = um.evaluate_renewal(
                api=fx.api(),
                https=fx.https(),
                repo=REPO,
                main_sha=MAIN_SHA,
                website_repo=WEBSITE_REPO,
                feed_url=FEED_URL,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                min_remaining_hours=72,
                force=False,
                now_unix=fx.now,
            )
            self.assertFalse(ev.should_renew)
            self.assertEqual(ev.next_sequence, 2)

            # Force overrides threshold.
            ev_force = um.evaluate_renewal(
                api=fx.api(),
                https=fx.https(),
                repo=REPO,
                main_sha=MAIN_SHA,
                website_repo=WEBSITE_REPO,
                feed_url=FEED_URL,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                min_remaining_hours=72,
                force=True,
                now_unix=fx.now,
            )
            self.assertTrue(ev_force.should_renew)

            # Simulate Pages lag: live CDN still has expired seq=1, repo already has fresh seq=2.
            fx_lag = UpdateMetadataFixture(Path(td) / "lag", issued_offset=-6 * 86400, seq=1)
            fresh_m = copy.deepcopy(fx_lag.initial_manifest)
            fresh_m["sequence"] = 2
            fresh_m["issued_unix"] = fx_lag.now - 60
            fresh_m["expires_unix"] = fx_lag.now - 60 + um.VALIDITY_SECONDS
            fresh_env = um.sign_manifest(fresh_m, fx_lag.pub_hex, ORIGIN, signing_pem=fx_lag.pem, now_unix=fx_lag.now)
            fx_lag.json_map[f"repos/{WEBSITE_REPO}/contents/{um.UPDATE_FEED_RELPATH}?ref=main"] = {
                "encoding": "base64",
                "content": base64.b64encode(fresh_env.raw_bytes).decode("ascii"),
            }
            ev_lag = um.evaluate_renewal(
                api=fx_lag.api(),
                https=fx_lag.https(),
                repo=REPO,
                main_sha=MAIN_SHA,
                website_repo=WEBSITE_REPO,
                feed_url=FEED_URL,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx_lag.pub_hex,
                min_remaining_hours=72,
                force=False,
                now_unix=fx_lag.now,
            )
            self.assertFalse(ev_lag.should_renew)
            self.assertEqual(ev_lag.previous_sequence, 2)
            self.assertEqual(ev_lag.next_sequence, 3)

    def test_expired_existing_feed_can_recover_but_expired_candidate_never_publishes(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            # Existing feed expired 1 day ago (issued -8 days, expires -1 day).
            fx = UpdateMetadataFixture(Path(td), issued_offset=-8 * 86400, seq=1)
            out = Path(td) / "recovered.json"
            ev, signed = um.renew_and_sign(
                api=fx.api(),
                https=fx.https(),
                repo=REPO,
                main_sha=MAIN_SHA,
                website_repo=WEBSITE_REPO,
                feed_url=FEED_URL,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                output_path=out,
                signing_pem=fx.pem,
                now_unix=fx.now,
            )
            self.assertTrue(ev.should_renew)
            self.assertEqual(signed.manifest["sequence"], 2)

            # Now test an EXPIRED candidate against a valid website feed: must fail and preserve existing feed!
            fx2 = UpdateMetadataFixture(Path(td) / "valid", issued_offset=-1 * 86400, seq=2)
            original_bytes = fx2.website_feed_path.read_bytes()
            expired_cand = copy.deepcopy(fx2.initial_manifest)
            expired_cand["sequence"] = 3
            expired_cand["issued_unix"] = fx2.now - 8 * 86400
            expired_cand["expires_unix"] = fx2.now - 1
            expired_env = um.sign_manifest(
                expired_cand,
                fx2.pub_hex,
                ORIGIN,
                signing_pem=fx2.pem,
                now_unix=fx2.now - 2,
            )
            bad_file = Path(td) / "expired-cand.json"
            bad_file.write_bytes(expired_env.raw_bytes)
            with self.assertRaises(um.UpdateError):
                um.prepare_website_publish(
                    website_dir=fx2.website_dir,
                    candidate_path=bad_file,
                    expected_origin=ORIGIN,
                    expected_pubkey_hex=fx2.pub_hex,
                    mode="renewal",
                    now_unix=fx2.now,
                )
            self.assertEqual(fx2.website_feed_path.read_bytes(), original_bytes)

    def test_sequence_rollback_and_reuse_rejected_without_overwriting(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fx = UpdateMetadataFixture(Path(td), issued_offset=-1 * 86400, seq=5)
            original_bytes = fx.website_feed_path.read_bytes()
            for bad_seq in (4, 5):
                cand = copy.deepcopy(fx.initial_manifest)
                cand["sequence"] = bad_seq
                cand["issued_unix"] = fx.now
                cand["expires_unix"] = fx.now + um.VALIDITY_SECONDS
                env = um.sign_manifest(cand, fx.pub_hex, ORIGIN, signing_pem=fx.pem, now_unix=fx.now)
                cand_path = Path(td) / f"seq-{bad_seq}.json"
                cand_path.write_bytes(env.raw_bytes)
                with self.assertRaises(um.UpdateError):
                    um.prepare_website_publish(
                        website_dir=fx.website_dir,
                        candidate_path=cand_path,
                        expected_origin=ORIGIN,
                        expected_pubkey_hex=fx.pub_hex,
                        mode="renewal",
                        now_unix=fx.now,
                    )
                self.assertEqual(fx.website_feed_path.read_bytes(), original_bytes)

            # Website repo rolled back behind live CDN must also fail.
            older = copy.deepcopy(fx.initial_manifest)
            older["sequence"] = 4
            older_env = um.sign_manifest(older, fx.pub_hex, ORIGIN, signing_pem=fx.pem, now_unix=fx.now)
            fx.json_map[f"repos/{WEBSITE_REPO}/contents/{um.UPDATE_FEED_RELPATH}?ref=main"] = {
                "encoding": "base64",
                "content": base64.b64encode(older_env.raw_bytes).decode("ascii"),
            }
            with self.assertRaises(um.UpdateError):
                um.evaluate_renewal(
                    api=fx.api(),
                    https=fx.https(),
                    repo=REPO,
                    main_sha=MAIN_SHA,
                    website_repo=WEBSITE_REPO,
                    feed_url=FEED_URL,
                    expected_origin=ORIGIN,
                    expected_pubkey_hex=fx.pub_hex,
                    force=True,
                    now_unix=fx.now,
                )

    def test_concurrency_lock_cas_and_non_force_git_push_protection(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fx = UpdateMetadataFixture(root / "fx", issued_offset=-5 * 86400, seq=1)
            original_bytes = fx.website_feed_path.read_bytes()

            cand_m = copy.deepcopy(fx.initial_manifest)
            cand_m["sequence"] = 2
            cand_m["issued_unix"] = fx.now
            cand_m["expires_unix"] = fx.now + um.VALIDITY_SECONDS
            cand_env = um.sign_manifest(cand_m, fx.pub_hex, ORIGIN, signing_pem=fx.pem, now_unix=fx.now)
            cand_path = root / "cand-seq2.json"
            cand_path.write_bytes(cand_env.raw_bytes)

            # 1) Active file lock rejects overlapping local publish without touching feed.
            lock_path = root / "pub.lock"
            with lock_path.open("a+b") as holder:
                fcntl.flock(holder.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                try:
                    with self.assertRaises(um.UpdateError):
                        um.prepare_website_publish(
                            website_dir=fx.website_dir,
                            candidate_path=cand_path,
                            expected_origin=ORIGIN,
                            expected_pubkey_hex=fx.pub_hex,
                            mode="renewal",
                            now_unix=fx.now,
                            lock_path=lock_path,
                        )
                finally:
                    fcntl.flock(holder.fileno(), fcntl.LOCK_UN)
            self.assertEqual(fx.website_feed_path.read_bytes(), original_bytes)

            # 2) CAS mismatch: expected_prev_sequence=1 fails if website already moved to seq=2.
            um.prepare_website_publish(
                website_dir=fx.website_dir,
                candidate_path=cand_path,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                mode="renewal",
                expected_prev_sequence=1,
                now_unix=fx.now,
            )
            seq2_bytes = fx.website_feed_path.read_bytes()

            cand3_m = copy.deepcopy(cand_m)
            cand3_m["sequence"] = 3
            cand3_env = um.sign_manifest(cand3_m, fx.pub_hex, ORIGIN, signing_pem=fx.pem, now_unix=fx.now)
            cand3_path = root / "cand-seq3.json"
            cand3_path.write_bytes(cand3_env.raw_bytes)
            with self.assertRaises(um.UpdateError):
                um.prepare_website_publish(
                    website_dir=fx.website_dir,
                    candidate_path=cand3_path,
                    expected_origin=ORIGIN,
                    expected_pubkey_hex=fx.pub_hex,
                    mode="renewal",
                    expected_prev_sequence=1,
                    now_unix=fx.now,
                )
            self.assertEqual(fx.website_feed_path.read_bytes(), seq2_bytes)

            # 3) Concurrent git push race against a bare remote: loser fails cleanly, winner intact.
            bare = root / "remote.git"
            subprocess.run(["git", "init", "--bare", "-b", "main", str(bare)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            seed = root / "seed"
            subprocess.run(["git", "clone", str(bare), str(seed)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            for cmd in (
                ["git", "-C", str(seed), "config", "user.name", "test"],
                ["git", "-C", str(seed), "config", "user.email", "test@example.com"],
            ):
                subprocess.run(cmd, check=True)
            (seed / "updates" / f"v{VERSION}").mkdir(parents=True)
            (seed / "updates" / f"v{VERSION}" / fx.setup_name).write_bytes(fx.setup_bytes)
            (seed / "updates" / f"v{VERSION}" / fx.portable_name).write_bytes(fx.portable_bytes)
            (seed / "updates" / "latest-windows-x64.json").write_bytes(original_bytes)
            subprocess.run(["git", "-C", str(seed), "add", "."], check=True)
            subprocess.run(["git", "-C", str(seed), "commit", "-m", "init"], check=True, stdout=subprocess.DEVNULL)
            subprocess.run(["git", "-C", str(seed), "push", "origin", "HEAD:main"], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

            clone_a = root / "clone_a"
            clone_b = root / "clone_b"
            for clone in (clone_a, clone_b):
                subprocess.run(["git", "clone", "-b", "main", str(bare), str(clone)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                subprocess.run(["git", "-C", str(clone), "config", "user.name", "test"], check=True)
                subprocess.run(["git", "-C", str(clone), "config", "user.email", "test@example.com"], check=True)

            # Worker A publishes seq=2 first.
            um.prepare_website_publish(
                website_dir=clone_a,
                candidate_path=cand_path,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                mode="renewal",
                expected_prev_sequence=1,
                now_unix=fx.now,
            )
            subprocess.run(["git", "-C", str(clone_a), "add", um.UPDATE_FEED_RELPATH], check=True)
            subprocess.run(["git", "-C", str(clone_a), "commit", "-m", "seq2-a"], check=True, stdout=subprocess.DEVNULL)
            subprocess.run(["git", "-C", str(clone_a), "push", "origin", "HEAD:main"], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

            # Worker B raced on stale checkout and tries non-force push of another seq=2.
            cand_b_m = copy.deepcopy(cand_m)
            cand_b_m["issued_unix"] = fx.now + 5
            cand_b_m["expires_unix"] = fx.now + 5 + um.VALIDITY_SECONDS
            cand_b_env = um.sign_manifest(cand_b_m, fx.pub_hex, ORIGIN, signing_pem=fx.pem, now_unix=fx.now + 5)
            cand_b_path = root / "cand-b.json"
            cand_b_path.write_bytes(cand_b_env.raw_bytes)
            um.prepare_website_publish(
                website_dir=clone_b,
                candidate_path=cand_b_path,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                mode="renewal",
                expected_prev_sequence=1,
                now_unix=fx.now + 5,
            )
            subprocess.run(["git", "-C", str(clone_b), "add", um.UPDATE_FEED_RELPATH], check=True)
            subprocess.run(["git", "-C", str(clone_b), "commit", "-m", "seq2-b"], check=True, stdout=subprocess.DEVNULL)
            push_b = subprocess.run(
                ["git", "-C", str(clone_b), "push", "origin", "HEAD:main"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            self.assertNotEqual(push_b.returncode, 0)
            remote_feed = subprocess.check_output(["git", "--git-dir", str(bare), "show", f"main:{um.UPDATE_FEED_RELPATH}"])
            self.assertEqual(remote_feed, cand_env.raw_bytes)

    def test_signature_errors_rejected_without_overwriting(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fx = UpdateMetadataFixture(root / "fx", issued_offset=-5 * 86400, seq=1)
            original_bytes = fx.website_feed_path.read_bytes()
            _, wrong_pem, wrong_pub = generate_ed25519_keypair(root, "wrong.pem")

            # 1) Signing with mismatched private key fails.
            cand = copy.deepcopy(fx.initial_manifest)
            cand["sequence"] = 2
            cand["issued_unix"] = fx.now
            cand["expires_unix"] = fx.now + um.VALIDITY_SECONDS
            with self.assertRaises(um.UpdateError):
                um.sign_manifest(cand, fx.pub_hex, ORIGIN, signing_pem=wrong_pem, now_unix=fx.now)

            # 2) Candidate signed with wrong key rejected by publish gate; existing feed untouched.
            wrong_env = um.sign_manifest(cand, wrong_pub, ORIGIN, signing_pem=wrong_pem, now_unix=fx.now)
            wrong_path = root / "wrong-sig.json"
            wrong_path.write_bytes(wrong_env.raw_bytes)
            with self.assertRaises(um.UpdateError):
                um.prepare_website_publish(
                    website_dir=fx.website_dir,
                    candidate_path=wrong_path,
                    expected_origin=ORIGIN,
                    expected_pubkey_hex=fx.pub_hex,
                    mode="renewal",
                    now_unix=fx.now,
                )
            self.assertEqual(fx.website_feed_path.read_bytes(), original_bytes)

            # 3) Flipped signature bit rejected; existing feed untouched.
            good_env = um.sign_manifest(cand, fx.pub_hex, ORIGIN, signing_pem=fx.pem, now_unix=fx.now)
            parsed = json.loads(good_env.raw_bytes)
            flipped = ("0" if parsed["signature_hex"][0] != "0" else "1") + parsed["signature_hex"][1:]
            parsed["signature_hex"] = flipped
            tampered_path = root / "flipped-sig.json"
            tampered_path.write_text(json.dumps(parsed), encoding="ascii")
            with self.assertRaises(um.UpdateError):
                um.prepare_website_publish(
                    website_dir=fx.website_dir,
                    candidate_path=tampered_path,
                    expected_origin=ORIGIN,
                    expected_pubkey_hex=fx.pub_hex,
                    mode="renewal",
                    now_unix=fx.now,
                )
            self.assertEqual(fx.website_feed_path.read_bytes(), original_bytes)

            # 4) Tampered live feed signature fails renewal evaluation immediately.
            fx.url_map[FEED_URL] = tampered_path.read_bytes()
            with self.assertRaises(um.UpdateError):
                um.evaluate_renewal(
                    api=fx.api(),
                    https=fx.https(),
                    repo=REPO,
                    main_sha=MAIN_SHA,
                    website_repo=WEBSITE_REPO,
                    feed_url=FEED_URL,
                    expected_origin=ORIGIN,
                    expected_pubkey_hex=fx.pub_hex,
                    force=True,
                    now_unix=fx.now,
                )

            # 5) Signature over raw payload without domain separator is rejected; feed untouched.
            raw_payload = json.dumps(cand, separators=(",", ":"), sort_keys=True).encode("ascii")
            raw_msg = root / "nodomain.msg"
            raw_msg.write_bytes(raw_payload)
            bad_domain_sig = subprocess.check_output(
                ["openssl", "pkeyutl", "-sign", "-inkey", str(fx.key_path), "-rawin", "-in", str(raw_msg)]
            )
            bad_domain_path = root / "bad-domain.json"
            bad_domain_path.write_text(
                json.dumps({"payload_hex": raw_payload.hex(), "signature_hex": bad_domain_sig.hex()}),
                encoding="ascii",
            )
            with self.assertRaises(um.UpdateError):
                um.prepare_website_publish(
                    website_dir=fx.website_dir,
                    candidate_path=bad_domain_path,
                    expected_origin=ORIGIN,
                    expected_pubkey_hex=fx.pub_hex,
                    mode="renewal",
                    now_unix=fx.now,
                )
            self.assertEqual(fx.website_feed_path.read_bytes(), original_bytes)

    def test_scoped_github_client_and_url_grammar_boundaries(self) -> None:
        client = um.GitHubClient(token="secret-token", scoped_repo=REPO)
        self.assertTrue(client._should_send_auth(f"repos/{REPO}/releases/tags/v0.3.5"))
        self.assertFalse(client._should_send_auth(f"repos/{WEBSITE_REPO}/actions/runs"))
        self.assertFalse(client._should_send_auth(f"repos/{REPO}-other/contents/README.md"))

        for bad_url in (
            "http://cpnotepad.github.io/updates/latest-windows-x64.json",
            "https://user@cpnotepad.github.io/updates/latest-windows-x64.json",
            "https://cpnotepad.github.io:443/updates/latest-windows-x64.json",
            "https://cpnotepad.github.io/updates/../latest-windows-x64.json",
            "https://cpnotepad.github.io/updates/latest-windows-x64.json?cache=0",
            "https://127.0.0.1/updates/latest-windows-x64.json",
            "https://CPNOTEPAD.github.io/updates/latest-windows-x64.json",
        ):
            with self.assertRaises(um.UpdateError, msg=bad_url):
                um.split_direct_https_url(bad_url)

    def test_asset_tampering_and_redirects_rejected_without_overwriting(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)

            # 1) Live HTTPS asset tampered -> renewal fails.
            fx = UpdateMetadataFixture(root / "live_tamper", issued_offset=-5 * 86400, seq=1)
            fx.url_map[fx.setup_url] = b"MZ" + b"X" * (len(fx.setup_bytes) - 2)
            with self.assertRaises(um.UpdateError):
                um.evaluate_renewal(
                    api=fx.api(), https=fx.https(), repo=REPO, main_sha=MAIN_SHA,
                    website_repo=WEBSITE_REPO, feed_url=FEED_URL, expected_origin=ORIGIN,
                    expected_pubkey_hex=fx.pub_hex, force=True, now_unix=fx.now,
                )

            # 2) Live HTTPS asset redirects -> renewal fails.
            fx_redir = UpdateMetadataFixture(root / "redir", issued_offset=-5 * 86400, seq=1)
            fx_redir.url_map[fx_redir.portable_url] = um.UpdateError("unexpected HTTP redirect (302)")
            with self.assertRaises(um.UpdateError):
                um.evaluate_renewal(
                    api=fx_redir.api(), https=fx_redir.https(), repo=REPO, main_sha=MAIN_SHA,
                    website_repo=WEBSITE_REPO, feed_url=FEED_URL, expected_origin=ORIGIN,
                    expected_pubkey_hex=fx_redir.pub_hex, force=True, now_unix=fx_redir.now,
                )

            # 3) GitHub Release asset tampered -> renewal fails.
            fx_rel = UpdateMetadataFixture(root / "rel_tamper", issued_offset=-5 * 86400, seq=1)
            rel_obj = fx_rel.json_map[f"repos/{REPO}/releases/tags/v{VERSION}"]
            assert isinstance(rel_obj, dict)
            setup_asset_id = next(a["id"] for a in rel_obj["assets"] if a["name"] == fx_rel.setup_name)
            fx_rel.bin_map[f"repos/{REPO}/releases/assets/{setup_asset_id}"] = b"MZ" + b"Z" * (len(fx_rel.setup_bytes) - 2)
            with self.assertRaises(um.UpdateError):
                um.evaluate_renewal(
                    api=fx_rel.api(), https=fx_rel.https(), repo=REPO, main_sha=MAIN_SHA,
                    website_repo=WEBSITE_REPO, feed_url=FEED_URL, expected_origin=ORIGIN,
                    expected_pubkey_hex=fx_rel.pub_hex, force=True, now_unix=fx_rel.now,
                )

            # 4) Unexpired CI artifact disagrees with Release -> renewal fails.
            fx_ci = UpdateMetadataFixture(root / "ci_tamper", issued_offset=-5 * 86400, seq=1)
            fx_ci.bin_map[f"repos/{REPO}/actions/artifacts/9001/zip"] = make_ci_artifact_zip_bytes(
                VERSION, RELEASE_SHA, b"MZdifferent-setup-binary", fx_ci.portable_bytes
            )
            with self.assertRaises(um.UpdateError):
                um.evaluate_renewal(
                    api=fx_ci.api(), https=fx_ci.https(), repo=REPO, main_sha=MAIN_SHA,
                    website_repo=WEBSITE_REPO, feed_url=FEED_URL, expected_origin=ORIGIN,
                    expected_pubkey_hex=fx_ci.pub_hex, force=True, now_unix=fx_ci.now,
                )

            # 5) Website repo binary tampered on disk -> publish fails, feed JSON untouched!
            fx_pub = UpdateMetadataFixture(root / "pub_tamper", issued_offset=-5 * 86400, seq=1)
            original_bytes = fx_pub.website_feed_path.read_bytes()
            cand_m = copy.deepcopy(fx_pub.initial_manifest)
            cand_m["sequence"] = 2
            cand_m["issued_unix"] = fx_pub.now
            cand_m["expires_unix"] = fx_pub.now + um.VALIDITY_SECONDS
            cand_env = um.sign_manifest(cand_m, fx_pub.pub_hex, ORIGIN, signing_pem=fx_pub.pem, now_unix=fx_pub.now)
            cand_path = root / "good-cand.json"
            cand_path.write_bytes(cand_env.raw_bytes)
            (fx_pub.website_dir / "updates" / f"v{VERSION}" / fx_pub.setup_name).write_bytes(b"MZtampered-on-disk")
            with self.assertRaises(um.UpdateError):
                um.prepare_website_publish(
                    website_dir=fx_pub.website_dir,
                    candidate_path=cand_path,
                    expected_origin=ORIGIN,
                    expected_pubkey_hex=fx_pub.pub_hex,
                    mode="renewal",
                    now_unix=fx_pub.now,
                )
            self.assertEqual(fx_pub.website_feed_path.read_bytes(), original_bytes)

            # 6) Candidate tries to silently swap artifact hash for same version -> publish fails, feed untouched!
            fx_swap = UpdateMetadataFixture(root / "swap", issued_offset=-5 * 86400, seq=1)
            orig_swap = fx_swap.website_feed_path.read_bytes()
            swapped_bytes = b"MZsilently-replaced-binary"
            (fx_swap.website_dir / "updates" / f"v{VERSION}" / fx_swap.setup_name).write_bytes(swapped_bytes)
            swap_m = copy.deepcopy(fx_swap.initial_manifest)
            swap_m["sequence"] = 2
            swap_m["issued_unix"] = fx_swap.now
            swap_m["expires_unix"] = fx_swap.now + um.VALIDITY_SECONDS
            swap_m["installer"]["size"] = len(swapped_bytes)
            swap_m["installer"]["sha256"] = hashlib.sha256(swapped_bytes).hexdigest()
            swap_env = um.sign_manifest(swap_m, fx_swap.pub_hex, ORIGIN, signing_pem=fx_swap.pem, now_unix=fx_swap.now)
            swap_path = root / "swap-cand.json"
            swap_path.write_bytes(swap_env.raw_bytes)
            with self.assertRaises(um.UpdateError):
                um.prepare_website_publish(
                    website_dir=fx_swap.website_dir,
                    candidate_path=swap_path,
                    expected_origin=ORIGIN,
                    expected_pubkey_hex=fx_swap.pub_hex,
                    mode="renewal",
                    now_unix=fx_swap.now,
                )
            self.assertEqual(fx_swap.website_feed_path.read_bytes(), orig_swap)

    def test_build_provenance_mismatches_rejected(self) -> None:
        scenarios = [
            "wrong_tag_commit",
            "tag_not_on_main_lineage",
            "wrong_cargo_version",
            "draft_release",
            "non_bot_release_author",
            "non_bot_asset_uploader",
            "wrong_workflow_event",
            "fork_head_repository",
            "failed_release_job",
            "wrong_source_zip_commit",
            "wrong_main_sha",
        ]
        for case in scenarios:
            with self.subTest(case=case), tempfile.TemporaryDirectory() as td:
                fx = UpdateMetadataFixture(Path(td), issued_offset=-5 * 86400, seq=1)
                runs_key = f"repos/{REPO}/actions/workflows/desktop.yml/runs?branch=v{VERSION}&event=push&status=completed&per_page=100&page=1"
                if case == "wrong_tag_commit":
                    fx.json_map[f"repos/{REPO}/releases/tags/v{VERSION}"]["target_commitish"] = "1" * 40
                elif case == "tag_not_on_main_lineage":
                    fx.json_map[f"repos/{REPO}/compare/main...{RELEASE_SHA}"] = {"status": "diverged", "ahead_by": 1, "behind_by": 1}
                elif case == "wrong_cargo_version":
                    fx.json_map[f"repos/{REPO}/contents/Cargo.toml?ref={RELEASE_SHA}"] = {
                        "encoding": "base64",
                        "content": base64.b64encode(b'[package]\nname = "notepadcp"\nversion = "9.9.9"\n').decode("ascii"),
                    }
                elif case == "draft_release":
                    fx.json_map[f"repos/{REPO}/releases/tags/v{VERSION}"]["draft"] = True
                elif case == "non_bot_release_author":
                    fx.json_map[f"repos/{REPO}/releases/tags/v{VERSION}"]["author"] = {"login": "evil-user"}
                elif case == "non_bot_asset_uploader":
                    fx.json_map[f"repos/{REPO}/releases/tags/v{VERSION}"]["assets"][0]["uploader"] = {"login": "evil-user"}
                elif case == "wrong_workflow_event":
                    fx.json_map[runs_key]["workflow_runs"][0]["event"] = "workflow_dispatch"
                elif case == "fork_head_repository":
                    fx.json_map[runs_key]["workflow_runs"][0]["head_repository"] = {"full_name": "attacker/notepadcp"}
                elif case == "failed_release_job":
                    fx.json_map[f"repos/{REPO}/actions/runs/{RUN_ID}/jobs?per_page=100&page=1"]["jobs"][1]["conclusion"] = "failure"
                elif case == "wrong_source_zip_commit":
                    fx.bin_map[f"repos/{REPO}/actions/artifacts/9001/zip"] = make_ci_artifact_zip_bytes(
                        VERSION, "2" * 40, fx.setup_bytes, fx.portable_bytes
                    )
                elif case == "wrong_main_sha":
                    fx.json_map[f"repos/{REPO}/git/ref/heads/main"]["object"]["sha"] = "3" * 40

                with self.assertRaises(um.UpdateError):
                    um.evaluate_renewal(
                        api=fx.api(),
                        https=fx.https(),
                        repo=REPO,
                        main_sha=MAIN_SHA,
                        website_repo=WEBSITE_REPO,
                        feed_url=FEED_URL,
                        expected_origin=ORIGIN,
                        expected_pubkey_hex=fx.pub_hex,
                        force=True,
                        now_unix=fx.now,
                    )

    def test_initial_release_signing_rejects_same_version_or_sequence_reset_and_allows_newer(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fx = UpdateMetadataFixture(root / "fx", issued_offset=-1 * 86400, seq=2)

            # Same version 0.3.5 rejected by verify_initial_release_inputs (must use renewal workflow).
            with self.assertRaises(um.UpdateError):
                um.verify_initial_release_inputs(
                    api=fx.api(), https=fx.https(), repo=REPO, main_sha=MAIN_SHA,
                    website_repo=WEBSITE_REPO, feed_url=FEED_URL, expected_origin=ORIGIN,
                    expected_pubkey_hex=fx.pub_hex, version="0.3.5", run_id=RUN_ID,
                    sequence=3, artifact_prefix=f"{ORIGIN}/updates/v0.3.5",
                    bundle_output_dir=root / "b1",
                )

            # New version 0.3.6 with sequence reset (seq=2 <= 2) rejected.
            new_sha = "b" * 40
            new_setup = b"MZnew-setup-0.3.6"
            new_portable = make_portable_zip_bytes(b"MZnew-app-0.3.6")
            new_ci_zip = make_ci_artifact_zip_bytes("0.3.6", new_sha, new_setup, new_portable)
            fx.json_map[f"repos/{REPO}/git/ref/tags/v0.3.6"] = {"ref": "refs/tags/v0.3.6", "object": {"type": "commit", "sha": new_sha}}
            fx.json_map[f"repos/{REPO}/compare/main...{new_sha}"] = {"status": "identical", "ahead_by": 0, "behind_by": 0}
            fx.json_map[f"repos/{REPO}/contents/Cargo.toml?ref={new_sha}"] = {
                "encoding": "base64",
                "content": base64.b64encode(b'[package]\nname = "notepadcp"\nversion = "0.3.6"\n').decode("ascii"),
            }
            fx.json_map[f"repos/{REPO}/actions/runs/60001"] = {
                "id": 60001, "head_sha": new_sha, "head_branch": "v0.3.6",
                "path": um.DESKTOP_WORKFLOW_PATH, "event": "push",
                "status": "completed", "conclusion": "success",
                "repository": {"full_name": REPO}, "head_repository": {"full_name": REPO},
            }
            fx.json_map[f"repos/{REPO}/actions/runs/60001/jobs?per_page=100&page=1"] = {
                "jobs": [{"name": um.WINDOWS_BUILD_JOB_NAME, "status": "completed", "conclusion": "success"}]
            }
            fx.json_map[f"repos/{REPO}/actions/runs/60001/artifacts?per_page=100"] = {
                "artifacts": [{"id": 9002, "name": f"NotepadCP-windows-x64-{new_sha}", "expired": False, "size_in_bytes": len(new_ci_zip)}]
            }
            fx.bin_map[f"repos/{REPO}/actions/artifacts/9002/zip"] = new_ci_zip

            with self.assertRaises(um.UpdateError):
                um.verify_initial_release_inputs(
                    api=fx.api(), https=fx.https(), repo=REPO, main_sha=MAIN_SHA,
                    website_repo=WEBSITE_REPO, feed_url=FEED_URL, expected_origin=ORIGIN,
                    expected_pubkey_hex=fx.pub_hex, version="0.3.6", run_id=60001,
                    sequence=2, artifact_prefix=f"{ORIGIN}/updates/v0.3.6",
                    bundle_output_dir=root / "b2",
                )

            # New version 0.3.6 with sequence=3 succeeds and signs cleanly via scripts/sign-update.py!
            bundle_dir = root / "b3"
            info = um.verify_initial_release_inputs(
                api=fx.api(), https=fx.https(), repo=REPO, main_sha=MAIN_SHA,
                website_repo=WEBSITE_REPO, feed_url=FEED_URL, expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex, version="0.3.6", run_id=60001,
                sequence=3, artifact_prefix=f"{ORIGIN}/updates/v0.3.6",
                bundle_output_dir=bundle_dir,
            )
            self.assertEqual(info["release_sha"], new_sha)

            signed_out = root / "v0.3.6.json"
            env = dict(os.environ)
            env["NOTEPADCP_UPDATE_PUBLIC_KEY"] = fx.pub_hex
            proc = subprocess.run(
                [
                    sys.executable,
                    str(Path(__file__).resolve().parent / "sign-update.py"),
                    "--bundle", str(bundle_dir),
                    "--version", "0.3.6",
                    "--commit", new_sha,
                    "--sequence", "3",
                    "--artifact-prefix", f"{ORIGIN}/updates/v0.3.6",
                    "--previous-feed", str(fx.website_feed_path),
                    "--key", str(fx.key_path),
                    "--output", str(signed_out),
                ],
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            verified = um.verify_envelope_bytes(signed_out.read_bytes(), fx.pub_hex, ORIGIN, allow_expired=False)
            self.assertEqual(verified.manifest["version"], "0.3.6")
            self.assertEqual(verified.manifest["sequence"], 3)

    def test_wait_pages_polling_success_and_failure(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fx = UpdateMetadataFixture(root / "fx", issued_offset=-5 * 86400, seq=1)
            now = int(__import__("time").time())
            cand_m = copy.deepcopy(fx.initial_manifest)
            cand_m["sequence"] = 2
            cand_m["issued_unix"] = now
            cand_m["expires_unix"] = now + um.VALIDITY_SECONDS
            cand_env = um.sign_manifest(cand_m, fx.pub_hex, ORIGIN, signing_pem=fx.pem, now_unix=now)
            cand_path = root / "expected.json"
            cand_path.write_bytes(cand_env.raw_bytes)
            site_sha = "c" * 40

            poll_count = {"pages": 0, "cdn": 0}
            def pages_runs():
                poll_count["pages"] += 1
                status = "in_progress" if poll_count["pages"] == 1 else "completed"
                conclusion = None if status == "in_progress" else "success"
                return {
                    "workflow_runs": [{
                        "head_sha": site_sha,
                        "path": "dynamic/pages/pages-build-deployment",
                        "name": "pages build and deployment",
                        "status": status,
                        "conclusion": conclusion,
                        "html_url": f"https://github.com/{WEBSITE_REPO}/actions/runs/777",
                    }]
                }

            def cdn_feed():
                poll_count["cdn"] += 1
                return fx.initial_env.raw_bytes if poll_count["cdn"] == 1 else cand_env.raw_bytes

            fx.json_map[f"repos/{WEBSITE_REPO}/actions/runs?per_page=15"] = pages_runs
            fx.url_map[FEED_URL] = cdn_feed
            res = um.wait_for_pages_and_verify_live(
                api=fx.api(),
                https=fx.https(),
                website_repo=WEBSITE_REPO,
                commit_sha=site_sha,
                feed_url=FEED_URL,
                expected_file=cand_path,
                expected_origin=ORIGIN,
                expected_pubkey_hex=fx.pub_hex,
                timeout_seconds=10,
                poll_interval=0,
            )
            self.assertEqual(res["sequence"], 2)
            self.assertEqual(poll_count["pages"], 2)
            self.assertEqual(poll_count["cdn"], 2)

            # Pages build failure fails fast.
            fx.json_map[f"repos/{WEBSITE_REPO}/actions/runs?per_page=15"] = {
                "workflow_runs": [{
                    "head_sha": site_sha,
                    "path": "dynamic/pages/pages-build-deployment",
                    "name": "pages build and deployment",
                    "status": "completed",
                    "conclusion": "failure",
                    "html_url": f"https://github.com/{WEBSITE_REPO}/actions/runs/778",
                }]
            }
            with self.assertRaises(um.UpdateError):
                um.wait_for_pages_and_verify_live(
                    api=fx.api(),
                    https=fx.https(),
                    website_repo=WEBSITE_REPO,
                    commit_sha=site_sha,
                    feed_url=FEED_URL,
                    expected_origin=ORIGIN,
                    expected_file=cand_path,
                    expected_pubkey_hex=fx.pub_hex,
                    timeout_seconds=5,
                    poll_interval=0,
                )


if __name__ == "__main__":
    unittest.main()
