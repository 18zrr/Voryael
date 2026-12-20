//! On-disk Voryael FS v5: extent-based addressing with 64-bit file sizes.
//!
//! Extents allow arbitrarily large sparse files: a single extent maps a
//! contiguous run of blocks with a 32-bit length, and index nodes extend the
//! tree when a file becomes fragmented.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use crate::journal::{Journal, JOURNAL_BLOCKS};
use crate::{FsError, SuperBlock, BLOCK_SIZE};

const MAGIC: u32 = 0x5A45_4E49; // "ZENI"
const VERSION: u32 = 5;
const INODE_COUNT: usize = 64;
const INODE_SIZE: usize = 128;
const INODE_TABLE_BLOCKS: usize = INODE_COUNT * INODE_SIZE / BLOCK_SIZE;
const DATA_START: usize = 1 + INODE_TABLE_BLOCKS;
const ROOT_INODE: u32 = 1;

const PERM_USER_READ: u16 = 0o400;
const PERM_USER_WRITE: u16 = 0o200;
const PERM_USER_EXEC: u16 = 0o100;
const PERM_GROUP_READ: u16 = 0o040;
const PERM_GROUP_WRITE: u16 = 0o020;
const PERM_GROUP_EXEC: u16 = 0o010;
const PERM_OTHER_READ: u16 = 0o004;
const PERM_OTHER_WRITE: u16 = 0o002;
const PERM_OTHER_EXEC: u16 = 0o001;

const EXTENT_MAGIC: u16 = 0x5A58;
const EXTENT_HEADER_SIZE: usize = 12;
const EXTENT_ENTRY_SIZE: usize = 16;
const EXTENT_ENTRIES: usize = 5;
const EXTENT_ROOT_BYTES: usize = EXTENT_HEADER_SIZE + EXTENT_ENTRIES * EXTENT_ENTRY_SIZE;

