"""Verify installer target protection, interruption and opt-in USB state."""
import hashlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from test_desktop_polish import boot
from test_installer import wait
import system_update


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").digest()


def inspect_iso(source, work):
    """Extract the exact kernel/template pair; check sources against this checkout."""
    import pycdlib
    import tomllib
    import zipfile

    root = Path(__file__).resolve().parents[1]
    work.mkdir(parents=True)
    iso = pycdlib.PyCdlib()
    iso.open(source)
    try:
        for name in ("disk.img", "kernel.bin", "chromium-oobe.txt", "noctalia.txt",
                     "wallpapers.txt", "installer-source.zip"):
            with (work / name).open("xb") as out:
                iso.get_file_from_iso_fp(out, iso_path=f"/{name.upper()};1")
            print(name, digest(work / name).hex())
    finally:
        iso.close()
    notice = (root / "LICENSES/chromium-oobe.txt").read_bytes()
    assert (work / "chromium-oobe.txt").read_bytes() == notice
    noctalia = (root / "LICENSES/Noctalia-MIT.txt").read_bytes()
    assert (work / "noctalia.txt").read_bytes() == noctalia
    wallpapers = (root / "LICENSES/wallpapers.txt").read_bytes()
    assert (work / "wallpapers.txt").read_bytes() == wallpapers
    with zipfile.ZipFile(work / "installer-source.zip") as archive:
        assert archive.testzip() is None
        files = set(archive.namelist())
        assert {"installer/slint/compile_oobe.py", "installer/slint/COPYING",
                "kernel/src/setup/first_run.rs", "kernel/src/setup/deploy.rs",
                "userland/browser/port/libc/zenith-cross.ini", "tools/build_apps.py",
                "LICENSES/chromium-oobe.txt", "LICENSES/Noctalia-MIT.txt",
                "kernel/src/dock_icons.alpha", "gui/voryael-ui/src/dock/model.rs",
                "kernel/src/wifi/iwl/trans.rs","kernel/src/net/virtio.rs",
                "drivers/network/wlan/src/sta.rs","LICENSES/RustOS.md",
                "LICENSES/GPL-3.0.txt","LICENSES/RustOS-GPL-2.0.txt",
                "tools/test_network.py", "tools/test_network_bridge.py",
                "tools/test_network_policy.py", "tools/test_browser_failover.py",
                 "tools/test_installer.py", ".cargo/config.toml",
                  "kernel/src/scheduler.rs", "kernel/src/paging/buddy.rs", "kernel/src/paging/pool.rs",
                  "kernel/src/smp/work.rs",
                 "kernel/src/native/window.rs", "kernel/src/native/placement.rs", "kernel/src/crash/store.rs",
                  "kernel/src/pci/iommu.rs", "kernel/tests/core.rs", "tools/test_kernel_platform.py",
                   "kernel/tests/allocation.rs", "kernel/src/xhci/hub.rs", "kernel/src/native/foreground_io.rs",
                   "kernel/src/native/browser_io.rs", "kernel/src/fs/document.rs", "kernel/src/fs/lease.rs",
                   "kernel/src/native/completion/tickets.rs", "kernel/src/native/inherit/backing.rs",
                   "filesystem/storage/src/ext4/profile.rs", "kernel/src/wm/files/transfer.rs",
                  "LICENSES/triomphe.txt", "LICENSES/arrayvec.txt", "tools/test_pulsar.py",
                   "tools/make_installer_prefs.py", "tools/test_scene.py",
                    "kernel/src/native/scene.rs", "gui/voryael-ui/src/scene.rs",
                    "kernel/src/native/background.rs", "kernel/src/native/swap/index.rs",
                    "kernel/src/native/service_loan.rs", "kernel/src/native/epoll.rs",
                     "kernel/src/native/timerfd.rs", "tools/fixtures/kernel_blocking.c",
                     "kernel/src/bytes.rs", "kernel/src/native/select.rs", "tools/fixtures/kernel_select.h",
                      "tools/fixtures/kernel_compat.c", "tools/fixtures/kernel_sparse.c",
                      "tools/fixtures/kernel_preempt.c", "tools/fixtures/kernel_swap.c",
                      "tools/fixtures/kernel_timeout.c", "tools/fixtures/kernel_elf_timeout.c",
                    "tools/fixtures/ipc_pair.c", "tools/qemu_cpu.py",
                    "kernel/src/native/temporary.rs", "kernel/src/native/directories.rs",
                    "kernel/src/native/shared_file.rs", "kernel/src/wait.rs",
                   "tools/fixtures/kernel_epochs.h", "tools/fixtures/kernel_budget.c",
                   "tools/fixtures/kernel_temporary.c", "kernel/src/block/nvme_window.rs",
                  "tools/check_kernel.py", "tools/bench_kernel.py", "tools/fixtures/kernel_messages.c",
                   "tools/fixtures/kernel_timing.c", "tools/fixtures/kernel_deadline.c",
                 "update/src/lib.rs", "Cargo.lock"} <= files
        intel = {p for p in files if p.startswith("boot/firmware/iwlwifi-") and "-72." in p}
        assert len(intel)==5
        firmware = [archive.read(p) for p in intel]
        artwork = [archive.read(p) for p in files if p.startswith("kernel/src/wm/wallpapers/") and p.endswith(".jpg")]
        assert len(set(artwork)) == 6 and "LICENSES/wallpapers.txt" in files
        inputs = {str(p.relative_to(root)) for p in (root / "installer/slint/chromium").rglob("*")
                  if p.is_file()}
        assert inputs and inputs <= files
        locked = {f"crates/{p['name']}-{p['version']}.crate": p["checksum"]
                  for p in tomllib.loads(archive.read("Cargo.lock").decode())["package"]
                  if "checksum" in p}
        for path in files:
            if path.endswith(".crate"):
                assert hashlib.sha256(archive.read(path)).hexdigest() == locked[path], path
            elif path != "crates/INVENTORY.txt":
                assert archive.read(path) == (root / path).read_bytes(), path
        print(len(files), "entries;", len(files & locked.keys()), "crates;",
              len(inputs), "Chromium inputs;", sum(archive.read(p).count(b"\n") for p in inputs), "lines")
    disk = work / "disk.img"
    assert disk.stat().st_size == system_update.SIZE
    assert digest(disk).hex().encode() in (work / "kernel.bin").read_bytes()
    subprocess.run(["sfdisk", "--verify", disk], check=True)
    esp = work / "esp.fat"
    with disk.open("rb") as f, esp.open("xb") as out:
        f.seek(system_update.ESP)
        for _ in range((system_update.EXT4_ROOT - system_update.ESP) >> 20):
            out.write(f.read(1 << 20))
    subprocess.run(["fsck.fat", "-n", esp], check=True)
    assert subprocess.check_output(["mtype", "-i", esp, "::chromium-oobe.txt"]) == notice
    assert subprocess.check_output(["mtype", "-i", esp, "::noctalia.txt"]) == noctalia
    assert subprocess.check_output(["mtype", "-i", esp, "::wallpapers.txt"]) == wallpapers
    for name,src in (("rustos.txt","RustOS.md"),("GPL-3.0.txt","GPL-3.0.txt"),
                     ("RustOS-GPL-2.0.txt","RustOS-GPL-2.0.txt")):
        assert subprocess.check_output(["mtype","-i",esp,"::"+name])==(root/"LICENSES"/src).read_bytes()
    subprocess.run(["mcopy", "-i", esp, "::system.bin", work / "system.bin"], check=True)
    for name in ("system.bin","kernel.bin"):
        image=(work/name).read_bytes()
        assert all(blob in image for blob in firmware), name
        assert all(blob in image for blob in artwork), name
    print("system.bin", digest(work / "system.bin").hex())


