"""Use a separate Linux QEMU guest as an ext4/JBD2 interoperability oracle.

Requires a local x86_64 Linux kernel with built-in virtio-blk, devtmpfs,
ext4 and initramfs. No host mounts, loop devices or Voryael runtime imports.
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess


def verify(kernel, profile, work):
    work = work.resolve()
    if not kernel.is_file() or not profile.is_file() or profile.stat().st_size != 32 << 20:
        raise ValueError("use a Linux kernel and a GPT 3 baseline export")
    work.mkdir(parents=True)
    clean, dirty = work / "profile.img", work / "wrap.img"
    shutil.copyfile(profile, clean)
    subprocess.run(["cargo", "test", "--locked", "-p", "voryael-ext4", "--test", "journal",
                    "dirty_ring_replays_natively_and_with_e2fsck"], check=True,
                   env=dict(os.environ, VORYAEL_EXT4_WRAP_FIXTURE=str(dirty)))
    initrd = work / "init.cpio"
    (work / "dev").mkdir()
    subprocess.run(["rustc", "--edition=2021", "-C", "target-feature=+crt-static", "-O",
                    Path(__file__).with_name("ext4_linux_oracle.rs"), "-o", work / "init"], check=True)
    with initrd.open("xb") as out:
        subprocess.run(["cpio", "-o", "-H", "newc"], input=b"dev\ninit\n", cwd=work,
                       stdout=out, check=True)
    serial = work / "linux.log"
    with serial.open("xb") as out:
        cmd = ["qemu-system-x86_64", "-m", "768", "-cpu", "max", "-display", "none",
               "-nic", "none", "-serial", "stdio", "-no-reboot", "-kernel", kernel,
               "-initrd", initrd, "-append", "console=ttyS0 panic=1 nokaslr"]
        for image in (clean, dirty):
            cmd += ["-drive", f"file={image},if=virtio,format=raw"]
        subprocess.run(cmd, stdout=out, stderr=subprocess.STDOUT, timeout=120, check=True)
    if b"PASS: Linux ext4 read, write and journal replay" not in serial.read_bytes():
        raise RuntimeError(serial.read_text(errors="replace")[-2000:])
    for image in (clean, dirty):
        subprocess.run(["e2fsck", "-fn", image], check=True)
    assert subprocess.check_output(["debugfs", "-R", "cat /profile/linux", clean]) == b"fromlinux"
    print("PASS: Linux ext4 read/write, JBD2 replay of wrapped native transaction, clean unmount")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("kernel", "profile", "work"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    verify(args.kernel, args.profile, args.work)
