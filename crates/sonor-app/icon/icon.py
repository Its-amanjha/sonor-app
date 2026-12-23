"""Draws Sonor's icon: a voice that becomes text at the cursor.

Usage: python icon.py <output folder>   (needs Pillow)
Writes sonor.ico, sonor.png (512 px) and tray.rgba (32 x 32, raw RGBA).
"""

import io
import struct
import sys

from PIL import Image, ImageDraw

TOP, BOTTOM = (255, 116, 98), (232, 48, 44)
WHITE, INK = (255, 255, 255), (24, 14, 16)

# Every size is drawn on its own grid, so edges land on whole pixels.
# margin, corner, bars (left, width, half height), caret (left, stem, half height, foot, foot height)
SMALL = {
    16: (0, 4, [(2, 2, 2), (5, 2, 4)], (9, 4, 2, 5, 1)),
    20: (0, 5, [(3, 2, 2), (6, 2, 5)], (11, 6, 2, 6, 1)),
    24: (1, 5, [(4, 2, 2), (7, 2, 5), (10, 2, 3)], (14, 6, 2, 7, 1)),
    32: (1, 7, [(5, 3, 3), (10, 3, 7), (15, 3, 4)], (20, 7, 3, 9, 2)),
}


def gradient(size):
    strip = Image.new("RGB", (1, size))
    for y in range(size):
        t = y / (size - 1)
        strip.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(TOP, BOTTOM)))
    return strip.resize((size, size))


def draw(size):
    if size in SMALL:
        margin, corner, bars, (left, width, stem, half, foot) = SMALL[size]
    else:
        u = size / 256
        margin, corner = 8 * u, 56 * u
        bars = [(40 * u, 22 * u, 24 * u), (76 * u, 22 * u, 56 * u), (112 * u, 22 * u, 34 * u)]
        left, width, stem, half, foot = 154 * u, 60 * u, 20 * u, 70 * u, 18 * u
    k = 8  # drawn 8 times larger, then reduced
    big, mid = size * k, size / 2

    def mask(boxes):
        m = Image.new("L", (big, big), 0)
        pen = ImageDraw.Draw(m)
        for x0, y0, x1, y1, r in boxes:
            pen.rounded_rectangle([x0 * k, y0 * k, x1 * k - 1, y1 * k - 1], radius=r * k, fill=255)
        return m.resize((size, size), Image.BOX)

    image = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    image.paste(gradient(size), (0, 0), mask([(margin, margin, size - margin, size - margin, corner)]))
    round_bar = 0.5 if size > 24 else 0.25
    image.paste(WHITE, (0, 0, size, size), mask([(x, mid - h, x + w, mid + h, w * round_bar) for x, w, h in bars]))
    centre = left + width / 2
    round_foot = foot / 2 if size > 32 else 0
    image.paste(INK, (0, 0, size, size), mask([
        (centre - stem / 2, mid - half, centre + stem / 2, mid + half, 0),
        (left, mid - half, left + width, mid - half + foot, round_foot),
        (left, mid + half - foot, left + width, mid + half, round_foot),
    ]))
    return image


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


def main(folder):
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
    with open(f"{folder}/sonor.ico", "wb") as f:
        f.write(struct.pack("<HHH", 0, 1, len(images)) + table + body)
    with open(f"{folder}/tray.rgba", "wb") as f:
        f.write(draw(32).tobytes())
    draw(512).save(f"{folder}/sonor.png", optimize=True)


if __name__ == "__main__":
    main(sys.argv[1])
