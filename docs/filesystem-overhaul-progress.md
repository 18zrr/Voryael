# Voryael v0.7.1 — Pulsar: Final ext4 Migration

**2026-12-27 · Published Voryael v0.7.1 — Pulsar release, `overhaul/rebirth`.**
The installed system, accounts, images, Live and Try use native ext4. Boot
media retain ISO9660 and the FAT32 ESP. Source and logs from the
original migration experiment are outside the workspace build and the ISOs.
Historical test results below describe their original binaries.

## Development installer ISO

[DONE] `./build_iso.sh` pairs `installer-media` with `installed-system`.
`build_installer.sh` creates
a six-entry GPT payload, leaves the profile and system locations blank,
and verifies the FAT32 ESP and the partition table. The image is ISO9660
with Limine BIOS and UEFI boot entries. The **installed filesystems** are
formatted by the native installer after target confirmation and readback.

### Pulsar kernel media

[DONE] Both directories contain the following byte-identical images and
`voryael-v0.7.1-pulsar-SHA256SUMS`. The project is `/mnt/Data/Voryael/`;
the archive is `/mnt/Data/Voryael-files/All-iso/` via `VORYAEL_ISO_ARCHIVE_DIR`.
The versioned unsuffixed ISO is the installer alias. The latest `voryael.iso`
is Live in both locations, built last.

#### Release v0.7.1 media (k4k)

[DONE] Both canonical images were rebuilt from the current `k4k` working
tree with the verified cached Browser bundle. `target/p071/k4/final-media-check.log`
records independent byte comparisons, both aliases and manifest verification
in both directories. The SHA-256 of each manifest is
`0205a127a84c81b77fa86d60c11573eab4fa1fe465110c54bc2e029639d6edb6`.
These images are the published v0.7.1 assets.

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `cdb5872e3953562f0a930426a4af3bd60eb3a95710069ae604ea6ac8bf6dc98a` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `1338aeabd916dae403bcc255b128441eb4b53e424a3a6c9e7200795dc45f81ef` |
| `final-pair/kernel.bin` | 21734624 | `e226afd2ce60ce6a2c431105833fd9947465be40f805eaa4dd9e902a865010af` |
| `final-pair/system.bin` | 23493648 | `6985a718b89f83269b8ad39f9617337216eab046a26fe5b1b01c0e2a938456f1` |
| `final-live-pair/kernel.bin` | 10008728 | `7d9b68fe6222167382cd4dbf1b2b53eefeb93a5f060997e09c41f26c39d2f6b9` |
| `final-pair/disk.img` | 201326592 | `d0aaecb352275150c898b092a82ed8061637e17435ce0bacfabc8e2d4be4ce9e` |

[DONE] `final-inspect` verified the installer source archive against the
checkout across 886 entries, including 262 locked crates and 12 Chromium
inputs (3,239 lines), plus the six-partition GPT, 24-file FAT32 ESP,
embedded firmware, artwork and notices. The installer ZIP SHA-256 is
`69efba813d9944aead585e988f671c8442056b99906fa8f6a94caba22a782fd0`.
`final-live-inspect` verified the Live source archive across the same 886
entries and 262 crates; its ZIP SHA-256 is
`181531c488e69b097f873de5cbbac4ae18343dcc4f6994abafbbd1077e4afb1e`.
The Live kernel matches the independently linked
`target/p071/k4/k/native.bin` byte for byte, and the installed kernel
matches `k/system.bin`. Browser, home page, notices, AX211 firmware and all
six wallpapers were compared with their sources. `final-startup` verified
that Terminal starts closed, ignores input until opened from the dock, and
`final-wallpapers` matched all six wallpapers with wraparound to Lone Pine.
[DONE] `final-install-fresh` on the released Installer ISO completed an
offline `--fresh --kvm` installation (114.137 s from confirmation to
success), verified the GPT/ext4 layout with `debugfs`, booted the installed
disk without the ISO, authenticated and checked session reset and private
profiles. [DONE] `final-probes` passed affinity, family, pipes and election
probes at 4, 8 and 32 vCPUs on the released Live kernel. [DONE] The final
locked workspace build and test run passed 286 tests with one ignored FAT
recovery case. [DONE] `final-cross-tick2` passed the installed NVMe
eight-vCPU background gate with `--background --cross-tick`, including one
PIT crossing after five loans, exact stage CPU placement `0xfe` with writer
on CPU 2, foreground idle service zero, jobs, grants, cancellation and
session teardown, with unchanged adjusted frames (489190). [BUG] The first
`final-cross-tick` invocation omitted `--nvme` and attached the NVMe-enrolled
QA disk to IDE; boot stopped at `Installation incomplete`. That failed
receipt is retained; the corrected invocation passed.

#### Previous media: k4j

[DONE] `target/p071/k4/j-media-check.log` records both byte comparisons,
aliases and manifests. The SHA-256 of each manifest is
`e09d823ac173eeba7dc5598a3cc5cc14c384d3318ce52e47e51c83517b298f21`.
The archive and project directory share one host filesystem. These
development images preceded `k4k` and retain the same release identity.

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `61d8e2b997578a0fcab237447b67dafd4a26a23d49c7fedf89c85308d510beee` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `92406fe97eaf8c55f1e792331a39e3214e5d2b9765dff2f264e967059ef0cbf6` |
| `k4j-pair/kernel.bin` | 21734504 | `f78a69bd39b634874f3c8d7eaeef132f797a076a557b60ea5397ace138d9fac1` |
| `k4j-pair/system.bin` | 23488800 | `0423ed50d0673a383216c9801a8690edbd9f80abd33f8e01d504f507d05eea18` |
| `k4j-pair/live.bin` | 9994120 | `14d1402cdea746ad3819c4c090f097ec4313d4f19c1e00b6b178a826a15a27e8` |
| `k4j-pair/disk.img` | 201326592 | `8c36d406e035b07b70fb699aa0ae10425c4c1f791c281c0e3bd40e878cacab4f` |

`j-stage` verified the six-partition GPT and clean 24-file FAT32 ESP.
`j-pair-test` matched the independently linked Live and installed kernels,
all 885 source entries including 262 locked crates, and both disposable
test disks. Only eight FAT timestamp bytes differed per staged disk
(creation and write times of `SYSTEM  BIN` and `LIMINE~1CON`).
`j-frozen` checked 723 files in `target/p071/k4/k4j.tar` (SHA-256
`edd679b48afe3338616c74eac89e5025503564cd795300e124a94935e53c2d47`).

[DONE] `j-checked-disk-inputs` verified 88 KVM and TCG boots, 34 stopped
ext4 volumes and 56 frame recoveries, including 34 paging and error cases.
`j-verify-residency` checked the content of six test ISOs and the guest
transcripts. In both paged guests 32 touched pages became 16 resident
pages after evicting 16. The untouched neighbour remained ineligible.

[DONE] `j-install-verification` checked seven fresh BIOS/UEFI installs
on disposable ATA, AHCI and NVMe images, including 42 stopped volumes
and 81 screenshots. `j-verified-recovery` verified rejection of one
corrupt media byte without target changes, nonblank checks, cancellation,
retry and recovery under KVM and TCG. PCI replay checked 22 boots, 148
states, 100 snapshots, 2,274 tables and 66,096 translation entries.
The external filesystem and interchange runs covered FAT32, NTFS and ext4.

[DONE] `j-checked-ovmf-r3` checked 13 UEFI boots against the actual FAT
chains and block traces. `SYSTEM.BIN` starts 14 sectors into a 64-sector
window and occupies 45,877 sectors. It contains 716 full windows and the
Browser contains 2,533. Each boot recorded 3,488 reads of 64 sectors,
3,710 total reads on NVMe or 3,712 on ATA/AHCI, and 115,106,304 bytes
read. The NVMe trace had 4,761 request/completion pairs. The first audit
assumed an earlier file boundary; the second assumed six absent guards
regardless of CPU count. Both failures are retained. The final audit
checks `4 + 2 × CPUs` guards, per-CPU IDTs and the worker stack mappings.
These results cover QEMU and OVMF only.

#### Historical k4i media

[DONE] `target/p071/k4/i-media-check.log` records a full byte comparison
of each ISO between the two directories, checks both aliases and verifies
both copies of the manifest (SHA-256
`8324d602cb489db681e56cd66fe718ad7a746ea9bd0aa3ad4fc0c1086a591365`).
Both directories are on one host filesystem. This development build
replaces the affected `k4h` images. Earlier tables describe historical
bytes.

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `16d6ee2826178f625b05dd1642c03e7f52bb7a6e8938183a78e9b12ec98bcdd7` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `e73a997eafdb95aa2ddc6f06c2613a441ba1acd6968943ef681c49d7e0e035c0` |
| `k4i-pair/kernel.bin` | 21734416 | `61a9bc6116923436a50b5c53a3839552c61d0813773ecfe2562f533036ccacb8` |
| `k4i-pair/system.bin` | 23484208 | `3e25bd96b58c61acc25841a8ae898e4084c6c4fa4df139df98e486be29ace580` |
| `k4i-pair/live.bin` | 9989528 | `0d70e66b38b616876cb08036d3ea0b0e49ddf4868b1d3a4175fd79fa0933c619` |
| `k4i-pair/disk.img` | 201326592 | `a2b98892ce031819e706d1f6e43fe305d3eeed88319bedfe259e89a1492524da` |

`i-stage` checked the six-partition GPT and clean 24-file FAT32 ESP.
`i-pair-test` matched the independently linked Live and installed kernels.
Each separately staged ATA and NVMe **test disk** differed in eight
timestamp bytes: offsets 14–15 and 22–23 in each of `SYSTEM  BIN` and
`LIMINE~1CON`. Both source archives matched all 884 entries, including
262 locked crates. `i-frozen` verified the 722 files in
`target/p071/k4/k4i.tar` (SHA-256
`771532b96a897b4dcabae5154981254a00a9502ce9f2e92411961e2efe3427e8`).

