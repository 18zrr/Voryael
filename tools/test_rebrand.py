"""Verify BIOS/UEFI boots and a data disk created by the previous product."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from test_desktop_polish import boot, fixture_file
from test_desktop_storage import boot as write_note


def check_boot(work, label, media, firmware=(), legacy=False):
    log = work / f"{label}.log"
    prompt = b"zenith> " if legacy else b"voryael> "
    kernel = (b"Zenith OS kernel" if legacy else b"Voryael Kernel") + b" initialized successfully!"
    with subprocess.Popen([
        "qemu-system-x86_64", "-m", "512", "-cpu", "max", "-display", "none",
        "-nic", "none", "-snapshot", "-serial", f"file:{log}", *firmware, *media,
    ]) as vm:
        try:
            deadline = time.monotonic() + 60
            while vm.poll() is None and time.monotonic() < deadline:
                serial = log.read_bytes() if log.exists() else b""
                if prompt in serial:
                    assert kernel in serial and b"KERNEL PANIC" not in serial, serial[-2000:]
                    print(f"PASS: {label}")
                    return
                time.sleep(.1)
            raise RuntimeError(f"{label} did not reach the shell: {log.read_bytes()[-2000:]!r}")
        finally:
            if vm.poll() is None:
                vm.terminate()


def check_disk(work, previous, current):
    disk = work / "data.img"
    with disk.open("wb") as file:
        file.truncate(64 << 20)
    write_note(previous, work, disk, second=False, prompt="zenith> ")
    with boot(previous, work, disk, prompt=b"zenith> ") as vm:
        vm.enter("display 1280x800")
    legacy = fixture_file(disk, "desktop.prefs")
    note = fixture_file(disk, "notes")
    assert note == b"first\nsecond", note
    with boot(current, work, disk) as vm:
        assert vm.shot().size == (1280, 800)
        vm.enter("cat notes")
        assert b"first\nsecond" in (work / "serial").read_bytes()
        vm.enter("display 1024x768")
        assert vm.shot().size == (1024, 768)
    assert fixture_file(disk, "desktop.prefs") == legacy
    with boot(current, work, disk) as vm:
        assert vm.shot().size == (1024, 768)
    with boot(previous, work, disk, prompt=b"zenith> ") as vm:
        assert vm.shot().size == (1280, 800)
    assert fixture_file(disk, "notes") == note
    print("PASS: original disk and file retained; new preferences win and old boot still works")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("previous_iso", "previous_bios", "previous_uefi", "iso", "bios", "uefi"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--ovmf", type=Path, default=Path("/usr/share/edk2/x64"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        code = [
            "-drive", f"if=pflash,format=raw,readonly=on,file={args.ovmf / 'OVMF_CODE.4m.fd'}",
        ]
        for label, image, uefi, legacy in [
            ("previous BIOS disk", args.previous_bios, False, True),
            ("previous UEFI disk", args.previous_uefi, True, True),
            ("Voryael BIOS disk", args.bios, False, False),
            ("Voryael UEFI disk", args.uefi, True, False),
            ("Voryael BIOS Live ISO", args.iso, False, False),
            ("Voryael UEFI Live ISO", args.iso, True, False),
        ]:
            firmware = []
            if uefi:
                vars_file = work / "vars.fd"
                shutil.copyfile(args.ovmf / "OVMF_VARS.4m.fd", vars_file)
                firmware = [*code, "-drive", f"if=pflash,format=raw,file={vars_file}"]
            media = (["-boot", "d", "-cdrom", str(image)] if image.suffix == ".iso" else
                     ["-drive", f"format=raw,if=ide,index=0,file={image}"])
            check_boot(work, label, media, firmware, legacy)
        check_disk(work, args.previous_iso, args.iso)


if __name__ == "__main__":
    main()
