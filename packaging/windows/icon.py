#!/usr/bin/env python3
"""Makes assets/app-icon/icon.ico from icon-512.png and icon-small.png. Run it after packaging/macos/icon.sh.

It needs Pillow (python3 -m pip install pillow). Small sizes are plain bitmaps, which everything that
shows icons can read; the largest is a PNG inside of the file, as Windows has it since Vista.
"""

import io
import pathlib
import struct

from PIL import Image

FOLDER = pathlib.Path(__file__).resolve().parents[2] / "assets" / "app-icon"
SIZES = [16, 24, 32, 48, 64, 128, 256]


def bitmap(picture):
    """The picture without a file header: 32 bits a pixel from the bottom up, then an empty mask."""
    width, height = picture.size
    # The height counts the picture and its mask. The mask has one bit a pixel, in rows of whole 32 bits.
    header = struct.pack("<IiiHHIIiiII", 40, width, height * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    pixels = picture.transpose(Image.Transpose.FLIP_TOP_BOTTOM).tobytes("raw", "BGRA")
    return header + pixels + bytes((width + 31) // 32 * 4 * height)


def png(picture):
    out = io.BytesIO()
    picture.save(out, "PNG", optimize=True)
    return out.getvalue()


def main():
    source = Image.open(FOLDER / "icon-512.png").convert("RGBA")
    # At 16 pixels the N alone, which packaging/macos/icon.sh makes: the braces break up there.
    small = Image.open(FOLDER / "icon-small.png").convert("RGBA")
    pictures = [(small if size <= 16 else source).resize((size, size), Image.Resampling.LANCZOS) for size in SIZES]
    parts = [png(p) if p.width == 256 else bitmap(p) for p in pictures]
    out = struct.pack("<HHH", 0, 1, len(SIZES))
    place = len(out) + 16 * len(SIZES)
    for size, part in zip(SIZES, parts):
        # A size of 256 is written as 0.
        out += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(part), place)
        place += len(part)
    (FOLDER / "icon.ico").write_bytes(out + b"".join(parts))


main()
