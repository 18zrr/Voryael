"""Verify S0 suspend, wake, authenticated restoration and DMA ownership on QEMU."""
import argparse
import json
from pathlib import Path
import re
import socket
import tempfile
import time

from bench_kernel import digest
from data_image import create_data_image
from qemu_cpu import CpuTime
from test_apps_stage import command, type_line
from test_desktop_polish import boot, installed_drive
from test_graphics_stage import head
from test_hardware import nvme as nvme_drive
from test_installer import FIRST_PASSWORD, SECOND_PASSWORD, wait
from test_iommu import translations
from test_kernel_platform import media_config
from test_pci import config, ecam
from test_pulsar import swipe


def memory(vm):
    log = command(vm, "kstats", "stalls=0")
    values = {k: int(v) for k, v in re.findall(r"(free_frames|heap_live|committed|ticks|ns)=(\d+)", log)}
    assert len(values) == 5, log
    return values


def faults(kernel, work, kvm, model):
    """Inject failures into QEMU controllers, using only private disposable media."""
    work.mkdir(parents=True, exist_ok=False)
    evidence = dict(kernel=digest(kernel), kvm=kvm, model=model, cases={})
    for name in ("sync", "network", "touch", "display", "replacement"):
        d = work / name
        d.mkdir()
        disk = d / "data.img"
        create_data_image(disk, 32)
        iso, args, media = media_config(kernel, d, "disk=nvme@00:04.0/2 persist=local", False, kvm)
        args += ["-no-shutdown", "-m", "512", "-smp", "4", "-M", "q35", "-cpu", "host" if kvm else "max",
                 "-accel", "kvm" if kvm else "tcg,thread=multi", "-device", model + "-iommu,intremap=off",
                 *nvme_drive(disk), "-device", "virtio-gpu-pci,id=gpu,addr=7,iommu_platform=on,xres=1280,yres=960",
                 "-device", "virtio-multitouch-pci,id=touch,addr=8,iommu_platform=on"]
        for i in range(2):
            args += ["-netdev", f"user,id=n{i},net=10.0.{i+2}.0/24,restrict=on",
                     "-device", f"e1000,id=nic{i},addr={i+5},netdev=n{i},romfile=," + f"mac=52:54:00:12:34:0{i+1}"]
        row = dict(media=digest(iso), initial=digest(disk))
        with tempfile.TemporaryDirectory() as tmp:
            path = str(Path(tmp) / "qtest")
            options = [*args, "-qtest", f"unix:{path},server=on,wait=off", "-qtest-log", str(d / "qtest.log")]
            with boot(iso, d, None, options, boot_media=media, boot_timeout=120) as vm, socket.socket(socket.AF_UNIX) as q:
                wait(d, "DHCP lease acquired", 2, timeout=20)
                command(vm, "touch suspended")
                command(vm, "put suspended original")
                command(vm, "cat suspended", "\noriginal\n")
                command(vm, "gpu extend", "VirtIO desktop")
                command(vm, "gpu status", "GPU head 0 1280x960")
                q.settimeout(4)
                q.connect(path)
                base = ecam(vm)

                def change(slot, offset, value, short=False):
                    op, mask = ("writew", 65535) if short else ("writel", 0xffffffff)
                    address = base + (slot << 15) + offset
                    q.sendall(f"{op} {address:#x} {value:#x}\n".encode())
                    assert q.recv(3, socket.MSG_WAITALL) == b"OK\n"
                    assert config(vm, base, slot, offset) & mask == value

                def inspect(phase, required):
                    grants = translations(vm, d, model, phase, required)
                    assert set(grants) == set(required)
                    for dev, size in ((40, 130), (48, 130), (56, 1203), (64, 2)):
                        if dev in grants:
                            assert len(grants[dev]) == size, (dev, len(grants[dev]))
                    row[phase] = {k: len(v) for k, v in grants.items()}
                    return grants

                all_devices = {32, 40, 48, 56, 64}
                original = inspect("ready", all_devices)
                serial = d / "serial"
                if name == "sync":
                    # Suppress bus mastering on this disposable NVMe function
                    # immediately before the filesystem issues its barrier.
                    old = config(vm, base, 4, 4) & 0xffff
                    assert old & 4
                    change(4, 4, old & ~4, True)
                    text = command(vm, "suspend", "suspend: filesystem sync failed")
                    assert "[nvme] offline:" in text and "DMA retired" not in text
                    assert inspect("failed", all_devices) == original
                    command(vm, "gpu status", "GPU head 0 1280x960")
                else:
                    replacement = name == "replacement"
                    if replacement:
                        type_line(vm, "suspend")
                        wait(d, "[power] suspend-to-idle", timeout=15)
                        assert inspect("asleep", {32})[32] == original[32]
                        assert vm.shot().getbbox() is None
                        inactive_head(vm, "asleep-head")
                    # BAR1 is unused by our driver: legacy I/O on E1000 and
                    # MSI-X on the polled VirtIO queues. Never disturb the
                    # active descriptor or doorbell window.
                    slots = (6, 7, 8) if replacement else ({"network": 6, "touch": 8, "display": 7}[name],)
                    previous = {}
                    for slot in slots:
                        previous[slot] = config(vm, base, slot, 0x14)
                        assert previous[slot] > 1 and previous[slot] & 1 == (slot == 6)
                        change(slot, 0x14, previous[slot] & 1)
                    if replacement:
                        vm.keys("esc")
                        wait(d, "[power] resumed S0; Ethernet failures=1", timeout=20)
                        wait(d, "DHCP lease acquired", 3, timeout=20)
                        text = serial.read_text()
                        for label in ("[net] 1 resume: Ethernet function changed",
                                      "touch unavailable: touch endpoint unavailable",
                                      "firmware display: VirtIO endpoint changed"):
                            assert label in text, text[-1800:]
                        assert inspect("degraded", {32, 40})[32] == original[32]
                        assert all(config(vm, base, s, 4) & 4 == 0 for s in slots)
                        inactive_head(vm, "changed-head")
                    else:
                        error = {"network": "Ethernet function changed before reset",
                                 "touch": "touch DMA ownership uncertain",
                                 "display": "scanout retirement unconfirmed"}[name]
                        text = command(vm, "suspend", f"suspend: {error}")
                        assert "[net] 0 controller restarted" in text
                        assert "DMA retained" in text
                        wait(d, "DHCP lease acquired", 3 if name == "network" else 4, timeout=20)
                        grants = inspect("quarantined", all_devices)
                        assert grants[slots[0]*8] == original[slots[0]*8]
                        assert grants[32] == original[32]
                        assert config(vm, base, slots[0], 4) & 4
                    for slot, old in previous.items():
                        assert config(vm, base, slot, 0x14) == old & 1
                        change(slot, 0x14, old)
                    if replacement:
                        command(vm, "gpu status", "CPU firmware output")
                        command(vm, "net up 1", "controller restarted")
                        wait(d, "DHCP lease acquired", 4, timeout=20)
                        command(vm, "gpu extend", "VirtIO desktop")
                        inspect("restarted", all_devices - {64})
                    else:
                        refused = {"network": "unconfirmed Ethernet DMA ownership",
                                   "touch": "touch DMA ownership uncertain",
                                   "display": "GPU DMA ownership uncertain"}[name]
                        refused = command(vm, "suspend", f"suspend: {refused}")
                        assert "DMA retired" not in refused and "controller restarted" not in refused
                        if name == "network":
                            command(vm, "net up 1", "Ethernet DMA ownership uncertain")
                        elif name == "display":
                            command(vm, "gpu on", "GPU DMA ownership uncertain")
                        assert inspect("still-retained", all_devices)[slots[0]*8] == original[slots[0]*8]
                    command(vm, "cat suspended", "\noriginal\n")
                if name != "replacement":
                    assert "[power] suspend-to-idle" not in serial.read_text()
                command(vm, "ping 10.0.2.2", "Reply from 10.0.2.2")
                command(vm, "kstats", "stalls=0")
                vm.shot().save(d / "recovered.png")
                vm.cmd("system_powerdown")
                wait(d, "Shutting down Voryael", timeout=25)
                row["state"] = vm.wait_shutdown()
                failed = {"network": 48, "touch": 64, "display": 56}.get(name)
                retained = {failed: original[failed]} if failed else {}
                assert inspect("shutdown", retained) == retained
                # Changed assignments cannot be reset via their original
                # owner. All other engines must have completed the PCI fence.
                for dev in all_devices - retained.keys():
                    assert config(vm, base, dev >> 3, 4) & 4 == 0, (name, dev)
        row.update(stopped=digest(disk))
        recovery = d / "recovery"
        recovery.mkdir()
        with boot(iso, recovery, None, args, boot_media=media, boot_timeout=120) as vm:
            assert "boot count = 0x2" in (recovery / "serial").read_text()
            command(vm, "cat suspended", "\noriginal\n")
            command(vm, "fscheck /", "ext4 checked: verify: 0 errors, 0 warnings")
            vm.cmd("system_powerdown")
            wait(recovery, "Shutting down Voryael", timeout=25)
            vm.wait_shutdown()
            assert translations(vm, recovery, model, "shutdown", ()) == {}
        row.update(recovered=digest(disk), hashes={str(f.relative_to(d)): digest(f) for f in d.rglob("*")
                   if f.is_file() and (f.suffix in (".png", ".json") or f.name in ("qtest.log", "serial"))})
        evidence["cases"][name] = row
        (work / "failures.json").write_text(json.dumps(evidence, indent=2) + "\n")
        print("PASS:", model, name, "peer traffic, cold ext4 recovery and DMA ownership", flush=True)


