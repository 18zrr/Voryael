# Eclipse installer

**Voryael v0.6.0 — Eclipse** replaces the framebuffer setup wizard with a
freestanding native port of the Archinstall-ZFS Slint frontend. The default
`voryael.iso` is an installer-only image; the separately built Live image
keeps the desktop. This page records the source audit, the port boundary, the
supported install target, licensing obligations, captures and the local
verification evidence. It is not a release announcement.

## Upstream source and revisions

| Item | Revision |
|---|---|
| Archinstall-ZFS `slint-ui` frontend | [`28b294fa0f60a18c36f073afc5ad06e6065efdfc`](https://github.com/okhsunrog/archinstall_zfs/tree/28b294fa0f60a18c36f073afc5ad06e6065efdfc/slint-ui) |
| Upstream Slint lock | `1.19.0`, Git `f80fc5d422bb4498146193ed99b2767d2dfcab0f` |
| Shipped Slint crates | crates.io `slint`/`slint-build` `=1.19.1`, source `5d235f5fbf237c74d18c1c6af4dd1821fe46acd0` |
| Voryael frontend crate | `installer/slint`, package `voryael-install-ui` 0.6.0, GPL-3.0-only |

The upstream checkout is retained for reference under
`target/eclipse-stage/upstream`. The port uses the upstream layouts,
components, typography, Catppuccin palette and dialogs with two changes:
Voryael branding, and only the functionality the installer kernel really
provides. The guest links no Linux, GTK, X11, Wayland or DRM compatibility
layer. Slint is compiled with `renderer-software`, `libm`,
`unsafe-single-threaded` and `compat-1-18`, and the views are embedded with
`EmbedResourcesKind::EmbedForSoftwareRenderer`. The `1.19.1` release is the
actual shipped dependency; the upstream Git pin is not used.

`installer/slint/README.md` holds the derivation notes and asset notices.
`installer/slint/COPYING` is GPLv3. The Lucide/Feather icon notice is in
`installer/slint/assets/icons/LICENSE.lucide`; the embedded Liberation Sans
faces are under `installer/slint/assets/fonts/LICENSE.liberation`.

## What was ported, what was replaced

| Upstream | Eclipse |
|---|---|
| Slint views, state globals, styling and popups | Compiled unchanged where they describe real state |
| Linux block/ZFS/pacman controllers | Removed; the Phase 05 ATA/Voryael FS backend owns the target |
| KMS/Skia platform, network downloads, pager shell | Removed; a single BSP event loop on the Limine framebuffer |
| Upstream package selection, ZFS options, Wi-Fi dialogs | Not shown; Voryael cannot perform them |
| Install log and progress panel | Kept, fed by scan/copy/readback sector counts |

`kernel/src/setup/ui.rs` implements the platform: `MinimalSoftwareWindow`,
PIT-backed `duration_since_start`, damage-region blitting with a cursor,
keyboard and pointer dispatch, and a 2× logical scale only when the firmware
mode is at least 3840×2160. Tab navigation is tracked so a keyboard shortcut
does not steal Enter from a focused control. `kernel/src/setup.rs` retains
the target re-identification, blank scan, payload copy, flush, full readback,
and account publication.

The guest kernel exposes the installer only for the `installer-media`
feature used by `build_installer.sh`. The installed desktop has no installer
entry or `install` command; it exposes read-only **Disks** only.

## Installer workflow

1. **Welcome** — actual version and codename, target requirements, and
   `Get Started`. Diagnostics mode hides the destructive actions.
2. **Disk overview** — the single ATA disk, its size and printable serial.
3. **Settings** — account-prompt language and keyboard layout.
4. **Accounts** — one or two local accounts, with password confirmation.
5. **Review** — target identity restated; the operator types `ERASE`.
6. **Install** — every sector is scanned for existing data, the offline
   payload is copied, the device is flushed, and the full payload is read
   back and compared.
7. **Done** — reboot into the installed disk.

`Escape` during progress aborts before any account record is published, so an
interrupted install cannot authenticate. Missing hardware entropy refuses
account creation before the target is written. Passwords are hashed with
salted Argon2id; the record is verified by readback before it is accepted.

The only supported target is a blank 192 MiB ATA primary master with a
printable serial. NVMe installation, manual partitioning, multi-disk
selection and physical Wi-Fi setup are not install paths.

## Media and modes

`build_installer.sh` builds the default ISO with three menu entries:

- `/Voryael Installer` — 1280×720, `installer ax211-fw`.
- `/Voryael Installer (safe graphics)` — 800×600, `installer safe ax211-fw`.
- `/Read-only diagnostics` — 800×600, `installer diagnostics`; no payload
  module and no install actions.

The boot allowlist accepts exactly `installer`, `installer ax211-fw`,
`installer safe ax211-fw` and `installer diagnostics`. The installer ISO and
`voryael.iso` are byte-identical. The Live ISO is built separately with
`./build_iso.sh --live`.

The ISO carries `INSTALLER-SOURCE.ZIP`, produced by
`tools/installer_sources.py`. It contains the workspace sources, build
scripts, `installer/slint` sources and assets, and the checksummed locked
`.crate` archives with license files, plus `crates/INVENTORY.txt`. The
installer kernel and Slint form one linked GPLv3 work; a URL to the
unmodified upstream projects alone does not satisfy the corresponding-source
obligation. To relink, extract the ZIP, restore the locked registry cache,
and run:

```sh
make -C kernel image-limine 'CARGO_BUILD_FLAGS=--locked --features installer-media'
```

The installed payload keeps its own separate package, firmware, Browser and
bootloader notices.

## Captures and comparison

`tools/test_installer_visual.py` copies the ISO, rewrites only its own boot
entry for the requested mode and resolution, and captures the native
installer at 1280×720, 1920×1080, 2560×1440 and 3840×2160, plus the
safe-graphics and diagnostics entries at 800×600. The run records welcome,
hover/focus, disk, target, settings, review, two progress frames and done.
Diagnostics must leave the whole target disk zeroed; the harness asserts
that. Current captures are in `target/eclipse-stage/visual-final/`; the
screenshots used in the documentation and the release page are
[installer](https://github.com/18zrr/Voryael/blob/v0.6.0/docs/eclipse-installer.png)
and [review](https://github.com/18zrr/Voryael/blob/v0.6.0/docs/eclipse-installer-review.png), taken
from the released ISO.

`tools/installer_reference` compiles the unchanged upstream `app.slint` on
the host against a static inventory, so palette, geometry and type can be
compared without the Voryael controllers. The harness embeds the same
Liberation Sans face and the same pre-rasterized 2× sizes as the guest, so
the comparison isolates layout and branding rather than host font setup.
Reference renders are written as PPM under `target/eclipse-stage/original/`
and stacked with the native captures under
`target/eclipse-stage/comparison/`. Both sides render the welcome, disk,
target, system, review, progress, progress-next and done scenes at the four
resolutions. Upstream-only package/ZFS/Wi-Fi states are absent from the
Voryael flow by design. The static model only fills the welcome and disk
data; upstream review/progress content is therefore blank in the reference
frames, while the native side shows the live target and sector counts.

```sh
ARCHINSTALL_ZFS_SOURCE="$PWD/target/eclipse-stage/upstream" \
VORYAEL_REFERENCE_FONT="$PWD/installer/slint/assets/fonts/LiberationSans-Regular.ttf" \
CARGO_TARGET_DIR="$PWD/target/reference-host" \
cargo run --locked --offline --manifest-path tools/installer_reference/Cargo.toml -- \
  target/eclipse-stage/original
```

The observed differences are branding (Voryael wordmark, real
`v0.6.0 — Eclipse` version, offline wording), fields the kernel can really
report (installation media, boot target, network `Offline`), a `Settings`
action plus `Reboot` instead of `Quit`, four sidebar steps instead of six, a
single whole-disk action where upstream offers partition/ZFS/alongside modes,
and the scan/copy/readback progress labels. Background, card geometry,
spacing, Catppuccin tokens, button styles and font metrics match. The native
disk card keeps its content height rather than absorbing the body's spare
space, and the 2× platform copy is laid out on a 1920×1080 logical grid that
is scaled to 3840×2160.

## Local verification

```sh
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export PATH="$PWD/target/storage-stage/host/usr/bin:$PATH"
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh
./build_iso.sh --live
python3 tools/test_installer.py voryael.iso --safe-graphics --apps
python3 tools/test_installer.py voryael.iso --uefi --safe-graphics --apps
python3 tools/test_installer_media.py voryael.iso
python3 tools/test_installer_visual.py voryael.iso target/eclipse-stage/visual-final --size 1280x720
```

`tools/test_installer.py` covers BIOS/UEFI install, login, profile
isolation, the bundled SDK sample and Code, and the safe-graphics entry.
`tools/test_installer_media.py` covers nonblank refusal with an untouched
neighbour disk, missing-entropy refusal before any write, a process stop
during verification before account publication, and read-only USB media.
The `Escape`-during-progress path uses the same pre-publication abort but is
not separately scripted. Phases
01–09 are re-run with the same tools recorded in
[the overhaul ledger](overhaul-progress.md).

### Results

Results are recorded from the final local gate run; QEMU is the only
execution environment used here. Logs are under `target/eclipse-stage/`.

| Gate | Result |
|---|---|
| `cargo build --workspace --locked` / `cargo test --workspace --locked` | Build succeeded; 61 tests passed, 0 failed |
| BIOS install, `--safe-graphics --apps` | PASS: offline install, disk-only boot, authentication, session reset and private profiles; installed safe entry authenticated and kept firmware scanout |
| UEFI install, `--safe-graphics --apps` | Same two PASS lines after the RTC update-in-progress fix |
| `tools/test_installer_media.py` | PASS: read-only USB save/load; missing-entropy refusal before target writes; nonblank refusal with the neighbour disk byte-identical; stop during verification kept accounts unpublished and login denied |
| `tools/test_installer_visual.py` | All six capture runs exited 0: eight scenes at 1280×720, 1920×1080, 2560×1440 and 3840×2160, plus safe-graphics and diagnostics at 800×600; diagnostics left the target disk entirely zeroed |
| `tools/test_apps_stage.py` | PASS: disk-only CPL3 apps, streams, private documents, signed packages, runtimes, budgets and reboot isolation |
| `tools/test_update_stage.py` BIOS and UEFI | PASS: verified HTTPS, interrupted download, offline staging, Settings approval, replay refusal, two-account isolation, offline install/update/removal, key rotation and interrupted bank writes; failed boot isolated and rollback kept the replay floor |
| `tools/test_servo_desktop.py` | PASS: launcher, guest HTTP, frame, DOM input, tabs, reload, maximize, reopen, Explorer download, saved state, cold Search URL, wheel scrolling and reduced motion |
| `tools/test_desktop_storage.py` | PASS: edit, save, window switching, reboot, copy and unknown-disk preservation |
| `tools/test_hardware.py` | PASS: polling fallback, unsupported tablet, USB timeout, PS/2, blank disk unchanged; MSI-only xHCI; absent NVMe did not redirect to ATA; Live ISO as USB optical media |
| `tools/test_core.py` | PASS: SMP, fault records and panic redaction |
| `tools/test_storage_stage.py` | PASS: GPT/FAT32, fsck.fat/mtools, full/mismatched FAT, corrupt backup GPT, and NTFS/ext4 read-only refusals |
| `tools/test_wifi_discovery.py` | PASS: missing module, truncated TLV and API 77 firmware handling |
| `tools/test_graphics_stage.py --rendernode` | VirGL readback verified (`16 red pixels`, fenced submit) |
| `tools/test_rebrand.py` migration | PASS: previous BIOS/UEFI disks, Voryael BIOS/UEFI disks and both Live entries; original data retained and old boot still works |

The ISO's `INSTALLER-SOURCE.ZIP` was reopened after the build: 436 entries,
221 checksummed crate archives, `crates/INVENTORY.txt`, the installer views
and both asset notices are present.

### Artifacts

| Artifact | SHA-256 |
|---|---|
| `voryael-v0.6.0-eclipse-x86_64-bios.img` | `945a26ef87c360cf5e212059776e7fb1a1b448632a3829f811de666fdcd3b1b6` |
| `voryael-v0.6.0-eclipse-x86_64-uefi.img` | `25306b978438fec8cd73ee0b1a070a254e208814a25ca388b647a4f1d9710636` |
| `voryael-v0.6.0-eclipse-x86_64-installer.iso` | `719d91cb06f874cd3207b7d2ff4a39294b06574d9a644bddc8ed9ef9bed5177e` |
| `voryael-v0.6.0-eclipse-x86_64.iso` | `719d91cb06f874cd3207b7d2ff4a39294b06574d9a644bddc8ed9ef9bed5177e` |
| `voryael-v0.6.0-eclipse-x86_64-live.iso` | `89d3788f4966efaf4c171600678503d65f849b5b2aa3040392e26aaa5cec2952` |

The installer ISO and `voryael.iso` are the same bytes.
`voryael-v0.6.0-eclipse-SHA256SUMS` records these values and passes
`sha256sum -c`.

## Evidence limits and open items

- All installer evidence is QEMU plus firmware (SeaBIOS and OVMF). There is
  no physical-machine install result.
- The install path is one blank ATA primary master. NVMe, manual layouts,
  optical-media persistence and physical Wi-Fi are not supported.
- Physical AX211 Wi-Fi/Bluetooth and native Intel blitter acceptance remain
  open and independent of this work.
- The tree is uncommitted on `overhaul/rebirth`; no commit, push or release
  is authorized, and this page claims no release readiness.
