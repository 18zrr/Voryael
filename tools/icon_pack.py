"""Convert seven local PNG/SVG assets to the fixed-size desktop.vicons format."""
import argparse
from io import BytesIO
from pathlib import Path
import subprocess

from PIL import Image, ImageOps


NAMES = ("terminal", "monitor", "settings", "about", "installer", "browser", "files")
HEADER = b"VI\x01\x07"


def tile(folder, name):
    png = folder / (name + ".png")
    if png.exists():
        src = png
    else:
        # Render through stdin, without a base directory for external resources.
        src = BytesIO(subprocess.run(
            ["rsvg-convert", "--width=32", "--height=32", "--keep-aspect-ratio"],
            input=(folder / (name + ".svg")).read_bytes(), stdout=subprocess.PIPE,
            check=True, timeout=10).stdout)
    with Image.open(src, formats=["PNG"]) as image:
        if max(image.size) > 4096:
            raise ValueError(f"{name}: limit is 4096 pixels per side")
        return ImageOps.pad(image.convert("RGBA"), (32, 32), Image.Resampling.LANCZOS).tobytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("pack", type=Path)
    parser.add_argument("--extract", action="store_true", help="write tiles into a new directory")
    args = parser.parse_args()
    if args.extract:
        data = args.pack.read_bytes()
        if len(data) != 4 + 4096 * len(NAMES) or not data.startswith(HEADER):
            raise ValueError("Invalid VI1 pack")
        args.folder.mkdir()
        for i, name in enumerate(NAMES):
            start = 4 + 4096 * i
            image = Image.frombytes("RGBA", (32, 32), data[start:start + 4096])
            image.save(args.folder / (name + ".png"))
    else:
        data = HEADER + b"".join(tile(args.folder, name) for name in NAMES)
        with args.pack.open("xb") as file:
            file.write(data)


if __name__ == "__main__":
    main()
