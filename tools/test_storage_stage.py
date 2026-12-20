"""Verify guest mount/permission boundaries against independent filesystem tools."""
import argparse
import hashlib
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from make_fat_volume import create as make_fat
from make_ntfs_image import create as make_ntfs
from test_desktop_polish import boot
from test_hardware import await_log, image


def run(*args, **kwargs):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, **kwargs).stdout


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").digest()


def verify(work, kernel):
    fat = work / "fat.img"
    make_fat(fat)
    sample = work / "sample"
    sample.write_bytes(b"untouched\n")
    run("mcopy", "-i", fat, sample, "::KEEP.TXT")
    fat_sectors = fat.stat().st_size // 512
    gpt = work / "gpt.img"
    with gpt.open("xb") as file:
        file.truncate((fat_sectors + 4096) * 512)
    run("sfdisk", gpt, input=f"label: gpt\nstart=2048,size={fat_sectors},type=linux\n".encode())
    with gpt.open("r+b") as output, fat.open("rb") as source:
        output.seek(2048 * 512)
        shutil.copyfileobj(source, output)
    config = "disk=ata volume=fat32-rw part=1"
    iso = image(work, kernel, config)
    with boot(iso, work, gpt) as vm:
        await_log(work, "[fs] mounted /fat32 rw")
        vm.enter("ls /")
        await_log(work, "\nfat32/\n")
        for cmd in ["touch /fat32/new.txt", "put /fat32/new.txt persisted", "rename /fat32/new.txt final.txt",
                    "touch /fat32/trash", "rm /fat32/trash", "sync /fat32", "cat /fat32/final.txt"]:
            vm.enter(cmd)
        await_log(work, "\npersisted\n")
    with gpt.open("rb") as source, fat.open("r+b") as target:
        source.seek(2048 * 512)
        target.write(source.read(fat_sectors * 512))
    run("fsck.fat", "-n", fat)
    assert run("mtype", "-i", fat, "::FINAL.TXT") == b"persisted"
    assert run("mtype", "-i", fat, "::KEEP.TXT") == sample.read_bytes()
    assert b"TRASH" not in run("mdir", "-i", fat, "::")
    with boot(iso, work, gpt) as vm:
        vm.enter("cat /fat32/final.txt")
        await_log(work, "\npersisted\n")
    print("PASS: GPT FAT32 guest create/replace/rename/delete/sync, cold mount, fsck.fat and mtools")

    def refused(path, options):
        before = digest(path)
        iso = image(work, kernel, "disk=ata " + options)
        with boot(iso, work, path):
            await_log(work, "[fs] selected foreign volume refused")
        assert digest(path) == before

    def altered(source, name, offset, value):
        copy = work / name
        shutil.copyfile(source, copy)
        with copy.open("r+b") as output:
            output.seek(offset)
            output.write(value)
        return copy

    plain = work / "plain-fat.img"
    shutil.copyfile(fat, plain)
    with plain.open("r+b") as output:
        output.truncate((fat_sectors - 33) * 512)
    refused(plain, "volume=fat32-rw")
    with gpt.open("r+b") as f:
        f.seek(-512, 2)
        f.write(b"BROKEN")
    refused(gpt, "volume=fat32-rw part=1")
    # A full filesystem has no space for an extra sector. Empty directory
    # entries still fit in the already allocated root cluster.
    run("mcopy", "-i", fat, sample, "::EMPTY.TXT")
    bootsec = fat.read_bytes()[:512]
    reserved = int.from_bytes(bootsec[14:16], "little")
    with fat.open("rb") as f:
        f.seek(512 + 488)
        free = int.from_bytes(f.read(4), "little")
    fill = work / "fill"
    with fill.open("xb") as f:
        f.truncate(free * 512)
    run("mcopy", "-i", fat, fill, "::FILL.BIN")
    iso = image(work, kernel, "disk=ata volume=fat32-rw")
    with boot(iso, work, fat) as vm:
        vm.enter("put /fat32/empty.txt " + "x" * 20)
        # A same-size replacement can reuse its own cluster in the redo transaction.
        vm.enter("touch /fat32/full.txt")
        vm.enter("put /fat32/full.txt nofreecluster")
        await_log(work, "put: Disk full")
    run("fsck.fat", "-n", fat)
    assert run("mtype", "-i", fat, "::KEEP.TXT") == sample.read_bytes()
    assert run("mtype", "-i", fat, "::EMPTY.TXT") == b"x" * 20
    assert not run("mtype", "-i", fat, "::FULL.TXT")
    with fat.open("r+b") as f:
        f.seek(reserved * 512 + 8)
        f.write((2).to_bytes(4, "little"))
    refused(fat, "volume=fat32-rw")
    print("PASS: full FAT, mismatched FATs, corrupt backup GPT; existing data preserved")

    ntfs, ext = work / "ntfs.img", work / "ext4.img"
    make_ntfs(ntfs)
    run("bash", Path(__file__).with_name("make_ext4_image.sh"), ext)
    for kind, path, text in [("ntfs", ntfs, "hello ntfs"), ("ext4", ext, "hello from ext4")]:
        if kind == "ntfs":
            extra = work / "nonresident.txt"
            extra.write_bytes(b"run-list data\n" * 250)
            run("ntfscp", path, extra, "/LONG.TXT")
            run("ntfsfix", "-n", path)
            assert run("ntfscat", path, "/HELLO.TXT") == text.encode()
            assert run("ntfscat", path, "/LONG.TXT") == extra.read_bytes()
        else:
            run("e2fsck", "-fn", path)
            assert run("debugfs", "-R", "cat /HELLO.TXT", path).strip() == text.encode()
        before = digest(path)
        iso = image(work, kernel, f"disk=ata volume={kind}-ro")
        with boot(iso, work, path) as vm:
            await_log(work, f"[fs] mounted /{kind} ro")
            vm.enter(f"cat /{kind}/HELLO.TXT".lower() if kind == "ntfs" else f"ls /{kind}")
            if kind == "ext4":
                vm.keys(*"cat", "spc", "slash", *"ext4", "slash", *["shift-" + c for c in "hello"],
                        "dot", *["shift-" + c for c in "txt"], "ret")
            await_log(work, "\n" + text + "\n")
            if kind == "ntfs":
                vm.enter("cat /ntfs/long.txt")
                await_log(work, "run-list data\n", 250)
            vm.enter(f"touch /{kind}/denied")
            await_log(work, "touch: Permission denied")
        assert digest(path) == before
        refused(path, f"volume={kind}-rw")
    # Alter one $VOLUME_INFORMATION flag in a copy using its MFT geometry.
    dirty = work / "dirty-ntfs.img"
    shutil.copyfile(ntfs, dirty)
    with dirty.open("r+b") as f:
        b = f.read(512)
        cluster_bytes = 512 * b[13]
        code = int.from_bytes(b[64:65], "little", signed=True)
        rec_size = 1 << -code if code < 0 else cluster_bytes * code
        location = int.from_bytes(b[48:56], "little") * cluster_bytes + 3 * rec_size
        f.seek(location)
        record = f.read(rec_size)
        assert record[:4] == b"FILE"
        off = int.from_bytes(record[20:22], "little")
        while int.from_bytes(record[off:off+4], "little") != 0x70:
            length = int.from_bytes(record[off+4:off+8], "little")
            assert length >= 24 and off + length < len(record)
            off += length
        value = int.from_bytes(record[off+20:off+22], "little")
        assert record[off+value+8:off+value+12] == b"\x03\x01\0\0"
        f.seek(location + off + value + 10)
        f.write(b"\x01\0")
    refused(dirty, "volume=ntfs-ro")
    # Break the $Volume record's sector fixup, then the length of its
    # $VOLUME_INFORMATION attribute. Both copies must fail before mounting.
    torn = altered(ntfs, "bad-fixup.img", location + 510,
                   (int.from_bytes(record[510:512], "little") ^ 1).to_bytes(2, "little"))
    refused(torn, "volume=ntfs-ro")
    refused(altered(ntfs, "bad-attribute.img", location + off + 4, bytes(4)), "volume=ntfs-ro")
    # Locate $LogFile independently; even with clean volume flags a
    # nonempty log requires a restart-page interpreter that we do not have.
    log_runs = run("ntfscluster", "-I", "2", ntfs)
    first_run = re.search(rb"^\s*0\s+(\d+)\s+\d+\s*$", log_runs, re.MULTILINE)
    assert first_run and b"$LogFile" in log_runs
    refused(altered(ntfs, "nonempty-log.img", int(first_run[1]) * cluster_bytes, b"RSTR"),
            "volume=ntfs-ro")
    run("ntfscp", ntfs, sample, "/hiberfil.sys")
    refused(ntfs, "volume=ntfs-ro")
    refused(altered(ext, "bad-groups.img", 1024 + 32, bytes(4)), "volume=ext4-ro")
    # In this 1 KiB-block image the first group descriptor is in block 2.
    # Treat a leaf as an index, so its first pointer is not a valid subtree.
    with ext.open("rb") as f:
        f.seek(1024 + 88)
        inode_size = int.from_bytes(f.read(2), "little")
        f.seek(2048 + 8)
        root = int.from_bytes(f.read(4), "little") * 1024 + inode_size
        f.seek(root + 40)
        assert f.read(2) == b"\x0a\xf3"
    indexed = altered(ext, "bad-extents.img", root + 40 + 6, b"\x01\x00")
    before = digest(indexed)
    iso = image(work, kernel, "disk=ata volume=ext4-ro")
    with boot(iso, work, indexed) as vm:
        vm.enter("ls /ext4")
        await_log(work, "ls: I/O error")
    assert digest(indexed) == before
    with ext.open("r+b") as f:
        f.seek(1024 + 58)
        f.write(b"\x02\x00")
    refused(ext, "volume=ext4-ro")
    run("mkfs.ext4", "-Fq", ext)
    before = digest(ext)
    with boot(iso, work, ext) as vm:
        await_log(work, "[fs] mounted /ext4 ro")
        vm.enter("ls /ext4")
        await_log(work, "lost+found")
    assert digest(ext) == before
    print("PASS: NTFS/ext4 reads, clean journal inspection, write denials, dirty and hibernation refusals; malformed fixups, attributes, geometry and extents")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        verify(Path(tmp), args.kernel.resolve())
