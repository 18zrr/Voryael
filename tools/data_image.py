"""Provision a new, explicit fixture path; the formatting example refuses existing files."""
from pathlib import Path
import subprocess


def create_data_image(path, mib=64):
    subprocess.run(["cargo", "run", "--quiet", "--locked", "-p", "voryael-fs",
                    "--example", "data_image", "--", Path(path).resolve(), str(mib)],
                   cwd=Path(__file__).resolve().parents[1], check=True)
