# Filesystems

`filesystem/storage/` contains the VFS, the [native ext4](#native-ext4)
driver and the adapters for external volumes. On installed systems the
desktop sees only the authenticated user's `/profile` subtree as `/`.
The separate system root contains `/etc/accounts`, `/var/install.log`
and the signed package files. Never reinstall over an existing disk.

## Live profiles

Live and the installer's Try session use a sparse 16 MiB ext4 volume in RAM.
Changes disappear on reboot. For persistent Live tests create a new regular
file and attach it as a separate USB disk:

```sh
cargo run --locked -p voryael-storage --example data_image -- session.img 32 --usb
qemu-system-x86_64 -m 1024 -cpu max -boot d \
  -cdrom voryael-v0.7.1-pulsar-x86_64-live.iso \
  -device qemu-xhci,id=x -drive if=none,id=p,file=session.img,format=raw \
  -device usb-storage,bus=x.0,drive=p
```

Select **Live with persistence** in Limine. Reuse the image and the same
entry after shutdown. The menu requires exactly one valid, writable marked
LUN and a successful SCSI cache barrier. A failed request starts in RAM.
Check **Settings → Storage → ext4 profile** before saving important data.
It reports the actual backing medium, including a fallback to temporary RAM.
The profile occupies 16 MiB even on larger image files. The host formatter
refuses existing paths. Keep the disk attached until shutdown. After an
unexpected removal, reboot with the original disk for checked replay.
The marker and CRC detect mistakes; they provide no authentication or
encryption. Use trusted, disposable images.

The initial scan waits for discovered USB hubs to power up. Two suitable
volumes, even one on a hub and one on a root port, cause a fallback to
RAM. Cached reads check the original port and upstream hub. A replacement
disk cannot take over an active profile.

## Editor and application access

Open documents keep the mount, parent and file identities. Saving
compares the original bytes and rechecks access inside the volume
transaction. [Explorer](../desktop_manual.md) retains a conflicting
draft for Save As. File transfers check each source and the destination
directory at every step. A lookup cache eviction alone does not invalidate
these identities. Browser uses immutable selected documents and one-shot
download permission; see [Browser storage](../browser-port.md).

For UEFI tests, supply a writable private copy of `OVMF_VARS` alongside
the read-only firmware code. Without it, OVMF can create `NvVars` on a
connected FAT32 ESP even during a temporary session. Use snapshots for
disks that must remain unchanged.

For development only, omit `--usb` and use `persist=local` with the selected
block device. This uses a distinct marker and updates `counter.txt` on boot.
See the [boot contract](../../INTERFACES.md) for the QEMU serial opt-in.

## Selecting a mount

The developer disk boot mounts ext4 at `/` and probes the disk builders' fixed-offset
fixtures at `/fat32`, `/ntfs` and `/ext4` read-only. A mount cannot hide an
existing native entry. `mounts` shows successful mounts and flags; `ls /`
includes their names. The shell selects the longest matching path component
and checks the write flag before dispatch. Native inode permissions still apply.

To select **one foreign volume instead of the native layout**, specify both
`disk=` and `volume=` on the Limine command line. Examples:

- `disk=ata volume=fat32-ro`: primary ATA master, whole volume, `/fat32`.
- `disk=ata volume=fat32-rw part=1`: first GPT entry on that disk, `/fat32`.
- `disk=nvme@00:04.0/1 volume=ext4-ro`: selected namespace, `/ext4`.

`ntfs-ro` mounts at `/ntfs`. `part=` is one-based and optional. Primary and
backup GPT headers and entry arrays must agree and pass CRC checks; overlapping
partitions or nonzero selected-entry attributes are refused. No partition
table is edited. Failure does not select another volume or format the disk.

## FAT32

Ordinary media can be mounted read-only. For edits, provision a **new image**:
`python3 tools/make_fat_volume.py scratch-fat.img`. The final 33 sectors are
outside the BPB volume: a 32-sector redo journal followed by `VFATWAL1`, the
volume serial and sector count. The selected partition or file must contain
exactly this layout. A read-only mount cannot replay a pending transaction.

The writable subset requires two matching FATs, 65,525–262,144 clusters,
and a flat, single-cluster root with unique short names. Use `touch`, `put`,
`rename`, `rm`, and `sync` under `/fat32`. Replacements are limited to
8 KiB and each operation to 31 distinct sectors in the journal. Both FAT
copies, FSInfo, directory changes and replacement data commit together.
Ownership of allocated clusters is checked before edits. Unsupported names,
subdirectories, allocation inconsistencies or insufficient space prevent edits.

## NTFS (read-only)

`ntfs.rs` parses the boot sector, MFT records, fixups, attributes, and data
runs. Paths use `$FILE_NAME` records from a contiguous MFT (16–512 records).
The reader requires NTFS 3.1 with zero volume flags and an empty (`0xff`)
`$LogFile`; even a populated clean log is refused. A root `hiberfil.sys`
prevents mounting. Only bounded, supported unnamed streams can be read;
there is no Windows ACL or journal replay implementation.

## Native ext4

`ext4.rs` connects the native Rust driver in `ext4-core/` to the VFS.
External inspection admits supported clean 1, 2 and 4 KiB ext4 volumes
with or without an internal journal. Dirty or unsupported media are
refused without replay. Use `fsinfo /ext4`, `ls /ext4`, `cat /ext4/name`
and `umount /ext4` in the system console.

The Pulsar installer prepares a system root and
UUID-bound private profiles with full-data JBD2. Blank ATA primary,
single-controller NVMe namespace 1 and ICH9 AHCI port 0 disks from
192 MiB to 2 TiB are supported by the development layout. See
[confirmation and retry safety](../filesystem-overhaul-progress.md#installer-and-recovery-guide).
New profiles use checksummed ext4 lazy group initialization. The profile slots
grow with the target; the ESP and system volume stay fixed in size.
`fsinfo /` reports the profile's total and free blocks. `fscheck /` checks
the profile; `fscheck --system` checks the system partition for the first
account. Neither repairs media. See the [feature matrix](../filesystem-overhaul-progress.md#compatibility-matrix)
and [copy-only migration and recovery guide](../filesystem-overhaul-progress.md#installer-and-recovery-guide).

Larger partitions still have [audit limits](../filesystem-overhaul-progress.md#journal-cache-and-recovery):
1 MiB and 8,192 entries per directory, 32,768 entries across the volume,
including `.` and `..`. A profile outside those bounds can fail verification
or recovery even with free space and inodes remaining. Keep backups.

## Block device interface

```rust
pub trait BlockDevice {
    fn read_block(&mut self, block: usize, buffer: &mut [u8; 512]) -> Result<(), FsError>;
    fn read_blocks(&mut self, first: usize, out: &mut [[u8; 512]]) -> Result<(), FsError>;
    fn write_block(&mut self, block: usize, data: &[u8; 512]) -> Result<(), FsError>;
    fn write_blocks(&mut self, first: usize, data: &[[u8; 512]]) -> Result<(), FsError>;
    fn block_count(&self) -> usize;
    fn is_present(&self) -> bool;
    fn sync(&mut self) -> Result<(), FsError>;
}
```

`read_blocks` and `write_blocks` check the whole range before transfer.
Their defaults call the corresponding single-sector operations. Aligned
ext4 transfers can use the selected controller's batched path. NVMe can
have eight reads or disjoint writes in flight, or two with limited free
frames. Each command retires by ID before its slot is reused. Every slot
drains before `sync`. JBD2 combines adjacent payload and checkpoint blocks
up to 64 KiB within a single phase, preserving five flushes.
`sync` defaults to success for write-through media; the writable
disk implementation flushes the selected device. See [DMA ownership and
completion](../../INTERFACES.md#dma-and-block-completion) and the [installed
ext4 transaction measurements](../overhaul-progress.md#installed-ext4-transactions).
`is_present` defaults to true for fixed storage. The Live USB adapter
checks the original attachment before serving cached data. A replacement
at the same port cannot reuse it. The xHCI installer source has a separate
read-only adapter for 512-byte disks and 2048-byte optical media.

## Limits

- NTFS and external `ext4-ro` are read-only, including on a writable disk.
- Writable ext4 supports a restricted checksummed format with an internal
  journal. Metadata checksums do not protect arbitrary file contents.
  Keep independent backups. [Recovery](../filesystem-overhaul-progress.md#offline-repair)
  works on copies of stopped installed images.
- No dynamic userspace mount syscall. Native apps keep the [v1 object ABI](../native-app-abi.md).
