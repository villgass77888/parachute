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

from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = Path(__file__).resolve().parent
COLORS = json.loads((HERE / "tokens.json").read_text(encoding="utf-8"))["color"]
SCALE = 8  # draw large, then shrink: smooth edges
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


INK = "#221A42"
K = 1.0  # its size on the grid; the rest is for the light


def at(x: float, y: float, s: float) -> tuple[float, float]:
    """From the ghost's own units (0, 0: the middle of the edge it holds) to
    the 64-unit grid, and from there to pixels."""
    return ((32 + x * K) * s, (53 + y * K) * s)


def body(d: ImageDraw.ImageDraw, s: float, fill, grow: float = 0.0) -> None:
    """Casper looks over an edge: a dome with a flat foot. Same shape as
    `peeking` in clients/windows-app/src/ghost.rs."""
    head = 23 + grow
    dome = [(-head * math.cos(math.pi * i / 60), -21 - head * math.sin(math.pi * i / 60)) for i in range(61)]
    d.polygon([at(x, y, s) for x, y in [*dome, (head, grow), (-head, grow)]], fill=fill)


def fingers(d: ImageDraw.ImageDraw, s: float, fill, line: str | None, grow: float = 0.0) -> None:
    """Two little hands on the edge."""
    for hand in (-18.0, 18.0):
        for n in range(3):
            x, r = hand + (n - 1) * 5.4, 2.7 + grow
            top = -8.5 - (1.2 if n == 1 else 0.0)
            box = (*at(x - r, top - grow, s), *at(x + r, 3.2 + grow, s))
            width = max(1, round(0.9 * s)) if line else 0
            d.rounded_rectangle(box, radius=r * K * s, fill=fill, outline=line, width=width)


def oval(d: ImageDraw.ImageDraw, s: float, x: float, y: float, rx: float, ry: float, fill) -> None:
    d.ellipse((*at(x - rx, y - ry, s), *at(x + rx, y + ry, s)), fill=fill)


def face(d: ImageDraw.ImageDraw, s: float, small: bool) -> None:
    for x in (-9.6, 9.6):
        if small:
            oval(d, s, x, -24, 5.6, 8.6, INK)
            continue
        oval(d, s, x, -25, 8.0, 10.0, INK)
        oval(d, s, x, -25, 6.7, 8.7, "#FFFFFF")
        oval(d, s, x - 0.6, -24, 4.3, 5.8, INK)
        oval(d, s, x - 2.0, -26.4, 1.6, 2.0, "#FFFFFF")
    if not small:
        d.arc((*at(-5, -17, s), *at(5, -8.6, s)), 20, 160, fill=INK, width=round(1.9 * s))


def slope(n: int, stops: list[tuple[int, int, int]]) -> Image.Image:
    """Three colours from the upper left to the lower right."""
    ramp = Image.linear_gradient("L").resize((n, n))
    ramp = Image.blend(ramp, ramp.rotate(90), 0.5)
    first = ramp.point(lambda v: min(255, v * 2))
    second = ramp.point(lambda v: max(0, v * 2 - 255))
    a, b, c = (Image.new("RGB", (n, n), stop) for stop in stops)
    return Image.composite(c, Image.composite(b, a, first), second)


def app_icon(size: int) -> Image.Image:
    """Glass on nothing, with a light around it: rose, violet, blue."""
    n = size * SCALE
    s = n / 64
    small = size < 32
    out = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    light = slope(n, [(255, 110, 160), (190, 110, 255), (80, 130, 255)]).convert("RGBA")
    if not small:
        for grow, blur, strong in ((3.0, 4.2, 0.55), (1.6, 1.6, 0.75)):
            halo = Image.new("L", (n, n), 0)
            body(ImageDraw.Draw(halo), s, 255, grow)
            halo = halo.filter(ImageFilter.GaussianBlur(blur * s)).point(lambda v, k=strong: round(v * k))
            light.putalpha(halo)
            out.alpha_composite(light)
    # A rim of coloured glass, and the pearl in it.
    rim = Image.new("L", (n, n), 0)
    body(ImageDraw.Draw(rim), s, 255, 1.4 if small else 0.6)
    light.putalpha(rim)
    out.alpha_composite(light)
    pearl = slope(n, [(255, 255, 255), (240, 234, 255), (184, 196, 255)]).convert("RGBA")
    inner = Image.new("L", (n, n), 0)
    body(ImageDraw.Draw(inner), s, 236, -0.9)
    pearl.putalpha(inner)
    out.alpha_composite(pearl)
    d = ImageDraw.Draw(out)
    if not small:
        shine = Image.new("RGBA", (n, n), (255, 255, 255, 0))
        oval(ImageDraw.Draw(shine), s, -11, -37.5, 6.5, 3.2, (255, 255, 255, 255))
        out.alpha_composite(shine.filter(ImageFilter.GaussianBlur(1.0 * s)))
    face(d, s, small)
    fingers(d, s, "#F4F0FF", "#8C7FD6")
    return out.resize((size, size), Image.LANCZOS)


def tray_icon(size: int, active: bool) -> Image.Image:
    """The same ghost, flat. Idle: white. Active: emerald.

    A dark line around it, so it reads on light and dark taskbars."""
    n = size * SCALE
    s = n / 64
    im = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    fill = "#34D399" if active else "#FFFFFF"
    body(d, s, INK, 3.4)
    fingers(d, s, INK, None, 2.4)
    body(d, s, fill)
    face(d, s, size < 32)
    fingers(d, s, fill, INK)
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
