//! A read-only mapping of an image file, kept as the bytes a program or snapshot decodes from
//! (`crate::KeptBytes`). The file is mapped private and unpopulated: no page is read until a
//! record that lies on it is first decoded, and only the pages a decoder reads before any record
//! are advised for read-ahead.

use std::{io, ops::Range, os::unix::io::AsRawFd, path::Path};

/// An image file mapped with `PROT_READ` and `MAP_PRIVATE`, with no populate.
pub struct MappedImage {
    address: *mut libc::c_void,
    length: usize,
}

impl MappedImage {
    /// Maps the whole of the file at `path`, and advises read-ahead for its first and last page:
    /// a decoder reads the first bytes (the magic and header) and the last (the region length
    /// that locates the rest) before any record. An empty file maps nothing.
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
        let image = Self { address, length };
        image.will_need(0..1);
        image.will_need(length - 1..length);
        Ok(image)
    }

    /// Advises the kernel to read ahead the pages that cover `range`, clamped to the mapping.
    /// Advice only: a refused hint leaves the mapping as it is, so its result is not checked.
    fn will_need(&self, range: Range<usize>) {
        let page = crate::heap::page_bytes();
        let start = range.start / page * page;
        let end = range
            .end
            .next_multiple_of(page)
            .min(self.length.next_multiple_of(page));
        // SAFETY: `start..end` lies within the page-rounded mapping `open` made, and `madvise`
        // reads no memory of its own.
        unsafe {
            libc::madvise(
                self.address.cast::<u8>().add(start).cast(),
                end - start,
                libc::MADV_WILLNEED,
            );
        }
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
