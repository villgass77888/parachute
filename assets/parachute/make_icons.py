"""Draw Parachute's icons and logo images from one set of shapes.

    .venv/Scripts/python.exe assets/parachute/make_icons.py

Writes parachute.ico, tray-idle.ico, tray-active.ico, logo-light.png and
logo-dark.png next to this file. The SVG files hold the same shapes by hand.
Uses Pillow only (already a dependency of the brain). Colours: tokens.json.
"""

from __future__ import annotations

import json
import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
COLORS = json.loads((HERE / "tokens.json").read_text(encoding="utf-8"))["color"]
SCALE = 8  # draw large, then shrink: smooth edges
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
# Canopy edge points on the 64-unit grid, left to right; the load hangs below.
EDGE = [10, 21, 32, 43, 54]
RIM, TOP, LOAD = 31, 11, (32, 52)


def canopy(scale: float) -> list[tuple[float, float]]:
    """The dome, then the four scallops back along the rim."""
    cx, rx, ry = 32, 22, RIM - TOP
    pts = [(cx - rx * math.cos(math.pi * i / 60), RIM - ry * math.sin(math.pi * i / 60)) for i in range(61)]
    for right, left in zip(EDGE[:0:-1], EDGE[-2::-1]):
        for i in range(1, 13):
            t = i / 12
            pts.append((right + (left - right) * t, RIM - 4.5 * 4 * t * (1 - t) / 2))
    return [(x * scale, y * scale) for x, y in pts]


def app_icon(size: int) -> Image.Image:
    s = size * SCALE / 64
    im = Image.new("RGBA", (size * SCALE, size * SCALE), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, 64 * s - 1, 64 * s - 1), radius=15 * s, fill=COLORS["emerald"])
    # Small sizes: two lines instead of four, and heavier, so they stay clear.
    small = size <= 24
    for x in (EDGE[0], EDGE[-1]) if small else (EDGE[0], EDGE[1], EDGE[3], EDGE[4]):
        d.line((x * s, RIM * s, LOAD[0] * s, LOAD[1] * s), fill="#FFFFFF", width=round((4 if small else 2) * s))
    d.polygon(canopy(s), fill="#FFFFFF")
    r = (6 if small else 4.5) * s
    d.ellipse((LOAD[0] * s - r, LOAD[1] * s - r, LOAD[0] * s + r, LOAD[1] * s + r), fill="#FFFFFF")
    return im.resize((size, size), Image.LANCZOS)


def tray_icon(size: int, active: bool) -> Image.Image:
    """Idle: outline. Active: filled canopy with an ember load.

    A white plate sits behind it, so it reads on light and dark taskbars."""
    s = size * SCALE / 64
    im = Image.new("RGBA", (size * SCALE, size * SCALE), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, 64 * s - 1, 64 * s - 1), radius=14 * s, fill="#FFFFFF")
    green, w = COLORS["emerald"], round(6 * s)
    for x in (9, 55):
        d.line((x * s, 32 * s, 32 * s, 54 * s), fill=green, width=w)
    box = (7 * s, 8 * s, 57 * s, 56 * s)
    if active:
        d.pieslice(box, 180, 360, fill=green)
        d.ellipse((23 * s, 43 * s, 41 * s, 61 * s), fill=COLORS["ember"])
    else:
        d.arc(box, 180, 360, fill=green, width=w)
        d.line((7 * s, 32 * s, 57 * s, 32 * s), fill=green, width=w)
    return im.resize((size, size), Image.LANCZOS)


def save_ico(name: str, images: list[Image.Image]) -> None:
    largest = images[-1]
    largest.save(HERE / name, format="ICO", sizes=[i.size for i in images], append_images=images[:-1])


def logo(name: str, ink: str) -> None:
    font = None
    for face in ("seguisb.ttf", "DejaVuSans-Bold.ttf"):
        try:
            font = ImageFont.truetype(face, 150)
            break
        except OSError:
            continue
    if font is None:
        raise SystemExit("no usable font for the wordmark")
    im = Image.new("RGBA", (1100, 256), (0, 0, 0, 0))
    im.alpha_composite(app_icon(216), (8, 20))
    ImageDraw.Draw(im).text((262, 128), "Parachute", font=font, fill=ink, anchor="lm")
    im.crop((0, 0, im.getbbox()[2] + 8, 256)).save(HERE / name, optimize=True)


if __name__ == "__main__":
    save_ico("parachute.ico", [app_icon(s) for s in SIZES])
    save_ico("tray-idle.ico", [tray_icon(s, False) for s in SIZES[:7]])
    save_ico("tray-active.ico", [tray_icon(s, True) for s in SIZES[:7]])
    logo("logo-light.png", COLORS["ink"])
    logo("logo-dark.png", "#FFFFFF")
