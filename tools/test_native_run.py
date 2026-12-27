"""Boot native x86-64 processes on Voryael, without a host browser or Linux guest."""
import argparse
import os
from pathlib import Path
import re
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
                      "    kaslr: yes\n    randomise_hhdm_base: yes\n"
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
                           *(["-global", "ide-hd.serial=VORYAEL-EXT4",
                              "-drive", f"file={disk},format=raw,if=ide,index=0"] if disk else []),
                           "-boot", "d", "-display", "none", "-nic", nic, "-rtc", rtc, "-monitor", "none",
                           "-serial", f"file:{log}", "-no-reboot", *extra_args])
    try:
        def seen(phrase):
            return phrase.search(text) if isinstance(phrase, re.Pattern) else phrase in text

        deadline = time.monotonic() + 120
        while time.monotonic() < deadline:
            text = log.read_text(errors="replace")
            if seen(until) or vm.poll() is not None:
                break
            time.sleep(.1)
        for phrase in [*expected, until]:
            if not seen(phrase):
                raise RuntimeError(f"Missing {phrase!r}:\n{text[-2500:]}")
        print("PASS:", "; ".join(expected))
        return text
    finally:
        vm.terminate()
        vm.wait()


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--loader", type=Path, default=Path("/lib64/ld-linux-x86-64.so.2"))
    args.add_argument("--kernel", type=Path, help="verify this already-linked checkpoint")
    args.add_argument("--evidence", type=Path, help="retain boot media, modules and serial logs")
    ns = args.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = ns.evidence.resolve() if ns.evidence else Path(tmp)
        if ns.evidence:
            work.mkdir(parents=True, exist_ok=False)
        kernel = ns.kernel.resolve() if ns.kernel else work / "kernel.bin"
        if not ns.kernel:
            subprocess.run(["make", "-C", ROOT / "kernel", "image-limine", f"LIMINE_IMAGE={kernel}",
                            f"BUILD_DIR={work}/objects",
                            "CARGO_BUILD_FLAGS=--locked --features native-run"], check=True)
        def verify(name, modules, expected, **kwargs):
            folder = work / ("boot-" + name)
            folder.mkdir()
            return run(folder, modules, expected, kernel=kernel, **kwargs)
        src = work / "hello.s"
        src.write_text(HELLO)
        subprocess.run(["as", "-o", work / "hello.o", src], check=True)
        subprocess.run(["ld", "-o", work / "hello", work / "hello.o"], check=True)
        verify("hello", [("hello", work / "hello")], ["hello from a native ELF process", "[runelf] status=23"])
        signals = work / "signal_wait"
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/signal_wait.c", "-o", signals], check=True)
        verify("signal", [("signal_wait", signals)], ["[runelf] status=0"], cpus=2)
        # Cover the three negotiated user register formats independently.
        # A second handler cannot fit on a 2048-byte alternate stack, even
        # with legacy FXSAVE. Refuse it before writing below the stack.
        for small in (False, True):
            probe = work / ("overflow" if small else "sigqueue")
            subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-O2", "-static", "-nostdlib",
                            "-no-pie", "-ffreestanding", "-mno-red-zone", "-fno-stack-protector",
                            *(["-DSMALL_ALTSTACK"] if small else []), "-I", ROOT / "userland/include",
                            ROOT / "tools/fixtures/kernel_sigqueue.c", "-o", probe], check=True)
            markers = (["entering nested signal with 2048-byte stack", "[runelf] status=139\n"] if small else
                       ["nested SA_SIGINFO, alternate stack, mask and SIMD restoration passed",
                        "SI_USER, SI_TKILL, red zone and x87 restoration passed", "[runelf] status=0\n"])
            for label, cpu, state in (("fx", "max,-xsave,-avx", "FXSAVE SSE"),
                                      ("sse", "max,-avx", "XSAVE SSE"),
                                      ("avx", "max", "XSAVE SSE AVX")):
                verify(f"{probe.name}-{label}", [(probe.name, probe)],
                       [f"[cpu] {state} logical/package=", *markers], cpu=cpu, cpus=2,
                       mode="max-threads=2 max-signals=4 max-run-ticks=1800")
        pipe = work / "poll"
        subprocess.run(["cc", "-O2", "-static", "-nostdlib", "-no-pie", "-ffreestanding",
                        "-mno-red-zone", "-fno-stack-protector", "-I", ROOT / "userland/include",
                        ROOT / "tools/fixtures/poll.c", "-o", pipe], check=True)
        verify("poll", [("poll", pipe)], ["[runelf] status=0"])
        # Exercise the actual dynamic linker with one small shared object.
        src.write_text(".global _start\n.text\n_start: call hello@PLT\n")
        subprocess.run(["as", "-o", work / "start.o", src], check=True)
        subprocess.run(["objcopy", "--redefine-sym", "_start=hello", work / "hello.o", work / "lib.o"], check=True)
        subprocess.run(["ld", "-shared", "-soname", "libhello.so", "-o", work / "libhello.so", work / "lib.o"], check=True)
        subprocess.run(["ld", "-pie", "-dynamic-linker", "/lib/ld.so", "-o", work / "program",
                        work / "start.o", work / "libhello.so"], check=True)
        modules = [("program", work / "program"), ("linker", ns.loader)]
        verify("missing", modules, ["error while loading shared libraries", "[runelf] status=127"])
        archive = work / "root.tar"
        with tarfile.open(archive, "w", format=tarfile.USTAR_FORMAT, dereference=True) as tar:
            tar.add(work / "libhello.so", "lib/libhello.so")
        verify("loader", [*modules, ("root.tar", archive)],
               ["hello from a native ELF process", "[runelf] status=23"])


if __name__ == "__main__":
    main()
