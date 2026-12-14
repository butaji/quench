//! The process's mapping table (`/proc/self/maps`): which file, and which offset of it, an address
//! maps. A startup snapshot's arena sections are mapped from the file that holds the snapshot
//! (`snapshot::arena_sections`), and the CLI's code-cache refill reads the same table, so the
//! parser lives here once.

use std::fs::File;
use std::os::unix::fs::MetadataExt;

/// The radix of the hexadecimal addresses and offsets in `/proc/self/maps`.
pub const MAPS_RADIX: u32 = 16;

/// One line of `/proc/self/maps`: a range of this process's address space.
pub struct Mapping {
    pub start: usize,
    pub end: usize,
    /// The file offset `start` maps; zero for an anonymous mapping.
    pub offset: u64,
    /// The file's inode. A mapped inode is not reused while it is mapped, so an open file whose
    /// inode matches is the file that is mapped, even if its path has since been replaced.
    pub inode: u64,
    /// The file's path, or a bracketed name such as `[heap]`.
    pub path: String,
}

/// The mapping that holds `address`, when this process has one.
pub fn mapping_at(address: usize) -> Option<Mapping> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    maps.lines()
        .filter_map(parse_line)
        .find(|mapping| (mapping.start..mapping.end).contains(&address))
}

/// The file offset that `address` maps.
pub fn file_offset(address: usize) -> Option<u64> {
    let mapping = mapping_at(address)?;
    Some(mapping.offset + (address - mapping.start) as u64)
}

/// The file that the `len` bytes at `address` lie in, opened, with the file offset of `address`.
/// `None` where the bytes are not wholly inside one file mapping, or the file is no longer the
/// one mapped.
pub fn file_section(address: usize, len: usize) -> Option<(File, u64)> {
    let mapping = mapping_at(address)?;
    if address.checked_add(len)? > mapping.end || !mapping.path.starts_with('/') {
        return None;
    }
    let file = File::open(&mapping.path).ok()?;
    if file.metadata().ok()?.ino() != mapping.inode {
        return None;
    }
    let offset = mapping.offset + (address - mapping.start) as u64;
    Some((file, offset))
}

/// Parses one line: `start-end perms offset device inode path`, all but the path in fixed form.
fn parse_line(line: &str) -> Option<Mapping> {
    let mut fields = line.split_ascii_whitespace();
    let (start, end) = fields.next()?.split_once('-')?;
    let _permissions = fields.next()?;
    let offset = fields.next()?;
    let _device = fields.next()?;
    let inode = fields.next()?;
    let path = fields.collect::<Vec<_>>().join(" ");
    Some(Mapping {
        start: usize::from_str_radix(start, MAPS_RADIX).ok()?,
        end: usize::from_str_radix(end, MAPS_RADIX).ok()?,
        offset: u64::from_str_radix(offset, MAPS_RADIX).ok()?,
        inode: inode.parse().ok()?,
        path,
    })
}
