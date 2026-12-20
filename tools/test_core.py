"""Verify Limine SMP, frame reuse, IPC protection and serial crash records."""
import argparse
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import zlib

from test_native_run import ROOT, run


def crash_tests(kernel, work, evidence):
    note = subprocess.check_output(["readelf", "-n", kernel], text=True)
    build_id = re.search(r"Build ID: ([a-f0-9]{40})", note)[1]
    evidence.mkdir(parents=True, exist_ok=False)
    journal = evidence / "crash.bin"
    with journal.open("xb") as f:
        f.write(b"VCRASH01")
        f.truncate(1 << 20)
    devices = ["-object", f"memory-backend-file,id=log,mem-path={journal.resolve()},size=1M,share=on",
               "-device", "ivshmem-plain,memdev=log"]
    previous = None
    for sequence, (entry, reason) in enumerate([
            ("panic-test", 256), ("exception-test", 6), ("double-fault-test", 8)], 1):
        detail = "rust at=lib.rs:" if reason == 256 else f"vector={reason:#x} error=0x0 cs=0x8"
        serial = run(work, [], [f"[crash] journal previous={sequence-1}",
                     f"KERNEL PANIC build={build_id} {detail}", " events=0x"],
                     entry=entry, cpus=2, kernel=kernel, extra_args=devices,
                     until="trace=0x" if reason == 256 else " trace=")
        assert "redaction-canary" not in serial
        if reason == 6:
            assert " rip=0x" in serial
        (evidence / f"{entry}.log").write_text(serial)
        data = journal.read_bytes()
        assert data[:8] == b"VCRASH01" and b"redaction-canary" not in data
        offset = 256 if sequence % 2 else 512
        record = data[offset:offset+256]
        words = struct.unpack_from("<31Q", record)
        assert record[252:] == b"DONE" and zlib.crc32(record[:248]) == struct.unpack_from("<I", record, 248)[0]
        assert words[:2] == (sequence, reason) and record[48:68].hex() == build_id
        assert words[3] == 8 and any(words[9:21]) and (reason != 256 or words[21])
        if previous:
            assert data[768-offset:1024-offset] == previous
        previous = record
    # A corrupted newest slot must fall back to the untouched older one.
    torn = evidence / "torn.bin"
    torn.write_bytes(data[:270] + bytes([data[270] ^ 1]) + data[271:])
    devices[1] = devices[1].replace(str(journal.resolve()), str(torn.resolve()))
    run(work, [], ["[crash] journal previous=2"], kernel=kernel, extra_args=devices, entry="")
    print("PASS: file-backed redacted crash records, rotation, CRC and recovery")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path, help="linked native-run Limine kernel")
    parser.add_argument("--evidence", type=Path, help="new directory for crash records")
    args = parser.parse_args()
    kernel = args.kernel.resolve()
    loads = [s for s in subprocess.check_output(["readelf", "-lW", kernel], text=True).splitlines()
             if s.strip().startswith("LOAD")]
    assert len(loads) == 4 and all("RWE" not in s for s in loads), loads
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        binary = work / "service"
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/ipc_pair.c", "-o", binary], check=True)
        for cpus in (1, 2, 4, 8, 16, 32):
            serial = run(work, [("sender", binary), ("receiver", binary)],
                          [f"[smp] online={cpus}", "[smp] frame exhaustion and reclamation passed",
                           "[memory] kernel W^X, RO aliases, NX direct map",
                          "[ipc] service=2 status=270",
                          "[runelf] user fault vector=14", "[ipc] service=1 status=0"],
                         entry="coretest ipc-pair", cpus=cpus, kernel=kernel)
            rows = re.findall(r"\[smp\] apic=(\d+) jobs=(\d+)/(\d+) preemptions=(\d+) flush=(\d+)", serial)
            placed = re.search(r"\[ipc\] parallel slices=(\d+) placement mask=0x([a-f0-9]+)", serial)
            assert placed and (int(placed[1]) > 0) == (cpus > 1), serial[-1200:]
            assert int(placed[2], 16) == ((1 << cpus) - 2 if cpus > 1 else 1), placed[0]
            print(placed[0])
            assert re.search(r"user fault vector=14 build=[0-9a-f]{40} cpl=0x3 error=0x7\b", serial)
            assert len({r[0] for r in rows}) == len(rows) == cpus, rows
            for slot, (_, first, second, switches, flushes) in enumerate(rows):
                assert int(first) == 512, rows
                assert int(second) == (512 if slot else 0), rows
                assert int(flushes) == (3 if slot else 0), rows
                assert int(switches) >= (2 if slot else 0), rows
            print(f"{cpus} CPUs (APIC ID, two workload counters, switches, flushes): {rows}")
        state = work / "xstate"
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/xstate.c", "-o", state], check=True)
        for cpu, feature in [("max", "AVX"), ("qemu64", "SSE")]:
            run(work, [("xstate", state)], [feature + " preserved", "[runelf] status=0",
                "Thread migration and remote fault passed",
                "[cpu] WP SMEP SMAP" if cpu == "max" else "[cpu] WP", "[clock] HPET 64-bit"],
                entry="zenapp", cpus=2, kernel=kernel, cpu=cpu)
        pressure = work / "pressure"
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/pressure.c", "-o", pressure], check=True)
        for ram, status in [(384, 0), (256, 517)]:
            serial = run(work, [("pressure", pressure)], ["committing extents",
                         f"[runelf] status={status}"], entry="coretest zenapp", cpus=2,
                         kernel=kernel, ram=ram)
            free = re.search(r"native frames before=(\d+) after=(\d+)", serial)
            assert free and int(free[1]) > 1024 and free[1] == free[2], serial[-1200:]
            print(f"PASS: {ram} MiB {free[0]}")
        crash_tests(kernel, work, args.evidence or work / "crash")
        run(work, [], ["stalls=1", "event=8 value=500"], entry="watchdog-test", cpus=2, kernel=kernel)
        # A scalar query cannot return to a noncanonical RSP. The kernel
        # must retire the offending address space and start the desktop.
        bad = work / "bad-stack"
        subprocess.run(["cc", "-nostdlib", "-no-pie", "-x", "assembler", "-", "-o", bad],
                       text=True, input=".global _start\n_start: mov $-1,%rsp; xor %eax,%eax; syscall; ud2\n",
                       check=True)
        run(work, [("bad-stack", bad)], ["[runelf] status=269"], entry="zenapp", kernel=kernel)
        serial = run(work, [], ["[smp] worker window unavailable"], entry="nosmp coretest",
                     cpus=4, kernel=kernel)
        assert "[smp] online=" not in serial


if __name__ == "__main__":
    main()
