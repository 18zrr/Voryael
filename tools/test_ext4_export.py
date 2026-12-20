"""Export disposable v5 test_installer accounts, including sparse and interrupted copies."""
import argparse
import hashlib
import resource
import shutil
import struct
import subprocess
from pathlib import Path


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").digest()


def test(source, work):
    if source.is_symlink() or not source.is_file() or source.stat().st_size != 192 << 20:
        raise ValueError("use the test_installer v5 two-account fixture")
    work.mkdir(parents=True)
    original = digest(source)
    subprocess.run(["cargo", "build", "--locked", "-p", "voryael-fs", "--example", "export_profile"], check=True)
    binary = Path("target/debug/examples/export_profile")

    def run(src, slot, name, failure=None, interrupt=False):
        output = work / name
        before = digest(src)
        # Stop during construction, before the final link can be published.
        def limit():
            resource.setrlimit(resource.RLIMIT_FSIZE, (1 << 20, 1 << 20))
        p = subprocess.run([binary, src, str(slot), output], text=True, capture_output=True,
                           preexec_fn=limit if interrupt else None)
        print(p.stdout, p.stderr, flush=True)
        assert digest(src) == before
        if failure is not None:
            assert p.returncode and failure in p.stderr
            return
        assert p.returncode == 0 and f"Verified GPT {slot}" in p.stdout
        assert output.stat().st_mode & 0o777 == 0o600
        subprocess.run(["e2fsck", "-fn", output], check=True)
        return output

    alice = run(source, 3, "alice.ext4")
    blair = run(source, 4, "blair.ext4")
    assert subprocess.check_output(["debugfs", "-R", "cat /profile/private", alice]) == b"protected"
    assert b"SQLite format 3" in subprocess.check_output(
        ["debugfs", "-R", "cat /profile/BrowserData/browser.sqlite", blair])
    existing = digest(alice)
    run(source, 3, alice.name, "destination already exists")
    assert digest(alice) == existing
    run(source, 3, "interrupted.ext4", "", interrupt=True)
    assert not (work / "interrupted.ext4").exists() and list(work.glob(".profile-*.partial"))
    copy = work / "fixture.img"
    shutil.copyfile(source, copy)
    with copy.open("r+b") as f:
        # The fixture's first file is inode 2 (one allocated v5 sector).
        inode = 4097 * 512 + 2 * 128
        f.seek(inode + 8)
        assert struct.unpack("<Q", f.read(8)) == (9,)
        def change(offset, data):
            f.seek(offset)
            f.write(data)
            f.flush()
        change(inode + 8, struct.pack("<Q", 1 << 20))
        sparse = run(copy, 3, "sparse.ext4")
        data = subprocess.check_output(["debugfs", "-R", "cat /profile/private", sparse])
        assert data == b"protected".ljust(1 << 20, b"\0")
        change(inode + 8, struct.pack("<Q", 21 << 20))
        run(copy, 3, "bad.ext4", "export budget")
        change(4096 * 512, bytes(4))
        run(copy, 3, "bad.ext4", "InvalidMagicNumber")
        change(512, bytes(8))
        run(copy, 4, "bad.ext4", "InvalidMagicNumber")
    assert not (work / "bad.ext4").exists() and digest(source) == original
    print("PASS: verified both accounts, collision, interruption, sparse data, capacity, corrupt v5 and GPT")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("work", type=Path)
    args = parser.parse_args()
    test(args.source, args.work)
