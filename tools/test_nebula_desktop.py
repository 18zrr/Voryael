"""Verify Launchpad, Search, confirmation, cursor restoration and upgrades in QEMU."""
import argparse
from pathlib import Path
from release_metadata import metadata
from data_image import create_data_image
import tempfile
import time

from PIL import Image
from test_desktop_polish import boot, fixture_file, LILAC, MUTED


def check_windows_keys(d, accent):
    def key_edge(key, down):
        d.cmd("input-send-event", events=[{"type": "key", "data": {
            "key": {"type": "qcode", "data": key}, "down": down}}])

    def menu_visible():
        d.label("Applications", 390, 354, MUTED)

    header = (386, 350, 515, 380)
    closed = d.shot().crop(header).tobytes()
    def expect_closed():
        deadline = time.monotonic() + 2
        while d.shot().crop(header).tobytes() != closed:
            assert time.monotonic() < deadline, "Launchpad did not return to the closed frame"

    key_edge("meta_l", True)
    time.sleep(.5)  # Beyond autorepeat: holding the modifier alone does nothing yet.
    assert d.shot().crop(header).tobytes() == closed
    key_edge("meta_l", False)
    menu_visible()
    d.keys("meta_r")
    expect_closed()

    # Reverse an opening menu before Balanced reaches its endpoint.
    d.hmp("sendkey meta_r 20")
    time.sleep(.065)
    d.hmp("sendkey meta_l 20")
    expect_closed()
    for chord in ("shift-meta_l", "meta_r-ctrl", "meta_l-meta_r"):
        d.keys(chord)
        assert d.shot().crop(header).tobytes() == closed, chord
    d.keys("meta_r-spc")
    d.label("Voryael Search", 396, 238, accent)
    d.keys("meta_l")  # Replace Search with Launchpad, including in Explorer.
    menu_visible()
    d.keys("esc")
    expect_closed()


def run(iso, previous):
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        disk = work / "desktop.img"
        create_data_image(disk, 64)
        if previous:
            with boot(previous, work, disk, prompt=b"zenith> ") as d:
                d.enter("display 1280x800")
                d.launch("settings")
                d.keys("ret", "tab", "tab")
                d.click(579, 256)
            legacy = fixture_file(disk, "desktop.prefs")
            assert legacy[:5] == b"ZP\x04\x01\x00"

        with boot(iso, work, disk) as d:
            accent = (133, 221, 208) if previous else LILAC
            if not previous:
                assert d.shot().size == (1920, 1080)  # Normal boot without saved preferences.
                d.enter("display 1280x800")
            assert d.shot().size == (1280, 800)
            d.enter("touch meridian.txt")
            d.launch("explorer")
            check_windows_keys(d, accent)
            bounds = (200, 80, 980, 710)
            before_snap = d.shot().crop(bounds)
            d.hmp("sendkey ctrl-alt-left 20")
            time.sleep(.055)  # Interrupt the default 140 ms snap.
            d.hmp("sendkey ctrl-alt-down 20")
            deadline = time.monotonic() + 2
            while d.shot().crop(bounds).tobytes() != before_snap.tobytes():
                assert time.monotonic() < deadline, "interrupted snap did not restore original bounds"
            d.keys("meta_l-spc", *"mrdn")
            d.label("Voryael Search", 396, 238, accent)
            d.label("meridian.txt", 488, 324, (22, 20, 31))
            d.keys("ret", "p")  # Reveal the file, then open its Explorer properties.
            d.label("meridian.txt", 394, 200, LILAC)
            d.keys("esc", "meta_l-spc", *"zzzzz")
            d.label("No matches", 406, 326, MUTED)
            d.keys("ret", "esc", "meta_l-spc", *"appearance", "ret", "p", "m")
            saved = fixture_file(disk, "voryael.prefs")
            assert saved[-2:] == b"\x01\x01" and saved[2] == 5
            if previous:
                assert saved[3:15] == legacy[3:]

            d.keys("f3")
            d.move(20, 85)
            # Keep the sample on bare wallpaper. F12 also prints to Terminal,
            # which can start as far left as x=224 on the migrated disk.
            area = (0, 70, 210, 240)
            before = d.shot().crop(area)
            d.move(180, 118)
            assert before.tobytes() != d.shot().crop(area).tobytes()
            d.move(20, 85)
            assert before.tobytes() == d.shot().crop(area).tobytes()
            # Compare logical pixels after partial writes at odd x offsets,
            # including both directions of the framebuffer mapping.
            for transform in (Image.Transpose.ROTATE_180, Image.Transpose.FLIP_LEFT_RIGHT,
                              Image.Transpose.FLIP_TOP_BOTTOM):
                d.keys("f12")
                d.move(183, 119)
                d.move(20, 85)
                assert d.shot().transpose(transform).crop(area).tobytes() == before.tobytes()
            d.keys("f12")
            # Use Launchpad's logout action; Escape must preserve the workspace.
            d.keys("shift-f1", "tab", "ret")
            d.label("Log out of this workspace?", 474, 354, accent)
            d.keys("meta_l", "ret")  # Neither Start nor Enter bypasses confirmation.
            d.label("Log out of this workspace?", 474, 354, accent)
            d.keys("esc", "shift-f1", "tab", "ret", "y")
            d.keys("ret")
            d.enter("version")
            version, codename = metadata()
            assert f"Voryael v{version} - {codename} (x86_64, Limine)".encode() in (work / "serial").read_bytes()

        # Disable the i8042 so these input checks can only succeed over USB HID.
        with boot(iso, work, disk, ("-machine", "i8042=off", "-usb", "-device", "usb-kbd", "-no-shutdown")) as d:
            assert d.shot().size == (1280, 800)
            check_windows_keys(d, accent)
            d.keys("meta_l-spc", *"appearance", "ret", "m")
            record = fixture_file(disk, "voryael.prefs")
            assert record[:-2] == saved[:-2] and record[-2:] == b"\x00\x01"
            d.launch("terminal")
            serial = work / "serial"
            offset = serial.stat().st_size
            d.enter("restart")
            deadline = time.monotonic() + 45
            while b"voryael> " not in serial.read_bytes()[offset:]:
                assert time.monotonic() < deadline, "restart did not return to the shell"
                time.sleep(.1)
            assert b"Voryael Kernel initialized successfully!" in serial.read_bytes()[offset:]
            d.enter("shutdown")
            deadline = time.monotonic() + 5
            while d.cmd("query-status")["status"] != "shutdown":
                assert time.monotonic() < deadline, "guest did not power off"
                time.sleep(.1)
    print("PASS: PS/2 and USB Windows keys and chords, Launchpad reversal, interrupted snap, Search/fuzzy file reveal, no-match handling, mirrored cursor restore, session confirmation, motion preferences, terminal restart and shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("--previous", type=Path, help="first create an Aurora v4 preference record")
    args = parser.parse_args()
    run(args.iso.resolve(), args.previous and args.previous.resolve())
