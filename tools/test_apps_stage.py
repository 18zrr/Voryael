"""Installed foreground regression; use only a copy of the named two-account QA fixture."""

import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from package_sdk import NAME, export
from PIL import Image, ImageChops
import system_update
import test_update_stage
from test_installer import wait
from test_servo_desktop import enter_address, expect_page
from test_update_stage import cmd, installed, sign

ROOT = Path(__file__).resolve().parents[1]


def type_line(vm, line):
    keys = {
        " ": "spc",
        ".": "dot",
        "/": "slash",
        ">": "shift-dot",
        "<": "shift-comma",
        "|": "shift-backslash",
        ":": "shift-semicolon",
        "-": "minus",
        "=": "equal",
    }
    for key in [*(keys.get(c, c) for c in line), "ret"]:
        vm.hmp(f"sendkey {key} 20")
        time.sleep(0.055)


def command(vm, line, expect=None):
    path = vm.work / "serial"
    start = path.stat().st_size
    type_line(vm, line)
    end = time.monotonic() + 35
    while time.monotonic() < end:
        text = path.read_bytes()[start:].decode(errors="replace").replace("\r", "")
        if "KERNEL PANIC" in text:
            raise AssertionError(text)
        if "voryael> " in text:
            if expect is not None and expect not in text:
                raise AssertionError((line, text[-1500:]))
            return text
        time.sleep(0.1)
    raise AssertionError((line, path.read_text(errors="replace")[-2000:]))


def desktop_only(vm, uid=1000):
    """The sole remaining lease must be the current account's parked UI."""
    text = command(vm, "kstats", "[process] active=1\n")
    ready = re.findall(r"\[scene\] CPL3 layout pid=(\d+) ready", (vm.work / "serial").read_text())
    assert ready and "[scene] local layout:" not in (vm.work / "serial").read_text()
    pid = ready[-1]
    assert re.search(rf"\[process\] pid={pid} parent=0 uid={uid} Waiting Voryael UI "
                     rf"group={pid} session={pid} threads=1 runtime_tsc=[1-9]\d* migrations=0\b", text), text
    return text


def crossing_fixture(original, work, cpus):
    """Force overlapping affinities and IRQ0 during private pipeline tests."""
    import zipfile
    import installer_sources
    from bench_kernel import digest

    if not original.is_file() or original.is_symlink() or "," in str(work):
        raise ValueError("use a regular, stopped QA image and a new work directory")
    if Path.cwd() != ROOT or cpus < 8:
        raise ValueError("run from the project root with at least eight CPUs")
    work.mkdir(parents=True, mode=0o700)
    before = digest(original)
    disk = work / "guest.img"
    with original.open("rb") as src, disk.open("xb") as dst:
        shutil.copyfileobj(src, dst)
    system_update.layout(disk)
    source = work / "source"
    archive = work / "sources.zip"
    installer_sources.bundle(archive)
    with zipfile.ZipFile(archive) as bundle:
        for path in bundle.namelist():
            if not path.startswith("crates/"):
                bundle.extract(path, source)
    module = source / "kernel/src/native/background.rs"
    code = module.read_text()
    # The first reader and the second reader can only take CPUs 1 and 3.
    # The writer must move from its preferred CPU 1 to CPU 2. Inspect the
    # actual returned roots before the first broker callback. The eighth
    # stage has to wait on an eight-CPU guest (CPU 0 belongs to the desktop).
    start = "        entry.report();\n        self.entries.push(entry);"
    settled = "        if let Err(e) = run.job.settle() {"
    assert code.count(start) == code.count(settled) == 1
    code = code.replace(start, r'''        let stages = &mut entry.running.as_mut().unwrap().job.processes;
        if stages.len() == 8 {
            for (i, child) in stages.iter_mut().enumerate() {
                let root = child.service.as_mut().unwrap();
                root.affinity = match i {
                    0 => 6,
                    1 | 2 => 10,
                    7 if smp::online_mask() == 255 => 128,
                    _ => 1 << (i + 1),
                };
                root.last_cpu = 1;
            }
        }
''' + start)
    code = code.replace(settled, r'''        if run.job.processes.len() == 8 && self.service.slices() == self.peak as u64 {
            let mut used = 0u32;
            for (i, stage) in run.job.processes.iter().enumerate() {
                if stage.result.is_none() {
                    assert!(i == 7 && smp::online_mask() == 255);
                    continue;
                }
                let root = stage.service.as_ref().unwrap();
                let bit = 1u32 << root.last_cpu;
                assert_ne!(bit & root.affinity, 0);
                assert_eq!(bit & used, 0);
                if i == 0 { assert_eq!(bit, 4); }
                used |= bit;
            }
            assert_eq!(used, smp::online_mask() & 0x1fe);
            diagnostics::record(format_args!("[qa] stage CPUs={used:#x} writer=2\n"), false);
        }
''' + settled)
    anchor = "            self.peak = self.peak.max(run.flight);"
    assert code.count(anchor) == 1
    # Keep the real PIT, APs and interrupts running. Only the publisher is
    # delayed. The serial check below also catches an injection that never ran.
    module.write_text(code.replace(anchor, anchor + r'''
            if run.job.processes.len() == 8 && run.flight == 5 && self.service.slices() == 0 {
                let tick = timer::ticks();
                while timer::ticks() == tick { core::hint::spin_loop(); }
                diagnostics::record(format_args!("[qa] PIT crossed after five loans\n"), false);
            }'''))
    # Measure idle task service, excluding waits for AP handoffs and devices.
    # The pass must still end on IRQ0 and run the compositor and scheduler.
    module = source / "kernel/src/native/foreground.rs"
    code = module.read_text()
    fields = "pub(crate) struct Foreground {"
    enter = "let mut lock = false;"
    limit = "if crate::timer::ticks() != start { return; }"
    assert all(code.count(token) == 1 for token in (fields, enter, limit))
    code = code.replace(fields, fields + "\n    qa_idle: Option<u64>,")
    code = code.replace(enter, enter + r'''
        if let Some(before) = self.qa_idle.take() {
            let idle = crate::task::accounting().0[crate::task::IDLE_TASK] - before;
            diagnostics::record(format_args!("[qa] foreground resumed idle={idle}\n"), false);
        }''')
    module.write_text(code.replace(limit, r'''if !self.waiting && job.processes.len() == 4 {
                let tick = crate::timer::ticks();
                while crate::timer::ticks() == tick { core::hint::spin_loop(); }
                self.qa_idle = Some(crate::task::accounting().0[crate::task::IDLE_TASK]);
            }
            ''' + limit))
    apps = source / "target/apps-stage"
    apps.mkdir(parents=True)
    for name in ("apps.tar", "app-licenses.zip"):
        shutil.copyfile(ROOT / "target/apps-stage" / name, apps / name)
    kernel = work / "system.bin"
    subprocess.run(["make", "-C", source / "kernel", "image-limine",
                    f"BUILD_DIR={work}/objects", f"LIMINE_IMAGE={kernel}",
                    "CARGO_BUILD_FLAGS=--locked --features installed-system"],
                   env=dict(os.environ, CARGO_TARGET_DIR=str(source / "target")), check=True)
    esp = f"{disk}@@{system_update.ESP + system_update.extra_bytes(disk.stat().st_size)}"
    cmd("mcopy", "-o", "-i", esp, kernel, "::system.bin")
    assert subprocess.check_output(["mtype", "-i", esp, "::system.bin"]) == kernel.read_bytes()
    assert digest(original) == before
    print("PIT test fixture:", before, "QA kernel:", digest(kernel), "QA disk:", digest(disk))
    return disk


