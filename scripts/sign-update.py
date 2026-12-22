#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Sign verified initial release CI artifacts; never publishes or creates keys."""
import argparse
import os
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import update_metadata as um  # noqa: E402


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--sequence", type=int, required=True)
    parser.add_argument("--artifact-prefix", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--previous-feed", type=Path, help="optional previous signed feed to enforce monotonic version/sequence")
    parser.add_argument("--key", type=Path, help="local Ed25519 PEM file; otherwise use protected secret")
    args = parser.parse_args(argv)

    try:
        host, _ = um.split_direct_https_url(args.artifact_prefix)
        origin = f"https://{host}"
        um.validate_artifact_prefix(args.artifact_prefix, origin)
        um.parse_semver(args.version)
        um.validate_commit_sha(args.commit)
        um.require(0 < args.sequence < 2**64, "invalid sequence")
        expected_key = um.validate_public_key_hex(os.getenv("NOTEPADCP_UPDATE_PUBLIC_KEY", ""))

        assets = um.verify_ci_bundle(args.bundle, args.version, args.commit)
        now = int(time.time())
        manifest = {
            "schema": 1,
            "platform": "windows-x64",
            "sequence": args.sequence,
            "issued_unix": now,
            "expires_unix": now + um.VALIDITY_SECONDS,
            "version": args.version,
            "installer": {
                "url": f"{args.artifact_prefix}/{assets['installer']['name']}",
                "size": assets["installer"]["size"],
                "sha256": assets["installer"]["sha256"],
            },
            "portable": {
                "url": f"{args.artifact_prefix}/{assets['portable']['name']}",
                "size": assets["portable"]["size"],
                "sha256": assets["portable"]["sha256"],
            },
        }

        if args.previous_feed is not None:
            prev = um.verify_envelope_bytes(
                args.previous_feed.read_bytes(),
                expected_key,
                origin,
                allow_expired=True,
            ).manifest
            um.validate_initial_release_transition(prev, manifest, now_unix=now)

        pem = os.environ.pop("NOTEPADCP_UPDATE_SIGNING_PEM", "") if args.key is None else None
        signed = um.sign_manifest(
            manifest,
            expected_key,
            origin,
            signing_pem=pem,
            key_path=args.key,
            now_unix=now,
        )
        with args.output.open("xb") as handle:
            handle.write(signed.raw_bytes)
    except um.UpdateError as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
