"""Verify Q35 DMA and hotplug with real emulated device transactions."""
import argparse
import json
from pathlib import Path
import re
import struct
from test_hardware import await_log, boot, create_data_image, image, nvme


def translations(vm, work, model, phase, required=(32, 40, 48)):
    """Inspect the live requester tables independently of driver counters."""
    address = 0x000ffffffffff000
    amd = model == "amd"
    tables, data, domains = set(), set(), {}
    path = work / phase
    path.mkdir()

    def reg(offset, size="g"):
        base = 0xfed80000 if amd else 0xfed90000
        out = vm.cmd("human-monitor-command", **{"command-line": f"xp /1{size}x {base + offset:#x}"})
        return int(out.split(":")[1].strip(), 16)

    def read(base, pages=1):
        assert base and base & ~address == 0 and base + pages * 4096 <= 1 << 30
        for i in range(base, base + pages * 4096, 4096):
            assert i not in tables, "unexpectedly shared IOMMU table"
            tables.add(i)
        p = path / f"{base:x}"
        vm.cmd("pmemsave", val=base, size=4096 * pages, filename=str(p))
        return struct.unpack(f"<{512 * pages}Q", p.read_bytes())

    def walk(table, depth, pages, iova=0):
        assert 1 <= depth <= 4
        for n, val in enumerate(read(table)):
            if val == 0:
                continue
            phys = val & address
            if amd:
                assert val & 1 and (val >> 61) & 3 == 3 and (val >> 9) & 7 == depth - 1
            else:
                assert val & 3 == 3 and not val & 128
            index = iova | n << (12 + 9 * (depth - 1))
            if depth > 1:
                walk(phys, depth - 1, pages, index)
            else:
                assert 0 < phys < 1 << 30 and phys == index and phys not in data
                pages.add(phys)
                data.add(phys)

    # Inspect the final tables of -no-shutdown guests without resuming
    # them or scheduling any new emulated device transactions.
    resume = vm.cmd("query-status")["running"]
    if resume:
        vm.cmd("stop")
    try:
        if amd:
            assert reg(0x18) & 0x1005 == 0x1005 and reg(0x2020) == 0x18
            assert reg(0x2000) == reg(0x2008) and reg(0x2018) == 0
            main = reg(0)
            assert main & 511 == 511
            devices = read(main & address, 512)
            for offset in (8, 16):
                read(reg(offset) & address)
            for i in range(0, len(devices), 4):
                desc, number, third, fourth = devices[i:i + 4]
                assert third == fourth == 0
                if desc == 1:  # V=1 TV=0: even absent BDFs must deny DMA
                    assert number == 0
                    continue
                assert desc & 3 == 3 and (desc >> 61) & 3 == 3 and number > 0 and i < 1024
                domains[i // 4] = (number, desc & address, (desc >> 9) & 7)
        else:
            assert reg(0x18) >> 63 and reg(0x34, "w") == 0
            root = read(reg(0x20) & address)
            assert root[0] & 1 and not any(root[1:])
            contexts = read(root[0] & address)
            for i in range(0, len(contexts), 2):
                desc, high = contexts[i:i + 2]
                if desc == high == 0:
                    continue
                assert desc & 15 == 1 and high >> 8
                domains[i // 2] = (high >> 8, desc & address, 2 + (high & 7))
        assert set(required) <= set(domains), domains
        assert len({d for d, _, _ in domains.values()}) == len(domains)
        controller_frames = len(tables)
        result = {}
        for dev, (_, root, levels) in domains.items():
            pages = set()
            walk(root, levels, pages)
            result[dev] = pages
        assert not data & tables
        assert all(result.values())
        summary = {"tables": len(tables) - controller_frames,
                   "ids": {dev: item[0] for dev, item in domains.items()}}
        (path / "domains.json").write_text(json.dumps(summary, indent=2) + "\n")
        (path / "grants.json").write_text(json.dumps({dev: sorted(pages) for dev, pages in result.items()},
                                                    indent=2) + "\n")
        return result
    finally:
        if resume:
            vm.cmd("cont")


def uhci(kernel, work, model, kvm):
    """Direct root ports only. A second unowned controller gets no domain."""
    import socket
    import tempfile
    import time
    from bench_kernel import digest
    from test_apps_stage import command
    from test_installer import wait
    from test_kernel_platform import media_config
    from test_pci import config, ecam
    work.mkdir(parents=True, exist_ok=False)
    evidence = dict(kernel=digest(kernel), kvm=kvm, model=model, cases={})
    for mode in ("hotplug", "quarantine", "uefi"):
        d = work / mode
        d.mkdir()
        translated = mode != "uefi"
        iso, fw, media = media_config(kernel, d, "", not translated, kvm)
        first, other = ("piix3", "piix4") if model == "intel" else ("piix4", "piix3")
        args = ["-M", "q35", "-smp", "4", "-m", "512", "-cpu", "host" if kvm else "max",
                "-accel", "kvm" if kvm else "tcg,thread=multi", "-no-shutdown", *fw,
                "-device", f"{first}-usb-uhci,addr=5,id=u", "-device", f"{other}-usb-uhci,addr=6,id=b",
                "-device", "usb-kbd,bus=u.0,id=kbd,port=1", "-device", "usb-mouse,bus=u.0,id=mouse,port=2"]
        if translated:
            args += ["-device", model + "-iommu,intremap=off"]
        row = dict(media=digest(iso), controller=first, reports=[])
        with tempfile.TemporaryDirectory() as tmp:
            path = str(Path(tmp) / "qtest")
            args += ["-qtest", f"unix:{path},server=on,wait=off", "-qtest-log", str(d / "qtest.log")]
            with boot(iso, d, None, args, boot_media=media, boot_timeout=150) as vm:
                serial = d / "serial"
                text = serial.read_text()
                assert text.count("UHCI controller running") == text.count("extra UHCI controller ignored") == 1
                assert "[usb] HID keyboard ready" in text and "[usb] HID mouse ready" in text, text[-2500:]
                layout = re.search(r"UHCI io=(0x\w+) schedule=(0x\w+) bytes=8192", text)
                base = ecam(vm)
                ports, frames = (int(x, 16) for x in layout.groups())
                row.update(ports=ports, frames=frames)
                assert 0 < frames <= (1 << 32) - 8192 and frames % 4096 == 0
                assert config(vm, base, 5, 0x20) == ports | 1
                assert config(vm, base, 5, 4) & 5 == 5
                grants = {40: {frames, frames + 4096}}
                if translated:
                    assert config(vm, base, 6, 4) & 4 == 0
                    assert translations(vm, d, model, "ready", (40,)) == grants
                # The frame list must consist solely of horizontal links to
                # our control queue, including after a complete frame wrap.
                frame_list = d / "frame-list"
                vm.cmd("pmemsave", val=frames, size=4096, filename=str(frame_list))
                assert set(struct.unpack("<1024I", frame_list.read_bytes())) == {frames + 4096 | 2}

                def inputs(i):
                    mouse = next(m for m in vm.cmd("query-mice") if not m["absolute"] and "HID" in m["name"])
                    if not mouse["current"]:
                        vm.hmp(f"mouse_set {mouse['index']}")
                    x, y = 357 + i * 5, 463 - i * 9
                    vm.move(x, y)
                    command(vm, "pointer", f"pointer: {x},{y}\n")
                    vm.keys("caps_lock", "caps_lock")
                    command(vm, f"echo attached{i}", f"\nattached{i}\n")
                    text = command(vm, "devices", "00:05.0 UHCI master=true starts=1")
                    assert "00:06.0 UHCI master=false starts=0" in text
                    reports = {int(k): int(n) for k, n in re.findall(r"\[usb\] port=(\d+) reports=(\d+)", text)}
                    assert reports[0] >= 16 and reports[1] >= 3, reports
                    row["reports"].append(reports)
                    if translated:
                        assert ("FSTS=0x0 " if model == "intel" else "status=0x18 events=0 ") in text

                inputs(0)
                if mode == "hotplug":
                    for i in range(1, 5):
                        vm.cmd("device_del", id="mouse")
                        wait(d, "device removed from port 1", i)
                        command(vm, "echo keyboard", "\nkeyboard\n")
                        vm.cmd("device_del", id="kbd")
                        wait(d, "device removed from port 0", i)
                        command(vm, "echo fallback", "\nfallback\n")
                        if i == 1:
                            # Inspect PORTSC through QEMU independently of the
                            # guest logs. Rejected devices must stop answering
                            # at addresses the other port is about to reuse.
                            with socket.socket(socket.AF_UNIX) as q:
                                q.settimeout(4)
                                q.connect(path)
                                with q.makefile("rb") as replies:
                                    def port_state(index, mask, expected):
                                        deadline = time.monotonic() + 5
                                        while True:
                                            q.sendall(f"inw {ports + 16 + 2 * index:#x}\n".encode())
                                            ok, value = replies.readline().split()
                                            assert ok == b"OK"
                                            status = int(value, 16)
                                            if status & mask == expected:
                                                return status
                                            assert time.monotonic() < deadline, (index, hex(status))
                                            time.sleep(.002)

                                    vm.cmd("device_add", driver="usb-hub", bus="u.0", port="1", id="hub")
                                    wait(d, "[usb] hub ignored", timeout=10)
                                    row["hub"] = port_state(0, 0x20f, 1)
                                    vm.cmd("device_add", driver="usb-tablet", bus="u.0", port="2", id="tablet")
                                    wait(d, "no supported HID keyboard or mouse", timeout=10)
                                    row["tablet"] = port_state(1, 0x20f, 1)
                                    vm.cmd("device_del", id="hub")
                                    vm.cmd("device_del", id="tablet")
                                    port_state(0, 0x20f, 0)
                                    port_state(1, 0x20f, 0)
                                    vm.cmd("device_add", driver="usb-mouse", bus="u.0", port="1", id="transient")
                                    row["reset"] = port_state(0, 0x201, 0x201)
                                    vm.cmd("device_del", id="transient")
                                    vm.cmd("device_add", driver="usb-kbd", bus="u.0", port="1", id="kbd")
                                    wait(d, "[usb] port 0 did not enumerate", timeout=10)
                                    wait(d, "[usb] HID keyboard ready", i + 1, timeout=10)
                                    row["replacement"] = port_state(0, 0x20f, 5)
                                    assert serial.read_text().count("[usb] HID mouse ready") == 1
                        else:
                            vm.cmd("device_add", driver="usb-kbd", bus="u.0", port="1", id="kbd")
                        wait(d, "[usb] HID keyboard ready", i + 1)
                        vm.cmd("device_add", driver="usb-mouse", bus="u.0", port="2", id="mouse")
                        wait(d, "[usb] HID mouse ready", i + 1)
                        inputs(i)
                    assert translations(vm, d, model, "reconnected", (40,)) == grants
                if mode == "quarantine":
                    vm.cmd("device_del", id="kbd")
                    wait(d, "device removed from port 0")
                    # Suppress only the PCI I/O decoder in this QEMU guest:
                    # the kernel can drain PCI but cannot prove HCHalted.
                    with socket.socket(socket.AF_UNIX) as q:
                        q.settimeout(4)
                        q.connect(path)
                        address = base + (5 << 15) + 4
                        word = config(vm, base, 5, 4) & 0xffff
                        q.sendall(f"writew {address:#x} {word & ~1:#x}\n".encode())
                        assert q.recv(3, socket.MSG_WAITALL) == b"OK\n"
                    wait(d, "UHCI stop uncertain; DMA retained")
                    assert config(vm, base, 5, 4) & 5 == 0
                    command(vm, "suspend", "UHCI DMA ownership uncertain")
                    assert translations(vm, d, model, "retained", (40,)) == grants
                command(vm, "kstats", "stalls=0")
                vm.shot().save(d / "terminal.png")
                vm.cmd("system_powerdown")
                wait(d, "Shutting down Voryael")
                row["state"] = vm.wait_shutdown()
                assert config(vm, base, 5, 4) & 4 == 0
                if translated:
                    expected = grants if mode == "quarantine" else {}
                    assert translations(vm, d, model, "shutdown", ()) == expected
                text = serial.read_text()
                assert text.count("UHCI stopped, DMA retired") == int(mode != "quarantine")
                assert "control transfer failed" not in text and "transfer error status" not in text
        row["hashes"] = {str(f.relative_to(d)): digest(f) for f in d.rglob("*")
                         if f.is_file() and (f.suffix in (".png", ".json") or f.name in ("qtest.log", "serial", "frame-list"))}
        evidence["cases"][mode] = row
        (work / "uhci.json").write_text(json.dumps(evidence, indent=2) + "\n")
        print("PASS:", model, mode, first, "reports", row["reports"], "shutdown", flush=True)


def retire(kernel, work, model, kvm):
    """Audit the final DMA tree before QEMU can reset any controller.

    QEMU's reboot=shutdown action pauses at the guest reset request. Real
    two-boot cycles are checked separately by test_kernel_platform --power.
    """
    import socket
    import tempfile
    from bench_kernel import digest
    from test_apps_stage import command, type_line
    from test_desktop_polish import fixture_file
    from test_installer import wait
    from test_kernel_platform import media_config
    from test_pci import config, ecam
    work.mkdir(parents=True, exist_ok=False)
    evidence = dict(kernel=digest(kernel), kvm=kvm, model=model, cases={})
    faults = {"xhci-fault": 40, "nvme-fault": 32, "ahci-fault": 250,
              "ethernet-fault": 48, "touch-fault": 64, "gpu-fault": 56}
    for mode in ("nvme", "ahci", "restart", *faults):
        d = work / mode
        d.mkdir()
        disk = d / "data.img"
        create_data_image(disk, 32)
        sata = mode.startswith("ahci")
        route = "ahci@00:1f.2/0" if sata else "nvme@00:04.0/2"
        storage = 250 if sata else 32
        failed = faults.get(mode)
        iso, fw, media = media_config(kernel, d, f"disk={route} persist=local", False, kvm)
        args = ["-M", "q35", "-smp", "4", "-m", "512", "-cpu", "host" if kvm else "max",
                "-accel", "kvm" if kvm else "tcg,thread=multi", *fw,
                "-action", "reboot=shutdown,shutdown=pause", "-device", model + "-iommu,intremap=off",
                "-device", "qemu-xhci,addr=5,id=x", "-device", "usb-kbd,bus=x.0,id=kbd",
                "-netdev", "user,id=n,restrict=on", "-device", "e1000e,addr=6,netdev=n,romfile=",
                "-device", "virtio-gpu-pci,addr=7,iommu_platform=on,xres=1280,yres=960",
                "-device", "virtio-multitouch-pci,addr=8,iommu_platform=on"]
        args += ["-drive", f"file={disk},format=raw,if=ide,index=0"] if sata else nvme(disk)
        row = dict(media=digest(iso), initial=digest(disk), route=route, fault=failed)
        with tempfile.TemporaryDirectory() as tmp:
            path = str(Path(tmp) / "qtest")
            options = [*args, "-qtest", f"unix:{path},server=on,wait=off", "-qtest-log", str(d / "qtest.log")]
            with boot(iso, d, None, options, boot_media=media, boot_timeout=120) as vm:
                serial = d / "serial"
                text = serial.read_text()
                assert "boot count = 0x1" in text and "boot keyboard ready" in text, text[-1800:]
                wait(d, "DHCP lease acquired", timeout=15)
                command(vm, "touch retired")
                command(vm, "put retired durable")
                command(vm, "sync /")
                command(vm, "cat retired", "\ndurable\n")
                if mode == "nvme":
                    # Preserve a foreign file at the preference path. Timed
                    # compositor work cannot retry or discard the failed edit.
                    command(vm, "touch voryael.prefs")
                    command(vm, "put voryael.prefs foreign")
                    command(vm, "display 1024x768", "[wm] preferences save failed")
                    refused = command(vm, "suspend", "suspend: preferences save failed")
                    assert "DMA retired" not in refused
                    command(vm, "cat voryael.prefs", "\nforeign\n")
                    assert serial.read_text().count("[wm] preferences save failed") == 2
                    command(vm, "rm voryael.prefs")
                command(vm, "gpu extend", "VirtIO desktop")
                command(vm, "ping 10.0.2.2", "Reply from 10.0.2.2")
                command(vm, "kstats", "stalls=0")
                base = ecam(vm)
                expected = {storage: 2 if sata else 20, 40: 11, 48: 130, 56: 1203, 64: 2}

                def commands():
                    return {dev: config(vm, base, dev >> 3, 4, dev & 7) & 0xffff for dev in expected}

                original = translations(vm, d, model, "ready", expected)
                row["ready"] = {dev: len(pages) for dev, pages in original.items()}
                assert row["ready"] == expected, row["ready"]
                row["active"] = commands()
                assert all(word & 6 == 6 for word in row["active"].values()), row["active"]
                if failed is not None:
                    # Disable only the register decoder. The engine is now
                    # inaccessible but the original function can still fence
                    # PCI transactions. No previous mapping may be recycled.
                    address = base + (failed << 12) + 4
                    word = row["active"][failed] & ~2
                    with socket.socket(socket.AF_UNIX) as q:
                        q.settimeout(4)
                        q.connect(path)
                        q.sendall(f"writew {address:#x} {word:#x}\n".encode())
                        assert q.recv(3, socket.MSG_WAITALL) == b"OK\n"
                    if failed == storage:
                        # Exercise the live mount before shutdown. A failed
                        # operation must not escape to a replacement disk.
                        before_fault = digest(disk)
                        text = command(vm, "put retired lost")
                        assert "put: " in text, text[-800:]
                        error = "SATA" if sata else "NVMe"
                        command(vm, "suspend", f"{error} DMA ownership uncertain")
                        assert commands()[failed] & 6 == 0
                        assert translations(vm, d, model, "refused", expected) == original
                        assert digest(disk) == before_fault
                    elif failed == 40:
                        wait(d, "[xhci] stop uncertain; DMA retained")
                        vm.cmd("device_del", id="kbd")
                        command(vm, "suspend", "xHCI DMA ownership uncertain")
                        assert commands()[40] & 6 == 0
                        assert translations(vm, d, model, "refused", expected) == original
                if mode == "restart":
                    type_line(vm, "restart")
                    wait(d, "Restarting Voryael", timeout=25)
                else:
                    if failed is None:
                        type_line(vm, "shutdown")
                    else:
                        vm.cmd("system_powerdown")
                    wait(d, "Shutting down Voryael", timeout=25)
                row["state"] = vm.wait_shutdown()
                row["stopped"] = commands()
                assert all(word & 4 == 0 for word in row["stopped"].values()), row["stopped"]
                final = translations(vm, d, model, "shutdown", ())
                assert final == ({} if failed is None else {failed: original[failed]}), final.keys()
                text = serial.read_text()
                for dev, driver in ((storage, "ahci" if sata else "nvme"), (40, "xhci")):
                    message = "stop uncertain; DMA retained" if dev == failed else "stopped, DMA retired"
                    assert text.count(f"[{driver}] {message}") == 1, text[-1600:]
                if failed != storage:
                    assert "unmount / failed" not in text and "shutdown flush failed" not in text
                    if not sata:
                        assert "[nvme] flushed and shut down" in text
                assert text.count("DMA retained") == int(failed is not None)
        row["disk_after_stop"] = digest(disk)
        assert fixture_file(disk, "retired") == b"durable"
        if mode == "nvme":
            assert fixture_file(disk, "voryael.prefs")[:2] == b"ZP"
        recovery = d / "recovery"
        recovery.mkdir()
        with boot(iso, recovery, None, args, boot_media=media, boot_timeout=120) as vm:
            assert "boot count = 0x2" in (recovery / "serial").read_text()
            command(vm, "cat retired", "\ndurable\n")
            command(vm, "fscheck /", "ext4 checked: verify: 0 errors, 0 warnings")
            vm.cmd("system_powerdown")
            wait(recovery, "Shutting down Voryael", timeout=25)
            vm.wait_shutdown()
            assert translations(vm, recovery, model, "shutdown", ()) == {}
        row.update(disk_after_recovery=digest(disk),
                   hashes={str(f.relative_to(d)): digest(f) for f in d.rglob("*")
                           if f.is_file() and (f.suffix == ".json" or f.name in ("qtest.log", "serial"))})
        evidence["cases"][mode] = row
        (work / "retire.json").write_text(json.dumps(evidence, indent=2) + "\n")
        print("PASS:", model, mode, "retained", list(final), "cold ext4 recovery", flush=True)


def stream(kernel, work, model, kvm):
    """Write through the async profile API, time out an in-flight replacement,
    and read the original bytes on a cold boot. Use only new regular files.
    """
    import subprocess
    from bench_kernel import digest
    from test_apps_stage import command
    from test_desktop_polish import fixture_file
    from test_hardware import nvme_trace, audit_nvme
    from test_installer import wait
    from test_native_run import ROOT, native_media
    from test_pci import config, ecam
    work.mkdir(parents=True, exist_ok=False)
    expected = bytes((i * 13 + (i >> 9) * 7 + 19) & 255 for i in range(65536 - 29))
    evidence = dict(kernel=digest(kernel), kvm=kvm, model=model, cases={})
    for name in ("normal", "fault"):
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-DSTREAM",
                        *(["-DSTREAM_FAIL"] if name == "fault" else []),
                        "-I", ROOT / "userland/include", ROOT / "tools/fixtures/kernel_aio.c",
                        "-o", work / name], check=True)
        evidence[name] = digest(work / name)
    # AMD-Vi also needs a 2 MiB device table. Match available memory for
    # desktop comparisons and keep the smaller recovery-console case.
    cases = [(256, 8), (48, 2)]
    if model == "amd":
        cases.append((50, 2))
    for memory, width in cases:
        stage = work / str(memory)
        stage.mkdir()
        disk = stage / "data.img"
        create_data_image(disk, 32)
        # A nonuniform tail makes a swapped PRP, short copy or overrun visible.
        sentinel = b"".join(i.to_bytes(4, "little") * 128 for i in range(524))
        with disk.open("r+b") as f:
            assert f.seek(-len(sentinel), 2) >= (18 << 20)
            f.write(sentinel)
        for count, phase in enumerate(("write", "fault", "read"), 1):
            d = stage / phase
            d.mkdir()
            failed = phase == "fault"
            app = work / ("fault" if failed else "normal")
            iso = native_media(d, [("program", app)], "coretest zenapp",
                               "zenapp-profile disk=nvme@00:04.0/2 persist=local", kernel)
            args = ["-M", "q35", "-smp", "4", "-m", str(memory), "-cpu", "host" if kvm else "max",
                    "-accel", "kvm" if kvm else "tcg,thread=multi", "-no-shutdown", "-no-reboot",
                    "-device", model + "-iommu,intremap=off", *nvme(disk), *nvme_trace(d)]
            row = dict(media=digest(iso), initial=digest(disk))
            prompt = b"ready for write timeout" if failed else b"voryael> "
            with boot(iso, d, None, args, prompt=prompt, boot_timeout=120, open_terminal=False) as vm:
                base = ecam(vm)
                if failed:
                    def throttle(bps):
                        vm.cmd("block_set_io_throttle", device="data", bps=0, bps_rd=0, bps_wr=bps,
                               iops=0, iops_rd=0, iops_wr=0)
                    throttle(64)
                    try:
                        wait(d, "voryael> ", timeout=25)
                    finally:
                        throttle(0)
                text = (d / "serial").read_text()
                assert f"boot count = 0x{count}" in text and "[runelf] status=0\n" in text, text[-1800:]
                frames = re.search(r"native frames before=(\d+) after=(\d+)", text)
                assert frames and frames[1] == frames[2], text[-1800:]
                recovery = model == "amd" and memory == 48
                assert ("Desktop buffers unavailable. Using the recovery console." in text) == recovery
                assert ("[wm] compositor 1280x800" in text) != recovery
                row["frames"] = int(frames[1])
                grants = translations(vm, d, model, "active", (32,))
                assert set(grants) == {32} and len(grants[32]) == 4 + 2 * width
                assert bool(config(vm, base, 4, 4) & 4) != failed
                if failed:
                    assert "[nvme] offline: controller timeout" in text
                    assert "async replacement failed exactly once" in text
                else:
                    assert ("async data survived cold boot" if phase == "read" else "CPU affinity passed") in text
                    if phase == "write" and not recovery:
                        from PIL import Image, ImageChops, ImageOps, ImageStat
                        assert "could not render built-in wallpaper" not in text
                        frame = vm.shot()
                        frame.save(d / "desktop.png")
                        with Image.open(ROOT / "kernel/src/wm/wallpapers/lone-pine.jpg") as source:
                            ref = ImageOps.fit(source, frame.size, method=Image.Resampling.BILINEAR)
                        diff = ImageChops.difference(frame, ref).crop((0, 0, frame.width, frame.height - 92))
                        row["wallpaper_error"] = ImageStat.Stat(diff).mean
                        assert max(row["wallpaper_error"]) < 3, row
                    if not recovery:
                        vm.keys("meta_l-ret")
                    elif phase == "write":
                        vm.shot().save(d / "recovery.png")
                    command(vm, "nvmecheck", f"[nvme] queued sectors=523 peak={width}")
                    assert "[nvme] indexed reads verified" in (d / "serial").read_text()
                    command(vm, "fscheck /", "ext4 checked: verify: 0 errors, 0 warnings")
                vm.cmd("system_powerdown")
                wait(d, "Shutting down Voryael", timeout=25)
                vm.wait_shutdown(15)
                assert config(vm, base, 4, 4) & 4 == 0
                final = translations(vm, d, model, "shutdown", ())
                assert final in ({}, grants) and (failed or not final)
                row["retained"] = len(final.get(32, ()))
                stopped = (d / "serial").read_text()
                assert ("[nvme] stop uncertain; DMA retained" if final else
                        "[nvme] stopped, DMA retired") in stopped, stopped[-1800:]
            stats = audit_nvme(d, width, failed)
            if phase != "read":
                assert stats["write_peak"] == width, stats
            if not failed:
                assert stats["read_peak"] == width, stats
            assert fixture_file(disk, "BrowserData/ordered") == expected
            with disk.open("rb") as f:
                f.seek(-len(sentinel), 2)
                assert f.read() == sentinel
            row.update(stats=stats, final=digest(disk), serial=digest(d / "serial"), trace=digest(d / "trace"))
            evidence["cases"][f"{memory}-{phase}"] = row
            (work / "stream.json").write_text(json.dumps(evidence, indent=2) + "\n")
            print("PASS:", model, memory, phase, "SQ wraps", stats["wraps"], "peak writes",
                  stats["write_peak"], "retained", row["retained"], flush=True)


