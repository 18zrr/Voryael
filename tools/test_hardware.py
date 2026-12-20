"""Boot real QEMU PCI/USB controller models using only private raw image files."""
import argparse
import hashlib
import os
import re
import subprocess
import tempfile
import time
from pathlib import Path

from data_image import create_data_image
from make_iso import build
from release_metadata import live_iso
from test_desktop_polish import boot, fixture_file


def image(work, kernel, cmdline):
    loader = Path(os.environ.get("LIMINE_DIR") or
                  subprocess.check_output(["limine", "--print-datadir"], text=True).strip())
    config = work / "limine.conf"
    config.write_text("timeout: 0\n/Hardware test\n    protocol: limine\n"
                      "    kernel_path: boot():/kernel.bin\n    resolution: 1024x768x32\n"
                      f"    cmdline: voryael {cmdline}\n")
    iso = work / "boot.iso"
    build(iso, [("limine.conf", config), ("kernel.bin", kernel),
                *((n, loader / n) for n in ("limine-bios.sys", "limine-bios-cd.bin"))])
    return iso


def await_log(work, phrase, count=1):
    end = time.monotonic() + 15
    while True:
        text = (work / "serial").read_text(errors="replace")
        # A serial write may stop halfway through the counters being asserted.
        completed = text.rpartition("\n")[0] + "\n"
        if completed.count(phrase) >= count:
            return completed
        if time.monotonic() >= end:
            raise AssertionError(f"Missing {phrase!r} ({count}):\n{text[-2800:]}")
        time.sleep(.05)


def nvme(disk, options=""):
    return ["-drive", f"file={disk},format=raw,if=none,id=data",
            "-device", "nvme,id=n,addr=4,serial=REBIRTH", "-device",
            "nvme-ns,bus=n,nsid=2,drive=data" + options]


def usb_source(iso):
    return ["-drive", f"if=none,id=src,file={iso},media=cdrom,format=raw,readonly=on",
            "-device", "usb-storage,bus=x.0,port=1,drive=src,bootindex=1"]