def confirm(vm, work, mode="erase"):
    select_target(vm, work)
    vm.keys("ret", "ret", "ret")
    wait(work, "Confirm installation")
    vm.shot().save(work / "confirm.png")
    vm.keys(*(f"shift-{c}" for c in mode), "ret")


def select_target(vm, work):
    vm.keys("ret", "ret", "ret")
    wait(work, "Choose a disk", timeout=15)


def enroll(work, args):
    with boot(None, work, None, args, boot_media=["-boot","c"], prompt=b"Set up Voryael") as vm:
        vm.keys("ret")
        wait(work, "Create local account")
        vm.enter("tester")
        vm.enter("disposabletest")
        vm.enter("disposabletest")
        wait(work, "Computer name")
        vm.enter("test-box")
        wait(work, "Personalize")
        vm.keys("ret", "ret", "ret")
        wait(work, "voryael> ")
        vm.keys("meta_l-ret")
        vm.enter("logout")
        wait(work,"Voryael Login")
        shutil.copyfile(work/"serial",work/"first-run.log")


def recovery(work, disk, args, pending):
    """Reproduce the two publication boundaries on stopped private copies."""
    assert pending[:8] == b"VINITEXT"
    with disk.open("rb") as f:
        f.seek(2048 * 512)
        ready = f.read(512)
    assert ready[:8] == b"VROOTEXT" and pending[8:24] == ready[8:24]
    tx = (b"VENROLL1" + pending[8:56] + ready[24:56]).ljust(480, b"\0")
    tx += hashlib.sha256(tx).digest()
    for label, marker, intent, prompt in (
        ("ready-before-publication", pending, tx, b"Voryael Login"),
        ("torn-publication", ready[:3]+pending[3:], tx, b"Voryael Login"),
        ("unbound-ready", pending, bytes(512), b"Installation incomplete"),
        ("bad-locator", ready[:24]+bytes(488), bytes(512), b"Installation incomplete"),
    ):
        copy = work/(label+".img")
        shutil.copyfile(disk, copy)
        with copy.open("r+b") as f:
            f.seek(2048*512)
            f.write(marker)
            f.seek(4031*512)
            f.write(intent)
        devices = [str(arg).replace(str(disk),str(copy)) for arg in args]
        with boot(None,work,None,devices,boot_media=["-boot","c"],prompt=prompt):
            log = (work/"serial").read_text()
            assert "voryael> " not in log and "Set up Voryael" not in log
        with copy.open("rb") as f:
            f.seek(2048*512)
            assert f.read(512) == (ready if intent==tx else marker)
            f.seek(4031*512)
            assert f.read(512) == bytes(512)
        shutil.copyfile(work/"serial",work/(label+".log"))
    print("PASS: prepared and torn enrollment publication recover to login; unbound records refused")