def inactive_head(vm, name):
    inactive = head(vm)
    inactive.save(vm.work / f"{name}.png")
    # QEMU draws a small centred "Display output is not active" label.
    assert inactive.size == (1280, 960)
    inactive.paste((0, 0, 0), (490, 450, 790, 500))
    assert inactive.getbbox() is None, inactive.getbbox()


def key_edge(vm, key, down):
    vm.cmd("input-send-event", events=[{"type": "key", "data": {
        "down": down, "key": {"type": "qcode", "data": key}}}])
    time.sleep(.12)


def usb_wake(kernel, work, kvm, model, controller):
    """Replug a sleeping keyboard and lose a PCI decoder on separate Q35 guests."""
    work.mkdir(parents=True, exist_ok=False)
    original = digest(kernel)
    uhci = controller == "uhci"
    dev = "piix3-usb-uhci" if uhci else "qemu-xhci"
    ready = "[usb] HID keyboard ready" if uhci else "[xhci] boot keyboard ready"
    removed = "device removed from port 0" if uhci else "[xhci] device removed"
    evidence = dict(kernel=original, model=model, controller=controller, kvm=kvm, cases={})
    for name in ("replug", "quarantine"):
        d = work / name
        d.mkdir()
        iso, fw, media = media_config(kernel, d, "", False, kvm)
        serial = d / "serial"
        row = dict(media=digest(iso))
        with tempfile.TemporaryDirectory() as tmp:
            path = str(Path(tmp) / "qtest")
            args = [*fw, "-M", "q35", "-smp", "4", "-m", "512", "-no-shutdown",
                    "-cpu", "host" if kvm else "max", "-accel", "kvm" if kvm else "tcg,thread=multi",
                    "-device", model + "-iommu,intremap=off", "-device", dev + ",addr=5,id=u",
                    "-device", "usb-kbd,bus=u.0,id=kbd,port=1",
                    "-qtest", f"unix:{path},server=on,wait=off", "-qtest-log", str(d / "qtest.log")]
            with boot(iso, d, None, args, boot_media=media, boot_timeout=120) as vm:
                base = ecam(vm)
                assert ready in serial.read_text()
                before = translations(vm, d, model, "ready", (40,))
                assert set(before) == {40}
                row["pages"] = len(before[40])
                command(vm, "echo awake", "\nawake\n")
                type_line(vm, "suspend")
                wait(d, "[power] suspend-to-idle", timeout=15)
                assert translations(vm, d, model, "sleep", (40,)) == before
                if name == "replug":
                    key_edge(vm, "shift", True)
                    vm.cmd("device_del", id="kbd")
                    wait(d, removed, timeout=5)
                    key_edge(vm, "shift", False)
                    detached = translations(vm, d, model, "detached", (40,))
                    if uhci:
                        assert detached == before and row["pages"] == 2
                    else:
                        assert detached[40] < before[40] and len(before[40] - detached[40]) >= 6
                    vm.cmd("device_add", driver="usb-kbd", bus="u.0", port="1", id="kbd")
                    wait(d, ready, 2, timeout=10)
                    after = translations(vm, d, model, "reconnected", (40,))
                    assert set(after) == {40} and len(after[40]) == row["pages"]
                    assert detached[40] <= after[40]
                    vm.keys("caps_lock", "z", "ret")
                    source = "keyboard"
                    retained = {}
                else:
                    # The quiescent controller may no longer be accessed through
                    # its BAR. PCI drain alone cannot establish that it halted.
                    mask = 1 if uhci else 2
                    word = config(vm, base, 5, 4) & 0xffff
                    assert word & (mask | 4) == mask | 4
                    with socket.socket(socket.AF_UNIX) as q:
                        q.settimeout(4)
                        q.connect(path)
                        address = base + (5 << 15) + 4
                        q.sendall(f"writew {address:#x} {word & ~mask:#x}\n".encode())
                        assert q.recv(3, socket.MSG_WAITALL) == b"OK\n"
                    wait(d, "stop uncertain; DMA retained", timeout=5)
                    assert config(vm, base, 5, 4) & (mask | 4) == 0
                    assert translations(vm, d, model, "quarantined", (40,)) == before
                    vm.cmd("device_del", id="kbd")
                    source = "power"
                    retained = before
                time.sleep(.8)
                screen = vm.shot()
                screen.save(d / "asleep.png")
                assert screen.getbbox() is None and "[power] wake=" not in serial.read_text()
                if source == "keyboard":
                    vm.keys("esc")
                else:
                    vm.cmd("system_powerdown")
                wait(d, "[power] resumed S0; Ethernet failures=0", timeout=15)
                text = serial.read_text()
                stats = re.search(r"\[power\] S0 USB polls=(\d+)\n"
                                  rf"\[power\] wake={source} ticks=(\d+) waits=(\d+) PIT=100Hz", text)
                assert stats and text.count("[power] wake=") == 1, text[-1500:]
                polls, ticks, waits = map(int, stats.groups())
                assert 0 < polls < waits and ticks >= 60, stats[0]
                row.update(wake=source, polls=polls, ticks=ticks, waits=waits)
                command(vm, "echo restored", "\nrestored\n")
                text = command(vm, "devices", "pointer buttons=0 HID LEDs=0")
                if name == "replug":
                    reports = re.findall(r"\[(?:xhci|usb)\] port=\d+ reports=(\d+)", text)
                    assert len(reports) == 1 and int(reports[0]) > 20, text
                    assert translations(vm, d, model, "resumed", (40,)) == after
                else:
                    label = "UHCI" if uhci else "xHCI"
                    command(vm, "suspend", f"{label} DMA ownership uncertain")
                    assert serial.read_text().count("[power] suspend-to-idle") == 1
                command(vm, "kstats", "stalls=0")
                vm.shot().save(d / "awake.png")
                vm.cmd("system_powerdown")
                wait(d, "Shutting down Voryael", timeout=20)
                row["state"] = vm.wait_shutdown()
                assert translations(vm, d, model, "shutdown", retained) == retained
                assert config(vm, base, 5, 4) & 4 == 0
        assert digest(kernel) == original and "KERNEL PANIC" not in serial.read_text()
        row["hashes"] = {str(f.relative_to(d)): digest(f) for f in d.rglob("*")
                         if f.is_file() and (f.suffix in (".png", ".json") or f.name in ("qtest.log", "serial"))}
        evidence["cases"][name] = row
        (work / "usb-wake.json").write_text(json.dumps(evidence, indent=2) + "\n")
        print("PASS:", model, controller, name, source, polls, "polls in", waits, "waits", flush=True)


