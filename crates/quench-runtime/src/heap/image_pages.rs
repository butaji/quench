//! A page-aligned section of a startup image, named by the file that holds it, which a side arena
//! maps over its range (`SideArena::map_image`) instead of decoding it.
//!
//! An image embedded in the binary is a section of the running executable, so its file is
//! `/proc/self/exe` at the section's file offset, found once from `/proc/self/maps`.

use std::fs::File;
use std::os::fd::AsRawFd;

/// A section of `len` bytes at page-aligned `offset` in `file`.
pub(crate) struct ImagePages {
    file: File,
    offset: u64,
    len: usize,
}

impl ImagePages {
    /// The section of `file` at `offset`, or `None` where `offset` is not page aligned.
    pub(crate) fn new(file: File, offset: u64, len: usize) -> Option<Self> {
        let page = super::budget::page_bytes() as u64;
        (offset % page == 0).then_some(Self { file, offset, len })
    }

    /// The section's bytes.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Maps the section at `at`, replacing what the range held: private, copy-on-write, populated
    /// by page faults alone. `None` where the system refuses.
    pub(crate) fn map_over(&self, at: *mut u8) -> Option<()> {
        if self.len == 0 {
            return Some(());
        }
        let offset = libc::off_t::try_from(self.offset).ok()?;
        // SAFETY: `at` starts a reserved range at least `len` bytes long that the caller owns, so
        // MAP_FIXED replaces only its own pages.
        let mapped = unsafe {
            libc::mmap(
                at.cast(),
                self.len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_FIXED,
                self.file.as_raw_fd(),
                offset,
            )
        };
        (mapped != libc::MAP_FAILED).then_some(())
    }
}
