"""Draw Casper's icons and logo images from one set of shapes.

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


def ghost(d: ImageDraw.ImageDraw, s: float, fill: str, eyes: str | None, grow: float = 0.0, k: float = 0.80) -> None:
    """Casper on the 64-unit grid: a dome, a wavy skirt, one arm up. Same
    shape as `outline` in clients/windows-app/src/ghost.rs."""

    def at(x: float, y: float) -> tuple[float, float]:
        return ((32 + x * k) * s, (32 + (y + 1.5) * k) * s)

    head = 26 + grow
    pts = [(-head * math.cos(math.pi * i / 60), -12 - head * math.sin(math.pi * i / 60)) for i in range(61)]
    wide = 29.5 + grow
    for i in range(61):
        u = i / 60
        hem = max(math.sin(math.pi * u), 0.0) ** 0.35
        pts.append((wide * (1 - 2 * u), 30 + grow + hem * (-2 + 9 * (0.5 - 0.5 * math.cos(7 * math.pi * u)))))
    for (x0, y0), (x1, y1) in (((-22, 4), (-31, 14)), ((22, 0), (34, -11))):
        r = 5.5 + grow
        d.line((*at(x0, y0), *at(x1, y1)), fill=fill, width=round(2 * r * k * s))
        (cx, cy), q = at(x1, y1), r * k * s
        d.ellipse((cx - q, cy - q, cx + q, cy + q), fill=fill)
    d.polygon([at(x, y) for x, y in pts], fill=fill)
    if eyes:
        for x in (-9.5, 9.5):
            (cx, cy), rx, ry = at(x, -10), 5.4 * k * s, 8.2 * k * s
            d.ellipse((cx - rx, cy - ry, cx + rx, cy + ry), fill=eyes)


def app_icon(size: int) -> Image.Image:
    """White on a tile that goes from emerald to violet."""
    n = size * SCALE
    s = n / 64
    tile = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    a, b = (0x12, 0xA8, 0x7A), (0x6A, 0x4B, 0xE0)
    ramp = Image.linear_gradient("L").resize((n, n))
    ramp = Image.blend(ramp, ramp.rotate(90), 0.5)
    ground = Image.composite(Image.new("RGBA", (n, n), (*b, 255)), Image.new("RGBA", (n, n), (*a, 255)), ramp)
    mask = Image.new("L", (n, n), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, n - 1, n - 1), radius=15 * s, fill=255)
    tile.paste(ground, (0, 0), mask)
    ghost(ImageDraw.Draw(tile), s, "#FFFFFF", "#1E1838", k=0.72)
    return tile.resize((size, size), Image.LANCZOS)


def tray_icon(size: int, active: bool) -> Image.Image:
    """The ghost alone. Idle: white. Active: emerald.

    A dark line around it, so it reads on light and dark taskbars."""
    n = size * SCALE
    s = n / 64
    im = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    ghost(d, s, "#1E1838", None, grow=4.5)
    ghost(d, s, "#34D399" if active else "#FFFFFF", "#1E1838")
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
    ImageDraw.Draw(im).text((262, 128), "Casper", font=font, fill=ink, anchor="lm")
    im.crop((0, 0, im.getbbox()[2] + 8, 256)).save(HERE / name, optimize=True)


if __name__ == "__main__":
    save_ico("parachute.ico", [app_icon(s) for s in SIZES])
    save_ico("tray-idle.ico", [tray_icon(s, False) for s in SIZES[:7]])
    save_ico("tray-active.ico", [tray_icon(s, True) for s in SIZES[:7]])
    logo("logo-light.png", COLORS["ink"])
    logo("logo-dark.png", "#FFFFFF")
