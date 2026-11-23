#!/usr/bin/env python3
"""make-logo.py [OUT.png SIZE [--file]]: draw the Kl logo, a dark chip with
pins and "Kl" (a white K, a red l: the guide's 7-segment red). Drawn at
1024 px and scaled down. --file draws the file icon instead: the chip without
pins, its letters larger, legible at 16 px.

With no arguments it writes both images the VS Code extension uses:
editors/vscode/images/icon.png (256 px, the extension's icon; the guide page
shows it too) and editors/vscode/images/kl-file.png (64 px, the icon of .kl
files). Needs Pillow and the Ubuntu Bold font.
"""
import pathlib
import sys

from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
IMAGES = ROOT / "editors/vscode/images"
FONT = "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf"
S = 1024
DARK = (27, 33, 41, 255)
RED = (255, 106, 82, 255)
WHITE = (240, 243, 246, 255)
PIN = (150, 160, 172, 255)
DOT = (60, 70, 82, 255)


def draw(file_icon=False):
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    if file_icon:
        d.rounded_rectangle((40, 40, S - 40, S - 40), radius=150, fill=DARK)
        kl(d, 600)
        return im
    # Four pins a side, then the body over their inner ends.
    m, pw, pl, inset = 150, 54, 105, 90
    span = S - 2 * m - 2 * inset
    for i in range(4):
        c = m + inset + span * i / 3
        for box in [(m - pl, c - pw / 2, m + 20, c + pw / 2), (S - m - 20, c - pw / 2, S - m + pl, c + pw / 2),
                    (c - pw / 2, m - pl, c + pw / 2, m + 20), (c - pw / 2, S - m - 20, c + pw / 2, S - m + pl)]:
            d.rounded_rectangle(box, radius=14, fill=PIN)
    d.rounded_rectangle((m, m, S - m, S - m), radius=70, fill=DARK)
    d.ellipse((m + 50, m + 50, m + 100, m + 100), fill=DOT)  # the pin-1 mark
    kl(d, 440)
    return im


def kl(d, size):
    """"Kl", centred; a stroke thickens Ubuntu Bold."""
    f = ImageFont.truetype(FONT, size)
    sw, gap = int(size * 0.025), size * 0.03
    wk, wl = d.textlength("K", font=f), d.textlength("l", font=f)
    x = S / 2 - (wk + gap + sw + wl) / 2
    top, bottom = d.textbbox((0, 0), "K", font=f)[1::2]
    y = S / 2 + 10 - (top + bottom) / 2
    d.text((x, y), "K", font=f, fill=WHITE, stroke_width=sw, stroke_fill=WHITE)
    d.text((x + wk + gap + sw, y), "l", font=f, fill=RED, stroke_width=sw, stroke_fill=RED)


def write(out, size, file_icon):
    out.parent.mkdir(parents=True, exist_ok=True)
    draw(file_icon).resize((size, size), Image.LANCZOS).save(out, optimize=True)
    print(f"{out}: {size}x{size}")


def main():
    args = [a for a in sys.argv[1:] if a != "--file"]
    if args:
        write(pathlib.Path(args[0]), int(args[1]) if len(args) > 1 else 256, "--file" in sys.argv)
    else:
        write(IMAGES / "icon.png", 256, False)
        write(IMAGES / "kl-file.png", 64, True)


if __name__ == "__main__":
    main()
