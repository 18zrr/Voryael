//! Read-only ext4 driver: superblock, block groups, extent trees and directories.

use alloc::string::String;
use alloc::vec::Vec;

use crate::disk::BlockDevice;
use crate::{FsError, BLOCK_SIZE};

const EXT4_MAGIC: u16 = 0xEF53;
const ROOT_INODE: u32 = 2;
const EXTENT_HEADER_MAGIC: u16 = 0xF30A;
const EXTENTS_FL: u32 = 0x0008_0000;
const S_IFDIR: u16 = 0x4000;
const S_IFREG: u16 = 0x8000;

#[derive(Clone, Copy)]
struct SuperBlock {
    inodes_count: u32,
    blocks_count: u32,
    first_data_block: u32,
    block_size: usize,
    blocks_per_group: u32,
    inodes_per_group: u32,
    inode_size: usize,
    desc_size: usize,
}

#[derive(Clone, Copy)]
struct GroupDescriptor {
    inode_table: u32,
}

struct Inode {
    raw: Vec<u8>,
}

impl Inode {
    fn mode(&self) -> u16 {
        u16::from_le_bytes([self.raw[0], self.raw[1]])
    }

    fn flags(&self) -> u32 {
        u32::from_le_bytes([self.raw[32], self.raw[33], self.raw[34], self.raw[35]])
    }

    fn size(&self) -> u64 {
        let low = u32::from_le_bytes([self.raw[4], self.raw[5], self.raw[6], self.raw[7]]);
        let high = if self.raw.len() >= 112 {
            u32::from_le_bytes([self.raw[108], self.raw[109], self.raw[110], self.raw[111]])
        } else {
            0
        };
        ((high as u64) << 32) | low as u64
    }

    fn block(&self, index: usize) -> u32 {
        u32::from_le_bytes([
            self.raw[40 + index * 4],
            self.raw[41 + index * 4],
            self.raw[42 + index * 4],
            self.raw[43 + index * 4],
        ])
    }
}

/// A file discovered in an ext4 directory.
pub struct Ext4File {
    pub inode: u32,
    pub name: String,
    pub is_directory: bool,
    pub size: u64,
}

/// A mounted ext4 filesystem.
pub struct Ext4<B: BlockDevice> {
    device: B,
    superblock: SuperBlock,
    groups: Vec<GroupDescriptor>,
}