[DONE] `i-checked-disk-inputs` verified 88 guest boots and 34 stopped
ext4 volumes, including 34 paging and error-path boots. See the
[three-kernel comparison](overhaul-progress.md#paging-correction-on-k4i).
The earlier `i-paging-audit` requested a Live extraction before packaging;
`i-paging-audit-r2` used the independent link subsequently matched to Live.

[DONE] `i-install-verification` checked seven fresh installations:
BIOS ATA and AHCI under KVM, BIOS NVMe under TCG, UEFI ATA under TCG,
UEFI AHCI under KVM and UEFI NVMe under both accelerators. It verified
42 stopped volumes and 81 screenshots in 152 files (manifest SHA-256
`79cf067ff7659164717f1cea77ff7d99f27fcb7a0ccf590a484a8a604fa096b2`).
The [low-memory login tests](visual-overhaul-progress.md#installed-desktop-and-live-k4i)
used separate snapshots of previously enrolled disks.

#### Intermediate k4h media

[BUG] The `k4h` media include the native wait correction and a regression
in page-out eligibility with an active swap pager. `h-media-check` verified
both copies and aliases, with manifest SHA-256
`3939e41ab5db4e5a414f750947dce7601dab31efd2d89b8b897abfd7b90a282c`.
The 884-entry source ZIPs matched the independently staged sources.
`h-pair-test` found exactly eight FAT timestamp differences per test
disk and no other differences. `h-frozen` archived 722 working files in
`target/p071/k4/k4h.tar` (SHA-256
`88301f2c3c6b6d221584afba9921ecf6faaac5c81e0c195477c0654bc53740dc`).

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `ae39fb54ae3a002e3b575a87b3c48633b1a4839ad52e63ad73664a16a90f4317` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `ee02ba2e386e06ad5f24847474b26ffb335d0496f411eacb501ee2e854e2a2bd` |
| `k4h-pair/kernel.bin` | 21734416 | `b558b4852cbcd393d83f650c51d82389da25d5a653141634f8d633966f331e69` |
| `k4h-pair/system.bin` | 23484208 | `e2b18da03064dbec325735e5bb7aa53b69ffbb79527be694a4cda8673f187f02` |
| `k4h-pair/live.bin` | 9989528 | `b9792d18bc0bdb025cc7d7feb169dc991253688e0d551968f14fb633f2f27bed` |

#### Earlier k4g media

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `25f3e662d78c365db243e361dd538af0f05970633577f65f62c34537b14cc21f` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `f4e8ce5d74a1db99a16f59ef8a0763198f7d634413c1f5623f3f83709c879fd9` |

[DONE] `target/p071/k4/g-media-check.log` verified `k4g` in both locations,
including the aliases and both manifests (SHA-256
`3ca67f2900b6a96312f33cd24055948997a018f402607055c63370b124172ed4`).
The directories share a host filesystem. All three kernel payloads are
ET_DYN with four W^X segments.

| Extracted payload in `target/p071/k2/tests/k4g-pair/` | Bytes | SHA-256 |
|---|---:|---|
| `kernel.bin` (installer) | 21734416 | `fdc24b27c994d15ffe08166bf7a4603c456921f233215a77a22c14868f4ca6a7` |
| `system.bin` (installed) | 23475744 | `93751b1751aebf19aa889350f87db9372633c83738a839b6bd4c2860f234a885` |
| `live.bin` | 9981056 | `2e51eda60d557c14dc5012c075fbff9a66a985ded3279bdd1d5b60c263374071` |
| `disk.img` | 201326592 | `172b263d20950ac6e7254cc4150c1d8b4b8f44b11a210c85ea38dc7df47a9d0a` |

[DONE] `g-stage.log` verified six GPT entries and a clean FAT32 ESP with
24 files. `g-pair-test.log` matched both independent kernel links. Only
creation and modification timestamps differed on the independent test
disks: eight bytes each in the two short FAT entries named below. The
installer and Live source ZIPs contained identical bytes for all 883
entries, including 262 crates. Their respective SHA-256 values were
`6208a0c1ff0be5ce1238d5f83906acdc02f2b239655427768140b0bf374576e5`
and `b424e0d8b063fbf6cb6eec132720c87a01b27798e18939fcf86534bcfe1658fa`.

[BUG] The `k4g` native wait probe reproduced a wake after an already
expired deadline. Retain its results separately from subsequent builds.

[DONE] `g-checked-install` verified seven fresh installations on disposable
ATA, AHCI and NVMe images under BIOS and UEFI, including 42 stopped volumes
and 81 screenshots. `g-verified-recovery` verified one-byte media damage,
unchanged targets, cancellation, retry and recovery. The offline source
rebuild and Linux ext4 interchange passed. Both transports passed the
receipt tests, including eight damaged or missing receipt cases. The
standalone disk audit covered 88 boots and 34 stopped ext4 volumes.

#### Earlier k4e media

| Earlier image | Bytes | SHA-256 |
|---|---:|---|
| Installer | 268435456 | `e786ec842a57e8678513eb233fdca1fd93d2e64ae645e632475d17ed2e1dae89` |
| Live | 134217728 | `e514a355caea184703a1d1eba5370df0a1dfc54cfe62f75deb58fb149f17e64a` |

[DONE] `target/p071/k4/e-media-check.log` compares the `k4e` images,
aliases and manifests in both directories on the same host filesystem.
SHA-256 of both manifests:
`74fbc7d26acbac29547529db06cc98642bbe4db77c8581cd861f81e942a9709a`.
No Git release was created.

| Extracted payload in `target/p071/k2/tests/k4e-pair/` | Bytes | SHA-256 |
|---|---:|---|
| `kernel.bin` (installer) | 21734400 | `e559406805a2cfc3a0482ecf0957e4decdcd02f4303927144212ae7428bc541a` |
| `system.bin` (installed) | 23453384 | `67a273a34148565313340ca6ff0e02f2b6856cea494ada98046760a128293999` |
| `live.bin` | 9962592 | `9588a93888efaa6fdcee4ccaf93611a459ce73f2ae421625d0e265fdccaee8bb` |
| `disk.img` | 201326592 | `dfa27170911f5edd94b96b0da7de5326426333e9fc7316fdcf75145a4f0c5543` |

[DONE] `e-stage.log` records the six-partition GPT and clean 24-file FAT32
ESP. All three kernel payloads use ET_DYN with four W^X segments.
The installed system has 1,711,928 bytes of update headroom.
The two source ZIPs and the independently built bundle have the same
876 entries, including 262 locked crates. Installer ZIP SHA-256:
`6f6f09a9695d5438aa37bed917fbbfb399d0ed853b5f3edefe52be7c41fa0c1a`.
Live ZIP: `7289c18a03154c21c48f5baa992bea358c32f954b68d65582dac6d6698e697c1`.

[DONE] `e-pair-test-r2.log` verified both separate kernel links and
compared the independently staged ATA and NVMe fixtures to the versions
in `target/p071/k2/build/k4e-installed/`. Each disk differed in eight
bytes: FAT creation and modification times at offsets 14–15 and 22–23
within the short entries for `system.bin` and `limine.conf`. The verifier
walked the root FAT chain, compared both files and checked every other
byte, including all profile data. Its first pass selected both `LIMINE~1.SYS`
and `LIMINE~1.CON` by prefix; the second selected the exact short names.
This timestamp exception applies only to the independently staged fixtures.
The ISO copies and aliases must match byte for byte.

#### Installation checks on k4e

[DONE] `target/p071/k4/e-checked-install.log` verified seven fresh
installations on disposable disks: BIOS ATA and AHCI under KVM, BIOS
NVMe under TCG, UEFI ATA under TCG, UEFI AHCI under KVM and UEFI NVMe
on both accelerators. The verification covered 42 stopped volumes,
81 screenshots, the GPTs and the original installed kernel. These tests
used the process-local QEMU [event monitor control](wiki/Troubleshooting.md#cold-ovmf-diagnostics).

[DONE] `e-offline-qa` extracted the installer sources, checked 876 entries
and built `native-run`, `installer-media`, `installed-system` and the
interchange probe using the local crate cache and staged app archive.
The separate probe read and wrote the 16 MiB ATA and 32/64 MiB NVMe
fixtures. `e-epoll-records` verified four ATA/NVMe receipt configurations
and eight damaged-record cases. Both NVMe traces recorded 17 receipt
pairs, each read with one submission doorbell. The damaged cases checked
torn publication, an older valid copy, a newer valid copy and loss of
both copies on each bus.

[DONE] `e-verified-recovery` verified 76 files across KVM and TCG.
One-byte corruption was refused with an unchanged target. Installation
checks also covered a nonblank target, cancellation, retry after interrupted
copy and interrupted publication. `e-ext4-exchange` checked Linux reads,
writes, wrapped JBD2 replay and clean unmount on 16/32/64 MiB fixtures.
Voryael verified each export over both ATA and NVMe, including rejected
selectors, a dirty remount, UID/GID, mode, contents and a clean detach.
The independent guest and `e2fsck` were verification tools. Voryael
itself used native ext4/JBD2 throughout.

[DONE] `e-peripherals-followup` covered writable FAT32, malformed metadata,
read-only NTFS and ext4, dirty and hibernated media refusal, cold USB
remount and protection of the local system disk. No physical device was
used as a test target.

#### Installed storage measurements on k4e

Seven alternating KVM pairs at each CPU count, using disposable copies
of the same enrolled profile. Median command times in milliseconds,
post-ext4 reference → `k4e`:

| Controller | vCPUs | Durable `put` | Cached `cat` | Writes per `put` |
|---|---:|---:|---:|---:|
| ATA | 1 | 102.844 → 93.527 | 1.010 → 0.976 | 112 → 10 |
| ATA | 4 | 94.221 → 85.259 | 0.746 → 0.767 | 112 → 10 |
| NVMe | 1 | 50.737 → 45.661 | 2.368 → 2.354 | 14 → 10 |
| NVMe | 4 | 46.236 → 44.555 | 1.975 → 2.173 | 14 → 10 |

`e-checked-ata` and `e-checked-nvme` each checked 28 transcripts and
28 stopped ext4 volumes. Writes preserved 57,344 bytes and five flushes
per replacement. NVMe flush counts come from the controller trace. The
four-vCPU cached reads grew slower on both buses, with no block reads
in the measured intervals. Host scheduling and terminal response are
included. These measurements cannot establish physical durability.

The separate lower-contention profile test on `k4e` improved stat,
byte, block and EOF reads in all seven pairs. Durable write median
increased from 134,554,624 to 135,826,054 TSC, with three improved
pairs. Writes fell from 97 to 71 for the same 394,240 bytes and 42
flushes. The seven-run flush totals were about 269–276 ms. Keep these
profile timings separate from the installed `put` measurement.

#### Cold firmware boots on k4e

[DONE] `e-checked-ovmf` checked 13 actively observed disk-only UEFI
boots. The 110-file audit located 714 complete aligned 32 KiB windows
inside `system.bin` and 2,534 inside `browser.elf` on each disk. A
redundant second invocation encountered the existing proof file; the
separate `e-ovmf-extents-verified.json` matched `e-ovmf-verified.json`
byte for byte. KVM timing in seconds:

| Bus | Boots | Start to first kernel banner | Banner to login |
|---|---:|---:|---:|
| ATA | 2 | 51.1498–53.0578 | 0.3867–0.4026 |
| AHCI | 2 | 4.5542–6.2411 | 0.2565–0.3166 |
| NVMe | 6 | 3.8497–4.2375 | 0.2416–0.3919 |

The other three TCG boots reached the banner at 53.3883, 12.4058
and 6.8331 s respectively. On KVM ATA the bootloader's Browser reads
alone occupied approximately 34.04–34.47 s. See the [earlier host
diagnosis](overhaul-progress.md#separating-firmware-delays-from-kernel-startup)
and the separate [BIOS restart case](visual-overhaul-progress.md#dock-restart-on-k4e).

#### Historical local media

These are the superseded `k4b` development hashes:

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `16fa2d5e8af4f56c17f62c970d330d76f2c2ff320fcd187bd9c9ac4c3348b156` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `59b793896784bc17f69c4d08f9bf98c6c0e5e9a87f905599d7275b73ca0af284` |

[DONE] `target/p071/k4/b-media-check.log` compares the `k4b` images,
aliases and manifests. Both manifest copies have SHA-256
`ae4969ba78be791d8d9d2dec7ee81737c48d13481a4c5dfa153b676d1610bfe7`.
Both directories are on one host filesystem. This is a local development
build; no release was published.

| Extracted payload in `target/p071/k2/tests/k4b-pair/` | Bytes | SHA-256 |
|---|---:|---|
| `kernel.bin` (installer) | 21734400 | `d855de2600a1fd940f7c0e434daae778e926878ddc5f2e7591f611863bfd166a` |
| `system.bin` (installed) | 23449256 | `0190dcf008921d32592c8ebf3768c77122176314865d79fdd6ccc006130546b6` |
| `live.bin` | 9958496 | `f2b16513ba5b0aa82b2dfc02f168a65cd41767c46b9a071319cf67d07d3101d2` |
| `disk.img` | 201326592 | `4de8dd90204bc68bf974d8fde2853e509eb8ac3ee89fdaabaf65cf293aed88f1` |

[DONE] `k4b-inspect.log` verified the six-partition GPT and 24-file FAT32
ESP. All three kernel payloads use ET_DYN with four W^X segments. The
installed binary leaves 1,716,056 bytes below the signed update limit.
The installed and Live kernels match the separate release links. The
two ZIPs contain identical files across 876 entries including 262 locked
crates. Installer ZIP SHA-256:
`9623e4362a57a618fad85538e14dd34494974cac76bdbeed97a017434b6ddcbd`.
Live ZIP: `2124f782969f3a36849ad54499110c627fb017ef727420832f000286182c06af`.

[BUG] The intervening `k4a` development images passed package checks,
then failed the [crash trace test](overhaul-progress.md#build-and-crash-regression-on-k4b).
Their installer and Live SHA-256 values were respectively
`bc27b6e07a36ac87f39fb44f0985b1a673b246fd09cd9f897bfdd4008d4668f2`
and `9f9f8bb76e8560d1371b88c938fc44d65754d453e65591c6a746dde0d25f5efd`.
`k4b` replaced both canonical development files after staging. The
following table identifies the older `k3z` images for the historical
installation and performance results below.

| Historical file | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `8ecf4935a2dbd0b04e0bdfdd40f19b5838644431887d88b7efc33014c449d5c3` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `6544bbf4475a631ed18a94ea9ca2b46e8b85bf909dd6f1502800f9ce737bf6fa` |

[DONE] `target/p071/k3/z-media-check.log` records independent comparisons
of copies, aliases and manifests for `k3z`. The two manifests have SHA-256
`b53f9660aa6811ae18d39c0c5d9a675661675cc33a9e85ed4def76d1f6196945`.
The directories share a host filesystem. Published images are unchanged.

| Extracted payload in `target/p071/k2/tests/k3z-pair/` | Bytes | SHA-256 |
|---|---:|---|
| `kernel.bin` (installer) | 21725672 | `5b12f0a300243a0a9c5b4b34fe638abac0fc1b34cd90e3b137c52dbd0ef36314` |
| `system.bin` (installed) | 23422760 | `167992dec21d0f937bf6a36cf0b1512da1ab7299d75b19082aac0e5c97d812de` |
| `live.bin` | 9951744 | `28809d2af379841e70ac6a25c810ebc9c43b6df9ef402e3c500ce77ba53ee00c` |
| `disk.img` | 201326592 | `9dbebb2dc6b4f1cb0c830c0f0fe3ed12e4d707eed2221fd7db9c0678c7d313dc` |

[DONE] `k3z-inspect.log` verified the six-partition GPT and 24-file FAT32
ESP. All three kernel payloads are ET_DYN with four W^X segments. The
installed binary leaves 1,742,552 bytes below the signed update limit.
The source ZIPs have identical contents across 870 entries, including
262 locked crates. Installer ZIP SHA-256:
`9723dfc182bb4581155809548f14e31b2242e737c91d44cb7ed24f76e2044cb2`.
Live ZIP: `37a29a3c57b875642c732d966088ad9b95c16935ab1f4e184120570b39a51af9`.
`z-staged-compare.log` finds only creation and write timestamp differences
in two FAT directory sectors on each of the preliminary and final fixtures.
`z-replay-receipts` verified four ATA/NVMe configurations and eight
damaged-receipt boots. Both NVMe traces showed one submission doorbell for
each of 17 pairs of nonadjacent receipt sectors.

#### Installation checks on k3z

[DONE] `z-verified-install.log` checked seven new disposable disks, 42
stopped volumes (`e2fsck -fn`), ownership and mode 0700, both menu entries,
the exact installed kernel and 81 screenshots. The additional frame
relative to `k3y` is the completed KVM/UEFI NVMe safe-graphics boot.
The 152-entry index `target/p071/k2/tests/k3z-installed-verified.json`
has SHA-256 `b7805d744ec20f104541d7698d47041538dfa44e13314d350eb161166310ada8`.
These are single observations under concurrent host load, from confirmation
to completion. NVMe used a manual 32 MiB second profile and `FRESH`;
the others used `ERASE`. Use `FRESH` only on a known blank disk.

| Controller | Firmware | Accelerator | vCPUs | Target MiB | Seconds |
|---|---|---|---:|---:|---:|
| ATA | BIOS | KVM | 1 | 192 | 132.717 |
| ATA | UEFI | TCG | 1 | 192 | 35.442 |
| ICH9 AHCI | BIOS | KVM | 4 | 192 | 28.085 |
| ICH9 AHCI | UEFI | KVM | 4 | 192 | 48.268 |
| NVMe | BIOS | TCG | 4 | 256 | 14.556 |
| NVMe | UEFI | KVM | 4 | 256 | 3.278 |
| NVMe | UEFI | TCG | 4 | 256 | 19.837 |

[DONE] `z-checked-recovery` and `z-shipping-recovery` checked both
accelerators. Cases included one changed byte on the medium, an unchanged
target after refusal, nonblank checks, cancellation, copy retry, interrupted
enrollment, torn publication, unbound records and changed plans. The two
audits cover 26 and 76 files with some overlap. The signed update replay
uses test keys. It checked the two sets on ext4, unused raw payload banks,
interrupted writes, epoch and sequence checks, account isolation and a
rollback restoring the exact packaged `system.bin` (`z-update-traces`).

[DONE] `z-offline-qa` extracted 870 entries and rebuilt `ext4-probe`,
`native-run`, `installer-media` and `installed-system` offline with the
cached dependencies and apps. `z-interop-r2` checked 16, 32 and 64 MiB
exports from three installations. A separate Linux guest read the original
file, wrote `fromlinux` and replayed a wrapped native JBD2 transaction
at each size. The native probe read each result on ATA and NVMe, wrote
`persisted`, recovered a dirty remount and detached cleanly. The 28
negative selector tests kept the export unchanged. Checks included
`e2fsck -fn`, bytes, UID, GID and mode. The 97-file index is
`target/p071/k3/z-exchange-r2-verified.json` (SHA-256
`231eafa24e72957e09155732e1eb490d01dc525eae1354d73ab4c2cd35179b21`).
The 32 MiB case used a fresh installation. The original boot failure
and disk are preserved separately below.

#### Cold firmware boots on k3z

[DONE] `z-verified-ovmf` checked 13 actively monitored disk-only boots
with independent kernel and direct-map layouts, fresh variable stores and
unchanged base images. KVM times to the kernel banner were 45.657–47.532 s
on ATA, 4.273–4.736 s on ICH9 AHCI and 3.468–4.196 s on NVMe. The next
0.147–0.259 s took the guest to login. ATA spent about 29.71–30.50 s
reading the Browser extent before entry (2,533 contiguous 64-sector reads).
The installed workload reads 115,106,304 bytes in total. NVMe issued and
completed 4,761 requests. The [earlier compression test](../DECISIONS.md#voryael-v071--pulsar-file-selection-and-installed-launches)
failed on a supported small BIOS guest, so the ELF remains uncompressed.

[BUG] The initial manual 256 MiB NVMe interchange installation passed
GPT verification, then OVMF reported `No bootable option or device was
found` before the kernel banner. `z-exchange/manual/blank.img` has SHA-256
`1f6ad0720ad2f212a1ade624c48fbf07694dd3b9439a8f00c5b69fa9d46540c9`.
The installed kernel and menu matched their original bytes. Opening QMP
can change event processing. `tools/test_ovmf_boot.py` therefore freezes
serial output, elapsed time and the trace length before connecting. It
uses temporary overlays and checks the stopped disk hash after each boot.
The [diagnostic procedure](wiki/Troubleshooting.md#cold-ovmf-diagnostics)
describes the optional host control.

The following are **paired KVM observations on this host** with QEMU
11.2.0. Success means reaching the specified marker within the original
observation window. The control requested QEMU's fallback fd monitor for
one process at a time. Traces showed three io_uring descriptors in the
default process and three epoll descriptors in the control. The groups
used different host affinities and observation windows. The totals do
not estimate the failure probability of a particular machine.

| Disk or standalone program | Goal | Seconds allowed | Default | Control |
|---|---|---:|---:|---:|
| Historical `k3y`, ATA and NVMe | Login | 70 | 4/4 | 4/4 |
| `k3z` ATA | Login | 70 | 4/4 | 4/4 |
| `k3z` AHCI | Login | 70 | 3/4 | 4/4 |
| `k3z` NVMe | Login | 70 | 1/4 | 4/4 |
| `k3z` NVMe repeat | Login | 40 | 2/4 | 4/4 |
| Original unenrolled disk | Setup | 22 | 3/6 | 6/6 |
| Same disk, new observer | Setup | 40 | 3/4 | 4/4 |
| EFI checksum, single ESP and six-partition GPT | Checksum | 12 | 20/20 | 20/20 |
| EFI Block I/O, six-partition GPT | 3,500 reads | 12 | 5/10 | 10/10 |
| Same standalone read program | 3,500 reads | 40 | 6/8 | 8/8 |

All 17 missed goals preceded kernel or standalone program entry. Each
had a pending eventfd and unchanged main-thread scheduling counters
for at least 10.5 s across consecutive samples. The observed submission
and completion ring heads matched their tails. Several successful boots
also had long pauses. The standalone six-partition disk had the same
partition types, offsets and lengths as the failed install, entirely
zero non-ESP partitions and no Limine or Voryael payload. Two 40-second
trials produced the same OVMF `Not Found` error after the same first 69
disk reads (147,456 bytes). The five shorter misses are timeouts, without
a discovery verdict. The initial read driver also detected a change to
the host observer at its final input check; `ovmf_observer_v1.py` preserves
the exact earlier hash. The 40-second replay used stable inputs.

`z-quiet-first-audit.log` independently reconciles all 136 records and
40 older IRQ, clock and fd-monitor observations. The 1,327-file index
`z-firmware-controls-verified.json` hashes to
`6fe02dc4ebc607dcb1d4ff2ff7019706c24da3bc7180874169732a4cb4813000`.
The reproduction establishes a pre-entry failure independent of the OS
payload. The owner of the pending event and the precise host or firmware
defect remain unknown. No host configuration or production boot policy
was changed. Physical firmware and controller durability are [UNTESTED].

#### Previous images: k3y

These are historical hashes for the preceding local build.

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `f803936c62658c19ed155bde76c9899b17958d13119e3fa36a74ee16c2292b09` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `514a4e3a8b764be8772e6d8e992f511a4f6c828b8de662d2ae2d24f9088bd4fa` |

[DONE] `target/p071/k3/y-media-check.log` records independent byte
comparisons, aliases and `sha256sum -c` for `k3y`. Each manifest hashes to
`86dba4701ddf2efedca4c0251dc58ba4c7efff02ab398046500751588026090d`.
Both paths use the same host filesystem. This is local development media;
the published v0.7.0 release is unchanged.

| Extracted payload in `target/p071/k2/tests/k3y-pair/` | Bytes | SHA-256 |
|---|---:|---|
| `kernel.bin` (installer) | 21725672 | `7a96ec0849682ea57094c237e13f1e2bd71836305cd0f4a5707707445a09266c` |
| `system.bin` (installed) | 23399440 | `4c689f26c67cf65991bff844bca6e66059df4f2ed1457a008ef647cb8caa1d33` |
| `live.bin` | 9914912 | `9f8eee5b8d92cfc376c80da756c8de2b91b710516729dbb8194b27ae8859d576` |
| `disk.img` | 201326592 | `1ebb15a096d9cdc36c7132a7bf7034047bf4d98b6e4bda2ccfbef70b42260401` |

[DONE] `k3y-inspect.log` checked the GPT, six partitions, empty slots
and 24-file FAT32 ESP. Each kernel is ET_DYN with four W^X segments.
The [tested kernels](overhaul-progress.md#previous-checkpoint-k3y)
match `live.bin` and `system.bin`. The two source ZIPs match entry by
entry across 867 files, including 262 locked crates. Installer ZIP:
`c3f266915805640ba352edd8ef20c11da9a3953d7b15861d8b145f808b46dade`.
Live ZIP: `52bd02a20afa345a90998d80f5faf0dc5a197bb89258f5ae5e79867dde85a0ab`.
The enrolled comparison fixtures prepared before packaging differ from
the ones staged from the Installer only in FAT directory timestamps.
`y-staged-compare.log` identifies both sectors per disk and the matching
system, Browser and menu contents.

#### Previous images: k3w

These hashes identify the checkpoint before the profile and package
selection changes. Its verification records refer to the original bytes.

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `b6b8b10daa8c589f87de2f3a002b12c48c01a50548ebdabff54b1a1aedf6cbb3` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `e12e920e951d1dc0710222cf82ad9339d65ff7bd15a7fb32b858fc945e3b7edf` |

[DONE] `target/p071/k3/w-media-check.log` records both SHA-256 checks,
byte comparisons, aliases and manifests. The SHA-256 of each checksum
list is `a802a69a2f2898fa84ba73d811232fd133656365da12a547bbfc84f3776dcf06`.
The existing archive override uses uppercase `Data`; both directories
are on the same host filesystem. The images are local development builds.

| Extracted payload in `target/p071/k2/tests/k3w-pair/` | Bytes | SHA-256 |
|---|---:|---|
| `kernel.bin` (installer) | 21720448 | `552c1bb899e303e8d802452d265cfdf83fb34790c31e49daf1778701e65ab014` |
| `system.bin` (installed) | 23398368 | `204376207a268d4598f44738b6028f09c271ff69cc3863c06cac631e6e4c0c35` |
| `live.bin` | 9905792 | `7ef4f56361e3f2aa30aa8f1449ef8559b1efc58c263d6ba9b25f45090d7d4014` |
| `disk.img` | 201326592 | `fc7945b68e42f4d3ba63d529fcc44d8b144c7b33b8a964275c47d35b5e0e9149` |

[DONE] `k3w-inspect.log` checked the six-partition GPT, blank slots
and 24-file FAT32 ESP. Each kernel is ET_DYN with four W^X segments.
The Live kernel matches the [tested image](overhaul-progress.md#kernel-and-concurrency-verification).
The two ZIPs have identical contents across 866 entries, including 262
crates matched to `Cargo.lock`. The installer source ZIP SHA-256 is
`f4d660551c56b27610c4301d9c43ed16fe71d918c900d61c9d988615fcb2746e`;
the Live ZIP is `75fbb81ad455b7343b7be403b7dca18a50d64e7f4f6b24024da8639e4ffb72b7`.
Browser, home page, notices, account notices and AX211 firmware were
compared with their shipped counterparts. `w-offline-qa.log` records
the four extracted `x86_64-unknown-none` feature builds and subsequent
interchange checks. `w-offline-stable.log` compiled all four, but the
test environment lacked `mcopy` on `PATH`. The successful builds used the
1.100.1 compiler and matching sysroot, cached dependencies, staged app tar
and the deployment disk hash. System Rust 1.101.0 rejected that sysroot.

[DONE] `k3w-corrupt` refused a damaged ESP payload without modifying
the target. `k3w-fresh` verified backup-area detection, full scan, cancel,
identity and policy changes, a successful retry and an untouched free
sector. `w-run-persistence` covers RAM fallback, conflicting profiles,
protected media, cold USB persistence, replacement through root and hub
ports and unchanged local disks. `w-run-external` covers FAT32 mutation
and recovery, malformed media, NTFS and ext4 read-only access and denials.

#### Previous images: s0z

The following checksums describe the earlier images before replacement.

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `f09783513aa039a08b2290a35c4023c09d4c7d4e2190393ec883e044aa98f03a` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `893090838ed4e6e174fe91577d60ac45d91de8b390d2f6bf92fafbc4690e0737` |

[DONE] `target/p071/k2/tests/s0z-pair-check.log` records independent byte
comparisons, alias checks and `sha256sum -c` in both locations. Manifest
SHA-256: `98f41e8a963ef5682a406b8b617d82bbc336fd9ed4fc9d4fe5c99530d19b8223`.
`s0z-manifest-recheck.log` repeated the comparisons against that
workspace and both archived copies after qualification.
The lowercase default `/mnt/data` was unavailable. The configured archive
is a second directory on the same host filesystem. This is local development
media. Published releases remain unchanged.

| Extracted payload in `target/p071/k2/tests/s0z-pair/` | Bytes | SHA-256 |
|---|---:|---|
| `kernel.bin` (installer) | 21288016 | `bf9c2c2cea79334db1abf05d0ff633ef1ca4c2ee6e78ea17e64785e37f887540` |
| `system.bin` (installed) | 22895560 | `6d4f52f21a945a5e4cb76d736d41d0435060605028a38d4075487fb8c9f40a53` |
| `live.bin` | 9498896 | `c237ae5f153e8f6f83d9536180a090bc18747e68411858bec58220ba1c93b6ff` |
| `disk.img` | 201326592 | `a5c9bbfd52f06731dc7a49010680025ef676c9b0bcc87a79f14cb70f17e325ab` |

[DONE] `s0z-inspect.log` covers GPT, blank slots, the 24-file FAT32 ESP,
source and artwork. All three kernel images are ET_DYN with four W^X
segments and relative relocations only. The Live payload equals the
[tested native kernel](overhaul-progress.md#linked-kernel-qualification).
The installer and Live archives have identical entry contents: 852
entries including 262 crates checked against `Cargo.lock`. The installer
ZIP SHA-256 is `81311d79e47afc21042ab988c088c0a5059bd49af43492b2ba8a77d05adac079`;
the Live ZIP is `4318bcc50d83f6a007e5cd5c178cdd00239451763cba43b8971b72e518b0bf60`.
Browser, home page, notices and AX211 firmware matched the ESP. The
account notices include `triomphe` and `arrayvec`.
`s0z-pair-final.log` rechecked both aliases, images, manifests and embedded
payloads. `s0z-source-renewal.log` compared a freshly generated bundle
against all 852 entries in each archive, including their contents. The
additional [family stress test](overhaul-progress.md#repeated-process-families)
is host-side QA with a disposable user module, outside the two source ZIPs.

#### Source and interoperability checks

[DONE] `target/p071/k2/build/s0z-offline.log` records extraction of the
installer source ZIP and offline locked builds for `x86_64-unknown-none`
with `ext4-probe`, `native-run`, `installed-system` and `installer-media`
separately. They used the cached Rust 1.100.1 sysroot and Cargo cache,
the staged application archive and the extracted deployment disk hash.
The ZIP contains the selected kernel dependencies. Other workspace
targets have additional locked packages. A standalone rebuild on an
empty host remains [UNTESTED]. The linked `ext4-probe` used the Makefile
Limine path with a host static library, SHA-256
`1ab8acd56e38979ad97835f935550d623e5f69689402fc49f98565e637036bc2`.

[DONE] `s0z-linux` used a separate Linux 7.3.10 guest with two private
virtio-blk disks. It read a native 32 MiB profile, wrote `fromlinux`
and replayed a wrapped native JBD2 transaction on the second disk.
The original fixture `target/p071/final/bios224/logout-1000.ext4` has a
mode 0600 private file. An earlier 0644 export failed that precondition
and was preserved. `s0z-linux-{ata,nvme}` read the Linux-written file on
each boot, wrote and renamed a second file, recovered the dirty volume
and unmounted cleanly. `debugfs` verified the bytes, mode 0600 and
UID/GID 1000. `e2fsck -fn` passed. The 17-file manifest is
`target/p071/k2/tests/s0z-storage-verified.json`.

[DONE] `s0z-external` checked NTFS and ext4 reads, write denials, dirty
and hibernated media, malformed fixups, attributes, extents and geometry.
`s0z-live-support` used the native kernel with test media for RAM fallback,
ambiguous or protected USB disks, cold persistence, root and hub device
replacement and unchanged local disks. `s0z-hardware` also exercised
the packaged Live ISO over USB optical media, HID and hub enumeration,
NVMe interrupt I/O, PIIX3 32-bit writes and 16-bit fallback.

#### Installer and recovery checks

[DONE] `target/p071/k2/tests/s0z-instaudit.log` independently checked
seven installations. Every GPT passed verification, every ESP contained
the exact `system.bin` above and both boot entries selected the intended
controller with KASLR and HHDM randomization enabled. The audit covered
42 clean ext4 images (system and two profiles, after enrollment and again
after logout), mode 0700 directories owned by the correct UID/GID, 81
screenshots and 152 distinct files. `s0z-installed-verified.json` SHA-256:
`b037b349e684f329f21cb1918dac76bafce85527edddc786b8d390f80bde7dd4`.

| Controller | Firmware | Accelerator | vCPUs | Target MiB | Confirmation to completion, s |
|---|---|---|---:|---:|---:|
| ATA | SeaBIOS | KVM | 1 | 192 | 171.976 |
| ATA | OVMF | TCG | 1 | 192 | 59.450 |
| AHCI | SeaBIOS | KVM | 4 | 192 | 85.386 |
| AHCI | OVMF | KVM | 4 | 192 | 47.907 |
| NVMe | SeaBIOS | TCG | 4 | 256 | 11.091 |
| NVMe | OVMF | KVM | 4 | 256 | 12.447 |
| NVMe | OVMF | TCG | 4 | 256 | 10.639 |

These are individual functional tests on a shared host, including key
entry and serial detection. ATA and ICH9 AHCI used `ERASE`; the new
NVMe images used `FRESH` with a 32 MiB second profile. The tests removed
the ISO for first boot and verified authentication, private data and
session reset. The OVMF cases also authenticated in installed safe mode
and verified that `gpu on` retained the firmware display. For this last
step `tools/test_installer.py` replaces the menu on its disposable disk
with just the shipped safe entry and zero timeout. The original menu
is saved as `installed.conf`. The ISO is unchanged. See
[boot and desktop evidence](visual-overhaul-progress.md#pulsar-kernel-media-checks).
Earlier intermittent OVMF boot failures remain relevant to reliability.

[DONE] `s0z-fresh2` verified sparse-super backup protection, full scan,
cancellation, changed policy and identity refusal, successful retry and
preservation of the marker outside allocated sectors. `s0z-corrupt`
changed a byte of a private ESP payload and verified refusal with the
destination unchanged. `s0z-bios-ata-k` refused a substituted root UUID
and verified repair of inconsistent counters on a separate copy with
original image and file contents preserved.

[DONE] Both `s0z-recover-tcg` and `s0z-recover-kvm2` stopped at
`Verifying disk` before profile preparation. Both refused login after
the interruption, retried using the same media, survived interrupted
enrollment and reached a cold login. The tests covered torn publication,
unbound records and changed plans or data. With hardware entropy removed,
the installer reported zero writes and barriers and both input disks
retained their hashes. `s0z-recovery-audit.log` independently checked 26
files, including both stopped transcripts and peer disks. Earlier `s0z-fresh`
and `s0z-recover-kvm` attempts exceeded the welcome-screen timeout. The
reruns used separate CPU sets and the same boot deadlines. All destructive
checks used disposable files.

#### Disk-only firmware timings

[DONE] `tests/s0z-firmware4-{ata,nvme}` under `target/p071/k2/` booted
snapshots of the enrolled **BIOS** installations through **OVMF**. These
two disks retained their original dual-entry menus. The test compared
both menus and `system.bin` with the saved copies, used a private copy
of the same clean firmware variables for each launch and rehashed the
original disks after every boot. `s0z-firmware-verified.log` covers 39
files and `s0z-fw.png` shows a login frame per configuration.

| Disk | Accelerator | Boots | QMP resume to kernel banner, s | Banner to login, s |
|---|---|---:|---:|---:|
| ATA, 1 vCPU | KVM | 2 | 42.989–43.923 | 0.151 |
| ATA, 1 vCPU | TCG | 2 | 42.710–43.033 | 0.352–0.421 |
| NVMe, 4 vCPUs | KVM | 5 | 3.231–4.407 | 0.100–0.151 |
| NVMe, 4 vCPUs | TCG | 2 | 4.299–4.515 | 0.453–0.502 |

The measurements sampled serial output every 50 ms and block counters
about once per second. Before the banner, ATA had already read at least
112,273,920 of the 114,483,712 bytes read by login. QEMU reported no
failed reads. These observations locate most of the delay before the
first kernel message. They do not explain all prior firmware timeouts
or the intermittent NVMe `Not Found` error. The initial diagnostic
attempts used an output-free monitor helper for `info registers`, then
discovered the private UEFI disks had safe-only menus. Those trials are
excluded. See also the [installed I/O comparison](overhaul-progress.md#installed-storage).

### Previous kernel and desktop checkpoints

[DONE] The `s0y` pair preceded the change to physical frame bank
selection. Installer SHA-256 `ce337abb792f1ac10ad9e50baa319115ab53b7a75b742cb13664775cae3d99a5`,
Live `e264cd0f57d46ed3686f96f194d38a0b5e6ce451e40e33a63066eed3980e4e68`.
`target/p071/k2/tests/s0y-instaudit.log` independently checked nine
installations, 54 stopped ext4 volumes and 104 screenshots. BIOS covered
ATA, AHCI and NVMe; UEFI covered all three and authenticated safe graphics.
`s0y-recovery-done.log` checked KVM and TCG evidence for no-entropy
refusal, copy interruption, torn publication and invalid enrollment.
The earlier `s0w` and `s0x` tests stopped at the old 180-second host
limit before ATA verification. The interruption test now allows the
same 600 seconds as deployment, requires the verification phase and
rejects any prior profile preparation or completion. It retains the
serial transcript taken with the VM stopped.

The post-ext4, pre-overhaul reference had these checksums:

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer.iso` | 268435456 | `87482de214ab825cbf3d8e26a1ad09dbe67eac21050b80ce2839c5deebcbca5b` |
| `voryael-v0.7.1-pulsar-x86_64-live.iso` | 134217728 | `9e36097e0fbb28f4834516a08acc5632f3cbfe94f3c7a13b4754cbad0c442ab4` |

[DONE] The [desktop wallpaper change](visual-overhaul-progress.md#desktop-wallpapers)
rebuilt both ISOs. `target/p071/paper-final-checksums.log` records both
byte comparisons, aliases, previous images and manifest SHA-256
`4a4f4750f0ffe94acfc214b11694835c15c2c8b624b34318919ff83fd65145b8`.
`paper-final-inspect.log` and `paper-final-audit.log` cover GPT, FAT32,
the blank template slots, all six original images, license notice and
matching source bundles (763 entries, 261 locked crates). Extracted
artifacts are in `target/p071/wallpaper/final/pair/`.

[DONE] On 2026-12-23, at the owner's explicit request, all superseded
`v0.7.1` development ISOs and hash-suffixed development aliases were
removed from both directories. Only the canonical installer, Live and
alias files above remain for this version; published `v0.7.0` and older
artifacts were not touched. `tools/archive_iso.py` now verifies a staged
copy and atomically replaces the canonical files in place for unpublished
development builds, without creating history copies. Tagged releases
remain immutable. `target/p071/iso-cleanup.log` records each removed path,
size and SHA-256; the archived `SHA256SUMS-*` history files were retained.

### Previous desktop builds

These superseded local development builds were removed from both
directories at the owner's request. Their hashes remain for historical
verification logs. The first pair used the original first-run preview
geometry, the second the old gallery.

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer-7f6e8b5b6caac6ab.iso` | 268435456 | `7f6e8b5b6caac6ab57b15e96c66a9b7d7be55a6afa466e164fca1b81d3208f74` |
| `voryael-v0.7.1-pulsar-x86_64-live-ee634738095da250.iso` | 134217728 | `ee634738095da25079d768ef255a80bd9d8c80cf7d43a7ee16b6eea619c18be7` |
| `voryael-v0.7.1-pulsar-x86_64-installer-d8b91967d6000efe.iso` | 268435456 | `d8b91967d6000efea54ac653c25f7afed0b12aeffe3ae57d4c2a65f90459eabb` |
| `voryael-v0.7.1-pulsar-x86_64-live-01ffb57995eb4c8f.iso` | 134217728 | `01ffb57995eb4c8fd8771ca34d825dd9c293233565a42075121f8a3cadb468ef` |

[DONE] The [desktop startup change](visual-overhaul-progress.md#desktop-startup)
rebuilt both ISOs. `target/p071/clean-start-checksums.log` records the
two byte comparisons, aliases, previous images and manifest SHA-256
`724fc81459a7a03dcee74e6b0accec9174599b2dfc8289b75118ee052cf5d588`.
`clean-start-inspect.log` and `clean-start-audit.log` cover the paired
payload, GPT, ESP and matching 756-entry source bundles. The extracted
files are in `target/p071/desktop-start/pair/`.

### Previous installer performance builds

The storage benchmarks and `opt-*` checks below used the preceding
local pair. Those superseded ISOs were removed from both directories at
the owner's request; their hashes remain for the historical logs, and the
extracted inputs and evidence remain under `target/p071/opt/`:

| File | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer-ffec0d1733dd7392.iso` | 268435456 | `ffec0d1733dd739256620aa8cade7a733dd1f10776e9e65f65574d5bad5ead4a` |
| `voryael-v0.7.1-pulsar-x86_64-live-3185ac5a5dfc9f43.iso` | 134217728 | `3185ac5a5dfc9f43ce65257139f49f553ef298f252ada9da58c5625e781ebb76` |

`target/p071/opt-checksums.log` records independent SHA-256 and byte
comparisons, the aliases, preservation of the previous images and the two
manifest checks. `opt-package-final.log` also checks the previous source
inventory, both source bundles and the two developer disk images.
The manifest SHA-256 at that checkpoint was
`8a318d92ed0a60f9a2caefc2b5661b1ec8de6a43bb6134527cdc8d7baf335ddf`.
`opt-inspect.log` and `opt-audit.log` verify the GPT, FAT32 ESP, media
binding and source archives (756 entries each, including 261 locked
crates and 12 Chromium inputs). Both source bundles match the build
inputs. The three kernel symbol scans and blank template slots passed.

| Extracted artifact under `target/p071/opt/pair/` | SHA-256 |
|---|---|
| `disk.img` | `0ee7e4728c992a041e8ea00fc36edb6b4adcb9a1d13b71b28b5e8a40efa94f57` |
| `kernel.bin` (installer) | `295dd36ccadf341d6947cac06f839415bd05a7ac083aa25aef518477b1090c2e` |
| `system.bin` (installed) | `6767ec2037175a24e466cc5f1472a9a22f95c6f4336822b602763f7b18f65ef7` |
| `live.bin` | `b3dc65f6119a08b6726c2337686a78abf875d41c16c6f4ed09f6c2fdda0dc11a` |

### Current verification

- [DONE] See [Pulsar kernel media](#pulsar-kernel-media) for the current
  pair. The [wallpaper checks](visual-overhaul-progress.md#desktop-wallpapers)
  and [desktop startup checks](visual-overhaul-progress.md#desktop-startup)
  describe earlier builds.
  The `opt-*` results below refer to those historical performance builds;
  their logs and extracted inputs remain under `target/p071/opt/`.
- [BUG] With the pre-overhaul installer, the 256 MiB QEMU NVMe disk passed
  installation and GPT verification, then KVM/OVMF reported `Not Found`
  before kernel entry (`target/p071/paper-final-ovmf-nvme.log`). A copy of
  the same installed bytes (SHA-256
  `46ed167667e5c992a6807ac6373d9e1eb94f4bd13a5354d854258d27eb48e69d`)
  reached first run in 4.51 seconds with fresh firmware variables and
  QEMU restricted to host CPUs 12–19. Both accounts, private profiles,
  system and profile `fscheck`, lock, logout and the 800×600 safe entry
  passed (`paper-final-ovmf-pinned.log`). The [earlier investigation](#nvme-firmware-investigation)
  describes similar intermittent failures. The cause remains open.
- [DONE] `target/p071/opt-final-{build,all,tests,bare}.log`, `opt-userland.log`:
  locked workspace build, all targets, **170 passed, zero failed**, `test_build.sh`
  and `build.sh`. The opt-in FAT recovery test passed separately in
  `opt-fat-final.log`. `opt-bare-{installer,system,live}.log` covers the
  three offline `x86_64-unknown-none` feature builds. `opt-iso-{installer,live}.log`
  covers the linked Limine images. Compiler warnings remain, including
  dead code and the dependency future-compatibility warning for `argon2`.
- [DONE] `opt-rebuild.log`: recompiled `installer-media`, `installed-system`,
  `native-run` and `ext4-probe` offline for `x86_64-unknown-none` from the
  extracted installer source archive, with the cached toolchain, dependencies,
  application archive and matching template hash. For the developer images,
  supplemented the extracted tree with `build_image.sh`, `build_uefi_image.sh`,
  `tools/make_fat_image.py` and `tools/make_fat32_image.py` from the checkout.
  Both 128 MiB images passed QEMU snapshot boot, write, read and `fscheck /`.
  Their hashes were unchanged after the test. `opt-pvh.log` also checks
  the direct PVH entry, demand fault, VGA text, shell and scheduler counters.

| Developer image under `target/p071/opt/rebuild/` | SHA-256 |
|---|---|
| `voryael-v0.7.1-pulsar-x86_64-bios.img` | `3951283fceb42b6f601f6eae4368a2612a65235b0bbe321e3f8f8bcaf5b02518` |
| `voryael-v0.7.1-pulsar-x86_64-uefi.img` | `0c0e8010328e086422a03a591d8e5a50e42ab64babb11d1da9d4093cafb665d6` |

- [DONE] `opt-condensed-tests.log`: 33 release-mode storage and ext4 cases,
  including all 16 journal tests. The multi-group case covers the 2 TiB
  bound and a 2,000,001 MiB volume with a short final backup group,
  stale table/bitmap bytes, the first allocation after lazy formatting,
  interruption, replay and independent `e2fsck -fn`. `opt-host-io.log`
  checks sparse partition extraction against full-byte hashing.
- [DONE] `opt-191.log` and `opt-2097153.log`: 191 MiB and 2 TiB + 1 MiB
  refused with zero QEMU target writes. `opt-corrupt.log` verifies refusal
  of an altered ESP with unchanged target hash. `opt-screens.log` records
  cancellation during a full 64 GB scan with no writes. `opt-fresh-guards.log`
  covers a nonzero backup area, cancellation in copy, policy and serial
  mismatch, and successful same-policy retry. An unrelated marker in free
  space outside the checked areas remained in place. This demonstrates why
  `FRESH` requires an independently known blank target.
- [DONE] `opt-guards.log`: named USB preference save/load, read-only
  refusal, missing entropy, nonblank media and an unchanged second disk.
  An incomplete copy denied login. An explicit retry and interrupted
  enrollment recovered. Prepared and torn enrollment records recovered to
  login; unbound records were refused. A changed policy, a changed profile
  plan or new data in the full scan range each prevented retry without
  further disk changes.
- [DONE] `opt-iofault.log`: QEMU `blkdebug` injected I/O errors at LBA
  124,704,784 on two new 64 GB NVMe files. A failed preflight read resulted
  in zero writes. Failure of the second 8 KiB write of a pair left the first
  8 KiB matching the source and the failed range blank. The driver took
  the namespace offline. Setup stopped with a retry record and no first-run locator.
  After a restart and explicit confirmation the same ISO completed the copy.
  The affected 64 KiB window matched the template and both filesystems passed.
- [DONE] `opt-spanish.log`: safe graphics at 800×600, Spanish high contrast
  and large text. Lowercase confirmation made no writes. Cancelling during
  readback kept the receipt and left the first-run locator blank.
  `opt-visual-diagnostics.log` and `opt/diag/` cover the read-only menu
  and GPT inspection on a blank image. `opt-usb.log` covers two cold boots
  with the Live xHCI persistence entry and an independently read file.
- [DONE] `opt-visual-720.log` and `opt/visual/` cover the progress screens
  and service log at 1280×720. `opt-live.log` and `opt-try.log` cover
  SeaBIOS and OVMF, volatile storage, cold starts, audits and unchanged
  installed media in Try.
- [DONE] The four dual-account installations below booted from the target
  alone. Each passed enrollment, authentication, session locking, wrong
  password and cross-account denial, logout, SDK sample, Code save, Browser,
  offline ext4 inspection and an ESP `system.bin` match against the ISO.
  The OVMF case also authenticated using the installed safe graphics entry
  and read the saved file. The firmware used a private variables file.
  These are functional tests with a separate timing protocol.

| Log in `target/p071/` | Firmware and transport | Disk | Check | Profile MiB, first + second |
|---|---|---:|---|---:|
| `opt-ata.log` | SeaBIOS ATA LBA48 | 256 GB | `FRESH` | 121,990 + 121,990 |
| `opt-ahci.log` | SeaBIOS ICH9 AHCI | 512 GB | `FRESH` | 244,061 + 244,060 |
| `opt-nvme.log` | OVMF NVMe | 2 TB | `FRESH` | 1,843,188 + 64,000 (manual) |
| `opt-nvme-full.log` | SeaBIOS NVMe | 256 MiB | `ERASE` | 48 + 48 |

- [DONE] `opt-max-ata.log`: at exactly **2 TiB**, a nonzero final byte
  prevented installation with no target writes. A separate blank run
  passed GPT checks, disk-only boot, enrollment, login, write, logout,
  login, readback and independent verification of the private volume.
  `opt-functional-proof.log` verifies the ready account hashes, UUIDs,
  profile geometry, installed kernels, cleared retry records and final
  GPT positions for this and all four two-account runs.
  `opt-limit-nvme.log` covers a separate single-account NVMe installation
  at 2 TiB through the pending first-run state. Each transport read
  428,295,680 bytes and wrote 131,552,256, with 56 successful barriers.
- [DONE] `opt-interop.log` and `opt/interop/`: enrolled a copy of the
  2 TB NVMe install and wrote a private file. A separate Linux guest
  read and wrote the exported profile and replayed a separate dirty
  journal fixture. A native boot with the returned profile read both
  files, wrote a third and passed `fscheck /`. `e2fsck -fn` and `debugfs`
  verified the closed volume and final contents. The guest used private
  images only. `opt-legacy-readback.log` also checks the previous geometry
  against all nine original profiles.
- [DONE] `opt-geometry.log` checks the metadata fit for every whole-MiB
  profile size from 16 to 2,096,976 MiB by calculation. `opt-sparse-host-edges.log`
  checks 36 combinations of sparse extent boundaries, fallback reads and
  full hashing, plus four invalid ranges. `opt-profile-doc-tests.log`
  checks both policies and the media digest in `/var/install.log`.
- [UNTESTED] Physical drives, firmware, unexpected removal or power loss
  on hardware, fully populated multi-terabyte volumes and full-size update
  staging. The updater still fingerprints every logical byte of both
  profiles. See [memory and namespace limits](#journal-cache-and-recovery).

### Installer performance

The comparison uses two **local v0.7.1 development installers** on the
same host. `target/p071/opt/` holds `before-installer.iso`, `before-live.iso`,
the 591-file source inventory (`before-tree.sha256` and `before/`), the
optimized pair's extracted inputs (`pair/`) and the per-run evidence.
`opt-cross-reference.log` matches the project files from each ISO to its
respective sources. The original and current `system.bin` have 20,878,360
and 20,883,984 bytes respectively. Each installer deployed its own bound
192 MiB template. Both used the same single-account plan.

**Method.** `tools/bench_installer.py` boots the real ISO under SeaBIOS,
QEMU 11.2.0/KVM, `-cpu host`, four vCPUs and 2 GiB RAM. Each target is a
new sparse raw file on the same Btrfs filesystem with `cache=writeback`.
The main comparison uses one NVMe namespace. The host CPU is an Intel
Core i7-12700H. GB and TB are
decimal; MiB and GiB are binary. The host monotonic timer runs from Enter
after typing the confirmation word to the serial `Installation complete`
event. It includes media validation, preflight, copy, verification, ext4
and publication. Boot, interactive choices, first-run setup, screenshots
and independent checks are outside that interval. Phase boundaries are
sampled every ~15 ms; a transfer near a boundary may fall into the adjacent
phase. Medians of individual phases need not sum to the median total.

Relative to `target/p071/`, `opt/measurements.csv` lists **54 completed timed installations** with
paths to the raw observations: 42 on NVMe and 12 on ICH9 AHCI, three per
configuration. Two initial NVMe runs overlapped a separate guard test
(`opt-fresh-guards.log`). We excluded both by confirmation timestamp:
64 GB at 1.9762 s and 256 GB at 2.1898 s. The replacements in `opt/isolated/`
took 1.9582 and 2.0376 s respectively. The replacements and AHCI runs
used the same exclusive `opt/bench.lock` as the main benchmark.
Use `opt/controlled.json` and `opt/trials.csv` for NVMe results. The
earlier `opt/summary.json` includes the two excluded observations.
`opt-controlled.log` records the selection. `opt-collect.log` checks the
ISO, QEMU arguments, phase totals, I/O counts and filesystem results.
`opt-recheck-gpt.log` independently verifies the protective MBR, both
GPT header and table CRCs, all six partitions and first-run publication on
the 54 accepted disks, both excluded disks and the 2 TiB NVMe boundary case.

**Bottlenecks before changes.** At 1 GiB the median first scan took 2.617 s,
copy 5.171 s, verification 8.723 s and profile preparation 2.442 s.
At 8 GiB these were 20.699, 5.102, 8.612 and 20.717 s. The repeated scan
of the private partition explains most of the second capacity-dependent
delay. The 1 GiB copy and verification phases recorded about 215,000
writes and 394,000 reads, respectively. Single-sector operations dominated
these two phases. There was no compressed payload to extract and no
whole-device zero pass. The original 50 GiB limit was enforced **before
installation**: `opt/before-large/` records refusal and zero QEMU target
writes at all five requested capacities. An elapsed time or speedup at
those capacities for that build is unavailable.

**Comparable sizes.** Median seconds over three runs per cell. The
`ERASE` column retains the original full-disk blank check. The `FRESH`
column includes the saving from checking only installation areas. Percentage
reductions use the recorded medians and the original installer as denominator.

| Disk | Original `ERASE` | New `ERASE` | Reduction | New `FRESH` | Reduction |
|---|---:|---:|---:|---:|---:|
| 192 MiB | 15.7714 | 1.9758 | 87.47% | 1.9723 | 87.49% |
| 1 GiB | 19.8483 | 4.2976 | 78.35% | 1.9623 | 90.11% |
| 8 GiB | 55.9716 | 24.3992 | 56.41% | 1.9904 | 96.44% |

At 8 GiB with the full check, the first scan itself increased from 20.699
to 22.963 s. Copy fell from 5.102 to 0.354 s, verification from 8.612 to
0.431 s and profile preparation from 20.717 to 0.081 s. With `FRESH`,
the initial target check took 0.554 s. At the 192 MiB minimum both policies
cover the same bytes. Sub-interval differences there are within timing noise.

| 8 GiB target, QMP medians | Read bytes | Written bytes | Reads | Writes |
|---|---:|---:|---:|---:|
| Original `ERASE` | 17,218,140,160 | 122,570,752 | 2,471,101 | 239,396 |
| New `ERASE` | 8,775,939,584 | 110,572,544 | 1,071,463 | 14,049 |
| New `FRESH` | 389,498,368 | 110,572,544 | 47,728 | 14,049 |

The 8 GiB case required 94.13% fewer writes by count in either mode.
Guest and QMP byte counts match for the optimized tests. QMP's NVMe
backend reports zero flush operations; the separate kernel trace counted
56 successful device barriers per completed single-account run. These
counts cannot establish physical drive write-cache behavior.

**Large targets, NVMe.** All rows use `FRESH` on known new blank images.
This explicit choice omits unused profile space and can miss data there.
The full `ERASE` scan still depends on capacity. Times are in seconds;
the range is the minimum and maximum of three runs. Preflight measures
the installation-area check. Profile includes creation and verification
of the private ext4 volume. Byte counts cover the complete timed interval.

| Disk | Median s | Range s | Preflight s | Profile s | Read bytes | Written bytes |
|---|---:|---:|---:|---:|---:|---:|
| 64 GB | 1.9895 | 1.9582–2.0331 | 0.5661 | 0.0807 | 390,153,728 | 110,978,048 |
| 256 GB | 2.0067 | 1.9881–2.0376 | 0.5527 | 0.0958 | 392,340,992 | 112,403,456 |
| 512 GB | 2.0488 | 2.0208–2.0497 | 0.5816 | 0.1111 | 396,727,808 | 114,996,224 |
| 1 TB | 2.0943 | 2.0661–2.1098 | 0.5968 | 0.1564 | 407,078,400 | 119,682,048 |
| 2 TB | 2.1784 | 2.1543–2.2192 | 0.5979 | 0.2169 | 424,515,072 | 128,709,632 |

With the same payload, a 31.25× increase in capacity added **0.1889 s
(9.49%)** to the median. Combined reads and writes increased from 477.917
to 527.596 MiB (10.40%) and from 61,924 to 68,283 operations. The largest
change in a phase median was profile preparation (+0.1362 s). Copy stayed
between 0.3406 and 0.3545 s and verification between 0.4294 and 0.4299 s.
The sampling interval limits the precision of small phase differences.
These runs hold the installed system constant; they do not measure scaling
with different payload sizes or the cost of a full scan on a 2 TB target.

**Effect of available bandwidth.** A separate ICH9 AHCI experiment kept
the host, cache, RAM, CPU, ISO and `FRESH` policy fixed. `opt/rates.py`
appended `throttling.bps-total=50331648` or `251658240` to the QEMU
`-drive` argument returned by `bench_installer.device_args(disk, "sata")`.
The limit covers reads and writes together. Each of three rounds ran
64 GB and 2 TB at 48 MiB/s, then both at 240 MiB/s, on new files.

| Disk | QEMU cap | Median s | Range s | Read + write MiB / elapsed s |
|---|---:|---:|---:|---:|
| 64 GB | 48 MiB/s | 10.3722 | 10.3610–10.3901 | 46.08 |
| 2 TB | 48 MiB/s | 11.4128 | 11.4030–11.4186 | 46.23 |
| 64 GB | 240 MiB/s | 6.7409 | 6.3976–7.0320 | 70.90 |
| 2 TB | 240 MiB/s | 7.0160 | 6.9637–7.4843 | 75.20 |

The same bytes moved as on NVMe. At 2 TB, raising the cap saved 4.3968 s
(38.53% of the lower-cap time). Increasing capacity from 64 GB to 2 TB
added 1.041 s at the lower cap and
0.275 s at the higher one. The higher cap was well above the achieved rate.
The single-command AHCI path moves at most 4 KiB per command; the 2 TB
trial issued 103,775 reads and 31,854 writes. All 12 trials recorded 56
flushes in both QMP and the guest (`opt-rate-calc.log`). These caps do
not reproduce seek time, flash behavior, firmware or physical cache latency.
The experiment measures storage sensitivity in QEMU. HDD, SATA SSD and NVMe
hardware timings remain [UNTESTED].

**Responsiveness.** Setup polls input separately from progress redraws.
The guest measures the longest interval between polling opportunities,
including the gaps at the start and end of deployment. Across the 15
large-disk NVMe runs the per-run maxima ranged from 48 to 66 ms. The
largest was 67 ms across all 33 optimized NVMe runs and 108 ms across
the 12 AHCI runs. Two separate ATA tests recorded 308 ms in the one-CPU
visual check and 324 ms at exactly 2 TiB (`opt/visual/serial-1280x720.txt`,
`opt/max-ata/installer.log`). These are guest clock observations. Device
waits and rendering can delay input; there is no hard latency bound.
The [rendered progress screens](visual-overhaul-progress.md#voryael-v071--pulsar-installer-progress)
show a time estimate for the current step once there is measurable progress.
Cancellation is available through readback and disabled for provisioning
and publication.

**Memory.** Two separate `FRESH` installations used 1 GiB RAM and the
same four virtual CPUs. The QEMU monitor sampled the value returned by
`allocator::used()` in the unmodified installer ELF, at roughly 5 ms
intervals (`opt-heap-used.log`, `opt-heap.log`, `opt/heap/*/heap.csv`).
At confirmation the counter was 6,505,344 bytes on both targets. The
largest samples were 6,996,136 bytes on 64 GB (363 samples) and 9,021,984
bytes on 2 TB (419 samples). Both copy phases held steady at 6,606,352
bytes. These are observations of occupied heap space. They can miss brief
peaks and exclude fixed reservations such as the 128 MiB installer heap,
the separate 192 MiB Limine module, page tables and DMA pages. Neither run
contributes to the timing medians.

**What changed.** The installer hashes immutable 2 MiB slices in order.
On non-ATA routes a second worker can locate the two boot selectors
concurrently. The worker count in the log counts distinct CPUs used over
all slices. A single CPU performs both operations when needed. The
deployer keeps two small GPT buffers, boot-sector patches and one 64 KiB
transfer window. It batches nonzero runs, respects gaps, flushes before
readback and checks the relocated payload. One checked plan per profile
replaces the duplicate scan. The system log now shares the system-root
mount with account staging. The root still gets its own bounded blank check
and cold readback. The journal and final locator keep ordered barriers.

Group zero contains the journal and initial inodes. The last group always
has a block bitmap. Other eligible groups use `INODE_UNINIT` and
`BLOCK_UNINIT` with checksummed descriptors. First allocation builds the
necessary maps and updates counts, checksums and flags in the JBD2
transaction. Recovery reads the live descriptors, checks exact metadata
positions and prevents replay from hiding a materialized map. Sparse
backups remain real writes. `opt-independent-profile.log` checked the final
GPT LBA, both Limine selectors, FAT32 integrity, `system.bin` and descriptor
flags on one installation of each requested size. At 2 TB the active
profile had 14,900 groups, of which 14,897 retained both lazy flags after
creation. Larger targets therefore still have a measurable metadata cost.

**Reproduction.** Run each command separately from the tree root. Use
new output directories on a sparse-file filesystem, KVM and the host
test dependencies under [Reproduction](#reproduction). Every completed
trial checks both GPT offsets, the cleared retry sector, the pending
locator, the account hash and UUIDs, both ext4 filesystems with
`e2fsck -fn`, `/profile` ownership and mode, and the blank 16 MiB reserve.
`result.json` includes the ISO digest, configuration, QMP counters, timing
and guest telemetry. Log and screenshot files remain beside it.

```sh
iso=voryael-v0.7.1-pulsar-x86_64-installer.iso
old=voryael-v0.7.1-pulsar-x86_64-installer-6da82060fc7d8aca.iso
python3 tools/bench_installer.py "$old" target/bench/refused --mode refused
python3 tools/bench_installer.py "$old" target/bench/baseline --mode erase --mib 192 1024 8192 --repeat 3
python3 tools/bench_installer.py "$iso" target/bench/full --mode erase --mib 192 1024 8192 --repeat 3
python3 tools/bench_installer.py "$iso" target/bench/small --mode fresh --mib 192 1024 8192 --repeat 3
python3 tools/bench_installer.py "$iso" target/bench/large --mode fresh --repeat 3
python3 tools/test_installer_media.py "$iso" --fresh-guards --work target/bench/guards
python3 tools/test_installer_media.py "$iso" --kvm --work target/bench/retry
python3 tools/test_installer.py "$iso" --kvm --fresh --nvme --uefi --gb 2000 --manual 64000 --safe-graphics --apps
```

### Preserved migration baseline

The following `final-*` results refer to the previous v0.7.1 development
pair. Both directories retain these bytes under suffixed filenames:

| Previous file | Bytes | SHA-256 |
|---|---:|---|
| `voryael-v0.7.1-pulsar-x86_64-installer-6da82060fc7d8aca.iso` | 268435456 | `6da82060fc7d8acac057498416fedd0e844df608c57985a6e496bda33f480eee` |
| `voryael-v0.7.1-pulsar-x86_64-live-d761e2bf0681f8aa.iso` | 134217728 | `d761e2bf0681f8aa56cf69c815513a5e7d5fe6dba9b812ca6539682293b5d6ce` |

`target/p071/` is the local evidence directory. `final-checksums.log` records
both manifest checks (manifest SHA-256
`2780bb40a6d76fed5d5cd37484777857e51f5a6e3314276122cf113268d06516`),
the alias comparisons and preservation of the first development pair as
`*-installer-bcd53ddac603ea91.iso` and `*-live-12ef87db4a636098.iso` in
both directories. `final-history.log` covers 49 pre-change hashes including
the original test disk and preserved rolling aliases. `final-inspect.log`
verified GPT, FAT32, the embedded payload binding, source files against
the working tree and the checksums of 261 crates. `final-audit.log`
compared all 755 entries of both source archives, inspected all three
kernel symbol tables and binaries, and checked blank profile and system
slots. The three distribution kernels have no retired driver, converter,
probe-only mount selection or old account fallback. `ext4-probe` is
compiled separately for the ATA and NVMe interoperability tests.

`final-validation.log`, `final-payload-verify.log` and `final-scan2.log`
cover the locked dependency trees, complete raw ISOs, source ZIP entries,
development disks, selected installed disks and both converted layouts.
The old superblock signature includes the format version. The four-byte
creator ID in the standalone ACPI test fixture shares its prefix and is
unrelated to storage. The three kernel ELFs have distinct build IDs and
no writable executable load segment. `final-archives2.log` repeats the
manifest, alias and historical checks after the guest tests.
`final-recheck-sha.log` and `final-iso-sources.log` confirm both destinations
and compare the 493 project files, 261 locked crates and dependency inventory
directly from both ISOs with the final workspace.
`final-file-inventory.log` and `final-package-check.log` match the
extracted kernels, template and source ZIPs to the media and compare the
Browser, home page and notices with the ESP. `final-crate-scan.log`
found no retired driver identifiers in 9,960 files from the 261 locked
crates, 1,337 entries in `notices.zip` or 130 entries in `accounts.zip`.

| Extracted artifact | SHA-256 |
|---|---|
| `final/paired/disk.img` | `41128123cc27fd151dbe72ee02b555fbbc49bb2d4b8a0e7c5d7a7b2dec88d1fe` |
| `final/paired/kernel.bin` (installer) | `4519a0005137e0d2718d7e06602200e1ddc4409b4953fca1568585fbf94d906d` |
| `final/paired/system.bin` (installed) | `8f123ba3deab242d7d909bab4c27f372cdaedc01e5eb99c15aed028a85390cec` |
| `final/paired/live.bin` | `68b9067128992db1926e62ff7817e456a377e87270f90545bdf451672a04f579` |

The two 128 MiB developer images in the project root have a different
layout from an installed disk. `final-disk-hashes.log` verifies the short
aliases, the marker against the profile UUID and read-only `e2fsck`:

| Developer disk | SHA-256 |
|---|---|
| `voryael-v0.7.1-pulsar-x86_64-bios.img` | `eb69a064f4848ac93223e35170e269c455e9d22445087342bdd6957721cc212a` |
| `voryael-v0.7.1-pulsar-x86_64-uefi.img` | `72c6537afba5a19d1a199ef836ad8cec4a3b776cb5dc5c0a57fb55eca4f9fb7e` |

### Migration verification before installer optimization

- [DONE] `final-build.log`, `final-check.log`, `final-tests.log`,
  `final-fat.log`, `final-userland.log`, `final-build-script.log` and
  `final-meta.log`: locked workspace build and all-target check, **169
  tests passed, zero failed**; the one ignored FAT recovery case passed
  separately. The hosted check now uses the host allocator, panic handler
  and memory shims. `final-offline.log` and `final-none.log` cover offline
  `x86_64-unknown-none` builds from the ISO source archive for `installer-media`,
  `installed-system`, `native-run` and `ext4-probe` with cached dependencies,
  matching sysroot and the installed app archive. The booted Limine images
  use the project's normal host-target static library link.
- [DONE] `final-journal.log`: 16 optimized cases including 23 injected
  failures, 144 sector cuts, 80 mixed-sector replacement cuts, ring wrap,
  allocation exhaustion, serialized concurrent writers, and multi-group
  volumes. `final-tests.log`: link confinement, permission changes,
  stale handles, failed cold check, copy exhaustion, cross-directory
  rename, short sparse copies, interrupted publication and a sparse
  copy with 8.5 MiB of contiguous data plus
  ten separated writes beyond 8 GiB. `storage-bench.log` records a
  regular-file sample: 32 × 4 KiB creates at 30.99 ops/s and reads at
  84.17 MiB/s. It does not measure physical device throughput.
- [DONE] `final-firmware.log`, `final-live-desktop.log`, `final-menu2.log`,
  `final-usb.log`, `final-fallback.log`: BIOS and OVMF Live, RAM, Explorer editing and copy,
  link and permission checks, unknown disk protection. Selected persistence
  in the actual Live menu, verified USB data on a second cold boot and
  independently through `debugfs`. Duplicate, damaged, protected and
  conflicting selections stayed in RAM with identical disk hashes.
  Unplug and replacement denied cached reads, sync and writes. Choosing
  USB without a device displayed `RAM (temporary)` in Settings. Captures:
  `final/{usb-menu,fallback,live-bios,live-ovmf}/`. `final-text.log` and
  `final/text/recovery.png` cover the shipped text recovery entry, RAM
  files, sync and a zero-error audit. This entry does not mount a stopped
  installed system for repairs; use [offline repair](#offline-repair).
- [DONE] `final-usb-browser2.log`: a second boot through the Live USB
  persistence entry restored 1280×800 and reopened a saved bookmark.
  Independent reads of the USB image verified the downloaded HTML bytes
  and the bookmark and history in `BrowserData/browser.sqlite`. With the
  same disk attached, the default Live entry used a fresh RAM profile,
  could not see the USB test file and left the disk SHA-256 unchanged.
- [DONE] `final-try.log`: BIOS and OVMF Try sessions with an installed
  test disk attached, then diskless cold boots. Data disappeared as
  expected and attached image hashes stayed unchanged. Always give OVMF
  a private writable variable store. A previous run with only firmware code
  caused OVMF to create `NvVars` on the test ESP, changing eight sectors.
- [DONE] The four installs below used the final installer ISO in QEMU/KVM.
  Each passed disk-only first boot, both accounts, invalid credential
  rejection, the SDK sample, Code, Browser, lock, logout, private file
  isolation and offline profile checks. `system.bin` matched the template
  at each ESP offset. The NVMe run also passed safe graphics.
  Timings cover confirmation through installation, with other tests
  running on the host. They are individual observations.

  | Log | Firmware and target | Profiles (MiB) | ESP byte offset | Seconds |
  |---|---|---:|---:|---:|
  | `final-bios.log` | SeaBIOS, 192 MiB ATA | 16 / 16 | 35,651,584 | 211.791 |
  | `final-bios224.log` | SeaBIOS, 224 MiB ATA | 32 / 32 | 69,206,016 | 216.152 |
  | `final-ahci.log` | SeaBIOS, 192 MiB ICH9 AHCI | 16 / 16 | 35,651,584 | 91.167 |
  | `final-nvme.log` | OVMF, 256 MiB NVMe | 64 / 32 manual | 102,760,448 | 53.647 |

- [DONE] `final-guards.log`, `final-corrupt.log` and `final-refuse.log`:
  no writes to rejected targets at 191 and 51,201 MiB, nonblank media or
  unrelated disks. Tested missing entropy, corrupt payload, cancellation,
  interrupted copy and same-media retry, changed layout, interrupted
  enrollment, torn publication and unbound records. `final-bios.log` also
  covers refusal of a substituted root UUID, detection of inconsistent
  free-block counts and repair to a separate file. `final-display.log`
  and `final-recovered.log` cover booting snapshots of the original and
  repaired installations, the private file, link permissions and both
  integrity checks. See the [rendered desktop results](visual-overhaul-progress.md).
- [DONE] `final-development.log`, `final-hardware.log`, `final-storage.log`:
  developer BIOS/UEFI snapshots, xHCI and NVMe selection, storage timeout,
  USB optical boot, PIIX3 PIO, FAT32 read/write and recovery, NTFS and
  external ext4 reads, malformed and dirty media rejection. The desktop
  retained files and resolution across boots. `final-servo.log` covers
  guest HTTP, DOM input, tabs, downloads, opening HTML from Explorer,
  persisted history, bookmark and a diskless session. One supplemental
  UEFI developer snapshot timed out before kernel entry (`final-dev-disk.log`).
  Both `final-dev-uefi.log` (TCG) and `final-dev-uefi-kvm.log` passed
  with longer deadlines, including all three external mounts, boot count,
  profile audit and unchanged source.
- [DONE] `final-bios224.log`: a separate Linux VM read and wrote the 32 MiB
  owner profile from the 224 MiB install, replayed a wrapped native JBD2
  transaction on a second volume and unmounted cleanly. `final-ata.log`
  and `final-nvme-return.log` tested private copies of Linux's output:
  Voryael read the Linux file, wrote its own, remounted after forced
  shutdown, checked and detached. `e2fsck`, contents, UID/GID and mode
  checks passed on both buses.
- [DONE] `final-large-gui.log`: Explorer on a disposable installed ATA
  disk copied an 8,589,943,519-byte sparse file both within the folder
  and into a subdirectory. `debugfs` and direct block reads after logout
  confirmed mode `0600`, UID/GID `1000:1000`, 192 allocated 4 KiB blocks
  per file, matching payloads and unallocated trailing holes.
- [DONE] `final-cut-gui.log`: stopped the VM during Explorer's next copy
  while the profile journal start was 32. Rebooted one copy through the
  installed kernel and ran `tools/repair_ext4.py` independently on the
  interrupted image to create another. Both recovered the original file,
  the two earlier copies and exactly 128 KiB of the next copy in a private
  `.copy-4-0.part`. The requested destination was absent. The native audits
  and offline `e2fsck` passed. The stopped image's SHA-256 remained
  `98aa464c768ed8141c384331ff99b4d2746ad791c913fec6bf2fa1fd49bf0c85`.
  This exercise stopped the guest during writeback; it did not interrupt
  power to the host storage.
- [DONE] `final-apps.log`, `final-smp.log`: installed CPL3 applications,
  streams, signed packages, private documents, runtimes, budgets and reboot
  isolation. The four-CPU test ran 39 distinct launches, retained 449,303
  free frames before and after and leaked no process leases.
  `final-native.log`, `final-abi.log` and `final-core.log` cover native ELF,
  the v1 ABI, asynchronous reads, IPC, memory pressure, crash recovery and
  1, 2, 4, 8, 16 and 32 vCPUs.
- [DONE] `final-update-converted.log` and `final-update-oobe.log`: enrolled
  test keys on copies of a converted installation and the new 192 MiB
  ATA install. Both passed HTTPS validation, truncated download rejection,
  offline staging, approval in Settings, key rotation, interrupted package
  writes, failed boot isolation and authorized rollback. Both signed sets
  were independently read from ext4; the former payload sectors stayed
  empty. The private file and replay floor survived rollback. These tests
  enrolled fresh keys after conversion; existing trust state cannot yet
  be migrated.
- [UNTESTED] Physical disks, USB bridges, firmware and controller power
  loss. No physical target was selected. Persistent snapshots, arbitrary
  foreign ext4 writes and a general-purpose partition editor remain outside
  the implementation. See [remaining production gates](#remaining-production-gates).

### Historical media through v0.7.0

The following build records through the source review are historical.
Old build flags, test paths and hashes apply only to those checkpoints.
Use [current reproduction](#reproduction) for this tree.

[DONE] **Voryael v0.7.0 — Pulsar**, local kernel checkpoint `p11-pool`.
Both images were built and independently checked against
`voryael-v0.7.0-pulsar-SHA256SUMS` in both directories. The two
`voryael.iso` and `voryael-v0.7.0-pulsar-x86_64.iso` aliases select the
installer. Evidence is under `target/kernel-overhaul/p11-pool/`.

| ISO | Bytes | SHA-256 |
|---|---:|---|
| Installer | 268,435,456 | `a0f071d2f321a1a2b4c85f661d24e1e7d257d6e4df6c287ed2aec19c673809d0` |
| Live | 134,217,728 | `b0b9f665714ca3cfedd003ad028abb699a40a249eea0d96d8d6c63bd6bf71dd3` |

- `/run/media/nyyx/Data/Voryael/voryael-v0.7.0-pulsar-x86_64-installer.iso`
- `/run/media/nyyx/Data/Voryael-files/All-iso/voryael-v0.7.0-pulsar-x86_64-installer.iso`
- `/run/media/nyyx/Data/Voryael/voryael-v0.7.0-pulsar-x86_64-live.iso`
- `/run/media/nyyx/Data/Voryael-files/All-iso/voryael-v0.7.0-pulsar-x86_64-live.iso`

| Extracted payload | Bytes | SHA-256 |
|---|---:|---|
| `pair/kernel.bin` (installer) | 19,535,720 | `8ccabaec2c904933e3ce5607a646690ff3b9cc331753d5ccefe71ea3fb057aa5` |
| `pair/disk.img` (template) | 201,326,592 | `1b06b37a03341d1d3b1235f260158e80e4a7712b158de9a153dc14c901f7692d` |
| `pair/system.bin` (installed) | 20,857,504 | `3b0f4e406c1cc9fccb6a666d53da09dfbb07cdebafb0e038b634d3ba66fb259c` |
| `pair/installer-source.zip` | 24,737,154 | `8143e323f71ad06b71db3350e4b19e92b18dfc420cfb832aa453c03ce5c07494` |
| Live `KERNEL.BIN` | 7,477,824 | `a81662eb31dfedfe1fba8cea336224c5f2a9af0694567ab82ed51babca2a3a87` |

[DONE] `aliases.log`, `checksums.log`, `preserved.log`: rechecked the two
image copies, aliases and **13 earlier builds** in each destination.
Manifest SHA-256 `6c51103ea8c93baedf6d279bd56214615eb4c4165d133652d5379b5640791749`.
`inspect.log` verified the template digest, GPT, FAT32 ESP, notices,
firmware and 748 source entries (486 project inputs, 261 locked crate
archives and the inventory). The Chromium inputs total 12 files and
3,239 lines. Since `p11-console` only the three paging files, kernel
algorithm tests, platform test and media inspection changed in the ZIP.
The three Limine ELFs have separate RW/RX/R/RW segments. `headroom.log`:
the test-signed installed kernel with 425,559 bytes of notices and a
maximal changelog occupies 21,283,418 of 25,165,312 bytes, leaving
3,881,894 bytes.

[DONE] `media-proof.log` compared all 748 entries of the Live and
installer sources by name and decompressed bytes, then checked every
project input against the checkout. `source-check.log` records 25 QA
module imports, 12 kernel tests and both offline freestanding release
builds with the local toolchain, cached dependencies and app archive.
`corrupt.log` records the altered ESP payload refusal with the target
hash unchanged. `try-{bios,uefi}.log` covers diskless installer Try with
RAM-only save/read and a full `coretest`: SeaBIOS 8 CPUs / 1 GiB and
OVMF 4 CPUs / 2 GiB. Live USB optical on SeaBIOS and VirtIO-SCSI optical
on OVMF (4 CPUs / 2 GiB each) passed ATA save, cold readback and `kstats`.
The packaged Live hardware test also forced the portable 16-bit path
after a 32-bit PIIX3 write and verified the files from the host.

[DONE] `ata.log` and `nvme.log` used a separate `ext4-qualification`
link on copies of the same 32 MiB profile export. Both passed guest
writes, dirty remount, clean detach, offline `e2fsck`, content, UID/GID
and mode checks. `update.log` covers verified HTTPS, interrupted transfer,
offline staging, Settings approval, replay refusal, two signed package
sets on ext4 with unused raw payload banks, account isolation, removal,
key rotation, interrupted bank writes and rollback after a failed boot.
The rollback preserved the replay floor, private data and Browser.

[DONE] On two pairs of cold four-vCPU KVM boots with the same enrolled
ext4 profile, median Enter-to-prompt time for a nine-byte replacement
fell from 122.322 to 91.968 ms. All 28 replacements read back correctly,
with 112 sector writes and five flushes each. The four cleanly detached
profiles passed `e2fsck -fn` and `debugfs` readback. The warm file
preview fell from 14.5235 to 0.9475 ms with **no disk I/O**. See the
[transaction comparison](overhaul-progress.md#installed-ext4-transactions)
and [console trace](overhaul-progress.md#visible-file-previews). These
are separate from the five new installations below.

#### Installed systems after frame banking

[DONE] Five blank disks, each installed from the `p11-pool` ISO with
1 GiB RAM and the NIC disabled. Removed the optical medium for first
run, login and application tests. SeaBIOS used an ATAPI CD. KVM/OVMF
used a firmware VirtIO-SCSI CD. The NVMe KVM run used host CPUs 12–17
because of the [earlier placement-sensitive failure](#nvme-firmware-investigation).
The following are wall seconds under concurrent QA load. They include
firmware and loader time in each startup measurement.

| Firmware, disk, vCPUs | Installer startup | Deployment | Disk-only setup | Login | Safe login |
|---|---:|---:|---:|---:|---:|
| SeaBIOS, ATA, 1 KVM | 20.830 | 279.859 | 11.220 | 10.220 | — |
| OVMF, ATA, 1 KVM | 2.690 | 292.937 | 120.900 | 43.670 | 60.010 |
| OVMF, ICH9 AHCI, 4 KVM | 2.105 | 86.208 | 4.908 | 5.309 | — |
| OVMF, NVMe, 4 multi-thread TCG | 4.210 | 37.989 | 6.312 | 5.714 | — |
| OVMF, NVMe, 4 KVM | 3.309 | 60.827 | 4.508 | 5.212 | — |

`deployment-proof.log` checks the normal and safe boot routes and
compares the installed `::system.bin` with the ISO payload byte for byte.
On the three 192 MiB disks the routes were `disk=ata` or
`disk=ahci@00:03.0/0`, with two 16 MiB profiles and the ESP at byte
35,651,584. The two 256 MiB NVMe disks used `disk=nvme@00:03.0/1`,
64 + 32 MiB profiles and ESP offset 102,760,448. `esp.log` also checks
the installed benchmark copy. See `bios/`, `uefi/`, `install-ahci/`
and `install-nvme-{tcg,ecores}/`.

All five passed GPT verification, first-run enrollment, wrong-password
rejection, owner-only unlock, logout, account isolation, system and
profile `fscheck`, SDK grant checks, Code save/read and Browser. The
20 initial and post-logout profile exports were clean. `uefi/serial`
records a separate boot of the shipped safe entry with a VirtIO GPU:
login, 800×600 firmware scanout, refusal of `gpu on` and the saved
`nebula` text. See [visual review](visual-overhaul-progress.md#pulsar-kernel-regression-checks).

[BUG] The long OVMF ATA first-run boot still showed pre-kernel execution
at 83 seconds (`uefi/boot-36004-83.{png,txt}`, RIP `0x3ea3f9d4`).
It reached setup on the original boot. Do not treat the whole 120.90 s
as kernel initialization or use these installation times as a controlled
storage comparison.

#### Before frame banking

[PARTIAL] `target/kernel-overhaul/p11-console/` passed diskless Try, Live
ATA persistence, five fresh installations and disk-only enrollment,
including OVMF ATA safe graphics. See `deployment-proof.log`. The Live
kernel failed the [32-vCPU stress gate](overhaul-progress.md#frame-allocator-contention).
Both builds are retained with the first 16 digits of their hash in the name.

| ISO | Bytes | SHA-256 |
|---|---:|---|
| Installer | 268,435,456 | `32b9aecf778d5e993e22f4a137cc45113976fea040683a60c78e772cf7f2ca1c` |
| Live | 134,217,728 | `cc1090e46674671a003c8519fdd655ac2ebadcea09b23401ccd0c358662439c7` |

| Extracted payload | Bytes | SHA-256 |
|---|---:|---|
| `pair/kernel.bin` (installer) | 19,537,200 | `3ff991ff04b84eb23941c07960bdf3a575afa32a3c57dd14589d2afb431ed591` |
| `pair/disk.img` (template) | 201,326,592 | `4ace7528989bcde7cafa6a119fc964282260569dfff4938f8af5c9b3481e868b` |
| `pair/system.bin` (installed) | 20,867,608 | `ad095c3e29f70012e4ef73b9e5778fa34fa5ddad5c6dcb874bb9741a913a8d7e` |
| `pair/installer-source.zip` | 24,733,972 | `6698f230703fd19395910a53ca83f278b4b932d4ed8ba79aee27d1a120624481` |
| Live `KERNEL.BIN` | 7,483,768 | `5e960cdcc2ee5a7eb072222ef5a2482bd5ca5b29efcf61c0558a1302b863d387` |

[DONE] `aliases.log`, `checksums.log`, `preserved.log`: the installer
and Live files and aliases matched in both destinations. Rechecked 11
previous builds in both directories. Manifest SHA-256:
`8cbdec54f5c5f1459ab00f70ebc992dc2b792113a954adc4f66b7ee644fe5368`.
`inspect.log` verified the template digest, six-entry GPT, FAT32 ESP,
notices, firmware and 747 source entries (485 project inputs, 261 locked
crates and the inventory). The Chromium inputs still total 12 files and
3,239 lines. Compared with `p11-io`, the bundled kernel changes are
confined to `diagnostics.rs`, `lib.rs` and `task.rs`; seven tooling files
changed, including the new userspace timing fixture. Each Limine ELF has
separate RW/RX/R/RW loads. `headroom.log`: the test-signed installed
kernel, maximal changelog and 425,559 bytes of notices occupy 21,293,522
of 25,165,312 bytes, leaving 3,871,790 bytes.

#### Before console selection

[DONE] The previous pair was preserved with the first 16 digits of
each hash appended to the filename. The following evidence through the
NVMe investigation is under `target/kernel-overhaul/p11-io/`.

| ISO | Bytes | SHA-256 |
|---|---:|---|
| Installer | 268,435,456 | `0a14289b4c9d65d54e7234c557e68c38b78b5a456807d72c0f4832562c74dd85` |
| Live | 134,217,728 | `588752307355de7010a8839612db211a69b5f4666fc46aba06f90f43f9105a48` |

| Extracted payload | Bytes | SHA-256 |
|---|---:|---|
| `pair/kernel.bin` (installer) | 19,532,920 | `e474cb15f4adaebc312c453abcab6e0aacc12173930ed4b9c4cdde1b65e910a3` |
| `pair/disk.img` (template) | 201,326,592 | `cd33dd2327598b9cd3b030315097b0930b2654b235a1e216e6a41eeacb053c44` |
| `pair/system.bin` (installed) | 20,863,296 | `5c3813ab28ad91f290e5155b8dbfb0e7d1611dbe8241f63dba2d79737dca2de3` |
| `pair/installer-source.zip` | 24,729,905 | `22905a8ccbe561a7c41dbcc8154e4102107d46dbeada468d1217335909f65fa5` |
| Live `KERNEL.BIN` | 7,479,384 | `bb2f4e2e6590f6069549b66efd6128e6b2c638bcf07fbb342c68a47bde9d58e5` |

[DONE] `installer.log`, `live.log`, `aliases.log`, `checksums.log`,
`inspect.log` and `headroom.log`: both ISO copies, aliases and previous
pair preserved and checked. Verified six GPT entries, FAT32 ESP,
template hash, embedded firmware, notices and all 746 source entries
including 261 crate checksums. The only source differences from
`p11-verify` are `kernel/src/{ata,lib,pci}.rs`, `tools/bench_kernel.py`
and `tools/test_hardware.py`. All three Limine ELFs have separate
RW/RX/R/RW segments. A test signature, maximal changelog and 425,559
bytes of bundled notices bring the installed update to 21,289,210 of
25,165,312 bytes (3,876,102 bytes spare). `preserved.log` verifies nine
prior images in both locations, including the pair immediately below.
On the [installed ext4 comparison](overhaul-progress.md#installed-ext4-transactions)
the median replacement fell from 117.944 to 97.566 ms. Both kernels
issued 112 sector writes and five flushes per transaction. All 28
replacements passed guest readback and all four stopped profiles passed
offline checks. The warm read command took 2.16 ms longer with zero I/O.

[DONE] `source-check.log`: extracted the supplied ZIP, loaded 25 QA
modules, passed ten kernel tests and built both `installer-media` and
`installed-system` with `ext4-qualification` from those sources. Used
offline locked Cargo, the existing host cache, matching target sysroot
and built application archive. All 484 bundled project files match the
working tree. The 261 crate archives and their checksum list account for
the other 262 entries.

[DONE] `corrupt.log`: refused a modified ESP payload without changing
the target hash. `try-{bios,uefi}/`: the installer ran **Try Voryael**
without a hard disk, with 8 CPUs / 1 GiB on SeaBIOS and 4 CPUs / 2 GiB
on OVMF. Both saved a RAM-only file, read it back, exhausted and recovered
the frame pool, completed 512 jobs on each active lane and reported
three TLB flushes per AP and no stalls.

[DONE] `live-check.log`, `live-{bios,uefi}/{save,reboot}.log`: the Live
kernel matched the release link used in the platform matrix. Four CPUs,
2 GiB, KVM, USB optical on SeaBIOS and firmware VirtIO-SCSI CD on OVMF.
Both booted, saved `durable` to the ATA fixture, then read it back after
a cold reboot. Both reported `stalls=0`. `gate/hardware.log` covers
automatic PIIX3 dword selection, a diagnostic `pci` rescan, and a cold
read on the same controller with the hypervisor CPUID bit masked.
The fallback wrote `portable` using 16-bit transfers. The host checked
the file after each writer. The [driver contract](../INTERFACES.md#boot-storage-selection)
keeps sector and barrier ordering independent of the selected port width.

#### Installed systems after ATA write tuning

[DONE] Fresh installations from the `p11-io` installer ISO, no NIC, 1 GiB
RAM per guest. KVM used `host`, SeaBIOS used an ATAPI CD and OVMF used
a firmware VirtIO-SCSI CD. The optical device was removed before first
run. Times below are wall seconds to the indicated screen or through
deployment after confirmation. The installations ran alongside other QA
work. Use the [controlled I/O comparison](overhaul-progress.md#installed-ext4-transactions)
for the effect of the port-width change.

| Firmware, disk, vCPUs | Installer startup | Deployment | Disk-only setup | Login | Safe login |
|---|---:|---:|---:|---:|---:|
| SeaBIOS, ATA, 1 KVM | 23.85 | 228.838 | 13.02 | 16.44 | — |
| OVMF, ATA, 1 KVM | 2.89 | 233.500 | 65.82 | 43.96 | 61.04 |
| OVMF, ICH9 AHCI, 4 KVM | 1.805 | 74.045 | 5.310 | 5.209 | — |
| OVMF, NVMe, 4 TCG | 2.806 | 21.752 | 4.508 | 4.608 | — |
| OVMF, NVMe, 4 KVM (host CPUs 12–19) | 2.806 | 40.834 | 4.509 | 4.309 | — |

`bios.log`, `uefi.log`, `install-ahci/result.log`: on each 192 MiB
disk both boot entries selected the installed controller (`disk=ata`
or `disk=ahci@00:03.0/0`). The FAT32 ESP at byte 35,651,584 contained
the exact `pair/system.bin`. The ATA paths logged PIIX3 dword selection.
The separate enrolled `desktop.img` is a private copy of QA13 with only
`::system.bin` replaced. Its kernel matched as well (`esp.log`).

`install-nvme-{tcg,ecores}/result.log`: on fresh 256 MiB NVMe disks with
multi-thread TCG `max` and KVM `host`, both entries selected
`disk=nvme@00:03.0/1`. Both guests used MSI-X. Manual sizing produced
64 + 32 MiB profiles. The ESP moved to byte 102,760,448 and `::system.bin`
again matched. See the [firmware investigation](#nvme-firmware-investigation)
for the first KVM failure and the reason for selecting host CPUs.

The tests checked GPT, the pending first-run locator, password retries,
two distinct salts, owner login, session locking, unlock denial for the
other account and a restart to login on logout. The second account could
not see the first account's file. Profile and system `fscheck` reported
zero errors and warnings. Checked offline copies of both profiles before
and after the application tests. Both accounts ran the SDK sample, Code
saved `nebula` and Browser rendered the local page. On OVMF ATA the
shipped safe entry authenticated, retained firmware scanout with a
VirtIO GPU present and read the saved file.

[DONE] `ata.log`, `nvme.log`: a separate `ext4-qualification` link
exercised writes, dirty remount and clean detach on copies of the same
32 MiB profile export. Both passed offline `e2fsck`, data, UID/GID and
mode checks. `update.log`: verified HTTPS, interrupted download, offline
staging, Settings approval, replay refusal, two signed sets on ext4 with
unused raw banks, package removal, key rotation, interrupted bank writes,
failed-boot isolation and authorized rollback preserving the replay floor,
private data and Browser.

[UNTESTED] Physical installation, hardware flush behavior and power loss.

##### NVMe firmware investigation

[BUG] The initial four-vCPU KVM run in `install-nvme/` reached the
installer in 2.005 s and completed deployment in 37.685 s. On disk-only
boot, OVMF reported `Not Found` before Voryael entered the kernel.
`partition.log`: the six-entry GPT and FAT32 check passed. The entire
147,849,216-byte ESP matched the template after replacing exactly the
two fixed-width `disk=ata` arguments. The unmodified first-run disk is
SHA-256 `7ac3e51490f1ebd51373d6cb6ac3f0f9f8b412311437f6f5b2ffb5ce7394af8d`.

`nvme_firmware.py` booted private copies of those bytes on the same
controller and checked the disk hash again afterwards. With retained
or fresh firmware variables, `retained4/` and `fresh4/` under KVM
reached Limine, which reported it could not open `boot():/system.bin`.
Both stopped at 206 reads. With the retained variables, `tcg4/` reached
setup in 4.411 s with 3,625 reads. No read failures appeared in QMP.

[PARTIAL] Repeated with identical fresh OVMF variables, KVM `host`, four
vCPUs, 1 GiB and host CPU affinity as the variable. On this i7-12700H,
QEMU 11.1.4 and edk2-ovmf 202611-1, all three trials on CPUs 12–17
reached setup in 4.612–4.912 s. All three on CPUs 0,2,4,6,8,10 stopped
before the bootloader with no bootable option after 69 reads. The
third pair enabled QEMU NVMe tracing: `pcore2/trace.log` shows four
submission doorbells followed by controller resets without corresponding
command completions. `ecore2/trace.log` has matching submission and
completion counts. `ecore{0,1,2}/` and `pcore{0,1,2}/` preserve affinity,
arguments, serial, screen and block counters.

`nvme_affinity.py` separately pinned the QEMU main loop and each vCPU
before starting the guest. The main loop on CPU 0 with vCPUs on 12–15
reached setup, and the reverse placement (12 with 0,2,4,6) reproduced
`Not Found`. Two placements confined to performance cores **also
succeeded** with main thread 0 and fixed vCPUs on 2,4,6,8 or 0,2,4,6.
These results isolate a placement-sensitive pre-kernel failure, not a
requirement for any particular type of CPU. The cause remains open.
The KVM requalification in the table used a new disk, the original
firmware and guest binaries, no tracing and `taskset -c 12-19`.

#### Kernel checkpoint before ATA write tuning

[DONE] `target/kernel-overhaul/p11-verify/` tested the following preserved pair:

| ISO | Bytes | SHA-256 |
|---|---:|---|
| Installer | 268,435,456 | `705dcb4b680ba69970a83248630388cefd0c4022c6701f4cc87d8cd86758e3a0` |
| Live | 134,217,728 | `622fdcdfa19b0238ba7469fee00a5690c0a9e38f650f7d470ce34a5d0a26d21f` |

`installer.log`, `live-refresh.log`, `aliases.log` and `checksums.log`
record the builds, alias selection and readbacks. Previous builds have
their first 16 SHA-256 digits appended before `.iso`. Rechecked the
networking installer `dba24231e7cc2ba9`, phase 2 Live `6045a130d2be3d15`,
earlier kernel pairs `d80bd35ba6f0ff0c` / `0f236316f3dfd262` and
`dee1077cfcbe9b7f` / `2346886f364d074f`, and Live `06f418194c913d82`
in both places. That last Live build contained an extra blank line in
the bundled `smp/window.rs`. Rebuilt it and compared every source entry.

| Extracted payload | Bytes | SHA-256 |
|---|---:|---|
| `pair/kernel.bin` (installer) | 19,532,840 | `7d47d134a5aa4aaed276c719b9c2e1929e5714aa1c38b56a3267e5376e103472` |
| `pair/disk.img` (template) | 201,326,592 | `f9e6cdcd4126c7372acbd7ed109de47a4cdf3e7cfa12004f324880d577140700` |
| `pair/system.bin` (installed) | 20,863,216 | `386dd22d0dcac0f685336ad84a15e7687a56300a5b680efb7e9b2ddf0a0e874b` |
| `pair/installer-source.zip` | 24,727,363 | `4cc2ec0f497c9ec3faaa990ebd62bf086d53088d8f50e7bbe84bc047b17db544` |
| `live.bin` (same as `native.bin`) | 7,475,200 | `2ae02712d65fa7f8283de5fed6582c8f0851a5cec0992f2755b1d31006159f0d` |

[DONE] `inspect.log`, `source-check.log`, `live-check.log`: valid six-entry
GPT and FAT32 ESP, embedded template digest, firmware and notices. Matched
746 ZIP entries across the two images, including 261 locked crate archives
and 12 Chromium inputs (3,239 lines). From the extracted installer sources,
25 QA imports, the kernel algorithm tests and both freestanding release
variants with `ext4-qualification` passed using offline Cargo, the existing
host cache, matched sysroot and built application archive. Each Limine ELF
has distinct RW requests, RX text, R data and RW data loads.

[DONE] `bios.log`, `uefi.log`: separate fresh 192 MiB ATA disks, KVM host,
one vCPU, 1 GiB RAM, no NIC. The two deployments ran concurrently. Times
are wall seconds to the indicated screen or through the copy step.

| Firmware | Installer startup | Deployment | Disk-only setup | Login | Safe login |
|---|---:|---:|---:|---:|---:|
| SeaBIOS | 13.42 | 352.543 | 12.42 | 11.12 | — |
| OVMF | 1.81 | 344.573 | 120.88 | 43.51 | 60.14 |

Both installations passed GPT verification, offline enrollment, password
retry, session lock and logout, two-account privacy, system and profile
ext4 checks, SDK grants, Code save/readback and Browser. OVMF safe graphics
authenticated with VirtIO GPU present and retained firmware scanout.
`esp.log`: `::system.bin` at byte offset 35,651,584 matched `pair/system.bin`
on each installation and the separate `desktop.img` regression snapshot.
The latter is the earlier QA13 test disk with only the kernel replaced.
`corrupt.log`: an altered ESP payload was refused, with the target digest
unchanged. See `{bios,uefi}/{installer,first-run,desktop,browser}.png`.

[BUG] OVMF disk loading is variable: `uefi/boot-29059-83.png` shows Limine
still loading `system.bin` before kernel entry. The same VM reached setup
without a restart. KVM/OVMF optical tests use a VirtIO-SCSI CD presented to
firmware. That transport does not change the ATA installation target or
qualify a guest SCSI driver. See the [firmware matrix](overhaul-progress.md#pulsar-kernel-checkpoints).

[DONE] `try-{bios,uefi}/`: booted the installer ISO without a hard disk,
selected **Try Voryael**, saved and read a file in RAM and completed
`coretest` and `kstats` with zero stalls. SeaBIOS used 8 vCPUs and 1 GiB,
OVMF 4 vCPUs and 2 GiB. Inspected `try.png` and `desktop.png` in each.

[DONE] `live-{bios,uefi}/{save,reboot}.log`: four vCPUs, KVM, 2 GiB,
desktop, `kstats`, ATA save and cold-boot content check. SeaBIOS used
xHCI USB optical, MSI-X and an ISO9660 ELF read; OVMF used the firmware
SCSI CD. `ata.log` and `nvme.log` separately cover guest writes, dirty
restart, clean detach, `e2fsck`, contents and ownership on a 32 MiB ext4
export with a standalone qualification kernel. `update.log` covers signed
review and staging, interruption, two ext4 package sets, key rotation,
failed boot and authorized rollback. `headroom.log`: the test-signed
installed payload, notices and maximal changelog occupy 21,289,130 of
25,165,312 bytes, leaving 3,876,182 bytes.

[UNTESTED] Physical installation, hardware flush behavior and power loss.
Earlier capacity, migration and controller-specific deployment results
below refer to their named builds.

#### Supplementary kernel disk probes

[DONE] `target/kernel-overhaul/p11-pool/disk-probes/`: built the two
134,217,728-byte development images with private assembly objects.
`build.sh`, `test_build.sh`, `build_image.sh` and `build_uefi_image.sh`
passed. With four CPUs and 1 GiB, KVM SeaBIOS and both KVM and multi-thread
TCG OVMF mounted the v5 fixture and read FAT32, NTFS and ext4 `HELLO.TXT`.
The OVMF boots reached the shell in 11.219 and 11.470 s. These are boot
fixtures, separate from the installed ext4 systems.

| File in `p11-pool/disk-probes/` | SHA-256 |
|---|---|
| `voryael-v0.7.0-pulsar-x86_64-bios.img` | `6ad5a7a0184cd70b8199311be67e87f4db66192cc9215f4e055a29f8dcc3125f` |
| `voryael-v0.7.0-pulsar-x86_64-uefi.img` | `0b04230612ec7b5b97c3ade10f3f88653db3083facbe0dec76d279b679948b12` |

##### Before console selection

[DONE] `target/kernel-overhaul/p11-io/disk-probes/`: `build.sh`,
`test_build.sh`, `build_image.sh` and `build_uefi_image.sh` passed with
private build objects and the local NTFS tools described below. Both
images are 134,217,728 bytes. Four vCPUs, 1 GiB, disposable primary ATA
snapshots: KVM SeaBIOS, KVM OVMF and multi-thread TCG OVMF all mounted
the v5 fixture and read the FAT32, NTFS and ext4 `HELLO.TXT` files.
The OVMF boots reached the shell in 11.470 s and 11.820 s respectively.
Inspected the three 1920×1080 desktops with `kstats` and zero stalls.
See `disk-{bios,uefi,tcg}.log` and `disk-review.jpg` in `p11-io/`.

| File in `p11-io/disk-probes/` | SHA-256 |
|---|---|
| `voryael-v0.7.0-pulsar-x86_64-bios.img` | `0bb550465c7835cfdb5a567ae299854f7b1f3de39f8496bc3f4441b9589bc0ae` |
| `voryael-v0.7.0-pulsar-x86_64-uefi.img` | `6847d8ee2e26f4f84736fac4fcb866553443b091726eb23294f6e01a9824ee36` |

##### Before ATA write tuning

[DONE] `target/kernel-overhaul/p11-verify/disk-probes/` contains the
separate development disk builds. `build.sh` and `test_build.sh` passed.
`build_image.sh` initially stopped at missing host `mkntfs`. Extracted
checksum-verified `ntfsprogs` and `libntfs-3g` 2026.11.30-1 locally under
`ntfs-host/` and used the staged `PATH` and `LD_LIBRARY_PATH` for both
image scripts. See `build_image.sh.local.log` and `build_uefi_image.sh.local.log`.
Each disk is 134,217,728 bytes with a v5 data fixture and read-only FAT32,
NTFS and ext4 probes. These are separate from the installed ext4 layout.

| File in `disk-probes/` | SHA-256 |
|---|---|
| `voryael-v0.7.0-pulsar-x86_64-bios.img` | `12c920332cc9f08bbdd19057c1df934782980cb068394b122b047157b86ca9bd` |
| `voryael-v0.7.0-pulsar-x86_64-uefi.img` | `6a151f14fe74b1db12d8c45900c7ab1f501504395c155d8658608427955b14a3` |

[DONE] Four vCPUs, 1 GiB, primary ATA snapshots: `bios/` KVM, `tcg/`
OVMF multi-thread `max` and `kvm-retry/` OVMF `host`. Each mounted v5,
read the other three `HELLO.TXT` files and reached a 1920×1080 desktop
with `stalls=0`. Inspected the rendered screens.

[BUG] `uefi/serial` ended after firmware started the ATA disk during
the first 150 s KVM attempt. The **same image** reached the shell in
11.368 s on TCG and 32.252 s on the KVM retry. On that retry OVMF started
the disk at 22.540 s; `kvm-retry/18.png` (captured at 23.087 s, see
`events.log`) still shows firmware. The original timeout remains recorded.

### Native networking installer

[DONE] **Voryael v0.7.0 — Pulsar** earlier development installer (iteration
14), 268,435,456 bytes. SHA-256
`dba24231e7cc2ba966dded10c9b1116c3042a51c84365ce16b38fc788f084d36`.
The versioned installer, `voryael-v0.7.0-pulsar-x86_64.iso` and
`voryael.iso` all matched in both locations at that checkpoint. `sha256sum --check
voryael-v0.7.0-pulsar-SHA256SUMS` passed in both directories.

- `/run/media/nyyx/Data/Voryael/voryael-v0.7.0-pulsar-x86_64-installer-dba24231e7cc2ba9.iso`
- `/run/media/nyyx/Data/Voryael-files/All-iso/voryael-v0.7.0-pulsar-x86_64-installer-dba24231e7cc2ba9.iso`

[DONE] `target/network/evidence/{installer13,inspect13,relink14,installer14}.log`:
`./build_installer.sh` produced the iteration 13 payload. Rebuilding both
Limine kernels against that disk template produced byte-identical binaries.
Iteration 14 used `tools/make_iso.py` and `tools/archive_iso.py` to refresh
the corresponding source ZIP. Every other file apart from the generated
boot catalog matched iteration 13. `pair14/` contains the extracted files.
Inspection verified six GPT entries, FAT32 ESP, embedded template digest,
RustOS, GPL, Chromium and Noctalia notices and all five pinned Intel
firmware files in both kernels.

[DONE] Compared the 699-entry source archive to the checkout and Cargo.lock
(261 dependency archives, 12 Chromium inputs). The ZIP now includes
`.cargo/config.toml` and the Browser failover regression. `archive-build14.log`
covers 19 local test modules, 63 station tests and both `x86_64-unknown-none`
kernel builds from the extracted ZIP with cached dependencies and offline
Cargo. Existing unused-code and linker RWX LOAD warnings remain. See
[network verification](overhaul-progress.md#stage-pulsar-native-networking).

| Extracted file | Bytes | SHA-256 |
|---|---:|---|
| `kernel.bin` (installer) | 19,464,808 | `33788c468633b788e36b24445114a1df3fd9dfe35f968a4b6a369625a65bed5d` |
| `disk.img` (template) | 201,326,592 | `2090b510f60ba1fe8a5cef9d6f9ae2c80846d92dd244ac0efcd47f707d8a35cb` |
| `system.bin` (installed) | 20,682,808 | `65abb56a3eeafd355965782572c5938f843608df71f6897e50a0b71f1e404b88` |
| `installer-source.zip` | 24,607,054 | `8e64f203eb9c00dfe87831fe31d5cc3377e3b34bc6c1ce8090bd8e38f19a8db2` |

[DONE] Booted the final optical image on SeaBIOS with VirtIO and OVMF
with E1000e (16.68 s to the installer on OVMF). Both acquired DHCP
before Network and disconnected for offline continuation. The SeaBIOS
test also checked absent-radio diagnostics, hidden WPA2 password masking,
cancellation and serial redaction. See `setup14.log` and `setup-ovmf14.log`.
The shared payload passed independent `VWT1` import, wrong-passphrase
retry, Ethernet opt-out, account reseal, login and forget (`profiles13.log`).
[UNTESTED] Physical association and export of a live wireless profile.

[DONE] Full offline installations used iteration 13's optical image with
the identical installer kernel, template and installed kernel. Fresh 192 MiB
ATA disks, QEMU/KVM, 1 GiB RAM, no NIC. The following times in seconds are
from `bios13.log` and `uefi13.log`; the two deployments ran concurrently.

| Firmware | Installer startup | Deployment | Disk-only setup | Login | Safe login |
|---|---:|---:|---:|---:|---:|
| SeaBIOS | 11.32 | 501.742 | 12.42 | 14.22 | — |
| OVMF | 16.32 | 492.736 | 61.04 | 65.24 | 60.13 |

Both passed first-run enrollment, password retries, login, lock, logout,
two-account isolation, ext4 checks, SDK, Code save/readback and Browser.
OVMF safe graphics authenticated and kept firmware scanout with a
VirtIO GPU present. Neither run required a retry. The intermittent
earlier pre-kernel OVMF timeout remains unexplained. `esp13.log` records
`::system.bin` readback at ESP offset 35,651,584 on both disks, the
encrypted import disk and the network fixture. All four matched the
installed binary above byte-for-byte.

#### Preserved networking builds

`checksums14.log` verifies all 42 current and preserved files for these
seven builds, including both aliases in each directory. Earlier filenames
append the first 16 SHA-256 digits before `.iso`, in both directories.

| Previous build | Installer SHA-256 |
|---|---|
| Networking 13 | `2b9494e7af4233bd390011990990386df95eddf9fef0286be18dc2d8df121726` |
| Networking 12 | `669aa73475b64a04e579a9a88daaf6db5fe943d595e9be7d1b3953f74924b755` |
| Networking 11 | `98899dff8a72a47b7a4ae5859a21d69c9fe494385426f6a547eb1843eb664be5` |
| Networking 10 | `147341bf8a7555e455494916a33f21d4519995c1c39f85d6244802779ee989cf` |
| Networking 8 | `14dca3bd35a114d76c5c6f87cae4eaa26823dd5670fd6f9e67ca12d81147b4f6` |
| Dock | `ecfcfa85f87cadd313080819ac0cd6f4e88dca5af6220709c6a4f831244cc775` |

[DONE] Iteration 12: SeaBIOS startup/deployment 14.12/460.382 s and
OVMF 18.94/456.625 s. Both ESP readbacks matched `pair12/system.bin`
(`5a8846942c5e950afd8729cf099300905c65db49889926b0d7610814c8e7a0fe`).
SeaBIOS completed enrollment, authentication, ext4 and app checks.
[BUG] OVMF's first disk boot timed out after 150 s with `starting Boot0003`
and no kernel banner. A copy of the same deployed disk and variables
reached setup in 43.6 s, login in 43.58 s and safe login in 55.1 s.
Enrollment, accounts, ext4, apps and safe graphics passed on that copy.
The retry captures show Limine loading modules; they do not establish the
cause of the original timeout. See `bios12.log`, `uefi12.log`, `esp12.log`,
`retry12.log` and `retry12/boot-*`.

[DONE] Iteration 11: fresh SeaBIOS (11.82/482.623 s) and OVMF
(37.8/473.926 s) passed deployment, enrollment, ext4, account and app
checks, plus safe graphics on OVMF. `esp11.log` verifies both kernels.
`inspect11.log` records template `29c2c23f5b1458204bae480c5b57da1afbb8d696e06bffcb862e4fb299968479`,
installer kernel `eaad0bc3f2bd0009b509215f57111857357a2878b008f734a160d37b0df866b3`,
installed kernel `ffce2560794696e456f5711f243362bb93b5bb82f64efcbabfe118a42fbe2b53`
and sources `a00ca3618f507fd43d20cc3d9f8408398d88fbc2586d693fda071274c4b076f3`.
Iteration 8 passed both firmware paths. Iteration 10 passed SeaBIOS;
OVMF timed out after starting the DVD, before the kernel serial banner.

### Native dock installer

[DONE] Earlier **Voryael v0.7.0 — Pulsar** development installer, 268,435,456 bytes.
Both versioned files and both aliases (`voryael-v0.7.0-pulsar-x86_64.iso`
and `voryael.iso`) in each directory matched SHA-256
`ecfcfa85f87cadd313080819ac0cd6f4e88dca5af6220709c6a4f831244cc775`.
Preserved at:

- `/run/media/nyyx/Data/Voryael/voryael-v0.7.0-pulsar-x86_64-installer-ecfcfa85f87cadd3.iso`
- `/run/media/nyyx/Data/Voryael-files/All-iso/voryael-v0.7.0-pulsar-x86_64-installer-ecfcfa85f87cadd3.iso`

[DONE] `target/visual/dock/settled-{iso,checksums,inspect}.log` and
`settled-pair/`: both copies, all aliases and prior images with suffixes
`-c405f82fa615bf8a.iso` and `-157c8216b751e224.iso` verified. The six GPT
entries and FAT32 ESP passed inspection. The template hash is embedded in
the installer. Source comparison passed for the 618-entry archive including
228 locked crates and 12 Chromium inputs. Checked both upstream notices on
the ISO, ESP and in the ZIP. Limine links retain the RWX LOAD warning.

| Extracted file | Bytes | SHA-256 |
|---|---:|---|
| `kernel.bin` (installer) | 14,288,400 | `1646cdcf8a7c6e8b3ac7d23623401cd507d9504348cb8f4c5f174679dbb3afdf` |
| `disk.img` (template) | 201,326,592 | `43ac02ad35aa5db26cf0daf0ca91c19b062ba0259712f6648e1f3dac8e433db6` |
| `system.bin` (installed) | 15,525,480 | `e1f26ed913bca485f59c4fe238a73ebc3507634c6f2e56096141ff5302f4f92b` |

The extracted `system.bin` matched the [desktop test kernel](visual-overhaul-progress.md#pulsar-native-dock)
byte-for-byte, including readback from the private enrolled disk's ESP.

[DONE] `target/visual/dock/settled-{bios,uefi}.log`: both fresh QEMU
installations from this ISO passed offline deployment to a blank 192 MiB
ATA disk, disk-only first run, two-account setup, password retries,
authentication, owner-only unlock, session reset and private profile
isolation. Both installed ESP copies of `system.bin` hashed to the value
above. System and profile checks passed, as did the SDK sample, Code
save/readback and Browser launch. With a VirtIO GPU attached, the OVMF
safe entry authenticated, retained firmware output and read back the file.
Screens and serial logs are in `settled-bios/` and `settled-uefi/`.

| QEMU firmware | Installer greeting | Confirm to installed | Disk-only first run | Subsequent login screen |
|---|---:|---:|---:|---:|
| SeaBIOS | 11.717 s | 36.925 s | 11.118 s | 12.017 s |
| OVMF | 10.716 s | 35.572 s | 40.458 s | 40.258 s |

Boot intervals run from VM start to the respective serial marker. The
installation interval includes sending the confirmation. The guests ran
concurrently. Physical firmware and devices remain [UNTESTED].

#### First dock build, before the foreground handoff fix

[DONE] **Voryael v0.7.0 — Pulsar**, local installer-only development ISO,
268,435,456 bytes. `target/visual/dock/installer.log` records the build and
verification. Both versioned copies and the `voryael-v0.7.0-pulsar-x86_64.iso`
and `voryael.iso` aliases in each directory matched SHA-256
`c405f82fa615bf8a4a019b9794cb5faf287afc74cfc4f9a1b7b5b78cfee4470b`.
The original bytes are preserved at:

- `/run/media/nyyx/Data/Voryael/voryael-v0.7.0-pulsar-x86_64-installer-c405f82fa615bf8a.iso`
- `/run/media/nyyx/Data/Voryael-files/All-iso/voryael-v0.7.0-pulsar-x86_64-installer-c405f82fa615bf8a.iso`

[DONE] `target/visual/dock/inspect.log` and `pair/`: `--inspect` passed GPT,
FAT32, embedded template SHA-256 binding and source comparison (618 entries,
228 crates, 12 Chromium inputs). Verified the Noctalia MIT notice on the
ISO, in the ESP and in the source ZIP. Installer `kernel.bin` is 14,288,400
bytes (`dce79929609ff77fb3b0bdbfdddd508aff065c22db0e4c2d2a249c5e5e9ac1f8`);
installed `system.bin` is 15,525,480 bytes
(`be054855f45f1d5e27aad107b615c0fa5f22f31e64cd5a1826b793b6000ab2d4`).
See [desktop evidence](visual-overhaul-progress.md#pulsar-native-dock).

[DONE] `target/visual/dock/{bios,uefi}.log`: fresh offline installations on
QEMU ATA under SeaBIOS and OVMF, disk-only OOBE, two accounts, password
validation, login, owner-only unlock, private files, Code, Browser and
ext4 profile checks. OVMF also passed safe graphics with firmware output.

### Advanced Afterglow installer

[DONE] `target/visual/{bibata-iso,bibata-contents}.log` records
the preceding installer-only development build, 268,435,456 bytes. Both
versioned copies and all four aliases matched SHA-256 at build time
`157c8216b751e2248c9e6b39964e18d4965aec037ffb133fc1cbbe1caa1c572b`.
`bibata-pair` passed GPT, FAT32, template binding and source inspection
(607 entries including the pointer source and license, 228 crates, 12 Chromium inputs).
The installed kernel is 15,339,464 bytes, SHA-256
`dc0f9d4500add1f18faeb6892d8902dc82adcceef4335e50d0a6468c4298e05a`.
The earlier custom pointer build is retained with suffix
`-904ab7aea6f43479.iso` in both directories.

- `/run/media/nyyx/Data/Voryael/voryael-v0.7.0-pulsar-x86_64-installer-157c8216b751e224.iso`
- `/run/media/nyyx/Data/Voryael-files/All-iso/voryael-v0.7.0-pulsar-x86_64-installer-157c8216b751e224.iso`

#### ISO 11 before the pointer refresh

[DONE] The preceding image, SHA-256
`49126ff16b0f8a676b73cbcaf18f969895d9bf8a273c1b62583610ae348bd8d3`,
is retained with suffix `-49126ff16b0f8a67.iso` in both locations.
The archive script retained prior installers with suffixes
`-4c31c1b6b35764ca.iso`, `-3d9084023caad87f.iso` and
`-27bafda1cd0a44b3.iso` in both directories. The `iso11-pair` extraction
verified GPT, FAT32, the embedded template digest, the Chromium notice,
603 source ZIP entries including 228 locked crate hashes and 12 Chromium
inputs. `disk.img` SHA-256:
`d1e1756c1b77a536bc2cfd02d2686d66ea497ddf17f573cb6a5c5171e3618f5a`.
The 15,327,088-byte ESP `system.bin` matches the desktop test kernel:
`4e669a2d03a5d9447924e43ab56d694b3bc10e4637a434f333e68c030727a563`.
The 14,098,752-byte installer kernel hash is
`adb072f9114f6e7665a9cd0b6158edf2ef2cf1e86bea929f9ec63fb7a0cbd6ce`.
See [desktop and installer tests](visual-overhaul-progress.md#advanced-afterglow--pulsar-working-tree).

[DONE] Fresh installations from ISO 11 on disposable QEMU disks:

| Log in `target/visual/` | Firmware and route | Target | Confirmation to completion |
|---|---|---:|---:|
| `iso11-bios.log` | BIOS ATA | 192 MiB | 48.346 s |
| `iso11-uefi.log` | OVMF ATA | 192 MiB | 47.294 s |
| `iso11-nvme.log` | OVMF NVMe | 256 MiB | 52.853 s |
| `iso11-sata.log` | OVMF ICH9 AHCI | 192 MiB | 43.386 s |

These are concurrent test runs, not controller benchmarks. Each installed
offline and booted from the target alone. The OVMF ATA run also selected
the installed safe graphics entry on its private image, authenticated at
800×600, retained firmware scanout with VirtIO present and read back the
file saved in Code.
NVMe namespace 1 used a blank 256 MiB target with a manual 64 + 32 MiB
split; ICH9 AHCI port 0 used 192 MiB. Both Limine entries retained the
selected disk route. The runs checked first-boot enrollment, rejected
credentials, owner-only unlock, private ext4 profiles, the SDK sample,
Code save, Browser and offline filesystem integrity. `ext411` installed
the extracted kernel/template pair (45.641 s), matched the installed
kernel hash and refused a substituted root UUID before login or staging
without changing the disk. Both the NVMe and SATA ESP kernel readbacks also
matched `iso11-pair/system.bin`. `iso11-corrupt.log` records refusal of a
modified ESP payload with the target hash unchanged.

[DONE] `update11.log` used a private copy of the enrolled desktop fixture
with the current installed kernel. Verified HTTPS, interrupted download,
offline staging, Settings approval, replay refusal, both signed sets on
ext4, private profile isolation, package changes, key rotation and
interrupted writes. An unbootable authorized trial stayed isolated.
Rollback retained the replay floor, private data and Browser access.

[DONE] Intermediate build before the Launchpad pin-order fix:
`27bafda1cd0a44b3825f475e9a721f6d053826c9f5b918f1b924a261bdf080f3`.
`iso10-{bios,uefi,nvme,sata}` passed installation and profile checks.
`iso10-protect.log` covers USB preference writes and read-only rejection,
entropy refusal, unrelated-disk preservation, interrupted copy and enrollment,
torn publication, rejected plan changes and refusal to overwrite new data.
`ext410`, `iso10-corrupt` and `update10` passed wrong-root, media integrity,
signed package and rollback checks.

[DONE] Intermediate build before the output-boundary fix:
`target/visual/{installer7,iso7-sha256,iso7-contents}.log`. The 268,435,456-byte
installer SHA-256 was `3d9084023caad87f106c01f2ec032716ca175cb7de5b2aec07112c3b64c9a871`.
`iso7-bios` and `iso7-uefi` passed ATA installation (42.787 and 40.984 s
from confirmation to completion), disk-only setup, login, owner-only
unlock and profile isolation. `iso7-corrupt` refused a changed payload.
`update7.log` records signed HTTPS delivery, interrupted download and
staging, replay refusal, private profile isolation, package changes and
authorized rollback after a failed boot. These runs used the earlier
15,326,648-byte installed kernel, `a198d1c3a125bf63c1941affa1252e40024a3747af605a5d2a662eebfcbe159e`.

### Standalone installer and separate first boot

The following `target/oobe/` tests describe the pre-overhaul build.

The [source and license ledger](../installer/slint/README.md) records the
upstream revisions and how the build compiles a subset of Chromium's OOBE
contracts. [DONE] `target/oobe/{workspace5,tests5,bare-install5,bare-installed5}.log`:
locked workspace build, 97 passing tests, one ignored, and both separate
`x86_64-unknown-none` compile checks using the matched Rust 1.100.1 sysroot
and portable backends. ISO kernels use `kernel/Makefile`'s Limine link.
Warnings include unused feature-specific code and the Argon2 future
compatibility notice.

[DONE] `target/oobe/iso5.log` and `iso5-sha256.log`: **Voryael v0.7.0 — Pulsar**,
installer, 268,435,456 bytes. Both copies and both pairs of aliases
(`voryael.iso`, `voryael-v0.7.0-pulsar-x86_64.iso`) independently matched
SHA-256 `4c31c1b6b35764ca22ccca77604d38355e8fa8e462b3905aa06a6ae190da4e76`.

- `/run/media/nyyx/Data/Voryael/voryael-v0.7.0-pulsar-x86_64-installer.iso`
- `/run/media/nyyx/Data/Voryael-files/All-iso/voryael-v0.7.0-pulsar-x86_64-installer.iso`

[DONE] `iso5-contents.log`, `iso5-upstream.log` and `iso5-pair/`: the
six-partition template passed `sfdisk --verify`; the FAT32 ESP passed
`fsck.fat -n`. The `disk.img` digest embedded in the installer is
`d4bfe74732472029298fff922844aaacaf10e8c5f53c6b3edd5d9c93a3320324`.
ESP `system.bin` SHA-256:
`84521b9f32f94819eb513cc171c33b8f6d8a9d86d2b7ed22fbd67b36b30db185`.
The 598-entry source ZIP passed integrity and local-file comparison,
including 228 crate archives checked against `Cargo.lock`. The Chromium
license matched the pinned upstream, ISO and ESP. The 12 unchanged
Chromium inputs matched the downloaded login tree byte for byte.
`iso5-notices.log` also checks the ESP copies of the GPL, Liberation font
and Intel firmware licenses and the ext4 notice in `accounts.zip`.
Both kernel configurations passed `cargo check --locked --offline` from
the extracted ZIP using the host Cargo cache (`iso5-source.log`). This
check does not rebuild the Browser or establish a fully offline ISO build.

#### Build five: disposable QEMU disks

Times are from starting `ERASE` input through the completion event, excluding
first boot. All paths are under `target/oobe/`. The BIOS qualification disk
uses the ISO's exact kernel and template on a private Limine boot disk;
the UEFI tests boot the ISO itself.

| Log | Boot and target | Results |
|---|---|---|
| `iso5-bios.log` | BIOS, primary ATA, 192 MiB | [DONE] 45.943 s. Two accounts, SDK sample, Code, Browser, login, lock and isolation. Installed kernel hash matched. A substituted root UUID blocked login and staging without writes. |
| `iso5-ata.log` | OVMF, primary ATA, 192 MiB | [DONE] 53.008 s. Automatic split, SDK sample, Code, Browser, then authenticated again in safe graphics and read the saved file on firmware scanout. |
| `iso5-nvme.log` | OVMF, NVMe namespace 1, 256 MiB | [DONE] 62.775 s. Manual 64 + 32 MiB profiles, SDK sample, Code and Browser. |
| `iso5-sata.log` | OVMF, ICH9 AHCI port 0, 192 MiB | [DONE] 49.102 s. Automatic split and Browser. |
| `iso5-multi.log` | BIOS, existing ATA plus blank NVMe | [DONE] Selected and installed on NVMe only, then enrolled from disk. ATA SHA-256 unchanged. |
| `iso5-restart.log` | BIOS, primary ATA, 192 MiB | [DONE] Ejected installer, restarted from the completion screen, enrolled in Spanish and logged in again. One OOBE start. Read back UTC +2, US date, 12-hour clock, Ethernet off, Mint and Landscape. |

The two-account harness checked both Limine selectors, initial pending
locator, disk-only enrollment and login, independent Argon2id verification,
private files, session reset, `fscheck`, `e2fsck -fn`, ownership and modes.
`iso5-esp-audit.log` additionally compares the EFI loader, system kernel
and Chromium notice on SATA and both NVMe installs and checks FAT32 and
cleared transaction markers. `iso5-trials-{nvme,sata}.log` records OVMF
update snapshots reaching login without changing either source image.

[DONE] `iso5-privacy.log` and `iso5-net-{on,off}/ethernet.pcap`: booted
two installed ATA snapshots with QEMU e1000. Both captures had only the
24-byte header at login. With automatic Ethernet enabled, the guest
acquired a DHCP lease after authentication (1,888 capture bytes). With
it disabled, the capture remained empty through logout and reboot to
login. Both hostnames persisted and both source image hashes matched.

[DONE] `iso5-protection.log`: named USB preference read/write, read-only
refusal, missing entropy, nonblank disk refusal, unrelated disk integrity,
interruption during verification, same-media retry, interruption before
password entry, and prepared/torn publication recovery. A ready account
with no valid binding or intent could not enroll or log in.
`iso5-retry-guards.log`: cancelled a copy on a 256 MiB target. Retrying
with a changed split and retrying after adding data at 64 MiB (inside the
expanded profile area) both failed with unchanged whole-disk hashes.
`iso5-handoff.log` records GPT inspection and RAM-backed Try file operations
with an unchanged existing disk. `iso5-power.log` records QEMU shutdown.

[DONE] `iso5-migration.log`: converted a private v5 fixture with this
build's template, booted with the original longer passwords, checked files,
account isolation, Browser and clean logout. Refused migration over an
existing destination, a nonempty disabled slot and existing update state.
The interrupted copy did not publish a destination.

[DONE] `iso5-corrupt.log` records refusal of a changed ESP payload
before writes. `iso5-region.log` records cancellation while scanning a
256 MiB target. Both whole-disk hashes were unchanged. `iso5-touch/`
records a one-account installation through completion, Back as the default
confirmation choice and focus restoration after closing the log. See
[visual checks](visual-overhaul-progress.md#standalone-setup-and-first-run).

Earlier OOBE images, each 268,435,456 bytes, retained in both directories
with the first 16 digest characters appended to the installer stem:

| SHA-256 | QEMU evidence under `target/oobe/` |
|---|---|
| `17fb0ebf70b4601a4c337142d90efabbce96e0b8276d152fa936108e19914415` | [DONE] Initial ATA UEFI first boot, Try, safe graphics |
| `6194f3ab43c568826f9cc0c187040ea9367425312e5037f4069e8a5495b893a4` | [DONE] `nvme3.log`, `ich9-bios.log`, `sata2.log`, `protection2.log`; [UNTESTED] full KVM ATA UEFI sequence after a timeout in `ata2.log` |
| `1a9620b43043773e140cd8d170b6619ba802f9dd8b82de9e45d1d0711c507aa5` | [DONE] `final-{ata,bios,nvme,sata,protection}.log`, `corruption.log`. [BUG] Repeated VirtIO tracking IDs cancelled stationary taps; fixed and exercised on the next build. |
| `cfbcea4fa547c4b377e889bf3f709dfa022f4c724852f7531dfbee87e4737924` | [DONE] `iso4-{bios,ata,nvme,sata}.log`, `iso4-{region,4k,existing,guards}.log`, `iso4-{touch,mouse,diagnostics}/`. [BUG] Signing a new installed kernel exceeded the former 8 MiB system bundle limit (`oobe-update.log`). |

Build four passed ATA BIOS and OVMF, ICH9 AHCI OVMF and NVMe OVMF
(manual 64 + 32 MiB). ATA and NVMe ran Code and the SDK example; the
NVMe safe boot read the saved file. The guard cases refused an altered
ESP and a cancelled copy containing newly added data, with identical
before/after target hashes. The inspected existing GPT and Try session
also left their disk unchanged. Snapshot boot trials of earlier ATA, AHCI
and NVMe installs (`trials.log`) were login checks, not signed upgrades.

[DONE] `oobe-update2.log`: the revised signer, verifier and manager ran
against a disposable copy of the fourth build's ATA BIOS installation,
using a freshly built installed kernel with the test root. Verified HTTPS,
interrupted download, guest Settings approval, replay rejection, two signed
ext4 package sets, key rotation, interrupted bank writes, failed-boot
isolation and authorized rollback retaining the replay floor. Package set
two was 440,298 bytes. This was not an update to either archived ISO.

### Historical pre-OOBE builds

- 50 GiB capacity build: `voryael-v0.7.0-pulsar-x86_64-installer-b2da5873fa7a257d.iso`, 268,435,456 bytes.
- SHA-256: `b2da5873fa7a257d01c77ce10a88f9358fe3062c3bb820a8fbe6fa978c6314dd`.
- [DONE] `target/ext4/size50/iso-build.log` and `iso-contents.log`: verified
  installer-only menu, GPT template, bundled sources, notices and matching
  checksums in both locations. Both retain the 16 GiB build
  `voryael-v0.7.0-pulsar-x86_64-installer-461fadd691c549d0.iso`, SHA-256
  `461fadd691c549d04f735d16ece6c30f6064e9e45ebede7a2330e5c7e819038a`.
- [DONE] `target/ext4/size16/iso-build.log` and `iso-contents.log`: verified
  both ISO copies, installer-only menu, template GPT, bundled source and
  ext4 notices. Both locations retain the previous disk-selection installer
  `voryael-v0.7.0-pulsar-x86_64-installer-dcf164114424b553.iso`, SHA-256
  `dcf164114424b5536b1f4a6cfeb618bc606d18f1f5d4ede55e49c1fce35462b8`.
- [DONE] `target/ext4/select/`: bare-metal installer and ISO builds,
  QEMU mouse-driven install to completion on 192 MiB, direct Enter selection
  on 3 GiB, and inline errors for missing, undersized and first-sector
  nonblank disks. Previous password build preserved with digest prefix
  `63beba5934eb6ad3`.
- Project: `/run/media/nyyx/Data/Voryael/`.
- Archive: `/run/media/nyyx/Data/Voryael-files/All-iso/` via
  `VORYAEL_ISO_ARCHIVE_DIR`. Both copies and the compatibility and latest aliases
  matched. Both locations retain the fixed-size ext4 installer
  `voryael-v0.7.0-pulsar-x86_64-installer-9f600b9aa38f730f.iso`, SHA-256
  `9f600b9aa38f730f405cde82f12ae3b0047ddbc1304de5b9936dbe368734988c`,
  and the earlier v5 installer
  `voryael-v0.7.0-pulsar-x86_64-installer-274afce2653dc12c.iso`, verified
  SHA-256 `274afce2653dc12c46e1edff3aa035a7949c8db506974bb067f6f3a6a317223a`.
- [DONE] `target/ext4/password/`: locked workspace build, 96 passing tests
  (one ignored), bare-metal installer build and verified ISO copies.
  `bios.log` and `bios/password-length.png` cover the new 4–16 character
  policy. QEMU BIOS rejected 3 and 17 characters and retried a mismatch.
  Both boundary lengths passed independent Argon2id checks and disk-only
  login on a disposable 192 MiB disk. The installed kernel hash matches
  the preceding build. The original 5 GiB tests used that preceding build.

### 50 GiB capacity qualification

Evidence under `target/ext4/size50/` using the **pre-OOBE** installer:

- [DONE] `workspace-build.log`, `workspace.log`, `bare.log`, `journal.log`:
  locked workspace build, 96 passing tests (one ignored), both bare-metal
  kernels and 16 optimized journal tests passed. Profiles of 25,520 and
  51,024 MiB cover the maximum two- and one-account layouts. 32,769 MiB
  exercises the first 16-inode group geometry. Directory creation crossed
  group zero, followed by remount, namespace and physical ownership audits.
- [DONE] `high.log`: interrupted a committed write to group 398 in a sparse
  51,024 MiB profile. After replay, native readback, `e2fsck -fn` and
  `debugfs` passed for block 13,048,099 (byte 53,445,013,504). This is
  host fault injection. Offline header checks included a 47,507 MiB profile
  for a decimal 50 GB disk. `updater-bounds.log` checks the account layouts
  and refusal even one sector over the limit.
- [DONE] `above.log` and `above/refused.png`: QEMU/KVM refused a 51,201 MiB
  disk with matching full-disk hashes before and after the test.
- [DONE] `uefi.log`, `uefi-gpt.log`, `uefi/`: QEMU/OVMF installed on
  50,000,000,000 bytes in 3,059.089 seconds after confirmation. Both GPTs
  passed independent CRC checks. The backup header occupied LBA 97,656,249;
  the ESP at 47,525 MiB held the ISO's system kernel. The 23,762 and
  23,761 MiB profiles passed offline checks. Disk-only login, account
  isolation, locking, Code and Browser passed. The safe graphics entry
  authenticated and read the saved file after reboot.
- [DONE] `max.log` and `max/`: BIOS installed on 51,200 MiB in
  3,215.076 seconds including input. A nonzero final byte was refused
  without writes. GPT, single-user login, persistence, offline checks and
  cold readback in the final group passed (block 13,048,094, disk LBA
  104,388,848). `target/oobe/previous-max-check.log` rechecked both GPTs
  and the previous system kernel. These large-disk runs are historical
  capacity evidence, not timings for the new wizard.

### 16 GiB capacity qualification

Evidence under `target/ext4/size16/`:

- [DONE] `workspace-build.log`, `workspace.log`, `bare.log`, `journal.log`:
  locked workspace build, 96 passing tests (one ignored), installer and
  installed kernels, and 16 optimized journal tests. The 8,112 MiB and
  16,208 MiB profiles cover both account layouts. An 8,193 MiB profile
  exercises the first group in a second descriptor block.
- [DONE] `high.log`: interrupted a committed write during checkpoint in
  group 126 of a sparse 16,208 MiB profile. After replay, native readback,
  allocation and namespace audits, `e2fsck -fn` and `debugfs` passed. The
  recovered file occupied block 4,134,690 (byte 16,935,690,240). This is
  host fault injection. `updater-bounds.log` checks the offline account
  split and rejects disks even one sector past the limit.
- [DONE] `above.log` and `above/refused.png`: QEMU/KVM rejected a 16,385 MiB
  ATA disk before setup, with identical full-image hashes before and after.
- [DONE] `uefi.log`, `uefi-gpt.log` and `uefi/`: the ISO installed under
  QEMU/OVMF on 6 GiB in 444.456 seconds from confirmation. Both GPT headers
  and arrays passed CRC checks. The FAT32 ESP at 5,986 MiB held the same
  system kernel as the ISO. Both 2,992 MiB profiles passed offline checks
  after logout. Disk-only boot, authentication, lock, account isolation,
  Code and Browser passed. The safe graphics boot read the saved Code file.
- [DONE] `max.log`, `max-gpt.log` and `max/`: QEMU BIOS refused a 16 GiB
  disk with a nonzero final byte and preserved its full-image hash. On
  the blank disk, installation took 923.3 seconds including input under
  software emulation. Both GPTs passed CRC checks, the backup header was
  at LBA 33,554,431 and the ESP at 16,226 MiB contained the ISO's system
  kernel. Disk-only login, the 16,208 MiB profile (4,149,248 blocks),
  file readback after logout and login, and offline updater checks passed.
- [DONE] `high-restart.log` and `max/high/{write,restart}.log`: ran
  `last_group_restart` separately under QEMU/KVM on a private copy of
  that installation. Unwritten extents forced a guest write to the final
  block group. A fresh VM read `lastgroup` from `/upper`. Both guest checks
  reported zero errors, warnings and namespace anomalies. `e2fsck -fn`
  passed and `debugfs` confirmed the bytes at profile block 4,134,691
  (disk LBA 33,081,624). The max-size test now includes this check.

### Previous variable-capacity ISO

- Both locations retain `voryael-v0.7.0-pulsar-x86_64-installer-2367d23d1c1cec8d.iso`,
  SHA-256 `2367d23d1c1cec8d219c110355e2d3877de208057531314a71ae1686651da9a0`.
- Evidence: `target/ext4/size/iso-build.log` and `iso-contents.log`.
  The installer-only menu, six-entry GPT, source bundle (including
  `partition/install.rs`) and license notice passed inspection. Extracted
  `kernel.bin`: `885c044acf38478d7571237f0508f7a87e9457c6904c3bec311cae64a4c7bd37`;
  `system.bin`: `92309506b9e0aca82e4c0f652adb74a68cc96c6d49fa163bdce97b987ff399ca`.

### Original 5 GiB qualification

Evidence under `target/ext4/size/`:

- [DONE] `workspace-progress.log`, `workspace-progress-test.log`,
  `bare-progress.log`, `optimized-final.log`: locked workspace build,
  96 passing tests (one opt-in FAT case ignored), both bare-metal builds
  and all 16 optimized journal tests. Sparse host files covered 129 MiB
  (1 MiB final group), 432 MiB and 4,944 MiB profiles. Native writes of
  66 × 2 MiB crossed the first block group on the 432 MiB volume. Recovery,
  physical ownership and namespace checks, `e2fsck -fn` and independent
  `debugfs` readback of the last file passed.
- [DONE] `high-lba.log` and `high-lba-release.log`: the extended test
  reserved 4,880 MiB with unwritten extents on a 4,944 MiB scratch profile.
  It interrupted the first home write in block group 38 after journal
  commit and verified recovery on remount. `debugfs` mapped the recovered
  file to block 1,250,912 (byte 5,123,735,552); contents and independent
  `e2fsck -fn` passed. This is host fault injection, not a physical power cut.
- [DONE] `preflight.log`: a preliminary raw-media BIOS install on a 1 GiB
  QEMU ATA disk created one 848 MiB account, booted and passed `fscheck /`.
  `staging.log`: a signed system candidate on a stopped copy placed the new
  kernel at the shifted ESP (866 MiB), preserved both profile slots and
  passed cancellation with an identical original disk hash. Full update
  approval and rollback results below refer to the earlier migration run.
- [DONE] `below.log` and `above.log`: the new ISO rejected 191 MiB and
  5,121 MiB ATA targets before serial entry; whole-image hashes matched.
- [DONE] `cancel.log`: a 1 GiB `QM00001` target reached the 848 MiB
  profile check. Escape stopped it before formatting or publishing the
  locator. Booting the partial disk reported an incomplete installation.
  The existing failure screen shows the cancellation reason in its log.
- [DONE] `bios.log` and `uefi.log`: two-account ISO installs on 192 MiB
  BIOS and 1 GiB OVMF disks took 32.120 s and 84.696 s respectively from
  confirmation to completion. Both booted disk-only, checked credentials,
  isolated accounts, saved Code files, ran Browser and passed guest and
  offline checks. The OVMF safe entry authenticated and read the saved file.
  `esp-dual.log` verifies matching primary/backup arrays and header CRCs,
  both FAT32 volumes and identical installed `system.bin` hashes at ESP
  offsets 34 and 866 MiB. Clean snapshots precede the safe boot test.
- [DONE] `max/nonblank.log`: on the 5 GiB QEMU disk with serial `QM00001`,
  a nonzero final byte stopped installation before payload writes. The
  before/after hashes of the entire disk matched.
- [DONE] `max.log` and `max/serial`: after clearing that test byte, the
  ISO installed on the full 5 GiB ATA disk in QEMU/KVM (824.208 s including
  input). GPT verification, disk-only authentication and a 4,944 MiB
  profile (1,265,664 blocks) passed. The guest wrote `capacity`, reported
  zero errors, warnings or namespace anomalies, and read `persisted` back
  after logout, restart and login. The offline updater verified the root,
  active account and unused slot before and after the session.
- [DONE] `decimal.log`: the ISO installed in 314.616 s after confirmation
  under QEMU software emulation on a 5,000,000,000-byte ATA disk. This
  exercised a partial final read batch and a non-MiB-aligned disk end.
  The backup GPT header occupied the exact last sector. Offline checks,
  disk-only login, `fsinfo /` (1,175,552 blocks, 4,592 MiB), `fscheck /`
  (no errors, warnings or namespace anomalies) and logout passed.

To check the new installer on fresh disposable disks:

```sh
iso=voryael-v0.7.0-pulsar-x86_64-installer.iso
sha256sum -c voryael-v0.7.0-pulsar-SHA256SUMS
python3 tools/test_pulsar.py "$iso" target/ext4/size/new-bios --install bios
python3 tools/test_pulsar.py "$iso" target/ext4/size50/new-uefi --install uefi --disk-bytes 50000000000
python3 tools/test_installer_media.py "$iso" --disk-mib 51200 --work target/ext4/size50/new-max
```

Add `--kvm` to the last command for KVM. Use `--disk-mib 191` or `51201` with
fresh work directories for out-of-range refusal.

### Previous fixed-size ISO (9f600b9aa38f730f)

`target/ext4/iso/build.log` and `contents.log` record the previous build.
Its `kernel.bin` and `system.bin` matched the QA7 installer and system
binaries byte for byte. The menu exposes setup, safe setup and read-only
diagnostics. The embedded source bundle, ext4 license notice, blank
locator and all three empty slots were checked independently.

The ISO tests use `target/ext4/iso/`, separate from the earlier raw-disk
fixtures. `tools/test_pulsar.py --install` requires an ext4 root locator.
`tools/test_installer.py` checks the root-owned credentials and profile
UUIDs, runs guest filesystem checks and extracts clean snapshots after logout.
`single.log` records a one-account BIOS install, disk-only authentication,
identification of both mounts, clean logout and a byte-for-byte empty unused
slot. `identities.log` records eight distinct UUIDs across the single-user
and two dual-user installations. Each filesystem had journal inode 8.
All three extracted ESPs passed `fsck.fat -n` and contained the same
`system.bin` as the ISO (`installed-kernels.log`), SHA-256
`6a41bd76dc854e93fa927e566e36f1f90eb144c4b3a365ce8f2fe44ab27d861a`.

The two-account BIOS and OVMF installations took 39.630 s and 38.278 s
from confirmation to completion. Both passed disk-only login, lock and
logout, account isolation, Code saves, Browser and offline checks (`bios.log`,
`uefi.log`). Both guests reported zero errors, warnings or namespace anomalies
on the system and first profile. The OVMF safe entry authenticated, retained
firmware scanout and read back the Code document (`uefi/safe.log`).
The installer review screen shows `GPT / ext4 / Limine / offline desktop`.
`media.log` records refusal of a nonblank target and missing hardware
entropy, an unchanged unrelated disk, and denied login after an interruption
during payload verification. Named USB preference save/load and read-only
refusal also passed. All writes targeted disposable QEMU images.
`update-layout.log` records offline updater admission of the stopped
two-user BIOS installation. Its system volume hash matched the clean
logout snapshot. Signed update and rollback results below refer to
the earlier migrated disk, not a second update trial on this ISO.

## Milestones

| Stage | State | Evidence and remaining gate |
|---|---|---|
| A — audit | [DONE] | `overhaul/rebirth`, starting HEAD `984034e`, local desktop changes captured in `target/ext4/baseline/start.patch`. Locked build, 74 tests, QEMU authenticated boot and optimized v5 memory baseline. |
| B — inspection | [DONE] | Native reader on clean, supported 1, 2 and 4 KiB `mke2fs` images; damaged checksums and dirty volumes refused. QEMU ATA `/ext4` read-only listing, denied write, identical image hash (`qemu-stack.log`). |
| C — writer and recovery | [PARTIAL] | Native formatter, extents, allocation, links, sparse file above 8 GiB, metadata, full-data JBD2, replay and offline checks. Larger geometries, broader corrupt-media and hardware failure coverage still required. |
| D — VFS and security | [PARTIAL] | `AccountVolume`, profile confinement, metadata, checked handles, mount flags, barriers, explicit finish. Private single-user trees only; no general multi-user root or POSIX ACL policy. |
| E — consumers | [PARTIAL] | Code, Browser, login/lock/logout, separate accounts and signed system/package updates exercised. Signed package sets are on ext4. Bundled tools and the boot modules are still kernel/ESP payloads; a general persistent system log is outstanding. |
| F — installation | [PARTIAL] | Independent UUID-bound root and per-account `/`. QEMU ATA, NVMe and ICH9 AHCI installs and disk-only boots. Blank disks only, manual private split only, no physical qualification. |
| G — recovery/export | [PARTIAL] | Verified profile export and offline conversion to a new installed image for the stock v5 layout. Enrolled systems and nonempty package state require a separate transfer protocol. No automatic retirement or installed migration UI. |
| H — release | [PARTIAL] | Previous driver retired from the active system. Enrolled-disk migration and broader fault qualification remain. Local development media only. |

## Source review

Audit checkouts are under `target/ext4/audit/`. Original source and
dependency notices: [LICENSES/ext4-core.txt](../LICENSES/ext4-core.txt).

| Reviewed revision | Decision |
|---|---|
| [antimatter-studios/rust-fs-ext4](https://github.com/antimatter-studios/rust-fs-ext4/tree/caf015b339a697936289c0b35eff540ea0c76a9b) | MIT, 0.9.0. Selected for its actual descriptor/commit encoder, replay walker, extent updates and checksums. Ported the driver core to `no_std` with `alloc`; omitted CLI, host devices, FFI and host-only layers. |
| [antimatter-studios/rust-fs-core](https://github.com/antimatter-studios/rust-fs-core/tree/9ef5c0d03ce862a874ccbfc6b28306d3255df0ba) | MIT. Reviewed block, cache and file abstractions. Avoided the host file/layer stack; implemented the byte interface on bounded native sectors. |
| [Starry-OS/rsext4](https://github.com/Starry-OS/rsext4/tree/984201f0a1002dac84739a08a26393c4b116b859) | No verifiable license grant in inspected revision; journal I/O panic paths. No code imported. |
| [arihant2math/ext4plus](https://github.com/arihant2math/ext4plus/tree/382b9e0a65a4b5155015992aee74ff2a798764f8) | MIT or Apache-2.0. Its staged transaction writes to home locations; insufficient for the required durable JBD2 protocol. |
| [nicholasbishop/ext4-view-rs](https://github.com/nicholasbishop/ext4-view-rs/tree/2239803df353cd657b90b902fbcea095dcd85364) | MIT or Apache-2.0, `no_std`, `crc` and `bitflags`. Read-only API; a second parser would duplicate the chosen core. |

Compared [JBD2 documentation](https://docs.kernel.org/filesystems/ext4/journal.html),
e2fsprogs `76b5934a82daa43cd54125c7f31c66139c49bd3c` and Limine
`7166c8600f2aba95b4ea171f4cf4131515f8ea1e`. No Linux runtime or Linux
filesystem code is linked. The workspace driver uses locked `bitflags` and
`spinning_top`, local Castagnoli CRC32C and a trusted clock/owner callback.
The isolated historical exporter uses `sha2`. The Limine stack request
is 256 KiB after a QEMU early-boot stack fault (`qemu/fault.log`).

## Compatibility matrix

| Media | Access | Contract |
|---|---|---|
| Selected external ext4 | Read only | Clean state, extent feature, 1/2/4 KiB blocks, at most 16,384 groups. Optional clean internal journal at inode 8. `ext4.rs::inspect` is the allowlist. |
| Native volumes | Exclusive read/write | 16 MiB system, 16–2,096,976 MiB installed profile, 16 MiB Live profile, 4 KiB blocks, 256-byte inodes, 64-byte descriptors, 32,768 blocks/group, initialized or validated lazy groups, nonzero UUID. CRC32C `metadata_csum`, `has_journal filetype extent 64bit sparse_super large_file` only, plus transient `needs_recovery`. |
| Other ext4 | Refused for writes | No external journal, flex groups, journal-less writes, bigalloc, inline data, encryption, casefold, verity, fast commit or arbitrary feature upgrades. Unknown or dirty external media are not repaired. |
| FAT32 / NTFS | Existing policy | FAT32 edits require its separate provisioned redo trailer. NTFS remains read-only. The ordinary ESP is managed separately. |

Clean inspection additionally allows compatible `ext_attr`, `resize_inode`,
`dir_index`, `sparse_super2`, `orphan_file`, `flex_bg`, `metadata_csum_seed`,
`huge_file`, `gdt_csum`, `dir_nlink` and `extra_isize` flags. Admission
does not guarantee every inode is supported. No path follows a symlink out
of its mount. A failed mount never retries with feature bits cleared.

## Journal, cache and recovery

`mkfs.rs` writes checksummed ext4 metadata and an internal 1,024-block JBD2
journal. Its superblock is slot zero; the remaining 1,023 slots form the
ring. It uses 64-bit tags, revoke support, checksum v3 and a UUID-bound
checksum seed. The formatter publishes the primary superblock after a
barrier. The writer sets `needs_recovery` durably before accepting edits.

1. Flush descriptors, escaped data and any revoke records.
2. Write and flush the checksummed commit.
3. Publish and flush the journal start/sequence. Before this point the old
   home state is authoritative.
4. Checkpoint full data and metadata to their home blocks and flush.
5. Clear the journal start, advance the sequence and flush. `sync` checks
   the cursor; only explicit successful unmount releases `needs_recovery`.

The kernel serializes VFS access. The core serializes mutations; raw core
readers must also be serialized against writers by their owner. Per mount
the clean cache holds 64 blocks. A replay stages at most one ring of payload
plus bookkeeping. Recovery checks transaction order, tag flags, UUIDs,
payload/commit CRCs, revokes, bounds, journal mapping, immutable geometry,
descriptor locations, bitmap checksums/counters and reserved bits. All
installed volumes get a physical block ownership scan and namespace audit
before checkpoint. Sparse backup superblocks and descriptor tables count
as metadata. The ownership map keeps a variable-length prefix per 128 MiB
group, typically one byte of bits per unused ordinary group, plus vector
and allocator overhead. A densely populated 2 TiB volume could require
64 MiB of bits. Through 512 groups the native formatter uses at most 8,192
inodes; above that it uses 16 per group, up to 262,144. The inode count
does not increase the namespace audit limits. The audit checks directory block
checksums, dot entries, names, duplicates, types, allocation and link counts.
Limits: 1 MiB per directory, 8,192 entries per directory, 32,768 entries
in total including `.` and `..`. Exceeding those bounds can prevent a
successful audit or recovery even with free inodes and blocks. A published
log without a complete first commit fails closed.
Incomplete trailing records are ignored after a complete transaction.
A torn primary requires a verified committed replacement or a demonstrable
split between the recovery bit and its CRC on a clean log. Arbitrary CRC
damage is not restamped. Failed writes/barriers retire the writer.

The account adapter uses the authenticated UID/GID, checks search access on
each ancestor and refuses special files, foreign owners and unsupported
inode flags. Private profiles accept regular-file hard links and relative
symlinks with at most 12 traversals, no `..` and no absolute targets.
System storage, Browser database access and preference brokers reject aliases.
Grants track a path,
inode and generation; moves revoke subtree grants. The bounded 128-entry
grant cache may evict older handles. Account whole-file reads are limited
to 8 MiB; atomic create/replace requires a contiguous run of at most 2 MiB.
Account positional writes are limited to 256 KiB. Explorer streams large
copies in 128 KiB chunks and skips holes. The final exclusive rename
publishes the name after flush. Check private `.copy-*.part` files after
a crash. The desktop serializes operations and can pause during a large file.
Browser retains its 16 handles, 256 KiB file and 64 KiB request limits.

## Installer and recovery guide

Use **Install Voryael**, select language, keyboard and region, then review
the automatic Ethernet lease, [try Wi-Fi](wifi.md#setup-and-desktop) or
continue offline. Choose **Select disk** or Enter. Use a **blank disposable
QEMU disk from 192 MiB through 2 TiB**, 512-byte sectors: primary ATA,
one NVMe controller with namespace 1, or Intel ICH9 AHCI port 0. Keep
the PCI address stable. Review shows model, route, serial, capacity,
split and settings. Enter initially goes back in the confirmation dialog.
Type one confirmation word and press Enter:

- `ERASE` reads every sector and refuses existing data. The full check
  still scales with capacity. Neither option performs a secure erase.
- `FRESH` is **only for a disk known to be new and blank**. It checks the
  boot and receipt areas, both GPTs, the ESP, system and tail, plus the
  first 16 MiB and last MiB of each profile, the group-one allocation area,
  sparse-super backups and the final block bitmap. Other data may be
  missed and lost. Never use this to reuse a disk of unknown origin.

Setup checks the embedded payload digest, drive identity, entropy and flush
support before writing. It rebuilds both GPTs for the actual sector count,
verifies the relocated payload after a flush and confines profile creation
to the previously checked ranges. Cancel is available through verification.
Provisioning and publication finish in order with cancellation disabled. The BIOS
and boot/update metadata stay fixed. Two profile
slots precede a 141 MiB FAT32 ESP and 16 MiB ext4 system root. Limine
loads the installed kernel from the ESP.

| Disk | One account | Two accounts |
|---|---:|---:|
| 192 MiB | 16 MiB | 16 MiB each |
| 1 GiB | 848 MiB | 432 MiB each |
| 5 GB (decimal) | 4,592 MiB | 2,304 MiB each |
| 5 GiB | 4,944 MiB | 2,480 MiB each |
| 6 GiB | 5,968 MiB | 2,992 MiB each |
| 16 GiB | 16,208 MiB | 8,112 MiB each |
| 50 GB (decimal) | 47,507 MiB | 23,762 + 23,761 MiB |
| 50 GiB | 51,024 MiB | 25,520 MiB each |
| 64 GB (decimal) | 60,859 MiB | 30,438 + 30,437 MiB |
| 256 GB (decimal) | 243,964 MiB | 121,990 MiB each |
| 512 GB (decimal) | 488,105 MiB | 244,061 + 244,060 MiB |
| 1 TB (decimal) | 953,498 MiB | 476,757 MiB each |
| 2 TB (decimal) | 1,907,172 MiB | 953,594 MiB each |
| 2 TiB | 2,096,976 MiB | 1,048,496 MiB each |

These are partition sizes before filesystem and journal overhead. A single
account leaves the second 16 MiB slot blank. In automatic mode two users share additional
whole MiB, with any odd MiB going to the first user. See the [sector
contract](../INTERFACES.md). Manual mode changes the second volume's MiB
count and assigns the remainder to the first. No in-place expansion,
partition deletion, reuse of existing ESPs or dual-boot installation.

If interrupted during copy or verification, preserve the disk. Retry with
the **same ISO, device identity, layout and confirmation word**. `VCOPY001`
at LBA 4032 requires every payload sector to match the relocated template
or be zero and the original profile checks to pass again. It cannot
authorize a change between `ERASE` and `FRESH`. This authority ends
before formatting. If provisioning
was interrupted, preserve the failed disk for inspection and install on
a fresh blank target. **View logs** shows phases and the last error;
on success `/var/install.log` stores a root-owned summary. Failed attempts
before provisioning have no persistent target log.

After profile and system flush and cold readback, setup publishes `VINITEXT`
at LBA 2048 with the root UUID and SHA-256 of pending `/etc/accounts`.
Remove the ISO. First boot validates the pending record and creates the
selected local accounts (4–16 printable ASCII passwords), computer name,
appearance and automatic Ethernet preference. An optional encrypted
`VWT1` profile in pending bytes 308–465 can be imported with its separate
passphrase or skipped. The ready account record clears this range. See the
[transfer and account contract](../INTERFACES.md). An interrupted form restarts
without saving partial credentials. `VENROLL1` at LBA 4031 binds the
pending and ready hashes across JBD2 replacement, cold readback and
`VROOTEXT` publication. A normal finish opens the owner's desktop; a
recovered finish requires login. Subsequent boots authenticate; there is
no automatic reset of a damaged record or in-place enrollment reset tool.
This binding detects accidental substitution, not malicious replacement of the entire
disk. The credential record lives only on ext4. Its `VACCEXT4` header
precedes the original salts and Argon2id verifiers, profile UUIDs at bytes
208 and 224, and root UUID at 240. Login opens the selected root, validates
the record, releases the mount before prompting and checks the same
record again at session start. Installed login verifies credentials before opening
the matching bounded GPT entry (3 or 4) and UUID. UID 1000 or 1001 owns
`/profile` mode 0700, exposed as `/`. Wrong identifiers do not trigger
formatting or fallback. Existing longer passwords remain usable at login.
`fsinfo --system` identifies the kernel-only mount. The first user can
run `fscheck --system`. Neither user gets a path to root-owned credentials
or raw package files through the account mount.

The updater writes the inactive signed set in 8 KiB slices under
`/var/packages/{a,b}.vup`. It flushes and discards cached data for hash
readback, revalidates the signed bundle and only then advances the alternate
receipt after explicit approval. The selector, sequence/epoch and generation
remain separate from JBD2 at LBAs 2049 and 3970. The boot manager limits FAT
edits to the ESP in a private candidate and fingerprints the locator, both
profiles and the entire system partition. Rollback restores the boot payload,
not older credentials, profiles, packages or the replay floor.

On suspected damage stop the VM and retain the original. Work on a private
copy. `fsinfo /` identifies a mounted profile, `fscheck /` runs a cold
non-repairing physical/namespace scan and `sync /` flushes without unmount.
An unsuccessful audit quarantines the profile. A normal logout closes it
before reboot. Extract only the partition being inspected from a stopped
copy; use `dumpe2fs -h`, `debugfs -R 'stat /profile'` and `e2fsck -fn` on
that partition image. `e2fsck -fn` does not replay a dirty journal. Test
`e2fsck -y -E journal_only` only on another disposable copy, followed by
`e2fsck -fn` and independent content checks. Preserve rejected media for
offline investigation.

### Offline repair

For an enrolled, stopped **regular image file** with trusted provenance,
keep a separate backup and enough free space for the entire image plus
temporary partition copies. Use a private directory on a host with Linux
OFD locks, `sfdisk`, `e2fsck` and `debugfs`:

```sh
python3 tools/repair_ext4.py stopped.img recovered.img
```

The host opens the source read-only and refuses existing output paths.
It runs `e2fsck -pf` on private partition copies with matching identities,
rechecks them read-only, verifies the complete layout and account binding
and checks the original hash again before linking the result. Unresolved
issues require manual review. Preserve both images. Check login and file
contents in a snapshot before adopting a recovered copy. This does not
repair partition tables or reconstruct missing application data.
`repair2.log` and `post-repair.log` cover corrupt counters, an incorrect
UUID, name collision, unchanged source and independent content readback.
`e2fsck` 1.47.4 returned zero after declining a counter fix; the host checks
the C-locale report for declined fixes and warnings as well as the exit code.

### Offline conversion of older installations

[PARTIAL] Keep the original stopped image and matching boot media. The
one-time tool is isolated in `target/p071/previous/` (historical checkout
at `3e60610` plus the local backup wrapper). It is absent from the current
workspace and both ISOs. Archive that directory separately before cleaning
`target/` if conversion is still required. From that checkout, run
`python3 tools/backup_migrate.py SOURCE TEMPLATE NEW_BACKUP NEW_IMAGE`
with absolute regular-file paths in a trusted private directory. Use
`/mnt/Data/Voryael/target/p071/final/paired/disk.img` extracted from the
verified installer as the template. The wrapper requires the [exact template
SHA-256](#pulsar-kernel-media). It locks inputs, verifies a separate read-only
backup and converts from the backup. It never replaces an existing output or
retires the source.

Use the **original filename and directory**. Stop the VM and update manager
first. Enrollment can reside only in `<image>.updates/state` until the first
update is published. The wrapper refuses a source with multiple hard links
or an adjacent `.updates` path for any of the four image names. It cannot
detect a directory already separated from a renamed or copied disk. If the
history is unknown, keep the image and its update state together and stop.
Use only `backup_migrate.py` for this procedure. The underlying historical
converter does not check the original host directory when given a backup.

Only stock 192 MiB images with empty package state and no system update
enrollment qualify. The converter checks both GPTs, the profile namespace,
credential records, UID/GID, modes, names, sizes, sparse contents and file
hashes. The original format did not store timestamps. One or two accounts
must fit the 16 MiB installed slots, including ext4 and journal overhead.
Unexpected disabled-slot content, owner mismatches and capacity errors
stop conversion. Do not clear update state to bypass a refusal. Retain
the original system for rollback and verify authentication, files and
applications on a snapshot of the new disk before changing systems.

[DONE] `final-backup.log`: source and `final/backup.img` SHA-256
`7b97efb1c15e3efdb6dde3b7ceb2375e428414c58df367a260c506a354eb1fd9`;
`final/converted.img` SHA-256
`2980fdc8a547380882e725bfa02eeb0f179ccf86a0f31e3ce064bd6f329b186e`.
`final-migration.log`: single and dual profiles, refusal cases, interrupted
publication, original credentials and files, root isolation, Browser and
clean logout on the final installer template. `export.log` covers sparse
data, capacity and damaged metadata. All inputs were disposable fixtures.

[DONE] `final-sidecar-before.log` reproduced host-only update enrollment
with an unchanged image hash. `final-sidecar-guards.log` verifies refusal
after the fix, including an unrelated existing update directory, a dangling
symlink, a hard-linked source, an incorrect template, package data and
receipts. `final-guarded-interrupt.log` covers interruptions at both file
publication steps, a destination created during conversion and an update
directory appearing before publication. No conversion was published in
those cases; the source and any completed backup stayed intact.

`target/p071/test_backup.py` ran the isolated wrapper again for both
layouts. `final-guarded-single.log` and `final-guarded-dual.log` cover
disk-only QEMU snapshots, private file readback, original logins, clean
profile and system audits, logout, and second-account isolation and Browser
on the dual image. `final-guarded-hashes.log` confirms the new disks contain
the expected `system.bin` and match the current ext4 layout checks. Each
conversion assigns fresh UUIDs. Paths below are relative to `target/p071/`.

| Test | Source and read-only `backup.img` SHA-256 | `converted.img` SHA-256 |
|---|---|---|
| `final/guarded-single/` | `4856723346d15af1ca410ff5c7d7c2b34f37d99a3d54685172b8da4f3635c06e` | `9e1db1e3384b605625a5f483b266cd93efcdde11949474325878bfde8bedd7e5` |
| `final/guarded-dual/` | `7b97efb1c15e3efdb6dde3b7ceb2375e428414c58df367a260c506a354eb1fd9` | `dece56a0a5130198b208f8bb7d6c4ad9206d7842fd971b3ea83306aded3ceaf3` |

## Verification and performance

Historical qualification evidence follows. For this build see
[current verification](#current-verification).

Evidence paths below are relative to `target/ext4/tests/`. These are local
test artifacts, not downloads. `journal.rs` uses regular files and memory
disks. Independent e2fsprogs 1.47.4 checked cold images and replayed the
ring-boundary and 260-block multi-descriptor escaped-payload cases. The
fault suite covers 23 failed mkdir writes/barriers, 144 sector-prefix cuts,
80 mixed-sector replacement cuts, atomic initial contents, interrupted
replay and unmount, sequence rollover/revocation, malformed logs and
allocation data, directory growth, exhaustion and four concurrent writers.
These are bounded failure models; they do not prove physical durability.

`bios3/` and `uefi3/` installed in 37.371 s and 35.720 s from confirmation
to completion on the local QEMU runs. Both passed disk-only login, bad
password, Code save, lock, other-account rejection, logout, Browser and
offline checks of both profile trees. OVMF also passed safe graphics.
`confirm.png`, `browser.png`, `accounts.log`, `initial-*.log` and
`logout-*.log` record the results. The first run exposed a v5 name check
in the document broker, now based on writable account authority.
`ata3/` and `nvme3/` passed dirty restart, persistent readback, `fscheck`
with zero errors/warnings/anomalies, clean detach and `e2fsck`.
`export5.log` covers both v5 profiles, sparse data, existing destination,
interrupted construction, over-budget data and malformed GPT/v5.

The `*3` and `*5` installs were **earlier five-partition prototypes**.
The six-partition `bios6` and `uefi6` installs passed disk-only login,
profile and system checks, Code, Browser, account separation and OVMF safe
graphics. The test keyboard initially failed to encode `-`; the resumed
tests recovered those same interrupted disks. See `*-resume.log`. Both
installed `system.bin` hashes were
`a5b179c337f54cc076d4afeae8f5ba99336591bc050b5cb5d84e96731f8265a9`.
Substituting a profile UUID for the system UUID prevented login and update
staging with an unchanged image. `migrate6.log` records conversion of the
two-user fixture with unchanged inputs. On a private copy of that conversion
`update6.log` passed HTTPS and interrupted download, signed staging, guest
approval, dependency checks, key rotation, interrupted bank writes, failed
boot isolation, rollback and account persistence. Both signed files matched
`debugfs` reads and the raw payload banks remained zero. The 440,298-byte
set took 4.470 s to stage and 1.528 s to commit including simulated typing.

`workspace-build7.log` and `workspace-test7.log` record a locked build and
94 passing tests. The one opt-in FAT recovery test passed separately
(`fat5.log`, both write-through modes). `optimized7.log` records 15 passing
journal tests, including independently checksummed journal aliases and
duplicate directory names refused before replay. `ata7.log`, `nvme7.log`
and `export7.log` repeat the storage and export gates after the namespace
checks. `bare7.log` and `bare-installer7.log` cover `x86_64-unknown-none`
compilation of both feature combinations. The default SIMD backend hit
an LLVM instruction selection error in `sha2` on this target (`bare6.log`);
use the locked libraries' portable backends below. The Limine runs use
the project's host-target static library link, distinct from that compile.

The final `bios7` and `uefi7` runs used fresh disks, the strengthened
namespace preflight and the corrected keyboard driver in the harness.
Installation took 40.677 s and 38.275 s respectively. Both verified GPT,
system and profile metadata, account isolation and disk-only authentication.
Each guest reported zero errors, warnings or namespace anomalies for the
system and first account. OVMF safe graphics passed. BIOS refused the
substituted root without modifying the disk. In both ESPs the installed
kernel matched `qa7-system.bin`, SHA-256
`6a41bd76dc854e93fa927e566e36f1f90eb144c4b3a365ce8f2fe44ab27d861a`.
The safe-entry test subsequently changes only the test disk's boot menu
and ends a live session. Use the clean `logout-*.ext4` snapshots for the
offline checks, not that running-session state.

`migration7.log` records two-user conversion, one-user conversion with an
exactly pristine second slot, rejection of a disabled but nonempty slot and
update metadata, destination collision and interrupted publication. A copy
of `migration7/converted.img` (using the `bios6/disk.img` template) booted
disk-only, verified both original logins, file contents, root isolation,
Browser and clean logout. The v5 baseline remains
`7b97efb1c15e3efdb6dde3b7ceb2375e428414c58df367a260c506a354eb1fd9`.

`linux7.log` and `linux7/linux.log` record a separate QEMU Linux guest
using `/usr/lib/modules/7.3.9-zen1-1-zen/vmlinuz` and a test-only static
init. Linux mounted a private copy of the native export read/write, checked
the owner's file, wrote `/profile/linux`, then mounted a second image
with a committed but uncheckpointed native JBD2 transaction starting at
slot 1023. Linux found `/wrapped` after journal replay. Both cleanly
unmounted images passed `e2fsck -fn`. `fromlinux7/` records Voryael reading
`fromlinux`, creating its own data, restarting dirty, reading both versions,
checking 9 inodes and 1,551 blocks with zero errors, warnings or namespace
anomalies, and detaching. Linux ran only as an independent test guest.

### Remaining production gates

- Transfer or explicitly recover enrolled update state and populated
  legacy package banks without losing signing roots or rollback floors.
  The current migration deliberately refuses those inputs.
- Extend the power-loss matrix beyond the tested operations to the entire
  install, credential publication and package-receipt lifecycle. Verify
  controller flush semantics on real hardware. NVMe and ICH9 installs are
  verified only on emulated hardware. Physical firmware boot is unverified.
- Resolve whole-file size and fragmentation limits for broader desktop
  workloads. Finish system log and application data placement. The
  measured full-data journal has a significant write cost.
- Preserve the baseline installer and source disks. These development
  images are unpublished.

Optimized local regular-file samples (`perf4.log`, 16 MiB, 32 files per
size, actual `sync_all` barriers, host caches enabled). Each read batch
reopens the mount without a clean release and verifies every byte.

| Metric | v5 | ext4 |
|---|---:|---:|
| Initial mount | 48 µs | 12,803 µs |
| Reopen after 64 KiB creates | 41 µs | 19,108 µs |
| 4 KiB create p50 / p95 | 25.01 / 25.63 ms | 31.55 / 32.17 ms |
| 64 KiB create throughput / p95 | 2.44 MiB/s / 26.49 ms | 1.91 MiB/s / 33.94 ms |
| 64 KiB read throughput / p95 | 1171.23 MiB/s / 57.19 µs | 707.87 MiB/s / 92.32 µs |
| 64 KiB delete p95 | 25.98 ms | 32.53 ms |
| 32 × 64 KiB create bytes written / barriers | 2,228,224 / 128 | 6,291,456 / 160 |
| Process user + system CPU | 80.35 ms | 184.90 ms |
| Process peak RSS | 12,100 KiB | 12,296 KiB |

RSS includes host process overhead; these are neither kernel heap
measurements nor physical drive results. Full-data logging and immediate
checkpointing cost extra I/O. The earlier memory-only 32 × 64 KiB baseline
(`../baseline/bench.log`) measured v5 mount/create/read/delete of 26.705 µs /
4.009 ms / 320.276 µs / 299.004 µs. `optimized4.log` measured ext4 98.966 µs /
11.744 ms / 706.633 µs / 4.116 ms; that core benchmark uses separate create
and pwrite calls. Use the regular-file results for matched account operations.

## Reproduction

Run from the repository root with e2fsprogs, QEMU, OVMF, mtools, Limine,
sfdisk, dosfstools, Pillow, pycdlib and the project build prerequisites.
Use fresh output directories and disposable regular files. The scripts
never require a physical disk.

```sh
cargo build --workspace --locked
cargo check --workspace --locked --all-targets
cargo test --workspace --locked
# With a matching x86_64-unknown-none sysroot and the workspace .cargo/config.toml:
cargo build --locked -p voryael-kernel --target x86_64-unknown-none --features installed-system
cargo build --locked -p voryael-kernel --target x86_64-unknown-none --features installer-media
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 cargo test --release --locked -p voryael-ext4 --test journal -- --test-threads=1 --nocapture
out="$PWD/target/ext4/tests"
mkdir -p "$out"
cargo run --locked --release -p voryael-storage --example bench_profiles -- "$out/new-ext4.img"
cargo test --locked -p voryael-storage --test fat_recovery -- --ignored
make -C kernel image-limine "LIMINE_IMAGE=$out/probe-new.bin" 'CARGO_BUILD_FLAGS=--locked --features ext4-probe'
python3 tools/test_live_ext4.py "$out/probe-new.bin" "$out/usb"
python3 tools/test_storage_stage.py "$out/probe-new.bin"
# Use the same build for disk.img, kernel.bin and ESP system.bin.
iso="$PWD/voryael-v0.7.1-pulsar-x86_64-installer.iso"
pair="$out/paired"
python3 tools/test_installer_media.py "$iso" --inspect --work "$pair"
python3 tools/test_installer.py "$iso" --uefi --nvme --manual 32 --apps --safe-graphics
python3 tools/test_installer.py "$iso" --uefi --sata
python3 tools/test_installer_media.py "$iso" --work "$out/guards"
python3 tools/test_installer_media.py "$iso" --corrupt-payload --work "$out/corrupt"
python3 tools/test_installer_visual.py "$iso" "$out/touch" --touch
python3 tools/test_ext4_installer.py "$out/new-bios" "$pair/disk.img" "$pair/kernel.bin" "$pair/system.bin" "$(limine --print-datadir)"
python3 tools/test_ext4_installer.py "$out/new-uefi" "$pair/disk.img" "$pair/kernel.bin" "$pair/system.bin" "$(limine --print-datadir)" --uefi
python3 tools/test_apps_stage.py "$out/new-bios/blank.img" --keep "$out/apps"
python3 tools/test_apps_stage.py "$out/new-bios/blank.img" --smp 4 --keep "$out/pipelines"
python3 tools/test_update_stage.py "$out/new-bios/blank.img" --oobe-fixture
# Optional separate Linux VM: use a 32 MiB owner partition from a clean
# two-account, 224 MiB automatic test_installer.exercise run.
python3 tools/test_ext4_linux.py "$LINUX_KERNEL" "$OWNER_PROFILE" "$out/new-linux"
python3 tools/test_ext4.py "$out/probe-new.bin" "$out/new-bios/blank.img" "$out/new-linux/profile.img" "$out/new-return" --bus ata --linux-written
python3 tools/test_ext4.py "$out/probe-new.bin" "$out/new-bios/blank.img" "$out/new-linux/profile.img" "$out/new-return-nvme" --bus nvme --linux-written
```