def credentials(image, work, kvm, mode, nvme, controller, ram):
    """Verify physical input across lock and a refused login on a private snapshot."""
    work.mkdir(parents=True, exist_ok=False)
    original = digest(image)
    args = ["-m", str(ram), "-smp", "4", "-M", "pc", "-no-shutdown", "-snapshot",
            "-cpu", "host" if kvm else "max", "-accel", "kvm" if kvm else "tcg,thread=multi",
            *installed_drive(image, nvme)]
    if controller != "ps2":
        dev = "piix3-usb-uhci" if controller == "uhci" else "qemu-xhci"
        args += ["-device", dev + ",id=input,addr=5",
                 "-device", "usb-kbd,id=kbd,bus=input.0,port=1",
                 "-device", "usb-mouse,id=mouse,bus=input.0,port=2"]
    if mode == "lock":
        args += ["-device", "virtio-gpu-pci,id=gpu,addr=7,xres=1280,yres=960",
                 "-device", "virtio-multitouch-pci,id=touch,addr=8"]
    evidence = dict(image=original, mode=mode, controller=controller, ram=ram,
                    kvm=kvm, nvme=nvme, memory=[])
    serial = work / "serial"
    with boot(None, work, None, args, boot_media=["-boot", "c"], prompt=b"Voryael Login",
              boot_timeout=90) as vm:
        if controller != "ps2":
            prefix = "[usb] HID" if controller == "uhci" else "[xhci] boot"
            for kind in ("keyboard", "mouse"):
                assert f"{prefix} {kind} ready" in serial.read_text(), serial.read_text()[-1900:]
        vm.enter("alice")
        vm.enter(FIRST_PASSWORD)
        if mode == "lowmem":
            for i in range(1, 3):
                wait(work, "[login] Insufficient memory for credential hashing", i, timeout=15)
                wait(work, "Login denied", i, timeout=5)
                vm.shot().save(work / f"refused{i}.png")
                wait(work, "Voryael Login", i + 1, timeout=10)
                assert "voryael> " not in serial.read_text()
                if i == 1:
                    vm.enter("alice")
                    vm.enter(FIRST_PASSWORD)
            vm.shot().save(work / "retry.png")
        elif mode == "login":
            # Keep the device list identical to lowmem. Opening a terminal
            # explicitly after the desktop is visible also checks admission
            # of the compositor after the hash workspace has been freed.
            wait(work, "voryael> ", timeout=35)
            vm.shot().save(work / "desktop.png")
            vm.keys("meta_l-ret")
            command(vm, "echo admitted", "\nadmitted\n")
            evidence["memory"].append(memory(vm))
            vm.shot().save(work / "terminal.png")
            vm.cmd("system_powerdown")
            wait(work, "Shutting down Voryael", timeout=20)
            evidence["state"] = vm.wait_shutdown()
        else:
            wait(work, "voryael> ", timeout=35)
            vm.keys("meta_l-ret")
            command(vm, "gpu extend", "VirtIO desktop")
            command(vm, "devices", "pointer buttons=0 HID LEDs=0")

            def relative(kind):
                # QEMU changes the active pointing device when the guest
                # resets and re-enables its VirtIO multitouch controller.
                mice = vm.cmd("query-mice")
                mouse = next(m for m in mice if not m["absolute"] and
                             ("HID" in m["name"]) == (kind != "ps2"))
                # The touch handler can precede an already "current"
                # relative mouse for button events alone. Re-select it.
                vm.hmp(f"mouse_set {mouse['index']}")
                assert any(m["current"] and m["index"] == mouse["index"]
                           for m in vm.cmd("query-mice"))

            relative(controller)
            vm.move(240, 260)
            command(vm, "pointer", "pointer: 240,260\n")
            vm.shot().save(work / "before.png")
            for i in range(2):
                evidence["memory"].append(memory(vm))
                prompts = serial.read_text().count("voryael> ")
                locks = serial.read_text().count("Session locked")
                if i == 0:
                    # Keep Super and Shift down across the credential boundary.
                    key_edge(vm, "meta_l", True)
                    key_edge(vm, "shift", True)
                    key_edge(vm, "l", True)
                else:
                    type_line(vm, "lock")
                wait(work, "Session locked", locks + 1, timeout=15)
                vm.shot().save(work / f"locked{i}.png")
                inactive_head(vm, f"locked-head{i}")
                if i == 0:
                    key_edge(vm, "l", False)
                vm.enter("blair" if i == 0 else "alice")
                vm.enter(SECOND_PASSWORD if i == 0 else "badpassword")
                wait(work, "Login denied", i + 1, timeout=25)
                # Input during the rejection screen must not toggle Caps,
                # repeat into the next field, or complete a desktop click.
                key_edge(vm, "z", True)
                vm.keys("caps_lock")
                relative(controller)
                vm.hmp("mouse_button 1")
                wait(work, "Session locked", locks + 2, timeout=12)
                assert serial.read_text().count("voryael> ") == prompts
                assert serial.read_text().count("[touch] VirtIO contacts ready") == i + 1
                inactive_head(vm, f"denied-head{i}")
                vm.enter("alice")
                vm.enter(FIRST_PASSWORD)
                wait(work, "[touch] VirtIO contacts ready", i + 2, timeout=35)
                if i == 1:
                    wait(work, "voryael> ", prompts + 1, timeout=10)
                time.sleep(.7)
                if controller != "ps2":
                    relative("ps2")
                    vm.hmp("mouse_move -1 -1")
                    time.sleep(.15)
                relative(controller)
                vm.hmp("mouse_move 3 2")
                command(vm, "echo after", "\nafter\n")
                command(vm, "devices", "pointer buttons=0 HID LEDs=0")
                relative(controller)
                vm.hmp("mouse_button 0")
                time.sleep(.15)
                key_edge(vm, "z", False)
                if i == 0:
                    key_edge(vm, "shift", False)
                    key_edge(vm, "meta_l", False)
                start = serial.read_text().count("\nZz\n")
                vm.keys("e", "c", "h", "o", "spc", "shift-z", "z", "ret")
                wait(work, "\nZz\n", start + 1, timeout=10)
                vm.keys("num_lock")
                command(vm, "devices", "pointer buttons=0 HID LEDs=1")
                vm.keys("e", "c", "h", "o", "spc", "kp_1", "ret")
                wait(work, "\n1\n", i + 1, timeout=10)
                vm.keys("num_lock")
                relative(controller)
                vm.hmp("mouse_button 1")
                vm.hmp("mouse_move 1 1")
                command(vm, "devices", "pointer buttons=1 HID LEDs=0")
                vm.hmp("mouse_button 0")
                command(vm, "devices", "pointer buttons=0 HID LEDs=0")
                command(vm, "gpu status", "GPU head 0 1280x960")
                assert head(vm).getbbox()[2] == 1280
                vm.shot().save(work / f"unlocked{i}.png")
            evidence["memory"].append(memory(vm))
            before, after = evidence["memory"][-2:]
            assert before["free_frames"] + before["committed"] // 4096 == (
                after["free_frames"] + after["committed"] // 4096), (before, after)
            assert before["heap_live"] == after["heap_live"], (before, after)
            vm.cmd("system_powerdown")
            wait(work, "Shutting down Voryael", timeout=20)
            evidence["state"] = vm.wait_shutdown()
    text = serial.read_text()
    assert all(s not in text for s in (FIRST_PASSWORD, "badpassword", "KERNEL PANIC",
               "allocation error", "soft lockup", "watchdog stall"))
    assert text.count("Login denied") == (0 if mode == "login" else 2) and digest(image) == original
    evidence["initial_pages"] = int(re.search(r"\[memory\] buddy pages=(\d+)", text)[1])
    evidence["hashes"] = {p.name: digest(p) for p in work.iterdir()
                          if p.is_file() and (p.suffix == ".png" or p.name == "serial")}
    (work / "login.json").write_text(json.dumps(evidence, indent=2) + "\n")
    outcome = "desktop and prompt" if mode == "login" else "two refused attempts"
    print("PASS:", mode, controller, ram, "MiB,", outcome, "image unchanged", flush=True)


