"""Repeat native fork, COW, TLS, migration and IPC to the same parent for 45 guest seconds."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import time

from bench_kernel import digest
from test_desktop_polish import boot
from test_native_run import ROOT, native_media


COUNTS = (1, 2, 4, 8, 16, 32)
SOURCE = ROOT / "tools/fixtures/family_load.c"
LIMITS = "max-procs=9 max-threads=5 max-messages=8"


def check_run(text, cpus):
    """Recompute the guest's ID sequence, return values and progress intervals."""
    assert f"[smp] online={cpus}\n" in text and "frame exhaustion and reclamation passed" in text
    assert not any(error in text for error in ("KERNEL PANIC", "child_error=", "user fault", "invalid limits"))
    assert "[runelf] status=0\n" in text and "voryael> " in text, text[-1800:]
    results = re.findall(r"^(batches|last|sum|duration)=(\d+)$", text, re.M)
    fields = {k: int(v) for k, v in results}
    assert len(fields) == len(results) == 4
    batches = fields["batches"]
    # One parent, eight children per batch and four worker threads per child.
    # Only successful forks advance the ID. The quota violation must not.
    assert 0 < batches and fields["last"] == 8 * batches + 1
    jobs = batches * 32
    assert fields["sum"] == jobs * (jobs + 1) // 2
    assert 4500 <= fields["duration"] < 9000
    previous = elapsed = 0
    for completed, tick in re.findall(r"^completed=(\d+)\nticks=(\d+)$", text, re.M):
        assert previous < int(completed) <= batches
        assert elapsed + 500 <= int(tick) <= fields["duration"]
        previous, elapsed = int(completed), int(tick)
    assert elapsed and fields["duration"] - elapsed <= 500
    stats = re.search(r"\[process\] forked=(\d+) peak=9 parallel rounds=(\d+)", text)
    assert stats and int(stats[1]) == batches * 8 and (int(stats[2]) > 0) == (cpus > 1)
    frames = re.search(r"native frames before=([1-9]\d*) after=(\d+)", text)
    assert frames and frames[1] == frames[2]
    return dict(fields, parallel=int(stats[2]), frames=int(frames[1]))


def verify(kernel, work, counts, tcg=False, pin=False):
    hosts = sorted(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else []
    if pin and len(hosts) < max(counts):
        raise ValueError("one allowed host CPU is required per vCPU for --pin")
    work.mkdir(parents=True, exist_ok=False)
    program = work / "load"
    subprocess.run(["cc", "-O2", "-ffreestanding", "-static", "-nostdlib", "-no-pie", "-mno-red-zone",
                    "-fno-stack-protector", "-I", ROOT / "userland/include", SOURCE, "-o", program], check=True)
    iso = native_media(work, [("load", program)], "coretest zenapp", LIMITS, kernel)
    records = dict(kernel=digest(kernel), iso=digest(iso), exe=digest(program), source=digest(SOURCE),
                   config=digest(work / "limine.conf"), tcg=tcg, host=hosts, pinned=pin, cases={})
    for n in counts:
        trial = work / str(n)
        trial.mkdir()
        args = ["-m", "192", "-smp", str(n), "-cpu", "max" if tcg else "host",
                "-accel", "tcg,thread=multi" if tcg else "kvm", "-no-reboot"]
        rows = []

        def place(vm, pid):
            rows.extend(sorted(vm.cmd("query-cpus-fast"), key=lambda row: row["cpu-index"]))
            assert [r["cpu-index"] for r in rows] == list(range(n))
            assert len({r["thread-id"] for r in rows}) == n
            if pin:
                for row, host in zip(rows, hosts):
                    tid = row["thread-id"]
                    assert Path(f"/proc/{pid}/task/{tid}").is_dir()
                    os.sched_setaffinity(tid, {host})
                    assert os.sched_getaffinity(tid) == {host}
                    row["host"] = host

        start = time.monotonic()
        with boot(iso, trial, None, args, open_terminal=False, boot_timeout=210, before_start=place):
            pass
        serial = trial / "serial"
        result = check_run(serial.read_text(), n)
        records["cases"][n] = dict(result, serial=digest(serial), qmp=rows, seconds=time.monotonic() - start)
        (work / "evidence.json").write_text(json.dumps(records, indent=2) + "\n")
        print(f"PASS: {n} vCPUs {result}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path, help="already-linked native-run kernel")
    parser.add_argument("work", type=Path, help="new directory for disposable test media and records")
    parser.add_argument("--cpus", type=int, nargs="+", choices=COUNTS, default=COUNTS)
    parser.add_argument("--tcg", action="store_true", help="use multi-threaded TCG instead of KVM")
    parser.add_argument("--pin", action="store_true", help="assign vCPUs in order to distinct allowed host CPUs")
    options = parser.parse_args()
    if not options.kernel.is_file() or len(set(options.cpus)) != len(options.cpus):
        parser.error("specify a kernel file and distinct CPU counts")
    verify(options.kernel.resolve(), options.work.resolve(), options.cpus, options.tcg, options.pin)