def retry_guards(iso, work, kvm=False):
    """Verify that a receipt cannot authorize a different plan or overwrite new data."""
    work.mkdir(parents=True)
    disk = work / "expanded.img"
    with disk.open("xb") as f:
        f.truncate(256 << 20)
    args = ["-m", "1024", *(["-accel", "kvm", "-cpu", "host"] if kvm else ["-cpu", "max"])]
    with boot(iso, work, disk, args, prompt=b"Welcome to Voryael") as vm:
        confirm(vm, work)
        wait(work, "Copying offline payload")
        vm.keys("esc")
        wait(work, "Installation cancelled", timeout=15)
    with disk.open("rb") as f:
        f.seek(4032 * 512)
        assert f.read(8) == b"VCOPY001"
    shutil.copyfile(work / "serial", work / "cancel.log")
    before = digest(disk)
    with boot(iso, work, disk, args, prompt=b"Welcome to Voryael") as vm:
        confirm(vm, work, "fresh")
        wait(work, "Use the same confirmation.")
    assert digest(disk) == before
    shutil.copyfile(work / "serial", work / "different-policy.log")
    with boot(iso, work, disk, args, prompt=b"Welcome to Voryael") as vm:
        select_target(vm, work)
        vm.keys("ret", "3", "ret", "ret")  # Change from one to two profiles.
        wait(work, "Confirm installation")
        vm.keys(*(f"shift-{c}" for c in "erase"), "ret")
        wait(work, "Retry needs the original disk, media and partition sizes.")
    assert digest(disk) == before
    shutil.copyfile(work / "serial", work / "different-plan.log")
    # This sector is between the old and relocated ESP. It has no source
    # sector in Payload::sectors() and must still participate in the retry scan.
    with disk.open("r+b") as f:
        f.seek(64 << 20)
        assert f.read(512) == bytes(512)
        f.seek(64 << 20)
        f.write(b"new profile data")
    before = digest(disk)
    with boot(iso, work, disk, args, prompt=b"Welcome to Voryael") as vm:
        confirm(vm, work)
        wait(work, "New data in profile space. Retry refused.")
    assert digest(disk) == before
    print("PASS: cancelled copy, changed policy/plan and new data in expanded profile space refused without writes")


