#!/usr/bin/env python3
"""make-logo.py [OUT.png [SIZE]]: draw the Kl logo, a dark chip with pins
and "Kl" (a white K, a red l: the guide's 7-segment red). Drawn at 1024 px
and scaled down. Default: editors/vscode/images/icon.png at 256 px, the VS
Code extension's icon. Needs Pillow and the Ubuntu Bold font.
"""
import pathlib
import sys

from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "editors/vscode/images/icon.png"
SIZE = int(sys.argv[2]) if len(sys.argv) > 2 else 256
FONT = "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf"
S = 1024
DARK = (27, 33, 41, 255)
RED = (255, 106, 82, 255)
WHITE = (240, 243, 246, 255)
PIN = (150, 160, 172, 255)
DOT = (60, 70, 82, 255)


def main():
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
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
    # "Kl", centred; a stroke thickens Ubuntu Bold.
    size = 440
    f = ImageFont.truetype(FONT, size)
    sw, gap = int(size * 0.025), size * 0.03
    wk, wl = d.textlength("K", font=f), d.textlength("l", font=f)
    x = S / 2 - (wk + gap + sw + wl) / 2
    top, bottom = d.textbbox((0, 0), "K", font=f)[1::2]
    y = S / 2 + 10 - (top + bottom) / 2
    d.text((x, y), "K", font=f, fill=WHITE, stroke_width=sw, stroke_fill=WHITE)
    d.text((x + wk + gap + sw, y), "l", font=f, fill=RED, stroke_width=sw, stroke_fill=RED)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    im.resize((SIZE, SIZE), Image.LANCZOS).save(OUT, optimize=True)
    print(f"{OUT}: {SIZE}x{SIZE}")


if __name__ == "__main__":
    main()
