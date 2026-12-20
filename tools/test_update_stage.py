"""Migrate a copy of the previous test_installer.py two-account fixture. All writes are private."""

import argparse
import hashlib
import http.server
import json
import os
import shutil
import signal
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch

import system_update
from system_update import ROOT, digest
from test_desktop_polish import Desktop, boot
from test_installer import FIRST_PASSWORD, SECOND_PASSWORD, wait
from test_servo_desktop import expect_page


def cmd(*args, fail=None, env=None):
    p = subprocess.run(
        args,
        check=False,
        cwd=ROOT,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    if fail:
        assert p.returncode and fail in p.stdout, p.stdout
    elif p.returncode:
        raise RuntimeError(p.stdout[-3000:])
    return p.stdout.strip()


def sign(*args):
    return cmd(sys.executable, ROOT / "tools/sign_update.py", *map(str, args))


def account_and_profiles(image):
    with image.open("rb") as f:
        f.seek(2048 * 512)
        account = f.read(512)
        f.seek(4096 * 512)
        # Cover both slots up to the shifted ESP, including an unused slot.
        extra = system_update.extra_bytes(image.stat().st_size)
        profiles = hashlib.sha256()
        for _ in range(32 + (extra >> 20)):
            chunk = f.read(1 << 20)
            assert len(chunk) == 1 << 20
            profiles.update(chunk)
        return (account, profiles.digest())


FIXTURE_PASSWORDS = ("firsttestpassword", "secondtestpassword")


def login(vm, w, first=True):
    vm.enter("alice" if first else "blair")
    vm.enter(FIXTURE_PASSWORDS[0 if first else 1])
    wait(w, "voryael> ", timeout=25)


@contextmanager
def installed(disk, w, usb=None, first=True, nic="none"):
    args = ["-m", "1024", "-cpu", "max"]
    if usb:
        args += [
            "-device",
            "qemu-xhci,id=x",
            "-drive",
            f"if=none,id=u,file={usb},format=raw,readonly=on",
            "-device",
            "usb-storage,bus=x.0,drive=u",
        ]
    with boot(
        None,
        w,
        disk,
        args,
        nic=nic,
        rtc="base=utc,clock=host",
        boot_media=["-boot", "c"],
        prompt=b"Voryael Login",
    ) as vm:
        login(vm, w, first)
        yield vm


def review_gui(manager, w):
    qmp = w / "qmp"
    serial = w / "serial"
    with subprocess.Popen(
        [*manager, "review", "--display", "none", "--qmp", qmp, "--serial", serial],
        start_new_session=True,
    ) as proc:
        try:
            end = time.monotonic() + 45
            while not (serial.exists() and "Voryael Login" in serial.read_text()):
                if time.monotonic() >= end or proc.poll() is not None:
                    raise RuntimeError("no trial login")
                time.sleep(0.1)
            with socket.socket(socket.AF_UNIX) as sock:
                sock.connect(str(qmp))
                with sock.makefile("rwb", buffering=0) as stream:
                    stream.readline()
                    vm = Desktop(stream, w)
                    vm.cmd("qmp_capabilities")
                    login(vm, w)
                    vm.keys("meta_l-spc", *"updater", "ret")
                    # The 1024 x 768 installed desktop opens Settings in front of Terminal.
                    vm.click(495, 280)
                    wait(w, "[update] system bundle verified", timeout=60)
                    vm.move(713, 280)
                    vm.hmp("mouse_button 1")  # Approval closes QEMU on button-down.
                    assert proc.wait(timeout=30) == 0
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)
                proc.wait(timeout=10)


@contextmanager
def https(w, body):
    cert, key = w / "ca.pem", w / "tls.pem"
    cmd(
        "openssl",
        "req",
        "-new",
        "-x509",
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:P-256",
        "-nodes",
        "-days",
        "1",
        "-subj",
        "/CN=localhost",
        "-addext",
        "subjectAltName=IP:127.0.0.1",
        "-keyout",
        key,
        "-out",
        cert,
    )

    class Server(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body[:125] if self.path == "/short" else body)

        def log_message(self, *_):
            pass

    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server) as server:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(cert, key)
        server.socket = ctx.wrap_socket(server.socket, server_side=True)
        t = threading.Thread(target=server.serve_forever)
        t.start()
        try:
            yield (
                f"https://127.0.0.1:{server.server_port}",
                dict(os.environ, SSL_CERT_FILE=str(cert)),
            )
        finally:
            server.shutdown()
            t.join()


