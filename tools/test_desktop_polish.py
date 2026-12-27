"""QEMU framebuffer and reboot checks for Aurora's personalization and focus policies."""
import hashlib
import io
import json
import socket
import re
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path
from data_image import create_data_image

from PIL import Image
from test_aurora_pointer import ROOT, expect_label, glyph
from release_metadata import live_iso, metadata

FG = (242, 244, 255)
MUTED = (179, 190, 212)
LILAC = (186, 170, 255)


class Desktop:
    def __init__(self, io, work):
        self.io = io
        self.work = work

    def cmd(self, name, /, **args):
        self.io.write(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        while True:
            reply = json.loads(self.io.readline())
            if "error" in reply:
                raise RuntimeError(reply)
            if "return" in reply:
                return reply["return"]

    def hmp(self, line):
        result = self.cmd("human-monitor-command", **{"command-line": line})
        assert not result, (line, result)

    def wait_shutdown(self, timeout=5):
        """The serial farewell precedes the final render and PM1 writes."""
        deadline = time.monotonic() + timeout
        while True:
            status = self.cmd("query-status")["status"]
            if status == "shutdown":
                return status
            if status != "running" or time.monotonic() >= deadline:
                raise AssertionError(("expected guest shutdown", status, self.work))
            time.sleep(.025)

    def keys(self, *keys):
        for key in keys:
            self.hmp(f"sendkey {key} 35")
            time.sleep(.12)

    def enter(self, text):
        self.keys(*({" ": "spc", ".": "dot", "/": "slash", "-": "minus"}.get(c, c) for c in text), "ret")
        time.sleep(.2)

    def launch(self, name):
        self.keys("shift-f1")
        self.enter(name)

    def move(self, x, y):
        for _ in range(15):
            self.hmp("mouse_move -100 -100")
            time.sleep(.03)
        while x or y:
            dx, dy = min(80, x), min(80, y)
            self.hmp(f"mouse_move {dx} {dy}")
            x, y = x - dx, y - dy
            time.sleep(.04)

    def click(self, x, y):
        self.move(x, y)
        self.hmp("mouse_button 1")
        time.sleep(.1)
        self.hmp("mouse_button 0")
        time.sleep(.16)

    def shot(self):
        time.sleep(.2)
        path = self.work / "screen.ppm"
        self.cmd("screendump", filename=str(path))
        with Image.open(path) as im:
            return im.convert("RGB")

    def label(self, text, x, y, color=FG):
        # A QMP reply can arrive in the middle of a software present.
        # Keep the exact glyph check and bound how long a transition may take.
        deadline = time.monotonic() + 2
        while True:
            try:
                expect_label(self.shot(), text, x, y, color)
                return
            except AssertionError:
                if time.monotonic() >= deadline:
                    raise

    def focus(self, index):
        # Sample the middle of each pinned app's actual running indicator.
        image = self.shot()
        active = [i for i in range(5) if image.getpixel((490 + 54*i, 780)) == LILAC]
        assert active == ([] if index is None else [index]), (active, index)


def scsi_cd(iso):
    """Firmware-only optical transport for the OVMF/KVM matrix.

    On this host the default emulated ATAPI path can spend over 120 s
    reading the same disc before entering Limine. No guest disk uses SCSI.
    """
    return ["-device", "virtio-scsi-pci,id=scsi", "-drive",
            f"file={iso},media=cdrom,if=none,id=optical,format=raw,readonly=on",
            "-device", "scsi-cd,drive=optical,bus=scsi.0,bootindex=1"]


def installed_drive(disk, nvme=False):
    """Keep the QA disk on the controller chosen at install time."""
    if not disk.is_file() or disk.is_symlink() or "," in str(disk):
        raise ValueError("use a regular, stopped QA image")
    if nvme:
        return ["-drive", f"id=fixture,file={disk},format=raw,if=none",
                "-device", "nvme,drive=fixture,serial=target01,addr=03.0"]
    return ["-drive", f"id=fixture,file={disk},format=raw,if=ide,index=0"]


@contextmanager
def boot(iso, work, disk, extra_args=(), nic="none", rtc="base=2026-12-31T23:59:38,clock=vm",
         prompt=b"voryael> ", boot_media=None, boot_timeout=45, open_terminal=True, before_start=None):
    """Prepare a shell for command tests. Use open_terminal=False to inspect startup."""
    log, qmp = work / "serial", work / "qmp"
    log.write_bytes(b"")
    with subprocess.Popen(["qemu-system-x86_64", "-display", "none", "-m", "512",
                           *(["-S"] if before_start else []),
                           "-vga", "std", *extra_args, "-nic", nic,
                           *(boot_media if boot_media is not None else ["-boot", "d", "-cdrom", str(iso)]),
                           "-rtc", rtc,
                           *(["-global", "ide-hd.serial=VORYAEL-EXT4"] if iso and disk else []),
                           *(["-drive", f"id=fixture,file={disk},format=raw,if=ide,index=0"] if disk else []),
                           "-serial", f"file:{log}", "-qmp", f"unix:{qmp},server=on,wait=off"]) as vm:
        try:
            deadline = time.monotonic() + boot_timeout
            def wait_prompt():
                while prompt not in log.read_bytes():
                    if time.monotonic() > deadline or vm.poll() is not None:
                        raise RuntimeError(log.read_text(errors="replace")[-2000:])
                    time.sleep(.1)

            if not before_start:
                wait_prompt()
            with socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(10)
                while True:
                    try:
                        sock.connect(str(qmp))
                        break
                    except (FileNotFoundError, ConnectionRefusedError):
                        if time.monotonic() > deadline or vm.poll() is not None:
                            raise
                        time.sleep(.01)
                with sock.makefile("rwb", buffering=0) as io:
                    io.readline()
                    desktop = Desktop(io, work)
                    desktop.cmd("qmp_capabilities")
                    if before_start:
                        before_start(desktop, vm.pid)
                        desktop.cmd("cont")
                        wait_prompt()
                    if open_terminal and prompt == b"voryael> " and b"[wm] compositor " in log.read_bytes():
                        desktop.keys("meta_l-ret")
                    yield desktop
                    desktop.cmd("quit")
                    vm.wait(timeout=10)
            assert b"KERNEL PANIC" not in log.read_bytes()
        finally:
            if vm.poll() is None:
                vm.terminate()


def clock_check(d):
    center = 823  # 1280-wide dock, clock area centre
    date = "2026-12-31"
    left = center - (sum(glyph(c)[0] for c in date) + 20) // 2
    area = (left, 696, left + 112, 722)
    d.move(10, 10)
    before = d.shot().crop(area).tobytes()
    d.move(center, 748)
    d.label(date, left + 10, 699)
    deadline = time.monotonic() + 75
    while True:
        try:
            d.label("2027-01-01", left + 10, 699)
            break
        except AssertionError:
            if time.monotonic() >= deadline:
                raise
    d.move(10, 10)
    assert d.shot().crop(area).tobytes() == before


def fixture_file(disk, name):
    """Independently read the bounded ext4 fixture. Never replay on the test disk."""
    assert all(re.fullmatch(r"[a-zA-Z0-9._ -]+", p) and p not in (".", "..") for p in name.split("/"))
    with tempfile.TemporaryDirectory() as tmp:
        image = Path(tmp) / "profile"
        with disk.open("rb") as src:
            src.seek(4095 * 512)
            assert src.read(8) in (b"VDEVEXT4", b"VUSBEXT4")
            src.seek(2 << 20)
            assert image.write_bytes(src.read(16 << 20)) == 16 << 20
        result = subprocess.run(["debugfs", "-R", f'cat "/profile/{name}"', image],
                                capture_output=True, check=True, env={"LC_ALL": "C"})
        if b"File not found" in result.stderr:
            raise AssertionError(f"File missing: {name}")
        assert len(result.stderr.splitlines()) == 1, result.stderr
        return result.stdout


def view_and_sampling_checks(iso, work, disk):
    def centered(d, text, center, y):
        d.label(text, center - sum(glyph(c)[0] for c in text) // 2, y)

    def grid_by_kind(d):
        d.move(20, 20)  # Keep the cursor out of the sort heading.
        d.label("List", 765, 177)
        d.label("Kind (Z-A)", 842, 301, (149, 162, 188))
        d.label("empty", 386, 355)

    with boot(iso, work, disk) as d:
        d.enter("display 1280x800")
        d.launch("settings")
        d.keys("shift-tab")
        d.click(585, 295)  # About: copy system information
        d.label("Copied", 606, 288)
        time.sleep(2.2)
        d.move(20, 20)
        d.label("Copy system information", 534, 288)
        d.click(943, 115)
        d.launch("explorer")
        d.keys("n")
        d.enter("about.txt")
        d.keys("e", "ctrl-v", "ctrl-s", "esc")
        version, codename = metadata()
        assert f"Voryael v{version} - {codename}\nKernel: {version}\nArchitecture: x86_64".encode() in disk.read_bytes()
        d.keys("d")
        d.enter("empty")
        d.keys("home", "ret")
        centered(d, "This folder is empty", 666, 458)
        count = "0 selected / 0 total"
        d.label(count, 954 - sum(glyph(c)[0] for c in count), 647, MUTED)
        d.keys("f1")
        d.label("Keyboard shortcuts", 388, 156, LILAC)
        d.keys("n", "esc")  # Help must consume N rather than opening New File.
        d.click(797, 115)
        d.label("Keyboard shortcuts", 388, 156, LILAC)
        d.click(797, 115)
        d.keys("backspace", "ctrl-f")
        d.enter(".txt")
        # Mark both visible rows using the checkboxes, without opening either.
        d.click(938, 337)
        d.click(938, 361)
        count = "2 selected / 2 total"
        d.label(count, 954 - sum(glyph(c)[0] for c in count), 647, MUTED)
        d.click(938, 337)
        d.click(938, 361)
        d.keys("ctrl-a")
        count = "2 selected / 2 total"
        d.label(count, 954 - sum(glyph(c)[0] for c in count), 647, MUTED)
        d.keys("ctrl-shift-a")
        d.label("All marks cleared", 378, 647, MUTED)
        count = "1 selected / 2 total"
        d.label(count, 954 - sum(glyph(c)[0] for c in count), 647, MUTED)
        d.keys("ctrl-a")
        d.keys("ctrl-c")
        d.click(666, 185)  # Clear the filter, keeping the prepared file transfer.
        d.keys("home", "ret", "ctrl-v", "d")
        d.enter("copies")
        d.keys("ctrl-a")
        count = "2 selected / 3 total"  # Files only; the destination folder is unmarked.
        d.label(count, 954 - sum(glyph(c)[0] for c in count), 647, MUTED)
        d.keys("ctrl-x", "home", "ret", "ctrl-v")
        d.label("about.txt", 414, 327)
        d.label("counter.txt", 414, 351)
        d.click(928, 216)  # Path field uses the same navigation as Ctrl+L.
        d.enter("/missing")
        d.label("Cannot open folder:", 378, 647, MUTED)
        d.label("about.txt", 414, 327)
        d.keys("ctrl-l")
        d.enter("/")
        d.keys("ctrl-l")
        d.enter("empty/copies")
        d.label("about.txt", 414, 327)
        d.keys("alt-left", "ctrl-f")
        d.enter("nonexistent")
        centered(d, "No results", 666, 458)
        d.keys("esc", "ctrl-g")
        d.click(890, 306)
        # The generic preferences file sorts before Text in ascending Kind order.
        d.label("voryael.prefs", 386, 355)
        d.label("about.txt", 578, 355)
        d.click(890, 306)
        grid_by_kind(d)
        d.click(943, 115)
        d.launch("explorer")
        grid_by_kind(d)
        d.click(943, 115)
        d.launch("monitor")
        time.sleep(2)
        d.keys("ctrl-f", "spc", "esc")
        d.label("Voryael Monitor", 428, 166)
        d.keys("spc")
        d.move(20, 20)
        d.keys("alt-tab", "alt-tab")
        d.label("Paused - Voryael Monitor", 428, 166)
        d.keys("f1")
        d.label("S: change sort column", 408, 242)
        d.keys("d", "esc")
        d.click(778, 175)
        d.label("Space: pause / resume", 408, 282)
        d.keys("esc", "spc")
        d.label("Voryael Monitor", 428, 166)
        d.click(868, 433)
        d.move(20, 20)
        d.label("Resume", 828 + (88 - sum(glyph(c)[0] for c in "Resume")) // 2, 424)
        dashboard = (411, 245, 915, 445)
        snapshot = d.shot().crop(dashboard).tobytes()
        time.sleep(2.2)
        assert d.shot().crop(dashboard).tobytes() == snapshot
        d.keys("r")
        d.label("Last sample: pending", 416, 424, MUTED)
        d.label("Voryael Monitor", 428, 166)
        time.sleep(2)
        d.keys("spc")
        stamp = (416, 424, 620, 445)
        old_time = d.shot().crop(stamp).tobytes()
        d.click(868, 433)
        d.move(20, 20)
        d.label("Pause", 828 + (88 - sum(glyph(c)[0] for c in "Pause")) // 2, 424)
        time.sleep(2.2)
        assert d.shot().crop(stamp).tobytes() != old_time

    with boot(iso, work, disk) as d:
        assert d.shot().size == (1280, 800)
        d.launch("explorer")
        grid_by_kind(d)
        reference = d.shot()
        d.keys("f10", "f10", "f3")
        d.label("Saved /Screenshot-0002.qoi", 488, 561)
        for number in (1, 2):
            with Image.open(io.BytesIO(fixture_file(disk, f"Screenshot-{number:04}.qoi"))) as capture:
                assert capture.size == reference.size
                # Exclude the dock clock, which can roll over between captures.
                area = (0, 0, reference.width, 720)
                assert capture.convert("RGB").crop(area).tobytes() == reference.crop(area).tobytes()
        d.click(889, 201)
        d.keys("ctrl-f")
        d.enter("nonexistent")
        d.hmp("drive_del fixture")
        # Reading the same directory can hit the write-through sector cache.
        # The failed screenshot write invalidates it before the F5 read.
        d.keys("f10", "f5")
        centered(d, "Cannot read directory", 666, 447)
        d.keys("f3")
        d.label("Screenshot not saved:", 488, 561)


def run(iso, work, disk):
    # Leave time for the firmware to read the Browser modules from the CD
    # before checking both sides of the midnight rollover.
    with boot(iso, work, disk, rtc="base=2026-12-31T23:59:00,clock=vm") as d:
        d.enter("display 1280x800")
        clock_check(d)
        d.enter("touch alpha")
        d.enter("touch beta")
        d.launch("settings")
        d.keys("ret", "tab", "tab")  # 2 s sampling, Appearance
        d.click(579, 256)  # mint accent
        d.click(732, 256)  # next wallpaper
        wallpaper_area = (0, 320, 180, 690)
        custom = d.shot().crop(wallpaper_area).tobytes()
        saved = hashlib.sha256(disk.read_bytes()).digest()
        d.click(580, 347)
        d.label("Reset appearance and motion?", 524, 306)
        d.click(580, 347)  # cancel
        assert hashlib.sha256(disk.read_bytes()).digest() == saved
        assert d.shot().crop(wallpaper_area).tobytes() == custom
        d.click(580, 347)
        d.click(721, 347)  # confirm
        d.label("Preferences saved to disk", 524, 400, MUTED)
        default_wallpaper = d.shot().crop(wallpaper_area).tobytes()
        assert default_wallpaper != custom
        d.click(943, 115)
        d.launch("monitor")
        d.label("ID ascending", 416, 222, LILAC)
        d.keys("d")
        d.label("3  Idle", 416, 250, MUTED)
        d.keys("s")
        d.label("CPU descending", 416, 222, LILAC)
        d.keys("d")
        d.label("CPU ascending", 416, 222, LILAC)
        d.click(924, 175)
        d.launch("monitor")
        d.label("CPU ascending", 416, 222, LILAC)
        # Minimized Monitor is newer than Terminal but must be skipped.
        d.click(830, 175)
        d.launch("explorer")
        d.keys("home", "spc", "down", "spc", "f5", "f2")
        # alpha, beta, counter.txt and voryael.prefs are the root listing.
        count = "2 selected / 4 total"
        d.label(count, 980 - sum(glyph(c)[0] for c in count), 673, MUTED)
        # With two other windows, Explorer cascades 52 pixels.
        d.label("Select one entry to rename", 404, 673, MUTED)
        d.keys("spc", "end", "f2", "f5")  # marked alpha, cursor elsewhere
        d.label("Rename to:", 404, 673)
        d.keys("ctrl-a")
        d.enter("renamed")
        d.launch("terminal")
        d.enter("touch aardvark")
        d.launch("explorer")
        d.keys("f5", "f2", "esc", "p")
        d.label("renamed", 420, 226, LILAC)
        d.keys("esc")
        d.launch("settings")
        d.focus(3)
        d.keys("z", "backspace", "up")
        d.focus(3)  # Unhandled keys must leave the background Terminal alone.
        # Explorer's upper-left titlebar lies behind Settings, but its close
        # control is covered. Bring Explorer forward, then close Settings by
        # its exposed right-hand control.
        d.launch("explorer")
        d.focus(1)
        d.click(1008, 167)
        d.focus(1)
        d.click(967, 142)
        d.focus(0)
        d.keys(*"ver")
        d.click(490, 753)  # Minimize Terminal from its dock icon.
        d.keys("x", "ret", "up", "pgdn")
        d.focus(None)
        d.click(490, 753)
        serial = work / "serial"
        offset = serial.stat().st_size
        d.enter("sion")
        version, codename = metadata()
        assert f"Voryael v{version} - {codename} (x86_64, Limine)".encode() in serial.read_bytes()[offset:]
        d.click(1255, 77)
        d.keys("spc", "down", "ret")
        d.focus(None)

    with boot(iso, work, disk) as d:
        # Every non-default field should survive the personalization reset.
        assert d.shot().size == (1280, 800)
        d.launch("monitor")
        d.label("CPU ascending", 416, 222, LILAC)
        d.click(924, 175)
        d.launch("settings")
        # Two seconds survived. The accent and wallpaper are back at defaults.
        record = b"ZP\x05\x00\x02\x00\x05\x20\x03\x02\x01\x00\x00\x00\x00\x00\x00"
        assert fixture_file(disk, "voryael.prefs") == record
        d.keys("tab", "tab")
        assert d.shot().crop(wallpaper_area).tobytes() == default_wallpaper
        d.click(580, 347)
        d.hmp("drive_del fixture")
        d.keys("ret")
        d.label("Session only:", 524, 400, MUTED)
    print("PASS: reset/cancel, save error, Monitor sorting and reboot, Explorer shortcuts, "
          "window focus and dock indicators, date hover and midnight rollover")


if __name__ == "__main__":
    iso = Path(sys.argv[1]) if len(sys.argv) > 1 else live_iso()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        disk = work / "desktop.img"
        create_data_image(disk, 64)
        run(iso, work, disk)
        disk = work / "view.img"
        create_data_image(disk, 64)
        view_and_sampling_checks(iso, work, disk)
        print("PASS: Explorer view and sorting after reboot, directory states, clipboard and Monitor pause/resume")
        for option, rate in [("VGA.refresh_rate=60000", "60 Hz"), ("VGA.edid=off", "Not reported")]:
            with boot(iso, work, disk, ("-global", option)) as d:
                label = "Preferred: " + rate
                d.label(label, 1250 - sum(glyph(c)[0] for c in label), 20)
                d.launch("settings")
                d.keys("tab")
                d.label(rate, 688, 304)
        print("PASS: desktop and Settings show the advertised rate or the missing-EDID fallback")
