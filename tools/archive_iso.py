"""Install a staged ISO and its aliases, preserving earlier development builds."""
from contextlib import ExitStack
import fcntl
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from release_metadata import ROOT, metadata


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def archive(source, destination):
    version, codename = metadata()
    base = f"voryael-v{version}-{codename.lower()}-x86_64"
    kind = "installer" if source.name.endswith("-installer.iso") else "live"
    if source.name != f"{base}-{kind}.iso":
        raise ValueError(f"Incorrect ISO name: {source}")
    destination.mkdir(parents=True, exist_ok=True)
    if ROOT.samefile(destination):
        raise ValueError("A separate ISO archive directory is required")
    names = [source.name]
    if kind == "installer":
        names.append(f"{base}.iso")
    names.append("voryael.iso")
    paths = [folder / name for name in names for folder in (ROOT, destination)]
    sha = digest(source)
    with ExitStack() as stack:
        lock = stack.enter_context((ROOT / "target/iso.lock").open("a"))
        fcntl.flock(lock, fcntl.LOCK_EX)
        published = subprocess.check_output(
            ["git", "tag", "--list", f"v{version}"], cwd=ROOT, text=True
        ).strip()
        pending = []
        for path in paths:
            if path.exists():
                previous = digest(path)
                if previous == sha:
                    continue
                if published and path.name != "voryael.iso":
                    raise FileExistsError(f"Protected release: {path}")
                backup = path.with_name(f"{path.stem}-{previous[:16]}.iso")
                if not backup.exists():
                    with path.open("rb") as src, backup.open("xb") as dst:
                        shutil.copyfileobj(src, dst)
                if digest(backup) != previous:
                    raise OSError(f"Could not preserve {path}")
            stage = Path(stack.enter_context(tempfile.TemporaryDirectory(dir=path.parent)))
            copy = stage / path.name
            shutil.copyfile(source, copy)
            if digest(copy) != sha:
                raise OSError(f"Copy verification failed: {path}")
            pending.append((copy, path))
        for copy, path in pending:
            os.replace(copy, path)
        for path in paths:
            if digest(path) != sha:
                raise OSError(f"Installed checksum mismatch: {path}")
            print(f"{sha}  {path}")
        print(f"Verified Voryael v{version} — {codename}, {kind}, {source.stat().st_size} bytes")


if __name__ == "__main__":
    archive(Path(sys.argv[1]), Path(sys.argv[2]).resolve())
