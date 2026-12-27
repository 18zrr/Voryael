"""Offline repair of a stopped installed VM. Only publish a new, checked copy."""
import argparse
import fcntl
import os
from pathlib import Path
import shutil
import stat
import struct
import subprocess
import tempfile

import system_update as installed


def repair_volume(disk, offset, length, uuid, tree):
    """Constrain e2fsck to a private, partition-sized file, even for corrupt input."""
    sb = bytearray(installed.copy_profile(disk, offset, length, tree))
    # Accept a pending journal and an unclean state for preflight only.
    if sb[58:60] not in (b"\x00\x00", b"\x01\x00"):
        raise ValueError("filesystem error flags require manual review")
    sb[58] = 1
    sb[96] &= ~4
    if uuid == bytes(16) or sb[104:120] != uuid or not installed.valid_header(sb, length):
        raise ValueError("unexpected ext4 identity or geometry")
    result = subprocess.run(["e2fsck", "-pf", tree])
    if result.returncode not in (0, 1) or tree.stat().st_size != length:
        raise ValueError("automatic repair refused; retain the source for manual recovery")
    installed.check_ext4(tree)
    with tree.open("rb") as src:
        disk.seek(offset)
        shutil.copyfileobj(src, disk, 1 << 20)
    disk.flush()


def repair(source, output):
    if os.path.lexists(output):
        raise FileExistsError(output)
    if not stat.S_ISREG(source.lstat().st_mode):
        raise ValueError("expected a stopped regular image")
    with os.fdopen(os.open(source, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as src:
        info = os.fstat(src.fileno())
        if not stat.S_ISREG(info.st_mode):
            raise ValueError("expected a regular image")
        shift = installed.extra_bytes(info.st_size)
        fcntl.fcntl(src, fcntl.F_OFD_SETLK, struct.pack("@hhqqi", fcntl.F_RDLCK, 0, 0, 0, 0))
        with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
            work = Path(tmp)
            copy = work / "candidate.img"
            with copy.open("xb") as dst:
                os.fchmod(dst.fileno(), 0o600)
                shutil.copyfileobj(src, dst, 1 << 20)
            original = installed.digest(copy)
            if installed.digest(source) != original:
                raise ValueError("source changed during copy")
            subprocess.run(["sfdisk", "--verify", copy], check=True)
            with copy.open("r+b") as disk:
                disk.seek(2048 * 512)
                locator = disk.read(512)
                if locator[:8] != b"VROOTEXT" or any(locator[56:]):
                    raise ValueError("enrolled ext4 system required")
                repair_volume(disk, installed.EXT4_ROOT + shift, installed.ROOT_SIZE,
                              locator[8:24], work / "root.ext4")
                account = installed.read_root(disk, locator, work / "verified.ext4")
                for slot, (start, size) in enumerate(installed.bound_ranges(info.st_size, account)):
                    if slot == 0 or account[104]:
                        repair_volume(disk, start, size, account[208+16*slot:224+16*slot],
                                      work / "private.ext4")
                os.fsync(disk.fileno())
            installed.layout(copy)
            if not os.path.samestat(info, source.lstat()) or original != installed.digest(source):
                raise ValueError("source changed during repair")
            os.link(copy, output)
            installed.sync(output.parent)
    print("Original SHA256:", original, source)
    print("Repaired SHA256:", installed.digest(output), output)
    print("Keep the original. Check login and application data before using this copy.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    repair(args.source, args.output)
