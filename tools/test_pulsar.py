"""Pulsar installed desktop gates on a snapshot of test_installer's fixture."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import time
import system_update
from qemu_cpu import CpuTime

from test_desktop_polish import boot, installed_drive
from test_graphics_stage import head, serial
from test_installer import wait
import test_installer
from system_update import MAX_SIZE, SIZE
from release_metadata import metadata


def install(iso, work, uefi, disk_bytes=SIZE):
    """Preserve the serial logs and boot screens for each installation gate."""
    work.mkdir(parents=True, exist_ok=True)
    version, codename = metadata()
    title = f"Voryael v{version} - {codename}"
    original = test_installer.boot

    @contextmanager
    def evidence(*args, **kwargs):
        started = time.monotonic()
        with original(*args, **kwargs) as vm:
            name = "installer" if args[0] else "oobe" if kwargs.get("prompt")==b"Set up Voryael" else ("safe" if "-device" in args[3]
                    and "virtio-gpu-pci" in args[3] else "installed")
            print(name, "seconds to serial marker", round(time.monotonic()-started, 3))
            time.sleep(.6)
            vm.shot().save(work / (name + ".png"))
            if name == "installer":
                assert "WelcomeScreen / greeting" in serial(vm)
            yield vm
            log = serial(vm)
            (work / (name + ".log")).write_text(log)
            if name == "installer":
                assert "interactive shell" not in log and "Voryael Login" not in log
            else:
                assert title + " - interactive shell" in log

    test_installer.boot = evidence
    try:
        test_installer.exercise(iso, work, uefi, safe_graphics=uefi, apps=True,
                                require_ext4=True, disk_bytes=disk_bytes)
    finally:
        test_installer.boot = original


@contextmanager
def desktop(disk, work, extra=(), snapshot=True, nic="none", *, cpus=None,
            nvme=False, kvm=False, terminal=True):
    work.mkdir(parents=True, exist_ok=True)
    if not disk.is_file() or disk.is_symlink() or "," in str(disk):
        raise ValueError("use a regular, stopped QA image")
    drive = installed_drive(disk, True) if nvme else [
        "-drive", f"file={disk},id=dest,format=raw,if=none", "-device",
        "ide-hd,drive=dest,bus=ide.0,unit=0,serial=target01"]
    cpu = ["-accel", "kvm", "-cpu", "host"] if kvm else ["-cpu", "max"]
    args = ["-m", "2048" if kvm else "1024", *cpu, *(["-snapshot"] if snapshot else []),
            *(["-smp", str(cpus)] if cpus else []), *drive, *extra]
    with boot(None, work, None, args, nic=nic, boot_media=["-boot", "c"], prompt=b"Voryael Login") as vm:
        vm.enter("alice")
        vm.enter(test_installer.FIRST_PASSWORD)
        wait(work, "voryael> ")
        if cpus:
            assert f"[smp] online={cpus}\n" in serial(vm)
        if terminal:
            vm.keys("meta_l-ret")
        yield vm


def browser(disk,work):
    from http.server import ThreadingHTTPServer
    import threading
    from test_servo_desktop import Fixture, enter_address, expect_page
    with ThreadingHTTPServer(("127.0.0.1",0), Fixture) as server:
        server.counts = {}
        thread=threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            with desktop(disk,work,nic="user,model=e1000") as vm:
                started=time.monotonic()
                vm.launch("browser")
                expect_page(vm,(25,32,51))
                print("Launchpad to Browser page sample",round(time.monotonic()-started,2),"s")
                vm.shot().save(work/"browser.png")
                address=f"http://10.0.2.2:{server.server_port}"
                enter_address(vm,"ctrl-l",address+"/article.html")
                x,y=expect_page(vm,(165,50,69))
                vm.click(x,y)
                expect_page(vm,(39,91,214))
                vm.keys("k")
                expect_page(vm,(42,199,148))
                vm.keys("ctrl-t")
                expect_page(vm,(25,32,51))
                vm.keys("ctrl-tab")
                expect_page(vm,(42,199,148))
                vm.keys("ctrl-r")
                expect_page(vm,(165,50,69))
                enter_address(vm,"meta_l-spc",address+"/preferences")
                expect_page(vm,(255,0,102))
                vm.keys("meta_l-spc",*"appearance","ret","m")
                enter_address(vm,"meta_l-spc",address+"/preferences")
                expect_page(vm,(17,136,85))
                print("PASS: Browser, HTTP, pointer, DOM keyboard, tabs, reload, Search, reduced motion")
        finally:
            server.shutdown()
            thread.join()


def performance(disk, work):
    """Same installed workload on two snapshots, including CPU and heap costs."""
    with desktop(disk, work) as vm:
        vm.enter("tasks")
        vm.launch("settings")
        vm.move(15, 150)
        cpu = CpuTime(vm)

        for name in ("idle", "pointer", "workspaces", "overview"):
            start, initial = time.monotonic(), cpu()
            for i in range(180):
                if name == "pointer":
                    vm.hmp(f"mouse_move {2 if i%2 else -2} 0")
                if name in ("workspaces", "overview") and i % 30 == 0:
                    chord = ("meta_l-pgdn" if name == "workspaces"
                             else ("meta_l-tab" if i % 60 == 0 else "esc"))
                    vm.hmp(f"sendkey {chord} 35")
                time.sleep(max(0, start+(i+1)/60-time.monotonic()))
            print(f"{disk.parent.name} {name}: {cpu()-initial:.2f} vCPU s / "
                  f"{time.monotonic()-start:.2f} wall s")
        vm.keys("meta_l-ret")
        vm.enter("tasks")
        vm.enter("frames")
        print(serial(vm)[-950:])
        assert serial(vm).count("Kernel heap bytes:") == 2 and "frames=" in serial(vm)


def modes(disk, work):
    with desktop(disk, work, ["-global", "VGA.vgamem_mb=64"]) as vm:
        for width, height in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)]:
            mode = f"{width}x{height}"
            vm.enter("display " + mode)
            wait(work, "[display] applied " + mode, timeout=15)
            time.sleep(1.3)
            frame = vm.shot()
            assert frame.size == (width, height), frame.size
            frame.save(work / f"desktop-{mode}.png")
        vm.keys("ctrl-alt-t")
        vm.launch("settings")
        time.sleep(1.5)
        vm.shot().save(work / "tiling-4k.png")
        vm.keys("meta_l-l")
        wait(work, "Session locked")
        time.sleep(1)
        vm.shot().save(work / "lock-4k.png")
        vm.enter("alice")
        vm.enter(test_installer.FIRST_PASSWORD)
        time.sleep(3)
        vm.keys("meta_l-ret")
        vm.enter("tasks")
        wait(work, "Kernel heap bytes:", timeout=15)
        assert vm.shot().size == (3840, 2160)
        print(serial(vm)[-950:])
        print("PASS: std VGA modes, 4K lock and owner recovery")


def latency(disk, work, *, cpus=None, nvme=False, kvm=False):
    """Measure until QMP shows a change away from cursor, clock and caret."""
    from PIL import Image, ImageChops
    samples, raw = {}, {}
    with desktop(disk, work, cpus=cpus, nvme=nvme, kvm=kvm, terminal=False) as vm:
        path = work / "probe.ppm"
        # Exclude first paint, the login notification and any Terminal animation.
        wait(work, "[sched] tick=", count=5, timeout=30)
        initial = vm.shot()
        initial.save(work / "desktop.png")
        assert max(dock_indicator(initial, 0)) < 100
        cpu = CpuTime(vm)
        for mode in ("idle", "pointer"):
            before = cpu.sample()
            started = time.monotonic()
            for i in range(180):
                if mode == "pointer":
                    vm.hmp(f"mouse_move {2 if i % 2 else -2} 0")
                time.sleep(max(0, started + (i + 1) / 60 - time.monotonic()))
            wall = time.monotonic() - started
            delta = [round(y-x, 4) for x, y in zip(before, cpu.sample())]
            raw[mode] = {"wall_s": wall, "vcpu_s": delta, "source": cpu.source}
            samples[mode + "_vcpu_s"] = [round(sum(delta), 4)]
        vm.keys("meta_l-ret")
        time.sleep(.6)
        terminal = vm.shot()
        terminal.save(work / "terminal.png")
        assert max(dock_indicator(terminal, 0)) > 160

        def capture(box):
            vm.cmd("screendump", filename=str(path))
            with Image.open(path) as frame:
                return frame.crop(box)

        def sample(command, box):
            before = capture(box)
            start = time.monotonic()
            vm.hmp(command)
            while time.monotonic() - start < 3:
                diff = ImageChops.difference(before, capture(box)).convert("L")
                if sum(diff.histogram()[12:]) > 200:
                    return round(1000 * (time.monotonic() - start), 1)
            raise AssertionError((command, box))

        def report(name, commands, box):
            times = []
            for command in commands:
                time.sleep(.45)
                times.append(sample(command, box))
            samples[name + "_ms"] = times
            print(name, "ms", times, "median", sorted(times)[len(times)//2])

        for name, point, box in [
                ("move", (315, 78), (72, 50, 220, 130)),
                ("resize", (848, 550), (836, 200, 930, 390))]:
            vm.move(*point)
            vm.hmp("mouse_button 1")
            report(name, ["mouse_move 45 0", "mouse_move -45 0"] * 5 + ["mouse_move 45 0"], box)
            vm.hmp("mouse_move -45 0")
            time.sleep(.3)
            vm.hmp("mouse_button 0")
        report("workspace", ["sendkey meta_l-pgdn 35"] * 11, (96, 58, 800, 128))
        vm.keys("meta_l-pgdn")
        report("overview", ["sendkey meta_l-tab 35", "sendkey esc 35"] * 5
               + ["sendkey meta_l-tab 35"], (96, 58, 800, 128))
        vm.keys("esc")
        time.sleep(.6)
        settings = dock_cells(vm.shot())[3]
        vm.move(*settings)
        time.sleep(.4)
        vm.hmp("mouse_button 1")
        time.sleep(.08)
        samples["settings_ms"] = [sample("mouse_button 0", (260, 120, 795, 430))]
        print("settings launch via panel ms", samples["settings_ms"][0])
        time.sleep(.6)
        vm.shot().save(work / "settings.png")
        vm.keys("meta_l-ret")
        vm.enter("tasks")
        vm.enter("frames")
        wait(work, " frames=", timeout=10)
        text = serial(vm)
        live, committed = map(int, re.findall(r"Kernel heap bytes: (\d+) / (\d+)", text)[-1])
        samples.update(heap_live_bytes=[live], heap_capacity_bytes=[committed])
        raw["frames"] = list(map(int, re.findall(
            r"ticks=(\d+) frames=(\d+) cursor=(\d+) pixels=(\d+)", text)[-1]))
        (work / "measurements.json").write_text(json.dumps(dict(samples=samples, raw=raw),
                                                           indent=2) + "\n")
    return samples


def swipe(vm, count, dy=0, dx=0, spread=0):
    for phase in ("begin", "update", "end"):
        events = []
        for i in range(count):
            def event(kind, axis="x", value=0):
                events.append({"type": "mtt", "data": {"type": kind, "slot": i,
                    "tracking-id": -1 if phase == "end" else i, "axis": axis, "value": value}})
            event(phase)
            if phase != "end":
                delta = dx + (2 * i - 1) * spread if phase == "update" else 0
                event("data", "x", 9000 + i * (10000 if count == 2 else 4000) + delta)
                event("data", "y", 16000 + (dy if phase == "update" else 0))
        vm.cmd("input-send-event", events=events)
        time.sleep(.15)
    time.sleep(.6)


def contacts(disk, work):
    with desktop(disk, work, ["-device", "virtio-multitouch-pci"]) as vm:
        assert "VirtIO contacts ready" in serial(vm), serial(vm)[-900:]
        time.sleep(.6)
        # Terminal caret blinks. Compare its frame, title and first line.
        title = (92, 54, 870, 140)
        original = vm.shot().crop(title)
        swipe(vm, 3, -1200)
        assert original == vm.shot().crop(title)
        swipe(vm, 3, -7800)
        empty = vm.shot()
        empty.save(work / "swipe.png")
        assert original != empty.crop(title)
        swipe(vm, 4, 8200)
        overview = vm.shot()
        overview.save(work / "touch-overview.png")
        assert overview.crop((0, 0, 920, 100)) != empty.crop((0, 0, 920, 100))
        vm.keys("esc")
        swipe(vm, 3, 7800)
        assert original == vm.shot().crop(title)
        print("PASS: VirtIO contact threshold, workspace, overview, return")
        vm.launch("settings")
        vm.keys("ctrl-alt-t")
        time.sleep(.8)
        # Compare static window decoration, away from caret and uptime.
        bar = (0, 12, 1024, 50)
        right = vm.shot().crop(bar)
        swipe(vm, 3, dx=6500)
        left = vm.shot().crop(bar)
        assert left != right
        swipe(vm, 2, spread=3400)
        enlarged = vm.shot()
        enlarged.save(work / "spread.png")
        assert enlarged.crop(bar) != left
        swipe(vm, 2, spread=-3400)
        assert vm.shot().crop(bar) == left
        swipe(vm, 3, dx=-6500)
        assert vm.shot().crop(bar) == right
        print("PASS: horizontal column navigation, spread and pinch")
        vm.keys("meta_l-l")
        wait(work, "Session locked")
        swipe(vm, 3, -7800)
        vm.enter("alice")
        vm.enter(test_installer.FIRST_PASSWORD)
        time.sleep(3)
        assert vm.shot().crop(bar) == right
        print("PASS: locked contacts discarded before session recovery")


def dock_cells(frame):
    """Locate default Afterglow app tiles from the resting scanout, excluding
    the separate workspace control, spark and text in the status tray."""
    w, h = frame.size
    y = h - 42
    # A horizontal chord just above the glyphs intersects each pastel tile.
    runs = []
    start = None
    for x in range(w):
        red, green, blue = frame.getpixel((x, y - 16))
        if min(red, green, blue) > 85 and max(red, green, blue) > 160:
            if start is None:
                start = x
        elif start is not None:
            if 24 <= x - start <= 38:
                runs.append(((x + start) // 2, y))
            start = None
    assert len(runs) >= 5, runs
    return runs


def dock_indicator(frame, index):
    """Sample the center of the default running line at rest."""
    x, y = dock_cells(frame)[index]
    return frame.getpixel((x, y + 20))


def startup(iso, work):
    """Check the default Live desktop before sending any launch shortcut."""
    work.mkdir(parents=True, exist_ok=True)
    with boot(iso, work, None, ["-m", "1024", "-cpu", "max"], open_terminal=False) as vm:
        initial = vm.shot()
        initial.save(work / "desktop.png")
        assert max(dock_indicator(initial, 0)) < 100
        vm.keys("alt-tab")
        vm.enter("version")
        assert serial(vm).count("voryael> ") == 1
        vm.click(*dock_cells(initial)[0])
        vm.move(40, 40)  # Let the dock return to its resting size.
        vm.enter("version")
        wait(work, "(x86_64, Limine)", timeout=10)
        opened = vm.shot()
        opened.save(work / "terminal.png")
        assert max(dock_indicator(opened, 0)) > 160
        print("PASS: Terminal starts closed, ignores typing and opens from the dock")


def wallpapers(iso, work):
    """Compare the default Live desktop and a full Style cycle with the source JPEGs."""
    from PIL import Image, ImageChops, ImageOps, ImageStat

    sources = Path(__file__).resolve().parents[1] / "kernel/src/wm/wallpapers"
    names = ("lone-pine", "dunes", "frost", "city-rain", "peaks", "onyx")
    work.mkdir(parents=True, exist_ok=True)
    with boot(iso, work, None, ["-m", "1024", "-cpu", "max"], open_terminal=False) as vm:
        initial = vm.shot()
        width, height = initial.size
        settings = dock_cells(initial)[3]
        for i, name in enumerate((*names, names[0])):
            if i:
                vm.click(*settings)
                if i == 1:
                    vm.keys("tab", "tab")  # System → Display → Style
                # The first window is centered in the area above the dock.
                vm.click(width // 2 + 26, (height - 84 - 580) // 2 + 161)
                vm.click(*settings)  # Minimize to expose the entire image.
                vm.move(20, 24)
            frame = vm.shot() if i else initial
            frame.save(work / f"{i}-{name}.png")
            with Image.open(sources / (name + ".jpg")) as source:
                ref = ImageOps.fit(source, frame.size, method=Image.Resampling.BILINEAR)
            # Ignore the dock. Allow for JPEG rounding, resampling and the pointer.
            diff = ImageChops.difference(frame, ref).crop((0, 0, width, height - 92))
            error = ImageStat.Stat(diff).mean
            assert max(error) < 3, (name, error)
        assert "could not render built-in wallpaper" not in serial(vm)
        print("PASS: six wallpaper matches and wraparound to Lone Pine")


def dock_hover_frames(vm, box, count, interval):
    """The pointer starts 84 px above a tile. Sample the scanout, not the model."""
    from PIL import Image
    path = vm.work / "sample.ppm"
    started = time.monotonic()
    vm.hmp("mouse_move 0 84")
    for i in range(count):
        time.sleep(max(0, started + i * interval - time.monotonic()))
        vm.cmd("screendump", filename=str(path))
        with Image.open(path) as frame:
            yield frame.crop(box)


def dock_profiles(disk, work):
    """Select all five profiles in Settings and measure movement on the adjacent tile."""
    from PIL import Image
    with desktop(disk, work) as vm:
        vm.move(40, 40)
        x, y = dock_cells(vm.shot())[1]
        # Exclude both the pointer and the non-animated label at y - 37.
        box = (x - 90, y - 32, x - 26, y + 25)
        for profile in ("balanced", "smooth", "fast", "disabled", "custom"):
            if profile != "balanced":
                vm.keys("meta_l-spc", *"dock", "ret", "ret", "pgdn", "pgdn", "ret")
                if profile == "custom":
                    # Increase Duration from 140 to 240 ms, then return to Profile.
                    vm.keys("down", "right", *(["ret"] * 5), "up", "left")
                vm.shot().save(work / (profile + "-settings.png"))
                vm.keys("left", "ret")
            time.sleep(.65)
            vm.move(x, y - 84)
            start = vm.shot().crop(box)
            frames = [start, *dock_hover_frames(vm, box, 37, .010)]
            end = vm.shot()
            end.save(work / (profile + ".png"))
            strip = Image.new("RGB", (start.width * len(frames), start.height))
            for i, frame in enumerate(frames):
                strip.paste(frame, (i * start.width, 0))
            strip.save(work / (profile + "-samples.png"))
            distinct = len({frame.tobytes() for frame in frames})
            print(profile, distinct, "distinct neighboring tile crops")
            if profile == "disabled":
                assert start == end.crop(box) and distinct == 1
            else:
                assert start != end.crop(box) and distinct >= 3, profile
            vm.move(40, 40)
            time.sleep(.7)
        print("PASS: Settings profiles, animated neighbor and stationary Disabled tile")


def dock_sessions(source, work):
    """Test foreground ownership, minimize/restore and workspace-local Explorer."""
    from PIL import Image
    work.mkdir(parents=True)
    disk = work / "desktop.img"
    shutil.copyfile(source, disk)
    image, start = stopped_profile(disk, work, "photos")
    # Give Photos a real file in Alice's private volume on this copy only.
    bmp = Image.new("RGB", (8, 8), (255, 0, 0))
    bmp.paste((0, 255, 0), (0, 0, 4, 8))
    bmp.save(work / "test.bmp")
    for command in ("write test.bmp /profile/test.bmp",
                    "set_inode_field /profile/test.bmp uid 1000",
                    "set_inode_field /profile/test.bmp gid 1000",
                    "set_inode_field /profile/test.bmp mode 0100600"):
        subprocess.run(["debugfs", "-w", "-R", command, image], cwd=work, check=True)
    assert profile_file(image, "test.bmp") == (work / "test.bmp").read_bytes()
    subprocess.run(["e2fsck", "-fn", image], check=True)
    with disk.open("r+b") as dst, image.open("rb") as src:
        dst.seek(start)
        shutil.copyfileobj(src, dst)

    with desktop(disk, work) as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.6)
            frame = vm.shot()
            frame.save(work / (name + ".png"))
            return frame

        vm.move(40, 40)
        base = capture("base")
        explorer = dock_cells(base)[1]
        accent = dock_indicator(base, 0)
        vm.enter("run photos test.bmp")
        pic = capture("photos")
        assert pic.getpixel((508, 384)) == (0, 255, 0)
        assert pic.getpixel((516, 384)) == (255, 0, 0)
        assert len(dock_cells(pic)) == 6 and dock_indicator(pic, -1) == accent
        assert dock_indicator(pic, 0) != accent
        assert dock_indicator(capture("back", "esc"), 0) == accent

        activate = ("f6", "right", "ret")
        assert dock_indicator(capture("files", *activate), 1) == accent
        hidden = capture("hidden", *activate)
        assert dock_indicator(hidden, 1) != accent and dock_indicator(hidden, 0) == accent
        assert dock_indicator(capture("restore", *activate), 1) == accent
        # The global row brings us back to Explorer on space one.
        assert dock_indicator(capture("empty", "meta_l-pgdn"), 1) != accent
        assert dock_indicator(capture("remote", *activate), 1) == accent
        # Behavior → This space only: the same action opens a local instance.
        vm.keys("meta_l-spc", *"dock", "ret", "ret", "pgdn", "pgdn", "pgdn",
                "down", "down", "down", "ret", "right", "down", "down", "ret")
        assert max(dock_indicator(capture("local", "meta_l-pgdn"), 1)) < 100
        assert dock_indicator(capture("second", *activate), 1) == accent
        vm.move(*explorer)
        second = capture("second-hint")
        vm.move(40, 40)
        capture("first", "meta_l-pgup")
        vm.move(*explorer)
        first = capture("first-hint")
        # Isolate the window number from the changing glass backdrop and
        # the adjacent space and focus labels. Both must show a readable ID.
        def window_number(frame):
            number = frame.crop((371, 647, 383, 668)).convert("L")
            return number.point(lambda p: 255 if p >= 160 else 0)

        one, two = window_number(first), window_number(second)
        assert one.getbbox() and two.getbbox() and one != two
        print("PASS: Photos, focus handoff, minimize/restore and workspace-local Explorer")


def dock(source, work):
    """Measure real launch, hover, grouped windows, direct reorder, dock
    overrides and a ZP9 reboot on a private copy of Alice's installed disk."""
    from PIL import ImageChops
    work.mkdir(parents=True)
    disk = work / "desktop.img"
    shutil.copyfile(source, disk)
    with desktop(disk, work, snapshot=False) as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.5)
            shot = vm.shot()
            shot.save(work / (name + ".png"))
            return shot

        def button(mask):
            vm.hmp(f"mouse_button {mask}")
            time.sleep(.08)
            vm.hmp("mouse_button 0")

        vm.move(40, 40)
        base = capture("rest")
        cells = dock_cells(base)
        (tx, y), (x, _), (mx, _), *_ = cells
        box = (tx-64, y-78, cells[-1][0]+42, y+28)
        vm.move(x, y-84)
        hover = list(dock_hover_frames(vm, box, 14, .025))
        for i, frame in enumerate(hover):
            frame.save(work / f"magnify-{i:02}.png")
        # Compare only the neighbor, away from the mouse and tooltip.
        area = (20, 45, 93, 94)
        assert len({im.crop(area).tobytes() for im in hover}) >= 3
        button(1)
        single = capture("one-window")
        button(4)
        group = capture("two-windows")
        button(2)
        capture("window-actions")
        cycled = capture("cycle", "ret")
        assert single.crop(box) != group.crop(box)
        assert ImageChops.difference(group, cycled).crop((86, 54, 910, 230)).getbbox()
        # Close all from the keyboard menu: Activate, New, two members,
        # minimize, close, close all. The original Terminal regains focus.
        vm.keys("f6", "right", "spc", *(["down"]*6), "ret")
        vm.move(40, 40)
        closed = capture("closed")
        # Only the shell is running again. Compare opaque icon and indicator
        # pixels separately from the adaptive, interpolated glass backdrop.
        for cx, _ in cells:
            tile_box = (cx-12,y-13,cx+12,y+11)
            assert closed.crop(tile_box) == base.crop(tile_box)
        assert closed.getpixel((tx,y+20)) == base.getpixel((tx,y+20))
        assert max(closed.getpixel((x,y+20))) < 100
        vm.move(x, y)
        vm.hmp("mouse_button 1")
        vm.hmp(f"mouse_move {tx-x-10} 0")
        capture("dragging")
        vm.hmp("mouse_button 0")
        vm.move(40, 40)
        reordered = capture("reordered")
        def tile(im, x):
            return im.crop((x-14, y-14, x+14, y+12))
        assert tile(reordered, tx) == tile(base, x)
        assert tile(reordered, x) == tile(base, tx)
        capture("settings", "meta_l-spc", *"dock", "ret")
        capture("layout", "ret")
        capture("top", "ret")
        capture("left", "ret")
        capture("right", "ret")
        capture("rollback", "esc")
        vm.keys("ret", "pgdn")
        samples = []
        for finish in ("solid", "frosted", "liquid", "custom"):
            shot = capture(finish, "ret")
            samples.append(shot.crop(box).tobytes())
        assert len(set(samples)) == 4
        capture("motion", "pgdn")
        capture("behavior", "pgdn")
        capture("pins", "pgdn")
        capture("browser-pin", "down", "down", "right", "ret")
        applied = capture("applied", *["up"]*3, "ret")
        assert len(dock_cells(applied)) == 6
        vm.keys("meta_l-ret")
        vm.enter("logout")
        wait(vm.work, "Voryael Login", 2, timeout=30)
    image, _ = stopped_profile(disk, work, "dock")
    record = profile_file(image, "voryael.prefs")
    assert record[:3] == b"ZP\x09" and len(record) == 237, record
    assert record[196:205] == bytes([6,0,1,2,3,5,255,255,255]) and record[211] == 4, record
    with desktop(disk, work) as vm:
        vm.move(40, 40)
        reboot = capture("reboot")
        assert dock_cells(reboot) == dock_cells(applied)
        assert tile(reboot, dock_cells(reboot)[0][0]) == tile(base, x)
        vm.keys("f6", "spc", "down", "down", "ret")
        assert len(dock_cells(capture("unpinned"))) == 5
    print("PASS: animated neighbor, grouped Explorer, direct drag, live finishes, ZP9 and unpin")


