# Voryael v0.7.0 — Pulsar: native ext4 qualification

**[WIP] Development record, 2026-12-20.** The local Pulsar installer ISO
now creates native ext4 system and account volumes on a new blank disk.
The installed kernel expects this layout. Existing v5 systems require a
separate copy-based conversion. Production release and v5 retirement remain
blocked by the [remaining gates](#remaining-production-gates).

## Development installer ISO

[DONE] `./build_iso.sh` built the installer-only ISO with the
`ext4-qualification` feature in both kernels. `build_installer.sh` creates
a six-entry GPT payload, leaves the profile and system locations blank,
and verifies the FAT32 ESP and the partition table. The image is ISO9660
with Limine BIOS and UEFI boot entries. The **installed filesystems** are
formatted by the native installer after target confirmation and readback.

### Pulsar kernel media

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
| H — release | [BLOCKED] | Enrolled-disk migration, broader fault qualification and retirement remain. Local development ISO only. Physical hardware unverified. |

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
The host export example uses the existing `sha2`. The Limine stack request
is 256 KiB after a QEMU early-boot stack fault (`qemu/fault.log`).

## Compatibility matrix

| Media | Access | Contract |
|---|---|---|
| Selected external ext4 | Read only | Clean state, extent feature, 1/2/4 KiB blocks, at most 16,384 groups. Optional clean internal journal at inode 8. `ext4.rs::inspect` is the allowlist. |
| Native test volumes | Exclusive read/write | 16 MiB system, 16–4,944 MiB installed profile, 32 MiB export, 4 KiB blocks, 256-byte inodes, 64-byte descriptors, 32,768 blocks/group, initialized bitmaps, nonzero UUID. CRC32C `metadata_csum`, `has_journal filetype extent 64bit sparse_super large_file` only, plus transient `needs_recovery`. |
| Other ext4 | Refused for writes | No external journal, uninitialized groups, journal-less writes, bigalloc, inline data, encryption, casefold, verity, fast commit or arbitrary feature upgrades. Unknown or dirty external media are not repaired. |
| v5 | Legacy installations and developer fixtures | Account export replays only a private memory snapshot; the original disk remains read-only. |
| FAT32 / NTFS | Existing policy | FAT32 edits require its separate provisioned redo trailer. NTFS remains read-only. The ordinary ESP is managed separately. |

Clean inspection additionally allows compatible `ext_attr`, `resize_inode`,
`dir_index`, `sparse_super2`, `orphan_file`, `flex_bg`, `metadata_csum_seed`,
`huge_file`, `gdt_csum`, `dir_nlink` and `extra_isize` flags. Admission
does not guarantee every inode is supported. No path follows a symlink out
of its mount. A failed mount never retries with feature bits cleared.

## Journal, cache and recovery

`mkfs.rs` writes initialized ext4 metadata and an internal 1,024-block JBD2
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
as metadata. The ownership bitmap uses at most 1,600 KiB. Inode density is
bounded at 8,192 inodes per filesystem; short final groups retain room for
metadata and data. The audit checks directory block
checksums, dot entries, names, duplicates, types, allocation and link counts.
Limits: 1 MiB per directory, 8,192 entries per directory, 32,768 entries
in total. A published log without a complete first commit fails closed.
Incomplete trailing records are ignored after a complete transaction.
A torn primary requires a verified committed replacement or a demonstrable
split between the recovery bit and its CRC on a clean log. Arbitrary CRC
damage is not restamped. Failed writes/barriers retire the writer.

The account adapter uses the authenticated UID/GID, checks search access on
each ancestor and refuses special files, foreign owners, symlinks, multiply
linked regular files and unsupported inode flags. Grants track a path,
inode and generation; moves revoke subtree grants. The bounded 128-entry
grant cache may evict older handles. Account whole-file reads are limited
to 8 MiB; atomic create/replace requires a contiguous run of at most 2 MiB.
Core streaming writes use 256 KiB chunks, not a single unlimited transaction.
Browser retains its 16 handles, 256 KiB file and 64 KiB request limits.

## Installer and recovery guide

Use **Install Voryael**, select language, keyboard and region, then review
the automatic Ethernet lease, [try Wi-Fi](wifi.md#setup-and-desktop) or
continue offline. Choose **Select disk** or Enter. Use a **blank disposable
QEMU disk from 192 MiB through 50 GiB**, 512-byte sectors: primary ATA,
one NVMe controller with namespace 1, or Intel ICH9 AHCI port 0. Keep
the PCI address stable. Review shows model, route, serial, capacity,
split and settings. Enter initially goes back in the confirmation dialog.
Type `ERASE` then Enter to authorize the selected plan. Setup checks the
embedded payload digest, every target sector, drive identity and flush
support before writing. It rebuilds
both GPTs for the actual sector count, verifies the relocated payload and
checks each active profile again before formatting. Cancel is available
during disk scanning, copy and verification, not provisioning. The BIOS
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

These are partition sizes before filesystem and journal overhead. A single
account leaves the second 16 MiB slot blank. In automatic mode two users share additional
whole MiB, with any odd MiB going to the first user. See the [sector
contract](../INTERFACES.md). Manual mode changes the second volume's MiB
count and assigns the remainder to the first. No in-place expansion,
partition deletion, reuse of existing ESPs or dual-boot installation.

If interrupted during copy or verification, preserve the disk. Retry with
the **same ISO, device identity and layout** and confirm again. `VCOPY001`
at LBA 4032 permits only an exact partial template or zeroes, including
the expanded gaps. This authority ends before formatting. If provisioning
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

For a stopped v5 installer **regular file**, use a new destination per slot:

```sh
cargo run --locked -p voryael-fs --example export_profile -- old.img 3 alice.ext4
cargo run --locked -p voryael-fs --example export_profile -- old.img 4 blair.ext4
e2fsck -fn alice.ext4
debugfs -R 'ls -l /profile' alice.ext4
```

The exporter validates both GPT copies, v5 allocation and namespace,
profile geometry and root ownership. It limits logical space including
holes to 20 MiB, preserves paths, modes, UID/GID, sizes and bytes under
`/profile`, and reports SHA-256 and policy exceptions. v5 has no stored
timestamps. A fresh decoder verifies content and metadata after flush.
Only a verified image is hard-linked to the requested new path. Interruption
can leave a private `.profile-*.partial`; retry with a fresh destination.
These 32 MiB exports **do not fit** a 16 MiB installed slot. They do not
transfer passwords, ESP or package state. Retain the source; retirement
requires a separate verified conversion and explicit confirmation.

### Offline installed copy (qualification only)

Use the **trusted six-partition `disk.img` template** produced by the private
installer harness, never `blank.img` (already installed) or `setup.img`
(installer media). The template provides the new boot payload. Keep both
inputs stopped; a new regular file in a private directory is required.

```sh
python3 tools/migrate_ext4.py old.img target/ext4/tests/bios7/disk.img new.img
```

The tool locks both inputs read-only, validates the source GPT, requires
stock empty package metadata and no system update enrollment, and checks
account names, salts, verifiers and slot ownership. The native exporter
builds each profile at the **installed 16 MiB size** and rejects policy
exceptions or insufficient space. An absent second slot must match the
pristine unused v5 template byte for byte. It generates new UUIDs, retains
the credential and keyboard records and provisions the root with the same
Rust code as setup. It verifies all generated partition bytes, GPT,
`e2fsck`, owner/mode, record digest and unchanged source/template SHA-256
before non-overwriting publication. A mismatch or error leaves the originals
in place. On refusal use standalone exports. Keep the original as rollback;
test the new image on a separate copy before any retirement decision.

## Verification and performance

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
- Keep v5 writable paths and media outside the retirement step until its
  prerequisites pass. Preserve the baseline installer and source disks.
  The local development ISO is unpublished.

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
Use fresh output directories. Only the v5 export and migration source is
a pre-ext4 Pulsar fixture. The scripts never require a physical disk.

```sh
cargo build --workspace --locked
cargo test --workspace --locked
# With a matching x86_64-unknown-none sysroot and the workspace .cargo/config.toml:
cargo build --locked -p voryael-kernel --target x86_64-unknown-none --features installed-system,ext4-qualification
cargo build --locked -p voryael-kernel --target x86_64-unknown-none --features installer-media,ext4-qualification
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 cargo test --release --locked -p voryael-ext4 --test journal -- --test-threads=1 --nocapture
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 cargo build --release --locked -p voryael-fs --example bench_profiles
target/release/examples/bench_profiles v5 target/ext4/tests/new-v5.img
target/release/examples/bench_profiles ext4 target/ext4/tests/new-ext4.img
python3 tools/test_ext4_export.py target/pulsar/after/bios/blank.img target/ext4/tests/new-export
out="$PWD/target/ext4/tests"
make -C kernel image-limine "LIMINE_IMAGE=$out/probe-new.bin" 'CARGO_BUILD_FLAGS=--locked --features ext4-qualification'
python3 tools/test_ext4.py "$out/probe-new.bin" target/pulsar/after/bios/blank.img "$out/new-export/alice.ext4" "$out/new-ata" --bus ata
python3 tools/test_ext4.py "$out/probe-new.bin" target/pulsar/after/bios/blank.img "$out/new-export/alice.ext4" "$out/new-nvme" --bus nvme
# Use the same build for disk.img, kernel.bin and ESP system.bin.
iso="$PWD/voryael-v0.7.0-pulsar-x86_64-installer.iso"
pair="$out/paired"
python3 tools/test_installer_media.py "$iso" --inspect --work "$pair"
python3 tools/test_installer.py "$iso" --uefi --nvme --manual 32 --apps --safe-graphics
python3 tools/test_installer.py "$iso" --uefi --sata
python3 tools/test_installer_media.py "$iso" --work "$out/guards"
python3 tools/test_installer_media.py "$iso" --corrupt-payload --work "$out/corrupt"
python3 tools/test_installer_visual.py "$iso" "$out/touch" --touch
python3 tools/test_ext4_installer.py "$out/new-bios" "$pair/disk.img" "$pair/kernel.bin" "$pair/system.bin" "$(limine --print-datadir)"
python3 tools/test_ext4_installer.py "$out/new-uefi" "$pair/disk.img" "$pair/kernel.bin" "$pair/system.bin" "$(limine --print-datadir)" --uefi
python3 tools/test_update_stage.py "$out/new-bios/blank.img" --oobe-fixture
python3 tools/test_ext4_migration.py target/pulsar/after/bios/blank.img "$pair/disk.img" "$out/new-migration"
python3 tools/test_update_stage.py "$out/new-migration/converted.img"
# Optional independent Linux oracle; requires built-in virtio-blk and ext4.
python3 tools/test_ext4_linux.py "$LINUX_KERNEL" "$out/new-export/alice.ext4" "$out/new-linux"
python3 tools/test_ext4.py "$out/probe-new.bin" target/pulsar/after/bios/blank.img "$out/new-linux/profile.img" "$out/new-return" --bus ata --linux-written
```
