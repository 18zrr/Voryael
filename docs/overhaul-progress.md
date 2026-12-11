# Project Rebirth progress

## Stage: Eclipse native installer

[Phase 10 — source audit, native port, artifacts and verification](eclipse-installer.md).
The following stage records retain the release identity and results of their own builds.

## Stage: installed applications and native SDK

The owner accepted the physical Intel deferral and authorized this stage
on the CPU and verified VirtIO paths. Native `8086:9bc4` blitter readback
and physical AX211 remain open. No version or remote change.

Pre-change baseline (`target/apps-stage/`): `base-build`, `base-test` (61
workspace tests), `base-qemu` (offline install, disk-only boot, authentication,
profile isolation and Servo). `base-installer.iso` and `base-live.iso` retain
the graphics-stage media. See [the applications audit](applications.md).

**Local implementation; owner acceptance pending.** Installed system packages
contain static ELFs. Each launch owns separate user page tables, private
frames, a guard page, PID and quotas. Active jobs, including the terminal's
children, do not borrow the Browser's suspended register frame. Start and
Explorer use the same launch checks as `run`. Version and remote are unchanged.

Gate tooling:

```sh
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export PATH="$PWD/target/storage-stage/host/usr/bin:$PATH"
python3 tools/package_sdk.py
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh
./build_iso.sh --live
python3 tools/audit_apps.py --links
/usr/bin/python3 tools/test_apps_stage.py target/update-stage/base/blank.img
/usr/bin/python3 tools/test_installer.py voryael.iso --safe-graphics --apps
/usr/bin/python3 tools/test_installer.py voryael.iso --uefi --safe-graphics --apps
/usr/bin/python3 tools/test_installer_media.py voryael.iso
live=voryael-v0.5.0-nebula-x86_64-live.iso
/usr/bin/python3 tools/test_graphics_stage.py "$live"
dbus-run-session -- /usr/bin/python3 tools/test_graphics_stage.py "$live" --hotplug
/usr/bin/python3 tools/test_graphics_stage.py "$live" --rendernode /dev/dri/renderD129
/usr/bin/python3 tools/test_desktop_storage.py "$live"
/usr/bin/python3 tools/test_servo_desktop.py "$live" --memory 1024 --cpus 4
for firmware in bios uefi; do
  /usr/bin/python3 tools/test_update_stage.py target/update-stage/base/blank.img --firmware "$firmware"
done
```

`tools/build_apps.py` uses clean pinned sources, a separate `--locked`
userspace workspace, and a bare-metal Picolibc/Clang final link. On this host
the source inventory has 10,960 paths; all 42 entries of `app-licenses.zip`
passed ZIP integrity checking. System and app ABI versions are independent.
The built installer is `voryael-v0.5.0-nebula-x86_64-installer.iso`
(`5f6f1a79be5b791f1f626840b8c02c5018f68f9e3ca78d33ab128892b3a30fe0`);
the Live fallback is `voryael-v0.5.0-nebula-x86_64-live.iso`
(`7e6ce8554c5ce4d2b551ab0e892ce2a3a3a4aedbfc5b81de89fd16d3e5e1cf81`).
Archive hashes matched the project copies.

* The locked workspace build and all 61 tests passed again.
* The installed gate starts with a **copy** of `0553a4…f0098`; it initializes
  only the blank updater extension and replaces the copy's kernel. It boots
  from disk with no installer, enrolls a disposable package public root in
  the test kernel, and keeps signing keys on the host. A separately built
  C SDK client executes from a signed package, checks its PID and
  denied write/network/launcher calls. A 12,009-byte input crosses two
  independent `upper` processes with 4 KiB backpressure. Profile redirection
  succeeds; writing to the package mount is denied.
* `gate4` verified nonblocking outbound TCP to a selected QEMU-host endpoint
  and denied the alternate port. Terminal read a real key for a foreground
  child; rendered color and a Greek glyph were checked in framebuffer pixels.
  Code saved/reopened UTF-8, switched tabs, found a match and undid an edit.
  Photos rejected truncated/oversized BMPs and produced the expected rotated,
  zoomed pixels. A cursor overlapping a sample pixel in an earlier run was
  identified in the framebuffer; the assertion now samples outside the cursor.
* Lua computed 28, Python 120 and Wasmi 42. A script without system/IO
  bindings, a refused Python import, read-only vs writable document grants,
  a CPU-bound Lua loop, unknown Wasm import, initial memory limit and fuel
  exhaustion were exercised. After failure the authenticated console remained
  usable. Removing/reinstalling a signed SDK package changed its executable
  visibility; removing the Photos system package persisted after reboot.
  The second account could neither see the owner's file nor re-enable Photos.

### Final installed and media evidence

* `target/apps-stage/gate6/guest.img` is the retained, stopped test disk;
  SHA-256 `2c2d4ab7981494a1bd9493b806dc243f917a6ee0a46a98c590a1a6785f2957a9`.
  The signed C package ran at PID 101; the backpressured `upper | upper`
  stages ran at PIDs 108 and 109. An external Rust program compiled against
  the unpacked SDK was refused window access by default, then presented
  the expected pixels and received a key under `--window`. The C network
  example sent an HTTP request, read the response and refused a different
  port. After foreground teardown, the existing Servo process rendered a
  new HTTP page from that endpoint.
* Start launched Terminal; completion and history recall were read back
  from the framebuffer. Explorer opened an account-owned BMP in Photos.
  Code composed and persisted `Ω`; a stale second tab could not replace a
  newly saved document. Wasmi's `doc_byte` returned `-13` with no grant
  and ASCII `84` with the selected document. A further cold boot confirmed
  owner reinstallation of `system:photos`. The transcribed launches and
  rendered frames are alongside the disk (`owner-serial`, `terminal-ansi.png`,
  `code-utf8.png`, `photos-rotated.png`).
* The deterministic kit is `target/apps-stage/voryael-sdk-abi-v1-x86_64.tar.gz`
  (`4663dfcbc394066740170f4925b2b2446c88c01f57ddc693b77b9fd00bde8118`).
  Independent ISO and ESP reads matched the 42-entry app notice archive
  (`79ddaa9fa34a55a3ee37dd4d8c523da023f9ae441e302c0f31bb59d291fca593`).
  The 1,075,200-byte app archive is embedded in the installed ELF on that ESP.
  A separate link-map audit reproduced all nine app ELFs byte-for-byte.
* The unmodified installer passed BIOS and OVMF offline installs, disk-only
  account login/lock/logout, private-profile isolation and safe graphics.
  On both firmware paths the bundled sample ran as each account, and a
  document created in Code from Start survived a reboot into safe graphics
  (`media-apps-bios.log`, `media-apps-uefi.log`).
  USB preferences, refusal of nonblank disks and missing entropy, and
  interruption before account publication passed. On the Live fallback,
  fenced VirtIO 2D, dual scanout, mixed DPI, tiling and firmware restoration
  passed. Desktop storage survived reboot/copy; the unknown disk was unchanged.
  Four-vCPU Servo passed guest HTTP, DOM input, HTML download/reopen, bookmarks
  and cold persistence.
* On a four-vCPU snapshot of the installed apps disk, Photos' rotated and
  zoomed pixels matched on the actual 1280×960 VirtIO scanout; closing it
  returned control to the console (`installed-virtio/photos-virtio.png`).
  The Live image also passed connector hotplug/removal/resize and two
  fenced VirGL clears, each reading back all 16 red pixels. QEMU's DRM
  render-engine counter advanced 18,923,112 ns across that exercise.
* The complete signed updater suite passed again with BIOS and UEFI trial
  boots (`update-bios.log`, `update-uefi.log`): verified HTTPS and interrupted
  transfer, offline stage and owner approval, package key rotation, interrupted
  bank writes and replay refusal. A failed trial left the old system
  bootable; authorized rollback preserved the replay floor, private data
  and Browser.

To inspect the retained apps test disk without writing to it:

```sh
qemu-system-x86_64 -m 1024 -cpu max -boot c -nic none \
  -drive file=target/apps-stage/gate6/guest.img,format=raw,if=ide,index=0,snapshot=on
```

The test accounts are the disposable ones in `tools/test_installer.py`.
Package enrollment applies only to the fixture; the distributable installer
contains no test key. The original two-account fixture (`0553a4…f0098`) and
previous updater demonstration (`3c7b48…14661`) retained their SHA-256 hashes.

