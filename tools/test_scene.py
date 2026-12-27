"""Verify the installed layout service and local recovery on disposable ATA snapshots."""
import argparse
import io
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import time

from PIL import ImageChops

from bench_kernel import digest
from system_update import ESP, extra_bytes
from test_apps_stage import command, desktop_only
from test_installer import wait
from test_pulsar import desktop, dock_cells, dock_indicator


def simulate(disk, work, case):
    """Provide an alternate layout client only on a private copy of the enrolled guest."""
    dest = work / "qa.img"
    with disk.open("rb") as src, dest.open("xb") as out:
        shutil.copyfileobj(src, out)
    esp = f"{dest}@@{ESP + extra_bytes(dest.stat().st_size)}"
    kernel = bytearray(subprocess.check_output(["mtype", "-i", esp, "::system.bin"]))
    bundle = Path("target/apps-stage/apps.tar").read_bytes()
    assert kernel.count(bundle) == 1, "build the installed fixture with the current apps.tar"
    with tarfile.open(fileobj=io.BytesIO(bundle)) as archive:
        scene = archive.getmember("scene")
    base = kernel.index(bundle)
    if case == "missing":
        kernel[base + scene.offset] = ord("x")
    else:
        # A tiny freestanding test client. One misses its deadline, one
        # exits without reading, and one sends an outdated sequence number.
        source = {
            "timeout": "1: pause; jmp 1b",
            "exit": "mov $1, %eax; xor %edi, %edi; syscall",
            "stale": """
                sub $640, %rsp
                mov %rsp, %rdi
                mov $640, %esi
                xor %edx, %edx
                mov $7, %eax
                syscall
                decl 4(%rsp)
                mov $2, %eax
                syscall
            """,
        }[case]
        obj, app = work / "test.o", work / "client.elf"
        subprocess.run(["as", "--64", "-o", obj], check=True, text=True,
                       input=".global _start\n.text\n_start:\n" + source + "\nud2\n")
        subprocess.run(["ld.lld", "--static", "-pie", "--no-dynamic-linker", "-Bsymbolic",
                        "-z", "text", "-z", "relro", "-z", "now", "-s", "-z", "separate-code",
                        "-o", app, obj], check=True)
        assert app.stat().st_size <= scene.size
        start = base + scene.offset_data
        kernel[start:start + scene.size] = app.read_bytes().ljust(scene.size, b"\0")
    payload = work / "system.bin"
    payload.write_bytes(kernel)
    subprocess.run(["mcopy", "-o", "-i", esp, payload, "::system.bin"], check=True)
    assert subprocess.check_output(["mtype", "-i", esp, "::system.bin"]) == kernel
    return dest


def exercise(disk, work, case, tcg, changes=0, refusal=None):
    work.mkdir(parents=True, exist_ok=False)
    reason = {"missing": "missing layout ELF", "timeout": "layout deadline",
              "stale": "invalid layout reply", "exit": "layout protocol violation"}.get(case)
    if refusal is not None:
        assert case == "normal"
        reason = refusal
    elif reason:
        disk = simulate(disk, work, case)
    with desktop(disk, work, ["-no-shutdown"], cpus=4, kvm=not tcg, terminal=False) as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.6)
            image = vm.shot()
            image.save(work / (name + ".png"))
            return image

        wait(work, "[scene] local layout: " + reason if reason else "[scene] CPL3 layout", timeout=10)
        start = capture("start")
        assert start.size == (1024, 768) and max(dock_indicator(start, 0)) < 100
        vm.click(*dock_cells(start)[0])
        vm.move(0, 0)
        terminal = capture("terminal")
        assert max(dock_indicator(terminal, 0)) > 160
        if reason:
            command(vm, "kstats", "[process] active=0\n")
        else:
            first = desktop_only(vm)
        command(vm, "run scene", "unknown foreground application")
        vm.launch("explorer")
        vm.keys("meta_l-ret")
        command(vm, "tile gap 20")
        command(vm, "tile on", "Tiling on, gap 20, 2 tiled")
        tiled = capture("tiled")
        overview = capture("overview", "meta_l-tab")
        for box in [(189, 285, 473, 409), (547, 285, 827, 409), (414, 52, 608, 90)]:
            assert ImageChops.difference(tiled.crop(box), overview.crop(box)).getbbox(), box
        vm.keys("esc", "meta_l-ret")
        command(vm, "tile off", "Tiling off")
        floating = capture("floating")
        assert ImageChops.difference(tiled, floating).crop((78, 40, 945, 176)).getbbox()
        if changes:
            def sample():
                stats = command(vm, "kstats", "stalls=0")
                free = int(re.search(r"\bfree_frames=(\d+)", stats)[1])
                committed = int(re.search(r"\bcommitted=(\d+)", stats)[1])
                return free + committed // 4096

            # Keep both windows alive. Repeated layout changes must leave
            # the parked service, frame balance and rendered desktop intact.
            baseline = sample()
            for i in range(changes):
                gap = 8 + (i % 7) * 4
                command(vm, f"tile gap {gap}")
                command(vm, "tile on", f"Tiling on, gap {gap}, 2 tiled")
                if i == changes - 1:
                    changed = capture("changed")
                    assert ImageChops.difference(changed, floating).crop((78, 40, 945, 176)).getbbox()
                command(vm, "tile off", "Tiling off")
            assert sample() == baseline
            print("PASS: layout cycles", changes, "frames including committed", baseline)
        if reason:
            command(vm, "kstats", "[process] active=0\n")
        else:
            def runtime(text):
                return int(re.search(r"Waiting Voryael UI .*runtime_tsc=(\d+)", text)[1])
            assert runtime(desktop_only(vm)) > runtime(first)
        vm.enter("shutdown")
        assert vm.wait_shutdown(10) == "shutdown"
    text = (work / "serial").read_text()
    assert "KERNEL PANIC" not in text and "watchdog stall" not in text
    if reason:
        assert text.count("[scene] local layout:") == 1 and "[scene] CPL3 layout" not in text
        assert text.count("[scene] retired pid=") == int(case != "missing" and refusal is None)
    else:
        assert "[scene] local layout:" not in text
        pid, = re.findall(r"\[scene\] CPL3 layout pid=(\d+) ready", text)
        count, = re.findall(rf"\[scene\] retired pid={pid} replies=(\d+)", text)
        assert int(count) >= 5 + changes * 2
    print("PASS:", case, digest(disk), digest(work / "serial"), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("disk", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--tcg", action="store_true")
    parser.add_argument("--changes", type=int, default=0, help="additional tile/restore cycles per case")
    cases = ("normal", "missing", "exit", "timeout", "stale")
    parser.add_argument("--cases", nargs="+", choices=cases, default=cases)
    args = parser.parse_args()
    if args.disk.is_symlink() or not args.disk.is_file() or "," in str(args.work.resolve()):
        parser.error("use an enrolled regular QA disk and a new work directory")
    original = digest(args.disk)
    for case in args.cases:
        exercise(args.disk.resolve(), args.work.resolve() / case, case, args.tcg, args.changes)
        assert digest(args.disk) == original
