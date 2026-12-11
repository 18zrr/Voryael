#!/usr/bin/env python3
"""Create a new, genuine NTFS fixture with ntfsprogs; never format an existing path."""
from pathlib import Path
import subprocess
import sys
import tempfile


def create(image):
    with image.open("xb") as file:
        file.truncate(4 << 20)
    subprocess.run(["mkntfs", "-FQ", str(image)], check=True)
    with tempfile.NamedTemporaryFile() as source:
        source.write(b"hello ntfs")
        source.flush()
        subprocess.run(["ntfscp", str(image), source.name, "/HELLO.TXT"], check=True)


if __name__ == "__main__":
    create(Path(sys.argv[1]))