def fresh_guards(iso, work):
    """All targets are new regular files. Verify checked and unchecked sectors."""
    from bench_installer import check_install, counters, device_args
    work.mkdir(parents=True)
    disk = work / "guard.img"
    args = device_args(disk, "nvme")
    with disk.open("xb") as f:
        f.truncate(1 << 30)
        # A sparse-super backup at the start of profile group 3.
        f.seek((2 + 3 * 128) << 20)
        f.write(b"occupied")
        f.seek(64 << 20)
        f.write(b"outside")
    for mode in ("fresh", "erase"):
        with boot(iso, work, None, args, prompt=b"Welcome to Voryael") as vm:
            confirm(vm, work, mode)
            wait(work, "Disk contains data; nothing written", timeout=30)
            assert counters(vm)["wr_bytes"] == 0
        shutil.copyfile(work / "serial", work / f"{mode}-refused.log")
    with disk.open("r+b") as f:
        f.seek((2 + 3 * 128) << 20)
        f.write(bytes(8))
    with boot(iso, work, None, args, prompt=b"Welcome to Voryael") as vm:
        confirm(vm, work, "fresh")
        wait(work, "Copying offline payload", timeout=30)
        vm.hmp("sendkey esc 35")
        wait(work, "Installation cancelled", timeout=10)
        vm.shot().save(work / "cancelled.png")
    with disk.open("rb") as f:
        f.seek(4032 * 512)
        receipt = f.read(512)
        assert receipt[:8] == b"VCOPY001" and receipt[72:] == b"\1" + bytes(439)
    shutil.copyfile(work / "serial", work / "cancelled.log")
    other = [s.replace("target01", "different") for s in args]
    for mode, devices, label in (("erase", args, "policy"), ("fresh", other, "identity")):
        with boot(iso, work, None, devices, prompt=b"Welcome to Voryael") as vm:
            confirm(vm, work, mode)
            wait(work, "Use the same confirmation.", timeout=30)
            assert counters(vm)["wr_bytes"] == 0
        shutil.copyfile(work / "serial", work / f"changed-{label}.log")
    with boot(iso, work, None, args, prompt=b"Welcome to Voryael") as vm:
        confirm(vm, work, "fresh")
        wait(work, "Checking interrupted copy", timeout=30)
        wait(work, "Installation complete", timeout=60)
    check_install(disk, work)
    with disk.open("rb") as f:
        f.seek(64 << 20)
        assert f.read(7) == b"outside"
    print("PASS: backup-area refusal, full scan, cancellation, policy/identity rejection, retry, untouched free sector")


