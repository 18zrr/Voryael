"""Export the host-side freestanding SDK; no guest compiler or private build tree required."""

import argparse
import gzip
import os
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NAME = "voryael-sdk-abi-v1-x86_64"
FILES = {
    "include/voryael.h": "userland/include/voryael.h",
    "include/zenith.h": "userland/include/zenith.h",
    "crt/start.c": "userland/apps/start.c",
    "examples/foreground.c": "userland/examples/foreground.c",
    "examples/endpoint.c": "userland/examples/endpoint.c",
    "rust/Cargo.toml": "userland/apps/sdk/Cargo.toml",
    "rust/src/lib.rs": "userland/apps/sdk/src/lib.rs",
    "ABI.md": "docs/native-app-abi.md",
    "README.md": "userland/apps/sdk/README.md",
    "LICENSE": "LICENSE",
}


def export(directory):
    directory.mkdir(exist_ok=True, parents=True)
    dest = directory / (NAME + ".tar.gz")
    with tempfile.TemporaryDirectory(dir=directory) as stage:
        archive = Path(stage) / dest.name
        with (
            archive.open("wb") as tmp,
            gzip.GzipFile(fileobj=tmp, mode="wb", filename="", mtime=0) as compressed,
            tarfile.open(
                fileobj=compressed, mode="w", format=tarfile.USTAR_FORMAT
            ) as tar,
        ):
            for name, src in FILES.items():
                path = ROOT / src
                info = tarfile.TarInfo(f"{NAME}/{name}")
                info.size = path.stat().st_size
                with path.open("rb") as f:
                    tar.addfile(info, f)
        os.replace(archive, dest)
    return dest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "target/apps-stage")
    print(export(parser.parse_args().out))
