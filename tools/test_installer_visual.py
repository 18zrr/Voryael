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


def contact(vm, x, y, swipe=False):
    """Send real type-B reports to the guest, independently of the PS/2 cursor."""
    for phase in ("begin", "update", "end"):
        events = []
        def emit(kind, axis="x", value=0):
            events.append({"type": "mtt", "data": {"type": kind, "slot": 0,
                           "tracking-id": -1 if phase == "end" else 0,
                           "axis": axis, "value": value}})
        emit(phase)
        if phase != "end":
            emit("data", "x", x - (2400 if swipe and phase == "update" else 0))
            emit("data", "y", y)
        vm.cmd("input-send-event", events=events)
        time.sleep(.15)


def capture(source, output, size, entry=0, touch=False):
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
        if touch:
            args += ["-device", "virtio-multitouch-pci"]
        with boot(iso, work, None, args, prompt=b"Read-only diagnostics" if entry==2 else b"Welcome to Voryael") as vm:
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
                wait(work, "intro: GPT")
                assert disk.read_bytes().count(0) == disk.stat().st_size
                return
            if entry == 1:
                vm.keys("ret")
                wait(work, "Make it yours")
                shot("language")
                return
            # Locate the Afterglow primary control independently of scale.
            red, green, blue = first.split()
            mask = ImageChops.multiply(red.point(lambda r: 255 if r == 193 else 0),
                                       blue.point(lambda b: 255 if b == 255 else 0))
            roi = (first.width // 2, 0, first.width, first.height)
            box = mask.crop(roi).filter(ImageFilter.MinFilter(9)).getbbox()
            assert box, "Primary button missing"
            x, y = roi[0] + (box[0] + box[2]) // 2, (box[1] + box[3]) // 2
            if touch:
                assert "VirtIO contacts ready" in (work/"serial").read_text()
                point = x*32768//first.width, y*32768//first.height
                contact(vm, *point, swipe=True)
                assert "Make it yours" not in (work/"serial").read_text()
                contact(vm, *point)
            else:
                vm.move(x, y)
                shot("hover")
                vm.hmp("mouse_button 1")
                time.sleep(.12)
                vm.hmp("mouse_button 0")
            wait(work, "Make it yours", timeout=10)
            vm.keys("ret","ret")
            wait(work,"Choose a disk")
            vm.move(10,10)
            disk_view = shot("disk")
            red, _, blue = disk_view.split()
            mask = ImageChops.multiply(red.point(lambda r: 255 if r == 193 else 0),
                                       blue.point(lambda b: 255 if b == 255 else 0))
            box = mask.filter(ImageFilter.MinFilter(9)).getbbox()
            assert box, "Select disk button missing"
            x, y = (box[0] + box[2]) // 2, (box[1] + box[3]) // 2
            if touch:
                contact(vm, x*32768//first.width, y*32768//first.height)
            else:
                vm.click(x, y)
            wait(work, "Storage layout", timeout=10)
            shot("layout")
            vm.keys("ret")
            wait(work, "Review installation")
            vm.keys("ret")
            wait(work, "Confirm installation")
            shot("review")
            vm.keys("ret")
            wait(work, "Review installation", 2, timeout=10)
            vm.keys("ret")
            wait(work, "Confirm installation", 2, timeout=10)
            vm.keys(*(f"shift-{c}" for c in "erase"), "ret")
            wait(work, "Checking every sector")
            a = shot("progress")
            time.sleep(.15)
            b = shot("progress-next")
            assert ImageChops.difference(a, b).getbbox(), "Progress view did not advance"
            wait(work, "Installation complete", timeout=600)
            shot("done")
            vm.keys("2")
            wait(work, "Service log", timeout=10)
            shot("log")
            vm.keys("ret", "ret")
            wait(work, "Service log", 2, timeout=10)
            shutil.copyfile(work / "serial", output / f"serial-{size}.txt")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--size", default="1280x720")
    parser.add_argument("--entry", type=int, choices=range(3), default=0)
    parser.add_argument("--touch", action="store_true")
    args = parser.parse_args()
    capture(args.iso.resolve(), args.output.resolve(), args.size, args.entry, args.touch)