def verify(iso, work, kvm=False):
    profile = work/"usb.img"
    identifier = subprocess.check_output([sys.executable, Path(__file__).with_name("make_installer_prefs.py"), profile], text=True).strip()
    initial = profile.read_bytes()
    args = ["-m", "1024", *(["-accel", "kvm", "-cpu", "host"] if kvm else ["-cpu", "max"])]
    usb = ["-device","qemu-xhci,id=x", "-drive",f"if=none,id=p,file={profile},format=raw",
           "-device","usb-storage,bus=x.0,drive=p"]
    for readonly in (False,True):
        opts = usb.copy()
        if readonly:
            opts[3] += ",readonly=on"
        with boot(iso,work,None,args+opts,prompt=b"Welcome to Voryael") as vm:
            if not readonly:
                # Save non-default language and actual Colemak input.
                vm.keys("4","2","3","esc","5","6")
                vm.enter(identifier.translate(str.maketrans("def", "gke")))
            else:
                vm.keys("5","6")
                vm.enter(identifier)
            wait(work,"More options" if readonly else "USB preferences verified",2 if readonly else 1)
            if readonly:
                vm.keys("5")
                vm.enter(identifier)
                wait(work,"USB preferences verified")
        data=profile.read_bytes()
        assert data[:512]==initial[:512] and data[1024:]==initial[1024:]
        assert data[512:524]==b"VPREF001\x03\x00\xfc\xff" and data[524:1024]==bytes(500)
    print("PASS: named USB save/load, read-only refusal, only sanitized sector changed")
    disk=work/"dest.img"
    other=work/"other.img"
    for path in (disk,other):
        with path.open("xb") as file:
            file.truncate(192<<20)
            file.seek(10<<20)
            file.write(b"x")
    original=digest(other)
    devices=args+["-drive",f"if=none,id=d,file={disk},format=raw",
                  "-device","ide-hd,drive=d,bus=ide.0,unit=0,serial=target01",
                  "-drive",f"if=ide,index=1,file={other},format=raw"]
    no_entropy = devices.copy()
    no_entropy[no_entropy.index("-cpu") + 1] += ",-rdrand,-rdseed"
    with boot(iso,work,None,no_entropy,prompt=b"Welcome to Voryael") as vm:
        confirm(vm, work)
        wait(work,"Installation stopped")
        text = (work/"serial").read_text()
        assert "[install] hardware entropy unavailable (RDSEED or RDRAND required)" in text, text[-1500:]
        assert "Checking every sector" not in text
        assert re.search(r"\[install\] read=\d+ written=0 barriers=0 ", text)
        vm.shot().save(work / "no-entropy.png")
    assert digest(disk)==original==digest(other)
    shutil.copyfile(work / "serial", work / "no-entropy.log")
    (work / "no-entropy.sha256").write_text(f"{original.hex()}  dest.img\n{original.hex()}  other.img\n")
    print("PASS: missing hardware entropy refused volume creation before target writes", original.hex())
    with boot(iso,work,None,devices,prompt=b"Welcome to Voryael") as vm:
        confirm(vm,work)
        wait(work,"Installation stopped")
    assert digest(disk)==original==digest(other)
    with disk.open("r+b") as file:
        file.seek(10<<20)
        file.write(b"\0")
    with boot(iso,work,None,devices,prompt=b"Welcome to Voryael") as vm:
        confirm(vm,work)
        # A PIIX3 PIO copy under KVM can take over three minutes.
        # Use the same budget as the retry, but stop at the phase boundary.
        wait(work, "Verifying disk", timeout=600)
        vm.cmd("stop")
        interrupted = (work / "serial").read_text()
        assert "Preparing first ext4 profile" not in interrupted
        assert "Installation complete" not in interrupted
        shutil.copyfile(work / "serial", work / "interrupted.log")
    with boot(None,work,None,devices,boot_media=["-boot","c"],prompt=b"Installation incomplete"):
        assert "voryael> " not in (work/"serial").read_text()
    assert digest(other)==original
    print("PASS: nonblank refusal, unrelated disk unchanged, interruption before account publication denies login")
    with boot(iso,work,None,devices,prompt=b"Welcome to Voryael") as vm:
        confirm(vm,work)
        wait(work,"Checking interrupted copy")
        wait(work,"Installation complete",timeout=600)
    with boot(None,work,None,devices,boot_media=["-boot","c"],prompt=b"Set up Voryael") as vm:
        vm.keys("ret")
        vm.enter("unfinished")
        wait(work,"Create password")
        vm.cmd("stop")
    with disk.open("rb") as f:
        f.seek(2048*512)
        pending=f.read(512)
    enroll(work,devices)
    assert system_update.layout(disk) and digest(other)==original
    print("PASS: same-media copy retry, interrupted enrollment, first session and cold login")
    recovery(work,disk,devices,pending)
    retry_guards(iso, work / "retry-guards", kvm)


def corrupt_payload(source, work):
    """Change one byte of a private ESP copy; no target sector may be written."""
    import pycdlib
    work.mkdir(parents=True)
    iso = work/"corrupt.iso"
    shutil.copyfile(source, iso)
    image = pycdlib.PyCdlib()
    image.open(iso)
    start = image.get_record(iso_path="/DISK.IMG;1").extent_location() * 2048
    image.close()
    at = start + (48 << 20)
    with iso.open("r+b") as f:
        f.seek(at)
        changed = f.read(1)[0] ^ 1
        f.seek(at)
        f.write(bytes([changed]))
    disk = work/"target.img"
    with disk.open("xb") as f:
        f.truncate(192 << 20)
    initial = digest(disk)
    with boot(iso,work,disk,["-m","1024","-cpu","max"],prompt=b"Welcome to Voryael") as vm:
        confirm(vm,work)
        wait(work,"Installation media checksum mismatch", timeout=30)
        vm.shot().save(work/"checksum.png")
    assert digest(disk) == initial
    print("PASS: corrupted ESP payload refused, target hash unchanged")