def dock_policy(disk, work):
    """Run through the real preview deadline and compare the focused overlap
    and any-overlap policies with the same pair of windows."""
    with desktop(disk, work) as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.65)
            shot = vm.shot()
            shot.save(work / (name + ".png"))
            return shot

        vm.move(40,40)
        cells = dock_cells(capture("rest"))
        tx, y = cells[0]
        sx, _ = cells[3]
        def terminal_visible(frame):
            red,green,blue = frame.getpixel((tx,y-16))
            return blue > 180 and green > 135 and red > 95

        vm.launch("settings")
        # Settings → About → Copy system information posts a real notice.
        vm.click(197,385)
        before = capture("about")
        vm.click(402,280)
        badge = capture("notice")
        region = (sx+13,y-25,sx+25,y-12)
        assert before.crop(region) != badge.crop(region)
        vm.move(40,40)
        settings = capture("dock", "meta_l-spc", *"dock", "ret")
        top = capture("top", "ret", "ret")
        assert terminal_visible(settings) and not terminal_visible(top)
        time.sleep(62)
        assert terminal_visible(capture("timed-rollback"))
        vm.keys("ret", "pgdn", "pgdn", "pgdn", "ret", "ret", "left", "ret")
        assert terminal_visible(capture("smart"))
        assert not terminal_visible(capture("smart-covered", "ctrl-alt-left"))
        assert terminal_visible(capture("smart-behind", "meta_l-ret"))
        vm.keys("meta_l-spc", *"dock", "ret", "ret",
                "pgdn", "pgdn", "pgdn", "ret", "left", "ret")
        assert not terminal_visible(capture("any-covered", "meta_l-ret"))
        vm.move(tx,767)
        assert terminal_visible(capture("edge"))
        vm.move(40,40)
        assert not terminal_visible(capture("left-edge"))
        vm.keys("meta_l-spc", *"dock", "ret")
        assert terminal_visible(capture("restored", "ctrl-alt-down"))
        assert not terminal_visible(capture("fullscreen", "meta_l-f"))
        assert terminal_visible(capture("exit-fullscreen", "meta_l-f"))
        print("PASS: Settings badge, timeout rollback, intelligent vs overlap, edge and fullscreen")


