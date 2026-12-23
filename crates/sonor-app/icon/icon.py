"""Packs Sonor's icon, a folded S, from sonor.svg and sonor-small.svg.

Usage: python icon.py   (needs Pillow and Microsoft Edge, which draws the SVG files)
Writes sonor.ico, sonor.png (512 px) and tray.rgba (32 x 32, raw RGBA) beside this file.
"""

import io
import struct
import subprocess
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
EDGE = "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"
LARGE = 1024
# Sizes up to this one use the drawing with a larger, thinner S.
SMALL = 24


def render(name):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        page, shot = Path(folder, "icon.html"), Path(folder, "icon.png")
        svg = (HERE / name).read_text(encoding="utf-8")
        page.write_text(f"<style>body{{margin:0}}svg{{display:block;width:{LARGE}px}}</style>{svg}", encoding="utf-8")
        subprocess.run([
            EDGE, "--headless=new", "--disable-gpu", "--hide-scrollbars", f"--user-data-dir={folder}/edge",
            "--default-background-color=00000000", f"--window-size={LARGE},{LARGE}", f"--screenshot={shot}", page.as_uri(),
        ], check=True, capture_output=True)
        return Image.open(shot).convert("RGBA").copy()


def bitmap(image):
    """One icon image as an uncompressed bitmap, which Windows loads without a decoder."""
    w, h = image.size
    rows = image.transpose(Image.Transpose.FLIP_TOP_BOTTOM)
    r, g, b, a = rows.split()
    pixels = Image.merge("RGBA", (b, g, r, a)).tobytes()
    stride = (w + 31) // 32 * 4
    clear = bytearray(stride * h)
    for y in range(h):
        for x in range(w):
            if a.getpixel((x, y)) == 0:
                clear[y * stride + x // 8] |= 0x80 >> (x % 8)
    return struct.pack("<IiiHHIIiiII", 40, w, h * 2, 1, 32, 0, 0, 0, 0, 0, 0) + pixels + bytes(clear)


def main():
    large, small = render("sonor.svg"), render("sonor-small.svg")

    def draw(size):
        return (small if size <= SMALL else large).resize((size, size), Image.LANCZOS)

    images = []
    for size in (16, 20, 24, 32, 40, 48, 64, 128, 256):
        image = draw(size)
        if size == 256:
            data = io.BytesIO()
            image.save(data, "PNG", optimize=True)
            images.append((size, data.getvalue()))
        else:
            images.append((size, bitmap(image)))
    offset, table, body = 6 + 16 * len(images), b"", b""
    for size, data in images:
        table += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset + len(body))
        body += data
    with open(HERE / "sonor.ico", "wb") as f:
        f.write(struct.pack("<HHH", 0, 1, len(images)) + table + body)
    with open(HERE / "tray.rgba", "wb") as f:
        f.write(draw(32).tobytes())
    draw(512).save(HERE / "sonor.png", optimize=True)


if __name__ == "__main__":
    main()
