"""Build the compact coverage masks used by Voryael's proportional UI and icons."""
from io import BytesIO
from pathlib import Path
import subprocess

from PIL import Image, ImageDraw, ImageFilter, ImageFont

OUT = Path(__file__).resolve().parents[1] / "kernel/src"


def typeface(filename="ui_font.alpha", face_name="DejaVuSans.ttf", size=16):
    face = ImageFont.truetype(face_name, size)
    data = bytearray()
    for code in range(32, 127):
        ch = chr(code)
        glyph = Image.new("L", (18, 20))
        ImageDraw.Draw(glyph).text((1, 0), ch, font=face, fill=255)
        data.append(round(face.getlength(ch)))
        data.extend(glyph.tobytes())
    (OUT / filename).write_bytes(data)


def extra_faces():
    # Keep terminal cells stable: style changes never reflow scrollback.
    for suffix, name, size in (("compact", "DejaVuSansMono.ttf", 14),
                               ("bold", "DejaVuSansMono-Bold.ttf", 16)):
        face = ImageFont.truetype(name, size)
        glyphs = bytearray()
        for code in range(32, 127):
            image = Image.new("L", (10, 20))
            ImageDraw.Draw(image).text((0, (16-size)//2), chr(code), font=face, fill=255)
            glyphs.extend(image.tobytes())
        (OUT / f"mono_{suffix}.alpha").write_bytes(glyphs)
    face = ImageFont.truetype("DejaVuSans.ttf", 32)
    glyphs = bytearray()
    for char in "0123456789: APMamp":
        image = Image.new("L", (28, 40))
        ImageDraw.Draw(image).text((0, 0), char, font=face, fill=255)
        glyphs.append(round(face.getlength(char)))
        glyphs.extend(image.tobytes())
    (OUT / "ui_clock.alpha").write_bytes(glyphs)


def pointer():
    """Render Bibata Modern Classic; see LICENSES/Bibata.md."""
    svg = (OUT / "bibata-modern.svg").read_bytes()
    svg = svg.replace(b"#00FF00", b"#000000").replace(b"#0000FF", b"#FFFFFF")
    png = subprocess.check_output(["rsvg-convert", "-w", "352"], input=svg)
    arrow = Image.open(BytesIO(png)).convert("RGBA")
    shadow = Image.new("RGBA", arrow.size)
    alpha = arrow.getchannel("A").filter(ImageFilter.GaussianBlur(12))
    shadow.putalpha(alpha.point(lambda a: a * .35))
    shadow.alpha_composite(arrow)
    data = bytearray()
    for size in (22, 44):
        data.extend(shadow.resize((size, size), Image.Resampling.BOX).tobytes())
    (OUT / "pointer.rgba").write_bytes(data)


def icons():
    # 32-unit viewbox, supersampled for legibility even in a title bar.
    data = bytearray()
    detailed = bytearray()
    for name in ("terminal", "monitor", "settings", "about", "installer", "browser", "files", "code", "photos"):
        image = Image.new("L", (128, 128))
        d = ImageDraw.Draw(image)

        def line(*points):
            d.line([(x*4, y*4) for x, y in points], fill=255, width=8, joint="curve")

        def oval(x, y, r, ry=None):
            ry = ry if ry is not None else r
            d.ellipse(((x-r)*4, (y-ry)*4, (x+r)*4, (y+ry)*4), outline=255, width=8)

        if name == "terminal":
            line((7, 10), (13, 16), (7, 22))
            line((16, 22), (25, 22))
        elif name == "monitor":
            d.rounded_rectangle((20, 26, 108, 89), radius=8, outline=255, width=8)
            line((12, 26), (20, 26))
            line((8, 16), (12, 16), (15, 11), (18, 18), (21, 14), (24, 14))
        elif name == "settings":
            for x, y in [(8, 13), (16, 21), (24, 11)]:
                line((x, 6), (x, y-3)); line((x, y+3), (x, 26))
                oval(x, y, 3)
        elif name == "about":
            oval(16, 16, 11)
            line((16, 15), (16, 22))
            d.ellipse((59, 38, 69, 48), fill=255)
        elif name == "installer":
            line((16, 5), (16, 19)); line((10, 14), (16, 20), (22, 14))
            line((6, 21), (6, 26), (26, 26), (26, 21))
        elif name == "files":
            line((4, 24), (4, 8), (13, 8), (16, 11), (28, 11), (28, 24), (4, 24))
            line((5, 14), (27, 14))
        elif name == "code":
            line((11, 10), (5, 16), (11, 22))
            line((21, 10), (27, 16), (21, 22))
            line((18, 6), (14, 26))
        elif name == "photos":
            d.rounded_rectangle((18, 24, 110, 104), radius=13, outline=255, width=8)
            oval(21, 12, 2)
            line((5, 22), (12, 14), (19, 21), (23, 17), (27, 21))
        else:
            oval(16, 16, 11); oval(16, 16, 5, 11)
            line((5, 16), (27, 16))
        detailed.extend(image.resize((96, 96), Image.Resampling.LANCZOS).tobytes())
        data.extend(image.resize((32, 32), Image.Resampling.LANCZOS).tobytes())
    (OUT / "dock_icons.alpha").write_bytes(detailed)
    (OUT / "app_icons.alpha").write_bytes(data)


if __name__ == "__main__":
    typeface()
    typeface("ui_compact.alpha", size=14)
    typeface("ui_bold.alpha", "DejaVuSans-Bold.ttf", 15)
    extra_faces()
    icons()
    pointer()
