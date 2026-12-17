#!/usr/bin/env python3
"""Sign verified private CI artifacts; never publishes or creates keys."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import zipfile

DOMAIN = b"NotepadCP Windows update manifest v1\0"
LIMIT = 128 * 1024 * 1024


def sha(path):
    if not path.is_file() or path.is_symlink() or not 0 < path.stat().st_size <= LIMIT:
        raise SystemExit("unexpected artifact type or size")
    with path.open("rb") as src:
        return hashlib.file_digest(src, "sha256").hexdigest()


def openssl(*args):
    return subprocess.run(["openssl", *map(str,args)], check=True, stdout=subprocess.PIPE).stdout


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--bundle", type=Path, required=True)
    p.add_argument("--version", required=True)
    p.add_argument("--commit", required=True)
    p.add_argument("--sequence", type=int, required=True)
    p.add_argument("--artifact-prefix", required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--key", type=Path, help="local Ed25519 PEM file; otherwise use protected secret")
    a = p.parse_args()
    prefix = re.fullmatch(r"https://([a-z0-9-]+(?:\.[a-z0-9-]+)+)(?:/[A-Za-z0-9._-]+)*", a.artifact_prefix)
    if not prefix or any(x in (".", "..") for x in a.artifact_prefix.split("/")[3:]):
        p.error("expected a direct HTTPS artifact URL prefix")
    host = prefix[1]
    if len(host) > 253 or host.split(".")[-1].isdigit() or any(
        len(x)>63 or x.startswith("-") or x.endswith("-") for x in host.split(".")
    ):
        p.error("invalid artifact host")
    if not re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)",a.version):
        p.error("use an ordinary stable semantic version")
    if not re.fullmatch(r"[0-9a-f]{40}",a.commit) or not 0 < a.sequence < 2**64:
        p.error("invalid authorized commit or sequence")
    expected_key=os.getenv("NOTEPADCP_UPDATE_PUBLIC_KEY","")
    if not re.fullmatch(r"[a-f0-9]{64}", expected_key):
        p.error("NOTEPADCP_UPDATE_PUBLIC_KEY must be the expected 64 lowercase hex characters")
    base=f"NotepadCP-{a.version}-windows-x64"
    expected = {base+"-setup.exe", base+".zip", "NotepadCP-source.zip"}
    checksums=a.bundle/"SHA256SUMS"
    if checksums.is_symlink() or checksums.stat().st_size>4096:
        p.error("invalid CI checksum file")
    rows={}
    for line in checksums.read_text(encoding="ascii").splitlines():
        result=re.fullmatch(r"([a-f0-9]{64})  ([A-Za-z0-9._-]+)", line)
        if not result or result[2] in rows or result[2] not in expected:
            p.error("unexpected CI checksum entry")
        rows[result[2]]=result[1]
    if rows.keys()!=expected or any(sha(a.bundle/name)!=digest for name,digest in rows.items()):
        p.error("CI artifact checksum verification failed")
    with zipfile.ZipFile(a.bundle/"NotepadCP-source.zip") as z:
        if z.comment.decode("ascii") != a.commit:
            p.error("source artifact does not match authorized commit")
    info={}
    for category, name in (("installer",base+"-setup.exe"),("portable",base+".zip")):
        path=a.bundle/name
        with path.open("rb") as f:
            expected_header=b"MZ" if category=="installer" else b"PK"
            if f.read(2)!=expected_header:
                p.error("artifact type does not match its expected role")
        info[category]={"url":a.artifact_prefix+"/"+name,"size":path.stat().st_size,"sha256":rows[name]}
    now=int(time.time())
    manifest={"schema":1,"platform":"windows-x64","sequence":a.sequence,"issued_unix":now,
              "expires_unix":now+7*86400,"version":a.version,**info}
    payload=json.dumps(manifest,separators=(",",":"),sort_keys=True).encode("ascii")
    pem=os.environ.pop("NOTEPADCP_UPDATE_SIGNING_PEM","")
    with tempfile.TemporaryDirectory(prefix="notepadcp-sign-") as folder:
        temp=Path(folder)
        key=a.key
        if key is None:
            if not pem:
                p.error("protected Ed25519 signing secret is missing")
            key=temp/"key.pem"
            fd=os.open(key,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
            with os.fdopen(fd,"w",encoding="ascii") as f:
                f.write(pem)
        der=openssl("pkey","-in",key,"-pubout","-outform","DER")
        if der != bytes.fromhex("302a300506032b6570032100"+expected_key):
            p.error("Ed25519 private key does not match the pinned public key")
        message=temp/"message"
        message.write_bytes(DOMAIN+payload)
        sig=openssl("pkeyutl","-sign","-inkey",key,"-rawin","-in",message)
        if len(sig)!=64:
            p.error("unexpected signature size")
    with a.output.open("x",encoding="ascii",newline="\n") as f:
        json.dump({"payload_hex":payload.hex(),"signature_hex":sig.hex()},f,separators=(",",":"))
        f.write("\n")


if __name__=="__main__":
    main()
