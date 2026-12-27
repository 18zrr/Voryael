"""Verify real QEMU scanouts, cursor scaling, tile restoration and fenced VirGL."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile
import time

from PIL import Image, ImageChops
from test_desktop_polish import boot
from test_installer import wait


def serial(vm):
    return re.sub(r"\[sched\] tick=0x[0-9a-f]+\n", "", (vm.work / "serial").read_text())


def head(vm):
    path = vm.work / "head.ppm"
    vm.cmd("screendump", filename=str(path), device="gpu", head=0)
    with Image.open(path) as image:
        return image.convert("RGB")


def hotplug(iso, work):
    """Run under dbus-run-session; change real QEMU connector state at runtime."""
    args = ["-device", "virtio-gpu-pci,id=gpu,xres=1280,yres=960,max_outputs=2", "-display", "dbus"]
    def connect(console, width, height):
        subprocess.run(["gdbus", "call", "--session", "--dest", "org.qemu", "--object-path",
                        f"/org/qemu/Display1/Console_{console}", "--method",
                        "org.qemu.Display1.Console.SetUIInfo", "0", "0", "0", "0",
                        str(width), str(height)], check=True, stdout=subprocess.DEVNULL)
        time.sleep(1.5)
    with boot(iso, work, None, args) as vm:
        vm.enter("gpu on")
        connect(2, 1024, 768)
        vm.enter("gpu status")
        assert "enabled mask 0x0003" in serial(vm)
        vm.enter("gpu head 1")
        vm.enter("gpu status")
        assert "GPU head 1 1024x768" in serial(vm)
        connect(2, 0, 0)
        connect(1, 1000, 750)
        vm.enter("gpu status")
        assert "GPU head 0 1000x750" in serial(vm)
        print("PASS: live second-head connection, selection, removal and resize")


def exercise(iso, work, rendernode):
    driver = "virtio-gpu-gl-pci" if rendernode else "virtio-gpu-pci"
    args = ["-device", f"{driver},id=gpu,xres=1280,yres=960"]
    if rendernode:
        args += ["-display", f"egl-headless,rendernode={rendernode}"]
    with boot(iso, work, None, args) as vm:
        vm.enter("display 1280x800")
        vm.keys(*"gpu", "spc", *"intel", "minus", *"info", "spc", "0", "0",
                "shift-semicolon", "0", "2", "dot", "0", "ret")
        time.sleep(.2)
        assert "requires Comet Lake GT2" in serial(vm)
        vm.enter("gpu on")
        vm.enter("gpu status")
        assert "GPU head 0 1280x960 at 1x, EDID true" in serial(vm)
        if rendernode:
            tid = vm.cmd("query-cpus-fast")[0]["thread-id"]
            status = Path(f"/proc/{tid}/status").read_text()
            pid = int(re.search(r"^Tgid:\s+(\d+)", status, re.M)[1])
            # Verify which DRM device QEMU opened; report actual kernel engine accounting.
            fds = [p for p in Path(f"/proc/{pid}/fd").iterdir()
                   if p.resolve() == rendernode.resolve()]
            assert fds, "no QEMU fd for the requested DRM render node"
            def engine_time():
                # FDs for one DRM client can be duplicated. Compare each
                # counter with itself instead of summing duplicated times.
                readings = {}
                for fd in fds:
                    info = Path(f"/proc/{pid}/fdinfo/{fd.name}").read_text()
                    for engine, ns in re.findall(
                            r"^drm-engine-(render|gfx|graphics|3D):\s+(\d+) ns$", info, re.M | re.I):
                        readings[fd.name, engine] = int(ns)
                return readings
            before = engine_time()
            for attempt in range(2):
                vm.enter("gpu clear")
                assert serial(vm).count("16 red pixels verified") == attempt + 1
            print(Path(f"/proc/{pid}/fdinfo/{fds[0].name}").read_text())
            after = engine_time()
            delta = max((after[k]-ns for k, ns in before.items()), default=0)
            assert delta > 0, "could not verify hardware render-engine execution in fdinfo"
            print(f"QEMU hardware render-engine delta over exercise: {delta} ns")
            print(re.findall(r"VirGL: 16 red pixels verified; fenced submit \d+ guest TSC ticks", serial(vm)))
            return
        vm.enter("gpu clear")
        assert "VirGL not negotiated" in serial(vm)
        vm.launch("explorer")
        vm.move(0, 0)
        area = (180, 90, 1100, 790)
        before = head(vm).crop(area).tobytes()
        vm.keys("ctrl-alt-t")
        time.sleep(.5)
        tiled = head(vm).crop(area).tobytes()
        assert before != tiled, "tile chord did not move windows"
        vm.keys("ctrl-alt-f", "ctrl-alt-f", "ctrl-alt-t")
        time.sleep(.5)
        assert head(vm).crop(area).tobytes() == before, "floating geometry not restored"
        vm.launch("terminal")
        vm.enter("tile gap 20")
        vm.enter("tile on")
        assert "Tiling on, gap 20, 2 tiled" in serial(vm)
        vm.enter("gpu extend")
        wait(work, "VirtIO desktop 2560x800", timeout=10)
        vm.enter("gpu 2x")
        wait(work, "VirtIO desktop 1920x480", timeout=10)
        first = vm.shot()
        second = head(vm)
        assert first.size == (1280, 800) and second.size == (1280, 960)
        assert len(second.getcolors(1 << 24)) > 8
        logical = second.resize((640, 480), Image.Resampling.NEAREST)
        assert logical.resize(second.size, Image.Resampling.NEAREST).tobytes() == second.tobytes()
        # Compare an otherwise passive rectangle on the second monitor only.
        vm.move(1400, 60)
        time.sleep(.3)
        start = head(vm)
        vm.hmp("mouse_move 25 0")
        time.sleep(.2)
        delta = ImageChops.difference(start, head(vm)).crop((210, 80, 360, 185)).getbbox()
        assert delta and delta[2]-delta[0] >= 50, "logical pointer failed to cross the 2x head"
        vm.enter("gpu left")
        wait(work, "VirtIO desktop 1920x480", 2, timeout=10)
        vm.enter("gpu status")
        wait(work, "at 2x", timeout=10)
        vm.enter("gpu off")
        wait(work, "CPU firmware output", timeout=10)
        vm.enter("tile off")
        vm.enter("gpu status")
        wait(work, "CPU firmware output", 2, timeout=10)
        print("PASS: fenced 2D, EDID, dual physical scanouts, mixed DPI cursor, tiles and firmware restore")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("--rendernode", type=Path)
    parser.add_argument("--hotplug", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        if args.hotplug:
            hotplug(args.iso.resolve(), Path(work))
        else:
            exercise(args.iso.resolve(), Path(work), args.rendernode)
