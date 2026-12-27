"""Build a uniquely named local checkpoint and keep the real boot evidence."""
import argparse
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def pvh_smoke(kernel, work):
    """Prove the direct-entry kernel survives its fault and schedules tasks."""
    from test_desktop_polish import boot
    from test_installer import wait
    work.mkdir()
    with boot(None, work, None, ["-kernel", kernel, "-no-reboot"], boot_media=[]) as vm:
        vm.enter("kstats")
        wait(work, "[stats] cpu=0", timeout=10)
        serial = (work / "serial").read_text()
        assert "[boot] limine active=0x0" in serial
        assert serial.count("page fault recovered: demand page mapped") == 1
        assert "[pt] demand page value=0xdeadbeef" in serial
        assert "stalls=0" in serial
        # A serial response alone doesn't prove the fallback console works.
        vm.shot().save(work / "text.png")
        cells = work / "vga"
        vm.cmd("pmemsave", val=0xb8000, size=80 * 25 * 2, filename=str(cells))
        assert b"[stats] cpu=0" in cells.read_bytes()[::2]
    print("PASS: PVH direct load, demand fault, VGA text, shell and counters", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--hardware", action="store_true")
    parser.add_argument("--iommu", action="store_true")
    parser.add_argument("--platform", action="store_true")
    parser.add_argument("--pvh", action="store_true", help="also check direct -kernel text boot")
    parser.add_argument("--compat", action="store_true", help="exercise the isolated ELF ABI")
    parser.add_argument("--live-iso", type=Path)
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir(parents=True, exist_ok=False)
    kernel = work / "native.bin"

    def gate(name, *cmd):
        log = work / (name + ".log")
        with log.open("wb") as stream:
            result = subprocess.run(cmd, cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT)
        if result.returncode:
            print(log.read_text(errors="replace")[-2300:], flush=True)
            result.check_returncode()
        print("PASS:", log, flush=True)

    if args.pvh:
        gate("pvh-link", "make", "-C", "kernel", "image", f"BUILD_DIR={work}/pvh-objects",
             f"KERNEL_NAME={work}/pvh.bin", "CARGO_BUILD_FLAGS=--locked")
        pvh_smoke(work / "pvh.bin", work / "pvh")
    gate("link", "make", "-C", "kernel", "image-limine", f"BUILD_DIR={work}/objects",
         f"LIMINE_IMAGE={kernel}", "CARGO_BUILD_FLAGS=--locked --features native-run")
    gate("unit", "cargo", "test", "--locked", "-p", "voryael-kernel", "--test", "core")
    if args.compat:
        gate("compat", sys.executable, "-Bu", "tools/test_native_run.py", "--kernel", kernel,
             "--evidence", work / "compat")
    if args.platform:
        gate("platform", sys.executable, "-Bu", "tools/test_kernel_platform.py", kernel,
             work / "firmware", "--kvm")
    if args.iommu:
        gate("dma", sys.executable, "-Bu", "tools/test_iommu.py", kernel, work / "dma")
    gate("core", sys.executable, "-Bu", "tools/test_core.py", kernel, "--evidence", work / "crash")
    if args.hardware:
        gate("hardware", sys.executable, "-Bu", "tools/test_hardware.py", kernel,
             *(["--live-iso", args.live_iso.resolve()] if args.live_iso else []))


if __name__ == "__main__":
    main()
