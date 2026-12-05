"""Compare QEMU vCPU time for idle and pointer motion on a disposable desktop."""
import os
import argparse
import re
import tempfile
import time
from pathlib import Path

from test_desktop_polish import boot


def measure(iso, count_frames):
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        disk = work / "data.img"
        with disk.open("wb") as image:
            image.truncate(64 << 20)
        with boot(iso, work, disk) as desktop:
            desktop.enter("display 1280x800")
            desktop.launch("settings")
            desktop.move(12, 90)
            tid = desktop.cmd("query-cpus-fast")[0]["thread-id"]
            def cpu_seconds():
                fields = Path(f"/proc/{tid}/stat").read_text().rsplit(")", 1)[1].split()
                return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")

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
                      f"{cpu:.2f} vCPU seconds / {wall:.2f} wall seconds{extra}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--frames", action="store_true", help="also read Nebula's cursor-only frame counter")
    parser.add_argument("iso", nargs="+", type=Path)
    args = parser.parse_args()
    for path in args.iso:
        measure(path.resolve(), args.frames)
