"""Use disposable Limine media to check shared-root execution and shootdowns."""
import argparse
import json
import os
from pathlib import Path
import re
import struct
import subprocess
from bench_kernel import digest, fixture
from test_desktop_polish import boot
from test_native_run import ROOT, native_media


ELECTIONS = {
    "elections": (), "granted": (), "elf_elections": ("ELF",),
    "armed": ("ELF", "ARMED"), "expired": ("ELF", "EXPIRED"),
}
SURVIVORS = ("survivor", "alarm", "poller", "parked")
ELF = ("compat", "blocking", "temporary", "elf_timeout", "elf_elections", "armed",
       "expired", "waitv", "pipes", "sigqueue", *SURVIVORS)
PROBES = ("tlb", "heap", "parallel", "preempt", "timeout", "elf_timeout",
          "lifecycle", "edges", "exit", "shared", "sparse", "revoke",
          "compat", "blocking", "temporary", "aio", "mapped", "family", "domains", "budget", "roots", "forkoom",
          "waitv", "pipes", "sigqueue", *ELECTIONS, *SURVIVORS, "affinity")


def program(stage, name):
    """Build each variant under its own module name for media verification."""
    if name in ("tlb", "heap", "soak"):
        return None
    if name in ELECTIONS:
        source, defines = "elections", ELECTIONS[name]
    elif name in SURVIVORS:
        source, defines = "survivor", (name.upper(),)
    else:
        return fixture(stage, name)
    binary = stage / name
    subprocess.run(["cc", "-Wall", "-Werror", "-O2", "-static", "-nostdlib", "-no-pie",
                    "-ffreestanding", "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                    *("-D" + key for key in defines), ROOT / f"tools/fixtures/kernel_{source}.c",
                    "-o", binary], check=True)
    return binary


def elections(name, text, n, results):
    """Check that the IRQ path actually elected local successors when allowed."""
    local = [list(map(int, row)) for row in re.findall(
        r"local elections: cpu=(\d+) epochs=(\d+) switches=(\d+)", text)]
    family = re.findall(r"\[smp\] family elections: rounds=(\d+) switches=(\d+)", text)
    if name in ("elections", "granted"):
        assert len(family) == 1 and not local, text[-1500:]
        expected = n > 1 and name == "elections"
        counts = list(map(int, family[0]))
        assert all((value > 0) == expected for value in counts), counts
        results.setdefault("family", {})[n] = counts
    else:
        expected = [0, n-1] if n > 1 else [0]
        if name == "armed" or name in SURVIVORS:
            expected = []
        assert not family and [row[0] for row in local] == expected, text[-1500:]
        assert all(0 < switches <= epochs for _, epochs, switches in local), local
        results.setdefault("local", {})[n] = local