def dock_cost(disk, work):
    """Compare settled and continuous dock motion in the same VM. Host
    thread CPU includes presentation; scene ticks exclude cursor-only work."""
    with desktop(disk, work) as vm:
        vm.move(40,40)
        time.sleep(.6)
        cells = dock_cells(vm.shot())
        vm.enter("tasks")
        cpu = CpuTime(vm)

        vm.move(*cells[0])
        time.sleep(.8)
        materials = []
        for finish in ("theme", "liquid"):
            if finish == "liquid":
                vm.keys("meta_l-spc", *"dock", "ret", "ret", "pgdn",
                        "ret", "ret", "ret", "left", "ret", "meta_l-ret")
                time.sleep(.9)
            sample = vm.shot()
            sample.save(work / (finish + ".png"))
            materials.append(sample.crop((430,697,550,703)).tobytes())
            for mode in ("settled","sweep"):
                begin, before = time.monotonic(), cpu()
                for i in range(240):
                    if mode == "sweep":
                        vm.hmp(f"mouse_move {9 if i%48<24 else -9} 0")
                    time.sleep(max(0,begin+(i+1)/60-time.monotonic()))
                print(f"{finish} {mode}: {cpu()-before:.2f} vCPU s / "
                      f"{time.monotonic()-begin:.2f} wall s")
            vm.enter("frames")
            vm.enter("tasks")
        print(serial(vm)[-1350:])
        assert serial(vm).count("scene ticks") == 2
        assert materials[0] != materials[1]


