# Filesystems

All filesystem code lives in `filesystem/voryael-fs/`. The Pulsar
development installer uses [native ext4](#native-ext4) for new installations.

## Voryael FS v5

The v5 developer fixture uses ATA by default, or an explicitly selected NVMe
namespace. A blank or unrecognized volume is never automatically formatted.
To provision a **new disposable image file** with a v5 volume at the guest's
normal offset, use `cargo run --locked -p voryael-fs --example data_image -- scratch.img 64`
(size in MiB). The host formatter refuses existing paths.

- **On-disk format**: superblock, 128-byte inodes with extent roots, directory
  entries, data blocks, and a reserved journal area.
- **Operations**: `format`, `mount`, `create`, `read`, `write`, `unlink`,
  `resolve`, `list`.
- **Journaling**: write-ahead journal with commit marker and replay on mount.
- **Extents**: 64-bit file sizes, sparse files, large files. Verified with a
  200 GiB sparse file and a 9 MiB contiguous file.
- **Permissions**: Unix-style `rwx` with owner/group, `chmod`, `chown`, and a
  current-user context; root bypasses checks.
- **Directories**: nested paths and directories that grow across multiple
  blocks.
- **VFS**: a `FileSystem` trait shared with the other drivers.
- **Persistence**: verified across real reboots via an incrementing boot counter.

Key source: `disk.rs`, `journal.rs`, `vfs.rs`, `lib.rs`.

## Selecting a mount

The developer disk boot mounts v5 at `/` and probes the disk builders' fixed-offset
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

The Pulsar ISO enables `ext4-qualification` to install a system root and
UUID-bound private profiles with full-data JBD2. Blank ATA primary,
single-controller NVMe namespace 1 and ICH9 AHCI port 0 disks from
192 MiB to 50 GiB are supported by the development layout. The profile slots
grow with the target; the ESP and system volume stay fixed in size.
`fsinfo /` reports the profile's total and free blocks. `fscheck /` checks
the profile; `fscheck --system` checks the system partition for the first
account. Neither repairs media. See the [feature matrix](../filesystem-overhaul-progress.md#compatibility-matrix)
and [copy-only migration and recovery guide](../filesystem-overhaul-progress.md#installer-and-recovery-guide).

## Block device interface

```rust
pub trait BlockDevice {
    fn read_block(&mut self, block: usize, buffer: &mut [u8; 512]) -> Result<(), FsError>;
    fn read_blocks(&mut self, first: usize, out: &mut [[u8; 512]]) -> Result<(), FsError>;
    fn write_block(&mut self, block: usize, data: &[u8; 512]) -> Result<(), FsError>;
    fn block_count(&self) -> usize;
    fn sync(&mut self) -> Result<(), FsError>;
}
```

`read_blocks` has a default implementation that checks the whole range
before calling `read_block` for each sector. Aligned ext4 reads can use
the selected controller's batched path. NVMe can have two reads in flight;
the controller retires each command by its ID. Writes and `sync` remain
ordered. `sync` defaults to success for write-through media; the writable
disk implementation flushes the selected device. See [DMA ownership and
completion](../../INTERFACES.md#dma-and-block-completion) and the [installed
ext4 transaction measurements](../overhaul-progress.md#installed-ext4-transactions).
The xHCI installer source has a separate read-only adapter for 512-byte
disks and 2048-byte optical media.

## Limits

- NTFS and external `ext4-ro` are read-only, including on a writable disk.
- V5 has a 16-sector write-through cache and full-record CRC on new journal
  transactions. This does not checksum all existing files or create snapshots.
- No dynamic userspace mount syscall. Native apps keep the [v1 object ABI](../native-app-abi.md).
