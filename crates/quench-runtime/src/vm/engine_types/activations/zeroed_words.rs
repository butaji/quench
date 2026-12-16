//! The zeroed word table of the lane stack: a mapping of its own, zero until written.

/// A fixed table of words, zero until written, in a mapping of its own: untouched zero pages, so it
/// costs memory only as far as it is ever written. A zeroed allocation below the allocator's
/// mapping threshold is written zero byte by byte on a worker thread's arena instead: the lane
/// stack's two 512 KiB tables were set and faulted at every VM's start.
pub struct ZeroedWords {
    base: std::ptr::NonNull<usize>,
    len: usize,
}

impl ZeroedWords {
    #[inline]
    pub fn new(len: usize) -> Self {
        Self {
            base: super::super::site_table::storage::map_zeroed(len * size_of::<usize>()).cast(),
            len,
        }
    }
}

impl std::ops::Deref for ZeroedWords {
    type Target = [usize];
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn deref(&self) -> &[usize] {
        // SAFETY: `base` maps `len` words, zero or written, which this table owns.
        unsafe { std::slice::from_raw_parts(self.base.as_ptr(), self.len) }
    }
}

impl std::ops::DerefMut for ZeroedWords {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn deref_mut(&mut self) -> &mut [usize] {
        // SAFETY: as `deref`, borrowed uniquely.
        unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr(), self.len) }
    }
}

impl Drop for ZeroedWords {
    fn drop(&mut self) {
        // SAFETY: the mapping `new` made, which nothing reads again.
        unsafe {
            super::super::site_table::storage::unmap(
                self.base.cast(),
                self.len * size_of::<usize>(),
            )
        };
    }
}

// SAFETY: the table owns its mapping as a `Vec` owns its buffer.
unsafe impl Send for ZeroedWords {}
