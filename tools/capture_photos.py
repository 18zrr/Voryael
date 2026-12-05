"""Capture PNG screenshots of the running ZenithOS desktop.

Each scene boots a fresh disposable VM, drives it over QMP and reads the
guest framebuffer with QEMU's screendump. Output goes to the requested
directory; nothing in the project tree is modified.
"""
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_desktop_polish import boot  # noqa: E402

# The initial terminal is clamped to the right edge after the mode change;
# its minimize button sits here at 1280x800.
MINIMIZE = (1159, 78)


def save(desktop, out, name):
    time.sleep(0.4)
    ppm = desktop.work / f"{name}.ppm"
    desktop.cmd("screendump", filename=str(ppm))
    with Image.open(ppm) as image:
        image.convert("RGB").save(out / f"{name}.png", optimize=True)
    print("wrote", out / f"{name}.png")


def scene(name, action):
    def run(desktop, out):
        desktop.enter("display 1280x800")
        action(desktop)
        save(desktop, out, name)
    run.__name__ = name
    return run


def clean(desktop):
    desktop.click(*MINIMIZE)
    desktop.move(640, 420)


def right_click(desktop, x, y):
    desktop.move(x, y)
    for down in (True, False):
        desktop.cmd("input-send-event", events=[
            {"type": "btn", "data": {"down": down, "button": "right"}}])
        time.sleep(0.12)


SCENES = [
    scene("zenithos-01-desktop", clean),
    scene("zenithos-02-terminal", lambda d: (
        d.enter("sysinfo"), d.enter("version"), time.sleep(0.6))),
    scene("zenithos-03-start-menu", lambda d: (
        clean(d), d.keys("shift-f1"), d.move(640, 400))),
    scene("zenithos-04-start-search", lambda d: (
        clean(d), d.keys("shift-f1"), d.keys("m", "o", "n"))),
    scene("zenithos-05-settings", lambda d: (
        d.launch("settings"), time.sleep(0.4), d.click(420, 232))),
    scene("zenithos-06-control-center", lambda d: (
        clean(d), d.click(840, 760), d.move(1000, 620))),
    scene("zenithos-07-monitor", lambda d: (
        clean(d), d.launch("monitor"), time.sleep(2.6), d.move(640, 420))),
    scene("zenithos-08-explorer", lambda d: (
        clean(d), d.launch("explorer"), time.sleep(0.6))),
    scene("zenithos-09-about", lambda d: (
        clean(d), d.launch("about"), time.sleep(0.4))),
    scene("zenithos-10-context-menu", lambda d: (
        clean(d), right_click(d, 300, 300))),
]


def main():
    if len(sys.argv) < 3:
        raise SystemExit("usage: capture_photos.py <iso> <output-dir> [scene ...]")
    iso = Path(sys.argv[1]).resolve()
    out = Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    wanted = set(sys.argv[3:])
    scenes = [s for s in SCENES if not wanted or s.__name__ in wanted]
    for index, action in enumerate(scenes, 1):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            disk = work / "data.img"
            with disk.open("wb") as image:
                image.truncate(64 << 20)
            print(f"[{index}/{len(scenes)}] {action.__name__}", flush=True)
            with boot(iso, work, disk) as desktop:
                action(desktop, out)


if __name__ == "__main__":
    main()
