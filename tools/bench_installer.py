"""Time a real installer ISO on new sparse QEMU disks. Never open an existing target."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import time

import system_update
from test_desktop_polish import boot
from test_installer import wait


CAPACITIES = [64, 256, 512, 1000, 2000]
STEPS = ("Checking installation media", "Checking every sector", "Checking installation areas",
         "Copying offline payload", "Verifying disk", "Preparing first ext4 profile",
         "Preparing second ext4 profile", "Publishing first run", "Installation complete")
COUNTERS = ("rd_bytes", "wr_bytes", "rd_operations", "wr_operations", "flush_operations")


def device_args(disk, bus):
    args = ["-m", "2048", "-smp", "4", "-accel", "kvm", "-cpu", "host",
            "-drive", f"file={disk},id=dest,format=raw,if=none,cache=writeback"]
    if bus == "sata":
        args += ["-device", "ich9-ahci,id=sata"]
    spec = {"ata": "ide-hd,bus=ide.0,unit=0", "sata": "ide-hd,bus=sata.0",
            "nvme": "nvme"}[bus]
    return args + ["-device", spec + ",drive=dest,serial=target01,id=bench"]


def counters(vm):
    rows = vm.cmd("query-blockstats")
    target, = [r for r in rows if r.get("device") == "dest" or "bench" in r.get("qdev", "")]
    return {k: target["stats"][k] for k in COUNTERS}


def check_install(disk, work):
    """Outside the timer, inspect both filesystems on private sparse copies."""
    subprocess.run(["sfdisk", "--verify", disk], check=True)
    parts = json.loads(subprocess.check_output(["sfdisk", "--json", disk]))["partitiontable"]
    size = disk.stat().st_size
    a, b = system_update.profile_ranges(size, False)
    root = system_update.EXT4_ROOT + system_update.extra_bytes(size)
    expected = [(34 * 512, 2014 * 512), (1 << 20, 1 << 20), a, b,
                (root - (141 << 20), 141 << 20), (root, system_update.ROOT_SIZE)]
    assert parts["label"] == "gpt" and parts["sectorsize"] == 512
    assert [(p["start"] * 512, p["size"] * 512) for p in parts["partitions"]] == expected
    system, profile = work / "root.ext4", work / "profile.ext4"
    with disk.open("rb") as f:
        f.seek(2048 * 512)
        locator = f.read(512)
        assert locator[:8] == b"VINITEXT" and not any(locator[56:])
        f.seek(4032 * 512)
        assert f.read(512) == bytes(512)
        sb = system_update.copy_profile(f, root, system_update.ROOT_SIZE, system)
        assert system_update.valid_header(sb) and sb[104:120] == locator[8:24] != bytes(16)
        (work / "root-check.log").write_bytes(system_update.check_ext4(system))
        account = subprocess.check_output(["debugfs", "-R", "cat /etc/accounts", system])
        assert len(account) == 512 and account[:8] == b"VOOBE001" and account[202] == 1
        assert account[240:256] == locator[8:24] and account[224:240] == bytes(16)
        assert hashlib.sha256(account).digest() == locator[24:56]
        sb = system_update.copy_profile(f, *a, profile)
        assert system_update.valid_header(sb, a[1]) and sb[104:120] == account[208:224]
        assert sb[104:120] not in (bytes(16), locator[8:24])
        (work / "profile-check.log").write_bytes(system_update.check_ext4(profile))
        info = subprocess.check_output(["debugfs", "-R", "stat /profile", profile], text=True)
        assert re.search(r"User:\s+1000\s+Group:\s+1000", info) and "Mode:  0700" in info
        f.seek(b[0])
        for _ in range(b[1] >> 20):
            assert f.read(1 << 20) == bytes(1 << 20)
    print("PASS: GPT, pending account and UUID binding, clean root/profile, private mode, blank reserve")


def run(iso, work, size, bus, mode, timeout):
    work.mkdir(mode=0o700)
    disk = work / "blank.img"
    with disk.open("xb") as f:
        f.truncate(size)
    args = device_args(disk, bus)
    result = dict(size=size, mode=mode, args=args, phases=[])
    with boot(iso, work, None, args, prompt=b"Welcome to Voryael", boot_timeout=120) as vm:
        for title in ("Make it yours", "NetworkScreen", "Choose a disk"):
            vm.keys("ret")
            wait(work, title, timeout=20)
        vm.keys("ret")
        if mode == "refused":
            wait(work, "Choose a disk", 2, timeout=10)
            vm.shot().save(work / "refused.png")
            assert counters(vm)["wr_bytes"] == 0
            assert "Storage layout" not in (work / "serial").read_text()
            result["status"] = "refused"
            print(size, "refused without writes", flush=True)
            return result
        wait(work, "Storage layout", timeout=15)
        vm.keys("ret", "ret")
        wait(work, "Confirm installation", timeout=15)
        vm.shot().save(work / "confirm.png")
        vm.keys(*(f"shift-{c}" for c in mode))
        initial = last = counters(vm)
        start = boundary = time.monotonic()
        vm.hmp("sendkey ret 35")
        phase = "Confirmation"
        seen = set()
        while True:
            log = (work / "serial").read_text(errors="replace")
            now = time.monotonic()
            if now - start > timeout or "KERNEL PANIC" in log or "Installation stopped" in log:
                vm.shot().save(work / "failure.png")
                raise RuntimeError(log[-1500:])
            for label in STEPS:
                if label in seen or label not in log:
                    continue
                seen.add(label)
                stats = counters(vm)
                row = dict(phase=phase, seconds=round(now - boundary, 4),
                           **{k: stats[k] - last[k] for k in COUNTERS})
                result["phases"].append(row)
                print(size, row, flush=True)
                phase, last, boundary = label, stats, now
            if phase == "Installation complete":
                break
            time.sleep(.015)
        result.update(status="complete", seconds=round(boundary - start, 4),
                      **{k: last[k] - initial[k] for k in COUNTERS})
        if match := re.search(r"\[install\] read=(\d+) written=(\d+) barriers=(\d+) max_poll_gap_ms=(\d+)", log):
            result["guest"] = dict(zip(("read", "written", "barriers", "max_poll_gap_ms"),
                                       map(int, match.groups())))
            assert result["guest"]["barriers"] > 0
        if mode == "fresh":
            assert "Checking installation areas" in seen and "Checking every sector" not in seen
            assert result["rd_bytes"] < 512 << 20 and result["wr_bytes"] < 160 << 20
        vm.shot().save(work / "complete.png")
    shutil.copyfile(work / "serial", work / "setup.log")
    check_install(disk, work)
    result["allocated"] = disk.stat().st_blocks * 512
    print(size, "seconds", result["seconds"], "allocated", result["allocated"], flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("work", type=Path, help="new directory on a sparse-file filesystem")
    parser.add_argument("--bus", choices=("nvme", "sata", "ata"), default="nvme")
    parser.add_argument("--mode", choices=("erase", "fresh", "refused"), default="fresh")
    units = parser.add_mutually_exclusive_group()
    units.add_argument("--gb", nargs="+", type=int, help="decimal GB, default 64 256 512 1000 2000")
    units.add_argument("--mib", nargs="+", type=int)
    parser.add_argument("--timeout", type=int, default=900)
    parser.add_argument("--repeat", type=int, default=1, help="sequential runs on new targets")
    args = parser.parse_args()
    sizes = [n << 20 for n in args.mib] if args.mib else [n * 10**9 for n in args.gb or CAPACITIES]
    if (not args.iso.is_file() or "," in str(args.work.resolve()) or args.repeat < 1
            or any(n <= 0 or n > (2 << 40) + (1 << 20) for n in sizes)):
        parser.error("use a regular ISO, a path without commas and sizes through 2 TiB + 1 MiB")
    args.work.mkdir(mode=0o700, parents=True)
    with args.iso.open("rb") as f:
        sha = hashlib.file_digest(f, "sha256").hexdigest()
    version = subprocess.check_output(["qemu-system-x86_64", "--version"], text=True).splitlines()[0]
    for i, size in enumerate(sizes * args.repeat):
        work = args.work / f"{i}-{size}"
        result = run(args.iso.resolve(), work, size, args.bus, args.mode, args.timeout)
        result.update(qemu=version, sha256=sha)
        (work / "result.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
