"""Verify driver ownership and resource limits using QEMU PCI functions."""
import argparse
import json
import re
import socket
import struct
import tempfile
from pathlib import Path

from bench_kernel import digest
from test_hardware import await_log, boot, image
from test_installer import wait


def devices(cpus, tcg, ram=512):
    return ["-cpu", "max" if tcg else "host", "-accel", "tcg,thread=multi" if tcg else "kvm",
            "-m", str(ram), "-smp", str(cpus), "-no-reboot"]


def endpoints(total, model="e1000e"):
    for i in range(total):
        yield from ["-netdev", f"user,id=n{i},net=10.0.{i+2}.0/24,restrict=on",
                    "-device", f"{model},netdev=n{i},addr={i+3:x},id=nic{i},romfile=,"
                     f"mac=52:54:00:12:34:{i+1:02x}"]


def ecam(vm):
    tree = vm.cmd("human-monitor-command", **{"command-line": "info mtree"})
    return int(re.search(r"([\da-f]+)-[\da-f]+ .+: pcie-mmcfg-mmio", tree)[1], 16)


def config(vm, base, slot, offset, function=0):
    addr = base + (slot << 15) + (function << 12) + offset
    out = vm.cmd("human-monitor-command", **{"command-line": f"xp /1wx {addr:#x}"})
    return int(out.split(":")[1].strip(), 16)


def fault(kernel, work, tcg, model):
    """Inject a changed, unused I/O BAR in QEMU both at rest and in service."""
    from test_apps_stage import command
    from test_iommu import translations
    iso = image(work, kernel, "")
    states = []
    with tempfile.TemporaryDirectory() as tmp:
        path = str(Path(tmp) / "qtest")
        args = [*devices(4, tcg, 128), "-M", "q35", "-device", model + "-iommu,intremap=off",
                *endpoints(2, "e1000"), "-qtest", f"unix:{path},server=on,wait=off",
                "-qtest-log", str(work / "qtest.log")]
        with boot(iso, work, None, args, boot_timeout=120) as vm, socket.socket(socket.AF_UNIX) as q:
            wait(work, "DHCP lease acquired", 2, timeout=20)
            q.settimeout(5)
            q.connect(path)
            cfg = ecam(vm)
            nic = next(x for x in vm.cmd("query-pci")[0]["devices"] if x.get("qdev_id") == "nic0")
            port = next(x for x in nic["regions"] if x["type"] == "io")
            slot, offset = nic["slot"], 0x10 + 4 * port["bar"]
            original = config(vm, cfg, slot, offset)
            assert slot == 3 and offset == 0x14 and original == port["address"] | 1 and original != 1

            def change(value):
                q.sendall(f"writel {cfg + (slot << 15) + offset:#x} {value:#x}\n".encode())
                assert q.recv(3, socket.MSG_WAITALL) == b"OK\n"
                assert config(vm, cfg, slot, offset) == value

            def verify(active, starts, revoked):
                dev = command(vm, "devices", "IRQs NVMe/xHCI=")
                required = {24, 32} if active else {32}
                grants = translations(vm, work, model, f"step-{len(states):02d}", required)
                assert set(grants) == required and all(len(p) == 130 for p in grants.values())
                assert ("FSTS=0x0" if model == "intel" else "status=0x18 events=0") in dev
                assert f"revoked={revoked} " in dev
                assert bool(config(vm, cfg, slot, 4) & 4) == active
                assert f"00:03.0 Ethernet master={str(active).lower()} starts={starts} " in dev
                assert f"00:04.0 Ethernet master=true starts=1 " in dev
                if states:
                    assert states[0]["peer"] == sorted(grants[32])
                states.append(dict(active=active, starts=starts, revoked=revoked, peer=sorted(grants[32])))
                return grants

            verify(True, 1, 0)
            command(vm, "net down 0", "DMA retired")
            change(1)
            command(vm, "net up 0", "Ethernet function changed")
            assert config(vm, cfg, slot, offset) == 1
            verify(False, 1, 130)
            change(original)
            command(vm, "net up 0", "controller restarted")
            wait(work, "DHCP lease acquired", 3, timeout=20)
            command(vm, "ping 10.0.2.2", "Reply from 10.0.2.2")
            live = verify(True, 2, 130)
            change(1)
            command(vm, "net down 0", "DMA retained: Ethernet function changed before reset")
            assert config(vm, cfg, slot, offset) == 1
            change(original)
            command(vm, "net up 0", "DMA ownership uncertain")
            command(vm, "net list", "quarantined")
            command(vm, "net rescan", "pending admissions=0")
            assert verify(True, 2, 130) == live
            command(vm, "ping 10.0.3.2", "Reply from 10.0.3.2")
            command(vm, "kstats", "stalls=0")
    data = {"kernel": digest(kernel), "media": digest(iso), "serial": digest(work / "serial"),
            "tcg": tcg, "model": model, "states": states, "qtest": digest(work / "qtest.log")}
    (work / "inventory.json").write_text(json.dumps(data, indent=2) + "\n")
    print("PASS:", model, "changed BAR denied, clean restart, quarantine, retained grants and peer traffic")


