//! Contiguous raw-pointer bump stack shared by `LaneActivations` and `LaneValues`.
//!
//! Each stack keeps its backing owner alive with cached `base`, `top`, and `end` pointers,
//! so pushes, pops, and length queries use pointer arithmetic.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use super::super::engine_types::{LaneMapping, LanePart};

enum Backing<T> {
    Private { _storage: Vec<T> },
    Shared { _lease: Arc<LaneMapping> },
}

/// Bump stack whose backing owner outlives every cached raw pointer derived from it.
#[repr(C)]
pub(in crate::vm) struct RawBumpStack<T> {
    base: *mut T,
    top: *mut T,
    end: *mut T,
    owner: Backing<T>,
}

impl<T> RawBumpStack<T> {
    /// Creates a stack with at least `capacity` uninitialized backing slots, `top = base + start_len`,
    /// and `end = end_for(base, actual_capacity)`. Callers must initialize `0..start_len`.
    pub(in crate::vm) fn with_capacity(
        capacity: usize,
        start_len: usize,
        end_for: fn(*mut T, usize) -> *mut T,
    ) -> Self {
        let mut owner = Vec::<T>::with_capacity(capacity);
        let base = owner.as_mut_ptr();
        Self {
            base,
            top: base.wrapping_add(start_len),
            end: end_for(base, owner.capacity()),
            owner: Backing::Private { _storage: owner },
        }
    }

    /// Uses an aligned subrange of the lane's shared demand-zero mapping.
    ///
    /// # Safety
    /// The part covers capacity slots aligned for T; the caller initializes start_len slots
    /// before reading them.
    pub(in crate::vm) unsafe fn from_lane<const N: usize>(
        part: LanePart<T, N>,
        start_len: usize,
        end_for: fn(*mut T, usize) -> *mut T,
    ) -> Self {
        let (base, owner) = part.into_parts();
        Self {
            base,
            top: base.wrapping_add(start_len),
            end: end_for(base, N),
            owner: Backing::Shared { _lease: owner },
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
        let mut grown = Vec::<T>::with_capacity(len + additional);
        // SAFETY: both allocations hold at least `len` elements and do not overlap.
        unsafe {
            std::ptr::copy_nonoverlapping(self.base, grown.as_mut_ptr(), len);
        }
        #[cfg(target_os = "linux")]
        if matches!(&self.owner, Backing::Shared { .. }) {
            let bytes = self.capacity() * std::mem::size_of::<T>();
            // SAFETY: this stack exclusively owned its slots in the shared lane mapping.
            unsafe { crate::vm::site_table::release_whole_pages(self.base.cast(), bytes) };
        }
        self.base = grown.as_mut_ptr();
        self.top = self.base.wrapping_add(len);
        self.end = end_for(self.base, grown.capacity());
        self.owner = Backing::Private { _storage: grown };
        true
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
