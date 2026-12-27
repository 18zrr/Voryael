# Build System

## Cargo workspace

All Rust crates are members of a single workspace rooted at `Cargo.toml`:
kernel, drivers, filesystem, GUI, and all seven userland libraries. The release
profile uses size optimisation and `panic = "abort"`.

```bash
cargo build --workspace --locked
cargo check --workspace --locked --all-targets
cargo test --workspace --locked
```

For the separate freestanding compile checks, install the matching
`x86_64-unknown-none` target. Run from the workspace so Cargo loads
[the target configuration](../../.cargo/config.toml). It selects portable
RustCrypto backends for this target, together with the digest features in
the `wlan` manifest. Avoid overriding these flags with `RUSTFLAGS` or
`CARGO_TARGET_X86_64_UNKNOWN_NONE_RUSTFLAGS`. To append a local sysroot
instead, use `cargo --config "target.x86_64-unknown-none.rustflags=['--sysroot=$sysroot']" build …`.

```bash
cargo build --locked -p voryael-kernel --target x86_64-unknown-none --features installer-media
cargo build --locked -p voryael-kernel --target x86_64-unknown-none --features installed-system
```

## Top-level scripts

| Script | Purpose |
|---|---|
| `build.sh` | Release build of all userland apps |
| `test_build.sh` | Workspace + kernel verification |
| `build_kernel.sh` | Kernel build helper |
| `build_image.sh` | BIOS disk image → `voryael.img` (MBR + FAT16, Limine BIOS stages) |
| `build_uefi_image.sh` | UEFI disk image → `voryael-uefi.img` (ESP with `BOOTX64.EFI`) |
| `build_iso.sh` | Pulsar offline [ext4 installer](../filesystem-overhaul-progress.md#development-installer-iso) (Limine BIOS and UEFI, `pycdlib`, mtools, dosfstools, `sfdisk`); `--live` builds the separately named Live desktop. Both update `voryael.iso`. |

The kernel directory has its own `Makefile`; `make -C kernel qemu` runs the
PVH direct-load boot path with 512 MiB of guest RAM.

For the development installer, Python 3 compiles the vendored
[OOBE bindings](../../installer/slint/README.md) offline. `build_installer.sh`
links the installed kernel first, assembles and checks the ESP and GPT,
then builds the installer with the template's SHA-256. A standalone kernel
build without that digest cannot authorize installation. Use
`python3 tools/test_installer_media.py voryael-v0.7.1-pulsar-x86_64-installer.iso --inspect --work target/paired`
on the matching checkout and a new output directory to verify and extract
the paired inputs. See [reproduction](../filesystem-overhaul-progress.md#reproduction).

The `wlan` build script checks the hashes of three unmodified Intel API 72
runtimes, two PNVM inputs and the firmware license. Installer inspection
also checks the embedded bytes, [RustOS notices](../../LICENSES/RustOS.md)
and locked source archive. See [network tests](../wifi.md#reproduction).

## Kernel checkpoints

From the project root, choose a **new** evidence directory. Set `LIMINE_DIR`
to the directory containing the bootloader binaries. The full command needs
QEMU, KVM, OVMF, GNU binutils, a C compiler, Pillow, pycdlib and the disk
image tools. It exercises both the PVH text entry and native Limine boots.
For `--hardware`, build `./build_iso.sh --live` from the same sources
or pass its path with `--live-iso`. The USB boot and ATA write checks run
the packaged kernel.

```bash
python3 tools/check_kernel.py target/kernel-check --pvh --platform --iommu --hardware
python3 tools/test_native_run.py
python3 tools/test_zenith_app.py
```

See the [kernel ledger](../overhaul-progress.md#pulsar-kernel-checkpoints)
for the platform matrix, performance harness and evidence paths. The
assembly objects are private to each check. Serialize Make targets that
build different features against the same `target/release` archive.
The KVM platform gate runs the userspace clock probe across two CPUs,
with and without HPET. Its 32-vCPU case requires at least two allowed
host CPUs. The second `coretest` places all 31 APs on one host CPU
and the BSP on another, then restores the VM threads' original affinities.
For a separate preemption comparison, run
`python3 tools/bench_kernel.py CURRENT WORK --timing --compare-kvm BASELINE --cpus 4 --trials 3`
on an otherwise idle host. Both inputs are linked `native-run` kernels.
This tests non-yielding workers and records the user-visible tick boundary
and a non-overlapping same-tick control.

## Image tooling (`tools/`)

- `make_iso.py` — builds the ISO9660 image with an El Torito no-emulation boot
  entry. Pulsar development media are 128 MiB (Live) and 256 MiB (installer).
- `archive_iso.py` — verifies and atomically replaces the canonical ISO and
  aliases in the project directory and the archive. Unpublished development
  builds reuse the same versioned filenames; tagged releases remain immutable.
- `make_fat_image.py`, `make_fat32_image.py` — FAT test partitions.
- `make_ntfs_image.py` — NTFS fixture created with `mkntfs` and `ntfscp`
  (needed for the BIOS and UEFI disk-image builders).
- `make_fat_volume.py` — new disposable FAT32 image with a private redo
  trailer; requires `mkfs.fat`.
- `make_ext4_image.sh` — ext4 test partition via `mkfs.ext4` (used to validate
  the ext4 driver against a real filesystem).
- `data_image.py` — invokes the native Rust formatter on a new developer
  image. See [Live profiles](Filesystems.md#live-profiles) for USB provisioning.
- `repair_ext4.py` — checks and repairs a stopped installed image on a
  separate copy. Read the [recovery instructions](../filesystem-overhaul-progress.md#offline-repair)
  before using it.

## Orientation build flag

`VORYAEL_FB_FLIP` sets the compile-time framebuffer orientation for ISO builds:

```bash
VORYAEL_FB_FLIP=xy ./build_iso.sh   # x, y, or xy; omit for default
```

At runtime, F12 toggles orientation without a rebuild. See
[Graphics](Graphics.md) and [Getting Started](Getting-Started.md).

## Toolchain notes

For the Live ISO, use the [native Servo toolchain and pinned sources](../browser-port.md#build-and-verify).
Set `LIMINE_DOC_DIR` if your Limine distribution keeps `COPYING` and
`3RDPARTY.md` outside `$(limine --print-datadir)/../doc/limine`.

- Required tools: Rust (edition 2021), QEMU, GNU `as` and `ld`, Limine
  (`limine --print-datadir`), `mkfs.ext4`/`debugfs`, and `pycdlib`.
- The image builders link the host-target Rust static library with the red
  zone disabled and frame pointers enabled. The `x86_64-unknown-none`
  checks above compile separately. Use the linked image for QEMU.