def last_group_restart(disk, work, kvm):
    """Force an ATA write above LBA 0xffffff on a private max-size copy."""
    work.mkdir()
    start, length = system_update.profile_ranges(disk.stat().st_size, False)[0]
    profile, copy = work / "profile.ext4", work / "copy.img"
    with disk.open("rb") as src:
        system_update.copy_profile(src, start, length, profile)
    # Reserve all but 64 MiB (less metadata) using unwritten extents. Keep
    # this root-owned test file outside the account's /profile namespace.
    reserve_blocks = (length - (64 << 20)) // 4096
    for command in ["write /dev/null reserve", f"fallocate reserve 0 {reserve_blocks - 1}"]:
        subprocess.run(["debugfs", "-w", "-R", command, profile], check=True)
    subprocess.run(["e2fsck", "-fn", profile], check=True)
    with disk.open("rb") as src, copy.open("xb") as dst, profile.open("rb") as volume:
        dst.write(src.read(start))
        for offset in range(0, length, 1 << 20):
            data = volume.read(1 << 20)
            assert len(data) == 1 << 20
            if data.count(0) != len(data):
                dst.seek(start + offset)
                dst.write(data)
        src.seek(start + length)
        dst.seek(start + length)
        shutil.copyfileobj(src, dst)
    args = ["-m", "1024", *(["-accel", "kvm", "-cpu", "host"] if kvm else ["-cpu", "max"])]
    for phase in ("write", "restart"):
        with boot(None, work, copy, args, boot_media=["-boot", "c"], prompt=b"Voryael Login") as vm:
            vm.enter("tester")
            vm.enter("disposabletest")
            wait(work, "voryael> ")
            vm.keys("meta_l-ret")
            if phase == "write":
                vm.enter("touch upper")
                vm.enter("put upper lastgroup")
            vm.enter("cat upper")
            wait(work, "\nlastgroup\n")
            vm.enter("fscheck /")
            wait(work, "ext4 checked: verify: 0 errors, 0 warnings")
            vm.enter("logout")
            wait(work, "Voryael Login", 2)
        shutil.copyfile(work / "serial", work / f"{phase}.log")
    with copy.open("rb") as src:
        system_update.copy_profile(src, start, length, profile)
    subprocess.run(["e2fsck", "-fn", profile], check=True)
    block = int(subprocess.check_output(["debugfs", "-R", "bmap /profile/upper 0", profile]))
    assert block // 32768 == (length - 1) // (128 << 20)
    assert subprocess.check_output(["debugfs", "-R", "cat /profile/upper", profile]) == b"lastgroup"
    print("PASS: cold boot readback in final group, block", block, "disk LBA", start // 512 + 8 * block)


def capacity(iso, work, size, kvm):
    """Use QEMU's default serial. A marker past the old template must block every write."""
    work.mkdir(parents=True)
    disk = work / "target.img"
    with disk.open("xb") as f:
        f.truncate(size << 20)
    args = ["-m", "1024", *(["-accel", "kvm", "-cpu", "host"] if kvm else ["-cpu", "max"]),
            "-drive", f"file={disk},id=dest,format=raw,if=ide,index=0"]
    from bench_installer import counters
    if not system_update.SIZE <= size << 20 <= system_update.MAX_SIZE:
        with boot(iso, work, None, args, prompt=b"Welcome to Voryael") as vm:
            select_target(vm, work)
            vm.shot().save(work / "refused.png")
            vm.keys("ret")
            wait(work, "Choose a disk", 2, timeout=10)
            vm.keys("2")
            wait(work, "Choose a disk", 3, timeout=10)
            vm.keys("esc")
            wait(work, "NetworkScreen", 2, timeout=10)
            log = (work / "serial").read_text()
            assert "Storage layout" not in log and "Installation stopped" not in log
            assert counters(vm)["wr_bytes"] == 0
        print("PASS: disallowed size refused without writes", size)
        return
    # ERASE keeps a full disk preflight; provisioning reuses that check.
    scan_timeout = 900 + size // 8
    with disk.open("r+b") as f:
        f.seek(-1, 2)
        f.write(b"x")
    with boot(iso, work, None, args, prompt=b"Welcome to Voryael") as vm:
        select_target(vm, work)
        vm.keys("ret")
        wait(work, "Choose a disk",2)
        assert "Copying offline payload" not in (work / "serial").read_text()
        assert counters(vm)["wr_bytes"] == 0
        shutil.copyfile(work / "serial", work / "nonblank.log")
    print("PASS: final byte nonzero, disk unchanged", size, flush=True)
    with disk.open("r+b") as f:
        f.seek(-1, 2)
        assert f.read(1) == b"x"
        f.seek(-1, 2)
        f.write(b"\0")
    with boot(iso, work, None, args, prompt=b"Welcome to Voryael") as vm:
        start = time.monotonic()
        confirm(vm, work, "fresh" if size > 51200 else "erase")
        wait(work, "Preparing first ext4 profile", timeout=scan_timeout)
        vm.shot().save(work / "progress.png")
        wait(work, "Installation complete", timeout=scan_timeout)
        shutil.copyfile(work / "serial", work / "installer.log")
        print("Single-user setup including input, seconds:", round(time.monotonic()-start, 3), flush=True)
    subprocess.run(["sfdisk", "--verify", disk], check=True)
    enroll(work,args)
    if size <= 51200:
        assert system_update.layout(disk)
    with boot(None, work, None, args, boot_media=["-boot", "c"], prompt=b"Voryael Login") as vm:
        vm.enter("tester")
        vm.enter("disposabletest")
        wait(work, "voryael> ")
        vm.keys("meta_l-ret")
        vm.enter("fsinfo /")
        wait(work, f"{(size-176)*256} blocks x 4096 bytes")
        vm.enter("touch capacity")
        vm.enter("put capacity persisted")
        vm.enter("fscheck /")
        wait(work, "ext4 checked: verify: 0 errors, 0 warnings")
        vm.enter("logout")
        wait(work, "Voryael Login", 2)
        prompts = (work / "serial").read_text().count("voryael> ")
        vm.enter("tester")
        vm.enter("disposabletest")
        wait(work, "voryael> ", prompts + 1)
        vm.keys("meta_l-ret")
        vm.enter("cat capacity")
        wait(work, "\npersisted\n")
        vm.enter("logout")
        wait(work, "Voryael Login", 3)
    if size <= 51200:
        assert system_update.layout(disk)
    else:
        # Full update fingerprints deliberately read all bytes. Use sparse
        # extraction instead for the capacity gate on very large disks.
        from test_ext4_installer import inspect
        with disk.open("rb") as f:
            f.seek(2048 * 512)
            record = system_update.read_root(f, f.read(512), work / "capacity-root.ext4")
            inspect(f, work, record, 0, "capacity")
    print("PASS: single-user capacity, GPT, login, persistence, offline checks", size)
    if disk.stat().st_size == 50 << 30:
        last_group_restart(disk, work / "high", kvm)


if __name__=="__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("--disk-mib", type=int)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--kvm", action="store_true")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--corrupt-payload", action="store_true")
    mode.add_argument("--fresh-guards", action="store_true", help="KVM/NVMe quick-check and retry safety")
    mode.add_argument("--inspect", action="store_true", help="check the ISO against this checkout and extract paired inputs")
    args = parser.parse_args()
    if args.inspect:
        if not args.work or args.disk_mib is not None:
            parser.error("use --work NEW_DIRECTORY with --inspect")
        inspect_iso(args.iso.resolve(), args.work.resolve())
    elif args.fresh_guards:
        if not args.work or args.disk_mib is not None:
            parser.error("use --work NEW_DIRECTORY with --fresh-guards")
        fresh_guards(args.iso.resolve(), args.work.resolve())
    elif args.corrupt_payload:
        if not args.work or args.disk_mib is not None:
            parser.error("use --work NEW_DIRECTORY with --corrupt-payload")
        corrupt_payload(args.iso.resolve(), args.work.resolve())
    elif args.disk_mib is not None:
        largest_test = (system_update.MAX_SIZE >> 20) + 1
        if not args.work or not 1 <= args.disk_mib <= largest_test:
            parser.error(f"use --work NEW_DIRECTORY and a size from 1 through {largest_test} MiB")
        capacity(args.iso.resolve(), args.work.resolve(), args.disk_mib, args.kvm)
    elif args.work:
        work = args.work.resolve()
        work.mkdir(parents=True)
        verify(args.iso.resolve(), work, args.kvm)
    else:
        with tempfile.TemporaryDirectory() as work:
            verify(args.iso.resolve(), Path(work), args.kvm)