def pipeline_gate(disk, work, cpus, nvme=False, foreground=False, typing=False, tcg=False,
                  background=False, receipts=False, cross_tick=False):
    """Run shipped binaries in a private snapshot of test_installer's ext4 disk."""
    from test_desktop_polish import boot, installed_drive
    from test_installer import FIRST_PASSWORD
    work.mkdir(parents=True, exist_ok=False)
    drive = installed_drive(disk, nvme)
    with disk.open("rb") as f:
        f.seek(2048 * 512)
        assert f.read(8) == b"VROOTEXT"
    args = ["-m", "2048", "-smp", str(cpus), "-accel", "tcg,thread=multi" if tcg else "kvm",
            "-cpu", "max" if tcg else "host", "-snapshot"]
    if background:
        args.append("-no-shutdown")
    if receipts and nvme:
        from test_hardware import nvme_trace
        args.extend(nvme_trace(work))
    with boot(None, work, None, [*args, *drive], boot_media=["-boot", "c"], prompt=b"Voryael Login") as vm:
        vm.enter("alice")
        vm.enter(FIRST_PASSWORD)
        wait(work, "voryael> ")
        vm.keys("meta_l-ret")
        assert f"[smp] online={cpus}\n" in (work / "serial").read_text()
        if typing:
            typing_gate(vm, disk, cpus, tcg)
            return
        if foreground:
            foreground_gate(vm, cpus)
            return
        if background:
            background_gate(vm, cpus, cross_tick)
            return
        if receipts:
            receipt_gate(vm, disk)
            return

        def stats():
            text = desktop_only(vm)
            return int(re.search(r"free_frames=(\d+) stalls=0", text)[1]), text

        before, _ = stats()
        command(vm, "run sample", "SDK v1: private process; grants denied")
        command(vm, "run echo two processes | upper > testjob")
        command(vm, "cat testjob", "TWO PROCESSES")
        # A late parse/load error must release all earlier leases/pages.
        command(vm, "run echo one | upper | upper | upper | unknown", "unknown foreground application")
        command(vm, "run echo expanded" + " | upper" * 7, "EXPANDED")
        for i in range(8):
            command(vm, f"run echo chain{i} | upper | upper | upper", f"CHAIN{i}")
        after, text = stats()
        assert before == after, (before, after)
        assert f"peak_batch={min(8, cpus)}\n" in text, text
        ap_work = re.findall(r"cpu=[1-9]\d* irq=\d+ syscalls=\d+ faults=0 switches=\d+ remote=([1-9]\d*)", text)
        assert len(ap_work) == cpus - 1, text
        pids = re.findall(r"\[app\] launch pid=(\d+)", (work / "serial").read_text())
        assert len(set(pids)) == len(pids) == 1 + 2 + 4 + 8 + 8 * 4, pids
        print(f"PASS: {cpus} CPUs, {len(pids)} distinct launches, AP slices {ap_work}, "
              f"{before} frames before/after, no leaked leases")


def receipt_gate(vm, disk):
    """Check independent receipt reads, per-stage masks and fresh selection on the next job."""
    from bench_kernel import block_stats, digest
    results = []

    def run(line, expected, stages):
        before = block_stats(vm)
        text = command(vm, line, expected)
        after = block_stats(vm)
        delta = {key: after[key] - before[key] for key in before}
        assert delta["rd_bytes"] == 1024 and delta["rd_operations"] == 2, delta
        assert delta["wr_bytes"] == 0 and delta["wr_operations"] == 0, delta
        assert re.findall(r"\[app\] launch pid=\d+ (\w+)", text) == stages, text
        results.append(dict(line=line, io=delta, launches=stages))

    pipeline = "echo checked | upper | upper | upper"
    run("run sample", "SDK v1: private process", ["sample"])
    run("run " + pipeline, "\nCHECKED\n", ["echo", "upper", "upper", "upper"])
    command(vm, "pkg remove system:upper", "Staged remove system:upper")
    # Staging alone must not change the active receipt.
    run("run " + pipeline, "\nCHECKED\n", ["echo", "upper", "upper", "upper"])
    command(vm, "pkg commit", "Committed")
    run("run " + pipeline, "system package is removed", ["echo"])
    run("bg " + pipeline, "system package is removed", ["echo"])
    run("run upper", "system package is removed", [])
    desktop_only(vm)
    command(vm, "pkg install system:upper", "Staged install system:upper")
    command(vm, "pkg commit", "Committed")
    run("run " + pipeline, "\nCHECKED\n", ["echo", "upper", "upper", "upper"])
    desktop_only(vm)
    # Each command inside a resident Terminal also gets a fresh selection.
    # Inspect the actual rendered reply; a launch record alone is insufficient.
    serial = vm.work / "serial"
    prompts = serial.read_text().count("voryael> ")
    type_line(vm, "run terminal")
    shot = vm.shot()
    x, y = (shot.width - 640) // 2, (shot.height - 400) // 2
    rendered_text(vm, "Terminal", x, y, (186, 187, 255))
    for i, word in enumerate(("first", "second")):
        line = f"echo {word} | upper | upper"
        start = serial.stat().st_size
        before = block_stats(vm)
        type_line(vm, line)
        picture = rendered_text(vm, word.upper(), x, y + (i + 1) * 40, (233, 233, 244))
        picture.save(vm.work / f"nested-{i}.png")
        after = block_stats(vm)
        delta = {key: after[key] - before[key] for key in before}
        assert delta["rd_bytes"] == 1024 and delta["rd_operations"] == 2, delta
        assert delta["wr_bytes"] == 0 and delta["wr_operations"] == 0, delta
        text = serial.read_bytes()[start:].decode(errors="replace")
        stages = re.findall(r"\[app\] launch pid=\d+ (\w+)", text)
        assert stages == ["echo", "upper", "upper"], text
        results.append(dict(line=line, io=delta, launches=stages))
    vm.keys("esc")
    wait(vm.work, "voryael> ", prompts + 1, timeout=8)
    desktop_only(vm)
    record = dict(disk=digest(disk), serial=digest(vm.work / "serial"), samples=results)
    (vm.work / "receipts.json").write_text(json.dumps(record, indent=2) + "\n")
    print("PASS: nine measured selections, 18 sector reads, removal, rejection, reinstall and nested pipelines")


