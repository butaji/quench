//! The store file, read-only: mapped on unix, read into memory elsewhere. A missing, unreadable
//! or empty file is `None`, which the store treats as an empty store.

use std::ops::Range;
use std::path::Path;

/// The file's bytes, valid for the life of the value.
#[cfg(unix)]
pub struct Mapped {
    ptr: *const u8,
    len: usize,
    page: usize,
}

#[cfg(unix)]
impl Mapped {
    pub fn open(path: &Path) -> Option<Self> {
        use std::os::unix::io::AsRawFd;
        let file = std::fs::File::open(path).ok()?;
        let len = usize::try_from(file.metadata().ok()?.len()).ok()?;
        if len == 0 {
            return None;
        }
        // SAFETY: a private read-only mapping of `len` bytes of an open file. It is unmapped in
        // `Drop`; this process never writes through it.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return None;
        }
        // SAFETY: `sysconf` takes no pointers and has no preconditions.
        let page = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
        Some(Self {
            ptr: ptr.cast(),
            len,
            page,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: `ptr` and `len` describe the live mapping created in `open`, which outlives `&self`.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }

    /// Advises the kernel that `range` will be read soon. Only whole pages inside the file are
    /// advised; a refused advice changes nothing.
    pub fn will_need(&self, range: Range<usize>) {
        let start = range.start.min(self.len) & !(self.page - 1);
        let end = range.end.min(self.len);
        if start >= end {
            return;
        }
        // SAFETY: `ptr` is page-aligned, `start` is a page boundary, and `[start, end)` lies in the
        // mapping, so the advised range is mapped.
        unsafe {
            libc::madvise(
                self.ptr.add(start).cast_mut().cast(),
                end - start,
                libc::MADV_WILLNEED,
            );
        }
    }
}

#[cfg(unix)]
impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: `ptr` and `len` are the mapping from `open`, unmapped exactly once.
        unsafe {
            libc::munmap(self.ptr.cast_mut().cast(), self.len);
        }
    }
}

/// The file's bytes, read into memory.
#[cfg(not(unix))]
pub struct Mapped(Vec<u8>);

#[cfg(not(unix))]
impl Mapped {
    pub fn open(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        (!bytes.is_empty()).then_some(Self(bytes))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn will_need(&self, _range: Range<usize>) {}
}
