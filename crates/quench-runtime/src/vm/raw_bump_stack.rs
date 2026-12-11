//! Contiguous raw-pointer bump stack shared by `LaneActivations` and `LaneValues`.
//!
//! Each stack pins a demand-paged backing allocation (`mmap` on Unix, `Vec<T>` elsewhere) and
//! keeps cached `base`, `top`, and `end` pointers so pushes, pops, and length queries reduce
//! to pointer arithmetic without element division on hot accesses.

use std::ops::{Deref, DerefMut};

/// Fixed-backing bump stack whose backing outlives every cached raw pointer derived from it.
#[repr(C)]
pub(in crate::vm) struct RawBumpStack<T> {
    base: *mut T,
    top: *mut T,
    end: *mut T,
    #[cfg(unix)]
    mapped_bytes: usize,
    #[cfg(unix)]
    _marker: std::marker::PhantomData<T>,
    #[cfg(not(unix))]
    owner: Vec<T>,
}

#[cfg(unix)]
fn map_stack<T>(capacity: usize) -> (*mut T, usize) {
    if capacity == 0 || std::mem::size_of::<T>() == 0 {
        return (std::ptr::NonNull::<T>::dangling().as_ptr(), 0);
    }
    let bytes = std::alloc::Layout::array::<T>(capacity)
        .expect("bump stack capacity overflows")
        .size();
    #[cfg(target_os = "linux")]
    let flags = libc::MAP_NORESERVE;
    #[cfg(not(target_os = "linux"))]
    let flags = 0;
    // SAFETY: an anonymous private mapping with read/write access and no aliasing references.
    let mapped = unsafe {
        quench_alloc::map_anonymous(bytes, libc::PROT_READ | libc::PROT_WRITE, flags)
    };
    assert!(mapped != libc::MAP_FAILED, "bump stack mapping failed");
    (mapped.cast(), bytes)
}

#[cfg(unix)]
unsafe fn unmap_stack<T>(base: *mut T, mapped_bytes: usize) {
    if mapped_bytes > 0 {
        // SAFETY: `base` and `mapped_bytes` came from `map_stack`, with no remaining references.
        unsafe { libc::munmap(base.cast(), mapped_bytes) };
    }
}

#[cfg(unix)]
impl<T> Drop for RawBumpStack<T> {
    fn drop(&mut self) {
        let len = self.len();
        if std::mem::needs_drop::<T>() && len > 0 {
            let live = std::ptr::slice_from_raw_parts_mut(self.base, len);
            // SAFETY: `base..top` holds `len` initialized values, dropped once here.
            unsafe { std::ptr::drop_in_place(live) };
        }
        // SAFETY: `self.base` and `self.mapped_bytes` came from `map_stack`.
        unsafe { unmap_stack(self.base, self.mapped_bytes) };
    }
}

// SAFETY: `RawBumpStack<T>` uniquely owns its mapped backing allocation.
#[cfg(unix)]
unsafe impl<T: Send> Send for RawBumpStack<T> {}
#[cfg(unix)]
unsafe impl<T: Sync> Sync for RawBumpStack<T> {}

impl<T> RawBumpStack<T> {
    /// Creates a stack with at least `capacity` uninitialized backing slots, `top = base + start_len`,
    /// and `end = end_for(base, actual_capacity)`. Callers must initialize `0..start_len`.
    pub(in crate::vm) fn with_capacity(
        capacity: usize,
        start_len: usize,
        end_for: fn(*mut T, usize) -> *mut T,
    ) -> Self {
        #[cfg(unix)]
        {
            let (base, mapped_bytes) = map_stack::<T>(capacity);
            Self {
                base,
                top: base.wrapping_add(start_len),
                end: end_for(base, capacity),
                mapped_bytes,
                _marker: std::marker::PhantomData,
            }
        }
        #[cfg(not(unix))]
        {
            let mut owner = Vec::<T>::with_capacity(capacity);
            let base = owner.as_mut_ptr();
            Self {
                base,
                top: base.wrapping_add(start_len),
                end: end_for(base, owner.capacity()),
                owner,
            }
        }
    }

    #[inline]
    pub(in crate::vm) fn distance(from: *const T, to: *const T) -> usize {
        to.addr().wrapping_sub(from.addr()) / std::mem::size_of::<T>()
    }

    #[inline]
    pub(in crate::vm) fn as_ptr(&self) -> *const T {
        self.base
    }

    #[inline]
    pub(in crate::vm) fn as_mut_ptr(&mut self) -> *mut T {
        self.base
    }

    #[inline]
    pub(in crate::vm) fn top_ptr(&self) -> *mut T {
        self.top
    }

