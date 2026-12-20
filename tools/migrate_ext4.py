"""Offline copy-only conversion of stopped, unmodified Pulsar v5 installations.

Use the matching trusted ext4 qualification disk template, never a live disk.
The source and template are locked read-only. Publication requires all three
new trees to pass independent offline checks. No retirement operation exists.
"""
import argparse
from contextlib import contextmanager
import fcntl
import hashlib
import os
from pathlib import Path
import re
import stat
import struct
import subprocess
import tempfile
import uuid

import system_update as update


@contextmanager
def locked_source(path):
    if not stat.S_ISREG(path.lstat().st_mode):
        raise ValueError("use only stopped regular image files")
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as f:
        info = os.fstat(f.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_size != update.SIZE:
            raise ValueError("expected a 192 MiB installed image")
        fcntl.fcntl(f, fcntl.F_OFD_SETLK, struct.pack("@hhqqi", fcntl.F_RDLCK, 0, 0, 0, 0))
        fingerprint = update.digest(path)
        yield f
        if not os.path.samestat(info, path.lstat()) or update.digest(path) != fingerprint:
            raise ValueError("input changed during migration")
        print(path, "unchanged SHA256", fingerprint)


def migrate(source, template, output):
    if os.path.lexists(output):
        raise FileExistsError("destination already exists")
    binary = Path("target/debug/examples/export_profile")
    subprocess.run(["cargo", "build", "--locked", "-p", "voryael-fs", "--example", "export_profile"],
                   check=True)
    with tempfile.TemporaryDirectory(prefix=".migration-", dir=output.parent) as tmp:
        work = Path(tmp)
        candidate = work / "candidate.img"
        with locked_source(source) as old, locked_source(template) as new:
            if update.layout(source) is not None:
                raise ValueError("expected v5 source")
            old.seek(2048 * 512)
            record = bytearray(old.read(512))
            new.seek(2048 * 512)
            # A different kernel must not silently reset an enrolled trust root,
            # rollback floor, pending trial or non-empty legacy package store.
            empty = update.EMPTY + bytes(2046 * 512)
            if old.read(len(empty)) != empty or new.read(512 + len(empty)) != bytes(512) + empty:
                raise ValueError("nonempty update/package state: use standalone profile export")
            if any(record[202:]) or record[200] > 1 or record[201] > 1:
                raise ValueError("unsupported account record")
            record[:8] = b"VACCEXT4"
            names = set()
            partitions = {}
            for slot in (0, 1):
                base = slot * 96
                size = record[base + 8]
                if slot and not size:
                    if any(record[104:200]):
                        raise ValueError("ambiguous unused account")
                    # The stock v5 installer keeps an unused formatted fixture
                    # here. Do not silently discard unknown files in that slot.
                    subprocess.run([binary, "--check-unused-slot", source], check=True)
                    continue
                name = bytes(record[base + 16:base + 16 + size])
                if (not re.fullmatch(b"[a-z0-9]{1,24}", name) or name in names or name == b"root"
                        or not any(record[base+40:base+56]) or not any(record[base+56:base+88])):
                    raise ValueError("invalid or duplicate v5 account")
                names.add(name)
                image = work / f"profile-{slot}.ext4"
                subprocess.run([binary, "--installed-slot", source, str(slot + 3), image], check=True)
                with image.open("rb") as f:
                    f.seek(1128)
                    record[208+slot*16:224+slot*16] = f.read(16)
                partitions[(4096+slot*32768)*512] = image
            record[240:256] = uuid.uuid4().bytes
            account = work / "accounts"
            account.write_bytes(record)
            root = work / "root.ext4"
            subprocess.run([binary, "--system-root", account, root], check=True)
            partitions[update.EXT4_ROOT] = root
            locator = b"VROOTEXT" + record[240:256] + hashlib.sha256(record).digest()
            new.seek(0)
            with candidate.open("xb") as dst:
                os.fchmod(dst.fileno(), 0o600)
                for block in iter(lambda: new.read(1 << 20), b""):
                    dst.write(block)
                for start, path in partitions.items():
                    new.seek(start)
                    if any(new.read(update.ROOT_SIZE)) or path.stat().st_size != update.ROOT_SIZE:
                        raise ValueError("invalid template or partition length")
                    dst.seek(start)
                    dst.write(path.read_bytes())
                dst.seek(2048 * 512)
                dst.write(locator)
                dst.flush()
                os.fsync(dst.fileno())
            subprocess.run(["sfdisk", "--verify", candidate], check=True)
            if update.layout(candidate) is None:
                raise ValueError("missing ext4 system root")
            with candidate.open("rb") as disk:
                for start, path in partitions.items():
                    disk.seek(start)
                    if disk.read(update.ROOT_SIZE) != path.read_bytes():
                        raise ValueError("partition readback mismatch")
        os.link(candidate, output)
        update.sync(output.parent)
    print("Verified new disk", output, "SHA256", update.digest(output))
    print("Keep the original. Test authentication, applications and data on a private copy.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("source", "template", "output"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    migrate(args.source, args.template, args.output)
