"""The Android app must not pull Tauri in, directly or through a dependency.

Runs `cargo tree` for every crate the Android app links and fails if any
package whose name starts with "tauri" shows up, for any target.

    py scripts/check_tauri_free.py
"""

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Every crate the Android app links, and the FFI crate that is the app's native library.
SHARED = [
    "pyxee-core",
    "pyxee-audio",
    "pyxee-sources",
    "pyxee-library",
    "pyxee-lyrics",
    "pyxee-shell",
    "pyxee-net",
    "pyxee-runtime",
    "pyxee-ffi",
]


def tauri_packages(tree: str) -> list[str]:
    """Package names starting with tauri in `cargo tree --prefix none` output."""
    found = set()
    for line in tree.splitlines():
        name = line.strip().split(" ", 1)[0]
        if name.startswith("tauri"):
            found.add(name)
    return sorted(found)


def tree(crate: str) -> str:
    out = subprocess.run(
        ["cargo", "tree", "-q", "-p", crate, "-e", "normal,build", "--target", "all", "--prefix", "none"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if out.returncode != 0:
        sys.exit(f"cargo tree -p {crate} failed:\n{out.stderr}")
    return out.stdout


def main() -> int:
    bad = {c: p for c in SHARED if (p := tauri_packages(tree(c)))}
    for crate, packages in bad.items():
        print(f"{crate} depends on {', '.join(packages)}")
    if bad:
        return 1
    print(f"tauri-free: {len(SHARED)} shared crates")
    return 0


if __name__ == "__main__":
    sys.exit(main())
