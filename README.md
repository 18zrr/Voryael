# Voryael v0.6.0 — Eclipse

Voryael is an independent x86_64 operating system written in Rust, with assembly
for the boot entry points. It has a custom monolithic kernel, a custom
journaled filesystem (**Voryael FS v5**) and a custom graphical environment
(**Voryael UI**, with the **Afterglow** theme). Nothing runs on a compatibility
layer: the desktop, the apps and the installer are native Voryael programs.

![Voryael Eclipse desktop with the Afterglow theme](docs/eclipse-desktop.png)

**Eclipse** is the 0.6.x codename. Release identity is derived from
`workspace.package.version` in `Cargo.toml` and `release-codenames.txt`; patch
releases keep their series codename. See [release policy](AGENTS.md).

## Downloads

Published release: **[Voryael v0.6.0 — Eclipse](https://github.com/18zrr/Voryael/releases/tag/v0.6.0)**

| File | Size | Purpose |
|---|---|---|
| `voryael-v0.6.0-eclipse-x86_64-installer.iso` | 256 MiB | Offline installer (default image, BIOS and UEFI) |
| `voryael-v0.6.0-eclipse-x86_64-live.iso` | 128 MiB | Live desktop with Browser |
| `voryael-v0.6.0-eclipse-x86_64-bios.img` | 128 MiB | Preinstalled BIOS disk image |
| `voryael-v0.6.0-eclipse-x86_64-uefi.img` | 128 MiB | Preinstalled UEFI disk image |
| `voryael-v0.6.0-eclipse-SHA256SUMS` | 525 B | Checksums for every artifact |

All five images are on the
[v0.6.0 release page](https://github.com/18zrr/Voryael/releases/tag/v0.6.0).

## Install Voryael

The installer is offline and needs a **blank 192 MiB ATA primary master with a
printable serial**. Create the target, then boot the ISO:

```sh
python3 -c 'with open("voryael-target.img", "xb") as f: f.truncate(192 << 20)'
qemu-system-x86_64 -m 1024 -cpu max -nic none -boot d \
  -cdrom voryael-v0.6.0-eclipse-x86_64-installer.iso \
  -drive if=none,id=target,file=voryael-target.img,format=raw \
  -device ide-hd,drive=target,bus=ide.0,unit=0,serial=target01
```

1. **Get Started** opens the disk inventory.
2. Select the target and type its serial (the inventory shows the real serial).
3. Choose the keyboard layout and the account-prompt language.
4. Create one or two local accounts.
5. Review the target, then type `ERASE` to confirm.
6. Setup scans every sector for existing data, copies the offline payload,
   flushes it and verifies it by reading it back.
7. Remove `-boot d -cdrom …` and boot the disk. The installed system asks for
   a password before the desktop opens.

| Installer start | Destructive confirmation |
|---|---|
| ![Installer welcome screen with media, target and network rows](docs/eclipse-installer.png) | ![Review screen asking for ERASE with the target serial and account listed](docs/eclipse-installer-review.png) |

Nonblank disks are refused, and setup refuses to start when the CPU cannot
supply hardware entropy. Accounts are published only after the readback
verification succeeds, so an interrupted install cannot leave a login behind.

The ISO menu also offers **safe graphics** (800×600) and **read-only
diagnostics**, which can inspect the machine but cannot write to a target.
The installer interface adapts from 1280×720 up to 3840×2160.

## Try the Live desktop

```sh
qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -boot d \
  -cdrom voryael-v0.6.0-eclipse-x86_64-live.iso
```

Choose **Start → Browser**, or type `browser` in Terminal. Use **Ctrl+L** to
enter a URL. Attach a writable data disk for persistent bookmarks, history and
downloads. Type `keybinds` in Terminal for the full
[shortcut reference](docs/keybinds.txt).

## What is in Eclipse

- **Desktop** — tiled and floating windows, Voryael Search (**Super+Space**),
  Control Center (**F3**), quick settings, notifications, a real-time clock and
  a taskbar with running-state indicators.
- **Applications** — Terminal, Explorer, Code, Photos, System Monitor, Settings,
  About and Disks. Start also launches Lua, Python-style and WebAssembly
  runtimes, each in a private foreground process.
- **Private profiles** — per-account documents, clipboard and history; session
  reset clears them without touching other accounts.
- **Storage** — validated GPT, Voryael FS v5 with journaling and extents, plus
  bounded read-only mounts for FAT32, NTFS and ext4.
- **Updates** — signed system and package transactions over verified HTTPS,
  offline staging, explicit approval in Settings, key rotation, rollback and a
  replay floor. See the [Updater guide](docs/updater.md).
- **Devices** — xHCI and UHCI USB input, USB optical media, explicit NVMe
  namespaces, ACPI, and Wi-Fi/Bluetooth hardware inventory with firmware
  status.
- **Developer platform** — the [native v1 SDK](docs/native-app-abi.md) with
  ELF loading, private heaps, IPC streams, notifications and exit codes.
- **Installer** — a native graphical setup with disk inventory, serial
  confirmation, destructive-action gate, full readback and cancel support.

| Voryael Search | Explorer on Voryael FS | Control Center |
|---|---|---|
| ![Search filtering the application list](docs/eclipse-search.png) | ![Explorer listing files with the selected entry highlighted](docs/eclipse-files.png) | ![Control Center with network state, display, motion and session actions](docs/eclipse-control-center.png) |

## Verification

The v0.6.0 release was built with `cargo build --workspace --locked` and
`cargo test --workspace --locked`: **61 tests passed, 0 failed**.

QEMU gates that passed on the released bytes:

- BIOS and UEFI install, disk-only boot, authentication, session reset, private
  profiles, safe graphics and the bundled SDK sample.
- Installer safety: nonblank refusal with an untouched neighbour disk,
  missing-entropy refusal before any write, interruption before account
  publication, and read-only USB media.
- Interface captures at 1280×720, 1920×1080, 2560×1440 and 3840×2160, plus
  safe-graphics and diagnostics.
- Applications, Browser, desktop storage across reboot, updater on BIOS and
  UEFI, migration from the previous release, and the hardware, core, storage,
  Wi-Fi and graphics regressions.

Every result above is from emulation. No physical install has been performed.
The full record, hashes and limits are in the
[Eclipse installer and verification notes](docs/eclipse-installer.md).

## Requirements and limits

- **Install target:** one blank 192 MiB ATA primary master with a printable
  serial. NVMe installation and manual partitioning are not supported.
- **CPU:** x86_64 with RDRAND; 1 GiB RAM for the installer, 512 MiB is the
  verified UEFI minimum for the disk images.
- **Graphics:** the desktop needs a linear framebuffer. Emulated VGA and VirtIO
  scanout are tested; native physical modesetting and monitor refresh control
  are unverified.
- **USB:** UHCI and xHCI; EHCI is not initialised. USB storage is limited to
  xHCI bulk-only media, LUN zero.
- **Scheduling** is cooperative, with no APIC preemption.
- **Foreign filesystems** are read-only; FAT32 edits are bounded to provisioned
  media.
- **Networking** covers Ethernet (DHCP, DNS, TCP) and Wi-Fi inventory. A
  physical Wi-Fi link is not yet verified.
- The Live image has no login; installed systems require a non-root account.
- Portable **Disks** information is read-only; there is no partitioning tool in
  the installed desktop.

## Build from source

```bash
cargo build --workspace --locked
cargo test --workspace --locked
./build.sh                 # release build of all userland apps
./test_build.sh            # workspace + kernel verification
./build_image.sh           # BIOS disk image  -> voryael.img
./build_uefi_image.sh      # UEFI disk image  -> voryael-uefi.img
./build_iso.sh             # installer ISO   -> voryael.iso
./build_iso.sh --live      # Live desktop ISO
```

Prerequisites: a Rust toolchain, QEMU, NASM, GNU `ld`, the Limine bootloader
(`limine --print-datadir` must work), `pycdlib`, dosfstools, mtools, util-linux
`sfdisk`, `mkfs.ext4`/`debugfs`, and `mkntfs`/`ntfscp` for the test fixtures.
Build metadata tools need Python 3.11 or newer. The bare-metal target
`x86_64-unknown-none` is used when installed; otherwise the scripts verify the
sources on the host target and say so.

ISO builds also copy the versioned image and its `voryael.iso` alias into
`/mnt/data/Voryael-files/All-iso`. Set `VORYAEL_ISO_ARCHIVE_DIR` to use another
destination.

Boot a disk image (add `-display gtk` to see it instead of a serial console):

```bash
qemu-system-x86_64 -m 512 -drive format=raw,file=voryael.img -serial stdio
cp /usr/share/edk2/x64/OVMF_VARS.4m.fd /tmp/voryael-vars.fd
qemu-system-x86_64 -m 512 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd \
  -drive if=pflash,format=raw,file=/tmp/voryael-vars.fd \
  -drive format=raw,file=voryael-uefi.img -serial stdio
```

If the VM shows a rotated or mirrored framebuffer, press **F12** to cycle
orientation. A permanent build-time choice is available:

```bash
VORYAEL_FB_FLIP=xy ./build_iso.sh     # 180-degree rotation (x, y or xy)
```

## Interactive shell

The boot log goes to COM1 serial only; the screen shows the desktop with
Terminal active. At `voryael> `, type `help` for the command list: `help`,
`browser`, `sysinfo`, `pci`, `mem`, `net`, `gpu`, `acpi`, `history`, `version`,
`about`, `echo`, `uptime`, `clear`, `flip`, `display` and `pointer`. Line
editing and command history work with the arrow keys and Backspace.

## Project layout

```
boot/                    bootloader configuration
kernel/                  kernel, x86_64 assembly, linker scripts
drivers/                 driver framework and devices
filesystem/voryael-fs/   Voryael FS v5 plus FAT32, NTFS, ext4 and the VFS
gui/voryael-ui/          shared Surface and theme model
installer/               graphical installer frontend and assets
userland/                Terminal, Explorer, Code, Photos, Browser and SDK
tools/                   image builders, signing and test harnesses
docs/                    guides, wiki and verification records
```

All crates are members of one Cargo workspace rooted at `Cargo.toml`.

## Documentation

| Document | Contents |
|---|---|
| [Getting Started](docs/wiki/Getting-Started.md) | First boot, downloads, prerequisites |
| [Desktop manual](docs/desktop_manual.md) | Windows, menus, files, settings |
| [Design language](docs/DESIGN_LANGUAGE.md) | Afterglow palette, layout and motion |
| [Applications](docs/applications.md) | App inventory, runtimes and source decisions |
| [Browser](docs/browser-port.md) | Build requirements, shortcuts and limits |
| [Updater](docs/updater.md) | Signed updates, approval, rollback |
| [Installer record](docs/eclipse-installer.md) | Workflow, captures, hashes, evidence |
| [Architecture](ARCHITECTURE.md) | Kernel, memory, scheduling, graphics, storage |
| [Interfaces](INTERFACES.md) | ABI and driver contracts |
| [Decisions](DECISIONS.md) | Recorded design choices |
| [Status](STATUS.md) | Current verified state and open items |
| [Release notes](RELEASE_NOTES.md) | What changed in each release |

## Notices

Voryael includes third-party components under their own licences. The notices
are kept in [LICENSES/](LICENSES), beside the installer sources, and inside the
installer ISO's corresponding-source archive. The boot-time monospaced glyph
bitmap in `kernel/src/font.rs` is generated by `tools/generate_font.py` and
covered by the font licence reproduced there.
