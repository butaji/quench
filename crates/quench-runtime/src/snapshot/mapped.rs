//! A read-only mapping of an image file, kept as the bytes a program or snapshot decodes from
//! (`crate::KeptBytes`). The file is mapped private and unpopulated, so no page is read until a
//! record that lies on it is first decoded.

use std::{io, os::unix::io::AsRawFd, path::Path};

/// An image file mapped with `PROT_READ` and `MAP_PRIVATE`, and no populate or read-ahead hint.
pub struct MappedImage {
    address: *mut libc::c_void,
    length: usize,
}

impl MappedImage {
    /// Maps the whole of the file at `path`. An empty file maps nothing.
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = std::fs::File::open(path)?;
        let length = usize::try_from(file.metadata()?.len())
            .map_err(|_| io::Error::other("image is larger than the address space"))?;
        if length == 0 {
            return Ok(Self {
                address: std::ptr::null_mut(),
                length,
            });
        }
        // SAFETY: a fresh mapping of `length` bytes of an open file, read-only and private; the
        // kernel picks the address and the result is checked before use.
        let address = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                file.as_raw_fd(),
                0,
            )
        };
        if address == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { address, length })
    }
}

impl AsRef<[u8]> for MappedImage {
    fn as_ref(&self) -> &[u8] {
        if self.length == 0 {
            return &[];
        }
        // SAFETY: `open` mapped `length` readable bytes at `address`, unmapped only in `drop`,
        // which cannot run while this borrow of `self` lives.
        unsafe { std::slice::from_raw_parts(self.address.cast::<u8>(), self.length) }
    }
}

impl Drop for MappedImage {
    fn drop(&mut self) {
        if self.length != 0 {
            // SAFETY: the mapping `open` made, released once, by its only owner.
            unsafe {
                libc::munmap(self.address, self.length);
            }
        }
    }
}
