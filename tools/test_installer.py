"""Exercise the actual installer, then boot the resulting disk without the ISO."""
import argparse
import shutil
import struct
import subprocess
import tempfile
import time
from pathlib import Path
from test_desktop_polish import boot
from test_servo_desktop import expect_page


def wait(work, text, count=1, timeout=180):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        log = (work / "serial").read_text(errors="replace")
        if log.count(text) >= count:
            return
        if "KERNEL PANIC" in log:
            break
        time.sleep(.15)
    raise AssertionError(log[-2000:])


def exercise(iso, work, uefi, safe_graphics=False, apps=False):
    disk = work / "blank.img"
    with disk.open("xb") as file:
        file.truncate(192 << 20)
    args = ["-m", "1024", "-cpu", "max", "-drive",
            f"file={disk},id=dest,format=raw,if=none", "-device", "ide-hd,drive=dest,bus=ide.0,unit=0,serial=target01"]
    if uefi:
        ovmf = Path("/usr/share/edk2/x64")
        shutil.copyfile(ovmf / "OVMF_VARS.4m.fd", work / "vars.fd")
        args += ["-drive", f"if=pflash,readonly=on,format=raw,file={ovmf}/OVMF_CODE.4m.fd",
                 "-drive", f"if=pflash,format=raw,file={work}/vars.fd"]
    with boot(iso, work, None, args, prompt=b"Voryael Installer") as vm:
        vm.keys("i")
        wait(work, "Disks - read-only")
        vm.keys("ret", "ret")
        wait(work, "Disk overview")
        vm.keys("ret")
        wait(work, "Select disk")
        vm.enter("target01")
        wait(work, "System settings")
        vm.keys("ret")
        for username, password in [("alice","firsttestpassword"), ("blair","secondtestpassword")]:
            vm.enter(username)
            vm.enter(password)
            vm.enter(password)
            # Software Argon2id may take longer than the key-release delay.
            wait(work, "Create local account" if username=="alice" else "Confirm installation",
                 2 if username=="alice" else 1)
        vm.keys(*(f"shift-{c}" for c in "erase"), "ret")
        wait(work, "Installation complete", timeout=600)
        assert "voryael> " not in (work/"serial").read_text()
    subprocess.run(["sfdisk", "--verify", disk], check=True)
    with disk.open("rb") as file:
        file.seek(2048*512)
        record=file.read(512)
        for slot in (0, 1):
            file.seek((4096 + 32768*slot + 1)*512 + 128)
            inode=file.read(128)
            assert struct.unpack_from("<H", inode, 6)[0] == 0o700
            assert struct.unpack_from("<HH", inode, 24) == (1000+slot, 1000+slot)
    for slot,password in enumerate(("firsttestpassword","secondtestpassword")):
        base=slot*96
        derived=subprocess.check_output(["openssl","kdf","-binary","-keylen","32","-kdfopt",f"pass:{password}",
            "-kdfopt",f"hexsalt:{record[base+40:base+56].hex()}","-kdfopt","memcost:19456",
            "-kdfopt","iter:2","-kdfopt","lanes:1","ARGON2ID"])
        assert derived==record[base+56:base+88]
    assert record[40:56]!=record[136:152]
    with boot(None, work, None, args, boot_media=["-boot","c"], prompt=b"Voryael Login") as vm:
        vm.enter("alice")
        vm.enter("invalidpassword")
        wait(work, "Login denied")
        wait(work, "Voryael Login", 2)
        vm.enter("alice")
        vm.enter("firsttestpassword")
        wait(work, "voryael> ")
        vm.enter("touch private")
        vm.enter("put private protected")
        vm.enter("cat private")
        wait(work, "\nprotected\n")
        if apps:
            vm.enter("run sample")
            wait(work, "SDK v1: private process; grants denied")
            vm.launch("code")
            vm.keys(*"nebula", "ctrl-s", "esc")
            vm.enter("cat untitled.txt")
            wait(work, "\nnebula\n")
        vm.enter("lock")
        wait(work,"Session locked")
        locked_frame = vm.shot().tobytes()
        vm.keys("esc","alt-tab","f1")
        assert vm.shot().tobytes() == locked_frame
        vm.enter("blair")
        vm.enter("secondtestpassword")
        wait(work,"Session locked",2)
        vm.enter("alice")
        prompts=(work/"serial").read_text().count("voryael> ")
        vm.enter("firsttestpassword")
        wait(work,"voryael> ",prompts+1)
        vm.enter("cat private")
        wait(work,"\nprotected\n",2)
        vm.enter("logout")
        wait(work, "Voryael Login", 3)
        prompts = (work/"serial").read_text().count("voryael> ")
        vm.enter("blair")
        vm.enter("secondtestpassword")
        wait(work, "voryael> ", prompts + 1)
        vm.enter("cat private")
        wait(work, "cat: File not found")
        if apps:
            vm.enter("run sample")
            wait(work, "SDK v1: private process; grants denied", 2)
        vm.enter("browser")
        expect_page(vm, (25, 32, 51))
    print("PASS: offline install, disk-only boot, authentication, session reset and private profiles")
    if safe_graphics:
        # Select the shipped second menu entry on this test's private disk.
        # Retain exactly its cmdline and modules, including authentication.
        esp = f"{disk}@@{69632*512}"
        conf = subprocess.check_output(["mtype", "-i", esp, "::limine.conf"])
        entry = conf[conf.index(b"/Voryael (safe graphics)"):]
        safe = work / "safe.conf"
        safe.write_bytes(b"timeout: 0\n" + entry)
        subprocess.run(["mcopy", "-o", "-i", esp, safe, "::limine.conf"], check=True)
        with boot(None, work, None, [*args, "-device", "virtio-gpu-pci"], boot_media=["-boot","c"],
                  prompt=b"Voryael Login") as vm:
            vm.enter("alice")
            vm.enter("firsttestpassword")
            wait(work, "voryael> ")
            vm.enter("gpu on")
            wait(work, "safe graphics: firmware only")
            if apps:
                vm.enter("cat untitled.txt")
                wait(work, "\nnebula\n")
        print("PASS: installed safe entry authenticated and kept firmware scanout")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("iso", type=Path)
    parser.add_argument("--uefi", action="store_true")
    parser.add_argument("--safe-graphics", action="store_true")
    parser.add_argument("--apps", action="store_true", help="exercise the bundled SDK sample and Code")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        exercise(args.iso.resolve(), Path(work), args.uefi, args.safe_graphics, args.apps)
