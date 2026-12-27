"""Boot the v1 application ABI example and verify return to the desktop."""
import argparse
import subprocess
import tempfile
from pathlib import Path

from release_metadata import metadata
from servo_network_test import verify_tcp_descriptors
from test_native_run import ROOT, run
from data_image import create_data_image


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--kernel", type=Path)
    args.add_argument("--evidence", type=Path)
    options = args.parse_args()
    version, codename = metadata()
    with tempfile.TemporaryDirectory() as tmp:
        work = options.evidence.resolve() if options.evidence else Path(tmp)
        if options.evidence:
            work.mkdir(parents=True, exist_ok=False)
        kernel = options.kernel.resolve() if options.kernel else work / "kernel.bin"
        if not options.kernel:
            subprocess.run(["make", "-C", str(ROOT / "kernel"), "image-limine", f"LIMINE_IMAGE={kernel}",
                            f"BUILD_DIR={work}/objects",
                            "CARGO_BUILD_FLAGS=--locked --features native-run"], check=True)
        def case(name):
            folder = work / name
            folder.mkdir()
            return folder
        binary = work / "app"
        flags = ["cc", "-static", "-nostdlib", "-no-pie", "-ffreestanding", "-fno-stack-protector",
                 "-mno-red-zone", "-I", str(ROOT / "userland/include"), "-o", str(binary)]
        subprocess.run([*flags, str(ROOT / "userland/examples/system_info.c")], check=True)
        run(case("info"), [("app", binary)], [f"Voryael v{version} — {codename}", "[runelf] status=0"],
            entry="voryael-app", kernel=kernel)
        # An application's explicit abort must end that process, not the OS.
        src = work / "abort.c"
        src.write_text("void _start(void) { __builtin_trap(); }\n")
        subprocess.run([*flags, str(src)], check=True)
        run(case("abort"), [("app", binary)], ["[runelf] user fault vector=6", "[runelf] status=262"],
            entry="zenapp", kernel=kernel)
        # A refused allocation must not advance the program break. The
        # document grant permits a bounded copy, never a writable mapping.
        src = work / "memory.c"
        src.write_text('''#include "zenith.h"
void _start(void) {
    char buf[32] = {0};
    long base = zen_heap_grow(4096);
    if (base < 0 || (base & 4095) || ((char *)base)[4095] != 0) zen_exit(1);
    ((char *)base)[4095] = 123;
    if (zen_heap_grow(1) != -22 || zen_heap_grow(64UL<<20) != -12) zen_exit(2);
    if (zen_heap_grow(8192) != base+4096 || ((char *)base)[4095] != 123) zen_exit(3);
    if (zen_document_read(buf, 32, 1) != 2 || buf[0] != 'b' || buf[1] != 'c') zen_exit(4);
    if (zen_call(38, 0, 0) != 3 || zen_call(17, 0, 0) <= 0) zen_exit(16);
    if (zen_document_read(buf, 1, ~0UL) || zen_document_read(buf, 4097, 0) != -22) zen_exit(5);
    if (zen_document_read((void *)_start, 1, 0) != -14) zen_exit(6);
    if (zen_random(buf, sizeof buf) != sizeof buf || zen_random(buf, 257) != -22) zen_exit(7);
    long region = zen_call4(40, 0, 3 * 4096, 0, 0);
    if (region < 0 || (region & 4095)) zen_exit(8);
    if (zen_random((void *)region, 4) != -14 || zen_call3(41, region, 8192, 3)) zen_exit(9);
    char *bytes = (char *)region;
    if (bytes[0] || bytes[4096]) zen_exit(10);
    bytes[0] = 17;
    bytes[4096] = 33;
    if (zen_call3(41, region, 4096, 1) || zen_random(bytes, 4) != -14 || bytes[0] != 17) zen_exit(11);
    if (zen_call3(41, region, 4096, 5) != -13 || zen_call(42, base, 4096) != -12) zen_exit(12);
    if (zen_call(43, region, 4096) || bytes[0] || bytes[4096] != 33) zen_exit(13);
    if (zen_call(42, region + 4096, 1) || zen_call3(41, region, 8192, 3) != -12) zen_exit(14);
    if (zen_random(bytes, 4) != -14 || zen_call4(40, region+4096, 4096, 3, 0) != region+4096 ||
        bytes[4096] || zen_call(42, region, 3*4096)) zen_exit(15);
    zen_exit(0);
}
''')
        subprocess.run([*flags, str(src)], check=True)
        document = work / "abc"
        document.write_bytes(b"abc")
        run(case("memory"), [("app", binary), ("doc", document)], ["[runelf] status=0"],
            entry="zenapp", mode="zenapp-document", kernel=kernel)
        disk = work / "qa.img"
        create_data_image(disk, 32)
        subprocess.run([*flags, ROOT / "tools/fixtures/async_read.c"], check=True)
        run(case("denied"), [("app", binary)], ["[runelf] status=13"], entry="zenapp", kernel=kernel)
        run(case("read"), [("app", binary)], ["async read passed", "[runelf] status=0"],
            entry="zenapp", mode="zenapp-profile", kernel=kernel, disk=disk, cpus=4)
        subprocess.run([*flags, ROOT / "userland/browser/port/libc-probe/tcp.c"], check=True)
        verify_tcp_descriptors(work, binary, kernel)


if __name__ == "__main__":
    main()
