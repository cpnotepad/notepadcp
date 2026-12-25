#!/usr/bin/env python3
"""Build the Windows redistribution inventory from Cargo.lock and published notices.

Example for the GNU build (using the public Debian package copyright inputs):
  python scripts/notices.py --fetch-accesskit \
    --mingw-copyright /path/to/mingw-w64-common/copyright \
    --nsis-copyright /path/to/nsis/copyright

After initial generation the checked-in, hash-verified AccessKit texts are reused
offline. Missing mandatory notices fail generation, rather than silently disappearing.
"""
from argparse import ArgumentParser
from hashlib import sha256
from html import unescape
from io import BytesIO
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "licenses/THIRD-PARTY-NOTICES.txt"
TARGETS = ("x86_64-pc-windows-gnu", "x86_64-pc-windows-msvc")
NOTICE = re.compile(r"^(?:licen[cs]e|copying|copyright|notice|unlicense|ofl)(?:$|[-_.])", re.I)
RUST_LICENSES = (
    "Apache-2.0", "MIT", "Unicode-3.0", "BSD-2-Clause", "ISC", "NCSA",
    "LLVM-exception", "GPL-2.0-only", "GPL-3.0-or-later", "GCC-exception-3.1",
)
# Only these crate versions lack root LICENSE files in their crates.io archives.
ACCESS = {
    ("accesskit", "0.25.2"): "f3026222559c7f5f46d8f25cb7404de68eb149f0",
    ("accesskit_consumer", "0.39.3"): "6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8",
    ("accesskit_windows", "0.35.3"): "6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8",
    ("accesskit_winit", "0.34.3"): "6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8",
}
# The digest records the text after newline normalization and outer whitespace stripping.
ACCESS_HASH = {('6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8', 'LICENSE-APACHE'): '85ad950cce8752f716dbf49be95b2639172cb49f291336d57f1fdc9989e38179', ('6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8', 'LICENSE-MIT'): '30fefc3a7d6a0041541858293bcbea2dde4caa4c0a5802f996a7f7e8c0085652', ('6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8', 'LICENSE.chromium'): '3dbd2c90050b652d63656481c3e5871c52261575292db77d4ea63419f187a55b', ('6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8', 'AUTHORS'): 'be69a20b1927f281a054e58f923eae008b9088ffc9bcdd31a29f00f27730b8fd', ('f3026222559c7f5f46d8f25cb7404de68eb149f0', 'LICENSE-APACHE'): '85ad950cce8752f716dbf49be95b2639172cb49f291336d57f1fdc9989e38179', ('f3026222559c7f5f46d8f25cb7404de68eb149f0', 'LICENSE-MIT'): '30fefc3a7d6a0041541858293bcbea2dde4caa4c0a5802f996a7f7e8c0085652', ('f3026222559c7f5f46d8f25cb7404de68eb149f0', 'LICENSE.chromium'): '3dbd2c90050b652d63656481c3e5871c52261575292db77d4ea63419f187a55b', ('f3026222559c7f5f46d8f25cb7404de68eb149f0', 'AUTHORS'): 'be69a20b1927f281a054e58f923eae008b9088ffc9bcdd31a29f00f27730b8fd'}
ACCESS_FILES = ("LICENSE-APACHE", "LICENSE-MIT", "LICENSE.chromium", "AUTHORS")
ACCESS_ARCHIVES = {}

# Exact upstream license texts missing in the published Wasm interpreter archives.
WASM_NOTICE_FILES = {
    'wasmi': ('https://github.com/wasmi-labs/wasmi', '50ac76771d631f642e8c4c61bf44c99546024461', {'wasmi-LICENSE-APACHE': '9652697b338b70a9397c5cce10b62d5677c92f28a086d93469408bce6470bd1a', 'wasmi-LICENSE-MIT': 'd3a3a6ce6fec6621d6510a066681e1ce39bb83a3af50e12d95e6be8a43d3808d'}),
    'wasm-tools': ('https://github.com/bytecodealliance/wasm-tools', 'e66235859a6ec0502bf6f9dcc358953eda4cafcc', {'wasm-tools-LICENSE-APACHE': '954f335b8baf5e1a5748b3a1bf6eeb2ec0b28ae19813f02063d64be005765a76', 'wasm-tools-LICENSE-Apache-2.0_WITH_LLVM-exception': '2f213ec6b1355dc841dc489c9e7ce1dddd07611df474efcf61b8a960797398e9'}),
}
WASM_NOTICE_PACKAGES = {
    **{(name, "0.46.0"): "wasmi" for name in
       ("wasmi", "wasmi_core", "wasmi_ir", "wasmi_collections")},
    ("wasmparser", "0.228.0"): "wasm-tools",
}