impl<B: BlockDevice> Ext4<B> {
    /// Parse the superblock and group descriptor table.
    pub fn mount(mut device: B) -> Result<Self, FsError> {
        let mut sector = [0u8; BLOCK_SIZE];
        // The ext4 superblock always begins at byte 1024, i.e. sector 2 of
        // our 512-byte block device.
        device.read_block(2, &mut sector)?;
        if u16::from_le_bytes([sector[56], sector[57]]) != EXT4_MAGIC {
            return Err(FsError::InvalidMagicNumber);
        }

        let log_block_size = u32::from_le_bytes([sector[24], sector[25], sector[26], sector[27]]);
        if log_block_size > 2 {
            return Err(FsError::InvalidMagicNumber);
        }
        let block_size = 1024usize << log_block_size;

        let superblock = SuperBlock {
            inodes_count: u32::from_le_bytes([sector[0], sector[1], sector[2], sector[3]]),
            blocks_count: u32::from_le_bytes([sector[4], sector[5], sector[6], sector[7]]),
            first_data_block: u32::from_le_bytes([sector[20], sector[21], sector[22], sector[23]]),
            block_size,
            blocks_per_group: u32::from_le_bytes([sector[32], sector[33], sector[34], sector[35]]),
            inodes_per_group: u32::from_le_bytes([sector[40], sector[41], sector[42], sector[43]]),
            inode_size: u16::from_le_bytes([sector[88], sector[89]]) as usize,
            desc_size: u16::from_le_bytes([sector[254], sector[255]]) as usize,
        };

        let word = |off| u32::from_le_bytes(sector[off..off + 4].try_into().unwrap());
        // Clean, journal-less volumes only. No external journal, recovery,
        // metadata checksums, inline data, encryption or 64-bit descriptors.
        if sector[58..60] != 1u16.to_le_bytes()
            || word(92) & !0x38 != 0
            || word(96) & !0x242 != 0
            || word(100) & !0x6b != 0
            || superblock.first_data_block != u32::from(block_size == 1024)
            || superblock.blocks_count <= superblock.first_data_block
            || superblock.blocks_count as u64 * (block_size / 512) as u64
                > device.block_count() as u64
            || superblock.blocks_per_group == 0
            || superblock.blocks_per_group as usize > block_size * 8
            || superblock.inode_size < 128
            || !superblock.inode_size.is_power_of_two()
            || superblock.inode_size > block_size
            || superblock.inodes_per_group == 0
            || superblock.inodes_per_group as usize > block_size * 8
            || !matches!(superblock.desc_size, 0 | 32)
        {
            return Err(FsError::InvalidMagicNumber);
        }
        let desc_size = if superblock.desc_size >= 32 {
            superblock.desc_size
        } else {
            32
        };

        let group_count = (superblock.blocks_count - superblock.first_data_block)
            .div_ceil(superblock.blocks_per_group);
        if group_count as usize > block_size / desc_size {
            return Err(FsError::IoError);
        }
        let descriptor_start = if block_size == 1024 {
            superblock.first_data_block + 1
        } else {
            1
        };

        let mut groups = Vec::with_capacity(group_count as usize);
        let descriptor_block =
            Self::read_block(&mut device, block_size, descriptor_start as usize)?;
        for index in 0..group_count as usize {
            let offset = index * desc_size;
            if offset + 12 > descriptor_block.len() {
                return Err(FsError::IoError);
            }
            groups.push(GroupDescriptor {
                inode_table: u32::from_le_bytes([
                    descriptor_block[offset + 8],
                    descriptor_block[offset + 9],
                    descriptor_block[offset + 10],
                    descriptor_block[offset + 11],
                ]),
            });
        }

        Ok(Ext4 {
            device,
            superblock,
            groups,
        })
    }

    fn read_block(device: &mut B, block_size: usize, block: usize) -> Result<Vec<u8>, FsError> {
        let mut data = Vec::with_capacity(block_size);
        for offset in 0..block_size / BLOCK_SIZE {
            let mut sector = [0u8; BLOCK_SIZE];
            device.read_block(block * (block_size / BLOCK_SIZE) + offset, &mut sector)?;
            data.extend_from_slice(&sector);
        }
        Ok(data)
    }

    fn read_inode(&mut self, number: u32) -> Result<Inode, FsError> {
        if number == 0 || number > self.superblock.inodes_count {
            return Err(FsError::FileNotFound);
        }
        let index = number - 1;
        let group = (index / self.superblock.inodes_per_group) as usize;
        let offset = (index % self.superblock.inodes_per_group) as usize;
        let group = self.groups.get(group).ok_or(FsError::IoError)?;
        let inode_table = group.inode_table as usize;
        let block_offset = offset * self.superblock.inode_size;
        let block = block_offset / self.superblock.block_size;
        if inode_table == 0 || inode_table + block >= self.superblock.blocks_count as usize {
            return Err(FsError::IoError);
        }
        let within = block_offset % self.superblock.block_size;
        let data = Self::read_block(
            &mut self.device,
            self.superblock.block_size,
            inode_table + block,
        )?;
        if within + self.superblock.inode_size > data.len() {
            return Err(FsError::IoError);
        }
        Ok(Inode {
            raw: data[within..within + self.superblock.inode_size].to_vec(),
        })
    }