def sleep(vm, source, index, captures, installed, inspect, gpu):
    """Keep the VM running. Observe guest suspension through QMP and the serial log."""
    d = vm.work
    serial = d / "serial"
    text = serial.read_text()
    prompts, locks = text.count("voryael> "), text.count("Session locked")
    clock = CpuTime(vm)
    type_line(vm, "suspend")
    marker = f"[power] suspend-to-idle S0 synced={2 if installed else 1} PIT=20Hz"
    wait(d, marker, index, timeout=20)
    assert vm.cmd("query-status")["running"]
    inspect(f"sleep{index}", False)
    screen = vm.shot()
    screen.save(d / f"black{index}.png")
    assert screen.getbbox() is None, screen.getbbox()
    if gpu:
        inactive_head(vm, f"inactive{index}")
    lengths = [p.stat().st_size for p in captures]
    vm.keys("a", "ret", "f1", "caps_lock")
    assert vm.shot().getbbox() is None
    # Measure an interval longer than the soft-watchdog threshold on the
    # first cycle. No screendump, keyboard injection or QMP stop inside it.
    ticks_before = clock.ticks()
    start, prev = time.monotonic(), clock.sample()
    time.sleep(5.6 if index == 1 else 2.2)
    current = clock.sample()
    wall = time.monotonic() - start
    ticks_after = clock.ticks()
    busy = [round(100 * (b - a) / wall, 3) for a, b in zip(prev, current)]
    assert min(busy) >= 0 and sum(busy) < 15, busy
    assert [p.stat().st_size for p in captures] == lengths
    asleep = serial.read_text().split(marker)[-1]
    assert all(x not in asleep for x in ("[sched]", "voryael> ", "[power] wake", "Session locked")), asleep
    # Keep a printable key and a modifier physically down through wake,
    # past the repeat delay and into the *next* input context. Exercise
    # fresh keys with the old chord still held, and re-arm on release.
    held = not installed or index == 2
    if held:
        key_edge(vm, "z", True)
        key_edge(vm, "shift", True)
    if source == "power":
        vm.cmd("system_powerdown")
    else:
        vm.keys("esc")
    wait(d, "PIT=100Hz", index, timeout=10)
    text = serial.read_text().split(marker)[-1]
    wake = re.search(rf"\[power\] wake={source} ticks=(\d+) waits=(\d+) PIT=100Hz", text)
    assert wake and "Shutting down" not in text, text
    ticks, waits = map(int, wake.groups())
    assert ticks > wall * 85 and ticks % 5 == 0 and ticks // 5 <= waits + 1 <= ticks // 5 + 32, wake[0]
    if installed:
        wait(d, "Session locked", locks + 1, timeout=20)
        locked = vm.shot()
        locked.save(d / f"locked{index}.png")
        assert locked.getbbox() and locked != screen
        if gpu:
            inactive_head(vm, f"locked-head{index}")
        if held:
            time.sleep(.65)
        if index == 1:
            vm.enter("blair")
            vm.enter(SECOND_PASSWORD)
            wait(d, "Login denied", timeout=20)
            wait(d, "Session locked", locks + 2, timeout=10)
            # The time and date can advance while verifying the password.
            retry = vm.shot()
            retry.save(d / "denied.png")
            for frame in (retry, locked):
                w, h = frame.size
                frame.paste((0, 0, 0), (w//2-172, h//2-134, w//2+172, h//2-86))
            assert retry == locked
            if gpu:
                inactive_head(vm, "denied-head")
        assert serial.read_text().count("voryael> ") == prompts
        assert [p.stat().st_size for p in captures] == lengths
        vm.enter("alice")
        vm.enter(FIRST_PASSWORD)
    wait(d, "[power] resumed S0; Ethernet failures=0", index, timeout=30)
    wait(d, "voryael> ", prompts + 1, timeout=10)
    if held:
        time.sleep(.65)
        command(vm, "echo after", "\nafter\n")
        key_edge(vm, "z", False)
        key_edge(vm, "shift", False)
        command(vm, "echo zz", "\nzz\n")
    assert "KERNEL PANIC" not in serial.read_text()
    return dict(wake=source, ticks=ticks, waits=waits, seconds=wall, host_busy_pct=busy,
                cpu_time=dict(source=clock.source, before=prev, after=current, hz=clock.hz,
                              stat_before=ticks_before, stat_after=ticks_after),
                held_key_and_shift=held, lengths=lengths)


def verify(image, work, kvm, mode, nvme):
    installed = mode in ("owner", "secondary")
    model = mode if mode in ("intel", "amd") else None
    gpu = mode in ("display", "owner", "intel", "amd")
    work.mkdir(parents=True, exist_ok=False)
    original = digest(image)
    args = ["-m", "1024" if installed else "512", "-smp", "1" if mode == "pic" else "4",
            "-M", "q35" if model else ("pc,hpet=off" if mode == "pic" else "pc"),
            "-cpu", "host" if kvm else "max", "-accel", "kvm" if kvm else "tcg,thread=multi",
            "-no-shutdown"]
    if installed:
        iso, media, prompt = None, ["-boot", "c"], b"Voryael Login"
        args += ["-snapshot", *installed_drive(image, nvme)]
    else:
        iso, firmware, media = media_config(image, work, "noioapic" if mode == "pic" else "",
                                           mode == "uefi", kvm)
        args += firmware
        prompt = b"voryael> "
    if model:
        args += ["-device", model + "-iommu,intremap=off",
                 "-device", "qemu-xhci,addr=5,id=x", "-device", "usb-kbd,bus=x.0,id=kbd"]
    if mode == "uhci":
        args += ["-device", "piix3-usb-uhci,addr=5,id=u", "-device", "usb-kbd,bus=u.0,id=kbd"]
    if gpu:
        args += ["-device", "virtio-gpu-pci,id=gpu,xres=1280,yres=960,addr=7,iommu_platform=on",
                 "-device", "virtio-multitouch-pci,id=touch,addr=8,iommu_platform=on"]
    captures = [work / f"nic{i}.pcap" for i in range(2)]
    for i, card in enumerate(("virtio-net-pci,disable-legacy=on,iommu_platform=on,vectors=4", "e1000e")):
        args += ["-netdev", f"user,id=n{i},net=10.0.{i+2}.0/24,restrict=on",
                 "-object", f"filter-dump,id=cap{i},netdev=n{i},file={captures[i]}",
                 "-device", f"{card},netdev=n{i},id=nic{i},addr={4+i*2},romfile=,mac=52:54:00:12:34:0{i+1}"]
    evidence = dict(image=original, media=digest(iso) if iso else None, mode=mode, kvm=kvm,
                    nvme=nvme, hardware={}, cycles=[], memory=[])
    with boot(iso, work, None, args, boot_media=media, prompt=prompt, boot_timeout=150) as vm:
        serial = work / "serial"
        if installed:
            vm.enter("alice" if mode == "owner" else "blair")
            vm.enter(FIRST_PASSWORD if mode == "owner" else SECOND_PASSWORD)
            wait(work, "voryael> ", timeout=30)
            vm.keys("meta_l-ret")
        if model:
            assert "boot keyboard ready" in serial.read_text()
            base = ecam(vm)
        if mode == "pic":
            assert "[clock] PIT 100 Hz" in serial.read_text() and "[irq] IOAPIC" not in serial.read_text()
        if mode == "uhci":
            assert "[usb] HID keyboard ready" in serial.read_text()
        wait(work, "DHCP lease acquired", 2, timeout=20)
        command(vm, "suspend bad", "usage: suspend")
        command(vm, "cpufreq", "policy=firmware")
        if mode == "secondary":
            command(vm, "cpufreq balanced", "only the owner can change CPU preferences")
            command(vm, "suspend", "only the owner can suspend")
            assert "[power] suspend-to-idle" not in serial.read_text()
            command(vm, "ping 10.0.2.2", "Reply from 10.0.2.2")
        else:
            if installed:
                command(vm, "cpufreq balanced", "autonomous HWP EPP unavailable")
                command(vm, "cpufreq restore", "[frequency] preference=restore")
            command(vm, "touch suspended")
            command(vm, "put suspended original")
            command(vm, "cat suspended", "\noriginal\n")
            command(vm, "net down 1", "DMA retired")
            if gpu:
                assert "[touch] VirtIO contacts ready" in serial.read_text()
                command(vm, "gpu extend", "VirtIO desktop")
                command(vm, "gpu status", "GPU head 0 1280x960")
                head(vm).save(work / "gpu.png")
            vm.shot().save(work / "before.png")
            wait(work, "[sched] tick=", 6, timeout=12)
            disabled = captures[1].stat().st_size
            fixed = None

            def inspect(name, active):
                nonlocal fixed
                if not model:
                    return
                expected = {32, 40, 56, 64} if active else {40}
                grants = translations(vm, work, model, name, expected)
                assert set(grants) == expected
                if fixed is None:
                    fixed = grants[40]
                assert fixed == grants[40]
                if active:
                    assert [len(grants[k]) for k in (32, 56, 64)] == [132, 1203, 2]
                for slot in (4, 5, 6, 7, 8):
                    assert bool(config(vm, base, slot, 4) & 4) == (slot * 8 in expected), (name, slot)
                values = json.loads((work / name / "domains.json").read_text())
                evidence["hardware"][name] = dict(pages={k: len(v) for k, v in grants.items()}, **values)

            def check(name):
                inspect(name, True)
                if model:
                    status = "FSTS=0x0" if model == "intel" else "status=0x18 events=0"
                    command(vm, "devices", status)
                command(vm, "cat suspended", "\noriginal\n")
                command(vm, "ping 10.0.2.2", "Reply from 10.0.2.2")
                text = command(vm, "net list", "disabled")
                assert "1 e1000e" in text and "0 virtio-net" in text
                assert captures[1].stat().st_size == disabled
                stats = memory(vm)
                tables = evidence["hardware"].get(name, {}).get("tables", 0)
                stats["accounted"] = stats["free_frames"] + stats["committed"] // 4096 + tables
                evidence["memory"].append(stats)
                return stats

            check("ready")
            for index, source in enumerate(("keyboard", "power"), 1):
                cycle = sleep(vm, source, index, captures, installed, inspect, gpu)
                evidence["cycles"].append(cycle)
                wait(work, "DHCP lease acquired", 2 + index, timeout=20)
                wait(work, "[sched] tick=", serial.read_text().count("[sched] tick=") + 6, timeout=15)
                screen = vm.shot()
                assert screen.getbbox() and screen.getpixel((0, 0)) != (0, 0, 0)
                screen.save(work / f"resumed{index}.png")
                if gpu:
                    assert serial.read_text().count("[touch] VirtIO contacts ready") == index + 1
                    command(vm, "gpu status", "GPU head 0 1280x960")
                    second = head(vm)
                    assert second.getbbox()[2] == 1280
                    second.save(work / f"gpu{index}.png")
                after = check(f"awake{index}")
                before = evidence["memory"][-2]
                assert after["ticks"] - before["ticks"] >= cycle["ticks"]
                assert after["ns"] - before["ns"] >= (cycle["ticks"] - 10) * 10_000_000
                assert before["accounted"] == after["accounted"], (before, after)
                if index == 2:
                    assert before["heap_live"] == after["heap_live"], (before, after)
                print("PASS:", mode, source, cycle, flush=True)
            assert serial.read_text().count("[net] 0 controller restarted") == 2
            assert "[net] 1 controller restarted" not in serial.read_text()
            if gpu:
                # Exercise the re-created input ring with real three-finger
                # reports and independently check the presented workspace.
                title = (92, 54, 870, 140)
                previous_title = vm.shot().crop(title)
                swipe(vm, 3, -7800)
                workspace = vm.shot()
                workspace.save(work / "workspace.png")
                assert workspace.crop(title) != previous_title
                swipe(vm, 3, 7800)
                assert vm.shot().crop(title) == previous_title
            command(vm, "fscheck /", "ext4 checked: verify: 0 errors, 0 warnings")
            if installed:
                command(vm, "fscheck --system", "ext4 checked: verify: 0 errors, 0 warnings")
                command(vm, "run sample", "SDK v1: private process; grants denied")
            command(vm, "coretest", "frame exhaustion and reclamation passed")
            command(vm, "kstats", "stalls=0")
        vm.cmd("system_powerdown")
        wait(work, "Shutting down Voryael", timeout=20)
        evidence["state"] = vm.wait_shutdown()
        if model:
            assert translations(vm, work, model, "shutdown", ()) == {}
            for slot in (4, 5, 6, 7, 8):
                assert config(vm, base, slot, 4) & 4 == 0
    assert digest(image) == original
    evidence["hashes"] = {str(f.relative_to(work)): digest(f) for f in work.rglob("*")
                          if f.is_file() and (f.suffix in (".png", ".pcap", ".json") or f.name == "serial")}
    (work / "sleep.json").write_text(json.dumps(evidence, indent=2) + "\n")
    print("PASS:", mode, "KVM" if kvm else "TCG", "shutdown, original media unchanged", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path, help="native kernel or installed two-account QA disk")
    parser.add_argument("work", type=Path)
    parser.add_argument("--kvm", action="store_true")
    parser.add_argument("--mode", choices=("pic", "display", "uefi", "intel", "amd", "uhci", "owner", "secondary",
                                          "lock", "lowmem", "login"),
                        required=True)
    parser.add_argument("--nvme", action="store_true", help="use installed NVMe controller at 00:03.0")
    parser.add_argument("--input", choices=("ps2", "uhci", "xhci"), help="credential or USB wake test controller")
    parser.add_argument("--ram", type=int, help="credential test installed snapshot RAM in MiB")
    probes = parser.add_mutually_exclusive_group()
    probes.add_argument("--faults", action="store_true", help="inject QEMU device failures into disposable media")
    probes.add_argument("--usb-wake", action="store_true", help="S0 USB removal, reconnection and decoder loss")
    a = parser.parse_args()
    if not a.image.is_file() or a.image.is_symlink() or "," in str(a.image.resolve()):
        parser.error("use a regular, stopped QA image")
    login = a.mode in ("lock", "lowmem", "login")
    if a.nvme and not login and a.mode not in ("owner", "secondary"):
        parser.error("--nvme requires an installed image")
    if not login and (a.ram or (a.input and not a.usb_wake)):
        parser.error("--ram requires a credential test; --input also accepts --usb-wake")
    if a.usb_wake:
        if a.mode not in ("intel", "amd") or a.input not in ("uhci", "xhci"):
            parser.error("--usb-wake requires a Q35 remapper and --input uhci or xhci")
        usb_wake(a.image.resolve(), a.work.resolve(), a.kvm, a.mode, a.input)
    elif a.faults:
        if a.mode not in ("intel", "amd"):
            parser.error("--faults requires a Q35 remapper")
        faults(a.image.resolve(), a.work.resolve(), a.kvm, a.mode)
    elif login:
        credentials(a.image.resolve(), a.work.resolve(), a.kvm, a.mode, a.nvme,
                    a.input or "ps2", a.ram or (148 if a.mode == "lowmem" else 512))
    else:
        verify(a.image.resolve(), a.work.resolve(), a.kvm, a.mode, a.nvme)