def exercise(w, old, firmware="bios"):
    disk = w / "disk.img"
    shutil.copyfile(old, disk)
    manager = [sys.executable, ROOT / "tools/system_update.py", disk]
    ext4 = account_and_profiles(old)[0][:8] == b"VROOTEXT"
    root = sign("keygen", w / "root")
    expiry = int(time.time()) + 365 * 86400
    for role, epoch in [("system", 1), ("packages", 1), ("rotated", 2)]:
        public = sign("keygen", w / role)
        sign(
            "delegate",
            w / "root",
            public,
            "packages" if role == "rotated" else role,
            epoch,
            expiry,
            w / (role + ".cert"),
        )
    cmd(
        "make",
        "-C",
        "kernel",
        "image-limine",
        f"BUILD_DIR={w}/obj",
        f"LIMINE_IMAGE={w}/system.bin",
        "CARGO_BUILD_FLAGS=--locked --features installed-system" + (",ext4-qualification" if ext4 else ""),
        env=dict(os.environ, VORYAEL_UPDATE_ROOT=root),
    )
    notices = w / "accounts.zip"
    cmd(sys.executable, "tools/account_notices.py", notices)
    good = w / "system.vup"
    sign(
        "sign",
        w / "system",
        w / "system.cert",
        w / "system.bin",
        good,
        1,
        expiry,
        "Signed migration",
        "--notices",
        notices,
    )
    cmd(*manager, "enroll", root, "--firmware", firmware)
    before = digest(disk)
    with https(w, good.read_bytes()) as (url, env):
        cmd(*manager, "stage", url + "/bundle", fail="CERTIFICATE_VERIFY_FAILED")
        cmd(*manager, "stage", url + "/short", fail="incomplete", env=env)
        cmd(*manager, "stage", url + "/bundle", env=env)
    cmd(*manager, "confirm", fail="no successful trial")
    cmd(*manager, "cancel")
    assert digest(disk) == before
    damaged = w / "damaged.vup"
    data = bytearray(good.read_bytes())
    data[-1] ^= 1
    damaged.write_bytes(data)
    cmd(*manager, "stage", damaged, fail="Payload length or hash mismatch")
    assert digest(disk) == before
    cmd(*manager, "stage", good)
    review_gui(manager, w)
    state = json.loads(cmd(*manager, "status"))
    assert state["sequence"] == 1 and "pending" not in state
    assert account_and_profiles(disk) == account_and_profiles(old)
    cmd(*manager, "stage", good, fail="Stale sequence")
    print(
        "PASS: verified HTTPS, interrupted download, offline staging, guest Settings approval, replay refusal",
        flush=True,
    )

    def media(seq, delegate, packages):
        desc = w / f"set{seq}.json"
        desc.write_text(json.dumps(packages))
        path = w / f"set{seq}.vup"
        sign(
            "sign",
            w / delegate,
            w / (delegate + ".cert"),
            desc,
            path,
            seq,
            expiry,
            f"Set {seq}",
        )
        usb = w / f"set{seq}.img"
        make_media = [sys.executable, ROOT / "tools/package_media.py", root]
        if seq == 1:
            with https(w, path.read_bytes()) as (url, env):
                cmd(*make_media, url + "/update.vup", usb, env=env)
        else:
            cmd(*make_media, path, usb)
        return usb

    (w / "note").write_text("first verified file")
    manual = {"name": "manual", "version": 1, "files": {"notes": "note"}}
    one = media(
        1,
        "packages",
        [
            manual,
            {"name": "guide", "version": 1, "requires": {"manual": 1}, "files": {}},
        ],
    )
    with installed(disk, w, one) as vm:
        vm.enter("pkg usb")
        wait(w, "staged readback verified", timeout=20)
        vm.enter("pkg cancel")
        vm.enter("pkg list")
        wait(w, "No packages installed")
        vm.enter("pkg usb")
        wait(w, "staged readback verified", 2)
        vm.enter("pkg commit")
        wait(w, "Committed package set 1")
        vm.enter("cat /packages/manual/notes")
        wait(w, "first verified file")
        vm.enter("pkg auto")
        wait(w, "Login checks on", timeout=8)
        vm.enter("pkg remove manual")
        wait(w, "Selection would break a dependency", timeout=8)
        vm.enter("pkg remove guide")
        wait(w, "Staged remove guide", timeout=8)
        vm.enter("pkg commit")
        wait(w, "Committed package set 1", 2, timeout=8)
        vm.enter("pkg install guide")
        wait(w, "Staged install guide", timeout=8)
        vm.enter("pkg commit")
        wait(w, "Committed package set 1", 3, timeout=8)
        vm.enter("cat private")
        wait(w, "\nprotected\n")
        vm.enter("touch sinceupdate")
        vm.enter("put sinceupdate survives")
        vm.enter("cat sinceupdate")
        wait(w, "\nsurvives\n", timeout=8)
    (w / "note").write_bytes(b"second verified file\n" + b"X" * 440000)
    manual["version"] = 2
    two = media(2, "rotated", [manual])
    with installed(disk, w, two) as vm:
        vm.enter("pkg auto")
        wait(w, "Login checks off", timeout=8)
        vm.keys(*"pkg", "spc", *"usb")
        vm.hmp("sendkey ret 35")
        # Stop on the first write slice; verify the commit record on reboot.
        end = time.monotonic() + 50
        while "inactive bank write in progress" not in (w / "serial").read_text():
            if time.monotonic() > end:
                raise ValueError(
                    "no staging writes:\n" + (w / "serial").read_text()[-1800:]
                )
        vm.cmd("stop")
        assert "staged readback verified" not in (w / "serial").read_text()
    with installed(disk, w, two) as vm:
        vm.enter("cat /packages/manual/notes")
        wait(w, "first verified file")
        start = time.monotonic()
        vm.enter("pkg usb")
        wait(w, "staged readback verified", timeout=40)
        staged = time.monotonic()
        vm.enter("pkg commit")
        wait(w, "Committed package set 2")
        print("Package set 2 (bytes, stage seconds, commit seconds, including keyboard):",
              (w / "set2.vup").stat().st_size, round(staged-start, 3),
              round(time.monotonic()-staged, 3), flush=True)
        vm.enter("pkg list")
        wait(w, "manual v2")
        assert "guide v1" not in (w / "serial").read_text()
    stale = media(3, "packages", [])
    with installed(disk, w, stale) as vm:
        vm.enter("pkg usb")
        wait(w, "Stale sequence or signing epoch")
        vm.enter("pkg read manual/notes")
        wait(w, "second verified file", timeout=10)
        if ext4:
            vm.enter("logout")
            wait(w, "Voryael Login", 2)
    with installed(disk, w, one, False) as vm:
        vm.enter("pkg usb")
        wait(w, "First installed account required")
        vm.enter("cat private")
        wait(w, "cat: File not found")
        vm.enter("browser")
        expect_page(vm, (25, 32, 51))
        if ext4:
            vm.keys("meta_l-ret")
            vm.enter("logout")
            wait(w, "Voryael Login", 2)
    if ext4:
        root_image = w / "packages.ext4"
        with disk.open("rb") as f:
            f.seek(2048 * 512)
            system_update.read_root(f, f.read(512), root_image)
            f.seek(2050 * 512)
            assert f.read(1920 * 512) == bytes(1920 * 512)
        for seq, bank in [(1, "b"), (2, "a")]:
            payload = subprocess.check_output(
                ["debugfs", "-R", f"cat /var/packages/{bank}.vup", root_image])
            assert payload == (w / f"set{seq}.vup").read_bytes()
        print("PASS: both signed sets on ext4, raw payload banks unused", flush=True)
    print(
        "PASS: two-account isolation, Browser, offline install/update/removal, key rotation, interrupted bank writes",
        flush=True,
    )

    # Bad but correctly authorized ELF: Limine cannot load its segments.
    # It runs on a private candidate; the confirmed disk never boots it.
    broken = w / "unbootable"
    broken.write_bytes((w / "system.bin").read_bytes()[:64])
    bad = w / "bad.vup"
    sign(
        "sign",
        w / "system",
        w / "system.cert",
        broken,
        bad,
        2,
        expiry,
        "Negative boot test",
        "--notices",
        notices,
    )
    before = digest(disk)
    cmd(*manager, "stage", bad)
    cmd(*manager, "trial", fail="did not reach installed login")
    cmd(*manager, "confirm", fail="no successful trial")
    cmd(*manager, "cancel")
    assert digest(disk) == before
    cmd(*manager, "rollback", state["recovery"])
    cmd(*manager, "trial")
    # Lose the host manager immediately after the image rename, before the
    # final journal record. A fresh process must reconcile the disk receipt.
    with (
        patch.object(sys, "argv", [*map(str, manager[1:]), "confirm"]),
        patch.object(system_update, "finalize", side_effect=InterruptedError),
    ):
        try:
            system_update.main()
        except InterruptedError:
            pass
        else:
            raise AssertionError("publication interruption was not reached")
    assert json.loads(cmd(*manager, "status"))["sequence"] == 1
    cmd(*manager, "stage", good, fail="Stale sequence")
    with installed(disk, w) as vm:
        vm.enter("cat private")
        wait(w, "\nprotected\n")
        vm.enter("cat sinceupdate")
        wait(w, "\nsurvives\n", timeout=8)
        vm.enter("browser")
        expect_page(vm, (25, 32, 51))
    print(
        "PASS: failed boot isolated, authorized rollback kept replay floor, private data and Browser",
        flush=True,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old_fixture", type=Path)
    parser.add_argument("--firmware", choices=("bios", "uefi"), default="bios")
    parser.add_argument("--oobe-fixture", action="store_true",
                        help="use the new installer test accounts instead of the legacy migration fixture")
    a = parser.parse_args()
    if a.oobe_fixture:
        FIXTURE_PASSWORDS = (FIRST_PASSWORD, SECOND_PASSWORD)
    if not a.old_fixture.is_file():
        parser.error("regular file required")
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(tmp), a.old_fixture.resolve(), a.firmware)