def upstream_archive(commit):
    if commit not in ACCESS_ARCHIVES:
        url = f"https://codeload.github.com/AccessKit/accesskit/tar.gz/{commit}"
        blob = subprocess.check_output(["curl", "-fLsS", "--retry", "2", "--max-time", "16", url])
        with tarfile.open(fileobj=BytesIO(blob), mode="r:gz") as archive:
            ACCESS_ARCHIVES[commit] = {
                name: archive.extractfile(f"accesskit-{commit}/{name}").read().decode("utf-8-sig")
                for name in ACCESS_FILES
            }
    return ACCESS_ARCHIVES[commit]

def normalized(text):
    return text.replace("\r\n", "\n").replace("\r", "\n").strip()

def cargo(*args):
    return subprocess.check_output(["cargo", *args], cwd=ROOT, text=True, encoding="utf-8").strip()

def normal_closure(meta):
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {item["id"]: item["deps"] for item in meta["resolve"]["nodes"]}
    todo = [meta["resolve"]["root"]]
    seen = set()
    while todo:
        pkg = todo.pop()
        if pkg in seen:
            continue
        seen.add(pkg)
        todo.extend(d["pkg"] for d in nodes[pkg] if any(k["kind"] is None for k in d["dep_kinds"]))
    return sorted((packages[k] for k in seen if packages[k]["source"]),
                  key=lambda p: (p["name"], p["version"]))

