# Voryael v0.7.1 — Pulsar

## Advanced Kernel Overhaul — released in v0.7.1

[DONE] Native thread groups can query a thread's wait state, CPU mask,
runtime, migrations, slice count and detach flag. A joinable result keeps
its final counters until collected or detached. The new call is in the
working source following the `k4j` media build.

[DONE] The scheduler can move planned threads between eligible CPUs when
overlapping affinity masks leave a CPU idle. Boot memory now tracks the
number of AP interrupt tables actually needed. The 159 MiB NVMe/xHCI
login test passed on KVM and TCG with the full 19 MiB Argon2id workspace.
This result applies to the tested virtual machines.

[DONE] A native wait whose deadline has passed can no longer be woken
as a successful wait. ELF signal handlers can inspect the sender,
registers and signal mask with `SA_SIGINFO`. The kernel restores its
saved context even if the application edits the snapshot.

[DONE] Sequential writes to anonymous memory can allocate up to 256 KiB
at a time after a full 64 KiB interval has been written. The wider
allocation is disabled with an active swap pager or under memory pressure.
Swap remains off by default.

[DONE] Compute-only families and multithreaded ELF programs can keep
running on their assigned CPUs across timer interrupts when no broker
work is due. Pipe storage is cache-line aligned. The ELF runner supports
waiting on up to 128 futex words and receiving queued signal values
through `rt_sigtimedwait`. Absolute waits and timer descriptors now share
a fixed clock origin. These interfaces are scoped to one launch.

[DONE] Native boot workloads can switch threads independently on each
occupied CPU for up to four ticks between placements. `max-run-ticks`
can shorten the default 90-second limit for a launch and its descendants.
Crash reports now capture the caller before compiler stack allocation
can move the trace to a different page.

[DONE] Native applications can reclaim zero-filled private pages and
reload a file snapshot at the same address. Refresh refuses to discard
private edits without explicit permission. See the [native ABI](docs/native-app-abi.md).