def pressure(kernel, work, tcg, model):
    """Run the actual packet allocator out of DMA memory and re-admit a peer."""
    from PIL import ImageChops
    from test_apps_stage import command
    from test_iommu import translations
    ram, nics = 42, 18
    iso = image(work, kernel, "max-sockets=256 max-queries=128")
    args = [*devices(4, tcg, ram), "-M", "q35", "-device", model + "-iommu,intremap=off",
            *endpoints(nics)]
    states, last = [], {}
    with boot(iso, work, None, args, boot_timeout=120, open_terminal=False) as vm:
        cfg = ecam(vm)
        serial = (work / "serial").read_text()
        assert "[fs] ext4 in RAM" in serial and "Using the recovery console." in serial
        admitted = serial.count("e1000e registered")
        assert 3 <= admitted <= nics - 2, serial[-1500:]
        assert serial.count("no packet memory") + serial.count("no descriptor memory") == nics - admitted
        wait(work, "DHCP lease acquired", admitted, timeout=30)
        first = vm.shot()
        first.save(work / "recovery.png")
        assert first.size == (1024, 768)
        enabled = set(range(admitted))

        def verify():
            dev = command(vm, "devices", "IRQs NVMe/xHCI=")
            assert ("FSTS=0x0" if model == "intel" else "status=0x18 events=0") in dev
            phase = f"step-{len(states):02d}"
            required = {(i + 3) * 8 for i in enabled}
            grants = translations(vm, work, model, phase, required)
            counts = json.loads((work / phase / "domains.json").read_text())
            assert set(grants) == required
            assert f"tables={counts['tables']} max_id=" in dev
            assert f"domains={len(enabled)} pages={130*len(enabled)} " in dev
            for i in range(nics):
                slot = i + 3
                assert ("00:%02x.0 Ethernet master=%s " % (slot, str(i in enabled).lower())) in dev
                assert bool(config(vm, cfg, slot, 4) & 4) == (i in enabled)
                if i in enabled:
                    pages = grants[slot * 8]
                    assert len(pages) == 130 and max(pages) < ram << 20
                    if slot * 8 in last:
                        assert last[slot * 8] == pages
            last.clear()
            last.update(grants)
            stats = command(vm, "kstats", "stalls=0")
            frames = int(re.search(r"free_frames=(\d+)", stats)[1])
            live, committed = map(int, re.search(r"heap_live=(\d+) committed=(\d+)", stats).groups())
            revoked = int(re.search(r"revoked=(\d+)", dev)[1])
            assert committed % 4096 == 0
            total = frames + counts["tables"] + sum(map(len, grants.values())) + committed // 4096
            row = dict(enabled=sorted(enabled), revoked=revoked, live=live, committed=committed,
                       frames=frames, total=total, tables=counts["tables"])
            if states:
                assert total == states[0]["total"], (states[0], row)
                if row["enabled"] == states[-1]["enabled"]:
                    assert row["live"] == states[-1]["live"] and row["frames"] == states[-1]["frames"]
            states.append(row)

        verify()
        for _ in range(2):
            command(vm, "net rescan", f"pending admissions={nics - admitted}")
            verify()
        # Release two complete sets of queues and admit the next two
        # requesters. Stops must not renumber the first logical interfaces.
        for i in range(2):
            command(vm, f"net down {i}", "DMA retired")
            enabled.remove(i)
        verify()
        command(vm, "net rescan", f"pending admissions={nics - admitted - 2}")
        enabled.update((admitted, admitted + 1))
        wait(work, "DHCP lease acquired", admitted + 2, timeout=20)
        verify()
        for i in range(2):
            text = command(vm, f"net up {i}")
            assert "no packet memory" in text or "no descriptor memory" in text, text
        verify()
        assert states[-1]["revoked"] >= 260
        command(vm, f"ping 10.0.{admitted+3}.2", f"Reply from 10.0.{admitted+3}.2")
        for i in range(2):
            command(vm, f"net down {admitted+i}", "DMA retired")
            enabled.remove(admitted+i)
            command(vm, f"net up {i}", "controller restarted")
            enabled.add(i)
        wait(work, "DHCP lease acquired", admitted + 4, timeout=20)
        verify()
        assert states[-1]["enabled"] == states[0]["enabled"]
        assert states[-1]["revoked"] >= states[-2]["revoked"] + 260
        command(vm, "ping 10.0.2.2", "Reply from 10.0.2.2")
        final = vm.shot()
        final.save(work / "restored.png")
        changed = ImageChops.difference(first, final)
        assert not changed.crop((0, 0, 1024, 56)).getbbox()
        assert sum(any(p) for p in changed.crop((0, 60, 1024, 720)).getdata()) > 10000
    data = {"kernel": digest(kernel), "media": digest(iso), "serial": digest(work / "serial"),
            "tcg": tcg, "model": model, "ram": ram, "admitted": admitted, "states": states}
    (work / "inventory.json").write_text(json.dumps(data, indent=2) + "\n")
    print("PASS:", model, ram, "MiB,", admitted, "initial NICs, two retries, two replacements,"
          " failed restart, recovery, ECAM and translation accounting,", states[-1]["revoked"], "revoked")


