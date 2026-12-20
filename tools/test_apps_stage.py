"""Installed foreground regression; use only a copy of the named two-account QA fixture."""

import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import sys
import tarfile
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from package_sdk import NAME, export
from PIL import Image
from system_update import init_store
from test_installer import wait
from test_servo_desktop import enter_address, expect_page
from test_update_stage import cmd, installed, sign

ROOT = Path(__file__).resolve().parents[1]


def type_line(vm, line):
    keys = {
        " ": "spc",
        ".": "dot",
        "/": "slash",
        ">": "shift-dot",
        "<": "shift-comma",
        "|": "shift-backslash",
        ":": "shift-semicolon",
        "-": "minus",
        "=": "equal",
    }
    for key in [*(keys.get(c, c) for c in line), "ret"]:
        vm.hmp(f"sendkey {key} 20")
        time.sleep(0.055)


def command(vm, line, expect=None):
    path = vm.work / "serial"
    start = path.stat().st_size
    type_line(vm, line)
    end = time.monotonic() + 35
    while time.monotonic() < end:
        text = path.read_bytes()[start:].decode(errors="replace").replace("\r", "")
        if "KERNEL PANIC" in text:
            raise AssertionError(text)
        if "voryael> " in text:
            if expect is not None and expect not in text:
                raise AssertionError((line, text[-1500:]))
            return text
        time.sleep(0.1)
    raise AssertionError((line, path.read_text(errors="replace")[-2000:]))


def pipeline_gate(disk, work, cpus):
    """Run shipped binaries in a private snapshot of test_installer's ext4 disk."""
    from test_desktop_polish import boot
    from test_installer import FIRST_PASSWORD
    work.mkdir(parents=True, exist_ok=False)
    with disk.open("rb") as f:
        f.seek(2048 * 512)
        assert f.read(8) == b"VROOTEXT"
    args = ["-m", "2048", "-smp", str(cpus), "-accel", "kvm", "-cpu", "host", "-snapshot"]
    with boot(None, work, disk, args, boot_media=["-boot", "c"], prompt=b"Voryael Login") as vm:
        vm.enter("alice")
        vm.enter(FIRST_PASSWORD)
        wait(work, "voryael> ")
        assert f"[smp] online={cpus}\n" in (work / "serial").read_text()

        def stats():
            text = command(vm, "kstats", "[process] active=0")
            return int(re.search(r"free_frames=(\d+) stalls=0", text)[1]), text

        before, _ = stats()
        command(vm, "run sample", "SDK v1: private process; grants denied")
        command(vm, "run echo two processes | upper > testjob")
        command(vm, "cat testjob", "TWO PROCESSES")
        # An error in the last stage must release all earlier leases/pages.
        command(vm, "run echo one | upper | upper | upper | upper", "maximum four processes")
        for i in range(8):
            command(vm, f"run echo chain{i} | upper | upper | upper", f"CHAIN{i}")
        after, text = stats()
        assert before == after, (before, after)
        assert f"peak_batch={min(4, cpus)}\n" in text, text
        ap_work = re.findall(r"cpu=[1-9]\d* irq=\d+ syscalls=\d+ faults=0 switches=\d+ remote=([1-9]\d*)", text)
        assert len(ap_work) == cpus - 1, text
        pids = re.findall(r"\[app\] launch pid=(\d+)", (work / "serial").read_text())
        assert len(set(pids)) == len(pids) == 39, pids
        print(f"PASS: {cpus} CPUs, {len(pids)} distinct launches, AP slices {ap_work}, "
              f"{before} frames before/after, no leaked leases")


