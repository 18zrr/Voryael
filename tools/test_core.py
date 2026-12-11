"""Verify Limine SMP, frame reuse, IPC protection and serial crash records."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

from test_native_run import ROOT, run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path, help="linked native-run Limine kernel")
    args = parser.parse_args()
    kernel = args.kernel.resolve()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        binary = work / "service"
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/ipc_pair.c", "-o", binary], check=True)
        for cpus in (1, 2, 4, 8):
            serial = run(work, [("sender", binary), ("receiver", binary)],
                         [f"[smp] online={cpus}", "[smp] frame exhaustion and reclamation passed",
                          "[ipc] service=2 status=270",
                          "[runelf] user fault vector=14", "[ipc] service=1 status=0"],
                         entry="coretest ipc-pair", cpus=cpus, kernel=kernel)
            rows = re.findall(r"\[smp\] apic=(\d+) jobs=(\d+)/(\d+) preemptions=(\d+) flush=(\d+)", serial)
            assert re.search(r"user fault vector=14 build=[0-9a-f]{40} cpl=0x3 error=0x7\b", serial)
            assert len({r[0] for r in rows}) == len(rows) == cpus, rows
            for slot, (_, first, second, switches, flushes) in enumerate(rows):
                assert int(first) == 512, rows
                assert int(second) == (512 if slot else 0), rows
                assert int(flushes) == (3 if slot else 0), rows
                assert int(switches) >= (2 if slot else 0), rows
            print(f"{cpus} CPUs (APIC ID, two workload counters, switches, flushes): {rows}")
        note = subprocess.check_output(["readelf", "-n", kernel], text=True)
        build_id = re.search(r"Build ID: ([a-f0-9]{40})", note)[1]
        serial = run(work, [], [f"KERNEL PANIC build={build_id} rust at=lib.rs:"],
                     entry="panic-test", cpus=2, kernel=kernel, until="trace=0x")
        assert "redaction-canary" not in serial
        run(work, [], [f"KERNEL PANIC build={build_id} vector=0x6 error=0x0 cs=0x8",
                       " rip=0x"], entry="exception-test", cpus=2, kernel=kernel, until=" trace=")
        serial = run(work, [], ["[smp] worker window unavailable"], entry="nosmp coretest",
                     cpus=4, kernel=kernel)
        assert "[smp] online=" not in serial


if __name__ == "__main__":
    main()