def image_pages(binary):
    """Count the actual 4 KiB PT_LOAD leaves, including BSS, in this fixture."""
    data = binary.read_bytes()
    assert data[:6] == b"\x7fELF\x02\x01"
    offset, = struct.unpack_from("<Q", data, 32)
    size, count = struct.unpack_from("<HH", data, 54)
    pages = set()
    for i in range(count):
        kind, _, _, start, _, _, length, _ = struct.unpack_from("<II6Q", data, offset + i * size)
        if kind == 1 and length:
            pages.update(range(start // 4096, (start + length + 4095) // 4096))
    assert pages
    return len(pages)


def pin_peers(vm, pid):
    """The overlap probes bind the two peers to the lowest and highest vCPU."""
    host = sorted(os.sched_getaffinity(0))
    rows = sorted(vm.cmd("query-cpus-fast"), key=lambda row: row["cpu-index"])
    if len(host) < 2:
        raise RuntimeError("concurrent handshakes require at least two allowed host CPUs")
    assert len(rows) >= 2 and rows[0]["thread-id"] != rows[-1]["thread-id"]
    for row, cpu in ((rows[0], host[0]), (rows[-1], host[-1])):
        tid = row["thread-id"]
        assert Path(f"/proc/{pid}/task/{tid}").is_dir()
        os.sched_setaffinity(tid, {cpu})
        assert os.sched_getaffinity(tid) == {cpu}
        row["host"] = cpu
    (vm.work / "placement.json").write_text(json.dumps(rows, indent=2) + "\n")


def verify(kernel, work, counts, *, tcg=False, control=False, probes=PROBES, soak_rounds=1024,
           pin_overlap=False):
    work.mkdir(parents=True, exist_ok=False)
    evidence = {"kernel": digest(kernel), "control": control, "tcg": tcg, "probes": {}}
    for name in probes:
        stage = work / name
        stage.mkdir()
        binary = program(stage, name)
        mode = {"lifecycle": "max-threads=81", "compat": "max-threads=41 max-fds=163",
                "timeout": "max-run-ticks=96", "elf_timeout": "max-run-ticks=96",
                "temporary": "tmp-pages=4 max-fds=12",
                "family": "max-procs=41 max-messages=12 zenapp-profile",
                "pipes": "max-fds=8 max-threads=2 max-run-ticks=1800",
                "waitv": "max-threads=2 max-run-ticks=1800",
                "sigqueue": "max-threads=2 max-signals=4 max-run-ticks=1800",
                "affinity": "max-run-ticks=1800",
                "roots": "max-procs=521", "forkoom": "max-procs=2",
                "aio": "zenapp-profile profiletest", "mapped": "zenapp-profile profiletest"}.get(name, "")
        if name in ELECTIONS:
            mode = "max-run-ticks=1800" + (" zenapp-profile" if name == "granted" else "")
        elif name in SURVIVORS:
            mode = "max-threads=2 max-fds=8 max-run-ticks=1800"
        modules = [] if binary is None else [(name, binary)]
        entry = "coretest runelf" if name in ELF else "coretest zenapp"
        if binary is None:
            entry = "heapsoak=" + str(soak_rounds) if name == "soak" else name + "test"
        iso = native_media(stage, modules, entry, mode, kernel)
        results = evidence["probes"][name] = {
            "fixture": digest(binary) if binary else None, "iso": digest(iso), "logs": {}}
        for n in counts:
            trial = stage / str(n)
            trial.mkdir()
            memory = {"sparse": "96", "temporary": "96", "family": "192", "roots": "192", "forkoom": "96"}.get(name, "1024")
            args = ["-m", memory, "-smp", str(n), "-no-reboot", "-cpu", "max" if tcg else "host",
                    "-accel", "tcg,thread=multi" if tcg else "kvm"]
            timeout = 120 + soak_rounds // 10 if name == "soak" else 120
            pinned = pin_overlap and n > 1 and name in ("family", "parallel", "preempt", *ELECTIONS)
            with boot(iso, trial, None, args, open_terminal=False, boot_timeout=timeout,
                      before_start=pin_peers if pinned else None):
                text = (trial / "serial").read_text()
                assert f"[smp] online={n}\n" in text, text[-1500:]
                if name == "tlb":
                    expected = f"[smp] concurrent invalidations acknowledged={n * (n - 1) * 32}"
                elif name == "soak":
                    total = (soak_rounds + 1) * (n - 1)
                    match = re.search(rf"\[memory\] soak rounds={soak_rounds} CPUs={n} remote={total} "
                                      r"direct=(\d+) restored=([1-9]\d*) live=(\d+) committed=(\d+) huge=(\d+)", text)
                    assert match and int(match[1]) <= total, text[-1500:]
                    results.setdefault("handoffs", {})[n] = {"total": total, "direct": int(match[1])}
                    expected = match[0]
                elif name == "heap":
                    if n >= 3:
                        assert "[smp] overlapping service masks: CPUs=0,1,2\n" in text, text[-1500:]
                    if n > 1:
                        joined = re.search(rf"\[smp\] parked joins: APs={n - 1} halts=(\d+) notifications=(\d+)", text)
                        assert joined and min(map(int, joined.groups())) >= n - 1, text[-1500:]
                    match = re.search(rf"\[memory\] heap restored: CPUs={n} huge=([1-9]\d*) free=([1-9]\d*)", text)
                    assert match, text[-1500:]
                    expected = match[0]
                else:
                    frames = re.search(r"native frames before=(\d+) after=(\d+)", text)
                    assert frames and frames[1] == frames[2], text[-1500:]
                    if name == "edges":
                        assert "256 expired native waits refused before publication\n" in text, text[-1500:]
                    if name == "lifecycle":
                        assert "thread snapshots: 80 parked, final accounting and stale IDs passed\n" in text, text[-1500:]
                    if name == "roots":
                        assert "thread snapshots: child and IPC waits, process-local IDs passed\n" in text, text[-1500:]
                    if name == "affinity":
                        assert "[process] forked=1 peak=2 " in text, text[-1500:]
                    if name == "sigqueue":
                        assert "nested SA_SIGINFO, alternate stack, mask and SIMD restoration passed\n" in text, text[-1500:]
                        assert "SI_USER, SI_TKILL, red zone and x87 restoration passed\n" in text, text[-1500:]
                    if name == "parked":
                        assert "confirmed parked peer, requeue and pipe wake passed\n" in text, text[-1500:]
                    status = {"revoke": 270, "exit": 77, "deadline": 512, "timeout": 512,
                              "elf_timeout": 512}.get(name, 0)
                    assert f"[runelf] status={status}\n" in text, text[-1500:]
                    if name == "revoke":
                        assert re.search(r"user fault vector=14 .* cpl=0x3 error=0x7\b", text), text[-1500:]
                    if name == "deadline":
                        assert ("deadline: peer running without traps\n" in text) == (n > 1)
                    if status == 512:
                        limit = 9000 if name == "deadline" else 96
                        match = re.search(rf"launch timeout: budget={limit} elapsed=(\d+)\n", text)
                        assert match and limit <= int(match[1]) < limit + 16, text[-1500:]
                        results.setdefault("elapsed", {})[n] = int(match[1])
                    if name == "timeout":
                        if n == 2:
                            assert re.search(r"local elections: cpu=1 epochs=[1-9]\d* switches=[1-9]\d*", text)
                        elif n > 2:
                            assert "[process] forked=1 peak=2 " in text
                    if name == "preempt":
                        samples = re.findall(r"local elections: cpu=(\d+) epochs=(\d+) switches=(\d+)", text)
                        assert [int(r[0]) for r in samples] == ([0, n-1] if n > 1 else []), text[-1500:]
                        assert all(0 < int(s) <= int(e) for _, e, s in samples), samples
                        results.setdefault("local", {})[n] = [list(map(int, row)) for row in samples]
                    if name in ELECTIONS or name in SURVIVORS:
                        elections(name, text, n, results)
                    if name == "compat":
                        assert "ELF: priority inheritance, group admission and retired TIDs passed\n" in text
                        assert "ELF: clone3 size checks, TLS, TID publication and exit wake passed\n" in text
                    if name == "temporary":
                        assert "ELF: prefault rollback and zero reclaim under frame pressure passed\n" in text
                        assert "ELF: positioned vectors, append overrides and descriptor rollback passed\n" in text
                        assert "ELF: 128 MiB lazy mmap, protection and discard passed\n" in text
                        assert "ELF: 128 MiB sparse file replacement and private holes passed\n" in text
                        assert "ELF: partial sparse reservation rollback, RX conversion and retry passed\n" in text
                        assert "ELF: shared tmp and memfd aliases, permissions, I/O and lifetime passed\n" in text
                        assert "ELF: inode seals, alias ceilings and private copies passed\n" in text
                        assert "ELF: anonymous shared quota, partial reuse and futex wake passed\n" in text
                        assert "ELF: shared futex aliases, private waits, requeue and revocation passed\n" in text
                        assert "ELF: exclusive mappings, detached cwd and descriptor limits passed\n" in text
                    if name == "blocking":
                        assert "ELF: atomic futex operation and signed conditional wake passed\n" in text
                        assert "ELF: synchronous signal wait, sender, timeout and revocation passed\n" in text
                        assert "ELF: 1024 watches, alias drain, final close and quota recovery passed\n" in text
                        assert "ELF: select, pselect6, sparse fd sets, ioctl and parked mask revocation passed\n" in text
                        assert "ELF: 256 watches, split counters and realtime overruns passed\n" in text
                        assert "ELF: epoll level, edge, one-shot, aliases, timerfd and signal masks passed\n" in text
                        assert "ELF: pause, mask restoration and nested alternate signal stack passed\n" in text
                        assert "ELF: futex requeue, robust owner death and pending lock passed\n" in text
                    if name == "sparse":
                        assert "dense stream: dirty history, 256 KiB cap, leaf, protection, data and hole passed\n" in text
                        assert "reclaim skipped inaccessible, shared and inherited COW pages\n" in text
                        assert "zero reclamation, retained byte, read-only aliases and refault passed\n" in text
                        assert "demand stacks, guard, copyout and fork isolation passed\n" in text
                    if name == "family":
                        assert "parked receive revoked, replacement reused\n" in text, text[-1500:]
                        stats = re.search(r"\[process\] forked=44 peak=41 parallel rounds=(\d+)", text)
                        assert stats and (int(stats[1]) > 0) == (n > 1), text[-1500:]
                        mode = "concurrent handshakes" if n > 1 else "serialized control"
                        assert "distinct roots: " + mode + "\n" in text, text[-1500:]
                        assert re.search(r"user fault vector=14 .* cpl=0x3 error=0x7\b", text), text[-1500:]
                    if name == "domains":
                        resident = image_pages(binary) + 16
                        assert f"child_resident={resident}\n" in text, text[-1500:]
                        results["child_resident"] = resident
                        samples = re.search(r"root_epochs=(\d+)\nchild_epochs=(\d+)", text)
                        assert samples, text[-1500:]
                        parent, child = map(int, samples.groups())
                        assert 162 <= parent + child <= 180 and abs(parent / (parent + child) - 1/3) <= .05
                        results.setdefault("epochs", {})[n] = [parent, child]
                    if name == "budget":
                        fields = ("light_tsc", "heavy_tsc", "shared_epochs", "covered_epochs",
                                  "light_batches", "heavy_batches")
                        samples = {k: list(map(int, re.findall(rf"^{k}=(\d+)$", text, re.M)))
                                   for k in fields}
                        assert all(len(v) == 2 for v in samples.values()), samples
                        for i in range(2):
                            a, b = samples["light_tsc"][i], samples["heavy_tsc"][i]
                            assert abs(a / (a + b) - 1/3) <= .05 and samples["covered_epochs"][i] >= 90
                            if not tcg:
                                assert samples["shared_epochs"][i] > 0, samples
                        results.setdefault("service", {})[n] = samples
                    if name in ("roots", "forkoom"):
                        forks, peak = (532, 521) if name == "roots" else (1, 2)
                        assert f"[process] forked={forks} peak={peak} " in text, text[-1500:]
                    if name in ("aio", "mapped"):
                        if name == "mapped":
                            assert "profile refresh, dirty refusal, padding and truncation rollback passed\n" in text
                            assert "refresh revoked a parked word and cross-page join destination\n" in text
                        assert "[io] stale documents and detached paging leases refused" in text
                        if n > 1:
                            workers = re.search(r"\[io\] concurrent workers=(\d+) drained", text)
                            assert workers and min(n - 1, 3) <= int(workers[1]) < n, text[-1500:]
                        assert re.search(r"released [1-9]\d* clean ext4 bytes; remapped root", text), text[-1600:]
                        match = re.search(r"mount revocation passed; AP requests=(\d+)", text)
                        assert match and int(match[1]) == (7 if name == "aio" and n > 1 else 0), text[-1500:]
                    expected = {
                        "affinity": "affinity: 128 placement changes across local and family queues passed",
                        "waitv": "ELF: 128 futex waits, aliases, moves, signals, deadlines and revocation passed",
                        "sigqueue": "ELF: realtime FIFO, sender validation, quota, 128 retirements and handler delivery passed",
                        "pipes": "ELF: 256 pipe rollbacks, 256 wraparounds and 4 parked transfers passed",
                        **{k: ("ELF" if k in ELF else "family") + ": 96 pinned handoffs, TLS and SIMD passed"
                           for k in ELECTIONS},
                        **dict.fromkeys(SURVIVORS, "ELF: survivor tid 2, 128 slot reuses and 256 wrapped pipe cycles passed"),
                        "deadline": "deadline: final broker call",
                        "timeout": {1: "timeout: parked until launch boundary",
                                    2: "timeout: remote thread running"}.get(n, "timeout: child inherited deadline"),
                        "elf_timeout": "ELF: timeout during empty poll",
                        "parallel": "shared root: " + ("serialized control" if n == 1 or control else
                                                        "concurrent handshakes"),
                        "preempt": "four pinned threads preempted without voluntary yields",
                        "lifecycle": "80 waiters, quota, timeout and 10000 joins passed",
                        "edges": "join cycles, interruption and stale copyout passed",
                        "exit": "process exit from peer",
                        "compat": "ELF: 40 clones, TLS, SIMD, futex subsets, 80 pipes, eventfd and brk passed",
                        "blocking": "ELF: blocking pipes, eventfd, ppoll, nested signals and revocation passed",
                        "temporary": "ELF: private tmp, sparse quota, rename, mmap and 512 atomic appends passed",
                        "aio": "async write snapshot, FIFO reads, cancellation and CPU affinity passed",
                        "mapped": "file COW, concurrent writes, conditional commit and stale view passed",
                        "family": "40 children, private COW, inherited segments, IPC and wait passed",
                        "domains": "shared waits, readiness, orphan adoption and process fairness passed",
                        "budget": "scalar budget, thread and process service passed",
                        "roots": "520 children, directory reuse, threaded COW, interrupted receive and wait passed",
                        "forkoom": "32 failed forks preserved mappings and quota; retry passed",
                        "shared": "shared faults, protection, discard and migration passed",
                        "sparse": "sparse pages, dense demotion, copyout and reclamation passed",
                        "revoke": "write access revoked",
                    }[name]
                assert expected + "\n" in text, text[-1500:]
            results["logs"][n] = digest(trial / "serial")
            if pinned:
                results.setdefault("placement", {})[n] = digest(trial / "placement.json")
            print(f"PASS: {n} vCPUs {expected}", flush=True)
            (work / "evidence.json").write_text(json.dumps(evidence, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--cpus", type=int, nargs="+", default=[1, 2, 4, 8, 16, 32])
    parser.add_argument("--tcg", action="store_true")
    parser.add_argument("--control", action="store_true", help="expect serialized baseline execution")
    parser.add_argument("--pin-overlap", action="store_true",
                        help="pin handshake vCPUs to first and last allowed Linux host CPUs before boot")
    parser.add_argument("--probes", nargs="+", choices=(*PROBES, "soak", "deadline"))
    parser.add_argument("--soak-rounds", type=int, default=1024,
                        help="cross-CPU allocation/retirement rounds with --probes soak")
    args = parser.parse_args()
    if not 1 <= args.soak_rounds <= 1_000_000:
        parser.error("--soak-rounds must be between 1 and 1000000")
    verify(args.kernel.resolve(), args.work.resolve(), args.cpus, tcg=args.tcg,
           control=args.control, probes=args.probes or (("parallel",) if args.control else PROBES),
           soak_rounds=args.soak_rounds, pin_overlap=args.pin_overlap)
