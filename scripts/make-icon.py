#!/usr/bin/env python3
"""Writes host/assets/winapril.ico from winapril.svg.

Run: uv run --with resvg-py --with pillow scripts/make-icon.py
"""
import io
import re
import struct
from pathlib import Path

import resvg_py
from PIL import Image

assets = Path(__file__).resolve().parent.parent / "host" / "assets"
svg = (assets / "winapril.svg").read_text(encoding="utf-8")


def entry(size):
    # The mark spans x 2..98, y 14..88: small sizes use the whole width, large ones keep some air.
    side = 96 if size <= 32 else 104
    box = f'viewBox="{50 - side / 2} {51 - side / 2} {side} {side}" width="{size}" height="{size}"'
    source = re.sub(r'viewBox="[^"]*" width="\d+" height="\d+"', box, svg)
    png = bytes(resvg_py.svg_to_bytes(svg_string=source))
    if size == 256:
        return png
    # Below 256 px a bitmap entry: every icon loader reads it.
    ico = io.BytesIO()
    Image.open(io.BytesIO(png)).convert("RGBA").save(ico, "ICO", sizes=[(size, size)], bitmap_format="bmp")
    return ico.getvalue()[22:]


sizes = (16, 20, 24, 32, 40, 48, 64, 128, 256)
images = [entry(size) for size in sizes]
offset = 6 + 16 * len(sizes)
directory = struct.pack("<HHH", 0, 1, len(sizes))
for size, image in zip(sizes, images):
    directory += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(image), offset)
    offset += len(image)
(assets / "winapril.ico").write_bytes(directory + b"".join(images))
