// Adapted from rust-fs-ext4 caf015b339a697936289c0b35eff540ea0c76a9b (MIT, see LICENSES/ext4-core.txt).
//! EA_INODE xattr value follow (E12, Phase 5).
//!
//! When an xattr entry has `e_value_inum != 0` (and the filesystem has
//! `INCOMPAT_EA_INODE` enabled), the value does NOT live in the xattr
//! block — instead it lives in the referenced inode's file body. This
//! accommodates xattrs whose values are larger than an inline xattr slot
//! can hold (typically: ACL blobs > 4 KiB, Finder metadata bundles, etc).
//!
//! Spec: <https://www.kernel.org/doc/html/latest/filesystems/ext4/dynamic.html#extended-attributes>
//! Field: `ext4_xattr_entry.e_value_inum`. Target inode is a regular inode
//! with the `EA_INODE` flag set (`0x200000`); its `i_size` = value length;
//! data lives via the same extent-tree/inline-data mechanisms as a regular
//! file.
//!
//! Read only: `xattr.rs` follows a value here when it resolves one, and
//! nothing in this crate creates or rewrites an EA inode.

use crate::error::{Error, Result};
use crate::file_io;
use crate::fs::Filesystem;
use crate::inode::{Inode, InodeFlags};
use crate::prelude::Vec;

/// Follow an `e_value_inum` pointer and return the raw value bytes.
///
/// `declared` is the entry's own `e_value_size`. Errors:
/// - [`Error::InvalidInode`] if `value_inum` is 0 or out of range.
/// - [`Error::Corrupt`] if the target inode does not have the `EA_INODE`
///   flag set (guards against pointing at a regular file / directory by
///   accident), or if its length disagrees with `declared`.
///
/// # Why the length is checked here rather than after the read (#121)
///
/// An xattr entry says how long its value is, and for an EA-inode-backed
/// value nothing compared the two: `getxattr` reported success and handed
/// back the EA inode's whole body — plausible bytes rather than an error.
/// The kernel makes this comparison too, and fails the read with
/// `EUCLEAN` ("Structure needs cleaning") rather than returning the body.
///
/// It is made BEFORE the body is read because the disagreement bounds the
/// work: an entry declaring 64 bytes against an inode declaring 2 GiB
/// would otherwise allocate and read the two gigabytes before anyone
/// could notice they were not asked for.
pub fn read_value_inode(fs: &Filesystem, value_inum: u32, declared: u32) -> Result<Vec<u8>> {
    if value_inum == 0 {
        return Err(Error::InvalidInode(value_inum));
    }

    let raw = fs.read_inode_raw(value_inum)?;
    let inode = Inode::parse(&raw)?;
    if inode.flags & InodeFlags::EA_INODE.bits() == 0 {
        return Err(Error::Corrupt(
            "e_value_inum target missing EA_INODE flag (0x200000)",
        ));
    }
    if inode.size != u64::from(declared) {
        return Err(Error::Corrupt(
            "an EA inode's length disagrees with the xattr entry's e_value_size",
        ));
    }

    // Body read path: identical to a regular file body. If the target uses
    // inline data (rare but legal for very small EA_INODE values), follow
    // that route; otherwise extent-tree read.
    if inode.flags & InodeFlags::INLINE_DATA.bits() != 0 {
        return file_io::read_inline(fs, &inode, &raw);
    }
    file_io::read_all(fs, &inode)
}
