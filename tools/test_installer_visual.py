"""Capture native installer states using only private copies of the ISO and disposable disks."""
import argparse
import io
import shutil
import tempfile
import time
from pathlib import Path

import pycdlib
from PIL import ImageChops, ImageFilter
from test_desktop_polish import boot
from test_installer import wait


def menu_copy(source, dest, entry, resolution):
    """Keep the original El Torito layout; shorten only the private copy's menu."""
    iso = pycdlib.PyCdlib()
    iso.open(source)
    record = iso.get_record(iso_path="/LIMINE.CONF;1")
    offset, length = record.extent_location() * 2048, record.data_length
    content = io.BytesIO()
    iso.get_file_from_iso_fp(content, iso_path="/LIMINE.CONF;1")
    iso.close()
    entries = content.getvalue().decode().split("\n/")[1:]
    selected = entries[entry].splitlines()
    assert selected[-1].strip().startswith("resolution:")
    selected[-1] = f"    resolution: {resolution}x32"
    config = ("timeout: 0\n/" + "\n".join(selected) + "\n").encode()
    assert len(config) <= length
    shutil.copyfile(source, dest)
    with dest.open("r+b") as output:
        output.seek(offset)
        output.write(config.ljust(length, b"\n"))


def capture(source, output, size, entry=0):
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        iso = work / "boot.iso"
        menu_copy(source, iso, entry, size)
        disk = work / "target.img"
        with disk.open("xb") as file:
            file.truncate(192 << 20)
        args = ["-m", "1024", "-cpu", "max", "-global", "VGA.vgamem_mb=64",
                "-drive", f"file={disk},id=d,format=raw,if=none",
                "-device", "ide-hd,drive=d,bus=ide.0,unit=0,serial=target01"]
        with boot(iso, work, None, args, prompt=b"Voryael Installer") as vm:
            def shot(scene):
                image = vm.shot()
                image.save(output / f"{scene}-{size}.png")
                return image

            first = shot("welcome" if entry == 0 else ("safe" if entry == 1 else "diagnostics"))
            actual = f"{first.width}x{first.height}"
            if actual != size:
                print(f"Firmware selected {actual} instead of {size}; comparison skipped")
                return
            if entry == 2:
                vm.keys("ret")
                wait(work, "Read-only diagnostics")
                vm.keys("i")
                wait(work, "Disks - read-only")
                assert disk.read_bytes().count(0) == disk.stat().st_size
                return
            if entry == 1:
                vm.keys("ret")
                wait(work, "Disk overview")
                return
            # Locate the upstream primary button by its solid Mocha blue fill.
            red, green, blue = first.split()
            mask = ImageChops.multiply(red.point(lambda r: 255 if r == 137 else 0),
                                       blue.point(lambda b: 255 if b == 250 else 0))
            roi = (first.width // 4, first.height // 2, first.width * 3 // 4, first.height)
            # The blue bullets share the button fill; remove isolated strokes.
            box = mask.crop(roi).filter(ImageFilter.MinFilter(9)).getbbox()
            assert box, "Primary button missing"
            vm.move(roi[0] + (box[0] + box[2]) // 2, roi[1] + (box[1] + box[3]) // 2)
            shot("hover")
            vm.hmp("mouse_button 1")
            time.sleep(.12)
            vm.hmp("mouse_button 0")
            wait(work, "Disk overview", timeout=10)
            shot("disk")
            vm.keys("ret")
            wait(work, "Select disk")
            shot("target")
            vm.enter("target01")
            wait(work, "System settings")
            shot("system")
            vm.keys("ret")
            vm.enter("tester")
            vm.enter("disposabletest")
            vm.enter("disposabletest")
            wait(work, "Create local account", 2)
            vm.keys("ret")
            wait(work, "Confirm installation")
            shot("review")
            vm.keys(*(f"shift-{c}" for c in "erase"), "ret")
            wait(work, "Checking every sector")
            a = shot("progress")
            time.sleep(.15)
            b = shot("progress-next")
            assert ImageChops.difference(a, b).getbbox(), "Progress view did not advance"
            wait(work, "Installation complete", timeout=600)
            shot("done")
            shutil.copyfile(work / "serial", output / f"serial-{size}.txt")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--size", default="1280x720")
    parser.add_argument("--entry", type=int, choices=range(3), default=0)
    args = parser.parse_args()
    capture(args.iso.resolve(), args.output.resolve(), args.size, args.entry)