[DONE] The installed system console now supports [background jobs](docs/terminal_manual.md#background-jobs).
Use `bg`, `jobs`, `wait` and `fg` to run and collect noninteractive pipelines.
Locking or accepting suspend ends those jobs. A private Voryael UI process
plans the installed dock, panel, overview and tiled window positions.
Live and recovery retain local layout. Graphical startup keeps Terminal closed.

[DONE] A timer interrupt during a pipeline launch no longer leaves available
processors unused by an uncontested background job. A foreground job that
can keep running stays eligible after the desktop processes input. Software
standby checks quiet USB controllers less often and still checks queued
input on each wake. See [standby and USB tests](docs/overhaul-progress.md#software-standby-and-usb-wake)
and [installed launch measurements](docs/overhaul-progress.md#installed-launch-latency-on-k4e).

[BUG] One emulated BIOS/ATA [restart after logout](docs/visual-overhaul-progress.md#dock-restart-on-k4e)
did not return to login within 30 seconds. Four further attempts passed.
The original timeout remains unexplained.

[PARTIAL] The isolated ELF runner adds a temporary writable directory tree,
sparse private snapshots, shared RAM-file and anonymous pages, `memfd`
seals, descriptor limits, `epoll` for streams and counters, `timerfd`,
alternate signal stacks, futex requeue across aliases and non-PI robust
locks. It also supports `select`/`pselect6`, `rt_sigtimedwait`, conditional
futex wake, thread-style `clone3`, nice values and positional vector I/O.
Shared file changes last only for this launch.
See the [compatibility inventory](INTERFACES.md#elf-compatibility-and-posix-scope)
for the exact scope. The native kernel now groups contiguous journal writes,
streams up to eight NVMe commands and recognizes abandoned paging files
when swap is next enabled on the account volume.

[DONE] Children of the paired IPC services can execute on other CPUs while
their parents continue. A shared dispatch order prevents one family from
monopolizing a pinned CPU. Cancellation waits for a safe return before
releasing memory. Small stacks and single-page mappings use less backing
and metadata. The [development record](docs/overhaul-progress.md#current-development-checkpoint)
lists the guest tests and benchmark controls.

[WIP] Native threads and the separate ELF experiment can run on multiple
CPUs inside one process. Thread, process, pipeline, descriptor and I/O
limits are configurable. The heap grows on demand, compositor buffers
follow the active display and sparse mappings can return individual pages.
Native applications gain cancellable file and TCP requests with waitable
completion tickets, private file views and conditional writeback. The kernel
can reclaim clean ext4 blocks and page private anonymous memory to an
encrypted file on an explicitly enabled account disk. Paging defaults to
off. The kernel and nine foreground packages now support
randomized loading. The tested Q35 configurations isolate DMA from NVMe,
xHCI and Ethernet devices with Intel VT-d or AMD-Vi. See the [verification
record and limits](docs/overhaul-progress.md#advanced-kernel-overhaul).

Native boot programs can create children with private copy-on-write
memory and explicit shared segments. Installed programs run while the
desktop continues to handle input. **Ctrl+Alt+Esc** cancels a foreground
job; **Super+L** closes it before locking, so save edits first. Document
saves check for replacement files even when their bytes are identical.
The xHCI input driver queues multiple reports during slow USB operations.
VirtIO-Net and E1000E can wake the network worker on received packets when
MSI-X or MSI is available. The UDP and TCP diagnostic listeners now require
`net-echo` on a non-account boot.
Native programs can wait on up to 256 TCP records using `vor_tcp_poll`.
The original eight-socket wait remains available. TCP, DNS and profile
limits can be configured independently on developer boots.
PCI discovery and MMIO mappings now grow with the detected devices.
QEMU tests exercised 18 Ethernet adapters with separate DMA domains on
both remappers. Installed graphical applications share the desktop's
refresh schedule, reducing repeated painting while typing in Terminal.

**Power and sessions.** `cpustat` shows per-CPU halt counters and topology.
`cpufreq` reports qualified CPU information. `suspend` enters software
suspend-to-idle (S0), keeping memory and storage powered. Wake with a
fresh Escape press or a supported power button. On installed systems the
owner must authenticate to regain the desktop. Turn Wi-Fi off before
suspending. The system can refuse sleep if it cannot save preferences,
flush storage or stop a device safely. Firmware S3/S4 remains unavailable.

**Files and windows.** Explorer keeps an unsaved draft if the underlying
file changes. Use Save As with an unused name to recover it. The Browser
keeps selected documents and download permissions tied to the account
volume that opened its window. A foreground pipeline can open one
graphical window. The visible editor receives input before a waiting
Terminal reader. A refused display resize preserves the existing desktop.

**Performance.** The installed console now checks the active package set
once per pipeline. A four-stage command returned to the prompt in a
median 1.78 ms versus 2.55 ms at one vCPU, and 2.06 ms versus 2.67 ms
at four. Single-stage timing at four vCPUs was nearly unchanged.
Native profile reads now check identity and permissions in one path walk.
A 4 KiB read cost 44.8% fewer guest TSC units in the one-vCPU test;
write results varied. See the [paired KVM tests](docs/overhaul-progress.md#profile-access-and-application-launch)
for workloads, baseline and limitations.
The tests cover virtual devices. Physical power consumption, storage
durability and radio operation still require hardware qualification.

## Desktop wallpapers — v0.7.1

First run and **Settings → Style** now offer six wallpapers: Lone Pine
(default), Dunes, Frost, City Rain, Peaks and Onyx. Click the wallpaper
name to cycle through them. Existing Meridian, Landscape and Gradient
selections now show Lone Pine, Dunes and Frost respectively.

## Desktop startup — v0.7.1

The desktop starts with no windows open after login and in Live and Try.
Use **Super+Enter** or the dock's **Terminal** icon for the system console.
The text recovery console still opens immediately.

## Large-disk installation — v0.7.1

Setup accepts blank 192 MiB–2 TiB targets with 512-byte logical sectors.
Type `ERASE` for a full blank check. Type `FRESH` **only for a known new
blank disk**. It checks installation areas and can miss other data, which
may be lost. Retry a partial copy with the same ISO, device, partition
sizes and confirmation word.

The installer batches disk transfers, avoids rescanning profiles, initializes
ext4 groups on demand and shows remaining time for the current step.
It retains post-flush readback and native JBD2 recovery.

In QEMU/KVM, installing the same system on a new NVMe image with `FRESH`
took a median of 1.99 s at 64 GB and 2.18 s at 2 TB. The v0.7.0
installer refused both sizes. On an 8 GiB disk with the full `ERASE`
check, the median fell from 55.97 to 24.40 s. Timing starts at final
confirmation and ends at installation success, before first boot. See the
[QEMU measurements](docs/filesystem-overhaul-progress.md#installer-performance)
and [recovery guide](docs/filesystem-overhaul-progress.md#installer-and-recovery-guide).
Physical storage performance and durability remain [UNTESTED].

## Final ext4 Migration — v0.7.1

System files, private profiles, live sessions and development disks now
use native ext4 with JBD2. Limine still boots through the FAT32 ESP.
Ordinary Live and Try sessions are temporary. To keep documents and Browser
data, [prepare and select a dedicated USB image](docs/wiki/Filesystems.md#live-profiles).
Explorer can copy sparse files larger than its whole-file read limit.
The shell adds `chmod`, `link` and `symlink` for private profiles.
Settings → Storage identifies the actual profile medium. The read-only
Disks view includes both profile and system volume information.

**Back up before changing systems.** Older non-ext4 installations require
a separate copy-based conversion. The installer accepts a blank target
after confirmation. No in-place upgrade or automatic conversion is provided.
Enrolled update configurations and populated package stores are excluded
from the converter. Keep the original image with its `.updates` directory:
it can hold the only record of enrollment. See the [media, recovery and test record](docs/filesystem-overhaul-progress.md).
Physical hardware is [UNTESTED]. **Voryael v0.7.1 — Pulsar was published on
2026-12-27** as [tag `v0.7.1`](https://github.com/18zrr/Voryael/releases/tag/v0.7.1)
with the Installer ISO (`cdb5872e3953562f0a930426a4af3bd60eb3a95710069ae604ea6ac8bf6dc98a`),
the Live ISO (`1338aeabd916dae403bcc255b128441eb4b53e424a3a6c9e7200795dc45f81ef`)
and the
[checksum manifest](https://github.com/18zrr/Voryael/releases/download/v0.7.1/voryael-v0.7.1-pulsar-SHA256SUMS).
Both images were rebuilt from the released source tree, including native
thread snapshots (call 133) and service placement fixes. They passed a fresh
installer run, graphical startup, six-wallpaper Live checks, source-archive
inspection, affinity/family/pipe/election probes and an installed eight-vCPU
background cross-tick gate; see the
[release media record](docs/filesystem-overhaul-progress.md#release-v071-media-k4k).

# Voryael v0.7.0 — Pulsar

[Download the installer, Live ISO and checksums](https://github.com/18zrr/Voryael/releases/tag/v0.7.0).
[View the Pulsar screenshot gallery](README.md#pulsar-screenshots).
See the [ext4 installer record](docs/filesystem-overhaul-progress.md#historical-media-through-v070)
for the published ISO checksum and the [desktop engineering log](docs/visual-overhaul-progress.md)
for the desktop baseline, current results and remaining work.

### System requirements

Use an x86_64 CPU with RDRAND, 1 GiB RAM for installation, BIOS or UEFI,
a linear framebuffer, keyboard and mouse. Networking is optional. The
installer needs a **blank 192 MiB–50 GiB disk** with 512-byte logical
sectors. Supported targets are ATA primary master, Intel ICH9 AHCI port 0
or a single NVMe controller with namespace 1.

**Recommended QEMU setup:** 4 vCPUs (`-cpu max`), 2 GiB RAM, an 8 GiB
ATA disk, SeaBIOS, VGA and optional E1000 networking. Earlier UEFI disk
images booted with 512 MiB; the current kernel has not been qualified at
that size. Physical hardware remains unverified.

### Release highlights

- [DONE] The [Pulsar kernel](docs/overhaul-progress.md#pulsar-kernel-checkpoints)
  brought up all 32 requested QEMU CPUs. Independent pipeline stages can
  run concurrently. Added weighted preemption, thread affinity, guarded
  CPU entry, reclaimable anonymous memory, service copy-on-write and
  cancellable profile reads. Applications keep ABI v1.
- [DONE] Protected kernel mappings, corrected PIT delivery, enabled
  earlier device interrupt routing and batched ext4 and NVMe reads.
  Virtual PIIX3 controllers can combine pairs of ATA words on writes.
  `kstats`, `devices` and `acpi` expose runtime diagnostics. Fatal reports
  support an optional operator-provisioned VM journal.
- [DONE] Split the physical frame allocator into independently locked
  banks to fix a 32-vCPU worker timeout under heavy host contention.
  Each CPU can still allocate from the full pool.
- [DONE] File previews and MAC address digits now appear on the active
  system console. Graphical sessions avoid scrolling the unused VGA
  text buffer. Direct PVH retains the VGA console.
- [PARTIAL] Shared-root threads run one at a time. The ELF compatibility
  subset adds polling, clocks, waits and signals. Intel VT-d translation
  is qualified only on a restricted QEMU Q35 configuration.

- [DONE] QEMU VirtIO-Net, E1000 and E1000e now share native per-interface
  DHCP, routing, static IPv4, link recovery and diagnostics. Browser passed
  external HTTP and certificate-verified HTTPS on all three.
- [PARTIAL] [Intel Gen3 networking](docs/wifi.md) includes the RustOS
  station and firmware port, offline firmware, open/WPA2/WPA3 controls,
  private encrypted profiles and optional first-user transfer. Physical
  association and traffic remain unverified. Firmware-inclusive system
  updates can use the larger 24 MiB review medium.
- [DONE] [Settings → Dock](docs/desktop_manual.md#dock) adds live layout,
  appearance, animation, behavior and pin editing with rollback. Reorder
  by dragging, manage a pin in Launchpad, or use F6 and Space. Open
  additional Explorer windows with middle-click and cycle the group.
  Profiles migrate to ZP9 when needed. The [source review](LICENSES/desktop-review.md)
  documents the native Noctalia port and Latte-inspired motion.
- [PARTIAL] The dock reflects native windows, modal surface commits and
  notifications. Browser supports live previews. Other window cards use
  geometry. Effects remain software composed.

- [PARTIAL] Advanced Afterglow: six palettes, custom RGB roles, DejaVu
  weights, configurable materials and motion, optional second panel,
  three widget slots, corner placement, launcher categories, source
  notification controls, compact Control Center, calendar, graphical disk map
  and revised login, lock and native application surfaces. Added scoped
  Settings search, four system-shell tabs and cancellable Explorer batches.
  Fixed the dock clock straddling a mixed-scale display boundary. Horizontal
  shell controls use one output; snapped windows use their destination.

- [WIP] Standalone installer and separate first-run setup, using a
  [pinned subset of Chromium OOBE](installer/slint/README.md) with native
  Rust services and Slint software rendering. Try Voryael uses temporary
  RAM storage. Setup starts Ethernet automatically and can proceed offline.
- New first-run passwords accept 4–16 printable ASCII characters. Setup
  retries invalid lengths and mismatched confirmations. Existing accounts
  retain their original passwords.

- [WIP] Added a native Rust ext4/JBD2 driver, read-only inspection of clean
  journaled media, a qualification system root and private profiles, and
  copy-only migration of stock v5 images.
  The installer accepts blank ATA primary masters, a single NVMe
  controller (namespace 1) or ICH9 AHCI port 0 from 192 MiB through 50 GiB.
  Additional space goes to one profile or is split between two. Review
  the planned sizes before typing `ERASE`. Existing partitions are refused.

- Added scrollable columns, workspace names and overview, per-app rules,
  pinned floating windows and contact-based VirtIO gestures.
- Added four-edge panel placement, launcher order, hiding, built-in widgets,
  appearance previews, shortcut conflicts, theme slots and icon packs.
- Added bounded glass caching, window masks, configurable springs, Ultra,
  keyboard quick actions and opt-in Search history.
- Added a VirGL scaling presenter. Scene composition remains on the CPU.
  Installed lock clears temporary UI state and revokes secondary scanout.
- Rebuilt the installer and installed payload as Pulsar. ISO deployment
  verifies both destinations and retains differing development images.

[DONE] Local QEMU BIOS and UEFI installations passed, including disk-only
first run, login, private profiles and Browser. OVMF covered primary ATA,
NVMe namespace 1 and ICH9 AHCI port 0. See the [setup screenshots](docs/visual-overhaul-progress.md#standalone-setup-and-first-run)
and [desktop gallery](docs/visual-overhaul-progress.md#pulsar-screenshots).
[PARTIAL] Physical input and graphics verification, independent output
workspaces and sustained frame pacing remain open.

## Voryael v0.6.0 — Eclipse

Published release; the previous release is ZenithOS v0.5.0 — Nebula.
Downloads and SHA-256 sums are on the
[v0.6.0 release page](https://github.com/18zrr/Voryael/releases/tag/v0.6.0).
The default download artifact is the **offline installer**.
Boot it on a disposable, blank 192 MiB ATA primary master, then remove the
ISO and boot the installed disk. The desktop Live image is a separate build.

- **01–02 · Identity and kernel:** Voryael branding with legacy data
  compatibility; Limine SMP, frame reclamation, private user contexts and crash records.
- **03–04 · Devices and storage:** xHCI input/optical media, explicit NVMe
  namespaces, validated GPT, Voryael FS v5 and bounded foreign filesystem mounts.
- **05 · Offline installation:** BIOS/UEFI disk payload, salted Argon2id local
  accounts, private profiles, read-only Disks and disk-only authentication.
- **06–07 · Radios and updates:** hardware/firmware inventory, bounded passive
  Bluetooth scanning, signed system and package transactions with rollback.
- **08–09 · Desktop and apps:** VirtIO scanout and tiling, software Servo,
  private foreground processes, Terminal, Code, Photos, Lua, MicroPython,
  Wasmi and the native v1 SDK.
- **10 · Installer:** compiled Archinstall-ZFS Slint views on the Voryael
  framebuffer. Disk scans, payload copy and readback report sector counts;
  the installer ISO includes its linked-kernel sources and asset notices.

[Installer verification and limitations](docs/eclipse-installer.md) ·
[Phase-by-phase audit](docs/overhaul-progress.md). Physical AX211 wireless
and Intel blitter verification remain open. No filesystem or native ABI
version bump accompanies Eclipse.

## ZenithOS v0.5.0 — Nebula

**Fluid Experience Update**

[Download v0.5.0](https://github.com/18zrr/ZenithOS/releases/tag/v0.5.0):
choose the Live BIOS ISO for Browser, or the BIOS/UEFI disk image for a
desktop boot from a virtual disk. Both disk images were built from the tag
and verified to reach the terminal in QEMU.

- **Terminal:** Type `keybinds` for the desktop and application shortcuts.

- **Browser:** The graphical Live ISO now runs Servo in native userspace, with
  guest HTTP/HTTPS, JavaScript, tabs, bookmarks, history, downloads and HTML
  selection from Explorer. See the [Browser guide and limits](docs/browser-port.md).
- **Rendering:** retained cursor-free scene, cursor-only presentation on passive
  motion, clipped scanline damage for scene changes and shared antialiased
  panel rasterization. `frames` reports actual compositor work.
- **Desktop:** Meridian orbital wallpaper, animated window entry, restore,
  maximize and snap, focus accents, dock hover and overlay entry. Balanced,
  Economy, Fluid and reduced motion are real compositor settings.
- **Start menu:** tap either Windows key to toggle Launchpad. It slides from
  the dock and can reverse mid-animation. Super+Space still opens Search.
- **Zenith Search:** Super+Space ranks apps, settings, Control Center and
  the open Explorer listing. Exact matches precede prefixes, substrings and
  fuzzy subsequences. Selecting a file reveals it; typing executes nothing.
- **Control Center:** shared quick motion controls, Search, live network state,
  notification history, and confirmation for clear-history and session actions.
- **Compatibility:** `desktop.prefs` v5 preserves the v1–v4 layouts on read,
  including Aurora wallpaper, Monitor and Explorer choices. New preferences
  are written on save. The Zenith FS format is unchanged; the native app ABI
  gains bounded document, window, storage and networking calls.

See [status and measurements](STATUS.md) and the [desktop guide](docs/desktop_manual.md).

# ZenithOS v0.4.1 — Aurora

- **Settings:** Style → Restore defaults resets the accent and wallpaper
  after confirmation. Cancel makes no changes. A failed save uses the same
  session-only status and notification as other Settings changes. About →
  Copy system information puts the OS release, kernel version and architecture
  on the desktop clipboard and briefly labels the button **Copied**.
- **Monitor:** S selects ID or CPU share; D reverses direction. Both values
  are saved in `desktop.prefs` v4. v1–v3 preferences still load. Missing or
  unsupported sort settings use ascending task ID. Pause freezes the task
  sample and both graphs. The last sample is timestamped in seconds since
  boot; Resume starts a fresh interval on the existing sampling schedule.
  A **Paused** window title remains visible when another window takes focus.
  Space toggles pause/resume unless typing in the task filter.
  **R** clears both graph histories and starts a fresh sampling interval,
  including when paused. The sort, filter and interval settings are retained.
- **Explorer:** F2 renames a single selected entry. F5 rereads the current
  folder, preserving surviving marks and the current entry by name.
  Neither shortcut interrupts editing or a dialog. List/grid, sort column
  (Name or Kind) and direction survive reopening and reboot. Empty folders,
  searches with no results, and directory read errors have distinct messages.
  The status bar shows selected and total entries in the current listing.
  Ctrl+A marks all listed files for batch copy or move, including filtered
  matches. An active search changes the Find button to **Clear**.
  **Ctrl+Shift+A** clears all marks while keeping the current row. **Ctrl+L**
  opens a folder by path, with relative paths and back/forward history.
- **Keyboard help:** The title-bar **Help** button or F1 opens shortcut help in Explorer and Monitor. Esc or
  F1 closes help; Shift+F1 opens Launchpad from either app.
- **Desktop:** closing the active window returns focus to the most recently
  focused visible window; closing a background window does not raise it.
  The taskbar uses the same focus order. The clock tooltip shows the cached
  firmware date and updates across midnight.
- **Display:** the desktop and Settings show the preferred refresh rate
  advertised by the monitor at boot. QEMU checks covered a 60 Hz display
  and the **Not reported** fallback when EDID is disabled.
- **Screenshots:** **F10** captures the composited desktop and pointer at
  guest resolution. Zenith FS saves a lossless `Screenshot-0001.qoi` in the
  root directory, using the first unused number. Control Center (F3) reports
  the filename or save error.

**Verification:** The locked workspace build and all 48 workspace tests
passed. The BIOS ISO and UEFI image booted to the desktop and shell in QEMU.
`tools/test_desktop_polish.py` exercised reset/cancel and save failure,
sorting and personalization after reboot, Explorer shortcuts, focus and
taskbar indicators, and clock hover across New Year's midnight. It also
verified Explorer grid and Kind sorting after reboot, all three directory
messages, pasting the About details into a saved note, and a frozen Monitor
sample followed by advancing sample time after Resume. Framebuffer checks
covered empty and multi-selection counts, both F1 help panels, the two-second
copy confirmation, direct folder navigation and failed lookup, clearing
marks, and restarting Monitor history from pause. Two numbered screenshot
files were read back from Zenith FS, decoded, and compared with the QEMU
desktop. A 3840×2160 capture and a disconnected-volume error were also
checked. The existing
pointer and desktop/storage polish regressions passed. A note saved by
v0.4.0 opened in the v0.4.1 editor; v2 preference migration and fallback
from an unavailable sort column were checked on disposable disks. Zenith FS
remains v5. No physical hardware testing.

# ZenithOS v0.4.0 — Aurora

**Development build.** The first Aurora increment replaces the bump heap with
a coalescing allocator, adds per-task CPU residency accounting, and uses those
counters in Zenith Monitor. The CPU and kernel heap graphs retain 60 samples;
sampling pauses when the window is closed or minimized. Volume capacity and
free space come from the mounted v5 superblock.

Zenith Settings adds responsive navigation and a persistent 1/2/5-second
sampling interval. Existing v1 preferences are read unchanged; the first save
writes v2 transactionally. The filesystem format remains v5. The terminal
`tasks` command reports kernel task IDs, cumulative TSC time and live heap use.
Ctrl+Alt+Left/Right snaps windows; Ctrl+Alt+Down restores the original bounds.

### Pointer, Launchpad and Explorer fixes

- Fixed PS/2 wheel identification and sample-rate negotiation, USB HID
  protocol selection and UHCI interrupt endpoint scheduling. Wheel input
  scrolls the hovered view. Explorer retains its selection and editor caret
  while scrolling; compact Launchpad grids scroll within their bounds.
  USB horizontal pan is forwarded to the optional browser companion.
- Launchpad measures the version label with the same font used to draw it.
  The header shows the complete workspace version alongside the Aurora title.
- Double-click, Enter and Open now navigate folders or open supported plain
  text in the native editor. Opening performs no writes. Unsupported types,
  binary content and read failures show a status message; V retains the
  quick preview. See the [desktop guide](docs/desktop_manual.md) for formats.

Explorer adds four directory tabs, bounded back/forward history, breadcrumbs,
search, sorting, grid/list views, marked-item transfers and a Locations sidebar.
Cross-directory moves journal both parents and preserve the inode; collisions
leave the destination untouched. Directory lookup reports invalid records
as I/O errors. A malformed boot-counter file no longer blocks the volume.

After journal replay, mount walks the v5 directory tree before allowing
desktop writes. Duplicate names, multiply referenced files and unreachable
live inodes cause a mount error rather than an automatic repair. Saves now
journal only the affected inode-table and directory sectors alongside the
superblock. Save As finishes writing file data before replacing a fragmented
directory's index, so an interrupted save leaves the previous index readable.

Control Center (F3 or the clock) provides network status, Display/Settings,
power actions and eight session notifications. Explorer and the editor report
operation results. The editor and terminal share an in-memory text clipboard.

The optional [Zenith application ABI](docs/native-app-abi.md) runs a static
ELF boot module in user mode with bounded console output, system information,
notifications and exit. User faults end that app, then boot continues. Host
image builds disable the x86_64 red zone; kernel interrupt entry preserves
SIMD state and aligns the Rust handler stack.

These are kernel-hosted tools. Whole-machine RAM utilization, per-process
memory, GPU utilization and independently killable desktop processes are not
available. See the [milestone plan](docs/aurora-development.md).

### Development build validation

- `cargo build --workspace --locked` succeeded; all **48** workspace tests
  passed, including interrupted cross-directory moves and Save As during
  fragmented directory growth. Replacing a one-block file took seven sector
  writes on the test block device, including journal commit and clear.
- `tools/test_aurora_pointer.py` passed in QEMU with PS/2 and UHCI USB
  mice. It checked wheel direction and boundaries, list/grid and editor
  scrolling, folder and file activation, unsupported content and a detached
  disk read error. Reopening a saved document left the disk hash unchanged.
  The complete Launchpad version was checked in framebuffer captures at
  seven sizes from 640×480 to 3840×2160. HID horizontal pan passed the
  decoder test; browser horizontal scrolling was not verified end to end.
- Built the BIOS ISO and UEFI disk image. Both reached the compositor and
  shell in QEMU. OVMF screenshots showed live Monitor samples, filtering,
  Control Center notifications, and snapped/restored Explorer windows.
- Desktop regressions passed: editing/Save As, copy/move across folders,
  selection, settings persistence, task accounting, kernel heap reclamation,
  reboot persistence and unknown-disk preservation.
- In QEMU, a v5 test disk containing duplicate directory names failed to
  mount. The desktop and shell started, and the disk's SHA-256 was unchanged.
- A data disk created under v0.3.2 was reopened under Aurora; the saved note
  remained readable and copyable. Aurora also booted at the resolution saved
  by v0.3.2 using its original v1 settings record.
- In separate opt-in QEMU boots, the Zenith ABI example exited successfully,
  an explicitly aborted app returned control to the OS, and the existing
  `runelf` static hello example still ran. No physical hardware tests.

# ZenithOS v0.3.2 — Nightfall

Release identity is now centralized in the workspace version and codename
registry. Kernel labels and distribution filenames derive from that metadata.

## Polish and reliability

- Desktop right-click menu with keyboard navigation, cached firmware clock
  and date, Start tooltip, pressed feedback, and expanded About details.
- File properties, retained selection on refresh/up, and retryable rename errors.
- Editor dirty marker, close confirmation, Shift+arrow selection, Ctrl+A,
  Save As, and save errors that retain the draft.
- Save As and Copy create the directory entry and contents transactionally;
  collisions never overwrite the destination. Zenith FS v5 remains compatible.
- Real `date`, `meminfo`, `pwd`, `ls`, `mkdir`, `touch`, and `cat` commands.
- Correct heap address alignment, halt the idle task until an interrupt,
  and limit RTC sampling rather than reading repeatedly within one tick.
- BIOS/UEFI image boot partitions no longer overlap fixed-offset filesystem
  fixtures. Image builders accept a `LIMINE_DIR` override.

## Verification

- Locked workspace tests: **41 passed**, including interrupted Save As.
- ISO and UEFI image generation succeeded.
- QEMU BIOS ISO desktop/storage regression passed: edit/save, window switching,
  reboot/copy, and unknown-disk preservation.
- QEMU polish regression passed: shell create/read, selection, Save As,
  rename, properties navigation, delete confirmation, unsaved cancel/discard,
  persistence across reboot, date and version.
- OVMF UEFI image boot reached the compositor and interactive shell.
- QEMU pointer/keyboard and screenshot checks verified maximize/restore,
  minimize/focus/close, desktop context menu, clock/date and About rendering.

## Known limitations

The editor supports ASCII with LF newlines, up to 4 KiB; Copy is limited to
256 KiB. Save As requires a new filename in the current folder. Confirmation
dialogs use keyboard actions. Time follows firmware, without timezone or NTP.
Shell paths start at `/`; there is no `cd` or shell quoting.
The existing bump allocator still does not reclaim memory. No physical
hardware compatibility or exhaustive regression coverage is claimed.

# ZenithOS v0.3.1 — Nightfall

## Fixed

- Fixed fragmented writes losing their logical offsets, extent index blocks
  colliding with file data, and unaligned reads repeating the wrong block.
- File replacements use copy-on-write. Running out of space leaves the old
  contents intact. Truncate preserves the retained prefix and zero-fills
  newly exposed bytes on later expansion.
- Journal directory updates together with inode changes. Recovery checks the
  record count, destinations and existing v5 checksum before replay. A failed
  journal commit blocks further mutations until the volume is remounted.
- Reformatting clears stale inode and journal records; mounting rebuilds free
  space accounting and rejects overlapping or out-of-range allocations.
- Flush the ATA write cache between journal phases. Boot-time setup checks
  that both the boot sector and target region are blank before formatting.

## Added

- File Manager **Edit** / **E** for ASCII notes up to 4 KiB. **Ctrl+S** saves,
  **Esc** discards; the draft stays open if saving fails.
- **Alt+Tab** and **Alt+Shift+Tab** to cycle and restore open windows; directory
  paging, Home/End, and prefilled rename in File Manager.
- Regression tests for fragmented files, unaligned reads, disk-full saves,
  interrupted writes and sparse truncation. The QEMU smoke test drives the
  desktop with keyboard input, checks the saved bytes after a reboot, and
  verifies a separate unrecognized disk remains byte-for-byte unchanged.

## Compatibility

Zenith FS stays at **format v5**. Copy-on-write saves require room for the new
data and index blocks before old space can be reused. These changes prevent
new corruption; they do not repair files damaged by previous builds.

## Nightfall desktop

- The file manager and installer share the mounted volume. Desktop preferences
  persist on writable Zenith FS disks, and the launcher adds logout, restart
  and shutdown controls with ACPI support.
- New moonlit lake wallpaper, with the plain gradient still available in Settings.
- The launcher uses a three-column icon grid on wider desktops and a compact
  two-column layout on smaller screens. File Manager is now pinned to the dock.
- File Manager gains a path bar, file and folder icons, and distinct name and
  kind columns. About and the welcome screen share the refreshed visual style.
- System version labels now follow the kernel package version.

[Desktop preview](https://github.com/18zrr/Voryael/blob/v0.6.0/docs/eclipse-desktop.png)

# ZenithOS v0.2.0 — Horizon

Browser companion and desktop fixes.

## Update notes — 2026-11-19

- Added an interactive Chromium-family browser companion for QEMU on Linux,
  with guest keyboard/mouse input, JavaScript and HTTPS through the host.
- Fixed Terminal character echo before Enter, including Backspace editing.
- Added live display presets up to 4K and custom resolutions on Bochs VBE.
- Fixed the installer stack overflow and restored input polling.
- Added an offline end-to-end browser test. Workspace verification:
  **31 tests / 42 suites / 0 failures**.

The browser requires `python3 tools/run_browser.py` and host dependencies.
It is not a native Chromium port: the standalone ISO has no browser engine.
Audio, camera, clipboard sharing and guest file transfers are not integrated.
Native physical-GPU drivers remain out of scope.

## Chromium browser companion

On Linux, `python3 tools/run_browser.py` boots QEMU with a Chromium-family
browser on a private host display. Open **Start → Browser** to browse in a
Zenith window. The engine and network run on the host; the standalone ISO
does not contain a Chromium port.

## Display settings and installer fixes

- Added **live resolution switching in Settings** for QEMU standard VGA and
  VirtualBox VBE through the Bochs VBE dispi interface. Presets cover 720p,
  1080p, 1440p and 4K; a custom `WIDTHxHEIGHT` field accepts other modes.
- Verified live switching in QEMU to 1280×720, 1920×1080, 2560×1440,
  3840×2160 and custom 1600×900. The adapter's mode is read back and the
  previous mode is restored if a request is rejected.
- Preallocated the compositor's three surfaces at 4K size (about 95 MiB in a
  128 MiB heap) so changing resolution does not allocate or leak memory.
- Added a `display [WIDTHxHEIGHT]` shell command as a recovery path and a
  `pointer` diagnostic command.
- Terminal now echoes characters to the framebuffer as well as serial before
  Enter is pressed. Typing raises Terminal unless the Start menu, Browser
  or Settings resolution field owns the input.
- Kept Limine boot presets for 720p, 1080p, 1440p and 4K, plus
  `tools/configure_display.py` for a custom boot default.
- Fixed the installer stack overflow by increasing task stacks to 128 KiB.
- Restored input polling inside the modal installer and added serial logs
  for manifest-write success/failure.
- Fixed a missing Limine command-line stub in the direct-boot assembly.

Live switching is limited to Bochs VBE adapters (QEMU/VirtualBox).
**Physical-GPU mode setting and monitor refresh-rate switching are not
implemented.** Physical PCs still get their framebuffer from Limine at boot;
Settings reports that live switching is unavailable. Refresh remains
host/firmware-controlled, and the compositor's 100 Hz frame cap is not monitor
Hz. See [Display settings](docs/wiki/Display-Settings.md).

The kernel, desktop version labels and installation manifest identify this
update as **v0.2.0**. Independently versioned workspace crates retain their versions.

Verified for this display change: QEMU BIOS/ISO live mode changes at 720p,
Full HD, 1440p, 4K and 1600×900 with 512 MiB RAM. 4K requires sufficient
virtual VRAM (`-vga std -global VGA.vgamem_mb=64` in the test). VirtualBox,
VMware and physical hardware remain unverified.

---

## Earlier desktop-update notes

The following records the earlier verification baseline; display configuration
and memory sizes above supersede its fixed-resolution descriptions.

**2026-11-18 · x86_64 · Limine bootloader**

This update adds real PS/2 and USB HID mouse input and a compositing window
manager on top of the v0.1.0 baseline. It is not a tagged release; the v0.1.0
notes remain below.

## Highlights

- **Mouse input**: PS/2 on IRQ12 plus a USB HID boot-protocol mouse on UHCI.
  Both feed a shared event queue with left/right/middle buttons, screen clamping
  and 128 queued events. The USB driver resets the controller and port,
  enumerates the device through endpoint-0 control transfers, selects the HID
  boot protocol, and polls its interrupt IN endpoint from the shell loop. There
  is no USB interrupt handler.
- **Text rendering**: replaced the 2×-scaled 8×8 VGA glyphs with antialiased
  10×20 DejaVu Sans Mono glyphs. Coverage is alpha-blended into the composited
  frame, so text stays crisp over the wallpaper, windows and menus.
- **Compositing desktop**: a cached gradient wallpaper and a full-screen RAM
  frame are composed into one buffer (about 6 MiB at 1024×768) and blitted to
  the framebuffer, avoiding per-pixel flicker. Redraws are capped at roughly
  50 Hz and only occur when something is dirty.
- **Window manager**: focus/raise, title-bar dragging, minimise, maximise and
  restore, close, drop shadows, rounded corners, and a bottom-right resize grip.
- **Built-in windows**: Terminal, System Monitor, Settings and About.
- **Taskbar**: centred Start button, four pinned app icons with running/focused
  indicators and hover feedback, a link-status indicator, and the real-time
  clock read from CMOS. The clock refreshes on minute changes without input.
- **Start menu**: click Start or press **F1**; type to filter apps, move with the
  arrow keys, launch with **Enter**, close with **Esc** or an outside click.
  The Installer entry launches the graphical installation wizard.
- **Settings accent**: four live accent swatches recolour the window accents,
  Start button, taskbar indicators, headings and terminal caret immediately.
- **Focus-aware input**: the terminal receives typing only while it is active;
  the Start menu owns the keyboard while open.
- **Modal installer**: still drawn directly to the framebuffer, with mouse
  events flushed before and after, and the desktop restored on exit.

## Verified

- `cargo build --workspace` is clean; `cargo test --workspace` reports
  **26 tests / 40 suites / 0 failures**.
- BIOS disk image, UEFI disk image + OVMF, and the bootable ISO all reach the
  graphical desktop and log `[wm] compositor 1024x768, mouse=1` on COM1.
- UEFI was verified with **512 MiB** of guest RAM. At 128 MiB the Limine loader
  reports `High memory allocator: Out of memory` before the kernel starts.
- QEMU monitor injection verified mouse movement, focus changes, Start-menu
  clicks, tile selection, title-bar dragging, corner resizing, minimise,
  taskbar restore, maximise/restore, close, accent switching, keyboard search,
  Enter-to-launch and installer Escape/restore.
- USB HID input was verified with `-usb -device usb-mouse` on the BIOS image,
  the ISO and the UEFI image + OVMF. The serial log reports
  `[usb] HID mouse ready ep=0x81 packet=4 interval=10 addr=1`, and injected
  movement, clicks, dragging, resizing and closing all reach the window manager.
- A boot without a USB controller logs `[usb] controllers found: 0x0` and still
  drives the cursor through PS/2 input.
- The new text renderer was boot-verified on the BIOS, UEFI and ISO paths;
  desktop, Start menu, System Monitor, Settings, About and the installer were
  checked for clipping and alignment.
- QEMU PVH direct load still boots to the text shell. It is text-only because
  that path provides no linear framebuffer.

## Known limitations

- USB support is UHCI only. EHCI/xHCI are not initialised, there is no hotplug
  or USB keyboard support, and only one HID boot-protocol mouse is handled.
- The graphical desktop requires a Limine framebuffer. The direct PVH path is
  text-only.
- Compositing is software-only at 1024×768 with no GPU acceleration, HiDPI
  scaling, multi-monitor support, window snapping or Alt-Tab switcher.
- The installer is a modal direct-to-framebuffer surface, not a managed window.
- The `zenith-ui` crate remains a host-side software model; the live desktop is
  `kernel/src/wm.rs`.

# ZenithOS v0.1.0 — Genesis

**2026-11-16 · x86_64 · Limine bootloader**

Zenith OS is an independent operating system written in Rust (with assembly for the boot path), built around a custom monolithic kernel, its own filesystem, and its own graphical environment. v0.1.0 is the first bootable release: it starts from bootloader handoff and reaches an interactive shell with disk storage and a framebuffer desktop.

## Highlights

- Boots four ways: QEMU PVH, Limine BIOS image, Limine UEFI image, and bootable ISO.
- 64-bit kernel with page tables, interrupts, a cooperative scheduler, and a keyboard-driven shell.
- Zenith FS v5: journaling, extents, 64-bit files, sparse files, and Unix permissions.
- Read-only FAT32, NTFS, and ext4 drivers.
- 1024×768 framebuffer desktop with an 8×8 font console; serial and VGA consoles.

## What works

- **Kernel**: long-mode boot, 4-level paging, 4 KiB demand paging (verified recovery test), 48-entry IDT, PIC, 100 Hz PIT, all 32 exceptions named with register dumps, PS/2 keyboard, syscall MSR setup, per-task scheduler, and an interactive command shell (`help`, `sysinfo`, `pci`, `mem`, `net`, `gpu`, `acpi`, `history`, `version`, `about`, `echo`, `uptime`, `clear`, `flip`) with line editing and history, backed by real subsystem data, over a clean framebuffer desktop.
- **Zenith FS v5**: format/mount/create/read/write/unlink, journal replay, extents, 200 GiB sparse file verified, `rwx` permissions with `chmod`/`chown`, nested directories, persistence across reboots.
- **Other filesystems**: FAT32, NTFS, ext4 read-only readers (ext4 tested against a real `mkfs.ext4` image).
- **Hardware**: PCI enumeration, ATA PIO read/write, ACPI RSDP, e1000 MAC/link/TX (ARP/ICMP/DHCP/UDP/TCP frame construction), UHCI controller + port detection, NVIDIA detection/probing.
- **Apps**: seven `no_std` application libraries with host demo binaries; terminal has real command parsing.
- **Tooling**: scripts for BIOS/UEFI disk images, bootable ISO, and FAT/NTFS/ext4 test partitions.
- **UX**: Windows 11-inspired desktop (gradient wallpaper, centred terminal window, taskbar), F1 Start menu, Deepin-inspired boot splash and a five-step graphical installer (`install` command) with real ATA/Zenith FS data and honest failure reporting.
- **Zenith UI**: software `Surface` render target, shared Fluent dark `Theme`, and a unit-tested `ZenithUIManager` render model (kernel framebuffer driver remains independent).

## Verification

`cargo build --workspace` clean · `cargo test --workspace` 23 tests / 40 suites / 0 failures · all four boot paths reach the shell.

## Experimental / not working

e1000 RX (TX works; no packet ever received), USB device enumeration (control transfers time out), APIC preemption (scheduling is cooperative), general demand paging (one test page only), VFS mount table, userland processes (apps are host harnesses), native GPU driver, Zenith UI rendering (data model only).

## Known limitations

Built from a host static library (`x86_64-unknown-none` target unavailable); foreign filesystems are read-only; no login (kernel runs as root); no Linux compatibility layer.

## Next steps

Complete e1000 RX and validate networking; finish USB enumeration/HID; add APIC preemption; generalise paging; add a VFS mount table; run apps as syscall-driven processes; wire UI rendering to the framebuffer.

## Build & boot

```bash
cargo build --workspace && cargo test --workspace
cd kernel && make qemu          # PVH
./build_image.sh                # BIOS disk
./build_uefi_image.sh           # UEFI disk
./build_iso.sh                  # ISO
qemu-system-x86_64 -cdrom zenith.iso -boot d -display none -serial stdio
```

See `README.md`, `STATUS.md`, and `ROADMAP.md` for details.