def fixture(work, port):
    # Compile against the unpacked SDK without kernel or application build products.
    with tarfile.open(export(work)) as tar:
        tar.extractall(work, filter="data")
    sdk = work / NAME
    flags = [
        "clang",
        "--target=x86_64-unknown-none-elf",
        "-ffreestanding",
        "-fno-stack-protector",
        "-fno-pie",
        "-mno-red-zone",
        "-I",
        sdk / "include",
    ]
    cmd(
        *flags,
        "-DAPP_MAIN=sample_main",
        "-c",
        sdk / "crt/start.c",
        "-o",
        work / "start.o",
    )
    cmd(*flags, "-c", sdk / "examples/foreground.c", "-o", work / "sample.o")
    cmd(
        "ld.lld",
        "--static",
        "--image-base=0x400000",
        "-z",
        "separate-code",
        "-s",
        work / "start.o",
        work / "sample.o",
        "-o",
        work / "sample",
    )
    rust = [
        "rustc",
        "--edition=2021",
        "-C",
        "panic=abort",
        "-C",
        "no-redzone=yes",
        "-C",
        "relocation-model=static",
        "-C",
        "opt-level=s",
    ]
    cmd(
        *rust,
        "--crate-name",
        "voryael_sdk",
        "--crate-type=rlib",
        sdk / "rust/src/lib.rs",
        "-o",
        work / "libvoryael_sdk.rlib",
    )
    cmd(
        *rust,
        "--crate-type=staticlib",
        "--extern",
        f"voryael_sdk={work}/libvoryael_sdk.rlib",
        ROOT / "tools/fixtures/foreground_window.rs",
        "-o",
        work / "window.a",
    )
    cmd(
        *flags,
        "-DAPP_MAIN=window_main",
        "-c",
        sdk / "crt/start.c",
        "-o",
        work / "window.o",
    )
    cmd(
        "ld.lld",
        "--static",
        "--gc-sections",
        "--image-base=0x400000",
        "-z",
        "separate-code",
        "-s",
        work / "window.o",
        work / "window.a",
        "-o",
        work / "window",
    )
    cmd(
        "cc",
        "-static",
        "-nostdlib",
        "-no-pie",
        "-ffreestanding",
        "-fno-stack-protector",
        "-mno-red-zone",
        "-I",
        sdk / "include",
        f"-DAPP_PORT={port}",
        sdk / "examples/endpoint.c",
        "-o",
        work / "endpoint",
    )
    image = Image.new("RGB", (8, 8), (255, 0, 0))
    for y in range(8):
        for x in range(4):
            image.putpixel((x, y), (0, 255, 0))
    image.save(work / "test.bmp")
    bad = bytearray((work / "test.bmp").read_bytes())
    struct.pack_into("<I", bad, 18, 20000)

    # A one-function module that exports main: () -> i32.
    def module(body, extra=b""):
        return (
            b"\0asm\1\0\0\0\x01\x05\x01\x60\x00\x01\x7f\x03\x02\x01\x00"
            + extra
            + b"\x07\x08\x01\x04main\x00\x00"
            + bytes([10, len(body) + 3, 1, len(body) + 1, 0])
            + body
        )

    def section(tag, content):
        return bytes([tag, len(content)]) + content

    imported = (
        b"\0asm\1\0\0\0"
        + section(1, bytes.fromhex("0260027f7f017f6000017f"))
        + section(2, b"\x01\x07voryael\x08doc_byte\x00\x00")
        + section(3, b"\x01\x01")
        + section(7, b"\x01\x04main\x00\x01")
        + section(10, bytes.fromhex("0108004100410010000b"))
    )
    files = {
        "calc.lua": b"local n=0; for i=1,7 do n=n+i end; print('lua',n)\n",
        "calc.py": b"n=1\nfor i in range(1,6):\n n=n*i\nprint('python',n)\n",
        "deny.lua": b"assert(io==nil and os==nil and loadfile==nil and require==nil); print('isolated')",
        "deny.py": b"import socket\n",
        "spin.lua": b"while true do end",
        "big.bmp": bytes(bad),
        "bad.bmp": b"BM",
        "calc.wasm": module(bytes.fromhex("410641076c0b")),
        "spin.wasm": module(bytes.fromhex("03400c000b41000b")),
        "mem.wasm": module(bytes.fromhex("41000b"), bytes.fromhex("0503010002")),
        "deny.wasm": b"\0asm\1\0\0\0\x01\x05\x01\x60\x00\x01\x7f\x02\x0c\x01\x03env\x04open\x00\x00",
        "colors.lua": b'print("\\27[31mRed \xce\xa9\\27[0m")',
        "stream": b"x" * 12000 + b"pipeline\n",
        "copy.lua": b"save_doc(1,read_doc(0,0))",
        "doc.wasm": imported,
        "doc.lua": b'print(read_doc(0,0)); assert(not pcall(save_doc,0,"refused"))',
        "doc.py": b'save_doc(0,b"granted")\n',
    }
    for name, value in files.items():
        (work / name).write_bytes(value)
    manifest = [
        {
            "name": "examples",
            "version": 1,
            "files": {
                k: k for k in ["sample", "window", "endpoint", "test.bmp", *files]
            },
        }
    ]
    (work / "set.json").write_text(json.dumps(manifest))
    root = sign("keygen", work / "root.pem")
    delegate = sign("keygen", work / "packages.pem")
    expires = int(time.time()) + 86400
    sign(
        "delegate",
        work / "root.pem",
        delegate,
        "packages",
        1,
        expires,
        work / "packages.cert",
    )
    sign(
        "sign",
        work / "packages.pem",
        work / "packages.cert",
        work / "set.json",
        work / "update.vup",
        1,
        expires,
        "Foreground app test",
    )
    cmd(
        sys.executable,
        "tools/package_media.py",
        root,
        work / "update.vup",
        work / "usb.img",
    )
    cmd(
        "make",
        "-C",
        "kernel",
        "image-limine",
        f"BUILD_DIR={work}/obj",
        f"LIMINE_IMAGE={work}/system.bin",
        "CARGO_BUILD_FLAGS=--locked --features installed-system",
        env=dict(os.environ, VORYAEL_UPDATE_ROOT=root),
    )


