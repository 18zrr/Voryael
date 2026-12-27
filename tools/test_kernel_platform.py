"""Boot varied firmware, interrupt and clock paths on private QEMU media."""
import argparse
import calendar
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import time
from make_iso import build
from test_desktop_polish import boot, scsi_cd
from test_installer import wait
from test_native_run import native_media


def clock_fixture(work):
    root = Path(__file__).resolve().parents[1]
    app = work / "clock"
    subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding", "-DCLOCKS",
                    "-mno-red-zone", "-fno-stack-protector", "-I", root / "userland/include",
                    root / "tools/fixtures/kernel_timing.c", "-o", app], check=True)
    return app


def clocks(kernel, work):
    """Run a v1 program across two CPUs and check both clock fallback paths."""
    work.mkdir(parents=True, exist_ok=False)
    app = clock_fixture(work)
    iso = native_media(work, [("clock", app)], "zenapp", "", kernel)
    samples = {}
    for profile, machine in (("normal", "pc"), ("no-hpet", "pc,hpet=off")):
        folder = work / profile
        folder.mkdir()
        args = ["-m", "1024", "-machine", machine, "-cpu", "host,migratable=off", "-accel", "kvm", "-smp", "2"]
        with boot(iso, folder, None, args):
            serial = (folder / "serial").read_text()
        assert "[runelf] status=0\n" in serial and "[smp] online=2\n" in serial, serial[-1500:]
        row = {k: int(v) for k, v in re.findall(r"^([a-z_]+)=(\d+)$", serial, re.M)}
        row["source"] = re.search(r"^\[clock\] (.+)$", serial, re.M)[1]
        hz = row["crystal"] * row["numerator"] // row["denominator"] if row["denominator"] else 0
        if row["invariant"] and 1_000_000 <= hz <= 20_000_000_000:
            assert row["source"] == "invariant TSC" and abs(row["tsc"] / hz - .25) < .02, row
        elif profile == "no-hpet":
            assert row["source"] == "PIT 100 Hz" and row["resolution"] == 10_000_000, row
        else:
            assert row["source"] == "HPET 64-bit" and row["resolution"] < 10_000_000, row
        epoch = calendar.timegm((2026, 12, 31, 23, 59, 38))  # boot() RTC
        assert 0 <= row["wall"] // 10**9 - epoch <= 15, row
        assert row["ticks"] == 25 and 230_000_000 <= row["mono"] <= 270_000_000, row
        assert abs(row["wall_delta"] - row["mono"]) < 1_000_000, row
        samples[profile] = row
        print("PASS: 32 affinity changes, RTC and monotonic clocks:", profile, row)
    (work / "measurements.json").write_text(json.dumps(samples, indent=2) + "\n")


