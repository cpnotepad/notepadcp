#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Render and validate AUR PKGBUILD and .SRCINFO files for notepadcp and notepadcp-bin.

No network access, credential handling, or AUR publication happens in this module.
"""
import argparse
from dataclasses import dataclass
from pathlib import Path
import re

AUR_DIR = Path(__file__).resolve().parent
REPO_URL = "https://github.com/cpnotepad/notepadcp"
DEFAULT_MAINTAINER_NAME = "Bang Liu"
DEFAULT_MAINTAINER_EMAIL = "xuedang666@hotmail.com"

STABLE_VERSION = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
PKGREL_RE = re.compile(r"^[1-9][0-9]*$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
EMAIL_RE = re.compile(r"^[^@\s<>]+@[^@\s<>]+\.[^@\s<>]+$")
CONTROL_CHARS = re.compile(r"[\x00-\x1f\x7f]")

COMMON_DEPENDS = (
    "fontconfig",
    "gcc-libs",
    "glibc",
    "hicolor-icon-theme",
    "libx11",
    "libxcb",
    "libxkbcommon",
    "libxkbcommon-x11",
    "wayland",
)

COMMON_OPTDEPENDS = (
    "xdg-desktop-portal: native file dialogs on Linux",
    "zenity: fallback file dialogs on GTK desktops",
    "kdialog: fallback file dialogs on KDE desktops",
    "xdg-utils: open repository and documentation links in browser",
    "cups: print documents via lp",
)


@dataclass(frozen=True)
class PackageSpec:
    pkgname: str
    template_name: str
    pkgdesc: str
    makedepends: tuple[str, ...]
    provides: tuple[str, ...]
    conflicts: tuple[str, ...]
    options: tuple[str, ...]
    arch_specific_source: bool


PACKAGES: dict[str, PackageSpec] = {
    "notepadcp": PackageSpec(
        pkgname="notepadcp",
        template_name="PKGBUILD.source.in",
        pkgdesc="Native cross-platform text and code editor built with Rust and CPUI",
        makedepends=("cargo", "python"),
        provides=(),
        conflicts=(),
        options=("!lto",),
        arch_specific_source=False,
    ),
    "notepadcp-bin": PackageSpec(
        pkgname="notepadcp-bin",
        template_name="PKGBUILD.bin.in",
        pkgdesc="Native cross-platform text and code editor built with Rust and CPUI (binary)",
        makedepends=(),
        provides=("notepadcp",),
        conflicts=("notepadcp",),
        options=("!strip", "!debug"),
        arch_specific_source=True,
    ),
}


def validate_version(version: str) -> str:
    if not STABLE_VERSION.fullmatch(version):
        raise ValueError(f"Expected stable semantic version X.Y.Z without 'v' prefix, got {version!r}")
    return version


def validate_pkgrel(pkgrel: str) -> str:
    if not PKGREL_RE.fullmatch(pkgrel):
        raise ValueError(f"Expected positive integer pkgrel, got {pkgrel!r}")
    return pkgrel


def validate_sha256(digest: str, label: str) -> str:
    if not SHA256_RE.fullmatch(digest):
        raise ValueError(f"Expected 64-character lowercase SHA-256 hex digest for {label}, got {digest!r}")
    return digest


def validate_maintainer(name: str, email: str) -> tuple[str, str]:
    name = name.strip()
    email = email.strip()
    if not name or len(name) > 120 or CONTROL_CHARS.search(name) or "<" in name or ">" in name:
        raise ValueError(f"Invalid AUR maintainer name: {name!r}")
    if not email or len(email) > 254 or CONTROL_CHARS.search(email) or not EMAIL_RE.fullmatch(email):
        raise ValueError(f"Invalid AUR maintainer email: {email!r}")
    return name, email


def render_pkgbuild(
    package: str,
    version: str,
    pkgrel: str,
    sha256: str,
    maintainer_name: str = DEFAULT_MAINTAINER_NAME,
    maintainer_email: str = DEFAULT_MAINTAINER_EMAIL,
) -> str:
    if package not in PACKAGES:
        raise ValueError(f"Unknown AUR package: {package!r}")
    spec = PACKAGES[package]
    version = validate_version(version)
    pkgrel = validate_pkgrel(pkgrel)
    sha256 = validate_sha256(sha256, package)
    maintainer_name, maintainer_email = validate_maintainer(maintainer_name, maintainer_email)

    template = (AUR_DIR / spec.template_name).read_text(encoding="utf-8")
    replacements = {
        "@MAINTAINER_NAME@": maintainer_name,
        "@MAINTAINER_EMAIL@": maintainer_email,
        "@PKGVER@": version,
        "@PKGREL@": pkgrel,
        "@SOURCE_SHA256@": sha256,
        "@BIN_SHA256@": sha256,
    }
    rendered = template
    for marker, value in replacements.items():
        rendered = rendered.replace(marker, value)
    leftover = re.findall(r"@[A-Z0-9_]+@", rendered)
    if leftover:
        raise ValueError(f"Unreplaced template placeholders in {spec.template_name}: {leftover}")
    return rendered


def render_srcinfo(package: str, version: str, pkgrel: str, sha256: str) -> str:
    if package not in PACKAGES:
        raise ValueError(f"Unknown AUR package: {package!r}")
    spec = PACKAGES[package]
    version = validate_version(version)
    pkgrel = validate_pkgrel(pkgrel)
    sha256 = validate_sha256(sha256, package)

    lines = [
        f"pkgbase = {spec.pkgname}",
        f"\tpkgdesc = {spec.pkgdesc}",
        f"\tpkgver = {version}",
        f"\tpkgrel = {pkgrel}",
        f"\turl = {REPO_URL}",
        "\tarch = x86_64",
        "\tlicense = MIT",
    ]
    for dep in spec.makedepends:
        lines.append(f"\tmakedepends = {dep}")
    for dep in COMMON_DEPENDS:
        lines.append(f"\tdepends = {dep}")
    for opt in COMMON_OPTDEPENDS:
        lines.append(f"\toptdepends = {opt}")
    for item in spec.provides:
        lines.append(f"\tprovides = {item}")
    for item in spec.conflicts:
        lines.append(f"\tconflicts = {item}")
    for opt in spec.options:
        lines.append(f"\toptions = {opt}")

    if spec.arch_specific_source:
        tarball_url = f"{REPO_URL}/releases/download/v{version}/NotepadCP-{version}-linux-x86_64.tar.gz"
        lines.append(f"\tsource_x86_64 = {tarball_url}")
        lines.append(f"\tsha256sums_x86_64 = {sha256}")
    else:
        source_url = f"{spec.pkgname}-{version}.tar.gz::{REPO_URL}/archive/refs/tags/v{version}.tar.gz"
        lines.append(f"\tsource = {source_url}")
        lines.append(f"\tsha256sums = {sha256}")

    lines.append("")
    lines.append(f"pkgname = {spec.pkgname}")
    return "\n".join(lines) + "\n"


def write_package_dir(
    package: str,
    version: str,
    pkgrel: str,
    sha256: str,
    output_dir: Path,
    maintainer_name: str = DEFAULT_MAINTAINER_NAME,
    maintainer_email: str = DEFAULT_MAINTAINER_EMAIL,
) -> Path:
    pkg_dir = output_dir / package
    pkg_dir.mkdir(parents=True, exist_ok=True)
    pkgbuild = render_pkgbuild(
        package=package,
        version=version,
        pkgrel=pkgrel,
        sha256=sha256,
        maintainer_name=maintainer_name,
        maintainer_email=maintainer_email,
    )
    srcinfo = render_srcinfo(package=package, version=version, pkgrel=pkgrel, sha256=sha256)
    (pkg_dir / "PKGBUILD").write_text(pkgbuild, encoding="utf-8", newline="\n")
    (pkg_dir / ".SRCINFO").write_text(srcinfo, encoding="utf-8", newline="\n")
    return pkg_dir


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--package",
        choices=("all", "notepadcp", "notepadcp-bin"),
        default="all",
        help="which AUR package(s) to render",
    )
    parser.add_argument("--version", required=True, help="stable release version X.Y.Z (without 'v' prefix)")
    parser.add_argument("--pkgrel", default="1", help="AUR package release integer (default: 1)")
    parser.add_argument("--source-sha256", help="SHA-256 of GitHub tag source tarball for notepadcp")
    parser.add_argument("--bin-sha256", help="SHA-256 of NotepadCP-<ver>-linux-x86_64.tar.gz for notepadcp-bin")
    parser.add_argument("--maintainer-name", default=DEFAULT_MAINTAINER_NAME)
    parser.add_argument("--maintainer-email", default=DEFAULT_MAINTAINER_EMAIL)
    parser.add_argument("--output", type=Path, required=True, help="output root directory")
    args = parser.parse_args()

    targets = ("notepadcp", "notepadcp-bin") if args.package == "all" else (args.package,)
    for pkg in targets:
        digest = args.source_sha256 if pkg == "notepadcp" else args.bin_sha256
        if not digest:
            flag = "--source-sha256" if pkg == "notepadcp" else "--bin-sha256"
            parser.error(f"{flag} is required when rendering {pkg}")
        pkg_dir = write_package_dir(
            package=pkg,
            version=args.version,
            pkgrel=args.pkgrel,
            sha256=digest,
            output_dir=args.output,
            maintainer_name=args.maintainer_name,
            maintainer_email=args.maintainer_email,
        )
        print(f"Rendered {pkg} into {pkg_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
