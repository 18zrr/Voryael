"""Boot varied firmware, interrupt and clock paths on private QEMU media."""
import argparse
import calendar
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
from make_iso import build
from test_desktop_polish import boot, scsi_cd
from test_installer import wait
from test_native_run import native_media


def clocks(kernel, work):
    """Run a v1 program across two CPUs and check both clock fallback paths."""
    root = Path(__file__).resolve().parents[1]
    work.mkdir(parents=True, exist_ok=False)
    app = work / "clock"
    subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding", "-DCLOCKS",
                    "-mno-red-zone", "-fno-stack-protector", "-I", root / "userland/include",
                    root / "tools/fixtures/kernel_timing.c", "-o", app], check=True)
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

    def walk(addr):
        entry = root
        writable, user, execute = True, True, True
        address = 0x000ffffffffff000
        for shift in (39, 30, 21, 12):
            slot = (entry & address) + ((addr >> shift) & 511) * 8
            entry = int(monitor(f"xp /1gx {slot:#x}").split(":")[1].strip(), 16)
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
    hhdm = int(re.search(r"hhdm=(0x[0-9a-f]+)", (work / "serial").read_text())[1], 16)
    loads = [s.split() for s in subprocess.check_output(["readelf", "-lW", kernel], text=True)
             .splitlines() if s.lstrip().startswith("LOAD")]
    assert len(loads) == 4
    for row in loads:
        start, size = int(row[2], 16), int(row[5], 16)
        flags = "".join(row[6:-1])
        for addr in [start, start + size - 1]:
            phys, writable, execute = walk(addr)
            assert (writable, execute) == ("W" in flags, "E" in flags), lines
            assert walk(phys) is None
            assert walk(hhdm + phys) == (phys, writable, False), lines
    (work / "permissions").write_text("\n".join(lines) + "\n")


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
        wait(work, " flush=6", 31, timeout=30)
        after = frames(2)
    finally:
        for tid, allowed in previous.items():
            os.sched_setaffinity(tid, allowed)
    assert before == after
    log = (work / "serial").read_text()
    assert log.count("frame exhaustion and reclamation passed") == 2
    for total, flush in [(512, 3), (1024, 6)]:
        jobs = re.findall(rf"apic=(\d+) jobs={total}/{total} preemptions=(\d+) flush={flush}\n", log)
        assert len({apic for apic, _ in jobs}) == len(jobs) == 31
        assert all(int(switches) >= total // 256 for _, switches in jobs)
    print(f"PASS: BSP on host CPU {host[0]}, 31 APs on {host[-1]}, 1024 jobs/lane, {before} frames restored")


def verify(kernel, work, machine, cpus, ram, kvm, uefi, pic=False):
    work.mkdir(parents=True, exist_ok=False)
    firmware = Path(os.environ["LIMINE_DIR"])
    config = work / "limine.conf"
    config.write_text("timeout: 0\n/Kernel test\n    protocol: limine\n"
                      "    kernel_path: boot():/kernel.bin\n    resolution: 1024x768x32\n"
                      "    cmdline: voryael coretest" + (" noioapic" if pic else "") + "\n")
    iso = work / "platform.iso"
    build(iso, [("limine.conf", config), ("kernel.bin", kernel),
                *((n, firmware / n) for n in ("limine-bios.sys", "limine-bios-cd.bin",
                                              "limine-uefi-cd.bin"))])
    args = ["-M", machine, "-smp", str(cpus), "-m", str(ram), "-no-shutdown",
            "-accel", "kvm" if kvm else "tcg,thread=multi", "-cpu", "host" if kvm else "qemu64"]
    if uefi:
        ovmf = Path("/usr/share/edk2/x64")
        shutil.copyfile(ovmf / "OVMF_VARS.4m.fd", work / "vars.fd")
        args += ["-drive", f"if=pflash,readonly=on,format=raw,file={ovmf}/OVMF_CODE.4m.fd",
                 "-drive", f"if=pflash,format=raw,file={work}/vars.fd"]
    media = scsi_cd(iso) if uefi and kvm else None
    with boot(iso, work, None, args, boot_media=media, boot_timeout=120) as vm:
        text = (work / "serial").read_text(errors="replace")
        assert f"[smp] online={cpus}\n" in text and "frame exhaustion and reclamation passed" in text
        assert " unmanaged pages=0\n" in text
        pages = int(re.search(r"\[memory\] buddy pages=(\d+)", text)[1])
        assert (ram - 256) * 256 < pages < ram * 256, (ram, pages)
        assert ("[irq] IOAPIC PIT + PS/2" in text) == (not pic)
        if pic:
            assert "[clock] PIT 100 Hz" in text
        permissions(vm, work, kernel)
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
        wait(work, "acpi rsdp=", timeout=10)
        vm.shot().save(work / "desktop.png")
        vm.cmd("system_powerdown")
        wait(work, "[power] fixed power button", timeout=10)
        wait(work, "Shutting down Voryael", timeout=10)
        assert vm.cmd("query-status")["status"] == "shutdown"
    print("PASS:", machine, cpus, ram, "KVM" if kvm else "TCG", "UEFI" if uefi else "BIOS",
          "SCSI CD" if media else "ATAPI CD", "PIC" if pic else "IOAPIC",
          "coretest + power button + S5")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--kvm", action="store_true")
    args = parser.parse_args()
    verify(args.kernel.resolve(), args.work.resolve() / "pic", "pc,hpet=off", 2, 384, False, False, True)
    verify(args.kernel.resolve(), args.work.resolve() / "ioapic", "pc", 2, 768, False, False)
    if args.kvm:
        clocks(args.kernel.resolve(), args.work.resolve() / "clocks")
        for i, count in enumerate([1, 2, 4, 8, 16, 32]):
            verify(args.kernel.resolve(), args.work.resolve() / str(count),
                   "q35" if i % 2 else "pc", count,
                   [512, 768, 1024, 2048, 4096, 6144][i], True, i in [1, 2, 5])
