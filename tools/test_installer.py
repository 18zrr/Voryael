"""Exercise the actual installer, then boot the resulting disk without the ISO."""
import argparse
import shutil
import struct
import subprocess
import tempfile
import time
from pathlib import Path
import system_update
from test_desktop_polish import boot, scsi_cd
from test_servo_desktop import expect_page

# Exercise both inclusive limits on disposable installer fixtures.
FIRST_PASSWORD = "firsttestpass123"
SECOND_PASSWORD = "abcd"


def wait(work, text, count=1, timeout=180):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        log = (work / "serial").read_text(errors="replace")
        if log.count(text) >= count:
            return
        if "KERNEL PANIC" in log:
            break
        if text == "Installation complete" and "Installation stopped" in log:
            break
        if text == "voryael> " and "Installation incomplete" in log:
            break
        time.sleep(.15)
    raise AssertionError(log[-2000:])


def exercise(iso, work, uefi, safe_graphics=False, apps=False, *, qualification_disk=None,
             require_ext4=False, disk_bytes=192 << 20, nvme=False, manual=None, sata=False,
             kvm=False):
    disk = work / "blank.img"
    with disk.open("xb") as file:
        file.truncate(disk_bytes)
    args = ["-m", "1024", "-cpu", "max", "-drive",
            f"file={disk},id=dest,format=raw,if=none", "-device", "ide-hd,drive=dest,bus=ide.0,unit=0,serial=target01"]
    if nvme:
        args[-1] = "nvme,drive=dest,serial=target01"
    if sata:
        args[-1:] = ["ich9-ahci,id=sata", "-device", "ide-hd,drive=dest,bus=sata.0,serial=target01"]
    if kvm:
        args[2:4] = ["-accel", "kvm", "-cpu", "host"]
    if uefi:
        ovmf = Path("/usr/share/edk2/x64")
        shutil.copyfile(ovmf / "OVMF_VARS.4m.fd", work / "vars.fd")
        args += ["-drive", f"if=pflash,readonly=on,format=raw,file={ovmf}/OVMF_CODE.4m.fd",
                 "-drive", f"if=pflash,format=raw,file={work}/vars.fd"]
    media = scsi_cd(iso) if uefi and kvm else None
    prompt = b"Welcome to Voryael"
    if qualification_disk:
        if uefi:
            prompt = b"starting Boot"
        media = ["-drive", f"file={qualification_disk},if=none,id=setup,format=raw,snapshot=on",
                 "-device", "virtio-blk-pci,drive=setup,bootindex=1" if uefi else
                 "ide-hd,drive=setup,bus=ide.0,unit=1,bootindex=1"]
    with boot(iso, work, None, args, prompt=prompt, boot_media=media, boot_timeout=150) as vm:
        if qualification_disk and uefi:
            try:
                wait(work, "Welcome to Voryael")
            except AssertionError:
                vm.shot().save(work / "boot-error.png")
                raise
        for title in ("Make it yours", "NetworkScreen", "Choose a disk", "Storage layout"):
            vm.keys("ret")
            try:
                wait(work, title, timeout=15)
            except AssertionError:
                vm.shot().save(work / "selection-failure.png")
                raise
        if manual is not None:
            vm.keys("4")
            wait(work, "Second profile")
            vm.enter(str(manual))
        else:
            vm.keys("3")
        wait(work, "Storage layout", 2)
        vm.shot().save(work / "layout.png")
        vm.keys("ret", "ret")
        wait(work, "Confirm installation")
        vm.shot().save(work / "confirm.png")
        start = time.monotonic()
        vm.keys(*(f"shift-{c}" for c in "erase"), "ret")
        wait(work, "Installation complete", timeout=600 + disk_bytes // (4 << 20))
        print("Installation seconds:", round(time.monotonic()-start, 3), flush=True)
        shutil.copyfile(work / "serial", work / "setup.log")
        assert "voryael> " not in (work/"serial").read_text()
        assert "Create local account" not in (work/"serial").read_text()
    subprocess.run(["sfdisk", "--verify", disk], check=True)
    esp = system_update.ESP + system_update.extra_bytes(disk_bytes)
    menu = subprocess.check_output(["mtype", "-i", f"{disk}@@{esp}", "::limine.conf"])
    route = b"nvme@00:03.0/1" if nvme else b"ahci@00:03.0/0" if sata else b"ata"
    entries = [line.split() for line in menu.splitlines() if line.strip().startswith(b"cmdline:")]
    assert len(entries) == 2 and b"safe" in entries[1]
    assert all([arg for arg in line if arg.startswith(b"disk=")] == [b"disk="+route] for line in entries)
    (work / "installed.conf").write_bytes(menu)
    with disk.open("rb") as f:
        f.seek(2048*512)
        assert f.read(8) == b"VINITEXT"
    with boot(None, work, None, args, boot_media=["-boot","c"], prompt=b"Set up Voryael", boot_timeout=150) as vm:
        vm.shot().save(work / "first-run.png")
        vm.keys("ret")
        wait(work, "Create local account")
        for username, password in [("alice", FIRST_PASSWORD), ("blair", SECOND_PASSWORD)]:
            vm.enter(username)
            if username == "alice" and require_ext4:
                wait(work, "Create password")
                vm.enter("abc")
                wait(work, "Create password", 2, timeout=10)
                vm.enter(password + "x")
                wait(work, "Create password", 3, timeout=10)
                vm.shot().save(work / "password-length.png")
                assert "Confirm password" not in (work / "serial").read_text()
                vm.enter(password)
                vm.enter("different")
                wait(work, "Create password", 4, timeout=10)
                assert (work / "serial").read_text().count("Confirm password") == 1
            vm.enter(password)
            vm.enter(password)
            # Software Argon2id may take longer than the key-release delay.
            wait(work, "Second account" if username=="alice" else "Computer name")
        vm.enter("pulsar-test")
        wait(work,"Personalize")
        vm.shot().save(work/"personalize.png")
        vm.keys("2","3","ret")
        wait(work,"Privacy")
        # Automatic Ethernet defaults on even on an offline installation.
        vm.keys("2","2","ret","ret")
        wait(work,"voryael> ")
        vm.shot().save(work / "desktop.png")
        vm.enter("hostname")
        wait(work,"\npulsar-test\n")
        vm.enter("logout")
        wait(work,"Voryael Login")
        assert (work/"serial").read_text().count("Set up Voryael")==1
        shutil.copyfile(work / "serial", work / "first-run.log")
    with disk.open("rb") as file:
        file.seek(2048*512)
        record=file.read(512)
        ext4 = record[:8] == b"VROOTEXT"
        if qualification_disk or require_ext4:
            assert ext4, "expected the ext4 system locator"
        if ext4:
            locator = record
            record = system_update.read_root(file, locator, work / "initial-root.ext4")
            assert record[289:292] == bytes([1,1,0])
            if manual is not None:
                assert system_update.bound_ranges(disk_bytes, record)[1][1] == manual << 20
            log = subprocess.check_output(["debugfs","-R","cat /var/install.log",work/"initial-root.ext4"])
            assert b"Verified GPT" in log and FIRST_PASSWORD.encode() not in log
        else:
            assert record[:8] == b"VACCOUNT", "unrecognized account format"
        for slot in (0, 1):
            if ext4:
                from test_ext4_installer import inspect
                inspect(file, work, record, slot, "initial")
                continue
            file.seek((4096 + 32768*slot + 1)*512 + 128)
            inode=file.read(128)
            assert struct.unpack_from("<H", inode, 6)[0] == 0o700
            assert struct.unpack_from("<HH", inode, 24) == (1000+slot, 1000+slot)
    for slot,password in enumerate((FIRST_PASSWORD, SECOND_PASSWORD)):
        base=slot*96
        derived=subprocess.check_output(["openssl","kdf","-binary","-keylen","32","-kdfopt",f"pass:{password}",
            "-kdfopt",f"hexsalt:{record[base+40:base+56].hex()}","-kdfopt","memcost:19456",
            "-kdfopt","iter:2","-kdfopt","lanes:1","ARGON2ID"])
        assert derived==record[base+56:base+88]
    assert record[40:56]!=record[136:152]
    exercise_installed(work, args, safe_graphics, apps, ext4, record)


def exercise_installed(work, args, safe_graphics, apps, ext4, record):
    disk = work / "blank.img"
    with boot(None, work, None, args, boot_media=["-boot","c"], prompt=b"Voryael Login", boot_timeout=150) as vm:
        vm.enter("alice")
        vm.enter("invalidpassword")
        wait(work, "Login denied")
        wait(work, "Voryael Login", 2)
        vm.enter("alice")
        vm.enter(FIRST_PASSWORD)
        wait(work, "voryael> ")
        if ext4:
            vm.enter("fsinfo /")
            wait(work, "journal inode 8")
            vm.enter("fscheck /")
            wait(work, "ext4 checked: verify: 0 errors, 0 warnings")
            vm.enter("fsinfo --system")
            wait(work, "VoryaelRoot")
            vm.enter("fscheck --system")
            wait(work, "ext4 checked: verify: 0 errors, 0 warnings", 2)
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
        vm.enter(SECOND_PASSWORD)
        wait(work,"Session locked",2)
        vm.enter("alice")
        prompts=(work/"serial").read_text().count("voryael> ")
        vm.enter(FIRST_PASSWORD)
        wait(work,"voryael> ",prompts+1)
        vm.enter("cat private")
        wait(work,"\nprotected\n",2)
        vm.enter("logout")
        wait(work, "Voryael Login", 3)
        prompts = (work/"serial").read_text().count("voryael> ")
        vm.enter("blair")
        vm.enter(SECOND_PASSWORD)
        wait(work, "voryael> ", prompts + 1)
        vm.enter("cat private")
        wait(work, "cat: File not found")
        if apps:
            vm.enter("run sample")
            wait(work, "SDK v1: private process; grants denied", 2)
        vm.enter("browser")
        expect_page(vm, (25, 32, 51))
        if ext4:
            vm.shot().save(work / "browser.png")
            vm.keys("meta_l-ret")
            vm.enter("logout")
            wait(work, "Voryael Login", 4)
            shutil.copyfile(work / "serial", work / "accounts.log")
    if ext4:
        from test_ext4_installer import inspect
        with disk.open("rb") as file:
            file.seek(2048*512)
            locator = file.read(512)
            assert system_update.read_root(file, locator, work / "logout-root.ext4") == record
            for slot in (0, 1):
                inspect(file, work, record, slot, "logout", apps=apps)
    print("PASS: offline install, disk-only boot, authentication, session reset and private profiles")
    if safe_graphics:
        # Select the shipped second menu entry on this test's private disk.
        # Retain exactly its cmdline and modules, including authentication.
        # Only whole MiB shift the ESP, even on a decimal-GB disk.
        esp = f"{disk}@@{system_update.ESP + system_update.extra_bytes(disk.stat().st_size)}"
        conf = subprocess.check_output(["mtype", "-i", esp, "::limine.conf"])
        entry = conf[conf.index(b"/Voryael (safe graphics)"):]
        safe = work / "safe.conf"
        safe.write_bytes(b"timeout: 0\n" + entry)
        subprocess.run(["mcopy", "-o", "-i", esp, safe, "::limine.conf"], check=True)
        with boot(None, work, None, [*args, "-device", "virtio-gpu-pci"], boot_media=["-boot","c"],
                  prompt=b"Voryael Login", boot_timeout=150) as vm:
            vm.enter("alice")
            vm.enter(FIRST_PASSWORD)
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
    storage = parser.add_mutually_exclusive_group()
    storage.add_argument("--nvme", action="store_true")
    storage.add_argument("--sata", action="store_true")
    parser.add_argument("--kvm", action="store_true")
    parser.add_argument("--manual", type=int, help="size of second profile in MiB on a disposable 256 MiB disk")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        exercise(args.iso.resolve(), Path(work), args.uefi, args.safe_graphics, args.apps,
                 nvme=args.nvme, sata=args.sata, manual=args.manual, kvm=args.kvm,
                 disk_bytes=(256 if args.manual else 192)<<20)
