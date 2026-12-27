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
    symbols = subprocess.check_output(["nm", "-SnC", kernel], text=True)
    start, end = [int(re.search(rf"^(\w+) T __text_{name}$", symbols, re.M)[1], 16)
                  for name in ("start", "end")]
    # The terminating newline follows the journal commit. Stopping QEMU at
    # the first hex digit can tear an otherwise valid record.
    complete = re.compile(r" trace=((?:0x[0-9a-f]+ ){1,8})\r?\n")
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
                     until=complete)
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
        assert words[3] == 8 and any(words[9:21])
        assert record[232:240] == b"TEXTREL1"
        trace = tuple(int(pc, 16) for pc in complete.search(serial)[1].split())
        assert words[21:29] == trace + (0,) * (8 - len(trace))
        assert max(words[2], *trace) < end - start
        caller = "panic" if reason == 256 else "exception"
        match = re.search(rf"^(\w+) (\w+) t voryael_kernel::crash::{caller}$", symbols, re.M)
        base, size = (int(value, 16) for value in match.groups())
        assert base < start + trace[0] <= base + size, (caller, trace)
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
                        "-DMANY_CHILDREN", "-DQUEUE_LENGTH=13",
                        ROOT / "tools/fixtures/ipc_pair.c", "-o", binary], check=True)
        for cpus in (1, 2, 4, 8, 16, 32):
            serial = run(work, [("sender", binary), ("receiver", binary)],
                          [f"[smp] online={cpus}", "[smp] frame exhaustion and reclamation passed",
                           "[memory] kernel W^X, RO aliases, NX direct map",
                          "[ipc] service=2 status=270",
                          "[runelf] user fault vector=14", "[ipc] service=1 status=0"],
                         entry="coretest ipc-pair", mode="max-procs=38 max-messages=13",
                         cpus=cpus, kernel=kernel)
            children = re.search(r"\[ipc\] child peak=36 concurrent waves=(\d+) remote=(\d+) "
                                 r"parent turns with child loan=(\d+)", serial)
            assert children and all((int(n) > 0) == (cpus > 1) for n in children.groups()), serial[-1400:]
            peer = re.search(r"\[ipc\] child peak=1 concurrent waves=0 remote=(\d+) ", serial)
            assert peer and (int(peer[1]) > 0) == (cpus > 1), serial[-1400:]
            frames = re.search(r"service frames before=(\d+) after=(\d+)", serial)
            assert frames and frames[1] == frames[2], serial[-1400:]
            print(children[0], frames[0])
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
        for cpu, feature in [("max", "AVX"), ("max,-avx", "SSE"), ("qemu64", "SSE")]:
            run(work, [("xstate", state)], [feature + " preserved", "[runelf] status=0",
                "Thread migration and remote fault passed",
                "[cpu] WP SMEP SMAP" if cpu == "max" else "[cpu] WP", "[clock] HPET 64-bit"],
                entry="zenapp", cpus=2, kernel=kernel, cpu=cpu)
        pressure = work / "pressure"
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding", "-DDENSE",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/pressure.c", "-o", pressure], check=True)
        # A 128 MiB commit used to exhaust 256 MiB guests because the
        # compositor arena was reserved at link time. Keep a real OOM gate.
        for ram, status in [(384, 0), (256, 0), (192, 0), (128, 517)]:
            serial = run(work, [("pressure", pressure)], ["committing extents",
                         f"[runelf] status={status}"], entry="coretest zenapp", cpus=2,
                         kernel=kernel, ram=ram)
            free = re.search(r"native frames before=(\d+) after=(\d+)", serial)
            assert free and int(free[1]) > 1024 and free[1] == free[2], serial[-1200:]
            print(f"PASS: {ram} MiB {free[0]}")
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/pressure.c", "-o", pressure], check=True)
        serial = run(work, [("pressure", pressure)], ["committing extents", "[runelf] status=0"],
                     entry="coretest zenapp", cpus=2, kernel=kernel, ram=96)
        free = re.search(r"native frames before=(\d+) after=(\d+)", serial)
        assert free and int(free[1]) > 1024 and free[1] == free[2], serial[-1200:]
        print(f"PASS: 96 MiB sparse {free[0]}")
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
