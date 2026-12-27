"""Time cold disk-only boots without waking the QEMU event loop from QMP.

Use stopped installer test disks. Every boot uses a fresh variable
store and a temporary disk overlay. An optional control launcher receives
the same QEMU command, in alternating order. Timeouts remain failed trials
even if attaching the monitor makes the guest progress.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import time

from bench_kernel import digest
from system_update import ESP, extra_bytes
from test_desktop_polish import Desktop


ROUTES = {"ata": "ata", "ahci": "ahci@00:03.0/0", "nvme": "nvme@00:03.0/1"}
DEVICES = {
    "ata": ["ide-hd,bus=ide.0,unit=0"],
    "ahci": ["ich9-ahci,addr=03.0,id=sata", "ide-hd,bus=sata.0"],
    "nvme": ["nvme,addr=03.0"],
}
MARKERS = {
    "firmware": b"BdsDxe: starting Boot",
    "discovery_error": b"No bootable option or device was found",
    "entry": b"Voryael Kernel initialized successfully!",
    "login": b"Voryael Login",
    "panic": b"KERNEL PANIC",
}


def check_disk(disk, bus):
    """Require the actual selected controller and a regular disposable image."""
    if not disk.is_file() or disk.is_symlink() or any(c in str(disk) for c in (",", "@@")):
        raise ValueError(f"expected a regular stopped disk image: {disk}")
    offset = ESP + extra_bytes(disk.stat().st_size)
    menu = subprocess.check_output(["mtype", "-i", f"{disk}@@{offset}", "::limine.conf"])
    lines = re.findall(rb"^[ \t]*cmdline:([^\r\n]*)", menu, re.M)
    routes = [[word for word in line.split() if word.startswith(b"disk=")] for line in lines]
    if not routes or any(route != [b"disk=" + ROUTES[bus].encode()] for route in routes):
        raise ValueError(f"{bus} does not match the installed menu: {routes}")


def host_state(pid):
    """Collect only this VM's host scheduling and notification state."""
    proc = Path("/proc") / str(pid)
    main = proc / "task" / str(pid)
    state = {"events": {}, "rings": {}, "epoll": []}
    try:
        state["main"] = [int(x) for x in (main / "schedstat").read_text().split()]
        state["wait"] = (main / "wchan").read_text().strip()
        for fd in (proc / "fd").iterdir():
            try:
                target = os.readlink(fd)
                if target == "anon_inode:[eventpoll]":
                    state["epoll"].append(fd.name)
                elif target in ("anon_inode:[eventfd]", "anon_inode:[io_uring]"):
                    raw = (proc / "fdinfo" / fd.name).read_text()
                    if "eventfd" in target:
                        count = re.search(r"^eventfd-count:\s*([0-9a-f]+)", raw, re.M)
                        if count:
                            state["events"][fd.name] = int(count[1], 16)
                    else:
                        state["rings"][fd.name] = dict(re.findall(
                            r"^((?:Sq|Cq)(?:Head|Tail)):\s*(\d+)", raw, re.M))
            except FileNotFoundError:
                continue  # transient descriptors
    except OSError as error:
        state["unavailable"] = str(error)
    return state


def pending_interval(samples):
    """Longest observed wait with unchanged main-thread counters and a pending eventfd.

    Only count consecutive observations of the same fd. This lower bound
    doesn't identify the owner of the event or prove a missed notification.
    """
    best = None
    active = {}
    for sample in samples:
        host = sample["host"]
        sched = host.get("main", [])
        if ("unavailable" in host or len(sched) != 3 or not any(sched)
                or host.get("wait", "0") == "0"):
            active.clear()
            continue
        pending = {}
        for fd, value in host["events"].items():
            if not value:
                continue
            key = fd, tuple(sched), host["wait"]
            start = pending[key] = active.get(key, sample["time"])
            span = sample["time"] - start
            if span > 0 and (best is None or best["seconds"] < span):
                best = dict(fd=fd, start=start, end=sample["time"], seconds=span,
                            count=value, wait=host["wait"])
        active = pending
    return best


def observe(vm, work, start, deadline, events, markers):
    """Freeze the verdict and pre-monitor evidence before opening the socket."""
    marks, samples = {}, []
    serial, trace = work / "serial", work / "trace"
    while True:
        elapsed = time.monotonic() - start
        text = serial.read_bytes() if serial.exists() else b""
        for name, marker in markers.items():
            if marker in text:
                marks.setdefault(name, elapsed)
        if not samples or elapsed - samples[-1]["time"] >= .5:
            samples.append(dict(time=elapsed, trace_bytes=trace.stat().st_size if trace.exists() else 0,
                                host=host_state(vm.pid)))
        if vm.poll() is not None or elapsed >= deadline or marks.keys() & {"login", "setup", "discovery_error", "panic"}:
            break
        time.sleep(.05)
    data = trace.read_bytes() if trace.exists() else b""
    (work / "before-monitor.log").write_bytes(text)
    goal = "setup" if "setup" in markers else "login"
    passed = (vm.poll() is None and elapsed < deadline and set(marks) == {"firmware", "entry", goal}
              and marks["firmware"] <= marks["entry"] <= marks[goal])
    return dict(passed=passed, marks=marks, elapsed=elapsed, samples=samples, rc=vm.poll(),
                pending_interval=pending_interval(samples), goal=goal,
                trace_bytes=len(data), events={event: data.count(event.encode()) for event in events})


