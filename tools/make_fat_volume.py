#!/usr/bin/env python3
"""Provision a NEW FAT32 file and a private redo area beyond its BPB sectors."""
import argparse
from pathlib import Path
import subprocess


def create(path, mib=40):
    if not 33 <= mib <= 128:
        raise ValueError("supported size: 33 to 128 MiB")
    with path.open("x+b") as output:
        output.truncate(mib << 20)
        subprocess.run(["mkfs.fat", "-F", "32", "-s", "1", str(path)], check=True)
        output.seek(0)
        boot = output.read(512)
        end = int.from_bytes(boot[32:36], "little") * 512
        if end != mib << 20:
            raise ValueError("formatter rounded the requested size")
        output.seek(end + 32 * 512)
        output.write((b"VFATWAL1" + boot[67:71] + boot[32:36]).ljust(512, b"\0"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("new_image", type=Path)
    parser.add_argument("--mib", type=int, default=40)
    args = parser.parse_args()
    create(args.new_image, args.mib)
