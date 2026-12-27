"""Capture the installed shell on a snapshot of test_installer's disposable fixture."""
import argparse
from pathlib import Path
import tempfile
import time

from test_desktop_polish import boot
from test_installer import FIRST_PASSWORD, wait
from test_servo_desktop import expect_page


def exercise(disk, output, mode=None):
    output.mkdir(parents=True, exist_ok=True)
    args = ["-m", "1024", "-cpu", "max", "-snapshot", "-drive",
            f"file={disk},id=dest,format=raw,if=none", "-device",
            "ide-hd,drive=dest,bus=ide.0,unit=0,serial=target01"]
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        with boot(None, work, None, args, boot_media=["-boot", "c"], prompt=b"Voryael Login") as vm:
            def capture(name, *keys):
                vm.keys(*keys)
                time.sleep(.48)
                im = vm.shot()
                im.save(output / (name + ".png"))
                assert b"KERNEL PANIC" not in (work / "serial").read_bytes()
                print(name, im.size, flush=True)
                return im

            capture("login")
            vm.enter("alice")
            vm.enter(FIRST_PASSWORD)
            wait(work, "voryael> ")
            if mode:
                vm.keys("meta_l-ret")
                vm.enter("display " + mode)
                wait(work, "[display] applied " + mode, timeout=15)
            capture("desktop")
            capture("launchpad", "meta_l")
            capture("pinned", "pgdn")
            capture("notification", "esc", "f10")
            capture("history", "f3")
            capture("calendar", "c")
            capture("next-month", "right")
            vm.keys("esc")
            capture("compact", "tab", "right", "ret")
            vm.keys("tab", "right", "ret", "esc")
            vm.launch("disks")
            capture("disks")
            vm.keys("ret")
            capture("theme", "meta_l-p", *["pgup"] * 4)
            for name in ["midnight", "obsidian", "aurora", "monochrome", "light"]:
                capture(name, "ret")
            capture("panel", "pgdn", "ret")
            capture("widgets-page", "pgdn")
            capture("custom", "pgdn")
            capture("contrast", "pgup", "pgup", "pgup", "down", "ret")
            vm.keys("esc")
            vm.launch("settings")
            floating = capture("settings")
            capture("settings-search", "ctrl-f", *"wallpaper")
            capture("appearance", "ret")
            vm.launch("explorer")
            capture("explorer")
            vm.launch("monitor")
            time.sleep(2.2)
            capture("monitor")
            vm.launch("browser")
            # A fixed delay can capture a white web surface under TCG load.
            expect_page(vm, (25, 32, 51))
            capture("browser")
            vm.launch("settings")
            tiled = capture("tiling", "ctrl-alt-t")
            assert floating.crop((0, 0, 240, 450)) != tiled.crop((0, 0, 240, 450))
            capture("stack", "meta_l-shift-down")
            capture("hybrid", "meta_l-shift-up", "meta_l-v")
            capture("fullscreen", "meta_l-f")
            capture("workspace", "meta_l-f", "meta_l-shift-pgdn")
            capture("overview", "meta_l-tab")
            capture("control", "esc", "f3")
            capture("search", "meta_l-spc", "4", "2", "minus", "5")
            capture("editor", "esc", "meta_l-p")
            capture("performance", *["ret"] * 5)
            # Restore the original preview, then enable and apply a system widget.
            capture("widgets", "esc", "meta_l-p", *["tab"] * 7, "ret", "ret",
                    *["down"] * 4, "ret", "meta_l-pgdn")
            vm.keys("meta_l-ret")
            vm.enter("frames")
            print((work / "serial").read_text()[-500:])
            vm.keys("meta_l-l")
            wait(work, "Session locked")
            locked = capture("locked")
            vm.keys("esc", "alt-tab", "f1", "f3", "meta_l-tab", "meta_l-ret")
            # The live minute can roll over during the chord sequence.
            box = (locked.width//2-185, locked.height//2-78,
                   locked.width//2+185, locked.height//2+148)
            assert vm.shot().crop(box) == locked.crop(box)
            assert (work / "serial").read_text().split("Session locked")[-1].find("Password") == -1
            print("PASS: lock retained the original prompt")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("disk", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--mode", choices=["800x600", "1024x768", "1280x720", "1920x1080"])
    args = parser.parse_args()
    exercise(args.disk.resolve(), args.output, args.mode)