def permissions(vm, work, kernel):
    """Read guest physical tables, including NX inherited from upper levels."""
    def monitor(line):
        return vm.cmd("human-monitor-command", **{"command-line": line})

    regs = monitor("info registers")
    (work / "registers").write_text(regs)
    root = int(re.search(r"CR3=([0-9a-f]+)", regs)[1], 16)
    assert int(re.search(r"CR0=([0-9a-f]+)", regs)[1], 16) & (1 << 16)
    assert int(re.search(r"EFER=([0-9a-f]+)", regs)[1], 16) & (1 << 11)
    lines = []

    def page_words(cmd, addr):
        dump = monitor(f"{cmd} /512gx {addr:#x}")
        values = [int(x, 16) for line in dump.splitlines() for x in line.split(":")[1].split()]
        assert len(values) == 512
        return values

    # Only inspect stable supervisor mappings. Read each table once, even
    # when checking a full pair of 128 KiB worker stacks on all 31 APs.
    pages = {}

    def walk(addr):
        entry = root
        writable, user, execute = True, True, True
        address = 0x000ffffffffff000
        for shift in (39, 30, 21, 12):
            table = entry & address
            if table not in pages:
                pages[table] = page_words("xp", table)
            entry = pages[table][(addr >> shift) & 511]
            if not entry & 1:
                return None
            writable &= bool(entry & 2)
            user &= bool(entry & 4)
            execute &= not entry >> 63
            if shift == 12 or entry & 128:
                mask = (1 << shift) - 1
                phys = (entry & address & ~mask) | (addr & mask)
                lines.append(f"{addr:#x} -> {phys:#x} W={writable} U={user} X={execute}")
                assert not user and not (writable and execute), lines[-1]
                return phys, writable, execute

    assert walk(0xb8000) is None and walk(0x400000) is None
    # Derive the slide from the actual BSP IDTR. Inspect Limine's responses
    # through the hypervisor; the guest must not log randomized bases.
    symbols = subprocess.check_output(["nm", "-nC", kernel], text=True)
    def symbol(name):
        return int(re.search(r"^([0-9a-f]+) \w " + re.escape(name) + "$", symbols, re.M)[1], 16)

    def read_word(addr):
        return int(monitor(f"x /1gx {addr:#x}").split(":")[1].strip(), 16)

    slide = int(re.search(r"IDT=\s+([0-9a-f]+)", regs)[1], 16) - symbol("voryael_kernel::interrupt::IDT")
    assert 0 <= slide < (1 << 31) and slide % 4096 == 0
    hhdm = read_word(read_word(symbol("limine_hhdm_request") + slide + 40) + 8)
    image = read_word(symbol("limine_kernel_address_request") + slide + 40)
    base = read_word(image + 16)
    serial = (work / "serial").read_text()
    assert f"{hhdm:x}" not in serial and f"{base:x}" not in serial
    assert not re.search(r"\b0xffff[89a-f][0-9a-f]{11}\b", serial, re.I)
    cr4 = int(re.search(r"CR4=([0-9a-f]+)", regs)[1], 16)
    assert all(bool(cr4 & (1 << bit)) == (feature in serial)
               for bit, feature in [(20, "SMEP"), (21, "SMAP")])
    assert not cr4 & ((1 << 16) | (1 << 17))
    loads = [s.split() for s in subprocess.check_output(["readelf", "-lW", kernel], text=True)
             .splitlines() if s.lstrip().startswith("LOAD")]
    assert len(loads) == 4 and base == int(loads[0][2], 16) + slide
    assert walk(base)[0] == read_word(image + 8)
    # Check live CPU state after the frame exhaustion exercise. An AP must
    # retain its own page, including when returning from another CR3.
    all_regs = monitor("info registers -a")
    (work / "registers-all").write_text(all_regs)
    tables = re.findall(r"IDT=\s+([0-9a-f]+)\s+([0-9a-f]+)", all_regs)
    tss = [int(x, 16) for x in re.findall(r"TR =\w+ ([0-9a-f]+)", all_regs)]
    assert len(set(tss)) == len(tss) == len(tables) == len(vm.cmd("query-cpus-fast"))
    assert int(tables[0][0], 16) == symbol("voryael_kernel::interrupt::IDT") + slide
    occupied = set()
    for cpu, (addr, limit) in enumerate(tables):
        addr = int(addr, 16)
        assert int(limit, 16) == 4095
        phys, _, execute = walk(addr)
        last, _, last_execute = walk(addr + 4095)
        assert not execute and not last_execute and last == phys + 4095
        assert phys // 4096 not in occupied
        if cpu:
            assert addr == hhdm + phys and not phys % 4096
        occupied.update([phys // 4096, last // 4096])
        words = page_words("x", addr)
        if not cpu:
            boot_idt = words
            assert (boot_idt[2 * 8] >> 32) & 7 == 1
        assert words == boot_idt
        lines.append(f"CPU {cpu}: private IDT identical to BSP")
    for row in loads:
        start, size = int(row[2], 16) + slide, int(row[5], 16)
        flags = "".join(row[6:-1])
        for addr in [start, start + size - 1]:
            phys, writable, execute = walk(addr)
            assert (writable, execute) == ("W" in flags, "E" in flags), lines
            assert walk(phys) is None
            assert walk(hhdm + phys) == (phys, writable, False), lines
    # Read RSP0 and IST1 from the live TSS, independently of Rust's layout.
    guards = [read_word(t + field) + 16 - size for t in tss for field, size in [(4, 65536), (36, 16384)]]
    assert len(set(guards)) == 2 * len(tss)
    guards.append(symbol("boot_stack_guard") + slide + 4096)
    guards.extend(symbol("voryael_kernel::task::STACKS") + slide + 4096 + i * (131072 + 4096)
                  for i in range(3))
    for start in guards:
        assert not start % 4096 and walk(start - 1) is None
        phys, writable, execute = walk(start)
        assert writable and not execute and walk(hhdm + phys - 1) is None
        lines.append(f"guard below {start:#x} absent in image and direct map")
    # Native-run slot 509: APIC, scratch, then two guarded reservations
    # per CPU. Both BSP slots are vacant. Any extension must cover both
    # lanes completely; compact stacks occupy the top eight pages.
    window = 0xffff000000000000 | (509 << 39)
    for cpu in range(len(tables)):
        sizes = []
        for lane in range(2):
            guard = window + (2 + 33 * (cpu * 2 + lane)) * 4096
            assert walk(guard) is None
            count = 0
            for page in range(1, 33):
                mapped = walk(guard + page * 4096)
                if mapped is None:
                    assert not count
                    continue
                phys, writable, execute = mapped
                assert writable and not execute and phys // 4096 not in occupied
                occupied.add(phys // 4096)
                count += 1
            sizes.append(count)
        assert sizes[0] == sizes[1]
        assert sizes[0] in ({0} if not cpu else {32} if cpu == 1 else {8, 32})
        lines.append(f"CPU {cpu}: guarded worker stacks {sizes} pages")
    (work / "permissions").write_text("\n".join(lines) + "\n")
    return base, hhdm


def packed_workers(vm, work):
    """Keep the BSP running while all 31 APs time-share one host CPU."""
    host = sorted(os.sched_getaffinity(0))
    rows = vm.cmd("query-cpus-fast")
    assert len(rows) == 32 and len(host) >= 2
    previous = {row["thread-id"]: os.sched_getaffinity(row["thread-id"]) for row in rows}

    def frames(count):
        vm.enter("kstats")
        wait(work, "[stats] ns=", count, timeout=10)
        values = re.findall(r"free_frames=(\d+) stalls=0", (work / "serial").read_text())
        assert len(values) == count
        return int(values[-1])

    before = frames(1)
    try:
        for row in rows:
            target = host[0] if row["cpu-index"] == 0 else host[-1]
            os.sched_setaffinity(row["thread-id"], {target})
        vm.enter("coretest")
        wait(work, " remaps=3", 62, timeout=30)
        after = frames(2)
    finally:
        for tid, allowed in previous.items():
            os.sched_setaffinity(tid, allowed)
    assert before == after
    log = (work / "serial").read_text()
    assert log.count("frame exhaustion and reclamation passed") == 2
    counters = {}
    for total in (512, 1024):
        jobs = re.findall(rf"apic=(\d+) jobs={total}/{total} preemptions=(\d+) flush=(\d+) remaps=3\n", log)
        assert len({apic for apic, _, _ in jobs}) == len(jobs) == 31
        for apic, switches, flush in jobs:
            assert int(switches) >= total // 256 and int(flush) >= counters.get(apic, 0) + 3
            counters[apic] = int(flush)
    print(f"PASS: BSP on host CPU {host[0]}, 31 APs on {host[-1]}, 1024 jobs/lane, {before} frames restored")


def media_config(kernel, work, cmdline, uefi, kvm):
    """Keep the same loader and private variable store across firmware gates."""
    firmware = Path(os.environ["LIMINE_DIR"])
    config = work / "limine.conf"
    config.write_text("timeout: 0\n/Kernel test\n    protocol: limine\n"
                      "    kaslr: yes\n    randomise_hhdm_base: yes\n"
                      "    kernel_path: boot():/kernel.bin\n    resolution: 1024x768x32\n"
                      f"    cmdline: voryael {cmdline}\n")
    iso = work / "platform.iso"
    build(iso, [("limine.conf", config), ("kernel.bin", kernel),
                *((n, firmware / n) for n in ("limine-bios.sys", "limine-bios-cd.bin",
                                              "limine-uefi-cd.bin"))])
    args = []
    if uefi:
        ovmf = Path("/usr/share/edk2/x64")
        shutil.copyfile(ovmf / "OVMF_VARS.4m.fd", work / "vars.fd")
        args += ["-drive", f"if=pflash,readonly=on,format=raw,file={ovmf}/OVMF_CODE.4m.fd",
                 "-drive", f"if=pflash,format=raw,file={work}/vars.fd"]
    media = scsi_cd(iso) if uefi and kvm else None
    return iso, args, media


def power(kernel, work, kvm):
    """Observe the actual PM1, i8042 and CF9 transactions in QEMU."""
    from bench_kernel import digest
    from test_apps_stage import type_line
    work.mkdir(parents=True, exist_ok=False)
    evidence = []
    for machine in ("pc", "q35"):
        for uefi, op in ((False, "cycle"), (True, "cycle"), (False, "duplicate"), (False, "bad-aml")):
            d = work / (machine + ("-uefi-" if uefi else "-bios-") + op)
            d.mkdir()
            iso, args, media = media_config(kernel, d, "", uefi, kvm)
            args += ["-M", machine, "-smp", "2", "-cpu", "host" if kvm else "max",
                     "-accel", "kvm" if kvm else "tcg,thread=multi", "-no-shutdown",
                     "-trace", f"file={d}/trace"]
            if op != "cycle":
                extra = d / "extra.bin"
                extra.write_bytes(bytes(80) if op == "duplicate" else b"\x08\\_S5_\x12\x04\x02\x00\x01")
                signature = "FACP" if op == "duplicate" else "SSDT"
                args += ["-acpitable", f"sig={signature},rev=1,data={extra}"]
            base = 0xb000 if machine == "pc" and uefi else 0x600
            reset = (0x64, 0xfe, 1, "i8042-cmd") if machine == "pc" else (0xcf9, 15, 1, "lpc-reset-control")
            with boot(iso, d, None, args, boot_media=media, boot_timeout=150) as vm:
                serial = d / "serial"
                text = serial.read_text()
                assert ("firmware S5 power control ready" in text) == (op == "cycle")
                assert (f"PM1 control={base+4:#x} button=true" in text) == (op != "duplicate")
                if op == "bad-aml":
                    assert "unsupported or invalid AML" in text
                def trace(on):
                    vm.cmd("trace-event-set-state", name="memory_region_ops_write", enable=on)
                if op == "cycle":
                    trace(True)
                    type_line(vm, "restart")
                    wait(d, "Restarting Voryael", timeout=15)
                    # Check that a new kernel actually reached the shell.
                    trace(False)
                    wait(d, "voryael> ", 2, timeout=150)
                    assert serial.read_text().count("[boot] limine active=0x1") == 2
                    vm.keys("meta_l-ret")
                trace(True)
                if op == "duplicate":
                    type_line(vm, "shutdown")
                else:
                    vm.cmd("system_powerdown")
                    wait(d, "[power] fixed power button", timeout=10)
                wait(d, "Shutting down Voryael", timeout=15)
                if op == "duplicate":
                    time.sleep(.5)
                    state = vm.cmd("query-status")["status"]
                    assert state == "running", state
                else:
                    state = vm.wait_shutdown()
            writes = [(int(addr, 16), int(value, 16), int(width), name)
                      for addr, value, width, name in re.findall(
                          r"addr (0x\w+) value (0x\w+) size (\d+) name '([^']+)'", (d / "trace").read_text())]
            assert writes
            # Firmware itself can access the same ports on the second
            # boot. Use the first reset, then the final guest PM1 writes.
            if op == "cycle":
                resets = [w for w in writes if w[:2] in ((0xcf9, 15), (0xcf9, 6), (0x64, 0xfe))]
                assert resets and resets[0] == reset, resets
            controls = [w for w in writes if w[3] in ("acpi-cnt", "acpi-evt")
                        or w[0] in (0x604, 0xb004, 0x4004)]
            expected = [(base, 0x100, 2, "acpi-evt"), (base+4, 1, 2, "acpi-cnt"),
                        (base+4, 0x2001, 2, "acpi-cnt")]
            assert controls[-3:] == ([] if op == "duplicate" else expected), controls[-12:]
            evidence.append(dict(machine=machine, uefi=uefi, kvm=kvm, op=op, kernel=digest(kernel),
                                 media=digest(iso), serial=digest(serial), trace=digest(d / "trace"),
                                 reset=reset if op == "cycle" else None, control=controls[-3:], state=state))
            (work / "power.json").write_text(json.dumps(evidence, indent=2) + "\n")
            print("PASS:", d.name, state, controls[-3:], flush=True)


def sensors(kernel, work, kvm):
    """Inject compiled SSDTs in disposable VMs. Observe the actual EC ports
    with a pair of write logs; these probes do not simulate sensor data."""
    from bench_kernel import digest
    from test_apps_stage import command
    work.mkdir(parents=True, exist_ok=False)
    asl = Path(__file__).with_name("fixtures") / "kernel_sensors.asl"
    subprocess.run([os.environ.get("IASL", "iasl"), "-p", work / "fixture", asl], check=True)
    ssdt = work / "fixture.aml"
    aml = ssdt.read_bytes()
    assert aml[:4] == b"SSDT" and sum(aml) % 256 == 0
    evidence = {}
    for mode in ("disabled", "mismatched", "timeout", "busy", "duplicate", "truncated"):
        d = work / mode
        d.mkdir()
        # This port fixture runs only under QEMU. Its status register either
        # never produces data or indicates a foreign, pending transaction.
        uefi = mode in ("disabled", "timeout", "truncated")
        iso, args, media = media_config(kernel, d, "" if mode == "disabled" else "ec-read", uefi, kvm)
        args += ["-machine", "pc", "-smp", "2", "-m", "512", "-accel",
                 "kvm" if kvm else "tcg,thread=multi", "-cpu", "host" if kvm else "max",
                 "-acpitable", f"file={ssdt}"]
        for name, port in (("command", 0x66), ("data", 0x62)):
            args += ["-chardev", f"file,id={name},path={d/name}",
                     "-device", f"isa-debugcon,chardev={name},iobase={port},readback={int(mode == 'busy')}"]
        ecdt = d / "ecdt.bin"
        ecdt.write_bytes(b"".join(struct.pack("<BBBBQ", 1, 8, 0, 1, port) for port in (0x66, 0x62))
                         + struct.pack("<IB", 8 if mode == "mismatched" else 7, 12) + b"\\_SB.ECT0\0")
        args += ["-acpitable", f"sig=ECDT,rev=1,data={ecdt}"]
        bad = mode in ("duplicate", "truncated")
        if bad:
            path = d / "extra.aml"
            path.write_bytes(b"\x08\\_S5_\x12\x04\x02\x00\x01" if mode == "duplicate" else aml[36:-1])
            args += ["-acpitable", f"sig=SSDT,rev=2,data={path}"]
        with boot(iso, d, None, args, boot_media=media, boot_timeout=120) as vm:
            info = command(vm, "acpi", "acpi: RSDP reported")
            text = (d / "serial").read_text()
            assert "PRIVATE-SERIAL" not in text
            if bad:
                assert "[acpi] unsupported or invalid AML" in text
                assert "firmware S5 power control ready" not in text and "[pcihp]" not in text
                assert "no supported AML sensors" in info
            else:
                assert "[acpi] AML blocks=2 " in text and "firmware S5 power control ready" in text
                armed = mode in ("busy", "timeout")
                dynamic = int(mode != "mismatched")
                assert f"AML probes=7 EC-backed={dynamic} sampling={str(armed).lower()}" in text, text
                for line in [
                    "battery BATA (firmware) discharging 25% remaining=10000mWh full=40000mWh design=50000mWh rate=9000mW voltage=11400mV",
                    "battery BATB (firmware) charging 75% remaining=5400mAh full=7200mAh design=8000mAh rate=?mA voltage=12100mV",
                    "battery BATC (firmware) absent",
                    "supply ACV0 (firmware) online",
                    "thermal TZVA (firmware) temperature=41.5C critical=100.0C",
                    f"thermal TZVB ({'EC' if dynamic else 'firmware'}) unavailable",
                    "thermal TZVC (firmware) unavailable",
                ]:
                    assert line in info, (mode, line, info)
                assert ("EC transaction incomplete" in text) == (mode == "timeout")
                if armed:
                    wait(d, "[sched] tick=", 3, timeout=12)
                    command(vm, "acpi", "thermal TZVB (EC) unavailable")
                vm.shot().save(d / "acpi.png")
            command(vm, "kstats", "stalls=0")
        writes = [(d / port).read_bytes() for port in ("command", "data")]
        assert writes == ([b"\x80", b"\x32"] if mode == "timeout" else [b"", b""]), (mode, writes)
        evidence[mode] = dict(uefi=uefi, kvm=kvm, kernel=digest(kernel), media=digest(iso),
                              serial=digest(d / "serial"), ssdt=digest(ssdt), ecdt=digest(ecdt),
                              writes=[b.hex() for b in writes])
        print("PASS: sensor", mode, "EC writes", writes)
    (work / "sensors.json").write_text(json.dumps(evidence, indent=2) + "\n")


def caret(kernel, work, kvm, counts, reference):
    """Measure an unchanged desktop and an explicitly launched Terminal.

    QMP screenshots and keyboard input are outside the measured intervals.
    Compare both blink phases, including after moving a pointer across them.
    """
    from PIL import ImageChops
    from bench_kernel import digest
    from qemu_cpu import CpuTime
    from test_apps_stage import command
    work.mkdir(parents=True, exist_ok=False)
    evidence = []
    for cpus in counts:
        d = work / str(cpus)
        d.mkdir()
        iso, args, _ = media_config(kernel, d, "", False, kvm)
        args += ["-machine", "pc", "-cpu", "host" if kvm else "max",
                 "-accel", "kvm" if kvm else "tcg,thread=multi", "-smp", str(cpus)]
        rtc = "base=2026-12-31T12:15:00,clock=vm"
        with boot(iso, d, None, args, rtc=rtc, open_terminal=False, boot_timeout=120) as vm:
            host = CpuTime(vm)
            samples = {}

            def interval(n):
                ticks = (d / "serial").read_text().count("[sched] tick=")
                wait(d, "[sched] tick=", ticks + n, timeout=30)

            def measure(stage):
                interval(2)
                start, t0 = time.monotonic(), host.sample()
                interval(5)
                t1, wall = host.sample(), time.monotonic() - start
                assert 3 < wall < 10, wall
                samples[stage] = dict(seconds=wall, vcpu_seconds=[b - a for a, b in zip(t0, t1)],
                                      busy_pct=round(100 * (sum(t1) - sum(t0)) / wall, 3))

            def pair(stage):
                a = vm.shot()
                for _ in range(10):
                    b = vm.shot()
                    box = ImageChops.difference(a, b).getbbox()
                    if box and (box[2] - box[0], box[3] - box[1]) == (2, 20):
                        # The default appearance adjusts the seed accent.
                        ink = [(40, (193, 179, 254))]
                        if a.crop(box).getcolors() == ink:
                            a, b = b, a
                        assert b.crop(box).getcolors() == ink, (stage, box, b.crop(box).getcolors())
                        assert a.crop(box).getcolors() == [(40, (16, 16, 24))], (stage, box)
                        a.save(d / f"{stage}-off.png")
                        b.save(d / f"{stage}-on.png")
                        return box, a, b
                    if box:
                        a = b
                raise AssertionError((stage, "missing 2x20 caret", box))

            measure("desktop")
            vm.shot().save(d / "startup.png")
            vm.keys("meta_l-ret")
            vm.move(20, 20)
            measure("terminal")
            rect, base, on = pair("prompt")
            assert rect == (208, 156, 210, 176), rect
            vm.move(rect[0] - 1, rect[1] + 1)
            overlap = vm.shot()
            overlap.save(d / "pointer.png")
            assert overlap.crop(rect).tobytes() not in (base.crop(rect).tobytes(), on.crop(rect).tobytes())
            vm.move(20, 20)
            restored, off2, on2 = pair("restored")
            assert rect == restored and base.tobytes() == off2.tobytes() and on.tobytes() == on2.tobytes()
            # Move the prompt into the dock's potential underlay. No
            # cached dock region can bring a stale caret back on hover.
            command(vm, "help", "Available")
            measure("scrolled")
            lower, _, _ = pair("lower")
            assert lower[1] > 490, lower
            vm.move(355, 726)
            interval(2)
            vm.shot().save(d / "hover.png")
            vm.move(20, 20)
            interval(2)
            assert pair("after-hover")[0] == lower
            info = command(vm, "frames", "scene ticks")
            counter = re.search(r" blinks=(\d+)", info)
            if not reference:
                assert counter and int(counter[1]) >= 30, info
            command(vm, "kstats", "stalls=0")
        evidence.append(dict(kernel=digest(kernel), media=digest(iso), serial=digest(d / "serial"),
                             reference=reference, kvm=kvm, cpus=cpus, samples=samples,
                             blinks=int(counter[1]) if counter else None,
                             images={p.name: digest(p) for p in sorted(d.glob("*.png"))}))
        (work / "caret.json").write_text(json.dumps(evidence, indent=2) + "\n")
        print("PASS:", cpus, "CPUs", {stage: v["busy_pct"] for stage, v in samples.items()},
              "blinks", evidence[-1]["blinks"], flush=True)


def frequency(kernel, work, kvm):
    """Cross-check TSC rates with a pinned CPL3 probe. No host MSR access."""
    from bench_kernel import digest
    from test_apps_stage import command
    work.mkdir(parents=True, exist_ok=False)
    app = clock_fixture(work)
    evidence = {}
    for mode, n, option in (("locked", 2, ""), ("allowed", 8, "cpu-epp"),
                            ("partial", 1, "cpu-epp nosmp")):
        d = work / mode
        d.mkdir()
        iso = native_media(d, [("clock", app)] if n > 1 else [], "zenapp" if n > 1 else "",
                           "power-test " + option, kernel)
        args = ["-m", "512", "-machine", "pc", "-cpu", "host" if kvm else "max,vendor=GenuineIntel",
                "-accel", "kvm" if kvm else "tcg,thread=multi", "-smp", str(max(n, 2))]
        with boot(iso, d, None, args, boot_timeout=120) as vm:
            path = d / "serial"
            text = path.read_text()
            check = re.search(rf"guarded MSR reads CPUs={n} GP=(\d+)", text)
            assert check and (not kvm or int(check[1]) == n), text[-1600:]
            cpl3 = {k: int(v) for k, v in re.findall(r"^([a-z_]+)=(\d+)$", text, re.M)}
            if n > 1:
                assert "[runelf] status=0\n" in text and cpl3["ticks"] == 25, text[-1500:]

            def sample():
                status = command(vm, "cpufreq", f"[frequency] online={n} policy=firmware")
                rows = [{k: int(v) if v != "-" else None for k, v in re.findall(r"(\w+)=(-|\d+)", row)}
                        for row in status.splitlines() if row.startswith("[freq]")]
                assert len(rows) == n, status
                for i, row in enumerate(rows):
                    assert row["cpu"] == i and row["EPP"] is None and row["APERF_per_mille"] is None, row
                    if n > 1:
                        assert row["base_MHz"] == (cpl3["base_mhz"] or None)
                        assert row["max_MHz"] == (cpl3["peak_mhz"] or None)
                return rows

            first = sample()
            assert all(row["TSC_kHz"] is None for row in first)
            reason = {"locked": "changes require cpu-epp at boot", "allowed": "autonomous HWP EPP unavailable",
                      "partial": "incomplete CPU set"}[mode]
            command(vm, "cpufreq turbo", "usage: cpufreq")
            for name in ("performance", "efficiency", "balanced"):
                command(vm, "cpufreq " + name, "cpufreq: " + reason)
            command(vm, "cpufreq restore", "[frequency] preference=restore" if mode == "allowed" else reason)
            wait(d, "[sched] tick=", path.read_text().count("[sched] tick=") + 2, timeout=15)
            second = sample()
            khz = [r["TSC_kHz"] for r in second]
            assert all(khz) and max(khz) / min(khz) < 1.03, khz
            if n > 1:
                expected = cpl3["tsc"] / (10 * cpl3["ticks"])
                assert all(abs(rate / expected - 1) < .05 for rate in khz), (khz, cpl3)
            vm.shot().save(d / "cpufreq.png")
            command(vm, "kstats", "stalls=0")
        evidence[mode] = dict(kernel=digest(kernel), media=digest(iso), binary=digest(app) if n > 1 else None,
                              serial=digest(path), screenshot=digest(d / "cpufreq.png"), kvm=kvm,
                              gp=int(check[1]), cpl3=cpl3, samples=[first, second])
        (work / "frequency.json").write_text(json.dumps(evidence, indent=2) + "\n")
        print("PASS:", mode, n, "CPUs", "GP", check[1], "TSC kHz", khz, flush=True)


def check_topology(vm, rows):
    """Compare every guest sibling and package bit to QMP's actual CPUs."""
    spec = sorted(vm.cmd("query-cpus-fast"), key=lambda c: c["cpu-index"])
    assert len(spec) == len(rows)
    for i, cpu in enumerate(spec):
        assert cpu["cpu-index"] == i
        props = cpu["props"]
        row = rows[i]
        assert row["package"] == props["socket-id"], (spec, rows)
        for field, names in (("socket", ("socket-id",)),
                             ("siblings", ("socket-id", "die-id", "cluster-id", "core-id"))):
            mask = sum(1 << j for j, peer in enumerate(spec)
                       if all(props.get(k) == peer["props"].get(k) for k in names))
            assert mask == row[field], (i, field, mask, row)
    return [c["props"] for c in spec]


def topology(kernel, work, kvm, topoext=False):
    """Include non-power-of-two core counts and masked CPUID fallback paths."""
    from bench_kernel import digest, fixture
    from test_apps_stage import command
    work.mkdir(parents=True, exist_ok=False)
    binary = fixture(work, "topology")
    iso = native_media(work, [("placement", binary)], "coretest zenapp", "", kernel)
    models = [("host", "host", 3, 2, (0xb, 0x1f))] if kvm else [
        ("structured", "max,vendor=GenuineIntel", 3, 2, (0xb, 0x1f)),
        ("intel", "max,vendor=GenuineIntel,cpuid-0xb=off,level=10", 2, 2, (4,)),
        ("amd", "max,family=21,topoext=off,cpuid-0xb=off,level=10", 4, 1, (0x80000008,)),
        ("missing", "max,family=23,topoext=off,cpuid-0xb=off,level=10", 4, 1, (0,)),
    ]
    if topoext:
        # QEMU 11 TCG filters CPUID.80000001:ECX.TOPOEXT. Never accept a
        # fallback in place of the requested extended AMD verification.
        models = [("extended", ("host" if kvm else "max") +
                   ",vendor=AuthenticAMD,family=23,topoext=on,cpuid-0xb=off,level=10,xlevel=0x8000001e",
                   2, 2, (0x8000001e,))]
    results = {}
    for name, model, cores, threads, leaves in models:
        d = work / name
        d.mkdir()
        n = cores * 2 * threads
        args = ["-m", "512", "-machine", "pc", "-cpu", model,
                "-accel", "kvm" if kvm else "tcg,thread=multi",
                "-smp", f"{n},sockets=2,cores={cores},threads={threads}"]
        with boot(iso, d, None, args, boot_timeout=120) as vm:
            text = (d / "serial").read_text()
            status = command(vm, "cpustat", f"[cpu] online={n} sample=1")
            rows = [{k: int(v, 0) for k, v in re.findall(r"(\w+)=([0-9a-fx]+)", line)}
                    for line in status.splitlines() if line.startswith("[topology]")]
            if name == "missing":
                spec = [c["props"] for c in sorted(vm.cmd("query-cpus-fast"), key=lambda c: c["cpu-index"])]
                assert len(rows) == len(spec) == n
                assert all(r["siblings"] == 1 << i and r["core"] == i and r["package"] == 0
                           and r["socket"] == (1 << n) - 1 for i, r in enumerate(rows)), rows
            else:
                spec = check_topology(vm, rows)
            assert all(i == r["cpu"] and r["leaf"] in leaves for i, r in enumerate(rows)), rows
            assert "[runelf] status=0\n" in text, text[-1500:]
            frames = re.search(r"native frames before=(\d+) after=(\d+)", text)
            assert frames and frames[1] == frames[2], text[-1500:]
            picks = list(map(int, re.search(r"^placements=(.+)$", text, re.M)[1].split()))
            balanced, efficient, fast, pinned, restored = picks
            moves = int(re.search(r"^moves=(\d+)$", text, re.M)[1])
            assert moves >= sum(a != b for a, b in zip(picks, picks[1:])), (moves, picks)
            assert pinned == n - 1 and efficient == 1, picks
            assert restored == (n - 1 if name == "missing" else 1), picks
            for other in (balanced, fast):
                assert threads <= other < n // 2, picks
                assert spec[other]["core-id"] != spec[0]["core-id"]
            command(vm, "kstats", "stalls=0")
        results[name] = dict(kernel=digest(kernel), media=digest(iso), binary=digest(binary),
                             serial=digest(d / "serial"), model=model, qmp=spec, cpus=rows,
                             choices=picks, migrations=moves)
        (work / "topology.json").write_text(json.dumps(results, indent=2) + "\n")
        print("PASS:", name, n, "CPUs", hex(rows[0]["leaf"]), "placements", picks, flush=True)


def idle(kernel, work, kvm, counts):
    """Compare local HLT counter deltas to distinct vCPU thread times.

    Guest TSC units are used solely for within-CPU fractions. The host
    observation excludes typing and the two explicit sampling broadcasts.
    """
    from bench_kernel import digest
    from qemu_cpu import CpuTime
    from test_apps_stage import command
    work.mkdir(parents=True, exist_ok=False)
    evidence = []
    for cpus in counts:
        d = work / str(cpus)
        d.mkdir()
        iso, args, _ = media_config(kernel, d, "", False, kvm)
        sockets = 2 if cpus >= 8 else 1
        threads = 2 if cpus >= 4 else 1
        cores = cpus // (sockets * threads)
        args += ["-machine", "pc", "-m", "512", "-cpu", "host" if kvm else "max,vendor=GenuineIntel",
                 "-accel", "kvm" if kvm else "tcg,thread=multi",
                 "-smp", f"{cpus},sockets={sockets},cores={cores},threads={threads}"]
        with boot(iso, d, None, args, boot_timeout=120) as vm:
            order = {c["thread-id"]: c["cpu-index"] for c in vm.cmd("query-cpus-fast")}
            host = CpuTime(vm)
            assert len(host.tasks) == cpus
            indices = [order[int(t.name)] for t in host.tasks]

            def sample(seq):
                text = command(vm, "cpustat", f"[cpu] online={cpus} sample={seq} units=local-TSC")
                result = [dict() for _ in range(cpus)]
                for tag, idx, parts in re.findall(r"^\[(idle|wake|topology)\] cpu=(\d+) (.+)$", text, re.M):
                    result[int(idx)][tag] = {k: int(v, 0) for k, v in re.findall(r"(\w+)=([0-9a-fx]+)", parts)}
                for row in result:
                    c = row["idle"]
                    assert len(c) == 5 and 0 < sum(c.values()) - c["total"] <= c["total"], c
                    assert len(row["wake"]) == 6 and len(row["topology"]) >= 3, row
                return result

            def interval(n=4):
                ticks = (d / "serial").read_text().count("[sched] tick=")
                wait(d, "[sched] tick=", ticks + n, timeout=30)

            interval(2)
            first = sample(1)
            spec = check_topology(vm, [r["topology"] for r in first])
            started, t0 = time.monotonic(), host.sample()
            interval()
            t1, wall = host.sample(), time.monotonic() - started
            second = sample(2)
            host_pct = [0] * cpus
            for i, a, b in zip(indices, t0, t1):
                host_pct[i] = round(100 * (b - a) / wall, 3)
            assert wall > 2 and max(host_pct[1:], default=0) < 15, (wall, host_pct)
            guest_pct = []
            for i, (a, b) in enumerate(zip(first, second)):
                assert a["topology"] == b["topology"]
                delta = {k: v - a["idle"][k] for k, v in b["idle"].items()}
                assert min(delta.values()) >= 0 and delta["total"] > 0
                busy = 2 * delta["total"] - sum(delta.values())
                assert 0 < busy < delta["total"], delta
                guest_pct.append(round(100 * busy / delta["total"], 4))
                wake = {k: v - a["wake"][k] for k, v in b["wake"].items()}
                assert min(wake.values()) >= 0 and wake["other"] == 0, wake
                if i == 0:
                    assert wake["timer"] >= 100 and wake["device"] > 0 and wake["sample"] == 0, wake
                    assert guest_pct[i] < 85, guest_pct
                else:
                    assert wake["sample"] == 1 and wake["timer"] == 0, wake
                    assert guest_pct[i] < 5, guest_pct
            # Run two lanes on every worker, then check that the broadcast
            # was distinguishable from queued work, TLB flushes and timers.
            command(vm, "coretest", "frame exhaustion and reclamation passed")
            third = sample(3)
            for i, (a, b) in enumerate(zip(second, third)):
                assert all(b["idle"][k] >= v for k, v in a["idle"].items())
                assert all(b["wake"][k] >= v for k, v in a["wake"].items())
                if i:
                    assert b["wake"]["tlb"] > a["wake"]["tlb"], (a, b)
                    assert b["wake"]["work"] + b["wake"]["timer"] > a["wake"]["work"] + a["wake"]["timer"], (a, b)
            command(vm, "kstats", "stalls=0")
            if cpus == 4:
                vm.launch("monitor")
                interval(3)
                vm.shot().save(d / "monitor.png")
                vm.keys("spc")
                vm.shot().save(d / "paused.png")
        evidence.append(dict(kernel=digest(kernel), media=digest(iso), serial=digest(d / "serial"),
                             kvm=kvm, cpus=cpus, sockets=sockets, threads=threads, cores=cores,
                             host_seconds=wall, host_busy_pct=host_pct, guest_busy_pct=guest_pct,
                             cpu_time=dict(source=host.source, before=t0, after=t1, indices=indices),
                             qmp=spec, samples=[first, second, third]))
        (work / "residency.json").write_text(json.dumps(evidence, indent=2) + "\n")
        print("PASS:", cpus, "CPUs", "host busy %", host_pct, "guest non-HLT %", guest_pct, flush=True)


def verify(kernel, work, machine, cpus, ram, kvm, uefi, pic=False):
    work.mkdir(parents=True, exist_ok=False)
    iso, args, media = media_config(kernel, work, "coretest" + (" noioapic" if pic else ""), uefi, kvm)
    args += ["-M", machine, "-smp", str(cpus), "-m", str(ram), "-no-shutdown",
             "-accel", "kvm" if kvm else "tcg,thread=multi", "-cpu", "host" if kvm else "qemu64"]
    with boot(iso, work, None, args, boot_media=media, boot_timeout=120) as vm:
        text = (work / "serial").read_text(errors="replace")
        assert f"[smp] online={cpus}\n" in text and "frame exhaustion and reclamation passed" in text
        assert " unmanaged pages=0\n" in text
        pages = int(re.search(r"\[memory\] buddy pages=(\d+)", text)[1])
        assert (ram - 256) * 256 < pages < ram * 256, (ram, pages)
        assert ("[irq] IOAPIC PIT + PS/2" in text) == (not pic)
        assert re.search(r"\[acpi\] AML blocks=1 objects=\d+ S3=true S4=true S5=true", text)
        assert "[acpi] firmware S5 power control ready" in text
        assert ("[acpi] PCIHP root slots=" in text) == machine.startswith("pc")
        assert ("[pcihp] PIIX4 slots=" in text) == machine.startswith("pc")
        if pic:
            assert "[clock] PIT 100 Hz" in text
        layout = permissions(vm, work, kernel)
        if kvm and cpus == 32:
            packed_workers(vm, work)
        if not pic and cpus in (1, 2):
            for n in (1, 2):
                vm.enter("kstats")
                wait(work, "[stats] ns=", n, timeout=10)
            stats = re.findall(r"\[stats\] ns=(\d+) ticks=(\d+) free_frames=\d+ stalls=0",
                               (work / "serial").read_text())
            (ns, tick), (end, last) = [tuple(map(int, row)) for row in stats]
            hz = (last - tick) * 1e9 / (end - ns)
            assert 90 <= hz <= 110, (stats, hz)
            print(f"PIT delivery: {hz:.1f} Hz")
        vm.enter("acpi")
        wait(work, "acpi: RSDP reported", timeout=10)
        vm.shot().save(work / "desktop.png")
        vm.cmd("system_powerdown")
        wait(work, "[power] fixed power button", timeout=10)
        wait(work, "Shutting down Voryael", timeout=10)
        vm.wait_shutdown()
    print("PASS:", machine, cpus, ram, "KVM" if kvm else "TCG", "UEFI" if uefi else "BIOS",
          "SCSI CD" if media else "ATAPI CD", "PIC" if pic else "IOAPIC",
          "coretest + power button + S5")
    return layout


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--kvm", action="store_true")
    parser.add_argument("--power", action="store_true", help="trace reset, PM1 writes and invalid firmware refusal")
    parser.add_argument("--sensors", action="store_true", help="SSDT injection and EC refusal (requires iasl)")
    parser.add_argument("--idle", action="store_true", help="verify CPU halt and wake accounting")
    parser.add_argument("--frequency", action="store_true", help="check TSC rate, MSR faults and policy refusal")
    parser.add_argument("--topology", action="store_true", help="check placement against QMP CPU properties")
    parser.add_argument("--amd-topoext", action="store_true", help="require AMD extended CPUID with --topology")
    parser.add_argument("--caret", action="store_true", help="compare rendered blink phases and vCPU times")
    parser.add_argument("--reference", action="store_true", help="allow the pre-optimization frames format with --caret")
    parser.add_argument("--cpus", type=int, nargs="+", choices=(1, 2, 4, 8, 16, 32))
    args = parser.parse_args()
    if args.reference and not args.caret:
        parser.error("--reference requires --caret")
    if args.amd_topoext and not args.topology:
        parser.error("--amd-topoext requires --topology")
    if args.power:
        power(args.kernel.resolve(), args.work.resolve(), args.kvm)
        raise SystemExit(0)
    if args.caret:
        caret(args.kernel.resolve(), args.work.resolve(), args.kvm, args.cpus or (1, 4), args.reference)
        raise SystemExit(0)
    if args.topology:
        topology(args.kernel.resolve(), args.work.resolve(), args.kvm, args.amd_topoext)
        raise SystemExit(0)
    if args.frequency:
        frequency(args.kernel.resolve(), args.work.resolve(), args.kvm)
        raise SystemExit(0)
    if args.sensors:
        sensors(args.kernel.resolve(), args.work.resolve(), args.kvm)
        raise SystemExit(0)
    if args.idle:
        counts = args.cpus or ([1, 2, 4, 8, 16, 32] if args.kvm else [1, 4, 8])
        idle(args.kernel.resolve(), args.work.resolve(), args.kvm, counts)
        raise SystemExit(0)
    layouts = [
        verify(args.kernel.resolve(), args.work.resolve() / "pic", "pc,hpet=off", 2, 384, False, False, True),
        verify(args.kernel.resolve(), args.work.resolve() / "ioapic", "pc", 2, 768, False, False),
    ]
    if args.kvm:
        clocks(args.kernel.resolve(), args.work.resolve() / "clocks")
        for i, count in enumerate([1, 2, 4, 8, 16, 32]):
            layouts.append(verify(args.kernel.resolve(), args.work.resolve() / str(count),
                                  "q35" if i % 2 else "pc", count,
                                  [512, 768, 1024, 2048, 4096, 6144][i], True, i in [1, 2, 5]))
        # Fewer populated buddy banks than CPUs. Repeat the two rounds
        # with all APs sharing one host CPU, keeping the normal join bound.
        layouts.append(verify(args.kernel.resolve(), args.work.resolve() / "32-small",
                              "pc", 32, 96, True, False))
    (args.work / "layouts.json").write_text(json.dumps(layouts, indent=2) + "\n")
    for label, addresses in zip(("kernel image", "direct map"), zip(*layouts)):
        assert len(set(addresses)) >= min(len(addresses), 4), layouts
        print(f"PASS: {len(set(addresses))} different {label} addresses in {len(layouts)} boots")