    /// Map a logical block of an inode to a physical filesystem block.
    fn map_block(&mut self, inode: &Inode, logical: u32) -> Result<Option<u32>, FsError> {
        if inode.flags() & !EXTENTS_FL != 0 {
            return Err(FsError::IoError);
        }
        if inode.flags() & EXTENTS_FL == 0 {
            if logical < 12 {
                let block = inode.block(logical as usize);
                if block >= self.superblock.blocks_count {
                    return Err(FsError::IoError);
                }
                return Ok((block != 0).then_some(block));
            }
            return Err(FsError::IoError); // indirect blocks not implemented
        }

        // Only inline leaves are accepted. Never reinterpret an index node
        // as a leaf or an unwritten extent as initialized file data.
        let root = &inode.raw[40..100];
        let word = |i| u16::from_le_bytes([root[i], root[i + 1]]);
        if word(0) != EXTENT_HEADER_MAGIC || word(6) != 0 || word(2) > word(4) || word(4) > 4 {
            return Err(FsError::IoError);
        }
        let mut previous_end = 0;
        let mut mapped = None;
        for entry in root[12..].chunks_exact(12).take(word(2) as usize) {
            let first = u32::from_le_bytes(entry[0..4].try_into().unwrap());
            let raw = u16::from_le_bytes(entry[4..6].try_into().unwrap());
            let count = u32::from(if raw > 32768 { raw - 32768 } else { raw });
            let disk = u32::from_le_bytes(entry[8..12].try_into().unwrap());
            let end = first.checked_add(count).ok_or(FsError::IoError)?;
            if count == 0
                || first < previous_end
                || disk == 0
                || entry[6..8] != [0; 2]
                || disk
                    .checked_add(count)
                    .is_none_or(|v| v > self.superblock.blocks_count)
            {
                return Err(FsError::IoError);
            }
            if (first..end).contains(&logical) && raw <= 32768 {
                mapped = Some(disk + (logical - first));
            }
            previous_end = end;
        }
        Ok(mapped)
    }

    /// Read a directory's entries.
    pub(crate) fn read_dir(&mut self, inode_number: u32) -> Result<Vec<Ext4File>, FsError> {
        let inode = self.read_inode(inode_number)?;
        if inode.mode() & 0xf000 != S_IFDIR || inode.size() > 1024 * 1024 {
            return Err(FsError::InvalidPath);
        }
        let size = inode.size() as usize;
        let mut entries = Vec::new();
        let mut logical = 0u32;
        let mut remaining = size;

        while remaining > 0 {
            let physical = match self.map_block(&inode, logical)? {
                Some(block) => block as usize,
                None => return Err(FsError::IoError),
            };
            let block = Self::read_block(&mut self.device, self.superblock.block_size, physical)?;
            let mut offset = 0usize;
            while offset + 8 <= block.len() {
                let child_inode = u32::from_le_bytes([
                    block[offset],
                    block[offset + 1],
                    block[offset + 2],
                    block[offset + 3],
                ]);
                let record_length =
                    u16::from_le_bytes([block[offset + 4], block[offset + 5]]) as usize;
                if record_length < 8
                    || record_length % 4 != 0
                    || offset + record_length > block.len()
                {
                    return Err(FsError::IoError);
                }
                let name_length = block[offset + 6] as usize;
                let file_type = block[offset + 7];
                if child_inode != 0 {
                    if name_length == 0 || 8 + name_length > record_length {
                        return Err(FsError::IoError);
                    }
                    let name = String::from(
                        core::str::from_utf8(&block[offset + 8..offset + 8 + name_length])
                            .map_err(|_| FsError::IoError)?,
                    );
                    entries.push(Ext4File {
                        inode: child_inode,
                        name,
                        is_directory: file_type == 2,
                        size: self.read_inode(child_inode)?.size(),
                    });
                }
                offset += record_length;
            }
            remaining = remaining.saturating_sub(self.superblock.block_size);
            logical += 1;
        }
        Ok(entries)
    }

    /// Resolve a path to an inode number.
    pub fn resolve(&mut self, path: &str) -> Result<u32, FsError> {
        let mut current = ROOT_INODE;
        for component in path
            .trim_matches('/')
            .split('/')
            .filter(|part| !part.is_empty())
        {
            let entries = self.read_dir(current)?;
            current = entries
                .into_iter()
                .find(|entry| entry.name == component)
                .ok_or(FsError::FileNotFound)?
                .inode;
        }
        Ok(current)
    }

