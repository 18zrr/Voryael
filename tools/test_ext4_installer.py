"""Disk-only ext4 qualification using a private copy of a Pulsar installer template."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import sys
import system_update


def inspect(file, work, record, slot, stage, *, apps=False):
    uid = 1000 + slot
    assert record[:8] == b"VACCEXT4"
    uuid = record[208+16*slot:224+16*slot]
    assert uuid != bytes(16) and record[208:224] != record[224:240]
    start, size = system_update.bound_ranges(Path(file.name).stat().st_size, record)[slot]
    image = work / f"{stage}-{uid}.ext4"
    sb = system_update.copy_profile(file, start, size, image)
    assert sb[104:120] == uuid and system_update.valid_header(sb, size)
    with image.with_suffix(".log").open("wb") as log:
        log.write(system_update.check_ext4(image))
        log.flush()
        subprocess.run(["dumpe2fs", "-h", image], check=True, stdout=log, stderr=subprocess.STDOUT)
        def debug(cmd):
            return subprocess.check_output(["debugfs", "-R", cmd, image], text=True, stderr=log)
        stat = debug("stat /profile")
        assert re.search(fr"User:\s+{uid}\s+Group:\s+{uid}", stat) and "Mode:  0700" in stat
        if stage == "logout":
            if slot == 0:
                assert debug("cat /profile/private") == "protected"
                if apps:
                    assert debug("cat /profile/untitled.txt") == "nebula"
            else:
                assert "private" not in debug("ls /profile")
                assert "browser.sqlite" in debug("ls /profile/BrowserData")


def prepare(work, template, installer, system, limine):
    work.mkdir(parents=True)
    for path in (template, installer, system):
        if not path.is_file() or path.is_symlink():
            raise ValueError(f"expected regular test file: {path}")
    if template.stat().st_size != 192 << 20:
        raise ValueError("expected a disposable Pulsar installer template")
    payload = work / "disk.img"
    with template.open("rb") as f:
        f.seek(2048*512)
        assert f.read(512) == bytes(512), "use the template, not an installed account disk"
    # A regenerated GPT or ESP would no longer match the kernel's media hash.
    # Use the exact paired installer, disk.img and system.bin from the ISO.
    if subprocess.check_output(["mtype", "-i", f"{template}@@35651584", "::system.bin"]) != system.read_bytes():
        raise ValueError("system.bin must match the verified installation template")
    with template.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest().encode() not in installer.read_bytes():
            raise ValueError("installer kernel does not bind this disk template")
    shutil.copyfile(template, payload)
    media = work / "setup.img"
    with media.open("xb") as f:
        f.truncate(256 << 20)
    subprocess.run(["sfdisk", "--no-reread", media], check=True, text=True,
                   input="label: gpt\nfirst-lba: 34\n\nstart=34,size=2014,type=21686148-6449-6E6F-744E-656564454649\n"
                   "start=2048,size=520192,type=uefi\n")
    esp = f"{media}@@1048576"
    subprocess.run(["mformat", "-i", esp, "-F", "-T", "520192", "::"], check=True)
    subprocess.run(["mmd", "-i", esp, "::EFI", "::EFI/BOOT"], check=True)
    config = work / "limine.conf"
    config.write_text("timeout: 0\n/Voryael Installer\n    protocol: limine\n"
                      "    kernel_path: boot():/kernel.bin\n    cmdline: installer\n"
                      "    module_path: boot():/disk.img\n    resolution: 1280x720x32\n")
    for src, name in [(limine/"BOOTX64.EFI", "EFI/BOOT/BOOTX64.EFI"),
                      (limine/"limine-bios.sys", "limine-bios.sys"), (config, "limine.conf"),
                      (installer, "kernel.bin"), (payload, "disk.img")]:
        subprocess.run(["mcopy", "-i", esp, src, "::"+name], check=True)
    subprocess.run(["limine", "bios-install", media, "1"], check=True)
    return media


def wrong_uuid(work):
    """The root selector cannot be redirected to a private profile."""
    from test_desktop_polish import boot
    case = work / "wrong-uuid"
    case.mkdir()
    disk = case / "copy.img"
    shutil.copyfile(work / "blank.img", disk)
    with disk.open("r+b") as f:
        f.seek(4096 * 512 + 1128)
        first = f.read(16)
        f.seek(2048 * 512 + 8)
        f.write(first)
    try:
        system_update.layout(disk)
    except ValueError as e:
        assert "system identity" in str(e)
    else:
        raise AssertionError("updater accepted transposed UUIDs")
    def digest():
        with disk.open("rb") as f:
            return hashlib.file_digest(f, "sha256").digest()
    before = digest()
    with boot(None, case, disk, ["-m", "1024", "-cpu", "max"], boot_media=["-boot", "c"],
              prompt=b"Installation incomplete"):
        assert b"Voryael Login" not in (case / "serial").read_bytes()
    assert digest() == before
    print("PASS: substituted root UUID refused before login and staging, disk unchanged")


def repair_copy(work):
    """Damage a counter only in a copy of the clean 192 MiB QA installation."""
    import repair_ext4
    src = work / "blank.img"
    assert src.is_file() and not src.is_symlink() and src.stat().st_size == system_update.SIZE
    case = work / "repair"
    case.mkdir(mode=0o700)
    damaged, output, tree = (case / n for n in ("damaged.img", "recovered.img", "owner.ext4"))
    original = system_update.digest(src)
    shutil.copyfile(src, damaged)
    with damaged.open("r+b") as disk:
        system_update.copy_profile(disk, 2 << 20, 16 << 20, tree)
        subprocess.run(["debugfs", "-w", "-R", "ssv free_blocks_count 1111", tree], check=True)
        disk.seek(2 << 20)
        disk.write(tree.read_bytes())
    fingerprint = system_update.digest(damaged)
    assert fingerprint != original
    try:
        system_update.layout(damaged)
    except (ValueError, subprocess.CalledProcessError):
        pass
    else:
        raise AssertionError("updater accepted an inconsistent allocation counter")
    repair_ext4.repair(damaged, output)
    assert system_update.digest(damaged) == fingerprint and system_update.digest(src) == original
    with output.open("rb") as disk:
        system_update.copy_profile(disk, 2 << 20, 16 << 20, tree)
    assert subprocess.check_output(["debugfs", "-R", "cat /profile/private", tree]) == b"protected"
    recovered = system_update.digest(output)
    try:
        repair_ext4.repair(damaged, output)
    except FileExistsError:
        pass
    else:
        raise AssertionError("existing repair destination replaced")
    assert system_update.digest(output) == recovered
    print("PASS: inconsistent counters refused, checked repair on a new copy, source and data preserved")


if __name__ == "__main__":
    import test_installer
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("work", "template", "installer", "system", "limine"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--uefi", action="store_true")
    args = parser.parse_args()
    media = prepare(args.work, args.template, args.installer, args.system, args.limine)
    test_installer.exercise(None, args.work, args.uefi, safe_graphics=args.uefi, apps=True,
                            qualification_disk=media)
    actual = subprocess.check_output(["mtype", "-i", f"{args.work / 'blank.img'}@@35651584", "::system.bin"])
    assert actual == args.system.read_bytes(), "installed kernel mismatched the qualification build"
    print("Installed kernel SHA256:", hashlib.sha256(actual).hexdigest())
    if not args.uefi:
        wrong_uuid(args.work)
        repair_copy(args.work)
