"""Checks main's markdown: every relative link points at a file or folder that exists, and none of the maintainer docs
that live on the `dev` branch has come back.

The maintainer docs keep their paths on `dev` (see that branch's README). Code may name them as `dev:docs/engine.md`;
a markdown link to one, or the file itself on main, fails this check.

Usage: python scripts/check_docs.py   (exit 1 and one line per problem when something is wrong)
"""
from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[1]

# Paths that moved to the dev branch. A file here on main is an error, and so is a link to one.
MOVED = [
    "docs/core.md",
    "docs/engine.md",
    "docs/library.md",
    "docs/shell.md",
    "docs/ui.md",
    "docs/performance.md",
    "docs/measuring.md",
    "docs/development.md",
    "docs/releasing.md",
    "docs/icon.md",
    "docs/android-tauri.md",
    "docs/design",
    "ANDROID_PORT.md",
    "crates/app/installer/README.md",
    "crates/app/binaries/README.md",
]
# Folders whose markdown is not ours (vendored code, dependencies).
SKIP_PREFIXES = ("vendor/", "ui/node_modules/", "target/")

LINK = re.compile(
    r"\]\(\s*<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\s*\)"  # [text](target "title")
    r"|(?:src|href|srcset)=\"([^\"]+)\""  # <img src="..."> <a href="..."> <source srcset="...">
    r"|^\s*\[[^\]]+\]:\s*(\S+)",  # [ref]: target
    re.MULTILINE,
)
CODE_FENCE = re.compile(r"^(```|~~~).*?^\1", re.MULTILINE | re.DOTALL)
INLINE_CODE = re.compile(r"`[^`\n]*`")


def tracked_markdown() -> list[str]:
    out = subprocess.run(["git", "ls-files", "-z", "*.md"], cwd=ROOT, capture_output=True, text=True, check=True).stdout
    return [p for p in out.split("\0") if p and not p.startswith(SKIP_PREFIXES)]


def targets(text: str) -> list[str]:
    text = INLINE_CODE.sub("", CODE_FENCE.sub("", text))
    found = []
    for m in LINK.finditer(text):
        raw = next(g for g in m.groups() if g)
        # srcset may hold "a.webp 1x, b.webp 2x"
        for part in raw.split(","):
            part = part.strip().split(" ")[0]
            if part:
                found.append(part)
    return found


def is_external(target: str) -> bool:
    return bool(re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*:", target)) or target.startswith(("#", "//"))


def problems(root: Path = ROOT, files: list[str] | None = None) -> list[str]:
    out = []
    for moved in MOVED:
        if (root / moved).exists():
            out.append(f"{moved}: maintainer doc is back on main (it lives on the dev branch)")
    moved_abs = {(root / m).resolve() for m in MOVED}
    for rel in files if files is not None else tracked_markdown():
        path = root / rel
        if not path.exists():
            continue
        for target in targets(path.read_text(encoding="utf-8")):
            if is_external(target):
                continue
            clean = unquote(target.split("#", 1)[0].split("?", 1)[0])
            if not clean:
                continue
            dest = (root / clean.lstrip("/")) if clean.startswith("/") else (path.parent / clean)
            dest = dest.resolve()
            if dest in moved_abs:
                out.append(f"{rel}: links {target}, which lives on the dev branch")
            elif not dest.exists():
                out.append(f"{rel}: dead link {target}")
    return out


def main() -> int:
    found = problems()
    for p in found:
        print(p)
    if found:
        print(f"{len(found)} problem(s)")
        return 1
    print("docs: links ok, no maintainer docs on main")
    return 0


if __name__ == "__main__":
    sys.exit(main())