def dock_live(disk, work):
    """Distinguish a live Browser preview and foreground job from pinned
    placeholders. Exercise Launcher pin changes and motion overrides."""
    from test_servo_desktop import expect_page
    from PIL import ImageChops
    with desktop(disk, work, nic="user,model=e1000") as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.6)
            shot = vm.shot()
            shot.save(work / (name + ".png"))
            return shot

        vm.move(40,40)
        base = capture("rest")
        cells = dock_cells(base)
        vm.launch("code")
        modal = capture("code")
        running = dock_cells(modal)
        assert len(running) == 6
        # A modal client can wait indefinitely after one commit. No part of
        # Launchpad's outgoing session-button strip may be left behind.
        strip = (280,625,745,670)
        assert modal.crop(strip) == base.crop(strip)
        accent = dock_indicator(base, 0)
        assert dock_indicator(modal, -1) == accent
        assert dock_indicator(modal, 0) != accent
        restored = capture("after-code", "esc")
        assert dock_cells(restored) == cells and dock_indicator(restored, 0) == accent
        vm.launch("browser")
        expect_page(vm, (25,32,51))
        live = capture("browser")
        running = dock_cells(live)
        assert len(running) == 6
        x,y = running[-1]
        vm.move(x,y)
        hint = capture("thumbnail")
        preview = (x-88,y-128,x+88,y-58)
        assert ImageChops.difference(hint, live).crop(preview).getbbox()
        assert any(n > 500 and color == (25,32,51)
                   for n,color in hint.crop(preview).getcolors(65536))
        vm.move(40,40)
        vm.keys("meta_l", *"browser", "insert", "esc")
        vm.keys("f6", "left", "spc", "down", "down", "down", "ret")
        pinned = capture("pinned-after-close")
        assert dock_cells(pinned) == running
        unpinned = capture("unpinned", "meta_l", *"browser", "insert", "esc")
        assert dock_cells(unpinned) == cells
        # Set dock-only reduced motion, then apply from item seven.
        vm.keys("meta_l-spc", *"dock", "ret", "ret", "pgdn", "pgdn",
                "down", "down", "down", "right", "ret", "down", "down", "ret")
        still = capture("reduced-motion")
        x,y = cells[1]
        vm.move(x,y)
        hovered = capture("reduced-hover")
        assert still.crop((x-82,y-22,x-20,y+18)) == hovered.crop((x-82,y-22,x-20,y+18))
        print("PASS: foreground surface, live browser preview, Launchpad pin, close/unpin, reduced motion")


