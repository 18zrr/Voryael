"""Regenerate the installed app Latin/Greek/Cyrillic font (LICENSES/DejaVu.txt)."""

from pathlib import Path

from generate_font import font_path
from PIL import Image, ImageDraw, ImageFont

font = ImageFont.truetype(font_path(), 10, layout_engine=ImageFont.Layout.BASIC)
out = bytearray()
for code in range(1280):
    im = Image.new("L", (6, 10))
    ImageDraw.Draw(im).text((0, -2), chr(code), font=font, fill=255)
    for y in range(10):
        out.append(sum((im.getpixel((x, y)) >= 70) << x for x in range(6)))
(Path(__file__).resolve().parents[1] / "userland/apps/desktop/glyphs.bin").write_bytes(
    out
)
