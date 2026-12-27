"""Boot real QEMU PCI/USB controller models using only private raw image files."""
import argparse
import hashlib
import json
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


def nvme_trace(work):
    """Capture submission sizes and individual completions in the controller."""
    events = work / "events"
    events.write_text("pci_nvme_mmio_doorbell_sq\npci_nvme_enqueue_req_completion\n"
                      "pci_nvme_read\npci_nvme_write\npci_nvme_flush_ns\npci_nvme_err_*\n")
    return ["-trace", f"events={events},file={work / 'trace'}"]


def audit_nvme(work, width, failed=False):
    """Use QEMU's SQ tail deltas, independently of the guest's peak counter."""
    lines = (work / "trace").read_text().splitlines()
    # SeaBIOS uses a larger queue. Start at the native marker-sector read.
    first = lines.index("pci_nvme_read cid 1 nsid 2 nlb 1 count 512 lba 0xfff")
    assert lines[first - 1] == "pci_nvme_mmio_doorbell_sq sqid 1 new_tail 1"
    pending = set()
    issued = tail = wraps = flushes = writes = read_peak = write_peak = 0
    sizes, write_run = [], []
    doorbells = reordered = 0
    for line in lines[first - 1:]:
        if m := re.fullmatch(r"pci_nvme_mmio_doorbell_sq sqid 1 new_tail (\d+)", line):
            new = int(m[1])
            count = (new - tail) % 16
            assert 0 < count <= width and new < 16
            doorbells += 1
            wraps += new < tail
            tail = new
            for _ in range(count):
                issued += 1
                assert issued not in pending
                pending.add(issued)
            assert len(pending) <= width
        elif m := re.fullmatch(r"pci_nvme_(read|write) cid (\d+).* nsid 2 nlb (\d+) count (\d+) lba (0x\w+)", line):
            op, cid, sectors, size, lba = m.groups()
            assert int(cid) in pending and 0 < int(sectors) <= 16
            assert int(size) == int(sectors) * 512
            if op == "write":
                write_run.append((int(cid), int(sectors), int(lba, 16), len(pending)))
                assert 4096 <= int(lba, 16) <= 36864 - int(sectors)
                writes += int(size)
                write_peak = max(write_peak, len(pending))
                sizes.append(int(sectors))
            else:
                write_run.clear()
                read_peak = max(read_peak, len(pending))
        elif line == "pci_nvme_flush_ns nsid 0x2":
            assert len(pending) == 1, "barrier with outstanding data"
            write_run.clear()
            flushes += 1
        elif m := re.fullmatch(r"pci_nvme_enqueue_req_completion cid (\d+) cqid 1 .* status (0x\w+)", line):
            assert not int(m[2], 16) or failed, line
            reordered += int(m[1]) != min(pending)
            pending.remove(int(m[1]))
        else:
            raise AssertionError(line)
    assert wraps >= 2 and flushes >= 5 and writes > 0
    assert failed or not pending
    if failed:
        # A first completion may permit a one-slot refill before the oldest
        # outstanding command expires. Verify the whole final contiguous run
        # and the full window, including any refills across doorbells.
        n = len(write_run)
        assert width <= n <= 8 and max(r[3] for r in write_run) == width
        assert [r[:3] for r in write_run] == [
            (issued - n + i + 1, 16, write_run[0][2] + 16 * i) for i in range(n)]
    return dict(commands=issued, doorbells=doorbells, reordered=reordered,
                final_write_run=write_run,
                wraps=wraps, writes=writes, sectors=sizes, flushes=flushes,
                read_peak=read_peak, write_peak=write_peak, uncompleted=sorted(pending))


