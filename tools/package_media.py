"""Verify an explicit HTTPS or local package bundle and prepare a read-only guest USB image."""

import argparse
import os
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

from system_update import fetch, sync, verify_bundle

MAX_PACK = 480 * 1024


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", help="trusted Ed25519 root, 64 hex digits")
    parser.add_argument("source", help="signed local package set or explicit HTTPS URL")
    parser.add_argument("output", type=Path, help="new regular USB image")
    parser.add_argument("--sequence", type=int, default=0, help="already installed set")
    parser.add_argument(
        "--epoch", type=int, default=0, help="minimum accepted key epoch"
    )
    a = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=a.output.parent) as tmp:
        bundle = Path(tmp) / "bundle"
        if a.source.startswith("https://"):
            fetch(a.source, bundle, MAX_PACK)
        else:
            source = Path(a.source)
            if not source.is_file() or source.stat().st_size > MAX_PACK:
                parser.error("bounded regular package file or HTTPS URL required")
            shutil.copyfile(source, bundle)
        seq, _, _, notes = verify_bundle(
            a.root, "packages", a.sequence, a.epoch, bundle
        )
        image = Path(tmp) / "media.img"
        with image.open("xb") as f:
            f.write(b"VUPKUSB1" + struct.pack("<I", bundle.stat().st_size))
            f.seek(512)
            with bundle.open("rb") as src:
                shutil.copyfileobj(src, f)
            f.truncate(512 * 1024)
        sync(image)
        os.link(
            image, a.output
        )  # Atomic, exclusive publication after successful verification.
        sync(a.output.parent)
        print(f"Package set {seq}: {notes}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as e:
        raise SystemExit(str(e))
