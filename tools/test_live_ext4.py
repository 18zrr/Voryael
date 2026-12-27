"""Use disposable QEMU USB disks only. Never accept a device or existing output."""
import argparse
import hashlib
from pathlib import Path
import shutil

from test_hardware import await_log, boot, create_data_image, fixture_file, image


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def exercise(work, kernel, kvm):
    work.mkdir(mode=0o700, parents=True)
    profile, other, bad = (work / f"{n}.img" for n in ("profile", "other", "bad"))
    create_data_image(profile, 32, usb=True)
    create_data_image(other, 32, usb=True)
    shutil.copyfile(other, bad)
    with bad.open("r+b") as f:
        f.seek(4095 * 512 + 32)
        crc = f.read(1)[0]
        f.seek(-1, 1)
        f.write(bytes([crc ^ 1]))
    local = work / "local.img"
    create_data_image(local, 32)
    original = {p: digest(p) for p in (profile, other, bad, local)}
    args = ["-m", "1024", "-device", "qemu-xhci,id=x",
            "-drive", f"file={local},format=raw,if=ide,index=0"]
    if kvm:
        args += ["-accel", "kvm", "-cpu", "host"]

    def usb(path, n=1, ro=False, port=None):
        return ["-drive", f"if=none,id=u{n},file={path},format=raw,readonly={'on' if ro else 'off'}",
                "-device", f"usb-storage,bus=x.0,port={port or n},id=d{n},drive=u{n}"]

    hub = ["-device", "usb-hub,bus=x.0,port=2,id=hub"]
    for label, params, devices in [
        ("default", "", usb(profile)),
        ("duplicate", "persist=usb", usb(profile) + usb(other, 2)),
        ("hub-duplicate", "persist=usb", hub + usb(profile) + usb(other, 2, port="2.1")),
        ("damaged", "persist=usb", usb(bad)),
        ("protected", "persist=usb", usb(profile, ro=True)),
        ("conflict", "persist=usb disk=ata", usb(profile)),
    ]:
        iso = image(work, kernel, params)
        with boot(iso, work, None, args + devices, boot_timeout=90) as vm:
            await_log(work, "ext4 in RAM")
            if label == "hub-duplicate":
                await_log(work, "read-only USB storage ready", 2)
            if params:
                await_log(work, "persistent profile refused")
            vm.enter("touch volatile")
            vm.enter("put volatile temporary")
            vm.enter("cat volatile")
            await_log(work, "\ntemporary\n")
        shutil.copyfile(work / "serial", work / f"{label}.log")
        assert all(digest(p) == before for p, before in original.items())
        print("PASS:", label, "RAM only, all disks unchanged")

    iso = image(work, kernel, "persist=usb")
    for attempt, port in enumerate(("1", "1", "2.1")):
        extra = (hub if "." in port else []) + usb(profile, port=port)
        extra += ["-drive", f"file={other},format=raw,if=none,id=replacement"]
        with boot(iso, work, None, args + extra, boot_timeout=90) as vm:
            await_log(work, "persistent USB ext4 mounted")
            if attempt == 0:
                vm.enter("touch saved")
                vm.enter("put saved durable")
                vm.enter("sync /")
            vm.enter("cat saved")
            await_log(work, "\ndurable\n")
            if attempt:
                vm.cmd("device_del", id="d1")
                await_log(work, "hub device removed" if "." in port else "device removed")
                vm.cmd("device_add", driver="usb-storage", bus="x.0", port=port,
                       id="replacement-disk", drive="replacement")
                await_log(work, "read-only USB storage ready", 2)
                vm.enter("cat saved")
                await_log(work, "cat: I/O error")
                vm.enter("sync /")
                await_log(work, "sync: I/O error")
                vm.enter("put saved wrong")
                await_log(work, "put: I/O error")
        shutil.copyfile(work / "serial", work / f"persistent-{attempt}.log")
        assert fixture_file(profile, "saved") == b"durable"
        assert all(digest(p) == original[p] for p in (other, local))
    print("PASS: cold USB remount, root and hub replacement, local disk protection")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--kvm", action="store_true")
    args = parser.parse_args()
    exercise(args.work.resolve(), args.kernel.resolve(), args.kvm)