def verify(work, kernel, live_iso):
    target = "disk=nvme@00:04.0/2"
    iso = image(work, kernel, target)
    disk, other = work / "namespace.img", work / "unselected.img"
    create_data_image(disk, 32)
    create_data_image(other, 32)
    sibling = work / "unselected-namespace.img"
    create_data_image(sibling, 32)
    digest = lambda p: hashlib.sha256(p.read_bytes()).digest()
    before = digest(other)
    controller = ["-device", "qemu-xhci,id=x,addr=5"]
    usb_cd = usb_source(iso)
    sibling_before = digest(sibling)
    args = [*nvme(disk), *controller,
            "-drive", f"file={sibling},format=raw,if=none,id=sibling",
            "-device", "nvme-ns,bus=n,nsid=1,drive=sibling"]
    with boot(iso, work, other, args, boot_media=usb_cd) as vm:
        await_log(work, "[xhci] running, MSI-X")
        await_log(work, "ISO9660 KERNEL.BIN ELF read")
        await_log(work, "boot count = 0x1")
        for i in range(2):
            vm.cmd("device_add", driver="usb-kbd", bus="x.0", port="2", id="kbd")
            vm.cmd("device_add", driver="usb-mouse", bus="x.0", port="3", id="mouse")
            await_log(work, "boot keyboard ready", i + 1)
            await_log(work, "boot mouse ready", i + 1)
            mice = vm.cmd("query-mice")
            pointer = next(m for m in mice if not m["absolute"] and "PS/2" not in m["name"])
            if not pointer["current"]:
                vm.hmp(f"mouse_set {pointer['index']}")
            vm.hmp("mouse_move 25 15")
            vm.enter("devices")
            text = await_log(work, "IRQs NVMe/xHCI=", i + 1)
            rows = re.findall(r"\[xhci\] port=\d+ reports=(\d+)", text.split("devices")[-1])
            assert sum(int(n) > 0 for n in rows) >= 2, text[-1500:]
            counts = re.findall(r"reads/writes/flushes=(\d+)/(\d+)/(\d+) IRQs NVMe/xHCI=(\d+) (\d+)", text)
            assert all(int(n) > 0 for n in counts[-1]), counts
            if i == 1:
                # Leave Shift down across detach; the fallback shell must
                # receive lowercase text without a key-up from this keyboard.
                shift = {"type": "qcode", "data": "shift"}
                vm.cmd("input-send-event", events=[{"type": "key", "data": {"down": True, "key": shift}}])
                time.sleep(.15)
            vm.cmd("device_del", id="kbd")
            vm.cmd("device_del", id="mouse")
            await_log(work, "device removed", (i + 1) * 2)
        vm.enter("echo detached")
        await_log(work, "\ndetached\n")
        vm.cmd("input-send-event", events=[{"type": "key", "data": {"down": False, "key": shift}}])
        vm.cmd("device_add", driver="usb-hub", bus="x.0", port="2", id="hub")
        await_log(work, "USB2 hub ready")
        vm.cmd("device_add", driver="usb-kbd", bus="x.0", port="2.1", id="child")
        await_log(work, "boot keyboard ready", 3)
        vm.enter("touch storage.txt")
        vm.enter("put storage.txt durable")
        vm.enter("clear")
        vm.enter("cat storage.txt")
        await_log(work, "\ndurable\n")
        # Compare the file's rendered output against an independent shell
        # echo. Serial-only output leaves a blank row in Terminal.
        vm.enter("echo durable")
        await_log(work, "\ndurable\n", 2)
        screen = vm.shot()
        assert screen.size == (1024, 768)
        preview = screen.crop((118, 136, 188, 156))
        echo = screen.crop((118, 176, 188, 196))
        assert len(echo.getcolors()) > 1 and preview.tobytes() == echo.tobytes()
        vm.enter("restart")
        await_log(work, "[nvme] flushed and shut down")
        await_log(work, "boot count = 0x2")
    assert digest(other) == before and digest(sibling) == sibling_before
    manifest = fixture_file(disk, "storage.txt")
    assert b"durable" == manifest
    with boot(iso, work, other, args, boot_media=usb_cd):
        await_log(work, "boot count = 0x3")
        await_log(work, "ISO9660 KERNEL.BIN ELF read")
    assert digest(other) == before and digest(sibling) == sibling_before
    assert fixture_file(disk, "storage.txt") == manifest
    print("PASS: USB CD boot and ISO read; HID reports/detach/reattach, hub keyboard; NVMe IRQ, file write, rendered cat, clean and cold reboot")

    before_disk = digest(disk)
    with boot(iso, work, other, nvme(disk, ",logical_block_size=4096,physical_block_size=4096")):
        await_log(work, "unsupported namespace format")
    assert digest(disk) == before_disk and digest(other) == before
    with boot(iso, work, other, nvme(disk)) as vm:
        vm.enter("nvmecheck")
        await_log(work, "NVMe range and boundary reads passed")
        before_disk = digest(disk)
        vm.cmd("block_set_io_throttle", device="data", bps=0, bps_rd=64, bps_wr=0,
               iops=0, iops_rd=0, iops_wr=0)
        vm.enter("nvmecheck")
        await_log(work, "[nvme] offline: controller timeout")
        vm.enter("nvmecheck")
        await_log(work, "NVMe offline")
    assert digest(disk) == before_disk and digest(other) == before
    print("PASS: 4 KiB namespace refused; real I/O timeout offlined selected disk without fallback writes")
    blank = work / "blank.img"
    with blank.open("xb") as f:
        f.truncate(32 << 20)
    blank_digest = digest(blank)
    with boot(iso, work, None, [*nvme(blank), "-device", "qemu-xhci,id=x,msi=off,msix=off",
                                "-drive", f"if=none,id=slow,file={iso},format=raw,readonly=on,throttling.bps-read=64",
                                "-device", "usb-tablet,bus=x.0"]) as vm:
        await_log(work, "[xhci] running, polling")
        await_log(work, "[xhci] unsupported USB interface")
        await_log(work, "unrecognized data disk; leaving it untouched")
        vm.cmd("device_add", driver="usb-storage", drive="slow", bus="x.0")
        await_log(work, "event timeout or host error; controller offline")
        vm.enter("version")
        await_log(work, "(x86_64, Limine)")
    assert digest(blank) == blank_digest
    print("PASS: polling fallback, unsupported tablet, USB transfer timeout, PS/2 still responsive, blank disk unchanged")
    with boot(iso, work, other, ["-device", "nec-usb-xhci,msi=on,msix=off,id=x",
                                 "-device", "usb-kbd,bus=x.0"]) as vm:
        await_log(work, "[xhci] running, MSI\n")
        await_log(work, "[nvme] selected function is not NVMe")
        vm.enter("devices")
        serial = await_log(work, "IRQs NVMe/xHCI=")
        assert re.search(r"reports=[1-9]\d*", serial) and re.search(r"IRQs NVMe/xHCI=0 [1-9]", serial)
    assert digest(other) == before
    print("PASS: MSI-only xHCI input; absent selected NVMe did not redirect to ATA")
    live_target = work / "live-target.img"
    create_data_image(live_target, 32)
    wide = "[ata] PIIX3 primary: 32-bit PIO writes"
    with boot(live_iso, work, live_target, ["-cpu", "max", *controller, "-device", "usb-kbd,bus=x.0,port=2"],
              boot_media=usb_source(live_iso)) as vm:
        await_log(work, "ISO9660 KERNEL.BIN ELF read")
        await_log(work, wide)
        vm.enter("pci")
        assert await_log(work, "[pci] devices found:", 2).count(wide) == 1
        vm.enter("touch storage.txt")
        vm.enter("put storage.txt durable")
        vm.enter("cat storage.txt")
        await_log(work, "\ndurable\n")
    assert b"durable" == fixture_file(live_target, "storage.txt")
    # Keep the drive and chipset identical, but require the conservative
    # word path. Read the dword writer's file after a cold start, then
    # verify the word writer's replacement independently on the host.
    with boot(live_iso, work, live_target, ["-cpu", "max,hypervisor=off"]) as vm:
        vm.enter("cat storage.txt")
        assert wide not in await_log(work, "\ndurable\n")
        vm.enter("put storage.txt portable")
        vm.enter("cat storage.txt")
        await_log(work, "\nportable\n")
    assert b"portable" == fixture_file(live_target, "storage.txt")
    print("PASS: packaged Live USB optical, PIIX3 32-bit PIO writes, cold read and 16-bit fallback")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("--live-iso", type=Path, default=live_iso())
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        verify(Path(tmp), args.kernel.resolve(), args.live_iso.resolve())
