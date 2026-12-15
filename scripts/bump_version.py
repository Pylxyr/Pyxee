#!/usr/bin/env python3
"""Keeps the app version in one step across every file that carries it.

python scripts/bump_version.py 1.1.0          set the version everywhere, print next steps
python scripts/bump_version.py --check v1.1.0 fail unless every file equals the tag (used by CI)
python scripts/bump_version.py --next patch   print the next version (patch, minor or major)
python scripts/bump_version.py --current      print the current version

Files: Cargo.toml ([workspace.package]), Cargo.lock (the pyxee-* and xtask entries),
ui/package.json, ui/package-lock.json, crates/app/tauri.conf.json, android/version.properties (the Android app's
versionName, and the versionCode derived from it: see android_version_code) and, for final releases only,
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
# The Android app's version, read by android/app/build.gradle.kts (versionName and versionCode).
ANDROID_VERSION = ROOT / "android" / "version.properties"
ANDROID_HEADER = (
    "# The Android app's version. Written by scripts/bump_version.py, which keeps it in step with every other\n"
    "# version file; read by app/build.gradle.kts. Do not edit by hand.\n"
)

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


def android_version_code(version: str) -> int:
    """The Android versionCode: it must rise with every release, and a final release must beat its own candidates.
    MAJOR * 1_000_000 + MINOR * 10_000 + PATCH * 100 + stage, where stage is N for X.Y.Z-rcN (1 to 98) and 99 for the
    final X.Y.Z. So 0.9.7-rc1 is 90701, 0.9.7 is 90799 and 0.9.8-rc1 is 90801. Only X.Y.Z and X.Y.Z-rcN have an
    order; MINOR and PATCH stay below 100."""
    match = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)(?:-(.+))?", version)
    if not match:
        raise ValueError(f"'{version}' is not MAJOR.MINOR.PATCH[-rcN].")
    major, minor, patch = (int(part) for part in match.group(1, 2, 3))
    suffix = match.group(4)
    if suffix is None:
        stage = 99
    else:
        candidate = re.fullmatch(r"rc(\d{1,2})", suffix)
        if not candidate or not 1 <= int(candidate.group(1)) <= 98:
            raise ValueError(f"The Android app takes X.Y.Z or X.Y.Z-rcN (1 to 98), not '{version}': its versionCode needs an order.")
        stage = int(candidate.group(1))
    if major > 2000 or minor > 99 or patch > 99:
        raise ValueError(f"'{version}' does not fit the Android versionCode scheme (MAJOR up to 2000, MINOR and PATCH up to 99).")
    return major * 1_000_000 + minor * 10_000 + patch * 100 + stage


def _android_properties() -> dict[str, str]:
    props: dict[str, str] = {}
    for line in _read(ANDROID_VERSION).splitlines():
        line = line.strip()
        if line and not line.startswith("#") and "=" in line:
            key, value = line.split("=", 1)
            props[key.strip()] = value.strip()
    return props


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
    if ANDROID_VERSION.exists():
        found["android/version.properties versionName"] = _android_properties().get("versionName")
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
    failed = any(found != expected for found in versions.values())
    if ANDROID_VERSION.exists():
        # The code is derived from the version, so it is checked against the scheme, not against the tag's text.
        code, want = _android_properties().get("versionCode"), str(android_version_code(expected))
        print(f"{'ok  ' if code == want else 'FAIL'} android/version.properties versionCode: {code} (expected {want})")
        failed = failed or code != want
    if failed:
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
    # Worked out before anything is written, so a version the Android app cannot carry leaves every file as it was.
    android_code = android_version_code(version) if ANDROID_VERSION.parent.is_dir() else None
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
    if android_code is not None:
        _write(ANDROID_VERSION, f"{ANDROID_HEADER}versionName={version}\nversionCode={android_code}\n")
        files = files.replace(" and tauri.conf.json", ", tauri.conf.json and android/version.properties")
    if PKGBUILD.exists() and "-" not in version:
        pkg, pkg_count = PKGVER.subn(lambda m: f"{m.group(1)}{version}", _read(PKGBUILD), count=1)
        if not pkg_count:
            print("pkgver not found in packaging/arch/PKGBUILD", file=sys.stderr)
            return 1
        _write(PKGBUILD, pkg)
        files = files.replace(" and android/version.properties", ", android/version.properties") if android_code is not None else files
        files = files.replace(" and tauri.conf.json", ", tauri.conf.json") + " and packaging/arch/PKGBUILD"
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
