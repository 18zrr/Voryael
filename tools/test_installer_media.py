"""Verify installer target protection, interruption and opt-in USB state."""
import hashlib
import subprocess
import sys
import tempfile
from pathlib import Path
from test_desktop_polish import boot
from test_installer import wait


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").digest()


def confirm(vm, work):
    select_target(vm, work)
    vm.enter("tester")
    vm.enter("disposabletest")
    vm.enter("disposabletest")
    wait(work, "Create local account", 2)
    vm.keys("ret")
    wait(work, "Confirm installation")
    vm.keys(*(f"shift-{c}" for c in "erase"), "ret")


def select_target(vm, work):
    vm.keys("ret")
    wait(work, "Disk overview")
    vm.keys("ret")
    wait(work, "Select disk")
    vm.enter("target01")
    wait(work, "System settings")
    vm.keys("ret")


def verify(iso, work):
    profile = work/"usb.img"
    identifier = subprocess.check_output([sys.executable, Path(__file__).with_name("make_installer_prefs.py"), profile], text=True).strip()
    initial = profile.read_bytes()
    args = ["-m","1024","-cpu","max"]
    usb = ["-device","qemu-xhci,id=x", "-drive",f"if=none,id=p,file={profile},format=raw",
           "-device","usb-storage,bus=x.0,drive=p"]
    for readonly in (False,True):
        opts = usb.copy()
        if readonly:
            opts[3] += ",readonly=on"
        with boot(iso,work,None,args+opts,prompt=b"Voryael Installer") as vm:
            if not readonly:
                # Save non-default language and actual Colemak input, plus
                # one harmless inspection event. Map the ID's physical keys.
                vm.keys("i", "ret", "e", "k")
                vm.keys("d")  # Colemak S
                vm.enter(identifier.translate(str.maketrans("def", "gke")))
            else:
                vm.keys("s")
                vm.enter(identifier)
            wait(work,"USB preferences unavailable" if readonly else "USB preferences verified")
            if readonly:
                vm.keys("ret","l")
                vm.enter(identifier)
                wait(work,"USB preferences verified")
        data=profile.read_bytes()
        assert data[:512]==initial[:512] and data[1024:]==initial[1024:]
        assert data[512:524]==b"VPREF001\x03\x01\xfc\xfe" and data[524:1024]==bytes(500)
    print("PASS: named USB save/load, read-only refusal, only sanitized sector changed")
    disk=work/"dest.img"
    other=work/"other.img"
    for path in (disk,other):
        with path.open("xb") as file:
            file.truncate(192<<20)
            file.seek(-1,2)
            file.write(b"x")
    original=digest(other)
    devices=args+["-drive",f"if=none,id=d,file={disk},format=raw",
                  "-device","ide-hd,drive=d,bus=ide.0,unit=0,serial=target01",
                  "-drive",f"if=ide,index=1,file={other},format=raw"]
    no_entropy = devices.copy()
    no_entropy[no_entropy.index("max")] = "max,-rdrand"
    with boot(iso,work,None,no_entropy,prompt=b"Voryael Installer") as vm:
        select_target(vm, work)
        vm.enter("tester")
        vm.enter("disposabletest")
        vm.enter("disposabletest")
        wait(work,"Installation stopped")
        assert "Confirm installation" not in (work/"serial").read_text()
    assert digest(disk)==original==digest(other)
    print("PASS: missing hardware entropy refused account creation before target writes")
    with boot(iso,work,None,devices,prompt=b"Voryael Installer") as vm:
        confirm(vm,work)
        wait(work,"Installation stopped")
    assert digest(disk)==original==digest(other)
    with disk.open("r+b") as file:
        file.seek(-1,2)
        file.write(b"\0")
    with boot(iso,work,None,devices,prompt=b"Voryael Installer") as vm:
        confirm(vm,work)
        wait(work,"Verifying disk")
        vm.cmd("stop")
    with boot(None,work,None,devices,boot_media=["-boot","c"],prompt=b"Installation incomplete"):
        assert "voryael> " not in (work/"serial").read_text()
    assert digest(other)==original
    print("PASS: nonblank refusal, unrelated disk unchanged, interruption before account publication denies login")


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as work:
        verify(Path(sys.argv[1]).resolve(), Path(work))
