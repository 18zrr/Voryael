# Voryael - Project Status

## Pulsar kernel

**[Voryael v0.7.0 — Pulsar](https://github.com/18zrr/Voryael/releases/tag/v0.7.0)**
uses the [`p11-pool` checkpoint](docs/overhaul-progress.md#kernel-development-report)
on `overhaul/rebirth`. See the [system requirements](README.md#pulsar-system-requirements).
Results in the sections below this one
refer to their respective earlier builds.

[DONE] `cargo build --workspace --locked` and
`cargo test --workspace --locked` passed: **185 passed, zero failed,
one ignored**. The opt-in
FAT recovery case passed separately. Both freestanding release feature
sets compiled. `build.sh`, `test_build.sh`, both disk image scripts and
the installer and Live builds passed. The two ISO source bundles matched
across 748 entries. Offline kernel tests and both freestanding builds
from the extracted installer sources passed with the local toolchain,
cached dependencies and application archive.

[DONE] The [QEMU matrix](docs/overhaul-progress.md#kernel-verification-matrix)
covered direct PVH, SeaBIOS, OVMF, 1/2/4/8/16/32 vCPUs and 256 MiB–6 GiB
across distinct probes. All 32 CPUs came online in the largest guest.
Two-socket SMT probes passed with sparse APIC IDs on xAPIC and x2APIC.
Verified per-CPU state, weighted preemption, migration, TLS and SIMD,
cross-CPU TLB invalidation, service COW, event and pipe waits, memory
pressure cleanup, supervisor permissions, timer delivery, power button,
shutdown, watchdog and crash recovery. Installed pipelines returned
every frame and process lease after 39 launches at each of four CPU counts.
USB, NVMe, ext4 recovery, Ethernet, Browser failover, account isolation,
signed updates and rollback passed their respective gates.

[DONE] Reproduced a [32-CPU timeout](docs/overhaul-progress.md#frame-allocator-contention)
and replaced the single physical allocator lock with 32 independently
locked banks. The rebuilt Live kernel completed the same workload with
all 31 secondary CPUs confined to one host CPU. It returned all 1,517,959
free frames. A stopped-guest table walk confirmed 32 private entry states,
64 unmapped guards and 512 distinct worker stack pages. Also fixed blank
Terminal file previews and removed redundant VGA text scrolling.

[DONE] The [installer and Live images](docs/filesystem-overhaul-progress.md#pulsar-kernel-media)
passed SHA-256 verification in the project and permanent archive. Both
firmware paths passed diskless Try and Live file readback after a cold boot.
Five [fresh installations](docs/filesystem-overhaul-progress.md#installed-systems-after-frame-banking)
passed disk-only enrollment and login: SeaBIOS and OVMF on ATA, OVMF on
ICH9 AHCI, and OVMF on NVMe with TCG and KVM. Every installed ESP contained
the expected kernel. OVMF ATA safe graphics passed.

[PARTIAL] In the [matched four-vCPU KVM comparison](docs/overhaul-progress.md#current-kvm-results),
median costs fell 32.0% for scalar calls, 9.8% for thread creation and
join, 58.8% for paired messages and 21.6% for the complete 8 MiB mapping
lifecycle. First touch cost 75.4% more and voluntary yields 42.5% more.
Separate [stack-size controls](docs/overhaul-progress.md#thread-creation-and-stack-size)
showed slower 4 KiB thread creation and faster 64–128 KiB cases on KVM.
Cold boot to the prompt took 2.116 → 2.087 s. An [installed ext4
replacement](docs/overhaul-progress.md#installed-ext4-transactions) took
122.32 → 91.97 ms and warm `cat` 14.52 → 0.95 ms. The latter issued
zero disk I/O. The [static kernel footprint](docs/overhaul-progress.md#kernel-footprint)
including BSS grew by about 6 MiB.

[DONE] With [32 requested vCPUs](docs/overhaul-progress.md#current-tcg-scaling)
the baseline brought eight online; the new kernel brought all 32 online.
Over three idle seconds the QEMU vCPU threads used 47.65 → 0.22 host CPU
seconds in the TCG sample. The former excess came primarily from the
unstarted CPUs. In the [installed desktop comparison](docs/overhaul-progress.md#current-installed-desktop),
the move, resize, workspace and overview medians changed by at most
1.3 ms. Browser start-page captures matched pixel for pixel.
In a [four-process pipeline](docs/overhaul-progress.md#installed-process-setup),
the median gap between launch records fell from 1,416 to 355 µs.
KVM tracing showed eight data-port exits instead of 2,048 for the same
eight ATA sectors. Removing invisible VGA scrolling also reduced the
delay between command output and the next prompt.

[PARTIAL] Independent address spaces can run in parallel in batches of
four. A shared address space runs one thread at a time. The boot processor
owns brokers, device progress and the 100 Hz ABI tick. Two NVMe reads can
overlap; writes and barriers serialize. Intel VT-d passed on a restricted
virtual Q35 topology. AMD IVRS is detected without DMA remapping.
See the [remaining work](docs/overhaul-progress.md#kernel-continuation).

[BUG] KVM/OVMF can spend over 120 seconds loading emulated ATAPI or
ATA media before kernel entry. The current ATA disk reached setup in
120.90 seconds. The KVM/OVMF optical matrix uses firmware VirtIO-SCSI.
An earlier [NVMe disk boot](docs/filesystem-overhaul-progress.md#nvme-firmware-investigation)
failed before the kernel banner. The byte-verified disk reached setup
under TCG and with different KVM host affinity. The cause is unresolved.
[UNTESTED] Physical SMP, IOMMU, installation, storage durability, power
management and network hardware.

## Pulsar native networking

[DONE] At the networking checkpoint, locked workspace build and tests:
172 passed, zero failed, one opt-in FAT recovery test skipped and passed
separately. Both freestanding
kernel builds passed, including from the archived sources. The [networking
installer](docs/filesystem-overhaul-progress.md#native-networking-installer)
booted in QEMU on SeaBIOS and OVMF with automatic DHCP and offline
continuation. The same payload passed fresh offline installation, disk-only
enrollment, ext4, two-account and application checks on both firmware paths
and safe graphics on OVMF. Both installed kernels matched the final ISO
and the Ethernet fixture byte-for-byte.

[DONE] In QEMU, VirtIO-Net, E1000 and E1000e passed NAT DHCP, ping and link cycling,
host-only IPv4 and IPv6 link-local and guest-to-guest IPv4 on a TAP
bridge. Snapshots of the fresh offline installation resolved `example.com`
and rendered it over HTTPS on all three devices. Additional tests verified
HTTP, TLS certificate rejection, routing, login traffic policy, owner-only
interface changes, DNS recovery, signed package handoff, installer Ethernet
and encrypted first-run profile import. After a link failure, new Browser
requests used E1000e and then returned to VirtIO when its lease recovered.
See [build-specific results and
measurements](docs/overhaul-progress.md#stage-pulsar-native-networking).

[PARTIAL] The native [Intel Gen3 station](docs/wifi.md) includes offline
firmware, scan, open/WPA2/WPA3 join, key handling, reconnect, diagnostics
and power control. Its 63 `wlan` tests include firmware, station, security,
reorder and encrypted storage cases. [BLOCKED] Physical AX211 acceptance
needs a dedicated machine boot or separately assigned adapter. No physical
RF, Ethernet or suspend/resume result. VMXNET3 is detected but unsupported.

## Pulsar native dock

[DONE] The [native dock](docs/desktop_manual.md#dock) and Settings preview
are integrated. Locked workspace build and tests passed (109 passed, one
ignored). Installed QEMU checks include grouped Explorer windows across
desktops, dock reordering, materials, five motion profiles, live Browser
preview, Code and Photos focus handoff, ZP7/8/9 profiles, mixed-scale
VirtIO output selection, VirGL presentation and 4K lock/recovery. See the
[verification record](docs/visual-overhaul-progress.md#pulsar-native-dock).

[DONE] The [dock installer](docs/filesystem-overhaul-progress.md#native-dock-installer)
passed archive checksums, source and payload inspection, fresh QEMU BIOS and
UEFI installations, disk-only enrollment and login, ext4 checks and UEFI
safe graphics. Both installed kernels match the desktop test kernel.

[PARTIAL] One dock on a selected logical head. The software compositor
uses the existing GPU presentation path where available. Other clients
show window geometry rather than Browser-style committed pixels. Physical
display hardware is unverified.

## Advanced Afterglow

[DONE] The desktop and setup share the 22×22 Bibata Modern Classic pointer.
QEMU verified switching setup to 44×44 and back without leaving a trail.

[DONE] The previous [Bibata installer](docs/filesystem-overhaul-progress.md#advanced-afterglow-installer)
passed source, checksum, GPT and FAT32 checks. Locked workspace build and
tests passed (101 passed, one ignored). Before the pointer refresh, separate bare-metal
`installer-media` and `installed-system` builds with ext4 qualification passed.
That earlier ISO passed QEMU BIOS and OVMF ATA, OVMF NVMe and ICH9 SATA
installation. The installed kernel passed safe graphics, wrong-root
refusal and signed update/rollback testing. See the [measured desktop
results](docs/visual-overhaul-progress.md#advanced-afterglow-measurements).

[PARTIAL] Native palette and panel editing, shell and application updates
on the Pulsar ext4 desktop. QEMU verified the ZP8 round trip, VT1 and VT2
preview, theme exchange, dock reordering, notification filtering, transfer
retry, separate profile state, mixed-scale output revocation and owner
unlock. See [guest screenshots](docs/visual-overhaul-progress.md#qemu-screenshot-index)
and the [desktop verification record](docs/visual-overhaul-progress.md#advanced-afterglow--pulsar-working-tree)
for build-specific results and remaining work.

## Pulsar setup and first boot

[DONE] The development ISO starts the standalone native installer. The
installed kernel handles first boot and subsequent authentication. QEMU
exercised offline installs, RAM-only Try, Ethernet, disk-only boot, two
private profiles, manual sizing, password retries, login after enrollment,
safe graphics, interrupted copy and torn enrollment publication.
QEMU also verified Spanish enrollment after ejecting the ISO, retained
desktop choices, copy-only v5 migration, signed update approval and rollback
on ATA, and snapshot boot trials on NVMe and ICH9 AHCI.
See the [build-specific verification record](docs/filesystem-overhaul-progress.md#development-installer-iso)
and [Chromium reuse ledger](installer/slint/README.md).

[PARTIAL] Manual layout is limited to the two-profile split on blank
disks. Wired DHCP works; Wi-Fi authentication still needs AP testing.
Physical installation, VirtualBox and VMware are [UNTESTED].

## Pulsar filesystem transition

[DONE] Locked workspace build and test (97 passed, one opt-in FAT test
ignored, previously passed separately), bare-metal qualification compilation
using portable backends, and 16 optimized journal cases. BIOS and OVMF installed the
gated ext4 system and private profiles; both users, Code and Browser were
exercised. ATA and NVMe data probes passed dirty restart and clean detach.
A Linux QEMU guest mounted native ext4 and replayed wrapped JBD2. A v5
copy migrated, booted and passed signed update, package and rollback tests.
[PARTIAL] The desktop `/` remains a private account namespace. The kernel
owns the separate system mount for credentials and package data.
[BLOCKED] Enrolled-system conversion, wider durability testing and v5
retirement remain outstanding. [DONE] The pre-OOBE Pulsar installer
passed a 50 GiB BIOS installation and final-group cold readback on ATA.
Host replay and independent
checks passed on a 51,024 MiB profile. QEMU rejected 51,201 MiB without
writes. QEMU/OVMF installed on a decimal 50 GB disk, verified both
accounts and read a saved file after a safe graphics reboot.
The previous 16 GiB build passed host
replay and allocation checks in the last group of a 16,208 MiB profile.
QEMU BIOS installed on 16 GiB and refused a disk containing only a
nonzero final byte. On a private copy, QEMU/KVM wrote a file in the
last block group and read it after a cold boot. Offline checks passed.
QEMU/OVMF installed on 6 GiB, verified two 2,992 MiB profiles, and
read a saved file after rebooting into safe graphics. Earlier two-account
QEMU installs on 192 MiB BIOS and 1 GiB OVMF passed disk-only login, account
isolation and offline checks. The OVMF safe entry also passed. A decimal
5 GB QEMU ATA installation booted and verified a 4,592 MiB profile. At
the previous 5 GiB limit, QEMU/KVM verified a 4,944 MiB profile, file persistence
across restart and refusal of a disk with only its final byte set. Both ISO
copies and the previous fixed-size ext4 backups were verified by SHA-256. See the
[filesystem ledger](docs/filesystem-overhaul-progress.md).

## Desktop work in progress

The [visual overhaul log](docs/visual-overhaul-progress.md) covers native
scrollable columns, workspace switching, the appearance preview, software
glass, and the installed authentication UI. [PARTIAL] VirtIO contact
gestures and optional VirGL presentation are implemented; GPU scene effects,
physical touchpads and general application surfaces remain open. The
development series is **Voryael v0.7.0 — Pulsar**. [DONE] Locked workspace
build, 74 tests and dual-copy development installer checksums passed.
[DONE] BIOS and UEFI offline installs, disk-only authentication, safe
graphics, Browser, contact gestures, 4K lock recovery, mixed-scale 2D
and VirGL readback passed in QEMU. [PARTIAL] The scene-time results vary
by workload and exceed the 60 FPS budget. See the
[Pulsar captures](docs/visual-overhaul-progress.md#pulsar-screenshots).

Published release: [Voryael v0.6.0 — Eclipse](https://github.com/18zrr/Voryael/releases/tag/v0.6.0).
The previous release is ZenithOS v0.5.0 — Nebula.
The published Eclipse ISO boots a freestanding Slint port of the Archinstall-ZFS
interface. The [Eclipse verification record](docs/eclipse-installer.md) covers
the installer, supported target, comparison captures and release gates.
Earlier phase results remain in the [overhaul ledger](docs/overhaul-progress.md).

## Installed applications and SDK

The installed system launches separate x86_64 userspace processes for
Terminal, Code, Photos, Lua, MicroPython and Wasmi. Foreground pipes,
selected documents, terminal input and optional outbound TCP are bounded by
the [SDK ABI](docs/native-app-abi.md#installed-foreground-abi-v1). System
packages and signed third-party packages are managed by the first account.
The [stage ledger](docs/overhaul-progress.md#stage-installed-applications-and-native-sdk)
records the installed-system tests and limits.

## Graphics and window layouts

The [graphics stage](docs/overhaul-progress.md#stage-graphics-and-window-layouts)
adds opt-in VirtIO 2D scanout, a hardware-backed VirGL clear/readback test,
two-output integer scaling and native dynamic tiling. The desktop and Servo
continue to render in software. **Physical Intel BLT acceptance is open**;
the Comet Lake diagnostic has not run on the target device.

## Local updater and packages

Installed systems have a signed package store and native Settings controls.
System staging and boot-confirmed recovery use a stopped QEMU image and a
host manager. Builds require explicit root provisioning to accept updates;
there is no public repository. See the [operator guide](docs/updater.md)
and [stage evidence](docs/overhaul-progress.md#stage-updater-and-packages).

## Wireless and Bluetooth stage

The [historical discovery stage](docs/overhaul-progress.md#stage-wireless-and-bluetooth)
preceded the [Pulsar station port](#pulsar-native-networking). The desktop
has a passive BLE scan control for a responding controller. USB HCI
scan-state tests passed on the host; physical BLE scan and secure pairing
remain unverified.

## Local installer and accounts stage

The default ISO starts setup. It carries an offline BIOS/UEFI disk
payload with the full desktop and Servo. Setup accepts one explicitly
confirmed blank 192 MiB–50 GiB disk on primary ATA, NVMe namespace 1
or ICH9 AHCI port 0. Nonblank disks are refused except verified copy retries.
[DONE] Click Select disk or press Enter to proceed without typing the serial.
QEMU verified direct selection, inline errors, rescan and Back. The installer
still verifies disk identity and scans every sector before writing.
[DONE] New passwords accept 4–16 printable ASCII characters. QEMU BIOS
verified both limits, retries for invalid lengths and confirmation mismatch,
and disk-only login. Existing credentials remain valid.
The installed system requires a named account, mounts its private profile
and provides Disks, lock and logout. Installer USB persistence is limited to
language, keyboard and a sanitized status code. See the [acceptance record,
source audit and limitations](docs/overhaul-progress.md#stage-installer-media-accounts-and-disks).

## Local storage stage

The kernel shell can list mounts and dispatch paths to v5, FAT32, NTFS and
ext4. Explicitly provisioned FAT32 volumes passed guest file edits, host
filesystem checks and interrupted-write recovery. NTFS and ext4 are
restricted to read-only subsets. Existing v5 disks retained their layout
and booted with the previous kernel after a clean rollback. The 53 workspace
tests and separate recovery, desktop and Servo gates passed. See the
[storage ledger](docs/overhaul-progress.md#stage-storage) for the ISO,
five source-review pins, test scope and remaining limits.

## Local xHCI and NVMe hardware stage

QEMU tests exercised boot keyboard and mouse hotplug, keyboard input behind
a USB2 hub, and a guest read of the kernel ELF header from USB optical media.
An explicitly selected NVMe namespace persisted the installer manifest
through clean and cold reboots. Tests also checked a 4 KiB namespace refusal,
real I/O timeouts, PS/2 fallback and byte-for-byte preservation of blank and
unselected disks. ATA remains the default. See the [scope, source audit and
test commands](docs/overhaul-progress.md#stage-xhci-and-nvme).
No physical controller or namespace has been verified.

## Local core architecture

The kernel has booted with 1, 2, 4 and 8 QEMU vCPUs. Each AP ran two
timer-preempted kernel workers, allocated and returned frames, and
acknowledged remote TLB invalidations. Two CPL3 services with distinct
page tables exchanged bounded messages and a read-only grant. A protection
fault terminated the receiver; its peer finished and the desktop started.
Injected Rust panic and kernel exception records matched the linked ELF's
build ID. `nosmp` and the PVH demand-page fallback reached the shell.
The four-vCPU Servo desktop suite, guest TLS trust/rejection checks,
native ABI suite, desktop polish and old-disk rollback also passed.
See the [core results and limits](docs/overhaul-progress.md#stage-core-architecture).
User processes and ordinary desktop tasks remain on the boot processor.

## Prior Nebula development and release verification

Local Wi-Fi bring-up (after the published release): the Live ISO reads an
AX200 firmware file and reports PCI wireless candidates in Network settings.
Three QEMU boots verified missing, truncated and present firmware and
secondary-bus multifunction PCI discovery. No wireless link or chipset has
been verified. See the [source audit and hardware gate](docs/wifi.md).
The desktop regression runs passed for Servo, storage and reboot persistence,
Nebula desktop controls, desktop and Nightfall polish, and both PS/2 and USB
pointer input. The standalone Stylo, engine-runtime and JavaScript interpreter
suites also passed. These tests used QEMU, not a physical wireless link.

**Verified on this build:** locked workspace build and 52 passing Rust tests.
With 512 MiB in QEMU, the BIOS ISO, BIOS disk, and OVMF UEFI disk reached
the graphical shell; PVH reached the text shell. The ISO's safe-graphics and
text-recovery entries also booted. The pointer suite exercised modes from
640×480 through 3840×2160 (64 MiB virtual VGA memory for 4K), wheel input
and Explorer activation with PS/2 and USB mice.

`tools/test_nebula_desktop.py` verified fuzzy file reveal, no-match handling,
interrupted snap/restore, cursor underlay restoration in all four orientations,
logout confirmation/cancellation, saved motion choices and reboot. With
`--previous zenithos-v0.4.1-aurora-x86_64.iso`, it first creates an Aurora
v4 record and checks that Nebula preserves its existing fields. The v1–v3
reader is retained; those older records were not separately boot-tested.
Super+Space also opened Search in a guest with a USB keyboard attached.

The desktop polish, storage and editor regressions passed, including a failed
preference save, Explorer operations across reboot, screenshot decoding, and
byte-for-byte preservation of an unrecognized disk.

The desktop runs in the native software compositor. `tools/bench_desktop.py`
measured the QEMU vCPU thread at 1280×800 with Settings open, a disposable
disk and 512 MiB RAM. Each motion trial sent 180 relative pointer events on
empty desktop over three wall-clock seconds:

| Guest | Idle vCPU seconds | Pointer-motion vCPU seconds |
|---|---:|---:|
| v0.4.1 Aurora | 0.03 | 2.67 |
| v0.5.0 Nebula, Balanced | 0.04 | 0.11 |

A separate Nebula run with `--frames` counted 180 cursor-only presents
during motion and zero at idle. This measures a light pointer workload;
window redraws, dragging, higher resolutions and host scanout can behave
differently. There is no hardware acceleration or VSync in this backend.

**Scope:** Search uses bounded in-memory results from the active Explorer
listing plus app and settings catalogs; there is no disk-wide file index.
Audio volume and wireless management are unsupported. Physical hardware
performance and sustained 60 FPS for full-scene animation are unverified.

## Aurora storage verification

The locked workspace build and 48 tests passed. In QEMU, Aurora reopened a
Nightfall data disk and copied its saved note through Explorer. The desktop
storage regression also preserved an unrecognized disk byte for byte. See
[release notes](RELEASE_NOTES.md) for journal and mount checks.

## Earlier desktop verification

- **Workspace**: `cargo build --workspace` is clean and
  `cargo test --workspace` reports **31 tests / 42 suites / 0 failures**.
- **Boot paths**:
  - QEMU PVH direct load: `cd kernel && make qemu` reaches the interactive text
    shell. This path has no linear framebuffer, so it stays text-only.
  - Limine BIOS image: `./build_image.sh` produced `zenith.img` (MBR + FAT16,
    `limine-bios.sys`, `limine.conf`, native Limine kernel). Verified to reach
    the graphical desktop and log `[wm] compositor 1280x800, mouse=1`; a USB HID
    mouse attached with `-usb -device usb-mouse` enumerates and drives the
    cursor.
  - Limine UEFI image: `./build_uefi_image.sh` produced `zenith-uefi.img` with an
    EFI System Partition containing `BOOTX64.EFI` under `/EFI/BOOT/`. Verified
    with OVMF at **512 MiB** of guest RAM, including USB HID mouse enumeration
    and input; at 128 MiB the Limine loader reports
    `High memory allocator: Out of memory` before the kernel starts.
  - Early BIOS ISO: `./build_iso.sh` produced the 16 MiB `zenith.iso`, verified to
    reach the graphical desktop with USB HID mouse input.
- **Desktop and window manager** (`kernel/src/wm.rs`):
  - Software compositor: cached gradient wallpaper and three preallocated
    full-screen surfaces (about 95 MiB at 4K) blitted to the framebuffer;
    dirty-only redraws capped at roughly 100 Hz.
  - Display settings: live resolution switching on QEMU standard VGA and
    VirtualBox VBE through Bochs VBE, with 720p/1080p/1440p/4K presets and a
    custom `WIDTHxHEIGHT` field. The previous mode is restored if a request is
    rejected. Physical-GPU mode setting and monitor-Hz control are not
    implemented.
  - Text: antialiased 10×20 DejaVu Sans Mono glyphs alpha-blended into the
    compositor and shared by the terminal and all window-manager text.
  - Window manager: focus/raise on click, title-bar dragging, bottom-right
    resize grip, minimise, maximise/restore, close, rounded corners, drop
    shadows and per-app title icons.
  - Built-in windows: Terminal, System Monitor, Settings, About and Browser.
    The Live ISO bundles [Servo in native userspace](docs/browser-port.md).
    A 512 MiB QEMU desktop rendered the start page, a guest HTTP page and an
    Explorer-selected download, responded to JS mouse/keyboard events, switched
    tabs, reloaded, maximized, closed and reopened. Downloaded bytes and SQLite
    bookmark/history rows were checked on the guest disk. The browser reopened
    bookmarks after reboot, supported a diskless session, and preserved existing
    downloads on a name collision. Cancelled and failed downloads left no file.
    Entering a URL in Voryael Search launched Browser from a cold start. A
    scrollable page responded to both wheel directions, and a newly loaded
    page applied its `prefers-reduced-motion` CSS after the Settings change.
    WebView TLS tests accepted a valid chain and rejected unknown issuer, name
    mismatch and expiry; the guest also loaded `https://example.org/` with
    its default roots.
  - Taskbar: centred Start button, four pinned app icons with running/focused
    indicators and hover feedback, link-status indicator, and a CMOS real-time
    clock that repaints when the minute changes without input.
  - Start menu: click or **F1**, type-to-filter search, arrow-key and mouse
    selection, Enter to launch, Esc or outside click to close, plus an Installer
    entry that opens the graphical wizard.
  - Settings accent swatches recolour window accents, the Start button, taskbar
    indicators, headings and the terminal caret live.
  - Focus-aware input: the terminal receives typing only while it is the active
    window; the Start menu owns the keyboard while open.
  - Installer remains a modal direct-to-framebuffer surface: mouse events are
    flushed around it and the desktop is restored when it exits.
- **Mouse**: PS/2 mouse on IRQ12 (`kernel/src/mouse.rs`) with three-byte packet
  assembly, plus a USB HID boot-protocol mouse on UHCI (`kernel/src/usb.rs`).
  Both feed one shared queue with three buttons, screen clamping and 128
  events. The USB driver resets the controller and root port, enumerates the
  device through endpoint-0 control transfers, selects the boot protocol and
  polls the interrupt IN endpoint from the shell loop. Cursor movement, clicks,
  dragging, resizing and closing were verified by QEMU monitor injection on
  PS/2 and USB.
- **Kernel subsystems**:
  - 64-bit trampoline: GDT, PAE, SSEFXSR, EFER.LME, identity page tables.
  - COM1 serial console plus 80x25 VGA text console with scrolling.
  - IDT with 48 handlers, PIC remapping, PIT at 100 Hz with EOI.
  - PS/2 keyboard (IRQ1) with scancode translation, input buffer and a raw
    scancode ring used for F1/F12 handling.
  - Page-fault handler reporting CR2/error code/RIP.
  - Syscall MSRs (`STAR`, `LSTAR`, `FMASK`) and a basic dispatcher
    (read/write/open/close).
  - Real page tables: 4-level identity + higher-half map, CR3 switch, 4 KiB
    demand paging with a verified page-fault recovery test
    (`write 0xdeadbeef to unmapped 0x600000 → handler maps page → read succeeds`).
  - Exception vectors 0–31 have IDT entries. Current fatal reports redact
    data-bearing registers; see the core architecture section above.
  - Real PCI configuration-space enumeration via I/O ports 0xCF8/0xCFC.
  - ATA PIO sector reads/writes (verified against the boot disk's MBR).
  - Voryael FS on-disk persistence over ATA: format/mount/create/write/read/
    unlink, Unix-style rwx permissions with owner/group and chmod/chown,
    nested paths, multi-block directories, write-ahead journaling with
    replay, extent-based addressing with 64-bit sizes (files up to 2 TiB,
    verified with a 200 GB sparse file), and a common VFS trait shared
    with FAT32/NTFS/ext4. Verified by a boot counter
    that increments across real reboots (`1 → 2 → 3 …`). FAT32 and NTFS read
    drivers mount test partitions and read `HELLO.TXT` from disk. The ext4
    driver is validated against a real `mkfs.ext4` image.
  - ACPI RSDP discovery from BIOS/Multiboot2/Limine, and e1000 detection with
    EEPROM MAC and link-status reads (verified: `52:54:00:12:34:56`, link up).
  - Limine memory-map parsing, a 1024x768x32 linear framebuffer, an antialiased
    10×20 bitmap-font text console, and the compositing desktop described above.
  - e1000 RX polling with ARP request/reply handling and an IPv4 network stack
    (DHCP DISCOVER/REQUEST, UDP echo on port 7, TCP SYN/SYN-ACK and echo).
  - Limine native protocol requests (framebuffer, HHDM, RSDP, memory map) and
    Multiboot2 fallback information.
  - NVIDIA GPU detection plus BAR/MMIO boot-register probing (`nvidia.rs`).
  - UHCI USB host controller: host reset, frame list, linked queue heads, port
    reset/status, endpoint-0 control transfers, `SET_ADDRESS`,
    `SET_CONFIGURATION`, HID `SET_IDLE`/`SET_PROTOCOL`, and interrupt-IN polling
    for a boot-protocol mouse. PCI config space disables PS/2 legacy routing so
    HID reports reach the driver.
  - Cooperative scheduler with per-task stacks; interactive shell and periodic
    heartbeat task.
- **Userland / libraries / drivers / filesystem / GUI**: all crates compile;
  logic with meaningful behavior is unit-tested. The live desktop is kernel-side
  (`kernel/src/wm.rs`); the `voryael-ui` crate remains a host `Surface`/theme
  model used by tests and demos.

## Known limitations

- `rustup` is not installed here, so `x86_64-unknown-none` cannot be added; the
  QEMU/Limine images are built from the host static library. This validates the
  boot path and kernel logic but is not a pure cross-compiled bare-metal build.
- PVH recovers a designated 4 KiB demand page. Limine has a bounded,
  reclaimable frame pool; general demand paging is not implemented.
- USB boot HID is implemented for UHCI and xHCI. EHCI is unsupported. USB
  storage is limited to xHCI bulk-only media, LUN zero. Only the installer
  has a write path, restricted to its separately marked USB preference sector.
- The kernel mount table exposes bounded FAT32 root-file edits only on
  provisioned images. NTFS scans a small contiguous MFT; external ext4 admits
  clean supported media with or without a journal. Both are read-only. V5 retains its extent layout
  and inode permissions, with stronger journal verification; no snapshots.
  See [storage acceptance and limits](docs/overhaul-progress.md#stage-storage).
- Framebuffer graphics are provided by Limine (VBE/GOP). Live resolution
  switching is limited to Bochs VBE adapters (QEMU/VirtualBox); physical PCs
  use the boot-time mode. The secondary VirtIO backend supports a horizontal
  mixed-DPI desktop. Composition, snapping and dynamic tiling run on the CPU.
  Monitor refresh rate remains host/firmware-controlled.
  `nvidia.rs` detects NVIDIA GPUs and reads boot registers only — GSP firmware,
  engine programming and mode setting are not implemented.
- The graphical desktop requires a Limine framebuffer; the direct PVH path is
  text-only.
- Userland apps run as host harnesses, not OS processes; no syscall-using apps.

## Next steps

1. Generalise paging, page-fault recovery, and APIC-based preemption.
2. Validate physical xHCI and NVMe devices; extend hub and namespace coverage.
3. Syscall-backed userland processes and wiring the `voryael-ui` crate to the
   live compositor.
4. Verify physical Intel BLT on the selected Comet Lake device; expand
   the bounded two-output layout only after graphics acceptance.
5. Validate e1000 RX with live traffic.
6. Native GPU mode setting (requires hardware/firmware not available here).
