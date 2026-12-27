"""Compare QEMU vCPU time for idle and pointer motion on a disposable desktop."""
from qemu_cpu import CpuTime
import argparse
import re
import tempfile
import time
from pathlib import Path
from data_image import create_data_image

from test_desktop_polish import boot


def measure(iso, count_frames, virtio=False):
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        disk = work / "data.img"
        create_data_image(disk, 64)
        gpu = ["-device", "virtio-gpu-pci,xres=1280,yres=800"] if virtio else []
        with boot(iso, work, disk, gpu) as desktop:
            desktop.enter("gpu on" if virtio else "display 1280x800")
            if virtio:
                assert b"VirtIO desktop 1280x800" in (work / "serial").read_bytes()
            desktop.launch("settings")
            desktop.move(12, 90)
            cpu_seconds = CpuTime(desktop)

            def cursor_count():
                desktop.launch("terminal")
                desktop.enter("frames")
                match = re.findall(rb" frames=\d+ cursor=(\d+) pixels=", (work / "serial").read_bytes())
                if not match:
                    raise RuntimeError("The guest did not report compositor counters")
                desktop.launch("settings")
                return int(match[-1])

            for moving in (False, True):
                initial = cursor_count() if count_frames else 0
                start, cpu = time.monotonic(), cpu_seconds()
                for i in range(180):
                    if moving:
                        desktop.hmp("mouse_move %d 0" % (2 if i % 2 else -2))
                    time.sleep(max(0, start + (i + 1) / 60 - time.monotonic()))
                wall = time.monotonic() - start
                cpu = cpu_seconds() - cpu
                extra = f", {cursor_count() - initial} cursor-only frames" if count_frames else ""
                print(f"{iso.name} {'motion' if moving else 'idle'}: "
                      f"{cpu:.6f} vCPU seconds ({cpu_seconds.source}) / {wall:.2f} wall seconds{extra}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--frames", action="store_true", help="also read Nebula's cursor-only frame counter")
    parser.add_argument("--virtio", action="store_true", help="same 1280x800 scene on a secondary VirtIO GPU")
    parser.add_argument("iso", nargs="+", type=Path)
    args = parser.parse_args()
    for path in args.iso:
        measure(path.resolve(), args.frames, args.virtio)