def verify(kernel, work, model, extended=False):
    work.mkdir(parents=True, exist_ok=False)
    iso = image(work, kernel, "disk=nvme@00:04.0/2")
    disk = work / "data.img"
    create_data_image(disk, 32)
    # Distinguish every sector in the queued read, including the final
    # short PRP2. These sectors are past the disposable ext4 partition.
    pattern = b"".join(i.to_bytes(4, "little") * 128 for i in range(1, 524))
    with disk.open("r+b") as image_file:
        assert image_file.seek(-len(pattern), 2) >= (18 << 20)
        image_file.write(pattern)
    devices = ["-M", "q35", "-cpu", "max", "-smp", "4", "-m", "1024",
               "-device", model + "-iommu,intremap=off",
               *nvme(disk), "-device", "qemu-xhci,addr=5,id=x",
               "-device", "usb-kbd,bus=x.0,id=kbd",
               "-netdev", "user,id=n0", "-device", "e1000e,netdev=n0,addr=6"]
    with boot(iso, work, None, devices) as vm:
        vm.enter("nvmecheck")
        await_log(work, "[nvme] queued sectors=523 peak=8")
        await_log(work, "[nvme] indexed reads verified")
        await_log(work, "[nvme] concurrent PRP reads verified")
        await_log(work, "NVMe range and boundary reads passed")
        kind = "AMD-Vi" if model == "amd" else "VT-d"
        await_log(work, f"{kind} translation active")
        await_log(work, "boot keyboard ready")
        before = translations(vm, work, model, "attached")
        assert len(before[32]) == 20
        vm.cmd("device_del", id="kbd")
        await_log(work, "device removed")
        after = translations(vm, work, model, "detached")
        assert len(before[40] - after[40]) >= 6 and not after[40] - before[40]
        assert before[32] == after[32] and before[48] == after[48]
        if extended:
            # At least 144 grants/revocations: exercise command-ring wrap.
            for i in range(12):
                vm.cmd("device_add", driver="usb-kbd", bus="x.0", id="kbd")
                await_log(work, "boot keyboard ready", i + 2)
                vm.cmd("device_del", id="kbd")
                await_log(work, "device removed", i + 2)
            assert translations(vm, work, model, "reattached") == after
        vm.enter("net")
        await_log(work, "ip: 10.0.2.")
        vm.enter("devices")
        text = await_log(work, "IRQs NVMe/xHCI=")
        assert "[e1000e] RX MSI" in text and "Ethernet master=true starts=1 vector=Some(83)" in text
        irq = re.search(r"IRQs NVMe/xHCI=(\d+) (\d+) \d+ (\d+) waits/IRQs (\d+)/(\d+)", text)
        assert irq and all(int(v) > 0 for v in irq.groups()), text[-1600:]
        print("NVMe/xHCI/Ethernet interrupts, NVMe sleeps and armed IRQ deliveries:", irq.groups())
        suffix = r"FSTS=(\w+)" if model == "intel" else r"status=(\w+) events=(\d+) completed=(\d+)"
        stats = re.search(kind + r" domains=(\d+) pages=(\d+) revoked=(\d+) " + suffix, text)
        assert stats and int(stats[1]) >= 3 and int(stats[2]) > 6 and int(stats[3]) >= 6, text[-1800:]
        assert int(stats[1]) == len(after) and int(stats[2]) == sum(map(len, after.values()))
        if model == "intel":
            assert int(stats[4], 16) == 0, stats[0]
        else:
            assert int(stats[4], 16) == 0x18 and int(stats[5]) == 0 and int(stats[6]) > 6, stats[0]
            assert not extended or int(stats[6]) > 128
        print(stats[0])
        print("PASS:", model, "NVMe PRP, xHCI detach and Ethernet")
    with disk.open("rb") as image_file:
        image_file.seek(-len(pattern), 2)
        assert image_file.read() == pattern
    if extended:
        for case, extra in (
            ("bridge", ["-device", "pcie-root-port,id=rp1"]),
            ("virtio", ["-netdev", "user,id=n0", "-device",
                        "virtio-net-pci,netdev=n0,vectors=4,disable-legacy=on,iommu_platform=on"]),
            ("bypass", ["-netdev", "user,id=n0", "-device",
                        "virtio-net-pci,netdev=n0,vectors=4,iommu_platform=off"]),
            ("display-bypass", ["-device", "virtio-gpu-pci,addr=7,iommu_platform=off",
                                "-device", "virtio-multitouch-pci,addr=8,iommu_platform=off"]),
        ):
            trial = work / case
            trial.mkdir()
            with boot(iso, trial, None, [*devices[:10], *extra]) as vm:
                if case == "display-bypass":
                    from test_apps_stage import command
                    command(vm, "gpu extend", "ACCESS_PLATFORM required")
                vm.enter("devices")
                text = await_log(trial, "waits/IRQs")
                if case == "bridge":
                    assert "no OS DMA isolation" in text and "translation active" not in text, text[-1800:]
                elif case == "virtio":
                    assert f"{kind} translation active" in text and "RX MSI-X" in text, text[-1800:]
                    assert "VirtIO master=true" in text, text[-1800:]
                    await_log(trial, "DHCP lease acquired")
                elif case == "display-bypass":
                    from test_pci import config, ecam
                    assert f"{kind} translation active" in text
                    assert "[touch] VirtIO ACCESS_PLATFORM required" in text
                    assert text.count("VirtIO master=false starts=0") == 2
                    base = ecam(vm)
                    assert all(config(vm, base, slot, 4) & 4 == 0 for slot in (7, 8))
                    assert translations(vm, trial, model, "empty", ()) == {}
                else:
                    assert f"{kind} translation active" in text and "ACCESS_PLATFORM required" in text
                    assert "VirtIO master=false" in text and "virtio-net registered" not in text, text[-1800:]
                print("PASS:", kind, case)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--extended", action="store_true")
    group.add_argument("--uhci", action="store_true", help="test UHCI handoff, hotplug and shutdown")
    group.add_argument("--retire", action="store_true", help="inspect shutdown, restart and uncertain DMA ownership")
    group.add_argument("--stream", action="store_true", help="trace NVMe queues, timeouts and cold readback")
    parser.add_argument("--kvm", action="store_true", help="accelerate --uhci, --stream or --retire")
    parser.add_argument("--models", nargs="+", choices=("amd", "intel"), default=("intel", "amd"))
    args = parser.parse_args()
    if args.kvm and not (args.uhci or args.retire or args.stream):
        parser.error("--kvm requires --uhci, --stream or --retire")
    for model in args.models:
        if args.stream:
            stream(args.kernel.resolve(), args.work.resolve() / model, model, args.kvm)
        elif args.retire:
            retire(args.kernel.resolve(), args.work.resolve() / model, model, args.kvm)
        elif args.uhci:
            uhci(args.kernel.resolve(), args.work.resolve() / model, model, args.kvm)
        else:
            verify(args.kernel.resolve(), args.work.resolve() / model, model, args.extended)
