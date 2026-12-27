"""Paired KVM Terminal launches on two stopped test_installer NVMe fixtures.

The regular bench_kernel launch probe includes a 1 ms polling interval. For
short commands, also measure repeated launches from history with a dedicated
host thread watching the serial file. Keep the two results separate.
"""
import argparse
import json
import os
from pathlib import Path
import re
import time

from bench_kernel import digest, paired_desktop
from test_apps_stage import command
from test_desktop_polish import boot, installed_drive
from test_installer import FIRST_PASSWORD, wait


WORKLOADS = {
    "one": ("run sample", b"SDK v1: private process", ["sample"]),
    "four": ("run echo test | upper | upper | upper", b"\nTEST\n", ["echo", "upper", "upper", "upper"]),
}


def observe(vm, source, expected, stages):
    """Return host observations relative to sending Enter, stopping at the new prompt."""
    source.seek(0, os.SEEK_END)
    start = source.tell()
    before = time.monotonic_ns()
    vm.hmp("sendkey ret 20")
    accepted = time.monotonic_ns() - before
    data = bytearray()
    first = None
    while True:
        chunk = source.read(4096)
        elapsed = time.monotonic_ns() - before
        if elapsed > 10_000_000_000:
            raise TimeoutError(bytes(data[-800:]))
        if chunk:
            data.extend(chunk)
            if first is None and b"[app] launch pid=" in data:
                first = elapsed
            if b"voryael> " in data:
                break
        elif elapsed > 100_000_000:
            # Keep long stalls in the sample without spinning for seconds.
            time.sleep(.001)
    launches = re.findall(rb"\[app\] launch pid=(\d+) (\w+)", data)
    assert [app.decode() for _, app in launches] == stages, data
    assert expected in data.replace(b"\r", b"") and data.count(b"voryael> ") == 1, data
    assert first is not None and 0 < accepted <= first <= elapsed
    return dict(start=start, end=source.tell(), qmp_ns=accepted, first_ns=first, prompt_ns=elapsed,
                pids=[int(pid) for pid, _ in launches])


def launch(disk, work, cpus, nvme):
    work.mkdir()
    serial = work / "serial"
    hosts = sorted(os.sched_getaffinity(0))
    if len(hosts) < cpus + 2:
        raise ValueError("allow a separate host CPU for the observer, QEMU and each vCPU")
    info = dict(hosts=hosts, disk=digest(disk), cpus=cpus, samples={})

    def pin(vm, pid):
        os.sched_setaffinity(pid, {hosts[1]})
        rows = sorted(vm.cmd("query-cpus-fast"), key=lambda r: r["cpu-index"])
        assert len(rows) == cpus
        for i, row in enumerate(rows):
            tid = row["thread-id"]
            assert row["cpu-index"] == i and Path(f"/proc/{pid}/task/{tid}").is_dir()
            os.sched_setaffinity(tid, {hosts[2+i]})
            row["placement"] = sorted(os.sched_getaffinity(tid))
            assert row["placement"] == [hosts[2+i]]
        info.update(observer=hosts[0], main=sorted(os.sched_getaffinity(pid)), vcpus=rows)
        os.sched_setaffinity(0, {hosts[0]})

    opts = ["-m", "2048", "-smp", str(cpus), "-accel", "kvm", "-cpu", "host",
            "-snapshot", *installed_drive(disk, nvme)]
    try:
        with boot(None, work, None, opts, boot_media=["-boot", "c"], prompt=b"Voryael Login",
                  before_start=pin) as vm:
            vm.enter("alice")
            vm.enter(FIRST_PASSWORD)
            wait(work, "voryael> ")
            vm.keys("meta_l-ret")
            with serial.open("rb", buffering=0) as source:
                for label, (line, expected, stages) in WORKLOADS.items():
                    # The first command prepares the history entry and is excluded.
                    command(vm, line, expected.decode())
                    rows = info["samples"][label] = []
                    for _ in range(16):
                        vm.keys("up")
                        rows.append(observe(vm, source, expected, stages))
                        time.sleep(.1)
    finally:
        os.sched_setaffinity(0, hosts)
    text = serial.read_text()
    assert f"[smp] online={cpus}\n" in text and "KERNEL PANIC" not in text
    ids = list(map(int, re.findall(r"\[app\] launch pid=(\d+)", text)))
    assert len(ids) == 85 and len(ids) == len(set(ids))
    info["serial"] = digest(serial)
    (work / "observations.json").write_text(json.dumps(info, indent=2) + "\n")
    return {f"{label}_{key}": [row[key] for row in rows] for label, rows in info["samples"].items()
            for key in ("qmp_ns", "first_ns", "prompt_ns")}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("current", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--cpus", nargs="+", type=int, default=[1, 4], choices=(1, 2, 4, 8, 16, 32))
    args = parser.parse_args()
    for disk in (args.baseline, args.current):
        if not disk.is_file() or disk.is_symlink() or "," in str(disk):
            parser.error("use regular stopped test files")
    args.work.mkdir(parents=True)
    for n in args.cpus:
        paired_desktop(args.baseline.resolve(), args.current.resolve(), args.work.resolve() / str(n),
                       n, 7, True, launch)
