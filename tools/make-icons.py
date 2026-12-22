"""Draws Mimi's icon: the red seal with a keyhole from the splash screen (crates/mimi-app/src/splash.rs).

  python -I tools/make-icons.py preview <out.png>     a sheet of the seal at several sizes, for looking at
  python -I tools/make-icons.py write                 writes assets/mimi.ico, mimi.png, mimi-32.png and extension/icons/

Needs Pillow. Every size is drawn from the same shapes (big, then scaled down), so the app, the
installer and the Chrome extension agree. Small sizes drop the thin inner border and draw the
keyhole larger, because fine lines disappear at 16 px.
"""
import struct
import sys
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageDraw

RED = (196, 40, 34, 255)
CREAM = (246, 222, 170, 255)
BIG = 1024  # drawn this large, then scaled down


def seal_big(detailed: bool) -> Image.Image:
    """The seal at BIG x BIG, on a transparent background."""
    im = Image.new("RGBA", (BIG, BIG), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    margin = BIG * 0.04
    side = BIG - 2 * margin
    c = BIG / 2
    d.rounded_rectangle([margin, margin, BIG - margin, BIG - margin], radius=side * 0.15, fill=RED)
    if detailed:
        inset = side * 0.09
        d.rounded_rectangle(
            [margin + inset, margin + inset, BIG - margin - inset, BIG - margin - inset],
            radius=side * 0.09,
            outline=CREAM,
            width=max(2, round(side * 0.034)),
        )
    # The keyhole: a round head over a tapering slot. Larger when there is no border to make room for.
    k = 1.0 if detailed else 1.3
    head_r = side * 0.14 * k
    head_c = (c, c - side * 0.09 * k + (0 if detailed else side * 0.02))
    d.ellipse([head_c[0] - head_r, head_c[1] - head_r, head_c[0] + head_r, head_c[1] + head_r], fill=CREAM)
    top = c - side * 0.04 * k + (0 if detailed else side * 0.02)
    bottom = c + side * 0.25 * k + (0 if detailed else side * 0.02)
    d.polygon(
        [(c - side * 0.06 * k, top), (c + side * 0.06 * k, top), (c + side * 0.12 * k, bottom), (c - side * 0.12 * k, bottom)],
        fill=CREAM,
    )
    return im


_cache: dict[bool, Image.Image] = {}


def seal(size: int) -> Image.Image:
    detailed = size >= 48
    if detailed not in _cache:
        _cache[detailed] = seal_big(detailed)
    return _cache[detailed].resize((size, size), Image.LANCZOS)


def preview(out: Path) -> None:
    sizes = [16, 24, 32, 48, 64, 128, 256]
    pad = 24
    row_h = 256 + 2 * pad
    width = pad + sum(s + pad for s in sizes)
    sheet = Image.new("RGBA", (width, row_h * 2 + 2 * (32 * 4 + pad) // 1), (0, 0, 0, 0))
    sheet = Image.new("RGBA", (width, row_h * 2 + 160 + pad), (255, 255, 255, 255))
    d = ImageDraw.Draw(sheet)
    d.rectangle([0, row_h, width, row_h * 2], fill=(32, 32, 36, 255))
    for row, y0 in enumerate((0, row_h)):
        x = pad
        for s in sizes:
            sheet.alpha_composite(seal(s), (x, y0 + (row_h - s) // 2))
            x += s + pad
    # 16 and 32 px magnified four and eight times, as pixels, to see what they really look like.
    y = row_h * 2 + pad
    x = pad
    for s, scale in ((16, 8), (32, 4), (48, 2)):
        zoom = seal(s).resize((s * scale, s * scale), Image.NEAREST)
        sheet.alpha_composite(zoom, (x, y))
        x += s * scale + pad
    sheet.convert("RGB").save(out)


def ico(sizes: list[int]) -> bytes:
    """An .ico holding a PNG for each size (Windows Vista and later read these)."""
    pngs = []
    for s in sizes:
        buf = BytesIO()
        seal(s).save(buf, "PNG")
        pngs.append(buf.getvalue())
    out = struct.pack("<HHH", 0, 1, len(sizes))
    offset = 6 + 16 * len(sizes)
    for s, png in zip(sizes, pngs):
        out += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(png), offset)
        offset += len(png)
    return out + b"".join(pngs)


def write() -> None:
    root = Path(__file__).resolve().parent.parent
    (root / "assets" / "mimi.ico").write_bytes(ico([16, 24, 32, 48, 64, 128, 256]))
    seal(256).save(root / "assets" / "mimi.png")
    seal(32).save(root / "assets" / "mimi-32.png")
    icons = root / "extension" / "icons"
    icons.mkdir(exist_ok=True)
    for s in (16, 32, 48, 128):
        seal(s).save(icons / f"icon-{s}.png")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "preview":
        preview(Path(sys.argv[2]))
    elif len(sys.argv) == 2 and sys.argv[1] == "write":
        write()
    else:
        sys.exit(__doc__)
