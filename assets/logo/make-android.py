#!/usr/bin/env python3
"""Writes the Android app's icons from assets/logo/logo.svg (run it after changing the logo; needs shapely and
svgpathtools: `pip install shapely svgpathtools`).

- `ic_launcher_foreground.xml`: the logo in colour as a vector, sized for an adaptive icon (108 dp canvas, the mark
  inside the 66 dp circle every launcher mask keeps), on the cream `ic_launcher_background` colour.
- `ic_launcher_monochrome.xml`: the logo as one shape (the black parts cut out), for the themed launcher icons of
  Android 13 and later.
- `ic_stat_pyxee.xml`: the same shape in white on a 24 dp canvas (20 dp of it, the status bar's own margin), for the
  playback notification's small icon.

The shapes are computed (silhouette minus the black disc and stem, plus the cream disc minus the centre dot), not
drawn by hand, so they always match the logo.
"""

import re
import sys
from pathlib import Path

from shapely import affinity
from shapely.geometry import Point, Polygon, box
from shapely.ops import unary_union
from svgpathtools import parse_path

ROOT = Path(__file__).resolve().parents[2]
SVG = ROOT / "assets/logo/logo.svg"
RES = ROOT / "crates/app/gen/android/app/src/main/res"

# The logo's view box: 96 69 1085 1085.
VIEW_X, VIEW_Y, VIEW = 96.0, 69.0, 1085.0
# The mark's size on the 108-unit adaptive canvas: a little over the 66-unit safe circle, since the corners of the
# logo's square are empty.
MARK = 70.0
RED, BLACK, CREAM = "#F00524", "#0F0E0F", "#F2EDE2"


def silhouette() -> Polygon:
    text = SVG.read_text()
    d = re.search(r'<path fill="#F00524" transform="translate\(0 1254\) scale\(\.1 -\.1\)" d="([^"]+)"', text)
    if not d:
        sys.exit("logo.svg: the red path was not found")
    path = parse_path(d.group(1))
    points = []
    for seg in path:
        for i in range(24):
            z = seg.point(i / 24)
            points.append((z.real * 0.1, 1254 - z.imag * 0.1))
    return Polygon(points).buffer(0)


def circle(cx: float, cy: float, r: float):
    return Point(cx, cy).buffer(r, quad_segs=64)


def numbers(text: str) -> dict:
    """The stem rectangle and the circles, read from logo.svg."""
    rect = re.search(r'<rect x="([\d.]+)" y="([\d.]+)" width="([\d.]+)" height="([\d.]+)"', text)
    circles = re.findall(r'<circle cx="([\d.]+)" cy="([\d.]+)" r="([\d.]+)" fill="(#[0-9A-Fa-f]{6})"', text)
    return {
        "rect": tuple(float(v) for v in rect.groups()),
        "circles": [(float(x), float(y), float(r), f.upper()) for x, y, r, f in circles],
    }


def to_canvas(geom, canvas: float = 108, mark: float = MARK):
    """Logo coordinates to a square canvas (by default the 108-unit adaptive icon), the mark centred."""
    s = mark / VIEW
    off = (canvas - mark) / 2
    return affinity.affine_transform(geom, [s, 0, 0, s, off - VIEW_X * s, off - VIEW_Y * s])


def path_data(geom) -> str:
    """An Android `pathData` for a (multi)polygon: every ring a closed sub-path (filled with the even-odd rule)."""
    polys = getattr(geom, "geoms", [geom])
    parts = []
    for poly in polys:
        for ring in [poly.exterior, *poly.interiors]:
            coords = list(ring.coords)[:-1]
            if len(coords) < 3:
                continue
            parts.append("M" + "L".join(f"{x:.2f},{y:.2f}" for x, y in coords) + "Z")
    return "".join(parts)


def vector(paths: list[tuple[str, str]], size: int = 108) -> str:
    body = "".join(
        f'\n    <path\n        android:fillType="evenOdd"\n        android:fillColor="{color}"\n        android:pathData="{data}" />'
        for color, data in paths
    )
    return (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<!-- Made by assets/logo/make-android.py from assets/logo/logo.svg: run it again instead of editing. -->\n"
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
        f'    android:width="{size}dp"\n    android:height="{size}dp"\n'
        f'    android:viewportWidth="{size}"\n    android:viewportHeight="{size}">'
        f"{body}\n</vector>\n"
    )


def main() -> None:
    text = SVG.read_text()
    shape = silhouette()
    n = numbers(text)
    x, y, w, h = n["rect"]
    stem = box(x, y, x + w, y + h).intersection(shape)
    black = [circle(cx, cy, r) for cx, cy, r, f in n["circles"] if f == BLACK]
    cream = [circle(cx, cy, r) for cx, cy, r, f in n["circles"] if f == CREAM]
    if len(black) != 2 or len(cream) != 1:
        sys.exit("logo.svg: expected two black circles (ring, centre dot) and one cream disc")
    ring, dot = sorted(black, key=lambda c: -c.area)
    disc = cream[0]

    red = shape.difference(unary_union([ring, stem]))
    dark = unary_union([ring.intersection(shape), stem]).difference(disc).union(dot)
    light = disc.difference(dot)
    colour = vector(
        [
            (RED, path_data(to_canvas(red))),
            (BLACK, path_data(to_canvas(dark))),
            (CREAM, path_data(to_canvas(light))),
        ]
    )
    whole = red.union(light).simplify(0.4)
    mono = vector([("#FFFFFFFF", path_data(to_canvas(whole)))])
    status = vector([("#FFFFFFFF", path_data(to_canvas(whole, canvas=24, mark=20)))], size=24)

    (RES / "drawable").mkdir(parents=True, exist_ok=True)
    (RES / "drawable/ic_launcher_foreground.xml").write_text(colour)
    (RES / "drawable/ic_launcher_monochrome.xml").write_text(mono)
    (RES / "drawable/ic_stat_pyxee.xml").write_text(status)
    print("wrote ic_launcher_foreground.xml, ic_launcher_monochrome.xml and ic_stat_pyxee.xml")


if __name__ == "__main__":
    main()
