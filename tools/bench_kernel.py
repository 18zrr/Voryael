"""Reproduce the v1 CPU, memory, boot and idle probes on linked Limine kernels."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import tempfile
import time

from qemu_cpu import CpuTime
from data_image import create_data_image
from test_desktop_polish import boot
from test_hardware import await_log
from test_native_run import ROOT, native_media, run


def fixture(work, name):
    source = "kernel_mix" if name in ("native", "pipe") else "kernel_" + name
    binary = work / name
    subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                    "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                    *(["-DPIPE"] if name == "pipe" else []),
                    ROOT / f"tools/fixtures/{source}.c", "-o", binary], check=True)
    return binary


def deltas(name, text):
    if name == "messages":
        codes = {int(k): int(v) for k, v in re.findall(r"\[ipc\] service=(\d+) status=(\d+)", text)}
        assert codes.keys() == {1, 2} and max(codes.values()) < 255, codes
        return {"messages1024_tsc_floor": (codes[1] + 255 * codes[2]) << 16}
    keys = {
        "bench": ("syscall8192", "spawn_join128", "map2048", "touch2048", "discard_read_unmap2048"),
        "native": ("yield4096", "write4k8", "read4k32", "pit25"),
        "pipe": ("pipe2048",),
    }[name]
    samples = re.findall(r"^(" + "|".join(keys) + r")=(\d+)\r?$", text, re.MULTILINE)
    assert re.search(r"^\[runelf\] status=0\r?$", text, re.MULTILINE), text[-1600:]
    assert len(samples) == len(keys) and dict(samples).keys() == set(keys), text[-1600:]
    return {k: int(v) for k, v in samples}


def timing(text):
    """Keep the per-epoch samples so the tail includes all cold boots."""
    assert "[runelf] status=0\n" in text, text[-1600:]
    fields = ("weighted", "parent", "child", "parent_gap", "child_gap")
    row = {k: int(re.search("^" + k + r"=(\d+)$", text, re.M)[1]) for k in fields}
    target = 120 if row["weighted"] else 90
    assert row["parent"] + row["child"] == 180 and abs(row["child"] - target) <= 6, row
    assert max(row["parent_gap"], row["child_gap"]) <= 5, row
    for key in ("edge", "control"):
        row[key] = list(map(int, re.findall("^" + key + r"=(\d+)$", text, re.M)))
        assert len(row[key]) == 96
    return row


def timing_summary(rows):
    result = {k: statistics.median(row[k] for row in rows) for k in rows[0]
              if k not in ("edge", "control")}
    for key in ("edge", "control"):
        values = sorted(x for row in rows for x in row[key])
        result[key] = statistics.median(values)
        result[key + "_p95"] = values[(95 * len(values) - 1) // 100]
    return result


def messages(kernel, work, cpus):
    """Time 1024 checked eight-byte transfers; no benchmark-only syscall."""
    work.mkdir(parents=True, exist_ok=False)
    binary = fixture(work, "messages")
    text = run(work, [("first", binary), ("second", binary)], ["[ipc] service=1 status=",
               "[ipc] service=2 status="], cpus=cpus, kernel=kernel, entry="ipc-pair")
    result = {**deltas("messages", text),
              "quantum": 65536, "online": int(re.search(r"\[smp\] online=(\d+)", text)[1])}
    print(json.dumps(result), flush=True)
    (work / "measurements.json").write_text(json.dumps(result, indent=2) + "\n")


def launch(disk, work, cpus):
    """End-to-end launch cost, including input, broker, exit and shell, on KVM."""
    from test_installer import FIRST_PASSWORD, wait
    work.mkdir(parents=True, exist_ok=False)
    args = ["-m", "2048", "-smp", str(cpus), "-accel", "kvm", "-cpu", "host", "-snapshot"]
    with boot(None, work, disk, args, boot_media=["-boot", "c"], prompt=b"Voryael Login") as vm:
        vm.enter("alice")
        vm.enter(FIRST_PASSWORD)
        wait(work, "voryael> ")
        serial = work / "serial"
        result = {"online": int(re.search(r"\[smp\] online=(\d+)", serial.read_text())[1])}
        for label, line, expected in (("one", "run sample", b"SDK v1: private process"),
                                      ("four", "run echo test | upper | upper | upper", b"TEST")):
            samples = []
            for _ in range(7):
                vm.keys(*({" ": "spc", "|": "shift-backslash"}.get(c, c) for c in line))
                with serial.open("rb") as f:
                    f.seek(0, 2)
                    start = time.monotonic_ns()
                    vm.hmp("sendkey ret 20")
                    data = bytearray()
                    while b"voryael> " not in data:
                        assert time.monotonic_ns() - start < 10**10, data[-1000:]
                        time.sleep(.001)
                        data.extend(f.read())
                    samples.append(round((time.monotonic_ns() - start) / 1e6, 3))
                    assert expected in data and data.count(b"[app] launch pid=") == (1 if label == "one" else 4), data
                time.sleep(.1)
            result[label] = {"ms": samples, "median_ms": statistics.median(samples)}
        print(json.dumps(result), flush=True)
        (work / "measurements.json").write_text(json.dumps(result, indent=2) + "\n")


def block_stats(vm):
    row, = [d for d in vm.cmd("query-blockstats") if d.get("device") == "fixture"]
    stats = row["stats"]
    assert not any(stats[f"failed_{key}_operations"] for key in ("rd", "wr", "flush")), stats
    return {key: stats[key] for key in ("rd_operations", "rd_bytes", "wr_operations", "wr_bytes",
                                         "flush_operations", "wr_total_time_ns", "flush_total_time_ns")}


def profile_command(vm, line, expected):
    """Time Enter to prompt separately from typing and QMP counter collection."""
    with (vm.work / "serial").open("rb") as stream:
        def until(marker, start):
            data = bytearray()
            while marker not in data:
                assert time.monotonic_ns() - start < 10**10, data[-1024:]
                time.sleep(.00025)
                data.extend(stream.read())
            return round((time.monotonic_ns() - start) / 1e6, 3), data.replace(b"\r\n", b"\n")

        stream.seek(0, 2)
        start = time.monotonic_ns()
        vm.hmp(f"sendkey {line[0]} 20")
        # Only 'p' is unambiguous: 'c' can appear in '[sched] tick=0x...'.
        echo = until(b"p", start)[0] if line.startswith("put ") else None
        time.sleep(.055)
        for key in line[1:]:
            vm.hmp("sendkey " + ("spc" if key == " " else key) + " 20")
            time.sleep(.055)
        stream.seek(0, 2)
        before = block_stats(vm)
        start = time.monotonic_ns()
        vm.hmp("sendkey ret 20")
        elapsed, data = until(b"voryael> ", start)
        after = block_stats(vm)
        assert b"put: " not in data and b"cat: " not in data and expected in data, data
        delta = {key: after[key] - before[key] for key in before}
        if echo is not None:
            assert delta["wr_operations"] > 0 and delta["flush_operations"] > 0, delta
            delta["echo_ms"] = echo
        time.sleep(.1)
        return dict(ms=elapsed, **delta)


def installed_io(before, after, work, cpus, trials):
    """Alternate two test_installer disks with the same enrolled ext4 profile."""
    import system_update
    from test_apps_stage import command, type_line
    from test_installer import FIRST_PASSWORD, wait
    work.mkdir(parents=True, exist_ok=False)
    disks = {"baseline": before, "current": after}
    samples = {label: {"put": [], "cat": []} for label in disks}
    args = ["-m", "2048", "-smp", str(cpus), "-accel", "kvm", "-cpu", "host"]
    reference = None
    for trial in range(trials):
        for label in (reversed(disks) if trial % 2 else disks):
            folder = work / f"{label}{trial}"
            folder.mkdir()
            assert disks[label].is_file() and disks[label].stat().st_size == system_update.SIZE
            with tempfile.TemporaryDirectory(dir=folder) as tmp:
                disk = shutil.copyfile(disks[label], Path(tmp) / "copy.img")
                with disk.open("rb") as src:
                    src.seek(2048 * 512)
                    record = system_update.read_root(src, src.read(512), Path(tmp) / "root.ext4")
                    start, length = system_update.bound_ranges(disk.stat().st_size, record)[0]
                    src.seek(start)
                    fingerprint = hashlib.sha256(src.read(length)).hexdigest()
                    if reference is None:
                        reference = fingerprint
                    assert fingerprint == reference, "different initial account volumes"
                rows = {"put": [], "cat": []}
                with boot(None, folder, disk, args, boot_media=["-boot", "c"], prompt=b"Voryael Login") as vm:
                    vm.enter("alice")
                    vm.enter(FIRST_PASSWORD)
                    wait(folder, "voryael> ")
                    assert f"[smp] online={cpus}\n" in (folder / "serial").read_text()
                    command(vm, "fsinfo /", "journal inode 8")
                    command(vm, "cat private", "protected")
                    for n in range(7):
                        value = f"verified{n}"
                        rows["put"].append(profile_command(vm, "put private " + value, b"voryael> "))
                        rows["cat"].append(profile_command(vm, "cat private", b"\n" + value.encode() + b"\n"))
                    command(vm, "fscheck /", "ext4 checked: verify: 0 errors, 0 warnings")
                    type_line(vm, "logout")
                    wait(folder, "Voryael Login", 2)
                profile = folder / "alice.ext4"
                with disk.open("rb") as src:
                    system_update.copy_profile(src, start, length, profile)
            with (folder / "check.log").open("wb") as stream:
                subprocess.run(["e2fsck", "-fn", profile], stdout=stream, stderr=subprocess.STDOUT, check=True)
                assert subprocess.check_output(["debugfs", "-R", "cat /profile/private", profile],
                                               stderr=stream) == value.encode()
            (folder / "results.json").write_text(json.dumps(rows, indent=2) + "\n")
            for name in rows:
                samples[label][name].extend(rows[name])
    medians = {label: {name: {k: statistics.median(x[k] for x in rows) for k in rows[0]}
                       for name, rows in groups.items()} for label, groups in samples.items()}
    result = dict(cpus=cpus, accel="KVM host", ram_mib=2048, profile_sha256=reference,
                  disk_sha256={k: system_update.digest(v) for k, v in disks.items()}, samples=samples, median=medians)
    (work / "measurements.json").write_text(json.dumps(result, indent=2) + "\n")
    print(cpus, "ext4 readback, e2fsck, persisted value", medians, flush=True)


def mixed(kernel, work, cpus):
    """Keep the original boot/idle probe independent of disk and IPC."""
    work.mkdir(parents=True, exist_ok=False)
    disk = work / "profile.img"
    create_data_image(disk, 32)
    samples = {}
    for name in ("native", "pipe"):
        binary = fixture(work, name)
        text = run(work, [(name, binary)], ["[runelf] status=0"], cpus=cpus, kernel=kernel,
                   **(dict(disk=disk, entry="zenapp", mode="zenapp-profile") if name == "native" else {}))
        (work / f"{name}.log").write_text(text)
        samples.update(deltas(name, text))
    assert len(samples) == 5, samples
    print(json.dumps(samples), flush=True)
    (work / "measurements.json").write_text(json.dumps(samples, indent=2) + "\n")


def measure(kernel, work, cpus):
    work.mkdir(parents=True, exist_ok=False)
    app = fixture(work, "bench")
    # Use the same Boot entry as the ABI gate, then sample that exact image
    # with QMP. The first run additionally checks the full serial transcript.
    run(work, [("bench", app)], ["[runelf] status=0"], entry="zenapp", cpus=cpus, kernel=kernel)
    start = time.monotonic()
    with boot(work / "native.iso", work, None,
              ["-cpu", "max", "-accel", "tcg,thread=multi", "-m", "2048", "-smp", str(cpus)]) as vm:
        elapsed = time.monotonic() - start
        vm.enter("tasks")
        text = await_log(work, "Kernel heap bytes:")
        online = int(re.search(r"\[smp\] online=(\d+)", text)[1])
        samples = deltas("bench", text)
        cpu = CpuTime(vm)
        vm.shot().save(work / "desktop.png")
        result = dict(cpus=cpus, online=online, host_cpus=os.cpu_count(), accel="TCG multi/max",
                      boot_to_shell_including_workload_s=round(elapsed, 3),
                      heap_bytes=int(re.search(r"Kernel heap bytes: (\d+)", text)[1]),
                       tsc=samples)
        for mode in ("idle", "motion"):
            before = cpu.sample()
            started = time.monotonic()
            for frame in range(180):
                if mode == "motion":
                    vm.hmp(f"mouse_move {2 if frame % 2 else -2} 0")
                time.sleep(max(0, started + (frame + 1) / 60 - time.monotonic()))
            result[mode] = [round(y-x, 3) for x, y in zip(before, cpu.sample())]
        print(json.dumps(result), flush=True)
        (work / "measurements.json").write_text(json.dumps(result, indent=2) + "\n")


def compare_kvm(before, after, work, cpus, probe, trials):
    """Alternate kernels on identical programs, starting each VM from cold media."""
    work.mkdir(parents=True, exist_ok=False)
    kernels = {"baseline": before, "current": after}
    results = {"cpus": cpus, "accel": "KVM host", "ram_mib": 2048,
               "sha256": {k: hashlib.sha256(p.read_bytes()).hexdigest() for k, p in kernels.items()}}
    names = {None: ("bench",), mixed: ("native", "pipe"), messages: ("messages",),
             timing: ("timing",)}[probe]
    for name in names:
        stage = work / name
        stage.mkdir()
        binary = fixture(stage, name)
        results.setdefault("fixtures", {})[name] = hashlib.sha256(binary.read_bytes()).hexdigest()
        entry = {"messages": "ipc-pair", "pipe": "runelf"}.get(name, "zenapp")
        mode = "zenapp-profile" if name == "native" else ""
        modules = [("first", binary), ("second", binary)] if name == "messages" else [(name, binary)]
        if name == "native":
            create_data_image(stage / "formatted.img", 32)
        samples = {k: [] for k in kernels}
        for label, kernel in kernels.items():
            folder = stage / label
            folder.mkdir()
            native_media(folder, modules, entry, mode, kernel)
        for trial in range(trials):
            for label in (reversed(kernels) if trial % 2 else kernels):
                run_dir = stage / label / str(trial)
                run_dir.mkdir()
                disk = None
                if name == "native":
                    disk = shutil.copyfile(stage / "formatted.img", run_dir / "profile.img")
                args = ["-m", "2048", "-smp", str(cpus), "-accel", "kvm", "-cpu", "host"]
                start = time.monotonic()
                with boot(run_dir.parent / "native.iso", run_dir, disk, args):
                    elapsed = round(time.monotonic() - start, 3)
                    text = (run_dir / "serial").read_text()
                    assert f"[smp] online={cpus}\n" in text, text[-1600:]
                    result = timing(text) if name == "timing" else deltas(name, text)
                    if name == "timing" and label == "current":
                        assert result["weighted"] == 1, "weight selection unavailable"
                    if name == "bench":
                        result["map_touch_retire"] = sum(v for k, v in result.items() if k.endswith("2048"))
                    result["shell_s"] = elapsed
                    samples[label].append(result)
        medians = {k: timing_summary(rows) if name == "timing" else
                   {field: statistics.median(r[field] for r in rows) for field in rows[0]}
                   for k, rows in samples.items()}
        print(cpus, name, medians, flush=True)
        results[name] = {"samples": samples, "median": medians}
        (work / "measurements.json").write_text(json.dumps(results, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path, help="linked kernel, or enrolled two-account QA disk for installed probes")
    parser.add_argument("work", type=Path)
    parser.add_argument("--cpus", type=int, nargs="+", default=[1, 4, 8])
    parser.add_argument("--compare-kvm", type=Path, metavar="BASELINE",
                        help="alternate kernels (or installed disks with --installed-io) using KVM host")
    parser.add_argument("--trials", type=int, default=7, help="cold boots per kernel for --compare-kvm")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--mixed", action="store_const", const=mixed, dest="probe", help="yield, disk, PIT and pipe TSC probes")
    modes.add_argument("--messages", action="store_const", const=messages, dest="probe", help="bidirectional IPC")
    modes.add_argument("--timing", action="store_const", const=timing, dest="probe",
                       help="compare timer boundaries and non-yielding service shares with --compare-kvm")
    modes.add_argument("--launch", action="store_const", const=launch, dest="probe", help="installed app launch latency")
    modes.add_argument("--installed-io", action="store_const", const=installed_io, dest="probe",
                       help="ext4 replacements, readbacks and QMP counters on copies of matched QA disks")
    args = parser.parse_args()
    if args.probe in (installed_io, timing) and not args.compare_kvm:
        parser.error("--installed-io and --timing require --compare-kvm with a baseline")
    if args.compare_kvm and (args.probe is launch or args.trials < 1):
        parser.error("--compare-kvm needs two kernels and at least one trial")
    for count in args.cpus:
        work = args.work.resolve() / str(count)
        if args.probe is installed_io:
            installed_io(args.compare_kvm.resolve(), args.image.resolve(), work, count, args.trials)
        elif args.compare_kvm:
            compare_kvm(args.compare_kvm.resolve(), args.image.resolve(), work, count, args.probe, args.trials)
        else:
            (args.probe or measure)(args.image.resolve(), work, count)
