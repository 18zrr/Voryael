# Voryael desktop engineering log

## Release screenshot gallery

[DONE] The [Pulsar gallery](../README.md#pulsar-screenshots) uses 11
1024×768 captures from a QEMU/KVM snapshot of `p11-pool/desktop.img`
(four vCPUs, 2 GiB, standard VGA) and four verified `p11-pool/bios/`
installer and first-boot captures. The snapshot session used a fixed
guest clock and no network adapter. Historical comparisons below link
to the original screenshots in the `v0.7.0` tag.

**Voryael v0.7.0 — Pulsar**. See the [release media record](filesystem-overhaul-progress.md#pulsar-kernel-media).
The earlier Eclipse/development fixture
results are preserved below the current evidence.

See [Pulsar native dock](#pulsar-native-dock) and
[Advanced Afterglow](#advanced-afterglow--pulsar-working-tree) for the
desktop, screenshots and measurements. The older `274afce2` ISO
checksum below identifies the **pre-ext4** desktop build, retained
as `voryael-v0.7.0-pulsar-x86_64-installer-274afce2653dc12c.iso`.
See the [current ext4 installer record](filesystem-overhaul-progress.md#pulsar-kernel-media).

## Pulsar kernel regression checks

[DONE] Inspected the [current media](filesystem-overhaul-progress.md#pulsar-kernel-media)
in `target/kernel-overhaul/p11-pool/`. `platform-review.jpg` shows both
1280×720 Try prompts and RAM desktops, both 1920×1080 Live boots, the PIC
and 32-vCPU IOAPIC desktops, direct PVH text and the installed Browser
start page. `disk-review.jpg` pairs the three development disk boots
with the two-socket x2APIC guest. All four show the active desktop
and `kstats`.

[DONE] `console-review.jpg` compares the previously blank `cat` result
to two visible, pixel-identical file previews. Inspected exact clipping,
scrollback, clear, subsequent file readback and the direct VGA fallback.
The middle graphical and recovery examples are from `p11-console-probe`.
`net-review.jpg` shows the installer DHCP address, missing-radio state,
masked WPA2 input and complete MAC digits in Terminal. See the [device
access trace](overhaul-progress.md#visible-file-previews). The application
and GUI sources in the media match the pre-kernel snapshot.

[DONE] `storage-review.jpg` compares all five [fresh installations](filesystem-overhaul-progress.md#installed-systems-after-frame-banking).
Each row shows the 1280×720 installer, then 1024×768 first run, the
personalized desktop with Terminal, and Browser displaying the local
start page. The OVMF ATA safe boot also authenticated and read the
file saved by Code while retaining 800×600 firmware scanout. The
separate installed Browser check passed pointer input, DOM keyboard
input, tabs, reload, Search, reduced motion and Ethernet failover.

[DONE] `latency-review.jpg` compares Settings and Browser on matched
1024×768 enrolled snapshots. The original Browser start-page captures
matched pixel for pixel. In Settings only 176 pixels differed, within
the memory-map number: 742 → 736 MiB usable at boot. This agrees with
the [larger static kernel](overhaul-progress.md#kernel-footprint).
Also inspected `bench/32/desktop.png`: the Terminal displayed `tasks`,
the heap count and the live prompt at 1280×800.

[DONE] `launch-review.jpg` shows `run sample` and the four-process
pipeline before and after the console change. Terminal displayed two
SDK grant results and two `TEST` results in the respective runs. Both
1024×768 screenshot pairs matched at every RGB pixel. [QEMU tracing](overhaul-progress.md#current-installed-desktop)
showed that each current run avoided more than 15,000 accesses to the
unused VGA buffer. In a separate [four-stage measurement](overhaul-progress.md#installed-process-setup),
the median pause between the `TEST` line and the next serial prompt
fell from 7.197 ms to 0.015 ms. This measures the console path, not
the time until the compositor presents a new frame.

[PARTIAL] In the [installed desktop comparison](overhaul-progress.md#current-installed-desktop),
the 11-sample move/resize/workspace/overview medians were
17.5/18.1/48.0/48.7 → 18.1/17.9/49.3/49.1 ms. The ranges overlapped.
The 128-sample guest scene counters reported 1/2/2 ticks at p50/p95/p99
on both sides. These are QEMU framebuffer and guest-timer results;
physical input and display latency remain [UNTESTED].

### Earlier kernel checkpoints

[DONE] `target/kernel-overhaul/p11-io/` contains the pre-console media
checks. On the enrolled desktop with the packaged installed kernel,
Browser rendered the start page and passed HTTP, pointer, DOM keyboard,
tab, reload, Search, reduced-motion and link-failover checks. See
`browser/browser.png`, `browser.log` and `failover.log`. Also inspected
`platform-review.jpg` against the individual captures: both diskless
Try prompts and desktops at 1280×720, both Live desktops at 1920×1080
and the 1024×768 PIC and 32-CPU IOAPIC desktops with ACPI output.

[DONE] `ata-review.jpg`: compared SeaBIOS and OVMF on fresh 192 MiB
ATA installations. Both show the 1280×720 installer, then 1024×768
first-run setup, the personalized desktop with Terminal, and Browser
with the local start page. `disk-review.jpg` includes the corresponding
four-vCPU ICH9 AHCI screens, the NVMe disk's first-run screen under TCG
and the three 1920×1080 development disk desktops with `kstats`.
`nvme-review.jpg` pairs the OVMF and Limine errors on the KVM fixture
with a fresh TCG installation, including the 64 + 32 MiB split,
personalization, Terminal and Browser. `nvme-kvm-review.jpg` shows
the same sequence on a fresh KVM installation with host affinity set. See
[installed-system checks](filesystem-overhaul-progress.md#installed-systems-after-ata-write-tuning).

[DONE] The [installed desktop comparison](overhaul-progress.md#installed-desktop)
uses the pre-kernel enrolled disk and a copy with `p11-verify`, before
the ATA write change. QEMU
framebuffer medians for move, resize, workspace switching and overview
were 20.1, 22.0, 49.7 and 50.1 ms respectively. The [kernel matrix](overhaul-progress.md#kernel-verification-matrix)
also covers Browser, connection failover, foreground jobs and cleanup.
Fresh SeaBIOS and OVMF installations passed first run, authentication,
desktop, Code and Browser. Inspected both Try and Live desktops, OVMF
safe graphics, the 32-vCPU desktop and separate development disk boots.
Captures are in `target/kernel-overhaul/p11-verify/`. These are software
framebuffer observations; physical presentation latency is [UNTESTED].

## Pulsar network controls

[DONE] **Settings → Network**, Control Center, dock and panel use the
network manager's actual interface state. Notifications distinguish
association, address acquisition and loss. Credential prompts leave
the window-manager lock, mask secrets, flush queued input and return
to Settings. Installer and OOBE reuse the native setup controls. See
[usage](desktop_manual.md#network-and-internet) and the [network record](overhaul-progress.md#stage-pulsar-native-networking).

QEMU framebuffer and serial evidence in `target/network/evidence/`:

- `kvm13/virtio-net-pci/` at 1024×768: `network.png` shows a DHCP lease,
  priority, gateway, DNS and no radio. Ethernet off/on acquired a new
  lease. `masked.png` and `returned.png` cover the hidden WPA2 prompt
  and rejection on a machine without a radio. The test secret was absent
  from serial output.
- `panel13/` at 1024×768: clicking the network indicator opened Control
  Center (`center.png`), then the connection tile opened Settings.
  `prompt.png` and `priority.png` show the static IPv4 input and the
  resulting `10.0.2.17` address at priority 92. The console confirmed
  the address and a ping reply. `renew.png`, `offline.png` and `online.png`
  cover DHCP restoration, loss of the virtual link and reacquisition.
  The dock color, address fields and banners tracked the link.
- `setup14/setup/` at 1280×720: `network.png`, `no-radio.png` and
  `masked.png` show VirtIO DHCP, the absent-radio message and masked
  password entry. `setup-ovmf14/network.png` shows E1000e with a lease,
  and `offline.png` shows setup advanced to disk selection after disconnect.
  `profiles13/enrollment/retry.png` shows a failed import before a valid
  retry on a separate fixture.
- `browser-failover13/` at 1024×768: `primary.png`, `backup.png` and
  `again.png` show distinct pages rendered in the same Browser session.
  The two packet captures confirm the request paths through VirtIO,
  E1000e and the restored VirtIO interface respectively.
- `deployed13-{virtio-net-pci,e1000,e1000e}/` shows snapshots of the fresh
  SeaBIOS install. `console.png` shows the lease, guest time, ping and
  DNS reply. `https.png` shows Browser after `https example.com` on each
  NIC. Some non-Latin glyphs were unavailable. Earlier installed
  E1000 local page test: 5.04 s from Launchpad to the first start-page
  sample, with pointer, DOM keyboard, tabs, reload and Search exercised.

[UNTESTED] Actual nearby AP rows, changing signal and post-association
state require an assigned radio. No fabricated list or connection status
was used for UI verification.

## Pulsar native dock

QEMU captures from the installer’s `system.bin`:
[Desktop](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/dock-desktop.png) ·
[Explorer window actions](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/dock-groups.png) ·
[Liquid Glass](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/dock-liquid.png) ·
[Live Browser preview](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/dock-preview.png) ·
[14-frame magnification sequence](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/dock-zoom.png) ·
[Dock on the 2× output](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/dock-scaled.png).

[DONE] Ported Noctalia's snapshot, ordered pins, interaction, edge geometry
and visibility policies to a native Rust instance. See [source mapping and
licensing](../LICENSES/desktop-review.md#pulsar-native-dock), [Settings →
Dock](desktop_manual.md#dock) and [ZP9](desktop-style.md#dock-record).
The dock uses fixed-point neighbor weights and a shared width envelope to
avoid refiltering a capsule that jitters by a pixel as the pointer moves.
Stationary pointer capture and a 3 px band stabilize selection. App icons
are resampled from 96 px coverage masks, cached by app, color and scale.
A pre-dock underlay is capped at 480,000 pixels. Use full redraw for client
damage, incompatible overlays, cache misses and allocation failure. Filter
quality can step down during slow animations and returns to requested
quality at rest. This resolved a one-channel discrepancy after a popup
closed and a larger discrepancy in the cold-restart material check.

### Installed QEMU checks

Evidence root: `target/visual/dock/`. The `run` wrapper supplies the existing
host tool paths and approved secondary archive. `first`, `second`, `third`,
`candidate`, `final`, `handoff` and `settled` were development kernels on
disposable copies of `target/oobe/iso5-bios/blank.img`. The first dock
installer extraction is under `pair/`; `pair/desktop.img` is a private
enrolled fixture with the extracted `system.bin` copied to its ESP.
The [dock checkpoint installer](filesystem-overhaul-progress.md#native-dock-installer)
extraction is under `settled-pair/`. Compared its `system.bin` against
`settled/system.bin` and checked SHA-256 of the copy in `settled/desk.img`.
`tools/test_pulsar.py DISK WORK` runs the gates.

| Result | Scope |
|---|---|
| [DONE] | `settled-build.log`, `settled-test.log`: locked workspace build and tests (109 passed, zero failed, one ignored). Python harness syntax, both dock modules' formatting and `git diff --check` passed. |
| [DONE] | `first/look`: inspected initial grouped menu and Explorer windows. Fixed stale hover during editing, MRU cycling for groups larger than two, drag targeting, idle spring startup, group indicators and the narrow clock. |
| [DONE] | `functional3` / `--dock`: 14 hover frames, single and grouped Explorer, context menu, cycling, close all, direct reorder, all edges, preview rollback, four finishes, pinning and cold restart with a validated 237-byte ZP9. Private profile passed e2fsck. |
| [DONE] | `live` / `--dock-live`: real Code modal commit and removal, Browser live thumbnail pixels, Launchpad pin, close while pinned, unpin and dock-local reduced motion. |
| [DONE] | `policy` / `--dock-policy`: real Settings copy notice badge, 60 s automatic rollback, focused vs background overlap with a snapped window, edge dwell, departure, fullscreen suppression and restoration. |
| [DONE] | `legacy3`, `compat`, `reorder2`, `right`, `glass`, `alerts`: ZP7/VT1/VT2/VI1, ZP8, status bar and widget interactions, Launchpad order, right reveal, desktop finish round trip and notification retention/muting. |
| [DONE] | `modes`, `outputs`: std VGA 720p through 4K, 4K lock/recovery (101,181,512 of 134,217,728 heap bytes at the sample), VirtIO 2D mixed-scale clock containment in both orders, lock revocation, seam crossing, snap and fullscreen. |
| [DONE] | `iso-dock`, `iso-live`, `iso-modes`, `iso-outputs`: repeated the functional, live-surface and display checks on the installer-extracted installed kernel. `iso-dock/sequence.png` shows the 14 hover samples in row order at a nominal 25 ms cadence. |
| [DONE] | `small.py` / `compact`: inspected 640×480 with Light, vertical placement, tray hidden, all nine pins compressed to fit, Launchpad and keyboard menu. Fixed the zero-length vertical tray so it stops painting when disabled. |
| [DONE] | `safe.py` / `firmware`: the 800×600 safe entry with a VirtIO GPU present refused acceleration, displayed the Explorer hint without displacing icons, and opened Explorer. |
| [DONE] | `settled-dock`, `settled-live`: repeated `--dock` on the final installed kernel. `--dock-live` verified Launchpad closure, Code indicator handoff and recovery, live Browser pixels, pins and reduced motion. |
| [DONE] | `sessions.py` / `sessions`: installed Photos displayed a two-color BMP from a private ext4 copy. Verified its pixels, active indicator, exit, Explorer minimize/restore, focus across spaces and independent local Explorer instances (window 2 on space 1, window 4 on space 2). |
| [DONE] | `settled-gpu` / `--rendernode /dev/dri/renderD128`: QEMU EGL VirGL 800×600 → 1600×1200 blits, 5,120 verified scaled pixels. Host engine counter 71,419,036 → 96,643,092 ns. Overview, 2D and firmware fallback passed. |
| [DONE] | `settled-outputs` / `--outputs`: repeated the mixed-scale, lock, snap and fullscreen checks. Selecting the smaller right head in Layout transferred the Terminal tile to it at exactly 2×. Cancel restored the default head. |
| [DONE] | `settled-policy` / `--dock-policy`: repeated the real notice, timeout, overlap, edge and fullscreen checks. |
| [DONE] | `profiles.py` / `profiles-tiles`: changed all five profiles in Settings. Across 37 samples of the neighboring icon at nominal 10 ms intervals, Balanced, Smooth, Fast, Disabled and Custom (240 ms) produced 5, 7, 5, 1 and 9 distinct crops. Disabled held the tile fixed with the tooltip still available. These are sample counts, not display FPS. |
| [DONE] | `install-dock`, `install-live`, `install-sessions`: ran `--dock`, `--dock-live` and `--dock-sessions` on the new BIOS installation. Confirmed animated neighbors, Explorer grouping, drag order, materials, ZP9 reboot, unpinning, Code/Photos handoff, Browser preview and different Explorer window numbers across spaces. |
| [DONE] | `install-profiles` / `--dock-profiles`: on the same installation, a pre-hover frame plus 37 samples gave 6, 8, 4, 1 and 10 distinct neighbor crops for Balanced, Smooth, Fast, Disabled and Custom. |

Reviewing `iso-live/code.png` revealed that the synchronous app broker could
block on input with Launchpad half dismissed and the shell still marked
active. Resolve the outgoing animation at the first surface commit, suspend
desktop hover and give the indicator to the job until it returns. Compare
`settled-live/code.png` with the original. The updated `--dock-live` checks
the exposed wallpaper below the modal and the accent transfer in both directions.

The original 30 ms profile sampling missed intermediate Fast frames. The
10 ms pass also detected the bottom three rows of the Explorer label in
the Disabled crop. `profiles-tiles` samples below the label. Inspect
`settled-dock/sequence.png` in row order for the full default row.

To reproduce the core checks, start with an unused work directory and
the installer above. `--install bios` creates a disposable ATA disk with
the two test accounts. `--dock` makes a writable copy for the reboot
check; `--dock-sessions` adds a BMP to a separate private copy. The other
desktop gates below use QEMU snapshots. Run the timed gates separately
so they do not compete with another guest.

```bash
run=target/visual/dock/recheck
iso=voryael-v0.7.0-pulsar-x86_64-installer.iso
python3 tools/test_pulsar.py "$iso" "$run/bios" --install bios
python3 tools/test_pulsar.py "$iso" "$run/uefi" --install uefi
for gate in dock dock-live dock-profiles dock-sessions dock-policy outputs performance latency dock-cost; do
    python3 tools/test_pulsar.py "$run/bios/blank.img" "$run/$gate" "--$gate" || break
done
```

### Motion measurements

QEMU, one vCPU, 1 GiB guest, 1024×768. `--performance` records host
vCPU-thread seconds during each three-second interval. Scene p50/p95/p99
cover the last 128 compositor samples at 10 ms PIT resolution, excluding
cursor-only updates. The final three workloads ran in separate VMs, one
at a time, after the installer checks.

| Kernel and log | Idle | Pointer | Workspaces | Overview | Scene p50/p95/p99 (ms) |
|---|---:|---:|---:|---:|---:|
| Bibata, `base.log` | 0.05 | 0.13 | 0.65 | 0.74 | 10/30/30 |
| Dock candidate, `perf.log` | 0.05 | 0.16 | 0.69 | 1.01 | 10/30/30 |
| First dock ISO, `iso-perf.log` | 0.03 | 0.17 | 0.67 | 1.12 | 10/40/40 |
| Current ISO, `settled-perf.log` | 0.03 | 0.14 | 0.68 | 0.76 | 10/20/30 |

Settling the dock under the outgoing overview removed the second slide.
The same six overview toggles used 0.76 vCPU seconds, down from 1.12 in
the first dock build. Final sampled kernel heap was 103,236,128 of
134,217,728 bytes, up 1,100,000 bytes from the Bibata baseline.

`--latency` measures from QMP input to a visible change of over 200 pixels
outside the pointer, clock and caret. Values include capture overhead.
The first four columns are medians of 11 inputs each. Settings is one
sample from button-down on Bibata and from release on the new dock,
which distinguishes a click from a drag.

| Log | Move (ms) | Resize (ms) | Workspace (ms) | Overview (ms) | Settings (ms) |
|---|---:|---:|---:|---:|---:|
| `basetime.log` | 19.4 | 18.8 | 50.2 | 54.9 | 34.2 |
| `iso-latency.log` | 19.3 | 19.3 | 51.8 | 63.0 | 46.0 |
| `settled-latency.log` | 18.6 | 18.6 | 50.6 | 51.8 | 30.8 |

`--dock-cost` holds the pointer still over Terminal, then moves it nine
pixels every 1/60 s across the pins. Each interval lasts four seconds.
Stabilizing the animated width reduced default sweep cost from 2.97 to
2.16 vCPU seconds and Liquid Glass from 2.84 to 2.33 (`cost.log` and
`cost-final.log`). The current ISO's `settled-cost.log` measured:

| Finish | Stationary hover (vCPU s) | Sweep (vCPU s) | Scene p50/p95/p99 (ms) |
|---|---:|---:|---:|
| Theme | 0.34 | 2.21 | <10/20/30 |
| Liquid Glass | 0.43 | 2.38 | <10/30/40 |

The terminal caret remains active. Zero ticks means the sample stayed
within one 10 ms tick. Liquid Glass has a slower tail; QEMU does not
sustain 60 FPS for every transition. These observations describe the
specific runs, not physical refresh rates.

[PARTIAL] A selected logical output hosts one dock. Explorer owns independent
windows; shell tabs remain tabs, and synchronous foreground programs and
Disks remain modal. Browser is the only preview sourced from committed
client pixels. Other cards use current window geometry and state. Scene
effects are CPU-only; the existing presentation path can submit VirtIO
damage. No general GPU effect pipeline, VSync or physical hardware claim.

## Standalone setup and first run

[DONE] Pulsar replaces the earlier installation wizard. `installer/slint/`
compiles [pinned Chromium inputs](../installer/slint/README.md) to typed
screen bindings and adaptive sizing. `kernel/src/setup/ui.rs` drives the
framebuffer without starting the window manager. Display tests use QEMU
booting private ISO copies with just the Limine entry/resolution selected.
Evidence under `target/oobe/`:

- [DONE] `iso5-region/`: 800×600 safe graphics, Spanish, all three
  accessibility options, typing test, UTC −5, US date and 12-hour clock,
  out-of-range manual split, 64 + 32 MiB review, confirmation and cancel.
  The section label follows the locale while changing it in place.
- [DONE] `iso5-touch/`: 1280×720, VirtIO multitouch. A swipe over Install
  did not activate it. A tap, including repeated tracking ID reports, did.
  Tapping the disk selection worked. Enter on untouched confirmation
  returned to review. After `ERASE` the real sector count advanced; closing
  the log and pressing Enter reopened it. `iso5-mouse/` covers the PS/2
  pointer path, including hover, selection and completion.
- [DONE] `iso5-4k/`: 3840×2160 at 2×, English and Spanish, e1000 DHCP
  and absent-disk handling. `iso5-diagnostics/`: read-only 800×600 entry.
  `iso5-corrupt/checksum.png`: media verification error with logs available.
- [DONE] `iso5-nvme/first-run.png`, `personalize.png`, `desktop.png` and
  `browser.png`: disk-only OOBE, Afterglow artwork preview and authenticated
  desktop. The preview uses the same wallpaper renderer as the desktop.
- [DONE] `iso5-restart/preview.png` and `next.png`: Spanish Mint/Landscape
  preview and the same desktop choices after logging in again.
  `iso5-handoff/` covers tapping Try, using a RAM file and changing
  workspaces with a three-finger swipe after the input queue handoff.
- [PARTIAL] Fixed offsets, English/Spanish subset and US/Colemak input.
  No screen reader, physical touchpad qualification or Wi-Fi association.

**Installer:** [Welcome](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-oobe-welcome.png) ·
[Manual layout](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-oobe-layout.png) ·
[Spanish high-contrast confirmation](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-oobe-confirm-es.png) ·
[Deployment progress](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-oobe-progress.png)

**Installed system:** [First run](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-oobe-first-run.png) ·
[Personalization](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-oobe-personalize.png)

The following capacity and desktop sections describe older builds.

### Pulsar installer capacity review

[DONE] `target/ext4/size50/` records the 1280×720 review for 50 GiB
(`max/confirm.png`, 51,024 MiB for one account) and decimal 50 GB
(`uefi/confirm.png`, 23,762 + 23,761 MiB). `above/refused.png` shows
the 192 MiB–50 GiB range in red for a 51,201 MiB disk with no selection
action. The range now comes from the same constants as disk validation.

[DONE] `target/ext4/size16/` records the previous limit at 1280×720. The review
shows a 16,208 MiB profile on a 16 GiB disk (`max/confirm.png`) and two
2,992 MiB profiles on 6 GiB (`uefi/confirm.png`). A 16,385 MiB disk
shows the 192 MiB–16 GiB range in red and offers Rescan and Back with
no selection action (`above/refused.png`). `max/progress.png` shows the
33,193,984-sector profile scan with a visible cancellation control.

[DONE] `target/ext4/select/` records the new primary Select disk button,
direct transition to System settings and inline disk errors. `blank/disk.png`
and `data/disk.png` show 3 GiB QEMU targets. `mouse/` covers a complete
1280×720 installation with mouse selection and no serial input.

[DONE] Checked the 1280×720 QEMU installer screens in `target/ext4/size/`.
The 1 GiB `QM00001` review shows an 848 MiB profile (`cancel/confirm.png`);
the two-user review shows 432 + 432 MiB (`uefi/confirm.png`). The 5 GiB
review shows 4,944 MiB (`max/confirm.png`). A 5,121 MiB disk shows the
accepted range instead of a selection action (`above/refused.png`).
`cancel/progress.png` shows the profile check and its own sector counter
before credential publication.

## Pulsar · 2026-12-18

The starting point was `overhaul/rebirth` at `984034e` with local desktop
and version changes already present. The tracked starting diff, checks,
setup and installed screen captures are in `target/pulsar/before/`.
The earlier installer fixture still displayed Eclipse while its installed
payload displayed Pulsar. The current build recompiles both kernels.

### Build and distribution

- [DONE] `cargo build --workspace --locked` and `cargo test --workspace --locked`
  passed (74 tests, versus 69 on the starting tree). The installed kernel
  and installer also linked via `./build_iso.sh`. Existing compiler warnings
  remain. `python3 tools/release_metadata.py title` returned the title above.
- [DONE] `./build.sh` built the application set. `./test_build.sh` initially
  fell back to the host because `x86_64-unknown-none` lacked `core`. The
  matching Rust 1.100.1 target archive passed the local rustup manifest's
  SHA-256 check. With `CARGO_TARGET_X86_64_UNKNOWN_NONE_RUSTFLAGS` set to
  `--sysroot=$PWD/target/pulsar/host/rust-std-1.100.1-x86_64-unknown-none/rust-std-x86_64-unknown-none`
  the script passed both targets (`target/pulsar/after/bare-metal.log`).
  This is a separate compile check; the ISO uses the existing Limine link.
- [DONE] The installer-only build used the cached native Browser and local
  Limine 12.11.3, dosfstools and mtools under `target/pulsar/host/usr`.
  The ISO menu contains two installer modes and read-only diagnostics.
  The source ZIP passed integrity checks (446 entries); selected UI, input,
  GPU and archive sources matched the working tree at packaging.
- [DONE] `voryael-v0.7.0-pulsar-x86_64-installer.iso` is 268,435,456 bytes;
  SHA-256 `274afce2653dc12c46e1edff3aa035a7949c8db506974bb067f6f3a6a317223a`.
  Root `/run/media/nyyx/Data/Voryael/`, archive
  `/run/media/nyyx/Data/Voryael-files/All-iso/` (approved one-build override
  after permission denial at `/mnt/data`). Both versioned copies, both
  compatibility aliases and both `voryael.iso` files matched. Differing old
  aliases were retained with digest suffixes. The normal archive default
  is unchanged. No Live image, tag or publication in this pass.
- [DONE] BIOS and UEFI welcome images were pixel-identical at 1280×720.
  Relative to the pre-change installer, all changed pixels were within
  `(579,538)–(701,549)` (exclusive upper bounds), the release label.

### Current implementation and limits

The shared UI logic lives in `gui/voryael-ui/src/{layout,gestures,style,motion,paint,search}.rs`.
`kernel/src/wm.rs` and `kernel/src/wm/` manage the scene and preferences;
`kernel/src/{setup,task,touch,framebuffer}.rs` handle credentials, input and
console integration. `kernel/src/display/{queue,gpu}.rs` implement transport
and presentation. `build_iso.sh`, `build_installer.sh` and
`tools/{archive_iso,installer_sources}.py` package the result. See the
[upstream review](#upstream-review), [licensing notes](../LICENSES/desktop-review.md)
and [format contract](desktop-style.md). The additional Pulsar review samples
are in `target/pulsar/upstream/`. No external compositor or new crate was imported.

| Area | Native implementation | Open work |
|---|---|---|
| 1–3 · Layout, spaces, floating | Signed scrolling columns, stacks, widths, margins and hybrid rules. Output-specific tiling, seam clipping and hit testing. Compact occupied spaces, trailing empty space and session names. Independent pinned layer, center and fullscreen. | [PARTIAL] Shared workspace selection across heads, singleton clients, no general transient ownership or durable workspace sessions. |
| 4–5 · Overview and gestures | Animated geometry previews, drag to move, focus, request close. Native VirtIO contact queue, tracking IDs, three-finger focus/space swipes, four-finger overview and two-finger column sizing. | [PARTIAL] No sensitive client thumbnails, momentum or physical HID/I²C touchpad driver. |
| 6, 13–14 · Panel and widgets | Four edges, work area, alignment, thickness, length, inset, radius, auto/overlap hiding, pin order, workspace controls, tray. Draggable resizable clock, CPU/heap, storage, wired network or workspace card. | [PARTIAL] One panel and one built-in card at a time; no arbitrary third-party widget code or multiple panels. |
| 7–10 · Materials | Bounded CPU blur, three exact backdrop caches, tint strength, Ultra interpolation, configurable shadows, masked window corners, shared pointer silhouette, animated graded focus rims. | [PARTIAL] No optical refraction or GPU blur. Large backdrops use opaque paint. |
| 11 · Motion | Fixed-point springs with stiffness/damping, arrival and overview transitions, icon-only departure feedback, reduced motion. | [PARTIAL] No continuous touch-following animation or VSync guarantee. |
| 12, 15, 18 · Personalization | Sampled accent, saturation/brightness, five-page transactional editor with timeout, five built-ins, four local slots and validated VT1 import/export. | [PARTIAL] Accent rather than full perceptual palette; no arbitrary profile names, font editor or asset bundles. |
| 16–17 · Shortcuts and icons | 16 secondary Super bindings with duplicate/reserved checks. Original/symbolic/custom VI1 icon cache and export. Host PNG/SVG conversion. | [PARTIAL] No arbitrary commands, multi-step chords or guest SVG parser. Seven shared icon identities. |
| 19–21 · Settings, Control Center, Search | Integrated editor, Settings search chord, keyboard quick actions, backend label, app/file icons, calculator, confirmed session results and opt-in volatile query recall. | [PARTIAL] Current Explorer tab only. No global index or background search provider API. |
| 22 · Login and lock | Independent wallpaper, RTC clock, release label, input filtering and owner-only Argon2id gate. Revoke transient interaction state and secondary presentation on lock. | [PARTIAL] No parallel sessions, avatar picker or physical bypass evaluation. |
| 23–24 · GPU and reduced graphics | Explicit VirGL dirty texture blit/scale with fenced readback, CPU scene, VirtIO 2D and firmware fallback. Four quality budgets and independent motion preference. | [PARTIAL] No GPU scene graph, fractional scaling or physical guest GPU verification. |

### Measurements

Release host `material_bench`, 200 calls per case. Balanced p50/p95/p99 in
µs. The cold path constructs a cache each time; reuse tests the same source
after restoring the buffer outside the timer. These are CPU material costs,
not end-to-end frame rates.

| Region | Before | Cold after | Reused after |
|---|---:|---:|---:|
| 484×64 panel | 197/238/371 | 216/256/287 | 10/26/49 |
| 516×348 Search | 1146/1229/1328 | 1336/1613/1776 | 55/137/230 |
| 440×462 Control | 1312/1387/1449 | 1616/2105/2711 | 67/151/308 |

Cache creation adds cost. Reuse helps only when the exact underlying pixels
and material settings match. See `target/pulsar/after-material.log`.

`tools/test_pulsar.py DISK WORK --performance` used QEMU TCG, `-cpu max`,
1 GiB RAM and std VGA at 1024×768. Before used the initial disposable
installed disk; after used a copy with the exact packaged `system.bin`.
Each interval took 3.00 wall seconds: Settings idle, 180 small relative
pointer motions, six workspace switches, then six overview toggles.

| Metric | Before | After |
|---|---:|---:|
| Idle / pointer (vCPU seconds) | 0.09 / 0.16 | 0.08 / 0.15 |
| Workspace / overview (vCPU seconds) | 0.93 / 0.84 | 0.82 / 0.86 |
| Initial heap bytes / after exercise | 99,582,408 / 99,582,408 | 99,876,712 / 102,047,888 |
| Last 128 scene samples, p50/p95/p99 ms | 30/60/80 | 20/30/70 |
| Presents / cursor only / submitted pixels | 314 / 184 / 41,210,752 | 319 / 185 / 40,897,844 |

These are individual runs under varying host load, including competing
VMs. No sustained FPS or causal improvement inferred. Kernel heap counters
exclude total guest RAM. PIT granularity is 10 ms; the observed p50 exceeds
the 16.7 ms budget. `target/pulsar/{before,after}/perf.log`.

The longer installed visual script gave a different result: 20/90/100 ms
(128 samples) before and 30/140/150 ms (117 samples) after. Its scene mix,
including multiple overlays and previews, differs from the short performance
test. Total submissions went from 145 to 117, pixels from 40,636,736 to
32,739,552. Reduced work submitted does not establish better responsiveness.

`--latency` ran the same two 1024×768 disk snapshots sequentially. Timing
starts before sending a QMP input command and ends at a sampled framebuffer
change (>200 pixels with luminance difference ≥12 in a region away from
the pointer and caret). It includes QMP, emulation, screenshot transfer and
host comparison. This measures the first visible response, not animation
completion, VSync or physical input latency. Raw samples are in
`target/pulsar/{before,after}/latency.log`.

| Action | Before, ms | After, ms |
|---|---:|---:|
| Move, median of 11 | 19.8 | 19.2 |
| Resize, median of 11 | 46.4 | 19.9 |
| Switch workspace, median of 11 | 53.0 | 50.6 |
| Toggle overview, median of 11 | 52.1 | 67.6 |
| Launch Settings from panel, one sample | 31.7 | 25.5 |

Overview opening and closing have distinct costs: the six opens were
46–68 ms after the change, while the five dismissals took 102–111 ms.
Investigate the overlay redraw path and 4K scaling before claiming a
frame-rate target.

### Installed QEMU gates

- [DONE] BIOS offline install, verified GPT, independent Argon2id hashes,
  bad credentials, owner-only lock, reboot/logout, two private profiles,
  SDK sample, Code save and Browser welcome passed. The disk-only ESP
  `system.bin` matched the packaged payload, SHA-256
  `85e9cdaeb034c8a0390f2e3cbfac168d934aabed222a5204b03f47f9aa195ea0`.
  BIOS process start to installer/login marker: 17.529/12.721 seconds,
  versus 11.516/9.114 on the earlier fixture. These include the boot menu.
- [DONE] OVMF UEFI repeated installation, GPT, login, application, lock,
  logout, profile isolation and Browser checks. The installed kernel matched
  the same digest. The shipped safe entry on the disposable disk required
  login, read Code's earlier save and refused `gpu on` with VirtIO present.
  Installer/login/safe-login markers: 14.825/36.658/35.057 seconds. The
  installer and authenticated shell reported Pulsar on both firmware paths.
- [DONE] `tools/test_installer_media.py` checked named USB preferences,
  read-only refusal, writes limited to the intended sector, missing entropy,
  nonblank refusal, a second unchanged disk and interrupted install before
  account publication. Tests used disposable QEMU targets.
- [DONE] `tools/test_visual_overhaul.py` on the BIOS disk snapshot captured
  Settings, floating, tiling, stack, hybrid, fullscreen, workspace, overview,
  quick controls, calculator, editor, widget and lock. Escape, Alt+Tab,
  F1, F3, Super+Tab and Super+Enter left the credential prompt unchanged.
  `--modes` with 64 MiB QEMU VGA memory verified 1280×720, 1920×1080,
  2560×1440, 3840×2160 and 4K lock/unlock. Default VGA correctly refused
  4K and retained 2560×1440. Controls remain small at native 4K.
- [DONE] `tools/test_pulsar.py` on a snapshot of the earlier installed
  fixture with that packaged kernel (`target/pulsar/after/fast.img`):
  three-contact sub-threshold rejection, workspace swipe, four-contact
  overview and return. QMP `mtt` events, `virtio-multitouch-pci`.
  On the freshly installed BIOS disk, horizontal focus in both directions,
  spread and pinch back to the original width, and discarding a swipe made
  while locked also passed (`locked-contacts.log`).
- [DONE] `--browser` used a local HTTP fixture over QEMU e1000. The welcome
  sample appeared after 6.56 s including key injection. DOM click and key
  events, tabs, reload, URL dispatch from Search and CSS reduced motion passed.
- [DONE] `--panel` verified right-edge reveal and hiding, then dragged the
  storage widget 350×200 pixels and checked the relocated title glyphs.
  [BUG] At 1024×768 the top workspace strip partially obscures the decorative
  release badge. The left-edge strip now stays outside Terminal text.
- [DONE] `--personalize`: theme slot create/import, left edge, pinned
  terminal, conflict rejection, ZP7 bytes and reboot, keyboard rollback,
  Search recall, quick controls and icon export. Guest VI1 → host PNG →
  VI1 matched byte-for-byte. A mixed SVG/PNG pack preserved aspect padding,
  color and the other six tiles. Guest reload of a renamed export reported
  “Custom icons loaded”. `--outputs`: mixed 1×/2× extended desktop,
  refusal of blit on non-VirGL, secondary revocation on lock, owner unlock
  and firmware recovery. The panel still spans the combined logical desktop
  and can straddle the seam. The shorter logical height limits both heads.
- [DONE] `--rendernode /dev/dri/renderD128`: QEMU EGL VirGL 800×600 →
  1600×1200. Five sampled tiles (5,120 pixels) matched the CPU source
  after scaling. Blit counter rose 16 → 66; QEMU DRM render-engine time
  rose 49,640,604 → 64,803,804 ns on the same client. Duplicate descriptors
  were not summed. 2D and firmware fallback passed. QMP supplies no CPU
  screenshot for this EGL head; verification used fenced texture readback.
- [UNTESTED] Physical installation, touchpads, native Intel scanout, guest
  GPU drivers on physical hardware and protection against physical attacks.

### Pulsar screenshots

Original QMP captures; the RTC is fixed by the test fixture. The second
display image shows the VirtIO **2D** path. Paths under `target/pulsar/after/`
also contain the complete logs, disposable images and uncropped captures.

- [Installer](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-installer.png) · [Login](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-login.png) · [Safe graphics](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-safe.png) · [Lock](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-locked.png)
- [Starting desktop](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-before.png) · [Pulsar desktop](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-desktop.png) · [Columns](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-tiling.png) · [Stack](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-stack.png) · [Overview](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-overview.png) · [Spread](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-touch.png)
- [Editor](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-editor.png) · [Left panel](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-panel.png) · [Top panel](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-top.png) · [Right reveal](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-reveal.png) · [System](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-widgets.png) · [Storage](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-storage.png)
- [Shortcuts](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-bindings.png) · [Custom icons](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-themes.png) · [Performance preview](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-performance.png) · [Control Center](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-control.png) · [Search history](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-search.png) · [Browser](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-browser.png)
- [4K](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-4k.png) · [Mixed-scale primary](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-primary.png) · [Scaled secondary](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/pulsar-scaled.png)

### Reproduction

Use fresh working directories, host mtools, OVMF and the existing QEMU
dependencies. `--install` creates its own disk exclusively. UEFI switches
that disposable disk's menu to safe mode for the last boot. Reuse the normal
BIOS fixture for the separate snapshot tests. `--personalize` creates its
own additional writable copy.

```sh
iso=voryael-v0.7.0-pulsar-x86_64-installer.iso
sha256sum -c voryael-v0.7.0-pulsar-SHA256SUMS
work=target/pulsar/recheck
python3 tools/test_pulsar.py "$iso" "$work/bios" --install bios
python3 tools/test_pulsar.py "$iso" "$work/uefi" --install uefi
python3 tools/test_installer_media.py "$iso"
disk="$work/bios/blank.img"
python3 tools/test_visual_overhaul.py "$disk" "$work/visual"
python3 tools/test_pulsar.py "$disk" "$work/touch"
for gate in panel personalize browser outputs modes performance latency; do
    python3 tools/test_pulsar.py "$disk" "$work/$gate" "--$gate"
done
python3 tools/test_pulsar.py "$disk" "$work/gpu" --rendernode /dev/dri/renderD128
```

## Historical baseline and earlier fixture results

## A · Baseline and compatibility

Clean overhaul/rebirth at 984034ee044e7bb22435c96bd65c9f0ceb85b1e1. Locked workspace build and tests passed (61), installed-system linked. BIOS QEMU TCG, std VGA, max CPU, 1 GiB, existing images, one cold process start to serial marker each. Installer 18.03 s, development live shell 15.24 s. See [desktop](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/before.png) and [installer](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/installer-before.png). tools/bench_desktop.py, 1280x800 Settings, vCPU time per 3 s idle 0.04 s, pointer motion 0.18 s. These measurements include emulation and boot menu time where applicable.

The retained scene in kernel/src/wm.rs owns seven singleton window kinds, frame and presentation buffers, clipped paint, focus fades, grid, dock, Search and Settings. CPU composition with row damage and a separate cursor path. VirtIO 2D supports presentation and an extended output. VirGL commands and Intel 9bc4 BLT tests are separate from desktop composition. No render API for accelerated effects. Keyboard and relative pointer events have no contact IDs. Browser has a native buffer bridge. Installed foreground packages use a separate cooperative foreground ABI, including the WASM app, without a general window or widget service. The storage and process boundaries remain unchanged. Two Voryael FS profiles, Argon2id setup and blocking installed authentication are separate from the Slint installer. The default ISO builds two kernels, the live image is a developer fixture.

## Upstream review

Shallow source checkouts in /tmp/vdesk/upstream. No new upstream code or dependencies integrated. Candidate licenses below are observations on inspected sources, not blanket clearance of transitive dependencies. A pinned dependency and notices review is still needed before importing any of them.

- [niri](https://github.com/niri-wm/niri/tree/87b894424e1e190517690de099542679a0eddb97) · GPL-3.0-or-later · `src/layout/scrolling.rs and src/animation/spring.rs`. Extensive compositor, std, Smithay and config coupling.
- [smithay](https://github.com/Smithay/smithay/tree/96e0fa2652a075a8b83691d8e0ff12faeebf1f14) · MIT · `src/backend/renderer/mod.rs`. Mature buffer traits tied to std and backend formats.
- [cosmic-comp](https://github.com/pop-os/cosmic-comp/tree/93efbab6383608c00f0e62e07f13833eeeb67039) · GPL-3.0-only · `src/input/gestures/mod.rs`. Smithay points and COSMIC settings, no contact stream here.
- [libcosmic](https://github.com/pop-os/libcosmic/tree/79908032b81e96af336b7cb8511ecff951e8cf90) · MPL-2.0 · `src/widget/color_picker/mod.rs`. Iced widget tree and std.
- [slint](https://github.com/slint-ui/slint/tree/c6ff8e256dee84cd257884aafd84bc2d7c6d4ee4) · GPL-3.0-only or Slint terms · `internal/core/animations.rs`. Existing installer uses its own locked version, separate runtime.
- [tiny-skia](https://github.com/linebender/tiny-skia/tree/3f723f61b2553fef01a515086a013369c5e2661b) · BSD-3-Clause · `src/painter.rs`. Portable raster candidate, additional path pipeline unnecessary for rectangles.
- [palette](https://github.com/Ogeon/palette/tree/f39786a7c7611a0191c647f9aef3fb688ea291e8) · MIT or Apache-2.0 · `palette/src/oklab.rs`. Portable color math, evaluate float support before kernel integration.
- [wallrust](https://github.com/prime-run/wallrust/tree/018c93ac14a47f89627f83712e91d3580669d887) · MIT · `src/imagemagick.rs`. ImageMagick process dependency.
- [spanda](https://github.com/aarambh-darshan/spanda/tree/595f89ac2b9159e3be47f9e5a0974846d87d928b) · MIT or Apache-2.0 · `src/spring.rs and src/gesture.rs`. Promising float algorithms, kernel uses integer ticks.
- [resvg](https://github.com/linebender/resvg/tree/d08bae066591076d8a77abf5b834ad19b91ea9c2) · MIT or Apache-2.0 · `crates/resvg/src/render.rs`. usvg tree and raster dependencies require bounded asset decoding.
- [anyos](https://github.com/brianmayclone/anyos/tree/36f395bde2e9ad527e42374b2aa68167d49f4feb) · MIT · `system/compositor/compositor/src/app/bootstrap.rs`. Different OS IPC, FS and process APIs.
- [nucleo](https://github.com/helix-editor/nucleo/tree/8c16d47cdfa9607d3e44df5f81c635c6f43c65ee) · MPL-2.0 · `matcher/src/fuzzy_optimal.rs`. std matcher matrix vs existing bounded ASCII ranking.
- [winit](https://github.com/rust-windowing/winit/tree/43be5ecb58c4403c35914489266d3321ed1c5e7d) · Apache-2.0 · `winit-wayland/src/seat/pointer/pointer_gesture.rs`. Wayland gesture events require an external recognizer.
- [plasma-desktop](https://github.com/KDE/plasma-desktop/tree/115d24c7dc65ddf5abb311964019c08c293ceb93) · GPL-2.0-or-later · `containments/desktop/plugins/folder/foldermodel.cpp`. Qt folder model.
- [plasma-workspace](https://github.com/KDE/plasma-workspace/tree/24f11a4e33668e9b4c4b5753d37693c16b1651f5) · GPL-2.0-or-later · `shell/panelview.cpp`. PlasmaQuick and LayerShellQt.
- [kwin](https://github.com/KDE/kwin/tree/305018ec7f5df18357678f01a7f40966c711397f) · GPL-2.0-or-later · `src/gestures.cpp`. Qt swipe model.

## B–G · Earlier fixture scope and outstanding work

This is a partial implementation. The numbered entries correspond to the 24 requested features.

| Area | Implemented | Remaining work |
|---|---|---|
| 1–3 · Window management | Actual signed scroll-strip bounds, adjustable widths, stack grouping, work area gaps, focus scrolling, automatic placement and removal, floating restoration, hybrid rules for About and Control Center, fullscreen and dynamic workspace compaction | Named and per-output spaces, durable per-app rules, always-on-top, full output-edge clipping, explicit crash lifecycle and transient ownership. Window kinds remain singletons. |
| 4–5 · Overview and gestures | Zooming geometry cards over cached wallpaper, focus, close requests, pointer moves, empty workspace, keyboard and wheel alternatives | No client-pixel thumbnails, display picker or contact gestures. PS/2 and current HID pointer dispatch provide no multitouch contacts. |
| 6, 13–14 · Panel and widgets | Floating dock with workspace controls when space permits, bottom alignment, radius and inset, real clock or scheduler and heap card, drag placement, saved settings | One panel and one fixed-size built-in card. No vertical or top placement, hiding, reordering, flexible spacers, multi-panel or third-party widget interface. |
| 7–10 · Materials | Bounded backdrop filtering for dock, switcher, launchpad, Search, context menu, editor, widgets and Control Center including notification history. Four glass levels, rounded hit test, existing shadow and animated focus line. | Box filtering can show blocks. No refraction, general backdrop cache, configurable window radius, continuous accent animation or full client mask. Extremely large panels fall back to opaque. |
| 11 · Motion | Fixed-point velocity-preserving bounds springs, monotonic ticks, interruption, stalled-frame snap, short workspace arrival, overview zoom, retained fades and reduced motion | Close and minimize still instant. No gesture momentum or detailed spring parameter editor. |
| 12, 15, 18 · Personalization | Optional sampled wallpaper accent, manual swatches, live editor, Apply/Cancel, 60-second rollback and five built-in profiles. Existing floating mode remains the initial default. | No perceptual palette or palette interpolation, editable font system, theme exchange, named custom profiles or full color picker. |
| 16–17 · Shortcuts and icons | Fixed keyboard dispatch with three reserved choices for overview. Existing Voryael icon masks and application paths retained. | No general shortcut conflict editor, SVG or PNG pack import/export or icon cache. No new asset decoder is exposed. |
| 19–21 · System interfaces | Existing responsive Settings with Style editor, backend reporting, Control Center quick actions, live glass and Search with ranked app, page, Explorer, URL and checked integer results. | Incremental changes, no wholesale replacement, global file index, history or general expression language. Control Center remains a managed window. |
| 22 · Authentication | Independent wallpaper, centered prompt, time sampled on entry, F2 reveal, modifier filtering and existing credential and owner checks | Typed usernames, no avatar chooser, live clock, parallel sessions or power UI. External scanout blanking, IPC and physical bypass resistance are unverified. |
| 23–24 · Backend and economy | Existing retained scene, row damage, cursor fast path, software composition, optional VirtIO presentation. Economy and safe graphics disable filtering and springs. | No GPU compositor, Ultra, VSync, genuine fractional HiDPI or physical GPU evidence. Integer output scaling repeats pixels. |

### Boundaries and files

- `gui/voryael-ui/src/{layout,style,motion,paint,search,lib,design}.rs` implement the testable layout, preferences, palette, materials and checked calculator.
- `kernel/src/wm.rs` and `kernel/src/wm/{tiling,overview,panel,editor,context,control,monitor,palette,prefs,settings}.rs` connect geometry, user input, saved preferences and scene rendering. `kernel/src/framebuffer.rs` handles signed console positions. `kernel/src/task.rs` dispatches chords and reports samples. `kernel/src/setup.rs` handles installed authentication.
- See [the user guide](desktop_manual.md), [widget and theme contract](desktop-style.md), [graphics notes](wiki/Graphics.md), [key bindings](keybinds.txt), [design language](DESIGN_LANGUAGE.md) and [resolved license declarations](../LICENSES/desktop-review.md). README, STATUS, ROADMAP, ARCHITECTURE, INTERFACES and DECISIONS have development notes.
- No new third-party crate, copied source, driver API, boot argument, tag or release. The source audit did not establish all transitive licenses for unselected candidates. Existing installed kernel dependency declarations were checked with Cargo metadata.

## H · Earlier fixture verification

### Build and media

- `cargo build --workspace --locked` and `cargo test --workspace --locked` passed (69 tests after implementation). Intermediate gates ran `cargo test --locked -p voryael-ui` and kernel builds after each group. The kernel static library has no hosted test harness. `python3 tools/release_metadata.py title` returned Voryael v0.6.0 — Eclipse.
- Linked both kernels with `make -C kernel image-limine LIMINE_IMAGE=... 'CARGO_BUILD_FLAGS=--locked --features installed-system'` and the corresponding `native-run` variant. Existing linker warning about an RWX LOAD segment remains.
- Limine CLI and mtools were absent. For local testing, pycdlib located DISK.IMG in a private copy of the pre-existing installer ISO. PyFatFS replaced SYSTEM.BIN in the ESP at the disk offset plus 69632 sectors and verified the kernel bytes after reopening. The installer kernel, menus, source bundle, Browser and firmware were retained. The separate developer fixture used tools/make_iso.py with the rebuilt live kernel and original live modules. This is not a clean distribution build. Rebuild through build_installer.sh with the complete toolchain before distribution.
- Test images are in `target/visual/` with the original project images left intact. The configured /mnt/data path was absent and its creation returned permission denied. Verified identical copies in `/run/media/nyyx/Data/Voryael-files/All-iso/visual-overhaul/`. Installer and voryael.iso SHA-256 `f5eb1cf9180e7a7fa85facad700bc377800ccee37413d9f1ed5292c9aa8ea43f`. Developer live fixture SHA-256 `0f3c938deed0b14c6db29a46bbc4e72a199a88c6adfc2be6220b8f748a8b9004`.
- After the version update, rebuilt the installed-system kernel as v0.7.0 and replaced `SYSTEM.BIN` in a private copy of the installer ISO. The resulting `voryael-v0.7.0-pulsar-x86_64-installer.iso` and `voryael.iso` have SHA-256 `4b44087572523866c51f99915525a47209893120692ac05c4f52129e48976845`. The original v0.6.0 image is unchanged. QEMU BIOS installation, disk-only boot, authentication, session reset and private-profile checks passed on a disposable disk. This is a versioned development image based on the verified installer media, not a clean release packaging run.
- QEMU BIOS via `tools/test_installer.py` exercise with apps enabled passed on a new 192 MiB virtual disk. Setup remained installer-only. GPT verification, credential hashes, wrong password, owner-only unlock, private files, logout and second account, SDK grants, Code save and Browser welcome checks passed. No physical disk was used. UEFI and physical hardware remain unverified in this pass.
- `python3 tools/test_graphics_stage.py target/visual/*live.iso` passed Intel mismatch handling, virtual fenced 2D and EDID, tiled restoration, two virtual outputs, integer cursor mapping and firmware restore. No render node was present. No claim of accelerated scene rendering.

### Measurements

`cargo run --locked --release -p voryael-ui --example material_bench` uses 200 calls per case against RAM on the build host. Values are p50 / p95 / p99 microseconds, excluding reset, scene traversal and presentation. The host was also running virtual machines.

| Region | Off | Balanced | Strong |
|---|---|---|---|
| Panel 484×64 | 81 / 97 / 125 | 632 / 697 / 725 | 662 / 779 / 1088 |
| Search 516×348 | 357 / 483 / 553 | 3614 / 3892 / 3935 | 3822 / 4098 / 4196 |
| Control 440×462 | 385 / 542 / 625 | 4203 / 4789 / 7034 | 4396 / 4736 / 4964 |

Three pre-existing 3840×2160 u32 surface capacities total 94.92 MiB. This is a capacity calculation, not measured resident memory. Blur scratch is at most 512 KiB per call. Detailed idle and active memory, per-operation launch, movement, resize, workspace latency and hardware presentation metrics remain open. No 60 FPS claim.

Final development live benchmark, `python3 tools/bench_desktop.py target/visual/*live.iso`, measured 0.08 idle and 0.32 pointer-motion vCPU seconds per 3.00 wall seconds, versus 0.04 and 0.18 before. A prior intermediate build gave 0.03 and 0.11. Single short samples under variable host load cannot establish a trend. On the final installed 1024×768 BIOS run, `frames` reported 74 scene samples at 70 / 290 / 290 ms p50 / p95 / p99, 20,962,048 submitted pixels. This mixes idle updates, transitions and overlays in the capture script. The timer has 10 ms resolution. These are emulated CPU render and submission times, not display latency. The 60 FPS target is unverified and the observed timings exceed its frame budget.

### Installed visual verification

`python3 tools/test_visual_overhaul.py DISPOSABLE_TEST_DISK docs/screenshots/visual-overhaul` uses the two accounts created by the installer regression on a QEMU snapshot. The first run exposed Super+Enter advancing the username prompt. Installed authentication now filters Ctrl, Alt and Super chords. On rerun, Escape, Alt+Tab, F1, F3, Super+Tab and Super+Enter left the locked frame unchanged, and the serial log recorded no password prompt. This is a scoped regression test.

- [Desktop and panel](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/desktop.png) · [Floating Settings](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/settings.png) · [Scrollable layout](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/tiling.png) · [Stack](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/stack.png)
- [Hybrid](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/hybrid.png) · [Fullscreen](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/fullscreen.png) · [Workspace](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/workspace.png) · [Overview](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/overview.png)
- [Glass Control Center](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/control.png) · [Search](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/search.png) · [Theme and panel editor](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/editor.png) · [Performance preview](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/performance.png)
- [System widget](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/widgets.png) · [Login](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/login.png) · [Locked](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/locked.png)

Compared with the baseline, the shell retains Meridian, the original glyphs, focus stripe and app identities. The graphite panels, violet active titles and workspace switcher are new. The installed default is 1024×768 while the baseline developer image starts at 1920×1080. The installed system widget capture shows the kernel heap counter. It does not measure total OS memory.

### Additional regression evidence

- `cargo build --locked -p voryael-kernel --features installer-media` and the installed-system variant passed. The ISO fixture retained the original setup binary to preserve its exact appearance.
- `python3 tools/test_servo_desktop.py target/visual/*live.iso` passed guest HTTP, DOM input, tabs, reload, maximize, close, Explorer downloads, history, bookmark persistence, cold Search URL navigation, wheel input and CSS reduced motion. Launchpad to first sampled Browser page took 12.17 s including key injection and QMP sampling during concurrent emulation.
- `python3 tools/test_visual_preferences.py target/visual/*live.iso` passed cancellation without a disk change, saved v6 field checks, pixel comparison of the repositioned panel after reboot and a second rollback. The clock setting was present in the saved bytes.
- [Same-size post-change developer desktop](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/after.png) reached the serial shell marker in 18.64 s versus 15.24 s on the old developer fixture. One process start each, no KVM, no claim of improvement. Guest mode changes produced [1280×720](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/desktop-1280.png), [1920×1080](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/desktop-1920.png) and [2560×1440](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/desktop-2560.png). Default VGA memory rejected 4K.
- Another developer run at 1280×800 cycled column focus and overview four times. Last 128 scene samples gave 60 / 110 / 130 ms. These are aggregate samples including other scene changes. Per-operation attribution is still open.
- Separate [firmware](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/firmware-head.png) and [VirtIO](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/virtio-head.png) captures after `gpu extend` and `gpu 2x` show the 1920×480 logical desktop. Only the common height is used. The lower firmware area is black. Real fractional scaling is absent. Host layout tests cover logical rectangles calculated at 100%, 125%, 150% and 200%.
- With QEMU `-global VGA.vgamem_mb=64`, [3840×2160 desktop](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/desktop-3840.png) and [tiled windows](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/tiling-3840.png) were captured successfully. Glyphs and controls are still fixed in pixels and look small at this size.
- `python3 tools/test_nebula_desktop.py target/visual/*live.iso` first sampled Launchpad during an animation. After a bounded wait for the same glyph masks and closed framebuffer, it passed PS/2, USB chords, menu reversal, interrupted snap, fuzzy file reveal, no matches, mirrored cursor restoration, session confirmation, motion preference persistence, restart and poweroff. Selected result ink expectation now matches #16141F.
- `tools/test_desktop_polish.py` passed in sections. First run passed reset, cancellation, save errors, Monitor sorting and reboot, Explorer shortcuts, focus, dock indicators, date hover and midnight rollover. The notification check needed the new row position at y=561. After disk removal, F5 could still read cached sectors. The final fixture attempts a screenshot write before F5 so the existing cache invalidates on failure. Rerunning view_and_sampling_checks and both EDID configurations passed clipboard, file views, sampling, screenshot pixel comparisons, notification success and failure, directory read failure and refresh labels. Immediate unplug detection on a cache hit remains a limitation.
- New regression tools are `tools/test_visual_overhaul.py` and `tools/test_visual_preferences.py`. The microbenchmark is in `gui/voryael-ui/examples/material_bench.rs`. Final workspace build, tests, installed feature build, image decoding and `git diff --check` passed. No full updater, radio passthrough, USB hotplug, hardware graphics or exhaustive security suite ran.

## Next engineering tasks from the earlier fixture (historical)

1. Profile full-scene traversal and per-frame filter allocations. Cache blurred regions with explicit damage and privacy invalidation. Collect independent movement, resize, animation and presentation measurements on supported hardware.
2. Enforce per-head scene clipping, implement workspace state per head and extend the foreground ABI with isolated window buffers and crash teardown. Keep the installer build separate.
3. Add contact-reporting input and accelerated rendering only after native driver capabilities and recovery paths are verified. Extend accessibility, panel and theme editing and test malformed asset handling before enabling imports.
4. Repeat the BIOS and UEFI install suites against a clean complete distribution build. Verify all connected outputs during lock and recovery. No release has been created.
## Advanced Afterglow — Pulsar working tree

1. [DONE] Audit: installed ISO 5 BIOS snapshot, 1024x768 std VGA, QEMU
   TCG. `target/visual/before/{sheet.png,screens,perf.log,local.tar.gz}`.
   Three seconds per workload: idle/pointer/workspaces/overview used
   0.04/0.13/0.69/0.77 vCPU seconds. Scene p50/95/99 10/20/20 ms (128
   samples, 10 ms ticks), heap 99,964,952 to 102,136,128 bytes. Launcher
   overflows Explorer label; redundant title and card borders; wallpaper
   carries permanent diagnostics. The control capture used the wrong chord;
   use F3. See `LICENSES/desktop-review.md` for upstream comparison.
2. [DONE] `voryael-ui` resolves six palettes, seven optional RGB roles,
   control states, high contrast, placement and motion. The existing raster
   path uses generated DejaVu masks, including a separate clock face. The
   [review](../LICENSES/desktop-review.md) led to a native implementation:
   one input and drawing lifecycle, no color filter over client pixels and
   no new toolkit or imported artwork. See the [design guide](DESIGN_LANGUAGE.md).
3. [PARTIAL] Floating remains the default. Added corner targets, drag
   previews, restore and optional remembered geometry. Launchpad offers
   All, Pinned, Recent, Work and System, with distinct Code and Photos
   marks. Removed permanent wallpaper diagnostics. The dock supports a
   second status bar, four reorderable modules and three desktop widget
   slots. These are bounded built-ins, not arbitrary panel or widget trees.
4. [PARTIAL] Time-based motion profiles and custom timing, lift and easing;
   bounded glass sampling, refraction, shadows and solid fallback. The
   compositor can skip fully covered opaque clients. Overview shows public
   app marks and placement, including directions to off-screen columns.
   The CPU still paints the scene. VirGL can scale the result; neither
   hardware VSync nor a 60 FPS frame budget is established.
5. [PARTIAL] Compact/expanded Control Center, calendar, eight-entry
   notification history, grouping, DND, source switches and dismissal.
   Actions select known destinations. Search ranks real catalog and active
   folder entries. Login and lock render their own wallpaper and clock;
   the credential path remains independent of the window scene. No Wi-Fi
   association, Bluetooth, audio or brightness simulation. A common dialog
   API covering all installed apps and authentication remains open.
6. [PARTIAL] Settings has scoped search and style preview. Explorer can hide
   the sidebar and cancel or retry multi-file transfers between transactions.
   The system shell has four separate tab buffers, drafts and histories.
   Commands still run serially; the installed foreground Terminal is a
   separate client. Browser chrome uses the theme while web content owns
   its colors. Monitor graphs real scheduler and kernel-heap samples with
   mounted storage data. No general process termination or GPU-load meter.
   Disks maps GPT extents read-only; formatting stays in the installer.
7. [PARTIAL] Super+P offers nine pages with timed rollback. ZP8 saves
   personal settings; VT2 shares visual settings without local policy or
   geometry. Four slots and a share file, not unrestricted named libraries.
   VI1 remains compatible. See [controls](desktop_manual.md),
   [on-disk fields](desktop-style.md) and [shell tabs](terminal_manual.md).
   `target/visual/legacy2/` covers a prior VT1 pack, export, shortcut
   conflict and rollback on a private ext4 profile.
8. [DONE] Compared QEMU captures at compact and wide sizes. Fixed truncated
   launcher labels, contrast on Light, switch and preview spacing, and
   unreachable compact Settings actions. `outputs7/primary.png` exposed
   a split clock missed by the old “output has colors” test. Horizontal
   panels and overlays now use the wider logical head. The test checks
   both orders and the clock area on both scanouts. Snapping uses the
   target head. Floating windows can still span the join; the shorter
   shared height leaves unused rows on a taller output. The style editor
   reserves both panel edges when eight rows still fit.
9. [PARTIAL] Build and validation evidence follows. Paths are relative to
   `target/visual/` unless noted. QEMU results are not physical-device
   qualification. No VirtualBox or VMware tools were available.

### Pointer refresh

[DONE] Replaced the 22×28 custom arrow with [Bibata Modern Classic](../LICENSES/Bibata.md)
at 22×22 (44×44 in large setup mode). `kernel/src/ui_art.rs` places the
hotspot at (4, 1) or (8, 2). Both presenters restore the
shadow footprint and clip at the screen edges. [4× QEMU crops](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/cursor-detail.png):
dark desktop, Light desktop, normal setup and large setup. Evidence in
`target/visual/bibata-{desktop,setup}`: overlapping moves, edge clipping,
Light Apply click and setup size toggle back to normal. QEMU booted the
new installer and a disposable enrolled disk with its extracted `system.bin`.
Workspace build and tests passed (101 passed, one ignored). The full install
matrix and timing results below are from before this change.

### Build and test inputs before the pointer refresh

- [DONE] `workspace11.log`, `tests11.log`, `bare-installed11.log` and
  `bare-installer11.log`: locked workspace build and tests (101 passed,
  none failed, one ignored), separate `x86_64-unknown-none` compile checks
  with `ext4-qualification` using the portable SHA-2 and curve backends.
  Limine links still report RWX LOAD segments. `installer11.log` records
  the two-kernel build. The [installer record](filesystem-overhaul-progress.md#advanced-afterglow-installer)
  contains exact locations, sizes and digests.
- [DONE] `build/eleven.img` is a private copy of the enrolled
  `target/oobe/iso5-bios/blank.img` test disk. Its replacement kernel
  compared byte-for-byte equal to `iso11-pair/system.bin`; FAT readback
  matched SHA-256 `4e669a2d03a5d9447924e43ab56d694b3bc10e4637a434f333e68c030727a563`.
  This keeps the original wallpaper, account data and display settings
  constant for comparison. Cold-start persistence tests write to separate
  copies. Fresh installation tests start with empty disks.

### Installed desktop checks

Run `python3 tools/test_pulsar.py DISPOSABLE_ENROLLED_DISK NEW_WORK_DIR FLAG`
with a fresh directory per test. The tests use the accounts and initial
wallpaper, accent and files of the BIOS regression fixture. Flags below
select separate runs. `tools/test_visual_overhaul.py` uses the same inputs
with `--mode 800x600` or `--mode 1920x1080`.

| Result | Evidence | What was verified |
|---|---|---|
| [DONE] | `small11b`, `full11b` | 38 captures each, floating and tiled layout change, lock prompt retained under Escape, Alt+Tab, F1, F3, Super+Tab and Super+Enter. Login precedes the mode change and is 1024×768. |
| [DONE] | `drag11b` / `--drag-order` | Applied a dock swap by dragging, opened Pinned by pointer, launched Explorer with Enter, swapped status modules and cancelled. Reopening by keyboard after another cancelled swap kept the applied order. `drag10` caught the old stale order. |
| [DONE] | `alerts11b` / `--alerts` | Closed a real F10 banner, muted Screenshot alone and verified that both filenames remained in history. Reset alerts restored the next banner. |
| [DONE] | `dialogs11` / manual QMP sequence | Right-click near the bottom-right corner, Up, Enter opened Desktop style. After Escape, Search → Restart → Enter opened confirmation. Enter, Alt+Tab and F3 left it in place. Escape returned to the shell and `version` ran. |
| [DONE] | `finishes11` / `--finishes` | Four distinct dock pixel samples for Frosted, Liquid, Custom and Solid. Cycling back restored the original crop exactly. The crop excludes the clock, which rolled over during `effects11`. |
| [DONE] | `persist11` / `--advanced`, `exchange11` / `--exchange` | Custom RGB, bold face, Liquid Glass, two panels, module swap, DND, two widgets and cold restart. Saving, exporting, changing base, importing, duplicating and applying produced identical VT2 files and matching appearance bytes in ZP8. Checked private ext4 after logout. |
| [DONE] | `legacy11` / `--personalize`, `panel11` / `--panel` | VT1, VT2, VI1, ZP7 persistence, shortcut conflict, rules, rollback, right-edge reveal/hide and storage widget drag. |
| [DONE] | `interactions11b` / `--interactions` | Corner snap, restore, remembered location after reboot, interrupted paste and retry, eight test files checked with debugfs, grouped dismissal and Open, independent shell drafts and histories, tab switch and close. |
| [DONE] | `browser11` / `--browser` | Real HTTP fixture, pointer, DOM keyboard event, tabs, reload, Search and reduced motion. One concurrent Launchpad-to-page sample: 6.55 s. |
| [DONE] | `modes11` / `--modes`, `touch11` / no flag | VGA 1280×720 through 3840×2160, 4K lock and owner recovery; VirtIO contact threshold, workspace navigation, overview, scrolling columns, pinch/spread and locked-input discard. |
| [DONE] | `outputs11b` / `--outputs` | Dock clock pixels on both scanouts in both orders, 2× output revocation on lock, owner recovery, crossing the seam by pointer, snap on the second output, fullscreen and restore. |
| [DONE] | `gpu11` / `--rendernode /dev/dri/renderD128` | 5,120 scaled pixels verified, host render-engine counter 78,375,960 → 102,429,392 ns; overview, VirtIO 2D and firmware fallback. This measures presentation, not GPU rendering of UI controls. |

`interactions10` and `interactions11` compared the file list too early.
The rerun waits for the last row with a deadline, then compares the list
after the notification action and verifies the files offline. The earlier
Browser captures sometimes showed the white surface before the page loaded;
the capture script now waits for the actual start page. The two updated
contact sheets are `small11b.png` and `full11b.png`.

### QEMU screenshot index

All 35 linked captures matched the QEMU originals by SHA-256
(`screenshots11.tsv` lists the paths and hashes). The test
clock starts just before the year boundary. The enrolled desktop uses
Landscape and Mint; the login surface starts from the system defaults.

Compare Launchpad at 1024×768 [before](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-before.png)
and [after](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-after.png). The former
`Explorer - File Mana` caption now fits, Code and Photos have distinct
marks, and diagnostics moved off the wallpaper.

- [Desktop](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-desktop.png) · [Launchpad](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-launchpad.png) · [Reordered pins](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-pinned.png) · [Overview](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-overview.png) · [2× secondary snap](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-snap.png)
- [Empty workspace](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-workspace.png) · [Two panels and widgets](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-custom.png) · [High contrast](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-contrast.png) · [Amber shell with wallpaper mix](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-amber.png)
- [Context menu](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-context.png) · [Search](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-search.png) · [Power confirmation](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-confirm.png) · [NVMe installation review](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-install.png) · [Disk-only first run](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-first-run.png)
- [Compact Control Center](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-compact.png) · [Expanded](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-control.png) · [Calendar](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-calendar.png) · [Banner](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-notification.png) · [Grouped history](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-grouped.png)
- [Settings](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-settings.png) · [Scoped search](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-settings-search.png) · [Style](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-appearance.png) · [Theme editor](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-theme.png) · [Imported theme](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-imported.png) · [Panel editor](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-panel.png) · [Widget](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-widgets.png)
- [Explorer](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-explorer.png) · [Terminal tabs](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-tabs.png) · [Monitor](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-monitor.png) · [Disks](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-disks.png) · [Browser](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-browser.png) · [Login](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-login.png) · [Lock](https://github.com/18zrr/Voryael/blob/v0.7.0/docs/screenshots/visual-overhaul/advanced-locked.png)

### Advanced Afterglow measurements

`tools/test_pulsar.py --performance` and `--latency` ran sequentially
on the 1024×768 single-vCPU TCG fixture, with no simultaneous test VMs
or builds. `perf11.log` and `latency11.log` use the installed kernel
from ISO 11 before the pointer refresh. Compare to `before/perf.log` and `before/latency.log`.

| Metric | Baseline | Updated |
|---|---:|---:|
| Idle / pointer, vCPU seconds per 3 s each | 0.04 / 0.13 | 0.04 / 0.15 |
| Workspaces / overview, same units | 0.69 / 0.77 | 0.71 / 0.69 |
| Scene p50 / p95 / p99, ms | 10 / 20 / 20 | 10 / 20 / 20 |
| Frames / cursor frames | 345 / 184 | 343 / 183 |
| Submitted pixels | 55,716,096 | 58,383,724 |
| Kernel heap bytes before / after | 99,964,952 / 102,136,128 | 99,964,952 / 102,136,128 |
| Move / resize median, ms | 18.2 / 18.3 | 17.8 / 18.0 |
| Workspace / overview median, ms | 49.5 / 60.3 | 49.4 / 49.6 |
| Settings via dock, single sample, ms | 24.8 | 26.2 |

Scene times are a 128-sample ring at 10 ms resolution. QMP measures first
visible change in a crop, not time to finish a transition or scan out.
There were 11 samples per median. Overview ranged from 44.9 to 79.5 ms.
An independent run before the last pin-order change (`perf10.log` and
`latency10.log`) gave 49.3 ms median, 83.8 ms maximum for overview.
The earlier concurrent `perf.log` run's 30 ms p99 and 0.82 s overview cost
did not recur in either isolated run. The updated scene submitted about
4.8% more pixels; there is no general throughput or memory improvement
claim. Heap accounting excludes static console buffers and host memory.

### Remaining visual work

- [PARTIAL] At 4K unscaled controls are small (`modes11/modes-sheet.png`).
  VirtIO 2× scales the finished image. There is no fractional per-display
  rasterization. On a narrow snapped shell the fixed grid can cut off long
  lines; resizing does not reflow scrollback. Keep the 10×20 console-cell
  ABI in mind when adding scalable text.
- [PARTIAL] Extend the two-panel and three-widget model, four theme slots
  and seven-tile icon pack without transferring local policies. There is no
  arbitrary widget host, common application file picker or global permission
  dialog service. Search indexes the current folder rather than the whole disk.
- [PARTIAL] Additional work includes reducing scene damage, profiling at
  higher resolutions and measuring physical scanout latency. Motion and
  glass checks cover selected transitions and materials; they do not
  establish smooth rendering for all applications and display modes.
- [UNTESTED] Physical GPUs, input devices, panels and storage controllers.
  Keep the installer and first-run qualification separate from earlier
  Live image results.
