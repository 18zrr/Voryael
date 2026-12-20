# Voryael v0.7.0 — Pulsar

## Kernel

- [DONE] Increased the tested CPU limit from 8 to 32. Added per-CPU
  privilege and double-fault stacks, extended register state, IOAPIC
  routing, weighted preemption, affinity and parallel foreground jobs.
- [DONE] Added multi-region physical allocation, reclaiming slabs, lazy
  anonymous mappings, private service COW and checked supervisor aliases.
  Added process leases, FIFO waits, asynchronous profile reads and IPC
  events. Extended [ABI v1](docs/native-app-abi.md) without renumbering calls.
- [DONE] Fixed early xHCI interrupt setup, doubled IOAPIC timer delivery,
  writable text aliases, cache replacement, stale poll deadlines and
  interrupted diagnostic records. Added `kstats`, bounded crash tracing,
  power-button handling and paired NVMe reads.
- [DONE] Recovered an ATA write slowdown found by comparing installed
  ext4 replacements. Kept the JBD2 barriers and added a [repeatable
  disk comparison](docs/overhaul-progress.md#installed-ext4-transactions).
- [DONE] Fixed a [32-CPU timeout](docs/overhaul-progress.md#frame-allocator-contention)
  by distributing buddy zones across independently locked banks. Fixed
  blank file previews in Terminal and removed redundant VGA text
  scrolling when a framebuffer is active.
- [PARTIAL] Intel VT-d works on the qualified QEMU topology. Other
  configurations can report no DMA isolation. See the [development
  report](docs/overhaul-progress.md#kernel-development-report) for
  measurements, compatibility and physical verification gaps.

## Native networking

- [DONE] QEMU VirtIO-Net, E1000 and E1000e, multi-NIC routing, link
  recovery, DHCP and static IPv4. Added Network Settings and Terminal
  diagnostics for the same interfaces used by Browser.
- [PARTIAL] Ported RustOS Intel Gen3 and station code, added pinned
  firmware, masked prompts and encrypted profiles. [Physical Wi-Fi
  acceptance](docs/wifi.md) remains open.

## Native dock

- [DONE] Ported Noctalia's dock snapshot, item ordering, geometry and
  activation logic to Voryael UI. Launchpad and the dock share pins.
  Added direct drag insertion, F6 navigation and per-app action menus.
  Explorer supports grouped, independently owned windows.
- [DONE] Added Settings → Dock with timed preview, local ZP9 preferences,
  motion profiles, neighboring magnification, live frosted and refractive
  finishes, focus-sensitive hiding, source badges and output selection.
- [DONE] Fixed Launchpad remaining behind a foreground job, stale active
  indicators, hover selection changing during zoom and an empty vertical
  tray still drawing its clock. Restored full glass quality after motion.
- [PARTIAL] Browser supplies a live thumbnail. Other window cards show
  public state. Effects run on the CPU; acceleration depends on the display
  backend for presentation. See the [verification record](docs/visual-overhaul-progress.md#pulsar-native-dock).

## Advanced Afterglow

- [PARTIAL] Shared palettes, contrast and RGB editing; software materials,
  motion profiles, font weights, status bar, three independent widget slots,
  floating window snapping and opt-in position saving. Added launcher filters,
  file previews in Search, notification controls and a local-time calendar.
- [PARTIAL] Scoped Settings search, shell tabs, Explorer transfer progress and cancellation, storage
  usage in Monitor, themed Browser navigation and graphical disk inspection.
  Login and lock render separately from client windows.
- [DONE] Read older preferences, VT1 and VI1. New themes save as VT2.
  Corrected split dock text on mixed-scale outputs and stale Launchpad
  pin order after pointer reordering.
  See the [desktop guide](docs/desktop_manual.md) and
  [verification record](docs/visual-overhaul-progress.md#advanced-afterglow--pulsar-working-tree).

## Installer and first boot

- [DONE] Replaced the previous wizard with native Chromium OOBE screen
  bindings and a fullscreen Slint frontend. Added Try Voryael on RAM,
  English/Spanish setup, keyboard testing, time and region, accessibility,
  optional wired DHCP, editable review, per-phase estimates and service logs.
- [DONE] Separated deployment from local account creation. The first boot
  saves credentials, computer name, appearance and automatic Ethernet policy
  before opening the desktop. Later boots authenticate normally.
- [DONE] Added disk-bound Limine entries for NVMe and ICH9 SATA, manual
  profile sizing, template SHA-256 checks and a root-owned installation log.
  Fixed both boot arguments when they share one FAT sector. Offline update
  trials use the installed disk route and validate the saved partition split.
- [DONE] Increased the signed system bundle limit to fit the installed
  first-run kernel on the existing 16 MiB review medium, reserving one
  header sector. Package snapshots still use 480 KiB banks.
- [PARTIAL] Exact interrupted copies can be retried; interrupted credential
  publication can recover to login. See [recovery and remaining limits](docs/filesystem-overhaul-progress.md#installer-and-recovery-guide).

## Native filesystem work

- [DONE] Raised the blank ATA target limit to 50 GiB (51,200 MiB).
  Verified host recovery in the last group of a 51,024 MiB ext4 profile
  and corrected the safe-graphics test's ESP offset for decimal-GB disks.
- [DONE] Extended the previous 5 GiB limit to 16 GiB for new installations.
  Verified recovery in the final group of a 16,208 MiB ext4 profile.
- [DONE] Replaced the exact 192 MiB target check with a 192 MiB–5 GiB
  range for blank ATA disks. Rebuild both GPTs, expand ext4 profiles and
  locate the shifted ESP and root in setup, login and offline updates.
  Added full-disk batched reads and progress during profile verification.

- [DONE] Switched the Pulsar development installer ISO to the six-partition
  template and matching ext4 kernels. Setup assigns fresh UUIDs and creates
  journals on the confirmed target. Preserved the previous v5 ISO by hash.
- [DONE] Added clean ext4 inspection, `fsinfo`, external `umount` and
  copy-only profile export with metadata and SHA-256 verification.
- [PARTIAL] Added JBD2-backed account volumes, cold `fscheck`, desktop
  and Browser storage dispatch, UUID-aware qualification installation,
  explicit teardown and offline boot-update profile checks.
- Fixed v5-only document creation, stale grants after moves, allocation
  exhaustion reported as corruption, journal-block false positives in
  verification and reuse of failed writers.
- [DONE] Verified a separate qualification system root for account records
  and signed package sets, Linux journal replay and copy-based migration of
  stock v5 images with offline checks and disk-only login.
- [BLOCKED] Production replacement and v5 retirement await wider fault
  and enrolled migration coverage. See [verification](docs/filesystem-overhaul-progress.md)
  and [release history](RELEASE_NOTES.md).