def drag_order(disk, work):
    """Apply a pointer-only reorder, then check dock and Pinned before reboot."""
    with desktop(disk, work) as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.5)
            frame = vm.shot()
            frame.save(work / (name + ".png"))
            return frame

        def swap(y):
            vm.move(430, y)
            vm.hmp("mouse_button 1")
            for _ in range(5):
                vm.hmp("mouse_move 56 0")
                time.sleep(.08)
            vm.hmp("mouse_button 0")
            time.sleep(.2)

        vm.move(12, 12)
        original = capture("original", "meta_l", "pgdn")
        vm.keys("esc", "meta_l-p")
        vm.click(202, 233)  # Window rules
        swap(365)
        capture("dragged")
        vm.click(720, 518)
        vm.move(12, 12)
        first, second, *_ = dock_cells(original)
        pitch = second[0] - first[0]
        vm.click(first[0] - pitch, first[1])
        changed = capture("pinned", "pgdn")
        x,y = first
        for box in [(x-14,y-14,x+14,y+14), (321, 359, 359, 397)]:
            assert original.crop(box) != changed.crop(box), box
        # The former second pin (Explorer) now has keyboard focus.
        opened = capture("opened", "ret")
        # Explorer's running underline occupies the first dock slot.
        line = (x-10,y+18,x+10,y+25)
        assert opened.crop(line) != changed.crop(line)
        vm.keys("meta_l-p", "pgup", "pgup", "pgup", "ret")
        before = capture("modules")
        swap(295)
        after = capture("swapped")
        # Heap moves out of slot 2. Compare the label, not a CPU value.
        box = (389, 15, 433, 38)
        assert before.crop(box) != after.crop(box)
        cancelled = capture("cancelled", "esc")
        assert changed.crop(box) == cancelled.crop(box)
        # Reopen the rules page, preview a swap back and discard it.
        vm.keys("meta_l-p")
        vm.click(202, 233)
        swap(365)
        vm.move(12, 12)
        reopened = capture("keyboard-pinned", "esc", "meta_l", "pgdn")
        icon = (321, 359, 359, 397)
        assert reopened.crop(icon) == changed.crop(icon)
        print("PASS: pointer pin swap, pointer and keyboard Launchpad order, status drag and cancellation")


def panel(disk, work):
    with desktop(disk, work) as vm:
        vm.keys("meta_l-pgdn")
        time.sleep(.8)
        crop = (952, 200, 1016, 480)
        bare = vm.shot().crop(crop)
        vm.keys("meta_l-p", "pgdn", "ret")
        vm.shot().save(work / "top.png")
        vm.keys("ret", "ret", "right", "down", "ret", "pgup", "left", "ret")
        time.sleep(.6)
        assert vm.shot().crop(crop) == bare
        vm.move(1023, 340)
        time.sleep(.55)
        shown = vm.shot()
        shown.save(work / "revealed.png")
        assert shown.crop(crop) != bare
        vm.move(600, 300)
        time.sleep(.4)
        assert vm.shot().crop(crop) == bare
        vm.keys("meta_l-p", "pgdn", "up", "up", "right", "ret", "ret",
                "ret", "down", "ret")
        time.sleep(.6)
        before = vm.shot()
        before.save(work / "storage.png")
        vm.move(90, 112)
        vm.hmp("mouse_button 1")
        for _ in range(5):
            vm.hmp("mouse_move 70 40")
            time.sleep(.1)
        vm.hmp("mouse_button 0")
        after = vm.shot()
        after.save(work / "moved.png")
        # Compare the accent glyph mask. On the enrolled Dunes background
        # luminance changes through the glass as the card crosses the sky.
        def title(image, x, y):
            return {(u, v) for u in range(140) for v in range(24)
                    for red, green, _ in [image.getpixel((x + u, y + v))]
                    if green - red > 50}

        original = title(before, 40, 80)
        assert len(original) > 80 and original == title(after, 390, 280)
        assert not title(after, 40, 80)
        assert "[scene] local layout:" not in serial(vm)
        print("PASS: right panel reveal/hide, storage card drag")


def outputs(disk, work):
    with desktop(disk, work, ["-device", "virtio-gpu-pci,id=gpu,xres=1280,yres=960"]) as vm:
        vm.enter("gpu extend")
        vm.enter("gpu 2x")
        vm.enter("gpu blit")
        assert "enable a VirGL display first" in serial(vm)
        assert "VirtIO desktop 1664x480" in serial(vm)
        def check_dock(primary, scaled, edge):
            # At 2x the last 72 logical pixels of the tray used to spill
            # onto the other head. Count the exact opaque clock and date
            # colors: bright ridges in Dunes also pass a luminance test.
            def ink(frame, box):
                colors = {(246, 244, 255), (193, 189, 212)}
                return sum(n for n, rgb in frame.crop(box).getcolors(1 << 16) if rgb in colors)
            assert ink(primary, (666, 416, 748, 466)) > 80
            assert ink(scaled, (edge, 820, edge + 144, 936)) == 0
            assert "[scene] CPL3 layout" in serial(vm) and "[scene] local layout:" not in serial(vm)

        vm.enter("gpu left")
        time.sleep(.6)
        left, right = head(vm), vm.shot()
        left.save(work / "scaled-left.png")
        right.save(work / "firmware-right.png")
        check_dock(right, left, 1136)
        vm.enter("gpu right")
        # Select the smaller, 2x logical head in Dock → Layout. Compare
        # opaque Terminal tile pixels on the two physical scanouts; the
        # wallpaper and the active indicator need not be the same.
        from PIL import Image
        tile = (346,422,374,450)
        emblem = right.crop(tile)
        vm.keys("meta_l-spc", *"dock", "ret", "ret", *["down"]*4, "right", "ret", "ret")
        time.sleep(.65)
        selected = head(vm)
        selected.save(work / "dock-on-scaled.png")
        scaled_tile = selected.crop((308,844,364,900))
        assert scaled_tile == emblem.resize((56,56), Image.Resampling.NEAREST)
        assert vm.shot().crop(tile) != emblem
        vm.keys("esc", "meta_l-ret")
        time.sleep(.6)
        assert vm.shot().crop(tile) == emblem
        assert head(vm).crop((308,844,364,900)) != scaled_tile
        print("PASS: explicit dock output override, 2x tile and rollback")
        vm.launch("settings")
        vm.keys("ctrl-alt-t")
        time.sleep(.8)
        first, second = vm.shot(), head(vm)
        first.save(work / "primary.png")
        second.save(work / "extended.png")
        assert second.size == (1280,960)
        assert len(second.getcolors(1<<24)) > 100
        check_dock(first, second, 0)
        print("PASS: dock clock contained on the larger head in both output orders")
        vm.keys("meta_l-l")
        wait(work,"Session locked")
        time.sleep(.4)
        vm.shot().save(work / "locked.png")
        try:
            revoked = head(vm)
        except RuntimeError as err:
            assert "no surface" in str(err), err
        else:
            revoked.save(work / "revoked.png")
            assert revoked != second and len(revoked.getcolors(1<<24)) < 100
        vm.enter("alice")
        vm.enter(test_installer.FIRST_PASSWORD)
        wait(work, "[lock] desktop restored", timeout=15)
        vm.keys("meta_l-ret")
        vm.enter("gpu status")
        # A confirmed reset restores the original owner's displays. The
        # firmware-only path is reserved for failures and explicit gpu off.
        wait(work, "GPU head 0 1280x960 at 2x, EDID true", timeout=10)
        restored = head(vm)
        restored.save(work / "restored.png")
        assert restored.size == second.size and len(restored.getcolors(1 << 24)) > 100
        check_dock(vm.shot(), restored, 0)
        assert serial(vm).count("[scene] CPL3 layout") == 2
        assert serial(vm).count("[scene] retired pid=") == 1
        assert "[scene] local layout:" not in serial(vm)
        print("PASS: 2D mixed-scale output, lock revocation and owner recovery")

    # Start with a floating Terminal and the second head to the right.
    # A pointer release at the seam should snap on that head, not span it.
    with desktop(disk, work / "seam", ["-device", "virtio-gpu-pci,id=gpu,xres=1280,yres=960"]) as vm:
        vm.enter("gpu extend")
        vm.enter("gpu 2x")
        time.sleep(.8)
        blank = head(vm)
        vm.move(240, 34)
        vm.hmp("mouse_button 1")
        for _ in range(14):
            vm.hmp("mouse_move 56 10")
            time.sleep(.1)
        vm.hmp("mouse_button 0")
        time.sleep(.8)
        snapped = head(vm)
        snapped.save(work / "seam/snap.png")
        left, right = (32, 60, 568, 696), (710, 60, 1244, 696)
        assert snapped.crop(left) != blank.crop(left)
        assert snapped.crop(right) == blank.crop(right)
        vm.keys("meta_l-f")
        time.sleep(.8)
        full = head(vm)
        full.save(work / "seam/fullscreen.png")
        assert full.crop(right) != blank.crop(right)
        vm.keys("meta_l-f")
        time.sleep(.8)
        assert head(vm).crop(right) == blank.crop(right)
        assert "[scene] CPL3 layout" in serial(vm) and "[scene] local layout:" not in serial(vm)
        print("PASS: cross-seam pointer snap, secondary fullscreen and restore")


