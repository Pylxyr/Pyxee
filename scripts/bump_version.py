#!/usr/bin/env python3
"""Keeps the app version in one step across every file that carries it.

python scripts/bump_version.py 1.1.0          set the version everywhere, print next steps
python scripts/bump_version.py --check v1.1.0 fail unless every file equals the tag (used by CI)
python scripts/bump_version.py --next patch   print the next version (patch, minor or major)
python scripts/bump_version.py --current      print the current version

Files: Cargo.toml ([workspace.package]), Cargo.lock (the pyxee-* and xtask entries),
ui/package.json, ui/package-lock.json, crates/app/tauri.conf.json and, for final releases only,
packaging/arch/PKGBUILD (its pkgver; a pre-release such as 0.5.2-rc1 leaves it on the last final release,
because pkgver cannot contain a hyphen and the Arch package builds from a release tag) and README.md (the installer's
file name, `Pyxee_<version>_x64-setup.exe`, in the install line: it points to the latest release, a final one).
Standard library only.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CARGO_TOML = ROOT / "Cargo.toml"
CARGO_LOCK = ROOT / "Cargo.lock"
PACKAGE = ROOT / "ui" / "package.json"
PACKAGE_LOCK = ROOT / "ui" / "package-lock.json"
TAURI_CONF = ROOT / "crates" / "app" / "tauri.conf.json"
PKGBUILD = ROOT / "packaging" / "arch" / "PKGBUILD"
README = ROOT / "README.md"

# How big a release each bump kind is, so a pre-release can tell whether a requested bump is already covered.
_LEVEL = {"patch": 0, "minor": 1, "major": 2}
SEMVER = re.compile(r"^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$")
# [workspace.package] table: the first `version = "..."` after the header.
WORKSPACE_VERSION = re.compile(r'(\[workspace\.package\][^\[]*?^version = ")([^"]*)(")', re.MULTILINE | re.DOTALL)
# The Arch package's `pkgver=...` line (the release tag it builds from).
PKGVER = re.compile(r"(^pkgver=)([^\s#]*)", re.MULTILINE)
# The installer's file name in README.md's install line.
README_INSTALLER = re.compile(r"(Pyxee_)(\d+\.\d+\.\d+)(_x64-setup\.exe)")
# Cargo.lock entries for our own crates (pyxee-* and xtask); third-party crates are never touched.
LOCK_ENTRY = re.compile(r'(^name = "(?:pyxee-[\w-]+|xtask)"\nversion = ")([^"]*)(")', re.MULTILINE)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _write(path: Path, text: str) -> None:
    # newline="" keeps the file's own line endings (the repo is edited on Windows).
    with path.open("w", encoding="utf-8", newline="") as handle:
        handle.write(text)


def _json(path: Path) -> dict:
    return json.loads(_read(path))


def _write_json(path: Path, data: dict) -> None:
    _write(path, json.dumps(data, indent=2, ensure_ascii=False) + "\n")


def read_versions() -> dict[str, str | None]:
    """{label: version} for every place that carries the version."""
    found: dict[str, str | None] = {}
    match = WORKSPACE_VERSION.search(_read(CARGO_TOML))
    found["Cargo.toml [workspace.package]"] = match.group(2) if match else None
    # Only a final release has an Arch package version; a pre-release leaves pkgver on the last final one.
    if PKGBUILD.exists() and match and "-" not in match.group(2):
        pkgver = PKGVER.search(_read(PKGBUILD))
        found["packaging/arch/PKGBUILD pkgver"] = pkgver.group(2) if pkgver else None
    if README.exists() and match and "-" not in match.group(2):
        names = {m.group(2) for m in README_INSTALLER.finditer(_read(README))}
        # Every installer name it gives must agree; none at all is a mistake too.
        found["README.md installer name"] = names.pop() if len(names) == 1 else (", ".join(sorted(names)) or None)
    if CARGO_LOCK.exists():
        for entry in LOCK_ENTRY.finditer(_read(CARGO_LOCK)):
            name = entry.group(0).split('"')[1]
            found[f"Cargo.lock {name}"] = entry.group(2)
    found["ui/package.json"] = _json(PACKAGE).get("version")
    if PACKAGE_LOCK.exists():
        lock = _json(PACKAGE_LOCK)
        found["ui/package-lock.json"] = lock.get("version")
        found["ui/package-lock.json (root package)"] = (lock.get("packages", {}).get("") or {}).get("version")
    found["crates/app/tauri.conf.json"] = _json(TAURI_CONF).get("version")
    return found


def current_version() -> str:
    return _json(PACKAGE)["version"]


def next_version(current: str, kind: str) -> str:
    """The version after `current`. A pre-release already says what kind of release it is heading for:
    X.Y.Z-rcN with Z > 0 is a patch, X.Y.0-rcN a minor, X.0.0-rcN a major. Asking for that kind (or a smaller
    one) releases the candidate itself, because that version has not shipped yet: 0.6.0-rc4 + minor = 0.6.0,
    0.6.0-rc4 + patch = 0.6.0, 0.5.1-rc1 + patch = 0.5.1. Asking for a bigger kind bumps from the base:
    0.5.1-rc1 + minor = 0.6.0, 0.6.0-rc4 + major = 1.0.0. To cut the next candidate, give the exact version."""
    if not SEMVER.match(current):
        raise ValueError(f"'{current}' is not MAJOR.MINOR.PATCH[-suffix].")
    if kind not in _LEVEL:
        raise ValueError(f"Unknown bump kind '{kind}' (use patch, minor or major).")
    major, minor, patch = (int(part) for part in current.split("-", 1)[0].split("."))
    if "-" in current:
        heading_for = "patch" if patch else "minor" if minor else "major"
        if _LEVEL[kind] <= _LEVEL[heading_for]:
            return f"{major}.{minor}.{patch}"
    if kind == "major":
        return f"{major + 1}.0.0"
    if kind == "minor":
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def check(tag: str) -> int:
    expected = tag.removeprefix("v")
    if not SEMVER.match(expected):
        print(f"'{tag}' is not a vMAJOR.MINOR.PATCH[-suffix] tag.", file=sys.stderr)
        return 1
    versions = read_versions()
    for label, found in versions.items():
        print(f"{'ok  ' if found == expected else 'FAIL'} {label}: {found}")
    if any(found != expected for found in versions.values()):
        print(
            f"\nThe tag says {expected} but the files above disagree. Run: python scripts/bump_version.py {expected}",
            file=sys.stderr,
        )
        return 1
    return 0


def bump(version: str) -> int:
    if not SEMVER.match(version):
        print(f"'{version}' is not MAJOR.MINOR.PATCH (optionally -rc1 etc.).", file=sys.stderr)
        return 1
    text, count = WORKSPACE_VERSION.subn(lambda m: f"{m.group(1)}{version}{m.group(3)}", _read(CARGO_TOML), count=1)
    if not count:
        print("[workspace.package] version not found in Cargo.toml", file=sys.stderr)
        return 1
    _write(CARGO_TOML, text)
    if CARGO_LOCK.exists():
        _write(CARGO_LOCK, LOCK_ENTRY.sub(lambda m: f"{m.group(1)}{version}{m.group(3)}", _read(CARGO_LOCK)))
    for path in (PACKAGE, PACKAGE_LOCK):
        if path.exists():
            data = _json(path)
            data["version"] = version
            if "" in data.get("packages", {}):
                data["packages"][""]["version"] = version
            _write_json(path, data)
    conf = _json(TAURI_CONF)
    conf["version"] = version
    _write_json(TAURI_CONF, conf)
    files = "Cargo.toml, Cargo.lock, ui/package.json, ui/package-lock.json and tauri.conf.json"
    if PKGBUILD.exists() and "-" not in version:
        pkg, pkg_count = PKGVER.subn(lambda m: f"{m.group(1)}{version}", _read(PKGBUILD), count=1)
        if not pkg_count:
            print("pkgver not found in packaging/arch/PKGBUILD", file=sys.stderr)
            return 1
        _write(PKGBUILD, pkg)
        files = "Cargo.toml, Cargo.lock, ui/package.json, ui/package-lock.json, tauri.conf.json and packaging/arch/PKGBUILD"
    if README.exists() and "-" not in version:
        readme, readme_count = README_INSTALLER.subn(lambda m: f"{m.group(1)}{version}{m.group(3)}", _read(README))
        if not readme_count:
            print("the installer's name (Pyxee_<version>_x64-setup.exe) not found in README.md", file=sys.stderr)
            return 1
        _write(README, readme)
        files = files.replace(" and packaging", ", packaging") + " and README.md"
    print(f"Version set to {version} in {files}.")
    return 0


def main(argv: list[str]) -> int:
    try:
        if len(argv) == 3 and argv[1] == "--check":
            return check(argv[2])
        if len(argv) == 3 and argv[1] == "--next":
            print(next_version(current_version(), argv[2]))
            return 0
        if len(argv) == 2 and argv[1] == "--current":
            print(current_version())
            return 0
        if len(argv) == 2 and not argv[1].startswith("-"):
            return bump(argv[1].removeprefix("v"))
    except ValueError as exc:
        print(exc, file=sys.stderr)
        return 1
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
