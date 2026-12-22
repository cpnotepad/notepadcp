#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Verify, sign, renew, and safely stage NotepadCP Windows x64 update metadata.

Separates first-time release signing from published-release metadata renewal,
verifies Git tag / GitHub Release / desktop.yml build provenance / direct HTTPS
hosted artifacts, enforces monotonic sequence numbers and anti-rollback rules,
and never overwrites a valid update feed when any check fails.
"""
from __future__ import annotations

import argparse
import base64
from dataclasses import dataclass
import datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import tomllib
from typing import Any
import urllib.error
import urllib.parse
import urllib.request
import zipfile

DOMAIN = b"NotepadCP Windows update manifest v1\0"
ED25519_SPKI_PREFIX = bytes.fromhex("302a300506032b6570032100")
MAX_MANIFEST = 16 * 1024
MAX_ENVELOPE = 2 * MAX_MANIFEST + 512
MAX_FILE = 128 * 1024 * 1024
MAX_CHECKSUMS_BYTES = 8192
VALIDITY_SECONDS = 7 * 86400
MAX_WINDOW = 14 * 86400

STABLE_VERSION_RE = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
HEX64_RE = re.compile(r"^[a-f0-9]{64}$")
HEX128_RE = re.compile(r"^[a-f0-9]{128}$")
COMMIT_RE = re.compile(r"^[0-9a-f]{40}$")
SHA_LINE_RE = re.compile(r"^([a-f0-9]{64})  ([A-Za-z0-9._-]+)$")
REPO_RE = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")

DESKTOP_WORKFLOW_PATH = ".github/workflows/desktop.yml"
WINDOWS_BUILD_JOB_NAME = "Windows x64 / MSVC, visible window and installer"
RELEASE_PUBLISH_JOB_NAME = "Verify packages and publish GitHub Release"
EXPECTED_RELEASE_ACTOR = "github-actions[bot]"
UPDATE_FEED_RELPATH = "updates/latest-windows-x64.json"


class UpdateError(ValueError):
    """Fail-closed validation, provenance, or publication error."""


class NotFoundError(UpdateError):
    """HTTP 404 from an upstream API or feed endpoint."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise UpdateError(message)


def is_exact_int(value: Any) -> bool:
    return type(value) is int


def parse_semver(version: str) -> tuple[int, int, int]:
    require(isinstance(version, str) and STABLE_VERSION_RE.fullmatch(version) is not None,
            f"expected stable semantic version X.Y.Z, got {version!r}")
    major, minor, patch = version.split(".")
    return (int(major), int(minor), int(patch))


def split_direct_https_url(url: str) -> tuple[str, str]:
    """Match crates/updater/src/lib.rs split_url() grammar exactly."""
    if not isinstance(url, str) or len(url) > 2048 or not url.startswith("https://"):
        raise UpdateError(f"expected direct HTTPS URL, got {url!r}")
    rest = url.removeprefix("https://")
    host, sep, path = rest.partition("/")
    if not sep:
        path = ""
    if (
        "." not in host
        or len(host) > 253
        or any(
            not label
            or len(label) > 63
            or label.startswith("-")
            or label.endswith("-")
            or any(not (c in "abcdefghijklmnopqrstuvwxyz0123456789-") for c in label)
            for label in host.split(".")
        )
        or host.rsplit(".", 1)[-1].isdigit()
    ):
        raise UpdateError(f"invalid HTTPS host in URL: {url!r}")
    if path:
        for seg in path.split("/"):
            if (
                not seg
                or seg in (".", "..")
                or any(not (c.isascii() and (c.isalnum() or c in "-._")) for c in seg)
            ):
                raise UpdateError(f"invalid HTTPS path segment in URL: {url!r}")
    return host, path


def validate_origin(origin: str) -> str:
    host, path = split_direct_https_url(origin)
    require(path == "" and not origin.endswith("/"), f"artifact origin must not have a path: {origin!r}")
    return f"https://{host}"


def validate_artifact_prefix(prefix: str, expected_origin: str) -> str:
    expected_host, _ = split_direct_https_url(validate_origin(expected_origin))
    host, _ = split_direct_https_url(prefix)
    require(host == expected_host and not prefix.endswith("/"),
            f"artifact prefix {prefix!r} does not match expected origin {expected_origin!r}")
    return prefix


def validate_public_key_hex(pubkey_hex: str) -> str:
    require(isinstance(pubkey_hex, str) and HEX64_RE.fullmatch(pubkey_hex) is not None,
            "NOTEPADCP_UPDATE_PUBLIC_KEY must be 64 lowercase hex characters")
    return pubkey_hex


def validate_commit_sha(commit: str) -> str:
    require(isinstance(commit, str) and COMMIT_RE.fullmatch(commit) is not None,
            f"expected 40-char lowercase commit SHA, got {commit!r}")
    return commit


def validate_repo_slug(repo: str) -> str:
    require(isinstance(repo, str) and REPO_RE.fullmatch(repo) is not None,
            f"invalid GitHub repository slug: {repo!r}")
    return repo


def sha256_file(path: Path, max_bytes: int = MAX_FILE) -> tuple[int, str]:
    if not path.is_file() or path.is_symlink():
        raise UpdateError(f"expected regular non-symlink file: {path}")
    size = path.stat().st_size
    if not 0 < size <= max_bytes:
        raise UpdateError(f"unexpected file size ({size} bytes): {path}")
    with path.open("rb") as src:
        return size, hashlib.file_digest(src, "sha256").hexdigest()


def verify_windows_binaries(setup_path: Path, portable_path: Path) -> None:
    """Verify PE header for setup.exe and ZIP structure + NotepadCP.exe for portable."""
    with setup_path.open("rb") as src:
        if src.read(2) != b"MZ":
            raise UpdateError(f"installer does not start with MZ header: {setup_path.name}")
    with portable_path.open("rb") as src:
        if src.read(2) != b"PK":
            raise UpdateError(f"portable archive does not start with PK header: {portable_path.name}")
    try:
        with zipfile.ZipFile(portable_path) as archive:
            bad = archive.testzip()
            if bad is not None:
                raise UpdateError(f"corrupt ZIP entry {bad!r} in {portable_path.name}")
            names = set(archive.namelist())
            required = {"NotepadCP.exe", "LICENSE", "licenses/THIRD-PARTY-NOTICES.txt"}
            missing = required - names
            if missing:
                raise UpdateError(f"missing required entries in {portable_path.name}: {sorted(missing)}")
            if not archive.read("NotepadCP.exe")[:2] == b"MZ":
                raise UpdateError(f"NotepadCP.exe inside {portable_path.name} does not start with MZ")
    except zipfile.BadZipFile as exc:
        raise UpdateError(f"invalid portable ZIP {portable_path.name}: {exc}") from exc


def parse_checksum_lines(text: str, required_names: set[str] | None = None, exact_names: set[str] | None = None) -> dict[str, str]:
    rows: dict[str, str] = {}
    for line in text.splitlines():
        if not line:
            continue
        match = SHA_LINE_RE.fullmatch(line)
        if not match or match[2] in rows:
            raise UpdateError(f"malformed or duplicate SHA256SUMS line: {line!r}")
        rows[match[2]] = match[1]
    if exact_names is not None and set(rows) != exact_names:
        raise UpdateError(f"SHA256SUMS entries mismatch: got {sorted(rows)}, expected {sorted(exact_names)}")
    if required_names is not None and not required_names.issubset(rows):
        raise UpdateError(f"SHA256SUMS missing required entries: {sorted(required_names - set(rows))}")
    return rows


def verify_ci_bundle(bundle_dir: Path, version: str, commit: str) -> dict[str, dict[str, Any]]:
    """Verify an immutable NotepadCP-windows-x64-<commit> CI artifact directory."""
    parse_semver(version)
    validate_commit_sha(commit)
    base = f"NotepadCP-{version}-windows-x64"
    setup_name = f"{base}-setup.exe"
    portable_name = f"{base}.zip"
    expected = {setup_name, portable_name, "NotepadCP-source.zip"}

    checksums = bundle_dir / "SHA256SUMS"
    if not checksums.is_file() or checksums.is_symlink() or checksums.stat().st_size > 4096:
        raise UpdateError("invalid CI SHA256SUMS file")
    rows = parse_checksum_lines(checksums.read_text(encoding="ascii"), exact_names=expected)
    sizes: dict[str, int] = {}
    for name, expected_hash in rows.items():
        size, actual_hash = sha256_file(bundle_dir / name)
        if actual_hash != expected_hash:
            raise UpdateError(f"CI artifact checksum mismatch for {name}")
        sizes[name] = size

    try:
        with zipfile.ZipFile(bundle_dir / "NotepadCP-source.zip") as src_zip:
            if src_zip.testzip() is not None:
                raise UpdateError("corrupt NotepadCP-source.zip")
            if src_zip.comment.decode("ascii", errors="replace") != commit:
                raise UpdateError("NotepadCP-source.zip commit does not match authorized commit")
    except zipfile.BadZipFile as exc:
        raise UpdateError(f"invalid NotepadCP-source.zip: {exc}") from exc

    verify_windows_binaries(bundle_dir / setup_name, bundle_dir / portable_name)
    return {
        "installer": {"name": setup_name, "size": sizes[setup_name], "sha256": rows[setup_name]},
        "portable": {"name": portable_name, "size": sizes[portable_name], "sha256": rows[portable_name]},
    }