def pixel_text(im, text, left, top, color):
    font = (ROOT / "userland/apps/desktop/glyphs.bin").read_bytes()
    for i, c in enumerate(text):
        glyph = font[ord(c) * 10 : ord(c) * 10 + 10]
        for y, bits in enumerate(glyph):
            for x in range(6):
                if bits & (1 << x):
                    assert (
                        im.getpixel((left + (i * 6 + x) * 2, top + y * 2)) == color
                    ), (text, i, x, y)


def exercise(original, work):
    class Greeting(BaseHTTPRequestHandler):
        def do_GET(self):
            body = b"<body style='background:#a53245'>endpoint reached</body>"
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Greeting) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            run_guest(original, work, server.server_address[1])
        finally:
            server.shutdown()


def run_guest(original, work, port):
    fixture(work, port)
    disk = work / "guest.img"
    with original.open("rb") as src, disk.open("xb") as dst:
        shutil.copyfileobj(src, dst)
    init_store(
        disk
    )  # The original pre-updater QA image has an empty account extension.
    esp = f"{disk}@@{69632 * 512}"
    cmd("mcopy", "-o", "-i", esp, work / "system.bin", "::system.bin")
    folder = "/packages/examples/"
    with installed(disk, work, work / "usb.img", nic="user,model=e1000") as vm:
        command(vm, "browser")
        expect_page(vm, (25, 32, 51))
        vm.keys("alt-tab")
        command(vm, "run sample", "SDK v1: private process; grants denied")
        command(vm, "pkg usb", "Verified set 1")
        wait(work, "staged readback verified")
        command(vm, "pkg commit", "Committed package set 1")
        command(
            vm, "run " + folder + "sample", "SDK v1: private process; grants denied"
        )
        command(vm, "run " + folder + "endpoint", "app returned failure")
        command(
            vm, f"run --tcp=10.0.2.2:{port} " + folder + "endpoint", "endpoint reached"
        )
        command(vm, "run " + folder + "window", "window denied")
        type_line(vm, "run --window " + folder + "window")
        im = vm.shot()
        assert im.getpixel((im.width // 2 - 40, im.height // 2)) == (50, 77, 145)
        vm.keys("q")
        command(vm, "run echo two processes | upper > message")
        command(vm, "cat message", "TWO PROCESSES")
        command(vm, "run upper < " + folder + "stream | upper", "PIPELINE")
        command(vm, "run echo denied > " + folder + "colors.lua", "save refused")
        command(vm, "run lua " + folder + "calc.lua", "lua\t28")
        command(vm, "run python " + folder + "calc.py", "python 120")
        command(vm, "run wasm " + folder + "calc.wasm", "\n42\n")
        command(vm, "run wasm " + folder + "doc.wasm", "\n-13\n")
        command(vm, "run --read=message wasm " + folder + "doc.wasm", "\n84\n")
        command(vm, "run lua " + folder + "deny.lua", "isolated")
        command(vm, "run python " + folder + "deny.py", "ImportError")
        command(vm, "run --read=message lua " + folder + "doc.lua", "TWO PROCESSES")
        command(vm, "run --edit=message python " + folder + "doc.py")
        command(vm, "cat message", "granted")
        command(vm, "run echo two processes | upper > message")
        command(vm, "run wasm " + folder + "deny.wasm", "wasm:")
        command(vm, "run wasm " + folder + "mem.wasm", "wasm:")
        command(vm, "run wasm " + folder + "spin.wasm", "fuel")
        command(vm, "run lua " + folder + "spin.lua", "CPU budget exhausted")
        for n in ("big.bmp", "bad.bmp"):
            command(vm, "run photos " + folder + n, "invalid or oversized BMP")
        type_line(vm, "run photos " + folder + "test.bmp")
        time.sleep(0.5)
        im = vm.shot()
        cx, cy = im.width // 2, im.height // 2
        assert im.getpixel((cx - 4, cy)) == (0, 255, 0) and im.getpixel(
            (cx + 4, cy)
        ) == (255, 0, 0)
        vm.keys("r", "equal")
        im = vm.shot()
        assert im.getpixel((cx - 6, cy - 10)) == (0, 255, 0) and im.getpixel(
            (cx - 6, cy + 10)
        ) == (255, 0, 0)
        im.save(work / "photos-rotated.png")
        vm.keys("esc")
        command(vm, "mkdir albums")
        command(
            vm,
            "run --read="
            + folder
            + "test.bmp --edit=/albums/frame.bmp lua "
            + folder
            + "copy.lua",
        )
        vm.launch("photos")
        vm.keys("ctrl-l", "ctrl-a", "slash", *"albums", "ret", "ret")
        im = vm.shot()
        assert im.getpixel((cx - 4, cy)) == (0, 255, 0) and im.getpixel(
            (cx + 4, cy)
        ) == (255, 0, 0)
        vm.keys("esc", "alt-tab")
        command(vm, "run echo second > other")
        type_line(vm, "run code message other")
        vm.keys(
            "x",
            "ctrl-z",
            "z",
            "ctrl-s",
            "tab",
            "ctrl-f",
            "e",
            "c",
            "ret",
            "y",
            "ctrl-s",
            "esc",
        )
        command(vm, "cat message", "zTWO PROCESSES")
        command(vm, "cat other", "syecond")
        type_line(vm, "run code message")
        im = vm.shot()
        left, top = (im.width - 640) // 2, (im.height - 400) // 2
        pixel_text(im, "zTWO", left, top + 20, (233, 233, 244))
        vm.keys("ctrl-u", "3", "a", "9", "ret", "ctrl-s", "esc")
        type_line(vm, "run code message")
        im = vm.shot()
        pixel_text(im, "ΩzTWO", left, top + 20, (233, 233, 244))
        im.save(work / "code-utf8.png")
        vm.keys("esc")
        type_line(vm, "run code draft.txt draft.txt")
        vm.keys("a", "ctrl-s", "tab", "b", "ctrl-s")
        pixel_text(vm.shot(), "Save refused", left, top + 380, (186, 187, 255))
        vm.keys("esc", "esc")
        command(vm, "cat draft.txt", "a\n")
        vm.launch("terminal")
        type_line(vm, "sample tty")
        vm.keys("k")
        type_line(vm, "lua " + folder + "colors.lua")
        im = vm.shot()
        pixel_text(im, "Red Ω", left, top + 5 * 20, (255, 133, 133))
        im.save(work / "terminal-ansi.png")
        vm.keys("e", "tab", "o", "k", "ret")
        pixel_text(vm.shot(), "ok", left, top + 7 * 20, (233, 233, 244))
        vm.keys("up")
        pixel_text(vm.shot(), "echo ok", left + 24, top + 380, (233, 233, 244))
        vm.keys("esc")
        command(vm, "pkg remove examples", "Staged remove examples")
        command(vm, "pkg commit", "Committed")
        command(vm, "run " + folder + "sample", "package executable unavailable")
        command(vm, "pkg install examples", "Staged install examples")
        command(vm, "pkg commit", "Committed")
        command(vm, "pkg remove system:photos", "Staged remove system:photos")
        command(vm, "pkg commit", "Committed")
        command(vm, "run photos " + folder + "test.bmp", "system package is removed")
        command(vm, "browser")
        expect_page(vm, (25, 32, 51))
        enter_address(vm, "ctrl-l", f"http://10.0.2.2:{port}/")
        expect_page(vm, (165, 50, 69))
        (work / "owner-serial").write_bytes((work / "serial").read_bytes())
    with installed(disk, work, first=False) as vm:
        command(vm, "cat message", "File not found")
        command(vm, "pkg install system:photos", "First installed account required")
        command(vm, "run " + folder + "sample", "SDK v1")
        command(vm, "run photos " + folder + "test.bmp", "system package is removed")
    with installed(disk, work) as vm:
        command(vm, "pkg install system:photos", "Staged install system:photos")
        command(vm, "pkg commit", "Committed")
    with installed(disk, work) as vm:
        command(vm, "run photos " + folder + "bad.bmp", "invalid or oversized BMP")
    print(
        "PASS: disk-only CPL3 apps, streams, private documents, signed packages, runtimes, budgets and reboot isolation"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "fixture", type=Path, help="stopped original alice/blair two-account QA disk"
    )
    parser.add_argument(
        "--keep",
        type=Path,
        help="new private directory for disposable fixture and evidence",
    )
    parser.add_argument("--smp", type=int, choices=[1, 2, 4, 8],
                        help="pipeline gate on an ext4 OOBE QA snapshot; requires --keep")
    args = parser.parse_args()
    if args.smp:
        if not args.keep:
            parser.error("--smp requires --keep NEW_DIRECTORY")
        pipeline_gate(args.fixture.resolve(), args.keep.resolve(), args.smp)
        sys.exit(0)
    with args.fixture.open("rb") as f:
        if (
            hashlib.file_digest(f, "sha256").hexdigest()
            != "0553a4c17e7b495c0bc1ab37059f09b0b5bf374e2a6a51028c7ad020cc2f0098"
        ):
            parser.error("expected the recorded two-account baseline")
    if args.keep:
        args.keep.mkdir(mode=0o700)
        exercise(args.fixture, args.keep.resolve())
    else:
        with tempfile.TemporaryDirectory() as tmp:
            exercise(args.fixture, Path(tmp))