class BodyText(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.parts = []

    def handle_starttag(self, tag, attrs):
        if tag in {"p", "div", "h1", "h2", "h3", "li", "br"}:
            self.parts.append("\n")
        if tag == "li":
            self.parts.append(" - ")

    def handle_endtag(self, tag):
        if tag in {"p", "div", "li", "ul", "h1", "h2", "h3"}:
            self.parts.append("\n")

    def handle_data(self, data):
        self.parts.append(data)

class Notices:
    def __init__(self):
        self.texts = {}
        self.previous = {}
        if OUTPUT.is_file():
            content = OUTPUT.read_text(encoding="utf-8")
            for key, text in re.findall(r"^BEGIN TEXT ([0-9a-f]{64})\n(.*?)\nEND TEXT \1$",
                                        content, re.M | re.S):
                if sha256(text.encode()).hexdigest() == key:
                    self.previous[key] = text

    def add(self, data):
        text = normalized(data)
        if not text:
            raise ValueError("Empty copyright or license text")
        key = sha256(text.encode()).hexdigest()
        self.texts[key] = text
        return key

    def accesskit(self, pkg, fetch):
        ident = (pkg["name"], pkg["version"])
        commit = ACCESS.get(ident)
        if not commit:
            raise ValueError(f"No attribution file in registry archive: {ident}")
        root = Path(pkg["manifest_path"]).parent
        vcs = json.loads((root / ".cargo_vcs_info.json").read_text(encoding="utf-8"))
        if commit != vcs["git"]["sha1"]:
            raise ValueError(f"Unexpected AccessKit source revision for {ident}")
        listed = ["LICENSE-APACHE", "LICENSE.chromium", "AUTHORS"]
        if "MIT" in pkg["license"]:
            listed.append("LICENSE-MIT")
        for filename in listed:
            expected = ACCESS_HASH[(commit, filename)]
            text = self.previous.get(expected)
            if text is None:
                if not fetch:
                    raise ValueError(f"Missing pinned AccessKit text; use --fetch-accesskit: {commit}/{filename}")
                text = upstream_archive(commit)[filename]
            key = self.add(text)
            if expected != key:
                raise ValueError(f"Unexpected license digest for {commit}/{filename}: {key}")
            yield f"  {filename} (exact upstream revision {commit}): {key}"
        yield "  Chromium-derived portions retain the BSD-style terms in LICENSE.chromium."

    def wasm_notice(self, pkg, family):
        root = Path(pkg["manifest_path"]).parent
        repo, commit, files = WASM_NOTICE_FILES[family]
        vcs = json.loads((root / ".cargo_vcs_info.json").read_text(encoding="utf-8"))
        if commit != vcs["git"]["sha1"]:
            raise ValueError(f"Unexpected Wasm source revision for {pkg['name']}")
        for filename, expected in files.items():
            text = (ROOT / "scripts" / "wasm-notices" / filename).read_text(encoding="utf-8")
            digest = self.add(text)
            if digest != expected:
                raise ValueError(f"Wasm license digest mismatch for {filename}")
            original = filename.removeprefix(family + "-")
            yield f"  {repo}/blob/{commit}/{original}: {digest}"

    def registry(self, pkg, fetch, targets):
        name = f'{pkg["name"]} {pkg["version"]}'
        root = Path(pkg["manifest_path"]).parent
        files = sorted((p for p in root.iterdir() if p.is_file() and NOTICE.match(p.name)),
                       key=lambda p: p.name.lower())
        supplemental = [p for p in root.rglob("*") if p.parent != root and p.is_file()
                        and NOTICE.match(p.name) and p.stat().st_size < 256 * 1024
                        and not set(p.relative_to(root).parts).intersection({"test", "tests", "fixtures"})]
        files.extend(sorted(supplemental))
        if pkg["license_file"]:
            path = root / pkg["license_file"]
            if path not in files:
                files.append(path)
        yield f"- {name} | {pkg['license'] or 'see included license file'}"
        if len(targets) != len(TARGETS):
            yield "  Windows package targets: " + ", ".join(sorted(targets))
        if pkg["authors"]:
            yield "  Published authors: " + "; ".join(pkg["authors"])
        if pkg["repository"]:
            yield "  Published source: " + pkg["repository"]
        if files:
            for path in files:
                key = self.add(path.read_text(encoding="utf-8-sig"))
                yield f"  {path.relative_to(root).as_posix()}: {key}"
        elif (pkg["name"], pkg["version"]) in {("vsimd","0.8.0"),("uuid-simd","0.8.0")}:
            # These crates.io archives omit the workspace-root license.
            revision = "d74c030d9dc4f3cae02146d1f497ff62726ef09a"
            vcs = json.loads((root / ".cargo_vcs_info.json").read_text(encoding="utf-8"))
            if vcs["git"]["sha1"] != revision or pkg["repository"] != "https://github.com/Nugine/simd":
                raise ValueError("Unexpected SIMD release source")
            digest = self.add((ROOT/"scripts/simd-notices/LICENSE-MIT.txt").read_text(encoding="utf-8"))
            if digest != "71674605ec4c087fe9eb534e3e4f9e26eb2e4aabcd76a29fd156c6a844d44b3d":
                raise ValueError("SIMD upstream license text changed")
            yield f"  https://github.com/Nugine/simd/blob/{revision}/LICENSE: {digest}"
        elif family := WASM_NOTICE_PACKAGES.get((pkg["name"], pkg["version"])):
            yield from self.wasm_notice(pkg, family)
        else:
            yield from self.accesskit(pkg, fetch)

    def rust(self):
        rustc = subprocess.check_output(["rustc", "--version", "--verbose"], text=True, encoding="utf-8")
        yield "Rust standard library documented by the exact installed Rust toolchain:"
        yield "  " + rustc.splitlines()[0]
        release_commit = next(x.split(": ", 1)[1] for x in rustc.splitlines() if x.startswith("commit-hash: "))
        yield f"  Official source revision: https://github.com/rust-lang/rust/tree/{release_commit}/library"
        sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True, encoding="utf-8").strip())
        docs = sysroot / "share/doc/rust"
        for kind in RUST_LICENSES:
            path = docs / "licenses" / f"{kind}.txt"
            yield f"  {path.name}: {self.add(path.read_text(encoding='utf-8'))}"
        rich = (docs / "COPYRIGHT-library.html").read_text(encoding="utf-8")
        rich = re.search(r"<body>(.*?)</body>", rich, re.S | re.I)[1]
        rich = re.sub(r"<pre[^>]*>(.*?)</pre>", lambda m: "\n[License text " + self.add(unescape(m[1])) + "]\n", rich, flags=re.S | re.I)
        parser = BodyText()
        parser.feed(rich)
        text = "\n".join(line.strip() for line in "".join(parser.parts).splitlines() if line.strip())
        yield f"  Rendered COPYRIGHT-library.html (license bodies referenced individually): {self.add(text)}"

    def write(self, index, check):
        chunks = ["\n".join(index)]
        for key, text in sorted(self.texts.items()):
            chunks.append(f"BEGIN TEXT {key}\n{text}\nEND TEXT {key}")
        data = "\n\n".join(chunks) + "\n"
        if re.search(r"/(?:workspace/[^/]+|home/[^/]+|tmp/[^/]+)/|[A-Z]:\\\\Users\\\\", data):
            raise ValueError("Local build path leaked into the attribution bundle")
        if re.search(r"gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|-----BEGIN [A-Z ]*PRIVATE KEY-----", data):
            raise ValueError("Credential-shaped string leaked into the attribution bundle")
        if check:
            if OUTPUT.read_bytes() != data.encode():
                raise SystemExit("THIRD-PARTY-NOTICES.txt is stale")
        else:
            OUTPUT.write_bytes(data.encode())

