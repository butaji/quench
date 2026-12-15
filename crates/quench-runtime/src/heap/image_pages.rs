//! A section of a startup snapshot, which a side arena maps over its range (`SideArena::map_image`)
//! instead of decoding.
//!
//! A section whose bytes lie in a file mapping (the snapshot's file, or the executable for an
//! embedded snapshot) is mapped from that file at its page-aligned offset, so it is populated by
//! page faults alone. Any other section (a `Vec` in a test, or a section the file cannot serve at
//! a page boundary) is copied: that is the one fallback, and callers see one type either way.

use std::fs::File;
use std::os::fd::AsRawFd;

/// A section of a startup image, mapped from its file or copied from memory.
pub(crate) enum ImagePages<'a> {
    /// `len` bytes of `file` at the page-aligned `offset`.
    Mapped { file: File, offset: u64, len: usize },
    /// Bytes held in memory, copied into the arena.
    Copied(&'a [u8]),
}

impl<'a> ImagePages<'a> {
    /// The section of `file` at `offset`, or `None` where `offset` is not page aligned.
    pub(crate) fn new(file: File, offset: u64, len: usize) -> Option<Self> {
        let page = super::budget::page_bytes() as u64;
        offset.is_multiple_of(page).then_some(Self::Mapped { file, offset, len })
    }

    /// The section held in memory as `bytes`.
    pub(crate) fn copied(bytes: &'a [u8]) -> Self {
        Self::Copied(bytes)
    }

    /// The `len` bytes of `snapshot` at `position`: mapped from the file they lie in when there is
    /// one that serves them at a page boundary, else copied. `None` where they lie outside it.
    pub(crate) fn of_section(snapshot: &'a [u8], position: usize, len: usize) -> Option<Self> {
        let bytes = snapshot.get(position..position.checked_add(len)?)?;
        let mapped = crate::proc_maps::file_section(bytes.as_ptr() as usize, len)
            .and_then(|(file, offset)| Self::new(file, offset, len));
        Some(mapped.unwrap_or_else(|| Self::copied(bytes)))
    }

    /// The section's length in bytes.
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Mapped { len, .. } => *len,
            Self::Copied(bytes) => bytes.len(),
        }
    }

    /// Fills the section at `at`, which starts a reserved range at least `len()` bytes long that
    /// the caller owns: a file section maps over it private and copy-on-write, populated by page
    /// faults alone; a copied section is written into it. `None` where the system refuses.
    pub(crate) fn map_over(&self, at: *mut u8) -> Option<()> {
        match self {
            Self::Copied(bytes) => {
                // SAFETY: `at` starts a range the caller owns, at least `bytes.len()` long, and
                // `bytes` is a snapshot's memory, which the range does not overlap.
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len()) };
                Some(())
            }
            Self::Mapped { file, offset, len } => map_file_over(file, *offset, *len, at),
        }
    }
}

/// Maps `len` bytes of `file` at `offset` over `at`, replacing what the range held.
fn map_file_over(file: &File, offset: u64, len: usize, at: *mut u8) -> Option<()> {
    if len == 0 {
        return Some(());
    }
    let offset = libc::off_t::try_from(offset).ok()?;
    // SAFETY: `at` starts a reserved range at least `len` bytes long that the caller owns, so
    // MAP_FIXED replaces only its own pages.
    let mapped = unsafe {
        libc::mmap(
            at.cast(),
            len,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_FIXED,
            file.as_raw_fd(),
            offset,
        )
    };
    (mapped != libc::MAP_FAILED).then_some(())
}