    /// Look up a file by full path.
    pub fn open(&mut self, path: &str) -> Result<Ext4File, FsError> {
        let number = self.resolve(path)?;
        let inode = self.read_inode(number)?;
        let name = path.trim_matches('/').rsplit('/').next().unwrap_or("");
        Ok(Ext4File {
            inode: number,
            name: String::from(name),
            is_directory: inode.mode() & S_IFDIR != 0,
            size: inode.size(),
        })
    }

    /// Read a file's contents.
    pub fn read_file(&mut self, file: &Ext4File) -> Result<Vec<u8>, FsError> {
        let inode = self.read_inode(file.inode)?;
        if inode.mode() & 0xf000 != S_IFREG || inode.size() > 8 * 1024 * 1024 {
            return Err(FsError::InvalidPath);
        }
        let size = inode.size() as usize;
        let mut result = Vec::with_capacity(size);
        let mut logical = 0u32;

        while result.len() < size {
            let physical = match self.map_block(&inode, logical)? {
                Some(block) => block as usize,
                None => {
                    result.resize(size.min(result.len() + self.superblock.block_size), 0);
                    logical += 1;
                    continue;
                }
            };
            let block = Self::read_block(&mut self.device, self.superblock.block_size, physical)?;
            let remaining = size - result.len();
            result.extend_from_slice(&block[..remaining.min(block.len())]);
            logical += 1;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::BlockDevice;

    struct FileDevice {
        blocks: Vec<[u8; BLOCK_SIZE]>,
    }

    impl BlockDevice for FileDevice {
        fn read_block(
            &mut self,
            block: usize,
            buffer: &mut [u8; BLOCK_SIZE],
        ) -> Result<(), FsError> {
            if block >= self.blocks.len() {
                return Err(FsError::InvalidBlockNumber);
            }
            buffer.copy_from_slice(&self.blocks[block]);
            Ok(())
        }

        fn write_block(&mut self, block: usize, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
            if block >= self.blocks.len() {
                return Err(FsError::InvalidBlockNumber);
            }
            self.blocks[block].copy_from_slice(data);
            Ok(())
        }

        fn block_count(&self) -> usize {
            self.blocks.len()
        }
    }

    /// Validate against a real mkfs.ext4 image when the tool is available.
    #[test]
    fn reads_real_ext4_image() {
        use std::eprintln;
        use std::process::Command;

        if Command::new("mkfs.ext4").arg("-V").output().is_err() {
            eprintln!("mkfs.ext4 unavailable; skipping ext4 integration test");
            return;
        }

        let tmp = Command::new("mktemp").arg("-d").output().unwrap();
        assert!(tmp.status.success());
        let work = std::path::Path::new(core::str::from_utf8(&tmp.stdout).unwrap().trim());
        let image = work.join("ext4.img");
        let source = work.join("source");
        let image_path = image.to_str().unwrap();
        let source_path = source.to_str().unwrap();
        std::fs::write(source_path, b"hello from ext4").unwrap();

        let create = Command::new("truncate")
            .args(["-s", "32M", image_path])
            .status()
            .unwrap();
        assert!(create.success());

        let format = Command::new("mkfs.ext4")
            .args([
                "-q",
                "-F",
                "-b",
                "1024",
                "-O",
                "none,extent,filetype,sparse_super,large_file",
                image_path,
            ])
            .status()
            .unwrap();
        assert!(format.success());

        let write = Command::new("debugfs")
            .args([
                "-w",
                "-R",
                &format!("write {} HELLO.TXT", source_path),
                image_path,
            ])
            .output()
            .unwrap();
        assert!(write.status.success(), "debugfs failed: {:?}", write);

        let bytes = std::fs::read(image_path).unwrap();
        std::fs::remove_file(image).unwrap();
        std::fs::remove_file(source).unwrap();
        std::fs::remove_dir(work).unwrap();
        let blocks = bytes
            .chunks(BLOCK_SIZE)
            .map(|chunk| {
                let mut block = [0u8; BLOCK_SIZE];
                block.copy_from_slice(chunk);
                block
            })
            .collect();

        let mut fs = Ext4::mount(FileDevice { blocks }).unwrap();
        let file = fs.open("/HELLO.TXT").unwrap();
        assert_eq!(fs.read_file(&file).unwrap(), b"hello from ext4");
    }
}