def apertures(vm, work):
    """Walk slot 508 from the BSP CR3, checking all device pages independently."""
    reg = vm.cmd("human-monitor-command", **{"command-line": "info registers"})
    root = int(re.search(r"CR3=([0-9a-f]+)", reg)[1], 16)
    mask = 0x000ffffffffff000
    tables, pages = set(), set()

    def read(base):
        assert base and base not in tables and base + 4096 <= 512 << 20
        tables.add(base)
        path = work / f"pt-{base:x}"
        vm.cmd("pmemsave", val=base, size=4096, filename=str(path))
        return struct.unpack("<512Q", path.read_bytes())

    def branch(entry):
        assert entry & 7 == 3 and not entry & 128
        return read(entry & mask)

    directories = branch(read(root & mask)[508])
    assert not any(directories[1:])
    for table in branch(directories[0]):
        if not table:
            continue
        for value in branch(table):
            if not value:
                continue
            assert value >> 63 and value & 0x9f == 0x1b
            phys = value & mask
            assert phys >= 512 << 20 and phys not in pages
            pages.add(phys)
    return pages, len(tables) - 3


def many(kernel, work, tcg, control):
    iso = image(work, kernel, "")
    # 18 BAR0s of 128 KiB each exceed the former single 2 MiB page table;
    # six multi-function slots add inventory entries without additional DMA.
    nics, other = 18, 48
    args = [*devices(4, tcg), *endpoints(nics)]
    for i in range(other):
        args += ["-device", f"virtio-serial-pci,id=aux{i},disable-legacy=on,"
                 f"multifunction=on,addr={nics+3+i//8:x}.{i%8}"]
    with boot(iso, work, None, args, boot_timeout=150) as vm:
        expected = 8 if control else nics
        wait(work, "DHCP lease acquired", expected, timeout=30)
        vm.enter("devices")
        log = await_log(work, "IRQs NVMe/xHCI=")
        records = re.findall(r"^\[driver\] (\S+) (.+)$", log, re.M)
        assert len(dict(records)) == len(records)
        assert len(records) == (64 if control else nics + other), records
        assert ("driver inventory full" in log) == control
        assert log.count("e1000e registered") == expected
        assert log.count("Ethernet master=true starts=1 vector=Some(83)") == expected
        cards = vm.cmd("query-pci")[0]["devices"]
        bars = [d["regions"][0] for d in cards if d.get("qdev_id", "").startswith("nic")]
        assert len(bars) == nics
        pages, tables = apertures(vm, work)
        claims = {p for b in bars for p in range(b["address"], b["address"] + b["size"], 4096)}
        assert len(claims) == 32 * nics and len(claims & pages) == 32 * expected
        assert tables == (1 if control else 2)
        if not control:
            assert f"MMIO claims={nics+2} pages={len(pages)} tables={tables+2}" in log
            vm.enter("pci")
            wait(work, "[pci] devices found:", 2)
            vm.enter("devices")
            again = await_log(work, "IRQs NVMe/xHCI=", 2)
            assert re.findall(r"^\[driver\] (\S+) (.+)$", again, re.M) == records * 2
            assert apertures(vm, work) == (pages, tables)
            vm.enter("net list")
            wait(work, "application limits tcp=8 dns=8 socket metadata=8160 bytes", nics, timeout=15)
            vm.enter(f"ping 10.0.{nics+1}.2")
            wait(work, f"Reply from 10.0.{nics+1}.2", timeout=10)
    data = {"kernel": digest(kernel), "media": digest(iso), "serial": digest(work / "serial"),
            "tcg": tcg, "control": control, "registered": expected, "records": len(records),
            "leaves": tables, "pages": len(pages), "ethernet_pages": len(claims & pages)}
    (work / "inventory.json").write_text(json.dumps(data, indent=2) + "\n")
    print("PASS:", data)


