"""Test note persistence across boots and preserve an unrecognized data disk."""
import hashlib
import json
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from release_metadata import live_iso
from data_image import create_data_image
from test_desktop_polish import boot as desktop, fixture_file


def conflict(iso, work, kvm=False):
    """Preserve another writer's bytes, then rescue both drafts with Save As."""
    from test_apps_stage import command
    work.mkdir(parents=True)
    disk = work / "conflict.img"
    create_data_image(disk, 64)
    args = ["-m", "1024", "-smp", "4", "-accel", "kvm" if kvm else "tcg,thread=multi",
            "-cpu", "host" if kvm else "max"]
    with desktop(iso, work, disk, args) as vm:
        command(vm, "touch zznotes")
        command(vm, "put zznotes old")
        vm.launch("explorer")
        for i in range(2):
            vm.keys("end", "e", *"draft", "alt-shift-tab")
            if i:
                # Identical contents, different inode incarnation.
                command(vm, "rm zznotes")
                command(vm, "touch zznotes")
            command(vm, "put zznotes new")
            vm.keys("alt-tab", "ctrl-s")
            vm.shot().save(work / f"refused{i}.png")
            # A collision cannot switch ownership of the draft either.
            vm.keys("ctrl-shift-s", *"zznotes", "ret", "esc",
                    "ctrl-shift-s", *f"rescued{i}", "ret", "x", "ctrl-s", "esc")
        vm.keys("alt-shift-tab")
        command(vm, "fscheck /", "verify: 0 errors, 0 warnings")
    for path, data in (("zznotes", b"new"), ("rescued0", b"olddraftx"), ("rescued1", b"newdraftx")):
        assert fixture_file(disk, path) == data, path
    print("PASS: stale editor save, same-byte replacement, Save As collision and subsequent save")


def boot(iso, work, disk, second, protected=False, prompt="voryael> "):
    log = work / f"serial-{disk.stem}-{int(second)}"
    monitor = work / "qmp"
    args = ["qemu-system-x86_64", "-m", "512", "-display", "none", "-nic", "none",
            "-boot", "d", "-cdrom", str(iso), "-serial", f"file:{log}",
            "-global", "ide-hd.serial=VORYAEL-EXT4", "-drive", f"file={disk},format=raw,if=ide,index=0",
            "-qmp", f"unix:{monitor},server=on,wait=off"]
    with subprocess.Popen(args) as vm:
        try:
            def wait_log(text):
                deadline = time.monotonic() + 45
                while time.monotonic() < deadline:
                    if log.exists() and text in log.read_text(errors="replace"):
                        return
                    if vm.poll() is not None:
                        break
                    time.sleep(.1)
                raise RuntimeError(f"Missing {text!r}\n" + log.read_text(errors="replace")[-2000:])

            wait_log(prompt)
            if protected:
                wait_log("persistent profile refused")
                return
            wait_log(f"boot count = 0x{2 if second else 1}")
            with socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(10)
                sock.connect(str(monitor))
                with sock.makefile("rwb", buffering=0) as io:
                    io.readline()

                    def cmd(name, **args):
                        io.write(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
                        while True:
                            reply = json.loads(io.readline())
                            if "return" in reply:
                                return
                            if "error" in reply:
                                raise RuntimeError(reply["error"])

                    def keys(*sequence):
                        for key in sequence:
                            cmd("human-monitor-command", **{"command-line": f"sendkey {key} 50"})
                            time.sleep(.16)

                    cmd("qmp_capabilities")
                    keys("meta_l-ret", "f1", *"file", "ret")
                    if second:
                        # The new file sorts after counter.txt. Copying it on
                        # the second boot requires successful on-disk lookup.
                        keys("end", "c", *"backup", "ret")
                    else:
                        keys("n", *"notes", "ret", "e", *"first", "ret", *"second", "ctrl-s")
                        keys("alt-shift-tab", *"version", "ret")
                        wait_log("(x86_64, Limine)")
                        keys("alt-tab", "end", "e", *"discard", "esc")
                    cmd("quit")
                    vm.wait(timeout=10)
        finally:
            if vm.poll() is None:
                vm.terminate()


if __name__ == "__main__":
    iso = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else live_iso()
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        disk = work / "data.img"
        create_data_image(disk, 64)
        for second in (False, True):
            boot(iso, work, disk, second)
        assert fixture_file(disk, "notes") == fixture_file(disk, "backup") == b"first\nsecond"
        other = work / "unknown.img"
        with other.open("wb") as image:
            image.truncate(64 << 20)
            image.seek(3 << 20)  # Blank first sector and blank filesystem signature.
            image.write(b"existing disk contents")
        digest = hashlib.sha256(other.read_bytes()).digest()
        boot(iso, work, other, False, protected=True)
        assert hashlib.sha256(other.read_bytes()).digest() == digest
        print("PASS: edit, save, window switching, reboot, copy and unknown disk preservation")
        conflict(iso, work / "conflict")