def _openssl(*args: str | Path) -> bytes:
    proc = subprocess.run(
        ["openssl", *map(str, args)],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    if proc.returncode != 0:
        detail = proc.stderr.decode("utf-8", errors="replace").strip()
        raise UpdateError(f"openssl failed ({args[0]}): {detail or proc.returncode}")
    return proc.stdout


def validate_manifest_dict(
    manifest: Any,
    expected_origin: str,
    *,
    now_unix: int | None = None,
    allow_expired: bool = False,
) -> dict[str, Any]:
    expected_host, _ = split_direct_https_url(validate_origin(expected_origin))
    require(isinstance(manifest, dict), "manifest must be a JSON object")
    expected_keys = {
        "schema", "platform", "sequence", "issued_unix",
        "expires_unix", "version", "installer", "portable",
    }
    require(set(manifest.keys()) == expected_keys,
            f"unexpected manifest fields: {sorted(manifest.keys())}")
    require(is_exact_int(manifest["schema"]) and manifest["schema"] == 1, "unsupported manifest schema")
    require(manifest["platform"] == "windows-x64", "unsupported manifest platform")
    seq = manifest["sequence"]
    require(is_exact_int(seq) and 0 < seq < 2**64, "invalid manifest sequence")
    issued = manifest["issued_unix"]
    expires = manifest["expires_unix"]
    require(is_exact_int(issued) and is_exact_int(expires) and issued > 0 and expires > issued,
            "invalid manifest timestamps")
    require(expires - issued <= MAX_WINDOW, "manifest validity window exceeds 14-day maximum")
    version = manifest["version"]
    parse_semver(version)

    for category, suffix in (("installer", "-setup.exe"), ("portable", ".zip")):
        art = manifest[category]
        require(isinstance(art, dict) and set(art.keys()) == {"url", "size", "sha256"},
                f"invalid {category} artifact fields")
        host, path = split_direct_https_url(art["url"])
        expected_name = f"NotepadCP-{version}-windows-x64{suffix}"
        require(host == expected_host and path.rsplit("/", 1)[-1] == expected_name,
                f"{category} URL does not match expected origin or filename: {art['url']!r}")
        require(is_exact_int(art["size"]) and 0 < art["size"] <= MAX_FILE,
                f"invalid {category} size")
        require(isinstance(art["sha256"], str) and HEX64_RE.fullmatch(art["sha256"]) is not None,
                f"invalid {category} sha256")

    if not allow_expired and now_unix is not None:
        require(issued <= now_unix < expires,
                f"manifest is not currently valid (now={now_unix}, issued={issued}, expires={expires})")
    return manifest


@dataclass(frozen=True)
class VerifiedEnvelope:
    raw_bytes: bytes
    payload_bytes: bytes
    manifest: dict[str, Any]
    signature_hex: str

    @property
    def envelope_sha256(self) -> str:
        return hashlib.sha256(self.raw_bytes).hexdigest()


def verify_envelope_bytes(
    raw_bytes: bytes,
    expected_pubkey_hex: str,
    expected_origin: str,
    *,
    now_unix: int | None = None,
    allow_expired: bool = False,
) -> VerifiedEnvelope:
    validate_public_key_hex(expected_pubkey_hex)
    validate_origin(expected_origin)
    require(0 < len(raw_bytes) <= MAX_ENVELOPE, "invalid update envelope size")
    try:
        envelope = json.loads(raw_bytes.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise UpdateError(f"invalid update envelope JSON: {exc}") from exc
    require(isinstance(envelope, dict) and set(envelope.keys()) == {"payload_hex", "signature_hex"},
            "unexpected update envelope fields")
    payload_hex = envelope["payload_hex"]
    signature_hex = envelope["signature_hex"]
    require(isinstance(payload_hex, str) and 0 < len(payload_hex) <= 2 * MAX_MANIFEST and len(payload_hex) % 2 == 0,
            "invalid payload_hex size")
    require(all(c in "0123456789abcdef" for c in payload_hex), "payload_hex must be lowercase hex")
    require(isinstance(signature_hex, str) and HEX128_RE.fullmatch(signature_hex) is not None,
            "signature_hex must be 128 lowercase hex characters")
    payload_bytes = bytes.fromhex(payload_hex)
    sig_bytes = bytes.fromhex(signature_hex)
    require(len(payload_bytes) <= MAX_MANIFEST and len(sig_bytes) == 64, "invalid payload or signature byte length")

    pub_der = ED25519_SPKI_PREFIX + bytes.fromhex(expected_pubkey_hex)
    with tempfile.TemporaryDirectory(prefix="notepadcp-verify-") as folder:
        temp = Path(folder)
        pub_file = temp / "pub.der"
        msg_file = temp / "message"
        sig_file = temp / "sig"
        pub_file.write_bytes(pub_der)
        msg_file.write_bytes(DOMAIN + payload_bytes)
        sig_file.write_bytes(sig_bytes)
        _openssl(
            "pkeyutl", "-verify",
            "-pubin", "-keyform", "DER",
            "-inkey", pub_file,
            "-rawin",
            "-in", msg_file,
            "-sigfile", sig_file,
        )

    try:
        manifest = json.loads(payload_bytes.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise UpdateError(f"invalid signed manifest JSON: {exc}") from exc
    validate_manifest_dict(manifest, expected_origin, now_unix=now_unix, allow_expired=allow_expired)
    return VerifiedEnvelope(
        raw_bytes=raw_bytes,
        payload_bytes=payload_bytes,
        manifest=manifest,
        signature_hex=signature_hex,
    )


def sign_manifest(
    manifest: dict[str, Any],
    expected_pubkey_hex: str,
    expected_origin: str,
    *,
    signing_pem: str | None = None,
    key_path: Path | None = None,
    now_unix: int | None = None,
) -> VerifiedEnvelope:
    validate_public_key_hex(expected_pubkey_hex)
    validate_origin(expected_origin)
    check_now = int(time.time()) if now_unix is None else now_unix
    validate_manifest_dict(manifest, expected_origin, now_unix=check_now, allow_expired=False)
    payload = json.dumps(manifest, separators=(",", ":"), sort_keys=True).encode("ascii")
    require(len(payload) <= MAX_MANIFEST, "serialized manifest exceeds maximum size")

    with tempfile.TemporaryDirectory(prefix="notepadcp-sign-") as folder:
        temp = Path(folder)
        key = key_path
        if key is None:
            require(bool(signing_pem), "protected Ed25519 signing secret is missing")
            key = temp / "key.pem"
            fd = os.open(key, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "w", encoding="ascii") as handle:
                handle.write(signing_pem)
        der = _openssl("pkey", "-in", key, "-pubout", "-outform", "DER")
        expected_der = ED25519_SPKI_PREFIX + bytes.fromhex(expected_pubkey_hex)
        require(der == expected_der, "Ed25519 private key does not match the pinned public key")
        msg_file = temp / "message"
        msg_file.write_bytes(DOMAIN + payload)
        sig = _openssl("pkeyutl", "-sign", "-inkey", key, "-rawin", "-in", msg_file)
        require(len(sig) == 64, "unexpected Ed25519 signature size")

    raw = (
        json.dumps({"payload_hex": payload.hex(), "signature_hex": sig.hex()}, separators=(",", ":"))
        + "\n"
    ).encode("ascii")
    return verify_envelope_bytes(
        raw,
        expected_pubkey_hex,
        expected_origin,
        now_unix=check_now,
        allow_expired=False,
    )


def validate_renewal_transition(
    previous: dict[str, Any],
    candidate: dict[str, Any],
    *,
    now_unix: int,
    min_sequence: int | None = None,
) -> None:
    require(candidate["version"] == previous["version"],
            f"renewal must preserve version {previous['version']}, got {candidate['version']}")
    require(candidate["installer"] == previous["installer"],
            "renewal must not alter installer URL, size, or SHA-256")
    require(candidate["portable"] == previous["portable"],
            "renewal must not alter portable URL, size, or SHA-256")
    require(candidate["sequence"] > previous["sequence"],
            f"renewal sequence {candidate['sequence']} must be strictly greater than {previous['sequence']}")
    if min_sequence is not None:
        require(candidate["sequence"] >= min_sequence,
                f"renewal sequence {candidate['sequence']} is below required minimum {min_sequence}")
    require(candidate["issued_unix"] >= previous["issued_unix"],
            "renewal issued_unix must not move backwards")
    require(candidate["expires_unix"] >= previous["expires_unix"],
            "renewal expires_unix must not move backwards")
    require(candidate["expires_unix"] - candidate["issued_unix"] <= MAX_WINDOW,
            "renewal validity window exceeds maximum")
    require(candidate["issued_unix"] <= now_unix < candidate["expires_unix"],
            "renewed metadata is not currently valid")


def validate_initial_release_transition(
    previous: dict[str, Any] | None,
    candidate: dict[str, Any],
    *,
    now_unix: int,
) -> None:
    require(candidate["issued_unix"] <= now_unix < candidate["expires_unix"],
            "signed metadata is not currently valid")
    if previous is None:
        return
    require(candidate["sequence"] > previous["sequence"],
            f"new sequence {candidate['sequence']} must be strictly greater than existing {previous['sequence']}")
    prev_ver = parse_semver(previous["version"])
    cand_ver = parse_semver(candidate["version"])
    if cand_ver == prev_ver:
        raise UpdateError(
            f"version {candidate['version']} is already published; use the renewal workflow "
            "instead of initial version signing"
        )
    require(cand_ver > prev_ver,
            f"refusing version rollback from {previous['version']} to {candidate['version']}")


class _NoRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise urllib.error.HTTPError(req.full_url, code, f"unexpected HTTP redirect ({code})", headers, fp)


class DirectHttpsClient:
    """Direct HTTPS client with zero redirects and strict byte bounds."""

    def __init__(self, timeout: int = 30) -> None:
        self.timeout = timeout
        self._opener = urllib.request.build_opener(_NoRedirectHandler())

    def fetch_bytes(self, url: str, max_bytes: int, *, no_cache: bool = True) -> bytes:
        split_direct_https_url(url)
        headers = {"Accept-Encoding": "identity", "User-Agent": "NotepadCP-Update-Verifier/1"}
        if no_cache:
            headers["Cache-Control"] = "no-cache"
            headers["Pragma"] = "no-cache"
        req = urllib.request.Request(url, headers=headers, method="GET")
        try:
            with self._opener.open(req, timeout=self.timeout) as resp:
                if resp.status != 200:
                    raise UpdateError(f"unexpected HTTP status {resp.status} for {url}")
                if resp.geturl() != url:
                    raise UpdateError(f"unexpected redirect for {url} -> {resp.geturl()}")
                encoding = resp.headers.get("Content-Encoding")
                if encoding and encoding.lower() != "identity":
                    raise UpdateError(f"unexpected Content-Encoding {encoding!r} for {url}")
                content_len = resp.headers.get("Content-Length")
                if content_len is not None:
                    try:
                        parsed_len = int(content_len)
                    except ValueError as exc:
                        raise UpdateError(f"invalid Content-Length for {url}") from exc
                    if parsed_len > max_bytes:
                        raise UpdateError(f"response exceeds max bytes ({parsed_len} > {max_bytes}) for {url}")
                data = resp.read(max_bytes + 1)
                if len(data) > max_bytes:
                    raise UpdateError(f"response body exceeds max bytes ({max_bytes}) for {url}")
                if content_len is not None and len(data) != int(content_len):
                    raise UpdateError(f"response length mismatch for {url}")
                return data
        except urllib.error.HTTPError as exc:
            if exc.code == 404:
                raise NotFoundError(f"direct HTTPS URL not found (404): {url}") from exc
            raise UpdateError(f"direct HTTPS fetch failed for {url}: HTTP {exc.code} {exc.reason}") from exc
        except urllib.error.URLError as exc:
            raise UpdateError(f"direct HTTPS fetch failed for {url}: {exc.reason}") from exc

    def verify_asset_stream(
        self,
        url: str,
        expected_size: int,
        expected_sha256: str,
        expected_magic: bytes,
    ) -> None:
        split_direct_https_url(url)
        require(0 < expected_size <= MAX_FILE, "invalid expected asset size")
        require(HEX64_RE.fullmatch(expected_sha256) is not None, "invalid expected asset sha256")
        req = urllib.request.Request(
            url,
            headers={"Accept-Encoding": "identity", "User-Agent": "NotepadCP-Update-Verifier/1"},
            method="GET",
        )
        try:
            with self._opener.open(req, timeout=max(self.timeout, 90)) as resp:
                if resp.status != 200:
                    raise UpdateError(f"unexpected HTTP status {resp.status} for {url}")
                if resp.geturl() != url:
                    raise UpdateError(f"unexpected redirect for {url}")
                encoding = resp.headers.get("Content-Encoding")
                if encoding and encoding.lower() != "identity":
                    raise UpdateError(f"unexpected Content-Encoding {encoding!r} for {url}")
                content_len = resp.headers.get("Content-Length")
                if content_len is not None:
                    try:
                        parsed_len = int(content_len)
                    except ValueError as exc:
                        raise UpdateError(f"invalid Content-Length for {url}") from exc
                    if parsed_len != expected_size:
                        raise UpdateError(
                            f"live asset Content-Length mismatch for {url}: {parsed_len} != {expected_size}"
                        )
                hasher = hashlib.sha256()
                total = 0
                prefix = bytearray()
                while True:
                    chunk = resp.read(65536)
                    if not chunk:
                        break
                    total += len(chunk)
                    if total > expected_size:
                        raise UpdateError(f"live asset exceeds expected size for {url}")
                    if len(prefix) < len(expected_magic):
                        need = len(expected_magic) - len(prefix)
                        prefix.extend(chunk[:need])
                    hasher.update(chunk)
                if total != expected_size:
                    raise UpdateError(f"live asset size mismatch for {url}: {total} != {expected_size}")
                if bytes(prefix) != expected_magic:
                    raise UpdateError(f"live asset header mismatch for {url}")
                actual_sha = hasher.hexdigest()
                if actual_sha != expected_sha256:
                    raise UpdateError(
                        f"live asset SHA-256 mismatch for {url}: {actual_sha} != {expected_sha256}"
                    )
        except urllib.error.HTTPError as exc:
            raise UpdateError(f"live asset fetch failed for {url}: HTTP {exc.code} {exc.reason}") from exc
        except urllib.error.URLError as exc:
            raise UpdateError(f"live asset fetch failed for {url}: {exc.reason}") from exc


class GitHubClient:
    """Minimal read-only GitHub REST API client that never leaks auth across repos or redirects."""

    def __init__(
        self,
        token: str | None = None,
        api_base: str = "https://api.github.com",
        timeout: int = 30,
        scoped_repo: str | None = None,
    ) -> None:
        self.token = token or ""
        self.api_base = api_base.rstrip("/")
        self.timeout = timeout
        self.scoped_repo = scoped_repo
        self._no_redirect = urllib.request.build_opener(_NoRedirectHandler())

    def _should_send_auth(self, path: str) -> bool:
        if not self.token:
            return False
        if not self.scoped_repo:
            return True
        clean = path.lstrip("/")
        prefix = f"repos/{self.scoped_repo}"
        return clean == prefix or clean.startswith(prefix + "/")

    def _headers(self, accept: str = "application/vnd.github+json", *, include_auth: bool = True) -> dict[str, str]:
        headers = {
            "Accept": accept,
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "NotepadCP-Update-Verifier/1",
        }
        if include_auth and self.token:
            headers["Authorization"] = f"Bearer {self.token}"
        return headers

    def api_json(self, path: str) -> Any:
        url = f"{self.api_base}/{path.lstrip('/')}"
        req = urllib.request.Request(
            url,
            headers=self._headers(include_auth=self._should_send_auth(path)),
            method="GET",
        )
        try:
            with self._no_redirect.open(req, timeout=self.timeout) as resp:
                if resp.status != 200:
                    raise UpdateError(f"GitHub API {path} returned HTTP {resp.status}")
                return json.loads(resp.read().decode("utf-8"))
        except urllib.error.HTTPError as exc:
            if exc.code == 404:
                raise NotFoundError(f"GitHub API 404: {path}") from exc
            raise UpdateError(f"GitHub API error for {path}: HTTP {exc.code} {exc.reason}") from exc
        except urllib.error.URLError as exc:
            raise UpdateError(f"GitHub API request failed for {path}: {exc.reason}") from exc

    def download_binary(self, path: str, dest: Path, max_bytes: int, accept: str = "application/octet-stream") -> int:
        url = f"{self.api_base}/{path.lstrip('/')}"
        req = urllib.request.Request(
            url,
            headers=self._headers(accept=accept, include_auth=self._should_send_auth(path)),
            method="GET",
        )
        redirect_url: str | None = None
        try:
            with self._no_redirect.open(req, timeout=max(self.timeout, 90)) as resp:
                if resp.status != 200:
                    raise UpdateError(f"GitHub binary download {path} returned HTTP {resp.status}")
                return _stream_to_file(resp, dest, max_bytes, url)
        except urllib.error.HTTPError as exc:
            if exc.code in (301, 302, 303, 307, 308):
                redirect_url = exc.headers.get("Location")
                if not redirect_url or not redirect_url.startswith("https://"):
                    raise UpdateError(f"invalid redirect location for {path}") from exc
            elif exc.code == 404:
                raise NotFoundError(f"GitHub binary not found (404): {path}") from exc
            else:
                raise UpdateError(f"GitHub download failed for {path}: HTTP {exc.code} {exc.reason}") from exc
        except urllib.error.URLError as exc:
            raise UpdateError(f"GitHub download failed for {path}: {exc.reason}") from exc

        # Follow the signed blob URL without sending GitHub Authorization headers.
        blob_req = urllib.request.Request(
            redirect_url,
            headers={"Accept": accept, "User-Agent": "NotepadCP-Update-Verifier/1"},
            method="GET",
        )
        try:
            with self._no_redirect.open(blob_req, timeout=max(self.timeout, 120)) as resp:
                if resp.status != 200:
                    raise UpdateError(f"GitHub blob download returned HTTP {resp.status} for {path}")
                return _stream_to_file(resp, dest, max_bytes, redirect_url)
        except urllib.error.HTTPError as exc:
            raise UpdateError(f"GitHub blob download failed for {path}: HTTP {exc.code} {exc.reason}") from exc
        except urllib.error.URLError as exc:
            raise UpdateError(f"GitHub blob download failed for {path}: {exc.reason}") from exc


def _stream_to_file(resp: Any, dest: Path, max_bytes: int, label: str) -> int:
    content_len = resp.headers.get("Content-Length")
    if content_len is not None:
        try:
            parsed_len = int(content_len)
        except ValueError as exc:
            raise UpdateError(f"invalid Content-Length for {label}") from exc
        if parsed_len > max_bytes:
            raise UpdateError(f"download exceeds max bytes ({parsed_len} > {max_bytes}) for {label}")
    total = 0
    with dest.open("wb") as out:
        while True:
            chunk = resp.read(65536)
            if not chunk:
                break
            total += len(chunk)
            if total > max_bytes:
                raise UpdateError(f"download body exceeds max bytes ({max_bytes}) for {label}")
            out.write(chunk)
    return total


def _decode_github_file_contents(obj: dict[str, Any], label: str) -> bytes:
    require(isinstance(obj, dict) and obj.get("encoding") == "base64" and isinstance(obj.get("content"), str),
            f"unexpected GitHub contents payload for {label}")
    try:
        return base64.b64decode(obj["content"], validate=False)
    except Exception as exc:
        raise UpdateError(f"failed to decode base64 contents for {label}: {exc}") from exc


def verify_repository_main(api: GitHubClient, repo: str, expected_main_sha: str) -> None:
    validate_repo_slug(repo)
    validate_commit_sha(expected_main_sha)
    repo_meta = api.api_json(f"repos/{repo}")
    require(repo_meta.get("default_branch") == "main",
            f"repository {repo} default_branch must be 'main', got {repo_meta.get('default_branch')!r}")
    main_ref = api.api_json(f"repos/{repo}/git/ref/heads/main")
    obj = main_ref.get("object") or {}
    require(
        main_ref.get("ref") == "refs/heads/main"
        and obj.get("type") == "commit"
        and obj.get("sha") == expected_main_sha,
        f"main branch SHA mismatch: expected {expected_main_sha}, got {obj.get('sha')!r}",
    )


def resolve_stable_tag(api: GitHubClient, repo: str, version: str) -> str:
    """Resolve v<version> tag to commit SHA, confirm main lineage and Cargo.toml at that SHA."""
    validate_repo_slug(repo)
    parse_semver(version)
    tag = f"v{version}"
    tag_ref = api.api_json(f"repos/{repo}/git/ref/tags/{tag}")
    require(tag_ref.get("ref") == f"refs/tags/{tag}", f"unexpected tag ref: {tag_ref.get('ref')!r}")
    obj = tag_ref.get("object") or {}
    obj_type = obj.get("type")
    obj_sha = obj.get("sha")
    validate_commit_sha(obj_sha)

    if obj_type == "commit":
        release_sha = obj_sha
    elif obj_type == "tag":
        tag_obj = api.api_json(f"repos/{repo}/git/tags/{obj_sha}")
        inner = tag_obj.get("object") or {}
        require(
            tag_obj.get("tag") == tag and inner.get("type") == "commit",
            f"annotated tag {tag} metadata mismatch",
        )
        release_sha = validate_commit_sha(inner.get("sha"))
    else:
        raise UpdateError(f"unsupported tag object type {obj_type!r} for {tag}")

    # Verify release_sha is on main's history without requiring main == release_sha.
    comparison = api.api_json(f"repos/{repo}/compare/main...{release_sha}")
    require(
        comparison.get("ahead_by") == 0 and comparison.get("status") in ("identical", "behind"),
        f"tag {tag} commit {release_sha} is not an ancestor of main "
        f"(status={comparison.get('status')!r}, ahead_by={comparison.get('ahead_by')!r})",
    )

    cargo_payload = api.api_json(f"repos/{repo}/contents/Cargo.toml?ref={release_sha}")
    cargo_bytes = _decode_github_file_contents(cargo_payload, f"Cargo.toml@{release_sha}")
    try:
        cargo = tomllib.loads(cargo_bytes.decode("utf-8"))
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
        raise UpdateError(f"invalid Cargo.toml at {release_sha}: {exc}") from exc
    cargo_version = cargo.get("package", {}).get("version")
    require(cargo_version == version,
            f"Cargo.toml at tag {tag} ({release_sha}) has version {cargo_version!r}, expected {version!r}")
    return release_sha


def _extract_safe_ci_zip(zip_path: Path, dest_dir: Path, expected_names: set[str]) -> None:
    dest_dir.mkdir(parents=True, exist_ok=True)
    extracted: set[str] = set()
    try:
        with zipfile.ZipFile(zip_path) as archive:
            if archive.testzip() is not None:
                raise UpdateError("corrupt CI artifact ZIP")
            for info in archive.infolist():
                if info.is_dir():
                    continue
                if "/" in info.filename or "\\" in info.filename or info.filename in (".", ".."):
                    raise UpdateError(f"unexpected path in CI artifact ZIP: {info.filename!r}")
                mode = (info.external_attr >> 16) & 0o170000
                if mode == 0o120000:
                    raise UpdateError(f"symlink entry forbidden in CI artifact ZIP: {info.filename!r}")
                if info.filename not in expected_names:
                    raise UpdateError(f"unexpected file in CI artifact ZIP: {info.filename!r}")
                if info.filename in extracted:
                    raise UpdateError(f"duplicate file in CI artifact ZIP: {info.filename!r}")
                if info.file_size > MAX_FILE:
                    raise UpdateError(f"oversized file in CI artifact ZIP: {info.filename!r}")
                out_path = dest_dir / info.filename
                with archive.open(info) as src, out_path.open("wb") as dst:
                    total = 0
                    while True:
                        chunk = src.read(65536)
                        if not chunk:
                            break
                        total += len(chunk)
                        if total > MAX_FILE:
                            raise UpdateError(f"extracted file exceeds limit: {info.filename!r}")
                        dst.write(chunk)
                extracted.add(info.filename)
    except zipfile.BadZipFile as exc:
        raise UpdateError(f"invalid CI artifact ZIP: {exc}") from exc
    require(extracted == expected_names,
            f"CI artifact ZIP entries mismatch: got {sorted(extracted)}, expected {sorted(expected_names)}")


@dataclass(frozen=True)
class BuildProvenance:
    run_id: int
    html_url: str
    artifact_checked: bool
    ci_assets: dict[str, dict[str, Any]] | None


def _matches_desktop_run(run: dict[str, Any], repo: str, tag: str, release_sha: str) -> bool:
    return (
        run.get("head_sha") == release_sha
        and run.get("head_branch") == tag
        and run.get("path") == DESKTOP_WORKFLOW_PATH
        and run.get("event") == "push"
        and run.get("status") == "completed"
        and run.get("conclusion") == "success"
        and (run.get("repository") or {}).get("full_name") == repo
        and (run.get("head_repository") or {}).get("full_name") == repo
    )


def verify_build_workflow_run(
    api: GitHubClient,
    repo: str,
    version: str,
    release_sha: str,
    work_dir: Path,
    *,
    run_id: int | None = None,
    require_release_job: bool = True,
    require_artifact: bool = False,
) -> BuildProvenance:
    validate_repo_slug(repo)
    parse_semver(version)
    validate_commit_sha(release_sha)
    tag = f"v{version}"

    matched_run: dict[str, Any] | None = None
    if run_id is not None:
        require(is_exact_int(run_id) and run_id > 0, f"invalid workflow run_id: {run_id!r}")
        candidate = api.api_json(f"repos/{repo}/actions/runs/{run_id}")
        require(
            _matches_desktop_run(candidate, repo, tag, release_sha),
            f"workflow run {run_id} does not match trusted {DESKTOP_WORKFLOW_PATH} tag build "
            f"for {tag}@{release_sha}",
        )
        matched_run = candidate
    else:
        for page in range(1, 11):
            qs = urllib.parse.urlencode({
                "branch": tag,
                "event": "push",
                "status": "completed",
                "per_page": 100,
                "page": page,
            })
            runs_resp = api.api_json(f"repos/{repo}/actions/workflows/desktop.yml/runs?{qs}")
            runs = runs_resp.get("workflow_runs") or []
            for candidate in runs:
                if _matches_desktop_run(candidate, repo, tag, release_sha):
                    matched_run = candidate
                    break
            if matched_run is not None or len(runs) < 100:
                break
        require(
            matched_run is not None,
            f"no successful {DESKTOP_WORKFLOW_PATH} tag build found for {tag}@{release_sha}",
        )

    verified_run_id = matched_run["id"]
    require(is_exact_int(verified_run_id) and verified_run_id > 0, "invalid matched workflow run id")

    # Verify required jobs inside that exact workflow run succeeded.
    jobs_by_name: dict[str, dict[str, Any]] = {}
    for page in range(1, 6):
        jobs_resp = api.api_json(f"repos/{repo}/actions/runs/{verified_run_id}/jobs?per_page=100&page={page}")
        jobs = jobs_resp.get("jobs") or []
        for job in jobs:
            name = job.get("name")
            if isinstance(name, str):
                jobs_by_name[name] = job
        if len(jobs) < 100:
            break

    required_jobs = [WINDOWS_BUILD_JOB_NAME]
    if require_release_job:
        required_jobs.append(RELEASE_PUBLISH_JOB_NAME)
    for job_name in required_jobs:
        job = jobs_by_name.get(job_name)
        require(
            job is not None and job.get("status") == "completed" and job.get("conclusion") == "success",
            f"required job {job_name!r} did not succeed in desktop run {verified_run_id}",
        )

    # Inspect CI artifacts: required for initial signing, optional cross-check for renewal
    # so renewal keeps working long after 30-day CI artifact retention expires.
    artifact_name = f"NotepadCP-windows-x64-{release_sha}"
    artifacts_resp = api.api_json(f"repos/{repo}/actions/runs/{verified_run_id}/artifacts?per_page=100")
    matching_artifacts = [
        item for item in (artifacts_resp.get("artifacts") or [])
        if item.get("name") == artifact_name
        and item.get("expired") is False
        and is_exact_int(item.get("size_in_bytes"))
        and 0 < item["size_in_bytes"] <= MAX_FILE
    ]
    if require_artifact:
        require(
            len(matching_artifacts) == 1,
            f"expected exactly 1 unexpired CI artifact {artifact_name!r} in run {verified_run_id}, "
            f"found {len(matching_artifacts)}",
        )

    ci_assets: dict[str, dict[str, Any]] | None = None
    artifact_checked = False
    if len(matching_artifacts) == 1:
        artifact = matching_artifacts[0]
        artifact_id = artifact["id"]
        require(is_exact_int(artifact_id) and artifact_id > 0, "invalid CI artifact id")
        zip_path = work_dir / f"ci-artifact-{artifact_id}.zip"
        api.download_binary(
            f"repos/{repo}/actions/artifacts/{artifact_id}/zip",
            zip_path,
            max_bytes=MAX_FILE,
            accept="application/vnd.github+json",
        )
        bundle_dir = work_dir / "verified-ci-bundle"
        base = f"NotepadCP-{version}-windows-x64"
        _extract_safe_ci_zip(
            zip_path,
            bundle_dir,
            {"SHA256SUMS", f"{base}-setup.exe", f"{base}.zip", "NotepadCP-source.zip"},
        )
        ci_assets = verify_ci_bundle(bundle_dir, version, release_sha)
        artifact_checked = True
    elif len(matching_artifacts) > 1:
        raise UpdateError(f"ambiguous duplicate CI artifacts {artifact_name!r} in run {verified_run_id}")

    return BuildProvenance(
        run_id=verified_run_id,
        html_url=str(matched_run.get("html_url") or f"https://github.com/{repo}/actions/runs/{verified_run_id}"),
        artifact_checked=artifact_checked,
        ci_assets=ci_assets,
    )


def verify_published_release_assets(
    api: GitHubClient,
    repo: str,
    version: str,
    release_sha: str,
    work_dir: Path,
) -> dict[str, dict[str, Any]]:
    """Verify the permanent GitHub Release for v<version> and its Windows x64 assets."""
    validate_repo_slug(repo)
    parse_semver(version)
    validate_commit_sha(release_sha)
    tag = f"v{version}"

    release = api.api_json(f"repos/{repo}/releases/tags/{tag}")
    require(release.get("draft") is False, f"GitHub Release {tag} must not be a draft")
    require(release.get("prerelease") is False, f"GitHub Release {tag} must not be a prerelease")
    require(release.get("tag_name") == tag, f"GitHub Release tag_name mismatch: {release.get('tag_name')!r}")
    require(
        release.get("target_commitish") == release_sha,
        f"GitHub Release {tag} target_commitish {release.get('target_commitish')!r} != tag commit {release_sha}",
    )
    author_login = (release.get("author") or {}).get("login")
    require(
        author_login == EXPECTED_RELEASE_ACTOR,
        f"GitHub Release {tag} author {author_login!r} != {EXPECTED_RELEASE_ACTOR!r}",
    )

    assets = release.get("assets") or []
    by_name: dict[str, dict[str, Any]] = {}
    for asset in assets:
        name = asset.get("name")
        require(isinstance(name, str) and name not in by_name, f"duplicate or invalid release asset name: {name!r}")
        by_name[name] = asset

    setup_name = f"NotepadCP-{version}-windows-x64-setup.exe"
    portable_name = f"NotepadCP-{version}-windows-x64.zip"
    required_release_files = {setup_name, portable_name, "SHA256SUMS"}
    require(
        required_release_files.issubset(by_name),
        f"GitHub Release {tag} missing required assets: {sorted(required_release_files - set(by_name))}",
    )
    for name, asset in by_name.items():
        require(asset.get("state") == "uploaded", f"release asset {name} state is {asset.get('state')!r}")
        uploader = (asset.get("uploader") or {}).get("login")
        require(
            uploader == EXPECTED_RELEASE_ACTOR,
            f"release asset {name} uploader {uploader!r} != {EXPECTED_RELEASE_ACTOR!r}",
        )

    rel_dir = work_dir / "verified-release-assets"
    rel_dir.mkdir(parents=True, exist_ok=True)
    for name in ("SHA256SUMS", setup_name, portable_name):
        asset = by_name[name]
        asset_id = asset.get("id")
        asset_size = asset.get("size")
        limit = MAX_CHECKSUMS_BYTES if name == "SHA256SUMS" else MAX_FILE
        require(is_exact_int(asset_id) and asset_id > 0, f"invalid release asset id for {name}")
        require(is_exact_int(asset_size) and 0 < asset_size <= limit, f"invalid release asset size for {name}")
        dest = rel_dir / name
        downloaded = api.download_binary(f"repos/{repo}/releases/assets/{asset_id}", dest, max_bytes=limit)
        require(downloaded == asset_size, f"release asset {name} size mismatch ({downloaded} != {asset_size})")
        digest = asset.get("digest")
        if digest is not None:
            require(isinstance(digest, str) and digest.startswith("sha256:"),
                    f"unexpected release asset digest format for {name}: {digest!r}")
            _, actual_hash = sha256_file(dest, max_bytes=limit)
            require(
                digest == f"sha256:{actual_hash}",
                f"release asset {name} digest mismatch vs GitHub API digest",
            )

    sums_text = (rel_dir / "SHA256SUMS").read_text(encoding="ascii")
    expected_binary_names = set(by_name.keys()) - {"SHA256SUMS"}
    rows = parse_checksum_lines(sums_text, exact_names=expected_binary_names)

    result: dict[str, dict[str, Any]] = {}
    for category, name in (("installer", setup_name), ("portable", portable_name)):
        size, actual_hash = sha256_file(rel_dir / name)
        require(actual_hash == rows[name], f"release asset {name} does not match release SHA256SUMS")
        result[category] = {"name": name, "size": size, "sha256": actual_hash}

    verify_windows_binaries(rel_dir / setup_name, rel_dir / portable_name)
    return result


@dataclass(frozen=True)
class RenewalEvaluation:
    should_renew: bool
    reason: str
    version: str
    live_sequence: int
    repo_sequence: int
    previous_sequence: int
    next_sequence: int
    issued_unix: int
    expires_unix: int
    remaining_seconds: int
    authoritative_manifest: dict[str, Any]
    release_sha: str | None = None
    build_run_id: int | None = None
    build_run_url: str | None = None
    ci_artifact_checked: bool | None = None
    newer_release_tag: str | None = None


def read_website_repo_feed(
    api: GitHubClient,
    website_repo: str,
    expected_pubkey_hex: str,
    expected_origin: str,
    *,
    allow_expired: bool = True,
    now_unix: int | None = None,
) -> VerifiedEnvelope:
    validate_repo_slug(website_repo)
    payload = api.api_json(f"repos/{website_repo}/contents/{UPDATE_FEED_RELPATH}?ref=main")
    raw = _decode_github_file_contents(payload, f"{website_repo}:{UPDATE_FEED_RELPATH}")
    return verify_envelope_bytes(
        raw,
        expected_pubkey_hex,
        expected_origin,
        now_unix=now_unix,
        allow_expired=allow_expired,
    )


def evaluate_renewal(
    *,
    api: GitHubClient,
    https: DirectHttpsClient,
    repo: str,
    main_sha: str,
    website_repo: str,
    feed_url: str,
    expected_origin: str,
    expected_pubkey_hex: str,
    website_feed_path: Path | None = None,
    requested_version: str = "",
    min_remaining_hours: int = 72,
    force: bool = False,
    dry_run: bool = False,
    now_unix: int | None = None,
) -> RenewalEvaluation:
    validate_repo_slug(repo)
    validate_repo_slug(website_repo)
    validate_commit_sha(main_sha)
    origin = validate_origin(expected_origin)
    validate_public_key_hex(expected_pubkey_hex)
    split_direct_https_url(feed_url)
    require(is_exact_int(min_remaining_hours) and 1 <= min_remaining_hours <= 168,
            f"min_remaining_hours must be between 1 and 168, got {min_remaining_hours!r}")
    now = int(time.time()) if now_unix is None else now_unix

    verify_repository_main(api, repo, main_sha)

    live_raw = https.fetch_bytes(feed_url, MAX_ENVELOPE, no_cache=True)
    live_env = verify_envelope_bytes(live_raw, expected_pubkey_hex, origin, allow_expired=True)
    if website_feed_path is not None:
        require(website_feed_path.is_file() and not website_feed_path.is_symlink(),
                f"website feed file missing: {website_feed_path}")
        repo_env = verify_envelope_bytes(
            website_feed_path.read_bytes(), expected_pubkey_hex, origin, allow_expired=True
        )
    else:
        repo_env = read_website_repo_feed(api, website_repo, expected_pubkey_hex, origin, allow_expired=True)

    live_m = live_env.manifest
    repo_m = repo_env.manifest
    require(
        repo_m["version"] == live_m["version"]
        and repo_m["installer"] == live_m["installer"]
        and repo_m["portable"] == live_m["portable"],
        "website repository feed and live Pages feed disagree on version or artifacts",
    )
    require(
        repo_m["sequence"] >= live_m["sequence"],
        f"website repository sequence ({repo_m['sequence']}) is behind live feed ({live_m['sequence']})",
    )

    authoritative = repo_m
    version = authoritative["version"]
    if requested_version:
        parse_semver(requested_version)
        require(
            requested_version == version,
            f"requested version {requested_version!r} does not match currently published feed version {version!r}; "
            "use initial release signing for a newer version",
        )

    require(
        now >= authoritative["issued_unix"],
        f"system clock ({now}) is earlier than current manifest issued_unix ({authoritative['issued_unix']})",
    )
    remaining_seconds = authoritative["expires_unix"] - now
    threshold_seconds = min_remaining_hours * 3600
    next_sequence = max(live_m["sequence"], repo_m["sequence"]) + 1

    if not force and remaining_seconds > threshold_seconds:
        if repo_m["sequence"] == live_m["sequence"]:
            require(
                live_m["issued_unix"] <= now < live_m["expires_unix"],
                "live feed is unexpectedly expired",
            )
        reason = (
            f"Metadata for v{version} (sequence={authoritative['sequence']}) still has "
            f"{remaining_seconds / 3600:.2f}h remaining (> {min_remaining_hours}h threshold)."
        )
        if not dry_run:
            return RenewalEvaluation(
                should_renew=False,
                reason=reason,
                version=version,
                live_sequence=live_m["sequence"],
                repo_sequence=repo_m["sequence"],
                previous_sequence=authoritative["sequence"],
                next_sequence=next_sequence,
                issued_unix=authoritative["issued_unix"],
                expires_unix=authoritative["expires_unix"],
                remaining_seconds=remaining_seconds,
                authoritative_manifest=authoritative,
            )

    should_renew = force or (remaining_seconds <= threshold_seconds)
    if force:
        reason = f"Forced renewal requested for v{version} (current sequence={authoritative['sequence']})."
    elif remaining_seconds <= 0:
        reason = f"Metadata for v{version} has expired ({-remaining_seconds / 3600:.2f}h ago); renewing immediately."
    elif remaining_seconds <= threshold_seconds:
        reason = (
            f"Metadata for v{version} has {remaining_seconds / 3600:.2f}h remaining "
            f"(<= {min_remaining_hours}h threshold); renewing."
        )
    else:
        reason = (
            f"Dry run provenance verification succeeded for v{version}; "
            f"{remaining_seconds / 3600:.2f}h remaining (> {min_remaining_hours}h threshold)."
        )

    # Full authoritative verification before allowing any signing or publishing.
    release_sha = resolve_stable_tag(api, repo, version)
    with tempfile.TemporaryDirectory(prefix="notepadcp-renew-verify-") as folder:
        work_dir = Path(folder)
        release_assets = verify_published_release_assets(api, repo, version, release_sha, work_dir)
        build = verify_build_workflow_run(
            api,
            repo,
            version,
            release_sha,
            work_dir,
            require_release_job=True,
            require_artifact=False,
        )

    for category, magic in (("installer", b"MZ"), ("portable", b"PK")):
        feed_art = authoritative[category]
        rel_art = release_assets[category]
        require(
            feed_art["size"] == rel_art["size"] and feed_art["sha256"] == rel_art["sha256"],
            f"existing signed feed {category} does not match official GitHub Release asset",
        )
        if build.ci_assets is not None:
            ci_art = build.ci_assets[category]
            require(
                ci_art["size"] == rel_art["size"] and ci_art["sha256"] == rel_art["sha256"],
                f"unexpired CI artifact {category} does not match official GitHub Release asset",
            )
        https.verify_asset_stream(
            feed_art["url"],
            expected_size=rel_art["size"],
            expected_sha256=rel_art["sha256"],
            expected_magic=magic,
        )

    newer_tag: str | None = None
    try:
        latest_rel = api.api_json(f"repos/{repo}/releases/latest")
        tag_name = latest_rel.get("tag_name")
        if isinstance(tag_name, str) and tag_name.startswith("v"):
            cand_ver = tag_name.removeprefix("v")
            if STABLE_VERSION_RE.fullmatch(cand_ver) and parse_semver(cand_ver) > parse_semver(version):
                newer_tag = tag_name
    except UpdateError:
        pass

    return RenewalEvaluation(
        should_renew=should_renew,
        reason=reason,
        version=version,
        live_sequence=live_m["sequence"],
        repo_sequence=repo_m["sequence"],
        previous_sequence=authoritative["sequence"],
        next_sequence=next_sequence,
        issued_unix=authoritative["issued_unix"],
        expires_unix=authoritative["expires_unix"],
        remaining_seconds=remaining_seconds,
        authoritative_manifest=authoritative,
        release_sha=release_sha,
        build_run_id=build.run_id,
        build_run_url=build.html_url,
        ci_artifact_checked=build.artifact_checked,
        newer_release_tag=newer_tag,
    )


def renew_and_sign(
    *,
    api: GitHubClient,
    https: DirectHttpsClient,
    repo: str,
    main_sha: str,
    website_repo: str,
    feed_url: str,
    expected_origin: str,
    expected_pubkey_hex: str,
    output_path: Path,
    receipt_path: Path | None = None,
    website_feed_path: Path | None = None,
    requested_version: str = "",
    min_remaining_hours: int = 72,
    force: bool = False,
    signing_pem: str | None = None,
    key_path: Path | None = None,
    now_unix: int | None = None,
) -> tuple[RenewalEvaluation, VerifiedEnvelope]:
    now = int(time.time()) if now_unix is None else now_unix
    evaluation = evaluate_renewal(
        api=api,
        https=https,
        repo=repo,
        main_sha=main_sha,
        website_repo=website_repo,
        feed_url=feed_url,
        expected_origin=expected_origin,
        expected_pubkey_hex=expected_pubkey_hex,
        website_feed_path=website_feed_path,
        requested_version=requested_version,
        min_remaining_hours=min_remaining_hours,
        force=force,
        dry_run=False,
        now_unix=now,
    )
    require(evaluation.should_renew, f"renewal not needed: {evaluation.reason}")
    new_manifest = {
        "schema": 1,
        "platform": "windows-x64",
        "sequence": evaluation.next_sequence,
        "issued_unix": now,
        "expires_unix": now + VALIDITY_SECONDS,
        "version": evaluation.version,
        "installer": dict(evaluation.authoritative_manifest["installer"]),
        "portable": dict(evaluation.authoritative_manifest["portable"]),
    }
    validate_renewal_transition(
        evaluation.authoritative_manifest,
        new_manifest,
        now_unix=now,
        min_sequence=evaluation.next_sequence,
    )
    signed = sign_manifest(
        new_manifest,
        expected_pubkey_hex,
        expected_origin,
        signing_pem=signing_pem,
        key_path=key_path,
        now_unix=now,
    )
    _atomic_write_bytes(output_path, signed.raw_bytes)
    if receipt_path is not None:
        receipt = {
            "mode": "renewal",
            "version": evaluation.version,
            "release_sha": evaluation.release_sha,
            "build_run_id": evaluation.build_run_id,
            "build_run_url": evaluation.build_run_url,
            "ci_artifact_checked": evaluation.ci_artifact_checked,
            "previous_sequence": evaluation.previous_sequence,
            "sequence": signed.manifest["sequence"],
            "issued_unix": signed.manifest["issued_unix"],
            "expires_unix": signed.manifest["expires_unix"],
            "installer": signed.manifest["installer"],
            "portable": signed.manifest["portable"],
            "envelope_sha256": signed.envelope_sha256,
        }
        _atomic_write_bytes(
            receipt_path,
            (json.dumps(receipt, indent=2, sort_keys=True) + "\n").encode("utf-8"),
        )
    return evaluation, signed


def verify_initial_release_inputs(
    *,
    api: GitHubClient,
    https: DirectHttpsClient,
    repo: str,
    main_sha: str,
    website_repo: str,
    feed_url: str,
    expected_origin: str,
    expected_pubkey_hex: str,
    version: str,
    run_id: int,
    sequence: int,
    artifact_prefix: str,
    bundle_output_dir: Path,
    website_feed_path: Path | None = None,
) -> dict[str, Any]:
    """Verify tag, build run, CI bundle, and anti-rollback rules for initial version signing."""
    validate_repo_slug(repo)
    validate_repo_slug(website_repo)
    validate_commit_sha(main_sha)
    origin = validate_origin(expected_origin)
    validate_artifact_prefix(artifact_prefix, origin)
    validate_public_key_hex(expected_pubkey_hex)
    parse_semver(version)
    require(is_exact_int(sequence) and 0 < sequence < 2**64, f"invalid sequence: {sequence!r}")

    verify_repository_main(api, repo, main_sha)
    release_sha = resolve_stable_tag(api, repo, version)

    # Enforce strict monotonic sequence and strictly newer version against any existing feed.
    existing_manifests: list[dict[str, Any]] = []
    if feed_url:
        try:
            live_raw = https.fetch_bytes(feed_url, MAX_ENVELOPE, no_cache=True)
            existing_manifests.append(
                verify_envelope_bytes(live_raw, expected_pubkey_hex, origin, allow_expired=True).manifest
            )
        except NotFoundError:
            pass
    if website_feed_path is not None and website_feed_path.exists():
        require(website_feed_path.is_file() and not website_feed_path.is_symlink(),
                f"invalid website feed file: {website_feed_path}")
        existing_manifests.append(
            verify_envelope_bytes(
                website_feed_path.read_bytes(), expected_pubkey_hex, origin, allow_expired=True
            ).manifest
        )
    elif website_feed_path is None:
        try:
            repo_env = read_website_repo_feed(api, website_repo, expected_pubkey_hex, origin, allow_expired=True)
            existing_manifests.append(repo_env.manifest)
        except NotFoundError:
            pass

    for existing in existing_manifests:
        require(
            sequence > existing["sequence"],
            f"requested sequence {sequence} must be strictly greater than existing sequence {existing['sequence']}",
        )
        prev_ver = parse_semver(existing["version"])
        new_ver = parse_semver(version)
        if new_ver == prev_ver:
            raise UpdateError(
                f"version {version} is already published on the feed; "
                "use 'Renew Windows update metadata' instead of initial signing"
            )
        require(
            new_ver > prev_ver,
            f"refusing version downgrade from {existing['version']} to {version}",
        )

    bundle_output_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="notepadcp-init-ci-") as folder:
        work_dir = Path(folder)
        build = verify_build_workflow_run(
            api,
            repo,
            version,
            release_sha,
            work_dir,
            run_id=run_id,
            require_release_job=False,
            require_artifact=True,
        )
        src_bundle = work_dir / "verified-ci-bundle"
        for item in src_bundle.iterdir():
            dst = bundle_output_dir / item.name
            dst.write_bytes(item.read_bytes())

    verify_ci_bundle(bundle_output_dir, version, release_sha)
    return {
        "version": version,
        "release_sha": release_sha,
        "run_id": build.run_id,
        "sequence": sequence,
        "artifact_prefix": artifact_prefix,
    }


def _atomic_write_bytes(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}.", suffix=".tmp")
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())
        os.chmod(tmp_path, 0o644)
        os.replace(tmp_path, path)
    except BaseException:
        try:
            tmp_path.unlink(missing_ok=True)
        except OSError:
            pass
        raise


def _resolve_website_asset_path(website_dir: Path, url: str, expected_origin: str) -> Path:
    expected_host, _ = split_direct_https_url(validate_origin(expected_origin))
    host, rel_path = split_direct_https_url(url)
    require(host == expected_host and rel_path.startswith("updates/"),
            f"asset URL must live under {expected_origin}/updates/: {url!r}")
    updates_root = (website_dir / "updates").resolve()
    candidate = website_dir / rel_path
    require(not candidate.is_symlink(), f"website asset must not be a symlink: {candidate}")
    resolved = candidate.resolve()
    require(resolved.is_relative_to(updates_root), f"website asset escapes updates/: {candidate}")
    return candidate


def prepare_website_publish(
    *,
    website_dir: Path,
    candidate_path: Path,
    expected_origin: str,
    expected_pubkey_hex: str,
    mode: str = "renewal",
    receipt_path: Path | None = None,
    expected_prev_sequence: int | None = None,
    now_unix: int | None = None,
    lock_path: Path | None = None,
) -> VerifiedEnvelope:
    """Validate candidate signed metadata & website binaries, then atomically replace feed JSON.

    On ANY validation failure, updates/latest-windows-x64.json is guaranteed untouched.
    """
    require(mode in ("renewal", "initial"), f"unsupported publish mode: {mode!r}")
    origin = validate_origin(expected_origin)
    validate_public_key_hex(expected_pubkey_hex)
    now = int(time.time()) if now_unix is None else now_unix

    require(candidate_path.is_file() and not candidate_path.is_symlink(), "candidate metadata file missing")
    candidate_bytes = candidate_path.read_bytes()
    candidate_env = verify_envelope_bytes(
        candidate_bytes,
        expected_pubkey_hex,
        origin,
        now_unix=now,
        allow_expired=False,
    )
    cand_m = candidate_env.manifest

    receipt: dict[str, Any] | None = None
    if receipt_path is not None:
        receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
        require(receipt.get("envelope_sha256") == candidate_env.envelope_sha256,
                "candidate metadata digest does not match signing receipt")
        require(receipt.get("version") == cand_m["version"],
                "candidate version does not match signing receipt")
        require(receipt.get("sequence") == cand_m["sequence"],
                "candidate sequence does not match signing receipt")
        if expected_prev_sequence is None and is_exact_int(receipt.get("previous_sequence")):
            expected_prev_sequence = receipt["previous_sequence"]

    if lock_path is None:
        git_dir = website_dir / ".git"
        if git_dir.is_dir():
            lock_path = git_dir / "notepadcp-update-publish.lock"
        else:
            lock_path = Path(tempfile.gettempdir()) / (
                "notepadcp-publish-" + hashlib.sha256(str(website_dir.resolve()).encode("utf-8")).hexdigest()[:16] + ".lock"
            )

    lock_path.parent.mkdir(parents=True, exist_ok=True)
    with lock_path.open("a+b") as lock_file:
        try:
            fcntl.flock(lock_file.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as exc:
            raise UpdateError("another publish operation holds the website update lock") from exc
        try:
            feed_path = website_dir / UPDATE_FEED_RELPATH
            existing_m: dict[str, Any] | None = None
            if feed_path.exists():
                require(feed_path.is_file() and not feed_path.is_symlink(),
                        "existing website feed is not a regular file")
                existing_env = verify_envelope_bytes(
                    feed_path.read_bytes(),
                    expected_pubkey_hex,
                    origin,
                    allow_expired=True,
                )
                existing_m = existing_env.manifest
            elif mode == "renewal":
                raise UpdateError(f"existing website feed missing for renewal: {feed_path}")

            if expected_prev_sequence is not None:
                require(
                    existing_m is not None and existing_m["sequence"] == expected_prev_sequence,
                    f"concurrent website update detected: expected previous sequence {expected_prev_sequence}, "
                    f"found {None if existing_m is None else existing_m['sequence']}",
                )

            if mode == "renewal":
                assert existing_m is not None
                validate_renewal_transition(existing_m, cand_m, now_unix=now)
            else:
                validate_initial_release_transition(existing_m, cand_m, now_unix=now)

            setup_file = _resolve_website_asset_path(website_dir, cand_m["installer"]["url"], origin)
            portable_file = _resolve_website_asset_path(website_dir, cand_m["portable"]["url"], origin)
            for category, local_path in (("installer", setup_file), ("portable", portable_file)):
                size, digest = sha256_file(local_path)
                require(
                    size == cand_m[category]["size"] and digest == cand_m[category]["sha256"],
                    f"website repository binary {local_path.name} does not match signed {category} metadata",
                )
            verify_windows_binaries(setup_file, portable_file)

            _atomic_write_bytes(feed_path, candidate_bytes)
            rechecked = verify_envelope_bytes(
                feed_path.read_bytes(),
                expected_pubkey_hex,
                origin,
                now_unix=now,
                allow_expired=False,
            )
            require(rechecked.raw_bytes == candidate_bytes, "written website feed readback mismatch")
            return rechecked
        finally:
            fcntl.flock(lock_file.fileno(), fcntl.LOCK_UN)


def wait_for_pages_and_verify_live(
    *,
    api: GitHubClient,
    https: DirectHttpsClient,
    website_repo: str,
    commit_sha: str,
    feed_url: str,
    expected_file: Path,
    expected_origin: str,
    expected_pubkey_hex: str,
    timeout_seconds: int = 420,
    poll_interval: int = 10,
) -> dict[str, Any]:
    """Wait for GitHub Pages deployment of commit_sha and verify live HTTPS readback."""
    validate_repo_slug(website_repo)
    validate_commit_sha(commit_sha)
    origin = validate_origin(expected_origin)
    validate_public_key_hex(expected_pubkey_hex)
    expected_bytes = expected_file.read_bytes()
    expected_env = verify_envelope_bytes(
        expected_bytes,
        expected_pubkey_hex,
        origin,
        now_unix=int(time.time()),
        allow_expired=False,
    )

    deadline = time.monotonic() + timeout_seconds
    pages_run_url: str | None = None
    pages_deployed = False
    api_rate_limited = False

    while time.monotonic() < deadline:
        try:
            runs_resp = api.api_json(f"repos/{website_repo}/actions/runs?per_page=15")
            api_rate_limited = False
            for run in runs_resp.get("workflow_runs") or []:
                if run.get("head_sha") == commit_sha and (
                    run.get("path") == "dynamic/pages/pages-build-deployment"
                    or run.get("name") == "pages build and deployment"
                ):
                    pages_run_url = str(run.get("html_url") or "")
                    status = run.get("status")
                    conclusion = run.get("conclusion")
                    print(
                        f"Pages deployment for {commit_sha[:12]}: status={status} conclusion={conclusion} {pages_run_url}",
                        flush=True,
                    )
                    if status == "completed":
                        require(
                            conclusion == "success",
                            f"GitHub Pages deployment failed for {commit_sha} (conclusion={conclusion!r}, {pages_run_url})",
                        )
                        pages_deployed = True
                    break
        except UpdateError as exc:
            if "HTTP 403" in str(exc):
                api_rate_limited = True
                print(f"Public GitHub API rate-limited while polling Pages status; checking live feed directly ({exc})", flush=True)
                try:
                    if https.fetch_bytes(feed_url, MAX_ENVELOPE, no_cache=True) == expected_bytes:
                        pages_deployed = True
                except UpdateError:
                    pass
            else:
                raise
        if pages_deployed:
            break
        time.sleep(poll_interval)

    require(pages_deployed, f"timed out waiting for GitHub Pages deployment of {commit_sha}")

    if api_rate_limited and not pages_run_url:
        pages_run_url = f"https://github.com/{website_repo}/actions (verified via live HTTPS readback)"

    # Poll live HTTPS endpoint until CDN serves the exact newly deployed signed bytes.
    live_verified: VerifiedEnvelope | None = None
    while time.monotonic() < deadline:
        try:
            live_bytes = https.fetch_bytes(feed_url, MAX_ENVELOPE, no_cache=True)
        except UpdateError as exc:
            print(f"Waiting for live feed {feed_url}: {exc}", flush=True)
            time.sleep(poll_interval)
            continue
        if live_bytes == expected_bytes:
            live_verified = verify_envelope_bytes(
                live_bytes,
                expected_pubkey_hex,
                origin,
                now_unix=int(time.time()),
                allow_expired=False,
            )
            break
        print(f"Waiting for CDN propagation on {feed_url}...", flush=True)
        time.sleep(poll_interval)

    require(live_verified is not None, f"timed out waiting for live CDN at {feed_url} to serve {commit_sha}")

    for category, magic in (("installer", b"MZ"), ("portable", b"PK")):
        art = live_verified.manifest[category]
        https.verify_asset_stream(
            art["url"],
            expected_size=art["size"],
            expected_sha256=art["sha256"],
            expected_magic=magic,
        )

    return {
        "website_commit": commit_sha,
        "pages_run_url": pages_run_url,
        "version": expected_env.manifest["version"],
        "sequence": expected_env.manifest["sequence"],
        "issued_unix": expected_env.manifest["issued_unix"],
        "expires_unix": expected_env.manifest["expires_unix"],
        "installer_sha256": expected_env.manifest["installer"]["sha256"],
        "portable_sha256": expected_env.manifest["portable"]["sha256"],
    }


def _fmt_times(unix_ts: int) -> str:
    utc = datetime.datetime.fromtimestamp(unix_ts, datetime.timezone.utc)
    bj = utc.astimezone(datetime.timezone(datetime.timedelta(hours=8)))
    return f"{utc.strftime('%Y-%m-%d %H:%M:%S UTC')} / {bj.strftime('%Y-%m-%d %H:%M:%S UTC+8')}"


def _write_github_outputs(path: Path | None, values: dict[str, Any]) -> None:
    if path is None:
        return
    with path.open("a", encoding="utf-8", newline="\n") as handle:
        for key, value in values.items():
            text = "true" if value is True else "false" if value is False else str(value)
            require("\n" not in text and "\r" not in text, f"multiline output forbidden for {key}")
            handle.write(f"{key}={text}\n")


def _append_summary(path: Path | None, markdown: str) -> None:
    if path is None:
        return
    with path.open("a", encoding="utf-8", newline="\n") as handle:
        handle.write(markdown)
        if not markdown.endswith("\n"):
            handle.write("\n")


def _cmd_verify_envelope(args: argparse.Namespace) -> int:
    pubkey = args.public_key or os.getenv("NOTEPADCP_UPDATE_PUBLIC_KEY", "")
    origin = args.origin or os.getenv("NOTEPADCP_UPDATE_ARTIFACT_ORIGIN", "")
    https = DirectHttpsClient()
    if args.url:
        raw = https.fetch_bytes(args.url, MAX_ENVELOPE, no_cache=True)
    else:
        raw = args.input.read_bytes()
    now = int(time.time())
    verified = verify_envelope_bytes(raw, pubkey, origin, now_unix=now, allow_expired=args.allow_expired)
    m = verified.manifest
    if args.expected_version:
        require(m["version"] == args.expected_version,
                f"expected version {args.expected_version}, got {m['version']}")
    if args.min_sequence is not None:
        require(m["sequence"] >= args.min_sequence,
                f"sequence {m['sequence']} < minimum {args.min_sequence}")
    if args.check_live_assets:
        for category, magic in (("installer", b"MZ"), ("portable", b"PK")):
            art = m[category]
            https.verify_asset_stream(art["url"], art["size"], art["sha256"], magic)
    report = {
        "verified": True,
        "version": m["version"],
        "sequence": m["sequence"],
        "issued_unix": m["issued_unix"],
        "issued_human": _fmt_times(m["issued_unix"]),
        "expires_unix": m["expires_unix"],
        "expires_human": _fmt_times(m["expires_unix"]),
        "remaining_hours": round((m["expires_unix"] - now) / 3600, 2),
        "installer": m["installer"],
        "portable": m["portable"],
        "envelope_sha256": verified.envelope_sha256,
    }
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0


def _cmd_check_renewal(args: argparse.Namespace) -> int:
    api = GitHubClient(token=os.getenv("GH_TOKEN") or os.getenv("GITHUB_TOKEN"), scoped_repo=args.repo)
    https = DirectHttpsClient()
    ev = evaluate_renewal(
        api=api,
        https=https,
        repo=args.repo,
        main_sha=args.main_sha,
        website_repo=args.website_repo,
        feed_url=args.feed_url,
        expected_origin=args.origin,
        expected_pubkey_hex=args.public_key or os.getenv("NOTEPADCP_UPDATE_PUBLIC_KEY", ""),
        website_feed_path=args.website_feed_file,
        requested_version=args.version or "",
        min_remaining_hours=args.min_remaining_hours,
        force=args.force,
        dry_run=args.dry_run,
    )
    _write_github_outputs(args.github_output, {
        "should_renew": ev.should_renew and not args.dry_run,
        "version": ev.version,
        "previous_sequence": ev.previous_sequence,
        "next_sequence": ev.next_sequence,
        "release_sha": ev.release_sha or "",
        "build_run_id": ev.build_run_id or "",
        "ci_artifact_checked": "" if ev.ci_artifact_checked is None else ev.ci_artifact_checked,
    })
    summary_lines = [
        "### Windows Update Metadata Check",
        "",
        f"- Status: `{ev.reason}`",
        f"- Version: `v{ev.version}`",
        f"- Live feed sequence: `{ev.live_sequence}` · Website repo sequence: `{ev.repo_sequence}`",
        f"- Current validity: `{_fmt_times(ev.issued_unix)}` → `{_fmt_times(ev.expires_unix)}`",
        f"- Remaining validity: `{ev.remaining_seconds / 3600:.2f} hours` (threshold: `{args.min_remaining_hours} hours`)",
        f"- Action: `{'dry-run only' if args.dry_run else ('renew to sequence ' + str(ev.next_sequence) if ev.should_renew else 'skip (no renewal needed)')}`",
    ]
    if ev.release_sha:
        summary_lines.append(f"- Verified tag commit: `{ev.release_sha}`")
    if ev.build_run_id:
        summary_lines.append(f"- Verified build run: [{ev.build_run_id}]({ev.build_run_url})")
    if ev.ci_artifact_checked is not None:
        ci_note = "verified unexpired CI bundle" if ev.ci_artifact_checked else "CI artifact expired (>30d); verified via permanent GitHub Release + desktop.yml build record"
        summary_lines.append(f"- CI artifact cross-check: `{ci_note}`")
    if ev.newer_release_tag:
        summary_lines.append(
            f"- Note: Newer GitHub Release `{ev.newer_release_tag}` exists; renew continues maintaining `v{ev.version}` until `{ev.newer_release_tag}` is explicitly signed via initial signing."
        )
    _append_summary(args.summary_output, "\n".join(summary_lines) + "\n")
    if args.plan_output:
        _atomic_write_bytes(
            args.plan_output,
            (json.dumps({
                "should_renew": ev.should_renew and not args.dry_run,
                "reason": ev.reason,
                "version": ev.version,
                "live_sequence": ev.live_sequence,
                "repo_sequence": ev.repo_sequence,
                "previous_sequence": ev.previous_sequence,
                "next_sequence": ev.next_sequence,
                "release_sha": ev.release_sha,
                "build_run_id": ev.build_run_id,
                "ci_artifact_checked": ev.ci_artifact_checked,
            }, indent=2, sort_keys=True) + "\n").encode("utf-8"),
        )
    print(ev.reason)
    return 0


def _cmd_renew_sign(args: argparse.Namespace) -> int:
    api = GitHubClient(token=os.getenv("GH_TOKEN") or os.getenv("GITHUB_TOKEN"), scoped_repo=args.repo)
    https = DirectHttpsClient()
    pem = os.environ.pop("NOTEPADCP_UPDATE_SIGNING_PEM", "") if args.key is None else None
    ev, signed = renew_and_sign(
        api=api,
        https=https,
        repo=args.repo,
        main_sha=args.main_sha,
        website_repo=args.website_repo,
        feed_url=args.feed_url,
        expected_origin=args.origin,
        expected_pubkey_hex=args.public_key or os.getenv("NOTEPADCP_UPDATE_PUBLIC_KEY", ""),
        output_path=args.output,
        receipt_path=args.receipt_output,
        website_feed_path=args.website_feed_file,
        requested_version=args.version or "",
        min_remaining_hours=args.min_remaining_hours,
        force=args.force,
        signing_pem=pem,
        key_path=args.key,
    )
    m = signed.manifest
    _write_github_outputs(args.github_output, {
        "version": m["version"],
        "previous_sequence": ev.previous_sequence,
        "sequence": m["sequence"],
        "issued_unix": m["issued_unix"],
        "expires_unix": m["expires_unix"],
        "release_sha": ev.release_sha or "",
        "build_run_id": ev.build_run_id or "",
    })
    _append_summary(args.summary_output, "\n".join([
        "### Signed Renewed Windows Update Metadata",
        "",
        f"- Version: `v{m['version']}` (commit `{ev.release_sha}`, build run `{ev.build_run_id}`)",
        f"- Sequence: `{ev.previous_sequence}` → `{m['sequence']}`",
        f"- Issued: `{_fmt_times(m['issued_unix'])}`",
        f"- Expires: `{_fmt_times(m['expires_unix'])}`",
        f"- Installer SHA-256: `{m['installer']['sha256']}` (`{m['installer']['size']}` bytes)",
        f"- Portable SHA-256: `{m['portable']['sha256']}` (`{m['portable']['size']}` bytes)",
    ]) + "\n")
    print(f"Signed renewed metadata for v{m['version']} sequence={m['sequence']} expires={m['expires_unix']}")
    return 0


def _cmd_verify_initial(args: argparse.Namespace) -> int:
    api = GitHubClient(token=os.getenv("GH_TOKEN") or os.getenv("GITHUB_TOKEN"), scoped_repo=args.repo)
    https = DirectHttpsClient()
    info = verify_initial_release_inputs(
        api=api,
        https=https,
        repo=args.repo,
        main_sha=args.main_sha,
        website_repo=args.website_repo,
        feed_url=args.feed_url or "",
        expected_origin=args.origin,
        expected_pubkey_hex=args.public_key or os.getenv("NOTEPADCP_UPDATE_PUBLIC_KEY", ""),
        version=args.version,
        run_id=args.run_id,
        sequence=args.sequence,
        artifact_prefix=args.artifact_prefix,
        bundle_output_dir=args.bundle_dir,
        website_feed_path=args.website_feed_file,
    )
    _write_github_outputs(args.github_output, {
        "release_sha": info["release_sha"],
        "version": info["version"],
        "sequence": info["sequence"],
    })
    print(json.dumps(info, indent=2, sort_keys=True))
    return 0


def _cmd_prepare_publish(args: argparse.Namespace) -> int:
    verified = prepare_website_publish(
        website_dir=args.website_dir,
        candidate_path=args.candidate,
        expected_origin=args.origin or os.getenv("NOTEPADCP_UPDATE_ARTIFACT_ORIGIN", ""),
        expected_pubkey_hex=args.public_key or os.getenv("NOTEPADCP_UPDATE_PUBLIC_KEY", ""),
        mode=args.mode,
        receipt_path=args.receipt,
        expected_prev_sequence=args.expected_prev_sequence,
    )
    m = verified.manifest
    _write_github_outputs(args.github_output, {
        "version": m["version"],
        "sequence": m["sequence"],
        "issued_unix": m["issued_unix"],
        "expires_unix": m["expires_unix"],
    })
    print(f"Staged verified website feed v{m['version']} sequence={m['sequence']}")
    return 0


def _cmd_wait_pages(args: argparse.Namespace) -> int:
    # Public website repo endpoints must not receive another repo's scoped GITHUB_TOKEN.
    api = GitHubClient(token="")
    https = DirectHttpsClient()
    result = wait_for_pages_and_verify_live(
        api=api,
        https=https,
        website_repo=args.website_repo,
        commit_sha=args.commit,
        feed_url=args.feed_url,
        expected_file=args.expected_file,
        expected_origin=args.origin or os.getenv("NOTEPADCP_UPDATE_ARTIFACT_ORIGIN", ""),
        expected_pubkey_hex=args.public_key or os.getenv("NOTEPADCP_UPDATE_PUBLIC_KEY", ""),
        timeout_seconds=args.timeout_seconds,
        poll_interval=args.poll_interval,
    )
    _append_summary(args.summary_output, "\n".join([
        "### Live GitHub Pages Verification Passed",
        "",
        f"- Website commit: `{result['website_commit']}`",
        f"- Pages deployment: {result['pages_run_url']}",
        f"- Live feed URL: `{args.feed_url}`",
        f"- Version: `v{result['version']}` · Sequence: `{result['sequence']}`",
        f"- Issued: `{_fmt_times(result['issued_unix'])}`",
        f"- Expires: `{_fmt_times(result['expires_unix'])}`",
        f"- Live installer SHA-256 verified: `{result['installer_sha256']}`",
        f"- Live portable SHA-256 verified: `{result['portable_sha256']}`",
    ]) + "\n")
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p_verify = sub.add_parser("verify-envelope", help="verify signed update metadata file or live URL")
    src = p_verify.add_mutually_exclusive_group(required=True)
    src.add_argument("--input", type=Path)
    src.add_argument("--url")
    p_verify.add_argument("--public-key")
    p_verify.add_argument("--origin")
    p_verify.add_argument("--allow-expired", action="store_true")
    p_verify.add_argument("--expected-version")
    p_verify.add_argument("--min-sequence", type=int)
    p_verify.add_argument("--check-live-assets", action="store_true")
    p_verify.set_defaults(func=_cmd_verify_envelope)

    for name, handler in (("check-renewal", _cmd_check_renewal), ("renew-sign", _cmd_renew_sign)):
        p = sub.add_parser(name)
        p.add_argument("--repo", required=True)
        p.add_argument("--main-sha", required=True)
        p.add_argument("--website-repo", required=True)
        p.add_argument("--feed-url", required=True)
        p.add_argument("--origin", required=True)
        p.add_argument("--public-key")
        p.add_argument("--website-feed-file", type=Path)
        p.add_argument("--version", default="")
        p.add_argument("--min-remaining-hours", type=int, default=72)
        p.add_argument("--force", action="store_true")
        p.add_argument("--github-output", type=Path)
        p.add_argument("--summary-output", type=Path)
        if name == "check-renewal":
            p.add_argument("--dry-run", action="store_true")
            p.add_argument("--plan-output", type=Path)
        else:
            p.add_argument("--output", type=Path, required=True)
            p.add_argument("--receipt-output", type=Path)
            p.add_argument("--key", type=Path)
        p.set_defaults(func=handler)

    p_init = sub.add_parser("verify-initial", help="verify provenance and download CI bundle for initial release signing")
    p_init.add_argument("--repo", required=True)
    p_init.add_argument("--main-sha", required=True)
    p_init.add_argument("--website-repo", required=True)
    p_init.add_argument("--feed-url", default="")
    p_init.add_argument("--origin", required=True)
    p_init.add_argument("--public-key")
    p_init.add_argument("--website-feed-file", type=Path)
    p_init.add_argument("--version", required=True)
    p_init.add_argument("--run-id", type=int, required=True)
    p_init.add_argument("--sequence", type=int, required=True)
    p_init.add_argument("--artifact-prefix", required=True)
    p_init.add_argument("--bundle-dir", type=Path, required=True)
    p_init.add_argument("--github-output", type=Path)
    p_init.set_defaults(func=_cmd_verify_initial)

    p_pub = sub.add_parser("prepare-publish", help="verify candidate metadata and atomically update website repo feed")
    p_pub.add_argument("--website-dir", type=Path, required=True)
    p_pub.add_argument("--candidate", type=Path, required=True)
    p_pub.add_argument("--receipt", type=Path)
    p_pub.add_argument("--origin")
    p_pub.add_argument("--public-key")
    p_pub.add_argument("--mode", choices=("renewal", "initial"), default="renewal")
    p_pub.add_argument("--expected-prev-sequence", type=int)
    p_pub.add_argument("--github-output", type=Path)
    p_pub.set_defaults(func=_cmd_prepare_publish)

    p_wait = sub.add_parser("wait-pages", help="wait for GitHub Pages deployment and verify live feed + assets")
    p_wait.add_argument("--website-repo", required=True)
    p_wait.add_argument("--commit", required=True)
    p_wait.add_argument("--feed-url", required=True)
    p_wait.add_argument("--expected-file", type=Path, required=True)
    p_wait.add_argument("--origin")
    p_wait.add_argument("--public-key")
    p_wait.add_argument("--timeout-seconds", type=int, default=420)
    p_wait.add_argument("--poll-interval", type=int, default=10)
    p_wait.add_argument("--summary-output", type=Path)
    p_wait.set_defaults(func=_cmd_wait_pages)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except UpdateError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
