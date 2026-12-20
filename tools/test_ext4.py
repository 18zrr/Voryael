"""Exercise an ext4-qualification kernel on private copies of test fixtures."""
import argparse
import hashlib
import re
import shutil
import subprocess
from pathlib import Path

from test_desktop_polish import boot
from test_hardware import await_log, nvme


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify(args):
    work = args.work.resolve()
    work.mkdir(parents=True)
    for path in (args.installed, args.kernel, args.export):
        if not path.is_file() or path.is_symlink():
            raise ValueError(f"expected regular test file: {path}")
    if args.installed.stat().st_size != 192 << 20 or args.export.stat().st_size != 32 << 20:
        raise ValueError("use a disposable test_installer disk and a GPT 3 export")
    boot_disk, data = work / "boot.img", work / "profile.img"
    original = digest(args.export)
    shutil.copyfile(args.installed, boot_disk)
    shutil.copyfile(args.export, data)
    with data.open("rb") as f:
        f.seek(1024 + 0x68)
        uuid = f.read(16).hex()
    args_nvme = nvme(data) if args.bus == "nvme" else []
    selection = "nvme@00:04.0/2" if args_nvme else "ata"
    config = work / "limine.conf"
    config.write_text(
        "timeout: 0\n/Storage qualification\n    protocol: limine\n"
        "    kernel_path: boot():/probe.bin\n    resolution: 1024x768x32\n"
        f"    cmdline: voryael disk={selection} volume=ext4-qa ext4-uuid={uuid}\n"
    )
    for src, dst in [(config, "limine.conf"), (args.kernel, "probe.bin")]:
        subprocess.run(["mcopy", "-o", "-i", f"{boot_disk}@@35651584", src, "::" + dst], check=True)
    media = ["-drive", f"file={boot_disk},format=raw,if=none,id=boot,snapshot=on",
             "-device", "ide-hd,drive=boot,bus=ide.0,unit=1,bootindex=1", "-no-reboot"]
    for stage in ("write", "recover"):
        with boot(None, work, None if args_nvme else data, extra_args=args_nvme, boot_media=media) as vm:
            await_log(work, "[fs] mounted /ext4 rw")
            if args.linux_written:
                vm.enter("cat /ext4/linux")
                await_log(work, "\nfromlinux\n")
            if stage == "write":
                for cmd in ("mkdir /ext4/qa", "touch /ext4/qa/test", "put /ext4/qa/test persisted",
                            "rename /ext4/qa/test saved", "sync /ext4"):
                    vm.enter(cmd)
            vm.enter("cat /ext4/qa/saved")
            await_log(work, "\npersisted\n")
            if stage == "recover":
                vm.enter("fsinfo /ext4")
                await_log(work, "journal inode 8")
                vm.enter("fscheck /ext4")
                await_log(work, "ext4 checked: verify: 0 errors, 0 warnings")
                vm.enter("umount /ext4")
                await_log(work, "Volume unmounted")
            shutil.copyfile(work / "serial", work / (stage + ".log"))
        with data.open("rb") as f:
            f.seek(1024 + 0x60)
            assert bool(f.read(1)[0] & 4) == (stage == "write")
    with (work / "e2fsck.log").open("wb") as out:
        subprocess.run(["e2fsck", "-fn", data], stdout=out, stderr=subprocess.STDOUT, check=True)
    target = "/profile/qa/saved"
    assert subprocess.check_output(["debugfs", "-R", f"cat {target}", data]) == b"persisted"
    stat = subprocess.check_output(["debugfs", "-R", f"stat {target}", data], text=True)
    assert re.search(r"User:\s+1000\s+Group:\s+1000", stat) and "Mode:  0600" in stat
    assert digest(args.export) == original
    print(f"PASS {args.bus}: guest writes, dirty remount, clean detach, e2fsck, content, UID/GID and mode")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("kernel", "installed", "export", "work"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--bus", choices=["ata", "nvme"], required=True)
    parser.add_argument("--linux-written", action="store_true")
    verify(parser.parse_args())
