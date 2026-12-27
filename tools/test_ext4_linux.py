"""Use a separate Linux QEMU guest as an ext4/JBD2 interoperability oracle.

Requires a local x86_64 Linux kernel with built-in virtio-blk, devtmpfs,
ext4 and initramfs. No host mounts, loop devices or Voryael runtime imports.
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess

from system_update import check_ext4
from test_ext4 import check_profile


def verify(kernel, profile, work):
    work = work.resolve()
    if not kernel.is_file():
        raise ValueError("use a local Linux test kernel")
    check_profile(profile)
    if subprocess.check_output(["debugfs", "-R", "cat /profile/private", profile]) != b"protected":
        raise ValueError("use logout-1000.ext4 after test_installer has written the private file")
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
        print(check_ext4(image).decode(errors="replace"), end="")
    assert subprocess.check_output(["debugfs", "-R", "cat /profile/linux", clean]) == b"fromlinux"
    print("PASS: Linux ext4 read/write, JBD2 replay of wrapped native transaction, clean unmount")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("kernel", "profile", "work"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    verify(args.kernel, args.profile, args.work)