def main():
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("--fetch-accesskit", action="store_true", help="fetch only pinned AccessKit license files")
    cli.add_argument("--mingw-copyright", required=True, type=Path, help="Debian mingw-w64-common copyright file")
    cli.add_argument("--nsis-copyright", required=True, type=Path, help="Debian NSIS copyright file")
    cli.add_argument("--check", action="store_true")
    args = cli.parse_args()
    package_index = {}
    package_targets = {}
    for target in TARGETS:
        meta = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", target, "--locked", "--offline"))
        for pkg in normal_closure(meta):
            package_index[pkg["id"]] = pkg
            package_targets.setdefault(pkg["id"], set()).add(target)
    packages = sorted(package_index.values(), key=lambda p: (p["name"], p["version"]))
    index = [
        "NotepadCP — Windows x86-64 third-party notices",
        "",
        "Scope: registry packages reachable on Cargo normal-dependency edges from the",
        "application root, from the locked metadata filtered separately for the GNU and",
        "MSVC x86-64 Windows targets, then combined as a union.",
        "This intentionally retains normal procedural-macro dependencies as a conservative",
        "superset, excludes dev/build-only branches, and does not assert byte-level linkage.",
        "Rust standard library and local GNU/NSIS builder notices follow separately.",
        "For other build toolchains, including the MSVC CRT, verify supplementary",
        "runtime notices against the actual linked and redistributed runtime files.",
        "NotepadCP's own code and assets use the MIT License; see LICENSE.",
        "Third-party components retain their respective licenses and attribution.",
        "NotepadCP's app and toolbar artwork is original. CPUI is named for attribution;",
        "the app does not use a CPUI logo or imply endorsement. No font file is shipped.",
        "Font parsing/shaping and Unicode data may be present; see their component licenses.",
        "Published author contact details below originate in public upstream release files.",
        "",
        f"Locked Cargo normal-dependency inventory ({len(packages)} registry packages)",
        "The SHA-256 keys below reference complete, exactly deduplicated text bodies.",
    ]
    bundle = Notices()
    for package in packages:
        index.extend(bundle.registry(package, args.fetch_accesskit, package_targets[package["id"]]))
    index.extend(["", "Toolchain and installer components", *bundle.rust()])
    index.append("MinGW-w64 runtime/headers (Debian package attribution): " +
                 bundle.add(args.mingw_copyright.read_text(encoding="utf-8")))
    index.append("Unicode NSIS setup bootstrap/plugins (Debian package attribution; installer only): " +
                 bundle.add(args.nsis_copyright.read_text(encoding="utf-8")))
    palette_license = ROOT / "scripts/palette-notices/VSCODE-LICENSE-MIT.txt"
    index.append("Visual Studio Code 1.151.0 (Light 2026 / Dark 2026 palette data; "
                 "b0a88f1ae0e77a6c2f8c67a67ff4f514ab307a97): " +
                 bundle.add(palette_license.read_text(encoding="utf-8")))
    bundle.write(index, args.check)
    print(f"{len(packages)} registry packages; {len(bundle.texts)} unique texts; {'checked' if args.check else 'generated'}.")

if __name__ == "__main__":
    main()
