# Voryael v0.7.1 — Pulsar

**[Download Pulsar](#downloads)** · [System requirements](#pulsar-system-requirements) · [Installation](#install-voryael)

**Pulsar desktop** · Super+P opens the appearance and panel editor.
Page Up/Down switches between nine pages, including palette and RGB editing,
motion, two panels, widget placement, shortcuts and theme exchange.
F3 opens Control Center; the dock clock opens the calendar.
In Pulsar, **Settings → Style** cycles through six wallpapers, starting
with **Lone Pine**. Click the current wallpaper name beside the accent
colors.

**Settings → Dock** previews placement, materials, motion, hiding and pins.
Drag to reorder, use F6 for keyboard actions or middle-click Explorer for
another window. See the [dock guide](docs/desktop_manual.md#dock).

The [media and verification record](docs/filesystem-overhaul-progress.md#pulsar-kernel-media)
lists the current installer and Live builds and SHA-256 checksums.
The offline installer prepares the disk. First boot
creates local accounts; subsequent boots require authentication.
Super+Tab shows workspaces and Ctrl+Alt+T switches between floating and
scrollable layouts. See the [desktop guide](docs/desktop_manual.md),
[Pulsar dock screenshots](docs/visual-overhaul-progress.md#pulsar-native-dock) and
[verification log](docs/visual-overhaul-progress.md) for QEMU results and
remaining work.

Voryael is an independent x86_64 operating system written in Rust, with assembly
for the boot entry points. It has a custom monolithic kernel, native
filesystem drivers and a custom graphical environment
(**Voryael UI**, with the **Afterglow** theme). Nothing runs on a compatibility
layer: the desktop, the apps and the installer are native Voryael programs.

**Pulsar kernel.** QEMU runs now bring up 1–32 logical CPUs, with
preemptible weighted queues, thread affinity, concurrent foreground and
[background pipelines](docs/terminal_manual.md#background-jobs), and
reclaimable demand-paged memory. Open the system console
with **Super+Enter** and use `kstats` for CPU, process and frame counters
or `devices` for driver and DMA status. `cpustat` reports CPU topology
and halt counters. See the [kernel verification record](docs/overhaul-progress.md#advanced-kernel-overhaul)
and [paired performance results](docs/overhaul-progress.md#profile-access-and-application-launch).

**Pulsar ext4 installer.** `./build_iso.sh` builds
`voryael-v0.7.1-pulsar-x86_64-installer.iso`. For new installs, setup creates
an ext4 system partition and a separate ext4 volume for each account, using
the native Rust driver and JBD2 recovery. Limine uses the FAT32 boot partition.
Older non-ext4 installations require a separate [offline conversion](docs/filesystem-overhaul-progress.md#offline-conversion-of-older-installations)
on a verified backup. Keep the original disk, its matching boot media and
any adjacent `.updates` directory together. Enrolled systems are excluded.
See the [compatibility matrix, recovery instructions and verification record](docs/filesystem-overhaul-progress.md).

## Pulsar screenshots

QEMU captures of **Voryael v0.7.1 — Pulsar** with the Lone Pine default,
six wallpapers, the Afterglow dock and the native ext4 installer.

![Pulsar desktop with the Lone Pine wallpaper and Afterglow dock](docs/screenshots/pulsar/v0.7.1/desktop.png)

### Wallpapers

| Lone Pine (default) | Dunes | Frost |
|---|---|---|
| ![Lone Pine wallpaper with the desktop dock](docs/screenshots/pulsar/v0.7.1/lone-pine.png) | ![Dunes wallpaper with the desktop dock](docs/screenshots/pulsar/v0.7.1/dunes.png) | ![Frost wallpaper with the desktop dock](docs/screenshots/pulsar/v0.7.1/frost.png) |
| **City Rain** | **Peaks** | **Onyx** |
| ![City Rain wallpaper with the desktop dock](docs/screenshots/pulsar/v0.7.1/city-rain.png) | ![Peaks wallpaper with the desktop dock](docs/screenshots/pulsar/v0.7.1/peaks.png) | ![Onyx wallpaper with the desktop dock](docs/screenshots/pulsar/v0.7.1/onyx.png) |

### Desktop, applications and installation

| Terminal | Browser |
|---|---|
| ![Pulsar interactive shell on Lone Pine](docs/screenshots/pulsar/v0.7.1/terminal.png) | ![Browser start page with the Afterglow dock](docs/screenshots/pulsar/v0.7.1/browser.png) |
| **Tiled windows** | **Workspace overview** |
| ![Terminal and Explorer tiled side by side](docs/screenshots/pulsar/v0.7.1/tiled.png) | ![Workspace overview with window cards](docs/screenshots/pulsar/v0.7.1/overview.png) |
| **Dock pins** | **Shell tabs** |
| ![Pinned apps in Settings → Dock](docs/screenshots/pulsar/v0.7.1/dock-pins.png) | ![Two independent shell tabs in Terminal](docs/screenshots/pulsar/v0.7.1/tabs.png) |
| **Installer** | **Storage layout** |
| ![Pulsar installer welcome screen](docs/screenshots/pulsar/v0.7.1/installer.png) | ![Disk partition layout in the installer](docs/screenshots/pulsar/v0.7.1/layout.png) |
| **First run** | **Sign-in** |
| ![First account setup](docs/screenshots/pulsar/v0.7.1/first-run.png) | ![Username prompt at login](docs/screenshots/pulsar/v0.7.1/login.png) |

<details>
<summary>Earlier v0.7.0 artwork and application screenshots</summary>

These captures show the previous desktop artwork.

![Pulsar v0.7.0 desktop with the Nightfall landscape, workspace selector and floating dock](docs/screenshots/pulsar/desktop.png)

| Launchpad | Workspace overview |
|---|---|
| ![Launchpad app grid](docs/screenshots/pulsar/launchpad.png) | ![Five windows across two workspaces](docs/screenshots/pulsar/overview.png) |
| **Explorer** | **Control Center** |
| ![Explorer showing the ext4 home folder](docs/screenshots/pulsar/explorer.png) | ![Control Center with quick settings and notifications](docs/screenshots/pulsar/control.png) |
| **Terminal** | **Search** |
| ![Pulsar interactive shell](docs/screenshots/pulsar/terminal.png) | ![Search matching Settings](docs/screenshots/pulsar/search.png) |
| **Settings** | **System Monitor** |
| ![System information in Settings](docs/screenshots/pulsar/settings.png) | ![CPU, memory and storage usage](docs/screenshots/pulsar/monitor.png) |
| **Browser** | **Sign-in** |
| ![Browser start page](docs/screenshots/pulsar/browser.png) | ![Username prompt at login](docs/screenshots/pulsar/login.png) |
| **Installer** | **Storage layout** |
| ![Installer welcome screen](docs/screenshots/pulsar/installer.png) | ![Disk partition layout](docs/screenshots/pulsar/layout.png) |
| **First boot** | **Personalization** |
| ![First account setup](docs/screenshots/pulsar/first-run.png) | ![Wallpaper and accent options](docs/screenshots/pulsar/personalize.png) |

</details>

**Pulsar** is the 0.7.x codename. Release identity is derived from
`workspace.package.version` in `Cargo.toml` and `release-codenames.txt`; patch
releases keep their series codename. See [release policy](AGENTS.md).

## Downloads

**[Voryael v0.7.1 — Pulsar](https://github.com/18zrr/Voryael/releases/tag/v0.7.1)**

| Download | Size | Purpose |
|---|---|---|
| [Installer ISO](https://github.com/18zrr/Voryael/releases/download/v0.7.1/voryael-v0.7.1-pulsar-x86_64-installer.iso) | 256 MiB | Offline installation on a blank disk |
| [Live ISO](https://github.com/18zrr/Voryael/releases/download/v0.7.1/voryael-v0.7.1-pulsar-x86_64-live.iso) | 128 MiB | Try the desktop without installing |
| [SHA256SUMS](https://github.com/18zrr/Voryael/releases/download/v0.7.1/voryael-v0.7.1-pulsar-SHA256SUMS) | 213 B | Checksums for both ISOs |

### Previous release: Voryael v0.7.0 — Pulsar

| Download | Size | Purpose |
|---|---|---|
| [Installer ISO](https://github.com/18zrr/Voryael/releases/download/v0.7.0/voryael-v0.7.0-pulsar-x86_64-installer.iso) | 256 MiB | Offline installation on a blank disk |
| [Live ISO](https://github.com/18zrr/Voryael/releases/download/v0.7.0/voryael-v0.7.0-pulsar-x86_64-live.iso) | 128 MiB | Try the desktop without installing |
| [SHA256SUMS](https://github.com/18zrr/Voryael/releases/download/v0.7.0/voryael-v0.7.0-pulsar-SHA256SUMS) | 213 B | Checksums for both ISOs |

### Earlier release: Voryael v0.6.0 — Eclipse

| File | Size | Purpose |
|---|---|---|
| `voryael-v0.6.0-eclipse-x86_64-installer.iso` | 256 MiB | Offline installer (default image, BIOS and UEFI) |
| `voryael-v0.6.0-eclipse-x86_64-live.iso` | 128 MiB | Live desktop with Browser |
| `voryael-v0.6.0-eclipse-x86_64-bios.img` | 128 MiB | Preinstalled BIOS disk image |
| `voryael-v0.6.0-eclipse-x86_64-uefi.img` | 128 MiB | Preinstalled UEFI disk image |
| `voryael-v0.6.0-eclipse-SHA256SUMS` | 525 B | Checksums for every artifact |

All five images are on the
[v0.6.0 release page](https://github.com/18zrr/Voryael/releases/tag/v0.6.0).

## Pulsar system requirements

For a first QEMU installation, use **4 vCPUs, 2 GiB RAM, an 8 GiB blank
ATA disk, VGA and SeaBIOS**. Choose `-cpu max` so the guest sees RDRAND.

| Component | Requirement | Recommended for QEMU |
|---|---|---|
| Processor | 1 x86_64 CPU with RDRAND | 4 vCPUs |
| Memory | 1 GiB for installation | 2–4 GiB |
| Storage | Blank 192 MiB–2 TiB disk, 512-byte logical sectors | 8–16 GiB, single NVMe controller or ATA primary master |
| Firmware | BIOS or UEFI | SeaBIOS |
| Graphics | Linear framebuffer | VGA |
| Input | Keyboard and mouse | PS/2 |
| Network | Optional for offline setup | E1000 |

Earlier UEFI disk images booted with 512 MiB. That figure is **not a
verified minimum for the current Pulsar kernel**. Testing used QEMU;
physical hardware remains unverified. See [controller and device
limits](#requirements-and-limits) before choosing a disk.

## Install Voryael

See the [installer and first-run screenshots](docs/visual-overhaul-progress.md#standalone-setup-and-first-run).

The v0.7.1 ext4 installer needs a **blank 192 MiB to 2 TiB disk** with
a model and serial. Start with a disposable ATA primary master. The new
NVMe namespace 1 and ICH9 AHCI port 0 paths require a stable PCI address.
Setup gives the extra space to your
account, or splits it between two accounts. For example, create a 1 GiB
target and boot the installer once. For a decimal 2 TB test on a
sparse-file host, replace `1024 << 20` with `2_000_000_000_000`. To try
NVMe, replace the `-device` line with `-device nvme,drive=target,serial=target01`.
The installer does not resize an existing installation. The earlier v0.7.0
installer retains its 50 GiB limit.

```sh
python3 -c 'with open("voryael-target.img", "xb") as f: f.truncate(1024 << 20)'
qemu-system-x86_64 -m 1024 -cpu max -nic none -boot once=d \
  -cdrom voryael-v0.7.1-pulsar-x86_64-installer.iso \
  -drive if=none,id=target,file=voryael-target.img,format=raw \
  -device ide-hd,drive=target,bus=ide.0,unit=0,serial=target01
```

1. Select **Install Voryael**. **Try Voryael** opens a temporary desktop
   with RAM-backed storage. **Power & tools** includes shutdown and restart.
2. Select English or Spanish, test US QWERTY or Colemak and choose region,
   UTC offset and clock format. Ethernet starts automatically. For a VM,
   replace `-nic none` above with `-nic user,model=virtio-net-pci`. **Continue
   offline** works without a NIC. [Intel Wi-Fi](docs/wifi.md) is experimental.
3. Choose **Select disk** or press **Enter**. Use **Rescan** for detection
   errors. Tab/arrows move focus, Enter activates and Esc goes back.
4. Choose one or two private volumes. Manual mode sets the second volume's
   size in whole MiB. Both must be at least 16 MiB. Existing partitions
   cannot be resized, overwritten or used for a side-by-side installation.
5. Review the model, serial, capacity and layout before confirming. Choose:
   - `FRESH` **only for a disk you know is new and blank**, such as the file
     just created above. Setup checks the installation areas. **Data elsewhere
     can go undetected and be lost.**
   - `ERASE` for a full blank check. It reads every sector and refuses existing
     data. Its duration grows with disk size. Neither option securely erases a disk.
6. Setup verifies the embedded image, prepares both GPT copies, reads back
   the boot payload and creates the ext4 volumes. Progress and estimated
   time remaining are per step. Cancel is available through verification.
7. Remove the ISO and boot the disk. First run creates the local accounts
   (4–16 printable ASCII characters per new password), names the computer,
   previews wallpaper and accent, and sets automatic Ethernet after login.
   **Start Voryael** opens the owner's desktop. Later boots require login.

The installer checks hardware entropy before writes. Interruptions during
copy can be retried with the identical ISO, disk, split and confirmation
word. An interrupted format requires a new blank target. See
[recovery](docs/filesystem-overhaul-progress.md#installer-and-recovery-guide)
and [installation times and I/O counts](docs/filesystem-overhaul-progress.md#installer-performance).
The [source and licensing record](installer/slint/README.md) covers the Chromium inputs.
Safe graphics (800×600) and read-only diagnostics remain Limine entries.

## Try the Live desktop

```sh
qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -boot d \
  -cdrom voryael-v0.7.1-pulsar-x86_64-live.iso
```

Choose **Start → Browser**, or type `browser` in Terminal. Use **Ctrl+L** to
enter a URL. Live uses a temporary ext4 profile by default. To retain data
between QEMU sessions, [prepare a dedicated image and select the persistent
USB entry](docs/wiki/Filesystems.md#live-profiles). Type `keybinds` in Terminal for the full
[shortcut reference](docs/keybinds.txt).

## What is in Pulsar

- **Desktop** — tiled and floating windows, Voryael Search (**Super+Space**),
  Control Center (**F3**), quick settings, notifications, a real-time clock and
  a taskbar with running-state indicators.
- **Applications** — Terminal, Explorer, Code, Photos, System Monitor, Settings,
  About and Disks. Start also launches Lua, Python-style and WebAssembly
  runtimes, each in a private foreground process.
- **Private profiles** — per-account documents, clipboard and history; session
  reset clears them without touching other accounts.
- **Storage** — validated GPT, native ext4 with extents and JBD2, bounded
  FAT32 edits on provisioned media, read-only NTFS and external ext4.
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

## Eclipse verification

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

- **Pulsar install target:** a blank ATA primary master, one NVMe controller
  with namespace 1, or Intel ICH9 AHCI port 0. Use 512-byte logical sectors,
  a printable model and serial, and 192 MiB–2 TiB for the v0.7.1
  installer (up to 50 GiB for v0.7.0). Keep the PCI address
  stable between installation and boot. Manual mode changes the private
  profile split only. Published Eclipse requires a blank 192 MiB ATA disk.
- **CPU:** QEMU tests brought up 1–32 logical CPUs. See the
  [Pulsar system requirements](#pulsar-system-requirements) for memory sizing.
- **Graphics:** the desktop needs a linear framebuffer. Emulated VGA and VirtIO
  scanout are tested; native physical modesetting and monitor refresh control
  are unverified.
- **USB:** UHCI and xHCI; EHCI is not initialised. USB storage is limited to
  xHCI bulk-only media, LUN zero.
- **Scheduling:** up to four independent user address spaces execute per
  wave. Threads sharing an address space can migrate at traps and run
  one at a time. Devices and desktop services run on the boot processor.
- **DMA isolation:** Intel VT-d is qualified on a restricted QEMU Q35
  configuration. AMD IVRS and unsupported combinations report no OS isolation.
- **Storage:** new installed profiles use writable ext4/JBD2. External
  inspection is read-only except for specifically provisioned writable media.
  The [native audit](docs/filesystem-overhaul-progress.md#journal-cache-and-recovery)
  is limited to 8,192 entries per directory and 32,768 across the volume.
- **Networking** in Pulsar: QEMU VirtIO-Net, E1000 and E1000e passed DHCP,
  DNS, TCP and Browser HTTPS. Intel Gen3 association, WPA2/WPA3 and radio
  recovery still need [physical verification](docs/wifi.md).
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
./build_iso.sh             # voryael-v0.7.1-pulsar-x86_64-installer.iso
./build_iso.sh --live      # voryael-v0.7.1-pulsar-x86_64-live.iso
```

Prerequisites: a Rust toolchain, QEMU, NASM, GNU `ld`, the Limine bootloader
(`limine --print-datadir` must work), `pycdlib`, dosfstools, mtools, util-linux
`sfdisk`, `mkfs.ext4`/`debugfs`, and `mkntfs`/`ntfscp` for the test fixtures.
Build metadata tools need Python 3.11 or newer. The bare-metal target
`x86_64-unknown-none` is used when installed; otherwise the scripts verify the
sources on the host target and say so.

Each successful ISO build updates `voryael.iso` to that image. After both
commands above it points to Live. The versioned `voryael-v0.7.1-pulsar-x86_64.iso`
alias always refers to the installer. Both builds also copy their outputs
to `/mnt/data/Voryael-files/All-iso` by default. `VORYAEL_ISO_ARCHIVE_DIR`
selects the secondary archive; see the [verified paths and hashes](docs/filesystem-overhaul-progress.md#pulsar-kernel-media).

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

The boot log goes to COM1 serial. Graphical sessions start with no windows
open. Press **Super+Enter** or click **Terminal** in the dock to open the
system console. At `voryael> `, type `help` for the command list: `help`,
`browser`, `sysinfo`, `pci`, `mem`, `net`, `gpu`, `acpi`, `history`, `version`,
`about`, `echo`, `uptime`, `clear`, `flip`, `display` and `pointer`. Line
editing and command history work with the arrow keys and Backspace.

## Project layout

```
boot/                    bootloader configuration
kernel/                  kernel, x86_64 assembly, linker scripts
drivers/                 driver framework and devices
filesystem/storage/      Native ext4/JBD2, FAT32, NTFS and the VFS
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
| [Pulsar installer](docs/filesystem-overhaul-progress.md) · [Eclipse archive](docs/eclipse-installer.md) | Workflow, recovery, hashes, evidence |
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
