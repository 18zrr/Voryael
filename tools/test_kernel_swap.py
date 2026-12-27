"""Check encrypted anonymous swap and crash isolation on new private ext4 images."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

from bench_kernel import digest
from data_image import create_data_image
from test_desktop_polish import boot, fixture_file
from test_hardware import nvme
from test_installer import wait
from test_native_run import ROOT, native_media


def build(work, define=None):
    dest = work / (define or "normal")
    subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                    "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                    *(["-D" + define] if define else []),
                    ROOT / "tools/fixtures/kernel_swap.c", "-o", dest], check=True)
    return dest


def inspect(disk, folder, pages=16):
    # QEMU has exited. Use only a separate, bounded copy for host inspection.
    image = folder / "ext4"
    with disk.open("rb") as src:
        src.seek(4095 * 512)
        assert src.read(8) == b"VDEVEXT4"
        src.seek(2 << 20)
        assert image.write_bytes(src.read(16 << 20)) == 16 << 20

    def debugfs(command):
        return subprocess.run(["debugfs", "-R", command, image], capture_output=True, check=True).stdout

    listing = debugfs("ls -p /").decode()
    (folder / "root").write_text(listing)
    assert ".voryael-swap-" not in debugfs("ls -p /profile").decode()
    assert "/profile/" in listing
    result = {}
    names = re.findall(r"\.voryael-swap-v1-[0-9a-f]{8}", listing)
    assert len(names) == listing.count(".voryael-swap-")
    for name in names:
        contents = debugfs(f"cat /{name}")
        header, ciphertext = contents[:4096], contents[4096:]
        assert header[:8] == b"VORSWAP1" and header[40:] == bytes(4056)
        assert header[8:24] == image.read_bytes()[1024 + 104:1024 + 120]
        assert int.from_bytes(header[24:28], "little") == 1000
        assert int.from_bytes(header[36:40], "little") == int(name[-8:], 16)
        inode = debugfs(f"stat /{name}").decode()
        for at, field in ((28, "Inode"), (32, "Generation")):
            assert int.from_bytes(header[at:at+4], "little") == int(re.search(rf"{field}:\s*(\d+)", inode)[1])
        assert len(ciphertext) == pages * 4096
        pattern = bytes((i * 13 + 7) & 255 for i in range(256))
        assert pattern not in ciphertext and len(set(ciphertext)) == 256
        assert len(set(ciphertext[i:i + 4096] for i in range(0, len(ciphertext), 4096))) == pages
        result[name] = hashlib.sha256(ciphertext).hexdigest()
    return result


def verify(kernel, work, tcg):
    work.mkdir(parents=True, exist_ok=False)
    data = {"kernel": digest(kernel), "tcg": tcg, "cases": {}}
    normal = build(work)
    aio = build(work, "ASYNC")
    protected = build(work, "PROTECT")
    pressure = build(work, "PRESSURE")
    exhaust = build(work, "EXHAUST")
    fragmented = build(work, "FRAGMENT")
    sparse = build(work, "SPARSE")
    interrupted = build(work, "INTERRUPTED")
    residue = None
    for name, program, limit, cpus, kind, status in (
        ("nvme", normal, 16, 4, "nvme", 0), ("ata", normal, 16, 1, "ata", 0),
        ("async", aio, 16, 4, "nvme", 0), ("protect", protected, 16, 4, "nvme", 270),
        ("pressure", pressure, 1024, 4, "nvme", 0),
        ("fragmented", fragmented, 16, 4, "nvme", 0),
        ("sparse", sparse, 32768, 4, "nvme", 0),
        ("exhaust", exhaust, 17, 4, "nvme", 517),
        ("ram", normal, 16, 4, None, 95), ("default", normal, None, 4, "nvme", 95),
        ("entropy", normal, 16, 4, "nvme", 95),
        ("interrupted", interrupted, 16, 4, "nvme", None),
        ("recovery", normal, 16, 4, "nvme", 0),
    ):
        folder = work / name
        folder.mkdir()
        disk = (work / "interrupted" if name == "recovery" else folder) / "disk.img"
        if kind and name != "recovery":
            create_data_image(disk, 32)
        options = "disk=nvme@00:04.0/2 persist=local" if kind == "nvme" else ""
        if name == "async":
            options += " zenapp-profile"
        if limit:
            options += f" swap-pages={limit}"
        iso = native_media(folder, [("program", program)], "coretest zenapp", options, kernel)
        cpu = ("max" if tcg else "host") + (",-rdrand,-rdseed" if name == "entropy" else "")
        args = ["-m", "96" if name in ("pressure", "exhaust", "sparse") else "256", "-cpu", cpu, "-smp", str(cpus),
                "-no-reboot", "-accel", "tcg,thread=multi" if tcg else "kvm"]
        if kind == "nvme":
            args += nvme(disk)
        row = data["cases"][name] = {"program": digest(program), "media": digest(iso)}
        if kind:
            row["initial"] = digest(disk)
        prompt = b"voryael> " if status is not None else b"swap transaction committed; awaiting interruption"
        with boot(iso, folder, disk if kind == "ata" else None, args, prompt=prompt,
                  open_terminal=False, boot_timeout=120):
            text = (folder / "serial").read_text()
            assert f"[smp] online={cpus}\n" in text, text[-1800:]
            if status is not None:
                assert f"[runelf] status={status}\n" in text, text[-2100:]
                frames = re.search(r"native frames before=(\d+) after=(\d+)", text)
                assert frames and frames[1] == frames[2], text[-1800:]
            if status in (0, 270, 517):
                assert "[swap] released files=1" in text
                stats = re.search(r"\[swap\] pages written=(\d+) restored=(\d+)", text)
                assert stats, text[-1800:]
                row["written"], row["restored"] = map(int, stats.groups())
                if name == "pressure":
                    assert row["written"] >= 128 and row["restored"] >= 128
                elif name == "exhaust":
                    assert "automatic paging reached 17 slots; continuing pressure" in text
                    assert (row["written"], row["restored"]) == (17, 0)
                elif name == "async":
                    assert (row["written"], row["restored"]) == (32, 32)
                elif name == "fragmented":
                    assert (row["written"], row["restored"]) == (24, 16)
                    assert "eight disjoint swap slots reused and restored" in text
                elif name == "sparse":
                    assert "[swap] encrypted ext4 slots=32768\n" in text
                    assert (row["written"], row["restored"]) == (544, 544)
                    assert "sparse paging indexes reclaimed and regrown" in text
                elif name == "protect":
                    assert (row["written"], row["restored"]) == (16, 0)
                    assert re.search(r"user fault vector=14 .* cpl=0x3 error=0x6\b", text)
                else:
                    assert (row["written"], row["restored"]) == (67, 35)
            if status == 95:
                assert "[swap] encrypted" not in text and "[swap] pages written" not in text
                if name == "entropy":
                    assert "disabled: hardware entropy unavailable" in text
        row["serial"] = digest(folder / "serial")
        if kind:
            row["final"] = digest(disk)
            row["paging"] = inspect(disk, folder)
            if name == "async":
                assert fixture_file(disk, "BrowserData/paged") == bytes(
                    (i * 13 + (i >> 12) * 29 + 7) & 255 for i in range(65536))
            if name == "interrupted":
                residue = row["paging"]
                assert len(residue) == 1
            elif name == "recovery":
                assert residue and not row["paging"] and "boot count = 0x2" in text
                assert row["initial"] == data["cases"]["interrupted"]["final"]
            else:
                assert not row["paging"]
        print("PASS:", name, {k: row[k] for k in ("written", "restored") if k in row})
        (work / "evidence.json").write_text(json.dumps(data, indent=2) + "\n")


def device_errors(kernel, work, tcg):
    """Force actual read and write timeouts after a successful page-out."""
    work.mkdir(parents=True, exist_ok=False)
    data = {"kernel": digest(kernel), "tcg": tcg, "cases": {}}
    normal = build(work)
    for op, status in (("WRITE_ERROR", 0), ("READ_ERROR", 518)):
        fault = build(work, op)
        folder = work / op.lower()
        folder.mkdir()
        disk = folder / "disk.img"
        create_data_image(disk, 32)
        row = data["cases"][op] = {"program": digest(fault), "initial": digest(disk)}
        args = ["-m", "256", "-cpu", "max" if tcg else "host", "-smp", "4", "-no-reboot",
                "-accel", "tcg,thread=multi" if tcg else "kvm", *nvme(disk)]
        options = "disk=nvme@00:04.0/2 persist=local swap-pages="
        iso = native_media(folder, [("program", fault)], "coretest zenapp", options + "144", kernel)
        row["media"] = digest(iso)
        with boot(iso, folder, None, args, open_terminal=False, boot_timeout=120,
                  prompt=b"128 pages committed; ready for device fault") as vm:
            def throttle(rd, wr):
                vm.cmd("block_set_io_throttle", device="data", bps=0, bps_rd=rd, bps_wr=wr,
                       iops=0, iops_rd=0, iops_wr=0)

            throttle(64, 0) if op == "READ_ERROR" else throttle(0, 64)
            try:
                wait(folder, "voryael> ", timeout=25)
            finally:
                throttle(0, 0)
            text = (folder / "serial").read_text()
            assert "[nvme] offline: controller timeout" in text, text[-1800:]
            assert f"[runelf] status={status}\n" in text, text[-1800:]
            assert "[swap] pages written=128 restored=0" in text
            assert "[swap] cleanup deferred until unmount" in text
            frames = re.search(r"native frames before=(\d+) after=(\d+)", text)
            assert frames and frames[1] == frames[2], text[-1800:]
            if op == "WRITE_ERROR":
                assert "failed writeback retained all 65536 resident bytes" in text
        row.update(serial=digest(folder / "serial"), stopped=digest(disk))
        residue = inspect(disk, folder, 128)
        assert len(residue) == 1
        # A new pager removes the recognized crash file before allocating.
        recovery = folder / "recovery"
        recovery.mkdir()
        iso = native_media(recovery, [("program", normal)], "coretest zenapp", options + "16", kernel)
        with boot(iso, recovery, None, args, open_terminal=False, boot_timeout=120):
            text = (recovery / "serial").read_text()
            assert "boot count = 0x2" in text and "[runelf] status=0" in text, text[-1800:]
            assert "[swap] released files=1" in text
        assert not inspect(disk, recovery, 128)
        row.update(recovered=digest(disk), recovery_log=digest(recovery / "serial"), residue=residue)
        (work / "evidence.json").write_text(json.dumps(data, indent=2) + "\n")
        print("PASS:", op, "status", status, "offline NVMe and cold recovery")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--tcg", action="store_true")
    parser.add_argument("--errors", action="store_true", help="inject NVMe timeouts on fresh images")
    args = parser.parse_args()
    (device_errors if args.errors else verify)(args.kernel.resolve(), args.work.resolve(), args.tcg)