def translated(kernel, work, tcg, model, control):
    """Check all simultaneous grants, including failed admissions on the old kernel."""
    from test_iommu import translations
    nics = 18
    iso = image(work, kernel, "max-sockets=256 max-queries=128")
    args = [*devices(4, tcg, 96), "-M", "q35", "-device", model + "-iommu,intremap=off",
            *endpoints(nics)]
    with boot(iso, work, None, args, boot_timeout=120) as vm:
        expected = 15 if model == "intel" and control else nics
        kind = "VT-d" if model == "intel" else "AMD-Vi"
        await_log(work, kind + " translation active")
        wait(work, "DHCP lease acquired", expected, timeout=30)
        vm.enter("devices")
        log = await_log(work, "IRQs NVMe/xHCI=")
        assert log.count("Ethernet master=true starts=1 vector=Some(83)") == expected
        assert log.count("Ethernet master=false starts=0 vector=None") == nics - expected
        assert log.count("e1000e registered") == expected
        grants = translations(vm, work, model, "domains")
        assert set(grants) == {8 * i for i in range(3, expected + 3)}
        assert all(len(pages) == 130 for pages in grants.values())
        assert f"{kind} domains={expected} pages={130 * expected} revoked=0 " in log
        summary = json.loads((work / "domains/domains.json").read_text())
        assert set(summary["ids"].values()) == set(range(1, expected + 1))
        if not control:
            assert f"tables={summary['tables']} max_id=" in log
        if model == "intel":
            cap = vm.cmd("human-monitor-command", **{"command-line": "xp /1gx 0xfed90008"})
            nd = int(cap.split(":")[1].strip(), 16) & 7
            assert 0 < nd <= 6 and "FSTS=0x0" in log
            assert control or f"max_id={(1 << (4 + 2 * nd)) - 1}" in log
            print("VT-d hardware domain IDs:", 1 << (4 + 2 * nd))
        else:
            assert "status=0x18 events=0" in log
        vm.enter("net list")
        wait(work, "application limits tcp=256 dns=128 socket metadata=127200 bytes", expected, timeout=15)
        vm.enter(f"ping 10.0.{expected+1}.2")
        wait(work, f"Reply from 10.0.{expected+1}.2", timeout=10)
        vm.enter("kstats")
        await_log(work, "stalls=0")
    data = {"kernel": digest(kernel), "media": digest(iso), "serial": digest(work / "serial"),
            "tcg": tcg, "control": control, "registered": expected, "ram_mib": 96, "model": model,
            "domains": len(grants), "pages": sum(map(len, grants.values()))}
    (work / "inventory.json").write_text(json.dumps(data, indent=2) + "\n")
    print("PASS:", data)


