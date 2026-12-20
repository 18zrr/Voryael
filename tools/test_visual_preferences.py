"""Verify editor transactions and persistence on a disposable development disk."""
import argparse
from pathlib import Path
import tempfile
import time

from data_image import create_data_image
from test_desktop_polish import boot, fixture_file


def exercise(iso, work):
    disk = work / "profile.img"
    create_data_image(disk, 64)
    with boot(iso, work, disk) as vm:
        vm.enter("display 1280x800")
        original = fixture_file(disk, "voryael.prefs")
        vm.keys("meta_l-p", "ret", "esc")
        assert fixture_file(disk, "voryael.prefs") == original
        # Apply Signature, left alignment and the clock.
        vm.keys("meta_l-p", "ret", "down", "down", "ret", "right", "down",
                "ret", "down", "down", "down", "down", "ret")
        time.sleep(.5)
        saved = fixture_file(disk, "voryael.prefs")
        assert len(saved) == 32 and saved[:3] == b"ZP\x06"
        assert saved[17:26] == bytes([2, 1, 8, 20, 2, 12, 12, 0, 1]), saved
        panel = (12, 728, 338, 792)
        pixels = vm.shot().crop(panel)
    with boot(iso, work, disk) as vm:
        time.sleep(.7)
        assert vm.shot().crop(panel) == pixels
        vm.keys("meta_l-p", "ret", "esc")
        assert fixture_file(disk, "voryael.prefs") == saved
        assert vm.shot().crop(panel) == pixels
    print("PASS: preview, rollback, v6 save and panel restoration after reboot")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        exercise(args.iso.resolve(), Path(work))