/// Minimal block-device interface used by the filesystem.
pub trait BlockDevice {
    fn read_block(&mut self, block: usize, buffer: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError>;
    /// Exact contiguous read. Reject an invalid range before issuing I/O.
    /// Controllers with scatter/gather may complete several sectors at once.
    fn read_blocks(&mut self, first: usize, out: &mut [[u8; BLOCK_SIZE]]) -> Result<(), FsError> {
        if first.checked_add(out.len()).is_none_or(|end| end > self.block_count()) {
            return Err(FsError::InvalidBlockNumber);
        }
        for (i, sector) in out.iter_mut().enumerate() {
            self.read_block(first + i, sector)?;
        }
        Ok(())
    }
    fn write_block(&mut self, block: usize, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError>;
    fn block_count(&self) -> usize;
    /// Make preceding writes durable. Write-through devices need no barrier.
    fn sync(&mut self) -> Result<(), FsError> { Ok(()) }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct OnDiskSuperBlock {
    magic: u32,
    version: u32,
    total_blocks: u32,
    free_blocks: u32,
    root_inode: u32,
    block_size: u32,
    reserved: [u8; BLOCK_SIZE - 24],
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct OnDiskInode {
    number: u32,
    file_type: u8,
    // Explicitly preserve the v5 alignment byte when serializing a table.
    padding: u8,
    permissions: u16,
    size: u64,
    links: u32,
    flags: u32,
    owner: u16,
    group: u16,
    extent_root: [u8; EXTENT_ROOT_BYTES],
    reserved: [u8; INODE_SIZE - 28 - EXTENT_ROOT_BYTES],
}

impl OnDiskInode {
    fn empty() -> Self {
        OnDiskInode {
            number: 0, file_type: 0, padding: 0, permissions: 0, size: 0, links: 0, flags: 0,
            owner: 0, group: 0,
            extent_root: [0; EXTENT_ROOT_BYTES],
            reserved: [0; INODE_SIZE - 28 - EXTENT_ROOT_BYTES],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ExtentHeader {
    magic: u16,
    entries: u16,
    max: u16,
    depth: u16,
    generation: u32,
}

impl ExtentHeader {
    fn new(depth: u16) -> Self {
        ExtentHeader { magic: EXTENT_MAGIC, entries: 0, max: EXTENT_ENTRIES as u16, depth, generation: 0 }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Extent {
    logical: u32,
    count: u32,
    physical: u64,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct ExtentIndex {
    logical: u32,
    child: u64,
    reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct OnDiskDirEntry {
    name: [u8; 56],
    inode: u32,
    file_type: u8,
    reserved: [u8; 3],
}

impl OnDiskDirEntry {
    fn name(&self) -> &[u8] {
        let length = self.name.iter().position(|&byte| byte == 0).unwrap_or(self.name.len());
        &self.name[..length]
    }
}

/// A mounted Voryael FS instance.
pub struct VoryaelFs<B: BlockDevice> {
    device: B,
    superblock: SuperBlock,
    inodes: [OnDiskInode; INODE_COUNT],
    journal: Journal,
    allocated: Vec<bool>,
    journal_start: usize,
    transaction_id: u64,
    needs_remount: bool,
    uid: u16,
    gid: u16,
}

/// Requested access to an inode.
#[derive(Clone, Copy)]
enum Access {
    Read,
    Write,
    Execute,
}

impl<B: BlockDevice> VoryaelFs<B> {
    /// Format a device with an empty filesystem.
    pub fn format(device: &mut B) -> Result<(), FsError> {
        if device.block_count() <= DATA_START + JOURNAL_BLOCKS {
            return Err(FsError::DiskFull);
        }
        let usable = device.block_count() - JOURNAL_BLOCKS;
        let superblock = OnDiskSuperBlock {
            magic: MAGIC, version: VERSION, total_blocks: usable as u32,
            free_blocks: (usable - DATA_START - 1) as u32, root_inode: ROOT_INODE,
            block_size: BLOCK_SIZE as u32, reserved: [0; BLOCK_SIZE - 24],
        };
        let bytes = as_bytes(&superblock);
        let mut block = [0u8; BLOCK_SIZE];
        block[..bytes.len()].copy_from_slice(bytes);
        device.write_block(0, &block)?;
        for table in 1..DATA_START {
            device.write_block(table, &[0; BLOCK_SIZE])?;
        }
        device.write_block(usable, &[0; BLOCK_SIZE])?;

        let mut root = OnDiskInode::empty();
        root.number = ROOT_INODE;
        root.file_type = 1;
        root.permissions = 0o755;
        root.links = 1;
        root.size = BLOCK_SIZE as u64;
        let extent = Extent { logical: 0, count: 1, physical: DATA_START as u64 };
        write_root_extent(device, &mut root, &extent)?;
        Self::write_inode(device, ROOT_INODE, &root)?;
        device.write_block(DATA_START, &[0u8; BLOCK_SIZE])?;
        device.sync()
    }

    /// Mount a formatted device, replaying any journal first.
    pub fn mount(mut device: B) -> Result<Self, FsError> {
        let mut probe = [0u8; BLOCK_SIZE];
        device.read_block(0, &mut probe)?;
        let probe_super: OnDiskSuperBlock = unsafe { core::ptr::read_unaligned(probe.as_ptr() as *const OnDiskSuperBlock) };
        if probe_super.magic == MAGIC && probe_super.version == VERSION {
            let start = probe_super.total_blocks as usize;
            if probe_super.block_size as usize == BLOCK_SIZE && start > DATA_START
                && start <= device.block_count().saturating_sub(JOURNAL_BLOCKS) {
                Journal::replay(&mut device, start)?;
            }
        }

        let mut block = [0u8; BLOCK_SIZE];
        device.read_block(0, &mut block)?;
        let disk_super: OnDiskSuperBlock = unsafe { core::ptr::read_unaligned(block.as_ptr() as *const OnDiskSuperBlock) };
        if disk_super.magic != MAGIC || disk_super.version != VERSION || disk_super.block_size as usize != BLOCK_SIZE
            || disk_super.root_inode != ROOT_INODE
            || disk_super.total_blocks as usize <= DATA_START
            || disk_super.total_blocks as usize > device.block_count().saturating_sub(JOURNAL_BLOCKS) {
            return Err(FsError::InvalidMagicNumber);
        }

        let mut inodes = [OnDiskInode::empty(); INODE_COUNT];
        for (table, group) in inodes.chunks_mut(BLOCK_SIZE / INODE_SIZE).enumerate() {
            let mut buffer = [0u8; BLOCK_SIZE];
            device.read_block(1 + table, &mut buffer)?;
            for (inode, bytes) in group.iter_mut().zip(buffer.chunks_exact(INODE_SIZE)) {
                *inode = unsafe { core::ptr::read_unaligned(bytes.as_ptr().cast::<OnDiskInode>()) };
            }
        }

        let mut fs = VoryaelFs {
            device,
            superblock: SuperBlock {
                magic: disk_super.magic,
                total_blocks: disk_super.total_blocks as usize,
                free_blocks: disk_super.free_blocks as usize,
                root_inode: disk_super.root_inode as usize,
                block_size: BLOCK_SIZE,
            },
            inodes,
            journal: Journal::new(),
            allocated: Vec::new(),
            journal_start: disk_super.total_blocks as usize,
            transaction_id: 1,
            needs_remount: false,
            uid: 0,
            gid: 0,
        };
        fs.rebuild_allocated()?;
        fs.validate_namespace()?;
        Ok(fs)
    }

    // v5 has neither hard links nor "."/".." records. Walking from the root
    // must visit each live inode exactly once, even on a deeply nested volume.
    fn validate_namespace(&mut self) -> Result<(), FsError> {
        let mut seen = [false; INODE_COUNT];
        seen[ROOT_INODE as usize] = true;
        let mut directories = vec![ROOT_INODE];
        while let Some(parent) = directories.pop() {
            let data = self.read_directory(parent)?;
            let mut names = BTreeSet::new();
            for bytes in data.chunks_exact(64) {
                let entry = unsafe { core::ptr::read_unaligned(bytes.as_ptr().cast::<OnDiskDirEntry>()) };
                if entry.inode == 0 { continue; }
                let id = entry.inode as usize; // checked by read_directory
                let name = core::str::from_utf8(entry.name()).map_err(|_| FsError::IoError)?;
                if seen[id] || name.is_empty() || name.contains('/') || matches!(name, "." | "..")
                    || !names.insert(String::from(name)) {
                    return Err(FsError::IoError);
                }
                seen[id] = true;
                if entry.file_type == 1 { directories.push(entry.inode); }
            }
        }
        for (id, inode) in self.inodes.iter().enumerate() {
            if inode.links != 0 && (!seen[id] || inode.number as usize != id
                || inode.file_type > 1 || inode.links != 1) {
                return Err(FsError::IoError);
            }
        }
        Ok(())
    }

    fn write_inode(device: &mut B, number: u32, inode: &OnDiskInode) -> Result<(), FsError> {
        let index = number as usize;
        if index == 0 || index >= INODE_COUNT { return Err(FsError::InvalidBlockNumber); }
        let table = index / (BLOCK_SIZE / INODE_SIZE);
        let offset = (index % (BLOCK_SIZE / INODE_SIZE)) * INODE_SIZE;
        let mut buffer = [0u8; BLOCK_SIZE];
        device.read_block(1 + table, &mut buffer)?;
        let bytes = as_bytes(inode);
        buffer[offset..offset + bytes.len()].copy_from_slice(bytes);
        device.write_block(1 + table, &buffer)
    }

    /// Flush metadata to disk through the journal.
    pub fn flush(&mut self) -> Result<(), FsError> {
        if self.needs_remount { return Err(FsError::IoError); }
        let result = self.flush_inner();
        // A device failure can happen on either side of the commit marker.
        // Only journal replay can decide which generation is authoritative.
        if result.is_err() { self.needs_remount = true; }
        result
    }

    fn flush_inner(&mut self) -> Result<(), FsError> {
        let disk_super = OnDiskSuperBlock {
            magic: MAGIC, version: VERSION, total_blocks: self.superblock.total_blocks as u32,
            free_blocks: self.superblock.free_blocks as u32, root_inode: ROOT_INODE,
            block_size: BLOCK_SIZE as u32, reserved: [0; BLOCK_SIZE - 24],
        };
        let bytes = as_bytes(&disk_super);
        let mut block = [0u8; BLOCK_SIZE];
        block[..bytes.len()].copy_from_slice(bytes);
        self.journal.stage(0, &block)?;

        let id = self.transaction_id;
        self.transaction_id += 1;
        self.journal.commit(&mut self.device, self.journal_start, id)
    }

    fn allocate_block(&mut self) -> Result<u32, FsError> {
        for block in DATA_START..self.superblock.total_blocks {
            if !self.allocated[block] {
                self.allocated[block] = true;
                self.superblock.free_blocks = self.superblock.free_blocks.saturating_sub(1);
                return Ok(block as u32);
            }
        }
        Err(FsError::DiskFull)
    }

    fn rebuild_allocated(&mut self) -> Result<(), FsError> {
        let mut allocated = vec![false; self.superblock.total_blocks];
        for inode in self.inodes.iter().filter(|inode| inode.links != 0) {
            let root = inode.extent_root;
            let mut logical_end = 0;
            let valid = for_each_extent(&root, &mut self.device, &mut |visit| {
                let (start, count) = match visit {
                    ExtentVisit::Leaf(run) => {
                        if run.count == 0 || run.logical < logical_end { return false; }
                        let Some(end) = run.logical.checked_add(run.count) else { return false };
                        logical_end = end;
                        (run.physical, u64::from(run.count))
                    }
                    ExtentVisit::Node(block) => (block, 1),
                };
                let Some(end) = start.checked_add(count) else { return false };
                if start < DATA_START as u64 || end > allocated.len() as u64 { return false; }
                let slice = &mut allocated[start as usize..end as usize];
                if slice.contains(&true) { return false; }
                slice.fill(true);
                true
            })?;
            if !valid { return Err(FsError::IoError); }
        }
        // Early v5 formatters counted the root directory's block as free.
        self.superblock.free_blocks = allocated[DATA_START..].iter().filter(|&&used| !used).count();
        self.allocated = allocated;
        Ok(())
    }

    // Data and new tree nodes are written to free blocks; directory changes
    // are staged in the journal. No old data is overwritten before commit.
    fn transaction<T>(&mut self, edit: impl FnOnce(&mut Self) -> Result<T, FsError>) -> Result<T, FsError> {
        if self.needs_remount { return Err(FsError::IoError); }
        let original = self.inodes;
        let free = self.superblock.free_blocks;
        let result = edit(self).and_then(|value| {
            let per_block = BLOCK_SIZE / INODE_SIZE;
            for (table, (before, after)) in original.chunks(per_block)
                .zip(self.inodes.chunks(per_block)).enumerate() {
                if before == after { continue; }
                let mut block = [0; BLOCK_SIZE];
                for (slot, inode) in block.chunks_exact_mut(INODE_SIZE).zip(after) {
                    slot.copy_from_slice(as_bytes(inode));
                }
                self.journal.stage((1 + table) as u32, &block)?;
            }
            Ok(value)
        });
        match result {
            Ok(value) => { self.flush()?; Ok(value) }
            Err(err) => {
                self.journal.discard();
                self.inodes = original;
                self.superblock.free_blocks = free;
                if self.rebuild_allocated().is_err() { self.needs_remount = true; }
                Err(err)
            }
        }
    }

    // ---- extent operations -------------------------------------------------

    fn release_block(&mut self, block: u64) {
        self.allocated[block as usize] = false;
        self.superblock.free_blocks += 1;
    }

    fn extents(&mut self, inode: &OnDiskInode) -> Result<(Vec<Extent>, Vec<u64>), FsError> {
        let mut runs = Vec::new();
        let mut nodes = Vec::new();
        for_each_extent(&inode.extent_root, &mut self.device, &mut |entry| {
            match entry {
                ExtentVisit::Leaf(run) => runs.push(run),
                ExtentVisit::Node(block) => nodes.push(block),
            }
            true
        })?;
        Ok((runs, nodes))
    }

    // Pack a complete new v5 tree bottom-up. Index blocks use the same
    // allocator as file data and remain unreachable until the inode commits.
    fn build_tree(&mut self, runs: &[Extent]) -> Result<[u8; EXTENT_ROOT_BYTES], FsError> {
        let mut entries: Vec<(u32, [u8; EXTENT_ENTRY_SIZE])> = runs.iter()
            .map(|run| (run.logical, as_bytes(run).try_into().unwrap())).collect();
        let mut depth = 0;
        let capacity = (BLOCK_SIZE - EXTENT_HEADER_SIZE) / EXTENT_ENTRY_SIZE;
        while entries.len() > EXTENT_ENTRIES {
            let mut parents = Vec::new();
            for group in entries.chunks(capacity) {
                let child = self.allocate_block()?;
                let mut bytes = [0; BLOCK_SIZE];
                pack_node(&mut bytes, depth, group);
                self.device.write_block(child as usize, &bytes)?;
                let index = ExtentIndex { logical: group[0].0, child: child as u64, reserved: 0 };
                parents.push((group[0].0, as_bytes(&index).try_into().unwrap()));
            }
            entries = parents;
            depth += 1;
        }
        let mut root = [0; EXTENT_ROOT_BYTES];
        pack_node(&mut root, depth, &entries);
        Ok(root)
    }

    fn map_block(&mut self, inode: &OnDiskInode, logical: u32) -> Result<Option<u64>, FsError> {
        let mut result = None;
        let root = inode.extent_root;
        for_each_extent(&root, &mut self.device, &mut |visit| {
            if let ExtentVisit::Leaf(extent) = visit {
                if logical >= extent.logical && logical - extent.logical < extent.count {
                    result = Some(extent.physical + (logical - extent.logical) as u64);
                    return false;
                }
            }
            true
        })?;
        Ok(result)
    }

    fn free_extents(&mut self, inode: &OnDiskInode) -> Result<(), FsError> {
        let total_blocks = self.superblock.total_blocks;
        let root = inode.extent_root;
        for_each_extent(&root, &mut self.device, &mut |visit| {
            let blocks: core::ops::Range<u64> = match visit {
                ExtentVisit::Leaf(extent) => extent.physical..extent.physical + extent.count as u64,
                ExtentVisit::Node(block) => block..block + 1,
            };
            for block in blocks {
                if block as usize >= DATA_START && (block as usize) < total_blocks {
                    self.superblock.free_blocks += 1;
                    if let Some(flag) = self.allocated.get_mut(block as usize) { *flag = false; }
                }
            }
            true
        })?;
        Ok(())
    }

    // ---- directory operations ----------------------------------------------

    fn read_directory(&mut self, inode_number: u32) -> Result<Vec<u8>, FsError> {
        let inode = *self.inodes.get(inode_number as usize).ok_or(FsError::IoError)?;
        if inode.file_type != 1 || inode.links == 0 { return Err(FsError::FileNotFound); }
        if !self.may(&inode, Access::Read) { return Err(FsError::PermissionDenied); }
        if inode.size == 0 || inode.size % BLOCK_SIZE as u64 != 0
            || inode.size > (self.superblock.total_blocks * BLOCK_SIZE) as u64 {
            return Err(FsError::IoError);
        }
        let size = inode.size as usize;
        let mut data = Vec::with_capacity(size);
        let total = (size + BLOCK_SIZE - 1) / BLOCK_SIZE;
        for logical in 0..total {
            let physical = match self.map_block(&inode, logical as u32)? {
                Some(block) => block as usize,
                None => return Err(FsError::IoError),
            };
            let mut buffer = [0u8; BLOCK_SIZE];
            self.device.read_block(physical, &mut buffer)?;
            let remaining = size - data.len();
            data.extend_from_slice(&buffer[..remaining.min(BLOCK_SIZE)]);
        }
        for bytes in data.chunks_exact(64) {
            let record = unsafe { core::ptr::read_unaligned(bytes.as_ptr().cast::<OnDiskDirEntry>()) };
            if record.inode == 0 { continue; }
            let target = self.inodes.get(record.inode as usize).ok_or(FsError::IoError)?;
            if target.links == 0 || target.file_type != record.file_type || record.inode == ROOT_INODE {
                return Err(FsError::IoError);
            }
        }
        Ok(data)
    }

    fn stage_directory_slot(&mut self, parent: u32, data: &[u8], slot: usize) -> Result<(), FsError> {
        let logical = slot * core::mem::size_of::<OnDiskDirEntry>() / BLOCK_SIZE;
        let inode = self.inodes[parent as usize];
        let physical = self.map_block(&inode, logical as u32)?.ok_or(FsError::IoError)?;
        let start = logical * BLOCK_SIZE;
        let block = data[start..start + BLOCK_SIZE].try_into().map_err(|_| FsError::IoError)?;
        self.journal.stage(physical as u32, block)
    }

    pub fn find_at(&mut self, parent: u32, name: &str) -> Option<u32> {
        self.lookup(parent, name).ok().flatten()
    }

    fn lookup(&mut self, parent: u32, name: &str) -> Result<Option<u32>, FsError> {
        let data = self.read_directory(parent)?;
        for entry in data.chunks_exact(64) {
            let record: OnDiskDirEntry = unsafe { core::ptr::read_unaligned(entry.as_ptr() as *const OnDiskDirEntry) };
            if record.inode != 0 && record.name() == name.as_bytes() { return Ok(Some(record.inode)); }
        }
        Ok(None)
    }

    pub fn find(&mut self, name: &str) -> Option<u32> { self.find_at(ROOT_INODE, name) }

    pub fn resolve(&mut self, path: &str) -> Result<u32, FsError> {
        let mut current = ROOT_INODE;
        for component in path.trim_matches('/').split('/').filter(|part| !part.is_empty()) {
            let parent = self.inodes[current as usize];
            if parent.file_type != 1 || !self.may(&parent, Access::Execute) {
                return Err(FsError::PermissionDenied);
            }
            current = self.lookup(current, component)?.ok_or(FsError::FileNotFound)?;
        }
        Ok(current)
    }

    pub fn list(&mut self, path: &str) -> Result<Vec<(String, bool)>, FsError> {
        let inode = self.resolve(path)?;
        let data = self.read_directory(inode)?;
        let mut result = Vec::new();
        for entry in data.chunks_exact(64) {
            let record: OnDiskDirEntry = unsafe { core::ptr::read_unaligned(entry.as_ptr() as *const OnDiskDirEntry) };
            if record.inode == 0 { continue; }
            result.push((
                String::from(core::str::from_utf8(record.name()).unwrap_or("?")),
                record.file_type == 1,
            ));
        }
        Ok(result)
    }

    pub fn create_at(&mut self, parent: u32, name: &str, is_directory: bool) -> Result<u32, FsError> {
        self.transaction(|fs| fs.create_entry(parent, name, is_directory, &[]))
    }

    fn create_entry(&mut self, parent: u32, name: &str, is_directory: bool, contents: &[u8]) -> Result<u32, FsError> {
        let parent_inode = *self.inodes.get(parent as usize).ok_or(FsError::FileNotFound)?;
        if !self.may(&parent_inode, Access::Write) || !self.may(&parent_inode, Access::Execute) {
            return Err(FsError::PermissionDenied);
        }
        if name.is_empty() || name.len() > 56 || name.contains(['/', '\0']) || matches!(name, "." | "..") || self.lookup(parent, name)?.is_some() {
            return Err(FsError::InvalidPath);
        }
        let inode_number = (1..INODE_COUNT).find(|&i| self.inodes[i].links == 0).ok_or(FsError::DiskFull)? as u32;

        let mut inode = OnDiskInode::empty();
        inode.number = inode_number;
        inode.file_type = if is_directory { 1 } else { 0 };
        inode.permissions = if is_directory { 0o755 } else { 0o644 };
        inode.owner = self.uid;
        inode.group = self.gid;
        inode.links = 1;
        if is_directory {
            inode.size = BLOCK_SIZE as u64;
            let block = self.allocate_block()?;
            let extent = Extent { logical: 0, count: 1, physical: block as u64 };
            write_root_extent(&mut self.device, &mut inode, &extent)?;
            self.device.write_block(block as usize, &[0; BLOCK_SIZE])?;
        }
        let mut entry = OnDiskDirEntry { name: [0; 56], inode: inode_number,
            file_type: if is_directory { 1 } else { 0 }, reserved: [0; 3] };
        entry.name[..name.len()].copy_from_slice(name.as_bytes());
        self.inodes[inode_number as usize] = inode;
        // Grow the directory last. Its old extent-index blocks still belong
        // to the previous generation until the journal marker is durable.
        if !contents.is_empty() { self.write_contents(inode_number, contents)?; }
        self.insert_record(parent, &entry)?;
        Ok(inode_number)
    }

    fn insert_record(&mut self, parent: u32, entry: &OnDiskDirEntry) -> Result<(), FsError> {
        let parent_inode = self.inodes[parent as usize];
        let mut data = self.read_directory(parent)?;
        let slot = match data.chunks_exact(64).position(|entry| {
            let record: OnDiskDirEntry = unsafe { core::ptr::read_unaligned(entry.as_ptr() as *const OnDiskDirEntry) };
            record.inode == 0
        }) {
            Some(index) => index,
            None => {
                let block = self.allocate_block()?;
                let (mut runs, nodes) = self.extents(&parent_inode)?;
                push_run(&mut runs, (data.len() / BLOCK_SIZE) as u32, block);
                self.inodes[parent as usize].extent_root = self.build_tree(&runs)?;
                for node in nodes { self.release_block(node); }
                let first = data.len() / 64;
                data.extend_from_slice(&[0u8; BLOCK_SIZE]);
                self.inodes[parent as usize].size = data.len() as u64;
                first
            }
        };

        let bytes = as_bytes(entry);
        data[slot * 64..slot * 64 + bytes.len()].copy_from_slice(bytes);
        self.stage_directory_slot(parent, &data, slot)
    }

    /// Move a named entry into another directory in one journal transaction.
    /// The inode (and its children, extents and ownership) stays unchanged.
    pub fn move_into(&mut self, path: &str, destination: &str) -> Result<(), FsError> {
        let (dir, name) = path.trim_matches('/').rsplit_once('/').unwrap_or(("", path.trim_matches('/')));
        if name.is_empty() { return Err(FsError::InvalidPath); }
        let from = self.resolve(dir)?;
        let id = self.resolve(path)?;
        let to = self.resolve(destination)?;
        if from == to { return Ok(()); }
        for parent in [from, to] {
            let inode = self.inodes[parent as usize];
            if inode.file_type != 1 || !self.may(&inode, Access::Write) || !self.may(&inode, Access::Execute) {
                return Err(FsError::PermissionDenied);
            }
        }
        if self.lookup(to, name)?.is_some() { return Err(FsError::InvalidPath); }
        if self.inodes[id as usize].file_type == 1 {
            let mut parent = ROOT_INODE;
            for part in destination.split('/').filter(|s| !s.is_empty()) {
                parent = self.lookup(parent, part)?.ok_or(FsError::FileNotFound)?;
                if parent == id { return Err(FsError::InvalidPath); }
            }
        }
        let mut data = self.read_directory(from)?;
        for (index, slot) in data.chunks_exact_mut(64).enumerate() {
            let entry = unsafe { core::ptr::read_unaligned(slot.as_ptr().cast::<OnDiskDirEntry>()) };
            if entry.inode == id && entry.name() == name.as_bytes() {
                slot.fill(0);
                return self.transaction(|fs| {
                    fs.insert_record(to, &entry)?;
                    fs.stage_directory_slot(from, &data, index)
                });
            }
        }
        Err(FsError::FileNotFound)
    }

    pub fn create_path(&mut self, path: &str, is_directory: bool) -> Result<u32, FsError> {
        let path = path.trim_matches('/');
        let (parent_path, name) = match path.rfind('/') {
            Some(index) => (&path[..index], &path[index + 1..]),
            None => ("", path),
        };
        let parent = if parent_path.is_empty() { ROOT_INODE } else { self.resolve(parent_path)? };
        self.create_at(parent, name, is_directory)
    }

    pub fn create(&mut self, name: &str, is_directory: bool) -> Result<u32, FsError> {
        self.create_at(ROOT_INODE, name, is_directory)
    }

    /// Rename one entry in place, preserving its inode and directory children.
    pub fn rename(&mut self, path: &str, name: &str) -> Result<(), FsError> {
        if name.is_empty() || name.len() > 56 || name.contains('/') || name.contains('\0')
            || name == "." || name == ".." { return Err(FsError::InvalidPath); }
        let (dir, old) = path.rsplit_once('/').unwrap_or(("", path));
        let parent = self.resolve(dir)?;
        if old == name { self.resolve(path)?; return Ok(()); }
        let inode = self.inodes[parent as usize];
        if !self.may(&inode, Access::Write) || !self.may(&inode, Access::Execute) {
            return Err(FsError::PermissionDenied);
        }
        let mut data = self.read_directory(parent)?;
        let mut slot = None;
        for (i, bytes) in data.chunks_exact(64).enumerate() {
            let entry = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const OnDiskDirEntry) };
            if entry.inode == 0 { continue; }
            if entry.name() == name.as_bytes() { return Err(FsError::InvalidPath); }
            if entry.name() == old.as_bytes() { slot = Some(i); }
        }
        let slot = slot.ok_or(FsError::FileNotFound)?;
        let offset = slot * 64;
        data[offset..offset+56].fill(0);
        data[offset..offset+name.len()].copy_from_slice(name.as_bytes());
        self.transaction(|fs| fs.stage_directory_slot(parent, &data, slot))
    }

    // ---- file operations ---------------------------------------------------

    /// Write data to a file inode, replacing its contents.
    pub fn write(&mut self, inode_number: u32, data: &[u8]) -> Result<(), FsError> {
        self.transaction(|fs| fs.write_contents(inode_number, data))
    }

    /// Create a new file and its contents in one transaction. Never overwrite
    /// a colliding destination (used by desktop Save As and Copy).
    pub fn create_with_data(&mut self, path: &str, data: &[u8]) -> Result<u32, FsError> {
        let path = path.trim_matches('/');
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let parent = self.resolve(dir)?;
        self.transaction(|fs| fs.create_entry(parent, name, false, data))
    }

    fn write_contents(&mut self, inode_number: u32, data: &[u8]) -> Result<(), FsError> {
        let index = inode_number as usize;
        if index == 0 || index >= INODE_COUNT || self.inodes[index].links == 0 {
            return Err(FsError::FileNotFound);
        }
        if !self.may(&self.inodes[index], Access::Write) {
            return Err(FsError::PermissionDenied);
        }
        let old_inode = self.inodes[index];
        if old_inode.file_type != 0 { return Err(FsError::InvalidPath); }
        let fs = self;
            let mut runs = Vec::new();
            for (logical, chunk) in data.chunks(BLOCK_SIZE).enumerate() {
                let block = fs.allocate_block()?;
                let mut buffer = [0; BLOCK_SIZE];
                buffer[..chunk.len()].copy_from_slice(chunk);
                fs.device.write_block(block as usize, &buffer)?;
                push_run(&mut runs, logical as u32, block);
            }
            fs.inodes[index].extent_root = fs.build_tree(&runs)?;
            fs.inodes[index].size = data.len() as u64;
            fs.free_extents(&old_inode)
    }

    /// Read a range of a file.
    pub fn read_range(&mut self, inode_number: u32, offset: u64, length: usize) -> Result<Vec<u8>, FsError> {
        let index = inode_number as usize;
        if index == 0 || index >= INODE_COUNT || self.inodes[index].links == 0 {
            return Err(FsError::FileNotFound);
        }
        if !self.may(&self.inodes[index], Access::Read) {
            return Err(FsError::PermissionDenied);
        }
        let size = self.inodes[index].size;
        if offset >= size { return Ok(Vec::new()); }
        let available = (size - offset) as usize;
        let length = length.min(available);
        let mut result = Vec::with_capacity(length);
        while result.len() < length {
            let position = offset + result.len() as u64;
            let logical = position / BLOCK_SIZE as u64;
            let within = (position % BLOCK_SIZE as u64) as usize;
            let inode = self.inodes[index];
            let mut buffer = [0u8; BLOCK_SIZE];
            if let Some(physical) = self.map_block(&inode, logical as u32)? {
                self.device.read_block(physical as usize, &mut buffer)?;
            }
            // Unmapped (sparse) regions read as zeroes.
            let take = (BLOCK_SIZE - within).min(length - result.len());
            result.extend_from_slice(&buffer[within..within + take]);
        }
        Ok(result)
    }

    /// Set a file's logical length without allocating blocks (sparse file).
    pub fn truncate(&mut self, inode_number: u32, size: u64) -> Result<(), FsError> {
        let index = inode_number as usize;
        if index == 0 || index >= INODE_COUNT || self.inodes[index].links == 0 {
            return Err(FsError::FileNotFound);
        }
        let old = self.inodes[index];
        if old.file_type != 0 { return Err(FsError::InvalidPath); }
        if !self.may(&old, Access::Write) { return Err(FsError::PermissionDenied); }
        if size.div_ceil(BLOCK_SIZE as u64) > u32::MAX as u64 { return Err(FsError::DiskFull); }
        self.transaction(|fs| {
            if size < old.size {
                let (runs, nodes) = fs.extents(&old)?;
                let mut kept = Vec::new();
                let mut freed = Vec::new();
                let full = (size / BLOCK_SIZE as u64) as u32;
                let tail = size as usize % BLOCK_SIZE;
                for run in runs {
                    let n = full.saturating_sub(run.logical).min(run.count);
                    if n > 0 { kept.push(Extent { count: n, ..run }); }
                    if n < run.count {
                        let start = run.physical + u64::from(n);
                        if run.logical + n == full && tail != 0 {
                            let mut buffer = [0; BLOCK_SIZE];
                            fs.device.read_block(start as usize, &mut buffer)?;
                            buffer[tail..].fill(0);
                            let block = fs.allocate_block()?;
                            fs.device.write_block(block as usize, &buffer)?;
                            push_run(&mut kept, full, block);
                        }
                        freed.push(start..run.physical + u64::from(run.count));
                    }
                }
                fs.inodes[index].extent_root = fs.build_tree(&kept)?;
                for block in nodes.into_iter().chain(freed.into_iter().flatten()) {
                    fs.release_block(block);
                }
            }
            fs.inodes[index].size = size;
            Ok(())
        })
    }

    pub fn read(&mut self, inode_number: u32) -> Result<Vec<u8>, FsError> {
        let size = self.stat(inode_number)?.0;
        if size > usize::MAX as u64 { return Err(FsError::IoError); }
        self.read_range(inode_number, 0, size as usize)
    }

    pub fn unlink(&mut self, path: &str) -> Result<(), FsError> {
        self.transaction(|fs| fs.remove_entry(path))
    }

    fn remove_entry(&mut self, path: &str) -> Result<(), FsError> {
        let inode_number = self.resolve(path)?;
        if inode_number == ROOT_INODE { return Err(FsError::InvalidPath); }
        if self.stat(inode_number)?.1 && !self.list(path)?.is_empty() {
            return Err(FsError::DirectoryNotEmpty);
        }
        let trimmed = path.trim_matches('/');
        let parent_path = match trimmed.rfind('/') { Some(i) => &trimmed[..i], None => "" };
        let parent = if parent_path.is_empty() { ROOT_INODE } else { self.resolve(parent_path)? };
        let parent_inode = self.inodes[parent as usize];
        if !self.may(&parent_inode, Access::Write) || !self.may(&parent_inode, Access::Execute) {
            return Err(FsError::PermissionDenied);
        }
        let mut data = self.read_directory(parent)?;
        let slot = data.chunks_exact(64).position(|bytes| {
            let entry = unsafe { core::ptr::read_unaligned(bytes.as_ptr().cast::<OnDiskDirEntry>()) };
            entry.inode == inode_number
        }).ok_or(FsError::IoError)?;
        data[slot * 64..(slot + 1) * 64].fill(0);
        self.stage_directory_slot(parent, &data, slot)?;
        let old_inode = self.inodes[inode_number as usize];
        self.free_extents(&old_inode)?;
        let inode = &mut self.inodes[inode_number as usize];
        inode.links = 0;
        inode.size = 0;
        clear_extent_root(inode);
        Ok(())
    }

    pub fn stat(&self, inode_number: u32) -> Result<(u64, bool), FsError> {
        let inode = self.inodes.get(inode_number as usize).ok_or(FsError::FileNotFound)?;
        if inode.links == 0 { return Err(FsError::FileNotFound); }
        Ok((inode.size, inode.file_type == 1))
    }

    /// Stored mode, owner and group, without changing the on-disk format.
    pub fn permissions(&self, inode_number: u32) -> Result<(u16, u16, u16), FsError> {
        self.stat(inode_number)?;
        let inode = self.inodes[inode_number as usize];
        Ok((inode.permissions, inode.owner, inode.group))
    }

    pub fn superblock(&self) -> &SuperBlock { &self.superblock }

    /// Set the identity used for subsequent permission checks (0 = root).
    pub fn set_user(&mut self, uid: u16, gid: u16) {
        self.uid = uid;
        self.gid = gid;
    }

    pub fn current_user(&self) -> (u16, u16) { (self.uid, self.gid) }

    /// Check whether the current user has the requested access to an inode.
    /// Root (uid 0) bypasses all checks.
    fn may(&self, inode: &OnDiskInode, access: Access) -> bool {
        if self.uid == 0 { return true; }
        let (user_bits, group_bits, other_bits) = match access {
            Access::Read => (PERM_USER_READ, PERM_GROUP_READ, PERM_OTHER_READ),
            Access::Write => (PERM_USER_WRITE, PERM_GROUP_WRITE, PERM_OTHER_WRITE),
            Access::Execute => (PERM_USER_EXEC, PERM_GROUP_EXEC, PERM_OTHER_EXEC),
        };
        if inode.owner == self.uid {
            inode.permissions & user_bits != 0
        } else if inode.group == self.gid {
            inode.permissions & group_bits != 0
        } else {
            inode.permissions & other_bits != 0
        }
    }

    /// Change a file or directory's permission bits.
    pub fn chmod(&mut self, path: &str, mode: u16) -> Result<(), FsError> {
        let number = self.resolve(path)?;
        let owner = self.inodes[number as usize].owner;
        if self.uid != 0 && self.uid != owner {
            return Err(FsError::PermissionDenied);
        }
        self.transaction(|fs| { fs.inodes[number as usize].permissions = mode & 0o7777; Ok(()) })
    }

    /// Change a file or directory's owner and group (root only).
    pub fn chown(&mut self, path: &str, owner: u16, group: u16) -> Result<(), FsError> {
        if self.uid != 0 { return Err(FsError::PermissionDenied); }
        let number = self.resolve(path)?;
        self.transaction(|fs| {
            fs.inodes[number as usize].owner = owner;
            fs.inodes[number as usize].group = group;
            Ok(())
        })
    }
}

// ---- extent tree helpers --------------------------------------------------

fn as_bytes<T>(value: &T) -> &[u8] {
    unsafe { core::slice::from_raw_parts(value as *const T as *const u8, core::mem::size_of::<T>()) }
}

fn read_header(bytes: &[u8]) -> Option<ExtentHeader> {
    if bytes.len() < EXTENT_HEADER_SIZE { return None; }
    let header: ExtentHeader = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const ExtentHeader) };
    if header.magic != EXTENT_MAGIC { return None; }
    Some(header)
}

fn write_header(bytes: &mut [u8], header: &ExtentHeader) {
    bytes[..EXTENT_HEADER_SIZE].copy_from_slice(as_bytes(header));
}

fn clear_extent_root(inode: &mut OnDiskInode) {
    inode.extent_root = [0; EXTENT_ROOT_BYTES];
    write_header(&mut inode.extent_root, &ExtentHeader::new(0));
}

fn write_root_extent<B: BlockDevice>(device: &mut B, inode: &mut OnDiskInode, extent: &Extent) -> Result<(), FsError> {
    clear_extent_root(inode);
    let offset = EXTENT_HEADER_SIZE;
    inode.extent_root[offset..offset + EXTENT_ENTRY_SIZE].copy_from_slice(as_bytes(extent));
    let mut header = ExtentHeader::new(0);
    header.entries = 1;
    write_header(&mut inode.extent_root, &header);
    let _ = device;
    Ok(())
}

/// Walk every leaf extent and node block of an extent tree.
enum ExtentVisit {
    Leaf(Extent),
    Node(u64),
}

fn for_each_extent<B: BlockDevice>(
    root: &[u8],
    device: &mut B,
    visit: &mut dyn FnMut(ExtentVisit) -> bool,
) -> Result<bool, FsError> {
    // Older empty files have an all-zero inline root.
    if root.len() == EXTENT_ROOT_BYTES && root.iter().all(|&b| b == 0) { return Ok(true); }
    let header = read_header(root).ok_or(FsError::IoError)?;
    if header.depth > 8 { return Err(FsError::IoError); }
    for index in 0..header.entries as usize {
        let offset = EXTENT_HEADER_SIZE + index * EXTENT_ENTRY_SIZE;
        if offset + EXTENT_ENTRY_SIZE > root.len() { return Err(FsError::IoError); }
        if header.depth == 0 {
            let extent: Extent = unsafe { core::ptr::read_unaligned(root[offset..].as_ptr() as *const Extent) };
            if !visit(ExtentVisit::Leaf(extent)) { return Ok(false); }
        } else {
            let index_entry: ExtentIndex = unsafe { core::ptr::read_unaligned(root[offset..].as_ptr() as *const ExtentIndex) };
            if !visit(ExtentVisit::Node(index_entry.child)) { return Ok(false); }
            let mut buffer = [0u8; BLOCK_SIZE];
            device.read_block(index_entry.child as usize, &mut buffer)?;
            if read_header(&buffer).map(|h| h.depth) != Some(header.depth - 1) {
                return Err(FsError::IoError);
            }
            if !for_each_extent(&buffer, device, visit)? { return Ok(false); }
        }
    }
    Ok(true)
}

fn push_run(runs: &mut Vec<Extent>, logical: u32, block: u32) {
    if let Some(last) = runs.last_mut() {
        if last.logical + last.count == logical && last.physical + u64::from(last.count) == u64::from(block) {
            last.count += 1;
            return;
        }
    }
    runs.push(Extent { logical, count: 1, physical: u64::from(block) });
}

fn pack_node(bytes: &mut [u8], depth: u16, entries: &[(u32, [u8; EXTENT_ENTRY_SIZE])]) {
    let mut header = ExtentHeader::new(depth);
    header.max = ((bytes.len() - EXTENT_HEADER_SIZE) / EXTENT_ENTRY_SIZE) as u16;
    header.entries = entries.len() as u16;
    write_header(bytes, &header);
    for (slot, (_, entry)) in bytes[EXTENT_HEADER_SIZE..].chunks_exact_mut(EXTENT_ENTRY_SIZE).zip(entries) {
        slot.copy_from_slice(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct MemoryDevice { blocks: Vec<[u8; BLOCK_SIZE]>, writes_left: Option<usize> }

    impl BlockDevice for MemoryDevice {
        fn read_block(&mut self, block: usize, buffer: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
            if block >= self.blocks.len() { return Err(FsError::InvalidBlockNumber); }
            buffer.copy_from_slice(&self.blocks[block]);
            Ok(())
        }
        fn write_block(&mut self, block: usize, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
            if let Some(left) = &mut self.writes_left {
                if *left == 0 { return Err(FsError::IoError); }
                *left -= 1;
            }
            if block >= self.blocks.len() { return Err(FsError::InvalidBlockNumber); }
            self.blocks[block].copy_from_slice(data);
            Ok(())
        }
        fn block_count(&self) -> usize { self.blocks.len() }
    }

    fn memory(count: usize) -> MemoryDevice {
        MemoryDevice { blocks: vec![[0; BLOCK_SIZE]; count], writes_left: None }
    }

    #[test]
    fn fragmented_replacement_and_unaligned_reads_survive_remount() {
        let mut dev = memory(256);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        for i in 0..45 {
            let id = fs.create(&alloc::format!("slot{i}"), false).unwrap();
            fs.write(id, &[i; BLOCK_SIZE]).unwrap();
        }
        for i in (0..40).step_by(2) {
            fs.unlink(&alloc::format!("slot{i}")).unwrap();
        }
        let id = fs.create("fragmented", false).unwrap();
        let data: Vec<_> = (0..18 * BLOCK_SIZE + 17).map(|i| (i / BLOCK_SIZE) as u8).collect();
        fs.write(id, &data).unwrap();
        let mut fs = VoryaelFs::mount(fs.device).unwrap();
        assert_eq!(fs.read(id).unwrap(), data);
        assert_eq!(fs.read_range(id, 509, 782).unwrap(), data[509..1291]);
        assert_eq!(fs.read_range(id, data.len() as u64 - 2, 99).unwrap(), data[data.len()-2..]);
        for i in (1..45).step_by(2) {
            let neighbor = fs.find(&alloc::format!("slot{i}")).unwrap();
            assert_eq!(fs.read(neighbor).unwrap(), [i; BLOCK_SIZE]);
        }
    }

    #[test]
    fn disk_full_does_not_destroy_previous_contents_or_leak_blocks() {
        let mut dev = memory(64);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        let id = fs.create("notes", false).unwrap();
        fs.write(id, b"original").unwrap();
        let free = fs.superblock().free_blocks;
        assert_eq!(fs.write(id, &[3; 64 * BLOCK_SIZE]), Err(FsError::DiskFull));
        assert_eq!(fs.read(id).unwrap(), b"original");
        assert_eq!(fs.superblock().free_blocks, free);
        let mut fs = VoryaelFs::mount(fs.device).unwrap();
        assert_eq!(fs.read(id).unwrap(), b"original");
    }

    #[test]
    fn save_as_is_atomic_and_never_overwrites_a_collision() {
        let mut dev = memory(128);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        let source = fs.create_with_data("source", b"keep me").unwrap();
        assert_eq!(fs.create_with_data("source",b"overwrite"),Err(FsError::InvalidPath));
        assert_eq!(fs.read(source).unwrap(),b"keep me");
        let payload = [29; 900];
        for budget in 0..100 {
            let mut attempt = VoryaelFs::mount(fs.device.clone()).unwrap();
            attempt.device.writes_left = Some(budget);
            let result = attempt.create_with_data("copy",&payload);
            attempt.device.writes_left = None;
            let mut recovered = VoryaelFs::mount(attempt.device).unwrap();
            assert_eq!(recovered.read(source).unwrap(),b"keep me");
            if let Some(id) = recovered.find("copy") {
                assert_eq!(recovered.read(id).unwrap(),payload);
            } else { assert!(result.is_err()); }
            if result.is_ok() { return; }
        }
        panic!("Save As never committed");
    }

    #[test]
    fn directory_move_is_atomic_across_two_parents() {
        let mut device = memory(256);
        VoryaelFs::format(&mut device).unwrap();
        let mut fs = VoryaelFs::mount(device).unwrap();
        fs.create("from", true).unwrap();
        fs.create("to", true).unwrap();
        let folder = fs.create_path("from/project", true).unwrap();
        let note = fs.create_with_data("from/project/note", b"retained").unwrap();
        assert_eq!(fs.move_into("from", "from/project"), Err(FsError::InvalidPath));
        // Moving into a full directory also journals its growth.
        for i in 0..8 { fs.create_path(&alloc::format!("to/n{i}"), false).unwrap(); }
        for budget in 0..100 {
            let mut attempt = VoryaelFs::mount(fs.device.clone()).unwrap();
            attempt.device.writes_left = Some(budget);
            let result = attempt.move_into("from/project", "/to");
            attempt.device.writes_left = None;
            let mut recovered = VoryaelFs::mount(attempt.device).unwrap();
            let old = recovered.resolve("from/project").ok();
            let new = recovered.resolve("to/project").ok();
            assert!(matches!((old, new), (Some(id), None) | (None, Some(id)) if id == folder));
            let path = if new.is_some() { "to/project/note" } else { "from/project/note" };
            assert_eq!(recovered.resolve(path), Ok(note));
            assert_eq!(recovered.read(note).unwrap(), b"retained");
            if result.is_ok() {
                assert_eq!(new, Some(folder));
                recovered.create_path("from/project", true).unwrap();
                assert_eq!(recovered.move_into("from/project", "to"), Err(FsError::InvalidPath));
                return;
            }
        }
        panic!("move did not complete");
    }

    #[test]
    fn bad_directory_inode_reports_io_error_and_prevents_mutations() {
        let mut device = memory(128);
        VoryaelFs::format(&mut device).unwrap();
        let mut fs = VoryaelFs::mount(device).unwrap();
        fs.create("folder", true).unwrap();
        let root = fs.inodes[ROOT_INODE as usize];
        let block = fs.map_block(&root, 0).unwrap().unwrap() as usize;
        fs.device.blocks[block][56..60].copy_from_slice(&u32::MAX.to_le_bytes());
        let original = fs.device.blocks.clone();
        assert_eq!(fs.resolve("folder/child"), Err(FsError::IoError));
        assert_eq!(fs.create("another", false), Err(FsError::IoError));
        assert_eq!(fs.device.blocks, original);
    }

    #[test]
    fn mount_rejects_ambiguous_or_unreachable_entries() {
        let mut dev = memory(128);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        let folder = fs.create("work", true).unwrap();
        fs.create_with_data("note", b"keep").unwrap();
        let root = fs.inodes[ROOT_INODE as usize];
        let root_block = fs.map_block(&root, 0).unwrap().unwrap() as usize;
        let directory = fs.inodes[folder as usize];
        let child_block = fs.map_block(&directory, 0).unwrap().unwrap() as usize;

        let mut orphan = fs.device.clone();
        orphan.blocks[root_block][64..128].fill(0);
        assert!(matches!(VoryaelFs::mount(orphan), Err(FsError::IoError)));

        let mut duplicate_name = fs.device.clone();
        duplicate_name.blocks[root_block][64..68].copy_from_slice(b"work");
        assert!(matches!(VoryaelFs::mount(duplicate_name), Err(FsError::IoError)));

        let mut two_parents = fs.device;
        let root_data = two_parents.blocks[root_block];
        two_parents.blocks[child_block][..64].copy_from_slice(&root_data[64..128]);
        assert!(matches!(VoryaelFs::mount(two_parents), Err(FsError::IoError)));
    }

    #[test]
    fn one_block_replacement_only_journals_the_changed_inode_table_sector_and_superblock() {
        let mut dev = memory(128);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        let id = fs.create_with_data("note", b"old").unwrap();
        // One new data block, two journal records, the marker, two home
        // blocks, and the final header clear.
        fs.device.writes_left = Some(7);
        fs.write(id, b"new").unwrap();
        let mut fs = VoryaelFs::mount(fs.device).unwrap();
        assert_eq!(fs.read(id).unwrap(), b"new");
    }

    #[test]
    fn interrupted_save_as_preserves_a_fragmented_directory_index() {
        let mut dev = memory(256);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        for i in 0..48 {
            fs.create_with_data(&alloc::format!("note{i}"), &[i]).unwrap();
        }
        let root = fs.inodes[ROOT_INODE as usize];
        assert!(!fs.extents(&root).unwrap().1.is_empty());
        for budget in 0..100 {
            let mut attempt = VoryaelFs::mount(fs.device.clone()).unwrap();
            attempt.device.writes_left = Some(budget);
            let result = attempt.create_with_data("next", b"new");
            attempt.device.writes_left = None;
            let mut recovered = VoryaelFs::mount(attempt.device).unwrap();
            for i in 0..48 {
                let id = recovered.resolve(&alloc::format!("note{i}")).unwrap();
                assert_eq!(recovered.read(id).unwrap(), [i]);
            }
            if let Some(id) = recovered.find("next") {
                assert_eq!(recovered.read(id).unwrap(), b"new");
            } else { assert!(result.is_err()); }
            if result.is_ok() { return; }
        }
        panic!("save never completed");
    }

    #[test]
    fn interrupted_saves_recover_one_complete_generation() {
        let mut dev = memory(128);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        let id = fs.create("notes", false).unwrap();
        fs.write(id, b"yesterday").unwrap();
        let new = [17; 3 * BLOCK_SIZE + 5];
        for budget in 0..100 {
            let mut attempt = VoryaelFs::mount(fs.device.clone()).unwrap();
            attempt.device.writes_left = Some(budget);
            let result = attempt.write(id, &new);
            attempt.device.writes_left = None;
            let mut recovered = VoryaelFs::mount(attempt.device).unwrap();
            let bytes = recovered.read(id).unwrap();
            if result.is_ok() { assert_eq!(bytes, new); return; }
            assert!(bytes == b"yesterday" || bytes == new, "cut after {budget} writes");
        }
        panic!("never reached uninterrupted commit");
    }

    #[test]
    fn shrinking_retains_prefix_and_sparse_growth_clears_removed_tail() {
        let mut dev = memory(80);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        let id = fs.create("notes", false).unwrap();
        fs.write(id, &[7; 1200]).unwrap();
        fs.truncate(id, 519).unwrap();
        fs.truncate(id, 1600).unwrap();
        let mut fs = VoryaelFs::mount(fs.device).unwrap();
        let bytes = fs.read(id).unwrap();
        assert_eq!(&bytes[..519], &[7; 519]);
        assert_eq!(&bytes[519..], &[0; 1081]);
    }

    #[test]
    fn interrupted_directory_growth_never_publishes_a_dangling_entry() {
        let mut dev = memory(128);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        for i in 0..8 { fs.create(&alloc::format!("entry{i}"), false).unwrap(); }
        for budget in 0..100 {
            let mut attempt = VoryaelFs::mount(fs.device.clone()).unwrap();
            attempt.device.writes_left = Some(budget);
            let result = attempt.create("folder", true);
            attempt.device.writes_left = None;
            let mut recovered = VoryaelFs::mount(attempt.device).unwrap();
            let entries = recovered.list("/").unwrap();
            if let Some(id) = recovered.find("folder") {
                assert_eq!(recovered.stat(id), Ok((BLOCK_SIZE as u64, true)));
                assert!(recovered.list("/folder").unwrap().is_empty());
                assert_eq!(entries.len(), 9);
            } else {
                assert!(result.is_err());
                assert_eq!(entries.len(), 8);
            }
            if result.is_ok() { return; }
        }
        panic!("directory transaction never completed");
    }

    #[test]
    fn reformat_reclaims_old_inodes_and_clears_the_journal() {
        let mut dev = memory(64);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fs = VoryaelFs::mount(dev).unwrap();
        let id = fs.create("old", false).unwrap();
        fs.write(id, b"old contents").unwrap();
        let mut dev = fs.device;
        dev.blocks[64-JOURNAL_BLOCKS].fill(0xff);
        VoryaelFs::format(&mut dev).unwrap();
        let mut fresh = VoryaelFs::mount(dev).unwrap();
        assert!(fresh.list("/").unwrap().is_empty());
        assert_eq!(fresh.stat(id), Err(FsError::FileNotFound));
        assert_eq!(fresh.device.blocks[64-JOURNAL_BLOCKS], [0; BLOCK_SIZE]);
    }

    #[test]
    fn format_write_read_and_remount() {
        let mut device = memory(64);
        VoryaelFs::format(&mut device).unwrap();
        let mut fs = VoryaelFs::mount(device).unwrap();
        let inode = fs.create("hello.txt", false).unwrap();
        fs.write(inode, b"hello from zenith fs").unwrap();
        assert_eq!(fs.read(inode).unwrap(), b"hello from zenith fs");

        let device = fs.device;
        let mut fs = VoryaelFs::mount(device).unwrap();
        let inode = fs.find("hello.txt").unwrap();
        assert_eq!(fs.read(inode).unwrap(), b"hello from zenith fs");
        fs.unlink("hello.txt").unwrap();
        assert_eq!(fs.find("hello.txt"), None);
    }

    #[test]
    fn nested_directories_and_many_entries() {
        let mut device = memory(128);
        VoryaelFs::format(&mut device).unwrap();
        let mut fs = VoryaelFs::mount(device).unwrap();
        fs.create_path("/docs", true).unwrap();
        fs.create_path("/docs/notes.txt", false).unwrap();
        let inode = fs.resolve("/docs/notes.txt").unwrap();
        fs.write(inode, b"nested data").unwrap();
        assert_eq!(fs.read(inode).unwrap(), b"nested data");
        for index in 0..12 {
            fs.create(&alloc::format!("file{:02}.txt", index), false).unwrap();
        }
        assert!(fs.list("/").unwrap().len() >= 13);
        let device = fs.device;
        let mut fs = VoryaelFs::mount(device).unwrap();
        let inode = fs.resolve("/docs/notes.txt").unwrap();
        assert_eq!(fs.read(inode).unwrap(), b"nested data");
    }

    #[test]
    fn huge_file_extents() {
        let mut device = memory(32768);
        VoryaelFs::format(&mut device).unwrap();
        let mut fs = VoryaelFs::mount(device).unwrap();
        let inode = fs.create("huge.bin", false).unwrap();
        let length = 9 * 1024 * 1024;
        let mut payload = Vec::with_capacity(length);
        for index in 0..(length / 4) {
            payload.extend_from_slice(&(index as u32).to_le_bytes());
        }
        fs.write(inode, &payload).unwrap();
        let device = fs.device;
        let mut fs = VoryaelFs::mount(device).unwrap();
        assert_eq!(fs.read(inode).unwrap(), payload);
    }

    #[test]
    fn rejects_duplicate_names() {
        let mut device = memory(64);
        VoryaelFs::format(&mut device).unwrap();
        let mut fs = VoryaelFs::mount(device).unwrap();
        fs.create("data", false).unwrap();
        assert_eq!(fs.create("data", false), Err(FsError::InvalidPath));
    }

    #[test]
    fn renaming_a_folder_keeps_children_and_refuses_collisions() {
        let mut device = memory(128);
        VoryaelFs::format(&mut device).unwrap();
        let mut fs = VoryaelFs::mount(device).unwrap();
        fs.create_path("/docs", true).unwrap();
        let id = fs.create_path("/docs/notes", false).unwrap();
        fs.write(id,b"meeting notes").unwrap();
        fs.create_path("/other", false).unwrap();
        assert_eq!(fs.rename("/docs","other"),Err(FsError::InvalidPath));
        assert_eq!(fs.unlink("/docs"),Err(FsError::DirectoryNotEmpty));
        fs.rename("/docs","archive").unwrap();
        let mut fs = VoryaelFs::mount(fs.device).unwrap();
        assert_eq!(fs.resolve("/docs"),Err(FsError::FileNotFound));
        assert_eq!(fs.resolve("/archive/notes"),Ok(id));
        assert_eq!(fs.read(id).unwrap(),b"meeting notes");
    }

    #[test]
    fn two_hundred_gigabyte_sparse_file() {
        let mut device = memory(128);
        VoryaelFs::format(&mut device).unwrap();
        let mut fs = VoryaelFs::mount(device).unwrap();
        let inode = fs.create("large.img", false).unwrap();

        let two_hundred_gb = 200u64 * 1024 * 1024 * 1024;
        fs.truncate(inode, two_hundred_gb).unwrap();
        assert_eq!(fs.stat(inode).unwrap().0, two_hundred_gb);

        // Read near the end of the 200 GB file; unmapped regions read as zero.
        let data = fs.read_range(inode, two_hundred_gb - 4096, 4096).unwrap();
        assert_eq!(data.len(), 4096);
        assert!(data.iter().all(|&byte| byte == 0));

        // The logical block number at that offset must fit the extent's u32
        // logical field (proving the address range is representable).
        let logical_block = (two_hundred_gb - 4096) / BLOCK_SIZE as u64;
        assert!(logical_block <= u32::MAX as u64);
    }

    #[test]
    fn directory_and_file_permissions() {
        let mut device = memory(64);
        VoryaelFs::format(&mut device).unwrap();
        let mut fs = VoryaelFs::mount(device).unwrap();

        // Root creates a private directory and file.
        fs.create_path("/private", true).unwrap();
        fs.chmod("/private", 0o700).unwrap();
        fs.create_path("/private/secret.txt", false).unwrap();
        let secret = fs.resolve("/private/secret.txt").unwrap();
        fs.write(secret, b"top secret").unwrap();
        fs.chmod("/private/secret.txt", 0o600).unwrap();

        // Another user cannot traverse the directory.
        fs.set_user(1000, 1000);
        assert_eq!(fs.resolve("/private/secret.txt"), Err(FsError::PermissionDenied));
        assert_eq!(fs.chmod("/private/secret.txt", 0o644), Err(FsError::PermissionDenied));

        // Root can; opening the file works for root.
        fs.set_user(0, 0);
        assert_eq!(fs.read(secret).unwrap(), b"top secret");

        // Grant world read to the directory and file, then the other user can read.
        fs.chmod("/private", 0o755).unwrap();
        fs.chmod("/private/secret.txt", 0o644).unwrap();
        fs.set_user(1000, 1000);
        let shared = fs.resolve("/private/secret.txt").unwrap();
        assert_eq!(fs.read(shared).unwrap(), b"top secret");
        assert_eq!(fs.write(shared, b"tampered"), Err(FsError::PermissionDenied));

        // Owner of the file can still write it (root performs the chown).
        fs.set_user(0, 0);
        fs.chown("/private/secret.txt", 1000, 1000).unwrap();
        fs.set_user(1000, 1000);
        fs.write(shared, b"owner write").unwrap();
        assert_eq!(fs.read(shared).unwrap(), b"owner write");
    }

    #[test]
    fn crc_checks_the_whole_transaction_before_replay() {
        let mut disk = memory(96);
        let start = 64;
        let mut journal = Journal::new();
        journal.stage(3, &[17; BLOCK_SIZE]).unwrap();
        journal.stage(6, &[42; BLOCK_SIZE]).unwrap();
        disk.writes_left = Some(3); // two payloads, then commit marker
        assert!(journal.commit(&mut disk,start,1).is_err());
        disk.writes_left = None;
        let mut corrupted = disk.clone();
        corrupted.blocks[start+2][511] ^= 0x80;
        let before = corrupted.blocks.clone();
        assert!(Journal::replay(&mut corrupted,start).is_err());
        assert_eq!(before,corrupted.blocks);
        assert!(Journal::replay(&mut disk,start).unwrap());
        assert_eq!(disk.blocks[6], [42; BLOCK_SIZE]);
    }

    #[test]
    fn journal_replays_interrupted_transaction() {
        let mut device = memory(64);
        VoryaelFs::format(&mut device).unwrap();
        let journal_start = 64 - JOURNAL_BLOCKS;
        let mut record = [0u8; BLOCK_SIZE];
        record[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        record[4..8].copy_from_slice(&VERSION.to_le_bytes());
        record[8..12].copy_from_slice(&(64u32 - JOURNAL_BLOCKS as u32).to_le_bytes());
        record[12..16].copy_from_slice(&1234u32.to_le_bytes());
        record[16..20].copy_from_slice(&ROOT_INODE.to_le_bytes());
        record[20..24].copy_from_slice(&(BLOCK_SIZE as u32).to_le_bytes());
        device.write_block(journal_start + 1, &record).unwrap();
        let mut header = [0u8; BLOCK_SIZE];
        header[0..4].copy_from_slice(&0x5A4A524Eu32.to_le_bytes());
        header[4..12].copy_from_slice(&7u64.to_le_bytes());
        header[12..20].copy_from_slice(&1u64.to_le_bytes());
        header[20..24].copy_from_slice(&1u32.to_le_bytes());
        header[24..28].copy_from_slice(&u32::from(record[0]).to_le_bytes());
        header[64..68].copy_from_slice(&0u32.to_le_bytes());
        device.write_block(journal_start, &header).unwrap();
        device.blocks[0][12..16].copy_from_slice(&0u32.to_le_bytes());
        let fs = VoryaelFs::mount(device).unwrap();
        assert_eq!(fs.device.blocks[0][12..16], 1234u32.to_le_bytes());
        assert_eq!(fs.device.blocks[journal_start], [0; BLOCK_SIZE]);
    }
}