def restart(kernel, work, tcg, model):
    """Compare ECAM, DMA ownership, driver state and actual traffic at every step."""
    from test_apps_stage import command
    from test_iommu import translations
    iso = image(work, kernel, "")
    args = [*devices(4, tcg, 128), "-M", "q35", "-device", model + "-iommu,intremap=off"]
    cards = ["virtio-net-pci,disable-legacy=on,iommu_platform=on,vectors=4", "e1000e", "e1000"]
    sizes = [132, 130, 130]
    for i, card in enumerate(cards):
        args += ["-netdev", f"user,id=n{i},net=10.0.{i+2}.0/24,restrict=on",
                 "-device", f"{card},netdev=n{i},id=nic{i},addr={i+4:x},romfile=,"
                 f"mac=52:54:00:12:34:{i+1:02x}"]
    enabled, starts = [True] * 3, [1] * 3
    revoked, leases, states = 0, 3, []
    with boot(iso, work, None, args, boot_timeout=120) as vm:
        cfg = ecam(vm)
        wait(work, "DHCP lease acquired", leases, timeout=20)

        # Let the 450-tick DHCP banner expire, allowing the dock to
        # cache its unobstructed background before measuring free frames.
        await_log(work, "[sched] tick=", 6)
        for i in range(len(cards)):
            command(vm, f"ping 10.0.{i+2}.2", f"Reply from 10.0.{i+2}.2")

        def verify():
            log = command(vm, "devices", "IRQs NVMe/xHCI=")
            footprint = re.search(r"MMIO claims=\d+ pages=\d+ tables=\d+", log)[0]
            assert not states or footprint == states[0]["footprint"]
            required = {8 * (i + 4) for i in range(3) if enabled[i]}
            phase = f"step-{len(states):02d}"
            grants = translations(vm, work, model, phase, required)
            summary = json.loads((work / phase / "domains.json").read_text())
            assert set(grants) == required
            assert all(len(pages) == sizes[dev // 8 - 4] for dev, pages in grants.items())
            assert all(max(pages) < 128 << 20 for pages in grants.values())
            assert f"domains={len(grants)} pages={sum(map(len, grants.values()))} revoked={revoked} " in log, log
            assert ("FSTS=0x0" if model == "intel" else "status=0x18 events=0") in log
            assert f"tables={summary['tables']} max_id=" in log
            assert (summary["tables"] == 0) == (not grants)
            for i, up in enumerate(enabled):
                slot = i + 4
                ident, control = [config(vm, cfg, slot, off) for off in (0, 4)]
                assert ident == [0x10411af4, 0x10d38086, 0x100e8086][i], hex(ident)
                assert bool(control & 4) == up, (i, hex(control))
                driver = "VirtIO" if i == 0 else "Ethernet"
                vector = "Some(83)" if up and i < 2 else "None"
                assert (f"00:{slot:02x}.0 {driver} master={str(up).lower()} "
                        f"starts={starts[i]} vector={vector}") in log, log
            if states:
                # All other live requesters retain their original backing.
                for dev in set(previous) & set(grants):
                    assert previous[dev] == grants[dev]
            previous.clear()
            previous.update(grants)
            stats = command(vm, "kstats", "stalls=0")
            frames = int(re.search(r"free_frames=(\d+)", stats)[1])
            live, committed = map(int, re.search(r"heap_live=(\d+) committed=(\d+)", stats).groups())
            total = frames + summary["tables"] + sum(map(len, grants.values()))
            if states:
                # Account for the exact number of actual tables. A different
                # physical placement can straddle another 2 MiB boundary.
                assert total == states[0]["total"], (phase, total, states[0])
                assert committed == states[0]["committed"], (phase, committed, states[0])
            states.append(dict(enabled=enabled.copy(), starts=starts.copy(), revoked=revoked,
                               footprint=footprint, frames=frames, total=total,
                               live=live, committed=committed, **summary))

        previous = {}
        verify()
        for i in (0, 1, 2, 2, 1, 0, 1, 1, 0, 0, 2, 2):
            enabled[i] = not enabled[i]
            if enabled[i]:
                starts[i] += 1
                leases += 1
                command(vm, f"net up {i}", "priority=")
                wait(work, "DHCP lease acquired", leases, timeout=20)
                command(vm, f"ping 10.0.{i+2}.2", f"Reply from 10.0.{i+2}.2")
            else:
                revoked += sizes[i]
                command(vm, f"net down {i}", "disabled")
            verify()
        # With all slots free, resuming in reverse order must reuse IDs.
        assert states[3]["ids"] == {}
        assert sorted(states[6]["ids"].values()) == [1, 2, 3]
        assert states[0]["ids"]["32"] == states[6]["ids"]["48"]
        assert states[-1]["live"] == states[0]["live"], (states[0], states[-1])
    data = {"kernel": digest(kernel), "media": digest(iso), "serial": digest(work / "serial"),
            "tcg": tcg, "model": model, "leases": leases, "states": states,
            "frames": [states[0]["frames"], states[-1]["frames"]]}
    (work / "inventory.json").write_text(json.dumps(data, indent=2) + "\n")
    print("PASS:", model, len(states), "verified ECAM/domain states,", leases, "leases,", revoked,
          "revoked pages, frames", data["frames"])


def hotplug(kernel, work, tcg, uefi):
    """Real device_add/device_del on a PIIX4 root. Inspect live decoders,
    firmware exclusions, stable NIC indices and DMA recovery independently."""
    from test_apps_stage import command
    from test_kernel_platform import media_config
    iso, firmware, media = media_config(kernel, work, "", uefi, not tcg)
    args = [*devices(4, tcg), "-M", "pc", *firmware, *endpoints(1)]
    cards = ["e1000e", "e1000", "e1000e", "virtio-net-pci", "virtio-net-pci"]
    slots, owned = [3, 7, 8, 9, 10], [130, 130, 130, 132, 132]
    states, leases, active = [], 1, {0}
    starts = [1, 0, 0, 0, 0]
    with tempfile.TemporaryDirectory() as tmp:
        path = str(Path(tmp) / "qtest")
        args += ["-qtest", f"unix:{path},server=on,wait=off", "-qtest-log", str(work / "qtest.log")]
        with boot(iso, work, None, args, boot_media=media, boot_timeout=120) as vm, socket.socket(socket.AF_UNIX) as q:
            await_log(work, "[pcihp] PIIX4")
            wait(work, "DHCP lease acquired", timeout=20)
            serial = (work / "serial").read_text()
            first = int(re.search(r"\[pcihp\] PIIX4 slots=0x[0-9a-f]+ base=(\w+)", serial)[1], 16)
            assert first >= 512 << 20 and first + (16 << 20) <= 0xfec00000
            q.settimeout(4)
            q.connect(path)
            stream = q.makefile("rwb", buffering=0)

            def op(line):
                stream.write(line.encode()+b"\n")
                result = stream.readline().decode().strip().split()
                assert result[0] == "OK", result
                return int(result[1], 0) if len(result) > 1 else None

            def snapshot(change=None):
                # Preserve the shared selector even if the VM was in the
                # middle of a guest PCI configuration transaction.
                vm.cmd("stop")
                old = op("inl 0xcf8")
                try:
                    def read(slot, off):
                        op(f"outl 0xcf8 {0x80000000 | slot << 11 | off:#x}")
                        return op("inl 0xcfc")
                    if change:
                        slot, off, expected, value = change
                        assert read(slot, off) == expected
                        op(f"outl 0xcfc {value:#x}")
                        assert read(slot, off) == value
                    return [[read(slot, off) for off in range(0, 64, 4)] for slot in slots]
                finally:
                    op(f"outl 0xcf8 {old:#x}")
                    vm.cmd("cont")

            def devices_by_slot():
                devs = vm.cmd("query-pci")[0]["devices"]
                return {d["slot"]: d for d in devs if d.get("qdev_id", "").startswith("nic")}

            original = snapshot()[0]
            assert original[0] == 0x10d38086 and original[1] & 6 == 6
            current_bars = {0: original[4:10]}

            def ping(i):
                command(vm, f"ping 10.0.{i+2}.2", f"Reply from 10.0.{i+2}.2")

            def add(i, driver=None, mac=None, enabled=True, reason=None):
                nonlocal leases
                s = slots[i]
                msg = f"[pcihp] 00:{s:02x}.0 " + ("insert refused: " + reason if reason else "assigned")
                count = (work / "serial").read_text().count(msg)
                vm.cmd("device_add", driver=driver or cards[i], id=f"nic{i}", netdev=f"n{i}",
                       bus="pci.0", addr=hex(s), romfile="", mac=mac or f"52:54:00:12:34:{i+1:02x}",
                       **({"disable-legacy": "on"} if i == 4 else {}))
                await_log(work, msg, count + 1)
                row = snapshot()[i]
                if reason:
                    assert not row[1] & 4
                    if "identity" in reason or "resources" in reason:
                        assert row[4:10] == [0, 1, 0, 0, 0, 0]
                    return
                assert row[4:10] == current_bars.setdefault(i, row[4:10])
                assert not row[1] & 1 and bool(row[1] & 4) == enabled
                if enabled:
                    starts[i] += 1
                    active.add(i)
                    leases += 1
                    wait(work, "DHCP lease acquired", leases, timeout=18)
                    ping(i)

            def eject(i):
                msg = f"[pcihp] 00:{slots[i]:02x}.0 ejected"
                count = (work / "serial").read_text().count(msg)
                vm.cmd("device_del", id=f"nic{i}")
                await_log(work, msg, count + 1)
                assert snapshot()[i][0] == 0xffffffff and slots[i] not in devices_by_slot()
                active.discard(i)

            for i in range(1, len(cards)):
                vm.cmd("netdev_add", type="user", id=f"n{i}", net=f"10.0.{i+2}.0/24", restrict=True)
                if i == 1:
                    # The 82574L flash aperture is not driver-mapped. Move
                    # it into the target slot's range in this disposable VM.
                    # No configuration writes to the new NIC are permitted.
                    conflict = first + slots[i] * (512 << 10)
                    snapshot((3, 0x14, original[5], conflict))
                    add(i, reason="peer resources changed")
                    assert snapshot()[0][5] == conflict
                    eject(i)
                    snapshot((3, 0x14, conflict, original[5]))
                    ping(0)
                add(i)
            await_log(work, "[sched] tick=", 7)
            ping(0)
            pages, tables = apertures(vm, work)
            footprint = set()
            for s, d in devices_by_slot().items():
                for r in d["regions"]:
                    if r["type"] != "memory" or r["bar"] == 6:
                        continue
                    base, size = r["address"], r["size"]
                    assert base > 0 and base % size == 0
                    if s != 3:
                        start = first + s * (512 << 10)
                        assert start <= base and base + size <= start + (512 << 10)
                    decoded = set(range(base, base+size, 4096))
                    assert decoded.isdisjoint(footprint)
                    footprint.update(decoded)
                    if r["bar"] == 0 or s >= 9:
                        assert decoded <= pages

            def verify():
                row = snapshot()
                log = command(vm, "devices", "IRQs NVMe/xHCI=")
                text = command(vm, "net list", "priority=")
                stats = command(vm, "kstats", "stalls=0")
                for i, s in enumerate(slots):
                    present = row[i][0] != 0xffffffff
                    up = i in active
                    if present:
                        assert bool(row[i][1] & 4) == up and current_bars[i] == row[i][4:10]
                    else:
                        assert not up
                    vector = "Some(83)" if up and i != 1 else "None"
                    driver = "VirtIO" if i >= 3 else "Ethernet"
                    dev = (f"00:{s:02x}.0 {driver} master={str(up).lower()} starts={starts[i]} "
                           f"vector={vector}" + ("" if present else " removed"))
                    assert dev in log, log
                    state = "up" if up else "disabled" if present else "removed"
                    assert re.search(rf"[ *]{i} [\w-]+ \[.*?, {i+1:02x}\] {state} priority=", text), text
                frames = int(re.search(r"free_frames=(\d+)", stats)[1])
                total = frames + sum(owned[i] for i in active)
                live, committed = map(int, re.search(r"heap_live=(\d+) committed=(\d+)", stats).groups())
                state = dict(active=sorted(active), starts=starts.copy(), frames=frames, total=total,
                             live=live, committed=committed, config=row)
                states.append(state)
                assert total == states[0]["total"] and committed == states[0]["committed"], states[-2:]
                assert apertures(vm, work) == (pages, tables)

            verify()
            for i in (0, 2, 4, 3, 1):
                eject(i)
                verify()
            command(vm, "net up 0", "controller removed")
            # A different model cannot inherit a detached NIC's resources.
            add(2, driver="e1000", reason="Ethernet identity changed")
            eject(2)
            add(3, mac="52:54:00:12:34:ff", reason="MAC address changed")
            eject(3)
            for i in (3, 1, 4, 0, 2):
                add(i, enabled=i != 3)
                if i == 3:
                    # The failed MAC check leaves the returning NIC disabled.
                    command(vm, "net up 3", "controller restarted")
                    starts[3] += 1
                    active.add(3)
                    leases += 1
                    wait(work, "DHCP lease acquired", leases, timeout=20)
                    ping(3)
                verify()
            command(vm, "net down 1", "DMA retired")
            active.remove(1)
            # A changed BAR invalidates the logical owner's authority even
            # while DMA is disabled. A rescan after restoration can finish EJ0.
            snapshot((7, 0x14, 1, 0xd001))
            vm.cmd("device_del", id="nic1")
            await_log(work, "[pcihp] 00:07.0 eject refused: cannot confirm retired Ethernet")
            assert snapshot()[1][5] == 0xd001 and 7 in devices_by_slot()
            ping(0)
            snapshot((7, 0x14, 0xd001, 1))
            command(vm, "net rescan", "00:07.0 ejected")
            assert snapshot()[1][0] == 0xffffffff and 7 not in devices_by_slot()
            add(1, enabled=False)
            verify()
            command(vm, "net up 1", "controller restarted")
            active.add(1)
            starts[1] += 1
            leases += 1
            wait(work, "DHCP lease acquired", leases, timeout=20)
            ping(1)
            verify()
            assert states[-1]["live"] == states[0]["live"]
            serial = (work / "serial").read_text()
            assert len(re.findall(r"\[net\] \d+ \S+ registered\n", serial)) == len(slots)
            # An active device that changed before reset is quarantined:
            # no eject, retained DMA pages, and another interface still works.
            snapshot((7, 0x14, 1, 0xd001))
            vm.cmd("device_del", id="nic1")
            await_log(work, "[pcihp] 00:07.0 eject refused: Ethernet function changed before reset")
            assert snapshot()[1][1] & 4 and 7 in devices_by_slot()
            command(vm, "net list", "quarantined")
            snapshot((7, 0x14, 0xd001, 1))
            command(vm, "net rescan", "DMA ownership uncertain")
            assert 7 in devices_by_slot() and apertures(vm, work) == (pages, tables)
            ping(0)
            final = command(vm, "kstats", "stalls=0")
            assert int(re.search(r"free_frames=(\d+)", final)[1]) == states[-1]["frames"]
    data = {"kernel": digest(kernel), "media": digest(iso), "serial": digest(work / "serial"),
            "tcg": tcg, "uefi": uefi, "leases": leases, "states": states,
            "qtest": digest(work / "qtest.log"), "claimed": sorted(pages), "decoded": sorted(footprint)}
    (work / "inventory.json").write_text(json.dumps(data, indent=2) + "\n")
    print("PASS: PIIX4", "UEFI" if uefi else "BIOS", "TCG" if tcg else "KVM",
          len(states), "ownership states,", leases, "leases, BAR collision, identity, MAC and quarantine")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--tcg", action="store_true")
    parser.add_argument("--control", action="store_true", help="expect the old inventory or VT-d limits")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--domains", choices=("amd", "intel"), help="exercise remapped Ethernet at 96 MiB")
    mode.add_argument("--restart", choices=("amd", "intel"), help="retire and restart three real NIC drivers")
    mode.add_argument("--fault", choices=("amd", "intel"), help="exercise changed-device quarantine")
    mode.add_argument("--pressure", choices=("amd", "intel"), help="exhaust DMA memory and retry")
    mode.add_argument("--hotplug", choices=("bios", "uefi"), help="PIIX4 Ethernet add, eject and return")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=False)
    if args.hotplug:
        hotplug(args.kernel.resolve(), args.work.resolve(), args.tcg, args.hotplug == "uefi")
    elif args.pressure:
        pressure(args.kernel.resolve(), args.work.resolve(), args.tcg, args.pressure)
    elif args.fault:
        fault(args.kernel.resolve(), args.work.resolve(), args.tcg, args.fault)
    elif args.restart:
        restart(args.kernel.resolve(), args.work.resolve(), args.tcg, args.restart)
    elif args.domains:
        translated(args.kernel.resolve(), args.work.resolve(), args.tcg, args.domains, args.control)
    else:
        many(args.kernel.resolve(), args.work.resolve(), args.tcg, args.control)