def routes(work, kernel, kvm):
    """Keep writable, marked decoys present for every route, including errors."""
    from bench_kernel import digest
    from test_apps_stage import command
    from test_installer import wait
    import shutil
    work.mkdir(parents=True, exist_ok=False)
    evidence = dict(kernel=digest(kernel), kvm=kvm, initial={}, cases={})
    for name in ("ata", "nvme", "ahci", "sibling"):
        source = work / (name + ".img")
        create_data_image(source, 32)
        evidence["initial"][name] = digest(source)
    assert len(set(evidence["initial"].values())) == 4
    nv, ah = "nvme@00:04.0/2", "ahci@00:05.0/0"
    for case, route, wanted in (
        ("ahci", ah, "ahci"), ("ata", "ata", "ata"), ("nvme", nv, "nvme"),
        ("duplicate", f"{ah} disk={nv}", "ambiguous disk selection"),
        ("same", "ata disk=ata", "ambiguous disk selection"),
        ("unknown", "primary", "invalid disk selection"),
        ("empty", "", "invalid disk selection"),
        ("malformed", "nvme@00:04.0/+2", "invalid disk selection"),
        ("wrong-controller", "nvme@00:05.0/2", "selected function is not NVMe"),
        ("no-namespace", "nvme@00:04.0/1", "namespace not active"),
        ("wrong-port", "ahci@00:05.0/1", "invalid disk selection"),
        ("moved", "ahci@00:06.0/0", "SATA address changed"),
        ("several", ah, "Multiple ICH9 controllers"),
    ):
        d = work / case
        d.mkdir()
        disks = {name: d / (name + ".img") for name in evidence["initial"]}
        for disk in disks.values():
            shutil.copyfile(work / disk.name, disk)
        iso = image(d, kernel, f"disk={route} persist=local")
        args = ["-M", "pc", "-smp", "4", "-cpu", "host" if kvm else "max",
                "-accel", "kvm" if kvm else "tcg,thread=multi", "-no-shutdown",
                *nvme(disks["nvme"]), "-device", "ich9-ahci,addr=5,id=sata"]
        if case == "several":
            args += ["-device", "ich9-ahci,addr=6,id=extra"]
        for port, name in enumerate(("ahci", "sibling")):
            args += ["-drive", f"file={disks[name]},format=raw,if=none,id={name}",
                     "-device", f"ide-hd,bus=sata.{port},drive={name},serial={name}"]
        row = dict(route=route, media=digest(iso))
        with boot(iso, d, disks["ata"], args, boot_timeout=120) as vm:
            serial = (d / "serial").read_text()
            if wanted in disks:
                assert "boot count = 0x1" in serial, serial[-2300:]
                if case == "ahci":
                    pci = vm.cmd("query-pci")[0]["devices"]
                    dev = next(x for x in pci if x.get("qdev_id") == "sata")
                    bar = next(r["address"] for r in dev["regions"] if r["bar"] == 5)

                    def read(offset):
                        out = vm.cmd("human-monitor-command",
                                     **{"command-line": f"xp /1wx {bar + offset:#x}"})
                        return int(out.split(":")[1].strip(), 16)

                    implemented = read(12)
                    assert implemented & 3 == 3 and not implemented & ~63
                    ports = {}
                    for i in range(6):
                        if not implemented & (1 << i):
                            continue
                        regs = 0x100 + i * 0x80
                        ports[i] = {offset: read(regs + offset) for offset in (0x18, 0x34, 0x38)}
                        assert ports[i][0x18] & 0xc011 == (0xc011 if i == 0 else 0), ports
                        assert ports[i][0x34] == ports[i][0x38] == 0
                    row.update(ports=ports)
            else:
                assert wanted in serial and "persistent profile refused" in serial, serial[-2200:]
                assert "ext4 in RAM" in serial and "boot count" not in serial
            command(vm, "touch routed")
            command(vm, "put routed payload")
            command(vm, "sync /")
            command(vm, "cat routed", "\npayload\n")
            vm.cmd("system_powerdown")
            wait(d, "Shutting down Voryael", timeout=20)
            row["state"] = vm.wait_shutdown()
        row["serial"] = digest(d / "serial")
        row["after"] = {name: digest(path) for name, path in disks.items()}
        changed = [name for name, h in row["after"].items() if h != evidence["initial"][name]]
        assert changed == ([wanted] if wanted in disks else []), (route, changed)
        if changed:
            assert fixture_file(disks[wanted], "routed") == b"payload"
        evidence["cases"][case] = row
        (work / "routes.json").write_text(json.dumps(evidence, indent=2) + "\n")
        print("PASS:", case, "changed", changed, flush=True)


