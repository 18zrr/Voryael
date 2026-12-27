"""Provision a new, explicit fixture path; the formatting example refuses existing files."""
from pathlib import Path
import subprocess


def create_data_image(path, mib=64, *, usb=False):
    subprocess.run(["cargo", "run", "--quiet", "--locked", "-p", "voryael-storage",
                    "--example", "data_image", "--", Path(path).absolute(), str(mib),
                    *(["--usb"] if usb else [])],
                    cwd=Path(__file__).resolve().parents[1], check=True)
