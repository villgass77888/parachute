"""Make Casper's icons and logo images from the two pictures of him.

    .venv/Scripts/python.exe assets/parachute/make_icons.py [folder]

casper.png (with his light) and casper-plain.png (without) are painted by the
app's own shader. With a folder they are made anew from what the test
`ghost_picture` wrote there with FREEFALL_WRITE_ICON=<folder>.

Writes parachute.ico, tray-idle.ico, tray-active.ico, logo-light.png,
logo-dark.png and mark.bgra (the mark in the app's windows) next to this file.
Uses Pillow only (already a dependency of the brain). Colours: tokens.json.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

HERE = Path(__file__).resolve().parent
COLORS = json.loads((HERE / "tokens.json").read_text(encoding="utf-8"))["color"]
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
INK = "#0B1C4D"
SIDE = 768  # of the pictures the test writes


def take(folder: Path) -> None:
    """The test's raw points become the two pictures in this folder."""
    for name in ("casper", "casper-plain"):
        raw = (folder / f"{name}.bgra").read_bytes()
        im = Image.frombytes("RGBa", (SIDE, SIDE), raw, "raw", "BGRa").convert("RGBA")
        im.resize((512, 512), Image.LANCZOS).save(HERE / f"{name}.png", optimize=True)


def lit() -> Image.Image:
    """Casper in his light, as large as fits."""
    im = Image.open(HERE / "casper.png").convert("RGBA")
    return im.crop((36, 36, 476, 476))


def plain() -> Image.Image:
    """Only Casper, in a square around him."""
    im = Image.open(HERE / "casper-plain.png").convert("RGBA")
    left, top, right, foot = im.getchannel("A").point(lambda v: 255 if v > 40 else 0).getbbox()
    side = max(right - left, foot - top)
    out = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    out.alpha_composite(im.crop((left, top, right, foot)), ((side - right + left) // 2, (side - foot + top) // 2))
    return out


def lined(size: int, tint: str | None = None) -> Image.Image:
    """Small: Casper with a dark line around him, so he reads on light and dark
    ground. `tint`: in this colour instead of white."""
    n = 512
    line = n // size
    him = plain().resize((n - 2 * line, n - 2 * line), Image.LANCZOS)
    if tint:
        ink = Image.new("RGB", him.size, tint)
        him = Image.merge("RGBA", (*ImageChops.multiply(him.convert("RGB"), ink).split(), him.getchannel("A")))
    shape = Image.new("L", (n, n), 0)
    shape.paste(him.getchannel("A"), (line, line))
    around = shape.filter(ImageFilter.GaussianBlur(line * 0.6)).point(lambda v: min(255, v * 5))
    out = Image.new("RGBA", (n, n), INK)
    out.putalpha(around)
    out.alpha_composite(him, (line, line))
    return out.resize((size, size), Image.LANCZOS)


def app_icon(size: int) -> Image.Image:
    return lined(size) if size < 32 else lit().resize((size, size), Image.LANCZOS)


def tray_icon(size: int, active: bool) -> Image.Image:
    """Idle: white. Active: blue."""
    return lined(size, "#4FA3FF" if active else None)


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
    if len(sys.argv) > 1:
        take(Path(sys.argv[1]))
    save_ico("parachute.ico", [app_icon(s) for s in SIZES])
    save_ico("tray-idle.ico", [tray_icon(s, False) for s in SIZES[:7]])
    save_ico("tray-active.ico", [tray_icon(s, True) for s in SIZES[:7]])
    logo("logo-light.png", COLORS["ink"])
    logo("logo-dark.png", "#FFFFFF")
    mark = lit().resize((128, 128), Image.LANCZOS).convert("RGBa")
    (HERE / "mark.bgra").write_bytes(mark.tobytes("raw", "BGRa"))
