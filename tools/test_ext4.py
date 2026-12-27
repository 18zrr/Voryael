"""Exercise an ext4-probe kernel on private copies of test fixtures."""
import argparse
import hashlib
import re
import shutil
import subprocess
from pathlib import Path

from system_update import check_ext4, valid_header
from test_desktop_polish import boot
from test_hardware import await_log, nvme


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check_profile(path):
    """Accept the owner exports produced by the small ATA and split NVMe QA installs."""
    if path.is_symlink() or not path.is_file() or path.stat().st_size not in (16 << 20, 32 << 20, 64 << 20):
        raise ValueError("use a 16, 32 or 64 MiB owner ext4 partition export")
    with path.open("rb") as f:
        f.seek(1024)
        if not valid_header(f.read(1024), path.stat().st_size):
            raise ValueError("expected a clean Voryael ext4 profile, without a disk header")


def verify(args):
    work = args.work.resolve()
    work.mkdir(parents=True)
    for path in (args.installed, args.kernel, args.export):
        if not path.is_file() or path.is_symlink():
            raise ValueError(f"expected regular test file: {path}")
    if args.installed.stat().st_size != 192 << 20:
        raise ValueError("use a disposable 192 MiB test_installer boot disk")
    check_profile(args.export)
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
    esp = f"{boot_disk}@@35651584"
    subprocess.run(["mcopy", "-o", "-i", esp, args.kernel, "::probe.bin"], check=True)
    size = f"ext4-qa-sectors={data.stat().st_size // 512}"

    def select(identity, geometry):
        config.write_text(
            "timeout: 0\n/Storage qualification\n    protocol: limine\n"
            "    kernel_path: boot():/probe.bin\n    resolution: 1024x768x32\n"
            f"    cmdline: voryael disk={selection} volume=ext4-qa ext4-uuid={identity} {geometry}\n"
        )
        subprocess.run(["mcopy", "-o", "-i", esp, config, "::limine.conf"], check=True)

    media = ["-drive", f"file={boot_disk},format=raw,if=none,id=boot,snapshot=on",
             "-device", "ide-hd,drive=boot,bus=ide.0,unit=1,bootindex=1", "-no-reboot"]
    if args.check_guards:
        wrong_size = "ext4-qa-sectors=65536" if data.stat().st_size != 32 << 20 else "ext4-qa-sectors=32768"
        wrong_id = ("1" if uuid[0] == "0" else "0") + uuid[1:]
        cases = [("uuid", wrong_id, size), ("size", uuid, wrong_size),
                 ("duplicate", uuid, f"{size} {size}"), ("invalid", uuid, "ext4-qa-sectors=0")]
        if data.stat().st_size != 32 << 20:
            cases.append(("missing", uuid, ""))
        for case, identity, geometry in cases:
            select(identity, geometry)
            with boot(None, work, None if args_nvme else data, extra_args=args_nvme, boot_media=media):
                await_log(work, "[fs] selected foreign volume refused")
            text = (work / "serial").read_text()
            assert "[fs] mounted /ext4 rw" not in text and digest(data) == original
            (work / f"refused-{case}.log").write_text(text)
        print(f"PASS {args.bus}: {len(cases)} refused selectors, unchanged export")
    select(uuid, size)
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
    (work / "e2fsck.log").write_bytes(check_ext4(data))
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
    parser.add_argument("--check-guards", action="store_true", help="reject invalid UUID and size before write tests")
    verify(parser.parse_args())