def usb_source(iso):
    return ["-drive", f"if=none,id=src,file={iso},media=cdrom,format=raw,readonly=on",
            "-device", "usb-storage,bus=x.0,port=1,drive=src,bootindex=1"]


def input_gate(work, kernel, kvm):
    """Drive the HID transfer ring through wrap while storage uses delayed IRQs."""
    work.mkdir(parents=True, exist_ok=False)
    iso = image(work, kernel, "")
    args = ["-M", "q35", "-smp", "4", "-m", "1024", "-cpu", "host" if kvm else "max",
            "-accel", "kvm" if kvm else "tcg,thread=multi",
            "-device", "qemu-xhci,addr=5,id=x", "-device", "usb-kbd,bus=x.0,id=kbd",
            "-drive", f"if=none,id=slow,file={iso},format=raw,readonly=on,throttling.bps-read=4096"]
    with boot(iso, work, None, args) as vm:
        await_log(work, "[xhci] running, MSI-X")
        await_log(work, "boot keyboard ready")
        vm.cmd("device_add", driver="usb-storage", drive="slow", bus="x.0", id="optical")
        await_log(work, "read-only USB storage ready")
        start = time.monotonic()
        # Send both edges explicitly. HMP sendkey replaces any previously
        # outstanding release timer; that would conflate host and guest loss.
        n = 0
        for i in range(12):
            token = "entry" + str(i) + "xyz"
            for key in ["e", "c", "h", "o", "spc", *token, "ret"]:
                for down in (True, False):
                    vm.cmd("input-send-event", events=[{"type": "key", "data": {
                        "key": {"type": "qcode", "data": key}, "down": down}}])
                    time.sleep(.018)
                    n += 1
            text = await_log(work, "\n" + token + "\n")
            assert text.count("\n" + token + "\n") == 1, text[-1500:]
        await_log(work, "ISO9660 KERNEL.BIN ELF read")
        elapsed = time.monotonic() - start
        vm.enter("devices")
        text = await_log(work, "waits/IRQs")
        assert "HID endpoint stopped" not in text and "unknown command" not in text
        reports = max(map(int, re.findall(r"\[xhci\] port=\d+ reports=(\d+)", text)))
        assert reports >= n > 255, (reports, n)
        m = re.search(r"waits/IRQs \d+/\d+ (\d+)/(\d+)", text)
        assert m and int(m[1]) and int(m[2]), text[-1800:]
        vm.cmd("device_del", id="kbd")
        vm.cmd("device_del", id="optical")
        await_log(work, "device removed", 2)
        vm.enter("echo detached")
        await_log(work, "\ndetached\n")
    evidence = {"kernel": hashlib.sha256(kernel.read_bytes()).hexdigest(), "kvm": kvm,
                "key_edges": n, "reports": reports, "elapsed_s": elapsed,
                "xhci_sleeps": int(m[1]), "xhci_wait_irqs": int(m[2])}
    (work / "evidence.json").write_text(json.dumps(evidence, indent=2) + "\n")
    print("PASS: HID ring wrap, concurrent delayed USB storage, detach and PS/2", evidence)


def verify(work, kernel, live_iso):
    target = "disk=nvme@00:04.0/2 persist=local"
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
        await_log(work, "persistent profile refused")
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
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--input", type=Path, help="run delayed USB and HID burst tests, retaining evidence here")
    group.add_argument("--routes", type=Path, help="check explicit disk routing on disposable writable media")
    parser.add_argument("--kvm", action="store_true", help="use KVM for --input or --routes")
    args = parser.parse_args()
    if args.routes:
        routes(args.routes.resolve(), args.kernel.resolve(), args.kvm)
    elif args.input:
        input_gate(args.input.resolve(), args.kernel.resolve(), args.kvm)
    else:
        with tempfile.TemporaryDirectory() as tmp:
            verify(Path(tmp), args.kernel.resolve(), args.live_iso.resolve())
