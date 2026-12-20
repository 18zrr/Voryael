"""Verify v5 conversion, refused inputs and disk-only login on a migrated copy."""
import argparse
from pathlib import Path
import shutil
import subprocess
from unittest.mock import patch

import migrate_ext4
import system_update
from test_desktop_polish import boot
from test_installer import wait
from test_servo_desktop import expect_page


def exercise(source, template, work):
    work.mkdir(parents=True)
    original = system_update.digest(source)
    converted = work / "converted.img"
    migrate_ext4.migrate(source, template, converted)
    migrated = system_update.digest(converted)
    try:
        migrate_ext4.migrate(source, template, converted)
    except FileExistsError:
        pass
    else:
        raise AssertionError("replaced existing destination")

    fixture = work / "fixture.img"
    shutil.copyfile(source, fixture)
    output = work / "refused.img"

    def reject(expected):
        before = system_update.digest(fixture)
        try:
            migrate_ext4.migrate(fixture, template, output)
        except (ValueError, subprocess.CalledProcessError) as error:
            assert expected in str(error), error
        else:
            raise AssertionError("unexpected migration")
        assert not output.exists() and system_update.digest(fixture) == before

    with fixture.open("r+b", buffering=0) as f:
        f.seek(4029*512)
        f.write(b"VUPSYST1")
        reject("update/package state")
        f.seek(4029*512)
        f.write(bytes(8))
        f.seek(2048*512 + 104)
        f.write(bytes(96))
        reject("--check-unused-slot")
        # Generate the same unused slot as the v5 installer.
        empty = work / "pristine.img"
        subprocess.run(["cargo", "run", "--locked", "-p", "voryael-fs", "--example",
                        "data_image", "--", empty, "18"], check=True)
        with empty.open("rb") as src:
            src.seek(2 << 20)
            f.seek(36864*512)
            shutil.copyfileobj(src, f)
    single = work / "single.img"
    with patch.object(migrate_ext4.os, "link", side_effect=InterruptedError):
        try:
            migrate_ext4.migrate(fixture, template, single)
        except InterruptedError:
            pass
        else:
            raise AssertionError("missed publication interruption")
    assert not single.exists()
    migrate_ext4.migrate(fixture, template, single)
    system_update.layout(single)
    print("PASS: single user, collision, nonempty disabled slot, interruption, update-state refusal", flush=True)

    disk = work / "boot.img"
    shutil.copyfile(converted, disk)
    with boot(None, work, disk, ["-m", "1024", "-cpu", "max"], boot_media=["-boot", "c"],
              prompt=b"Voryael Login") as vm:
        vm.enter("alice")
        vm.enter("firsttestpassword")
        wait(work, "voryael> ", timeout=25)
        vm.enter("cat private")
        wait(work, "\nprotected\n")
        vm.enter("cat untitled.txt")
        wait(work, "\nnebula\n")
        vm.enter("cat /etc/accounts")
        wait(work, "cat: File not found")
        vm.enter("logout")
        wait(work, "Voryael Login", 2)
        prompts = (work / "serial").read_text().count("voryael> ")
        vm.enter("blair")
        vm.enter("secondtestpassword")
        wait(work, "voryael> ", prompts+1)
        vm.enter("cat private")
        wait(work, "cat: File not found", 2)
        vm.enter("fscheck --system")
        wait(work, "fscheck: Permission denied", timeout=10)
        vm.enter("browser")
        expect_page(vm, (25, 32, 51))
        vm.shot().save(work / "browser.png")
        vm.keys("meta_l-ret")
        vm.enter("logout")
        wait(work, "Voryael Login", 3)
    system_update.layout(disk)
    assert original == system_update.digest(source) and migrated == system_update.digest(converted)
    print("PASS: migrated login, original credentials and files, root isolation, Browser and clean logout")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("source", "template", "work"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    exercise(args.source, args.template, args.work)
