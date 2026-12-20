"""Boot native x86-64 processes on Voryael, without a host browser or Linux guest."""
import argparse
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import time
import shutil

from make_iso import build

ROOT = Path(__file__).resolve().parents[1]
HELLO = """
.global _start
.text
_start:
    mov $1, %edi
    lea message(%rip), %rsi
    mov $length, %edx
    mov $1, %eax
    syscall
    cmp $length, %eax
    jne error
    mov $23, %edi
    jmp exit
error:
    mov $1, %edi
exit:
    mov $60, %eax
    syscall
.section .rodata
message: .ascii "hello from a native ELF process\\n"
.set length, . - message
"""


def native_media(work, modules, entry, mode, kernel, extra_files=()):
    """Create one reusable boot disc for the ABI gates and comparative probes."""
    limine = Path(os.environ.get("LIMINE_DIR") or subprocess.check_output(["limine", "--print-datadir"], text=True).strip())
    config = work / "limine.conf"
    config.write_text("timeout: 0\n/Native execution test\n    protocol: limine\n"
                      f"    kernel_path: boot():/kernel.bin\n    cmdline: voryael {entry} {mode}\n"
                      + "".join(f"    module_path: boot():/{name}\n" for name, _ in modules))
    iso = work / "native.iso"
    build(iso, [("limine.conf", str(config)), ("kernel.bin", str(kernel or ROOT / "kernel/kernel-limine.bin")),
                 *((name, str(path)) for name, path in modules),
                 *extra_files,
                *((name, str(limine / name)) for name in ("limine-bios.sys", "limine-bios-cd.bin"))])
    return iso


def run(work, modules, expected, mode="", save=None, entry="runelf", kernel=None, extra_files=(),
        nic="none", rtc="base=utc", disk=None, cpus=1, until="voryael> ", cpu="max", ram=2048,
        extra_args=()):
    iso = native_media(work, modules, entry, mode, kernel, extra_files)
    if save:
        shutil.copyfile(iso,save)
    log = work / "serial"
    log.write_bytes(b"")
    vm = subprocess.Popen(["qemu-system-x86_64", "-m", str(ram), "-cpu", cpu, "-cdrom", str(iso),
                           "-smp", str(cpus), "-accel", "tcg,thread=multi",
                           *(["-drive", f"file={disk},format=raw,if=ide,index=0"] if disk else []),
                           "-boot", "d", "-display", "none", "-nic", nic, "-rtc", rtc, "-monitor", "none",
                           "-serial", f"file:{log}", "-no-reboot", *extra_args])
    try:
        deadline = time.monotonic() + 120
        while time.monotonic() < deadline:
            text = log.read_bytes().decode(errors="replace")
            if until in text or vm.poll() is not None:
                break
            time.sleep(.1)
        for phrase in [*expected, until]:
            if phrase not in text:
                raise RuntimeError(f"Missing {phrase!r}:\n{text[-2500:]}")
        print("PASS:", "; ".join(expected))
        return text
    finally:
        vm.terminate()
        vm.wait()


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--loader", type=Path, default=Path("/lib64/ld-linux-x86-64.so.2"))
    ns = args.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        kernel = work / "kernel.bin"
        subprocess.run(["make", "-C", ROOT / "kernel", "image-limine", f"LIMINE_IMAGE={kernel}",
                        f"BUILD_DIR={work}/objects",
                        "CARGO_BUILD_FLAGS=--locked --features native-run"], check=True)
        src = work / "hello.s"
        src.write_text(HELLO)
        subprocess.run(["as", "-o", work / "hello.o", src], check=True)
        subprocess.run(["ld", "-o", work / "hello", work / "hello.o"], check=True)
        run(work, [("hello", work / "hello")], ["hello from a native ELF process", "[runelf] status=23"],
            kernel=kernel)
        signals = work / "signal_wait"
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/signal_wait.c", "-o", signals], check=True)
        run(work, [("signal_wait", signals)], ["[runelf] status=0"], kernel=kernel, cpus=2)
        pipe = work / "poll"
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/poll.c", "-o", pipe], check=True)
        run(work, [("poll", pipe)], ["[runelf] status=0"], kernel=kernel)
        # Exercise the actual dynamic linker with one small shared object.
        src.write_text(".global _start\n.text\n_start: call hello@PLT\n")
        subprocess.run(["as", "-o", work / "start.o", src], check=True)
        subprocess.run(["objcopy", "--redefine-sym", "_start=hello", work / "hello.o", work / "lib.o"], check=True)
        subprocess.run(["ld", "-shared", "-soname", "libhello.so", "-o", work / "libhello.so", work / "lib.o"], check=True)
        subprocess.run(["ld", "-pie", "-dynamic-linker", "/lib/ld.so", "-o", work / "program",
                        work / "start.o", work / "libhello.so"], check=True)
        modules = [("program", work / "program"), ("linker", ns.loader)]
        run(work, modules,
            ["error while loading shared libraries", "[runelf] status=127"], kernel=kernel)
        archive = work / "root.tar"
        with tarfile.open(archive, "w", format=tarfile.USTAR_FORMAT, dereference=True) as tar:
            tar.add(work / "libhello.so", "lib/libhello.so")
        run(work, [*modules, ("root.tar", archive)],
            ["hello from a native ELF process", "[runelf] status=23"], kernel=kernel)


if __name__ == "__main__":
    main()
