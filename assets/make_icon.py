# made by CasualArclamp
"""Draws the RNEI maker icon: a page with two waves, in DecSAT's colours.

    python assets/make_icon.py

Writes rnei-maker-256.png (window icon) and rnei-maker.ico (the exe).
"""
from pathlib import Path
from PIL import Image, ImageDraw

HERE = Path(__file__).parent
S = 1024  # drawn large, then scaled down


def draw() -> Image.Image:
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    # Background: almost square corners (DecSAT look).
    d.rounded_rectangle([40, 40, S - 40, S - 40], radius=70, fill=(27, 27, 28, 255))
    # The page, with a folded corner.
    x0, y0, x1, y1 = 250, 150, 700, 820
    fold = 130
    d.polygon([(x0, y0), (x1 - fold, y0), (x1, y0 + fold), (x1, y1), (x0, y1)], fill=(214, 214, 214, 255))
    d.polygon([(x1 - fold, y0), (x1 - fold, y0 + fold), (x1, y0 + fold)], fill=(140, 140, 144, 255))
    # Lines of text and a picture on the page (the timeline colours).
    for i, c in enumerate([(232, 176, 72), (86, 182, 236), (60, 200, 140)]):
        y = 330 + i * 70
        d.rectangle([x0 + 60, y, x1 - 70 - i * 60, y + 34], fill=c + (255,))
    d.rectangle([x0 + 60, 560, x1 - 70, 740], fill=(230, 110, 150, 255))
    # Waves from the page.
    for r, w in [(150, 44), (260, 44)]:
        d.arc([x1 - r + 40, 480 - r, x1 + r + 40, 480 + r], start=-50, end=50, fill=(80, 200, 255, 255), width=w)
    return im


def main() -> None:
    big = draw()
    big.resize((256, 256), Image.LANCZOS).save(HERE / "rnei-maker-256.png")
    big.save(HERE / "rnei-maker.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])


if __name__ == "__main__":
    main()
