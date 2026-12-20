//! Native port of the rust-fs-ext4 driver core. See LICENSES/ext4-core.txt.
//! Serialize operations above the driver, including readers during writes.
#![no_std]
#![forbid(unsafe_code)]

#[macro_use]
extern crate alloc as heap;

mod prelude {
    pub use heap::{
        string::{String, ToString},
        vec::Vec,
    };
}

pub use error::{Error, Result};
pub use fs::{Filesystem, InodeRef};
use spinning_top::Spinlock as Mutex;
pub use superblock::Superblock;

/// At 50 GiB the ownership bitmap needs at most 1,600 KiB. Even with
/// 400 groups, one inode-table block per group fits the 8,192-inode budget.
pub const MAX_PROFILE_BLOCKS: u64 = (50u64 << 30) / 4096;

pub mod alloc;
pub mod bgd;
pub mod block_cache;
pub mod block_io;
pub mod checksum;
pub mod dir;
pub mod ea_inode;
pub mod error;
pub mod extent;
pub mod extent_mut;
pub mod features;
pub mod file_io;
pub mod file_mut;
pub mod fs;
pub mod fsck;
pub mod hash;
pub mod htree;
pub mod htree_mut;
pub mod indirect;
pub mod indirect_mut;
pub mod inline_data;
pub mod inline_mut;
pub mod inode;
pub mod jbd2;
pub mod journal;
pub mod journal_apply;
mod journal_writer;
pub mod mkfs;
pub mod path;
pub mod superblock;
pub mod transaction;
pub mod verify;
pub mod xattr;

pub mod runtime {
    use core::sync::atomic::{AtomicU32, Ordering};
    pub trait Runtime: Send + Sync {
        fn now_unix_seconds(&self) -> i64;
        fn next_inode_generation(&self) -> u32;
        /// Identity fixed by the trusted mount owner, never a path argument.
        fn new_owner(&self) -> (u32, u32) {
            (0, 0)
        }
    }

    /// Clockless inspection mounts. Writable callers supply a clock via
    /// `mount_with_runtime`; generation numbers are not security tokens.
    pub struct SystemRuntime;
    impl Runtime for SystemRuntime {
        fn now_unix_seconds(&self) -> i64 {
            0
        }
        fn next_inode_generation(&self) -> u32 {
            static NEXT: AtomicU32 = AtomicU32::new(1);
            NEXT.fetch_add(1, Ordering::Relaxed)
        }
    }
}

// Reflected Castagnoli, caller-supplied seed and no final complement.
fn crc32c(seed: u32, bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut n = 0;
        while n < 256 {
            let mut crc = n as u32;
            let mut i = 0;
            while i < 8 {
                crc = (crc >> 1) ^ (0x82f63b78 & 0u32.wrapping_sub(crc & 1));
                i += 1;
            }
            table[n] = crc;
            n += 1;
        }
        table
    };
    bytes
        .iter()
        .fold(seed, |crc, b| (crc >> 8) ^ TABLE[(crc as u8 ^ b) as usize])
}
