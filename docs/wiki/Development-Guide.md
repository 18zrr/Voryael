# Development Guide

## Conventions

- Language: Rust, edition 2021; assembly for boot entry points.
- Kernel, filesystem, GUI, and application libraries are `no_std` and use
  `extern crate alloc`.
- Every public function and struct should have documentation comments; complex
  logic should be explained in code comments.
- Architectural decisions belong in `DECISIONS.md`; keep this wiki and
  `RELEASE_NOTES.md` in sync when behaviour changes.
- Keep components modular and loosely coupled through small traits
  (`BlockDevice`, `FileSystem`, `Driver`).
- Minimal dependencies; prefer verifying behaviour in code and tests over
  assuming hardware behaviour or memory layout.

## Workflow

1. `cargo build --workspace --locked` and `cargo test --workspace --locked`
   before and after a change.
2. Verify boot in QEMU with `cd kernel && make qemu` (PVH), and, when boot/image
   code changed, rebuild and boot the BIOS, UEFI, and ISO images.
3. Test on real hardware only after reliable virtual testing.
4. Never modify host system files without explicit approval.
5. Record notable changes in `RELEASE_NOTES.md` and the relevant wiki page.

## Verification baseline

For the [v0.7.1 kernel checkpoint](../overhaul-progress.md#advanced-kernel-overhaul)
the locked build, `cargo check --workspace --locked --all-targets`
and 265 tests passed. The ignored FAT recovery test passed separately.
Check the kernel with `--all-targets` for each of `--features native-run`,
`--features installer-media` and `--features installed-system`. The
standalone `core` and `allocation` tests run on the host. For linked boot,
run `python3 tools/check_kernel.py <new-directory> --pvh --platform --compat
--iommu --hardware` and then `python3 tools/test_parallel.py
<new-directory>/native.bin <another-new-directory>`. The latter uses KVM
by default. Keep TCG evidence separate. On a Linux host with at least two
allowed CPUs, `--pin-overlap` assigns the first and last vCPUs to separate
host CPUs before boot for the two handshake tests. Check `placement.json`
and the host topology when interpreting overlap results. Repeat with
`--tcg --pin-overlap` for the multi-threaded emulator. The [full
matrix](../overhaul-progress.md#current-development-checkpoint) used
`--cpus 1 2 4 8 16 32` and a fresh output directory per accelerator.
At 32 vCPUs the qualification host was oversubscribed.

For the [package selection and launch tests](../overhaul-progress.md#profile-access-and-application-launch),
use a disposable two-account test fixture with the matching controller.
`python3 tools/test_apps_stage.py <disk> --smp 2 --receipts --keep <new-directory>`
checks both piped and nested launches, removal and reinstall. Add `--nvme`
on the NVMe fixture to check submission and completion traces. Add `--tcg`
to repeat on the emulator. `python3 tools/bench_launch.py <reference-disk>
<current-disk> <new-directory>` uses NVMe images with identical profile
regions and six available logical host CPUs. Preserve placement, serial
offsets and warm-up records with the latency samples.

For the [repeated process family test](../overhaul-progress.md#repeated-process-families),
run `python3 tools/test_family_load.py <native.bin> <new-directory>`.
It boots a disposable test ISO in 192 MiB of RAM, with no writable disk,
for at least 45 guest seconds per CPU count. Use `--tcg` for emulation,
`--cpus 1 4 8` to select a subset, and `--pin` on Linux to give each
vCPU a distinct allowed host CPU. `--pin` requires enough host CPUs.
Keep `evidence.json`, the ELF module, boot ISO, configuration and serial
logs together. A pass requires complete batches, correct results, the
expected process quota and exact frame recovery.

Run `python3 tools/test_pulsar.py <live.iso> <output-directory> --wallpapers`
to compare the six rendered backgrounds with the source JPEGs in QEMU.
The [installer benchmark](../filesystem-overhaul-progress.md#installer-performance)
uses fresh sparse raw files, phase timings and QEMU block counters.
Use [the storage test commands](../filesystem-overhaul-progress.md#reproduction)
for journal fault injection, external mounts, USB persistence, installation
and Linux interoperability. Keep all test disks disposable.

## Source layout

| Area | Path |
|---|---|
| Kernel | `kernel/src/` |
| Boot configurations | `boot/` |
| Drivers | `drivers/` and `kernel/src/{pci,ata,acpi,e1000,net,usb,nvidia,mouse,keyboard}.rs` |
| Filesystems | `filesystem/storage/` |
| GUI model | `gui/voryael-ui/` (host `Surface`/theme; the live desktop is `kernel/src/wm.rs`) |
| Applications | `userland/` |
| Tooling | `tools/` |

## Rules of thumb

- Describe only implemented, verified behaviour in documentation.
- Distinguish QEMU verification from physical hardware support. See
  [Status](Status.md) for the tested configurations.
- Ask before major architectural changes; do not remove existing functionality
  without approval.

Related: [Architecture](Architecture.md), [Build System](Build-System.md),
[Roadmap](Roadmap.md).