def receipt_trace(work):
    """Reconcile the native receipt reads with QEMU's SQ tails and CID completions."""
    lines = (work / "trace").read_text().splitlines()
    # Only native code reads these two individual sectors. Ignore firmware's
    # earlier large requests, which use a different submission queue.
    issued = []
    for i, line in enumerate(lines):
        if not re.fullmatch(r"pci_nvme_read cid \d+ nsid 1 nlb 1 count 512 lba 0x(?:801|f82)", line):
            continue
        issued.append(i)
    assert len(issued) >= 20 and len(issued) % 2 == 0
    for first, second in zip(issued[::2], issued[1::2]):
        assert lines[first].endswith(" 0x801") and lines[second].endswith(" 0xf82")
        bell = re.fullmatch(r"pci_nvme_mmio_doorbell_sq sqid 1 new_tail (\d+)", lines[first - 1])
        assert bell, lines[first-1:first+2]
        previous = next(int(s.split()[-1]) for s in reversed(lines[:first - 1])
                        if s.startswith("pci_nvme_mmio_doorbell_sq sqid 1 new_tail "))
        assert (int(bell[1]) - previous) % 16 == 2
        ids = [int(lines[j].split()[2]) for j in (first, second)]
        assert ids[1] == (ids[0] + 1) % 65536
        done = []
        for line in lines[first:]:
            if line.startswith("pci_nvme_mmio_doorbell_sq"):
                break
            match = re.fullmatch(r"pci_nvme_enqueue_req_completion cid (\d+) cqid 1 .* status (0x\w+)", line)
            if match:
                assert int(match[2], 16) == 0
                done.append(int(match[1]))
        assert sorted(done) == sorted(ids), (ids, done)
    print("PASS: NVMe trace:", len(issued) // 2, "receipt pairs, one submission doorbell per pair")


def background_gate(vm, cpus, cross_tick=False):
    """Verify ownership, progress, stop/continue, redirection and lock teardown."""
    from test_installer import FIRST_PASSWORD, SECOND_PASSWORD
    work = vm.work
    serial = work / "serial"
    ids = []

    def launch(line, name, paused=False):
        state = "stopped" if paused else "running"
        text = command(vm, "bg " + ("--paused " if paused else "") + line)
        match = re.search(rf"\[job\] group=(\d+) {name} {state} slices=0 ", text)
        assert match, text
        group = int(match[1])
        assert not ids or group > ids[-1]
        ids.append(group)
        return group

    def quick(line, prompt=True):
        # Send complete make/break pairs. At the interactive typing speed
        # an eight-way setup would use up the first job's CPU budget.
        start = serial.stat().st_size
        for key in [*("spc" if k == " " else k for k in line), "ret"]:
            vm.cmd("input-send-event", events=[{"type": "key", "data": {
                "key": {"type": "qcode", "data": key}, "down": down}} for down in (True, False)])
            time.sleep(.009)
        if not prompt:
            return
        end = time.monotonic() + 8
        while time.monotonic() < end:
            text = serial.read_bytes()[start:].decode(errors="replace").replace("\r", "")
            if "voryael> " in text:
                # The heartbeat uses COM1 between individual keyboard echoes.
                # Remove only its exact serial record; preserve every key.
                text = re.sub(r"\[sched\] tick=0x[0-9a-fA-F]+\n", "", text)
                assert line + "\n" in text, text
                assert "no such job" not in text and "job already finished" not in text, text
                return text
            time.sleep(.01)
        raise AssertionError((line, serial.read_text()[-1600:]))

    def jobs(fast=False):
        return {int(g): (state, int(slices), int(tsc), int(mask, 16))
                for g, state, slices, tsc, mask in re.findall(
                    r"\[job\] group=(\d+) \S+ (\w+) slices=(\d+) runtime_tsc=(\d+) cpus=(0x\w+)",
                    quick("jobs") if fast else command(vm, "jobs"))}

    def frames():
        text = desktop_only(vm)
        free = int(re.search(r"free_frames=(\d+) stalls=0", text)[1])
        heap = int(re.search(r"committed=(\d+) huge_2m=", text)[1])
        return free + heap // 4096

    command(vm, "touch busy.lua")
    command(vm, "put busy.lua while true do end")
    command(vm, "run echo original > jobout")
    command(vm, "bg terminal", "background jobs cannot own a window")
    command(vm, "bg echo input | --window upper", "background jobs cannot own a window")
    command(vm, "bg echo input | unknown", "unknown foreground application")
    before = frames()
    a = launch("echo first | upper > jobout", "echo", True)
    command(vm, f"wait {a}", "job stopped")
    b = launch("echo private | upper", "echo")
    c = launch("sample", "sample")
    snapshot = jobs()
    assert snapshot[a] == ("stopped", 0, 0, 0), snapshot
    for group in (b, c):
        state, slices, tsc, mask = snapshot[group]
        assert state == "done" and slices > 1 and tsc > 0 and 0 < mask < 1 << cpus, snapshot
    if cpus > 1:
        assert snapshot[b][3] & ~1 and snapshot[c][3] & ~1, snapshot
    def peak(group):
        samples = re.findall(rf"\[job\] group={group} .*? peak_loans=(\d+)", serial.read_text())
        assert samples, group
        return max(map(int, samples))
    assert peak(b) == min(2, max(1, cpus - 1)), snapshot
    command(vm, "cat jobout", "original")
    command(vm, f"weight {a} 63", "usage: weight")
    command(vm, f"weight {a} 2048")
    command(vm, f"cont {a}")
    command(vm, f"wait {b}", "PRIVATE")
    command(vm, f"wait {b}", "no such job")
    command(vm, f"fg {c}", "SDK v1: private process; grants denied")
    command(vm, "cat jobout", "FIRST")
    command(vm, f"wait {a}")
    command(vm, "jobs", "no background jobs")
    if cross_tick:
        text = command(vm, "run echo ready | upper | upper | upper", "\nREADY\n")
        idle = re.findall(r"^\[qa\] foreground resumed idle=(\d+)$", text, re.M)
        assert idle and set(idle) == {"0"}, text
        assert text.count("[app] launch pid=") == 4 and text.count("voryael> ") == 1
    # Eight distinct roots, across several elections when CPUs are scarce.
    # Check concurrent ownership and exact pipe order independently.
    start = serial.stat().st_size
    chain = launch("echo stages" + " | upper" * 7, "echo")
    summary = jobs()[chain]
    transcript = serial.read_bytes()[start:].replace(b"\r\n", b"\n")
    assert transcript.count(b"[qa] PIT crossed after five loans\n") == int(cross_tick), transcript
    placement = f"[qa] stage CPUs={((1 << cpus) - 1) & 0x1fe:#x} writer=2\n".encode()
    assert transcript.count(placement) == int(cross_tick), transcript
    assert summary[0] == "done" and peak(chain) == min(8, max(1, cpus - 1)), summary
    assert summary[3].bit_count() >= peak(chain), summary
    if cpus > 1:
        assert summary[3] & 1 == 0 and summary[3] < 1 << cpus, summary
    command(vm, f"wait {chain}", "STAGES")
    cancelled = launch("lua busy.lua | upper | upper > jobout", "lua")
    command(vm, f"stop {cancelled}")
    frozen = jobs()[cancelled]
    assert frozen[0] == "stopped" and peak(cancelled) == min(3, max(1, cpus - 1)), frozen
    assert jobs()[cancelled] == frozen
    command(vm, f"cont {cancelled}")
    command(vm, f"kill {cancelled}")
    command(vm, "cat jobout", "FIRST")
    # A missing destination has an exclusive create grant. A job that
    # loses that race must leave the winning file intact.
    lost = launch("echo discarded > taken", "echo", True)
    command(vm, "run echo owner > taken")
    command(vm, f"cont {lost}")
    assert jobs()[lost][0] == "failed"
    command(vm, f"wait {lost}", "save refused")
    command(vm, "cat taken", "owner")
    running = launch("lua busy.lua > jobout", "lua")
    command(vm, f"stop {running}")
    stopped = jobs()[running]
    assert stopped[0] == "stopped" and min(stopped[1:]) > 0, stopped
    command(vm, "run echo still responsive | upper", "STILL RESPONSIVE")
    assert jobs()[running] == stopped
    command(vm, f"affinity {running} 0", "usage: affinity")
    target = 1 << (cpus - 1)
    command(vm, f"affinity {running} {target}")
    command(vm, f"cont {running}")
    resumed = jobs()[running]
    assert resumed[0] == "running" and resumed[1] > stopped[1] and resumed[2] > stopped[2], resumed
    assert resumed[3] == stopped[3] | target, resumed
    command(vm, f"kill {running}")
    command(vm, f"cont {running}", "no such job")
    command(vm, "cat jobout", "FIRST")
    attached = launch("echo resumed | upper", "echo", True)
    command(vm, f"fg {attached}", "RESUMED")
    # Cancelling a wait must release just the shell, without foregrounding,
    # signalling or reaping the running job.
    waiting = launch("lua busy.lua", "lua")
    prompts = serial.read_text().count("voryael> ")
    type_line(vm, f"wait {waiting}")
    assert serial.read_text().count("voryael> ") == prompts
    vm.keys("ctrl-alt-esc")
    wait(work, "wait interrupted", timeout=10)
    wait(work, "voryael> ", prompts + 1, timeout=10)
    assert jobs()[waiting][0] == "running"
    command(vm, f"kill {waiting}")
    # Keep both roots executing across two separate broker snapshots.
    # With >=4 vCPUs the two processes own disjoint APs. On smaller
    # configurations they must both receive service on the single lane.
    pair = [launch("lua busy.lua", "lua", True) for _ in range(2)]
    masks = [2 if cpus > 1 else 1, target]
    for group, mask in zip(pair, masks):
        command(vm, f"affinity {group} {mask}")
    command(vm, f"weight {pair[1]} 2048")
    for group in pair:
        command(vm, f"cont {group}")
    early, late = jobs(), jobs()
    for group, mask in zip(pair, masks):
        x, y = early[group], late[group]
        assert x[0] == y[0] == "running" and x[3] == y[3] == mask, (early, late)
        assert 0 < x[1] < y[1] and 0 < x[2] < y[2], (early, late)
    for group in pair:
        command(vm, f"kill {group}")
    # Even on large guests force both jobs to contend on the same lane.
    # Measure after both have been admitted, throughout multiple elections.
    peers = [launch("lua busy.lua", "lua", True) for _ in range(2)]
    for group in peers:
        command(vm, f"affinity {group} {masks[0]}")
    command(vm, f"weight {peers[1]} 2048")
    for group in peers:
        quick(f"cont {group}")
    samples = [jobs(True)]
    for _ in range(6):
        time.sleep(.095)
        samples.append(jobs(True))
    for group in peers:
        quick(f"kill {group}")
        values = [row[group] for row in samples]
        assert all(row[0] == "running" and row[3] == masks[0] for row in values), values
        assert all(b[1] > a[1] and b[2] > a[2] for a, b in zip(values, values[1:])), values
    service = [samples[-1][g][2] - samples[0][g][2] for g in peers]
    assert 1.65 <= service[1] / service[0] <= 2.35, (service, samples)

    # Saturate all APs on the 2/4/8 CPU guests and retain a real modal Code
    # surface. A timer-driven stage must still run while Code waits for Esc.
    lanes = list(range(1, min(cpus, 8))) or [0]
    pressure = [launch("lua busy.lua", "lua", True) for _ in lanes]
    for group, lane in zip(pressure, lanes):
        quick(f"affinity {group} {1 << lane}")
    for group in pressure:
        quick(f"cont {group}")
    loaded = jobs(True)
    prompts = serial.read_text().count("voryael> ")
    quick("run code jobout", prompt=False)
    modal = vm.shot()
    modal.save(work / "loaded-code.png")
    pixel_text(modal, "FIRST", (modal.width - 640) // 2, (modal.height - 400) // 2 + 20, (233, 233, 244))
    assert serial.read_text().count("voryael> ") == prompts
    vm.keys("esc")
    wait(work, "voryael> ", prompts + 1, timeout=8)
    progressed = jobs(True)
    for group, lane in zip(pressure, lanes):
        x, y = loaded[group], progressed[group]
        assert x[0] == y[0] == "running" and x[3] == y[3] == 1 << lane, (loaded, progressed)
        assert 0 < x[1] < y[1] and 0 < x[2] < y[2], (loaded, progressed)
        quick(f"kill {group}")
    after = frames()
    assert before == after, (before, after)
    launch("echo never > jobout", "echo", True)
    launch("lua busy.lua", "lua")
    vm.keys("meta_l-l")
    wait(work, "Session locked", timeout=10)
    vm.shot().save(work / "locked.png")
    vm.enter("alice")
    wait(work, "Password", 2, timeout=10)
    vm.enter(FIRST_PASSWORD)
    # Authentication deliberately discards input during key derivation.
    # A QMP key release does not establish that the desktop is ready.
    wait(work, "[lock] desktop restored", timeout=30)
    command(vm, "jobs", "no background jobs")
    command(vm, "cat jobout", "FIRST")
    assert frames() == before
    vm.shot().save(work / "session.png")
    launch("echo never > jobout", "echo", True)
    launch("lua busy.lua", "lua")
    type_line(vm, "suspend")
    wait(work, "[power] suspend-to-idle S0", timeout=12)
    assert vm.shot().getbbox() is None
    vm.keys("esc")
    wait(work, "Session locked", 2, timeout=15)
    vm.enter("alice")
    wait(work, "Password", 3, timeout=10)
    vm.enter(FIRST_PASSWORD)
    wait(work, "[power] resumed S0; Ethernet failures=0", timeout=30)
    command(vm, "jobs", "no background jobs")
    command(vm, "cat jobout", "FIRST")
    assert frames() == before
    assert serial.read_text().count("[job] session retired groups=2") == 2
    # Retire live and stopped work before reboot. The secondary account
    # cannot authorize S0, and a refusal must preserve its new jobs.
    launch("echo never > jobout", "echo", True)
    launch("lua busy.lua", "lua")
    prompts = serial.read_text().count("voryael> ")
    type_line(vm, "logout")
    wait(work, "[job] session retired groups=2", 3, timeout=10)
    wait(work, "Restarting Voryael.", timeout=15)
    wait(work, "Voryael Login", 2, timeout=60)
    vm.enter("blair")
    vm.enter(SECOND_PASSWORD)
    wait(work, "voryael> ", prompts + 1, timeout=30)
    vm.keys("meta_l-ret")
    command(vm, "jobs", "no background jobs")
    desktop_only(vm, uid=1001)
    owner_ids, ids = ids, []
    command(vm, "touch busy.lua")
    command(vm, "put busy.lua while true do end")
    held = launch("echo pending", "echo", True)
    live = launch("lua busy.lua", "lua")
    first = jobs(True)
    command(vm, "suspend", "only the owner can suspend")
    second = jobs(True)
    assert second[held] == first[held] == ("stopped", 0, 0, 0)
    assert first[live][0] == second[live][0] == "running" and second[live][2] > first[live][2]
    quick("shutdown", prompt=False)
    wait(work, "Shutting down Voryael.", timeout=20)
    assert vm.wait_shutdown() == "shutdown"
    text = serial.read_text()
    assert "KERNEL PANIC" not in text and "app fault" not in text
    assert text.count("[job] session retired groups=2") == 4 and text.count("[power] suspend-to-idle") == 1
    launches = re.findall(r"\[scene\] CPL3 layout pid=(\d+) ready", text)
    retired = re.findall(r"\[scene\] retired pid=(\d+) replies=([1-9]\d*)", text)
    assert len(launches) == 4 and [row[0] for row in retired] == launches, (launches, retired)
    assert len(set(launches[:3])) == 3 and "[scene] local layout:" not in text
    proof = dict(cpus=cpus, groups=owner_ids, initial=snapshot, stopped=stopped, resumed=resumed,
                 overlap=[early, late], weighted=samples, service=service, modal=[loaded, progressed],
                 rejected=[first, second], frames=[before, after],
                 serial=hashlib.sha256(serial.read_bytes()).hexdigest())
    (work / "jobs.json").write_text(json.dumps(proof, indent=2) + "\n")
    print("PASS: independent jobs, grants, cancellation, job control and session teardown", proof)


def foreground_gate(vm, cpus):
    """Exercise nested keyboard ownership, cancellation and lock on a snapshot."""
    from test_installer import FIRST_PASSWORD, SECOND_PASSWORD
    work = vm.work
    log = work / "serial"
    prompt = "voryael> "

    def prompts():
        return log.read_text().count(prompt)

    def held(n):
        assert prompts() == n, log.read_text()[-1400:]

    def returned(n):
        wait(work, prompt, n + 1, timeout=8)
        held(n + 1)

    def start(line, name):
        before = prompts()
        count = log.read_text().count("[app] launch pid=")
        type_line(vm, line)
        wait(work, "[app] launch pid=", count + 1, timeout=8)
        assert re.findall(r"\[app\] launch pid=\d+ ([^\n]+)", log.read_text())[-1] == name
        held(before)
        return before

    def shot(name, text=None, row=0, color=(233, 233, 244)):
        im = vm.shot()
        im.save(work / (name + ".png"))
        if text:
            pixel_text(im, text, (im.width - 640) // 2, (im.height - 400) // 2 + 20 * row, color)
        return im

    def no_leases():
        text = desktop_only(vm)
        free = int(re.search(r"free_frames=(\d+) stalls=0", text)[1])
        live, committed = map(int, re.search(r"heap_live=(\d+) committed=(\d+)", text).groups())
        assert committed % 4096 == 0
        return {"free": free, "heap_pages": committed // 4096, "heap_live": live}

    vm.move(20, 20)
    command(vm, "run echo initial > fgdoc")
    command(vm, "run --window echo denied | code fgdoc > fgdoc", "only one window per pipeline")
    command(vm, "cat fgdoc", "initial")
    no_leases()
    command(vm, "touch busy.lua")
    command(vm, "put busy.lua while true do end")
    # Warm up both roles and the retained modal surface before measuring.
    n = start("run code fgdoc", "code")
    shot("initial", "initial", 1)
    vm.keys("esc")
    returned(n)
    before = no_leases()
    n = start("run lua busy.lua", "lua")
    # The shell caret still blinks during a CPU-bound user program. No
    # pointer or keyboard events are sent while comparing the two screens.
    first = shot("busy-first")
    for _ in range(6):
        second = vm.shot()
        box = ImageChops.difference(first, second).getbbox()
        if box:
            break
    assert box, "compositor did not repaint while the app was running"
    second.save(work / "busy-second.png")
    held(n)
    vm.keys("x", "y")
    start_cancel = time.monotonic()
    vm.hmp("sendkey ctrl-alt-esc 35")
    returned(n)
    elapsed = time.monotonic() - start_cancel
    assert "foreground cancelled" in log.read_text() and elapsed < 2
    command(vm, "cat fgdoc", "initial")
    # Shell-owned Terminal requests raw input on behalf of a nested program.
    n = start("run terminal", "terminal")
    start("sample tty", "sample")
    shot("raw-input", "Type a key:", 2)
    vm.keys("k")
    shot("raw-result", "Type a key: k", 2)
    start("code fgdoc", "code")
    shot("nested-code", "initial", 1)
    vm.keys("a", "ctrl-s", "esc")
    shot("returned-to-terminal", "Terminal", color=(186, 187, 255))
    # The first stage requests a raw key while the second displays Code.
    # Terminal must not cover the document or steal its first keystroke.
    count = log.read_text().count("[app] launch pid=")
    type_line(vm, "sample tty | code fgdoc")
    wait(work, "[app] launch pid=", count + 2, timeout=8)
    shot("mixed-code", "ainitial", 1)
    vm.keys("z")
    shot("mixed-edit", "zainitial", 1)
    vm.keys("esc", "esc")
    shot("mixed-raw", "Terminal | foreground input", color=(186, 187, 255))
    vm.keys("k")
    shot("mixed-returned", "Terminal", color=(186, 187, 255))
    held(n)
    vm.keys("esc")
    returned(n)
    command(vm, "cat fgdoc", "ainitial")
    # A launcher job must never print an extra shell prompt.
    n = prompts()
    vm.launch("terminal")
    shot("launcher", "Terminal", color=(186, 187, 255))
    vm.keys("esc")
    held(n)
    vm.keys("meta_l-ret")
    held(n)
    # Lock while a child owns a document. Neither its unsaved text nor
    # buffered keys may reach the shell or a newly authenticated process.
    n = start("run terminal", "terminal")
    start("code fgdoc", "code")
    vm.keys("x", "y")
    shot("unsaved", "xyainitial", 1)
    vm.keys("meta_l-l")
    wait(work, "Session locked", timeout=8)
    locked = shot("locked")
    vm.keys("esc", "alt-tab")
    assert vm.shot().tobytes() == locked.tobytes()
    vm.enter("blair")
    vm.enter(SECOND_PASSWORD)
    wait(work, "Session locked", 2, timeout=12)
    held(n)
    vm.enter("alice")
    vm.enter(FIRST_PASSWORD)
    returned(n)
    text = command(vm, "cat fgdoc", "ainitial")
    assert "xyainitial" not in text
    after = no_leases()
    # Lock clears retained dock and glass surfaces. Their committed pages
    # return to the physical allocator. Account for that exact change and
    # still require complete recovery of process frames and heap payload.
    assert before["free"] + before["heap_pages"] == after["free"] + after["heap_pages"], (before, after)
    assert after["heap_live"] <= before["heap_live"], (before, after)
    text = log.read_text()
    assert "unknown command" not in text and "app fault" not in text
    assert text.count("foreground cancelled") == 1
    result = {"cpus": cpus, "cancel_seconds": elapsed, "scene_change": box,
              "frames": [before, after], "prompts": prompts()}
    (work / "foreground.json").write_text(json.dumps(result, indent=2) + "\n")
    print("PASS: compositor progress, cancellation, nested input, prompt ownership and lock", result)


def fixture(work, port):
    # Compile against the unpacked SDK without kernel or application build products.
    with tarfile.open(export(work)) as tar:
        tar.extractall(work, filter="data")
    sdk = work / NAME
    flags = [
        "clang",
        "--target=x86_64-unknown-none-elf",
        "-ffreestanding",
        "-fno-stack-protector",
        "-fno-pie",
        "-mno-red-zone",
        "-I",
        sdk / "include",
    ]
    cmd(
        *flags,
        "-DAPP_MAIN=sample_main",
        "-c",
        sdk / "crt/start.c",
        "-o",
        work / "start.o",
    )
    cmd(*flags, "-c", sdk / "examples/foreground.c", "-o", work / "sample.o")
    cmd(
        "ld.lld",
        "--static",
        "--image-base=0x400000",
        "-z",
        "separate-code",
        "-s",
        work / "start.o",
        work / "sample.o",
        "-o",
        work / "sample",
    )
    rust = [
        "rustc",
        "--edition=2021",
        "-C",
        "panic=abort",
        "-C",
        "no-redzone=yes",
        "-C",
        "relocation-model=static",
        "-C",
        "opt-level=s",
    ]
    cmd(
        *rust,
        "--crate-name",
        "voryael_sdk",
        "--crate-type=rlib",
        sdk / "rust/src/lib.rs",
        "-o",
        work / "libvoryael_sdk.rlib",
    )
    cmd(
        *rust,
        "--crate-type=staticlib",
        "--extern",
        f"voryael_sdk={work}/libvoryael_sdk.rlib",
        ROOT / "tools/fixtures/foreground_window.rs",
        "-o",
        work / "window.a",
    )
    cmd(
        *flags,
        "-DAPP_MAIN=window_main",
        "-c",
        sdk / "crt/start.c",
        "-o",
        work / "window.o",
    )
    cmd(
        "ld.lld",
        "--static",
        "--gc-sections",
        "--image-base=0x400000",
        "-z",
        "separate-code",
        "-s",
        work / "window.o",
        work / "window.a",
        "-o",
        work / "window",
    )
    cmd(
        "cc",
        "-static",
        "-nostdlib",
        "-no-pie",
        "-ffreestanding",
        "-fno-stack-protector",
        "-mno-red-zone",
        "-I",
        sdk / "include",
        f"-DAPP_PORT={port}",
        sdk / "examples/endpoint.c",
        "-o",
        work / "endpoint",
    )
    image = Image.new("RGB", (8, 8), (255, 0, 0))
    for y in range(8):
        for x in range(4):
            image.putpixel((x, y), (0, 255, 0))
    image.save(work / "test.bmp")
    bad = bytearray((work / "test.bmp").read_bytes())
    struct.pack_into("<I", bad, 18, 20000)

    # A one-function module that exports main: () -> i32.
    def module(body, extra=b""):
        return (
            b"\0asm\1\0\0\0\x01\x05\x01\x60\x00\x01\x7f\x03\x02\x01\x00"
            + extra
            + b"\x07\x08\x01\x04main\x00\x00"
            + bytes([10, len(body) + 3, 1, len(body) + 1, 0])
            + body
        )

    def section(tag, content):
        return bytes([tag, len(content)]) + content

    imported = (
        b"\0asm\1\0\0\0"
        + section(1, bytes.fromhex("0260027f7f017f6000017f"))
        + section(2, b"\x01\x07voryael\x08doc_byte\x00\x00")
        + section(3, b"\x01\x01")
        + section(7, b"\x01\x04main\x00\x01")
        + section(10, bytes.fromhex("0108004100410010000b"))
    )
    files = {
        "calc.lua": b"local n=0; for i=1,7 do n=n+i end; print('lua',n)\n",
        "calc.py": b"n=1\nfor i in range(1,6):\n n=n*i\nprint('python',n)\n",
        "deny.lua": b"assert(io==nil and os==nil and loadfile==nil and require==nil); print('isolated')",
        "deny.py": b"import socket\n",
        "spin.lua": b"while true do end",
        "big.bmp": bytes(bad),
        "bad.bmp": b"BM",
        "calc.wasm": module(bytes.fromhex("410641076c0b")),
        "spin.wasm": module(bytes.fromhex("03400c000b41000b")),
        "mem.wasm": module(bytes.fromhex("41000b"), bytes.fromhex("0503010002")),
        "deny.wasm": b"\0asm\1\0\0\0\x01\x05\x01\x60\x00\x01\x7f\x02\x0c\x01\x03env\x04open\x00\x00",
        "colors.lua": b'print("\\27[31mRed \xce\xa9\\27[0m")',
        "stream": b"x" * 12000 + b"pipeline\n",
        "copy.lua": b"save_doc(1,read_doc(0,0))",
        "doc.wasm": imported,
        "doc.lua": b'print(read_doc(0,0)); assert(not pcall(save_doc,0,"refused"))',
        "doc.py": b'save_doc(0,b"granted")\n',
    }
    for name, value in files.items():
        (work / name).write_bytes(value)
    manifest = [
        {
            "name": "examples",
            "version": 1,
            "files": {
                k: k for k in ["sample", "window", "endpoint", "test.bmp", *files]
            },
        }
    ]
    (work / "set.json").write_text(json.dumps(manifest))
    root = sign("keygen", work / "root.pem")
    delegate = sign("keygen", work / "packages.pem")
    expires = int(time.time()) + 86400
    sign(
        "delegate",
        work / "root.pem",
        delegate,
        "packages",
        1,
        expires,
        work / "packages.cert",
    )
    sign(
        "sign",
        work / "packages.pem",
        work / "packages.cert",
        work / "set.json",
        work / "update.vup",
        1,
        expires,
        "Foreground app test",
    )
    cmd(
        sys.executable,
        "tools/package_media.py",
        root,
        work / "update.vup",
        work / "usb.img",
    )
    cmd(
        "make",
        "-C",
        "kernel",
        "image-limine",
        f"BUILD_DIR={work}/obj",
        f"LIMINE_IMAGE={work}/system.bin",
        "CARGO_BUILD_FLAGS=--locked --features installed-system",
        env=dict(os.environ, VORYAEL_UPDATE_ROOT=root),
    )


def pixel_text(im, text, left, top, color):
    font = (ROOT / "userland/apps/desktop/glyphs.bin").read_bytes()
    for i, c in enumerate(text):
        glyph = font[ord(c) * 10 : ord(c) * 10 + 10]
        for y, bits in enumerate(glyph):
            for x in range(6):
                if bits & (1 << x):
                    assert (
                        im.getpixel((left + (i * 6 + x) * 2, top + y * 2)) == color
                    ), (text, i, x, y)


def rendered_text(vm, text, left, top, color, timeout=2):
    """Wait for the requested glyphs to reach scanout, with a fixed deadline."""
    end = time.monotonic() + timeout
    path = vm.work / "screen.ppm"
    while True:
        vm.cmd("screendump", filename=str(path))
        with Image.open(path) as src:
            image = src.convert("RGB")
        try:
            pixel_text(image, text, left, top, color)
            return image
        except AssertionError:
            if time.monotonic() >= end:
                image.save(vm.work / "glyph-failure.png")
                raise
        time.sleep(.015)


def typing_gate(vm, disk, cpus, tcg):
    """Verify each full input line and a nested process's output on screen."""
    vm.move(20, 20)
    work = vm.work
    path = work / "serial"
    type_line(vm, "run terminal")
    wait(work, "[app] launch pid=", timeout=8)
    shot = vm.shot()
    x, y = (shot.width - 640) // 2, (shot.height - 400) // 2
    rendered_text(vm, "Terminal", x, y, (186, 187, 255))
    fg = (233, 233, 244)
    samples = []
    for i in range(7):
        value = f"{i}abcdefghijklmnopqrstu{i}"
        start = time.monotonic()
        for key in ["e", "c", "h", "o", "spc", *value, "ret"]:
            for down in (True, False):
                vm.cmd("input-send-event", events=[{"type": "key", "data": {
                    "key": {"type": "qcode", "data": key}, "down": down}}])
                # Never depend on replacement of QEMU sendkey release timers.
                time.sleep(.009)
        submitted = time.monotonic()
        frame = rendered_text(vm, value, x, y + (2 * i + 2) * 20, fg, 5)
        observed = time.monotonic()
        pixel_text(frame, "echo " + value, x, y + (2 * i + 1) * 20, fg)
        frame.save(work / f"response-{i}.png")
        samples.append({"input_ms": round((submitted - start) * 1000, 3),
                        "output_ms": round((observed - submitted) * 1000, 3)})
        print("PASS: typed", i, samples[-1])
    vm.keys("esc")
    wait(work, "voryael> ", 2, timeout=8)
    stats = desktop_only(vm)
    assert "stalls=0" in stats and path.read_text().count("[app] launch pid=") == 8
    with disk.open("rb") as f:
        identity = hashlib.file_digest(f, "sha256").hexdigest()
    evidence = {"disk": identity, "cpus": cpus, "tcg": tcg, "samples": samples,
                "serial": hashlib.sha256(path.read_bytes()).hexdigest()}
    (work / "typing.json").write_text(json.dumps(evidence, indent=2) + "\n")


def exercise(original, work):
    class Greeting(BaseHTTPRequestHandler):
        def do_GET(self):
            body = b"<body style='background:#a53245'>endpoint reached</body>"
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Greeting) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            run_guest(original, work, server.server_address[1])
        finally:
            server.shutdown()


def run_guest(original, work, port):
    fixture(work, port)
    disk = work / "guest.img"
    with original.open("rb") as src, disk.open("xb") as dst:
        shutil.copyfileobj(src, dst)
    system_update.layout(disk)
    esp = f"{disk}@@{system_update.ESP + system_update.extra_bytes(disk.stat().st_size)}"
    cmd("mcopy", "-o", "-i", esp, work / "system.bin", "::system.bin")
    folder = "/packages/examples/"
    with installed(disk, work, work / "usb.img", nic="user,model=e1000") as vm:
        # The compositor draws the pointer over the centre pixels used to
        # verify the tiny BMP. Keep it outside all app framebuffer samples.
        vm.move(20, 20)
        command(vm, "browser")
        expect_page(vm, (25, 32, 51))
        vm.keys("alt-tab")
        command(vm, "run sample", "SDK v1: private process; grants denied")
        command(vm, "pkg usb", "Verified set 1")
        wait(work, "staged readback verified")
        command(vm, "pkg commit", "Committed package set 1")
        command(
            vm, "run " + folder + "sample", "SDK v1: private process; grants denied"
        )
        mixed = folder + "sample | upper | upper"
        command(vm, "run " + mixed, "SDK V1: PRIVATE PROCESS; GRANTS DENIED")
        command(vm, "pkg remove system:upper", "Staged remove system:upper")
        command(vm, "pkg commit", "Committed")
        for op in ("run ", "bg "):
            reply = command(vm, op + mixed, "system package is removed")
            assert re.findall(r"\[app\] launch pid=\d+ (\S+)", reply) == [folder + "sample"]
        command(vm, "run " + folder + "sample", "SDK v1: private process; grants denied")
        command(vm, "pkg install system:upper", "Staged install system:upper")
        command(vm, "pkg commit", "Committed")
        reply = command(vm, "bg " + mixed, "signed package running")
        group = re.search(r"\[job\] group=(\d+) signed package running", reply)[1]
        command(vm, "wait " + group, "SDK V1: PRIVATE PROCESS; GRANTS DENIED")
        command(vm, "run " + folder + "endpoint", "app returned failure")
        command(
            vm, f"run --tcp=10.0.2.2:{port} " + folder + "endpoint", "endpoint reached"
        )
        command(vm, "run " + folder + "window", "window denied")
        type_line(vm, "run --window " + folder + "window")
        im = vm.shot()
        assert im.getpixel((im.width // 2 - 40, im.height // 2)) == (50, 77, 145)
        vm.keys("q")
        command(vm, "run echo two processes | upper > message")
        command(vm, "cat message", "TWO PROCESSES")
        command(vm, "run upper < " + folder + "stream | upper", "PIPELINE")
        command(vm, "run echo denied > " + folder + "colors.lua", "save refused")
        command(vm, "run lua " + folder + "calc.lua", "lua\t28")
        command(vm, "run python " + folder + "calc.py", "python 120")
        command(vm, "run wasm " + folder + "calc.wasm", "\n42\n")
        command(vm, "run wasm " + folder + "doc.wasm", "\n-13\n")
        command(vm, "run --read=message wasm " + folder + "doc.wasm", "\n84\n")
        command(vm, "run lua " + folder + "deny.lua", "isolated")
        command(vm, "run python " + folder + "deny.py", "ImportError")
        command(vm, "run --read=message lua " + folder + "doc.lua", "TWO PROCESSES")
        command(vm, "run --edit=message python " + folder + "doc.py")
        command(vm, "cat message", "granted")
        command(vm, "run echo two processes | upper > message")
        command(vm, "run wasm " + folder + "deny.wasm", "wasm:")
        command(vm, "run wasm " + folder + "mem.wasm", "wasm:")
        command(vm, "run wasm " + folder + "spin.wasm", "fuel")
        command(vm, "run lua " + folder + "spin.lua", "CPU budget exhausted")
        for n in ("big.bmp", "bad.bmp"):
            command(vm, "run photos " + folder + n, "invalid or oversized BMP")
        type_line(vm, "run photos " + folder + "test.bmp")
        time.sleep(0.5)
        im = vm.shot()
        cx, cy = im.width // 2, im.height // 2
        assert im.getpixel((cx - 4, cy)) == (0, 255, 0) and im.getpixel(
            (cx + 4, cy)
        ) == (255, 0, 0)
        vm.keys("r", "equal")
        im = vm.shot()
        assert im.getpixel((cx - 6, cy - 10)) == (0, 255, 0) and im.getpixel(
            (cx - 6, cy + 10)
        ) == (255, 0, 0)
        im.save(work / "photos-rotated.png")
        vm.keys("esc")
        command(vm, "mkdir albums")
        command(
            vm,
            "run --read="
            + folder
            + "test.bmp --edit=/albums/frame.bmp lua "
            + folder
            + "copy.lua",
        )
        vm.launch("photos")
        vm.keys("ctrl-l", "ctrl-a", "slash", *"albums", "ret", "ret")
        im = vm.shot()
        assert im.getpixel((cx - 4, cy)) == (0, 255, 0) and im.getpixel(
            (cx + 4, cy)
        ) == (255, 0, 0)
        vm.keys("esc", "alt-tab")
        command(vm, "run echo second > other")
        type_line(vm, "run code message other")
        vm.keys(
            "x",
            "ctrl-z",
            "z",
            "ctrl-s",
            "tab",
            "ctrl-f",
            "e",
            "c",
            "ret",
            "y",
            "ctrl-s",
            "esc",
        )
        command(vm, "cat message", "zTWO PROCESSES")
        command(vm, "cat other", "syecond")
        type_line(vm, "run code message")
        im = vm.shot()
        left, top = (im.width - 640) // 2, (im.height - 400) // 2
        pixel_text(im, "zTWO", left, top + 20, (233, 233, 244))
        vm.keys("ctrl-u", "3", "a", "9", "ret", "ctrl-s", "esc")
        type_line(vm, "run code message")
        im = vm.shot()
        pixel_text(im, "ΩzTWO", left, top + 20, (233, 233, 244))
        im.save(work / "code-utf8.png")
        vm.keys("esc")
        type_line(vm, "run code draft.txt draft.txt")
        vm.keys("a", "ctrl-s", "tab", "b", "ctrl-s")
        pixel_text(vm.shot(), "Save refused", left, top + 380, (186, 187, 255))
        vm.keys("esc", "esc")
        command(vm, "cat draft.txt", "a\n")
        vm.launch("terminal")
        type_line(vm, "sample tty")
        vm.keys("k")
        type_line(vm, "lua " + folder + "colors.lua")
        im = rendered_text(vm, "Red Ω", left, top + 5 * 20, (255, 133, 133))
        im.save(work / "terminal-ansi.png")
        vm.keys("e", "tab", "o", "k", "ret")
        rendered_text(vm, "ok", left, top + 7 * 20, (233, 233, 244))
        vm.keys("up")
        rendered_text(vm, "echo ok", left + 24, top + 380, (233, 233, 244))
        vm.keys("esc")
        command(vm, "pkg remove examples", "Staged remove examples")
        command(vm, "pkg commit", "Committed")
        command(vm, "run " + folder + "sample", "package executable unavailable")
        command(vm, "pkg install examples", "Staged install examples")
        command(vm, "pkg commit", "Committed")
        command(vm, "pkg remove system:photos", "Staged remove system:photos")
        command(vm, "pkg commit", "Committed")
        command(vm, "run photos " + folder + "test.bmp", "system package is removed")
        command(vm, "browser")
        expect_page(vm, (25, 32, 51))
        enter_address(vm, "ctrl-l", f"http://10.0.2.2:{port}/")
        expect_page(vm, (165, 50, 69))
        (work / "owner-serial").write_bytes((work / "serial").read_bytes())
    with installed(disk, work, first=False) as vm:
        command(vm, "cat message", "File not found")
        command(vm, "pkg install system:photos", "First installed account required")
        command(vm, "run " + folder + "sample", "SDK v1")
        command(vm, "run photos " + folder + "test.bmp", "system package is removed")
    with installed(disk, work) as vm:
        command(vm, "pkg install system:photos", "Staged install system:photos")
        command(vm, "pkg commit", "Committed")
    with installed(disk, work) as vm:
        command(vm, "run photos " + folder + "bad.bmp", "invalid or oversized BMP")
    print(
        "PASS: disk-only CPL3 apps, streams, private documents, signed packages, runtimes, budgets and reboot isolation"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "fixture", type=Path, help="stopped original alice/blair two-account QA disk"
    )
    parser.add_argument(
        "--keep",
        type=Path,
        help="new private directory for disposable fixture and evidence",
    )
    parser.add_argument("--smp", type=int, choices=[1, 2, 4, 8, 16, 32],
                        help="pipeline gate on an ext4 OOBE QA snapshot; requires --keep")
    parser.add_argument("--nvme", action="store_true", help="--smp fixture was enrolled on NVMe")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--foreground", action="store_true", help="run interactive jobs on the --smp snapshot")
    mode.add_argument("--background", action="store_true", help="exercise installed job control and independent execution")
    mode.add_argument("--typing", action="store_true", help="burst input and rendered nested output on the --smp snapshot")
    mode.add_argument("--receipts", action="store_true", help="verify package selection and sector counts per command")
    parser.add_argument("--tcg", action="store_true", help="use TCG for an --smp test")
    parser.add_argument("--cross-tick", action="store_true",
                        help="test background publication and foreground scheduling across PIT boundaries in a disposable build")
    args = parser.parse_args()
    if args.cross_tick and (not args.background or args.smp not in (8, 16, 32)):
        parser.error("--cross-tick requires --background and --smp 8, 16 or 32")
    if (args.foreground or args.background or args.typing or args.receipts or args.tcg) and not args.smp:
        parser.error("--foreground, --background, --typing, --receipts and --tcg require --smp")
    if args.smp:
        if not args.keep:
            parser.error("--smp requires --keep NEW_DIRECTORY")
        work = args.keep.resolve()
        disk = args.fixture
        if args.cross_tick:
            disk = crossing_fixture(disk, work, args.smp)
            work = work / "boot"
        pipeline_gate(disk.resolve(), work, args.smp, args.nvme,
                      args.foreground, args.typing, args.tcg, args.background, args.receipts, args.cross_tick)
        if args.receipts and args.nvme:
            receipt_trace(args.keep)
        sys.exit(0)
    if not args.fixture.is_file() or args.fixture.is_symlink():
        parser.error("use the stopped two-account test_installer.py image")
    test_update_stage.FIXTURE_PASSWORDS = (test_update_stage.FIRST_PASSWORD,
                                           test_update_stage.SECOND_PASSWORD)
    if args.keep:
        args.keep.mkdir(mode=0o700)
        exercise(args.fixture, args.keep.resolve())
    else:
        with tempfile.TemporaryDirectory() as tmp:
            exercise(args.fixture, Path(tmp))
