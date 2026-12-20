# Voryael Kernel

**Voryael v0.7.0 — Pulsar** is an x86_64 `no_std` monolithic kernel.
Rust owns subsystem policy. The assembly in `src/arch/x86_64/` provides
boot, interrupts, context switching and privilege transitions. Drivers are
linked into the image. See the [source map](../docs/wiki/Kernel.md) and
[architecture](../ARCHITECTURE.md#kernel-components).

## Execution and ownership

- `lib.rs` validates the boot entry and establishes memory, CPU state and
  interrupt destinations before starting hardware. Limine is the native
  path. Direct PVH is a separate single-CPU text smoke test.
- `cpu.rs`, `interrupt.rs`, `smp/` and `scheduler.rs` own CPU-local entry,
  guarded worker lanes and weighted scheduling. `sync.rs` pins ticket
  holders; `wait.rs` returns wake masks. See [locking and entry
  contracts](../INTERFACES.md) before introducing a blocking operation.
- `memory.rs`, `paging/`, `page_table/` and `allocator/` manage the boot
  layout, banked buddy trees, counted frames, supervisor permissions and
  slab-backed heap. See the [frame bank contract](../INTERFACES.md#lock-order-and-memory-ownership).
  `native/window.rs` maps reclaimable extents; `native/ipc.rs` owns
  independent service roots and copy-on-write children.
- `process.rs` tracks leases. `native/` owns user execution, thread groups,
  checked copies, grants and brokers. A stopped context may migrate. A
  shared root has one executing thread; independent foreground jobs can
  execute in parallel. See the [ABI](../docs/native-app-abi.md).
- `pci/` owns discovery, DMA mappings and the conditional VT-d path.
  `block.rs` selects storage, `fs.rs` mounts volumes and `setup/` handles
  installation, enrollment and authentication. Devices and desktop
  callbacks stay on the boot processor.
- `diagnostics/trace.rs` supplies `kstats`. `crash.rs` emits bounded
  fatal records; symbolize with the ELF matching the reported build ID.

## Build and verification

From the repository root, with the [build prerequisites](../docs/wiki/Build-System.md):

```sh
cargo test --locked -p voryael-kernel --test core
cargo build --locked --release -p voryael-kernel --target x86_64-unknown-none --features native-run
make -C kernel image-limine 'CARGO_BUILD_FLAGS=--locked --features native-run'
python3 tools/check_kernel.py target/kernel-check --pvh --platform --iommu --hardware
python3 tools/test_native_run.py
python3 tools/test_zenith_app.py
```

The freestanding compile requires a matching Rust target. The Limine Make
target links a host-target static library with the red zone disabled and
frame pointers enabled. Serialize different release variants that share
`target/release/libvoryael_kernel.a`. `check_kernel.py` requires a new
evidence directory; `--platform` requires KVM and OVMF. `--hardware`
requires a matching Live ISO for the USB boot and ATA width checks.
Build it with `./build_iso.sh --live` or supply `--live-iso PATH`.
See the [checkpoint ledger](../docs/overhaul-progress.md#pulsar-kernel-checkpoints)
for the measured matrix, benchmarks and remaining limits.