Known limits: [foreground ABI](native-app-abi.md#installed-foreground-abi-v1)
and [app controls/runtime subsets](applications.md). This is not a POSIX
desktop session, CPython distribution, WASI implementation or physical GPU
verification. No release, commit, push or subsequent stage is authorized here.

## Stage: graphics and window layouts

**Physical Intel acceptance open.** Work is local to `overhaul/rebirth`,
Voryael v0.5.0 — Nebula. The desktop still composes in software. VirtIO
can present that desktop or execute a separate fenced VirGL clear; Servo
does not acquire a GL context. Firmware graphics remain the boot default.

### Upstream review

Pins are commit IDs, not release labels. Checkouts: `target/graphics-stage/src/`,
except anyOS in `target/radio-stage/src/anyos` (read sparse paths with `git show`).
Upstream examples/tests below are source evidence, not Voryael test results.

| Candidate and revision | Implementation, device boundary and tests | License / disposition |
|---|---|---|
| [brianmayclone/anyos](https://github.com/brianmayclone/anyos/tree/36f395bde2e9ad527e42374b2aa68167d49f4feb) `36f395bde2e9ad527e42374b2aa68167d49f4feb` | `kernel/src/drivers/gpu/virtio_gpu.rs` targets modern `1af4:1050`, creates contexts and 3D resources and submits command buffers. `drivers/gpu/virgl/src/lib.rs` actually emits surface, framebuffer and clear commands, with a `.drv` loader ABI and `libheap`/`libsyscall` dependencies. No in-file device acceptance test in those files. | First-party paths fall under Christian Moeller's MIT license. Protocol reference; no anyOS loader, kernel or library import. Existing `anyos-mit.txt` retained. |
| [rcore-os/virtio-drivers](https://github.com/rcore-os/virtio-drivers/tree/bd4e84647b620c12322363b8d85f3a6adb79bb02) `bd4e84647b620c12322363b8d85f3a6adb79bb02` | `src/transport/pci.rs` maps modern IDs starting at `1040`; GPU is device type 16. `src/device/gpu/mod.rs` implements 2D backing/flush, EDID **and**, at this pin, `ctx_create`, `resource_create_3d`, `submit_3d`. `examples/x86_64/src/{main,virgl}.rs` conditionally run a GL smoke test. HAL needs DMA ownership/transport; graph includes `safe-mmio`, `zerocopy` derive, `thiserror`, `enumn`, `log`, `bitflags`, optional `embedded-io`. | rCore MIT. Reference only; bounded Voryael split queue uses existing PCI, page allocator and deadlines. No Cargo dependency added. |
| [t4ce/TRUEOS](https://github.com/t4ce/TRUEOS/tree/825952860d58c89ec84dd5c20fee5cc77f55f889) `825952860d58c89ec84dd5c20fee5cc77f55f889` | `src/intel` programs forcewake, GGTT/PAT, render submission and display registers; coupled to its kernel and firmware/toolchain. `maxpix_tests.rs` checks shader metadata, not our hardware. `src/pci/mod.rs` deliberately presents TGL `9a49` as ADL-S `4680` to some consumers; `46a6` in `render/lrc.rs` does not establish a working ADL-P display path. | `lic/TrueOS.LICENSE` permits reference, not a port. Separate firmware and third-party notices in `lic/`. No source, shaders, firmware or ID substitutions incorporated. |
| [Asmodeus14/Nyx](https://github.com/Asmodeus14/Nyx/tree/aada3a71a40b65cfe55601864a443f47ac034d44) `aada3a71a40b65cfe55601864a443f47ac034d44` | `nyx-kernel/src/drivers/gpu/intel/mod.rs` includes Comet Lake `9bc4`, `PLANE_CTL/SURF`, GGTT, BLT ring tail, color fill and fence/readback exercises. `render/mod.rs` is a separate RCS path. `46a6` is absent from `probe`. Driver relies on Nyx PCI, frame allocator, time and spin mutex; kernel also depends on bootloader_api and x86_64. Upstream's hardware comments are not local evidence. | Root Apache-2.0 `License` and `NOTICE.md`; no overriding notice in the adapted Intel file. `kernel/src/display/intel.rs` credits the port. `LICENSES/Nyx-graphics.txt` records modifications and reproduces both texts. Included on Live as `nyx-gfx.txt`, and in `accounts.zip` on installer, installed ESP and signed system updates. No Nyx RCS, firmware, or other vendored trees. |
| [Smithay/smithay](https://github.com/Smithay/smithay/tree/18f064c34da9d5d4aa32f0ba44408e5934f2475c) `18f064c34da9d5d4aa32f0ba44408e5934f2475c` | `src/output.rs` has mode, location and scale (`change_current_state`); `src/utils/geometry.rs` tests geometry conversions. Optional DRM/GBM, udev, Wayland server and X11 backends are host OS integrations, not guest PCI display drivers. | MIT `LICENSE.txt`; no override found in these two files. Architecture reference only. |
| [leftwm/leftwm](https://github.com/leftwm/leftwm/tree/d652e2f4e4cdf0365ce3ac32e6cdbe3e7d5bd2f5) `d652e2f4e4cdf0365ce3ac32e6cdbe3e7d5bd2f5` | `leftwm-core/src/models/tag.rs` passes managed non-floating windows to `leftwm-layouts::apply`; its lockfile resolves `leftwm-layouts 0.9.1` with serde. `models/manager.rs` tests default layouts and screen matching. No device IDs or native modesetting there. | MIT `LICENSE.md`; no overriding license in those paths. Independent bounded grid; no X11, LeftWM runtime or layout crate imported. |

### Delivered interfaces and limits

- One secondary modern VirtIO display controller plus firmware VGA; activating
  it never resets the primary VGA. Guest validates capability bounds, queue
  completions and fence IDs. It transfers and flushes damaged scanout regions.
  VirGL exercises a separate 4×4 BGRA resource, context and command stream,
  transfers pixels back and checks all 16 before reporting a timed submission.
- Enabled-head enumeration, base EDID checksum, head selection, connector
  events, horizontal left/right arrangement, independent integer 1×/2×
  scales. To keep chrome and input reachable on unequal heights, both heads
  share the **shorter logical height**; unused scanlines are black.
  The resulting desktop must be at least 640×480 and at most 3840×2160.
  VirtIO backing is limited to 3,145,728 physical pixels (12 MiB) within
  the kernel heap; an oversized or too-short layout returns to firmware.
  One VirtIO head at a time can be paired with the firmware output. No
  fractional scale, arbitrary rotated arrangement, PCI surprise-removal
  guarantee, or simultaneous array of 16 driven VirtIO heads.
- Session-local tiling: grid per visible output, configurable 0–48 logical
  pixel gaps, stable slot order, float toggle, open/minimize/close reflow.
  Small surfaces leave excess windows floating. Restores pre-tile geometry
  and snap state within the current desktop; honors animation preferences.
  [Commands and keys](../INTERFACES.md#graphics-controls).
- Intel diagnostics are **experimental**, restricted to `8086:9bc4` at
  `00:02.0`. Inherited plane inspection does not set a mode. The offscreen
  legacy BLT test additionally needs `intel-blt-test` at boot, an unused
  ring, empty test GGTT entries, bus mastering already enabled and native
  identity DMA. It does not load GuC/HuC firmware. Bounded forcewake/fence
  waits and retained mappings on failure avoid reusing live DMA buffers.
  No native panel link training, GT reset recovery, RCS or Vulkan driver.
  The only host Intel adapter here is ADL-P `8086:46a6`, in use by i915;
  `/dev/vfio` has no assigned test group. No host driver was unbound and
  no raw host disk was used. Next hardware action: boot read-only Live media on a
  dedicated `9bc4` machine, record plane/BLT readback and timeout recovery;
  keep this stage open until verified or the limitation is accepted.

### Reproduction

`target/graphics-stage/base.iso` and `base-installer.iso` retain the
pre-stage images. The baseline locked build/tests and CPU desktop regression
passed. Measured baseline at 1280×800: idle 0.05, motion 0.13 vCPU seconds
per 3 wall seconds, respectively 0 and 180 cursor-only frames.

```sh
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
export PATH="$PWD/target/storage-stage/host/usr/bin:$PATH"  # local mtools
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh --live
./build_iso.sh
live=voryael-v0.5.0-nebula-x86_64-live.iso
python3 tools/test_graphics_stage.py "$live"
dbus-run-session -- python3 tools/test_graphics_stage.py "$live" --hotplug
python3 tools/test_graphics_stage.py "$live" --rendernode /dev/dri/renderD129
python3 tools/test_nebula_desktop.py "$live"
python3 tools/test_servo_desktop.py "$live" --memory 1024 --cpus 4
python3 tools/test_installer.py voryael.iso --safe-graphics
python3 tools/test_installer.py voryael.iso --uefi --safe-graphics
python3 tools/bench_desktop.py --frames "$live"
python3 tools/bench_desktop.py --frames --virtio "$live"
```

For an interactive QEMU session add `-vga std -device
virtio-gpu-pci,id=gpu,xres=1280,yres=960`. Start with `gpu on` in the
guest terminal. For VirGL, use `virtio-gpu-gl-pci` and a GL-capable QEMU
display backend. The test uses `egl-headless` on an explicitly selected
DRM render node; this is host rendering, not evidence of guest i915 support.

### Results and retained evidence

- Locked workspace build and all 61 tests passed before and after the
  changes. No workspace version or dependency change for graphics.
- `target/graphics-stage/drm-accounting`: QEMU held the i915 render node
  for `0000:00:02.0`. Two 4×4 red clears read back correctly. Fenced
  submissions took 3,779,311 and 1,773,992 guest TSC ticks. Host client
  render-engine accounting advanced 37,876,540 ns over the entire exercise
  (including display work); this is not isolated clear latency or FPS.
- `target/graphics-stage/primary-scale/`: verified exact 2× pixels on the
  firmware scanout with the secondary at 1×, then reversed layout and scale.
  `gpu-servo/tiled-browser.png` captures the native Servo start page on
  the VirtIO head with tiling enabled (four guest CPUs).
- Checked the Nyx notice and license against the actual Live image, installer
  archive (58 files) and embedded ESP. Locking a disposable installed session reset the
  secondary from a live desktop to a two-color disabled surface; authentication
  restored the CPU desktop. The initial installed safe-menu boot was refused
  by the installed command-line allowlist; added the exact safe command line
  and a dedicated installer regression. Installer build on this host requires
  the existing local mtools path shown above.
  Final SeaBIOS and OVMF offline installs both passed disk-only login, private
  profiles, session reset, Servo and the authenticated safe-entry GPU refusal
  (`final-install-bios`, `final-install-uefi`).
- `mixed` and `hotplug` passed: captured both physical outputs, checked
  clipped/scaled cursor movement and exact tile restoration, and used QEMU's
  display D-Bus `SetUIInfo` to connect head 1, select it, disconnect it and
  resize the remaining head to 1000×750. CPU desktop input and four-vCPU
  e1000 Servo regressions passed (`desktop`, `browser`).
  QEMU retained its default head when its sole connector was given 0×0;
  that case verified re-sizing on reconnect, not a fully disconnected device.
- Equivalent 1280×800 Settings scene, 180 input events at 60 Hz:

  | Run | Idle vCPU seconds / 3 s | Motion vCPU seconds / 3 s | Cursor-only frames (idle / motion) |
  |---|---:|---:|---:|
  | Pre-stage firmware | 0.05 | 0.13 | 0 / 180 |
  | Current firmware | 0.04 | 0.10 | 0 / 180 |
  | Current VirtIO 2D | 0.02 | 0.11 | 0 / 180 |

  `bench-cpu` and `bench-virtio` measure the QEMU vCPU thread; they exclude
  renderer-thread and GPU time. These single samples do not establish an FPS gain.
- Final Live SHA-256 `bb0094f18f123ed638f845bc5682bb5e4a9c065ff8d6065bedaa9b0bd2ae29a2`;
  installer `64c1e0d982bccb06bdaf811fee3de170d44bfd97d07deca488bf3f7c04d4ae48`.
  The local archive aliases match the project images.
- Pre-stage Live SHA-256 `b85dd98ba2bd25c0eb7510d0d145041196ee48496feceb37ae89c773cde7c9ec`;
  installer `2d6c05d7e7dae0ebe036573cbe25732212078fea9e1b0ed9af416da772c78707`.
  The old two-account baseline and updater demo retained their recorded hashes.

## Stage: updater and packages

**Local VM scope, Voryael v0.5.0 — Nebula.** The installed kernel verifies
package catalogs and release-review media; the host signs releases and
prepares boot candidates. The [operator guide](updater.md) describes the
trust model, disk records, package commands, Settings controls and recovery.
The default ISO does not trust a test key or enable an update server.

### Source and license review

Both source checkouts are under `target/update-stage/src/`. Neither project
was vendored, linked or used to produce signed inputs. Their tests were read
as design evidence, not counted as Voryael test results.

| Source pin | Code, dependencies, tests and applicability | License disposition |
|---|---|---|
| [awslabs/tough](https://github.com/awslabs/tough/tree/a2728e8596b9498acbd8cfe0ad7bceefc717eccf) `a2728e8596b9498acbd8cfe0ad7bceefc717eccf` (`tough` 0.24.1) | `tough/src/lib.rs::load_root` fetches successive bounded roots and verifies both old and new thresholds; `schema/verify.rs` counts distinct signing keys; `fetch.rs` and `io.rs` bound and digest targets. Examined `http.rs`, `transport.rs`, `target_name.rs` and tests `rotated_root`, `expiration_enforcement`, `raw_metadata_verification`, `target_path_safety`. Host client uses Tokio filesystem/runtime, `olpc-cjson`, AWS-LC and optional reqwest/rustls platform verification. Its transport has no Voryael network/USB or block interface. The fault-injection integration suite needs an external server. | `lib.rs`, `fetch.rs`, `io.rs` and the rotation, expiration and raw-metadata tests carry MIT OR Apache-2.0 SPDX headers. `schema/verify.rs`, `target_name.rs`, `http.rs`, `transport.rs` and `tests/target_path_safety.rs` have no contrary file notice; the crate declares MIT OR Apache-2.0 and includes both licenses. Root NOTICE credits Amazon. Reference only, including its repository fixtures. The Voryael format is not a TUF implementation. |
| [redox-os/pkgutils](https://github.com/redox-os/pkgutils/tree/1d2e4b6985f7b42bdb2e7de389fe31698fbedfb0) `1d2e4b6985f7b42bdb2e7de389fe31698fbedfb0` (workspace 0.3.3) | `pkgar/src/ext.rs::check_path` accepts normal path components. `pkgar/src/transaction.rs` stages filesystem objects using host paths, temporary names and Unix metadata. `pkg-lib/src/package_state.rs` tracks installed hashes, keys, dependencies and dependents. `pkgar/tests/transaction.rs::build_install_update_remove` builds, signs, installs, replaces and removes an archive; `pkg-lib/tests/integration_test.rs` includes install, update and XDG cases. These expect filesystem/Unix facilities, not the kernel's bounded volume grants. `pkgar-core` uses bytemuck, BLAKE3/Rayon and dryoc; library transport adds ureq/rustls; the workspace patches ring to a Redox git branch. Neither component provides a boot-device driver or validates this machine's GPT. | Root MIT notice credits the Redox developers. `pkgar` and `pkgar-core` declare MIT; `pkg-lib` inherits workspace MIT. No overriding file license found in the cited `ext.rs`, `transaction.rs`, `package_state.rs` or either test. Dependency licenses are separate; no Redox source, crypto backend, key or archive fixture is included. |

The `dryoc 1.0.0` and `memsafe 1.0.2` archives in the Redox lockfile
were also checked against their Cargo checksums; both declare MIT and
include a LICENSE. The patched ring revision is
`46fafb2ceef262fcda315f4efe33c2c0caa2dd65`. None are updater dependencies.

The target uses unmodified `ed25519-dalek 3.0.0` (crate VCS
`07bef73ff85998a206cd2cea7f2605c801d0d1c9`), `curve25519-dalek 5.1.0`
(`d0d2dd7863decd4db8e05d7c575c16cdca94b83b`) and `sha2 0.11.3`
(`9efc7ca3478f4618751e7ad3391f86e774d753f1`). Cargo.lock pins archive
checksums and build dependencies. Reviewed strict verification, scalar and
x86_64 hash backends. Both Dalek runtime crates use BSD-3-Clause and include
source-level credits (including Brian Smith in `scalar.rs`). SHA-2 is
MIT OR Apache-2.0. `tools/account_notices.py` walks the locked, non-dev
dependency closure, checks the reviewed license expressions, copies actual
license/NOTICE files and collects Dalek file credits. This includes the
derive crate's MIT/Apache texts and the Unicode-3.0 notice accompanying
`unicode-ident`'s tables. The archive accompanies the installer and installed
ESP; signed system bundles carry a replacement archive alongside the kernel.
No new copyleft runtime, system library, or Linux kernel was imported.

### Fixtures and reproduction

The baseline locked build and all 58 workspace tests passed. A BIOS
installation regression produced `target/update-stage/base/blank.img`
(SHA-256 `0553a4c17e7b495c0bc1ab37059f09b0b5bf374e2a6a51028c7ad020cc2f0098`):
two salted accounts, a private sentinel and working Servo. The integration
test copies it and creates ephemeral signing keys. No host disk or radio
passthrough is used.

```sh
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export PATH="$PWD/target/storage-stage/host/usr/bin:$PATH"
cargo build --workspace --locked
cargo test --workspace --locked
/usr/bin/python3 tools/test_update_stage.py target/update-stage/base/blank.img
/usr/bin/python3 tools/test_update_stage.py target/update-stage/base/blank.img --firmware uefi
./build_iso.sh
/usr/bin/python3 tools/test_installer.py voryael.iso
/usr/bin/python3 tools/test_installer.py voryael.iso --uefi
```

The separate pre-updater installer and Live fallbacks are in the project
and `/mnt/data/Voryael-files/All-iso`: `voryael-v0.5.0-nebula-pre-updater-x86_64.iso`
(`dda829bf9d2c59d28cdb7260239d80541fabbc734bd048e060fd1d26ca72e3af`)
and `voryael-v0.5.0-nebula-pre-updater-x86_64-live.iso`
(`b85dd98ba2bd25c0eb7510d0d145041196ee48496feceb37ae89c773cde7c9ec`).

### Results

* Locked workspace build and **61 tests** passed (58 baseline). The three
  added policy tests cover strict signatures, role/ABI mismatch, both
  freshness counters, expiry, truncation/tampering, unsafe file names,
  package dependencies and conflicts.
* The disposable migration accepted a localhost HTTPS release with an
  explicitly trusted test CA, refused the same endpoint without that CA,
  rejected a short transfer and left the base unchanged on cancellation.
  Settings independently verified an offline release on read-only USB and
  recorded owner approval after boot. Replaying the same build failed.
* A signed package delivered over local HTTPS and a subsequent offline
  catalog passed guest-side verification. Read-only file publication,
  individual removal/reinstall, rejection of a broken dependency, a
  second delegate at epoch 2, rejection of the old delegate, and stopping
  the VM during inactive-bank writes were exercised. After restart the
  previous manual remained readable. The second account could launch
  Browser but could not stage packages or read the first user's sentinel.
* A correctly signed unbootable kernel failed the trial. The tested
  recovery required the recorded digest; the old kernel booted with the
  current user files and Servo. Interruption after image replacement but
  before the host's final journal write was reconciled on the next command.
  The system sequence floor stayed at 1 after returning to legacy build 0.
  The migration/recovery suite passed with SeaBIOS and OVMF trial boots.
  On both runs, the account record and both complete private partitions
  matched the original immediately after promotion, and a file created
  **after** upgrading remained readable after rollback.
* On the separate Live fallback, the desktop storage edit/reboot/copy and
  unknown-disk tests passed, as did the four-vCPU e1000 Servo suite
  (navigation, DOM input, cold bookmarks, downloads and persistence).
  Installer media protection also passed: missing entropy and nonblank
  destinations refused, pre-publication interruption denied login and the
  unrelated disk was unchanged.
* The local installer `voryael.iso` and its archive alias have SHA-256
  `2d6c05d7e7dae0ebe036573cbe25732212078fea9e1b0ed9af416da772c78707`.
  Independent ISO and ESP reads matched all 57 license/credit files in
  `accounts.zip` (ZIP SHA-256 `9a727a23882c957727f5b7de77dedcdb0936184bb8d0eec7879b4b7e5936fb24`).
  The Browser ELF, Browser notices and home page are byte-identical to
  the baseline. The installer template has an empty package store and
  no enrolled root. Explicit root provisioning was checked on a copy.
  Both BIOS and OVMF offline installs of this ISO passed the disk-only
  authentication, session reset, private-profile and installed Servo checks.

A retained working upgrade is `target/update-stage/demo/installed.img`,
with its enrollment and recovery state in `installed.img.updates/` beside
it. Both accounts read the installed `manual/notes` package, while the
second account was denied access to the first user's private sentinel.
The demonstration includes `updater.png`, owner and second-user serial
transcripts, the signed bundles and read-only `packages.img`. The test root
is specific to these disposable fixtures. To inspect without changing the
demo disk, use the test accounts from `tools/test_installer.py` and boot:

```sh
qemu-system-x86_64 -m 1024 -cpu max -nic none -boot c \
    -drive file=target/update-stage/demo/installed.img,if=ide,index=0,format=raw,snapshot=on
```

Logs are in `target/update-stage/`. Tested system publication is
host-assisted and requires a stopped VM; the guest does not rewrite a
live physical ESP. There is no production channel, physical hardware
acceptance, public release, or change to `origin`.

## Stage: wireless and Bluetooth

**Open; no physical radio accepted.** Branch `overhaul/rebirth`, no release
or version change. Read-only host inspection (`lspci -nnk -s 00:14.3`,
`lsusb`, sysfs, ETHTOOL_GDRVINFO) identified AX211 `8086:51f0` rev 01,
subsystem `8086:4090`, with the SO/GF API 89 runtime. This is the first
target. The host's `wlan0` is up under `iwlwifi`; its isolated IOMMU group
12 has no VFIO device node. Host `hci0` is Intel `8087:0033`, USB interface
0 `e0/01/01`, bound to `btusb`; the USB node is not writable by this user.
Neither device was detached. QEMU here provides e1000 and xHCI but no AX211
or Bluetooth controller model. Host inventory is not Voryael driver evidence.

### Source and license review

Checkouts in `target/radio-stage/src/` are local audit inputs. No upstream
test is counted as a Voryael test.

| Candidate and exact revision | Reviewed code, dependencies, tests, decision |
|---|---|
| [anyOS](https://github.com/brianmayclone/anyos/tree/36f395bde2e9ad527e42374b2aa68167d49f4feb) `36f395bde2e9ad527e42374b2aa68167d49f4feb` | `kernel/src/drivers/network/{iwl_wifi,ath_wifi,rtl8188eu}.rs`, `net/wifi.rs`, `crypto/wpa2.rs`, `drivers/bluetooth/{usb_transport,hci,l2cap}.rs`. Intel family IDs include `8086:51f0`; the firmware loader and TX do not implement a working Intel transport. Qualcomm examples include `168c:003e`; USB Realtek `0bda:8179` is a different device. BT matches `e0/01/01`; the OUT helper does not pass command bytes to USB, and `send_acl` is a stub. Drivers depend on the anyOS kernel PCI/MMIO, USB, VFS and scheduler APIs; the kernel manifest also depends on CoreFS crates, serde and bincode. KUnit is optional; no RF or secure-pairing acceptance found for these paths. Reviewed Rust files use the root Christian Moeller MIT license. Retain the prior ID table and MIT notice; no upstream supplicant or controller port. See [firmware and ID details](wifi.md). |
| [RustOS](https://github.com/RustOS-Dev/RustOS/tree/13da1511b819006b231795f96184be3968767b49) `13da1511b819006b231795f96184be3968767b49` | Native `src/drivers/wifi/iwlwifi/{mod,trans,mvm,fw}.rs`: integrated `51f0` and discrete `2725` have different initialization; command layout checks and ALIVE receive path. `src/usb/btusb.rs` has Intel bootloader/operational SFI and DDC handling. `crates/wlan` uses SHA, HMAC, AES-KW, PBKDF2, P-256 etc.; `crates/bt` uses AES, CMAC and P-256. Inspected SAE agreement, wrong-password and reflection tests and HCI/ACL tests. Root license is GPLv2 text; root and both crate manifests say GPL-2.0-or-later. No permissive override found in reviewed transport/SAE files. Reference only, no code, firmware, LinuxKPI or linked dependency taken. |
| [ieee80211-rs](https://github.com/Frostie314159/ieee80211-rs/tree/a2690f6015327f53e3d5c572d18e34f547c40e13) `a2690f6015327f53e3d5c572d18e34f547c40e13` | `src/elements/rsn.rs`, `src/crypto/{eapol,crypto_header}.rs`, tests for RSN elements, EAPOL, key management and no_std. `scroll`, bitfields, MAC/TLV/LLC parsing; optional crypto pulls a different RustCrypto version set. MIT OR Apache-2.0 in manifest and root licenses; no overriding notice found in reviewed files. No device ID or transport. No code copied: a small fixed PSK/CCMP policy avoids enabling suites the caller cannot enforce. |
| [trouble](https://github.com/embassy-rs/trouble/tree/7bc1aea52117a454bf70919fd6281227357fc1f5) `7bc1aea52117a454bf70919fd6281227357fc1f5` | `host/src/security_manager/{mod,crypto,pairing/*}`, `host/tests/{l2cap,gatt}.rs`. The L2CAP test uses two HCI adapters. Apache-2.0 OR MIT; no differing license found on those files. Async BLE **host** using `bt-hci`, Embassy time/sync, heapless, optional Embassy crypto; no PCI/USB controller match, transport firmware, classic audio or classic HID. Deferred: no Voryael bidirectional ACL transport or Embassy time/crypto adapter. No import. |
| [smoltcp](https://github.com/smoltcp-rs/smoltcp/tree/7de37764f793ad70c44096d746f9f8715496709b) `7de37764f793ad70c44096d746f9f8715496709b` | `src/phy`, `src/iface/interface` and its IPv4 tests, managed/heapless/cfg-if dependencies. 0BSD. Implements IP over a supplied device, no chipset driver or RSN. No upgrade or modification: existing locked `0.12.0` archive SHA-256 `dad095989c1533c1c266d9b1e8d70a1329dd3723c3edac6d03bbd67e7bf6f4bb` (crate VCS metadata `d2d647090d544b1e7c142571da9d55f7280f664b`, marked dirty by publisher). |

Also inspected OpenBSD `sys/dev/pci/{if_iwx.c,if_iwxreg.h,if_iwxvar.h}` at
`ca12881fd0f197da459a5e93b9f67b996766066b`. These files include ISC-style
and/or explicit Intel BSD/GPL alternative notices. `iwx_ctxt_info_gen3_init`
shows contiguous image-loader memory, section lists, command/receive rings
and peripheral scratch/index addresses needed **before** starting the MCU.
It depends on BSD bus_dma/net80211. No source imported. This is a permissive
reference for the next transport increment; Voryael currently owns single
4 KiB DMA pages, not an arbitrary contiguous firmware-segment allocation.

The new WPA2 workspace code uses unmodified `hmac 0.13.0`
(`0236c8eb50098dd7f277a71ab89caaeb1e7314df`), `sha1 0.11.0`
(`2f00175af936de46b3ddefe65c4de93cb4e876e4`), `pbkdf2 0.13.0`
(`eba9411513ca5a7c86d41b111106a140302a808b`) and `aes-kw 0.3.1`
(`a61a8a2dbcae19f1c0a5478f02a82a528f6d1a18`). All MIT OR Apache-2.0,
with exact transitive archive checksums in `Cargo.lock`; uses BSD-3-Clause
`subtle` for MIC equality and `zeroize` for retained PMK/PTK/GTK buffers.
These new protocol dependencies are in `network_driver`, not linked into
the ISO kernel. The independent HCI implementation is based on Bluetooth
Core Vol 4 Parts B and E; no Bluetooth firmware is distributed.

### Implemented and exercised

* Exact AX211 PCI/subsystem preference, BAR0 CSR revision probe, bounded
  runtime and PNVM TLV intake in graphical Live, normal installer and installed
  modes. Unmodified `linux-firmware-intel 20261124-1` `iwlwifi-so-a0-gf-a0-89.ucode`
  SHA-256 `fb3025e8033cd3e5a2872f3edbd475dc7d8a046041def6aae01e8db8cc6f3795`
  and `iwlwifi-so-a0-gf-a0.pnvm`
  `1597d11ad821a8e0c313c8bcac6201522407b10f60c78740bc057fac7f148d62`.
  WHENCE attributes both to Intel's binary redistribution license;
  `iwl-license.txt` and `anyos-mit.txt` accompany them on ISO and ESP.
* Initial PSK/CCMP descriptor-v2 exchange produces M2, verifies M3 and
  yields TK, GTK, RSC and M4. The pending state is consumed once. Independent
  Python hashlib/HMAC and AES key-wrap vector; tests include wrong password,
  MIC, peer, replay, nonce, malformed lengths, wrap integrity, missing
  entropy, incompatible cipher/AKM and PMF refusal. This is **protocol
  code**, without supplicant timers/rekey, hardware key installation or a
  CCMP traffic path. It neither requests credentials nor opens a port.
* xHCI class OUT and interrupt IN for legacy USB HCI interface 0. One
  outstanding opcode per slot, checked completion and status, bounded wait,
  controller-limited five-second passive extended scan, report-length checks
  and detach cleanup. Terminal `ble [scan]` and Settings → Devices show
  status and report count. Tests cover no automatic scan, command ordering,
  failure, stale opcode, truncated event/report, scan completion and restart.
  No hardware-received advertising report or pairing result yet.
* Control Center's existing network row opens Settings → Network. It
  reports wired state, PCI inventory and AX211 boot files. Installer `W`
  inspects inventory; `N` remains optional wired DHCP. There is no Wi-Fi
  password entry, fake signal strength, remembered network or credential log.

Baseline and final commands (logs under `target/radio-stage/`):

```sh
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export PATH="$PWD/target/storage-stage/host/usr/bin:$PATH"
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh --live
./build_iso.sh
live=voryael-v0.5.0-nebula-x86_64-live.iso
/usr/bin/python3 tools/test_wifi_discovery.py "$live"
/usr/bin/python3 tools/test_servo_desktop.py "$live" --cpus 4
/usr/bin/python3 tools/test_hardware.py target/radio-stage/live.bin --live-iso "$live"
/usr/bin/python3 tools/test_installer.py voryael.iso
/usr/bin/python3 tools/test_installer.py voryael.iso --uefi
```

Baseline: locked build, 53 workspace tests, three AX200 discovery boots
and four-vCPU e1000 Servo suite passed. Final locked build and **58 tests**
passed. The xHCI HID/hub/storage, NVMe and ATA suite passed against the
extracted Live kernel. `servo_network_test.verify_guest_fetch(...,webview=True)`
with the packaged Browser passed the wired HTTP→HTTPS redirect and rejected
untrusted, wrong-name and expired certificates. The first revised installer
boot refused its new module flag; both dedicated kernel allowlists now accept
the exact new entry and its legacy equivalent while retaining the restricted
diagnostics entry.

The final three discovery boots checked missing, truncated and intact AX200
and AX211 inputs, secondary-bus PCI enumeration and refusal of `ble scan`
when no USB HCI device existed. The final four-vCPU e1000 Servo desktop suite
passed including guest HTTP, downloads, disk persistence and cold restart.
Independent ISO9660 and FAT reads matched both AX211 files and both license
notices byte-for-byte against the repository. Archive ISO hashes match.
The rebuilt default ISO passed **both BIOS and OVMF offline installs** to
explicitly selected disposable ATA images, then disk-only login, isolation,
lock/logout and installed Servo. Installer `W` opened the offline status
page with the intact AX211 files; a separate e1000 boot acquired a DHCP
lease only after `N`.

`tools/test_radio_passthrough.py "$live" --wifi 0000:00:14.3` and the
separate `--bluetooth 3-10` invocation both correctly refused the current
host-owned devices **before QEMU launch**. The positive branches are not
validated: on dedicated devices they check the CSR revision and firmware
intake, or a responding controller and at least one actual advertising
report. They never bind a host driver or attach a disk. These are bring-up
checks, not Wi-Fi association or Bluetooth pairing gates.

Installer SHA-256 `dda829bf9d2c59d28cdb7260239d80541fabbc734bd048e060fd1d26ca72e3af`;
developer Live `b85dd98ba2bd25c0eb7510d0d145041196ee48496feceb37ae89c773cde7c9ec`.
Rollback: `voryael-v0.5.0-nebula-pre-radio-x86_64.iso`
`e80113a0eca9dd25665d70b0ed6c9e33ab7d6fcc025ecbf7985c9f476d3bd6fa`
and `voryael-v0.5.0-nebula-pre-radio-x86_64-live.iso`
`93c44eb8880cb597db47554b2b5918191216b55a1c5b53025aa6c4ecb0136f07`
are preserved locally and in `/mnt/data/Voryael-files/All-iso/`.

**Next hardware gate:** a dedicated AX211 or explicitly assigned VFIO group,
a configurable test AP, a transferable USB HCI controller and a pairing
peer. Verify Gen3 DMA/interrupts/firmware ALIVE, SKU-specific PNVM, RF-kill
and regulatory channel policy before scanning/transmitting; then actual
association, key installation, replay rejection, DHCP/DNS/HTTPS and Servo
with Ethernet removed, followed by reconnect and coexistence. No SAE/PMF,
hidden-network connect or protected credential store is offered. Bluetooth
needs cold firmware transport where required, real scan reports, ACL/L2CAP
and authenticated LE Secure Connections before any profile, bonds or
reconnect are supported. No classic HID/audio. Stage remains open.

## Stage: installer media, accounts and Disks

On `overhaul/rebirth`, the default ISO now boots a dedicated graphical
installer. No login, desktop, command shell, native program dispatcher or
Browser runs on that boot path. The diagnostics entry uses the same kernel
without an installable module. `./build_iso.sh --live` builds a separately
named developer Live image. The pre-stage image is preserved locally and in
`/mnt/data/Voryael-files/All-iso/voryael-v0.5.0-nebula-storage-x86_64.iso`,
SHA-256 `aeaac1b01888c98971c2e924f8374fda2800253d460bfa9f874f11acea9cb743`.

### Source review and notices

| Candidate | Inspected source, dependencies, tests and reuse |
|---|---|
| [redox-os/installer `16d39fe`](https://github.com/redox-os/installer/tree/16d39fe1f20f15fc97fa3aaa216ac7e449637d41) | `src/installer.rs` builds protective MBR, BIOS, EFI and RedoxFS partitions and populates an ESP; `gui/src/sys/redox.rs` uses the sudo scheme. `test.sh` starts a QEMU q35 VM. Uses `fatfs`, `gpt`, `redoxfs`, `pkgar`, `redox-pkg`, Redox syscalls and optionally FUSE; not a device driver. Inspected files fall under root MIT (Redox OS, 2017). No code copied. Our builder uses host tools on regular files and copies a prepared GPT image offline. |
| [google/gpt-disk-rs `75ce855`](https://github.com/google/gpt-disk-rs/tree/75ce85540b3c2bfb762f66b79272bd1e2c654298) | Same source, subcrate licenses, CRC/header/layout tests and dependency review as in the storage stage below. Reused our native bounded GPT selector for Disks and profile mounting. No upstream import or modification. |
| [redox-os/users `de8f9f9`](https://github.com/redox-os/users/tree/de8f9f9c87411871903b778519c8b264afe1df5b) | `src/lib.rs` handles passwd/group/shadow, verify, blank and unset passwords, and child login commands; inline tests and `tests/etc` fixtures. Depends on `libredox`, `thiserror`, optionally `rust-argon2`, `getrandom` and `zeroize`. Root MIT (Jose Narvaez, 2017); no overriding license in reviewed module. No code copied; no empty password or root login. |
| [redox-os/userutils `0296a68`](https://github.com/redox-os/userutils/tree/0296a68c2336582ff602ce30f7e09323df94cf0f) | `src/bin/login.rs` verifies credentials before starting a command, alongside `passwd`, `su`, and group tools. Uses `redox_users`, `libredox`, schemes, terminal and `clap`; manifest patches `redox_syscall`. No separate end-to-end login gate found in this checkout. Reviewed login source falls under root MIT (Redox developers, 2016). No import, shell-launch or privilege-elevation port. |
| [RustCrypto/password-hashes](https://github.com/RustCrypto/password-hashes/tree/b1e0ad6fe229b1ba74e4696c7359ab45d7e931f0/argon2) | Reviewed checkout `b26f94fc39afe15839caef7d5dd1a505f2d10a4a` and **used unmodified crates.io `argon2 = 0.6.0`**, whose `.cargo_vcs_info.json` pins `b1e0ad6fe229b1ba74e4696c7359ab45d7e931f0`. `src/{lib,params,block}.rs`, `tests/{kat,phc_strings}.rs`. MIT OR Apache-2.0. Default features off; `alloc` and `zeroize` on. No OS RNG, Rayon or PHC-string parameter parsing in the verifier. Linked dependencies include `blake2`, `digest`, `base64ct`, `cpufeatures` and the buffer/array crates in `Cargo.lock`. Separate constant-time comparison uses BSD-3-Clause `subtle`. `tools/account_notices.py` packages license texts as `accounts.zip` on the ISO and ESP. |

These are not PCI/USB device matches; no upstream test suite is counted as a
local hardware result. ATA inspection uses primary-master IDENTIFY. USB
settings use the existing xHCI bulk-only mass-storage transport, LUN 0.
No new Linux, Redox, GPL or MPL kernel component is linked.

### Installation and limits

* `build_installer.sh` builds two kernel binaries. The payload is a 192 MiB
  disk image with Limine BIOS stages, FAT32 ESP (`EFI/BOOT/BOOTX64.EFI`),
  Browser, home page, notices, account partition and two private v5 volumes.
  The ISO includes that image as a module. The menu exposes no desktop entry.
* English and Spanish prompts and US QWERTY/Colemak input. Some diagnostics
  remain in English. Network is off by default; `N` requests e1000 DHCP.
  Inspection precedes selection: type the displayed serial and then `ERASE`.
  The guest rechecks identity and reads **every sector** for blankness.
  Only a 192 MiB, 512-byte-sector ATA primary master is accepted.
  No resizing, existing-disk conversion, NVMe destination or dual boot.
* Each nonzero payload sector is copied, the disk is flushed, and every
  sector is compared with the source. User volume ownership is committed
  before the account sector is published and flushed. An incomplete disk
  is not resumed or automatically erased: keep it for diagnosis and restart
  on a fresh blank disk.
* One or two named accounts, UID=GID 1000 and optionally 1001. A fixed-size
  record contains bounded names, independent RDRAND salts and Argon2id v19
  verifiers (19 MiB, 2 iterations, one lane). Unsupported entropy refuses
  setup before writing. There is no password reset, admin login, user
  management CLI, volume encryption or offline tamper protection.
* Only the authenticated user's v5 volume is mounted, with root directory
  owned by that UID/GID and mode 0700. `lock` / Super+L stops shell, app and
  desktop input dispatch until the **same UID** authenticates. `logout`
  restarts the installed kernel and returns to login. Disks in Start or
  Terminal inspects ATA identity and validated GPT ranges without mutation.
* `python3 tools/make_installer_prefs.py new.img` provisions a new 1 MiB
  USB preferences image and prints its ID. Attach as an xHCI USB disk; use
  `L` or `S` and enter the ID each time. The only writable data is one
  sector with language/layout and a fixed status code. No user text, password,
  account name or desktop state goes to this device. Optical, duplicate-ID
  and write-protected profiles are not writable.

### Verification

Baseline and final: `cargo build --workspace --locked` and
`cargo test --workspace --locked` (53 passed); baseline desktop edit, save,
reboot, copy and unknown-disk preservation passed. QEMU gates use regular
disposable images, `-cpu max`, 1 GiB RAM and no network:

```sh
./build_iso.sh
python3 tools/test_installer.py voryael.iso
python3 tools/test_installer.py voryael.iso --uefi
python3 tools/test_installer_media.py voryael.iso
```

| Gate on final ISO | Observed result |
|---|---|
| Cold install, BIOS and OVMF | Both default boots entered the installer; both installed to newly created zero-filled images with no NIC. `sfdisk --verify` passed. With the ISO absent, both booted to login. Both users' independently salted verifiers matched host OpenSSL Argon2id output. |
| Authentication, lock and logout | Wrong password denied; Alice created and read a private file. Blair's valid credentials could not unlock Alice's session. Alice unlocked and read the same file. Logout rebooted to login. Blair logged in and could not resolve Alice's file. The installed Browser rendered the Servo start page in both firmware tests. |
| Target protection and interruption | A target nonzero only in the final sector was refused without changing its digest. An attached unrelated disk retained its SHA-256. Stopping QEMU during verification and booting the partially installed disk produced “Installation incomplete”, not a desktop or shell. |
| USB preferences | Actual emulated xHCI bulk storage, cold save/load and read-only rejection. Host comparison found exactly the expected sanitized preference record; the header and every byte outside the designated sector were preserved. |
| Settings and diagnostics | Saved Spanish/Colemak and the disk-inspection status; reloaded from write-protected USB after a fresh boot. With an e1000 NIC attached, DHCP acquired a lease only after `N`. A test menu booted the packaged diagnostics entry and kernel: inspection worked, while Enter, network and USB-save keys did not enter those workflows. |
| Profile ownership and modal input | Independent host reads found v5 root mode 0700 and matching UID/GID 1000 and 1001. Escape, Alt+Tab and F1 left the locked framebuffer byte-identical; only successful owner authentication resumed dispatch. |
| Missing secure entropy | With QEMU `-cpu max,-rdrand`, setup refused account creation before destructive confirmation. Target and unrelated-disk hashes were unchanged. |
| Developer fallback | `./build_iso.sh --live` produced the separately named image. Its desktop persistence, four-vCPU Servo suite (including downloads and cold bookmarks), and `test_hardware.py` USB/NVMe/ATA regressions passed. |

During bring-up the harness initially waited for an LF-only serial prompt;
the guest emits CRLF. Correcting the matcher allowed testing to proceed.
No install was attempted on a host block device. The guest treats firmware,
boot media, the kernel and CPU entropy as trusted; these are session
authorization tests, not protection against someone modifying the disk offline.
Broader disk layouts or other physical devices need their own acceptance gates.

Final ISO SHA-256:
`e80113a0eca9dd25665d70b0ed6c9e33ab7d6fcc025ecbf7985c9f476d3bd6fa`.
Both canonical names match in the project directory and in the ISO archive.
Packaged installer kernel build ID `dc4502d05515bb2cd0299da057191a47a9198827`;
installed kernel build ID `6ddfb12ef6f007f0eee73322dce176a6cb03e504`.
Both notice archives were extracted from the payload ESP and passed ZIP CRC checks.
Hardware outside QEMU and dual boot remain unverified.

## Stage: storage

Local `overhaul/rebirth`, **Voryael v0.5.0 — Nebula**. The baseline was
the hardware-stage Live ISO (`67a230d8faec8f1de44e7b1c670421a30a125f0d50fbfc70882e1d97a54037fb`).
The locked build, workspace tests, desktop storage and four-vCPU Servo tests
passed before storage integration. Work and verification used regular image
files and emulated devices, without host disk passthrough.

### Source and license review

Pins are review inputs, not dependencies. These libraries match on-disk
structures through caller-supplied I/O, not PCI or USB device IDs. The guest
uses its existing ATA/NVMe selection and `BlockDevice`. No candidate source,
patch, test image or data table was incorporated; no new third-party notice
is shipped. Upstream tests below were inspected, not run or counted as local
evidence.

| Candidate and pinned revision | Implementation, dependencies and tests | License scope and decision |
|---|---|---|
| [rafalh/rust-fatfs](https://github.com/rafalh/rust-fatfs/tree/38b3a7950bf0e765e34286d1dfe76c519ee347e2) | `src/{boot_sector,table,dir,file,fs}.rs`: FAT12/16/32 geometry, allocation, directory updates and file I/O over a seekable stream. `bitflags`, `log`, optional `chrono`. `tests/{flush,fsck,rename,write}.rs` cover distinct host I/O paths. | Reviewed modules under root `LICENSE.txt`, MIT (Rafał Harabień, 2017); no separate license header there. Upstream edits are broader than the journaled subset. Kept the native FAT reader and added a bounded redo writer. |
| [antimatter-studios/rust-fs-ntfs](https://github.com/antimatter-studios/rust-fs-ntfs/tree/1bd288479317eebe5b59a1d5cc5f2eb7456487dd) | `src/{volume,file,logfile_write,logfile_replay}.rs` include real writes and replay. Volume I/O uses `std` synchronization; dependencies include `rust-fs-core`, `libc`, Serde, `sha2`. Tests include allocation bounds, hibernation, replay ordering and log writes. | Package MIT OR Apache-2.0. `NOTICE` separately identifies Windows-derived `src/upcase-canonical.bin` and `src/logfile-canonical-12k.bin`; `vendor/ntfs` is Colin Finck's dual-licensed test-only reader, patched as described in `vendor/ntfs/PATCHED.md`. None imported. Kept a native read-only parser rather than bringing the host stack or accepting an unverified write path. |
| [arihant2math/ext4plus](https://github.com/arihant2math/ext4plus/tree/382b9e0a65a4b5155015992aee74ff2a798764f8) | ext2/3/4 reader/writer; `src/journal.rs` loads a JBD2 block map for reads. `src/transaction.rs` stages changed blocks in RAM and installs home blocks on commit. Staging/drop tests exercise visibility; they do not establish durable atomicity across power loss. Uses `async-lock`, `async-trait`, `maybe-async`, `bitflags`, `crc`, optional `spin`. | Root MIT OR Apache-2.0; `reader.rs` and `journal.rs` carry Google 2024 dual-license headers; `transaction.rs` falls under package licensing. Source reviewed at the pin; LFS test payloads unavailable in checkout. No journal-writing or replay claim carried over to Voryael; keep journaled ext4 volumes disabled. |
| [redox-os/redoxfs](https://github.com/redox-os/redoxfs/tree/581378a4d6f4e2750478c1d010a65cdaca24cf03) | `src/{block,header,transaction}.rs`: RedoxFS block references, write cache, allocation changes and generation-indexed header ring. Format-specific disk I/O; dependencies include `redox_syscall`, `seahash`, `zerocopy`, AES/XTS and Argon2. `tests/tests.rs` exercises create/remove, rename and mounted read/write workloads. | Inspected modules governed by root `LICENSE`, MIT (Jeremy Soller, 2016). Used for design comparison only: RedoxFS headers and allocation model are incompatible with v5. [Snapshot decision](../DECISIONS.md#rebirth-storage-retain-v5-and-defer-persistent-snapshots). |
| [google/gpt-disk-rs](https://github.com/google/gpt-disk-rs/tree/75ce85540b3c2bfb762f66b79272bd1e2c654298) | `gpt_disk_io/src/{block_io,disk}.rs` and `gpt_disk_types`: block I/O, GPT headers, CRCs, partitions and protective MBR. Dependencies include `bytemuck`, `crc`, `uguid`, `ucs2`. `gpt_disk_io/tests` includes header, CRC, MBR, layout and partition-array tests. | Google dual MIT OR Apache-2.0 file headers; separate license copies in `gpt_disk_io`, `gpt_disk_types` and `uguid`. Kept a read-only selector on the existing sector trait, requiring matching primary/backup metadata before exposing a partition. |

### Installed behavior and rollback

The [filesystem guide](wiki/Filesystems.md) documents boot selection, mount
paths, permissions and the FAT trailer. Only the explicit, provisioned FAT32
subset is writable. NTFS/ext4 writes, partition editing, general Windows
or journaled ext4 mounts, and persistent snapshots are unavailable.

Clean v5 media need no migration. New journal headers retain the additive
checksum at bytes 24–27, put `CRC1` at 28–31 and store a full transaction
CRC-32 at 32–35. Replay checks all destinations and records before any
home write. An old untagged header with zero reserved bytes still uses the
legacy checksum. This protects transactions, not long-term file contents.

For rollback, keep an offline byte-for-byte copy of the original disk, then
mount the working copy. After interruption, finish replay and flush with
the new kernel before booting the fallback on a clean volume; if replay is
refused, retain the failed image and use the offline copy. Do not repair or
format the original. `test_rebrand.check_disk` verified an older kernel's
notes and preferences through two new-kernel boots and an old-kernel boot
on the same disposable image. No conversion or restore was required.

### Local acceptance and artifact

| Gate | Evidence |
|---|---|
| Build and transaction tests | `cargo build --workspace --locked`; `cargo test --workspace --locked`: 53 passed. Includes mount-path boundaries, v5 full-disk and interrupted saves, directory updates and CRC rejection before replay. |
| FAT32 interruption and replay | `cargo test --locked -p voryael-fs --test fat_recovery -- --ignored --nocapture`: cut a growing replacement at every sector write/flush, for write-through and buffered media (budgets 0–22 each). Remount exposed only the old or new bytes. `mtype` agreed, an unrelated file survived, and `fsck.fat -n` passed after each cut. This models sector writes and honored barriers, not torn physical sectors. |
| Guest and independent readers | `tools/test_storage_stage.py`: GPT-selected FAT create/replace/rename/delete/sync and cold readback; preserved a second file on full media; refused mismatched FATs and corrupt backup GPT. `mdir`, `mtype`, `fsck.fat` checked guest output. Genuine `mkntfs` and `mkfs.ext4` images: resident/nonresident NTFS data and ext4 contents compared with `ntfscat`/`debugfs`; `ntfsfix -n` and `e2fsck -fn` checked the fixtures. Write attempts, hibernated/dirty NTFS and dirty/journaled ext4 were denied, with image hashes checked. |
| Regressions | Fresh BIOS and UEFI disk images booted with v5 and three read-only fixture mounts. `test_hardware.py` passed xHCI input/optical media, timeout/fallback and NVMe persistence; `test_core.py` passed 1/2/4/8 CPU and fault-report gates. Native app ABI, desktop save/copy/reboot and four-vCPU Servo passed, including downloads, persisted bookmarks and reopening a saved HTML file. Physical disk power loss and physical hardware remain unverified. |

The negative suite also checks unprovisioned FAT write refusal, malformed
NTFS fixups and attribute lengths, a nonempty NTFS log on a clean-flagged
volume (located independently by `ntfscluster`), and invalid ext4 group geometry. An
unsupported root extent depth caused a controlled directory-read failure.
Refused images were byte-identical after guest shutdown.

To repeat the storage gates, use a Python environment with `pycdlib` and
Pillow, QEMU/Limine, `sfdisk`, dosfstools, mtools, ntfsprogs and e2fsprogs.
With `KERNEL` pointing to `KERNEL.BIN` extracted from the Live ISO:

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo test --locked -p voryael-fs --test fat_recovery -- --ignored --nocapture
python3 tools/test_storage_stage.py "$KERNEL"
python3 tools/test_hardware.py "$KERNEL"
python3 tools/test_core.py "$KERNEL"
python3 tools/test_desktop_storage.py voryael.iso
python3 tools/test_servo_desktop.py voryael.iso --cpus 4
```

Storage Live ISO: `voryael-v0.5.0-nebula-x86_64.iso` (also `voryael.iso`),
SHA-256 `aeaac1b01888c98971c2e924f8374fda2800253d460bfa9f874f11acea9cb743`,
kernel build ID `79032afa1b57e12a1fed97deb1da69149890b587`. Both archive
copies in `/mnt/data/Voryael-files/All-iso/` match. The hardware fallback
is `voryael-v0.5.0-nebula-hardware-x86_64.iso` in that directory. The packaged
Browser ELF and notices archive match the fallback byte-for-byte.

## Stage: xHCI and NVMe

Local `overhaul/rebirth`, **Voryael v0.5.0 — Nebula**. The baseline was
the core Live ISO, SHA-256 `bd9f11991f38561a2189a74eda36c1fdf3fa62dea4d891fc1416d0a3f217fd57`.
Before driver changes the locked build/tests, ATA desktop storage, UHCI
pointer and four-vCPU Servo tests passed. The core fallback is preserved as
`/mnt/data/Voryael-files/All-iso/voryael-v0.5.0-nebula-core-x86_64.iso`.

### Upstream driver review

These are source review pins; no Linux driver, upstream source file, Cargo
dependency, or modified upstream hardware driver ships from this audit.
The new code reuses Voryael's PCI configuration access, frame pool, native
input, filesystem `BlockDevice` and v5 formatter. The candidates' tests
were inspected, not run or counted as hardware results.

| Source pin | Code, matches and dependencies | Tests, licensing and decision |
|---|---|---|
| [redox-os/drivers](https://github.com/redox-os/drivers/tree/20ffe4d7f4a85b7cc1f59495d7e6e355fed4cb06) | `usb/xhcid/config.toml` matches `0c:03:30`; reviewed `src/xhci/{ring,trb,context,device_enumerator,irq_reactor}.rs`. `initfs.toml` selects `storage/nvmed` for class/subclass `01:08`; `src/nvme/{queues,identify,cmd}.rs` implement command and identify paths. Both daemons require `pcid`, Redox syscalls/events and `common`; NVMe additionally uses `driver-block`, `partitionlib` and its executor. | xHCI `context_size` tests 32/64-byte layouts; no equivalent I/O acceptance test in the inspected NVMe source. Reviewed driver files carry no overriding license header or nested license; root MIT, Redox OS 2017. Independent implementation avoids importing scheme/daemon and DMA ownership machinery. |
| [brianmayclone/anyos](https://github.com/brianmayclone/anyos/tree/36f395bde2e9ad527e42374b2aa68167d49f4feb) | `kernel/src/drivers/usb/mod.rs` dispatches `prog_if=30h` to `usb/xhci.rs`; `pci_drivers.rs` matches `80ee:4e56` and `01:08` for `storage/nvme.rs`. Drivers directly depend on anyOS PCI, physical allocation, virtual mappings and class drivers. The kernel manifest also has CoreFS path dependencies, Serde and bincode. | No embedded unit tests in the two driver files. The NVMe source's VirtualBox/QEMU comment is an upstream claim. No overriding license in these files; root MIT, Christian Moeller 2024–2026. No source or patches reused for this stage; the existing anyOS notice for the earlier Wi-Fi work remains. |
| [rcore-os/virtio-drivers](https://github.com/rcore-os/virtio-drivers/tree/bd4e84647b620c12322363b8d85f3a6adb79bb02) | `src/transport/pci.rs` matches vendor `1af4`, transitional block `1001` and modern IDs offset from `1040`; `src/device/blk.rs` requires a VirtIO transport/HAL and virtqueues. Manifest includes `safe-mmio`, `zerocopy`, `bitflags`, `enumn`, `thiserror` and optional `embedded-io`. | Fake transport block read/write/flush and PCI ID/BAR tests. Reviewed files have no overriding license; root/package MIT, rCore Developers 2019–2020. Optional virtual backend deferred. No virtio device is used as evidence for NVMe or xHCI. |

### QEMU acceptance

`tools/test_hardware.py` uses QEMU 11.1.4 PCI models and private raw files,
without host block-device passthrough. It boots a test menu with the **kernel
extracted from the packaged ISO** so it can select the exact NVMe BDF/NSID.
It also boots the **unmodified packaged ISO** as USB optical media with ATA.

| Path | Observed result |
|---|---|
| PCI/interrupts | `qemu-xhci` used MSI-X; `nec-usb-xhci` accepted keyboard input with MSI only. Interrupt counters advanced. With MSI/MSI-X disabled, xHCI still processed completions by polling. |
| Input and hotplug | Two cycles of QMP add/remove for a boot keyboard and mouse yielded actual transfer reports on both slots. Unplugging with Shift held left the fallback shell able to receive lowercase text. A keyboard on an external USB2 hub drove the installer. |
| Installer source and destination | Firmware booted the USB CD. The guest then issued bulk-only SCSI reads through its own xHCI rings, read the ISO9660 root and checked `KERNEL.BIN` for ELF magic. Installer confirmation saved `/boot/ZENITH.CONF`. This wizard saves a manifest; it does not install a bootloader or copy an OS image. |
| NVMe | Admin Identify and queue setup, first/last LBA reads, out-of-range rejection, actual filesystem writes and flushes. After clean shutdown/restart and a separate cold boot, the v5 counter advanced and the manifest bytes persisted on namespace 2. Namespace 1 of the same controller and the simultaneously attached ATA image retained their original SHA-256 hashes. |
| Failure cases | A 4 KiB namespace was rejected; an absent selected PCI function did not fall back to ATA. QEMU block throttling caused a guest NVMe command timeout without further writes, and a USB transfer timeout with the PS/2 shell still usable. An unsupported tablet did not prevent boot. A zero-filled NVMe image remained byte-identical. |

### Reproduction and scope

```sh
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
cargo build --workspace --locked
cargo test --workspace --locked
make -C kernel image-limine BUILD_DIR="$TMPDIR/hardware/obj" \
    LIMINE_IMAGE="$TMPDIR/hardware/kernel" 'CARGO_BUILD_FLAGS=--locked --features native-run'
/usr/bin/python3 tools/test_hardware.py "$TMPDIR/hardware/kernel" --live-iso voryael.iso
```

Final locked build and all 52 workspace tests passed. Four-vCPU Servo
covered launch, HTTP, DOM input, download, SQLite profile and cold restart;
the same desktop suite also passed with an xHCI keyboard/mouse and NVMe
storage using a temporary copy of the Live menu with `disk=nvme@00:04.0/1`.
Core regressions passed on 1/2/4/8 vCPUs, including IPC and panic reports.
Desktop polish, UHCI pointer and ATA storage/preservation suites passed;
the guest WebView validated an HTTPS redirect and rejected untrusted,
wrong-name and expired certificates. Native v1 and `runelf` suites passed.
A disposable old ZenithOS disk preserved notes and both preference formats
through rollback. The four-vCPU OVMF Live ISO and separately linked PVH
kernel reached the shell; PVH recovered its expected demand page. BIOS and
UEFI disk-image builders produced new images in a private directory; both
booted and mounted their host-initialized v5 volumes under QEMU snapshots.

Live ISO: `voryael-v0.5.0-nebula-x86_64.iso` and `voryael.iso` in the
project and `/mnt/data/Voryael-files/All-iso/`, SHA-256
`67a230d8faec8f1de44e7b1c670421a30a125f0d50fbfc70882e1d97a54037fb`.
Kernel build ID `0b1106baa3f204552a9e17ed00c8e25818a73d41`. Browser ELF
and notices were reused from the verified core build: the cache-key change
was a test fixture change only. Stage logs and extracted ELF are under
`/tmp/opencode/hardware/`. No release or version change.

Physical xHCI and NVMe remain **unverified**. This implementation uses the
first xHCI controller, up to 8 device slots, one supported interface per
device, one external USB2 hub level (up to 15 ports), and read-only BOT LUN
zero. No UAS, isochronous transfers, general optical filesystem mount or
SuperSpeed hub support. NVMe uses one explicitly selected 512-byte namespace,
4 KiB DMA pages, one I/O queue pair and one outstanding command. A fatal
timeout disables the controller and retains DMA ownership until reboot.
No multiqueue scaling, runtime reselection, DMA remapping or INTx routing
for these two drivers. All tested devices and disks were emulated. No later
stage has been started.

## Stage: core architecture

Local `overhaul/rebirth`, Voryael v0.5.0 — Nebula. This stage uses the
uncommitted rebrand/AX200 tree as its baseline. No release, dependency,
filesystem format or native v1 syscall number was changed.

### Baseline and fallback

The preserved pre-core Live ISO is
`/mnt/data/Voryael-files/All-iso/voryael-v0.5.0-nebula-rebrand-x86_64.iso`,
SHA-256 `c37c6d0915e0d46c24579e8ebb66520630780c54eb41e1f31fb58c896d5a3495`.
Before the core edits, locked workspace build and tests (52), desktop
polish and the Servo desktop suite passed. The v1 system-info ELF was
also rerun against the kernel extracted from this exact ISO. The temporary
baseline wrapper's final `tail` invocation failed *after* the two GUI
suites exited successfully; both individual logs contain their PASS lines.
Staged kernel outputs kept the pre-existing `kernel/kernel-limine.bin`
at SHA-256 `d2b34bb9d400f04635f2bf8ea513aa3c6efedd68dc1353e7f4899f6a6d0b8034`.

### Source and license review

Shallow checkouts in `/tmp/opencode/core-stage/` were inspected at these
commits. They are review pins, not build dependencies. No upstream source
files were vendored and the upstream test suites were not run.

| Upstream / revision | Files, dependencies, tests and decision |
|---|---|
| [Asterinas](https://github.com/asterinas/asterinas/tree/7e0f2a14ff52457620948830f3c556787a7e1063) | `ostd/src/mm/frame/allocator.rs`, `mm/tlb.rs`, `sync/spin.rs` and `arch/x86/boot/smp.rs` carry MPL-2.0 headers. Frame metadata, per-CPU pinning and IRQ guardians tie them to OSTD; manifest includes `bitvec`, `bitflags` and arch support. Reviewed frame allocation/clone/drop ktests in `mm/frame/test.rs`. No code import; Voryael uses its own exclusive frame and bounded bitmap. |
| [Hermit kernel](https://github.com/hermit-os/kernel/tree/b000feb57e141eaf58d85aafa12ffdf43968bd60) | `src/arch/x86_64/start/smp.rs` switches to Hermit's task stack; `src/scheduler/mod.rs` implements feature-dependent time slices. `tests/thread.rs` uses its spawn/futex/join syscalls. Reviewed files under the MIT OR Apache-2.0 package licenses; stack/config, scheduler and `x86_64` dependencies make direct adoption unsuitable for Limine and the existing interrupt frames. |
| [Redox kernel](https://github.com/redox-os/kernel/tree/85743b656f69ced98f0236d08f284ef12f2620ab) | `src/context/mod.rs` and `src/scheme/pipe.rs` under the root MIT license: per-context resources, checked user slices, wait conditions and peer-close handling. Dependencies include `redox_syscall`, `rmm` and `hashbrown`. No standalone pipe acceptance test in the reviewed module. No scheme or syscall code copied; a two-process QEMU fixture checks the local ABI. |
| [gimli](https://github.com/gimli-rs/gimli/tree/f9cd7cbe00846557ff361d73c9b378a505544536) | `src/read/cfi.rs`, its malformed/truncated CIE tests and `tests/parse_self.rs`. The read-side supports DWARF CFI with feature-dependent storage; the package is MIT OR Apache-2.0, with optional `fallible-iterator`. Do not parse DWARF in the panic path. Use the existing host `addr2line` against the matching ELF; no gimli crate added. |
| [rust-osdev x86_64](https://github.com/rust-osdev/x86_64/tree/0db02ef3dd39b8e9aba646df16c8492f476631be) | `src/structures/paging/frame_alloc.rs` requires uniqueness and ownership before deallocation; `src/instructions/tlb.rs` provides local invalidation, not cross-CPU acknowledgement. Reviewed package MIT/Apache-2.0 terms, `bit_field`/`bitflags` dependencies and `testing/tests/interrupt_handling.rs` test coverage. Retain the existing assembly entry and independently implement the small local primitives. |
| [Limine protocol](https://github.com/Limine-Bootloader/limine-protocol/tree/877c2d4c50e170575f8b8e7fbf7b8fa89b1dc157) | `include/limine.h` (0BSD) and `PROTOCOL.md`: MP IDs, x86 response/CPU layouts, AP argument and release-store handoff. Protocol layout only; existing Limine distribution and notices retained. |

### Implemented and exercised

- Checked MADT and Limine MP topology, AP entry, private guarded stacks,
  local-APIC timer switches and directed IPIs. Secondary CPUs run kernel
  jobs on a shared root; normal native main-stack initialization uses the
  same workers. The desktop scheduler, drivers and user contexts remain
  pinned to the BSP. `nosmp` bypasses AP release.
- Physical frames are zeroed, exclusively owned and reclaimable. The
  allocator uses the boot memory map and an IRQ-masked lock; exhaustion is
  a returned failure. The Browser's larger contiguous reservation, TLS,
  thread and anonymous-mapping ABI are preserved. User roots never run
  on APs; the mutable shared kernel scratch PTE requires an acknowledged
  shootdown on every online AP before frame reuse.
- [`ipc-pair`](native-app-abi.md#paired-service-entry-ipc-pair) runs two
  independent CPL3 address spaces. The test ran against the same executable
  loaded twice: isolated private words, invalid handle and pointer denial,
  guard-crossing buffer rejection, FIFO full/retry, 256 round trips,
  blocking wakeup, peer EOF, RW/RO shared-page permissions and fault
  termination. The protection fault reported CPL 3, error 7; the surviving
  process exited 0 and the guest reached its shell.
- Kernel faults and panics use a bounded, allocation-free serial path.
  Injected `ud2` reported vector 6, CS, flags, code address and the linked
  build ID. The Rust panic omitted its canary argument and returned four
  code addresses; host `addr2line -Cfe` resolved them to `crash::panic`,
  `rust_begin_unwind`, `panic_fmt` and `kernel_main`. No memory dump or
  persistence. The PVH test still recovered its one expected page fault
  and read `0xdeadbeef`.

| QEMU TCG vCPUs | Online IDs | BSP frame cycles | Each AP: worker 0 / worker 1 cycles | Timer switches / remote invalidations per AP |
|---:|---|---:|---:|---:|
| 1 | 0 | 512 | — | — |
| 2 | 0–1 | 512 | 512 / 512 | 4 / 3 |
| 4 | 0–3 | 512 | 512 / 512 | 4 / 3 |
| 8 | 0–7 | 512 | 512 / 512 | 4 / 3 |

The two rounds rendezvous across all worker contexts before completing.
Each iteration allocates, checks/cycles a frame and reads the current
shared mapping. Counts measure actual guest work, not host throughput.
The frame pool was also exhausted and reclaimed on each boot. An OVMF
4-vCPU Live boot reported four online CPUs. Four-vCPU `nosmp`, safe
graphics and text recovery boots reached their prompts on the BSP; so
did the separately linked PVH kernel.

### Reproduction and artifacts

From the repository root, with the local QA Python packages on the path:

```sh
export PATH="$PWD/target/servo-qa/port-dev/qa/bin:$PATH"
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh
mkdir -p "$TMPDIR/core-stage"
make -C kernel image-limine LIMINE_IMAGE="$TMPDIR/core-stage/recheck.bin" \
    'CARGO_BUILD_FLAGS=--locked --features native-run'
python3 tools/test_core.py "$TMPDIR/core-stage/recheck.bin"
/usr/bin/python3 tools/test_zenith_app.py
/usr/bin/python3 tools/test_native_run.py
/usr/bin/python3 tools/test_servo_desktop.py voryael.iso --cpus 4
/usr/bin/python3 tools/test_desktop_polish.py voryael.iso
```

Final locked build and all 52 workspace tests passed. The core matrix used
the kernel extracted from the built ISO. Native v1 ABI, invalid opcode,
memory, networking and `runelf` static/dynamic/missing-library tests passed.
The packaged Browser ELF, notices and welcome document matched the prior
ISO byte-for-byte. The guest WebView followed an HTTP→HTTPS redirect and
rejected untrusted, wrong-name and expired certificates. The four-vCPU
Servo desktop suite passed guest HTTP, DOM input, tabs, maximize,
download/cancel, SQLite persistence, restart and reduced motion. The
desktop polish suite passed settings, focus, Explorer and Monitor checks.
The legacy data
disk fixture retained its note and preferences through read/write and
rollback. Only disposable disks and firmware variables were used.

**Core Live ISO:** `voryael-v0.5.0-nebula-x86_64.iso` and `voryael.iso`
in the repository and `/mnt/data/Voryael-files/All-iso/`, SHA-256
`bd9f11991f38561a2189a74eda36c1fdf3fa62dea4d891fc1416d0a3f217fd57`.
Kernel build ID: `477e36e83a42d6662eacffe2d78c87aced7a3e85`.
Desktop capture: `/mnt/data/Voryael-files/photos/voryael-core-4cpu-desktop.png`.
Run logs and matching ELF: `/tmp/opencode/core-stage/`.

### Boundaries and next action

This is bounded kernel SMP, not unrestricted migration. No IOAPIC device
IRQ distribution, CPU hotplug, general-purpose migratable user run queue,
PVH AP trampoline, or independent double-fault/IST stack. Guard-page
overflow of a kernel interrupt stack is not guaranteed to produce a
report. No independent x2APIC or physical-machine result. Boot tables are
limited to 64 enabled MADT records, four-level paging, and eight online
CPUs. The frame allocator uses one usable span, not every RAM region.
IPC is a boot-granted pair, not a desktop service registry. The existing
kernel ELF still has a writable/executable supervisor LOAD segment;
user ELF mappings enforce W^X. No system disk or release was updated.
Next action: review this boundary and its
regressions before extending task migration or the service ABI.

## Stage: Voryael rebrand

Branch: `overhaul/rebirth`, created at
`d2ead5fcda40e2b7a6b92a2c661464f31565feac` from `development/v0.5.0`.
The uncommitted AX200 discovery and firmware-file work came forward with the
branch. Development identity is **Voryael v0.5.0 — Nebula**.

### Completed

- Renamed the boot menu, splash, Kernel, terminal, UI, Search, Settings, About,
  Installer, Graphics and SDK presentation. Browser, Control Center, Afterglow,
  Nebula and the existing art keep their names or appearance. Updater and
  Packages have new names in the architecture and roadmap but no implementation.
- Renamed the five product-prefixed workspace packages to `voryael-*`, updated
  consumers and the root lockfile, and removed the unused nested kernel lockfile.
  Registry packages, versions and dependency sources are unchanged.
- New ISO names use `voryael-` with a `voryael.iso` alias. The ISO contains BIOS
  and UEFI El Torito entries, with graphical, safe graphics and text recovery
  modes. The separate BIOS and UEFI disk images keep their existing layouts.
  Builds stage generated kernels away from the original tracked kernel image.
- `voryael.prefs` takes precedence. If absent, Voryael reads the old
  `desktop.prefs` record. The first explicit save writes the new path and
  leaves the original intact for rollback. The Browser profile is unchanged.

### Provenance and notices

No new third-party Rust source or workspace dependency was imported.

| Component | Pinned input and treatment |
|---|---|
| Limine | The tested Arch package is `limine 12.11.3-1`, upstream tag `v12.11.3` at `7166c8600f2aba95b4ea171f4cf4131515f8ea1e`. Uses the unmodified packaged BIOS and UEFI binaries, including `limine-uefi-cd.bin` for the additional ISO boot entry. Limine is BSD-2-Clause; its shipped `COPYING` and `3RDPARTY.md` accompany new media, including upstream's notes on the legacy OSDev VGA attribution. |
| Servo and Stylo | Servo `394406230be6aacf7afc13a622a3ab27076c0c60` and Stylo `9ff55800b10ca9ba9174b81b175a53bf7cf50369`, MPL-2.0 for the existing modified files. Browser uses the existing native executable and `NOTICES.ZIP`. Its [source and license inventory](../userland/browser/servo/SOURCE.md) records modified files and licenses. No rebrand changes were made to the upstream patches. |
| Browser toolchain | Existing Rust `1.100.0` standard-library patches (MIT/Apache-2.0), Picolibc `2ae376c6cdf4fef90ca2388ecf7a07457fa63cff` (its `COPYING.picolibc`), LLVM `392dfff97d29b59d77e5cac6d4b6ef2585fe7117` (Apache-2.0 with LLVM exception for the runtime). Dependencies and applicable notices remain in the pinned build and Browser archive. |
| anyOS and Intel firmware | Existing PCI candidate IDs from MIT-licensed anyOS `36f395bde2e9ad527e42374b2aa68167d49f4feb`. Unmodified AX200 firmware from `linux-firmware-intel 20261124-1`, under Intel's separate binary redistribution license. The exact IDs, source limitations, hash and notices are tracked in [Wi-Fi bring-up](wifi.md). |

### Compatibility and historical names

- Published ZenithOS release names, download links, images, Git tags,
  release notes, archived screenshots and original artwork filenames remain.
- Voryael FS v5 retains its magic, journal, directory and extent formats,
  disk offsets and existing volume identifiers. The installer still writes
  `/boot/ZENITH.CONF` with the legacy `root=zenith-fs` identifier.
- The native v1 syscall ABI, `zen_*` C declarations, `zenith.h`,
  `zenapp` and its grant flags, `x86_64-zenith` port target, and `/home/zenith`
  in the separate `runelf` experiment stay compatible. `voryael.h` and
  `voryael-app` are the new entry points. `install` and `voryael-install`
  both open the same wizard. The release-title syscall now returns Voryael.
  The Browser's platform source paths, C macros, Rust cfgs, build/probe
  names, and `tools/test_zenith_app.py` also retain their existing identifiers.
- `ZENITH_FB_FLIP` and `ZENITH_ISO_ARCHIVE_DIR` are accepted as fallbacks.
  The display configuration tool accepts both old and new menu titles. The
  mock ACPI header in the driver framework retains its six-byte `ZENITH`
  fixture OEM ID; it is not the live kernel's firmware detection.

### Acceptance results

Baseline ISO SHA-256:
`33ce49ca42836c0f151c97f5bad6d4e3d5d951727be5beed6cfd55ba9e5049c2`
(local Wi-Fi-stage build). Before edits: `cargo build --workspace --locked`,
`cargo test --workspace --locked`, `test_desktop_storage.py` and
`test_servo_desktop.py` passed. The previous BIOS and UEFI disk images also
preflighted to `zenith>` using QEMU snapshots.

**Gate passed.** The final package repeated the locked build, all 52
workspace tests, BIOS and UEFI boots from both the Live ISO and disk images,
prior-release disk and preference migration, and the 512 MiB native Servo
desktop suite. The storage suite preserved an unrecognized disk byte for
byte. The packaged ISO's safe graphics and text recovery entries and the
separately built direct PVH fallback reached the shell. The packaged Browser
also loaded `https://example.org/` using guest Ethernet and TLS.

`test_native_run.py` and `test_zenith_app.py` passed, including both native
boot selectors and process-owned TCP. `test_wifi_discovery.py` passed all
three firmware intake cases. `test_desktop_polish.py` passed, and
`test_nebula_desktop.py --previous zenithos-v0.4.1-aurora-x86_64.iso` verified
the older v4 desktop preference record as well as PS/2 and USB input.

The final Live ISO SHA-256 is
`c37c6d0915e0d46c24579e8ebb66520630780c54eb41e1f31fb58c896d5a3495`.
The versioned ISO and `voryael.iso` alias match in the repository and
`/mnt/data/Voryael-files/All-iso`. The Browser executable, notice archive,
home page and wallpaper were compared byte-for-byte against the baseline.
The packaged Limine and Wi-Fi notices and firmware matched their source files.
The repository URL override and release-title metadata were checked directly.

Reproduction from the repository root (the previous ISO must be kept separate):

```sh
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh
./build_image.sh
./build_uefi_image.sh
python3 tools/test_rebrand.py zenith.iso zenith.img zenith-uefi.img \
    voryael.iso voryael.img voryael-uefi.img
python3 tools/test_desktop_storage.py voryael.iso
python3 tools/test_servo_desktop.py voryael.iso
python3 tools/test_native_run.py
python3 tools/test_zenith_app.py
python3 tools/test_wifi_discovery.py voryael.iso
python3 tools/test_desktop_polish.py voryael.iso
python3 tools/test_nebula_desktop.py voryael.iso \
    --previous zenithos-v0.4.1-aurora-x86_64.iso
```

Tests use disposable raw disks or QEMU snapshots, OVMF, and SeaBIOS. There
is no physical hardware or wireless link verification for this stage. No
website source was present; the in-tree wiki is maintained here.

### Remote rename checklist — completed

1. The owner approved the slug `Voryael`; the host repository was renamed and
   `origin` now points at `https://github.com/18zrr/Voryael.git`. Historic
   tags, assets and the previous release keep their original names.
2. Verify redirects for old clone, wiki and release/download URLs after any
   rename. Preserve historic tags and asset filenames; do not rely on a
   redirect without testing it.
3. Configure the new URL with `VORYAEL_REPOSITORY_URL` as needed, or change
   `workspace.package.repository` once the move is verified. Check it with
   `python3 tools/release_metadata.py repository`; this does not change `origin`.
4. With separate authorization, update Git remotes, CI/webhooks, Pages and
   active documentation links. Verify a fresh clone, tags and historic downloads
   before publishing any new artifact.

Next action: review the completed rebrand and test record before authorizing
any remote work or later Rebirth stage.