def stopped_profile(disk, work, stage):
    """Extract Alice's private volume after a clean logout and QEMU exit."""
    image = work / (stage + ".ext4")
    with disk.open("rb") as f:
        f.seek(2048 * 512)
        account = system_update.read_root(f, f.read(512), work / (stage + "-root.ext4"))
        start, size = system_update.bound_ranges(disk.stat().st_size, account)[0]
        system_update.copy_profile(f, start, size, image)
    subprocess.run(["e2fsck", "-fn", image], check=True)
    return image, start


def profile_file(image, name):
    return subprocess.check_output(["debugfs", "-R", f"cat /profile/{name}", image])


def personalize(source, work):
    work.mkdir(parents=True, exist_ok=True)
    disk = work / "desktop-test.img"
    with source.open("rb") as src, disk.open("xb") as dst:
        shutil.copyfileobj(src, dst)
    with desktop(disk, work, snapshot=False) as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.65)
            shot = vm.shot()
            shot.save(work / (name + ".png"))
            return shot

        vm.enter("tile name studio")
        capture("named", "meta_l-tab")
        capture("panel", "esc", "meta_l-p", "pgdn", "ret", "ret")
        capture("rules", "pgdn", "down", "ret", "ret", "ret")
        capture("bindings", "pgdn", "ret", "a", "right", "ret", "a")
        capture("themes", "pgdn", "right", "ret", "ctrl-e")
        # Change the edge, then import the previously saved theme.
        vm.keys("pgup", "pgup", "pgup", "ret", "pgdn", "pgdn", "pgdn", "ret")
        before = capture("left", "left", "ret")
        capture("history", "meta_l-t", "meta_l-a", "ctrl-h", *"appearance", "ret", "ctrl-f", "pgup")
        capture("keys", "esc", "f3", "tab", "right")
        vm.keys("esc", "meta_l-ret")
        vm.enter("logout")
        wait(vm.work, "Voryael Login", 2, timeout=30)
    image, start = stopped_profile(disk, work, "style")
    pack = profile_file(image, "share.vicons")
    assert len(pack)==28676 and pack[:4]==b"VI\x01\x07"
    (work / "share.vicons").write_bytes(pack)
    record = profile_file(image, "voryael.prefs")
    assert len(record) == 74 and record[:3] == b"ZP\x07", record
    assert record[32] == 2 and record[53] == 3 and record[58:60] == b"a\0", record
    theme = profile_file(image, "one.vtheme")
    assert len(theme)==79 and theme[:3]==b"VT\x02"
    # Create a genuine VT1 fixture in slot two on the private copy.
    legacy = work / "legacy.vtheme"
    legacy.write_bytes(b"VT\x01" + theme[3:39])
    subprocess.run(["debugfs", "-w", "-R", "write legacy.vtheme /profile/two.vtheme",
                    image.name], cwd=work, check=True)
    for field in ("uid 1000", "gid 1000", "mode 0100600"):
        subprocess.run(["debugfs","-w","-R","set_inode_field /profile/two.vtheme "+field,
                        image],check=True)
    assert profile_file(image, "two.vtheme")==legacy.read_bytes()
    with disk.open("r+b") as f, image.open("rb") as src:
        f.seek(start)
        shutil.copyfileobj(src, f)
    with desktop(disk, work) as vm:
        time.sleep(.8)
        edge = (8, 175, 72, 507)
        assert before.crop(edge) == vm.shot().crop(edge)
        vm.keys("meta_l-p", "pgdn", "ret", "pgdn", "pgdn", "pgdn", "down", "ret")
        time.sleep(.6)
        preview = vm.shot()
        preview.save(work / "legacy.png")
        assert preview.crop(edge)==before.crop(edge)
        vm.keys("esc")
        vm.keys("meta_l-p", "pgdn", "ret", "pgdn", "pgdn", "esc")
        time.sleep(.6)
        assert before.crop(edge) == vm.shot().crop(edge)
        vm.keys("meta_l-t", "meta_l-a", *"appearance", "ret")
        time.sleep(.7)
        vm.shot().save(work / "shortcut.png")
        print("PASS: VT1/VT2, VI1, rules, shortcut conflict, ZP7 persistence and rollback")