    /// Address of the cached `top` word, bumped by emitted/staged paths.
    #[inline]
    pub(in crate::vm) fn top_word(&self) -> *mut *mut T {
        (&raw const self.top).cast_mut()
    }

    #[inline]
    pub(in crate::vm) fn len(&self) -> usize {
        Self::distance(self.base, self.top)
    }

    #[inline]
    pub(in crate::vm) fn capacity(&self) -> usize {
        Self::distance(self.base, self.end)
    }

    #[inline]
    pub(in crate::vm) fn room(&self) -> usize {
        Self::distance(self.top, self.end)
    }

    #[inline]
    pub(in crate::vm) fn is_empty(&self) -> bool {
        self.top == self.base
    }

    #[inline]
    pub(in crate::vm) fn span(&self) -> std::ops::Range<usize> {
        self.base.addr()..self.end.addr()
    }

    /// Sets `top` directly within `[base, end]`.
    ///
    /// # Safety
    /// `top` must lie inside `base..=end` and slots below it must be initialized.
    #[inline]
    pub(in crate::vm) unsafe fn set_top(&mut self, top: *mut T) {
        self.top = top;
    }

    /// Sets `top` to `base + len`.
    ///
    /// # Safety
    /// `len` slots starting at `base` must be initialized within capacity.
    #[inline]
    pub(in crate::vm) unsafe fn set_len(&mut self, len: usize) {
        self.top = self.base.wrapping_add(len);
    }

    #[inline]
    pub(in crate::vm) fn truncate(&mut self, len: usize) {
        if len < self.len() {
            self.top = self.base.wrapping_add(len);
        }
    }

    /// Pushes `value` without checking room.
    ///
    /// # Safety
    /// At least one slot must remain between `top` and `end`.
    #[inline]
    pub(in crate::vm) unsafe fn push_unchecked(&mut self, value: T) {
        unsafe {
            self.top.write(value);
            self.top = self.top.add(1);
        }
    }

    #[inline]
    pub(in crate::vm) fn pop(&mut self) -> Option<T> {
        if self.top == self.base {
            return None;
        }
        // SAFETY: `top > base` guarantees an initialized element at `top - 1`.
        unsafe {
            self.top = self.top.sub(1);
            Some(self.top.read())
        }
    }

    /// Drops the top element without running drop glue.
    ///
    /// # Safety
    /// Stack must be non-empty.
    #[inline]
    pub(in crate::vm) unsafe fn discard_top(&mut self) {
        self.top = unsafe { self.top.sub(1) };
    }

    /// Ensures at least `additional` slots of `room()`, returning whether the buffer moved.
    pub(in crate::vm) fn reserve_with(
        &mut self,
        additional: usize,
        end_for: fn(*mut T, usize) -> *mut T,
    ) -> bool {
        if self.room() >= additional {
            return false;
        }
        let len = self.len();
        let requested = len + additional;
        #[cfg(unix)]
        {
            let (new_base, new_bytes) = map_stack::<T>(requested);
            // SAFETY: both allocations hold at least `len` elements and do not overlap.
            unsafe { std::ptr::copy_nonoverlapping(self.base, new_base, len) };
            let old_base = self.base;
            let old_bytes = self.mapped_bytes;
            self.base = new_base;
            self.top = new_base.wrapping_add(len);
            self.end = end_for(new_base, requested);
            self.mapped_bytes = new_bytes;
            // SAFETY: `old_base` and `old_bytes` are no longer referenced after `self` updates.
            unsafe { unmap_stack(old_base, old_bytes) };
            true
        }
        #[cfg(not(unix))]
        {
            let mut grown = Vec::<T>::with_capacity(requested);
            // SAFETY: both allocations hold at least `len` elements and do not overlap.
            unsafe {
                std::ptr::copy_nonoverlapping(self.base, grown.as_mut_ptr(), len);
            }
            self.base = grown.as_mut_ptr();
            self.top = self.base.wrapping_add(len);
            self.end = end_for(self.base, grown.capacity());
            self.owner = grown;
            true
        }
    }
}

impl<T> Deref for RawBumpStack<T> {
    type Target = [T];

    #[inline]
    fn deref(&self) -> &[T] {
        // SAFETY: `base..top` holds initialized elements in `owner`.
        unsafe { std::slice::from_raw_parts(self.base, self.len()) }
    }
}

impl<T> DerefMut for RawBumpStack<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: as `deref`, and `&mut self` grants exclusive access.
        unsafe { std::slice::from_raw_parts_mut(self.base, self.len()) }
    }
}
