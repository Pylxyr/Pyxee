"""Refresh the reviewed yt-dlp-ejs wheel. Change all pins together after review."""
import argparse
import hashlib
import io
from pathlib import Path
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / "crates/sources/ejs"
URL = "https://files.pythonhosted.org/packages/96/5b/283da7401a1450e3da44781dc95c6877ffb66769094e4cccf2a3f5443a66/yt_dlp_ejs-0.9.0-py3-none-any.whl"
WHEEL = "26645e3c6ef8cf9fe1ecd99fbbc56c4e2571ee00d0e405bf042b8ceeed55659b"
PINS = {
    "yt_dlp_ejs/yt/solver/core.min.js": "0d53402acfb7633a0cef0f7721a4c6afcaf535e69b9929b3735cd91d86b4d304",
    "yt_dlp_ejs/yt/solver/lib.min.js": "e6fe4b2737342acc9d89fa5f92d396327f70e4eb440502559dd10698db4eeb92",
    "yt_dlp_ejs-0.9.0.dist-info/licenses/LICENSE": "b5065838cbac452dfc855ba6e6e031481ad2c68406f70d21ead9321374653e6c",
}


def checked(data, sha):
    if hashlib.sha256(data).hexdigest() != sha:
        raise ValueError("unexpected solver digest")
    return data


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--wheel", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if args.check:
        for name, digest in PINS.items():
            checked((DEST / Path(name).name).read_bytes(), digest)
        return
    data = args.wheel.read_bytes() if args.wheel else urllib.request.urlopen(URL, timeout=30).read()
    with zipfile.ZipFile(io.BytesIO(checked(data, WHEEL))) as wheel:
        files = {Path(name).name: checked(wheel.read(name), sha) for name, sha in PINS.items()}
    DEST.mkdir(exist_ok=True)
    for name, data in files.items():
        (DEST / name).write_bytes(data)


if __name__ == "__main__":
    main()