def trial(args, bus, disk, directory, control):
    """Run one unmodified installed menu and save both observation phases."""
    directory.mkdir()
    shutil.copyfile(args.variables, directory / "vars.fd")
    events = ["thread_pool_submit_aio", "thread_pool_complete_aio", "blk_co_preadv"]
    events += (["pci_nvme_mmio_doorbell_sq", "pci_nvme_enqueue_req_completion", "pci_nvme_mmio_stopped"]
               if bus == "nvme" else ["ide_dma_cb"])
    (directory / "events").write_text("\n".join(events) + "\n")
    cmd = [args.qemu, "-machine", "pc", "-display", "none", "-m", "1024", "-smp", str(args.cpus),
           "-cpu", "host" if args.kvm else "max", "-accel", "kvm" if args.kvm else "tcg,thread=multi",
           "-vga", "std", "-drive", f"file={disk},id=dest,format=raw,if=none,snapshot=on"]
    for device in DEVICES[bus]:
        cmd.extend(["-device", device])
    cmd[-1] += ",drive=dest,serial=target01"
    cmd.extend(["-drive", f"if=pflash,readonly=on,format=raw,file={args.code}",
                "-drive", "if=pflash,format=raw,file=vars.fd", "-no-reboot", "-trace", "events=events,file=trace",
                "-nic", "none", "-boot", "c", "-rtc", "base=2026-12-31T23:59:38,clock=vm",
                "-serial", "file:serial", "-qmp", "unix:qmp,server=on,wait=off"])
    if control:
        cmd.insert(0, str(args.control))
    markers = MARKERS.copy()
    if args.first_run:
        del markers["login"]
        markers["setup"] = b"Set up Voryael"
    start = time.monotonic()
    with (directory / "stderr").open("xb") as err, subprocess.Popen(cmd, cwd=directory, stderr=err) as vm:
        try:
            row = observe(vm, directory, start, args.timeout, events, markers)
            row.update(cmd=cmd, disk=str(disk), control=control, pid=vm.pid)
            if vm.poll() is None:
                try:
                    with socket.socket(socket.AF_UNIX) as sock:
                        sock.settimeout(10)
                        sock.connect(str(directory / "qmp"))
                        with sock.makefile("rwb", buffering=0) as stream:
                            stream.readline()
                            desktop = Desktop(stream, Path("."))
                            desktop.cmd("qmp_capabilities")
                            stats, = [d["stats"] for d in desktop.cmd("query-blockstats") if d.get("device") == "dest"]
                            row["after_monitor"] = stats
                            row["passed"] &= stats["failed_rd_operations"] == 0
                            desktop.cmd("quit")
                    vm.wait(timeout=10)
                    row["passed"] &= vm.returncode == 0
                except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired) as error:
                    row.update(monitor_error=str(error), passed=False)
        finally:
            if vm.poll() is None:
                vm.terminate()
                try:
                    vm.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    vm.kill()
    row["hashes"] = {p.name: digest(p) for p in directory.iterdir() if p.is_file()}
    (directory / "result.json").write_text(json.dumps(row, indent=2) + "\n")
    pending = row["pending_interval"]
    print("PASS" if row["passed"] else "FAIL", directory.name, row["marks"], row["events"],
          f"pending fd {pending['fd']} for {pending['seconds']:.3f}s" if pending else "", flush=True)
    return row["passed"]


def main():
    """Run all trials, retaining independent failures and checking input hashes."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    for bus in ROUTES:
        parser.add_argument("--" + bus, type=Path, help="stopped installation test disk")
    parser.add_argument("--first-run", action="store_true", help="require the setup prompt on an unenrolled disk")
    parser.add_argument("--firmware", type=Path, default=Path("/usr/share/edk2/x64"))
    parser.add_argument("--kvm", action="store_true")
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4, 8, 16, 32), default=1)
    parser.add_argument("--trials", type=int, default=1)
    parser.add_argument("--timeout", type=int, default=150)
    parser.add_argument("--control", type=Path, help="optional executable wrapping the control VM only")
    args = parser.parse_args()
    args.work = args.work.absolute()
    args.code = args.firmware.resolve() / "OVMF_CODE.4m.fd"
    args.variables = args.code.with_name("OVMF_VARS.4m.fd")
    args.qemu = shutil.which("qemu-system-x86_64")
    disks = {b: p.absolute() for b in ROUTES if (p := getattr(args, b))}
    if not args.qemu or not disks or args.trials < 1 or args.timeout < 1 or "," in str(args.code):
        parser.error("require QEMU, OVMF, a test image and positive trials and timeout")
    for bus, disk in disks.items():
        check_disk(disk, bus)
    inputs = [Path(__file__).resolve(), Path(args.qemu), args.code, args.variables, *disks.values()]
    if args.control:
        args.control = args.control.resolve(strict=True)
        inputs.append(args.control)
    hashes = {str(p): digest(p) for p in inputs}
    args.work.mkdir(parents=True)
    plan = dict(inputs=hashes, hosts=sorted(os.sched_getaffinity(0)), timeout=args.timeout,
                first_run=args.first_run, trials=args.trials, cpus=args.cpus,
                version=subprocess.check_output([args.qemu, "--version"], text=True).splitlines()[0])
    (args.work / "inputs.json").write_text(json.dumps(plan, indent=2) + "\n")
    failed = []
    for i in range(args.trials):
        for bus, disk in disks.items():
            for control in ([bool(i % 2), not i % 2] if args.control else [False]):
                path = args.work / f"{bus}-{'control' if control else 'default'}-{i+1}"
                if len(os.fsencode(path / "qmp")) >= 108:
                    parser.error("work directory is too long for a QMP socket")
                if not trial(args, bus, disk, path, control):
                    failed.append(path.name)
                if digest(disk) != hashes[str(disk)]:
                    raise RuntimeError(f"source disk changed: {disk}")
    if any(digest(p) != hashes[str(p)] for p in inputs):
        raise RuntimeError("boot inputs changed")
    if failed:
        raise SystemExit("Failed cold boots: " + ", ".join(failed))


if __name__ == "__main__":
    main()
