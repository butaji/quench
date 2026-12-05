//! The mapping a residual image is written into and sealed in: one private executable mapping, which lives as long as the process.
use super::*;

/// A private mapping written, then sealed executable; it lives as long as the process.
pub(super) struct Mapping {
    pub(super) base: *mut u8,
    size: usize,
}

impl Mapping {
    pub(super) fn new(size: usize) -> Result<Self, String> {
        // SAFETY: fresh private anonymous mappings at addresses nothing else holds.
        let map = |at: usize, fixed: i32| unsafe {
            libc::mmap(
                at as *mut libc::c_void,
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | fixed,
                -1,
                0,
            )
        };
        // `IMAGE_BASE` where it is free; anywhere otherwise (valgrind places mappings itself).
        let base = match map(IMAGE_BASE, libc::MAP_FIXED_NOREPLACE) {
            libc::MAP_FAILED => map(0, 0),
            base => base,
        };
        if base == libc::MAP_FAILED {
            return Err("no memory for the program's code".into());
        }
        Ok(Self {
            base: base.cast(),
            size,
        })
    }

    /// The entry's address: the offset the image's trailer holds.
    pub(super) fn entry(&self) -> usize {
        let bytes = self.bytes();
        let trailer = bytes[bytes.len() - std::mem::size_of::<u64>()..]
            .try_into()
            .unwrap_or_default();
        self.base as usize + u64::from_ne_bytes(trailer) as usize
    }

    /// The whole image, trailer included.
    pub(super) fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping, readable for the life of the process.
        unsafe { std::slice::from_raw_parts(self.base, self.size) }
    }

    pub(super) fn address(&self, offset: usize) -> u64 {
        self.base as u64 + offset as u64
    }

    pub(super) fn write(&self, offset: usize, bytes: &[u8]) {
        // SAFETY: the layout keeps every write inside the mapping, which is still writable.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.base.add(offset), bytes.len())
        };
    }

    /// Makes the mapping executable and read-only, but for the pages of its writable records (`writable`), which
    /// stay readable and writable.
    pub(super) fn seal(&self, writable: std::ops::Range<usize>) -> Result<(), String> {
        // SAFETY: the whole mapping, which this owns, then pages inside it.
        let sealed = unsafe {
            libc::mprotect(
                self.base.cast(),
                self.size,
                libc::PROT_READ | libc::PROT_EXEC,
            )
        } == 0
            && (writable.is_empty()
                || unsafe {
                    libc::mprotect(
                        self.base.add(writable.start).cast(),
                        writable.len(),
                        libc::PROT_READ | libc::PROT_WRITE,
                    )
                } == 0);
        if sealed {
            Ok(())
        } else {
            Err("the program's code cannot be made executable".into())
        }
    }
}