def advanced(source, work):
    """Exercise ZP8 + VT2 across a real cold restart on a private ext4 copy."""
    work.mkdir(parents=True)
    disk = work / "desktop.img"
    shutil.copyfile(source, disk)

    def profile(stage):
        image, _ = stopped_profile(disk,work,stage)
        return profile_file(image,"voryael.prefs"),profile_file(image,"one.vtheme")

    def capture(vm, name):
        time.sleep(.6)
        frame = vm.shot()
        frame.save(work / (name + ".png"))
        assert "KERNEL PANIC" not in serial(vm)
        return frame

    with desktop(disk, work/"apply", snapshot=False) as vm:
        original = capture(vm, "original")
        vm.keys("meta_l-p", "pgup", "ret", *"98efff", "ret")
        capture(vm, "custom")
        vm.keys("pgup", "down", "ret", "down", "ret", "ret",
                "pgup", "ret", "down", "down", "ret", "down", "down", "ret")
        capture(vm, "panels")
        # Liquid finish, bold UI and a new theme file. Save and apply are distinct.
        vm.keys("pgup", "down", "down", "ret", "up", "right", "ret", "ret",
                "pgup", "right", "ret", "up", "ret")
        saved = capture(vm, "applied")
        box = (16, 8, 1024, 45)
        assert original.crop(box) != saved.crop(box)
        vm.keys("f10")
        silent = capture(vm, "dnd")
        assert silent.crop((645, 65, 1010, 130)) == saved.crop((645, 65, 1010, 130))
        vm.keys("meta_l-pgdn")
        capture(vm, "widgets")
        vm.keys("meta_l-ret")
        vm.enter("logout")
        wait(vm.work, "Voryael Login", 2, timeout=30)
    record, theme = profile("saved")
    assert len(record) == 196 and record[:3] == b"ZP\x08", record
    assert record[74+3] == 2 and record[74+8] == 2
    assert record[114] == 1 and record[117] == 2 and record[121:125] == bytes([1,0,2,3])
    assert record[25] == 1 and record[128] == 2
    assert theme[:3] == b"VT\x02" and len(theme) == 79
    assert int.from_bytes(record[86:90], "little") == 0x98efff + 1
    assert theme[39:] == record[74:114]
    with desktop(disk, work/"reload", snapshot=False) as vm:
        booted = capture(vm, "restored")
        # Compare static panel edges, excluding live counters and the clock.
        edge = (236, 6, 264, 45)
        assert saved.crop(edge) == booted.crop(edge) != original.crop(edge)
        vm.keys("meta_l-p", *["pgdn"]*5, "ret", "pgup", "ret")
        capture(vm, "import")
        vm.keys("esc")
        cancelled = capture(vm, "cancel")
        assert cancelled.crop(edge) == booted.crop(edge)
        vm.enter("logout")
        wait(vm.work, "Voryael Login", 2, timeout=30)
    assert profile("cancelled") == (record, theme)
    print("PASS: ZP8, VT2, two panels, module swap, DND, widgets and cold restart")


def finishes(disk, work):
    """Compare rendered dock pixels, outside the editor and live clock."""
    with desktop(disk, work) as vm:
        vm.move(12, 12)
        vm.keys("meta_l-p", *["pgup"] * 4, "down", "down")
        samples = []
        for name in ("frosted", "liquid", "custom", "solid", "frosted-again"):
            if samples:
                vm.keys("ret")
            time.sleep(.65)
            frame = vm.shot()
            frame.save(work / (name + ".png"))
            samples.append(frame.crop((279, 704, 612, 744)).tobytes())
        assert samples[0] == samples[-1] and len(set(samples)) == 4
        print("PASS: four distinct dock finishes and return to frosted")


def alerts(disk, work):
    """Mute only Screenshot and compare its banner, history and reset state."""
    with desktop(disk, work) as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.65)
            frame = vm.shot()
            frame.save(work / (name + ".png"))
            return frame

        box = (647, 20, 951, 76)
        vm.move(12, 12)
        clean = capture("clean", "meta_l-pgdn")
        shown = capture("shown", "f10")
        assert shown.crop(box) != clean.crop(box)
        vm.click(994, 34)
        vm.move(12, 12)
        hidden = capture("hidden")
        assert hidden.crop(box) == clean.crop(box)

        vm.keys("meta_l-p", *["pgup"] * 3, *["down"] * 5, *["ret"] * 3)
        capture("muted", "right", "ret")
        vm.keys("down", "down", "ret")
        silent = capture("silent", "f10")
        assert silent.crop(box) == clean.crop(box)
        history = capture("history", "f3")
        # Both posted files are in the group, with the newest first.
        first = history.crop((339, 560, 510, 578)).convert("L")
        second = history.crop((339, 606, 510, 624)).convert("L")
        assert min(sum(row.histogram()[155:]) for row in (first, second)) > 120
        vm.keys("esc", "meta_l-p", *["pgup"] * 3, "right", "up", "up", "ret",
                "down", "ret")
        reset = capture("reset", "f10")
        assert reset.crop(box) != clean.crop(box)
        print("PASS: banner close, Screenshot mute, retained group and alert reset")


def exchange(source, work):
    """Round-trip a theme through the UI and compare the actual profile files."""
    work.mkdir(parents=True)
    disk = work / "desktop.img"
    shutil.copyfile(source, disk)
    with desktop(disk, work, snapshot=False) as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.5)
            frame = vm.shot()
            frame.save(work / (name + ".png"))
            return frame

        # Midnight, followed by a near-black accent that must be refused.
        vm.keys("meta_l-p", *["pgup"] * 4, "ret", *["pgdn"] * 3)
        capture("refused", "ret", *"000000", "ret")
        capture("custom", "ret", *"98efff", "ret")
        vm.keys(*["pgup"] * 4, "right", "ret")  # Save slot one.
        capture("exported", *["down"] * 4, "ret")
        vm.keys("pgdn", "ret")  # Switching bases discards the accent.
        capture("imported", "pgup", *["down"] * 4, "ret")
        capture("duplicated", *["up"] * 3, "right", "ret")
        vm.keys("up", "up", "ret")  # Apply the imported preview.
        vm.enter("logout")
        wait(work, "Voryael Login", 2, timeout=30)
    image, _ = stopped_profile(disk, work, "exchange")
    saved, shared, duplicate = (profile_file(image, f"{name}.vtheme")
                                for name in ("one", "share", "two"))
    assert saved == shared == duplicate and len(shared) == 79
    assert shared[:3] == b"VT\x02" and shared[39] == 1
    assert int.from_bytes(shared[51:55], "little") == 0x98efff + 1
    assert profile_file(image, "voryael.prefs")[74:114] == shared[39:]
    print("PASS: VT2 export, change base, import, duplicate and apply")


def interactions(source, work):
    """Verify pointer placement, file selection and interrupted transfers."""
    work.mkdir(parents=True)
    disk = work / "desktop.img"
    shutil.copyfile(source, disk)
    with desktop(disk, work, snapshot=False) as vm:
        def capture(name, *keys):
            vm.keys(*keys)
            time.sleep(.45)
            frame = vm.shot()
            frame.save(work / (name + ".png"))
            return frame

        def drag(x, y, dx, dy, steps):
            vm.move(x, y)
            vm.hmp("mouse_button 1")
            for _ in range(steps):
                vm.hmp(f"mouse_move {dx} {dy}")
                time.sleep(.09)
            vm.hmp("mouse_button 0")

        vm.keys("meta_l-p", "pgup", "pgup", "right", "ret", "up", "ret")
        drag(245, 76, 25, 16, 3)
        moved = capture("moved")
        drag(320, 124, -70, -34, 5)
        quarter = capture("quarter")
        # Compare the title and glyph, excluding the moving cursor at x=320.
        title = (183, 112, 304, 139)
        assert moved.crop(title) != quarter.crop(title)
        restored = capture("restore", "ctrl-alt-down")
        assert restored.crop(title) == moved.crop(title)
        # The fixture has a known non-first file. Search before opening Explorer.
        capture("preview","meta_l-spc",*"untitled")
        capture("reveal","ret")
        capture("properties","p")
        vm.keys("esc","d",*"batch","ret")
        for i in range(8):
            vm.keys("n","a",str(i),"ret")
        vm.keys("ctrl-a","ctrl-c","ctrl-l",*"batch","ret")
        vm.keys("ctrl-v")
        vm.cmd("screendump", filename=str(work/"progress.ppm"))
        capture("cancel","esc")
        vm.keys("meta_l-ret")
        vm.enter("ls batch")
        wait(work, "a0", timeout=10)
        listing = serial(vm).split("ls batch")[-1]
        assert "a0" in listing and "a7" not in listing, listing
        vm.launch("explorer")
        # A transfer is incremental. Comparing the window while the job is
        # still active races the last directory refresh on slower guests.
        vm.keys("ctrl-v")
        deadline = time.monotonic() + 10
        while True:
            resumed = vm.shot()
            last_name = resumed.crop((330, 549, 455, 570)).convert("L")
            if sum(last_name.histogram()[155:]) > 50:
                break
            if time.monotonic() > deadline:
                resumed.save(work / "incomplete.png")
                raise AssertionError("Explorer did not refresh the 11-entry batch")
        resumed.save(work / "resume.png")
        capture("grouped","f3")
        capture("dismissed","tab","left","delete")
        # Reopen the remaining Explorer notice and check the same file list
        # is in front, rather than relying on a changed Control Center image.
        opened = capture("action","tab","left","ret")
        listing_box = (368, 343, 692, 530)
        assert opened.crop(listing_box) == resumed.crop(listing_box)
        vm.keys("meta_l-ret")
        vm.enter("logout")
        wait(vm.work, "Voryael Login", 2, timeout=30)
    profile, _ = stopped_profile(disk,work,"result")
    record = profile_file(profile,"voryael.prefs")
    # Rectangles follow window rule order: Files, Browser, Terminal, ...
    expected_bounds = (171, 106, 760, 500)
    assert record[127] == 1 and tuple(int.from_bytes(record[i:i+2], "little")
                                      for i in range(156, 164, 2)) == expected_bounds, record
    for i in range(8):
        stat = subprocess.check_output(["debugfs","-R",f"stat /profile/batch/a{i}",profile])
        assert b"Type: regular" in stat
    with desktop(disk,work/"reboot") as vm:
        # The opening animation starts eight pixels below the saved bounds.
        # Require the exact final title and focus pixels, including under TCG.
        until = time.monotonic() + 5
        while True:
            rebooted = vm.shot()
            if rebooted.crop(title) == moved.crop(title):
                break
            if time.monotonic() >= until:
                rebooted.save(work/"reboot-failure.png")
                raise AssertionError("Terminal did not settle at its saved position")
        rebooted.save(work/"reboot.png")
        vm.keys(*"echo","spc",*"first","ctrl-shift-t")
        vm.enter("echo second")
        wait(vm.work,"\nsecond\n",timeout=8)
        vm.shot().save(work/"tabs.png")
        vm.keys("ctrl-tab","ret")
        wait(vm.work,"\nfirst\n",timeout=8)
        vm.keys("ctrl-tab","up","ret")
        wait(vm.work,"\nsecond\n",2,timeout=8)
        vm.keys("ctrl-shift-w","up","ret")
        wait(vm.work,"\nfirst\n",2,timeout=8)
        print("PASS: terminal tab drafts, histories, switch and close")
    print("PASS: corner drag, restore, geometry on restart, partial batch and retry")


def virgl(disk, work, node):
    with desktop(disk, work, ["-device", "virtio-gpu-gl-pci,id=gpu,xres=1600,yres=1200",
                              "-display", f"egl-headless,rendernode={node}"]) as vm:
        vm.enter("gpu on")
        vm.enter("gpu 2x")
        vm.enter("gpu blit")
        vm.enter("gpu status")
        assert "blit true" in serial(vm), serial(vm)[-800:]
        tid = vm.cmd("query-cpus-fast")[0]["thread-id"]
        pid = re.search(r"^Tgid:\s+(\d+)", Path(f"/proc/{tid}/status").read_text(), re.M)[1]
        fds = [p for p in Path(f"/proc/{pid}/fd").iterdir() if p.resolve() == node.resolve()]

        def counters():
            return {p.name: int(m[1]) for p in fds if (m := re.search(
                r"drm-engine-(?:render|gfx|graphics|3D):\s+(\d+) ns",
                Path(f"/proc/{pid}/fdinfo/{p.name}").read_text(), re.I))}

        start = counters()
        vm.keys("meta_l-p")
        time.sleep(1)
        vm.keys("esc", "meta_l-tab")
        time.sleep(.8)
        end = counters()
        print("render engine ns before/after", start, end)
        assert any(end.get(fd, 0) > ns for fd, ns in start.items())
        vm.keys("esc")
        vm.enter("gpu verify")
        assert "5120 scaled pixels verified" in serial(vm), serial(vm)[-800:]
        vm.enter("gpu status")
        print(serial(vm)[-1200:])
        assert int(re.findall(r"blit true \((\d+)\)", serial(vm))[-1]) > 2
        vm.enter("gpu 2d")
        vm.enter("gpu status")
        assert "blit false" in serial(vm)
        vm.enter("gpu off")
        wait(work, "CPU firmware output")
        print("PASS: VirGL texture scaling, overview, 2D and firmware fallback")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("disk", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--rendernode", type=Path)
    parser.add_argument("--personalize", action="store_true")
    parser.add_argument("--advanced", action="store_true")
    parser.add_argument("--finishes", action="store_true")
    parser.add_argument("--alerts", action="store_true")
    parser.add_argument("--exchange", action="store_true")
    parser.add_argument("--interactions", action="store_true")
    parser.add_argument("--performance", action="store_true")
    parser.add_argument("--latency", action="store_true")
    parser.add_argument("--outputs", action="store_true")
    parser.add_argument("--modes", action="store_true")
    parser.add_argument("--panel", action="store_true")
    parser.add_argument("--drag-order", action="store_true")
    parser.add_argument("--dock", action="store_true")
    parser.add_argument("--dock-live", action="store_true")
    parser.add_argument("--dock-sessions", action="store_true")
    parser.add_argument("--dock-profiles", action="store_true")
    parser.add_argument("--dock-cost", action="store_true")
    parser.add_argument("--dock-policy", action="store_true")
    parser.add_argument("--browser", action="store_true")
    parser.add_argument("--startup", action="store_true", help="first argument is a Live ISO")
    parser.add_argument("--wallpapers", action="store_true", help="first argument is a Live ISO")
    parser.add_argument("--install", choices=["bios","uefi"], help="first argument is an installer ISO")
    capacity = parser.add_mutually_exclusive_group()
    capacity.add_argument("--disk-mib", type=int, default=SIZE >> 20, help="blank installer target in MiB")
    capacity.add_argument("--disk-bytes", type=int, help="exact sector-aligned size, e.g. 50000000000 for 50 GB")
    args = parser.parse_args()
    if args.install:
        size = args.disk_bytes if args.disk_bytes is not None else args.disk_mib << 20
        if not SIZE <= size <= MAX_SIZE or size % 512:
            parser.error(f"target must be {SIZE >> 20}–{MAX_SIZE >> 20} MiB and sector-aligned")
        install(args.disk.resolve(), args.work.resolve(), args.install == "uefi", size)
    elif args.startup:
        startup(args.disk.resolve(), args.work.resolve())
    elif args.wallpapers:
        wallpapers(args.disk.resolve(), args.work.resolve())
    elif args.rendernode:
        virgl(args.disk.resolve(), args.work.resolve(), args.rendernode)
    elif args.browser:
        browser(args.disk.resolve(),args.work.resolve())
    elif args.dock:
        dock(args.disk.resolve(), args.work.resolve())
    elif args.dock_live:
        dock_live(args.disk.resolve(), args.work.resolve())
    elif args.dock_sessions:
        dock_sessions(args.disk.resolve(), args.work.resolve())
    elif args.dock_profiles:
        dock_profiles(args.disk.resolve(), args.work.resolve())
    elif args.dock_cost:
        dock_cost(args.disk.resolve(), args.work.resolve())
    elif args.dock_policy:
        dock_policy(args.disk.resolve(), args.work.resolve())
    elif args.drag_order:
        drag_order(args.disk.resolve(), args.work.resolve())
    elif args.panel:
        panel(args.disk.resolve(), args.work.resolve())
    elif args.modes:
        modes(args.disk.resolve(), args.work.resolve())
    elif args.outputs:
        outputs(args.disk.resolve(),args.work.resolve())
    elif args.latency:
        latency(args.disk.resolve(), args.work.resolve())
    elif args.performance:
        performance(args.disk.resolve(),args.work.resolve())
    elif args.finishes:
        finishes(args.disk.resolve(), args.work.resolve())
    elif args.alerts:
        alerts(args.disk.resolve(), args.work.resolve())
    elif args.exchange:
        exchange(args.disk.resolve(), args.work.resolve())
    elif args.advanced:
        advanced(args.disk.resolve(),args.work.resolve())
    elif args.interactions:
        interactions(args.disk.resolve(),args.work.resolve())
    elif args.personalize:
        personalize(args.disk.resolve(),args.work.resolve())
    else:
        contacts(args.disk.resolve(), args.work.resolve())
